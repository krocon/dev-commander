import { Injectable, untracked } from '@angular/core';
import {
  BufferSummary,
  EditOperation,
  EditorViewId,
  LanguageId,
  LineEnding,
  ViewportFrame,
  detectLanguageFromPath,
} from '../editor-backend.models';
import { EditorGitFileStatus, EditorReadOnlySnapshot } from '../editor-intelligence.models';
import type { EncodingSelectionEvent } from '../editor-pickers.component';
import { READ_ONLY_ALLOWED_OPS } from '../editor-render.helper';
import type { EditorImageMetrics } from '../editor-image-viewer.component';
import { isRasterImagePath } from '../preview-images';
import { SuperEditorHost } from './editor-host.token';

@Injectable()
export class EditorBuffersService {
  private se!: SuperEditorHost;

  attach(host: SuperEditorHost): void {
    this.se = host;
  }

  tabGitStatus(tab: BufferSummary): EditorGitFileStatus {
    const rawPath = tab.path;
    if (!rawPath) {
      return 'clean';
    }
    const gitMap = this.se.gitFileStatuses();
    if (gitMap.size === 0) {
      return 'clean';
    }
    const norm = rawPath.replace(/\\/g, '/').replace(/\/+$/, '');
    const direct = gitMap.get(rawPath) ?? gitMap.get(norm);
    if (direct) {
      return direct;
    }
    for (const [key, status] of gitMap) {
      if (status !== 'untracked') {
        continue;
      }
      const prefix = key.endsWith('/') ? key : `${key}/`;
      if (norm.startsWith(prefix)) {
        return 'untracked';
      }
    }
    return 'clean';
  }

  tabGitStatusLabel(status: EditorGitFileStatus): string {
    switch (status) {
      case 'modified':
        return 'Modified in Git';
      case 'added':
        return 'Added in Git';
      case 'untracked':
        return 'Unversioned in Git';
      case 'conflict':
        return 'Git merge conflict';
      case 'deleted':
        return 'Deleted in Git';
      case 'ignored':
        return 'Ignored by Git';
      case 'renamed':
        return 'Renamed in Git';
      default:
        return '';
    }
  }

  tabTooltip(tab: BufferSummary, status: EditorGitFileStatus): string {
    const base = tab.path ?? tab.title;
    if (status === 'clean') {
      return base;
    }
    return `${base} (${this.tabGitStatusLabel(status)})`;
  }

  isTabPinned(bufferId: string): boolean {
    return this.se.pinnedTabIds().includes(bufferId);
  }

  pinTab(bufferId: string): void {
    this.se.pinnedTabIds.update((prev) =>
      prev.includes(bufferId) ? prev.filter((id) => id !== bufferId) : [...prev, bufferId],
    );
    if (this.se.previewBufferId() === bufferId) {
      this.se.previewBufferId.set(null);
    }
  }

  promotePreviewTab(bufferId: string): void {
    if (this.se.previewBufferId() === bufferId) {
      this.se.previewBufferId.set(null);
    }
  }

  async openPreviewFile(path: string, initialText = ''): Promise<BufferSummary> {
    const prevPreview = this.se.previewBufferId();
    const existing = this.se.buffers().find((b) => b.path === path);
    if (existing) {
      await this.selectBuffer(existing.id);
      return existing;
    }
    if (prevPreview && !this.isTabPinned(prevPreview)) {
      const prevBuf = this.se.buffers().find((b) => b.id === prevPreview);
      if (prevBuf && !prevBuf.dirty) {
        await this.se.backend.closeBuffer(prevPreview);
      }
    }
    const summary = await this.openBackendBuffer(path, initialText);
    this.se.previewBufferId.set(summary.id);
    await this.se.intellisenseSvc.refreshBufferList();
    await this.selectBuffer(summary.id);
    return summary;
  }

  onActiveImageMetricsChange(metrics: EditorImageMetrics): void {
    if (!this.se.render.isImageActiveBuffer()) {
      return;
    }
    this.se.activeImageMetrics.set(metrics);
    this.se.activeImageMetricsChange.emit(metrics);
  }

  async reopenClosedTab(): Promise<void> {
    const rec = this.se.closedTabStack.pop();
    if (!rec) return;
    const summary =
      rec.path && isRasterImagePath(rec.path)
        ? await this.openBackendBuffer(rec.path, undefined, false)
        : await this.se.backend.createBuffer({
            title: rec.title,
            path: rec.path,
            text: rec.text,
            language: rec.language,
          });
    await this.se.intellisenseSvc.refreshBufferList();
    await this.selectBuffer(summary.id);
  }

  openBackendBuffer(
    path: string,
    initialText?: string,
    includeInitialText = true,
  ): Promise<BufferSummary> {
    if (!this.se.detectEditorConfig()) {
      return this.se.backend.openBuffer(path, initialText, false);
    }
    return includeInitialText
      ? this.se.backend.openBuffer(path, initialText)
      : this.se.backend.openBuffer(path);
  }

