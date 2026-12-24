import { ChildProcess, execFileSync, spawn } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { REPO_ROOT, removeDirBestEffort } from './fixture-workspace';

export type DesktopDriverTransport = 'tauri-driver' | 'debug-bridge';

export interface LaunchDesktopAppOptions {
  /**
   * Workspace root passed as CLI argument so Dev Commander opens it via real Rust IPC. Omitted:
   * the app starts without a workspace and the driver waits for the Welcome screen.
   */
  readonly workspaceRoot?: string;
  /** Pre-seed trust for `workspaceRoot` inside the isolated temp config dir (default: true). */
  readonly trusted?: boolean;
  /** Optional explicit transport override (`tauri-driver` or `debug-bridge`). */
  readonly transport?: DesktopDriverTransport;
  /** Optional config files written into the isolated temp `configDir` before launching the app. */
  readonly initialConfigFiles?: Readonly<Record<string, string>>;
  /** Optional extra environment variables passed to the launched desktop process (undefined removes a key). */
  readonly extraEnv?: Readonly<Record<string, string | undefined>>;
  /**
   * Optional pre-created config directory to reuse across restarts. When provided,
   * `close()` does NOT remove this directory (caller owns cleanup).
   */
  readonly configDir?: string;
}

export interface DesktopWindow {
  readonly label: string;
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
}

/** What only the debug bridge can do (macOS, or `DC_DESKTOP_E2E_DRIVER=debug-bridge`). */
export interface DesktopWindows {
  /** `evalAsync` in another window; short, as a page that still loads never answers. */
  evalIn<TResult = unknown>(window: string, body: string, args?: unknown): Promise<TResult>;
  list(): Promise<readonly DesktopWindow[]>;
  /** Presses the close button of a window. */
  close(window: string): Promise<void>;
  /** Chooses an entry of the native menu. */
  menu(id: string): Promise<void>;
  /** Whether the app has ended by itself. */
  exited(): boolean;
}

export interface DesktopAppSession {
  readonly transport: DesktopDriverTransport;
  readonly configDir: string;
  /** Empty when the app was started without a workspace. */
  readonly workspaceRoot: string;
  /**
   * Executes an async JavaScript body inside the real Tauri desktop WebView and returns its JSON result.
   * Inside `body`, `args` is available as the serialized JSON argument passed in.
   */
  evalAsync<TResult = unknown, TArgs = Record<string, unknown>>(
    body: string,
    args?: TArgs,
    timeoutMs?: number,
  ): Promise<TResult>;
  /** Polls `body` inside the real WebView until it returns a truthy value. */
  waitFor<TResult = unknown, TArgs = Record<string, unknown>>(
    body: string,
    args?: TArgs,
    timeoutMs?: number,
    intervalMs?: number,
  ): Promise<TResult>;
  /** Absent with `tauri-driver`. */
  readonly windows?: DesktopWindows;
  /** Cleanly exits the Tauri app and removes its isolated temporary config directory. */
  close(): Promise<void>;
}

export function resolveDesktopDebugBinary(): string {
  const binName = process.platform === 'win32' ? 'dev-commander-ide.exe' : 'dev-commander-ide';
  const candidate = path.join(REPO_ROOT, 'target/debug', binName);
  if (!fs.existsSync(candidate)) {
    throw new Error(
      `Desktop debug binary not found at ${candidate}. Run \`pnpm test:e2e:desktop\` (which builds \`cargo build -p dev-commander-ide --features desktop-e2e\`).`,
    );
  }
  return candidate;
}

function hasTauriDriverOnPath(): boolean {
  try {
    execFileSync(process.platform === 'win32' ? 'where' : 'which', ['tauri-driver'], {
      stdio: 'ignore',
    });
    return true;
  } catch {
    return false;
  }
}

