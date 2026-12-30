import { Injectable, input } from '@angular/core';
import { EditorPosition, EditorViewId, ViewportFrame } from '../editor-backend.models';
import { ClipboardHistoryEntry } from '../editor-clipboard.service';
import { compareEditorPos, findWordBoundsAt, isPositionInsideSelection } from '../editor-hit-test';
import { isPositionInRange } from '../snippet-session.helper';
import { RenderedLine } from '../editor-render.helper';
import { wrappedOffsetToColumn } from '../editor-wrap-layout';
import { SuperEditorHost } from './editor-host.token';
import { EditorSelectionQueue } from './editor-selection-queue';

@Injectable()
export class EditorPointerService {
  private se!: SuperEditorHost;
  /** True while a pointerdown that just focused a blurred textarea has not completed yet. */
  private focusedByPointerDown = false;
  private readonly selectionQueue = new EditorSelectionQueue();

  attach(host: SuperEditorHost): void {
    this.se = host;
  }

  /** Runs `request` after the selection changes sent before it and shows the resulting frame. */
  private requestSelection(
    pane: EditorViewId,
    bufferId: string,
    request: (backend: SuperEditorHost['backend']) => Promise<ViewportFrame>,
    mode: 'replace' | 'append' = 'replace',
  ): void {
    this.selectionQueue[mode](`${pane}:${bufferId}`, async () =>
      this.setFrameForPane(pane, await request(this.se.backend)),
    );
  }

  private isImeFocused(pane: EditorViewId): boolean {
    if (typeof document === 'undefined') return false;
    const el =
      pane === 'secondary'
        ? this.se.secondaryImeInput()?.nativeElement
        : this.se.imeInput()?.nativeElement;
    return !!el && document.activeElement === el;
  }

  private focusImeFromPointerDown(pane: EditorViewId): void {
    if (this.isImeFocused(pane)) {
      this.se.imeInputSvc.clearFocusEcho();
      this.focusImeInput(pane);
      return;
    }
    this.focusedByPointerDown = true;
    this.focusImeInput(pane);
  }

  bufferIdForPane(pane: EditorViewId): string | null {
    return pane === 'secondary'
      ? (this.se.secondaryBufferId() ?? this.se.activeBufferId())
      : this.se.activeBufferId();
  }

  viewIdForPane(pane: EditorViewId): EditorViewId {
    if (pane === 'secondary' && this.bufferIdForPane('secondary') === this.se.activeBufferId()) {
      return 'secondary';
    }
    return 'primary';
  }

  frameForPane(pane: EditorViewId): ViewportFrame | null {
    return pane === 'secondary' ? this.se.secondaryFrame() : this.se.primaryFrame();
  }

  setFrameForPane(pane: EditorViewId, frame: ViewportFrame): void {
    if (pane === 'secondary') {
      this.se.secondaryFrame.set(frame);
      if (frame.viewportBrackets !== undefined) {
        this.se.secondaryBracketSpans.set(frame.viewportBrackets);
      }
      this.se.secondaryMatchingBracket.set(frame.matchingBracket ?? null);
    } else {
      this.se.primaryFrame.set(frame);
      if (frame.viewportBrackets !== undefined) {
        this.se.primaryBracketSpans.set(frame.viewportBrackets);
      }
      this.se.primaryMatchingBracket.set(frame.matchingBracket ?? null);
      if (frame.vimState) {
        this.se.vimStatus.set(frame.vimState);
      }
    }
    this.se.imeInputSvc.syncTextareaFromFrame(pane, frame);
  }

  async copySelection(pane: EditorViewId = this.se.activePane()): Promise<void> {
    const id = this.bufferIdForPane(pane);
    if (!id) return;
    const payload = await this.se.backend.getSelectedText(id, this.viewIdForPane(pane));
    if (payload.text) {
      await this.se.clipboard.copyText(payload.text, payload.wholeLine);
    }
  }

  async cutSelection(pane: EditorViewId = this.se.activePane()): Promise<void> {
    await this.se.viewportSyncSvc.enqueueEdit(async () => {
      const id = this.bufferIdForPane(pane);
      if (!id || !this.se.menusTabsSvc.guardWritable()) return;
      const res = await this.se.backend.cutSelection(id, this.viewIdForPane(pane));
      if (res.text) {
        await this.se.clipboard.copyText(res.text, res.wholeLine);
      }
      this.se.viewportSyncSvc.applyMutatedFrame(pane, id, res.frame);
    });
  }