  async openBuffer(path: string, initialText = ''): Promise<void> {
    const summary = await this.openBackendBuffer(path, initialText);
    await this.se.intellisenseSvc.refreshBufferList();
    await this.selectBuffer(summary.id);
  }

  /**
   * Opens `snapshot.text` as a read-only tab without a file path (e.g. a Git revision). The tab
   * can neither be unlocked nor saved: it never becomes dirty, never asks to save on close and
   * never writes to a file on disk.
   */
  async openReadOnlySnapshot(snapshot: EditorReadOnlySnapshot): Promise<BufferSummary> {
    const locked = this.se.lockedSnapshotHints;
    // Same title and same hint: the same snapshot was opened before. A snapshot of another file
    // with the same name keeps its own tab.
    const stale = this.se
      .buffers()
      .find((b) => b.title === snapshot.title && locked.get(b.id) === snapshot.hint);
    if (stale) {
      await this.closeTab(stale.id, { force: true });
    }
    const summary = await this.se.backend.createBuffer({
      title: snapshot.title,
      path: null,
      text: snapshot.text,
      language: snapshot.language,
      readOnly: true,
    });
    locked.set(summary.id, snapshot.hint);
    await this.se.intellisenseSvc.refreshBufferList();
    await this.selectBuffer(summary.id);
    return summary;
  }

  async openFileAt(
    path: string,
    line = 1,
    column = 1,
    initialText?: string,
  ): Promise<BufferSummary> {
    const norm = path.replace(/\\/g, '/');
    const existing = this.se
      .buffers()
      .find((b) => (b.path ?? '').replace(/\\/g, '/') === norm || b.id === path);
    let targetId: string;
    if (existing) {
      targetId = existing.id;
      await this.selectBuffer(targetId);
    } else {
      const summary = await this.openBackendBuffer(path, initialText);
      await this.se.intellisenseSvc.refreshBufferList();
      targetId = summary.id;
      await this.selectBuffer(targetId);
    }
    if (line > 1 || column > 1) {
      await this.goToPosition(line, column);
    } else {
      queueMicrotask(() => this.se.pointerSvc.focusImeInput());
    }
    return this.se.buffers().find((b) => b.id === targetId) ?? this.se.buffers()[0];
  }

  /**
   * Opens `path` as a fallback for an editor that shows nothing yet. Unlike `openFileAt` it never
   * takes the active tab from a buffer that was opened while `path` was still loading: the
   * fallback then stays a background tab. Returns the buffer only when it became the active one.
   */
  async openFallbackFile(path: string): Promise<BufferSummary | null> {
    if (this.se.buffers().length > 0) {
      return null;
    }
    const summary = await this.openBackendBuffer(path);
    await this.se.intellisenseSvc.refreshBufferList();
    const active = this.se.activeBufferId();
    if (active && active !== summary.id) {
      return null;
    }
    await this.selectBuffer(summary.id);
    queueMicrotask(() => this.se.pointerSvc.focusImeInput());
    return this.se.buffers().find((b) => b.id === summary.id) ?? null;
  }

  async goToPosition(line: number, column = 1): Promise<void> {
    const id = this.se.activeBufferId();
    if (!id) return;
    const targetLine = Math.max(1, Math.trunc(line));
    const targetCol = Math.max(1, Math.trunc(column));
    const visible = this.se.render.effectiveVisibleRows();
    const offset = this.se.typewriterScroll() ? Math.floor(visible / 2) : Math.floor(visible / 3);
    const firstLine = Math.max(1, targetLine - offset);
    this.se.primaryFirstLine.set(firstLine);
    await this.se.backend.setCaret(id, { line: targetLine, column: targetCol });
    await this.refreshPrimaryFrame();
    queueMicrotask(() => this.se.pointerSvc.focusImeInput());
  }

  async scrollPrimaryToLine(line: number): Promise<void> {
    const total = this.se.primaryFrame()?.totalLines ?? 1;
    const next = Math.max(1, Math.min(total, Math.trunc(line)));
    if (next === this.se.primaryFirstLine()) return;
    this.se.primaryFirstLine.set(next);
    await this.refreshPrimaryFrame();
  }

  async openSplit(direction: 'horizontal' | 'vertical'): Promise<void> {
    this.se.splitDirection.set(direction);
    if (!this.se.splitEnabled()) {
      await this.toggleSplitView();
    }
  }

