#!/usr/bin/env node
/**
 * Dev Commander Architecture Boundary Checker
 *
 * Enforces the monorepo dependency DAG defined in `.agents/rules/tauri-monorepo.md`:
 * - `packages/ui-kit` cannot import any other `@dev-commander/*` package or `apps/*`.
 * - `super-editor`, `file-compare`, `git-browser`, `shell-console` must NEVER import
 *   `@dev-commander/ide-workbench` or `apps/*`.
 * - Standalone apps (`apps/*-app`) must NEVER import `@dev-commander/ide-workbench`
 *   or sibling `apps/*`.
 * - No package or app may introduce circular dependencies between `@dev-commander/*` packages.
 * - File-size gate (Prompt 024): No production TypeScript (`packages/`, `apps/`) or Rust
 *   (`crates/`, `apps/`) source file may exceed 1,000 lines unless listed in the decreasing
 *   `scripts/file-size-allowlist.json` with an exact per-file line cap. Allowlisted files may
 *   never grow above their cap, and stale allowlist entries (<= 1,000 lines or removed) fail.
 *
 * Pure Node ESM, zero external dependencies.
 */

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, '..');

const SCOPE_PREFIX = '@dev-commander/';
const SOURCE_EXTENSIONS = new Set(['.ts', '.mts', '.cts', '.js', '.mjs', '.cjs']);
const IGNORED_DIRS = new Set([
  'node_modules',
  'dist',
  '.angular',
  'src-tauri',
  'target',
  'coverage',
  '.git',
]);

/**
 * Allowed `@dev-commander/*` package names per workspace unit (`packages/<name>` or `apps/<name>`).
 * Keys are unit IDs like `packages/ui-kit` or `apps/ide`.
 */
const ALLOWED_DEPS = {
  'packages/ui-kit': new Set([]),
  'packages/super-editor': new Set(['ui-kit']),
  'packages/file-compare': new Set(['ui-kit', 'super-editor']),
  'packages/git-browser': new Set(['ui-kit', 'file-compare']),
  'packages/shell-console': new Set(['ui-kit']),
  'packages/tauri-adapters': new Set([
    'ui-kit',
    'super-editor',
    'file-compare',
    'git-browser',
    'shell-console',
  ]),
  'packages/ide-workbench': new Set([
    'ui-kit',
    'super-editor',
    'file-compare',
    'git-browser',
    'shell-console',
  ]),
  'apps/super-editor-app': new Set(['ui-kit', 'super-editor', 'tauri-adapters']),
  'apps/file-compare-app': new Set(['ui-kit', 'super-editor', 'file-compare', 'tauri-adapters']),
  'apps/git-browser-app': new Set(['ui-kit', 'file-compare', 'git-browser', 'tauri-adapters']),
  'apps/shell-app': new Set(['ui-kit', 'shell-console', 'tauri-adapters']),
  'apps/ide': new Set([
    'ui-kit',
    'super-editor',
    'file-compare',
    'git-browser',
    'shell-console',
    'tauri-adapters',
    'ide-workbench',
  ]),
};

/**
 * Tokenizes JS/TS source into minimal tokens (identifiers, strings, punctuation)
 * while skipping comments and template literals and preserving exact 1-based line numbers.
 */
