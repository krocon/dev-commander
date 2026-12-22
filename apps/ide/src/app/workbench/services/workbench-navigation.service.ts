import type { QuickNavMode, QuickNavTarget } from '@dev-commander/ide-workbench/search';
import {
  BookmarkEntry,
  IdeSettingsDocument,
  RecentLocationEntry,
  SettingsPageId,
  SwitcherOpenTabItem,
  SwitcherToolWindowItem,
  WorkspaceFileEntry,
  WorkspaceSearchHit,
} from '@dev-commander/ide-workbench/tokens';
import { StructureSymbol } from '@dev-commander/super-editor/core';
import {
  ActionCatalogService,
  ContextMenuItem,
  DcIconName,
  PaletteItemKind,
} from '@dev-commander/ui-kit';
import { EditorWorkspacePanelKind, LeftToolDescriptor } from '../workbench.handles';
import { Injectable } from '@angular/core';
import { WorkbenchHost } from './workbench-host.token';
import {
  EXPANDABLE_BOTTOM_PANELS,
  LEFT_STRIPE_TOOLS,
  basenameOf,
  computeZoomAdjustedDockSize,
} from './workbench-helpers';

@Injectable({ providedIn: 'root' })
export class WorkbenchNavigationService {
  private wb!: WorkbenchHost;

  attach(host: WorkbenchHost): void {
    this.wb = host;
  }