  async openFileInRightSplit(path: string, initialText?: string): Promise<BufferSummary> {
    const norm = path.replace(/\\/g, '/');
    const existing = this.se
      .buffers()
      .find((b) => (b.path ?? '').replace(/\\/g, '/') === norm || b.id === path);
    let targetId: string;
    if (existing) {
      targetId = existing.id;
    } else {
      const summary = await this.openBackendBuffer(path, initialText);
      await this.se.intellisenseSvc.refreshBufferList();
      targetId = summary.id;
    }
    if (!this.se.activeBufferId()) {
      await this.selectBuffer(targetId);
    }
    this.se.splitDirection.set('horizontal');
    this.se.splitEnabled.set(true);
    this.se.secondaryBufferId.set(targetId);
    await this.se.viewportSyncSvc.refreshSecondaryFrame();
    return this.se.buffers().find((b) => b.id === targetId) ?? this.se.buffers()[0];
  }

  /**
   * Saves every unsaved buffer and resolves to how many were saved. `withPathOnly` skips untitled
   * buffers, which would need a Save As target (Git saves before it reads the working tree).
   */
  async saveAllBuffers(options: { readonly withPathOnly?: boolean } = {}): Promise<number> {
    const dirtyBuffers = this.se
      .buffers()
      .filter((b) => b.dirty && !b.readOnly && !b.truncated && (!options.withPathOnly || !!b.path));
    if (dirtyBuffers.length === 0) return 0;
    for (const buf of dirtyBuffers) {
      const saved = await this.se.backend.saveBuffer(buf.id);
      this.se.bufferSaved.emit(saved);
    }
    await this.se.intellisenseSvc.refreshBufferList();
    await this.refreshPrimaryFrame();
    return dirtyBuffers.length;
  }

  async getActiveBufferText(): Promise<string> {
    const id = this.se.activeBufferId();
    if (!id) return '';
    return this.se.backend.getBufferText(id);
  }

  async createUntitledBuffer(): Promise<void> {
    const count = this.se.buffers().length + 1;
    const summary = await this.se.backend.createBuffer({
      title: `untitled-${count}.ts`,
      text: '',
      language: 'typeScript',
    });
    await this.se.intellisenseSvc.refreshBufferList();
    await this.selectBuffer(summary.id);
    queueMicrotask(() => this.se.pointerSvc.focusImeInput());
  }

  async onTabSelect(bufferId: string): Promise<void> {
    await this.selectBuffer(bufferId);
    queueMicrotask(() => this.se.pointerSvc.focusImeInput());
  }

  async selectBuffer(bufferId: string): Promise<void> {
    if (this.se.pendingCoalescedInput !== null) {
      await this.se.imeInputSvc.flushCoalescedInputNow();
    }
    const prevId = this.se.activeBufferId();
    if (prevId && prevId !== bufferId) {
      this.se.bufferScrollPositions.set(prevId, {
        firstLine: this.se.primaryFirstLine(),
        firstCol: this.se.primaryFirstCol(),
      });
      const prevBuf = this.se.buffers().find((b) => b.id === prevId);
      const naturalPrevReadOnly = Boolean(prevBuf?.truncated || prevBuf?.readOnly);
      if (this.se.readOnly() !== naturalPrevReadOnly) {
        this.se.bufferReadOnlyOverrides.set(prevId, this.se.readOnly());
      }
    }
    this.se.viewportSyncSvc.detachDerivedSubscription();
    this.se.aiInlineSvc.cancelAutoPopupTimer();
    this.se.aiInlineSvc.cancelPendingInlineCompletion();
    this.se.aiInlineSvc.clearNextEditProposal();
    if (this.se.caretIntelligenceTimer !== null) {
      clearTimeout(this.se.caretIntelligenceTimer);
      this.se.caretIntelligenceTimer = null;
    }
    this.se.activeBufferId.set(bufferId);
    this.se.viewportStructureSvc.onBufferSelected();
    this.se.activeBufferFullText.set('');
    const savedScroll = this.se.bufferScrollPositions.get(bufferId);
    this.se.primaryFirstLine.set(savedScroll?.firstLine ?? 1);
    this.se.primaryFirstCol.set(savedScroll?.firstCol ?? 0);
    this.se.collapsedFoldStarts.set(new Set());
    this.se.backendFoldRanges.set([]);
    this.se.lspFoldRanges.set([]);
    this.se.documentHighlights.set([]);
    this.se.linkedEditingRanges.set([]);
    this.se.documentLinks.set([]);
    this.se.selectionRangeHistory = [];
    this.se.primaryBracketSpans.set([]);
    this.se.primaryMatchingBracket.set(null);
    this.se.secondaryMatchingBracket.set(null);
    this.se.minimapLinesState.set([]);
    this.se.activeHunkPeek.set(null);
    this.se.peekLocations.set([]);
    this.se.peekAnchorLine.set(null);
    this.se.completionOpen.set(false);
    this.se.completionSvc.dismissSnippetSession();
    this.se.aiInlineSvc.clearGhostCompletion(false);
    this.se.hoverCard.set(null);
    this.se.hoverAnchorLeftPx.set(null);
    this.se.hoverAnchorTopPx.set(null);
    this.se.signatureHelp.set(null);
    this.se.codeActionsOpen.set(false);
    this.se.activeCodeActions.set([]);
    await this.se.intellisenseSvc.refreshBufferList();
    const targetBuf = this.se.buffers().find((b) => b.id === bufferId);
    const targetIsImage = Boolean(
      targetBuf && isRasterImagePath(targetBuf.path ?? targetBuf.title),
    );
    if (targetIsImage) {
      this.se.readOnly.set(true);
      this.se.readOnlyHint.set(null);
      this.se.findOpen.set(false);
      this.se.replaceOpen.set(false);
      this.se.searchMatches.set([]);
    } else if (targetBuf?.truncated || targetBuf?.readOnly) {
      this.se.readOnly.set(true);
      this.se.readOnlyHint.set(
        this.se.lockedSnapshotHints.get(bufferId) ??
          targetBuf.largeFileWarning ??
          'Buffer is opened in read-only mode to prevent data loss.',
      );
    } else {
      const manualOverride = this.se.bufferReadOnlyOverrides.get(bufferId) ?? false;
      this.se.readOnly.set(manualOverride);
      this.se.readOnlyHint.set(null);
    }
    await this.refreshPrimaryFrame();
    if (!targetIsImage) {
      await this.se.viewportSyncSvc.attachDerivedSubscription(bufferId);
    }
    await this.se.viewportSyncSvc.refreshDeferredMetadata();
    if (!this.se.destroyed) {
      this.se.activeBufferChange.emit(this.se.render.activeBuffer());
    }
    if (this.se.findOpen() && this.se.searchQuery()) {
      await this.se.searchA11ySvc.runSearch();
    }
  }

