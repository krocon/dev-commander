import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page, type TestInfo } from '@playwright/test';

/**
 * Live color editor (design 042) with two real pages: the app and the window of the editor, that is
 * a popup without the desktop shell. Not covered: what only real windows have (focus, position,
 * closing with a question), see `scripts/theme-studio-app-check.mjs`.
 */

const SURFACE = '--dc-bg-surface';

async function openApp(page: Page): Promise<void> {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto('/');
  await expect(page.locator('[data-dc-editor-surface="true"]').first()).toBeVisible({
    timeout: 20_000,
  });
}

async function runAction(page: Page, title: string): Promise<void> {
  const input = page.locator('dc-command-palette input').first();
  await page.keyboard.press('Shift+Meta+P');
  if (!(await input.isVisible().catch(() => false))) {
    await page.waitForTimeout(400);
  }
  if (!(await input.isVisible().catch(() => false))) {
    await page.keyboard.press('Control+Shift+P');
  }
  await input.fill(title);
  await expect(page.locator('dc-command-palette')).toContainText(title);
  await input.press('Enter');
}

async function openStudio(page: Page): Promise<Page> {
  const popup = page.waitForEvent('popup');
  await runAction(page, 'Live Color Editor');
  const studio = await popup;
  await studio.setViewportSize({ width: 380, height: 900 });
  await expect(studio.locator('dc-studio-footer')).toBeVisible({ timeout: 20_000 });
  return studio;
}

/** A color of the app as it is painted. */
const colorOf = (page: Page, token: string): Promise<string> =>
  page.evaluate((name) => {
    const probe = document.body.appendChild(document.createElement('i'));
    probe.style.color = `var(${name})`;
    const { color } = getComputedStyle(probe);
    probe.remove();
    return color;
  }, token);

async function setColor(studio: Page, token: string, value: string): Promise<void> {
  await studio.locator(`dc-token-list [data-key="${token}"]`).click();
  const field = studio.locator('dc-color-editor input.hex');
  await field.fill(value);
  await field.press('Enter');
}

const shot = (page: Page, info: TestInfo, name: string): Promise<Buffer> =>
  page.screenshot({ path: info.outputPath(`${name}.png`) });

test.describe('Live color editor', () => {
  test('shows every change in the app at once and saves it as a copy', async ({ page }, info) => {
    await openApp(page);
    const before = await colorOf(page, SURFACE);
    const studio = await openStudio(page);
    await shot(studio, info, 'studio-start');

    await setColor(studio, SURFACE, '#ffe0e0');
    await expect.poll(() => colorOf(page, SURFACE)).toBe('rgb(255, 224, 224)');
    await shot(page, info, 'app-changed');
    await shot(studio, info, 'studio-changed');

    // the keys of the editor work there, not in the app
    await studio.locator('dc-studio-toolbar [data-id=undo]').click();
    await expect.poll(() => colorOf(page, SURFACE)).toBe(before);
    await studio.locator('dc-studio-toolbar [data-id=redo]').click();

    await studio.locator('dc-studio-header input').fill('Rose');
    await studio.locator('dc-studio-footer [data-id=save]').click();
    await expect(studio.locator('dc-studio-footer [role=status]')).toContainText('Rose');

    // unsaved again: closing asks, "Discard" brings the saved theme back
    await setColor(studio, SURFACE, '#00ff00');
    await expect.poll(() => colorOf(page, SURFACE)).toBe('rgb(0, 255, 0)');
    await studio.locator('dc-studio-footer [data-id=close]').click();
    await shot(studio, info, 'studio-question');
    await studio.locator('dc-studio-footer [data-id=discard]').click();
    await expect.poll(() => colorOf(page, SURFACE)).toBe('rgb(255, 224, 224)');
  });

  test('is accessible in both looks', async ({ page }) => {
    await openApp(page);
    const studio = await openStudio(page);
    await studio.locator(`dc-token-list [data-key="${SURFACE}"]`).click();
    for (const mode of ['light', 'dark']) {
      await studio.evaluate((look) => {
        document.documentElement.setAttribute('data-dc-theme', `islands-${look}`);
        document.documentElement.setAttribute('data-ed-scheme', `islands-${look}`);
        document.documentElement.style.colorScheme = look;
      }, mode);
      const { violations } = await new AxeBuilder({ page: studio })
        .withTags(['wcag2a', 'wcag2aa'])
        .analyze();
      const severe = violations.filter((v) => v.impact === 'critical' || v.impact === 'serious');
      expect(
        severe.map((v) => [
          v.id,
          v.nodes.slice(0, 5).map((n) => `${n.target} ${n.failureSummary}`),
        ]),
        mode,
      ).toEqual([]);
    }
  });
});
