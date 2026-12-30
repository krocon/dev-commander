import { signal } from '@angular/core';
import { ConflictResolution, DiffBackendApi, MergeChunk, MergeResult } from './diff-backend.api';
import { patchMergeOutputForChunk } from './diff-syntax.helper';
import {
  EMPTY_MERGE_RESULT,
  FileCompareSaveEvent,
  checkboxStateForResolution,
} from './file-compare.models';

export interface MergeAiSuggestion {
  readonly resolvedContent: string;
  readonly explanation: string;
  readonly model: string;
}

export type MergeAiSuggester = (req: {
  readonly filePath: string;
  readonly baseContent: string;
  readonly leftContent: string;
  readonly rightContent: string;
}) => Promise<MergeAiSuggestion>;

export interface MergeControllerHost {
  readonly backend: DiffBackendApi;
  readonly aiAvailable: () => boolean;
  readonly aiDisabledHint: () => string;
  readonly mergeAiSuggester: () => MergeAiSuggester | null;
  readonly mergeTargetPath: () => string;
  readonly leftPath: () => string;
  readonly baseContent: () => string;
  readonly mergeLeftContent: () => string;
  readonly mergeRightContent: () => string;
  readonly pushUndoSnapshot: () => void;
  readonly setStatusBanner: (msg: string | null) => void;
  readonly emitSaveFile: (ev: FileCompareSaveEvent) => void;
  readonly emitMergedOutput: (text: string) => void;
}

/**
 * Encapsulates 3-way merge state, conflict resolution, AI merge suggestions and output emission
 * for `FileCompareComponent`.
 */
export class FileCompareMergeController {
  readonly mergeAiBusyChunkId = signal<number | null>(null);
  readonly mergeAiError = signal<string | null>(null);
  readonly mergeAiErrorChunkId = signal<number | null>(null);
  readonly mergeAiSuggestions = signal<Readonly<Record<number, MergeAiSuggestion>>>({});
  readonly mergeResult = signal<MergeResult>(EMPTY_MERGE_RESULT);
  readonly mergeOutputText = signal<string>('');
  readonly showBasePane = signal<boolean>(false);
  readonly manualMergeEdited = signal<boolean>(false);
  readonly mergeOverwriteWarning = signal<{
    readonly chunkId: number;
    readonly resolution: ConflictResolution;
  } | null>(null);
  readonly conflictSideState = signal<
    Readonly<Record<number, { readonly left: boolean; readonly right: boolean }>>
  >({});

  /** Counts what the user typed, so that a late answer never replaces newer text. */
  private typedRevision = 0;
  private latestMerge = 0;

  constructor(private readonly host: MergeControllerHost) {}

  toggleBasePane(): void {
    this.showBasePane.update((v) => !v);
  }

  async requestMergeAiSuggestion(chunk: MergeChunk): Promise<void> {
    if (!this.host.aiAvailable()) {
      this.mergeAiErrorChunkId.set(chunk.id);
      this.mergeAiError.set(this.host.aiDisabledHint());
      return;
    }
    const suggester = this.host.mergeAiSuggester();
    if (!suggester) {
      this.mergeAiErrorChunkId.set(chunk.id);
      this.mergeAiError.set(this.host.aiDisabledHint());
      return;
    }
    this.mergeAiBusyChunkId.set(chunk.id);
    this.mergeAiError.set(null);
    this.mergeAiErrorChunkId.set(null);
    try {
      const suggestion = await suggester({
        filePath: this.host.mergeTargetPath() || this.host.leftPath() || 'merge-conflict',
        baseContent: chunk.baseLines.join('\n'),
        leftContent: chunk.leftLines.join('\n'),
        rightContent: chunk.rightLines.join('\n'),
      });
      this.mergeAiSuggestions.update((map) => ({ ...map, [chunk.id]: suggestion }));
    } catch (err) {
      this.mergeAiErrorChunkId.set(chunk.id);
      this.mergeAiError.set(
        err instanceof Error ? err.message : 'Failed to generate AI merge suggestion.',
      );
    } finally {
      this.mergeAiBusyChunkId.set(null);
    }
  }

  async applyMergeAiSuggestion(chunkId: number): Promise<void> {
    const sug = this.mergeAiSuggestions()[chunkId];
    if (!sug) {
      return;
    }
    const lines = sug.resolvedContent.length > 0 ? sug.resolvedContent.split('\n') : [];
    await this.resolveMergeChunk(chunkId, { kind: 'custom', lines });
    this.dismissMergeAiSuggestion(chunkId);
  }

  dismissMergeAiSuggestion(chunkId: number): void {
    this.mergeAiSuggestions.update((map) => {
      const next = { ...map };
      delete next[chunkId];
      return next;
    });
  }