  async closeTab(
    bufferId: string,
    options?: { readonly force?: boolean; readonly skipHistory?: boolean },
  ): Promise<boolean> {
    const closing = this.se.buffers().find((b) => b.id === bufferId);
    if (closing?.dirty && !options?.force) {
      this.se.pendingDirtyCloseIds.set([bufferId]);
      return false;
    }
    // A locked snapshot must not come back as an editable buffer through "Reopen Closed Tab".
    const snapshot = this.se.lockedSnapshotHints.delete(bufferId);
    if (
      closing &&
      !snapshot &&
      !options?.skipHistory &&
      !closing.largeFileProfile?.disableFullTextSync
    ) {
      try {
        const text = await this.se.backend.getBufferText(bufferId);
        this.se.closedTabStack.push({
          title: closing.title,
          path: closing.path,
          text,
          language: closing.language,
        });
        if (this.se.closedTabStack.length > 20) this.se.closedTabStack.shift();
      } catch {
        // Ignore if already removed.
      }
    }
    if (this.se.derivedSubscribedBufferId === bufferId) {
      this.se.viewportSyncSvc.detachDerivedSubscription();
    }
    this.se.bufferScrollPositions.delete(bufferId);
    this.se.bufferReadOnlyOverrides.delete(bufferId);
    this.se.pendingDirtyCloseIds.update((prev) => prev.filter((id) => id !== bufferId));
    this.se.pinnedTabIds.update((prev) => prev.filter((id) => id !== bufferId));
    this.se.secondaryOnlyBufferIds.update((prev) => prev.filter((id) => id !== bufferId));
    this.se.fileTypeOverrides.update((prev) => {
      if (!Object.prototype.hasOwnProperty.call(prev, bufferId)) return prev;
      const copy = { ...prev };
      delete copy[bufferId];
      return copy;
    });
    if (this.se.previewBufferId() === bufferId) this.se.previewBufferId.set(null);

    await this.se.backend.closeBuffer(bufferId);
    const remaining = await this.se.backend.listBuffers();
    this.se.buffers.set(remaining);
    if (this.se.activeBufferId() === bufferId) {
      const moved = new Set(this.se.secondaryOnlyBufferIds());
      const next = remaining.find((b) => !moved.has(b.id)) ?? remaining[0] ?? null;
      this.se.activeBufferId.set(next?.id ?? null);
      if (next) {
        await this.selectBuffer(next.id);
      } else {
        this.resetEmptyEditorOverlays();
        this.se.activeBufferChange.emit(null);
      }
    }
    if (this.se.secondaryBufferId() === bufferId) {
      this.se.secondaryBufferId.set(remaining[1]?.id ?? remaining[0]?.id ?? null);
      await this.se.viewportSyncSvc.refreshSecondaryFrame();
    }
    return true;
  }

  cancelPendingDirtyClose(): void {
    this.se.pendingDirtyCloseIds.set([]);
  }

  async discardPendingDirtyClose(): Promise<void> {
    const ids = [...this.se.pendingDirtyCloseIds()];
    this.se.pendingDirtyCloseIds.set([]);
    for (const id of ids) {
      await this.closeTab(id, { force: true });
    }
  }

  async saveAndClosePendingDirtyClose(): Promise<void> {
    const ids = [...this.se.pendingDirtyCloseIds()];
    this.se.pendingDirtyCloseIds.set([]);
    for (const id of ids) {
      await this.saveBufferById(id);
      await this.closeTab(id, { force: true });
    }
  }

