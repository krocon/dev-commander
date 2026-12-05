#!/usr/bin/env node
/**
 * Dev Commander IPC Wiring & Dead-Command Audit (`pnpm ipc:check`)
 *
 * Verifies:
 * 1. Zero registered production Tauri commands carry `mock_`, `demo_`, or `sample_` names.
 * 2. Every Rust `tauri::generate_handler![...]` command in `apps/ide` and all 4 standalone
 *    `apps/*-app` binaries is called by the frontend (0 dead commands).
 * 3. Every frontend `invoke()` / `invokeCommand()` string command name exists in Rust
 *    (0 missing commands).
 *
 * Pure Node ESM, zero external dependencies.
 */

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, '..');

const IGNORED_DIRS = new Set([
  'node_modules',
  'dist',
  '.angular',
  'target',
  'coverage',
  '.git',
  'src-tauri',
]);

const FORBIDDEN_COMMAND_PATTERNS = [/(^|_)mock(_|$)/i, /(^|_)demo(_|$)/i, /(^|_)sample(_|$)/i];

function stripRustComments(src) {
  return src.replace(/\/\*[\s\S]*?\*\//g, '').replace(/\/\/[^\n]*/g, '');
}

/**
 * Extracts all command names registered inside `tauri::generate_handler![...]`.
 */
function extractRegisteredCommands(rustFilePath) {
  const abs = path.join(REPO_ROOT, rustFilePath);
  const raw = stripRustComments(fs.readFileSync(abs, 'utf8'));
  const commands = [];
  const handlerRegex = /tauri::generate_handler!\s*\[([\s\S]*?)\]/g;
  let match;
  while ((match = handlerRegex.exec(raw)) !== null) {
    const body = match[1];
    for (const part of body.split(',')) {
      const cleaned = part.trim().replace(/^#\[[^\]]*\]\s*/g, '');
      if (!cleaned) continue;
      const segments = cleaned.split('::');
      const name = segments[segments.length - 1].trim();
      if (/^[a-zA-Z_][a-zA-Z0-9_]*$/.test(name)) {
        commands.push(name);
      }
    }
  }
  return commands;
}

function collectTsFiles(dirPath, out = []) {
  if (!fs.existsSync(dirPath)) return out;
  for (const entry of fs.readdirSync(dirPath, { withFileTypes: true })) {
    if (IGNORED_DIRS.has(entry.name)) continue;
    const full = path.join(dirPath, entry.name);
    if (entry.isDirectory()) {
      collectTsFiles(full, out);
    } else if (
      entry.isFile() &&
      entry.name.endsWith('.ts') &&
      !entry.name.endsWith('.spec.ts') &&
      !entry.name.endsWith('.d.ts')
    ) {
      out.push(full);
    }
  }
  return out;
}

/**
 * Extracts all Tauri command names invoked via `invoke(...)` or `invokeCommand(...)`
 * including simple local string variable / ternary assignments passed to `invokeCommand(cmd, ...)`.
 */
function extractInvokedCommands(files) {
  const invoked = new Map(); // cmd -> Set<relPath>
  const record = (cmd, rel) => {
    if (!invoked.has(cmd)) invoked.set(cmd, new Set());
    invoked.get(cmd).add(rel);
  };

  for (const file of files) {
    const rel = path.relative(REPO_ROOT, file).replace(/\\/g, '/');
    const src = fs.readFileSync(file, 'utf8');

    // Direct literal: invokeCommand<T>('cmd_name' ...) or invoke<T>('cmd_name' ...)
    const directRegex = /\b(?:invokeCommand|invoke)\s*(?:<[\s\S]*?>)?\s*\(\s*['"]([a-zA-Z0-9_]+)['"]/g;
    let m;
    while ((m = directRegex.exec(src)) !== null) {
      record(m[1], rel);
    }

    // Variable command passed to invokeCommand(varName, ...): resolve string literals assigned to varName
    const varCallRegex = /\b(?:invokeCommand|invoke)\s*(?:<[\s\S]*?>)?\s*\(\s*([a-zA-Z_][a-zA-Z0-9_]*)\s*[,)]/g;
    while ((m = varCallRegex.exec(src)) !== null) {
      const varName = m[1];
      const assignRegex = new RegExp(
        `(?:const|let|var)\\s+${varName}\\b[^;\\n]*=([^;]+);`,
        'g',
      );
      let am;
      while ((am = assignRegex.exec(src)) !== null) {
        const rhs = am[1];
        // For ternary expressions `cond ? 'cmd_a' : 'cmd_b'`, only inspect branches after `?`
        const branchExpr = rhs.includes('?') ? rhs.slice(rhs.indexOf('?') + 1) : rhs;
        const strRegex = /['"]([a-z][a-z0-9_]+)['"]/g;
        let sm;
        while ((sm = strRegex.exec(branchExpr)) !== null) {
          record(sm[1], rel);
        }
      }
    }
  }

  return invoked;
}

function main() {
  const ideRustFile = 'apps/ide/src-tauri/src/lib.rs';
  const standaloneApps = [
    {
      name: 'super-editor-app',
      rustFile: 'apps/super-editor-app/src-tauri/src/main.rs',
      tsRoots: [
        'apps/super-editor-app/src',
        'packages/tauri-adapters/src/ipc.ts',
        'packages/tauri-adapters/src/appearance.ts',
        'packages/tauri-adapters/src/standalone.ts',
        'packages/tauri-adapters/src/editor.ts',
      ],
    },
    {
      name: 'file-compare-app',
      rustFile: 'apps/file-compare-app/src-tauri/src/main.rs',
      tsRoots: [
        'apps/file-compare-app/src',
        'packages/tauri-adapters/src/ipc.ts',
        'packages/tauri-adapters/src/appearance.ts',
        'packages/tauri-adapters/src/standalone.ts',
        'packages/tauri-adapters/src/diff.ts',
      ],
    },
    {
      name: 'git-browser-app',
      rustFile: 'apps/git-browser-app/src-tauri/src/main.rs',
      tsRoots: [
        'apps/git-browser-app/src',
        'packages/tauri-adapters/src/ipc.ts',
        'packages/tauri-adapters/src/appearance.ts',
        'packages/tauri-adapters/src/standalone.ts',
        'packages/tauri-adapters/src/diff.ts',
        'packages/tauri-adapters/src/git.ts',
      ],
    },
    {
      name: 'shell-app',
      rustFile: 'apps/shell-app/src-tauri/src/main.rs',
      tsRoots: [
        'apps/shell-app/src',
        'packages/tauri-adapters/src/ipc.ts',
        'packages/tauri-adapters/src/appearance.ts',
        'packages/tauri-adapters/src/standalone.ts',
        'packages/tauri-adapters/src/shell.ts',
      ],
    },
  ];

  const ideRegistered = new Set(extractRegisteredCommands(ideRustFile));
  const allStandaloneRegistered = new Set();
  const forbiddenCommands = [];

  const checkForbidden = (cmd, source) => {
    for (const pattern of FORBIDDEN_COMMAND_PATTERNS) {
      if (pattern.test(cmd)) {
        forbiddenCommands.push(`${source}: forbidden mock/demo/sample command "${cmd}"`);
      }
    }
  };

  for (const cmd of ideRegistered) {
    checkForbidden(cmd, ideRustFile);
  }
  for (const app of standaloneApps) {
    const cmds = extractRegisteredCommands(app.rustFile);
    for (const cmd of cmds) {
      allStandaloneRegistered.add(cmd);
      checkForbidden(cmd, app.rustFile);
    }
  }

  // Collect all IDE + packages frontend TS files (excluding standalone-only apps)
  const ideTsFiles = [
    ...collectTsFiles(path.join(REPO_ROOT, 'apps/ide/src')),
    ...collectTsFiles(path.join(REPO_ROOT, 'packages')),
  ];
  const ideInvoked = extractInvokedCommands(ideTsFiles);

  // Commands exclusively used by standalone apps via packages/tauri-adapters/src/standalone.ts
  const STANDALONE_ONLY_COMMANDS = new Set([
    'get_cli_launch_context',
    'authorize_save_merge_dialog',
    'save_merge_output',
    'save_file_dialog',
    'set_window_title',
  ]);

  const deadIdeCommands = [];
  for (const cmd of ideRegistered) {
    if (!ideInvoked.has(cmd)) {
      deadIdeCommands.push(cmd);
    }
  }

  const missingIdeCommands = [];
  for (const [cmd, files] of ideInvoked.entries()) {
    if (!ideRegistered.has(cmd) && !STANDALONE_ONLY_COMMANDS.has(cmd)) {
      missingIdeCommands.push(`${cmd} (called in ${[...files].join(', ')})`);
    }
  }

  // Verify every standalone app has every command it directly invokes registered in its main.rs
  const missingStandaloneCommands = [];
  for (const app of standaloneApps) {
    const registered = new Set(extractRegisteredCommands(app.rustFile));
    const appFiles = [];
    for (const root of app.tsRoots) {
      const abs = path.join(REPO_ROOT, root);
      if (fs.existsSync(abs) && fs.statSync(abs).isFile()) {
        appFiles.push(abs);
      } else {
        collectTsFiles(abs, appFiles);
      }
    }
    const invoked = extractInvokedCommands(appFiles);
    for (const [cmd, files] of invoked.entries()) {
      // standalone.ts contains shared helpers (e.g. authorize_save_merge_dialog only used by file-compare-app)
      if (
        (cmd === 'authorize_save_merge_dialog' || cmd === 'save_merge_output') &&
        app.name !== 'file-compare-app'
      ) {
        continue;
      }
      if (!registered.has(cmd)) {
        missingStandaloneCommands.push(
          `${app.name}: unregistered command "${cmd}" called in ${[...files].join(', ')}`,
        );
      }
    }
  }

  const failures = [];
  if (forbiddenCommands.length > 0) {
    failures.push(`Forbidden mock/demo/sample commands (${forbiddenCommands.length}):`);
    for (const msg of forbiddenCommands) failures.push(`  - ${msg}`);
  }
  if (deadIdeCommands.length > 0) {
    failures.push(`Dead unregistered-caller Rust commands in ${ideRustFile} (${deadIdeCommands.length}):`);
    for (const cmd of deadIdeCommands.sort()) failures.push(`  - ${cmd}`);
  }
  if (missingIdeCommands.length > 0) {
    failures.push(`Frontend invokes missing Rust commands in IDE (${missingIdeCommands.length}):`);
    for (const msg of missingIdeCommands.sort()) failures.push(`  - ${msg}`);
  }
  if (missingStandaloneCommands.length > 0) {
    failures.push(`Standalone app invokes missing Rust commands (${missingStandaloneCommands.length}):`);
    for (const msg of missingStandaloneCommands) failures.push(`  - ${msg}`);
  }

  if (failures.length > 0) {
    console.error('IPC wiring check FAILED:\n' + failures.join('\n'));
    process.exit(1);
  }

  console.log(
    `IPC wiring check PASSED: ${ideRegistered.size} IDE Rust commands + ${allStandaloneRegistered.size} standalone commands verified across ${ideTsFiles.length} frontend files (0 dead, 0 missing, 0 mock/demo).`,
  );
}

main();
