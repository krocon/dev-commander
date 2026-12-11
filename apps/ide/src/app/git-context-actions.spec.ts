import { TestBed } from '@angular/core/testing';
import {
  GIT_BACKEND_API,
  GitBackendApi,
  GitStatusSummary,
  InMemoryGitBackend,
  WorkingTreeFile,
} from '@dev-commander/git-browser/backend';
import { ProjectExplorerService } from '@dev-commander/ide-workbench';
import { EDITOR_BACKEND_API, InMemoryEditorBackend } from '@dev-commander/super-editor';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { App } from './app';
import { IdeBackendApi } from './core/backend/ide-backend.api';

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
  const state = { files: [...initialFiles] as WorkingTreeFile[], failWith: null as Error | null };
  const git = {
    getStatus: vi.fn(async () => {
      if (state.failWith) {
        throw state.failWith;
      }
      return statusOf(state.files);
    }),
    listRemotes: vi.fn(async () => []),
    gutterDiffHunks: vi.fn(async () => []),
    blameFile: vi.fn(async () => []),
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
  return { fixture, app, explorer, git, state, root, refresh };
}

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
