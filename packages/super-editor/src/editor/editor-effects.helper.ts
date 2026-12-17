import { effect, untracked } from '@angular/core';
import { VimStatusDto } from '../editor-backend.models';
import { buildCompletionAnnouncement, buildLineContextAnnouncement } from '../editor-a11y.helper';
import { SuperEditorHost } from './editor-host.token';

export function registerSuperEditorEffects(se: SuperEditorHost): void {
  effect(() => {
    const seeds = se.initialBuffers();
    const filePaths = se.initialFilePaths();
    if (!se.initialized) {
      se.initialized = true;
      void se.viewportSyncSvc.bootstrapBuffers(seeds, filePaths).finally(() => se.resolveReady());
      return;
    }
    const pendingPaths = filePaths.filter((p) => p.trim() && !se.openedInitialPaths.has(p));
    if (pendingPaths.length > 0) {
      void se.viewportSyncSvc.openDeferredInitialPaths(pendingPaths);
    }
  });
  effect(() => {
    const frame = se.primaryFrame();
    const bufId = se.activeBufferId();
    if (frame && bufId && frame.documentRevision !== undefined) {
      se.searchA11ySvc.syncBufferRevisionFromFrame(bufId, frame);
    }
    if (frame) {
      se.imeInputSvc.syncTextareaFromFrame('primary', frame);
      if (frame.vimState) {
        se.vimStatus.set(frame.vimState);
        se.vimStatusChange.emit(frame.vimState);
      }
    }
    se.activeFrameChange.emit(frame);
  });
  effect(() => {
    // Sticky Scroll headers and HTML/XML tag depths of buffers without a full-text mirror come
    // from the backend: re-evaluate them whenever the viewport, the document, or a setting moves.
    se.viewportStructureSvc.sync();
  });
  effect(() => {
    const secFrame = se.secondaryFrame();
    const secId = se.secondaryBufferId();
    if (secFrame && secId && secFrame.documentRevision !== undefined) {
      se.searchA11ySvc.syncBufferRevisionFromFrame(secId, secFrame);
    }
    if (secFrame) {
      se.imeInputSvc.syncTextareaFromFrame('secondary', secFrame);
    }
  });
  effect(() => {
    // Re-sync hidden textarea window size when screen-reader mode toggles (±3 vs ±25 lines).
    const sr = se.render.effectiveScreenReaderMode();
    const frame = untracked(() => se.primaryFrame());
    if (frame) {
      se.imeInputSvc.syncTextareaFromFrame('primary', frame, sr);
    }
  });
  let lastDefaultTabConfig: string | null = null;
  effect(() => {
    // Sync global defaultTabSize / insertSpaces changes from Settings onto the active buffer.
    const tabSize = se.defaultTabSize();
    const spaces = se.insertSpaces();
    const key = `${tabSize}:${spaces}`;
    if (lastDefaultTabConfig === null) {
      lastDefaultTabConfig = key;
      return;
    }
    if (key === lastDefaultTabConfig) {
      return;
    }
    lastDefaultTabConfig = key;
    untracked(() => {
      void se.buffersSvc.setActiveTabSize(tabSize, !spaces);
    });
  });
  effect(() => {
    // Sync Vim enabled flag onto active backend buffer.
    const enabled = se.vimEnabled();
    const id = se.activeBufferId();
    if (!id || !se.backend.setVimEnabled) {
      const next: VimStatusDto = {
        ...untracked(() => se.vimStatus()),
        enabled,
        mode: 'normal',
        pendingKeys: '',
        commandPrefix: '',
        commandLine: '',
      };
      se.vimStatus.set(next);
      se.vimStatusChange.emit(next);
      return;
    }
    void se.viewportSyncSvc
      .enqueueEdit(async () => {
        const f = await se.backend.setVimEnabled!(id, enabled);
        if (se.activeBufferId() !== id) {
          return;
        }
        se.pointerSvc.setFrameForPane('primary', f);
        const status = f.vimState ?? {
          enabled,
          mode: 'normal',
          pendingKeys: '',
          commandPrefix: '',
          commandLine: '',
        };
        se.vimStatus.set(status);
        se.vimStatusChange.emit(status);
      })
      .catch(() => undefined);
  });
  effect(() => {
    // Structured, debounced aria-live announcements on caret line context changes.
    const frame = se.primaryFrame();
    if (!frame) return;
    const lineNum = frame.caret.line;
    const lineObj = frame.lines.find((l) => l.lineNumber === lineNum);
    const diag = se.inlineDiagnostics().find((d) => d.lineNumber === lineNum) ?? null;
    const safety = (frame.textSafetyFindings ?? []).filter((f) => f.lineNumber === lineNum);
    const fold = se.render.foldRanges().find((f) => f.startLine === lineNum) ?? null;
    const foldState = fold
      ? se.collapsedFoldStarts().has(lineNum)
        ? ('collapsed' as const)
        : ('expanded' as const)
      : null;
    const bp = se.breakpoints().find((b) => b.lineNumber === lineNum) ?? null;
    const hunk = se.gitHunks().find((h) => lineNum >= h.startLine && lineNum <= h.endLine) ?? null;
    const hasInline = Boolean(se.render.activeGhostText());
    const hasNextEdit = Boolean(se.render.activeNextEditProposal());

    const contextKey = [
      lineNum,
      diag ? `${diag.severity}:${diag.message}` : '',
      safety.map((s) => s.codePoint).join(','),
      foldState ?? '',
      bp ? `${bp.lineNumber}:${bp.condition ?? ''}:${bp.logMessage ?? ''}` : '',
      hunk ? `${hunk.kind}:${hunk.startLine}-${hunk.endLine}` : '',
      hasInline ? 'ghost' : '',
      hasNextEdit ? 'nextEdit' : '',
    ].join('|');

    if (contextKey === se.lastAnnouncedContextKey) {
      return;
    }
    se.lastAnnouncedContextKey = contextKey;

    const msg = buildLineContextAnnouncement({
      lineNumber: lineNum,
      column: frame.caret.column,
      lineText: lineObj?.text ?? '',
      includeLineText: false,
      diagnostic: diag,
      safetyFindings: safety,
      foldState,
      foldedLineCount: fold ? Math.max(0, fold.endLine - fold.startLine) : 0,
      breakpoint: bp,
      gitHunk: hunk,
      hasInlineSuggestion: hasInline,
      hasNextEdit,
    });
    if (msg) {
      se.searchA11ySvc.announcePolite(msg, 120);
    }
  });
  effect(() => {
    // Announce active completion entry when completion popup is open.
    if (!se.completionOpen()) return;
    const items = se.completionItems();
    const idx = se.completionIndex();
    const msg = buildCompletionAnnouncement(items, idx);
    if (msg) {
      se.searchA11ySvc.announcePolite(msg, 40);
    }
  });
  effect((onCleanup) => {
    // Optional debounced spellchecking (0 IPCs when disabled!).
    const enabled = se.spellcheckEnabled();
    const id = se.activeBufferId();
    const frame = se.primaryFrame();
    if (
      !enabled ||
      !id ||
      !frame ||
      !se.backend.checkSpelling ||
      se.render.lspDisabledByProfile()
    ) {
      se.activeSpellIssues.set([]);
      return;
    }
    const firstLine = frame.firstLine;
    const lastLine =
      frame.lines.length > 0
        ? (frame.lines[frame.lines.length - 1]?.lineNumber ?? firstLine)
        : firstLine;
    const rev = frame.documentRevision ?? 0;
    void rev;
    if (se.spellcheckTimer) clearTimeout(se.spellcheckTimer);
    se.spellcheckTimer = setTimeout(() => {
      void se.backend
        .checkSpelling?.(id, firstLine, lastLine)
        .then((issues) => {
          if (se.activeBufferId() === id && se.spellcheckEnabled()) {
            se.activeSpellIssues.set(issues);
          }
        })
        .catch(() => undefined);
    }, 320);
    onCleanup(() => {
      if (se.spellcheckTimer) {
        clearTimeout(se.spellcheckTimer);
        se.spellcheckTimer = null;
      }
    });
  });
  effect(() => {
    if (!se.render.isImageActiveBuffer()) {
      se.activeImageMetrics.set(null);
      se.activeImageMetricsChange.emit(null);
    }
  });
  effect(() => {
    // Reset follow-paused banner whenever a new participant is followed
    se.followingUser();
    se.followPaused.set(false);
  });
  effect(() => {
    const ext = se.followPausedExternal();
    if (ext !== null && se.followingUser() !== null && se.followPaused() !== ext) {
      se.followPaused.set(ext);
    }
  });
  effect(() => {
    const id = se.activeBufferId();
    const frame = se.primaryFrame();
    const profile = se.render.largeFileProfile();
    if (!id || !frame) {
      se.largeFileMode.set(false);
      return;
    }
    if (profile.active && !se.largeFileBannerDismissed.has(id)) {
      if (!se.largeFileMode()) {
        se.savedBeforeLargeFile = {
          minimap: se.minimapEnabled(),
          wordWrap: se.wordWrap(),
          sticky: se.stickyScrollEnabled(),
          inlay: se.showInlayHints(),
          codeLens: se.showCodeLens(),
        };
        se.largeFileMode.set(true);
      }
    } else if (!profile.active && se.largeFileMode()) {
      se.largeFileMode.set(false);
    }
  });
  effect((onCleanup) => {
    const vp = se.primaryViewport()?.nativeElement;
    if (!vp) return;
    const syncMetrics = (): void => {
      const rect = vp.getBoundingClientRect();
      if (rect.height > 60) {
        se.viewportHeightPx.set(Math.round(rect.height));
        const linePx = se.render.lineHeightPx();
        se.measuredRows.set(Math.max(12, Math.ceil(rect.height / linePx) + 2));
      }
      if (rect.width > 80) {
        se.viewportWidthPx.set(Math.round(rect.width));
      }
      const gutter = vp.querySelector<HTMLElement>('.se-gutter');
      if (gutter) {
        const gw = Math.round(gutter.getBoundingClientRect().width);
        if (gw > 30) se.gutterWidthPx.set(gw);
      }
      if (typeof getComputedStyle === 'function') {
        const fontFamily = getComputedStyle(vp).fontFamily?.trim();
        if (fontFamily && fontFamily !== se.measuredMonoFont()) {
          se.measuredMonoFont.set(fontFamily);
        }
      }
    };
    syncMetrics();
    if (typeof ResizeObserver === 'undefined') return;
    const obs = new ResizeObserver(() => syncMetrics());
    obs.observe(vp);
    onCleanup(() => obs.disconnect());
  });
  effect((onCleanup) => {
    const svp = se.secondaryViewport()?.nativeElement;
    if (!svp || typeof ResizeObserver === 'undefined') return;
    const obs = new ResizeObserver((entries) => {
      const width = entries[0]?.contentRect.width ?? 0;
      if (width > 80) se.secondaryViewportWidthPx.set(Math.round(width));
      // Border-box height, like the primary viewport: the scroll limit subtracts the padding.
      const height = svp.getBoundingClientRect().height;
      if (height > 60) se.secondaryViewportHeightPx.set(Math.round(height));
    });
    obs.observe(svp);
    onCleanup(() => obs.disconnect());
  });
  // A grown viewport height (bottom panel collapsed, window made taller) needs a frame with the
  // new row count right away, not only on the next scroll or edit. Shrinking (for example when
  // the horizontal scrollbar mounts mid-typing) already has all visible rows in the current frame,
  // so re-fetching would add an unnecessary `editor_get_frame` IPC on the typing hot path.
  let lastPrimaryHeight: number | null = null;
  let lastPrimaryRows: number | null = null;
  effect(() => {
    const height = se.viewportHeightPx();
    const rows = se.render.effectiveVisibleRows();
    if (lastPrimaryHeight === null || lastPrimaryRows === null) {
      lastPrimaryHeight = height;
      lastPrimaryRows = rows;
      return;
    }
    const grew = height > lastPrimaryHeight || rows > lastPrimaryRows;
    lastPrimaryHeight = height;
    lastPrimaryRows = rows;
    if (!grew) return;
    untracked(() => {
      if (se.activeBufferId()) void se.scrollRange.syncAfterResize('primary');
    });
  });
  let lastSecondaryHeight: number | null = null;
  effect(() => {
    const height = se.secondaryViewportHeightPx();
    if (lastSecondaryHeight === null || height <= lastSecondaryHeight) {
      lastSecondaryHeight = height;
      return;
    }
    lastSecondaryHeight = height;
    untracked(() => {
      if (se.splitEnabled()) void se.scrollRange.syncAfterResize('secondary');
    });
  });
  effect(() => {
    // Switching effective Word Wrap resets horizontal offset to 0 and refreshes frame with full line slices.
    const wrapped = se.render.effectiveWordWrap();
    if (se.lastEffectiveWordWrap === null) {
      se.lastEffectiveWordWrap = wrapped;
      return;
    }
    if (wrapped === se.lastEffectiveWordWrap) {
      return;
    }
    se.lastEffectiveWordWrap = wrapped;
    untracked(() => {
      if (wrapped) {
        if (se.primaryFirstCol() !== 0) se.primaryFirstCol.set(0);
        if (se.secondaryFirstCol() !== 0) se.secondaryFirstCol.set(0);
      }
      if (se.activeBufferId()) {
        void se.buffersSvc.refreshPrimaryFrame();
      }
      if (se.splitEnabled() && (se.secondaryBufferId() ?? se.activeBufferId())) {
        void se.viewportSyncSvc.refreshSecondaryFrame();
      }
    });
  });
  effect(() => {
    se.completionDocsVisible.set(se.showDocumentationPopup());
  });
  effect(() => {
    const open = se.completionOpen();
    const idx = se.completionIndex();
    if (!open) {
      if (se.completionResolveTimer !== null) {
        clearTimeout(se.completionResolveTimer);
        se.completionResolveTimer = null;
      }
      return;
    }
    se.completionSvc.scheduleCompletionItemResolve(idx);
  });
  effect(() => {
    const buf = se.render.activeBuffer();
    const frame = se.primaryFrame();
    if (!buf?.path || !frame || se.render.lspDisabledByProfile()) {
      se.documentHighlights.set([]);
      se.linkedEditingRanges.set([]);
      return;
    }
    se.intellisenseSvc.scheduleCaretIntelligenceRefresh(buf.path, frame.caret);
  });
  se.destroyRef.onDestroy(() => {
    se.destroyed = true;
    se.viewportSyncSvc.detachDerivedSubscription();
    se.dragMode = 'none';
    se.pointerSvc.stopDragAutoScroll();
    if (se.caretIntelligenceTimer !== null) {
      clearTimeout(se.caretIntelligenceTimer);
      se.caretIntelligenceTimer = null;
    }
    if (se.readOnlyHintTimer !== null) {
      clearTimeout(se.readOnlyHintTimer);
      se.readOnlyHintTimer = null;
    }
    if (se.metadataRefreshTimer !== null) {
      clearTimeout(se.metadataRefreshTimer);
      se.metadataRefreshTimer = null;
    }
    if (se.hoverTimer !== null) {
      clearTimeout(se.hoverTimer);
      se.hoverTimer = null;
    }
    if (se.autoPopupTimer !== null) {
      clearTimeout(se.autoPopupTimer);
      se.autoPopupTimer = null;
    }
    if (se.completionResolveTimer !== null) {
      clearTimeout(se.completionResolveTimer);
      se.completionResolveTimer = null;
    }
    se.aiInlineSvc.cancelPendingInlineCompletion();
    if (se.pendingPointerMoveFrame !== null && typeof cancelAnimationFrame === 'function') {
      cancelAnimationFrame(se.pendingPointerMoveFrame);
      se.pendingPointerMoveFrame = null;
    }
  });
}