export function resolveTransport(explicit?: DesktopDriverTransport): DesktopDriverTransport {
  const fromEnv = process.env['DC_DESKTOP_E2E_DRIVER'];
  if (explicit) return explicit;
  if (fromEnv === 'tauri-driver' || fromEnv === 'debug-bridge') return fromEnv;
  if (process.platform === 'darwin') {
    // Apple safaridriver does not support embedded WKWebView; use the debug-only loopback bridge.
    return 'debug-bridge';
  }
  return hasTauriDriverOnPath() ? 'tauri-driver' : 'debug-bridge';
}

async function allocateFreePort(): Promise<number> {
  return new Promise((resolve, reject) => {
    const server = net.createServer();
    server.unref();
    server.on('error', reject);
    server.listen(0, '127.0.0.1', () => {
      const addr = server.address();
      const port = typeof addr === 'object' && addr ? addr.port : 0;
      server.close(() => resolve(port));
    });
  });
}

async function sleep(ms: number): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, ms));
}

type EvalAsync = <TResult, TArgs>(
  body: string,
  args?: TArgs,
  timeoutMs?: number,
) => Promise<TResult>;

/**
 * Collects uncaught errors, unhandled rejections and `console.error` output of the WebView in
 * `window.__dcE2eErrors`, so a later `waitFor` timeout can report why the UI never got there.
 */
const INSTALL_ERROR_LOG_SCRIPT = `
  if (!Array.isArray(window.__dcE2eErrors)) {
    const log = [];
    window.__dcE2eErrors = log;
    const push = (kind, detail) => {
      let text;
      try {
        text = detail instanceof Error ? detail.message : typeof detail === 'string' ? detail : JSON.stringify(detail);
      } catch {
        text = String(detail);
      }
      log.push(kind + ': ' + String(text).slice(0, 400));
      if (log.length > 20) log.shift();
    };
    window.addEventListener('error', (event) => push('error', event.error || event.message));
    window.addEventListener('unhandledrejection', (event) => push('unhandledrejection', event.reason));
    const originalConsoleError = console.error.bind(console);
    console.error = (...items) => {
      push('console.error', items.length === 1 ? items[0] : items.map((item) => (item instanceof Error ? item.message : String(item))).join(' '));
      originalConsoleError(...items);
    };
  }
  return true;
`;

const PAGE_DIAGNOSTICS_SCRIPT = `
  const text = (document.body?.innerText || '').replace(/\\s+/g, ' ').trim();
  return {
    url: location.href,
    viewport: window.innerWidth + 'x' + window.innerHeight,
    errors: Array.isArray(window.__dcE2eErrors) ? window.__dcE2eErrors.slice(-8) : [],
    text: text.slice(0, 1500),
  };
`;

/** Best-effort page snapshot for timeout messages, so a CI log explains itself. */
async function describePage(evalAsync: EvalAsync): Promise<string> {
  try {
    const page = await evalAsync<
      { url: string; viewport: string; errors: string[]; text: string },
      null
    >(PAGE_DIAGNOSTICS_SCRIPT, null, 5_000);
    return `\n  page: ${page.url} (viewport ${page.viewport})\n  webview errors: ${JSON.stringify(page.errors)}\n  visible text: ${page.text}`;
  } catch (err) {
    return `\n  (page diagnostics unavailable: ${String(err).slice(0, 300)})`;
  }
}

/** Polls `body` inside the WebView until it returns a truthy value (shared by both transports). */
async function pollUntilTruthy<TResult, TArgs>(
  evalAsync: EvalAsync,
  body: string,
  args: TArgs | undefined,
  timeoutMs: number,
  intervalMs: number,
): Promise<TResult> {
  const deadline = Date.now() + timeoutMs;
  let lastErr: unknown = null;
  while (Date.now() < deadline) {
    try {
      const res = await evalAsync<TResult, TArgs>(body, args, Math.min(10_000, timeoutMs));
      if (res) return res;
    } catch (err) {
      lastErr = err;
    }
    await sleep(intervalMs);
  }
  throw new Error(
    `Desktop waitFor timed out after ${timeoutMs}ms${lastErr ? ` (last error: ${String(lastErr)})` : ''}${await describePage(evalAsync)}`,
  );
}