  async pasteFromClipboard(pane: EditorViewId = this.se.activePane()): Promise<void> {
    await this.se.viewportSyncSvc.enqueueEdit(async () => {
      const id = this.bufferIdForPane(pane);
      if (!id || !this.se.menusTabsSvc.guardWritable()) return;
      const { text, wholeLine } = await this.se.clipboard.readText();
      if (!text) return;
      const frame = await this.se.backend.pasteText(id, text, wholeLine, this.viewIdForPane(pane));
      this.se.viewportSyncSvc.applyMutatedFrame(pane, id, frame);
    });
  }

  async pasteFromHistory(entry: ClipboardHistoryEntry): Promise<void> {
    this.se.clipboardHistoryOpen.set(false);
    const pane = this.se.activePane();
    await this.se.viewportSyncSvc.enqueueEdit(async () => {
      const id = this.bufferIdForPane(pane);
      if (!id || !this.se.menusTabsSvc.guardWritable()) return;
      const frame = await this.se.backend.pasteText(
        id,
        entry.text,
        entry.wholeLine,
        this.viewIdForPane(pane),
      );
      this.se.viewportSyncSvc.applyMutatedFrame(pane, id, frame);
    });
    this.focusImeInput(pane);
  }

  focusImeInput(pane: EditorViewId = 'primary'): void {
    this.se.activePane.set(pane);
    const el =
      pane === 'secondary'
        ? this.se.secondaryImeInput()?.nativeElement
        : this.se.imeInput()?.nativeElement;
    if (!el) return;
    if (typeof document === 'undefined' || document.activeElement !== el) {
      try {
        el.focus({ preventScroll: true });
      } catch {
        el.focus();
      }
    }
    if (typeof document !== 'undefined' && document.activeElement === el) {
      if (pane === 'secondary') {
        this.se.secondaryFocused.set(true);
      } else {
        this.se.editorFocused.set(true);
      }
    }
  }

  onImeFocus(pane: EditorViewId = 'primary'): void {
    this.se.activePane.set(pane);
    if (pane === 'secondary') {
      this.se.secondaryFocused.set(true);
    } else {
      this.se.editorFocused.set(true);
    }
    // `onImeBlur` emptied the mirror textarea; refill it from the current frame so the DOM
    // selection matches the editor selection again (focus returning from a dialog must not
    // move the caret on any engine).
    this.se.imeInputSvc.restoreAfterFocus(pane, this.frameForPane(pane));
  }

  onImeBlur(pane: EditorViewId = 'primary'): void {
    this.focusedByPointerDown = false;
    if (pane === 'secondary') {
      this.se.secondaryFocused.set(false);
    } else {
      this.se.editorFocused.set(false);
      this.se.navModifierActive.set(false);
      this.se.aiInlineSvc.cancelPendingInlineCompletion();
    }
    this.se.isComposing.set(false);
    const el =
      pane === 'secondary'
        ? this.se.secondaryImeInput()?.nativeElement
        : this.se.imeInput()?.nativeElement;
    if (el && el.value) {
      el.value = '';
    }
  }

  isInteractiveTarget(target: EventTarget | null): boolean {
    if (!(target instanceof Element)) return false;
    return Boolean(target.closest('button, input, textarea, select, a, [contenteditable="true"]'));
  }

  captureViewportPointer(pane: EditorViewId, pointerId: number): void {
    const vp =
      pane === 'secondary'
        ? this.se.secondaryViewport()?.nativeElement
        : this.se.primaryViewport()?.nativeElement;
    if (vp && typeof vp.setPointerCapture === 'function') {
      try {
        vp.setPointerCapture(pointerId);
      } catch {
        // Ignore in synthetic jsdom tests without active pointer id.
      }
    }
  }

  onViewportMouseDown(event: MouseEvent, pane: EditorViewId = 'primary'): void {
    const isCtrlNav =
      pane === 'primary' &&
      event.ctrlKey &&
      !event.metaKey &&
      !event.altKey &&
      !event.shiftKey &&
      (event.button === 0 || event.button === 2);
    if (event.button !== 0 && event.button !== 1 && !isCtrlNav) return;
    if (this.isInteractiveTarget(event.target)) return;
    event.preventDefault();
    if (!this.focusedByPointerDown && this.isImeFocused(pane)) {
      this.se.imeInputSvc.clearFocusEcho();
    }
    this.focusImeInput(pane);
  }

  onViewportClick(event: MouseEvent, pane: EditorViewId = 'primary'): void {
    if (event.button !== 0) return;
    if (this.isInteractiveTarget(event.target)) return;
    this.focusedByPointerDown = false;
    this.se.imeInputSvc.clearFocusEcho();
    this.focusImeInput(pane);
  }

