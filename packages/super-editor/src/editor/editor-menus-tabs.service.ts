import {
  ContextMenuItem,
  I18nService,
  KeyboardDispatcherService,
  gitMenuShortcuts,
} from '@dev-commander/ui-kit';
import { BufferSummary, EditorPosition, EditorViewId } from '../editor-backend.models';
import {
  buildEditorContextMenu,
  buildEditorGitSubmenu,
  buildTabContextMenu,
} from '../editor-context-menus.helper';
import type {
  CompareWithClipboardOutcome,
  EditorCompareApplyResult,
} from '../editor-compare-clipboard.models';
import {
  type CompareWithClipboardTarget,
  isComparableTextBuffer,
} from '../editor-compare-clipboard-target.helper';
import { EditorTabActionKind } from '../editor-intelligence.models';
import { tabScopeColorToken } from '../editor-render.helper';
import { Injectable, inject } from '@angular/core';
import { SuperEditorHost } from './editor-host.token';

@Injectable()
export class EditorMenusTabsService {
  private se!: SuperEditorHost;
  private readonly i18n = inject(I18nService);
  private readonly dispatcher = inject(KeyboardDispatcherService, { optional: true });
  private compareSeq = 0;

  attach(host: SuperEditorHost): void {
    this.se = host;
  }

  tabAccent(path: string | null): string | null {
    return tabScopeColorToken(path);
  }

  onTabDragStart(event: DragEvent, bufferId: string): void {
    this.se.draggedTabId = bufferId;
    const tab = this.se.buffers().find((b) => b.id === bufferId);
    event.dataTransfer?.setData('text/plain', tab?.path ?? bufferId);
    if (tab?.path) {
      event.dataTransfer?.setData(
        'application/x-dc-context',
        JSON.stringify({
          kind: 'file',
          path: tab.path,
          label: `@file:${tab.title}`,
        }),
      );
    }
  }

  onTabDragOver(event: DragEvent): void {
    if (this.se.draggedTabId) event.preventDefault();
  }

  onTabDrop(event: DragEvent, targetId: string): void {
    event.preventDefault();
    const sourceId = this.se.draggedTabId;
    this.se.draggedTabId = null;
    if (!sourceId || sourceId === targetId) return;
    this.se.buffers.update((prev) => {
      const from = prev.findIndex((b) => b.id === sourceId);
      const to = prev.findIndex((b) => b.id === targetId);
      if (from < 0 || to < 0) return prev;
      const copy = [...prev];
      const [moved] = copy.splice(from, 1);
      if (moved) copy.splice(to, 0, moved);
      return copy;
    });
  }

  onTabContextMenu(event: MouseEvent, tab: BufferSummary): void {
    event.preventDefault();
    const items = this.buildTabContextMenuItems(tab);
    this.se.contextMenu.openAt(event.clientX, event.clientY, items, `Tab ${tab.title}`);
  }

  buildTabContextMenuItems(tab: BufferSummary): ContextMenuItem[] {
    return buildTabContextMenu(tab, {
      orderedBuffers: this.se.render.orderedBuffers(),
      hasClosedTabs: this.se.closedTabStack.length > 0,
      isReadOnly: this.se.readOnly(),
      isTabPinned: (id) => this.se.buffersSvc.isTabPinned(id),
      hasFileTypeOverride: (id) => this.se.buffersSvc.hasFileTypeOverride(id),
      isTabIgnoredInFile: (t, file) => this.isTabIgnoredInFile(t, file),
      closeTab: (id) => void this.se.buffersSvc.closeTab(id),
      closeOtherTabs: (id) => void this.closeOtherTabs(id),
      closeAllTabs: () => void this.closeAllTabs(),
      closeTabsToLeft: (id) => void this.closeTabsToLeft(id),
      closeTabsToRight: (id) => void this.closeTabsToRight(id),
      closeSavedTabs: () => void this.closeSavedTabs(),
      closeUnmodifiedTabs: (t) => void this.closeUnmodifiedTabs(t),
      closeIgnoredTabs: (t) => void this.closeIgnoredTabs(t),
      reopenClosedTab: () => void this.se.buffersSvc.reopenClosedTab(),
      openSplitForTab: (id, dir) => void this.openSplitForTab(id, dir),
      splitAndMove: (t, dir) => void this.se.buffersSvc.splitAndMove(t, dir),
      pinTab: (id) => this.se.buffersSvc.pinTab(id),
      toggleReadOnly: () => this.se.buffersSvc.toggleReadOnly(),
      openFileTypePicker: (id) => this.se.buffersSvc.openFileTypePicker(id),
      revertFileTypeOverride: (id) => void this.se.buffersSvc.revertFileTypeOverride(id),
      toggleIgnoreFileForTab: (t, file) => this.toggleIgnoreFileForTab(t, file),
      emitTabAction: (action, t, payload) => this.emitTabAction(action, t, payload),
      gitMenu: this.buildGitSubmenu(tab, 'tab', null),
    });
  }

