import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '@playwright/test';

const REPRESENTATIVE_THEMES = [
  'islands-light',
  'islands-dark',
  'dracula',
  'nord',
  'high-contrast-light',
  'high-contrast-dark',
] as const;

test.describe('Dev Commander WCAG AA / AXE Accessibility Suite', () => {
  for (const themeId of REPRESENTATIVE_THEMES) {
    test(`has zero critical or serious AXE violations in ${themeId}`, async ({ page }) => {
      await page.goto('/');
      await page.locator('#quick-theme-select').selectOption(themeId);
      await expect(page.locator('html')).toHaveAttribute('data-dc-theme', themeId);

      const results = await new AxeBuilder({ page })
        .withTags(['wcag2a', 'wcag2aa'])
        .analyze();

      const severe = results.violations.filter(
        (v) => v.impact === 'critical' || v.impact === 'serious',
      );
      expect(severe, JSON.stringify(severe, null, 2)).toEqual([]);
    });
  }
});
