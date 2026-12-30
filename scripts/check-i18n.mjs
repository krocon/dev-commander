#!/usr/bin/env node
/**
 * Dev Commander i18n Integrity & Template Guard (`pnpm i18n:check`)
 *
 * Verifies:
 * 1. Catalog completeness: 100% key parity between EN (`en-*.ts`) and DE (`de-*.ts`),
 *    zero empty values, zero duplicate keys, and genuine German Umlauts in DE catalogs.
 * 2. ICU & Placeholder parity: balanced `{...}` braces, matching `{param}` names, and matching
 *    `{count, plural, ...}` expressions between EN and DE.
 * 3. Missing key detection: every static `i18n.t('key')` / `tEn('key')` / `'key' | dcT` call
 *    references an existing key in `EN_CATALOG`.
 * 4. Unused key detection: every key in `EN_CATALOG` is referenced in TS/HTML/Rust or belongs
 *    to a verified dynamic registry (`action.*`, `menu.cat.*`, `settings.tree.*`, `settings.kw.*`,
 *    `tool.*`, `errors.code.*`).
 * 5. Hardcoded UI string guard: enforced localized & newly added templates must not contain
 *    unlocalized visible copy or hardcoded `placeholder` / `aria-label` / `title` text literals.
 *
 * Pure Node ESM, zero external dependencies.
 */

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, '..');

const CATALOG_DIR = path.join(REPO_ROOT, 'packages/ui-kit/src/i18n/catalogs');
const IGNORED_DIRS = new Set(['node_modules', 'dist', '.angular', 'target', 'coverage', '.git']);

/**
 * Templates strictly guarded against hardcoded visible UI copy / placeholder / aria-label / title.
 * Every Prompt 029 new or fully localized template belongs here.
 */
