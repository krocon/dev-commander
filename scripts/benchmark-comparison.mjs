#!/usr/bin/env node
/**
 * Reproducible Dev Commander Comparison Benchmark Suite (`node scripts/benchmark-comparison.mjs`)
 *
 * Measures real, unedited metrics on this host across the three reference projects required by
 * Prompt 030 (Section 2.B):
 *   1. Large TypeScript Monorepo (this repository, opened read-only with isolated temp config)
 *   2. Rust Workspace (this 31-member Cargo workspace, plus minimal temp Rust diagnostic fixture)
 *   3. Realistic Python Service Fixture (40-module FastAPI-style service generated in os.tmpdir())
 *
 * Options:
 *   --runs=N            Number of cold-start / search iterations per project (default: 3)
 *   --soak-minutes=N    Optional idle memory soak duration in minutes (default: 0 = skipped)
 *   --json-out=PATH     Write structured JSON results to PATH
 *   --skip-perf-gate    Skip running `pnpm perf:gate` (default: run and record)
 *
 * Honesty policy:
 *   - Competitor IDEs (VS Code, Zed, WebStorm, IntelliJ IDEA) are detected READ-ONLY; this script
 *     never launches them into user profiles and never fabricates competitor numbers.
 *   - Missing external LSP binaries (e.g., basedpyright/pyright/ruff) are reported honestly as
 *     unavailable rather than simulated.
 */

import { execFileSync, spawn } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { performance } from 'node:perf_hooks';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { captureWebKitXpcBaseline, measureProcessTreeRssMb } from './macos-rss.mjs';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, '..');

function parseArgs(argv) {
  const getVal = (prefix) => {
    const found = argv.find((a) => a.startsWith(prefix));
    return found ? found.slice(prefix.length) : null;
  };
  return {
    runs: Math.max(1, Number.parseInt(getVal('--runs=') ?? '3', 10) || 3),
    soakMinutes: Math.max(0, Number.parseInt(getVal('--soak-minutes=') ?? '0', 10) || 0),
    jsonOut: getVal('--json-out='),
    skipPerfGate: argv.includes('--skip-perf-gate'),
  };
}

