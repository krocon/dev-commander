import { Injectable, input } from '@angular/core';
import { detectPathCompletionContext } from '../path-completion.helper';
import {
  EditorPosition,
  EditorViewId,
  ViewportFrame,
  VimHostAction,
} from '../editor-backend.models';
import {
  buildScreenReaderTextareaState,
  extractTextareaInputDelta,
  textareaSelectionToEditorRange,
} from '../editor-a11y.helper';
import { sliceInlineCandidatesOnTypedText } from '../inline-completion.helper';
import { editActiveTabstopMirrored } from '../snippet-session.helper';
import { SuperEditorHost } from './editor-host.token';

/**
 * What the browser may still report as an `input` event for a keydown the editor has already
 * handled: the line break of Enter, the tab character of Tab, or any text (Vim key).
 */
export type KeyEcho = 'lineBreak' | 'tab' | 'any';

@Injectable()
export class EditorImeInputService {
  private se!: SuperEditorHost;
  /** Last one-off full-text read, reusable only while the buffer is still at that revision. */
  private lastIntelligenceText: {
    readonly bufferId: string;
    readonly version: number;
    readonly text: string;
  } | null = null;

  /**
   * Echoes of the latest keystroke that have not arrived yet. Browsers dispatch an echo as part of
   * the keydown (or `compositionend`) that caused it, so event order alone tells an echo from real
   * input: the next keydown or keyup ends the wait. Elapsed time must not, because the main thread
   * can stall for any length of time between the two events.
   */
  private keyEcho: KeyEcho | null = null;
  private compositionEcho = '';

  private readonly forgetEchoes = (): void => {
    this.keyEcho = null;
    this.compositionEcho = '';
  };

  attach(host: SuperEditorHost): void {
    this.se = host;
  }

  /** Called for every keydown before it is handled: input from here on belongs to this key. */
  onKeydownStart(event: KeyboardEvent): void {
    this.keyEcho = null;
    this.focusEchoPending = false;
    // Safari sends the keydown that confirmed a composition (keyCode 229) after `compositionend`.
    if (event.keyCode !== 229 && !event.isComposing) {
      this.compositionEcho = '';
    }
  }

  /** The current keydown is handled, so its `input` event must not be applied as well. */
  expectKeyEcho(echo: KeyEcho): void {
    this.keyEcho = echo;
    this.forgetEchoesOnKeyup();
  }

  /**
   * Listens on the document because focus may move before the key is released, and natively
   * because a template listener would run change detection on every keyup.
   */
  private forgetEchoesOnKeyup(): void {
    document.addEventListener('keyup', this.forgetEchoes, { capture: true, once: true });
  }

  syncTextareaFromFrame(pane: EditorViewId, frame: ViewportFrame, srOverride?: boolean): void {
    if (this.se.isComposing()) return;
    const state = buildScreenReaderTextareaState(
      frame,
      srOverride ?? this.se.render.effectiveScreenReaderMode(),
    );
    if (pane === 'secondary') {
      this.se.secondaryTextareaState = state;
    } else {
      this.se.primaryTextareaState = state;
    }
    const el =
      pane === 'secondary'
        ? this.se.secondaryImeInput()?.nativeElement
        : this.se.imeInput()?.nativeElement;
    if (!el) return;
    this.se.isSyncingTextarea = true;
    try {
      if (el.value !== state.value) {
        el.value = state.value;
      }
      if (el.selectionStart !== state.selectionStart || el.selectionEnd !== state.selectionEnd) {
        el.setSelectionRange(state.selectionStart, state.selectionEnd);
      }
    } catch {
      // Detached or non-selectable textarea in jsdom fallback
    } finally {
      this.se.isSyncingTextarea = false;
    }
  }

  /**
   * Set when the focus came back and the mirror was refilled; cleared by the next keystroke,
   * text input, pointer click inside the editor, or genuine selection. While set, a `select`
   * that only puts a collapsed caret at the start or the end of the mirror is the engine's own
   * focus echo (WebKitGTK restores the selection of the blurred, emptied textarea), never a user
   * selection. State, not time: an echo arriving after a stall is still recognized, and a real
   * selection right after the focus is still applied (Prompt 036, Abnahme Runde 2 & G1).
   */
  private focusEchoPending = false;

