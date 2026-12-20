/**
 * VCS Hosting Accounts & Repository Browser backend contract (Prompt 035).
 *
 * Mirrors `crates/dc-git/src/hosting/models.rs` and the `git_hosting_*` IPC commands.
 * Tokens NEVER cross back across IPC: `VcsAccount` holds only non-secret metadata.
 */

export type VcsHostingProvider = 'github' | 'githubEnterprise' | 'gitlab';

export type VcsAuthSource = 'cli' | 'token';

export type VcsAccountState = 'ok' | 'tokenInvalid' | 'cliUnavailable' | 'unreachable';

export type HostingFailureKind =
  | 'unauthorized'
  | 'insufficientScope'
  | 'ssoRequired'
  | 'rateLimited'
  | 'notFound'
  | 'validationFailed'
  | 'network'
  | 'invalidServerUrl'
  | 'other';

export interface VcsAccount {
  readonly id: string;
  readonly provider: VcsHostingProvider;
  readonly host: string;
  readonly apiBaseUrl: string;
  readonly username: string;
  readonly displayName?: string | null;
  readonly authSource: VcsAuthSource;
  readonly state: VcsAccountState;
}

export interface RemoteRepositorySummary {
  readonly id: string;
  readonly accountId: string;
  readonly fullName: string;
  readonly name: string;
  readonly owner: string;
  readonly description?: string | null;
  readonly cloneUrlHttps?: string | null;
  readonly cloneUrlSsh?: string | null;
  readonly defaultBranch?: string | null;
  readonly isPrivate: boolean;
  readonly isFork: boolean;
  readonly isArchived: boolean;
  readonly updatedAt?: string | null;
}

export interface RemoteRepositoryPage {
  readonly items: readonly RemoteRepositorySummary[];
  readonly nextCursor?: string | null;
  readonly rateLimitResetAt?: number | null;
}

export interface HostingPullRequestContext {
  readonly remoteName: string;
  readonly provider: VcsHostingProvider;
  readonly host: string;
  readonly repositoryPath: string;
  readonly repoWebUrl: string;
  readonly accounts: readonly VcsAccount[];
  readonly currentBranch?: string | null;
  readonly upstreamBranch?: string | null;
  readonly defaultBaseBranch?: string | null;
  readonly candidateBranches: readonly string[];
  readonly suggestedTitle?: string | null;
}

export interface HostingCreatePullRequestRequest {
  readonly repoPath: string;
  readonly accountId: string;
  readonly remoteName?: string | null;
  readonly title: string;
  readonly description: string;
  readonly headBranch: string;
  readonly baseBranch: string;
  readonly draft: boolean;
}

export interface HostingCreatedPullRequest {
  readonly provider: VcsHostingProvider;
  readonly number: number;
  readonly title: string;
  readonly url: string;
  readonly headBranch: string;
  readonly baseBranch: string;
  readonly draft: boolean;
  readonly repositoryPath: string;
}

export interface GitHostingApi {
  listHostingAccounts(): Promise<readonly VcsAccount[]>;
  discoverCliHostingAccounts(): Promise<readonly VcsAccount[]>;
  addTokenHostingAccount(
    provider: VcsHostingProvider,
    serverUrl: string | null,
    token: string,
  ): Promise<VcsAccount>;
  addCliHostingAccount(
    provider: VcsHostingProvider,
    host: string,
    username: string,
  ): Promise<VcsAccount>;
  removeHostingAccount(accountId: string): Promise<void>;
  revalidateHostingAccount(accountId: string): Promise<VcsAccount>;
  listHostingRepositories(
    accountId: string,
    query?: string | null,
    cursor?: string | null,
  ): Promise<RemoteRepositoryPage>;
  prepareHostingPullRequest?(repoPath: string): Promise<HostingPullRequestContext | null>;
  createHostingPullRequest?(
    request: HostingCreatePullRequestRequest,
  ): Promise<HostingCreatedPullRequest>;
}
