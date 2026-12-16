import { HighlightSpan, LanguageId, TokenKind } from './editor-backend.models';

export type AngularEmbeddedRegionKind = 'angularTemplate' | 'css';

export interface AngularEmbeddedRegion {
  readonly kind: AngularEmbeddedRegionKind;
  readonly startRow: number;
  readonly startCol: number;
  readonly contentStartRow: number;
  readonly contentStartCol: number;
  readonly contentEndRow: number;
  readonly contentEndCol: number;
  readonly endRow: number;
  readonly endCol: number;
}

export type AngularTemplateScanState =
  | { readonly kind: 'text' }
  | { readonly kind: 'htmlComment' }
  | {
      readonly kind: 'openTag';
      readonly pendingExprAttr: boolean;
      readonly pendingStructural: boolean;
    }
  | { readonly kind: 'attrQuotedString'; readonly quote: string }
  | { readonly kind: 'attrBoundExpr'; readonly quote: string; readonly structural: boolean }
  | { readonly kind: 'interpolation' }
  | { readonly kind: 'controlFlowHeader'; readonly parenDepth: number }
  | { readonly kind: 'letStatement' };

const TEXT_STATE: AngularTemplateScanState = { kind: 'text' };

function isIdentStart(ch: string): boolean {
  return /^[A-Za-z_$]$/.test(ch);
}

function isIdentContinue(ch: string): boolean {
  return /^[A-Za-z0-9_$]$/.test(ch);
}

function pushSpan(
  spans: HighlightSpan[],
  startCol: number,
  endCol: number,
  tokenKind: TokenKind,
): void {
  if (startCol >= endCol || tokenKind === 'plain') {
    return;
  }
  const last = spans[spans.length - 1];
  if (last) {
    if (last.endCol > startCol) {
      return;
    }
    if (last.tokenKind === tokenKind && last.endCol === startCol) {
      spans[spans.length - 1] = { startCol: last.startCol, endCol, tokenKind };
      return;
    }
  }
  spans.push({ startCol, endCol, tokenKind });
}

function skipQuotedExprString(chars: readonly string[], startIdx: number, quote: string): number {
  const len = chars.length;
  let i = startIdx + 1;
  while (i < len) {
    if (chars[i] === '\\' && i + 1 < len) {
      i += 2;
      continue;
    }
    if (chars[i] === quote) {
      return i + 1;
    }
    i += 1;
  }
  return i;
}

function scanUntilDoubleBraceClose(
  chars: readonly string[],
  startIdx: number,
): { readonly nextIdx: number; readonly closed: boolean } {
  const len = chars.length;
  let i = startIdx;
  while (i < len) {
    const ch = chars[i] ?? '';
    if (ch === "'" || ch === '"') {
      i = skipQuotedExprString(chars, i, ch);
      continue;
    }
    if (ch === '}' && chars[i + 1] === '}') {
      return { nextIdx: i + 2, closed: true };
    }
    i += 1;
  }
  return { nextIdx: i, closed: false };
}

function prevNonWsChar(chars: readonly string[], minIdx: number, idx: number): string | null {
  let k = idx;
  while (k > minIdx) {
    k -= 1;
    const c = chars[k] ?? '';
    if (!/\s/.test(c)) {
      return c;
    }
  }
  return null;
}

const ANGULAR_EXPR_KEYWORDS = new Set([
  'true',
  'false',
  'null',
  'undefined',
  'typeof',
  'instanceof',
  'in',
  'new',
  'void',
  'this',
  'as',
]);

const CONTROL_FLOW_HEADER_KEYWORDS = new Set([
  'of',
  'track',
  'let',
  'empty',
  'when',
  'on',
  'prefetch',
  'hydrate',
  'after',
  'minimum',
  'if',
  'else',
]);

const STRUCTURAL_KEYWORDS = new Set(['let', 'of', 'as']);