  registerActions(catalog: ActionCatalogService): void {
    // --- View ---
    catalog.registerHandler('view.commandPalette', () => this.openCommandPalette());
    catalog.registerHandler('view.searchEverywhere', () => this.openCommandPalette());
    catalog.registerHandler('navigate.searchEverywhere', () => this.openCommandPalette());
    catalog.registerHandler('view.toggleProject', () => this.selectLeftTool('project'));
    catalog.registerHandler('view.toggleStructure', () => this.selectLeftTool('structure'));
    catalog.registerHandler('view.toggleGit', () => this.selectBottomTool('git'));
    catalog.registerHandler('view.toggleTerminal', () => this.selectBottomTool('terminal'));
    catalog.registerHandler('view.toggleBottomPanel', () => this.toggleBottomPanel());
    catalog.registerHandler('view.splitRight', () => {
      this.wb.layoutService.splitPane(this.wb.layoutService.activePaneId(), 'horizontal');
      void this.wb.editorRef()?.openSplit('horizontal');
      this.wb.toastService.show('Split editor pane right', { severity: 'info' });
    });
    catalog.registerHandler('view.splitDown', () => {
      this.wb.layoutService.splitPane(this.wb.layoutService.activePaneId(), 'vertical');
      void this.wb.editorRef()?.openSplit('vertical');
      this.wb.toastService.show('Split editor pane down', { severity: 'info' });
    });
    catalog.registerHandler('view.zenMode', () => {
      void this.wb.productivityService.toggleViewMode('zenMode').then((enabled) => {
        this.wb.toastService.show(enabled ? 'Zen Mode enabled' : 'Zen Mode exited', {
          severity: 'info',
        });
      });
    });
    catalog.registerHandler('view.presentationMode', () => {
      this.wb.productivityService.toggleViewMode('presentationMode');
    });
    catalog.registerHandler('view.screencastMode', () => {
      this.wb.productivityService.toggleViewMode('screencastMode');
    });
    catalog.registerHandler('view.increaseFontSize', () => {
      this.increaseEditorFontSize();
    });
    catalog.registerHandler('view.decreaseFontSize', () => {
      this.decreaseEditorFontSize();
    });
    catalog.registerHandler('view.resetFontSize', () => {
      this.resetEditorFontSize();
    });
    catalog.registerHandler('view.toggleDebug', () => this.selectBottomTool('debug'));
    catalog.registerHandler('view.toggleTests', () => this.selectLeftTool('tests'));
    catalog.registerHandler('view.toggleServices', () => {
      this.wb.servicesInitialTab.set('tasks');
      this.selectBottomTool('services');
    });
    catalog.registerHandler('view.toggleTodo', () => {
      this.selectBottomTool('todo');
      void this.wb.productivityService.refreshTodosFromBackend();
    });

    // --- Navigate ---
    catalog.registerHandler('navigate.goToFile', () => this.openQuickNav('file'));
    catalog.registerHandler('navigate.goToSymbol', () => this.openQuickNav('symbol'));
    catalog.registerHandler('navigate.goToLine', () => this.openQuickNav('line'));
    catalog.registerHandler('navigate.recentFiles', () => this.openQuickNav('recent'));
    catalog.registerHandler('navigate.recentLocations', () => {
      if (this.wb.recentLocationsOpen()) {
        this.wb.productivityService.setRecentLocationsChangedOnly(
          !this.wb.productivityService.recentLocationsChangedOnly(),
        );
      } else {
        this.wb.recentLocationsOpen.set(true);
      }
    });
    catalog.registerHandler('navigate.switcher', () => this.wb.switcherOpen.set(true));
    catalog.registerHandler('navigate.goToDeclaration', () => {
      void this.wb.editorRef()?.goToDefinition('declaration');
    });
    catalog.registerHandler('navigate.goToTypeDefinition', () => {
      void this.wb.editorRef()?.openPeekDefinition('typeDefinition');
    });
    catalog.registerHandler('navigate.goToImplementation', () => {
      void this.wb.editorRef()?.openPeekDefinition('implementation');
    });
    catalog.registerHandler('navigate.callHierarchy', () => {
      const path = this.wb.activeEditorBuffer()?.path ?? '';
      const caret = this.wb.activeEditorFrame()?.caret ?? { line: 1, column: 1 };
      this.selectLeftTool('power-tools');
      void this.wb.productivityService.loadCallHierarchyAt(path, caret);
    });
    catalog.registerHandler('navigate.typeHierarchy', () => {
      const path = this.wb.activeEditorBuffer()?.path ?? '';
      const caret = this.wb.activeEditorFrame()?.caret ?? { line: 1, column: 1 };
      this.selectLeftTool('power-tools');
      void this.wb.productivityService.loadTypeHierarchyAt(path, caret);
    });
    catalog.registerHandler('navigate.goToRelatedFile', () => {
      void this.openRelatedFile();
    });
    catalog.registerHandler('navigate.repeatLastCommand', () => {
      const ok = this.wb.commandHistory.repeatLastCommand();
      if (!ok) {
        this.wb.toastService.show('No recent command in Command Palette history', {
          severity: 'info',
        });
      }
    });

    // --- Window & Help ---
    catalog.registerHandler('file.settingsSync', () => this.wb.openSettingsSync());
    catalog.registerHandler('help.findAction', () => this.openCommandPalette('action'));
    catalog.registerHandler('help.onboarding', () => this.wb.openOnboarding());
    catalog.registerHandler('window.resetLayout', () => {
      this.wb.layoutService.resetLayout();
      this.wb.toastService.show('Restored default workspace layout', { severity: 'info' });
    });
    catalog.registerHandler('help.about', () =>
      this.wb.toastService.show('Dev Commander', {
        detail: 'Cross-platform IDE (Tauri 2 + Angular 22 + Rust Super-Editor)',
        severity: 'info',
      }),
    );
  }

  openQuickNav(mode: QuickNavMode): void {
    this.wb.quickNavMode.set(mode);
    this.wb.quickNavOpen.set(true);
  }

  onQuickNavNavigate(target: QuickNavTarget): void {
    this.wb.quickNavOpen.set(false);
    void this.wb.openFileInEditor(target.filePath, target.line, target.column);
    this.wb.lastRunMessage.set(`Navigated to ${target.relPath}:${target.line}`);
  }

  async openRelatedFile(): Promise<void> {
    const currentPath = this.wb.computed.activeFileDisplayPath();
    if (!currentPath) {
      return;
    }
    try {
      let linked = await this.wb.backend.findLinkedFiles(currentPath);
      if (linked.length === 0) {
        linked = this.findBrowserRelatedFiles(currentPath);
      }
      const next = linked.find((p) => p !== currentPath);
      if (next) {
        await this.wb.openFileInEditor(next, 1, 1);
        this.wb.lastRunMessage.set(`Switched to related file: ${basenameOf(next)}`);
        return;
      }
      this.wb.toastService.show(`No related file found for ${basenameOf(currentPath)}`, {
        severity: 'info',
      });
    } catch (err) {
      this.wb.toastService.show('Failed to locate related files', {
        detail: err instanceof Error ? err.message : String(err),
        severity: 'error',
      });
    }
  }

