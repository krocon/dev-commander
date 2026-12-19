import { Injectable, computed, signal } from '@angular/core';
import type {
  CompareClipboardApplyResponse,
  CompareClipboardDialogData,
  CompareClipboardEol,
  CompareClipboardReadOnlyReason,
} from '@dev-commander/file-compare';
import {
  type CompareWithClipboardOutcome,
  type EditorPosition,
  type EditorViewId,
  parseCompareApplyError,
} from '@dev-commander/super-editor/core';
import { ActionCatalogService } from '@dev-commander/ui-kit';
import { WorkbenchHost } from './workbench-host.token';

/** Delay before the busy hint appears (snapshot + read normally finish well before). */
export const CLIPBOARD_COMPARE_BUSY_DELAY_MS = 250;

interface ActiveCompareTarget {
  readonly bufferId: string;
  readonly viewId: EditorViewId;
  readonly start: EditorPosition;
  end: EditorPosition;
  revision: number;
}

function parseReadOnlyReason(value: string | null): CompareClipboardReadOnlyReason | null {
  switch (value) {
    case 'manualToggle':
    case 'manual toggle':
      return 'manualToggle';
    case 'osPermission':
    case 'OS read-only file':
      return 'osPermission';
    case 'libraryPath':
    case 'library/vendor path':
      return 'libraryPath';
    case 'binaryAsset':
    case 'binary image asset':
      return 'binaryAsset';
    default:
      return null;
  }
}

function normalizeTextToCompareEol(text: string, eol: CompareClipboardEol): string {
  const lf = text.replace(/\r\n/g, '\n').replace(/\r/g, '\n');
  if (eol === 'crlf') return lf.replace(/\n/g, '\r\n');
  if (eol === 'cr') return lf.replace(/\n/g, '\r');
  return lf;
}

/**
 * Host side of `Compare with Clipboard` (Prompts 036 & 037). Every entry point (editor context
 * menu, action `editor.compareWithClipboard` from the palette/keymap, native `View` menu) ends in
 * the editor's `compareWithClipboard()`, whose outcome arrives here: problems become a toast, a
 * `ready` outcome opens the dialog (loaded on demand by the modals host). The bottom-dock compare
 * slot (`compare*` signals) is never touched. Clipboard text lives only in `request` and is
 * dropped when the dialog closes.
 *
 * Prompt 037 observes the target buffer's live revision, read-only state, and closed state from
 * existing editor frame/buffer signals (zero IPC polling), routes `Apply to Editor` through
 * `editor_apply_compare_result`, refreshes whole-document snapshots without re-reading the system
 * clipboard, and implements `Jump to Source`.
 */
@Injectable({ providedIn: 'root' })
export class WorkbenchClipboardCompareService {
  private wb!: WorkbenchHost;
  readonly request = signal<CompareClipboardDialogData | null>(null);
  private activeTarget: ActiveCompareTarget | null = null;
  private busyTimer: ReturnType<typeof setTimeout> | null = null;
  private busyToastId: number | null = null;

  /** Live buffer summary observed from `SuperEditorComponent.buffers()` without IPC polling. */
  private readonly liveBuffer = computed(() => {
    const req = this.request();
    const editor = this.wb?.editorRef();
    if (!req?.bufferId || !editor) return null;
    return editor.buffers().find((b) => b.id === req.bufferId) ?? null;
  });

  /** Live viewport frame of the compared pane when the compared buffer is currently visible. */
  private readonly liveFrame = computed(() => {
    const req = this.request();
    const editor = this.wb?.editorRef();
    if (!req?.bufferId || !editor) return null;
    const viewId = req.viewId ?? 'primary';
    if (
      viewId === 'secondary' &&
      editor.splitEnabled() &&
      editor.secondaryBufferId() === req.bufferId
    ) {
      return editor.secondaryFrame();
    }
    if (editor.activeBufferId() === req.bufferId) {
      return editor.primaryFrame();
    }
    return null;
  });

  readonly bufferClosed = computed<boolean>(() => {
    const req = this.request();
    if (!req?.bufferId || !this.wb?.editorRef()) return false;
    return this.liveBuffer() === null;
  });

  readonly liveRevision = computed<number | null>(() => this.liveFrame()?.documentRevision ?? null);

  readonly liveReadOnly = computed<boolean | null>(() => {
    const frame = this.liveFrame();
    if (frame && frame.readOnly !== undefined) return frame.readOnly;
    return this.liveBuffer()?.readOnly ?? null;
  });

  readonly liveReadOnlyReason = computed<CompareClipboardReadOnlyReason | null>(
    () => this.liveFrame()?.readOnlyReason ?? null,
  );

  attach(host: WorkbenchHost): void {
    this.wb = host;
  }

  registerActions(catalog: ActionCatalogService): void {
    catalog.registerHandler('editor.compareWithClipboard', () => this.run());
  }

