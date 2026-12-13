import { expect, test } from '@playwright/test';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import {
  REPO_ROOT,
  TempFixtureWorkspace,
  createTempFixtureWorkspace,
  removeDirBestEffort,
} from './fixture-workspace';

function resolveDcServerBinary(): string {
  const binName = process.platform === 'win32' ? 'dc-server.exe' : 'dc-server';
  const candidate = path.join(REPO_ROOT, 'target/debug', binName);
  if (!fs.existsSync(candidate)) {
    throw new Error(
      `dc-server debug binary not found at ${candidate}. Run \`pnpm test:e2e:desktop\` (which builds \`cargo build -p dc-remote-server --bin dc-server\`).`,
    );
  }
  return candidate;
}

function createRemoteWorkspaceFixture(): {
  readonly rootDir: string;
  readonly remoteNotePath: string;
  cleanup(): void;
} {
  const rawRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'dc-e2e-p026-remote-'));
  const rootDir = fs.realpathSync.native(rawRoot);
  const remoteNotePath = path.join(rootDir, 'remote-note.ts');
  fs.writeFileSync(
    remoteNotePath,
    [
      'export const remoteGreeting = "hello-remote";',
      'export const marker = "REMOTE_UNIQUE_TOKEN_026";',
      '',
    ].join('\n'),
    'utf8',
  );
  execFileSync('git', ['init', '-q'], { cwd: rootDir });
  execFileSync('git', ['config', 'user.email', 'e2e@devcommander.local'], { cwd: rootDir });
  execFileSync('git', ['config', 'user.name', 'Dev Commander E2E'], { cwd: rootDir });
  execFileSync('git', ['add', '.'], { cwd: rootDir });
  execFileSync('git', ['commit', '-q', '-m', 'chore: init remote workspace'], { cwd: rootDir });

  return {
    rootDir,
    remoteNotePath,
    cleanup() {
      removeDirBestEffort(rootDir);
    },
  };
}

function buildDirectTrustUri(label: string, remotePath: string): string {
  const normalized = remotePath.replace(/\\/g, '/').replace(/^\/+/, '');
  return `remote://direct/${label}/${normalized}`;
}

