import { signal } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { GitCreatePrDialogComponent } from '@dev-commander/git-browser';
import {
  GIT_BACKEND_API,
  HostingCreatedPullRequest,
  HostingPullRequestContext,
  InMemoryGitBackend,
  VcsAccount,
} from '@dev-commander/git-browser/backend';
import { I18nService } from '@dev-commander/ui-kit';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { GitSyncDialogRequest } from './workbench/services/workbench-git-context-actions.service';
import { GitSyncActionOps } from './workbench/services/workbench-git-sync-actions.ops';
import type { WorkbenchHost } from './workbench/services/workbench-host.token';

async function settle(fixture: ComponentFixture<unknown>): Promise<void> {
  for (let i = 0; i < 4; i += 1) {
    fixture.detectChanges();
    await fixture.whenStable();
    await new Promise((resolve) => setTimeout(resolve, 0));
  }
  fixture.detectChanges();
}

function queryEl<T extends HTMLElement = HTMLElement>(
  fixture: ComponentFixture<unknown>,
  testId: string,
): T {
  const el = (fixture.nativeElement as HTMLElement).querySelector<T>(`[data-testid="${testId}"]`);
  if (!el) {
    throw new Error(`Missing element [data-testid="${testId}"]`);
  }
  return el;
}

function maybeEl<T extends HTMLElement = HTMLElement>(
  fixture: ComponentFixture<unknown>,
  testId: string,
): T | null {
  return (fixture.nativeElement as HTMLElement).querySelector<T>(`[data-testid="${testId}"]`);
}

const GITHUB_ACCOUNT: VcsAccount = {
  id: 'github:github.com:octocat',
  provider: 'github',
  host: 'github.com',
  apiBaseUrl: 'https://api.github.com',
  username: 'octocat',
  displayName: 'The Octocat',
  authSource: 'token',
  state: 'ok',
};

const GITLAB_ACCOUNT: VcsAccount = {
  id: 'gitlab:gitlab.example.com:alice',
  provider: 'gitlab',
  host: 'gitlab.example.com',
  apiBaseUrl: 'https://gitlab.example.com/api/v4',
  username: 'alice',
  displayName: 'Alice',
  authSource: 'token',
  state: 'ok',
};

function makeContext(overrides?: Partial<HostingPullRequestContext>): HostingPullRequestContext {
  return {
    remoteName: 'origin',
    provider: 'github',
    host: 'github.com',
    repositoryPath: 'octocat/dev-commander',
    repoWebUrl: 'https://github.com/octocat/dev-commander',
    accounts: [GITHUB_ACCOUNT],
    currentBranch: 'feat/pr-dialog',
    upstreamBranch: 'feat/pr-dialog',
    defaultBaseBranch: 'main',
    candidateBranches: ['feat/pr-dialog', 'main', 'release/1.0'],
    suggestedTitle: 'feat: add In-IDE PR creation',
    ...overrides,
  };
}