function tokenizeAngularExpr(
  chars: readonly string[],
  start: number,
  end: number,
  colOffset: number,
  isControlFlowHeader: boolean,
  isStructural: boolean,
  spans: HighlightSpan[],
): void {
  let i = start;
  let afterSinglePipe = false;

  while (i < end) {
    const ch = chars[i] ?? '';
    if (/\s/.test(ch)) {
      i += 1;
      continue;
    }
    if (ch === "'" || ch === '"' || ch === '`') {
      afterSinglePipe = false;
      const s = i;
      i = skipQuotedExprString(chars, i, ch);
      if (i > end) i = end;
      pushSpan(spans, s + colOffset, i + colOffset, 'string');
      continue;
    }
    if (ch >= '0' && ch <= '9') {
      afterSinglePipe = false;
      const s = i;
      i += 1;
      while (i < end && /[A-Za-z0-9_.]/.test(chars[i] ?? '')) {
        i += 1;
      }
      pushSpan(spans, s + colOffset, i + colOffset, 'number');
      continue;
    }
    if (isIdentStart(ch)) {
      const s = i;
      const prevNonWs = prevNonWsChar(chars, start, s);
      const prevIsDot = prevNonWs === '.';
      i += 1;
      while (i < end && isIdentContinue(chars[i] ?? '')) {
        i += 1;
      }
      const word = chars.slice(s, i).join('');
      let look = i;
      while (look < end && chars[look] === ' ') {
        look += 1;
      }
      const followedByParen = look < end && chars[look] === '(';
      const followedByColon =
        look < end && chars[look] === ':' && (prevNonWs === '{' || prevNonWs === ',');

      let kind: TokenKind = 'plain';
      if (afterSinglePipe) {
        afterSinglePipe = false;
        kind = 'function';
      } else if (prevIsDot) {
        kind = followedByParen ? 'function' : 'property';
      } else if (
        ANGULAR_EXPR_KEYWORDS.has(word) ||
        (isControlFlowHeader && CONTROL_FLOW_HEADER_KEYWORDS.has(word)) ||
        (isStructural && STRUCTURAL_KEYWORDS.has(word))
      ) {
        kind = 'keyword';
      } else if (word.startsWith('$')) {
        kind = followedByParen ? 'function' : 'property';
      } else if (followedByParen) {
        kind = 'function';
      } else if (followedByColon) {
        kind = 'property';
      } else if (/^[A-Z]/.test(word)) {
        kind = 'type';
      }
      pushSpan(spans, s + colOffset, i + colOffset, kind);
      continue;
    }
    if (ch === '|') {
      if (i + 1 < end && chars[i + 1] === '|') {
        afterSinglePipe = false;
        pushSpan(spans, i + colOffset, i + 2 + colOffset, 'operator');
        i += 2;
      } else {
        afterSinglePipe = true;
        pushSpan(spans, i + colOffset, i + 1 + colOffset, 'operator');
        i += 1;
      }
      continue;
    }
    afterSinglePipe = false;
    if (/[+\-*/%=!<>&^~?:]/.test(ch)) {
      pushSpan(spans, i + colOffset, i + 1 + colOffset, 'operator');
    }
    i += 1;
  }
}

