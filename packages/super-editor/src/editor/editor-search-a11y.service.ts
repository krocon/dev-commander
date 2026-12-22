import { EditorViewId, SearchMatch, SearchOptions, ViewportFrame } from '../editor-backend.models';
import {
  ScreenReaderTextareaState,
  buildAccessibleDiffAnnouncement,
  buildLineContextAnnouncement,
} from '../editor-a11y.helper';
import {
  EditorNextEditProposal,
  isCaretAtNextEditTarget,
  isNextEditProposalFresh,
} from '../next-edit.helper';
import { Injectable } from '@angular/core';
import { SuperEditorHost } from './editor-host.token';

@Injectable()
export class EditorSearchA11yService {
  private se!: SuperEditorHost;
  private openFindSeq = 0;

  attach(host: SuperEditorHost): void {
    this.se = host;
  }

  announcePolite(message: string, debounceMs = 0): void {
    if (!message) return;
    if (this.se.livePoliteTimer) {
      clearTimeout(this.se.livePoliteTimer);
      this.se.livePoliteTimer = null;
    }
    const commit = (): void => {
      // Clear briefly if identical so screen readers re-announce repeated commands.
      if (this.se.livePoliteMessage() === message) {
        this.se.livePoliteMessage.set('');
        queueMicrotask(() => this.se.livePoliteMessage.set(message));
      } else {
        this.se.livePoliteMessage.set(message);
      }
    };
    if (debounceMs > 0) {
      this.se.livePoliteTimer = setTimeout(commit, debounceMs);
    } else {
      commit();
    }
  }

  announceAssertive(message: string): void {
    if (!message) return;
    if (this.se.liveAssertiveMessage() === message) {
      this.se.liveAssertiveMessage.set('');
      queueMicrotask(() => this.se.liveAssertiveMessage.set(message));
    } else {
      this.se.liveAssertiveMessage.set(message);
    }
  }

  toggleTabFocusMode(): boolean {
    const next = !this.se.tabFocusMode();
    this.se.tabFocusMode.set(next);
    this.announcePolite(
      next
        ? 'Tab moves focus enabled. Press Tab to move keyboard focus out of the editor.'
        : 'Tab moves focus disabled. Press Tab to indent code.',
    );
    return next;
  }

  readCurrentLineAloud(): string {
    const frame = this.se.primaryFrame();
    if (!frame) {
      const emptyMsg = 'Editor is empty.';
      this.announceAssertive(emptyMsg);
      return emptyMsg;
    }
    const lineNum = frame.caret.line;
    const lineObj = frame.lines.find((l) => l.lineNumber === lineNum);
    const diag = this.se.inlineDiagnostics().find((d) => d.lineNumber === lineNum) ?? null;
    const safety = (frame.textSafetyFindings ?? []).filter((f) => f.lineNumber === lineNum);
    const fold = this.se.render.foldRanges().find((f) => f.startLine === lineNum) ?? null;
    const foldState = fold
      ? this.se.collapsedFoldStarts().has(lineNum)
        ? ('collapsed' as const)
        : ('expanded' as const)
      : null;
    const bp = this.se.breakpoints().find((b) => b.lineNumber === lineNum) ?? null;
    const hunk =
      this.se.gitHunks().find((h) => lineNum >= h.startLine && lineNum <= h.endLine) ?? null;
    const msg = buildLineContextAnnouncement({
      lineNumber: lineNum,
      column: frame.caret.column,
      lineText: lineObj?.text ?? '',
      includeLineText: true,
      diagnostic: diag,
      safetyFindings: safety,
      foldState,
      foldedLineCount: fold ? Math.max(0, fold.endLine - fold.startLine) : 0,
      breakpoint: bp,
      gitHunk: hunk,
      hasInlineSuggestion: Boolean(this.se.render.activeGhostText()),
      hasNextEdit: Boolean(this.se.render.activeNextEditProposal()),
    });
    this.announceAssertive(msg);
    this.announcePolite(msg);
    return msg;
  }

