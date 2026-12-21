import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '@playwright/test';

const THEMES = ['islands-light', 'islands-dark', 'high-contrast-dark'] as const;

test.describe('Mnemonic Bookmarks Modals AXE Accessibility Audit (Design 039)', () => {
  test('Mnemonic Picker and Bookmarks Overview have zero critical or serious WCAG 2.1 AA violations in Light, Dark, and High Contrast themes', async ({
    page,
  }) => {
    test.setTimeout(90_000);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');

    // Wait for Super-Editor to mount with an active file
    const editorSurface = page.locator('[data-dc-editor-surface="true"]').first();
    await expect(editorSurface).toBeVisible({ timeout: 15_000 });
    await editorSurface.focus();

    // 1. Open Mnemonic Picker via Command Palette -> "Toggle Bookmark with Mnemonic..."
    await page.keyboard.press('Shift+Meta+P');
    let paletteInput = page.locator('dc-command-palette input[type="search"], dc-command-palette input').first();
    if (!(await paletteInput.isVisible({ timeout: 2_000 }).catch(() => false))) {
      await page.keyboard.press('Control+Shift+P');
      paletteInput = page.locator('dc-command-palette input[type="search"], dc-command-palette input').first();
    }
    await expect(paletteInput).toBeVisible({ timeout: 10_000 });
    await paletteInput.fill('Toggle Bookmark with Mnemonic');
    await paletteInput.press('Enter');

    const picker = page.locator('[data-testid="dc-mnemonic-picker"]');
    await expect(picker).toBeVisible({ timeout: 10_000 });

    // Audit Mnemonic Picker across all 3 required themes
    for (const themeId of THEMES) {
      await page.evaluate((theme) => {
        document.documentElement.setAttribute('data-dc-theme', theme);
      }, themeId);
      await page.waitForTimeout(120);

      const results = await new AxeBuilder({ page })
        .include('dialog[open]')
        .withTags(['wcag2a', 'wcag2aa'])
        .analyze();
      const severe = results.violations.filter(
        (v) => v.impact === 'critical' || v.impact === 'serious',
      );
      expect(
        severe,
        `Mnemonic Picker AXE violations on ${themeId}:\n${JSON.stringify(severe, null, 2)}`,
      ).toEqual([]);
    }

    // Assign mnemonic '1' via single keypress so Bookmarks Overview has a real mnemonic entry
    await page.keyboard.press('1');
    await expect(picker).toBeHidden({ timeout: 5_000 });
    await expect(page.locator('[data-testid="editor-gutter-bookmark"][data-mnemonic="1"]')).toBeVisible({
      timeout: 5_000,
    });

    // 2. Open Bookmarks Overview via Command Palette -> "Show Bookmarks..."
    await page.keyboard.press('Shift+Meta+P');
    if (!(await paletteInput.isVisible({ timeout: 2_000 }).catch(() => false))) {
      await page.keyboard.press('Control+Shift+P');
    }
    await expect(paletteInput).toBeVisible({ timeout: 10_000 });
    await paletteInput.fill('Show Bookmarks');
    await paletteInput.press('Enter');

    const overview = page.locator('[data-testid="dc-bookmarks-overview"]');
    await expect(overview).toBeVisible({ timeout: 10_000 });
    await expect(page.locator('[data-testid="dc-bookmarks-overview-row-0"]')).toBeVisible();

    // Audit Bookmarks Overview across all 3 required themes
    for (const themeId of THEMES) {
      await page.evaluate((theme) => {
        document.documentElement.setAttribute('data-dc-theme', theme);
      }, themeId);
      await page.waitForTimeout(120);

      const results = await new AxeBuilder({ page })
        .include('dialog[open]')
        .withTags(['wcag2a', 'wcag2aa'])
        .analyze();
      const severe = results.violations.filter(
        (v) => v.impact === 'critical' || v.impact === 'serious',
      );
      expect(
        severe,
        `Bookmarks Overview AXE violations on ${themeId}:\n${JSON.stringify(severe, null, 2)}`,
      ).toEqual([]);
    }
  });
});
