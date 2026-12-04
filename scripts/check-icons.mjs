#!/usr/bin/env node
/**
 * Dev Commander Icon Hygiene Audit (`pnpm icons:check`, Prompt 033)
 *
 * Verifies:
 * 1. Every static `<dc-icon name="...">` across `packages/` and `apps/` exists in `ICON_REGISTRY`.
 * 2. Zero leftover legacy ASCII icon button placeholders (`+F`, `+D`, raw `x` close buttons,
 *    raw `v`/`>` tree chevron buttons).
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
  'src-tauri',
  'target',
  'coverage',
  '.git',
]);

function extractRegisteredIconNames() {
  const registryPath = path.join(REPO_ROOT, 'packages/ui-kit/src/icons/icon-registry.ts');
  const src = fs.readFileSync(registryPath, 'utf8');
  const startIdx = src.indexOf('export const ICON_REGISTRY = {');
  const endIdx = src.indexOf('} as const satisfies Record<string, DcIconDefinition>;');
  if (startIdx < 0 || endIdx < 0) {
    throw new Error('Could not locate ICON_REGISTRY block in icon-registry.ts');
  }
  const block = src.slice(startIdx, endIdx);
  const names = new Set();
  const re = /^\s*(?:'([a-z0-9-]+)'|([a-z0-9-]+))\s*:\s*\{/gm;
  let match = re.exec(block);
  while (match) {
    const name = match[1] ?? match[2];
    if (name) {
      names.add(name);
    }
    match = re.exec(block);
  }
  return names;
}

function walkFiles(dir, out) {
  if (!fs.existsSync(dir)) return;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (IGNORED_DIRS.has(entry.name)) continue;
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      walkFiles(full, out);
    } else if (
      (entry.name.endsWith('.ts') || entry.name.endsWith('.html')) &&
      !entry.name.endsWith('.spec.ts')
    ) {
      out.push(full);
    }
  }
}

const registered = extractRegisteredIconNames();
const files = [];
walkFiles(path.join(REPO_ROOT, 'packages'), files);
walkFiles(path.join(REPO_ROOT, 'apps'), files);

let checkedUsages = 0;
const errors = [];

const staticIconRe = /<dc-icon\b[^>]*\bname="([a-z0-9-]+)"/g;
const legacyAsciiButtonRe =
  /<button\b[^>]*>\s*(?:\+F|\+D|x|&gt;|v)\s*<\/button>/g;

for (const file of files) {
  const rel = path.relative(REPO_ROOT, file);
  const content = fs.readFileSync(file, 'utf8');

  staticIconRe.lastIndex = 0;
  let m = staticIconRe.exec(content);
  while (m) {
    checkedUsages += 1;
    const iconName = m[1];
    if (!registered.has(iconName)) {
      errors.push(`${rel}: unknown <dc-icon name="${iconName}">`);
    }
    m = staticIconRe.exec(content);
  }

  legacyAsciiButtonRe.lastIndex = 0;
  let legacy = legacyAsciiButtonRe.exec(content);
  while (legacy) {
    errors.push(`${rel}: legacy ASCII icon button placeholder "${legacy[0].trim().slice(0, 80)}"`);
    legacy = legacyAsciiButtonRe.exec(content);
  }
}

if (errors.length > 0) {
  console.error('Icon check FAILED:\n - ' + errors.join('\n - '));
  process.exit(1);
}

console.log(
  `Icon check PASSED: ${checkedUsages} <dc-icon> usages verified across ${files.length} files against ${registered.size} registered SVG icons (0 invalid, 0 legacy placeholders).`,
);