  findBrowserRelatedFiles(currentPath: string): string[] {
    const normalized = currentPath.replace(/\\/g, '/');
    const baseName = basenameOf(normalized);
    const stem = baseName
      .replace(/\.spec\.(ts|js|tsx|jsx)$/, '')
      .replace(/\.test\.(ts|js|tsx|jsx)$/, '')
      .replace(/\.component\.(ts|html|css|scss)$/, '')
      .replace(/\.[^.]+$/, '');
    const candidates = new Set<string>();
    for (const file of this.wb.files()) {
      if (file.path !== currentPath && basenameOf(file.path).startsWith(stem)) {
        candidates.add(file.path);
      }
    }
    for (const row of this.wb.explorerService.visibleRows()) {
      if (
        !row.node.isDir &&
        row.node.path !== currentPath &&
        basenameOf(row.node.path).startsWith(stem)
      ) {
        candidates.add(row.node.path);
      }
    }
    return [...candidates];
  }

  onSwitcherToolSelected(item: SwitcherToolWindowItem): void {
    this.wb.switcherOpen.set(false);
    switch (item.id) {
      case 'project':
      case 'structure':
      case 'npm':
      case 'docker':
      case 'bookmarks':
      case 'tests':
      case 'power-tools':
      case 'extensions':
      case 'security':
      case 'analysis':
      case 'arch':
      case 'marketplace':
        this.selectLeftTool(item.id);
        break;
      case 'git':
      case 'terminal':
      case 'compare':
      case 'problems':
      case 'debug':
      case 'services':
      case 'web-studio':
      case 'profiler':
      case 'remote':
        this.ensureBottomTool(item.id);
        break;
      case 'find':
      case 'search':
        void this.wb.tabs.openFindInFiles({ onlyIfStaleQuery: true });
        break;
      case 'database':
        this.selectRightTool('sql');
        break;
      case 'ai':
      case 'ai-agent':
      case 'http':
      case 'collab':
        this.selectRightTool(item.id);
        break;
      default:
        break;
    }
  }

  onSwitcherTabSelected(tab: SwitcherOpenTabItem): void {
    this.wb.switcherOpen.set(false);
    this.wb.activeEditorWorkspacePanel.set(null);
    const editor = this.wb.editorRef();
    if (editor && editor.buffers().some((b) => b.id === tab.id)) {
      void editor.selectBuffer(tab.id);
      return;
    }
    void this.wb.openFileInEditor(tab.filePath, 1, 1);
  }

  onSwitcherTabClosed(tab: SwitcherOpenTabItem): void {
    const editor = this.wb.editorRef();
    if (editor && editor.buffers().some((b) => b.id === tab.id)) {
      void editor.closeTab(tab.id);
    }
  }

  onRecentLocationSelected(loc: RecentLocationEntry): void {
    this.wb.recentLocationsOpen.set(false);
    void this.wb.openFileInEditor(loc.filePath, loc.line, loc.column);
  }

  onWorkbenchKeydown(event: KeyboardEvent): void {
    if (event.isComposing || event.keyCode === 229) {
      return;
    }
    if (this.wb.productivityService.viewModes().screencastMode) {
      const parts: string[] = [];
      if (event.metaKey) parts.push('Cmd');
      if (event.ctrlKey) parts.push('Ctrl');
      if (event.altKey) parts.push('Alt');
      if (event.shiftKey) parts.push('Shift');
      if (!['Meta', 'Control', 'Alt', 'Shift'].includes(event.key)) {
        parts.push(event.key.length === 1 ? event.key.toUpperCase() : event.key);
      }
      if (parts.length > 0) {
        this.wb.productivityService.pushKeystroke(parts.join('+'));
      }
    }
    const target = event.target as HTMLElement | null;
    if (target) {
      const tag = target.tagName;
      const isEditorSurface =
        target.classList.contains('se-ime-capture') ||
        target.classList.contains('se-ime-input') ||
        target.dataset['dcEditorSurface'] === 'true';
      const isEditable =
        (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || target.isContentEditable) &&
        !isEditorSurface;
      if (isEditable) {
        return;
      }
    }
    if (event.defaultPrevented) {
      return;
    }
    if (event.ctrlKey && event.key === 'Tab') {
      event.preventDefault();
      this.wb.switcherOpen.set(true);
    } else if ((event.metaKey || event.ctrlKey) && !event.altKey) {
      if (event.key === '+' || event.key === '=' || event.code === 'NumpadAdd') {
        event.preventDefault();
        this.increaseEditorFontSize();
      } else if (event.key === '-' || event.key === '_' || event.code === 'NumpadSubtract') {
        event.preventDefault();
        this.decreaseEditorFontSize();
      } else if (!event.shiftKey && (event.key === '0' || event.code === 'Numpad0')) {
        event.preventDefault();
        this.resetEditorFontSize();
      }
    }
  }

