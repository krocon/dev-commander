/**
 * Real Tauri 2 Desktop E2E — IntelliJ/WebStorm Search Selection Prefill
 *
 * Verifies against the compiled `dev-commander-ide` binary in an isolated temp workspace:
 * 1. Opening a workspace file, selecting the word `document` in the Rust-backed Super-Editor, and
 *    triggering Find in Files (`Shift+Cmd+F` on macOS / `Ctrl+Shift+F` on Win/Linux) prefills
 *    `Search in project...` with `document`, focuses & selects the input, and streams real matches.
 * 2. Moving the caret without a selection and re-triggering Find in Files keeps `document` intact
 *    (does NOT overwrite with the whole current line).
 * 3. Selecting another token (`renderTarget`) and pressing In-File Find (`Cmd+F` / `Ctrl+F`)
 *    prefills `.se-find-input` with `renderTarget` and focuses & selects it.
 */

import { expect, test } from '@playwright/test';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import { createTempFixtureWorkspace, removeDirBestEffort } from './fixture-workspace';

test.describe('Real Desktop E2E: Search Selection Prefill', () => {
  test('prefills Find in Files and In-File Find with selected text and preserves query when no text is selected', async () => {
    test.setTimeout(120_000);

    const fixture = createTempFixtureWorkspace('dc-e2e-search-prefill-');
    const sharedConfigDir = fs.mkdtempSync(path.join(os.tmpdir(), 'dc-e2e-sp-cfg-'));

    fs.writeFileSync(
      path.join(fixture.rootDir, 'alpha.ts'),
      [
        'export const title = document.title;',
        'export const renderTarget = "#workbench-root";',
        'export const untouchedLine = "do-not-copy-whole-line";',
      ].join('\n') + '\n',
      'utf8',
    );
    fs.writeFileSync(
      path.join(fixture.rootDir, 'beta.ts'),
      'export function readDoc(): string { return document.URL; }\n',
      'utf8',
    );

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
      app = await launchDesktopApp({
        workspaceRoot: fixture.rootDir,
        configDir: sharedConfigDir,
      });

      await openExplorerFile(app, 'alpha.ts');

      // Double-click the token "document" on line 1 via real pointer events to select it in Rust ed-core
      const selectedWord = await app.evalAsync<string>(
        `
          const row1 = document.querySelector('.se-row[data-line="1"]');
          if (!row1) return '';
          const spans = Array.from(row1.querySelectorAll('.se-wrap-row span'));
          const docSpan = spans.find((s) => (s.textContent || '').includes('document'));
          if (!docSpan) return '';
          const rect = docSpan.getBoundingClientRect();
          const cx = rect.left + Math.max(4, rect.width / 2);
          const cy = rect.top + rect.height / 2;
          for (const detail of [1, 2]) {
            docSpan.dispatchEvent(new PointerEvent('pointerdown', {
              bubbles: true,
              cancelable: true,
              button: 0,
              detail,
              clientX: cx,
              clientY: cy,
            }));
            docSpan.dispatchEvent(new PointerEvent('pointerup', {
              bubbles: true,
              cancelable: true,
              button: 0,
              detail,
              clientX: cx,
              clientY: cy,
            }));
          }
          return (docSpan.textContent || '').trim();
        `,
      );
      expect(selectedWord).toContain('document');

      // Wait until the editor renders the selection rect for the selected word
      await app.waitFor(
        `return document.querySelectorAll('.se-row[data-line="1"] .se-sel-rect').length > 0;`,
        {},
        10_000,
      );

      // Trigger Find in Files via platform shortcut (Shift+Cmd+F on macOS, Ctrl+Shift+F on Win/Linux)
      await app.evalAsync(
        `
          const surface = document.querySelector('[data-dc-editor-surface="true"]');
          if (surface) surface.focus();
          (surface || window).dispatchEvent(new KeyboardEvent('keydown', {
            key: 'F',
            code: 'KeyF',
            shiftKey: true,
            metaKey: args.isMac,
            ctrlKey: !args.isMac,
            bubbles: true,
            cancelable: true,
          }));
        `,
        { isMac },
      );

      // Verify Find in Files opens with "document" prefilled, focused, selected, and matches found
      await app.waitFor(
        `
          const input = document.querySelector('dc-find-in-files input[aria-label="Search query"]');
          if (!input) return false;
          return input.value === 'document' &&
            document.activeElement === input &&
            input.selectionStart === 0 &&
            input.selectionEnd === 'document'.length;
        `,
        {},
        15_000,
      );

      await app.waitFor(
        `
          const status = document.querySelector('dc-find-in-files .dc-status-strip')?.textContent || '';
          return status.includes('2 match(es)') || status.includes('2 file(s)');
        `,
        {},
        15_000,
      );

      // Collapse selection by single-clicking line 3 ("untouchedLine"), then trigger Find in Files again:
      // query MUST remain "document" (must NOT be overwritten with line 3!)
      await app.evalAsync(
        `
          const row3 = document.querySelector('.se-row[data-line="3"] .se-code-line');
          if (!row3) return;
          const rect = row3.getBoundingClientRect();
          row3.dispatchEvent(new PointerEvent('pointerdown', {
            bubbles: true,
            cancelable: true,
            button: 0,
            detail: 1,
            clientX: rect.left + 12,
            clientY: rect.top + rect.height / 2,
          }));
          row3.dispatchEvent(new PointerEvent('pointerup', {
            bubbles: true,
            cancelable: true,
            button: 0,
            detail: 1,
            clientX: rect.left + 12,
            clientY: rect.top + rect.height / 2,
          }));
        `,
      );

      await app.waitFor(
        `return !!document.querySelector('.se-row.active-line[data-line="3"]') && document.querySelectorAll('.se-sel-rect').length === 0;`,
        {},
        10_000,
      );

      await app.evalAsync(
        `
          const surface = document.querySelector('[data-dc-editor-surface="true"]');
          if (surface) surface.focus();
          (surface || window).dispatchEvent(new KeyboardEvent('keydown', {
            key: 'F',
            code: 'KeyF',
            shiftKey: true,
            metaKey: args.isMac,
            ctrlKey: !args.isMac,
            bubbles: true,
            cancelable: true,
          }));
        `,
        { isMac },
      );

      await app.waitFor(
        `
          const input = document.querySelector('dc-find-in-files input[aria-label="Search query"]');
          return !!input && document.activeElement === input && input.value === 'document';
        `,
        {},
        10_000,
      );

      // Double-click "renderTarget" on line 2 and press Cmd+F / Ctrl+F -> In-File Find prefills "renderTarget"
      await app.evalAsync(
        `
          const row2 = document.querySelector('.se-row[data-line="2"]');
          if (!row2) return;
          const spans = Array.from(row2.querySelectorAll('.se-wrap-row span'));
          const targetSpan = spans.find((s) => (s.textContent || '').includes('renderTarget'));
          if (!targetSpan) return;
          const rect = targetSpan.getBoundingClientRect();
          const cx = rect.left + Math.max(4, rect.width / 2);
          const cy = rect.top + rect.height / 2;
          for (const detail of [1, 2]) {
            targetSpan.dispatchEvent(new PointerEvent('pointerdown', {
              bubbles: true,
              cancelable: true,
              button: 0,
              detail,
              clientX: cx,
              clientY: cy,
            }));
            targetSpan.dispatchEvent(new PointerEvent('pointerup', {
              bubbles: true,
              cancelable: true,
              button: 0,
              detail,
              clientX: cx,
              clientY: cy,
            }));
          }
        `,
      );

      await app.waitFor(
        `return document.querySelectorAll('.se-row[data-line="2"] .se-sel-rect').length > 0;`,
        {},
        10_000,
      );

      await app.evalAsync(
        `
          const surface = document.querySelector('[data-dc-editor-surface="true"]');
          if (surface) surface.focus();
          (surface || window).dispatchEvent(new KeyboardEvent('keydown', {
            key: 'f',
            code: 'KeyF',
            metaKey: args.isMac,
            ctrlKey: !args.isMac,
            bubbles: true,
            cancelable: true,
          }));
        `,
        { isMac },
      );

      await app.waitFor(
        `
          const findInput = document.querySelector('.se-find-input');
          return !!findInput &&
            findInput.value === 'renderTarget' &&
            document.activeElement === findInput &&
            findInput.selectionStart === 0 &&
            findInput.selectionEnd === 'renderTarget'.length;
        `,
        {},
        10_000,
      );
    } finally {
      await app?.close();
      fixture.cleanup();
      removeDirBestEffort(sharedConfigDir);
    }
  });
});
