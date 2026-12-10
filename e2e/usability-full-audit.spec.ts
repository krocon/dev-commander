import fs from 'node:fs';
import path from 'node:path';
import { expect, Page, test } from '@playwright/test';

async function findNestedVerticalScrollbars(page: Page, scopeSelector: string): Promise<string[]> {
  return page.evaluate((sel: string) => {
    const root = document.querySelector(sel);
    if (!root) {
      return [`MISSING:${sel}`];
    }

    const isVisible = (el: Element): boolean => {
      const s = getComputedStyle(el);
      if (s.display === 'none' || s.visibility === 'hidden' || Number(s.opacity) === 0) {
        return false;
      }
      const r = el.getBoundingClientRect();
      return r.width > 2 && r.height > 2;
    };

    const isScrollableY = (el: Element): boolean => {
      const s = getComputedStyle(el);
      return (
        (s.overflowY === 'auto' || s.overflowY === 'scroll') &&
        el.scrollHeight > el.clientHeight + 2 &&
        el.clientHeight > 20
      );
    };

    const describe = (el: Element): string => {
      const tag = el.tagName.toLowerCase();
      const cls =
        typeof el.className === 'string'
          ? el.className.trim().split(/\s+/).slice(0, 2).join('.')
          : '';
      return `${tag}${cls ? `.${cls}` : ''}`;
    };

    const allEls = [root, ...Array.from(root.querySelectorAll('*'))].filter(isVisible);
    const scrollYSet = new Set(allEls.filter(isScrollableY));
    const nested: string[] = [];

    for (const el of scrollYSet) {
      let parent = el.parentElement;
      while (parent && root.contains(parent)) {
        if (scrollYSet.has(parent)) {
          nested.push(
            `${describe(parent)}(${parent.clientHeight}/${parent.scrollHeight}) > ${describe(el)}(${el.clientHeight}/${el.scrollHeight})`,
          );
          break;
        }
        parent = parent.parentElement;
      }
    }
    return nested;
  }, scopeSelector);
}