  increaseEditorFontSize(step = 1): number {
    const next = Math.max(9, Math.min(28, this.wb.editorFontSize() + Math.abs(step)));
    this.applyEditorFontSize(next);
    this.wb.lastRunMessage.set(`Font size: ${next}px`);
    return next;
  }

  decreaseEditorFontSize(step = 1): number {
    const next = Math.max(9, Math.min(28, this.wb.editorFontSize() - Math.abs(step)));
    this.applyEditorFontSize(next);
    this.wb.lastRunMessage.set(`Font size: ${next}px`);
    return next;
  }

  resetEditorFontSize(): number {
    this.applyEditorFontSize(13);
    this.wb.lastRunMessage.set('Font size: 13px (reset)');
    return 13;
  }

  applyEditorFontSize(sizePx: number): void {
    this.wb.editorFontSize.set(sizePx);
    if (typeof document !== 'undefined') {
      document.documentElement.style.setProperty('--dc-font-size-code', `${sizePx}px`);
    }
  }

  openCommandPalette(scope: 'all' | PaletteItemKind = 'all'): void {
    this.wb.commandPaletteInitialScope.set(scope);
    this.wb.commandPaletteOpen.set(true);
    void this.wb.refreshPaletteWorkspaceFiles('', 200);
  }

  closeCommandPalette(): void {
    this.wb.commandPaletteOpen.set(false);
    if (this.wb.runtime.paletteSearchTimer !== null) {
      clearTimeout(this.wb.runtime.paletteSearchTimer);
      this.wb.runtime.paletteSearchTimer = null;
    }
  }

  onCommandPaletteQueryChange(query: string): void {
    if (!this.wb.commandPaletteOpen()) {
      return;
    }
    if (this.wb.runtime.paletteSearchTimer !== null) {
      clearTimeout(this.wb.runtime.paletteSearchTimer);
      this.wb.runtime.paletteSearchTimer = null;
    }
    const trimmed = query.trim();
    if (!trimmed) {
      void this.wb.refreshPaletteWorkspaceFiles('', 200);
      return;
    }
    this.wb.runtime.paletteSearchTimer = setTimeout(() => {
      this.wb.runtime.paletteSearchTimer = null;
      void this.wb.refreshPaletteWorkspaceFiles(trimmed, 80);
    }, 30);
  }

  async refreshPaletteWorkspaceFiles(query: string, limit = 80): Promise<void> {
    const projects = this.wb.explorerService.openProjects();
    const targets: readonly { readonly name: string; readonly rootPath: string }[] =
      projects.length > 0
        ? projects.filter((p) => p.rootPath.trim().length > 0)
        : this.wb.computed.activeProjectRoot()
          ? [
              {
                name: this.wb.computed.activeProjectName(),
                rootPath: this.wb.computed.activeProjectRoot(),
              },
            ]
          : [];
    if (targets.length === 0) {
      this.wb.paletteWorkspaceFiles.set([]);
      return;
    }
    const seq = ++this.wb.runtime.paletteFileQuerySeq;
    const multiRoot = targets.length > 1;
    const settled = await Promise.allSettled(
      targets.map(async (proj) => {
        const list = await this.wb.searchService.listFiles(query, limit, proj.rootPath);
        if (!multiRoot) {
          return list;
        }
        return list.map((entry) => ({
          ...entry,
          relPath: `${proj.name}/${entry.relPath}`,
        }));
      }),
    );
    if (seq !== this.wb.runtime.paletteFileQuerySeq) {
      return;
    }
    const merged: WorkspaceFileEntry[] = [];
    const seen = new Set<string>();
    for (const res of settled) {
      if (res.status !== 'fulfilled') {
        continue;
      }
      for (const entry of res.value) {
        const key = entry.filePath.replace(/\\/g, '/');
        if (seen.has(key)) {
          continue;
        }
        seen.add(key);
        merged.push(entry);
      }
    }
    merged.sort(
      (a, b) =>
        b.score - a.score ||
        a.relPath.length - b.relPath.length ||
        a.relPath.localeCompare(b.relPath),
    );
    this.wb.paletteWorkspaceFiles.set(merged.slice(0, Math.max(limit, 80)));
  }

