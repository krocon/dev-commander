import { InjectionToken } from '@angular/core';
import { autoClosePartnerFor, expandPostfixClient, transformTextCase } from './editor-hit-test';

export type LineEnding = 'lf' | 'crlf' | 'cr';

export type EncodingKind =
  | 'utf8'
  | 'utf8Bom'
  | 'utf16Le'
  | 'utf16Be'
  | 'windows1252'
  | 'latin1'
  | 'shiftJis'
  | 'eucKr'
  | 'gb18030';

export type LanguageId =
  | 'plainText'
  | 'javaScript'
  | 'typeScript'
  | 'rust'
  | 'sql'
  | 'json'
  | 'xml'
  | 'html'
  | 'css'
  | 'markdown'
  | 'dockerfile'
  | 'toml'
  | 'yaml'
  | 'http'
  | 'shell'
  | 'svelte';

export type TokenKind =
  | 'keyword'
  | 'string'
  | 'number'
  | 'type'
  | 'function'
  | 'property'
  | 'comment'
  | 'operator'
  | 'plain';

export type DecorationKind =
  'error' | 'warning' | 'info' | 'hint' | 'deprecated' | 'unused' | 'searchHit';

export interface IndentStyle {
  useTabs: boolean;
  size: number;
}

export interface EditorPosition {
  /** 1-based line number. */
  line: number;
  /** 1-based column (Unicode scalar count). */
  column: number;
}

export interface Caret {
  anchor: EditorPosition;
  head: EditorPosition;
  virtualCol?: number | null;
}

export interface HighlightSpan {
  startCol: number;
  endCol: number;
  tokenKind: TokenKind;
}

export interface FrameDecoration {
  lineNumber: number;
  startCol: number;
  endCol: number;
  kind: DecorationKind;
  owner: string;
  message?: string | null;
  gutter?: string | null;
  wholeLine: boolean;
}

export interface FrameColorSwatch {
  lineNumber: number;
  startCol: number;
  endCol: number;
  hex: string;
  raw: string;
}

export interface FrameLine {
  lineNumber: number;
  text: string;
  displayWidth: number;
  runnableScript?: string | null;
}

export interface ViewportFrame {
  totalLines: number;
  firstLine: number;
  firstCol: number;
  lineEnding: LineEnding;
  encoding: EncodingKind;
  dirty: boolean;
  language: LanguageId;
  indentStyle: IndentStyle;
  caret: EditorPosition;
  carets: Caret[];
  lines: FrameLine[];
  spans: HighlightSpan[][];
  decorations: FrameDecoration[];
  colors: FrameColorSwatch[];
}

export interface SearchOptions {
  caseSensitive: boolean;
  wholeWord: boolean;
  regex: boolean;
  preserveCase?: boolean;
  inSelection?: boolean;
}

export interface SearchMatch {
  startChar: number;
  endChar: number;
  start: EditorPosition;
  end: EditorPosition;
  matchedText: string;
}

export interface BufferSummary {
  id: string;
  title: string;
  path: string | null;
  language: LanguageId;
  dirty: boolean;
  lineCount: number;
  lineEnding: LineEnding;
  encoding: EncodingKind;
  indentStyle: IndentStyle;
  readOnly?: boolean;
  truncated?: boolean;
  largeFileWarning?: string | null;
}

export interface DecorationItem {
  owner: string;
  kind: DecorationKind;
  startLine: number;
  startCol: number;
  endLine: number;
  endCol: number;
  message?: string | null;
  gutter?: string | null;
  wholeLine?: boolean;
}

export interface CreateBufferOptions {
  id?: string;
  title: string;
  path?: string | null;
  text?: string;
  language?: LanguageId;
  readOnly?: boolean;
  truncated?: boolean;
  largeFileWarning?: string | null;
}

export type EditOperation =
  | 'duplicateLine'
  | 'joinLines'
  | 'toggleCase'
  | 'sortLinesAsc'
  | 'sortLinesDesc'
  | 'reverseLines'
  | 'transposeLines'
  | 'indentLines'
  | 'unindentLines'
  | 'convertIndentsToSpaces'
  | 'convertIndentsToTabs'
  | 'toggleLineComment'
  | 'toggleBlockComment'
  | 'expandWordSelection'
  | 'moveLinesUp'
  | 'moveLinesDown'
  | 'copyLinesUp'
  | 'copyLinesDown'
  | 'deleteLines'
  | 'insertLineBelow'
  | 'insertLineAbove'
  | 'deleteWordLeft'
  | 'deleteWordRight'
  | 'trimTrailingWhitespace'
  | 'removeDuplicateLines'
  | 'addCursorAbove'
  | 'addCursorBelow'
  | 'addCursorsToLineEnds'
  | 'addNextOccurrence'
  | 'skipNextOccurrence'
  | 'selectAllOccurrences'
  | 'selectAll'
  | 'transformUpper'
  | 'transformLower'
  | 'transformTitle'
  | 'transformCamel'
  | 'transformPascal'
  | 'transformSnake'
  | 'transformKebab'
  | 'transformScreamingSnake'
  | 'expandPostfix';

export interface SelectionCopyPayload {
  readonly text: string;
  readonly wholeLine: boolean;
  readonly segments: readonly string[];
}

export interface EditorBackendApi {
  listBuffers(): Promise<BufferSummary[]>;
  createBuffer(options: CreateBufferOptions): Promise<BufferSummary>;
  openBuffer(path: string, initialText?: string): Promise<BufferSummary>;
  closeBuffer(bufferId: string): Promise<void>;
  saveBuffer(bufferId: string, targetPath?: string): Promise<BufferSummary>;
  reloadBuffer?(bufferId: string, diskText: string): Promise<BufferSummary>;
  getBufferText(bufferId: string): Promise<string>;
  getViewportFrame(
    bufferId: string,
    firstLine: number,
    visibleRows: number,
    firstCol?: number,
    visibleCols?: number,
  ): Promise<ViewportFrame>;
  insertText(bufferId: string, text: string): Promise<ViewportFrame>;
  insertWithAutoClose(bufferId: string, ch: string): Promise<ViewportFrame>;
  insertNewline(bufferId: string): Promise<ViewportFrame>;
  deleteBackward(bufferId: string): Promise<ViewportFrame>;
  deleteForward(bufferId: string): Promise<ViewportFrame>;
  setCaret(bufferId: string, position: EditorPosition): Promise<ViewportFrame>;
  addCaret(bufferId: string, position: EditorPosition): Promise<ViewportFrame>;
  toggleCaret(bufferId: string, position: EditorPosition): Promise<ViewportFrame>;
  setSelection(
    bufferId: string,
    anchor: EditorPosition,
    head: EditorPosition,
  ): Promise<ViewportFrame>;
  setBlockSelection(
    bufferId: string,
    anchor: EditorPosition,
    head: EditorPosition,
  ): Promise<ViewportFrame>;
  clearSecondaryCarets(bufferId: string): Promise<ViewportFrame>;
  undoCursor(bufferId: string): Promise<ViewportFrame>;
  getSelectedText(bufferId: string): Promise<SelectionCopyPayload>;
  cutSelection(bufferId: string): Promise<SelectionCopyPayload & { readonly frame: ViewportFrame }>;
  pasteText(bufferId: string, text: string, wholeLine?: boolean): Promise<ViewportFrame>;
  moveSelectedText(
    bufferId: string,
    targetPos: EditorPosition,
    copyOnly?: boolean,
  ): Promise<ViewportFrame>;
  replaceRange(
    bufferId: string,
    start: EditorPosition,
    end: EditorPosition,
    text: string,
  ): Promise<ViewportFrame>;
  replaceSingleMatch(
    bufferId: string,
    match: SearchMatch,
    replacement: string,
    options: SearchOptions,
  ): Promise<ViewportFrame>;
  undo(bufferId: string): Promise<ViewportFrame>;
  redo(bufferId: string): Promise<ViewportFrame>;
  runOperation(bufferId: string, operation: EditOperation): Promise<ViewportFrame>;
  search(bufferId: string, query: string, options: SearchOptions): Promise<SearchMatch[]>;
  replaceAll(
    bufferId: string,
    query: string,
    replacement: string,
    options: SearchOptions,
  ): Promise<{ replaced: number; frame: ViewportFrame }>;
  setLineEnding(bufferId: string, lineEnding: LineEnding): Promise<ViewportFrame>;
  setIndentStyle(bufferId: string, indentStyle: IndentStyle): Promise<ViewportFrame>;
  setLanguage?(bufferId: string, language: LanguageId): Promise<ViewportFrame>;
  setEncoding?(
    bufferId: string,
    encoding: EncodingKind,
    mode?: 'reopen' | 'save',
  ): Promise<ViewportFrame>;
  replaceAllText?(bufferId: string, text: string): Promise<ViewportFrame>;
  setDecorations(
    bufferId: string,
    owner: string,
    items: readonly DecorationItem[],
  ): Promise<ViewportFrame>;
  completeWords(bufferId: string, prefix: string, limit?: number): Promise<string[]>;
}

