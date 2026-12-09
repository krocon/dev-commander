import { codePointLength, codePointToUtf16Index, toCodePoints } from '../editor-hit-test';
import {
  Caret,
  DecorationItem,
  EditorDerivedEvent,
  EditorPosition,
  EncodingKind,
  FrameColorSwatch,
  HighlightSpan,
  IndentStyle,
  LanguageId,
  LineEnding,
  MatchingBracketPair,
  RecentEditEntry,
  SearchOptions,
  TokenKind,
  VimMode,
} from '../editor-backend.models';

export interface BufferSnapshot {
  text: string;
  carets: Caret[];
}

export type UndoCoalesceKind = 'insert' | 'deleteBackward' | 'deleteForward' | 'none';
export type UndoCharClass = 'word' | 'space' | 'punct' | 'newline';

export interface UndoCoalesceState {
  kind: UndoCoalesceKind;
  charClass: UndoCharClass;
  timestampMs: number;
}

export interface ViewportWindow {
  firstLine: number;
  visibleRows: number;
  firstCol: number;
  visibleCols: number;
}

export interface MemoryBuffer {
  id: string;
  title: string;
  path: string | null;
  text: string;
  savedText: string;
  revision: number;
  lastRevisionText: string;
  rawBytes: Uint8Array | null;
  lineEnding: LineEnding;
  encoding: EncodingKind;
  language: LanguageId;
  indentStyle: IndentStyle;
  tabSize: number;
  vimEnabled: boolean;
  vimMode: VimMode;
  vimPendingKeys: string;
  vimActiveRegister: string | null;
  vimCommandPrefix: string;
  vimCommandLine: string;
  ignoredSpellWords: Set<string>;
  carets: Caret[];
  secondaryCarets: Caret[];
  cursorHistory: Caret[][];
  undoStack: BufferSnapshot[];
  redoStack: BufferSnapshot[];
  lastCoalesce: UndoCoalesceState | null;
  decorations: DecorationItem[];
  collapsedFolds: Set<number>;
  lastViewport: ViewportWindow;
  secondaryViewport: ViewportWindow;
  readOnly: boolean;
  truncated: boolean;
  largeFileWarning: string | null;
}

export const UNDO_COALESCE_WINDOW_MS = 750;

export function classifyUndoChar(text: string): UndoCharClass {
  if (!text || text.includes('\n')) {
    return 'newline';
  }
  const ch = text[0] ?? '';
  if (/[A-Za-z0-9_$]/.test(ch)) {
    return 'word';
  }
  if (/\s/.test(ch)) {
    return 'space';
  }
  return 'punct';
}

export function encodingToWebLabel(encoding: EncodingKind): string {
  switch (encoding) {
    case 'utf8':
    case 'utf8Bom':
      return 'utf-8';
    case 'utf16Le':
      return 'utf-16le';
    case 'utf16Be':
      return 'utf-16be';
    case 'windows1252':
    case 'latin1':
      return 'windows-1252';
    case 'shiftJis':
      return 'shift_jis';
    case 'eucKr':
      return 'euc-kr';
    case 'gb18030':
      return 'gb18030';
  }
}

export function normalizeNewlines(text: string): string {
  return text.replace(/\r\n/g, '\n').replace(/\r/g, '\n');
}

export function comparePos(a: EditorPosition, b: EditorPosition): number {
  return a.line !== b.line ? a.line - b.line : a.column - b.column;
}

export function orderedCaret(c: Caret): [EditorPosition, EditorPosition] {
  return comparePos(c.anchor, c.head) <= 0 ? [c.anchor, c.head] : [c.head, c.anchor];
}

export function splitLines(text: string): string[] {
  return text.split('\n');
}

export function posToOffset(text: string, pos: EditorPosition): number {
  const lines = splitLines(text);
  const lineIdx = Math.max(0, Math.min(pos.line - 1, lines.length - 1));
  let offset = 0;
  for (let i = 0; i < lineIdx; i += 1) {
    offset += (lines[i]?.length ?? 0) + 1;
  }
  const lineText = lines[lineIdx] ?? '';
  const colUtf16 = codePointToUtf16Index(lineText, Math.max(0, pos.column - 1));
  return offset + colUtf16;
}

