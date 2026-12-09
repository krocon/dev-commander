import { EditorPosition, LanguageId } from './editor-backend.models';
import type { EditorCodeActionItem, EditorCompletionItem } from './editor-intelligence.models';

export interface JsDocTarget {
  readonly kind: 'function' | 'method' | 'constructor' | 'class' | 'interface' | 'type' | 'arrow';
  readonly name: string;
  readonly indent: string;
  readonly declLine: number; // 1-based line number where JSDoc should be inserted above
  readonly typeParams: readonly string[];
  readonly params: readonly string[];
  readonly hasReturnValue: boolean;
  readonly isAsync: boolean;
}

export interface JsDocEnterEdit {
  readonly start: EditorPosition;
  readonly end: EditorPosition;
  readonly text: string;
  readonly nextCaret: EditorPosition;
}

export interface JsDocInsertResult {
  readonly start: EditorPosition;
  readonly end: EditorPosition;
  readonly text: string;
  readonly nextCaret: EditorPosition;
  readonly target: JsDocTarget;
}

interface JsDocTagSpec {
  readonly tag: string;
  readonly detail: string;
  readonly insertText: string;
  readonly documentation: string;
}

const JSDOC_TAGS: readonly JsDocTagSpec[] = [
  {
    tag: '@param',
    detail: 'JSDoc parameter description',
    insertText: '@param ',
    documentation: 'Document a function or method parameter: `@param name description`.',
  },
  {
    tag: '@returns',
    detail: 'JSDoc return value description',
    insertText: '@returns ',
    documentation: 'Document the value returned by a function or method.',
  },
  {
    tag: '@return',
    detail: 'JSDoc return value (alias of @returns)',
    insertText: '@return ',
    documentation: 'Alias for `@returns`.',
  },
  {
    tag: '@type',
    detail: 'JSDoc type annotation',
    insertText: '@type {}',
    documentation: 'Specify the type of a variable, constant, or expression.',
  },
  {
    tag: '@typedef',
    detail: 'JSDoc custom type definition',
    insertText: '@typedef {} ',
    documentation: 'Define a reusable custom type.',
  },
  {
    tag: '@template',
    detail: 'JSDoc generic type parameter',
    insertText: '@template ',
    documentation: 'Declare a generic type parameter.',
  },
  {
    tag: '@throws',
    detail: 'JSDoc thrown exception',
    insertText: '@throws ',
    documentation: 'Describe an error that may be thrown.',
  },
  {
    tag: '@deprecated',
    detail: 'Mark symbol as deprecated',
    insertText: '@deprecated ',
    documentation: 'Indicate that this symbol should no longer be used.',
  },
  {
    tag: '@example',
    detail: 'Usage example block',
    insertText: '@example\n * ',
    documentation: 'Provide an example showing how to use the documented item.',
  },
  {
    tag: '@see',
    detail: 'Cross-reference link or symbol',
    insertText: '@see ',
    documentation: 'Reference another symbol or external resource.',
  },
  {
    tag: '@since',
    detail: 'Version when introduced',
    insertText: '@since ',
    documentation: 'Specify the version in which this symbol was added.',
  },
  {
    tag: '@property',
    detail: 'Object / typedef property',
    insertText: '@property ',
    documentation: 'Document a property of an object or `@typedef`.',
  },
  {
    tag: '@callback',
    detail: 'Callback function typedef',
    insertText: '@callback ',
    documentation: 'Document a callback function signature.',
  },
  {
    tag: '@async',
    detail: 'Mark asynchronous function',
    insertText: '@async',
    documentation: 'Indicate that a function is asynchronous.',
  },
  {
    tag: '@override',
    detail: 'Method overrides superclass member',
    insertText: '@override',
    documentation: 'Indicate that a symbol overrides a symbol from its parent class.',
  },
  {
    tag: '@readonly',
    detail: 'Read-only member',
    insertText: '@readonly',
    documentation: 'Indicate that a property is read-only.',
  },
  {
    tag: '@private',
    detail: 'Private visibility',
    insertText: '@private',
    documentation: 'Mark a member as private.',
  },
  {
    tag: '@protected',
    detail: 'Protected visibility',
    insertText: '@protected',
    documentation: 'Mark a member as protected.',
  },
  {
    tag: '@public',
    detail: 'Public visibility',
    insertText: '@public',
    documentation: 'Mark a member as public.',
  },
  {
    tag: '@default',
    detail: 'Default value',
    insertText: '@default ',
    documentation: 'Document the default value of a property or parameter.',
  },
  {
    tag: '@satisfies',
    detail: 'TypeScript JSDoc satisfies check',
    insertText: '@satisfies {}',
    documentation: 'Validate that an expression matches a type without widening it.',
  },
  {
    tag: '@author',
    detail: 'Author metadata',
    insertText: '@author ',
    documentation: 'Identify the author of an item.',
  },
  {
    tag: '@link',
    detail: 'Inline symbol link',
    insertText: '{@link }',
    documentation: 'Create an inline link to another symbol or URL.',
  },
];

