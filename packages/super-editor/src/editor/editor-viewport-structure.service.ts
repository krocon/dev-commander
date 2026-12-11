import { Injectable, signal, untracked } from '@angular/core';
import { ViewportFrame } from '../editor-backend.models';
import { StickyLine } from '../ide-features';
import {
  STICKY_LINES_MAX,
  VIEWPORT_STRUCTURE_EDIT_DELAY_MS,
  VIEWPORT_STRUCTURE_REFRESH_DELAY_MS,
  VIEWPORT_STRUCTURE_REFRESH_MAX_WAIT_MS,
  tagDepthRequestLines,
} from '../viewport-structure.helper';
import { SuperEditorHost } from './editor-host.token';

/** Tag nesting depths the backend delivered for one buffer revision. */
export interface TagDepthSnapshot {
  readonly bufferId: string;
  readonly documentRevision: number;
  /** 1-based line -> nesting depth (`0` = outside every tag) for every requested line. */
  readonly depthByLine: ReadonlyMap<number, number>;
}

interface StickyRequest {
  readonly bufferId: string;
  readonly key: string;
  readonly topLine: number;
}

interface TagDepthRequest {
  readonly bufferId: string;
  readonly revision: number;
  readonly lines: readonly number[];
}

interface DueRequests {
  readonly sticky: StickyRequest | null;
  readonly tags: TagDepthRequest | null;
  /** Whether the active buffer already has a frame of its own. */
  readonly hasFrame: boolean;
  /** Document revision of that frame. */
  readonly revision: number;
}

/**
 * Backend source for Sticky Scroll headers and HTML/XML tag-tree depths of buffers whose text is
 * not mirrored in the editor (see `EditorViewportSyncService.maintainsFullTextMirror`).
 *
 * Both depend on text above the viewport. Instead of pulling the document, the editor asks the
 * backend for the few scope headers above the top line and for one depth per visible line:
 * debounced after scrolls and (with a longer quiet time) after edits, at once for a freshly
 * shown buffer, and with a sequence number per request kind so a late answer never replaces a
 * newer one.
 */
@Injectable()
export class EditorViewportStructureService {
  private se!: SuperEditorHost;

  /** Scope headers above the top visible line of the active buffer, as last answered. */
  readonly stickyLines = signal<readonly StickyLine[]>([]);
  /** Tag depths around the viewport of the active buffer, as last answered. */
  readonly tagDepths = signal<TagDepthSnapshot | null>(null);

  private bufferId: string | null = null;
  /** Frame that was on screen when another buffer was selected; it still shows the old buffer. */
  private staleFrame: ViewportFrame | null = null;
  /** No request has been considered for the active buffer yet. */
  private awaitingFirstFrame = true;
  private stickySeq = 0;
  private tagSeq = 0;
  private sentStickyKey: string | null = null;
  private sentTags: { readonly revision: number; readonly lines: ReadonlySet<number> } | null =
    null;
  private timer: ReturnType<typeof setTimeout> | null = null;
  private pendingSince = 0;
  private scheduledKey = '';
  private seenRevision = -1;

  attach(host: SuperEditorHost): void {
    this.se = host;
    host.destroyRef.onDestroy(() => this.cancelTimer());
  }

  /**
   * Another buffer was selected. `primaryFrame` keeps showing the previous buffer until the
   * first frame of the new one arrives, so that frame must not be read as the new buffer's.
   */
  onBufferSelected(): void {
    this.staleFrame = this.se.primaryFrame();
    this.awaitingFirstFrame = true;
  }

  /**
   * Compares the viewport with what was last requested and queues a refresh for whatever is out
   * of date. Called from an effect, so every signal read in here re-runs it.
   */
  sync(): void {
    const due = this.evaluate();
    const firstFrame = this.awaitingFirstFrame && due.hasFrame;
    const edited = due.hasFrame && !firstFrame && due.revision !== this.seenRevision;
    if (due.hasFrame) {
      this.awaitingFirstFrame = false;
      this.seenRevision = due.revision;
    }
    if (!due.sticky && !due.tags) {
      this.cancelTimer();
      return;
    }
    if (firstFrame) {
      // Nothing shown for this buffer yet: do not make a freshly opened file wait.
      this.cancelTimer();
      this.send(due);
      return;
    }
    const tagKey = due.tags
      ? `${due.tags.revision}:${due.tags.lines[0]}:${due.tags.lines.length}`
      : '';
    const key = `${due.sticky?.key ?? ''}|${tagKey}`;
    if (this.timer !== null && key === this.scheduledKey) {
      return;
    }
    const now = Date.now();
    if (this.timer === null || edited) {
      this.pendingSince = now;
    }
    this.cancelTimer();
    this.scheduledKey = key;
    // An edit restarts the (longer) quiet time; a scroll is answered after MAX_WAIT at the latest.
    const wait = edited
      ? VIEWPORT_STRUCTURE_EDIT_DELAY_MS
      : Math.min(
          VIEWPORT_STRUCTURE_REFRESH_DELAY_MS,
          this.pendingSince + VIEWPORT_STRUCTURE_REFRESH_MAX_WAIT_MS - now,
        );
    this.timer = setTimeout(
      () => {
        this.timer = null;
        if (!this.se.destroyed) {
          this.send(this.evaluate());
        }
      },
      Math.max(0, wait),
    );
  }

