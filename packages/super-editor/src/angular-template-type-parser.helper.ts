import type { FileTextReader } from './symbol-definition.helper';
import {
  ParsedClassMember,
  escapeRegExp,
  findBlockEndLine,
  parseClassMembers,
  parseFileImports,
  resolveRelativeModuleCandidates,
} from './symbol-definition-parser.helper';

export const MAX_TYPE_DEPTH = 14;

export type ResolvedTypeSpec =
  | {
      readonly kind: 'named';
      readonly name: string;
      readonly filePath: string;
      readonly text: string;
    }
  | {
      readonly kind: 'inline';
      readonly body: string;
      readonly filePath: string;
      readonly text: string;
    }
  | {
      readonly kind: 'array';
      readonly element: ResolvedTypeSpec;
    }
  | {
      readonly kind: 'map';
      readonly value: ResolvedTypeSpec;
    };

export interface ParsedTypeMember {
  readonly name: string;
  readonly optional: boolean;
  readonly kind: 'property' | 'method';
  readonly typeText: string;
  readonly documentation?: string;
  readonly ownerName: string;
  readonly ownerFilePath: string;
  readonly ownerText: string;
}

export interface LocatedDeclaration {
  readonly filePath: string;
  readonly text: string;
  readonly kind: 'interface' | 'type' | 'class' | 'value';
}

export function stripOuterParens(raw: string): string {
  let s = raw.trim();
  while (s.startsWith('(') && s.endsWith(')')) {
    let depth = 0;
    let wrapsAll = true;
    for (let i = 0; i < s.length; i += 1) {
      const ch = s[i];
      if (ch === '(') depth += 1;
      else if (ch === ')') {
        depth -= 1;
        if (depth === 0 && i < s.length - 1) {
          wrapsAll = false;
          break;
        }
      }
    }
    if (!wrapsAll) break;
    s = s.slice(1, -1).trim();
  }
  return s;
}

export function extractBalanced(
  text: string,
  openIdx: number,
  openCh: string,
  closeCh: string,
): { readonly content: string; readonly endIdx: number } | null {
  if (text[openIdx] !== openCh) return null;
  let depth = 0;
  let inQuote: string | null = null;
  let inLineComment = false;
  let inBlockComment = false;
  for (let i = openIdx; i < text.length; i += 1) {
    const ch = text[i] ?? '';
    const next = text[i + 1] ?? '';
    if (inLineComment) {
      if (ch === '\n') inLineComment = false;
      continue;
    }
    if (inBlockComment) {
      if (ch === '*' && next === '/') {
        inBlockComment = false;
        i += 1;
      }
      continue;
    }
    if (inQuote) {
      if (ch === '\\') {
        i += 1;
        continue;
      }
      if (ch === inQuote) inQuote = null;
      continue;
    }
    if (ch === '/' && next === '/') {
      inLineComment = true;
      i += 1;
      continue;
    }
    if (ch === '/' && next === '*') {
      inBlockComment = true;
      i += 1;
      continue;
    }
    if (ch === '"' || ch === "'" || ch === '`') {
      inQuote = ch;
      continue;
    }
    if (ch === openCh) {
      depth += 1;
    } else if (ch === closeCh) {
      depth -= 1;
      if (depth === 0) {
        return { content: text.slice(openIdx + 1, i), endIdx: i };
      }
    }
  }
  return null;
}