function emitAngularAttrName(
  chars: readonly string[],
  start: number,
  end: number,
  colOffset: number,
  spans: HighlightSpan[],
): { readonly isExpr: boolean; readonly isStructural: boolean } {
  const len = end - start;
  if (
    len >= 4 &&
    chars[start] === '[' &&
    chars[start + 1] === '(' &&
    chars[end - 2] === ')' &&
    chars[end - 1] === ']'
  ) {
    pushSpan(spans, start + colOffset, start + 2 + colOffset, 'operator');
    pushSpan(spans, start + 2 + colOffset, end - 2 + colOffset, 'property');
    pushSpan(spans, end - 2 + colOffset, end + colOffset, 'operator');
    return { isExpr: true, isStructural: false };
  }
  if (
    len >= 2 &&
    ((chars[start] === '[' && chars[end - 1] === ']') ||
      (chars[start] === '(' && chars[end - 1] === ')'))
  ) {
    pushSpan(spans, start + colOffset, start + 1 + colOffset, 'operator');
    if (end - 1 > start + 1) {
      pushSpan(spans, start + 1 + colOffset, end - 1 + colOffset, 'property');
    }
    pushSpan(spans, end - 1 + colOffset, end + colOffset, 'operator');
    return { isExpr: true, isStructural: false };
  }
  if (len >= 2 && chars[start] === '*') {
    pushSpan(spans, start + colOffset, start + 1 + colOffset, 'operator');
    pushSpan(spans, start + 1 + colOffset, end + colOffset, 'property');
    return { isExpr: true, isStructural: true };
  }
  if (len >= 2 && chars[start] === '#') {
    pushSpan(spans, start + colOffset, start + 1 + colOffset, 'operator');
    pushSpan(spans, start + 1 + colOffset, end + colOffset, 'property');
    return { isExpr: false, isStructural: false };
  }
  if (len >= 2 && chars[start] === '@') {
    pushSpan(spans, start + colOffset, end + colOffset, 'property');
    return { isExpr: true, isStructural: false };
  }
  const name = chars.slice(start, end).join('');
  if (name.startsWith('bind-') || name.startsWith('on-') || name.startsWith('bindon-')) {
    pushSpan(spans, start + colOffset, end + colOffset, 'property');
    return { isExpr: true, isStructural: false };
  }
  pushSpan(spans, start + colOffset, end + colOffset, 'number');
  return { isExpr: false, isStructural: false };
}

type ControlFlowKind = 'withHeader' | 'else' | 'bare' | 'let';

function matchAngularControlFlow(
  chars: readonly string[],
  atIdx: number,
): { readonly end: number; readonly kind: ControlFlowKind } | null {
  let end = atIdx + 1;
  while (end < chars.length && /^[A-Za-z]$/.test(chars[end] ?? '')) {
    end += 1;
  }
  if (end === atIdx + 1 || (end < chars.length && isIdentContinue(chars[end] ?? ''))) {
    return null;
  }
  const word = chars.slice(atIdx + 1, end).join('');
  if (
    word === 'if' ||
    word === 'for' ||
    word === 'switch' ||
    word === 'case' ||
    word === 'defer' ||
    word === 'placeholder' ||
    word === 'loading'
  ) {
    return { end, kind: 'withHeader' };
  }
  if (word === 'else') return { end, kind: 'else' };
  if (word === 'empty' || word === 'default' || word === 'error') return { end, kind: 'bare' };
  if (word === 'let') return { end, kind: 'let' };
  return null;
}

