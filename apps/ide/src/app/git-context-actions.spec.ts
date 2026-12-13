import { TestBed } from '@angular/core/testing';
import {
  GIT_BACKEND_API,
  GitBackendApi,
  GitStatusSummary,
  InMemoryGitBackend,
  WorkingTreeFile,
} from '@dev-commander/git-browser/backend';
import {
  ProjectExplorerActionKind,
  ProjectExplorerService,
  ProjectTreeNode,
} from '@dev-commander/ide-workbench';
import { EDITOR_BACKEND_API, InMemoryEditorBackend } from '@dev-commander/super-editor';
import {
  ActionCatalogService,
  KeyboardDispatcherService,
  KeymapProfileId,
  gitMenuShortcuts,
} from '@dev-commander/ui-kit';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { App } from './app';
import { IdeBackendApi } from './core/backend/ide-backend.api';
import type { GitBrowserHandle } from './workbench/workbench.handles';

function statusOf(files: readonly WorkingTreeFile[]): GitStatusSummary {
  return {
    branch: 'main',
    headHash: 'abc1234',
    detached: false,
    ahead: 0,
    behind: 0,
    hasConflicts: false,
    files: [...files],
  };
}

/** Boots the real IDE shell with a controllable Git backend double. */
async function bootIde(initialFiles: readonly WorkingTreeFile[]) {
  const state = {
    files: [...initialFiles] as WorkingTreeFile[],
    /** Working trees of further (attached) project roots, keyed by root path. */
    byRoot: new Map<string, WorkingTreeFile[]>(),
    failWith: null as Error | null,
  };
  const under = (file: string, paths: readonly string[]) =>
    paths.some((p) => p === '.' || file === p || file.startsWith(`${p}/`));
  const git = {
    getStatus: vi.fn(async (repo: string) => {
      if (state.failWith) {
        throw state.failWith;
      }
      return statusOf(state.byRoot.get(repo) ?? state.files);
    }),
    listRemotes: vi.fn(async () => []),
    gutterDiffHunks: vi.fn(async () => []),
    blameFile: vi.fn(async () => []),
    stageFile: vi.fn(async () => undefined),
    stagePaths: vi.fn(async (_repo: string, paths: readonly string[]) => {
      const hits = state.files.filter((f) => f.unstaged && under(f.path, paths));
      state.files = state.files.map((f) =>
        hits.includes(f)
          ? {
              ...f,
              status: f.status === 'untracked' ? 'added' : f.status,
              staged: true,
              unstaged: false,
            }
          : f,
      );
      return hits.length;
    }),
    rollbackPaths: vi.fn(async (_repo: string, paths: readonly string[]) => {
      const reverted = state.files.filter((f) => under(f.path, paths)).map((f) => f.path);
      state.files = state.files.filter((f) => !reverted.includes(f.path));
      return { revertedFiles: reverted, unstagedFiles: [], deletedUntracked: [] };
    }),
    getWorkingTreeFileDiff: vi.fn(async (_repo: string, filePath: string) => ({
      path: filePath,
      leftLabel: 'HEAD',
      rightLabel: 'Local',
      leftContent: 'old\n',
      rightContent: 'new\n',
    })),
  } satisfies Partial<GitBackendApi>;
  TestBed.configureTestingModule({
    imports: [App],
    providers: [
      IdeBackendApi,
      { provide: EDITOR_BACKEND_API, useValue: new InMemoryEditorBackend() },
      { provide: GIT_BACKEND_API, useValue: git },
    ],
  });
  const fixture = TestBed.createComponent(App);
  const app = fixture.componentInstance;
  vi.spyOn(TestBed.inject(IdeBackendApi), 'watchWorkspaceFiles').mockResolvedValue();
  fixture.detectChanges();
  await app.wb.editorRef()?.ready;
  const explorer = TestBed.inject(ProjectExplorerService);
  const root = app.wb.activeProjectRoot();
  const refresh = async () => {
    await app.wb.git.refreshGitStatusesOnly(root);
    fixture.detectChanges();
  };
  await explorer.initialize();
  await refresh();
  const settle = async () => {
    await app.wb.gitActions.idle();
    for (let i = 0; i < 4; i++) {
      await new Promise((resolve) => setTimeout(resolve, 0));
      fixture.detectChanges();
      await fixture.whenStable();
    }
  };
  const node = (relativePath: string): ProjectTreeNode => {
    const found = explorer.visibleRows().find((r) => r.node.relativePath === relativePath);
    if (!found) {
      throw new Error(`explorer node ${relativePath} missing`);
    }
    return found.node;
  };
  const projectId = explorer.openProjects()[0].id;
  const explorerAction = async (kind: ProjectExplorerActionKind, relativePath: string) => {
    app.wb.onExplorerAction({ kind, projectId, node: node(relativePath) });
    await settle();
  };
  const toasts = vi.spyOn(app.wb.toastService, 'show');
  const toastTitles = () => toasts.mock.calls.map((call) => call[0]);
  const handle = {
    setTab: vi.fn(),
    setWorkingPreviewMode: vi.fn().mockResolvedValue(undefined),
    openNewBranchFlow: vi.fn(),
    focusBranchesPane: vi.fn(),
    openCreateTagDialog: vi.fn(),
    openMergeDialog: vi.fn(),
    openResetHeadDialog: vi.fn(),
    filterByFilePath: vi.fn(),
    openFileHistory: vi.fn(),
    openManageRemotesDialog: vi.fn().mockResolvedValue(undefined),
    openCommitForPath: vi.fn(),
    openChangesForPath: vi.fn(),
    reloadStatus: vi.fn().mockResolvedValue(undefined),
  } satisfies GitBrowserHandle;
  return {
    fixture,
    app,
    explorer,
    git,
    state,
    root,
    refresh,
    settle,
    node,
    explorerAction,
    toastTitles,
    handle,
  };
}

