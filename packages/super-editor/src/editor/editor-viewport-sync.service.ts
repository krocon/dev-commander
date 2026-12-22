import { Injectable, afterNextRender } from '@angular/core';
import {
  BufferSummary,
  CreateBufferOptions,
  EditorDerivedEvent,
  EditorViewId,
  ViewportFrame,
} from '../editor-backend.models';
import { isUnsupportedBinaryPath } from '../preview-images';
import { SuperEditorHost } from './editor-host.token';

export const MAX_SEARCH_PREFILL_LENGTH = 200;

@Injectable()
export class EditorViewportSyncService {
  private se!: SuperEditorHost;

  attach(host: SuperEditorHost): void {
    this.se = host;
  }

  async ensureCaretVisible(
    lineNumber: number,
    column?: number,
    pane: EditorViewId = 'primary',
  ): Promise<void> {
    const first = pane === 'secondary' ? this.se.secondaryFirstLine() : this.se.primaryFirstLine();
    const visible = this.se.render.effectiveVisibleRows();
    let changed = false;

    if (pane === 'primary' && this.se.typewriterScroll()) {
      const centered = Math.max(1, lineNumber - Math.floor(visible / 2));
      if (centered !== first) {
        this.se.primaryFirstLine.set(centered);
        changed = true;
      }
    } else if (lineNumber < first) {
      if (pane === 'secondary') this.se.secondaryFirstLine.set(lineNumber);
      else this.se.primaryFirstLine.set(lineNumber);
      changed = true;
    } else if (lineNumber > this.se.scrollRange.lastFullyVisibleLine(pane)) {
      // Count what actually fits (CodeLens rows etc.), not the fetched overscan rows.
      const targetFirst = this.se.scrollRange.firstLineForBottom(lineNumber, pane);
      if (targetFirst !== first) {
        if (pane === 'secondary') this.se.secondaryFirstLine.set(targetFirst);
        else this.se.primaryFirstLine.set(targetFirst);
        changed = true;
      }
    }

    // Horizontal ensureCaretVisible when word wrap is off
    if (!this.se.render.effectiveWordWrap() && column !== undefined) {
      const firstCol =
        pane === 'secondary' ? this.se.secondaryFirstCol() : this.se.primaryFirstCol();
      const visCols =
        pane === 'secondary'
          ? this.se.render.secondaryVisibleCols()
          : this.se.render.primaryVisibleCols();
      const col0 = Math.max(0, column - 1);
      const margin = Math.min(6, Math.floor(visCols / 5));
      let nextFirstCol = firstCol;
      if (col0 < firstCol + margin) {
        nextFirstCol = Math.max(0, col0 - margin);
      } else if (col0 >= firstCol + visCols - margin) {
        nextFirstCol = Math.max(0, col0 - visCols + margin + 4);
      }
      if (nextFirstCol !== firstCol) {
        if (pane === 'secondary') this.se.secondaryFirstCol.set(nextFirstCol);
        else this.se.primaryFirstCol.set(nextFirstCol);
        changed = true;
      }
    }

    if (changed) {
      if (pane === 'secondary') await this.refreshSecondaryFrame();
      else await this.se.buffersSvc.refreshPrimaryFrame();
    }
  }

  async bootstrapBuffers(
    seeds: readonly CreateBufferOptions[],
    filePaths: readonly string[] = [],
  ): Promise<void> {
    const existing = await this.se.backend.listBuffers();
    if (filePaths.length > 0) {
      for (const filePath of filePaths) {
        const trimmed = filePath.trim();
        if (
          !trimmed ||
          this.se.openedInitialPaths.has(trimmed) ||
          isUnsupportedBinaryPath(trimmed)
        ) {
          continue;
        }
        this.se.openedInitialPaths.add(trimmed);
        try {
          await this.se.buffersSvc.openBackendBuffer(trimmed, undefined, false);
        } catch {
          // Skip unreadable or binary files during initial bootstrap.
        }
      }
      this.se.defaultWelcomeOnly = false;
    } else if (existing.length === 0 && seeds.length > 0) {
      for (const seed of seeds) {
        await this.se.backend.createBuffer(seed);
      }
      this.se.defaultWelcomeOnly = seeds.length === 1 && seeds[0]?.title === 'welcome.ts';
    } else if (existing.length === 0 && !this.se.allowEmpty()) {
      await this.se.backend.createBuffer({
        title: 'welcome.ts',
        path: 'src/welcome.ts',
        language: 'typeScript',
        text: '// Dev Commander Super-Editor\nexport const greeting: string = "Hello, Dev Commander!";\n',
      });
      this.se.defaultWelcomeOnly = true;
    }
    const list = await this.se.backend.listBuffers();
    this.se.buffers.set(list);
    const first = list[0];
    if (first && !this.se.destroyed) {
      try {
        await this.se.buffersSvc.selectBuffer(first.id);
      } catch {
        // Buffer may have been closed concurrently (e.g. Close Project during bootstrap).
      }
    }
    if (
      !this.se.destroyed &&
      typeof document !== 'undefined' &&
      (!document.activeElement || document.activeElement === document.body)
    ) {
      queueMicrotask(() => this.se.pointerSvc.focusImeInput('primary'));
    }
  }

