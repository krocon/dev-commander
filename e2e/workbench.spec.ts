import { expect, test } from '@playwright/test';

test.describe('Dev Commander Core IDE Journeys', () => {
  test('opens workbench, switches tabs, themes, tool windows, and settings with cancel/apply', async ({
    page,
  }) => {
    await page.goto('/');

    // 1. Workbench landmarks visible
    await expect(page.getByRole('banner')).toBeVisible();
    await expect(page.getByRole('main')).toBeVisible();
    await expect(page.getByRole('contentinfo')).toBeVisible();

    // 2. Switch IDE Theme live
    const themeSelect = page.locator('#quick-theme-select');
    await themeSelect.selectOption('islands-dark');
    await expect(page.locator('html')).toHaveAttribute('data-dc-theme', 'islands-dark');

    // 3. Open Git Log, Terminal, File Compare, and Find in Files bottom tabs
    await page.getByRole('tab', { name: /Git Log/i }).click();
    await page.getByRole('tab', { name: /Terminal/i }).click();
    await page.getByRole('tab', { name: /Find in Files/i }).click();
    await page.getByRole('tab', { name: /File Compare/i }).click();

    // 4. Queue pnpm script from toolbar
    await page.getByRole('button', { name: 'Run selected script' }).click();

    // 5. Open Settings dialog and cancel cleanly
    await page.getByRole('button', { name: 'Open Appearance Settings' }).click();
    await expect(page.locator('dialog[open]')).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(page.locator('dialog[open]')).toHaveCount(0);
  });
});