  onViewportPointerDown(event: PointerEvent, pane: EditorViewId = 'primary'): void {
    if (event.button !== 0 && event.button !== 1) return;
    if (this.isInteractiveTarget(event.target)) return;
    this.focusImeFromPointerDown(pane);
    this.clearHoverTimer();
    const target = event.target instanceof Element ? event.target : null;
    if (target && !target.closest('.se-row, .se-codelens-row, .ov-peek, .se-hunk-peek')) {
      const id = this.bufferIdForPane(pane);
      const lines =
        pane === 'secondary' ? this.se.render.secondaryLines() : this.se.render.primaryLines();
      const last = lines[lines.length - 1];
      if (id && last) {
        const endPos: EditorPosition = { line: last.lineNumber, column: last.rawLength + 1 };
        const viewId = this.viewIdForPane(pane);
        this.requestSelection(pane, id, (backend) => backend.setCaret(id, endPos, viewId));
      }
    }
  }

  onGutterPointerDown(
    event: PointerEvent,
    line: RenderedLine,
    pane: EditorViewId = 'primary',
  ): void {
    event.stopPropagation();
    const target = event.target as HTMLElement;
    if (target.closest('button')) return;
    if (pane === 'primary' && (event.altKey || event.metaKey)) {
      const hadBp = this.se.breakpoints().some((b) => b.lineNumber === line.lineNumber);
      this.se.breakpointToggled.emit(line.lineNumber);
      this.se.searchA11ySvc.announcePolite(
        hadBp
          ? `Breakpoint removed on line ${line.lineNumber}`
          : `Breakpoint set on line ${line.lineNumber}`,
      );
      return;
    }
    this.focusImeFromPointerDown(pane);
    const id = this.bufferIdForPane(pane);
    if (!id) return;
    this.captureViewportPointer(pane, event.pointerId);
    const lineStart: EditorPosition = { line: line.lineNumber, column: 1 };
    const lineEnd: EditorPosition = { line: line.lineNumber, column: line.rawLength + 1 };
    this.se.dragMode = 'line';
    this.se.dragPane = pane;
    this.se.dragAnchor = lineStart;
    const viewId = this.viewIdForPane(pane);
    this.requestSelection(pane, id, (backend) =>
      backend.setSelection(id, lineStart, lineEnd, viewId),
    );
  }

