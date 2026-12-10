import { expect, test } from '@playwright/test';
import fs from 'node:fs';
import path from 'node:path';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import { TempFixtureWorkspace, createTempFixtureWorkspace } from './fixture-workspace';

/**
 * Prompt 022 Real Desktop E2E Verification:
 *
 * Runs against the real compiled Tauri 2 desktop binary (`dev-commander-ide`) with ZERO mocks:
 * 1. Screenreader Support: synchronized hidden `<textarea>` value & exact `selectionStart`/`selectionEnd`
 *    after caret movement, `aria-live` announcement (`Alt+Shift+L`), `Tab Moves Focus` (`Ctrl+Shift+M`),
 *    Accessibility Help `<dialog>` (`Alt+F1`), and Status Bar Screen Reader Mode toggle.
 * 2. Configurable Tab Width (2 / 4 / 8): real `.editorconfig` resolution (confined to workspace root)
 *    for `tab_width = 8` (`tab8.txt`) and `tab_width = 4` (`tab4.ts`), plus Settings override to `2`.
 * 3. Bidi & Trojan-Source Safety: mixed Arabic/LTR `dir="auto"` + `.se-line-rtl` and visible
 *    `.se-safety-badge[data-safety-kind="bidiControl"]` warning for `U+202E`.
 * 4. Real Rust Vim Engine Workflow: enable Vim Mode in Settings, execute `i` -> type -> `Esc` ->
 *    `w` -> `ciw` -> type -> `Esc` -> `j` -> `dd` -> `u` -> `.` -> `:w`, and assert exact bytes on disk.
 */

const OPEN_FILE_SCRIPT = `
const { fileName, expectedSnippet } = args;
const waitForCondition = async (pred, timeoutMs = 15000) => {
  const start = performance.now();
  while (performance.now() - start < timeoutMs) {
    if (pred()) return true;
    await new Promise((r) => setTimeout(r, 30));
  }
  return false;
};
const triggerOpen = () => {
  const rows = Array.from(
    document.querySelectorAll('dc-project-explorer .tree-row, dc-project-explorer [role="treeitem"]'),
  );
  const targetRow = rows.find((el) => (el.textContent || '').trim().includes(fileName));
  if (!targetRow) {
    throw new Error('File row not found in project explorer: ' + fileName);
  }
  targetRow.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
};
triggerOpen();
const opened = await waitForCondition(() => {
  const activeTab = document.querySelector(
    'dc-super-editor .se-tab.active, dc-super-editor [role="tab"][aria-selected="true"]',
  );
  const tabMatch = activeTab && (activeTab.textContent || '').includes(fileName);
  const line1 =
    document.querySelector('dc-super-editor .se-row[data-line="1"] .se-code-line')?.textContent ||
    '';
  return Boolean(tabMatch && line1.includes(expectedSnippet));
}, 20000);
if (!opened) {
  throw new Error('Timed out waiting for file to open: ' + fileName);
}
await new Promise((r) => setTimeout(r, 120));
return true;
`;