function tokenizeSource(source) {
  const tokens = [];
  const len = source.length;
  let i = 0;
  let line = 1;

  while (i < len) {
    const ch = source[i];
    const next = i + 1 < len ? source[i + 1] : '';

    if (ch === '\n') {
      line += 1;
      i += 1;
      continue;
    }
    if (ch === ' ' || ch === '\t' || ch === '\r') {
      i += 1;
      continue;
    }

    // Single-line comment
    if (ch === '/' && next === '/') {
      i += 2;
      while (i < len && source[i] !== '\n') {
        i += 1;
      }
      continue;
    }

    // Multi-line comment
    if (ch === '/' && next === '*') {
      i += 2;
      while (i < len) {
        if (source[i] === '\n') {
          line += 1;
        }
        if (source[i] === '*' && i + 1 < len && source[i + 1] === '/') {
          i += 2;
          break;
        }
        i += 1;
      }
      continue;
    }

    // Template literal (skipped; Angular inline templates & sample strings live here)
    if (ch === '`') {
      i += 1;
      while (i < len) {
        const c = source[i];
        if (c === '\\') {
          if (i + 1 < len && source[i + 1] === '\n') {
            line += 1;
          }
          i += 2;
          continue;
        }
        if (c === '\n') {
          line += 1;
          i += 1;
          continue;
        }
        if (c === '`') {
          i += 1;
          break;
        }
        i += 1;
      }
      tokens.push({ type: 'template', value: '', line });
      continue;
    }

    // Quoted string literal
    if (ch === "'" || ch === '"') {
      const quote = ch;
      const startLine = line;
      i += 1;
      let val = '';
      while (i < len) {
        const c = source[i];
        if (c === '\\') {
          if (i + 1 < len) {
            if (source[i + 1] === '\n') {
              line += 1;
            }
            val += source[i + 1];
            i += 2;
            continue;
          }
        }
        if (c === '\n') {
          line += 1;
          i += 1;
          break;
        }
        if (c === quote) {
          i += 1;
          break;
        }
        val += c;
        i += 1;
      }
      tokens.push({ type: 'string', value: val, line: startLine });
      continue;
    }

    // Identifier
    if (/[A-Za-z_$]/.test(ch)) {
      const start = i;
      const startLine = line;
      i += 1;
      while (i < len && /[A-Za-z0-9_$]/.test(source[i])) {
        i += 1;
      }
      tokens.push({ type: 'ident', value: source.slice(start, i), line: startLine });
      continue;
    }

    // Punctuation
    tokens.push({ type: 'punct', value: ch, line });
    i += 1;
  }

  return tokens;
}

/**
 * Extracts all static `import ... from '...'`, side-effect `import '...'`,
 * `export ... from '...'`, and dynamic `import('...')` specifiers with exact line numbers.
 */
function extractImportSpecifiers(source) {
  const tokens = tokenizeSource(source);
  const specifiers = [];

  for (let i = 0; i < tokens.length; i += 1) {
    const tok = tokens[i];
    if (tok.type !== 'ident') {
      continue;
    }

    // Dynamic import: import('...')
    if (tok.value === 'import' && tokens[i + 1]?.type === 'punct' && tokens[i + 1].value === '(') {
      const arg = tokens[i + 2];
      if (arg?.type === 'string') {
        specifiers.push({ specifier: arg.value, line: arg.line });
      }
      continue;
    }

    // Ensure `import` / `export` is not a property access (`foo.import`)
    const prev = i > 0 ? tokens[i - 1] : null;
    if (prev?.type === 'punct' && prev.value === '.') {
      continue;
    }

    if (tok.value === 'import') {
      // Side-effect import: import '...'
      if (tokens[i + 1]?.type === 'string') {
        specifiers.push({ specifier: tokens[i + 1].value, line: tokens[i + 1].line });
        i += 1;
        continue;
      }

      // Scan forward until `from` + string, or statement boundary `;`
      let j = i + 1;
      let braceDepth = 0;
      while (j < tokens.length) {
        const cur = tokens[j];
        if (cur.type === 'punct') {
          if (cur.value === '{') braceDepth += 1;
          else if (cur.value === '}') braceDepth = Math.max(0, braceDepth - 1);
          else if (cur.value === ';' && braceDepth === 0) break;
        }
        if (
          braceDepth === 0 &&
          cur.type === 'ident' &&
          cur.value === 'from' &&
          tokens[j + 1]?.type === 'string'
        ) {
          specifiers.push({ specifier: tokens[j + 1].value, line: tokens[j + 1].line });
          i = j + 1;
          break;
        }
        j += 1;
      }
      continue;
    }

    if (tok.value === 'export') {
      // Re-export: export * from '...' | export { ... } from '...' | export type { ... } from '...'
      let j = i + 1;
      let braceDepth = 0;
      let sawDeclarationKeyword = false;
      while (j < tokens.length) {
        const cur = tokens[j];
        if (braceDepth === 0 && cur.type === 'ident') {
          if (
            cur.value === 'const' ||
            cur.value === 'let' ||
            cur.value === 'var' ||
            cur.value === 'function' ||
            cur.value === 'class' ||
            cur.value === 'interface' ||
            cur.value === 'enum' ||
            cur.value === 'abstract' ||
            cur.value === 'default'
          ) {
            sawDeclarationKeyword = true;
            break;
          }
          if (cur.value === 'from' && tokens[j + 1]?.type === 'string') {
            specifiers.push({ specifier: tokens[j + 1].value, line: tokens[j + 1].line });
            i = j + 1;
            break;
          }
        }
        if (cur.type === 'punct') {
          if (cur.value === '{') braceDepth += 1;
          else if (cur.value === '}') braceDepth = Math.max(0, braceDepth - 1);
          else if ((cur.value === ';' || cur.value === '=') && braceDepth === 0) break;
        }
        j += 1;
      }
      if (sawDeclarationKeyword) {
        continue;
      }
    }
  }

  return specifiers;
}

