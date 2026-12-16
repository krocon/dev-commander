import {
  AngularEmbeddedRegion,
  detectAngularEmbeddedRegionsInMemory,
} from './angular-template-highlight.helper';
import { EditorPosition } from './editor-backend.models';

export interface ParsedImportBinding {
  readonly localName: string;
  readonly importedName: string;
  readonly moduleSpecifier: string;
  readonly line: number;
  readonly column: number;
  readonly stmtStartLine: number;
  readonly stmtEndLine: number;
}

export interface ParsedClassMember {
  readonly name: string;
  readonly line: number;
  readonly column: number;
  readonly signature: string;
  readonly documentation?: string;
  readonly aliasTarget?: string;
  readonly inferredType?: string;
}

export interface SymbolContext {
  readonly symbol: string;
  readonly startCol: number;
  readonly receiverChain: readonly string[];
  readonly isPipeUsage: boolean;
  readonly isTagName: boolean;
  readonly tagName: string | null;
}

export interface AngularComponentContext {
  readonly templateRegion: AngularEmbeddedRegion;
  readonly classStartLine: number;
  readonly classEndLine: number;
  readonly importedIdentifiers: readonly string[];
}

export function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

export function normalizePosixPath(path: string): string {
  const replaced = path.replace(/\\/g, '/');
  const driveMatch = /^([A-Za-z]:)(\/.*)$/.exec(replaced);
  const prefix = driveMatch ? driveMatch[1]! : replaced.startsWith('/') ? '/' : '';
  const body = driveMatch ? driveMatch[2]! : replaced;
  const parts: string[] = [];
  for (const seg of body.split('/')) {
    if (!seg || seg === '.') continue;
    if (seg === '..') {
      if (parts.length > 0 && parts[parts.length - 1] !== '..') {
        parts.pop();
      } else if (!prefix) {
        parts.push('..');
      }
    } else {
      parts.push(seg);
    }
  }
  if (prefix === '/') return `/${parts.join('/')}`;
  if (prefix) return `${prefix}/${parts.join('/')}`;
  return parts.join('/');
}

export function dirnameOf(filePath: string): string {
  const norm = filePath.replace(/\\/g, '/');
  const idx = norm.lastIndexOf('/');
  return idx >= 0 ? norm.slice(0, idx) : '';
}

export function basenameOf(filePath: string): string {
  const norm = filePath.replace(/\\/g, '/');
  const idx = norm.lastIndexOf('/');
  return idx >= 0 ? norm.slice(idx + 1) : norm;
}

export function resolveRelativeModuleCandidates(
  fromFilePath: string,
  specifier: string,
): readonly string[] {
  if (!fromFilePath || (!specifier.startsWith('./') && !specifier.startsWith('../'))) {
    return [];
  }
  const dir = dirnameOf(fromFilePath);
  const joined = dir ? `${dir}/${specifier}` : specifier;
  const base = normalizePosixPath(joined);
  const candidates: string[] = [];
  const add = (p: string): void => {
    if (!candidates.includes(p)) candidates.push(p);
  };

  if (/\.(?:js|mjs|cjs|jsx)$/i.test(base)) {
    const stem = base.replace(/\.(?:js|mjs|cjs|jsx)$/i, '');
    add(`${stem}.ts`);
    add(`${stem}.tsx`);
    add(`${stem}.mts`);
    add(base);
    return candidates;
  }
  if (/\.(?:ts|tsx|mts|cts|json)$/i.test(base)) {
    add(base);
    return candidates;
  }
  add(`${base}.ts`);
  add(`${base}.tsx`);
  add(`${base}.mts`);
  add(`${base}.js`);
  add(`${base}.jsx`);
  add(`${base}.mjs`);
  add(`${base}/index.ts`);
  add(`${base}/index.tsx`);
  add(`${base}/index.js`);
  return candidates;
}

export function buildSnippet(
  lines: readonly string[],
  line1: number,
): readonly { readonly lineNumber: number; readonly text: string }[] {
  const idx = Math.max(0, Math.min(lines.length - 1, line1 - 1));
  const from = Math.max(0, idx - 2);
  const to = Math.min(lines.length, idx + 4);
  const snippet: { lineNumber: number; text: string }[] = [];
  for (let k = from; k < to; k += 1) {
    snippet.push({ lineNumber: k + 1, text: lines[k] ?? '' });
  }
  return snippet;
}

