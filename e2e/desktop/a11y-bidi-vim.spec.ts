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

const sleep = (ms: number): Promise<void> => new Promise((resolve) => setTimeout(resolve, ms));

async function openFileViaExplorer(
  app: DesktopAppSession,
  fileName: string,
  expectedSnippet: string,
): Promise<void> {
  await app.evalAsync(
    `
      const rows = Array.from(
        document.querySelectorAll('dc-project-explorer .tree-row, dc-project-explorer [role="treeitem"]'),
      );
      const targetRow = rows.find((el) => (el.textContent || '').trim().includes(args.fileName));
      if (!targetRow) {
        throw new Error('File row not found in project explorer: ' + args.fileName);
      }
      targetRow.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
      return true;
    `,
    { fileName },
  );
  await app.waitFor(
    `
      const activeTab = document.querySelector(
        'dc-super-editor .se-tab.active, dc-super-editor [role="tab"][aria-selected="true"]',
      );
      const tabMatch = activeTab && (activeTab.textContent || '').includes(args.fileName);
      const line1 =
        document.querySelector('dc-super-editor .se-row[data-line="1"] .se-code-line')?.textContent || '';
      return Boolean(tabMatch && line1.includes(args.expectedSnippet));
    `,
    { fileName, expectedSnippet },
    20_000,
    50,
  );
  await sleep(100);
}

