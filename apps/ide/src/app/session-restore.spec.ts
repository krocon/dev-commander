import { ComponentFixture, TestBed } from '@angular/core/testing';
import { ProjectExplorerService } from '@dev-commander/ide-workbench/tokens';
import { EDITOR_BACKEND_API } from '@dev-commander/super-editor';
import {
  DEFAULT_WORKSPACE_LAYOUT,
  LAYOUT_PERSISTENCE,
  LayoutPersistenceAdapter,
  LayoutService,
  WorkspaceLayout,
} from '@dev-commander/ui-kit';
import { vi } from 'vitest';
import { App } from './app';
import { IdeBackendApi } from './core/backend/ide-backend.api';

const ROOT = '/workspace/dev-commander';

/** In-memory stand-in for the desktop layout file (workspace_layout.json). */
class FakeLayoutFile implements LayoutPersistenceAdapter {
  stored: WorkspaceLayout | null;
  readonly saves: WorkspaceLayout[] = [];
  private releaseLoad: (() => void) | null = null;

  constructor(stored: WorkspaceLayout | null, holdLoad = false) {
    this.stored = stored;
    if (holdLoad) {
      this.loadGate = new Promise<void>((resolve) => {
        this.releaseLoad = resolve;
      });
    }
  }

  private readonly loadGate: Promise<void> = Promise.resolve();

  release(): void {
    this.releaseLoad?.();
  }

  async load(): Promise<WorkspaceLayout | null> {
    await this.loadGate;
    return this.stored;
  }

  async save(layout: WorkspaceLayout): Promise<void> {
    this.saves.push(layout);
    this.stored = layout;
  }
}

function provideLayoutFile(file: FakeLayoutFile): void {
  TestBed.configureTestingModule({
    providers: [{ provide: LAYOUT_PERSISTENCE, useValue: file }],
  });
}

describe('Session restore: layout persistence', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it('restores panels, tool slots and session from the stored layout on start', async () => {
    const file = new FakeLayoutFile({
      ...DEFAULT_WORKSPACE_LAYOUT,
      leftDock: {
        open: true,
        sizePx: 420,
        primaryToolId: 'project',
        secondaryToolId: 'npm',
        splitRatio: 0.7,
      },
      bottomDock: { open: false, heightPx: 300, activeToolId: 'terminal' },
      pinnedLeftTools: ['project', 'npm'],
      leftToolPlacement: { docker: 'bottom' },
      session: {
        openFiles: [`${ROOT}/package.json`, `${ROOT}/README.md`],
        activeFile: `${ROOT}/README.md`,
        minimapEnabled: false,
        expandedPaths: [ROOT, `${ROOT}/apps`],
      },
    });
    provideLayoutFile(file);

    const layout = TestBed.inject(LayoutService);
    await layout.whenHydrated;

    expect(layout.leftDock().primaryToolId).toBe('project');
    expect(layout.leftDock().secondaryToolId).toBe('npm');
    expect(layout.leftDock().sizePx).toBe(420);
    expect(layout.bottomDock().open).toBe(false);
    expect(layout.pinnedLeftTools()).toEqual(['project', 'npm']);
    expect(layout.leftToolPlacement('docker')).toBe('bottom');
    expect(layout.session().openFiles).toEqual([`${ROOT}/package.json`, `${ROOT}/README.md`]);
    expect(layout.session().activeFile).toBe(`${ROOT}/README.md`);
    expect(layout.session().minimapEnabled).toBe(false);
    expect(layout.session().expandedPaths).toEqual([ROOT, `${ROOT}/apps`]);
  });

  it('never overwrites the stored layout before it has been loaded', async () => {
    const stored: WorkspaceLayout = {
      ...DEFAULT_WORKSPACE_LAYOUT,
      leftDock: { ...DEFAULT_WORKSPACE_LAYOUT.leftDock, secondaryToolId: 'npm' },
    };
    const file = new FakeLayoutFile(stored, true);
    provideLayoutFile(file);

    const layout = TestBed.inject(LayoutService);
    TestBed.tick();
    await Promise.resolve();
    expect(file.saves).toEqual([]);

    file.release();
    await layout.whenHydrated;
    TestBed.tick();

    expect(layout.leftDock().secondaryToolId).toBe('npm');
    expect(file.saves.every((saved) => saved.leftDock.secondaryToolId === 'npm')).toBe(true);
  });

  it('keeps locally stored tool slots and session when the layout file predates them', async () => {
    const local: WorkspaceLayout = {
      ...DEFAULT_WORKSPACE_LAYOUT,
      pinnedLeftTools: ['project', 'docker'],
      leftToolPlacement: { docker: 'bottom' },
      session: {
        openFiles: [`${ROOT}/package.json`],
        activeFile: `${ROOT}/package.json`,
        minimapEnabled: false,
        expandedPaths: [],
      },
    };
    localStorage.setItem('dev-commander.workspace-layout.v1', JSON.stringify(local));
    // What the old backend model returned: no pins, no slots, no session.
    const file = new FakeLayoutFile({
      leftDock: { ...DEFAULT_WORKSPACE_LAYOUT.leftDock, sizePx: 333 },
      rightDock: DEFAULT_WORKSPACE_LAYOUT.rightDock,
      bottomDock: DEFAULT_WORKSPACE_LAYOUT.bottomDock,
      editorTree: DEFAULT_WORKSPACE_LAYOUT.editorTree,
      activePaneId: 'pane-main',
    });
    provideLayoutFile(file);

    const layout = TestBed.inject(LayoutService);
    await layout.whenHydrated;

    expect(layout.leftDock().sizePx).toBe(333);
    expect(layout.pinnedLeftTools()).toEqual(['project', 'docker']);
    expect(layout.leftToolPlacement('docker')).toBe('bottom');
    expect(layout.session().openFiles).toEqual([`${ROOT}/package.json`]);
    expect(layout.session().minimapEnabled).toBe(false);
  });

  it('saves session changes and keeps them across a layout reset', async () => {
    const file = new FakeLayoutFile(null);
    provideLayoutFile(file);
    const layout = TestBed.inject(LayoutService);
    await layout.whenHydrated;

    layout.updateSession({
      openFiles: [`${ROOT}/a.ts`, `${ROOT}/a.ts`, `${ROOT}/b.ts`],
      activeFile: `${ROOT}/b.ts`,
      minimapEnabled: false,
    });
    TestBed.tick();

    expect(file.stored?.session).toEqual({
      openFiles: [`${ROOT}/a.ts`, `${ROOT}/b.ts`],
      activeFile: `${ROOT}/b.ts`,
      minimapEnabled: false,
      expandedPaths: [],
    });

    layout.toggleLeftTool('npm');
    layout.resetLayout();
    TestBed.tick();
    expect(layout.leftDock().secondaryToolId).toBeNull();
    expect(file.stored?.session?.openFiles).toEqual([`${ROOT}/a.ts`, `${ROOT}/b.ts`]);

    // An active file that is not open is dropped instead of restored blindly.
    layout.updateSession({ activeFile: `${ROOT}/missing.ts` });
    expect(layout.session().activeFile).toBeNull();
  });
});

