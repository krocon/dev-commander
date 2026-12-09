import { EditorPosition, LanguageId } from './editor-backend.models';
import { EditorCompletionItem } from './editor-intelligence.models';

export interface PathCompletionContext {
  readonly rawPrefix: string;
  readonly dirPrefix: string;
  readonly segmentPrefix: string;
  readonly stripModuleExtension: boolean;
  readonly replaceStart: EditorPosition;
  readonly replaceEnd: EditorPosition;
}

export interface PathCompletionDto {
  readonly label: string;
  readonly insertText: string;
  readonly kind: string;
  readonly detail?: string | null;
  readonly isDir: boolean;
  readonly replaceStart: EditorPosition;
  readonly replaceEnd: EditorPosition;
}

const IGNORED_DIRS = new Set([
  'node_modules',
  '.git',
  'target',
  'dist',
  '.angular',
  '.next',
  'coverage',
  '.turbo',
  '.cache',
]);

function buildPathContext(
  rawPrefix: string,
  pos: EditorPosition,
  stripModuleExtension: boolean,
): PathCompletionContext {
  const slashIdx = rawPrefix.lastIndexOf('/');
  const dirPrefix = slashIdx >= 0 ? rawPrefix.slice(0, slashIdx + 1) : '';
  const segmentPrefix = slashIdx >= 0 ? rawPrefix.slice(slashIdx + 1) : rawPrefix;
  const replaceStart: EditorPosition = {
    line: pos.line,
    column: Math.max(1, pos.column - segmentPrefix.length),
  };
  return {
    rawPrefix,
    dirPrefix,
    segmentPrefix,
    stripModuleExtension,
    replaceStart,
    replaceEnd: pos,
  };
}

/**
 * Detects whether the caret sits inside a path-completable string literal (JS/TS `import`/`require`,
 * CSS `url(...)`/`@import`, HTML `src`/`href`, Markdown links, Rust `include_str!`, or `./`/`../`).
 */
