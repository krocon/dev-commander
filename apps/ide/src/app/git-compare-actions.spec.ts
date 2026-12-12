import { Provider } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { By } from '@angular/platform-browser';
import { GitDirectoryDiffDialogComponent } from '@dev-commander/git-browser';
import {
  BranchRef,
  ChangedFileEntry,
  CommitGraphRow,
  GIT_BACKEND_API,
  GitBackendApi,
  GitFileAtRevision,
  GitFileDiffPair,
  GitStatusSummary,
  WorkingTreeFile,
} from '@dev-commander/git-browser/backend';
import {
  ProjectExplorerActionKind,
  ProjectExplorerService,
  ProjectTreeNode,
} from '@dev-commander/ide-workbench';
import { EDITOR_BACKEND_API, InMemoryEditorBackend } from '@dev-commander/super-editor';
import { ActionCatalogService, KeyboardDispatcherService } from '@dev-commander/ui-kit';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { App } from './app';
import { IdeBackendApi } from './core/backend/ide-backend.api';
import {
  EXTERNAL_FILE_CHANGE_SOURCE,
  ExternalFileChangeSource,
} from './workbench/ide-workbench.controller';

const HEAD_SHORT = 'c3c3c3c';
const HEAD_README = '# Dev Commander\n\nCommitted text.\n';
const LOCAL_README = '# Dev Commander\n\nUnsaved local edit.\n';

function commitRow(hash: string, subject: string): CommitGraphRow {
  return {
    commit: {
      hash,
      shortHash: hash.slice(0, 7),
      author: 'Ada',
      timestamp: '2026-12-10T09:30:00+01:00',
      subject,
      parents: [],
      refs: [],
      lane: 0,
    },
    lane: 0,
    colorIndex: 0,
    edges: [],
    activeLanes: [],
  };
}

const HISTORY: readonly CommitGraphRow[] = [
  commitRow('c3c3c3c3aaaa1111', 'feat: second commit'),
  commitRow('a1a1a1a1cccc3333', 'chore: first commit'),
];

/** Refs as the desktop backend reports them when a branch and a tag are both named `feature`. */
const REFS: readonly BranchRef[] = [
  {
    name: 'main',
    fullRef: 'refs/heads/main',
    kind: 'local',
    isHead: true,
    targetHash: 'c3c3c3c3aaaa1111',
  },
  {
    name: 'heads/feature',
    fullRef: 'refs/heads/feature',
    kind: 'local',
    isHead: false,
    targetHash: 'f0f0f0f0dddd4444',
  },
  {
    name: 'tags/feature',
    fullRef: 'refs/tags/feature',
    kind: 'tag',
    isHead: false,
    targetHash: 'a1a1a1a1cccc3333',
  },
];

const MODIFIED_README: WorkingTreeFile = {
  path: 'README.md',
  status: 'modified',
  staged: false,
  unstaged: true,
};

function statusOf(files: readonly WorkingTreeFile[]): GitStatusSummary {
  return {
    branch: 'main',
    headHash: 'c3c3c3c3aaaa1111',
    detached: false,
    ahead: 0,
    behind: 0,
    hasConflicts: false,
    files: [...files],
  };
}

