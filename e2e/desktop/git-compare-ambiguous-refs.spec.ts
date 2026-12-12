import { expect, test } from '@playwright/test';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import {
  TempFixtureWorkspace,
  createTempFixtureWorkspace,
  removeDirBestEffort,
} from './fixture-workspace';
import {
  COMPARE_HELPERS,
  CompareState,
  MENU_HELPERS,
  clickGridRow,
  gridRowTexts,
  pickGitEntry,
  pressInDialog,
  toastText,
  waitForCompare,
} from './git-menu-driver';

/**
 * Real Tauri Desktop E2E for `Compare with Branch or Tag...` with the refs of a real clone
 * (Prompt 032, review round 2, W1):
 *
 * - `refs/remotes/origin/HEAD` exists (every clone has it) and must not show up as a branch;
 * - a local branch and a tag are both named `feature`, so Git abbreviates them to
 *   `heads/feature` and `tags/feature`;
 * - `origin/feature` is a remote branch with yet another content.
 *
 * Each of the three must be comparable, for a file and for a folder, and show its own content.
 */

const REF_DIALOG = 'dc-git-branch-tag-picker-dialog';
const DIR_DIALOG = 'dc-git-directory-diff-dialog';

function git(cwd: string, args: string[]): string {
  return execFileSync('git', args, {
    cwd,
    encoding: 'utf8',
    env: {
      ...process.env,
      LC_ALL: 'C',
      GIT_TERMINAL_PROMPT: '0',
      GIT_AUTHOR_NAME: 'Dev Commander E2E',
      GIT_AUTHOR_EMAIL: 'e2e@dev-commander.local',
      GIT_COMMITTER_NAME: 'Dev Commander E2E',
      GIT_COMMITTER_EMAIL: 'e2e@dev-commander.local',
    },
  }).trim();
}

async function openRefPicker(app: DesktopAppSession, rowPath: string): Promise<void> {
  await pickGitEntry(app, rowPath, 'Compare with Branch or Tag...');
  await app.waitFor(
    `return !!document.querySelector(args.dialog + ' dialog[open] dc-data-grid [data-area="body"]');`,
    { dialog: REF_DIALOG },
    20_000,
  );
}

/** `[name, type]` of every row the picker shows. */
async function refRows(app: DesktopAppSession): Promise<string[]> {
  return (await gridRowTexts(app, REF_DIALOG)).map((row) => {
    const cells = row.split(' | ').map((cell) => cell.trim());
    return `${cells[0]} [${cells[2]}]`;
  });
}

/** Narrows the picker to one kind of ref, selects the row named `name` and confirms it. */
async function pickRef(
  app: DesktopAppSession,
  filter: 'local' | 'remote' | 'tag',
  name: string,
): Promise<void> {
  await app.evalAsync(
    `document.querySelector(args.dialog + ' [role="tab"][data-filter="' + args.filter + '"]').click();`,
    { dialog: REF_DIALOG, filter },
  );
  // The grid is rebuilt for the filter: wait until it only shows refs of that kind.
  const type = { local: 'Local branch', remote: 'Remote branch', tag: 'Tag' }[filter];
  await expect
    .poll(
      async () => {
        const rows = await refRows(app);
        return rows.length > 0 && rows.every((row) => row.endsWith(`[${type}]`));
      },
      { timeout: 10_000 },
    )
    .toBe(true);
  await clickGridRow(app, REF_DIALOG, name);
  await pressInDialog(app, 'git-ref-picker-search', 'Enter');
}

/**
 * Waits for the comparison labelled `leftLabel` whose left side contains `present` and none of
 * `absent`: the label alone is the same for the branch and the tag named `feature`.
 */