function listWorkspaceUnits(baseDirName) {
  const basePath = path.join(REPO_ROOT, baseDirName);
  if (!fs.existsSync(basePath)) {
    return [];
  }
  return fs
    .readdirSync(basePath, { withFileTypes: true })
    .filter((entry) => entry.isDirectory() && !entry.name.startsWith('.'))
    .map((entry) => {
      const unitId = `${baseDirName}/${entry.name}`;
      const absDir = path.join(basePath, entry.name);
      const pkgJsonPath = path.join(absDir, 'package.json');
      let pkgName = null;
      let pkgJson = null;
      if (fs.existsSync(pkgJsonPath)) {
        pkgJson = JSON.parse(fs.readFileSync(pkgJsonPath, 'utf8'));
        pkgName = typeof pkgJson.name === 'string' ? pkgJson.name : null;
      }
      return {
        unitId,
        kind: baseDirName === 'packages' ? 'package' : 'app',
        shortName: entry.name,
        pkgName,
        absDir,
        pkgJsonPath,
        pkgJson,
      };
    });
}

function collectSourceFiles(dirPath, out = []) {
  if (!fs.existsSync(dirPath)) {
    return out;
  }
  const entries = fs.readdirSync(dirPath, { withFileTypes: true });
  for (const entry of entries) {
    if (IGNORED_DIRS.has(entry.name)) {
      continue;
    }
    const fullPath = path.join(dirPath, entry.name);
    if (entry.isDirectory()) {
      collectSourceFiles(fullPath, out);
    } else if (entry.isFile() && SOURCE_EXTENSIONS.has(path.extname(entry.name))) {
      out.push(fullPath);
    }
  }
  return out;
}

function resolveUnitFromPath(absTargetPath) {
  const rel = path.relative(REPO_ROOT, absTargetPath).replace(/\\/g, '/');
  const segments = rel.split('/');
  if (segments.length >= 2 && (segments[0] === 'packages' || segments[0] === 'apps')) {
    return {
      unitId: `${segments[0]}/${segments[1]}`,
      kind: segments[0] === 'packages' ? 'package' : 'app',
      shortName: segments[1],
    };
  }
  return null;
}

function parseScopedTarget(specifier, unitByPkgName) {
  if (!specifier.startsWith(SCOPE_PREFIX)) {
    return null;
  }
  const rest = specifier.slice(SCOPE_PREFIX.length);
  const pkgShort = rest.split('/')[0];
  const fullPkgName = `${SCOPE_PREFIX}${pkgShort}`;
  const targetUnit = unitByPkgName.get(fullPkgName);
  if (targetUnit) {
    return {
      unitId: targetUnit.unitId,
      kind: targetUnit.kind,
      shortName: targetUnit.shortName,
      pkgName: fullPkgName,
    };
  }
  return {
    unitId: `packages/${pkgShort}`,
    kind: 'package',
    shortName: pkgShort,
    pkgName: fullPkgName,
  };
}

function validateEdge(sourceUnit, target, location, specifier, violations) {
  // Self-import within the same unit is allowed.
  if (target.unitId === sourceUnit.unitId) {
    return;
  }

  // Rule 1: Nobody may import another app (`apps/*`).
  if (target.kind === 'app') {
    violations.push(
      `${location}: forbidden import of app "${target.unitId}" via "${specifier}" from "${sourceUnit.unitId}"`,
    );
    return;
  }

  // Rule 2: Explicit DAG check when unit is listed in ALLOWED_DEPS.
  const allowed = ALLOWED_DEPS[sourceUnit.unitId];
  if (allowed) {
    if (!allowed.has(target.shortName)) {
      const allowedList = allowed.size > 0 ? [...allowed].join(', ') : '(none)';
      violations.push(
        `${location}: "${sourceUnit.unitId}" is not allowed to import "@dev-commander/${target.shortName}" via "${specifier}" (allowed: ${allowedList})`,
      );
    }
    return;
  }

  // Fallback rule for any new package outside ALLOWED_DEPS: never import ide-workbench.
  if (sourceUnit.kind === 'package' && target.shortName === 'ide-workbench') {
    violations.push(
      `${location}: standalone package "${sourceUnit.unitId}" must not import "@dev-commander/ide-workbench" via "${specifier}"`,
    );
  }
}

