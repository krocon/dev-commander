import type {
  GitHostingApi,
  RemoteRepositoryPage,
  RemoteRepositorySummary,
  VcsAccount,
  VcsHostingProvider,
} from './clone/git-hosting.api';

function hostingErr(
  messageKey: string,
  message: string,
  params?: Readonly<Record<string, string>>,
): Error {
  return Object.assign(new Error(message), {
    code: 'invalidInput',
    messageKey,
    params: params ?? {},
  });
}

function normalizeHost(provider: VcsHostingProvider, serverUrl: string | null): string {
  const raw = (serverUrl ?? '').trim();
  if (provider === 'github') {
    return 'github.com';
  }
  if (!raw) {
    if (provider === 'gitlab') {
      return 'gitlab.com';
    }
    throw hostingErr('errors.hosting.invalidServerUrl', 'Server URL is required');
  }
  if (
    /^http:\/\//i.test(raw) &&
    !/^http:\/\/(127\.0\.0\.1|localhost|\[::1\])(?::\d+)?(\/|$)/i.test(raw)
  ) {
    throw hostingErr('errors.hosting.invalidServerUrl', 'Server URL must use https://');
  }
  const withScheme = /^[a-z][a-z0-9+.-]*:\/\//i.test(raw) ? raw : `https://${raw}`;
  let parsed: URL;
  try {
    parsed = new URL(withScheme);
  } catch {
    throw hostingErr('errors.hosting.invalidServerUrl', 'Invalid server URL');
  }
  if (
    parsed.username ||
    parsed.password ||
    (parsed.protocol !== 'https:' && parsed.protocol !== 'http:')
  ) {
    throw hostingErr('errors.hosting.invalidServerUrl', 'Invalid server URL');
  }
  return parsed.host.toLowerCase();
}

function apiBaseFor(provider: VcsHostingProvider, host: string): string {
  if (provider === 'github') {
    return 'https://api.github.com';
  }
  if (provider === 'gitlab') {
    return `https://${host}/api/v4`;
  }
  return `https://${host}/api/v3`;
}

/**
 * Deterministic in-memory VCS Hosting Accounts simulation for the web preview (`pnpm start`) and
 * Vitest specs. NEVER used in the desktop app (where `TauriGitHostingBackend` calls Rust).
 */
export class InMemoryGitHostingBackend implements GitHostingApi {
  accounts: VcsAccount[] = [];
  cliAccounts: VcsAccount[] = [];
  readonly repositoriesByAccount = new Map<string, readonly RemoteRepositorySummary[]>();
  pageSize = 50;

  constructor() {
    this.seedDefaultDemoData();
  }

  /** Populates deterministic demo data for web preview; tests can clear/override freely. */
  private seedDefaultDemoData(): void {
    const ghDemo: VcsAccount = {
      id: 'github:github.com:demo-dev',
      provider: 'github',
      host: 'github.com',
      apiBaseUrl: 'https://api.github.com',
      username: 'demo-dev',
      displayName: 'Demo Developer',
      authSource: 'token',
      state: 'ok',
    };
    this.accounts = [ghDemo];
    this.cliAccounts = [
      {
        id: 'gitlab:gitlab.com:demo-gl',
        provider: 'gitlab',
        host: 'gitlab.com',
        apiBaseUrl: 'https://gitlab.com/api/v4',
        username: 'demo-gl',
        displayName: 'Demo GitLab',
        authSource: 'cli',
        state: 'ok',
      },
    ];
    this.repositoriesByAccount.set(ghDemo.id, [
      {
        id: 'demo-1',
        accountId: ghDemo.id,
        fullName: 'demo-dev/dev-commander',
        name: 'dev-commander',
        owner: 'demo-dev',
        description: 'Cross-platform IDE built with Tauri 2 and Angular 22',
        cloneUrlHttps: 'https://github.com/demo-dev/dev-commander.git',
        cloneUrlSsh: 'git@github.com:demo-dev/dev-commander.git',
        defaultBranch: 'main',
        isPrivate: false,
        isFork: false,
        isArchived: false,
        updatedAt: '2026-12-18T14:20:00Z',
      },
      {
        id: 'demo-2',
        accountId: ghDemo.id,
        fullName: 'demo-org/private-api',
        name: 'private-api',
        owner: 'demo-org',
        description: 'Internal API service',
        cloneUrlHttps: 'https://github.com/demo-org/private-api.git',
        cloneUrlSsh: 'git@github.com:demo-org/private-api.git',
        defaultBranch: 'main',
        isPrivate: true,
        isFork: false,
        isArchived: false,
        updatedAt: '2026-12-17T09:10:00Z',
      },
    ]);
  }