async function waitForLeftSide(
  app: DesktopAppSession,
  scopeSelector: string | null,
  leftLabel: string,
  present: string,
  absent: readonly string[],
): Promise<CompareState> {
  return app.waitFor<CompareState>(
    `
      ${COMPARE_HELPERS}
      const scope = args.scopeSelector ? document.querySelector(args.scopeSelector) : document;
      if (!scope) return false;
      const state = compareState(scope);
      if (!state || state.leftLabel !== args.leftLabel) return false;
      if (!state.left.includes(args.present)) return false;
      return args.absent.every((marker) => !state.left.includes(marker)) ? state : false;
    `,
    { scopeSelector, leftLabel, present, absent },
    20_000,
    250,
  );
}

test.describe('Real Desktop E2E: Compare with Branch or Tag on the refs of a real clone (Prompt 032)', () => {
  test('no origin/HEAD phantom row; a branch, a tag of the same name and a remote branch each show their own content', async () => {
    const origin: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-git-origin-');
    const cloneParent = fs.realpathSync.native(
      fs.mkdtempSync(path.join(os.tmpdir(), 'dc-e2e-git-clone-')),
    );
    const cloneDir = path.join(cloneParent, 'work');
    let app: DesktopAppSession | null = null;
    const srcPath = path.join(cloneDir, 'src');
    const mathPath = path.join(cloneDir, 'src', 'math.ts');
    try {
      // --- origin: `main` and a branch `feature` ----------------------------------------------
      const mathMain = origin.readFile('src/math.ts');
      origin.git(['checkout', '-q', '-b', 'feature']);
      origin.writeFile('src/math.ts', `${mathMain}export const REMOTE_FEATURE = true;\n`);
      origin.git(['commit', '-am', 'feat: remote feature work']);
      origin.git(['checkout', '-q', 'main']);

      // --- clone: tag `feature` on main, local branch `feature` with its own commit -----------
      git(cloneParent, ['clone', '-q', origin.rootDir, 'work']);
      for (const [key, value] of [
        ['user.name', 'Dev Commander E2E'],
        ['user.email', 'e2e@dev-commander.local'],
        ['commit.gpgsign', 'false'],
        ['core.autocrlf', 'false'],
      ]) {
        git(cloneDir, ['config', key, value]);
      }
      git(cloneDir, ['tag', 'feature']);
      git(cloneDir, ['checkout', '-q', '-b', 'feature']);
      fs.writeFileSync(mathPath, `${mathMain}export const LOCAL_BRANCH_FEATURE = true;\n`);
      git(cloneDir, ['commit', '-am', 'feat: local feature work']);
      git(cloneDir, ['checkout', '-q', 'main']);
      // An uncommitted local change on main.
      fs.writeFileSync(mathPath, `${mathMain}export const LOCAL_EDIT = true;\n`);

      // The refs as real Git reports them: the alias exists, the two `feature` refs are ambiguous.
      expect(git(cloneDir, ['symbolic-ref', 'refs/remotes/origin/HEAD'])).toBe(
        'refs/remotes/origin/main',
      );
      const shortNames = git(cloneDir, ['for-each-ref', '--format=%(refname:short)'])
        .split('\n')
        .sort();
      expect(shortNames).toContain('heads/feature');
      expect(shortNames).toContain('tags/feature');

      app = await launchDesktopApp({ workspaceRoot: cloneDir });
      await app.waitFor(
        `
          ${MENU_HELPERS}
          if (findRow(args.mathPath)) return true;
          const src = findRow(args.srcPath);
          if (src && src.getAttribute('aria-expanded') !== 'true') src.click();
          return false;
        `,
        { srcPath, mathPath },
        20_000,
        250,
      );

      // ===== 1. The picker lists the real refs, without a row for origin/HEAD =================
      await openRefPicker(app, mathPath);
      expect(await refRows(app)).toEqual([
        'feature [Local branch]',
        'main [Local branch]',
        'origin/feature [Remote branch]',
        'origin/main [Remote branch]',
        'feature [Tag]',
      ]);

      // ===== 2. File against the local branch `feature` =======================================
      await pickRef(app, 'local', 'feature');
      const branchDiff = await waitForLeftSide(
        app,
        null,
        'feature: math.ts',
        'LOCAL_BRANCH_FEATURE',
        ['REMOTE_FEATURE', 'LOCAL_EDIT'],
      );
      expect(branchDiff.right).toContain('LOCAL_EDIT');
      expect(branchDiff.right).not.toContain('LOCAL_BRANCH_FEATURE');

      // ===== 3. File against the remote branch `origin/feature` ===============================
      await openRefPicker(app, mathPath);
      await pickRef(app, 'remote', 'origin/feature');
      const remoteDiff = await waitForLeftSide(
        app,
        null,
        'origin/feature: math.ts',
        'REMOTE_FEATURE',
        ['LOCAL_BRANCH_FEATURE', 'LOCAL_EDIT'],
      );
      expect(remoteDiff.right).toContain('LOCAL_EDIT');

      // ===== 4. File against the tag `feature` (points at main) ===============================
      await openRefPicker(app, mathPath);
      await pickRef(app, 'tag', 'feature');
      const tagDiff = await waitForLeftSide(
        app,
        null,
        'feature: math.ts',
        'DC_FIXTURE_UNIQUE_MARKER',
        ['LOCAL_BRANCH_FEATURE', 'REMOTE_FEATURE', 'LOCAL_EDIT'],
      );
      expect(tagDiff.left.trim()).toBe(mathMain.trim());
      expect(tagDiff.right).toContain('LOCAL_EDIT');
      expect(await toastText(app)).not.toContain('unknown Git revision');
      expect(await toastText(app)).not.toContain('Could not compare');

      // ===== 5. Folder against the same refs ==================================================
      for (const [filter, name, label, present, absent] of [
        [
          'tag',
          'feature',
          'feature',
          'DC_FIXTURE_UNIQUE_MARKER',
          ['LOCAL_BRANCH_FEATURE', 'REMOTE_FEATURE'],
        ],
        ['local', 'feature', 'feature', 'LOCAL_BRANCH_FEATURE', ['REMOTE_FEATURE']],
        ['remote', 'origin/feature', 'origin/feature', 'REMOTE_FEATURE', ['LOCAL_BRANCH_FEATURE']],
      ] as const) {
        await openRefPicker(app, srcPath);
        await pickRef(app, filter, name);
        await app.waitFor(
          `return !!document.querySelector(args.dialog + ' dialog[open] dc-data-grid [data-area="body"]');`,
          { dialog: DIR_DIALOG },
          20_000,
        );
        expect(
          await app.evalAsync<string>(
            `return (document.querySelector('[data-testid="git-directory-diff-target"]')?.textContent || '').trim();`,
          ),
        ).toBe(`src/ compared with ${label}`);
        const rows = await gridRowTexts(app, DIR_DIALOG);
        expect(rows.map((row) => row.split(' | ').slice(0, 2).join(' | '))).toEqual([
          'M | src/math.ts',
        ]);
        await clickGridRow(app, DIR_DIALOG, 'src/math.ts');
        const preview = await waitForLeftSide(app, DIR_DIALOG, `${label}: math.ts`, present, [
          ...absent,
          'LOCAL_EDIT',
        ]);
        expect(preview.right).toContain('LOCAL_EDIT');
        await app.evalAsync(
          `document.querySelector('[data-testid="git-directory-diff-close"]').click();`,
        );
        await app.waitFor(
          `return !document.querySelector(args.dialog);`,
          { dialog: DIR_DIALOG },
          10_000,
        );
      }
      expect(await toastText(app)).not.toContain('unknown Git revision');

      // Nothing was changed in the clone.
      expect(git(cloneDir, ['rev-parse', '--abbrev-ref', 'HEAD'])).toBe('main');
      expect(git(cloneDir, ['status', '--porcelain'])).toBe('M src/math.ts');
    } finally {
      await app?.close();
      removeDirBestEffort(cloneParent);
      origin.cleanup();
    }
  });
});