function tryExec(cmd, args, opts = {}) {
  try {
    return execFileSync(cmd, args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'], ...opts }).trim();
  } catch {
    return null;
  }
}

function median(values) {
  if (values.length === 0) return null;
  const sorted = [...values].sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  const val = sorted.length % 2 === 1 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2;
  return Math.round(val * 10) / 10;
}

function detectHostSpecs() {
  const osProduct = process.platform === 'darwin' ? tryExec('sw_vers', ['-productVersion']) : os.release();
  const osBuild = process.platform === 'darwin' ? tryExec('sw_vers', ['-buildVersion']) : null;
  const cpuBrand =
    process.platform === 'darwin'
      ? tryExec('sysctl', ['-n', 'machdep.cpu.brand_string'])
      : os.cpus()[0]?.model ?? 'unknown';

  return {
    capturedAt: new Date().toISOString(),
    platform: process.platform,
    arch: process.arch,
    osVersion: process.platform === 'darwin' ? `macOS ${osProduct} (${osBuild})` : `${os.type()} ${os.release()}`,
    cpu: cpuBrand,
    cores: os.cpus().length,
    ramGb: Math.round((os.totalmem() / 1024 ** 3) * 10) / 10,
    node: process.version,
    pnpm: tryExec('pnpm', ['-v']),
    rustc: tryExec('rustc', ['-V']),
    cargo: tryExec('cargo', ['-V']),
    python3: tryExec('python3', ['--version']),
    git: tryExec('git', ['--version']),
  };
}

function detectInstalledCompetitors() {
  const home = os.homedir();
  const candidates =
    process.platform === 'darwin'
      ? [
          { name: 'Visual Studio Code', appPath: '/Applications/Visual Studio Code.app', cli: 'code' },
          { name: 'Zed', appPath: '/Applications/Zed.app', cli: 'zed' },
          { name: 'WebStorm', appPath: path.join(home, 'Applications/WebStorm.app'), cli: 'webstorm' },
          { name: 'IntelliJ IDEA', appPath: path.join(home, 'Applications/IntelliJ IDEA.app'), cli: 'idea' },
          { name: 'PyCharm', appPath: path.join(home, 'Applications/PyCharm.app'), cli: 'pycharm' },
          { name: 'RustRover', appPath: path.join(home, 'Applications/RustRover.app'), cli: 'rustrover' },
        ]
      : [
          { name: 'Visual Studio Code', appPath: null, cli: 'code' },
          { name: 'Zed', appPath: null, cli: 'zed' },
          { name: 'WebStorm', appPath: null, cli: 'webstorm' },
          { name: 'IntelliJ IDEA', appPath: null, cli: 'idea' },
        ];

  return candidates.map((c) => {
    const appInstalled = Boolean(c.appPath && fs.existsSync(c.appPath));
    const cliPath = tryExec(process.platform === 'win32' ? 'where' : 'which', [c.cli]);
    let version = null;
    if (appInstalled && process.platform === 'darwin') {
      version = tryExec('defaults', ['read', path.join(c.appPath, 'Contents/Info'), 'CFBundleShortVersionString']);
    }
    return {
      name: c.name,
      installed: appInstalled || Boolean(cliPath),
      version,
      appPath: appInstalled ? c.appPath : null,
      cliPath: cliPath || null,
    };
  });
}

function detectLocalLspTools() {
  const pathEnv = buildBenchmarkEnv().PATH ?? '';
  const check = (bin, versionArg = '--version') => {
    const resolved = tryExec(process.platform === 'win32' ? 'where' : 'which', [bin], {
      env: { ...process.env, PATH: pathEnv },
    });
    if (!resolved) return { path: null, runnable: false, version: null };
    const ver = tryExec(resolved, [versionArg], { env: { ...process.env, PATH: pathEnv } });
    return { path: resolved, runnable: Boolean(ver), version: ver };
  };
  return {
    typeScript: check('typescript-language-server'),
    rustAnalyzer: check('rust-analyzer'),
    basedpyright: check('basedpyright-langserver'),
    pyright: check('pyright-langserver'),
    ruff: check('ruff'),
    gopls: check('gopls', 'version'),
    jdtls: check('jdtls'),
  };
}

function buildBenchmarkEnv(extra = {}) {
  const localBin = path.join(REPO_ROOT, 'node_modules', '.bin');
  const cargoBin = path.join(os.homedir(), '.cargo', 'bin');
  const sep = process.platform === 'win32' ? ';' : ':';
  const currentPath = process.env['PATH'] ?? '';
  const mergedPath = [localBin, cargoBin, currentPath].filter(Boolean).join(sep);
  return {
    ...process.env,
    PATH: mergedPath,
    ...extra,
  };
}

function resolveDebugBinary() {
  const binName = process.platform === 'win32' ? 'dev-commander-ide.exe' : 'dev-commander-ide';
  const candidate = path.join(REPO_ROOT, 'target/debug', binName);
  if (!fs.existsSync(candidate)) {
    throw new Error(
      `Desktop debug binary not found at ${candidate}. Run \`cargo build -p dev-commander-ide --features desktop-e2e\` first.`,
    );
  }
  return candidate;
}

function resolveReleaseBinary() {
  const binName = process.platform === 'win32' ? 'dev-commander-ide.exe' : 'dev-commander-ide';
  const candidate = path.join(REPO_ROOT, 'target/release', binName);
  return fs.existsSync(candidate) ? candidate : null;
}

function formatRssSummary(rss) {
  if (!rss) return 'unavailable';
  const helpers = Array.isArray(rss.webkitXpcProcesses)
    ? rss.webkitXpcProcesses.map((p) => `${p.name}(${p.pid})=${p.rssMb}MB`).join(', ')
    : '';
  const helperNote = helpers ? ` [${helpers}]` : '';
  const caveatNote = rss.caveat ? ` (caveat: ${rss.caveat})` : '';
  return `total=${rss.totalRssMb}MB (main=${rss.mainProcessRssMb}MB + webkitXpc=${rss.webkitXpcRssMb}MB${helperNote}, method=${rss.attributionMethod})${caveatNote}`;
}

async function terminateProcess(child) {
  try {
    child.kill('SIGTERM');
  } catch {
    // ignore
  }
  await new Promise((resolve) => {
    if (child.exitCode !== null) {
      resolve();
      return;
    }
    const timer = setTimeout(() => {
      try {
        child.kill('SIGKILL');
      } catch {
        // ignore
      }
      resolve();
    }, 3000);
    child.once('exit', () => {
      clearTimeout(timer);
      resolve();
    });
  });
}

async function launchBridgeSession(binaryPath, workspaceRoot, expectedFileName) {
  const configDir = fs.mkdtempSync(path.join(os.tmpdir(), 'dc-bench-cfg-'));
  const token = crypto.randomBytes(16).toString('hex');
  const env = buildBenchmarkEnv({
    DC_DESKTOP_E2E_TOKEN: token,
    DC_DESKTOP_E2E_CONFIG_DIR: configDir,
    DC_DESKTOP_E2E_TRUSTED_ROOT: workspaceRoot,
  });

  // Capture existing macOS WebKit XPC helper PIDs before spawning this instance so newly
  // launched WKWebView XPC processes (running under launchd ppid=1) can be attributed accurately.
  const rssBaseline = captureWebKitXpcBaseline();
  const t0 = performance.now();
  const child = spawn(binaryPath, [workspaceRoot], {
    env,
    stdio: ['ignore', 'pipe', 'pipe'],
  });

  const port = await new Promise((resolve, reject) => {
    let stdoutBuf = '';
    let stderrBuf = '';
    const timer = setTimeout(() => {
      child.kill('SIGKILL');
      reject(new Error(`Timeout waiting for DC_DESKTOP_E2E_READY.\n${stderrBuf}`));
    }, 45_000);
    child.stderr?.on('data', (d) => {
      stderrBuf += d.toString('utf8');
    });
    child.once('exit', (code) => {
      clearTimeout(timer);
      reject(new Error(`App exited early (code=${code}).\n${stderrBuf}`));
    });
    child.stdout?.on('data', (d) => {
      stdoutBuf += d.toString('utf8');
      const match = /DC_DESKTOP_E2E_READY=(\{[^\n]+\})/.exec(stdoutBuf);
      if (match) {
        clearTimeout(timer);
        resolve(JSON.parse(match[1]).port);
      }
    });
  });

  const bridgeReadyMs = Math.round(performance.now() - t0);
  const baseUrl = `http://127.0.0.1:${port}`;

  async function evalAsync(script, args = {}, timeoutMs = 60_000) {
    const wrappedScript = `const args = ${JSON.stringify(args ?? null)};\n${script}`;
    const res = await fetch(`${baseUrl}/eval`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', 'x-e2e-token': token },
      body: JSON.stringify({ script: wrappedScript, timeoutMs }),
    });
    if (!res.ok) {
      throw new Error(`Bridge HTTP ${res.status}: ${await res.text()}`);
    }
    const data = await res.json();
    if (!data.ok) {
      throw new Error(`WebView eval error: ${data.error}`);
    }
    return data.value;
  }

  const probeScript = `
    const explorerText = document.querySelector('dc-project-explorer')?.textContent || '';
    const ready = Boolean(
      document.querySelector('.workbench') &&
      (!args.expectedFileName || explorerText.includes(args.expectedFileName))
    );
    if (!ready) return null;
    const nav = performance.getEntriesByType('navigation')[0];
    return {
      loadEventEndMs: Math.round(nav ? nav.loadEventEnd : 0),
      perfNowMs: Math.round(performance.now()),
    };
  `;

  let navMetrics = null;
  const deadline = Date.now() + 30_000;
  while (Date.now() < deadline) {
    try {
      const value = await evalAsync(probeScript, { expectedFileName }, 5000);
      if (value) {
        navMetrics = value;
        break;
      }
    } catch {
      // retry until WebView finishes boot
    }
    await new Promise((r) => setTimeout(r, 30));
  }

  if (!navMetrics) {
    await terminateProcess(child);
    fs.rmSync(configDir, { recursive: true, force: true });
    throw new Error(`Timed out waiting for interactive workbench (${workspaceRoot})`);
  }

  const interactiveMs = Math.round(performance.now() - t0);

  return {
    pid: child.pid,
    configDir,
    rssBaseline,
    measureRss() {
      return measureProcessTreeRssMb(child.pid, { baseline: rssBaseline, configDir });
    },
    startup: {
      bridgeReadyMs,
      interactiveMs,
      loadEventEndMs: navMetrics.loadEventEndMs,
      perfNowMs: navMetrics.perfNowMs,
    },
    evalAsync,
    async close() {
      try {
        await fetch(`${baseUrl}/quit`, {
          method: 'POST',
          headers: { 'x-e2e-token': token },
          signal: AbortSignal.timeout(3000),
        });
      } catch {
        // ignore if already closing
      }
      await terminateProcess(child);
      fs.rmSync(configDir, { recursive: true, force: true });
    },
  };
}

