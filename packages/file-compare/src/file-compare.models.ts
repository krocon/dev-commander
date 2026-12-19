import { InjectionToken } from '@angular/core';
import { DcIconTone, SvgPrimitive } from '@dev-commander/ui-kit';
import {
  DiffHunk,
  DiffLine,
  DiffLineKind,
  DirDiffEntry,
  DirDiffFilter,
  FullDiffResult,
  MergeResult,
  SideBySideRow,
} from './diff-backend.api';
import { DiffSyntaxToken } from './diff-syntax.helper';
import type { FileCompareComponent } from './file-compare.component';

export type FileCompareHost = FileCompareComponent;

export const FILE_COMPARE_HOST = new InjectionToken<FileCompareHost>('FILE_COMPARE_HOST');

/** Display-only extras of one side (Prompt 036 / 037): info line, tooltip, line-number offset. */
export interface FileComparePaneSideMeta {
  /** Shown under the side's label (e.g. `12 lines · 340 B · LF`). */
  readonly info?: string;
  /** Tooltip of the label (e.g. the full path). */
  readonly tooltip?: string;
  /** Path used for the file-type icon (labels are not paths). */
  readonly iconPath?: string;
  /** Added to the displayed line numbers only; hunks and edit keys keep raw lines. */
  readonly lineNumberOffset?: number;
  /** Localized badge shown in embedded headers when the side has unsaved working changes. */
  readonly dirtyLabel?: string;
}

export interface FileComparePaneMeta {
  readonly left?: FileComparePaneSideMeta;
  readonly right?: FileComparePaneSideMeta;
  /** Localized aria-label/tooltip builder for `>>` (apply left hunk to right), 1-based hunk index. */
  readonly applyHunkToRightLabel?: (index: number) => string;
}

/** State of the two-way diff for the current inputs. */
export type FileCompareDiffState =
  | { readonly status: 'pending' }
  | { readonly status: 'ready' }
  | { readonly status: 'error'; readonly message: string };

export interface FileCompareSaveEvent {
  readonly side: 'left' | 'right' | 'merged';
  readonly path: string;
  readonly content: string;
}

export interface DiffInlineReviewComment {
  readonly id: string;
  readonly filePath: string;
  readonly line: number;
  readonly severity: 'critical' | 'high' | 'medium' | 'low';
  readonly category: string;
  readonly title: string;
  readonly message: string;
  readonly suggestedFix?: string | null;
}

export interface CompareUndoSnapshot {
  readonly leftContent: string;
  readonly rightContent: string;
  readonly leftPath: string;
  readonly rightPath: string;
  readonly leftDirty: boolean;
  readonly rightDirty: boolean;
  readonly mergeResult: MergeResult;
  readonly mergeOutputText: string;
  readonly conflictSideState: Readonly<
    Record<number, { readonly left: boolean; readonly right: boolean }>
  >;
  readonly manualMergeEdited: boolean;
}

export type DisplaySideBySideItem =
  | { readonly kind: 'row'; readonly rawIndex: number; readonly row: SideBySideRow }
  | { readonly kind: 'skip'; readonly rawStartIndex: number; readonly skippedCount: number };

export type DisplayUnifiedItem =
  | { readonly kind: 'line'; readonly rawIndex: number; readonly line: DiffLine }
  | { readonly kind: 'skip'; readonly rawStartIndex: number; readonly skippedCount: number };

export interface IndexedSideBySideRow {
  readonly index: number;
  readonly skipCount: number | null;
  readonly rawStartIndex: number;
  readonly row: SideBySideRow | null;
  readonly leftSyntax: readonly DiffSyntaxToken[];
  readonly rightSyntax: readonly DiffSyntaxToken[];
}

export interface IndexedUnifiedLine {
  readonly index: number;
  readonly skipCount: number | null;
  readonly rawStartIndex: number;
  readonly line: DiffLine | null;
  readonly syntax: readonly DiffSyntaxToken[];
}

export const COLLAPSE_CONTEXT_LINES = 3;
export const COLLAPSE_MIN_GAP = 7;

export function formatBinaryHexPreview(text: string, maxBytes = 128): string {
  const bytes = new TextEncoder().encode(text.slice(0, maxBytes));
  const lines: string[] = [];
  for (let offset = 0; offset < bytes.length; offset += 16) {
    const slice = bytes.subarray(offset, Math.min(offset + 16, bytes.length));
    const addr = offset.toString(16).padStart(8, '0');
    const hex = Array.from(slice, (b) => b.toString(16).padStart(2, '0')).join(' ');
    const ascii = Array.from(slice, (b) =>
      b >= 32 && b < 127 ? String.fromCharCode(b) : '.',
    ).join('');
    lines.push(`${addr}  ${hex.padEnd(47, ' ')}  |${ascii}|`);
  }
  return lines.join('\n') || '(empty)';
}

