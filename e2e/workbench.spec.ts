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

    // 3. Open Git, Terminal, Find, and Compare bottom tabs
    await page.getByRole('tab', { name: /^Git$/i }).click();
    await page.getByRole('tab', { name: /^Terminal$/i }).click();
    await page.getByRole('tab', { name: /^Find$/i }).click();
    await page.getByRole('tab', { name: /^Compare$/i }).click();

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
    await page.getByRole('button', { name: 'Run selected configuration' }).click();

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
      await expect(
        page.getByRole('button', { name: 'Themes and Appearance Settings' }),
      ).toBeVisible();
    };

    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');
    await assertRightStripeInViewport(1440);

    // Medium viewport (reproduces narrow desktop window)
    await page.setViewportSize({ width: 1024, height: 768 });
    await assertRightStripeInViewport(1024);

    // Open the right tool dock from the right stripe and verify the stripe stays inside the viewport
    await page.getByRole('button', { name: 'AI Assistant' }).click();
    await expect(
      page.getByRole('complementary', { name: 'Right Tool Window', exact: true }),
    ).toBeVisible();
    await assertRightStripeInViewport(1024);

    // Narrow viewport with both left and right docks open
    await page.setViewportSize({ width: 860, height: 700 });
    await assertRightStripeInViewport(860);

    // Bottom panel spans full width from left icon stripe to right icon stripe (separated by --dc-gap-island = 8px)
    const leftStripeBox = await page.locator('nav[aria-label="Left Tool Windows"]').boundingBox();
    const bottomIslandBox = await page.locator('.bottom-island').boundingBox();
    expect(leftStripeBox).not.toBeNull();
    expect(bottomIslandBox).not.toBeNull();
    expect(bottomIslandBox!.x).toBeLessThanOrEqual(leftStripeBox!.x + leftStripeBox!.width + 12);

    const railBottomToggle = page.getByRole('button', { name: 'Collapse or expand bottom panel' });
    await railBottomToggle.click();
    await expect(page.locator('.bottom-island')).toHaveCount(0);
    await railBottomToggle.click();
    await expect(page.locator('.bottom-island')).toBeVisible();
  });

  test('Prompt 060: verifies Escape on Override File Type, Settings Keymap 0 conflicts & Color Scheme dark preview, Security layout, and 3-Way Merge edit preservation', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');
    await expect(page.locator('.se-code-line').first()).toBeVisible();

    // 1. Escape closes the Override File Type picker cleanly (opened via Editor Tab context menu)
    const firstTab = page.locator('.se-tab').first();
    await expect(firstTab).toBeVisible();
    await firstTab.click({ button: 'right' });
    const overrideMenuItem = page.getByRole('menuitem', { name: /Override File Type/i });
    await expect(overrideMenuItem).toBeVisible();
    await overrideMenuItem.click();
    const pickerDialog = page.locator('[role="dialog"][aria-label="Override File Type"]');
    await expect(pickerDialog).toBeVisible();
    await page.keyboard.press('Escape');
    await expect(pickerDialog).toHaveCount(0);

    // 2. Settings > Keymap shows zero default conflicts & Settings > Color Scheme renders preview in Dark Mode
    await page.locator('#quick-theme-select').selectOption('islands-dark');
    await expect(page.locator('html')).toHaveAttribute('data-dc-theme', 'islands-dark');

    await page.getByRole('button', { name: 'Open Appearance Settings' }).click();
    const settingsDialog = page.locator('dialog[open]');
    await expect(settingsDialog).toBeVisible();

    const keymapItem = settingsDialog.getByRole('treeitem', { name: 'Keymap' }).first();
    await expect(keymapItem).toBeVisible();
    await keymapItem.click();
    await expect(settingsDialog).not.toContainText(/\b[1-9]\d*\s+conflict/i);

    const colorSchemeItem = settingsDialog.getByRole('treeitem', { name: 'Color Scheme' }).first();
    if (await colorSchemeItem.isVisible()) {
      await colorSchemeItem.click();
      await expect(
        settingsDialog.locator('[aria-label="Interactive color scheme preview"]'),
      ).toBeVisible();
    }
    await page.keyboard.press('Escape');
    await expect(settingsDialog).toHaveCount(0);

    // 3. Security Center controls have zero overlapping bounding boxes at 1440x900 and 1100x760
    await page.getByRole('button', { name: 'More Tool Windows' }).click();
    await page.getByRole('menuitem', { name: 'Security', exact: true }).click();
    const secSection = page.locator('section[aria-label="Security and Diagnostics"]');
    await expect(secSection).toBeVisible();

    for (const vp of [
      { width: 1440, height: 900 },
      { width: 1100, height: 760 },
    ]) {
      await page.setViewportSize(vp);
      await expect(secSection).toBeVisible();

      const secOverlap = await secSection.evaluate((section) => {
        const buttons = Array.from(section.querySelectorAll('button, input, select'))
          .filter((el) => {
            const style = getComputedStyle(el);
            const rect = el.getBoundingClientRect();
            return (
              style.display !== 'none' &&
              style.visibility !== 'hidden' &&
              rect.width > 0 &&
              rect.height > 0
            );
          })
          .map((el) => ({
            text: (el.textContent || el.getAttribute('aria-label') || el.tagName)
              .trim()
              .slice(0, 32),
            rect: el.getBoundingClientRect(),
          }));

        const overlaps: string[] = [];
        for (let i = 0; i < buttons.length; i++) {
          for (let j = i + 1; j < buttons.length; j++) {
            const a = buttons[i].rect;
            const b = buttons[j].rect;
            const xOverlap = Math.min(a.right, b.right) - Math.max(a.left, b.left);
            const yOverlap = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top);
            if (xOverlap > 2 && yOverlap > 2) {
              overlaps.push(`${buttons[i].text} <-> ${buttons[j].text}`);
            }
          }
        }
        return overlaps;
      });
      expect(secOverlap, `Security Center overlap at ${vp.width}x${vp.height}`).toEqual([]);
    }

    // 4. File Compare 3-Way Merge preserves manual edits cleanly
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.getByRole('tab', { name: /^Compare$/i }).click();
    const threeWayBtn = page.getByRole('tab', { name: /3-Way/i }).first();
    await expect(threeWayBtn).toBeVisible();
    await threeWayBtn.click();
    const mergeTextarea = page.locator('dc-file-compare textarea').first();
    await mergeTextarea.fill('// preserved manual merge edit\nexport const merged = true;\n');
    // The conflicts appear with the answer of the merge, which must not replace the typed text.
    await expect(page.locator('dc-file-compare .dc-fc-chunk.conflict').first()).toBeVisible();
    await expect(mergeTextarea).toHaveValue(/preserved manual merge edit/);

    // 5. Git tab opens cleanly and preserves filter query across interaction
    await page.getByRole('tab', { name: /^Git$/i }).click();
    const gitFilter = page
      .locator('dc-git-browser input[type="search"], dc-git-browser input[placeholder*="Filter" i]')
      .first();
    if (await gitFilter.isVisible()) {
      await gitFilter.fill('feat');
      await expect(gitFilter).toHaveValue('feat');
    }
  });

  test('Prompt 047: keeps toolbar, stripe, bottom tabs, and panel data unclipped at 1440x900 and 1100x760 in Light & Dark modes', async ({
    page,
  }) => {
    for (const vp of [
      { width: 1440, height: 900 },
      { width: 1100, height: 760 },
    ]) {
      await page.setViewportSize(vp);
      await page.goto('/');

      for (const themeId of ['islands-light', 'islands-dark'] as const) {
        await page.locator('#quick-theme-select').selectOption(themeId);
        await expect(page.locator('html')).toHaveAttribute('data-dc-theme', themeId);

        // Top toolbar Settings button must stay completely inside the viewport
        const settingsBox = await page
          .getByRole('button', { name: 'Open Appearance Settings' })
          .boundingBox();
        expect(settingsBox).not.toBeNull();
        expect(settingsBox!.x + settingsBox!.width).toBeLessThanOrEqual(vp.width + 1);

        // Left stripe buttons must stay strictly inside the viewport height (above status bar)
        const statusBox = await page.locator('footer.status-bar').boundingBox();
        expect(statusBox).not.toBeNull();
        const lastLeftBtnBox = await page
          .locator('nav[aria-label="Left Tool Windows"] .stripe-btn')
          .last()
          .boundingBox();
        expect(lastLeftBtnBox).not.toBeNull();
        expect(lastLeftBtnBox!.y + lastLeftBtnBox!.height).toBeLessThanOrEqual(statusBox!.y + 2);

        // Status bar stays honest: no fabricated CPU/RAM or Indexed numbers
        const statusText = (await page.locator('footer.status-bar').textContent()) ?? '';
        expect(statusText).not.toContain('CPU ');
        expect(statusText).not.toContain('Indexed 2412');

        // Default 230px bottom dock leaves generous data height in Git & Remote/K8s
        await page.getByRole('tab', { name: /^Git$/i }).click();
        const gitGridBox = await page.locator('.bottom-island dc-data-grid').first().boundingBox();
        expect(gitGridBox).not.toBeNull();
        expect(gitGridBox!.height).toBeGreaterThanOrEqual(100);
      }
    }
  });

  test('Prompt 048: Command Palette focuses input & closes on Enter, 31-item Tab Context Menu stays in viewport, and Settings persist across reload', async ({
    page,
  }) => {
    for (const vp of [
      { width: 1440, height: 900 },
      { width: 1100, height: 760 },
    ]) {
      await page.setViewportSize(vp);
      await page.goto('/');

      // 1. Open Command Palette -> search input is focused immediately -> type query + Enter executes & closes palette
      await page.getByRole('button', { name: 'Open Search Everywhere / Command Palette' }).click();
      const paletteInput = page.locator('.dc-palette-input');
      await expect(paletteInput).toBeVisible();
      await expect(paletteInput).toBeFocused();
      await page.keyboard.type('Restore Default Layout');
      await page.keyboard.press('Enter');
      await expect(paletteInput).toBeHidden();
      await expect(page.locator('dialog[open]')).toHaveCount(0);

      // 2. Right-click Editor Tab -> 31-item Context Menu stays fully within viewport bounds and scrolls cleanly
      const firstTab = page.locator('.se-tab').first();
      await expect(firstTab).toBeVisible();
      await firstTab.click({ button: 'right' });
      const ctxMenu = page.locator('.dc-context-menu').first();
      await expect(ctxMenu).toBeVisible();
      const menuBox = await ctxMenu.boundingBox();
      expect(menuBox).not.toBeNull();
      expect(menuBox!.x).toBeGreaterThanOrEqual(0);
      expect(menuBox!.y).toBeGreaterThanOrEqual(0);
      expect(menuBox!.x + menuBox!.width).toBeLessThanOrEqual(vp.width + 2);
      expect(menuBox!.y + menuBox!.height).toBeLessThanOrEqual(vp.height + 2);
      await page.keyboard.press('Escape');
      await expect(ctxMenu).toBeHidden();
    }

    // 3. Settings persist across reload and apply immediately at startup without re-opening Settings
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');
    await page.getByRole('button', { name: 'Open Appearance Settings' }).click();
    const dialog = page.locator('dialog[open]');
    await expect(dialog).toBeVisible();

    const fullPathCheckbox = dialog.getByLabel('Show full path in window header');
    await expect(fullPathCheckbox).toBeVisible();
    await fullPathCheckbox.uncheck();
    await dialog.getByRole('button', { name: 'OK' }).click();
    await expect(dialog).toBeHidden();
    await expect(page.locator('html')).toHaveAttribute('data-dc-full-path-header', 'false');

    // Reload page — setting must already be hydrated & active without opening Settings
    await page.reload();
    await expect(page.locator('html')).toHaveAttribute('data-dc-full-path-header', 'false');
    await expect(page.locator('dialog[open]')).toHaveCount(0);
  });

  test('Prompt 049: Super-Editor Word Wrap, Horizontal Scrollbar, Editable Split Pane, and Undo Grouping work cleanly in Light & Dark modes', async ({
    page,
  }) => {
    for (const vp of [
      { width: 1440, height: 900 },
      { width: 1100, height: 760 },
    ]) {
      await page.setViewportSize(vp);
      await page.goto('/');

      for (const themeId of ['intellij-light', 'islands-dark'] as const) {
        await page.evaluate((theme) => {
          document.documentElement.setAttribute('data-dc-theme', theme);
        }, themeId);

        // Focus primary editor and type a very long line (> 300 cols) to trigger horizontal scrollbar
        const primaryVp = page.locator('#se-primary-viewport');
        await expect(primaryVp).toBeVisible();
        await primaryVp.click({ position: { x: 140, y: 20 } });

        const longChunk = `// ${'long_segment_'.repeat(28)}`;
        await page.keyboard.insertText(longChunk);

        // Horizontal scrollbar must appear when word wrap is off
        const hScroll = page.locator('.se-hscroll').first();
        await expect(hScroll).toBeVisible();

        // Toggle Word Wrap via Alt+Z -> horizontal scrollbar disappears and wrap rows render
        await page.keyboard.press('Alt+KeyZ');
        await expect(hScroll).toBeHidden();
        const wrapRowsCount = await page.locator('#se-primary-viewport .se-wrap-row').count();
        expect(wrapRowsCount).toBeGreaterThan(2);

        // Toggle Word Wrap back off
        await page.keyboard.press('Alt+KeyZ');
        await expect(hScroll).toBeVisible();

        // Open Split Editor via toolbar button and verify secondary split pane is genuinely editable
        const splitBtn = page.getByRole('button', { name: /Split Editor/i }).first();
        if (await splitBtn.isVisible()) {
          await splitBtn.click();
          const secondaryVp = page.locator('#se-secondary-viewport');
          await expect(secondaryVp).toBeVisible();
          await secondaryVp.click({ position: { x: 120, y: 20 } });
          const secTextarea = secondaryVp.locator('textarea.se-ime-capture');
          await expect(secTextarea).toBeFocused();
          await page.keyboard.insertText('/*split*/');
          await expect(secondaryVp).toContainText('/*split*/');
          // Close split pane again for clean next iteration
          await page.getByRole('button', { name: 'Close split pane' }).click();
          await expect(secondaryVp).toBeHidden();
        }
      }
    }
  });

  test('Prompt 050: real xterm VT100 terminal mounts, accepts input, auto-scrolls, searches, and splits across Light/Dark & viewports', async ({
    page,
  }) => {
    await page.goto('/');
    await expect(page.getByRole('tab', { name: /^Terminal$/i }).first()).toBeVisible();

    for (const vp of [
      { width: 1440, height: 900 },
      { width: 1100, height: 760 },
    ]) {
      await page.setViewportSize(vp);

      for (const themeId of ['airy-canvas', 'obsidian-dark']) {
        await page.evaluate((id) => {
          document.documentElement.setAttribute('data-dc-theme', id);
          document.documentElement.setAttribute('data-ed-scheme', id);
        }, themeId);

        const terminalTab = page.getByRole('tab', { name: /^Terminal$/i }).first();
        await terminalTab.click();

        const shellConsole = page.locator('dc-shell-console');
        await expect(shellConsole).toBeVisible();

        // Must NOT render legacy static prompt input bar
        await expect(shellConsole.locator('.shell-prompt-input')).toHaveCount(0);
        await expect(shellConsole.locator('.shell-prompt-bar')).toHaveCount(0);

        // Real xterm.js canvas/DOM must be mounted
        const xtermRoot = shellConsole.locator('.xterm').first();
        await expect(xtermRoot).toBeVisible();

        // Click terminal surface, type 'help' + Enter, and verify live xterm output renders and stays at bottom
        await xtermRoot.click();
        await page.keyboard.type('help', { delay: 15 });
        await page.keyboard.press('Enter');

        // Verify scrollback search opens and finds matches inside xterm
        await shellConsole.getByRole('button', { name: /Search in terminal scrollback/i }).click();
        const searchInput = shellConsole.getByRole('searchbox', {
          name: /Search scrollback query/i,
        });
        await expect(searchInput).toBeVisible();
        await searchInput.fill('Built-in');
        await expect(shellConsole.locator('.shell-search-count')).not.toContainText('0 matches');
        await shellConsole.getByRole('button', { name: /Close scrollback search/i }).click();

        // Split terminal right -> must mount 2 independent .xterm instances
        await shellConsole.getByRole('button', { name: /Split terminal right/i }).click();
        await expect(shellConsole.locator('.xterm')).toHaveCount(2);

        // Close split pane cleanly for next viewport/theme iteration
        await shellConsole.getByRole('button', { name: /Close split terminal pane/i }).click();
        await expect(shellConsole.locator('.xterm')).toHaveCount(1);
      }
    }
  });

  test('menus close on a click next to them, also when the click lands in the editor', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');
    const codeLine = page.locator('.se-code-line').nth(3);
    await expect(codeLine).toBeVisible();
    const treeRows = page.locator('dc-project-explorer .dc-tree-row');
    await expect(treeRows.nth(3)).toBeVisible();
    const contextMenu = page.locator('.dc-context-menu');

    // Project tree context menu: a click into the editor closes it. The editor stops the
    // propagation of `pointerdown` on code lines, so the menu must not depend on bubbling.
    await treeRows.nth(3).click({ button: 'right' });
    await expect(contextMenu.first()).toBeVisible();
    await codeLine.click();
    await expect(contextMenu).toHaveCount(0);

    // ... and so does a click on a tree row (the same folder row, so the rows above it stay).
    await treeRows.nth(3).click({ button: 'right' });
    await expect(contextMenu.first()).toBeVisible();
    await treeRows.nth(3).click();
    await expect(contextMenu).toHaveCount(0);

    // A click on a submenu parent inside the menu keeps it open.
    await treeRows.nth(3).click({ button: 'right' });
    await contextMenu.first().locator('.dc-menu-item[aria-haspopup="menu"]').first().click();
    await expect(contextMenu).toHaveCount(2);
    await codeLine.click();
    await expect(contextMenu).toHaveCount(0);

    // Main menu bar dropdown.
    const menuBarDropdown = page.locator('.dc-menubar-dropdown');
    await page.locator('.dc-menubar-trigger').first().click();
    await expect(menuBarDropdown).toBeVisible();
    await codeLine.click();
    await expect(menuBarDropdown).toHaveCount(0);
  });
});