  onCodeLinePointerDown(
    event: PointerEvent,
    line: RenderedLine,
    pane: EditorViewId = 'primary',
  ): void {
    const isCtrlNavClick =
      pane === 'primary' &&
      event.ctrlKey &&
      !event.metaKey &&
      !event.altKey &&
      !event.shiftKey &&
      (event.button === 0 || event.button === 2);
    if (event.button !== 0 && event.button !== 1 && !isCtrlNavClick) return;
    event.stopPropagation();
    this.focusImeFromPointerDown(pane);
    this.clearHoverTimer();
    this.se.completionOpen.set(false);
    this.se.codeActionsOpen.set(false);
    this.se.hoverCard.set(null);

    const id = this.bufferIdForPane(pane);
    const frame = this.frameForPane(pane);
    if (!id || !frame) return;
    const viewId = this.viewIdForPane(pane);
    const pos = this.hitTestCodeLine(event, line, pane);
    if (pane === 'primary') {
      const session = this.se.activeSnippetSession();
      if (session && !isPositionInRange(pos, session.bounds)) {
        this.se.completionSvc.dismissSnippetSession();
      }
    }

    // Cmd/Ctrl+Click -> Document Link or Go to Definition
    if (
      pane === 'primary' &&
      (event.metaKey || event.ctrlKey) &&
      !event.altKey &&
      !event.shiftKey
    ) {
      event.preventDefault();
      if (event.ctrlKey && !event.metaKey) {
        this.se.suppressCtrlContextMenuUntilMs = Date.now() + 500;
      }
      const clickedLink = this.se.intellisenseSvc.findDocumentLinkAt(pos);
      if (clickedLink) {
        this.se.documentLinkActivated.emit(clickedLink);
        return;
      }
      this.selectionQueue.replace(`${pane}:${id}`, async () => {
        this.setFrameForPane(pane, await this.se.backend.setCaret(id, pos, viewId));
        void this.se.intellisenseSvc.goToDefinition('definition', pos);
      });
      return;
    }

    // Track multi-click streak (double=word, triple=line, quad=all)
    const now = Date.now();
    if (now - this.se.lastClickTimeMs < 420 && this.se.lastClickLine === line.lineNumber) {
      this.se.clickStreak += 1;
    } else {
      this.se.clickStreak = 1;
    }
    this.se.lastClickTimeMs = now;
    this.se.lastClickLine = line.lineNumber;

    // Capture pointer on viewport BEFORE returning for ALL drag modes (word, line, char, block, moveText)
    this.captureViewportPointer(pane, event.pointerId);
    this.se.dragPane = pane;

    if (this.se.clickStreak >= 4) {
      this.se.dragMode = 'none';
      void this.se.buffersSvc.executeOperation('selectAll', pane);
      return;
    }
    if (this.se.clickStreak === 3) {
      this.se.dragMode = 'line';
      this.se.dragAnchor = { line: line.lineNumber, column: 1 };
      this.requestSelection(pane, id, (backend) =>
        backend.setSelection(
          id,
          { line: line.lineNumber, column: 1 },
          { line: line.lineNumber, column: line.rawLength + 1 },
          viewId,
        ),
      );
      return;
    }
    if (this.se.clickStreak === 2) {
      const bounds = findWordBoundsAt(line.rawText, pos.column - frame.firstCol);
      const anchor: EditorPosition = {
        line: line.lineNumber,
        column: bounds.startCol + frame.firstCol,
      };
      const head: EditorPosition = {
        line: line.lineNumber,
        column: bounds.endCol + frame.firstCol,
      };
      this.se.dragMode = 'word';
      this.se.dragAnchor = anchor;
      this.requestSelection(pane, id, (backend) => backend.setSelection(id, anchor, head, viewId));
      return;
    }

    // Alt+Shift+Drag or Middle-Button Drag -> Column / Block Selection
    if ((event.altKey && event.shiftKey) || event.button === 1) {
      this.se.dragMode = 'block';
      this.se.dragAnchor = pos;
      this.requestSelection(pane, id, (backend) => backend.setBlockSelection(id, pos, pos, viewId));
      return;
    }

    // Alt+Click -> Add / Toggle Multi-Caret at exact clicked column
    if (event.altKey) {
      this.se.dragMode = 'none';
      this.requestSelection(pane, id, (backend) => backend.toggleCaret(id, pos, viewId), 'append');
      return;
    }

    // Shift+Click -> Extend selection from existing anchor
    if (event.shiftKey) {
      const anchor = frame.carets[0]?.anchor ?? frame.caret;
      this.se.dragMode = 'char';
      this.se.dragAnchor = anchor;
      this.requestSelection(pane, id, (backend) => backend.setSelection(id, anchor, pos, viewId));
      return;
    }

    // Clicking inside an existing selection starts Drag-and-Drop of selected text
    if (this.se.dragAndDropCode() && isPositionInsideSelection(pos, frame.carets)) {
      this.se.dragMode = 'moveText';
      this.se.dragAnchor = pos;
      this.se.dragCopyOnly = event.altKey || event.ctrlKey;
      return;
    }

    // Standard single click + potential drag selection
    this.se.dragMode = 'char';
    this.se.dragAnchor = pos;
    this.requestSelection(pane, id, (backend) => backend.setCaret(id, pos, viewId));
  }

  onViewportPointerMove(event: PointerEvent, pane: EditorViewId = 'primary'): void {
    if (pane === 'primary') {
      const navMod = (event.metaKey || event.ctrlKey) && !event.altKey && !event.shiftKey;
      if (this.se.navModifierActive() !== navMod) {
        this.se.navModifierActive.set(navMod);
      }
    }
    if (this.se.dragMode === 'none' || !this.se.dragAnchor) {
      if (pane === 'primary' && event.buttons === 0) {
        this.scheduleMouseHover(event);
      }
      return;
    }
    if (event.buttons === 0) {
      this.se.dragMode = 'none';
      this.stopDragAutoScroll();
      return;
    }

    this.se.latestDragPointerEvent = { event, pane: this.se.dragPane };
    this.updateDragEdgeAutoScroll(event, this.se.dragPane);

    if (typeof requestAnimationFrame !== 'function') {
      this.flushDragPointerMove();
      return;
    }
    if (this.se.pendingPointerMoveFrame === null) {
      this.se.pendingPointerMoveFrame = requestAnimationFrame(() => {
        this.se.pendingPointerMoveFrame = null;
        this.flushDragPointerMove();
      });
    }
  }