export type CompareViewMode = 'sideBySide' | 'unified' | 'merge' | 'folder';

export interface InlineEditState {
  readonly side: 'left' | 'right';
  readonly lineNumber: number;
  readonly draft: string;
}

export interface HunkConnectorGeometry {
  readonly hunk: DiffHunk;
  readonly pathData: string;
  readonly buttonTopPx: number;
  readonly startRowIndex: number;
  readonly kind: DiffLineKind;
}

export interface FolderGridRow {
  readonly relPath: string;
  readonly statusLabel: string;
  readonly leftSizeLabel: string;
  readonly rightSizeLabel: string;
  readonly hashStatus: string;
  readonly entry: DirDiffEntry;
}

export const ROW_HEIGHT_PX = 22;
export const GUTTER_WIDTH_PX = 56;
export const SVG_NS = 'http://www.w3.org/2000/svg';

export function iconToneToCssVar(tone: DcIconTone): string {
  switch (tone) {
    case 'muted':
      return 'var(--dc-text-muted)';
    case 'accent':
      return 'var(--dc-accent)';
    case 'success':
      return 'var(--dc-success)';
    case 'warning':
      return 'var(--dc-warning)';
    case 'danger':
      return 'var(--dc-danger)';
    case 'type':
      return 'var(--syn-type)';
    case 'property':
      return 'var(--syn-property)';
    case 'function':
      return 'var(--syn-function)';
    case 'keyword':
      return 'var(--syn-keyword)';
    case 'default':
      return 'currentColor';
  }
}

export function createRegistrySvg(
  primitives: readonly SvgPrimitive[],
  color: string,
  size = 14,
): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, 'svg');
  svg.setAttribute('viewBox', '0 0 16 16');
  svg.setAttribute('width', String(size));
  svg.setAttribute('height', String(size));
  svg.setAttribute('fill', 'none');
  svg.setAttribute('stroke-linecap', 'round');
  svg.setAttribute('stroke-linejoin', 'round');
  svg.setAttribute('aria-hidden', 'true');
  svg.setAttribute('focusable', 'false');
  svg.style.display = 'block';
  svg.style.flexShrink = '0';
  svg.style.color = color;
  svg.style.strokeWidth = 'var(--dc-icon-stroke-width, 1.45)';

  for (const prim of primitives) {
    if (prim.kind === 'path') {
      const el = document.createElementNS(SVG_NS, 'path');
      el.setAttribute('d', prim.d);
      el.setAttribute('fill', prim.fill ?? 'none');
      el.setAttribute('stroke', prim.stroke ?? 'currentColor');
      if (prim.strokeWidth !== undefined) {
        el.setAttribute('stroke-width', String(prim.strokeWidth));
      }
      if (prim.opacity !== undefined) {
        el.setAttribute('opacity', String(prim.opacity));
      }
      svg.appendChild(el);
    } else if (prim.kind === 'circle') {
      const el = document.createElementNS(SVG_NS, 'circle');
      el.setAttribute('cx', String(prim.cx));
      el.setAttribute('cy', String(prim.cy));
      el.setAttribute('r', String(prim.r));
      el.setAttribute('fill', prim.fill ?? 'none');
      el.setAttribute('stroke', prim.stroke ?? 'currentColor');
      if (prim.strokeWidth !== undefined) {
        el.setAttribute('stroke-width', String(prim.strokeWidth));
      }
      svg.appendChild(el);
    } else if (prim.kind === 'rect') {
      const el = document.createElementNS(SVG_NS, 'rect');
      el.setAttribute('x', String(prim.x));
      el.setAttribute('y', String(prim.y));
      el.setAttribute('width', String(prim.width));
      el.setAttribute('height', String(prim.height));
      if (prim.rx !== undefined) {
        el.setAttribute('rx', String(prim.rx));
      }
      el.setAttribute('fill', prim.fill ?? 'none');
      el.setAttribute('stroke', prim.stroke ?? 'currentColor');
      if (prim.strokeWidth !== undefined) {
        el.setAttribute('stroke-width', String(prim.strokeWidth));
      }
      svg.appendChild(el);
    } else if (prim.kind === 'line') {
      const el = document.createElementNS(SVG_NS, 'line');
      el.setAttribute('x1', String(prim.x1));
      el.setAttribute('y1', String(prim.y1));
      el.setAttribute('x2', String(prim.x2));
      el.setAttribute('y2', String(prim.y2));
      el.setAttribute('stroke', 'currentColor');
      if (prim.strokeWidth !== undefined) {
        el.setAttribute('stroke-width', String(prim.strokeWidth));
      }
      svg.appendChild(el);
    } else if (prim.kind === 'polyline') {
      const el = document.createElementNS(SVG_NS, 'polyline');
      el.setAttribute('points', prim.points);
      el.setAttribute('fill', 'none');
      el.setAttribute('stroke', 'currentColor');
      if (prim.strokeWidth !== undefined) {
        el.setAttribute('stroke-width', String(prim.strokeWidth));
      }
      svg.appendChild(el);
    } else if (prim.kind === 'polygon') {
      const el = document.createElementNS(SVG_NS, 'polygon');
      el.setAttribute('points', prim.points);
      el.setAttribute('fill', prim.fill ?? 'none');
      el.setAttribute('stroke', prim.stroke ?? 'currentColor');
      if (prim.strokeWidth !== undefined) {
        el.setAttribute('stroke-width', String(prim.strokeWidth));
      }
      svg.appendChild(el);
    }
  }
  return svg;
}

