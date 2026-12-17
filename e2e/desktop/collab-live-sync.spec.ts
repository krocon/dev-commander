import { expect, test } from '@playwright/test';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import { removeDirBestEffort } from './fixture-workspace';

/**
 * Prompt 028 Real Dual-Instance Tauri 2 Desktop E2E Verification:
 *
 * Launches TWO independent, real `dev-commander-ide` Tauri desktop processes:
 *   - Host A (`hostWs`, with `shared.ts`, `.env`, `.dccollabignore`, `private/internal.txt`)
 *   - Guest B (`guestWs`, completely isolated workspace & config dir)
 *
 * Verifies end-to-end over real encrypted WebSockets + Rust-to-Rust CRDT <-> Rope coupling:
 *   1. Host A opens `shared.ts`, starts encrypted Live Share session, generates `dc-collab://...#t=...&k=...`.
 *   2. Guest B joins via Host A's invite link; Host A explicitly approves Guest B as `ReadWrite`.
 *   3. Guest B opens `shared.ts` directly from Host A into `<dc-super-editor>`.
 *   4. Typing in Host A's editor appears LIVE in Guest B's editor DOM (0 `collab_send_ops` / `editor_get_text` IPCs),
 *      AND Host A's remote caret (`.se-remote-caret` + `.se-remote-flag`) is visibly rendered in Guest B!
 *   5. Typing in Guest B appears LIVE in Host A; Guest B saves via `editor_save_file`, which routes through
 *      Host A and writes the converged content atomically to `hostWs/shared.ts` on disk!
 *   6. Host A switches Guest B to `ReadOnly` -> Guest B editor becomes read-only, direct IPC edit/save is
 *      rejected by Host A, and disk/host content remains untouched!
 *   7. `.dccollabignore` & secret exclusion: Guest B cannot list, search, or open `.env`, `private/internal.txt`,
 *      or `.dccollabignore`.
 */

const INSTALL_IPC_TRACKER = `
if (!window.__dcCollabIpcLog) {
  window.__dcCollabIpcLog = [];
  window.__dcCollabIpcTraces = [];
  const origFetch = window.fetch.bind(window);
  window.fetch = async function(input, init) {
    const url = typeof input === 'string' ? input : (input && input.url ? input.url : '');
    // Tauri IPC endpoint: ipc://localhost/<cmd> on macOS/Linux, http://ipc.localhost/<cmd> on Windows.
    const m = /^(?:ipc:\\/\\/localhost|https?:\\/\\/ipc\\.localhost)\\/([^?]+)/.exec(url);
    if (m) {
      const cmd = decodeURIComponent(m[1]);
      window.__dcCollabIpcLog.push(cmd);
      if (cmd === 'editor_get_frame' || cmd === 'editor_get_text' || cmd === 'collab_send_ops') {
        const vp = document.getElementById('se-primary-viewport');
        const rect = vp ? vp.getBoundingClientRect() : null;
        window.__dcCollabIpcTraces.push({
          cmd,
          viewport: window.innerWidth + 'x' + window.innerHeight,
          editorRect: rect ? Math.round(rect.width) + 'x' + Math.round(rect.height) : null,
          stack: (new Error().stack || '').split('\\n').slice(1, 12).join(' | '),
        });
      }
    }
    return origFetch(input, init);
  };
}
window.__dcCollabIpcLog = [];
window.__dcCollabIpcTraces = [];
return true;
`;

async function waitForWorkbenchReady(app: DesktopAppSession): Promise<void> {
  await app.waitFor(
    `
    return Boolean(
      document.querySelector('dc-project-explorer') &&
      document.querySelector('button[aria-label="Live Share Collaboration"]')
    );
    `,
    {},
    30_000,
    200,
  );
}