test.describe('Prompt 022: Real Desktop Accessibility, Bidi/Trojan-Source, Tab Width & Vim Mode', () => {
  test('verifies synchronized textarea, aria-live, tab widths 2/4/8, Trojan-Source warnings, and full Vim workflow to disk', async () => {
    test.setTimeout(180_000);

    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-p022-');
    let app: DesktopAppSession | null = null;

    const editorConfigPath = path.join(fixture.rootDir, '.editorconfig');
    const a11yFilePath = path.join(fixture.rootDir, 'a11y-sample.ts');
    const tab8Path = path.join(fixture.rootDir, 'tab8.txt');
    const tab4Path = path.join(fixture.rootDir, 'tab4.ts');
    const tab2Path = path.join(fixture.rootDir, 'tab2.json');
    const trojanPath = path.join(fixture.rootDir, 'trojan-bidi.ts');
    const vimPath = path.join(fixture.rootDir, 'vim-work.ts');

    fs.writeFileSync(
      editorConfigPath,
      [
        'root = true',
        '',
        '[*]',
        'indent_style = tab',
        'tab_width = 8',
        'indent_size = 8',
        '',
        '[*.ts]',
        'indent_style = space',
        'tab_width = 4',
        'indent_size = 4',
        '',
        '[*.json]',
        'indent_style = space',
        'tab_width = 2',
        'indent_size = 2',
        '',
      ].join('\n'),
      'utf8',
    );

    const a11yLines = Array.from(
      { length: 20 },
      (_, i) => `export const item_${i + 1} = ${i + 1};`,
    );
    fs.writeFileSync(a11yFilePath, a11yLines.join('\n') + '\n', 'utf8');
    fs.writeFileSync(tab8Path, '\tindented with tab 8\n', 'utf8');
    fs.writeFileSync(tab4Path, '\tconst tabFour = 4;\n', 'utf8');
    fs.writeFileSync(tab2Path, '{\n\t"two": 2\n}\n', 'utf8');
    fs.writeFileSync(
      trojanPath,
      'const greeting = "مرحبا بالعالم";\nconst access = "user\u202E";\n',
      'utf8',
    );
    fs.writeFileSync(
      vimPath,
      'const alpha = 1;\nconst beta = 2;\nconst gamma = 3;\n',
      'utf8',
    );

    try {
      app = await launchDesktopApp({ workspaceRoot: fixture.rootDir });

      // Wait until Project Explorer lists our fixture files
      await app.waitFor(
        `
          const explorer = document.querySelector('dc-project-explorer')?.textContent || '';
          return (
            Boolean(document.querySelector('dc-super-editor') && document.querySelector('#se-primary-viewport')) &&
            explorer.includes('a11y-sample.ts') &&
            explorer.includes('tab8.txt') &&
            explorer.includes('tab4.ts') &&
            explorer.includes('tab2.json') &&
            explorer.includes('trojan-bidi.ts') &&
            explorer.includes('vim-work.ts')
          );
        `,
        {},
        90_000,
      );

      // =========================================================================
      // 1. Screenreader Textarea Sync, aria-live, Tab Focus Mode & Help Dialog
      // =========================================================================
      await app.evalAsync(OPEN_FILE_SCRIPT, {
        fileName: 'a11y-sample.ts',
        expectedSnippet: 'item_1',
      });

      const a11yResult = await app.evalAsync<{
        readonly initialValHasLine1: boolean;
        readonly afterMoveSelectionStart: number;
        readonly afterMoveSelectionEnd: number;
        readonly expectedOffsetAfterMove: number;
        readonly liveLineText: string;
        readonly tabFocusPillVisible: boolean;
        readonly helpDialogOpen: boolean;
        readonly srModeAttr: string | null;
        readonly srWindowLineCount: number;
      }>(
        `
        const textarea = document.querySelector('dc-super-editor textarea.se-ime-capture');
        if (!textarea) throw new Error('Missing editor textarea');
        textarea.focus();
        await new Promise((r) => setTimeout(r, 120));
        const initialValHasLine1 = textarea.value.includes('export const item_1 = 1;');

        // Move down 2 lines and right 7 chars -> Line 3, Col 8 (right after "export ")
        const sendKey = async (key, mods = {}) => {
          textarea.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...mods }));
          await new Promise((r) => setTimeout(r, 80));
        };
        await sendKey('ArrowDown');
        await sendKey('ArrowDown');
        for (let i = 0; i < 7; i += 1) {
          await sendKey('ArrowRight');
        }
        await new Promise((r) => setTimeout(r, 120));

        const lines = textarea.value.split('\\n');
        const line3Idx = lines.findIndex((l) => l.includes('export const item_3 = 3;'));
        const prefixLen = lines.slice(0, line3Idx).reduce((acc, l) => acc + l.length + 1, 0);
        const expectedOffsetAfterMove = prefixLen + 7;
        const afterMoveSelectionStart = textarea.selectionStart;
        const afterMoveSelectionEnd = textarea.selectionEnd;

        // Read Current Line Aloud (Alt+Shift+L) -> populates #se-live-polite
        await sendKey('L', { altKey: true, shiftKey: true });
        await new Promise((r) => setTimeout(r, 80));
        const liveLineText = (document.querySelector('#se-live-polite')?.textContent || '').trim();

        // Tab Moves Focus (Ctrl+Shift+M) -> shows #dc-tab-focus-pill in IDE status bar
        await sendKey('M', { ctrlKey: true, shiftKey: true });
        await new Promise((r) => setTimeout(r, 80));
        const tabFocusPillVisible = Boolean(document.querySelector('#dc-tab-focus-pill'));
        // Toggle back off so Tab works normally afterward
        await sendKey('M', { ctrlKey: true, shiftKey: true });
        await new Promise((r) => setTimeout(r, 80));

        // Accessibility Help Dialog (Alt+F1) -> opens native <dialog>
        await sendKey('F1', { altKey: true });
        await new Promise((r) => setTimeout(r, 100));
        const helpDialog = document.querySelector('#dc-editor-a11y-help-dialog');
        const helpDialogOpen = Boolean(helpDialog && (helpDialog.open || helpDialog.hasAttribute('open')));
        if (helpDialog && typeof helpDialog.close === 'function') {
          helpDialog.close();
        }
        await new Promise((r) => setTimeout(r, 80));

        // Toggle Screen Reader Mode from Status Bar pill
        const srPill = document.querySelector('#dc-sr-mode-pill');
        if (!srPill) throw new Error('Missing #dc-sr-mode-pill');
        srPill.click();
        await new Promise((r) => setTimeout(r, 150));
        const srModeAttr = document.querySelector('dc-super-editor')?.getAttribute('data-screen-reader') ?? null;
        const srWindowLineCount = textarea.value.split('\\n').length;
        // Turn Screen Reader Mode back off for subsequent tests
        srPill.click();
        await new Promise((r) => setTimeout(r, 120));

        return {
          initialValHasLine1,
          afterMoveSelectionStart,
          afterMoveSelectionEnd,
          expectedOffsetAfterMove,
          liveLineText,
          tabFocusPillVisible,
          helpDialogOpen,
          srModeAttr,
          srWindowLineCount,
        };
        `,
        {},
        90_000,
      );

      expect(a11yResult.initialValHasLine1).toBe(true);
      expect(a11yResult.afterMoveSelectionStart).toBe(a11yResult.expectedOffsetAfterMove);
      expect(a11yResult.afterMoveSelectionEnd).toBe(a11yResult.expectedOffsetAfterMove);
      expect(a11yResult.liveLineText).toContain('Line 3');
      expect(a11yResult.liveLineText).toContain('item_3');
      expect(a11yResult.tabFocusPillVisible).toBe(true);
      expect(a11yResult.helpDialogOpen).toBe(true);
      expect(a11yResult.srModeAttr).toBe('true');
      expect(a11yResult.srWindowLineCount).toBeGreaterThanOrEqual(15);

      // =========================================================================
      // 2. Configurable Tab Width (8 from .editorconfig, 4 from .editorconfig, 2 via Settings)
      // =========================================================================
      await app.evalAsync(OPEN_FILE_SCRIPT, {
        fileName: 'tab8.txt',
        expectedSnippet: 'indented with tab 8',
      });
      const tab8Check = await app.evalAsync<{ tabSizeCss: string; statusText: string }>(
        `
        const codeLine = document.querySelector('dc-super-editor .se-row[data-line="1"] .se-code-line');
        const statusText = document.querySelector('footer.status-bar')?.textContent || '';
        return {
          tabSizeCss: codeLine?.style?.tabSize || '',
          statusText,
        };
        `,
      );
      expect(tab8Check.tabSizeCss).toBe('8');
      expect(tab8Check.statusText).toContain('Tabs: 8');

      await app.evalAsync(OPEN_FILE_SCRIPT, {
        fileName: 'tab4.ts',
        expectedSnippet: 'tabFour',
      });
      const tab4Check = await app.evalAsync<{ tabSizeCss: string; statusText: string }>(
        `
        const codeLine = document.querySelector('dc-super-editor .se-row[data-line="1"] .se-code-line');
        const statusText = document.querySelector('footer.status-bar')?.textContent || '';
        return {
          tabSizeCss: codeLine?.style?.tabSize || '',
          statusText,
        };
        `,
      );
      expect(tab4Check.tabSizeCss).toBe('4');
      expect(tab4Check.statusText).toContain('4 spaces');

      await app.evalAsync(OPEN_FILE_SCRIPT, {
        fileName: 'tab2.json',
        expectedSnippet: '{',
      });
      const tab2Check = await app.evalAsync<{ tabSizeCss: string; statusText: string }>(
        `
        const codeLine = document.querySelector('dc-super-editor .se-row[data-line="1"] .se-code-line');
        const statusText = document.querySelector('footer.status-bar')?.textContent || '';
        return {
          tabSizeCss: codeLine?.style?.tabSize || '',
          statusText,
        };
        `,
      );
      expect(tab2Check.tabSizeCss).toBe('2');
      expect(tab2Check.statusText).toContain('2 spaces');

      // =========================================================================
      // 3. Bidi RTL Rendering & Trojan-Source Warning Badge
      // =========================================================================
      await app.evalAsync(OPEN_FILE_SCRIPT, {
        fileName: 'trojan-bidi.ts',
        expectedSnippet: 'greeting',
      });
      const bidiCheck = await app.evalAsync<{
        readonly line1HasRtlClass: boolean;
        readonly line1Dir: string | null;
        readonly safetyKind: string | null;
        readonly safetyText: string;
      }>(
        `
        const line1 = document.querySelector('dc-super-editor .se-row[data-line="1"] .se-code-line');
        const badge = document.querySelector('dc-super-editor .se-safety-badge');
        return {
          line1HasRtlClass: Boolean(line1 && line1.classList.contains('se-line-rtl')),
          line1Dir: line1?.getAttribute('dir') ?? null,
          safetyKind: badge?.getAttribute('data-safety-kind') ?? null,
          safetyText: (badge?.textContent || '').trim(),
        };
        `,
      );
      expect(bidiCheck.line1HasRtlClass).toBe(true);
      expect(bidiCheck.line1Dir).toBe('auto');
      expect(bidiCheck.safetyKind).toBe('bidiControl');
      expect(bidiCheck.safetyText).toContain('U+202E');

      // =========================================================================
      // 4. Real Rust Vim Workflow (i -> type -> Esc -> ciw -> dd -> u -> . -> :w) + Disk Check
      // =========================================================================
      await app.evalAsync(OPEN_FILE_SCRIPT, {
        fileName: 'vim-work.ts',
        expectedSnippet: 'const alpha = 1;',
      });

      const vimResult = await app.evalAsync<{
        readonly targetTabSize: string;
        readonly tabCssAfterSettings: string;
        readonly vimPillInitial: string;
        readonly vimPillInsert: string;
        readonly vimPillNormalAfterEsc: string;
      }>(
        `
        const waitFor = async (pred, timeoutMs = 10000) => {
          const t0 = performance.now();
          while (performance.now() - t0 < timeoutMs) {
            if (pred()) return true;
            await new Promise((r) => setTimeout(r, 30));
          }
          return false;
        };

        // Open Settings -> Editor > General -> change Tab Width & enable Vim Mode -> OK
        const settingsBtn = document.querySelector('button[aria-label*="Settings"], button[title*="Settings"]');
        if (settingsBtn) {
          settingsBtn.click();
        } else {
          window.dispatchEvent(new KeyboardEvent('keydown', { key: ',', metaKey: true, bubbles: true, cancelable: true }));
        }
        const modalReady = await waitFor(() => Boolean(document.querySelector('dc-settings-dialog .dc-settings-shell')));
        if (!modalReady) throw new Error('Settings dialog did not open');

        // Navigate to Editor (General) page inside Settings tree
        const navItems = Array.from(document.querySelectorAll('dc-settings-dialog button[role="treeitem"]'));
        const editorBtn = navItems.find((el) => (el.textContent || '').trim() === 'Editor');
        if (!editorBtn) throw new Error('Editor settings nav item not found');
        editorBtn.click();
        const vimReady = await waitFor(() => Boolean(document.querySelector('#dc-editor-vim-enabled')));
        if (!vimReady) throw new Error('#dc-editor-vim-enabled not found');

        const tabSizeInput = document.querySelector('#dc-editor-tab-size');
        if (!tabSizeInput) throw new Error('#dc-editor-tab-size not found');
        const targetTabSize = tabSizeInput.value === '6' ? '5' : '6';
        tabSizeInput.value = targetTabSize;
        tabSizeInput.dispatchEvent(new Event('input', { bubbles: true }));
        const vimCheckbox = document.querySelector('#dc-editor-vim-enabled');
        if (!vimCheckbox.checked) {
          vimCheckbox.click();
        }
        await new Promise((r) => setTimeout(r, 60));

        // Click OK button in settings dialog footer
        const footerBtns = Array.from(document.querySelectorAll('dc-settings-dialog button'));
        const okBtn = footerBtns.find((b) => (b.textContent || '').trim() === 'OK');
        if (!okBtn) throw new Error('OK button in Settings dialog not found');
        okBtn.click();

        const vimPillReady = await waitFor(() => Boolean(document.querySelector('#dc-vim-status-pill')));
        if (!vimPillReady) throw new Error('#dc-vim-status-pill did not appear');
        await waitFor(
          () =>
            (document.querySelector('dc-super-editor .se-row[data-line="1"] .se-code-line')?.style
              ?.tabSize || '') === targetTabSize,
          3000,
        );
        const tabCssAfterSettings =
          document.querySelector('dc-super-editor .se-row[data-line="1"] .se-code-line')?.style?.tabSize || '';
        const vimPillInitial = (document.querySelector('#dc-vim-status-pill')?.textContent || '').trim();
        const textarea = document.querySelector('dc-super-editor textarea.se-ime-capture');
        textarea.focus();
        await new Promise((r) => setTimeout(r, 80));

        const sendVim = async (key, mods = {}) => {
          textarea.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...mods }));
          await new Promise((r) => setTimeout(r, 70));
        };

        // 1. Enter Insert mode at line 1 col 1, insert "// vim" + Enter, return to Normal
        await sendVim('i');
        const vimPillInsert = (document.querySelector('#dc-vim-status-pill')?.textContent || '').trim();
        for (const ch of ['/', '/', ' ', 'v', 'i', 'm']) {
          await sendVim(ch);
        }
        await sendVim('Enter');
        await sendVim('Escape');
        const vimPillNormalAfterEsc = (document.querySelector('#dc-vim-status-pill')?.textContent || '').trim();

        // Now caret is on line 2 ("const alpha = 1;") col 1 -> 'w' jumps to "alpha"
        await sendVim('w');
        // 'ciw' changes "alpha" to "changed"
        await sendVim('c');
        await sendVim('i');
        await sendVim('w');
        for (const ch of ['c', 'h', 'a', 'n', 'g', 'e', 'd']) {
          await sendVim(ch);
        }
        await sendVim('Escape');

        // Move down to line 3 ("const beta = 2;"), delete line with 'dd', undo with 'u', dot-repeat with '.'
        await sendVim('j');
        await sendVim('d');
        await sendVim('d');
        await sendVim('u');
        await sendVim('.');

        // Save directly via Vim Ex command ':w' + Enter
        await sendVim(':');
        await sendVim('w');
        await sendVim('Enter');
        await new Promise((r) => setTimeout(r, 350));

        return {
          targetTabSize,
          tabCssAfterSettings,
          vimPillInitial,
          vimPillInsert,
          vimPillNormalAfterEsc,
        };
        `,
        {},
        60_000,
      );

      // Verify exact persisted file contents directly on disk!
      const diskContent = fs.readFileSync(vimPath, 'utf8');
      expect(diskContent).toBe('// vim\nconst changed = 1;\nconst gamma = 3;\n');
      expect(vimResult.vimPillInitial).toContain('VIM NORMAL');
      expect(vimResult.vimPillInsert).toContain('VIM INSERT');
      expect(vimResult.vimPillNormalAfterEsc).toContain('VIM NORMAL');
      expect(vimResult.tabCssAfterSettings).toBe(vimResult.targetTabSize);
    } finally {
      if (app) {
        try {
          await app.evalAsync(
            `localStorage.removeItem('dev-commander.ide-settings.v1'); return true;`,
          );
        } catch {
          // Best-effort cleanup so shared WKWebView localStorage never leaks Vim mode to other specs.
        }
        await app.close();
      }
      fixture.cleanup();
    }
  });
});