const UNTRACKED_IN_APPS: WorkingTreeFile = {
  path: 'apps/ide/src/new-file.ts',
  status: 'untracked',
  staged: false,
  unstaged: true,
};
const MODIFIED_README: WorkingTreeFile = {
  path: 'README.md',
  status: 'modified',
  staged: false,
  unstaged: true,
};

describe('Prompt 031 - IDE Git context actions', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
  });

  it('feeds the working tree into the explorer so folders carry their Git status', async () => {
    const ide = await bootIde([
      { path: 'site/index.html', status: 'untracked', staged: false, unstaged: true },
    ]);
    await ide.refresh();

    const site = ide.explorer.gitContextFor(`${ide.root}/site`);
    expect(site.isGitRepo).toBe(true);
    expect(site.status).toBe('untracked');
    expect(site.hasUntrackedChanges).toBe(true);
    expect(site.affectedPaths).toEqual(['site/index.html']);
    expect(ide.explorer.gitContextFor(ide.root).isRepoRoot).toBe(true);
  });

  it('treats a folder without repository as non-Git and keeps the tree on transient errors', async () => {
    const ide = await bootIde([
      { path: 'site/index.html', status: 'untracked', staged: false, unstaged: true },
    ]);
    await ide.refresh();
    expect(ide.explorer.gitContextFor(`${ide.root}/site`).isGitRepo).toBe(true);

    ide.state.failWith = new Error("fatal: Unable to create '.git/index.lock': File exists.");
    await ide.refresh();
    expect(ide.explorer.gitContextFor(`${ide.root}/site`).status).toBe('untracked');

    ide.state.failWith = new Error(
      'fatal: not a git repository (or any of the parent directories): .git',
    );
    await ide.refresh();
    const after = ide.explorer.gitContextFor(`${ide.root}/site`);
    expect(after.isGitRepo).toBe(false);
    expect(after.status).toBe('clean');
  });
});

