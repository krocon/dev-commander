/**
 * Real browser font-metric width measurement for Unicode grapheme clusters (Emoji ZWJ,
 * CJK wide characters, combining marks) with LRU-style bounded caching per font key.
 *
 * Reconciles discrepancies between Unicode East Asian Width / Rust `unicode-width` and
 * actual WebView / browser glyph rendering for caret placement and mouse hit-testing.
 */

const MAX_CACHE_ENTRIES = 2048;

interface GraphemeSegment {
  readonly segment: string;
  readonly index: number;
}

const graphemeSegmenter: { segment(input: string): Iterable<GraphemeSegment> } | null =
  typeof Intl !== 'undefined' && 'Segmenter' in Intl
    ? new Intl.Segmenter(undefined, { granularity: 'grapheme' })
    : null;

/** Splits text into Unicode grapheme clusters (falling back to code points if Segmenter unavailable). */
export function splitGraphemes(text: string): string[] {
  if (!text) return [];
  if (graphemeSegmenter) {
    const out: string[] = [];
    for (const part of graphemeSegmenter.segment(text)) {
      out.push(part.segment);
    }
    return out;
  }
  return Array.from(text);
}

/** Counts Unicode scalar code points inside a string (matching Rust `str::chars().count()`). */
function scalarCount(text: string): number {
  let count = 0;
  for (let i = 0; i < text.length; i += 1) {
    const code = text.charCodeAt(i);
    if (code >= 0xd800 && code <= 0xdbff && i + 1 < text.length) {
      const next = text.charCodeAt(i + 1);
      if (next >= 0xdc00 && next <= 0xdfff) {
        i += 1;
      }
    }
    count += 1;
  }
  return count;
}

/** Returns true if code point is a zero-width combining mark, variation selector, or Bidi/ZW control. */
export function isZeroWidthCodePoint(cp: number): boolean {
  return (
    (cp >= 0x0300 && cp <= 0x036f) || // Combining Diacritical Marks
    (cp >= 0x1ab0 && cp <= 0x1aff) ||
    (cp >= 0x1dc0 && cp <= 0x1dff) ||
    (cp >= 0x20d0 && cp <= 0x20ff) ||
    (cp >= 0xfe20 && cp <= 0xfe2f) ||
    (cp >= 0xfe00 && cp <= 0xfe0f) || // Variation Selectors
    (cp >= 0x200b && cp <= 0x200f) || // ZWSP, ZWNJ, ZWJ, LRM, RLM
    (cp >= 0x202a && cp <= 0x202e) || // Bidi embeddings/overrides
    (cp >= 0x2060 && cp <= 0x2069) || // WJ & Bidi isolates
    cp === 0x061c ||
    cp === 0x00ad ||
    cp === 0xfeff
  );
}

/** Deterministic fallback visual cell width for a grapheme when Canvas 2D is unavailable (jsdom). */
export function fallbackGraphemeCellWidth(grapheme: string): number {
  if (!grapheme) return 0;
  if (grapheme.length === 1) {
    const c = grapheme.charCodeAt(0);
    if (c >= 0x20 && c <= 0x7e) return 1;
  }
  const firstCp = grapheme.codePointAt(0) ?? 0;
  if (isZeroWidthCodePoint(firstCp)) {
    return 0;
  }
  // Emoji ZWJ sequences, regional indicator flags, pictographs, and CJK/Fullwidth ranges
  if (
    grapheme.includes('\u200d') ||
    grapheme.includes('\ufe0f') ||
    firstCp >= 0x1f300 ||
    (firstCp >= 0x2600 && firstCp <= 0x27bf) ||
    (firstCp >= 0x1100 && firstCp <= 0x115f) ||
    (firstCp >= 0x2e80 && firstCp <= 0xa4cf && firstCp !== 0x303f) ||
    (firstCp >= 0xac00 && firstCp <= 0xd7a3) ||
    (firstCp >= 0xf900 && firstCp <= 0xfaff) ||
    (firstCp >= 0xfe10 && firstCp <= 0xfe6f) ||
    (firstCp >= 0xff00 && firstCp <= 0xff60) ||
    (firstCp >= 0xffe0 && firstCp <= 0xffe6)
  ) {
    return 2;
  }
  return 1;
}

export interface FontMetricMeasurer {
  measureGraphemeCells(grapheme: string): number;
}

/**
 * Caches real `CanvasRenderingContext2D.measureText` widths expressed in monospace character cells
 * (`glyphPx / baseCharWidthPx`) so Emoji, CJK, and combining-mark glyphs align with rendered DOM.
 */
export class EditorFontMetricsCache implements FontMetricMeasurer {
  private ctx: CanvasRenderingContext2D | null = null;
  private fontKey = '';
  private baseCharWidthPx = 8;
  private readonly cache = new Map<string, number>();

  constructor(private readonly customMeasurePx?: (text: string) => number) {}