  flushDragPointerMove(): void {
    const latest = this.se.latestDragPointerEvent;
    if (!latest || this.se.dragMode === 'none' || !this.se.dragAnchor) return;
    const { event, pane } = latest;
    // Read now: the request may run after `pointerup` has cleared the drag state.
    const anchor = this.se.dragAnchor;
    const id = this.bufferIdForPane(pane);
    const frame = this.frameForPane(pane);
    if (!id || !frame) return;
    const viewId = this.viewIdForPane(pane);

    const pos = this.hitTestViewport(event, pane);
    if (!pos) return;
    const lines =
      pane === 'secondary' ? this.se.render.secondaryLines() : this.se.render.primaryLines();

    if (this.se.dragMode === 'char') {
      this.requestSelection(pane, id, (backend) => backend.setSelection(id, anchor, pos, viewId));
    } else if (this.se.dragMode === 'block') {
      this.requestSelection(pane, id, (backend) =>
        backend.setBlockSelection(id, anchor, pos, viewId),
      );
    } else if (this.se.dragMode === 'line') {
      const lineObj = lines.find((l) => l.lineNumber === pos.line);
      const endCol = (lineObj?.rawLength ?? 0) + frame.firstCol + 1;
      const head: EditorPosition =
        pos.line >= anchor.line
          ? { line: pos.line, column: endCol }
          : { line: pos.line, column: 1 };
      this.requestSelection(pane, id, (backend) => backend.setSelection(id, anchor, head, viewId));
    } else if (this.se.dragMode === 'word') {
      const lineObj = lines.find((l) => l.lineNumber === pos.line);
      const bounds = findWordBoundsAt(lineObj?.rawText ?? '', pos.column - frame.firstCol);
      const headCol =
        compareEditorPos(pos, anchor) >= 0
          ? bounds.endCol + frame.firstCol
          : bounds.startCol + frame.firstCol;
      this.requestSelection(pane, id, (backend) =>
        backend.setSelection(id, anchor, { line: pos.line, column: headCol }, viewId),
      );
    }
  }

  updateDragEdgeAutoScroll(event: PointerEvent, pane: EditorViewId): void {
    const vp =
      pane === 'secondary'
        ? this.se.secondaryViewport()?.nativeElement
        : this.se.primaryViewport()?.nativeElement;
    if (!vp) {
      this.stopDragAutoScroll();
      return;
    }
    const rect = vp.getBoundingClientRect();
    const edgePx = 22;
    const dy =
      event.clientY < rect.top + edgePx ? -2 : event.clientY > rect.bottom - edgePx ? 2 : 0;
    const dx =
      !this.se.render.effectiveWordWrap() &&
      event.clientX < rect.left + this.se.gutterWidthPx() + 16
        ? -4
        : !this.se.render.effectiveWordWrap() && event.clientX > rect.right - edgePx
          ? 4
          : 0;
    if (dy === 0 && dx === 0) {
      this.stopDragAutoScroll();
      return;
    }
    if (this.se.dragAutoScrollTimer !== null) return;
    this.se.dragAutoScrollTimer = setInterval(() => {
      if (this.se.dragMode === 'none' || !this.se.latestDragPointerEvent) {
        this.stopDragAutoScroll();
        return;
      }
      const ev = this.se.latestDragPointerEvent.event;
      const curRect = vp.getBoundingClientRect();
      const stepY =
        ev.clientY < curRect.top + edgePx ? -2 : ev.clientY > curRect.bottom - edgePx ? 2 : 0;
      const stepX =
        !this.se.render.effectiveWordWrap() &&
        ev.clientX < curRect.left + this.se.gutterWidthPx() + 16
          ? -4
          : !this.se.render.effectiveWordWrap() && ev.clientX > curRect.right - edgePx
            ? 4
            : 0;
      if (stepY === 0 && stepX === 0) {
        this.stopDragAutoScroll();
        return;
      }
      if (stepY !== 0) {
        const maxFirst = this.se.scrollRange.maxFirstLine(pane);
        const curLine =
          pane === 'secondary' ? this.se.secondaryFirstLine() : this.se.primaryFirstLine();
        const nextLine = Math.max(1, Math.min(maxFirst, curLine + stepY));
        if (nextLine !== curLine) {
          if (pane === 'secondary') {
            this.se.secondaryFirstLine.set(nextLine);
            void this.se.viewportSyncSvc
              .refreshSecondaryFrame()
              .then(() => this.flushDragPointerMove());
          } else {
            this.se.primaryFirstLine.set(nextLine);
            void this.se.buffersSvc.refreshPrimaryFrame().then(() => this.flushDragPointerMove());
          }
        }
      }
      if (stepX !== 0) {
        this.scrollHorizontalBy(pane, stepX);
        this.flushDragPointerMove();
      }
    }, 55);
  }

  stopDragAutoScroll(): void {
    if (this.se.dragAutoScrollTimer !== null) {
      clearInterval(this.se.dragAutoScrollTimer);
      this.se.dragAutoScrollTimer = null;
    }
  }

  onViewportPointerLeave(): void {
    this.clearHoverTimer();
    this.se.navModifierActive.set(false);
  }