/** Boots the real IDE shell with a controllable Git backend double. */
async function bootIde(
  files: readonly WorkingTreeFile[] = [MODIFIED_README],
  extraProviders: readonly Provider[] = [],
) {
  const state = {
    /** Result of `diffPathAgainstRev`. */
    changes: [] as ChangedFileEntry[],
    /** Result or failure of `readFileAtRevision`. */
    revision: {
      path: 'README.md',
      revision: 'HEAD',
      resolvedShortHash: HEAD_SHORT,
      content: HEAD_README,
      isBinary: false,
      byteLen: HEAD_README.length,
    } as GitFileAtRevision | Error,
  };
  const git = {
    getStatus: vi.fn(async () => statusOf(files)),
    listRemotes: vi.fn(async () => []),
    gutterDiffHunks: vi.fn(async () => []),
    blameFile: vi.fn(async () => []),
    getWorkingTreeFileDiff: vi.fn(
      async (_repo: string, filePath: string): Promise<GitFileDiffPair> => ({
        path: filePath,
        leftLabel: 'HEAD',
        rightLabel: 'Local',
        leftContent: 'head\n',
        rightContent: 'local\n',
      }),
    ),
    fileHistory: vi.fn(async () => HISTORY),
    listBranchesAndTags: vi.fn(async () => REFS),
    getFileRevisionsDiff: vi.fn(
      async (
        _repo: string,
        filePath: string,
        options: { commitHash: string },
      ): Promise<GitFileDiffPair> => ({
        path: filePath,
        leftLabel: 'backend left',
        rightLabel: 'backend right',
        leftContent: `${filePath} at ${options.commitHash}\n`,
        rightContent: `${filePath} in the working tree\n`,
      }),
    ),
    diffPathAgainstRev: vi.fn(async () => state.changes),
    readFileAtRevision: vi.fn(async () => {
      if (state.revision instanceof Error) {
        throw state.revision;
      }
      return state.revision;
    }),
  } satisfies Partial<GitBackendApi>;

  const editorBackend = new InMemoryEditorBackend();
  TestBed.configureTestingModule({
    imports: [App],
    providers: [
      IdeBackendApi,
      { provide: EDITOR_BACKEND_API, useValue: editorBackend },
      { provide: GIT_BACKEND_API, useValue: git },
      ...extraProviders,
    ],
  });
  const fixture = TestBed.createComponent(App);
  const app = fixture.componentInstance;
  const ideBackend = TestBed.inject(IdeBackendApi);
  vi.spyOn(ideBackend, 'watchWorkspaceFiles').mockResolvedValue();
  fixture.detectChanges();
  await app.wb.editorRef()?.ready;
  const editor = app.wb.editorRef();
  if (!editor) {
    throw new Error('editor not mounted');
  }
  const explorer = TestBed.inject(ProjectExplorerService);
  const root = app.wb.activeProjectRoot();
  await explorer.initialize();
  await app.wb.git.refreshGitStatusesOnly(root);
  fixture.detectChanges();
  const settle = async () => {
    await app.wb.gitActions.idle();
    for (let i = 0; i < 5; i++) {
      await new Promise((resolve) => setTimeout(resolve, 0));
      fixture.detectChanges();
      await fixture.whenStable();
    }
    await app.wb.gitActions.idle();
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
  const host = fixture.nativeElement as HTMLElement;
  return {
    fixture,
    app,
    editor,
    editorBackend,
    ideBackend,
    explorer,
    git,
    state,
    root,
    settle,
    explorerAction,
    toastTitles,
    toasts,
    host,
  };
}

type Ide = Awaited<ReturnType<typeof bootIde>>;

/** Opens README.md in the editor and leaves it with an unsaved local edit. */
async function openDirtyReadme(ide: Ide): Promise<string> {
  const readme = `${ide.root}/README.md`;
  await ide.editor.openFileAt(readme, 1, 1, HEAD_README);
  await ide.editor.replaceActiveBufferContent(LOCAL_README);
  await ide.settle();
  return readme;
}

describe('Prompt 032 - Compare with Revision...', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
  });

  it('git.compareWithRevision opens the real revision picker instead of a HEAD diff', async () => {
    const ide = await bootIde();
    await openDirtyReadme(ide);
    const catalog = TestBed.inject(ActionCatalogService);
    TestBed.inject(KeyboardDispatcherService).activeContext.set('editor');

    catalog.execute('git.compareWithRevision');
    await ide.settle();

    // No direct HEAD comparison any more: the picker asks for the real history first.
    expect(ide.git.getWorkingTreeFileDiff).not.toHaveBeenCalled();
    expect(ide.git.getFileRevisionsDiff).not.toHaveBeenCalled();
    expect(ide.app.wb.gitActions.compareRequest()).toEqual({
      kind: 'revision',
      repoPath: ide.root,
      relPath: 'README.md',
      isDir: false,
      label: 'README.md',
    });
    const dialog = ide.host.querySelector('dc-git-revision-picker-dialog dialog');
    expect(dialog?.hasAttribute('open')).toBe(true);
    expect(ide.git.fileHistory).toHaveBeenCalledWith(ide.root, 'README.md', 200, {
      branch: 'HEAD',
    });
    expect(ide.host.querySelector('dc-git-revision-picker-dialog dc-data-grid')).not.toBeNull();
  });

  it('opens the side-by-side diff of the picked revision with an editable local side', async () => {
    const ide = await bootIde();
    const ensureBottomTool = vi.spyOn(ide.app.wb.nav, 'ensureBottomTool');
    ide.state.changes = [{ path: 'README.md', status: 'modified', additions: 1, deletions: 1 }];
    await ide.explorerAction('gitCompareWithRevision', 'README.md');

    // Choose the first commit of the file (second row) with the keyboard, like a user.
    const search = ide.host.querySelector<HTMLInputElement>(
      '[data-testid="git-revision-picker-search"]',
    );
    search?.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true, cancelable: true }),
    );
    search?.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }),
    );
    await ide.settle();

    expect(ide.git.getFileRevisionsDiff).toHaveBeenCalledWith(ide.root, 'README.md', {
      commitHash: 'a1a1a1a1cccc3333',
      compareWithLocal: true,
    });
    expect(ide.app.wb.gitActions.compareRequest()).toBeNull();
    expect(ide.host.querySelector('dc-git-revision-picker-dialog')).toBeNull();
    const wb = ide.app.wb;
    expect(wb.compareLeftLabel()).toBe('a1a1a1a: README.md');
    expect(wb.compareRightLabel()).toBe('Local: README.md');
    expect(wb.compareLeftContent()).toBe('README.md at a1a1a1a1cccc3333\n');
    expect(wb.compareRightContent()).toBe('README.md in the working tree\n');
    // The right side is bound to the real file, so it can be edited and saved.
    expect(wb.compareRightPath()).toBe(`${ide.root}/README.md`);
    expect(wb.compareLeftPath()).toBe('');
    expect(wb.hasCustomCompare()).toBe(true);
    expect(ensureBottomTool).toHaveBeenCalledWith('compare');
    expect(ide.toastTitles()).toEqual([]);
  });

  it('opens the directory diff for a folder and hands a chosen file to the compare panel', async () => {
    const ide = await bootIde([
      { path: 'apps/ide/src/main.ts', status: 'modified', staged: false, unstaged: true },
    ]);
    ide.state.changes = [
      { path: 'apps/ide/src/main.ts', status: 'modified', additions: 2, deletions: 1 },
    ];
    await ide.explorerAction('gitCompareWithRevision', 'apps');
    expect(ide.git.fileHistory).toHaveBeenCalledWith(ide.root, 'apps', 200, { branch: 'HEAD' });

    ide.app.wb.gitActions.onCompareResult({
      kind: 'ref',
      refName: 'a1a1a1a1cccc3333',
      refLabel: 'a1a1a1a',
    });
    await ide.settle();

    // A folder never opens a single-file diff: the directory diff dialog takes over.
    expect(ide.git.getFileRevisionsDiff).not.toHaveBeenCalled();
    expect(ide.app.wb.gitActions.compareRequest()).toEqual({
      kind: 'directoryDiff',
      repoPath: ide.root,
      relPath: 'apps',
      label: 'apps/',
      refName: 'a1a1a1a1cccc3333',
      refLabel: 'a1a1a1a',
    });
    expect(
      ide.host.querySelector('dc-git-directory-diff-dialog dialog')?.hasAttribute('open'),
    ).toBe(true);
    expect(ide.git.diffPathAgainstRev).toHaveBeenCalledWith(
      ide.root,
      'a1a1a1a1cccc3333',
      'apps',
      true,
    );

    ide.app.wb.gitActions.onCompareResult({
      kind: 'file',
      pair: {
        path: 'apps/ide/src/main.ts',
        leftLabel: 'a1a1a1a: main.ts',
        rightLabel: 'Local: main.ts',
        leftContent: 'old\n',
        rightContent: 'new\n',
      },
    });
    await ide.settle();

    expect(ide.app.wb.gitActions.compareRequest()).toBeNull();
    expect(ide.app.wb.compareLeftLabel()).toBe('a1a1a1a: main.ts');
    expect(ide.app.wb.compareRightLabel()).toBe('Local: main.ts');
    expect(ide.app.wb.compareLeftContent()).toBe('old\n');
    expect(ide.app.wb.compareRightPath()).toBe(`${ide.root}/apps/ide/src/main.ts`);
  });

  it('uses the repository root when no file or row is the target', async () => {
    const ide = await bootIde();
    const catalog = TestBed.inject(ActionCatalogService);
    ide.explorer.selectPath(ide.root);
    TestBed.inject(KeyboardDispatcherService).activeContext.set('projectTree');

    catalog.execute('git.compareWithRevision');
    await ide.settle();

    const request = ide.app.wb.gitActions.compareRequest();
    expect(request?.kind).toBe('revision');
    expect(request?.relPath).toBe('');
    expect(request && 'isDir' in request && request.isDir).toBe(true);
    expect(ide.git.fileHistory).toHaveBeenCalledWith(ide.root, '.', 200, { branch: 'HEAD' });
  });

  it('explains itself outside a Git repository and opens no dialog', async () => {
    const ide = await bootIde();
    ide.explorer.clearWorkingTree();
    // The toolbar's branch widget may already have asked for the branch list.
    ide.git.listBranchesAndTags.mockClear();

    await ide.explorerAction('gitCompareWithRevision', 'README.md');
    await ide.explorerAction('gitCompareWithBranch', 'README.md');
    await ide.explorerAction('gitShowCurrentRevision', 'README.md');

    expect(ide.app.wb.gitActions.compareRequest()).toBeNull();
    expect(ide.git.fileHistory).not.toHaveBeenCalled();
    expect(ide.git.listBranchesAndTags).not.toHaveBeenCalled();
    expect(ide.git.readFileAtRevision).not.toHaveBeenCalled();
    expect(
      ide.toastTitles().filter((t) => t === 'This folder is not a Git repository').length,
    ).toBe(3);
  });
});

