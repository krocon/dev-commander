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
  MENU_HELPERS,
  READ_BUFFERS,
  clickGitEntry,
  clickGitHostingEntry,
  gitSyncMenuLabels,
  openGitSubmenu,
  pickGitEntry,
  readGitSubmenu,
  typeInEditor,
  waitForGitEntry,
  waitForRowStatus,
} from './git-menu-driver';

/** True when `cmd` is on PATH (Linux only; used to find a clipboard reader). */
function onPath(cmd: string): boolean {
  try {
    execFileSync('which', [cmd], { stdio: 'ignore' });
    return true;
  } catch {
    return false;
  }
}

/**
 * Reads the system clipboard with the platform's own tool, or `null` when none is available
 * (Linux without `xclip` / `wl-paste`; CI installs `xclip`). Errors read as an empty clipboard.
 */
function systemClipboardReader(): (() => string) | null {
  const reader = (cmd: string, args: string[]) => () => {
    try {
      const out = execFileSync(cmd, args, {
        encoding: 'utf8',
        timeout: 5_000,
        stdio: ['ignore', 'pipe', 'ignore'],
      });
      return out.replace(/\r?\n$/, '');
    } catch {
      return '';
    }
  };
  if (process.platform === 'darwin') return reader('pbpaste', []);
  if (process.platform === 'win32') {
    return reader('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', 'Get-Clipboard']);
  }
  if (process.env['WAYLAND_DISPLAY'] && onPath('wl-paste')) {
    return reader('wl-paste', ['--no-newline']);
  }
  if (process.env['DISPLAY'] && onPath('xclip')) {
    return reader('xclip', ['-selection', 'clipboard', '-o']);
  }
  return null;
}

/**
 * Real Tauri Desktop E2E for the shared `Git >` context menu (Prompt 031).
 *
 * Runs against the compiled `dev-commander-ide` binary with a real temporary Git repository:
 * real `git status`, real `git add`, real `git checkout`, real `git log`. No browser fakes.
 */