describe('Session restore: project tree', () => {
  beforeEach(() => {
    localStorage.clear();
    TestBed.configureTestingModule({});
  });

  it('re-expands the directories of the last session once the projects are loaded', async () => {
    const explorer = TestBed.inject(ProjectExplorerService);

    await explorer.restoreExpandedDirectories([
      `${ROOT}/apps/ide`,
      `${ROOT}/apps`,
      `${ROOT}/gone-since-last-session/sub`,
      '/outside/of/any/project',
    ]);
    expect(explorer.expandedRestorePending()).toBe(true);
    expect(explorer.expandedPaths().size).toBe(0);

    await explorer.initialize();

    expect(explorer.expandedRestorePending()).toBe(false);
    expect(explorer.expandedPaths().has(ROOT)).toBe(true);
    expect(explorer.expandedPaths().has(`${ROOT}/apps`)).toBe(true);
    expect(explorer.expandedPaths().has(`${ROOT}/apps/ide`)).toBe(true);
    expect(explorer.expandedPaths().has('/outside/of/any/project')).toBe(false);
    expect(explorer.errorMessage()).toBeNull();
    const names = explorer.visibleRows().map((row) => row.node.name);
    expect(names).toContain('ide');
    expect(names).toContain('src');
  });
});

describe('Session restore: workbench restart', () => {
  const originalResizeObserver = globalThis.ResizeObserver;
  let restoreDesktop: () => void = () => undefined;

  beforeAll(() => {
    if (typeof globalThis.ResizeObserver === 'undefined') {
      class MockResizeObserver {
        readonly observe = vi.fn();
        readonly unobserve = vi.fn();
        readonly disconnect = vi.fn();
      }
      globalThis.ResizeObserver = MockResizeObserver as unknown as typeof ResizeObserver;
    }
  });

  afterAll(() => {
    if (originalResizeObserver === undefined) {
      delete (globalThis as Record<string, unknown>)['ResizeObserver'];
    } else {
      globalThis.ResizeObserver = originalResizeObserver;
    }
  });

  beforeEach(() => {
    localStorage.clear();
  });

  afterEach(() => {
    restoreDesktop();
    vi.restoreAllMocks();
  });

  /** Boots the app the way a desktop start does and waits for the restore to finish. */
  async function startDesktopApp(beforeStart?: () => void): Promise<ComponentFixture<App>> {
    await TestBed.configureTestingModule({ imports: [App] }).compileComponents();
    beforeStart?.();
    const backend = TestBed.inject(IdeBackendApi);
    const prev = Object.getOwnPropertyDescriptor(backend, 'isDesktop');
    Object.defineProperty(backend, 'isDesktop', { get: () => true, configurable: true });
    restoreDesktop = () => {
      if (prev) {
        Object.defineProperty(backend, 'isDesktop', prev);
      } else {
        delete (backend as unknown as Record<string, unknown>)['isDesktop'];
      }
    };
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

    const fixture = TestBed.createComponent(App);
    await fixture.componentInstance.ngOnInit();
    await settle(fixture);
    return fixture;
  }

  async function settle(fixture: ComponentFixture<App>): Promise<void> {
    for (let i = 0; i < 4; i++) {
      fixture.detectChanges();
      await new Promise((resolve) => setTimeout(resolve, 20));
    }
    fixture.detectChanges();
  }

  function openTabPaths(fixture: ComponentFixture<App>): (string | null)[] {
    return (
      fixture.componentInstance.wb
        .editorRef()
        ?.buffers()
        .map((b) => b.path) ?? []
    );
  }

  function minimapToggle(fixture: ComponentFixture<App>): HTMLButtonElement {
    const button = (fixture.nativeElement as HTMLElement).querySelector<HTMLButtonElement>(
      'button[aria-label="Toggle code minimap"]',
    );
    if (!button) {
      throw new Error('minimap toggle not rendered');
    }
    return button;
  }

  it('reopens tabs, active file, minimap switch, panels and tree after a restart', async () => {
    // --- First session -------------------------------------------------------
    let fixture = await startDesktopApp();
    let app = fixture.componentInstance;
    expect(app.wb.showWelcomeScreen()).toBe(true);

    const editor = app.wb.editorRef();
    if (!editor) {
      throw new Error('editor not rendered');
    }
    await editor.openFileAt(`${ROOT}/package.json`);
    await editor.openFileAt(`${ROOT}/Cargo.toml`);
    await editor.openFileAt(`${ROOT}/README.md`);
    await editor.openFileAt(`${ROOT}/Cargo.toml`);

    app.layoutService.resetLayout();
    app.wb.selectLeftTool('npm');
    await app.explorerService.expandDirectory('proj-dev-commander', `${ROOT}/apps`);

    expect(minimapToggle(fixture).getAttribute('aria-pressed')).toBe('true');
    minimapToggle(fixture).click();
    await settle(fixture);
    expect(minimapToggle(fixture).getAttribute('aria-pressed')).toBe('false');

    fixture.destroy();
    TestBed.resetTestingModule();

    // --- Restart -------------------------------------------------------------
    fixture = await startDesktopApp();
    app = fixture.componentInstance;

    expect(openTabPaths(fixture)).toEqual([
      `${ROOT}/package.json`,
      `${ROOT}/Cargo.toml`,
      `${ROOT}/README.md`,
    ]);
    expect(app.wb.activeEditorBuffer()?.path).toBe(`${ROOT}/Cargo.toml`);
    expect(app.wb.showWelcomeScreen()).toBe(false);

    expect(minimapToggle(fixture).getAttribute('aria-pressed')).toBe('false');
    expect(app.wb.editorRef()?.minimapVisible()).toBe(false);

    expect(app.layoutService.leftDock().open).toBe(true);
    expect(app.layoutService.leftDock().primaryToolId).toBe('project');
    expect(app.layoutService.leftDock().secondaryToolId).toBe('npm');
    expect(app.explorerService.expandedPaths().has(`${ROOT}/apps`)).toBe(true);
  });

  it('skips files that no longer exist and still loads the project with its panel hidden', async () => {
    const stored: WorkspaceLayout = {
      ...DEFAULT_WORKSPACE_LAYOUT,
      leftDock: { ...DEFAULT_WORKSPACE_LAYOUT.leftDock, open: false },
      session: {
        openFiles: [`${ROOT}/package.json`, `${ROOT}/deleted.ts`, `${ROOT}/README.md`],
        activeFile: `${ROOT}/deleted.ts`,
        minimapEnabled: true,
        expandedPaths: [],
      },
    };
    localStorage.setItem('dev-commander.workspace-layout.v1', JSON.stringify(stored));

    const fixture = await startDesktopApp(() => {
      const editorBackend = TestBed.inject(EDITOR_BACKEND_API);
      const realOpen = editorBackend.openBuffer.bind(editorBackend);
      vi.spyOn(editorBackend, 'openBuffer').mockImplementation(async (path, text) => {
        if (path.endsWith('deleted.ts')) {
          throw new Error('No such file or directory');
        }
        return realOpen(path, text);
      });
    });
    const app = fixture.componentInstance;

    expect(openTabPaths(fixture)).toEqual([`${ROOT}/package.json`, `${ROOT}/README.md`]);
    expect(app.wb.activeEditorBuffer()?.path).toBe(`${ROOT}/README.md`);
    expect(app.layoutService.leftDock().open).toBe(false);
    expect(app.explorerService.openProjects().map((p) => p.rootPath)).toEqual([ROOT]);
    // The vanished file is forgotten, so the next start does not try it again.
    expect(app.layoutService.session().openFiles).toEqual([
      `${ROOT}/package.json`,
      `${ROOT}/README.md`,
    ]);
  });

  it('writes the word-wrap toolbar switch back to the editor settings', async () => {
    const fixture = await startDesktopApp();
    const app = fixture.componentInstance;
    const before = app.settingsStore.committed().editorGeneral.softWrapsEnabled;

    app.wb.onEditorWordWrapChange(!before);

    expect(app.settingsStore.committed().editorGeneral.softWrapsEnabled).toBe(!before);
  });
});