describe('Prompt 032 - Compare with Branch or Tag...', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
  });

  async function pickRef(ide: Ide, refName: string, refLabel: string): Promise<void> {
    ide.app.wb.gitActions.onCompareResult({ kind: 'ref', refName, refLabel });
    await ide.settle();
  }

  it('opens the real branch and tag picker from the menu entry and from the action', async () => {
    const ide = await bootIde();
    await ide.explorerAction('gitCompareWithBranch', 'README.md');

    expect(ide.app.wb.gitActions.compareRequest()).toEqual({
      kind: 'branchTag',
      repoPath: ide.root,
      relPath: 'README.md',
      isDir: false,
      label: 'README.md',
    });
    expect(
      ide.host.querySelector('dc-git-branch-tag-picker-dialog dialog')?.hasAttribute('open'),
    ).toBe(true);
    expect(ide.git.listBranchesAndTags).toHaveBeenCalledWith(ide.root);
    expect(ide.host.querySelector('dc-git-branch-tag-picker-dialog dc-data-grid')).not.toBeNull();

    ide.app.wb.gitActions.compareRequest.set(null);
    await ide.settle();
    ide.explorer.selectPath(`${ide.root}/apps`);
    TestBed.inject(KeyboardDispatcherService).activeContext.set('projectTree');
    TestBed.inject(ActionCatalogService).execute('git.compareWithBranchOrTag');
    await ide.settle();
    expect(ide.app.wb.gitActions.compareRequest()).toMatchObject({
      kind: 'branchTag',
      relPath: 'apps',
      isDir: true,
      label: 'apps/',
    });
  });

  it('compares a file with the picked branch through its full ref name', async () => {
    const ide = await bootIde();
    ide.state.changes = [{ path: 'README.md', status: 'modified', additions: 3, deletions: 1 }];
    await ide.explorerAction('gitCompareWithBranch', 'README.md');

    // Pick `feature` in the dialog: second local branch, confirmed with Enter.
    const search = ide.host.querySelector<HTMLInputElement>(
      '[data-testid="git-ref-picker-search"]',
    );
    search?.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }),
    );
    await ide.settle();

    expect(ide.git.getFileRevisionsDiff).toHaveBeenCalledWith(ide.root, 'README.md', {
      commitHash: 'refs/heads/feature',
      compareWithLocal: true,
    });
    expect(ide.git.diffPathAgainstRev).toHaveBeenCalledWith(
      ide.root,
      'refs/heads/feature',
      'README.md',
      true,
    );
    expect(ide.app.wb.compareLeftLabel()).toBe('feature: README.md');
    expect(ide.app.wb.compareRightLabel()).toBe('Local: README.md');
    expect(ide.app.wb.compareLeftContent()).toBe('README.md at refs/heads/feature\n');
    expect(ide.app.wb.compareRightPath()).toBe(`${ide.root}/README.md`);
    // The file differs: no hint.
    expect(ide.toastTitles()).toEqual([]);
  });

  it('compares with the tag when a tag and a branch share their name', async () => {
    const ide = await bootIde();
    ide.state.changes = [{ path: 'README.md', status: 'modified', additions: 1, deletions: 1 }];
    await ide.explorerAction('gitCompareWithBranch', 'README.md');

    // Tags tab, then Enter on the only row: the tag `feature`.
    ide.host.querySelector<HTMLButtonElement>('[role="tab"][data-filter="tag"]')?.click();
    await ide.settle();
    ide.host
      .querySelector<HTMLInputElement>('[data-testid="git-ref-picker-search"]')
      ?.dispatchEvent(
        new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }),
      );
    await ide.settle();

    // Git gets the full ref the backend reported, never a name rebuilt from the short name.
    expect(ide.git.getFileRevisionsDiff).toHaveBeenCalledTimes(1);
    expect(ide.git.getFileRevisionsDiff).toHaveBeenCalledWith(ide.root, 'README.md', {
      commitHash: 'refs/tags/feature',
      compareWithLocal: true,
    });
    expect(ide.git.diffPathAgainstRev).toHaveBeenCalledWith(
      ide.root,
      'refs/tags/feature',
      'README.md',
      true,
    );
    expect(ide.app.wb.compareLeftLabel()).toBe('feature: README.md');
    expect(ide.app.wb.compareLeftContent()).toBe('README.md at refs/tags/feature\n');
  });

  it('tells the user when the file is identical in the branch', async () => {
    const ide = await bootIde();
    ide.state.changes = [];
    await ide.explorerAction('gitCompareWithBranch', 'README.md');
    await pickRef(ide, 'refs/tags/v1.0', 'v1.0');

    expect(ide.app.wb.compareLeftLabel()).toBe('v1.0: README.md');
    expect(ide.toastTitles()).toEqual(['README.md is identical in v1.0']);
    expect(ide.toasts.mock.calls[0][1]?.severity).toBe('info');
  });

  it('shows an empty left side and a hint when the file does not exist in the branch', async () => {
    const ide = await bootIde();
    ide.git.getFileRevisionsDiff.mockImplementationOnce(async (_repo, filePath) => ({
      path: filePath,
      leftLabel: '',
      rightLabel: '',
      leftContent: '',
      rightContent: 'only local\n',
    }));
    ide.state.changes = [{ path: 'README.md', status: 'added', additions: 1, deletions: 0 }];
    await ide.explorerAction('gitCompareWithBranch', 'README.md');
    await pickRef(ide, 'refs/heads/feature', 'feature');

    // The diff still opens, so the new file is visible as a whole.
    expect(ide.app.wb.hasCustomCompare()).toBe(true);
    expect(ide.app.wb.compareLeftContent()).toBe('');
    expect(ide.app.wb.compareRightContent()).toBe('only local\n');
    expect(ide.toastTitles()).toEqual(['README.md does not exist in feature']);

    // The same holds for an untracked local file.
    ide.toasts.mockClear();
    ide.state.changes = [{ path: 'README.md', status: 'untracked', additions: 0, deletions: 0 }];
    await ide.explorerAction('gitCompareWithBranch', 'README.md');
    await pickRef(ide, 'refs/heads/feature', 'feature');
    expect(ide.toastTitles()).toEqual(['README.md does not exist in feature']);
  });

  it('opens the directory diff for a folder against the picked branch', async () => {
    const ide = await bootIde();
    await ide.explorerAction('gitCompareWithBranch', 'apps');
    await pickRef(ide, 'refs/heads/feature', 'feature');

    expect(ide.git.getFileRevisionsDiff).not.toHaveBeenCalled();
    expect(ide.app.wb.gitActions.compareRequest()).toEqual({
      kind: 'directoryDiff',
      repoPath: ide.root,
      relPath: 'apps',
      label: 'apps/',
      refName: 'refs/heads/feature',
      refLabel: 'feature',
    });
    expect(ide.git.diffPathAgainstRev).toHaveBeenCalledWith(
      ide.root,
      'refs/heads/feature',
      'apps',
      true,
    );
    expect(
      ide.host.querySelector('[data-testid="git-directory-diff-empty"]')?.textContent?.trim(),
    ).toBe('No differences between apps/ and feature');
  });

  it('warns in the directory diff preview when the previewed file has unsaved edits', async () => {
    const ide = await bootIde();
    ide.state.changes = [
      { path: 'README.md', status: 'modified', additions: 1, deletions: 1 },
      { path: 'package.json', status: 'modified', additions: 1, deletions: 1 },
    ];
    await openDirtyReadme(ide);
    ide.explorer.selectPath(ide.root);
    TestBed.inject(KeyboardDispatcherService).activeContext.set('projectTree');
    TestBed.inject(ActionCatalogService).execute('git.compareWithBranchOrTag');
    await ide.settle();
    await pickRef(ide, 'refs/heads/feature', 'feature');
    const dialog = ide.fixture.debugElement.query(By.directive(GitDirectoryDiffDialogComponent))
      ?.componentInstance as GitDirectoryDiffDialogComponent | undefined;
    if (!dialog) {
      throw new Error('directory diff dialog missing');
    }
    const hint = () =>
      ide.host.querySelector('[data-testid="git-directory-diff-unsaved"]')?.textContent?.trim() ??
      null;

    // README.md is open with unsaved edits: the preview says that it shows the saved file.
    dialog.grid.onMouseClicked({ areaIdent: 'body', rowIndex: 0, clickCount: 1 });
    await ide.settle();
    expect(dialog.activeDiff()?.path).toBe('README.md');
    expect(hint()).toBe(
      'README.md has unsaved changes in the editor. The preview shows the saved file.',
    );

    // package.json is not open in the editor: no hint.
    dialog.grid.onMouseClicked({ areaIdent: 'body', rowIndex: 1, clickCount: 1 });
    await ide.settle();
    expect(dialog.activeDiff()?.path).toBe('package.json');
    expect(hint()).toBeNull();
  });

  it('reports a binary file as such instead of opening a garbled diff', async () => {
    const ide = await bootIde();
    // What the backend answers for a binary side (`compare_revision_with_local`).
    ide.git.getFileRevisionsDiff.mockRejectedValueOnce(
      new Error('README.md is a binary file and cannot be compared as text'),
    );
    await ide.explorerAction('gitCompareWithBranch', 'README.md');
    await pickRef(ide, 'refs/heads/feature', 'feature');

    expect(ide.toasts.mock.calls[0][1]?.detail).toBe(
      'README.md is a binary file and cannot be compared as text',
    );
    expect(ide.app.wb.hasCustomCompare()).toBe(false);
  });

  it('says so when the file has unsaved edits, because Local is the file on disk', async () => {
    const ide = await bootIde();
    ide.state.changes = [{ path: 'README.md', status: 'modified', additions: 1, deletions: 1 }];
    const readme = await openDirtyReadme(ide);
    ide.toasts.mockClear();
    await ide.explorerAction('gitCompareWithBranch', 'README.md');
    await pickRef(ide, 'refs/heads/feature', 'feature');

    expect(ide.app.wb.compareRightContent()).toBe('README.md in the working tree\n');
    expect(ide.toastTitles()).toEqual([
      'README.md has unsaved changes. The comparison shows the saved file, not the editor content.',
    ]);
    expect(ide.toasts.mock.calls[0][1]?.severity).toBe('warning');
    // Opening the comparison leaves the editor buffer and its unsaved text alone.
    const local = ide.editor.buffers().find((b) => b.path === readme);
    expect(local?.dirty).toBe(true);
    expect(await ide.editor.getBufferText(local?.id ?? '')).toBe(LOCAL_README);

    // Without unsaved edits there is no such hint.
    await ide.editor.saveBufferById(local?.id ?? '');
    ide.toasts.mockClear();
    await ide.explorerAction('gitCompareWithBranch', 'README.md');
    await pickRef(ide, 'refs/heads/feature', 'feature');
    expect(ide.toastTitles()).toEqual([]);
  });

  it('never replaces unsaved editor text when the local side is saved from the comparison', async () => {
    const savedFromCompare = '# Dev Commander\n\nEdited in the compare panel.\n';
    // The disk as the IDE sees it after the compare panel wrote the file.
    const disk: ExternalFileChangeSource = { readDiskContent: async () => savedFromCompare };
    const ide = await bootIde(
      [MODIFIED_README],
      [{ provide: EXTERNAL_FILE_CHANGE_SOURCE, useValue: disk }],
    );
    const readme = await openDirtyReadme(ide);
    const local = ide.editor.buffers().find((b) => b.path === readme);
    if (!local) {
      throw new Error('local README buffer missing');
    }

    ide.app.wb.onFileCompareSave({ side: 'right', path: readme, content: savedFromCompare });
    await ide.settle();
    await ide.app.wb.syncOpenFilesWithDisk([readme]);
    await ide.settle();

    // The unsaved text is still in the editor and the user is asked how to resolve it.
    expect(await ide.editor.getBufferText(local.id)).toBe(LOCAL_README);
    expect(ide.editor.buffers().find((b) => b.id === local.id)?.dirty).toBe(true);
    expect(ide.app.wb.externalFileConflict()).toMatchObject({
      bufferId: local.id,
      path: readme,
      diskContent: savedFromCompare,
    });
  });

  it('reports a failing comparison as an error', async () => {
    const ide = await bootIde();
    ide.git.getFileRevisionsDiff.mockRejectedValueOnce(new Error('fatal: bad revision'));
    await ide.explorerAction('gitCompareWithBranch', 'README.md');
    await pickRef(ide, 'refs/heads/feature', 'feature');

    expect(ide.toastTitles()).toEqual(['Could not compare README.md with feature']);
    expect(ide.toasts.mock.calls[0][1]).toMatchObject({
      severity: 'error',
      detail: 'fatal: bad revision',
    });
    expect(ide.app.wb.hasCustomCompare()).toBe(false);
  });
});

