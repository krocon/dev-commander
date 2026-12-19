import AxeBuilder from '@axe-core/playwright';
import { expect, test, type Page } from '@playwright/test';

/**
 * Prompt 036 - axe (WCAG 2 A/AA) on the Compare with Clipboard dialog in light and dark themes,
 * and the German labels at 200 % UI zoom, in the browser preview (in-memory editor, real
 * `navigator.clipboard` with granted permissions; the desktop path is covered by
 * `e2e/desktop/compare-with-clipboard.spec.ts`).
 */

const DIALOG = '[data-testid="compare-clipboard-dialog"]';

async function prepare(page: Page, clipboardText: string): Promise<void> {
  await page.context().grantPermissions(['clipboard-read', 'clipboard-write'], {
    origin: 'http://localhost:1460',
  });
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/');
  await expect(page.locator('.se-tab').first()).toBeVisible();
  await page.evaluate((text) => navigator.clipboard.writeText(text), clipboardText);
  await page.locator('dc-super-editor textarea.se-ime-capture').first().focus();
}

async function runFromPalette(page: Page, paletteButton: string, query: string): Promise<void> {
  await page.getByRole('button', { name: paletteButton }).click();
  await expect(page.locator('.dc-palette-input')).toBeFocused();
  await page.keyboard.type(query);
  const option = page.locator('[role="option"]').filter({ hasText: query }).first();
  await expect(option).toBeVisible();
  await page.keyboard.press('Enter');
  await expect(page.locator(DIALOG)).toBeVisible();
  await expect(page.locator('[data-testid="ccd-status"]')).not.toHaveText(/Computing|berechnet/);
}

async function expectNoSevereAxeViolations(page: Page, selector: string): Promise<void> {
  const results = await new AxeBuilder({ page })
    .include(selector)
    .withTags(['wcag2a', 'wcag2aa'])
    .analyze();
  const severe = results.violations.filter(
    (v) => v.impact === 'critical' || v.impact === 'serious',
  );
  expect(severe, JSON.stringify(severe, null, 2)).toEqual([]);
}

