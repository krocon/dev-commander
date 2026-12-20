import type {
  GitHostingApi,
  HostingCreatePullRequestRequest,
  HostingCreatedPullRequest,
  HostingPullRequestContext,
  RemoteRepositoryPage,
  VcsAccount,
  VcsHostingProvider,
} from '@dev-commander/git-browser/backend';
import { invokeCommand } from './ipc';

/** `git_hosting_*` commands (Prompt 035); base class of `TauriGitCloneBackend`. */
export class TauriGitHostingBackend implements GitHostingApi {
  listHostingAccounts(): Promise<readonly VcsAccount[]> {
    return invokeCommand<VcsAccount[]>('git_hosting_list_accounts');
  }

  discoverCliHostingAccounts(): Promise<readonly VcsAccount[]> {
    return invokeCommand<VcsAccount[]>('git_hosting_discover_cli_accounts');
  }

  addTokenHostingAccount(
    provider: VcsHostingProvider,
    serverUrl: string | null,
    token: string,
  ): Promise<VcsAccount> {
    return invokeCommand<VcsAccount>('git_hosting_add_token_account', {
      provider,
      serverUrl: serverUrl ?? null,
      token,
    });
  }

  addCliHostingAccount(
    provider: VcsHostingProvider,
    host: string,
    username: string,
  ): Promise<VcsAccount> {
    return invokeCommand<VcsAccount>('git_hosting_add_cli_account', {
      provider,
      host,
      username,
    });
  }

  removeHostingAccount(accountId: string): Promise<void> {
    return invokeCommand<void>('git_hosting_remove_account', { accountId });
  }

  revalidateHostingAccount(accountId: string): Promise<VcsAccount> {
    return invokeCommand<VcsAccount>('git_hosting_revalidate_account', { accountId });
  }

  listHostingRepositories(
    accountId: string,
    query?: string | null,
    cursor?: string | null,
  ): Promise<RemoteRepositoryPage> {
    return invokeCommand<RemoteRepositoryPage>('git_hosting_list_repositories', {
      accountId,
      query: query ?? null,
      cursor: cursor ?? null,
    });
  }

  prepareHostingPullRequest(repoPath: string): Promise<HostingPullRequestContext | null> {
    return invokeCommand<HostingPullRequestContext | null>('git_hosting_prepare_pull_request', {
      repoPath,
    });
  }

  createHostingPullRequest(
    request: HostingCreatePullRequestRequest,
  ): Promise<HostingCreatedPullRequest> {
    return invokeCommand<HostingCreatedPullRequest>('git_hosting_create_pull_request', {
      request,
    });
  }
}