  listHostingAccounts(): Promise<readonly VcsAccount[]> {
    return Promise.resolve([...this.accounts]);
  }

  discoverCliHostingAccounts(): Promise<readonly VcsAccount[]> {
    return Promise.resolve([...this.cliAccounts]);
  }

  addTokenHostingAccount(
    provider: VcsHostingProvider,
    serverUrl: string | null,
    token: string,
  ): Promise<VcsAccount> {
    const trimmed = token.trim();
    if (!trimmed) {
      return Promise.reject(hostingErr('errors.hosting.unauthorized', 'Token is required'));
    }
    if (trimmed === 'invalid-token') {
      return Promise.reject(hostingErr('errors.hosting.unauthorized', 'Token rejected'));
    }
    let host: string;
    try {
      host = normalizeHost(provider, serverUrl);
    } catch (err) {
      return Promise.reject(err);
    }
    const username = provider === 'gitlab' ? 'gl-user' : 'token-user';
    const id = `${provider}:${host}:${username}`;
    const account: VcsAccount = {
      id,
      provider,
      host,
      apiBaseUrl: apiBaseFor(provider, host),
      username,
      displayName: 'Connected User',
      authSource: 'token',
      state: 'ok',
    };
    this.accounts = [...this.accounts.filter((a) => a.id !== id), account];
    if (!this.repositoriesByAccount.has(id)) {
      this.repositoriesByAccount.set(id, [
        {
          id: `${id}-repo-1`,
          accountId: id,
          fullName: `${username}/sample-project`,
          name: 'sample-project',
          owner: username,
          description: `Repository on ${host}`,
          cloneUrlHttps: `https://${host}/${username}/sample-project.git`,
          cloneUrlSsh: `git@${host}:${username}/sample-project.git`,
          defaultBranch: 'main',
          isPrivate: true,
          isFork: false,
          isArchived: false,
          updatedAt: '2026-12-19T10:00:00Z',
        },
      ]);
    }
    return Promise.resolve(account);
  }

  addCliHostingAccount(
    provider: VcsHostingProvider,
    host: string,
    username: string,
  ): Promise<VcsAccount> {
    const found = this.cliAccounts.find(
      (a) => a.provider === provider && a.host === host && a.username === username,
    );
    const id = `${provider}:${host}:${username}`;
    const account: VcsAccount = found ?? {
      id,
      provider,
      host,
      apiBaseUrl: apiBaseFor(provider, host),
      username,
      displayName: null,
      authSource: 'cli',
      state: 'ok',
    };
    this.accounts = [...this.accounts.filter((a) => a.id !== account.id), account];
    return Promise.resolve(account);
  }

  removeHostingAccount(accountId: string): Promise<void> {
    this.accounts = this.accounts.filter((a) => a.id !== accountId);
    return Promise.resolve();
  }

  revalidateHostingAccount(accountId: string): Promise<VcsAccount> {
    const idx = this.accounts.findIndex((a) => a.id === accountId);
    if (idx < 0) {
      return Promise.reject(hostingErr('errors.hosting.notFound', 'Account not found'));
    }
    const updated: VcsAccount = { ...this.accounts[idx], state: 'ok' };
    this.accounts = this.accounts.map((a, i) => (i === idx ? updated : a));
    return Promise.resolve(updated);
  }

  listHostingRepositories(
    accountId: string,
    query?: string | null,
    cursor?: string | null,
  ): Promise<RemoteRepositoryPage> {
    const account = this.accounts.find((a) => a.id === accountId);
    if (account?.host.toLowerCase().endsWith('.invalid')) {
      return Promise.reject(hostingErr('errors.hosting.network', 'Could not reach hosting server'));
    }
    const all = this.repositoriesByAccount.get(accountId) ?? [];
    const needle = (query ?? '').trim().toLowerCase();
    const filtered = needle
      ? all.filter(
          (r) =>
            r.fullName.toLowerCase().includes(needle) ||
            (r.description ?? '').toLowerCase().includes(needle),
        )
      : all;
    const pageNum = Math.max(1, Number(cursor ?? '1') || 1);
    const start = (pageNum - 1) * this.pageSize;
    const items = filtered.slice(start, start + this.pageSize);
    const nextCursor = start + this.pageSize < filtered.length ? String(pageNum + 1) : null;
    return Promise.resolve({
      items,
      nextCursor,
      rateLimitResetAt: null,
    });
  }
}