  readCurrentLineDiagnosticsAloud(): string {
    const frame = this.se.primaryFrame();
    if (!frame) {
      const msg = 'No active file.';
      this.announceAssertive(msg);
      return msg;
    }
    const lineNum = frame.caret.line;
    const diags = this.se.inlineDiagnostics().filter((d) => d.lineNumber === lineNum);
    const safety = (frame.textSafetyFindings ?? []).filter((f) => f.lineNumber === lineNum);
    const spell = this.se.spellcheckEnabled()
      ? this.se.activeSpellIssues().filter((s) => s.lineNumber === lineNum)
      : [];
    const parts: string[] = [];
    for (const d of diags) {
      parts.push(`${d.severity} on line ${lineNum}: ${d.message}`);
    }
    for (const s of safety) {
      parts.push(`Safety warning on line ${lineNum}: ${s.message}`);
    }
    for (const sp of spell) {
      const sug = sp.suggestions.length > 0 ? ` (suggestions: ${sp.suggestions.join(', ')})` : '';
      parts.push(`Spelling on line ${lineNum}: ${sp.word}${sug}`);
    }
    const msg = parts.length > 0 ? parts.join('. ') : `No diagnostics on line ${lineNum}.`;
    this.announceAssertive(msg);
    this.announcePolite(msg);
    return msg;
  }

  openAccessibilityHelp(): void {
    this.se.accessibilityHelpOpen.set(true);
  }

  closeAccessibilityHelp(): void {
    this.se.accessibilityHelpOpen.set(false);
    queueMicrotask(() => this.se.pointerSvc.focusImeInput());
  }

  async navigateAccessibleDiff(direction: 1 | -1): Promise<string> {
    const hunks = this.se.gitHunks();
    if (hunks.length === 0) {
      const msg = 'No diff changes in this file.';
      this.announcePolite(msg);
      return msg;
    }
    const nextIdx =
      this.se.activeDiffHunkIndex < 0
        ? direction > 0
          ? 0
          : hunks.length - 1
        : (this.se.activeDiffHunkIndex + direction + hunks.length) % hunks.length;
    this.se.activeDiffHunkIndex = nextIdx;
    const hunk = hunks[nextIdx];
    if (!hunk) return '';
    await this.se.buffersSvc.goToPosition(hunk.startLine, 1);
    this.se.activeHunkPeek.set(hunk);
    const frame = this.se.primaryFrame();
    const currentLines = (frame?.lines ?? [])
      .filter((l) => l.lineNumber >= hunk.startLine && l.lineNumber <= hunk.endLine)
      .map((l) => l.text);
    const msg = buildAccessibleDiffAnnouncement(hunk, nextIdx, hunks.length, currentLines);
    this.announcePolite(msg);
    return msg;
  }

  getSynchronizedTextareaState(pane: EditorViewId = 'primary'): ScreenReaderTextareaState {
    return pane === 'secondary' ? this.se.secondaryTextareaState : this.se.primaryTextareaState;
  }

  cycleLineNumberMode(): void {
    const cur = this.se.lineNumberMode();
    this.se.lineNumberMode.set(
      cur === 'absolute' ? 'relative' : cur === 'relative' ? 'hybrid' : 'absolute',
    );
  }

  toggleFold(event: Event, startLine: number): void {
    event.stopPropagation();
    const next = new Set(this.se.collapsedFoldStarts());
    const willCollapse = !next.has(startLine);
    if (willCollapse) next.add(startLine);
    else next.delete(startLine);
    this.applyCollapsedFolds(next, startLine);
    const range = this.se.render.foldRanges().find((f) => f.startLine === startLine);
    const hiddenCount = range ? Math.max(0, range.endLine - range.startLine) : 0;
    this.announcePolite(
      willCollapse
        ? `Fold collapsed on line ${startLine}${hiddenCount > 0 ? `, ${hiddenCount} lines hidden` : ''}`
        : `Fold expanded on line ${startLine}`,
    );
  }

  foldAll(): void {
    const next = new Set(this.se.render.foldRanges().map((f) => f.startLine));
    this.applyCollapsedFolds(next, 0);
  }

