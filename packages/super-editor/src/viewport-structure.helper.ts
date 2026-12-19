import { ViewportFrame } from './editor-backend.models';
import { analyzeHtmlTagTree } from './html-tag-tree.helper';

/** Hard cap for the lines answered by one request; mirrors `dc_editor_core::MAX_TAG_DEPTH_LINES`. */
export const MAX_TAG_DEPTH_LINES = 1_024;

/** Deepest nesting level reported; mirrors `dc_editor_core::MAX_TAG_DEPTH`. */
export const MAX_TAG_DEPTH = 6;

/**
 * Depth of the deepest tag covering each of the 1-based `lines` of `text`, in the order given
 * (`0` outside every tag, at most `MAX_TAG_DEPTH_LINES` lines). Browser-mode counterpart of
 * `dc_editor_core::tag_depths_for_lines`; both are pinned by the shared `tagDepthVectors`.
 */
export function tagDepthsForLines(text: string, lines: readonly number[]): number[] {
  const requested = lines.slice(0, MAX_TAG_DEPTH_LINES);
  const depths = new Array<number>(requested.length).fill(0);
  if (requested.length === 0) {
    return depths;
  }
  const positions = new Map<number, number[]>();
  requested.forEach((line, idx) => {
    const slots = positions.get(line);
    if (slots) {
      slots.push(idx);
    } else {
      positions.set(line, [idx]);
    }
  });
  const sortedLines = [...positions.keys()].sort((a, b) => a - b);

  for (const span of analyzeHtmlTagTree(text, MAX_TAG_DEPTH)) {
    for (const line of sortedLines) {
      if (line < span.startLine) {
        continue;
      }
      if (line > span.endLine) {
        break;
      }
      for (const idx of positions.get(line) ?? []) {
        depths[idx] = Math.max(depths[idx] ?? 0, span.depth);
      }
    }
  }
  return depths;
}

/** Quiet time before sticky lines / tag depths are requested after a scroll. */
export const VIEWPORT_STRUCTURE_REFRESH_DELAY_MS = 60;

/** Longest a continuous scroll can postpone that request. */
export const VIEWPORT_STRUCTURE_REFRESH_MAX_WAIT_MS = 180;

/**
 * Quiet time after an edit. Longer than for scrolls, so a typing burst costs one request at its
 * end instead of one per keystroke.
 */
export const VIEWPORT_STRUCTURE_EDIT_DELAY_MS = 150;

/** Scope headers pinned by Sticky Scroll. */
export const STICKY_LINES_MAX = 4;

/** Lines requested above and below the viewport, so short scrolls need no new request. */
const TAG_DEPTH_OVERSCAN_LINES = 40;

/**
 * Lines a tag-depth request covers: every visible line of `frame` (not contiguous when regions
 * are folded) plus an overscan margin above and below, capped at `MAX_TAG_DEPTH_LINES`.
 */
export function tagDepthRequestLines(frame: ViewportFrame): number[] {
  const visible = frame.lines.map((l) => l.lineNumber).slice(0, MAX_TAG_DEPTH_LINES);
  const first = visible[0];
  const last = visible[visible.length - 1];
  if (first === undefined || last === undefined) {
    return [];
  }
  const margin = Math.max(
    0,
    Math.min(TAG_DEPTH_OVERSCAN_LINES, Math.floor((MAX_TAG_DEPTH_LINES - visible.length) / 2)),
  );
  const lines: number[] = [];
  for (let line = Math.max(1, first - margin); line < first; line += 1) {
    lines.push(line);
  }
  lines.push(...visible);
  for (let line = last + 1; line <= Math.min(frame.totalLines, last + margin); line += 1) {
    lines.push(line);
  }
  return lines;
}
