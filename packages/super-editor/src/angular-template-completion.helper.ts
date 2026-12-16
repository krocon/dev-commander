import { detectAngularEmbeddedRegionsInMemory } from './angular-template-highlight.helper';
import type { EditorPosition, LanguageId } from './editor-backend.models';
import type { EditorCompletionItem } from './editor-intelligence.models';
import type { FileTextReader } from './symbol-definition.helper';
import {
  AngularComponentContext,
  ParsedClassMember,
  ParsedImportBinding,
  escapeRegExp,
  findBlockEndLine,
  findEnclosingAngularComponent,
  parseClassMembers,
  parseFileImports,
} from './symbol-definition-parser.helper';

import {
  MAX_TYPE_DEPTH,
  ResolvedTypeSpec,
  extractArrowBody,
  extractBalanced,
  extractMemberTypeFromSignature,
  extractTypeMembers,
  extractValueDeclInfo,
  formatTypeSummary,
  locateSymbolModule,
  parseTypeString,
  readModuleFile,
  splitMemberChain,
  splitTopLevel,
  stripOuterParens,
  unwrapIterableType,
} from './angular-template-type-parser.helper';

const BUILTIN_ANGULAR_PIPES: readonly string[] = [
  'async',
  'currency',
  'date',
  'decimal',
  'i18nPlural',
  'i18nSelect',
  'json',
  'keyvalue',
  'lowercase',
  'number',
  'percent',
  'slice',
  'titlecase',
  'uppercase',
];

const FOR_CONTEXT_VARS: readonly { readonly name: string; readonly type: string }[] = [
  { name: '$index', type: 'number' },
  { name: '$count', type: 'number' },
  { name: '$first', type: 'boolean' },
  { name: '$last', type: 'boolean' },
  { name: '$even', type: 'boolean' },
  { name: '$odd', type: 'boolean' },
];

interface TemplateScopeVar {
  readonly name: string;
  readonly kind: 'for' | 'if-as' | 'let' | 'context';
  readonly expr: string;
  readonly line: number;
  readonly explicitType?: string;
}

interface ResolutionContext {
  readonly filePath: string;
  readonly text: string;
  readonly lines: readonly string[];
  readonly imports: readonly ParsedImportBinding[];
  readonly classMembers: readonly ParsedClassMember[];
  readonly templateVars: readonly TemplateScopeVar[];
  readonly readFile?: FileTextReader;
  readonly cursorLine: number;
  readonly visited?: ReadonlySet<string>;
}

/**
 * Returns `true` when `pos` sits inside an Angular inline `@Component({ template: \`...\` })`
 * template or an HTML/Angular template file. Works both on full documents and on viewport-sliced
 * texts (where lines above the viewport are blank).
 */
export function isInsideAngularTemplatePosition(
  text: string,
  language: LanguageId,
  pos: EditorPosition,
): boolean {
  if (language === 'html') {
    return true;
  }
  if (language !== 'typeScript' && language !== 'javaScript') {
    return false;
  }
  const lines = text.split('\n');
  const regions = detectAngularEmbeddedRegionsInMemory(lines, language);
  const row0 = pos.line - 1;
  const col0 = pos.column - 1;
  const insideRegion = regions.some(
    (r) =>
      r.kind === 'angularTemplate' &&
      row0 >= r.contentStartRow &&
      row0 <= r.contentEndRow &&
      (row0 > r.contentStartRow || col0 >= r.contentStartCol) &&
      (row0 < r.contentEndRow || col0 <= r.contentEndCol),
  );
  if (insideRegion) {
    return true;
  }

  // Viewport-sliced fallback: leading lines were padded as empty strings so `template: \``
  // sits above the slice. Detect Angular HTML/control-flow syntax on the active line.
  const line = lines[row0] ?? '';
  const before = line.slice(0, Math.max(0, col0));
  if (
    /\{\{[^}]*$/.test(before) ||
    /<[A-Za-z][\w-]*[^>]*?(?:\[[^\]]+\]|\([^)]+\)|\*[A-Za-z][\w-]*)\s*=\s*["'][^"']*$/.test(
      before,
    ) ||
    /^\s*@(?:if|else\s+if|for|switch|case|defer|let)\b/.test(before)
  ) {
    return true;
  }
  return false;
}

/**
 * Splices non-empty viewport lines from `viewportText` over the corresponding 1-based lines of
 * `diskText` so local fallback analysis sees full imports/class declarations alongside live unsaved
 * edits on the caret line.
 */
