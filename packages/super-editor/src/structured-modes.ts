/**
 * Pure TypeScript structured-mode helpers mirroring `crates/dc-editor-core/src/structured/`
 * for browser/standalone execution and Vitest without requiring a Tauri runtime.
 */

export type StructuredMode = 'json' | 'xml' | 'html' | 'markdown';
export type StructuredViewLayout = 'source' | 'split' | 'preview';
export type JsonFormatMode = 'pretty' | 'minify' | 'sortKeys';
export type JsonValueKind = 'object' | 'array' | 'string' | 'number' | 'boolean' | 'null';
export type HtmlViewportPreset = '375px' | '768px' | '100%';

export interface JsonValidationError {
  readonly line: number;
  readonly column: number;
  readonly message: string;
}

export interface JsonValidationResult {
  readonly valid: boolean;
  readonly errors: readonly JsonValidationError[];
}

export interface JsonTreeNode {
  readonly path: string;
  readonly key: string;
  readonly depth: number;
  readonly kind: JsonValueKind;
  readonly valuePreview: string;
  readonly childCount: number;
}

export interface JsonTableData {
  readonly sourcePath: string;
  readonly columns: readonly string[];
  readonly rows: readonly (readonly string[])[];
  readonly totalRows: number;
  readonly truncated: boolean;
}

export interface JsonPathMatch {
  readonly path: string;
  readonly valuePreview: string;
  readonly valueKind: JsonValueKind;
  readonly value: unknown;
}

export interface JsonSchemaHint {
  readonly key: string;
  readonly valueType: string;
  readonly description: string;
  readonly insertSnippet: string;
}

export interface XmlError {
  readonly line: number;
  readonly column: number;
  readonly message: string;
}

export interface XmlValidationResult {
  readonly valid: boolean;
  readonly errors: readonly XmlError[];
}

export interface XmlAttribute {
  readonly name: string;
  readonly value: string;
}

export interface XmlNode {
  readonly tag: string;
  readonly attributes: readonly XmlAttribute[];
  readonly text: string;
  readonly children: readonly XmlNode[];
  readonly line: number;
  readonly endLine: number;
}

export interface XPathMatch {
  readonly path: string;
  readonly nodeKind: 'element' | 'attribute' | 'text';
  readonly name: string;
  readonly value: string;
  readonly line: number;
}

export interface HtmlTagDepthSpan {
  readonly tagName: string;
  readonly depth: number;
  readonly startLine: number;
  readonly endLine: number;
  readonly startCol: number;
  readonly endCol: number;
}

export interface HtmlPreviewOptions {
  readonly darkMode: boolean;
  readonly viewportWidth?: number | null;
  readonly allowInlineScripts: boolean;
}

export interface MarkdownHeading {
  readonly level: number;
  readonly text: string;
  readonly slug: string;
  readonly line: number;
}

export interface MarkdownRenderResult {
  readonly html: string;
  readonly toc: readonly MarkdownHeading[];
  readonly mermaidBlocks: readonly string[];
  readonly taskTotal: number;
  readonly taskCompleted: number;
}

export function detectStructuredMode(fileName: string): StructuredMode | null {
  const lower = fileName.trim().toLowerCase();
  if (lower.endsWith('.json') || lower.endsWith('.jsonc') || lower.endsWith('.json5')) {
    return 'json';
  }
  if (
    lower.endsWith('.xml') ||
    lower.endsWith('.svg') ||
    lower.endsWith('.plist') ||
    lower.endsWith('.csproj') ||
    lower.endsWith('.xsd')
  ) {
    return 'xml';
  }
  if (lower.endsWith('.html') || lower.endsWith('.htm')) {
    return 'html';
  }
  if (lower.endsWith('.md') || lower.endsWith('.markdown') || lower.endsWith('.mdx')) {
    return 'markdown';
  }
  return null;
}

// ============================================================================
// JSON / JSONC
// ============================================================================

export function stripJsoncComments(input: string): {
  text: string;
  error: JsonValidationError | null;
} {
  let out = '';
  let i = 0;
  let line = 1;
  let col = 1;
  let inString = false;
  let escaped = false;

  while (i < input.length) {
    const ch = input[i] ?? '';
    if (inString) {
      out += ch;
      if (escaped) {
        escaped = false;
      } else if (ch === '\\') {
        escaped = true;
      } else if (ch === '"') {
        inString = false;
      }
      if (ch === '\n') {
        line += 1;
        col = 1;
      } else {
        col += 1;
      }
      i += 1;
      continue;
    }

    if (ch === '"') {
      inString = true;
      out += ch;
      col += 1;
      i += 1;
      continue;
    }

    if (ch === '/' && input[i + 1] === '/') {
      out += '  ';
      i += 2;
      col += 2;
      while (i < input.length && input[i] !== '\n') {
        out += input[i] === '\r' ? '\r' : ' ';
        i += 1;
        col += 1;
      }
      continue;
    }

    if (ch === '/' && input[i + 1] === '*') {
      const startLine = line;
      const startCol = col;
      out += '  ';
      i += 2;
      col += 2;
      let closed = false;
      while (i < input.length) {
        if (input[i] === '*' && input[i + 1] === '/') {
          out += '  ';
          i += 2;
          col += 2;
          closed = true;
          break;
        }
        const c = input[i] ?? '';
        if (c === '\n') {
          out += '\n';
          line += 1;
          col = 1;
        } else if (c === '\r') {
          out += '\r';
          col += 1;
        } else {
          out += ' ';
          col += 1;
        }
        i += 1;
      }
      if (!closed) {
        return {
          text: out,
          error: { line: startLine, column: startCol, message: 'Unterminated block comment' },
        };
      }
      continue;
    }

    out += ch;
    if (ch === '\n') {
      line += 1;
      col = 1;
    } else {
      col += 1;
    }
    i += 1;
  }

  return { text: out, error: null };
}

function stripTrailingCommas(input: string): string {
  const chars = Array.from(input);
  let inString = false;
  let escaped = false;

  for (let i = 0; i < chars.length; i += 1) {
    const ch = chars[i];
    if (inString) {
      if (escaped) {
        escaped = false;
      } else if (ch === '\\') {
        escaped = true;
      } else if (ch === '"') {
        inString = false;
      }
      continue;
    }
    if (ch === '"') {
      inString = true;
      continue;
    }
    if (ch === ',') {
      let j = i + 1;
      while (j < chars.length && /\s/.test(chars[j] ?? '')) {
        j += 1;
      }
      if (chars[j] === '}' || chars[j] === ']') {
        chars[i] = ' ';
      }
    }
  }

  return chars.join('');
}

function offsetToLineCol(source: string, offset: number): { line: number; column: number } {
  const bounded = Math.max(0, Math.min(offset, source.length));
  let line = 1;
  let col = 1;
  for (let i = 0; i < bounded; i += 1) {
    if (source[i] === '\n') {
      line += 1;
      col = 1;
    } else {
      col += 1;
    }
  }
  return { line, column: col };
}

function parseJsoncInternal(
  input: string,
  allowJsonc: boolean,
): { value: unknown; error: JsonValidationError | null } {
  let prepared = input;
  if (allowJsonc) {
    const stripped = stripJsoncComments(input);
    if (stripped.error) {
      return { value: null, error: stripped.error };
    }
    prepared = stripTrailingCommas(stripped.text);
  }

  try {
    return { value: JSON.parse(prepared) as unknown, error: null };
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    const lineColMatch = /line\s+(\d+)\s+column\s+(\d+)/i.exec(message);
    if (lineColMatch) {
      return {
        value: null,
        error: {
          line: Number(lineColMatch[1]),
          column: Number(lineColMatch[2]),
          message,
        },
      };
    }
    const posMatch = /position\s+(\d+)/i.exec(message);
    if (posMatch) {
      const coords = offsetToLineCol(prepared, Number(posMatch[1]));
      return { value: null, error: { ...coords, message } };
    }
    return { value: null, error: { line: 1, column: 1, message } };
  }
}

export function validateJsonc(input: string, allowJsonc = true): JsonValidationResult {
  const parsed = parseJsoncInternal(input, allowJsonc);
  if (parsed.error) {
    return { valid: false, errors: [parsed.error] };
  }
  return { valid: true, errors: [] };
}

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function sortJsonKeysDeep(value: unknown): unknown {
  if (Array.isArray(value)) {
    return value.map(sortJsonKeysDeep);
  }
  if (isPlainObject(value)) {
    const sorted: Record<string, unknown> = {};
    for (const key of Object.keys(value).sort()) {
      sorted[key] = sortJsonKeysDeep(value[key]);
    }
    return sorted;
  }
  return value;
}

export function formatJsonText(
  input: string,
  mode: JsonFormatMode,
  indentSpaces = 2,
  allowJsonc = true,
): { text: string; error: JsonValidationError | null } {
  const parsed = parseJsoncInternal(input, allowJsonc);
  if (parsed.error) {
    return { text: input, error: parsed.error };
  }
  const indent = Math.max(1, Math.min(8, indentSpaces));
  if (mode === 'minify') {
    return { text: JSON.stringify(parsed.value), error: null };
  }
  if (mode === 'sortKeys') {
    return { text: JSON.stringify(sortJsonKeysDeep(parsed.value), null, indent), error: null };
  }
  return { text: JSON.stringify(parsed.value, null, indent), error: null };
}

function classifyJsonValue(value: unknown): JsonValueKind {
  if (value === null) {
    return 'null';
  }
  if (Array.isArray(value)) {
    return 'array';
  }
  if (typeof value === 'object') {
    return 'object';
  }
  if (typeof value === 'string') {
    return 'string';
  }
  if (typeof value === 'number') {
    return 'number';
  }
  return 'boolean';
}