  /** `Git >` submenu of a tab or the editor canvas, fed by the host's `gitContextResolver`. */
  buildGitSubmenu(
    tab: BufferSummary,
    surface: 'tab' | 'editor',
    selectionRange: { readonly startLine: number; readonly endLine: number } | null,
  ): ContextMenuItem {
    return buildEditorGitSubmenu(tab, {
      surface,
      context: this.se.gitContextResolver()?.(tab.path ?? null) ?? null,
      hasSelection: selectionRange !== null,
      showInlineBlame: this.se.showInlineBlame(),
      t: (key) => this.i18n.t(key),
      shortcuts: gitMenuShortcuts(this.se.keyboardDispatcher?.resolvedShortcuts() ?? new Map()),
      toggleInlineBlame: () => this.se.showInlineBlame.set(!this.se.showInlineBlame()),
      emit: (action, payload) => this.emitTabAction(action, tab, payload, selectionRange),
    });
  }

  async openSplitForTab(tabId: string, direction: 'horizontal' | 'vertical'): Promise<void> {
    this.se.splitDirection.set(direction);
    this.se.splitEnabled.set(true);
    this.se.secondaryBufferId.set(tabId);
    await this.se.viewportSyncSvc.refreshSecondaryFrame();
  }

  async closeOtherTabs(keepId: string): Promise<void> {
    const targets = this.se.render
      .orderedBuffers()
      .filter((b) => b.id !== keepId && !this.se.buffersSvc.isTabPinned(b.id));
    await this.se.buffersSvc.closeTargetBuffers(targets);
  }

  async closeAllTabs(): Promise<void> {
    const targets = this.se.render
      .orderedBuffers()
      .filter((b) => !this.se.buffersSvc.isTabPinned(b.id));
    await this.se.buffersSvc.closeTargetBuffers(targets);
  }

  async closeTabsToLeft(tabId: string): Promise<void> {
    const ordered = this.se.render.orderedBuffers();
    const idx = ordered.findIndex((b) => b.id === tabId);
    if (idx <= 0) return;
    const targets = ordered.slice(0, idx).filter((b) => !this.se.buffersSvc.isTabPinned(b.id));
    await this.se.buffersSvc.closeTargetBuffers(targets);
  }

  async closeTabsToRight(tabId: string): Promise<void> {
    const ordered = this.se.render.orderedBuffers();
    const idx = ordered.findIndex((b) => b.id === tabId);
    if (idx < 0 || idx >= ordered.length - 1) return;
    const targets = ordered.slice(idx + 1).filter((b) => !this.se.buffersSvc.isTabPinned(b.id));
    await this.se.buffersSvc.closeTargetBuffers(targets);
  }

  async closeSavedTabs(): Promise<void> {
    const targets = this.se.render
      .orderedBuffers()
      .filter((b) => !b.dirty && !this.se.buffersSvc.isTabPinned(b.id));
    await this.se.buffersSvc.closeTargetBuffers(targets, { force: true });
  }