  /** Refills the mirror textarea after it regained the focus (see `focusEchoPending`). */
  restoreAfterFocus(pane: EditorViewId, frame: ViewportFrame | null): void {
    this.focusEchoPending = true;
    if (frame) {
      this.syncTextareaFromFrame(pane, frame);
    }
  }

  /** Ends the post-focus echo guard (for example after a mouse click inside the editor). */
  clearFocusEcho(): void {
    this.focusEchoPending = false;
  }

  /** `true` for the focus echo described at `focusEchoPending`. */
  private isFocusEcho(el: HTMLTextAreaElement): boolean {
    if (!this.focusEchoPending) return false;
    const collapsed = el.selectionStart === el.selectionEnd;
    return collapsed && (el.selectionStart === 0 || el.selectionStart === el.value.length);
  }

  onImeSelectionChange(pane: EditorViewId = 'primary'): void {
    if (this.se.isSyncingTextarea || this.se.isComposing()) return;
    const el =
      pane === 'secondary'
        ? this.se.secondaryImeInput()?.nativeElement
        : this.se.imeInput()?.nativeElement;
    if (!el) return;
    if (typeof document !== 'undefined' && document.activeElement !== el) {
      return;
    }
    const state =
      pane === 'secondary' ? this.se.secondaryTextareaState : this.se.primaryTextareaState;
    if (el.selectionStart === state.selectionStart && el.selectionEnd === state.selectionEnd) {
      return;
    }
    // The DOM selection only means something while the textarea mirrors the frame (`onImeBlur`
    // empties it); mapping an offset into an empty mirror would collapse the editor selection.
    if (el.value !== state.value) {
      return;
    }
    if (this.isFocusEcho(el)) {
      // Put the DOM selection back to the mirrored editor selection instead of applying it.
      const frame = this.se.pointerSvc.frameForPane(pane);
      if (frame) this.syncTextareaFromFrame(pane, frame);
      return;
    }
    this.focusEchoPending = false;
    const id = this.se.pointerSvc.bufferIdForPane(pane);
    if (!id) return;
    const mapped = textareaSelectionToEditorRange(state, el.selectionStart, el.selectionEnd);
    if (!mapped) return;
    const viewId = this.se.pointerSvc.viewIdForPane(pane);
    void this.se.viewportSyncSvc.enqueueEdit(async () => {
      const f =
        mapped.anchor.line === mapped.head.line && mapped.anchor.column === mapped.head.column
          ? await this.se.backend.setCaret(id, mapped.head, viewId)
          : await this.se.backend.setSelection(id, mapped.anchor, mapped.head, viewId);
      this.se.pointerSvc.setFrameForPane(pane, f);
    });
  }

  async handleEnterKey(pane: EditorViewId): Promise<void> {
    const id = this.se.pointerSvc.bufferIdForPane(pane);
    const frame = this.se.pointerSvc.frameForPane(pane);
    if (!id || !frame || !this.se.menusTabsSvc.guardWritable()) return;
    const viewId = this.se.pointerSvc.viewIdForPane(pane);
    const singleCollapsed =
      frame.carets.length === 1 &&
      frame.carets[0] !== undefined &&
      frame.carets[0].anchor.line === frame.carets[0].head.line &&
      frame.carets[0].anchor.column === frame.carets[0].head.column;

    const curLineText = frame.lines.find((l) => l.lineNumber === frame.caret.line)?.text ?? '';
    const mightBeJsDoc = curLineText.includes('/**') || curLineText.trimStart().startsWith('*');
    const isJsDocLang =
      frame.language === 'typeScript' ||
      frame.language === 'javaScript' ||
      frame.language === 'java';
    if (
      singleCollapsed &&
      mightBeJsDoc &&
      !this.se.render.fullTextSyncDisabledByProfile() &&
      !this.se.largeFileMode() &&
      isJsDocLang
    ) {
      const fullText = await this.se.backend.getBufferText(id);
      const { computeJsDocEnterAction } = await import('../jsdoc.helper');
      const jsDocEdit = computeJsDocEnterAction(
        fullText,
        frame.caret.line,
        frame.caret.column,
        frame.language,
      );
      if (jsDocEdit) {
        await this.se.backend.replaceRange(
          id,
          jsDocEdit.start,
          jsDocEdit.end,
          jsDocEdit.text,
          viewId,
        );
        const positioned = await this.se.backend.setCaret(id, jsDocEdit.nextCaret, viewId);
        this.se.viewportSyncSvc.applyMutatedFrame(pane, id, positioned);
        return;
      }
    }

    const f = await this.se.backend.insertNewline(id, viewId);
    this.se.viewportSyncSvc.applyMutatedFrame(pane, id, f);
    if (pane === 'primary') {
      this.se.aiInlineSvc.clearGhostCompletion(false);
      this.se.aiInlineSvc.scheduleInlineCompletion();
    }
  }