function previewJsonValue(value: unknown, maxChars = 96): string {
  let raw: string;
  if (value === null) {
    raw = 'null';
  } else if (Array.isArray(value)) {
    raw = `[ ${value.length} items ]`;
  } else if (isPlainObject(value)) {
    raw = `{ ${Object.keys(value).length} keys }`;
  } else if (typeof value === 'string') {
    raw = `"${value}"`;
  } else {
    raw = String(value);
  }
  if (raw.length <= maxChars) {
    return raw;
  }
  return `${raw.slice(0, Math.max(1, maxChars - 3))}...`;
}

function jsonCellString(value: unknown): string {
  if (value === null || value === undefined) {
    return '';
  }
  if (Array.isArray(value)) {
    return `[${value.length} items]`;
  }
  if (isPlainObject(value)) {
    return `{${Object.keys(value).length} keys}`;
  }
  return String(value);
}

function formatJsonPathProperty(parent: string, key: string): string {
  if (/^[A-Za-z0-9_-]+$/.test(key)) {
    return `${parent}.${key}`;
  }
  return `${parent}["${key.replaceAll('"', '\\"')}"]`;
}

type JsonPathSegment =
  | { readonly kind: 'property'; readonly key: string }
  | { readonly kind: 'index'; readonly index: number }
  | { readonly kind: 'wildcard' }
  | { readonly kind: 'recursive'; readonly key: string };

function parseJsonPath(expr: string): { segments: JsonPathSegment[]; error: string | null } {
  const trimmed = expr.trim();
  if (!trimmed) {
    return { segments: [], error: 'JSONPath expression cannot be empty' };
  }
  let i = trimmed.startsWith('$') ? 1 : 0;
  const segments: JsonPathSegment[] = [];

  while (i < trimmed.length) {
    const ch = trimmed[i];
    if (ch === '.') {
      if (trimmed[i + 1] === '.') {
        i += 2;
        const start = i;
        while (i < trimmed.length && trimmed[i] !== '.' && trimmed[i] !== '[') {
          i += 1;
        }
        const key = trimmed.slice(start, i);
        if (!key) {
          return { segments: [], error: "Expected property name after '..'" };
        }
        segments.push({ kind: 'recursive', key });
      } else {
        i += 1;
        if (trimmed[i] === '*') {
          segments.push({ kind: 'wildcard' });
          i += 1;
          continue;
        }
        const start = i;
        while (i < trimmed.length && trimmed[i] !== '.' && trimmed[i] !== '[') {
          i += 1;
        }
        const key = trimmed.slice(start, i);
        if (!key) {
          return { segments: [], error: "Expected property name after '.'" };
        }
        segments.push({ kind: 'property', key });
      }
    } else if (ch === '[') {
      const closeIdx = trimmed.indexOf(']', i + 1);
      if (closeIdx === -1) {
        return { segments: [], error: "Unterminated '[' in JSONPath expression" };
      }
      const inner = trimmed.slice(i + 1, closeIdx).trim();
      i = closeIdx + 1;
      if (inner === '*') {
        segments.push({ kind: 'wildcard' });
      } else if (
        (inner.startsWith("'") && inner.endsWith("'")) ||
        (inner.startsWith('"') && inner.endsWith('"'))
      ) {
        segments.push({ kind: 'property', key: inner.slice(1, -1) });
      } else if (/^\d+$/.test(inner)) {
        segments.push({ kind: 'index', index: Number(inner) });
      } else {
        return { segments: [], error: `Invalid JSONPath bracket token '${inner}'` };
      }
    } else if (i === 0) {
      const start = i;
      while (i < trimmed.length && trimmed[i] !== '.' && trimmed[i] !== '[') {
        i += 1;
      }
      segments.push({ kind: 'property', key: trimmed.slice(start, i) });
    } else {
      return { segments: [], error: `Unexpected character '${ch}' in JSONPath` };
    }
  }

  return { segments, error: null };
}

function collectRecursiveJsonProp(
  value: unknown,
  currentPath: string,
  targetKey: string,
  out: { path: string; value: unknown }[],
): void {
  if (isPlainObject(value)) {
    for (const [k, v] of Object.entries(value)) {
      const childPath = formatJsonPathProperty(currentPath, k);
      if (k === targetKey) {
        out.push({ path: childPath, value: v });
      }
      collectRecursiveJsonProp(v, childPath, targetKey, out);
    }
  } else if (Array.isArray(value)) {
    for (let idx = 0; idx < value.length; idx += 1) {
      collectRecursiveJsonProp(value[idx], `${currentPath}[${idx}]`, targetKey, out);
    }
  }
}

export function queryJsonPath(
  text: string,
  expr: string,
): { matches: JsonPathMatch[]; error: string | null } {
  const parsed = parseJsoncInternal(text, true);
  if (parsed.error) {
    return {
      matches: [],
      error: `JSON parse error at ${parsed.error.line}:${parsed.error.column}: ${parsed.error.message}`,
    };
  }
  const pathParsed = parseJsonPath(expr);
  if (pathParsed.error) {
    return { matches: [], error: pathParsed.error };
  }

  let current: { path: string; value: unknown }[] = [{ path: '$', value: parsed.value }];

  for (const seg of pathParsed.segments) {
    const next: { path: string; value: unknown }[] = [];
    for (const entry of current) {
      switch (seg.kind) {
        case 'property':
          if (
            isPlainObject(entry.value) &&
            Object.prototype.hasOwnProperty.call(entry.value, seg.key)
          ) {
            next.push({
              path: formatJsonPathProperty(entry.path, seg.key),
              value: entry.value[seg.key],
            });
          }
          break;
        case 'index':
          if (Array.isArray(entry.value) && seg.index < entry.value.length) {
            next.push({
              path: `${entry.path}[${seg.index}]`,
              value: entry.value[seg.index],
            });
          }
          break;
        case 'wildcard':
          if (Array.isArray(entry.value)) {
            entry.value.forEach((item, idx) => {
              next.push({ path: `${entry.path}[${idx}]`, value: item });
            });
          } else if (isPlainObject(entry.value)) {
            for (const [k, v] of Object.entries(entry.value)) {
              next.push({ path: formatJsonPathProperty(entry.path, k), value: v });
            }
          }
          break;
        case 'recursive':
          collectRecursiveJsonProp(entry.value, entry.path, seg.key, next);
          break;
      }
    }
    current = next;
  }

  return {
    matches: current.map((item) => ({
      path: item.path,
      valuePreview: previewJsonValue(item.value, 120),
      valueKind: classifyJsonValue(item.value),
      value: item.value,
    })),
    error: null,
  };
}

export function flattenJsonTree(text: string, maxNodes = 2000): JsonTreeNode[] {
  const parsed = parseJsoncInternal(text, true);
  if (parsed.error) {
    return [];
  }
  const limit = Math.max(1, maxNodes);
  const out: JsonTreeNode[] = [];

  const visit = (value: unknown, path: string, key: string, depth: number): void => {
    if (out.length >= limit) {
      return;
    }
    const kind = classifyJsonValue(value);
    const childCount = Array.isArray(value)
      ? value.length
      : isPlainObject(value)
        ? Object.keys(value).length
        : 0;
    out.push({
      path,
      key,
      depth,
      kind,
      valuePreview: previewJsonValue(value, 96),
      childCount,
    });
    if (isPlainObject(value)) {
      for (const [k, v] of Object.entries(value)) {
        if (out.length >= limit) {
          break;
        }
        visit(v, formatJsonPathProperty(path, k), k, depth + 1);
      }
    } else if (Array.isArray(value)) {
      for (let idx = 0; idx < value.length; idx += 1) {
        if (out.length >= limit) {
          break;
        }
        visit(value[idx], `${path}[${idx}]`, `[${idx}]`, depth + 1);
      }
    }
  };

  visit(parsed.value, '$', '$', 0);
  return out;
}

export function extractJsonTable(
  text: string,
  arrayPath?: string,
  maxRows = 5000,
): JsonTableData | null {
  const parsed = parseJsoncInternal(text, true);
  if (parsed.error) {
    return null;
  }

  let sourcePath = '$';
  let items: unknown[] | null = null;

  if (arrayPath && arrayPath.trim()) {
    const queryRes = queryJsonPath(text, arrayPath);
    const first = queryRes.matches[0];
    if (first && Array.isArray(first.value)) {
      sourcePath = first.path;
      items = first.value;
    }
  } else if (Array.isArray(parsed.value)) {
    sourcePath = '$';
    items = parsed.value;
  } else if (isPlainObject(parsed.value)) {
    for (const [k, v] of Object.entries(parsed.value)) {
      if (Array.isArray(v)) {
        sourcePath = formatJsonPathProperty('$', k);
        items = v;
        break;
      }
    }
  }

  if (!items) {
    return null;
  }

  const limit = Math.max(1, maxRows);
  const totalRows = items.length;
  const truncated = totalRows > limit;
  const slice = items.slice(0, limit);

  const hasObjects = slice.some((item) => isPlainObject(item));
  if (!hasObjects) {
    return {
      sourcePath,
      columns: ['index', 'value'],
      rows: slice.map((item, idx) => [String(idx), jsonCellString(item)]),
      totalRows,
      truncated,
    };
  }

  const columns: string[] = [];
  const seen = new Set<string>();
  for (const item of slice) {
    if (isPlainObject(item)) {
      for (const key of Object.keys(item)) {
        if (!seen.has(key)) {
          seen.add(key);
          columns.push(key);
        }
      }
    }
  }

  const rows = slice.map((item) => {
    if (isPlainObject(item)) {
      return columns.map((col) => jsonCellString(item[col]));
    }
    return columns.map((_, idx) => (idx === 0 ? jsonCellString(item) : ''));
  });

  return {
    sourcePath,
    columns,
    rows,
    totalRows,
    truncated,
  };
}

