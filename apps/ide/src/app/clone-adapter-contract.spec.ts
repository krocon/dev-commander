import { TauriGitBackend } from '@dev-commander/tauri-adapters/git';
import { afterEach, describe, expect, it, vi } from 'vitest';

describe('Prompt 034 - TauriGitBackend clone contract', () => {
  afterEach(() => {
    delete (globalThis as Record<string, unknown>)['__TAURI_INTERNALS__'];
  });

  it('calls every git_clone_* command with the argument names Rust expects', async () => {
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
        return null;
      }),
    };
    const git = new TauriGitBackend();
    expect(
      await git.startClone(
        { url: 'https://h/o/r.git', destination: '~/r', depth: 1 },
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

    const [first, second, ...rest] = invoked;
    expect(first.cmd).toBe('git_clone_start');
    expect(first.args['options']).toEqual({
      url: 'https://h/o/r.git',
      destination: '~/r',
      depth: 1,
    });
    expect(first.args['cloneId']).toBe('c-1');
    expect(first.args['onProgress']).toBeDefined();
    expect((second.args['options'] as { depth: unknown }).depth).toBeNull();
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
    ]);
    // The pre-034 command is gone.
    expect(invoked.some((e) => e.cmd === 'git_clone')).toBe(false);
    expect('cloneRepo' in git).toBe(false);
  });
});
