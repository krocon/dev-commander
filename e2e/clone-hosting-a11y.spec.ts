import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '@playwright/test';

/**
 * Prompt 035 - axe (WCAG 2 A/AA) on the Clone Repository hosting provider views
 * (repository list, empty login form, and error state) in light and dark themes.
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

async function expectNoSevereAxeViolations(page: import('@playwright/test').Page): Promise<void> {
  const results = await new AxeBuilder({ page })
    .include('[data-testid="clone-repository-dialog"]')
    .withTags(['wcag2a', 'wcag2aa'])
    .analyze();
  const severe = results.violations.filter(
    (v) => v.impact === 'critical' || v.impact === 'serious',
  );
  expect(severe, JSON.stringify(severe, null, 2)).toEqual([]);
}

for (const themeId of ['islands-light', 'islands-dark', 'high-contrast-dark']) {
  test(`Hosting views (list, empty login, error) have no serious axe violations (${themeId})`, async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');
    await page.locator('#quick-theme-select').selectOption(themeId);
    await expect(page.locator('html')).toHaveAttribute('data-dc-theme', themeId);
    await openCloneDialog(page);

    // 1. Repository list state (in-memory preview has a demo GitHub account)
    await page.locator('[data-testid="clone-source-github"]').click();
    await expect(page.locator('[data-testid="hosting-repo-browser"]')).toBeVisible();
    await expectNoSevereAxeViolations(page);

    // 2. List empty search state
    await page.locator('[data-testid="hosting-repo-search"]').fill('zzz-no-matching-repo');
    await expect(page.locator('[data-testid="hosting-repos-empty-search"]')).toBeVisible();
    await expectNoSevereAxeViolations(page);
    await page.locator('[data-testid="hosting-repo-search"]').fill('');

    // 3. List empty repositories state (adopt GitLab CLI demo account with 0 repos)
    await page.locator('[data-testid="clone-source-gitlab"]').click();
    await expect(page.locator('[data-testid="hosting-cli-adopt-btn"]').first()).toBeVisible();
    await page.locator('[data-testid="hosting-cli-adopt-btn"]').first().click();
    await expect(page.locator('[data-testid="hosting-repos-empty"]')).toBeVisible();
    await expectNoSevereAxeViolations(page);

    // 4. Empty login state (GitHub Enterprise has no account)
    await page.locator('[data-testid="clone-source-githubEnterprise"]').click();
    await expect(page.locator('[data-testid="hosting-login-form"]')).toBeVisible();
    await expectNoSevereAxeViolations(page);

    // 5. Login error state (submit invalid token -> inline alert)
    await page.locator('[data-testid="hosting-server-input"]').fill('https://git.corp.example');
    await page.locator('[data-testid="hosting-token-input"]').fill('invalid-token');
    await page.locator('[data-testid="hosting-login-submit"]').click();
    await expect(page.locator('[data-testid="hosting-login-error"]')).toBeVisible();
    await expectNoSevereAxeViolations(page);

    // 6. List error state (connect RFC 2606 .invalid host -> repository listing error alert)
    await page.locator('[data-testid="hosting-server-input"]').fill('https://unreachable.invalid');
    await page.locator('[data-testid="hosting-token-input"]').fill('ghp_valid_preview_token');
    await page.locator('[data-testid="hosting-login-submit"]').click();
    await expect(page.locator('[data-testid="hosting-repos-error"]')).toBeVisible();
    await expectNoSevereAxeViolations(page);
  });
}