async function measureWorkspaceSearch(session, rootPath, query, fileMasks, runs) {
  const times = [];
  let totalHits = 0;
  for (let i = 0; i < runs; i += 1) {
    const res = await session.evalAsync(
      `
        const t0 = performance.now();
        let hits = 0;
        const cbId = window.__TAURI_INTERNALS__.transformCallback(() => { hits += 1; });
        const total = await window.__TAURI_INTERNALS__.invoke('workspace_search', {
          root: args.rootPath,
          options: {
            query: args.query,
            caseSensitive: false,
            wholeWord: false,
            regex: false,
            fileMasks: args.fileMasks,
            scope: { kind: 'project' },
            maxResults: 5000,
          },
          onHit: '__CHANNEL__:' + cbId,
        });
        return { elapsedMs: Math.round((performance.now() - t0) * 10) / 10, total, streamedHits: hits };
      `,
      { rootPath, query, fileMasks },
      60_000,
    );
    times.push(res.elapsedMs);
    totalHits = res.total;
  }
  return {
    query,
    fileMasks,
    medianMs: median(times),
    samplesMs: times,
    totalHits,
  };
}

async function measureIndexAndSymbols(session, workspaceRoot, queries, runs) {
  const tStart = performance.now();
  await session.evalAsync(
    `
      window.__dcBenchIdx = { phase: 'starting', processedFiles: 0, totalFiles: 0, elapsedMs: 0, completedMs: 0 };
      const cbId = window.__TAURI_INTERNALS__.transformCallback((ev) => {
        const msg = ev && typeof ev === 'object' && 'message' in ev ? ev.message : ev;
        if (!msg) return;
        const prevCompleted = window.__dcBenchIdx?.completedMs || 0;
        const completedMs = msg.phase === 'complete' && msg.elapsedMs > 0 ? msg.elapsedMs : prevCompleted;
        window.__dcBenchIdx = { ...msg, completedMs };
      });
      await window.__TAURI_INTERNALS__.invoke('index_start_background', {
        workspaceRoot: args.workspaceRoot,
        onProgress: '__CHANNEL__:' + cbId,
      });
      return true;
    `,
    { workspaceRoot },
    15_000,
  );

  let lastProgress = null;
  const deadline = Date.now() + 180_000;
  let lastLogged = 0;
  while (Date.now() < deadline) {
    lastProgress = await session.evalAsync(`return window.__dcBenchIdx || null;`, {}, 5000);
    if (lastProgress && (lastProgress.phase === 'complete' || lastProgress.phase === 'watching')) {
      break;
    }
    if (Date.now() - lastLogged > 5000) {
      console.log(
        `[bench]   indexing progress (${path.basename(workspaceRoot)}): ${JSON.stringify(lastProgress)}`,
      );
      lastLogged = Date.now();
    }
    await new Promise((r) => setTimeout(r, 250));
  }
  const indexBuildMs =
    lastProgress && typeof lastProgress.completedMs === 'number' && lastProgress.completedMs > 0
      ? lastProgress.completedMs
      : lastProgress && typeof lastProgress.elapsedMs === 'number' && lastProgress.elapsedMs > 0
        ? lastProgress.elapsedMs
        : Math.round((performance.now() - tStart) * 10) / 10;

  if (!lastProgress || (lastProgress.phase !== 'complete' && lastProgress.phase !== 'watching')) {
    throw new Error(`Background indexer did not complete within 180s: ${JSON.stringify(lastProgress)}`);
  }

  const stats = await session.evalAsync(
    `
      return await window.__TAURI_INTERNALS__.invoke('index_stats', {
        workspaceRoot: args.workspaceRoot,
      });
    `,
    { workspaceRoot },
    15_000,
  );

  const symbolResults = {};
  for (const query of queries) {
    const times = [];
    let count = 0;
    for (let i = 0; i < runs; i += 1) {
      const symRes = await session.evalAsync(
        `
          const t0 = performance.now();
          const hits = await window.__TAURI_INTERNALS__.invoke('index_search_symbols', {
            workspaceRoot: args.workspaceRoot,
            query: args.query,
            limit: 50,
          });
          return { elapsedMs: Math.round((performance.now() - t0) * 10) / 10, count: Array.isArray(hits) ? hits.length : 0 };
        `,
        { workspaceRoot, query },
        30_000,
      );
      times.push(symRes.elapsedMs);
      count = symRes.count;
    }
    symbolResults[query] = {
      medianMs: median(times),
      samplesMs: times,
      hitCount: count,
    };
  }

  return {
    indexBuildMs,
    indexedFiles: stats?.indexedFiles ?? lastProgress?.totalFiles ?? null,
    indexedSymbols: stats?.totalSymbols ?? null,
    queries: symbolResults,
  };
}