  async openDeferredInitialPaths(filePaths: readonly string[]): Promise<void> {
    let lastOpened: BufferSummary | null = null;
    const current = this.se.buffers();
    const canReplaceWelcome =
      this.se.defaultWelcomeOnly && current.length === 1 && !current[0].dirty;
    const welcomeId = canReplaceWelcome ? current[0].id : null;

    for (const filePath of filePaths) {
      const trimmed = filePath.trim();
      if (!trimmed || this.se.openedInitialPaths.has(trimmed) || isUnsupportedBinaryPath(trimmed)) {
        continue;
      }
      this.se.openedInitialPaths.add(trimmed);
      try {
        lastOpened = await this.se.buffersSvc.openBackendBuffer(trimmed, undefined, false);
      } catch {
        // Skip unreadable or binary files passed via deferred paths.
      }
    }
    if (lastOpened && welcomeId) {
      await this.se.backend.closeBuffer(welcomeId);
      this.se.defaultWelcomeOnly = false;
    }
    await this.se.intellisenseSvc.refreshBufferList();
    if (lastOpened) {
      await this.se.buffersSvc.selectBuffer(lastOpened.id);
    }
  }

  enqueueEdit(task: () => Promise<void>): Promise<void> {
    if (!this.se.isDrainingCoalesced && this.se.pendingCoalescedInput !== null) {
      this.se.imeInputSvc.drainCoalescedToEditChain();
    }
    const run = async (): Promise<void> => {
      this.se.editInFlightCount += 1;
      try {
        await task();
      } finally {
        this.se.editInFlightCount = Math.max(0, this.se.editInFlightCount - 1);
      }
    };
    const next = this.se.editChain.then(run, run);
    this.se.editChain = next.catch(() => {
      // Keep the edit queue healthy even if an individual operation fails.
    });
    return next;
  }

  syncBufferSummaryFromFrame(bufferId: string, frame: ViewportFrame): void {
    const current = this.se.buffers();
    const idx = current.findIndex((b) => b.id === bufferId);
    if (idx < 0) return;
    const prev = current[idx];
    if (!prev) return;
    const nextBytes = frame.totalBytes ?? prev.totalBytes;
    const nextProfile = frame.largeFileProfile ?? prev.largeFileProfile;
    if (
      prev.dirty === frame.dirty &&
      prev.lineCount === frame.totalLines &&
      prev.totalBytes === nextBytes &&
      prev.lineEnding === frame.lineEnding &&
      prev.encoding === frame.encoding &&
      prev.language === frame.language &&
      prev.readOnly === frame.readOnly &&
      prev.indentStyle.useTabs === frame.indentStyle.useTabs &&
      prev.indentStyle.size === frame.indentStyle.size &&
      prev.largeFileProfile?.tier === nextProfile?.tier
    ) {
      return;
    }
    const updated: BufferSummary = {
      ...prev,
      dirty: frame.dirty,
      lineCount: frame.totalLines,
      totalBytes: nextBytes,
      lineEnding: frame.lineEnding,
      encoding: frame.encoding,
      language: frame.language,
      readOnly: frame.readOnly,
      indentStyle: frame.indentStyle,
      largeFileProfile: nextProfile,
    };
    const nextList = [...current];
    nextList[idx] = updated;
    this.se.buffers.set(nextList);
  }

