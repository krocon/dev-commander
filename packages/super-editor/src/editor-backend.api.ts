import { InjectionToken } from '@angular/core';
import {
  autoClosePartnerFor,
  codePointLength,
  codePointToUtf16Index,
  computeBracketColorMap,
  expandPostfixClient,
  sliceCodePoints,
  toCodePoints,
  transformTextCase,
} from './editor-hit-test';
import { computeFoldRangesClient, FoldRange, StickyLine, StructureSymbol } from './ide-features';
import {
  ImageAssetData,
  binaryFileCategoryLabel,
  isRasterImagePath,
  isUnsupportedBinaryPath,
} from './preview-images';

export type EditorViewId = 'primary' | 'secondary';

export type MoveDirection =
  'left' | 'right' | 'up' | 'down' | 'lineStart' | 'lineEnd' | 'docStart' | 'docEnd';

export type MoveGranularity = 'char' | 'word' | 'subword' | 'line' | 'document';

export interface BracketColorSpan {
  readonly lineNumber: number;
  readonly col: number;
  readonly ch: string;
  readonly depth: number;
  readonly unmatched: boolean;
}

export interface MatchingBracketPair {
  readonly open: EditorPosition;
  readonly close: EditorPosition;
}

export type LargeFileTier = 'standard' | 'elevated' | 'large' | 'extreme';

export interface LargeFileProfile {
  readonly tier: LargeFileTier;
  readonly active: boolean;
  readonly byteLen: number;
  readonly lineCount: number;
  readonly maxLineChars: number;
  readonly asyncTreesitter: boolean;
  readonly disableTreesitter: boolean;
  readonly disableFullTextSync: boolean;
  readonly disableLspSync: boolean;
  readonly disableSemanticTokens: boolean;
  readonly disableFolding: boolean;
  readonly disableBrackets: boolean;
  readonly disableMinimap: boolean;
  readonly disableWordWrap: boolean;
  readonly disableLiveLinting: boolean;
  readonly viewportFoldsOnly: boolean;
  readonly bannerMessage?: string | null;
}

export type EditorDerivedEvent =
  | {
      readonly kind: 'foldsUpdated';
      readonly bufferId: string;
      readonly documentRevision: number;
      readonly folds: readonly FoldRange[];
    }
  | {
      readonly kind: 'minimapUpdated';
      readonly bufferId: string;
      readonly documentRevision: number;
      readonly lines: readonly string[];
    }
  | {
      readonly kind: 'highlightsRefreshed';
      readonly bufferId: string;
      readonly documentRevision: number;
      readonly firstLine: number;
      readonly spans: readonly (readonly HighlightSpan[])[];
    };

export const ELEVATED_FILE_MAX_BYTES = 1024 * 1024;
export const ELEVATED_FILE_MAX_LINES = 50_000;
export const LARGE_FILE_MAX_BYTES = 20 * 1024 * 1024;
export const LARGE_FILE_MAX_LINES = 500_000;
export const EXTREME_FILE_MAX_BYTES = 100 * 1024 * 1024;
export const EXTREME_FILE_MAX_LINES = 2_000_000;
export const LONG_LINE_WRAP_THRESHOLD = 20_000;
export const LONG_LINE_FEATURE_THRESHOLD = 100_000;
export const SYNC_TREESITTER_MAX_BYTES = 256 * 1024;
export const ASYNC_TREESITTER_MAX_BYTES = 4 * 1024 * 1024;

/** Client-side mirror of Rust `dc_editor_core::evaluate_large_file_profile` (verified by conformance suite). */
export function evaluateLargeFileProfileClient(
  byteLen: number,
  lineCount: number,
  maxLineChars: number,
): LargeFileProfile {
  const ultraLongLine = maxLineChars > LONG_LINE_FEATURE_THRESHOLD;
  const longLine = maxLineChars > LONG_LINE_WRAP_THRESHOLD;

  let tier: LargeFileTier = 'standard';
  if (byteLen >= EXTREME_FILE_MAX_BYTES || lineCount >= EXTREME_FILE_MAX_LINES) {
    tier = 'extreme';
  } else if (
    byteLen >= LARGE_FILE_MAX_BYTES ||
    lineCount >= LARGE_FILE_MAX_LINES ||
    ultraLongLine
  ) {
    tier = 'large';
  } else if (
    byteLen >= ELEVATED_FILE_MAX_BYTES ||
    lineCount >= ELEVATED_FILE_MAX_LINES ||
    longLine
  ) {
    tier = 'elevated';
  }

  const active = tier !== 'standard';
  const disableTreesitter =
    tier === 'large' || tier === 'extreme' || byteLen > ASYNC_TREESITTER_MAX_BYTES || ultraLongLine;
  const asyncTreesitter = !disableTreesitter && byteLen > SYNC_TREESITTER_MAX_BYTES;
  const disableFullTextSync = active;
  const disableLspSync = tier === 'large' || tier === 'extreme';
  const disableSemanticTokens = tier === 'large' || tier === 'extreme';
  const disableFolding = tier === 'extreme' || ultraLongLine;
  const disableBrackets = tier === 'extreme' || ultraLongLine;
  const disableMinimap = tier === 'extreme' || ultraLongLine;
  const disableWordWrap = tier === 'large' || tier === 'extreme' || longLine;
  const disableLiveLinting = tier === 'large' || tier === 'extreme';
  const viewportFoldsOnly = (tier === 'elevated' || tier === 'large') && !disableFolding;

  const sizeMb = (byteLen / (1024 * 1024)).toFixed(1);
  let bannerMessage: string | null = null;
  if (tier === 'elevated') {
    bannerMessage = `Elevated performance mode (${sizeMb} MB, ${lineCount} lines): folding, brackets, and sampled minimap stay active; Tree-sitter runs asynchronously.`;
  } else if (tier === 'large' && ultraLongLine) {
    bannerMessage = `Long-line virtualization active (${sizeMb} MB, max line ${maxLineChars} chars): horizontal viewport slicing enabled; word wrap, LSP sync, and minimap paused.`;
  } else if (tier === 'large') {
    bannerMessage = `Large file mode active (${sizeMb} MB, ${lineCount} lines): viewport highlighting, folding, and brackets active; LSP sync, word wrap, and Tree-sitter paused.`;
  } else if (tier === 'extreme') {
    bannerMessage = `Extreme file mode active (${sizeMb} MB, ${lineCount} lines): O(viewport) streaming lexer active; folding, brackets, minimap, word wrap, and LSP sync paused.`;
  }

  return {
    tier,
    active,
    byteLen,
    lineCount,
    maxLineChars,
    asyncTreesitter,
    disableTreesitter,
    disableFullTextSync,
    disableLspSync,
    disableSemanticTokens,
    disableFolding,
    disableBrackets,
    disableMinimap,
    disableWordWrap,
    disableLiveLinting,
    viewportFoldsOnly,
    bannerMessage,
  };
}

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
  | 'java'
  | 'rust'
  | 'python'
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
  | 'svelte'
  | 'go'
  | 'c'
  | 'cpp'
  | 'cSharp'
  | 'php'
  | 'ruby'
  | 'kotlin'
  | 'swift'
  | 'bash'
  | 'vue'
  | 'graphQl'
  | 'lua'
  | 'zig'
  | 'hcl'
  | 'protobuf';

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