test.describe('Real Desktop E2E: Git context menu core actions (Prompt 031)', () => {
  test('Add, Show Diff, Rollback and Show History from the Project Explorer Git menu', async () => {
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-git-menu-');
    let app: DesktopAppSession | null = null;
    const sitePath = path.join(fixture.rootDir, 'site');
    const srcPath = path.join(fixture.rootDir, 'src');
    const mathPath = path.join(fixture.rootDir, 'src', 'math.ts');
    const mathOriginal = fixture.readFile('src/math.ts');
    const MARKER = '// git-menu-e2e-031-change';
    try {
      // A brand new, untracked folder next to the committed fixture files.
      fixture.writeFile('site/index.html', '<!doctype html>\n<title>site</title>\n');
      fixture.writeFile('site/css/app.css', 'body { margin: 0; }\n');
      expect(fixture.git(['status', '--porcelain', '-uall'])).toContain('?? site/index.html');

      app = await launchDesktopApp({ workspaceRoot: fixture.rootDir });

      // 1. The folder itself shows the untracked status (aggregated from its files).
      await waitForRowStatus(app, sitePath, 'untracked');

      // 2. Git > Add on the folder runs a real `git add`.
      await openGitSubmenu(app, sitePath);
      const folderMenu = await readGitSubmenu(app);
      expect([...folderMenu.keys()]).toEqual([
        'Commit Directory...',
        'Add',
        'Add to .gitignore',
        'Annotate with Git Blame',
        'Show Diff',
        'Compare with Revision...',
        'Compare with Branch or Tag...',
        'Show History',
        'Show Current Revision',
        'Rollback...',
        ...gitSyncMenuLabels(),
      ]);
      expect(folderMenu.get('Add')).toBe(true);
      // Prompt 033: no remote in this fixture, no stash; Clone and repository commands stay.
      expect(folderMenu.get('Push...')).toBe(false);
      expect(folderMenu.get('Fetch')).toBe(false);
      expect(folderMenu.get('Unstash Changes...')).toBe(false);
      expect(folderMenu.get('Stash Changes...')).toBe(true);
      expect(folderMenu.get('Merge...')).toBe(true);
      expect(folderMenu.get('Clone...')).toBe(true);
      expect(folderMenu.get('Annotate with Git Blame')).toBe(false);
      expect(folderMenu.get('Show History')).toBe(false);
      // An untracked folder has no revisions; another branch may still contain the path.
      expect(folderMenu.get('Compare with Revision...')).toBe(false);
      expect(folderMenu.get('Compare with Branch or Tag...')).toBe(true);
      expect(folderMenu.get('Show Current Revision')).toBe(false);
      await clickGitEntry(app, 'Add');

      await expect
        .poll(() => fixture.git(['status', '--porcelain', '-uall']), { timeout: 15_000 })
        .toContain('A  site/index.html');
      expect(fixture.git(['status', '--porcelain', '-uall'])).toContain('A  site/css/app.css');
      await waitForRowStatus(app, sitePath, 'added');
      await app.waitFor(
        `return (document.querySelector('dc-toast-host')?.textContent || '').includes('Added site/ to Git staging');`,
        {},
        10_000,
      );

      // 3. Open src/math.ts in the editor, change it on disk, Git > Show Diff shows HEAD vs local.
      await app.waitFor(
        `
          ${MENU_HELPERS}
          if (findRow(args.mathPath)) return true;
          const src = findRow(args.srcPath);
          if (src && src.getAttribute('aria-expanded') !== 'true') src.click();
          return false;
        `,
        { srcPath, mathPath },
        15_000,
        250,
      );
      await app.evalAsync(
        `
          ${MENU_HELPERS}
          const row = findRow(args.mathPath);
          row.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
          row.click();
        `,
        { mathPath },
      );
      const READ_MATH_BUFFER = `
        const buffers = await window.__TAURI_INTERNALS__.invoke('editor_list_buffers');
        const buf = buffers.find((b) => String(b.path || '').replace(/\\\\/g, '/').endsWith('src/math.ts'));
        const text = buf
          ? await window.__TAURI_INTERNALS__.invoke('editor_get_text', { bufferId: buf.id })
          : null;
      `;
      await app.waitFor(`${READ_MATH_BUFFER} return text !== null;`, {}, 15_000);

      fixture.writeFile('src/math.ts', `${mathOriginal}\n${MARKER}\n`);
      await waitForRowStatus(app, mathPath, 'modified');
      // The open, unmodified editor buffer follows the change on disk.
      await app.waitFor(
        `
          window.dispatchEvent(new Event('focus'));
          ${READ_MATH_BUFFER}
          return !!text && text.includes(args.marker);
        `,
        { marker: MARKER },
        20_000,
        250,
      );

      await pickGitEntry(app, mathPath, 'Show Diff');
      await app.waitFor(
        `
          const cmp = document.querySelector('dc-file-compare');
          return !!cmp && (cmp.textContent || '').includes(args.marker);
        `,
        { marker: MARKER },
        15_000,
      );

      // 4. Git > Rollback... asks first, then resets the file on disk and in the open editor.
      await pickGitEntry(app, mathPath, 'Rollback...');
      await app.waitFor(
        `
          const dialog = document.querySelector('dc-git-rollback-dialog dialog[open]');
          const box = dialog?.querySelector('input[type="checkbox"][data-path="src/math.ts"]');
          return !!box && box.checked === true;
        `,
        {},
        15_000,
      );
      const dialogState = await app.evalAsync<{ deleteUntracked: boolean; rows: string[] }>(
        `
          const dialog = document.querySelector('dc-git-rollback-dialog dialog[open]');
          return {
            deleteUntracked: dialog.querySelector('[data-testid="git-rollback-delete-untracked"]').checked,
            rows: Array.from(dialog.querySelectorAll('input[data-path]')).map((el) => el.getAttribute('data-path')),
          };
        `,
      );
      expect(dialogState.deleteUntracked).toBe(false);
      expect(dialogState.rows).toEqual(['src/math.ts']);
      // Nothing happened yet: the dialog only asks.
      expect(fixture.readFile('src/math.ts')).toContain(MARKER);

      await app.evalAsync(
        `document.querySelector('dc-git-rollback-dialog [data-testid="git-rollback-confirm"]').click();`,
      );
      await expect
        .poll(() => fixture.readFile('src/math.ts'), { timeout: 15_000 })
        .toBe(mathOriginal);
      await app.waitFor(
        `
          ${READ_MATH_BUFFER}
          return text !== null && !text.includes(args.marker);
        `,
        { marker: MARKER },
        15_000,
      );
      await app.waitFor(
        `return !document.querySelector('dc-git-rollback-dialog dialog[open]');`,
        {},
        10_000,
      );
      const afterRollback = fixture.git(['status', '--porcelain', '-uall']);
      expect(afterRollback).not.toContain('src/math.ts');
      // The staged folder from step 2 was not part of the rollback scope.
      expect(afterRollback).toContain('A  site/index.html');

      // 5. Commit the folder with real Git, then Git > Show History on the folder lists it.
      fixture.git(['commit', '-m', 'feat: add site folder for git menu e2e']);
      await app.waitFor(
        `
          ${MENU_HELPERS}
          window.dispatchEvent(new Event('focus'));
          const row = findRow(args.sitePath);
          return !!row && !row.classList.contains('dc-git-added');
        `,
        { sitePath },
        20_000,
        250,
      );
      await openGitSubmenu(app, sitePath);
      const committedMenu = await readGitSubmenu(app);
      expect(committedMenu.get('Show History')).toBe(true);
      expect(committedMenu.get('Add')).toBe(false);
      expect(committedMenu.get('Rollback...')).toBe(false);
      await clickGitEntry(app, 'Show History');
      await app.waitFor(
        `
          const tab = document.querySelector('dc-git-file-history-tab');
          return !!tab && (tab.textContent || '').includes('feat: add site folder for git menu e2e');
        `,
        {},
        20_000,
      );
      // The fixture's earlier commits never touched the folder, so they must not be listed.
      const historyText = await app.evalAsync<string>(
        `return document.querySelector('dc-git-file-history-tab')?.textContent || '';`,
      );
      expect(historyText).not.toContain('chore: initial fixture workspace');
    } finally {
      await app?.close();
      fixture.cleanup();
    }
  });

  /**
   * Prompt 033: the path from a new folder to the remote and back, against a real local bare
   * repository (`git init --bare`) as `origin` and a GitHub remote URL that is configuration
   * only (nothing talks to github.com). Push, Stash and Unstash go through their dialogs.
   */
  test('Add, Commit Directory, Push, Stash/Unstash, Rollback and GitHub links against a bare remote', async () => {
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-git-sync-');
    const bareDir = fs.realpathSync.native(
      fs.mkdtempSync(path.join(os.tmpdir(), 'dc-e2e-git-bare-')),
    );
    let app: DesktopAppSession | null = null;
    const gitBare = (args: string[]): string =>
      execFileSync('git', ['--git-dir', bareDir, ...args], {
        encoding: 'utf8',
        env: { ...process.env, LC_ALL: 'C' },
      }).trim();
    const sitePath = path.join(fixture.rootDir, 'site');
    const srcPath = path.join(fixture.rootDir, 'src');
    const mathPath = path.join(fixture.rootDir, 'src', 'math.ts');
    const mathOriginal = fixture.readFile('src/math.ts');
    const MARKER = '// git-menu-e2e-033-stash';
    const COMMIT = 'feat(site): add landing page from the Git menu';
    const GITHUB = 'https://github.com/dev-commander-e2e/sample-workspace';
    const openedFile = path.join(bareDir, 'opened-urls.txt');
    const openedUrls = (): string[] =>
      fs.existsSync(openedFile)
        ? fs.readFileSync(openedFile, 'utf8').split(/\r?\n/).filter(Boolean)
        : [];
    try {
      gitBare(['init', '--bare', '-q']);
      fixture.git(['remote', 'add', 'origin', bareDir]);
      fixture.git(['push', '-q', '-u', 'origin', 'main']);
      // Configuration only: never fetched or pushed in this test.
      fixture.git([
        'remote',
        'add',
        'github',
        'git@github.com:dev-commander-e2e/sample-workspace.git',
      ]);
      fixture.writeFile('site/index.html', '<!doctype html>\n<title>site 033</title>\n');

      // `open_external_url` runs for real (trust check, URL validation); the debug-only E2E
      // harness records the URL in this file instead of starting the system browser.
      app = await launchDesktopApp({
        workspaceRoot: fixture.rootDir,
        extraEnv: { DC_DESKTOP_E2E_OPENED_URLS_FILE: openedFile },
      });
      await waitForRowStatus(app, sitePath, 'untracked');

      // Copy Link writes natively in Rust (`clipboard_write_text`); WebView writes are recorded
      // only to prove that the WebView clipboard (rejected by WebKitGTK after an await) is unused.
      await app.evalAsync(`
        window.__dcE2eCopied = [];
        if (navigator.clipboard && navigator.clipboard.writeText) {
          const realWrite = navigator.clipboard.writeText.bind(navigator.clipboard);
          navigator.clipboard.writeText = (text) => {
            window.__dcE2eCopied.push(text);
            return realWrite(text);
          };
        }
      `);

      // ===== 1. Git > Add on the new folder ===================================================
      // The repository facts (remotes, hosting provider) arrive with the status refresh.
      await waitForGitEntry(app, sitePath, 'GitHub', true);
      await openGitSubmenu(app, sitePath);
      const siteMenu = await readGitSubmenu(app);
      expect([...siteMenu.keys()].slice(-14)).toEqual(gitSyncMenuLabels('GitHub'));
      expect(siteMenu.get('Push...')).toBe(true);
      expect(siteMenu.get('Pull...')).toBe(true);
      expect(siteMenu.get('Fetch')).toBe(true);
      expect(siteMenu.get('Stash Changes...')).toBe(true);
      expect(siteMenu.get('Unstash Changes...')).toBe(false);
      expect(siteMenu.get('Clone...')).toBe(true);
      await clickGitEntry(app, 'Add');
      await expect
        .poll(() => fixture.git(['status', '--porcelain', '-uall']), { timeout: 15_000 })
        .toContain('A  site/index.html');

      // ===== 2. Git > Commit Directory... commits the folder ==================================
      await pickGitEntry(app, sitePath, 'Commit Directory...');
      await app.waitFor(
        `
          const ta = document.querySelector('dc-git-browser .dc-gb-textarea');
          if (!ta) return false;
          ta.focus();
          ta.value = args.message;
          ta.dispatchEvent(new Event('input', { bubbles: true }));
          const commit = Array.from(document.querySelectorAll('dc-git-browser .dc-gb-inline-actions button'))
            .find((b) => (b.textContent || '').trim() === 'Commit');
          if (!commit || commit.disabled) return false;
          commit.click();
          return true;
        `,
        { message: COMMIT },
        20_000,
        250,
      );
      await expect
        .poll(() => fixture.git(['log', '-1', '--format=%s']), { timeout: 15_000 })
        .toBe(COMMIT);
      expect(fixture.git(['show', '--name-only', '--format=', 'HEAD'])).toBe('site/index.html');
      let headSha = fixture.git(['rev-parse', 'HEAD']);

      // ===== 3. Git > Push... shows the outgoing commit and pushes to the bare remote =========
      await pickGitEntry(app, sitePath, 'Push...');
      const outgoing = await app.waitFor<string[]>(
        `
          const rows = Array.from(document.querySelectorAll('dc-git-push-dialog [data-testid="git-push-commit"]'));
          const texts = rows.map((row) => (row.textContent || '').replace(/\\s+/g, ' ').trim());
          return texts.length > 0 ? texts : false;
        `,
        {},
        20_000,
      );
      expect(outgoing).toHaveLength(1);
      expect(outgoing[0]).toContain(COMMIT);
      expect(
        await app.evalAsync<string>(
          `return Array.from(document.querySelectorAll('[data-testid="git-push-route"] span')).map((el) => (el.textContent || '').trim()).join(' ');`,
        ),
      ).toBe('main origin : main');
      expect(gitBare(['log', '-1', '--format=%s', 'main'])).not.toBe(COMMIT);
      await app.evalAsync(
        `document.querySelector('dc-git-push-dialog [data-testid="git-push-confirm"]').click();`,
      );
      await expect
        .poll(() => gitBare(['log', '-1', '--format=%s', 'main']), { timeout: 20_000 })
        .toBe(COMMIT);
      await app.waitFor(
        `return !document.querySelector('dc-git-push-dialog') && (document.querySelector('dc-toast-host')?.textContent || '').includes('Pushed main -> origin/main');`,
        {},
        15_000,
      );

      // ===== 3b. Pull... with Merge reconciles divergent branches ===========================
      // A second clone pushes a commit; locally another commit: `main` and `origin/main`
      // diverge. Merge must work without any pull.* config (Git refuses an implicit strategy).
      /** Pushes one commit with `file` from a second, short-lived clone of the bare remote. */
      const pushFromOtherClone = (file: string, message: string): void => {
        const otherDir = path.join(bareDir, '..', `${path.basename(bareDir)}-other`);
        const env = {
          ...process.env,
          LC_ALL: 'C',
          GIT_AUTHOR_NAME: 'Other',
          GIT_AUTHOR_EMAIL: 'other@example.com',
          GIT_COMMITTER_NAME: 'Other',
          GIT_COMMITTER_EMAIL: 'other@example.com',
        };
        const other = (args: string[], cwd = otherDir): string =>
          execFileSync('git', args, { cwd, encoding: 'utf8', env }).trim();
        other(
          ['clone', '-q', '-b', 'main', '-c', 'core.autocrlf=false', bareDir, otherDir],
          path.dirname(otherDir),
        );
        try {
          fs.writeFileSync(path.join(otherDir, file), `${message}\n`);
          other(['add', file]);
          other(['-c', 'commit.gpgsign=false', 'commit', '-q', '-m', message]);
          other(['push', '-q', 'origin', 'HEAD:main']);
        } finally {
          removeDirBestEffort(otherDir);
        }
      };
      pushFromOtherClone('REMOTE.md', 'remote: other clone');
      fixture.writeFile('LOCAL.md', 'local only\n');
      fixture.git(['add', 'LOCAL.md']);
      fixture.git(['commit', '-q', '-m', 'local: diverging commit']);
      const localHead = fixture.git(['rev-parse', 'HEAD']);
      await waitForGitEntry(app, sitePath, 'Pull...', true);

      // First with a user config that makes the merge commit fail (commit.gpgsign=true, the
      // hardened Git has no GPG): Git stops with MERGE_HEAD and no conflict entry. The dialog
      // must say so and offer Abort (Checklist E24).
      fixture.git(['config', 'commit.gpgsign', 'true']);
      await pickGitEntry(app, sitePath, 'Pull...');
      await app.waitFor(
        `
          const ok = document.querySelector('dc-git-pull-dialog [data-testid="git-pull-confirm"]');
          const merge = document.querySelector('dc-git-pull-dialog [data-testid="git-pull-merge"]');
          if (!ok || ok.disabled || !merge || !merge.checked) return false;
          ok.click();
          return true;
        `,
        {},
        20_000,
      );
      const stoppedNote = await app.waitFor<string>(
        `return document.querySelector('dc-git-pull-dialog [data-testid="git-operation-note"]')?.textContent || false;`,
        {},
        20_000,
      );
      expect(stoppedNote).toContain('A merge is in progress');
      expect(fs.existsSync(path.join(fixture.rootDir, '.git', 'MERGE_HEAD'))).toBe(true);
      expect(
        await app.evalAsync<boolean>(
          `return document.querySelector('dc-git-pull-dialog [data-testid="git-pull-confirm"]').disabled;`,
        ),
      ).toBe(true);
      await app.evalAsync(
        `document.querySelector('dc-git-pull-dialog [data-testid="git-operation-abort"]').click();`,
      );
      // Abort asks first.
      await app.waitFor(
        `const yes = document.querySelector('dc-git-pull-dialog [data-testid="git-operation-abort-yes"]'); if (!yes) return false; yes.click(); return true;`,
        {},
        10_000,
      );
      await expect
        .poll(() => fs.existsSync(path.join(fixture.rootDir, '.git', 'MERGE_HEAD')), {
          timeout: 15_000,
        })
        .toBe(false);
      expect(fixture.git(['rev-parse', 'HEAD'])).toBe(localHead);
      expect(fixture.git(['status', '--porcelain'])).toBe('');
      await app.waitFor(
        `return !document.querySelector('dc-git-pull-dialog [data-testid="git-operation-note"]') && (document.querySelector('dc-git-pull-dialog')?.textContent || '').includes('The operation was aborted');`,
        {},
        10_000,
      );
      await app.evalAsync(
        `document.querySelector('dc-git-pull-dialog [data-testid="git-pull-cancel"]').click();`,
      );
      fixture.git(['config', 'commit.gpgsign', 'false']);

      await pickGitEntry(app, sitePath, 'Pull...');
      await app.waitFor(
        `
          const merge = document.querySelector('dc-git-pull-dialog [data-testid="git-pull-merge"]');
          const branch = document.querySelector('dc-git-pull-dialog [data-testid="git-pull-branch"]');
          const ok = document.querySelector('dc-git-pull-dialog [data-testid="git-pull-confirm"]');
          if (!merge || !merge.checked || !branch || branch.value !== 'main' || !ok || ok.disabled) return false;
          ok.click();
          return true;
        `,
        {},
        20_000,
      );
      await expect
        .poll(() => fixture.git(['log', '-1', '--format=%P']).split(' ').length, {
          timeout: 20_000,
        })
        .toBe(2);
      expect(fs.existsSync(path.join(fixture.rootDir, 'REMOTE.md'))).toBe(true);
      headSha = fixture.git(['rev-parse', 'HEAD']);
      await app.waitFor(
        `return !document.querySelector('dc-git-pull-dialog') && (document.querySelector('dc-toast-host')?.textContent || '').includes('Pulled origin/main');`,
        {},
        15_000,
      );

      // ===== 3c. Stash from the native menu with nothing to stash: an honest message ========
      expect(fixture.git(['status', '--porcelain'])).toBe('');
      await app.evalAsync(
        `await window.__TAURI_INTERNALS__.invoke('plugin:event|emit', { event: 'dc://menu-action', payload: 'git.stash' });`,
      );
      await app.waitFor(
        `return (document.querySelector('dc-toast-host')?.textContent || '').includes('No local changes to stash');`,
        {},
        15_000,
      );
      expect(
        await app.evalAsync<boolean>(`return !!document.querySelector('dc-git-stash-dialog');`),
      ).toBe(false);
      expect(fixture.git(['stash', 'list'])).toBe('');

      // ===== 3d. Update Project with an unsaved editor change keeps it (pull --rebase) ======
      // Before Prompt 033 this worked; the change is saved first and set aside by --autostash.
      pushFromOtherClone('REMOTE2.md', 'remote: second update');
      await app.waitFor(
        `
          ${MENU_HELPERS}
          if (findRow(args.appPath)) return true;
          const src = findRow(args.srcPath);
          if (src && src.getAttribute('aria-expanded') !== 'true') src.click();
          return false;
        `,
        { srcPath, appPath: path.join(fixture.rootDir, 'src', 'app.ts') },
        15_000,
        250,
      );
      await app.evalAsync(
        `
          ${MENU_HELPERS}
          const row = findRow(args.appPath);
          row.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
          row.click();
        `,
        { appPath: path.join(fixture.rootDir, 'src', 'app.ts') },
      );
      await app.waitFor(`${READ_BUFFERS} return !!bufferByPath('src/app.ts');`, {}, 15_000);
      const UNSAVED_033 = '// unsaved-before-update-033\n';
      await typeInEditor(app, UNSAVED_033);
      await app.waitFor(
        `${READ_BUFFERS} const b = bufferByPath('src/app.ts'); return !!b && b.dirty;`,
        {},
        15_000,
      );
      // A merge that Git stopped in (started outside the IDE) blocks Update Project; Abort
      // (with confirmation) must not save and discard the unsaved change of src/app.ts.
      fixture.git(['checkout', '-q', '-b', 'side']);
      fixture.writeFile('SIDE.md', 'side\n');
      fixture.git(['add', 'SIDE.md']);
      fixture.git(['commit', '-q', '-m', 'side']);
      fixture.git(['checkout', '-q', 'main']);
      fixture.git(['merge', '--no-ff', '--no-commit', 'side']);
      const appOnDisk = fixture.readFile('src/app.ts');
      await app.evalAsync(
        `await window.__TAURI_INTERNALS__.invoke('plugin:event|emit', { event: 'dc://menu-action', payload: 'git.updateProject' });`,
      );
      await app.waitFor(
        `return (document.querySelector('dc-git-operation-dialog [data-testid="git-operation-note"]')?.textContent || '').includes('A merge is in progress');`,
        {},
        15_000,
      );
      await app.evalAsync(
        `document.querySelector('dc-git-operation-dialog [data-testid="git-operation-abort"]').click();`,
      );
      await app.waitFor(
        `return (document.querySelector('dc-git-operation-dialog [data-testid="git-operation-confirm"]')?.textContent || '').includes('discarded');`,
        {},
        10_000,
      );
      await app.evalAsync(
        `document.querySelector('dc-git-operation-dialog [data-testid="git-operation-abort-yes"]').click();`,
      );
      await expect
        .poll(() => fs.existsSync(path.join(fixture.rootDir, '.git', 'MERGE_HEAD')), {
          timeout: 15_000,
        })
        .toBe(false);
      await app.waitFor(`return !document.querySelector('dc-git-operation-dialog');`, {}, 10_000);
      expect(fixture.readFile('src/app.ts')).toBe(appOnDisk);
      const keptBuffer = await app.evalAsync<{ dirty: boolean; text: string } | null>(
        `${READ_BUFFERS} return bufferByPath('src/app.ts') || null;`,
      );
      expect(keptBuffer?.dirty).toBe(true);
      expect(keptBuffer?.text).toContain('unsaved-before-update-033');
      fixture.git(['branch', '-q', '-D', 'side']);

      // Design 043: the dialog asks first; merge is preselected, rebase is chosen here.
      await app.evalAsync(
        `await window.__TAURI_INTERNALS__.invoke('plugin:event|emit', { event: 'dc://menu-action', payload: 'git.updateProject' });`,
      );
      await app.waitFor(
        `return document.querySelector('[data-testid="git-update-merge"]')?.checked === true;`,
        {},
        15_000,
      );
      await app.evalAsync(`document.querySelector('[data-testid="git-update-rebase"]').click();`);
      await app.evalAsync(`document.querySelector('[data-testid="git-update-confirm"]').click();`);
      await expect
        .poll(() => fs.existsSync(path.join(fixture.rootDir, 'REMOTE2.md')), { timeout: 20_000 })
        .toBe(true);
      await app.waitFor(
        `return (document.querySelector('dc-toast-host')?.textContent || '').includes('Project updated');`,
        {},
        15_000,
      );
      // The change is in the file (saved before the update, put back after it) and the editor.
      expect(fixture.readFile('src/app.ts')).toContain('unsaved-before-update-033');
      expect(fixture.git(['status', '--porcelain'])).toContain('src/app.ts');
      expect(fixture.git(['stash', 'list'])).toBe('');
      expect(fixture.git(['log', '-1', '--format=%s', 'HEAD'])).not.toBe('');
      const appBuffer = await app.waitFor<{ dirty: boolean; text: string }>(
        `${READ_BUFFERS} const b = bufferByPath('src/app.ts'); return b && b.text.includes('unsaved-before-update-033') ? b : false;`,
        {},
        15_000,
      );
      expect(appBuffer.dirty).toBe(false);

      // ===== 3e. Design 043: reset to the remote branch, open changes go to the stash ======
      const beforeReset = fixture.git(['rev-parse', 'HEAD']).trim();
      fixture.writeFile('LOCAL-ONLY.md', 'local\n');
      fixture.git(['add', 'LOCAL-ONLY.md']);
      fixture.git(['commit', '-q', '-m', 'feat: only local 043', '--', 'LOCAL-ONLY.md']);
      fixture.writeFile('UNTRACKED-043.md', 'untracked\n');
      await app.evalAsync(
        `await window.__TAURI_INTERNALS__.invoke('plugin:event|emit', { event: 'dc://menu-action', payload: 'git.updateProject' });`,
      );
      // The method chosen last is preselected.
      await app.waitFor(
        `return document.querySelector('[data-testid="git-update-rebase"]')?.checked === true;`,
        {},
        15_000,
      );
      await app.evalAsync(`document.querySelector('[data-testid="git-update-reset"]').click();`);
      await app.waitFor(
        `
          const text = document.querySelector('[data-testid="git-update-dialog"]')?.textContent || '';
          return ['feat: only local 043', 'src/app.ts', 'UNTRACKED-043.md'].every((t) => text.includes(t));
        `,
        {},
        20_000,
      );
      expect(fixture.git(['stash', 'list'])).toBe('');
      await app.evalAsync(
        `document.querySelector('[data-testid="git-update-reset-confirm"]').click();`,
      );
      await app.waitFor(
        `return (document.querySelector('dc-toast-host')?.textContent || '').includes('Branch reset to origin/main');`,
        {},
        20_000,
      );
      expect(fixture.git(['rev-parse', 'HEAD'])).toBe(fixture.git(['rev-parse', 'origin/main']));
      expect(fixture.git(['status', '--porcelain'])).toBe('');
      expect(fixture.git(['stash', 'list'])).toContain('Before resetting main to origin/main');
      // Back to the state the following steps build on.
      fixture.git(['reset', '-q', '--hard', beforeReset]);
      fixture.git(['stash', 'pop', '-q']);
      expect(fixture.readFile('src/app.ts')).toContain('unsaved-before-update-033');
      fs.rmSync(path.join(fixture.rootDir, 'UNTRACKED-043.md'));
      await app.waitFor(
        `${READ_BUFFERS} const b = bufferByPath('src/app.ts'); return !!b && b.text.includes('unsaved-before-update-033');`,
        {},
        15_000,
      );
      headSha = fixture.git(['rev-parse', 'HEAD']);

      // ===== 4. Change a file: Show Diff, Show Current Revision, Compare with Revision... ===
      await app.waitFor(
        `
          ${MENU_HELPERS}
          if (findRow(args.mathPath)) return true;
          const src = findRow(args.srcPath);
          if (src && src.getAttribute('aria-expanded') !== 'true') src.click();
          return false;
        `,
        { srcPath, mathPath },
        15_000,
        250,
      );
      fixture.writeFile('src/math.ts', `${mathOriginal}\n${MARKER}\n`);
      await waitForRowStatus(app, mathPath, 'modified');

      await pickGitEntry(app, mathPath, 'Show Diff');
      await app.waitFor(
        `const cmp = document.querySelector('dc-file-compare'); return !!cmp && (cmp.textContent || '').includes(args.marker);`,
        { marker: MARKER },
        15_000,
      );

      await pickGitEntry(app, mathPath, 'Show Current Revision');
      const revisionTitle = `math.ts (HEAD:${headSha.slice(0, 7)})`;
      const revisionText = await app.waitFor<string>(
        `${READ_BUFFERS} const b = bufferByTitle(args.title); return b && b.readOnly ? b.text : false;`,
        { title: revisionTitle },
        20_000,
      );
      expect(revisionText).toBe(mathOriginal);

      await pickGitEntry(app, mathPath, 'Compare with Revision...');
      await app.waitFor(
        `return !!document.querySelector('dc-git-revision-picker-dialog dialog[open] dc-data-grid [data-area="body"]');`,
        {},
        20_000,
      );
      await app.evalAsync(
        `document.querySelector('dc-git-revision-picker-dialog dialog[open]').dispatchEvent(new Event('cancel', { cancelable: true }));`,
      );
      await app.waitFor(
        `return !document.querySelector('dc-git-revision-picker-dialog');`,
        {},
        10_000,
      );

      // ===== 5. Git > Stash Changes... and Unstash Changes... (Pop) ===========================
      await pickGitEntry(app, mathPath, 'Stash Changes...');
      await app.waitFor(
        `
          const input = document.querySelector('dc-git-stash-dialog [data-testid="git-stash-message"]');
          if (!input) return false;
          input.value = 'e2e stash 033';
          input.dispatchEvent(new Event('input', { bubbles: true }));
          document.querySelector('dc-git-stash-dialog [data-testid="git-stash-confirm"]').click();
          return true;
        `,
        {},
        15_000,
      );
      await expect
        .poll(() => fixture.readFile('src/math.ts'), { timeout: 15_000 })
        .toBe(mathOriginal);
      expect(fixture.git(['stash', 'list'])).toContain('e2e stash 033');

      // Unstash becomes available once the stash count arrived in the menu facts.
      await waitForGitEntry(app, mathPath, 'Unstash Changes...', true);
      await openGitSubmenu(app, mathPath);
      await clickGitEntry(app, 'Unstash Changes...');
      const patch = await app.waitFor<string>(
        `
          const pre = document.querySelector('dc-git-unstash-dialog [data-testid="git-unstash-patch"]');
          return pre && (pre.textContent || '').includes(args.marker) ? pre.textContent : false;
        `,
        { marker: MARKER },
        15_000,
      );
      expect(patch).toContain('src/math.ts');
      await app.evalAsync(
        `document.querySelector('dc-git-unstash-dialog [data-testid="git-unstash-pop"]').click();`,
      );
      await expect
        .poll(() => fixture.readFile('src/math.ts'), { timeout: 15_000 })
        .toContain(MARKER);
      await expect.poll(() => fixture.git(['stash', 'list']), { timeout: 10_000 }).toBe('');

      // The dialog closes once Git and the editor reload are done; the row shows the change.
      await app.waitFor(
        `return !document.querySelector('dc-git-unstash-dialog') && (document.querySelector('dc-toast-host')?.textContent || '').includes('Popped stash@{0}');`,
        {},
        15_000,
      );
      await waitForRowStatus(app, mathPath, 'modified');

      // ===== 6. Git > Rollback... resets the file again =======================================
      await pickGitEntry(app, mathPath, 'Rollback...');
      // The dialog is a deferred block: Angular creates it one tick before it applies its
      // bindings. Until then the button exists and looks enabled, but the dialog has no files
      // yet and a click does nothing. Wait for the file row, as a user would see it.
      await app.waitFor(
        `
          const dlg = document.querySelector('dc-git-rollback-dialog');
          const btn = dlg?.querySelector('[data-testid="git-rollback-confirm"]');
          if (!btn || btn.disabled || !(dlg.textContent || '').includes('src/math.ts')) return false;
          btn.click();
          return true;
        `,
        {},
        15_000,
      );
      await expect
        .poll(() => fixture.readFile('src/math.ts'), { timeout: 15_000 })
        .toBe(mathOriginal);
      expect(fixture.git(['status', '--porcelain', '--', 'src/math.ts'])).toBe('');

      // ===== 7. Git > GitHub > Copy GitHub Link / Open on GitHub ==============================
      await openGitSubmenu(app, mathPath);
      const hostingEntries = await clickGitHostingEntry(app, 'GitHub', 'Copy GitHub Link');
      expect(hostingEntries).toEqual([
        'Open on GitHub',
        'Copy GitHub Link',
        'Create Pull Request...',
        'View Pull Requests',
        'Create Gist...',
      ]);
      const permalink = `${GITHUB}/blob/${headSha}/src/math.ts`;
      const copyToast = await app.waitFor<string>(
        `
          const text = document.querySelector('dc-toast-host')?.textContent || '';
          return text.includes('Link copied') || text.includes('Could not copy') ? text : false;
        `,
        {},
        10_000,
      );
      expect(copyToast).toContain('Link copied to the clipboard');
      expect(copyToast).toContain(permalink);
      expect(await app.evalAsync<string[]>('return window.__dcE2eCopied;')).toEqual([]);
      // The link really is on the system clipboard (read by the OS tool, outside the app).
      const readClipboard = systemClipboardReader();
      if (readClipboard) {
        await expect.poll(readClipboard, { timeout: 10_000 }).toBe(permalink);
      } else {
        test.info().annotations.push({
          type: 'skipped-check',
          description: 'No system clipboard reader (xclip / wl-paste) on this Linux host',
        });
      }

      await openGitSubmenu(app, mathPath);
      await clickGitHostingEntry(app, 'GitHub', 'Open on GitHub');
      await expect.poll(openedUrls, { timeout: 15_000 }).toHaveLength(1);
      // `origin` (a local path) is the upstream, so the GitHub link pins the pushed commit.
      expect(openedUrls()).toEqual([permalink]);
    } finally {
      await app?.close();
      fixture.cleanup();
      removeDirBestEffort(bareDir);
    }
  });
});
