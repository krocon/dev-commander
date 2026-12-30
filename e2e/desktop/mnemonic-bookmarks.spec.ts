/**
 * Real Tauri 2 Desktop E2E — Design 039: IntelliJ-Style Mnemonic Bookmarks
 *
 * Verifies against the compiled `dev-commander-ide` binary in an isolated temp workspace:
 * 1. Opening File A (`alpha.ts`), moving to line 7, opening Mnemonic Picker via keyboard shortcut
 *    (`Alt+F3` on macOS / `Ctrl+F11` on Win/Linux), and pressing `1` assigns mnemonic `1` and
 *    renders the gutter badge `1`.
 * 2. Switching to File B (`beta.ts`) and pressing `Ctrl+1` jumps immediately back to `alpha.ts:7`.
 * 3. Opening Bookmarks Overview (`Cmd+F3` on macOS / `Alt+Shift+F11` on Win/Linux) lists & filters
 *    the bookmark cleanly.
 * 4. Closing and relaunching the desktop binary against the same `configDir` reloads persisted
 *    `bookmarks.json` and `Ctrl+1` still jumps straight to `alpha.ts:7`.
 */

import { expect, test } from '@playwright/test';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import { createTempFixtureWorkspace, removeDirBestEffort } from './fixture-workspace';

