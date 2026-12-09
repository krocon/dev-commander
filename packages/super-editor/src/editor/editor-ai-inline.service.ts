import { Injectable, signal } from '@angular/core';
import { EditorPosition, EditorViewId, ViewportFrame } from '../editor-backend.models';
import { compareEditorPos } from '../editor-hit-test';
import { EditorInlineCompletionRequest } from '../editor-intelligence.models';
import {
  extractFirstInlineLine,
  extractNextInlineWord,
  extractPrefixAndSuffixAtPosition,
  sliceInlineCandidatesOnTypedText,
} from '../inline-completion.helper';
import type {
  InlineEditApplyEvent,
  InlineEditMentionChip,
  InlineEditSubmitEvent,
} from '../editor-inline-edit-zone.component';
import {
  InlineEditAnchor,
  InlineEditScopeMode,
  computeInlineEditHunks,
} from '../inline-edit.helper';
import { isNextEditProposalFresh, resolveNextEditTabAction } from '../next-edit.helper';
import { SuperEditorHost } from './editor-host.token';

@Injectable()
export class EditorAiInlineService {
  private se!: SuperEditorHost;

  attach(host: SuperEditorHost): void {
    this.se = host;
  }

  clearNextEditProposal(): void {
    if (this.se.nextEditDebounceTimer !== null) {
      clearTimeout(this.se.nextEditDebounceTimer);
      this.se.nextEditDebounceTimer = null;
    }
    if (this.se.nextEditAbortController) {
      this.se.nextEditAbortController.abort();
      this.se.nextEditAbortController = null;
    }
    this.se.nextEditProposal.set(null);
    this.se.nextEditJumped.set(false);
  }

  scheduleNextEditPrediction(): void {
    if (this.se.nextEditDebounceTimer !== null) {
      clearTimeout(this.se.nextEditDebounceTimer);
      this.se.nextEditDebounceTimer = null;
    }
    if (
      this.se.destroyed ||
      !this.se.nextEditEnabled() ||
      !this.se.intelligence.provideNextEditAsync ||
      this.se.render.nextEditSuppressed()
    ) {
      return;
    }
    this.se.nextEditDebounceTimer = setTimeout(() => {
      this.se.nextEditDebounceTimer = null;
      void this.fetchNextEditPrediction();
    }, 280);
  }

  async fetchNextEditPrediction(): Promise<void> {
    if (
      this.se.destroyed ||
      !this.se.nextEditEnabled() ||
      !this.se.intelligence.provideNextEditAsync ||
      this.se.render.nextEditSuppressed()
    ) {
      return;
    }
    const buf = this.se.render.activeBuffer();
    const frame = this.se.primaryFrame();
    if (!buf || !frame) {
      return;
    }
    const versionAtStart = this.se.searchA11ySvc.getBufferVersion(buf.id);
    const fullText = await this.se.imeInputSvc.ensureIntelligenceText(true);
    if (
      this.se.destroyed ||
      this.se.activeBufferId() !== buf.id ||
      this.se.searchA11ySvc.getBufferVersion(buf.id) !== versionAtStart ||
      this.se.render.nextEditSuppressed()
    ) {
      return;
    }
    const allLines = fullText.split('\n');
    const winStart = Math.max(1, frame.caret.line - 60);
    const winEnd = Math.min(allLines.length, frame.caret.line + 60);
    const documentWindow = allLines.slice(winStart - 1, winEnd).join('\n');

    const openFiles: {
      readonly bufferId: string;
      readonly filePath: string;
      readonly language: string;
      readonly documentVersion: number;
      readonly startLine: number;
      readonly content: string;
    }[] = [];
    for (const other of this.se
      .buffers()
      .filter((b) => b.id !== buf.id && !b.truncated)
      .slice(0, 2)) {
      try {
        const text = await this.se.backend.getBufferText(other.id);
        openFiles.push({
          bufferId: other.id,
          filePath: other.path ?? other.title,
          language: other.language,
          documentVersion: this.se.searchA11ySvc.getBufferVersion(other.id),
          startLine: 1,
          content: text.split('\n').slice(0, 60).join('\n'),
        });
      } catch {
        // Ignore unreadable open tab.
      }
    }

    if (this.se.nextEditAbortController) {
      this.se.nextEditAbortController.abort();
    }
    const controller = new AbortController();
    this.se.nextEditAbortController = controller;
    const reqId = `ne-${++this.se.nextEditRequestSeq}`;

    try {
      const proposal = await this.se.intelligence.provideNextEditAsync(
        {
          requestId: reqId,
          bufferId: buf.id,
          filePath: buf.path ?? buf.title,
          language: frame.language,
          documentVersion: versionAtStart,
          caretLine: frame.caret.line,
          caretColumn: frame.caret.column,
          windowStartLine: winStart,
          documentWindow,
          openFiles,
        },
        controller.signal,
      );
      if (
        controller.signal.aborted ||
        this.se.destroyed ||
        this.se.render.nextEditSuppressed() ||
        !proposal
      ) {
        return;
      }
      if (
        proposal.targetBufferId === buf.id &&
        this.se.searchA11ySvc.getBufferVersion(buf.id) !== proposal.expectedVersion
      ) {
        return;
      }
      this.se.searchA11ySvc.setNextEditProposal(proposal);
    } catch {
      // Never disrupt typing on failed Next-Edit prediction.
    }
  }

