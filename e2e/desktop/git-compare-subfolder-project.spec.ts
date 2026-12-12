import { expect, test } from '@playwright/test';
import path from 'node:path';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import { TempFixtureWorkspace, createTempFixtureWorkspace } from './fixture-workspace';
import {
  MENU_HELPERS,
  READ_BUFFERS,
  clickGridRow,
  gridRowTexts,
  pickGitEntry,
  pressInDialog,
  readBuffers,
  searchInDialog,
  waitForCompare,
  waitForLeftSide,
} from './git-menu-driver';

/**
 * Real Tauri Desktop E2E for the Prompt 032 comparisons when the opened project is a folder
 * below the repository top level (review round 1, W1).
 *
 * The repository has a `math.ts` at the top level and another one inside `web/`. The IDE opens
 * `web/` as the project, so every comparison of `math.ts` must show the project's file: the one
 * from `web/`, never the top-level file of the same name and never an empty side.
 */

const REF_DIALOG = 'dc-git-branch-tag-picker-dialog';
const REV_DIALOG = 'dc-git-revision-picker-dialog';
const DIR_DIALOG = 'dc-git-directory-diff-dialog';

async function waitForGrid(app: DesktopAppSession, dialog: string): Promise<void> {
  await app.waitFor(
    `return !!document.querySelector(args.dialog + ' dialog[open] dc-data-grid [data-area="body"]');`,
    { dialog },
    20_000,
  );
}

async function pickFeatureBranch(app: DesktopAppSession): Promise<void> {
  await waitForGrid(app, REF_DIALOG);
  await searchInDialog(app, 'git-ref-picker-search', 'feat');
  await expect.poll(() => gridRowTexts(app, REF_DIALOG), { timeout: 10_000 }).toHaveLength(1);
  await pressInDialog(app, 'git-ref-picker-search', 'Enter');
}

