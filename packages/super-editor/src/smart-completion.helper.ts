import { EditorPosition, LanguageId } from './editor-backend.models';
import { EditorCompletionItem, EditorSignatureHelp } from './editor-intelligence.models';

export type ExpectedTypeCategory =
  | 'unknown'
  | 'boolean'
  | 'number'
  | 'string'
  | 'array'
  | 'object'
  | 'function'
  | 'promise'
  | 'option'
  | 'result'
  | 'enum'
  | 'class'
  | 'interface'
  | 'struct'
  | 'custom';

export type ExpectedTypeContextKind =
  | 'declaration'
  | 'assignment'
  | 'return'
  | 'callArgument'
  | 'condition'
  | 'propertyValue'
  | 'unknown';

export interface ExpectedTypeHint {
  readonly typeName?: string | null;
  readonly category: ExpectedTypeCategory;
  readonly contextKind: ExpectedTypeContextKind;
  readonly isBooleanContext: boolean;
  readonly isNumericContext: boolean;
  readonly confidence: number;
  readonly argIndex?: number | null;
  readonly propertyName?: string | null;
}

export interface SmartCompletionFilterResult {
  readonly items: readonly EditorCompletionItem[];
  readonly strictMatchCount: number;
  readonly usedFallback: boolean;
  readonly fallbackMessage?: string;
}

/**
 * Unwraps common container & nullable wrapper types (`Promise<T>`, `Option<T>`, `Result<T, E>`,
 * `readonly T[]`, `&T`, `&mut T`, `T | null | undefined`) into the core type name.
 */
export function unwrapTypeWrappersClient(raw: string): string {
  let current = raw.trim();
  for (let i = 0; i < 4; i += 1) {
    const trimmed = current.trim();
    let next = trimmed;
    if (trimmed.startsWith('readonly ')) {
      next = trimmed.slice('readonly '.length).trim();
    } else if (trimmed.startsWith('&mut ')) {
      next = trimmed.slice('&mut '.length).trim();
    } else if (trimmed.startsWith('&')) {
      next = trimmed.slice(1).trim();
    } else if (trimmed.startsWith('(') && trimmed.endsWith(')') && trimmed.length > 2) {
      next = trimmed.slice(1, -1).trim();
    } else if (/^(Promise|Option|Box|Arc|Rc)<.+>$/.test(trimmed)) {
      const lt = trimmed.indexOf('<');
      next = trimmed.slice(lt + 1, -1).trim();
    } else if (/^Result<.+>$/.test(trimmed)) {
      const inner = trimmed.slice('Result<'.length, -1).trim();
      next = splitFirstGenericArg(inner);
    } else if (trimmed.includes('|')) {
      const arms = trimmed
        .split('|')
        .map((s) => s.trim())
        .filter((s) => s.length > 0 && s !== 'null' && s !== 'undefined');
      if (arms.length === 1) {
        next = arms[0]!;
      } else {
        break;
      }
    } else {
      break;
    }
    if (next === current) {
      break;
    }
    current = next;
  }
  return current.trim();
}

function splitFirstGenericArg(inner: string): string {
  let depth = 0;
  for (let i = 0; i < inner.length; i += 1) {
    const ch = inner[i];
    if (ch === '<' || ch === '(' || ch === '[') depth += 1;
    else if (ch === '>' || ch === ')' || ch === ']') depth = Math.max(0, depth - 1);
    else if (ch === ',' && depth === 0) {
      return inner.slice(0, i).trim();
    }
  }
  return inner.trim();
}

export function classifyTypeNameClient(raw: string): ExpectedTypeCategory {
  const trimmed = raw.trim();
  if (!trimmed) return 'unknown';
  if (trimmed.startsWith('Promise<')) return 'promise';
  if (trimmed.startsWith('Option<')) return 'option';
  if (trimmed.startsWith('Result<')) return 'result';

  const core = unwrapTypeWrappersClient(trimmed);
  const lower = core.toLowerCase();
  if (lower === 'bool' || lower === 'boolean') return 'boolean';
  if (
    [
      'number',
      'bigint',
      'i8',
      'i16',
      'i32',
      'i64',
      'i128',
      'isize',
      'u8',
      'u16',
      'u32',
      'u64',
      'u128',
      'usize',
      'f32',
      'f64',
      'int',
      'float',
      'double',
      'long',
    ].includes(lower)
  ) {
    return 'number';
  }
  if (['string', 'str', '&str', 'char'].includes(lower)) return 'string';
  if (
    trimmed.endsWith('[]') ||
    trimmed.startsWith('Array<') ||
    trimmed.startsWith('ReadonlyArray<') ||
    trimmed.startsWith('Vec<') ||
    trimmed.startsWith('&[')
  ) {
    return 'array';
  }
  if (
    trimmed.includes('=>') ||
    trimmed.startsWith('fn(') ||
    trimmed.startsWith('Fn(') ||
    lower === 'function'
  ) {
    return 'function';
  }
  if (
    lower === 'object' ||
    trimmed.startsWith('{') ||
    trimmed.startsWith('Record<') ||
    trimmed.startsWith('HashMap<') ||
    trimmed.startsWith('BTreeMap<')
  ) {
    return 'object';
  }
  if (/^[A-Z]/.test(core)) {
    return 'custom';
  }
  return 'unknown';
}

