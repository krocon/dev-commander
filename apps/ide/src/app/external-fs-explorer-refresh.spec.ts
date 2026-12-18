import { ComponentFixture, TestBed } from '@angular/core/testing';
import {
  BrowserWorkspaceBackendFake,
  FsChangeEvent,
  ProjectExplorerService,
  WORKSPACE_BACKEND_API,
} from '@dev-commander/ide-workbench';
import { vi } from 'vitest';
import { App } from './app';

const ROOT = '/workspace/dev-commander';

describe('Project explorer: files changed outside the IDE', () => {
  describe('ProjectExplorerService.applyFsChanges', () => {
    let disk: BrowserWorkspaceBackendFake;
    let explorer: ProjectExplorerService;

    const namesIn = (dir: string): string[] =>
      explorer.getDirectoryChildren(dir).map((node) => node.name);

    beforeEach(async () => {
      disk = new BrowserWorkspaceBackendFake();
      TestBed.configureTestingModule({
        providers: [{ provide: WORKSPACE_BACKEND_API, useValue: disk }],
      });
      explorer = TestBed.inject(ProjectExplorerService);
      await explorer.initialize();
    });

    it('shows a file another tool created in a loaded directory', async () => {
      await disk.createFile(`${ROOT}/index.html`, '<!doctype html>');
      expect(namesIn(ROOT)).not.toContain('index.html');

      await explorer.applyFsChanges([{ path: `${ROOT}/index.html`, kind: 'created' }]);

      expect(namesIn(ROOT)).toContain('index.html');
    });

    it('shows a new directory and accepts Windows separators in event paths', async () => {
      await disk.createDirectory(`${ROOT}/public`);

      await explorer.applyFsChanges([
        { path: '\\workspace\\dev-commander\\public', kind: 'created' },
      ]);

      expect(namesIn(ROOT)).toContain('public');
    });

    it('drops a removed entry and the cached content of a removed directory', async () => {
      const project = explorer.activeProject()!;
      await disk.createDirectory(`${ROOT}/tmp-out`);
      await disk.createFile(`${ROOT}/tmp-out/a.txt`, 'a');
      await explorer.reloadDirectory(project.id, ROOT);
      await explorer.expandDirectory(project.id, `${ROOT}/tmp-out`);
      expect(namesIn(`${ROOT}/tmp-out`)).toEqual(['a.txt']);

      await disk.deleteEntry(`${ROOT}/tmp-out`, true);
      await explorer.applyFsChanges([{ path: `${ROOT}/tmp-out`, kind: 'removed' }]);

      expect(namesIn(ROOT)).not.toContain('tmp-out');
      expect(namesIn(`${ROOT}/tmp-out`)).toEqual([]);
      expect(explorer.expandedPaths().has(`${ROOT}/tmp-out`)).toBe(false);
      expect(explorer.errorMessage()).toBeNull();
    });

    it('does not read directories the tree never loaded', async () => {
      const read = vi.spyOn(disk, 'readDirectoryTreeNode');

      await explorer.applyFsChanges([
        { path: `${ROOT}/crates/dc-core/src/deep/new.rs`, kind: 'created' },
      ]);

      expect(read).not.toHaveBeenCalled();
    });

    it('refreshes without a loading state and reads each directory once per batch', async () => {
      const read = vi.spyOn(disk, 'readDirectoryTreeNode');
      const loadingSeen: number[] = [];
      read.mockImplementation(async (...args) => {
        loadingSeen.push(explorer.loadingPaths().size);
        return BrowserWorkspaceBackendFake.prototype.readDirectoryTreeNode.apply(disk, args);
      });

      await explorer.applyFsChanges([
        { path: `${ROOT}/a.txt`, kind: 'created' },
        { path: `${ROOT}/b.txt`, kind: 'created' },
        { path: `${ROOT}/package.json`, kind: 'modified' },
      ]);

      expect(read).toHaveBeenCalledTimes(1);
      expect(loadingSeen).toEqual([0]);
    });

    it('keeps the newest directory content when batches overlap', async () => {
      await disk.createFile(`${ROOT}/first.txt`, '1');
      const first = explorer.applyFsChanges([{ path: `${ROOT}/first.txt`, kind: 'created' }]);
      await disk.createFile(`${ROOT}/second.txt`, '2');
      const second = explorer.applyFsChanges([{ path: `${ROOT}/second.txt`, kind: 'created' }]);
      await Promise.all([first, second]);

      expect(namesIn(ROOT)).toEqual(expect.arrayContaining(['first.txt', 'second.txt']));
    });
  });

  describe('workbench wiring', () => {
    let fixture: ComponentFixture<App>;
    let app: App;

    beforeEach(async () => {
      await TestBed.configureTestingModule({ imports: [App] }).compileComponents();
      fixture = TestBed.createComponent(App);
      app = fixture.componentInstance;
      app.layoutService.resetLayout();
      await app.ngOnInit();
      fixture.detectChanges();
    });

    afterEach(() => {
      vi.restoreAllMocks();
      fixture.destroy();
    });

    it('forwards watcher events to the project explorer', async () => {
      const apply = vi.spyOn(app.wb.explorerService, 'applyFsChanges').mockResolvedValue();
      const events: FsChangeEvent[] = [{ path: `${ROOT}/index.html`, kind: 'created' }];

      app.wb.project.handleWorkspaceFsEvents(events);

      expect(apply).toHaveBeenCalledWith(events);
    });
  });
});