async function measureFirstDiagnostic(binaryPath, workspaceRoot, filePath, lspKind, expectedFileName) {
  const session = await launchBridgeSession(binaryPath, workspaceRoot, expectedFileName);
  try {
    const fileUri = pathToFileURL(filePath).href;
    const res = await session.evalAsync(
      `
        const detected = await window.__TAURI_INTERNALS__.invoke('lsp_detect_servers', {
          workspaceRoot: args.workspaceRoot,
        });
        const match = Array.isArray(detected)
          ? detected.find((s) => s.kind === args.lspKind)
          : null;
        if (!match) {
          return { available: false, reason: 'LSP binary not detected for kind=' + args.lspKind, detectedKinds: (detected || []).map((s) => s.kind) };
        }
        const t0 = performance.now();
        try {
          await window.__TAURI_INTERNALS__.invoke('lsp_start_server', {
            workspaceRoot: args.workspaceRoot,
            kind: args.lspKind,
          });
        } catch (err) {
          return {
            available: false,
            serverName: match.name || args.lspKind,
            command: match.command || null,
            reason: 'LSP server failed to start: ' + (typeof err === 'string' ? err : JSON.stringify(err)),
          };
        }
        await window.__TAURI_INTERNALS__.invoke('editor_open_file', { path: args.filePath });

        let diags = [];
        const deadline = Date.now() + 45_000;
        while (Date.now() < deadline) {
          diags = await window.__TAURI_INTERNALS__.invoke('lsp_get_diagnostics', {
            uri: args.fileUri,
          });
          if (Array.isArray(diags) && diags.length > 0) {
            break;
          }
          try {
            const pulled = await window.__TAURI_INTERNALS__.invoke('lsp_pull_diagnostics', {
              uri: args.fileUri,
            });
            if (pulled && Array.isArray(pulled.items) && pulled.items.length > 0) {
              diags = pulled.items;
              break;
            }
          } catch {
            // server may not support pull diagnostics; keep polling push diagnostics
          }
          await new Promise((r) => setTimeout(r, 100));
        }
        const firstDiagMs = Math.round((performance.now() - t0) * 10) / 10;
        return {
          available: true,
          serverName: match.name || args.lspKind,
          command: match.command || null,
          firstDiagnosticMs: Array.isArray(diags) && diags.length > 0 ? firstDiagMs : null,
          diagnosticCount: Array.isArray(diags) ? diags.length : 0,
          firstMessage: Array.isArray(diags) && diags[0] ? String(diags[0].message || '').slice(0, 140) : null,
        };
      `,
      { workspaceRoot, filePath, fileUri, lspKind },
      60_000,
    );
    return {
      startupInteractiveMs: session.startup.interactiveMs,
      ...res,
    };
  } finally {
    await session.close();
  }
}

