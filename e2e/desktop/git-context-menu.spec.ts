import { expect, test } from '@playwright/test';
import path from 'node:path';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import { TempFixtureWorkspace, createTempFixtureWorkspace } from './fixture-workspace';
import {
  MENU_HELPERS,
  clickGitEntry,
  openGitSubmenu,
  pickGitEntry,
  readGitSubmenu,
  waitForRowStatus,
} from './git-menu-driver';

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
      ]);
      expect(folderMenu.get('Add')).toBe(true);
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
});