export function isFolderGridRow(value: unknown): value is FolderGridRow {
  return (
    typeof value === 'object' &&
    value !== null &&
    'entry' in value &&
    typeof (value as { entry?: unknown }).entry === 'object'
  );
}

export const DEFAULT_LEFT_SAMPLE = [
  'export interface DiffConfig {',
  '  algorithm: "myers" | "patience";',
  '  ignoreWhitespace: boolean;',
  '  contextLines: number;',
  '}',
  '',
  'export function createDefaultConfig(): DiffConfig {',
  '  return {',
  '    algorithm: "myers",',
  '    ignoreWhitespace: false,',
  '    contextLines: 3,',
  '  };',
  '}',
  '',
].join('\n');

export const DEFAULT_RIGHT_SAMPLE = [
  'export interface DiffConfig {',
  '  algorithm: "myers" | "patience" | "histogram";',
  '  ignoreWhitespace: boolean;',
  '  ignoreCase: boolean;',
  '  contextLines: number;',
  '}',
  '',
  'export function createDefaultConfig(): DiffConfig {',
  '  return {',
  '    algorithm: "histogram",',
  '    ignoreWhitespace: true,',
  '    ignoreCase: false,',
  '    contextLines: 4,',
  '  };',
  '}',
  '',
].join('\n');

export const DEFAULT_BASE_SAMPLE = [
  'export const APP_NAME = "Dev Commander";',
  'export const DIFF_ENGINE = "myers";',
  'export const MAX_LINES = 50000;',
  'export const ENABLE_MERGE = false;',
  '',
].join('\n');

export const DEFAULT_MERGE_LEFT_SAMPLE = [
  'export const APP_NAME = "Dev Commander";',
  'export const DIFF_ENGINE = "patience";',
  'export const MAX_LINES = 100000;',
  'export const ENABLE_MERGE = false;',
  '',
].join('\n');

export const DEFAULT_MERGE_RIGHT_SAMPLE = [
  'export const APP_NAME = "Dev Commander";',
  'export const DIFF_ENGINE = "histogram";',
  'export const MAX_LINES = 50000;',
  'export const ENABLE_MERGE = true;',
  '',
].join('\n');

export function formatSize(size: number | null, isDir: boolean): string {
  if (isDir) {
    return '<DIR>';
  }
  if (size === null) {
    return '-';
  }
  if (size < 1024) {
    return `${size} B`;
  }
  return `${(size / 1024).toFixed(1)} KiB`;
}

export function formatStatusLabel(status: DirDiffEntry['status']): string {
  switch (status) {
    case 'identical':
      return 'Identical';
    case 'modified':
      return 'Modified';
    case 'leftOnly':
      return 'Left Only';
    case 'rightOnly':
      return 'Right Only';
  }
}