  async handleNextEditTab(): Promise<boolean> {
    const proposal = this.se.render.activeNextEditProposal();
    const id = this.se.activeBufferId();
    const frame = this.se.primaryFrame();
    if (!proposal || !id || !frame || !this.se.menusTabsSvc.guardWritable()) {
      return false;
    }
    const action = resolveNextEditTabAction(proposal, id, frame.caret, this.se.nextEditJumped());
    if (action === 'jump-cross-file') {
      this.se.nextEditCrossFileJumpRequested.emit(proposal);
      this.se.nextEditJumped.set(true);
      return true;
    }
    if (action === 'jump-in-file') {
      const moved = await this.se.backend.setCaret(
        id,
        { line: proposal.startLine, column: proposal.startColumn },
        'primary',
      );
      this.se.primaryFrame.set(moved);
      this.se.viewportSyncSvc.ensureCaretVisible(
        proposal.startLine,
        proposal.startColumn,
        'primary',
      );
      this.se.nextEditJumped.set(true);
      return true;
    }
    // Verify freshness right before atomic apply.
    if (!isNextEditProposalFresh(proposal, id, this.se.searchA11ySvc.getBufferVersion(id))) {
      this.clearNextEditProposal();
      return false;
    }
    this.clearNextEditProposal();
    const appliedFrame = await this.se.backend.replaceRange(
      id,
      { line: proposal.startLine, column: proposal.startColumn },
      { line: proposal.endLine, column: proposal.endColumn },
      proposal.replacementText,
    );
    this.se.viewportSyncSvc.applyMutatedFrame('primary', id, appliedFrame);
    await this.se.buffersSvc.syncActiveBufferText();
    return true;
  }