async function waitForProcessExit(child: ChildProcess, timeoutMs: number): Promise<void> {
  if (child.exitCode !== null || child.killed) return;
  await new Promise<void>((resolve) => {
    const timer = setTimeout(() => {
      try {
        child.kill('SIGKILL');
      } catch {
        // ignore
      }
      resolve();
    }, timeoutMs);
    child.once('exit', () => {
      clearTimeout(timer);
      resolve();
    });
  });
}

interface WindowsProcess {
  readonly pid: number;
  readonly parentPid: number;
  readonly startedMs: number;
}

/** Every running process with its start time (Windows only, empty elsewhere). */
function listWindowsProcesses(): WindowsProcess[] {
  if (process.platform !== 'win32') return [];
  try {
    const out = execFileSync(
      'powershell.exe',
      [
        '-NoProfile',
        '-NonInteractive',
        '-Command',
        'Get-CimInstance Win32_Process | Where-Object { $_.CreationDate } | ForEach-Object { "$($_.ProcessId) $($_.ParentProcessId) $(([DateTimeOffset]$_.CreationDate).ToUnixTimeMilliseconds())" }',
      ],
      { encoding: 'utf8', timeout: 20_000, windowsHide: true },
    );
    return out
      .split(/\r?\n/)
      .map((line) => line.trim().split(/\s+/).map(Number))
      .filter((cols) => cols.length === 3 && cols.every(Number.isInteger))
      .map(([pid, parentPid, startedMs]) => ({ pid, parentPid, startedMs }));
  } catch {
    return [];
  }
}

/**
 * All descendants of `roots` in `processes`.
 *
 * Windows reuses PIDs and never updates a process's parent PID, so a parent PID alone can point to
 * an unrelated, younger process. A real child never starts before its parent.
 */
function descendantsOf(
  roots: readonly WindowsProcess[],
  processes: readonly WindowsProcess[],
): WindowsProcess[] {
  const found = new Map<number, WindowsProcess>();
  const queue = [...roots];
  for (let parent = queue.shift(); parent; parent = queue.shift()) {
    for (const child of processes) {
      const isChild = child.parentPid === parent.pid && child.startedMs >= parent.startedMs;
      if (!isChild || child.pid === parent.pid || found.has(child.pid)) continue;
      found.set(child.pid, child);
      queue.push(child);
    }
  }
  return [...found.values()];
}

/**
 * Every live descendant of `rootPid` (Windows only, empty elsewhere).
 *
 * Windows neither signals nor reaps the children of a terminated process: language servers,
 * shells and agent subprocesses started by the app survive it and keep the fixture workspace
 * locked. The tree has to be recorded while the app is still running, because afterwards the
 * orphans can no longer be reached from the driver's PID.
 */
function listWindowsDescendants(rootPid: number | undefined): WindowsProcess[] {
  if (process.platform !== 'win32' || !rootPid) return [];
  const processes = listWindowsProcesses();
  return descendantsOf(
    processes.filter((p) => p.pid === rootPid),
    processes,
  );
}

/**
 * Force-terminates the recorded processes that still run and whatever they spawned (Windows only).
 *
 * A PID is only killed if it still belongs to the recorded process; by now it may have been handed
 * to another one, such as the test runner. For the same reason `taskkill /T` is not used: it walks
 * the tree by parent PID alone.
 */
function killWindowsProcesses(recorded: readonly WindowsProcess[]): void {
  if (process.platform !== 'win32' || recorded.length === 0) return;
  const processes = listWindowsProcesses();
  const alive = processes.filter((p) =>
    recorded.some((r) => r.pid === p.pid && r.startedMs === p.startedMs),
  );
  const targets = new Set([...alive, ...descendantsOf(alive, processes)].map((p) => p.pid));
  if (targets.size === 0) return;
  try {
    execFileSync('taskkill', ['/F', ...[...targets].flatMap((pid) => ['/PID', String(pid)])], {
      stdio: 'ignore',
      timeout: 20_000,
      windowsHide: true,
    });
  } catch {
    // taskkill exits non-zero as soon as one PID is already gone; that is the normal case.
  }
}