export function splitTopLevel(raw: string, separator: string): string[] {
  const parts: string[] = [];
  let depthParen = 0;
  let depthBracket = 0;
  let depthBrace = 0;
  let depthAngle = 0;
  let inQuote: string | null = null;
  let inLineComment = false;
  let inBlockComment = false;
  let start = 0;

  for (let i = 0; i < raw.length; i += 1) {
    const ch = raw[i] ?? '';
    const next = raw[i + 1] ?? '';
    if (inLineComment) {
      if (ch === '\n') inLineComment = false;
      continue;
    }
    if (inBlockComment) {
      if (ch === '*' && next === '/') {
        inBlockComment = false;
        i += 1;
      }
      continue;
    }
    if (inQuote) {
      if (ch === '\\') {
        i += 1;
        continue;
      }
      if (ch === inQuote) inQuote = null;
      continue;
    }
    if (ch === '/' && next === '/') {
      inLineComment = true;
      i += 1;
      continue;
    }
    if (ch === '/' && next === '*') {
      inBlockComment = true;
      i += 1;
      continue;
    }
    if (ch === '"' || ch === "'" || ch === '`') {
      inQuote = ch;
      continue;
    }
    if (ch === '(') depthParen += 1;
    else if (ch === ')') depthParen = Math.max(0, depthParen - 1);
    else if (ch === '[') depthBracket += 1;
    else if (ch === ']') depthBracket = Math.max(0, depthBracket - 1);
    else if (ch === '{') depthBrace += 1;
    else if (ch === '}') depthBrace = Math.max(0, depthBrace - 1);
    else if (ch === '<') depthAngle += 1;
    else if (ch === '>' && raw[i - 1] !== '=') depthAngle = Math.max(0, depthAngle - 1);
    else if (
      ch === separator &&
      depthParen === 0 &&
      depthBracket === 0 &&
      depthBrace === 0 &&
      depthAngle === 0
    ) {
      parts.push(raw.slice(start, i).trim());
      start = i + 1;
    }
  }
  const tail = raw.slice(start).trim();
  if (tail) parts.push(tail);
  return parts;
}

export function splitMemberChain(expr: string): string[] {
  const segments: string[] = [];
  let depthParen = 0;
  let depthBracket = 0;
  let depthBrace = 0;
  let inQuote: string | null = null;
  let start = 0;

  for (let i = 0; i < expr.length; i += 1) {
    const ch = expr[i] ?? '';
    if (inQuote) {
      if (ch === '\\') {
        i += 1;
        continue;
      }
      if (ch === inQuote) inQuote = null;
      continue;
    }
    if (ch === '"' || ch === "'" || ch === '`') {
      inQuote = ch;
      continue;
    }
    if (ch === '(') depthParen += 1;
    else if (ch === ')') depthParen = Math.max(0, depthParen - 1);
    else if (ch === '[') depthBracket += 1;
    else if (ch === ']') depthBracket = Math.max(0, depthBracket - 1);
    else if (ch === '{') depthBrace += 1;
    else if (ch === '}') depthBrace = Math.max(0, depthBrace - 1);
    else if (ch === '.' && depthParen === 0 && depthBracket === 0 && depthBrace === 0) {
      const seg = expr.slice(start, i).replace(/\?$/, '').trim();
      if (seg) segments.push(seg);
      start = i + 1;
    }
  }
  const tail = expr.slice(start).trim();
  if (tail) segments.push(tail);
  return segments;
}

export function formatTypeSummary(spec: ResolvedTypeSpec | null): string | undefined {
  if (!spec) return undefined;
  if (spec.kind === 'named') return spec.name;
  if (spec.kind === 'array') {
    const inner = formatTypeSummary(spec.element);
    return inner ? `${inner}[]` : 'Array';
  }
  if (spec.kind === 'map') {
    const inner = formatTypeSummary(spec.value);
    return inner ? `Map<string, ${inner}>` : 'Map';
  }
  return 'object';
}