  unfoldAll(): void {
    this.applyCollapsedFolds(new Set(), 0);
  }

  collapseFoldAtCaret(): boolean {
    const line = this.se.primaryFrame()?.caret.line ?? 1;
    const range = this.se.render
      .foldRanges()
      .filter((f) => f.startLine <= line && f.endLine >= line)
      .sort((a, b) => b.startLine - a.startLine)[0];
    if (!range) {
      return false;
    }
    const next = new Set(this.se.collapsedFoldStarts());
    next.add(range.startLine);
    this.applyCollapsedFolds(next, range.startLine);
    return true;
  }

  expandFoldAtCaret(): boolean {
    const line = this.se.primaryFrame()?.caret.line ?? 1;
    const collapsed = this.se.collapsedFoldStarts();
    const match = this.se.render
      .foldRanges()
      .filter((f) => collapsed.has(f.startLine) && f.startLine <= line && f.endLine >= line)
      .sort((a, b) => b.startLine - a.startLine)[0];
    if (match) {
      const next = new Set(collapsed);
      next.delete(match.startLine);
      this.applyCollapsedFolds(next, match.startLine);
      return true;
    }
    if (collapsed.size > 0) {
      this.unfoldAll();
      return true;
    }
    return false;
  }

  applyCollapsedFolds(next: ReadonlySet<number>, startLine: number): void {
    this.se.collapsedFoldStarts.set(next);
    const id = this.se.activeBufferId();
    if (!id) return;
    if (this.se.backend.toggleFold) {
      void this.se.backend
        .toggleFold(id, startLine, Array.from(next))
        .then((f) => this.se.primaryFrame.set(f));
    }
  }

  async undoActive(): Promise<boolean> {
    const id = this.se.activeBufferId();
    if (!id || !this.se.menusTabsSvc.guardWritable()) return false;
    const frame = await this.se.backend.undo(id);
    this.se.primaryFrame.set(frame);
    await this.se.buffersSvc.syncActiveBufferText();
    await this.se.intellisenseSvc.refreshBufferList();
    return true;
  }

  async redoActive(): Promise<boolean> {
    const id = this.se.activeBufferId();
    if (!id || !this.se.menusTabsSvc.guardWritable()) return false;
    const frame = await this.se.backend.redo(id);
    this.se.primaryFrame.set(frame);
    await this.se.buffersSvc.syncActiveBufferText();
    await this.se.intellisenseSvc.refreshBufferList();
    return true;
  }

  async insertTextAtCaret(text: string): Promise<boolean> {
    const id = this.se.activeBufferId();
    if (!id || !text || !this.se.menusTabsSvc.guardWritable()) return false;
    const frame = await this.se.backend.pasteText(id, text, false);
    this.se.primaryFrame.set(frame);
    this.se.viewportSyncSvc.ensureCaretVisible(frame.caret.line);
    this.se.buffersSvc.promotePreviewTab(id);
    this.se.menusTabsSvc.pauseFollowIfActive();
    await this.se.buffersSvc.syncActiveBufferText();
    await this.se.intellisenseSvc.refreshBufferList();
    return true;
  }

  async getSelectedTextOrCurrentLine(): Promise<string> {
    const id = this.se.activeBufferId();
    if (!id) return '';
    try {
      const selected = await this.se.backend.getSelectedText(id);
      if (selected.text.trim().length > 0) {
        return selected.text;
      }
    } catch {
      // Fall back to visible viewport caret line.
    }
    const frame = this.se.primaryFrame();
    const caretLine = frame?.lines.find((line) => line.lineNumber === frame.caret.line)?.text ?? '';
    return caretLine;
  }

  getBufferVersion(bufferId: string): number {
    if (bufferId === this.se.activeBufferId()) {
      const rev = this.se.primaryFrame()?.documentRevision;
      if (rev !== undefined) {
        return rev;
      }
    }
    if (bufferId === this.se.secondaryBufferId()) {
      const rev = this.se.secondaryFrame()?.documentRevision;
      if (rev !== undefined) {
        return rev;
      }
    }
    return this.se.bufferVersions.get(bufferId) ?? 0;
  }

