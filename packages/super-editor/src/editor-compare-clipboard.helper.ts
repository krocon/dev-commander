import type { EditorBackendApi } from './editor-backend.models';
import {
  CompareWithClipboardOutcome,
  EditorCompareSource,
  SystemClipboardRead,
  describeCompareError,
  parseCompareLimitError,
} from './editor-compare-clipboard.models';
import type { CompareWithClipboardTarget } from './editor-compare-clipboard-target.helper';

export interface CompareWithClipboardDeps {
  /** Text buffer of the pane the action targets; `null` when there is none. */
  readonly target: CompareWithClipboardTarget | null;
  readonly backend: Pick<EditorBackendApi, 'getCompareSource'>;
  readonly readClipboard: () => Promise<SystemClipboardRead>;
}

/**
 * Assembles `Compare with Clipboard` (Prompt 036): first the atomic editor snapshot (state at the
 * moment of the action), then - only if that succeeded - the honest clipboard read. Every
 * problem becomes a named outcome; nothing throws and nothing falls back silently.
 */
export async function gatherCompareWithClipboard(
  deps: CompareWithClipboardDeps,
): Promise<CompareWithClipboardOutcome> {
  const target = deps.target;
  if (!target) {
    return { kind: 'noTextBuffer' };
  }
  let source: EditorCompareSource;
  try {
    source = await deps.backend.getCompareSource(target.buffer.id, target.viewId);
  } catch (err) {
    const exceeded = parseCompareLimitError(err);
    return exceeded
      ? { kind: 'tooLarge', ...exceeded }
      : { kind: 'failed', message: describeCompareError(err) };
  }
  let clipboard: SystemClipboardRead;
  try {
    clipboard = await deps.readClipboard();
  } catch (err) {
    const exceeded = parseCompareLimitError(err);
    return exceeded
      ? { kind: 'tooLarge', ...exceeded }
      : { kind: 'clipboardUnavailable', reason: describeCompareError(err), denied: false };
  }
  if (clipboard.kind === 'empty') {
    return { kind: 'clipboardEmpty' };
  }
  if (clipboard.kind === 'unavailable') {
    return { kind: 'clipboardUnavailable', reason: clipboard.reason, denied: clipboard.denied };
  }
  return {
    kind: 'ready',
    bufferId: target.buffer.id,
    viewId: target.viewId,
    fileName: target.buffer.title,
    filePath: target.buffer.path,
    language: target.buffer.language,
    source,
    clipboard,
  };
}