  clearHoverTimer(): void {
    if (this.se.hoverTimer !== null) {
      clearTimeout(this.se.hoverTimer);
      this.se.hoverTimer = null;
    }
  }

  scheduleMouseHover(event: PointerEvent): void {
    this.clearHoverTimer();
    if (this.se.largeFileMode() || this.se.completionOpen() || this.se.inlineRenameOpen()) return;
    const target = event.target instanceof Element ? event.target : null;
    const codeLineEl = target?.closest<HTMLElement>('.se-code-line[data-line]');
    if (!codeLineEl) return;
    const vp = this.se.primaryViewport()?.nativeElement;
    if (!vp) return;
    const vpRect = vp.getBoundingClientRect();
    const anchorLeft = Math.max(8, Math.round(event.clientX - vpRect.left));
    const anchorTop = Math.max(4, Math.round(event.clientY - vpRect.top));
    const pos = this.hitTestViewport(event, 'primary');
    if (!pos) return;

    this.se.hoverTimer = setTimeout(() => {
      this.se.hoverTimer = null;
      const frame = this.se.primaryFrame();
      if (!frame || this.se.destroyed) return;
      void this.se.imeInputSvc.ensureIntelligenceText().then(async (text) => {
        if (!text || this.se.destroyed) return;
        const filePath =
          this.se.render.activeBuffer()?.path ?? this.se.render.activeBuffer()?.title ?? undefined;
        const card = await this.se.intelligence.provideHover(text, frame.language, pos, filePath);
        if (card) {
          this.se.hoverAnchorLeftPx.set(anchorLeft);
          this.se.hoverAnchorTopPx.set(anchorTop);
          this.se.hoverCard.set(card);
        }
      });
    }, 350);
  }

  onViewportPointerUp(event: PointerEvent, pane: EditorViewId = 'primary'): void {
    if (this.focusedByPointerDown) {
      this.focusedByPointerDown = false;
      this.se.imeInputSvc.clearFocusEcho();
    }
    const prevMode = this.se.dragMode;
    const prevAnchor = this.se.dragAnchor;
    const activeDragPane = this.se.dragPane;
    this.se.dragMode = 'none';
    this.se.dragAnchor = null;
    this.se.latestDragPointerEvent = null;
    this.stopDragAutoScroll();

    const vp =
      pane === 'secondary'
        ? this.se.secondaryViewport()?.nativeElement
        : this.se.primaryViewport()?.nativeElement;
    if (vp && typeof vp.releasePointerCapture === 'function') {
      try {
        vp.releasePointerCapture(event.pointerId);
      } catch {
        // Ignore if not captured.
      }
    }

    if (event.type !== 'pointercancel' && prevMode === 'moveText' && prevAnchor) {
      const id = this.bufferIdForPane(activeDragPane);
      const target = this.hitTestViewport(event, activeDragPane);
      if (id && target) {
        const viewId = this.viewIdForPane(activeDragPane);
        if (target.line === prevAnchor.line && target.column === prevAnchor.column) {
          this.requestSelection(activeDragPane, id, (backend) =>
            backend.setCaret(id, target, viewId),
          );
        } else if (this.se.menusTabsSvc.guardWritable()) {
          void this.se.viewportSyncSvc.enqueueEdit(async () => {
            const f = await this.se.backend.moveSelectedText(
              id,
              target,
              this.se.dragCopyOnly || event.altKey,
              viewId,
            );
            this.se.viewportSyncSvc.applyMutatedFrame(activeDragPane, id, f);
          });
        }
      }
    }
  }

  onVScrollPointerDown(event: PointerEvent, pane: EditorViewId = 'primary'): void {
    const el = event.currentTarget as HTMLElement;
    if (typeof el.setPointerCapture === 'function') {
      try {
        el.setPointerCapture(event.pointerId);
      } catch {
        // Ignore in tests.
      }
    }
    this.se.dragMode = 'vscroll';
    this.se.dragPane = pane;
    this.scrollFromVBar(event, pane);
  }

  onVScrollPointerMove(event: PointerEvent, pane: EditorViewId = 'primary'): void {
    if (this.se.dragMode !== 'vscroll') return;
    this.scrollFromVBar(event, pane);
  }

  onVScrollPointerUp(event: PointerEvent): void {
    if (this.se.dragMode !== 'vscroll') return;
    this.se.dragMode = 'none';
    const el = event.currentTarget as HTMLElement;
    if (typeof el.releasePointerCapture === 'function') {
      try {
        el.releasePointerCapture(event.pointerId);
      } catch {
        // Ignore.
      }
    }
  }