const CONTROL_FLOW_KEYWORDS = new Set([
  'if',
  'for',
  'while',
  'switch',
  'catch',
  'with',
  'return',
  'throw',
  'else',
  'do',
  'try',
  'finally',
  'new',
  'delete',
  'typeof',
  'void',
  'await',
  'yield',
  'case',
  'super',
]);

const JAVADOC_TAGS: readonly JsDocTagSpec[] = [
  {
    tag: '@param',
    detail: 'Javadoc parameter description',
    insertText: '@param ',
    documentation: 'Document a method or constructor parameter: `@param name description`.',
  },
  {
    tag: '@return',
    detail: 'Javadoc return value description',
    insertText: '@return ',
    documentation: 'Document the return value of a method.',
  },
  {
    tag: '@throws',
    detail: 'Javadoc thrown exception',
    insertText: '@throws ',
    documentation: 'Document a checked or unchecked exception thrown by this method.',
  },
  {
    tag: '@see',
    detail: 'Javadoc cross-reference',
    insertText: '@see ',
    documentation: 'Add a "See Also" reference to another class, method, or URL.',
  },
  {
    tag: '@deprecated',
    detail: 'Mark Java element as deprecated',
    insertText: '@deprecated ',
    documentation: 'Explain why this API is deprecated and what replaces it.',
  },
  {
    tag: '@since',
    detail: 'Version when introduced',
    insertText: '@since ',
    documentation: 'Specify the product or API version when this element was added.',
  },
  {
    tag: '@author',
    detail: 'Author metadata',
    insertText: '@author ',
    documentation: 'Identify the author of a class or interface.',
  },
  {
    tag: '@link',
    detail: 'Inline Javadoc symbol link',
    insertText: '{@link }',
    documentation: 'Insert an inline reference to a Java class or member.',
  },
  {
    tag: '@code',
    detail: 'Inline Javadoc code literal',
    insertText: '{@code }',
    documentation: 'Format text as inline code without HTML escaping.',
  },
];

export function isJsDocLanguage(language: LanguageId): boolean {
  return language === 'javaScript' || language === 'typeScript' || language === 'java';
}

function splitTopLevel(raw: string, delimiter = ','): string[] {
  const parts: string[] = [];
  let depthParen = 0;
  let depthBracket = 0;
  let depthBrace = 0;
  let depthAngle = 0;
  let quote: string | null = null;
  let escaped = false;
  let start = 0;

  for (let i = 0; i < raw.length; i += 1) {
    const ch = raw[i] ?? '';
    if (quote) {
      if (escaped) {
        escaped = false;
      } else if (ch === '\\') {
        escaped = true;
      } else if (ch === quote) {
        quote = null;
      }
      continue;
    }
    if (ch === "'" || ch === '"' || ch === '`') {
      quote = ch;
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
      ch === delimiter &&
      depthParen === 0 &&
      depthBracket === 0 &&
      depthBrace === 0 &&
      depthAngle === 0
    ) {
      parts.push(raw.slice(start, i));
      start = i + 1;
    }
  }
  parts.push(raw.slice(start));
  return parts.map((p) => p.trim()).filter(Boolean);
}