test.describe('Real Desktop E2E: IntelliJ-Style Mnemonic Bookmarks', () => {
  test('assigns mnemonic 1 in File A, switches to File B, jumps back with Ctrl+1, shows Overview, and persists across restart', async () => {
    test.setTimeout(120_000);

    const fixture = createTempFixtureWorkspace('dc-e2e-bookmarks-');
    const sharedConfigDir = fs.mkdtempSync(path.join(os.tmpdir(), 'dc-e2e-bm-cfg-'));

    const alphaLines = Array.from({ length: 20 }, (_, i) => `export const alphaLine${i + 1} = ${i + 1};`);
    const betaLines = Array.from({ length: 15 }, (_, i) => `export const betaLine${i + 1} = ${i + 1};`);
    fs.writeFileSync(path.join(fixture.rootDir, 'alpha.ts'), `${alphaLines.join('\n')}\n`, 'utf8');
    fs.writeFileSync(path.join(fixture.rootDir, 'beta.ts'), `${betaLines.join('\n')}\n`, 'utf8');

    const isMac = process.platform === 'darwin';
    let app: DesktopAppSession | null = null;

    async function openExplorerFile(session: DesktopAppSession, fileName: string): Promise<void> {
      await session.waitFor(
        `
          const tabs = Array.from(document.querySelectorAll('.se-tab'));
          const existingTab = tabs.find((el) => (el.textContent || '').includes(args.name));
          if (existingTab) {
            if (!existingTab.classList.contains('active')) {
              const btn = existingTab.querySelector('.se-tab-select');
              (btn || existingTab).click();
            }
            return !!document.querySelector('.se-tab.active') &&
              (document.querySelector('.se-tab.active')?.textContent || '').includes(args.name);
          }
          const rows = Array.from(document.querySelectorAll('.dc-tree-row, [role="treeitem"]'));
          const row = rows.find((el) => (el.textContent || '').trim() === args.name || (el.textContent || '').includes(args.name));
          if (!row) return false;
          row.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
          row.click();
          return false;
        `,
        { name: fileName },
        15_000,
      );
      await session.waitFor(
        `
          const activeTab = document.querySelector('.se-tab.active');
          const row1 = document.querySelector('.se-row[data-line="1"]');
          return !!activeTab && (activeTab.textContent || '').includes(args.name) && !!row1;
        `,
        { name: fileName },
        15_000,
      );
    }

    try {
      // --- Session 1: Create mnemonic bookmark '1' on alpha.ts:7, jump from beta.ts, verify overview ---
      app = await launchDesktopApp({
        workspaceRoot: fixture.rootDir,
        configDir: sharedConfigDir,
      });

      await openExplorerFile(app, 'alpha.ts');

      // Click line 7 in alpha.ts so caret moves to line 7 and editor has focus
      await app.waitFor(
        `
          const row7 = document.querySelector('.se-row[data-line="7"] .se-code-line');
          if (!row7) return false;
          const rect = row7.getBoundingClientRect();
          row7.dispatchEvent(new PointerEvent('pointerdown', {
            bubbles: true,
            cancelable: true,
            button: 0,
            clientX: rect.left + 18,
            clientY: rect.top + rect.height / 2,
          }));
          row7.dispatchEvent(new PointerEvent('pointerup', {
            bubbles: true,
            cancelable: true,
            button: 0,
            clientX: rect.left + 18,
            clientY: rect.top + rect.height / 2,
          }));
          return true;
        `,
        {},
        10_000,
      );

      await app.waitFor(
        `return !!document.querySelector('.se-row.active-line[data-line="7"]');`,
        {},
        10_000,
      );

      // Open Mnemonic Picker via platform default shortcut (Alt+F3 on macOS, Ctrl+F11 on Win/Linux)
      await app.evalAsync(
        `
          const surface = document.querySelector('[data-dc-editor-surface="true"]');
          if (surface) surface.focus();
          const target = surface || window;
          target.dispatchEvent(new KeyboardEvent('keydown', {
            key: args.isMac ? 'F3' : 'F11',
            code: args.isMac ? 'F3' : 'F11',
            altKey: args.isMac,
            ctrlKey: !args.isMac,
            bubbles: true,
            cancelable: true,
          }));
        `,
        { isMac },
      );

      await app.waitFor(
        `return !!document.querySelector('[data-testid="dc-mnemonic-picker"]');`,
        {},
        10_000,
      );

      // Press '1' inside the picker -> assigns mnemonic '1' to alpha.ts:7 and closes picker
      await app.evalAsync(
        `
          const picker = document.querySelector('[data-testid="dc-mnemonic-picker"]');
          picker?.dispatchEvent(new KeyboardEvent('keydown', {
            key: '1',
            code: 'Digit1',
            bubbles: true,
            cancelable: true,
          }));
        `,
      );

      await app.waitFor(
        `
          const picker = document.querySelector('[data-testid="dc-mnemonic-picker"]');
          const badge = document.querySelector('.se-row[data-line="7"] [data-testid="editor-gutter-bookmark"][data-mnemonic="1"]');
          return !picker && !!badge && (badge.textContent || '').trim() === '1';
        `,
        {},
        10_000,
      );

      // Verify bookmarks.json persisted atomically on disk
      const bookmarksJsonPath = path.join(sharedConfigDir, 'bookmarks.json');
      expect(fs.existsSync(bookmarksJsonPath)).toBe(true);
      const savedData = JSON.parse(fs.readFileSync(bookmarksJsonPath, 'utf8')) as {
        bookmarks: { filePath: string; line: number; mnemonic?: string }[];
      };
      expect(
        savedData.bookmarks.some(
          (b) => b.filePath.endsWith('alpha.ts') && b.line === 7 && b.mnemonic === '1',
        ),
      ).toBe(true);

      // Switch to beta.ts and confirm alpha.ts is no longer active
      await openExplorerFile(app, 'beta.ts');
      const betaBadges = await app.evalAsync<number>(
        `return document.querySelectorAll('[data-testid="editor-gutter-bookmark"][data-mnemonic="1"]').length;`,
      );
      expect(betaBadges).toBe(0);

      // Press Ctrl+1 -> jumps immediately back to alpha.ts line 7!
      await app.evalAsync(
        `
          const surface = document.querySelector('[data-dc-editor-surface="true"]');
          if (surface) surface.focus();
          (surface || window).dispatchEvent(new KeyboardEvent('keydown', {
            key: '1',
            code: 'Digit1',
            ctrlKey: true,
            bubbles: true,
            cancelable: true,
          }));
        `,
      );

      await app.waitFor(
        `
          const activeTab = document.querySelector('.se-tab.active');
          const row7Active = document.querySelector('.se-row.active-line[data-line="7"]');
          const badge = document.querySelector('.se-row[data-line="7"] [data-testid="editor-gutter-bookmark"][data-mnemonic="1"]');
          return !!activeTab && (activeTab.textContent || '').includes('alpha.ts') && !!row7Active && !!badge;
        `,
        {},
        15_000,
      );

      // Open Bookmarks Overview via shortcut (Cmd+F3 on macOS, Alt+Shift+F11 on Win/Linux)
      await app.evalAsync(
        `
          window.dispatchEvent(new KeyboardEvent('keydown', {
            key: args.isMac ? 'F3' : 'F11',
            code: args.isMac ? 'F3' : 'F11',
            metaKey: args.isMac,
            altKey: !args.isMac,
            shiftKey: !args.isMac,
            bubbles: true,
            cancelable: true,
          }));
        `,
        { isMac },
      );

      await app.waitFor(
        `
          const overview = document.querySelector('[data-testid="dc-bookmarks-overview"]');
          if (!overview) return false;
          const text = overview.textContent || '';
          return text.includes('alpha.ts:7') && text.includes('1');
        `,
        {},
        10_000,
      );

      // Close Bookmarks Overview via its modal close button so we can test live dynamic bookmark line-tracking (Design 040)
      await app.evalAsync(
        `
          const overview = document.querySelector('[data-testid="dc-bookmarks-overview"]');
          const dialog = overview?.closest('dialog');
          const closeBtn = dialog?.querySelector('.dc-modal-close, button[aria-label="Close"], button[aria-label="Schließen"]');
          if (closeBtn instanceof HTMLElement) {
            closeBtn.click();
          } else if (dialog) {
            dialog.dispatchEvent(new Event('cancel', { cancelable: true }));
          }
        `,
      );
      await app.waitFor(
        `return !document.querySelector('[data-testid="dc-bookmarks-overview"]');`,
        {},
        10_000,
      );

      // Move caret to line 1 in alpha.ts and insert 2 newlines ABOVE mnemonic '1' (line 7 -> line 9).
      // In a low window (hosted macOS runners: 675 px) the jump to line 7 has scrolled line 1 out.
      await app.waitFor(
        `
          const row1 = document.querySelector('.se-row[data-line="1"] .se-code-line');
          if (!row1) {
            document.querySelector('.se-row')?.dispatchEvent(
              new WheelEvent('wheel', { deltaY: -240, bubbles: true, cancelable: true }),
            );
            return false;
          }
          const rect = row1.getBoundingClientRect();
          row1.dispatchEvent(new PointerEvent('pointerdown', {
            bubbles: true,
            cancelable: true,
            button: 0,
            clientX: rect.left + 2,
            clientY: rect.top + rect.height / 2,
          }));
          row1.dispatchEvent(new PointerEvent('pointerup', {
            bubbles: true,
            cancelable: true,
            button: 0,
            clientX: rect.left + 2,
            clientY: rect.top + rect.height / 2,
          }));
          return true;
        `,
        {},
        10_000,
      );
      await app.waitFor(
        `return !!document.querySelector('.se-row.active-line[data-line="1"]');`,
        {},
        10_000,
      );

      // Press Enter twice on the editor IME textarea -> gutter badge '1' must shift live to line 9 without saving!
      for (let i = 0; i < 2; i += 1) {
        await app.evalAsync(
          `
            const target = document.querySelector('dc-super-editor textarea.se-ime-capture')
              || document.querySelector('[data-dc-editor-surface="true"]');
            if (target instanceof HTMLElement) target.focus();
            (target || window).dispatchEvent(new KeyboardEvent('keydown', {
              key: 'Enter',
              code: 'Enter',
              bubbles: true,
              cancelable: true,
            }));
          `,
        );
      }

      await app.waitFor(
        `
          const oldBadge = document.querySelector('.se-row[data-line="7"] [data-testid="editor-gutter-bookmark"][data-mnemonic="1"]');
          const shiftedBadge = document.querySelector('.se-row[data-line="9"] [data-testid="editor-gutter-bookmark"][data-mnemonic="1"]');
          return !oldBadge && !!shiftedBadge;
        `,
        {},
        10_000,
      );

      // Zero disk writes while typing: bookmarks.json still holds line 7 before save.
      const beforeSaveData = JSON.parse(fs.readFileSync(bookmarksJsonPath, 'utf8')) as {
        bookmarks: { filePath: string; line: number; mnemonic?: string }[];
      };
      expect(
        beforeSaveData.bookmarks.some(
          (b) => b.filePath.endsWith('alpha.ts') && b.line === 7 && b.mnemonic === '1',
        ),
      ).toBe(true);

      // Undo twice -> gutter badge '1' returns cleanly to line 7!
      for (let i = 0; i < 2; i += 1) {
        await app.evalAsync(
          `
            const target = document.querySelector('dc-super-editor textarea.se-ime-capture')
              || document.querySelector('[data-dc-editor-surface="true"]');
            if (target instanceof HTMLElement) target.focus();
            (target || window).dispatchEvent(new KeyboardEvent('keydown', {
              key: 'z',
              code: 'KeyZ',
              metaKey: args.isMac,
              ctrlKey: !args.isMac,
              bubbles: true,
              cancelable: true,
            }));
          `,
          { isMac },
        );
      }
      await app.waitFor(
        `
          const restoredBadge = document.querySelector('.se-row[data-line="7"] [data-testid="editor-gutter-bookmark"][data-mnemonic="1"]');
          return !!restoredBadge;
        `,
        {},
        10_000,
      );

      // Insert 2 newlines again (line 7 -> line 9) and SAVE (Cmd+S / Ctrl+S) -> persists line 9!
      for (let i = 0; i < 2; i += 1) {
        await app.evalAsync(
          `
            const target = document.querySelector('dc-super-editor textarea.se-ime-capture')
              || document.querySelector('[data-dc-editor-surface="true"]');
            if (target instanceof HTMLElement) target.focus();
            (target || window).dispatchEvent(new KeyboardEvent('keydown', {
              key: 'Enter',
              code: 'Enter',
              bubbles: true,
              cancelable: true,
            }));
          `,
        );
      }
      await app.waitFor(
        `return !!document.querySelector('.se-row[data-line="9"] [data-testid="editor-gutter-bookmark"][data-mnemonic="1"]');`,
        {},
        10_000,
      );

      await app.evalAsync(
        `
          const target = document.querySelector('dc-super-editor textarea.se-ime-capture')
            || document.querySelector('[data-dc-editor-surface="true"]');
          if (target instanceof HTMLElement) target.focus();
          (target || window).dispatchEvent(new KeyboardEvent('keydown', {
            key: 's',
            code: 'KeyS',
            metaKey: args.isMac,
            ctrlKey: !args.isMac,
            bubbles: true,
            cancelable: true,
          }));
        `,
        { isMac },
      );

      // Wait until bookmarks.json reflects the saved shifted line 9 on disk.
      await expect
        .poll(
          () => {
            const persisted = JSON.parse(fs.readFileSync(bookmarksJsonPath, 'utf8')) as {
              bookmarks: { filePath: string; line: number; mnemonic?: string }[];
            };
            return persisted.bookmarks.some(
              (b) => b.filePath.endsWith('alpha.ts') && b.line === 9 && b.mnemonic === '1',
            );
          },
          { timeout: 10_000 },
        )
        .toBe(true);

      // Close session 1 before testing cold restart persistence
      await app.close();
      app = null;

      // --- Session 2: Relaunch binary against same configDir & verify reload persistence ---
      app = await launchDesktopApp({
        workspaceRoot: fixture.rootDir,
        configDir: sharedConfigDir,
      });

      // Open beta.ts first so alpha.ts is not the active tab
      await openExplorerFile(app, 'beta.ts');

      // Press Ctrl+1 -> must load persisted shifted bookmark from bookmarks.json and jump to alpha.ts:9
      await app.evalAsync(
        `
          const surface = document.querySelector('[data-dc-editor-surface="true"]');
          if (surface) surface.focus();
          (surface || window).dispatchEvent(new KeyboardEvent('keydown', {
            key: '1',
            code: 'Digit1',
            ctrlKey: true,
            bubbles: true,
            cancelable: true,
          }));
        `,
      );

      await app.waitFor(
        `
          const activeTab = document.querySelector('.se-tab.active');
          const row9Active = document.querySelector('.se-row.active-line[data-line="9"]');
          const badge = document.querySelector('.se-row[data-line="9"] [data-testid="editor-gutter-bookmark"][data-mnemonic="1"]');
          return !!activeTab && (activeTab.textContent || '').includes('alpha.ts') && !!row9Active && !!badge;
        `,
        {},
        15_000,
      );
    } finally {
      await app?.close();
      fixture.cleanup();
      removeDirBestEffort(sharedConfigDir);
    }
  });
});
