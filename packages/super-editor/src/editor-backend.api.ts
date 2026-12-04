import { InjectionToken } from '@angular/core';

export type LineEnding = 'lf' | 'crlf' | 'cr';

export type EncodingKind = 'utf8' | 'utf8Bom' | 'utf16Le' | 'utf16Be' | 'windows1252' | 'latin1';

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
  | 'yaml';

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
  | 'expandWordSelection';

export interface EditorBackendApi {
  listBuffers(): Promise<BufferSummary[]>;
  createBuffer(options: CreateBufferOptions): Promise<BufferSummary>;
  openBuffer(path: string, initialText?: string): Promise<BufferSummary>;
  closeBuffer(bufferId: string): Promise<void>;
  saveBuffer(bufferId: string, targetPath?: string): Promise<BufferSummary>;
  getBufferText(bufferId: string): Promise<string>;
  getViewportFrame(
    bufferId: string,
    firstLine: number,
    visibleRows: number,
    firstCol?: number,
    visibleCols?: number,
  ): Promise<ViewportFrame>;
  insertText(bufferId: string, text: string): Promise<ViewportFrame>;
  insertNewline(bufferId: string): Promise<ViewportFrame>;
  deleteBackward(bufferId: string): Promise<ViewportFrame>;
  deleteForward(bufferId: string): Promise<ViewportFrame>;
  setCaret(bufferId: string, position: EditorPosition): Promise<ViewportFrame>;
  addCaret(bufferId: string, position: EditorPosition): Promise<ViewportFrame>;
  setSelection(
    bufferId: string,
    anchor: EditorPosition,
    head: EditorPosition,
  ): Promise<ViewportFrame>;
  clearSecondaryCarets(bufferId: string): Promise<ViewportFrame>;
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
  undoStack: BufferSnapshot[];
  redoStack: BufferSnapshot[];
  decorations: DecorationItem[];
  lastViewport: { firstLine: number; visibleRows: number; firstCol: number; visibleCols: number };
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

function highlightLineInMemory(
  language: LanguageId,
  line: string,
  firstCol: number,
  visibleCols: number,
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

  if (language === 'markdown') {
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
      if (ch === '#' && (language === 'yaml' || language === 'toml' || language === 'dockerfile')) {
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
      undoStack: [],
      redoStack: [],
      decorations: [],
      lastViewport: { firstLine: 1, visibleRows: 40, firstCol: 0, visibleCols: 160 },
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
    if (targetPath) {
      buf.path = targetPath;
      const normalized = targetPath.replace(/\\/g, '/');
      buf.title = normalized.slice(normalized.lastIndexOf('/') + 1) || targetPath;
      buf.language = detectLanguageFromPath(targetPath);
    }
    buf.savedText = buf.text;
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
    const clamped = this.clampPosition(buf.text, position);
    buf.carets = [{ anchor: clamped, head: clamped }];
    return this.frameFromLastViewport(buf);
  }

  async addCaret(bufferId: string, position: EditorPosition): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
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

  async setSelection(
    bufferId: string,
    anchor: EditorPosition,
    head: EditorPosition,
  ): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    buf.carets = [
      {
        anchor: this.clampPosition(buf.text, anchor),
        head: this.clampPosition(buf.text, head),
      },
    ];
    return this.frameFromLastViewport(buf);
  }

  async clearSecondaryCarets(bufferId: string): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    const primary = buf.carets[0] ?? {
      anchor: { line: 1, column: 1 },
      head: { line: 1, column: 1 },
    };
    buf.carets = [primary];
    return this.frameFromLastViewport(buf);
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
        for (const idx of selectedLineIndexes) {
          lines[idx] = unit + (lines[idx] ?? '');
        }
        buf.text = lines.join('\n');
        break;
      }
      case 'unindentLines': {
        const tabWidth = Math.max(1, buf.indentStyle.size);
        for (const idx of selectedLineIndexes) {
          const line = lines[idx] ?? '';
          if (line.startsWith('\t')) {
            lines[idx] = line.slice(1);
          } else {
            let remove = 0;
            while (remove < tabWidth && line[remove] === ' ') {
              remove += 1;
            }
            lines[idx] = line.slice(remove);
          }
        }
        buf.text = lines.join('\n');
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
    }

    return this.frameFromLastViewport(buf);
  }

  async search(bufferId: string, query: string, options: SearchOptions): Promise<SearchMatch[]> {
    const buf = this.requireBuffer(bufferId);
    if (!query) {
      return [];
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
        matches.push({
          startChar,
          endChar,
          start: offsetToPos(buf.text, startChar),
          end: offsetToPos(buf.text, endChar),
          matchedText: m[0],
        });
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
    const regex = buildSearchRegex(query, options);
    buf.text = options.regex
      ? buf.text.replace(regex, replacement)
      : buf.text.replace(regex, () => replacement);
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
      spans.push(highlightLineInMemory(buf.language, fullLine, firstCol, visibleCols));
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