describe('Prompt 031 - Git path operations (browser fake backend)', () => {
  const REPO = '/workspace/dev-commander';

  async function untrackedUnder(backend: InMemoryGitBackend, prefix: string): Promise<string[]> {
    const status = await backend.getStatus();
    return status.files
      .filter((f) => f.status === 'untracked' && f.path.startsWith(prefix))
      .map((f) => f.path);
  }

  it('stagePaths stages every changed file below a directory and reports the count', async () => {
    const backend = new InMemoryGitBackend();
    const before = await backend.getStatus();
    const dir = before.files.find((f) => f.unstaged && f.path.includes('/'))?.path.split('/')[0];
    expect(dir).toBeTruthy();
    const expected = before.files.filter((f) => f.unstaged && f.path.startsWith(`${dir}/`));

    const count = await backend.stagePaths(REPO, [`${dir}/`]);

    expect(count).toBe(expected.length);
    const after = await backend.getStatus();
    for (const file of expected) {
      expect(after.files.find((f) => f.path === file.path)?.staged).toBe(true);
    }
    const outside = before.files.filter((f) => !f.path.startsWith(`${dir}/`));
    for (const file of outside) {
      expect(after.files.find((f) => f.path === file.path)?.staged).toBe(file.staged);
    }
  });

  it('rollbackPaths keeps untracked files unless deletion is requested', async () => {
    const backend = new InMemoryGitBackend();
    const before = await backend.getStatus();
    const untracked = await untrackedUnder(backend, '');
    const tracked = before.files.filter((f) => f.status !== 'untracked' && f.status !== 'added');
    expect(untracked.length).toBeGreaterThan(0);
    expect(tracked.length).toBeGreaterThan(0);

    const safe = await backend.rollbackPaths(REPO, ['.'], false);

    expect([...safe.revertedFiles].sort()).toEqual(tracked.map((f) => f.path).sort());
    expect(safe.deletedUntracked).toEqual([]);
    expect(await untrackedUnder(backend, '')).toEqual(expect.arrayContaining(untracked));

    const deleting = await backend.rollbackPaths(REPO, ['.'], true);
    expect(deleting.deletedUntracked).toEqual(expect.arrayContaining(untracked));
    expect((await backend.getStatus()).files).toEqual([]);
  });
});