  onSymbolSelected(symbol: StructureSymbol): void {
    void this.wb.editorRef()?.goToPosition(symbol.startLine, 1);
    this.wb.lastRunMessage.set(`Navigated to ${symbol.name} (line ${symbol.startLine})`);
  }

  onSearchHitOpened(hit: WorkspaceSearchHit): void {
    void this.wb.openFileInEditor(hit.filePath, hit.lineNumber, hit.column);
    this.wb.lastRunMessage.set(`Opened ${hit.relPath}:${hit.lineNumber}`);
  }

  onFindInFilesPinToggled(pinned: boolean): void {
    if (pinned) {
      this.ensureBottomTool('find');
      this.wb.toastService.show('Pinned search results in Find tool window', { severity: 'info' });
    } else {
      this.wb.toastService.show('Unpinned Find tool window', { severity: 'info' });
    }
  }

  onBookmarkSelected(bookmark: BookmarkEntry): void {
    void this.wb.openFileInEditor(bookmark.filePath, bookmark.line, 1);
    this.wb.lastRunMessage.set(`Bookmark ${basenameOf(bookmark.filePath)}:${bookmark.line}`);
  }

  openLeftToolMoreMenu(event: MouseEvent): void {
    event.stopPropagation();
    const target = event.currentTarget as HTMLElement | null;
    const rect = target?.getBoundingClientRect();
    const overflow = this.wb.computed.overflowLeftToolItems();
    const items: ContextMenuItem[] = [
      ...overflow.map((tool) => ({
        id: `left-more.${tool.id}`,
        label: tool.label,
        icon: tool.icon,
        action: () => this.selectLeftTool(tool.id),
      })),
      ...overflow.map((tool, index) => ({
        id: `left-pin.${tool.id}`,
        label: `Pin ${tool.label} to Stripe`,
        icon: 'pin' as DcIconName,
        separatorBefore: index === 0,
        action: () => this.wb.layoutService.togglePinLeftTool(tool.id),
      })),
      {
        id: 'left-more.split',
        label: (() => {
          const dock = this.wb.layoutService.leftDock();
          if (dock.secondaryToolId) {
            const secLabel =
              LEFT_STRIPE_TOOLS.find((t) => t.id === dock.secondaryToolId)?.label ??
              dock.secondaryToolId;
            return `Close Split (${secLabel})`;
          }
          return dock.primaryToolId === 'structure'
            ? 'Split Sidebar (pnpm)'
            : 'Split Sidebar (Outline)';
        })(),
        icon: 'split-vertical',
        separatorBefore: true,
        action: () => {
          const dock = this.wb.layoutService.leftDock();
          if (dock.secondaryToolId) {
            this.wb.layoutService.setSideSecondaryTool('left', null);
          } else {
            const target = dock.primaryToolId === 'structure' ? 'npm' : 'structure';
            this.toggleLeftSecondary(target);
          }
        },
      },
    ];
    this.wb.contextMenu.openAt(
      rect ? rect.right + 4 : event.clientX,
      rect ? rect.top : event.clientY,
      items,
      'More Tool Windows',
    );
  }