describe('Paket C - GitCreatePrDialogComponent & Create Pull/Merge Request flow', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    TestBed.resetTestingModule();
  });

  async function mountDialog(
    context: HostingPullRequestContext,
    options?: {
      locale?: 'en' | 'de';
      backend?: InMemoryGitBackend;
    },
  ) {
    const backend = options?.backend ?? new InMemoryGitBackend();
    backend.accounts = [...context.accounts];
    TestBed.configureTestingModule({
      imports: [GitCreatePrDialogComponent],
      providers: [{ provide: GIT_BACKEND_API, useValue: backend }],
    });
    const i18n = TestBed.inject(I18nService);
    await i18n.setLocale(options?.locale ?? 'en');
    const fixture = TestBed.createComponent(GitCreatePrDialogComponent);
    fixture.componentRef.setInput('repoPath', '/repo');
    fixture.componentRef.setInput('context', context);
    fixture.componentRef.setInput('open', true);

    const created: HostingCreatedPullRequest[] = [];
    const openedUrls: string[] = [];
    let closedCount = 0;
    fixture.componentInstance.created.subscribe((ev) => created.push(ev));
    fixture.componentInstance.openExternalUrl.subscribe((url) => openedUrls.push(url));
    fixture.componentInstance.closed.subscribe(() => {
      closedCount += 1;
    });
    await settle(fixture);
    return { fixture, backend, i18n, created, openedUrls, closedCount: () => closedCount };
  }

  it('creates a draft GitHub PR, renders confirmation #N + clickable link, and emits openExternalUrl', async () => {
    const { fixture, backend, created, openedUrls } = await mountDialog(makeContext());
    const createSpy = vi.spyOn(backend, 'createHostingPullRequest');

    expect(queryEl(fixture, 'git-pr-repo').textContent?.trim()).toBe('octocat/dev-commander');
    expect(queryEl(fixture, 'git-pr-host').textContent?.trim()).toBe('github.com');
    expect(queryEl<HTMLInputElement>(fixture, 'git-pr-title').value).toBe(
      'feat: add In-IDE PR creation',
    );
    expect(queryEl<HTMLSelectElement>(fixture, 'git-pr-head-branch').value).toBe('feat/pr-dialog');
    expect(queryEl<HTMLSelectElement>(fixture, 'git-pr-base-branch').value).toBe('main');

    const desc = queryEl<HTMLTextAreaElement>(fixture, 'git-pr-description');
    desc.value = 'Implements In-IDE PR/MR creation with tests.';
    desc.dispatchEvent(new Event('input'));
    const draftBox = queryEl<HTMLInputElement>(fixture, 'git-pr-draft');
    draftBox.checked = true;
    draftBox.dispatchEvent(new Event('change'));
    await settle(fixture);

    queryEl<HTMLButtonElement>(fixture, 'git-pr-submit').click();
    await settle(fixture);

    expect(createSpy).toHaveBeenCalledWith({
      repoPath: '/repo',
      accountId: GITHUB_ACCOUNT.id,
      remoteName: 'origin',
      title: 'feat: add In-IDE PR creation',
      description: 'Implements In-IDE PR/MR creation with tests.',
      headBranch: 'feat/pr-dialog',
      baseBranch: 'main',
      draft: true,
    });
    expect(created).toHaveLength(1);
    const confirmation = queryEl(fixture, 'git-pr-created');
    expect(confirmation.getAttribute('role')).toBe('status');
    expect(queryEl(fixture, 'git-pr-created-heading').textContent).toContain('#101');
    expect(queryEl(fixture, 'git-pr-created-draft').textContent?.trim()).toBe('Draft');
    expect(document.activeElement).toBe(queryEl(fixture, 'git-pr-created-open'));

    queryEl<HTMLButtonElement>(fixture, 'git-pr-created-link').click();
    expect(openedUrls).toEqual([created[0].url]);
  });

  it('supports GitLab Merge Requests in EN and DE with genuine German umlauts and Draft prefix', async () => {
    const glContext = makeContext({
      provider: 'gitlab',
      host: 'gitlab.example.com',
      repositoryPath: 'platform/core/ide',
      repoWebUrl: 'https://gitlab.example.com/platform/core/ide',
      accounts: [GITLAB_ACCOUNT],
      suggestedTitle: 'fix: parser edge case',
    });
    const { fixture, i18n, created } = await mountDialog(glContext, { locale: 'de' });

    expect(queryEl(fixture, 'git-pr-create-dialog').textContent).toContain('Quell-Branch:');
    expect(queryEl(fixture, 'git-pr-create-dialog').textContent).toContain('Ziel-Branch:');
    expect(queryEl(fixture, 'git-pr-create-dialog').textContent).toContain(
      'Als Entwurf (Draft) markieren',
    );
    expect(queryEl(fixture, 'git-pr-open-browser').textContent?.trim()).toBe(
      'Stattdessen auf GitLab öffnen',
    );
    expect(queryEl(fixture, 'git-pr-submit').textContent?.trim()).toBe('Merge Request erstellen');

    const draftBox = queryEl<HTMLInputElement>(fixture, 'git-pr-draft');
    draftBox.checked = true;
    draftBox.dispatchEvent(new Event('change'));
    await settle(fixture);

    queryEl<HTMLButtonElement>(fixture, 'git-pr-submit').click();
    await settle(fixture);

    expect(created[0].title).toBe('Draft: fix: parser edge case');
    expect(queryEl(fixture, 'git-pr-created-heading').textContent).toContain('!101');
    expect(queryEl(fixture, 'git-pr-created-draft').textContent?.trim()).toBe('Entwurf');
    expect(queryEl(fixture, 'git-pr-created-open').textContent?.trim()).toBe('Im Browser öffnen');

    await i18n.setLocale('en');
    await settle(fixture);
    expect(queryEl(fixture, 'git-pr-created-heading').textContent).toContain('Merge request !101');
  });

  it('validates empty title and identical branches with accessible aria-invalid and aria-describedby', async () => {
    const { fixture, backend } = await mountDialog(
      makeContext({ suggestedTitle: '', upstreamBranch: null }),
    );
    const createSpy = vi.spyOn(backend, 'createHostingPullRequest');
    const titleInput = queryEl<HTMLInputElement>(fixture, 'git-pr-title');

    // Before interaction: aria-invalid="false", no error shown, no-upstream hint visible
    expect(titleInput.getAttribute('aria-invalid')).toBe('false');
    expect(titleInput.getAttribute('aria-describedby')).toBeNull();
    expect(maybeEl(fixture, 'git-pr-title-error')).toBeNull();
    expect(queryEl(fixture, 'git-pr-no-upstream-hint').textContent).toContain('origin');

    // Submit with empty title -> shows inline error, sets aria-invalid="true" & aria-describedby
    queryEl<HTMLButtonElement>(fixture, 'git-pr-submit').click();
    await settle(fixture);

    expect(createSpy).not.toHaveBeenCalled();
    expect(titleInput.getAttribute('aria-invalid')).toBe('true');
    expect(titleInput.getAttribute('aria-describedby')).toBe('dc-git-pr-title-err');
    expect(queryEl(fixture, 'git-pr-title-error').textContent).toContain('Enter a title');

    // Fill title, set head == base -> shows same-branch error and blocks submit
    titleInput.value = 'Valid title';
    titleInput.dispatchEvent(new Event('input'));
    const headSelect = queryEl<HTMLSelectElement>(fixture, 'git-pr-head-branch');
    headSelect.value = 'main';
    headSelect.dispatchEvent(new Event('change'));
    await settle(fixture);

    queryEl<HTMLButtonElement>(fixture, 'git-pr-submit').click();
    await settle(fixture);

    expect(createSpy).not.toHaveBeenCalled();
    expect(headSelect.getAttribute('aria-invalid')).toBe('true');
    expect(headSelect.getAttribute('aria-describedby')).toBe('dc-git-pr-branch-err');
    expect(queryEl(fixture, 'git-pr-branches-error').textContent).toContain('must be different');
  });

  it('displays structured API errors in role="alert", warns on unhealthy accounts, and supports browser fallback button', async () => {
    const unhealthy: VcsAccount = { ...GITHUB_ACCOUNT, state: 'tokenInvalid' };
    const { fixture, backend, openedUrls, closedCount } = await mountDialog(
      makeContext({ accounts: [unhealthy] }),
    );

    expect(queryEl(fixture, 'git-pr-account-warning').textContent).toContain('Token expired');

    const secretToken = 'ghp_SuperSecretNeverShownInDom12345';
    vi.spyOn(backend, 'createHostingPullRequest').mockRejectedValueOnce(
      Object.assign(new Error('Validation failed'), {
        messageKey: 'errors.hosting.validationFailed',
        params: { detail: 'A pull request already exists for octocat:feat/pr-dialog.' },
      }),
    );

    queryEl<HTMLButtonElement>(fixture, 'git-pr-submit').click();
    await settle(fixture);

    const errBox = queryEl(fixture, 'git-pr-create-error');
    expect(errBox.getAttribute('role')).toBe('alert');
    expect(errBox.textContent).toContain('A pull request already exists');
    expect((fixture.nativeElement as HTMLElement).textContent).not.toContain(secretToken);

    // Clicking "Open on GitHub instead" opens compare URL and closes dialog
    queryEl<HTMLButtonElement>(fixture, 'git-pr-open-browser').click();
    expect(openedUrls).toEqual([
      'https://github.com/octocat/dev-commander/compare/feat/pr-dialog?expand=1',
    ]);
    expect(closedCount()).toBe(1);
  });

  it('GitSyncActionOps.createPullRequest opens In-IDE dialog when an account matches and falls back to browser when none matches', async () => {
    TestBed.configureTestingModule({});
    const i18n = TestBed.inject(I18nService);
    await i18n.setLocale('en');

    const syncRequest = signal<GitSyncDialogRequest | null>(null);
    const openExternalUrl = vi.fn(async () => undefined);
    const toastShow = vi.fn();
    const prepareHostingPullRequest =
      vi.fn<(repoPath: string) => Promise<HostingPullRequestContext | null>>();
    const buildRemoteWebUrl = vi.fn(async () => ({
      provider: 'gitHub' as const,
      remoteName: 'origin',
      repoUrl: 'https://github.com/octo/app',
      url: 'https://github.com/octo/app',
      upstreamBranch: 'feat/fallback',
    }));

    const wb = {
      gitBackend: {
        prepareHostingPullRequest,
        buildRemoteWebUrl,
      },
      openExternalUrl,
      toastService: { show: toastShow },
      lastRunMessage: signal(''),
    } as unknown as WorkbenchHost;

    const ops = new GitSyncActionOps(wb, i18n, syncRequest);
    const target = { root: '/repo', rel: '', isDir: true, path: '/repo', isGitRepo: true };

    // Case 1: Matching account exists -> opens In-IDE PR dialog, does NOT open browser
    const ctx = makeContext();
    prepareHostingPullRequest.mockResolvedValueOnce(ctx);
    await ops.createPullRequest(target);

    expect(syncRequest()).toEqual({
      kind: 'createPullRequest',
      repoPath: '/repo',
      prContext: ctx,
    });
    expect(openExternalUrl).not.toHaveBeenCalled();

    // Case 2: No matching connected account -> clean 033 fallback to system browser
    syncRequest.set(null);
    prepareHostingPullRequest.mockResolvedValueOnce(null);
    await ops.createPullRequest(target);

    expect(syncRequest()).toBeNull();
    expect(openExternalUrl).toHaveBeenCalledWith(
      'https://github.com/octo/app/compare/feat/fallback?expand=1',
    );

    // Case 3: Trusted Remote Workspace -> prepareHostingPullRequest denies local keyring access
    // with errors.restrictedMode, so createPullRequest cleanly falls back to buildRemoteWebUrl
    // (which enforces local Restricted Mode fail-closed while allowing remote browser links).
    openExternalUrl.mockClear();
    syncRequest.set(null);
    prepareHostingPullRequest.mockRejectedValueOnce(
      Object.assign(new Error('Local hosting accounts are unavailable in Remote Workspaces'), {
        messageKey: 'errors.restrictedMode',
      }),
    );
    await ops.createPullRequest(target);

    expect(syncRequest()).toBeNull();
    expect(openExternalUrl).toHaveBeenCalledWith(
      'https://github.com/octo/app/compare/feat/fallback?expand=1',
    );
  });
});