export function buildDisplayedSideBySideRows(
  diffResult: FullDiffResult,
  collapseUnchanged: boolean,
  expanded: ReadonlySet<number>,
): readonly DisplaySideBySideItem[] {
  const rows = diffResult.rows;
  if (!collapseUnchanged || diffResult.hunks.length === 0) {
    return rows.map((row, rawIndex) => ({ kind: 'row' as const, rawIndex, row }));
  }
  const out: DisplaySideBySideItem[] = [];
  let i = 0;
  while (i < rows.length) {
    if (rows[i].kind !== 'equal') {
      out.push({ kind: 'row', rawIndex: i, row: rows[i] });
      i += 1;
      continue;
    }
    const runStart = i;
    while (i < rows.length && rows[i].kind === 'equal') i += 1;
    const runLen = i - runStart;
    const keepHead = runStart === 0 ? 0 : Math.min(COLLAPSE_CONTEXT_LINES, runLen);
    const keepTail = i === rows.length ? 0 : Math.min(COLLAPSE_CONTEXT_LINES, runLen - keepHead);
    const skipped = runLen - keepHead - keepTail;
    if (skipped < COLLAPSE_MIN_GAP || expanded.has(runStart)) {
      for (let k = runStart; k < i; k += 1) out.push({ kind: 'row', rawIndex: k, row: rows[k] });
    } else {
      for (let k = runStart; k < runStart + keepHead; k += 1)
        out.push({ kind: 'row', rawIndex: k, row: rows[k] });
      out.push({ kind: 'skip', rawStartIndex: runStart, skippedCount: skipped });
      for (let k = i - keepTail; k < i; k += 1)
        out.push({ kind: 'row', rawIndex: k, row: rows[k] });
    }
  }
  return out;
}

export function buildDisplayedUnifiedLines(
  diffResult: FullDiffResult,
  collapseUnchanged: boolean,
  expanded: ReadonlySet<number>,
): readonly DisplayUnifiedItem[] {
  const lines = diffResult.unifiedLines;
  if (!collapseUnchanged || diffResult.hunks.length === 0) {
    return lines.map((line, rawIndex) => ({ kind: 'line' as const, rawIndex, line }));
  }
  const out: DisplayUnifiedItem[] = [];
  let i = 0;
  while (i < lines.length) {
    if (lines[i].kind !== 'equal') {
      out.push({ kind: 'line', rawIndex: i, line: lines[i] });
      i += 1;
      continue;
    }
    const runStart = i;
    while (i < lines.length && lines[i].kind === 'equal') i += 1;
    const runLen = i - runStart;
    const keepHead = runStart === 0 ? 0 : Math.min(COLLAPSE_CONTEXT_LINES, runLen);
    const keepTail = i === lines.length ? 0 : Math.min(COLLAPSE_CONTEXT_LINES, runLen - keepHead);
    const skipped = runLen - keepHead - keepTail;
    if (skipped < COLLAPSE_MIN_GAP || expanded.has(runStart)) {
      for (let k = runStart; k < i; k += 1) out.push({ kind: 'line', rawIndex: k, line: lines[k] });
    } else {
      for (let k = runStart; k < runStart + keepHead; k += 1)
        out.push({ kind: 'line', rawIndex: k, line: lines[k] });
      out.push({ kind: 'skip', rawStartIndex: runStart, skippedCount: skipped });
      for (let k = i - keepTail; k < i; k += 1)
        out.push({ kind: 'line', rawIndex: k, line: lines[k] });
    }
  }
  return out;
}

export function computeHunkConnectors(
  result: FullDiffResult,
  displayed: readonly DisplaySideBySideItem[],
): readonly HunkConnectorGeometry[] {
  if (result.hunks.length === 0) return [];
  const bounds = new Map<
    number,
    { firstRow: number; leftFirst: number; leftLast: number; rightFirst: number; rightLast: number }
  >();
  for (let i = 0; i < displayed.length; i += 1) {
    const entry = displayed[i];
    if (entry.kind !== 'row') continue;
    const row = entry.row;
    const hunkId = row.hunkId;
    if (hunkId === null) continue;
    let b = bounds.get(hunkId);
    if (!b) {
      b = { firstRow: i, leftFirst: -1, leftLast: -1, rightFirst: -1, rightLast: -1 };
      bounds.set(hunkId, b);
    }
    if (row.leftLine !== null) {
      if (b.leftFirst === -1) b.leftFirst = i;
      b.leftLast = i;
    }
    if (row.rightLine !== null) {
      if (b.rightFirst === -1) b.rightFirst = i;
      b.rightLast = i;
    }
  }
  const half = GUTTER_WIDTH_PX / 2;
  const connectors: HunkConnectorGeometry[] = [];
  for (const hunk of result.hunks) {
    const b = bounds.get(hunk.id);
    if (!b) continue;
    const ly1 = (b.leftFirst === -1 ? b.firstRow : b.leftFirst) * ROW_HEIGHT_PX;
    const ly2 = b.leftLast === -1 ? ly1 + 3 : (b.leftLast + 1) * ROW_HEIGHT_PX;
    const ry1 = (b.rightFirst === -1 ? b.firstRow : b.rightFirst) * ROW_HEIGHT_PX;
    const ry2 = b.rightLast === -1 ? ry1 + 3 : (b.rightLast + 1) * ROW_HEIGHT_PX;
    const pathData =
      `M 0 ${ly1} ` +
      `C ${half} ${ly1}, ${half} ${ry1}, ${GUTTER_WIDTH_PX} ${ry1} ` +
      `L ${GUTTER_WIDTH_PX} ${ry2} ` +
      `C ${half} ${ry2}, ${half} ${ly2}, 0 ${ly2} Z`;
    connectors.push({
      hunk,
      pathData,
      buttonTopPx: Math.min(ly1, ry1) + 2,
      startRowIndex: b.firstRow,
      kind: hunk.kind,
    });
  }
  return connectors;
}