test.describe('Real Desktop E2E: Git comparisons in a project below the repository root (Prompt 032)', () => {
  test('Compare with Revision, Compare with Branch and the directory diff read the project file, not the top-level file of the same name', async () => {
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-git-sub-');
    let app: DesktopAppSession | null = null;
    // The project the IDE opens: a folder below the repository top level.
    const projectDir = path.join(fixture.rootDir, 'web');
    const mathPath = path.join(projectDir, 'math.ts');
    const slash = (p: string) => p.replace(/\\/g, '/');
    try {
      // --- Real repository: `math.ts` at the top level and in `web/`, on `main` and `feature` ---
      const mathV1 = "export const WEB_MATH = 'DC_WEB_PROJECT_MARKER';\n";
      fixture.writeFile('web/package.json', '{ "name": "web-project", "private": true }\n');
      fixture.writeFile('web/math.ts', mathV1);
      fixture.writeFile(
        'web/app.ts',
        "import { WEB_MATH } from './math';\nexport const app = WEB_MATH;\n",
      );
      fixture.git(['add', 'web']);
      fixture.git(['commit', '-m', 'feat: add web project']);
      const firstShort = fixture.git(['rev-parse', 'HEAD']).slice(0, 7);

      const mathV2 = `${mathV1}export const MAIN_REVISION = 2;\n`;
      fixture.writeFile('math.ts', "export const TOP_LEVEL = 'main';\n");
      fixture.writeFile('web/math.ts', mathV2);
      fixture.git(['add', 'math.ts', 'web/math.ts']);
      fixture.git(['commit', '-m', 'feat: math revision two']);

      fixture.git(['checkout', '-q', '-b', 'feature']);
      fixture.writeFile('math.ts', "export const TOP_LEVEL = 'feature';\n");
      fixture.writeFile('web/math.ts', `${mathV2}export const FEATURE_ONLY = true;\n`);
      fixture.writeFile('web/app.ts', `${fixture.readFile('web/app.ts')}// feature-app-change\n`);
      fixture.git(['add', 'math.ts', 'web/math.ts', 'web/app.ts']);
      fixture.git(['commit', '-m', 'feat: feature branch work']);
      fixture.git(['checkout', '-q', 'main']);

      // An uncommitted local change in the project file.
      const mathLocal = `${mathV2}export const LOCAL_EDIT = true;\n`;
      fixture.writeFile('web/math.ts', mathLocal);
      const headShort = fixture.git(['rev-parse', '--short', 'HEAD']);
      expect(fixture.git(['show', 'feature:math.ts'])).toContain("TOP_LEVEL = 'feature'");
      expect(fixture.git(['show', 'feature:web/math.ts'])).toContain('FEATURE_ONLY');
      // The commit that added the project has no top-level `math.ts` at all.
      expect(fixture.git(['ls-tree', '--name-only', firstShort])).not.toContain('math.ts');

      app = await launchDesktopApp({ workspaceRoot: projectDir });
      await app.waitFor(
        `${MENU_HELPERS} return !!findRow(args.mathPath);`,
        { mathPath },
        20_000,
        250,
      );

      // ===== 1. Compare with Branch or Tag... on the file =====================================
      await pickGitEntry(app, mathPath, 'Compare with Branch or Tag...');
      await pickFeatureBranch(app);
      const branchDiff = await waitForCompare(app, null, 'feature: math.ts', 'FEATURE_ONLY');
      // Left: `web/math.ts` on `feature`, not the top-level `math.ts` of that branch.
      expect(branchDiff.left).toContain('FEATURE_ONLY');
      expect(branchDiff.left).toContain('DC_WEB_PROJECT_MARKER');
      expect(branchDiff.left).not.toContain('TOP_LEVEL');
      expect(branchDiff.right).toContain('LOCAL_EDIT');
      expect(branchDiff.right).not.toContain('FEATURE_ONLY');
      expect(slash(branchDiff.rightPath)).toBe(slash(mathPath));

      // ===== 2. Compare with Revision... on the file ==========================================
      await pickGitEntry(app, mathPath, 'Compare with Revision...');
      await waitForGrid(app, REV_DIALOG);
      const revisionRows = await gridRowTexts(app, REV_DIALOG);
      expect(revisionRows).toHaveLength(2);
      expect(revisionRows[0]).toContain('feat: math revision two');
      expect(revisionRows[1]).toContain('feat: add web project');
      await clickGridRow(app, REV_DIALOG, 'feat: add web project', 2);
      const revisionDiff = await waitForLeftSide(
        app,
        null,
        `${firstShort}: math.ts`,
        'DC_WEB_PROJECT_MARKER',
        ['MAIN_REVISION', 'FEATURE_ONLY'],
      );
      // Left: the file as committed first. It was empty before the fix, because no top-level
      // `math.ts` exists in that commit.
      expect(revisionDiff.left).toContain('DC_WEB_PROJECT_MARKER');
      expect(revisionDiff.left).not.toContain('MAIN_REVISION');
      expect(revisionDiff.left).not.toContain('TOP_LEVEL');
      expect(revisionDiff.right).toContain('MAIN_REVISION');
      expect(revisionDiff.right).toContain('LOCAL_EDIT');

      // ===== 3. Compare with Branch or Tag... on the project folder ===========================
      await pickGitEntry(app, projectDir, 'Compare with Branch or Tag...');
      await pickFeatureBranch(app);
      await waitForGrid(app, DIR_DIALOG);
      // Paths relative to the project; the top-level `math.ts` (also different) is not listed.
      const dirRows = await gridRowTexts(app, DIR_DIALOG);
      expect(dirRows.map((row) => row.split(' | ').slice(0, 2).join(' | '))).toEqual([
        'M | app.ts',
        'M | math.ts',
      ]);

      await clickGridRow(app, DIR_DIALOG, 'math.ts');
      const previewDiff = await waitForCompare(app, DIR_DIALOG, 'feature: math.ts', 'FEATURE_ONLY');
      expect(previewDiff.left).toContain('FEATURE_ONLY');
      expect(previewDiff.left).not.toContain('TOP_LEVEL');
      expect(previewDiff.right).toContain('LOCAL_EDIT');

      await app.evalAsync(
        `document.querySelector('[data-testid="git-directory-diff-open"]').click();`,
      );
      await app.waitFor(
        `return !document.querySelector(args.dialog);`,
        { dialog: DIR_DIALOG },
        10_000,
      );
      // The marker is on the left side: the labels change at once, the rows of the previous
      // comparison (the first commit) stay until the new diff is computed.
      const panelDiff = await waitForCompare(app, null, 'feature: math.ts', 'FEATURE_ONLY');
      expect(panelDiff.left).toContain('FEATURE_ONLY');
      expect(panelDiff.left).not.toContain('TOP_LEVEL');
      expect(slash(panelDiff.rightPath)).toBe(slash(mathPath));

      // ===== 4. Show Current Revision ==========================================================
      await pickGitEntry(app, mathPath, 'Show Current Revision');
      const revisionTitle = `math.ts (HEAD:${headShort})`;
      await app.waitFor(
        `${READ_BUFFERS} return !!bufferByTitle(args.title);`,
        { title: revisionTitle },
        20_000,
      );
      const revisionTab = (await readBuffers(app)).find((b) => b.title === revisionTitle);
      expect(revisionTab?.text).toBe(mathV2);
      expect(revisionTab?.readOnly).toBe(true);

      // Nothing was written: same branch, same local change.
      expect(fixture.git(['rev-parse', '--abbrev-ref', 'HEAD'])).toBe('main');
      expect(fixture.readFile('web/math.ts')).toBe(mathLocal);
      expect(fixture.readFile('math.ts')).toBe("export const TOP_LEVEL = 'main';\n");
    } finally {
      await app?.close();
      fixture.cleanup();
    }
  });
});