function createTsDiagnosticFixture() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'dc-bench-tsdiag-'));
  fs.mkdirSync(path.join(dir, 'src'), { recursive: true });
  fs.writeFileSync(
    path.join(dir, 'package.json'),
    JSON.stringify({ name: 'bench-ts-diag', private: true, version: '1.0.0' }, null, 2),
  );
  fs.writeFileSync(
    path.join(dir, 'tsconfig.json'),
    JSON.stringify(
      {
        compilerOptions: {
          target: 'ES2022',
          module: 'ESNext',
          moduleResolution: 'bundler',
          strict: true,
          noEmit: true,
        },
        include: ['src/**/*.ts'],
      },
      null,
      2,
    ),
  );
  const probeFile = path.join(dir, 'src', 'diagnostic-probe.ts');
  fs.writeFileSync(
    probeFile,
    [
      'export function computeOrderTotal(price: number, quantity: number): number {',
      '  const invalidTotal: number = "not-a-number";',
      '  return price * quantity + invalidTotal;',
      '}',
      '',
    ].join('\n'),
  );
  return { dir, probeFile, cleanup: () => fs.rmSync(dir, { recursive: true, force: true }) };
}

function createRustDiagnosticFixture() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'dc-bench-rsdiag-'));
  fs.mkdirSync(path.join(dir, 'src'), { recursive: true });
  fs.writeFileSync(
    path.join(dir, 'Cargo.toml'),
    [
      '[package]',
      'name = "dc_bench_rsdiag"',
      'version = "0.1.0"',
      'edition = "2024"',
      '',
    ].join('\n'),
  );
  const probeFile = path.join(dir, 'src', 'lib.rs');
  fs.writeFileSync(
    probeFile,
    [
      'pub fn compute_checksum(seed: u32) -> u32 {',
      '    let broken_value: u32 = "type_mismatch";',
      '    seed.wrapping_add(broken_value)',
      '}',
      '',
    ].join('\n'),
  );
  return { dir, probeFile, cleanup: () => fs.rmSync(dir, { recursive: true, force: true }) };
}

function createPythonServiceFixture() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'dc-bench-pyservice-'));
  for (const sub of ['app', 'app/routers', 'app/services', 'app/models', 'tests']) {
    fs.mkdirSync(path.join(dir, sub), { recursive: true });
    if (sub.startsWith('app')) {
      fs.writeFileSync(path.join(dir, sub, '__init__.py'), '');
    }
  }
  fs.writeFileSync(
    path.join(dir, 'pyproject.toml'),
    [
      '[project]',
      'name = "billing-service-fixture"',
      'version = "1.0.0"',
      'requires-python = ">=3.10"',
      '',
    ].join('\n'),
  );
  fs.writeFileSync(
    path.join(dir, 'app', 'main.py'),
    [
      'from app.services.invoice_service import InvoiceService',
      '',
      'def create_app() -> InvoiceService:',
      '    return InvoiceService(tax_rate=0.19)',
      '',
    ].join('\n'),
  );
  fs.writeFileSync(
    path.join(dir, 'app', 'services', 'invoice_service.py'),
    [
      'from dataclasses import dataclass',
      '',
      '@dataclass(frozen=True)',
      'class InvoiceLine:',
      '    sku: str',
      '    unit_price_cents: int',
      '    quantity: int',
      '',
      'class InvoiceService:',
      '    def __init__(self, tax_rate: float) -> None:',
      '        self.tax_rate = tax_rate',
      '',
      '    def calculate_invoice_total(self, lines: list[InvoiceLine]) -> int:',
      '        subtotal = sum(line.unit_price_cents * line.quantity for line in lines)',
      '        return int(round(subtotal * (1.0 + self.tax_rate)))',
      '',
    ].join('\n'),
  );
  for (let i = 1; i <= 12; i += 1) {
    fs.writeFileSync(
      path.join(dir, 'app', 'models', `entity_${i}.py`),
      [
        'from dataclasses import dataclass',
        '',
        '@dataclass',
        `class DomainRecord${i}:`,
        '    record_id: str',
        '    amount_cents: int',
        '    currency: str = "EUR"',
        '',
      ].join('\n'),
    );
    fs.writeFileSync(
      path.join(dir, 'app', 'services', `worker_${i}.py`),
      [
        `from app.models.entity_${i} import DomainRecord${i}`,
        'from app.services.invoice_service import InvoiceLine, InvoiceService',
        '',
        `def process_batch_${i}(records: list[DomainRecord${i}]) -> int:`,
        '    svc = InvoiceService(tax_rate=0.19)',
        '    lines = [InvoiceLine(r.record_id, r.amount_cents, 1) for r in records]',
        '    return svc.calculate_invoice_total(lines)',
        '',
      ].join('\n'),
    );
    fs.writeFileSync(
      path.join(dir, 'app', 'routers', `route_${i}.py`),
      [
        `from app.services.worker_${i} import process_batch_${i}`,
        '',
        `def handle_request_${i}(payload: dict[str, object]) -> dict[str, int]:`,
        `    return {"status": 200, "batch": ${i}, "total": process_batch_${i}([])}`,
        '',
      ].join('\n'),
    );
  }
  const probeFile = path.join(dir, 'app', 'services', 'broken_probe.py');
  fs.writeFileSync(
    probeFile,
    [
      'def broken_billing_probe(amount: int) -> int:',
      '    wrong_type: int = "not-an-int"',
      '    return amount + wrong_type',
      '',
    ].join('\n'),
  );
  fs.writeFileSync(
    path.join(dir, 'tests', 'test_invoice_service.py'),
    [
      'from app.services.invoice_service import InvoiceLine, InvoiceService',
      '',
      'def test_calculate_invoice_total() -> None:',
      '    svc = InvoiceService(tax_rate=0.19)',
      '    assert svc.calculate_invoice_total([InvoiceLine("SKU-1", 1000, 2)]) == 2380',
      '',
    ].join('\n'),
  );

  return {
    dir,
    probeFile,
    moduleCount: 40,
    cleanup: () => fs.rmSync(dir, { recursive: true, force: true }),
  };
}