export function getJsonSchemaHints(fileName: string, pathPrefix = '$'): JsonSchemaHint[] {
  const base = (fileName.split(/[/\\]/).pop() ?? fileName).toLowerCase();
  const prefix = pathPrefix.trim();

  if (base === 'package.json') {
    if (prefix === '$.scripts' || prefix === 'scripts') {
      return [
        {
          key: 'dev',
          valueType: 'string',
          description: 'Start local dev server',
          insertSnippet: '"dev": "vite"',
        },
        {
          key: 'build',
          valueType: 'string',
          description: 'Build production bundle',
          insertSnippet: '"build": "tsc && vite build"',
        },
        {
          key: 'test',
          valueType: 'string',
          description: 'Run test suite',
          insertSnippet: '"test": "vitest run"',
        },
        {
          key: 'lint',
          valueType: 'string',
          description: 'Run linter',
          insertSnippet: '"lint": "eslint ."',
        },
      ];
    }
    return [
      {
        key: 'name',
        valueType: 'string',
        description: 'Package name',
        insertSnippet: '"name": "my-app"',
      },
      {
        key: 'version',
        valueType: 'string',
        description: 'Semantic version',
        insertSnippet: '"version": "0.1.0"',
      },
      {
        key: 'private',
        valueType: 'boolean',
        description: 'Prevent npm publish',
        insertSnippet: '"private": true',
      },
      {
        key: 'type',
        valueType: '"module" | "commonjs"',
        description: 'Module format',
        insertSnippet: '"type": "module"',
      },
      {
        key: 'scripts',
        valueType: 'object',
        description: 'Workspace scripts',
        insertSnippet: '"scripts": {\n  "build": ""\n}',
      },
      {
        key: 'dependencies',
        valueType: 'object',
        description: 'Runtime dependencies',
        insertSnippet: '"dependencies": {}',
      },
      {
        key: 'devDependencies',
        valueType: 'object',
        description: 'Dev dependencies',
        insertSnippet: '"devDependencies": {}',
      },
    ];
  }

  if (base === 'tsconfig.json' || (base.startsWith('tsconfig.') && base.endsWith('.json'))) {
    if (prefix === '$.compilerOptions' || prefix === 'compilerOptions') {
      return [
        {
          key: 'strict',
          valueType: 'boolean',
          description: 'Enable all strict checks',
          insertSnippet: '"strict": true',
        },
        {
          key: 'target',
          valueType: 'string',
          description: 'ECMAScript target version',
          insertSnippet: '"target": "ES2022"',
        },
        {
          key: 'module',
          valueType: 'string',
          description: 'Module code generation',
          insertSnippet: '"module": "preserve"',
        },
        {
          key: 'skipLibCheck',
          valueType: 'boolean',
          description: 'Skip .d.ts checks',
          insertSnippet: '"skipLibCheck": true',
        },
      ];
    }
    return [
      {
        key: 'extends',
        valueType: 'string',
        description: 'Base tsconfig path',
        insertSnippet: '"extends": "./tsconfig.base.json"',
      },
      {
        key: 'compilerOptions',
        valueType: 'object',
        description: 'Compiler options',
        insertSnippet: '"compilerOptions": {\n  "strict": true\n}',
      },
      {
        key: 'include',
        valueType: 'string[]',
        description: 'Included glob patterns',
        insertSnippet: '"include": ["src/**/*.ts"]',
      },
      {
        key: 'exclude',
        valueType: 'string[]',
        description: 'Excluded glob patterns',
        insertSnippet: '"exclude": ["dist", "node_modules"]',
      },
    ];
  }

  if (base === 'tauri.conf.json') {
    return [
      {
        key: '$schema',
        valueType: 'string',
        description: 'Tauri 2 JSON schema URL',
        insertSnippet: '"$schema": "https://schema.tauri.app/config/2"',
      },
      {
        key: 'productName',
        valueType: 'string',
        description: 'Application display name',
        insertSnippet: '"productName": "Dev Commander"',
      },
      {
        key: 'version',
        valueType: 'string',
        description: 'Application version',
        insertSnippet: '"version": "0.1.0"',
      },
      {
        key: 'identifier',
        valueType: 'string',
        description: 'Bundle identifier',
        insertSnippet: '"identifier": "com.krocon.dev-commander"',
      },
      {
        key: 'build',
        valueType: 'object',
        description: 'Frontend build config',
        insertSnippet: '"build": {}',
      },
      {
        key: 'app',
        valueType: 'object',
        description: 'Windows & security settings',
        insertSnippet: '"app": {}',
      },
      {
        key: 'bundle',
        valueType: 'object',
        description: 'Installer bundle settings',
        insertSnippet: '"bundle": {\n  "active": true\n}',
      },
    ];
  }

  return [];
}

// ============================================================================
// XML
// ============================================================================

export function encodeXmlEntities(input: string): string {
  return input
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&apos;');
}

