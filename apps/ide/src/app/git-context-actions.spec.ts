import { InMemoryGitBackend } from '@dev-commander/git-browser/backend';
import { describe, expect, it } from 'vitest';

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