  async resolveMergeChunk(
    chunkId: number,
    resolution: ConflictResolution,
    forceReplaceManual = false,
  ): Promise<void> {
    const prevResult = this.mergeResult();
    const prevChunk = prevResult.chunks.find((c) => c.id === chunkId);
    const updated = await this.host.backend.resolveConflict(prevResult, chunkId, resolution);
    const nextChunk = updated.chunks.find((c) => c.id === chunkId);

    const nextCheckboxState = checkboxStateForResolution(resolution.kind);

    if (this.manualMergeEdited() && !forceReplaceManual && prevChunk && nextChunk) {
      const patched = patchMergeOutputForChunk(
        this.mergeOutputText(),
        prevChunk,
        nextChunk,
        updated,
      );
      if (patched === null) {
        this.mergeOverwriteWarning.set({ chunkId, resolution });
        return;
      }
      this.host.pushUndoSnapshot();
      this.mergeResult.set(updated);
      this.conflictSideState.update((all) => ({ ...all, [chunkId]: nextCheckboxState }));
      this.mergeOutputText.set(patched);
      this.mergeOverwriteWarning.set(null);
      return;
    }

    this.host.pushUndoSnapshot();
    this.mergeResult.set(updated);
    this.conflictSideState.update((all) => ({ ...all, [chunkId]: nextCheckboxState }));
    const typedBefore = this.typedRevision;
    const rendered = await this.host.backend.applyNonConflicting(updated);
    if (this.typedRevision !== typedBefore) {
      this.mergeOverwriteWarning.set({ chunkId, resolution });
      return;
    }
    this.mergeOutputText.set(rendered);
    if (forceReplaceManual) {
      this.manualMergeEdited.set(false);
    }
    this.mergeOverwriteWarning.set(null);
  }

  async confirmOverwriteMergeWarning(): Promise<void> {
    const warn = this.mergeOverwriteWarning();
    if (!warn) return;
    await this.resolveMergeChunk(warn.chunkId, warn.resolution, true);
  }

  async applyAllNonConflicting(): Promise<void> {
    this.host.pushUndoSnapshot();
    const rendered = await this.host.backend.applyNonConflicting(this.mergeResult());
    this.mergeOutputText.set(rendered);
    this.manualMergeEdited.set(false);
    this.mergeOverwriteWarning.set(null);
  }

  isConflictSideChecked(chunkId: number, side: 'left' | 'right'): boolean {
    const state = this.conflictSideState()[chunkId];
    return side === 'left' ? !!state?.left : !!state?.right;
  }

  toggleConflictSide(chunkId: number, side: 'left' | 'right'): void {
    const prev = this.conflictSideState()[chunkId] ?? { left: false, right: false };
    const next = {
      left: side === 'left' ? !prev.left : prev.left,
      right: side === 'right' ? !prev.right : prev.right,
    };
    const resolution: ConflictResolution =
      next.left && next.right
        ? { kind: 'acceptBoth' }
        : next.left
          ? { kind: 'acceptLeft' }
          : next.right
            ? { kind: 'acceptRight' }
            : { kind: 'acceptBase' };
    void this.resolveMergeChunk(chunkId, resolution);
  }

  async resolveAllConflicts(kind: 'acceptLeft' | 'acceptRight'): Promise<void> {
    const current = this.mergeResult();
    for (const chunk of current.chunks) {
      if (chunk.kind === 'conflict' && chunk.resolvedLines === null) {
        await this.resolveMergeChunk(chunk.id, { kind });
      }
    }
  }

  recomputeMerge(): void {
    this.manualMergeEdited.set(false);
    this.mergeOverwriteWarning.set(null);
    this.conflictSideState.set({});
    void this.computeMerge(
      this.host.baseContent(),
      this.host.mergeLeftContent(),
      this.host.mergeRightContent(),
    );
  }

  onMergeOutputInput(event: Event): void {
    this.typedRevision += 1;
    this.manualMergeEdited.set(true);
    this.mergeOutputText.set((event.target as HTMLTextAreaElement).value);
  }

  async emitMergedOutput(): Promise<void> {
    const text = this.mergeOutputText();
    const targetPath = this.host.mergeTargetPath().trim();
    if (targetPath) {
      if (this.host.backend.saveTextFile) {
        await this.host.backend.saveTextFile(targetPath, text);
      }
      this.host.emitSaveFile({ side: 'merged', path: targetPath, content: text });
      this.host.setStatusBanner(`Saved merged output to ${targetPath}`);
    }
    this.host.emitMergedOutput(text);
  }

  async computeMerge(base: string, left: string, right: string): Promise<void> {
    const run = ++this.latestMerge;
    const typedBefore = this.typedRevision;
    const merged = await this.host.backend.mergeThreeWay(base, left, right);
    const rendered = await this.host.backend.applyNonConflicting(merged);
    if (run !== this.latestMerge) return;
    this.mergeResult.set(merged);
    this.mergeOverwriteWarning.set(null);
    this.conflictSideState.set({});
    if (this.typedRevision !== typedBefore) return;
    this.manualMergeEdited.set(false);
    this.mergeOutputText.set(rendered);
  }
}