export function extractLeadingDocComment(
  lines: readonly string[],
  line1: number,
): string | undefined {
  let idx = line1 - 2;
  while (idx >= 0 && (lines[idx]?.trim() === '' || lines[idx]?.trim().startsWith('@'))) {
    idx -= 1;
  }
  if (idx < 0) return undefined;
  const trimmed = (lines[idx] ?? '').trim();
  if (trimmed.startsWith('//')) {
    const commentLines: string[] = [];
    while (idx >= 0 && (lines[idx] ?? '').trim().startsWith('//')) {
      commentLines.unshift((lines[idx] ?? '').trim().replace(/^\/\/\s?/, ''));
      idx -= 1;
    }
    return commentLines.join('\n').trim() || undefined;
  }
  if (trimmed.endsWith('*/')) {
    const commentLines: string[] = [];
    while (idx >= 0) {
      const cur = (lines[idx] ?? '').trim();
      commentLines.unshift(cur);
      if (cur.startsWith('/*')) break;
      idx -= 1;
    }
    const cleaned = commentLines
      .map((l) =>
        l
          .replace(/^\/\*\*?/, '')
          .replace(/\*\/$/, '')
          .replace(/^\s*\*\s?/, '')
          .trim(),
      )
      .filter((l) => l.length > 0)
      .join('\n')
      .trim();
    return cleaned || undefined;
  }
  return undefined;
}

export function extractSymbolContext(
  lines: readonly string[],
  pos: EditorPosition,
): SymbolContext | null {
  const line = lines[pos.line - 1] ?? '';
  const chars = Array.from(line);
  if (chars.length === 0) return null;

  let idx = Math.max(0, Math.min(pos.column - 1, chars.length - 1));
  const isWord = (c: string | undefined): boolean => Boolean(c && /^[A-Za-z0-9_$]$/.test(c));
  const isTagChar = (c: string | undefined): boolean => Boolean(c && /^[A-Za-z0-9_-]$/.test(c));

  if (!isWord(chars[idx]) && idx > 0 && isWord(chars[idx - 1])) {
    idx -= 1;
  }

  let tagStart = idx;
  let tagEnd = idx;
  while (tagStart > 0 && isTagChar(chars[tagStart - 1])) tagStart -= 1;
  while (tagEnd < chars.length && isTagChar(chars[tagEnd])) tagEnd += 1;
  const beforeTag = tagStart > 0 ? chars[tagStart - 1] : '';
  const beforeTag2 = tagStart > 1 ? `${chars[tagStart - 2]}${beforeTag}` : '';
  const isTagName =
    tagEnd > tagStart &&
    (beforeTag === '<' || beforeTag2 === '</') &&
    chars.slice(tagStart, tagEnd).includes('-');
  const tagName = isTagName ? chars.slice(tagStart, tagEnd).join('') : null;

  let start = idx;
  let end = idx;
  while (start > 0 && isWord(chars[start - 1])) start -= 1;
  while (end < chars.length && isWord(chars[end])) end += 1;
  const symbol = chars.slice(start, end).join('');
  if (!symbol && !tagName) return null;

  const receiverChain: string[] = [];
  let scan = start;
  while (scan > 0) {
    let k = scan - 1;
    while (k >= 0 && /\s/.test(chars[k] ?? '')) k -= 1;
    if (k >= 0 && chars[k] === '.') {
      k -= 1;
      if (k >= 0 && chars[k] === '?') k -= 1;
      while (k >= 0 && /\s/.test(chars[k] ?? '')) k -= 1;
      if (k >= 1 && chars[k] === ')' && chars[k - 1] === '(') {
        k -= 2;
      }
      const rEnd = k + 1;
      while (k >= 0 && isWord(chars[k])) k -= 1;
      const rStart = k + 1;
      if (rEnd > rStart) {
        receiverChain.unshift(chars.slice(rStart, rEnd).join(''));
        scan = rStart;
        continue;
      }
    }
    break;
  }

  let p = start - 1;
  while (p >= 0 && /\s/.test(chars[p] ?? '')) p -= 1;
  const isPipeUsage =
    p >= 0 && chars[p] === '|' && (p === 0 || chars[p - 1] !== '|') && chars[p + 1] !== '|';

  return {
    symbol: symbol || (tagName ?? ''),
    startCol: (symbol ? start : tagStart) + 1,
    receiverChain,
    isPipeUsage,
    isTagName,
    tagName,
  };
}