  private send(due: DueRequests): void {
    if (due.sticky) {
      void this.requestSticky(due.sticky);
    }
    if (due.tags) {
      void this.requestTagDepths(due.tags);
    }
  }

  /** Drops state that no longer applies and returns the requests the current viewport needs. */
  private evaluate(): DueRequests {
    const id = this.se.activeBufferId();
    if (id !== this.bufferId) {
      this.bufferId = id;
      this.awaitingFirstFrame = true;
      this.clearSticky();
      this.clearTagDepths();
    }
    const shown = this.se.primaryFrame();
    const frame = shown && shown === this.staleFrame ? null : shown;
    if (frame) {
      this.staleFrame = null;
    }
    if (!id || !frame || this.se.viewportSyncSvc.maintainsFullTextMirror(id)) {
      this.clearSticky();
      this.clearTagDepths();
      return { sticky: null, tags: null, hasFrame: Boolean(id && frame), revision: -1 };
    }
    const revision = frame.documentRevision ?? this.se.bufferVersions.get(id) ?? 0;
    return {
      sticky: this.dueSticky(id, revision),
      tags: this.dueTagDepths(id, revision, frame),
      hasFrame: true,
      revision,
    };
  }

  private dueSticky(id: string, revision: number): StickyRequest | null {
    const topLine = this.se.primaryFirstLine();
    if (
      !this.se.stickyScrollEnabled() ||
      topLine <= 1 ||
      this.se.render.fullTextSyncDisabledByProfile() ||
      !this.se.backend.getBufferStickyLines
    ) {
      this.clearSticky();
      return null;
    }
    const key = `${revision}:${topLine}`;
    return key === this.sentStickyKey ? null : { bufferId: id, key, topLine };
  }

  private dueTagDepths(id: string, revision: number, frame: ViewportFrame): TagDepthRequest | null {
    const markup = frame.language === 'html' || frame.language === 'xml';
    if (
      !markup ||
      !this.se.tagTreeHighlighting() ||
      this.se.largeFileMode() ||
      !this.se.backend.getTagDepths ||
      frame.lines.length === 0
    ) {
      this.clearTagDepths();
      return null;
    }
    const sent = this.sentTags;
    if (sent?.revision === revision && frame.lines.every((l) => sent.lines.has(l.lineNumber))) {
      return null;
    }
    return { bufferId: id, revision, lines: tagDepthRequestLines(frame) };
  }

  private async requestSticky(request: StickyRequest): Promise<void> {
    const seq = ++this.stickySeq;
    this.sentStickyKey = request.key;
    try {
      const lines = await this.se.backend.getBufferStickyLines!(
        request.bufferId,
        request.topLine,
        STICKY_LINES_MAX,
      );
      if (!this.se.destroyed && seq === this.stickySeq) {
        this.stickyLines.set(lines);
      }
    } catch {
      // Buffer closed concurrently; allow the same request again.
      if (seq === this.stickySeq) {
        this.sentStickyKey = null;
      }
    }
  }

  private async requestTagDepths(request: TagDepthRequest): Promise<void> {
    const seq = ++this.tagSeq;
    this.sentTags = { revision: request.revision, lines: new Set(request.lines) };
    try {
      const answer = await this.se.backend.getTagDepths!(request.bufferId, request.lines);
      if (this.se.destroyed || seq !== this.tagSeq) {
        return;
      }
      const depthByLine = new Map<number, number>();
      request.lines.forEach((line, idx) => depthByLine.set(line, answer.depths[idx] ?? 0));
      this.tagDepths.set({
        bufferId: request.bufferId,
        documentRevision: answer.documentRevision,
        depthByLine,
      });
    } catch {
      // Buffer closed concurrently; allow the same request again.
      if (seq === this.tagSeq) {
        this.sentTags = null;
      }
    }
  }

  private clearSticky(): void {
    this.stickySeq += 1;
    this.sentStickyKey = null;
    if (untracked(this.stickyLines).length > 0) {
      this.stickyLines.set([]);
    }
  }

  private clearTagDepths(): void {
    this.tagSeq += 1;
    this.sentTags = null;
    if (untracked(this.tagDepths) !== null) {
      this.tagDepths.set(null);
    }
  }

  private cancelTimer(): void {
    if (this.timer !== null) {
      clearTimeout(this.timer);
      this.timer = null;
    }
  }
}
