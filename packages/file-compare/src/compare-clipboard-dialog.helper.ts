import type { DiffOptions } from './diff-backend.api';
import type { FileCompareDiffState, FileComparePaneMeta } from './file-compare.models';

/** Line ending of one side, as reported by Rust `CompareEol`. */
export type CompareClipboardEol = 'lf' | 'crlf' | 'cr' | 'mixed' | 'none';

export interface CompareClipboardSide {
  readonly text: string;
  readonly byteLen: number;
  readonly lineCount: number;
  readonly eol: CompareClipboardEol;
  /** The file mixed line endings when it was opened (normalized to `eol` by the editor). */
  readonly mixedEolOnLoad?: boolean;
}

/** 1-based editor position (matches Rust `EditorPosition`). */
export interface CompareClipboardPosition {
  readonly line: number;
  readonly column: number;
}

/** Read-only reason reported by Rust `ReadOnlyReason` / `CompareSource`. */
export type CompareClipboardReadOnlyReason =
  'manualToggle' | 'osPermission' | 'libraryPath' | 'binaryAsset';

/** Why applying changes back to the editor is locked in the dialog (Prompt 037). */
export type CompareClipboardLockReason =
  | { readonly kind: 'readOnly'; readonly readOnlyReason?: CompareClipboardReadOnlyReason | null }
  | { readonly kind: 'closed' }
  | { readonly kind: 'noPermission' }
  | { readonly kind: 'multiRange' };

/** Outcome returned by the host `applyHandler` when clicking `Apply to Editor` (Prompt 037). */
export type CompareClipboardApplyResponse =
  | {
      readonly kind: 'applied';
      readonly changed: boolean;
      readonly text: string;
      readonly revision: number;
      readonly end: CompareClipboardPosition;
      readonly lineCount: number;
      readonly byteLen: number;
      readonly eol: CompareClipboardEol;
    }
  | { readonly kind: 'conflict' }
  | { readonly kind: 'readOnly'; readonly readOnlyReason?: CompareClipboardReadOnlyReason | null }
  | { readonly kind: 'closed' }
  | { readonly kind: 'noPermission' }
  | { readonly kind: 'failed'; readonly message: string };

/** Input of `CompareClipboardDialogComponent` (Prompts 036 / 037); built by the host from the outcome. */
export interface CompareClipboardDialogData {
  /** Tab title of the buffer (file name, or the title of an unnamed buffer). */
  readonly fileName: string;
  /** Absolute path of the file; `null` for unnamed buffers. */
  readonly filePath: string | null;
  /** `true` when a selection was compared, `false` for the whole document. */
  readonly selection: boolean;
  /** 1-based document line of the first compared editor line. */
  readonly startLine: number;
  /** `false` for several selections on non-adjacent lines: the editor side is numbered from 1. */
  readonly lineNumbersExact: boolean;
  readonly editor: CompareClipboardSide;
  readonly clipboard: CompareClipboardSide;
  /** Target buffer id in the editor backend (Prompt 037). */
  readonly bufferId?: string;
  /** Pane that originated the comparison (Prompt 037). */
  readonly viewId?: 'primary' | 'secondary';
  /** `Document::revision()` captured when the snapshot was taken (Prompt 037). */
  readonly revision?: number;
  /** Exact 1-based range start in the editor buffer (Prompt 037). */
  readonly start?: CompareClipboardPosition;
  /** Exact 1-based range end in the editor buffer (Prompt 037). */
  readonly end?: CompareClipboardPosition;
  /** `false` for multi-caret/block selections that cannot be replaced as one range (Prompt 037). */
  readonly singleRange?: boolean;
  /** Read-only state captured at snapshot time (Prompt 037). */
  readonly readOnly?: boolean;
  /** Detailed read-only reason at snapshot time (Prompt 037). */
  readonly readOnlyReason?: CompareClipboardReadOnlyReason | null;
  /** `false` when the host window does not permit writing back to the editor (Prompt 037). */
  readonly canApply?: boolean;
}

export type CompareClipboardTranslate = (
  key: string,
  params?: Readonly<Record<string, string | number>>,
) => string;

/** Longest folder text shown in the right head before it is shortened in the middle. */
export const MAX_FOLDER_LABEL_CHARS = 64;

/** Parent folder of `path` (either separator), or `''` when there is none. */
export function folderOf(path: string | null): string {
  if (!path) return '';
  const cut = Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\'));
  if (cut < 0) return '';
  if (cut === 0) return path.slice(0, 1);
  return path.slice(0, cut);
}

/** Shortens `text` in the middle (`start...end` with an ellipsis character) to at most `max` characters. */
export function middleTruncate(text: string, max = MAX_FOLDER_LABEL_CHARS): string {
  const chars = Array.from(text);
  if (chars.length <= max) return text;
  const keep = max - 1;
  const head = Math.ceil(keep / 2);
  const tail = keep - head;
  return `${chars.slice(0, head).join('')}\u2026${chars.slice(chars.length - tail).join('')}`;
}

/** Localized size (`340 B`, `1.2 KB`, `1.0 MB`). */
export function formatCompareSize(
  bytes: number,
  t: CompareClipboardTranslate,
  formatNumber: (value: number, options?: Intl.NumberFormatOptions) => string,
): string {
  if (bytes < 1024) {
    return t('compareClipboard.size.bytes', { value: formatNumber(bytes) });
  }
  const oneDecimal = { minimumFractionDigits: 1, maximumFractionDigits: 1 };
  if (bytes < 1024 * 1024) {
    return t('compareClipboard.size.kib', { value: formatNumber(bytes / 1024, oneDecimal) });
  }
  return t('compareClipboard.size.mib', {
    value: formatNumber(bytes / (1024 * 1024), oneDecimal),
  });
}