  scrollFromVBar(event: PointerEvent, pane: EditorViewId): void {
    const el = event.currentTarget as HTMLElement;
    const rect = el.getBoundingClientRect();
    if (rect.height <= 0) return;
    const ratio = Math.max(0, Math.min(1, (event.clientY - rect.top) / rect.height));
    const maxFirst = this.se.scrollRange.maxFirstLine(pane);
    const target = Math.max(1, Math.min(maxFirst, Math.round(ratio * (maxFirst - 1)) + 1));
    if (pane === 'secondary') {
      if (target !== this.se.secondaryFirstLine()) {
        this.se.secondaryFirstLine.set(target);
        void this.se.viewportSyncSvc.refreshSecondaryFrame();
      }
    } else {
      void this.se.buffersSvc.scrollPrimaryToLine(target);
    }
  }

  onHScrollPointerDown(event: PointerEvent, pane: EditorViewId = 'primary'): void {
    const el = event.currentTarget as HTMLElement;
    if (typeof el.setPointerCapture === 'function') {
      try {
        el.setPointerCapture(event.pointerId);
      } catch {
        // Ignore in tests.
      }
    }
    this.se.dragMode = 'hscroll';
    this.se.dragPane = pane;
    this.scrollFromHBar(event, pane);
  }

  onHScrollPointerMove(event: PointerEvent, pane: EditorViewId = 'primary'): void {
    if (this.se.dragMode !== 'hscroll') return;
    this.scrollFromHBar(event, pane);
  }

  onHScrollPointerUp(event: PointerEvent): void {
    if (this.se.dragMode !== 'hscroll') return;
    this.se.dragMode = 'none';
    const el = event.currentTarget as HTMLElement;
    if (typeof el.releasePointerCapture === 'function') {
      try {
        el.releasePointerCapture(event.pointerId);
      } catch {
        // Ignore.
      }
    }
  }

