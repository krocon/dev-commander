import { ComponentFixture, TestBed } from '@angular/core/testing';
import { scrollTopToRevealRow } from '@dev-commander/ide-workbench/project-explorer';
import { ProjectExplorerService } from '@dev-commander/ide-workbench/tokens';
import { vi } from 'vitest';
import { App } from './app';
import { IdeBackendApi } from './core/backend/ide-backend.api';

const ROOT = '/workspace/dev-commander';
const NESTED_FILE = `${ROOT}/crates/dc-core/src/workspace.rs`;

describe('Scroll to source: project tree', () => {
  beforeEach(() => {
    localStorage.clear();
    TestBed.configureTestingModule({});
  });

  it('expands the parent directories, selects the file and asks the tree to scroll', async () => {
    const explorer = TestBed.inject(ProjectExplorerService);
    await explorer.initialize();
    expect(explorer.expandedPaths().has(`${ROOT}/crates`)).toBe(false);

    const revealed = await explorer.selectOpenedFile(NESTED_FILE);

    expect(revealed).toBe(true);
    expect(explorer.selectedPath()).toBe(NESTED_FILE);
    expect(explorer.expandedPaths().has(`${ROOT}/crates`)).toBe(true);
    expect(explorer.expandedPaths().has(`${ROOT}/crates/dc-core`)).toBe(true);
    expect(explorer.expandedPaths().has(`${ROOT}/crates/dc-core/src`)).toBe(true);
    expect(explorer.visibleRows().some((row) => row.node.path === NESTED_FILE)).toBe(true);
    expect(explorer.scrollRequest()?.path).toBe(NESTED_FILE);
  });

  it('asks for a scroll again when the same file becomes active a second time', async () => {
    const explorer = TestBed.inject(ProjectExplorerService);
    await explorer.initialize();

    await explorer.selectOpenedFile(`${ROOT}/README.md`);
    const first = explorer.scrollRequest();
    await explorer.selectOpenedFile(`${ROOT}/README.md`);

    expect(explorer.scrollRequest()?.seq).not.toBe(first?.seq);
  });

  it('leaves the tree untouched for files it cannot show, without reporting an error', async () => {
    const explorer = TestBed.inject(ProjectExplorerService);
    await explorer.initialize();
    explorer.selectPath(`${ROOT}/README.md`);
    const expandedBefore = [...explorer.expandedPaths()];

    expect(await explorer.selectOpenedFile('/somewhere/else/notes.txt')).toBe(false);
    expect(await explorer.selectOpenedFile('src/welcome.ts')).toBe(false);
    expect(await explorer.selectOpenedFile(`${ROOT}/crates/dc-core/src/deleted.rs`)).toBe(false);
    expect(await explorer.selectOpenedFile(`${ROOT}/gone/away/file.ts`)).toBe(false);
    expect(await explorer.selectOpenedFile(`${ROOT}-sibling/README.md`)).toBe(false);

    expect(explorer.selectedPath()).toBe(`${ROOT}/README.md`);
    expect([...explorer.expandedPaths()]).toEqual(expandedBefore);
    expect(explorer.scrollRequest()).toBeNull();
    expect(explorer.errorMessage()).toBeNull();
  });

  it('selects files in excluded directories too', async () => {
    const explorer = TestBed.inject(ProjectExplorerService);
    await explorer.initialize();

    expect(await explorer.selectOpenedFile(`${ROOT}/dist/bundle.js`)).toBe(true);
    expect(explorer.selectedPath()).toBe(`${ROOT}/dist/bundle.js`);
    expect(explorer.errorMessage()).toBeNull();
  });

  it('lets the latest of two overlapping requests win', async () => {
    const explorer = TestBed.inject(ProjectExplorerService);
    await explorer.initialize();

    const slow = explorer.selectOpenedFile(NESTED_FILE);
    const fast = explorer.selectOpenedFile(`${ROOT}/README.md`);

    expect(await slow).toBe(false);
    expect(await fast).toBe(true);
    expect(explorer.selectedPath()).toBe(`${ROOT}/README.md`);
    expect(explorer.expandedPaths().has(`${ROOT}/crates`)).toBe(false);
  });
});

