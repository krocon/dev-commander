import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { expect, test } from '@playwright/test';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import { createTempFixtureWorkspace, removeDirBestEffort } from './fixture-workspace';

/**
 * Prompt 034 - Clone Repository in the real Tauri desktop build, against a local bare
 * repository (`file://`) and a loopback socket the test starts itself. No network, no accounts;
 * every folder is a temp folder and the app runs on the driver's isolated config directory.
 */

const git = (cwd: string, args: string[]): string =>
  execFileSync('git', args, { cwd, encoding: 'utf8' }).trim();

const norm = (p: string) => p.replace(/\\/g, '/');

function fileUrl(p: string): string {
  const s = norm(p);
  return s.startsWith('/') ? `file://${s}` : `file:///${s}`;
}

/** Bare repository with three commits (and a package.json, so it opens like a project). */
function createRemote(root: string, name: string): string {
  const work = path.join(root, `${name}-work`);
  fs.mkdirSync(work, { recursive: true });
  git(work, ['init', '-q', '-b', 'main']);
  for (const [k, v] of [
    ['user.email', 'clone-e2e@example.com'],
    ['user.name', 'Clone E2E'],
    ['commit.gpgsign', 'false'],
    ['core.autocrlf', 'false'],
  ]) {
    git(work, ['config', k, v]);
  }
  fs.writeFileSync(path.join(work, 'package.json'), '{ "name": "cloned-sample" }\n');
  git(work, ['add', '-A']);
  git(work, ['commit', '-q', '-m', 'c1']);
  for (const i of [2, 3]) {
    fs.writeFileSync(path.join(work, `notes-${i}.md`), `note ${i}\n`);
    git(work, ['add', '-A']);
    git(work, ['commit', '-q', '-m', `c${i}`]);
  }
  const bare = path.join(root, `${name}.git`);
  git(root, ['clone', '-q', '--bare', work, bare]);
  return bare;
}

const DIALOG_HELPERS = `
  const q = (id) => document.querySelector('[data-testid="' + id + '"]');
  const setValue = (id, value) => {
    const input = q(id);
    if (!input) throw new Error(id + ' missing');
    input.value = value;
    input.dispatchEvent(new Event('input', { bubbles: true }));
  };
`;

/** State of the clone dialog for failure messages (values, flags, messages, focus). */
const DIALOG_SNAPSHOT = `
  const q = (id) => document.querySelector('[data-testid="' + id + '"]');
  const v = (id) => (q(id) ? (q(id).value ?? q(id).textContent?.trim()) : null);
  return JSON.stringify({
    open: !!document.querySelector('dialog[open] [data-testid="clone-repository-dialog"]'),
    dialogs: Array.from(document.querySelectorAll('dialog[open]')).map((d) => d.textContent.trim().slice(0, 60)),
    url: v('clone-url-input'), dest: v('clone-destination-input'), depth: v('clone-depth'),
    depthDisabled: q('clone-depth')?.disabled, shallow: q('clone-shallow')?.checked,
    cloneDisabled: q('clone-confirm')?.disabled, urlMsg: v('clone-url-message'),
    destMsg: v('clone-destination-message'), notice: v('clone-notice'), error: v('clone-error'),
    progress: !!q('clone-progress'), done: !!q('clone-done'),
    active: document.activeElement?.getAttribute('data-testid') || document.activeElement?.tagName,
  });
`;

/** `app.waitFor` that reports the dialog state when the wait times out. */
async function waitDialog<T>(
  app: DesktopAppSession,
  body: string,
  args: Record<string, unknown>,
  timeoutMs: number,
): Promise<T> {
  try {
    return await app.waitFor<T>(body, args, timeoutMs);
  } catch (err) {
    const snapshot = await app.evalAsync<string>(DIALOG_SNAPSHOT).catch(() => 'n/a');
    throw new Error(`${String(err).slice(0, 300)}\n  clone dialog: ${snapshot}`);
  }
}