  syncBufferRevisionFromFrame(bufferId: string, frame: ViewportFrame): number {
    const prev = this.se.bufferVersions.get(bufferId) ?? 0;
    const rev = frame.documentRevision !== undefined ? frame.documentRevision : prev;
    this.se.bufferVersions.set(bufferId, rev);
    const activeNe = this.se.nextEditProposal();
    if (activeNe && activeNe.targetBufferId === bufferId && activeNe.expectedVersion !== rev) {
      this.se.aiInlineSvc.clearNextEditProposal();
    }
    return rev;
  }

  setNextEditProposal(proposal: EditorNextEditProposal | null): void {
    if (!proposal || this.se.render.nextEditSuppressed()) {
      this.se.aiInlineSvc.clearNextEditProposal();
      return;
    }
    const activeId = this.se.activeBufferId();
    if (
      activeId &&
      proposal.targetBufferId === activeId &&
      !isNextEditProposalFresh(proposal, activeId, this.getBufferVersion(activeId))
    ) {
      this.se.aiInlineSvc.clearNextEditProposal();
      return;
    }
    this.se.nextEditProposal.set(proposal);
    const frame = this.se.primaryFrame();
    this.se.nextEditJumped.set(
      Boolean(frame && activeId && isCaretAtNextEditTarget(proposal, activeId, frame.caret)),
    );
  }

  closeCodeActions(): void {
    this.se.codeActionsOpen.set(false);
    this.se.pointerSvc.focusImeInput();
  }

  cancelInlineRename(): void {
    this.se.inlineRenameOpen.set(false);
    this.se.pointerSvc.focusImeInput();
  }

  closeHunkPeek(): void {
    this.se.activeHunkPeek.set(null);
    this.se.pointerSvc.focusImeInput();
  }

  closeFileTypePicker(): void {
    this.se.fileTypePickerBufferId.set(null);
    this.se.pointerSvc.focusImeInput();
  }

  closeEncodingPicker(): void {
    this.se.encodingPickerOpen.set(false);
    this.se.pointerSvc.focusImeInput();
  }

  async openFind(
    withReplace: boolean,
    options?: { readonly skipSelectionPrefill?: boolean },
  ): Promise<void> {
    if (this.se.render.isImageActiveBuffer()) {
      return;
    }
    const seq = ++this.openFindSeq;
    const keepCurrentQuery =
      Boolean(options?.skipSelectionPrefill) ||
      (this.se.findOpen() && Boolean(this.se.findBar()?.hasFocus()));
    this.se.findOpen.set(true);
    if (withReplace) this.se.replaceOpen.set(true);

    if (!keepCurrentQuery) {
      const selected = await this.se.viewportSyncSvc.readSingleLineSelection();
      if (seq !== this.openFindSeq) {
        return;
      }
      if (selected !== null) {
        this.se.searchQuery.set(selected);
        await this.runSearch();
      } else if (this.se.searchQuery()) {
        await this.runSearch();
      }
    }

    if (seq !== this.openFindSeq) {
      return;
    }
    this.se.viewportSyncSvc.scheduleFindInputFocus();
  }

  async closeFind(): Promise<void> {
    this.se.findOpen.set(false);
    this.se.replaceOpen.set(false);
    this.se.searchMatches.set([]);
    const id = this.se.activeBufferId();
    if (id) {
      const frame = await this.se.backend.setDecorations(id, 'search', []);
      this.se.primaryFrame.set(frame);
    }
    this.se.pointerSvc.focusImeInput();
  }

  onSearchQueryValue(value: string): void {
    this.se.searchQuery.set(value);
    void this.runSearch();
  }

  onSearchQueryInput(event: Event): void {
    this.onSearchQueryValue((event.target as HTMLInputElement).value);
  }

  onReplaceInput(event: Event): void {
    this.se.replaceText.set((event.target as HTMLInputElement).value);
  }

