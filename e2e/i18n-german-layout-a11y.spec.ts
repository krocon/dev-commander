import AxeBuilder from '@axe-core/playwright';
import { expect, Page, test } from '@playwright/test';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

interface ClipViolation {
  selector: string;
  text: string;
  scrollWidth: number;
  clientWidth: number;
  right: number;
  viewportWidth: number;
}

async function auditViewport1024(page: Page, scopeSelectors: readonly string[]): Promise<ClipViolation[]> {
  return page.evaluate((selectors: readonly string[]) => {
    const vw = window.innerWidth;
    const violations: ClipViolation[] = [];

    if (document.documentElement.scrollWidth > vw + 1) {
      violations.push({
        selector: 'html',
        text: 'document horizontal overflow',
        scrollWidth: document.documentElement.scrollWidth,
        clientWidth: vw,
        right: document.documentElement.scrollWidth,
        viewportWidth: vw,
      });
    }

    for (const scopeSel of selectors) {
      const scope = document.querySelector<HTMLElement>(scopeSel);
      if (!scope) continue;
      const scopeStyle = getComputedStyle(scope);
      if (scopeStyle.display === 'none' || scopeStyle.visibility === 'hidden') continue;

      const scopeRect = scope.getBoundingClientRect();
      if (scopeRect.width > 0 && scopeRect.right > vw + 2) {
        violations.push({
          selector: scopeSel,
          text: `container right=${Math.round(scopeRect.right)} > ${vw}`,
          scrollWidth: Math.round(scope.scrollWidth),
          clientWidth: Math.round(scope.clientWidth),
          right: Math.round(scopeRect.right),
          viewportWidth: vw,
        });
      }

      const controls = scope.querySelectorAll<HTMLElement>(
        'button, [role="tab"], [role="menuitem"], h1, h2, h3',
      );
      for (const el of controls) {
        const rect = el.getBoundingClientRect();
        if (rect.width === 0 || rect.height === 0) continue;
        const st = getComputedStyle(el);
        if (st.display === 'none' || st.visibility === 'hidden') continue;

        // Skip intentionally scrollable horizontal tab strips (e.g., .bottom-tabs) when checking right edge
        const inScrollStrip = Boolean(el.closest('.bottom-tabs, .se-tabs-strip'));
        if (!inScrollStrip && rect.right > vw + 2) {
          violations.push({
            selector: `${scopeSel} > ${el.tagName.toLowerCase()}.${Array.from(el.classList).join('.')}`,
            text: (el.textContent ?? '').trim().slice(0, 60),
            scrollWidth: Math.round(el.scrollWidth),
            clientWidth: Math.round(el.clientWidth),
            right: Math.round(rect.right),
            viewportWidth: vw,
          });
        }

        // Check unintentional clipping on visible single-line buttons without explicit ellipsis truncation
        const allowsEllipsis =
          st.textOverflow === 'ellipsis' ||
          Boolean(el.querySelector('.stripe-label, .active-file-chip, .project-badge-name'));
        if (
          !allowsEllipsis &&
          !inScrollStrip &&
          el.clientWidth > 0 &&
          el.scrollWidth > el.clientWidth + 3 &&
          st.overflowX !== 'auto' &&
          st.overflowX !== 'scroll'
        ) {
          violations.push({
            selector: `${scopeSel} > ${el.tagName.toLowerCase()}.${Array.from(el.classList).join('.')}`,
            text: (el.textContent ?? '').trim().slice(0, 60),
            scrollWidth: Math.round(el.scrollWidth),
            clientWidth: Math.round(el.clientWidth),
            right: Math.round(rect.right),
            viewportWidth: vw,
          });
        }
      }
    }

    return violations;
  }, scopeSelectors);
}

async function assertAxeClean(page: Page, contextLabel: string): Promise<void> {
  const results = await new AxeBuilder({ page })
    .withTags(['wcag2a', 'wcag2aa'])
    .analyze();
  const severe = results.violations.filter(
    (v) => v.impact === 'critical' || v.impact === 'serious',
  );
  expect(
    severe,
    `AXE violations in "${contextLabel}":\n${JSON.stringify(severe, null, 2)}`,
  ).toEqual([]);
}

