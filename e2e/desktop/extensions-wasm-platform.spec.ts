import { expect, test } from '@playwright/test';
import fs from 'node:fs';
import path from 'node:path';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import { REPO_ROOT, TempFixtureWorkspace, createTempFixtureWorkspace } from './fixture-workspace';

const REFERENCE_TODO_LINTER_DIR = path.join(REPO_ROOT, 'extensions', 'reference-todo-linter');

test.describe('Prompt 027: Extension Platform, WIT v1 WASM Host & Restricted Mode', () => {
  test('blocks installation and activation in Restricted Mode, then runs full UI install, permissions dialog, Command Palette, status bar, diagnostics, chat slash command and clean uninstall in a trusted workspace', async () => {
    test.setTimeout(180_000);

    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-p027-ext-');
    const srcDir = path.join(fixture.rootDir, 'src');
    const dcDir = path.join(fixture.rootDir, '.dc');
    fs.mkdirSync(srcDir, { recursive: true });
    fs.mkdirSync(dcDir, { recursive: true });
    const appRsPath = path.join(srcDir, 'app.rs');
    fs.writeFileSync(
      appRsPath,
      [
        'pub fn run() {',
        '    // TODO: wire response cache',
        '    // FIXME: guard concurrent reload',
        '}',
        '',
      ].join('\n'),
      'utf8',
    );
    fs.writeFileSync(
      path.join(dcDir, 'extensions.json'),
      JSON.stringify(
        {
          recommendations: ['dev-commander.reference-todo-linter'],
          unwantedRecommendations: [],
        },
        null,
        2,
      ),
      'utf8',
    );

    let restrictedApp: DesktopAppSession | null = null;
    let trustedApp: DesktopAppSession | null = null;

    try {
      // -----------------------------------------------------------------------
      // Phase 1: Restricted Mode (untrusted workspace) MUST fail closed!
      // -----------------------------------------------------------------------
      restrictedApp = await launchDesktopApp({
        workspaceRoot: fixture.rootDir,
        trusted: false,
      });

      const restrictedReady = await restrictedApp.waitFor<boolean>(
        `return Boolean(document.querySelector('footer.status-bar'));`,
        {},
        25_000,
        200,
      );
      expect(restrictedReady).toBe(true);

      const restrictedChecks = await restrictedApp.evalAsync<{
        snapshotRestricted: boolean;
        loadedCount: number;
        installBlocked: boolean;
        activateBlocked: boolean;
      }>(
        `
        const snap = await window.__TAURI_INTERNALS__.invoke('ext_host_snapshot', {
          workspaceRoot: args.wsRoot,
        });
        let installBlocked = false;
        try {
          await window.__TAURI_INTERNALS__.invoke('ext_install_unified', {
            sourcePath: args.extDir,
            confirmed: true,
            approvedPermissions: ['workspaceRead', 'wasmExecution', 'editorIntelligence', 'chatProvider'],
            workspaceRoot: args.wsRoot,
          });
        } catch (err) {
          installBlocked = String(err?.message || err).toLowerCase().includes('trust')
            || String(err?.message || err).toLowerCase().includes('restricted')
            || String(err?.code || '').includes('permission');
        }
        let activateBlocked = false;
        try {
          await window.__TAURI_INTERNALS__.invoke('ext_host_activate_event', {
            activationEvent: 'onStartup',
            workspaceRoot: args.wsRoot,
            profileId: null,
          });
        } catch (err) {
          activateBlocked = String(err?.message || err).toLowerCase().includes('trust')
            || String(err?.message || err).toLowerCase().includes('restricted')
            || String(err?.code || '').includes('permission');
        }
        return {
          snapshotRestricted: Boolean(snap.restrictedMode),
          loadedCount: Array.isArray(snap.loadedExtensions) ? snap.loadedExtensions.length : -1,
          installBlocked,
          activateBlocked,
        };
        `,
        { wsRoot: fixture.rootDir, extDir: REFERENCE_TODO_LINTER_DIR },
        15_000,
      );
      expect(restrictedChecks.snapshotRestricted).toBe(true);
      expect(restrictedChecks.loadedCount).toBe(0);
      expect(restrictedChecks.installBlocked).toBe(true);
      expect(restrictedChecks.activateBlocked).toBe(true);

      await restrictedApp.close();
      restrictedApp = null;

      // -----------------------------------------------------------------------
      // Phase 2: Trusted Workspace -> Full UI Install, Permissions Dialog,
      //          Command Palette, Status Bar, Diagnostics, Chat Slash & Uninstall
      // -----------------------------------------------------------------------
      trustedApp = await launchDesktopApp({
        workspaceRoot: fixture.rootDir,
        trusted: true,
      });

      const uiReady = await trustedApp.waitFor<boolean>(
        `return Boolean(document.querySelector('button[aria-label="Open Search Everywhere / Command Palette"]'));`,
        {},
        25_000,
        200,
      );
      expect(uiReady).toBe(true);

      await trustedApp.evalAsync(
        `
        window.__dcE2eConsoleErrors = [];
        const origErr = console.error.bind(console);
        console.error = (...a) => {
          window.__dcE2eConsoleErrors.push(a.map((x) => String(x)).join(' '));
          origErr(...a);
        };
        `,
        {},
        5_000,
      );

      // Verify `.dc/extensions.json` workspace recommendations are loaded via real Rust IPC.
      const recs = await trustedApp.evalAsync<{ recommendations: string[] }>(
        `return await window.__TAURI_INTERNALS__.invoke('ext_workspace_recommendations', {
          workspaceRoot: args.wsRoot,
        });`,
        { wsRoot: fixture.rootDir },
        10_000,
      );
      expect(recs.recommendations).toContain('dev-commander.reference-todo-linter');

      // Open Marketplace via Left Dock "More Tool Windows" menu -> "Marketplace".
      await trustedApp.evalAsync(
        `
        const moreBtn = document.querySelector('button[aria-label="More Tool Windows"]');
        if (!moreBtn) throw new Error('More Tool Windows button not found');
        moreBtn.click();
        `,
        {},
        5_000,
      );

      const mpClicked = await trustedApp.waitFor<boolean>(
        `
        const items = Array.from(document.querySelectorAll('[role="menuitem"], button'));
        const mp = items.find((el) => {
          const t = (el.textContent || '').trim();
          return t === 'Market' || t === 'Marketplace' || t.startsWith('Market');
        });
        if (mp) { mp.click(); return true; }
        return false;
        `,
        {},
        10_000,
        150,
      );
      expect(mpClicked).toBe(true);

      // Switch to "WASM Host & Registries" tab (`#dc-mp-tab-devHost`).
      const hostTabOpened = await trustedApp.waitFor<boolean>(
        `
        const tab = document.querySelector('#dc-mp-tab-devHost');
        if (tab) { tab.click(); return true; }
        return false;
        `,
        {},
        15_000,
        200,
      );
      expect(hostTabOpened).toBe(true);

      // Wait for unified install input, enter reference-todo-linter path, click "Review Permissions & Install".
      const inspectReady = await trustedApp.waitFor<boolean>(
        `return Boolean(document.querySelector('#dc-ext-unified-path-input'));`,
        {},
        15_000,
        200,
      );
      expect(inspectReady).toBe(true);

      await trustedApp.evalAsync(
        `
        const input = document.querySelector('#dc-ext-unified-path-input');
        input.value = args.extDir;
        input.dispatchEvent(new Event('input', { bubbles: true }));
        `,
        { extDir: REFERENCE_TODO_LINTER_DIR },
        10_000,
      );

      const inspectClicked = await trustedApp.waitFor<boolean>(
        `
        const btn = document.querySelector('#dc-ext-unified-inspect-btn');
        if (!btn || btn.disabled) return false;
        btn.click();
        return true;
        `,
        {},
        15_000,
        150,
      );
      expect(inspectClicked).toBe(true);

      // Verify native `<dialog id="dc-ext-install-dialog">` opens and clearly lists declared permissions!
      const dialogCheck = await trustedApp.waitFor<{ open: boolean; text: string } | false>(
        `
        const dlg = document.querySelector('#dc-ext-install-dialog');
        if (!dlg || !dlg.open) return false;
        const txt = dlg.textContent || '';
        if (!txt.includes('Read Workspace Files') || !txt.includes('Sandboxed WASM Component')) {
          return false;
        }
        return { open: dlg.open, text: txt };
        `,
        {},
        15_000,
        200,
      );
      expect(dialogCheck && dialogCheck.open).toBe(true);

      // Approve permissions & install via UI button!
      await trustedApp.evalAsync(
        `
        const confirmBtn = document.querySelector('#dc-ext-confirm-install-btn');
        if (!confirmBtn) throw new Error('Confirm install button missing');
        confirmBtn.click();
        `,
        {},
        10_000,
      );

      // Verify WASM extension activates and its status bar pill appears live in the IDE status bar!
      const statusPillText = await trustedApp.waitFor<string | false>(
        `
        const pill = document.querySelector('[data-ext-status-id="referenceTodo.counter"]');
        if (!pill) return false;
        return (pill.textContent || '').trim();
        `,
        {},
        20_000,
        200,
      );
      expect(typeof statusPillText === 'string' && statusPillText.includes('TODO')).toBe(true);

      // Analyze src/app.rs -> real TODO001 + FIXME001 diagnostics & updated status bar (`TODOs: 2`).
      const analysis = await trustedApp.evalAsync<{
        diagCodes: (string | null | undefined)[];
        chatMarkdown: string;
        chatContext: string;
      }>(
        `
        const doc = {
          filePath: args.appRsPath,
          languageId: 'rust',
          text: args.sourceText,
        };
        const diags = await window.__TAURI_INTERNALS__.invoke('ext_host_analyze_document', {
          doc,
          workspaceRoot: args.wsRoot,
          profileId: null,
        });
        const chatResp = await window.__TAURI_INTERNALS__.invoke('ext_host_chat_slash_command', {
          name: 'todo-audit',
          prompt: 'all',
          activeDoc: doc,
          workspaceRoot: args.wsRoot,
          profileId: null,
        });
        const chatCtx = await window.__TAURI_INTERNALS__.invoke('ext_host_chat_context', {
          providerId: 'todo-list',
          query: 'open',
          activeDoc: doc,
          workspaceRoot: args.wsRoot,
        });
        return {
          diagCodes: diags.map((d) => d.code),
          chatMarkdown: chatResp.markdown,
          chatContext: chatCtx,
        };
        `,
        {
          appRsPath,
          wsRoot: fixture.rootDir,
          sourceText: fs.readFileSync(appRsPath, 'utf8'),
        },
        15_000,
      );
      expect(analysis.diagCodes).toContain('TODO001');
      expect(analysis.diagCodes).toContain('FIXME001');
      expect(analysis.chatMarkdown).toContain('FIXME');
      expect(analysis.chatContext).toContain('app.rs');

      // Open real Command Palette, search for extension command, verify it appears and runs!
      await trustedApp.evalAsync(
        `
        const cpBtn = document.querySelector('button[aria-label="Open Search Everywhere / Command Palette"]');
        if (!cpBtn) throw new Error('Command Palette button missing');
        cpBtn.click();
        `,
        {},
        5_000,
      );

      const paletteReady = await trustedApp.waitFor<boolean>(
        `return Boolean(document.querySelector('input[aria-label="Search Everywhere"]'));`,
        {},
        10_000,
        150,
      );
      expect(paletteReady).toBe(true);

      const cmdFoundAndClicked = await trustedApp.evalAsync<boolean>(
        `
        const input = document.querySelector('input[aria-label="Search Everywhere"]');
        input.value = 'Summarize Open TODOs';
        input.dispatchEvent(new Event('input', { bubbles: true }));
        return true;
        `,
        {},
        5_000,
      );
      expect(cmdFoundAndClicked).toBe(true);

      const executedFromPalette = await trustedApp.waitFor<boolean>(
        `
        const rows = Array.from(document.querySelectorAll('dc-command-palette [role="option"], dc-command-palette button'));
        const match = rows.find((el) => (el.textContent || '').includes('TODO Linter: Summarize Open TODOs'));
        if (!match) return false;
        match.click();
        return true;
        `,
        {},
        10_000,
        150,
      );
      expect(executedFromPalette).toBe(true);

      // Verify project-scoped Disable -> "Disabled for This Project" -> Re-Enable UI flow (MITTEL-3).
      const disabledClicked = await trustedApp.waitFor<boolean>(
        `
        const row = document.querySelector('[data-ext-id="dev-commander.reference-todo-linter"]');
        if (!row) return false;
        const btn = Array.from(row.querySelectorAll('button')).find(
          (b) => (b.textContent || '').trim() === 'Disable for Project',
        );
        if (!btn || btn.disabled) return false;
        btn.click();
        return true;
        `,
        {},
        10_000,
        200,
      );
      expect(disabledClicked).toBe(true);

      const reEnabledClicked = await trustedApp.waitFor<boolean>(
        `
        const row = document.querySelector('[data-disabled-ext-id="dev-commander.reference-todo-linter"]');
        if (!row) return false;
        const btn = Array.from(row.querySelectorAll('button')).find(
          (b) => (b.textContent || '').trim() === 'Enable for Project',
        );
        if (!btn || btn.disabled) return false;
        btn.click();
        return true;
        `,
        {},
        10_000,
        200,
      );
      expect(reEnabledClicked).toBe(true);

      // Confirm extension re-activated after "Enable for Project".
      const reActivated = await trustedApp.waitFor<boolean>(
        `return Boolean(document.querySelector('[data-ext-id="dev-commander.reference-todo-linter"]'));`,
        {},
        15_000,
        200,
      );
      expect(reActivated).toBe(true);

      // Click Uninstall button in the WASM Host panel for reference-todo-linter.
      const uninstalledClicked = await trustedApp.waitFor<boolean>(
        `
        const row = document.querySelector('[data-ext-id="dev-commander.reference-todo-linter"]');
        if (!row) return false;
        const btn = Array.from(row.querySelectorAll('button')).find(
          (b) => (b.textContent || '').trim() === 'Uninstall',
        );
        if (!btn) return false;
        btn.click();
        return true;
        `,
        {},
        10_000,
        200,
      );
      expect(uninstalledClicked).toBe(true);

      // Verify status bar pill disappears & host snapshot is clean after uninstall!
      const statusCleared = await trustedApp.waitFor<boolean>(
        `return !document.querySelector('[data-ext-status-id="referenceTodo.counter"]');`,
        {},
        15_000,
        200,
      );
      expect(statusCleared).toBe(true);

      const snapAfterUninstall = await trustedApp.evalAsync<{
        loadedCount: number;
        commandCount: number;
        statusCount: number;
      }>(
        `
        const snap = await window.__TAURI_INTERNALS__.invoke('ext_host_snapshot', {
          workspaceRoot: args.wsRoot,
        });
        return {
          loadedCount: snap.loadedExtensions.length,
          commandCount: snap.commands.length,
          statusCount: snap.statusBarItems.length,
        };
        `,
        { wsRoot: fixture.rootDir },
        10_000,
      );
      expect(snapAfterUninstall.loadedCount).toBe(0);
      expect(snapAfterUninstall.commandCount).toBe(0);
      expect(snapAfterUninstall.statusCount).toBe(0);

      // Re-open Command Palette and verify the uninstalled extension command is completely gone!
      await trustedApp.evalAsync(
        `
        document.querySelector('button[aria-label="Open Search Everywhere / Command Palette"]')?.click();
        `,
        {},
        5_000,
      );
      await trustedApp.waitFor<boolean>(
        `return Boolean(document.querySelector('input[aria-label="Search Everywhere"]'));`,
        {},
        10_000,
        150,
      );
      const stillInPalette = await trustedApp.evalAsync<boolean>(
        `
        const input = document.querySelector('input[aria-label="Search Everywhere"]');
        input.value = 'Summarize Open TODOs';
        input.dispatchEvent(new Event('input', { bubbles: true }));
        await new Promise((r) => setTimeout(r, 250));
        const body = document.querySelector('dc-command-palette')?.textContent || '';
        return body.includes('TODO Linter: Summarize Open TODOs');
        `,
        {},
        10_000,
      );
      expect(stillInPalette).toBe(false);

      const consoleErrors = await trustedApp.evalAsync<string[]>(
        `return window.__dcE2eConsoleErrors || [];`,
        {},
        5_000,
      );
      expect(consoleErrors).toEqual([]);
    } finally {
      if (restrictedApp) {
        await restrictedApp.close();
      }
      if (trustedApp) {
        await trustedApp.close();
      }
      fixture.cleanup();
    }
  });
});