async function emitMenuAction(app: DesktopAppSession, id: string): Promise<void> {
  await app.evalAsync(
    `await window.__TAURI_INTERNALS__.invoke('plugin:event|emit', { event: 'dc://menu-action', payload: args.id });`,
    { id },
  );
}

/**
 * Sends the native menu event `git.clone` until the dialog is open: right after the boot the
 * menu listener of the WebView may not be registered yet.
 */
async function openFromNativeMenu(app: DesktopAppSession): Promise<void> {
  const deadline = Date.now() + 20_000;
  while (Date.now() < deadline) {
    await emitMenuAction(app, 'git.clone');
    // Rendered at all: the menu event arrived, so do not send it again; wait until it is shown.
    const rendered = await app
      .waitFor(
        `return !!document.querySelector('[data-testid="clone-repository-dialog"]');`,
        {},
        2_000,
      )
      .then(() => true)
      .catch(() => false);
    if (rendered) {
      await waitDialogOpen(app);
      return;
    }
  }
  throw new Error('the native menu entry git.clone never opened the dialog');
}

async function waitDialogOpen(app: DesktopAppSession): Promise<void> {
  await app.waitFor(
    // Really shown (`dialog[open]`), not just rendered.
    `${DIALOG_HELPERS} return !!document.querySelector('dialog[open] [data-testid="clone-url-input"]');`,
    {},
    15_000,
  );
}

/** Types a URL and, optionally, a destination; waits until Rust validated it. */
async function fillDialog(
  app: DesktopAppSession,
  url: string,
  destination?: string,
): Promise<void> {
  await app.evalAsync(`${DIALOG_HELPERS} setValue('clone-url-input', args.url);`, { url });
  if (destination !== undefined) {
    await app.evalAsync(
      `${DIALOG_HELPERS} setValue('clone-destination-input', args.destination);`,
      {
        destination,
      },
    );
  }
}

/** Records every progress phase label shown while the dialog is open. */
const RECORD_PROGRESS = `
  window.__dcClonePhases = [];
  const obs = new MutationObserver(() => {
    const phase = document.querySelector('[data-testid="clone-progress-phase"]')?.textContent?.trim();
    if (phase && window.__dcClonePhases.at(-1) !== phase) window.__dcClonePhases.push(phase);
  });
  obs.observe(document.body, { subtree: true, childList: true, characterData: true });
  window.__dcCloneObserver = obs;
  return true;
`;

