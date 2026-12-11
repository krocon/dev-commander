import { ComponentFixture, TestBed } from '@angular/core/testing';
import { GIT_BACKEND_API } from '@dev-commander/git-browser/backend';
import {
  ProjectExplorerService,
  ProjectTreeNode,
  rankDefaultRootFiles,
} from '@dev-commander/ide-workbench/tokens';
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
      markdownViewMode: 'split',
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

  it('stores and retrieves per-project sessions normalized by root path', async () => {
    const file = new FakeLayoutFile(null);
    provideLayoutFile(file);
    const layout = TestBed.inject(LayoutService);
    await layout.whenHydrated;

    layout.updateProjectSession('/Users/dev/mein-haus/', {
      openFiles: ['/Users/dev/mein-haus/package.json', '/Users/dev/mein-haus/README.md'],
      activeFile: '/Users/dev/mein-haus/README.md',
      expandedPaths: ['/Users/dev/mein-haus'],
    });
    layout.updateProjectSession('/Users/dev/color-commander', {
      openFiles: ['/Users/dev/color-commander/package.json'],
      activeFile: '/Users/dev/color-commander/missing.json',
      expandedPaths: ['/Users/dev/color-commander'],
    });
    TestBed.tick();

    expect(layout.projectSession('/Users/dev/mein-haus')).toEqual({
      openFiles: ['/Users/dev/mein-haus/package.json', '/Users/dev/mein-haus/README.md'],
      activeFile: '/Users/dev/mein-haus/README.md',
      expandedPaths: ['/Users/dev/mein-haus'],
    });
    expect(layout.projectSession('/Users/dev/color-commander/')).toEqual({
      openFiles: ['/Users/dev/color-commander/package.json'],
      activeFile: null,
      expandedPaths: ['/Users/dev/color-commander'],
    });

    // Layout resets preserve per-project sessions too.
    layout.resetLayout();
    TestBed.tick();
    expect(layout.projectSession('/Users/dev/mein-haus')?.openFiles).toEqual([
      '/Users/dev/mein-haus/package.json',
      '/Users/dev/mein-haus/README.md',
    ]);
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
    // With a project already open and zero prior tabs, README.md opens automatically instead of the Welcome dialog.
    expect(app.wb.showWelcomeScreen()).toBe(false);
    expect(openTabPaths(fixture)).toEqual([`${ROOT}/README.md`]);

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

    // Switch Markdown view mode on README.md to 'preview' and verify it survives restart.
    await editor.openFileAt(`${ROOT}/README.md`);
    await settle(fixture);
    const previewOnlyBtn = (fixture.nativeElement as HTMLElement).querySelector<HTMLButtonElement>(
      'button[title="Preview Only"]',
    );
    expect(previewOnlyBtn).toBeTruthy();
    previewOnlyBtn?.click();
    await settle(fixture);
    expect(editor.markdownViewMode()).toBe('preview');
    expect(app.layoutService.session().markdownViewMode).toBe('preview');
    await editor.openFileAt(`${ROOT}/Cargo.toml`);
    await settle(fixture);

    fixture.destroy();
    TestBed.resetTestingModule();

    // --- Restart -------------------------------------------------------------
    fixture = await startDesktopApp();
    app = fixture.componentInstance;

    expect(openTabPaths(fixture)).toEqual([
      `${ROOT}/README.md`,
      `${ROOT}/package.json`,
      `${ROOT}/Cargo.toml`,
    ]);
    expect(app.wb.activeEditorBuffer()?.path).toBe(`${ROOT}/Cargo.toml`);
    expect(app.wb.showWelcomeScreen()).toBe(false);

    expect(minimapToggle(fixture).getAttribute('aria-pressed')).toBe('false');
    expect(app.wb.editorRef()?.minimapVisible()).toBe(false);
    expect(app.layoutService.session().markdownViewMode).toBe('preview');
    expect(app.wb.editorRef()?.markdownViewMode()).toBe('preview');

    expect(app.layoutService.leftDock().open).toBe(true);
    expect(app.layoutService.leftDock().primaryToolId).toBe('project');
    expect(app.layoutService.leftDock().secondaryToolId).toBe('npm');
    expect(app.explorerService.expandedPaths().has(`${ROOT}/apps`)).toBe(true);
  }, 15_000);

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

  it('ignores foreign project files stored in a legacy session on startup', async () => {
    const foreign = '/Users/dev/color-commander';
    const stored: WorkspaceLayout = {
      ...DEFAULT_WORKSPACE_LAYOUT,
      session: {
        openFiles: [
          `${foreign}/main.ts`,
          `${foreign}/package.json`,
          `${ROOT}/package.json`,
          `${ROOT}/README.md`,
        ],
        activeFile: `${foreign}/package.json`,
        minimapEnabled: true,
        expandedPaths: [foreign, ROOT],
      },
    };
    localStorage.setItem('dev-commander.workspace-layout.v1', JSON.stringify(stored));

    const fixture = await startDesktopApp();
    const app = fixture.componentInstance;

    expect(openTabPaths(fixture)).toEqual([`${ROOT}/package.json`, `${ROOT}/README.md`]);
    expect(app.wb.activeEditorBuffer()?.path).toBe(`${ROOT}/README.md`);
    expect(app.layoutService.session().openFiles).toEqual([
      `${ROOT}/package.json`,
      `${ROOT}/README.md`,
    ]);
  });

  it('closes previous project tabs on project switch and restores per-project tabs when switching back', async () => {
    const projectB = '/projects/mein-haus';
    const fixture = await startDesktopApp();
    const app = fixture.componentInstance;
    const editor = app.wb.editorRef()!;

    // Open a second tab in project A (README.md is already auto-opened from project root).
    await editor.openFileAt(`${ROOT}/package.json`);
    await editor.openFileAt(`${ROOT}/README.md`);
    await settle(fixture);
    expect(openTabPaths(fixture)).toEqual([`${ROOT}/README.md`, `${ROOT}/package.json`]);

    // Switch to project B -> project A's tabs must be closed and saved to project A's session.
    await app.wb.loadProjectAtPath(projectB, false);
    await settle(fixture);
    expect(app.explorerService.activeProject()?.rootPath).toBe(projectB);
    expect(openTabPaths(fixture)).toEqual([]);
    expect(app.layoutService.projectSession(ROOT)?.openFiles).toEqual([
      `${ROOT}/README.md`,
      `${ROOT}/package.json`,
    ]);

    // Open a tab in project B, then switch back to project A -> project A's tabs come back.
    await editor.openFileAt(`${projectB}/package.json`);
    await settle(fixture);
    expect(openTabPaths(fixture)).toEqual([`${projectB}/package.json`]);

    await app.wb.loadProjectAtPath(ROOT, false);
    await settle(fixture);
    expect(app.explorerService.activeProject()?.rootPath).toBe(ROOT);
    expect(openTabPaths(fixture)).toEqual([`${ROOT}/README.md`, `${ROOT}/package.json`]);
    expect(app.wb.activeEditorBuffer()?.path).toBe(`${ROOT}/README.md`);

    // Switching back to project B restores project B's tab without project A's tabs.
    await app.wb.loadProjectAtPath(projectB, false);
    await settle(fixture);
    expect(openTabPaths(fixture)).toEqual([`${projectB}/package.json`]);
  });

  it('prompts before switching projects when dirty buffers exist and respects Cancel / Discard', async () => {
    const projectB = '/projects/mein-haus';
    const fixture = await startDesktopApp();
    const app = fixture.componentInstance;
    const editor = app.wb.editorRef()!;
    const editorBackend = TestBed.inject(EDITOR_BACKEND_API);

    const buf = await editor.openFileAt(`${ROOT}/package.json`);
    await editorBackend.insertText(buf.id, '// unsaved\n');
    await editor.selectBuffer(buf.id);
    await settle(fixture);
    expect(app.hasDirtyBuffers()).toBe(true);

    // Attempting to switch projects opens the confirmation modal without switching yet.
    await app.wb.loadProjectAtPath(projectB, false);
    expect(app.wb.unsavedCloseModalOpen()).toBe(true);
    expect(app.wb.pendingUnsavedActionKind()).toBe('switchProject');
    expect(app.explorerService.activeProject()?.rootPath).toBe(ROOT);
    expect(openTabPaths(fixture)).toEqual([`${ROOT}/README.md`, `${ROOT}/package.json`]);

    // Canceling keeps the current project and unsaved buffer intact.
    app.wb.cancelCloseWindow();
    expect(app.wb.unsavedCloseModalOpen()).toBe(false);
    expect(app.explorerService.activeProject()?.rootPath).toBe(ROOT);
    expect(openTabPaths(fixture)).toEqual([`${ROOT}/README.md`, `${ROOT}/package.json`]);

    // Discarding completes the switch to project B and closes project A's tabs.
    await app.wb.loadProjectAtPath(projectB, false);
    await app.wb.discardChangesAndCloseWindow();
    await settle(fixture);
    expect(app.wb.unsavedCloseModalOpen()).toBe(false);
    expect(app.explorerService.activeProject()?.rootPath).toBe(projectB);
    expect(openTabPaths(fixture)).toEqual([]);
  });

  it('closes only buffers of closed projects in multi-root closeProject and closeOtherProjects', async () => {
    const projectB = '/projects/mein-haus';
    const fixture = await startDesktopApp();
    const app = fixture.componentInstance;
    const editor = app.wb.editorRef()!;

    await app.wb.loadProjectAtPath(projectB, true);
    await editor.openFileAt(`${ROOT}/package.json`);
    await editor.openFileAt(`${projectB}/package.json`);
    await settle(fixture);
    expect(openTabPaths(fixture)).toEqual([
      `${ROOT}/README.md`,
      `${ROOT}/package.json`,
      `${projectB}/package.json`,
    ]);

    // Closing project A removes only project A's buffer.
    const projA = app.explorerService.openProjects().find((p) => p.rootPath === ROOT)!;
    await app.wb.closeActiveProject(projA.id, projA.name);
    await settle(fixture);
    expect(openTabPaths(fixture)).toEqual([`${projectB}/package.json`]);

    // Re-attaching A, opening a file in A, then closing other projects keeping B closes A's tab.
    await app.wb.loadProjectAtPath(ROOT, true);
    await editor.openFileAt(`${ROOT}/README.md`);
    await settle(fixture);
    expect(openTabPaths(fixture)).toEqual([`${projectB}/package.json`, `${ROOT}/README.md`]);

    const projB = app.explorerService.openProjects().find((p) => p.rootPath === projectB)!;
    await app.wb.closeOtherProjects(projB.id, projB.name);
    await settle(fixture);
    expect(openTabPaths(fixture)).toEqual([`${projectB}/package.json`]);
  });

  it('prevents stale VCS blame responses from overwriting overlays after switching tabs and formats epoch seconds', async () => {
    const fixture = await startDesktopApp();
    const app = fixture.componentInstance;
    const gitBackend = TestBed.inject(GIT_BACKEND_API);

    let resolveSlowBlame!: (
      lines: readonly {
        readonly lineNumber: number;
        readonly commitHash: string;
        readonly shortHash: string;
        readonly author: string;
        readonly timestamp: string;
        readonly summary: string;
        readonly content: string;
      }[],
    ) => void;
    const slowBlamePromise = new Promise<
      readonly {
        readonly lineNumber: number;
        readonly commitHash: string;
        readonly shortHash: string;
        readonly author: string;
        readonly timestamp: string;
        readonly summary: string;
        readonly content: string;
      }[]
    >((resolve) => {
      resolveSlowBlame = resolve;
    });

    vi.spyOn(gitBackend, 'gutterDiffHunks').mockResolvedValue([]);
    vi.spyOn(gitBackend, 'blameFile').mockReturnValueOnce(slowBlamePromise);

    // Start slow VCS fetch for an in-project file.
    const slowCall = app.refreshActiveEditorVcsOverlays(`${ROOT}/package.json`, true);

    // Before slow blame resolves, switch to a file outside the active repo -> overlays clear.
    await app.refreshActiveEditorVcsOverlays('/Users/dev/color-commander/package.json', true);
    expect(app.activeEditorBlameAnnotations()).toEqual([]);

    // Now the stale blame resolves -> it must NOT overwrite the cleared overlay!
    resolveSlowBlame([
      {
        lineNumber: 1,
        commitHash: 'abcdef1234567',
        shortHash: 'abcdef1',
        author: 'guiexpert',
        timestamp: String(Math.floor(Date.now() / 1000) - 7200),
        summary: 'stale commit from previous file',
        content: '{',
      },
    ]);
    await slowCall;
    expect(app.activeEditorBlameAnnotations()).toEqual([]);

    // Epoch seconds timestamps format into human-readable relative labels when fresh.
    vi.spyOn(gitBackend, 'blameFile').mockResolvedValueOnce([
      {
        lineNumber: 1,
        commitHash: 'abcdef1234567',
        shortHash: 'abcdef1',
        author: 'guiexpert',
        timestamp: String(Math.floor(Date.now() / 1000) - 7200),
        summary: 'fresh commit',
        content: '{',
      },
    ]);
    await app.refreshActiveEditorVcsOverlays(`${ROOT}/package.json`, true);
    expect(app.activeEditorBlameAnnotations()[0]?.relativeTime).toBe('2h ago');
  });

  it('ranks README.md first and falls back to manifests or readable root text files while skipping binaries', () => {
    const mkNode = (name: string, opts: Partial<ProjectTreeNode> = {}): ProjectTreeNode => ({
      name,
      path: `/proj/${name}`,
      relativePath: name,
      isDir: false,
      isSymlink: false,
      size: 128,
      fileKind: 'text',
      extension: name.includes('.') ? (name.split('.').pop() ?? null) : null,
      isHidden: name.startsWith('.'),
      isIgnored: false,
      isExcluded: false,
      directoryMark: null,
      hasChildren: false,
      ...opts,
    });

    const rankedWithReadme = rankDefaultRootFiles([
      mkNode('src', { isDir: true, fileKind: 'directory' }),
      mkNode('video.webm', { fileKind: 'binary' }),
      mkNode('logo.png', { fileKind: 'binary' }),
      mkNode('pnpm-lock.yaml'),
      mkNode('.gitignore'),
      mkNode('package.json', { fileKind: 'json' }),
      mkNode('readme.md', { fileKind: 'markdown' }),
      mkNode('notes.txt'),
    ]);
    expect(rankedWithReadme.map((n) => n.name)).toEqual([
      'readme.md',
      'package.json',
      'notes.txt',
      '.gitignore',
      'pnpm-lock.yaml',
    ]);

    const rankedWithoutReadme = rankDefaultRootFiles([
      mkNode('video.mp4', { fileKind: 'binary' }),
      mkNode('Cargo.lock', { fileKind: 'cargo' }),
      mkNode('Cargo.toml', { fileKind: 'cargo' }),
      mkNode('notes.txt'),
    ]);
    expect(rankedWithoutReadme[0]?.name).toBe('Cargo.toml');
    expect(rankedWithoutReadme.some((n) => n.name === 'video.mp4')).toBe(false);
  });

  it('auto-opens a root file when switching to a project without saved tabs instead of showing the Welcome dialog', async () => {
    const projectWithManifest = '/projects/rust-app';
    const fixture = await startDesktopApp();
    const app = fixture.componentInstance;

    // Seed a root file in the target project (without README.md) to verify Cargo.toml fallback.
    await app.explorerService.openProject(projectWithManifest);
    await app.explorerService.createFile(projectWithManifest, 'Cargo.toml');
    await app.wb.loadProjectAtPath(ROOT, false);
    await settle(fixture);

    // Clear saved session for projectWithManifest so it acts as a fresh project open.
    app.layoutService.updateProjectSession(projectWithManifest, {
      openFiles: [],
      activeFile: null,
      expandedPaths: [],
    });

    await app.wb.loadProjectAtPath(projectWithManifest, false);
    await settle(fixture);
    expect(app.wb.showWelcomeScreen()).toBe(false);
    expect(openTabPaths(fixture)).toEqual([`${projectWithManifest}/Cargo.toml`]);
  });

  it('keeps a file opened in the meantime active when the default root file finishes loading late', async () => {
    const project = '/projects/late-default';
    const userFile = `${project}/opened-by-user.ts`;
    const fixture = await startDesktopApp();
    const app = fixture.componentInstance;

    await app.explorerService.openProject(project);
    await app.explorerService.createFile(project, 'package.json');
    await app.explorerService.createFile(project, 'opened-by-user.ts');
    await app.wb.loadProjectAtPath(ROOT, false);
    await settle(fixture);
    app.layoutService.updateProjectSession(project, {
      openFiles: [],
      activeFile: null,
      expandedPaths: [],
    });

    // Hold the default root file back until the other file is open, as a slow disk would.
    const editorBackend = TestBed.inject(EDITOR_BACKEND_API);
    const realOpen = editorBackend.openBuffer.bind(editorBackend);
    let releaseDefaultFile: () => void = () => undefined;
    const defaultFileHeld = new Promise<void>((resolve) => {
      releaseDefaultFile = resolve;
    });
    let defaultFileRequested = false;
    vi.spyOn(editorBackend, 'openBuffer').mockImplementation(async (path, text) => {
      if (path.endsWith('/late-default/package.json')) {
        defaultFileRequested = true;
        await defaultFileHeld;
      }
      return realOpen(path, text);
    });

    const switching = app.wb.loadProjectAtPath(project, false);
    await vi.waitFor(() => expect(defaultFileRequested).toBe(true));
    await app.wb.openFileInEditor(userFile, 1, 1);
    releaseDefaultFile();
    await switching;
    await settle(fixture);

    const editor = app.wb.editorRef()!;
    const active = editor.buffers().find((b) => b.id === editor.activeBufferId());
    expect(active?.path).toBe(userFile);
    expect(openTabPaths(fixture)).toContain(userFile);
  });
});