  onLeftStripeContextMenu(event: MouseEvent, tool: LeftToolDescriptor): void {
    event.preventDefault();
    event.stopPropagation();
    const pinned = this.wb.layoutService.isLeftToolPinned(tool.id);
    const dock = this.wb.layoutService.leftDock();
    const isVisible =
      dock.open && (dock.primaryToolId === tool.id || dock.secondaryToolId === tool.id);
    const isSecondary = dock.open && dock.secondaryToolId === tool.id;
    const canOpenInSplit = dock.open && dock.primaryToolId !== tool.id && !isSecondary;
    const items: ContextMenuItem[] = [
      {
        id: `stripe.open.${tool.id}`,
        label: isVisible ? `Close ${tool.label}` : `Open ${tool.label}`,
        icon: tool.icon,
        action: () => this.selectLeftTool(tool.id),
      },
    ];
    if (isSecondary) {
      items.push({
        id: `stripe.closeSplit.${tool.id}`,
        label: `Close Split (${tool.label})`,
        icon: 'split-vertical',
        action: () => this.wb.layoutService.setSideSecondaryTool('left', null),
      });
    } else if (canOpenInSplit) {
      items.push({
        id: `stripe.split.${tool.id}`,
        label: `Open ${tool.label} in Split View`,
        icon: 'split-vertical',
        action: () => this.toggleLeftSecondary(tool.id),
      });
    }
    const placement = this.wb.layoutService.leftToolPlacement(tool.id);
    items.push({
      id: `stripe.move.${tool.id}`,
      label: placement === 'bottom' ? `Move ${tool.label} to Top` : `Move ${tool.label} to Bottom`,
      icon: placement === 'bottom' ? 'chevron-up' : 'panel-bottom',
      separatorBefore: true,
      action: () =>
        this.wb.layoutService.setLeftToolPlacement(
          tool.id,
          placement === 'bottom' ? 'top' : 'bottom',
        ),
    });
    items.push({
      id: `stripe.pin.${tool.id}`,
      label: pinned ? `Unpin ${tool.label} from Stripe` : `Pin ${tool.label} to Stripe`,
      icon: 'pin',
      separatorBefore: true,
      action: () => this.wb.layoutService.togglePinLeftTool(tool.id),
    });
    this.wb.contextMenu.openAt(event.clientX, event.clientY, items, tool.label);
  }

  openBottomOverflowMenu(event: MouseEvent): void {
    event.stopPropagation();
    const target = event.currentTarget as HTMLElement | null;
    const rect = target?.getBoundingClientRect();
    const items: ContextMenuItem[] = this.wb.bottomOverflowTools.map((tool) => ({
      id: `bottom-more.${tool.id}`,
      label: tool.label,
      icon: tool.icon,
      action: () => this.activateBottomTool(tool.id),
    }));
    this.wb.contextMenu.openAt(
      rect ? rect.left : event.clientX,
      rect ? Math.max(12, rect.top - 110) : event.clientY,
      items,
      'More Bottom Tool Windows',
    );
  }

  openPanelInEditorTab(panel: EditorWorkspacePanelKind): void {
    this.wb.lazyServices.ensureForTool(panel);
    this.wb.activeEditorWorkspacePanel.set(panel);
  }

  openActiveBottomInEditorTab(): void {
    const active = this.wb.layoutService.bottomDock().activeToolId;
    if (EXPANDABLE_BOTTOM_PANELS.has(active)) {
      this.wb.activeEditorWorkspacePanel.set(active as EditorWorkspacePanelKind);
    }
  }

  closeEditorWorkspacePanel(): void {
    this.wb.activeEditorWorkspacePanel.set(null);
  }

  dockEditorWorkspacePanelBack(): void {
    const panel = this.wb.activeEditorWorkspacePanel();
    this.wb.activeEditorWorkspacePanel.set(null);
    if (!panel) {
      return;
    }
    if (panel === 'arch') {
      this.ensureLeftTool('arch');
    } else {
      this.ensureBottomTool(panel);
    }
  }

  selectLeftTool(tool: string): void {
    this.wb.lazyServices.ensureForTool(tool);
    this.wb.layoutService.toggleLeftTool(tool);
  }

  toggleLeftDock(): void {
    this.wb.layoutService.toggleSideDock('left');
  }

  toggleLeftSecondary(tool: string): void {
    this.wb.lazyServices.ensureForTool(tool);
    this.wb.layoutService.setSideSecondaryTool('left', tool);
  }

  selectRightTool(tool: string): void {
    this.wb.lazyServices.ensureForTool(tool);
    this.wb.layoutService.toggleSideDock('right', tool);
  }

  toggleRightDock(): void {
    this.wb.layoutService.toggleSideDock('right');
  }