describe('Scroll to source: scroll position', () => {
  const ROW = 24;

  it('keeps the scroll position when the row is already fully visible', () => {
    expect(scrollTopToRevealRow(0, 0, 240)).toBeNull();
    expect(scrollTopToRevealRow(9, 0, 240)).toBeNull();
    expect(scrollTopToRevealRow(12, 5 * ROW, 240)).toBeNull();
  });

  it('centers a row that is below or above the viewport', () => {
    expect(scrollTopToRevealRow(50, 0, 240)).toBe(50 * ROW - (240 - ROW) / 2);
    expect(scrollTopToRevealRow(20, 60 * ROW, 240)).toBe(20 * ROW - (240 - ROW) / 2);
  });

  it('never scrolls above the top of the tree', () => {
    expect(scrollTopToRevealRow(1, 30 * ROW, 240)).toBe(0);
  });
});

describe('Scroll to source: workbench', () => {
  let fixture: ComponentFixture<App>;

  const originalResizeObserver = globalThis.ResizeObserver;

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

  // Mounting the App is setup, not the behavior under test. The first mount in this file also
  // pays the one-time compilation of the whole workbench, which on a busy machine used up most
  // of the first test's time budget before its first step ran.
  beforeEach(async () => {
    localStorage.clear();
    fixture = await startApp();
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  async function startApp(): Promise<ComponentFixture<App>> {
    await TestBed.configureTestingModule({ imports: [App] }).compileComponents();
    const backend = TestBed.inject(IdeBackendApi);
    vi.spyOn(backend, 'getCliLaunchContext').mockResolvedValue(null);
    const fixture = TestBed.createComponent(App);
    await fixture.componentInstance.ngOnInit();
    await settle(fixture);
    if (fixture.componentInstance.explorerService.openProjects().length === 0) {
      await fixture.componentInstance.explorerService.initialize();
      await settle(fixture);
    }
    // The editor seeds its demo tabs asynchronously; later than this they would steal the
    // active tab from a file that a test has already opened.
    await editorOf(fixture).ready;
    await settle(fixture);
    return fixture;
  }

  /** Renders until `assertion` holds; fails with its error if it never does. */
  async function eventually(assertion: () => void): Promise<void> {
    await vi.waitFor(
      () => {
        fixture.detectChanges();
        assertion();
      },
      { interval: 10 },
    );
  }

  async function settle(fixture: ComponentFixture<App>): Promise<void> {
    for (let i = 0; i < 4; i++) {
      fixture.detectChanges();
      await new Promise((resolve) => setTimeout(resolve, 20));
    }
    fixture.detectChanges();
  }

  function editorOf(fixture: ComponentFixture<App>) {
    const editor = fixture.componentInstance.wb.editorRef();
    if (!editor) {
      throw new Error('editor not rendered');
    }
    return editor;
  }

  function selectedRowPath(fixture: ComponentFixture<App>): string | null {
    return (
      (fixture.nativeElement as HTMLElement)
        .querySelector('[role="treeitem"].selected')
        ?.getAttribute('data-row-path') ?? null
    );
  }

  it('selects the file of the active tab whenever the active tab changes', async () => {
    const app = fixture.componentInstance;
    const editor = editorOf(fixture);

    await editor.openFileAt(`${ROOT}/README.md`);
    await eventually(() => expect(selectedRowPath(fixture)).toBe(`${ROOT}/README.md`));
    expect(app.explorerService.selectedPath()).toBe(`${ROOT}/README.md`);

    await editor.openFileAt(NESTED_FILE);
    await eventually(() => expect(selectedRowPath(fixture)).toBe(NESTED_FILE));
    expect(app.explorerService.selectedPath()).toBe(NESTED_FILE);

    // The user collapses the folder, then goes back to the other tab and returns.
    app.explorerService.collapseDirectory(`${ROOT}/crates`);
    const readme = editor.buffers().find((b) => b.path === `${ROOT}/README.md`);
    const nested = editor.buffers().find((b) => b.path === NESTED_FILE);
    await editor.selectBuffer(readme!.id);
    await eventually(() => expect(selectedRowPath(fixture)).toBe(`${ROOT}/README.md`));
    await settle(fixture); // The folder has to stay collapsed.
    expect(app.explorerService.expandedPaths().has(`${ROOT}/crates`)).toBe(false);

    await editor.selectBuffer(nested!.id);
    await eventually(() => expect(selectedRowPath(fixture)).toBe(NESTED_FILE));
    expect(app.explorerService.expandedPaths().has(`${ROOT}/crates`)).toBe(true);

    // Selecting in the tree must not pull keyboard focus out of the editor.
    await settle(fixture);
    expect(document.activeElement?.getAttribute('role')).not.toBe('treeitem');

    // Closing the active tab activates another one, which is selected in turn.
    // (The demo buffers of the browser preview are closed first, so README is next.)
    for (const demo of editor.buffers().filter((b) => !b.path?.startsWith(`${ROOT}/`))) {
      await editor.closeTab(demo.id, { force: true });
    }
    await settle(fixture); // The selection has to stay where it is.
    expect(selectedRowPath(fixture)).toBe(NESTED_FILE);
    await editor.closeTab(nested!.id);
    await eventually(() => expect(selectedRowPath(fixture)).toBe(`${ROOT}/README.md`));
    expect(app.wb.activeEditorBuffer()?.path).toBe(`${ROOT}/README.md`);
  });

  it('does nothing while the option is switched off', async () => {
    const app = fixture.componentInstance;
    app.wb.settingsStore.patchDirectories({ selectOpenedFile: false });
    app.wb.settingsStore.apply();
    await settle(fixture);
    const before = app.explorerService.selectedPath();

    await editorOf(fixture).openFileAt(NESTED_FILE);
    await settle(fixture);

    expect(app.explorerService.selectedPath()).toBe(before);
    expect(app.explorerService.expandedPaths().has(`${ROOT}/crates`)).toBe(false);

    // Switching it on selects the file that is active right now.
    app.wb.settingsStore.patchDirectories({ selectOpenedFile: true });
    app.wb.settingsStore.apply();
    await settle(fixture);
    expect(app.explorerService.selectedPath()).toBe(NESTED_FILE);
  });

  it('expands nothing while the Project panel is closed and catches up when it opens', async () => {
    const app = fixture.componentInstance;
    app.layoutService.toggleSideDock('left');
    await settle(fixture);
    expect(app.layoutService.leftDock().open).toBe(false);

    await editorOf(fixture).openFileAt(NESTED_FILE);
    await settle(fixture);
    expect(app.explorerService.expandedPaths().has(`${ROOT}/crates`)).toBe(false);
    expect(app.explorerService.selectedPath()).not.toBe(NESTED_FILE);

    app.layoutService.toggleSideDock('left');
    await settle(fixture);
    expect(app.explorerService.selectedPath()).toBe(NESTED_FILE);
    expect(selectedRowPath(fixture)).toBe(NESTED_FILE);
  });

  it('ignores tabs whose file is not part of the project', async () => {
    const app = fixture.componentInstance;
    const editor = editorOf(fixture);
    await editor.openFileAt(`${ROOT}/README.md`);
    await settle(fixture);

    await editor.openFileAt('/tmp/outside/scratch.txt').catch(() => undefined);
    await settle(fixture);

    expect(app.explorerService.selectedPath()).toBe(`${ROOT}/README.md`);
    expect(app.explorerService.errorMessage()).toBeNull();
  });
});
