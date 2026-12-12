import { expect, test } from '@playwright/test';
import path from 'node:path';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import { TempFixtureWorkspace, createTempFixtureWorkspace } from './fixture-workspace';
import {
  MENU_HELPERS,
  READ_BUFFERS,
  clickGitEntry,
  gitSyncMenuLabels,
  clickGridRow,
  gridRowTexts,
  openGitSubmenu,
  openGitSubmenuOf,
  pickGitEntry,
  pressInDialog,
  readBuffers,
  readGitSubmenu,
  searchInDialog,
  tabTitles,
  toastText,
  typeInEditor,
  waitForCompare,
  waitForLeftSide,
  waitForRowStatus,
} from './git-menu-driver';

/**
 * Real Tauri Desktop E2E for `Git > Show Current Revision`, `Compare with Revision...` and
 * `Compare with Branch or Tag...` (Prompt 032).
 *
 * Runs against the compiled `dev-commander-ide` binary with a real temporary Git repository
 * (three commits on `main`, a `feature` branch, a tag): real `git show`, real `git log`, real
 * `git for-each-ref`, real `git diff <ref> -- <path>`. No browser fakes.
 */

test.describe('Real Desktop E2E: Git revisions, branches and current revision (Prompt 032)', () => {
  test('Show Current Revision, Compare with Revision and Compare with Branch or Tag on a file and a folder', async () => {
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-git-rev-');
    let app: DesktopAppSession | null = null;
    const srcPath = path.join(fixture.rootDir, 'src');
    const mathPath = path.join(fixture.rootDir, 'src', 'math.ts');
    const specPath = path.join(fixture.rootDir, 'src', 'math.spec.ts');
    const localOnlyPath = path.join(fixture.rootDir, 'src', 'local-only.ts');
    const UNSAVED = '// UNSAVED_032 ';
    try {
      // --- Real repository: 3 commits on main, a tag, and a `feature` branch -------------------
      const mathV1 = fixture.readFile('src/math.ts');
      const firstCommit = fixture.git(['rev-list', '--max-parents=0', 'HEAD']);
      fixture.git(['tag', 'v0.1']);
      const mathV2 = `${mathV1}\nexport const MAIN_REVISION = 2;\n`;
      fixture.writeFile('src/math.ts', mathV2);
      // A binary file (NUL bytes) that is the same on both branches.
      fixture.writeFile('src/logo.bin', 'PNG\u0000\u0001\u0000binary');
      fixture.git(['add', 'src/math.ts', 'src/logo.bin']);
      fixture.git(['commit', '-m', 'feat: math revision two']);

      fixture.git(['checkout', '-q', '-b', 'feature']);
      fixture.writeFile('src/math.ts', `${mathV2}export const FEATURE_ONLY = true;\n`);
      fixture.writeFile('src/feature-only.ts', 'export const onlyOnFeature = 1;\n');
      fixture.writeFile('src/app.ts', `${fixture.readFile('src/app.ts')}\n// feature-app-change\n`);
      fixture.writeFile(
        'py_tools/greeter.py',
        `${fixture.readFile('py_tools/greeter.py')}\n# feature-change-outside-src\n`,
      );
      fixture.git([
        'add',
        'src/math.ts',
        'src/feature-only.ts',
        'src/app.ts',
        'py_tools/greeter.py',
      ]);
      fixture.git(['commit', '-m', 'feat: feature branch work']);
      fixture.git(['checkout', '-q', 'main']);

      const headShort = fixture.git(['rev-parse', '--short', 'HEAD']);
      const firstShort = firstCommit.slice(0, 7);
      expect(fixture.git(['rev-list', '--count', 'HEAD'])).toBe('3');
      expect(fixture.git(['branch', '--format=%(refname:short)']).split('\n').sort()).toEqual([
        'feature',
        'main',
      ]);
      expect(fixture.readFile('src/math.ts')).toBe(mathV2);

      // An untracked file that exists on no branch.
      fixture.writeFile('src/local-only.ts', 'export const onlyLocal = true;\n');

      app = await launchDesktopApp({ workspaceRoot: fixture.rootDir });

      // Open src/math.ts in the editor.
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
      await app.evalAsync(
        `
          ${MENU_HELPERS}
          const row = findRow(args.mathPath);
          row.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
          row.click();
        `,
        { mathPath },
      );
      await app.waitFor(
        `${READ_BUFFERS} return !!bufferByPath('src/math.ts') && document.querySelector('dc-super-editor textarea.se-ime-capture');`,
        {},
        20_000,
      );

      // ===== 1. Show Current Revision =========================================================
      // Modify the file in the editor and leave the change unsaved.
      await typeInEditor(app, UNSAVED);
      await app.waitFor(
        `${READ_BUFFERS} const b = bufferByPath('src/math.ts'); return !!b && b.dirty && b.text.includes(args.marker);`,
        { marker: UNSAVED },
        15_000,
      );
      expect(fixture.readFile('src/math.ts')).toBe(mathV2);

      await openGitSubmenu(app, mathPath);
      const fileMenu = await readGitSubmenu(app);
      expect([...fileMenu.keys()]).toEqual([
        'Commit File...',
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
      expect(fileMenu.get('Compare with Revision...')).toBe(true);
      expect(fileMenu.get('Compare with Branch or Tag...')).toBe(true);
      expect(fileMenu.get('Show Current Revision')).toBe(true);
      await clickGitEntry(app, 'Show Current Revision');

      const revisionTitle = `math.ts (HEAD:${headShort})`;
      await app.waitFor(
        `${READ_BUFFERS} return !!bufferByTitle(args.title);`,
        { title: revisionTitle },
        20_000,
      );
      await expect.poll(() => tabTitles(app!), { timeout: 10_000 }).toContain(revisionTitle);
      let buffers = await readBuffers(app);
      const revisionTab = buffers.find((b) => b.title === revisionTitle);
      const localTab = buffers.find((b) =>
        (b.path ?? '').replace(/\\/g, '/').endsWith('src/math.ts'),
      );
      // The read-only tab shows the committed HEAD content, not the unsaved edit.
      expect(revisionTab?.text).toBe(fixture.git(['show', 'HEAD:src/math.ts']) + '\n');
      expect(revisionTab?.text).toBe(mathV2);
      expect(revisionTab?.text).not.toContain(UNSAVED);
      expect(revisionTab?.readOnly).toBe(true);
      expect(revisionTab?.dirty).toBe(false);
      expect(revisionTab?.path).toBeNull();
      expect(revisionTab?.language).toBe('typeScript');
      // The local file keeps its unsaved change; nothing was written to disk.
      expect(localTab?.dirty).toBe(true);
      expect(localTab?.text).toContain(UNSAVED);
      expect(fixture.readFile('src/math.ts')).toBe(mathV2);
      expect(fixture.git(['status', '--porcelain', '--', 'src/math.ts'])).toBe('');
      await app.waitFor(
        `return (document.querySelector('dc-super-editor')?.textContent || '').includes('Read-only view of src/math.ts at HEAD:' + args.short);`,
        { short: headShort },
        10_000,
      );

      // The revision tab is the active one and rejects typing.
      await typeInEditor(app, 'TYPED_INTO_REVISION');
      buffers = await readBuffers(app);
      expect(buffers.find((b) => b.title === revisionTitle)?.text).toBe(mathV2);
      expect(buffers.find((b) => b.title === revisionTitle)?.dirty).toBe(false);

      // Closing it needs no save prompt and leaves the local buffer alone.
      await app.evalAsync(
        `
          const close = Array.from(document.querySelectorAll('dc-super-editor .se-tab-close')).find(
            (el) => el.getAttribute('aria-label') === 'Close ' + args.title,
          );
          if (!close) throw new Error('close button of the revision tab missing');
          close.click();
        `,
        { title: revisionTitle },
      );
      await app.waitFor(
        `${READ_BUFFERS} return !bufferByTitle(args.title);`,
        { title: revisionTitle },
        15_000,
      );
      expect(
        await app.evalAsync<number>(`return document.querySelectorAll('dialog[open]').length;`),
      ).toBe(0);
      buffers = await readBuffers(app);
      expect(
        buffers.find((b) => (b.path ?? '').replace(/\\/g, '/').endsWith('src/math.ts'))?.text,
      ).toContain(UNSAVED);
      expect(fixture.readFile('src/math.ts')).toBe(mathV2);

      // While the edit is unsaved, a comparison shows the file on disk and says so.
      await pickGitEntry(app, mathPath, 'Compare with Branch or Tag...');
      await app.waitFor(
        `return !!document.querySelector('dc-git-branch-tag-picker-dialog dialog[open] dc-data-grid [data-area="body"]');`,
        {},
        20_000,
      );
      await searchInDialog(app, 'git-ref-picker-search', 'feat');
      await expect
        .poll(() => gridRowTexts(app!, 'dc-git-branch-tag-picker-dialog'), { timeout: 10_000 })
        .toHaveLength(1);
      await pressInDialog(app, 'git-ref-picker-search', 'Enter');
      const unsavedDiff = await waitForCompare(app, null, 'feature: math.ts', 'FEATURE_ONLY');
      expect(unsavedDiff.right).not.toContain(UNSAVED.trim());
      expect(unsavedDiff.right).toContain('MAIN_REVISION');
      await app.waitFor(
        `return (document.querySelector('dc-toast-host')?.textContent || '').includes('math.ts has unsaved changes. The comparison shows the saved file');`,
        {},
        10_000,
      );
      buffers = await readBuffers(app);
      expect(
        buffers.find((b) => (b.path ?? '').replace(/\\/g, '/').endsWith('src/math.ts'))?.dirty,
      ).toBe(true);
      expect(fixture.readFile('src/math.ts')).toBe(mathV2);

      // The preview of the directory diff says the same for the file with the unsaved edit.
      await pickGitEntry(app, srcPath, 'Compare with Branch or Tag...');
      await app.waitFor(
        `return !!document.querySelector('dc-git-branch-tag-picker-dialog dialog[open] dc-data-grid [data-area="body"]');`,
        {},
        20_000,
      );
      await searchInDialog(app, 'git-ref-picker-search', 'feat');
      await expect
        .poll(() => gridRowTexts(app!, 'dc-git-branch-tag-picker-dialog'), { timeout: 10_000 })
        .toHaveLength(1);
      await pressInDialog(app, 'git-ref-picker-search', 'Enter');
      await app.waitFor(
        `return !!document.querySelector('dc-git-directory-diff-dialog dialog[open] dc-data-grid [data-area="body"]');`,
        {},
        20_000,
      );
      await clickGridRow(app, 'dc-git-directory-diff-dialog', 'src/math.ts');
      await waitForCompare(app, 'dc-git-directory-diff-dialog', 'feature: math.ts', 'FEATURE_ONLY');
      await app.waitFor(
        `return (document.querySelector('[data-testid="git-directory-diff-unsaved"]')?.textContent || '').includes('math.ts has unsaved changes in the editor. The preview shows the saved file.');`,
        {},
        10_000,
      );
      // A file that is not open in the editor gets no such hint.
      await clickGridRow(app, 'dc-git-directory-diff-dialog', 'src/app.ts');
      await waitForCompare(
        app,
        'dc-git-directory-diff-dialog',
        'feature: app.ts',
        'feature-app-change',
      );
      expect(
        await app.evalAsync<boolean>(
          `return !!document.querySelector('[data-testid="git-directory-diff-unsaved"]');`,
        ),
      ).toBe(false);
      await app.evalAsync(
        `document.querySelector('[data-testid="git-directory-diff-close"]').click();`,
      );
      await app.waitFor(
        `return !document.querySelector('dc-git-directory-diff-dialog');`,
        {},
        10_000,
      );

      // Save the local edit so the following comparisons see it in the working tree.
      await app.evalAsync(
        `
          const select = Array.from(document.querySelectorAll('dc-super-editor .se-tab')).find(
            (el) => (el.querySelector('.se-tab-title')?.textContent || '').trim() === 'math.ts',
          );
          select?.querySelector('.se-tab-select')?.click();
        `,
      );
      await app.waitFor(
        `
          const ta = document.querySelector('dc-super-editor textarea.se-ime-capture');
          if (!ta) return false;
          const isMac = navigator.platform.toLowerCase().includes('mac');
          ta.focus();
          ta.dispatchEvent(new KeyboardEvent('keydown', { key: 's', code: 'KeyS', metaKey: isMac, ctrlKey: !isMac, bubbles: true, cancelable: true }));
          ${READ_BUFFERS}
          const b = bufferByPath('src/math.ts');
          return !!b && !b.dirty;
        `,
        {},
        20_000,
        500,
      );
      const mathLocal = fixture.readFile('src/math.ts');
      expect(mathLocal).toContain(UNSAVED);
      expect(mathLocal).toContain('MAIN_REVISION');
      await waitForRowStatus(app, mathPath, 'modified');

      // ===== 2. Compare with Revision... ======================================================
      await pickGitEntry(app, mathPath, 'Compare with Revision...');
      const REV_DIALOG = 'dc-git-revision-picker-dialog';
      await app.waitFor(
        `return !!document.querySelector(args.dialog + ' dialog[open] dc-data-grid [data-area="body"]');`,
        { dialog: REV_DIALOG },
        20_000,
      );
      // The real history of the file: both commits that touched it, newest first.
      const revisionRows = await gridRowTexts(app, REV_DIALOG);
      expect(revisionRows).toHaveLength(2);
      expect(revisionRows[0]).toContain(headShort.slice(0, 7));
      expect(revisionRows[0]).toContain('feat: math revision two');
      expect(revisionRows[1]).toContain(firstShort);
      expect(revisionRows[1]).toContain('chore: initial fixture workspace');
      expect(revisionRows.join('\n')).not.toContain('feat: add rust fixture crate');
      expect(
        await app.evalAsync<string>(
          `return (document.querySelector('[data-testid="git-revision-picker-count"]')?.textContent || '').trim();`,
        ),
      ).toBe('2 revisions');

      // The search field has the keyboard as soon as the dialog is open.
      expect(
        await app.evalAsync<string>(
          `return document.activeElement?.getAttribute('data-testid') || '';`,
        ),
      ).toBe('git-revision-picker-search');

      // Pick the first commit of the file with a double click on its row.
      await clickGridRow(app, REV_DIALOG, 'chore: initial fixture workspace', 2);
      const revisionDiff = await waitForLeftSide(
        app,
        null,
        `${firstShort}: math.ts`,
        'DC_FIXTURE_UNIQUE_MARKER',
        ['MAIN_REVISION', 'FEATURE_ONLY'],
      );
      expect(revisionDiff.rightLabel).toBe('Local: math.ts');
      // The local side is bound to the real file (editable and savable), the revision is not.
      expect(revisionDiff.rightPath.replace(/\\/g, '/')).toBe(mathPath.replace(/\\/g, '/'));
      expect(revisionDiff.leftPath).toBe('');
      expect(revisionDiff.left).toContain('DC_FIXTURE_UNIQUE_MARKER');
      expect(revisionDiff.left).not.toContain('MAIN_REVISION');
      expect(revisionDiff.left).not.toContain(UNSAVED.trim());
      expect(revisionDiff.right).toContain('MAIN_REVISION');
      expect(revisionDiff.right).toContain(UNSAVED.trim());
      await app.waitFor(
        `return !document.querySelector(args.dialog);`,
        { dialog: REV_DIALOG },
        10_000,
      );

      // ===== 3. Compare with Branch or Tag... on a file =======================================
      await pickGitEntry(app, mathPath, 'Compare with Branch or Tag...');
      const REF_DIALOG = 'dc-git-branch-tag-picker-dialog';
      await app.waitFor(
        `return !!document.querySelector(args.dialog + ' dialog[open] dc-data-grid [data-area="body"]');`,
        { dialog: REF_DIALOG },
        20_000,
      );
      const refRows = await gridRowTexts(app, REF_DIALOG);
      expect(refRows.length).toBe(3);
      expect(refRows[0]).toContain('feature');
      expect(refRows[0]).toContain('Local branch');
      expect(refRows[1]).toContain('main');
      expect(refRows[1]).toContain('HEAD');
      expect(refRows[2]).toContain('v0.1');
      expect(refRows[2]).toContain('Tag');
      expect(
        await app.evalAsync<string>(
          `return (document.querySelector('[data-testid="git-ref-picker-head"]')?.textContent || '').trim();`,
        ),
      ).toBe('Current branch: main');

      // The Tags tab narrows the list to the tag.
      await app.evalAsync(
        `document.querySelector(args.dialog + ' [role="tab"][data-filter="tag"]').click();`,
        { dialog: REF_DIALOG },
      );
      await expect.poll(() => gridRowTexts(app!, REF_DIALOG), { timeout: 10_000 }).toHaveLength(1);
      expect((await gridRowTexts(app, REF_DIALOG))[0]).toContain('v0.1');
      await app.evalAsync(
        `document.querySelector(args.dialog + ' [role="tab"][data-filter="all"]').click();`,
        { dialog: REF_DIALOG },
      );

      // Search for the branch and confirm it with Enter.
      await searchInDialog(app, 'git-ref-picker-search', 'feat');
      await expect.poll(() => gridRowTexts(app!, REF_DIALOG), { timeout: 10_000 }).toHaveLength(1);
      await pressInDialog(app, 'git-ref-picker-search', 'Enter');

      const branchDiff = await waitForCompare(app, null, 'feature: math.ts', 'FEATURE_ONLY');
      expect(branchDiff.rightLabel).toBe('Local: math.ts');
      expect(branchDiff.left).toContain('FEATURE_ONLY');
      expect(branchDiff.left).not.toContain(UNSAVED.trim());
      expect(branchDiff.right).not.toContain('FEATURE_ONLY');
      expect(branchDiff.right).toContain(UNSAVED.trim());
      expect(await toastText(app)).not.toContain('is identical in feature');

      // A file that is the same on the branch: the diff opens and says so.
      await pickGitEntry(app, specPath, 'Compare with Branch or Tag...');
      await app.waitFor(
        `return !!document.querySelector(args.dialog + ' dialog[open] dc-data-grid [data-area="body"]');`,
        { dialog: REF_DIALOG },
        20_000,
      );
      await clickGridRow(app, REF_DIALOG, 'feature', 2);
      const sameDiff = await waitForCompare(
        app,
        null,
        'feature: math.spec.ts',
        'fixture math suite',
      );
      expect(sameDiff.left).toBe(sameDiff.right);
      await app.waitFor(
        `return (document.querySelector('dc-toast-host')?.textContent || '').includes('math.spec.ts is identical in feature');`,
        {},
        10_000,
      );

      // A local file the branch does not have: empty left side and a hint.
      await waitForRowStatus(app, localOnlyPath, 'untracked');
      await pickGitEntry(app, localOnlyPath, 'Compare with Branch or Tag...');
      await app.waitFor(
        `return !!document.querySelector(args.dialog + ' dialog[open] dc-data-grid [data-area="body"]');`,
        { dialog: REF_DIALOG },
        20_000,
      );
      await clickGridRow(app, REF_DIALOG, 'feature', 2);
      const missingDiff = await waitForCompare(app, null, 'feature: local-only.ts', 'onlyLocal');
      expect(missingDiff.left.trim()).toBe('');
      expect(missingDiff.right).toContain('onlyLocal');
      await app.waitFor(
        `return (document.querySelector('dc-toast-host')?.textContent || '').includes('local-only.ts does not exist in feature');`,
        {},
        10_000,
      );

      // A binary file is reported as such; no garbled text reaches the compare panel.
      const logoPath = path.join(fixture.rootDir, 'src', 'logo.bin');
      await pickGitEntry(app, logoPath, 'Compare with Branch or Tag...');
      await app.waitFor(
        `return !!document.querySelector(args.dialog + ' dialog[open] dc-data-grid [data-area="body"]');`,
        { dialog: REF_DIALOG },
        20_000,
      );
      await clickGridRow(app, REF_DIALOG, 'feature', 2);
      await app.waitFor(
        `
          const text = document.querySelector('dc-toast-host')?.textContent || '';
          return text.includes('Could not compare logo.bin with feature') &&
            text.includes('logo.bin is a binary file and cannot be compared as text');
        `,
        {},
        15_000,
      );
      // The panel still shows the previous comparison.
      await waitForCompare(app, null, 'feature: local-only.ts', 'onlyLocal');

      // ===== 4. Compare with Branch or Tag... on a folder =====================================
      await pickGitEntry(app, srcPath, 'Compare with Branch or Tag...');
      await app.waitFor(
        `return !!document.querySelector(args.dialog + ' dialog[open] dc-data-grid [data-area="body"]');`,
        { dialog: REF_DIALOG },
        20_000,
      );
      await clickGridRow(app, REF_DIALOG, 'feature', 2);

      const DIR_DIALOG = 'dc-git-directory-diff-dialog';
      await app.waitFor(
        `return !!document.querySelector(args.dialog + ' dialog[open] dc-data-grid [data-area="body"]');`,
        { dialog: DIR_DIALOG },
        20_000,
      );
      expect(
        await app.evalAsync<string>(
          `return (document.querySelector('[data-testid="git-directory-diff-target"]')?.textContent || '').trim();`,
        ),
      ).toBe('src/ compared with feature');
      // Exactly what real Git reports for the folder, plus the untracked file.
      const gitNameStatus = fixture
        .git(['diff', '--name-status', 'feature', '--', 'src'])
        .split('\n')
        .map((line) => line.split('\t'))
        .map(([status, file]) => `${status} | ${file}`);
      expect(gitNameStatus).toEqual([
        'M | src/app.ts',
        'D | src/feature-only.ts',
        'M | src/math.ts',
      ]);
      const dirRows = await gridRowTexts(app, DIR_DIALOG);
      expect(dirRows.map((row) => row.split(' | ').slice(0, 2).join(' | '))).toEqual([
        'M | src/app.ts',
        'D | src/feature-only.ts',
        '? | src/local-only.ts',
        'M | src/math.ts',
      ]);
      // The change the branch made outside the folder is not part of the folder diff.
      expect(dirRows.join('\n')).not.toContain('greeter.py');
      expect(
        await app.evalAsync<string>(
          `return (document.querySelector('[data-testid="git-directory-diff-count"]')?.textContent || '').trim();`,
        ),
      ).toBe('4 files differ');

      // A click on a row loads its side-by-side diff inside the dialog.
      await clickGridRow(app, DIR_DIALOG, 'src/app.ts');
      const dirDiff = await waitForCompare(
        app,
        DIR_DIALOG,
        'feature: app.ts',
        'feature-app-change',
      );
      expect(dirDiff.rightLabel).toBe('Local: app.ts');
      expect(dirDiff.left).toContain('feature-app-change');
      expect(dirDiff.right).not.toContain('feature-app-change');
      expect(dirDiff.right).toContain('runFixtureApp');

      // "Open in Compare Panel" hands the file over and closes the dialog.
      await app.evalAsync(
        `document.querySelector('[data-testid="git-directory-diff-open"]').click();`,
      );
      await app.waitFor(
        `return !document.querySelector(args.dialog);`,
        { dialog: DIR_DIALOG },
        10_000,
      );
      const panelDiff = await waitForCompare(app, null, 'feature: app.ts', 'feature-app-change');
      expect(panelDiff.left).toContain('feature-app-change');
      expect(panelDiff.right).not.toContain('feature-app-change');
      expect(panelDiff.rightPath.replace(/\\/g, '/')).toBe(
        path.join(fixture.rootDir, 'src', 'app.ts').replace(/\\/g, '/'),
      );

      // ===== 5. Compare with Revision... on a folder ==========================================
      await pickGitEntry(app, srcPath, 'Compare with Revision...');
      await app.waitFor(
        `return !!document.querySelector(args.dialog + ' dialog[open] dc-data-grid [data-area="body"]');`,
        { dialog: REV_DIALOG },
        20_000,
      );
      // All three commits touched the folder.
      await expect.poll(() => gridRowTexts(app!, REV_DIALOG), { timeout: 10_000 }).toHaveLength(3);
      await pressInDialog(app, 'git-revision-picker-search', 'ArrowDown');
      await pressInDialog(app, 'git-revision-picker-search', 'ArrowDown');
      await pressInDialog(app, 'git-revision-picker-search', 'Enter');
      await app.waitFor(
        `return !!document.querySelector(args.dialog + ' dialog[open] dc-data-grid [data-area="body"]');`,
        { dialog: DIR_DIALOG },
        20_000,
      );
      expect(
        await app.evalAsync<string>(
          `return (document.querySelector('[data-testid="git-directory-diff-target"]')?.textContent || '').trim();`,
        ),
      ).toBe(`src/ compared with ${firstShort}`);
      const revDirRows = await gridRowTexts(app, DIR_DIALOG);
      // Since the first commit: the two Rust files were added, math.ts changed, one new file.
      expect(revDirRows.map((row) => row.split(' | ').slice(0, 2).join(' | '))).toEqual([
        'A | src/lib.rs',
        '? | src/local-only.ts',
        'A | src/logo.bin',
        'M | src/math.ts',
        'A | src/util.rs',
      ]);
      // The file list has the keyboard: ArrowDown and Enter on the focused element open a diff.
      await app.evalAsync(
        `
          const focused = document.activeElement;
          if (!focused || !focused.closest('dc-git-directory-diff-dialog .dc-gpk-body')) {
            throw new Error('focus is not on the file list: ' + focused?.tagName + '.' + focused?.className);
          }
          for (const key of ['ArrowDown', 'ArrowDown', 'Enter']) {
            focused.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
          }
        `,
      );
      // Third row: the binary file. The preview says so instead of showing garbled text.
      await app.waitFor(
        `
          const preview = document.querySelector('[data-testid="git-directory-diff-preview"]');
          return (preview?.textContent || '').includes('logo.bin is a binary file and cannot be compared as text') &&
            !preview.querySelector('dc-file-compare');
        `,
        {},
        15_000,
      );
      // Fourth row: math.ts.
      await app.evalAsync(
        `
          const focused = document.activeElement;
          for (const key of ['ArrowDown', 'Enter']) {
            focused.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
          }
        `,
      );
      const revDirDiff = await waitForCompare(
        app,
        DIR_DIALOG,
        `${firstShort}: math.ts`,
        'DC_FIXTURE_UNIQUE_MARKER',
      );
      expect(revDirDiff.rightLabel).toBe('Local: math.ts');
      expect(revDirDiff.left).not.toContain('MAIN_REVISION');
      expect(revDirDiff.right).toContain('MAIN_REVISION');
      await app.evalAsync(
        `document.querySelector('[data-testid="git-directory-diff-close"]').click();`,
      );
      await app.waitFor(
        `return !document.querySelector(args.dialog);`,
        { dialog: DIR_DIALOG },
        10_000,
      );

      // ===== 6. The editor tab and the editor canvas offer the same entries ===================
      const NEW_ENTRIES = [
        'Compare with Revision...',
        'Compare with Branch or Tag...',
        'Show Current Revision',
      ];
      const MATH_TAB = `Array.from(document.querySelectorAll('dc-super-editor .se-tab')).find(
        (el) => (el.querySelector('.se-tab-title')?.textContent || '').trim() === 'math.ts',
      )`;
      await app.evalAsync(`(${MATH_TAB})?.querySelector('.se-tab-select')?.click();`);
      await openGitSubmenuOf(app, MATH_TAB);
      const tabMenu = await readGitSubmenu(app);
      expect([...tabMenu.keys()]).toEqual([...fileMenu.keys()]);
      for (const entry of NEW_ENTRIES) {
        expect(tabMenu.get(entry), entry).toBe(true);
      }
      await clickGitEntry(app, 'Show Current Revision');
      await app.waitFor(
        `${READ_BUFFERS} const b = bufferByTitle(args.title); return !!b && b.readOnly && !b.dirty;`,
        { title: revisionTitle },
        20_000,
      );
      // HEAD is unchanged, so the tab shows the committed text without the saved local edit.
      expect((await readBuffers(app)).find((b) => b.title === revisionTitle)?.text).toBe(mathV2);

      // The revision tab itself is no file of the repository: its Git commands are disabled.
      const REVISION_TAB = `Array.from(document.querySelectorAll('dc-super-editor .se-tab')).find(
        (el) => (el.querySelector('.se-tab-title')?.textContent || '').trim() === args.title,
      )`;
      await openGitSubmenuOf(app, REVISION_TAB, { title: revisionTitle });
      const revisionTabMenu = await readGitSubmenu(app);
      for (const entry of NEW_ENTRIES) {
        expect(revisionTabMenu.get(entry), entry).toBe(false);
      }
      await app.evalAsync(
        `document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));`,
      );
      await app.evalAsync(
        `
          const close = Array.from(document.querySelectorAll('dc-super-editor .se-tab-close')).find(
            (el) => el.getAttribute('aria-label') === 'Close ' + args.title,
          );
          close?.click();
        `,
        { title: revisionTitle },
      );
      await app.waitFor(
        `${READ_BUFFERS} return !bufferByTitle(args.title);`,
        { title: revisionTitle },
        15_000,
      );

      // Editor canvas: same entries plus `Show History for Selection`.
      await app.evalAsync(`(${MATH_TAB})?.querySelector('.se-tab-select')?.click();`);
      await app.waitFor(
        `${READ_BUFFERS} return !!document.querySelector('dc-super-editor textarea.se-ime-capture');`,
        {},
        10_000,
      );
      await openGitSubmenuOf(
        app,
        `document.querySelector('dc-super-editor textarea.se-ime-capture')?.parentElement`,
      );
      const editorMenu = await readGitSubmenu(app);
      expect([...editorMenu.keys()]).toEqual([
        'Commit File...',
        'Add',
        'Add to .gitignore',
        'Annotate with Git Blame',
        'Show Diff',
        'Compare with Revision...',
        'Compare with Branch or Tag...',
        'Show History',
        'Show History for Selection',
        'Show Current Revision',
        'Rollback...',
        ...gitSyncMenuLabels(),
      ]);
      for (const entry of NEW_ENTRIES) {
        expect(editorMenu.get(entry), entry).toBe(true);
      }
      await clickGitEntry(app, 'Compare with Branch or Tag...');
      await app.waitFor(
        `return !!document.querySelector(args.dialog + ' dialog[open] dc-data-grid [data-area="body"]');`,
        { dialog: REF_DIALOG },
        20_000,
      );
      expect(
        await app.evalAsync<string>(
          `return (document.querySelector('[data-testid="git-ref-picker-target"]')?.textContent || '').trim();`,
        ),
      ).toBe('src/math.ts');
      await app.evalAsync(
        `document.querySelector('[data-testid="git-ref-picker-cancel"]').click();`,
      );
      await app.waitFor(
        `return !document.querySelector(args.dialog);`,
        { dialog: REF_DIALOG },
        10_000,
      );

      // ===== 7. File history: Compare with Local says why a binary file has no diff ==========
      await pickGitEntry(app, logoPath, 'Show History');
      await app.waitFor(
        `
          const tab = document.querySelector('dc-git-file-history-tab');
          return !!tab && (tab.textContent || '').includes('feat: math revision two');
        `,
        {},
        20_000,
      );
      await app.evalAsync(
        `
          const toggle = document.querySelector(
            'dc-git-file-history-tab button[aria-label="Compare selected revision with local working copy"]',
          );
          if (!toggle) throw new Error('Compare with Local toggle missing');
          toggle.click();
        `,
      );
      await app.waitFor(
        `
          const error = document.querySelector('dc-git-file-history-tab [data-testid="git-history-diff-error"]');
          return (error?.textContent || '').includes('logo.bin is a binary file and cannot be compared as text');
        `,
        {},
        15_000,
      );
      expect(
        await app.evalAsync<string>(
          `return document.querySelector('dc-git-file-history-tab .dc-gh-right')?.textContent || '';`,
        ),
      ).not.toContain('Select a commit on the left');

      // None of the views changed the repository: same branch, same commits, same working tree.
      expect(fixture.git(['rev-parse', '--abbrev-ref', 'HEAD'])).toBe('main');
      expect(fixture.git(['rev-parse', '--short', 'HEAD'])).toBe(headShort);
      // (`fixture.git` trims its output, hence no leading blank of the porcelain format.)
      expect(fixture.git(['status', '--porcelain', '-uall'])).toBe(
        'M src/math.ts\n?? src/local-only.ts',
      );
      expect(fixture.readFile('src/math.ts')).toBe(mathLocal);
    } finally {
      await app?.close();
      fixture.cleanup();
    }
  });
});