  async openInlineEdit(): Promise<InlineEditAnchor | null> {
    const id = this.se.activeBufferId();
    const frame = this.se.primaryFrame();
    if (!id || !frame || !this.se.menusTabsSvc.guardWritable()) {
      return null;
    }
    this.clearGhostCompletion(false);
    this.clearNextEditProposal();
    const primary = frame.carets[0] ?? { anchor: frame.caret, head: frame.caret };
    const hasSelection =
      primary.anchor.line !== primary.head.line || primary.anchor.column !== primary.head.column;
    const version = this.se.searchA11ySvc.getBufferVersion(id);
    const caretAnchor: InlineEditAnchor = {
      bufferId: id,
      bufferVersion: version,
      startLine: frame.caret.line,
      startColumn: frame.caret.column,
      endLine: frame.caret.line,
      endColumn: frame.caret.column,
      mode: 'insertAtCaret',
      nodeKind: null,
    };
    this.se.inlineEditCaretAnchor = caretAnchor;
    this.se.inlineEditProposedCode.set('');
    this.se.inlineEditHunks.set([]);
    this.se.inlineEditStreaming.set(false);
    this.se.inlineEditError.set(null);

    if (hasSelection) {
      const [start, end] =
        compareEditorPos(primary.anchor, primary.head) <= 0
          ? [primary.anchor, primary.head]
          : [primary.head, primary.anchor];
      const selected = await this.se.backend.getSelectedText(id);
      const anchor: InlineEditAnchor = {
        bufferId: id,
        bufferVersion: version,
        startLine: start.line,
        startColumn: start.column,
        endLine: end.line,
        endColumn: end.column,
        mode: 'selection',
        nodeKind: null,
      };
      this.se.inlineEditEnclosingBlock.set(null);
      this.se.inlineEditAnchor.set(anchor);
      this.se.inlineEditOriginalCode.set(selected.text);
      return anchor;
    }

    // No selection: probe Tree-sitter enclosing block via dc-editor-core, allowing toggle to Insert at Caret.
    const block = this.se.backend.getEnclosingBlock
      ? await this.se.backend.getEnclosingBlock(id, frame.caret).catch(() => null)
      : null;
    this.se.inlineEditEnclosingBlock.set(block);
    if (block) {
      const blockAnchor: InlineEditAnchor = {
        bufferId: id,
        bufferVersion: block.bufferVersion,
        startLine: block.startLine,
        startColumn: block.startColumn,
        endLine: block.endLine,
        endColumn: block.endColumn,
        startByte: block.startByte,
        endByte: block.endByte,
        mode: 'enclosingBlock',
        nodeKind: block.nodeKind,
      };
      this.se.inlineEditAnchor.set(blockAnchor);
      this.se.inlineEditOriginalCode.set(block.text);
      return blockAnchor;
    }

    this.se.inlineEditAnchor.set(caretAnchor);
    this.se.inlineEditOriginalCode.set('');
    return caretAnchor;
  }

  closeInlineEdit(): void {
    this.se.inlineEditStopRequested.emit();
    this.se.inlineEditAnchor.set(null);
    this.se.inlineEditEnclosingBlock.set(null);
    this.se.inlineEditOriginalCode.set('');
    this.se.inlineEditProposedCode.set('');
    this.se.inlineEditHunks.set([]);
    this.se.inlineEditStreaming.set(false);
    this.se.inlineEditError.set(null);
  }

  updateInlineEditStreamState(update: {
    readonly proposedCode?: string;
    readonly streaming?: boolean;
    readonly error?: string | null;
    readonly activeRulesCount?: number;
    readonly modelLabel?: string;
  }): void {
    if (update.streaming !== undefined) {
      this.se.inlineEditStreaming.set(update.streaming);
    }
    if (update.error !== undefined) {
      this.se.inlineEditError.set(update.error);
    }
    if (update.activeRulesCount !== undefined) {
      this.se.inlineEditActiveRulesCount.set(update.activeRulesCount);
    }
    if (update.modelLabel !== undefined) {
      this.se.inlineEditModelLabel.set(update.modelLabel);
    }
    if (update.proposedCode !== undefined) {
      this.se.inlineEditProposedCode.set(update.proposedCode);
      this.se.inlineEditHunks.set(
        computeInlineEditHunks(this.se.inlineEditOriginalCode(), update.proposedCode),
      );
    }
  }

  attachInlineEditMentionChip(chip: InlineEditMentionChip): void {
    this.se.inlineEditZoneRef()?.addResolvedMention(chip);
  }

  onInlineEditScopeModeChanged(mode: InlineEditScopeMode): void {
    const block = this.se.inlineEditEnclosingBlock();
    if (mode === 'enclosingBlock' && block) {
      this.se.inlineEditAnchor.set({
        bufferId: this.se.activeBufferId() ?? '',
        bufferVersion: block.bufferVersion,
        startLine: block.startLine,
        startColumn: block.startColumn,
        endLine: block.endLine,
        endColumn: block.endColumn,
        startByte: block.startByte,
        endByte: block.endByte,
        mode: 'enclosingBlock',
        nodeKind: block.nodeKind,
      });
      this.se.inlineEditOriginalCode.set(block.text);
      this.se.inlineEditProposedCode.set('');
      this.se.inlineEditHunks.set([]);
    } else if (mode === 'insertAtCaret' && this.se.inlineEditCaretAnchor) {
      this.se.inlineEditAnchor.set(this.se.inlineEditCaretAnchor);
      this.se.inlineEditOriginalCode.set('');
      this.se.inlineEditProposedCode.set('');
      this.se.inlineEditHunks.set([]);
    }
  }