test.describe('Prompt 029: German UI at 1024x768 Layout, Overflow/Clipping, Bilingual Search & AXE A11y', () => {
  let screenshotDir = '';

  test.beforeAll(() => {
    screenshotDir = fs.mkdtempSync(path.join(os.tmpdir(), 'dc-p029-1024x768-'));
  });

  test.afterAll(() => {
    if (screenshotDir) {
      fs.rmSync(screenshotDir, { recursive: true, force: true });
    }
  });

  test('renders German main workbench across all 24 themes, Command Palette, Settings Sync, and Onboarding Wizard cleanly at 1024x768 with 0 clipping and 0 AXE violations', async ({
    page,
  }) => {
    test.setTimeout(180_000);
    await page.setViewportSize({ width: 1024, height: 768 });
    await page.goto('/');

    // Wait for workbench toolbar & status bar
    await expect(page.locator('dc-workbench-toolbar')).toBeVisible();
    await expect(page.locator('[data-testid="dc-status-locale-pill"]')).toBeVisible();

    // Switch live to German via Status Bar locale pill -> verify Draft live-preview + Cancel revert (#13), then commit with OK!
    await page.locator('[data-testid="dc-status-locale-pill"]').click();
    const langSelect = page.locator('[data-testid="dc-settings-language-select"]');
    await expect(langSelect).toBeVisible();
    await langSelect.selectOption('de');
    await expect(page.locator('html')).toHaveAttribute('lang', 'de');
    // Pressing Escape (Cancel) cleanly reverts the previewed language back to 'en'
    await page.keyboard.press('Escape');
    await expect(page.locator('html')).toHaveAttribute('lang', 'en');

    // Re-open Settings, select German, and commit via OK button (NO restart!)
    await page.locator('[data-testid="dc-status-locale-pill"]').click();
    await expect(langSelect).toBeVisible();
    await langSelect.selectOption('de');
    await expect(page.locator('html')).toHaveAttribute('lang', 'de');
    await page.locator('dc-settings-dialog').getByRole('button', { name: 'OK', exact: true }).click();
    await expect(page.locator('dc-menu-bar')).toContainText('Datei');
    await expect(page.locator('dc-menu-bar')).toContainText('Bearbeiten');
    await expect(page.locator('dc-menu-bar')).toContainText('Hilfe');
    await expect(page.locator('[data-testid="dc-status-locale-pill"]')).toContainText('DE');
    // Verify short toolbar Settings label ('Einstellungen') while preserving full aria-label (#11)
    const settingsBtn = page.locator(
      'dc-workbench-toolbar button[aria-label="Erscheinungsbild-Einstellungen öffnen"]',
    );
    await expect(settingsBtn).toHaveText('Einstellungen');

    // Verify 1024x768 German layout & 0 clipping across ALL 24 themes (10 Light + 14 Dark)
    const allThemeIds = await page.locator('#quick-theme-select option').evaluateAll((opts) =>
      opts.map((o) => (o as HTMLOptionElement).value),
    );
    expect(allThemeIds.length).toBeGreaterThanOrEqual(24);

    const axeSampleThemes = new Set([
      'islands-light',
      'solarized-light',
      'islands-dark',
      'tokyo-night-storm',
    ]);

    for (const themeId of allThemeIds) {
      await page.locator('#quick-theme-select').selectOption(themeId);
      await expect(page.locator('html')).toHaveAttribute('data-dc-theme', themeId);

      const clipViolations = await auditViewport1024(page, [
        'dc-workbench-toolbar',
        'dc-menu-bar',
        'dc-workbench-status-bar',
        'dc-workbench-bottom-dock',
        'dc-workbench-left-dock',
      ]);
      expect(
        clipViolations,
        `1024x768 German layout/clipping issues (${themeId}):\n${JSON.stringify(clipViolations, null, 2)}`,
      ).toEqual([]);

      if (axeSampleThemes.has(themeId)) {
        await page.screenshot({
          path: path.join(screenshotDir, `workbench-de-${themeId}-1024x768.png`),
          fullPage: false,
        });
        await assertAxeClean(page, `German Workbench 1024x768 (${themeId})`);
      }
    }
    await page.locator('#quick-theme-select').selectOption('islands-light');

    // Open Command Palette in German via localized toolbar button -> verify bilingual DE & EN search + screenshot + AXE
    await page.getByRole('button', { name: /Überall suchen/i }).click();
    const paletteInput = page.locator('.dc-palette-input');
    await expect(paletteInput).toBeVisible();

    // English query finds German localized item!
    await paletteInput.fill('Settings Sync');
    await expect(page.locator('.dc-palette-list')).toContainText('Einstellungen synchronisieren');
    await page.screenshot({
      path: path.join(screenshotDir, 'command-palette-de-bilingual-1024x768.png'),
    });
    await assertAxeClean(page, 'German Command Palette 1024x768');

    // Open Settings Sync directly from Command Palette (press Enter)
    await paletteInput.press('Enter');
    await expect(page.locator('[data-testid="dc-sync-secret-badge"]')).toBeVisible();
    await page.screenshot({
      path: path.join(screenshotDir, 'settings-sync-de-1024x768.png'),
    });

    // Verify bilingual Settings search in German UI: "Keymap" matches "Tastenkürzel"
    const settingsSearch = page.locator('#dc-settings-search-input');
    await settingsSearch.fill('Keymap');
    await expect(page.locator('dc-settings-dialog [role="tree"]')).toContainText('Tastenkürzel');
    await settingsSearch.fill('');

    // Verify Settings Dialog fits cleanly inside 1024x768 with 0 clipping and 0 AXE issues
    const settingsClips = await auditViewport1024(page, ['dc-settings-dialog']);
    expect(
      settingsClips,
      `Settings Dialog 1024x768 German clipping:\n${JSON.stringify(settingsClips, null, 2)}`,
    ).toEqual([]);
    await assertAxeClean(page, 'German Settings Sync Dialog 1024x768');

    // Navigate to Appearance -> Launch Onboarding Wizard
    await page.locator('[data-settings-page="appearance"]').click();
    const rerunOnboardingBtn = page.locator('[data-testid="dc-settings-open-onboarding-btn"]');
    await expect(rerunOnboardingBtn).toBeVisible();
    await rerunOnboardingBtn.click();

    // Verify native <dialog> Onboarding Wizard in German at 1024x768
    const onboardingDialog = page.locator('dialog[data-testid="dc-onboarding-dialog"]');
    await expect(onboardingDialog).toBeVisible();
    await expect(onboardingDialog).toContainText('Willkommen bei Dev Commander');
    await page.screenshot({
      path: path.join(screenshotDir, 'onboarding-de-step1-1024x768.png'),
    });

    const onboardingClips = await auditViewport1024(page, [
      'dialog[data-testid="dc-onboarding-dialog"]',
    ]);
    expect(
      onboardingClips,
      `Onboarding Wizard 1024x768 German clipping:\n${JSON.stringify(onboardingClips, null, 2)}`,
    ).toEqual([]);
    await assertAxeClean(page, 'German Onboarding Wizard Step 1 (1024x768)');

    // Step through to Editor Import, Keymap, AI, and Finish
    await page.locator('[data-testid="dc-ob-next-btn"]').click();
    await expect(onboardingDialog).toContainText('Von einem anderen Editor umsteigen');
    await page.screenshot({
      path: path.join(screenshotDir, 'onboarding-de-step2-1024x768.png'),
    });
    await assertAxeClean(page, 'German Onboarding Wizard Step 2 (1024x768)');

    await page.locator('[data-testid="dc-ob-next-btn"]').click();
    await expect(onboardingDialog).toContainText('Tastenkürzel-Vorlage');
    await page.locator('[data-testid="dc-ob-keymap-dc-standard"]').click();
    await expect(onboardingDialog.locator('input[name="ob-keymap"]:checked')).toHaveCount(1);
    await expect(onboardingDialog.locator('.dc-ob-card.selected')).toHaveCount(1);
    await page.locator('[data-testid="dc-ob-next-btn"]').click();
    await expect(onboardingDialog).toContainText('Ollama');
    await page.locator('[data-testid="dc-ob-next-btn"]').click();
    await page.locator('[data-testid="dc-ob-finish-btn"]').click();
    await expect(onboardingDialog).toBeHidden();

    // Confirm screenshots were genuinely written to temp dir
    const files = fs.readdirSync(screenshotDir);
    expect(files.length).toBeGreaterThanOrEqual(5);
  });
});