export interface BatchTextEdit {
  readonly start: EditorPosition;
  readonly end: EditorPosition;
  readonly newText: string;
  /** When true, columns are 1-based UTF-16 code units (LSP coordinates). */
  readonly utf16Columns?: boolean;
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
  semanticType?: string | null;
  semanticModifiers?: readonly string[];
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

export type TextSafetyIssueKind = 'bidiControl' | 'invisibleChar' | 'confusableHomoglyph';

export interface TextSafetyFinding {
  readonly lineNumber: number;
  readonly startCol: number;
  readonly endCol: number;
  readonly codePoint: string;
  readonly label: string;
  readonly kind: TextSafetyIssueKind;
  readonly message: string;
}

export interface SpellIssue {
  readonly lineNumber: number;
  readonly startCol: number;
  readonly endCol: number;
  readonly word: string;
  readonly suggestions: readonly string[];
}

export type VimMode =
  'normal' | 'insert' | 'visual' | 'visualLine' | 'visualBlock' | 'commandLine' | 'replace';

export interface VimKeyInput {
  readonly key: string;
  readonly ctrl?: boolean;
  readonly alt?: boolean;
  readonly shift?: boolean;
  readonly meta?: boolean;
  readonly clipboardText?: string | null;
}

export type VimHostAction =
  | { readonly kind: 'save' }
  | { readonly kind: 'close' }
  | { readonly kind: 'saveAndClose' }
  | { readonly kind: 'forceClose' }
  | { readonly kind: 'setLineNumbers'; readonly enabled: boolean; readonly relative: boolean }
  | { readonly kind: 'setWordWrap'; readonly enabled: boolean }
  | { readonly kind: 'setTabSize'; readonly tabSize: number };

export interface VimStatusDto {
  readonly enabled: boolean;
  readonly mode: VimMode;
  readonly pendingKeys: string;
  readonly commandPrefix: string;
  readonly commandLine: string;
  readonly recordingRegister?: string | null;
  readonly activeRegister?: string | null;
  readonly searchPattern?: string | null;
  readonly statusMessage?: string | null;
}

export interface VimKeyResponse {
  readonly frame: ViewportFrame;
  readonly handled: boolean;
  readonly status: VimStatusDto;
  readonly hostAction?: VimHostAction | null;
  readonly clipboardWrite?: string | null;
  readonly statusMessage?: string | null;
}

export interface FrameLine {
  lineNumber: number;
  text: string;
  displayWidth: number;
  rawLength?: number;
  hasRtl?: boolean;
  runnableScript?: string | null;
}

export interface ViewportFrame {
  totalLines: number;
  totalBytes?: number;
  totalVisibleLines?: number;
  firstLine: number;
  firstCol: number;
  maxLineCols?: number;
  lineEnding: LineEnding;
  encoding: EncodingKind;
  dirty: boolean;
  documentRevision?: number;
  readOnly?: boolean;
  language: LanguageId;
  languagePackId?: string | null;
  indentStyle: IndentStyle;
  tabSize?: number;
  caret: EditorPosition;
  carets: Caret[];
  lines: FrameLine[];
  spans: HighlightSpan[][];
  decorations: FrameDecoration[];
  colors: FrameColorSwatch[];
  foldedLineStarts?: readonly number[];
  matchingBracket?: MatchingBracketPair | null;
  viewportBrackets?: readonly BracketColorSpan[];
  largeFileProfile?: LargeFileProfile;
  textSafetyFindings?: readonly TextSafetyFinding[];
  vimState?: VimStatusDto | null;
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
  totalBytes?: number;
  lineEnding: LineEnding;
  encoding: EncodingKind;
  indentStyle: IndentStyle;
  readOnly?: boolean;
  truncated?: boolean;
  largeFileWarning?: string | null;
  largeFileProfile?: LargeFileProfile;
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

export interface EnclosingBlockRange {
  readonly nodeKind: string;
  readonly startLine: number;
  readonly startColumn: number;
  readonly endLine: number;
  readonly endColumn: number;
  readonly startByte: number;
  readonly endByte: number;
  readonly text: string;
  readonly bufferVersion: number;
}

export interface RecentEditEntry {
  readonly version: number;
  readonly startLine: number;
  readonly endLine: number;
  readonly oldText: string;
  readonly newText: string;
  readonly timestampMs: number;
}

export interface EditorBackendApi {
  listBuffers(): Promise<BufferSummary[]>;
  createBuffer(options: CreateBufferOptions): Promise<BufferSummary>;
  openBuffer(
    path: string,
    initialText?: string,
    detectEditorConfig?: boolean,
  ): Promise<BufferSummary>;
  closeBuffer(bufferId: string): Promise<void>;
  saveBuffer(bufferId: string, targetPath?: string): Promise<BufferSummary>;
  reloadBuffer?(bufferId: string, diskText: string): Promise<BufferSummary>;
  getBufferText(bufferId: string): Promise<string>;
  /**
   * Loads a local image as a `data:` URL for inline previews (Markdown READMEs). Resolves to
   * `null` when the file is missing, too large, or not an image. Optional: backends without
   * file access (browser fallback) simply omit it.
   */
  readPreviewImage?(path: string): Promise<string | null>;
  /**
   * Loads a local image file with MIME & byte-size metadata for the dedicated editor image
   * viewer. Rejects with a descriptive error when the file cannot be loaded or is not a valid
   * image.
   */
  readImageAsset?(path: string): Promise<ImageAssetData>;
  getViewportFrame(
    bufferId: string,
    firstLine: number,
    visibleRows: number,
    firstCol?: number,
    visibleCols?: number,
    viewId?: EditorViewId,
  ): Promise<ViewportFrame>;
  insertText(bufferId: string, text: string, viewId?: EditorViewId): Promise<ViewportFrame>;
  insertWithAutoClose(bufferId: string, ch: string, viewId?: EditorViewId): Promise<ViewportFrame>;
  insertNewline(bufferId: string, viewId?: EditorViewId): Promise<ViewportFrame>;
  deleteBackward(bufferId: string, viewId?: EditorViewId): Promise<ViewportFrame>;
  deleteForward(bufferId: string, viewId?: EditorViewId): Promise<ViewportFrame>;
  setCaret(
    bufferId: string,
    position: EditorPosition,
    viewId?: EditorViewId,
  ): Promise<ViewportFrame>;
  addCaret(
    bufferId: string,
    position: EditorPosition,
    viewId?: EditorViewId,
  ): Promise<ViewportFrame>;
  toggleCaret(
    bufferId: string,
    position: EditorPosition,
    viewId?: EditorViewId,
  ): Promise<ViewportFrame>;
  setSelection(
    bufferId: string,
    anchor: EditorPosition,
    head: EditorPosition,
    viewId?: EditorViewId,
  ): Promise<ViewportFrame>;
  setBlockSelection(
    bufferId: string,
    anchor: EditorPosition,
    head: EditorPosition,
    viewId?: EditorViewId,
  ): Promise<ViewportFrame>;
  clearSecondaryCarets(bufferId: string, viewId?: EditorViewId): Promise<ViewportFrame>;
  undoCursor(bufferId: string, viewId?: EditorViewId): Promise<ViewportFrame>;
  moveCarets?(
    bufferId: string,
    direction: MoveDirection,
    granularity: MoveGranularity,
    extend?: boolean,
    viewId?: EditorViewId,
  ): Promise<ViewportFrame>;
  getSelectedText(bufferId: string, viewId?: EditorViewId): Promise<SelectionCopyPayload>;
  cutSelection(
    bufferId: string,
    viewId?: EditorViewId,
  ): Promise<SelectionCopyPayload & { readonly frame: ViewportFrame }>;
  pasteText(
    bufferId: string,
    text: string,
    wholeLine?: boolean,
    viewId?: EditorViewId,
  ): Promise<ViewportFrame>;
  moveSelectedText(
    bufferId: string,
    targetPos: EditorPosition,
    copyOnly?: boolean,
    viewId?: EditorViewId,
  ): Promise<ViewportFrame>;
  replaceRange(
    bufferId: string,
    start: EditorPosition,
    end: EditorPosition,
    text: string,
    viewId?: EditorViewId,
  ): Promise<ViewportFrame>;
  applyBatchEdits?(
    bufferId: string,
    edits: readonly BatchTextEdit[],
    primaryIndex?: number,
    viewId?: EditorViewId,
  ): Promise<ViewportFrame>;
  replaceSingleMatch(
    bufferId: string,
    match: SearchMatch,
    replacement: string,
    options: SearchOptions,
  ): Promise<ViewportFrame>;
  undo(bufferId: string, viewId?: EditorViewId): Promise<ViewportFrame>;
  redo(bufferId: string, viewId?: EditorViewId): Promise<ViewportFrame>;
  runOperation(
    bufferId: string,
    operation: EditOperation,
    viewId?: EditorViewId,
  ): Promise<ViewportFrame>;
  search(bufferId: string, query: string, options: SearchOptions): Promise<SearchMatch[]>;
  replaceAll(
    bufferId: string,
    query: string,
    replacement: string,
    options: SearchOptions,
  ): Promise<{ replaced: number; frame: ViewportFrame }>;
  setLineEnding(bufferId: string, lineEnding: LineEnding): Promise<ViewportFrame>;
  setIndentStyle(
    bufferId: string,
    indentStyle: IndentStyle,
    tabSize?: number,
  ): Promise<ViewportFrame>;
  setVimEnabled?(bufferId: string, enabled: boolean): Promise<ViewportFrame>;
  handleVimKey?(
    bufferId: string,
    input: VimKeyInput,
    viewId?: EditorViewId,
  ): Promise<VimKeyResponse>;
  checkSpelling?(bufferId: string, firstLine: number, lastLine: number): Promise<SpellIssue[]>;
  addSpellWord?(word: string): Promise<string[]>;
  ignoreSpellWord?(bufferId: string, word: string): Promise<boolean>;
  setLanguage?(bufferId: string, language: LanguageId): Promise<ViewportFrame>;
  setEncoding?(
    bufferId: string,
    encoding: EncodingKind,
    mode?: 'reopen' | 'save',
  ): Promise<ViewportFrame>;
  setReadOnly?(bufferId: string, readOnly: boolean): Promise<ViewportFrame>;
  toggleFold?(
    bufferId: string,
    startLine: number,
    collapsedStarts?: readonly number[],
  ): Promise<ViewportFrame>;
  getMinimapSlice?(bufferId: string, maxSamples?: number): Promise<string[]>;
  getBracketColors?(
    bufferId: string,
    firstLine: number,
    visibleRows: number,
  ): Promise<BracketColorSpan[]>;
  getBufferOutline?(bufferId: string): Promise<StructureSymbol[]>;
  getBufferFolds?(bufferId: string): Promise<FoldRange[]>;
  /**
   * Subscribes to incremental derived viewport events (folds, sampled minimap, async Tree-sitter
   * highlight refreshes) pushed by Rust over `tauri::ipc::Channel` (Prompt 021).
   */
  subscribeDerivedEvents?(
    bufferId: string,
    onEvent: (event: EditorDerivedEvent) => void,
    window?: {
      readonly firstLine: number;
      readonly visibleRows: number;
      readonly firstCol: number;
      readonly visibleCols: number;
    },
  ): Promise<() => void>;
  getBufferStickyLines?(
    bufferId: string,
    topLine: number,
    maxSticky?: number,
  ): Promise<StickyLine[]>;
  replaceAllText?(bufferId: string, text: string): Promise<ViewportFrame>;
  setDecorations(
    bufferId: string,
    owner: string,
    items: readonly DecorationItem[],
  ): Promise<ViewportFrame>;
  completeWords(bufferId: string, prefix: string, limit?: number): Promise<string[]>;
  getEnclosingBlock?(
    bufferId: string,
    position: EditorPosition,
  ): Promise<EnclosingBlockRange | null>;
  getRecentEdits?(bufferId: string, limit?: number): Promise<readonly RecentEditEntry[]>;
}

interface BufferSnapshot {
  text: string;
  carets: Caret[];
}

type UndoCoalesceKind = 'insert' | 'deleteBackward' | 'deleteForward' | 'none';
type UndoCharClass = 'word' | 'space' | 'punct' | 'newline';

interface UndoCoalesceState {
  kind: UndoCoalesceKind;
  charClass: UndoCharClass;
  timestampMs: number;
}

interface ViewportWindow {
  firstLine: number;
  visibleRows: number;
  firstCol: number;
  visibleCols: number;
}

interface MemoryBuffer {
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

const UNDO_COALESCE_WINDOW_MS = 750;

function classifyUndoChar(text: string): UndoCharClass {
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

function encodingToWebLabel(encoding: EncodingKind): string {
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

export function detectLanguageFromShebang(firstLine: string | null | undefined): LanguageId | null {
  if (!firstLine) {
    return null;
  }
  const trimmed = firstLine.replace(/^\uFEFF/, '').trim();
  if (!trimmed.startsWith('#!')) {
    return null;
  }
  const tokens = trimmed.slice(2).trim().split(/\s+/).filter(Boolean);
  if (tokens.length === 0) {
    return null;
  }
  const firstBin = (tokens[0] ?? '').split(/[/\\]/).pop() ?? '';
  let effective = firstBin;
  if (firstBin === 'env') {
    const arg = tokens.slice(1).find((t) => !t.startsWith('-'));
    effective = (arg ?? '').split(/[/\\]/).pop() ?? '';
  }
  const lower = effective.toLowerCase();
  if (
    lower === 'python' ||
    lower === 'python3' ||
    lower === 'python2' ||
    lower.startsWith('python3.') ||
    lower === 'pypy' ||
    lower === 'pypy3'
  ) {
    return 'python';
  }
  if (lower === 'node' || lower === 'nodejs' || lower === 'deno' || lower === 'bun') {
    return 'javaScript';
  }
  return null;
}

export function detectLanguageFromPath(
  path: string | null | undefined,
  firstLine?: string | null,
): LanguageId {
  if (path) {
    const normalized = path.replace(/\\/g, '/');
    const fileName = normalized.slice(normalized.lastIndexOf('/') + 1).toLowerCase();
    if (fileName === 'dockerfile' || fileName.startsWith('dockerfile.')) {
      return 'dockerfile';
    }
    const dotIdx = fileName.lastIndexOf('.');
    if (dotIdx >= 0) {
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
        case 'py':
        case 'pyi':
        case 'pyw':
          return 'python';
        case 'java':
          return 'java';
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
          break;
      }
    }
  }
  return detectLanguageFromShebang(firstLine) ?? 'plainText';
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
  const lineText = lines[lineIdx] ?? '';
  const colUtf16 = codePointToUtf16Index(lineText, Math.max(0, pos.column - 1));
  return offset + colUtf16;
}

function offsetToPos(text: string, offset: number): EditorPosition {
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

const PYTHON_KEYWORDS = new Set([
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

const CODE_KEYWORDS = new Set([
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

const UTF8_ENCODER = typeof TextEncoder !== 'undefined' ? new TextEncoder() : null;

function utf8ByteLength(text: string): number {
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

function matchingOpenForClose(ch: string): string | null {
  if (ch === ')') return '(';
  if (ch === ']') return '[';
  if (ch === '}') return '{';
  return null;
}

function findMatchingBracketInMemory(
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
export class InMemoryEditorBackend implements EditorBackendApi {
  private readonly buffers = new Map<string, MemoryBuffer>();
  private readonly imageAssets = new Map<string, ImageAssetData>();
  private readonly derivedSubscribers = new Map<string, Set<(event: EditorDerivedEvent) => void>>();
  private nextId = 1;

  /** Registers an in-memory image asset for browser dev mode and deterministic unit tests. */
  registerImageAsset(path: string, asset: ImageAssetData): void {
    this.imageAssets.set(path.replace(/\\/g, '/'), asset);
  }

  async readImageAsset(path: string): Promise<ImageAssetData> {
    const normalized = path.replace(/\\/g, '/');
    const registered = this.imageAssets.get(normalized);
    if (registered) {
      return registered;
    }
    for (const buf of this.buffers.values()) {
      if ((buf.path ?? '').replace(/\\/g, '/') === normalized && /^data:image\//i.test(buf.text)) {
        const mimeMatch = /^data:(image\/[a-z0-9.+-]+);/i.exec(buf.text);
        return {
          dataUrl: buf.text,
          mime: mimeMatch?.[1] ?? 'image/png',
          byteLen: buf.text.length,
        };
      }
    }
    throw new Error(
      'Image preview is unavailable in browser-only mode without a registered asset.',
    );
  }

  async listBuffers(): Promise<BufferSummary[]> {
    return Array.from(this.buffers.values()).map((buf) => this.toSummary(buf));
  }

  async createBuffer(options: CreateBufferOptions): Promise<BufferSummary> {
    const id = options.id ?? `buf-${this.nextId++}`;
    const rawText = options.text ?? '';
    const lineEnding = detectLineEndingFromText(rawText);
    const normalized = normalizeNewlines(rawText);
    const firstLine = normalized.split('\n', 1)[0] ?? '';
    const language =
      options.language ?? detectLanguageFromPath(options.path ?? options.title, firstLine);

    const rawBytes = typeof TextEncoder !== 'undefined' ? new TextEncoder().encode(rawText) : null;
    const buf: MemoryBuffer = {
      id,
      title: options.title,
      path: options.path ?? null,
      text: normalized,
      savedText: normalized,
      revision: 0,
      lastRevisionText: normalized,
      rawBytes,
      lineEnding,
      encoding: 'utf8',
      language,
      indentStyle: { useTabs: false, size: language === 'python' || language === 'java' ? 4 : 2 },
      carets: [{ anchor: { line: 1, column: 1 }, head: { line: 1, column: 1 } }],
      secondaryCarets: [{ anchor: { line: 1, column: 1 }, head: { line: 1, column: 1 } }],
      cursorHistory: [],
      undoStack: [],
      redoStack: [],
      lastCoalesce: null,
      decorations: [],
      collapsedFolds: new Set<number>(),
      lastViewport: { firstLine: 1, visibleRows: 40, firstCol: 0, visibleCols: 240 },
      secondaryViewport: { firstLine: 1, visibleRows: 40, firstCol: 0, visibleCols: 240 },
      readOnly: Boolean(options.readOnly || options.truncated),
      truncated: Boolean(options.truncated),
      largeFileWarning: options.largeFileWarning ?? null,
      tabSize: language === 'python' || language === 'java' ? 4 : 2,
      vimEnabled: false,
      vimMode: 'normal',
      vimPendingKeys: '',
      vimActiveRegister: null,
      vimCommandPrefix: '',
      vimCommandLine: '',
      ignoredSpellWords: new Set<string>(),
    };
    this.buffers.set(id, buf);
    return this.toSummary(buf);
  }

  async openBuffer(
    path: string,
    initialText = '',
    _detectEditorConfig = true,
  ): Promise<BufferSummary> {
    const normalized = path.replace(/\\/g, '/');
    const title = normalized.slice(normalized.lastIndexOf('/') + 1) || path;
    if (isUnsupportedBinaryPath(path)) {
      throw new Error(
        `Binary file '${title}' (${binaryFileCategoryLabel(path)}) cannot be displayed in the editor`,
      );
    }
    for (const existing of this.buffers.values()) {
      if (existing.path === path) {
        return this.toSummary(existing);
      }
    }
    const isImage = isRasterImagePath(path);
    return this.createBuffer({
      title,
      path,
      text: isImage && !/^data:image\//i.test(initialText) ? '' : initialText,
      readOnly: isImage,
    });
  }

  async closeBuffer(bufferId: string): Promise<void> {
    this.buffers.delete(bufferId);
    this.derivedSubscribers.delete(bufferId);
  }

  async subscribeDerivedEvents(
    bufferId: string,
    onEvent: (event: EditorDerivedEvent) => void,
  ): Promise<() => void> {
    let set = this.derivedSubscribers.get(bufferId);
    if (!set) {
      set = new Set();
      this.derivedSubscribers.set(bufferId, set);
    }
    set.add(onEvent);
    const buf = this.buffers.get(bufferId);
    if (buf) {
      queueMicrotask(() => {
        if (!this.derivedSubscribers.get(bufferId)?.has(onEvent)) {
          return;
        }
        this.emitDerivedToListener(buf, onEvent);
      });
    }
    return () => {
      const current = this.derivedSubscribers.get(bufferId);
      current?.delete(onEvent);
      if (current && current.size === 0) {
        this.derivedSubscribers.delete(bufferId);
      }
    };
  }

  private emitDerivedToListener(
    buf: MemoryBuffer,
    listener: (event: EditorDerivedEvent) => void,
  ): void {
    const allLines = splitLines(buf.text);
    const totalLines = Math.max(1, allLines.length);
    let maxLineCols = 0;
    const sampleCap = Math.min(totalLines, 2000);
    for (let i = 0; i < sampleCap; i += 1) {
      const len = codePointLength(allLines[i] ?? '');
      if (len > maxLineCols) maxLineCols = len;
    }
    const profile = evaluateLargeFileProfileClient(
      utf8ByteLength(buf.text),
      totalLines,
      maxLineCols,
    );
    if (!profile.disableFolding) {
      const folds = computeFoldRangesClient(buf.text, buf.language);
      listener({
        kind: 'foldsUpdated',
        bufferId: buf.id,
        documentRevision: buf.revision,
        folds,
      });
    }
    if (!profile.disableMinimap) {
      const maxSamples = 240;
      const minimapLines: string[] = [];
      if (allLines.length <= maxSamples) {
        for (const line of allLines) {
          minimapLines.push(line.slice(0, 120));
        }
      } else {
        const step = allLines.length / maxSamples;
        for (let i = 0; i < maxSamples; i += 1) {
          const idx = Math.min(allLines.length - 1, Math.floor(i * step));
          minimapLines.push((allLines[idx] ?? '').slice(0, 120));
        }
      }
      listener({
        kind: 'minimapUpdated',
        bufferId: buf.id,
        documentRevision: buf.revision,
        lines: minimapLines,
      });
    }
  }

  private scheduleDerivedPush(buf: MemoryBuffer): void {
    const subs = this.derivedSubscribers.get(buf.id);
    if (!subs || subs.size === 0) {
      return;
    }
    const rev = buf.revision;
    queueMicrotask(() => {
      if (buf.revision !== rev) {
        return;
      }
      const activeSubs = this.derivedSubscribers.get(buf.id);
      if (!activeSubs) return;
      for (const listener of activeSubs) {
        this.emitDerivedToListener(buf, listener);
      }
    });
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
    visibleCols = 240,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    return this.withView(buf, viewId, () => {
      buf.lastViewport = { firstLine, visibleRows, firstCol, visibleCols };
      return this.buildFrame(buf, firstLine, visibleRows, firstCol, visibleCols);
    });
  }

  async insertText(
    bufferId: string,
    text: string,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    if (buf.readOnly) {
      return this.withView(buf, viewId, () => this.frameFromLastViewport(buf));
    }
    return this.withView(buf, viewId, () => {
      const normalizedInsert = normalizeNewlines(text);
      const isPlainSingleTyping =
        buf.carets.length === 1 &&
        buf.carets[0] !== undefined &&
        comparePos(buf.carets[0].anchor, buf.carets[0].head) === 0 &&
        codePointLength(normalizedInsert) === 1 &&
        normalizedInsert !== '\n';
      if (isPlainSingleTyping) {
        this.pushSnapshotCoalesced(buf, 'insert', classifyUndoChar(normalizedInsert));
      } else {
        this.pushSnapshot(buf);
      }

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

      this.clampOtherViewCarets(buf);
      return this.frameFromLastViewport(buf);
    });
  }

  async insertNewline(bufferId: string, viewId: EditorViewId = 'primary'): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    if (buf.readOnly) {
      return this.withView(buf, viewId, () => this.frameFromLastViewport(buf));
    }
    const primary = viewId === 'secondary' ? buf.secondaryCarets[0] : buf.carets[0];
    const lines = splitLines(buf.text);
    const lineIdx = Math.max(0, (primary?.head.line ?? 1) - 1);
    const currentLine = lines[lineIdx] ?? '';
    const col0 = Math.max(0, (primary?.head.column ?? 1) - 1);
    const indentMatch = /^[\t ]*/.exec(currentLine);
    let indent = indentMatch ? indentMatch[0].slice(0, col0) : '';
    if (buf.language === 'python') {
      const beforeCaret = currentLine.slice(0, col0).replace(/#.*$/, '').trimEnd();
      if (beforeCaret.endsWith(':')) {
        const unit = buf.indentStyle.useTabs ? '\t' : ' '.repeat(Math.max(1, buf.indentStyle.size));
        indent += unit;
      }
    }
    return this.insertText(bufferId, `\n${indent}`, viewId);
  }

  async deleteBackward(bufferId: string, viewId: EditorViewId = 'primary'): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    if (buf.readOnly) {
      return this.withView(buf, viewId, () => this.frameFromLastViewport(buf));
    }
    return this.withView(buf, viewId, () => {
      const singleCollapsed =
        buf.carets.length === 1 &&
        buf.carets[0] !== undefined &&
        comparePos(buf.carets[0].anchor, buf.carets[0].head) === 0;
      if (singleCollapsed && buf.carets[0]) {
        const off = posToOffset(buf.text, buf.carets[0].head);
        const prevCh = off > 0 ? buf.text.slice(Math.max(0, off - 2), off) : '';
        this.pushSnapshotCoalesced(buf, 'deleteBackward', classifyUndoChar(prevCh.slice(-1)));
      } else {
        this.pushSnapshot(buf);
      }

      const ranges = buf.carets
        .map((c) => {
          const [s, e] = orderedCaret(c);
          const start = posToOffset(buf.text, s);
          const end = posToOffset(buf.text, e);
          if (start < end) {
            return { start, end };
          }
          if (start > 0) {
            const step =
              start >= 2 &&
              buf.text.charCodeAt(start - 1) >= 0xdc00 &&
              buf.text.charCodeAt(start - 1) <= 0xdfff &&
              buf.text.charCodeAt(start - 2) >= 0xd800 &&
              buf.text.charCodeAt(start - 2) <= 0xdbff
                ? 2
                : 1;
            return { start: start - step, end: start };
          }
          return { start, end };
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

      this.clampOtherViewCarets(buf);
      return this.frameFromLastViewport(buf);
    });
  }

  async deleteForward(bufferId: string, viewId: EditorViewId = 'primary'): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    if (buf.readOnly) {
      return this.withView(buf, viewId, () => this.frameFromLastViewport(buf));
    }
    return this.withView(buf, viewId, () => {
      this.pushSnapshot(buf);

      const ranges = buf.carets
        .map((c) => {
          const [s, e] = orderedCaret(c);
          const start = posToOffset(buf.text, s);
          const end = posToOffset(buf.text, e);
          if (start < end) {
            return { start, end };
          }
          if (start < buf.text.length) {
            const step =
              start + 1 < buf.text.length &&
              buf.text.charCodeAt(start) >= 0xd800 &&
              buf.text.charCodeAt(start) <= 0xdbff &&
              buf.text.charCodeAt(start + 1) >= 0xdc00 &&
              buf.text.charCodeAt(start + 1) <= 0xdfff
                ? 2
                : 1;
            return { start, end: start + step };
          }
          return { start, end };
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

      this.clampOtherViewCarets(buf);
      return this.frameFromLastViewport(buf);
    });
  }

  async setCaret(
    bufferId: string,
    position: EditorPosition,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    return this.withView(buf, viewId, () => {
      buf.lastCoalesce = null;
      this.pushCursorHistory(buf);
      const clamped = this.clampPosition(buf.text, position);
      buf.carets = [{ anchor: clamped, head: clamped }];
      return this.frameFromLastViewport(buf);
    });
  }

  async addCaret(
    bufferId: string,
    position: EditorPosition,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    return this.withView(buf, viewId, () => {
      buf.lastCoalesce = null;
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
    });
  }

  async toggleCaret(
    bufferId: string,
    position: EditorPosition,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    return this.withView(buf, viewId, () => {
      buf.lastCoalesce = null;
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
    });
  }

  async setSelection(
    bufferId: string,
    anchor: EditorPosition,
    head: EditorPosition,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    return this.withView(buf, viewId, () => {
      buf.lastCoalesce = null;
      this.pushCursorHistory(buf);
      buf.carets = [
        {
          anchor: this.clampPosition(buf.text, anchor),
          head: this.clampPosition(buf.text, head),
        },
      ];
      return this.frameFromLastViewport(buf);
    });
  }

  async setBlockSelection(
    bufferId: string,
    anchor: EditorPosition,
    head: EditorPosition,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    return this.withView(buf, viewId, () => {
      buf.lastCoalesce = null;
      this.pushCursorHistory(buf);
      const lines = splitLines(buf.text);
      const minLine = Math.max(1, Math.min(anchor.line, head.line));
      const maxLine = Math.min(lines.length, Math.max(anchor.line, head.line));
      const minCol = Math.max(1, Math.min(anchor.column, head.column));
      const maxCol = Math.max(1, Math.max(anchor.column, head.column));
      const nextCarets: Caret[] = [];
      for (let line = minLine; line <= maxLine; line += 1) {
        const maxAllowed = codePointLength(lines[line - 1] ?? '') + 1;
        nextCarets.push({
          anchor: { line, column: Math.min(minCol, maxAllowed) },
          head: { line, column: Math.min(maxCol, maxAllowed) },
        });
      }
      if (nextCarets.length > 0) {
        buf.carets = nextCarets;
      }
      return this.frameFromLastViewport(buf);
    });
  }

  async clearSecondaryCarets(
    bufferId: string,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    return this.withView(buf, viewId, () => {
      buf.lastCoalesce = null;
      this.pushCursorHistory(buf);
      const primary = buf.carets[0] ?? {
        anchor: { line: 1, column: 1 },
        head: { line: 1, column: 1 },
      };
      buf.carets = [primary];
      return this.frameFromLastViewport(buf);
    });
  }

  async undoCursor(bufferId: string, viewId: EditorViewId = 'primary'): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    return this.withView(buf, viewId, () => {
      const prev = buf.cursorHistory.pop();
      if (prev && prev.length > 0) {
        buf.carets = prev;
      }
      return this.frameFromLastViewport(buf);
    });
  }

  async moveCarets(
    bufferId: string,
    direction: MoveDirection,
    granularity: MoveGranularity,
    extend = false,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    return this.withView(buf, viewId, () => {
      buf.lastCoalesce = null;
      const lines = splitLines(buf.text);
      const totalLines = Math.max(1, lines.length);
      const hidden = this.computeHiddenLineSet(buf);
      const lineLen = (line1: number): number => codePointLength(lines[line1 - 1] ?? '');

      const nextVisibleLine = (fromLine: number, delta: -1 | 1): number => {
        let candidate = fromLine + delta;
        while (candidate >= 1 && candidate <= totalLines && hidden.has(candidate)) {
          candidate += delta;
        }
        if (candidate < 1 || candidate > totalLines) {
          return fromLine;
        }
        return candidate;
      };

      const stepWordLeft = (pos: EditorPosition, subword: boolean): EditorPosition => {
        const chars = toCodePoints(lines[pos.line - 1] ?? '');
        let col0 = Math.max(0, Math.min(pos.column - 1, chars.length));
        if (col0 === 0) {
          if (pos.line > 1) {
            const prevLine = nextVisibleLine(pos.line, -1);
            return { line: prevLine, column: lineLen(prevLine) + 1 };
          }
          return pos;
        }
        const isWord = (c: string): boolean => /[A-Za-z0-9_$]/.test(c);
        const isSpace = (c: string): boolean => /\s/.test(c);
        while (col0 > 0 && isSpace(chars[col0 - 1] ?? '')) {
          col0 -= 1;
        }
        if (col0 === 0) {
          return { line: pos.line, column: 1 };
        }
        if (subword && isWord(chars[col0 - 1] ?? '')) {
          col0 -= 1;
          while (col0 > 0 && isWord(chars[col0 - 1] ?? '')) {
            const cur = chars[col0] ?? '';
            const prev = chars[col0 - 1] ?? '';
            if (cur === '_' || (/[A-Z]/.test(cur) && /[a-z0-9]/.test(prev))) {
              break;
            }
            col0 -= 1;
          }
          return { line: pos.line, column: col0 + 1 };
        }
        const wordTarget = isWord(chars[col0 - 1] ?? '');
        while (
          col0 > 0 &&
          !isSpace(chars[col0 - 1] ?? '') &&
          isWord(chars[col0 - 1] ?? '') === wordTarget
        ) {
          col0 -= 1;
        }
        return { line: pos.line, column: col0 + 1 };
      };

      const stepWordRight = (pos: EditorPosition, subword: boolean): EditorPosition => {
        const chars = toCodePoints(lines[pos.line - 1] ?? '');
        let col0 = Math.max(0, Math.min(pos.column - 1, chars.length));
        if (col0 >= chars.length) {
          if (pos.line < totalLines) {
            const nextLine = nextVisibleLine(pos.line, 1);
            return { line: nextLine, column: 1 };
          }
          return pos;
        }
        const isWord = (c: string): boolean => /[A-Za-z0-9_$]/.test(c);
        const isSpace = (c: string): boolean => /\s/.test(c);
        if (subword && isWord(chars[col0] ?? '')) {
          col0 += 1;
          while (col0 < chars.length && isWord(chars[col0] ?? '')) {
            const cur = chars[col0] ?? '';
            const prev = chars[col0 - 1] ?? '';
            if (cur === '_' || (/[A-Z]/.test(cur) && /[a-z0-9]/.test(prev))) {
              break;
            }
            col0 += 1;
          }
          return { line: pos.line, column: col0 + 1 };
        }
        while (col0 < chars.length && isSpace(chars[col0] ?? '')) {
          col0 += 1;
        }
        if (col0 >= chars.length) {
          return { line: pos.line, column: col0 + 1 };
        }
        const wordTarget = isWord(chars[col0] ?? '');
        while (
          col0 < chars.length &&
          !isSpace(chars[col0] ?? '') &&
          isWord(chars[col0] ?? '') === wordTarget
        ) {
          col0 += 1;
        }
        return { line: pos.line, column: col0 + 1 };
      };

      const moved: Caret[] = buf.carets.map((caret) => {
        const hasSelection = comparePos(caret.anchor, caret.head) !== 0;
        const [selStart, selEnd] = orderedCaret(caret);
        let newHead: EditorPosition = { ...caret.head };
        let virtualCol: number | null = null;

        if (!extend && hasSelection && granularity === 'char') {
          if (direction === 'left') {
            return { anchor: selStart, head: selStart, virtualCol: null };
          }
          if (direction === 'right') {
            return { anchor: selEnd, head: selEnd, virtualCol: null };
          }
        }

        switch (direction) {
          case 'left': {
            if (granularity === 'word' || granularity === 'subword') {
              newHead = stepWordLeft(caret.head, granularity === 'subword');
            } else if (caret.head.column > 1) {
              newHead = { line: caret.head.line, column: caret.head.column - 1 };
            } else if (caret.head.line > 1) {
              const prevLine = nextVisibleLine(caret.head.line, -1);
              newHead = { line: prevLine, column: lineLen(prevLine) + 1 };
            }
            break;
          }
          case 'right': {
            const maxCol = lineLen(caret.head.line) + 1;
            if (granularity === 'word' || granularity === 'subword') {
              newHead = stepWordRight(caret.head, granularity === 'subword');
            } else if (caret.head.column < maxCol) {
              newHead = { line: caret.head.line, column: caret.head.column + 1 };
            } else if (caret.head.line < totalLines) {
              const nextLine = nextVisibleLine(caret.head.line, 1);
              newHead = { line: nextLine, column: 1 };
            }
            break;
          }
          case 'up': {
            const desiredCol = caret.virtualCol ?? caret.head.column;
            const targetLine = nextVisibleLine(caret.head.line, -1);
            if (targetLine === caret.head.line) {
              newHead = { line: 1, column: 1 };
            } else {
              newHead = {
                line: targetLine,
                column: Math.min(desiredCol, lineLen(targetLine) + 1),
              };
              virtualCol = desiredCol;
            }
            break;
          }
          case 'down': {
            const desiredCol = caret.virtualCol ?? caret.head.column;
            const targetLine = nextVisibleLine(caret.head.line, 1);
            if (targetLine === caret.head.line) {
              newHead = { line: totalLines, column: lineLen(totalLines) + 1 };
            } else {
              newHead = {
                line: targetLine,
                column: Math.min(desiredCol, lineLen(targetLine) + 1),
              };
              virtualCol = desiredCol;
            }
            break;
          }
          case 'lineStart': {
            const lineText = lines[caret.head.line - 1] ?? '';
            const firstNonWs = lineText.search(/\S/);
            const smartCol = firstNonWs >= 0 ? firstNonWs + 1 : 1;
            const targetCol = caret.head.column === smartCol ? 1 : smartCol;
            newHead = { line: caret.head.line, column: targetCol };
            break;
          }
          case 'lineEnd': {
            newHead = { line: caret.head.line, column: lineLen(caret.head.line) + 1 };
            break;
          }
          case 'docStart': {
            newHead = { line: 1, column: 1 };
            break;
          }
          case 'docEnd': {
            newHead = { line: totalLines, column: lineLen(totalLines) + 1 };
            break;
          }
        }

        return {
          anchor: extend ? caret.anchor : newHead,
          head: newHead,
          virtualCol,
        };
      });

      // Sort and merge overlapping carets while preserving distinct multi-cursors
      moved.sort((a, b) => comparePos(orderedCaret(a)[0], orderedCaret(b)[0]));
      const merged: Caret[] = [];
      for (const c of moved) {
        const prev = merged[merged.length - 1];
        if (prev) {
          const [ps, pe] = orderedCaret(prev);
          const [cs, ce] = orderedCaret(c);
          if (comparePos(cs, pe) < 0 || (comparePos(ps, cs) === 0 && comparePos(pe, ce) === 0)) {
            const end = comparePos(pe, ce) >= 0 ? pe : ce;
            merged[merged.length - 1] = { anchor: ps, head: end, virtualCol: c.virtualCol };
            continue;
          }
        }
        merged.push(c);
      }
      buf.carets = merged;
      return this.frameFromLastViewport(buf);
    });
  }

  async insertWithAutoClose(
    bufferId: string,
    ch: string,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    if (buf.readOnly) {
      return this.withView(buf, viewId, () => this.frameFromLastViewport(buf));
    }
    return this.withView(buf, viewId, () => {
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
        this.clampOtherViewCarets(buf);
        return this.frameFromLastViewport(buf);
      }

      if (!hasSelection && buf.carets.length === 1) {
        const primary = buf.carets[0];
        if (primary) {
          const offset = posToOffset(buf.text, primary.head);
          const nextChar = buf.text[offset] ?? '';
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
            this.clampOtherViewCarets(buf);
            return this.frameFromLastViewport(buf);
          }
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
            const voids = new Set([
              'br',
              'hr',
              'img',
              'input',
              'meta',
              'link',
              'area',
              'col',
              'wbr',
            ]);
            if (tagName && !before.endsWith('/') && !voids.has(tagName.toLowerCase())) {
              this.pushSnapshot(buf);
              const insertion = `></${tagName}>`;
              buf.text = buf.text.slice(0, offset) + insertion + buf.text.slice(offset);
              const insidePos = offsetToPos(buf.text, offset + 1);
              buf.carets = [{ anchor: insidePos, head: insidePos }];
              this.clampOtherViewCarets(buf);
              return this.frameFromLastViewport(buf);
            }
          }
        }
      }

      return this.insertTextSync(buf, ch);
    });
  }

  async getSelectedText(
    bufferId: string,
    viewId: EditorViewId = 'primary',
  ): Promise<SelectionCopyPayload> {
    const buf = this.requireBuffer(bufferId);
    return this.withView(buf, viewId, () => {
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
    });
  }

  async cutSelection(
    bufferId: string,
    viewId: EditorViewId = 'primary',
  ): Promise<SelectionCopyPayload & { readonly frame: ViewportFrame }> {
    const payload = await this.getSelectedText(bufferId, viewId);
    const buf = this.requireBuffer(bufferId);
    if (buf.readOnly) {
      return {
        ...payload,
        frame: this.withView(buf, viewId, () => this.frameFromLastViewport(buf)),
      };
    }
    if (payload.wholeLine) {
      const frame = await this.runOperation(bufferId, 'deleteLines', viewId);
      return { ...payload, frame };
    }
    const frame = await this.deleteBackward(bufferId, viewId);
    return { ...payload, frame };
  }

  async pasteText(
    bufferId: string,
    text: string,
    wholeLine = false,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    if (buf.readOnly) {
      return this.withView(buf, viewId, () => this.frameFromLastViewport(buf));
    }
    return this.withView(buf, viewId, () => {
      const normalized = normalizeNewlines(text);
      if (!normalized) {
        return this.frameFromLastViewport(buf);
      }
      const pasteLines = normalized.split('\n');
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
        this.clampOtherViewCarets(buf);
        return this.frameFromLastViewport(buf);
      }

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
        buf.text =
          buf.text.slice(0, lineStartOffset) + withNewline + buf.text.slice(lineStartOffset);
        const nextPos = { line: primary.head.line + 1, column: primary.head.column };
        const clamped = this.clampPosition(buf.text, nextPos);
        buf.carets = [{ anchor: clamped, head: clamped }];
        this.clampOtherViewCarets(buf);
        return this.frameFromLastViewport(buf);
      }

      return this.insertTextSync(buf, normalized, false);
    });
  }

  async moveSelectedText(
    bufferId: string,
    targetPos: EditorPosition,
    copyOnly = false,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    if (buf.readOnly) {
      return this.withView(buf, viewId, () => this.frameFromLastViewport(buf));
    }
    return this.withView(buf, viewId, () => {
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
      this.clampOtherViewCarets(buf);
      return this.frameFromLastViewport(buf);
    });
  }

  async replaceRange(
    bufferId: string,
    start: EditorPosition,
    end: EditorPosition,
    text: string,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    if (buf.readOnly) {
      return this.withView(buf, viewId, () => this.frameFromLastViewport(buf));
    }
    return this.withView(buf, viewId, () => {
      const s = posToOffset(buf.text, this.clampPosition(buf.text, start));
      const e = posToOffset(buf.text, this.clampPosition(buf.text, end));
      const lo = Math.min(s, e);
      const hi = Math.max(s, e);
      const normalized = normalizeNewlines(text);
      this.pushSnapshot(buf);
      buf.text = buf.text.slice(0, lo) + normalized + buf.text.slice(hi);
      const endPos = offsetToPos(buf.text, lo + normalized.length);
      buf.carets = [{ anchor: endPos, head: endPos }];
      this.clampOtherViewCarets(buf);
      return this.frameFromLastViewport(buf);
    });
  }

  async applyBatchEdits(
    bufferId: string,
    edits: readonly BatchTextEdit[],
    primaryIndex?: number,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    if (buf.readOnly || edits.length === 0) {
      return this.withView(buf, viewId, () => this.frameFromLastViewport(buf));
    }
    return this.withView(buf, viewId, () => {
      const lines = buf.text.split('\n');
      const toScalarPos = (pos: EditorPosition, utf16: boolean): EditorPosition => {
        if (!utf16) {
          return this.clampPosition(buf.text, pos);
        }
        const lineIdx = Math.max(0, Math.min(lines.length - 1, pos.line - 1));
        const lineText = lines[lineIdx] ?? '';
        const target = Math.max(0, pos.column - 1);
        let utf16Seen = 0;
        let scalarCol = 0;
        for (const ch of lineText) {
          if (utf16Seen >= target) break;
          utf16Seen += ch.length;
          scalarCol += 1;
        }
        return this.clampPosition(buf.text, { line: lineIdx + 1, column: scalarCol + 1 });
      };

      const resolved = edits.map((edit, idx) => {
        const sPos = toScalarPos(edit.start, Boolean(edit.utf16Columns));
        const ePos = toScalarPos(edit.end, Boolean(edit.utf16Columns));
        const sOff = posToOffset(buf.text, sPos);
        const eOff = posToOffset(buf.text, ePos);
        return {
          idx,
          lo: Math.min(sOff, eOff),
          hi: Math.max(sOff, eOff),
          text: normalizeNewlines(edit.newText),
        };
      });

      this.pushSnapshot(buf);

      // Sort reverse by offset to apply cleanly without shifting earlier indices
      const desc = [...resolved].sort((a, b) => b.lo - a.lo || b.hi - a.hi);
      let nextText = buf.text;
      for (const item of desc) {
        nextText = nextText.slice(0, item.lo) + item.text + nextText.slice(item.hi);
      }
      buf.text = nextText;

      if (primaryIndex !== undefined) {
        const primary = resolved.find((r) => r.idx === primaryIndex);
        if (primary) {
          let shift = 0;
          for (const item of resolved) {
            if (item.idx === primaryIndex) continue;
            if (item.hi <= primary.lo) {
              shift += item.text.length - (item.hi - item.lo);
            }
          }
          const caretOffset = Math.max(
            0,
            Math.min(buf.text.length, primary.lo + shift + primary.text.length),
          );
          const endPos = offsetToPos(buf.text, caretOffset);
          buf.carets = [{ anchor: endPos, head: endPos }];
        }
      }

      this.clampOtherViewCarets(buf);
      return this.frameFromLastViewport(buf);
    });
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

  async undo(bufferId: string, viewId: EditorViewId = 'primary'): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    if (buf.readOnly) {
      return this.withView(buf, viewId, () => this.frameFromLastViewport(buf));
    }
    return this.withView(buf, viewId, () => {
      buf.lastCoalesce = null;
      const prev = buf.undoStack.pop();
      if (prev) {
        buf.redoStack.push({ text: buf.text, carets: this.cloneCarets(buf.carets) });
        buf.text = prev.text;
        buf.carets = prev.carets;
        this.clampOtherViewCarets(buf);
      }
      return this.frameFromLastViewport(buf);
    });
  }

  async redo(bufferId: string, viewId: EditorViewId = 'primary'): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    if (buf.readOnly) {
      return this.withView(buf, viewId, () => this.frameFromLastViewport(buf));
    }
    return this.withView(buf, viewId, () => {
      buf.lastCoalesce = null;
      const next = buf.redoStack.pop();
      if (next) {
        buf.undoStack.push({ text: buf.text, carets: this.cloneCarets(buf.carets) });
        buf.text = next.text;
        buf.carets = next.carets;
        this.clampOtherViewCarets(buf);
      }
      return this.frameFromLastViewport(buf);
    });
  }

  async runOperation(
    bufferId: string,
    operation: EditOperation,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    return this.withView(buf, viewId, () => this.runOperationSync(buf, operation));
  }

  private runOperationSync(buf: MemoryBuffer, operation: EditOperation): ViewportFrame {
    const selectionOnlyOps = new Set<EditOperation>([
      'selectAll',
      'addCursorAbove',
      'addCursorBelow',
      'addCursorsToLineEnds',
      'addNextOccurrence',
      'skipNextOccurrence',
      'selectAllOccurrences',
      'expandWordSelection',
    ]);
    if (buf.readOnly && !selectionOnlyOps.has(operation)) {
      return this.frameFromLastViewport(buf);
    }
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
        const frame = this.runOperationSync(buf, 'expandWordSelection');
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

  async setIndentStyle(
    bufferId: string,
    indentStyle: IndentStyle,
    tabSize?: number,
  ): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    const clampedSize = Math.max(1, Math.min(16, Math.round(indentStyle.size)));
    buf.indentStyle = {
      useTabs: indentStyle.useTabs,
      size: clampedSize,
    };
    buf.tabSize =
      tabSize !== undefined ? Math.max(1, Math.min(16, Math.round(tabSize))) : clampedSize;
    return this.frameFromLastViewport(buf);
  }

  async setVimEnabled(bufferId: string, enabled: boolean): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    buf.vimEnabled = enabled;
    buf.vimMode = 'normal';
    buf.vimPendingKeys = '';
    buf.vimActiveRegister = null;
    buf.vimCommandPrefix = '';
    buf.vimCommandLine = '';
    return this.frameFromLastViewport(buf);
  }

  async handleVimKey(
    bufferId: string,
    input: VimKeyInput,
    viewId: EditorViewId = 'primary',
  ): Promise<VimKeyResponse> {
    const buf = this.requireBuffer(bufferId);
    let hostAction: VimHostAction | null = null;
    if (!buf.vimEnabled) {
      return {
        frame: this.withView(buf, viewId, () => this.frameFromLastViewport(buf)),
        handled: false,
        status: this.vimStatusFor(buf),
      };
    }
    if (buf.vimMode === 'insert') {
      if (input.key === 'Escape') {
        buf.vimMode = 'normal';
      } else if (input.key === 'Backspace') {
        await this.deleteBackward(bufferId, viewId);
      } else if (input.key === 'Enter') {
        await this.insertNewline(bufferId, viewId);
      } else if (input.key.length === 1 && !input.ctrl && !input.alt && !input.meta) {
        await this.insertText(bufferId, input.key, viewId);
      }
    } else if (buf.vimMode === 'commandLine') {
      if (input.key === 'Escape') {
        buf.vimMode = 'normal';
        buf.vimCommandPrefix = '';
        buf.vimCommandLine = '';
      } else if (input.key === 'Backspace') {
        buf.vimCommandLine = buf.vimCommandLine.slice(0, -1);
      } else if (input.key === 'Enter') {
        const cmd = buf.vimCommandLine.trim();
        buf.vimMode = 'normal';
        buf.vimCommandPrefix = '';
        buf.vimCommandLine = '';
        if (cmd === 'w') hostAction = { kind: 'save' };
        else if (cmd === 'q') hostAction = { kind: 'close' };
        else if (cmd === 'wq') hostAction = { kind: 'saveAndClose' };
        else if (cmd === 'q!') hostAction = { kind: 'forceClose' };
        else if (cmd === 'set nonu' || cmd === 'set nonumber') {
          hostAction = { kind: 'setLineNumbers', enabled: false, relative: false };
        } else if (cmd === 'set nu' || cmd === 'set number') {
          hostAction = { kind: 'setLineNumbers', enabled: true, relative: false };
        } else if (cmd === 'set rnu' || cmd === 'set relativenumber') {
          hostAction = { kind: 'setLineNumbers', enabled: true, relative: true };
        }
      } else if (input.key.length === 1) {
        buf.vimCommandLine += input.key;
      }
    } else {
      if (buf.vimPendingKeys === '"' && input.key.length === 1 && !input.ctrl && !input.alt) {
        buf.vimActiveRegister = input.key;
        buf.vimPendingKeys = `"${input.key}`;
      } else if (input.key === '"' && !input.ctrl && !input.alt && !input.meta) {
        buf.vimPendingKeys = '"';
      } else if (input.key === 'p' || input.key === 'P') {
        const reg = buf.vimActiveRegister;
        if ((reg === '+' || reg === '*') && input.clipboardText) {
          await this.insertText(bufferId, input.clipboardText, viewId);
        }
        buf.vimPendingKeys = '';
        buf.vimActiveRegister = null;
      } else if (input.key === 'i') {
        buf.vimMode = 'insert';
        buf.vimPendingKeys = '';
        buf.vimActiveRegister = null;
      } else if (input.key === ':') {
        buf.vimMode = 'commandLine';
        buf.vimCommandPrefix = ':';
        buf.vimCommandLine = '';
        buf.vimPendingKeys = '';
        buf.vimActiveRegister = null;
      } else if (input.key === 'v') {
        buf.vimMode = buf.vimMode === 'visual' ? 'normal' : 'visual';
      } else if (input.key === 'V') {
        buf.vimMode = buf.vimMode === 'visualLine' ? 'normal' : 'visualLine';
      } else if (input.key === 'h') {
        await this.moveCarets(bufferId, 'left', 'char', buf.vimMode !== 'normal', viewId);
      } else if (input.key === 'l') {
        await this.moveCarets(bufferId, 'right', 'char', buf.vimMode !== 'normal', viewId);
      } else if (input.key === 'j') {
        await this.moveCarets(bufferId, 'down', 'char', buf.vimMode !== 'normal', viewId);
      } else if (input.key === 'k') {
        await this.moveCarets(bufferId, 'up', 'char', buf.vimMode !== 'normal', viewId);
      } else if (input.key === 'x') {
        await this.deleteForward(bufferId, viewId);
      } else if (input.key === 'u') {
        await this.undo(bufferId, viewId);
      } else if (input.key === 'Escape') {
        buf.vimMode = 'normal';
        buf.vimPendingKeys = '';
        buf.vimActiveRegister = null;
      }
    }
    return {
      frame: this.withView(buf, viewId, () => this.frameFromLastViewport(buf)),
      handled: true,
      status: this.vimStatusFor(buf),
      hostAction,
    };
  }

  private readonly userSpellDict = new Set<string>();

  async checkSpelling(
    bufferId: string,
    firstLine: number,
    lastLine: number,
  ): Promise<SpellIssue[]> {
    const buf = this.requireBuffer(bufferId);
    const lines = splitLines(buf.text);
    const issues: SpellIssue[] = [];
    const start = Math.max(1, firstLine);
    const end = Math.min(lines.length, lastLine);
    const knownTypos: Record<string, string[]> = {
      funtion: ['function'],
      mesage: ['message'],
      overveiw: ['overview'],
      paragraf: ['paragraph'],
      teh: ['the'],
      recieve: ['receive'],
    };
    for (let ln = start; ln <= end; ln += 1) {
      const text = lines[ln - 1] ?? '';
      const isProse =
        buf.language === 'markdown' ||
        buf.language === 'plainText' ||
        text.includes('//') ||
        text.includes('"') ||
        text.includes("'");
      if (!isProse) continue;
      for (const m of text.matchAll(/\b[A-Za-z]{3,}\b/g)) {
        const word = m[0];
        const lower = word.toLowerCase();
        if (this.userSpellDict.has(lower) || buf.ignoredSpellWords.has(lower)) continue;
        const suggestions = knownTypos[lower];
        if (suggestions && m.index !== undefined) {
          issues.push({
            lineNumber: ln,
            startCol: m.index + 1,
            endCol: m.index + 1 + word.length,
            word,
            suggestions,
          });
        }
      }
    }
    return issues;
  }

  async addSpellWord(word: string): Promise<string[]> {
    const clean = word.trim().toLowerCase();
    if (clean) this.userSpellDict.add(clean);
    return Array.from(this.userSpellDict).sort();
  }

  async ignoreSpellWord(bufferId: string, word: string): Promise<boolean> {
    const buf = this.requireBuffer(bufferId);
    const clean = word.trim().toLowerCase();
    if (clean) buf.ignoredSpellWords.add(clean);
    return true;
  }

  private vimStatusFor(buf: MemoryBuffer): VimStatusDto {
    return {
      enabled: buf.vimEnabled,
      mode: buf.vimMode,
      pendingKeys: buf.vimPendingKeys,
      commandPrefix: buf.vimCommandPrefix,
      commandLine: buf.vimCommandLine,
      recordingRegister: null,
      activeRegister: buf.vimActiveRegister,
      searchPattern: null,
      statusMessage: null,
    };
  }

  async setLanguage(bufferId: string, language: LanguageId): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    buf.language = language;
    return this.frameFromLastViewport(buf);
  }

  async setEncoding(
    bufferId: string,
    encoding: EncodingKind,
    mode: 'reopen' | 'save' = 'save',
  ): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    buf.encoding = encoding;
    if (mode === 'reopen' && buf.rawBytes && typeof TextDecoder !== 'undefined') {
      try {
        const decoder = new TextDecoder(encodingToWebLabel(encoding), { fatal: false });
        const decoded = normalizeNewlines(decoder.decode(buf.rawBytes));
        buf.text = decoded;
        buf.savedText = decoded;
        buf.carets = [{ anchor: { line: 1, column: 1 }, head: { line: 1, column: 1 } }];
        buf.secondaryCarets = [{ anchor: { line: 1, column: 1 }, head: { line: 1, column: 1 } }];
        buf.undoStack = [];
        buf.redoStack = [];
      } catch {
        // Unsupported browser TextDecoder label: preserve current text while recording target encoding
      }
    }
    return this.frameFromLastViewport(buf);
  }

  async setReadOnly(bufferId: string, readOnly: boolean): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    buf.readOnly = readOnly;
    return this.frameFromLastViewport(buf);
  }

