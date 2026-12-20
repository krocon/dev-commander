import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '@playwright/test';

/**
 * Paket C - axe (WCAG 2 A/AA) audit on:
 * 1. The 4 polished legacy Git modals (Merge, Reset HEAD, New Tag, Manage Remotes)
 * 2. The lazy-loaded In-IDE Pull Request creation dialog (form, validation error, created card)
 * across light, dark, and high-contrast themes.
 */
async function runPaletteCommand(
  page: import('@playwright/test').Page,
  query: string,
): Promise<void> {
  await page.getByRole('button', { name: 'Open Search Everywhere / Command Palette' }).click();
  await expect(page.locator('.dc-palette-input')).toBeFocused();
  await page.keyboard.type(query);
  const item = page.locator('.dc-palette-item, [role="option"]').filter({ hasText: query }).first();
  await expect(item).toBeVisible();
  await page.keyboard.press('Enter');
}

async function expectNoSevereAxeViolations(
  page: import('@playwright/test').Page,
  selector: string,
): Promise<void> {
  const results = await new AxeBuilder({ page })
    .include(selector)
    .withTags(['wcag2a', 'wcag2aa'])
    .analyze();
  const severe = results.violations.filter(
    (v) => v.impact === 'critical' || v.impact === 'serious',
  );
  expect(severe, JSON.stringify(severe, null, 2)).toEqual([]);
}

for (const themeId of ['islands-light', 'islands-dark', 'high-contrast-dark']) {
  test(`Legacy Git modals & In-IDE PR creation dialog have no serious axe violations (${themeId})`, async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');
    await page.locator('#quick-theme-select').selectOption(themeId);
    await expect(page.locator('html')).toHaveAttribute('data-dc-theme', themeId);

    // 1. Legacy Merge modal
    await runPaletteCommand(page, 'Merge...');
    await expect(page.locator('[data-testid="git-merge-dialog"]')).toBeVisible();
    await expectNoSevereAxeViolations(page, '[data-testid="git-merge-dialog"]');
    await page.locator('[data-testid="git-merge-cancel"]').click();

    // 2. Legacy Reset HEAD modal
    await runPaletteCommand(page, 'Reset HEAD...');
    await expect(page.locator('[data-testid="git-reset-dialog"]')).toBeVisible();
    await expectNoSevereAxeViolations(page, '[data-testid="git-reset-dialog"]');
    await page.locator('[data-testid="git-reset-cancel"]').click();

    // 3. Legacy Create Tag modal
    await runPaletteCommand(page, 'New Tag...');
    await expect(page.locator('[data-testid="git-tag-dialog"]')).toBeVisible();
    await expectNoSevereAxeViolations(page, '[data-testid="git-tag-dialog"]');
    await page.locator('[data-testid="git-tag-cancel"]').click();

    // 4. Legacy Manage Remotes modal
    await runPaletteCommand(page, 'Manage Remotes...');
    await expect(page.locator('[data-testid="git-remotes-dialog"]')).toBeVisible();
    await expectNoSevereAxeViolations(page, '[data-testid="git-remotes-dialog"]');
    await page.locator('[data-testid="git-remotes-close"]').click();

    // 5. In-IDE Pull Request Creation dialog (in-memory preview has demo GitHub account matching origin)
    const rootRow = page.locator('dc-project-explorer [data-row-path]').first();
    await expect(rootRow).toBeVisible();
    await rootRow.click({ button: 'right' });
    await page
      .locator('.dc-context-menu[data-level="0"] .dc-menu-item', { hasText: 'Git' })
      .click();
    await page
      .locator('.dc-context-menu[data-level="1"] .dc-menu-item', { hasText: 'GitHub' })
      .click();
    await page
      .locator('.dc-context-menu[data-level="2"] .dc-menu-item', {
        hasText: 'Create Pull Request...',
      })
      .click();

    const prDialog = page.locator('[data-testid="git-pr-create-dialog"]');
    await expect(prDialog).toBeVisible();
    await expectNoSevereAxeViolations(page, '[data-testid="git-pr-create-dialog"]');

    // Validation error state
    await page.locator('[data-testid="git-pr-title"]').fill('');
    await page.locator('[data-testid="git-pr-submit"]').click();
    await expect(page.locator('[data-testid="git-pr-title-error"]')).toBeVisible();
    await expectNoSevereAxeViolations(page, '[data-testid="git-pr-create-dialog"]');

    // Created confirmation state
    await page.locator('[data-testid="git-pr-title"]').fill('feat: verify accessible PR creation');
    const headOpts = await page
      .locator('[data-testid="git-pr-head-branch"] option')
      .evaluateAll((opts) => opts.map((o) => (o as HTMLOptionElement).value));
    const baseVal = await page.locator('[data-testid="git-pr-base-branch"]').inputValue();
    const diffHead = headOpts.find((opt) => opt !== baseVal);
    if (diffHead) {
      await page.locator('[data-testid="git-pr-head-branch"]').selectOption(diffHead);
      await page.locator('[data-testid="git-pr-submit"]').click();
      await expect(page.locator('[data-testid="git-pr-created"]')).toBeVisible();
      await expectNoSevereAxeViolations(page, '[data-testid="git-pr-create-dialog"]');
    }
  });
}