export function buildVisibleSideBySideRows(
  items: readonly DisplaySideBySideItem[],
  start: number,
  end: number,
  tokenize: (text: string) => readonly DiffSyntaxToken[],
): readonly IndexedSideBySideRow[] {
  const out: IndexedSideBySideRow[] = [];
  for (let i = start; i < end; i += 1) {
    const entry = items[i];
    if (!entry) continue;
    if (entry.kind === 'skip') {
      out.push({
        index: i,
        skipCount: entry.skippedCount,
        rawStartIndex: entry.rawStartIndex,
        row: null,
        leftSyntax: [],
        rightSyntax: [],
      });
    } else {
      const row = entry.row;
      out.push({
        index: i,
        skipCount: null,
        rawStartIndex: entry.rawIndex,
        row,
        leftSyntax: row.leftSegments.length === 0 && row.leftText ? tokenize(row.leftText) : [],
        rightSyntax: row.rightSegments.length === 0 && row.rightText ? tokenize(row.rightText) : [],
      });
    }
  }
  return out;
}

export function buildVisibleUnifiedLines(
  items: readonly DisplayUnifiedItem[],
  start: number,
  end: number,
  tokenize: (text: string) => readonly DiffSyntaxToken[],
): readonly IndexedUnifiedLine[] {
  const out: IndexedUnifiedLine[] = [];
  for (let i = start; i < end; i += 1) {
    const entry = items[i];
    if (!entry) continue;
    if (entry.kind === 'skip') {
      out.push({
        index: i,
        skipCount: entry.skippedCount,
        rawStartIndex: entry.rawStartIndex,
        line: null,
        syntax: [],
      });
    } else {
      out.push({
        index: i,
        skipCount: null,
        rawStartIndex: entry.rawIndex,
        line: entry.line,
        syntax: tokenize(entry.line.text),
      });
    }
  }
  return out;
}

export function formatDifferenceAnnouncement(result: FullDiffResult, activeIndex: number): string {
  const count = result.hunks.length;
  if (count === 0) {
    return 'No differences in current comparison.';
  }
  const idx = Math.max(0, Math.min(activeIndex, count - 1));
  const hunk = result.hunks[idx];
  if (!hunk) return 'No differences in current comparison.';
  const rows = result.rows.filter(
    (r) =>
      (r.leftLine !== null &&
        r.leftLine >= hunk.leftStart &&
        r.leftLine < hunk.leftStart + Math.max(1, hunk.leftCount)) ||
      (r.rightLine !== null &&
        r.rightLine >= hunk.rightStart &&
        r.rightLine < hunk.rightStart + Math.max(1, hunk.rightCount)),
  );
  const kind = hunk.leftCount === 0 ? 'added' : hunk.rightCount === 0 ? 'removed' : 'modified';
  const leftText = rows
    .filter((r) => r.leftText !== null && r.kind !== 'equal')
    .map((r) => r.leftText ?? '')
    .slice(0, 3)
    .join(' / ');
  const rightText = rows
    .filter((r) => r.rightText !== null && r.kind !== 'equal')
    .map((r) => r.rightText ?? '')
    .slice(0, 3)
    .join(' / ');
  return `Change ${idx + 1} of ${count}: ${kind} at left line ${hunk.leftStart}, right line ${hunk.rightStart}. Original: ${leftText || 'empty'}. Modified: ${rightText || 'empty'}.`;
}