  detachDerivedSubscription(): void {
    this.se.derivedSubscribeSeq += 1;
    const unsub = this.se.derivedUnsubscribe;
    this.se.derivedUnsubscribe = null;
    this.se.derivedSubscribedBufferId = null;
    if (unsub) {
      try {
        unsub();
      } catch {
        // Ignore teardown races on destroyed channels.
      }
    }
  }

  async attachDerivedSubscription(bufferId: string): Promise<void> {
    this.detachDerivedSubscription();
    if (!this.se.backend.subscribeDerivedEvents || this.se.destroyed) {
      return;
    }
    const seq = ++this.se.derivedSubscribeSeq;
    try {
      const unsub = await this.se.backend.subscribeDerivedEvents(
        bufferId,
        (event) => this.handleDerivedEvent(event),
        {
          firstLine: this.se.primaryFirstLine(),
          visibleRows: this.se.render.effectiveVisibleRows(),
          firstCol: this.se.render.effectiveWordWrap() ? 0 : this.se.primaryFirstCol(),
          visibleCols: this.se.render.frameRequestCols(),
        },
      );
      if (
        this.se.destroyed ||
        this.se.activeBufferId() !== bufferId ||
        seq !== this.se.derivedSubscribeSeq
      ) {
        try {
          unsub();
        } catch {
          // Ignore stale cleanup error.
        }
        return;
      }
      this.se.derivedUnsubscribe = unsub;
      this.se.derivedSubscribedBufferId = bufferId;
    } catch {
      // Fallback to lazy polling if channel subscription is unavailable.
    }
  }

  handleDerivedEvent(event: EditorDerivedEvent): void {
    if (this.se.destroyed || event.bufferId !== this.se.activeBufferId()) {
      return;
    }
    switch (event.kind) {
      case 'foldsUpdated':
        if (!this.se.render.foldingDisabledByProfile()) {
          this.se.backendFoldRanges.set(event.folds);
        }
        break;
      case 'minimapUpdated':
        if (!this.se.render.minimapDisabledByProfile()) {
          this.se.minimapLinesState.set(event.lines);
        }
        break;
      case 'highlightsRefreshed': {
        const cur = this.se.primaryFrame();
        if (
          cur &&
          cur.documentRevision === event.documentRevision &&
          cur.firstLine === event.firstLine &&
          event.spans.length === cur.lines.length
        ) {
          this.se.primaryFrame.set({
            ...cur,
            spans: event.spans.map((row) => [...row]),
          });
        }
        break;
      }
      case 'frameUpdated': {
        const nextVer =
          event.frame.documentRevision !== undefined
            ? event.frame.documentRevision
            : (this.se.bufferVersions.get(event.bufferId) ?? 0) + 1;
        this.se.bufferVersions.set(event.bufferId, nextVer);
        this.se.primaryFrame.set(event.frame);
        if (event.frame.readOnly !== undefined) {
          this.se.readOnly.set(event.frame.readOnly);
        }
        this.syncBufferSummaryFromFrame(event.bufferId, event.frame);
        if (
          this.se.splitEnabled() &&
          this.se.pointerSvc.bufferIdForPane('secondary') === event.bufferId
        ) {
          void this.refreshSecondaryFrame();
        }
        break;
      }
    }
  }

  applyMutatedFrame(pane: EditorViewId, bufferId: string, frame: ViewportFrame): void {
    this.se.caretNavSeq += 1;
    const nextVer =
      frame.documentRevision !== undefined
        ? frame.documentRevision
        : (this.se.bufferVersions.get(bufferId) ?? 0) + 1;
    this.se.bufferVersions.set(bufferId, nextVer);
    const activeNe = this.se.nextEditProposal();
    if (activeNe && activeNe.targetBufferId === bufferId && activeNe.expectedVersion !== nextVer) {
      this.se.aiInlineSvc.clearNextEditProposal();
    }
    this.se.pointerSvc.setFrameForPane(pane, frame);
    this.syncBufferSummaryFromFrame(bufferId, frame);
    this.ensureCaretVisible(frame.caret.line, frame.caret.column, pane);
    this.se.buffersSvc.promotePreviewTab(bufferId);
    this.se.menusTabsSvc.pauseFollowIfActive();
    // If both split panes display the same buffer, refresh the sibling pane live!
    if (
      this.se.splitEnabled() &&
      this.se.pointerSvc.bufferIdForPane('secondary') === this.se.activeBufferId()
    ) {
      if (pane === 'secondary') void this.se.buffersSvc.refreshPrimaryFrame();
      else void this.refreshSecondaryFrame();
    }
    // Only poll brackets if the backend did not already embed viewportBrackets in the frame.
    if (frame.viewportBrackets === undefined) {
      void this.refreshViewportBrackets(pane);
    }
    // When Rust pushes derived folds/minimap/highlights over the channel, avoid polling IPCs
    // during typing unless a Markdown/SVG preview needs live full-text sync.
    if (
      this.se.derivedSubscribedBufferId !== bufferId ||
      this.se.render.isMarkdownActiveBuffer() ||
      this.se.render.isSvgActiveBuffer()
    ) {
      this.se.imeInputSvc.scheduleMetadataRefresh();
    }
    if (pane === 'primary') {
      this.se.aiInlineSvc.scheduleNextEditPrediction();
    }
  }