  selectBottomTool(tool: string): void {
    const wasOpenFind =
      tool === 'find' &&
      this.wb.layoutService.bottomDock().open &&
      this.wb.layoutService.bottomDock().activeToolId === 'find';
    this.wb.lazyServices.ensureForTool(tool);
    this.wb.layoutService.toggleBottomDock(tool);
    if (tool === 'find' && !wasOpenFind) {
      void this.wb.tabs.openFindInFiles({ onlyIfStaleQuery: true, ensureOpen: false });
    }
  }

  activateBottomTool(tool: string): void {
    this.wb.lazyServices.ensureForTool(tool);
    this.wb.layoutService.activateBottomTool(tool);
    if (tool === 'find') {
      void this.wb.tabs.openFindInFiles({ onlyIfStaleQuery: true, ensureOpen: false });
    }
  }

  toggleBottomPanel(): void {
    this.wb.layoutService.toggleBottomDock();
  }

  hideBottomPanel(): void {
    this.wb.layoutService.setBottomDockOpen(false);
    queueMicrotask(() => this.wb.editorRef()?.focusImeInput());
  }

  ensureLeftTool(tool: string): void {
    this.wb.lazyServices.ensureForTool(tool);
    this.wb.layoutService.activateLeftTool(tool);
  }

  ensureRightTool(tool: string): void {
    this.wb.lazyServices.ensureForTool(tool);
    this.wb.layoutService.activateSideTool('right', tool);
  }

  ensureBottomTool(tool: string): void {
    this.wb.lazyServices.ensureForTool(tool);
    if (
      !this.wb.layoutService.bottomDock().open ||
      this.wb.layoutService.bottomDock().activeToolId !== tool
    ) {
      this.wb.layoutService.toggleBottomDock(tool);
    }
  }

  startDockResize(event: PointerEvent, target: 'left' | 'right' | 'bottom'): void {
    event.preventDefault();
    const sash = event.currentTarget as HTMLElement | null;
    sash?.classList.add('dragging');
    const startX = event.clientX;
    const startY = event.clientY;
    const startSize =
      target === 'left'
        ? this.wb.layoutService.leftDock().sizePx
        : target === 'right'
          ? this.wb.layoutService.rightDock().sizePx
          : this.wb.layoutService.bottomDock().heightPx;
    const prevUserSelect = document.body.style.userSelect;
    const prevCursor = document.body.style.cursor;
    document.body.style.userSelect = 'none';
    document.body.style.cursor = target === 'bottom' ? 'row-resize' : 'col-resize';

    const uiZoom = this.wb.themeService.uiZoom();
    const onMove = (moveEvent: PointerEvent) => {
      if (target === 'left') {
        this.wb.layoutService.resizeSideDock(
          'left',
          computeZoomAdjustedDockSize(startSize, moveEvent.clientX - startX, uiZoom),
        );
      } else if (target === 'right') {
        this.wb.layoutService.resizeSideDock(
          'right',
          computeZoomAdjustedDockSize(startSize, startX - moveEvent.clientX, uiZoom),
        );
      } else {
        this.wb.layoutService.resizeBottomDock(
          computeZoomAdjustedDockSize(startSize, startY - moveEvent.clientY, uiZoom),
        );
      }
    };

    const onUp = () => {
      sash?.classList.remove('dragging');
      document.body.style.userSelect = prevUserSelect;
      document.body.style.cursor = prevCursor;
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
      window.removeEventListener('pointercancel', onUp);
    };

    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
    window.addEventListener('pointercancel', onUp);
  }

  onDockSashKeydown(event: KeyboardEvent, target: 'left' | 'right' | 'bottom'): void {
    const step = event.shiftKey ? 40 : 16;
    if (target === 'left') {
      if (event.key === 'ArrowLeft') {
        event.preventDefault();
        this.wb.layoutService.resizeSideDock(
          'left',
          this.wb.layoutService.leftDock().sizePx - step,
        );
      } else if (event.key === 'ArrowRight') {
        event.preventDefault();
        this.wb.layoutService.resizeSideDock(
          'left',
          this.wb.layoutService.leftDock().sizePx + step,
        );
      }
    } else if (target === 'right') {
      if (event.key === 'ArrowLeft') {
        event.preventDefault();
        this.wb.layoutService.resizeSideDock(
          'right',
          this.wb.layoutService.rightDock().sizePx + step,
        );
      } else if (event.key === 'ArrowRight') {
        event.preventDefault();
        this.wb.layoutService.resizeSideDock(
          'right',
          this.wb.layoutService.rightDock().sizePx - step,
        );
      }
    } else {
      if (event.key === 'ArrowUp') {
        event.preventDefault();
        this.wb.layoutService.resizeBottomDock(this.wb.layoutService.bottomDock().heightPx + step);
      } else if (event.key === 'ArrowDown') {
        event.preventDefault();
        this.wb.layoutService.resizeBottomDock(this.wb.layoutService.bottomDock().heightPx - step);
      }
    }
  }

