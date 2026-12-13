import { Caret, EditorPosition } from './editor-backend.models';
import { FontMetricMeasurer } from './editor-font-metrics';
import {
  charColToVisualCol,
  codePointLength,
  codePointVisualWidth,
  compareEditorPos,
  pixelOffsetToColumn,
  sliceCodePoints,
} from './editor-hit-test';

export interface WrapSegment {
  /** 0-based visual wrap row index within the logical line. */
  readonly rowIndex: number;
  /** 0-based inclusive Unicode scalar offset within the visible line text. */
  readonly startCp: number;
  /** 0-based exclusive Unicode scalar offset within the visible line text. */
  readonly endCp: number;
  /** Text slice for this visual wrap row. */
  readonly text: string;
  /** Total visual monospace columns consumed by this row. */
  readonly visualWidth: number;
}

export interface WrappedCaretCoords {
  readonly rowIndex: number;
  readonly visualCol: number;
  readonly topPx: number;
  readonly leftPx: number;
}

export interface WrappedSelectionRect {
  readonly rowIndex: number;
  readonly topPx: number;
  readonly startVisualCol: number;
  readonly widthVisualCols: number;
  readonly extendsToLineEnd: boolean;
}

/**
 * Splits a logical line into deterministic visual wrap rows of at most `wrapCols` visual cells.
 * When `wrapEnabled` is false, returns a single segment covering the entire line.
 */
export function computeWrapSegments(
  lineText: string,
  wrapEnabled: boolean,
  wrapCols: number,
  tabSize = 2,
): readonly WrapSegment[] {
  const safeWrap = Math.max(8, Math.floor(wrapCols));
  if (!wrapEnabled) {
    let visualWidth = 0;
    let cp = 0;
    for (const ch of lineText) {
      visualWidth += codePointVisualWidth(ch, visualWidth, tabSize);
      cp += 1;
    }
    return [
      {
        rowIndex: 0,
        startCp: 0,
        endCp: cp,
        text: lineText,
        visualWidth,
      },
    ];
  }

  const segments: WrapSegment[] = [];
  let rowIndex = 0;
  let rowStartCp = 0;
  let rowVisual = 0;
  let rowChars = '';
  let cp = 0;

  for (const ch of lineText) {
    const advance = codePointVisualWidth(ch, rowVisual, tabSize);
    if (rowVisual > 0 && rowVisual + advance > safeWrap) {
      segments.push({
        rowIndex,
        startCp: rowStartCp,
        endCp: cp,
        text: rowChars,
        visualWidth: rowVisual,
      });
      rowIndex += 1;
      rowStartCp = cp;
      rowVisual = 0;
      rowChars = '';
    }
    rowChars += ch;
    rowVisual += codePointVisualWidth(ch, rowVisual, tabSize);
    cp += 1;
  }

  if (segments.length === 0 || rowChars.length > 0) {
    segments.push({
      rowIndex,
      startCp: rowStartCp,
      endCp: cp,
      text: rowChars,
      visualWidth: rowVisual,
    });
  }

  return segments;
}

/**
 * Maps a 1-based logical Unicode scalar column on `lineText` into `(rowIndex, visualCol, topPx, leftPx)`.
 */