  async toggleFold(
    bufferId: string,
    startLine: number,
    collapsedStarts?: readonly number[],
  ): Promise<ViewportFrame> {
    const buf = this.requireBuffer(bufferId);
    if (collapsedStarts) {
      buf.collapsedFolds = new Set(collapsedStarts);
    } else if (buf.collapsedFolds.has(startLine)) {
      buf.collapsedFolds.delete(startLine);
    } else {
      buf.collapsedFolds.add(startLine);
    }
    return this.frameFromLastViewport(buf);
  }

  async getMinimapSlice(bufferId: string, maxSamples = 600): Promise<string[]> {
    const buf = this.requireBuffer(bufferId);
    const allLines = splitLines(buf.text);
    const total = allLines.length;
    const cap = Math.max(1, Math.min(maxSamples, 2048));
    if (total <= cap) {
      return allLines.map((l) => l.slice(0, 120));
    }
    const result: string[] = [];
    const step = total / cap;
    for (let i = 0; i < cap; i += 1) {
      const idx = Math.min(total - 1, Math.floor(i * step));
      result.push((allLines[idx] ?? '').slice(0, 120));
    }
    return result;
  }

  async getBracketColors(
    bufferId: string,
    firstLine: number,
    visibleRows: number,
  ): Promise<BracketColorSpan[]> {
    const buf = this.requireBuffer(bufferId);
    const allLines = splitLines(buf.text);
    const total = allLines.length;
    const startLine = Math.max(1, Math.min(firstLine, total));
    const endLine = startLine + Math.max(1, visibleRows);
    const scanStart = total <= 50_000 ? 0 : Math.max(0, startLine - 1 - 2048);
    const scanEnd = total <= 50_000 ? total : Math.min(total, endLine + 2048);
    const sliceForScan = [];
    for (let i = scanStart; i < scanEnd; i += 1) {
      sliceForScan.push({ lineNumber: i + 1, text: allLines[i] ?? '' });
    }
    const map = computeBracketColorMap(sliceForScan);
    const out: BracketColorSpan[] = [];
    for (let ln = startLine; ln < endLine; ln += 1) {
      const lineMap = map.get(ln);
      if (!lineMap) continue;
      const lineText = allLines[ln - 1] ?? '';
      for (const info of lineMap.values()) {
        out.push({
          lineNumber: ln,
          col: info.col,
          ch: lineText[info.col] ?? '(',
          depth: info.depth,
          unmatched: info.unmatched,
        });
      }
    }
    return out;
  }