  onInlineEditHunkDecision(ev: {
    readonly hunkId: string;
    readonly status: 'accepted' | 'rejected';
  }): void {
    this.se.inlineEditHunks.update((list) =>
      list.map((h) => (h.id === ev.hunkId ? { ...h, status: ev.status } : h)),
    );
  }

  async onInlineEditSubmitted(ev: InlineEditSubmitEvent): Promise<void> {
    const anchor = this.se.inlineEditAnchor();
    const buf = this.se.render.activeBuffer();
    const frame = this.se.primaryFrame();
    if (!anchor || !buf || !frame) {
      return;
    }
    const fullText = await this.se.imeInputSvc.ensureIntelligenceText(true);
    const { prefix, suffix } = extractPrefixAndSuffixAtPosition(fullText, {
      line: anchor.startLine,
      column: anchor.startColumn,
    });
    this.se.inlineEditStreaming.set(true);
    this.se.inlineEditError.set(null);
    this.se.inlineEditStreamRequested.emit({
      anchor,
      filePath: buf.path ?? buf.title,
      language: frame.language,
      originalCode: this.se.inlineEditOriginalCode(),
      surroundingPrefix: prefix.slice(-1_200),
      surroundingSuffix: suffix.slice(0, 800),
      instruction: ev.instruction,
      isFollowUp: ev.isFollowUp,
      mentions: ev.mentions,
    });
  }

  async onInlineEditApplied(ev: InlineEditApplyEvent): Promise<void> {
    const applied = await this.applyInlineAnchoredEdit(ev.anchor, ev.finalCode);
    if (applied) {
      this.closeInlineEdit();
    }
  }

  async applyInlineAnchoredEdit(anchor: InlineEditAnchor, replacement: string): Promise<boolean> {
    const id = anchor.bufferId || this.se.activeBufferId();
    if (!id || !this.se.menusTabsSvc.guardWritable()) {
      return false;
    }
    const currentVersion = this.se.searchA11ySvc.getBufferVersion(id);
    if (anchor.bufferVersion !== currentVersion) {
      this.se.inlineEditError.set(
        `Buffer changed since this inline edit was anchored (expected rev ${anchor.bufferVersion}, current rev ${currentVersion}). Re-open inline edit to avoid overwriting shifted lines.`,
      );
      return false;
    }
    const frame = await this.se.backend.replaceRange(
      id,
      { line: anchor.startLine, column: anchor.startColumn },
      { line: anchor.endLine, column: anchor.endColumn },
      replacement,
    );
    this.se.viewportSyncSvc.applyMutatedFrame('primary', id, frame);
    await this.se.buffersSvc.syncActiveBufferText();
    return true;
  }

  async applyInlineReplacement(
    _originalCode: string,
    replacement: string,
    anchor?: InlineEditAnchor | null,
  ): Promise<boolean> {
    const id = this.se.activeBufferId();
    if (!id || !this.se.menusTabsSvc.guardWritable()) return false;
    if (anchor) {
      return this.applyInlineAnchoredEdit(anchor, replacement);
    }
    const selected = await this.se.backend.getSelectedText(id);
    if (!selected.wholeLine && selected.text.length > 0) {
      return this.se.searchA11ySvc.insertTextAtCaret(replacement);
    }
    return this.se.searchA11ySvc.insertTextAtCaret(replacement);
  }