for (const themeId of ['islands-light', 'islands-dark']) {
  test(`Compare with Clipboard dialog has no serious axe violations (${themeId})`, async ({
    page,
  }) => {
    await prepare(page, 'export const changed = true;\nconsole.log(changed);\n');
    await page.locator('#quick-theme-select').selectOption(themeId);
    await expect(page.locator('html')).toHaveAttribute('data-dc-theme', themeId);
    await page.locator('dc-super-editor textarea.se-ime-capture').first().focus();
    await runFromPalette(
      page,
      'Open Search Everywhere / Command Palette',
      'Compare with Clipboard',
    );
    await expect(
      page.locator('dialog:has([data-testid="compare-clipboard-dialog"]) .dc-modal-title'),
    ).toContainText('Clipboard vs ');
    await expect(page.locator('[data-testid="fc-left-title"]')).toHaveText('From clipboard');
    await expect(page.locator('[data-testid="fc-sync-scroll-btn"]')).toHaveAttribute(
      'aria-pressed',
      'true',
    );
    await expect(page.locator('[data-testid="fc-jump-to-source-btn"]')).toBeVisible();
    await expect(page.locator('[data-testid="ccd-apply-btn"]')).toBeDisabled();

    const modalRoot = 'dialog:has([data-testid="compare-clipboard-dialog"])';
    await expectNoSevereAxeViolations(page, modalRoot);

    // Prompt 037: apply hunk >> -> Close triggers discard confirmation modal (axe + focus on Cancel).
    await page.locator('[data-testid="fc-apply-hunk-right"]').first().click();
    await expect(page.locator('[data-testid="ccd-apply-btn"]')).toBeEnabled();
    await page.locator('[data-testid="ccd-close-btn"]').click();
    const discardModal = 'dialog:has([data-testid="ccd-discard-dialog"])';
    await expect(page.locator(discardModal)).toBeVisible();
    await expect(page.locator('[data-testid="ccd-discard-cancel"]')).toBeFocused();
    await expectNoSevereAxeViolations(page, discardModal);
    await page.locator('[data-testid="ccd-discard-confirm"]').click();
    await expect(page.locator(DIALOG)).toHaveCount(0);

    // Prompt 037 (G3): stale banner with role="status" and Refresh button (whole-document reload).
    await runFromPalette(
      page,
      'Open Search Everywhere / Command Palette',
      'Compare with Clipboard',
    );
    await page.evaluate(async () => {
      const ng = (window as unknown as { ng?: { getComponent(el: Element): unknown } }).ng;
      const editorEl = document.querySelector('dc-super-editor');
      if (!ng || !editorEl) {
        throw new Error('Angular dev helper or dc-super-editor not available');
      }
      const editor = ng.getComponent(editorEl) as {
        activeBufferId(): string | null;
        backend: { reloadBuffer(id: string, text: string): Promise<unknown> };
        buffersSvc: { refreshPrimaryFrame(): Promise<void> };
      };
      const id = editor.activeBufferId();
      if (!id) throw new Error('No active buffer');
      await editor.backend.reloadBuffer(id, '// reloaded on disk\nexport const v = 2;\n');
      await editor.buffersSvc.refreshPrimaryFrame();
    });
    const staleBanner = page.locator('[data-testid="ccd-stale-banner"]');
    await expect(staleBanner).toBeVisible();
    await expect(staleBanner).toHaveAttribute('role', 'status');
    await expect(page.locator('[data-testid="ccd-refresh-btn"]')).toBeVisible();
    await expect(page.locator('[data-testid="ccd-apply-btn"]')).toBeDisabled();
    await expectNoSevereAxeViolations(page, modalRoot);
    await page.locator('[data-testid="ccd-refresh-btn"]').click();
    await expect(staleBanner).toHaveCount(0);
    await page.keyboard.press('Escape');
    await expect(page.locator(DIALOG)).toHaveCount(0);

    // Prompt 037 (G3): stale banner with role="alert" and Close button (selection conflict on Apply).
    await page.evaluate(async () => {
      const ng = (window as unknown as { ng?: { getComponent(el: Element): unknown } }).ng;
      const editorEl = document.querySelector('dc-super-editor');
      if (!ng || !editorEl) {
        throw new Error('Angular dev helper or dc-super-editor not available');
      }
      const editor = ng.getComponent(editorEl) as {
        activeBufferId(): string | null;
        backend: {
          setSelection(
            id: string,
            anchor: { line: number; column: number },
            head: { line: number; column: number },
          ): Promise<unknown>;
        };
        buffersSvc: { refreshPrimaryFrame(): Promise<void> };
      };
      const id = editor.activeBufferId();
      if (!id) throw new Error('No active buffer');
      await editor.backend.setSelection(id, { line: 1, column: 1 }, { line: 2, column: 1 });
      await editor.buffersSvc.refreshPrimaryFrame();
    });
    await runFromPalette(
      page,
      'Open Search Everywhere / Command Palette',
      'Compare with Clipboard',
    );
    await page.locator('[data-testid="fc-apply-hunk-right"]').first().click();
    await expect(page.locator('[data-testid="ccd-apply-btn"]')).toBeEnabled();
    await page.evaluate(async () => {
      const ng = (window as unknown as { ng?: { getComponent(el: Element): unknown } }).ng;
      const editorEl = document.querySelector('dc-super-editor');
      if (!ng || !editorEl) {
        throw new Error('Angular dev helper or dc-super-editor not available');
      }
      const editor = ng.getComponent(editorEl) as {
        activeBufferId(): string | null;
        backend: { reloadBuffer(id: string, text: string): Promise<unknown> };
      };
      const id = editor.activeBufferId();
      if (!id) throw new Error('No active buffer');
      await editor.backend.reloadBuffer(id, '// concurrent backend edit\nexport const v = 3;\n');
    });
    await page.locator('[data-testid="ccd-apply-btn"]').click();
    await expect(staleBanner).toBeVisible();
    await expect(staleBanner).toHaveAttribute('role', 'alert');
    await expect(page.locator('[data-testid="ccd-stale-close-btn"]')).toBeVisible();
    await expect(page.locator('[data-testid="ccd-refresh-btn"]')).toHaveCount(0);
    await expect(page.locator('[data-testid="ccd-apply-btn"]')).toBeDisabled();
    await expectNoSevereAxeViolations(page, modalRoot);
    await page.locator('[data-testid="ccd-stale-close-btn"]').click();
    await expect(page.locator(discardModal)).toBeVisible();
    await page.locator('[data-testid="ccd-discard-confirm"]').click();
    await expect(page.locator(DIALOG)).toHaveCount(0);

    // Prompt 037: read-only lock banner has no axe violations in light/dark themes.
    await page.locator('dc-super-editor .se-tab.active').first().click({ button: 'right' });
    await page
      .locator('[role="menuitem"], [role="menuitemcheckbox"]')
      .filter({ hasText: 'Make File Read-Only' })
      .first()
      .click();
    await runFromPalette(
      page,
      'Open Search Everywhere / Command Palette',
      'Compare with Clipboard',
    );
    await expect(page.locator('[data-testid="ccd-lock-banner"]')).toBeVisible();
    await expectNoSevereAxeViolations(page, modalRoot);

    // Escape closes the clean dialog and gives the focus back to the editor.
    await page.keyboard.press('Escape');
    await expect(page.locator(DIALOG)).toHaveCount(0);
    await expect(page.locator('dc-super-editor textarea.se-ime-capture').first()).toBeFocused();
  });
}

test('German labels of the dialog fit at 200 % UI zoom', async ({ page }) => {
  await prepare(page, 'a\nb\n');
  await page.locator('[data-testid="dc-status-locale-pill"]').click();
  await page.locator('[data-testid="dc-settings-language-select"]').selectOption('de');
  await page.locator('dc-settings-dialog').getByRole('button', { name: 'OK', exact: true }).click();
  await expect(page.locator('html')).toHaveAttribute('lang', 'de');
  await page.locator('dc-super-editor textarea.se-ime-capture').first().focus();
  await runFromPalette(
    page,
    'Überall suchen / Befehlspalette öffnen',
    'Mit Zwischenablage vergleichen',
  );
  await page.evaluate(() => document.documentElement.style.setProperty('--dc-ui-zoom', '2'));
  const dialog = page.locator(DIALOG);
  await expect(
    page.locator('dialog:has([data-testid="compare-clipboard-dialog"]) .dc-modal-title'),
  ).toContainText('Zwischenablage vs. ');
  await expect(dialog.locator('[data-testid="fc-left-title"]')).toHaveText(
    'Aus der Zwischenablage',
  );
  await expect(dialog.locator('[data-testid="fc-left-info"]')).toContainText('Zeilen');
  const clipped = await dialog.evaluate((root) =>
    Array.from(
      root.querySelectorAll(
        '[data-testid="ccd-status"], [data-testid="fc-left-title"], [data-testid="fc-left-info"], [data-testid="fc-right-info"]',
      ),
    )
      .filter((el) => el.scrollWidth > el.clientWidth + 1)
      .map((el) => el.textContent?.trim()),
  );
  expect(clipped).toEqual([]);
});