  onCompositionStart(): void {
    this.se.isComposing.set(true);
    this.forgetEchoes();
    this.se.aiInlineSvc.clearNextEditProposal();
  }

  onCompositionEnd(event: CompositionEvent, pane: EditorViewId = 'primary'): void {
    this.se.isComposing.set(false);
    this.se.lastCompositionEndAt = event.timeStamp;
    const el =
      pane === 'secondary'
        ? this.se.secondaryImeInput()?.nativeElement
        : this.se.imeInput()?.nativeElement;
    const prevState =
      pane === 'secondary' ? this.se.secondaryTextareaState : this.se.primaryTextareaState;
    const text =
      event.data ||
      (el ? extractTextareaInputDelta(prevState, el.value, 'insertCompositionText').text : '');
    this.compositionEcho = text;
    this.forgetEchoesOnKeyup();
    const curFrame = this.se.pointerSvc.frameForPane(pane);
    if (curFrame) {
      this.syncTextareaFromFrame(pane, curFrame);
    } else if (el) {
      el.value = '';
    }
    if (text) void this.commitTextInput(text, pane);
  }

  onImeInput(event: Event, pane: EditorViewId = 'primary'): void {
    this.focusEchoPending = false;
    const inputEv = event as InputEvent;
    if (this.se.isSyncingTextarea || this.se.isComposing() || inputEv.isComposing) return;
    const el = event.target as HTMLTextAreaElement;
    const prevState =
      pane === 'secondary' ? this.se.secondaryTextareaState : this.se.primaryTextareaState;
    const delta = extractTextareaInputDelta(prevState, el.value, inputEv.inputType, inputEv.data);
    // Restore synchronized mirrored textarea state immediately until backend frame returns.
    const curFrame = this.se.pointerSvc.frameForPane(pane);
    if (curFrame) {
      this.syncTextareaFromFrame(pane, curFrame);
    } else {
      el.value = '';
    }
    if (inputEv.inputType === 'insertFromPaste') return;
    if (this.se.vimEnabled() && this.keyEcho === 'any') return;
    // WKWebView / Safari fires a duplicate `input` event right after `compositionend` with identical data.
    if (delta.text) {
      const isCompositionEcho = delta.text === this.compositionEcho;
      this.compositionEcho = '';
      if (isCompositionEcho) return;
    }
    // A handled Enter or Tab has at most one echo, and it precedes any other input.
    const keyEcho = this.keyEcho;
    this.keyEcho = null;
    if (keyEcho === 'tab' && delta.text === '\t') return;
    if (delta.kind === 'lineBreak') {
      if (keyEcho === 'lineBreak') return;
      void this.se.viewportSyncSvc.enqueueEdit(async () => {
        await this.handleEnterKey(pane);
      });
      return;
    }
    if (delta.kind === 'deleteBackward') {
      void this.se.viewportSyncSvc.enqueueEdit(async () => {
        const id = this.se.pointerSvc.bufferIdForPane(pane);
        if (!id || !this.se.menusTabsSvc.guardWritable()) return;
        const f = await this.se.backend.deleteBackward(id, this.se.pointerSvc.viewIdForPane(pane));
        this.se.viewportSyncSvc.applyMutatedFrame(pane, id, f);
      });
      return;
    }
    if (delta.kind === 'deleteForward') {
      void this.se.viewportSyncSvc.enqueueEdit(async () => {
        const id = this.se.pointerSvc.bufferIdForPane(pane);
        if (!id || !this.se.menusTabsSvc.guardWritable()) return;
        const f = await this.se.backend.deleteForward(id, this.se.pointerSvc.viewIdForPane(pane));
        this.se.viewportSyncSvc.applyMutatedFrame(pane, id, f);
      });
      return;
    }
    if (delta.kind === 'insert' && delta.text) {
      void this.commitTextInput(delta.text, pane);
    }
  }