export function parseTypeString(
  rawType: string,
  filePath: string,
  text: string,
  depth = 0,
): ResolvedTypeSpec | null {
  if (depth > MAX_TYPE_DEPTH) return null;
  let cleaned = stripOuterParens(rawType.trim().replace(/;$/, '').trim());
  if (!cleaned) return null;

  // Strip nullish union branches: `Comparison[] | undefined | null` -> `Comparison[]`
  const unionParts = splitTopLevel(cleaned, '|').filter(
    (p) => p !== 'undefined' && p !== 'null' && p !== 'void' && p !== 'never',
  );
  if (unionParts.length === 0) return null;
  if (unionParts.length === 1) {
    cleaned = stripOuterParens(unionParts[0]!);
  } else {
    // Prefer an object/array/named member type over primitive union members
    const preferred =
      unionParts.find(
        (p) =>
          p.startsWith('{') ||
          p.endsWith('[]') ||
          /^[A-Z][A-Za-z0-9_$]*/.test(p) ||
          /^readonly\s+/.test(p),
      ) ?? unionParts[0]!;
    cleaned = stripOuterParens(preferred);
  }

  if (cleaned.startsWith('readonly ')) {
    cleaned = stripOuterParens(cleaned.slice('readonly '.length));
  }

  // Inline object type `{ a: string; b?: Foo }`
  if (cleaned.startsWith('{')) {
    const balanced = extractBalanced(cleaned, 0, '{', '}');
    if (balanced) {
      return { kind: 'inline', body: balanced.content, filePath, text };
    }
  }

  // Array shorthand `T[]`
  if (cleaned.endsWith('[]')) {
    const inner = parseTypeString(cleaned.slice(0, -2), filePath, text, depth + 1);
    return inner ? { kind: 'array', element: inner } : null;
  }

  // Generic wrapper: Signal<T>, Array<T>, ReadonlyArray<T>, Map<K, V>, etc.
  const genericHead = /^([A-Za-z_$][A-Za-z0-9_$]*)\s*</.exec(cleaned);
  if (genericHead?.[1]) {
    const wrapper = genericHead[1];
    const angleIdx = cleaned.indexOf('<');
    const innerBalanced = extractBalanced(cleaned, angleIdx, '<', '>');
    if (innerBalanced) {
      const typeArgs = splitTopLevel(innerBalanced.content, ',');
      if (
        (wrapper === 'Array' ||
          wrapper === 'ReadonlyArray' ||
          wrapper === 'Set' ||
          wrapper === 'ReadonlySet' ||
          wrapper === 'Iterable') &&
        typeArgs[0]
      ) {
        const elem = parseTypeString(typeArgs[0], filePath, text, depth + 1);
        return elem ? { kind: 'array', element: elem } : null;
      }
      if ((wrapper === 'Map' || wrapper === 'ReadonlyMap') && typeArgs[1]) {
        const val = parseTypeString(typeArgs[1], filePath, text, depth + 1);
        return val ? { kind: 'map', value: val } : null;
      }
      if (
        (wrapper === 'Signal' ||
          wrapper === 'WritableSignal' ||
          wrapper === 'InputSignal' ||
          wrapper === 'InputSignalWithTransform' ||
          wrapper === 'ModelSignal' ||
          wrapper === 'Computed' ||
          wrapper === 'Readonly' ||
          wrapper === 'Partial' ||
          wrapper === 'Required' ||
          wrapper === 'NonNullable' ||
          wrapper === 'Promise' ||
          wrapper === 'Observable') &&
        typeArgs[0]
      ) {
        return parseTypeString(typeArgs[0], filePath, text, depth + 1);
      }
    }
    if (/^[A-Z][A-Za-z0-9_$]*$/.test(wrapper)) {
      return { kind: 'named', name: wrapper, filePath, text };
    }
  }

  const identMatch = /^([A-Z][A-Za-z0-9_$]*)$/.exec(cleaned);
  if (identMatch?.[1]) {
    return { kind: 'named', name: identMatch[1], filePath, text };
  }
  return null;
}

export function unwrapIterableType(spec: ResolvedTypeSpec | null): ResolvedTypeSpec | null {
  if (!spec) return null;
  if (spec.kind === 'array') return spec.element;
  if (spec.kind === 'map') return spec.value;
  return null;
}