  async getBufferFolds(bufferId: string): Promise<FoldRange[]> {
    const buf = this.requireBuffer(bufferId);
    return computeFoldRangesClient(buf.text, buf.language);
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

  private insertTextSync(buf: MemoryBuffer, text: string, allowCoalesce = true): ViewportFrame {
    const normalizedInsert = normalizeNewlines(text);
    const isPlainSingleTyping =
      allowCoalesce &&
      buf.carets.length === 1 &&
      buf.carets[0] !== undefined &&
      comparePos(buf.carets[0].anchor, buf.carets[0].head) === 0 &&
      codePointLength(normalizedInsert) === 1 &&
      normalizedInsert !== '\n';
    if (isPlainSingleTyping) {
      this.pushSnapshotCoalesced(buf, 'insert', classifyUndoChar(normalizedInsert));
    } else {
      this.pushSnapshot(buf);
    }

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

    this.clampOtherViewCarets(buf);
    return this.frameFromLastViewport(buf);
  }

  private withView<T>(buf: MemoryBuffer, viewId: EditorViewId, fn: () => T): T {
    if (viewId !== 'secondary') {
      return fn();
    }
    const savedCarets = buf.carets;
    const savedViewport = buf.lastViewport;
    buf.carets = buf.secondaryCarets;
    buf.lastViewport = buf.secondaryViewport;
    try {
      return fn();
    } finally {
      buf.secondaryCarets = buf.carets;
      buf.secondaryViewport = buf.lastViewport;
      buf.carets = savedCarets;
      buf.lastViewport = savedViewport;
    }
  }

  private clampOtherViewCarets(buf: MemoryBuffer): void {
    buf.secondaryCarets = buf.secondaryCarets.map((c) => ({
      anchor: this.clampPosition(buf.text, c.anchor),
      head: this.clampPosition(buf.text, c.head),
      virtualCol: null,
    }));
  }

  private computeHiddenLineSet(buf: MemoryBuffer): Set<number> {
    const hidden = new Set<number>();
    if (buf.collapsedFolds.size === 0) {
      return hidden;
    }
    const ranges = computeFoldRangesClient(buf.text, buf.language);
    for (const r of ranges) {
      if (buf.collapsedFolds.has(r.startLine)) {
        for (let ln = r.startLine + 1; ln <= r.endLine; ln += 1) {
          hidden.add(ln);
        }
      }
    }
    return hidden;
  }

  private pushSnapshot(buf: MemoryBuffer): void {
    buf.lastCoalesce = null;
    const limit = buf.text.length > 2 * 1024 * 1024 ? 16 : 128;
    buf.undoStack.push({ text: buf.text, carets: this.cloneCarets(buf.carets) });
    while (buf.undoStack.length > limit) {
      buf.undoStack.shift();
    }
    buf.redoStack = [];
  }

  private pushSnapshotCoalesced(
    buf: MemoryBuffer,
    kind: UndoCoalesceKind,
    charClass: UndoCharClass,
  ): void {
    const now = Date.now();
    const prev = buf.lastCoalesce;
    const canCoalesce =
      prev !== null &&
      kind !== 'none' &&
      charClass !== 'newline' &&
      prev.kind === kind &&
      prev.charClass === charClass &&
      now - prev.timestampMs <= UNDO_COALESCE_WINDOW_MS &&
      buf.undoStack.length > 0;
    if (canCoalesce) {
      buf.lastCoalesce = { kind, charClass, timestampMs: now };
      buf.redoStack = [];
      return;
    }
    this.pushSnapshot(buf);
    buf.lastCoalesce = { kind, charClass, timestampMs: now };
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
    const maxCol = codePointLength(lines[line - 1] ?? '') + 1;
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
    const lines = splitLines(buf.text);
    const totalBytes = utf8ByteLength(buf.text);
    let maxLineChars = 0;
    const cap = Math.min(lines.length, 256);
    for (let i = 0; i < cap; i += 1) {
      const len = codePointLength(lines[i] ?? '');
      if (len > maxLineChars) maxLineChars = len;
    }
    const profile = evaluateLargeFileProfileClient(totalBytes, lines.length, maxLineChars);
    return {
      id: buf.id,
      title: buf.title,
      path: buf.path,
      language: buf.language,
      dirty: buf.text !== buf.savedText,
      lineCount: lines.length,
      totalBytes,
      lineEnding: buf.lineEnding,
      encoding: buf.encoding,
      indentStyle: { ...buf.indentStyle },
      readOnly: buf.readOnly,
      truncated: buf.truncated,
      largeFileWarning: buf.largeFileWarning ?? profile.bannerMessage ?? null,
      largeFileProfile: profile,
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
    const hidden = this.computeHiddenLineSet(buf);
    const totalVisibleLines = Math.max(1, totalLines - hidden.size);
    let startLine = Math.max(1, Math.min(firstLine, totalLines));
    while (startLine > 1 && hidden.has(startLine)) {
      startLine -= 1;
    }
    const startIdx = startLine - 1;
    const targetRows = Math.max(1, visibleRows);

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

    let maxLineCols = 0;
    const visibleLineSet = new Set<number>();
    const sampleCap = Math.min(totalLines, 2000);
    for (let i = 0; i < sampleCap; i += 1) {
      const len = codePointLength(allLines[i] ?? '');
      if (len > maxLineCols) maxLineCols = len;
    }

    let idx = startIdx;
    while (idx < totalLines && lines.length < targetRows) {
      const fullLine = allLines[idx] ?? '';
      const lineNumber = idx + 1;
      if (hidden.has(lineNumber)) {
        if (isMarkup) {
          markupState = advanceMarkupState(fullLine, markupState);
        }
        idx += 1;
        continue;
      }

      const rawLength = codePointLength(fullLine);
      if (rawLength > maxLineCols) {
        maxLineCols = rawLength;
      }
      const sliced = sliceCodePoints(fullLine, firstCol, firstCol + visibleCols);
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

      visibleLineSet.add(lineNumber);
      lines.push({
        lineNumber,
        text: sliced,
        displayWidth: codePointLength(sliced),
        rawLength,
        hasRtl: /[\u0590-\u08FF\uFB1D-\uFDFF\uFE70-\uFEFC]/.test(sliced),
        runnableScript,
      });
      spans.push(highlightLineInMemory(buf.language, fullLine, firstCol, visibleCols, markupState));
      if (isMarkup) {
        markupState = advanceMarkupState(fullLine, markupState);
      }
      colors.push(...extractLineColorsInMemory(lineNumber, fullLine, firstCol, visibleCols));
      idx += 1;
    }

    const decorations: FrameDecoration[] = [];
    for (const item of buf.decorations) {
      for (let lineNumber = item.startLine; lineNumber <= item.endLine; lineNumber += 1) {
        if (!visibleLineSet.has(lineNumber)) {
          continue;
        }
        const fullLine = allLines[lineNumber - 1] ?? '';
        const fullLen = codePointLength(fullLine);
        const rawStart = lineNumber === item.startLine ? Math.max(0, item.startCol - 1) : 0;
        const rawEnd =
          item.wholeLine || lineNumber < item.endLine
            ? fullLen
            : Math.min(fullLen, Math.max(rawStart, item.endCol - 1));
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

    const totalBytes = utf8ByteLength(buf.text);
    const largeFileProfile = evaluateLargeFileProfileClient(totalBytes, totalLines, maxLineCols);
    let viewportBrackets: BracketColorSpan[] = [];
    let matchingBracket: MatchingBracketPair | null = null;
    if (!largeFileProfile.disableBrackets) {
      const scanStart = totalLines <= 2_000 ? 0 : Math.max(0, startLine - 1 - 256);
      const scanEnd =
        totalLines <= 2_000 ? totalLines : Math.min(totalLines, startLine + targetRows + 256);
      const sliceForScan: Array<{ lineNumber: number; text: string }> = [];
      for (let i = scanStart; i < scanEnd; i += 1) {
        sliceForScan.push({ lineNumber: i + 1, text: allLines[i] ?? '' });
      }
      const bracketMap = computeBracketColorMap(sliceForScan);
      viewportBrackets = [];
      for (const fl of lines) {
        const lineMap = bracketMap.get(fl.lineNumber);
        if (!lineMap) continue;
        const lineText = allLines[fl.lineNumber - 1] ?? '';
        for (const info of lineMap.values()) {
          viewportBrackets.push({
            lineNumber: fl.lineNumber,
            col: info.col,
            ch: lineText[info.col] ?? '(',
            depth: info.depth,
            unmatched: info.unmatched,
          });
        }
      }
      matchingBracket = findMatchingBracketInMemory(allLines, primary.head);
    }

    if (buf.text !== buf.lastRevisionText) {
      buf.revision += 1;
      buf.lastRevisionText = buf.text;
      this.scheduleDerivedPush(buf);
    }

    const textSafetyFindings: TextSafetyFinding[] = [];
    for (const fl of lines) {
      if (!/[^\x20-\x7E\t]/.test(fl.text)) continue;
      let col = firstCol + 1;
      for (const ch of fl.text) {
        const cp = ch.codePointAt(0) ?? 0;
        const hex = 'U+' + cp.toString(16).toUpperCase().padStart(4, '0');
        if (
          (cp >= 0x202a && cp <= 0x202e) ||
          (cp >= 0x2066 && cp <= 0x2069) ||
          cp === 0x200e ||
          cp === 0x200f ||
          cp === 0x061c
        ) {
          textSafetyFindings.push({
            lineNumber: fl.lineNumber,
            startCol: col,
            endCol: col + 1,
            codePoint: hex,
            label: cp === 0x202e ? 'RLO' : 'BIDI',
            kind: 'bidiControl',
            message: `Invisible Bidi control ${hex} (Trojan Source risk)`,
          });
        } else if (cp === 0x200b || cp === 0x200c || cp === 0xfeff || cp === 0x2060) {
          textSafetyFindings.push({
            lineNumber: fl.lineNumber,
            startCol: col,
            endCol: col + 1,
            codePoint: hex,
            label: 'INV',
            kind: 'invisibleChar',
            message: `Invisible character ${hex}`,
          });
        }
        col += 1;
      }
    }

    return {
      totalLines,
      totalBytes,
      totalVisibleLines,
      firstLine: startLine,
      firstCol,
      maxLineCols,
      lineEnding: buf.lineEnding,
      encoding: buf.encoding,
      dirty: buf.text !== buf.savedText,
      documentRevision: buf.revision,
      readOnly: buf.readOnly,
      language: buf.language,
      indentStyle: { ...buf.indentStyle },
      tabSize: buf.tabSize,
      caret: { ...primary.head },
      carets: this.cloneCarets(buf.carets),
      lines,
      spans,
      decorations,
      colors,
      foldedLineStarts: Array.from(buf.collapsedFolds).sort((a, b) => a - b),
      matchingBracket,
      viewportBrackets,
      largeFileProfile,
      textSafetyFindings,
      vimState: buf.vimEnabled ? this.vimStatusFor(buf) : null,
    };
  }

  async getEnclosingBlock(
    bufferId: string,
    position: EditorPosition,
  ): Promise<EnclosingBlockRange | null> {
    const buf = this.buffers.get(bufferId);
    if (!buf || !buf.text) {
      return null;
    }
    const lines = buf.text.split('\n');
    const targetIdx = Math.max(0, Math.min(lines.length - 1, position.line - 1));
    let startIdx = targetIdx;
    let foundOpen = false;
    let braceBalance = 0;
    for (let i = targetIdx; i >= 0; i -= 1) {
      const line = lines[i] ?? '';
      for (let c = line.length - 1; c >= 0; c -= 1) {
        const ch = line[c];
        if (ch === '}') braceBalance += 1;
        else if (ch === '{') {
          if (braceBalance === 0) {
            startIdx = i;
            foundOpen = true;
            break;
          }
          braceBalance -= 1;
        }
      }
      if (foundOpen) break;
    }
    if (!foundOpen) {
      return null;
    }
    let depth = 0;
    let endIdx = startIdx;
    let closed = false;
    for (let i = startIdx; i < lines.length; i += 1) {
      const line = lines[i] ?? '';
      for (const ch of line) {
        if (ch === '{') depth += 1;
        else if (ch === '}') {
          depth -= 1;
          if (depth === 0) {
            endIdx = i;
            closed = true;
            break;
          }
        }
      }
      if (closed) break;
    }
    if (!closed) {
      return null;
    }
    const startLine = startIdx + 1;
    const endLine = endIdx + 1;
    const endColumn = (lines[endIdx]?.length ?? 0) + 1;
    const text = lines.slice(startIdx, endIdx + 1).join('\n');
    const encoder = new TextEncoder();
    const before = lines.slice(0, startIdx).join('\n') + (startIdx > 0 ? '\n' : '');
    const startByte = encoder.encode(before).length;
    const endByte = startByte + encoder.encode(text).length;
    const header = (lines[startIdx] ?? '').trim();
    const nodeKind = header.includes('function')
      ? 'function_declaration'
      : header.includes('class')
        ? 'class_declaration'
        : header.startsWith('if')
          ? 'if_statement'
          : 'block';
    return {
      nodeKind,
      startLine,
      startColumn: 1,
      endLine,
      endColumn,
      startByte,
      endByte,
      text,
      bufferVersion: buf.revision,
    };
  }

  async getRecentEdits(bufferId: string, limit = 8): Promise<readonly RecentEditEntry[]> {
    const buf = this.buffers.get(bufferId);
    if (!buf) {
      return [];
    }
    const maxItems = Math.max(1, Math.min(16, limit));
    const history = buf.undoStack.slice(-maxItems);
    return history.map((snap, idx) => ({
      version: idx + 1,
      startLine: snap.carets[0]?.head.line ?? 1,
      endLine: snap.carets[0]?.head.line ?? 1,
      oldText: snap.text.slice(0, 200),
      newText: buf.text.slice(0, 200),
      timestampMs: Date.now(),
    }));
  }
}

export const EDITOR_BACKEND_API = new InjectionToken<EditorBackendApi>('DC_EDITOR_BACKEND_API', {
  providedIn: 'root',
  factory: () => new InMemoryEditorBackend(),
});