  async closeUnmodifiedTabs(originTab: BufferSummary): Promise<void> {
    const unmodifiedSet = this.se.unmodifiedPaths()
      ? new Set(this.se.unmodifiedPaths()?.map((p) => p.replace(/\\/g, '/')) ?? [])
      : null;
    const targets = this.se.render.orderedBuffers().filter((b) => {
      if (b.dirty || this.se.buffersSvc.isTabPinned(b.id)) return false;
      if (unmodifiedSet) {
        const norm = (b.path ?? b.title).replace(/\\/g, '/');
        return unmodifiedSet.has(norm);
      }
      return true;
    });
    await this.se.buffersSvc.closeTargetBuffers(targets, { force: true });
    this.emitTabAction('closeUnmodifiedTabs', originTab);
  }

  async closeIgnoredTabs(originTab: BufferSummary): Promise<void> {
    const ignoredSet = new Set(this.se.ignoredPaths().map((p) => p.replace(/\\/g, '/')));
    const targets = this.se.render.orderedBuffers().filter((b) => {
      if (this.se.buffersSvc.isTabPinned(b.id)) return false;
      const norm = (b.path ?? b.title).replace(/\\/g, '/');
      if (ignoredSet.has(norm)) return true;
      const tracked = this.se.ignoredInFiles()[norm] ?? [];
      if (tracked.length > 0) return true;
      return (
        norm.includes('node_modules/') ||
        norm.includes('/dist/') ||
        norm.includes('/target/') ||
        norm.endsWith('.log')
      );
    });
    await this.se.buffersSvc.closeTargetBuffers(targets);
    this.emitTabAction('closeIgnoredTabs', originTab);
  }

  isTabIgnoredInFile(tab: BufferSummary, ignoreFile: string): boolean {
    const key = (tab.path ?? tab.title).replace(/\\/g, '/');
    return (this.se.ignoredInFiles()[key] ?? []).includes(ignoreFile);
  }

  toggleIgnoreFileForTab(tab: BufferSummary, ignoreFile: string): void {
    const key = (tab.path ?? tab.title).replace(/\\/g, '/');
    const wasIgnored = (this.se.ignoredInFiles()[key] ?? []).includes(ignoreFile);
    this.se.ignoredInFiles.update((prev) => {
      const current = prev[key] ?? [];
      const nextList = wasIgnored
        ? current.filter((item) => item !== ignoreFile)
        : [...current, ignoreFile];
      return { ...prev, [key]: nextList };
    });
    this.emitTabAction(wasIgnored ? 'removeFromIgnoreFile' : 'addToIgnoreFile', tab, ignoreFile);
  }

  emitTabAction(
    action: EditorTabActionKind,
    tab: BufferSummary,
    payload?: string,
    selectionRange?: { readonly startLine: number; readonly endLine: number } | null,
  ): void {
    const caret = this.se.primaryFrame()?.caret;
    this.se.tabActionRequested.emit({
      action,
      bufferId: tab.id,
      title: tab.title,
      path: tab.path,
      line: caret?.line,
      column: caret?.column,
      selectionStartLine: selectionRange?.startLine,
      selectionEndLine: selectionRange?.endLine,
      payload,
    });
  }

  getActiveSelectionLineRange(): { readonly startLine: number; readonly endLine: number } | null {
    const frame = this.se.primaryFrame();
    if (!frame) {
      return null;
    }
    const nonEmpty = frame.carets.find(
      (c) => c.anchor.line !== c.head.line || c.anchor.column !== c.head.column,
    );
    if (!nonEmpty) {
      return null;
    }
    const startIsAnchor =
      nonEmpty.anchor.line < nonEmpty.head.line ||
      (nonEmpty.anchor.line === nonEmpty.head.line &&
        nonEmpty.anchor.column <= nonEmpty.head.column);
    const start = startIsAnchor ? nonEmpty.anchor : nonEmpty.head;
    const end = startIsAnchor ? nonEmpty.head : nonEmpty.anchor;
    const endLine = end.line > start.line && end.column === 1 ? end.line - 1 : end.line;
    return {
      startLine: Math.max(1, start.line),
      endLine: Math.max(Math.max(1, start.line), endLine),
    };
  }