export function offsetToPos(text: string, offset: number): EditorPosition {
  const clamped = Math.max(0, Math.min(offset, text.length));
  let line = 1;
  let col = 1;
  for (let i = 0; i < clamped;) {
    const code = text.charCodeAt(i);
    if (code === 10) {
      line += 1;
      col = 1;
      i += 1;
    } else if (
      code >= 0xd800 &&
      code <= 0xdbff &&
      i + 1 < clamped &&
      text.charCodeAt(i + 1) >= 0xdc00 &&
      text.charCodeAt(i + 1) <= 0xdfff
    ) {
      col += 1;
      i += 2;
    } else {
      col += 1;
      i += 1;
    }
  }
  return { line, column: col };
}

export const PYTHON_KEYWORDS = new Set([
  'False',
  'None',
  'True',
  'and',
  'as',
  'assert',
  'async',
  'await',
  'break',
  'case',
  'class',
  'continue',
  'def',
  'del',
  'elif',
  'else',
  'except',
  'finally',
  'for',
  'from',
  'global',
  'if',
  'import',
  'in',
  'is',
  'lambda',
  'match',
  'nonlocal',
  'not',
  'or',
  'pass',
  'raise',
  'return',
  'try',
  'while',
  'with',
  'yield',
]);

export const CODE_KEYWORDS = new Set([
  'abstract',
  'as',
  'assert',
  'async',
  'await',
  'break',
  'case',
  'catch',
  'class',
  'const',
  'continue',
  'default',
  'do',
  'else',
  'enum',
  'export',
  'extends',
  'false',
  'final',
  'finally',
  'fn',
  'for',
  'from',
  'function',
  'if',
  'impl',
  'implements',
  'import',
  'in',
  'instanceof',
  'interface',
  'let',
  'loop',
  'match',
  'mod',
  'mut',
  'native',
  'new',
  'null',
  'of',
  'override',
  'package',
  'permits',
  'private',
  'protected',
  'pub',
  'public',
  'readonly',
  'record',
  'return',
  'sealed',
  'self',
  'static',
  'struct',
  'super',
  'switch',
  'synchronized',
  'this',
  'throw',
  'throws',
  'trait',
  'transient',
  'true',
  'try',
  'type',
  'undefined',
  'use',
  'var',
  'void',
  'volatile',
  'when',
  'where',
  'while',
  'yield',
]);

export const SQL_KEYWORDS = new Set([
  'SELECT',
  'FROM',
  'WHERE',
  'JOIN',
  'LEFT',
  'RIGHT',
  'INNER',
  'ON',
  'GROUP',
  'BY',
  'ORDER',
  'LIMIT',
  'INSERT',
  'INTO',
  'VALUES',
  'UPDATE',
  'SET',
  'DELETE',
  'CREATE',
  'TABLE',
  'AS',
  'AND',
  'OR',
  'NOT',
  'NULL',
]);

export const BUILTIN_TYPES = new Set([
  'string',
  'number',
  'boolean',
  'unknown',
  'never',
  'void',
  'usize',
  'u32',
  'u64',
  'i32',
  'i64',
  'bool',
  'str',
  'String',
  'Vec',
  'Option',
  'Result',
  'Promise',
  'Array',
]);

export type MarkupScanState = 'normal' | 'comment' | 'script' | 'style';