export function detectPathCompletionContext(
  text: string,
  language: LanguageId,
  pos: EditorPosition,
): PathCompletionContext | null {
  const lines = text.split('\n');
  const rawLine = lines[pos.line - 1];
  if (rawLine === undefined) return null;
  const line = rawLine.endsWith('\r') ? rawLine.slice(0, -1) : rawLine;
  const before = line.slice(0, Math.max(0, pos.column - 1));

  if (language === 'markdown') {
    const idx = before.lastIndexOf('](');
    if (idx >= 0) {
      const rawPrefix = before.slice(idx + 2);
      if (!rawPrefix.includes(')') && !rawPrefix.includes(' ')) {
        return buildPathContext(rawPrefix, pos, false);
      }
    }
  }

  if (language === 'css') {
    const idx = before.lastIndexOf('url(');
    if (idx >= 0) {
      const after = before.slice(idx + 4);
      if (
        !after.includes(')') &&
        !after.startsWith("'") &&
        !after.startsWith('"') &&
        !after.includes('http://') &&
        !after.includes('https://')
      ) {
        return buildPathContext(after.trimStart(), pos, false);
      }
    }
  }

  let inQuote: string | null = null;
  let quoteIdx = -1;
  let escaped = false;
  for (let i = 0; i < before.length; i += 1) {
    const ch = before[i] ?? '';
    if (inQuote) {
      if (escaped) escaped = false;
      else if (ch === '\\') escaped = true;
      else if (ch === inQuote) {
        inQuote = null;
        quoteIdx = -1;
      }
    } else if (ch === "'" || ch === '"' || ch === '`') {
      inQuote = ch;
      quoteIdx = i;
    }
  }

  if (!inQuote || quoteIdx < 0) {
    return null;
  }

  const rawPrefix = before.slice(quoteIdx + 1);
  const beforeQuote = before.slice(0, quoteIdx).trimEnd();

  const isTsJsImport =
    (language === 'typeScript' || language === 'javaScript' || language === 'svelte') &&
    (/(?:^|[\s;{}])(?:from|import)$/.test(beforeQuote) ||
      /(?:require|import)\($/.test(beforeQuote));

  const isCssPath =
    language === 'css' && (beforeQuote.endsWith('url(') || beforeQuote.endsWith('@import'));

  const isHtmlAttr =
    (language === 'html' || language === 'svelte') &&
    (beforeQuote.endsWith('src=') || beforeQuote.endsWith('href='));

  const isRustPath =
    language === 'rust' &&
    (beforeQuote.endsWith('include_str!(') ||
      beforeQuote.endsWith('include_bytes!(') ||
      /path\s*=$/.test(beforeQuote));

  const isExplicitRelative =
    rawPrefix.startsWith('./') ||
    rawPrefix.startsWith('../') ||
    rawPrefix === '.' ||
    rawPrefix === '..';

  if (!(isTsJsImport || isCssPath || isHtmlAttr || isRustPath || isExplicitRelative)) {
    return null;
  }

  return buildPathContext(rawPrefix, pos, isTsJsImport);
}

/**
 * Maps Rust `PathCompletionItem` DTOs into `EditorCompletionItem`s with exact `textEdit` ranges.
 */
export function mapPathDtoToCompletionItem(dto: PathCompletionDto): EditorCompletionItem {
  return {
    label: dto.label,
    kind: dto.isDir ? 'folder' : dto.kind || 'file',
    detail: dto.detail ?? undefined,
    insertText: dto.insertText,
    textEdit: {
      kind: 'textEdit',
      range: { start: dto.replaceStart, end: dto.replaceEnd },
      newText: dto.insertText,
    },
  };
}

/**
 * Browser/test fallback resolving relative path completions strictly confined within
 * a virtual workspace file list (rejecting path traversal `..` escaping workspace root).
 */
export function resolveConfinedWorkspacePathsClient(
  workspaceRoot: string,
  currentFilePath: string,
  workspaceFiles: readonly string[],
  text: string,
  language: LanguageId,
  pos: EditorPosition,
): readonly EditorCompletionItem[] {
  const ctx = detectPathCompletionContext(text, language, pos);
  if (!ctx) return [];
  const raw = ctx.rawPrefix;
  if (raw.includes('\0') || raw.startsWith('/') || raw.startsWith('\\') || /^[A-Za-z]:/.test(raw)) {
    return [];
  }

  const normRoot = workspaceRoot.replace(/\\/g, '/').replace(/\/+$/, '');
  const normFile = currentFilePath.replace(/\\/g, '/');
  if (!normFile.startsWith(`${normRoot}/`)) {
    return [];
  }
  const relFile = normFile.slice(normRoot.length + 1);
  const startParts = relFile.split('/').slice(0, -1);

  const stack = [...startParts];
  for (const seg of ctx.dirPrefix.replace(/\\/g, '/').split('/')) {
    if (!seg || seg === '.') continue;
    if (seg === '..') {
      if (stack.length === 0) {
        return []; // Path traversal escaping workspace root -> strictly blocked
      }
      stack.pop();
    } else {
      stack.push(seg);
    }
  }

  const targetPrefix = stack.length > 0 ? `${stack.join('/')}/` : '';
  const segLower = ctx.segmentPrefix.toLowerCase();
  const seen = new Map<string, { isDir: boolean; detail: string }>();

  for (const rawEntry of workspaceFiles) {
    const normEntry = rawEntry.replace(/\\/g, '/');
    const rel = normEntry.startsWith(`${normRoot}/`)
      ? normEntry.slice(normRoot.length + 1)
      : normEntry.replace(/^\/+/, '');
    if (!rel.startsWith(targetPrefix)) continue;
    const rest = rel.slice(targetPrefix.length);
    if (!rest) continue;
    const slashIdx = rest.indexOf('/');
    const name = slashIdx >= 0 ? rest.slice(0, slashIdx) : rest;
    const isDir = slashIdx >= 0;
    if (!name || IGNORED_DIRS.has(name)) continue;
    if (segLower && !name.toLowerCase().startsWith(segLower)) continue;
    if (!seen.has(name)) {
      seen.set(name, { isDir, detail: `${targetPrefix}${name}` });
    }
  }

  const items: EditorCompletionItem[] = [];
  for (const [name, meta] of seen.entries()) {
    const label = meta.isDir ? `${name}/` : name;
    const insertText = meta.isDir
      ? `${name}/`
      : ctx.stripModuleExtension
        ? name.replace(/\.(?:d\.ts|tsx|ts|jsx|js|mts|mjs|cts|cjs)$/, '')
        : name;
    items.push(
      mapPathDtoToCompletionItem({
        label,
        insertText,
        kind: meta.isDir ? 'folder' : 'file',
        detail: meta.detail,
        isDir: meta.isDir,
        replaceStart: ctx.replaceStart,
        replaceEnd: ctx.replaceEnd,
      }),
    );
  }

  items.sort((a, b) => {
    const aDir = a.kind === 'folder' ? 1 : 0;
    const bDir = b.kind === 'folder' ? 1 : 0;
    if (aDir !== bDir) return bDir - aDir;
    return a.label.toLowerCase().localeCompare(b.label.toLowerCase());
  });
  return items;
}