async function measureReleaseIdleRss(releaseBinary, workspaceRoot) {
  if (!releaseBinary) {
    return { built: false, note: 'target/release/dev-commander-ide not built; run `cargo build -p dev-commander-ide --release` to include release idle RSS.' };
  }
  const configDir = fs.mkdtempSync(path.join(os.tmpdir(), 'dc-bench-relcfg-'));
  const rssBaseline = captureWebKitXpcBaseline();
  const t0 = performance.now();
  const child = spawn(releaseBinary, [workspaceRoot], {
    env: buildBenchmarkEnv({
      HOME: configDir,
      XDG_CONFIG_HOME: configDir,
      XDG_DATA_HOME: configDir,
      XDG_CACHE_HOME: configDir,
    }),
    stdio: ['ignore', 'ignore', 'ignore'],
  });
  try {
    await new Promise((r) => setTimeout(r, 4000));
    const alive = child.exitCode === null;
    const rss = alive ? measureProcessTreeRssMb(child.pid, { baseline: rssBaseline, configDir }) : null;
    return {
      built: true,
      aliveAfter4s: alive,
      sampleWaitMs: Math.round(performance.now() - t0),
      ...rss,
    };
  } finally {
    await terminateProcess(child);
    fs.rmSync(configDir, { recursive: true, force: true });
  }
}