  async closeAllBuffers(
    includePinned = true,
    options?: { readonly force?: boolean; readonly clearHistory?: boolean },
  ): Promise<void> {
    const force = options?.force ?? true;
    const clearHistory = options?.clearHistory ?? true;
    const targets = includePinned
      ? [...this.se.buffers()]
      : this.se.render.orderedBuffers().filter((b) => !this.isTabPinned(b.id));
    await this.closeTargetBuffers(targets, { force, skipHistory: clearHistory });
    if (clearHistory) {
      this.se.closedTabStack.length = 0;
      this.se.bufferScrollPositions.clear();
      this.se.bufferReadOnlyOverrides.clear();
    }
    if (this.se.buffers().length === 0) {
      this.se.splitEnabled.set(false);
      this.se.activeBufferId.set(null);
      this.se.secondaryBufferId.set(null);
      this.se.secondaryFrame.set(null);
      this.resetEmptyEditorOverlays();
      this.se.activeBufferChange.emit(null);
    }
  }

  async closeTargetBuffers(
    targets: readonly BufferSummary[],
    options?: { readonly force?: boolean; readonly skipHistory?: boolean },
  ): Promise<void> {
    const dirtyIds: string[] = [];
    for (const target of targets) {
      if (target.dirty && !options?.force) {
        dirtyIds.push(target.id);
      } else {
        await this.closeTab(target.id, { force: true, skipHistory: options?.skipHistory });
      }
    }
    if (dirtyIds.length > 0) {
      this.se.pendingDirtyCloseIds.set(dirtyIds);
    }
  }

  resetEmptyEditorOverlays(): void {
    this.se.primaryFrame.set(null);
    this.se.activeBufferFullText.set('');
    this.se.primaryFirstLine.set(1);
    this.se.primaryFirstCol.set(0);
    this.se.minimapLinesState.set([]);
    this.se.collapsedFoldStarts.set(new Set());
    this.se.backendFoldRanges.set([]);
    this.se.lspFoldRanges.set([]);
    this.se.documentHighlights.set([]);
    this.se.linkedEditingRanges.set([]);
    this.se.documentLinks.set([]);
    this.se.selectionRangeHistory = [];
    this.se.primaryBracketSpans.set([]);
    this.se.searchMatches.set([]);
    this.se.activeHunkPeek.set(null);
    this.se.peekLocations.set([]);
    this.se.peekAnchorLine.set(null);
    this.se.hoverCard.set(null);
    this.se.hoverAnchorLeftPx.set(null);
    this.se.hoverAnchorTopPx.set(null);
    this.se.signatureHelp.set(null);
    this.se.codeActionsOpen.set(false);
    this.se.activeCodeActions.set([]);
    this.se.completionOpen.set(false);
    this.se.readOnly.set(false);
    this.se.readOnlyHint.set(null);
  }

  async toggleSplitView(): Promise<void> {
    this.se.aiInlineSvc.cancelAutoPopupTimer();
    if (this.se.completionOpen()) {
      this.se.aiInlineSvc.closeCompletionPopup();
    }
    this.se.hoverCard.set(null);
    this.se.signatureHelp.set(null);
    const next = !this.se.splitEnabled();
    this.se.splitEnabled.set(next);
    if (next) {
      const list = this.se.buffers();
      const alt = list.find((b) => b.id !== this.se.activeBufferId()) ?? list[0] ?? null;
      this.se.secondaryBufferId.set(alt?.id ?? null);
      await this.se.viewportSyncSvc.refreshSecondaryFrame();
    } else {
      this.se.secondaryOnlyBufferIds.set([]);
    }
  }

  async splitAndMove(tab: BufferSummary, direction: 'horizontal' | 'vertical'): Promise<void> {
    this.se.splitDirection.set(direction);
    this.se.splitEnabled.set(true);
    this.se.secondaryBufferId.set(tab.id);
    const other = this.se.buffers().find((b) => b.id !== tab.id) ?? null;
    if (other) {
      this.se.secondaryOnlyBufferIds.update((prev) =>
        prev.includes(tab.id) ? prev : [...prev, tab.id],
      );
      if (this.se.activeBufferId() === tab.id) {
        await this.selectBuffer(other.id);
      }
    }
    await this.se.viewportSyncSvc.refreshSecondaryFrame();
  }

  async restoreMovedSecondaryBuffer(): Promise<void> {
    const secId = this.se.secondaryBufferId();
    if (!secId) return;
    this.se.secondaryOnlyBufferIds.update((prev) => prev.filter((id) => id !== secId));
    await this.selectBuffer(secId);
  }

