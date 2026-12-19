import { TestBed } from '@angular/core/testing';
import { ProjectExplorerService } from '@dev-commander/ide-workbench/tokens';
import { EDITOR_BACKEND_API } from '@dev-commander/super-editor';
import { ContextMenuService, ThemeService } from '@dev-commander/ui-kit';
import { vi } from 'vitest';
import { App } from './app';
import { IdeBackendApi } from './core/backend/ide-backend.api';
import {
  EXTERNAL_FILE_CHANGE_SOURCE,
  ExternalFileChangeSource,
} from './workbench/ide-workbench.controller';

describe('App', () => {
  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [App],
    }).compileComponents();
  });

  it('creates the Dev Commander workbench component', () => {
    const fixture = TestBed.createComponent(App);
    const app = fixture.componentInstance;
    expect(app).toBeTruthy();
  });

  it('provides at least 20 selectable themes and supports independent editor schemes', () => {
    const themeService = TestBed.inject(ThemeService);
    expect(themeService.themes().length).toBeGreaterThanOrEqual(20);

    themeService.setIdeTheme('islands-dark');
    expect(themeService.ideThemeId()).toBe('islands-dark');
    expect(themeService.editorSchemeId()).toBe('islands-dark');

    themeService.setEditorScheme('dracula');
    expect(themeService.ideThemeId()).toBe('islands-dark');
    expect(themeService.editorSchemeId()).toBe('dracula');
  });

  it('switches active editor tab and queues script runs', () => {
    const fixture = TestBed.createComponent(App);
    const app = fixture.componentInstance;

    app.selectFile('Cargo.toml');
    expect(app.activeFile()?.name).toBe('Cargo.toml');

    app.runScript('check');
    expect(app.layoutService.bottomDock().activeToolId).toBe('terminal');
    expect(app.lastRunMessage()).toContain('pnpm check');
  });

  it('resizes left, right, and bottom docks via sash keyboard controls', () => {
    const fixture = TestBed.createComponent(App);
    const app = fixture.componentInstance;

    const initialLeft = app.layoutService.leftDock().sizePx;
    app.onDockSashKeydown(new KeyboardEvent('keydown', { key: 'ArrowRight' }), 'left');
    expect(app.layoutService.leftDock().sizePx).toBe(initialLeft + 16);

    const initialBottom = app.layoutService.bottomDock().heightPx;
    app.onDockSashKeydown(
      new KeyboardEvent('keydown', { key: 'ArrowUp', shiftKey: true }),
      'bottom',
    );
    expect(app.layoutService.bottomDock().heightPx).toBe(initialBottom + 40);
  });

  it('opens the fallback folder dialog in browser mode and updates live status bar metrics', async () => {
    const fixture = TestBed.createComponent(App);
    const app = fixture.componentInstance;

    await app.openProjectFolder(false);
    expect(app.folderModalOpen()).toBe(true);
    expect(app.folderModalAttach()).toBe(false);

    app.onActiveEditorFrameChange({
      totalLines: 42,
      firstLine: 1,
      firstCol: 0,
      lineEnding: 'crlf',
      encoding: 'utf8Bom',
      dirty: true,
      language: 'rust',
      indentStyle: { useTabs: false, size: 4 },
      caret: { line: 17, column: 9 },
      carets: [{ anchor: { line: 17, column: 9 }, head: { line: 17, column: 9 } }],
      lines: [],
      spans: [],
      decorations: [],
      colors: [],
    });

    expect(app.statusCaretLabel()).toBe('Ln 17, Col 9');
    expect(app.statusLineEndingLabel()).toBe('CRLF');
    expect(app.statusEncodingLabel()).toBe('UTF-8 BOM');
    expect(app.statusIndentLabel()).toBe('4 spaces');
  });

  it('hides and restores the bottom tool window via header button, toolbar toggle, status pill, and action shortcut', async () => {
    const fixture = TestBed.createComponent(App);
    const app = fixture.componentInstance;
    app.layoutService.resetLayout();
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    const host = fixture.nativeElement as HTMLElement;
    expect(app.layoutService.bottomDock().open).toBe(true);
    expect(host.querySelector('.bottom-island')).toBeTruthy();

    // Clicking an already-active bottom tab keeps the panel open
    app.activateBottomTool('git');
    fixture.detectChanges();
    expect(app.layoutService.bottomDock().open).toBe(true);
    expect(app.layoutService.bottomDock().activeToolId).toBe('git');

    // Explicit Hide button in bottom header closes the bottom dock
    const hideBtn = host.querySelector(
      'button[aria-label="Hide bottom tool window"]',
    ) as HTMLButtonElement | null;
    expect(hideBtn).toBeTruthy();
    hideBtn?.click();
    fixture.detectChanges();

    expect(app.layoutService.bottomDock().open).toBe(false);
    expect(host.querySelector('.bottom-island')).toBeFalsy();
    expect(host.querySelector('.center-column')?.classList.contains('bottom-closed')).toBe(true);

    // Status bar pill reopens the bottom dock
    const statusToggle = host.querySelector(
      'button[aria-label="Toggle bottom tool window panel"]',
    ) as HTMLButtonElement | null;
    expect(statusToggle).toBeTruthy();
    expect(statusToggle?.getAttribute('aria-expanded')).toBe('false');
    statusToggle?.click();
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    expect(app.layoutService.bottomDock().open).toBe(true);
    expect(host.querySelector('.bottom-island')).toBeTruthy();
    expect(statusToggle?.getAttribute('aria-expanded')).toBe('true');

    // Top toolbar layout button toggles the bottom dock closed and open again
    const toolbarToggle = host.querySelector(
      'button[aria-label="Toggle bottom panel"]',
    ) as HTMLButtonElement | null;
    expect(toolbarToggle).toBeTruthy();
    toolbarToggle?.click();
    fixture.detectChanges();
    expect(app.layoutService.bottomDock().open).toBe(false);

    // Action catalog handler toggles it back open
    void app.ngOnInit();
    expect(app.actionCatalog.execute('view.toggleBottomPanel')).toBe(true);
    fixture.detectChanges();
    expect(app.layoutService.bottomDock().open).toBe(true);

    // Left icon stripe bottom toggle collapses and expands the full-width bottom panel
    const stripeBottomToggle = host.querySelector(
      'button[aria-label="Collapse or expand bottom panel"]',
    ) as HTMLButtonElement | null;
    expect(stripeBottomToggle).toBeTruthy();
    expect(stripeBottomToggle?.getAttribute('aria-expanded')).toBe('true');
    stripeBottomToggle?.click();
    fixture.detectChanges();
    expect(app.layoutService.bottomDock().open).toBe(false);
    expect(stripeBottomToggle?.getAttribute('aria-expanded')).toBe('false');
    stripeBottomToggle?.click();
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();
    expect(app.layoutService.bottomDock().open).toBe(true);
    expect(host.querySelector('.center-column > .workspace-upper')).toBeTruthy();
    expect(host.querySelector('.center-column > .bottom-island')).toBeTruthy();
  });

  it('opens the browser when clicking Open Browser in Services Notifications or opening an HTTP port', async () => {
    const openSpy = vi.spyOn(window, 'open').mockImplementation(() => null);
    try {
      const fixture = TestBed.createComponent(App);
      const app = fixture.componentInstance;
      const backend = TestBed.inject(IdeBackendApi);

      const devServerNotification = app.servicesStore
        .notifications()
        .find((item) => item.actionCommandId === 'services.openPort.1460');
      expect(devServerNotification).toBeTruthy();

      app.onServiceNotificationAction(devServerNotification!);
      await Promise.resolve();

      expect(openSpy).toHaveBeenCalledWith(
        'http://localhost:1460',
        '_blank',
        'noopener,noreferrer',
      );
      expect(app.lastRunMessage()).toContain('http://localhost:1460');

      openSpy.mockClear();
      const httpPort = app.servicesStore.ports().find((item) => item.port === 3000);
      expect(httpPort).toBeTruthy();
      app.onServicePortOpenRequested(httpPort!);
      await Promise.resolve();

      expect(openSpy).toHaveBeenCalledWith(
        'http://localhost:3000',
        '_blank',
        'noopener,noreferrer',
      );

      openSpy.mockClear();
      const pgPort = app.servicesStore.ports().find((item) => item.port === 5432);
      expect(pgPort).toBeTruthy();
      app.onServicePortOpenRequested(pgPort!);
      await Promise.resolve();

      expect(openSpy).not.toHaveBeenCalled();
      expect(app.lastRunMessage()).toContain('not an HTTP(S) browser URL');

      await expect(backend.openExternalUrl('javascript:alert(1)')).rejects.toThrow(
        'Only http:// and https:// URLs can be opened in the browser',
      );
    } finally {
      openSpy.mockRestore();
    }
  });

  it('increases, decreases, resets, and clamps font size via Cmd+/Cmd-/Cmd+0 and ActionCatalog', () => {
    const fixture = TestBed.createComponent(App);
    const app = fixture.componentInstance;
    void app.ngOnInit();

    expect(app.editorFontSize()).toBe(13);

    // German keyboard: Cmd + '+'
    const plusEvent = new KeyboardEvent('keydown', { key: '+', metaKey: true, cancelable: true });
    app.onWorkbenchKeydown(plusEvent);
    expect(plusEvent.defaultPrevented).toBe(true);
    expect(app.editorFontSize()).toBe(14);
    expect(document.documentElement.style.getPropertyValue('--dc-font-size-code')).toBe('14px');

    // US keyboard: Cmd + '='
    const equalsEvent = new KeyboardEvent('keydown', { key: '=', metaKey: true, cancelable: true });
    app.onWorkbenchKeydown(equalsEvent);
    expect(equalsEvent.defaultPrevented).toBe(true);
    expect(app.editorFontSize()).toBe(15);

    // Decrease: Cmd + '-'
    const minusEvent = new KeyboardEvent('keydown', { key: '-', metaKey: true, cancelable: true });
    app.onWorkbenchKeydown(minusEvent);
    expect(minusEvent.defaultPrevented).toBe(true);
    expect(app.editorFontSize()).toBe(14);
    expect(document.documentElement.style.getPropertyValue('--dc-font-size-code')).toBe('14px');

    // Reset: Cmd + '0'
    const resetEvent = new KeyboardEvent('keydown', { key: '0', metaKey: true, cancelable: true });
    app.onWorkbenchKeydown(resetEvent);
    expect(resetEvent.defaultPrevented).toBe(true);
    expect(app.editorFontSize()).toBe(13);

    // Does not double-fire when event is already defaultPrevented (e.g., handled by KeyboardDispatcher)
    const handledEvent = new KeyboardEvent('keydown', {
      key: '+',
      metaKey: true,
      cancelable: true,
    });
    handledEvent.preventDefault();
    app.onWorkbenchKeydown(handledEvent);
    expect(app.editorFontSize()).toBe(13);

    // Action catalog commands + clamping [9, 28]
    for (let i = 0; i < 30; i += 1) {
      expect(app.actionCatalog.execute('view.increaseFontSize')).toBe(true);
    }
    expect(app.editorFontSize()).toBe(28);

    for (let i = 0; i < 30; i += 1) {
      expect(app.actionCatalog.execute('view.decreaseFontSize')).toBe(true);
    }
    expect(app.editorFontSize()).toBe(9);

    expect(app.actionCatalog.execute('view.resetFontSize')).toBe(true);
    expect(app.editorFontSize()).toBe(13);
  });

  it('toggles Alerts bottom panel and HTTP right panel open and closed on repeated clicks', () => {
    const fixture = TestBed.createComponent(App);
    const app = fixture.componentInstance;
    app.layoutService.resetLayout();
    app.hideBottomPanel();

    // Alerts opens bottom Services > Notifications, second click closes it
    app.openNotificationsCenter();
    expect(app.layoutService.bottomDock().open).toBe(true);
    expect(app.layoutService.bottomDock().activeToolId).toBe('services');
    expect(app.servicesInitialTab()).toBe('notifications');

    app.openNotificationsCenter();
    expect(app.layoutService.bottomDock().open).toBe(false);

    // HTTP opens right HTTP Client dock, second click closes it
    app.selectRightTool('http');
    expect(app.layoutService.rightDock().open).toBe(true);
    expect(app.layoutService.rightDock().primaryToolId).toBe('http');

    app.selectRightTool('http');
    expect(app.layoutService.rightDock().open).toBe(false);
  });

  it('auto-reloads clean open files and prompts conflict dialog for dirty open files on external disk change', async () => {
    const simulatedDisk = new Map<string, string>();
    const fakeExternalSource: ExternalFileChangeSource = {
      readDiskContent: (path) => simulatedDisk.get(path.replace(/\\/g, '/')) ?? null,
      writeDiskContent: (path, content) => {
        simulatedDisk.set(path.replace(/\\/g, '/'), content);
      },
    };
    TestBed.resetTestingModule();
    await TestBed.configureTestingModule({
      imports: [App],
      providers: [{ provide: EXTERNAL_FILE_CHANGE_SOURCE, useValue: fakeExternalSource }],
    }).compileComponents();

    const fixture = TestBed.createComponent(App);
    const app = fixture.componentInstance;
    app.layoutService.resetLayout();
    app.hideBottomPanel();
    await app.ngOnInit();
    fixture.detectChanges();

    // The editor seeds its buffers asynchronously (lazily imported backend). A disk sync that
    // runs before that finds no open file and rightly does nothing, so wait for the active tab.
    const pkgPath = 'dev-commander/package.json';
    const editor = await app.wb.runtime.editorMounted;
    await editor.ready;
    await vi.waitFor(() => {
      fixture.detectChanges();
      expect(app.activeEditorBuffer()?.path).toBe(pkgPath);
    });

    // Case (a): Clean file modified externally -> auto-reloads on focus / watcher event
    simulatedDisk.set(
      pkgPath,
      '{\n  "name": "dev-commander-mono",\n  "author": "Marc Kronberg_"\n}',
    );
    app.onWorkbenchWindowFocus();
    await vi.waitFor(() => {
      expect(app.lastRunMessage()).toContain('Reloaded package.json from disk');
      // A sync requested while another one is in flight is dropped, so let this one end.
      expect(app.wb.runtime.externalSyncInFlight).toBe(false);
    });
    fixture.detectChanges();

    expect(app.externalFileConflict()).toBeNull();
    expect(app.activeBufferText()).toContain('"author": "Marc Kronberg_"');
    expect(app.lastRunMessage()).toContain('Reloaded package.json from disk');

    // Case (b): Dirty file modified externally -> opens conflict modal
    const editorBackend = TestBed.inject(EDITOR_BACKEND_API);
    const buffers = await editorBackend.listBuffers();
    const pkgBuf = buffers.find((b) => b.path === pkgPath);
    expect(pkgBuf).toBeTruthy();
    await editorBackend.insertText(pkgBuf!.id, '// local edit\n');

    // Simulate another external change while buffer is dirty
    simulatedDisk.set(pkgPath, '{\n  "name": "dev-commander-mono",\n  "author": "External V2"\n}');
    await app.syncOpenFilesWithDisk([pkgPath]);
    fixture.detectChanges();

    expect(app.externalFileConflict()).not.toBeNull();
    expect(app.externalFileConflict()?.title).toBe('package.json');

    // Choice 1: Keep My Changes -> closes dialog, stays dirty, does not re-prompt for same disk content
    await app.resolveExternalFileConflict('keep');
    expect(app.externalFileConflict()).toBeNull();
    expect(app.activeBufferText()).not.toContain('External V2');

    await app.syncOpenFilesWithDisk([pkgPath]);
    expect(app.externalFileConflict()).toBeNull();

    // New external change V3 -> prompts again -> Choice 2: Load Disk Version
    simulatedDisk.set(pkgPath, '{\n  "name": "dev-commander-mono",\n  "author": "External V3"\n}');
    await app.syncOpenFilesWithDisk([pkgPath]);
    expect(app.externalFileConflict()?.diskContent).toContain('External V3');

    await app.resolveExternalFileConflict('reload');
    expect(app.externalFileConflict()).toBeNull();
    expect(app.activeBufferText()).toContain('External V3');
  });

  it('closes all open editor files when executing Close All Projects', async () => {
    const fixture = TestBed.createComponent(App);
    const app = fixture.componentInstance;
    app.layoutService.resetLayout();
    app.hideBottomPanel();
    await app.ngOnInit();
    fixture.detectChanges();
    await new Promise((resolve) => setTimeout(resolve, 25));
    fixture.detectChanges();

    const editorBackend = TestBed.inject(EDITOR_BACKEND_API);
    expect((await editorBackend.listBuffers()).length).toBeGreaterThan(0);

    await app.closeAllProjects();
    fixture.detectChanges();

    expect((await editorBackend.listBuffers()).length).toBe(0);
    expect(app.activeEditorBuffer()).toBeNull();
    expect(app.activeEditorFrame()).toBeNull();
    expect(app.activeBufferText()).toBe('');
  });

  it('opens npm scripts in the left vertical split and starts a static server for HTML files from Explorer actions', async () => {
    const openSpy = vi.spyOn(window, 'open').mockImplementation(() => null);
    try {
      const fixture = TestBed.createComponent(App);
      const app = fixture.componentInstance;
      app.layoutService.resetLayout();
      app.hideBottomPanel();

      app.onExplorerAction({
        kind: 'showNpmScripts',
        projectId: 'proj-1',
        node: {
          name: 'package.json',
          path: '/workspace/demo/package.json',
          relativePath: 'package.json',
          isDir: false,
          isSymlink: false,
          size: 120,
          fileKind: 'json',
          extension: 'json',
          isHidden: false,
          isIgnored: false,
          isExcluded: false,
          directoryMark: null,
          hasChildren: false,
        },
      });
      expect(app.layoutService.leftDock().open).toBe(true);
      expect(app.layoutService.leftDock().secondaryToolId).toBe('npm');

      app.onExplorerAction({
        kind: 'runHtmlServer',
        projectId: 'proj-1',
        node: {
          name: 'index.html',
          path: '/workspace/demo/src/index.html',
          relativePath: 'src/index.html',
          isDir: false,
          isSymlink: false,
          size: 420,
          fileKind: 'html',
          extension: 'html',
          isHidden: false,
          isIgnored: false,
          isExcluded: false,
          directoryMark: null,
          hasChildren: false,
        },
      });
      await new Promise((resolve) => setTimeout(resolve, 15));

      expect(openSpy).toHaveBeenCalledWith(
        'http://localhost:1460/index.html',
        '_blank',
        'noopener,noreferrer',
      );
      expect(
        app.servicesStore
          .notifications()
          .some((n) => n.source === 'Web Server' && n.actionLabel === 'Open Browser'),
      ).toBe(true);
    } finally {
      openSpy.mockRestore();
    }
  });

  it('keeps workbench shell intact without an in-app menu bar on macOS desktop and shows Welcome Screen on empty start', async () => {
    const backend = TestBed.inject(IdeBackendApi);
    const prevDesktopDesc = Object.getOwnPropertyDescriptor(backend, 'isDesktop');
    Object.defineProperty(backend, 'isDesktop', { value: true, configurable: true });
    vi.spyOn(backend, 'getAppInfo').mockResolvedValue({
      name: 'Dev Commander',
      version: '0.1.0',
      os: 'macos',
      arch: 'aarch64',
      tauriVersion: '2.10.3',
    });
    vi.spyOn(backend, 'detectShellProfiles').mockResolvedValue([]);
    vi.spyOn(backend, 'loadFileTypeOverrides').mockResolvedValue(null);
    vi.spyOn(backend, 'getCliLaunchContext').mockResolvedValue(null);
    vi.spyOn(backend, 'watchWorkspaceFiles').mockResolvedValue();
    vi.spyOn(backend, 'setUnsavedChangesState').mockResolvedValue();
    vi.spyOn(TestBed.inject(ProjectExplorerService), 'initialize').mockResolvedValue();

    try {
      const fixture = TestBed.createComponent(App);
      const app = fixture.componentInstance;
      await app.ngOnInit();
      fixture.detectChanges();
      await new Promise((resolve) => setTimeout(resolve, 25));
      fixture.detectChanges();

      const host = fixture.nativeElement as HTMLElement;
      expect(app.wb.showInAppMenuBar()).toBe(false);
      expect(host.querySelector('dc-menu-bar')).toBeNull();
      expect(host.querySelector('.workbench > dc-workbench-modals-host')).toBeNull();
      expect(host.querySelector('dc-workbench-modals-host')).toBeTruthy();

      expect(app.wb.showWelcomeScreen()).toBe(true);
      expect(host.querySelector('.welcome-screen')).toBeTruthy();
      expect(host.querySelector('dc-super-editor')?.hasAttribute('hidden')).toBe(true);
      expect(app.breadcrumbSegments()).toEqual([]);

      // Status bar language label uses human-readable capitalization rather than raw camelCase IDs
      app.onActiveEditorFrameChange({
        totalLines: 10,
        firstLine: 1,
        firstCol: 0,
        lineEnding: 'lf',
        encoding: 'utf8',
        dirty: false,
        language: 'typeScript',
        indentStyle: { useTabs: false, size: 2 },
        caret: { line: 1, column: 1 },
        carets: [{ anchor: { line: 1, column: 1 }, head: { line: 1, column: 1 } }],
        lines: [],
        spans: [],
        decorations: [],
        colors: [],
      });
      expect(app.wb.activeFileDisplayLanguage()).toBe('TypeScript');
    } finally {
      if (prevDesktopDesc) {
        Object.defineProperty(backend, 'isDesktop', prevDesktopDesc);
      } else {
        delete (backend as unknown as Record<string, unknown>)['isDesktop'];
      }
      vi.restoreAllMocks();
    }
  });

  it('syncs SearchReplaceService workspaceRoot and finds real workspace files like index.html in Search Everywhere', async () => {
    const fixture = TestBed.createComponent(App);
    const app = fixture.componentInstance;
    await app.ngOnInit();
    fixture.detectChanges();

    const listFilesSpy = vi
      .spyOn(app.searchService, 'listFiles')
      .mockImplementation(async (query: string) => {
        const all = [
          {
            filePath: '/Users/dev/color-commander/src/index.html',
            relPath: 'src/index.html',
            fileName: 'index.html',
            score: 1000,
          },
          {
            filePath: '/Users/dev/color-commander/src/app/app.ts',
            relPath: 'src/app/app.ts',
            fileName: 'app.ts',
            score: 500,
          },
        ];
        const q = query.trim().toLowerCase();
        return q
          ? all.filter(
              (f) => f.fileName.toLowerCase().includes(q) || f.relPath.toLowerCase().includes(q),
            )
          : all;
      });
    const openFileSpy = vi.spyOn(app.wb, 'openFileInEditor').mockResolvedValue();

    try {
      await app.explorerService.openProject('/Users/dev/color-commander');
      fixture.detectChanges();
      await Promise.resolve();

      expect(app.searchService.workspaceRoot()).toBe('/Users/dev/color-commander');

      app.wb.openCommandPalette();
      fixture.detectChanges();
      await app.wb.refreshPaletteWorkspaceFiles('index.html', 80);
      fixture.detectChanges();
      // The palette loads through @defer.
      await fixture.whenStable();
      fixture.detectChanges();

      const inputEl = fixture.nativeElement.querySelector(
        'input[aria-label="Search Everywhere"]',
      ) as HTMLInputElement | null;
      expect(inputEl).toBeTruthy();
      inputEl!.value = 'index.html';
      inputEl!.dispatchEvent(new Event('input'));
      fixture.detectChanges();

      const items = fixture.nativeElement.querySelectorAll('.dc-palette-item');
      expect(items.length).toBeGreaterThan(0);
      const matchBtn = Array.from(items).find((el) =>
        (el as HTMLElement).textContent?.includes('index.html'),
      ) as HTMLButtonElement | undefined;
      expect(matchBtn).toBeTruthy();
      expect(matchBtn?.textContent).toContain('src/index.html');

      matchBtn?.click();
      fixture.detectChanges();
      expect(openFileSpy).toHaveBeenCalledWith('/Users/dev/color-commander/src/index.html', 1, 1);
      expect(listFilesSpy).toHaveBeenCalledWith('index.html', 80, '/Users/dev/color-commander');
    } finally {
      vi.restoreAllMocks();
    }
  });

  it('Prompt 085: left stripe highlights both split tools, prevents duplicate pnpm panels, and closes only the clicked split tool', async () => {
    const fixture = TestBed.createComponent(App);
    const app = fixture.componentInstance;
    app.layoutService.resetLayout();
    app.hideBottomPanel();
    fixture.detectChanges();

    // Open Outline (primary) + pnpm (secondary). Set the primary slot directly: a stripe click
    // would dock Outline below Project, where pnpm would then replace it (both are bottom tools).
    app.layoutService.toggleSideDock('left', 'structure');
    app.wb.showNpmScriptsInLeftSplit('/workspace/demo/package.json');
    fixture.detectChanges();

    const outlineBtn = fixture.nativeElement.querySelector(
      'nav[aria-label="Left Tool Windows"] button[aria-label="Structure Outline"]',
    ) as HTMLButtonElement | null;
    const pnpmBtn = fixture.nativeElement.querySelector(
      'nav[aria-label="Left Tool Windows"] button[aria-label="npm and pnpm Scripts"]',
    ) as HTMLButtonElement | null;
    expect(outlineBtn?.classList.contains('active')).toBe(true);
    expect(pnpmBtn?.classList.contains('active')).toBe(true);
    expect(outlineBtn?.getAttribute('aria-pressed')).toBe('true');
    expect(pnpmBtn?.getAttribute('aria-pressed')).toBe('true');

    // Clicking Outline closes Outline and promotes pnpm to full height (single primary panel)
    outlineBtn?.click();
    fixture.detectChanges();
    expect(app.layoutService.leftDock().open).toBe(true);
    expect(app.layoutService.leftDock().primaryToolId).toBe('npm');
    expect(app.layoutService.leftDock().secondaryToolId).toBeNull();
    expect(fixture.nativeElement.querySelector('dc-workbench-left-dock dc-split-pane')).toBeNull();

    // Calling showNpmScriptsInLeftSplit while pnpm is already primary must NOT duplicate pnpm
    app.wb.showNpmScriptsInLeftSplit('/workspace/demo/package.json');
    fixture.detectChanges();
    expect(app.layoutService.leftDock().primaryToolId).toBe('npm');
    expect(app.layoutService.leftDock().secondaryToolId).toBeNull();
  });

  it('Prompt 086: exposes Close Project in toolbar project menu and handles Explorer closeProject action', async () => {
    const fixture = TestBed.createComponent(App);
    const app = fixture.componentInstance;
    app.hideBottomPanel();
    fixture.detectChanges();
    await app.explorerService.openProject('/Users/dev/demo-close');
    fixture.detectChanges();

    const projectBtn = fixture.nativeElement.querySelector(
      'button[aria-label="Switch or open project folder"]',
    ) as HTMLButtonElement | null;
    expect(projectBtn).toBeTruthy();
    projectBtn?.click();
    fixture.detectChanges();

    const contextMenu = TestBed.inject(ContextMenuService);
    const menuItems = contextMenu.menu().items;
    const closeItem = menuItems.find((item) => item.id === 'project.closeActive');
    expect(closeItem).toBeTruthy();
    expect(closeItem?.label).toContain('Close Project');

    // Triggering closeProject via Explorer action closes the workspace cleanly
    const active = app.explorerService.activeProject();
    expect(active).toBeTruthy();
    app.onExplorerAction({
      kind: 'closeProject',
      projectId: active!.id,
      node: {
        name: active!.name,
        path: active!.rootPath,
        relativePath: '',
        isDir: true,
        isSymlink: false,
        size: 0,
        fileKind: 'directory',
        extension: null,
        isHidden: false,
        isIgnored: false,
        isExcluded: false,
        directoryMark: null,
        hasChildren: true,
      },
    });
    await new Promise((resolve) => setTimeout(resolve, 20));
    fixture.detectChanges();
    expect(app.explorerService.openProjects().length).toBe(0);
  });
});