  async refreshDeferredMetadata(): Promise<void> {
    const id = this.se.activeBufferId();
    if (!id || this.se.destroyed || this.se.render.isImageActiveBuffer()) return;
    const isPushed = this.se.derivedSubscribedBufferId === id;
    if (!isPushed && this.se.backend.getMinimapSlice && this.se.render.minimapVisible()) {
      try {
        const slice = await this.se.backend.getMinimapSlice(id, 600);
        if (!this.se.destroyed && this.se.activeBufferId() === id) {
          this.se.minimapLinesState.set(slice);
        }
      } catch {
        // Ignore if buffer closed concurrently.
      }
    }
    if (!isPushed && !this.se.render.foldingDisabledByProfile() && this.se.backend.getBufferFolds) {
      try {
        const folds = await this.se.backend.getBufferFolds(id);
        if (!this.se.destroyed && this.se.activeBufferId() === id) {
          this.se.backendFoldRanges.set(folds);
        }
      } catch {
        // Ignore if buffer closed concurrently.
      }
    }
    const activePath = this.se.render.activeBuffer()?.path ?? null;
    if (activePath && !this.se.render.lspDisabledByProfile()) {
      if (this.se.intelligence.provideFoldingRanges && !this.se.render.foldingDisabledByProfile()) {
        void this.se.intelligence
          .provideFoldingRanges(activePath)
          .then((lspFolds) => {
            if (!this.se.destroyed && this.se.activeBufferId() === id) {
              this.se.lspFoldRanges.set(
                lspFolds.map((f) => ({
                  startLine: f.startLine,
                  endLine: f.endLine,
                  kind:
                    f.kind === 'comment'
                      ? 'comment'
                      : f.kind === 'imports'
                        ? 'imports'
                        : f.kind === 'region'
                          ? 'region'
                          : 'block',
                  label: f.kind ?? 'region',
                  collapsed: false,
                })),
              );
            }
          })
          .catch(() => undefined);
      }
      if (this.se.intelligence.provideDocumentLinks) {
        void this.se.intelligence
          .provideDocumentLinks(activePath)
          .then((links) => {
            if (!this.se.destroyed && this.se.activeBufferId() === id) {
              this.se.documentLinks.set(links);
            }
          })
          .catch(() => undefined);
      }
      if (
        this.se.intelligence.refreshSemanticTokens &&
        !this.se.render.largeFileProfile().disableSemanticTokens
      ) {
        const semSeq = ++this.se.semanticRefreshSeq;
        const startVer = this.se.bufferVersions.get(id) ?? 0;
        void this.se.intelligence
          .refreshSemanticTokens(activePath)
          .then((updated) => {
            if (
              updated &&
              !this.se.destroyed &&
              semSeq === this.se.semanticRefreshSeq &&
              this.se.activeBufferId() === id &&
              (this.se.bufferVersions.get(id) ?? 0) === startVer
            ) {
              void this.se.buffersSvc.refreshPrimaryFrame();
            }
          })
          .catch(() => undefined);
      }
    }
    // Only materialize full text when Markdown/SVG preview needs it (never during normal code editing).
    if (this.maintainsFullTextMirror(id)) {
      await this.se.buffersSvc.syncActiveBufferText();
    }
  }