export function parseObjectTypeBodyMembers(
  body: string,
  ownerName: string,
  ownerFilePath: string,
  ownerText: string,
): ParsedTypeMember[] {
  const members: ParsedTypeMember[] = [];
  const seen = new Set<string>();
  const lines = body.split('\n');
  let depth = 0;
  let pendingDocLines: string[] = [];
  let inBlockDoc = false;

  // Support both multi-line interfaces and single-line `{ type: string; description: string }`
  const entries: { readonly text: string; readonly doc?: string }[] = [];
  if (!body.includes('\n')) {
    for (const part of splitTopLevel(body, ';')) {
      for (const sub of splitTopLevel(part, ',')) {
        if (sub.trim()) entries.push({ text: sub.trim() });
      }
    }
  } else {
    let buffer = '';
    let bufferDoc: string | undefined;
    for (const rawLine of lines) {
      const trimmed = rawLine.trim();
      if (depth === 0) {
        if (trimmed.startsWith('/**')) {
          inBlockDoc = !trimmed.includes('*/');
          const clean = trimmed
            .replace(/^\/\*\*\s*/, '')
            .replace(/\*\/$/, '')
            .trim();
          pendingDocLines = clean ? [clean] : [];
          continue;
        }
        if (inBlockDoc) {
          if (trimmed.includes('*/')) {
            inBlockDoc = false;
            const clean = trimmed
              .replace(/\*\/.*$/, '')
              .replace(/^\*\s?/, '')
              .trim();
            if (clean) pendingDocLines.push(clean);
          } else {
            const clean = trimmed.replace(/^\*\s?/, '').trim();
            if (clean) pendingDocLines.push(clean);
          }
          continue;
        }
        if (!trimmed || trimmed.startsWith('//')) {
          continue;
        }
        if (!buffer && pendingDocLines.length > 0) {
          bufferDoc = pendingDocLines.join('\n');
          pendingDocLines = [];
        }
      }

      buffer = buffer ? `${buffer} ${trimmed}` : trimmed;
      for (const ch of trimmed) {
        if (ch === '{' || ch === '(' || ch === '[') depth += 1;
        else if (ch === '}' || ch === ')' || ch === ']') depth = Math.max(0, depth - 1);
      }

      if (depth === 0 && buffer) {
        entries.push({ text: buffer.replace(/[;,]\s*$/, '').trim(), doc: bufferDoc });
        buffer = '';
        bufferDoc = undefined;
      }
    }
    if (buffer) {
      entries.push({ text: buffer.replace(/[;,]\s*$/, '').trim(), doc: bufferDoc });
    }
  }

  for (const entry of entries) {
    const cleaned = entry.text.replace(/^readonly\s+/, '').trim();
    if (!cleaned || cleaned.startsWith('[')) continue;

    const methodMatch =
      /^([A-Za-z_$][A-Za-z0-9_$]*)(\?)?\s*(?:<[^>]*>)?\s*\(([^)]*)\)\s*(?::\s*([\s\S]+))?$/.exec(
        cleaned,
      );
    if (methodMatch?.[1]) {
      const name = methodMatch[1];
      if (seen.has(name)) continue;
      seen.add(name);
      const ret = methodMatch[4]?.trim() || 'void';
      members.push({
        name,
        optional: Boolean(methodMatch[2]),
        kind: 'method',
        typeText: ret,
        documentation: entry.doc,
        ownerName,
        ownerFilePath,
        ownerText,
      });
      continue;
    }

    const propMatch = /^([A-Za-z_$][A-Za-z0-9_$]*)(\?)?\s*:\s*([\s\S]+)$/.exec(cleaned);
    if (propMatch?.[1] && propMatch[3]) {
      const name = propMatch[1];
      if (seen.has(name)) continue;
      seen.add(name);
      const typeText = propMatch[3].trim().replace(/\s+/g, ' ');
      members.push({
        name,
        optional: Boolean(propMatch[2]),
        kind: 'property',
        typeText,
        documentation: entry.doc,
        ownerName,
        ownerFilePath,
        ownerText,
      });
    }
  }

  return members;
}