function mergeProcessEnv(
  base: NodeJS.ProcessEnv,
  extra?: Readonly<Record<string, string | undefined>>,
): NodeJS.ProcessEnv {
  const merged: NodeJS.ProcessEnv = { ...base };
  const localBinDir = path.join(REPO_ROOT, 'node_modules', '.bin');
  if (fs.existsSync(localBinDir)) {
    const existingPath = merged['PATH'] ?? merged['Path'] ?? '';
    const sep = path.delimiter;
    const parts = existingPath.split(sep).filter(Boolean);
    if (!parts.includes(localBinDir)) {
      merged['PATH'] = existingPath ? `${localBinDir}${sep}${existingPath}` : localBinDir;
    }
  }
  if (extra) {
    for (const [key, val] of Object.entries(extra)) {
      if (val === undefined) {
        delete merged[key];
      } else {
        merged[key] = val;
      }
    }
  }
  return merged;
}

async function launchViaDebugBridge(
  binaryPath: string,
  configDir: string,
  opts: LaunchDesktopAppOptions,
): Promise<DesktopAppSession> {
  const token = crypto.randomBytes(24).toString('hex');
  const env: NodeJS.ProcessEnv = {
    ...mergeProcessEnv(process.env, opts.extraEnv),
    DC_DESKTOP_E2E_TOKEN: token,
    DC_DESKTOP_E2E_CONFIG_DIR: configDir,
  };
  applyWorkspaceEnv(env, opts);

  const child = spawn(binaryPath, opts.workspaceRoot ? [opts.workspaceRoot] : [], {
    env,
    stdio: ['ignore', 'pipe', 'pipe'],
  });

  const stderrLines: string[] = [];
  child.stderr?.on('data', (chunk: Buffer) => {
    stderrLines.push(chunk.toString('utf8'));
  });

  const port = await new Promise<number>((resolve, reject) => {
    let stdoutBuf = '';
    const timer = setTimeout(() => {
      child.kill('SIGKILL');
      reject(
        new Error(
          `Timed out waiting for DC_DESKTOP_E2E_READY from ${binaryPath}.\nStderr:\n${stderrLines.join('')}`,
        ),
      );
    }, 30_000);

    child.once('exit', (code) => {
      clearTimeout(timer);
      reject(
        new Error(
          `Desktop app exited prematurely (code=${code}) before DC_DESKTOP_E2E_READY.\nStderr:\n${stderrLines.join('')}`,
        ),
      );
    });

    child.stdout?.on('data', (chunk: Buffer) => {
      stdoutBuf += chunk.toString('utf8');
      const match = /DC_DESKTOP_E2E_READY=(\{[^\n]+\})/.exec(stdoutBuf);
      if (match) {
        clearTimeout(timer);
        try {
          const parsed = JSON.parse(match[1]) as { port: number };
          resolve(parsed.port);
        } catch (err) {
          reject(err);
        }
      }
    });
  });

  const baseUrl = `http://127.0.0.1:${port}`;

  const post = async (route: string, body: unknown): Promise<Response> => {
    const res = await fetch(`${baseUrl}/${route}`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        'x-e2e-token': token,
      },
      body: JSON.stringify(body),
    });
    if (!res.ok) {
      throw new Error(`Desktop bridge /${route} HTTP ${res.status}: ${await res.text()}`);
    }
    return res;
  };

  const evalIn = async <TResult>(
    window: string,
    body: string,
    args?: unknown,
    timeoutMs = 30_000,
  ): Promise<TResult> => {
    const script = `const args = ${JSON.stringify(args ?? null)};\n${body}`;
    const res = await post('eval', { script, timeoutMs, window });
    const data = (await res.json()) as { ok: boolean; value?: TResult; error?: string | null };
    if (!data.ok) {
      throw new Error(`Desktop WebView eval error: ${data.error ?? 'unknown error'}`);
    }
    return data.value as TResult;
  };
  const evalAsync: EvalAsync = (body, args, timeoutMs) => evalIn('main', body, args, timeoutMs);

  const windowRequest = async <TResult>(request: object): Promise<TResult> => {
    const res = await post('window', request);
    const data = (await res.json()) as { ok: boolean; value?: TResult; error?: string };
    if (!data.ok) {
      throw new Error(`Desktop bridge /window: ${data.error ?? 'failed'}`);
    }
    return data.value as TResult;
  };

  const session: DesktopAppSession = {
    transport: 'debug-bridge',
    configDir,
    workspaceRoot: opts.workspaceRoot ?? '',
    evalAsync,
    windows: {
      evalIn: (window, body, args) => evalIn(window, body, args, 2_000),
      list: () => windowRequest({ action: 'list' }),
      close: (window) => windowRequest({ action: 'close', window }),
      menu: (id) => windowRequest({ action: 'menu', id }),
      exited: () => child.exitCode !== null,
    },
    waitFor: <TResult, TArgs>(
      body: string,
      args?: TArgs,
      timeoutMs = 30_000,
      intervalMs = 200,
    ): Promise<TResult> =>
      pollUntilTruthy<TResult, TArgs>(evalAsync, body, args, timeoutMs, intervalMs),
    close: async () => {
      const descendants = listWindowsDescendants(child.pid);
      try {
        await fetch(`${baseUrl}/quit`, {
          method: 'POST',
          headers: { 'x-e2e-token': token },
          signal: AbortSignal.timeout(3_000),
        });
      } catch {
        // ignore if already closing
      }
      await waitForProcessExit(child, 5_000);
      killWindowsProcesses(descendants);
      if (!opts.configDir) {
        removeDirBestEffort(configDir);
      }
    },
  };

  await waitForWorkbenchBoot(session, Boolean(opts.workspaceRoot));
  return session;
}