  /** Text buffer of `pane` for `Compare with Clipboard`, or `null` (image, SVG preview, none). */
  compareTarget(pane: EditorViewId): CompareWithClipboardTarget | null {
    const id = this.se.pointerSvc.bufferIdForPane(pane);
    const buffer = this.se.buffers().find((b) => b.id === id) ?? null;
    const svgPreviewOnly = this.se.svgViewMode() === 'preview';
    return isComparableTextBuffer(buffer, svgPreviewOnly)
      ? { buffer, viewId: this.se.pointerSvc.viewIdForPane(pane) }
      : null;
  }

  /**
   * `Compare with Clipboard` from every entry point (context menu, action, native menu): the
   * snapshot of `pane` at this moment, then the honest clipboard read; the outcome goes to the
   * host. A newer call discards the result of an older one (sequence counter). The helper is
   * loaded on demand.
   */
  async compareWithClipboard(pane: EditorViewId = this.se.activePane()): Promise<void> {
    const seq = ++this.compareSeq;
    const target = this.compareTarget(pane);
    // Busy while snapshot and clipboard read run (a macOS privacy prompt can take a while).
    this.se.compareWithClipboardBusy.emit(true);
    let outcome: CompareWithClipboardOutcome;
    try {
      const { gatherCompareWithClipboard } = await import('../editor-compare-clipboard.helper');
      outcome = await gatherCompareWithClipboard({
        target,
        backend: this.se.backend,
        readClipboard: () => this.se.clipboard.readSystemText(),
      });
    } catch (err) {
      outcome = { kind: 'failed', message: err instanceof Error ? err.message : String(err) };
    }
    if (seq === this.compareSeq) {
      this.se.compareWithClipboardBusy.emit(false);
      this.se.compareWithClipboardRequested.emit(outcome);
    }
  }

  /**
   * Prompt 037: applies an edited Compare with Clipboard working copy back to the editor
   * buffer via the revision-checked Rust/in-memory command and pushes the resulting frame
   * through the normal `applyMutatedFrame` pipeline (1 undo step, dirty tab, sibling split).
   */
  async applyCompareResult(
    bufferId: string,
    start: EditorPosition,
    end: EditorPosition,
    text: string,
    expectedRevision: number,
    viewId: EditorViewId = 'primary',
  ): Promise<EditorCompareApplyResult> {
    let result!: EditorCompareApplyResult;
    let caught: unknown = null;
    let failed = false;
    await this.se.viewportSyncSvc.enqueueEdit(async () => {
      try {
        result = await this.se.backend.applyCompareResult(
          bufferId,
          start,
          end,
          text,
          expectedRevision,
          viewId,
        );
        if (result.changed) {
          if (
            viewId === 'secondary' &&
            this.se.splitEnabled() &&
            this.se.pointerSvc.bufferIdForPane('secondary') === bufferId
          ) {
            this.se.viewportSyncSvc.applyMutatedFrame('secondary', bufferId, result.frame);
          } else if (this.se.pointerSvc.bufferIdForPane('primary') === bufferId) {
            this.se.viewportSyncSvc.applyMutatedFrame('primary', bufferId, result.frame);
          } else {
            this.se.viewportSyncSvc.syncBufferSummaryFromFrame(bufferId, result.frame);
          }
        }
      } catch (err) {
        failed = true;
        caught = err;
      }
    });
    if (failed) {
      throw caught;
    }
    return result;
  }

