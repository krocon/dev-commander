#!/usr/bin/env node
/**
 * Reproducible Desktop Cold-Start Benchmark (`node scripts/measure-cold-start.mjs`)
 *
 * Launches the real Tauri debug binary (`target/debug/dev-commander-ide`, built with
 * `--features desktop-e2e`) against an isolated temporary config directory AND an isolated
 * minimal temporary workspace containing `index.ts` (matching the Prompt 024 baseline
 * methodology) and measures:
 * - `bridgeReadyMs`: process spawn -> `DC_DESKTOP_E2E_READY` stdout handshake
 * - `interactiveMs`: process spawn -> `.workbench` + `dc-project-explorer` visibly rendering `index.ts`
 * - `loadEventEndMs`: WebView Navigation Timing `loadEventEnd`
 * - `perfNowMs`: WebView `performance.now()` at interactive detection
 *
 * Runs 3 cold launches (configurable via `--runs=N`) and prints per-run + median timings.
 */

import { spawn } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { performance } from 'node:perf_hooks';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, '..');

function resolveBinary() {
  const binName = process.platform === 'win32' ? 'dev-commander-ide.exe' : 'dev-commander-ide';
  const candidate = path.join(REPO_ROOT, 'target/debug', binName);
  if (!fs.existsSync(candidate)) {
    throw new Error(
      `Desktop binary not found at ${candidate}. Run \`cargo build -p dev-commander-ide --features desktop-e2e\` first.`,
    );
  }
  return candidate;
}

function median(values) {
  const sorted = [...values].sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  return sorted.length % 2 === 1 ? sorted[mid] : Math.round((sorted[mid - 1] + sorted[mid]) / 2);
}

async function runSingle(binaryPath) {
  const configDir = fs.mkdtempSync(path.join(os.tmpdir(), 'dc-coldstart-cfg-'));
  const workspaceRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'dc-coldstart-ws-'));
  fs.writeFileSync(
    path.join(workspaceRoot, 'index.ts'),
    'export const hello = "dev-commander-cold-start";\n',
  );
  const token = crypto.randomBytes(16).toString('hex');
  const env = {
    ...process.env,
    DC_DESKTOP_E2E_TOKEN: token,
    DC_DESKTOP_E2E_CONFIG_DIR: configDir,
    DC_DESKTOP_E2E_TRUSTED_ROOT: workspaceRoot,
  };

  const t0 = performance.now();
  const child = spawn(binaryPath, [workspaceRoot], {
    env,
    stdio: ['ignore', 'pipe', 'pipe'],
  });

  try {
    const port = await new Promise((resolve, reject) => {
      let stdoutBuf = '';
      let stderrBuf = '';
      const timer = setTimeout(() => {
        child.kill('SIGKILL');
        reject(new Error(`Timeout waiting for DC_DESKTOP_E2E_READY.\n${stderrBuf}`));
      }, 30_000);
      child.stderr?.on('data', (d) => {
        stderrBuf += d.toString('utf8');
      });
      child.once('exit', (code) => {
        clearTimeout(timer);
        reject(new Error(`Exited early (code=${code}).\n${stderrBuf}`));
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
    const probeScript = `
      const explorerText = document.querySelector('dc-project-explorer')?.textContent || '';
      const ready = Boolean(
        document.querySelector('.workbench') && explorerText.includes('index.ts')
      );
      if (!ready) return null;
      const nav = performance.getEntriesByType('navigation')[0];
      return {
        loadEventEndMs: Math.round(nav ? nav.loadEventEnd : 0),
        perfNowMs: Math.round(performance.now()),
      };
    `;

    let metrics = null;
    const deadline = Date.now() + 20_000;
    while (Date.now() < deadline) {
      try {
        const res = await fetch(`${baseUrl}/eval`, {
          method: 'POST',
          headers: { 'Content-Type': 'application/json', 'x-e2e-token': token },
          body: JSON.stringify({ script: probeScript, timeoutMs: 5000 }),
        });
        if (res.ok) {
          const data = await res.json();
          if (data.ok && data.value) {
            metrics = data.value;
            break;
          }
        }
      } catch {
        // retry until WebView responds
      }
      await new Promise((r) => setTimeout(r, 25));
    }

    if (!metrics) {
      throw new Error('Timed out waiting for interactive workbench + index.ts in project explorer');
    }

    const interactiveMs = Math.round(performance.now() - t0);
    return {
      bridgeReadyMs,
      interactiveMs,
      loadEventEndMs: metrics.loadEventEndMs,
      perfNowMs: metrics.perfNowMs,
    };
  } finally {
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
      const t = setTimeout(() => {
        try {
          child.kill('SIGKILL');
        } catch {
          // ignore
        }
        resolve();
      }, 2000);
      child.once('exit', () => {
        clearTimeout(t);
        resolve();
      });
    });
    fs.rmSync(configDir, { recursive: true, force: true });
    fs.rmSync(workspaceRoot, { recursive: true, force: true });
  }
}

async function main() {
  const runsArg = process.argv.find((a) => a.startsWith('--runs='));
  const runs = runsArg ? Math.max(1, Number.parseInt(runsArg.slice('--runs='.length), 10) || 3) : 3;
  const binaryPath = resolveBinary();
  const results = [];

  for (let i = 1; i <= runs; i += 1) {
    const r = await runSingle(binaryPath);
    results.push(r);
    console.log(
      `[cold-start] Run ${i}/${runs}: interactive=${r.interactiveMs}ms bridgeReady=${r.bridgeReadyMs}ms loadEventEnd=${r.loadEventEndMs}ms perfNow=${r.perfNowMs}ms`,
    );
  }

  const summary = {
    runs,
    median: {
      interactiveMs: median(results.map((r) => r.interactiveMs)),
      bridgeReadyMs: median(results.map((r) => r.bridgeReadyMs)),
      loadEventEndMs: median(results.map((r) => r.loadEventEndMs)),
      perfNowMs: median(results.map((r) => r.perfNowMs)),
    },
    samples: results,
  };
  console.log(`[cold-start] MEDIAN: ${JSON.stringify(summary.median)}`);
}

main().catch((err) => {
  console.error('[cold-start] FAILED:', err);
  process.exit(1);
});