  toggleReadOnly(): void {
    const active = this.se.render.activeBuffer();
    if (active && isRasterImagePath(active.path ?? active.title)) {
      this.se.readOnly.set(true);
      this.se.readOnlyHint.set(null);
      return;
    }
    if (active?.truncated) {
      this.se.readOnly.set(true);
      this.se.readOnlyHint.set(
        active.largeFileWarning ??
          'Truncated large-file preview is locked read-only to prevent overwriting the full file on disk.',
      );
      return;
    }
    const lockedHint = active ? this.se.lockedSnapshotHints.get(active.id) : undefined;
    if (lockedHint) {
      this.se.readOnly.set(true);
      this.se.readOnlyHint.set(lockedHint);
      return;
    }
    const next = !this.se.readOnly();
    this.se.readOnly.set(next);
    if (!next) {
      this.se.readOnlyHint.set(null);
    }
    if (active) {
      this.se.bufferReadOnlyOverrides.set(active.id, next);
      void this.se.backend.setReadOnly?.(active.id, next).then((f) => {
        if (f) this.se.primaryFrame.set(f);
      });
      this.se.menusTabsSvc.emitTabAction('toggleReadOnly', active, next ? 'readonly' : 'writable');
    }
  }

  reenableLargeFileFeatures(): void {
    const id = this.se.activeBufferId();
    if (id) {
      this.se.largeFileBannerDismissed.add(id);
    }
    this.se.largeFileMode.set(false);
    if (this.se.savedBeforeLargeFile) {
      this.se.minimapEnabled.set(this.se.savedBeforeLargeFile.minimap);
      this.se.wordWrap.set(this.se.savedBeforeLargeFile.wordWrap);
      this.se.stickyScrollEnabled.set(this.se.savedBeforeLargeFile.sticky);
      this.se.showInlayHints.set(this.se.savedBeforeLargeFile.inlay);
      this.se.showCodeLens.set(this.se.savedBeforeLargeFile.codeLens);
      this.se.savedBeforeLargeFile = null;
    }
  }

  onResumeFollow(): void {
    this.se.followPaused.set(false);
    this.se.followPausedChange.emit(false);
    this.se.resumeFollow.emit();
  }

  hasFileTypeOverride(bufferId: string): boolean {
    return Object.prototype.hasOwnProperty.call(this.se.fileTypeOverrides(), bufferId);
  }

  openActiveFileTypePicker(): void {
    const id = this.se.activeBufferId();
    if (!id) return;
    this.se.encodingPickerOpen.set(false);
    this.se.fileTypePickerBufferId.set(this.se.fileTypePickerBufferId() === id ? null : id);
  }

  openFileTypePicker(bufferId: string): void {
    this.se.encodingPickerOpen.set(false);
    this.se.fileTypePickerBufferId.set(bufferId);
  }

  async applyFileTypeOverride(bufferId: string, language: LanguageId): Promise<void> {
    this.se.fileTypePickerBufferId.set(null);
    this.se.fileTypeOverrides.update((prev) => ({ ...prev, [bufferId]: language }));
    const frame = await this.se.backend.setLanguage?.(bufferId, language);
    await this.se.intellisenseSvc.refreshBufferList();
    if (bufferId === this.se.activeBufferId()) {
      if (frame) {
        this.se.primaryFrame.set(frame);
      } else {
        await this.refreshPrimaryFrame();
      }
    }
    if (bufferId === this.se.secondaryBufferId() && this.se.splitEnabled()) {
      await this.se.viewportSyncSvc.refreshSecondaryFrame();
    }
    const target = this.se.buffers().find((b) => b.id === bufferId);
    if (target) {
      this.se.menusTabsSvc.emitTabAction('overrideFileType', target, language);
    }
  }

  async revertFileTypeOverride(bufferId: string): Promise<void> {
    this.se.fileTypePickerBufferId.set(null);
    const target = this.se.buffers().find((b) => b.id === bufferId);
    if (!target) return;
    const detected = detectLanguageFromPath(target.path ?? target.title);
    this.se.fileTypeOverrides.update((prev) => {
      const copy = { ...prev };
      delete copy[bufferId];
      return copy;
    });
    const frame = await this.se.backend.setLanguage?.(bufferId, detected);
    await this.se.intellisenseSvc.refreshBufferList();
    if (bufferId === this.se.activeBufferId()) {
      if (frame) {
        this.se.primaryFrame.set(frame);
      } else {
        await this.refreshPrimaryFrame();
      }
    }
    this.se.menusTabsSvc.emitTabAction('revertFileTypeOverride', target, detected);
  }

  toggleEncodingPicker(): void {
    this.se.fileTypePickerBufferId.set(null);
    this.se.encodingPickerOpen.update((open) => !open);
  }