interface BufferSnapshot {
  text: string;
  carets: Caret[];
}

interface MemoryBuffer {
  id: string;
  title: string;
  path: string | null;
  text: string;
  savedText: string;
  lineEnding: LineEnding;
  encoding: EncodingKind;
  language: LanguageId;
  indentStyle: IndentStyle;
  carets: Caret[];
  cursorHistory: Caret[][];
  undoStack: BufferSnapshot[];
  redoStack: BufferSnapshot[];
  decorations: DecorationItem[];
  lastViewport: { firstLine: number; visibleRows: number; firstCol: number; visibleCols: number };
  readOnly: boolean;
  truncated: boolean;
  largeFileWarning: string | null;
}

export function detectLanguageFromPath(path: string | null | undefined): LanguageId {
  if (!path) {
    return 'plainText';
  }
  const normalized = path.replace(/\\/g, '/');
  const fileName = normalized.slice(normalized.lastIndexOf('/') + 1).toLowerCase();
  if (fileName === 'dockerfile' || fileName.startsWith('dockerfile.')) {
    return 'dockerfile';
  }
  const dotIdx = fileName.lastIndexOf('.');
  if (dotIdx < 0) {
    return 'plainText';
  }
  const ext = fileName.slice(dotIdx + 1);
  switch (ext) {
    case 'js':
    case 'mjs':
    case 'cjs':
    case 'jsx':
      return 'javaScript';
    case 'ts':
    case 'mts':
    case 'cts':
    case 'tsx':
      return 'typeScript';
    case 'rs':
      return 'rust';
    case 'sql':
      return 'sql';
    case 'json':
    case 'jsonc':
      return 'json';
    case 'xml':
    case 'svg':
      return 'xml';
    case 'html':
    case 'htm':
      return 'html';
    case 'css':
    case 'scss':
    case 'less':
      return 'css';
    case 'md':
    case 'markdown':
      return 'markdown';
    case 'toml':
      return 'toml';
    case 'yml':
    case 'yaml':
      return 'yaml';
    case 'http':
    case 'rest':
      return 'http';
    case 'sh':
    case 'bash':
    case 'zsh':
    case 'ps1':
      return 'shell';
    case 'svelte':
      return 'svelte';
    default:
      return 'plainText';
  }
}

export function detectLineEndingFromText(text: string): LineEnding {
  if (text.includes('\r\n')) {
    return 'crlf';
  }
  if (text.includes('\r')) {
    return 'cr';
  }
  return 'lf';
}

function normalizeNewlines(text: string): string {
  return text.replace(/\r\n/g, '\n').replace(/\r/g, '\n');
}

function comparePos(a: EditorPosition, b: EditorPosition): number {
  return a.line !== b.line ? a.line - b.line : a.column - b.column;
}

function orderedCaret(c: Caret): [EditorPosition, EditorPosition] {
  return comparePos(c.anchor, c.head) <= 0 ? [c.anchor, c.head] : [c.head, c.anchor];
}

function splitLines(text: string): string[] {
  return text.split('\n');
}

function posToOffset(text: string, pos: EditorPosition): number {
  const lines = splitLines(text);
  const lineIdx = Math.max(0, Math.min(pos.line - 1, lines.length - 1));
  let offset = 0;
  for (let i = 0; i < lineIdx; i += 1) {
    offset += (lines[i]?.length ?? 0) + 1;
  }
  const lineLen = lines[lineIdx]?.length ?? 0;
  const col = Math.max(0, Math.min(pos.column - 1, lineLen));
  return offset + col;
}

function offsetToPos(text: string, offset: number): EditorPosition {
  const clamped = Math.max(0, Math.min(offset, text.length));
  let line = 1;
  let col = 1;
  for (let i = 0; i < clamped; i += 1) {
    if (text[i] === '\n') {
      line += 1;
      col = 1;
    } else {
      col += 1;
    }
  }
  return { line, column: col };
}

const CODE_KEYWORDS = new Set([
  'as',
  'async',
  'await',
  'break',
  'case',
  'catch',
  'class',
  'const',
  'continue',
  'default',
  'else',
  'enum',
  'export',
  'extends',
  'false',
  'fn',
  'for',
  'from',
  'function',
  'if',
  'impl',
  'import',
  'in',
  'interface',
  'let',
  'loop',
  'match',
  'mod',
  'mut',
  'new',
  'null',
  'of',
  'override',
  'private',
  'protected',
  'pub',
  'public',
  'readonly',
  'return',
  'self',
  'static',
  'struct',
  'super',
  'switch',
  'this',
  'throw',
  'trait',
  'true',
  'try',
  'type',
  'undefined',
  'use',
  'var',
  'void',
  'where',
  'while',
]);

