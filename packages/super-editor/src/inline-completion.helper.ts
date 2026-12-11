import { EditorPosition } from './editor-backend.models';
import { EditorInlineCompletion } from './editor-intelligence.models';

export interface SplitGhostText {
  readonly firstLine: string;
  readonly extraLines: readonly string[];
}

export interface PartialGhostAccept {
  readonly accepted: string;
  readonly remaining: string;
}

const MULTI_CHAR_OPERATOR_RE = /^(?:===|!==|=>|==|!=|<=|>=|&&|\|\||::|->|\?\?|\.\.\.)/;
const WORD_TOKEN_RE = /^[\p{L}\p{N}_$]+/u;

/** Splits ghost text into the inline first line and subsequent virtual block lines. */
export function splitInlineGhostText(text: string): SplitGhostText {
  const normalized = text.replace(/\r\n/g, '\n');
  const newlineIdx = normalized.indexOf('\n');
  if (newlineIdx === -1) {
    return { firstLine: normalized, extraLines: [] };
  }
  return {
    firstLine: normalized.slice(0, newlineIdx),
    extraLines: normalized.slice(newlineIdx + 1).split('\n'),
  };
}

/**
 * Extracts the next logical word/token from an inline ghost suggestion for word-by-word acceptance.
 * Always makes forward progress whenever `text` is non-empty.
 */
export function extractNextInlineWord(text: string): PartialGhostAccept {
  if (!text) {
    return { accepted: '', remaining: '' };
  }

  let cursor = 0;
  // Consume a leading newline + indentation if we are at a line boundary.
  if (text[cursor] === '\n') {
    cursor += 1;
    while (cursor < text.length && (text[cursor] === ' ' || text[cursor] === '\t')) {
      cursor += 1;
    }
  } else {
    // Consume leading horizontal spaces before the next word/token.
    while (cursor < text.length && (text[cursor] === ' ' || text[cursor] === '\t')) {
      cursor += 1;
    }
  }

  if (cursor >= text.length) {
    return { accepted: text, remaining: '' };
  }

  const rest = text.slice(cursor);
  if (rest[0] === '\n') {
    // Only spaces before newline; accept them up to the newline.
    if (cursor > 0) {
      return { accepted: text.slice(0, cursor), remaining: rest };
    }
    return { accepted: '\n', remaining: text.slice(1) };
  }

  const wordMatch = WORD_TOKEN_RE.exec(rest);
  if (wordMatch?.[0]) {
    const end = cursor + wordMatch[0].length;
    return { accepted: text.slice(0, end), remaining: text.slice(end) };
  }

  const opMatch = MULTI_CHAR_OPERATOR_RE.exec(rest);
  if (opMatch?.[0]) {
    const end = cursor + opMatch[0].length;
    return { accepted: text.slice(0, end), remaining: text.slice(end) };
  }

  // Consume a single punctuation / symbol character (Unicode-safe via codePointAt).
  const cp = rest.codePointAt(0);
  const step = cp !== undefined && cp > 0xffff ? 2 : 1;
  const end = cursor + step;
  return { accepted: text.slice(0, end), remaining: text.slice(end) };
}

/**
 * Extracts the first line of an inline ghost suggestion for line-by-line acceptance.
 * When the remaining suggestion starts with `\n`, accepts the newline plus the next line.
 */
export function extractFirstInlineLine(text: string): PartialGhostAccept {
  if (!text) {
    return { accepted: '', remaining: '' };
  }
  const searchFrom = text.startsWith('\n') ? 1 : 0;
  const nlIdx = text.indexOf('\n', searchFrom);
  if (nlIdx === -1) {
    return { accepted: text, remaining: '' };
  }
  return {
    accepted: text.slice(0, nlIdx),
    remaining: text.slice(nlIdx),
  };
}

/**
 * Slices cached ghost candidates in 0 ms when the user types characters matching their prefix.
 */
export function sliceInlineCandidatesOnTypedText(
  candidates: readonly EditorInlineCompletion[],
  typedText: string,
): readonly EditorInlineCompletion[] {
  if (!typedText || candidates.length === 0) {
    return [];
  }
  const sliced: EditorInlineCompletion[] = [];
  for (const cand of candidates) {
    if (!cand.text.startsWith(typedText)) {
      continue;
    }
    const remainder = cand.text.slice(typedText.length);
    if (remainder.trim().length === 0) {
      continue;
    }
    sliced.push({
      ...cand,
      text: remainder,
      displayText: remainder,
      fromCache: true,
    });
  }
  return sliced;
}

/**
 * Slices bounded prefix (~4,000 chars) and suffix (~1,500 chars) around a 1-based editor caret.
 */
export function extractPrefixAndSuffixAtPosition(
  fullText: string,
  pos: EditorPosition,
  maxPrefixChars = 4_000,
  maxSuffixChars = 1_500,
): { readonly prefix: string; readonly suffix: string } {
  const lines = fullText.split('\n');
  const clampedLineIdx = Math.max(0, Math.min(lines.length - 1, pos.line - 1));
  let offset = 0;
  for (let i = 0; i < clampedLineIdx; i += 1) {
    offset += (lines[i]?.length ?? 0) + 1;
  }
  const currentLine = lines[clampedLineIdx] ?? '';
  const clampedCol = Math.max(0, Math.min(currentLine.length, pos.column - 1));
  offset += clampedCol;

  const rawPrefix = fullText.slice(0, offset);
  const rawSuffix = fullText.slice(offset);

  const prefix =
    rawPrefix.length > maxPrefixChars
      ? rawPrefix.slice(rawPrefix.length - maxPrefixChars)
      : rawPrefix;
  const suffix = rawSuffix.length > maxSuffixChars ? rawSuffix.slice(0, maxSuffixChars) : rawSuffix;
  return { prefix, suffix };
}

/** Import-like lines among the first lines of a file, sent along as extra FIM context. */
export function extractImportLines(head: string, maxImports = 16): string[] {
  return head
    .split('\n')
    .map((line) => line.trim())
    .filter(
      (line) =>
        line.startsWith('import ') ||
        line.startsWith('use ') ||
        line.startsWith('pub use ') ||
        line.startsWith('from '),
    )
    .slice(0, maxImports);
}

/** Advances a 1-based editor position by inserted text containing optional newlines. */
export function advancePositionByText(pos: EditorPosition, insertedText: string): EditorPosition {
  if (!insertedText) {
    return pos;
  }
  const parts = insertedText.replace(/\r\n/g, '\n').split('\n');
  if (parts.length === 1) {
    return { line: pos.line, column: pos.column + (parts[0]?.length ?? 0) };
  }
  const lastPart = parts[parts.length - 1] ?? '';
  return {
    line: pos.line + parts.length - 1,
    column: lastPart.length + 1,
  };
}
