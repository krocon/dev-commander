import { ComponentFixture, TestBed } from '@angular/core/testing';
import {
  GitSyncCompletedEvent,
  GitUpdateDialogComponent,
  GitUpdatePreference,
  GitWorkingCopyHost,
} from '@dev-commander/git-browser';
import {
  CommitEntry,
  GIT_BACKEND_API,
  GitBackendApi,
  GitPushPreview,
  GitStatusSummary,
  InMemoryGitBackend,
} from '@dev-commander/git-browser/backend';
import { SettingsUpdateProjectComponent } from '@dev-commander/ide-workbench/settings';
import { SettingsStoreService } from '@dev-commander/ide-workbench/settings-store';
import { afterEach, describe, expect, it, vi } from 'vitest';

const HEAD = 'a'.repeat(40);

const LOCAL_COMMIT: CommitEntry = {
  hash: HEAD,
  shortHash: 'aaaaaaa',
  author: 'Ada',
  timestamp: '2026-12-30T10:00:00Z',
  subject: 'feat: only here',
  parents: [],
  refs: [],
  lane: 0,
};

const PREVIEW: GitPushPreview = {
  branch: 'main',
  detached: false,
  hasCommits: true,
  remote: 'origin',
  remoteBranch: 'main',
  hasUpstream: true,
  remoteBranchExists: true,
  commits: [LOCAL_COMMIT],
  truncated: false,
};

const STATUS: GitStatusSummary = {
  branch: 'main',
  headHash: HEAD,
  detached: false,
  ahead: 1,
  behind: 1,
  hasConflicts: false,
  files: [
    { path: 'README.md', status: 'modified', staged: false, unstaged: true },
    { path: 'new.txt', status: 'untracked', staged: false, unstaged: true },
  ],
};

async function settle(fixture: ComponentFixture<unknown>): Promise<void> {
  for (let i = 0; i < 4; i += 1) {
    fixture.detectChanges();
    await fixture.whenStable();
    await new Promise((resolve) => setTimeout(resolve, 0));
  }
  fixture.detectChanges();
}

async function open(
  overrides: Partial<Record<keyof GitBackendApi, unknown>> = {},
  inputs: Readonly<Record<string, unknown>> = {},
) {
  const log: string[] = [];
  const backend = {
    pushPreview: vi.fn(async () => PREVIEW),
    getStatus: vi.fn(async () => STATUS),
    repoContextSummary: vi.fn(async () => ({ operationInProgress: null })),
    fetch: vi.fn(async () => ''),
    pull: vi.fn(async () => {
      log.push('pull');
      return 'Fast-forward';
    }),
    resetToUpstream: vi.fn(async () => {
      log.push('reset');
      return { upstream: 'origin/main', previousHead: HEAD, stashed: true };
    }),
    ...overrides,
  };
  const host: GitWorkingCopyHost = {
    unsavedFiles: async () => ['src/a.ts'],
    saveUnsaved: async () => void log.push('save'),
    afterWorkingTreeChange: async () => void log.push('sync'),
    exclusive: (_repo, operation) => operation(),
  };
  TestBed.configureTestingModule({
    imports: [GitUpdateDialogComponent],
    providers: [{ provide: GIT_BACKEND_API, useValue: backend }],
  });
  const fixture = TestBed.createComponent(GitUpdateDialogComponent);
  document.body.appendChild(fixture.nativeElement);
  fixture.componentRef.setInput('repoPath', '/repo');
  fixture.componentRef.setInput('workingCopy', host);
  for (const [name, value] of Object.entries(inputs)) {
    fixture.componentRef.setInput(name, value);
  }
  fixture.componentRef.setInput('open', true);
  const updated: GitSyncCompletedEvent[] = [];
  const preferences: GitUpdatePreference[] = [];
  const pullRequested = vi.fn();
  fixture.componentInstance.updated.subscribe((ev) => updated.push(ev));
  fixture.componentInstance.preferenceChanged.subscribe((p) => preferences.push(p));
  fixture.componentInstance.pullRequested.subscribe(pullRequested);
  await settle(fixture);
  const maybe = <T extends HTMLElement = HTMLElement>(id: string) =>
    (fixture.nativeElement as HTMLElement).querySelector<T>(`[data-testid="git-update-${id}"]`);
  const el = <T extends HTMLElement = HTMLElement>(id: string): T => {
    const found = maybe<T>(id);
    if (!found) {
      throw new Error(`git-update-${id} missing`);
    }
    return found;
  };
  const click = async (id: string) => {
    el(id).click();
    await settle(fixture);
  };
  return { fixture, backend, log, updated, preferences, pullRequested, maybe, el, click };
}

