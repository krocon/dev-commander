import { expect, Locator, Page, test } from '@playwright/test';

const ROOT = '/workspace/dev-commander';
const NESTED_FILE = `${ROOT}/apps/ide/src/app.component.ts`;
const BOTTOM_FILE = `${ROOT}/schema.sql`;

function treeRow(page: Page, path: string): Locator {
  return page.locator(`[role="treeitem"][data-row-path="${path}"]`);
}

function editorTab(page: Page, title: string): Locator {
  return page.locator('.se-tab', { hasText: title });
}

/** Expands the folders on the way and opens the file from the Project tree. */
async function openFromTree(page: Page, path: string): Promise<void> {
  const segments = path.slice(ROOT.length + 1).split('/');
  let cursor = ROOT;
  for (const segment of segments.slice(0, -1)) {
    cursor = `${cursor}/${segment}`;
    const dir = treeRow(page, cursor);
    await dir.scrollIntoViewIfNeeded();
    if ((await dir.getAttribute('aria-expanded')) !== 'true') {
      await dir.click();
    }
    await expect(dir).toHaveAttribute('aria-expanded', 'true');
  }
  const file = treeRow(page, path);
  await file.scrollIntoViewIfNeeded();
  await file.dblclick();
}

async function setScrollToSource(page: Page, enabled: boolean): Promise<void> {
  await page.getByRole('button', { name: 'Open Appearance Settings' }).click();
  const dialog = page.locator('dialog[open]');
  await expect(dialog).toBeVisible();
  await dialog.getByRole('treeitem', { name: 'Directories' }).click();
  const checkbox = dialog.getByLabel(/Scroll to source/);
  await expect(checkbox).toBeVisible();
  await checkbox.setChecked(enabled);
  await dialog.getByRole('button', { name: 'OK' }).click();
  await expect(dialog).toBeHidden();
}

test.describe('Scroll to source', () => {
  test.beforeEach(async ({ page }) => {
    // A low window, so the Project tree has to scroll.
    await page.setViewportSize({ width: 1280, height: 620 });
    await page.goto('/');
    await expect(treeRow(page, ROOT)).toBeVisible();
  });

  test('clicking an editor tab selects its file in the Project tree and scrolls it into view', async ({
    page,
  }) => {
    await openFromTree(page, NESTED_FILE);
    await expect(editorTab(page, 'app.component.ts')).toBeVisible();
    // More expanded folders make the tree taller than its panel.
    for (const dir of ['crates', 'crates/dc-core', 'crates/dc-core/src', 'packages']) {
      const row = treeRow(page, `${ROOT}/${dir}`);
      await row.scrollIntoViewIfNeeded();
      await row.click();
      await expect(row).toHaveAttribute('aria-expanded', 'true');
    }
    await openFromTree(page, BOTTOM_FILE);
    await expect(editorTab(page, 'schema.sql')).toBeVisible();
    await expect(treeRow(page, BOTTOM_FILE)).toHaveAttribute('aria-selected', 'true');

    // The tree is scrolled to its end; the file of the other tab is out of view.
    const viewport = page.locator('.dc-tree-viewport');
    await viewport.evaluate((el) => {
      el.scrollTop = el.scrollHeight;
    });
    await expect(treeRow(page, NESTED_FILE)).not.toBeInViewport();

    await editorTab(page, 'app.component.ts').click();
    await expect(treeRow(page, NESTED_FILE)).toHaveAttribute('aria-selected', 'true');
    await expect(treeRow(page, NESTED_FILE)).toBeInViewport({ ratio: 1 });
    await expect(treeRow(page, BOTTOM_FILE)).toHaveAttribute('aria-selected', 'false');

    // Back to the first tab: selection and scroll position follow again.
    await editorTab(page, 'schema.sql').click();
    await expect(treeRow(page, BOTTOM_FILE)).toHaveAttribute('aria-selected', 'true');
    await expect(treeRow(page, BOTTOM_FILE)).toBeInViewport({ ratio: 1 });

    // Collapsed parent folders are opened again for the active tab.
    await viewport.evaluate((el) => {
      el.scrollTop = 0;
    });
    await treeRow(page, `${ROOT}/apps`).click();
    await expect(treeRow(page, NESTED_FILE)).toHaveCount(0);
    await editorTab(page, 'app.component.ts').click();
    await expect(treeRow(page, `${ROOT}/apps`)).toHaveAttribute('aria-expanded', 'true');
    await expect(treeRow(page, NESTED_FILE)).toHaveAttribute('aria-selected', 'true');
    await expect(treeRow(page, NESTED_FILE)).toBeInViewport({ ratio: 1 });

    // Typing still goes to the editor: the tree did not take the keyboard focus.
    await expect(page.locator('[role="treeitem"]:focus')).toHaveCount(0);
  });

  test('the setting is on by default and switches the behaviour off and on', async ({ page }) => {
    await openFromTree(page, NESTED_FILE);
    await openFromTree(page, BOTTOM_FILE);
    await expect(treeRow(page, BOTTOM_FILE)).toHaveAttribute('aria-selected', 'true');

    await page.getByRole('button', { name: 'Open Appearance Settings' }).click();
    const dialog = page.locator('dialog[open]');
    await dialog.getByRole('treeitem', { name: 'Directories' }).click();
    await expect(dialog.getByLabel(/Scroll to source/)).toBeChecked();
    await dialog.getByRole('button', { name: 'Cancel' }).click();
    await expect(dialog).toBeHidden();

    await setScrollToSource(page, false);
    await editorTab(page, 'app.component.ts').click();
    await expect(editorTab(page, 'app.component.ts')).toHaveClass(/active/);
    await expect(treeRow(page, BOTTOM_FILE)).toHaveAttribute('aria-selected', 'true');
    await expect(treeRow(page, NESTED_FILE)).toHaveAttribute('aria-selected', 'false');

    // Switching it on again selects the file of the tab that is active now.
    await setScrollToSource(page, true);
    await expect(treeRow(page, NESTED_FILE)).toHaveAttribute('aria-selected', 'true');
  });
});