export function mergeViewportSliceIntoDocument(viewportText: string, diskText: string): string {
  const vpLines = viewportText.split('\n');
  const diskLines = diskText.split('\n');
  let firstNonEmpty = -1;
  let lastNonEmpty = -1;
  for (let i = 0; i < vpLines.length; i += 1) {
    if ((vpLines[i] ?? '').length > 0) {
      if (firstNonEmpty < 0) firstNonEmpty = i;
      lastNonEmpty = i;
    }
  }
  if (firstNonEmpty < 0) {
    return diskText;
  }
  const merged = diskLines.slice();
  while (merged.length < vpLines.length) {
    merged.push('');
  }
  for (let i = firstNonEmpty; i <= lastNonEmpty; i += 1) {
    merged[i] = vpLines[i] ?? '';
  }
  return merged.join('\n');
}

async function resolveExpressionType(
  rawExpr: string,
  ctx: ResolutionContext,
  depth = 0,
): Promise<ResolvedTypeSpec | null> {
  if (depth > MAX_TYPE_DEPTH) return null;
  let expr = stripOuterParens(rawExpr.trim().replace(/;$/, '').trim());
  if (!expr) return null;
  // Strip trailing non-null assertion `!`
  while (expr.endsWith('!')) {
    expr = stripOuterParens(expr.slice(0, -1));
  }
  if (!expr) return null;

  // Handle ternary `cond ? a : b` by resolving the truthy branch
  const qIdx = expr.indexOf('?');
  if (qIdx > 0 && expr[qIdx + 1] !== '.' && expr[qIdx + 1] !== '?') {
    const colonIdx = expr.lastIndexOf(':');
    if (colonIdx > qIdx) {
      const branchA = await resolveExpressionType(expr.slice(qIdx + 1, colonIdx), ctx, depth + 1);
      if (branchA) return branchA;
      return resolveExpressionType(expr.slice(colonIdx + 1), ctx, depth + 1);
    }
  }

  // Inline object literal `{ id: '1', compatibility: { ... } }`
  if (expr.startsWith('{')) {
    const balanced = extractBalanced(expr, 0, '{', '}');
    if (balanced) {
      return { kind: 'inline', body: balanced.content, filePath: ctx.filePath, text: ctx.text };
    }
  }

  // `new Map<K, V>(...)` or `new Map(arr.map(x => [k, x]))`
  const newMapMatch = /^new\s+Map\s*(?:<([^>]+)>)?\s*\(([\s\S]*)\)$/.exec(expr);
  if (newMapMatch) {
    if (newMapMatch[1]) {
      const args = splitTopLevel(newMapMatch[1], ',');
      if (args[1]) {
        const val = parseTypeString(args[1], ctx.filePath, ctx.text, depth + 1);
        if (val) return { kind: 'map', value: val };
      }
    }
    const argExpr = newMapMatch[2]?.trim() ?? '';
    const mapCall = /^([A-Za-z_$][A-Za-z0-9_$.]*)\s*\.map\s*\(/.exec(argExpr);
    if (mapCall?.[1]) {
      const arrType = await resolveExpressionType(mapCall[1], ctx, depth + 1);
      const elem = unwrapIterableType(arrType);
      if (elem) return { kind: 'map', value: elem };
    }
  }

  // `new ClassName(...)` or `inject(ServiceName)`
  const ctorOrInject = /^(?:new\s+|inject\s*\(\s*)([A-Z][A-Za-z0-9_$]*)/.exec(expr);
  if (ctorOrInject?.[1]) {
    return { kind: 'named', name: ctorOrInject[1], filePath: ctx.filePath, text: ctx.text };
  }

  // Angular signal creators: `computed<T>(...)`, `signal<T>(...)`, `input<T>(...)`, `input.required<T>()`
  const sigCall =
    /^(computed|signal|input(?:\.required)?|model(?:\.required)?)\s*(?:<([^>]+)>)?\s*\(([\s\S]*)\)$/.exec(
      expr,
    );
  if (sigCall?.[1]) {
    if (sigCall[2]) {
      return parseTypeString(sigCall[2], ctx.filePath, ctx.text, depth + 1);
    }
    const argBody = sigCall[3]?.trim() ?? '';
    if (sigCall[1] === 'computed') {
      const arrow = extractArrowBody(argBody);
      if (arrow) {
        if (arrow.retType) {
          const parsed = parseTypeString(arrow.retType, ctx.filePath, ctx.text, depth + 1);
          if (parsed) return parsed;
        }
        if (arrow.body) {
          return resolveExpressionType(arrow.body, ctx, depth + 1);
        }
      }
    } else if (argBody) {
      return resolveExpressionType(argBody, ctx, depth + 1);
    }
  }

  // Member/call chain: `e.comparison`, `entry()`, `ENTRY_MAP.get(id)`, `ENTRIES[i]`, `CATEGORIES.find(...)`
  const segments = splitMemberChain(expr);
  if (segments.length === 0) return null;

  let current = await resolveRootSegmentType(segments[0]!, ctx, depth);
  for (let i = 1; i < segments.length; i += 1) {
    if (!current) return null;
    const seg = segments[i]!.replace(/!$/, '').trim();
    if (!seg) continue;

    // Collection method calls: `.get(...)`, `.find(...)`, `.at(...)`, `.filter(...)`, `.slice(...)`, `.map(fn)`
    const callMatch = /^([A-Za-z_$][A-Za-z0-9_$]*)\s*\(([\s\S]*)\)$/.exec(seg);
    if (callMatch?.[1]) {
      const methodName = callMatch[1];
      const argsRaw = callMatch[2]?.trim() ?? '';
      if (methodName === 'get' && current.kind === 'map') {
        current = current.value;
        continue;
      }
      if ((methodName === 'find' || methodName === 'at') && current.kind === 'array') {
        current = current.element;
        continue;
      }
      if (
        (methodName === 'filter' || methodName === 'slice' || methodName === 'concat') &&
        current.kind === 'array'
      ) {
        continue;
      }
      if (
        methodName === 'map' &&
        current.kind === 'array' &&
        /^[A-Za-z_$][A-Za-z0-9_$]*$/.test(argsRaw)
      ) {
        const mapped = await resolveIdentifierType(argsRaw, true, ctx, depth + 1);
        if (mapped) {
          current = { kind: 'array', element: mapped };
          continue;
        }
      }
    }

    // Strip index access `prop[0]` or call `prop()`
    const indexMatch = /^([A-Za-z_$][A-Za-z0-9_$]*)\s*\[[\s\S]+\]$/.exec(seg);
    const propName = (indexMatch?.[1] ?? callMatch?.[1] ?? seg).replace(/[?!]$/, '');
    const members = await extractTypeMembers(current, ctx.readFile, depth + 1);
    const hit = members.find((m) => m.name === propName);
    if (!hit) return null;
    current = parseTypeString(hit.typeText, hit.ownerFilePath, hit.ownerText, depth + 1);
    if (indexMatch && current) {
      current = unwrapIterableType(current);
    }
  }

  return current;
}

async function resolveRootSegmentType(
  rawSegment: string,
  ctx: ResolutionContext,
  depth: number,
): Promise<ResolvedTypeSpec | null> {
  if (depth > MAX_TYPE_DEPTH) return null;
  const seg = rawSegment.replace(/!$/, '').trim();
  if (!seg || seg === 'this') {
    return null;
  }

  // Array indexing on root: `ENTRIES[this.index() - 1]`
  const indexMatch = /^([A-Za-z_$][A-Za-z0-9_$]*)\s*\[[\s\S]+\]$/.exec(seg);
  if (indexMatch?.[1]) {
    const arrType = await resolveIdentifierType(indexMatch[1], false, ctx, depth);
    return unwrapIterableType(arrType);
  }

  // Call expression on root: `entry()`, `entryById(this.id())`
  const callMatch = /^([A-Za-z_$][A-Za-z0-9_$]*)\s*\([\s\S]*\)$/.exec(seg);
  if (callMatch?.[1]) {
    return resolveIdentifierType(callMatch[1], true, ctx, depth);
  }

  if (/^[A-Za-z_$][A-Za-z0-9_$]*$/.test(seg)) {
    return resolveIdentifierType(seg, false, ctx, depth);
  }
  return null;
}

async function resolveIdentifierType(
  ident: string,
  isCall: boolean,
  ctx: ResolutionContext,
  depth: number,
): Promise<ResolvedTypeSpec | null> {
  if (depth > MAX_TYPE_DEPTH) return null;
  const visitKey = `${ctx.filePath}:${ident}`;
  if (ctx.visited?.has(visitKey)) return null;
  const nextVisited = new Set(ctx.visited);
  nextVisited.add(visitKey);
  const trackedCtx: ResolutionContext = { ...ctx, visited: nextVisited };

  // 1. Enclosing Angular template local variable (`@for`, `@if ...; as`, `@let`)
  const tplVar = trackedCtx.templateVars.find((v) => v.name === ident);
  if (tplVar) {
    if (tplVar.explicitType) {
      return parseTypeString(tplVar.explicitType, trackedCtx.filePath, trackedCtx.text, depth + 1);
    }
    // Avoid infinite recursion if a template var shadows an outer identifier
    const innerCtx: ResolutionContext = {
      ...trackedCtx,
      templateVars: trackedCtx.templateVars.filter((v) => v !== tplVar),
    };
    const exprType = await resolveExpressionType(tplVar.expr, innerCtx, depth + 1);
    return tplVar.kind === 'for' ? unwrapIterableType(exprType) : exprType;
  }

  // 2. Class member of enclosing component / class
  const member = trackedCtx.classMembers.find((m) => m.name === ident);
  if (member) {
    const sig = member.signature;
    const esc = escapeRegExp(ident);
    const explicitField = new RegExp(`\\b${esc}\\s*[?!]?\\s*:\\s*([^=;]+)`).exec(sig);
    if (explicitField?.[1]) {
      const parsed = parseTypeString(
        explicitField[1],
        trackedCtx.filePath,
        trackedCtx.text,
        depth + 1,
      );
      if (parsed) return parsed;
    }
    const explicitMethodRet = new RegExp(
      `\\b${esc}\\s*(?:<[^>]*>)?\\s*\\([^)]*\\)\\s*:\\s*([^={;]+)`,
    ).exec(sig);
    if (explicitMethodRet?.[1]) {
      const parsed = parseTypeString(
        explicitMethodRet[1],
        trackedCtx.filePath,
        trackedCtx.text,
        depth + 1,
      );
      if (parsed) return parsed;
    }
    const eqIdx = sig.indexOf('=');
    if (eqIdx > 0) {
      let rhs = sig
        .slice(eqIdx + 1)
        .replace(/;\s*$/, '')
        .trim();
      // Multi-line member initializer (e.g. `readonly toc = computed(() => { ... });`)
      if (!rhs.endsWith(')') && member.line <= trackedCtx.lines.length) {
        rhs = trackedCtx.lines
          .slice(member.line - 1, Math.min(trackedCtx.lines.length, member.line + 25))
          .join('\n')
          .slice((trackedCtx.lines[member.line - 1] ?? '').indexOf('=') + 1)
          .trim();
        const semiIdx = rhs.indexOf(';\n');
        if (semiIdx > 0) rhs = rhs.slice(0, semiIdx);
      }
      const rhsType = await resolveExpressionType(rhs, trackedCtx, depth + 1);
      if (rhsType) return rhsType;
    }
    if (member.inferredType) {
      return {
        kind: 'named',
        name: member.inferredType,
        filePath: trackedCtx.filePath,
        text: trackedCtx.text,
      };
    }
  }

  // 3. Local variable or function parameter before caret in current file
  const localType = resolveLocalVarOrParamType(
    trackedCtx.lines,
    trackedCtx.cursorLine,
    ident,
    trackedCtx.filePath,
    trackedCtx.text,
    depth,
  );
  if (localType) return localType;

  // 4. Top-level declaration in current file or imported module
  const located = await locateSymbolModule(
    ident,
    trackedCtx.filePath,
    trackedCtx.text,
    'value',
    trackedCtx.readFile,
    depth,
  );
  if (located) {
    const decl = extractValueDeclInfo(located.text, ident);
    if (decl) {
      if (decl.explicitType) {
        const parsed = parseTypeString(
          decl.explicitType,
          located.filePath,
          located.text,
          depth + 1,
        );
        if (parsed) return parsed;
      }
      if (decl.rhs) {
        const modLines = located.text.split('\n');
        const modCtx: ResolutionContext = {
          filePath: located.filePath,
          text: located.text,
          lines: modLines,
          imports: parseFileImports(modLines),
          classMembers: [],
          templateVars: [],
          readFile: trackedCtx.readFile,
          cursorLine: modLines.length,
          visited: nextVisited,
        };
        const arrow = extractArrowBody(decl.rhs);
        if (arrow && (isCall || arrow.body)) {
          if (arrow.retType) {
            const parsed = parseTypeString(
              arrow.retType,
              located.filePath,
              located.text,
              depth + 1,
            );
            if (parsed) return parsed;
          }
          if (arrow.body) {
            return resolveExpressionType(arrow.body, modCtx, depth + 1);
          }
        }
        return resolveExpressionType(decl.rhs, modCtx, depth + 1);
      }
    }
  }

  return null;
}

function resolveLocalVarOrParamType(
  lines: readonly string[],
  cursorLine1: number,
  ident: string,
  filePath: string,
  text: string,
  depth: number,
): ResolvedTypeSpec | null {
  const esc = escapeRegExp(ident);
  const typedVarRe = new RegExp(`\\b(?:const|let|var)\\s+${esc}\\s*:\\s*([^=;\\n]+)`);
  const paramRe = new RegExp(
    `\\b${esc}\\s*\\??\\s*:\\s*([A-Za-z_$][A-Za-z0-9_$<>\\[\\]|\\s]+?)(?:[,)=])`,
  );

  for (let ln = Math.min(cursorLine1, lines.length); ln >= 1; ln -= 1) {
    const line = lines[ln - 1] ?? '';
    const vm = typedVarRe.exec(line);
    if (vm?.[1]) {
      return parseTypeString(vm[1], filePath, text, depth + 1);
    }
    const pm = paramRe.exec(line);
    if (pm?.[1]) {
      return parseTypeString(pm[1], filePath, text, depth + 1);
    }
  }
  return null;
}

function isSelfClosedControlBlock(line: string, matchStart: number): boolean {
  const tail = line.slice(matchStart).replace(/\{\{[\s\S]*?\}\}/g, '');
  let opens = 0;
  let closes = 0;
  for (const ch of tail) {
    if (ch === '{') opens += 1;
    else if (ch === '}') closes += 1;
  }
  return opens > 0 && closes >= opens;
}

/**
 * Collects Angular template variables (`@for`, `@if ...; as`, `@let`) that lexically enclose
 * `cursorLine1`, tracking `{` / `}` block nesting so closed sibling blocks are excluded.
 */
function collectEnclosingTemplateVars(
  lines: readonly string[],
  templateStartRow0: number,
  cursorLine1: number,
): readonly TemplateScopeVar[] {
  const vars: TemplateScopeVar[] = [];
  const seen = new Set<string>();
  let insideForBlock = false;
  let closedBraceBalance = 0;

  for (let ln = cursorLine1; ln >= templateStartRow0 + 1; ln -= 1) {
    const line = lines[ln - 1] ?? '';

    // Check control-flow headers on lines that enclose the caret (not inside already-closed blocks)
    const isEnclosingLine = closedBraceBalance <= 0;
    if (isEnclosingLine) {
      const forHead = /@for\s*\(/.exec(line);
      if (forHead && (ln === cursorLine1 || !isSelfClosedControlBlock(line, forHead.index))) {
        const balanced = extractBalanced(line, forHead.index + forHead[0].length - 1, '(', ')');
        if (balanced) {
          const headerPart = splitTopLevel(balanced.content, ';')[0] ?? '';
          const ofMatch = /^([A-Za-z_$][A-Za-z0-9_$]*)\s+of\s+([\s\S]+)$/.exec(headerPart.trim());
          if (ofMatch?.[1] && ofMatch[2]) {
            insideForBlock = true;
            if (!seen.has(ofMatch[1])) {
              seen.add(ofMatch[1]);
              vars.push({
                name: ofMatch[1],
                kind: 'for',
                expr: ofMatch[2].trim(),
                line: ln,
              });
            }
          }
        }
      }

      const ifHead = /@if\s*\(/.exec(line);
      if (ifHead && (ln === cursorLine1 || !isSelfClosedControlBlock(line, ifHead.index))) {
        const balanced = extractBalanced(line, ifHead.index + ifHead[0].length - 1, '(', ')');
        if (balanced) {
          const parts = splitTopLevel(balanced.content, ';');
          const exprPart = parts[0]?.trim() ?? '';
          const aliasPart = parts[1]?.trim() ?? '';
          const asMatch = /^as\s+([A-Za-z_$][A-Za-z0-9_$]*)$/.exec(aliasPart);
          if (exprPart && asMatch?.[1] && !seen.has(asMatch[1])) {
            seen.add(asMatch[1]);
            vars.push({
              name: asMatch[1],
              kind: 'if-as',
              expr: exprPart,
              line: ln,
            });
          }
        }
      }

      const letMatch = /@let\s+([A-Za-z_$][A-Za-z0-9_$]*)\s*=\s*([^;}\n]+)/.exec(line);
      if (letMatch?.[1] && letMatch[2] && !seen.has(letMatch[1])) {
        seen.add(letMatch[1]);
        vars.push({
          name: letMatch[1],
          kind: 'let',
          expr: letMatch[2].trim(),
          line: ln,
        });
      }
    }

    // Update brace balance scanning upward (ignore interpolation `{{ ... }}` braces)
    const stripped = line.replace(/\{\{[\s\S]*?\}\}/g, '');
    if (ln < cursorLine1) {
      let opens = 0;
      let closes = 0;
      for (const ch of stripped) {
        if (ch === '{') opens += 1;
        else if (ch === '}') closes += 1;
      }
      closedBraceBalance += closes - opens;
      if (closedBraceBalance < 0) {
        closedBraceBalance = 0;
      }
    }
  }

  if (insideForBlock) {
    for (const ctxVar of FOR_CONTEXT_VARS) {
      if (!seen.has(ctxVar.name)) {
        seen.add(ctxVar.name);
        vars.push({
          name: ctxVar.name,
          kind: 'context',
          expr: '',
          line: cursorLine1,
          explicitType: ctxVar.type,
        });
      }
    }
  }

  return vars;
}

function collectSameReceiverPropertyUsages(
  lines: readonly string[],
  receiver: string,
  pos: EditorPosition,
  startLine1: number,
  endLine1: number,
): readonly string[] {
  const esc = escapeRegExp(receiver);
  const accessRe = new RegExp(`(?<![A-Za-z0-9_$.])\\b${esc}\\??\\.([A-Za-z_$][A-Za-z0-9_$]*)`, 'g');
  const found = new Set<string>();
  const curRow = pos.line - 1;
  const curCol0 = pos.column - 1;

  for (let ln = Math.max(1, startLine1); ln <= Math.min(lines.length, endLine1); ln += 1) {
    const line = lines[ln - 1] ?? '';
    accessRe.lastIndex = 0;
    let m = accessRe.exec(line);
    while (m) {
      const prop = m[1] ?? '';
      const propStart = m.index + m[0].length - prop.length;
      const propEnd = m.index + m[0].length;
      const isCaretToken = ln - 1 === curRow && curCol0 >= propStart && curCol0 <= propEnd;
      if (prop && !isCaretToken) {
        found.add(prop);
      }
      m = accessRe.exec(line);
    }
  }
  return Array.from(found);
}

async function resolveImportedPipes(
  angularCtx: AngularComponentContext,
  imports: readonly ParsedImportBinding[],
  filePath: string,
  readFile?: FileTextReader,
): Promise<readonly { readonly name: string; readonly className: string }[]> {
  const pipes: { readonly name: string; readonly className: string }[] = [];
  if (!readFile || !filePath) return pipes;

  for (const ident of angularCtx.importedIdentifiers) {
    const imp = imports.find((b) => b.localName === ident);
    if (!imp) continue;
    const loaded = await readModuleFile(filePath, imp.moduleSpecifier, readFile);
    if (!loaded) continue;
    const pipeMatch = /@Pipe\s*\(\s*\{[\s\S]*?\bname\s*:\s*['"]([^'"]+)['"]/.exec(loaded.text);
    if (pipeMatch?.[1]) {
      pipes.push({ name: pipeMatch[1], className: ident });
    }
  }
  return pipes;
}

function findEnclosingClassMembers(
  lines: readonly string[],
  cursorLine1: number,
): readonly ParsedClassMember[] {
  for (let i = Math.min(cursorLine1 - 1, lines.length - 1); i >= 0; i -= 1) {
    if (/\bclass\s+[A-Za-z_$][A-Za-z0-9_$]*/.test(lines[i] ?? '')) {
      const endLine = findBlockEndLine(lines, i);
      if (cursorLine1 >= i + 1 && cursorLine1 <= endLine) {
        return parseClassMembers(lines, i + 1, endLine);
      }
    }
  }
  return [];
}

/**
 * Resolves type-aware member completions (e.g. `c.t` -> `c.text`, `c.title`, `c.kind`, `c.code`)
 * and Angular inline/external template expression completions (template variables, component
 * members, pipes) without requiring an external Language Server.
 */
export async function resolveAngularAndMemberCompletions(
  text: string,
  language: LanguageId,
  pos: EditorPosition,
  prefix: string,
  filePath?: string,
  readFile?: FileTextReader,
): Promise<readonly EditorCompletionItem[]> {
  if (language !== 'typeScript' && language !== 'javaScript' && language !== 'html') {
    return [];
  }

  const lines = text.split('\n');
  const lineText = lines[pos.line - 1] ?? '';
  const lineBefore = lineText.slice(0, Math.max(0, pos.column - 1));
  const resolvedPath = filePath ?? '';

  // Locate enclosing Angular component (inline template in `.ts` or sibling `.ts` for `.html`)
  let angularCtx: AngularComponentContext | null = null;
  let componentText = text;
  let componentPath = resolvedPath;
  let templateStartRow0 = 0;
  let templateEndRow0 = lines.length - 1;

  if (language === 'typeScript' || language === 'javaScript') {
    angularCtx = findEnclosingAngularComponent(lines, pos);
    if (angularCtx) {
      templateStartRow0 = angularCtx.templateRegion.contentStartRow;
      templateEndRow0 = angularCtx.templateRegion.contentEndRow;
    }
  } else if (language === 'html' && resolvedPath && readFile) {
    const siblingTs = resolvedPath.replace(/\.html$/i, '.ts');
    const siblingText = await readFile(siblingTs);
    if (siblingText) {
      componentText = siblingText;
      componentPath = siblingTs;
    }
  }

  const componentLines = componentText.split('\n');
  const imports = parseFileImports(componentLines);
  let classMembers: readonly ParsedClassMember[] = [];
  if (angularCtx) {
    classMembers = parseClassMembers(lines, angularCtx.classStartLine, angularCtx.classEndLine);
  } else if (language === 'html' && componentText !== text) {
    const classIdx = componentLines.findIndex((l) => /\bclass\s+[A-Za-z_$][A-Za-z0-9_$]*/.test(l));
    if (classIdx >= 0) {
      classMembers = parseClassMembers(
        componentLines,
        classIdx + 1,
        findBlockEndLine(componentLines, classIdx),
      );
    }
  } else {
    classMembers = findEnclosingClassMembers(lines, pos.line);
  }

  const inTemplate =
    angularCtx !== null ||
    language === 'html' ||
    isInsideAngularTemplatePosition(text, language, pos);
  const templateVars = inTemplate
    ? collectEnclosingTemplateVars(lines, templateStartRow0, pos.line)
    : [];

  const ctx: ResolutionContext = {
    filePath: componentPath,
    text: componentText,
    lines: componentLines,
    imports,
    classMembers,
    templateVars,
    readFile,
    cursorLine: pos.line,
  };

  // Case 1: Member access (`c.t`, `c.`, `e.compatibility.`, `this.prefs.tog`)
  const memberExprMatch =
    /([A-Za-z_$][A-Za-z0-9_$]*(?:\(\))?(?:\??\.[A-Za-z_$][A-Za-z0-9_$]*(?:\(\))?)*)\??\.([A-Za-z0-9_$]*)$/.exec(
      lineBefore,
    );
  if (memberExprMatch?.[1]) {
    const rawReceiverExpr = memberExprMatch[1];
    const items: EditorCompletionItem[] = [];
    const seen = new Set<string>();

    const receiverExpr = rawReceiverExpr.startsWith('this.')
      ? rawReceiverExpr.slice('this.'.length)
      : rawReceiverExpr;

    // 1a. Resolve via TypeScript interfaces / types / classes / signals / @for / @if
    if (rawReceiverExpr === 'this') {
      for (const m of classMembers) {
        if (seen.has(m.name)) continue;
        seen.add(m.name);
        const isMethod = new RegExp(`\\b${escapeRegExp(m.name)}\\s*(?:<[^>]*>)?\\s*\\(`).test(
          m.signature,
        );
        items.push({
          label: m.name,
          kind: isMethod ? 'method' : 'property',
          detail: extractMemberTypeFromSignature(m),
          documentation: m.documentation ?? `Class member \`${m.name}\`.`,
          insertText: m.name,
          sortText: `0_${m.name}`,
        });
      }
    } else {
      const resolvedType = await resolveExpressionType(receiverExpr, ctx, 0);
      if (resolvedType) {
        const typeMembers = await extractTypeMembers(resolvedType, readFile, 0);
        for (const tm of typeMembers) {
          if (seen.has(tm.name)) continue;
          seen.add(tm.name);
          const detail = tm.optional ? `${tm.typeText} | undefined` : tm.typeText;
          const docParts = [
            tm.documentation,
            `\`${tm.ownerName}.${tm.name}${tm.optional ? '?' : ''}: ${tm.typeText}\``,
          ].filter(Boolean);
          items.push({
            label: tm.name,
            kind: tm.kind,
            detail,
            documentation: docParts.join('\n\n'),
            insertText: tm.name,
            sortText: `0_${tm.name}`,
          });
        }
      }
    }

    // 1b. Complementary same-receiver property usages in enclosing template / document
    const lastSeg = receiverExpr.split('.').at(-1)?.replace(/\(\)$/, '') ?? '';
    if (lastSeg && /^[A-Za-z_$][A-Za-z0-9_$]*$/.test(lastSeg)) {
      const usages = collectSameReceiverPropertyUsages(
        lines,
        lastSeg,
        pos,
        inTemplate ? templateStartRow0 + 1 : 1,
        inTemplate ? templateEndRow0 + 1 : lines.length,
      );
      for (const prop of usages) {
        if (seen.has(prop)) continue;
        seen.add(prop);
        items.push({
          label: prop,
          kind: 'property',
          detail: `Member of ${lastSeg}`,
          documentation: `Property \`${lastSeg}.${prop}\` used in this scope.`,
          insertText: prop,
          sortText: `1_${prop}`,
        });
      }
    }

    return items;
  }

  // Case 2: Pipe position inside Angular template (`c.text | m`)
  if (inTemplate && /(?<!\|)\|\s*[A-Za-z0-9_$]*$/.test(lineBefore)) {
    const items: EditorCompletionItem[] = [];
    const seen = new Set<string>();
    if (angularCtx) {
      const importedPipes = await resolveImportedPipes(
        angularCtx,
        imports,
        componentPath,
        readFile,
      );
      for (const pipe of importedPipes) {
        if (seen.has(pipe.name)) continue;
        seen.add(pipe.name);
        items.push({
          label: pipe.name,
          kind: 'function',
          detail: `Angular Pipe (${pipe.className})`,
          documentation: `Imported Angular pipe \`${pipe.name}\` from \`${pipe.className}\`.`,
          insertText: pipe.name,
          sortText: `0_${pipe.name}`,
        });
      }
    }
    for (const builtin of BUILTIN_ANGULAR_PIPES) {
      if (seen.has(builtin)) continue;
      seen.add(builtin);
      items.push({
        label: builtin,
        kind: 'function',
        detail: 'Angular Pipe',
        documentation: `Built-in Angular pipe \`${builtin}\`.`,
        insertText: builtin,
        sortText: `1_${builtin}`,
      });
    }
    return items;
  }

  // Case 3: Expression position inside Angular template (`{{ ... }}`, `[prop]="..."`, `(click)="..."`, `@if (...)`)
  if (inTemplate && !prefix.includes('.')) {
    const items: EditorCompletionItem[] = [];
    const seen = new Set<string>();

    for (const v of templateVars) {
      if (seen.has(v.name)) continue;
      seen.add(v.name);
      const resolved =
        v.explicitType ?? formatTypeSummary(await resolveIdentifierType(v.name, false, ctx, 0));
      items.push({
        label: v.name,
        kind: 'variable',
        detail: resolved ? `Template variable (${resolved})` : 'Template variable',
        documentation:
          v.kind === 'context'
            ? `Angular \`@for\` contextual variable \`${v.name}: ${v.explicitType ?? 'unknown'}\`.`
            : `Template variable \`${v.name}\` declared on line ${v.line}.`,
        insertText: v.name,
        sortText: `0_${v.name}`,
      });
    }

    for (const m of classMembers) {
      if (seen.has(m.name) || /\bprivate\b/.test(m.signature)) continue;
      seen.add(m.name);
      const isMethod = new RegExp(`\\b${escapeRegExp(m.name)}\\s*(?:<[^>]*>)?\\s*\\(`).test(
        m.signature,
      );
      items.push({
        label: m.name,
        kind: isMethod ? 'method' : 'property',
        detail: extractMemberTypeFromSignature(m),
        documentation: m.documentation ?? `Component member \`${m.name}\`.`,
        insertText: m.name,
        sortText: `1_${m.name}`,
      });
    }

    return items;
  }

  return [];
}
