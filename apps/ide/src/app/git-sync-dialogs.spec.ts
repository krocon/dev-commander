import { Type } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import {
  GitPullDialogComponent,
  GitPushDialogComponent,
  GitRebaseDialogComponent,
  GitSyncCompletedEvent,
  GitWorkingCopyHost,
} from '@dev-commander/git-browser';
import {
  BranchRef,
  CommitEntry,
  GIT_BACKEND_API,
  GitPushPreview,
  InMemoryGitBackend,
} from '@dev-commander/git-browser/backend';
import { afterEach, describe, expect, it, vi } from 'vitest';

const commit = (n: number, subject: string): CommitEntry => ({
  hash: `${n}`.repeat(40).slice(0, 40),
  shortHash: `${n}`.repeat(7),
  author: 'Ada',
  timestamp: '2026-12-12T10:00:00Z',
  subject,
  parents: [],
  refs: [],
  lane: 0,
});

const PREVIEW: GitPushPreview = {
  branch: 'main',
  detached: false,
  hasCommits: true,
  remote: 'origin',
  remoteBranch: 'main',
  hasUpstream: true,
  remoteBranchExists: true,
  commits: [commit(1, 'feat: two'), commit(2, 'feat: one')],
  truncated: false,
};

const ref = (fullRef: string, kind: BranchRef['kind'], isHead = false): BranchRef => ({
  name: fullRef.replace(/^refs\/(heads|remotes|tags)\//, ''),
  fullRef,
  kind,
  isHead,
  targetHash: 'abc',
});

const REFS: readonly BranchRef[] = [
  ref('refs/heads/main', 'local', true),
  ref('refs/heads/feature', 'local'),
  ref('refs/remotes/origin/main', 'remote'),
  ref('refs/remotes/origin/develop', 'remote'),
  ref('refs/remotes/upstream/main', 'remote'),
  ref('refs/tags/v1.0', 'tag'),
];

/** Records the order of the working-copy calls around the Git operation. */
function workingCopy(log: string[], unsaved: readonly string[] = ['src/a.ts']): GitWorkingCopyHost {
  return {
    unsavedFiles: vi.fn(async () => unsaved),
    saveUnsaved: vi.fn(async () => {
      log.push('save');
    }),
    afterWorkingTreeChange: vi.fn(async () => {
      log.push('sync');
    }),
    async exclusive<T>(_repo: string, operation: () => Promise<T>): Promise<T> {
      log.push('lock');
      try {
        return await operation();
      } finally {
        log.push('unlock');
      }
    },
  };
}

async function settle(fixture: ComponentFixture<unknown>): Promise<void> {
  for (let i = 0; i < 3; i += 1) {
    fixture.detectChanges();
    await fixture.whenStable();
    await new Promise((resolve) => setTimeout(resolve, 0));
  }
  fixture.detectChanges();
}

const el = (fixture: ComponentFixture<unknown>, testId: string) => {
  const found = (fixture.nativeElement as HTMLElement).querySelector<HTMLElement>(
    `[data-testid="${testId}"]`,
  );
  if (!found) {
    throw new Error(`${testId} missing`);
  }
  return found;
};
const maybe = (fixture: ComponentFixture<unknown>, testId: string) =>
  (fixture.nativeElement as HTMLElement).querySelector<HTMLElement>(`[data-testid="${testId}"]`);

describe('Prompt 033 - GitPushDialogComponent', () => {
  afterEach(() => vi.restoreAllMocks());

  async function open(backend: Record<string, unknown>) {
    TestBed.configureTestingModule({
      imports: [GitPushDialogComponent],
      providers: [{ provide: GIT_BACKEND_API, useValue: backend }],
    });
    const fixture = TestBed.createComponent(GitPushDialogComponent);
    fixture.componentRef.setInput('repoPath', '/repo');
    fixture.componentRef.setInput('open', true);
    const pushed: GitSyncCompletedEvent[] = [];
    let closed = 0;
    fixture.componentInstance.pushed.subscribe((ev) => pushed.push(ev));
    fixture.componentInstance.closed.subscribe(() => closed++);
    await settle(fixture);
    return { fixture, pushed, closed: () => closed };
  }

  const REMOTES = [{ name: 'origin', fetchUrl: 'x', pushUrl: 'x' }];

  it('shows branch, target and outgoing commits and pushes with a full refspec', async () => {
    const push = vi.fn(async () => 'To origin\n   1111..2222  main -> main');
    const { fixture, pushed } = await open({
      listRemotes: vi.fn(async () => REMOTES),
      pushPreview: vi.fn(async () => PREVIEW),
      push,
    });
    expect(el(fixture, 'git-push-route').textContent).toContain('main');
    expect(el(fixture, 'git-push-route').textContent).toContain('origin : main');
    const rows = Array.from(
      (fixture.nativeElement as HTMLElement).querySelectorAll('[data-testid="git-push-commit"]'),
    ).map((row) =>
      Array.from(row.querySelectorAll('span'))
        .map((span) => span.textContent?.trim())
        .join(' '),
    );
    expect(rows).toEqual(['1111111 feat: two Ada', '2222222 feat: one Ada']);
    // Upstream exists: `-u` stays off; force push is opt-in.
    expect((el(fixture, 'git-push-set-upstream') as HTMLInputElement).checked).toBe(false);
    expect((el(fixture, 'git-push-force') as HTMLInputElement).checked).toBe(false);
    expect(maybe(fixture, 'git-push-force-warning')).toBeNull();

    el(fixture, 'git-push-confirm').click();
    await settle(fixture);
    expect(push).toHaveBeenCalledWith('/repo', {
      remote: 'origin',
      branch: 'refs/heads/main:refs/heads/main',
      setUpstream: false,
      forceWithLease: false,
    });
    expect(pushed).toEqual([
      {
        kind: 'push',
        output: 'To origin\n   1111..2222  main -> main',
        target: 'main -> origin/main',
      },
    ]);
  });

  it('turns on -u for a branch without upstream and warns about a force push', async () => {
    const push = vi.fn(async () => '');
    const { fixture } = await open({
      listRemotes: vi.fn(async () => REMOTES),
      pushPreview: vi.fn(async () => ({
        ...PREVIEW,
        branch: 'feature/x',
        remoteBranch: 'feature/x',
        hasUpstream: false,
        remoteBranchExists: false,
        commits: [],
      })),
      push,
    });
    expect((el(fixture, 'git-push-set-upstream') as HTMLInputElement).checked).toBe(true);
    // Nothing outgoing, but the branch is new on the remote: pushing creates it.
    expect(el(fixture, 'git-push-up-to-date').textContent).toContain(
      'does not exist on the remote',
    );
    const force = el(fixture, 'git-push-force') as HTMLInputElement;
    force.checked = true;
    force.dispatchEvent(new Event('change'));
    await settle(fixture);
    expect(el(fixture, 'git-push-force-warning').textContent).toContain('Rewrites remote history');
    el(fixture, 'git-push-confirm').click();
    await settle(fixture);
    expect(push).toHaveBeenCalledWith('/repo', {
      remote: 'origin',
      branch: 'refs/heads/feature/x:refs/heads/feature/x',
      setUpstream: true,
      forceWithLease: true,
    });
  });

  it('says Everything up-to-date and keeps Push disabled with nothing to send', async () => {
    const { fixture } = await open({
      listRemotes: vi.fn(async () => REMOTES),
      pushPreview: vi.fn(async () => ({ ...PREVIEW, commits: [] })),
      push: vi.fn(),
    });
    expect(el(fixture, 'git-push-up-to-date').textContent?.trim()).toBe('Everything up-to-date');
    expect((el(fixture, 'git-push-confirm') as HTMLButtonElement).disabled).toBe(true);
    // Cancel has the initial focus when there is nothing to push.
    expect(document.activeElement).toBe(el(fixture, 'git-push-cancel'));
  });

  it('keeps a rejected push in the dialog with the hint to pull first', async () => {
    const { fixture, pushed } = await open({
      listRemotes: vi.fn(async () => REMOTES),
      pushPreview: vi.fn(async () => PREVIEW),
      push: vi.fn(async () => {
        throw new Error(' ! [rejected]        main -> main (fetch first)');
      }),
    });
    el(fixture, 'git-push-confirm').click();
    await settle(fixture);
    const error = el(fixture, 'git-push-error');
    expect(error.getAttribute('role')).toBe('alert');
    expect(error.textContent).toContain('[rejected]');
    expect(error.textContent).toContain('Pull first, then push again.');
    expect(pushed).toEqual([]);
  });

  it('is honest about a detached HEAD and a repository without remotes', async () => {
    const detached = await open({
      listRemotes: vi.fn(async () => REMOTES),
      pushPreview: vi.fn(async () => ({ ...PREVIEW, branch: null, detached: true })),
      push: vi.fn(),
    });
    expect(el(detached.fixture, 'git-push-detached').textContent).toContain('HEAD is detached');
    expect((el(detached.fixture, 'git-push-confirm') as HTMLButtonElement).disabled).toBe(true);
    TestBed.resetTestingModule();

    const noRemote = await open({
      listRemotes: vi.fn(async () => []),
      pushPreview: vi.fn(async () => ({ ...PREVIEW, remote: null, commits: [] })),
      push: vi.fn(),
    });
    expect(el(noRemote.fixture, 'git-push-no-remote').textContent).toContain('no remote');
    expect((el(noRemote.fixture, 'git-push-confirm') as HTMLButtonElement).disabled).toBe(true);
  });

  it('reloads the preview for another remote and closes on Escape', async () => {
    const pushPreview = vi.fn(async (_repo: string, options?: { remote?: string }) => ({
      ...PREVIEW,
      remote: options?.remote ?? 'origin',
    }));
    const { fixture, closed } = await open({
      listRemotes: vi.fn(async () => [...REMOTES, { name: 'backup', fetchUrl: 'y', pushUrl: 'y' }]),
      pushPreview,
      push: vi.fn(),
    });
    const select = el(fixture, 'git-push-remote') as HTMLSelectElement;
    select.value = 'backup';
    select.dispatchEvent(new Event('change'));
    await settle(fixture);
    expect(pushPreview).toHaveBeenLastCalledWith('/repo', { remote: 'backup', branch: 'main' });
    expect(el(fixture, 'git-push-route').textContent).toContain('backup : main');
    const dialog = (fixture.nativeElement as HTMLElement).querySelector('dialog');
    dialog?.dispatchEvent(new Event('cancel', { cancelable: true }));
    await settle(fixture);
    expect(closed()).toBe(1);
  });
});

describe('Prompt 033 - GitPullDialogComponent', () => {
  afterEach(() => vi.restoreAllMocks());

  async function open(backend: Record<string, unknown>, host: GitWorkingCopyHost | null) {
    TestBed.configureTestingModule({
      imports: [GitPullDialogComponent],
      providers: [{ provide: GIT_BACKEND_API, useValue: backend }],
    });
    const fixture = TestBed.createComponent(GitPullDialogComponent);
    fixture.componentRef.setInput('repoPath', '/repo');
    fixture.componentRef.setInput('workingCopy', host);
    fixture.componentRef.setInput('open', true);
    const pulled: GitSyncCompletedEvent[] = [];
    let resolve = 0;
    fixture.componentInstance.pulled.subscribe((ev) => pulled.push(ev));
    fixture.componentInstance.resolveConflictsRequested.subscribe(() => resolve++);
    await settle(fixture);
    return { fixture, pulled, resolveCount: () => resolve };
  }

  const backendWith = (pull: (...args: unknown[]) => Promise<string>, hasConflicts = false) => ({
    listRemotes: vi.fn(async () => [
      { name: 'origin', fetchUrl: 'x', pushUrl: 'x' },
      { name: 'upstream', fetchUrl: 'y', pushUrl: 'y' },
    ]),
    listBranchesAndTags: vi.fn(async () => REFS),
    pushPreview: vi.fn(async () => PREVIEW),
    getStatus: vi.fn(async () => ({
      branch: 'main',
      detached: false,
      ahead: 0,
      behind: 0,
      files: [],
      hasConflicts,
    })),
    pull: vi.fn(pull),
    abortRebase: vi.fn(async () => undefined),
  });

  const options = (fixture: ComponentFixture<unknown>, testId: string) =>
    Array.from((el(fixture, testId) as HTMLSelectElement).options).map((o) => o.value);

  it('lists the branches of the chosen remote and pulls with rebase after saving', async () => {
    const log: string[] = [];
    const backend = backendWith(async () => {
      log.push('pull');
      return 'Fast-forward';
    });
    const host = workingCopy(log);
    const { fixture, pulled } = await open(backend, host);

    expect(options(fixture, 'git-pull-remote')).toEqual(['origin', 'upstream']);
    expect(options(fixture, 'git-pull-branch')).toEqual(['develop', 'main']);
    expect((el(fixture, 'git-pull-branch') as HTMLSelectElement).value).toBe('main');
    expect(el(fixture, 'git-sync-unsaved').textContent).toContain('src/a.ts');

    const remote = el(fixture, 'git-pull-remote') as HTMLSelectElement;
    remote.value = 'upstream';
    remote.dispatchEvent(new Event('change'));
    await settle(fixture);
    expect(options(fixture, 'git-pull-branch')).toEqual(['main']);

    const rebase = el(fixture, 'git-pull-rebase') as HTMLInputElement;
    rebase.checked = true;
    rebase.dispatchEvent(new Event('change'));
    el(fixture, 'git-pull-confirm').click();
    await settle(fixture);

    expect(backend.pull).toHaveBeenCalledWith('/repo', {
      remote: 'upstream',
      branch: 'main',
      rebase: true,
    });
    // Unsaved edits are saved before Git runs, open editors reload afterwards.
    expect(log).toEqual(['lock', 'save', 'pull', 'unlock', 'sync']);
    expect(pulled).toEqual([{ kind: 'pull', output: 'Fast-forward', target: 'upstream/main' }]);
  });

  it('shows the stopped rebase, still reloads the editors and aborts it', async () => {
    const log: string[] = [];
    let stopped: 'rebase' | null = null;
    const backend = {
      ...backendWith(async () => {
        log.push('pull');
        stopped = 'rebase';
        throw new Error('CONFLICT (content): Merge conflict in src/a.ts');
      }, true),
      repoContextSummary: vi.fn(async () => ({
        isGitRepo: true,
        stashCount: 0,
        remoteCount: 2,
        hasLocalChanges: true,
        operationInProgress: stopped,
      })),
      abortOperation: vi.fn(async () => {
        log.push('abort');
        const was = stopped;
        stopped = null;
        return was;
      }),
    };
    const { fixture, pulled, resolveCount } = await open(backend, workingCopy(log));
    const rebase = el(fixture, 'git-pull-rebase') as HTMLInputElement;
    rebase.checked = true;
    rebase.dispatchEvent(new Event('change'));
    el(fixture, 'git-pull-confirm').click();
    await settle(fixture);

    expect(log).toEqual(['lock', 'save', 'pull', 'unlock', 'sync']);
    expect(pulled).toEqual([]);
    const note = el(fixture, 'git-operation-note');
    expect(note.textContent).toContain('A rebase is in progress');
    expect(note.textContent).toContain('Merge conflict in src/a.ts');
    expect((el(fixture, 'git-pull-confirm') as HTMLButtonElement).disabled).toBe(true);
    el(fixture, 'git-operation-resolve').click();
    expect(resolveCount()).toBe(1);
    // Abort asks first; cancelling the question aborts nothing.
    el(fixture, 'git-operation-abort').click();
    await settle(fixture);
    expect(el(fixture, 'git-operation-confirm').textContent).toContain('Everything that happened');
    el(fixture, 'git-operation-abort-no').click();
    await settle(fixture);
    expect(maybe(fixture, 'git-operation-confirm')).toBeNull();
    expect(backend.abortOperation).not.toHaveBeenCalled();
    el(fixture, 'git-operation-abort').click();
    await settle(fixture);
    el(fixture, 'git-operation-abort-yes').click();
    await settle(fixture);
    expect(backend.abortOperation).toHaveBeenCalledWith('/repo');
    expect(maybe(fixture, 'git-operation-note')).toBeNull();
    expect((fixture.nativeElement as HTMLElement).textContent).toContain(
      'The operation was aborted',
    );
    // The abort does not save unsaved buffers (the reset would discard them), but stays
    // exclusive and reloads the editors afterwards.
    expect(log).toEqual([
      'lock',
      'save',
      'pull',
      'unlock',
      'sync',
      'lock',
      'abort',
      'unlock',
      'sync',
    ]);
  });

  it('shows a merge Git stopped in without conflict entries and keeps Pull disabled', async () => {
    // e.g. `commit.gpgsign=true` without a usable GPG: MERGE_HEAD stays, no conflicted files.
    const backend = {
      ...backendWith(async () => 'never'),
      repoContextSummary: vi.fn(async () => ({
        isGitRepo: true,
        stashCount: 0,
        remoteCount: 2,
        hasLocalChanges: false,
        operationInProgress: 'merge' as const,
      })),
      abortOperation: vi.fn(async () => 'merge' as const),
    };
    const { fixture } = await open(backend, workingCopy([]));
    expect(el(fixture, 'git-operation-note').textContent).toContain('A merge is in progress');
    expect((el(fixture, 'git-pull-confirm') as HTMLButtonElement).disabled).toBe(true);
    el(fixture, 'git-pull-confirm').click();
    await settle(fixture);
    expect(backend.pull).not.toHaveBeenCalled();
  });

  it('does not start Git when saving the unsaved files fails', async () => {
    const backend = backendWith(async () => 'never');
    const host: GitWorkingCopyHost = {
      unsavedFiles: vi.fn(async () => ['src/a.ts']),
      saveUnsaved: vi.fn(async () => {
        throw new Error('Could not save a.ts: disk full. Git was not started.');
      }),
      afterWorkingTreeChange: vi.fn(async () => undefined),
      exclusive: <T>(_repo: string, operation: () => Promise<T>): Promise<T> => operation(),
    };
    const { fixture } = await open(backend, host);
    el(fixture, 'git-pull-confirm').click();
    await settle(fixture);
    expect(backend.pull).not.toHaveBeenCalled();
    expect(host.afterWorkingTreeChange).not.toHaveBeenCalled();
    expect(el(fixture, 'git-pull-error').textContent).toContain('disk full');
  });
});

describe('Prompt 033 - GitRebaseDialogComponent', () => {
  afterEach(() => vi.restoreAllMocks());

  async function open(rebase: (repo: string, upstream: string) => Promise<unknown>) {
    const log: string[] = [];
    const backend = {
      listBranchesAndTags: vi.fn(async () => REFS),
      getStatus: vi.fn(async () => ({
        branch: 'main',
        detached: false,
        ahead: 0,
        behind: 0,
        files: [],
        hasConflicts: false,
      })),
      rebase: vi.fn(async (repo: string, upstream: string) => {
        log.push('rebase');
        return rebase(repo, upstream);
      }),
      abortRebase: vi.fn(async () => undefined),
    };
    TestBed.configureTestingModule({
      imports: [GitRebaseDialogComponent],
      providers: [{ provide: GIT_BACKEND_API, useValue: backend }],
    });
    const fixture = TestBed.createComponent(GitRebaseDialogComponent);
    fixture.componentRef.setInput('repoPath', '/repo');
    fixture.componentRef.setInput('workingCopy', workingCopy(log, []));
    fixture.componentRef.setInput('open', true);
    const rebased: GitSyncCompletedEvent[] = [];
    let interactive = 0;
    fixture.componentInstance.rebased.subscribe((ev) => rebased.push(ev));
    fixture.componentInstance.interactiveRequested.subscribe(() => interactive++);
    await settle(fixture);
    return { fixture, backend, log, rebased, interactive: () => interactive };
  }

  const refRows = (fixture: ComponentFixture<unknown>) =>
    Array.from(
      (fixture.nativeElement as HTMLElement).querySelectorAll<HTMLElement>(
        '[data-testid="git-rebase-ref"]',
      ),
    ).map((row) => row.getAttribute('data-ref'));

  it('lists every ref but the checked out branch and rebases onto the full ref', async () => {
    const { fixture, backend, log, rebased } = await open(async () => ({
      merged: true,
      hasConflicts: false,
      conflictingFiles: [],
      output: 'Successfully rebased',
    }));
    expect(refRows(fixture)).toEqual([
      'refs/heads/feature',
      'refs/remotes/origin/develop',
      'refs/remotes/origin/main',
      'refs/remotes/upstream/main',
      'refs/tags/v1.0',
    ]);
    // The filter field has the focus; typing narrows, arrows move, Enter rebases.
    const filter = el(fixture, 'git-rebase-filter') as HTMLInputElement;
    expect(document.activeElement).toBe(filter);
    filter.value = 'main';
    filter.dispatchEvent(new Event('input'));
    await settle(fixture);
    expect(refRows(fixture)).toEqual(['refs/remotes/origin/main', 'refs/remotes/upstream/main']);
    filter.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true }));
    await settle(fixture);
    filter.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    await settle(fixture);
    expect(backend.rebase).toHaveBeenCalledWith('/repo', 'refs/remotes/upstream/main');
    expect(log).toEqual(['lock', 'save', 'rebase', 'unlock', 'sync']);
    expect(rebased).toEqual([
      { kind: 'rebase', output: 'Successfully rebased', target: 'upstream/main' },
    ]);
  });

  it('reports a conflict with Resolve and links the interactive rebase', async () => {
    const { fixture, interactive } = await open(async () => ({
      merged: false,
      hasConflicts: true,
      conflictingFiles: ['src/a.ts'],
      output: 'CONFLICT (content): Merge conflict in src/a.ts',
    }));
    el(fixture, 'git-rebase-confirm').click();
    await settle(fixture);
    expect(el(fixture, 'git-sync-conflict').textContent).toContain('rebase stopped with conflicts');
    expect((el(fixture, 'git-rebase-confirm') as HTMLButtonElement).disabled).toBe(true);
    el(fixture, 'git-rebase-interactive').click();
    expect(interactive()).toBe(1);
  });

  it('reports a completed rebase whose autostash conflicted honestly', async () => {
    const { fixture } = await open(async () => {
      throw Object.assign(
        new Error(
          'Rebased, but your local changes conflicted when they were put back. They are kept in the stash; resolve the conflicts or apply the stash later.',
        ),
        { messageKey: 'git.rebase.autostashConflict' },
      );
    });
    el(fixture, 'git-rebase-confirm').click();
    await settle(fixture);
    expect(el(fixture, 'git-rebase-error').textContent).toContain('kept in the stash');
    expect(maybe(fixture, 'git-sync-conflict')).toBeNull();
    expect(maybe(fixture, 'git-operation-note')).toBeNull();
    expect((fixture.nativeElement as HTMLElement).textContent).not.toContain(
      'rebase stopped with conflicts',
    );
  });

  it('shows a rebase stopped part way without conflict entries and aborts it', async () => {
    let stopped: 'rebase' | null = null;
    const { fixture, backend } = await open(async () => {
      stopped = 'rebase';
      throw new Error("error: Unable to create '.git/index.lock': File exists.");
    });
    Object.assign(backend, {
      repoContextSummary: vi.fn(async () => ({
        isGitRepo: true,
        stashCount: 0,
        remoteCount: 0,
        hasLocalChanges: false,
        operationInProgress: stopped,
      })),
      abortOperation: vi.fn(async () => {
        stopped = null;
        return 'rebase';
      }),
    });
    el(fixture, 'git-rebase-confirm').click();
    await settle(fixture);
    const note = el(fixture, 'git-operation-note');
    expect(note.textContent).toContain('A rebase is in progress');
    expect(note.textContent).toContain('index.lock');
    expect((el(fixture, 'git-rebase-confirm') as HTMLButtonElement).disabled).toBe(true);
    el(fixture, 'git-operation-abort').click();
    await settle(fixture);
    el(fixture, 'git-operation-abort-yes').click();
    await settle(fixture);
    expect(maybe(fixture, 'git-operation-note')).toBeNull();
    expect((el(fixture, 'git-rebase-confirm') as HTMLButtonElement).disabled).toBe(false);
  });
});