function runPerfGate() {
  const t0 = performance.now();
  const output = execFileSync(
    'cargo',
    ['test', '-p', 'dc-editor-core', '--test', 'perf_budget_gate', '--test', 'engine_conformance', '--', '--nocapture'],
    { cwd: REPO_ROOT, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] },
  );
  const elapsedMs = Math.round(performance.now() - t0);
  const metricLines = output
    .split('\n')
    .map((l) => l.trim())
    .filter((l) => l.includes('[perf_budget_gate]') || l.includes('test result:'));
  return { elapsedMs, metricLines };
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  const debugBinary = resolveDebugBinary();
  const releaseBinary = resolveReleaseBinary();

  const host = detectHostSpecs();
  const competitors = detectInstalledCompetitors();
  const lspTools = detectLocalLspTools();

  console.log(`[bench] Host: ${host.cpu} (${host.cores} cores, ${host.ramGb} GB RAM), ${host.osVersion}`);
  console.log(`[bench] Debug binary: ${debugBinary}`);
  console.log(`[bench] Release binary: ${releaseBinary ?? 'not built'}`);
  console.log(
    `[bench] Installed competitors (read-only): ${competitors
      .filter((c) => c.installed)
      .map((c) => `${c.name} ${c.version ?? '(CLI)'}`)
      .join(', ')}`,
  );

  // 1. Project 1 (Large TS Monorepo = this repository) cold starts + idle RSS + search + symbols
  console.log(`\n[bench] === Project 1: Large TS Monorepo (${REPO_ROOT}) ===`);
  const tsColdStarts = [];
  for (let i = 1; i <= opts.runs; i += 1) {
    const s = await launchBridgeSession(debugBinary, REPO_ROOT, 'package.json');
    tsColdStarts.push(s.startup);
    console.log(
      `[bench] P1 Cold Start ${i}/${opts.runs}: interactive=${s.startup.interactiveMs}ms bridge=${s.startup.bridgeReadyMs}ms load=${s.startup.loadEventEndMs}ms`,
    );
    await s.close();
  }

  const p1Session = await launchBridgeSession(debugBinary, REPO_ROOT, 'package.json');
  let p1Metrics;
  let p2Metrics;
  let soakReport = {
    executed: false,
    requestedMinutes: opts.soakMinutes,
    note: 'Not executed in automated run; rerun with `--soak-minutes=30` for 30-minute RSS soak.',
  };

  try {
    await new Promise((r) => setTimeout(r, 2000));
    const idleRss = p1Session.measureRss();
    console.log(`[bench] P1 Idle RSS (debug+WebView+XPC): ${formatRssSummary(idleRss)}`);

    const tsSearch = await measureWorkspaceSearch(p1Session, REPO_ROOT, 'WorkspaceIndexStore', [], opts.runs);
    console.log(`[bench] P1 Find in Files (whole repo): median=${tsSearch.medianMs}ms hits=${tsSearch.totalHits}`);

    const rsSearch = await measureWorkspaceSearch(p1Session, REPO_ROOT, 'ViewportFrame', ['*.rs'], opts.runs);
    console.log(`[bench] P2 Find in Files (*.rs): median=${rsSearch.medianMs}ms hits=${rsSearch.totalHits}`);

    const repoIndex = await measureIndexAndSymbols(
      p1Session,
      REPO_ROOT,
      ['SuperEditorComponent', 'EditorSession'],
      opts.runs,
    );
    console.log(
      `[bench] Repo Index (${repoIndex.indexedFiles} files, ${repoIndex.indexedSymbols} symbols): build=${repoIndex.indexBuildMs}ms; Go-to-Symbol TS=${repoIndex.queries['SuperEditorComponent'].medianMs}ms, Rust=${repoIndex.queries['EditorSession'].medianMs}ms`,
    );

    if (opts.soakMinutes > 0) {
      console.log(
        `[bench] Running ${opts.soakMinutes}-minute active+idle RSS soak (search, symbols, git status, buffer switch/edit)...`,
      );
      const soakFiles = [
        path.join(REPO_ROOT, 'package.json'),
        path.join(REPO_ROOT, 'Cargo.toml'),
        path.join(REPO_ROOT, 'AGENTS.md'),
      ];
      const soakQueries = ['WorkspaceIndexStore', 'ViewportFrame', 'EditorSession', 'SuperEditorComponent'];
      const samples = [{ minute: 0, ...idleRss, workloadOk: true }];
      let workloadTicks = 0;
      let workloadErrors = 0;
      for (let m = 1; m <= opts.soakMinutes; m += 1) {
        await new Promise((r) => setTimeout(r, 60_000));
        const targetFile = soakFiles[(m - 1) % soakFiles.length];
        const query = soakQueries[(m - 1) % soakQueries.length];
        let workloadOk = true;
        try {
          await p1Session.evalAsync(
            `
              const opened = await window.__TAURI_INTERNALS__.invoke('editor_open_file', {
                path: args.targetFile,
              });
              const bufId = opened?.bufferId ?? opened?.buffer_id ?? opened?.id ?? null;
              if (bufId) {
                await window.__TAURI_INTERNALS__.invoke('editor_get_frame', {
                  bufferId: bufId,
                  firstLine: 0,
                  visibleRows: 40,
                });
                await window.__TAURI_INTERNALS__.invoke('editor_close_buffer', { bufferId: bufId });
              }
              await window.__TAURI_INTERNALS__.invoke('index_search_symbols', {
                workspaceRoot: args.workspaceRoot,
                query: args.query,
                limit: 20,
              });
              await window.__TAURI_INTERNALS__.invoke('git_status', {
                repoPath: args.workspaceRoot,
              });
              return true;
            `,
            { workspaceRoot: REPO_ROOT, targetFile, query },
            20_000,
          );
          workloadTicks += 1;
        } catch (err) {
          workloadOk = false;
          workloadErrors += 1;
          console.log(`[bench] Soak minute ${m} workload warning: ${String(err).slice(0, 160)}`);
        }
        const sample = p1Session.measureRss();
        samples.push({ minute: m, ...sample, workloadOk });
        console.log(
          `[bench] Soak minute ${m}/${opts.soakMinutes}: ${formatRssSummary(sample)} (workload=${workloadOk ? 'ok' : 'warn'})`,
        );
      }
      soakReport = {
        executed: true,
        requestedMinutes: opts.soakMinutes,
        workloadMode: 'active-per-minute (open/frame/close + symbol search + git status)',
        workloadTicks,
        workloadErrors,
        startRssMb: samples[0]?.totalRssMb ?? null,
        peakRssMb: Math.max(...samples.map((s) => s.totalRssMb ?? 0)),
        endRssMb: samples[samples.length - 1]?.totalRssMb ?? null,
        startMainRssMb: samples[0]?.mainRssMb ?? null,
        endMainRssMb: samples[samples.length - 1]?.mainRssMb ?? null,
        startWebKitXpcRssMb: samples[0]?.webkitXpcRssMb ?? null,
        endWebKitXpcRssMb: samples[samples.length - 1]?.webkitXpcRssMb ?? null,
        samples,
      };
    }

    p1Metrics = {
      project: 'Large TS Monorepo (dev-commander)',
      coldStart: {
        runs: opts.runs,
        medianInteractiveMs: median(tsColdStarts.map((x) => x.interactiveMs)),
        medianBridgeReadyMs: median(tsColdStarts.map((x) => x.bridgeReadyMs)),
        medianLoadEventEndMs: median(tsColdStarts.map((x) => x.loadEventEndMs)),
        medianPerfNowMs: median(tsColdStarts.map((x) => x.perfNowMs)),
        samples: tsColdStarts,
      },
      idleRss,
      findInFiles: tsSearch,
      indexBuildMs: repoIndex.indexBuildMs,
      indexedFiles: repoIndex.indexedFiles,
      indexedSymbols: repoIndex.indexedSymbols,
      goToSymbol: repoIndex.queries['SuperEditorComponent'],
    };

    p2Metrics = {
      project: 'Rust Workspace (dev-commander, 31 members / 25 crates)',
      findInFilesRs: rsSearch,
      goToSymbolRust: repoIndex.queries['EditorSession'],
    };
  } finally {
    await p1Session.close();
  }

  // First diagnostic latency probes (TS & Rust in isolated temp workspaces)
  console.log('\n[bench] === Open-to-First-Diagnostic Probes (TS & Rust) ===');
  const tsDiagFix = createTsDiagnosticFixture();
  let tsDiag;
  try {
    tsDiag = await measureFirstDiagnostic(debugBinary, tsDiagFix.dir, tsDiagFix.probeFile, 'typeScript', 'package.json');
    console.log(`[bench] TS First Diagnostic: ${JSON.stringify(tsDiag)}`);
  } finally {
    tsDiagFix.cleanup();
  }
  p1Metrics.firstDiagnostic = tsDiag;

  const rsDiagFix = createRustDiagnosticFixture();
  let rsDiag;
  try {
    rsDiag = await measureFirstDiagnostic(debugBinary, rsDiagFix.dir, rsDiagFix.probeFile, 'rustAnalyzer', 'Cargo.toml');
    console.log(`[bench] Rust First Diagnostic: ${JSON.stringify(rsDiag)}`);
  } finally {
    rsDiagFix.cleanup();
  }
  p2Metrics.firstDiagnostic = rsDiag;

  // 3. Project 3 (Realistic Python Service Fixture)
  console.log('\n[bench] === Project 3: Realistic Python Service Fixture (40 modules) ===');
  const pyFix = createPythonServiceFixture();
  let p3Metrics;
  try {
    const pyColdStarts = [];
    for (let i = 1; i <= opts.runs; i += 1) {
      const s = await launchBridgeSession(debugBinary, pyFix.dir, 'pyproject.toml');
      pyColdStarts.push(s.startup);
      console.log(`[bench] P3 Cold Start ${i}/${opts.runs}: interactive=${s.startup.interactiveMs}ms`);
      await s.close();
    }

    const p3Session = await launchBridgeSession(debugBinary, pyFix.dir, 'pyproject.toml');
    try {
      await new Promise((r) => setTimeout(r, 1500));
      const pyIdleRss = p3Session.measureRss();
      const pySearch = await measureWorkspaceSearch(p3Session, pyFix.dir, 'calculate_invoice_total', ['*.py'], opts.runs);
      const pyIndex = await measureIndexAndSymbols(p3Session, pyFix.dir, ['InvoiceService'], opts.runs);
      console.log(
        `[bench] P3 Idle RSS=${formatRssSummary(pyIdleRss)}, Find=${pySearch.medianMs}ms (${pySearch.totalHits} hits), GoToSymbol=${pyIndex.queries['InvoiceService'].medianMs}ms`,
      );
      p3Metrics = {
        project: 'Realistic Python Service Fixture (40 modules)',
        moduleCount: pyFix.moduleCount,
        coldStart: {
          runs: opts.runs,
          medianInteractiveMs: median(pyColdStarts.map((x) => x.interactiveMs)),
          medianBridgeReadyMs: median(pyColdStarts.map((x) => x.bridgeReadyMs)),
          medianLoadEventEndMs: median(pyColdStarts.map((x) => x.loadEventEndMs)),
          samples: pyColdStarts,
        },
        idleRss: pyIdleRss,
        findInFiles: pySearch,
        indexBuildMs: pyIndex.indexBuildMs,
        indexedFiles: pyIndex.indexedFiles,
        indexedSymbols: pyIndex.indexedSymbols,
        goToSymbol: pyIndex.queries['InvoiceService'],
      };
    } finally {
      await p3Session.close();
    }

    const pyDiag = await measureFirstDiagnostic(debugBinary, pyFix.dir, pyFix.probeFile, 'python', 'pyproject.toml');
    console.log(`[bench] Python First Diagnostic: ${JSON.stringify(pyDiag)}`);
    p3Metrics.firstDiagnostic = pyDiag;
  } finally {
    pyFix.cleanup();
  }

  // Optional release binary idle RSS
  const releaseIdleRss = await measureReleaseIdleRss(releaseBinary, REPO_ROOT);
  const perfGate = opts.skipPerfGate ? { skipped: true } : runPerfGate();

  const report = {
    schemaVersion: 1,
    host,
    competitors,
    lspTools,
    releaseIdleRss,
    soakReport,
    perfGate,
    projects: {
      tsMonorepo: p1Metrics,
      rustWorkspace: p2Metrics,
      pythonService: p3Metrics,
    },
  };

  if (opts.jsonOut) {
    const outPath = path.resolve(opts.jsonOut);
    fs.mkdirSync(path.dirname(outPath), { recursive: true });
    fs.writeFileSync(outPath, `${JSON.stringify(report, null, 2)}\n`, 'utf8');
    console.log(`\n[bench] Wrote JSON report to ${outPath}`);
  }

  console.log('\n[bench] === SUMMARY JSON ===');
  console.log(JSON.stringify(report, null, 2));
}

main().catch((err) => {
  console.error('[bench] FAILED:', err);
  process.exit(1);
});