  /** Action entry: same logic as the context menu; without an editor an honest toast. */
  run(): void {
    const editor = this.wb.editorRef();
    if (!editor) {
      this.onOutcome({ kind: 'noTextBuffer' });
      return;
    }
    void editor.compareWithClipboard();
  }

  /**
   * Visible state while snapshot and clipboard read run (2.D.7): after a short delay (e.g. a
   * macOS privacy prompt) a persistent hint appears and disappears with the outcome.
   */
  onBusy(busy: boolean): void {
    if (this.busyTimer !== null) {
      clearTimeout(this.busyTimer);
      this.busyTimer = null;
    }
    if (busy) {
      this.busyTimer = setTimeout(() => {
        this.busyTimer = null;
        this.busyToastId = this.wb.toastService.show(this.wb.i18n.t('compareClipboard.busy'), {
          severity: 'info',
          durationMs: 0,
        });
      }, CLIPBOARD_COMPARE_BUSY_DELAY_MS);
      return;
    }
    if (this.busyToastId !== null) {
      this.wb.toastService.dismiss(this.busyToastId);
      this.busyToastId = null;
    }
  }

  onOutcome(outcome: CompareWithClipboardOutcome): void {
    const t = (key: string, params?: Readonly<Record<string, string | number>>) =>
      this.wb.i18n.t(key, params);
    const toast = (title: string, detail?: string) =>
      this.wb.toastService.show(title, { detail, severity: 'warning', durationMs: 6000 });
    switch (outcome.kind) {
      case 'ready': {
        const viewId: EditorViewId = outcome.viewId ?? 'primary';
        this.activeTarget = {
          bufferId: outcome.bufferId,
          viewId,
          start: outcome.source.start,
          end: outcome.source.end,
          revision: outcome.source.revision,
        };
        this.request.set({
          fileName: outcome.fileName,
          filePath: outcome.filePath,
          selection: !outcome.source.wholeDocument,
          startLine: outcome.source.startLine,
          lineNumbersExact: outcome.source.lineNumbersExact,
          bufferId: outcome.bufferId,
          viewId,
          revision: outcome.source.revision,
          start: outcome.source.start,
          end: outcome.source.end,
          singleRange: outcome.source.singleRange,
          readOnly: outcome.source.readOnly,
          readOnlyReason: outcome.source.readOnlyReason ?? null,
          canApply: true,
          editor: {
            text: outcome.source.text,
            byteLen: outcome.source.byteLen,
            lineCount: outcome.source.lineCount,
            eol: outcome.source.eol,
            mixedEolOnLoad: outcome.source.mixedEolOnLoad,
          },
          clipboard: {
            text: outcome.clipboard.text,
            byteLen: outcome.clipboard.byteLen,
            lineCount: outcome.clipboard.lineCount,
            eol: outcome.clipboard.eol,
          },
        });
        return;
      }
      case 'clipboardEmpty':
        toast(t('compareClipboard.toast.empty'), t('compareClipboard.toast.emptyDetail'));
        return;
      case 'clipboardUnavailable':
        if (outcome.denied) {
          toast(t('compareClipboard.toast.denied'), t('compareClipboard.toast.deniedDetail'));
        } else {
          toast(t('compareClipboard.toast.unavailable'), outcome.reason);
        }
        return;
      case 'noTextBuffer':
        toast(
          t('compareClipboard.toast.noTextBuffer'),
          t('compareClipboard.toast.noTextBufferDetail'),
        );
        return;
      case 'tooLarge':
        toast(...this.tooLargeMessage(outcome, t));
        return;
      case 'failed':
        this.wb.toastService.show(t('compareClipboard.toast.failed'), {
          detail: outcome.message,
          severity: 'error',
        });
        return;
    }
  }

  /**
   * Explicit `Apply to Editor` handler (Prompt 037): writes the edited working copy back to the
   * editor buffer under `expectedRevision`, updating our tracked `end` and `revision` on success.
   */
  readonly applyWorkingCopy = async (text: string): Promise<CompareClipboardApplyResponse> => {
    const editor = this.wb?.editorRef();
    const target = this.activeTarget;
    if (!editor || !target || this.bufferClosed()) {
      return { kind: 'closed' };
    }
    try {
      const res = await editor.applyCompareResult(
        target.bufferId,
        target.start,
        target.end,
        text,
        target.revision,
        target.viewId,
      );
      target.end = res.end;
      target.revision = res.revision;
      return {
        kind: 'applied',
        changed: res.changed,
        text: normalizeTextToCompareEol(text, res.eol),
        revision: res.revision,
        end: res.end,
        lineCount: res.lineCount,
        byteLen: res.byteLen,
        eol: res.eol,
      };
    } catch (err) {
      const parsed = parseCompareApplyError(err);
      switch (parsed.kind) {
        case 'documentChanged':
          return { kind: 'conflict' };
        case 'readOnly':
          return {
            kind: 'readOnly',
            readOnlyReason:
              parseReadOnlyReason(parsed.reasonCode ?? null) ?? parseReadOnlyReason(parsed.reason),
          };
        case 'notFound':
          return { kind: 'closed' };
        case 'noPermission':
          return { kind: 'noPermission' };
        default:
          return { kind: 'failed', message: parsed.message };
      }
    }
  };