  closeCompletionPopup(): void {
    this.cancelAutoPopupTimer();
    if (this.se.completionResolveTimer !== null) {
      clearTimeout(this.se.completionResolveTimer);
      this.se.completionResolveTimer = null;
    }
    const wasOpen = this.se.completionOpen();
    this.se.completionOpen.set(false);
    this.se.completionSmartMode.set(false);
    this.se.completionExpectedTypeLabel.set(null);
    this.se.completionSmartFallbackMessage.set(null);
    this.se.completionRawItems = [];
    this.se.completionIsIncomplete = false;
    this.se.completionAnchorLine = -1;
    if (wasOpen && this.se.editorFocused()) {
      this.scheduleInlineCompletion();
    }
  }

  cancelPendingInlineCompletion(): void {
    if (this.se.ghostDebounceTimer !== null) {
      clearTimeout(this.se.ghostDebounceTimer);
      this.se.ghostDebounceTimer = null;
    }
    if (this.se.ghostAbortController) {
      this.se.ghostAbortController.abort();
      this.se.ghostAbortController = null;
    }
    if (this.se.ghostActiveRequestId) {
      const reqId = this.se.ghostActiveRequestId;
      this.se.ghostActiveRequestId = null;
      void this.se.intelligence.cancelInlineCompletion?.(reqId);
    }
  }

  clearGhostCompletion(markDismissed = false): void {
    this.cancelPendingInlineCompletion();
    this.se.ghostCandidates.set([]);
    this.se.ghostCandidateIndex.set(0);
    this.se.ghostAnchorBufferId.set(null);
    this.se.ghostAnchorPosition.set(null);
    this.se.ghostDismissed.set(markDismissed);
  }

  scheduleInlineCompletion(): void {
    this.cancelPendingInlineCompletion();
    if (
      this.se.destroyed ||
      !this.se.intelligence.provideInlineCompletionsAsync ||
      !this.se.inlineCompletionEnabled() ||
      this.se.largeFileMode() ||
      this.se.readOnly() ||
      !this.se.editorFocused() ||
      this.se.completionOpen() ||
      this.se.activeSnippetSession() !== null
    ) {
      return;
    }
    this.se.ghostDismissed.set(false);
    const delay = Math.max(0, Math.min(2_000, this.se.inlineCompletionDelayMs()));
    this.se.ghostDebounceTimer = setTimeout(() => {
      this.se.ghostDebounceTimer = null;
      void this.fetchInlineCompletions();
    }, delay);
  }

