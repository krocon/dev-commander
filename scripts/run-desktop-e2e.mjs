#!/usr/bin/env node
/**
 * Real Tauri Desktop E2E Runner (`pnpm test:e2e:desktop`)
 *
 * 1. Builds the real Angular 22 IDE frontend bundle (`apps/ide/dist/ide/browser`) unless
 *    `DC_DESKTOP_E2E_SKIP_BUILD=1`.
 * 2. Builds the real Tauri debug binary with `--features desktop-e2e` (which enables
 *    `tauri/custom-protocol` and the debug-only isolation/bridge harness — 100% excluded
 *    from standard and release builds).
 * 3. Runs Playwright Test project `desktop` (`e2e/desktop/*.spec.ts`) without starting any
 *    browser dev server.
 */

import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, '..');

function run(cmd, args, extraEnv = {}) {
  execFileSync(cmd, args, {
    cwd: REPO_ROOT,
    stdio: 'inherit',
    env: { ...process.env, ...extraEnv },
    shell: process.platform === 'win32',
  });
}

function main() {
  const skipBuild = process.env['DC_DESKTOP_E2E_SKIP_BUILD'] === '1';
  const distIndex = path.join(REPO_ROOT, 'apps/ide/dist/ide/browser/index.html');

  if (!skipBuild || !fs.existsSync(distIndex)) {
    console.log('[desktop-e2e] Building real Angular IDE frontend (@dev-commander/ide)...');
    run('pnpm', ['--filter', '@dev-commander/ide', 'build']);
  }

  if (!skipBuild) {
    console.log(
      '[desktop-e2e] Building real Tauri debug binary (dev-commander-ide --features desktop-e2e), dc-fake-acp-agent, and dc-server...',
    );
    run('cargo', ['build', '-p', 'dev-commander-ide', '--features', 'desktop-e2e']);
    run('cargo', ['build', '-p', 'dc-acp', '--bin', 'dc-fake-acp-agent']);
    run('cargo', ['build', '-p', 'dc-remote-server', '--bin', 'dc-server']);
  }

  const rawArgs = process.argv.slice(2);
  const forwardedArgs = rawArgs[0] === '--' ? rawArgs.slice(1) : rawArgs;
  console.log('[desktop-e2e] Running Playwright desktop E2E suite (--project=desktop)...');
  run('pnpm', ['exec', 'playwright', 'test', '--project=desktop', ...forwardedArgs], {
    DC_E2E_TARGET: 'desktop',
  });
}

main();