  onIdeThemeChange(event: Event): void {
    const target = event.target as HTMLSelectElement;
    this.wb.themeService.setIdeTheme(target.value, { linkEditor: true });
  }

  onEditorSchemeChange(event: Event): void {
    const target = event.target as HTMLSelectElement;
    this.wb.themeService.setEditorScheme(target.value);
  }

  onSyncOsToggle(event: Event): void {
    this.wb.themeService.setSyncWithOs((event.target as HTMLInputElement).checked);
  }

  onLinkThemeToggle(event: Event): void {
    this.wb.themeService.setLinkEditorToIdeTheme((event.target as HTMLInputElement).checked);
  }

  onCompactToggle(event: Event): void {
    this.wb.themeService.setCompactMode((event.target as HTMLInputElement).checked);
  }

  onZoomChange(event: Event): void {
    this.wb.themeService.setUiZoom(Number((event.target as HTMLInputElement).value));
  }

  onFontSizeChange(event: Event): void {
    this.wb.themeService.setCustomUiFontSize(Number((event.target as HTMLInputElement).value));
  }

  onAltToolWindowToggle(event: Event): void {
    this.wb.themeService.setDifferentToolWindowBackground(
      (event.target as HTMLInputElement).checked,
    );
  }

  onProjectToolbarToggle(event: Event): void {
    this.wb.themeService.setUseProjectColorsInMainToolbar(
      (event.target as HTMLInputElement).checked,
    );
  }

  onContrastScrollbarsToggle(event: Event): void {
    this.wb.themeService.setUseContrastScrollbars((event.target as HTMLInputElement).checked);
  }

  onCvdToggle(event: Event): void {
    this.wb.themeService.setColorVisionDeficiency((event.target as HTMLInputElement).checked);
  }

  cycleWorkbenchFocus(event: Event): void {
    event.preventDefault();
    const candidates = Array.from(
      document.querySelectorAll<HTMLElement>(
        'header[role="banner"], dc-workbench-left-dock, main, dc-workbench-bottom-dock, dc-workbench-right-dock, footer[role="contentinfo"]',
      ),
    );
    const regions = candidates.filter((el) => {
      if (el.hidden || el.getAttribute('aria-hidden') === 'true') {
        return false;
      }
      const focusable = el.querySelector<HTMLElement>(
        'button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex="0"], [role="tab"]',
      );
      return focusable !== null;
    });
    if (regions.length === 0) {
      return;
    }
    const activeEl = document.activeElement;
    const currentIdx = regions.findIndex((r) => activeEl !== null && r.contains(activeEl));
    const nextIdx =
      currentIdx >= 0
        ? (currentIdx + 1) % regions.length
        : (this.wb.activeFocusRegionIndex() + 1) % regions.length;
    this.wb.activeFocusRegionIndex.set(nextIdx);
    const target = regions[nextIdx];
    const focusable = target.querySelector<HTMLElement>(
      'button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex="0"], [role="tab"]',
    );
    (focusable ?? target).focus();
  }

  openSettings(page: SettingsPageId = 'appearance'): void {
    this.wb.settingsInitialPage.set(page);
    this.wb.settingsOpen.set(true);
  }

  onSettingsApplied(doc: IdeSettingsDocument): void {
    const eg = doc.editorGeneral;
    const key = `${eg.tabSize}:${eg.insertSpaces}`;
    if (this.wb.runtime.lastSyncedTabConfig !== key) {
      this.wb.runtime.lastSyncedTabConfig = key;
      void this.wb.editorRef()?.setActiveTabSize(eg.tabSize, !eg.insertSpaces);
    }
  }

  closeSettings(): void {
    this.wb.settingsOpen.set(false);
  }
}
