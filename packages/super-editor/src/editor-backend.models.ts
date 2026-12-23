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
import type {
  EditorCompareApplyResult,
  EditorCompareSource,
  EditorReadOnlyReason,
} from './editor-compare-clipboard.models';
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
    }
  | {
      readonly kind: 'frameUpdated';
      readonly bufferId: string;
      readonly frame: ViewportFrame;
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

export interface TrackedBookmarkLine {
  readonly id: string;
  readonly line: number;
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
  readOnlyReason?: EditorReadOnlyReason | null;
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
  trackedBookmarks?: readonly TrackedBookmarkLine[];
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

/**
 * Limits for {@link EditorBackendApi.getTextContext}. A limit of `0` skips that part; backends
 * additionally clamp every part to a hard cap, so the answer never grows with the document.
 */
export interface TextContextLimits {
  /** Characters kept immediately before the position. */
  readonly maxPrefixChars: number;
  /** Characters kept immediately after the position. */
  readonly maxSuffixChars: number;
  /** Leading document lines returned in `head`. */
  readonly headLines: number;
  /** Characters kept from those leading lines. */
  readonly headMaxChars: number;
}

/** Bounded excerpt of a buffer: text around a position plus the top of the file. */
export interface TextContextSlice {
  readonly prefix: string;
  readonly suffix: string;
  readonly head: string;
}

/**
 * Tag nesting depths of an HTML/XML buffer for the lines passed to
 * {@link EditorBackendApi.getTagDepths}.
 */
export interface TagLineDepths {
  /**
   * Depth of the deepest tag covering each requested line (`1..6`), in request order; `0` for a
   * line outside every tag. Empty when the buffer is not HTML/XML or is in large-file mode.
   */
  readonly depths: readonly number[];
  /** Document revision the depths were computed for. */
  readonly documentRevision: number;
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
   * Bounded excerpt of a buffer (text around `position`, first lines of the file) for consumers
   * that run while the user types, such as AI inline completion. Unlike `getBufferText` the
   * payload does not grow with the document. Pass `null` as position to read only the head.
   */
  getTextContext?(
    bufferId: string,
    position: EditorPosition | null,
    limits: TextContextLimits,
  ): Promise<TextContextSlice>;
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
  /**
   * `Compare with Clipboard` (Prompt 036): primary selection (or whole document) with range,
   * line ending and revision in one atomic call; rejects above the compare limits
   * (`errors.compare.tooLarge` / `errors.compare.tooManyLines`) without building the text.
   */
  getCompareSource(bufferId: string, viewId?: EditorViewId): Promise<EditorCompareSource>;
  /**
   * `Compare with Clipboard` (Prompt 037): conditionally replaces `[start, end)` with `text`
   * only if writable and `revision === expectedRevision` (single undo step, minimal line edit).
   */
  applyCompareResult(
    bufferId: string,
    start: EditorPosition,
    end: EditorPosition,
    text: string,
    expectedRevision: number,
    viewId?: EditorViewId,
  ): Promise<EditorCompareApplyResult>;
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
  /**
   * Scope headers (class, function, heading, ...) that enclose 1-based `topLine`, outermost
   * first. Sticky Scroll reads them here for buffers whose text is not mirrored in the editor,
   * so scrolling never transfers the document.
   */
  getBufferStickyLines?(
    bufferId: string,
    topLine: number,
    maxSticky?: number,
  ): Promise<StickyLine[]>;
  /**
   * Tag nesting depth of each of the 1-based `lines` of an HTML/XML buffer (tag-tree
   * highlighting). Lines need not be contiguous; backends answer at most
   * `MAX_TAG_DEPTH_LINES` of them. Nesting depends on the tags above the viewport, so the
   * backend computes it and only one small number per line is transferred.
   */
  getTagDepths?(bufferId: string, lines: readonly number[]): Promise<TagLineDepths>;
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