  onImePaste(event: ClipboardEvent, pane: EditorViewId = 'primary'): void {
    event.preventDefault();
    const clipText = event.clipboardData?.getData('text/plain') ?? '';
    if (clipText) {
      void this.se.viewportSyncSvc.enqueueEdit(async () => {
        const id = this.se.pointerSvc.bufferIdForPane(pane);
        if (!id || !this.se.menusTabsSvc.guardWritable()) return;
        const frame = await this.se.backend.pasteText(
          id,
          clipText,
          false,
          this.se.pointerSvc.viewIdForPane(pane),
        );
        this.se.viewportSyncSvc.applyMutatedFrame(pane, id, frame);
      });
    } else {
      void this.se.pointerSvc.pasteFromClipboard(pane);
    }
  }

  onImeCopy(event: ClipboardEvent, pane: EditorViewId = 'primary'): void {
    event.preventDefault();
    void this.se.pointerSvc.copySelection(pane);
  }

  onImeCut(event: ClipboardEvent, pane: EditorViewId = 'primary'): void {
    event.preventDefault();
    void this.se.pointerSvc.cutSelection(pane);
  }

  increaseFontSize(step = 1): number {
    const next = Math.max(9, Math.min(28, this.se.fontSize() + Math.abs(step)));
    this.se.fontSize.set(next);
    return next;
  }

  decreaseFontSize(step = 1): number {
    const next = Math.max(9, Math.min(28, this.se.fontSize() - Math.abs(step)));
    this.se.fontSize.set(next);
    return next;
  }

  resetFontSize(): number {
    this.se.fontSize.set(13);
    return 13;
  }

  isVimPassthroughEvent(event: KeyboardEvent): boolean {
    if (event.metaKey || event.altKey) {
      return true;
    }
    if (event.ctrlKey) {
      if (!this.se.vimUseCtrlKeys()) {
        return true;
      }
      const lowerKey = event.key.toLowerCase();
      const chord = event.shiftKey ? `ctrl+shift+${lowerKey}` : `ctrl+${lowerKey}`;
      const passthrough = this.se.vimPassthroughKeys();
      if (passthrough.some((p) => p.trim().toLowerCase().replace(/\s+/g, '') === chord)) {
        return true;
      }
      // Never intercept Ctrl+Shift+* IDE chords (e.g. Ctrl+Shift+F/R/V/C/W/M).
      if (event.shiftKey) {
        return true;
      }
      // Allow Ctrl+Space (completion) and standard non-Vim Ctrl chords to pass through.
      if (event.key === ' ') {
        return true;
      }
      const vimCtrlKeys = new Set(['r', 'v', 'd', 'u', 'f', 'b', 'a', 'x', '[', 'c', 'h', 'w']);
      if (!vimCtrlKeys.has(lowerKey)) {
        return true;
      }
    }
    return false;
  }

  async handleVimHostAction(bufferId: string, action: VimHostAction): Promise<void> {
    switch (action.kind) {
      case 'save':
        await this.se.buffersSvc.saveBufferById(bufferId);
        this.se.searchA11ySvc.announcePolite('File saved');
        break;
      case 'close':
        this.se.vimCloseRequested.emit('close');
        await this.se.buffersSvc.closeTab(bufferId);
        break;
      case 'saveAndClose':
        await this.se.buffersSvc.saveBufferById(bufferId);
        this.se.vimCloseRequested.emit('saveAndClose');
        await this.se.buffersSvc.closeTab(bufferId);
        break;
      case 'forceClose':
        this.se.vimCloseRequested.emit('forceClose');
        await this.se.buffersSvc.closeTab(bufferId, { force: true });
        break;
      case 'setLineNumbers':
        this.se.showLineNumbers.set(action.enabled);
        if (action.enabled) {
          this.se.lineNumberMode.set(action.relative ? 'relative' : 'absolute');
        }
        break;
      case 'setWordWrap':
        this.se.wordWrap.set(action.enabled);
        break;
      case 'setTabSize':
        await this.se.buffersSvc.setActiveTabSize(action.tabSize);
        break;
    }
  }