export function logicalColToWrappedCaret(
  col1: number,
  lineText: string,
  firstCol: number,
  wrapEnabled: boolean,
  wrapCols: number,
  charWidthPx: number,
  lineHeightPx: number,
  tabSize = 2,
  metrics?: FontMetricMeasurer | null,
): WrappedCaretCoords {
  const segments = computeWrapSegments(lineText, wrapEnabled, wrapCols, tabSize);
  const relCp = Math.max(0, col1 - 1 - firstCol);

  for (let i = 0; i < segments.length; i += 1) {
    const seg = segments[i];
    if (!seg) continue;
    const isLast = i === segments.length - 1;
    if (relCp < seg.endCp || (isLast && relCp >= seg.startCp)) {
      const localCp = Math.max(0, Math.min(relCp - seg.startCp, seg.endCp - seg.startCp));
      const visualCol =
        charColToVisualCol(seg.text, localCp, tabSize, metrics) + Math.max(0, relCp - seg.endCp);
      return {
        rowIndex: seg.rowIndex,
        visualCol,
        topPx: seg.rowIndex * lineHeightPx,
        leftPx: visualCol * charWidthPx,
      };
    }
  }

  const last = segments[segments.length - 1];
  const rowIndex = last?.rowIndex ?? 0;
  const visualCol = last?.visualWidth ?? 0;
  return {
    rowIndex,
    visualCol,
    topPx: rowIndex * lineHeightPx,
    leftPx: visualCol * charWidthPx,
  };
}

/**
 * Hit-tests a pointer `(offsetX, offsetY)` inside a logical code line (wrapped or unwrapped)
 * into a 1-based Unicode scalar column.
 */
export function wrappedOffsetToColumn(
  offsetX: number,
  offsetY: number,
  lineText: string,
  firstCol: number,
  wrapEnabled: boolean,
  wrapCols: number,
  charWidthPx: number,
  lineHeightPx: number,
  tabSize = 2,
  virtualSpace = false,
  metrics?: FontMetricMeasurer | null,
): number {
  const segments = computeWrapSegments(lineText, wrapEnabled, wrapCols, tabSize);
  const safeLineHeight = Math.max(12, lineHeightPx);
  const rawRow = wrapEnabled ? Math.floor(Math.max(0, offsetY) / safeLineHeight) : 0;
  const rowIdx = Math.max(0, Math.min(rawRow, segments.length - 1));
  const seg = segments[rowIdx] ?? segments[0];
  if (!seg) {
    return firstCol + 1;
  }
  const allowVirtual = virtualSpace && rowIdx === segments.length - 1;
  return pixelOffsetToColumn(
    offsetX,
    seg.text,
    firstCol + seg.startCp,
    charWidthPx,
    tabSize,
    allowVirtual,
    metrics,
  );
}

/**
 * Computes selection highlight rectangles split cleanly across visual wrap rows.
 */
export function computeWrappedLineSelectionRects(
  lineNumber: number,
  lineText: string,
  firstCol: number,
  carets: readonly Caret[],
  wrapEnabled: boolean,
  wrapCols: number,
  lineHeightPx: number,
  tabSize = 2,
  metrics?: FontMetricMeasurer | null,
): WrappedSelectionRect[] {
  const rects: WrappedSelectionRect[] = [];
  const visibleLen = codePointLength(lineText);
  const segments = computeWrapSegments(lineText, wrapEnabled, wrapCols, tabSize);

  for (const caret of carets) {
    if (caret.anchor.line === caret.head.line && caret.anchor.column === caret.head.column) {
      continue;
    }
    const [start, end] =
      compareEditorPos(caret.anchor, caret.head) <= 0
        ? [caret.anchor, caret.head]
        : [caret.head, caret.anchor];
    if (lineNumber < start.line || lineNumber > end.line) {
      continue;
    }

    const startCp = lineNumber === start.line ? Math.max(0, start.column - 1 - firstCol) : 0;
    const endCp = lineNumber === end.line ? Math.max(0, end.column - 1 - firstCol) : visibleLen;
    const extendsToLineEnd = lineNumber < end.line;
    const clampedStart = Math.max(0, Math.min(startCp, visibleLen));
    const clampedEnd = Math.max(clampedStart, Math.min(endCp, visibleLen));

    for (let i = 0; i < segments.length; i += 1) {
      const seg = segments[i];
      if (!seg) continue;
      const isLastRow = i === segments.length - 1;
      const segStart = Math.max(clampedStart, seg.startCp);
      const segEnd = Math.min(clampedEnd, seg.endCp);
      const rowExtends = extendsToLineEnd && isLastRow;

      if (segEnd <= segStart && !(rowExtends && clampedStart <= seg.endCp)) {
        continue;
      }

      const localStart = Math.max(0, segStart - seg.startCp);
      const localEnd = Math.max(localStart, segEnd - seg.startCp);
      const visualStart = charColToVisualCol(seg.text, localStart, tabSize, metrics);
      const visualEnd = charColToVisualCol(seg.text, localEnd, tabSize, metrics);
      const widthVisualCols = Math.max(
        rowExtends ? 1 : 0,
        visualEnd - visualStart + (rowExtends ? 1 : 0),
      );
      if (widthVisualCols > 0) {
        rects.push({
          rowIndex: seg.rowIndex,
          topPx: seg.rowIndex * lineHeightPx,
          startVisualCol: visualStart,
          widthVisualCols,
          extendsToLineEnd: rowExtends,
        });
      }
    }
  }
  return rects;
}