function findBalancedClose(text: string, openIdx: number, openCh: string, closeCh: string): number {
  let depth = 0;
  let quote: string | null = null;
  let escaped = false;
  for (let i = openIdx; i < text.length; i += 1) {
    const ch = text[i] ?? '';
    if (quote) {
      if (escaped) {
        escaped = false;
      } else if (ch === '\\') {
        escaped = true;
      } else if (ch === quote) {
        quote = null;
      }
      continue;
    }
    if (ch === "'" || ch === '"' || ch === '`') {
      quote = ch;
      continue;
    }
    if (ch === openCh) {
      depth += 1;
    } else if (ch === closeCh) {
      if (closeCh === '>' && text[i - 1] === '=') {
        continue;
      }
      depth -= 1;
      if (depth === 0) {
        return i;
      }
    }
  }
  return -1;
}

function parseTypeParams(raw: string): string[] {
  const parts = splitTopLevel(raw, ',');
  const names: string[] = [];
  for (const part of parts) {
    const m = /^([A-Za-z_$][A-Za-z0-9_$]*)/.exec(part.trim());
    if (m?.[1]) {
      names.push(m[1]);
    }
  }
  return names;
}

function extractParamName(rawParam: string, index: number): string | null {
  // Strip decorators (e.g. `@Inject() foo: Bar`) and TS parameter modifiers (`public readonly`)
  let cleaned = rawParam
    .replace(/@[A-Za-z_$][A-Za-z0-9_$.]*(?:\([^)]*\))?\s*/g, '')
    .replace(/^(?:(?:public|private|protected|readonly|override)\s+)+/, '')
    .trim();
  if (!cleaned) {
    return null;
  }
  if (cleaned.startsWith('...')) {
    cleaned = cleaned.slice(3).trim();
  }
  // Ignore TypeScript explicit `this` parameter (`this: Foo`)
  if (/^this\b\s*[:?,=]?/.test(cleaned) && !/^this[A-Za-z0-9_$]/.test(cleaned)) {
    return null;
  }
  if (cleaned.startsWith('{')) {
    return index === 0 ? 'options' : `options${index + 1}`;
  }
  if (cleaned.startsWith('[')) {
    return `param${index + 1}`;
  }
  const m = /^([A-Za-z_$][A-Za-z0-9_$]*)/.exec(cleaned);
  return m?.[1] ?? null;
}

function parseParamList(rawParams: string): string[] {
  const parts = splitTopLevel(rawParams, ',');
  const names: string[] = [];
  for (let i = 0; i < parts.length; i += 1) {
    const name = extractParamName(parts[i] ?? '', i);
    if (name) {
      names.push(name);
    }
  }
  return names;
}

function stripCommentsAndStringsForBodyScan(body: string): string {
  let out = '';
  let i = 0;
  while (i < body.length) {
    const ch = body[i] ?? '';
    const next = body[i + 1] ?? '';
    if (ch === '/' && next === '/') {
      while (i < body.length && body[i] !== '\n') i += 1;
      continue;
    }
    if (ch === '/' && next === '*') {
      i += 2;
      while (i + 1 < body.length && !(body[i] === '*' && body[i + 1] === '/')) i += 1;
      i += 2;
      continue;
    }
    if (ch === "'" || ch === '"' || ch === '`') {
      const q = ch;
      i += 1;
      while (i < body.length && body[i] !== q) {
        if (body[i] === '\\') i += 1;
        i += 1;
      }
      i += 1;
      out += ' "" ';
      continue;
    }
    out += ch;
    i += 1;
  }
  return out;
}