  computeOptimisticCaretPosition(
    frame: ViewportFrame,
    key: string,
  ): { readonly pos: EditorPosition; readonly virtualCol?: number | null } | null {
    const caret = frame.carets[0];
    if (
      !caret ||
      caret.anchor.line !== caret.head.line ||
      caret.anchor.column !== caret.head.column
    ) {
      return null;
    }
    const curLineIdx = frame.lines.findIndex((l) => l.lineNumber === caret.head.line);
    if (curLineIdx < 0) return null;
    const curLine = frame.lines[curLineIdx];
    if (!curLine) return null;
    // Defer to Rust on non-ASCII/surrogate/combining lines to avoid UTF-16 vs. scalar mismatch.
    const isPlainAscii = (s: string): boolean => /^[\x20-\x7E\t]*$/.test(s);
    if (!isPlainAscii(curLine.text)) return null;
    const rawLen = curLine.rawLength ?? curLine.text.length;
    const visStartCol = frame.firstCol + 1;
    const visEndCol = frame.firstCol + curLine.text.length + 1;

    if (key === 'ArrowLeft') {
      if (caret.head.column > 1 && caret.head.column - 1 >= visStartCol) {
        return { pos: { line: caret.head.line, column: caret.head.column - 1 }, virtualCol: null };
      }
      return null;
    }
    if (key === 'ArrowRight') {
      if (caret.head.column <= rawLen && caret.head.column + 1 <= visEndCol) {
        return { pos: { line: caret.head.line, column: caret.head.column + 1 }, virtualCol: null };
      }
      return null;
    }
    if (key === 'ArrowUp') {
      const prevLine = frame.lines[curLineIdx - 1];
      if (
        !prevLine ||
        prevLine.lineNumber !== caret.head.line - 1 ||
        !isPlainAscii(prevLine.text)
      ) {
        return null;
      }
      const prevLen = prevLine.rawLength ?? prevLine.text.length;
      const desiredCol = caret.virtualCol ?? caret.head.column;
      const targetCol = Math.min(desiredCol, prevLen + 1);
      if (targetCol < visStartCol || targetCol > frame.firstCol + prevLine.text.length + 1) {
        return null;
      }
      return { pos: { line: prevLine.lineNumber, column: targetCol }, virtualCol: desiredCol };
    }
    if (key === 'ArrowDown') {
      const nextLine = frame.lines[curLineIdx + 1];
      if (
        !nextLine ||
        nextLine.lineNumber !== caret.head.line + 1 ||
        !isPlainAscii(nextLine.text)
      ) {
        return null;
      }
      const nextLen = nextLine.rawLength ?? nextLine.text.length;
      const desiredCol = caret.virtualCol ?? caret.head.column;
      const targetCol = Math.min(desiredCol, nextLen + 1);
      if (targetCol < visStartCol || targetCol > frame.firstCol + nextLine.text.length + 1) {
        return null;
      }
      return { pos: { line: nextLine.lineNumber, column: targetCol }, virtualCol: desiredCol };
    }
    if (key === 'Home') {
      if (frame.firstCol !== 0) return null;
      const leadingWs = /^[\t ]*/.exec(curLine.text)?.[0].length ?? 0;
      const indentCol = leadingWs + 1;
      return {
        pos: {
          line: caret.head.line,
          column: caret.head.column === indentCol ? 1 : indentCol,
        },
        virtualCol: null,
      };
    }
    if (key === 'End') {
      if (rawLen <= frame.firstCol + curLine.text.length) {
        return { pos: { line: caret.head.line, column: rawLen + 1 }, virtualCol: null };
      }
      return null;
    }
    return null;
  }

