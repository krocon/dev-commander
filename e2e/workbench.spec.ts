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

    // 4. Hide and restore the bottom tool window via header hide button, status bar pill, and toolbar button
    await page.getByRole('button', { name: 'Hide bottom tool window' }).click();
    await expect(page.locator('.bottom-island')).toHaveCount(0);
    await page.getByRole('button', { name: 'Toggle bottom tool window panel' }).click();
    await expect(page.locator('.bottom-island')).toBeVisible();
    await page.getByRole('button', { name: 'Toggle bottom panel' }).click();
    await expect(page.locator('.bottom-island')).toHaveCount(0);
    await page.getByRole('button', { name: 'Toggle bottom panel' }).click();
    await expect(page.locator('.bottom-island')).toBeVisible();

    // 5. Click inside the Super-Editor and type real characters (including umlauts & Enter)
    const firstCodeLine = page.locator('.se-code-line').first();
    await firstCodeLine.click();
    await page.keyboard.type('abc_äöü');
    await expect(page.locator('.se-code-line').first()).toContainText('abc_äöü');
    await page.keyboard.press('Shift+Escape');
    await expect(page.locator('.bottom-island')).toHaveCount(0);
    await page.keyboard.press('Shift+Escape');
    await expect(page.locator('.bottom-island')).toBeVisible();

    // 6. Queue pnpm script from toolbar
    await page.getByRole('button', { name: 'Run selected script' }).click();

    // 7. Open Settings dialog and cancel cleanly
    await page.getByRole('button', { name: 'Open Appearance Settings' }).click();
    await expect(page.locator('dialog[open]')).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(page.locator('dialog[open]')).toHaveCount(0);
  });

  test('keeps the right icon stripe always visible within the viewport across window sizes', async ({
    page,
  }) => {
    const assertRightStripeInViewport = async (viewportWidth: number): Promise<void> => {
      const rightStripe = page.locator('aside[aria-label="Right Tool Windows"]');
      await expect(rightStripe).toBeVisible();
      const box = await rightStripe.boundingBox();
      expect(box).not.toBeNull();
      expect(box!.width).toBeGreaterThanOrEqual(36);
      expect(box!.x).toBeGreaterThanOrEqual(0);
      expect(box!.x + box!.width).toBeLessThanOrEqual(viewportWidth + 1);

      // Verify right stripe icons remain clickable inside the viewport
      await expect(page.getByRole('button', { name: 'AI Assistant' })).toBeVisible();
      await expect(page.getByRole('button', { name: 'Themes and Appearance Settings' })).toBeVisible();
    };

    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');
    await assertRightStripeInViewport(1440);

    // Medium viewport (reproduces narrow desktop window)
    await page.setViewportSize({ width: 1024, height: 768 });
    await assertRightStripeInViewport(1024);

    // Open the right tool dock from the right stripe and verify the stripe stays inside the viewport
    await page.getByRole('button', { name: 'AI Assistant' }).click();
    await expect(page.locator('aside[aria-label="Right Tool Window"]')).toBeVisible();
    await assertRightStripeInViewport(1024);

    // Narrow viewport with both left and right docks open
    await page.setViewportSize({ width: 860, height: 700 });
    await assertRightStripeInViewport(860);

    // Bottom panel spans full width from left icon stripe to right icon stripe and toggles via rail icon
    const leftStripeBox = await page.locator('nav[aria-label="Left Tool Windows"]').boundingBox();
    const bottomIslandBox = await page.locator('.bottom-island').boundingBox();
    expect(leftStripeBox).not.toBeNull();
    expect(bottomIslandBox).not.toBeNull();
    expect(bottomIslandBox!.x).toBeLessThanOrEqual(leftStripeBox!.x + leftStripeBox!.width + 4);

    const railBottomToggle = page.getByRole('button', { name: 'Collapse or expand bottom panel' });
    await railBottomToggle.click();
    await expect(page.locator('.bottom-island')).toHaveCount(0);
    await railBottomToggle.click();
    await expect(page.locator('.bottom-island')).toBeVisible();
  });

  test('detects external file changes: auto-reloads clean files and prompts conflict dialog for dirty files', async ({
    page,
  }) => {
    await page.goto('/');
    await expect(page.locator('.se-code-line').first()).toBeVisible();

    const pkgPath = 'dev-commander/package.json';

    // Case (a): Clean open buffer auto-reloads when modified externally and window regains focus
    await page.evaluate((path) => {
      window.dispatchEvent(
        new CustomEvent('dc:external-file-change', {
          detail: {
            path,
            content: '{\n  "name": "dev-commander-mono",\n  "author": "Marc Kronberg_"\n}',
            syncImmediately: false,
          },
        }),
      );
      window.dispatchEvent(new Event('focus'));
    }, pkgPath);

    await expect(page.locator('.se-viewport')).toContainText('Marc Kronberg_');
    await expect(page.locator('dialog[open]')).toHaveCount(0);

    // Case (b): Dirty open buffer shows File Changed on Disk conflict modal
    await page.locator('.se-code-line').first().click();
    await page.keyboard.type('//local-edit');

    await page.evaluate((path) => {
      window.dispatchEvent(
        new CustomEvent('dc:external-file-change', {
          detail: {
            path,
            content: '{\n  "name": "dev-commander-mono",\n  "author": "External Editor V2"\n}',
            syncImmediately: false,
          },
        }),
      );
      window.dispatchEvent(new Event('focus'));
    }, pkgPath);

    const dialog = page.locator('dialog[open]');
    await expect(dialog).toBeVisible();
    await expect(dialog).toContainText('File Changed on Disk');
    await expect(dialog.getByRole('button', { name: 'Load Disk Version' })).toBeVisible();
    await expect(dialog.getByRole('button', { name: 'Overwrite Disk' })).toBeVisible();
    await expect(dialog.getByRole('button', { name: 'Keep My Changes' })).toBeVisible();

    // Load Disk Version adopts external changes and closes dialog
    await dialog.getByRole('button', { name: 'Load Disk Version' }).click();
    await expect(page.locator('dialog[open]')).toHaveCount(0);
    await expect(page.locator('.se-viewport')).toContainText('External Editor V2');
  });
});
