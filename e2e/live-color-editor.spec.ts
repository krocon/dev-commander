import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Locator, type Page, type TestInfo } from '@playwright/test';

/**
 * Live color editor (design 042) with two real pages: the app and the window of the editor, that is
 * a popup without the desktop shell. Not covered: what only real windows have (focus, position,
 * closing with a question), see `desktop/live-color-editor.spec.ts`.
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

const hexOf = async (page: Page, token: string): Promise<string> => {
  const parts = (await colorOf(page, token)).match(/\d+/g) ?? [];
  return `#${parts.map((part) => Number(part).toString(16).padStart(2, '0')).join('')}`;
};

async function setColor(studio: Page, token: string, value: string): Promise<void> {
  const row = studio.locator(`dc-token-list [data-key="${token}"]`);
  await row.click();
  await expect(row).toHaveAttribute('aria-current', 'true');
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
    // the answer closes the window, sometimes before Playwright has finished the click
    const discard = studio.locator('dc-studio-footer [data-id=discard]');
    await expect(discard).toBeVisible();
    const closed = studio.waitForEvent('close');
    await discard.click().catch(() => undefined);
    await closed;
    await expect.poll(() => colorOf(page, SURFACE)).toBe('rgb(255, 224, 224)');
  });

  test('the pointer names the colors of a spot and never triggers anything', async ({
    page,
  }, info) => {
    await openApp(page);
    const studio = await openStudio(page);
    await studio.locator('[data-id=pointer]').click();
    const overlay = page.locator('dc-pick-overlay');
    await expect(overlay).toBeAttached();

    /** Moves the mouse there and compares the tokens the callout offers. */
    let step = 0;
    const expectAt = async (target: Locator, wanted: readonly string[]) => {
      const box = (await target.boundingBox())!;
      await expect
        .poll(async () => {
          await page.mouse.move(box.x + 12 + (step++ % 2), box.y + box.height / 2);
          return overlay
            .locator('[data-token]')
            .evaluateAll((rows) => rows.map((row) => row.getAttribute('data-token')));
        })
        .toEqual(expect.arrayContaining([...wanted]));
    };
    await expectAt(page.getByText('README.md', { exact: true }).first(), [
      '--dc-text',
      '--dc-bg-toolwindow',
    ]);
    await shot(page, info, 'pointer-text');
    await expectAt(page.locator('.mm-container').first(), ['--ed-text', '--syn-keyword']);

    // icons take no mouse events, their button has a hidden label as well
    const gear = page.getByRole('button', { name: /settings/i }).first();
    await expectAt(gear.locator('dc-icon'), ['--dc-text-muted']);

    // a click keeps the spot, opens its color in the editor, and presses no button
    const settings = page.locator('dc-settings-dialog dialog[open]');
    const box = (await gear.boundingBox())!;
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
    await expect(studio.locator('dc-picked-list button').first()).toBeVisible();
    await expect(studio.locator('dc-color-editor h2')).not.toBeEmpty();
    await expect(settings).toHaveCount(0);
    await shot(page, info, 'pointer-kept');
    await shot(studio, info, 'studio-spot');

    // the button that is on stays readable under the mouse
    const pointer = studio.locator('[data-id=pointer]');
    await pointer.hover();
    await expect(pointer).toHaveCSS('background-color', await colorOf(studio, '--dc-accent'));

    await page.keyboard.press('Escape');
    await page.keyboard.press('Escape');
    await expect(overlay).toHaveCount(0);
  });

  test('the eyedropper takes a color, equal colors change together, one step back', async ({
    page,
  }, info) => {
    await openApp(page);
    const studio = await openStudio(page);
    await setColor(studio, '--dc-bg-control', '#123456');
    await setColor(studio, '--dc-bg-tabwell', '#123456');
    await studio.locator('dc-same-color .find').click();
    await expect(studio.locator('dc-same-color li input:checked')).not.toHaveCount(0);
    await shot(studio, info, 'studio-same');
    const field = studio.locator('dc-color-editor input.hex');
    await field.fill('#654321');
    await field.press('Enter');
    await expect.poll(() => colorOf(page, '--dc-bg-control')).toBe('rgb(101, 67, 33)');
    await expect.poll(() => colorOf(page, '--dc-bg-tabwell')).toBe('rgb(101, 67, 33)');
    await studio.locator('[data-id=undo]').click();
    await expect.poll(() => colorOf(page, '--dc-bg-control')).toBe('rgb(18, 52, 86)');
    await expect.poll(() => colorOf(page, '--dc-bg-tabwell')).toBe('rgb(18, 52, 86)');

    await studio.locator('dc-token-list [data-key="--dc-accent"]').click();
    await studio.getByRole('button', { name: 'From main window' }).click();
    const status = page.locator('[data-dc-editor-surface="true"]').first();
    const box = (await status.boundingBox())!;
    await page.mouse.move(box.x + box.width - 160, box.y + box.height - 40);
    await page.mouse.click(box.x + box.width - 160, box.y + box.height - 40);
    await expect(field).toHaveValue(await hexOf(page, '--ed-bg'));
  });

  test('painted areas follow, and the settings for color vision stay in charge', async ({
    page,
  }) => {
    await openApp(page);
    const studio = await openStudio(page);
    const pixels = () =>
      page
        .locator('.mm-canvas')
        .first()
        .evaluate((canvas: HTMLCanvasElement) => canvas.toDataURL());
    const before = await pixels();
    await setColor(studio, '--syn-string', '#ff00ff');
    await expect.poll(pixels).not.toBe(before);

    // the colors for color vision win over the preview, whatever is changed
    await setColor(studio, '--dc-success', '#ff0000');
    await expect.poll(() => colorOf(page, '--dc-success')).toBe('rgb(255, 0, 0)');
    await page.evaluate(() => document.documentElement.setAttribute('data-dc-cvd', 'true'));
    expect(await colorOf(page, '--dc-success')).toBe('rgb(0, 114, 178)');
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