describe('Prompt 033 - browser fake of the new backend methods', () => {
  it('previews, stashes with options and builds hosting links like the desktop backend', async () => {
    const fake = new InMemoryGitBackend();
    const preview = await fake.pushPreview('/repo');
    expect(preview.remote).toBe('origin');
    expect(preview.branch).toBeTruthy();
    const summary = await fake.repoContextSummary('/repo');
    expect(summary.isGitRepo).toBe(true);
    expect(summary.hostingProvider).toBe('gitHub');
    const link = await fake.buildRemoteWebUrl('/repo', {
      relPath: 'src/a b.ts',
      isDir: false,
      startLine: 3,
      endLine: 5,
      preferCommitSha: true,
    });
    expect(link.url).toMatch(
      /^https:\/\/github\.com\/krocon\/dev-commander\/blob\/[0-9a-f]{40}\/src\/a%20b\.ts#L3-L5$/,
    );
    const before = summary.stashCount;
    await fake.stashPush('/repo', 'wip', true, false);
    expect((await fake.repoContextSummary('/repo')).stashCount).toBe(before + 1);
    expect(await fake.stashShowPatch('/repo', 0)).toContain('diff --git');
    await expect(fake.stashShowPatch('/repo', 99)).rejects.toMatchObject({ code: 'notFound' });
  });
});

