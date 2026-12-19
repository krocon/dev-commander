import { ComponentFixture, TestBed } from '@angular/core/testing';
import {
  CloneRepositoryDialogComponent,
  HostingRepoBrowserComponent,
  accountServerUrlForLogin,
  extractServerOriginFromCloneUrl,
} from '@dev-commander/git-browser';
import { By } from '@angular/platform-browser';
import {
  CloneOptions,
  CloneProgressEvent,
  CloneTargetRequest,
  CloneTargetValidation,
  GIT_BACKEND_API,
  RemoteRepositoryPage,
  RemoteRepositorySummary,
  VcsAccount,
  VcsHostingProvider,
} from '@dev-commander/git-browser/backend';
import { afterEach, describe, expect, it, vi } from 'vitest';

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

async function settle(fixture: ComponentFixture<unknown>, rounds = 4): Promise<void> {
  for (let i = 0; i < rounds; i += 1) {
    fixture.detectChanges();
    await fixture.whenStable();
    await sleep(0);
  }
  fixture.detectChanges();
}

const q = <T extends HTMLElement = HTMLElement>(f: ComponentFixture<unknown>, id: string) =>
  (f.nativeElement as HTMLElement).querySelector<T>(`[data-testid="${id}"]`);

const qAll = <T extends HTMLElement = HTMLElement>(f: ComponentFixture<unknown>, id: string) =>
  Array.from((f.nativeElement as HTMLElement).querySelectorAll<T>(`[data-testid="${id}"]`));

function typeInput(input: HTMLInputElement, value: string): void {
  input.value = value;
  input.dispatchEvent(new Event('input'));
}

function repo(
  overrides: Partial<RemoteRepositorySummary> & { readonly id: string; readonly fullName: string },
): RemoteRepositorySummary {
  const [owner, name] = overrides.fullName.split('/');
  return {
    accountId: 'github:github.com:alice',
    owner: owner ?? 'alice',
    name: name ?? overrides.fullName,
    description: null,
    cloneUrlHttps: `https://github.com/${overrides.fullName}.git`,
    cloneUrlSsh: `git@github.com:${overrides.fullName}.git`,
    defaultBranch: 'main',
    isPrivate: false,
    isFork: false,
    isArchived: false,
    updatedAt: '2026-12-19T10:00:00Z',
    ...overrides,
  };
}

interface HostingFakeOpts {
  readonly accounts?: VcsAccount[];
  readonly cliAccounts?: VcsAccount[];
  readonly reposByAccount?: Record<string, RemoteRepositorySummary[]>;
  readonly restrictedBackend?: boolean;
}

