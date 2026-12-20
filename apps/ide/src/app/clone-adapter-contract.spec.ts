import { TauriGitBackend } from '@dev-commander/tauri-adapters/git';
import { RUST_IPC_CONTRACT_FIXTURES } from '@dev-commander/tauri-adapters/ipc-fixtures';
import type {
  HostingCreatedPullRequest,
  HostingPullRequestContext,
} from '@dev-commander/git-browser/backend';
import type {
  CloneProgressEvent,
  CloneTargetValidation,
  RemoteRepositoryPage,
  RemoteRepositorySummary,
  VcsAccount,
} from '@dev-commander/tauri-adapters/ipc-types';
import { afterEach, describe, expect, it, vi } from 'vitest';

describe('Prompts 034 & 035 - TauriGitBackend clone & hosting contract', () => {
  afterEach(() => {
    delete (globalThis as Record<string, unknown>)['__TAURI_INTERNALS__'];
  });

  it('calls every git_clone_* and git_hosting_* command with the argument names Rust expects', async () => {
    const invoked: { cmd: string; args: Record<string, unknown> }[] = [];
    let callbackId = 0;
    (globalThis as Record<string, unknown>)['__TAURI_INTERNALS__'] = {
      transformCallback: vi.fn(() => ++callbackId),
      invoke: vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
        invoked.push({ cmd, args });
        if (cmd === 'git_clone_start') return '/clones/repo';
        if (cmd === 'git_clone_cancel') return true;
        if (cmd === 'git_clone_authorize_parent') return false;
        if (cmd.endsWith('_parents') || cmd.endsWith('_history') || cmd.endsWith('_parent'))
          return [];
        if (cmd === 'git_clone_default_directory') return '/home/me/DevCommanderProjects';
        if (cmd === 'git_hosting_list_accounts' || cmd === 'git_hosting_discover_cli_accounts')
          return [];
        if (
          cmd === 'git_hosting_add_token_account' ||
          cmd === 'git_hosting_add_cli_account' ||
          cmd === 'git_hosting_revalidate_account'
        ) {
          return {
            id: 'github:github.com:octo',
            provider: 'github',
            host: 'github.com',
            apiBaseUrl: 'https://api.github.com',
            username: 'octo',
            authSource: 'token',
            state: 'ok',
          };
        }
        if (cmd === 'git_hosting_list_repositories') {
          return { items: [], nextCursor: null, rateLimitResetAt: null };
        }
        if (cmd === 'git_hosting_prepare_pull_request') {
          return null;
        }
        if (cmd === 'git_hosting_create_pull_request') {
          return {
            provider: 'github',
            number: 42,
            title: 'feat: pr',
            url: 'https://github.com/octo/repo/pull/42',
            headBranch: 'feat/pr',
            baseBranch: 'main',
            draft: true,
            repositoryPath: 'octo/repo',
          };
        }
        return null;
      }),
    };
    const git = new TauriGitBackend();
    expect(
      await git.startClone(
        {
          url: 'https://h/o/r.git',
          destination: '~/r',
          depth: 1,
          accountId: 'github:github.com:octo',
        },
        'c-1',
        () => undefined,
      ),
    ).toBe('/clones/repo');
    await git.startClone({ url: 'https://h/o/r.git', destination: '/x/r' }, 'c-2', () => undefined);
    expect(await git.cancelClone('c-1')).toBe(true);
    await git.validateCloneTarget({ url: 'u', baseDirectory: '/base' });
    await git.validateCloneTarget({ url: 'u', destination: '/typed' });
    expect(await git.defaultCloneDirectory()).toBe('/home/me/DevCommanderProjects');
    await git.pickCloneDirectory();
    await git.pickCloneDirectory('/start');
    expect(await git.authorizeCloneParent('/p')).toBe(false);
    await git.listCloneParents();
    await git.revokeCloneParent('/p');
    await git.cloneUrlHistory();
    await git.clearCloneUrlHistory();

    await git.listHostingAccounts();
    await git.discoverCliHostingAccounts();
    await git.addTokenHostingAccount('githubEnterprise', 'https://git.corp.example', 'ghp_x');
    await git.addCliHostingAccount('github', 'github.com', 'octo');
    await git.removeHostingAccount('github:github.com:octo');
    await git.revalidateHostingAccount('github:github.com:octo');
    await git.listHostingRepositories('github:github.com:octo', 'dev', '2');
    await git.prepareHostingPullRequest('/repo');
    await git.createHostingPullRequest({
      repoPath: '/repo',
      accountId: 'github:github.com:octo',
      remoteName: 'origin',
      title: 'feat: pr',
      description: 'body',
      headBranch: 'feat/pr',
      baseBranch: 'main',
      draft: true,
    });

    const [first, second, ...rest] = invoked;
    expect(first.cmd).toBe('git_clone_start');
    expect(first.args['options']).toEqual({
      url: 'https://h/o/r.git',
      destination: '~/r',
      depth: 1,
      accountId: 'github:github.com:octo',
    });
    expect(first.args['cloneId']).toBe('c-1');
    expect(first.args['onProgress']).toBeDefined();
    expect(second.args['options']).toEqual({
      url: 'https://h/o/r.git',
      destination: '/x/r',
      depth: null,
      accountId: null,
    });
    expect(rest.map((e) => [e.cmd, e.args])).toEqual([
      ['git_clone_cancel', { cloneId: 'c-1' }],
      ['git_clone_validate_target', { url: 'u', destination: null, baseDirectory: '/base' }],
      ['git_clone_validate_target', { url: 'u', destination: '/typed', baseDirectory: null }],
      ['git_clone_default_directory', {}],
      ['git_clone_pick_directory', { defaultPath: null }],
      ['git_clone_pick_directory', { defaultPath: '/start' }],
      ['git_clone_authorize_parent', { parent: '/p' }],
      ['git_clone_list_parents', {}],
      ['git_clone_revoke_parent', { parent: '/p' }],
      ['git_clone_url_history', {}],
      ['git_clone_clear_url_history', {}],
      ['git_hosting_list_accounts', {}],
      ['git_hosting_discover_cli_accounts', {}],
      [
        'git_hosting_add_token_account',
        { provider: 'githubEnterprise', serverUrl: 'https://git.corp.example', token: 'ghp_x' },
      ],
      ['git_hosting_add_cli_account', { provider: 'github', host: 'github.com', username: 'octo' }],
      ['git_hosting_remove_account', { accountId: 'github:github.com:octo' }],
      ['git_hosting_revalidate_account', { accountId: 'github:github.com:octo' }],
      [
        'git_hosting_list_repositories',
        { accountId: 'github:github.com:octo', query: 'dev', cursor: '2' },
      ],
      ['git_hosting_prepare_pull_request', { repoPath: '/repo' }],
      [
        'git_hosting_create_pull_request',
        {
          request: {
            repoPath: '/repo',
            accountId: 'github:github.com:octo',
            remoteName: 'origin',
            title: 'feat: pr',
            description: 'body',
            headBranch: 'feat/pr',
            baseBranch: 'main',
            draft: true,
          },
        },
      ],
    ]);
    // The pre-034 command is gone.
    expect(invoked.some((e) => e.cmd === 'git_clone')).toBe(false);
    expect('cloneRepo' in git).toBe(false);
  });

  it('generated IPC response types for hosting & clone contain NO token/password/secret fields', () => {
    type ForbiddenSecretKey =
      'token' | 'accessToken' | 'refreshToken' | 'password' | 'secret' | 'apiKey' | 'authHeader';
    type AssertNoSecretField<T> = Extract<keyof T, ForbiddenSecretKey> extends never ? true : never;

    const checks: readonly [
      AssertNoSecretField<VcsAccount>,
      AssertNoSecretField<RemoteRepositorySummary>,
      AssertNoSecretField<RemoteRepositoryPage>,
      AssertNoSecretField<HostingPullRequestContext>,
      AssertNoSecretField<HostingCreatedPullRequest>,
      AssertNoSecretField<CloneTargetValidation>,
      AssertNoSecretField<CloneProgressEvent>,
    ] = [true, true, true, true, true, true, true];
    expect(checks).toEqual([true, true, true, true, true, true, true]);

    const serialized = JSON.stringify(RUST_IPC_CONTRACT_FIXTURES.gitHosting);
    expect(serialized).not.toMatch(/"(token|password|secret|apiKey|accessToken|authHeader)"\s*:/i);
  });
});
