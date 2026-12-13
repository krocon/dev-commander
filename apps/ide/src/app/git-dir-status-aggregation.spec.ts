import { TestBed } from '@angular/core/testing';
import {
  FlatTreeRow,
  GitStatusIndex,
  GitStatusLookup,
  GitWorkingTreeEntry,
  ProjectExplorerActionEvent,
  ProjectExplorerComponent,
  ProjectExplorerService,
} from '@dev-commander/ide-workbench';
import { describe, expect, it } from 'vitest';

const untracked = (path: string): GitWorkingTreeEntry => ({
  path,
  status: 'untracked',
  staged: false,
  unstaged: true,
});
const modified = (path: string, staged = false): GitWorkingTreeEntry => ({
  path,
  status: 'modified',
  staged,
  unstaged: !staged,
});

describe('Prompt 031 - directory Git status aggregation', () => {
  describe('GitStatusIndex', () => {
    it('bubbles an untracked file up to its folders and the repository root', () => {
      const index = GitStatusIndex.fromEntries([untracked('site/css/app.css')]);

      expect(index.summary('site/css/app.css')).toEqual({
        status: 'untracked',
        hasStagedChanges: false,
        hasUnstagedChanges: false,
        hasUntrackedChanges: true,
      });
      expect(index.summary('site/css')?.status).toBe('untracked');
      expect(index.summary('site')?.status).toBe('untracked');
      expect(index.summary('site')?.hasUntrackedChanges).toBe(true);
      expect(index.summary('')?.status).toBe('untracked');
      expect(index.summary('src')).toBeNull();
    });

    it('prefers conflict > modified > deleted > renamed > added > untracked for folders', () => {
      const entries: GitWorkingTreeEntry[] = [untracked('site/new.txt')];
      const expectDir = (status: string) =>
        expect(GitStatusIndex.fromEntries(entries).summary('site')?.status).toBe(status);

      expectDir('untracked');
      entries.push({ path: 'site/a.txt', status: 'added', staged: true, unstaged: false });
      expectDir('added');
      entries.push({ path: 'site/r.txt', status: 'renamed', staged: true, unstaged: false });
      expectDir('renamed');
      entries.push({ path: 'site/d.txt', status: 'deleted', staged: false, unstaged: true });
      expectDir('deleted');
      entries.push(modified('site/index.html'));
      expectDir('modified');
      entries.push({ path: 'site/c.txt', status: 'conflicted', staged: false, unstaged: true });
      expectDir('conflict');

      const summary = GitStatusIndex.fromEntries(entries).summary('site');
      expect(summary).toEqual({
        status: 'conflict',
        hasStagedChanges: true,
        hasUnstagedChanges: true,
        hasUntrackedChanges: true,
      });
    });

    it('never bubbles ignored or clean entries and keeps sibling prefixes apart', () => {
      const index = GitStatusIndex.fromStatusMap(
        new Map([
          ['dist/out.js', 'ignored'],
          ['docs/readme.md', 'clean'],
          ['site2/x.txt', 'modified'],
        ]),
      );
      expect(index.summary('dist')).toBeNull();
      expect(index.summary('docs')).toBeNull();
      expect(index.summary('dist/out.js')?.status).toBe('ignored');
      expect(index.summary('site')).toBeNull();
      expect(index.summary('site2')?.status).toBe('modified');
    });

    it('lists the affected files below a path and inherits untracked folders downwards', () => {
      const index = GitStatusIndex.fromEntries([
        untracked('site/index.html'),
        modified('site/app.js'),
        modified('site2/other.js'),
        untracked('fresh/'),
      ]);
      expect([...index.affectedPaths('site')].sort()).toEqual(['site/app.js', 'site/index.html']);
      expect(index.affectedPaths('site/app.js')).toEqual(['site/app.js']);
      expect(index.affectedPaths('').length).toBe(4);
      expect(index.summary('fresh')?.status).toBe('untracked');
      expect(index.hasUntrackedAncestor('fresh/deep/file.txt')).toBe(true);
      expect(index.hasUntrackedAncestor('site/deep/file.txt')).toBe(false);
    });
  });

  describe('ProjectExplorerService', () => {
    const ROOT = '/workspace/dev-commander';

    async function setup(): Promise<ProjectExplorerService> {
      TestBed.configureTestingModule({});
      const explorer = TestBed.inject(ProjectExplorerService);
      await explorer.initialize();
      await explorer.restoreExpandedDirectories([ROOT, `${ROOT}/apps`, `${ROOT}/apps/ide`]);
      explorer.setGitStatuses(new Map());
      return explorer;
    }
    const rowFor = (explorer: ProjectExplorerService, relativePath: string): FlatTreeRow => {
      const row = explorer.visibleRows().find((r) => r.node.relativePath === relativePath);
      if (!row) {
        throw new Error(`row ${relativePath} is not visible`);
      }
      return row;
    };

    it('colors folders with untracked or modified children', async () => {
      const explorer = await setup();
      expect(rowFor(explorer, 'apps').gitStatus).toBe('clean');

      explorer.setWorkingTreeFiles(ROOT, [untracked('apps/ide/src/new-file.ts')]);
      expect(rowFor(explorer, 'apps').gitStatus).toBe('untracked');
      expect(rowFor(explorer, 'apps/ide').gitStatus).toBe('untracked');
      expect(rowFor(explorer, 'crates').gitStatus).toBe('clean');

      explorer.setWorkingTreeFiles(ROOT, [
        untracked('apps/ide/src/new-file.ts'),
        modified('apps/ide/src/app.component.ts'),
      ]);
      expect(rowFor(explorer, 'apps').gitStatus).toBe('modified');
      expect(rowFor(explorer, 'README.md').gitStatus).toBe('clean');
    });

    it('describes files, folders and the repository root for the Git menu', async () => {
      const explorer = await setup();
      expect(explorer.gitContextFor(`${ROOT}/apps`).isGitRepo).toBe(false);

      explorer.setWorkingTreeFiles(ROOT, [
        untracked('apps/ide/src/new-file.ts'),
        modified('apps/ide/src/app.component.ts', true),
      ]);

      expect(explorer.gitContextFor(`${ROOT}/apps`)).toEqual({
        isGitRepo: true,
        isRepoRoot: false,
        relativePath: 'apps',
        status: 'modified',
        hasStagedChanges: true,
        hasUnstagedChanges: false,
        hasUntrackedChanges: true,
        affectedPaths: ['apps/ide/src/new-file.ts', 'apps/ide/src/app.component.ts'],
        // Prompt 033: repository facts; none reported yet, local changes from the working tree.
        repo: {
          stashCount: 0,
          remoteCount: 0,
          hostingProvider: null,
          hasCommits: true,
          hasDirtyBuffers: false,
          hasLocalChanges: true,
        },
      });
      explorer.setRepoFacts(ROOT, { stashCount: 2, remoteCount: 1, hostingProvider: 'gitlab' });
      expect(explorer.gitContextFor(`${ROOT}/README.md`).repo).toEqual({
        stashCount: 2,
        remoteCount: 1,
        hostingProvider: 'gitlab',
        hasCommits: true,
        hasDirtyBuffers: false,
        hasLocalChanges: true,
      });
      const root = explorer.gitContextFor(ROOT);
      expect(root.isRepoRoot).toBe(true);
      expect(root.relativePath).toBe('');
      expect(root.status).toBe('modified');
      const clean = explorer.gitContextFor(`${ROOT}/README.md`);
      expect(clean.status).toBe('clean');
      expect(clean.isGitRepo).toBe(true);
      expect(clean.affectedPaths).toEqual([]);

      explorer.setWorkingTreeFiles(ROOT, []);
      expect(explorer.gitContextFor(ROOT).repo.hasLocalChanges).toBe(false);
      // An unsaved editor buffer of the repository counts as a local change (Stash saves it).
      explorer.setRepoFacts(ROOT, { hasDirtyBuffers: true });
      expect(explorer.gitContextFor(ROOT).repo.hasLocalChanges).toBe(true);
      expect(explorer.gitContextFor(ROOT).repo.stashCount).toBe(2);
      explorer.setRepoFacts(ROOT, { hasDirtyBuffers: false });
      explorer.setRepoFacts(ROOT, null);
      expect(explorer.gitContextFor(ROOT).repo.stashCount).toBe(0);
      explorer.clearWorkingTree(ROOT);
      expect(explorer.gitContextFor(`${ROOT}/apps`).isGitRepo).toBe(false);
      expect(rowFor(explorer, 'apps').gitStatus).toBe('clean');
    });

    it('keeps the working trees of two project roots apart', async () => {
      const explorer = await setup();
      const OTHER = '/workspace/second-project';
      explorer.setWorkingTreeFiles(ROOT, [modified('src/a.ts')]);
      explorer.setWorkingTreeFiles(OTHER, [untracked('src/a.ts')]);

      expect(explorer.gitContextFor(`${ROOT}/src/a.ts`).status).toBe('modified');
      expect(explorer.gitContextFor(`${OTHER}/src/a.ts`).status).toBe('untracked');
      expect(explorer.gitContextFor(`${OTHER}/src`).status).toBe('untracked');

      explorer.setWorkingTreeFiles(ROOT, []);
      expect(explorer.gitContextFor(`${ROOT}/src/a.ts`).status).toBe('clean');
      expect(explorer.gitContextFor(`${OTHER}/src/a.ts`).status).toBe('untracked');
    });

    it('does not leak the status of one root onto the same relative path in another root', async () => {
      const explorer = await setup();
      // The workbench feeds both the legacy map (relative + absolute keys) and the working tree.
      explorer.setGitStatuses(
        new Map([
          ['README.md', 'modified'],
          [`${ROOT}/README.md`, 'modified'],
        ]),
      );
      explorer.setWorkingTreeFiles(ROOT, [modified('README.md')]);
      expect(rowFor(explorer, 'README.md').gitStatus).toBe('modified');

      const lookup = (path: string) => explorer.gitContextFor(path).status;
      expect(lookup(`${ROOT}/README.md`)).toBe('modified');
      expect(lookup('/workspace/second-project/README.md')).toBe('clean');
      // Tree rows of an attached second project carry the same relative path.
      const rows = new GitStatusLookup(
        new Map([[ROOT, GitStatusIndex.fromEntries([modified('README.md')])]]),
        explorer.gitStatuses(),
      );
      const node = (path: string) => ({
        path,
        relativePath: 'README.md',
        isIgnored: false,
        isExcluded: false,
      });
      expect(rows.statusFor(node(`${ROOT}/README.md`))).toBe('modified');
      expect(rows.statusFor(node('/workspace/second-project/README.md'))).toBe('clean');
    });

    it('still aggregates statuses that arrive through the legacy status map', async () => {
      const explorer = await setup();
      explorer.setGitStatuses(
        new Map([
          ['apps/ide/src/app.component.ts', 'modified'],
          [`${ROOT}/apps/ide/src/app.component.ts`, 'modified'],
        ]),
      );
      expect(rowFor(explorer, 'apps').gitStatus).toBe('modified');
      expect(explorer.gitStatuses().get('apps/ide/src/app.component.ts')).toBe('modified');
    });
  });

  describe('ProjectExplorerComponent Git submenu', () => {
    const ROOT = '/workspace/dev-commander';

    it('offers the shared menu and enables Add for a folder with untracked files', async () => {
      await TestBed.configureTestingModule({
        imports: [ProjectExplorerComponent],
      }).compileComponents();
      const fixture = TestBed.createComponent(ProjectExplorerComponent);
      fixture.detectChanges();
      const explorer = TestBed.inject(ProjectExplorerService);
      await explorer.initialize();
      explorer.setGitStatuses(new Map());
      explorer.setWorkingTreeFiles(ROOT, [untracked('apps/ide/src/new-file.ts')]);
      const emitted: ProjectExplorerActionEvent[] = [];
      fixture.componentInstance.actionRequested.subscribe((ev) => emitted.push(ev));

      const rows = explorer.visibleRows();
      const appsRow = rows.find((r) => r.node.relativePath === 'apps');
      const readmeRow = rows.find((r) => r.node.relativePath === 'README.md');
      if (!appsRow || !readmeRow) {
        throw new Error('fixture rows missing');
      }
      const gitOf = (row: FlatTreeRow) =>
        fixture.componentInstance.buildContextMenuItems(row).find((m) => m.id === 'explorer.git');

      const folderGit = gitOf(appsRow);
      expect(folderGit?.children?.map((c) => c.id)).toEqual([
        'explorer.gitCommit',
        'explorer.gitAdd',
        'explorer.gitAddToGitignore',
        'explorer.gitBlame',
        'explorer.gitShowDiff',
        'explorer.gitCompareWithRevision',
        'explorer.gitCompareWithBranch',
        'explorer.gitHistory',
        'explorer.gitShowCurrentRevision',
        'explorer.gitRollback',
        'explorer.gitPush',
        'explorer.gitPull',
        'explorer.gitFetch',
        'explorer.gitMerge',
        'explorer.gitRebase',
        'explorer.gitBranches',
        'explorer.gitNewBranch',
        'explorer.gitNewTag',
        'explorer.gitResetHead',
        'explorer.gitStash',
        'explorer.gitUnstash',
        'explorer.gitHosting',
        'explorer.gitManageRemotes',
        'explorer.gitClone',
      ]);
      const child = (id: string) => folderGit?.children?.find((c) => c.id === id);
      expect(child('explorer.gitCommit')?.label).toBe('Commit Directory...');
      expect(child('explorer.gitAdd')?.disabled).toBe(false);
      expect(child('explorer.gitBlame')?.disabled).toBe(true);
      expect(child('explorer.gitHistory')?.disabled).toBe(true);

      child('explorer.gitAdd')?.action?.();
      child('explorer.gitCommit')?.action?.();
      child('explorer.gitShowDiff')?.action?.();
      child('explorer.gitRollback')?.action?.();
      expect(emitted.map((ev) => ev.kind)).toEqual([
        'gitAdd',
        'gitCommit',
        'gitShowDiff',
        'gitRollback',
      ]);
      expect(emitted.every((ev) => ev.node === appsRow.node)).toBe(true);

      const cleanGit = gitOf(readmeRow);
      const cleanChild = (id: string) => cleanGit?.children?.find((c) => c.id === id);
      expect(cleanChild('explorer.gitAdd')?.disabled).toBe(true);
      expect(cleanChild('explorer.gitRollback')?.disabled).toBe(true);
      expect(cleanChild('explorer.gitCommit')?.label).toBe('Commit File...');
      expect(cleanChild('explorer.gitBlame')?.disabled).toBe(false);
      emitted.length = 0;
      cleanChild('explorer.gitBlame')?.action?.();
      cleanChild('explorer.gitHistory')?.action?.();
      expect(emitted.map((ev) => ev.kind)).toEqual(['gitBlame', 'gitHistory']);

      // Prompt 032: the revision entries emit their own explorer actions for the row.
      emitted.length = 0;
      cleanChild('explorer.gitCompareWithRevision')?.action?.();
      cleanChild('explorer.gitCompareWithBranch')?.action?.();
      cleanChild('explorer.gitShowCurrentRevision')?.action?.();
      expect(emitted.map((ev) => ev.kind)).toEqual([
        'gitCompareWithRevision',
        'gitCompareWithBranch',
        'gitShowCurrentRevision',
      ]);
      expect(emitted.every((ev) => ev.node === readmeRow.node)).toBe(true);
      // A folder has no single current revision; an untracked folder has no revisions at all.
      expect(child('explorer.gitShowCurrentRevision')?.disabled).toBe(true);
      expect(child('explorer.gitCompareWithRevision')?.disabled).toBe(true);
      expect(child('explorer.gitCompareWithBranch')?.disabled).toBe(false);

      // Without a known repository every repository command is disabled.
      explorer.clearWorkingTree();
      const noRepo = gitOf(readmeRow);
      // `Clone...` and the hosting submenu (hint and Gist) do not need one (Prompt 033).
      expect(noRepo?.children?.filter((c) => !c.disabled).map((c) => c.id)).toEqual([
        'explorer.gitAddToGitignore',
        'explorer.gitHosting',
        'explorer.gitClone',
      ]);
    });
  });
});