  /**
   * Prompt 037: jumps to 1-based document `line` in `bufferId`, activating the tab or split
   * pane as needed, clamping past EOF safely, scrolling into view, and focusing the editor.
   * Returns the clamped 1-based target line number, or `null` when the buffer is no longer open.
   */
  async jumpToCompareSource(
    bufferId: string,
    line: number,
    viewId: EditorViewId = 'primary',
  ): Promise<number | null> {
    const buf = this.se.buffers().find((b) => b.id === bufferId);
    if (!buf) {
      return null;
    }
    const useSecondary =
      viewId === 'secondary' &&
      this.se.splitEnabled() &&
      this.se.pointerSvc.bufferIdForPane('secondary') === bufferId;
    const currentFrame = useSecondary
      ? this.se.secondaryFrame()
      : this.se.activeBufferId() === bufferId
        ? this.se.primaryFrame()
        : null;
    const knownLineCount = Math.max(1, currentFrame?.totalLines ?? buf.lineCount);
    const clampedLine = Math.max(1, Math.min(knownLineCount, Math.trunc(line)));
    if (useSecondary) {
      const visible = this.se.render.effectiveVisibleRows();
      const firstLine = Math.max(1, clampedLine - Math.floor(visible / 3));
      this.se.secondaryFirstLine.set(firstLine);
      await this.se.backend.setCaret(bufferId, { line: clampedLine, column: 1 }, 'secondary');
      await this.se.viewportSyncSvc.refreshSecondaryFrame();
      const frame = this.se.secondaryFrame();
      if (frame) {
        this.se.viewportSyncSvc.syncBufferSummaryFromFrame(bufferId, frame);
      }
      const actualLine = frame
        ? Math.max(1, Math.min(Math.max(1, frame.totalLines), frame.caret.line))
        : clampedLine;
      if (actualLine !== clampedLine) {
        this.se.secondaryFirstLine.set(Math.max(1, actualLine - Math.floor(visible / 3)));
        await this.se.viewportSyncSvc.refreshSecondaryFrame();
      }
      queueMicrotask(() => this.se.pointerSvc.focusImeInput('secondary'));
      return actualLine;
    }
    if (this.se.activeBufferId() !== bufferId) {
      await this.se.buffersSvc.selectBuffer(bufferId);
    }
    await this.se.buffersSvc.goToPosition(clampedLine, 1);
    const frame = this.se.primaryFrame();
    if (frame) {
      this.se.viewportSyncSvc.syncBufferSummaryFromFrame(bufferId, frame);
    }
    const actualLine = frame
      ? Math.max(1, Math.min(Math.max(1, frame.totalLines), frame.caret.line))
      : clampedLine;
    if (actualLine !== clampedLine) {
      await this.se.buffersSvc.goToPosition(actualLine, 1);
    }
    return actualLine;
  }

  async syncFromBackendState(): Promise<void> {
    await this.se.intellisenseSvc.refreshBufferList();
    await this.se.buffersSvc.refreshPrimaryFrame();
    await this.se.buffersSvc.syncActiveBufferText();
  }

  showEditorHint(message: string): void {
    this.se.readOnlyHint.set(message);
    if (this.se.readOnlyHintTimer !== null) {
      clearTimeout(this.se.readOnlyHintTimer);
    }
    this.se.readOnlyHintTimer = setTimeout(() => {
      this.se.readOnlyHintTimer = null;
      this.se.readOnlyHint.set(null);
    }, 3000);
  }

  guardWritable(): boolean {
    if (!this.se.readOnly()) {
      return true;
    }
    this.showEditorHint('Buffer is read-only. Click the lock icon to enable editing.');
    return false;
  }

  pauseFollowIfActive(): void {
    if (this.se.followingUser() !== null && !this.se.followPaused()) {
      this.se.followPaused.set(true);
      this.se.followPausedChange.emit(true);
    }
  }

  async createJsDocAtCaret(pane: EditorViewId = 'primary'): Promise<boolean> {
    const id = this.se.pointerSvc.bufferIdForPane(pane);
    const frame = this.se.pointerSvc.frameForPane(pane);
    if (!id || !frame || !this.guardWritable()) {
      return false;
    }
    const text = await this.se.backend.getBufferText(id);
    const { buildJsDocInsertionAtLine } = await import('../jsdoc.helper');
    const insertion = buildJsDocInsertionAtLine(text, frame.language, frame.caret.line);
    if (!insertion) {
      return false;
    }
    const viewId = this.se.pointerSvc.viewIdForPane(pane);
    await this.se.viewportSyncSvc.enqueueEdit(async () => {
      await this.se.backend.replaceRange(
        id,
        insertion.start,
        insertion.end,
        insertion.text,
        viewId,
      );
      const positioned = await this.se.backend.setCaret(id, insertion.nextCaret, viewId);
      this.se.viewportSyncSvc.applyMutatedFrame(pane, id, positioned);
      await this.se.buffersSvc.syncActiveBufferText();
    });
    this.se.pointerSvc.focusImeInput(pane);
    return true;
  }