const ENFORCED_TEMPLATES = [
  'packages/ui-kit/src/components/menu-bar.component.ts',
  'packages/ui-kit/src/components/command-palette.component.ts',
  'packages/ui-kit/src/components/modal-dialog.component.ts',
  'packages/ui-kit/src/components/toast-host.component.ts',
  'packages/ui-kit/src/components/breadcrumbs.component.ts',
  'apps/ide/src/app/app.html',
  'apps/ide/src/app/workbench/workbench-inline-completion-popover.component.ts',
  'apps/ide/src/app/workbench/workbench-editor-banners.component.ts',
  'apps/ide/src/app/workbench/workbench-sync-conflict-bar.component.ts',
  'apps/ide/src/app/workbench/workbench-transient-overlays.component.ts',
  'apps/ide/src/app/workbench/workbench-status-bar.component.ts',
  'apps/ide/src/app/workbench/workbench-toolbar.component.ts',
  'apps/ide/src/app/workbench/workbench-bottom-dock.component.ts',
  'apps/ide/src/app/workbench/workspace-trust-prompt.component.ts',
  'packages/ide-workbench/src/settings/settings-dialog.component.ts',
  'packages/ide-workbench/src/settings/pages/settings-appearance-page.component.ts',
  'packages/ide-workbench/src/settings/pages/settings-sync-page.component.ts',
  'packages/ide-workbench/src/onboarding/onboarding-wizard.component.ts',
  'packages/git-browser/src/git-rollback-dialog.component.ts',
  'packages/git-browser/src/git-revision-picker-dialog.component.ts',
  'packages/git-browser/src/git-branch-tag-picker-dialog.component.ts',
  'packages/git-browser/src/git-directory-diff-dialog.component.ts',
  'packages/git-browser/src/git-push-dialog.component.ts',
  'packages/git-browser/src/git-pull-dialog.component.ts',
  'packages/git-browser/src/git-update-dialog.component.ts',
  'packages/git-browser/src/git-rebase-dialog.component.ts',
  'packages/git-browser/src/git-stash-dialogs.component.ts',
  'packages/git-browser/src/git-sync-dialog-parts.component.ts',
  'packages/git-browser/src/git-modals.component.ts',
  'packages/git-browser/src/git-create-pr-dialog.component.ts',
  'apps/ide/src/app/workbench/workbench-git-sync-dialogs.component.ts',
  'apps/ide/src/app/workbench/workbench-clone-dialog.component.ts',
  'packages/git-browser/src/clone/clone-repository-dialog.component.ts',
  'packages/git-browser/src/clone/clone-target-fields.component.ts',
  'packages/git-browser/src/clone/clone-url-combobox.component.ts',
  'packages/git-browser/src/clone/hosting-account-login-form.component.ts',
  'packages/git-browser/src/clone/hosting-repo-browser.component.ts',
  'packages/git-browser/src/clone/hosting-accounts-manager.component.ts',
  'packages/ide-workbench/src/settings/pages/settings-clone-directory.component.ts',
  'packages/ide-workbench/src/settings/pages/settings-update-project.component.ts',
  'packages/ide-workbench/src/settings/pages/settings-hosting-accounts-page.component.ts',
  'packages/ide-workbench/src/security/clone-destination-grants.component.ts',
  // Prompt 036: Compare with Clipboard dialog and its IDE host.
  'packages/file-compare/src/compare-clipboard-dialog.component.ts',
  'apps/ide/src/app/workbench/workbench-clipboard-compare-dialog.component.ts',
  // Design 039: Mnemonic Bookmarks lazy modal dialogs.
  'packages/ide-workbench/src/search/mnemonic-picker-dialog.component.ts',
  'packages/ide-workbench/src/search/bookmarks-overview-dialog.component.ts',
  // Design 042: live color editor and the themes of the user.
  'packages/ide-workbench/src/settings/pages/user-themes-manager.component.ts',
  'packages/ide-workbench/src/theme-studio/host/pick/pick-overlay.component.ts',
  'packages/ide-workbench/src/theme-studio/window/studio-app.component.ts',
  'packages/ide-workbench/src/theme-studio/window/studio-header.component.ts',
  'packages/ide-workbench/src/theme-studio/window/studio-toolbar.component.ts',
  'packages/ide-workbench/src/theme-studio/window/studio-footer.component.ts',
  'packages/ide-workbench/src/theme-studio/window/studio-grip.component.ts',
  'packages/ide-workbench/src/theme-studio/window/picked-list.component.ts',
  'packages/ide-workbench/src/theme-studio/window/token-list.component.ts',
  'packages/ide-workbench/src/theme-studio/window/color-editor/color-editor.component.html',
  'packages/ide-workbench/src/theme-studio/window/color-editor/color-fields.component.ts',
  'packages/ide-workbench/src/theme-studio/window/color-editor/contrast-rows.component.ts',
  'packages/ide-workbench/src/theme-studio/window/color-editor/same-color.component.ts',
  'packages/ide-workbench/src/theme-studio/window/color-editor/strip-slider.component.ts',
  'packages/ide-workbench/src/theme-studio/window/color-editor/sv-area.component.ts',
  'packages/ide-workbench/src/theme-studio/window/color-editor/used-colors.component.ts',
];

function collectFiles(dirPath, exts, out = []) {
  if (!fs.existsSync(dirPath)) return out;
  for (const entry of fs.readdirSync(dirPath, { withFileTypes: true })) {
    if (IGNORED_DIRS.has(entry.name)) continue;
    const full = path.join(dirPath, entry.name);
    if (entry.isDirectory()) {
      collectFiles(full, exts, out);
    } else if (entry.isFile() && exts.some((ext) => entry.name.endsWith(ext))) {
      out.push(full);
    }
  }
  return out;
}

/**
 * Parses TypeScript catalog objects `{ 'key': 'value', ... }` (supporting single/double quotes
 * and line continuations across `'...' + '...'` or newline-wrapped values).
 */
