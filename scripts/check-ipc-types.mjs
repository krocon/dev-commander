#!/usr/bin/env node
/**
 * Dev Commander Rust -> TypeScript IPC Type & Fixture Generator / Drift Check
 *
 * Usage:
 *   node scripts/check-ipc-types.mjs           # Drift check (CI & `pnpm check`)
 *   node scripts/check-ipc-types.mjs --write   # Regenerate & format committed files
 */

import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, '..');

const COMMITTED_TS = path.join(REPO_ROOT, 'packages/tauri-adapters/src/generated/ipc-types.ts');
const COMMITTED_FIXTURES = path.join(
  REPO_ROOT,
  'packages/tauri-adapters/src/generated/ipc-contract-fixtures.ts',
);

const writeMode = process.argv.includes('--write');

function normalizeEslintStylistics(tsSource) {
  // Replace `{ [key in string|number]: V }` (and optional `?`) with `Record<K, V>`
  // so generated output satisfies `@typescript-eslint/consistent-indexed-object-style`
  // without disabling any ESLint rules. Only inside `export type JsonValue = ...` itself
  // must the recursive object branch stay an index signature (TS2456 forbids circular `Record`).
  return tsSource
    .replace(
      /^(export type JsonValue = [^\n;]+?)\{\s*\[key in string\]\??:\s*JsonValue\s*\}([^\n;]*;)/m,
      '$1{ [key: string]: JsonValue | undefined }$2',
    )
    .replace(/\{\s*\[key in (string|number)\]\?:\s*([^}]+?)\s*\}/g, 'Partial<Record<$1, $2>>')
    .replace(/\{\s*\[key in (string|number)\]:\s*([^}]+?)\s*\}/g, 'Record<$1, $2>');
}

function runPrettier(filePath) {
  const prettierEntry = path.join(REPO_ROOT, 'node_modules', 'prettier', 'bin', 'prettier.cjs');
  execFileSync(
    process.execPath,
    [prettierEntry, '--config', path.join(REPO_ROOT, '.prettierrc'), '--write', filePath],
    {
      cwd: REPO_ROOT,
      stdio: 'pipe',
    },
  );
}

function main() {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'dc-ipc-types-'));
  const tmpTs = path.join(tmpDir, 'ipc-types.ts');
  const tmpFixtures = path.join(tmpDir, 'ipc-contract-fixtures.ts');

  try {
    execFileSync(
      'cargo',
      [
        'run',
        '--quiet',
        '-p',
        'dev-commander-ide',
        '--example',
        'export_ipc_types',
        '--',
        '--out-ts',
        tmpTs,
        '--out-fixtures',
        tmpFixtures,
      ],
      {
        cwd: REPO_ROOT,
        stdio: ['ignore', 'pipe', 'inherit'],
      },
    );

    const normalizedTs = normalizeEslintStylistics(fs.readFileSync(tmpTs, 'utf8'));
    fs.writeFileSync(tmpTs, normalizedTs, 'utf8');
    runPrettier(tmpTs);
    runPrettier(tmpFixtures);

    if (writeMode) {
      fs.mkdirSync(path.dirname(COMMITTED_TS), { recursive: true });
      fs.copyFileSync(tmpTs, COMMITTED_TS);
      fs.copyFileSync(tmpFixtures, COMMITTED_FIXTURES);
      console.log(
        `Generated & formatted:\n  - ${path.relative(REPO_ROOT, COMMITTED_TS)}\n  - ${path.relative(REPO_ROOT, COMMITTED_FIXTURES)}`,
      );
      return;
    }

    const drift = [];
    for (const [label, committedPath, generatedPath] of [
      ['ipc-types.ts', COMMITTED_TS, tmpTs],
      ['ipc-contract-fixtures.ts', COMMITTED_FIXTURES, tmpFixtures],
    ]) {
      if (!fs.existsSync(committedPath)) {
        drift.push(
          `${label}: committed file is missing (${path.relative(REPO_ROOT, committedPath)})`,
        );
        continue;
      }
      const committed = fs.readFileSync(committedPath, 'utf8').replace(/\r\n/g, '\n');
      const generated = fs.readFileSync(generatedPath, 'utf8').replace(/\r\n/g, '\n');
      if (committed !== generated) {
        const cLines = committed.split('\n');
        const gLines = generated.split('\n');
        let firstDiffLine = 1;
        const maxLen = Math.max(cLines.length, gLines.length);
        for (let i = 0; i < maxLen; i++) {
          if (cLines[i] !== gLines[i]) {
            firstDiffLine = i + 1;
            break;
          }
        }
        drift.push(
          `${label}: DRIFT detected at line ${firstDiffLine}\n` +
            `    committed: ${JSON.stringify(cLines[firstDiffLine - 1] ?? '<EOF>')}\n` +
            `    generated: ${JSON.stringify(gLines[firstDiffLine - 1] ?? '<EOF>')}`,
        );
      }
    }

    if (drift.length > 0) {
      console.error('IPC type drift check FAILED (Rust DTOs and generated TS types diverged):');
      for (const item of drift) {
        console.error(`  - ${item}`);
      }
      console.error('\nRun `pnpm ipc:types:generate` to update generated IPC types and fixtures.');
      process.exit(1);
    }

    const tsContent = fs.readFileSync(COMMITTED_TS, 'utf8');
    const hostingResponseTypes = [
      'VcsAccount',
      'RemoteRepositorySummary',
      'RemoteRepositoryPage',
      'CloneTargetValidation',
      'CloneProgressEvent',
    ];
    for (const typeName of hostingResponseTypes) {
      const match = new RegExp(`export interface ${typeName}\\s*\\{([\\s\\S]*?)\\n\\}`, 'm').exec(
        tsContent,
      );
      if (!match) {
        console.error(`IPC security check FAILED: missing ${typeName} in ipc-types.ts`);
        process.exit(1);
      }
      if (/\b(token|password|secret|apiKey|accessToken|authHeader)\??\s*:/i.test(match[1])) {
        console.error(
          `IPC security check FAILED: ${typeName} in ipc-types.ts must not expose a token/secret field`,
        );
        process.exit(1);
      }
    }
    const typeCount = (tsContent.match(/^export (?:type|interface) /gm) ?? []).length;
    console.log(
      `IPC type drift check PASSED: ${typeCount} generated Rust->TS types and 27 domain contract fixtures are up to date.`,
    );
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}

main();