  async fetchInlineCompletions(): Promise<void> {
    if (
      this.se.destroyed ||
      !this.se.intelligence.provideInlineCompletionsAsync ||
      !this.se.inlineCompletionEnabled() ||
      this.se.largeFileMode() ||
      this.se.readOnly() ||
      !this.se.editorFocused() ||
      this.se.completionOpen() ||
      this.se.activeSnippetSession() !== null
    ) {
      return;
    }
    const buf = this.se.render.activeBuffer();
    const frame = this.se.primaryFrame();
    if (!buf || !frame) {
      return;
    }

    const caretAtStart: EditorPosition = {
      line: frame.caret.line,
      column: frame.caret.column,
    };
    const fullText = await this.se.imeInputSvc.ensureIntelligenceText(true);
    if (
      this.se.destroyed ||
      this.se.activeBufferId() !== buf.id ||
      this.se.completionOpen() ||
      this.se.activeSnippetSession() !== null ||
      this.se.ghostDismissed()
    ) {
      return;
    }

    const { prefix, suffix } = extractPrefixAndSuffixAtPosition(fullText, caretAtStart);
    const requestId = `inline-${++this.se.ghostRequestSeq}`;
    const controller = new AbortController();
    this.cancelPendingInlineCompletion();
    this.se.ghostAbortController = controller;
    this.se.ghostActiveRequestId = requestId;

    const openTabs: {
      readonly path: string;
      readonly language: string;
      readonly header: string;
    }[] = [];
    for (const other of this.se
      .buffers()
      .filter((o) => o.id !== buf.id && !o.truncated)
      .slice(0, 3)) {
      let header = other.title;
      try {
        const otherText = await this.se.backend.getBufferText(other.id);
        const snippet = otherText.split('\n').slice(0, 12).join('\n').slice(0, 400).trim();
        if (snippet.length > 0) {
          header = snippet;
        }
      } catch {
        // Keep title fallback.
      }
      openTabs.push({
        path: other.path ?? other.title,
        language: other.language,
        header,
      });
    }

    const imports = fullText
      .split('\n')
      .slice(0, 80)
      .map((l) => l.trim())
      .filter(
        (l) =>
          l.startsWith('import ') ||
          l.startsWith('use ') ||
          l.startsWith('pub use ') ||
          l.startsWith('from '),
      )
      .slice(0, 16);

    const req: EditorInlineCompletionRequest = {
      requestId,
      bufferId: buf.id,
      filePath: buf.path ?? buf.title,
      language: frame.language,
      text: fullText,
      prefix,
      suffix,
      position: caretAtStart,
      multiline: true,
      maxCandidates: 3,
      openTabs,
      imports,
    };

    try {
      const items = await this.se.intelligence.provideInlineCompletionsAsync(
        req,
        controller.signal,
      );
      if (
        controller.signal.aborted ||
        this.se.destroyed ||
        this.se.ghostActiveRequestId !== requestId ||
        this.se.activeBufferId() !== buf.id ||
        this.se.completionOpen() ||
        this.se.activeSnippetSession() !== null ||
        this.se.ghostDismissed()
      ) {
        return;
      }
      const latestFrame = this.se.primaryFrame();
      if (
        !latestFrame ||
        latestFrame.caret.line !== caretAtStart.line ||
        latestFrame.caret.column !== caretAtStart.column
      ) {
        return;
      }
      const valid = items.filter((item) => item.text.trim().length > 0);
      this.se.ghostCandidates.set(valid);
      this.se.ghostCandidateIndex.set(0);
      this.se.ghostAnchorBufferId.set(valid.length > 0 ? buf.id : null);
      this.se.ghostAnchorPosition.set(valid.length > 0 ? caretAtStart : null);
    } catch {
      // Never disrupt typing when an inline completion request fails or aborts.
    } finally {
      if (this.se.ghostActiveRequestId === requestId) {
        this.se.ghostActiveRequestId = null;
        this.se.ghostAbortController = null;
      }
    }
  }

  insertInlineGhostText(
    text: string,
    pane: EditorViewId = 'primary',
  ): Promise<ViewportFrame | null> {
    return new Promise((resolve) => {
      void this.se.viewportSyncSvc.enqueueEdit(async () => {
        const id = this.se.pointerSvc.bufferIdForPane(pane);
        if (!id || !this.se.menusTabsSvc.guardWritable()) {
          resolve(null);
          return;
        }
        const viewId = this.se.pointerSvc.viewIdForPane(pane);
        const frame = await this.se.backend.insertText(id, text, viewId);
        this.se.viewportSyncSvc.applyMutatedFrame(pane, id, frame);
        if (pane === 'primary') {
          await this.se.buffersSvc.syncActiveBufferText();
        }
        resolve(frame);
      });
    });
  }

  async acceptInlineCompletion(pane: EditorViewId = 'primary'): Promise<boolean> {
    const ghost = pane === 'primary' ? this.se.render.activeGhostText() : null;
    if (!ghost || !this.se.menusTabsSvc.guardWritable()) {
      return false;
    }
    this.clearGhostCompletion(false);
    await this.insertInlineGhostText(ghost, pane);
    return true;
  }