async function launchViaTauriDriver(
  binaryPath: string,
  configDir: string,
  opts: LaunchDesktopAppOptions,
): Promise<DesktopAppSession> {
  const driverPort = await allocateFreePort();
  const nativePort = await allocateFreePort();
  const env: NodeJS.ProcessEnv = {
    ...mergeProcessEnv(process.env, opts.extraEnv),
    DC_DESKTOP_E2E_CONFIG_DIR: configDir,
  };
  // msedgedriver does not hand `tauri:options.args` to the app as plain argv, so the
  // workspace root also travels through the environment (read by the E2E harness).
  applyWorkspaceEnv(env, opts);

  const driver = spawn(
    'tauri-driver',
    ['--port', String(driverPort), '--native-port', String(nativePort)],
    {
      env,
      stdio: ['ignore', 'pipe', 'pipe'],
    },
  );

  const driverErr: string[] = [];
  driver.stderr?.on('data', (c: Buffer) => driverErr.push(c.toString('utf8')));

  const baseUrl = `http://127.0.0.1:${driverPort}`;

  // Wait for tauri-driver HTTP server to accept connections
  const readyDeadline = Date.now() + 20_000;
  let driverReady = false;
  while (Date.now() < readyDeadline) {
    try {
      const res = await fetch(`${baseUrl}/status`);
      if (res.ok) {
        driverReady = true;
        break;
      }
    } catch {
      // retry
    }
    await sleep(150);
  }
  if (!driverReady) {
    driver.kill('SIGKILL');
    throw new Error(`tauri-driver failed to start on port ${driverPort}.\n${driverErr.join('')}`);
  }

  // Create W3C WebDriver session launching the real Tauri debug binary
  const createRes = await fetch(`${baseUrl}/session`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      capabilities: {
        alwaysMatch: {
          'tauri:options': {
            application: binaryPath,
            args: opts.workspaceRoot ? [opts.workspaceRoot] : [],
          },
        },
      },
    }),
  });
  if (!createRes.ok) {
    driver.kill('SIGKILL');
    throw new Error(
      `tauri-driver POST /session failed (${createRes.status}): ${await createRes.text()}`,
    );
  }
  const createJson = (await createRes.json()) as {
    value?: { sessionId?: string };
    sessionId?: string;
  };
  const sessionId = createJson.value?.sessionId ?? createJson.sessionId;
  if (!sessionId) {
    driver.kill('SIGKILL');
    throw new Error(`tauri-driver returned no sessionId: ${JSON.stringify(createJson)}`);
  }

  // Increase async script timeout to 45s for real Rust IPC operations
  await fetch(`${baseUrl}/session/${sessionId}/timeouts`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ script: 45_000 }),
  }).catch(() => {});

  const evalAsync = async <TResult, TArgs>(
    body: string,
    args?: TArgs,
    timeoutMs = 30_000,
  ): Promise<TResult> => {
    await fetch(`${baseUrl}/session/${sessionId}/timeouts`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ script: timeoutMs }),
    }).catch(() => {});

    const script = `
      const __wdDone = arguments[arguments.length - 1];
      const args = ${JSON.stringify(args ?? null)};
      (async () => {
        try {
          const __val = await (async () => {\n${body}\n})();
          __wdDone({ ok: true, value: __val === undefined ? null : __val });
        } catch (err) {
          let msg;
          if (err instanceof Error) {
            // WebKit's \`stack\` holds frames only (V8 prefixes it with "Name: message"), so keep
            // the message explicitly or the failure reason is lost on WebKitGTK runners.
            const head = (err.name || 'Error') + ': ' + err.message;
            const stack = typeof err.stack === 'string' ? err.stack : '';
            msg = stack.includes(head) ? stack : stack ? head + '\\n' + stack : head;
          } else if (typeof err === 'object' && err !== null) {
            try { msg = JSON.stringify(err); } catch { msg = String(err); }
          } else {
            msg = String(err);
          }
          __wdDone({ ok: false, error: msg });
        }
      })();
    `;
    const res = await fetch(`${baseUrl}/session/${sessionId}/execute/async`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ script, args: [] }),
    });
    if (!res.ok) {
      throw new Error(`WebDriver execute/async HTTP ${res.status}: ${await res.text()}`);
    }
    const json = (await res.json()) as {
      value?: { ok?: boolean; value?: TResult; error?: string; message?: string };
    };
    const payload = json.value;
    if (!payload || payload.ok !== true) {
      throw new Error(
        `WebDriver eval error: ${payload?.error ?? payload?.message ?? JSON.stringify(json)}`,
      );
    }
    return payload.value as TResult;
  };

  const session: DesktopAppSession = {
    transport: 'tauri-driver',
    configDir,
    workspaceRoot: opts.workspaceRoot ?? '',
    evalAsync,
    waitFor: <TResult, TArgs>(
      body: string,
      args?: TArgs,
      timeoutMs = 30_000,
      intervalMs = 250,
    ): Promise<TResult> =>
      pollUntilTruthy<TResult, TArgs>(evalAsync, body, args, timeoutMs, intervalMs),
    close: async () => {
      // tauri-driver -> native WebDriver -> app -> language servers / shells / agents.
      const descendants = listWindowsDescendants(driver.pid);
      try {
        await fetch(`${baseUrl}/session/${sessionId}`, {
          method: 'DELETE',
          signal: AbortSignal.timeout(5_000),
        });
      } catch {
        // ignore
      }
      try {
        driver.kill('SIGTERM');
      } catch {
        // ignore
      }
      await waitForProcessExit(driver, 5_000);
      killWindowsProcesses(descendants);
      if (!opts.configDir) {
        removeDirBestEffort(configDir);
      }
    },
  };

  await waitForWorkbenchBoot(session, Boolean(opts.workspaceRoot));
  return session;
}

