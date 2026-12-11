import { expect, test } from '@playwright/test';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import { removeDirBestEffort } from './fixture-workspace';

async function waitForWorkbenchReady(app: DesktopAppSession): Promise<void> {
  await app.waitFor(
    `
    return Boolean(
      document.querySelector('dc-workbench-toolbar') &&
      document.querySelector('[data-testid="dc-status-locale-pill"]')
    );
    `,
    {},
    30_000,
    200,
  );
}

test.describe('Prompt 029: Real Tauri Desktop E2E — Live i18n (DE/EN), Settings Sync & Diff Conflict, Honest Onboarding Importer', () => {
  let wsDir = '';
  let syncFolderDir = '';
  let editorFixtureDir = '';
  let app: DesktopAppSession | null = null;

  test.beforeEach(() => {
    wsDir = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), 'dc-p029-ws-')));
    syncFolderDir = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), 'dc-p029-sync-')));
    editorFixtureDir = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), 'dc-p029-vscode-')));

    fs.writeFileSync(
      path.join(wsDir, 'package.json'),
      JSON.stringify({ name: 'p029-desktop-ws', version: '1.0.0' }, null, 2) + '\n',
      'utf8',
    );
    fs.writeFileSync(path.join(wsDir, 'index.ts'), 'export const greeting = "Hallo Welt";\n', 'utf8');
    fs.writeFileSync(
      path.join(wsDir, '.cursorrules'),
      'Always use strict TypeScript and clean CSS tokens.\n',
      'utf8',
    );

    // Real VS Code / Cursor user config fixture with mappable settings, keybindings, snippets,
    // MCP server WITH a secret env var, JS extensions, and an unmapped setting.
    fs.writeFileSync(
      path.join(editorFixtureDir, 'settings.json'),
      JSON.stringify(
        {
          'editor.fontSize': 15,
          'editor.tabSize': 4,
          'editor.insertSpaces': true,
          'workbench.colorTheme': 'One Dark Pro',
          'vendor.unsupportedExtensionToggle': true,
        },
        null,
        2,
      ),
      'utf8',
    );
    fs.writeFileSync(
      path.join(editorFixtureDir, 'keybindings.json'),
      JSON.stringify(
        [
          { key: 'ctrl+alt+s', command: 'workbench.action.files.saveAll' },
          { key: 'ctrl+shift+f', command: 'workbench.action.findInFiles' },
        ],
        null,
        2,
      ),
      'utf8',
    );
    fs.mkdirSync(path.join(editorFixtureDir, 'snippets'), { recursive: true });
    fs.writeFileSync(
      path.join(editorFixtureDir, 'snippets', 'typescript.json'),
      JSON.stringify(
        {
          'Log Value': {
            prefix: 'dcl',
            body: ['console.log($1);'],
            description: 'Quick debug log',
          },
        },
        null,
        2,
      ),
      'utf8',
    );
    fs.writeFileSync(
      path.join(editorFixtureDir, 'mcp.json'),
      JSON.stringify(
        {
          mcpServers: {
            localFs: {
              command: 'npx',
              args: ['-y', '@modelcontextprotocol/server-filesystem', wsDir],
              env: {
                OPENAI_API_KEY: 'sk-proj-fake-secret-must-be-stripped-999999',
                SAFE_FLAG: 'enabled',
              },
            },
          },
        },
        null,
        2,
      ),
      'utf8',
    );
    fs.writeFileSync(
      path.join(editorFixtureDir, 'extensions.json'),
      JSON.stringify(
        [
          { identifier: { id: 'ms-python.python' } },
          { identifier: { id: 'dbaeumer.vscode-eslint' } },
        ],
        null,
        2,
      ),
      'utf8',
    );
  });

  test.afterEach(async () => {
    if (app) {
      await app.close();
      app = null;
    }
    for (const dir of [wsDir, syncFolderDir, editorFixtureDir]) {
      if (dir) {
        removeDirBestEffort(dir);
      }
    }
  });

  test('switches EN <-> DE live (incl. native menu IPC), syncs via folder with real diff-viewer conflict resolution, and runs honest onboarding import', async () => {
    test.setTimeout(150_000);

    app = await launchDesktopApp({
      workspaceRoot: wsDir,
      trusted: true,
      extraEnv: { LANG: 'en_US.UTF-8', LC_ALL: 'en_US.UTF-8' },
    });
    await waitForWorkbenchReady(app);

    // -------------------------------------------------------------------------
    // 1. Live EN <-> DE switch + real Rust native OS menu rebuild + bilingual search
    // -------------------------------------------------------------------------
    const initialLocale = await app.evalAsync<string>(`
      const pill = document.querySelector('[data-testid="dc-status-locale-pill"]');
      if (!pill) throw new Error('Locale status pill missing');
      const before = document.documentElement.getAttribute('lang') || '';
      pill.click();
      return before;
    `);
    expect(initialLocale.length).toBeGreaterThanOrEqual(2);

    await app.waitFor(
      `return Boolean(document.querySelector('[data-testid="dc-settings-language-select"]'));`,
      {},
      15_000,
      150,
    );

    await app.evalAsync(`
      const sel = document.querySelector('[data-testid="dc-settings-language-select"]');
      sel.value = 'de';
      sel.dispatchEvent(new Event('change', { bubbles: true }));
      return true;
    `);

    await app.waitFor(
      `return document.documentElement.getAttribute('lang') === 'de' &&
        (document.querySelector('[data-testid="dc-status-locale-pill"]')?.textContent || '').trim() === 'DE' &&
        document.querySelector('dc-workbench-toolbar header[role="banner"]')?.getAttribute('aria-label') === 'Haupt-Symbolleiste der IDE';`,
      {},
      15_000,
      150,
    );

    // Close Settings dialog via OK button (commits & closes dialog)
    await app.evalAsync(`
      const okBtn = Array.from(document.querySelectorAll('dc-settings-dialog button'))
        .find((b) => (b.textContent || '').trim() === 'OK');
      if (okBtn) {
        okBtn.click();
      } else {
        const closeBtn = document.querySelector('dc-settings-dialog button[aria-label*="Schließen"], dc-settings-dialog button[aria-label*="Close"]');
        if (closeBtn) closeBtn.click();
      }
      return true;
    `);
    await app.waitFor(
      `return !document.querySelector('[data-testid="dc-settings-language-select"]');`,
      {},
      10_000,
      150,
    );

    // Confirm real Rust native OS menu IPC succeeds in both 'de' and 'en' and back to 'de'
    const menuLocales = await app.evalAsync<{ de: string; en: string; backDe: string }>(`
      const inv = window.__TAURI_INTERNALS__.invoke;
      const de = await inv('i18n_set_native_menu_locale', { locale: 'de' });
      const en = await inv('i18n_set_native_menu_locale', { locale: 'en' });
      const backDe = await inv('i18n_set_native_menu_locale', { locale: 'de' });
      return { de, en, backDe };
    `);
    expect(menuLocales).toEqual({ de: 'de', en: 'en', backDe: 'de' });

    // Bilingual Command Palette search while active language is German:
    // Searching English "Settings Sync" must surface German "Einstellungen synchronisieren"!
    await app.evalAsync(`
      const btn = document.querySelector('dc-workbench-toolbar button[aria-label*="Überall suchen"]');
      if (!btn) throw new Error('German Search Everywhere toolbar button not found');
      btn.click();
      return true;
    `);
    await app.waitFor(`return Boolean(document.querySelector('.dc-palette-input'));`, {}, 15_000, 150);

    const paletteResultText = await app.evalAsync<string>(`
      const inp = document.querySelector('.dc-palette-input');
      inp.value = 'Settings Sync';
      inp.dispatchEvent(new Event('input', { bubbles: true }));
      await new Promise((r) => setTimeout(r, 100));
      return document.querySelector('.dc-palette-list')?.textContent || '';
    `);
    expect(paletteResultText).toContain('Einstellungen synchronisieren');

    // Press Enter on the highlighted "Einstellungen synchronisieren" entry to open Settings Sync page!
    await app.evalAsync(`
      const inp = document.querySelector('.dc-palette-input');
      inp.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
      return true;
    `);
    await app.waitFor(
      `return Boolean(document.querySelector('[data-testid="dc-sync-secret-badge"]'));`,
      {},
      20_000,
      150,
    );

    // -------------------------------------------------------------------------
    // 2. Zero-Cloud Settings Sync: Secret-Free Export + Folder Sync + Real Conflict in Diff Viewer
    // -------------------------------------------------------------------------
    const exported = await app.evalAsync<{ json: string; strippedCount: number }>(`
      const inv = window.__TAURI_INTERNALS__.invoke;
      const res = await inv('settings_sync_export_profile_json', { deviceLabel: 'Desktop-E2E' });
      return { json: res.json, strippedCount: res.secretAudit.strippedCount };
    `);
    const parsedExport = JSON.parse(exported.json) as { version: number; locale: string };
    expect(parsedExport.version).toBe(2);
    expect(exported.json).not.toContain('sk-proj-');
    expect(exported.json).not.toContain('apiKey');

    // Configure Folder Sync via UI pointing to syncFolderDir and run first Sync (pushes profile file)
    await app.evalAsync(
      `
      const folderRadio = document.querySelector('input[type="radio"][name="dc-sync-mode"][value="folder"]')
        || Array.from(document.querySelectorAll('dc-settings-sync-page input[type="radio"]'))[1];
      if (!folderRadio) throw new Error('Folder sync radio not found');
      folderRadio.click();
      folderRadio.dispatchEvent(new Event('change', { bubbles: true }));
      await new Promise((r) => setTimeout(r, 80));
      const folderInput = document.querySelector('[data-testid="dc-sync-folder-input"]');
      if (!folderInput) throw new Error('Sync folder input not found');
      folderInput.value = args.syncFolderDir;
      folderInput.dispatchEvent(new Event('input', { bubbles: true }));
      await new Promise((r) => setTimeout(r, 80));
      const syncBtn = document.querySelector('[data-testid="dc-sync-now-btn"]');
      if (!syncBtn || syncBtn.disabled) throw new Error('Sync now button missing or disabled');
      syncBtn.click();
      return true;
      `,
      { syncFolderDir },
    );

    const syncedFilePath = path.join(syncFolderDir, 'dev-commander-profile.json');
    await expect
      .poll(() => fs.existsSync(syncedFilePath), { timeout: 20_000, intervals: [200] })
      .toBe(true);
    await app.waitFor(
      `const b = document.querySelector('[data-testid="dc-sync-now-btn"]'); return Boolean(b && !b.disabled && document.querySelector('[data-testid="dc-sync-status"]'));`,
      {},
      15_000,
      150,
    );

    // Now create a GENUINE 3-way conflict:
    // (a) Edit the remote file in syncFolderDir (another device changed deviceLabel & customUiFontSize)
    const remoteProfile = JSON.parse(fs.readFileSync(syncedFilePath, 'utf8'));
    remoteProfile.deviceLabel = 'Other-Workstation';
    if (remoteProfile.appearance) {
      remoteProfile.appearance.customUiFontSize = 18;
    }
    fs.writeFileSync(syncedFilePath, JSON.stringify(remoteProfile, null, 2), 'utf8');

    // (b) Edit local appearance settings via real Rust IPC so local also diverged from base!
    await app.evalAsync(`
      const inv = window.__TAURI_INTERNALS__.invoke;
      const cur = await inv('load_appearance_settings', {});
      await inv('save_appearance_settings', {
        settings: { ...cur, customUiFontSize: 15, locale: 'de' },
      });
      return true;
    `);

    // (c) Run Sync again -> real Rust engine detects CONFLICT and renders conflict card!
    await app.evalAsync(`
      const syncBtn = document.querySelector('[data-testid="dc-sync-now-btn"]');
      syncBtn.click();
      return true;
    `);
    await app.waitFor(
      `return Boolean(document.querySelector('[data-testid="dc-sync-conflict-card"]'));`,
      {},
      20_000,
      150,
    );

    // (d) Open conflict in Diff Viewer (<dc-file-compare>) -> Conflict bar visible -> Resolve with Local!
    await app.evalAsync(`
      document.querySelector('[data-testid="dc-sync-open-diff-btn"]').click();
      return true;
    `);
    await app.waitFor(
      `return Boolean(document.querySelector('[data-testid="dc-sync-conflict-diff-bar"]') && document.querySelector('dc-file-compare'));`,
      {},
      20_000,
      150,
    );

    await app.evalAsync(`
      document.querySelector('[data-testid="dc-diff-use-local-btn"]').click();
      return true;
    `);
    await app.waitFor(
      `return !document.querySelector('[data-testid="dc-sync-conflict-diff-bar"]');`,
      {},
      20_000,
      150,
    );

    // Confirm resolved local profile (customUiFontSize: 15) was written atomically back to sync folder!
    const resolvedOnDisk = JSON.parse(fs.readFileSync(syncedFilePath, 'utf8'));
    expect(resolvedOnDisk.appearance?.customUiFontSize).toBe(15);

    // -------------------------------------------------------------------------
    // 3. Honest Onboarding Wizard & Switch-From Importer against REAL fixture dir
    // -------------------------------------------------------------------------
    await app.evalAsync(`
      const btn = document.querySelector('dc-workbench-toolbar button[aria-label*="Überall suchen"]');
      if (!btn) throw new Error('German Search Everywhere toolbar button not found');
      btn.click();
      return true;
    `);
    await app.waitFor(`return Boolean(document.querySelector('.dc-palette-input'));`, {}, 15_000, 150);
    await app.evalAsync(`
      const inp = document.querySelector('.dc-palette-input');
      inp.value = 'Setup Wizard';
      inp.dispatchEvent(new Event('input', { bubbles: true }));
      await new Promise((r) => setTimeout(r, 120));
      inp.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
      return true;
    `);
    await app.waitFor(
      `const d = document.querySelector('dialog[data-testid="dc-onboarding-dialog"]'); return Boolean(d && d.open);`,
      {},
      20_000,
      150,
    );

    // Step 1 -> Step 2 (Editor Import)
    await app.evalAsync(`
      document.querySelector('[data-testid="dc-ob-next-btn"]').click();
      return true;
    `);
    await app.waitFor(
      `return Boolean(document.querySelector('[data-testid="dc-ob-custom-dir-input"]'));`,
      {},
      15_000,
      150,
    );

    // Select VS Code, enter real fixture directory path, click Inspect & Preview Import!
    await app.evalAsync(
      `
      const vsBtn = document.querySelector('[data-testid="dc-ob-editor-vsCode"]');
      if (vsBtn) vsBtn.click();
      await new Promise((r) => setTimeout(r, 60));
      const inp = document.querySelector('[data-testid="dc-ob-custom-dir-input"]');
      inp.value = args.editorFixtureDir;
      inp.dispatchEvent(new Event('input', { bubbles: true }));
      await new Promise((r) => setTimeout(r, 60));
      document.querySelector('[data-testid="dc-ob-preview-btn"]').click();
      return true;
      `,
      { editorFixtureDir },
    );

    await app.waitFor(
      `return Boolean(document.querySelector('[data-testid="dc-ob-import-preview"]'));`,
      {},
      20_000,
      150,
    );

    const previewText = await app.evalAsync<string>(`
      return document.querySelector('[data-testid="dc-ob-import-preview"]')?.textContent || '';
    `);
    // Honest preview: shows BOTH what WILL be imported AND what WILL NOT be imported!
    expect(previewText).toContain('Wird übernommen');
    expect(previewText).toContain('One Dark Pro -> one-dark');
    expect(previewText).toContain('localFs');
    expect(previewText).toContain('Wird NICHT übernommen');
    expect(previewText).toContain('vendor.unsupportedExtensionToggle');
    expect(previewText).toContain('2 JS/Node extension(s)');
    expect(previewText).toContain('1 API key/token field(s)');

    // Apply real import from fixture dir and wait for success toast
    await app.evalAsync(`
      document.querySelector('[data-testid="dc-ob-apply-import-btn"]').click();
      return true;
    `);
    await app.waitFor(
      `return (document.querySelector('dc-toast-host')?.textContent || '').includes('VS Code');`,
      {},
      20_000,
      150,
    );
    // Live-reload verification (#4): imported VS Code theme ('One Dark Pro' -> 'one-dark') applies live without restart!
    await app.waitFor(
      `return document.documentElement.getAttribute('data-dc-theme') === 'one-dark';`,
      {},
      15_000,
      150,
    );

    // Ensure the secret env var from mcp.json NEVER leaked into ANY file in configDir!
    const allConfigText = fs
      .readdirSync(app.configDir, { recursive: true })
      .map((entry) => path.join(app!.configDir, String(entry)))
      .filter((p) => fs.statSync(p).isFile())
      .map((p) => fs.readFileSync(p, 'utf8'))
      .join('\n');
    expect(allConfigText).not.toContain('sk-proj-fake-secret-must-be-stripped-999999');

    // Step 3 (Keymap) -> Step 4 (AI Setup) -> Step 5 (Summary) -> verify import summary & Finish
    const summaryText = await app.evalAsync<string>(`
      document.querySelector('[data-testid="dc-ob-next-btn"]').click();
      await new Promise((r) => setTimeout(r, 80));
      document.querySelector('[data-testid="dc-ob-next-btn"]').click();
      await new Promise((r) => setTimeout(r, 80));
      document.querySelector('[data-testid="dc-ob-next-btn"]').click();
      await new Promise((r) => setTimeout(r, 80));
      const txt = document.querySelector('dialog[data-testid="dc-onboarding-dialog"]')?.textContent || '';
      document.querySelector('[data-testid="dc-ob-finish-btn"]').click();
      return txt;
    `);
    expect(summaryText).toContain('VS Code');

    await app.waitFor(
      `const d = document.querySelector('dialog[data-testid="dc-onboarding-dialog"]'); return !d || !d.open;`,
      {},
      15_000,
      150,
    );

    // Verify Rust persisted onboardingCompleted: true on disk!
    const persistedState = await app.evalAsync<{ onboardingCompleted: boolean; effectiveLocale: string }>(`
      const inv = window.__TAURI_INTERNALS__.invoke;
      const st = await inv('onboarding_get_state', { workspaceRoot: args.wsDir });
      return { onboardingCompleted: st.onboardingCompleted, effectiveLocale: st.effectiveLocale };
    `, { wsDir });
    expect(persistedState.onboardingCompleted).toBe(true);
    expect(persistedState.effectiveLocale).toBe('de');
  });
});