  async acceptInlineWord(pane: EditorViewId = 'primary'): Promise<boolean> {
    const ghost = pane === 'primary' ? this.se.render.activeGhostText() : null;
    if (!ghost || !this.se.menusTabsSvc.guardWritable()) {
      return false;
    }
    const { accepted, remaining } = extractNextInlineWord(ghost);
    if (!accepted) {
      return false;
    }
    const currentCandidates = this.se.ghostCandidates();
    const activeCandidate = this.se.render.activeGhostCandidate();
    this.cancelPendingInlineCompletion();

    const frame = await this.insertInlineGhostText(accepted, pane);
    if (!frame) {
      this.clearGhostCompletion(false);
      return false;
    }

    if (remaining.trim().length > 0) {
      const bufId = this.se.activeBufferId();
      const updated =
        currentCandidates.length > 0
          ? sliceInlineCandidatesOnTypedText(currentCandidates, accepted)
          : activeCandidate
            ? [{ ...activeCandidate, text: remaining, displayText: remaining, fromCache: true }]
            : [{ text: remaining, displayText: remaining, fromCache: true }];
      if (updated.length > 0 && bufId) {
        this.se.ghostCandidates.set(updated);
        this.se.ghostCandidateIndex.set(0);
        this.se.ghostAnchorBufferId.set(bufId);
        this.se.ghostAnchorPosition.set({ line: frame.caret.line, column: frame.caret.column });
        this.se.ghostDismissed.set(false);
      } else {
        this.clearGhostCompletion(false);
      }
    } else {
      this.clearGhostCompletion(false);
    }
    return true;
  }

  async acceptInlineLine(pane: EditorViewId = 'primary'): Promise<boolean> {
    const ghost = pane === 'primary' ? this.se.render.activeGhostText() : null;
    if (!ghost || !this.se.menusTabsSvc.guardWritable()) {
      return false;
    }
    const { accepted, remaining } = extractFirstInlineLine(ghost);
    if (!accepted) {
      return false;
    }
    const currentCandidates = this.se.ghostCandidates();
    const activeCandidate = this.se.render.activeGhostCandidate();
    this.cancelPendingInlineCompletion();

    const frame = await this.insertInlineGhostText(accepted, pane);
    if (!frame) {
      this.clearGhostCompletion(false);
      return false;
    }

    if (remaining.trim().length > 0) {
      const bufId = this.se.activeBufferId();
      const updated =
        currentCandidates.length > 0
          ? sliceInlineCandidatesOnTypedText(currentCandidates, accepted)
          : activeCandidate
            ? [{ ...activeCandidate, text: remaining, displayText: remaining, fromCache: true }]
            : [{ text: remaining, displayText: remaining, fromCache: true }];
      if (updated.length > 0 && bufId) {
        this.se.ghostCandidates.set(updated);
        this.se.ghostCandidateIndex.set(0);
        this.se.ghostAnchorBufferId.set(bufId);
        this.se.ghostAnchorPosition.set({ line: frame.caret.line, column: frame.caret.column });
        this.se.ghostDismissed.set(false);
      } else {
        this.clearGhostCompletion(false);
      }
    } else {
      this.clearGhostCompletion(false);
    }
    return true;
  }

  nextInlineCompletion(): boolean {
    const candidates = this.se.ghostCandidates();
    if (candidates.length <= 1 || !this.se.render.activeGhostText()) {
      return false;
    }
    this.se.ghostCandidateIndex.update((i) => (i + 1) % candidates.length);
    return true;
  }

  prevInlineCompletion(): boolean {
    const candidates = this.se.ghostCandidates();
    if (candidates.length <= 1 || !this.se.render.activeGhostText()) {
      return false;
    }
    this.se.ghostCandidateIndex.update((i) => (i - 1 + candidates.length) % candidates.length);
    return true;
  }

  dismissInlineCompletion(): boolean {
    const hadGhost = Boolean(this.se.render.activeGhostText() || this.se.ghostActiveRequestId);
    this.clearGhostCompletion(true);
    return hadGhost;
  }

  resetHippieSession(): void {
    if (this.se.activeHippieSession() !== null) {
      this.se.activeHippieSession.set(null);
    }
  }

  toggleCompletionDocs(): void {
    this.se.completionDocsVisible.update((v) => !v);
  }

  onCompletionIndexChange(index: number): void {
    const len = this.se.completionItems().length;
    if (len === 0) return;
    this.se.completionIndex.set(Math.max(0, Math.min(len - 1, index)));
  }

  cancelAutoPopupTimer(): void {
    if (this.se.autoPopupTimer !== null) {
      clearTimeout(this.se.autoPopupTimer);
      this.se.autoPopupTimer = null;
    }
  }
}