export function replaceLineInDocument(
  current: string,
  lineNumber: number,
  draft: string,
): string | null {
  const hasTrailingNewline = current.endsWith('\n');
  const eol = current.includes('\r\n') ? '\r\n' : '\n';
  const rawLines = current.length === 0 ? [] : current.replace(/\r\n/g, '\n').split('\n');
  if (hasTrailingNewline && rawLines.length > 0 && rawLines[rawLines.length - 1] === '') {
    rawLines.pop();
  }
  const idx = lineNumber - 1;
  if (idx < 0 || idx >= rawLines.length || rawLines[idx] === draft) {
    return null;
  }
  rawLines[idx] = draft;
  return `${rawLines.join(eol)}${hasTrailingNewline ? eol : ''}`;
}

export function findUnifiedRowIndexForHunk(
  items: readonly DisplayUnifiedItem[],
  connectors: readonly HunkConnectorGeometry[],
  hunkIndex: number,
): number {
  let blockIdx = -1;
  let inChangedBlock = false;
  for (let i = 0; i < items.length; i += 1) {
    const entry = items[i];
    const changed = entry.kind === 'line' && entry.line.kind !== 'equal';
    if (changed && !inChangedBlock) {
      blockIdx += 1;
      if (blockIdx === hunkIndex) {
        return i;
      }
      inChangedBlock = true;
    } else if (!changed) {
      inChangedBlock = false;
    }
  }
  return Math.max(0, connectors[hunkIndex]?.startRowIndex ?? 0);
}

export function groupInlineReviewCommentsByLine(
  comments: readonly DiffInlineReviewComment[],
): ReadonlyMap<number, readonly DiffInlineReviewComment[]> {
  const map = new Map<number, DiffInlineReviewComment[]>();
  for (const c of comments) {
    const line = Math.max(1, Math.floor(c.line));
    const existing = map.get(line);
    if (existing) existing.push(c);
    else map.set(line, [c]);
  }
  return map;
}

export function computeVirtualWindow(
  total: number,
  scrollTopPx: number,
  viewportHeightPx: number,
): { readonly start: number; readonly end: number } {
  const overscan = 24;
  const start = Math.max(0, Math.floor(scrollTopPx / ROW_HEIGHT_PX) - overscan);
  const visibleCount = Math.ceil(viewportHeightPx / ROW_HEIGHT_PX) + overscan * 2;
  const end = Math.min(total, start + visibleCount);
  return { start, end };
}

export function computeMaxSideLineWidthCh(rows: readonly SideBySideRow[]): number {
  let maxLen = 0;
  for (const row of rows) {
    const leftLen = row.leftText?.length ?? 0;
    const rightLen = row.rightText?.length ?? 0;
    if (leftLen > maxLen) maxLen = leftLen;
    if (rightLen > maxLen) maxLen = rightLen;
  }
  return maxLen > 0 ? maxLen + 14 : 0;
}

export function computeMaxUnifiedLineWidthCh(lines: readonly DiffLine[]): number {
  let maxLen = 0;
  for (const line of lines) {
    if (line.text.length > maxLen) maxLen = line.text.length;
  }
  return maxLen > 0 ? maxLen + 18 : 0;
}

export function checkboxStateForResolution(kind: string): {
  readonly left: boolean;
  readonly right: boolean;
} {
  if (kind === 'acceptLeft') return { left: true, right: false };
  if (kind === 'acceptRight') return { left: false, right: true };
  if (kind === 'acceptBoth') return { left: true, right: true };
  return { left: false, right: false };
}

export const FOLDER_FILTER_CHIPS: readonly {
  readonly value: DirDiffFilter;
  readonly label: string;
}[] = [
  { value: 'all', label: 'All' },
  { value: 'differencesOnly', label: 'Differences' },
  { value: 'leftOnly', label: 'Left Only' },
  { value: 'rightOnly', label: 'Right Only' },
  { value: 'identical', label: 'Identical' },
];

export const EMPTY_DIFF_RESULT: FullDiffResult = {
  added: 0,
  removed: 0,
  modified: 0,
  unchanged: 0,
  hunks: [],
  rows: [],
  unifiedLines: [],
};

export const EMPTY_MERGE_RESULT: MergeResult = {
  chunks: [],
  conflictCount: 0,
  autoMergedCount: 0,
  hasConflicts: false,
};