const SQL_KEYWORDS = new Set([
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

const BUILTIN_TYPES = new Set([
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

type MarkupScanState = 'normal' | 'comment' | 'script' | 'style';

function tokenizeMarkupLineInMemory(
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

function advanceMarkupState(line: string, state: MarkupScanState): MarkupScanState {
  return tokenizeMarkupLineInMemory(line, state, () => {
    // State-only scan for lines before the visible viewport.
  });
}

function highlightLineInMemory(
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
        (language === 'yaml' ||
          language === 'toml' ||
          language === 'dockerfile' ||
          language === 'shell')
      ) {
        push(i, len, 'comment');
        break;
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
        } else if (CODE_KEYWORDS.has(word)) {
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

function extractLineColorsInMemory(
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

function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

function preserveReplacementCase(original: string, replacement: string): string {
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

function buildSearchRegex(query: string, options: SearchOptions): RegExp {
  const core = options.regex ? query : escapeRegExp(query);
  const pattern = options.wholeWord ? `\\b(?:${core})\\b` : core;
  const flags = options.caseSensitive ? 'gm' : 'gim';
  return new RegExp(pattern, flags);
}

/**
 * Complete browser & Vitest in-memory implementation of `EditorBackendApi`.
 * Mirrors `crates/dc-editor-core` semantics for standalone web mode and deterministic unit tests.
 */
export class InMemoryEditorBackend implements EditorBackendApi {
  private readonly buffers = new Map<string, MemoryBuffer>();
  private nextId = 1;

  async listBuffers(): Promise<BufferSummary[]> {
    return Array.from(this.buffers.values()).map((buf) => this.toSummary(buf));
  }

  async createBuffer(options: CreateBufferOptions): Promise<BufferSummary> {
    const id = options.id ?? `buf-${this.nextId++}`;
    const rawText = options.text ?? '';
    const lineEnding = detectLineEndingFromText(rawText);
    const normalized = normalizeNewlines(rawText);
    const language = options.language ?? detectLanguageFromPath(options.path ?? options.title);

    const buf: MemoryBuffer = {
      id,
      title: options.title,
      path: options.path ?? null,
      text: normalized,
      savedText: normalized,
      lineEnding,
      encoding: 'utf8',
      language,
      indentStyle: { useTabs: false, size: 2 },
      carets: [{ anchor: { line: 1, column: 1 }, head: { line: 1, column: 1 } }],
      cursorHistory: [],
      undoStack: [],
      redoStack: [],
      decorations: [],
      lastViewport: { firstLine: 1, visibleRows: 40, firstCol: 0, visibleCols: 160 },
      readOnly: Boolean(options.readOnly || options.truncated),
      truncated: Boolean(options.truncated),
      largeFileWarning: options.largeFileWarning ?? null,
    };
    this.buffers.set(id, buf);
    return this.toSummary(buf);
  }

  async openBuffer(path: string, initialText = ''): Promise<BufferSummary> {
    for (const existing of this.buffers.values()) {
      if (existing.path === path) {
        return this.toSummary(existing);
      }
    }
    const normalized = path.replace(/\\/g, '/');
    const title = normalized.slice(normalized.lastIndexOf('/') + 1) || path;
    return this.createBuffer({ title, path, text: initialText });
  }

  async closeBuffer(bufferId: string): Promise<void> {
    this.buffers.delete(bufferId);
  }

  async saveBuffer(bufferId: string, targetPath?: string): Promise<BufferSummary> {
    const buf = this.requireBuffer(bufferId);
    if (buf.truncated) {
      throw new Error(
        'Refusing to save truncated large-file preview to disk to prevent data loss.',
      );
    }
    if (buf.readOnly) {
      throw new Error('Buffer is read-only and cannot be saved.');
    }
    if (targetPath) {
      buf.path = targetPath;
      const normalized = targetPath.replace(/\\/g, '/');
      buf.title = normalized.slice(normalized.lastIndexOf('/') + 1) || targetPath;
      buf.language = detectLanguageFromPath(targetPath);
    }
    buf.savedText = buf.text;
    return this.toSummary(buf);
  }

  async reloadBuffer(bufferId: string, diskText: string): Promise<BufferSummary> {
    const buf = this.requireBuffer(bufferId);
    const normalized = diskText.replace(/\r\n/g, '\n');
    buf.text = normalized;
    buf.savedText = normalized;
    buf.lineEnding = diskText.includes('\r\n') ? 'crlf' : 'lf';
    const lines = normalized.split('\n');
    const maxLine = Math.max(1, lines.length);
    const clampPos = (pos: EditorPosition): EditorPosition => {
      const line = Math.max(1, Math.min(maxLine, pos.line));
      const lineLen = (lines[line - 1] ?? '').length;
      const column = Math.max(1, Math.min(lineLen + 1, pos.column));
      return { line, column };
    };
    buf.carets = buf.carets.map((c) => ({
      anchor: clampPos(c.anchor),
      head: clampPos(c.head),
    }));
    if (buf.carets.length === 0) {
      buf.carets = [{ anchor: { line: 1, column: 1 }, head: { line: 1, column: 1 } }];
    }
    return this.toSummary(buf);
  }

  async getBufferText(bufferId: string): Promise<string> {
    return this.requireBuffer(bufferId).text;
  }

  async getViewportFrame(
    bufferId: string,
    firstLine: number,
    visibleRows: number,
    firstCol = 0,
    visibleCols = 160,
  ): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    buf.lastViewport = { firstLine, visibleRows, firstCol, visibleCols };
    return this.buildFrame(buf, firstLine, visibleRows, firstCol, visibleCols);
  }

  async insertText(bufferId: string, text: string): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    const normalizedInsert = normalizeNewlines(text);
    this.pushSnapshot(buf);

    const ranges = buf.carets
      .map((c) => {
        const [s, e] = orderedCaret(c);
        return { start: posToOffset(buf.text, s), end: posToOffset(buf.text, e) };
      })
      .sort((a, b) => a.start - b.start);

    let nextText = buf.text;
    for (let i = ranges.length - 1; i >= 0; i -= 1) {
      const r = ranges[i];
      if (!r) {
        continue;
      }
      nextText = nextText.slice(0, r.start) + normalizedInsert + nextText.slice(r.end);
    }

    let shift = 0;
    buf.text = nextText;
    buf.carets = ranges.map((r) => {
      const caretOffset = r.start + shift + normalizedInsert.length;
      shift += normalizedInsert.length - (r.end - r.start);
      const pos = offsetToPos(buf.text, caretOffset);
      return { anchor: pos, head: pos };
    });

    return this.frameFromLastViewport(buf);
  }

  async insertNewline(bufferId: string): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    const primary = buf.carets[0];
    const lines = splitLines(buf.text);
    const lineIdx = Math.max(0, (primary?.head.line ?? 1) - 1);
    const currentLine = lines[lineIdx] ?? '';
    const indentMatch = /^[\t ]*/.exec(currentLine);
    const indent = indentMatch ? indentMatch[0].slice(0, (primary?.head.column ?? 1) - 1) : '';
    return this.insertText(bufferId, `\n${indent}`);
  }

  async deleteBackward(bufferId: string): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    this.pushSnapshot(buf);

    const ranges = buf.carets
      .map((c) => {
        const [s, e] = orderedCaret(c);
        const start = posToOffset(buf.text, s);
        const end = posToOffset(buf.text, e);
        if (start < end) {
          return { start, end };
        }
        return start > 0 ? { start: start - 1, end: start } : { start, end };
      })
      .sort((a, b) => a.start - b.start);

    let nextText = buf.text;
    for (let i = ranges.length - 1; i >= 0; i -= 1) {
      const r = ranges[i];
      if (!r || r.start === r.end) {
        continue;
      }
      nextText = nextText.slice(0, r.start) + nextText.slice(r.end);
    }

    let shift = 0;
    buf.text = nextText;
    buf.carets = ranges.map((r) => {
      const pos = offsetToPos(buf.text, Math.max(0, r.start + shift));
      shift -= r.end - r.start;
      return { anchor: pos, head: pos };
    });

    return this.frameFromLastViewport(buf);
  }

  async deleteForward(bufferId: string): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    this.pushSnapshot(buf);

    const ranges = buf.carets
      .map((c) => {
        const [s, e] = orderedCaret(c);
        const start = posToOffset(buf.text, s);
        const end = posToOffset(buf.text, e);
        if (start < end) {
          return { start, end };
        }
        return start < buf.text.length ? { start, end: start + 1 } : { start, end };
      })
      .sort((a, b) => a.start - b.start);

    let nextText = buf.text;
    for (let i = ranges.length - 1; i >= 0; i -= 1) {
      const r = ranges[i];
      if (!r || r.start === r.end) {
        continue;
      }
      nextText = nextText.slice(0, r.start) + nextText.slice(r.end);
    }

    let shift = 0;
    buf.text = nextText;
    buf.carets = ranges.map((r) => {
      const pos = offsetToPos(buf.text, Math.max(0, r.start + shift));
      shift -= r.end - r.start;
      return { anchor: pos, head: pos };
    });

    return this.frameFromLastViewport(buf);
  }

  async setCaret(bufferId: string, position: EditorPosition): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    this.pushCursorHistory(buf);
    const clamped = this.clampPosition(buf.text, position);
    buf.carets = [{ anchor: clamped, head: clamped }];
    return this.frameFromLastViewport(buf);
  }

  async addCaret(bufferId: string, position: EditorPosition): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    this.pushCursorHistory(buf);
    const clamped = this.clampPosition(buf.text, position);
    const exists = buf.carets.some(
      (c) => c.head.line === clamped.line && c.head.column === clamped.column,
    );
    if (!exists) {
      buf.carets = [...buf.carets, { anchor: clamped, head: clamped }].sort((a, b) =>
        comparePos(a.head, b.head),
      );
    }
    return this.frameFromLastViewport(buf);
  }

  async toggleCaret(bufferId: string, position: EditorPosition): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    this.pushCursorHistory(buf);
    const clamped = this.clampPosition(buf.text, position);
    const existingIdx = buf.carets.findIndex(
      (c) => c.head.line === clamped.line && c.head.column === clamped.column,
    );
    if (existingIdx >= 0 && buf.carets.length > 1) {
      buf.carets = buf.carets.filter((_, idx) => idx !== existingIdx);
    } else if (existingIdx < 0) {
      buf.carets = [...buf.carets, { anchor: clamped, head: clamped }].sort((a, b) =>
        comparePos(a.head, b.head),
      );
    }
    return this.frameFromLastViewport(buf);
  }

  async setSelection(
    bufferId: string,
    anchor: EditorPosition,
    head: EditorPosition,
  ): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    this.pushCursorHistory(buf);
    buf.carets = [
      {
        anchor: this.clampPosition(buf.text, anchor),
        head: this.clampPosition(buf.text, head),
      },
    ];
    return this.frameFromLastViewport(buf);
  }

  async setBlockSelection(
    bufferId: string,
    anchor: EditorPosition,
    head: EditorPosition,
  ): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    this.pushCursorHistory(buf);
    const lines = splitLines(buf.text);
    const minLine = Math.max(1, Math.min(anchor.line, head.line));
    const maxLine = Math.min(lines.length, Math.max(anchor.line, head.line));
    const minCol = Math.max(1, Math.min(anchor.column, head.column));
    const maxCol = Math.max(1, Math.max(anchor.column, head.column));
    const nextCarets: Caret[] = [];
    for (let line = minLine; line <= maxLine; line += 1) {
      const maxAllowed = (lines[line - 1]?.length ?? 0) + 1;
      nextCarets.push({
        anchor: { line, column: Math.min(minCol, maxAllowed) },
        head: { line, column: Math.min(maxCol, maxAllowed) },
      });
    }
    if (nextCarets.length > 0) {
      buf.carets = nextCarets;
    }
    return this.frameFromLastViewport(buf);
  }

  async clearSecondaryCarets(bufferId: string): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    this.pushCursorHistory(buf);
    const primary = buf.carets[0] ?? {
      anchor: { line: 1, column: 1 },
      head: { line: 1, column: 1 },
    };
    buf.carets = [primary];
    return this.frameFromLastViewport(buf);
  }

  async undoCursor(bufferId: string): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    const prev = buf.cursorHistory.pop();
    if (prev && prev.length > 0) {
      buf.carets = prev;
    }
    return this.frameFromLastViewport(buf);
  }

  async insertWithAutoClose(bufferId: string, ch: string): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    const closingChars = new Set([')', ']', '}', '"', "'", '`']);
    const hasSelection = buf.carets.some((c) => comparePos(c.anchor, c.head) !== 0);
    const partner = autoClosePartnerFor(ch, buf.language, '');

    if (hasSelection && partner) {
      this.pushSnapshot(buf);
      const ranges = buf.carets
        .map((c) => {
          const [s, e] = orderedCaret(c);
          return { start: posToOffset(buf.text, s), end: posToOffset(buf.text, e) };
        })
        .sort((a, b) => a.start - b.start);
      let nextText = buf.text;
      for (let i = ranges.length - 1; i >= 0; i -= 1) {
        const r = ranges[i];
        if (!r) continue;
        const inner = nextText.slice(r.start, r.end);
        nextText = nextText.slice(0, r.start) + ch + inner + partner + nextText.slice(r.end);
      }
      let shift = 0;
      buf.text = nextText;
      buf.carets = ranges.map((r) => {
        const startPos = offsetToPos(buf.text, r.start + shift + 1);
        const endPos = offsetToPos(buf.text, r.end + shift + 1);
        shift += 2;
        return { anchor: startPos, head: endPos };
      });
      return this.frameFromLastViewport(buf);
    }

    if (!hasSelection && buf.carets.length === 1) {
      const primary = buf.carets[0];
      if (primary) {
        const offset = posToOffset(buf.text, primary.head);
        const nextChar = buf.text[offset] ?? '';
        // Overtype existing closing delimiter
        if (closingChars.has(ch) && nextChar === ch) {
          const nextPos = offsetToPos(buf.text, offset + 1);
          buf.carets = [{ anchor: nextPos, head: nextPos }];
          return this.frameFromLastViewport(buf);
        }
        const pairClose = autoClosePartnerFor(ch, buf.language, nextChar);
        if (pairClose) {
          this.pushSnapshot(buf);
          buf.text = buf.text.slice(0, offset) + ch + pairClose + buf.text.slice(offset);
          const insidePos = offsetToPos(buf.text, offset + 1);
          buf.carets = [{ anchor: insidePos, head: insidePos }];
          return this.frameFromLastViewport(buf);
        }
        // Auto-close HTML/XML/JSX opening tag on '>'
        if (
          ch === '>' &&
          (buf.language === 'html' ||
            buf.language === 'xml' ||
            buf.language === 'typeScript' ||
            buf.language === 'javaScript')
        ) {
          const before = buf.text.slice(Math.max(0, offset - 64), offset);
          const tagMatch = /<([A-Za-z][A-Za-z0-9_-]*)(?:\s[^<>]*)?$/.exec(before);
          const tagName = tagMatch?.[1];
          const voids = new Set(['br', 'hr', 'img', 'input', 'meta', 'link', 'area', 'col', 'wbr']);
          if (tagName && !before.endsWith('/') && !voids.has(tagName.toLowerCase())) {
            this.pushSnapshot(buf);
            const insertion = `></${tagName}>`;
            buf.text = buf.text.slice(0, offset) + insertion + buf.text.slice(offset);
            const insidePos = offsetToPos(buf.text, offset + 1);
            buf.carets = [{ anchor: insidePos, head: insidePos }];
            return this.frameFromLastViewport(buf);
          }
        }
      }
    }

    return this.insertText(bufferId, ch);
  }

  async getSelectedText(bufferId: string): Promise<SelectionCopyPayload> {
    const buf = this.requireBuffer(bufferId);
    const hasNonEmpty = buf.carets.some((c) => comparePos(c.anchor, c.head) !== 0);
    if (hasNonEmpty) {
      const segments = buf.carets.map((c) => {
        const [s, e] = orderedCaret(c);
        return buf.text.slice(posToOffset(buf.text, s), posToOffset(buf.text, e));
      });
      return { text: segments.join('\n'), wholeLine: false, segments };
    }
    const lines = splitLines(buf.text);
    const indices = this.selectedLineIndices(buf);
    const segments = indices.map((idx) => lines[idx] ?? '');
    return { text: `${segments.join('\n')}\n`, wholeLine: true, segments };
  }

  async cutSelection(
    bufferId: string,
  ): Promise<SelectionCopyPayload & { readonly frame: ViewportFrame }> {
    const payload = await this.getSelectedText(bufferId);
    this.requireBuffer(bufferId);
    if (payload.wholeLine) {
      const frame = await this.runOperation(bufferId, 'deleteLines');
      return { ...payload, frame };
    }
    const frame = await this.deleteBackward(bufferId);
    return { ...payload, frame };
  }

  async pasteText(bufferId: string, text: string, wholeLine = false): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    const normalized = normalizeNewlines(text);
    if (!normalized) {
      return this.frameFromLastViewport(buf);
    }
    const pasteLines = normalized.split('\n');
    // 1:1 multi-cursor paste when clipboard line count matches caret count
    if (buf.carets.length > 1 && pasteLines.length === buf.carets.length) {
      this.pushSnapshot(buf);
      const ranges = buf.carets
        .map((c, idx) => {
          const [s, e] = orderedCaret(c);
          return {
            start: posToOffset(buf.text, s),
            end: posToOffset(buf.text, e),
            value: pasteLines[idx] ?? '',
          };
        })
        .sort((a, b) => a.start - b.start);
      let nextText = buf.text;
      for (let i = ranges.length - 1; i >= 0; i -= 1) {
        const r = ranges[i];
        if (!r) continue;
        nextText = nextText.slice(0, r.start) + r.value + nextText.slice(r.end);
      }
      let shift = 0;
      buf.text = nextText;
      buf.carets = ranges.map((r) => {
        const endOffset = r.start + shift + r.value.length;
        shift += r.value.length - (r.end - r.start);
        const pos = offsetToPos(buf.text, endOffset);
        return { anchor: pos, head: pos };
      });
      return this.frameFromLastViewport(buf);
    }

    // Whole-line paste inserts above current line when selection is empty
    const primary = buf.carets[0];
    if (
      wholeLine &&
      buf.carets.length === 1 &&
      primary &&
      comparePos(primary.anchor, primary.head) === 0
    ) {
      this.pushSnapshot(buf);
      const lineStartOffset = posToOffset(buf.text, { line: primary.head.line, column: 1 });
      const withNewline = normalized.endsWith('\n') ? normalized : `${normalized}\n`;
      buf.text = buf.text.slice(0, lineStartOffset) + withNewline + buf.text.slice(lineStartOffset);
      const nextPos = { line: primary.head.line + 1, column: primary.head.column };
      const clamped = this.clampPosition(buf.text, nextPos);
      buf.carets = [{ anchor: clamped, head: clamped }];
      return this.frameFromLastViewport(buf);
    }

    return this.insertText(bufferId, normalized);
  }

  async moveSelectedText(
    bufferId: string,
    targetPos: EditorPosition,
    copyOnly = false,
  ): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    const primary = buf.carets[0];
    if (!primary || comparePos(primary.anchor, primary.head) === 0) {
      return this.frameFromLastViewport(buf);
    }
    const [s, e] = orderedCaret(primary);
    const startOffset = posToOffset(buf.text, s);
    const endOffset = posToOffset(buf.text, e);
    const targetOffset = posToOffset(buf.text, this.clampPosition(buf.text, targetPos));
    if (!copyOnly && targetOffset >= startOffset && targetOffset <= endOffset) {
      return this.frameFromLastViewport(buf);
    }
    const fragment = buf.text.slice(startOffset, endOffset);
    this.pushSnapshot(buf);
    if (copyOnly) {
      buf.text = buf.text.slice(0, targetOffset) + fragment + buf.text.slice(targetOffset);
      const newStart = offsetToPos(buf.text, targetOffset);
      const newEnd = offsetToPos(buf.text, targetOffset + fragment.length);
      buf.carets = [{ anchor: newStart, head: newEnd }];
    } else {
      const removed = buf.text.slice(0, startOffset) + buf.text.slice(endOffset);
      const adjustedTarget =
        targetOffset > endOffset ? targetOffset - (endOffset - startOffset) : targetOffset;
      buf.text = removed.slice(0, adjustedTarget) + fragment + removed.slice(adjustedTarget);
      const newStart = offsetToPos(buf.text, adjustedTarget);
      const newEnd = offsetToPos(buf.text, adjustedTarget + fragment.length);
      buf.carets = [{ anchor: newStart, head: newEnd }];
    }
    return this.frameFromLastViewport(buf);
  }

  async replaceRange(
    bufferId: string,
    start: EditorPosition,
    end: EditorPosition,
    text: string,
  ): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    const s = posToOffset(buf.text, this.clampPosition(buf.text, start));
    const e = posToOffset(buf.text, this.clampPosition(buf.text, end));
    const lo = Math.min(s, e);
    const hi = Math.max(s, e);
    const normalized = normalizeNewlines(text);
    this.pushSnapshot(buf);
    buf.text = buf.text.slice(0, lo) + normalized + buf.text.slice(hi);
    const endPos = offsetToPos(buf.text, lo + normalized.length);
    buf.carets = [{ anchor: endPos, head: endPos }];
    return this.frameFromLastViewport(buf);
  }

  async replaceSingleMatch(
    bufferId: string,
    match: SearchMatch,
    replacement: string,
    options: SearchOptions,
  ): Promise<ViewportFrame> {
    this.requireBuffer(bufferId);
    const actualReplacement = options.preserveCase
      ? preserveReplacementCase(match.matchedText, replacement)
      : replacement;
    return this.replaceRange(bufferId, match.start, match.end, actualReplacement);
  }

  async undo(bufferId: string): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    const prev = buf.undoStack.pop();
    if (prev) {
      buf.redoStack.push({ text: buf.text, carets: this.cloneCarets(buf.carets) });
      buf.text = prev.text;
      buf.carets = prev.carets;
    }
    return this.frameFromLastViewport(buf);
  }

  async redo(bufferId: string): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    const next = buf.redoStack.pop();
    if (next) {
      buf.undoStack.push({ text: buf.text, carets: this.cloneCarets(buf.carets) });
      buf.text = next.text;
      buf.carets = next.carets;
    }
    return this.frameFromLastViewport(buf);
  }

  async runOperation(bufferId: string, operation: EditOperation): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    const lines = splitLines(buf.text);
    const selectedLineIndexes = this.selectedLineIndices(buf);
    const primary = buf.carets[0] ?? {
      anchor: { line: 1, column: 1 },
      head: { line: 1, column: 1 },
    };

    if (operation === 'selectAll') {
      this.pushCursorHistory(buf);
      const lastLine = lines.length;
      const lastCol = (lines[lastLine - 1]?.length ?? 0) + 1;
      buf.carets = [{ anchor: { line: 1, column: 1 }, head: { line: lastLine, column: lastCol } }];
      return this.frameFromLastViewport(buf);
    }

    if (operation === 'addCursorAbove' || operation === 'addCursorBelow') {
      this.pushCursorHistory(buf);
      const delta = operation === 'addCursorAbove' ? -1 : 1;
      const refCaret =
        delta < 0 ? buf.carets[0] : (buf.carets[buf.carets.length - 1] ?? buf.carets[0]);
      if (refCaret) {
        const nextLine = Math.max(1, Math.min(lines.length, refCaret.head.line + delta));
        if (nextLine !== refCaret.head.line) {
          const nextPos = this.clampPosition(buf.text, {
            line: nextLine,
            column: refCaret.head.column,
          });
          buf.carets = [...buf.carets, { anchor: nextPos, head: nextPos }].sort((a, b) =>
            comparePos(a.head, b.head),
          );
        }
      }
      return this.frameFromLastViewport(buf);
    }

    if (operation === 'addCursorsToLineEnds') {
      this.pushCursorHistory(buf);
      buf.carets = selectedLineIndexes.map((idx) => {
        const col = (lines[idx]?.length ?? 0) + 1;
        return { anchor: { line: idx + 1, column: col }, head: { line: idx + 1, column: col } };
      });
      return this.frameFromLastViewport(buf);
    }

    if (
      operation === 'addNextOccurrence' ||
      operation === 'skipNextOccurrence' ||
      operation === 'selectAllOccurrences'
    ) {
      this.pushCursorHistory(buf);
      const lastCaret = buf.carets[buf.carets.length - 1] ?? primary;
      const [sPos, ePos] = orderedCaret(lastCaret);
      let sOff = posToOffset(buf.text, sPos);
      let eOff = posToOffset(buf.text, ePos);
      if (sOff === eOff) {
        const frame = await this.runOperation(bufferId, 'expandWordSelection');
        if (operation !== 'selectAllOccurrences') {
          return frame;
        }
        const updatedPrimary = buf.carets[0] ?? primary;
        const [ns, ne] = orderedCaret(updatedPrimary);
        sOff = posToOffset(buf.text, ns);
        eOff = posToOffset(buf.text, ne);
      }
      const needle = buf.text.slice(sOff, eOff);
      if (!needle) {
        return this.frameFromLastViewport(buf);
      }
      const allOffsets: number[] = [];
      let searchFrom = 0;
      while (searchFrom <= buf.text.length) {
        const found = buf.text.indexOf(needle, searchFrom);
        if (found < 0) break;
        allOffsets.push(found);
        searchFrom = found + Math.max(1, needle.length);
      }
      if (operation === 'selectAllOccurrences') {
        buf.carets = allOffsets.map((off) => ({
          anchor: offsetToPos(buf.text, off),
          head: offsetToPos(buf.text, off + needle.length),
        }));
      } else {
        const existingStarts = new Set(
          buf.carets.map((c) => posToOffset(buf.text, orderedCaret(c)[0])),
        );
        const nextOff =
          allOffsets.find((off) => off > sOff && !existingStarts.has(off)) ??
          allOffsets.find((off) => !existingStarts.has(off));
        if (nextOff !== undefined) {
          const nextCaret: Caret = {
            anchor: offsetToPos(buf.text, nextOff),
            head: offsetToPos(buf.text, nextOff + needle.length),
          };
          if (operation === 'skipNextOccurrence' && buf.carets.length > 0) {
            buf.carets = [...buf.carets.slice(0, -1), nextCaret];
          } else {
            buf.carets = [...buf.carets, nextCaret];
          }
        }
      }
      return this.frameFromLastViewport(buf);
    }

    if (operation === 'expandWordSelection') {
      const lineIdx = Math.max(0, Math.min(primary.head.line - 1, lines.length - 1));
      const line = lines[lineIdx] ?? '';
      const col0 = Math.max(0, Math.min(primary.head.column - 1, line.length));
      const [sPos, ePos] = orderedCaret(primary);
      const isEmpty = comparePos(sPos, ePos) === 0;
      let startCol = col0;
      let endCol = col0;
      if (isEmpty) {
        while (startCol > 0 && /[a-zA-Z0-9_$]/.test(line[startCol - 1] ?? '')) {
          startCol -= 1;
        }
        while (endCol < line.length && /[a-zA-Z0-9_$]/.test(line[endCol] ?? '')) {
          endCol += 1;
        }
      }
      if (startCol === endCol) {
        buf.carets = [
          {
            anchor: { line: lineIdx + 1, column: 1 },
            head: { line: lineIdx + 1, column: line.length + 1 },
          },
        ];
      } else {
        buf.carets = [
          {
            anchor: { line: lineIdx + 1, column: startCol + 1 },
            head: { line: lineIdx + 1, column: endCol + 1 },
          },
        ];
      }
      return this.frameFromLastViewport(buf);
    }

    this.pushSnapshot(buf);

    switch (operation) {
      case 'duplicateLine': {
        for (let i = selectedLineIndexes.length - 1; i >= 0; i -= 1) {
          const idx = selectedLineIndexes[i];
          if (idx !== undefined) {
            lines.splice(idx + 1, 0, lines[idx] ?? '');
          }
        }
        buf.text = lines.join('\n');
        break;
      }
      case 'joinLines': {
        const first = selectedLineIndexes[0] ?? 0;
        const last =
          selectedLineIndexes.length > 1
            ? (selectedLineIndexes[selectedLineIndexes.length - 1] ?? first)
            : Math.min(first + 1, lines.length - 1);
        if (last > first) {
          let joined = lines[first] ?? '';
          for (let i = first + 1; i <= last; i += 1) {
            const trimmed = (lines[i] ?? '').trimStart();
            if (trimmed) {
              joined = joined && !joined.endsWith(' ') ? `${joined} ${trimmed}` : joined + trimmed;
            }
          }
          lines.splice(first, last - first + 1, joined);
          buf.text = lines.join('\n');
        }
        break;
      }
      case 'toggleCase': {
        const [s, e] = orderedCaret(primary);
        const start = posToOffset(buf.text, s);
        const end = posToOffset(buf.text, e);
        if (start < end) {
          const slice = buf.text.slice(start, end);
          const toggled = /[a-z]/.test(slice) ? slice.toUpperCase() : slice.toLowerCase();
          buf.text = buf.text.slice(0, start) + toggled + buf.text.slice(end);
        }
        break;
      }
      case 'sortLinesAsc':
      case 'sortLinesDesc': {
        const asc = operation === 'sortLinesAsc';
        const hasRange = selectedLineIndexes.length > 1;
        const first = hasRange ? (selectedLineIndexes[0] ?? 0) : 0;
        const last = hasRange
          ? (selectedLineIndexes[selectedLineIndexes.length - 1] ?? lines.length - 1)
          : lines.length - 1;
        const slice = lines.slice(first, last + 1).sort((a, b) => {
          const cmp = a.toLowerCase().localeCompare(b.toLowerCase());
          return asc ? cmp : -cmp;
        });
        lines.splice(first, last - first + 1, ...slice);
        buf.text = lines.join('\n');
        break;
      }
      case 'reverseLines': {
        const hasRange = selectedLineIndexes.length > 1;
        const first = hasRange ? (selectedLineIndexes[0] ?? 0) : 0;
        const last = hasRange
          ? (selectedLineIndexes[selectedLineIndexes.length - 1] ?? lines.length - 1)
          : lines.length - 1;
        const slice = lines.slice(first, last + 1).reverse();
        lines.splice(first, last - first + 1, ...slice);
        buf.text = lines.join('\n');
        break;
      }
      case 'transposeLines': {
        const cur = Math.max(0, Math.min(primary.head.line - 1, lines.length - 1));
        if (lines.length >= 2) {
          const a = cur + 1 < lines.length ? cur : cur - 1;
          const b = a + 1;
          const tmp = lines[a] ?? '';
          lines[a] = lines[b] ?? '';
          lines[b] = tmp;
          buf.text = lines.join('\n');
        }
        break;
      }
      case 'indentLines': {
        const unit = buf.indentStyle.useTabs ? '\t' : ' '.repeat(Math.max(1, buf.indentStyle.size));
        const indented = new Set(selectedLineIndexes);
        for (const idx of selectedLineIndexes) {
          lines[idx] = unit + (lines[idx] ?? '');
        }
        buf.text = lines.join('\n');
        buf.carets = buf.carets.map((c) => ({
          anchor: indented.has(c.anchor.line - 1)
            ? { line: c.anchor.line, column: c.anchor.column + unit.length }
            : c.anchor,
          head: indented.has(c.head.line - 1)
            ? { line: c.head.line, column: c.head.column + unit.length }
            : c.head,
        }));
        break;
      }
      case 'unindentLines': {
        const tabWidth = Math.max(1, buf.indentStyle.size);
        const removedByLine = new Map<number, number>();
        for (const idx of selectedLineIndexes) {
          const line = lines[idx] ?? '';
          let remove = 0;
          if (line.startsWith('\t')) {
            remove = 1;
          } else {
            while (remove < tabWidth && line[remove] === ' ') {
              remove += 1;
            }
          }
          if (remove > 0) {
            lines[idx] = line.slice(remove);
            removedByLine.set(idx, remove);
          }
        }
        buf.text = lines.join('\n');
        buf.carets = buf.carets.map((c) => {
          const anchorDelta = removedByLine.get(c.anchor.line - 1) ?? 0;
          const headDelta = removedByLine.get(c.head.line - 1) ?? 0;
          return {
            anchor:
              anchorDelta > 0
                ? { line: c.anchor.line, column: Math.max(1, c.anchor.column - anchorDelta) }
                : c.anchor,
            head:
              headDelta > 0
                ? { line: c.head.line, column: Math.max(1, c.head.column - headDelta) }
                : c.head,
          };
        });
        break;
      }
      case 'convertIndentsToSpaces':
      case 'convertIndentsToTabs': {
        const toTabs = operation === 'convertIndentsToTabs';
        const tabWidth = Math.max(1, buf.indentStyle.size);
        for (let i = 0; i < lines.length; i += 1) {
          const line = lines[i] ?? '';
          const match = /^[\t ]+/.exec(line);
          if (!match) {
            continue;
          }
          const lead = match[0];
          let spaces = 0;
          for (const ch of lead) {
            spaces += ch === '\t' ? tabWidth : 1;
          }
          const nextLead = toTabs
            ? '\t'.repeat(Math.floor(spaces / tabWidth)) + ' '.repeat(spaces % tabWidth)
            : ' '.repeat(spaces);
          lines[i] = nextLead + line.slice(lead.length);
        }
        buf.indentStyle = { ...buf.indentStyle, useTabs: toTabs };
        buf.text = lines.join('\n');
        break;
      }
      case 'toggleLineComment': {
        const prefix =
          buf.language === 'sql'
            ? '--'
            : buf.language === 'yaml' ||
                buf.language === 'toml' ||
                buf.language === 'dockerfile' ||
                buf.language === 'plainText'
              ? '#'
              : '//';
        const allCommented = selectedLineIndexes.every((idx) => {
          const trimmed = (lines[idx] ?? '').trimStart();
          return !trimmed || trimmed.startsWith(prefix);
        });
        for (const idx of selectedLineIndexes) {
          const line = lines[idx] ?? '';
          const trimmed = line.trimStart();
          if (!trimmed) {
            continue;
          }
          const indent = line.slice(0, line.length - trimmed.length);
          if (allCommented) {
            const stripped = trimmed.startsWith(`${prefix} `)
              ? trimmed.slice(prefix.length + 1)
              : trimmed.startsWith(prefix)
                ? trimmed.slice(prefix.length)
                : trimmed;
            lines[idx] = indent + stripped;
          } else {
            lines[idx] = `${indent}${prefix} ${trimmed}`;
          }
        }
        buf.text = lines.join('\n');
        break;
      }
      case 'toggleBlockComment': {
        const [open, close] =
          buf.language === 'html' || buf.language === 'xml' || buf.language === 'markdown'
            ? ['<!--', '-->']
            : ['/*', '*/'];
        const [s, e] = orderedCaret(primary);
        const start = posToOffset(buf.text, s);
        const end = posToOffset(buf.text, e);
        if (start < end) {
          const selected = buf.text.slice(start, end);
          const trimmed = selected.trim();
          const replacement =
            trimmed.startsWith(open) && trimmed.endsWith(close)
              ? trimmed.slice(open.length, trimmed.length - close.length).trim()
              : `${open} ${selected} ${close}`;
          buf.text = buf.text.slice(0, start) + replacement + buf.text.slice(end);
        }
        break;
      }
      case 'moveLinesUp': {
        const first = selectedLineIndexes[0] ?? 0;
        const last = selectedLineIndexes[selectedLineIndexes.length - 1] ?? first;
        if (first > 0) {
          const above = lines[first - 1] ?? '';
          lines.splice(first - 1, 1);
          lines.splice(last, 0, above);
          buf.text = lines.join('\n');
          buf.carets = buf.carets.map((c) => ({
            anchor: { line: Math.max(1, c.anchor.line - 1), column: c.anchor.column },
            head: { line: Math.max(1, c.head.line - 1), column: c.head.column },
          }));
        }
        break;
      }
      case 'moveLinesDown': {
        const first = selectedLineIndexes[0] ?? 0;
        const last = selectedLineIndexes[selectedLineIndexes.length - 1] ?? first;
        if (last + 1 < lines.length) {
          const below = lines[last + 1] ?? '';
          lines.splice(last + 1, 1);
          lines.splice(first, 0, below);
          buf.text = lines.join('\n');
          buf.carets = buf.carets.map((c) => ({
            anchor: { line: Math.min(lines.length, c.anchor.line + 1), column: c.anchor.column },
            head: { line: Math.min(lines.length, c.head.line + 1), column: c.head.column },
          }));
        }
        break;
      }
      case 'copyLinesUp':
      case 'copyLinesDown': {
        const first = selectedLineIndexes[0] ?? 0;
        const last = selectedLineIndexes[selectedLineIndexes.length - 1] ?? first;
        const block = lines.slice(first, last + 1);
        const insertAt = operation === 'copyLinesUp' ? first : last + 1;
        lines.splice(insertAt, 0, ...block);
        buf.text = lines.join('\n');
        if (operation === 'copyLinesDown') {
          const delta = block.length;
          buf.carets = buf.carets.map((c) => ({
            anchor: { line: c.anchor.line + delta, column: c.anchor.column },
            head: { line: c.head.line + delta, column: c.head.column },
          }));
        }
        break;
      }
      case 'deleteLines': {
        for (let i = selectedLineIndexes.length - 1; i >= 0; i -= 1) {
          const idx = selectedLineIndexes[i];
          if (idx !== undefined && lines.length > 1) {
            lines.splice(idx, 1);
          } else if (idx !== undefined) {
            lines[0] = '';
          }
        }
        buf.text = lines.join('\n');
        const nextLine = Math.min(lines.length, Math.max(1, (selectedLineIndexes[0] ?? 0) + 1));
        buf.carets = [
          { anchor: { line: nextLine, column: 1 }, head: { line: nextLine, column: 1 } },
        ];
        break;
      }
      case 'insertLineBelow': {
        const lineIdx = Math.max(0, Math.min(primary.head.line - 1, lines.length - 1));
        const indent = /^[\t ]*/.exec(lines[lineIdx] ?? '')?.[0] ?? '';
        lines.splice(lineIdx + 1, 0, indent);
        buf.text = lines.join('\n');
        const pos = { line: lineIdx + 2, column: indent.length + 1 };
        buf.carets = [{ anchor: pos, head: pos }];
        break;
      }
      case 'insertLineAbove': {
        const lineIdx = Math.max(0, Math.min(primary.head.line - 1, lines.length - 1));
        const indent = /^[\t ]*/.exec(lines[lineIdx] ?? '')?.[0] ?? '';
        lines.splice(lineIdx, 0, indent);
        buf.text = lines.join('\n');
        const pos = { line: lineIdx + 1, column: indent.length + 1 };
        buf.carets = [{ anchor: pos, head: pos }];
        break;
      }
      case 'deleteWordLeft': {
        const offset = posToOffset(buf.text, primary.head);
        let start = offset;
        while (start > 0 && /\s/.test(buf.text[start - 1] ?? '')) start -= 1;
        while (start > 0 && /[A-Za-z0-9_$]/.test(buf.text[start - 1] ?? '')) start -= 1;
        if (start === offset && start > 0) start -= 1;
        buf.text = buf.text.slice(0, start) + buf.text.slice(offset);
        const pos = offsetToPos(buf.text, start);
        buf.carets = [{ anchor: pos, head: pos }];
        break;
      }
      case 'deleteWordRight': {
        const offset = posToOffset(buf.text, primary.head);
        let end = offset;
        while (end < buf.text.length && /\s/.test(buf.text[end] ?? '')) end += 1;
        while (end < buf.text.length && /[A-Za-z0-9_$]/.test(buf.text[end] ?? '')) end += 1;
        if (end === offset && end < buf.text.length) end += 1;
        buf.text = buf.text.slice(0, offset) + buf.text.slice(end);
        const pos = offsetToPos(buf.text, offset);
        buf.carets = [{ anchor: pos, head: pos }];
        break;
      }
      case 'trimTrailingWhitespace': {
        buf.text = lines.map((l) => l.replace(/[ \t]+$/g, '')).join('\n');
        break;
      }
      case 'removeDuplicateLines': {
        const seen = new Set<string>();
        const deduped = lines.filter((l) => {
          if (seen.has(l)) return false;
          seen.add(l);
          return true;
        });
        buf.text = deduped.join('\n');
        break;
      }
      case 'transformUpper':
      case 'transformLower':
      case 'transformTitle':
      case 'transformCamel':
      case 'transformPascal':
      case 'transformSnake':
      case 'transformKebab':
      case 'transformScreamingSnake': {
        const modeMap = {
          transformUpper: 'upper',
          transformLower: 'lower',
          transformTitle: 'title',
          transformCamel: 'camel',
          transformPascal: 'pascal',
          transformSnake: 'snake',
          transformKebab: 'kebab',
          transformScreamingSnake: 'screamingSnake',
        } as const;
        const mode = modeMap[operation];
        const ranges = buf.carets
          .map((c) => {
            const [s, e] = orderedCaret(c);
            return { start: posToOffset(buf.text, s), end: posToOffset(buf.text, e) };
          })
          .sort((a, b) => a.start - b.start);
        let nextText = buf.text;
        for (let i = ranges.length - 1; i >= 0; i -= 1) {
          const r = ranges[i];
          if (!r || r.start >= r.end) continue;
          const replaced = transformTextCase(nextText.slice(r.start, r.end), mode);
          nextText = nextText.slice(0, r.start) + replaced + nextText.slice(r.end);
        }
        buf.text = nextText;
        break;
      }
      case 'expandPostfix': {
        const lineIdx = Math.max(0, Math.min(primary.head.line - 1, lines.length - 1));
        const currentLine = lines[lineIdx] ?? '';
        const prefix = currentLine.slice(0, primary.head.column - 1);
        const expanded = expandPostfixClient(prefix, buf.language);
        if (expanded) {
          const rest = currentLine.slice(primary.head.column - 1);
          const before = currentLine.slice(0, expanded.replaceStartCol - 1);
          lines[lineIdx] = before + expanded.replacement + rest;
          buf.text = lines.join('\n');
          const endOffset =
            posToOffset(buf.text, { line: lineIdx + 1, column: expanded.replaceStartCol }) +
            expanded.replacement.length;
          const pos = offsetToPos(buf.text, endOffset);
          buf.carets = [{ anchor: pos, head: pos }];
        }
        break;
      }
    }

    return this.frameFromLastViewport(buf);
  }

  async search(bufferId: string, query: string, options: SearchOptions): Promise<SearchMatch[]> {
    const buf = this.requireBuffer(bufferId);
    if (!query) {
      return [];
    }
    let minOffset = 0;
    let maxOffset = buf.text.length;
    if (options.inSelection) {
      const primary = buf.carets[0];
      if (primary && comparePos(primary.anchor, primary.head) !== 0) {
        const [s, e] = orderedCaret(primary);
        minOffset = posToOffset(buf.text, s);
        maxOffset = posToOffset(buf.text, e);
      }
    }
    const regex = buildSearchRegex(query, options);
    const matches: SearchMatch[] = [];
    let m = regex.exec(buf.text);
    while (m) {
      if (m[0].length === 0) {
        regex.lastIndex += 1;
      } else {
        const startChar = m.index;
        const endChar = startChar + m[0].length;
        if (startChar >= minOffset && endChar <= maxOffset) {
          matches.push({
            startChar,
            endChar,
            start: offsetToPos(buf.text, startChar),
            end: offsetToPos(buf.text, endChar),
            matchedText: m[0],
          });
        }
      }
      m = regex.exec(buf.text);
    }
    return matches;
  }

  async replaceAll(
    bufferId: string,
    query: string,
    replacement: string,
    options: SearchOptions,
  ): Promise<{ replaced: number; frame: ViewportFrame }> {
    const buf = this.requireBuffer(bufferId);
    if (!query) {
      return { replaced: 0, frame: this.frameFromLastViewport(buf) };
    }
    const matches = await this.search(bufferId, query, options);
    if (matches.length === 0) {
      return { replaced: 0, frame: this.frameFromLastViewport(buf) };
    }
    this.pushSnapshot(buf);
    let nextText = buf.text;
    for (let i = matches.length - 1; i >= 0; i -= 1) {
      const m = matches[i];
      if (!m) continue;
      let rep = replacement;
      if (options.regex) {
        const singleRe = buildSearchRegex(query, options);
        rep = m.matchedText.replace(singleRe, replacement);
      }
      if (options.preserveCase) {
        rep = preserveReplacementCase(m.matchedText, rep);
      }
      nextText = nextText.slice(0, m.startChar) + rep + nextText.slice(m.endChar);
    }
    buf.text = nextText;
    return {
      replaced: matches.length,
      frame: this.frameFromLastViewport(buf),
    };
  }

  async setLineEnding(bufferId: string, lineEnding: LineEnding): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    buf.lineEnding = lineEnding;
    return this.frameFromLastViewport(buf);
  }

  async setIndentStyle(bufferId: string, indentStyle: IndentStyle): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    buf.indentStyle = {
      useTabs: indentStyle.useTabs,
      size: Math.max(1, Math.min(8, Math.round(indentStyle.size))),
    };
    return this.frameFromLastViewport(buf);
  }

  async setLanguage(bufferId: string, language: LanguageId): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    buf.language = language;
    return this.frameFromLastViewport(buf);
  }

  async setEncoding(
    bufferId: string,
    encoding: EncodingKind,
    _mode: 'reopen' | 'save' = 'save',
  ): Promise<ViewportFrame> {
    void _mode;
    const buf = this.requireBuffer(bufferId);
    buf.encoding = encoding;
    return this.frameFromLastViewport(buf);
  }

  async replaceAllText(bufferId: string, text: string): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    const normalized = normalizeNewlines(text);
    if (normalized === buf.text) {
      return this.frameFromLastViewport(buf);
    }
    this.pushSnapshot(buf);
    buf.text = normalized;
    buf.carets = buf.carets.map((c) => ({
      anchor: this.clampPosition(buf.text, c.anchor),
      head: this.clampPosition(buf.text, c.head),
      virtualCol: null,
    }));
    return this.frameFromLastViewport(buf);
  }

  async setDecorations(
    bufferId: string,
    owner: string,
    items: readonly DecorationItem[],
  ): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    buf.decorations = [
      ...buf.decorations.filter((item) => item.owner !== owner),
      ...items.map((item) => ({ ...item, owner })),
    ];
    return this.frameFromLastViewport(buf);
  }

  async completeWords(bufferId: string, prefix: string, limit = 12): Promise<string[]> {
    const buf = this.requireBuffer(bufferId);
    if (!prefix) {
      return [];
    }
    const lowerPrefix = prefix.toLowerCase();
    const counts = new Map<string, number>();
    const regex = /[a-zA-Z_$][a-zA-Z0-9_$]*/g;
    let match = regex.exec(buf.text);
    while (match) {
      const word = match[0];
      if (word.length > prefix.length && word.toLowerCase().startsWith(lowerPrefix)) {
        counts.set(word, (counts.get(word) ?? 0) + 1);
      }
      match = regex.exec(buf.text);
    }
    return Array.from(counts.entries())
      .sort((a, b) => {
        const exactDiff = Number(b[0].startsWith(prefix)) - Number(a[0].startsWith(prefix));
        if (exactDiff !== 0) {
          return exactDiff;
        }
        return b[1] !== a[1] ? b[1] - a[1] : a[0].localeCompare(b[0]);
      })
      .slice(0, limit)
      .map(([word]) => word);
  }

  private requireBuffer(bufferId: string): MemoryBuffer {
    const buf = this.buffers.get(bufferId);
    if (!buf) {
      throw new Error(`Editor buffer not found: ${bufferId}`);
    }
    return buf;
  }

  private pushSnapshot(buf: MemoryBuffer): void {
    buf.undoStack.push({ text: buf.text, carets: this.cloneCarets(buf.carets) });
    if (buf.undoStack.length > 256) {
      buf.undoStack.shift();
    }
    buf.redoStack = [];
  }

  private pushCursorHistory(buf: MemoryBuffer): void {
    buf.cursorHistory.push(this.cloneCarets(buf.carets));
    if (buf.cursorHistory.length > 64) {
      buf.cursorHistory.shift();
    }
  }

  private cloneCarets(carets: readonly Caret[]): Caret[] {
    return carets.map((c) => ({
      anchor: { ...c.anchor },
      head: { ...c.head },
      virtualCol: c.virtualCol ?? null,
    }));
  }

  private clampPosition(text: string, pos: EditorPosition): EditorPosition {
    const lines = splitLines(text);
    const line = Math.max(1, Math.min(pos.line, lines.length));
    const maxCol = (lines[line - 1]?.length ?? 0) + 1;
    const column = Math.max(1, Math.min(pos.column, maxCol));
    return { line, column };
  }

  private selectedLineIndices(buf: MemoryBuffer): number[] {
    const lines = splitLines(buf.text);
    const set = new Set<number>();
    for (const caret of buf.carets) {
      const [start, end] = orderedCaret(caret);
      const first = Math.max(0, Math.min(start.line - 1, lines.length - 1));
      let last = Math.max(0, Math.min(end.line - 1, lines.length - 1));
      if (comparePos(start, end) !== 0 && end.line > start.line && end.column === 1) {
        last = Math.max(first, last - 1);
      }
      for (let i = first; i <= last; i += 1) {
        set.add(i);
      }
    }
    return Array.from(set).sort((a, b) => a - b);
  }

  private toSummary(buf: MemoryBuffer): BufferSummary {
    return {
      id: buf.id,
      title: buf.title,
      path: buf.path,
      language: buf.language,
      dirty: buf.text !== buf.savedText,
      lineCount: splitLines(buf.text).length,
      lineEnding: buf.lineEnding,
      encoding: buf.encoding,
      indentStyle: { ...buf.indentStyle },
      readOnly: buf.readOnly,
      truncated: buf.truncated,
      largeFileWarning: buf.largeFileWarning,
    };
  }

  private frameFromLastViewport(buf: MemoryBuffer): ViewportFrame {
    const { firstLine, visibleRows, firstCol, visibleCols } = buf.lastViewport;
    return this.buildFrame(buf, firstLine, visibleRows, firstCol, visibleCols);
  }

  private buildFrame(
    buf: MemoryBuffer,
    firstLine: number,
    visibleRows: number,
    firstCol: number,
    visibleCols: number,
  ): ViewportFrame {
    const allLines = splitLines(buf.text);
    const totalLines = allLines.length;
    const startLine = Math.max(1, Math.min(firstLine, totalLines));
    const startIdx = startLine - 1;
    const endIdx = Math.min(totalLines, startIdx + Math.max(1, visibleRows));
    const isPackageJson = buf.title.toLowerCase() === 'package.json';
    let inScripts = false;
    if (isPackageJson) {
      for (let i = Math.max(0, startIdx - 64); i < startIdx; i += 1) {
        const trimmed = (allLines[i] ?? '').trim();
        if (trimmed.includes('"scripts"') && trimmed.includes('{')) {
          inScripts = true;
        } else if (inScripts && trimmed.startsWith('}')) {
          inScripts = false;
        }
      }
    }

    const lines: FrameLine[] = [];
    const spans: HighlightSpan[][] = [];
    const colors: FrameColorSwatch[] = [];

    let markupState: MarkupScanState = 'normal';
    const isMarkup = buf.language === 'html' || buf.language === 'xml';
    if (isMarkup) {
      const scanLimit = Math.min(startIdx, 2000);
      for (let idx = 0; idx < scanLimit; idx += 1) {
        markupState = advanceMarkupState(allLines[idx] ?? '', markupState);
      }
    }

    for (let idx = startIdx; idx < endIdx; idx += 1) {
      const fullLine = allLines[idx] ?? '';
      const lineNumber = idx + 1;
      const sliced = fullLine.slice(firstCol, firstCol + visibleCols);
      let runnableScript: string | null = null;
      if (isPackageJson) {
        const trimmed = fullLine.trim();
        if (trimmed.includes('"scripts"') && trimmed.includes('{')) {
          inScripts = true;
        } else if (inScripts) {
          if (trimmed.startsWith('}')) {
            inScripts = false;
          } else {
            const scriptMatch = /^"([^"]+)"\s*:\s*"/.exec(trimmed);
            if (scriptMatch?.[1]) {
              runnableScript = scriptMatch[1];
            }
          }
        }
      }

      lines.push({
        lineNumber,
        text: sliced,
        displayWidth: sliced.length,
        runnableScript,
      });
      spans.push(highlightLineInMemory(buf.language, fullLine, firstCol, visibleCols, markupState));
      if (isMarkup) {
        markupState = advanceMarkupState(fullLine, markupState);
      }
      colors.push(...extractLineColorsInMemory(lineNumber, fullLine, firstCol, visibleCols));
    }

    const decorations: FrameDecoration[] = [];
    for (const item of buf.decorations) {
      for (let lineNumber = item.startLine; lineNumber <= item.endLine; lineNumber += 1) {
        if (lineNumber < startLine || lineNumber > endIdx) {
          continue;
        }
        const fullLine = allLines[lineNumber - 1] ?? '';
        const rawStart = lineNumber === item.startLine ? Math.max(0, item.startCol - 1) : 0;
        const rawEnd =
          item.wholeLine || lineNumber < item.endLine
            ? fullLine.length
            : Math.min(fullLine.length, Math.max(rawStart, item.endCol - 1));
        const colEnd = firstCol + visibleCols;
        const s = Math.max(rawStart, firstCol) - firstCol;
        const e = Math.min(rawEnd, colEnd) - firstCol;
        if (!item.wholeLine && e <= s) {
          continue;
        }
        decorations.push({
          lineNumber,
          startCol: s,
          endCol: Math.max(s, e),
          kind: item.kind,
          owner: item.owner,
          message: item.message ?? null,
          gutter: lineNumber === item.startLine ? (item.gutter ?? null) : null,
          wholeLine: Boolean(item.wholeLine),
        });
      }
    }

    const primary = buf.carets[0] ?? {
      anchor: { line: 1, column: 1 },
      head: { line: 1, column: 1 },
    };

    return {
      totalLines,
      firstLine: startLine,
      firstCol,
      lineEnding: buf.lineEnding,
      encoding: buf.encoding,
      dirty: buf.text !== buf.savedText,
      language: buf.language,
      indentStyle: { ...buf.indentStyle },
      caret: { ...primary.head },
      carets: this.cloneCarets(buf.carets),
      lines,
      spans,
      decorations,
      colors,
    };
  }
}

export const EDITOR_BACKEND_API = new InjectionToken<EditorBackendApi>('DC_EDITOR_BACKEND_API', {
  providedIn: 'root',
  factory: () => new InMemoryEditorBackend(),
});