  onEditorContextMenu(event: MouseEvent): void {
    event.preventDefault();
    const rawTarget = event.target instanceof Element ? event.target : null;
    const gutterRow = rawTarget?.closest('.se-gutter')?.closest('.se-row[data-line]');
    if (gutterRow) {
      const lineAttr = Number.parseInt(gutterRow.getAttribute('data-line') ?? '', 10);
      if (Number.isFinite(lineAttr) && lineAttr >= 1) {
        const gutterItems: ContextMenuItem[] = [
          {
            id: 'gutter.toggleBookmark',
            label: this.i18n.t('bookmarks.gutter.toggle'),
            shortcut: this.bookmarkShortcut('edit.bookmarks'),
            icon: 'bookmark',
            action: () => this.se.bookmarkToggled.emit(lineAttr),
          },
          {
            id: 'gutter.toggleBookmarkWithMnemonic',
            label: this.i18n.t('bookmarks.gutter.toggleMnemonic'),
            shortcut: this.bookmarkShortcut('edit.toggleBookmarkWithMnemonic'),
            icon: 'tag',
            action: () => this.se.bookmarkMnemonicRequested.emit(lineAttr),
          },
          {
            id: 'gutter.showBookmarks',
            label: this.i18n.t('bookmarks.gutter.showAll'),
            shortcut: this.bookmarkShortcut('navigate.showBookmarks'),
            icon: 'bookmark',
            action: () => this.se.bookmarksOverviewRequested.emit(),
          },
          {
            id: 'gutter.toggleBreakpoint',
            label: this.i18n.t('bookmarks.gutter.toggleBreakpoint'),
            icon: 'breakpoint',
            separatorBefore: true,
            action: () => this.se.breakpointToggled.emit(lineAttr),
          },
        ];
        this.se.contextMenu.openAt(
          event.clientX,
          event.clientY,
          gutterItems,
          this.i18n.t('bookmarks.overview.title'),
        );
        return;
      }
    }
    if (event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey) {
      if (Date.now() <= this.se.suppressCtrlContextMenuUntilMs) {
        this.se.suppressCtrlContextMenuUntilMs = 0;
        return;
      }
      const target = event.target instanceof Element ? event.target : null;
      if (target?.closest('.se-code-line[data-line]')) {
        const pos = this.se.pointerSvc.hitTestViewport(event, 'primary');
        const id = this.se.activeBufferId();
        if (pos && id) {
          void this.se.backend.setCaret(id, pos, 'primary').then((f) => {
            this.se.pointerSvc.setFrameForPane('primary', f);
            return this.se.intellisenseSvc.goToDefinition('definition', pos);
          });
          return;
        }
      }
    }
    const clickedLine = this.se.pointerSvc.hitTestViewport(event, 'primary')?.line;
    const items = this.buildEditorContextMenuItems(clickedLine);
    this.se.contextMenu.openAt(event.clientX, event.clientY, items, 'Editor Actions');
  }

  private bookmarkShortcut(actionId: string): string | undefined {
    return this.dispatcher?.getShortcutForAction(actionId) || undefined;
  }

