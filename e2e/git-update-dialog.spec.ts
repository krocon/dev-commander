import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';

/**
 * Design 043 - Update Project dialog and the WebStorm-like order of the left tool icons in the
 * browser preview (in-memory Git backend): keyboard flow, reset preview, axe (WCAG 2 A/AA).
 */
const byId = (page: Page, id: string) => page.locator(`[data-testid="git-update-${id}"]`);

async function openDialog(page: Page): Promise<void> {
  await page.keyboard.press('ControlOrMeta+t');
  await expect(byId(page, 'dialog')).toBeVisible();
  await expect(byId(page, 'confirm')).toBeFocused();
}

async function expectAccessible(page: Page): Promise<void> {
  const results = await new AxeBuilder({ page })
    .include('dc-git-update-dialog')
    .withTags(['wcag2a', 'wcag2aa'])
    .analyze();
  const severe = results.violations.filter(
    (v) => v.impact === 'critical' || v.impact === 'serious',
  );
  expect(severe, JSON.stringify(severe, null, 2)).toEqual([]);
}

for (const themeId of ['islands-light', 'islands-dark', 'high-contrast-dark']) {
  test(`Update Project asks, previews the reset and has no axe violations (${themeId})`, async ({
    page,
  }, testInfo) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');
    await page.locator('#quick-theme-select').selectOption(themeId);
    await expect(page.locator('html')).toHaveAttribute('data-dc-theme', themeId);
    await openDialog(page);
    await expect(byId(page, 'merge')).toBeChecked();
    await expectAccessible(page);
    await page.screenshot({ path: testInfo.outputPath('update.png') });

    await byId(page, 'reset').click();
    await expect(byId(page, 'reset-commit').first()).toBeVisible();
    await expect(byId(page, 'reset-file').first()).toBeVisible();
    // Enter must not run the reset unseen.
    await expect(byId(page, 'back')).toBeFocused();
    await expectAccessible(page);
    await page.screenshot({ path: testInfo.outputPath('reset.png') });

    await byId(page, 'back').click();
    await byId(page, 'rebase').check();
    await page.keyboard.press('Enter');
    await expect(byId(page, 'dialog')).toBeHidden();
    await expect(page.locator('dc-toast-host')).toContainText('Project updated from origin/');

    // The last method is preselected the next time.
    await openDialog(page);
    await expect(byId(page, 'rebase')).toBeChecked();
    await page.keyboard.press('Escape');
    await expect(byId(page, 'dialog')).toBeHidden();
  });
}

test('left tool icons: tools docking below follow the line, right above More', async ({ page }) => {
  await page.setViewportSize({ width: 1100, height: 760 });
  await page.goto('/');
  const nav = page.locator('nav[aria-label="Left Tool Windows"]');
  const y = async (name: string) =>
    (await nav.getByRole('button', { name, exact: true }).boundingBox())?.y ?? Number.NaN;
  const line = (await nav.getByRole('separator').boundingBox())?.y ?? Number.NaN;
  expect(await y('Project Explorer')).toBeLessThan(line);
  expect(await y('npm and pnpm Scripts')).toBeGreaterThan(line);
  expect(await y('More Tool Windows')).toBeGreaterThan(await y('npm and pnpm Scripts'));
});
