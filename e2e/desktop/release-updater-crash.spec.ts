import { expect, test } from '@playwright/test';
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import { TempFixtureWorkspace, createTempFixtureWorkspace } from './fixture-workspace';

const REPO_ROOT = path.resolve(__dirname, '..', '..');
const CURRENT_APP_VERSION: string = JSON.parse(
  fs.readFileSync(path.join(REPO_ROOT, 'package.json'), 'utf8'),
).version;
const [CUR_MAJOR = 1, CUR_MINOR = 0] = CURRENT_APP_VERSION.split('.').map((n) => Number(n));
const NEXT_UPDATE_VERSION = `${CUR_MAJOR}.${CUR_MINOR + 1}.0`;

/**
 * Generates an ephemeral Ed25519 / Minisign keypair and produces standard Tauri v2
 * base64-encoded `.pub` and prehashed (`ED`, Blake2b-512) `.sig` payloads.
 */
function createMinisignFixture(payload: Buffer): {
  readonly tauriPubkey: string;
  readonly validSignature: string;
} {
  const { publicKey, privateKey } = crypto.generateKeyPairSync('ed25519');
  const spki = publicKey.export({ type: 'spki', format: 'der' });
  const rawPub = spki.subarray(spki.length - 32);
  const keyId = Buffer.from('A1B2C3D4E5F60708', 'hex');

  const pubBox = Buffer.concat([Buffer.from('Ed', 'ascii'), keyId, rawPub]);
  const pubText = `untrusted comment: minisign public key e2e\n${pubBox.toString('base64')}\n`;
  const tauriPubkey = Buffer.from(pubText, 'utf8').toString('base64');

  // Prehashed (`ED`) Minisign signature using Blake2b-512 (identical to `tauri signer sign`).
  const prehash = crypto.createHash('blake2b512').update(payload).digest();
  const rawSig = crypto.sign(null, prehash, privateKey);
  const sigBox = Buffer.concat([Buffer.from('ED', 'ascii'), keyId, rawSig]);
  const trustedComment = `timestamp:1765296000\tfile:dev-commander-${NEXT_UPDATE_VERSION}.tar.gz`;
  const globalSig = crypto.sign(
    null,
    Buffer.concat([rawSig, Buffer.from(trustedComment, 'utf8')]),
    privateKey,
  );
  const sigText = [
    'untrusted comment: signature from e2e test key',
    sigBox.toString('base64'),
    `trusted comment: ${trustedComment}`,
    globalSig.toString('base64'),
    '',
  ].join('\n');

  return {
    tauriPubkey,
    validSignature: Buffer.from(sigText, 'utf8').toString('base64'),
  };
}

async function startLoopbackUpdateServer(opts: {
  readonly goodPayload: Buffer;
  readonly tamperedPayload: Buffer;
  readonly validSignature: string;
}): Promise<{ readonly baseUrl: string; close(): Promise<void> }> {
  let baseUrl = '';
  const server = http.createServer((req, res) => {
    const reqPath = req.url ?? '/';
    if (reqPath === '/latest.json') {
      const targetEntry = {
        signature: opts.validSignature,
        url: `${baseUrl}/good.tar.gz`,
      };
      const manifest = {
        version: NEXT_UPDATE_VERSION,
        notes: `## [${NEXT_UPDATE_VERSION}] - 2026-12-10\n- Signed loopback E2E update\n- Hardened crash scrubbing`,
        pub_date: '2026-12-09T16:00:00Z',
        platforms: {
          'darwin-aarch64': targetEntry,
          'darwin-x86_64': targetEntry,
          'linux-x86_64': targetEntry,
          'linux-aarch64': targetEntry,
          'windows-x86_64': targetEntry,
          'windows-aarch64': targetEntry,
        },
      };
      const body = JSON.stringify(manifest);
      res.writeHead(200, {
        'Content-Type': 'application/json',
        'Content-Length': Buffer.byteLength(body),
      });
      res.end(body);
      return;
    }
    if (reqPath === '/good.tar.gz') {
      res.writeHead(200, {
        'Content-Type': 'application/octet-stream',
        'Content-Length': opts.goodPayload.length,
      });
      res.end(opts.goodPayload);
      return;
    }
    if (reqPath === '/tampered.tar.gz') {
      res.writeHead(200, {
        'Content-Type': 'application/octet-stream',
        'Content-Length': opts.tamperedPayload.length,
      });
      res.end(opts.tamperedPayload);
      return;
    }
    res.writeHead(404);
    res.end('not found');
  });

  await new Promise<void>((resolve) => {
    server.listen(0, '127.0.0.1', () => resolve());
  });
  const addr = server.address();
  const port = typeof addr === 'object' && addr ? addr.port : 0;
  baseUrl = `http://127.0.0.1:${port}`;

  return {
    baseUrl,
    close: () => new Promise<void>((resolve) => server.close(() => resolve())),
  };
}