export function tokenizeMarkupLineInMemory(
  line: string,
  state: MarkupScanState,
  push: (startCol: number, endCol: number, tokenKind: TokenKind) => void,
): MarkupScanState {
  const len = line.length;
  let i = 0;

  while (i < len) {
    if (state === 'comment') {
      const closeIdx = line.indexOf('-->', i);
      if (closeIdx === -1) {
        push(i, len, 'comment');
        return 'comment';
      }
      push(i, closeIdx + 3, 'comment');
      i = closeIdx + 3;
      state = 'normal';
      continue;
    }

    if (state === 'script' || state === 'style') {
      const closingTag = state === 'script' ? '</script' : '</style';
      const lowerRest = line.slice(i).toLowerCase();
      const closeRel = lowerRest.indexOf(closingTag);
      const subLang: LanguageId = state === 'script' ? 'javaScript' : 'css';
      if (closeRel === -1) {
        const subSpans = highlightLineInMemory(subLang, line.slice(i), 0, len - i);
        for (const s of subSpans) {
          push(i + s.startCol, i + s.endCol, s.tokenKind);
        }
        return state;
      }
      if (closeRel > 0) {
        const subSpans = highlightLineInMemory(subLang, line.slice(i, i + closeRel), 0, closeRel);
        for (const s of subSpans) {
          push(i + s.startCol, i + s.endCol, s.tokenKind);
        }
        i += closeRel;
      }
      state = 'normal';
      continue;
    }

    if (line.startsWith('<!--', i)) {
      const closeIdx = line.indexOf('-->', i + 4);
      if (closeIdx === -1) {
        push(i, len, 'comment');
        return 'comment';
      }
      push(i, closeIdx + 3, 'comment');
      i = closeIdx + 3;
      continue;
    }

    if (line[i] === '<') {
      const openStart = i;
      i += 1;
      const isClosing = line[i] === '/';
      const isDecl = line[i] === '!' || line[i] === '?';
      if (isClosing || isDecl) {
        i += 1;
      }
      const tagNameStart = i;
      while (i < len && /[a-zA-Z0-9_:-]/.test(line[i] ?? '')) {
        i += 1;
      }
      const tagName = line.slice(tagNameStart, i).toLowerCase();
      if (i > tagNameStart) {
        push(openStart, i, 'keyword');
      } else {
        push(openStart, i, 'operator');
        continue;
      }

      const isDoctype = isDecl && tagName === 'doctype';
      let selfClosing = false;

      while (i < len && line[i] !== '>') {
        const ch = line[i] ?? '';
        if (/\s/.test(ch)) {
          i += 1;
          continue;
        }
        if (ch === '"' || ch === "'") {
          const quote = ch;
          const s = i;
          i += 1;
          while (i < len && line[i] !== quote) {
            i += 1;
          }
          if (i < len) {
            i += 1;
          }
          push(s, i, 'string');
          continue;
        }
        if (ch === '/' && line[i + 1] === '>') {
          selfClosing = true;
          push(i, i + 2, 'keyword');
          i += 2;
          break;
        }
        if (ch === '?' && line[i + 1] === '>') {
          selfClosing = true;
          push(i, i + 2, 'keyword');
          i += 2;
          break;
        }
        if (ch === '=' || ch === '/' || ch === '?') {
          push(i, i + 1, 'operator');
          i += 1;
          continue;
        }
        const attrStart = i;
        while (i < len && !/[\s=/>?]/.test(line[i] ?? '')) {
          i += 1;
        }
        if (i > attrStart) {
          push(attrStart, i, isDoctype ? 'keyword' : 'property');
        }
      }

      if (!selfClosing && i < len && line[i] === '>') {
        push(i, i + 1, 'keyword');
        i += 1;
      }

      if (!isClosing && !selfClosing && !isDecl) {
        if (tagName === 'script') {
          state = 'script';
        } else if (tagName === 'style') {
          state = 'style';
        }
      }
      continue;
    }

    i += 1;
  }

  return state;
}

export function advanceMarkupState(line: string, state: MarkupScanState): MarkupScanState {
  return tokenizeMarkupLineInMemory(line, state, () => {
    // State-only scan for lines before the visible viewport.
  });
}