  private buildBookmarksSubmenu(targetLine: number): ContextMenuItem {
    return {
      id: 'ed.bookmarks',
      label: this.i18n.t('bookmarks.overview.title'),
      icon: 'bookmark',
      separatorBefore: true,
      children: [
        {
          id: 'ed.bookmarks.toggle',
          label: this.i18n.t('bookmarks.gutter.toggle'),
          shortcut: this.bookmarkShortcut('edit.bookmarks'),
          icon: 'bookmark',
          action: () => this.se.bookmarkToggled.emit(targetLine),
        },
        {
          id: 'ed.bookmarks.toggleMnemonic',
          label: this.i18n.t('bookmarks.gutter.toggleMnemonic'),
          shortcut: this.bookmarkShortcut('edit.toggleBookmarkWithMnemonic'),
          icon: 'tag',
          action: () => this.se.bookmarkMnemonicRequested.emit(targetLine),
        },
        {
          id: 'ed.bookmarks.showAll',
          label: this.i18n.t('bookmarks.gutter.showAll'),
          shortcut: this.bookmarkShortcut('navigate.showBookmarks'),
          icon: 'bookmark',
          separatorBefore: true,
          action: () => this.se.bookmarksOverviewRequested.emit(),
        },
      ],
    };
  }

  buildEditorContextMenuItems(targetLine?: number): ContextMenuItem[] {
    const frame = this.se.primaryFrame();
    const activeTab = this.se.render.activeBuffer();
    const selectionRange = this.getActiveSelectionLineRange();
    const bookmarkLine =
      typeof targetLine === 'number' && Number.isFinite(targetLine) && targetLine >= 1
        ? targetLine
        : (frame?.caret.line ?? 1);
    return buildEditorContextMenu({
      goToDefinition: () => void this.se.intellisenseSvc.goToDefinition('declaration'),
      openPeekDefinition: () => void this.se.intellisenseSvc.openPeekDefinition(),
      openInlineRename: () => this.se.intellisenseSvc.openInlineRename(),
      toggleCodeActions: () => void this.se.intellisenseSvc.toggleCodeActions(),
      createJsDocComment:
        frame &&
        (frame.language === 'typeScript' ||
          frame.language === 'javaScript' ||
          frame.language === 'java')
          ? () => void this.createJsDocAtCaret('primary')
          : undefined,
      cutSelection: () => void this.se.pointerSvc.cutSelection(),
      copySelection: () => void this.se.pointerSvc.copySelection(),
      pasteFromClipboard: () => void this.se.pointerSvc.pasteFromClipboard(),
      openClipboardHistory: () => this.se.clipboardHistoryOpen.set(true),
      hasSelection: selectionRange !== null,
      onLocalHistoryShow: activeTab
        ? () => this.emitTabAction('localHistoryShow', activeTab)
        : undefined,
      onLocalHistoryShowSelection:
        activeTab && selectionRange
          ? () =>
              this.emitTabAction('localHistoryShowSelection', activeTab, undefined, selectionRange)
          : undefined,
      onLocalHistoryShowProject: activeTab
        ? () => this.emitTabAction('localHistoryShowProject', activeTab)
        : undefined,
      onLocalHistoryRecentChanges: activeTab
        ? () => this.emitTabAction('localHistoryRecentChanges', activeTab)
        : undefined,
      onLocalHistoryPutLabel: activeTab
        ? () => this.emitTabAction('localHistoryPutLabel', activeTab)
        : undefined,
      gitMenu: activeTab ? this.buildGitSubmenu(activeTab, 'editor', selectionRange) : undefined,
      compareWithClipboard:
        this.se.compareWithClipboardEnabled() && this.compareTarget('primary')
          ? () => void this.compareWithClipboard('primary')
          : undefined,
      compareWithClipboardLabel: this.i18n.t('compareClipboard.menu'),
      bookmarksMenu: activeTab ? this.buildBookmarksSubmenu(bookmarkLine) : undefined,
      onNewAgentTaskFromSelection: activeTab
        ? () => {
            void this.se.searchA11ySvc.getSelectedTextOrCurrentLine().then((sel: string) => {
              this.se.newAgentTaskFromSelectionRequested.emit({
                filePath: activeTab.path ?? activeTab.title,
                line: frame?.caret.line ?? 1,
                selection: sel,
              });
            });
          }
        : undefined,
      foldAll: () => this.se.searchA11ySvc.foldAll(),
      unfoldAll: () => this.se.searchA11ySvc.unfoldAll(),
    });
  }
}