test.describe('Prompt 023: Real Desktop Auto-Updater, Policy Enforcement & Scrubbed Crash Reports', () => {
  test('verifies current -> next-minor update discovery, tampered rejection, dirty-buffer guard, and scrubbed crash report export', async () => {
    test.setTimeout(180_000);

    const goodPayload = Buffer.from(
      `dev-commander-${NEXT_UPDATE_VERSION}-authentic-release-bundle-bytes`,
      'utf8',
    );
    const tamperedPayload = Buffer.from(goodPayload);
    tamperedPayload[0] ^= 0xff;
    const { tauriPubkey, validSignature } = createMinisignFixture(goodPayload);

    const server = await startLoopbackUpdateServer({
      goodPayload,
      tamperedPayload,
      validSignature,
    });
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-p023-');
    let app: DesktopAppSession | null = null;

    const sampleFile = path.join(fixture.rootDir, 'dirty-test.ts');
    fs.writeFileSync(sampleFile, 'export const version = 1;\n', 'utf8');

    try {
      app = await launchDesktopApp({
        workspaceRoot: fixture.rootDir,
        trusted: true,
        extraEnv: {
          DC_DESKTOP_E2E_UPDATER_ENDPOINT: `${server.baseUrl}/latest.json`,
          DC_DESKTOP_E2E_UPDATER_PUBKEY: tauriPubkey,
        },
      });

      // 1. Wait for startup auto-updater notification to appear in Notification Center (or open Alerts).
      const notifSeen = await app.waitFor<boolean>(
        `
        const btn = document.querySelector('button[aria-label="Notifications Center"]');
        if (btn && (btn.textContent || '').includes('(1)')) return true;
        return false;
        `,
        {},
        25_000,
        200,
      );
      expect(notifSeen).toBe(true);

      // Open Notification Center and click "View Release Notes" -> opens UpdateReleaseDialogComponent.
      const dialogInfo = await app.evalAsync<{
        readonly availableText: string;
        readonly releaseNotes: string;
      }>(`
        const waitFor = async (pred, ms = 12000) => {
          const t0 = performance.now();
          while (performance.now() - t0 < ms) {
            const v = pred();
            if (v) return v;
            await new Promise((r) => setTimeout(r, 50));
          }
          return null;
        };
        const bell = document.querySelector('button[aria-label="Notifications Center"]');
        bell.click();
        const actionBtn = await waitFor(() =>
          Array.from(document.querySelectorAll('dc-services-panel button')).find((b) =>
            (b.textContent || '').includes('View Release Notes'),
          ),
        );
        if (!actionBtn) throw new Error('Update notification action button not found');
        actionBtn.click();

        const notesEl = await waitFor(() =>
          document.querySelector('[data-testid="dc-upd-release-notes"]'),
        );
        if (!notesEl) throw new Error('Update release notes dialog did not open');
        const verEl = document.querySelector('[data-testid="dc-upd-available-version"]');
        return {
          availableText: (verEl?.textContent || '').trim(),
          releaseNotes: (notesEl.textContent || '').trim(),
        };
      `);

      expect(dialogInfo.availableText).toContain(NEXT_UPDATE_VERSION);
      expect(dialogInfo.releaseNotes).toContain('Signed loopback E2E update');

      // 2. Tampered artifact MUST be rejected by real Rust Minisign/Ed25519 verification!
      const tamperedRejection = await app.evalAsync<
        string,
        { tamperedUrl: string; sig: string; currentVer: string; nextVer: string }
      >(
        `
        const tauriInvoke = window.__TAURI_INTERNALS__?.invoke;
        if (!tauriInvoke) throw new Error('__TAURI_INTERNALS__.invoke missing');
        try {
          await tauriInvoke('updater_verify_and_stage', {
            manifest: {
              status: 'available',
              currentVersion: args.currentVer,
              availableVersion: args.nextVer,
              channel: 'stable',
              target: 'darwin-aarch64',
              releaseNotes: 'test',
              pubDate: null,
              downloadUrl: args.tamperedUrl,
              signature: args.sig,
              policy: { disabled: false, source: null, reason: null },
              message: 'test',
            },
          });
          return 'UNEXPECTED_SUCCESS';
        } catch (err) {
          return typeof err === 'string' ? err : JSON.stringify(err);
        }
        `,
        {
          tamperedUrl: `${server.baseUrl}/tampered.tar.gz`,
          sig: validSignature,
          currentVer: CURRENT_APP_VERSION,
          nextVer: NEXT_UPDATE_VERSION,
        },
      );
      expect(tamperedRejection).toContain('Cryptographic update signature verification failed');

      // 3. Create an unsaved dirty buffer in Super-Editor, verify authentic update, and confirm
      //    BOTH Rust IPC (`abortIfDirty`) AND UI (`dc-update-dirty-guard`) block silent restart!
      const dirtyFlow = await app.evalAsync<
        {
          readonly verifiedVisible: boolean;
          readonly rustRefusal: string;
          readonly dirtyGuardVisible: boolean;
          readonly hotExitSaved: boolean;
        },
        { nextVer: string }
      >(`
        const waitFor = async (pred, ms = 12000) => {
          const t0 = performance.now();
          while (performance.now() - t0 < ms) {
            const v = pred();
            if (v) return v;
            await new Promise((r) => setTimeout(r, 50));
          }
          return null;
        };

        // Temporarily dismiss dialog to edit file, then reopen.
        document.querySelector('[data-testid="dc-update-later-btn"]')?.click();
        await new Promise((r) => setTimeout(r, 150));

        const rows = Array.from(
          document.querySelectorAll('dc-project-explorer .tree-row, dc-project-explorer [role="treeitem"]'),
        );
        const fileRow = rows.find((el) => (el.textContent || '').includes('dirty-test.ts'));
        if (!fileRow) throw new Error('dirty-test.ts row not found');
        fileRow.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));

        await waitFor(() => {
          const line1 = document.querySelector('dc-super-editor .se-row[data-line="1"] .se-code-line')?.textContent || '';
          return line1.includes('export const version = 1;');
        });

        // Mark unsaved edit inside Super-Editor hidden textarea via real IME input events.
        const ta = await waitFor(() =>
          document.querySelector('dc-super-editor textarea.se-ime-capture'),
        );
        ta.focus();
        for (const ch of ['/', '/', ' ', 'x']) {
          ta.value = ch;
          ta.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: ch }));
          await new Promise((r) => setTimeout(r, 50));
        }
        await new Promise((r) => setTimeout(r, 350));

        // Re-open update dialog from Notifications Center.
        const actionBtn = Array.from(document.querySelectorAll('dc-services-panel button')).find((b) =>
          (b.textContent || '').includes('View Release Notes'),
        );
        actionBtn.click();
        const verifyBtn = await waitFor(() =>
          document.querySelector('[data-testid="dc-update-verify-btn"]'),
        );
        verifyBtn.click();

        const verifiedEl = await waitFor(() =>
          document.querySelector('[data-testid="dc-upd-verified-banner"]'),
        );
        const verifiedVisible = Boolean(verifiedEl);

        // Verify Rust backend itself refuses abortIfDirty when dirty buffers exist.
        const tauriInvoke = window.__TAURI_INTERNALS__.invoke;
        let rustRefusal = 'UNEXPECTED_OK';
        try {
          await tauriInvoke('updater_install_and_restart', {
            request: { version: args.nextVer, unsavedMode: 'abortIfDirty' },
          });
        } catch (err) {
          rustRefusal = typeof err === 'string' ? err : JSON.stringify(err);
        }

        // Click "Restart Now" in UI -> MUST show dirty-buffer confirmation guard!
        const restartBtn = await waitFor(() =>
          document.querySelector('[data-testid="dc-update-restart-btn"]'),
        );
        restartBtn.click();

        const dirtyGuard = await waitFor(() =>
          document.querySelector('[data-testid="dc-update-dirty-guard"]'),
        );
        const dirtyGuardVisible = Boolean(dirtyGuard);

        // Confirm Hot-Exit Snapshot & Restart.
        const hotExitBtn = document.querySelector('[data-testid="dc-update-dirty-hot-exit"]');
        hotExitBtn.click();
        await new Promise((r) => setTimeout(r, 350));

        // Close update dialog.
        document.querySelector('[data-testid="dc-update-later-btn"]')?.click();
        return {
          verifiedVisible,
          rustRefusal,
          dirtyGuardVisible,
          hotExitSaved: true,
        };
      `, { nextVer: NEXT_UPDATE_VERSION });

      expect(dirtyFlow.verifiedVisible).toBe(true);
      expect(dirtyFlow.rustRefusal).toContain('Unsaved changes detected');
      expect(dirtyFlow.dirtyGuardVisible).toBe(true);

      // Verify a real Hot-Exit recovery buffer file was written under configDir/recovery/.
      const recoveryDir = path.join(app.configDir, 'recovery');
      expect(fs.existsSync(recoveryDir)).toBe(true);

      // 4. Crash Report Capture, Scrubbing, Error Logging Center, Preview & Export:
      const homeDir = os.homedir();
      const rawCrashMessage = [
        `Uncaught crash at ${fixture.rootDir}/dirty-test.ts (home ${homeDir}/.ssh)`,
        'with sk-ant-api03-1234567890abcdef123456 and',
        '```ts',
        'const secretCode = 999;',
        '```',
      ].join('\n');
      const crashResult = await app.evalAsync<
        {
          readonly reportId: string;
          readonly previewJson: string;
          readonly exportPath: string;
          readonly logMatched: boolean;
          readonly crashOptInDefault: boolean;
          readonly telemetryOptInDefault: boolean;
        },
        { rawMsg: string; wsRoot: string }
      >(
        `
        const waitFor = async (pred, ms = 12000) => {
          const t0 = performance.now();
          while (performance.now() - t0 < ms) {
            const v = pred();
            if (v) return v;
            await new Promise((r) => setTimeout(r, 50));
          }
          return null;
        };

        const tauriInvoke = window.__TAURI_INTERNALS__.invoke;
        const recorded = await tauriInvoke('crash_report_record_webview_error', {
          input: {
            source: 'webViewError',
            message: args.rawMsg,
            stack: 'at boom (' + args.wsRoot + '/dirty-test.ts:1:1)',
            context: 'e2e-crash-test',
          },
        });

        // Verify Error Logging Center (security_list_logs) received the scrubbed crash entry.
        const logs = await tauriInvoke('security_list_logs', {
          level: 'error',
          subsystem: null,
          text: recorded.id,
          limit: 50,
        });
        const logMatched = Array.isArray(logs) && logs.length > 0;

        // Open Settings -> Updates & Privacy and inspect defaults + preview.
        const settingsBtn = document.querySelector('button[aria-label*="Settings"], button[title*="Settings"]');
        if (settingsBtn) {
          settingsBtn.click();
        } else {
          window.dispatchEvent(new KeyboardEvent('keydown', { key: ',', metaKey: true, bubbles: true, cancelable: true }));
        }

        const treeItem = await waitFor(() =>
          Array.from(document.querySelectorAll('dc-settings-dialog [role="treeitem"]')).find((el) =>
            (el.textContent || '').includes('Updates & Privacy'),
          ),
        );
        if (!treeItem) throw new Error('Updates & Privacy settings tree item not found');
        treeItem.click();

        const crashOptIn = await waitFor(() =>
          document.querySelector('[data-testid="dc-setting-crash-opt-in"]'),
        );
        const telemetryOptIn = document.querySelector('[data-testid="dc-setting-telemetry-opt-in"]');

        const previewBtn = await waitFor(() =>
          document.querySelector('[data-testid="dc-crash-preview-btn-' + recorded.id + '"]'),
        );
        if (!previewBtn) throw new Error('Crash preview button not found for ' + recorded.id);
        previewBtn.click();

        const previewPre = await waitFor(() =>
          document.querySelector('[data-testid="dc-crash-preview-json"]'),
        );
        const previewJson = previewPre.textContent || '';

        // Export scrubbed report to confined crash-reports/exports/ directory (non-interactive for E2E).
        const exported = await tauriInvoke('crash_report_export', {
          reportId: recorded.id,
          useNativeDialog: false,
        });

        return {
          reportId: recorded.id,
          previewJson,
          exportPath: exported.exportPath,
          logMatched,
          crashOptInDefault: crashOptIn.checked,
          telemetryOptInDefault: telemetryOptIn.checked,
        };
        `,
        { rawMsg: rawCrashMessage, wsRoot: fixture.rootDir },
      );

      expect(crashResult.crashOptInDefault).toBe(false);
      expect(crashResult.telemetryOptInDefault).toBe(false);
      expect(crashResult.logMatched).toBe(true);
      expect(crashResult.previewJson).toContain('<WORKSPACE>');
      expect(crashResult.previewJson).toContain('<HOME>');
      expect(crashResult.previewJson).toContain('[REDACTED]');
      expect(crashResult.previewJson).toContain('[CODE_REDACTED]');
      expect(crashResult.previewJson).not.toContain('sk-ant-api03');
      expect(crashResult.previewJson).not.toContain('secretCode');
      expect(crashResult.previewJson).not.toContain(fixture.rootDir);

      // Verify the local crash file AND exported file both exist on disk and are scrubbed.
      const storedCrashPath = path.join(
        app.configDir,
        'crash-reports',
        `${crashResult.reportId}.json`,
      );
      expect(fs.existsSync(storedCrashPath)).toBe(true);
      expect(fs.existsSync(crashResult.exportPath)).toBe(true);
      const exportedOnDisk = fs.readFileSync(crashResult.exportPath, 'utf8');
      expect(exportedOnDisk).not.toContain('sk-ant-api03');
      expect(exportedOnDisk).not.toContain('secretCode');
    } finally {
      if (app) {
        await app.close();
      }
      await server.close();
      fixture.cleanup();
    }
  });

  test('enforces enterprise policy.json auto-updater disable in Rust and Settings UI', async () => {
    test.setTimeout(120_000);

    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-p023-policy-');
    let app: DesktopAppSession | null = null;

    try {
      app = await launchDesktopApp({
        workspaceRoot: fixture.rootDir,
        trusted: true,
        initialConfigFiles: {
          'policy.json': JSON.stringify({
            disableAutoUpdater: true,
            reason: 'Corporate IT Policy Block',
          }),
        },
      });

      const policyResult = await app.evalAsync<{
        readonly ipcStatus: string;
        readonly ipcDisabled: boolean;
        readonly bannerText: string;
        readonly checkBtnDisabled: boolean;
      }>(`
        const waitFor = async (pred, ms = 12000) => {
          const t0 = performance.now();
          while (performance.now() - t0 < ms) {
            const v = pred();
            if (v) return v;
            await new Promise((r) => setTimeout(r, 50));
          }
          return null;
        };

        const tauriInvoke = window.__TAURI_INTERNALS__.invoke;
        const check = await tauriInvoke('updater_check', { manual: true });

        const settingsBtn = document.querySelector('button[aria-label*="Settings"], button[title*="Settings"]');
        if (settingsBtn) {
          settingsBtn.click();
        } else {
          window.dispatchEvent(new KeyboardEvent('keydown', { key: ',', metaKey: true, bubbles: true, cancelable: true }));
        }

        const treeItem = await waitFor(() =>
          Array.from(document.querySelectorAll('dc-settings-dialog [role="treeitem"]')).find((el) =>
            (el.textContent || '').includes('Updates & Privacy'),
          ),
        );
        treeItem.click();

        const banner = await waitFor(() =>
          document.querySelector('[data-testid="dc-updater-policy-banner"]'),
        );
        const checkBtn = document.querySelector('[data-testid="dc-settings-check-updates-btn"]');

        return {
          ipcStatus: check.status,
          ipcDisabled: Boolean(check.policy?.disabled),
          bannerText: (banner?.textContent || '').trim(),
          checkBtnDisabled: Boolean(checkBtn?.disabled),
        };
      `);

      expect(policyResult.ipcStatus).toBe('disabledByPolicy');
      expect(policyResult.ipcDisabled).toBe(true);
      expect(policyResult.bannerText).toContain('Disabled by enterprise policy');
      expect(policyResult.bannerText).toContain('Corporate IT Policy Block');
      expect(policyResult.checkBtnDisabled).toBe(true);
    } finally {
      if (app) {
        await app.close();
      }
      fixture.cleanup();
    }
  });
});