export function decodeXmlEntities(input: string): string {
  return input.replace(
    /&(#x[0-9a-fA-F]+|#\d+|amp|lt|gt|quot|apos|nbsp);/g,
    (full, entity: string) => {
      switch (entity) {
        case 'amp':
          return '&';
        case 'lt':
          return '<';
        case 'gt':
          return '>';
        case 'quot':
          return '"';
        case 'apos':
          return "'";
        case 'nbsp':
          return '\u00A0';
        default:
          if (entity.startsWith('#x') || entity.startsWith('#X')) {
            const code = Number.parseInt(entity.slice(2), 16);
            return Number.isFinite(code) ? String.fromCodePoint(code) : full;
          }
          if (entity.startsWith('#')) {
            const code = Number.parseInt(entity.slice(1), 10);
            return Number.isFinite(code) ? String.fromCodePoint(code) : full;
          }
          return full;
      }
    },
  );
}

interface MutableXmlNode {
  tag: string;
  attributes: XmlAttribute[];
  text: string;
  children: MutableXmlNode[];
  line: number;
  endLine: number;
}

function parseXmlDocumentInternal(input: string): {
  declaration: string | null;
  root: XmlNode | null;
  error: XmlError | null;
} {
  let pos = 0;
  let line = 1;
  let col = 1;
  let declaration: string | null = null;
  const stack: MutableXmlNode[] = [];
  let root: MutableXmlNode | null = null;

  const advance = (count: number): void => {
    const end = Math.min(input.length, pos + count);
    while (pos < end) {
      if (input[pos] === '\n') {
        line += 1;
        col = 1;
      } else {
        col += 1;
      }
      pos += 1;
    }
  };

  const skipWs = (): void => {
    while (pos < input.length && /\s/.test(input[pos] ?? '')) {
      advance(1);
    }
  };

  const readName = (): { name: string; error: XmlError | null } => {
    const startCh = input[pos] ?? '';
    if (!/[A-Za-z_:]/.test(startCh)) {
      return {
        name: '',
        error: { line, column: col, message: `Invalid XML name start '${startCh}'` },
      };
    }
    const start = pos;
    while (pos < input.length && /[A-Za-z0-9_.:-]/.test(input[pos] ?? '')) {
      advance(1);
    }
    return { name: input.slice(start, pos), error: null };
  };

  while (pos < input.length) {
    if (input.startsWith('<!--', pos)) {
      const startLine = line;
      const startCol = col;
      const end = input.indexOf('-->', pos + 4);
      if (end === -1) {
        return {
          declaration,
          root: null,
          error: { line: startLine, column: startCol, message: 'Unterminated XML comment' },
        };
      }
      advance(end + 3 - pos);
      continue;
    }

    if (input.startsWith('<![CDATA[', pos)) {
      const startLine = line;
      const startCol = col;
      const end = input.indexOf(']]>', pos + 9);
      if (end === -1) {
        return {
          declaration,
          root: null,
          error: { line: startLine, column: startCol, message: 'Unterminated CDATA section' },
        };
      }
      const cdata = input.slice(pos + 9, end);
      advance(end + 3 - pos);
      const top = stack[stack.length - 1];
      if (top) {
        top.text += cdata;
      } else if (cdata.trim()) {
        return {
          declaration,
          root: null,
          error: {
            line: startLine,
            column: startCol,
            message: 'CDATA section outside root element',
          },
        };
      }
      continue;
    }

    if (input.startsWith('<?', pos)) {
      const startLine = line;
      const startCol = col;
      const end = input.indexOf('?>', pos + 2);
      if (end === -1) {
        return {
          declaration,
          root: null,
          error: {
            line: startLine,
            column: startCol,
            message: 'Unterminated processing instruction',
          },
        };
      }
      const pi = input.slice(pos, end + 2);
      if (pi.startsWith('<?xml') && declaration === null) {
        declaration = pi;
      }
      advance(end + 2 - pos);
      continue;
    }

    if (input.startsWith('<!', pos)) {
      const startLine = line;
      const startCol = col;
      const end = input.indexOf('>', pos + 2);
      if (end === -1) {
        return {
          declaration,
          root: null,
          error: { line: startLine, column: startCol, message: 'Unterminated DOCTYPE declaration' },
        };
      }
      advance(end + 1 - pos);
      continue;
    }

    if (input.startsWith('</', pos)) {
      const closeLine = line;
      const closeCol = col;
      advance(2);
      const nameRes = readName();
      if (nameRes.error) {
        return { declaration, root: null, error: nameRes.error };
      }
      skipWs();
      if (input[pos] !== '>') {
        return {
          declaration,
          root: null,
          error: { line, column: col, message: `Expected '>' to close </${nameRes.name}>` },
        };
      }
      advance(1);

      const popped = stack.pop();
      if (!popped) {
        return {
          declaration,
          root: null,
          error: {
            line: closeLine,
            column: closeCol,
            message: `Unexpected closing tag </${nameRes.name}>`,
          },
        };
      }
      if (popped.tag !== nameRes.name) {
        return {
          declaration,
          root: null,
          error: {
            line: closeLine,
            column: closeCol,
            message: `Mismatched closing tag: expected </${popped.tag}>, found </${nameRes.name}>`,
          },
        };
      }
      popped.endLine = closeLine;
      popped.text = popped.text.trim();
      const parent = stack[stack.length - 1];
      if (parent) {
        parent.children.push(popped);
      } else {
        if (root) {
          return {
            declaration,
            root: null,
            error: {
              line: closeLine,
              column: closeCol,
              message: 'Multiple root elements are not allowed in XML',
            },
          };
        }
        root = popped;
      }
      continue;
    }

    if (input[pos] === '<') {
      const openLine = line;
      const openCol = col;
      if (stack.length === 0 && root !== null) {
        return {
          declaration,
          root: null,
          error: {
            line: openLine,
            column: openCol,
            message: 'Multiple root elements are not allowed in XML',
          },
        };
      }
      advance(1);
      const nameRes = readName();
      if (nameRes.error) {
        return { declaration, root: null, error: nameRes.error };
      }
      const attributes: XmlAttribute[] = [];
      const seenAttrs = new Set<string>();
      let selfClosing = false;

      while (true) {
        skipWs();
        if (input.startsWith('/>', pos)) {
          advance(2);
          selfClosing = true;
          break;
        }
        if (input[pos] === '>') {
          advance(1);
          break;
        }
        if (pos >= input.length) {
          return {
            declaration,
            root: null,
            error: {
              line: openLine,
              column: openCol,
              message: `Unclosed start tag <${nameRes.name}>`,
            },
          };
        }

        const attrNameRes = readName();
        if (attrNameRes.error) {
          return { declaration, root: null, error: attrNameRes.error };
        }
        if (seenAttrs.has(attrNameRes.name)) {
          return {
            declaration,
            root: null,
            error: {
              line,
              column: col,
              message: `Duplicate attribute '${attrNameRes.name}' on <${nameRes.name}>`,
            },
          };
        }
        seenAttrs.add(attrNameRes.name);
        skipWs();
        if (input[pos] !== '=') {
          return {
            declaration,
            root: null,
            error: {
              line,
              column: col,
              message: `Expected '=' after attribute '${attrNameRes.name}'`,
            },
          };
        }
        advance(1);
        skipWs();
        const quote = input[pos];
        if (quote !== '"' && quote !== "'") {
          return {
            declaration,
            root: null,
            error: {
              line,
              column: col,
              message: `Attribute '${attrNameRes.name}' value must be quoted`,
            },
          };
        }
        advance(1);
        const valStartLine = line;
        const valStartCol = col;
        const valStart = pos;
        let closedQuote = false;
        while (pos < input.length) {
          const ch = input[pos];
          if (ch === quote) {
            closedQuote = true;
            break;
          }
          if (ch === '<') {
            return {
              declaration,
              root: null,
              error: {
                line,
                column: col,
                message: `Unescaped '<' inside attribute '${attrNameRes.name}'`,
              },
            };
          }
          advance(1);
        }
        if (!closedQuote) {
          return {
            declaration,
            root: null,
            error: {
              line: valStartLine,
              column: valStartCol,
              message: `Unterminated attribute value for '${attrNameRes.name}'`,
            },
          };
        }
        const rawVal = input.slice(valStart, pos);
        advance(1); // consume quote
        attributes.push({ name: attrNameRes.name, value: decodeXmlEntities(rawVal) });
      }

      const node: MutableXmlNode = {
        tag: nameRes.name,
        attributes,
        text: '',
        children: [],
        line: openLine,
        endLine: line,
      };
      if (selfClosing) {
        const parent = stack[stack.length - 1];
        if (parent) {
          parent.children.push(node);
        } else {
          root = node;
        }
      } else {
        stack.push(node);
      }
      continue;
    }

    const textLine = line;
    const textCol = col;
    const nextLt = input.indexOf('<', pos);
    const sliceEnd = nextLt === -1 ? input.length : nextLt;
    const rawText = input.slice(pos, sliceEnd);
    advance(sliceEnd - pos);
    const decoded = decodeXmlEntities(rawText);
    const top = stack[stack.length - 1];
    if (top) {
      top.text += decoded;
    } else if (decoded.trim()) {
      return {
        declaration,
        root: null,
        error: {
          line: textLine,
          column: textCol,
          message: 'Unexpected character data outside root element',
        },
      };
    }
  }

  const unclosed = stack.pop();
  if (unclosed) {
    return {
      declaration,
      root: null,
      error: { line: unclosed.line, column: 1, message: `Unclosed element <${unclosed.tag}>` },
    };
  }
  if (!root) {
    return {
      declaration,
      root: null,
      error: { line: 1, column: 1, message: 'XML document has no root element' },
    };
  }
  return { declaration, root, error: null };
}

export function validateXml(input: string): XmlValidationResult {
  const res = parseXmlDocumentInternal(input);
  if (res.error) {
    return { valid: false, errors: [res.error] };
  }
  return { valid: true, errors: [] };
}

export function parseXmlTree(input: string): { root: XmlNode | null; error: XmlError | null } {
  const res = parseXmlDocumentInternal(input);
  return { root: res.root, error: res.error };
}

function formatXmlNode(node: XmlNode, depth: number, indentUnit: string): string {
  const indent = indentUnit.repeat(depth);
  const attrs = node.attributes.map((a) => ` ${a.name}="${encodeXmlEntities(a.value)}"`).join('');

  if (node.children.length === 0 && !node.text) {
    return `${indent}<${node.tag}${attrs} />`;
  }
  if (node.children.length === 0) {
    return `${indent}<${node.tag}${attrs}>${encodeXmlEntities(node.text)}</${node.tag}>`;
  }
  const lines = [`${indent}<${node.tag}${attrs}>`];
  if (node.text) {
    lines.push(`${indentUnit.repeat(depth + 1)}${encodeXmlEntities(node.text)}`);
  }
  for (const child of node.children) {
    lines.push(formatXmlNode(child, depth + 1, indentUnit));
  }
  lines.push(`${indent}</${node.tag}>`);
  return lines.join('\n');
}

export function formatXmlText(
  input: string,
  indentSpaces = 2,
): { text: string; error: XmlError | null } {
  const parsed = parseXmlDocumentInternal(input);
  if (parsed.error || !parsed.root) {
    return { text: input, error: parsed.error };
  }
  const indentUnit = ' '.repeat(Math.max(1, Math.min(8, indentSpaces)));
  const body = formatXmlNode(parsed.root, 0, indentUnit);
  return {
    text: parsed.declaration ? `${parsed.declaration}\n${body}` : body,
    error: null,
  };
}

interface XPathStep {
  readonly axis: 'child' | 'descendant';
  readonly targetKind: 'tag' | 'wildcard' | 'attribute' | 'text';
  readonly targetName: string;
  readonly predicate:
    | { readonly kind: 'attrEquals'; readonly name: string; readonly value: string }
    | { readonly kind: 'attrExists'; readonly name: string }
    | { readonly kind: 'position'; readonly pos: number }
    | null;
}

function parseXPathExpr(expr: string): { steps: XPathStep[]; error: string | null } {
  const trimmed = expr.trim();
  if (!trimmed) {
    return { steps: [], error: 'XPath expression cannot be empty' };
  }
  let i = 0;
  const steps: XPathStep[] = [];

  while (i < trimmed.length) {
    let axis: 'child' | 'descendant' = 'child';
    if (trimmed.startsWith('//', i)) {
      axis = 'descendant';
      i += 2;
    } else if (trimmed[i] === '/') {
      axis = 'child';
      i += 1;
    }

    const start = i;
    let inBracket = false;
    let quote: string | null = null;
    while (i < trimmed.length) {
      const ch = trimmed[i] ?? '';
      if (quote) {
        if (ch === quote) {
          quote = null;
        }
      } else if (ch === '"' || ch === "'") {
        quote = ch;
      } else if (ch === '[') {
        inBracket = true;
      } else if (ch === ']') {
        inBracket = false;
      } else if (ch === '/' && !inBracket) {
        break;
      }
      i += 1;
    }

    const rawStep = trimmed.slice(start, i).trim();
    if (!rawStep) {
      return { steps: [], error: 'Empty step in XPath expression' };
    }

    let head = rawStep;
    let predRaw: string | null = null;
    const bIdx = rawStep.indexOf('[');
    if (bIdx !== -1) {
      if (!rawStep.endsWith(']')) {
        return { steps: [], error: `Unterminated predicate in '${rawStep}'` };
      }
      head = rawStep.slice(0, bIdx).trim();
      predRaw = rawStep.slice(bIdx + 1, -1).trim();
    }

    let targetKind: XPathStep['targetKind'] = 'tag';
    let targetName = head;
    if (head === '*') {
      targetKind = 'wildcard';
    } else if (head === 'text()') {
      targetKind = 'text';
    } else if (head.startsWith('@')) {
      targetKind = 'attribute';
      targetName = head.slice(1);
      if (!targetName) {
        return { steps: [], error: "Empty attribute selector '@'" };
      }
    }

    let predicate: XPathStep['predicate'] = null;
    if (predRaw !== null) {
      if (predRaw.startsWith('@')) {
        const body = predRaw.slice(1);
        const eqIdx = body.indexOf('=');
        if (eqIdx !== -1) {
          const attrName = body.slice(0, eqIdx).trim();
          let val = body.slice(eqIdx + 1).trim();
          if (
            (val.startsWith('"') && val.endsWith('"')) ||
            (val.startsWith("'") && val.endsWith("'"))
          ) {
            val = val.slice(1, -1);
          }
          predicate = { kind: 'attrEquals', name: attrName, value: val };
        } else {
          predicate = { kind: 'attrExists', name: body.trim() };
        }
      } else if (/^\d+$/.test(predRaw) && Number(predRaw) > 0) {
        predicate = { kind: 'position', pos: Number(predRaw) };
      } else {
        return { steps: [], error: `Unsupported XPath predicate '[${predRaw}]'` };
      }
    }

    steps.push({ axis, targetKind, targetName, predicate });
  }

  return { steps, error: null };
}

function collectXmlDescendants(
  node: XmlNode,
  path: string,
  out: { path: string; node: XmlNode }[],
): void {
  out.push({ path, node });
  for (const child of node.children) {
    collectXmlDescendants(child, `${path}/${child.tag}`, out);
  }
}

export function queryXPath(
  input: string,
  expr: string,
): { matches: XPathMatch[]; error: string | null } {
  const parsed = parseXmlDocumentInternal(input);
  if (parsed.error || !parsed.root) {
    return {
      matches: [],
      error: parsed.error
        ? `XML parse error at ${parsed.error.line}:${parsed.error.column}: ${parsed.error.message}`
        : 'Invalid XML',
    };
  }
  const xpath = parseXPathExpr(expr);
  if (xpath.error) {
    return { matches: [], error: xpath.error };
  }

  const root = parsed.root;
  const rootPath = `/${root.tag}`;
  let current: { path: string; node: XmlNode }[] = [];
  const results: XPathMatch[] = [];

  for (let stepIdx = 0; stepIdx < xpath.steps.length; stepIdx += 1) {
    const step = xpath.steps[stepIdx];
    if (!step) {
      continue;
    }
    const isLast = stepIdx + 1 === xpath.steps.length;

    if (step.targetKind === 'attribute') {
      const pool: { path: string; node: XmlNode }[] = [];
      if (stepIdx === 0) {
        if (step.axis === 'descendant') {
          collectXmlDescendants(root, rootPath, pool);
        } else {
          pool.push({ path: rootPath, node: root });
        }
      } else if (step.axis === 'descendant') {
        for (const item of current) {
          collectXmlDescendants(item.node, item.path, pool);
        }
      } else {
        pool.push(...current);
      }

      for (const item of pool) {
        for (const attr of item.node.attributes) {
          if (attr.name === step.targetName || step.targetName === '*') {
            results.push({
              path: `${item.path}/@${attr.name}`,
              nodeKind: 'attribute',
              name: attr.name,
              value: attr.value,
              line: item.node.line,
            });
          }
        }
      }
      return { matches: results, error: null };
    }

    if (step.targetKind === 'text') {
      for (const item of current) {
        if (item.node.text) {
          results.push({
            path: `${item.path}/text()`,
            nodeKind: 'text',
            name: item.node.tag,
            value: item.node.text,
            line: item.node.line,
          });
        }
      }
      return { matches: results, error: null };
    }

    let candidates: { path: string; node: XmlNode }[] = [];
    const matchesTag = (node: XmlNode): boolean =>
      step.targetKind === 'wildcard' || node.tag === step.targetName;

    if (stepIdx === 0) {
      if (step.axis === 'child') {
        if (matchesTag(root)) {
          candidates.push({ path: rootPath, node: root });
        }
      } else {
        const all: { path: string; node: XmlNode }[] = [];
        collectXmlDescendants(root, rootPath, all);
        candidates = all.filter((entry) => matchesTag(entry.node));
      }
    } else {
      for (const parent of current) {
        if (step.axis === 'child') {
          for (const child of parent.node.children) {
            if (matchesTag(child)) {
              candidates.push({ path: `${parent.path}/${child.tag}`, node: child });
            }
          }
        } else {
          const desc: { path: string; node: XmlNode }[] = [];
          for (const child of parent.node.children) {
            collectXmlDescendants(child, `${parent.path}/${child.tag}`, desc);
          }
          candidates.push(...desc.filter((entry) => matchesTag(entry.node)));
        }
      }
    }

    if (step.predicate) {
      const pred = step.predicate;
      if (pred.kind === 'attrEquals') {
        candidates = candidates.filter((c) =>
          c.node.attributes.some((a) => a.name === pred.name && a.value === pred.value),
        );
      } else if (pred.kind === 'attrExists') {
        candidates = candidates.filter((c) => c.node.attributes.some((a) => a.name === pred.name));
      } else {
        const nth = candidates[pred.pos - 1];
        candidates = nth ? [nth] : [];
      }
    }

    current = candidates;
    if (isLast) {
      for (const item of current) {
        results.push({
          path: item.path,
          nodeKind: 'element',
          name: item.node.tag,
          value: item.node.text,
          line: item.node.line,
        });
      }
    }
  }

  return { matches: results, error: null };
}

// ============================================================================
// HTML & Emmet
// ============================================================================

const VOID_HTML_TAGS = new Set([
  'area',
  'base',
  'br',
  'col',
  'embed',
  'hr',
  'img',
  'input',
  'link',
  'meta',
  'param',
  'source',
  'track',
  'wbr',
]);

export function analyzeHtmlTagTree(input: string, maxDepth = 6): HtmlTagDepthSpan[] {
  const depthLimit = Math.max(1, Math.min(6, maxDepth));
  const spans: HtmlTagDepthSpan[] = [];
  const stack: {
    tagName: string;
    lower: string;
    depth: number;
    startLine: number;
    startCol: number;
  }[] = [];

  let pos = 0;
  let line = 1;
  let col = 0;

  const advance = (slice: string): void => {
    for (const ch of slice) {
      if (ch === '\n') {
        line += 1;
        col = 0;
      } else {
        col += 1;
      }
    }
  };

  while (pos < input.length) {
    if (input.startsWith('<!--', pos)) {
      const end = input.indexOf('-->', pos + 4);
      const nextPos = end === -1 ? input.length : end + 3;
      advance(input.slice(pos, nextPos));
      pos = nextPos;
      continue;
    }
    if (input.startsWith('<!', pos) || input.startsWith('<?', pos)) {
      const end = input.indexOf('>', pos + 2);
      const nextPos = end === -1 ? input.length : end + 1;
      advance(input.slice(pos, nextPos));
      pos = nextPos;
      continue;
    }
    if (input.startsWith('</', pos)) {
      const closeLine = line;
      const end = input.indexOf('>', pos + 2);
      const nextPos = end === -1 ? input.length : end + 1;
      const slice = input.slice(pos, nextPos);
      const closeName =
        slice
          .replace(/^<\/|>$/g, '')
          .trim()
          .split(/\s+/)[0]
          ?.toLowerCase() ?? '';
      advance(slice);
      const closeEndCol = col;
      pos = nextPos;
      for (let idx = stack.length - 1; idx >= 0; idx -= 1) {
        const frame = stack[idx];
        if (frame && frame.lower === closeName) {
          stack.splice(idx);
          spans.push({
            tagName: frame.tagName,
            depth: Math.min(frame.depth, depthLimit),
            startLine: frame.startLine,
            endLine: Math.max(closeLine, frame.startLine),
            startCol: frame.startCol,
            endCol: closeEndCol,
          });
          break;
        }
      }
      continue;
    }
    if (input[pos] === '<') {
      const openLine = line;
      const openCol = col;
      let end = pos + 1;
      let quote: string | null = null;
      while (end < input.length) {
        const ch = input[end] ?? '';
        if (quote) {
          if (ch === quote) {
            quote = null;
          }
        } else if (ch === '"' || ch === "'") {
          quote = ch;
        } else if (ch === '>') {
          end += 1;
          break;
        }
        end += 1;
      }
      const slice = input.slice(pos, end);
      advance(slice);
      const endCol = col;
      pos = end;

      const inner = slice.replace(/^<|>$/g, '').trim();
      const selfClosing = inner.endsWith('/');
      const tagMatch = /^[A-Za-z][A-Za-z0-9:-]*/.exec(inner);
      if (!tagMatch) {
        continue;
      }
      const tagName = tagMatch[0];
      const lower = tagName.toLowerCase();
      const depth = Math.min(stack.length + 1, depthLimit);
      if (selfClosing || VOID_HTML_TAGS.has(lower)) {
        spans.push({
          tagName,
          depth,
          startLine: openLine,
          endLine: line,
          startCol: openCol,
          endCol,
        });
      } else {
        stack.push({ tagName, lower, depth, startLine: openLine, startCol: openCol });
      }
      continue;
    }

    const ch = input[pos] ?? '';
    if (ch === '\n') {
      line += 1;
      col = 0;
    } else {
      col += 1;
    }
    pos += 1;
  }

  for (const frame of stack) {
    spans.push({
      tagName: frame.tagName,
      depth: Math.min(frame.depth, depthLimit),
      startLine: frame.startLine,
      endLine: Math.max(line, frame.startLine),
      startCol: frame.startCol,
      endCol: col,
    });
  }

  return spans.sort((a, b) => a.startLine - b.startLine || a.startCol - b.startCol);
}

interface EmmetNode {
  tag: string;
  id: string | null;
  classes: string[];
  attrs: [string, string][];
  text: string | null;
  count: number;
  children: EmmetNode[];
}

function splitEmmetTopLevel(input: string, delimiter: string): string[] {
  const parts: string[] = [];
  let current = '';
  let bracketDepth = 0;
  let braceDepth = 0;
  let quote: string | null = null;

  for (const ch of input) {
    if (quote) {
      current += ch;
      if (ch === quote) {
        quote = null;
      }
      continue;
    }
    if (ch === '"' || ch === "'") {
      quote = ch;
      current += ch;
      continue;
    }
    if (ch === '[') {
      bracketDepth += 1;
    } else if (ch === ']') {
      bracketDepth = Math.max(0, bracketDepth - 1);
    } else if (ch === '{') {
      braceDepth += 1;
    } else if (ch === '}') {
      braceDepth = Math.max(0, braceDepth - 1);
    }

    if (ch === delimiter && bracketDepth === 0 && braceDepth === 0) {
      parts.push(current.trim());
      current = '';
    } else {
      current += ch;
    }
  }
  if (current.trim()) {
    parts.push(current.trim());
  }
  return parts;
}

function parseEmmetAttrs(block: string): [string, string][] {
  const attrs: [string, string][] = [];
  let i = 0;
  while (i < block.length) {
    while (i < block.length && /\s/.test(block[i] ?? '')) {
      i += 1;
    }
    if (i >= block.length) {
      break;
    }
    const nameStart = i;
    while (i < block.length && !/\s|=/.test(block[i] ?? '')) {
      i += 1;
    }
    const name = block.slice(nameStart, i);
    while (i < block.length && /\s/.test(block[i] ?? '')) {
      i += 1;
    }
    let value = '';
    if (block[i] === '=') {
      i += 1;
      while (i < block.length && /\s/.test(block[i] ?? '')) {
        i += 1;
      }
      const q = block[i];
      if (q === '"' || q === "'") {
        i += 1;
        const valStart = i;
        while (i < block.length && block[i] !== q) {
          i += 1;
        }
        value = block.slice(valStart, i);
        if (block[i] === q) {
          i += 1;
        }
      } else {
        const valStart = i;
        while (i < block.length && !/\s/.test(block[i] ?? '')) {
          i += 1;
        }
        value = block.slice(valStart, i);
      }
    }
    if (name) {
      attrs.push([name, value]);
    }
  }
  return attrs;
}

function parseEmmetSegment(token: string): { node: EmmetNode | null; error: string | null } {
  const raw = token.trim();
  if (!raw) {
    return { node: null, error: 'Empty Emmet segment' };
  }
  let i = 0;
  let tag = '';
  while (i < raw.length && /[A-Za-z0-9:-]/.test(raw[i] ?? '')) {
    tag += raw[i];
    i += 1;
  }

  let id: string | null = null;
  const classes: string[] = [];
  const attrs: [string, string][] = [];
  let text: string | null = null;
  let count = 1;

  while (i < raw.length) {
    const ch = raw[i];
    if (ch === '.') {
      i += 1;
      const start = i;
      while (i < raw.length && /[A-Za-z0-9_$-]/.test(raw[i] ?? '')) {
        i += 1;
      }
      const cls = raw.slice(start, i);
      if (!cls) {
        return { node: null, error: "Expected class name after '.'" };
      }
      classes.push(cls);
    } else if (ch === '#') {
      i += 1;
      const start = i;
      while (i < raw.length && /[A-Za-z0-9_$-]/.test(raw[i] ?? '')) {
        i += 1;
      }
      const val = raw.slice(start, i);
      if (!val) {
        return { node: null, error: "Expected id after '#'" };
      }
      id = val;
    } else if (ch === '[') {
      const closeIdx = raw.indexOf(']', i + 1);
      if (closeIdx === -1) {
        return { node: null, error: "Unterminated '[' in Emmet abbreviation" };
      }
      attrs.push(...parseEmmetAttrs(raw.slice(i + 1, closeIdx)));
      i = closeIdx + 1;
    } else if (ch === '{') {
      const closeIdx = raw.indexOf('}', i + 1);
      if (closeIdx === -1) {
        return { node: null, error: "Unterminated '{' in Emmet abbreviation" };
      }
      text = raw.slice(i + 1, closeIdx);
      i = closeIdx + 1;
    } else if (ch === '*') {
      i += 1;
      const start = i;
      while (i < raw.length && /\d/.test(raw[i] ?? '')) {
        i += 1;
      }
      const parsed = Number.parseInt(raw.slice(start, i), 10);
      if (!Number.isFinite(parsed) || parsed < 1 || parsed > 100) {
        return { node: null, error: 'Emmet multiplier must be between 1 and 100' };
      }
      count = parsed;
    } else {
      return { node: null, error: `Unexpected character '${ch}' in Emmet abbreviation` };
    }
  }

  return {
    node: { tag: tag || 'div', id, classes, attrs, text, count, children: [] },
    error: null,
  };
}

function renderEmmetNode(node: EmmetNode, depth: number, out: string[]): void {
  const indent = '  '.repeat(depth);
  const voidTag = VOID_HTML_TAGS.has(node.tag.toLowerCase());

  for (let idx = 1; idx <= node.count; idx += 1) {
    const sub = (tpl: string): string => tpl.replaceAll('$', String(idx));
    let open = `<${node.tag}`;
    if (node.id !== null) {
      open += ` id="${encodeXmlEntities(sub(node.id))}"`;
    }
    if (node.classes.length > 0) {
      open += ` class="${encodeXmlEntities(node.classes.map(sub).join(' '))}"`;
    }
    for (const [k, v] of node.attrs) {
      open += ` ${k}="${encodeXmlEntities(sub(v))}"`;
    }
    open += '>';

    if (voidTag) {
      out.push(`${indent}${open}`);
      continue;
    }
    const text = node.text !== null ? encodeXmlEntities(sub(node.text)) : '';
    if (node.children.length === 0) {
      out.push(`${indent}${open}${text}</${node.tag}>`);
    } else {
      out.push(`${indent}${open}`);
      if (text) {
        out.push(`${indent}  ${text}`);
      }
      for (const child of node.children) {
        renderEmmetNode(child, depth + 1, out);
      }
      out.push(`${indent}</${node.tag}>`);
    }
  }
}

export function expandEmmet(abbr: string): { html: string; error: string | null } {
  const trimmed = abbr.trim();
  if (!trimmed) {
    return { html: '', error: 'Emmet abbreviation cannot be empty' };
  }
  const siblings = splitEmmetTopLevel(trimmed, '+');
  const roots: EmmetNode[] = [];

  for (const part of siblings) {
    const chain = splitEmmetTopLevel(part, '>');
    const nodes: EmmetNode[] = [];
    for (const seg of chain) {
      const parsed = parseEmmetSegment(seg);
      if (parsed.error || !parsed.node) {
        return { html: '', error: parsed.error ?? 'Invalid Emmet abbreviation' };
      }
      nodes.push(parsed.node);
    }
    while (nodes.length > 1) {
      const child = nodes.pop();
      const parent = nodes[nodes.length - 1];
      if (child && parent) {
        parent.children.push(child);
      }
    }
    if (nodes[0]) {
      roots.push(nodes[0]);
    }
  }

  const lines: string[] = [];
  for (const root of roots) {
    renderEmmetNode(root, 0, lines);
  }
  return { html: lines.join('\n'), error: null };
}

export function buildSafeHtmlPreview(html: string, options?: Partial<HtmlPreviewOptions>): string {
  const darkMode = options?.darkMode ?? false;
  const allowInlineScripts = options?.allowInlineScripts ?? false;
  const viewportWidth = options?.viewportWidth ?? null;

  const scriptPolicy = allowInlineScripts ? "script-src 'unsafe-inline'" : "script-src 'none'";
  const csp = `default-src 'none'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; ${scriptPolicy};`;
  let cleaned = html;
  for (let pass = 0; pass < 4; pass += 1) {
    const prev = cleaned;
    cleaned = cleaned.replace(/<base\b[^>]*>/gi, '');
    cleaned = cleaned.replace(/<meta\b[^>]*http-equiv\s*=\s*['"]?refresh[^>]*>/gi, '');
    if (!allowInlineScripts) {
      cleaned = cleaned.replace(/<script\b[^>]*>[\s\S]*?<\/script\s*>/gi, '');
      cleaned = cleaned.replace(/<\/?script\b[^>]*>/gi, '');
      cleaned = cleaned.replace(/\s+on[a-z0-9_-]+\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+)/gi, '');
      cleaned = cleaned.replace(
        // eslint-disable-next-line no-control-regex
        /(?:j[\s\u0000-\u001f]*a[\s\u0000-\u001f]*v[\s\u0000-\u001f]*a[\s\u0000-\u001f]*s[\s\u0000-\u001f]*c[\s\u0000-\u001f]*r[\s\u0000-\u001f]*i[\s\u0000-\u001f]*p[\s\u0000-\u001f]*t|v[\s\u0000-\u001f]*b[\s\u0000-\u001f]*s[\s\u0000-\u001f]*c[\s\u0000-\u001f]*r[\s\u0000-\u001f]*i[\s\u0000-\u001f]*p[\s\u0000-\u001f]*t|data\s*:\s*(?:text\/html|image\/svg\+xml))\s*:?/gi,
        'blocked:',
      );
    }
    if (cleaned === prev) {
      break;
    }
  }

  const scheme = darkMode ? 'dark' : 'light';
  const rootStyle =
    typeof document !== 'undefined' && typeof getComputedStyle === 'function'
      ? getComputedStyle(document.documentElement)
      : null;
  const bg = rootStyle?.getPropertyValue('--ed-bg').trim() || 'Canvas';
  const fg = rootStyle?.getPropertyValue('--ed-text').trim() || 'CanvasText';
  const border = rootStyle?.getPropertyValue('--dc-border').trim() || 'ButtonBorder';
  const widthCss = viewportWidth ? `max-width: ${viewportWidth}px; margin: 0 auto;` : '';

  return [
    '<!DOCTYPE html>',
    '<html lang="en">',
    '<head>',
    '<meta charset="utf-8">',
    `<meta http-equiv="Content-Security-Policy" content="${csp}">`,
    '<style>',
    `:root { color-scheme: ${scheme}; }`,
    `html, body { margin: 0; padding: 12px; background: ${bg}; color: ${fg}; font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif; line-height: 1.5; ${widthCss} }`,
    'table { border-collapse: collapse; width: 100%; }',
    `th, td { border: 1px solid ${border}; padding: 6px 10px; }`,
    '</style>',
    '</head>',
    '<body>',
    cleaned,
    '</body>',
    '</html>',
  ].join('\n');
}

// ============================================================================
// Markdown GFM
// ============================================================================

function slugifyHeading(text: string, seen: Map<string, number>): string {
  const base =
    text
      .trim()
      .toLowerCase()
      .replace(/[^a-z0-9\s_-]/g, '')
      .replace(/[\s_-]+/g, '-')
      .replace(/^-+|-+$/g, '') || 'section';
  const count = seen.get(base) ?? 0;
  seen.set(base, count + 1);
  return count === 0 ? base : `${base}-${count}`;
}

function isSafeMarkdownUrl(url: string): boolean {
  // Strip ASCII control characters and whitespace before checking URL scheme.
  // eslint-disable-next-line no-control-regex
  const cleaned = url.replace(/[\u0000-\u001f\u007f\s]+/g, '').toLowerCase();
  if (!cleaned) {
    return false;
  }
  if (
    cleaned.startsWith('javascript:') ||
    cleaned.startsWith('vbscript:') ||
    cleaned.startsWith('data:text/html') ||
    cleaned.startsWith('data:image/svg+xml')
  ) {
    return false;
  }
  if (
    cleaned.startsWith('http://') ||
    cleaned.startsWith('https://') ||
    cleaned.startsWith('mailto:') ||
    cleaned.startsWith('#') ||
    cleaned.startsWith('/') ||
    cleaned.startsWith('./') ||
    cleaned.startsWith('../') ||
    /^data:image\/(?:png|jpeg|jpg|gif|webp);/i.test(cleaned)
  ) {
    return true;
  }
  const beforeDelim = cleaned.split(/[/?#]/, 1)[0] ?? cleaned;
  return !beforeDelim.includes(':');
}

// --- Raw HTML embedded in Markdown (GitHub-style READMEs) -------------------------------------
// The renderer passes embedded HTML through verbatim. Its output is therefore UNTRUSTED markup and
// must only ever reach the DOM through `mountSanitizedHtml` / `[dcSafeHtml]` (allowlist sanitizer).

const MD_HTML_ATTR_SRC =
  String.raw`\s+[A-Za-z_:][\w.:-]*(?:\s*=\s*(?:"[^"]*"|'[^']*'|[^\s"'=<>` + '`' + String.raw`]+))?`;
const MD_HTML_OPEN_TAG_SRC = String.raw`<[A-Za-z][A-Za-z0-9-]*(?:${MD_HTML_ATTR_SRC})*\s*\/?>`;
const MD_HTML_CLOSE_TAG_SRC = String.raw`<\/[A-Za-z][A-Za-z0-9-]*\s*>`;
const MD_HTML_COMMENT_SRC = String.raw`<!--[\s\S]*?-->`;

const MD_INLINE_HTML_RE = new RegExp(
  `(?:${MD_HTML_OPEN_TAG_SRC}|${MD_HTML_CLOSE_TAG_SRC}|${MD_HTML_COMMENT_SRC})`,
  'y',
);
const MD_ENTITY_RE = /&(?:[A-Za-z][A-Za-z0-9]{1,31}|#[0-9]{1,7}|#[xX][0-9A-Fa-f]{1,6});/y;
const MD_AUTOLINK_RE = /<(https?:\/\/[^\s<>]+)>/y;

/** CommonMark "type 6" block-level tag names: a line starting with one of them opens an HTML block. */
const MD_HTML_BLOCK_TAGS =
  'address|article|aside|base|basefont|blockquote|body|caption|center|col|colgroup|dd|details|dialog|dir|div|dl|dt|fieldset|figcaption|figure|footer|form|frame|frameset|h[1-6]|head|header|hr|html|iframe|legend|li|link|main|menu|menuitem|nav|noframes|ol|optgroup|option|p|search|section|summary|table|tbody|td|tfoot|th|thead|title|tr|track|ul';
const MD_HTML_BLOCK_START_RE = new RegExp(
  String.raw`^<\/?(?:${MD_HTML_BLOCK_TAGS})(?:\s|\/?>|$)`,
  'i',
);
const MD_HTML_VERBATIM_START_RE = /^<(pre|script|style|textarea)(?:\s|>|$)/i;
/** CommonMark "type 7": a line consisting of exactly one complete open or close tag. */
const MD_HTML_LONE_TAG_RE = new RegExp(
  `^(?:${MD_HTML_OPEN_TAG_SRC}|${MD_HTML_CLOSE_TAG_SRC})\\s*$`,
);

type MdHtmlBlockKind = 'comment' | 'verbatim' | 'block' | 'lone';

function detectMdHtmlBlock(trimmedLine: string): MdHtmlBlockKind | null {
  if (!trimmedLine.startsWith('<')) {
    return null;
  }
  if (trimmedLine.startsWith('<!--')) {
    return 'comment';
  }
  if (MD_HTML_VERBATIM_START_RE.test(trimmedLine)) {
    return 'verbatim';
  }
  if (MD_HTML_BLOCK_START_RE.test(trimmedLine)) {
    return 'block';
  }
  return MD_HTML_LONE_TAG_RE.test(trimmedLine) ? 'lone' : null;
}

/** Reads the raw HTML block starting at `start`; returns its lines and the index after the block. */
function readMdHtmlBlock(
  lines: readonly string[],
  start: number,
  kind: MdHtmlBlockKind,
): { readonly raw: string; readonly next: number } {
  const out: string[] = [];
  let i = start;
  if (kind === 'comment' || kind === 'verbatim') {
    const first = (lines[start] ?? '').trimStart();
    const tag = kind === 'verbatim' ? (MD_HTML_VERBATIM_START_RE.exec(first)?.[1] ?? 'pre') : '';
    const endMarker = kind === 'comment' ? '-->' : `</${tag.toLowerCase()}`;
    while (i < lines.length) {
      const cur = lines[i] ?? '';
      out.push(cur);
      i += 1;
      const haystack = i - 1 === start && kind === 'comment' ? cur.trimStart().slice(4) : cur;
      if (haystack.toLowerCase().includes(endMarker)) {
        break;
      }
    }
  } else {
    while (i < lines.length && (lines[i] ?? '').trim()) {
      out.push(lines[i] ?? '');
      i += 1;
    }
  }
  return { raw: out.join('\n'), next: i };
}

function renderMarkdownInline(text: string): string {
  let out = '';
  let i = 0;

  while (i < text.length) {
    if (text[i] === '`') {
      const end = text.indexOf('`', i + 1);
      if (end !== -1) {
        out += `<code>${encodeXmlEntities(text.slice(i + 1, end))}</code>`;
        i = end + 1;
        continue;
      }
    }

    if (text[i] === '<') {
      MD_AUTOLINK_RE.lastIndex = i;
      const autolink = MD_AUTOLINK_RE.exec(text);
      if (autolink) {
        const url = encodeXmlEntities(autolink[1] ?? '');
        out += `<a href="${url}" rel="noopener noreferrer">${url}</a>`;
        i += autolink[0].length;
        continue;
      }
      MD_INLINE_HTML_RE.lastIndex = i;
      const rawTag = MD_INLINE_HTML_RE.exec(text);
      if (rawTag) {
        out += rawTag[0];
        i += rawTag[0].length;
        continue;
      }
    }

    if (text[i] === '&') {
      MD_ENTITY_RE.lastIndex = i;
      const entity = MD_ENTITY_RE.exec(text);
      if (entity) {
        out += entity[0];
        i += entity[0].length;
        continue;
      }
    }

    if (text[i] === '!' && text[i + 1] === '[') {
      const closeBracket = text.indexOf(']', i + 2);
      if (closeBracket !== -1 && text[closeBracket + 1] === '(') {
        const closeParen = text.indexOf(')', closeBracket + 2);
        if (closeParen !== -1) {
          const alt = text.slice(i + 2, closeBracket);
          const url = text.slice(closeBracket + 2, closeParen).trim();
          out += isSafeMarkdownUrl(url)
            ? `<img src="${encodeXmlEntities(url)}" alt="${encodeXmlEntities(alt)}" />`
            : encodeXmlEntities(alt);
          i = closeParen + 1;
          continue;
        }
      }
    }

    if (text[i] === '[') {
      const closeBracket = text.indexOf(']', i + 1);
      if (closeBracket !== -1 && text[closeBracket + 1] === '(') {
        const closeParen = text.indexOf(')', closeBracket + 2);
        if (closeParen !== -1) {
          const label = text.slice(i + 1, closeBracket);
          const url = text.slice(closeBracket + 2, closeParen).trim();
          out += isSafeMarkdownUrl(url)
            ? `<a href="${encodeXmlEntities(url)}" rel="noopener noreferrer">${renderMarkdownInline(label)}</a>`
            : renderMarkdownInline(label);
          i = closeParen + 1;
          continue;
        }
      }
    }

    if ((text[i] === '*' && text[i + 1] === '*') || (text[i] === '_' && text[i + 1] === '_')) {
      const marker = text.slice(i, i + 2);
      const end = text.indexOf(marker, i + 2);
      if (end !== -1) {
        out += `<strong>${renderMarkdownInline(text.slice(i + 2, end))}</strong>`;
        i = end + 2;
        continue;
      }
    }

    if (text[i] === '~' && text[i + 1] === '~') {
      const end = text.indexOf('~~', i + 2);
      if (end !== -1) {
        out += `<del>${renderMarkdownInline(text.slice(i + 2, end))}</del>`;
        i = end + 2;
        continue;
      }
    }

    if (text[i] === '*' || text[i] === '_') {
      const marker = text[i] ?? '*';
      const end = text.indexOf(marker, i + 1);
      if (end > i + 1) {
        out += `<em>${renderMarkdownInline(text.slice(i + 1, end))}</em>`;
        i = end + 1;
        continue;
      }
    }

    out += encodeXmlEntities(text[i] ?? '');
    i += 1;
  }

  return out;
}

function splitMdTableRow(line: string): string[] {
  return line
    .trim()
    .replace(/^\|/, '')
    .replace(/\|$/, '')
    .split('|')
    .map((c) => c.trim());
}

function parseMdTableAligns(line: string): string[] | null {
  if (!line.includes('-') || !line.includes('|')) {
    return null;
  }
  const cells = splitMdTableRow(line);
  if (cells.length === 0) {
    return null;
  }
  const aligns: string[] = [];
  for (const cell of cells) {
    if (!/^:?-{3,}:?$/.test(cell)) {
      return null;
    }
    if (cell.startsWith(':') && cell.endsWith(':')) {
      aligns.push('center');
    } else if (cell.startsWith(':')) {
      aligns.push('left');
    } else if (cell.endsWith(':')) {
      aligns.push('right');
    } else {
      aligns.push('');
    }
  }
  return aligns;
}

export function extractMarkdownToc(input: string): MarkdownHeading[] {
  const lines = input.split(/\r?\n/);
  const toc: MarkdownHeading[] = [];
  const seen = new Map<string, number>();
  let fenceChar: string | null = null;
  let fenceLen = 0;

  for (let idx = 0; idx < lines.length; idx += 1) {
    const line = lines[idx] ?? '';
    const trimmed = line.trimStart();
    if (fenceChar) {
      if (trimmed.startsWith(fenceChar.repeat(fenceLen)) && !trimmed.slice(fenceLen).trim()) {
        fenceChar = null;
      }
      continue;
    }
    const fenceMatch = /^(`{3,}|~{3,})/.exec(trimmed);
    if (fenceMatch) {
      fenceChar = fenceMatch[1]?.[0] ?? '`';
      fenceLen = fenceMatch[1]?.length ?? 3;
      continue;
    }
    const headingMatch = /^(#{1,6})\s+(.+?)\s*#*$/.exec(trimmed);
    if (headingMatch) {
      const level = headingMatch[1]?.length ?? 1;
      const text = headingMatch[2]?.trim() ?? '';
      if (text) {
        toc.push({ level, text, slug: slugifyHeading(text, seen), line: idx + 1 });
      }
    }
  }

  return toc;
}

export function renderMarkdownGfm(input: string): MarkdownRenderResult {
  const lines = input.split(/\r?\n/);
  const blocks: string[] = [];
  const toc: MarkdownHeading[] = [];
  const mermaidBlocks: string[] = [];
  const seen = new Map<string, number>();
  let taskTotal = 0;
  let taskCompleted = 0;

  let i = 0;
  while (i < lines.length) {
    const line = lines[i] ?? '';
    const trimmed = line.trimStart();
    const lineNo = i + 1;

    if (!trimmed) {
      i += 1;
      continue;
    }

    // Fenced code / Mermaid
    const fenceMatch = /^(`{3,}|~{3,})\s*([A-Za-z0-9_+-]*)/.exec(trimmed);
    if (fenceMatch) {
      const fenceChar = fenceMatch[1]?.[0] ?? '`';
      const fenceLen = fenceMatch[1]?.length ?? 3;
      const lang = (fenceMatch[2] ?? '').toLowerCase();
      i += 1;
      const codeLines: string[] = [];
      while (i < lines.length) {
        const cur = (lines[i] ?? '').trim();
        if (cur.startsWith(fenceChar.repeat(fenceLen)) && !cur.replaceAll(fenceChar, '').trim()) {
          i += 1;
          break;
        }
        codeLines.push(lines[i] ?? '');
        i += 1;
      }
      const rawCode = codeLines.join('\n');
      const escaped = encodeXmlEntities(rawCode);
      if (lang === 'mermaid') {
        mermaidBlocks.push(rawCode);
        blocks.push(
          `<div class="dc-mermaid-block" data-mermaid="true" data-source-line="${lineNo}"><div class="dc-mermaid-header">Mermaid Diagram</div><pre class="dc-mermaid-source">${escaped}</pre></div>`,
        );
      } else {
        const cls = lang ? ` class="language-${lang}"` : '';
        blocks.push(
          `<pre class="dc-md-pre" data-source-line="${lineNo}"><code${cls}>${escaped}</code></pre>`,
        );
      }
      continue;
    }

    // Raw HTML block (passed through; sanitized when mounted)
    const htmlKind = detectMdHtmlBlock(trimmed);
    if (htmlKind) {
      const block = readMdHtmlBlock(lines, i, htmlKind);
      blocks.push(block.raw);
      i = block.next;
      continue;
    }

    // Heading
    const headingMatch = /^(#{1,6})\s+(.+?)\s*#*$/.exec(trimmed);
    if (headingMatch) {
      const level = headingMatch[1]?.length ?? 1;
      const text = headingMatch[2]?.trim() ?? '';
      const slug = slugifyHeading(text, seen);
      toc.push({ level, text, slug, line: lineNo });
      blocks.push(
        `<h${level} id="${slug}" data-source-line="${lineNo}">${renderMarkdownInline(text)}</h${level}>`,
      );
      i += 1;
      continue;
    }

    // Horizontal rule
    if (/^(-{3,}|\*{3,}|_{3,})$/.test(trimmed.replace(/\s+/g, ''))) {
      blocks.push(`<hr data-source-line="${lineNo}" />`);
      i += 1;
      continue;
    }

    // GFM Table
    const nextLine = lines[i + 1];
    if (nextLine !== undefined && line.includes('|')) {
      const aligns = parseMdTableAligns(nextLine);
      if (aligns) {
        const headers = splitMdTableRow(line);
        i += 2;
        let tbl = `<table data-source-line="${lineNo}"><thead><tr>`;
        headers.forEach((h, idx) => {
          const align = aligns[idx] ? ` style="text-align:${aligns[idx]}"` : '';
          tbl += `<th${align}>${renderMarkdownInline(h)}</th>`;
        });
        tbl += '</tr></thead><tbody>';
        while (i < lines.length && (lines[i] ?? '').trim() && (lines[i] ?? '').includes('|')) {
          const cells = splitMdTableRow(lines[i] ?? '');
          tbl += '<tr>';
          headers.forEach((_, idx) => {
            const align = aligns[idx] ? ` style="text-align:${aligns[idx]}"` : '';
            tbl += `<td${align}>${renderMarkdownInline(cells[idx] ?? '')}</td>`;
          });
          tbl += '</tr>';
          i += 1;
        }
        tbl += '</tbody></table>';
        blocks.push(tbl);
        continue;
      }
    }

    // Blockquote
    if (trimmed.startsWith('>')) {
      const qLines: string[] = [];
      while (i < lines.length && (lines[i] ?? '').trimStart().startsWith('>')) {
        const content = (lines[i] ?? '').trimStart().replace(/^>\s?/, '');
        qLines.push(renderMarkdownInline(content));
        i += 1;
      }
      blocks.push(
        `<blockquote data-source-line="${lineNo}"><p>${qLines.join('<br />')}</p></blockquote>`,
      );
      continue;
    }

    // Task list
    if (/^[-*+]\s+\[[ xX]\](\s|$)/.test(trimmed)) {
      let listHtml = `<ul class="dc-md-task-list" data-source-line="${lineNo}">`;
      while (i < lines.length) {
        const taskMatch = /^[-*+]\s+\[([ xX])\](?:\s+(.*))?$/.exec((lines[i] ?? '').trimStart());
        if (!taskMatch) {
          break;
        }
        const checked = (taskMatch[1] ?? '').toLowerCase() === 'x';
        taskTotal += 1;
        if (checked) {
          taskCompleted += 1;
        }
        const body = taskMatch[2] ?? '';
        listHtml += `<li class="dc-md-task-item"><input type="checkbox" disabled${checked ? ' checked' : ''} /> <span>${renderMarkdownInline(body)}</span></li>`;
        i += 1;
      }
      listHtml += '</ul>';
      blocks.push(listHtml);
      continue;
    }

    // Unordered list
    if (/^[-*+]\s+/.test(trimmed)) {
      let listHtml = `<ul data-source-line="${lineNo}">`;
      while (i < lines.length) {
        const cur = (lines[i] ?? '').trimStart();
        if (/^[-*+]\s+\[[ xX]\](\s|$)/.test(cur)) {
          break;
        }
        const m = /^[-*+]\s+(.*)$/.exec(cur);
        if (!m) {
          break;
        }
        listHtml += `<li>${renderMarkdownInline(m[1] ?? '')}</li>`;
        i += 1;
      }
      listHtml += '</ul>';
      blocks.push(listHtml);
      continue;
    }

    // Ordered list
    if (/^\d+[.)]\s+/.test(trimmed)) {
      let listHtml = `<ol data-source-line="${lineNo}">`;
      while (i < lines.length) {
        const m = /^\d+[.)]\s+(.*)$/.exec((lines[i] ?? '').trimStart());
        if (!m) {
          break;
        }
        listHtml += `<li>${renderMarkdownInline(m[1] ?? '')}</li>`;
        i += 1;
      }
      listHtml += '</ol>';
      blocks.push(listHtml);
      continue;
    }

    // Paragraph
    const paraLines: string[] = [];
    while (i < lines.length) {
      const cur = (lines[i] ?? '').trimStart();
      if (
        !cur ||
        /^(#{1,6})\s+/.test(cur) ||
        /^(`{3,}|~{3,})/.test(cur) ||
        cur.startsWith('>') ||
        /^[-*+]\s+/.test(cur) ||
        /^\d+[.)]\s+/.test(cur) ||
        /^(-{3,}|\*{3,}|_{3,})$/.test(cur.replace(/\s+/g, ''))
      ) {
        break;
      }
      // Block-level HTML may interrupt a paragraph; a lone inline tag line may not.
      const curHtml = paraLines.length > 0 ? detectMdHtmlBlock(cur) : null;
      if (curHtml && curHtml !== 'lone') {
        break;
      }
      const peek = lines[i + 1];
      if (peek !== undefined && cur.includes('|') && parseMdTableAligns(peek)) {
        break;
      }
      paraLines.push(cur);
      i += 1;
    }
    if (paraLines.length > 0) {
      // Rendered as one unit so inline HTML tags may span several source lines.
      blocks.push(
        `<p data-source-line="${lineNo}">${renderMarkdownInline(paraLines.join('\n'))}</p>`,
      );
    }
  }

  return {
    html: blocks.join('\n'),
    toc,
    mermaidBlocks,
    taskTotal,
    taskCompleted,
  };
}