export function parseObjectLiteralMembers(
  literalBody: string,
  ownerFilePath: string,
  ownerText: string,
): ParsedTypeMember[] {
  const members: ParsedTypeMember[] = [];
  const seen = new Set<string>();
  for (const part of splitTopLevel(literalBody, ',')) {
    const trimmed = part.trim();
    if (!trimmed || trimmed.startsWith('...')) continue;
    const colonIdx = trimmed.indexOf(':');
    if (colonIdx > 0) {
      const rawKey = trimmed.slice(0, colonIdx).trim();
      const val = trimmed.slice(colonIdx + 1).trim();
      if (/^[A-Za-z_$][A-Za-z0-9_$]*$/.test(rawKey) && !seen.has(rawKey)) {
        seen.add(rawKey);
        const typeText = val.startsWith('{')
          ? val
          : val.startsWith('[')
            ? 'unknown[]'
            : val.startsWith('"') || val.startsWith("'") || val.startsWith('`')
              ? 'string'
              : /^\d/.test(val)
                ? 'number'
                : val === 'true' || val === 'false'
                  ? 'boolean'
                  : 'unknown';
        members.push({
          name: rawKey,
          optional: false,
          kind: 'property',
          typeText,
          ownerName: 'object',
          ownerFilePath,
          ownerText,
        });
      }
    } else if (/^[A-Za-z_$][A-Za-z0-9_$]*$/.test(trimmed) && !seen.has(trimmed)) {
      seen.add(trimmed);
      members.push({
        name: trimmed,
        optional: false,
        kind: 'property',
        typeText: 'unknown',
        ownerName: 'object',
        ownerFilePath,
        ownerText,
      });
    }
  }
  return members;
}

export async function readModuleFile(
  fromFilePath: string,
  specifier: string,
  readFile: FileTextReader,
): Promise<{ readonly path: string; readonly text: string } | null> {
  const candidates = resolveRelativeModuleCandidates(fromFilePath, specifier);
  for (const candidate of candidates) {
    const content = await readFile(candidate);
    if (content !== null) {
      return { path: candidate, text: content };
    }
  }
  return null;
}

export function findLocalTypeDeclaration(
  text: string,
  typeName: string,
): 'interface' | 'type' | 'class' | null {
  const esc = escapeRegExp(typeName);
  if (new RegExp(`\\binterface\\s+${esc}\\b`).test(text)) return 'interface';
  if (new RegExp(`\\btype\\s+${esc}\\s*(?:<[^>]*>)?\\s*=`).test(text)) return 'type';
  if (new RegExp(`\\bclass\\s+${esc}\\b`).test(text)) return 'class';
  return null;
}

export function findLocalValueDeclaration(text: string, symbolName: string): boolean {
  const esc = escapeRegExp(symbolName);
  return new RegExp(
    `(?:^|\\n)\\s*(?:export\\s+)?(?:declare\\s+)?(?:(?:async\\s+)?function\\*?\\s+${esc}\\b|(?:const|let|var)\\s+${esc}\\b)`,
  ).test(text);
}

export async function locateSymbolModule(
  symbolName: string,
  fromFilePath: string,
  fromText: string,
  wantKind: 'type' | 'value',
  readFile?: FileTextReader,
  depth = 0,
): Promise<LocatedDeclaration | null> {
  if (depth > MAX_TYPE_DEPTH) return null;

  if (wantKind === 'type') {
    const localKind = findLocalTypeDeclaration(fromText, symbolName);
    if (localKind) {
      return { filePath: fromFilePath, text: fromText, kind: localKind };
    }
  } else if (findLocalValueDeclaration(fromText, symbolName)) {
    return { filePath: fromFilePath, text: fromText, kind: 'value' };
  }

  if (!readFile || !fromFilePath) return null;
  const lines = fromText.split('\n');
  const imports = parseFileImports(lines);
  const binding = imports.find((imp) => imp.localName === symbolName);
  if (binding) {
    const loaded = await readModuleFile(fromFilePath, binding.moduleSpecifier, readFile);
    if (loaded) {
      const targetName =
        binding.importedName === 'default' || binding.importedName === '*'
          ? symbolName
          : binding.importedName;
      return locateSymbolInExportedModule(
        targetName,
        loaded.path,
        loaded.text,
        wantKind,
        readFile,
        depth + 1,
      );
    }
  }
  return null;
}

