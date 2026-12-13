import { codePointLength } from '../editor-hit-test';
import type { EditorCompareSource } from '../editor-compare-clipboard.models';
import { getCompareSourceInMemory } from './in-memory-compare-source.helper';
import {
  computeFoldRangesClient,
  computeStickyLinesClient,
  FoldRange,
  StickyLine,
  StructureSymbol,
} from '../ide-features';
import {
  ImageAssetData,
  binaryFileCategoryLabel,
  isRasterImagePath,
  isUnsupportedBinaryPath,
} from '../preview-images';
import {
  BatchTextEdit,
  BracketColorSpan,
  BufferSummary,
  Caret,
  CreateBufferOptions,
  DecorationItem,
  EditOperation,
  EditorBackendApi,
  EditorDerivedEvent,
  EditorPosition,
  EditorViewId,
  EnclosingBlockRange,
  EncodingKind,
  IndentStyle,
  LanguageId,
  LineEnding,
  MoveDirection,
  MoveGranularity,
  RecentEditEntry,
  SearchMatch,
  SearchOptions,
  SelectionCopyPayload,
  SpellIssue,
  TagLineDepths,
  TextContextLimits,
  TextContextSlice,
  VimKeyInput,
  VimKeyResponse,
  VimStatusDto,
  ViewportFrame,
  detectLanguageFromPath,
  detectLineEndingFromText,
  evaluateLargeFileProfileClient,
} from '../editor-backend.models';
import { tagDepthsForLines } from '../viewport-structure.helper';
import { sliceTextContext } from '../text-context.helper';
import {
  BufferSnapshot,
  MemoryBuffer,
  UNDO_COALESCE_WINDOW_MS,
  UndoCharClass,
  UndoCoalesceKind,
  comparePos,
  encodingToWebLabel,
  normalizeNewlines,
  orderedCaret,
  preserveReplacementCase,
  splitLines,
  utf8ByteLength,
} from './in-memory-syntax.helper';
import {
  insertTextInMemory,
  deleteBackwardInMemory,
  deleteForwardInMemory,
  insertWithAutoCloseInMemory,
  getSelectedTextInMemory,
  cutSelectionInMemory,
  pasteTextInMemory,
  moveSelectedTextInMemory,
  replaceRangeInMemory,
  applyBatchEditsInMemory,
  searchInMemory,
  replaceAllInMemory,
  getBracketColorsInMemory,
  completeWordsInMemory,
  insertTextSyncInMemory,
} from './in-memory-edit.helper';
import {
  setCaretInMemory,
  addCaretInMemory,
  toggleCaretInMemory,
  setSelectionInMemory,
  setBlockSelectionInMemory,
  clearSecondaryCaretsInMemory,
  undoCursorInMemory,
  moveCaretsInMemory,
  runOperationSyncInMemory,
} from './in-memory-ops.helper';
import {
  buildFrameInMemory,
  checkSpellingInMemory,
  getEnclosingBlockInMemory,
  handleVimKeyInMemory,
  vimStatusForBuffer,
} from './in-memory-frame.helper';

export class InMemoryEditorBackend implements EditorBackendApi {
  readonly buffers = new Map<string, MemoryBuffer>();
  private readonly imageAssets = new Map<string, ImageAssetData>();
  private readonly derivedSubscribers = new Map<string, Set<(event: EditorDerivedEvent) => void>>();
  readonly userSpellDict = new Set<string>();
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