  canCoalesceChar(text: string, pane: EditorViewId): boolean {
    if (text.length !== 1) return false;
    if (pane === 'primary') {
      if (
        this.se.completionOpen() ||
        this.se.activeSnippetSession() !== null ||
        this.se.linkedEditingRanges().length > 0
      ) {
        return false;
      }
    }
    // Keep auto-close partners, quotes, completion triggers, and control chars uncoalesced.
    return !/[()[\]{}"'`.:</@,\n\r\t]/.test(text);
  }

  drainCoalescedToEditChain(): void {
    const batch = this.se.pendingCoalescedInput;
    if (!batch) return;
    this.se.pendingCoalescedInput = null;
    this.se.pendingCoalescedScheduled = false;
    this.se.isDrainingCoalesced = true;
    try {
      void this.se.viewportSyncSvc.enqueueEdit(async () => {
        try {
          await this.executeTextInsert(batch.text, batch.pane, batch.bufferId);
        } finally {
          for (const resolve of batch.resolvers) {
            resolve();
          }
        }
      });
    } finally {
      this.se.isDrainingCoalesced = false;
    }
  }

  flushCoalescedInputNow(): Promise<void> {
    if (this.se.pendingCoalescedInput !== null) {
      this.drainCoalescedToEditChain();
    }
    return this.se.editChain;
  }

  commitTextInput(text: string, pane: EditorViewId = 'primary'): Promise<void> {
    const id = this.se.pointerSvc.bufferIdForPane(pane);
    if (!id || !this.se.menusTabsSvc.guardWritable()) {
      return Promise.resolve();
    }
    if (this.canCoalesceChar(text, pane)) {
      return new Promise<void>((resolve) => {
        if (
          this.se.pendingCoalescedInput &&
          this.se.pendingCoalescedInput.pane === pane &&
          this.se.pendingCoalescedInput.bufferId === id
        ) {
          this.se.pendingCoalescedInput.text += text;
          this.se.pendingCoalescedInput.resolvers.push(resolve);
          return;
        }
        if (this.se.pendingCoalescedInput) {
          this.drainCoalescedToEditChain();
        }
        this.se.pendingCoalescedInput = {
          pane,
          bufferId: id,
          text,
          resolvers: [resolve],
        };
        if (!this.se.pendingCoalescedScheduled) {
          this.se.pendingCoalescedScheduled = true;
          const scheduleFlush = (): void => {
            if (this.se.destroyed) {
              const dropped = this.se.pendingCoalescedInput;
              this.se.pendingCoalescedInput = null;
              this.se.pendingCoalescedScheduled = false;
              dropped?.resolvers.forEach((r) => r());
              return;
            }
            if (this.se.pendingCoalescedInput !== null) {
              this.drainCoalescedToEditChain();
            } else {
              this.se.pendingCoalescedScheduled = false;
            }
          };
          if (this.se.editInFlightCount > 0) {
            void this.se.editChain.finally(() => queueMicrotask(scheduleFlush));
          } else {
            queueMicrotask(scheduleFlush);
          }
        }
      });
    }
    return this.se.viewportSyncSvc.enqueueEdit(async () => {
      await this.executeTextInsert(text, pane, id);
    });
  }

  async executeTextInsert(
    text: string,
    pane: EditorViewId,
    expectedBufferId?: string,
  ): Promise<void> {
    const id = expectedBufferId ?? this.se.pointerSvc.bufferIdForPane(pane);
    if (
      !id ||
      this.se.pointerSvc.bufferIdForPane(pane) !== id ||
      !this.se.menusTabsSvc.guardWritable()
    )
      return;
    const viewId = this.se.pointerSvc.viewIdForPane(pane);
    if (pane === 'primary') {
      this.se.aiInlineSvc.resetHippieSession();
    }

    // Optional commitCharacters auto-accept (WebStorm setting, off by default)
    if (
      pane === 'primary' &&
      text.length === 1 &&
      this.se.completionOpen() &&
      this.se.insertSelectedOnCommitChars()
    ) {
      const active = this.se.completionItems()[this.se.completionIndex()];
      if (active?.commitCharacters?.includes(text)) {
        await this.se.completionSvc.acceptCompletion(active, 'insert');
        const afterCommit = await this.se.backend.insertWithAutoClose(id, text, viewId);
        this.se.viewportSyncSvc.applyMutatedFrame(pane, id, afterCommit);
        return;
      }
    }

    // Mirrored snippet tabstop editing (keeps subsequent tabstops shifted & mirrors `$1` live)
    if (pane === 'primary' && this.se.activeSnippetSession()) {
      const curSession = this.se.activeSnippetSession()!;
      const curFrame = this.se.primaryFrame();
      const primaryCaret = curFrame?.carets[0];
      if (curFrame && primaryCaret) {
        const fullText = await this.ensureIntelligenceText(true);
        const mirrored = editActiveTabstopMirrored(
          curSession,
          fullText,
          primaryCaret.anchor,
          primaryCaret.head,
          'insert',
          text,
        );
        if (mirrored) {
          const edited = this.se.backend.applyBatchEdits
            ? await this.se.backend.applyBatchEdits(id, mirrored.edits, mirrored.primaryIndex)
            : await this.se.backend.replaceRange(
                id,
                mirrored.edits[0]!.start,
                mirrored.edits[0]!.end,
                mirrored.edits[0]!.newText,
              );
          const positioned = await this.se.backend.setCaret(id, mirrored.nextCaret, viewId);
          this.se.activeSnippetSession.set(mirrored.nextSession);
          this.se.viewportSyncSvc.applyMutatedFrame(pane, id, positioned ?? edited);
          await this.se.buffersSvc.syncActiveBufferText();
          return;
        }
        this.se.completionSvc.dismissSnippetSession();
      }
    }

    if (pane === 'primary' && !this.se.activeSnippetSession()) {
      const linkedApplied = await this.se.intellisenseSvc.tryApplyLinkedEdit(
        id,
        'insert',
        text,
        viewId,
      );
      if (linkedApplied) {
        return;
      }
    }

    // Check for 0 ms client-side ghost continuation slicing before inserting text.
    const prevGhostCandidates =
      pane === 'primary' && this.se.render.activeGhostText() ? this.se.ghostCandidates() : [];
    const continuationCandidates =
      prevGhostCandidates.length > 0
        ? sliceInlineCandidatesOnTypedText(prevGhostCandidates, text)
        : [];

    const frame =
      text.length === 1 && text !== '\n'
        ? await this.se.backend.insertWithAutoClose(id, text, viewId)
        : await this.se.backend.insertText(id, text, viewId);
    this.se.viewportSyncSvc.applyMutatedFrame(pane, id, frame);

    if (pane === 'primary') {
      if (continuationCandidates.length > 0 && !this.se.completionOpen()) {
        this.se.aiInlineSvc.cancelPendingInlineCompletion();
        this.se.ghostCandidates.set(continuationCandidates);
        this.se.ghostCandidateIndex.set(0);
        this.se.ghostAnchorBufferId.set(id);
        this.se.ghostAnchorPosition.set({ line: frame.caret.line, column: frame.caret.column });
        this.se.ghostDismissed.set(false);
      } else {
        this.se.aiInlineSvc.clearGhostCompletion(false);
      }

      const lastChar = text.slice(-1);
      const isTriggerChar =
        text === '.' ||
        text === ':' ||
        text === '<' ||
        text === '/' ||
        (text === '@' &&
          (frame.language === 'typeScript' ||
            frame.language === 'javaScript' ||
            frame.language === 'java'));
      const isIdentifierChar = lastChar.length === 1 && /^[\p{L}\p{N}_$]$/u.test(lastChar);

      if (isTriggerChar) {
        this.se.aiInlineSvc.cancelAutoPopupTimer();
        if (text === '/') {
          // Path detection only reads the caret line, which the frame of this edit holds.
          const full =
            this.viewportIntelligenceText(frame) ?? (await this.ensureIntelligenceText(true));
          if (detectPathCompletionContext(full, frame.language, frame.caret)) {
            void this.se.completionSvc.triggerCompletions({
              triggerKind: 2,
              triggerCharacter: '/',
            });
          } else if (this.se.completionOpen()) {
            this.se.aiInlineSvc.closeCompletionPopup();
          }
        } else {
          void this.se.completionSvc.triggerCompletions({ triggerKind: 2, triggerCharacter: text });
        }
      } else if (isIdentifierChar && text.length <= 8 && !/\s/.test(text)) {
        if (this.se.completionOpen()) {
          this.se.completionSvc.refreshOpenCompletionAfterEdit(frame, false);
        } else if (
          this.se.autoPopupEnabled() &&
          !this.se.render.lspDisabledByProfile() &&
          !this.se.render.fullTextSyncDisabledByProfile() &&
          !this.se.completionSvc.isInsideCommentOrString(frame, frame.caret)
        ) {
          this.se.aiInlineSvc.cancelAutoPopupTimer();
          const delay = Math.max(0, Math.min(500, this.se.autoPopupDelayMs()));
          this.se.autoPopupTimer = setTimeout(() => {
            this.se.autoPopupTimer = null;
            if (!this.se.destroyed && !this.se.completionOpen()) {
              void this.se.completionSvc.triggerCompletions({ triggerKind: 1 });
            }
          }, delay);
        }
      } else if (text === '(' || text === ',') {
        if (this.se.completionOpen()) {
          this.se.aiInlineSvc.closeCompletionPopup();
        }
        if (this.se.showParameterInfoPopup() && !this.se.render.fullTextSyncDisabledByProfile()) {
          // Typed `(` / `,`: the call site is on the caret line, so the viewport is enough.
          const full =
            this.viewportIntelligenceText(frame) ?? (await this.ensureIntelligenceText(true));
          const filePath =
            this.se.render.activeBuffer()?.path ??
            this.se.render.activeBuffer()?.title ??
            undefined;
          const sig = await this.se.intelligence.provideSignatureHelp(
            full,
            frame.language,
            frame.caret,
            filePath,
          );
          this.se.signatureHelp.set(sig);
        }
      } else {
        this.se.aiInlineSvc.cancelAutoPopupTimer();
        if (this.se.completionOpen()) {
          this.se.aiInlineSvc.closeCompletionPopup();
        }
      }

      if (
        continuationCandidates.length === 0 &&
        !this.se.completionOpen() &&
        !this.se.activeSnippetSession()
      ) {
        this.se.aiInlineSvc.scheduleInlineCompletion();
      }
    }
  }

  /**
   * Full document for a one-off intelligence request (hover, code actions, rename, manual
   * completion). The text goes to the caller only: `activeBufferFullText` belongs to the mirror
   * that `maintainsFullTextMirror()` keeps in sync, and a one-off read left behind there would be
   * mistaken for that mirror and go stale with the next edit. Without `forceFresh` the previous
   * read is reused for as long as the buffer is still at the same revision.
   */
  async ensureIntelligenceText(forceFresh = false): Promise<string> {
    const id = this.se.activeBufferId();
    if (!id || this.se.render.fullTextSyncDisabledByProfile()) return '';
    const version = this.se.searchA11ySvc.getBufferVersion(id);
    const last = this.lastIntelligenceText;
    if (!forceFresh && last?.bufferId === id && last.version === version) {
      return last.text;
    }
    const text = await this.se.backend.getBufferText(id);
    this.lastIntelligenceText =
      this.se.searchA11ySvc.getBufferVersion(id) === version
        ? { bufferId: id, version, text }
        : null;
    return text;
  }

  /**
   * Line-aligned stand-in for the document, built from the current ViewportFrame, for requests
   * that a keystroke fires at a position inside the visible window (completion popups including
   * trigger characters, path detection, signature help, Emmet on Tab). Costs no IPC. `null` when
   * the frame cannot represent document lines (horizontal scroll, folded lines); callers then
   * fall back to `ensureIntelligenceText`.
   */
  viewportIntelligenceText(frame: ViewportFrame): string | null {
    if (
      frame.firstCol !== 0 ||
      (frame.foldedLineStarts?.length ?? 0) > 0 ||
      frame.lines.length === 0
    ) {
      return null;
    }
    return (
      '\n'.repeat(Math.max(0, frame.firstLine - 1)) + frame.lines.map((l) => l.text).join('\n')
    );
  }

  scheduleMetadataRefresh(): void {
    if (this.se.metadataRefreshTimer !== null) {
      clearTimeout(this.se.metadataRefreshTimer);
    }
    this.se.metadataRefreshTimer = setTimeout(() => {
      this.se.metadataRefreshTimer = null;
      if (!this.se.destroyed) {
        void this.se.viewportSyncSvc.refreshDeferredMetadata();
      }
    }, 180);
  }
}
