import {
  EditorPosition,
  TextContextLimits,
  TextContextSlice,
  ViewportFrame,
} from './editor-backend.models';
import { codePointToUtf16Index } from './editor-hit-test';

/** Hard cap per excerpt part; mirrors `dc_editor_core::MAX_TEXT_CONTEXT_PART_CHARS`. */
export const MAX_TEXT_CONTEXT_PART_CHARS = 16_384;

/** Hard cap for head lines; mirrors `dc_editor_core::MAX_TEXT_CONTEXT_HEAD_LINES`. */
export const MAX_TEXT_CONTEXT_HEAD_LINES = 400;

/**
 * Context requested for one inline completion: the FIM window `dc-ai` keeps anyway
 * (`MAX_PREFIX_CHARS` / `MAX_SUFFIX_CHARS`) plus the first lines of the file for its imports.
 */
export const INLINE_COMPLETION_CONTEXT_LIMITS: TextContextLimits = {
  maxPrefixChars: 4_000,
  maxSuffixChars: 1_500,
  headLines: 80,
  headMaxChars: 8_000,
};

/** Header snippet of another open tab that accompanies an inline completion request. */
export const INLINE_COMPLETION_TAB_HEAD_LIMITS: TextContextLimits = {
  maxPrefixChars: 0,
  maxSuffixChars: 0,
  headLines: 12,
  headMaxChars: 400,
};

/** Whole lines kept on each side of the caret line in a Next-Edit document window. */
export const NEXT_EDIT_WINDOW_LINES = 60;

/**
 * Excerpt a Next-Edit window is cut from. Each side is as large as a backend ever returns, so
 * `NEXT_EDIT_WINDOW_LINES` lines fit unless they average more than ~270 characters.
 */
export const NEXT_EDIT_CONTEXT_LIMITS: TextContextLimits = {
  maxPrefixChars: MAX_TEXT_CONTEXT_PART_CHARS,
  maxSuffixChars: MAX_TEXT_CONTEXT_PART_CHARS,
  headLines: 0,
  headMaxChars: 0,
};

/** First lines of another open tab that accompany a Next-Edit request as a cross-file target. */
export const NEXT_EDIT_TAB_HEAD_LIMITS: TextContextLimits = {
  maxPrefixChars: 0,
  maxSuffixChars: 0,
  headLines: NEXT_EDIT_WINDOW_LINES,
  headMaxChars: MAX_TEXT_CONTEXT_PART_CHARS,
};

/** Consecutive whole document lines: `text` starts at the 1-based `startLine`. */
export interface TextLineWindow {
  readonly startLine: number;
  readonly text: string;
}

function clampChars(limit: number): number {
  return Math.max(0, Math.min(MAX_TEXT_CONTEXT_PART_CHARS, Math.floor(limit)));
}

/** A cut must not leave half of a surrogate pair at either end of an excerpt. */
function trimSplitSurrogates(part: string): string {
  let start = 0;
  let end = part.length;
  if (end > 0 && (part.charCodeAt(0) & 0xfc00) === 0xdc00) start = 1;
  if (end > start && (part.charCodeAt(end - 1) & 0xfc00) === 0xd800) end -= 1;
  return start === 0 && end === part.length ? part : part.slice(start, end);
}

/**
 * UTF-16 offset of a 1-based position (columns count Unicode scalars, as in Rust), clamped to the
 * last line and to the end of its line.
 */
function offsetOfPosition(text: string, pos: EditorPosition): number {
  let lineStart = 0;
  for (let line = 1; line < pos.line; line += 1) {
    const lineBreak = text.indexOf('\n', lineStart);
    if (lineBreak === -1) break;
    lineStart = lineBreak + 1;
  }
  const nextBreak = text.indexOf('\n', lineStart);
  const lineText = text.slice(lineStart, nextBreak === -1 ? text.length : nextBreak);
  return lineStart + codePointToUtf16Index(lineText, Math.max(0, pos.column - 1));
}

/** First `maxLines` lines joined by `\n` (no trailing line break), cut to `maxChars`. */
function headText(text: string, maxLines: number, maxChars: number): string {
  const lines = Math.max(0, Math.min(MAX_TEXT_CONTEXT_HEAD_LINES, Math.floor(maxLines)));
  const chars = clampChars(maxChars);
  if (lines === 0 || chars === 0) return '';
  let lastLineEnd = -1;
  for (let line = 0; line < lines; line += 1) {
    lastLineEnd = text.indexOf('\n', lastLineEnd + 1);
    if (lastLineEnd === -1) {
      return trimSplitSurrogates(text.slice(0, chars));
    }
  }
  return trimSplitSurrogates(text.slice(0, Math.min(lastLineEnd, chars)));
}

