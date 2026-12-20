import {
  JsonFormatMode,
  JsonPathMatch,
  JsonSchemaHint,
  JsonTableData,
  JsonTreeNode,
  JsonValidationError,
  JsonValidationResult,
  JsonValueKind,
} from './structured-modes.models';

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