  async applyEncodingChange(ev: EncodingSelectionEvent): Promise<void> {
    this.se.encodingPickerOpen.set(false);
    const id = this.se.activeBufferId();
    const active = this.se.render.activeBuffer();
    if (!id || !active) return;
    const frame = await this.se.backend.setEncoding?.(id, ev.encoding, ev.mode);
    await this.se.intellisenseSvc.refreshBufferList();
    if (frame) {
      this.se.primaryFrame.set(frame);
    } else {
      await this.refreshPrimaryFrame();
    }
    this.se.menusTabsSvc.emitTabAction(
      ev.mode === 'reopen' ? 'reopenWithEncoding' : 'saveWithEncoding',
      active,
      ev.encoding,
    );
  }

  async replaceActiveBufferContent(nextText: string): Promise<void> {
    const id = this.se.activeBufferId();
    if (!id || !this.se.menusTabsSvc.guardWritable()) return;
    let frame: ViewportFrame | undefined;
    if (this.se.backend.replaceAllText) {
      frame = await this.se.backend.replaceAllText(id, nextText);
    } else {
      // Backend without `replaceAllText`: the end of the document is read on demand.
      const lines = (await this.se.backend.getBufferText(id)).split('\n');
      const lastLine = Math.max(1, lines.length);
      const lastCol = (lines[lastLine - 1]?.length ?? 0) + 1;
      frame = await this.se.backend.replaceRange(
        id,
        { line: 1, column: 1 },
        { line: lastLine, column: lastCol },
        nextText,
      );
    }
    if (frame) {
      this.se.primaryFrame.set(frame);
    }
    this.promotePreviewTab(id);
    await this.se.intellisenseSvc.refreshBufferList();
    await this.syncActiveBufferText();
  }

  async saveActiveBuffer(targetPath?: string): Promise<BufferSummary | null> {
    const id = this.se.activeBufferId();
    if (!id) return null;
    return this.saveBufferById(id, targetPath);
  }

  async saveBufferById(bufferId: string, targetPath?: string): Promise<BufferSummary | null> {
    await this.se.imeInputSvc.flushCoalescedInputNow();
    const target = this.se.buffers().find((b) => b.id === bufferId);
    if (target && isRasterImagePath(target.path ?? target.title)) {
      return null;
    }
    if (this.se.lockedSnapshotHints.has(bufferId)) {
      return null;
    }
    const saved = await this.se.backend.saveBuffer(bufferId, targetPath);
    await this.se.intellisenseSvc.refreshBufferList();
    if (this.se.activeBufferId() === bufferId) {
      await this.refreshPrimaryFrame();
      if (
        this.se.render.isMarkdownActiveBuffer() ||
        this.se.render.isSvgActiveBuffer() ||
        this.se.render.isNotebookActiveBuffer()
      ) {
        await this.syncActiveBufferText();
      }
    }
    if (this.se.secondaryBufferId() === bufferId) {
      await this.se.viewportSyncSvc.refreshSecondaryFrame();
    }
    this.se.bufferSaved.emit(saved);
    return saved;
  }

  async reloadBufferContent(bufferId: string, diskText: string): Promise<BufferSummary | null> {
    if (!this.se.backend.reloadBuffer) {
      return null;
    }
    const updated = await this.se.backend.reloadBuffer(bufferId, diskText);
    await this.se.intellisenseSvc.refreshBufferList();
    if (this.se.activeBufferId() === bufferId) {
      await this.refreshPrimaryFrame();
      await this.syncActiveBufferText();
    }
    if (this.se.secondaryBufferId() === bufferId) {
      await this.se.viewportSyncSvc.refreshSecondaryFrame();
    }
    return updated;
  }

  onNotebookSaved(serializedJson: string): void {
    const id = this.se.activeBufferId();
    if (!id) return;
    void this.reloadBufferContent(id, serializedJson);
  }

  /**
   * Reloads the buffer only if it is still open and has no unsaved changes; resolves to `false`
   * otherwise. Check and reload form one task of the edit queue, so no keystroke can land
   * between the two.
   */
  async reloadBufferContentIfClean(bufferId: string, diskText: string): Promise<boolean> {
    let clean = false;
    await this.se.viewportSyncSvc.enqueueEdit(async () => {
      const buffers = await this.se.backend.listBuffers();
      clean = buffers.some((b) => b.id === bufferId && !b.dirty);
      if (clean) {
        await this.reloadBufferContent(bufferId, diskText);
      }
    });
    return clean;
  }

  async getOpenBuffersSnapshot(): Promise<readonly BufferSummary[]> {
    return this.se.backend.listBuffers();
  }

  async getBufferText(bufferId: string): Promise<string> {
    return this.se.backend.getBufferText(bufferId);
  }

  async executeOperation(
    op: EditOperation,
    pane: EditorViewId = this.se.activePane(),
  ): Promise<void> {
    await this.se.viewportSyncSvc.enqueueEdit(async () => {
      const id = this.se.pointerSvc.bufferIdForPane(pane);
      if (!id) return;
      if (op === 'expandWordSelection' && pane === 'primary') {
        const expanded = await this.se.intellisenseSvc.expandSelection();
        if (expanded) {
          return;
        }
      }
      if (!READ_ONLY_ALLOWED_OPS.has(op) && !this.se.menusTabsSvc.guardWritable()) return;
      const frame = await this.se.backend.runOperation(
        id,
        op,
        this.se.pointerSvc.viewIdForPane(pane),
      );
      if (READ_ONLY_ALLOWED_OPS.has(op)) {
        this.se.pointerSvc.setFrameForPane(pane, frame);
      } else {
        this.se.viewportSyncSvc.applyMutatedFrame(pane, id, frame);
      }
    });
  }