test.describe('Dev Commander Comprehensive Usability, Functional & Wave-5 Audit', () => {
  test('audits all 12 Menu Bar categories, viewport containment, and zero runtime errors', async ({
    page,
  }) => {
    const consoleErrors: string[] = [];
    const pageErrors: string[] = [];
    page.on('console', (msg) => {
      if (msg.type() === 'error') consoleErrors.push(msg.text());
    });
    page.on('pageerror', (err) => pageErrors.push(String(err)));

    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');
    await expect(page.locator('.se-code-line').first()).toBeVisible();

    const triggers = page.locator('.dc-menubar-trigger');
    const count = await triggers.count();
    expect(count).toBeGreaterThanOrEqual(11);

    for (let i = 0; i < count; i++) {
      const trigger = triggers.nth(i);
      await trigger.click();
      const dropdown = page.locator('.dc-menubar-dropdown').first();
      await expect(dropdown).toBeVisible();

      const box = await dropdown.boundingBox();
      expect(box).not.toBeNull();
      expect(box!.x).toBeGreaterThanOrEqual(-1);
      expect(box!.x + box!.width).toBeLessThanOrEqual(1442);
      expect(box!.y + box!.height).toBeLessThanOrEqual(902);

      const itemCount = await dropdown.locator('button.dc-menubar-item').count();
      expect(itemCount).toBeGreaterThan(0);

      await page.keyboard.press('Escape');
      await expect(dropdown).toHaveCount(0);
    }

    expect(consoleErrors).toEqual([]);
    expect(pageErrors).toEqual([]);
  });

  test('verifies User Bug #1-#3 fixes: Welcome Screen empty state, zero nested Left Dock scrollbars, and Search Everywhere file search', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');
    await expect(page.locator('.se-code-line').first()).toBeVisible();

    // User Bug #2 regression: Left Dock (including vertical split Project + npm) has 0 nested Y scrollbars
    const nestedInitial = await findNestedVerticalScrollbars(page, 'dc-workbench-left-dock');
    expect(nestedInitial).toEqual([]);

    // User Bug #3 regression: Search Everywhere -> Files tab finds workspace files and opens selection
    await page.getByRole('button', { name: 'Open Search Everywhere / Command Palette' }).click();
    const paletteDialog = page.locator('dialog[open]').first();
    await expect(paletteDialog).toBeVisible();
    await paletteDialog.locator('.dc-palette-tab', { hasText: 'Files' }).click();

    const paletteInput = paletteDialog.locator('input[aria-label="Search Everywhere"]');
    await paletteInput.fill('Cargo.toml');
    const cargoMatch = paletteDialog.locator('.dc-palette-item', { hasText: 'Cargo.toml' }).first();
    await expect(cargoMatch).toBeVisible();
    await cargoMatch.click();
    await expect(page.locator('dialog[open]')).toHaveCount(0);
    await expect(page.locator('.active-file-chip')).toContainText('Cargo.toml');

    // User Bug #1 regression: closing all tabs shows Welcome Screen and genuinely hides SuperEditor
    const closeButtons = page.locator('.se-tab-close');
    const maxTabs = await closeButtons.count();
    for (let i = 0; i < maxTabs; i++) {
      const before = await closeButtons.count();
      if (before === 0) break;
      await closeButtons.first().click();
      await expect(closeButtons).toHaveCount(before - 1);
    }
    await expect(page.locator('.welcome-screen')).toBeVisible();
    await expect(page.locator('dc-super-editor')).toBeHidden();

    // Returning via New Scratch File hides Welcome Screen and restores SuperEditor
    await page
      .locator('.welcome-screen')
      .getByRole('button', { name: /New Scratch File/i })
      .click();
    await expect(page.locator('.welcome-screen')).toHaveCount(0);
    await expect(page.locator('dc-super-editor')).toBeVisible();
  });

  test('audits all 12 Left Dock tools, all 10 Bottom Dock tools, Editor Tab expand/return, and all 5 Right Dock tools', async ({
    page,
  }) => {
    const pageErrors: string[] = [];
    page.on('pageerror', (err) => pageErrors.push(String(err)));

    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');
    await expect(page.locator('.se-code-line').first()).toBeVisible();

    // 1. Pinned Left Dock tools
    const pinnedLeft = [
      'Structure Outline',
      'npm and pnpm Scripts',
      'Docker and Registry Explorer',
      'Test Explorer and Coverage',
      'Bookmarks',
      'Project Explorer',
    ];
    for (const aria of pinnedLeft) {
      const btn = page.locator('nav[aria-label="Left Tool Windows"]').getByRole('button', {
        name: aria,
      });
      await btn.click();
      await expect(page.locator('dc-workbench-left-dock')).toBeVisible();
    }

    // 2. Overflow Left Dock tools
    const overflowLeft = ['Tools', 'Ext', 'Security', 'Analysis', 'Arch', 'Market'];
    for (const label of overflowLeft) {
      await page.getByRole('button', { name: 'More Tool Windows' }).click();
      const item = page.locator('.dc-context-menu').getByRole('menuitem', {
        name: label,
        exact: true,
      });
      await expect(item).toBeVisible();
      await item.click();
      await expect(page.locator('dc-workbench-left-dock')).toBeVisible();
    }

    // 3. Primary Bottom Dock tools
    const primaryBottom = ['Git', 'Terminal', 'Find', 'Compare', 'Problems', 'Debug', 'Services'];
    for (const name of primaryBottom) {
      const tab = page
        .locator('.bottom-tabs')
        .getByRole('tab', { name: new RegExp(`^${name}`, 'i') })
        .first();
      await tab.click();
      await expect(page.locator('dc-workbench-bottom-dock')).toBeVisible();
    }

    // 4. Overflow Bottom Dock tools + Expand in Editor Tab + Return to Editor
    const overflowBottom = ['Web Studio', 'Profiler', 'Remote / K8s'];
    for (const name of overflowBottom) {
      await page.getByRole('button', { name: 'More bottom tool windows' }).click();
      await page.locator('.dc-context-menu').getByRole('menuitem', { name }).click();
      await expect(page.locator('dc-workbench-bottom-dock')).toBeVisible();

      const expandBtn = page.getByRole('button', { name: 'Open panel in Editor Tab' });
      await expect(expandBtn).toBeVisible();
      await expandBtn.click();
      await expect(page.locator('.editor-panel-tab-shell')).toBeVisible();
      await expect(page.locator('dc-super-editor')).toBeHidden();

      await page.getByRole('button', { name: 'Return to Editor' }).click();
      await expect(page.locator('dc-super-editor')).toBeVisible();
    }

    // 5. All 5 Right Dock tools
    const rightTools = [
      'AI Assistant',
      'AI Agent Mode and Code Review',
      'Live Share Collaboration',
      'Database and SQL Studio',
      'HTTP, REST and GraphQL Client',
    ];
    for (const aria of rightTools) {
      await page
        .locator('aside[aria-label="Right Tool Windows"]')
        .getByRole('button', { name: aria })
        .click();
      await expect(page.locator('dc-workbench-right-dock')).toBeVisible();
    }

    expect(pageErrors).toEqual([]);
  });

  test('audits all Settings Dialog pages, search filtering, and Light/Dark theme switching', async ({
    page,
  }) => {
    const pageErrors: string[] = [];
    page.on('pageerror', (err) => pageErrors.push(String(err)));

    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');

    // Theme switching Light <-> Dark
    const themeSelect = page.locator('#quick-theme-select');
    await themeSelect.selectOption('islands-dark');
    await expect(page.locator('html')).toHaveAttribute('data-dc-theme', 'islands-dark');
    await themeSelect.selectOption('islands-light');
    await expect(page.locator('html')).toHaveAttribute('data-dc-theme', 'islands-light');

    await page.getByRole('button', { name: 'Open Appearance Settings' }).click();
    const dlg = page.locator('dialog[open]').first();
    await expect(dlg).toBeVisible();

    const treeItems = dlg.getByRole('treeitem');
    const pageCount = await treeItems.count();
    expect(pageCount).toBeGreaterThanOrEqual(8);

    for (let i = 0; i < pageCount; i++) {
      const item = treeItems.nth(i);
      if (await item.isVisible()) {
        await item.click();
      }
    }

    const searchInput = dlg.locator('input[type="search"]').first();
    await searchInput.fill('font');
    expect(await dlg.getByRole('treeitem').count()).toBeGreaterThan(0);
    await searchInput.fill('');

    await page.keyboard.press('Escape');
    await expect(page.locator('dialog[open]')).toHaveCount(0);

    expect(pageErrors).toEqual([]);
  });

  /**
   * Executable Wave-5 E2E Regression Contracts (`test.fail(...)`):
   * Each test asserts the CORRECT UI/UX behavior specified in `.prompts/061` - `.prompts/083`.
   * Playwright runs them live against Chromium and requires them to fail until the corresponding
   * Wave-5 Fix-Prompt is implemented (keeping `pnpm test:e2e` 100% green). Prompt 084 promotes
   * all contracts to regular `test(...)`.
   */
  test.describe('Wave-5 Executable E2E Regression Contracts (Prompts 061 - 084)', () => {
    test('Prompt 061: focused editor accepts Double-Shift Search Everywhere, Alt+Z word wrap, and Cmd+W close tab', async ({
      page,
    }) => {
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/');
      const firstLine = page.locator('.se-code-line').first();
      await expect(firstLine).toBeVisible();
      await firstLine.click();

      // Double-Shift while editor IME textarea is focused opens Search Everywhere
      await page.keyboard.press('Shift');
      await page.keyboard.press('Shift');
      await expect(page.locator('input[aria-label="Search Everywhere"]')).toBeVisible();
      await page.keyboard.press('Escape');
      await expect(page.locator('dialog[open]')).toHaveCount(0);

      // Focus editor again and close active tab via Meta+w / Ctrl+w
      await firstLine.click();
      const tabsBefore = await page.locator('.se-tab').count();
      expect(tabsBefore).toBeGreaterThan(1);
      await page.keyboard.press('ControlOrMeta+w');
      await expect(page.locator('.se-tab')).toHaveCount(tabsBefore - 1);
    });

    test('Prompt 062: Zen Mode, Presentation Mode, and hiding tool window bars preserve full-width editor stage', async ({
      page,
    }) => {
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/');
      await expect(page.locator('.se-code-line').first()).toBeVisible();

      // 1. Trigger Zen Mode via View -> Toggle Zen Mode
      await page.locator('.dc-menubar-trigger', { hasText: 'View' }).click();
      await page
        .getByRole('menuitem', { name: /Zen Mode/i })
        .first()
        .click();
      await expect(page.locator('html')).toHaveAttribute('data-dc-view-mode', 'zen');

      const zenBox = await page.locator('main.editor-stage').boundingBox();
      expect(zenBox).not.toBeNull();
      expect(zenBox!.width).toBeGreaterThan(1350);

      // Exit Zen Mode
      await page.locator('.dc-menubar-trigger', { hasText: 'View' }).click();
      await page
        .getByRole('menuitem', { name: /Zen Mode/i })
        .first()
        .click();
      await expect(page.locator('html')).not.toHaveAttribute('data-dc-view-mode', 'zen');

      // 2. Hiding tool window bars (data-dc-toolwindow-bars="false") keeps .center-column full width (not 44px)
      await page.evaluate(() => {
        document.documentElement.setAttribute('data-dc-toolwindow-bars', 'false');
      });
      const centerBox = await page.locator('.center-column').boundingBox();
      expect(centerBox).not.toBeNull();
      expect(centerBox!.width).toBeGreaterThan(1350);
    });

    test('Prompt 063: Inline AI Prompt overlay renders visibly inside the viewport, autofocuses input, and closes on Escape', async ({
      page,
    }) => {
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/');
      await expect(page.locator('.se-code-line').first()).toBeVisible();

      await page.getByRole('button', { name: 'Open Search Everywhere / Command Palette' }).click();
      const input = page.locator('input[aria-label="Search Everywhere"]');
      await input.fill('Generate Code with AI');
      await page
        .locator('.dc-palette-item', { hasText: /Generate Code with AI/i })
        .first()
        .click();

      const card = page.locator('.se-ie-zone, .dc-inline-ai-card').first();
      await expect(card).toBeVisible();
      const box = await card.boundingBox();
      expect(box).not.toBeNull();
      expect(box!.y).toBeGreaterThanOrEqual(0);
      expect(box!.y + box!.height).toBeLessThanOrEqual(900);
      expect(box!.x).toBeGreaterThanOrEqual(0);
      expect(box!.x + box!.width).toBeLessThanOrEqual(1440);

      await expect(
        page.locator('[data-testid="ie-instruction-input"], #dc-inline-ai-input').first(),
      ).toBeFocused();
      await page.keyboard.press('Escape');
      await expect(card).toHaveCount(0);
    });

    test('Prompt 064: closing a dirty editor tab shows Unsaved Changes dialog and Cancel preserves changes', async ({
      page,
    }) => {
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/');
      const firstLine = page.locator('.se-code-line').first();
      await expect(firstLine).toBeVisible();
      await firstLine.click();
      await page.keyboard.type('/*dirty-guard*/');
      await expect(firstLine).toContainText('/*dirty-guard*/');

      const tabsBefore = await page.locator('.se-tab').count();
      await page.locator('.se-tab.active .se-tab-close').click();

      const unsavedDialog = page.locator('dialog[open]').first();
      await expect(unsavedDialog).toBeVisible();
      await expect(unsavedDialog).toContainText('Unsaved Changes');
      await unsavedDialog.getByRole('button', { name: 'Cancel' }).click();
      await expect(page.locator('dialog[open]')).toHaveCount(0);
      await expect(page.locator('.se-tab')).toHaveCount(tabsBefore);
      await expect(firstLine).toContainText('/*dirty-guard*/');

      await page.locator('.se-tab.active .se-tab-close').click();
      await page.locator('dialog[open]').getByRole('button', { name: 'Discard' }).click();
      await expect(page.locator('.se-tab')).toHaveCount(tabsBefore - 1);
    });

    test('Prompt 066: closing all projects resets toolbar metadata and multi-root attach + switch keeps both projects', async ({
      page,
    }) => {
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/');
      await expect(page.locator('.se-code-line').first()).toBeVisible();

      // Attach a second project via project menu -> Attach Folder modal
      await page.getByRole('button', { name: 'Switch or open project folder' }).click();
      await page
        .locator('.dc-context-menu')
        .getByRole('menuitem', { name: /Attach Folder/i })
        .click();
      const folderInput = page.locator('dialog[open] input').first();
      await expect(folderInput).toBeVisible();
      await folderInput.fill('/workspace/second-app');
      await page.locator('dialog[open] button[type="submit"]').click();
      await expect(page.locator('.project-badge-btn .project-name')).toHaveText('second-app');

      // Switch back to dev-commander via Project Switcher -> both projects remain in Explorer
      await page.getByRole('button', { name: 'Switch or open project folder' }).click();
      await page
        .locator('.dc-context-menu')
        .getByRole('menuitem', { name: /dev-commander/i })
        .first()
        .click();
      await expect(page.locator('.project-badge-btn .project-name')).toHaveText('dev-commander');
      await expect(page.locator('dc-project-explorer')).toContainText('second-app');
      await expect(page.locator('dc-project-explorer')).toContainText('dev-commander');

      // File -> Close All Projects shows Welcome Screen, clears branch pill, and disables scripts dropdown
      await page.locator('.dc-menubar-trigger', { hasText: 'File' }).click();
      await page
        .getByRole('menuitem', { name: /Close All Projects/i })
        .first()
        .click();
      await expect(page.locator('.welcome-screen')).toBeVisible();
      await expect(page.locator('.branch-pill')).toHaveCount(0);
      await expect(page.locator('#run-config-select')).toBeDisabled();
      await expect(page.locator('#run-config-select')).toContainText('No scripts');
    });

    test('Prompt 067: Switcher lists real open tabs, filters to index 0, and Recent Locations records visits and closes on Escape', async ({
      page,
    }) => {
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/');
      await expect(page.locator('.se-code-line').first()).toBeVisible();

      // Open README.md from Project Explorer so we have a newly opened real buffer (not in INITIAL_FILES)
      const readmeRow = page
        .locator('dc-project-explorer [role="treeitem"]', { hasText: 'README.md' })
        .first();
      await expect(readmeRow).toBeVisible();
      await readmeRow.dblclick();
      await expect(page.locator('.active-file-chip')).toContainText('README.md');

      // Open Switcher via Navigate -> Switcher
      await page.locator('.dc-menubar-trigger', { hasText: 'Navigate' }).click();
      await page
        .getByRole('menuitem', { name: /Switcher/i })
        .first()
        .click();
      const switcherDialog = page.locator('dc-ide-switcher dialog[open]').first();
      await expect(switcherDialog).toBeVisible();
      await expect(switcherDialog).toContainText('README.md');

      // Filter to Cargo.toml -> first match selected -> Enter switches to Cargo.toml
      const swFilter = switcherDialog.locator('input[aria-label="Filter tool windows or open tabs"]');
      await swFilter.fill('Cargo.toml');
      await expect(switcherDialog.locator('.dc-switcher-row.selected').first()).toContainText('Cargo.toml');
      await page.keyboard.press('Enter');
      await expect(page.locator('dc-ide-switcher dialog[open]')).toHaveCount(0);
      await expect(page.locator('.active-file-chip')).toContainText('Cargo.toml');

      // Open Recent Locations via Navigate -> Recent Locations -> shows visited files & closes on Escape
      await page.locator('.dc-menubar-trigger', { hasText: 'Navigate' }).click();
      await page
        .getByRole('menuitem', { name: /Recent Locations/i })
        .first()
        .click();
      const recentDialog = page.locator('dc-recent-locations dialog[open]').first();
      await expect(recentDialog).toBeVisible();
      await expect(recentDialog).toContainText('README.md');
      await page.keyboard.press('Escape');
      await expect(page.locator('dc-recent-locations dialog[open]')).toHaveCount(0);
    });

    test('Prompt 068: Database Studio Run button and SQL editor fit inside 1440px viewport when opened in 300px Right Dock', async ({
      page,
    }) => {
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/');

      await page
        .locator('aside[aria-label="Right Tool Windows"]')
        .getByRole('button', { name: 'Database and SQL Studio' })
        .click();

      const runBtn = page
        .locator('dc-workbench-right-dock')
        .getByRole('button', { name: /Run/i })
        .first();
      await expect(runBtn).toBeVisible();
      const box = await runBtn.boundingBox();
      expect(box).not.toBeNull();
      expect(box!.x).toBeGreaterThanOrEqual(0);
      expect(box!.x + box!.width).toBeLessThanOrEqual(1440);

      const sqlTextarea = page.locator('dc-workbench-right-dock textarea.dc-sql-textarea').first();
      await expect(sqlTextarea).toBeVisible();
      const taBox = await sqlTextarea.boundingBox();
      expect(taBox).not.toBeNull();
      expect(taBox!.width).toBeGreaterThanOrEqual(220);
    });

    test('Prompt 075: Pressing Escape ONCE in Search Everywhere while query text is typed closes the dialog, and opening Settings from Palette preserves Settings focus', async ({
      page,
    }) => {
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/');

      await page
        .getByRole('button', { name: 'Open Search Everywhere / Command Palette' })
        .click();
      await expect(page.locator('dialog[open]')).toHaveCount(1);

      const input = page.locator('input[aria-label="Search Everywhere"]');
      await input.fill('zzzznotfound');
      await page.keyboard.press('Escape');

      await expect(page.locator('dialog[open]')).toHaveCount(0);

      // Opening Settings ("Appearance") via Enter from Command Palette keeps focus inside Settings dialog
      await page
        .getByRole('button', { name: 'Open Search Everywhere / Command Palette' })
        .click();
      await expect(input).toBeVisible();
      await input.fill('Appearance');
      await page.keyboard.press('Enter');

      const settingsDialog = page.locator('dc-settings-dialog dialog[open]');
      await expect(settingsDialog).toBeVisible();
      await page.waitForTimeout(50);
      const focusInsideSettings = await page.evaluate(() => {
        const dlg = document.querySelector('dc-settings-dialog dialog[open]');
        return Boolean(dlg && document.activeElement && dlg.contains(document.activeElement));
      });
      expect(focusInsideSettings).toBe(true);
      await page.keyboard.press('Escape');
    });

    test('Prompt 076: Code Minimap canvas renders non-transparent code preview pixels and Find Next scrolls to off-screen match in 150-line file', async ({
      page,
    }) => {
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/');
      await expect(page.locator('.se-code-line').first()).toBeVisible();

      const canvas = page.locator('dc-editor-minimap canvas').first();
      await expect(canvas).toBeVisible();

      const nonTransparentPixels = await canvas.evaluate((el: HTMLCanvasElement) => {
        const ctx = el.getContext('2d');
        if (!ctx || el.width === 0 || el.height === 0) return 0;
        const data = ctx.getImageData(0, 0, el.width, el.height).data;
        let count = 0;
        for (let i = 3; i < data.length; i += 4) {
          if (data[i] > 0) count++;
        }
        return count;
      });

      expect(nonTransparentPixels).toBeGreaterThan(25);

      // Insert 150 lines with an off-screen needle on line 145, scroll back to top, then Cmd+F + Next Match
      const primaryVp = page.locator('#se-primary-viewport');
      await primaryVp.click({ position: { x: 120, y: 20 } });
      await expect(primaryVp.locator('textarea.se-ime-capture')).toBeFocused();
      const longDoc = Array.from({ length: 150 }, (_, idx) =>
        idx === 144 ? 'export const NEEDLE_OFFSCREEN_145 = 145;' : `// filler line ${idx + 1}`,
      ).join('\n');
      await page.keyboard.insertText(`${longDoc}\n`);

      // Scroll back to line 1 via top of minimap
      await page.locator('dc-editor-minimap .mm-container').first().click({ position: { x: 20, y: 2 } });
      await expect(primaryVp).not.toContainText('NEEDLE_OFFSCREEN_145');

      // Open Find bar, search for the off-screen needle, and trigger Next Match
      await primaryVp.click({ position: { x: 120, y: 20 } });
      await page.keyboard.press('ControlOrMeta+f');
      const findInput = page.locator('.se-find-input').first();
      await expect(findInput).toBeVisible();
      await findInput.fill('NEEDLE_OFFSCREEN_145');
      await page.getByRole('button', { name: 'Next match' }).click();
      await expect(primaryVp).toContainText('NEEDLE_OFFSCREEN_145');
    });

    test('Prompt 068: Extensions detail tabs (Overview/Contributions/Permissions) are clickable and Docker/Architecture/Test Explorer have zero overlapping controls in 260px Left Dock', async ({
      page,
    }) => {
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/');

      // 1. Extensions detail tabs clickable in 260px Left Dock
      await page.getByRole('button', { name: 'More Tool Windows' }).click();
      await page
        .locator('.dc-context-menu')
        .getByRole('menuitem', { name: 'Ext', exact: true })
        .click();
      await expect(page.locator('dc-workbench-left-dock')).toBeVisible();

      for (const tabLabel of [/Overview/i, /Contributions/i, /Permissions/i]) {
        const tab = page
          .locator('dc-workbench-left-dock')
          .getByRole('tab', { name: tabLabel })
          .first();
        await tab.click({ timeout: 3000 });
        await expect(tab).toHaveAttribute('aria-selected', 'true');
      }

      // Helper to verify zero overlapping sibling buttons/controls in a toolbar/header
      const findToolbarOverlaps = async (selector: string): Promise<string[]> =>
        page.evaluate((sel: string) => {
          const container = document.querySelector(sel);
          if (!container) return [];
          const items = Array.from(container.querySelectorAll('button, select, .dc-runtime-badge'))
            .filter((el) => {
              const s = getComputedStyle(el);
              const r = el.getBoundingClientRect();
              return s.display !== 'none' && s.visibility !== 'hidden' && r.width > 2 && r.height > 2;
            })
            .map((el) => ({
              label: (el.textContent ?? el.getAttribute('aria-label') ?? el.tagName).trim().slice(0, 24),
              r: el.getBoundingClientRect(),
            }));
          const overlaps: string[] = [];
          for (let i = 0; i < items.length; i++) {
            for (let j = i + 1; j < items.length; j++) {
              const a = items[i].r;
              const b = items[j].r;
              const xOverlap = Math.min(a.right, b.right) - Math.max(a.left, b.left);
              const yOverlap = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top);
              if (xOverlap > 2 && yOverlap > 2) {
                overlaps.push(`${items[i].label} <> ${items[j].label}`);
              }
            }
          }
          return overlaps;
        }, selector);

      // 2. Docker header zero overlap in 260px Left Dock
      await page
        .locator('nav[aria-label="Left Tool Windows"]')
        .getByRole('button', { name: 'Docker and Registry Explorer' })
        .click();
      await expect(page.locator('dc-docker-explorer')).toBeVisible();
      expect(await findToolbarOverlaps('.dc-docker-header')).toEqual([]);

      // 3. Architecture controls zero overlap in 260px Left Dock
      await page.getByRole('button', { name: 'More Tool Windows' }).click();
      await page
        .locator('.dc-context-menu')
        .getByRole('menuitem', { name: 'Arch', exact: true })
        .click();
      await expect(page.locator('dc-architecture-panel')).toBeVisible();
      expect(await findToolbarOverlaps('.dc-arch-controls')).toEqual([]);
    });

    test('Prompt 069: Markdown preview styles apply in Light & Dark modes, Keymap column 0 is left-aligned without horizontal overflow, and Git Commit button is reachable in 230px Bottom Dock', async ({
      page,
    }) => {
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/');
      await expect(page.locator('.se-code-line').first()).toBeVisible();

      // 1. Open README.md from Explorer, type real Markdown, and inspect preview computed styles in Light & Dark
      const readmeRow = page
        .locator('dc-project-explorer [role="treeitem"]', { hasText: 'README.md' })
        .first();
      await readmeRow.dblclick();
      await expect(page.locator('.active-file-chip')).toContainText('README.md');

      const mdPreview = page.locator('.se-md-preview-pane').first();
      await expect(mdPreview).toBeVisible();
      await page.locator('.se-code-line').first().click();
      await page.keyboard.type('# Dev Commander');
      await page.keyboard.press('Enter');
      await page.keyboard.press('Enter');
      await page.keyboard.type('Paragraph with `inlineCode`.');
      await page.keyboard.press('Enter');
      await page.keyboard.press('Enter');
      await page.keyboard.type('```ts');
      await page.keyboard.press('Enter');
      await page.keyboard.type('const x = 1;');
      await page.keyboard.press('Enter');
      await page.keyboard.type('```');
      await expect(mdPreview.locator('h1')).toContainText('Dev Commander');

      for (const themeId of ['islands-light', 'islands-dark']) {
        await page.locator('#quick-theme-select').selectOption(themeId);
        await expect(page.locator('html')).toHaveAttribute('data-dc-theme', themeId);
        const mdStyles = await mdPreview.evaluate((el) => {
          const h1 = el.querySelector('h1');
          const p = el.querySelector('p');
          const code = el.querySelector('code');
          const pre = el.querySelector('pre');
          const rootMono = getComputedStyle(document.documentElement)
            .getPropertyValue('--dc-font-mono')
            .trim();
          return {
            h1Size: h1 ? parseFloat(getComputedStyle(h1).fontSize) : 0,
            pSize: p ? parseFloat(getComputedStyle(p).fontSize) : 0,
            codeFont: code ? getComputedStyle(code).fontFamily : '',
            preBg: pre ? getComputedStyle(pre).backgroundColor : '',
            rootMono,
          };
        });
        expect(mdStyles.h1Size).toBeGreaterThan(mdStyles.pSize);
        expect(mdStyles.codeFont.length).toBeGreaterThan(0);
        expect(mdStyles.preBg).not.toBe('rgba(0, 0, 0, 0)');
      }

      // 2. Settings > Keymap column 0 left-aligned and zero horizontal overflow
      await page.getByRole('button', { name: 'Open Appearance Settings' }).click();
      const dlg = page.locator('dialog[open]').first();
      await expect(dlg).toBeVisible();
      await dlg.getByRole('treeitem', { name: /Keymap/i }).first().click();
      const gridWrap = dlg.locator('.dc-keymap-grid-wrap').first();
      await expect(gridWrap).toBeVisible();
      const col0 = gridWrap.getByRole('gridcell').first();
      await expect(col0).toBeVisible();
      const keymapMetrics = await gridWrap.evaluate((wrap) => {
        const cell = wrap.querySelector('[role="gridcell"]');
        const label = cell?.querySelector('.ge-table-label-div') ?? cell;
        const textAlign = label ? getComputedStyle(label).textAlign : '';
        const vp = wrap.querySelector('.ge-table-scroll-viewport') as HTMLElement | null;
        const horizOverflow = vp ? vp.scrollWidth - vp.clientWidth : 0;
        return { textAlign, horizOverflow };
      });
      expect(keymapMetrics.textAlign).toBe('left');
      expect(keymapMetrics.horizOverflow).toBeLessThanOrEqual(4);
      await page.keyboard.press('Escape');
      await expect(page.locator('dialog[open]')).toHaveCount(0);

      // 3. Git Commit tab in 230px Bottom Dock: Commit button is reachable via scroll inside .dc-gb-staging-pane
      await page
        .locator('.bottom-tabs')
        .getByRole('tab', { name: /^Git/i })
        .first()
        .click();
      await page
        .locator('dc-git-browser')
        .getByRole('tab', { name: /Commit|Changes/i })
        .first()
        .click();
      const commitBtn = page
        .locator('dc-git-browser .dc-gb-composer')
        .getByRole('button', { name: /^Commit/i })
        .first();
      await commitBtn.scrollIntoViewIfNeeded();
      await expect(commitBtn).toBeVisible();
      const btnBox = await commitBtn.boundingBox();
      const dockBox = await page.locator('dc-workbench-bottom-dock').boundingBox();
      expect(btnBox).not.toBeNull();
      expect(dockBox).not.toBeNull();
      expect(btnBox!.y + btnBox!.height).toBeLessThanOrEqual(dockBox!.y + dockBox!.height + 2);
    });

    test('Prompt 070: Shell profile dropdown renders unclipped in 230px Bottom Dock and double-click tab rename autofocuses input', async ({
      page,
    }) => {
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/');

      await page
        .locator('.bottom-tabs')
        .getByRole('tab', { name: /^Terminal/i })
        .first()
        .click();
      await expect(page.locator('dc-shell-console')).toBeVisible();

      // Open Shell Profile dropdown -> must be fully inside viewport (not clipped by 230px bottom dock)
      await page.getByRole('button', { name: 'Select shell profile' }).click();
      const dropdown = page.locator('.shell-dropdown[aria-label="Shell profiles"]').first();
      await expect(dropdown).toBeVisible();
      const ddBox = await dropdown.boundingBox();
      expect(ddBox).not.toBeNull();
      expect(ddBox!.y).toBeGreaterThanOrEqual(0);
      expect(ddBox!.y + ddBox!.height).toBeLessThanOrEqual(900);
      expect(ddBox!.x).toBeGreaterThanOrEqual(0);
      expect(ddBox!.x + ddBox!.width).toBeLessThanOrEqual(1440);
      await page.keyboard.press('Escape');
      await expect(dropdown).toHaveCount(0);

      // Double-click active terminal tab -> inline rename input autofocuses and commits on Enter
      const tabBtn = page.locator('.shell-tab-btn').first();
      await expect(tabBtn).toBeVisible();
      await tabBtn.dblclick();
      const renameInput = page.locator('.shell-tab-rename-input').first();
      await expect(renameInput).toBeVisible();
      await expect(renameInput).toBeFocused();
      await page.keyboard.type('Backend Server');
      await page.keyboard.press('Enter');
      await expect(page.locator('.shell-tab-btn').first()).toContainText('Backend Server');
    });

    test('Prompt 071: Database Studio deduplicates dialect suffix and runs selected second SQL statement', async ({
      page,
    }) => {
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/');

      await page
        .locator('aside[aria-label="Right Tool Windows"]')
        .getByRole('button', { name: 'Database and SQL Studio' })
        .click();
      await expect(page.locator('dc-database-studio')).toBeVisible();

      // Header connection dropdown must never duplicate dialect suffixes like "(SQLite) (SQLite)".
      // The connection list loads asynchronously after the studio mounts, and `evaluateAll` does
      // not wait, so let the options arrive first.
      const connectionOptions = page.locator('#dc-db-connection-select option');
      await expect(connectionOptions).not.toHaveCount(0);
      const optionTexts = await connectionOptions.evaluateAll((opts) =>
        opts.map((o) => (o.textContent ?? '').trim()),
      );
      expect(optionTexts.length).toBeGreaterThan(0);
      for (const text of optionTexts) {
        expect(text).not.toMatch(/\((SQLite|PostgreSQL|MySQL)\)\s*\(\1\)/i);
      }

      // Enter two statements, select the second statement, click Run -> executes statement #2
      const sqlEditor = page.locator('#dc-sql-editor');
      const twoStatements = 'SELECT id, name FROM projects;\n\nSELECT project_name, branch FROM v_recent_builds;';
      await sqlEditor.fill(twoStatements);
      await sqlEditor.evaluate((el: HTMLTextAreaElement, full: string) => {
        const start = full.indexOf('SELECT project_name');
        el.focus();
        el.setSelectionRange(start, full.length);
      }, twoStatements);

      await page
        .locator('dc-database-studio')
        .getByRole('button', { name: /Run \(Cmd\+Enter\)/i })
        .click();

      const grid = page.locator('dc-database-studio dc-data-grid');
      await expect(grid).toContainText('project_name');
      await expect(grid).toContainText('branch');
    });

    test('Prompt 072: Git > New Tag opens focused tag modal, Branches pane has zero clipped buttons, and Git Log commit hashes are unique', async ({
      page,
    }) => {
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/');

      // 1. Trigger Git > New Tag... from top menu bar -> opens focused Create Git Tag modal
      await page
        .getByRole('menubar', { name: 'Application Menu' })
        .getByRole('menuitem', { name: 'Git', exact: true })
        .click();
      await page
        .locator('.dc-menubar-dropdown button.dc-menubar-item', { hasText: /New Tag/i })
        .first()
        .click();

      const tagInput = page.getByLabel('Tag name');
      await expect(tagInput).toBeVisible();
      await expect(tagInput).toBeFocused();
      await page.keyboard.press('Escape');
      await expect(tagInput).toBeHidden();
      await expect(page.locator('dc-git-browser dialog[open]')).toHaveCount(0);

      // 2. Branches pane must have zero clipped visible buttons
      const branchPane = page.locator('dc-git-browser .dc-gb-branch-pane');
      await expect(branchPane).toBeVisible();
      const clippedBranchButtons = await page.evaluate(() => {
        const pane = document.querySelector('dc-git-browser .dc-gb-branch-pane');
        if (!pane) return ['missing branch pane'];
        const paneRect = pane.getBoundingClientRect();
        const clipped: string[] = [];
        for (const btn of Array.from(pane.querySelectorAll('button'))) {
          const style = getComputedStyle(btn);
          const rect = btn.getBoundingClientRect();
          if (style.display === 'none' || style.visibility === 'hidden' || rect.width === 0) {
            continue;
          }
          if (rect.right > paneRect.right + 2) {
            clipped.push((btn.textContent ?? btn.getAttribute('aria-label') ?? 'btn').trim());
          }
        }
        return clipped;
      });
      expect(clippedBranchButtons).toEqual([]);

      // 3. All visible commit short hashes in Git Log grid are unique (no repeated '0000040')
      const hashes = await page.evaluate(() => {
        const grid = document.querySelector('dc-git-browser .dc-gb-grid-host');
        if (!grid) return [] as string[];
        const cells = Array.from(grid.querySelectorAll('[role="gridcell"]'));
        return cells
          .map((c) => (c.textContent ?? '').trim())
          .filter((txt) => /^[0-9a-f]{7}$/i.test(txt));
      });
      expect(hashes.length).toBeGreaterThanOrEqual(3);
      expect(new Set(hashes).size).toBe(hashes.length);
    });

    test('Prompt 073: Project Explorer 3x ArrowDown moves selection & DOM focus, Enter opens target, and New File autofocuses inline prompt', async ({
      page,
    }) => {
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/');

      const treeItems = page.locator('dc-project-explorer [role="treeitem"]');
      await expect(treeItems.first()).toBeVisible();
      const totalItems = await treeItems.count();
      expect(totalItems).toBeGreaterThanOrEqual(4);

      // Focus row 0 cleanly without toggling collapse, then press ArrowDown 3 times
      await treeItems.first().focus();
      const expectedTargetPath = await treeItems.nth(3).getAttribute('data-row-path');
      expect(expectedTargetPath).toBeTruthy();

      await page.keyboard.press('ArrowDown');
      await page.keyboard.press('ArrowDown');
      await page.keyboard.press('ArrowDown');

      const thirdRow = page.locator(
        `dc-project-explorer [role="treeitem"][data-row-path="${expectedTargetPath}"]`,
      );
      await expect(thirdRow).toHaveAttribute('aria-selected', 'true');
      await expect(thirdRow).toBeFocused();

      // Press Enter on a file row selected via ArrowDown -> opens that file in SuperEditor
      const fileRowIndex = await treeItems.evaluateAll((els) =>
        els.findIndex((el) => el.getAttribute('aria-expanded') === null),
      );
      expect(fileRowIndex).toBeGreaterThan(0);
      const targetFileRow = treeItems.nth(fileRowIndex);
      const targetFileName = (await targetFileRow.locator('.dc-tree-name').textContent())?.trim() ?? '';
      await targetFileRow.click();
      await targetFileRow.focus();
      await page.keyboard.press('Enter');
      await expect(page.locator('.se-tab.active')).toContainText(targetFileName);

      // Click "New File" action -> inline prompt input is immediately focused
      await page.locator('dc-project-explorer').getByRole('button', { name: 'New File' }).click();
      const promptInput = page.locator('#dc-explorer-prompt-input');
      await expect(promptInput).toBeVisible();
      await expect(promptInput).toBeFocused();
      await page.keyboard.press('Escape');
      await expect(promptInput).toHaveCount(0);
    });

    test('Prompt 077: Settings Color Scheme shows resolved hex (no var()), Keymap grid row click selects action, and 1st Escape clears Settings search without closing dialog', async ({
      page,
    }) => {
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/');

      // Open Settings via toolbar button
      await page.getByRole('button', { name: 'Open Appearance Settings' }).click();
      const settingsDialog = page.locator('dc-settings-dialog dialog[open]');
      await expect(settingsDialog).toBeVisible();

      // 1. Navigate to Editor -> Color Scheme and verify valid #rrggbb hex in Light & Dark Mode
      const colorSchemeItem = settingsDialog.getByRole('treeitem', { name: 'Color Scheme' });
      await colorSchemeItem.click();
      const fgColorInput = settingsDialog.locator('input[aria-label="Token foreground color"]');
      await expect(fgColorInput).toBeVisible();
      expect(await fgColorInput.inputValue()).toMatch(/^#[0-9a-f]{6}$/i);
      const inspectorText = await settingsDialog.locator('.dc-token-inspector').innerText();
      expect(inspectorText).not.toContain('var(--');

      // Switch to Dark Mode and re-check Color Scheme hex values
      await settingsDialog.getByRole('treeitem', { name: 'Appearance & Behavior' }).click();
      await settingsDialog.locator('#dc-set-ide-theme').selectOption('islands-dark');
      await colorSchemeItem.click();
      expect(await fgColorInput.inputValue()).toMatch(/^#[0-9a-f]{6}$/i);
      const darkInspectorText = await settingsDialog.locator('.dc-token-inspector').innerText();
      expect(darkInspectorText).not.toContain('var(--');

      // 2. Navigate to Keymap, click a body row in the grid -> action dropdown updates
      await settingsDialog.getByRole('treeitem', { name: 'Keymap' }).click();
      const actionSelect = settingsDialog.locator('#dc-keymap-action-select');
      await expect(actionSelect).toBeVisible();
      const initialAction = await actionSelect.inputValue();
      const keymapRow = settingsDialog
        .locator('.dc-keymap-grid-wrap [role="row"]')
        .nth(4);
      await expect(keymapRow).toBeVisible();
      await keymapRow.click();
      await expect(actionSelect).not.toHaveValue(initialAction);

      // 3. 1st Escape in Settings search clears query without closing dialog; 2nd Escape closes dialog
      const settingsSearch = settingsDialog.locator('#dc-settings-search-input');
      await settingsSearch.fill('keymap');
      await expect(settingsSearch).toHaveValue('keymap');
      await settingsSearch.press('Escape');
      await expect(settingsSearch).toHaveValue('');
      await expect(settingsDialog).toBeVisible();

      await settingsSearch.press('Escape');
      await expect(settingsDialog).toHaveCount(0);
    });

    test('Prompt 078: HTTP Copy Snippet closes on Escape & outside click, Docker confirms Prune, and Architecture Editor Tab hides redundant expand button', async ({
      page,
    }) => {
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/');

      // 1. HTTP Client Copy Snippet menu closes on Escape and outside click
      await page
        .locator('aside[aria-label="Right Tool Windows"]')
        .getByRole('button', { name: /HTTP/i })
        .click();
      await expect(page.locator('dc-http-client-panel')).toBeVisible();
      const snippetBtn = page.locator('dc-http-client-panel').getByRole('button', {
        name: /Copy Snippet/i,
      });
      await snippetBtn.click();
      await expect(page.locator('#dc-http-snippet-menu')).toBeVisible();
      await page.keyboard.press('Escape');
      await expect(page.locator('#dc-http-snippet-menu')).toHaveCount(0);

      await snippetBtn.click();
      await expect(page.locator('#dc-http-snippet-menu')).toBeVisible();
      await page.locator('dc-http-client-panel .dc-http-title').click();
      await expect(page.locator('#dc-http-snippet-menu')).toHaveCount(0);

      // 2. Docker Explorer shows confirmation dialog before Prune Unused
      await page
        .locator('nav[aria-label="Left Tool Windows"]')
        .getByRole('button', { name: 'Docker and Registry Explorer' })
        .click();
      await expect(page.locator('dc-docker-explorer')).toBeVisible();
      await page.locator('dc-docker-explorer').getByRole('tab', { name: /Images/i }).click();
      await page.locator('dc-docker-explorer').getByRole('button', { name: 'Prune Unused' }).click();
      const confirmBanner = page.locator('dc-docker-explorer .dc-confirm-banner');
      await expect(confirmBanner).toBeVisible();
      await confirmBanner.getByRole('button', { name: 'Cancel' }).click();
      await expect(confirmBanner).toHaveCount(0);

      // 3. Architecture opened in Editor Tab hides the redundant "Open Architecture Graph in Editor Tab" button
      await page.getByRole('button', { name: 'More Tool Windows' }).click();
      await page
        .locator('.dc-context-menu')
        .getByRole('menuitem', { name: 'Arch', exact: true })
        .click();
      const expandArchBtn = page
        .locator('dc-workbench-left-dock dc-architecture-panel')
        .getByRole('button', { name: 'Open Architecture Graph in Editor Tab' });
      await expect(expandArchBtn).toBeVisible();
      await expandArchBtn.click();
      await expect(page.locator('dc-workbench-editor-panel-tab dc-architecture-panel')).toBeVisible();
      await expect(
        page
          .locator('dc-workbench-editor-panel-tab dc-architecture-panel')
          .getByRole('button', { name: 'Open Architecture Graph in Editor Tab' }),
      ).toHaveCount(0);

      // 4. Debug stepping buttons meet WCAG AA icon/text contrast in Dark Mode
      await page.evaluate(() => {
        document.documentElement.setAttribute('data-dc-theme', 'islands-dark');
      });
      await page
        .locator('dc-workbench-bottom-dock')
        .getByRole('tab', { name: 'Debug', exact: true })
        .click();
      await expect(page.locator('dc-debug-panel')).toBeVisible();
      await page.locator('dc-debug-panel').getByRole('button', { name: 'Start debugging' }).click();
      const stepOverBtn = page.locator('dc-debug-panel').getByRole('button', { name: 'Step Over' });
      await expect(stepOverBtn).toBeEnabled();
      const contrastRatio = await stepOverBtn.evaluate((btn) => {
        const parseRgb = (css: string): [number, number, number] => {
          const match = css.match(/\d+(\.\d+)?/g);
          return match ? [Number(match[0]), Number(match[1]), Number(match[2])] : [0, 0, 0];
        };
        const luminance = ([r, g, b]: [number, number, number]): number => {
          const toLin = (c: number) => {
            const s = c / 255;
            return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
          };
          return 0.2126 * toLin(r) + 0.7152 * toLin(g) + 0.0722 * toLin(b);
        };
        const style = getComputedStyle(btn);
        const fg = luminance(parseRgb(style.color));
        const bg = luminance(parseRgb(style.backgroundColor));
        const hi = Math.max(fg, bg);
        const lo = Math.min(fg, bg);
        return (hi + 0.05) / (lo + 0.05);
      });
      expect(contrastRatio).toBeGreaterThanOrEqual(4.5);
    });

    test('Prompt 079: Services Source column is readable without truncating to .dev-, Security & Analysis exports work, and Profiler double-click navigates to clicked frame', async ({
      page,
    }) => {
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/');
      await expect(page.locator('.se-code-line').first()).toBeVisible();

      // 1. Services Panel: Source column displays .dev-commander/tasks.json clearly (>= 180px wide)
      await page
        .locator('dc-workbench-bottom-dock')
        .getByRole('tab', { name: 'Services', exact: true })
        .click();
      await expect(page.locator('dc-services-panel')).toBeVisible();
      const sourceCell = page
        .locator('dc-services-panel .ge-table-col-div', { hasText: '.dev-commander/tasks.json' })
        .first();
      await expect(sourceCell).toBeVisible();
      const sourceBox = await sourceCell.boundingBox();
      expect(sourceBox).not.toBeNull();
      expect(sourceBox!.width).toBeGreaterThanOrEqual(180);

      // 2. Security Export Diagnostics & Code Analysis CSV/JSON Export trigger real exports without errors
      await page.getByRole('button', { name: 'More Tool Windows' }).click();
      await page
        .locator('.dc-context-menu')
        .getByRole('menuitem', { name: 'Security', exact: true })
        .click();
      await expect(page.locator('dc-security-diagnostics-panel')).toBeVisible();
      await page
        .locator('dc-security-diagnostics-panel')
        .getByRole('button', { name: /Export/i })
        .click();
      await expect(page.locator('dc-toast-host')).toContainText(/Exported sanitized bundle/i);

      await page.getByRole('button', { name: 'More Tool Windows' }).click();
      await page
        .locator('.dc-context-menu')
        .getByRole('menuitem', { name: 'Analysis', exact: true })
        .click();
      await expect(page.locator('dc-code-analysis-panel')).toBeVisible();
      await page.locator('dc-code-analysis-panel').getByRole('button', { name: /CSV/i }).click();
      await expect(page.locator('dc-code-analysis-panel')).toContainText(/Exported .*\.csv/i);

      // 3. Profiler Flamegraph double-click navigates to the clicked frame's file
      await page
        .locator('dc-workbench-bottom-dock')
        .getByRole('button', { name: 'More bottom tool windows' })
        .click();
      await page
        .locator('.dc-context-menu')
        .getByRole('menuitem', { name: 'Profiler', exact: true })
        .click();
      const canvas = page.locator('dc-profiler-panel canvas.dc-pf-canvas');
      await expect(canvas).toBeVisible();
      const box = await canvas.boundingBox();
      expect(box).not.toBeNull();
      // Double-click near a flamegraph frame (depth 1) and verify navigation fires cleanly without zoom-shift miss
      await canvas.dblclick({ position: { x: Math.round(box!.width * 0.25), y: 26 } });
      await page.waitForTimeout(260);
      await expect(page.locator('dc-super-editor')).toBeVisible();
    });

    test('Prompt 080: Tab context menu Configure Editor Tabs opens Editor Tabs settings, Structure A-Z Collapse All works, and F6 cycles visible workbench docks', async ({
      page,
    }) => {
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/');
      await expect(page.locator('.se-code-line').first()).toBeVisible();

      // 1. Tab context menu -> Configure Editor Tabs... opens Settings on Editor Tabs page
      await page.locator('.se-tab').first().click({ button: 'right' });
      const ctxMenu = page.locator('.dc-context-menu');
      await expect(ctxMenu).toBeVisible();
      await ctxMenu.getByRole('menuitem', { name: 'Configure Editor Tabs...' }).click();
      const settingsDialog = page.locator('dc-settings-dialog dialog[open]');
      await expect(settingsDialog).toBeVisible();
      await expect(settingsDialog.getByRole('heading', { name: 'Editor Tabs' })).toBeVisible();
      await settingsDialog.getByRole('button', { name: 'Cancel' }).click();
      await expect(settingsDialog).toHaveCount(0);

      // 2. Structure -> A-Z -> Collapse All visibly collapses child symbols
      await page
        .locator('nav[aria-label="Left Tool Windows"]')
        .getByRole('button', { name: 'Structure Outline' })
        .click();
      const structure = page.locator('dc-structure-panel');
      await expect(structure).toBeVisible();
      const rowsBefore = await structure.locator('[role="treeitem"]').count();
      await structure.getByRole('button', { name: 'Sort alphabetically' }).click();
      await structure.getByRole('button', { name: 'Collapse all nodes' }).click();
      const rowsAfter = await structure.locator('[role="treeitem"]').count();
      expect(rowsAfter).toBeGreaterThan(0);
      expect(rowsAfter).toBeLessThanOrEqual(rowsBefore);

      // 3. F6 cycles focus across visible workbench regions including Left Dock, Editor, Bottom Dock, and Right Dock
      await page
        .locator('aside[aria-label="Right Tool Windows"]')
        .getByRole('button', { name: /AI Assistant/i })
        .click();
      await expect(page.locator('dc-workbench-right-dock')).toBeVisible();

      const visitedRegions = new Set<string>();
      for (let i = 0; i < 8; i += 1) {
        await page.keyboard.press('F6');
        const region = await page.evaluate(() => {
          const el = document.activeElement;
          if (!el) return 'none';
          if (el.closest('dc-workbench-left-dock')) return 'left-dock';
          if (el.closest('dc-workbench-bottom-dock')) return 'bottom-dock';
          if (el.closest('dc-workbench-right-dock')) return 'right-dock';
          if (el.closest('main')) return 'main';
          if (el.closest('header[role="banner"]')) return 'toolbar';
          if (el.closest('footer[role="contentinfo"]')) return 'statusbar';
          return 'other';
        });
        visitedRegions.add(region);
      }
      expect(visitedRegions.has('left-dock')).toBe(true);
      expect(visitedRegions.has('main')).toBe(true);
      expect(visitedRegions.has('bottom-dock')).toBe(true);
      expect(visitedRegions.has('right-dock')).toBe(true);
    });

    test('Prompt 081: Clicking a Left Stripe button leaves 0 sticky tooltips, modals stay unclipped at 1024x768, ContextMenu renders in Top Layer, and 0 undefined CSS tokens exist', async ({
      page,
    }) => {
      // 1. Automated CSS Design Token integrity check: 0 undefined --dc-*, --ed-*, --syn-* references
      const themesCss = fs.readFileSync('packages/ui-kit/styles/themes.css', 'utf8');
      const defined = new Set(
        [...themesCss.matchAll(/(--(?:dc|ed|syn)-[a-z0-9-]+)\s*:/gi)].map((m) => m[1]),
      );
      const walk = (dir: string, out: string[] = []): string[] => {
        for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
          if (entry.name === 'node_modules' || entry.name === 'dist' || entry.name === '.angular') {
            continue;
          }
          const full = path.join(dir, entry.name);
          if (entry.isDirectory()) {
            walk(full, out);
          } else if (/\.(ts|css|html)$/.test(entry.name) && !entry.name.endsWith('.spec.ts')) {
            out.push(full);
          }
        }
        return out;
      };
      const sourceFiles = [...walk('packages'), ...walk('apps/ide/src')];
      for (const f of sourceFiles) {
        const s = fs.readFileSync(f, 'utf8');
        for (const m of s.matchAll(/(--(?:dc|ed|syn)-[a-z0-9-]+)\s*:/gi)) defined.add(m[1]);
        for (const m of s.matchAll(/setProperty\(\s*['"](--(?:dc|ed|syn)-[a-z0-9-]+)['"]/gi)) {
          defined.add(m[1]);
        }
        for (const m of s.matchAll(/\[style\.(--(?:dc|ed|syn)-[a-z0-9-]+)(?:\.[a-z]+)?\]/gi)) {
          defined.add(m[1]);
        }
      }
      const missingTokens: string[] = [];
      for (const f of sourceFiles) {
        const s = fs.readFileSync(f, 'utf8');
        for (const m of s.matchAll(/var\(\s*(--(?:dc|ed|syn)-[a-z0-9-]+)\s*\)/gi)) {
          if (!defined.has(m[1])) {
            missingTokens.push(`${m[1]} in ${f}`);
          }
        }
      }
      expect(missingTokens).toEqual([]);

      // 2. Clicking a Left Stripe button leaves 0 stuck .dc-floating-tooltip elements
      await page.setViewportSize({ width: 1440, height: 900 });
      await page.goto('/');

      const dockerBtn = page
        .locator('nav[aria-label="Left Tool Windows"]')
        .getByRole('button', { name: 'Docker and Registry Explorer' });
      await dockerBtn.hover();
      await dockerBtn.click();

      await expect(page.locator('.dc-floating-tooltip')).toHaveCount(0);

      // 3. Modal header (Close button) and footer remain fully inside viewport at 1024x768
      await page.setViewportSize({ width: 1024, height: 768 });
      await page.getByRole('button', { name: 'Open Appearance Settings' }).click();
      const dialog = page.locator('dc-settings-dialog dialog[open]');
      await expect(dialog).toBeVisible();
      const closeBtnBox = await dialog.getByRole('button', { name: 'Close dialog' }).boundingBox();
      const okBtnBox = await dialog.getByRole('button', { name: 'OK', exact: true }).boundingBox();
      expect(closeBtnBox).not.toBeNull();
      expect(okBtnBox).not.toBeNull();
      expect(closeBtnBox!.x + closeBtnBox!.width).toBeLessThanOrEqual(1024);
      expect(okBtnBox!.y + okBtnBox!.height).toBeLessThanOrEqual(768);
      await dialog.getByRole('button', { name: 'Cancel' }).click();
      await expect(dialog).toHaveCount(0);

      // 4. ContextMenu uses native top-layer popover="manual" host
      await page.locator('.se-tab').first().click({ button: 'right' });
      const popoverHost = page.locator('dc-context-menu [popover="manual"]');
      await expect(popoverHost.locator('.dc-context-menu')).toBeVisible();
      const isTopLayer = await popoverHost.evaluate((el) => el.matches(':popover-open'));
      expect(isTopLayer).toBe(true);
      await page.keyboard.press('Escape');
      await expect(page.locator('.dc-context-menu')).toHaveCount(0);
    });

    test(
      'Prompt 082: Security panel has zero nested vertical scrollbars across its tabs in Left Dock',
      async ({ page }) => {
        await page.setViewportSize({ width: 1440, height: 900 });
        await page.goto('/');

        await page.getByRole('button', { name: 'More Tool Windows' }).click();
        await page
          .locator('.dc-context-menu')
          .getByRole('menuitem', { name: 'Security', exact: true })
          .click();
        await expect(page.locator('dc-security-diagnostics-panel')).toBeVisible();

        const tabs = page.locator('dc-security-diagnostics-panel [role="tab"]');
        const tabCount = await tabs.count();
        const allNested: string[] = [];
        for (let i = 0; i < tabCount; i++) {
          await tabs.nth(i).click();
          await page.waitForTimeout(100);
          allNested.push(...(await findNestedVerticalScrollbars(page, 'dc-workbench-left-dock')));
        }
        expect(allNested).toEqual([]);
      },
    );

    test(
      'Prompt 082: Toolbar, Statusbar, MenuBar, and Settings stay inside viewport across 1024x768, 1100x760, 1440x900, and 120% UI zoom',
      async ({ page }) => {
        await page.goto('/');

        const cases: readonly { width: number; height: number; zoom: number }[] = [
          { width: 1440, height: 900, zoom: 1 },
          { width: 1100, height: 760, zoom: 1 },
          { width: 1024, height: 768, zoom: 1 },
          { width: 1024, height: 768, zoom: 1.2 },
        ];

        for (const c of cases) {
          await page.setViewportSize({ width: c.width, height: c.height });
          await page.evaluate((z) => {
            document.documentElement.style.setProperty('--dc-ui-zoom', String(z));
          }, c.zoom);
          await page.waitForTimeout(80);

          // Search & Settings buttons must remain fully inside the viewport
          for (const btnName of [
            'Open Search Everywhere / Command Palette',
            'Open Appearance Settings',
          ]) {
            const box = await page.getByRole('button', { name: btnName }).boundingBox();
            expect(box, `${btnName} at ${c.width}x${c.height}@${c.zoom}`).not.toBeNull();
            expect(box!.x).toBeGreaterThanOrEqual(0);
            expect(box!.x + box!.width).toBeLessThanOrEqual(c.width + 1);
            expect(box!.y + box!.height).toBeLessThanOrEqual(c.height + 1);
          }

          // Status bar core pills (Panel toggle, Trusted, Language) must stay within viewport
          const statusRight = await page.locator('.status-right').boundingBox();
          expect(statusRight).not.toBeNull();
          expect(statusRight!.x + statusRight!.width).toBeLessThanOrEqual(c.width + 1);

          // MenuBar dropdown stays inside viewport even at 120% zoom
          const helpTrigger = page
            .locator('dc-menu-bar [role="menuitem"]')
            .filter({ hasText: 'Help' })
            .first();
          await helpTrigger.click();
          const dropdown = page.locator('.dc-menubar-dropdown').first();
          await expect(dropdown).toBeVisible();
          const ddBox = await dropdown.boundingBox();
          expect(ddBox).not.toBeNull();
          expect(ddBox!.x).toBeGreaterThanOrEqual(-1);
          expect(ddBox!.x + ddBox!.width).toBeLessThanOrEqual(c.width + 1);
          expect(ddBox!.y + ddBox!.height).toBeLessThanOrEqual(c.height + 1);
          await page.keyboard.press('Escape');
          await expect(dropdown).toHaveCount(0);
        }

        // Settings dialog remains inside viewport and has zero nested vertical scrollbars at 1024x768 @ 120% zoom
        await page.getByRole('button', { name: 'Open Appearance Settings' }).click();
        const dialog = page.locator('dc-settings-dialog dialog[open]');
        await expect(dialog).toBeVisible();
        const dialogBox = await dialog.boundingBox();
        expect(dialogBox).not.toBeNull();
        expect(dialogBox!.x + dialogBox!.width).toBeLessThanOrEqual(1025);
        expect(dialogBox!.y + dialogBox!.height).toBeLessThanOrEqual(769);
        expect(await findNestedVerticalScrollbars(page, 'dc-settings-dialog dialog[open]')).toEqual(
          [],
        );

        // Verify Keymap & Color Scheme pages inside Settings also have zero nested vertical scrollbars
        await dialog.getByRole('treeitem', { name: 'Keymap' }).click();
        await page.waitForTimeout(80);
        expect(await findNestedVerticalScrollbars(page, 'dc-settings-dialog dialog[open]')).toEqual(
          [],
        );

        await dialog.getByRole('treeitem', { name: 'Color Scheme' }).click();
        await page.waitForTimeout(80);
        expect(await findNestedVerticalScrollbars(page, 'dc-settings-dialog dialog[open]')).toEqual(
          [],
        );

        await dialog.getByRole('button', { name: 'Cancel' }).click();
      },
    );

    test(
      'Prompt 082: HTTP Client, Services, AI Agent (incl. Q&A tab), Collab have 0 nested Y-scrollbars and 230px Bottom Dock shows usable content',
      async ({ page }) => {
        await page.setViewportSize({ width: 1280, height: 800 });
        await page.goto('/');

        // 1. HTTP Client in Right Dock (all request & response tabs)
        await page.getByRole('button', { name: 'HTTP, REST and GraphQL Client' }).click();
        await expect(page.locator('dc-http-client-panel')).toBeVisible();
        const httpReqTabs = page.locator('dc-http-client-panel .dc-request-pane [role="tab"]');
        for (let i = 0; i < (await httpReqTabs.count()); i++) {
          await httpReqTabs.nth(i).click();
          await page.waitForTimeout(60);
          expect(await findNestedVerticalScrollbars(page, 'dc-workbench-right-dock')).toEqual([]);
        }
        const httpResTabs = page.locator('dc-http-client-panel .dc-response-pane [role="tab"]');
        for (let i = 0; i < (await httpResTabs.count()); i++) {
          await httpResTabs.nth(i).click();
          await page.waitForTimeout(60);
          expect(await findNestedVerticalScrollbars(page, 'dc-workbench-right-dock')).toEqual([]);
        }

        // 2. AI Agent in Right Dock: Q&A tab fits inside panel bounds & 0 nested vertical scrollbars across all 4 tabs
        await page.getByRole('button', { name: 'AI Agent Mode and Code Review' }).click();
        await expect(page.locator('dc-ai-agent-panel')).toBeVisible();
        const agentPanelBox = await page.locator('dc-ai-agent-panel').boundingBox();
        const qaTab = page.locator('dc-ai-agent-panel #dc-ag-tab-codebaseQa');
        const qaBox = await qaTab.boundingBox();
        expect(agentPanelBox).not.toBeNull();
        expect(qaBox).not.toBeNull();
        expect(qaBox!.x + qaBox!.width).toBeLessThanOrEqual(
          agentPanelBox!.x + agentPanelBox!.width + 1,
        );
        const agentTabs = page.locator('dc-ai-agent-panel [role="tab"]');
        for (let i = 0; i < (await agentTabs.count()); i++) {
          await agentTabs.nth(i).click();
          await page.waitForTimeout(60);
          expect(await findNestedVerticalScrollbars(page, 'dc-workbench-right-dock')).toEqual([]);
        }

        // 3. Collab in Right Dock: 0 nested vertical scrollbars
        await page.getByRole('button', { name: 'Live Share Collaboration' }).click();
        await expect(page.locator('dc-collab-panel')).toBeVisible();
        await page.waitForTimeout(60);
        expect(await findNestedVerticalScrollbars(page, 'dc-workbench-right-dock')).toEqual([]);

        // 4. Bottom Dock at default 230px height: usable content & 0 nested Y-scrollbars in Services
        const bottomPanels: readonly { tabLabel: string; selector: string; overflow?: boolean }[] = [
          { tabLabel: 'Services', selector: 'dc-services-panel .dc-sp-body' },
          { tabLabel: 'Find', selector: 'dc-find-in-files .dc-find-split' },
          { tabLabel: 'Git', selector: 'dc-git-browser .dc-gb-shell' },
          { tabLabel: 'Debug', selector: 'dc-debug-panel .dc-tab-body' },
          { tabLabel: 'Compare', selector: 'dc-file-compare .dc-fc-sbs-body' },
          { tabLabel: 'Web Studio', selector: 'dc-web-studio-panel .dc-ws-body', overflow: true },
          { tabLabel: 'Profiler', selector: 'dc-profiler-panel .dc-pf-body', overflow: true },
          { tabLabel: 'Remote / K8s', selector: 'dc-remote-k8s-panel .dc-rk-body', overflow: true },
        ];

        for (const panel of bottomPanels) {
          if (panel.overflow) {
            await page.getByRole('button', { name: 'More bottom tool windows' }).click();
            await page
              .locator('.dc-context-menu')
              .getByRole('menuitem', { name: panel.tabLabel, exact: true })
              .click();
          } else {
            await page
              .locator('dc-workbench-bottom-dock [role="tab"]')
              .filter({ hasText: panel.tabLabel })
              .first()
              .click();
          }
          const contentEl = page.locator(panel.selector).first();
          await expect(contentEl).toBeVisible();
          const box = await contentEl.boundingBox();
          expect(box, `${panel.tabLabel} content box`).not.toBeNull();
          expect(box!.height, `${panel.tabLabel} usable content height`).toBeGreaterThanOrEqual(48);

          if (panel.tabLabel === 'Services') {
            const spTabs = page.locator('dc-services-panel [role="tab"]');
            for (let i = 0; i < (await spTabs.count()); i++) {
              await spTabs.nth(i).click();
              await page.waitForTimeout(60);
              expect(await findNestedVerticalScrollbars(page, 'dc-workbench-bottom-dock')).toEqual(
                [],
              );
            }
          }
        }
      },
    );

    test(
      'Prompt 083: Repo-wide WebKit scrollbar & backdrop-filter parity, long toast wrapping, HTTP tabs, npm scripts, and Docker/K8s logs drawer',
      async ({ page }) => {
        // 1. Repository-wide static CSS audit for scrollbar-width: none and backdrop-filter parity
        const repoRoot = process.cwd();
        const scanRoots = [path.join(repoRoot, 'packages'), path.join(repoRoot, 'apps/ide/src')];
        const files: string[] = [];
        const walk = (dir: string): void => {
          for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
            const full = path.join(dir, entry.name);
            if (entry.isDirectory()) {
              if (entry.name !== 'node_modules' && entry.name !== 'dist') {
                walk(full);
              }
            } else if (
              (entry.name.endsWith('.ts') || entry.name.endsWith('.css')) &&
              !entry.name.endsWith('.spec.ts')
            ) {
              files.push(full);
            }
          }
        };
        for (const r of scanRoots) {
          walk(r);
        }

        const missingWebkitScrollbar: string[] = [];
        const missingWebkitBackdrop: string[] = [];
        for (const file of files) {
          const content = fs.readFileSync(file, 'utf8');
          const rel = path.relative(repoRoot, file);
          if (/scrollbar-width:\s*none/.test(content)) {
            if (!/::-webkit-scrollbar[^{]*\{[^}]*display:\s*none/.test(content)) {
              missingWebkitScrollbar.push(rel);
            }
          }
          const backdropRe = /(^|[^-])backdrop-filter:\s*([^;]+);/g;
          let match: RegExpExecArray | null;
          while ((match = backdropRe.exec(content)) !== null) {
            const windowStart = Math.max(0, match.index - 180);
            const windowEnd = Math.min(content.length, match.index + 180);
            const snippet = content.slice(windowStart, windowEnd);
            if (!/-webkit-backdrop-filter:\s*/.test(snippet)) {
              missingWebkitBackdrop.push(rel);
            }
          }
        }
        expect(missingWebkitScrollbar).toEqual([]);
        expect(missingWebkitBackdrop).toEqual([]);

        // 2. Live UI checks at 1280x800
        await page.setViewportSize({ width: 1280, height: 800 });
        await page.goto('/');

        // 2a. HTTP Client tabs (Assertions, History) stay readable & within narrow Right Dock
        await page.getByRole('button', { name: 'HTTP, REST and GraphQL Client' }).click();
        await expect(page.locator('dc-http-client-panel')).toBeVisible();
        const httpBox = await page.locator('dc-http-client-panel').boundingBox();
        const resAssertionsTab = page.locator('dc-http-client-panel #dc-res-tab-assertions');
        const resHistoryTab = page.locator('dc-http-client-panel #dc-res-tab-history');
        const assertionsBox = await resAssertionsTab.boundingBox();
        const historyBox = await resHistoryTab.boundingBox();
        expect(httpBox).not.toBeNull();
        expect(assertionsBox).not.toBeNull();
        expect(historyBox).not.toBeNull();
        expect(assertionsBox!.width).toBeGreaterThanOrEqual(40);
        expect(historyBox!.x + historyBox!.width).toBeLessThanOrEqual(
          httpBox!.x + httpBox!.width + 1,
        );

        // 2b. npm Scripts panel rows stay readable & unclipped in narrow Left Dock
        await page.getByRole('button', { name: 'npm and pnpm Scripts' }).click();
        await expect(page.locator('dc-npm-scripts-panel')).toBeVisible();
        const npmBox = await page.locator('dc-npm-scripts-panel').boundingBox();
        const firstScriptName = page.locator('dc-npm-scripts-panel .dc-npm-script-name').first();
        await expect(firstScriptName).toBeVisible();
        const scriptBox = await firstScriptName.boundingBox();
        expect(npmBox).not.toBeNull();
        expect(scriptBox).not.toBeNull();
        expect(scriptBox!.width).toBeGreaterThanOrEqual(24);
        expect(scriptBox!.x + scriptBox!.width).toBeLessThanOrEqual(npmBox!.x + npmBox!.width + 1);

        // 2c. Docker Logs drawer keeps controls inside panel bounds without clipping, also while
        // npm stays docked below Docker (stacked Left Dock)
        await page.getByRole('button', { name: 'Docker and Registry Explorer' }).click();
        await expect(page.locator('dc-docker-explorer')).toBeVisible();
        await expect(page.locator('dc-npm-scripts-panel')).toBeVisible();
        const logsBtn = page.locator('dc-docker-explorer button', { hasText: 'Logs' }).first();
        if (await logsBtn.isVisible()) {
          await logsBtn.click();
          const drawer = page.locator('dc-docker-explorer .dc-logs-drawer');
          await expect(drawer).toBeVisible();
          const dockerBox = await page.locator('dc-docker-explorer').boundingBox();
          const drawerBox = await drawer.boundingBox();
          expect(dockerBox).not.toBeNull();
          expect(drawerBox).not.toBeNull();
          expect(drawerBox!.x + drawerBox!.width).toBeLessThanOrEqual(
            dockerBox!.x + dockerBox!.width + 1,
          );
          expect(drawerBox!.y + drawerBox!.height).toBeLessThanOrEqual(
            dockerBox!.y + dockerBox!.height + 1,
          );
        }

        // 2d. Long file path in Toast wraps without causing horizontal overflow
        await page.evaluate(() => {
          const stack = document.querySelector('.dc-toast-stack');
          if (!stack) {
            return;
          }
          const ngAttr = Array.from(stack.attributes).find((a) =>
            a.name.startsWith('_ngcontent-'),
          )?.name;
          const el = document.createElement('div');
          el.className = 'dc-toast info';
          el.setAttribute('data-test-long-toast', 'true');
          el.innerHTML =
            '<span class="dc-toast-badge">i</span>' +
            '<div class="dc-toast-copy"><strong>Saved</strong><p>/Users/developer/workspaces/extremely-long-monorepo-project-name/packages/ide-workbench/src/components/very-deeply-nested-file-name-without-spaces.component.ts</p></div>' +
            '<button type="button" class="dc-toast-close">x</button>';
          if (ngAttr) {
            el.setAttribute(ngAttr, '');
            for (const child of Array.from(el.querySelectorAll('*'))) {
              child.setAttribute(ngAttr, '');
            }
          }
          stack.appendChild(el);
        });
        const longToast = page.locator('[data-test-long-toast="true"]');
        const toastBox = await longToast.boundingBox();
        expect(toastBox).not.toBeNull();
        expect(toastBox!.width).toBeLessThanOrEqual(362);
        expect(toastBox!.x + toastBox!.width).toBeLessThanOrEqual(1280);
      },
    );

    test(
      'Prompt 084: Roving-tabindex keyboard navigation moves real browser focus across all 7 workbench tablists with 0 console/page errors',
      async ({ page }) => {
        const consoleErrors: string[] = [];
        const pageErrors: string[] = [];
        page.on('console', (msg) => {
          if (msg.type() === 'error') {
            consoleErrors.push(msg.text());
          }
        });
        page.on('pageerror', (err) => pageErrors.push(err.message));

        await page.setViewportSize({ width: 1440, height: 900 });
        await page.goto('/');

        const assertRovingTablist = async (tablistSelector: string, label: string) => {
          const tabs = page.locator(`${tablistSelector} [role="tab"]`);
          const count = await tabs.count();
          expect(count, `${label} tab count`).toBeGreaterThanOrEqual(3);

          const tab0 = tabs.nth(0);
          const tab1 = tabs.nth(1);
          const lastTab = tabs.nth(count - 1);
          const id0 = await tab0.getAttribute('id');
          const id1 = await tab1.getAttribute('id');
          const idLast = await lastTab.getAttribute('id');

          await tab0.click();
          await tab0.focus();
          await expect(tab0).toHaveAttribute('tabindex', '0');
          await expect(tab1).toHaveAttribute('tabindex', '-1');

          await page.keyboard.press('ArrowRight');
          await expect(tab1).toBeFocused();
          await expect(tab1).toHaveAttribute('aria-selected', 'true');
          await expect(tab1).toHaveAttribute('tabindex', '0');
          await expect(tab0).toHaveAttribute('tabindex', '-1');
          expect(await page.evaluate(() => document.activeElement?.id)).toBe(id1);

          await page.keyboard.press('End');
          await expect(lastTab).toBeFocused();
          await expect(lastTab).toHaveAttribute('aria-selected', 'true');
          expect(await page.evaluate(() => document.activeElement?.id)).toBe(idLast);

          await page.keyboard.press('Home');
          await expect(tab0).toBeFocused();
          await expect(tab0).toHaveAttribute('aria-selected', 'true');
          expect(await page.evaluate(() => document.activeElement?.id)).toBe(id0);
        };

        // 1. Security (Left Dock More menu)
        await page.getByRole('button', { name: 'More Tool Windows' }).click();
        await page
          .locator('.dc-context-menu')
          .getByRole('menuitem', { name: 'Security', exact: true })
          .click();
        await expect(page.locator('dc-security-diagnostics-panel')).toBeVisible();
        await assertRovingTablist('dc-security-diagnostics-panel .dc-sec-tabs', 'Security');

        // 2. Code Analysis (Left Dock More menu)
        await page.getByRole('button', { name: 'More Tool Windows' }).click();
        await page
          .locator('.dc-context-menu')
          .getByRole('menuitem', { name: 'Analysis', exact: true })
          .click();
        await expect(page.locator('dc-code-analysis-panel')).toBeVisible();
        await assertRovingTablist('dc-code-analysis-panel .dc-an-tabs', 'Code Analysis');

        // 3. Power Tools (Left Dock More menu)
        await page.getByRole('button', { name: 'More Tool Windows' }).click();
        await page
          .locator('.dc-context-menu')
          .getByRole('menuitem', { name: 'Tools', exact: true })
          .click();
        await expect(page.locator('dc-power-tools-panel')).toBeVisible();
        await assertRovingTablist('dc-power-tools-panel .dc-pt-tabs', 'Power Tools');

        // 4. AI Agent (Right Dock)
        await page.getByRole('button', { name: 'AI Agent Mode and Code Review' }).click();
        await expect(page.locator('dc-ai-agent-panel')).toBeVisible();
        await assertRovingTablist('dc-ai-agent-panel .dc-ag-tabs', 'AI Agent');

        // 5. Services (Bottom Dock)
        await page
          .locator('dc-workbench-bottom-dock [role="tab"]')
          .filter({ hasText: 'Services' })
          .first()
          .click();
        await expect(page.locator('dc-services-panel')).toBeVisible();
        await assertRovingTablist('dc-services-panel .dc-sp-tabs', 'Services');

        // 6. Web Studio (Bottom Dock More menu)
        await page.getByRole('button', { name: 'More bottom tool windows' }).click();
        await page
          .locator('.dc-context-menu')
          .getByRole('menuitem', { name: 'Web Studio', exact: true })
          .click();
        await expect(page.locator('dc-web-studio-panel')).toBeVisible();
        await assertRovingTablist('dc-web-studio-panel .dc-ws-tabs', 'Web Studio');

        // 7. Profiler (Bottom Dock More menu)
        await page.getByRole('button', { name: 'More bottom tool windows' }).click();
        await page
          .locator('.dc-context-menu')
          .getByRole('menuitem', { name: 'Profiler', exact: true })
          .click();
        await expect(page.locator('dc-profiler-panel')).toBeVisible();
        await assertRovingTablist('dc-profiler-panel .dc-pf-tabs', 'Profiler');

        expect(consoleErrors).toEqual([]);
        expect(pageErrors).toEqual([]);
      },
    );
  });
});