  scheduleDerivedPush(buf: MemoryBuffer): void {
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

  async getTextContext(
    bufferId: string,
    position: EditorPosition | null,
    limits: TextContextLimits,
  ): Promise<TextContextSlice> {
    return sliceTextContext(this.requireBuffer(bufferId).text, position, limits);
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

  insertText(
    bufferId: string,
    text: string,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return insertTextInMemory(this, bufferId, text, viewId);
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

  deleteBackward(bufferId: string, viewId: EditorViewId = 'primary'): Promise<ViewportFrame> {
    return deleteBackwardInMemory(this, bufferId, viewId);
  }
  deleteForward(bufferId: string, viewId: EditorViewId = 'primary'): Promise<ViewportFrame> {
    return deleteForwardInMemory(this, bufferId, viewId);
  }

  setCaret(
    bufferId: string,
    position: EditorPosition,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return setCaretInMemory(this, bufferId, position, viewId);
  }
  addCaret(
    bufferId: string,
    position: EditorPosition,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return addCaretInMemory(this, bufferId, position, viewId);
  }
  toggleCaret(
    bufferId: string,
    position: EditorPosition,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return toggleCaretInMemory(this, bufferId, position, viewId);
  }
  setSelection(
    bufferId: string,
    anchor: EditorPosition,
    head: EditorPosition,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return setSelectionInMemory(this, bufferId, anchor, head, viewId);
  }
  setBlockSelection(
    bufferId: string,
    anchor: EditorPosition,
    head: EditorPosition,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return setBlockSelectionInMemory(this, bufferId, anchor, head, viewId);
  }
  clearSecondaryCarets(bufferId: string, viewId: EditorViewId = 'primary'): Promise<ViewportFrame> {
    return clearSecondaryCaretsInMemory(this, bufferId, viewId);
  }
  undoCursor(bufferId: string, viewId: EditorViewId = 'primary'): Promise<ViewportFrame> {
    return undoCursorInMemory(this, bufferId, viewId);
  }
  moveCarets(
    bufferId: string,
    direction: MoveDirection,
    granularity: MoveGranularity,
    extend = false,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return moveCaretsInMemory(this, bufferId, direction, granularity, extend, viewId);
  }
  insertWithAutoClose(
    bufferId: string,
    ch: string,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return insertWithAutoCloseInMemory(this, bufferId, ch, viewId);
  }
  getSelectedText(
    bufferId: string,
    viewId: EditorViewId = 'primary',
  ): Promise<SelectionCopyPayload> {
    return getSelectedTextInMemory(this, bufferId, viewId);
  }
  getCompareSource(bufferId: string, viewId?: EditorViewId): Promise<EditorCompareSource> {
    return getCompareSourceInMemory(this, bufferId, viewId);
  }
  cutSelection(
    bufferId: string,
    viewId: EditorViewId = 'primary',
  ): Promise<SelectionCopyPayload & { readonly frame: ViewportFrame }> {
    return cutSelectionInMemory(this, bufferId, viewId);
  }
  pasteText(
    bufferId: string,
    text: string,
    wholeLine = false,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return pasteTextInMemory(this, bufferId, text, wholeLine, viewId);
  }
  moveSelectedText(
    bufferId: string,
    targetPos: EditorPosition,
    copyOnly = false,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return moveSelectedTextInMemory(this, bufferId, targetPos, copyOnly, viewId);
  }
  replaceRange(
    bufferId: string,
    start: EditorPosition,
    end: EditorPosition,
    text: string,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return replaceRangeInMemory(this, bufferId, start, end, text, viewId);
  }
  applyBatchEdits(
    bufferId: string,
    edits: readonly BatchTextEdit[],
    primaryIndex?: number,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return applyBatchEditsInMemory(this, bufferId, edits, primaryIndex, viewId);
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

  runOperationSync(buf: MemoryBuffer, operation: EditOperation): ViewportFrame {
    return runOperationSyncInMemory(this, buf, operation);
  }

  search(bufferId: string, query: string, options: SearchOptions): Promise<SearchMatch[]> {
    return searchInMemory(this, bufferId, query, options);
  }
  replaceAll(
    bufferId: string,
    query: string,
    replacement: string,
    options: SearchOptions,
  ): Promise<{ replaced: number; frame: ViewportFrame }> {
    return replaceAllInMemory(this, bufferId, query, replacement, options);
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
    if (buf.vimEnabled === enabled) {
      return this.frameFromLastViewport(buf);
    }
    buf.vimEnabled = enabled;
    buf.vimMode = 'normal';
    buf.vimPendingKeys = '';
    buf.vimActiveRegister = null;
    buf.vimCommandPrefix = '';
    buf.vimCommandLine = '';
    return this.frameFromLastViewport(buf);
  }

  handleVimKey(
    bufferId: string,
    input: VimKeyInput,
    viewId: EditorViewId = 'primary',
  ): Promise<VimKeyResponse> {
    return handleVimKeyInMemory(this, bufferId, input, viewId);
  }
  async checkSpelling(
    bufferId: string,
    firstLine: number,
    lastLine: number,
  ): Promise<SpellIssue[]> {
    return checkSpellingInMemory(this, bufferId, firstLine, lastLine);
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

  vimStatusFor(buf: MemoryBuffer): VimStatusDto {
    return vimStatusForBuffer(buf);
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

  getBracketColors(
    bufferId: string,
    firstLine: number,
    visibleRows: number,
  ): Promise<BracketColorSpan[]> {
    return getBracketColorsInMemory(this, bufferId, firstLine, visibleRows);
  }
  async getBufferFolds(bufferId: string): Promise<FoldRange[]> {
    const buf = this.requireBuffer(bufferId);
    return computeFoldRangesClient(buf.text, buf.language);
  }

  async getBufferStickyLines(
    bufferId: string,
    topLine: number,
    maxSticky = 5,
  ): Promise<StickyLine[]> {
    const buf = this.requireBuffer(bufferId);
    return computeStickyLinesClient(buf.text, buf.language, topLine, maxSticky);
  }

  async getTagDepths(bufferId: string, lines: readonly number[]): Promise<TagLineDepths> {
    const buf = this.requireBuffer(bufferId);
    const applicable = buf.language === 'html' || buf.language === 'xml';
    return {
      depths: applicable ? tagDepthsForLines(buf.text, lines) : [],
      documentRevision: buf.revision,
    };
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

  completeWords(bufferId: string, prefix: string, limit = 12): Promise<string[]> {
    return completeWordsInMemory(this, bufferId, prefix, limit);
  }

  requireBuffer(bufferId: string): MemoryBuffer {
    const buf = this.buffers.get(bufferId);
    if (!buf) {
      throw new Error(`Editor buffer not found: ${bufferId}`);
    }
    return buf;
  }

  insertTextSync(buf: MemoryBuffer, text: string, allowCoalesce = true): ViewportFrame {
    return insertTextSyncInMemory(this, buf, text, allowCoalesce);
  }

  withView<T>(buf: MemoryBuffer, viewId: EditorViewId, fn: () => T): T {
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

  clampOtherViewCarets(buf: MemoryBuffer): void {
    buf.secondaryCarets = buf.secondaryCarets.map((c) => ({
      anchor: this.clampPosition(buf.text, c.anchor),
      head: this.clampPosition(buf.text, c.head),
      virtualCol: null,
    }));
  }

  computeHiddenLineSet(buf: MemoryBuffer): Set<number> {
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

  pushSnapshot(buf: MemoryBuffer): void {
    buf.lastCoalesce = null;
    const limit = buf.text.length > 2 * 1024 * 1024 ? 16 : 128;
    buf.undoStack.push({ text: buf.text, carets: this.cloneCarets(buf.carets) });
    while (buf.undoStack.length > limit) {
      buf.undoStack.shift();
    }
    buf.redoStack = [];
  }

  pushSnapshotCoalesced(buf: MemoryBuffer, kind: UndoCoalesceKind, charClass: UndoCharClass): void {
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

  pushCursorHistory(buf: MemoryBuffer): void {
    buf.cursorHistory.push(this.cloneCarets(buf.carets));
    if (buf.cursorHistory.length > 64) {
      buf.cursorHistory.shift();
    }
  }

  cloneCarets(carets: readonly Caret[]): Caret[] {
    return carets.map((c) => ({
      anchor: { ...c.anchor },
      head: { ...c.head },
      virtualCol: c.virtualCol ?? null,
    }));
  }

  clampPosition(text: string, pos: EditorPosition): EditorPosition {
    const lines = splitLines(text);
    const line = Math.max(1, Math.min(pos.line, lines.length));
    const maxCol = codePointLength(lines[line - 1] ?? '') + 1;
    const column = Math.max(1, Math.min(pos.column, maxCol));
    return { line, column };
  }

  selectedLineIndices(buf: MemoryBuffer): number[] {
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

  toSummary(buf: MemoryBuffer): BufferSummary {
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

  frameFromLastViewport(buf: MemoryBuffer): ViewportFrame {
    const { firstLine, visibleRows, firstCol, visibleCols } = buf.lastViewport;
    return this.buildFrame(buf, firstLine, visibleRows, firstCol, visibleCols);
  }

  buildFrame(
    buf: MemoryBuffer,
    firstLine: number,
    visibleRows: number,
    firstCol: number,
    visibleCols: number,
  ): ViewportFrame {
    return buildFrameInMemory(this, buf, firstLine, visibleRows, firstCol, visibleCols);
  }
  async getEnclosingBlock(
    bufferId: string,
    position: EditorPosition,
  ): Promise<EnclosingBlockRange | null> {
    return getEnclosingBlockInMemory(this, bufferId, position);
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