export async function locateSymbolInExportedModule(
  exportName: string,
  filePath: string,
  text: string,
  wantKind: 'type' | 'value',
  readFile: FileTextReader,
  depth: number,
): Promise<LocatedDeclaration | null> {
  if (depth > MAX_TYPE_DEPTH) return null;
  if (wantKind === 'type') {
    const localKind = findLocalTypeDeclaration(text, exportName);
    if (localKind) return { filePath, text, kind: localKind };
  } else if (findLocalValueDeclaration(text, exportName)) {
    return { filePath, text, kind: 'value' };
  }

  // Follow named re-exports: `export { Foo, Bar as Baz } from './mod'`
  const reExportNamed = /export\s+(?:type\s+)?\{([^}]+)\}\s+from\s+['"]([^'"]+)['"]/g;
  let nm = reExportNamed.exec(text);
  while (nm) {
    const list = nm[1] ?? '';
    const spec = nm[2] ?? '';
    for (const part of list.split(',')) {
      const trimmed = part.trim().replace(/^type\s+/, '');
      const asMatch = /^([A-Za-z_$][A-Za-z0-9_$]*)\s+as\s+([A-Za-z_$][A-Za-z0-9_$]*)$/.exec(
        trimmed,
      );
      const orig = asMatch?.[1] ?? trimmed;
      const exported = asMatch?.[2] ?? trimmed;
      if (exported === exportName) {
        const loaded = await readModuleFile(filePath, spec, readFile);
        if (loaded) {
          const found = await locateSymbolInExportedModule(
            orig,
            loaded.path,
            loaded.text,
            wantKind,
            readFile,
            depth + 1,
          );
          if (found) return found;
        }
      }
    }
    nm = reExportNamed.exec(text);
  }

  // Follow wildcard re-exports: `export * from './mod'`
  const reExportStar = /export\s+\*\s+from\s+['"]([^'"]+)['"]/g;
  let sm = reExportStar.exec(text);
  while (sm) {
    const spec = sm[1] ?? '';
    const loaded = await readModuleFile(filePath, spec, readFile);
    if (loaded) {
      const found = await locateSymbolInExportedModule(
        exportName,
        loaded.path,
        loaded.text,
        wantKind,
        readFile,
        depth + 1,
      );
      if (found) return found;
    }
    sm = reExportStar.exec(text);
  }

  return null;
}