  scrollFromHBar(event: PointerEvent, pane: EditorViewId): void {
    const el = event.currentTarget as HTMLElement;
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0) return;
    const ratio = Math.max(0, Math.min(1, (event.clientX - rect.left) / rect.width));
    const maxFirst =
      pane === 'secondary'
        ? this.se.render.secondaryMaxFirstCol()
        : this.se.render.primaryMaxFirstCol();
    const targetCol = Math.max(0, Math.min(maxFirst, Math.round(ratio * maxFirst)));
    this.setHorizontalScroll(pane, targetCol);
  }

  setHorizontalScroll(pane: EditorViewId, col: number): void {
    const maxFirst =
      pane === 'secondary'
        ? this.se.render.secondaryMaxFirstCol()
        : this.se.render.primaryMaxFirstCol();
    const clamped = Math.max(0, Math.min(maxFirst, col));
    if (pane === 'secondary') {
      if (clamped !== this.se.secondaryFirstCol()) {
        this.se.secondaryFirstCol.set(clamped);
        void this.se.viewportSyncSvc.refreshSecondaryFrame();
      }
    } else if (clamped !== this.se.primaryFirstCol()) {
      this.se.primaryFirstCol.set(clamped);
      void this.se.buffersSvc.refreshPrimaryFrame();
    }
  }

  scrollHorizontalBy(pane: EditorViewId, deltaCols: number): void {
    const current = pane === 'secondary' ? this.se.secondaryFirstCol() : this.se.primaryFirstCol();
    this.setHorizontalScroll(pane, current + deltaCols);
  }

  onViewportWheel(event: WheelEvent, pane: 'primary' | 'secondary'): void {
    if (event.metaKey || event.ctrlKey) {
      if (!this.se.mouseWheelZoom()) {
        return;
      }
      event.preventDefault();
      if (event.deltaY < 0) {
        this.se.imeInputSvc.increaseFontSize();
      } else {
        this.se.imeInputSvc.decreaseFontSize();
      }
      return;
    }

    if (event.shiftKey || Math.abs(event.deltaX) > Math.abs(event.deltaY)) {
      if (this.se.render.effectiveWordWrap()) return;
      const colDelta = (event.deltaX || event.deltaY) > 0 ? 4 : -4;
      this.scrollHorizontalBy(pane, colDelta);
      return;
    }

    const lineStep = event.deltaY > 0 ? 3 : event.deltaY < 0 ? -3 : 0;
    if (lineStep === 0) return;
    const frame = pane === 'primary' ? this.se.primaryFrame() : this.se.secondaryFrame();
    if (!frame) return;
    const maxFirst = this.se.scrollRange.maxFirstLine(pane);
    const cur = pane === 'primary' ? this.se.primaryFirstLine() : this.se.secondaryFirstLine();
    const nextFirst = Math.max(1, Math.min(maxFirst, cur + lineStep));
    if (nextFirst === cur) return;
    if (pane === 'primary') {
      this.se.menusTabsSvc.pauseFollowIfActive();
      this.se.primaryFirstLine.set(nextFirst);
      void this.se.buffersSvc.refreshPrimaryFrame();
    } else {
      this.se.secondaryFirstLine.set(nextFirst);
      void this.se.viewportSyncSvc.refreshSecondaryFrame();
    }
  }

  onRunScript(event: MouseEvent, scriptName: string): void {
    event.stopPropagation();
    this.se.runScript.emit(scriptName);
  }

  onDebugScript(event: MouseEvent, scriptName: string): void {
    event.stopPropagation();
    this.se.debugScript.emit(scriptName);
  }

  onRunTest(
    event: MouseEvent,
    testName: string,
    line: number,
    testId?: string,
    framework?: string,
  ): void {
    event.stopPropagation();
    const filePath = this.se.render.activeBuffer()?.path ?? '';
    if (filePath) {
      this.se.runTest.emit({ filePath, line, testName, testId, framework });
    }
  }

  onDebugTest(event: MouseEvent, testName: string, line: number, framework?: string): void {
    event.stopPropagation();
    const filePath = this.se.render.activeBuffer()?.path ?? '';
    if (filePath) {
      this.se.debugTest.emit({ filePath, line, testName, framework });
    }
  }

  hitTestCodeLine(
    event: MouseEvent,
    line: RenderedLine,
    pane: EditorViewId = 'primary',
  ): EditorPosition {
    const frame = this.frameForPane(pane);
    const target = event.currentTarget as HTMLElement | null;
    const rect = target?.getBoundingClientRect();
    const paddingLeft = 12;
    const offsetX = rect ? Math.max(0, event.clientX - rect.left - paddingLeft) : 0;
    const offsetY = rect ? Math.max(0, event.clientY - rect.top) : 0;
    const wrapCols =
      pane === 'secondary'
        ? this.se.render.secondaryVisibleCols()
        : this.se.render.primaryVisibleCols();
    const col = wrappedOffsetToColumn(
      offsetX,
      offsetY,
      line.rawText,
      frame?.firstCol ?? 0,
      this.se.render.effectiveWordWrap(),
      wrapCols,
      this.se.render.charWidthPx(),
      this.se.render.lineHeightPx(),
      frame?.tabSize ?? frame?.indentStyle.size ?? this.se.defaultTabSize(),
      false,
      this.se.fontMetrics,
    );
    return { line: line.lineNumber, column: col };
  }

  hitTestViewport(event: MouseEvent, pane: EditorViewId = 'primary'): EditorPosition | null {
    const vp =
      pane === 'secondary'
        ? this.se.secondaryViewport()?.nativeElement
        : this.se.primaryViewport()?.nativeElement;
    const frame = this.frameForPane(pane);
    const lines =
      pane === 'secondary' ? this.se.render.secondaryLines() : this.se.render.primaryLines();
    if (!vp || !frame || lines.length === 0) return null;

    const codeEls = vp.querySelectorAll<HTMLElement>('.se-code-line[data-line]');
    let bestLine = lines[0];
    let bestRect: DOMRect | null = null;
    let bestDist = Number.POSITIVE_INFINITY;

    codeEls.forEach((el) => {
      const r = el.getBoundingClientRect();
      const ln = Number(el.dataset['line']);
      const matched = lines.find((l) => l.lineNumber === ln);
      if (!matched) return;
      if (event.clientY >= r.top && event.clientY <= r.bottom) {
        bestLine = matched;
        bestRect = r;
        bestDist = 0;
      } else {
        const dist = Math.min(Math.abs(event.clientY - r.top), Math.abs(event.clientY - r.bottom));
        if (dist < bestDist) {
          bestDist = dist;
          bestLine = matched;
          bestRect = r;
        }
      }
    });

    if (!bestLine) return null;
    const rect = bestRect as DOMRect | null;
    const offsetX = rect ? Math.max(0, event.clientX - rect.left - 12) : 0;
    const offsetY = rect ? Math.max(0, event.clientY - rect.top) : 0;
    const wrapCols =
      pane === 'secondary'
        ? this.se.render.secondaryVisibleCols()
        : this.se.render.primaryVisibleCols();
    const col = wrappedOffsetToColumn(
      offsetX,
      offsetY,
      bestLine.rawText,
      frame.firstCol,
      this.se.render.effectiveWordWrap(),
      wrapCols,
      this.se.render.charWidthPx(),
      this.se.render.lineHeightPx(),
      frame.tabSize ?? frame.indentStyle.size,
      false,
      this.se.fontMetrics,
    );
    return { line: bestLine.lineNumber, column: col };
  }
}