/** Tab on the last and Shift+Tab on the first focusable element stay inside the dialog. */
function expectFocusTrap(fixture: ComponentFixture<unknown>): void {
  const dialog = (fixture.nativeElement as HTMLElement).querySelector('dialog');
  if (!dialog) {
    throw new Error('dialog missing');
  }
  const focusable = Array.from(
    dialog.querySelectorAll<HTMLElement>(
      'button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])',
    ),
  ).filter((el) => !el.hasAttribute('disabled'));
  expect(focusable.length).toBeGreaterThan(1);
  const first = focusable[0];
  const last = focusable[focusable.length - 1];
  last.focus();
  last.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true }));
  expect(document.activeElement).toBe(first);
  first.dispatchEvent(
    new KeyboardEvent('keydown', { key: 'Tab', shiftKey: true, bubbles: true, cancelable: true }),
  );
  expect(document.activeElement).toBe(last);
  // Inside the list, Tab is left to the browser.
  const middle = new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true });
  first.focus();
  first.dispatchEvent(middle);
  expect(middle.defaultPrevented).toBe(false);
}

describe('Prompt 033 - focus trap and unborn HEAD of the sync dialogs', () => {
  afterEach(() => vi.restoreAllMocks());

  async function mount<T>(component: Type<T>, backend: Record<string, unknown>) {
    TestBed.configureTestingModule({
      imports: [component],
      providers: [{ provide: GIT_BACKEND_API, useValue: backend }],
    });
    const fixture = TestBed.createComponent(component);
    fixture.componentRef.setInput('repoPath', '/repo');
    fixture.componentRef.setInput('open', true);
    await settle(fixture);
    return fixture;
  }
  const REMOTES = [{ name: 'origin', fetchUrl: 'x', pushUrl: 'x' }];
  const status = {
    branch: 'main',
    detached: false,
    ahead: 0,
    behind: 0,
    files: [],
    hasConflicts: false,
  };

  it('keeps the focus inside the push, pull and rebase dialogs', async () => {
    expectFocusTrap(
      await mount(GitPushDialogComponent, {
        listRemotes: vi.fn(async () => REMOTES),
        pushPreview: vi.fn(async () => PREVIEW),
        push: vi.fn(),
      }),
    );
    TestBed.resetTestingModule();
    expectFocusTrap(
      await mount(GitPullDialogComponent, {
        listRemotes: vi.fn(async () => REMOTES),
        listBranchesAndTags: vi.fn(async () => REFS),
        pushPreview: vi.fn(async () => PREVIEW),
        getStatus: vi.fn(async () => status),
        pull: vi.fn(),
      }),
    );
    TestBed.resetTestingModule();
    expectFocusTrap(
      await mount(GitRebaseDialogComponent, {
        listBranchesAndTags: vi.fn(async () => REFS),
        getStatus: vi.fn(async () => status),
        rebase: vi.fn(),
      }),
    );
  });

  it('blocks Push while Git is stopped in a rebase', async () => {
    const push = vi.fn();
    const fixture = await mount(GitPushDialogComponent, {
      listRemotes: vi.fn(async () => REMOTES),
      pushPreview: vi.fn(async () => PREVIEW),
      repoContextSummary: vi.fn(async () => ({
        isGitRepo: true,
        stashCount: 0,
        remoteCount: 1,
        hasLocalChanges: false,
        operationInProgress: 'rebase' as const,
      })),
      push,
    });
    expect(el(fixture, 'git-operation-note').textContent).toContain('A rebase is in progress');
    expect((el(fixture, 'git-push-confirm') as HTMLButtonElement).disabled).toBe(true);
  });

  it('explains that a repository without commits has nothing to push', async () => {
    const push = vi.fn();
    const fixture = await mount(GitPushDialogComponent, {
      listRemotes: vi.fn(async () => REMOTES),
      pushPreview: vi.fn(async () => ({
        ...PREVIEW,
        hasCommits: false,
        commits: [],
        remoteBranchExists: false,
        hasUpstream: false,
      })),
      push,
    });
    expect(el(fixture, 'git-push-no-commits').textContent).toContain('no commit yet');
    expect((el(fixture, 'git-push-confirm') as HTMLButtonElement).disabled).toBe(true);
  });
});
