import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '@playwright/test';

test.describe('Jupyter Notebook Editor AXE Accessibility Audit (Follow-up 037)', () => {
  test('has zero critical or serious WCAG 2.1 AA AXE violations in Light, Dark, and High Contrast themes', async ({
    page,
  }) => {
    test.setTimeout(90_000);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');

    // Create a fresh .ipynb file via Project Explorer so <dc-notebook-editor> loads lazily via @defer
    await page.locator('dc-project-explorer').getByRole('button', { name: 'New File' }).click();
    const inlineInput = page.locator('dc-project-explorer').getByRole('textbox', {
      name: 'New file name',
    });
    await expect(inlineInput).toBeVisible();
    await inlineInput.fill('a11y-audit.ipynb');
    await inlineInput.press('Enter');

    const nbTreeItem = page.locator('dc-project-explorer').getByRole('treeitem', {
      name: 'a11y-audit.ipynb',
    });
    await expect(nbTreeItem).toBeVisible();
    await nbTreeItem.dblclick();

    const nbEditor = page.locator('[data-testid="notebook-editor"]');
    await expect(nbEditor).toBeVisible({ timeout: 15_000 });

    // Populate both a Code cell and a Markdown cell for complete AXE coverage
    await nbEditor.locator('[data-testid="nb-add-code"]').click();
    await nbEditor.locator('[data-testid="nb-add-markdown"]').click();
    await expect(nbEditor.locator('[data-cell-id]')).toHaveCount(2);

    for (const themeId of ['islands-light', 'islands-dark', 'high-contrast-dark'] as const) {
      await page.locator('#quick-theme-select').selectOption(themeId);
      await expect(page.locator('html')).toHaveAttribute('data-dc-theme', themeId);
      await page.waitForTimeout(160);

      const results = await new AxeBuilder({ page })
        .include('[data-testid="notebook-editor"]')
        .withTags(['wcag2a', 'wcag2aa'])
        .analyze();
      const severe = results.violations.filter(
        (v) => v.impact === 'critical' || v.impact === 'serious',
      );
      expect(
        severe,
        `Notebook Editor AXE violations on ${themeId}:\n${JSON.stringify(severe, null, 2)}`,
      ).toEqual([]);
    }
  });
});