async function openCollabPanel(app: DesktopAppSession): Promise<void> {
  await app.evalAsync(`
    const btn = document.querySelector('button[aria-label="Live Share Collaboration"]');
    if (!btn) throw new Error('Live Share right-stripe button not found');
    btn.click();
    return true;
  `);
  await app.waitFor(`return Boolean(document.querySelector('dc-collab-panel'));`, {}, 20_000, 150);
}

test.describe('Prompt 028: Dual-Instance Real Tauri Desktop Live Share E2E', () => {
  let hostWsDir = '';
  let guestWsDir = '';
  let hostApp: DesktopAppSession | null = null;
  let guestApp: DesktopAppSession | null = null;

  test.beforeEach(() => {
    hostWsDir = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), 'dc-p028-host-ws-')));
    guestWsDir = fs.realpathSync.native(
      fs.mkdtempSync(path.join(os.tmpdir(), 'dc-p028-guest-ws-')),
    );

    fs.writeFileSync(
      path.join(hostWsDir, 'package.json'),
      JSON.stringify({ name: 'collab-host-ws', version: '1.0.0' }, null, 2) + '\n',
      'utf8',
    );
    fs.writeFileSync(path.join(hostWsDir, 'shared.ts'), 'export const answer = 42;\n', 'utf8');
    fs.writeFileSync(path.join(hostWsDir, '.env'), 'TOP_SECRET_API_KEY=do-not-leak-999\n', 'utf8');
    fs.writeFileSync(path.join(hostWsDir, '.dccollabignore'), 'private/**\n', 'utf8');
    fs.mkdirSync(path.join(hostWsDir, 'private'), { recursive: true });
    fs.writeFileSync(
      path.join(hostWsDir, 'private', 'internal.txt'),
      'INTERNAL_SECRET_XYZ=hidden\n',
      'utf8',
    );

    fs.writeFileSync(
      path.join(guestWsDir, 'package.json'),
      JSON.stringify({ name: 'collab-guest-ws', version: '1.0.0' }, null, 2) + '\n',
      'utf8',
    );
    fs.writeFileSync(
      path.join(guestWsDir, 'local-readme.txt'),
      'Guest isolated workspace\n',
      'utf8',
    );
  });

  test.afterEach(async () => {
    if (guestApp) {
      await guestApp.close();
      guestApp = null;
    }
    if (hostApp) {
      await hostApp.close();
      hostApp = null;
    }
    if (hostWsDir) {
      removeDirBestEffort(hostWsDir);
    }
    if (guestWsDir) {
      removeDirBestEffort(guestWsDir);
    }
  });

  test('syncs live typing, remote caret, guest save via host, read-only enforcement, and .dccollabignore across two Tauri apps', async () => {
    test.setTimeout(180_000);

    // 1. Launch TWO completely separate real Tauri desktop apps (Host A + Guest B).
    [hostApp, guestApp] = await Promise.all([
      launchDesktopApp({ workspaceRoot: hostWsDir, trusted: true }),
      launchDesktopApp({ workspaceRoot: guestWsDir, trusted: true }),
    ]);

    await Promise.all([waitForWorkbenchReady(hostApp), waitForWorkbenchReady(guestApp)]);

    // 2. Host A opens `shared.ts` via Project Explorer double-click.
    await hostApp.waitFor(
      `
      const rows = Array.from(document.querySelectorAll('dc-project-explorer .tree-row, dc-project-explorer [role="treeitem"]'));
      return rows.some((r) => (r.textContent || '').includes('shared.ts'));
      `,
      {},
      20_000,
      200,
    );
    await hostApp.evalAsync(`
      const rows = Array.from(document.querySelectorAll('dc-project-explorer .tree-row, dc-project-explorer [role="treeitem"]'));
      const row = rows.find((r) => (r.textContent || '').includes('shared.ts'));
      if (!row) throw new Error('shared.ts row missing');
      row.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
      return true;
    `);
    await hostApp.waitFor(
      `
      const line1 = document.querySelector('dc-super-editor .se-row[data-line="1"] .se-code-line')?.textContent || '';
      return line1.includes('export const answer = 42;');
      `,
      {},
      20_000,
      150,
    );

    // 3. Host A opens Live Share panel & starts encrypted Localhost session.
    await openCollabPanel(hostApp);
    await hostApp.evalAsync(`
      const btn = document.querySelector('[data-testid="collab-start-host-btn"]');
      if (!btn) throw new Error('Start host button not found');
      btn.click();
      return true;
    `);

    const inviteLink = await hostApp.waitFor<string>(
      `
      const invoke = window.__TAURI_INTERNALS__?.invoke;
      if (!invoke) return '';
      const snap = await invoke('collab_get_snapshot', {});
      return snap && snap.inviteLink ? snap.inviteLink : '';
      `,
      {},
      15_000,
      200,
    );
    expect(inviteLink).toMatch(/^dc-collab:\/\/join\?.*#t=.*&k=/);

    // 4. Guest B opens Live Share panel, pastes Host A's E2EE invite link, and requests join.
    await openCollabPanel(guestApp);
    await guestApp.evalAsync(
      `
      const linkIn = document.querySelector('[data-testid="collab-guest-invite-input"]');
      const nameIn = document.querySelector('[data-testid="collab-guest-name-input"]');
      const joinBtn = document.querySelector('[data-testid="collab-join-guest-btn"]');
      if (!linkIn || !nameIn || !joinBtn) throw new Error('Guest join controls missing');
      linkIn.value = args.inviteLink;
      linkIn.dispatchEvent(new Event('input', { bubbles: true }));
      nameIn.value = 'GuestB';
      nameIn.dispatchEvent(new Event('input', { bubbles: true }));
      for (let i = 0; i < 40 && joinBtn.disabled; i += 1) {
        await new Promise((r) => setTimeout(r, 25));
      }
      if (joinBtn.disabled) throw new Error('Join button remained disabled');
      joinBtn.click();
      return true;
      `,
      { inviteLink },
    );

    // 5. Host A sees Guest B's pending approval banner and approves as ReadWrite.
    await hostApp.waitFor(
      `return Boolean(document.querySelector('[data-testid="collab-approve-rw-btn"]'));`,
      {},
      15_000,
      150,
    );
    await hostApp.evalAsync(`
      document.querySelector('[data-testid="collab-approve-rw-btn"]')?.click();
      return true;
    `);

    // 6. Guest B sees `shared.ts` in Shared Files and clicks it to open the Rust-synced buffer!
    await guestApp.waitFor(
      `return Boolean(document.querySelector('[data-testid="collab-shared-file-shared.ts"]'));`,
      {},
      15_000,
      150,
    );
    await guestApp.evalAsync(`
      document.querySelector('[data-testid="collab-shared-file-shared.ts"]')?.click();
      return true;
    `);
    await guestApp.waitFor(
      `
      const line1 = document.querySelector('dc-super-editor .se-row[data-line="1"] .se-code-line')?.textContent || '';
      return line1.includes('export const answer = 42;');
      `,
      {},
      15_000,
      150,
    );

    // Install IPC trackers on BOTH Host A & Guest B before live typing!
    await hostApp.evalAsync(INSTALL_IPC_TRACKER);
    await guestApp.evalAsync(INSTALL_IPC_TRACKER);

    // 7. Type in Host A's editor -> verify LIVE sync in Guest B + remote caret rendered!
    const hostIpcDuringTyping = await hostApp.evalAsync<string[]>(`
      const yieldTick = () => new Promise((resolve) => {
        const ch = new MessageChannel();
        ch.port1.onmessage = () => resolve();
        ch.port2.postMessage(null);
      });
      const textarea = document.querySelector('dc-super-editor textarea.se-ime-capture');
      if (!textarea) throw new Error('Host IME textarea missing');
      textarea.focus();
      window.__dcCollabIpcLog = [];
      for (const ch of 'LIVE_HOST_') {
        textarea.value = ch;
        textarea.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: ch }));
        await yieldTick();
        await yieldTick();
      }
      for (let i = 0; i < 6; i += 1) await yieldTick();
      return (window.__dcCollabIpcLog || []).slice();
    `);

    await guestApp.waitFor(
      `
      const line1 = document.querySelector('dc-super-editor .se-row[data-line="1"] .se-code-line')?.textContent || '';
      return line1.includes('LIVE_HOST_') && line1.includes('export const answer = 42;');
      `,
      {},
      15_000,
      150,
    );

    // Verify Host A's remote caret + name flag are rendered inside Guest B's SuperEditor!
    const guestRemoteCaretText = await guestApp.waitFor<string>(
      `
      const flag = document.querySelector('dc-super-editor .se-remote-caret .se-remote-flag');
      return flag ? (flag.textContent || '').trim() : '';
      `,
      {},
      10_000,
      150,
    );
    expect(guestRemoteCaretText.length).toBeGreaterThan(0);

    // Assert ZERO `collab_send_ops` and ZERO `editor_get_text` IPCs on BOTH apps during live sync!
    const guestIpcCmds = await guestApp.evalAsync<string[]>(
      `return window.__dcCollabIpcLog || [];`,
    );
    if (
      guestIpcCmds.includes('editor_get_frame') ||
      guestIpcCmds.includes('editor_get_text') ||
      guestIpcCmds.includes('collab_send_ops')
    ) {
      const guestTraces = await guestApp.evalAsync<unknown[]>(
        `return window.__dcCollabIpcTraces || [];`,
      );
      console.error('COLLAB_GUEST_IPC_TRACES=' + JSON.stringify(guestTraces));
    }
    expect(hostIpcDuringTyping).not.toContain('collab_send_ops');
    expect(guestIpcCmds).not.toContain('collab_send_ops');
    expect(hostIpcDuringTyping).not.toContain('editor_get_text');
    expect(guestIpcCmds).not.toContain('editor_get_text');
    expect(guestIpcCmds).not.toContain('editor_get_frame');

    // 8. Guest B types an edit -> appears LIVE in Host A -> Guest B saves via Host -> written to Host disk!
    await guestApp.evalAsync(`
      const yieldTick = () => new Promise((resolve) => {
        const ch = new MessageChannel();
        ch.port1.onmessage = () => resolve();
        ch.port2.postMessage(null);
      });
      const textarea = document.querySelector('dc-super-editor textarea.se-ime-capture');
      if (!textarea) throw new Error('Guest IME textarea missing');
      textarea.focus();
      for (const ch of 'GUEST_OK_') {
        textarea.value = ch;
        textarea.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: ch }));
        await yieldTick();
        await yieldTick();
      }
      return true;
    `);

    await hostApp.waitFor(
      `
      const line1 = document.querySelector('dc-super-editor .se-row[data-line="1"] .se-code-line')?.textContent || '';
      return line1.includes('GUEST_OK_') && line1.includes('LIVE_HOST_');
      `,
      {},
      15_000,
      150,
    );

    // Guest B saves its active synced buffer via real `editor_save_file` (routed to Host A!)
    const guestSaveRes = await guestApp.evalAsync<{ dirty: boolean; id: string }>(`
      const invoke = window.__TAURI_INTERNALS__.invoke;
      const bufs = await invoke('editor_list_buffers', {});
      const shared = bufs.find((b) => (b.path || '').includes('shared.ts') || b.title === 'shared.ts');
      if (!shared) throw new Error('Guest shared buffer not found');
      return invoke('editor_save_file', { bufferId: shared.id, targetPath: null });
    `);
    expect(guestSaveRes.dirty).toBe(false);

    const savedOnHostDisk = fs.readFileSync(path.join(hostWsDir, 'shared.ts'), 'utf8');
    expect(savedOnHostDisk).toContain('LIVE_HOST_');
    expect(savedOnHostDisk).toContain('GUEST_OK_');
    expect(savedOnHostDisk).toContain('export const answer = 42;');

    // 8b. Per-site local Undo across both live Tauri apps:
    //     Host A inserts a single token -> appears in Guest B -> Guest B inserts a token ->
    //     Host A presses Cmd/Ctrl+Z -> ONLY Host A's token is reverted while Guest B's token survives!
    await hostApp.evalAsync(`
      const textarea = document.querySelector('dc-super-editor textarea.se-ime-capture');
      if (!textarea) throw new Error('Host IME textarea missing');
      textarea.focus();
      textarea.value = 'HOST_UNDO_TOKEN_';
      textarea.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: 'HOST_UNDO_TOKEN_' }));
      return true;
    `);
    await guestApp.waitFor(
      `
      const line1 = document.querySelector('dc-super-editor .se-row[data-line="1"] .se-code-line')?.textContent || '';
      return line1.includes('HOST_UNDO_TOKEN_');
      `,
      {},
      10_000,
      100,
    );
    await guestApp.evalAsync(`
      const textarea = document.querySelector('dc-super-editor textarea.se-ime-capture');
      if (!textarea) throw new Error('Guest IME textarea missing');
      textarea.focus();
      textarea.value = 'GUEST_KEEP_';
      textarea.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: 'GUEST_KEEP_' }));
      return true;
    `);
    await hostApp.waitFor(
      `
      const line1 = document.querySelector('dc-super-editor .se-row[data-line="1"] .se-code-line')?.textContent || '';
      return line1.includes('GUEST_KEEP_');
      `,
      {},
      10_000,
      100,
    );
    // A rendered row only holds the columns that are on screen. Line 1 is long by now; in a
    // narrow window (the Windows CI display is 1024px wide) the editor scrolls it horizontally
    // and the row text starts mid-line. The undo result is therefore read from the buffer.
    const firstLineOfSharedBuffer = `
      const invoke = window.__TAURI_INTERNALS__.invoke;
      const bufs = await invoke('editor_list_buffers', {});
      const shared = bufs.find((b) => (b.path || '').includes('shared.ts') || b.title === 'shared.ts');
      const text = shared ? await invoke('editor_get_text', { bufferId: shared.id }) : '';
      const line1 = String(text).split('\\n')[0];
    `;
    const readFirstLines = async (): Promise<{ host: unknown; guest: unknown }> => {
      const script = `
        ${firstLineOfSharedBuffer}
        return {
          buffer: line1,
          renderedRow: document.querySelector('dc-super-editor .se-row[data-line="1"] .se-code-line')?.textContent || '',
          viewport: window.innerWidth + 'x' + window.innerHeight,
        };
      `;
      const [host, guest] = await Promise.all([
        hostApp.evalAsync<unknown>(script).catch((err: unknown) => `unavailable: ${String(err)}`),
        guestApp.evalAsync<unknown>(script).catch((err: unknown) => `unavailable: ${String(err)}`),
      ]);
      return { host, guest };
    };
    const beforeHostUndo = await readFirstLines();
    await hostApp.evalAsync(`
      const textarea = document.querySelector('dc-super-editor textarea.se-ime-capture');
      if (!textarea) throw new Error('Host IME textarea missing');
      textarea.focus();
      const isMac = navigator.platform.toLowerCase().includes('mac');
      textarea.dispatchEvent(new KeyboardEvent('keydown', {
        key: 'z',
        code: 'KeyZ',
        metaKey: isMac,
        ctrlKey: !isMac,
        bubbles: true,
        cancelable: true,
      }));
      return true;
    `);
    await Promise.all([
      guestApp.waitFor(
        `
        ${firstLineOfSharedBuffer}
        return !line1.includes('HOST_UNDO_TOKEN_') && line1.includes('GUEST_KEEP_');
        `,
        {},
        10_000,
        100,
      ),
      hostApp.waitFor(
        `
        ${firstLineOfSharedBuffer}
        return !line1.includes('HOST_UNDO_TOKEN_') && line1.includes('GUEST_KEEP_');
        `,
        {},
        10_000,
        100,
      ),
    ]).catch(async (err: unknown) => {
      // Says what the undo actually removed, on both sides.
      const afterHostUndo = await readFirstLines();
      throw new Error(
        `${String(err)}\n  line 1 before host undo: ${JSON.stringify(beforeHostUndo)}\n  line 1 after host undo: ${JSON.stringify(afterHostUndo)}`,
        { cause: err },
      );
    });

    // 9. Host A switches Guest B to ReadOnly -> Host blocks subsequent edits & saves!
    await hostApp.evalAsync(`
      const sel = document.querySelector('dc-collab-panel select[id^="dc-role-"]');
      if (!sel) throw new Error('Participant role select not found on host');
      sel.value = 'readOnly';
      sel.dispatchEvent(new Event('change', { bubbles: true }));
      return true;
    `);

    const guestBlocked = await guestApp.waitFor<{ editBlocked: boolean; saveBlocked: boolean }>(
      `
      const invoke = window.__TAURI_INTERNALS__.invoke;
      const bufs = await invoke('editor_list_buffers', {});
      const shared = bufs.find((b) => (b.path || '').includes('shared.ts') || b.title === 'shared.ts');
      if (!shared || !shared.readOnly) return null;
      let editBlocked = false;
      let saveBlocked = false;
      try {
        await invoke('editor_apply_edit', {
          bufferId: shared.id,
          edit: { kind: 'insertText', text: 'SHOULD_FAIL' },
          window: null,
        });
      } catch {
        editBlocked = true;
      }
      try {
        await invoke('editor_save_file', { bufferId: shared.id, targetPath: null });
      } catch {
        saveBlocked = true;
      }
      return { editBlocked, saveBlocked };
      `,
      {},
      12_000,
      200,
    );
    expect(guestBlocked.editBlocked).toBe(true);
    expect(guestBlocked.saveBlocked).toBe(true);
    expect(fs.readFileSync(path.join(hostWsDir, 'shared.ts'), 'utf8')).toBe(savedOnHostDisk);

    // 10. Verify `.dccollabignore` & secret exclusion on Guest B across list, search, and open!
    const secCheck = await guestApp.evalAsync<{
      files: string[];
      secretHits: unknown[];
      envBlocked: boolean;
      privateBlocked: boolean;
      ignoreBlocked: boolean;
    }>(`
      const invoke = window.__TAURI_INTERNALS__.invoke;
      const files = await invoke('collab_list_shared_workspace_files', {});
      const secretHits = await invoke('collab_search_shared_workspace', {
        query: 'SECRET',
        caseSensitive: false,
        regex: false,
        maxResults: 50,
      });
      const tryBlocked = async (p) => {
        try {
          await invoke('collab_open_shared_file', { filePath: p });
          return false;
        } catch {
          return true;
        }
      };
      return {
        files,
        secretHits,
        envBlocked: await tryBlocked('.env'),
        privateBlocked: await tryBlocked('private/internal.txt'),
        ignoreBlocked: await tryBlocked('.dccollabignore'),
      };
    `);

    expect(secCheck.files).toContain('shared.ts');
    expect(secCheck.files).not.toContain('.env');
    expect(secCheck.files).not.toContain('private/internal.txt');
    expect(secCheck.files).not.toContain('.dccollabignore');
    expect(secCheck.secretHits).toEqual([]);
    expect(secCheck.envBlocked).toBe(true);
    expect(secCheck.privateBlocked).toBe(true);
    expect(secCheck.ignoreBlocked).toBe(true);
  });
});