export function highlightLineInMemory(
  language: LanguageId,
  line: string,
  firstCol: number,
  visibleCols: number,
  markupState: MarkupScanState = 'normal',
): HighlightSpan[] {
  if (!line || language === 'plainText') {
    return [];
  }
  const raw: HighlightSpan[] = [];
  const push = (startCol: number, endCol: number, tokenKind: TokenKind): void => {
    if (startCol >= endCol || tokenKind === 'plain') {
      return;
    }
    raw.push({ startCol, endCol, tokenKind });
  };

  if (language === 'html' || language === 'xml') {
    tokenizeMarkupLineInMemory(line, markupState, push);
  } else if (language === 'http') {
    const trimmed = line.trimStart();
    if (trimmed.startsWith('###')) {
      push(0, line.length, 'type');
    } else if (trimmed.startsWith('#') || trimmed.startsWith('//')) {
      push(0, line.length, 'comment');
    } else if (/^(GET|POST|PUT|PATCH|DELETE|HEAD|OPTIONS|GRAPHQL)\b/.test(trimmed)) {
      const idx = line.indexOf(trimmed);
      const sp = line.indexOf(' ', idx);
      push(idx, sp > idx ? sp : line.length, 'keyword');
      if (sp > idx) {
        push(sp + 1, line.length, 'string');
      }
    } else if (trimmed.startsWith('@')) {
      const eq = line.indexOf('=');
      push(0, eq > 0 ? eq : line.length, 'property');
    } else if (line.includes(':')) {
      const colon = line.indexOf(':');
      push(0, colon, 'property');
      push(colon + 1, line.length, 'string');
    }
  } else if (language === 'markdown') {
    const trimmed = line.trimStart();
    if (trimmed.startsWith('#')) {
      push(0, line.length, 'keyword');
    } else if (trimmed.startsWith('```') || trimmed.startsWith('>')) {
      push(0, line.length, 'comment');
    }
  } else {
    let i = 0;
    const len = line.length;
    while (i < len) {
      const ch = line[i] ?? '';
      if (ch === '/' && line[i + 1] === '/') {
        push(i, len, 'comment');
        break;
      }
      if (ch === '-' && line[i + 1] === '-' && language === 'sql') {
        push(i, len, 'comment');
        break;
      }
      if (
        ch === '#' &&
        (language === 'python' ||
          language === 'yaml' ||
          language === 'toml' ||
          language === 'dockerfile' ||
          language === 'shell')
      ) {
        push(i, len, 'comment');
        break;
      }
      if (language === 'python' && ch === '@') {
        const start = i;
        i += 1;
        while (i < len && /[a-zA-Z0-9_.]/.test(line[i] ?? '')) {
          i += 1;
        }
        push(start, i, 'keyword');
        continue;
      }
      if (language === 'python' && (line.startsWith('"""', i) || line.startsWith("'''", i))) {
        const delim = line.slice(i, i + 3);
        const start = i;
        i += 3;
        const closeIdx = line.indexOf(delim, i);
        i = closeIdx >= 0 ? closeIdx + 3 : len;
        push(start, i, 'string');
        continue;
      }
      if (language === 'java' && ch === '@' && /[a-zA-Z_$]/.test(line[i + 1] ?? '')) {
        const start = i;
        i += 1;
        while (i < len && /[a-zA-Z0-9_$.]/.test(line[i] ?? '')) {
          i += 1;
        }
        push(start, i, 'type');
        continue;
      }
      if (ch === '"' || ch === "'" || ch === '`') {
        const quote = ch;
        const start = i;
        i += 1;
        while (i < len && line[i] !== quote) {
          if (line[i] === '\\' && i + 1 < len) {
            i += 2;
            continue;
          }
          i += 1;
        }
        if (i < len) {
          i += 1;
        }
        if (language === 'json' && line.slice(i).trimStart().startsWith(':')) {
          push(start, i, 'property');
        } else {
          push(start, i, 'string');
        }
        continue;
      }
      if (ch >= '0' && ch <= '9') {
        const start = i;
        while (i < len && /[0-9a-zA-Z_.]/.test(line[i] ?? '')) {
          i += 1;
        }
        push(start, i, 'number');
        continue;
      }
      if (/[a-zA-Z_$]/.test(ch)) {
        const start = i;
        const prevIsDot = start > 0 && line[start - 1] === '.';
        while (i < len && /[a-zA-Z0-9_$]/.test(line[i] ?? '')) {
          i += 1;
        }
        const word = line.slice(start, i);
        const followedByParen = line[i] === '(';
        let kind: TokenKind = 'plain';
        if (language === 'sql' && SQL_KEYWORDS.has(word.toUpperCase())) {
          kind = 'keyword';
        } else if (language === 'python' && PYTHON_KEYWORDS.has(word)) {
          kind = 'keyword';
        } else if (language !== 'python' && CODE_KEYWORDS.has(word)) {
          kind = 'keyword';
        } else if (BUILTIN_TYPES.has(word) || /^[A-Z][a-zA-Z0-9_]*$/.test(word)) {
          kind = 'type';
        } else if (followedByParen) {
          kind = 'function';
        } else if (prevIsDot || (language === 'yaml' && line[i] === ':')) {
          kind = 'property';
        }
        push(start, i, kind);
        continue;
      }
      if (/[+\-*/%=!<>|&?:]/.test(ch)) {
        push(i, i + 1, 'operator');
      }
      i += 1;
    }
  }

  const colEnd = firstCol + visibleCols;
  const clipped: HighlightSpan[] = [];
  for (const span of raw) {
    if (span.endCol <= firstCol || span.startCol >= colEnd) {
      continue;
    }
    const s = Math.max(span.startCol, firstCol) - firstCol;
    const e = Math.min(span.endCol, colEnd) - firstCol;
    if (s < e) {
      clipped.push({ startCol: s, endCol: e, tokenKind: span.tokenKind });
    }
  }
  return clipped;
}