export function parseFileImports(lines: readonly string[]): readonly ParsedImportBinding[] {
  const bindings: ParsedImportBinding[] = [];
  const total = lines.length;
  let i = 0;

  while (i < total) {
    const trimmed = (lines[i] ?? '').trim();
    if (!trimmed.startsWith('import ') && !trimmed.startsWith('import{')) {
      i += 1;
      continue;
    }
    const stmtStart = i;
    let stmtEnd = i;
    let combined = lines[i] ?? '';
    while (
      stmtEnd + 1 < total &&
      !/\bfrom\s+['"][^'"]+['"]/.test(combined) &&
      !combined.includes(';')
    ) {
      stmtEnd += 1;
      combined += `\n${lines[stmtEnd] ?? ''}`;
      if (stmtEnd - stmtStart > 30) break;
    }
    const fromMatch = /\bfrom\s+['"]([^'"]+)['"]/.exec(combined);
    if (!fromMatch?.[1]) {
      i = stmtEnd + 1;
      continue;
    }
    const moduleSpecifier = fromMatch[1];
    const clause = combined
      .slice(0, fromMatch.index)
      .replace(/^[\s\S]*?\bimport\s+(?:type\s+)?/, '')
      .trim();

    const locateInStmt = (ident: string): { readonly line: number; readonly column: number } => {
      const re = new RegExp(`\\b${escapeRegExp(ident)}\\b`);
      for (let ln = stmtStart; ln <= stmtEnd; ln += 1) {
        const m = re.exec(lines[ln] ?? '');
        if (m) return { line: ln + 1, column: m.index + 1 };
      }
      return { line: stmtStart + 1, column: 1 };
    };

    const braceMatch = /\{([\s\S]*?)\}/.exec(clause);
    if (braceMatch?.[1]) {
      for (const rawPart of braceMatch[1].split(',')) {
        const part = rawPart.replace(/^\s*type\s+/, '').trim();
        if (!part) continue;
        const asMatch = /^([A-Za-z_$][A-Za-z0-9_$]*)\s+as\s+([A-Za-z_$][A-Za-z0-9_$]*)$/.exec(part);
        const importedName = asMatch?.[1] ?? part;
        const localName = asMatch?.[2] ?? part;
        if (!/^[A-Za-z_$][A-Za-z0-9_$]*$/.test(localName)) continue;
        const loc = locateInStmt(localName);
        bindings.push({
          localName,
          importedName,
          moduleSpecifier,
          line: loc.line,
          column: loc.column,
          stmtStartLine: stmtStart + 1,
          stmtEndLine: stmtEnd + 1,
        });
      }
    }

    const nsMatch = /\*\s+as\s+([A-Za-z_$][A-Za-z0-9_$]*)/.exec(clause);
    if (nsMatch?.[1]) {
      const localName = nsMatch[1];
      const loc = locateInStmt(localName);
      bindings.push({
        localName,
        importedName: '*',
        moduleSpecifier,
        line: loc.line,
        column: loc.column,
        stmtStartLine: stmtStart + 1,
        stmtEndLine: stmtEnd + 1,
      });
    }

    const beforeSpecial = clause.split(/[{*]/)[0]?.replace(/,\s*$/, '').trim() ?? '';
    if (beforeSpecial && /^[A-Za-z_$][A-Za-z0-9_$]*$/.test(beforeSpecial)) {
      const loc = locateInStmt(beforeSpecial);
      bindings.push({
        localName: beforeSpecial,
        importedName: 'default',
        moduleSpecifier,
        line: loc.line,
        column: loc.column,
        stmtStartLine: stmtStart + 1,
        stmtEndLine: stmtEnd + 1,
      });
    }

    i = stmtEnd + 1;
  }

  return bindings;
}

export function findBlockEndLine(lines: readonly string[], openLineIdx: number): number {
  let depth = 0;
  let seenOpen = false;
  let inBlockComment = false;
  let inTemplateString = false;

  for (let r = openLineIdx; r < lines.length; r += 1) {
    const line = lines[r] ?? '';
    let inQuote: string | null = null;
    for (let i = 0; i < line.length; i += 1) {
      const ch = line[i] ?? '';
      const next = line[i + 1] ?? '';
      if (inBlockComment) {
        if (ch === '*' && next === '/') {
          inBlockComment = false;
          i += 1;
        }
        continue;
      }
      if (inTemplateString) {
        if (ch === '\\') {
          i += 1;
          continue;
        }
        if (ch === '`') inTemplateString = false;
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
      if (ch === '/' && next === '/') break;
      if (ch === '/' && next === '*') {
        inBlockComment = true;
        i += 1;
        continue;
      }
      if (ch === '`') {
        inTemplateString = true;
        continue;
      }
      if (ch === '"' || ch === "'") {
        inQuote = ch;
        continue;
      }
      if (ch === '{') {
        depth += 1;
        seenOpen = true;
      } else if (ch === '}') {
        depth -= 1;
        if (seenOpen && depth <= 0) {
          return r + 1;
        }
      }
    }
  }
  return lines.length;
}

export function findEnclosingAngularComponent(
  lines: readonly string[],
  pos: EditorPosition,
): AngularComponentContext | null {
  const regions = detectAngularEmbeddedRegionsInMemory(lines, 'typeScript');
  const row0 = pos.line - 1;
  const col0 = pos.column - 1;
  const templateRegion = regions.find(
    (r) =>
      r.kind === 'angularTemplate' &&
      row0 >= r.contentStartRow &&
      row0 <= r.contentEndRow &&
      (row0 > r.contentStartRow || col0 >= r.contentStartCol) &&
      (row0 < r.contentEndRow || col0 <= r.contentEndCol),
  );
  if (!templateRegion) return null;

  let decStartRow = templateRegion.startRow;
  while (decStartRow > 0 && !(lines[decStartRow] ?? '').includes('@Component')) {
    decStartRow -= 1;
  }
  const decoratorBlock = lines.slice(decStartRow, templateRegion.endRow + 4).join('\n');
  const importsMatch = /\bimports\s*:\s*\[([\s\S]*?)\]/.exec(decoratorBlock);
  const importedIdentifiers = importsMatch?.[1]
    ? importsMatch[1]
        .split(',')
        .map((s) => s.trim())
        .filter((s) => /^[A-Za-z_$][A-Za-z0-9_$]*$/.test(s))
    : [];

  let classStartIdx = -1;
  const searchLimit = Math.min(lines.length, templateRegion.endRow + 30);
  for (let r = templateRegion.endRow; r < searchLimit; r += 1) {
    if (/\bclass\s+[A-Za-z_$][A-Za-z0-9_$]*/.test(lines[r] ?? '')) {
      classStartIdx = r;
      break;
    }
  }
  if (classStartIdx < 0) return null;
  const classEndLine = findBlockEndLine(lines, classStartIdx);
  return {
    templateRegion,
    classStartLine: classStartIdx + 1,
    classEndLine,
    importedIdentifiers,
  };
}

function inferTypeFromFieldRhs(rhs: string, explicitType?: string): string | undefined {
  if (explicitType) {
    const cleaned = explicitType.trim().replace(/[<>[\]|&\s].*$/, '');
    if (/^[A-Z][A-Za-z0-9_$]*$/.test(cleaned)) return cleaned;
  }
  const injectMatch = /\binject\s*\(\s*([A-Z][A-Za-z0-9_$]*)/.exec(rhs);
  if (injectMatch?.[1]) return injectMatch[1];
  const newMatch = /\bnew\s+([A-Z][A-Za-z0-9_$]*)/.exec(rhs);
  if (newMatch?.[1]) return newMatch[1];
  return undefined;
}

export function parseClassMembers(
  lines: readonly string[],
  classStartLine: number,
  classEndLine: number,
): readonly ParsedClassMember[] {
  const members: ParsedClassMember[] = [];
  let depth = 0;
  let seenClassOpen = false;
  let inBlockComment = false;
  let inTemplateString = false;

  for (let line1 = classStartLine; line1 <= Math.min(lines.length, classEndLine); line1 += 1) {
    const raw = lines[line1 - 1] ?? '';
    const depthAtLineStart = depth;
    const startedInTemplate = inTemplateString;

    let inQuote: string | null = null;
    for (let i = 0; i < raw.length; i += 1) {
      const ch = raw[i] ?? '';
      const next = raw[i + 1] ?? '';
      if (inBlockComment) {
        if (ch === '*' && next === '/') {
          inBlockComment = false;
          i += 1;
        }
        continue;
      }
      if (inTemplateString) {
        if (ch === '\\') {
          i += 1;
          continue;
        }
        if (ch === '`') inTemplateString = false;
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
      if (ch === '/' && next === '/') break;
      if (ch === '/' && next === '*') {
        inBlockComment = true;
        i += 1;
        continue;
      }
      if (ch === '`') {
        inTemplateString = true;
        continue;
      }
      if (ch === '"' || ch === "'") {
        inQuote = ch;
        continue;
      }
      if (ch === '{') {
        depth += 1;
        seenClassOpen = true;
      } else if (ch === '}') {
        depth = Math.max(0, depth - 1);
      }
    }

    if (!seenClassOpen || depthAtLineStart !== 1 || startedInTemplate) continue;
    const trimmed = raw.trim();
    if (
      !trimmed ||
      trimmed.startsWith('//') ||
      trimmed.startsWith('/*') ||
      trimmed.startsWith('*') ||
      trimmed.startsWith('}') ||
      trimmed.startsWith('@')
    ) {
      continue;
    }

    if (/^constructor\s*\(/.test(trimmed)) {
      const paramBlock = trimmed.slice(trimmed.indexOf('(') + 1);
      const paramRe =
        /\b(?:public|private|protected|readonly)\s+(?:readonly\s+)?([A-Za-z_$][A-Za-z0-9_$]*)\s*(?::\s*([A-Za-z_$][A-Za-z0-9_$<>[\]]*))?/g;
      let pm = paramRe.exec(paramBlock);
      while (pm) {
        const name = pm[1] ?? '';
        const col = raw.indexOf(name) + 1;
        members.push({
          name,
          line: line1,
          column: Math.max(1, col),
          signature: trimmed,
          inferredType: inferTypeFromFieldRhs('', pm[2]),
        });
        pm = paramRe.exec(paramBlock);
      }
      continue;
    }

    const methodMatch =
      /^(?:(?:public|private|protected|static|override|abstract|async|get|set)\s+)*([A-Za-z_$][A-Za-z0-9_$]*)\s*(?:<[^>]*>)?\s*\(/.exec(
        trimmed,
      );
    if (
      methodMatch?.[1] &&
      !['if', 'for', 'while', 'switch', 'catch', 'return'].includes(methodMatch[1])
    ) {
      const name = methodMatch[1];
      const nameIdx = raw.indexOf(name);
      members.push({
        name,
        line: line1,
        column: nameIdx >= 0 ? nameIdx + 1 : 1,
        signature: trimmed.replace(/\s*\{\s*$/, ''),
        documentation: extractLeadingDocComment(lines, line1),
      });
      continue;
    }

    const fieldMatch =
      /^(?:(?:public|private|protected|static|override|readonly|declare)\s+)*([A-Za-z_$][A-Za-z0-9_$]*)\s*[?!]?\s*(?::\s*([^=;\n]+?))?\s*(?:=\s*(.+?))?;?$/.exec(
        trimmed,
      );
    if (fieldMatch?.[1]) {
      const name = fieldMatch[1];
      const explicitType = fieldMatch[2]?.trim();
      const rhs = fieldMatch[3]?.trim().replace(/;$/, '').trim() ?? '';
      const aliasTarget = /^[A-Za-z_$][A-Za-z0-9_$]*$/.test(rhs) ? rhs : undefined;
      const nameIdx = raw.indexOf(name);
      members.push({
        name,
        line: line1,
        column: nameIdx >= 0 ? nameIdx + 1 : 1,
        signature: trimmed,
        documentation: extractLeadingDocComment(lines, line1),
        aliasTarget,
        inferredType: inferTypeFromFieldRhs(rhs, explicitType),
      });
    }
  }

  return members;
}