/** The workspace (unless started without one) must no longer be set as a launch argument. */
function applyWorkspaceEnv(env: NodeJS.ProcessEnv, opts: LaunchDesktopAppOptions): void {
  delete env['DC_DESKTOP_E2E_WORKSPACE_ROOT'];
  delete env['DC_DESKTOP_E2E_TRUSTED_ROOT'];
  if (!opts.workspaceRoot) {
    return;
  }
  env['DC_DESKTOP_E2E_WORKSPACE_ROOT'] = opts.workspaceRoot;
  if (opts.trusted !== false) {
    env['DC_DESKTOP_E2E_TRUSTED_ROOT'] = opts.workspaceRoot;
  }
}

async function waitForWorkbenchBoot(
  session: DesktopAppSession,
  withWorkspace: boolean,
): Promise<void> {
  // Wait for Angular workbench shell AND real Tauri internals AND initial workspace tree load,
  // or for the Welcome screen when the app was started without a workspace.
  await session.waitFor(
    `
      const hasTauri = typeof window.__TAURI_INTERNALS__?.invoke === 'function';
      const hasWorkbench = !!document.querySelector('.workbench');
      if (!args.withWorkspace) {
        return hasTauri && hasWorkbench && !!document.querySelector('.welcome-screen');
      }
      const hasExplorer = !!document.querySelector('dc-project-explorer');
      const treeText = document.querySelector('dc-project-explorer')?.textContent ?? '';
      return hasTauri && hasWorkbench && hasExplorer && treeText.includes('package.json');
    `,
    { withWorkspace },
    30_000,
    250,
  );
  await session.evalAsync(INSTALL_ERROR_LOG_SCRIPT).catch(() => undefined);
}