function detectCycles(graph) {
  const state = new Map(); // 0 = unvisited, 1 = visiting, 2 = visited
  const stack = [];
  const cycles = [];
  const seenCycleKeys = new Set();

  function dfs(node) {
    state.set(node, 1);
    stack.push(node);

    const neighbors = graph.get(node) ?? new Set();
    for (const next of neighbors) {
      const nextState = state.get(next) ?? 0;
      if (nextState === 1) {
        const idx = stack.indexOf(next);
        const cycle = [...stack.slice(idx), next];
        const key = cycle.join(' -> ');
        if (!seenCycleKeys.has(key)) {
          seenCycleKeys.add(key);
          cycles.push(key);
        }
      } else if (nextState === 0) {
        dfs(next);
      }
    }

    stack.pop();
    state.set(node, 2);
  }

  for (const node of graph.keys()) {
    if ((state.get(node) ?? 0) === 0) {
      dfs(node);
    }
  }

  return cycles;
}

function main() {
  const packageUnits = listWorkspaceUnits('packages');
  const appUnits = listWorkspaceUnits('apps');
  const allUnits = [...packageUnits, ...appUnits];

  const unitByPkgName = new Map();
  for (const unit of allUnits) {
    if (unit.pkgName) {
      unitByPkgName.set(unit.pkgName, unit);
    }
  }

  const violations = [];
  const graph = new Map();
  for (const unit of allUnits) {
    graph.set(unit.unitId, new Set());
  }

  let scannedFiles = 0;
  let inspectedEdges = 0;

  for (const unit of allUnits) {
    // 1. Validate package.json dependencies
    if (unit.pkgJson) {
      const depGroups = [
        unit.pkgJson.dependencies,
        unit.pkgJson.peerDependencies,
        unit.pkgJson.devDependencies,
        unit.pkgJson.optionalDependencies,
      ];
      const relPkgPath = path.relative(REPO_ROOT, unit.pkgJsonPath).replace(/\\/g, '/');
      for (const group of depGroups) {
        if (!group || typeof group !== 'object') {
          continue;
        }
        for (const depName of Object.keys(group)) {
          const target = parseScopedTarget(depName, unitByPkgName);
          if (!target) {
            continue;
          }
          inspectedEdges += 1;
          if (target.unitId !== unit.unitId) {
            graph.get(unit.unitId)?.add(target.unitId);
          }
          validateEdge(unit, target, `${relPkgPath}:1`, depName, violations);
        }
      }
    }

    // 2. Validate source file imports and exports
    const files = collectSourceFiles(unit.absDir);
    for (const filePath of files) {
      scannedFiles += 1;
      const relFile = path.relative(REPO_ROOT, filePath).replace(/\\/g, '/');
      const source = fs.readFileSync(filePath, 'utf8');
      const specifiers = extractImportSpecifiers(source);

      for (const { specifier, line } of specifiers) {
        const location = `${relFile}:${line}`;

        if (specifier.startsWith(SCOPE_PREFIX)) {
          const target = parseScopedTarget(specifier, unitByPkgName);
          if (target) {
            inspectedEdges += 1;
            if (target.unitId !== unit.unitId) {
              graph.get(unit.unitId)?.add(target.unitId);
            }
            validateEdge(unit, target, location, specifier, violations);
          }
          continue;
        }

        if (specifier.startsWith('.')) {
          const resolvedAbs = path.resolve(path.dirname(filePath), specifier);
          const target = resolveUnitFromPath(resolvedAbs);
          if (target && target.unitId !== unit.unitId) {
            inspectedEdges += 1;
            graph.get(unit.unitId)?.add(target.unitId);
            validateEdge(unit, target, location, specifier, violations);
          }
        }
      }
    }
  }

const MAX_SOURCE_LINES = 1000;
const FILE_SIZE_IGNORED_DIRS = new Set([
  'node_modules',
  'dist',
  '.angular',
  'target',
  'coverage',
  '.git',
]);

function collectSizeCheckedFiles(dir, kind, out) {
  if (!fs.existsSync(dir)) return;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    if (FILE_SIZE_IGNORED_DIRS.has(entry.name)) continue;
    const full = path.join(dir, entry.name);
    const rel = path.relative(REPO_ROOT, full).replace(/\\/g, '/');
    if (entry.isDirectory()) {
      if (kind === 'rs' && (entry.name === 'tests' || entry.name === 'benches')) continue;
      collectSizeCheckedFiles(full, kind, out);
    } else if (entry.isFile()) {
      if (kind === 'ts') {
        if (!rel.endsWith('.ts')) continue;
        if (rel.endsWith('.spec.ts') || rel.endsWith('.test.ts') || rel.endsWith('.d.ts')) continue;
        if (rel.startsWith('packages/tauri-adapters/src/generated/')) continue;
      } else {
        if (!rel.endsWith('.rs')) continue;
        if (rel.endsWith('/tests.rs') || rel.includes('/tests/')) continue;
      }
      out.push({ abs: full, rel });
    }
  }
}