export function extractLineColorsInMemory(
  lineNumber: number,
  line: string,
  firstCol: number,
  visibleCols: number,
): FrameColorSwatch[] {
  const results: FrameColorSwatch[] = [];
  const regex = /#(?:[0-9a-fA-F]{8}|[0-9a-fA-F]{6}|[0-9a-fA-F]{4}|[0-9a-fA-F]{3})\b/g;
  const colEnd = firstCol + visibleCols;
  let match = regex.exec(line);
  while (match) {
    const raw = match[0];
    const startCol = match.index;
    const endCol = startCol + raw.length;
    if (endCol > firstCol && startCol < colEnd) {
      const digits = raw.slice(1);
      const hex =
        digits.length === 3 || digits.length === 4
          ? `#${digits[0]}${digits[0]}${digits[1]}${digits[1]}${digits[2]}${digits[2]}`.toLowerCase()
          : `#${digits.slice(0, 6)}`.toLowerCase();
      results.push({
        lineNumber,
        startCol: Math.max(startCol, firstCol) - firstCol,
        endCol: Math.min(endCol, colEnd) - firstCol,
        hex,
        raw,
      });
    }
    match = regex.exec(line);
  }
  return results;
}

export function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

export function preserveReplacementCase(original: string, replacement: string): string {
  if (!original || !replacement) return replacement;
  if (original === original.toUpperCase() && /[A-Z]/.test(original)) {
    return replacement.toUpperCase();
  }
  if (original === original.toLowerCase()) {
    return replacement.toLowerCase();
  }
  if (
    original[0] === original[0]?.toUpperCase() &&
    original.slice(1) === original.slice(1).toLowerCase()
  ) {
    return replacement[0].toUpperCase() + replacement.slice(1).toLowerCase();
  }
  return replacement;
}

export function buildSearchRegex(query: string, options: SearchOptions): RegExp {
  const core = options.regex ? query : escapeRegExp(query);
  const pattern = options.wholeWord ? `\\b(?:${core})\\b` : core;
  const flags = options.caseSensitive ? 'gm' : 'gim';
  return new RegExp(pattern, flags);
}

export const UTF8_ENCODER = typeof TextEncoder !== 'undefined' ? new TextEncoder() : null;