function createHostingBackend(opts: HostingFakeOpts = {}) {
  let accounts = [...(opts.accounts ?? [])];
  const cliAccounts = [...(opts.cliAccounts ?? [])];
  const reposByAccount = new Map<string, RemoteRepositorySummary[]>(
    Object.entries(opts.reposByAccount ?? {}),
  );

  return {
    defaultCloneDirectory: vi.fn(async () => '/clones'),
    cloneUrlHistory: vi.fn(async () => [] as string[]),
    clearCloneUrlHistory: vi.fn(async () => undefined),
    pickCloneDirectory: vi.fn(async () => '/clones/picked'),
    authorizeCloneParent: vi.fn(async () => true),
    listCloneParents: vi.fn(async () => [] as string[]),
    revokeCloneParent: vi.fn(async () => [] as string[]),
    cancelClone: vi.fn(async () => true),
    startClone: vi.fn<
      (o: CloneOptions, id: string, p: (e: CloneProgressEvent) => void) => Promise<string>
    >(async (o) => o.destination),
    validateCloneTarget: vi.fn(async (req: CloneTargetRequest): Promise<CloneTargetValidation> => {
      const url = req.url.trim();
      const urlValid = /^(https?|ssh):\/\/.+|^[^@\s]+@[^:\s]+:.+/.test(url);
      const last = url
        .split(/[/:]/)
        .filter(Boolean)
        .pop()
        ?.replace(/\.git$/i, '');
      const destination = req.destination?.trim()
        ? req.destination.trim()
        : req.baseDirectory && last
          ? `${req.baseDirectory}/${last}`
          : null;
      return {
        urlValid,
        urlError: urlValid ? null : 'errors.clone.url.invalid',
        urlWarnings: [],
        destination,
        destinationState: destination ? 'free' : 'unchecked',
        destinationError: null,
        parentAuthorized: true,
        parentToAuthorize: destination ? destination.slice(0, destination.lastIndexOf('/')) : null,
        suggestedDirectoryName: last ?? null,
      };
    }),
    listHostingAccounts: vi.fn(async (): Promise<readonly VcsAccount[]> => {
      if (opts.restrictedBackend) {
        throw Object.assign(new Error('Restricted mode'), {
          code: 'permissionDenied',
          messageKey: 'errors.restrictedMode',
        });
      }
      return [...accounts];
    }),
    discoverCliHostingAccounts: vi.fn(async (): Promise<readonly VcsAccount[]> => [...cliAccounts]),
    addTokenHostingAccount: vi.fn(
      async (provider: VcsHostingProvider, serverUrl: string | null) => {
        const host =
          provider === 'github'
            ? 'github.com'
            : (serverUrl ?? 'https://gitlab.com').replace(/^https?:\/\//i, '').replace(/\/.*$/, '');
        const acc: VcsAccount = {
          id: `${provider}:${host}:new-user`,
          provider,
          host,
          apiBaseUrl: `https://${host}/api`,
          username: 'new-user',
          displayName: 'New User',
          authSource: 'token',
          state: 'ok',
        };
        accounts = [...accounts.filter((a) => a.id !== acc.id), acc];
        return acc;
      },
    ),
    addCliHostingAccount: vi.fn(
      async (provider: VcsHostingProvider, host: string, username: string) => {
        const acc: VcsAccount = {
          id: `${provider}:${host}:${username}`,
          provider,
          host,
          apiBaseUrl: `https://${host}/api`,
          username,
          displayName: null,
          authSource: 'cli',
          state: 'ok',
        };
        accounts = [...accounts.filter((a) => a.id !== acc.id), acc];
        return acc;
      },
    ),
    removeHostingAccount: vi.fn(async (accountId: string) => {
      accounts = accounts.filter((a) => a.id !== accountId);
    }),
    revalidateHostingAccount: vi.fn(async (accountId: string) => {
      const found = accounts.find((a) => a.id === accountId)!;
      return { ...found, state: 'ok' as const };
    }),
    listHostingRepositories: vi.fn(
      async (
        accountId: string,
        query?: string | null,
        cursor?: string | null,
      ): Promise<RemoteRepositoryPage> => {
        const list = reposByAccount.get(accountId) ?? [];
        const needle = (query ?? '').trim().toLowerCase();
        const filtered = needle
          ? list.filter((r) => r.fullName.toLowerCase().includes(needle))
          : list;
        if (cursor === '2') {
          return { items: filtered.slice(1), nextCursor: null, rateLimitResetAt: null };
        }
        if (filtered.length > 2) {
          return { items: filtered.slice(0, 1), nextCursor: '2', rateLimitResetAt: null };
        }
        return { items: filtered, nextCursor: null, rateLimitResetAt: null };
      },
    ),
  };
}

async function mountDialog(
  backend: ReturnType<typeof createHostingBackend>,
  inputs: {
    readonly defaultCloneProtocol?: 'https' | 'ssh';
    readonly restrictedMode?: boolean;
  } = {},
) {
  TestBed.configureTestingModule({
    imports: [CloneRepositoryDialogComponent],
    providers: [{ provide: GIT_BACKEND_API, useValue: backend }],
  });
  const fixture = TestBed.createComponent(CloneRepositoryDialogComponent);
  fixture.componentRef.setInput('open', true);
  if (inputs.defaultCloneProtocol) {
    fixture.componentRef.setInput('defaultCloneProtocol', inputs.defaultCloneProtocol);
  }
  if (inputs.restrictedMode !== undefined) {
    fixture.componentRef.setInput('restrictedMode', inputs.restrictedMode);
  }
  await settle(fixture);
  return fixture;
}

describe('Prompt 035 - Clone Repository Hosting Accounts & Repository Browser', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
    vi.restoreAllMocks();
  });

  it('renders all 4 sidebar sources, account subrows, warning alt text, No accounts, and vertical arrow nav', async () => {
    const accounts: VcsAccount[] = [
      {
        id: 'github:github.com:alice',
        provider: 'github',
        host: 'github.com',
        apiBaseUrl: 'https://api.github.com',
        username: 'alice',
        authSource: 'token',
        state: 'ok',
      },
      {
        id: 'githubEnterprise:git.corp.example:corp-bob',
        provider: 'githubEnterprise',
        host: 'git.corp.example',
        apiBaseUrl: 'https://git.corp.example/api/v3',
        username: 'corp-bob',
        authSource: 'cli',
        state: 'tokenInvalid',
      },
    ];
    const backend = createHostingBackend({
      accounts,
      reposByAccount: {
        'github:github.com:alice': [repo({ id: '1', fullName: 'alice/alpha' })],
        'githubEnterprise:git.corp.example:corp-bob': [
          repo({
            id: '2',
            accountId: 'githubEnterprise:git.corp.example:corp-bob',
            fullName: 'corp/portal',
            cloneUrlHttps: 'https://git.corp.example/corp/portal.git',
          }),
        ],
      },
    });
    const fixture = await mountDialog(backend);
    const root = fixture.nativeElement as HTMLElement;

    // 4 provider tabs + 2 account subrows = 6 valid tab buttons inside role="tablist"
    const tablist = root.querySelector('[role="tablist"]')!;
    const tabs = Array.from(tablist.querySelectorAll('[role="tab"]'));
    expect(tabs).toHaveLength(6);
    expect(Array.from(tablist.children).every((c) => c.getAttribute('role') === 'tab')).toBe(true);

    // GitLab has 0 accounts -> shows "No accounts"
    expect(q(fixture, 'clone-source-empty-gitlab')?.textContent?.trim()).toBe('No accounts');

    // Account subrows: github shows "alice", GHES shows "git.corp.example / corp-bob" + sr-only warning text
    const subrows = qAll(fixture, 'clone-account-subrow');
    expect(subrows).toHaveLength(2);
    expect(subrows[0].textContent).toContain('alice');
    expect(subrows[1].textContent).toContain('git.corp.example / corp-bob');
    expect(subrows[1].textContent).toContain('Token expired or invalid');

    // ArrowDown moves through sidebar tabs and retains focus on the sidebar tab even after timers flush!
    const urlTab = q<HTMLButtonElement>(fixture, 'clone-source-repositoryUrl')!;
    urlTab.focus();
    urlTab.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true }));
    await sleep(40);
    await settle(fixture);
    const ghTab = q<HTMLButtonElement>(fixture, 'clone-source-github')!;
    expect(ghTab.getAttribute('aria-selected')).toBe('true');
    expect(document.activeElement).toBe(ghTab);

    // Second ArrowDown moves to the alice account subrow and keeps focus there!
    ghTab.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true }));
    await sleep(40);
    await settle(fixture);
    const firstSubrow = qAll<HTMLButtonElement>(fixture, 'clone-account-subrow')[0];
    expect(firstSubrow.getAttribute('aria-selected')).toBe('true');
    expect(document.activeElement).toBe(firstSubrow);

    // ArrowUp moves back to GitHub tab, End to GitLab, Home back to Repository URL
    firstSubrow.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowUp', bubbles: true }));
    await sleep(40);
    await settle(fixture);
    expect(document.activeElement).toBe(ghTab);

    ghTab.dispatchEvent(new KeyboardEvent('keydown', { key: 'End', bubbles: true }));
    await sleep(40);
    await settle(fixture);
    expect(document.activeElement).toBe(q<HTMLButtonElement>(fixture, 'clone-source-gitlab'));

    document.activeElement!.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Home', bubbles: true }),
    );
    await sleep(40);
    await settle(fixture);
    expect(document.activeElement).toBe(urlTab);

    // Clicking a specific account subrow filters to that account and shows provider + host via shared manager
    subrows[1].click();
    await settle(fixture);
    expect(q(fixture, 'hosting-accounts-manager')).not.toBeNull();
    expect(q(fixture, 'hosting-active-account-label')?.textContent).toContain(
      'git.corp.example / corp-bob',
    );
    expect(q(fixture, 'hosting-account-provider')?.textContent?.trim()).toBe('GitHub Enterprise');
    expect(q(fixture, 'hosting-account-problem')).not.toBeNull();
  });

  it('login view shows CLI adoption only when discovered, clears token immediately on submit, and shows typed errors', async () => {
    const backend = createHostingBackend({ accounts: [], cliAccounts: [] });
    const openedUrls: string[] = [];
    const fixture = await mountDialog(backend);
    fixture.componentInstance.openExternalUrl.subscribe((u) => openedUrls.push(u));

    // Switch to GitLab (no accounts, no CLI accounts)
    q<HTMLButtonElement>(fixture, 'clone-source-gitlab')!.click();
    await settle(fixture);
    expect(q(fixture, 'hosting-cli-section')).toBeNull();
    const serverInput = q<HTMLInputElement>(fixture, 'hosting-server-input')!;
    expect(serverInput.value).toBe('https://gitlab.com');

    const tokenInput = q<HTMLInputElement>(fixture, 'hosting-token-input')!;
    expect(tokenInput.type).toBe('password');
    expect(tokenInput.getAttribute('autocomplete')).toBe('off');

    // Generate token link opens verified host URL
    q<HTMLButtonElement>(fixture, 'hosting-generate-token-link')!.click();
    expect(openedUrls[0]).toContain('https://gitlab.com/-/user_settings/personal_access_tokens');

    // Reject with SSO required error -> verify token was wiped BEFORE IPC resolved and error renders
    let rejectAdd!: (err: unknown) => void;
    backend.addTokenHostingAccount.mockImplementationOnce(
      () =>
        new Promise((_res, rej) => {
          rejectAdd = rej;
        }),
    );
    typeInput(tokenInput, 'glpat-super-secret-value');
    fixture.detectChanges();
    q<HTMLButtonElement>(fixture, 'hosting-login-submit')!.click();
    fixture.detectChanges();
    // Immediately cleared from DOM while request is still in-flight!
    expect(tokenInput.value).toBe('');

    rejectAdd(
      Object.assign(new Error('SSO required'), {
        messageKey: 'errors.hosting.ssoRequired',
        params: {},
      }),
    );
    await settle(fixture);
    expect(q(fixture, 'hosting-login-error')?.textContent).toContain('Single Sign-On');

    // Rate-limited error shows formatted reset time
    backend.addTokenHostingAccount.mockRejectedValueOnce(
      Object.assign(new Error('Rate limit'), {
        messageKey: 'errors.hosting.rateLimited',
        params: { resetAt: '1800000000' },
      }),
    );
    typeInput(tokenInput, 'glpat-second-try');
    fixture.detectChanges();
    q<HTMLButtonElement>(fixture, 'hosting-login-submit')!.click();
    await settle(fixture);
    expect(q(fixture, 'hosting-login-error')?.textContent).toContain('Rate limit reached');

    // Now test CLI discovery shown ONLY when CLI accounts exist
    TestBed.resetTestingModule();
    const cliBackend = createHostingBackend({
      accounts: [],
      cliAccounts: [
        {
          id: 'github:github.com:cli-octo',
          provider: 'github',
          host: 'github.com',
          apiBaseUrl: 'https://api.github.com',
          username: 'cli-octo',
          authSource: 'cli',
          state: 'ok',
        },
      ],
    });
    const cliFixture = await mountDialog(cliBackend);
    q<HTMLButtonElement>(cliFixture, 'clone-source-github')!.click();
    await settle(cliFixture);
    expect(q(cliFixture, 'hosting-cli-section')).not.toBeNull();
    expect(q(cliFixture, 'hosting-server-input')).toBeNull();
    q<HTMLButtonElement>(cliFixture, 'hosting-cli-adopt-btn')!.click();
    await settle(cliFixture);
    expect(cliBackend.addCliHostingAccount).toHaveBeenCalledWith(
      'github',
      'github.com',
      'cli-octo',
    );
    expect(q(cliFixture, 'hosting-repo-browser')).not.toBeNull();
  });

  it('repo list supports search discarding stale responses, pagination, badges, protocol toggle, preserved manual destination, and Enter clone', async () => {
    const acc: VcsAccount = {
      id: 'github:github.com:alice',
      provider: 'github',
      host: 'github.com',
      apiBaseUrl: 'https://api.github.com',
      username: 'alice',
      displayName: 'Alice Dev',
      authSource: 'token',
      state: 'ok',
    };
    const r1 = repo({
      id: '1',
      fullName: 'alice/web-app',
      description: 'Frontend app',
      isPrivate: true,
      isFork: true,
      isArchived: false,
    });
    const r2 = repo({
      id: '2',
      fullName: 'alice/archive-lib',
      description: 'Legacy lib',
      isPrivate: false,
      isArchived: true,
    });
    const r3 = repo({ id: '3', fullName: 'alice/extra-service' });
    const backend = createHostingBackend({
      accounts: [acc],
      reposByAccount: { [acc.id]: [r1, r2, r3] },
    });
    const fixture = await mountDialog(backend, { defaultCloneProtocol: 'ssh' });

    q<HTMLButtonElement>(fixture, 'clone-source-github')!.click();
    await settle(fixture);

    // Initialized from defaultCloneProtocol = 'ssh'
    expect(q(fixture, 'hosting-protocol-ssh')?.getAttribute('aria-pressed')).toBe('true');
    expect(fixture.componentInstance.state.url()).toBe('git@github.com:alice/web-app.git');
    expect(fixture.componentInstance.state.selectedAccountId()).toBeNull();
    // Initials avatar only, ZERO remote <img>
    expect((fixture.nativeElement as HTMLElement).querySelectorAll('img')).toHaveLength(0);

    // Switch to HTTPS updates URL & attaches accountId
    q<HTMLButtonElement>(fixture, 'hosting-protocol-https')!.click();
    await settle(fixture);
    expect(fixture.componentInstance.state.url()).toBe('https://github.com/alice/web-app.git');
    expect(fixture.componentInstance.state.selectedAccountId()).toBe(acc.id);
    expect(q<HTMLInputElement>(fixture, 'clone-destination-input')!.value).toBe('/clones/web-app');

    // Load More appends page 2
    expect(q(fixture, 'hosting-load-more')).not.toBeNull();
    q<HTMLButtonElement>(fixture, 'hosting-load-more')!.click();
    await settle(fixture);
    expect(backend.listHostingRepositories).toHaveBeenCalledWith(acc.id, null, '2');

    // Assert Private, Fork, and Archived badges in both the GuiExpert table model/renderer and DOM
    const browserCmp = fixture.debugElement.query(By.directive(HostingRepoBrowserComponent))
      .componentInstance as HostingRepoBrowserComponent;
    const bodyModel = browserCmp.tableModel().getBodyModel();
    expect(bodyModel.getRowCount()).toBe(3);
    expect(bodyModel.getValueAt(0, 1)).toBe('Private, Fork');
    expect(bodyModel.getValueAt(1, 1)).toBe('Archived');
    const statusRenderer = browserCmp.tableModel().getColumnDef(1)?.rendererMap?.body;
    expect(statusRenderer).toBeDefined();
    type RenderDomService = Parameters<NonNullable<typeof statusRenderer>['render']>[6];
    const stubDom = {} as RenderDomService;
    const cell0 = document.createElement('div');
    statusRenderer!.render(cell0, 0, 1, 'body', bodyModel, bodyModel.getValueAt(0, 1), stubDom);
    expect(
      Array.from(cell0.querySelectorAll('.dc-hosting-badge')).map((n) => n.textContent),
    ).toEqual(['Private', 'Fork']);
    const cell1 = document.createElement('div');
    statusRenderer!.render(cell1, 1, 1, 'body', bodyModel, bodyModel.getValueAt(1, 1), stubDom);
    expect(
      Array.from(cell1.querySelectorAll('.dc-hosting-badge')).map((n) => n.textContent),
    ).toEqual(['Archived']);
    // Live DOM badge strip for selected row (r1 has Private + Fork)
    expect(q(fixture, 'hosting-selected-repo-badges')?.textContent).toContain('Private');
    expect(q(fixture, 'hosting-selected-repo-badges')?.textContent).toContain('Fork');

    // Assert aria-live="polite" status region announces loaded repository count
    const liveRegion = q(fixture, 'hosting-repos-live')!;
    expect(liveRegion.getAttribute('aria-live')).toBe('polite');
    expect(liveRegion.getAttribute('aria-atomic')).toBe('true');
    expect(liveRegion.textContent).toContain('Loaded 3 repositories.');

    // Manually editing Clone into is preserved when selecting another repo!
    const destInput = q<HTMLInputElement>(fixture, 'clone-destination-input')!;
    typeInput(destInput, '/clones/custom-folder');
    await sleep(300);
    await settle(fixture);

    // ArrowDown, End, Home, PageDown, PageUp, ArrowUp keyboard navigation
    const browserEl = q(fixture, 'hosting-repo-browser')!;
    browserEl.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true }));
    await settle(fixture);
    expect(fixture.componentInstance.state.url()).toBe('https://github.com/alice/archive-lib.git');
    expect(q(fixture, 'hosting-selected-repo-badges')?.textContent).toContain('Archived');
    expect(destInput.value).toBe('/clones/custom-folder');

    browserEl.dispatchEvent(new KeyboardEvent('keydown', { key: 'End', bubbles: true }));
    await settle(fixture);
    expect(fixture.componentInstance.state.url()).toBe(
      'https://github.com/alice/extra-service.git',
    );

    browserEl.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowUp', bubbles: true }));
    await settle(fixture);
    expect(fixture.componentInstance.state.url()).toBe('https://github.com/alice/archive-lib.git');

    browserEl.dispatchEvent(new KeyboardEvent('keydown', { key: 'Home', bubbles: true }));
    await settle(fixture);
    expect(fixture.componentInstance.state.url()).toBe('https://github.com/alice/web-app.git');

    browserEl.dispatchEvent(new KeyboardEvent('keydown', { key: 'PageDown', bubbles: true }));
    await settle(fixture);
    expect(fixture.componentInstance.state.url()).toBe(
      'https://github.com/alice/extra-service.git',
    );

    browserEl.dispatchEvent(new KeyboardEvent('keydown', { key: 'PageUp', bubbles: true }));
    await settle(fixture);
    expect(fixture.componentInstance.state.url()).toBe('https://github.com/alice/web-app.git');

    // Out-of-order search: stale response for "old" resolves AFTER newer response for "archive"
    let resolveOld!: (p: RemoteRepositoryPage) => void;
    let resolveNew!: (p: RemoteRepositoryPage) => void;
    backend.listHostingRepositories
      .mockImplementationOnce(() => new Promise((r) => (resolveOld = r)))
      .mockImplementationOnce(() => new Promise((r) => (resolveNew = r)));

    const searchInput = q<HTMLInputElement>(fixture, 'hosting-repo-search')!;
    typeInput(searchInput, 'old');
    await sleep(280);
    typeInput(searchInput, 'archive');
    await sleep(280);

    resolveNew({ items: [r2], nextCursor: null, rateLimitResetAt: null });
    await settle(fixture);
    resolveOld({ items: [r1], nextCursor: null, rateLimitResetAt: null });
    await settle(fixture);
    // Newer response won; stale response was discarded and live region announces search match!
    expect(fixture.componentInstance.state.url()).toBe('https://github.com/alice/archive-lib.git');
    expect(q(fixture, 'hosting-repos-live')?.textContent).toContain(
      '1 repository matches "archive".',
    );

    // Pressing Enter in browser triggers clone with the accountId!
    browserEl.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    await settle(fixture);
    expect(backend.startClone).toHaveBeenCalledWith(
      expect.objectContaining({
        url: 'https://github.com/alice/archive-lib.git',
        destination: '/clones/custom-folder',
        accountId: acc.id,
      }),
      expect.any(String),
      expect.any(Function),
    );

    // Double-click on a repository row selects that row and triggers clone!
    fixture.componentInstance.state.phase.set('editing');
    backend.startClone.mockClear();
    await settle(fixture);
    q<HTMLButtonElement>(fixture, 'hosting-protocol-https')!.click();
    await settle(fixture);
    q<HTMLButtonElement>(fixture, 'hosting-load-more')!.click();
    await settle(fixture);
    const remountedBrowser = fixture.debugElement.query(By.directive(HostingRepoBrowserComponent))
      .componentInstance as HostingRepoBrowserComponent;
    remountedBrowser.grid.onMouseClicked({ areaIdent: 'body', rowIndex: 1, clickCount: 2 });
    await settle(fixture);
    expect(backend.startClone).toHaveBeenCalledWith(
      expect.objectContaining({
        url: 'https://github.com/alice/archive-lib.git',
        destination: '/clones/custom-folder',
        accountId: acc.id,
      }),
      expect.any(String),
      expect.any(Function),
    );
  });

  it('Repository URL matches HTTPS host to single/multiple accounts and offers Connect Account after AuthenticationFailed', async () => {
    const accounts: VcsAccount[] = [
      {
        id: 'github:github.com:alice',
        provider: 'github',
        host: 'github.com',
        apiBaseUrl: 'https://api.github.com',
        username: 'alice',
        authSource: 'token',
        state: 'ok',
      },
      {
        id: 'github:github.com:alice-work',
        provider: 'github',
        host: 'github.com',
        apiBaseUrl: 'https://api.github.com',
        username: 'alice-work',
        authSource: 'cli',
        state: 'ok',
      },
      {
        id: 'gitlab:gitlab.com:gl-alice',
        provider: 'gitlab',
        host: 'gitlab.com',
        apiBaseUrl: 'https://gitlab.com/api/v4',
        username: 'gl-alice',
        authSource: 'token',
        state: 'ok',
      },
    ];
    const backend = createHostingBackend({ accounts });
    const fixture = await mountDialog(backend);
    const urlInput = q<HTMLInputElement>(fixture, 'clone-url-input')!;

    // Single matching account (gitlab.com) -> "Clone as gl-alice"
    typeInput(urlInput, 'https://gitlab.com/team/app.git');
    await sleep(300);
    await settle(fixture);
    expect(q(fixture, 'clone-url-matched-account')?.textContent).toContain('Clone as gl-alice');
    expect(fixture.componentInstance.state.selectedAccountId()).toBe('gitlab:gitlab.com:gl-alice');

    // Multiple matching accounts (github.com) -> <select> dropdown
    typeInput(urlInput, 'https://github.com/org/repo.git');
    await sleep(300);
    await settle(fixture);
    const select = q<HTMLSelectElement>(fixture, 'clone-url-account-select')!;
    expect(select).not.toBeNull();
    select.value = 'github:github.com:alice-work';
    select.dispatchEvent(new Event('change'));
    await settle(fixture);
    expect(fixture.componentInstance.state.selectedAccountId()).toBe(
      'github:github.com:alice-work',
    );

    // Unmatched HTTPS host + AuthenticationFailed (authUsed=false) -> offers "Connect Account..."
    backend.startClone.mockRejectedValueOnce(
      Object.assign(new Error('Authentication failed'), {
        messageKey: 'errors.clone.authenticationFailed',
        params: {
          detail: 'could not read Username',
          authUsed: 'false',
          host: 'git.unknown.example',
        },
      }),
    );
    typeInput(urlInput, 'https://git.unknown.example/org/secret.git');
    await sleep(300);
    await settle(fixture);
    expect(q(fixture, 'clone-url-matched-account')).toBeNull();
    q<HTMLButtonElement>(fixture, 'clone-confirm')!.click();
    await settle(fixture);

    const connectBtn = q<HTMLButtonElement>(fixture, 'clone-error-connect-account')!;
    expect(connectBtn).not.toBeNull();
    connectBtn.click();
    await settle(fixture);
    // Switches to GitHub Enterprise login form prefilled with https://git.unknown.example
    expect(q(fixture, 'clone-source-githubEnterprise')?.getAttribute('aria-selected')).toBe('true');
    expect(q<HTMLInputElement>(fixture, 'hosting-server-input')?.value).toBe(
      'https://git.unknown.example',
    );
  });

  it('displays a clear Restricted Mode notice in hosting provider views without failing after clicks', async () => {
    const backend = createHostingBackend({ restrictedBackend: true });
    const fixture = await mountDialog(backend, { restrictedMode: true });

    q<HTMLButtonElement>(fixture, 'clone-source-github')!.click();
    await settle(fixture);

    expect(q(fixture, 'hosting-restricted-notice')).not.toBeNull();
    expect(q(fixture, 'hosting-login-form')).toBeNull();
    expect(q(fixture, 'hosting-repo-browser')).toBeNull();
    expect(q<HTMLButtonElement>(fixture, 'clone-confirm')!.disabled).toBe(true);
  });

  it('renders emptyRepos, emptySearch (even when server returns []), list error, rate-limit reset time, and aria-live announcements', async () => {
    const acc: VcsAccount = {
      id: 'github:github.com:alice',
      provider: 'github',
      host: 'github.com',
      apiBaseUrl: 'https://api.github.com',
      username: 'alice',
      authSource: 'token',
      state: 'ok',
    };
    const backend = createHostingBackend({
      accounts: [acc],
      reposByAccount: { [acc.id]: [] },
    });
    const fixture = await mountDialog(backend);

    q<HTMLButtonElement>(fixture, 'clone-source-github')!.click();
    await settle(fixture);

    // 1. Account has 0 repositories -> emptyRepos
    expect(q(fixture, 'hosting-repos-empty')?.textContent).toContain(
      'No repositories found for this account.',
    );
    expect(q(fixture, 'hosting-repos-live')?.textContent).toContain(
      'No repositories found for this account.',
    );

    // 2. Non-empty search query returning [] from server -> emptySearch (NOT emptyRepos!)
    const searchInput = q<HTMLInputElement>(fixture, 'hosting-repo-search')!;
    typeInput(searchInput, 'missing-repo');
    await sleep(280);
    await settle(fixture);
    expect(q(fixture, 'hosting-repos-empty')).toBeNull();
    expect(q(fixture, 'hosting-repos-empty-search')?.textContent).toContain(
      'No repositories match "missing-repo".',
    );
    expect(q(fixture, 'hosting-repos-live')?.textContent).toContain(
      'No repositories match "missing-repo".',
    );

    // 3. List error (unauthorized) -> shows error banner with Retry & Log In Again + announces error
    backend.listHostingRepositories.mockRejectedValueOnce(
      Object.assign(new Error('Unauthorized'), {
        messageKey: 'errors.hosting.unauthorized',
        params: {},
      }),
    );
    q<HTMLButtonElement>(fixture, 'hosting-refresh-btn')!.click();
    await settle(fixture);
    expect(q(fixture, 'hosting-repos-error')?.textContent).toContain('Authentication failed');
    expect(q(fixture, 'hosting-repos-retry')).not.toBeNull();
    expect(q(fixture, 'hosting-error-relogin')).not.toBeNull();
    expect(q(fixture, 'hosting-repos-live')?.textContent).toContain('Authentication failed');

    // 4. List rate-limited error -> displays formatted reset time
    backend.listHostingRepositories.mockRejectedValueOnce(
      Object.assign(new Error('Rate limited'), {
        messageKey: 'errors.hosting.rateLimited',
        params: { resetAt: '1800000000' },
      }),
    );
    q<HTMLButtonElement>(fixture, 'hosting-repos-retry')!.click();
    await settle(fixture);
    expect(q(fixture, 'hosting-repos-error')?.textContent).toContain(
      'Rate limit reached. Try again after',
    );
  });

  it('allows scheme-less hostnames in login form without HTML5 blocking and preserves scheme/base-path on relogin and connect-for-host', async () => {
    // Pure URL derivation unit assertions
    expect(
      accountServerUrlForLogin({
        id: 'gitlab:git.corp.example:u',
        provider: 'gitlab',
        host: 'git.corp.example',
        apiBaseUrl: 'https://git.corp.example/gitlab/api/v4',
        username: 'u',
        authSource: 'token',
        state: 'tokenInvalid',
      }),
    ).toBe('https://git.corp.example/gitlab');
    expect(
      accountServerUrlForLogin({
        id: 'githubEnterprise:127.0.0.1:45678:u',
        provider: 'githubEnterprise',
        host: '127.0.0.1:45678',
        apiBaseUrl: 'http://127.0.0.1:45678/api/v3',
        username: 'u',
        authSource: 'token',
        state: 'tokenInvalid',
      }),
    ).toBe('http://127.0.0.1:45678');
    expect(extractServerOriginFromCloneUrl('http://127.0.0.1:8080/org/repo.git')).toBe(
      'http://127.0.0.1:8080',
    );

    const ghesLoopback: VcsAccount = {
      id: 'githubEnterprise:127.0.0.1:45678:local-dev',
      provider: 'githubEnterprise',
      host: '127.0.0.1:45678',
      apiBaseUrl: 'http://127.0.0.1:45678/api/v3',
      username: 'local-dev',
      authSource: 'token',
      state: 'tokenInvalid',
    };
    const glBasePath: VcsAccount = {
      id: 'gitlab:git.corp.example:gl-dev',
      provider: 'gitlab',
      host: 'git.corp.example',
      apiBaseUrl: 'https://git.corp.example/gitlab/api/v4',
      username: 'gl-dev',
      authSource: 'token',
      state: 'tokenInvalid',
    };
    const backend = createHostingBackend({
      accounts: [ghesLoopback, glBasePath],
      reposByAccount: {
        [ghesLoopback.id]: [],
        [glBasePath.id]: [],
      },
    });
    const fixture = await mountDialog(backend);

    // 1. Re-login on loopback GHES preserves http://127.0.0.1:45678
    q<HTMLButtonElement>(fixture, 'clone-source-githubEnterprise')!.click();
    await settle(fixture);
    q<HTMLButtonElement>(fixture, 'hosting-relogin-btn')!.click();
    await settle(fixture);
    expect(q<HTMLInputElement>(fixture, 'hosting-server-input')?.value).toBe(
      'http://127.0.0.1:45678',
    );

    // 2. Re-login on self-hosted GitLab with base path preserves https://git.corp.example/gitlab
    q<HTMLButtonElement>(fixture, 'clone-source-gitlab')!.click();
    await settle(fixture);
    q<HTMLButtonElement>(fixture, 'hosting-relogin-btn')!.click();
    await settle(fixture);
    const serverInput = q<HTMLInputElement>(fixture, 'hosting-server-input')!;
    expect(serverInput.value).toBe('https://git.corp.example/gitlab');
    expect(serverInput.closest('form')?.hasAttribute('novalidate')).toBe(true);
    expect(serverInput.type).toBe('text');

    // 3. Scheme-less hostname submits cleanly via <form> without browser tooltip blocking
    typeInput(serverInput, 'gitlab.corp.example');
    typeInput(q<HTMLInputElement>(fixture, 'hosting-token-input')!, 'glpat-valid-scheme-less');
    fixture.detectChanges();
    q<HTMLButtonElement>(fixture, 'hosting-login-submit')!.click();
    await settle(fixture);
    expect(backend.addTokenHostingAccount).toHaveBeenCalledWith(
      'gitlab',
      'gitlab.corp.example',
      'glpat-valid-scheme-less',
    );

    // 4. Invalid server URL shows localized errors.hosting.invalidServerUrl alert
    backend.addTokenHostingAccount.mockRejectedValueOnce(
      Object.assign(new Error('Invalid server URL'), {
        messageKey: 'errors.hosting.invalidServerUrl',
        params: {},
      }),
    );
    q<HTMLButtonElement>(fixture, 'hosting-add-account-btn')!.click();
    await settle(fixture);
    typeInput(q<HTMLInputElement>(fixture, 'hosting-server-input')!, 'ftp://bad.example');
    typeInput(q<HTMLInputElement>(fixture, 'hosting-token-input')!, 'glpat-invalid-url');
    fixture.detectChanges();
    q<HTMLButtonElement>(fixture, 'hosting-login-submit')!.click();
    await settle(fixture);
    expect(q(fixture, 'hosting-login-error')?.textContent).toContain('Invalid server URL');

    // 5. Connect Account... after failed loopback http:// clone preserves http://127.0.0.1:8080
    q<HTMLButtonElement>(fixture, 'clone-source-repositoryUrl')!.click();
    await settle(fixture);
    backend.startClone.mockRejectedValueOnce(
      Object.assign(new Error('Auth failed'), {
        messageKey: 'errors.clone.authenticationFailed',
        params: { detail: '401', authUsed: 'false', host: '127.0.0.1:8080' },
      }),
    );
    typeInput(
      q<HTMLInputElement>(fixture, 'clone-url-input')!,
      'http://127.0.0.1:8080/org/app.git',
    );
    await sleep(300);
    await settle(fixture);
    q<HTMLButtonElement>(fixture, 'clone-confirm')!.click();
    await settle(fixture);
    q<HTMLButtonElement>(fixture, 'clone-error-connect-account')!.click();
    await settle(fixture);
    expect(q<HTMLInputElement>(fixture, 'hosting-server-input')?.value).toBe(
      'http://127.0.0.1:8080',
    );
  });
});