  toggleSearchOption(key: keyof SearchOptions): void {
    this.se.searchOptions.update((prev) => ({ ...prev, [key]: !prev[key] }));
    void this.runSearch();
  }

  async navigateMatch(delta: number): Promise<void> {
    const matches = this.se.searchMatches();
    const id = this.se.activeBufferId();
    if (!id || matches.length === 0) return;
    const nextIdx = (this.se.activeMatchIndex() + delta + matches.length) % matches.length;
    this.se.activeMatchIndex.set(nextIdx);
    const target = matches[nextIdx];
    if (!target) return;
    const frame = await this.se.backend.setSelection(id, target.start, target.end);
    this.se.primaryFrame.set(frame);
    await this.se.viewportSyncSvc.ensureCaretVisible(
      frame.caret.line,
      frame.caret.column,
      'primary',
    );
  }

  async replaceCurrentMatch(): Promise<void> {
    const id = this.se.activeBufferId();
    const match = this.se.searchMatches()[this.se.activeMatchIndex()];
    if (!id || !match || !this.se.menusTabsSvc.guardWritable()) return;
    const frame = await this.se.backend.replaceSingleMatch(
      id,
      match,
      this.se.replaceText(),
      this.se.searchOptions(),
    );
    this.se.primaryFrame.set(frame);
    await this.se.intellisenseSvc.refreshBufferList();
    await this.se.buffersSvc.syncActiveBufferText();
    await this.runSearch();
  }

  async replaceAllMatches(): Promise<void> {
    const id = this.se.activeBufferId();
    const query = this.se.searchQuery();
    if (!id || !query || !this.se.menusTabsSvc.guardWritable()) return;
    const res = await this.se.backend.replaceAll(
      id,
      query,
      this.se.replaceText(),
      this.se.searchOptions(),
    );
    this.se.primaryFrame.set(res.frame);
    await this.se.intellisenseSvc.refreshBufferList();
    await this.se.buffersSvc.syncActiveBufferText();
    await this.runSearch();
  }

  resolveInitialMatchIndex(matches: readonly SearchMatch[]): number {
    if (matches.length === 0) return 0;
    const frame = this.se.primaryFrame();
    if (!frame) return 0;
    const primary = frame.carets[0];
    if (primary) {
      const [start, end] =
        primary.anchor.line < primary.head.line ||
        (primary.anchor.line === primary.head.line && primary.anchor.column <= primary.head.column)
          ? [primary.anchor, primary.head]
          : [primary.head, primary.anchor];
      const exactIdx = matches.findIndex(
        (m) =>
          m.start.line === start.line &&
          m.start.column === start.column &&
          m.end.line === end.line &&
          m.end.column === end.column,
      );
      if (exactIdx >= 0) return exactIdx;
    }
    const caret = frame.caret;
    const atOrAfterIdx = matches.findIndex(
      (m) =>
        m.start.line > caret.line ||
        (m.start.line === caret.line && m.start.column >= caret.column),
    );
    return atOrAfterIdx >= 0 ? atOrAfterIdx : 0;
  }

  async runSearch(): Promise<void> {
    const id = this.se.activeBufferId();
    const query = this.se.searchQuery();
    if (!id) return;
    if (!query) {
      this.se.searchMatches.set([]);
      const frame = await this.se.backend.setDecorations(id, 'search', []);
      this.se.primaryFrame.set(frame);
      return;
    }
    try {
      const matches = await this.se.backend.search(id, query, this.se.searchOptions());
      this.se.searchMatches.set(matches);
      this.se.activeMatchIndex.set(this.resolveInitialMatchIndex(matches));
      const frame = await this.se.backend.setDecorations(
        id,
        'search',
        matches.map((m) => ({
          owner: 'search',
          kind: 'searchHit',
          startLine: m.start.line,
          startCol: m.start.column,
          endLine: m.end.line,
          endCol: m.end.column,
        })),
      );
      this.se.primaryFrame.set(frame);
    } catch {
      this.se.searchMatches.set([]);
    }
  }
}