export function tokenizeAngularTemplateLineInMemory(
  line: string,
  initialState: AngularTemplateScanState,
  colOffset = 0,
): { readonly spans: HighlightSpan[]; readonly nextState: AngularTemplateScanState } {
  const chars = Array.from(line);
  const len = chars.length;
  const spans: HighlightSpan[] = [];
  let state = initialState;
  let i = 0;

  while (i < len) {
    if (state.kind === 'htmlComment') {
      const start = i;
      while (i < len) {
        if (chars[i] === '-' && chars[i + 1] === '-' && chars[i + 2] === '>') {
          i += 3;
          state = TEXT_STATE;
          break;
        }
        i += 1;
      }
      pushSpan(spans, start + colOffset, i + colOffset, 'comment');
      continue;
    }

    if (state.kind === 'interpolation') {
      const exprStart = i;
      const { nextIdx, closed } = scanUntilDoubleBraceClose(chars, i);
      const exprEnd = closed ? nextIdx - 2 : nextIdx;
      if (exprEnd > exprStart) {
        tokenizeAngularExpr(chars, exprStart, exprEnd, colOffset, false, false, spans);
      }
      if (closed) {
        pushSpan(spans, exprEnd + colOffset, nextIdx + colOffset, 'operator');
        state = TEXT_STATE;
      }
      i = nextIdx;
      continue;
    }

    if (state.kind === 'controlFlowHeader') {
      let depth = state.parenDepth;
      const exprStart = i;
      let closed = false;
      while (i < len) {
        const ch = chars[i] ?? '';
        if (ch === "'" || ch === '"') {
          i = skipQuotedExprString(chars, i, ch);
          continue;
        }
        if (ch === '(') {
          depth += 1;
        } else if (ch === ')') {
          depth -= 1;
          if (depth === 0) {
            if (i > exprStart) {
              tokenizeAngularExpr(chars, exprStart, i, colOffset, true, false, spans);
            }
            pushSpan(spans, i + colOffset, i + 1 + colOffset, 'operator');
            i += 1;
            state = TEXT_STATE;
            closed = true;
            break;
          }
        }
        i += 1;
      }
      if (!closed) {
        if (i > exprStart) {
          tokenizeAngularExpr(chars, exprStart, i, colOffset, true, false, spans);
        }
        state = { kind: 'controlFlowHeader', parenDepth: depth };
      }
      continue;
    }

    if (state.kind === 'letStatement') {
      const exprStart = i;
      let closed = false;
      while (i < len) {
        const ch = chars[i] ?? '';
        if (ch === "'" || ch === '"') {
          i = skipQuotedExprString(chars, i, ch);
          continue;
        }
        if (ch === ';') {
          if (i > exprStart) {
            tokenizeAngularExpr(chars, exprStart, i, colOffset, true, false, spans);
          }
          pushSpan(spans, i + colOffset, i + 1 + colOffset, 'operator');
          i += 1;
          state = TEXT_STATE;
          closed = true;
          break;
        }
        i += 1;
      }
      if (!closed && i > exprStart) {
        tokenizeAngularExpr(chars, exprStart, i, colOffset, true, false, spans);
      }
      continue;
    }

    if (state.kind === 'attrQuotedString') {
      const quote = state.quote;
      let segStart = i;
      let closed = false;
      while (i < len) {
        const ch = chars[i] ?? '';
        if (ch === quote) {
          i += 1;
          pushSpan(spans, segStart + colOffset, i + colOffset, 'string');
          state = { kind: 'openTag', pendingExprAttr: false, pendingStructural: false };
          closed = true;
          break;
        }
        if (ch === '{' && chars[i + 1] === '{') {
          if (i > segStart) {
            pushSpan(spans, segStart + colOffset, i + colOffset, 'string');
          }
          pushSpan(spans, i + colOffset, i + 2 + colOffset, 'operator');
          i += 2;
          const exprStart = i;
          const res = scanUntilDoubleBraceClose(chars, i);
          const exprEnd = res.closed ? res.nextIdx - 2 : res.nextIdx;
          if (exprEnd > exprStart) {
            tokenizeAngularExpr(chars, exprStart, exprEnd, colOffset, false, false, spans);
          }
          if (res.closed) {
            pushSpan(spans, exprEnd + colOffset, res.nextIdx + colOffset, 'operator');
          }
          i = res.nextIdx;
          segStart = i;
          continue;
        }
        i += 1;
      }
      if (!closed && i > segStart) {
        pushSpan(spans, segStart + colOffset, i + colOffset, 'string');
      }
      continue;
    }

    if (state.kind === 'attrBoundExpr') {
      const { quote, structural } = state;
      const exprStart = i;
      let closed = false;
      while (i < len) {
        const ch = chars[i] ?? '';
        if (ch === '\\' && i + 1 < len) {
          i += 2;
          continue;
        }
        if (ch === quote) {
          if (i > exprStart) {
            tokenizeAngularExpr(chars, exprStart, i, colOffset, false, structural, spans);
          }
          pushSpan(spans, i + colOffset, i + 1 + colOffset, 'operator');
          i += 1;
          state = { kind: 'openTag', pendingExprAttr: false, pendingStructural: false };
          closed = true;
          break;
        }
        if ((ch === "'" || ch === '"') && ch !== quote) {
          i = skipQuotedExprString(chars, i, ch);
          continue;
        }
        i += 1;
      }
      if (!closed && i > exprStart) {
        tokenizeAngularExpr(chars, exprStart, i, colOffset, false, structural, spans);
      }
      continue;
    }

    if (state.kind === 'openTag') {
      let pendingExprAttr = state.pendingExprAttr;
      let pendingStructural = state.pendingStructural;
      while (i < len) {
        const ch = chars[i] ?? '';
        if (/\s/.test(ch)) {
          i += 1;
          continue;
        }
        if (ch === '>') {
          pushSpan(spans, i + colOffset, i + 1 + colOffset, 'keyword');
          i += 1;
          state = TEXT_STATE;
          break;
        }
        if ((ch === '/' || ch === '?') && chars[i + 1] === '>') {
          pushSpan(spans, i + colOffset, i + 2 + colOffset, 'keyword');
          i += 2;
          state = TEXT_STATE;
          break;
        }
        if (ch === '=') {
          pushSpan(spans, i + colOffset, i + 1 + colOffset, 'operator');
          i += 1;
          continue;
        }
        if (ch === '"' || ch === "'") {
          if (pendingExprAttr) {
            pushSpan(spans, i + colOffset, i + 1 + colOffset, 'operator');
            i += 1;
            state = { kind: 'attrBoundExpr', quote: ch, structural: pendingStructural };
          } else {
            pushSpan(spans, i + colOffset, i + 1 + colOffset, 'string');
            i += 1;
            state = { kind: 'attrQuotedString', quote: ch };
          }
          break;
        }
        const attrStart = i;
        while (i < len && !/[\s=/>?"']/.test(chars[i] ?? '')) {
          i += 1;
        }
        if (i === attrStart) {
          i += 1;
          continue;
        }
        const attrInfo = emitAngularAttrName(chars, attrStart, i, colOffset, spans);
        pendingExprAttr = attrInfo.isExpr;
        pendingStructural = attrInfo.isStructural;
        state = { kind: 'openTag', pendingExprAttr, pendingStructural };
      }
      continue;
    }

    // Text state
    const ch = chars[i] ?? '';
    if (ch === '<' && chars[i + 1] === '!' && chars[i + 2] === '-' && chars[i + 3] === '-') {
      const start = i;
      i += 4;
      state = { kind: 'htmlComment' };
      while (i < len) {
        if (chars[i] === '-' && chars[i + 1] === '-' && chars[i + 2] === '>') {
          i += 3;
          state = TEXT_STATE;
          break;
        }
        i += 1;
      }
      pushSpan(spans, start + colOffset, i + colOffset, 'comment');
      continue;
    }

    if (ch === '{' && chars[i + 1] === '{') {
      pushSpan(spans, i + colOffset, i + 2 + colOffset, 'operator');
      i += 2;
      state = { kind: 'interpolation' };
      continue;
    }

    if (ch === '@' && (i === 0 || !isIdentContinue(chars[i - 1] ?? ''))) {
      const cf = matchAngularControlFlow(chars, i);
      if (cf) {
        pushSpan(spans, i + colOffset, cf.end + colOffset, 'keyword');
        i = cf.end;
        if (cf.kind === 'let') {
          state = { kind: 'letStatement' };
        } else if (cf.kind === 'else') {
          let look = i;
          while (look < len && chars[look] === ' ') look += 1;
          if (
            chars[look] === 'i' &&
            chars[look + 1] === 'f' &&
            (look + 2 >= len || !isIdentContinue(chars[look + 2] ?? ''))
          ) {
            pushSpan(spans, look + colOffset, look + 2 + colOffset, 'keyword');
            i = look + 2;
            let p = i;
            while (p < len && chars[p] === ' ') p += 1;
            if (chars[p] === '(') {
              pushSpan(spans, p + colOffset, p + 1 + colOffset, 'operator');
              i = p + 1;
              state = { kind: 'controlFlowHeader', parenDepth: 1 };
            }
          }
        } else if (cf.kind === 'withHeader') {
          let p = i;
          while (p < len && chars[p] === ' ') p += 1;
          if (chars[p] === '(') {
            pushSpan(spans, p + colOffset, p + 1 + colOffset, 'operator');
            i = p + 1;
            state = { kind: 'controlFlowHeader', parenDepth: 1 };
          }
        }
        continue;
      }
    }

    if (ch === '{' || ch === '}') {
      pushSpan(spans, i + colOffset, i + 1 + colOffset, 'operator');
      i += 1;
      continue;
    }

    if (ch === '<') {
      const openStart = i;
      let p = i + 1;
      if (chars[p] === '/' || chars[p] === '!' || chars[p] === '?') {
        p += 1;
      }
      const nameStart = p;
      if (p < len && /^[A-Za-z_]$/.test(chars[p] ?? '')) {
        while (p < len && /^[A-Za-z0-9_:-]$/.test(chars[p] ?? '')) {
          p += 1;
        }
      }
      if (p > nameStart) {
        pushSpan(spans, openStart + colOffset, p + colOffset, 'keyword');
        i = p;
        state = { kind: 'openTag', pendingExprAttr: false, pendingStructural: false };
        continue;
      }
    }

    if (ch === '&') {
      let p = i + 1;
      if (chars[p] === '#') {
        p += 1;
        if (chars[p] === 'x' || chars[p] === 'X') {
          p += 1;
          while (p < len && /^[0-9A-Fa-f]$/.test(chars[p] ?? '')) p += 1;
        } else {
          while (p < len && /^[0-9]$/.test(chars[p] ?? '')) p += 1;
        }
      } else {
        while (p < len && /^[A-Za-z0-9]$/.test(chars[p] ?? '')) p += 1;
      }
      if (p > i + 1 && chars[p] === ';') {
        pushSpan(spans, i + colOffset, p + 1 + colOffset, 'type');
        i = p + 1;
        continue;
      }
    }

    i += 1;
  }

  return { spans, nextState: state };
}

/** Detects Angular `@Component({ template: `...`, styles: `...` | [`...`] })` regions in TS/JS. */
export function detectAngularEmbeddedRegionsInMemory(
  lines: readonly string[],
  language: LanguageId,
): readonly AngularEmbeddedRegion[] {
  if (language !== 'typeScript' && language !== 'javaScript') {
    return [];
  }
  const text = lines.join('\n');
  if (!text.includes('@Component')) {
    return [];
  }
  const chars = Array.from(text);
  const len = chars.length;
  const regions: AngularEmbeddedRegion[] = [];
  let row = 0;
  let col = 0;
  let i = 0;
  let braceDepth = 0;
  let bracketDepth = 0;
  let awaitingComponentBrace = false;
  let componentObjDepth: number | null = null;
  let componentPropKind: AngularEmbeddedRegionKind | null = null;
  let stylesArrayDepth: number | null = null;

  const advance = (count: number): void => {
    const target = Math.min(len, i + count);
    while (i < target) {
      if (chars[i] === '\n') {
        row += 1;
        col = 0;
      } else {
        col += 1;
      }
      i += 1;
    }
  };

  while (i < len) {
    const ch = chars[i] ?? '';
    if (ch === '/' && chars[i + 1] === '/') {
      advance(2);
      while (i < len && chars[i] !== '\n') advance(1);
      continue;
    }
    if (ch === '/' && chars[i + 1] === '*') {
      advance(2);
      while (i < len) {
        if (chars[i] === '*' && chars[i + 1] === '/') {
          advance(2);
          break;
        }
        advance(1);
      }
      continue;
    }
    if (ch === '@') {
      advance(1);
      const start = i;
      while (i < len && isIdentContinue(chars[i] ?? '')) advance(1);
      const name = chars.slice(start, i).join('');
      if (name === 'Component') {
        awaitingComponentBrace = true;
      }
      continue;
    }
    if (isIdentStart(ch)) {
      const start = i;
      while (i < len && isIdentContinue(chars[i] ?? '')) advance(1);
      const ident = chars.slice(start, i).join('');
      if (componentObjDepth === braceDepth && stylesArrayDepth === null) {
        let look = i;
        while (look < len && /\s/.test(chars[look] ?? '')) look += 1;
        if (chars[look] === ':') {
          if (ident === 'template') componentPropKind = 'angularTemplate';
          else if (ident === 'styles') componentPropKind = 'css';
        }
      }
      continue;
    }
    if (ch === '`' || ch === '"' || ch === "'") {
      const quote = ch;
      const activeKind = stylesArrayDepth !== null ? 'css' : componentPropKind;
      if (stylesArrayDepth === null) {
        componentPropKind = null;
      }
      const startRow = row;
      const startCol = col;
      advance(1);
      const contentStartRow = row;
      const contentStartCol = col;
      while (i < len) {
        if (chars[i] === '\\' && i + 1 < len) {
          advance(2);
          continue;
        }
        if (chars[i] === quote) {
          break;
        }
        advance(1);
      }
      const contentEndRow = row;
      const contentEndCol = col;
      if (i < len && chars[i] === quote) {
        advance(1);
      }
      const endRow = row;
      const endCol = col;
      if (activeKind) {
        regions.push({
          kind: activeKind,
          startRow,
          startCol,
          contentStartRow,
          contentStartCol,
          contentEndRow,
          contentEndCol,
          endRow,
          endCol,
        });
      }
      continue;
    }
    if (ch === '{') {
      braceDepth += 1;
      if (awaitingComponentBrace) {
        componentObjDepth = braceDepth;
        awaitingComponentBrace = false;
      }
    } else if (ch === '}') {
      if (componentObjDepth === braceDepth) {
        componentObjDepth = null;
        componentPropKind = null;
        stylesArrayDepth = null;
      }
      braceDepth = Math.max(0, braceDepth - 1);
    } else if (ch === '[') {
      bracketDepth += 1;
      if (componentPropKind === 'css') {
        stylesArrayDepth = bracketDepth;
        componentPropKind = null;
      }
    } else if (ch === ']') {
      if (stylesArrayDepth === bracketDepth) {
        stylesArrayDepth = null;
      }
      bracketDepth = Math.max(0, bracketDepth - 1);
    } else if (ch === ',' && stylesArrayDepth === null) {
      componentPropKind = null;
    } else if (ch === ';') {
      awaitingComponentBrace = false;
      componentPropKind = null;
    }
    advance(1);
  }
  return regions;
}

export function isAngularHtmlBufferInMemory(
  pathOrTitle: string,
  lines: readonly string[],
  startIdx: number,
  targetRows: number,
): boolean {
  const lower = pathOrTitle.toLowerCase();
  if (
    lower.endsWith('.component.html') ||
    lower.endsWith('.page.html') ||
    lower.endsWith('.dialog.html') ||
    lower.endsWith('.modal.html')
  ) {
    return true;
  }
  const from = Math.max(0, startIdx - 32);
  const to = Math.min(lines.length, startIdx + targetRows + 32);
  for (let i = from; i < to; i += 1) {
    const l = lines[i] ?? '';
    if (
      l.includes('{{') ||
      l.includes('@if') ||
      l.includes('@for') ||
      l.includes('@switch') ||
      l.includes('@defer') ||
      l.includes('@let ') ||
      l.includes('[attr.') ||
      l.includes('[class.') ||
      l.includes('[style.') ||
      l.includes(']=') ||
      l.includes(')=') ||
      l.includes('*ng')
    ) {
      return true;
    }
  }
  return false;
}

export function overlayAngularRegionsOnLineInMemory(
  line: string,
  row: number,
  baseSpans: readonly HighlightSpan[],
  regions: readonly {
    readonly region: AngularEmbeddedRegion;
    state: AngularTemplateScanState;
  }[],
  highlightCssSlice: (slice: string) => readonly HighlightSpan[],
): HighlightSpan[] {
  const chars = Array.from(line);
  const lineLen = chars.length;
  const exclusions: Array<readonly [number, number]> = [];
  const injected: HighlightSpan[] = [];

  for (const active of regions) {
    const reg = active.region;
    if (row < reg.startRow || row > reg.endRow) {
      continue;
    }
    const exStart = row === reg.startRow ? Math.min(reg.startCol, lineLen) : 0;
    const exEnd = row === reg.endRow ? Math.min(reg.endCol, lineLen) : lineLen;
    if (exStart < exEnd) {
      exclusions.push([exStart, exEnd]);
    }
    if (row === reg.startRow && reg.startCol < reg.contentStartCol) {
      const end = Math.min(reg.contentStartCol, lineLen);
      if (reg.startCol < end) {
        pushSpan(injected, reg.startCol, end, 'string');
      }
    }
    if (row >= reg.contentStartRow && row <= reg.contentEndRow) {
      const sCol = row === reg.contentStartRow ? Math.min(reg.contentStartCol, lineLen) : 0;
      const eCol = row === reg.contentEndRow ? Math.min(reg.contentEndCol, lineLen) : lineLen;
      if (sCol < eCol) {
        const slice = chars.slice(sCol, eCol).join('');
        if (reg.kind === 'angularTemplate') {
          const res = tokenizeAngularTemplateLineInMemory(slice, active.state, sCol);
          active.state = res.nextState;
          injected.push(...res.spans);
        } else {
          for (const cssSpan of highlightCssSlice(slice)) {
            pushSpan(injected, cssSpan.startCol + sCol, cssSpan.endCol + sCol, cssSpan.tokenKind);
          }
        }
      }
    }
    if (row === reg.endRow && reg.contentEndCol < reg.endCol) {
      const start = Math.min(reg.contentEndCol, lineLen);
      const end = Math.min(reg.endCol, lineLen);
      if (start < end) {
        pushSpan(injected, start, end, 'string');
      }
    }
  }

  exclusions.sort((a, b) => a[0] - b[0] || a[1] - b[1]);
  const out: HighlightSpan[] = [];
  for (const span of baseSpans) {
    let cursor = span.startCol;
    for (const [exS, exE] of exclusions) {
      if (exE <= cursor) continue;
      if (exS >= span.endCol) break;
      if (exS > cursor) {
        out.push({ startCol: cursor, endCol: exS, tokenKind: span.tokenKind });
      }
      cursor = Math.min(exE, span.endCol);
      if (cursor >= span.endCol) break;
    }
    if (cursor < span.endCol) {
      out.push({ startCol: cursor, endCol: span.endCol, tokenKind: span.tokenKind });
    }
  }
  out.push(...injected);
  out.sort((a, b) => a.startCol - b.startCol || a.endCol - b.endCol);
  const merged: HighlightSpan[] = [];
  for (const span of out) {
    pushSpan(merged, span.startCol, span.endCol, span.tokenKind);
  }
  return merged;
}

export function clipSpansToViewport(
  rawSpans: readonly HighlightSpan[],
  firstCol: number,
  visibleCols: number,
): HighlightSpan[] {
  const colEnd = firstCol + visibleCols;
  const clipped: HighlightSpan[] = [];
  for (const span of rawSpans) {
    if (span.endCol <= firstCol || span.startCol >= colEnd) continue;
    const s = Math.max(span.startCol, firstCol) - firstCol;
    const e = Math.min(span.endCol, colEnd) - firstCol;
    if (s < e) {
      clipped.push({ startCol: s, endCol: e, tokenKind: span.tokenKind });
    }
  }
  return clipped;
}