export async function extractTypeMembers(
  spec: ResolvedTypeSpec,
  readFile?: FileTextReader,
  depth = 0,
): Promise<readonly ParsedTypeMember[]> {
  if (depth > MAX_TYPE_DEPTH) return [];

  if (spec.kind === 'inline') {
    const trimmed = spec.body.trim();
    const looksLikeType =
      /[A-Za-z_$]\s*\??\s*:\s*(?:string|number|boolean|unknown|any|void|readonly\b|[A-Z]|['"`{])/.test(
        trimmed,
      );
    return looksLikeType
      ? parseObjectTypeBodyMembers(spec.body, 'object', spec.filePath, spec.text)
      : parseObjectLiteralMembers(spec.body, spec.filePath, spec.text);
  }

  if (spec.kind === 'array') {
    return [
      {
        name: 'length',
        optional: false,
        kind: 'property',
        typeText: 'number',
        ownerName: 'Array',
        ownerFilePath: '',
        ownerText: '',
      },
    ];
  }

  if (spec.kind === 'map') {
    return [
      {
        name: 'size',
        optional: false,
        kind: 'property',
        typeText: 'number',
        ownerName: 'Map',
        ownerFilePath: '',
        ownerText: '',
      },
      {
        name: 'get',
        optional: false,
        kind: 'method',
        typeText: 'unknown',
        ownerName: 'Map',
        ownerFilePath: '',
        ownerText: '',
      },
      {
        name: 'has',
        optional: false,
        kind: 'method',
        typeText: 'boolean',
        ownerName: 'Map',
        ownerFilePath: '',
        ownerText: '',
      },
    ];
  }

  const located = await locateSymbolModule(
    spec.name,
    spec.filePath,
    spec.text,
    'type',
    readFile,
    depth,
  );
  if (!located) return [];

  const esc = escapeRegExp(spec.name);
  const { filePath, text } = located;

  if (located.kind === 'interface') {
    const ifaceRe = new RegExp(
      `\\binterface\\s+${esc}\\b(?:\\s*<[^>]*>)?(?:\\s+extends\\s+([^{]+))?\\s*\\{`,
    );
    const m = ifaceRe.exec(text);
    if (!m) return [];
    const braceIdx = m.index + m[0].length - 1;
    const body = extractBalanced(text, braceIdx, '{', '}');
    if (!body) return [];
    const ownMembers = parseObjectTypeBodyMembers(body.content, spec.name, filePath, text);
    const extendsClause = m[1]?.trim();
    if (!extendsClause) return ownMembers;

    const merged = [...ownMembers];
    const seen = new Set(ownMembers.map((it) => it.name));
    for (const parentRaw of splitTopLevel(extendsClause, ',')) {
      const parentSpec = parseTypeString(parentRaw, filePath, text, depth + 1);
      if (!parentSpec) continue;
      const parentMembers = await extractTypeMembers(parentSpec, readFile, depth + 1);
      for (const pm of parentMembers) {
        if (!seen.has(pm.name)) {
          seen.add(pm.name);
          merged.push(pm);
        }
      }
    }
    return merged;
  }

  if (located.kind === 'type') {
    const typeRe = new RegExp(`\\btype\\s+${esc}\\s*(?:<[^>]*>)?\\s*=\\s*`);
    const m = typeRe.exec(text);
    if (!m) return [];
    const rhsStart = m.index + m[0].length;
    const rest = text.slice(rhsStart);
    if (rest.startsWith('{')) {
      const body = extractBalanced(rest, 0, '{', '}');
      if (body) {
        return parseObjectTypeBodyMembers(body.content, spec.name, filePath, text);
      }
    }
    const lineEnd = rest.indexOf(';');
    const aliasRhs = (lineEnd >= 0 ? rest.slice(0, lineEnd) : (rest.split('\n')[0] ?? '')).trim();
    const aliasSpec = parseTypeString(aliasRhs, filePath, text, depth + 1);
    return aliasSpec ? extractTypeMembers(aliasSpec, readFile, depth + 1) : [];
  }

  // Class declaration
  const lines = text.split('\n');
  const classRe = new RegExp(`\\bclass\\s+${esc}\\b`);
  const startIdx = lines.findIndex((l) => classRe.test(l));
  if (startIdx < 0) return [];
  const endLine = findBlockEndLine(lines, startIdx);
  const classMembers = parseClassMembers(lines, startIdx + 1, endLine);
  const result: ParsedTypeMember[] = [];
  for (const cm of classMembers) {
    if (/\bprivate\b/.test(cm.signature)) continue;
    const isMethod = new RegExp(`\\b${escapeRegExp(cm.name)}\\s*(?:<[^>]*>)?\\s*\\(`).test(
      cm.signature,
    );
    const typeText = extractMemberTypeFromSignature(cm);
    result.push({
      name: cm.name,
      optional: /\?\s*:/.test(cm.signature),
      kind: isMethod ? 'method' : 'property',
      typeText,
      documentation: cm.documentation,
      ownerName: spec.name,
      ownerFilePath: filePath,
      ownerText: text,
    });
  }
  return result;
}

export function extractMemberTypeFromSignature(member: ParsedClassMember): string {
  const sig = member.signature;
  const esc = escapeRegExp(member.name);
  const methodRet = new RegExp(`\\b${esc}\\s*(?:<[^>]*>)?\\s*\\([^)]*\\)\\s*:\\s*([^={;]+)`).exec(
    sig,
  );
  if (methodRet?.[1]) return methodRet[1].trim();
  const fieldType = new RegExp(`\\b${esc}\\s*[?!]?\\s*:\\s*([^=;]+)`).exec(sig);
  if (fieldType?.[1]) return fieldType[1].trim();
  return member.inferredType ?? 'unknown';
}

export function extractValueDeclInfo(
  text: string,
  symbolName: string,
): { readonly explicitType?: string; readonly rhs?: string } | null {
  const esc = escapeRegExp(symbolName);
  const lines = text.split('\n');

  // Function declaration: `export function foo(...): RetType { ... }`
  const fnRe = new RegExp(
    `^\\s*(?:export\\s+)?(?:declare\\s+)?(?:async\\s+)?function\\*?\\s+${esc}\\s*(?:<[^>]*>)?\\s*\\([^)]*\\)(?:\\s*:\\s*([^\\{\\n]+))?`,
  );
  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i] ?? '';
    const fm = fnRe.exec(line);
    if (fm) {
      if (fm[1]?.trim()) {
        return { explicitType: fm[1].trim() };
      }
      const endLine = findBlockEndLine(lines, i);
      const body = lines.slice(i, Math.min(lines.length, endLine)).join('\n');
      const retMatch = /\breturn\s+([^;\n]+)/.exec(body);
      return { rhs: retMatch?.[1]?.trim() };
    }
  }

  // Variable / arrow function declaration: `export const entryById = (id: string) => ENTRY_MAP.get(id);`
  const varRe = new RegExp(
    `^\\s*(?:export\\s+)?(?:declare\\s+)?(?:const|let|var)\\s+${esc}\\s*(?::\\s*([^=\\n]+?))?\\s*=\\s*(.+)$`,
  );
  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i] ?? '';
    const vm = varRe.exec(line);
    if (vm) {
      const explicitType = vm[1]?.trim();
      let rhs = (vm[2] ?? '').trim();
      // Gather multi-line expression up to semicolon or balanced closing delimiter
      if (rhs.endsWith('=>') || rhs.endsWith('(') || rhs.endsWith('[') || rhs.endsWith('{')) {
        rhs = lines
          .slice(i, Math.min(lines.length, i + 12))
          .join('\n')
          .slice(line.indexOf('=') + 1)
          .trim();
      }
      rhs = rhs.replace(/;\s*$/, '').trim();
      return { explicitType, rhs };
    }
  }

  return null;
}

export function extractArrowBody(
  expr: string,
): { readonly retType?: string; readonly body: string } | null {
  const arrowMatch =
    /^(?:async\s+)?(?:\([^)]*\)|[A-Za-z_$][A-Za-z0-9_$]*)\s*(?::\s*([^=>{]+))?=>\s*([\s\S]+)$/.exec(
      expr.trim(),
    );
  if (!arrowMatch?.[2]) return null;
  const retType = arrowMatch[1]?.trim();
  const bodyRaw = arrowMatch[2].trim();
  if (bodyRaw.startsWith('{')) {
    const balanced = extractBalanced(bodyRaw, 0, '{', '}');
    const retMatch = balanced ? /\breturn\s+([^;\n]+)/.exec(balanced.content) : null;
    return { retType, body: retMatch?.[1]?.trim() ?? '' };
  }
  return { retType, body: stripOuterParens(bodyRaw) };
}