  /**
   * Whole-document stale refresh (Prompt 037): reloads the latest editor text for the same buffer
   * while keeping the already captured clipboard snapshot (never re-reads the system clipboard).
   */
  readonly refreshSnapshot = async (): Promise<CompareClipboardDialogData | null> => {
    const editor = this.wb?.editorRef();
    const req = this.request();
    const target = this.activeTarget;
    if (!editor || !req || !target || req.selection || this.bufferClosed()) {
      return null;
    }
    const fresh = await editor.backend.getCompareSource(target.bufferId, target.viewId);
    this.activeTarget = {
      bufferId: target.bufferId,
      viewId: target.viewId,
      start: fresh.start,
      end: fresh.end,
      revision: fresh.revision,
    };
    if (
      editor.splitEnabled() &&
      (editor.secondaryBufferId() === target.bufferId ||
        (editor.secondaryBufferId() === null && editor.activeBufferId() === target.bufferId))
    ) {
      await editor.viewportSyncSvc.refreshSecondaryFrame();
      const secFrame = editor.secondaryFrame();
      if (secFrame) {
        editor.viewportSyncSvc.syncBufferSummaryFromFrame(target.bufferId, secFrame);
      }
    }
    if (editor.activeBufferId() === target.bufferId) {
      await editor.buffersSvc.refreshPrimaryFrame();
      const priFrame = editor.primaryFrame();
      if (priFrame) {
        editor.viewportSyncSvc.syncBufferSummaryFromFrame(target.bufferId, priFrame);
      }
    }
    return {
      ...req,
      selection: !fresh.wholeDocument,
      startLine: fresh.startLine,
      lineNumbersExact: fresh.lineNumbersExact,
      revision: fresh.revision,
      start: fresh.start,
      end: fresh.end,
      singleRange: fresh.singleRange,
      readOnly: fresh.readOnly,
      readOnlyReason: fresh.readOnlyReason ?? null,
      editor: {
        text: fresh.text,
        byteLen: fresh.byteLen,
        lineCount: fresh.lineCount,
        eol: fresh.eol,
        mixedEolOnLoad: fresh.mixedEolOnLoad,
      },
    };
  };

  /**
   * `Jump to Source` (Prompt 037): closes the dialog, positions the editor caret on the target
   * document line and scrolls it into view; announces a note when the comparison was stale.
   */
  async jumpToSource(evt: { readonly line: number; readonly stale: boolean }): Promise<void> {
    const editor = this.wb?.editorRef();
    const target = this.activeTarget;
    this.request.set(null);
    this.activeTarget = null;
    if (editor && target) {
      const jumpedLine = await editor.jumpToCompareSource(target.bufferId, evt.line, target.viewId);
      if (jumpedLine !== null && evt.stale) {
        this.wb.toastService.show(
          this.wb.i18n.t('compareClipboard.stale.jumpNote', { line: jumpedLine }),
          { severity: 'info', durationMs: 4000 },
        );
      }
      return;
    }
    queueMicrotask(() => this.wb.editorRef()?.focusImeInput());
  }

  /** Drops the comparison (texts included) and gives the focus back to the editor. */
  close(): void {
    this.request.set(null);
    this.activeTarget = null;
    queueMicrotask(() => this.wb.editorRef()?.focusImeInput());
  }

  private tooLargeMessage(
    outcome: Extract<CompareWithClipboardOutcome, { kind: 'tooLarge' }>,
    t: (key: string, params?: Readonly<Record<string, string | number>>) => string,
  ): [string, string] {
    const fmt = (value: number) => this.wb.i18n.formatNumber(value);
    const size = (bytes: number) => t('compareClipboard.size.bytes', { value: fmt(bytes) });
    if (outcome.side === 'editor') {
      const detail =
        outcome.unit === 'bytes'
          ? t('compareClipboard.toast.tooLargeBytes', {
              size: size(outcome.size),
              limit: size(outcome.limit),
            })
          : t('compareClipboard.toast.tooManyLines', {
              lines: fmt(outcome.size),
              limit: fmt(outcome.limit),
            });
      return [t('compareClipboard.toast.editorTooLarge'), detail];
    }
    const detail =
      outcome.unit === 'bytes'
        ? t('compareClipboard.toast.clipboardTooLargeBytes', {
            size: size(outcome.size),
            limit: size(outcome.limit),
          })
        : t('compareClipboard.toast.clipboardTooManyLines', {
            lines: fmt(outcome.size),
            limit: fmt(outcome.limit),
          });
    return [t('compareClipboard.toast.clipboardTooLarge'), detail];
  }
}