test.describe('Prompt 034 - Clone Repository (real desktop build)', () => {
  test('Welcome screen -> clone -> project opens; shallow clone; not-empty target; unreleased target; cancel', async () => {
    test.setTimeout(240_000);
    const root = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), 'dc-e2e-clone-')));
    const bare = createRemote(root, 'remote src');
    // Base folder with space, umlaut, # and &: released through the pre-written grant file.
    const base = path.join(root, 'Klon Ü#&');
    fs.mkdirSync(base, { recursive: true });
    const unreleased = path.join(root, 'not-released');
    fs.mkdirSync(unreleased, { recursive: true });
    const urlsFile = path.join(root, 'opened-urls.txt');

    // A loopback socket that accepts and never answers: Git hangs in `Connecting`.
    const sockets: net.Socket[] = [];
    let connections = 0;
    let closedConnections = 0;
    const hanging = net.createServer((socket) => {
      connections += 1;
      sockets.push(socket);
      socket.on('close', () => {
        closedConnections += 1;
      });
      socket.on('error', () => undefined);
      // Flowing mode, so the end of the connection (the helper process is gone) is noticed.
      socket.resume();
    });
    await new Promise<void>((resolve) => hanging.listen(0, '127.0.0.1', resolve));
    const hangingPort = (hanging.address() as net.AddressInfo).port;

    let app: DesktopAppSession | null = null;
    try {
      app = await launchDesktopApp({
        initialConfigFiles: {
          'clone-destinations.json': JSON.stringify({ authorizedParents: [base] }),
          'ide_settings.json': JSON.stringify({ versionControl: { defaultCloneDirectory: base } }),
        },
        extraEnv: {
          DC_DESKTOP_E2E_CLONE_AUTHORIZE: 'deny',
          DC_DESKTOP_E2E_OPENED_URLS_FILE: urlsFile,
        },
      });
      expect(app.workspaceRoot).toBe('');
      expect(norm(app.configDir)).toContain('dc-e2e-cfg-');

      // ===== 0. First start without a workspace: the setup wizard opens on its own. Restpunkt 034:
      // `Git > Clone...` from the native menu asks before closing the wizard so user inputs are
      // not lost silently. Cancel keeps the wizard open; Confirm closes it and opens Clone.
      await app.waitFor(
        `return !!document.querySelector('dialog[open][data-testid="dc-onboarding-dialog"]');`,
        {},
        15_000,
      );
      const confirmDeadline = Date.now() + 20_000;
      while (Date.now() < confirmDeadline) {
        await emitMenuAction(app, 'git.clone');
        const prompted = await app
          .waitFor(
            `return !!document.querySelector('dialog[open] [data-testid="clone-confirm-close-onboarding-cancel"]');`,
            {},
            2_000,
          )
          .then(() => true)
          .catch(() => false);
        if (prompted) break;
      }
      // Wizard stays open while confirmation is shown, and Cancel leaves it open without opening Clone.
      await app.evalAsync(`${DIALOG_HELPERS} q('clone-confirm-close-onboarding-cancel').click();`);
      await app.waitFor(
        `return !!document.querySelector('dialog[open][data-testid="dc-onboarding-dialog"]') && !document.querySelector('[data-testid="clone-confirm-close-onboarding-dialog"]');`,
        {},
        10_000,
      );
      expect(
        await app.evalAsync<boolean>(
          `return !!document.querySelector('[data-testid="clone-repository-dialog"]');`,
        ),
      ).toBe(false);
      // Confirming closes the wizard and opens only Clone Repository (one modal at a time).
      await emitMenuAction(app, 'git.clone');
      await app.waitFor(
        `return !!document.querySelector('dialog[open] [data-testid="clone-confirm-close-onboarding-confirm"]');`,
        {},
        10_000,
      );
      await app.evalAsync(`${DIALOG_HELPERS} q('clone-confirm-close-onboarding-confirm').click();`);
      await waitDialogOpen(app);
      const modals = await app.evalAsync<string[]>(
        `return Array.from(document.querySelectorAll('dialog[open]')).map((d) => d.getAttribute('data-testid') || d.className);`,
      );
      expect(modals).toEqual(['dc-modal']);
      await app.evalAsync(`${DIALOG_HELPERS} q('clone-cancel').click();`);
      await app.waitFor(
        `return document.querySelectorAll('dialog[open]').length === 0;`,
        {},
        10_000,
      );

      // ===== 1. Welcome screen -> Clone Repository... -> focus in the URL field ============
      // Nothing covers the Welcome screen now, so the button is what a user can click.
      await app.evalAsync(
        `const b = document.querySelector('[data-testid="dc-welcome-clone-btn"]'); if (!b) throw new Error('no welcome button'); b.focus(); b.click();`,
      );
      await waitDialogOpen(app);
      // The URL field gets the focus on open and again once the defaults are loaded (one IPC
      // round trip), so wait for that state; on failure report where the focus is.
      let focus = { ok: false, active: '', open: false };
      const focusDeadline = Date.now() + 10_000;
      while (!focus.ok && Date.now() < focusDeadline) {
        focus = await app.evalAsync<{ ok: boolean; active: string; open: boolean }>(
          `const a = document.activeElement;
           return {
             ok: a?.getAttribute('data-testid') === 'clone-url-input',
             active: a ? a.tagName + '#' + (a.getAttribute('data-testid') || a.className || '') : 'none',
             open: !!document.querySelector('dialog[open] [data-testid="clone-repository-dialog"]'),
           };`,
        );
        if (!focus.ok) await new Promise((resolve) => setTimeout(resolve, 200));
      }
      expect(focus.ok, `focus is on ${focus.active}, dialog open: ${focus.open}`).toBe(true);

      // ===== 2. file:// URL -> Clone into is derived from the base folder =================
      await fillDialog(app, fileUrl(bare));
      const derived = await waitDialog<string>(
        app,
        `${DIALOG_HELPERS}
         const v = q('clone-destination-input')?.value || '';
         return v.replace(/\\\\/g, '/').endsWith('/remote src') && !q('clone-confirm')?.disabled ? v : false;`,
        {},
        15_000,
      );
      expect(norm(derived)).toBe(`${norm(base)}/remote src`);

      // ===== 3. Clone -> progress -> project opens with the repository's files ============
      await app.evalAsync(RECORD_PROGRESS);
      await app.evalAsync(`${DIALOG_HELPERS} q('clone-confirm').click();`);
      const target = path.join(base, 'remote src');
      await app.waitFor(
        `const t = document.querySelector('dc-project-explorer')?.textContent || '';
         return t.includes('notes-3.md') && t.includes('package.json');`,
        {},
        60_000,
      );
      const phases = await app.evalAsync<string[]>(
        `window.__dcCloneObserver?.disconnect(); return window.__dcClonePhases;`,
      );
      expect(phases.length, `progress phases: ${JSON.stringify(phases)}`).toBeGreaterThan(0);
      expect(git(target, ['rev-list', '--count', 'HEAD'])).toBe(
        git(bare, ['rev-list', '--count', 'HEAD']),
      );
      expect(git(target, ['rev-list', '--count', 'HEAD'])).toBe('3');
      // Not trusted silently: the normal trust question appears for the cloned folder.
      await app.waitFor(
        `return (document.querySelector('dc-workspace-trust-prompt')?.textContent || '').includes('remote src');`,
        {},
        15_000,
      );
      const trusted = await app.evalAsync<boolean>(
        `return await window.__TAURI_INTERNALS__.invoke('security_check_path_trusted', { folderPath: args.p });`,
        { p: target },
      );
      expect(trusted).toBe(false);
      await app.evalAsync(
        `Array.from(document.querySelectorAll('dc-workspace-trust-prompt .trust-prompt-btn')).find((b) => !b.classList.contains('trust-prompt-btn-primary'))?.click();`,
      );
      // Recent projects (isolated config dir) and URL history know the clone.
      const state = await app.evalAsync<{ recent: string[]; history: string[] }>(
        `const ws = await window.__TAURI_INTERNALS__.invoke('load_workspace_state');
         const history = await window.__TAURI_INTERNALS__.invoke('git_clone_url_history');
         return { recent: (ws.recentProjects || []).map((p) => p.rootPath), history };`,
      );
      expect(state.recent.map(norm)).toContain(norm(target));
      expect(state.history).toEqual([fileUrl(bare)]);
      expect(fs.existsSync(path.join(app.configDir, 'clone-url-history.json'))).toBe(true);

      // ===== 4. Shallow clone (depth 1) into another folder; native menu entry ============
      await openFromNativeMenu(app);
      const shallowTarget = path.join(base, 'shallow copy');
      await fillDialog(app, fileUrl(bare), shallowTarget);
      await app.evalAsync(
        `${DIALOG_HELPERS}
         const box = q('clone-shallow'); box.checked = true; box.dispatchEvent(new Event('change'));`,
      );
      await waitDialog(
        app,
        `${DIALOG_HELPERS} return q('clone-depth') && !q('clone-depth').disabled && q('clone-depth').value === '1' && !q('clone-confirm')?.disabled;`,
        {},
        15_000,
      );
      await app.evalAsync(`${DIALOG_HELPERS} q('clone-confirm').click();`);
      await waitDialog(app, `${DIALOG_HELPERS} return !!q('clone-done');`, {}, 60_000);
      expect(git(shallowTarget, ['rev-list', '--count', 'HEAD'])).toBe('1');
      expect(git(shallowTarget, ['rev-parse', '--is-shallow-repository'])).toBe('true');
      await app.evalAsync(`${DIALOG_HELPERS} q('clone-done-close').click();`);
      await waitDialog(app, `${DIALOG_HELPERS} return !q('clone-repository-dialog');`, {}, 10_000);

      // ===== 5. Same target again -> "not empty" at the field, Clone disabled =============
      const before = fs.readdirSync(shallowTarget).sort();
      const headBefore = git(shallowTarget, ['rev-parse', 'HEAD']);
      await openFromNativeMenu(app);
      await fillDialog(app, fileUrl(bare), shallowTarget);
      const notEmpty = await waitDialog<string>(
        app,
        `${DIALOG_HELPERS}
         const m = q('clone-destination-message')?.textContent || '';
         return m.includes('not empty') && q('clone-confirm')?.disabled ? m : false;`,
        {},
        15_000,
      );
      expect(notEmpty).toContain('already exists and is not empty');
      // Enter in the field does not start anything either.
      await app.evalAsync(
        `${DIALOG_HELPERS} q('clone-destination-input').dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));`,
      );
      expect(await app.evalAsync<boolean>(`${DIALOG_HELPERS} return !!q('clone-progress');`)).toBe(
        false,
      );
      expect(fs.readdirSync(shallowTarget).sort()).toEqual(before);
      expect(git(shallowTarget, ['rev-parse', 'HEAD'])).toBe(headBefore);

      // ===== 6. Target without release -> native confirmation denied -> nothing starts ====
      const deniedTarget = path.join(unreleased, 'repo');
      await fillDialog(app, fileUrl(bare), deniedTarget);
      await waitDialog(
        app,
        `${DIALOG_HELPERS} return (q('clone-destination-message')?.textContent || '').includes('ask you to allow') && !q('clone-confirm')?.disabled;`,
        {},
        15_000,
      );
      await app.evalAsync(`${DIALOG_HELPERS} q('clone-confirm').click();`);
      const notice = await waitDialog<string>(
        app,
        `${DIALOG_HELPERS} const n = q('clone-notice')?.textContent || ''; return n.includes('was not allowed') ? n : false;`,
        {},
        15_000,
      );
      expect(notice).toContain('not-released');
      expect(fs.existsSync(deniedTarget)).toBe(false);
      // The WebView cannot go around the dialog: the command itself refuses.
      const direct = await app.evalAsync<string>(
        `try {
           await window.__TAURI_INTERNALS__.invoke('git_clone_start', {
             options: { url: args.url, destination: args.dest },
             cloneId: 'e2e-direct',
             onProgress: '__CHANNEL__:' + window.__TAURI_INTERNALS__.transformCallback(() => {}),
           });
           return 'started';
         } catch (err) { return JSON.stringify(err); }`,
        { url: fileUrl(bare), dest: deniedTarget },
      );
      expect(direct).toContain('errors.clone.destinationNotAuthorized');
      expect(fs.existsSync(deniedTarget)).toBe(false);
      expect(fs.readdirSync(unreleased)).toEqual([]);

      // ===== Cancel while Git hangs on a loopback socket: process stopped, folder removed ==
      const cancelTarget = path.join(base, 'cancelled');
      await fillDialog(app, `http://127.0.0.1:${hangingPort}/slow.git`, cancelTarget);
      await waitDialog(
        app,
        `${DIALOG_HELPERS} return (q('clone-url-message')?.textContent || '').includes('Unencrypted') && !q('clone-confirm')?.disabled;`,
        {},
        15_000,
      );
      await app.evalAsync(`${DIALOG_HELPERS} q('clone-confirm').click();`);
      await waitDialog(app, `${DIALOG_HELPERS} return !!q('clone-progress');`, {}, 10_000);
      const deadline = Date.now() + 15_000;
      while (connections === 0 && Date.now() < deadline) {
        await new Promise((resolve) => setTimeout(resolve, 100));
      }
      expect(connections).toBeGreaterThan(0);
      expect(fs.existsSync(cancelTarget)).toBe(true);
      await app.evalAsync(`${DIALOG_HELPERS} q('clone-cancel-running').click();`);
      await waitDialog(
        app,
        `${DIALOG_HELPERS} return (q('clone-notice')?.textContent || '').includes('cancelled');`,
        {},
        20_000,
      );
      expect(fs.existsSync(cancelTarget)).toBe(false);
      const closeDeadline = Date.now() + 10_000;
      while (closedConnections < connections && Date.now() < closeDeadline) {
        await new Promise((resolve) => setTimeout(resolve, 100));
      }
      expect(closedConnections, 'the git-remote-http helper was stopped').toBe(connections);
    } finally {
      await app?.close();
      sockets.forEach((s) => s.destroy());
      hanging.close();
      removeDirBestEffort(root);
    }
  });

  test('with an open project, Git > Clone from the native menu attaches the clone to the workspace', async () => {
    test.setTimeout(180_000);
    const fixture = createTempFixtureWorkspace('dc-e2e-clone-attach-');
    const root = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), 'dc-e2e-clone2-')));
    const bare = createRemote(root, 'attach-src');
    const base = path.join(root, 'clones');
    fs.mkdirSync(base, { recursive: true });
    let app: DesktopAppSession | null = null;
    try {
      app = await launchDesktopApp({
        workspaceRoot: fixture.rootDir,
        initialConfigFiles: {
          'clone-destinations.json': JSON.stringify({ authorizedParents: [base] }),
        },
        extraEnv: { DC_DESKTOP_E2E_CLONE_AUTHORIZE: 'deny' },
      });
      // ===== 7. Native menu -> dialog -> completion state -> Attach to Workspace ==========
      await openFromNativeMenu(app);
      // Without a configured folder the default is the parent of the open project.
      await fillDialog(app, fileUrl(bare));
      const defaultDest = await waitDialog<string>(
        app,
        `${DIALOG_HELPERS} const v = q('clone-destination-input')?.value || ''; return v.replace(/\\\\/g, '/').endsWith('/attach-src') ? v : false;`,
        {},
        15_000,
      );
      expect(norm(defaultDest)).toBe(`${norm(path.dirname(fixture.rootDir))}/attach-src`);
      const attachTarget = path.join(base, 'attach-src');
      await fillDialog(app, fileUrl(bare), attachTarget);
      await waitDialog(app, `${DIALOG_HELPERS} return !q('clone-confirm')?.disabled;`, {}, 15_000);
      await app.evalAsync(`${DIALOG_HELPERS} q('clone-confirm').click();`);
      await waitDialog(app, `${DIALOG_HELPERS} return !!q('clone-done');`, {}, 60_000);
      const doneButtons = await app.evalAsync<string[]>(
        `return Array.from(document.querySelectorAll('.dc-clone-footer button')).map((b) => b.textContent.trim());`,
      );
      expect(doneButtons).toEqual(['Close', 'Attach to Workspace', 'Open']);
      await app.evalAsync(`${DIALOG_HELPERS} q('clone-done-attach').click();`);
      const open = await app.waitFor<string[]>(
        `const ws = await window.__TAURI_INTERNALS__.invoke('load_workspace_state');
         const roots = (ws.openProjects || []).map((p) => p.rootPath.replace(/\\\\/g, '/'));
         return roots.length === 2 ? roots : false;`,
        {},
        30_000,
      );
      expect(open).toContain(norm(attachTarget));
      expect(open).toContain(norm(fixture.rootDir));
      expect(git(attachTarget, ['rev-list', '--count', 'HEAD'])).toBe('3');
    } finally {
      await app?.close();
      fixture.cleanup();
      removeDirBestEffort(root);
    }
  });
});