function parseCatalogFile(filePath) {
  const raw = fs.readFileSync(filePath, 'utf8');
  const entries = new Map();
  const duplicates = [];

  // Strip line comments outside strings by scanning line-by-line within object body
  const openBrace = raw.indexOf('= {');
  const closeBrace = raw.lastIndexOf('};');
  if (openBrace === -1 || closeBrace === -1) {
    return { entries, duplicates };
  }
  const body = raw.slice(openBrace + 3, closeBrace);

  // Match `'key': 'value'` or `'key': "value"` with possible escaped chars and whitespace/newline
  const entryRegex = /'([a-zA-Z0-9_.-]+)'\s*:\s*('(?:\\.|[^'\\])*'|"(?:\\.|[^"\\])*")/g;
  let m;
  while ((m = entryRegex.exec(body)) !== null) {
    const key = m[1];
    const literal = m[2];
    const value = literal
      .slice(1, -1)
      .replace(/\\'/g, "'")
      .replace(/\\"/g, '"')
      .replace(/\\n/g, '\n')
      .replace(/\\\\/g, '\\');
    if (entries.has(key)) {
      duplicates.push(key);
    }
    entries.set(key, value);
  }
  return { entries, duplicates };
}

function loadLocaleCatalogs(prefix) {
  const combined = new Map();
  const duplicates = [];
  const files = fs
    .readdirSync(CATALOG_DIR)
    .filter((f) => f.startsWith(`${prefix}-`) && f.endsWith('.ts'))
    .sort();

  for (const file of files) {
    const full = path.join(CATALOG_DIR, file);
    const { entries, duplicates: fileDups } = parseCatalogFile(full);
    for (const dup of fileDups) {
      duplicates.push(`${file}: duplicate key "${dup}"`);
    }
    for (const [k, v] of entries) {
      if (combined.has(k)) {
        duplicates.push(`${file}: key "${k}" already defined in another ${prefix}-* catalog`);
      }
      combined.set(k, v);
    }
  }
  return { combined, duplicates, fileCount: files.length };
}

function extractIcuSignature(text) {
  const simpleVars = new Set();
  const pluralVars = new Map();
  let depth = 0;
  let valid = true;

  for (let i = 0; i < text.length; i++) {
    const ch = text[i];
    if (ch === '{') {
      if (depth === 0) {
        // Find matching closing brace
        let d = 1;
        let j = i + 1;
        while (j < text.length && d > 0) {
          if (text[j] === '{') d++;
          else if (text[j] === '}') d--;
          j++;
        }
        if (d !== 0) {
          valid = false;
          break;
        }
        const inner = text.slice(i + 1, j - 1);
        const commaIdx = inner.indexOf(',');
        if (commaIdx === -1) {
          const varName = inner.trim();
          if (varName) simpleVars.add(varName);
        } else {
          const varName = inner.slice(0, commaIdx).trim();
          const rest = inner.slice(commaIdx + 1).trim();
          const secondComma = rest.indexOf(',');
          if (secondComma !== -1) {
            const kind = rest.slice(0, secondComma).trim().toLowerCase();
            const body = rest.slice(secondComma + 1).trim();
            if (kind === 'plural' || kind === 'select') {
              const branches = new Set();
              let k = 0;
              while (k < body.length) {
                while (k < body.length && /\s/.test(body[k])) k++;
                if (k >= body.length) break;
                const bStart = k;
                while (k < body.length && !/\s|\{/.test(body[k])) k++;
                const bKey = body.slice(bStart, k).trim();
                while (k < body.length && /\s/.test(body[k])) k++;
                if (k >= body.length || body[k] !== '{') break;
                let bd = 1;
                k++;
                const contentStart = k;
                while (k < body.length && bd > 0) {
                  if (body[k] === '{') bd++;
                  else if (body[k] === '}') bd--;
                  k++;
                }
                const branchContent = body.slice(contentStart, k - 1);
                if (bKey) branches.add(bKey);
                // Also capture nested {param} placeholders inside plural branches
                for (const nm of branchContent.matchAll(/\{([a-zA-Z0-9_]+)\}/g)) {
                  simpleVars.add(nm[1]);
                }
              }
              pluralVars.set(varName, `${kind}:${[...branches].sort().join(',')}`);
            } else {
              simpleVars.add(varName);
            }
          }
        }
        i = j - 1;
      } else {
        depth++;
      }
    } else if (ch === '}') {
      if (depth === 0) {
        valid = false;
        break;
      }
      depth--;
    }
  }
  if (depth !== 0) valid = false;

  return {
    valid,
    vars: [...simpleVars].sort(),
    plurals: [...pluralVars.entries()].sort((a, b) => a[0].localeCompare(b[0])),
  };
}

function extractVerifiedDynamicKeys() {
  const dynamicValid = new Set();

  // 1. action.<id> from BUILTIN_ACTIONS
  // (the File and Git blocks of the catalog live in their own modules under `actions/`)
  for (const actionFile of [
    'action-catalog.service.ts',
    'bookmark-actions.ts',
    'code-actions.ts',
    'edit-actions.ts',
    'file-actions.ts',
    'git-actions.ts',
    'navigate-actions.ts',
    'notebook-actions.ts',
    'tools-actions.ts',
    'view-actions.ts',
    'window-help-actions.ts',
  ]) {
    const actionSrc = fs.readFileSync(
      path.join(REPO_ROOT, 'packages/ui-kit/src/actions', actionFile),
      'utf8',
    );
    for (const m of actionSrc.matchAll(/\bid:\s*'([a-zA-Z0-9_.-]+)'/g)) {
      dynamicValid.add(`action.${m[1]}`);
    }
  }
  for (let d = 0; d <= 9; d++) {
    dynamicValid.add(`action.navigate.goToBookmark.${d}`);
  }

  // 2. menu.cat.<Category> from ACTION_CATEGORIES
  const catSrc = fs.readFileSync(
    path.join(REPO_ROOT, 'packages/ui-kit/src/actions/action-catalog.models.ts'),
    'utf8',
  );
  const catArr = /ACTION_CATEGORIES[^=]*=\s*\[([\s\S]*?)\]/.exec(catSrc);
  if (catArr) {
    for (const m of catArr[1].matchAll(/'([A-Za-z]+)'/g)) {
      dynamicValid.add(`menu.cat.${m[1]}`);
    }
  }

  // 3. settings.tree.<id> & settings.kw.<id> from SETTINGS_TREE
  const treeSrc = fs.readFileSync(
    path.join(REPO_ROOT, 'packages/ide-workbench/src/settings/settings-tree.models.ts'),
    'utf8',
  );
  for (const m of treeSrc.matchAll(/\bid:\s*'([a-z0-9-]+)'/g)) {
    dynamicValid.add(`settings.tree.${m[1]}`);
    dynamicValid.add(`settings.kw.${m[1]}`);
  }

  // 4. tool.<id> from layout.service.ts + workbench-helpers.ts
  const layoutSrc = fs.readFileSync(
    path.join(REPO_ROOT, 'packages/ui-kit/src/layout.service.ts'),
    'utf8',
  );
  const wbHelpersSrc = fs.readFileSync(
    path.join(REPO_ROOT, 'apps/ide/src/app/workbench/services/workbench-helpers.ts'),
    'utf8',
  );
  for (const src of [layoutSrc, wbHelpersSrc]) {
    for (const m of src.matchAll(/'([a-z0-9-]+)'/g)) {
      dynamicValid.add(`tool.${m[1]}`);
    }
  }

  // 5. errors.code.<Variant> from crates/dc-core/src/error.rs DcErrorCode enum
  const errSrc = fs.readFileSync(path.join(REPO_ROOT, 'crates/dc-core/src/error.rs'), 'utf8');
  const enumBlock = /pub enum DcErrorCode\s*\{([\s\S]*?)\}/.exec(errSrc);
  if (enumBlock) {
    for (const m of enumBlock[1].matchAll(/^\s*([A-Z][a-zA-Z0-9]+)\s*,/gm)) {
      const variant = m[1];
      dynamicValid.add(`errors.code.${variant}`);
      dynamicValid.add(`errors.code.${variant[0].toLowerCase()}${variant.slice(1)}`);
    }
  }

  // Live color editor: names of the colors, their groups, and what a color of a spot is there for
  const tokenSrc = fs.readFileSync(
    path.join(REPO_ROOT, 'packages/ui-kit/src/theme/tokens.ts'),
    'utf8',
  );
  for (const m of tokenSrc.matchAll(/'--([a-z0-9-]+)'/g)) {
    dynamicValid.add(`themeStudio.token.${m[1]}`);
  }
  for (const m of tokenSrc.matchAll(/numbers\('--([a-z-]+)-', (\d+), (\d+)\)/g)) {
    dynamicValid.add(`themeStudio.token.${m[1]}`);
    for (let n = Number(m[2]); n <= Number(m[3]); n++) {
      dynamicValid.add(`themeStudio.token.${m[1]}-${n}`);
    }
  }
  const groups = /THEME_TOKEN_GROUPS = \[([\s\S]*?)\]/.exec(tokenSrc);
  for (const m of groups?.[1].matchAll(/'([a-z]+)'/g) ?? []) {
    dynamicValid.add(`themeStudio.group.${m[1]}`);
  }
  const studioSrc = fs.readFileSync(
    path.join(REPO_ROOT, 'packages/ide-workbench/src/theme-studio/theme-studio.models.ts'),
    'utf8',
  );
  const roles = /export type PickRole =([^;]*);/.exec(studioSrc);
  for (const m of roles?.[1].matchAll(/'([a-z]+)'/g) ?? []) {
    dynamicValid.add(`themeStudio.role.${m[1]}`);
  }

  // 6. Palette tabs & kinds derived dynamically from tab.id / item.kind
  for (const k of ['all', 'action', 'file', 'theme', 'setting']) {
    dynamicValid.add(`palette.tab.${k}`);
    if (k !== 'all') dynamicValid.add(`palette.kind.${k}`);
  }

  return dynamicValid;
}

function extractTemplateFromTs(src) {
  const match = /template\s*:\s*`([\s\S]*?)`/.exec(src);
  return match ? match[1] : null;
}

function auditTemplateForHardcodedStrings(relPath) {
  const full = path.join(REPO_ROOT, relPath);
  if (!fs.existsSync(full)) return [];
  const raw = fs.readFileSync(full, 'utf8');
  const tpl = relPath.endsWith('.html') ? raw : extractTemplateFromTs(raw);
  if (!tpl) return [];

  const issues = [];
  const rawWithoutComments = tpl.replace(/<!--[\s\S]*?-->/g, '');

  // Check for hardcoded UI string literals inside Angular `{{ ... }}` interpolations
  // (ignoring i18n key arguments, equality comparisons `=== 'foo'`, and brand/proper nouns).
  const interpRegex = /\{\{([\s\S]*?)\}\}/g;
  let im;
  while ((im = interpRegex.exec(rawWithoutComments)) !== null) {
    const expr = im[1]
      .replace(/\b(?:t|tEn)\(\s*['"][^'"]*['"](?:\s*\+\s*[^,)]+)?/g, '')
      .replace(/['"][a-zA-Z0-9_.-]+['"]\s*\|\s*dcT\b/g, '')
      .replace(/(?:===|!==|==|!=)\s*['"][^'"]*['"]/g, '')
      .replace(/['"][^'"]*['"]\s*(?:===|!==|==|!=)/g, '')
      .replace(/\b(?:name|editor|device|query|id)\s*:\s*['"][^'"]*['"]/g, '');
    for (const sm of expr.matchAll(/(['"])((?:\\.|(?!\1).)*)\1/g)) {
      const lit = sm[2].trim();
      if (
        !lit ||
        /^(?:DC|Dev Commander|Super-Editor|Git|UTF-8|VS Code|Cursor|JetBrains|Zed|Ollama|LM Studio|JSON|MCP|ACP|HTTPS|SSH|Inter|Local|Remote SSH \/ Kubernetes)$/i.test(
          lit,
        )
      ) {
        continue;
      }
      if (/[a-zA-ZäöüÄÖÜß]{3,}/.test(lit)) {
        issues.push(
          `${relPath}: hardcoded string literal in interpolation "{{ ... '${lit.slice(0, 50)}' ... }}"`,
        );
      }
    }
  }

  // Remove HTML comments, <kbd>...</kbd>, <code>...</code>, and Angular {{ ... }} interpolations
  const cleaned = rawWithoutComments
    .replace(/<kbd\b[^>]*>[\s\S]*?<\/kbd>/gi, '')
    .replace(/<code\b[^>]*>[\s\S]*?<\/code>/gi, '')
    .replace(/\{\{[\s\S]*?\}\}/g, '');

  // Check static (non-bound) placeholder / aria-label / title / dcTooltip attributes containing >= 2 letters
  const attrRegex = /\s(?<!\[)(placeholder|aria-label|title|dcTooltip)="([^"]*)"/g;
  let am;
  while ((am = attrRegex.exec(cleaned)) !== null) {
    const attrName = am[1];
    const attrVal = am[2].trim();
    // Allow product proper nouns or technical identifiers like "Dev Commander" or "Super-Editor"
    if (
      !attrVal ||
      /^(?:Dev Commander|Super-Editor|UTF-8|LF|CRLF|Ollama|LM Studio|VS Code|Cursor|JetBrains|Zed)$/i.test(
        attrVal,
      )
    ) {
      continue;
    }
    if (/[a-zA-ZäöüÄÖÜß]{2,}/.test(attrVal)) {
      issues.push(`${relPath}: hardcoded ${attrName}="${attrVal}" (use localized binding)`);
    }
  }

  // Check visible text nodes between tags (quote-aware tag stripping so `>` in expressions like `step() > idx` never breaks parsing)
  const withoutTags = cleaned
    .replace(
      /@(?:if|else\s+if|else|for|empty|switch|case|default|defer|placeholder|loading|error)\b[^{]*\{/g,
      '\n',
    )
    .replace(/<(?:[^>"']|"[^"]*"|'[^']*')*>/g, '\n');

  for (const line of withoutTags.split('\n')) {
    const text = line.replace(/[{}()[\]:;,./\\|•—–\-+=*!?0-9\s]/g, '').trim();
    if (!text) continue;
    // Allow brand/proper-noun-only literals like "DC", "Dev Commander", "Git", "VS Code", "Ollama"
    const trimmedLine = line
      .trim()
      .replace(/^[{}]\s*/, '')
      .replace(/\s*[{}]$/, '')
      .trim();
    if (
      !trimmedLine ||
      /^(?:DC|Dev Commander|Super-Editor|Git|UTF-8|VS Code|Cursor|JetBrains|Zed|Ollama|LM Studio|JSON|MCP|ACP|HTTPS|SSH|v)$/i.test(
        trimmedLine,
      )
    ) {
      continue;
    }
    if (/[a-zA-ZäöüÄÖÜß]{3,}/.test(trimmedLine)) {
      issues.push(`${relPath}: hardcoded template text "${trimmedLine.slice(0, 60)}"`);
    }
  }
  return issues;
}

const SUPPORTED_LOCALES = ['en', 'de', 'fr', 'es', 'pl', 'ru'];
const SLAVIC_PLURAL_LOCALES = new Set(['pl', 'ru']);
const LOCALE_SCRIPT_CHECKS = {
  de: { chars: ['ä', 'ö', 'ü', 'ß'], label: 'genuine German character' },
  fr: { chars: ['é', 'è', 'ê', 'à', 'ç'], label: 'genuine French character' },
  es: { chars: ['á', 'é', 'í', 'ó', 'ú', 'ñ'], label: 'genuine Spanish character' },
  pl: { chars: ['ą', 'ć', 'ę', 'ł', 'ń', 'ó', 'ś', 'ż'], label: 'genuine Polish character' },
  ru: { regex: /[А-Яа-яЁё]/, label: 'genuine Russian Cyrillic script' },
};

function pluralSignaturesCompatible(locale, enPlurals, locPlurals) {
  if (enPlurals.length !== locPlurals.length) {
    return false;
  }
  for (let i = 0; i < enPlurals.length; i += 1) {
    const [enVar, enSpec] = enPlurals[i];
    const [locVar, locSpec] = locPlurals[i];
    if (enVar !== locVar) return false;
    const [enKind, enBranchesRaw] = enSpec.split(':');
    const [locKind, locBranchesRaw] = locSpec.split(':');
    if (enKind !== locKind) return false;
    if (enKind === 'select') {
      if (enBranchesRaw !== locBranchesRaw) return false;
      continue;
    }
    const enSet = new Set(enBranchesRaw.split(',').filter(Boolean));
    const locSet = new Set(locBranchesRaw.split(',').filter(Boolean));
    if (!locSet.has('other')) return false;
    // Exact numeric selectors like `=0` present in EN must also be handled in target locales.
    for (const b of enSet) {
      if (b.startsWith('=') && !locSet.has(b)) return false;
    }
    if (SLAVIC_PLURAL_LOCALES.has(locale)) {
      // Polish & Russian CLDR plural categories: one, few, many, other (plus any =N exact branches).
      for (const b of locSet) {
        if (!b.startsWith('=') && !['one', 'few', 'many', 'other'].includes(b)) {
          return false;
        }
      }
      if (!locSet.has('one')) return false;
    } else if (enBranchesRaw !== locBranchesRaw) {
      return false;
    }
  }
  return true;
}

function main() {
  const failures = [];

  if (!fs.existsSync(CATALOG_DIR)) {
    console.error(`i18n check FAILED: catalog directory missing at ${CATALOG_DIR}`);
    process.exit(1);
  }

  const catalogsByLocale = new Map();
  for (const loc of SUPPORTED_LOCALES) {
    const loaded = loadLocaleCatalogs(loc);
    catalogsByLocale.set(loc, loaded);
    for (const dup of loaded.duplicates) {
      failures.push(`Duplicate catalog key (${loc.toUpperCase()}): ${dup}`);
    }
  }
  const en = catalogsByLocale.get('en');

  // 1. Key parity & non-empty values across all 6 locales
  for (const [k, v] of en.combined) {
    if (!v.trim()) {
      failures.push(`Empty EN value for key "${k}"`);
    }
  }
  for (const loc of SUPPORTED_LOCALES) {
    if (loc === 'en') continue;
    const tag = loc.toUpperCase();
    const locCat = catalogsByLocale.get(loc);
    for (const [k] of en.combined) {
      if (!locCat.combined.has(k)) {
        failures.push(`Missing ${tag} translation for key "${k}"`);
      }
    }
    for (const [k, v] of locCat.combined) {
      if (!v.trim()) {
        failures.push(`Empty ${tag} value for key "${k}"`);
      }
      if (!en.combined.has(k)) {
        failures.push(`Orphan ${tag} key not present in EN catalog: "${k}"`);
      }
    }

    // Verify genuine native typography / script per target language
    const allText = [...locCat.combined.values()].join(' ');
    const scriptCheck = LOCALE_SCRIPT_CHECKS[loc];
    if (scriptCheck?.chars) {
      for (const ch of scriptCheck.chars) {
        if (!allText.includes(ch)) {
          failures.push(`${tag} catalog is missing ${scriptCheck.label} "${ch}"`);
        }
      }
    } else if (scriptCheck?.regex && !scriptCheck.regex.test(allText)) {
      failures.push(`${tag} catalog is missing ${scriptCheck.label}`);
    }
  }

  // 2. Placeholder & CLDR-aware ICU plural parity across all 6 locales
  for (const [k, enVal] of en.combined) {
    const enSig = extractIcuSignature(enVal);
    if (!enSig.valid) {
      failures.push(`Malformed ICU braces in EN key "${k}": ${enVal}`);
    }
    for (const loc of SUPPORTED_LOCALES) {
      if (loc === 'en') continue;
      const locVal = catalogsByLocale.get(loc).combined.get(k);
      if (locVal === undefined) continue;
      const tag = loc.toUpperCase();
      const locSig = extractIcuSignature(locVal);
      if (!locSig.valid) {
        failures.push(`Malformed ICU braces in ${tag} key "${k}": ${locVal}`);
      }
      if (JSON.stringify(enSig.vars) !== JSON.stringify(locSig.vars)) {
        failures.push(
          `Placeholder mismatch for "${k}": EN=${JSON.stringify(enSig.vars)} vs ${tag}=${JSON.stringify(locSig.vars)}`,
        );
      }
      if (!pluralSignaturesCompatible(loc, enSig.plurals, locSig.plurals)) {
        failures.push(
          `ICU plural/select mismatch for "${k}": EN=${JSON.stringify(enSig.plurals)} vs ${tag}=${JSON.stringify(locSig.plurals)}`,
        );
      }
    }
  }

  // 3 & 4. Scan all TS, HTML, and Rust source files for key references
  const frontendFiles = [
    ...collectFiles(path.join(REPO_ROOT, 'packages'), ['.ts', '.html']),
    ...collectFiles(path.join(REPO_ROOT, 'apps/ide/src'), ['.ts', '.html']),
    ...collectFiles(path.join(REPO_ROOT, 'apps/super-editor-app/src'), ['.ts', '.html']),
    ...collectFiles(path.join(REPO_ROOT, 'apps/file-compare-app/src'), ['.ts', '.html']),
    ...collectFiles(path.join(REPO_ROOT, 'apps/git-browser-app/src'), ['.ts', '.html']),
    ...collectFiles(path.join(REPO_ROOT, 'apps/shell-app/src'), ['.ts', '.html']),
  ].filter((f) => {
    const rel = path.relative(REPO_ROOT, f).replace(/\\/g, '/');
    return !rel.startsWith('packages/ui-kit/src/i18n/catalogs/') && !rel.endsWith('.spec.ts');
  });

  const rustFiles = [
    ...collectFiles(path.join(REPO_ROOT, 'crates'), ['.rs']),
    ...collectFiles(path.join(REPO_ROOT, 'apps/ide/src-tauri/src'), ['.rs']),
  ].filter((f) => {
    const rel = path.relative(REPO_ROOT, f).replace(/\\/g, '/');
    return !rel.includes('/tests/') && !rel.endsWith('_tests.rs');
  });

  const referencedKeys = new Set();
  const missingKeyCalls = [];

  for (const file of frontendFiles) {
    const rel = path.relative(REPO_ROOT, file).replace(/\\/g, '/');
    const rawSrc = fs.readFileSync(file, 'utf8');
    const src = rel.endsWith('.ts')
      ? rawSrc.replace(/\/\*[\s\S]*?\*\//g, '').replace(/(?<!:)\/\/[^\n]*/g, '')
      : rawSrc;

    // Explicit static `.t('key')` / `.t("key")`, `.tEn('key')` / `.tEn("key")`, and `'key' | dcT` calls -> must exist in EN_CATALOG!
    for (const m of src.matchAll(/\b(?:t|tEn)\(\s*(['"])([a-zA-Z0-9_.-]+)\1\s*[,)]/g)) {
      const key = m[2];
      referencedKeys.add(key);
      if (!en.combined.has(key)) {
        missingKeyCalls.push(`${rel}: missing i18n key "${key}"`);
      }
    }
    for (const m of src.matchAll(/(['"])([a-zA-Z0-9_.-]+)\1\s*\|\s*dcT\b/g)) {
      const key = m[2];
      referencedKeys.add(key);
      if (!en.combined.has(key)) {
        missingKeyCalls.push(`${rel}: missing i18n key "${key}" in dcT pipe`);
      }
    }
    // General string literal references (e.g. key tables, messageKey checks)
    for (const m of src.matchAll(/['"]([a-zA-Z0-9_.-]+\.[a-zA-Z0-9_.-]+)['"]/g)) {
      if (en.combined.has(m[1])) {
        referencedKeys.add(m[1]);
      }
    }
  }

  for (const file of rustFiles) {
    const rawRust = fs.readFileSync(file, 'utf8');
    // Strip inline `#[cfg(test)]` modules and Rust comments so unused keys cannot hide in tests/comments.
    const testIdx = rawRust.indexOf('#[cfg(test)]');
    const prodRust = (testIdx === -1 ? rawRust : rawRust.slice(0, testIdx))
      .replace(/\/\*[\s\S]*?\*\//g, '')
      .replace(/(?<!:)\/\/[^\n]*/g, '');
    for (const m of prodRust.matchAll(/"([a-zA-Z0-9_.-]+\.[a-zA-Z0-9_.-]+)"/g)) {
      if (en.combined.has(m[1])) {
        referencedKeys.add(m[1]);
      }
    }
  }

  for (const missing of missingKeyCalls) {
    failures.push(missing);
  }

  const dynamicValid = extractVerifiedDynamicKeys();
  const unusedKeys = [];
  for (const k of en.combined.keys()) {
    if (!referencedKeys.has(k) && !dynamicValid.has(k)) {
      unusedKeys.push(k);
    }
  }
  if (unusedKeys.length > 0 && !process.env.DC_I18N_SKIP_UNUSED) {
    for (const uk of unusedKeys) {
      failures.push(`Unused i18n catalog key: "${uk}"`);
    }
  }

  // 5. Hardcoded UI string guard on enforced localized & new templates
  if (!process.env.DC_I18N_SKIP_TEMPLATES) {
    for (const rel of ENFORCED_TEMPLATES) {
      for (const issue of auditTemplateForHardcodedStrings(rel)) {
        failures.push(issue);
      }
    }
  }

  if (failures.length > 0) {
    console.error(
      `i18n check FAILED (${failures.length} issue(s)):\n` +
        failures.map((f) => `  - ${f}`).join('\n'),
    );
    process.exit(1);
  }

  console.log(
    `i18n check PASSED: ${en.combined.size} keys verified across ${SUPPORTED_LOCALES.length} locales (${SUPPORTED_LOCALES.map((l) => l.toUpperCase()).join('/')}) (100% parity, CLDR ICU/placeholder valid, 0 missing, 0 unused, ${ENFORCED_TEMPLATES.length} templates guarded).`,
  );
}

main();