export function utf8ByteLength(text: string): number {
  if (!text) return 0;
  if (UTF8_ENCODER) {
    return UTF8_ENCODER.encode(text).length;
  }
  let bytes = 0;
  for (let i = 0; i < text.length; i += 1) {
    const code = text.charCodeAt(i);
    if (code < 0x80) bytes += 1;
    else if (code < 0x800) bytes += 2;
    else if (code >= 0xd800 && code <= 0xdbff) {
      bytes += 4;
      i += 1;
    } else bytes += 3;
  }
  return bytes;
}

export function matchingOpenForClose(ch: string): string | null {
  if (ch === ')') return '(';
  if (ch === ']') return '[';
  if (ch === '}') return '{';
  return null;
}

export function findMatchingBracketInMemory(
  lines: readonly string[],
  caretPos: EditorPosition,
): MatchingBracketPair | null {
  const MAX_FULL_SCAN = 2000;
  const CONTEXT = 256;
  const MAX_LINE_CHARS = 4096;
  const totalLines = lines.length;
  const startIdx = totalLines <= MAX_FULL_SCAN ? 0 : Math.max(0, caretPos.line - 1 - CONTEXT);
  const endIdx =
    totalLines <= MAX_FULL_SCAN ? totalLines : Math.min(totalLines, caretPos.line - 1 + CONTEXT);

  const stack: Array<{ ch: string; pos: EditorPosition }> = [];
  const pairs: MatchingBracketPair[] = [];
  let inBlockComment = false;

  for (let lineIdx = startIdx; lineIdx < endIdx; lineIdx += 1) {
    const line = lines[lineIdx] ?? '';
    const chars = toCodePoints(line);
    if (chars.length > MAX_LINE_CHARS) {
      continue;
    }
    const lineNumber = lineIdx + 1;
    let i = 0;
    while (i < chars.length) {
      const ch = chars[i] ?? '';
      const next = chars[i + 1] ?? '';
      if (inBlockComment) {
        if (ch === '*' && next === '/') {
          inBlockComment = false;
          i += 2;
        } else {
          i += 1;
        }
        continue;
      }
      if (ch === '/' && next === '/') {
        break;
      }
      if (ch === '/' && next === '*') {
        inBlockComment = true;
        i += 2;
        continue;
      }
      if (ch === '"' || ch === "'" || ch === '`') {
        const quote = ch;
        i += 1;
        while (i < chars.length) {
          if (chars[i] === '\\' && i + 1 < chars.length) {
            i += 2;
            continue;
          }
          if (chars[i] === quote) {
            i += 1;
            break;
          }
          i += 1;
        }
        continue;
      }
      if (ch === '(' || ch === '[' || ch === '{') {
        stack.push({ ch, pos: { line: lineNumber, column: i + 1 } });
      } else {
        const expected = matchingOpenForClose(ch);
        if (expected) {
          let matchIdx = -1;
          for (let s = stack.length - 1; s >= 0; s -= 1) {
            if (stack[s]?.ch === expected) {
              matchIdx = s;
              break;
            }
          }
          if (matchIdx >= 0) {
            const openEntry = stack[matchIdx];
            stack.length = matchIdx;
            if (openEntry) {
              pairs.push({
                open: openEntry.pos,
                close: { line: lineNumber, column: i + 1 },
              });
            }
          }
        }
      }
      i += 1;
    }
  }

  const exact = pairs.find(
    (p) =>
      (p.open.line === caretPos.line && p.open.column === caretPos.column) ||
      (p.close.line === caretPos.line && p.close.column === caretPos.column),
  );
  if (exact) return exact;
  if (caretPos.column > 1) {
    const prevCol = caretPos.column - 1;
    return (
      pairs.find(
        (p) =>
          (p.open.line === caretPos.line && p.open.column === prevCol) ||
          (p.close.line === caretPos.line && p.close.column === prevCol),
      ) ?? null
    );
  }
  return null;
}

/**
 * Complete browser & Vitest in-memory implementation of `EditorBackendApi`.
 * Mirrors `crates/dc-editor-core` semantics for standalone web mode and deterministic unit tests.
 */