/**
 * Clamps a floating overlay `(leftPx, topPx)` inside a container of `(widthPx, heightPx)`
 * flipping vertically above the anchor when it would overflow the bottom edge.
 */
export function clampOverlayPosition(
  anchorLeftPx: number,
  anchorTopPx: number,
  lineHeightPx: number,
  overlayWidthPx: number,
  overlayHeightPx: number,
  containerWidthPx: number,
  containerHeightPx: number,
  paddingPx = 8,
): { readonly leftPx: number; readonly topPx: number; readonly flippedAbove: boolean } {
  const safeW = Math.max(overlayWidthPx + paddingPx * 2, containerWidthPx);
  const safeH = Math.max(overlayHeightPx + paddingPx * 2, containerHeightPx);
  const leftPx = Math.max(paddingPx, Math.min(anchorLeftPx, safeW - overlayWidthPx - paddingPx));
  const belowTop = anchorTopPx + lineHeightPx + 2;
  const fitsBelow = belowTop + overlayHeightPx + paddingPx <= safeH;
  if (fitsBelow) {
    return { leftPx, topPx: Math.max(paddingPx, belowTop), flippedAbove: false };
  }
  const aboveTop = anchorTopPx - overlayHeightPx - 4;
  if (aboveTop >= paddingPx) {
    return { leftPx, topPx: aboveTop, flippedAbove: true };
  }
  return {
    leftPx,
    topPx: Math.max(paddingPx, safeH - overlayHeightPx - paddingPx),
    flippedAbove: false,
  };
}

/**
 * Slices a logical line's text for a specific `WrapSegment`.
 */
export function sliceLineForSegment(lineText: string, startCp: number, endCp: number): string {
  return sliceCodePoints(lineText, startCp, endCp);
}

/**
 * Computes exact pixel `(leftPx, topPx)` of a given `EditorPosition` inside a list of rendered
 * visible lines, taking into account word wrap row heights, inline CodeLens rows, inline Hunk Peek,
 * and inline Peek Zones above the target line.
 */
export function computePositionPixelOffset(
  target: EditorPosition,
  lines: readonly { readonly lineNumber: number; readonly text: string }[],
  firstCol: number,
  wrapEnabled: boolean,
  wrapCols: number,
  charWidthPx: number,
  lineHeightPx: number,
  gutterWidthPx: number,
  tabSize = 2,
  extraHeightBeforeLine?: (lineNumber: number) => number,
  extraHeightAfterLine?: (lineNumber: number) => number,
): { readonly leftPx: number; readonly topPx: number } {
  let y = 0;
  for (const line of lines) {
    if (extraHeightBeforeLine) {
      y += extraHeightBeforeLine(line.lineNumber);
    }
    if (line.lineNumber === target.line) {
      const coords = logicalColToWrappedCaret(
        target.column,
        line.text,
        firstCol,
        wrapEnabled,
        wrapCols,
        charWidthPx,
        lineHeightPx,
        tabSize,
      );
      return {
        leftPx: gutterWidthPx + 8 + coords.leftPx,
        topPx: y + coords.topPx,
      };
    }
    const segs = computeWrapSegments(line.text, wrapEnabled, wrapCols, tabSize);
    y += segs.length * lineHeightPx;
    if (extraHeightAfterLine) {
      y += extraHeightAfterLine(line.lineNumber);
    }
  }
  return {
    leftPx: gutterWidthPx + 8,
    topPx: 0,
  };
}