function hintFromType(
  typeName: string,
  contextKind: ExpectedTypeContextKind,
  confidence: number,
): ExpectedTypeHint {
  const category = classifyTypeNameClient(typeName);
  return {
    typeName,
    category,
    contextKind,
    isBooleanContext: category === 'boolean',
    isNumericContext: category === 'number',
    confidence,
  };
}

/**
 * Browser/test fallback mirroring Rust `dc_editor_core::analyze_expected_type`.
 */
export function analyzeExpectedTypeClient(
  text: string,
  language: LanguageId,
  pos: EditorPosition,
): ExpectedTypeHint {
  const lines = text.split('\n').map((l) => (l.endsWith('\r') ? l.slice(0, -1) : l));
  const lineIdx = Math.max(0, Math.min(lines.length - 1, pos.line - 1));
  const line = lines[lineIdx] ?? '';
  const before = line.slice(0, Math.max(0, pos.column - 1));
  const trimmed = before.trimStart();

  // 1. Typed declaration / assignment (`const x: Foo = |`, `let x: Foo = |`)
  const declMatch =
    /^(?:export\s+)?(?:const|let|var|static)\s+(?:mut\s+)?[A-Za-z_$][A-Za-z0-9_$]*\s*:\s*([^=]+?)\s*=\s*[^=]*$/.exec(
      trimmed,
    );
  if (declMatch?.[1]) {
    const ty = declMatch[1].trim();
    if (ty) {
      return hintFromType(ty, 'declaration', 0.92);
    }
  }

  // 2. Return statement: scan upward for enclosing function return type
  if (/^return(?:\s+.*)?$/.test(trimmed)) {
    for (let i = lineIdx; i >= 0; i -= 1) {
      const scan = (lines[i] ?? '').trim();
      if (language === 'rust') {
        const rustRet = /\bfn\b.*->\s*([^{;]+?)\s*(?:\{|where|$)/.exec(scan);
        if (rustRet?.[1]) {
          return hintFromType(rustRet[1].trim(), 'return', 0.9);
        }
      } else {
        const tsRet = /\)\s*:\s*([^{=>;]+?)\s*(?:\{|=>|$)/.exec(scan);
        if (tsRet?.[1]) {
          return hintFromType(tsRet[1].trim(), 'return', 0.9);
        }
      }
    }
  }

  // 3. Boolean condition (`if (|`, `while (|`, Rust `if |`, `while |`)
  const boolName = language === 'rust' ? 'bool' : 'boolean';
  if (
    /^(?:else\s+)?(?:if|while)\s*\([^)]*$/.test(trimmed) ||
    (language === 'rust' && /^(?:else\s+)?(?:if|while)\s+[^{]*$/.test(trimmed))
  ) {
    return {
      typeName: boolName,
      category: 'boolean',
      contextKind: 'condition',
      isBooleanContext: true,
      isNumericContext: false,
      confidence: 0.88,
    };
  }

  // 4. Open call argument (`foo(a, |`)
  const openParenIdx = findUnclosedCallParen(trimmed);
  if (openParenIdx >= 0) {
    const argSlice = trimmed.slice(openParenIdx + 1);
    let depth = 0;
    let commas = 0;
    for (const ch of argSlice) {
      if (ch === '(' || ch === '[' || ch === '{') depth += 1;
      else if (ch === ')' || ch === ']' || ch === '}') depth = Math.max(0, depth - 1);
      else if (ch === ',' && depth === 0) commas += 1;
    }
    return {
      typeName: null,
      category: 'unknown',
      contextKind: 'callArgument',
      isBooleanContext: false,
      isNumericContext: false,
      confidence: 0.82,
      argIndex: commas,
    };
  }

  // 5. Object / struct field (`{ field: |`)
  const propMatch = /[{,]\s*['"]?([A-Za-z_$][A-Za-z0-9_$]*)['"]?\s*:\s*[^:,}]*$/.exec(trimmed);
  if (propMatch?.[1]) {
    return {
      typeName: null,
      category: 'unknown',
      contextKind: 'propertyValue',
      isBooleanContext: false,
      isNumericContext: false,
      confidence: 0.78,
      propertyName: propMatch[1],
    };
  }

  // 6. Logical / numeric trailing operator
  const beforeIdent = trimmed.replace(/[A-Za-z0-9_$]*$/, '').trimEnd();
  if (beforeIdent.endsWith('&&') || beforeIdent.endsWith('||') || beforeIdent.endsWith('!')) {
    return {
      typeName: boolName,
      category: 'boolean',
      contextKind: 'condition',
      isBooleanContext: true,
      isNumericContext: false,
      confidence: 0.75,
    };
  }
  if (/[-*/%<>]$/.test(beforeIdent) && !beforeIdent.endsWith('=>') && !beforeIdent.endsWith('->')) {
    return {
      typeName: language === 'rust' ? 'i32' : 'number',
      category: 'number',
      contextKind: 'unknown',
      isBooleanContext: false,
      isNumericContext: true,
      confidence: 0.72,
    };
  }

  return {
    typeName: null,
    category: 'unknown',
    contextKind: 'unknown',
    isBooleanContext: false,
    isNumericContext: false,
    confidence: 0,
  };
}

function findUnclosedCallParen(trimmed: string): number {
  const stack: number[] = [];
  for (let i = 0; i < trimmed.length; i += 1) {
    const ch = trimmed[i];
    if (ch === '(') stack.push(i);
    else if (ch === ')') stack.pop();
  }
  const openIdx = stack[stack.length - 1] ?? -1;
  if (openIdx <= 0) return -1;
  const beforeOpen = trimmed.slice(0, openIdx).trimEnd();
  const calleeMatch = /([A-Za-z_$][A-Za-z0-9_$]*)$/.exec(beforeOpen);
  const callee = calleeMatch?.[1] ?? '';
  if (!callee || ['if', 'while', 'for', 'switch', 'catch', 'return', 'function'].includes(callee)) {
    return -1;
  }
  return openIdx;
}

/**
 * Enriches a `CallArgument` hint using `textDocument/signatureHelp` active parameter metadata.
 */
export function enrichExpectedTypeFromSignatureHelp(
  hint: ExpectedTypeHint,
  sigHelp: EditorSignatureHelp | null,
): ExpectedTypeHint {
  if (hint.typeName || hint.contextKind !== 'callArgument' || !sigHelp) {
    return hint;
  }
  const sig = sigHelp.signatures[sigHelp.activeSignature] ?? sigHelp.signatures[0];
  if (!sig) return hint;
  const paramIdx = hint.argIndex ?? sigHelp.activeParameter;
  const rawParam = sig.parameters[paramIdx];
  if (!rawParam) return hint;
  const colonIdx = rawParam.indexOf(':');
  if (colonIdx < 0) return hint;
  const paramType = rawParam
    .slice(colonIdx + 1)
    .split('=')[0]
    ?.trim();
  if (!paramType) return hint;
  return {
    ...hintFromType(paramType, 'callArgument', 0.92),
    argIndex: paramIdx,
  };
}

function extractCandidateTypeFromItem(item: EditorCompletionItem): string {
  const raw = item.detail?.trim() || item.labelDetails?.detail?.trim() || '';
  if (!raw) return '';
  // Rust `-> Ret`
  const rustArrow = raw.lastIndexOf('->');
  if (rustArrow >= 0) {
    return raw.slice(rustArrow + 2).trim();
  }
  // TS arrow `=> Ret`
  const fatArrow = raw.lastIndexOf('=>');
  if (fatArrow >= 0) {
    return raw.slice(fatArrow + 2).trim();
  }
  // TS method `(...): Ret`
  const closeParen = raw.lastIndexOf(')');
  if (closeParen >= 0) {
    const after = raw.slice(closeParen + 1).trim();
    if (after.startsWith(':')) {
      return after.slice(1).trim();
    }
  }
  // Property / variable `name: Type`
  if (!raw.includes('(')) {
    const colon = raw.lastIndexOf(':');
    if (colon >= 0) {
      return raw.slice(colon + 1).trim();
    }
  }
  return raw;
}

/**
 * Determines whether `item` matches `expected` (unwrapping `Promise<T>`, `Option<T>`,
 * `Result<T, E>`, nullable unions, function return signatures, boolean/numeric contexts,
 * and enum members).
 */
export function matchesExpectedTypeHint(
  expected: ExpectedTypeHint,
  item: EditorCompletionItem,
): boolean {
  if (item.matchesExpectedType) {
    return true;
  }
  const candType = extractCandidateTypeFromItem(item);
  if (!candType) {
    // Allow literal boolean keywords in boolean contexts
    if (expected.isBooleanContext && (item.label === 'true' || item.label === 'false')) {
      return true;
    }
    return false;
  }

  const candCat = classifyTypeNameClient(candType);
  if (expected.isBooleanContext && candCat === 'boolean') {
    return true;
  }
  if (expected.isNumericContext && candCat === 'number') {
    return true;
  }

  const expectedRaw = expected.typeName?.trim();
  if (!expectedRaw) {
    return false;
  }

  const expCore = unwrapTypeWrappersClient(expectedRaw);
  const candCore = unwrapTypeWrappersClient(candType);
  if (!expCore || !candCore) {
    return false;
  }

  if (expCore === candCore) {
    return true;
  }

  const expCat = classifyTypeNameClient(expCore);
  if ((expCat === 'boolean' || expCat === 'number' || expCat === 'string') && expCat === candCat) {
    return true;
  }

  const expBase = expCore.split('<')[0]?.trim() ?? expCore;
  const candBase = candCore.split('<')[0]?.trim() ?? candCore;
  if (expBase && expBase === candBase) {
    return true;
  }

  if (
    item.kind === 'enumMember' &&
    (candCore.startsWith(`${expBase}.`) || candCore.startsWith(`${expBase}::`))
  ) {
    return true;
  }

  if (candType.includes('|')) {
    for (const arm of candType.split('|')) {
      const a = arm.trim();
      if (a === 'null' || a === 'undefined' || a === 'never') continue;
      if (unwrapTypeWrappersClient(a) === expCore) {
        return true;
      }
    }
  }

  return false;
}

/**
 * Annotates candidates with `matchesExpectedType` and applies WebStorm Smart Completion
 * filtering:
 * - 1st press (`secondInvocation = false`): strictly filters to type-compatible candidates,
 *   or falls back to all items with a clear notice when 0 strict matches exist.
 * - 2nd press (`secondInvocation = true`): broadens to include all candidates (keeping
 *   type-matched ones prioritized at the top).
 */
export function applySmartTypeMatching(
  items: readonly EditorCompletionItem[],
  hint: ExpectedTypeHint,
  smartMode: boolean,
  secondInvocation = false,
): SmartCompletionFilterResult {
  const hasHint = Boolean(
    hint.typeName || hint.isBooleanContext || hint.isNumericContext || hint.category !== 'unknown',
  );
  if (!hasHint) {
    return {
      items,
      strictMatchCount: 0,
      usedFallback: smartMode,
      fallbackMessage: smartMode
        ? 'No expected type detected at caret — showing all suggestions'
        : undefined,
    };
  }

  const annotated = items.map((item) => {
    const matched = matchesExpectedTypeHint(hint, item);
    return matched ? { ...item, matchesExpectedType: true } : item;
  });

  const strict = annotated.filter((i) => i.matchesExpectedType);
  if (!smartMode) {
    return {
      items: annotated,
      strictMatchCount: strict.length,
      usedFallback: false,
    };
  }

  if (secondInvocation) {
    return {
      items: annotated,
      strictMatchCount: strict.length,
      usedFallback: false,
      fallbackMessage:
        strict.length < annotated.length
          ? `Extended Smart suggestions (${strict.length} exact, ${annotated.length} total)`
          : undefined,
    };
  }

  if (strict.length > 0) {
    return {
      items: strict,
      strictMatchCount: strict.length,
      usedFallback: false,
    };
  }

  const label = hint.typeName ?? hint.category;
  return {
    items: annotated,
    strictMatchCount: 0,
    usedFallback: true,
    fallbackMessage: `No exact matches for ${label} — showing all suggestions (Ctrl+Shift+Space to broaden)`,
  };
}
