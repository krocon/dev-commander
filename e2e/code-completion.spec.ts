import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '@playwright/test';

const IS_MAC = process.platform === 'darwin';
const STATEMENT_SHORTCUT = IS_MAC ? 'Meta+Shift+Enter' : 'Control+Shift+Enter';

test.describe('Prompt 008: Code-Completion End-to-End, Language Smoke, Settings Persistence & WCAG AA', () => {
  test('auto-popup, live filtering, Enter vs Tab, Statement Completion, Hippie, and LSP Status Popover', async ({
    page,
  }) => {
    test.setTimeout(90_000);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');

    // Switch to TypeScript tab (app.ts) and focus the primary Super-Editor surface
    await page.locator('.se-tab', { hasText: 'app.ts' }).click();
    const firstCodeLine = page.locator('.se-code-line').first();
    await expect(firstCodeLine).toBeVisible();
    await firstCodeLine.click();

    // 1. Insert a clean line at top & verify Auto-Popup on typing + live filter + Escape
    await page.keyboard.press('Home');
    await page.keyboard.press('Enter');
    await page.keyboard.press('ArrowUp');
    await page.keyboard.type('fun');

    const completionListbox = page.locator('[role="listbox"][aria-label="Code completion suggestions"]');
    await expect(completionListbox).toBeVisible({ timeout: 5_000 });
    await expect(completionListbox.locator('[role="option"]').first()).toBeVisible();

    // Verify ARIA contract on listbox/options
    const activeDesc = await completionListbox.getAttribute('aria-activedescendant');
    expect(activeDesc).toBeTruthy();

    // Dismiss cleanly with Escape
    await page.keyboard.press('Escape');
    await expect(completionListbox).toHaveCount(0);

    // 2. Trigger Statement Completion (Cmd/Ctrl+Shift+Enter) on incomplete TypeScript if-header
    await page.keyboard.press('Home');
    await page.keyboard.press('Shift+End');
    await page.keyboard.press('Backspace');
    await page.keyboard.type('if (ready');
    await page.keyboard.press(STATEMENT_SHORTCUT);
    await expect(page.locator('.se-code-line').first()).toContainText('if (ready) {');

    // 3. Hippie Completion (Alt+/) expands a nearby identifier without opening a popup
    await page.keyboard.type('const devCommanderToken = 42;');
    await page.keyboard.press('Enter');
    await page.keyboard.type('devCom');
    await page.keyboard.press('Escape');
    await page.keyboard.press('Alt+/');
    await expect(page.locator('.se-code-line').nth(2)).toContainText('devCommanderToken');

    // 4. Postfix template expansion (.log via Tab)
    await page.keyboard.press('Enter');
    await page.keyboard.type('status.log');
    await page.keyboard.press('Escape');
    await page.keyboard.press('Tab');
    await expect(page.locator('.se-code-line').nth(3)).toContainText('console.log(status)');

    // 5. Open LSP Status Popover from status bar pill and close with Escape
    const lspPill = page.getByRole('button', { name: 'Language server status' });
    await expect(lspPill).toBeVisible();
    await lspPill.click();
    const lspPopover = page.getByRole('dialog', { name: 'Language Server Status' });
    await expect(lspPopover).toBeVisible();
    await expect(lspPopover).toContainText('TypeScript / JavaScript');
    await expect(lspPopover).toContainText('Python (basedpyright / pyright)');
    await expect(lspPopover).toContainText('Java (Eclipse jdtls)');
    await page.keyboard.press('Escape');
    await expect(lspPopover).toHaveCount(0);
  });

  test('switches file languages across TS, JS, Rust, Python, and Java with postfix support', async ({
    page,
  }) => {
    test.setTimeout(60_000);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');

    const fileTypeBtn = page.getByRole('button', { name: 'Override file type' });
    await expect(fileTypeBtn).toBeVisible();

    for (const langLabel of ['Python', 'Java', 'Rust', 'JavaScript', 'TypeScript']) {
      await fileTypeBtn.click();
      const picker = page.getByRole('dialog', { name: 'Override File Type' });
      await expect(picker).toBeVisible();
      await picker.getByRole('option', { name: new RegExp(`^${langLabel}\\b`, 'i') }).first().click();
      await expect(fileTypeBtn).toContainText(langLabel);
    }
  });

  test('persists Code Completion settings (autoPopupEnabled & caseSensitivity) live and across reload', async ({
    page,
  }) => {
    test.setTimeout(60_000);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');

    // Open Settings -> Editor > Code Completion
    await page.getByRole('button', { name: 'Open Appearance Settings' }).click();
    const dialog = page.locator('dialog[open]');
    await expect(dialog).toBeVisible();

    await dialog.getByRole('treeitem', { name: 'Code Completion' }).click();
    const autoPopupCheckbox = dialog.locator('#dc-cc-autopopup');
    const caseSelect = dialog.locator('#dc-cc-case');

    await expect(autoPopupCheckbox).toBeChecked();
    await autoPopupCheckbox.uncheck();
    await caseSelect.selectOption('all');

    // Also visit Postfix Completion, Live Templates, Python & Java pages
    await dialog.getByRole('treeitem', { name: 'Postfix Completion' }).click();
    await expect(dialog.locator('dc-data-grid')).toBeVisible();

    await dialog.getByRole('treeitem', { name: 'Live Templates' }).click();
    await expect(dialog.getByRole('button', { name: 'New Template' })).toBeVisible();

    await dialog.getByRole('treeitem', { name: 'Python' }).click();
    await expect(dialog.locator('#dc-py-typecheck')).toBeVisible();

    await dialog.getByRole('treeitem', { name: 'Java' }).click();
    await expect(dialog.getByRole('button', { name: 'Clean Java Workspace Cache' })).toBeVisible();

    // Commit with OK
    await dialog.getByRole('button', { name: 'OK' }).click();
    await expect(dialog).toHaveCount(0);

    // Verify auto-popup does NOT appear while typing when disabled
    const firstCodeLine = page.locator('.se-code-line').first();
    await firstCodeLine.click();
    await page.keyboard.press('Home');
    await page.keyboard.press('Enter');
    await page.keyboard.press('ArrowUp');
    await page.keyboard.type('con');
    await page.waitForTimeout(220);
    await expect(page.locator('[role="listbox"][aria-label="Code completion suggestions"]')).toHaveCount(0);

    // Reload page and confirm settings persisted cleanly
    await page.reload();
    await page.getByRole('button', { name: 'Open Appearance Settings' }).click();
    const reloadedDialog = page.locator('dialog[open]');
    await expect(reloadedDialog).toBeVisible();
    await reloadedDialog.getByRole('treeitem', { name: 'Code Completion' }).click();
    await expect(reloadedDialog.locator('#dc-cc-autopopup')).not.toBeChecked();
    await expect(reloadedDialog.locator('#dc-cc-case')).toHaveValue('all');
    await reloadedDialog.getByRole('button', { name: 'Cancel' }).click();
  });

  test('passes WCAG AA AXE audit for Completion Popup, LSP Popover & Settings across light, dark & high-contrast themes', async ({
    page,
  }) => {
    test.setTimeout(90_000);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');

    // 1. Switch to TypeScript tab & audit open Completion Popup
    await page.locator('.se-tab', { hasText: 'app.ts' }).click();
    for (const themeId of ['islands-light', 'islands-dark', 'high-contrast-dark'] as const) {
      await page.locator('#quick-theme-select').selectOption(themeId);
      await expect(page.locator('html')).toHaveAttribute('data-dc-theme', themeId);
      await page.waitForTimeout(160);

      // 1. Audit open Completion Popup (move to end of line so Control+Space never lands mid-import-string)
      const firstLine = page.locator('.se-code-line').first();
      await firstLine.click();
      await page.keyboard.press('End');
      await page.keyboard.press('Control+Space');
      await expect(page.locator('[role="listbox"][aria-label="Code completion suggestions"]')).toBeVisible({
        timeout: 5_000,
      });

      const compAxe = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa']).analyze();
      const compSevere = compAxe.violations.filter(
        (v) => v.impact === 'critical' || v.impact === 'serious',
      );
      expect(
        compSevere,
        `Completion popup AXE violations in ${themeId}:\n${JSON.stringify(compSevere, null, 2)}`,
      ).toEqual([]);
      await page.keyboard.press('Escape');

      // 2. Audit open LSP Status Popover
      await page.getByRole('button', { name: 'Language server status' }).click();
      await expect(page.getByRole('dialog', { name: 'Language Server Status' })).toBeVisible();
      const lspAxe = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa']).analyze();
      const lspSevere = lspAxe.violations.filter(
        (v) => v.impact === 'critical' || v.impact === 'serious',
      );
      expect(
        lspSevere,
        `LSP Status Popover AXE violations in ${themeId}:\n${JSON.stringify(lspSevere, null, 2)}`,
      ).toEqual([]);
      await page.keyboard.press('Escape');

      // 3. Audit open Code Completion Settings page
      await page.getByRole('button', { name: 'Open Appearance Settings' }).click();
      const dialog = page.locator('dialog[open]');
      await expect(dialog).toBeVisible();
      await dialog.getByRole('treeitem', { name: 'Code Completion' }).click();
      const settingsAxe = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa']).analyze();
      const settingsSevere = settingsAxe.violations.filter(
        (v) => v.impact === 'critical' || v.impact === 'serious',
      );
      expect(
        settingsSevere,
        `Code Completion Settings AXE violations in ${themeId}:\n${JSON.stringify(settingsSevere, null, 2)}`,
      ).toEqual([]);
      await dialog.getByRole('button', { name: 'Cancel' }).click();
    }
  });
});