  configure(fontFamily: string, fontSizePx: number, baseCharWidthPx: number): void {
    const safeBase = Math.max(4, baseCharWidthPx);
    const nextKey = `${fontSizePx}px ${fontFamily}`;
    if (nextKey === this.fontKey && Math.abs(safeBase - this.baseCharWidthPx) < 0.01) {
      return;
    }
    this.fontKey = nextKey;
    this.baseCharWidthPx = safeBase;
    this.cache.clear();

    if (this.customMeasurePx) {
      return;
    }
    const isJsdom = typeof navigator !== 'undefined' && /jsdom/i.test(navigator.userAgent);
    if (typeof document !== 'undefined' && !isJsdom) {
      if (!this.ctx) {
        const canvas = document.createElement('canvas');
        this.ctx = canvas.getContext('2d');
      }
      if (this.ctx) {
        this.ctx.font = nextKey;
      }
    }
  }

  measureGraphemeCells(grapheme: string): number {
    if (!grapheme) return 0;
    // Printable ASCII fast path: always exactly 1 monospace cell.
    if (grapheme.length === 1) {
      const code = grapheme.charCodeAt(0);
      if (code >= 0x20 && code <= 0x7e) {
        return 1;
      }
    }
    const firstCp = grapheme.codePointAt(0) ?? 0;
    if (grapheme.length === 1 && isZeroWidthCodePoint(firstCp)) {
      return 0;
    }

    const cached = this.cache.get(grapheme);
    if (cached !== undefined) {
      return cached;
    }

    let cells: number;
    if (this.customMeasurePx) {
      const px = this.customMeasurePx(grapheme);
      cells =
        Number.isFinite(px) && px >= 0
          ? px / this.baseCharWidthPx
          : fallbackGraphemeCellWidth(grapheme);
    } else if (this.ctx) {
      const px = this.ctx.measureText(grapheme).width;
      cells =
        Number.isFinite(px) && px >= 0
          ? px / this.baseCharWidthPx
          : fallbackGraphemeCellWidth(grapheme);
    } else {
      cells = fallbackGraphemeCellWidth(grapheme);
    }

    if (this.cache.size >= MAX_CACHE_ENTRIES) {
      this.cache.clear();
    }
    this.cache.set(grapheme, cells);
    return cells;
  }
}

/**
 * Converts a 0-based Unicode scalar column inside `lineText` into exact visual cells using
 * real font metrics (for non-ASCII graphemes) and tab-stop expansion for `tabSize`.
 */
export function charColToVisualColMeasured(
  lineText: string,
  col0: number,
  tabSize: number,
  metrics?: FontMetricMeasurer | null,
): number {
  if (col0 <= 0 || !lineText) {
    return 0;
  }
  const step = Math.max(1, tabSize);
  // Pure ASCII fast path without tabs or combining marks
  if (/^[\x20-\x7e]*$/.test(lineText)) {
    return Math.min(col0, lineText.length);
  }
  let visual = 0;
  let cpSeen = 0;
  for (const grapheme of splitGraphemes(lineText)) {
    if (cpSeen >= col0) {
      break;
    }
    const gScalars = scalarCount(grapheme);
    if (grapheme === '\t') {
      const snapped = Math.floor(visual);
      visual += step - (snapped % step);
    } else {
      const w = metrics
        ? metrics.measureGraphemeCells(grapheme)
        : fallbackGraphemeCellWidth(grapheme);
      visual += w;
    }
    cpSeen += gScalars;
  }
  return visual;
}

/**
 * Converts a visual pixel offset inside `lineText` into a 1-based Unicode scalar column
 * honoring horizontal scroll (`firstCol`), tab stops (`tabSize`), and real font metrics.
 */
export function pixelOffsetToColumnMeasured(
  offsetX: number,
  lineText: string,
  firstCol: number,
  charWidthPx: number,
  tabSize: number,
  virtualSpace = false,
  metrics?: FontMetricMeasurer | null,
): number {
  const safeWidth = Math.max(4, charWidthPx);
  const clampedX = Math.max(0, offsetX);
  const targetCells = clampedX / safeWidth;
  const step = Math.max(1, tabSize);

  let visual = 0;
  let cpIdx = 0;
  for (const grapheme of splitGraphemes(lineText)) {
    const gScalars = scalarCount(grapheme);
    let advance: number;
    if (grapheme === '\t') {
      const snapped = Math.floor(visual);
      advance = step - (snapped % step);
    } else {
      advance = metrics
        ? metrics.measureGraphemeCells(grapheme)
        : fallbackGraphemeCellWidth(grapheme);
    }
    if (targetCells < visual + advance * 0.5) {
      return firstCol + cpIdx + 1;
    }
    visual += advance;
    cpIdx += gScalars;
  }

  if (virtualSpace) {
    const extraCols = Math.max(0, Math.round(targetCells - visual));
    return firstCol + cpIdx + extraCols + 1;
  }
  return firstCol + cpIdx + 1;
}