/** Localized line-ending label. */
export function eolLabel(eol: CompareClipboardEol, t: CompareClipboardTranslate): string {
  switch (eol) {
    case 'lf':
      return t('compareClipboard.eol.lf');
    case 'crlf':
      return t('compareClipboard.eol.crlf');
    case 'cr':
      return t('compareClipboard.eol.cr');
    case 'mixed':
      return t('compareClipboard.eol.mixed');
    default:
      return t('compareClipboard.eol.none');
  }
}

/** Info line of one side: lines, size and line ending. */
export function sideInfo(
  side: CompareClipboardSide,
  t: CompareClipboardTranslate,
  formatNumber: (value: number, options?: Intl.NumberFormatOptions) => string,
): string {
  const eol = eolLabel(side.eol, t);
  return t('compareClipboard.info', {
    lines: side.lineCount,
    size: formatCompareSize(side.byteLen, t, formatNumber),
    eol: side.mixedEolOnLoad ? t('compareClipboard.eol.mixedOnLoad', { eol }) : eol,
  });
}

export interface CompareClipboardView {
  readonly title: string;
  readonly leftLabel: string;
  readonly rightLabel: string;
  readonly paneMeta: FileComparePaneMeta;
}

/** Title, heads and pane extras exactly as in the WebStorm template (clipboard left). */
export function buildCompareClipboardView(
  data: CompareClipboardDialogData,
  t: CompareClipboardTranslate,
  formatNumber: (value: number, options?: Intl.NumberFormatOptions) => string,
): CompareClipboardView {
  const file = data.fileName;
  const folder = middleTruncate(folderOf(data.filePath));
  let rightLabel: string;
  if (data.selection) {
    rightLabel = folder
      ? t('compareClipboard.selectionFrom', { file, folder })
      : t('compareClipboard.selectionFromNoFolder', { file });
  } else {
    rightLabel = folder ? t('compareClipboard.fileInFolder', { file, folder }) : file;
  }
  return {
    title: t('compareClipboard.title', { file }),
    leftLabel: t('compareClipboard.fromClipboard'),
    rightLabel,
    paneMeta: {
      left: { info: sideInfo(data.clipboard, t, formatNumber), iconPath: 'clipboard.txt' },
      right: {
        info: sideInfo(data.editor, t, formatNumber),
        tooltip: data.filePath ?? file,
        iconPath: data.filePath ?? file,
        lineNumberOffset: data.lineNumbersExact ? Math.max(0, data.startLine - 1) : 0,
        dirtyLabel: t('compareClipboard.modified'),
      },
      applyHunkToRightLabel: (index) => t('compareClipboard.applyHunkToRight', { index }),
    },
  };
}

/** Human-readable localized reason why applying changes to the editor is locked (Prompt 037). */
export function formatCompareLockReason(
  reason: CompareClipboardLockReason,
  t: CompareClipboardTranslate,
): string {
  switch (reason.kind) {
    case 'closed':
      return t('compareClipboard.locked.closed');
    case 'noPermission':
      return t('compareClipboard.locked.noPermission');
    case 'multiRange':
      return t('compareClipboard.locked.multiRange');
    case 'readOnly':
      switch (reason.readOnlyReason) {
        case 'manualToggle':
          return t('compareClipboard.locked.readOnly.manualToggle');
        case 'osPermission':
          return t('compareClipboard.locked.readOnly.osPermission');
        case 'libraryPath':
          return t('compareClipboard.locked.readOnly.libraryPath');
        case 'binaryAsset':
          return t('compareClipboard.locked.readOnly.binaryAsset');
        default:
          return t('compareClipboard.locked.readOnly');
      }
  }
}

/** Text of the live status region: loading, error, identical, or `N differences - i of N`. */
export function compareClipboardStatus(
  state: FileCompareDiffState | null,
  hunkCount: number,
  activeIndex: number,
  options: DiffOptions | null,
  t: CompareClipboardTranslate,
  eols?: { readonly left: CompareClipboardEol; readonly right: CompareClipboardEol },
): string {
  if (!state || state.status === 'pending') {
    return t('compareClipboard.loading');
  }
  if (state.status === 'error') {
    return t('compareClipboard.diffFailed', { detail: state.message });
  }
  if (hunkCount === 0) {
    const ignoring = options !== null && (options.whitespace !== 'exact' || options.ignoreCase);
    if (ignoring) return t('compareClipboard.identicalIgnoring');
    // `ignoreEol` (default on) hides line-ending-only differences: say so instead of hiding it.
    if (eols && eols.left !== 'none' && eols.right !== 'none' && eols.left !== eols.right) {
      return t('compareClipboard.identicalEol', {
        left: eolLabel(eols.left, t),
        right: eolLabel(eols.right, t),
      });
    }
    return t('compareClipboard.identical');
  }
  const index = Math.min(Math.max(0, activeIndex), hunkCount - 1) + 1;
  return `${t('compareClipboard.differences', { count: hunkCount })} \u00b7 ${t(
    'compareClipboard.position',
    { index, count: hunkCount },
  )}`;
}
