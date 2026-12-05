import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '@playwright/test';

const ALL_LIGHT_THEMES = [
  'islands-light',
  'intellij-light',
  'github-light',
  'solarized-light',
  'gruvbox-light-hard',
  'catppuccin-latte',
  'liquid-glass-light',
  'chalkdraw-paper',
  'quiet-light',
  'high-contrast-light',
] as const;

const ALL_DARK_THEMES = [
  'islands-dark',
  'darcula',
  'one-dark',
  'gruvbox-material-dark',
  'dracula',
  'nord',
  'catppuccin-mocha',
  'tokyo-night',
  'monokai-pro',
  'github-dark',
  'moonlight',
  'cozy-latte-dark',
  'graphite-pop',
  'high-contrast-dark',
] as const;

const ALL_24_THEMES = [...ALL_LIGHT_THEMES, ...ALL_DARK_THEMES] as const;

test.describe('Dev Commander Full 24-Theme WCAG AA & AXE Accessibility Suite (Prompt 060)', () => {
  test('has zero critical or serious AXE violations across all 10 light themes', async ({
    page,
  }) => {
    test.setTimeout(90_000);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');

    for (const themeId of ALL_LIGHT_THEMES) {
      await page.locator('#quick-theme-select').selectOption(themeId);
      await expect(page.locator('html')).toHaveAttribute('data-dc-theme', themeId);

      const results = await new AxeBuilder({ page })
        .withTags(['wcag2a', 'wcag2aa'])
        .analyze();
      const severe = results.violations.filter(
        (v) => v.impact === 'critical' || v.impact === 'serious',
      );
      expect(
        severe,
        `Theme ${themeId} had AXE violations:\n${JSON.stringify(severe, null, 2)}`,
      ).toEqual([]);
    }
  });

  test('has zero critical or serious AXE violations across all 14 dark themes', async ({
    page,
  }) => {
    test.setTimeout(90_000);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');

    for (const themeId of ALL_DARK_THEMES) {
      await page.locator('#quick-theme-select').selectOption(themeId);
      await expect(page.locator('html')).toHaveAttribute('data-dc-theme', themeId);

      const results = await new AxeBuilder({ page })
        .withTags(['wcag2a', 'wcag2aa'])
        .analyze();
      const severe = results.violations.filter(
        (v) => v.impact === 'critical' || v.impact === 'serious',
      );
      expect(
        severe,
        `Theme ${themeId} had AXE violations:\n${JSON.stringify(severe, null, 2)}`,
      ).toEqual([]);
    }
  });

  test('maintains WCAG AA (>= 4.5:1) contrast for --syn-operator on --ed-bg across all 24 color schemes', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');

    const failures = await page.evaluate((themes: readonly string[]) => {
      const parseRgb = (cssColor: string): [number, number, number] | null => {
        const probe = document.createElement('span');
        probe.style.color = cssColor;
        document.body.appendChild(probe);
        const resolved = getComputedStyle(probe).color;
        probe.remove();
        const match = resolved.match(/rgba?\((\d+),\s*(\d+),\s*(\d+)/i);
        if (!match) return null;
        return [Number(match[1]), Number(match[2]), Number(match[3])];
      };

      const relLuminance = ([r, g, b]: [number, number, number]): number => {
        const toLinear = (c: number) => {
          const s = c / 255;
          return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
        };
        return 0.2126 * toLinear(r) + 0.7152 * toLinear(g) + 0.0722 * toLinear(b);
      };

      const contrast = (fg: [number, number, number], bg: [number, number, number]): number => {
        const l1 = relLuminance(fg);
        const l2 = relLuminance(bg);
        const lighter = Math.max(l1, l2);
        const darker = Math.min(l1, l2);
        return (lighter + 0.05) / (darker + 0.05);
      };

      const root = document.documentElement;
      const problems: {
        theme: string;
        operator: string;
        bg: string;
        ratio: number;
      }[] = [];

      for (const theme of themes) {
        root.setAttribute('data-dc-theme', theme);
        root.setAttribute('data-ed-scheme', theme);
        const style = getComputedStyle(root);
        const opVal = style.getPropertyValue('--syn-operator').trim();
        const bgVal = style.getPropertyValue('--ed-bg').trim();
        const opRgb = parseRgb(opVal);
        const bgRgb = parseRgb(bgVal);
        if (!opRgb || !bgRgb) {
          problems.push({ theme, operator: opVal, bg: bgVal, ratio: 0 });
          continue;
        }
        const ratio = Number(contrast(opRgb, bgRgb).toFixed(2));
        if (ratio < 4.5) {
          problems.push({ theme, operator: opVal, bg: bgVal, ratio });
        }
      }
      return problems;
    }, ALL_24_THEMES);

    expect(failures, JSON.stringify(failures, null, 2)).toEqual([]);
  });

  test('has zero critical or serious AXE violations in open Settings (Keymap & Color Scheme), Git, Compare, and Terminal in Light & Dark modes', async ({
    page,
  }) => {
    test.setTimeout(90_000);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');

    for (const themeId of ['islands-light', 'islands-dark'] as const) {
      await page.locator('#quick-theme-select').selectOption(themeId);
      await expect(page.locator('html')).toHaveAttribute('data-dc-theme', themeId);
      // Let 110ms CSS color transitions settle before AXE samples computed contrast
      await page.waitForTimeout(160);

      // Git, Compare, Terminal bottom tool windows
      for (const tabName of [/^Git$/i, /^Compare$/i, /^Terminal$/i]) {
        await page.getByRole('tab', { name: tabName }).click();
        const tabResults = await new AxeBuilder({ page })
          .withTags(['wcag2a', 'wcag2aa'])
          .analyze();
        const tabSevere = tabResults.violations.filter(
          (v) => v.impact === 'critical' || v.impact === 'serious',
        );
        expect(
          tabSevere,
          `${themeId} (${String(tabName)}) AXE violations:\n${JSON.stringify(tabSevere, null, 2)}`,
        ).toEqual([]);
      }

      // Open Settings Dialog -> Appearance, Keymap, Color Scheme
      await page.getByRole('button', { name: 'Open Appearance Settings' }).click();
      const dialog = page.locator('dialog[open]');
      await expect(dialog).toBeVisible();

      for (const pageLabel of ['Keymap', 'Color Scheme']) {
        const navItem = dialog.getByRole('treeitem', { name: pageLabel }).first();
        if (await navItem.isVisible()) {
          await navItem.click();
        }
        const dlgResults = await new AxeBuilder({ page })
          .withTags(['wcag2a', 'wcag2aa'])
          .analyze();
        const dlgSevere = dlgResults.violations.filter(
          (v) => v.impact === 'critical' || v.impact === 'serious',
        );
        expect(
          dlgSevere,
          `${themeId} Settings/${pageLabel} AXE violations:\n${JSON.stringify(dlgSevere, null, 2)}`,
        ).toEqual([]);
      }

      await page.keyboard.press('Escape');
      await expect(dialog).toHaveCount(0);
    }
  });
});