function checkSourceFileSizes(violations) {
  const allowlistPath = path.join(__dirname, 'file-size-allowlist.json');
  const raw = JSON.parse(fs.readFileSync(allowlistPath, 'utf8'));
  const maxLines = typeof raw.maxLines === 'number' ? raw.maxLines : MAX_SOURCE_LINES;
  const caps = raw.caps && typeof raw.caps === 'object' ? raw.caps : {};

  const files = [];
  collectSizeCheckedFiles(path.join(REPO_ROOT, 'packages'), 'ts', files);
  collectSizeCheckedFiles(path.join(REPO_ROOT, 'apps'), 'ts', files);
  collectSizeCheckedFiles(path.join(REPO_ROOT, 'crates'), 'rs', files);
  collectSizeCheckedFiles(path.join(REPO_ROOT, 'apps'), 'rs', files);

  const seen = new Set();
  for (const { abs, rel } of files) {
    seen.add(rel);
    const content = fs.readFileSync(abs, 'utf8');
    const lineCount = content.length === 0 ? 0 : content.split(/\r?\n/).length;
    const cap = caps[rel];

    if (lineCount > maxLines) {
      if (cap === undefined) {
        violations.push(
          `file-size: ${rel} has ${lineCount} lines (exceeds ${maxLines}-line limit; split into focused modules)`,
        );
      } else if (lineCount > cap) {
        violations.push(
          `file-size: allowlisted legacy file ${rel} grew to ${lineCount} lines (exceeds cap ${cap}; legacy allowlist files may only shrink)`,
        );
      }
    } else if (cap !== undefined) {
      violations.push(
        `file-size: stale allowlist entry ${rel} is now ${lineCount} lines (<= ${maxLines}); remove it from scripts/file-size-allowlist.json`,
      );
    }
  }

  for (const rel of Object.keys(caps)) {
    if (!seen.has(rel)) {
      violations.push(
        `file-size: stale allowlist entry ${rel} no longer exists; remove it from scripts/file-size-allowlist.json`,
      );
    }
  }

  return { checkedCount: files.length, allowlistCount: Object.keys(caps).length };
}

  // 3. Detect circular dependencies across workspace units
  const cycles = detectCycles(graph);
  for (const cycle of cycles) {
    violations.push(`circular dependency detected: ${cycle}`);
  }

  // 4. Enforce 1,000-line maximum source file size with decreasing legacy allowlist
  const sizeStats = checkSourceFileSizes(violations);

  if (violations.length > 0) {
    console.error(`Boundary check FAILED (${violations.length} violation(s)):`);
    for (const violation of violations) {
      console.error(`  - ${violation}`);
    }
    process.exit(1);
  }

  console.log(
    `Boundary check PASSED: ${packageUnits.length} packages, ${appUnits.length} apps, ${scannedFiles} source files, ${inspectedEdges} workspace edges, ${sizeStats.checkedCount} TS+Rust files size-checked (${sizeStats.allowlistCount} capped legacy allowlist entries, 0 violations, 0 cycles).`,
  );
}

main();