function detectBodyReturnsValue(
  lines: readonly string[],
  startLineIdx: number,
  headerEndOffset: number,
): boolean {
  const snippet = lines.slice(startLineIdx, Math.min(lines.length, startLineIdx + 80)).join('\n');
  const afterHeader = snippet.slice(headerEndOffset);
  const openBraceIdx = afterHeader.indexOf('{');
  const arrowIdx = afterHeader.indexOf('=>');
  // Concise arrow expression `=> expr` (no `{` immediately after `=>`)
  if (arrowIdx >= 0 && (openBraceIdx < 0 || arrowIdx < openBraceIdx)) {
    const afterArrow = afterHeader.slice(arrowIdx + 2).trimStart();
    if (!afterArrow.startsWith('{')) {
      return afterArrow.length > 0 && !afterArrow.startsWith('void ');
    }
  }
  if (openBraceIdx < 0) {
    return false;
  }
  const closeBraceIdx = findBalancedClose(afterHeader, openBraceIdx, '{', '}');
  const bodySlice =
    closeBraceIdx > openBraceIdx
      ? afterHeader.slice(openBraceIdx + 1, closeBraceIdx)
      : afterHeader.slice(openBraceIdx + 1);
  const cleaned = stripCommentsAndStringsForBodyScan(bodySlice);
  // Look for `return <expr>` at top-level or nested block (excluding bare `return;` / `return\n`)
  return /\breturn\b(?=[ \t]+(?![;\r\n}]))/.test(cleaned);
}