  async deleteSelectionOrForwardChar(pane: EditorViewId = this.se.activePane()): Promise<void> {
    const id = this.se.pointerSvc.bufferIdForPane(pane);
    if (!id || !this.se.menusTabsSvc.guardWritable()) return;
    const viewId = this.se.pointerSvc.viewIdForPane(pane);
    await this.se.viewportSyncSvc.enqueueEdit(async () => {
      const f = await this.se.backend.deleteForward(id, viewId);
      this.se.viewportSyncSvc.applyMutatedFrame(pane, id, f);
    });
  }

  async cycleLineEnding(): Promise<void> {
    const id = this.se.activeBufferId();
    const cur = this.se.primaryFrame()?.lineEnding ?? 'lf';
    if (!id) return;
    const next: LineEnding = cur === 'lf' ? 'crlf' : cur === 'crlf' ? 'cr' : 'lf';
    const frame = await this.se.backend.setLineEnding(id, next);
    this.se.primaryFrame.set(frame);
    await this.se.intellisenseSvc.refreshBufferList();
  }

  async toggleIndentStyle(): Promise<void> {
    const id = this.se.activeBufferId();
    const cur = this.se.primaryFrame()?.indentStyle ?? { useTabs: false, size: 2 };
    if (!id) return;
    const nextSize = cur.size === 2 ? 4 : cur.size === 4 ? 8 : 2;
    const next = cur.useTabs
      ? { useTabs: false, size: nextSize }
      : { useTabs: true, size: cur.size };
    const frame = await this.se.backend.setIndentStyle(id, next, next.size);
    this.se.pointerSvc.setFrameForPane('primary', frame);
    await this.se.intellisenseSvc.refreshBufferList();
  }

  async setActiveTabSize(tabSize: number, useTabs?: boolean): Promise<void> {
    const id = this.se.activeBufferId();
    const cur = this.se.primaryFrame()?.indentStyle ?? {
      useTabs: !this.se.insertSpaces(),
      size: this.se.defaultTabSize(),
    };
    if (!id) return;
    const clamped = Math.max(1, Math.min(16, Math.round(tabSize)));
    const nextStyle = {
      useTabs: useTabs ?? cur.useTabs,
      size: clamped,
    };
    await this.se.viewportSyncSvc.enqueueEdit(async () => {
      const currentFrame = this.se.primaryFrame();
      if (
        this.se.activeBufferId() === id &&
        currentFrame?.tabSize === clamped &&
        currentFrame.indentStyle.useTabs === nextStyle.useTabs
      ) {
        return;
      }
      const frame = await this.se.backend.setIndentStyle(id, nextStyle, clamped);
      if (this.se.activeBufferId() === id) {
        this.se.pointerSvc.setFrameForPane('primary', frame);
      }
    });
    await this.se.intellisenseSvc.refreshBufferList();
  }

  /**
   * Refreshes the full-text mirror in `activeBufferFullText`. Only a buffer for which
   * `maintainsFullTextMirror()` holds has one (Markdown/SVG preview, a backend without folds).
   * For every other buffer the signal stays empty, so the many discrete edit actions that call
   * this never transfer the document; whoever needs text there reads the ViewportFrame or
   * fetches on demand (`ensureIntelligenceText`, `getTextContext`).
   */
  async syncActiveBufferText(): Promise<void> {
    const id = this.se.activeBufferId();
    if (!id || !this.se.viewportSyncSvc.maintainsFullTextMirror(id)) {
      this.se.activeBufferFullText.set('');
      return;
    }
    const text = await this.se.backend.getBufferText(id);
    // A tab switch while the text was loading must not leave it behind for the next buffer.
    if (this.se.activeBufferId() === id) {
      this.se.activeBufferFullText.set(text);
    }
  }

  async refreshPrimaryFrame(): Promise<void> {
    const id = this.se.activeBufferId();
    if (!id) return;
    const frame = await this.se.backend.getViewportFrame(
      id,
      this.se.primaryFirstLine(),
      this.se.render.effectiveVisibleRows(),
      this.se.render.effectiveWordWrap() ? 0 : this.se.primaryFirstCol(),
      this.se.render.frameRequestCols(),
      'primary',
    );
    this.se.pointerSvc.setFrameForPane('primary', frame);
    if (frame.viewportBrackets === undefined) {
      void this.se.viewportSyncSvc.refreshViewportBrackets('primary');
    }
  }
}