/**
 * TypeScript twin of `dc_editor_core::Document::text_context` for backends that hold the text in
 * memory. Both are checked against the same vectors in
 * `tests/conformance/editor-engine-conformance.json`.
 */
export function sliceTextContext(
  text: string,
  position: EditorPosition | null,
  limits: TextContextLimits,
): TextContextSlice {
  let prefix = '';
  let suffix = '';
  if (position) {
    const offset = offsetOfPosition(text, position);
    prefix = trimSplitSurrogates(
      text.slice(Math.max(0, offset - clampChars(limits.maxPrefixChars)), offset),
    );
    suffix = trimSplitSurrogates(text.slice(offset, offset + clampChars(limits.maxSuffixChars)));
  }
  return { prefix, suffix, head: headText(text, limits.headLines, limits.headMaxChars) };
}

/**
 * Whether an excerpt part of this length may have been cut by `limit`. Backends count Unicode
 * scalars or UTF-16 units and may drop half a surrogate pair, hence the tolerance of one. A part
 * that merely happens to be this long is treated as cut too, which only costs one line.
 */
function mayBeCut(part: string, limit: number): boolean {
  return part.length >= clampChars(limit) - 1;
}

/**
 * Head of a file reduced to whole lines: a head that filled `limits.headMaxChars` may end in the
 * middle of a line, and consumers that address the text by line and column (Next-Edit targets)
 * must never see such a partial line.
 */
export function wholeLinesOfHead(
  head: string,
  limits: Pick<TextContextLimits, 'headMaxChars'>,
): string {
  if (!mayBeCut(head, limits.headMaxChars)) {
    return head;
  }
  const lastBreak = head.lastIndexOf('\n');
  return lastBreak === -1 ? '' : head.slice(0, lastBreak);
}

/**
 * Window of whole lines around `caretLine`, cut from the `prefix` / `suffix` of an excerpt that
 * was read at a position on that line with `limits`: up to `linesAround` lines before and after
 * the caret line. A line that the character limit cut at either end of the excerpt is dropped, so
 * line and column numbers inside the window are those of the document. Resolves to `null` when
 * the caret line itself does not fit into the excerpt.
 */
export function lineWindowFromTextContext(
  slice: Pick<TextContextSlice, 'prefix' | 'suffix'>,
  caretLine: number,
  linesAround: number,
  limits: Pick<TextContextLimits, 'maxPrefixChars' | 'maxSuffixChars'>,
): TextLineWindow | null {
  // Last element: the caret line up to the caret. First element of `after`: the rest of it.
  const before = slice.prefix.split('\n');
  const after = slice.suffix.split('\n');
  if (mayBeCut(slice.prefix, limits.maxPrefixChars)) {
    if (before.length === 1) return null;
    before.shift();
  }
  if (mayBeCut(slice.suffix, limits.maxSuffixChars)) {
    if (after.length === 1) return null;
    after.pop();
  }
  const keep = Math.max(0, Math.floor(linesAround)) + 1;
  const keptBefore = before.slice(-keep);
  return {
    startLine: caretLine - (keptBefore.length - 1),
    text: keptBefore.join('\n') + after.slice(0, keep).join('\n'),
  };
}

/**
 * Cuts the excerpt out of the lines a `ViewportFrame` already holds, for backends without
 * `getTextContext`. Coarser than the backend call (limited to the visible window), but it costs no
 * round trip and never needs the full document. Resolves to `null` when the frame cannot be mapped
 * to document lines (horizontal scroll, folded lines, position outside the frame).
 */
export function textContextFromFrame(
  frame: ViewportFrame,
  position: EditorPosition,
  limits: TextContextLimits,
): TextContextSlice | null {
  const lineInFrame = position.line - frame.firstLine + 1;
  if (
    frame.firstCol !== 0 ||
    (frame.foldedLineStarts?.length ?? 0) > 0 ||
    lineInFrame < 1 ||
    lineInFrame > frame.lines.length
  ) {
    return null;
  }
  const slice = sliceTextContext(
    frame.lines.map((l) => l.text).join('\n'),
    { line: lineInFrame, column: position.column },
    limits,
  );
  return frame.firstLine === 1 ? slice : { ...slice, head: '' };
}