describe('Prompt 031 - IDE Git context actions: menu commands and keymap', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
  });

  it('Git > Add on an untracked folder stages it, refreshes the status and reports it', async () => {
    const ide = await bootIde([UNTRACKED_IN_APPS, MODIFIED_README]);
    expect(ide.explorer.gitContextFor(`${ide.root}/apps`).status).toBe('untracked');
    const statusCalls = ide.git.getStatus.mock.calls.length;

    await ide.explorerAction('gitAdd', 'apps');

    expect(ide.git.stagePaths).toHaveBeenCalledTimes(1);
    expect(ide.git.stagePaths).toHaveBeenCalledWith(ide.root, ['apps']);
    expect(ide.git.getStatus.mock.calls.length).toBeGreaterThan(statusCalls);
    const apps = ide.explorer.gitContextFor(`${ide.root}/apps`);
    expect(apps.status).toBe('added');
    expect(apps.hasStagedChanges).toBe(true);
    expect(apps.hasUntrackedChanges).toBe(false);
    expect(ide.explorer.visibleRows().find((r) => r.node.relativePath === 'apps')?.gitStatus).toBe(
      'added',
    );
    expect(ide.toastTitles()).toContain('Added apps/ to Git staging');
    // The modified file outside the folder stays unstaged.
    expect(ide.explorer.gitContextFor(`${ide.root}/README.md`).hasUnstagedChanges).toBe(true);
  });

  it('runs git.add from the keymap on the selected explorer row and on the repository root', async () => {
    const ide = await bootIde([UNTRACKED_IN_APPS, MODIFIED_README]);
    const catalog = TestBed.inject(ActionCatalogService);
    const dispatcher = TestBed.inject(KeyboardDispatcherService);

    ide.explorer.selectPath(`${ide.root}/README.md`);
    dispatcher.activeContext.set('projectTree');
    catalog.execute('git.add');
    await ide.settle();
    expect(ide.git.stagePaths).toHaveBeenLastCalledWith(ide.root, ['README.md']);
    expect(ide.toastTitles()).toContain('Added README.md to Git staging');

    ide.explorer.selectPath(ide.root);
    catalog.execute('git.add');
    await ide.settle();
    expect(ide.git.stagePaths).toHaveBeenLastCalledWith(ide.root, ['.']);

    // Nothing left to add: an honest note instead of a success message.
    ide.explorer.selectPath(`${ide.root}/README.md`);
    catalog.execute('git.add');
    await ide.settle();
    expect(ide.toastTitles()).toContain('Nothing to add in README.md');
  });

  it('does nothing but explain itself when the project is not a Git repository', async () => {
    const ide = await bootIde([MODIFIED_README]);
    ide.explorer.clearWorkingTree();

    await ide.explorerAction('gitAdd', 'README.md');
    await ide.explorerAction('gitRollback', 'README.md');
    await ide.explorerAction('gitCommit', 'README.md');

    expect(ide.git.stagePaths).not.toHaveBeenCalled();
    expect(ide.app.wb.gitActions.rollbackRequest()).toBeNull();
    expect(
      ide.toastTitles().filter((t) => t === 'This folder is not a Git repository').length,
    ).toBe(3);
  });

  it('Annotate with Git Blame switches inline blame in the editor instead of opening the Git tool', async () => {
    const ide = await bootIde([MODIFIED_README]);
    const catalog = TestBed.inject(ActionCatalogService);
    const ensureBottomTool = vi.spyOn(ide.app.wb.nav, 'ensureBottomTool');
    const readme = `${ide.root}/README.md`;
    await ide.app.wb.editorRef()?.openFileAt(readme, 1, 1, '# Dev Commander\n');
    await ide.settle();
    ide.app.wb.git.onShowInlineBlameChange(false);
    await ide.settle();
    ide.git.blameFile.mockClear();
    const inlineBlame = () => ide.app.wb.settingsStore.committed().versionControl.showInlineBlame;

    catalog.execute('git.blame');
    await ide.settle();
    expect(inlineBlame()).toBe(true);
    expect(ide.git.blameFile).toHaveBeenCalledWith(ide.root, 'README.md');

    catalog.execute('git.blame');
    await ide.settle();
    expect(inlineBlame()).toBe(false);

    // Explorer entry: opens the file (if needed) and enables inline blame.
    ide.git.blameFile.mockClear();
    await ide.explorerAction('gitBlame', 'README.md');
    expect(inlineBlame()).toBe(true);
    expect(ide.git.blameFile).toHaveBeenCalledWith(ide.root, 'README.md');

    // Tab / editor entry: the editor already toggled its own state, the IDE must not open panels.
    ide.app.wb.onEditorTabAction({
      action: 'gitAnnotateBlame',
      bufferId: 'b1',
      title: 'README.md',
      path: readme,
    });
    await ide.settle();
    expect(ensureBottomTool).not.toHaveBeenCalled();
    expect(ide.app.wb.runtime.pendingGitBrowserAction()).toBeNull();
  });

  it('Rollback... asks first, rolls back the confirmed files and reloads open editors from disk', async () => {
    const ide = await bootIde([UNTRACKED_IN_APPS, MODIFIED_README]);
    const sync = vi.spyOn(ide.app.wb.projFiles, 'syncOpenFilesWithDisk').mockResolvedValue();

    await ide.explorerAction('gitRollback', 'README.md');

    const request = ide.app.wb.gitActions.rollbackRequest();
    expect(request?.scopeKind).toBe('file');
    expect(request?.scopeLabel).toBe('README.md');
    expect(request?.repoPath).toBe(ide.root);
    expect(request?.files.map((f) => f.path)).toEqual(['README.md']);
    expect(ide.git.rollbackPaths).not.toHaveBeenCalled();

    const dialog = (ide.fixture.nativeElement as HTMLElement).querySelector(
      'dc-git-rollback-dialog',
    );
    expect(dialog).not.toBeNull();
    dialog?.querySelector<HTMLButtonElement>('[data-testid="git-rollback-confirm"]')?.click();
    await ide.settle();

    expect(ide.git.rollbackPaths).toHaveBeenCalledWith(ide.root, ['README.md'], false);
    expect(sync).toHaveBeenCalledWith([`${ide.root}/README.md`]);
    expect(ide.app.wb.gitActions.rollbackRequest()).toBeNull();
    expect(ide.explorer.gitContextFor(`${ide.root}/README.md`).status).toBe('clean');
    expect(ide.toastTitles()).toContain('Rolled back 1 file');

    // A folder scope lists every affected file below it; the root scope is the repository.
    await ide.explorerAction('gitRollback', 'apps');
    expect(ide.app.wb.gitActions.rollbackRequest()?.scopeKind).toBe('directory');
    expect(ide.app.wb.gitActions.rollbackRequest()?.files.map((f) => f.path)).toEqual([
      'apps/ide/src/new-file.ts',
    ]);
    ide.app.wb.gitActions.rollbackRequest.set(null);

    // Nothing to roll back: no dialog.
    await ide.explorerAction('gitRollback', 'README.md');
    expect(ide.app.wb.gitActions.rollbackRequest()).toBeNull();
    expect(ide.toastTitles()).toContain('No local changes in README.md');
  });

  it('opens path scoped Commit, Show Diff and Show History', async () => {
    const ide = await bootIde([UNTRACKED_IN_APPS, MODIFIED_README]);
    // Route the Git tool window requests to a recording handle (the real tool window mounts
    // lazily and would replace a handle that is only set on the controller).
    vi.spyOn(ide.app.wb.git, 'openGitSection').mockImplementation((tab, _blame, afterReady) => {
      ide.handle.setTab(tab);
      afterReady?.(ide.handle);
    });

    await ide.explorerAction('gitCommit', 'apps');
    expect(ide.handle.setTab).toHaveBeenLastCalledWith('commit');
    expect(ide.handle.openCommitForPath).toHaveBeenLastCalledWith('apps', true);

    await ide.explorerAction('gitCommit', 'README.md');
    expect(ide.handle.openCommitForPath).toHaveBeenLastCalledWith('README.md', false);

    await ide.explorerAction('gitShowDiff', 'README.md');
    expect(ide.git.getWorkingTreeFileDiff).toHaveBeenCalledWith(ide.root, 'README.md');
    expect(ide.app.wb.compareRightContent()).toBe('new\n');
    expect(ide.handle.openChangesForPath).not.toHaveBeenCalled();

    await ide.explorerAction('gitShowDiff', 'apps');
    expect(ide.handle.openChangesForPath).toHaveBeenLastCalledWith('apps', true);

    await ide.explorerAction('gitHistory', 'apps');
    expect(ide.handle.openFileHistory).toHaveBeenLastCalledWith('apps', undefined);

    // Tab actions take the same routes.
    const readme = `${ide.root}/README.md`;
    const tab = { bufferId: 'b1', title: 'README.md', path: readme };
    ide.app.wb.onEditorTabAction({ action: 'gitCommitFile', ...tab });
    ide.app.wb.onEditorTabAction({ action: 'gitAdd', ...tab });
    ide.app.wb.onEditorTabAction({ action: 'gitRollback', ...tab });
    ide.app.wb.onEditorTabAction({
      action: 'gitShowHistorySelection',
      ...tab,
      selectionStartLine: 2,
      selectionEndLine: 4,
    });
    await ide.settle();
    expect(ide.handle.openCommitForPath).toHaveBeenLastCalledWith('README.md', false);
    expect(ide.git.stagePaths).toHaveBeenLastCalledWith(ide.root, ['README.md']);
    expect(ide.app.wb.gitActions.rollbackRequest()?.scopeLabel).toBe('README.md');
    expect(ide.handle.openFileHistory).toHaveBeenLastCalledWith('README.md', {
      startLine: 2,
      endLine: 4,
    });
  });

  it('feeds the editor Git menus with the status of the file', async () => {
    const ide = await bootIde([MODIFIED_README]);
    const resolve = ide.app.wb.gitActions.editorGitContext;

    expect(resolve(`${ide.root}/README.md`)).toEqual({
      isGitRepo: true,
      isRepoRoot: false,
      relativePath: 'README.md',
      gitStatus: 'modified',
      hasStagedChanges: false,
      hasUnstagedChanges: true,
      hasUntrackedChanges: false,
      // Prompt 033: repository facts (this backend reports no context summary) and the
      // local changes from the working tree.
      stashCount: 0,
      remoteCount: 0,
      repoHasLocalChanges: true,
      repoHasCommits: true,
      hostingProvider: null,
    });
    expect(resolve(`${ide.root}/Cargo.toml`)?.gitStatus).toBe('clean');
    expect(resolve(null)).toBeNull();
    const editor = ide.app.wb.editorRef();
    expect(editor?.gitContextResolver()).toBe(resolve);
  });

  it('registers git.add, git.showDiff and the rollback shortcut without keymap conflicts', () => {
    const catalog = TestBed.inject(ActionCatalogService);
    const dispatcher = TestBed.inject(KeyboardDispatcherService);
    const find = (id: string) => catalog.actions().find((action) => action.id === id);

    expect(find('git.add')?.when).toBe('global');
    expect(find('git.showDiff')?.when).toBe('projectTree');
    expect(find('git.add')?.category).toBe('Git');

    const expected: Record<KeymapProfileId, Record<string, string | undefined>> = {
      'webstorm-macos': {
        'git.add': 'Alt+Cmd+A',
        'git.showDiff': 'Cmd+D',
        'git.rollback': 'Alt+Cmd+Z',
      },
      'webstorm-win-linux': {
        'git.add': 'Ctrl+Alt+A',
        'git.showDiff': 'Ctrl+D',
        'git.rollback': 'Ctrl+Alt+Z',
      },
      vscode: { 'git.add': undefined, 'git.showDiff': undefined, 'git.rollback': undefined },
    };
    for (const profile of Object.keys(expected) as KeymapProfileId[]) {
      dispatcher.setProfile(profile);
      expect(dispatcher.conflicts(), `conflicts in ${profile}`).toEqual([]);
      const resolved = dispatcher.resolvedShortcuts();
      for (const [actionId, chord] of Object.entries(expected[profile])) {
        expect(resolved.get(actionId), `${profile} ${actionId}`).toBe(chord);
      }
      expect(gitMenuShortcuts(resolved)).toEqual({
        add: expected[profile]['git.add'],
        showDiff: expected[profile]['git.showDiff'],
        rollback: expected[profile]['git.rollback'],
        // Prompt 033: Push... and New Branch... show their keymap shortcuts as well.
        push: resolved.get('git.push'),
        newBranch: resolved.get('git.newBranch'),
      });
      expect(resolved.get('git.push')).toBe(
        profile === 'vscode'
          ? undefined
          : profile === 'webstorm-macos'
            ? 'Shift+Cmd+K'
            : 'Ctrl+Shift+K',
      );
    }
    // Cmd+D keeps duplicating lines inside the editor.
    dispatcher.setProfile('webstorm-macos');
    expect(dispatcher.resolvedShortcuts().get('edit.duplicateLine')).toBe('Cmd+D');
    expect(find('edit.duplicateLine')?.when).toBe('editor');
  });

  it('keeps an attached second project apart: own status, own repository, no mixed Git views', async () => {
    const ide = await bootIde([MODIFIED_README]);
    const SECOND = '/workspace/second-project';
    ide.state.byRoot.set(SECOND, [
      { path: 'src/b.ts', status: 'untracked', staged: false, unstaged: true },
    ]);
    const second = await ide.explorer.attachProject(SECOND);
    if (!second) {
      throw new Error('second project could not be attached');
    }
    if (ide.app.wb.activeProjectRoot() !== ide.root) {
      await ide.explorer.setActiveProject(ide.explorer.openProjects()[0].id);
    }
    expect(ide.app.wb.activeProjectRoot()).toBe(ide.root);
    await ide.refresh();
    await ide.settle();

    // The attached root has its own status, the active root keeps its own.
    expect(ide.explorer.gitContextFor(`${SECOND}/src`).status).toBe('untracked');
    expect(ide.explorer.gitContextFor(`${SECOND}/src`).isGitRepo).toBe(true);
    expect(ide.explorer.gitContextFor(`${ide.root}/README.md`).status).toBe('modified');
    expect(ide.explorer.gitContextFor(`${ide.root}/src`).status).toBe('clean');

    const branchBefore = ide.app.wb.gitBranchLabel();
    const node: ProjectTreeNode = {
      path: `${SECOND}/src`,
      name: 'src',
      relativePath: 'src',
      isDir: true,
      isSymlink: false,
      size: 0,
      fileKind: 'directory',
      extension: '',
      isHidden: false,
      isIgnored: false,
      isExcluded: false,
      directoryMark: null,
      hasChildren: true,
    };
    const act = async (kind: ProjectExplorerActionKind) => {
      ide.app.wb.onExplorerAction({ kind, projectId: second.id, node });
      await ide.settle();
    };
    vi.spyOn(ide.app.wb.git, 'openGitSection').mockImplementation((tab, _blame, afterReady) => {
      ide.handle.setTab(tab);
      afterReady?.(ide.handle);
    });

    // Add runs in the second repository and does not replace the active project's Git state.
    await act('gitAdd');
    expect(ide.git.stagePaths).toHaveBeenLastCalledWith(SECOND, ['src']);
    expect(ide.app.wb.gitBranchLabel()).toBe(branchBefore);
    expect(ide.explorer.gitStatuses().get('README.md')).toBe('modified');
    expect(ide.explorer.gitStatuses().has('src/b.ts')).toBe(false);

    // The Git tool window shows the active project only: no scope of the other repository.
    await act('gitCommit');
    await act('gitShowDiff');
    await act('gitHistory');
    expect(ide.handle.openCommitForPath).not.toHaveBeenCalled();
    expect(ide.handle.openChangesForPath).not.toHaveBeenCalled();
    expect(ide.handle.openFileHistory).not.toHaveBeenCalled();
    expect(
      ide.toastTitles().filter((t) => t === 'Switch to project second-project to use this Git view')
        .length,
    ).toBe(3);

    // Rollback is prepared with the second repository as its root.
    await act('gitRollback');
    expect(ide.app.wb.gitActions.rollbackRequest()?.repoPath).toBe(SECOND);
    expect(ide.app.wb.gitActions.rollbackRequest()?.files.map((f) => f.path)).toEqual(['src/b.ts']);
    expect(ide.app.wb.gitBranchLabel()).toBe(branchBefore);
  });

  it('does not let a hanging Git action block later ones and closes the rollback dialog at once', async () => {
    const ide = await bootIde([UNTRACKED_IN_APPS, MODIFIED_README]);
    vi.spyOn(ide.app.wb.projFiles, 'syncOpenFilesWithDisk').mockResolvedValue();
    // An Add that never comes back (e.g. a stuck git process).
    ide.git.stagePaths.mockImplementationOnce(() => new Promise<number>(() => undefined));
    ide.app.wb.onExplorerAction({
      kind: 'gitAdd',
      projectId: ide.explorer.openProjects()[0].id,
      node: ide.node('apps'),
    });

    ide.app.wb.onExplorerAction({
      kind: 'gitRollback',
      projectId: ide.explorer.openProjects()[0].id,
      node: ide.node('README.md'),
    });
    for (let i = 0; i < 50 && ide.app.wb.gitActions.rollbackRequest() === null; i++) {
      await new Promise((resolve) => setTimeout(resolve, 5));
    }
    expect(ide.app.wb.gitActions.rollbackRequest()?.scopeLabel).toBe('README.md');

    // The dialog reports completion: it must disappear right away, not after queued work.
    ide.app.wb.gitActions.onRollbackCompleted({
      result: { revertedFiles: ['README.md'], unstagedFiles: [], deletedUntracked: [] },
      paths: ['README.md'],
      deleteUntracked: false,
    });
    expect(ide.app.wb.gitActions.rollbackRequest()).toBeNull();
  });
});