describe('Design 043 - GitUpdateDialogComponent', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
    document.body.replaceChildren();
  });

  it('preselects merge, starts on Enter (OK has the focus) and saves unsaved files first', async () => {
    const d = await open();
    expect(d.el('route').textContent).toContain('origin/main');
    expect(d.el<HTMLInputElement>('merge').checked).toBe(true);
    expect(document.activeElement).toBe(d.el('confirm'));
    await d.click('confirm');
    expect(d.backend.pull).toHaveBeenCalledWith('/repo', { rebase: false });
    expect(d.log).toEqual(['save', 'pull', 'sync']);
    expect(d.preferences).toEqual([{ method: 'merge', showDialog: true }]);
    expect(d.updated).toEqual([{ kind: 'update', output: 'Fast-forward', target: 'origin/main' }]);
  });

  it('keeps the last method, and Enter on the options starts as well', async () => {
    const d = await open({}, { method: 'rebase' });
    expect(d.el<HTMLInputElement>('rebase').checked).toBe(true);
    await d.click('dont-show');
    d.el('dont-show').dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter' }));
    await settle(d.fixture);
    expect(d.backend.pull).toHaveBeenCalledWith('/repo', { rebase: true });
    expect(d.preferences).toEqual([{ method: 'rebase', showDialog: false }]);
  });

  it('leads to Pull... without an upstream', async () => {
    const d = await open({ pushPreview: vi.fn(async () => ({ ...PREVIEW, hasUpstream: false })) });
    expect(d.el('no-upstream').textContent).toContain('no remote branch');
    expect(d.maybe('reset')).toBeNull();
    expect(d.el<HTMLButtonElement>('confirm').disabled).toBe(true);
    await d.click('open-pull');
    expect(d.pullRequested).toHaveBeenCalled();
  });

  it('shows conflicts in the dialog', async () => {
    const d = await open({
      pull: vi.fn(async () => Promise.reject(new Error('CONFLICT in README.md'))),
      getStatus: vi.fn(async () => ({ ...STATUS, hasConflicts: true })),
    });
    await d.click('confirm');
    const text = d.el('dialog').textContent;
    expect(text).toContain('The update stopped with conflicts.');
    expect(text).toContain('CONFLICT in README.md');
    expect(d.updated).toEqual([]);
  });

  it('fetches, lists what a reset affects and resets only after the second click', async () => {
    const d = await open();
    await d.click('reset');
    expect(d.backend.fetch).toHaveBeenCalledWith('/repo', 'origin', true);
    expect(d.el('reset-intro').textContent).toContain('main will then equal origin/main');
    expect(d.el('reset-commit').textContent).toContain('feat: only here');
    const text = d.el('dialog').textContent;
    expect(text).toContain('README.md');
    expect(text).toContain('new.txt');
    expect(text).toContain('src/a.ts');
    expect(d.backend.resetToUpstream).not.toHaveBeenCalled();
    // A second Enter must not run the reset.
    expect(document.activeElement).toBe(d.el('back'));

    await d.click('reset-confirm');
    expect(d.backend.resetToUpstream).toHaveBeenCalledWith('/repo', HEAD);
    expect(d.log).toEqual(['save', 'reset', 'sync']);
    expect(d.updated).toEqual([
      {
        kind: 'reset',
        output: 'Your uncommitted changes are in the stash.',
        target: 'origin/main',
      },
    ]);
    // A reset is never stored as the method.
    expect(d.preferences).toEqual([]);
  });

  it('does not reset when the remote branch is gone or the fetch failed', async () => {
    const pushPreview = vi.fn(async () => PREVIEW);
    const gone = await open({ pushPreview });
    pushPreview.mockResolvedValue({ ...PREVIEW, remoteBranchExists: false });
    await gone.click('reset');
    expect(gone.el('error').textContent).toContain('does not exist');
    expect(gone.el<HTMLButtonElement>('reset-confirm').disabled).toBe(true);
    await gone.click('back');
    expect(gone.maybe('error')).toBeNull();
    expect(document.activeElement).toBe(gone.el('reset'));
    TestBed.resetTestingModule();

    const offline = await open({
      fetch: vi.fn(async () => Promise.reject(new Error('Could not resolve host'))),
    });
    await offline.click('reset');
    expect(offline.el('error').textContent).toContain('Could not resolve host');
    expect(offline.el<HTMLButtonElement>('reset-confirm').disabled).toBe(true);
  });

  it('disables the reset with a reason in remote workspaces', async () => {
    const d = await open({}, { resetSupported: false });
    expect(d.el<HTMLButtonElement>('reset').disabled).toBe(true);
    expect(d.el('dialog').textContent).toContain('Not available in remote workspaces yet.');
    expect(d.el<HTMLButtonElement>('confirm').disabled).toBe(false);
  });

  it('the browser fake stashes and drops the outgoing commits', async () => {
    const fake = new InMemoryGitBackend();
    const before = await fake.pushPreview('/repo');
    const stashes = (await fake.stashList()).length;
    const result = await fake.resetToUpstream('/repo', HEAD);
    expect(result.stashed).toBe(true);
    expect(before.commits.length).toBeGreaterThan(0);
    expect((await fake.pushPreview('/repo')).commits).toEqual([]);
    expect((await fake.getStatus()).files).toEqual([]);
    expect((await fake.stashList()).length).toBe(stashes + 1);
  });

  it('Settings > Version Control brings the dialog back and rejects unknown methods', async () => {
    TestBed.configureTestingModule({ imports: [SettingsUpdateProjectComponent] });
    const store = TestBed.inject(SettingsStoreService);
    const vcs = () => store.draft().versionControl;
    expect(vcs().updateProjectMethod).toBe('merge');
    expect(vcs().showUpdateProjectDialog).toBe(true);
    store.beginEdit();
    store.importSettingsJson(
      JSON.stringify({
        versionControl: { updateProjectMethod: 'reset', showUpdateProjectDialog: false },
      }),
    );
    expect(vcs().updateProjectMethod).toBe('merge');
    expect(vcs().showUpdateProjectDialog).toBe(false);

    const fixture = TestBed.createComponent(SettingsUpdateProjectComponent);
    await settle(fixture);
    const root = fixture.nativeElement as HTMLElement;
    root.querySelector<HTMLInputElement>('[data-testid="settings-update-dialog"]')?.click();
    expect(vcs().showUpdateProjectDialog).toBe(true);
    const select = root.querySelector<HTMLSelectElement>('[data-testid="settings-update-method"]')!;
    select.value = 'rebase';
    select.dispatchEvent(new Event('change'));
    expect(vcs().updateProjectMethod).toBe('rebase');
  });
});