describe('Prompt 032 - Show Current Revision', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
  });

  const snapshotTab = (ide: Ide) =>
    ide.editor.buffers().find((b) => b.title === `README.md (HEAD:${HEAD_SHORT})`);

  it('opens the HEAD content in a read-only tab and leaves the unsaved local file alone', async () => {
    const ide = await bootIde();
    const readme = await openDirtyReadme(ide);
    const local = ide.editor.buffers().find((b) => b.path === readme);
    if (!local) {
      throw new Error('local README buffer missing');
    }
    expect(local.dirty).toBe(true);
    const save = vi.spyOn(ide.editorBackend, 'saveBuffer');
    const writeFile = vi.spyOn(ide.ideBackend, 'writeTextFile');

    await ide.explorerAction('gitShowCurrentRevision', 'README.md');

    expect(ide.git.readFileAtRevision).toHaveBeenCalledTimes(1);
    expect(ide.git.readFileAtRevision).toHaveBeenCalledWith(ide.root, 'HEAD', 'README.md');
    const tab = snapshotTab(ide);
    if (!tab) {
      throw new Error('revision tab missing');
    }
    // A separate, path-less, read-only buffer that shows the committed text.
    expect(tab.path).toBeNull();
    expect(tab.readOnly).toBe(true);
    expect(tab.dirty).toBe(false);
    expect(tab.language).toBe('markdown');
    expect(ide.editor.activeBufferId()).toBe(tab.id);
    expect(ide.editor.readOnly()).toBe(true);
    expect(await ide.editor.getBufferText(tab.id)).toBe(HEAD_README);
    expect(ide.editor.readOnlyHint()).toBe(
      `Read-only view of README.md at HEAD:${HEAD_SHORT}. The local file is unchanged.`,
    );

    // The working copy keeps its unsaved edit; nothing was written.
    const stillLocal = ide.editor.buffers().find((b) => b.id === local.id);
    expect(stillLocal?.dirty).toBe(true);
    expect(await ide.editor.getBufferText(local.id)).toBe(LOCAL_README);
    expect(save).not.toHaveBeenCalled();
    expect(writeFile).not.toHaveBeenCalled();
    expect(ide.toastTitles()).toEqual([]);
  });

  it('cannot be edited, unlocked or saved and closes without a save prompt', async () => {
    const ide = await bootIde();
    await ide.explorerAction('gitShowCurrentRevision', 'README.md');
    const tab = snapshotTab(ide);
    if (!tab) {
      throw new Error('revision tab missing');
    }
    const save = vi.spyOn(ide.editorBackend, 'saveBuffer');

    // Typing is rejected.
    await ide.editor.replaceActiveBufferContent('overwritten');
    await ide.editor.insertTextAtCaret('typed');
    expect(await ide.editor.getBufferText(tab.id)).toBe(HEAD_README);

    // "Disable Read-Only Mode" keeps the lock.
    ide.editor.toggleReadOnly();
    await ide.settle();
    expect(ide.editor.readOnly()).toBe(true);
    await ide.editor.insertTextAtCaret('typed after toggle');
    expect(await ide.editor.getBufferText(tab.id)).toBe(HEAD_README);
    expect(ide.editor.buffers().find((b) => b.id === tab.id)?.dirty).toBe(false);

    // "Close All" for unpinned tabs keeps a pinned snapshot, and keeps it locked.
    ide.editor.pinTab(tab.id);
    await ide.editor.closeAllBuffers(false);
    expect(snapshotTab(ide)?.id).toBe(tab.id);
    await ide.editor.selectBuffer(tab.id);
    ide.editor.toggleReadOnly();
    await ide.settle();
    expect(ide.editor.readOnly()).toBe(true);
    await ide.editor.insertTextAtCaret('typed after close all');
    expect(await ide.editor.getBufferText(tab.id)).toBe(HEAD_README);

    // Save and Save All skip the snapshot.
    expect(await ide.editor.saveActiveBuffer()).toBeNull();
    expect(await ide.editor.saveBufferById(tab.id, `${ide.root}/README.md`)).toBeNull();
    await ide.editor.saveAllBuffers();
    expect(save).not.toHaveBeenCalled();

    // Closing needs no confirmation and the tab does not come back as an editable buffer.
    const closedNow = await ide.editor.closeTab(tab.id);
    expect(closedNow).toBe(true);
    expect(ide.editor.pendingDirtyCloseIds()).toEqual([]);
    expect(snapshotTab(ide)).toBeUndefined();
    const before = ide.editor.buffers().length;
    await ide.editor.reopenClosedTab();
    expect(ide.editor.buffers().length).toBe(before);
    expect(snapshotTab(ide)).toBeUndefined();
  });

  it('replaces an older tab of the same revision instead of piling up copies', async () => {
    const ide = await bootIde();
    await ide.explorerAction('gitShowCurrentRevision', 'README.md');
    await ide.explorerAction('gitShowCurrentRevision', 'README.md');

    expect(
      ide.editor.buffers().filter((b) => b.title === `README.md (HEAD:${HEAD_SHORT})`).length,
    ).toBe(1);
  });

  it('keeps the revision tabs of two files with the same name apart', async () => {
    const ide = await bootIde([
      { path: 'apps/ide/README.md', status: 'modified', staged: false, unstaged: true },
    ]);
    const nested = ide.explorer.gitContextFor(`${ide.root}/apps/ide/README.md`);
    expect(nested.relativePath).toBe('apps/ide/README.md');

    await ide.explorerAction('gitShowCurrentRevision', 'README.md');
    // The same file name in another folder, opened through the tab action with its own path.
    ide.app.wb.onEditorTabAction({
      action: 'gitShowCurrentRevision',
      bufferId: '',
      title: 'README.md',
      path: `${ide.root}/apps/ide/README.md`,
    });
    await ide.settle();

    expect(ide.git.readFileAtRevision).toHaveBeenLastCalledWith(
      ide.root,
      'HEAD',
      'apps/ide/README.md',
    );
    const tabs = ide.editor.buffers().filter((b) => b.title === `README.md (HEAD:${HEAD_SHORT})`);
    expect(tabs.length).toBe(2);
    expect(ide.editor.readOnlyHint()).toBe(
      `Read-only view of apps/ide/README.md at HEAD:${HEAD_SHORT}. The local file is unchanged.`,
    );
  });

  it('runs from the editor tab menu and from the action for the active file', async () => {
    const ide = await bootIde();
    const readme = await openDirtyReadme(ide);
    const local = ide.editor.buffers().find((b) => b.path === readme);

    ide.app.wb.onEditorTabAction({
      action: 'gitShowCurrentRevision',
      bufferId: local?.id ?? '',
      title: 'README.md',
      path: readme,
    });
    await ide.settle();
    expect(snapshotTab(ide)).toBeDefined();

    await ide.editor.closeTab(snapshotTab(ide)?.id ?? '');
    await ide.editor.selectBuffer(local?.id ?? '');
    await ide.settle();
    TestBed.inject(KeyboardDispatcherService).activeContext.set('editor');
    TestBed.inject(ActionCatalogService).execute('git.showCurrentRevision');
    await ide.settle();
    expect(ide.git.readFileAtRevision).toHaveBeenCalledTimes(2);
    expect(snapshotTab(ide)).toBeDefined();
  });

  it('reports a binary file honestly instead of opening a tab', async () => {
    const ide = await bootIde();
    ide.state.revision = {
      path: 'README.md',
      revision: 'HEAD',
      resolvedShortHash: HEAD_SHORT,
      content: '',
      isBinary: true,
      byteLen: 2048,
    };
    const before = ide.editor.buffers().length;

    await ide.explorerAction('gitShowCurrentRevision', 'README.md');

    expect(ide.toastTitles()).toEqual(['Binary file cannot be displayed as text revision']);
    expect(ide.toasts.mock.calls[0][1]?.severity).toBe('info');
    expect(ide.editor.buffers().length).toBe(before);
  });

  it('reports a file that is not part of HEAD and other failures', async () => {
    const ide = await bootIde();
    ide.state.revision = Object.assign(new Error('README.md does not exist in HEAD'), {
      code: 'notFound',
    });
    await ide.explorerAction('gitShowCurrentRevision', 'README.md');
    expect(ide.toastTitles()).toEqual(['README.md does not exist in HEAD']);
    expect(ide.toasts.mock.calls[0][1]?.severity).toBe('info');

    ide.toasts.mockClear();
    ide.state.revision = new Error('fatal: unable to read tree');
    await ide.explorerAction('gitShowCurrentRevision', 'README.md');
    expect(ide.toastTitles()).toEqual(['Could not read the current revision of README.md']);
    expect(ide.toasts.mock.calls[0][1]).toMatchObject({
      severity: 'error',
      detail: 'fatal: unable to read tree',
    });
    expect(snapshotTab(ide)).toBeUndefined();
  });

  it('asks for a file when the action has no file target', async () => {
    const ide = await bootIde();
    ide.explorer.selectPath(`${ide.root}/apps`);
    TestBed.inject(KeyboardDispatcherService).activeContext.set('projectTree');

    TestBed.inject(ActionCatalogService).execute('git.showCurrentRevision');
    await ide.settle();

    expect(ide.git.readFileAtRevision).not.toHaveBeenCalled();
    expect(ide.toastTitles()).toEqual(['Open or select a file to show its current revision']);
  });
});
