import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '@playwright/test';

/**
 * Prompt 034 - axe (WCAG 2 A/AA) on the Clone Repository dialog in a light and a dark theme,
 * in the browser preview (in-memory clone backend), including the inline messages, the URL
 * history listbox and the German labels at 200 % zoom without clipped text.
 */
async function openCloneDialog(page: import('@playwright/test').Page): Promise<void> {
  await page.getByRole('button', { name: 'Open Search Everywhere / Command Palette' }).click();
  await expect(page.locator('.dc-palette-input')).toBeFocused();
  await page.keyboard.type('Clone...');
  await expect(
    page.locator('.dc-palette-item, [role="option"]').filter({ hasText: 'Clone...' }).first(),
  ).toBeVisible();
  await page.keyboard.press('Enter');
  await expect(page.locator('[data-testid="clone-repository-dialog"]')).toBeVisible();
}

for (const themeId of ['islands-light', 'islands-dark', 'high-contrast-dark']) {
  test(`Clone Repository dialog has no serious axe violations (${themeId})`, async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');
    await page.locator('#quick-theme-select').selectOption(themeId);
    await expect(page.locator('html')).toHaveAttribute('data-dc-theme', themeId);
    await openCloneDialog(page);
    const url = page.locator('[data-testid="clone-url-input"]');
    await expect(url).toBeFocused();
    await url.fill('http://intranet.example/team/tool.git');
    await expect(page.locator('[data-testid="clone-url-message"]')).toContainText('Unencrypted');
    await page.locator('[data-testid="clone-shallow"]').check();
    await page.locator('[data-testid="clone-depth"]').fill('0');
    await expect(page.locator('[data-testid="clone-depth-message"]')).toBeVisible();
    await url.press('Alt+ArrowDown');
    await expect(page.locator('[data-testid="clone-url-history"]')).toBeVisible();
    const results = await new AxeBuilder({ page })
      .include('[data-testid="clone-repository-dialog"]')
      .withTags(['wcag2a', 'wcag2aa'])
      .analyze();
    const severe = results.violations.filter(
      (v) => v.impact === 'critical' || v.impact === 'serious',
    );
    expect(severe, JSON.stringify(severe, null, 2)).toEqual([]);
  });
}

test('German labels fit at 200 % UI zoom', async ({ page }) => {
  await page.setViewportSize({ width: 1600, height: 1000 });
  await page.goto('/');
  await page.locator('[data-testid="dc-status-locale-pill"]').click();
  await page.locator('[data-testid="dc-settings-language-select"]').selectOption('de');
  await page.locator('dc-settings-dialog').getByRole('button', { name: 'OK', exact: true }).click();
  await expect(page.locator('html')).toHaveAttribute('lang', 'de');
  await page.getByRole('button', { name: 'Überall suchen / Befehlspalette öffnen' }).click();
  await expect(page.locator('.dc-palette-input')).toBeFocused();
  await page.keyboard.type('Repository klonen');
  await expect(
    page.locator('[role="option"]').filter({ hasText: 'Repository klonen' }).first(),
  ).toBeVisible();
  await page.keyboard.press('Enter');
  const dialog = page.locator('[data-testid="clone-repository-dialog"]');
  await expect(dialog).toBeVisible();
  // 200 % UI zoom, as `ThemeService` applies it (`--dc-ui-zoom`).
  await page.evaluate(() => document.documentElement.style.setProperty('--dc-ui-zoom', '2'));
  await expect(dialog).toContainText('Klonen nach:');
  await expect(dialog).toContainText('Versionskontrolle:');
  await expect(dialog).toContainText('Flacher Klon mit einer auf');
  await expect(dialog).toContainText('Commits gekürzten Historie');
  const clipped = await dialog.evaluate((root) =>
    Array.from(root.querySelectorAll('label, span, button, p'))
      .filter((el) => el.textContent?.trim())
      .filter((el) => el.scrollWidth > el.clientWidth + 1)
      .map((el) => el.textContent?.trim()),
  );
  expect(clipped).toEqual([]);
});
