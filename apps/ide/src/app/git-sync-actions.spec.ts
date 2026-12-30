import { runInInjectionContext } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import {
  GIT_BACKEND_API,
  GitBackendApi,
  GitPushPreview,
  GitRemoteWebLink,
  GitRemoteWebUrlRequest,
  GitRepoContextSummary,
  GitStatusSummary,
  RemoteInfo,
  StashEntry,
  WorkingTreeFile,
} from '@dev-commander/git-browser/backend';
import { ProjectExplorerService } from '@dev-commander/ide-workbench';
import {
  EDITOR_BACKEND_API,
  InMemoryEditorBackend,
  buildEditorGitSubmenu,
} from '@dev-commander/super-editor';
import { ActionCatalogService, I18nService } from '@dev-commander/ui-kit';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { App } from './app';
import { ClipboardUnavailableError } from '@dev-commander/tauri-adapters/clipboard';
import { IdeBackendApi } from './core/backend/ide-backend.api';
import { runWithoutSaving } from '@dev-commander/git-browser';
import { pullRequestUrl } from './workbench/services/workbench-git-sync-actions.ops';
import { WorkbenchGitSyncDialogsComponent } from './workbench/workbench-git-sync-dialogs.component';
import { WorkbenchGitWorkingCopy } from './workbench/services/workbench-git-working-copy';

const MODIFIED_README: WorkingTreeFile = {
  path: 'README.md',
  status: 'modified',
  staged: false,
  unstaged: true,
};

function statusOf(files: readonly WorkingTreeFile[], hasConflicts = false): GitStatusSummary {
  return {
    branch: 'main',
    headHash: 'abc1234',
    detached: false,
    ahead: 1,
    behind: 0,
    hasConflicts,
    files: [...files],
  };
}

const HEAD = '0123456789abcdef0123456789abcdef01234567';