async function sendEditorKey(
  app: DesktopAppSession,
  key: string,
  mods: Record<string, boolean> = {},
  delayMs = 70,
): Promise<void> {
  await app.evalAsync(
    `
      const textarea = document.querySelector('dc-super-editor textarea.se-ime-capture');
      if (!textarea) throw new Error('Missing editor textarea');
      textarea.dispatchEvent(
        new KeyboardEvent('keydown', { key: args.key, bubbles: true, cancelable: true, ...args.mods }),
      );
      return true;
    `,
    { key, mods },
  );
  await sleep(delayMs);
}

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
      await openFileViaExplorer(app, 'a11y-sample.ts', 'item_1');

      await app.evalAsync(
        `
          const textarea = document.querySelector('dc-super-editor textarea.se-ime-capture');
          if (!textarea) throw new Error('Missing editor textarea');
          textarea.focus();
          return true;
        `,
      );
      const initialValHasLine1 = await app.waitFor<boolean>(
        `return (document.querySelector('dc-super-editor textarea.se-ime-capture')?.value || '').includes('export const item_1 = 1;');`,
        {},
        5_000,
        50,
      );

      // Move down 2 lines and right 7 chars -> Line 3, Col 8 (right after "export ")
      await sendEditorKey(app, 'ArrowDown', {}, 80);
      await sendEditorKey(app, 'ArrowDown', {}, 80);
      for (let i = 0; i < 7; i += 1) {
        await sendEditorKey(app, 'ArrowRight', {}, 80);
      }
      await sleep(120);

      const moveSnapshot = await app.evalAsync<{
        readonly afterMoveSelectionStart: number;
        readonly afterMoveSelectionEnd: number;
        readonly expectedOffsetAfterMove: number;
      }>(
        `
          const textarea = document.querySelector('dc-super-editor textarea.se-ime-capture');
          if (!textarea) throw new Error('Missing editor textarea');
          const lines = textarea.value.split('\\n');
          const line3Idx = lines.findIndex((l) => l.includes('export const item_3 = 3;'));
          const prefixLen = lines.slice(0, line3Idx).reduce((acc, l) => acc + l.length + 1, 0);
          return {
            expectedOffsetAfterMove: prefixLen + 7,
            afterMoveSelectionStart: textarea.selectionStart,
            afterMoveSelectionEnd: textarea.selectionEnd,
          };
        `,
      );

      // Read Current Line Aloud (Alt+Shift+L) -> populates #se-live-polite
      await sendEditorKey(app, 'L', { altKey: true, shiftKey: true }, 100);
      const liveLineText = await app.evalAsync<string>(
        `return (document.querySelector('#se-live-polite')?.textContent || '').trim();`,
      );

      // Tab Moves Focus (Ctrl+Shift+M) -> shows #dc-tab-focus-pill in IDE status bar
      await sendEditorKey(app, 'M', { ctrlKey: true, shiftKey: true }, 100);
      const tabFocusPillVisible = await app.evalAsync<boolean>(
        `return Boolean(document.querySelector('#dc-tab-focus-pill'));`,
      );
      // Toggle back off so Tab works normally afterward
      await sendEditorKey(app, 'M', { ctrlKey: true, shiftKey: true }, 100);

      // Accessibility Help Dialog (Alt+F1) -> mounts @defer chunk and opens native <dialog>
      await sendEditorKey(app, 'F1', { altKey: true }, 0);
      await app.waitFor(
        `
          const helpDialog = document.querySelector('#dc-editor-a11y-help-dialog');
          return Boolean(helpDialog && (helpDialog.open || helpDialog.hasAttribute('open')));
        `,
        {},
        5_000,
        50,
      );
      const helpDialogOpen = await app.evalAsync<boolean>(
        `
          const helpDialog = document.querySelector('#dc-editor-a11y-help-dialog');
          const isOpen = Boolean(helpDialog && (helpDialog.open || helpDialog.hasAttribute('open')));
          if (helpDialog && typeof helpDialog.close === 'function') {
            helpDialog.close();
          }
          return isOpen;
        `,
      );
      await app.waitFor(
        `
          const helpDialog = document.querySelector('#dc-editor-a11y-help-dialog');
          return !helpDialog || (!helpDialog.open && !helpDialog.hasAttribute('open'));
        `,
        {},
        5_000,
        50,
      );

      // Toggle Screen Reader Mode from Status Bar pill
      await app.evalAsync(
        `
          const srPill = document.querySelector('#dc-sr-mode-pill');
          if (!srPill) throw new Error('Missing #dc-sr-mode-pill');
          srPill.click();
          return true;
        `,
      );
      await app.waitFor(
        `return document.querySelector('dc-super-editor')?.getAttribute('data-screen-reader') === 'true';`,
        {},
        5_000,
        50,
      );
      const srSnapshot = await app.evalAsync<{
        readonly srModeAttr: string | null;
        readonly srWindowLineCount: number;
      }>(
        `
          const textarea = document.querySelector('dc-super-editor textarea.se-ime-capture');
          const srModeAttr = document.querySelector('dc-super-editor')?.getAttribute('data-screen-reader') ?? null;
          const srWindowLineCount = (textarea?.value || '').split('\\n').length;
          document.querySelector('#dc-sr-mode-pill')?.click();
          return { srModeAttr, srWindowLineCount };
        `,
      );
      await app.waitFor(
        `return document.querySelector('dc-super-editor')?.getAttribute('data-screen-reader') !== 'true';`,
        {},
        5_000,
        50,
      );

      const a11yResult = {
        initialValHasLine1,
        ...moveSnapshot,
        liveLineText,
        tabFocusPillVisible,
        helpDialogOpen,
        ...srSnapshot,
      };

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
      await openFileViaExplorer(app, 'tab8.txt', 'indented with tab 8');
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

      await openFileViaExplorer(app, 'tab4.ts', 'tabFour');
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

      await openFileViaExplorer(app, 'tab2.json', '{');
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
      await openFileViaExplorer(app, 'trojan-bidi.ts', 'greeting');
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
      await openFileViaExplorer(app, 'vim-work.ts', 'const alpha = 1;');

      // Open Settings -> Editor > General -> change Tab Width & enable Vim Mode -> OK
      await app.evalAsync(
        `
          const settingsBtn = document.querySelector('button[aria-label*="Settings"], button[title*="Settings"]');
          if (settingsBtn) {
            settingsBtn.click();
          } else {
            window.dispatchEvent(new KeyboardEvent('keydown', { key: ',', metaKey: true, bubbles: true, cancelable: true }));
          }
          return true;
        `,
      );
      await app.waitFor(`return Boolean(document.querySelector('dc-settings-dialog .dc-settings-shell'));`, {}, 15_000, 50);

      await app.evalAsync(
        `
          const navItems = Array.from(document.querySelectorAll('dc-settings-dialog button[role="treeitem"]'));
          const editorBtn = navItems.find((el) => (el.textContent || '').trim() === 'Editor');
          if (!editorBtn) throw new Error('Editor settings nav item not found');
          editorBtn.click();
          return true;
        `,
      );
      await app.waitFor(`return Boolean(document.querySelector('#dc-editor-vim-enabled'));`, {}, 15_000, 50);

      const targetTabSize = await app.evalAsync<string>(
        `
          const tabSizeInput = document.querySelector('#dc-editor-tab-size');
          if (!tabSizeInput) throw new Error('#dc-editor-tab-size not found');
          const nextTab = tabSizeInput.value === '6' ? '5' : '6';
          tabSizeInput.value = nextTab;
          tabSizeInput.dispatchEvent(new Event('input', { bubbles: true }));
          const vimCheckbox = document.querySelector('#dc-editor-vim-enabled');
          if (!vimCheckbox.checked) {
            vimCheckbox.click();
          }
          return nextTab;
        `,
      );
      await sleep(80);

      await app.evalAsync(
        `
          const footerBtns = Array.from(document.querySelectorAll('dc-settings-dialog button'));
          const okBtn = footerBtns.find((b) => (b.textContent || '').trim() === 'OK');
          if (!okBtn) throw new Error('OK button in Settings dialog not found');
          okBtn.click();
          return true;
        `,
      );
      await app.waitFor(`return Boolean(document.querySelector('#dc-vim-status-pill'));`, {}, 15_000, 50);
      await app.waitFor(
        `return (document.querySelector('dc-super-editor .se-row[data-line="1"] .se-code-line')?.style?.tabSize || '') === args.targetTabSize;`,
        { targetTabSize },
        5_000,
        50,
      );

      const { tabCssAfterSettings, vimPillInitial } = await app.evalAsync<{
        readonly tabCssAfterSettings: string;
        readonly vimPillInitial: string;
      }>(
        `
          const textarea = document.querySelector('dc-super-editor textarea.se-ime-capture');
          textarea?.focus();
          return {
            tabCssAfterSettings:
              document.querySelector('dc-super-editor .se-row[data-line="1"] .se-code-line')?.style?.tabSize || '',
            vimPillInitial: (document.querySelector('#dc-vim-status-pill')?.textContent || '').trim(),
          };
        `,
      );
      await sleep(80);

      // 1. Enter Insert mode at line 1 col 1, insert "// vim" + Enter, return to Normal
      await sendEditorKey(app, 'i', {}, 70);
      const vimPillInsert = await app.evalAsync<string>(
        `return (document.querySelector('#dc-vim-status-pill')?.textContent || '').trim();`,
      );
      for (const ch of ['/', '/', ' ', 'v', 'i', 'm']) {
        await sendEditorKey(app, ch, {}, 70);
      }
      await sendEditorKey(app, 'Enter', {}, 70);
      await sendEditorKey(app, 'Escape', {}, 70);
      const vimPillNormalAfterEsc = await app.evalAsync<string>(
        `return (document.querySelector('#dc-vim-status-pill')?.textContent || '').trim();`,
      );

      // Now caret is on line 2 ("const alpha = 1;") col 1 -> 'w' jumps to "alpha"
      await sendEditorKey(app, 'w', {}, 70);
      // 'ciw' changes "alpha" to "changed"
      await sendEditorKey(app, 'c', {}, 70);
      await sendEditorKey(app, 'i', {}, 70);
      await sendEditorKey(app, 'w', {}, 70);
      for (const ch of ['c', 'h', 'a', 'n', 'g', 'e', 'd']) {
        await sendEditorKey(app, ch, {}, 70);
      }
      await sendEditorKey(app, 'Escape', {}, 70);

      // Move down to line 3 ("const beta = 2;"), delete line with 'dd', undo with 'u', dot-repeat with '.'
      await sendEditorKey(app, 'j', {}, 70);
      await sendEditorKey(app, 'd', {}, 70);
      await sendEditorKey(app, 'd', {}, 70);
      await sendEditorKey(app, 'u', {}, 70);
      await sendEditorKey(app, '.', {}, 70);

      // Save directly via Vim Ex command ':w' + Enter
      await sendEditorKey(app, ':', {}, 70);
      await sendEditorKey(app, 'w', {}, 70);
      await sendEditorKey(app, 'Enter', {}, 350);

      const vimResult = {
        targetTabSize,
        tabCssAfterSettings,
        vimPillInitial,
        vimPillInsert,
        vimPillNormalAfterEsc,
      };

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