/**
 * Launches the real compiled Tauri 2 desktop binary (`dev-commander-ide`) against an isolated
 * temp config directory and the given fixture workspace root.
 */
export async function launchDesktopApp(opts: LaunchDesktopAppOptions): Promise<DesktopAppSession> {
  const binaryPath = resolveDesktopDebugBinary();
  // Native realpath: resolves symlinks and expands Windows 8.3 short names (`RUNNER~1`).
  const configDir = opts.configDir
    ? fs.realpathSync.native(opts.configDir)
    : fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), 'dc-e2e-cfg-')));
  if (opts.initialConfigFiles) {
    for (const [relName, content] of Object.entries(opts.initialConfigFiles)) {
      const target = path.join(configDir, relName);
      fs.mkdirSync(path.dirname(target), { recursive: true });
      fs.writeFileSync(target, content, 'utf8');
    }
  }
  const transport = resolveTransport(opts.transport);

  const startedAt = Date.now();
  const session =
    transport === 'tauri-driver'
      ? await launchViaTauriDriver(binaryPath, configDir, opts)
      : await launchViaDebugBridge(binaryPath, configDir, opts);
  reportSlowLaunch(Date.now() - startedAt);
  return session;
}

let slowLaunchReported = false;

/**
 * A start takes a few seconds. One that takes much longer still passes, so nothing else would
 * point at it: on a new runner image every launch waited 30 s for a D-Bus activation timeout
 * and the suite ran 24 instead of 4 minutes. Reported once per worker, as a CI annotation.
 */
function reportSlowLaunch(elapsedMs: number): void {
  if (elapsedMs < 15_000 || slowLaunchReported) {
    return;
  }
  slowLaunchReported = true;
  const message = `The desktop app took ${Math.round(elapsedMs / 1000)} s to start (driver, window and workbench); a normal start takes a few seconds.`;
  console.warn(
    process.env['GITHUB_ACTIONS'] ? `::warning title=Slow desktop app start::${message}` : message,
  );
}