/** Boots the real IDE shell with a Git backend double that answers the Prompt 033 calls. */
async function bootIde() {
  const state = {
    summary: {
      isGitRepo: true,
      branch: 'main',
      headShortHash: 'abc1234',
      stashCount: 2,
      remoteCount: 1,
      hostingProvider: 'gitHub',
      hasLocalChanges: true,
      operationInProgress: null,
    } as GitRepoContextSummary,
    upstreamBranch: 'main' as string | null,
    conflicts: false,
  };
  const git = {
    getStatus: vi.fn(async () => statusOf([MODIFIED_README], state.conflicts)),
    listRemotes: vi.fn(async (): Promise<RemoteInfo[]> => [
      { name: 'origin', fetchUrl: 'git@github.com:octo/hello.git', pushUrl: '' },
    ]),
    stashList: vi.fn(async (): Promise<StashEntry[]> => [
      { index: 0, reference: 'stash@{0}', branch: 'main', message: 'wip', timestamp: '' },
    ]),
    gutterDiffHunks: vi.fn(async () => []),
    blameFile: vi.fn(async () => []),
    repoContextSummary: vi.fn(async () => state.summary),
    fetch: vi.fn(async () => 'From github.com:octo/hello\n * branch main -> FETCH_HEAD'),
    pull: vi.fn(async () => 'Already up to date.'),
    pushPreview: vi.fn(async (): Promise<GitPushPreview> => ({
      branch: 'main',
      detached: false,
      hasCommits: true,
      remote: 'origin',
      remoteBranch: 'main',
      hasUpstream: state.upstreamBranch !== null,
      remoteBranchExists: true,
      commits: [],
      truncated: false,
    })),
    buildRemoteWebUrl: vi.fn(
      async (_repo: string, request: GitRemoteWebUrlRequest): Promise<GitRemoteWebLink> => {
        const ref = request.preferCommitSha || !state.upstreamBranch ? HEAD : state.upstreamBranch;
        const lines = request.startLine ? `#L${request.startLine}-L${request.endLine}` : '';
        const kind = request.isDir ? 'tree' : 'blob';
        return {
          url: `https://github.com/octo/hello/${kind}/${ref}/${request.relPath ?? ''}${lines}`,
          repoUrl: 'https://github.com/octo/hello',
          provider: 'gitHub',
          remote: 'origin',
          gitRef: ref,
          refIsCommit: ref === HEAD,
          upstreamBranch: state.upstreamBranch,
        };
      },
    ),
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
  const backend = TestBed.inject(IdeBackendApi);
  vi.spyOn(backend, 'watchWorkspaceFiles').mockResolvedValue();
  const opened = vi.spyOn(backend, 'openExternalUrl').mockResolvedValue();
  fixture.detectChanges();
  await app.wb.editorRef()?.ready;
  const explorer = TestBed.inject(ProjectExplorerService);
  await explorer.initialize();
  const root = app.wb.activeProjectRoot();
  const settle = async () => {
    await app.wb.gitActions.idle();
    for (let i = 0; i < 4; i++) {
      await new Promise((resolve) => setTimeout(resolve, 0));
      fixture.detectChanges();
      await fixture.whenStable();
    }
  };
  await app.wb.git.refreshGitStatusesOnly(root);
  await settle();
  const node = (relativePath: string) => {
    const found = explorer.visibleRows().find((r) => r.node.relativePath === relativePath);
    if (!found) {
      throw new Error(`explorer node ${relativePath} missing`);
    }
    return found.node;
  };
  const projectId = explorer.openProjects()[0].id;
  const gitCommand = async (command: string, relativePath = 'README.md') => {
    app.wb.onExplorerAction({
      kind: 'gitCommand',
      projectId,
      node: node(relativePath),
      payload: command,
    });
    await settle();
  };
  const toasts = vi.spyOn(app.wb.toastService, 'show');
  const executed = vi.spyOn(TestBed.inject(ActionCatalogService), 'execute');
  return {
    fixture,
    app,
    explorer,
    git,
    state,
    root,
    settle,
    node,
    gitCommand,
    toasts,
    opened,
    executed,
  };
}

/** "Don't show again" with rebase, as the dialog stores it. */
function updateWithoutDialog(ide: Awaited<ReturnType<typeof bootIde>>): void {
  ide.app.wb.settingsStore.patchVersionControl({
    updateProjectMethod: 'rebase',
    showUpdateProjectDialog: false,
  });
  ide.app.wb.settingsStore.apply();
}

describe('Prompt 033 - IDE Git sync, stash and hosting actions', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
  });

  it('caches the repository facts with the status so the menu needs no IPC', async () => {
    const ide = await bootIde();
    expect(ide.git.repoContextSummary).toHaveBeenCalledWith(ide.root);
    expect(ide.explorer.gitContextFor(`${ide.root}/README.md`).repo).toEqual({
      stashCount: 2,
      remoteCount: 1,
      hostingProvider: 'github',
      hasCommits: true,
      hasDirtyBuffers: false,
      hasLocalChanges: true,
    });
    // The editor menus read the same cached facts through the host resolver.
    const i18n = TestBed.inject(I18nService);
    const menu = () =>
      buildEditorGitSubmenu(
        { title: 'README.md', path: `${ide.root}/README.md` },
        {
          surface: 'tab',
          context: ide.app.wb.gitActions.editorGitContext(`${ide.root}/README.md`),
          hasSelection: false,
          showInlineBlame: false,
          t: (key) => i18n.t(key),
          toggleInlineBlame: () => undefined,
          emit: () => undefined,
        },
      ).children ?? [];
    const entry = (id: string) => menu().find((child) => child.id === id);
    expect(entry('tab.git.unstash')?.disabled).toBe(false);
    expect(entry('tab.git.push')?.disabled).toBe(false);
    expect(entry('tab.git.stash')?.disabled).toBe(false);
    expect(entry('tab.git.hosting')?.label).toBe('GitHub');

    // An empty stash disables Unstash after the next refresh.
    ide.state.summary = { ...ide.state.summary, stashCount: 0, hostingProvider: 'gitLab' };
    await ide.app.wb.git.refreshGitStatusesOnly(ide.root);
    await ide.settle();
    expect(entry('tab.git.unstash')?.disabled).toBe(true);
    expect(entry('tab.git.hosting')?.label).toBe('GitLab');
  });

  it('opens the push, pull, rebase, stash and unstash dialogs for the repository', async () => {
    const ide = await bootIde();
    for (const kind of ['push', 'pull', 'rebase', 'stash', 'unstash'] as const) {
      await ide.gitCommand(kind);
      expect(ide.app.wb.gitActions.syncRequest()).toEqual({ kind, repoPath: ide.root });
      ide.app.wb.gitActions.syncRequest.set(null);
    }
    // The main menu and the keymap reach the same dialogs.
    await ide.app.wb.actionCatalog.execute('git.push');
    await ide.settle();
    expect(ide.app.wb.gitActions.syncRequest()).toEqual({ kind: 'push', repoPath: ide.root });
    ide.app.wb.gitActions.syncRequest.set(null);
    await ide.app.wb.actionCatalog.execute('git.unstash');
    await ide.settle();
    expect(ide.app.wb.gitActions.syncRequest()?.kind).toBe('unstash');
  });

  it('delegates Merge, Branches, New Branch, New Tag, Reset HEAD, Manage Remotes and Clone', async () => {
    const ide = await bootIde();
    for (const command of [
      'merge',
      'branches',
      'newBranch',
      'newTag',
      'resetHead',
      'manageRemotes',
      'clone',
    ]) {
      await ide.gitCommand(command);
    }
    expect(ide.executed.mock.calls.map((call) => call[0])).toEqual([
      'git.merge',
      'git.branches',
      'git.newBranch',
      'git.newTag',
      'git.resetHead',
      'git.manageRemotes',
      'git.clone',
    ]);
  });

  it('fetches without dialog and reports the result', async () => {
    const ide = await bootIde();
    await ide.gitCommand('fetch');
    expect(ide.git.fetch).toHaveBeenCalledWith(ide.root, undefined, true);
    expect(ide.toasts.mock.calls.map((call) => call[0])).toContain('Fetched all remotes');

    // Without a remote (keymap or native menu bypass the disabled menu entry): no false success.
    ide.git.listRemotes.mockResolvedValue([]);
    ide.git.fetch.mockClear();
    await ide.app.wb.actionCatalog.execute('git.fetch');
    await ide.settle();
    expect(ide.git.fetch).not.toHaveBeenCalled();
    expect(ide.toasts.mock.calls.at(-1)?.[0]).toBe('This repository has no remote yet');
  });

  it('checks from every entry point that there is something to stash or unstash', async () => {
    const ide = await bootIde();
    ide.git.getStatus.mockResolvedValue(statusOf([]));
    await ide.app.wb.actionCatalog.execute('git.stash');
    await ide.settle();
    expect(ide.app.wb.gitActions.syncRequest()).toBeNull();
    expect(ide.toasts.mock.calls.at(-1)?.[0]).toBe('No local changes to stash');

    // An unsaved editor buffer counts: the dialog saves it first.
    const editor = ide.app.wb.editorRef();
    await editor?.openFileAt(`${ide.root}/README.md`, 1, 1, 'on disk\n');
    await editor?.replaceActiveBufferContent('unsaved\n');
    await ide.settle();
    expect(ide.explorer.gitContextFor(ide.root).repo.hasLocalChanges).toBe(true);
    await ide.gitCommand('stash');
    expect(ide.app.wb.gitActions.syncRequest()?.kind).toBe('stash');
    ide.app.wb.gitActions.syncRequest.set(null);

    ide.git.stashList.mockResolvedValue([]);
    await ide.app.wb.actionCatalog.execute('git.unstash');
    await ide.settle();
    expect(ide.app.wb.gitActions.syncRequest()).toBeNull();
    expect(ide.toasts.mock.calls.at(-1)?.[0]).toBe('The stash is empty');

    // A repository without commits has nothing to stash against.
    ide.state.summary = { ...ide.state.summary, headShortHash: null };
    await ide.app.wb.git.refreshGitStatusesOnly(ide.root);
    await ide.settle();
    expect(ide.explorer.gitContextFor(ide.root).repo.hasCommits).toBe(false);
    await ide.app.wb.actionCatalog.execute('git.stash');
    await ide.settle();
    expect(ide.app.wb.gitActions.syncRequest()).toBeNull();
    expect(ide.toasts.mock.calls.at(-1)?.[0]).toContain('no commit yet');
  });

  it('refuses file actions on a read-only revision tab instead of falling back to the repository', async () => {
    const ide = await bootIde();
    const editor = ide.app.wb.editorRef();
    await editor?.openReadOnlySnapshot({
      title: 'README.md (HEAD:abc1234)',
      text: 'head\n',
      language: 'plainText',
      hint: 'revision',
    });
    await ide.settle();
    expect(ide.app.wb.activeEditorBuffer()?.path ?? null).toBeNull();
    for (const id of [
      'git.openOnHosting',
      'git.copyHostingLink',
      'git.rollback',
      'git.add',
      'git.showDiff',
      'git.compareWithRevision',
      'git.compareWithBranchOrTag',
      'git.showCurrentRevision',
    ]) {
      ide.toasts.mockClear();
      await ide.app.wb.actionCatalog.execute(id);
      await ide.settle();
      expect(ide.toasts.mock.calls.at(-1)?.[0], id).toContain('read-only revision');
    }
    expect(ide.git.buildRemoteWebUrl).not.toHaveBeenCalled();
    expect(ide.app.wb.gitActions.rollbackRequest()).toBeNull();
    expect(ide.app.wb.gitActions.compareRequest()).toBeNull();
  });

  it('holds background Git queries back while a writing operation runs', async () => {
    const ide = await bootIde();
    const git = ide.app.wb.git;
    let release: () => void = () => undefined;
    const statusCalls = () => ide.git.getStatus.mock.calls.length;
    // A background status query is still running when the writer starts: the writer waits.
    let finishStatus: () => void = () => undefined;
    ide.git.getStatus.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finishStatus = () => resolve(statusOf([MODIFIED_README]));
        }),
    );
    const running = git.refreshGitStatusesOnly(ide.root);
    const order: string[] = [];
    const write = git.runGitExclusive(ide.root, async () => {
      order.push('write start');
      await new Promise<void>((resolve) => {
        release = resolve;
      });
      order.push('write end');
    });
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(order).toEqual([]);
    finishStatus();
    await running;
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(order).toEqual(['write start']);
    expect(git.isGitWriteActive(ide.root)).toBe(true);

    // While it runs, status, facts and gutter refreshes start no Git process.
    const before = statusCalls();
    ide.git.repoContextSummary.mockClear();
    ide.git.gutterDiffHunks.mockClear();
    await git.refreshGitStatusesOnly(ide.root);
    await git.refreshRepoFacts(ide.root);
    await git.refreshActiveEditorVcsOverlays(`${ide.root}/README.md`, false);
    expect(statusCalls()).toBe(before);
    expect(ide.git.repoContextSummary).not.toHaveBeenCalled();
    expect(ide.git.gutterDiffHunks).not.toHaveBeenCalled();

    release();
    await write;
    await ide.settle();
    expect(order).toEqual(['write start', 'write end']);
    expect(git.isGitWriteActive(ide.root)).toBe(false);
    // The held-back refresh runs afterwards.
    expect(statusCalls()).toBeGreaterThan(before);
  });

  it('shows the stopped operation instead of starting Merge, Reset HEAD or Update Project', async () => {
    const ide = await bootIde();
    ide.state.summary = { ...ide.state.summary, operationInProgress: 'rebase' };
    for (const command of ['merge', 'resetHead']) {
      await ide.gitCommand(command);
      expect(ide.app.wb.gitActions.syncRequest()).toEqual({
        kind: 'operation',
        repoPath: ide.root,
        operation: 'rebase',
      });
      ide.app.wb.gitActions.syncRequest.set(null);
    }
    expect(ide.executed).not.toHaveBeenCalledWith('git.merge');
    expect(ide.executed).not.toHaveBeenCalledWith('git.resetHead');
    await ide.app.wb.actionCatalog.execute('git.updateProject');
    await ide.settle();
    expect(ide.git.pull).not.toHaveBeenCalled();
    expect(ide.app.wb.gitActions.syncRequest()?.kind).toBe('operation');
  });

  it('runs Update Project with unsaved buffers: saved first, pulled with rebase, editors reloaded', async () => {
    const ide = await bootIde();
    updateWithoutDialog(ide);
    const editor = ide.app.wb.editorRef();
    const readme = `${ide.root}/README.md`;
    await editor?.openFileAt(readme, 1, 1, 'on disk\n');
    await editor?.replaceActiveBufferContent('unsaved before the update\n');
    await ide.settle();
    const order: string[] = [];
    const save = vi.spyOn(editor!, 'saveBufferById').mockImplementation(async (id) => {
      order.push('save');
      return editor!.buffers().find((b) => b.id === id) ?? null;
    });
    ide.git.pull.mockImplementation(async () => {
      order.push('pull');
      return 'Successfully rebased and updated refs/heads/main.';
    });
    const sync = vi
      .spyOn(ide.app.wb.projFiles, 'syncOpenFilesWithDisk')
      .mockImplementation(async () => {
        order.push('sync');
      });
    await ide.app.wb.actionCatalog.execute('git.updateProject');
    await ide.settle();
    expect(save).toHaveBeenCalled();
    expect(ide.git.pull).toHaveBeenCalledWith(ide.root, { rebase: true });
    expect(order.slice(0, 3)).toEqual(['save', 'pull', 'sync']);
    expect(sync).toHaveBeenCalled();
    expect(ide.toasts.mock.calls.at(-1)?.[0]).toBe('Project updated from origin/main');

    // A rebase that stops part way is shown with Abort, not only as a failure toast.
    ide.git.pull.mockRejectedValueOnce(new Error('error: could not apply 1234567... local'));
    let calls = 0;
    ide.git.repoContextSummary.mockImplementation(async () => ({
      ...ide.state.summary,
      operationInProgress: calls++ === 0 ? null : 'rebase',
    }));
    await ide.app.wb.actionCatalog.execute('git.updateProject');
    await ide.settle();
    expect(ide.toasts.mock.calls.at(-1)?.[0]).toBe('Update Project stopped with conflicts');
    expect(ide.app.wb.gitActions.syncRequest()).toEqual({
      kind: 'operation',
      repoPath: ide.root,
      operation: 'rebase',
    });
  });

  it('never loses unsaved edits behind the delegated Merge, Reset HEAD and Checkout flows', async () => {
    // These flows run in the Git tool window dialogs; when Git rewrites a file there, the
    // reload from disk asks before it replaces an unsaved buffer (File Changed on Disk).
    const ide = await bootIde();
    await ide.gitCommand('merge');
    expect(ide.executed).toHaveBeenCalledWith('git.merge');
    const editor = ide.app.wb.editorRef();
    const readme = `${ide.root}/README.md`;
    await editor?.openFileAt(readme, 1, 1, 'before merge\n');
    await editor?.replaceActiveBufferContent('unsaved edit\n');
    await ide.settle();
    // What the disk holds after Git merged into README.md.
    vi.spyOn(ide.app.wb.projFiles, 'readDiskContentForWatch').mockResolvedValue('merged by git\n');
    await ide.app.wb.projFiles.syncOpenFilesWithDisk([readme]);
    const buffer = editor?.buffers().find((b) => b.path === readme);
    expect(buffer?.dirty).toBe(true);
    expect(await editor?.getBufferText(buffer?.id ?? '')).toBe('unsaved edit\n');
    expect(ide.app.wb.externalFileConflict()?.path).toBe(readme);
    expect(ide.app.wb.externalFileConflict()?.diskContent).toBe('merged by git\n');
  });

  it('opens the GitHub link of a file with the selected lines in the system browser', async () => {
    const ide = await bootIde();
    ide.app.wb.onEditorTabAction({
      action: 'gitCommand',
      bufferId: 'b1',
      title: 'README.md',
      path: `${ide.root}/README.md`,
      selectionStartLine: 2,
      selectionEndLine: 4,
      payload: 'openOnHosting',
    });
    await ide.settle();
    expect(ide.git.buildRemoteWebUrl).toHaveBeenCalledWith(ide.root, {
      relPath: 'README.md',
      isDir: false,
      startLine: 2,
      endLine: 4,
      preferCommitSha: false,
    });
    expect(ide.opened).toHaveBeenCalledWith(
      'https://github.com/octo/hello/blob/main/README.md#L2-L4',
    );
  });

  it('copies the permalink through the clipboard adapter and never reports a failed copy', async () => {
    const ide = await bootIde();
    const writeClipboard = vi
      .spyOn(ide.app.wb.backend, 'writeClipboardText')
      .mockResolvedValue(undefined);
    await ide.gitCommand('copyHostingLink', 'apps');
    const url = `https://github.com/octo/hello/tree/${HEAD}/apps`;
    expect(writeClipboard).toHaveBeenCalledTimes(1);
    expect(writeClipboard).toHaveBeenCalledWith(url);
    expect(ide.toasts.mock.calls.at(-1)?.[0]).toBe('Link copied to the clipboard');
    expect(ide.toasts.mock.calls.at(-1)?.[1]).toMatchObject({ detail: url, severity: 'success' });

    // A real failure of the native write (e.g. the clipboard is held by another process).
    writeClipboard.mockRejectedValueOnce(new Error('clipboard occupied'));
    await ide.gitCommand('copyHostingLink', 'apps');
    expect(ide.toasts.mock.calls.at(-1)?.[0]).toBe('Could not copy the link (clipboard occupied)');
    expect(ide.toasts.mock.calls.at(-1)?.[1]).toMatchObject({ detail: url, severity: 'error' });

    // No clipboard at all (web mode without `navigator.clipboard`): localized reason.
    writeClipboard.mockRejectedValueOnce(new ClipboardUnavailableError());
    await ide.gitCommand('copyHostingLink', 'apps');
    expect(ide.toasts.mock.calls.at(-1)?.[0]).toBe(
      'Could not copy the link (The clipboard is not available)',
    );
    expect(writeClipboard).toHaveBeenCalledTimes(3);
  });

  it('opens the pull request page of the upstream branch or asks to push first', async () => {
    const ide = await bootIde();
    await ide.gitCommand('createPullRequest');
    expect(ide.opened).toHaveBeenCalledWith('https://github.com/octo/hello/compare/main?expand=1');
    ide.state.upstreamBranch = null;
    ide.opened.mockClear();
    await ide.gitCommand('createPullRequest');
    expect(ide.opened).not.toHaveBeenCalled();
    expect(ide.toasts.mock.calls.at(-1)?.[0]).toContain('Push the branch first');
    expect(
      pullRequestUrl(
        {
          url: '',
          repoUrl: 'https://gitlab.com/org/sub/repo',
          provider: 'gitLab',
          remote: 'origin',
          gitRef: 'x',
          refIsCommit: false,
        },
        'feature/über',
      ),
    ).toBe(
      'https://gitlab.com/org/sub/repo/-/merge_requests/new?merge_request%5Bsource_branch%5D=feature%2F%C3%BCber',
    );
  });

  it('reports a missing hosted remote instead of opening anything', async () => {
    const ide = await bootIde();
    ide.git.buildRemoteWebUrl.mockRejectedValueOnce(
      new Error('No GitHub or GitLab remote is configured for this repository'),
    );
    await ide.gitCommand('openOnHosting');
    expect(ide.opened).not.toHaveBeenCalled();
    expect(ide.toasts.mock.calls.at(-1)?.[0]).toBe('Could not build the web link');
    expect(ide.toasts.mock.calls.at(-1)?.[1]?.detail).toContain('No GitHub or GitLab remote');
  });

  it('saves unsaved editor changes before Git and reloads the editors afterwards', async () => {
    const ide = await bootIde();
    const editor = ide.app.wb.editorRef();
    if (!editor) {
      throw new Error('editor missing');
    }
    const readme = `${ide.root}/README.md`;
    await editor.openFileAt(readme, 1, 1, 'on disk\n');
    await editor.replaceActiveBufferContent('typed but not saved\n');
    await ide.settle();
    const buffer = () => editor.buffers().find((b) => b.path === readme);
    expect(buffer()?.dirty).toBe(true);

    const copy = new WorkbenchGitWorkingCopy(ide.app.wb, TestBed.inject(I18nService));
    expect(await copy.unsavedFiles(ide.root)).toEqual(['README.md']);
    const saveSpy = vi.spyOn(editor, 'saveBufferById');
    await copy.saveUnsaved(ide.root);
    expect(saveSpy).toHaveBeenCalledWith(buffer()?.id);
    expect(buffer()?.dirty).toBe(false);
    expect(ide.app.wb.runtime.recentSelfSaves.has(readme.replace(/\\/g, '/'))).toBe(true);

    const sync = vi.spyOn(ide.app.wb.projFiles, 'syncOpenFilesWithDisk');
    ide.git.repoContextSummary.mockClear();
    await copy.afterWorkingTreeChange(ide.root);
    // Git wrote the file: the reload must not skip it as the editor's own save.
    expect(ide.app.wb.runtime.recentSelfSaves.has(readme.replace(/\\/g, '/'))).toBe(false);
    expect(sync).toHaveBeenCalledWith();
    expect(ide.git.repoContextSummary).toHaveBeenCalledWith(ide.root);
  });

  it('aborts a stopped operation without saving unsaved buffers, which keep their text', async () => {
    const ide = await bootIde();
    const editor = ide.app.wb.editorRef();
    if (!editor) {
      throw new Error('editor missing');
    }
    const appTs = `${ide.root}/README.md`;
    await editor.openFileAt(appTs, 1, 1, 'on disk\n');
    await editor.replaceActiveBufferContent('/* UNSAVED_ABORT */\n');
    await ide.settle();
    const save = vi.spyOn(editor, 'saveBufferById');
    const copy = new WorkbenchGitWorkingCopy(ide.app.wb, TestBed.inject(I18nService));
    vi.spyOn(ide.app.wb.projFiles, 'readDiskContentForWatch').mockResolvedValue('on disk\n');
    const abort = vi.fn(async () => 'rebase' as const);
    await runWithoutSaving(copy, ide.root, abort);
    expect(abort).toHaveBeenCalled();
    expect(save).not.toHaveBeenCalled();
    const buffer = editor.buffers().find((b) => b.path === appTs);
    expect(buffer?.dirty).toBe(true);
    expect(await editor.getBufferText(buffer?.id ?? '')).toBe('/* UNSAVED_ABORT */\n');
  });

  it('Design 043: Update Project asks first, and remembers method and "Don\'t show again"', async () => {
    const ide = await bootIde();
    const update = async () => {
      await ide.app.wb.actionCatalog.execute('git.updateProject');
      await ide.settle();
    };
    await update();
    expect(ide.app.wb.gitActions.syncRequest()).toEqual({ kind: 'update', repoPath: ide.root });
    expect(ide.git.pull).not.toHaveBeenCalled();

    runInInjectionContext(
      ide.fixture.debugElement.injector,
      () => new WorkbenchGitSyncDialogsComponent(),
    ).rememberUpdate({
      method: 'merge',
      showDialog: false,
    });
    ide.app.wb.gitActions.syncRequest.set(null);
    const stored = ide.app.wb.settingsStore.committed().versionControl;
    expect(stored.updateProjectMethod).toBe('merge');
    expect(stored.showUpdateProjectDialog).toBe(false);

    await update();
    expect(ide.app.wb.gitActions.syncRequest()).toBeNull();
    expect(ide.git.pull).toHaveBeenCalledWith(ide.root, { rebase: false });
    expect(ide.toasts.mock.calls.at(-1)?.[0]).toBe('Project updated from origin/main');

    // Without an upstream the dialog explains the way out instead of a raw Git error.
    ide.git.pull.mockClear();
    ide.state.upstreamBranch = null;
    await update();
    expect(ide.git.pull).not.toHaveBeenCalled();
    expect(ide.app.wb.gitActions.syncRequest()?.kind).toBe('update');
  });

  it('runs Update Project with the working-copy protection and reports conflicts', async () => {
    const ide = await bootIde();
    updateWithoutDialog(ide);
    const sync = vi.spyOn(ide.app.wb.projFiles, 'syncOpenFilesWithDisk');
    await ide.app.wb.actionCatalog.execute('git.updateProject');
    await ide.settle();
    expect(ide.git.pull).toHaveBeenCalledWith(ide.root, { rebase: true });
    expect(sync).toHaveBeenCalled();
    expect(ide.toasts.mock.calls.at(-1)?.[0]).toBe('Project updated from origin/main');

    ide.state.conflicts = true;
    ide.git.pull.mockRejectedValueOnce(
      new Error('CONFLICT (content): Merge conflict in README.md'),
    );
    sync.mockClear();
    await ide.app.wb.actionCatalog.execute('git.updateProject');
    await ide.settle();
    expect(sync).toHaveBeenCalled();
    expect(ide.toasts.mock.calls.at(-1)?.[0]).toBe('Update Project stopped with conflicts');
  });

  it('closes a finished dialog with a toast but keeps Unstash open after Drop', async () => {
    const ide = await bootIde();
    ide.app.wb.gitActions.syncRequest.set({ kind: 'push', repoPath: ide.root });
    ide.app.wb.gitActions.onSyncCompleted({
      kind: 'push',
      output: 'main -> main',
      target: 'main -> origin/main',
    });
    await ide.settle();
    expect(ide.app.wb.gitActions.syncRequest()).toBeNull();
    expect(ide.toasts.mock.calls.at(-1)?.[0]).toBe('Pushed main -> origin/main');

    ide.app.wb.gitActions.syncRequest.set({ kind: 'unstash', repoPath: ide.root });
    ide.app.wb.gitActions.onSyncCompleted({ kind: 'drop', output: '', target: 'stash@{0}' });
    await ide.settle();
    expect(ide.app.wb.gitActions.syncRequest()?.kind).toBe('unstash');
    expect(ide.toasts.mock.calls.at(-1)?.[0]).toBe('Dropped stash@{0}');
  });
});
