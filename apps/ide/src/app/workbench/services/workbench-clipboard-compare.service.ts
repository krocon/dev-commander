import { Injectable, signal } from '@angular/core';
import type { CompareClipboardDialogData } from '@dev-commander/file-compare';
import type { CompareWithClipboardOutcome } from '@dev-commander/super-editor/core';
import { ActionCatalogService } from '@dev-commander/ui-kit';
import { WorkbenchHost } from './workbench-host.token';

/**
 * Host side of `Compare with Clipboard` (Prompt 036). Every entry point (editor context menu,
 * action `editor.compareWithClipboard` from the palette/keymap, native `View` menu) ends in the
 * editor's `compareWithClipboard()`, whose outcome arrives here: problems become a toast, a
 * `ready` outcome opens the dialog (loaded on demand by the modals host). The bottom-dock compare
 * slot (`compare*` signals) is never touched. Clipboard text lives only in `request` and is
 * dropped when the dialog closes.
 */
@Injectable({ providedIn: 'root' })
export class WorkbenchClipboardCompareService {
  private wb!: WorkbenchHost;
  readonly request = signal<CompareClipboardDialogData | null>(null);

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

  onOutcome(outcome: CompareWithClipboardOutcome): void {
    const t = (key: string, params?: Readonly<Record<string, string | number>>) =>
      this.wb.i18n.t(key, params);
    const toast = (title: string, detail?: string) =>
      this.wb.toastService.show(title, { detail, severity: 'warning', durationMs: 6000 });
    switch (outcome.kind) {
      case 'ready':
        this.request.set({
          fileName: outcome.fileName,
          filePath: outcome.filePath,
          selection: !outcome.source.wholeDocument,
          startLine: outcome.source.startLine,
          editor: {
            text: outcome.source.text,
            byteLen: outcome.source.byteLen,
            lineCount: outcome.source.lineCount,
            eol: outcome.source.eol,
          },
          clipboard: {
            text: outcome.clipboard.text,
            byteLen: outcome.clipboard.byteLen,
            lineCount: outcome.clipboard.lineCount,
            eol: outcome.clipboard.eol,
          },
        });
        return;
      case 'clipboardEmpty':
        toast(t('compareClipboard.toast.empty'), t('compareClipboard.toast.emptyDetail'));
        return;
      case 'clipboardUnavailable':
        toast(t('compareClipboard.toast.unavailable'), outcome.reason);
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

  /** Drops the comparison (texts included) and gives the focus back to the editor. */
  close(): void {
    this.request.set(null);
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