  /**
   * Whether `activeBufferFullText` is an actively maintained mirror for `bufferId` (Markdown/SVG
   * split preview, or a backend that neither pushes nor computes folds).
   *
   * `syncActiveBufferText()` fills the signal only while this holds and empties it otherwise, so
   * a buffer without a mirror never has its document transferred by the discrete edit actions
   * that call it. The predicate can still turn false between two syncs (a derived-event
   * subscription arriving), which is why derived render state reads `render.mirroredFullText`
   * and never decides on whether the signal happens to be populated. On-demand consumers
   * (`ensureIntelligenceText`, inline completion and Next-Edit via `getTextContext`) do not write
   * the signal.
   */
  maintainsFullTextMirror(bufferId: string): boolean {
    return (
      !this.se.render.fullTextSyncDisabledByProfile() &&
      (this.se.render.isMarkdownActiveBuffer() ||
        this.se.render.isSvgActiveBuffer() ||
        (!this.se.backend.getBufferFolds && this.se.derivedSubscribedBufferId !== bufferId))
    );
  }

  async refreshViewportBrackets(pane: EditorViewId): Promise<void> {
    if (
      !this.se.bracketColorization() ||
      this.se.render.bracketsDisabledByProfile() ||
      !this.se.backend.getBracketColors
    ) {
      return;
    }
    const id = this.se.pointerSvc.bufferIdForPane(pane);
    const frame = this.se.pointerSvc.frameForPane(pane);
    if (!id || !frame) return;
    try {
      const spans = await this.se.backend.getBracketColors(
        id,
        frame.firstLine,
        Math.max(frame.lines.length, this.se.render.effectiveVisibleRows()),
      );
      if (this.se.destroyed || this.se.pointerSvc.bufferIdForPane(pane) !== id) return;
      if (pane === 'secondary') {
        this.se.secondaryBracketSpans.set(spans);
      } else {
        this.se.primaryBracketSpans.set(spans);
      }
    } catch {
      // Ignore if buffer closed concurrently.
    }
  }

  async readSingleLineSelection(pane?: EditorViewId): Promise<string | null> {
    const targetPane: EditorViewId =
      pane ?? (this.se.splitEnabled() ? this.se.activePane() : 'primary');
    const id = this.se.pointerSvc.bufferIdForPane(targetPane);
    if (!id) return null;
    if (
      (targetPane === 'primary' && this.se.render.isImageActiveBuffer()) ||
      (targetPane === 'secondary' && this.se.render.isImageSecondaryBuffer())
    ) {
      return null;
    }
    const viewId = this.se.pointerSvc.viewIdForPane(targetPane);
    let payload;
    try {
      payload = await this.se.backend.getSelectedText(id, viewId);
    } catch {
      return null;
    }
    if (payload.wholeLine) return null;
    const candidate = payload.segments.find((segment) => segment.length > 0) ?? payload.text;
    if (
      !candidate ||
      candidate.includes('\n') ||
      candidate.includes('\r') ||
      candidate.trim().length === 0 ||
      candidate.length > MAX_SEARCH_PREFILL_LENGTH
    ) {
      return null;
    }
    return candidate;
  }

  scheduleFindInputFocus(): void {
    const focusNow = () => {
      const bar = this.se.findBar();
      if (!bar) return false;
      bar.focusInput(this.se.searchQuery());
      return true;
    };
    if (focusNow()) {
      queueMicrotask(() => {
        focusNow();
      });
      return;
    }
    afterNextRender(
      () => {
        focusNow();
      },
      { injector: this.se.injector },
    );
  }

  async refreshSecondaryFrame(): Promise<void> {
    const id = this.se.secondaryBufferId() ?? this.se.activeBufferId();
    if (!id || !this.se.splitEnabled()) return;
    const frame = await this.se.backend.getViewportFrame(
      id,
      this.se.secondaryFirstLine(),
      Math.max(this.se.render.effectiveVisibleRows(), this.se.scrollRange.secondaryFitRows() + 2),
      this.se.render.effectiveWordWrap() ? 0 : this.se.secondaryFirstCol(),
      this.se.render.effectiveWordWrap()
        ? 4096
        : Math.max(this.se.visibleCols(), this.se.render.secondaryVisibleCols() + 16),
      this.se.pointerSvc.viewIdForPane('secondary'),
    );
    this.se.pointerSvc.setFrameForPane('secondary', frame);
    if (frame.viewportBrackets === undefined) {
      void this.refreshViewportBrackets('secondary');
    }
  }
}