/** Height of the inline CodeLens row rendered above a line (`.se-codelens-row`). */
export const CODE_LENS_ROW_PX = 18;

/** Height reserved for an inline Hunk Peek rendered below its anchor line. */
export const INLINE_HUNK_PEEK_PX = 86;

/** Height reserved for an inline Peek zone rendered below its anchor line. */
export const INLINE_PEEK_ZONE_PX = 196;

/** Vertical padding of `.se-viewport` (4px top + 4px bottom). */
export const VIEWPORT_VERTICAL_PADDING_PX = 8;

/** The full pixel height a rendered line occupies (wrap rows plus inline rows such as CodeLens). */
export interface RenderedLineHeight {
  readonly lineNumber: number;
  readonly heightPx: number;
}

/**
 * Looks up line heights: lines inside the rendered range use their measured height (a line missing
 * there is hidden by a fold and takes no space); lines outside it count as one text row.
 */
function lineHeightLookup(
  lineHeightPx: number,
  rendered: readonly RenderedLineHeight[],
): (lineNumber: number) => number {
  const known = new Map<number, number>();
  let lo = Number.POSITIVE_INFINITY;
  let hi = Number.NEGATIVE_INFINITY;
  for (const r of rendered) {
    known.set(r.lineNumber, r.heightPx);
    lo = Math.min(lo, r.lineNumber);
    hi = Math.max(hi, r.lineNumber);
  }
  return (lineNumber) =>
    lineNumber >= lo && lineNumber <= hi ? (known.get(lineNumber) ?? 0) : lineHeightPx;
}

/**
 * Returns the first line to scroll to so that `bottomLine` is the last fully visible line of a
 * viewport with `viewportContentPx` of usable height. With `bottomLine` = the document's last line
 * this is the scroll limit. `rendered` (the lines of the current frame) refines the estimate with
 * wrap rows, CodeLens rows, inline peeks and folds; other lines count as one row each. `bottomLine`
 * itself is always included, even when it does not fit.
 */
export function computeFirstLineForBottom(
  bottomLine: number,
  viewportContentPx: number,
  lineHeightPx: number,
  rendered: readonly RenderedLineHeight[] = [],
): number {
  const lh = Math.max(1, lineHeightPx);
  const heightOf = lineHeightLookup(lh, rendered);
  const bottom = Math.max(1, Math.trunc(bottomLine));
  let used = 0;
  let first = bottom;
  for (let line = bottom; line >= 1; line -= 1) {
    const h = heightOf(line);
    if (h <= 0) continue;
    if (used > 0 && used + h > viewportContentPx) break;
    used += h;
    first = line;
  }
  return first;
}

/**
 * Returns the last line that is fully visible when the viewport starts at `firstLine`; heights
 * as for `computeFirstLineForBottom`. `firstLine` itself always counts as visible.
 */
export function computeLastFullyVisibleLine(
  firstLine: number,
  totalLines: number,
  viewportContentPx: number,
  lineHeightPx: number,
  rendered: readonly RenderedLineHeight[] = [],
): number {
  const lh = Math.max(1, lineHeightPx);
  const heightOf = lineHeightLookup(lh, rendered);
  const start = Math.max(1, Math.trunc(firstLine));
  const total = Math.max(start, Math.trunc(totalLines));
  let used = 0;
  let last = start;
  for (let line = start; line <= total; line += 1) {
    const h = heightOf(line);
    if (h <= 0) continue;
    if (used > 0 && used + h > viewportContentPx) break;
    used += h;
    last = line;
  }
  return last;
}
