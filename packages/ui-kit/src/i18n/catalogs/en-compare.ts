import { I18nCatalog } from '../i18n.models';

/** Prompt 036: Compare with Clipboard (context menu, dialog, toasts, Rust limit errors). */
export const EN_COMPARE_CATALOG: I18nCatalog = {
  'compareClipboard.menu': 'Compare with Clipboard',
  'compareClipboard.title': 'Clipboard vs {file}',
  'compareClipboard.fromClipboard': 'From clipboard',
  'compareClipboard.selectionFrom': 'Selection from {file} ({folder})',
  'compareClipboard.selectionFromNoFolder': 'Selection from {file}',
  'compareClipboard.fileInFolder': '{file} ({folder})',
  'compareClipboard.info': '{lines, plural, one {# line} other {# lines}} · {size} · {eol}',
  'compareClipboard.eol.lf': 'LF',
  'compareClipboard.eol.crlf': 'CRLF',
  'compareClipboard.eol.cr': 'CR',
  'compareClipboard.eol.mixed': 'mixed line endings',
  'compareClipboard.eol.none': 'no line break',
  'compareClipboard.eol.mixedOnLoad': '{eol} (file had mixed line endings when opened)',
  'compareClipboard.size.bytes': '{value} B',
  'compareClipboard.size.kib': '{value} KB',
  'compareClipboard.size.mib': '{value} MB',
  'compareClipboard.loading': 'Computing differences...',
  'compareClipboard.differences': '{count, plural, one {# difference} other {# differences}}',
  'compareClipboard.position': 'Difference {index} of {count}',
  'compareClipboard.identical': 'Contents are identical',
  'compareClipboard.identicalEol':
    'Contents are identical (only the line endings differ: {left} vs. {right})',
  'compareClipboard.identicalIgnoring':
    'Contents are identical (whitespace or case differences ignored)',
  'compareClipboard.diffFailed': 'The differences could not be computed: {detail}',
  'compareClipboard.diffRegion': 'Clipboard comparison',
  'compareClipboard.toast.empty': 'The clipboard contains no text',
  'compareClipboard.toast.emptyDetail':
    'Copy some text first. Images and files cannot be compared.',
  'compareClipboard.toast.unavailable': 'The clipboard could not be read',
  'compareClipboard.toast.denied': 'Access to the clipboard was denied',
  'compareClipboard.toast.deniedDetail':
    'The system did not allow Dev Commander to read the clipboard. On macOS, allow it under System Settings > Privacy & Security > Paste from Other Apps, then try again.',
  'compareClipboard.busy': 'Reading the clipboard...',
  'compareClipboard.toast.noTextBuffer': 'No text file is open in the editor',
  'compareClipboard.toast.noTextBufferDetail': 'Open a text file to compare it with the clipboard.',
  'compareClipboard.toast.editorTooLarge': 'The editor text is too large to compare',
  'compareClipboard.toast.clipboardTooLarge': 'The clipboard text is too large to compare',
  'compareClipboard.toast.tooLargeBytes':
    '{size} (limit {limit}). Select a smaller section and try again.',
  'compareClipboard.toast.tooManyLines':
    '{lines} lines (limit {limit}). Select a smaller section and try again.',
  'compareClipboard.toast.clipboardTooLargeBytes': '{size} (limit {limit}).',
  'compareClipboard.toast.clipboardTooManyLines': '{lines} lines (limit {limit}).',
  'compareClipboard.toast.failed': 'Compare with Clipboard failed',
  'errors.compare.tooLarge':
    'The text is too large to compare ({size} bytes, limit {limit} bytes).',
  'errors.compare.tooManyLines':
    'The text has too many lines to compare ({lines} lines, limit {limit}).',
  'errors.compare.documentChanged': 'The editor content changed since the comparison was opened.',
  'errors.compare.readOnly': 'The file is read-only and cannot be modified.',
  'compareClipboard.applyToEditor': 'Apply to Editor',
  'compareClipboard.applying': 'Applying...',
  'compareClipboard.applied': 'Changes applied to editor',
  'compareClipboard.noChangesApplied': 'No changes applied',
  'compareClipboard.modified': 'Modified',
  'compareClipboard.applyHunkToRight': 'Apply block {index} from clipboard to editor',
  'compareClipboard.jumpToSource': 'Jump to Source (F4)',
  'compareClipboard.syncScroll': 'Synchronize Scrolling',
  'compareClipboard.refresh': 'Refresh',
  'compareClipboard.stale.title': 'The editor content has changed',
  'compareClipboard.stale.wholeDoc':
    'Applying changes is disabled. Refresh to compare against the latest editor text.',
  'compareClipboard.stale.selection':
    'The compared selection is outdated and can no longer be applied. Close the dialog and start a new comparison.',
  'compareClipboard.stale.jumpNote': 'The comparison was outdated; jumped to line {line}.',
  'compareClipboard.locked.readOnly': 'Applying changes is disabled: the file is read-only.',
  'compareClipboard.locked.readOnly.manualToggle':
    'Applying changes is disabled: the buffer is locked as read-only.',
  'compareClipboard.locked.readOnly.osPermission':
    'Applying changes is disabled: the file is read-only on disk.',
  'compareClipboard.locked.readOnly.libraryPath':
    'Applying changes is disabled: library files are read-only.',
  'compareClipboard.locked.readOnly.binaryAsset':
    'Applying changes is disabled: binary assets are read-only.',
  'compareClipboard.locked.closed':
    'Applying changes is disabled: the file was closed in the editor.',
  'compareClipboard.locked.noPermission':
    'Applying changes is disabled: editing is not permitted in this window.',
  'compareClipboard.locked.multiRange':
    'Applying changes is disabled: only a single selection or the whole file can be written back.',
  'compareClipboard.discard.title': 'Discard changes?',
  'compareClipboard.discard.message':
    'You have unapplied changes in the comparison view. Discard them and continue?',
  'compareClipboard.discard.confirm': 'Discard',
  'compareClipboard.applyFailed': 'Changes could not be applied: {detail}',
};