function parseReturnTypeAnnotation(afterParams: string): 'void' | 'value' | 'unknown' {
  const trimmed = afterParams.trimStart();
  if (!trimmed.startsWith(':')) {
    return 'unknown';
  }
  const bodyStart = trimmed.search(/=>|\{|;/);
  const typeText = (bodyStart >= 0 ? trimmed.slice(1, bodyStart) : trimmed.slice(1)).trim();
  if (!typeText) {
    return 'unknown';
  }
  if (/^(?:void|never|Promise\s*<\s*void\s*>)$/i.test(typeText)) {
    return 'void';
  }
  return 'value';
}

/**
 * Checks whether a `/** ... *\/` JSDoc block already immediately precedes `declLineIdx` (0-based).
 */
export function hasPrecedingJsDoc(lines: readonly string[], declLineIdx: number): boolean {
  let idx = declLineIdx - 1;
  while (idx >= 0) {
    const trimmed = (lines[idx] ?? '').trim();
    if (!trimmed) {
      idx -= 1;
      continue;
    }
    if (trimmed.startsWith('@')) {
      idx -= 1;
      continue;
    }
    if (!trimmed.endsWith('*/')) {
      return false;
    }
    // Walk upwards to see if this block comment opened with `/**`
    for (let k = idx; k >= 0; k -= 1) {
      const t = (lines[k] ?? '').trim();
      if (t.startsWith('/**') && !t.startsWith('/***')) {
        return true;
      }
      if (t.startsWith('/*')) {
        return false;
      }
    }
    return false;
  }
  return false;
}

/**
 * Parses a JS/TS function, method, arrow function, constructor, class, interface, or type declaration
 * starting at (or just below decorators on) `startLineIdx` (0-based).
 */
export function parseJsDocTarget(
  lines: readonly string[],
  startLineIdx: number,
): JsDocTarget | null {
  if (startLineIdx < 0 || startLineIdx >= lines.length) {
    return null;
  }
  let declIdx = startLineIdx;
  while (declIdx < lines.length && (lines[declIdx] ?? '').trim().startsWith('@')) {
    declIdx += 1;
  }
  if (declIdx >= lines.length) {
    return null;
  }

  const firstLine = lines[declIdx] ?? '';
  const trimmedFirst = firstLine.trim();
  if (
    !trimmedFirst ||
    trimmedFirst.startsWith('//') ||
    trimmedFirst.startsWith('/*') ||
    trimmedFirst.startsWith('*')
  ) {
    return null;
  }
  const indent = /^[\t ]*/.exec(firstLine)?.[0] ?? '';

  // Combine up to 8 header lines to handle multi-line parameter signatures
  const headerLines = lines.slice(declIdx, Math.min(lines.length, declIdx + 8));
  const combined = headerLines.join('\n');

  // 1. Class / Interface / Type alias
  const typeDeclMatch =
    /^[\t ]*(?:export\s+(?:default\s+)?)?(?:declare\s+)?(?:abstract\s+)?(class|interface|type)\s+([A-Za-z_$][A-Za-z0-9_$]*)(?:\s*<([^>]+)>)?/.exec(
      combined,
    );
  if (typeDeclMatch && typeDeclMatch[1] && typeDeclMatch[2]) {
    const kind = typeDeclMatch[1] as 'class' | 'interface' | 'type';
    const typeParams = typeDeclMatch[3] ? parseTypeParams(typeDeclMatch[3]) : [];
    return {
      kind,
      name: typeDeclMatch[2],
      indent,
      declLine: startLineIdx + 1,
      typeParams,
      params: [],
      hasReturnValue: false,
      isAsync: false,
    };
  }

  // 2. Named function declaration: `[export] [default] [async] function[*] name<T>(...)`
  const fnMatch =
    /^[\t ]*(?:export\s+(?:default\s+)?)?(?:declare\s+)?(async\s+)?function\s*\*?\s*([A-Za-z_$][A-Za-z0-9_$]*)?\s*/.exec(
      combined,
    );
  if (fnMatch) {
    let cursor = fnMatch[0].length;
    let typeParams: string[] = [];
    if (combined[cursor] === '<') {
      const closeAngle = findBalancedClose(combined, cursor, '<', '>');
      if (closeAngle > cursor) {
        typeParams = parseTypeParams(combined.slice(cursor + 1, closeAngle));
        cursor = closeAngle + 1;
      }
    }
    while (cursor < combined.length && /\s/.test(combined[cursor] ?? '')) cursor += 1;
    if (combined[cursor] === '(') {
      const closeParen = findBalancedClose(combined, cursor, '(', ')');
      if (closeParen > cursor) {
        const params = parseParamList(combined.slice(cursor + 1, closeParen));
        const afterParams = combined.slice(closeParen + 1);
        const retAnno = parseReturnTypeAnnotation(afterParams);
        const hasReturnValue =
          retAnno === 'void'
            ? false
            : retAnno === 'value' || detectBodyReturnsValue(lines, declIdx, closeParen + 1);
        return {
          kind: 'function',
          name: fnMatch[2] ?? 'anonymous',
          indent,
          declLine: startLineIdx + 1,
          typeParams,
          params,
          hasReturnValue,
          isAsync: Boolean(fnMatch[1]),
        };
      }
    }
  }

  // 3. Arrow function or function expression assigned to const/let/var or class property:
  // `export const foo = async <T>(a, b) => ...` or `readonly foo = (a: number) => ...`
  const varFnMatch =
    /^[\t ]*(?:export\s+)?(?:(?:const|let|var)\s+|(?:public|private|protected|static|readonly|override)\s+)*([A-Za-z_$][A-Za-z0-9_$]*)\s*(?::[^=]+)?=\s*(async\s+)?(?:function\s*\*?\s*)?/.exec(
      combined,
    );
  if (varFnMatch && varFnMatch[1]) {
    let cursor = varFnMatch[0].length;
    let typeParams: string[] = [];
    if (combined[cursor] === '<') {
      const closeAngle = findBalancedClose(combined, cursor, '<', '>');
      if (closeAngle > cursor) {
        typeParams = parseTypeParams(combined.slice(cursor + 1, closeAngle));
        cursor = closeAngle + 1;
      }
    }
    while (cursor < combined.length && /\s/.test(combined[cursor] ?? '')) cursor += 1;
    if (combined[cursor] === '(') {
      const closeParen = findBalancedClose(combined, cursor, '(', ')');
      if (closeParen > cursor) {
        const afterParams = combined.slice(closeParen + 1);
        const isArrowOrFnExpr =
          varFnMatch[0].includes('function') || /^\s*(?::[^=>{]+)?=>/.test(afterParams);
        if (isArrowOrFnExpr) {
          const params = parseParamList(combined.slice(cursor + 1, closeParen));
          const retAnno = parseReturnTypeAnnotation(afterParams);
          const hasReturnValue =
            retAnno === 'void'
              ? false
              : retAnno === 'value' || detectBodyReturnsValue(lines, declIdx, closeParen + 1);
          return {
            kind: 'arrow',
            name: varFnMatch[1],
            indent,
            declLine: startLineIdx + 1,
            typeParams,
            params,
            hasReturnValue,
            isAsync: Boolean(varFnMatch[2]),
          };
        }
      }
    } else {
      // Single-param arrow without parens: `const double = x => x * 2`
      const singleParamArrow = /^([A-Za-z_$][A-Za-z0-9_$]*)\s*=>/.exec(combined.slice(cursor));
      if (singleParamArrow?.[1]) {
        const paramEnd = cursor + singleParamArrow[1].length;
        return {
          kind: 'arrow',
          name: varFnMatch[1],
          indent,
          declLine: startLineIdx + 1,
          typeParams,
          params: [singleParamArrow[1]],
          hasReturnValue: detectBodyReturnsValue(lines, declIdx, paramEnd),
          isAsync: Boolean(varFnMatch[2]),
        };
      }
    }
  }

  // 4. Class / object method, getter, setter, constructor:
  // `[public|private|protected] [static] [override] [abstract] [async] [get|set] name<T>(...) {`
  const methodMatch =
    /^[\t ]*(?:(?:public|private|protected|static|readonly|override|abstract)\s+)*(async\s+)?(?:(get|set)\s+)?\*?\s*([#A-Za-z_$][A-Za-z0-9_$]*)\s*/.exec(
      combined,
    );
  if (methodMatch && methodMatch[3] && !CONTROL_FLOW_KEYWORDS.has(methodMatch[3])) {
    const accessor = methodMatch[2];
    const name = methodMatch[3];
    let cursor = methodMatch[0].length;
    let typeParams: string[] = [];
    if (combined[cursor] === '<') {
      const closeAngle = findBalancedClose(combined, cursor, '<', '>');
      if (closeAngle > cursor) {
        typeParams = parseTypeParams(combined.slice(cursor + 1, closeAngle));
        cursor = closeAngle + 1;
      }
    }
    while (cursor < combined.length && /\s/.test(combined[cursor] ?? '')) cursor += 1;
    if (combined[cursor] === '(') {
      const closeParen = findBalancedClose(combined, cursor, '(', ')');
      if (closeParen > cursor) {
        const afterParams = combined.slice(closeParen + 1);
        // Must look like a method declaration (`{` or `: ReturnType {` or abstract `;`), not a plain call `foo(a);`
        const hasMethodSignatureTail = /^\s*(?::\s*[^;{]+)?(?:\{|;)/.test(afterParams);
        const hasModifiers =
          methodMatch[0].trimStart().startsWith('public ') ||
          methodMatch[0].trimStart().startsWith('private ') ||
          methodMatch[0].trimStart().startsWith('protected ') ||
          methodMatch[0].trimStart().startsWith('static ') ||
          methodMatch[0].trimStart().startsWith('override ') ||
          methodMatch[0].trimStart().startsWith('abstract ') ||
          Boolean(methodMatch[1]) ||
          Boolean(accessor) ||
          name === 'constructor';
        const opensBlock = /^\s*(?::\s*[^;{]+)?\{/.test(afterParams);
        if (opensBlock || (hasModifiers && hasMethodSignatureTail)) {
          const params = parseParamList(combined.slice(cursor + 1, closeParen));
          const isConstructor = name === 'constructor';
          const isSetter = accessor === 'set';
          const retAnno = parseReturnTypeAnnotation(afterParams);
          const hasReturnValue =
            isConstructor || isSetter || retAnno === 'void'
              ? false
              : accessor === 'get' ||
                retAnno === 'value' ||
                detectBodyReturnsValue(lines, declIdx, closeParen + 1);
          return {
            kind: isConstructor ? 'constructor' : 'method',
            name,
            indent,
            declLine: startLineIdx + 1,
            typeParams,
            params,
            hasReturnValue,
            isAsync: Boolean(methodMatch[1]),
          };
        }
      }
    }
  }

  return null;
}

/**
 * Formats a WebStorm-style JSDoc block for `target`.
 */
export function formatJsDocStub(target: JsDocTarget): string {
  const ind = target.indent;
  const out: string[] = [`${ind}/**`, `${ind} * `];
  for (const tp of target.typeParams) {
    out.push(`${ind} * @template ${tp}`);
  }
  for (const param of target.params) {
    out.push(`${ind} * @param ${param}`);
  }
  if (target.hasReturnValue) {
    out.push(`${ind} * @returns `);
  }
  out.push(`${ind} */`);
  return out.join('\n');
}

/**
 * Builds a JSDoc insertion edit directly above the declaration at `caretLine` (1-based).
 */
export function buildJsDocInsertionAtLine(
  text: string,
  language: LanguageId,
  caretLine: number,
): JsDocInsertResult | null {
  if (!isJsDocLanguage(language)) {
    return null;
  }
  const lines = text.split(/\r?\n/);
  const lineIdx = Math.max(0, Math.min(lines.length - 1, caretLine - 1));
  const target = parseJsDocTarget(lines, lineIdx);
  if (!target) {
    return null;
  }
  const stub = formatJsDocStub(target);
  return {
    start: { line: target.declLine, column: 1 },
    end: { line: target.declLine, column: 1 },
    text: `${stub}\n`,
    nextCaret: {
      line: target.declLine + 1,
      column: target.indent.length + 4, // after `<indent> * `
    },
    target,
  };
}

/**
 * Computes WebStorm-style Enter behavior for JSDoc comments:
 * 1. Pressing Enter right after `/**` (optionally followed by auto-closed `*\/`) generates
 *    a full JSDoc stub inspecting the declaration on the following line(s).
 * 2. Pressing Enter inside an existing `/** ... *\/` doc block inserts a properly indented ` * ` line.
 */
export function computeJsDocEnterAction(
  text: string,
  caretLine: number,
  caretColumn: number,
  language: LanguageId,
): JsDocEnterEdit | null {
  if (!isJsDocLanguage(language)) {
    return null;
  }
  const lines = text.split(/\r?\n/);
  const lineIdx = caretLine - 1;
  if (lineIdx < 0 || lineIdx >= lines.length) {
    return null;
  }
  const currentLine = lines[lineIdx] ?? '';
  const col0 = Math.max(0, Math.min(currentLine.length, caretColumn - 1));
  const before = currentLine.slice(0, col0);
  const after = currentLine.slice(col0);

  // Case 1: Typing `/**` + Enter (with empty tail or auto-closed `*/` tail)
  const docOpenMatch = /^([\t ]*)\/\*\*$/.exec(before);
  if (docOpenMatch && /^[\t ]*(?:\*\/)?[\t ]*$/.test(after)) {
    const indent = docOpenMatch[1] ?? '';
    // Look ahead to the next non-blank line for a declaration
    let nextIdx = lineIdx + 1;
    while (nextIdx < lines.length && (lines[nextIdx] ?? '').trim() === '') {
      nextIdx += 1;
    }
    const target = nextIdx < lines.length ? parseJsDocTarget(lines, nextIdx) : null;
    const stub = target
      ? formatJsDocStub({ ...target, indent })
      : `${indent}/**\n${indent} * \n${indent} */`;
    return {
      start: { line: caretLine, column: 1 },
      end: { line: caretLine, column: currentLine.length + 1 },
      text: stub,
      nextCaret: {
        line: caretLine + 1,
        column: indent.length + 4,
      },
    };
  }

  // Case 2: Enter inside an existing `/** ... */` block comment on a ` * ...` line
  if (isInsideJsDocBlock(lines, lineIdx, col0)) {
    const starMatch = /^([\t ]*)\*(?: ?)/.exec(before);
    if (starMatch && !before.trimEnd().endsWith('*/')) {
      const prefixIndent = starMatch[1] ?? '';
      return {
        start: { line: caretLine, column: caretColumn },
        end: { line: caretLine, column: caretColumn },
        text: `\n${prefixIndent}* `,
        nextCaret: {
          line: caretLine + 1,
          column: prefixIndent.length + 3,
        },
      };
    }
    const docStartLine = /^([\t ]*)\/\*\*\s+/.exec(before);
    if (docStartLine && !before.includes('*/')) {
      const baseIndent = docStartLine[1] ?? '';
      return {
        start: { line: caretLine, column: caretColumn },
        end: { line: caretLine, column: caretColumn },
        text: `\n${baseIndent} * `,
        nextCaret: {
          line: caretLine + 1,
          column: baseIndent.length + 4,
        },
      };
    }
  }

  return null;
}

/**
 * Checks whether `(lineIdx, col0)` is inside an open `/** ... *\/` JSDoc block.
 */
export function isInsideJsDocBlock(
  lines: readonly string[],
  lineIdx: number,
  col0: number,
): boolean {
  let inJsDoc = false;
  for (let i = 0; i <= lineIdx && i < lines.length; i += 1) {
    const raw = lines[i] ?? '';
    const slice = i === lineIdx ? raw.slice(0, col0) : raw;
    let cursor = 0;
    while (cursor < slice.length) {
      if (!inJsDoc) {
        const openIdx = slice.indexOf('/**', cursor);
        if (openIdx < 0) {
          break;
        }
        if (slice[openIdx + 3] === '*') {
          cursor = openIdx + 4;
          continue;
        }
        inJsDoc = true;
        cursor = openIdx + 3;
      } else {
        const closeIdx = slice.indexOf('*/', cursor);
        if (closeIdx < 0) {
          break;
        }
        inJsDoc = false;
        cursor = closeIdx + 2;
      }
    }
  }
  return inJsDoc;
}

/**
 * Returns the "Add JSDoc comment" intention/code action when caret sits on an undocumented
 * JS/TS declaration.
 */
export function buildJsDocCodeAction(
  text: string,
  language: LanguageId,
  pos: EditorPosition,
): EditorCodeActionItem | null {
  if (!isJsDocLanguage(language)) {
    return null;
  }
  const lines = text.split(/\r?\n/);
  const lineIdx = Math.max(0, Math.min(lines.length - 1, pos.line - 1));
  if (hasPrecedingJsDoc(lines, lineIdx)) {
    return null;
  }
  const insertion = buildJsDocInsertionAtLine(text, language, pos.line);
  if (!insertion) {
    return null;
  }
  return {
    id: 'source.create-jsdoc',
    title: language === 'java' ? 'Add Javadoc comment' : 'Add JSDoc comment',
    category: 'source',
    replacement: {
      start: insertion.start,
      end: insertion.end,
      text: insertion.text,
    },
  };
}

/**
 * Returns JSDoc / Javadoc `@tag` completion items when caret is inside a `/** ... *\/` block.
 */
export function buildJsDocTagCompletions(
  text: string,
  language: LanguageId,
  pos: EditorPosition,
): readonly EditorCompletionItem[] {
  if (!isJsDocLanguage(language)) {
    return [];
  }
  const lines = text.split(/\r?\n/);
  const lineIdx = pos.line - 1;
  if (lineIdx < 0 || lineIdx >= lines.length) {
    return [];
  }
  const curLine = lines[lineIdx] ?? '';
  const col0 = Math.max(0, Math.min(curLine.length, pos.column - 1));
  if (!isInsideJsDocBlock(lines, lineIdx, col0)) {
    return [];
  }
  const before = curLine.slice(0, col0);
  const tagMatch = /(@[A-Za-z]*)$/.exec(before);
  if (!tagMatch?.[1]) {
    return [];
  }
  const typed = tagMatch[1].toLowerCase();
  const replaceStartCol = col0 - tagMatch[1].length + 1;
  const tagSpecs = language === 'java' ? JAVADOC_TAGS : JSDOC_TAGS;
  return tagSpecs
    .filter((spec) => spec.tag.startsWith(typed))
    .map((spec) => ({
      label: spec.tag,
      kind: 'keyword',
      detail: spec.detail,
      documentation: spec.documentation,
      insertText: spec.insertText,
      replaceStartCol,
    }));
}