test.describe('Prompt 026: Real Remote Workspaces (dc-server, Trust, UI, Lossless Reconnect)', () => {
  test('enforces remote trust, removes Offline Preview, connects real dc-server via UI dialog, survives SIGKILL without losing unsaved edits, and disconnects cleanly', async () => {
    test.setTimeout(180_000);

    const dcServerBin = resolveDcServerBinary();
    const localFixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-p026-local-');
    const remoteFixture = createRemoteWorkspaceFixture();
    const hostLabel = 'e2e-host';
    const remoteTrustUri = buildDirectTrustUri(hostLabel, remoteFixture.rootDir);

    let app: DesktopAppSession | null = null;

    try {
      app = await launchDesktopApp({
        workspaceRoot: localFixture.rootDir,
        trusted: true,
      });

      // 1. Wait for Angular workbench to mount, then verify Local status bar pill and
      //    honest Remote & K8s panel (NO "Offline Preview" badge, honest empty recent state).
      const pillReady = await app.waitFor<boolean>(
        `return Boolean(document.querySelector('#dc-remote-status-pill'));`,
        {},
        25_000,
        200,
      );
      expect(pillReady).toBe(true);

      const initialPillText = await app.evalAsync<string>(
        `
        window.__dcE2eConsoleErrors = [];
        const origErr = console.error.bind(console);
        console.error = (...args) => {
          window.__dcE2eConsoleErrors.push(args.map((a) => String(a)).join(' '));
          origErr(...args);
        };
        return (document.querySelector('#dc-remote-status-pill')?.textContent || '').trim();
        `,
        {},
        10_000,
      );
      expect(initialPillText).toBe('Local');

      const recentInitial = await app.evalAsync<unknown[]>(
        `return await window.__TAURI_INTERNALS__.invoke('remote_list_recent_projects');`,
        {},
        10_000,
      );
      expect(recentInitial).toEqual([]);

      const step1 = await app.evalAsync<string>(
        `
        const panelToggle = document.querySelector('button[aria-label="Toggle bottom tool window panel"]');
        if (panelToggle && panelToggle.getAttribute('aria-expanded') === 'false') {
          panelToggle.click();
        }
        return 'toggled:' + Boolean(document.querySelector('button[aria-label="More bottom tool windows"]'));
        `,
        {},
        5_000,
      );
      expect(step1).toContain('toggled:');

      const overflowFound = await app.waitFor<boolean>(
        `
        const btn = document.querySelector('button[aria-label="More bottom tool windows"]');
        if (!btn) return false;
        btn.click();
        return true;
        `,
        {},
        6_000,
        150,
      );
      expect(overflowFound).toBe(true);

      const menuClicked = await app.waitFor<string>(
        `
        const item = Array.from(document.querySelectorAll('dc-context-menu [role="menuitem"], dc-context-menu button')).find((b) =>
          (b.textContent || '').toLowerCase().includes('remote'),
        );
        if (!item) return '';
        const txt = (item.textContent || '').trim();
        item.click();
        return txt;
        `,
        {},
        6_000,
        150,
      );
      expect(menuClicked.toLowerCase()).toContain('remote');

      // The panel shows its heading first and fills in its content once the recent projects are
      // loaded, so wait for that content instead of the first text the panel has.
      const panelText = await app.waitFor<string>(
        `
        const text = document.querySelector('dc-remote-k8s-panel')?.textContent || '';
        return text.includes('Open Folder on Host...') && text.includes('No recent remote projects yet.')
          ? text
          : '';
        `,
        {},
        10_000,
        150,
      );

      expect(panelText).not.toContain('Offline Preview');
      expect(panelText).toContain('Open Folder on Host...');
      expect(panelText).toContain('No recent remote projects yet.');

      // 2. Verify Workspace Trust blocks untrusted remote target BEFORE launching dc-server.
      const untrustedErr = await app.evalAsync<
        string,
        { remotePath: string; serverBin: string; label: string }
      >(
        `
        const invoke = window.__TAURI_INTERNALS__.invoke;
        try {
          await invoke('remote_connect_workspace', {
            request: {
              target: {
                kind: 'directStdio',
                label: args.label,
                serverBinary: args.serverBin,
                extraArgs: [],
              },
              remotePath: args.remotePath,
              autoBootstrap: false,
              allowVersionUpgrade: false,
              autoForwardPorts: false,
            },
          });
          return 'UNEXPECTED_SUCCESS';
        } catch (err) {
          return typeof err === 'string' ? err : JSON.stringify(err);
        }
        `,
        { remotePath: remoteFixture.rootDir, serverBin: dcServerBin, label: hostLabel },
      );
      expect(untrustedErr).not.toBe('UNEXPECTED_SUCCESS');
      expect(untrustedErr.toLowerCase()).toMatch(/trust|restricted|permission/);

      // 3. Grant remote Workspace Trust inside the isolated E2E trust store (`app.configDir`),
      //    simulating native OS trust confirmation without blocking on a macOS modal dialog,
      //    then connect to real dc-server via the lazy native <dialog> "Open Folder on Host".
      const trustFile = path.join(app.configDir, 'workspace-trust.json');
      const existingTrust = fs.existsSync(trustFile)
        ? (JSON.parse(fs.readFileSync(trustFile, 'utf8')) as {
            trustedFolders?: string[];
            restrictedFolders?: string[];
            trustAll?: boolean;
          })
        : { trustedFolders: [], restrictedFolders: [], trustAll: false };
      const trustedFolders = new Set(existingTrust.trustedFolders ?? []);
      trustedFolders.add(localFixture.rootDir);
      trustedFolders.add(remoteTrustUri);
      fs.writeFileSync(
        trustFile,
        JSON.stringify(
          {
            trustedFolders: Array.from(trustedFolders),
            restrictedFolders: existingTrust.restrictedFolders ?? [],
            trustAll: Boolean(existingTrust.trustAll),
          },
          null,
          2,
        ),
        'utf8',
      );

      // Click the Remote status pill to open the lazy @defer Open Folder on Host <dialog>.
      await app.evalAsync<void>(
        `document.querySelector('#dc-remote-status-pill').click();`,
        {},
        5_000,
      );

      const dialogOpened = await app.waitFor<boolean>(
        `return Boolean(document.querySelector('dialog.dc-rfp-dialog[open]'));`,
        {},
        10_000,
        150,
      );
      expect(dialogOpened).toBe(true);

      // Fill the Local dc-server tab inside the dialog and click "Open Remote Workspace".
      await app.evalAsync<void, { remotePath: string; serverBin: string; label: string }>(
        `
        const dialog = document.querySelector('dialog.dc-rfp-dialog[open]');
        if (!dialog) throw new Error('Open Folder on Host dialog missing');

        const directTab = Array.from(dialog.querySelectorAll('button[role="tab"]')).find((b) =>
          (b.textContent || '').includes('Local dc-server'),
        );
        if (!directTab) throw new Error('Local dc-server tab not found in dialog');
        directTab.click();
        await new Promise((r) => setTimeout(r, 80));

        const inputs = Array.from(dialog.querySelectorAll('input.dc-rfp-input'));
        const setInput = (idx, val) => {
          const el = inputs[idx];
          if (!el) throw new Error('Input not found at index ' + idx + ' (count=' + inputs.length + ')');
          el.value = val;
          el.dispatchEvent(new Event('input', { bubbles: true }));
        };

        // Tab inputs in order: [0] Label, [1] dc-server binary, [2] Remote Workspace Path
        setInput(0, args.label);
        setInput(1, args.serverBin);
        setInput(2, args.remotePath);
        await new Promise((r) => setTimeout(r, 80));

        const connectBtn = dialog.querySelector('footer button.dc-rfp-btn-primary');
        if (!connectBtn) throw new Error('Open Remote Workspace button not found');
        if (connectBtn.disabled) throw new Error('Open Remote Workspace button is disabled');
        connectBtn.click();
        `,
        {
          remotePath: remoteFixture.rootDir,
          serverBin: dcServerBin,
          label: hostLabel,
        },
        10_000,
      );

      const pillAfterConnect = await app.waitFor<string>(
        `
        const txt = (document.querySelector('#dc-remote-status-pill')?.textContent || '').trim();
        return txt === 'Remote: ' + args.label ? txt : '';
        `,
        { label: hostLabel },
        20_000,
        150,
      );
      expect(pillAfterConnect).toContain(`Remote: ${hostLabel}`);

      const connectResult = await app.evalAsync<
        {
          readonly statusKind: string;
          readonly statusPhase: string;
          readonly serverPid: number | null;
          readonly workspaceTrusted: boolean;
          readonly recentCountAfter: number;
          readonly searchHitCount: number;
          readonly gitRepoOk: boolean;
        },
        { remotePath: string }
      >(
        `
        const invoke = window.__TAURI_INTERNALS__.invoke;
        const status = await invoke('remote_connection_status');
        const recent = await invoke('remote_list_recent_projects');

        // Verify workspace search & git status transparently execute on remoteFixture via dc-server!
        const hits = [];
        const hitCbId = window.__TAURI_INTERNALS__.transformCallback((msg) => {
          hits.push(msg);
        });
        await invoke('workspace_search', {
          root: args.remotePath,
          options: {
            query: 'REMOTE_UNIQUE_TOKEN_026',
            caseSensitive: true,
            wholeWord: false,
            regex: false,
            maxResults: 20,
            includeGlob: null,
            excludeGlob: null,
          },
          onHit: '__CHANNEL__:' + hitCbId,
        });

        const gitSt = await invoke('git_status', { repoPath: args.remotePath });

        return {
          statusKind: status.kind,
          statusPhase: status.phase,
          serverPid: status.serverPid,
          workspaceTrusted: status.workspaceTrusted,
          recentCountAfter: recent.length,
          searchHitCount: hits.length,
          gitRepoOk: Boolean(gitSt && typeof gitSt.branch === 'string'),
        };
        `,
        { remotePath: remoteFixture.rootDir },
        15_000,
      );

      expect(connectResult.statusKind).toBe('directStdio');
      expect(connectResult.statusPhase).toBe('connected');
      expect(connectResult.serverPid).toBeGreaterThan(0);
      expect(connectResult.workspaceTrusted).toBe(true);
      expect(connectResult.recentCountAfter).toBeGreaterThanOrEqual(1);
      expect(connectResult.searchHitCount).toBeGreaterThanOrEqual(1);
      expect(connectResult.gitRepoOk).toBe(true);

      // 3b. Verify Blocker-1 (local untrusted path NOT bypassed by trusted remote),
      //     Blocker-2 (open_project runs remotely), and Blocker-3 (editor selections/search/multi-edit/derived on rbuf-*)!
      const untrustedLocalDir = fs.mkdtempSync(path.join(os.tmpdir(), 'dc-e2e-p026-untrusted-'));
      try {
        const routingChecks = await app.evalAsync<
          {
            readonly openProjectRoot: string;
            readonly selectedText: string;
            readonly searchMatchCount: number;
            readonly derivedSubId: number;
            readonly multiEditLines: number;
            readonly localTrustCheckTrusted: boolean;
            readonly localDangerousRejected: boolean;
          },
          { remotePath: string; filePath: string; untrustedLocal: string }
        >(
          `
          const invoke = window.__TAURI_INTERNALS__.invoke;
          const wsState = await invoke('open_project', { rootPath: args.remotePath, attach: false });
          const openProjectRoot = wsState.openProjects?.[0]?.rootPath ?? '';

          // Blocker-1: verify untrusted local folder remains untrusted while trusted remote is active
          // AND a local dangerous command against that untrusted local path is rejected!
          const localTrust = await invoke('security_check_path_trusted', {
            folderPath: args.untrustedLocal,
          });
          let localDangerousErr = '';
          try {
            await invoke('git_clone_start', {
              options: {
                url: 'https://example.invalid/repo.git',
                destination: args.untrustedLocal + '/clone-target',
              },
              cloneId: 'remote-trust-check',
              onProgress: '__CHANNEL__:' + window.__TAURI_INTERNALS__.transformCallback(() => {}),
            });
          } catch (err) {
            localDangerousErr = typeof err === 'string' ? err : JSON.stringify(err);
          }
          const localDangerousRejected = /trust|restricted|permission/i.test(localDangerousErr);

          // Blocker-3: create/open buffer + subscribe derived + set selections + get selected text + search + multi-edit
          const scratch = await invoke('editor_create_buffer', {
            title: 'routing-check.ts',
            path: null,
            text: 'const hello = "world";\\n',
            language: 'typeScript',
            readOnly: false,
          });
          const derivedCbId = window.__TAURI_INTERNALS__.transformCallback(() => {});
          const derivedSubId = await invoke('editor_subscribe_derived', {
            bufferId: scratch.id,
            window: { firstLine: 1, visibleRows: 20, viewId: 'audit-pane' },
            channel: '__CHANNEL__:' + derivedCbId,
          });
          await invoke('editor_set_selections', {
            bufferId: scratch.id,
            selection: {
              kind: 'setSelection',
              anchor: { line: 1, column: 7 },
              head: { line: 1, column: 12 },
            },
            window: { firstLine: 1, visibleRows: 20, viewId: 'audit-pane' },
          });
          const sel = await invoke('editor_get_selected_text', {
            bufferId: scratch.id,
            viewId: 'audit-pane',
          });
          const dupFrame = await invoke('editor_apply_multi_edit', {
            bufferId: scratch.id,
            operation: 'duplicateLine',
            window: { firstLine: 1, visibleRows: 20, viewId: 'audit-pane' },
          });
          const matches = await invoke('editor_search', {
            bufferId: scratch.id,
            query: 'hello',
            options: { caseSensitive: true, wholeWord: false, regex: false },
          });
          await invoke('editor_close_buffer', { bufferId: scratch.id });
          return {
            openProjectRoot,
            selectedText: sel.text ?? '',
            searchMatchCount: matches.length,
            derivedSubId,
            multiEditLines: dupFrame.totalLines ?? 0,
            localTrustCheckTrusted: Boolean(localTrust),
            localDangerousRejected,
          };
          `,
          {
            remotePath: remoteFixture.rootDir,
            filePath: remoteFixture.remoteNotePath,
            untrustedLocal: untrustedLocalDir,
          },
          15_000,
        );
        expect(routingChecks.openProjectRoot).toBe(remoteFixture.rootDir);
        expect(routingChecks.localTrustCheckTrusted).toBe(false);
        expect(routingChecks.localDangerousRejected).toBe(true);
        expect(routingChecks.derivedSubId).toBeGreaterThan(0);
        expect(routingChecks.selectedText).toBe('hello');
        expect(routingChecks.searchMatchCount).toBe(2);
        expect(routingChecks.multiEditLines).toBeGreaterThanOrEqual(2);
      } finally {
        removeDirBestEffort(untrustedLocalDir);
      }

      // 4. Open remote file, apply an UNSAVED edit (journaled locally), SIGKILL the live dc-server
      //    PID, verify lossless reconnect preserves the unsaved edit, then save to remote disk!
      const editPrep = await app.evalAsync<
        {
          readonly bufferId: string;
          readonly protectedDirtyBeforeKill: number;
          readonly serverPidBeforeKill: number;
        },
        { filePath: string }
      >(
        `
        const invoke = window.__TAURI_INTERNALS__.invoke;
        const opened = await invoke('editor_open_file', {
          path: args.filePath,
          initialText: null,
          detectEditorConfig: false,
        });
        const bufferId = opened.id;
        await invoke('editor_apply_edit', {
          bufferId,
          edit: {
            kind: 'insertText',
            text: '// EDITED_BEFORE_CRASH\\n',
          },
          window: { firstLine: 1, visibleRows: 20, viewId: 'primary' },
        });
        const status = await invoke('remote_connection_status');
        return {
          bufferId,
          protectedDirtyBeforeKill: status.protectedDirtyBuffers,
          serverPidBeforeKill: status.serverPid,
        };
        `,
        { filePath: remoteFixture.remoteNotePath },
      );

      expect(editPrep.protectedDirtyBeforeKill).toBeGreaterThanOrEqual(1);
      expect(editPrep.serverPidBeforeKill).toBeGreaterThan(0);

      // Confirm remote file on disk is still unmodified before save!
      expect(fs.readFileSync(remoteFixture.remoteNotePath, 'utf8')).not.toContain(
        'EDITED_BEFORE_CRASH',
      );

      // Kill the live dc-server child process abruptly with SIGKILL!
      process.kill(editPrep.serverPidBeforeKill, 'SIGKILL');

      // Wait for disconnect detection (Reconnect dialog or automatic lossless recovery),
      // trigger/await reconnect, verify a NEW server PID took over, check preserved buffer line 1,
      // and save the restored dirty buffer to remote disk!
      const recoveryResult = await app.evalAsync<
        {
          readonly sawReconnectOrDisconnected: boolean;
          readonly newServerPid: number | null;
          readonly restoredLine1: string;
          readonly savedSuccessfully: boolean;
        },
        { bufferId: string; oldPid: number }
      >(
        `
        const invoke = window.__TAURI_INTERNALS__.invoke;
        let sawReconnectOrDisconnected = false;
        const deadline = performance.now() + 25000;
        let newServerPid = null;

        while (performance.now() < deadline) {
          const dialog = document.querySelector('dialog.dc-rrc-dialog[open]');
          if (dialog) {
            sawReconnectOrDisconnected = true;
            const reconnectBtn = Array.from(dialog.querySelectorAll('footer button')).find((b) =>
              (b.textContent || '').includes('Reconnect Now'),
            );
            if (reconnectBtn && !reconnectBtn.disabled) {
              reconnectBtn.click();
            }
          }
          const st = await invoke('remote_connection_status');
          if (st.phase === 'disconnected' || st.phase === 'reconnecting') {
            sawReconnectOrDisconnected = true;
          }
          if (st.phase === 'connected' && st.serverPid && st.serverPid !== args.oldPid) {
            newServerPid = st.serverPid;
            break;
          }
          await new Promise((r) => setTimeout(r, 150));
        }

        if (!newServerPid) {
          throw new Error('Remote workspace did not recover with a new dc-server PID');
        }

        const frame = await invoke('editor_get_frame', {
          bufferId: args.bufferId,
          firstLine: 1,
          visibleRows: 10,
          firstCol: 0,
          visibleCols: 120,
          viewId: 'primary',
        });
        const restoredLine1 = frame.lines?.[0]?.text ?? '';

        await invoke('editor_save_file', {
          bufferId: args.bufferId,
          targetPath: null,
        });

        return {
          sawReconnectOrDisconnected,
          newServerPid,
          restoredLine1,
          savedSuccessfully: true,
        };
        `,
        { bufferId: editPrep.bufferId, oldPid: editPrep.serverPidBeforeKill },
      );

      expect(recoveryResult.sawReconnectOrDisconnected).toBe(true);
      expect(recoveryResult.newServerPid).toBeGreaterThan(0);
      expect(recoveryResult.newServerPid).not.toBe(editPrep.serverPidBeforeKill);
      expect(recoveryResult.restoredLine1).toContain('// EDITED_BEFORE_CRASH');
      expect(recoveryResult.savedSuccessfully).toBe(true);

      // Verify the unsaved edit survived SIGKILL + reconnect and was flushed cleanly to remote disk!
      const savedDiskContent = fs.readFileSync(remoteFixture.remoteNotePath, 'utf8');
      expect(savedDiskContent).toContain('// EDITED_BEFORE_CRASH');
      expect(savedDiskContent).toContain('export const remoteGreeting = "hello-remote";');

      // 5. Disconnect cleanly back to Local mode and verify status pill returns to "Local".
      const afterDisconnect = await app.evalAsync<{
        readonly statusKind: string;
        readonly pillText: string;
      }>(`
        const invoke = window.__TAURI_INTERNALS__.invoke;
        await invoke('remote_disconnect_workspace');
        const deadline = performance.now() + 8000;
        let pillText = '';
        while (performance.now() < deadline) {
          pillText = (document.querySelector('#dc-remote-status-pill')?.textContent || '').trim();
          if (pillText === 'Local') break;
          await new Promise((r) => setTimeout(r, 60));
        }
        const st = await invoke('remote_connection_status');
        return { statusKind: st.kind, pillText };
      `);

      const consoleErrors = await app.evalAsync<string[]>(
        `return Array.isArray(window.__dcE2eConsoleErrors) ? window.__dcE2eConsoleErrors : [];`,
      );
      expect(consoleErrors).toEqual([]);
      expect(afterDisconnect.statusKind).toBe('local');
      expect(afterDisconnect.pillText).toBe('Local');
    } finally {
      if (app) {
        await app.close();
      }
      localFixture.cleanup();
      remoteFixture.cleanup();
    }
  });
});
