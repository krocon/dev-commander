import { Caret, EditorPosition, LanguageId } from './editor-backend.api';

export interface SelectionRect {
  readonly startCol: number;
  readonly widthCols: number;
  readonly extendsToLineEnd: boolean;
}

/**
 * Splits a string into Unicode scalar code points (`char` equivalents matching Rust `dc-editor-core`).
 */
export function toCodePoints(text: string): string[] {
  return Array.from(text);
}

/**
 * Returns the Unicode scalar count (matching Rust `str::chars().count()`).
 */
export function codePointLength(text: string): number {
  let count = 0;
  for (let i = 0; i < text.length; i += 1) {
    const code = text.charCodeAt(i);
    if (code >= 0xd800 && code <= 0xdbff && i + 1 < text.length) {
      const next = text.charCodeAt(i + 1);
      if (next >= 0xdc00 && next <= 0xdfff) {
        i += 1;
      }
    }
    count += 1;
  }
  return count;
}

/**
 * Slices `text` by 0-based Unicode scalar indices `[startCp, endCp)`.
 */
export function sliceCodePoints(text: string, startCp: number, endCp?: number): string {
  const s = Math.max(0, startCp);
  if (endCp !== undefined && endCp <= s) {
    return '';
  }
  let cp = 0;
  let utf16Start = text.length;
  let utf16End = text.length;
  for (let i = 0; i < text.length;) {
    if (cp === s) {
      utf16Start = i;
    }
    if (endCp !== undefined && cp === endCp) {
      utf16End = i;
      break;
    }
    const code = text.charCodeAt(i);
    const step =
      code >= 0xd800 &&
      code <= 0xdbff &&
      i + 1 < text.length &&
      text.charCodeAt(i + 1) >= 0xdc00 &&
      text.charCodeAt(i + 1) <= 0xdfff
        ? 2
        : 1;
    i += step;
    cp += 1;
  }
  if (cp <= s) {
    return '';
  }
  return text.slice(utf16Start, utf16End);
}

/**
 * Converts a 0-based Unicode scalar index into a UTF-16 code-unit index in `text`.
 */
export function codePointToUtf16Index(text: string, cpIndex: number): number {
  if (cpIndex <= 0) {
    return 0;
  }
  let cp = 0;
  let i = 0;
  while (i < text.length && cp < cpIndex) {
    const code = text.charCodeAt(i);
    i +=
      code >= 0xd800 &&
      code <= 0xdbff &&
      i + 1 < text.length &&
      text.charCodeAt(i + 1) >= 0xdc00 &&
      text.charCodeAt(i + 1) <= 0xdfff
        ? 2
        : 1;
    cp += 1;
  }
  return i;
}

/**
 * Returns the visual monospace column width of a single Unicode code point (tabs, wide CJK/emoji = 2).
 */
export function codePointVisualWidth(ch: string, visualCol: number, tabSize = 2): number {
  if (ch === '\t') {
    const step = Math.max(1, tabSize);
    return step - (visualCol % step);
  }
  const cp = ch.codePointAt(0) ?? 0;
  // Wide CJK Unified Ideographs, Fullwidth forms, and astral Emoji ranges
  if (
    cp >= 0x1f300 ||
    (cp >= 0x1100 && cp <= 0x115f) ||
    (cp >= 0x2e80 && cp <= 0xa4cf && cp !== 0x303f) ||
    (cp >= 0xac00 && cp <= 0xd7a3) ||
    (cp >= 0xf900 && cp <= 0xfaff) ||
    (cp >= 0xfe10 && cp <= 0xfe6f) ||
    (cp >= 0xff00 && cp <= 0xff60) ||
    (cp >= 0xffe0 && cp <= 0xffe6)
  ) {
    return 2;
  }
  return 1;
}

export interface BracketColorInfo {
  readonly col: number;
  readonly depth: number;
  readonly unmatched: boolean;
}

export interface MatchingBracketResult {
  readonly open: EditorPosition;
  readonly close: EditorPosition;
}

export interface PostfixResult {
  readonly replaceStartCol: number;
  readonly replacement: string;
  readonly caretOffset: number;
  readonly description: string;
}

/**
 * Measures the exact rendered pixel width of a monospace character in the active editor font.
 * Falls back cleanly to `fontSize * 0.602` in headless/jsdom environments.
 */
export function measureMonospaceCharWidth(fontFamily: string, fontSizePx: number): number {
  const isJsdom = typeof navigator !== 'undefined' && /jsdom/i.test(navigator.userAgent);
  if (typeof document !== 'undefined' && !isJsdom) {
    const canvas = document.createElement('canvas');
    const ctx = canvas.getContext('2d');
    if (ctx) {
      ctx.font = `${fontSizePx}px ${fontFamily}`;
      const measured = ctx.measureText('MMMMMMMMMM').width / 10;
      if (Number.isFinite(measured) && measured > 2) {
        return measured;
      }
    }
  }
  return fontSizePx * 0.602;
}

/**
 * Converts a visual pixel offset inside a code line into a 1-based Unicode scalar column
 * (matching Rust `EditorPosition.column`), honoring horizontal scroll (`firstCol`),
 * tab stop width, wide characters (emojis/CJK), and optional virtual space.
 */
export function pixelOffsetToColumn(
  offsetX: number,
  lineText: string,
  firstCol: number,
  charWidthPx: number,
  tabSize = 2,
  virtualSpace = false,
): number {
  const safeWidth = Math.max(4, charWidthPx);
  const clampedX = Math.max(0, offsetX);
  const targetVisualCol = clampedX / safeWidth;

  let visualCol = 0;
  let cpIdx = 0;
  for (const ch of lineText) {
    const advance = codePointVisualWidth(ch, visualCol, tabSize);
    if (targetVisualCol < visualCol + advance * 0.5) {
      return firstCol + cpIdx + 1;
    }
    visualCol += advance;
    cpIdx += 1;
  }

  if (virtualSpace) {
    const extraCols = Math.max(0, Math.round(targetVisualCol - visualCol));
    return firstCol + cpIdx + extraCols + 1;
  }
  return firstCol + cpIdx + 1;
}

/**
 * Converts a 0-based visible Unicode scalar column inside `lineText` into visual monospace cell offset.
 */
export function charColToVisualCol(lineText: string, col0: number, tabSize = 2): number {
  if (col0 <= 0) {
    return 0;
  }
  let visual = 0;
  let cp = 0;
  for (const ch of lineText) {
    if (cp >= col0) {
      break;
    }
    visual += codePointVisualWidth(ch, visual, tabSize);
    cp += 1;
  }
  return visual;
}

export function compareEditorPos(a: EditorPosition, b: EditorPosition): number {
  return a.line !== b.line ? a.line - b.line : a.column - b.column;
}

export function isPositionInsideSelection(pos: EditorPosition, carets: readonly Caret[]): boolean {
  for (const caret of carets) {
    if (caret.anchor.line === caret.head.line && caret.anchor.column === caret.head.column) {
      continue;
    }
    const [start, end] =
      compareEditorPos(caret.anchor, caret.head) <= 0
        ? [caret.anchor, caret.head]
        : [caret.head, caret.anchor];
    if (compareEditorPos(pos, start) >= 0 && compareEditorPos(pos, end) < 0) {
      return true;
    }
  }
  return false;
}

/**
 * Computes rendered selection highlight rectangles for a single visible line across all carets.
 */
export function computeLineSelectionRects(
  lineNumber: number,
  lineText: string,
  firstCol: number,
  carets: readonly Caret[],
  tabSize = 2,
): SelectionRect[] {
  const rects: SelectionRect[] = [];
  const visibleLen = codePointLength(lineText);

  for (const caret of carets) {
    if (caret.anchor.line === caret.head.line && caret.anchor.column === caret.head.column) {
      continue;
    }
    const [start, end] =
      compareEditorPos(caret.anchor, caret.head) <= 0
        ? [caret.anchor, caret.head]
        : [caret.head, caret.anchor];
    if (lineNumber < start.line || lineNumber > end.line) {
      continue;
    }

    const startChar0 = lineNumber === start.line ? Math.max(0, start.column - 1 - firstCol) : 0;
    const endChar0 = lineNumber === end.line ? Math.max(0, end.column - 1 - firstCol) : visibleLen;
    const extendsToLineEnd = lineNumber < end.line;

    const clampedStart = Math.max(0, Math.min(startChar0, visibleLen));
    const clampedEnd = Math.max(clampedStart, Math.min(endChar0, visibleLen));
    const visualStart = charColToVisualCol(lineText, clampedStart, tabSize);
    const visualEnd = charColToVisualCol(lineText, clampedEnd, tabSize);
    const widthCols = Math.max(
      extendsToLineEnd ? 1 : 0,
      visualEnd - visualStart + (extendsToLineEnd ? 1 : 0),
    );

    if (widthCols > 0) {
      rects.push({
        startCol: visualStart,
        widthCols,
        extendsToLineEnd,
      });
    }
  }
  return rects;
}

/**
 * Computes word boundaries (1-based Unicode scalar columns) around `col1` on `lineText`.
 */
export function findWordBoundsAt(
  lineText: string,
  col1: number,
): { readonly startCol: number; readonly endCol: number } {
  const chars = toCodePoints(lineText);
  const len = chars.length;
  if (len === 0) {
    return { startCol: 1, endCol: 1 };
  }
  let idx = Math.max(0, Math.min(col1 - 1, len - 1));
  const isWord = (ch: string): boolean => /[A-Za-z0-9_$]/.test(ch);
  const isSpace = (ch: string): boolean => /\s/.test(ch);

  if (!isWord(chars[idx] ?? '') && idx > 0 && isWord(chars[idx - 1] ?? '')) {
    idx -= 1;
  }

  const ch = chars[idx] ?? '';
  const pred = isWord(ch)
    ? isWord
    : isSpace(ch)
      ? isSpace
      : (c: string) => !isWord(c) && !isSpace(c);
  let start = idx;
  let end = idx + 1;
  while (start > 0 && pred(chars[start - 1] ?? '')) {
    start -= 1;
  }
  while (end < len && pred(chars[end] ?? '')) {
    end += 1;
  }
  return { startCol: start + 1, endCol: end + 1 };
}

/**
 * Computes 6-level bracket pair colorization per line while skipping strings and line comments.
 */
export function computeBracketColorMap(
  lines: readonly { readonly lineNumber: number; readonly text: string }[],
): Map<number, Map<number, BracketColorInfo>> {
  const result = new Map<number, Map<number, BracketColorInfo>>();
  const stack: {
    readonly ch: string;
    readonly line: number;
    readonly col: number;
    readonly depth: number;
  }[] = [];

  const matchesOpen = (open: string, close: string): boolean =>
    (open === '(' && close === ')') ||
    (open === '[' && close === ']') ||
    (open === '{' && close === '}');

  const put = (line: number, col: number, depth: number, unmatched: boolean): void => {
    let lineMap = result.get(line);
    if (!lineMap) {
      lineMap = new Map<number, BracketColorInfo>();
      result.set(line, lineMap);
    }
    lineMap.set(col, { col, depth: depth % 6, unmatched });
  };

  for (const line of lines) {
    const text = line.text;
    let quote: string | null = null;
    for (let i = 0; i < text.length; i += 1) {
      const ch = text[i] ?? '';
      const next = text[i + 1] ?? '';
      if (quote) {
        if (ch === '\\') {
          i += 1;
          continue;
        }
        if (ch === quote) {
          quote = null;
        }
        continue;
      }
      if (ch === '/' && next === '/') {
        break;
      }
      if (ch === '"' || ch === "'" || ch === '`') {
        quote = ch;
        continue;
      }
      if (ch === '(' || ch === '[' || ch === '{') {
        const depth = stack.length % 6;
        stack.push({ ch, line: line.lineNumber, col: i, depth });
        put(line.lineNumber, i, depth, false);
      } else if (ch === ')' || ch === ']' || ch === '}') {
        const top = stack[stack.length - 1];
        if (top && matchesOpen(top.ch, ch)) {
          stack.pop();
          put(line.lineNumber, i, top.depth, false);
        } else {
          put(line.lineNumber, i, 0, true);
        }
      }
    }
  }

  for (const leftover of stack) {
    put(leftover.line, leftover.col, leftover.depth, true);
  }
  return result;
}

/**
 * Finds the matching bracket position if caret sits on or immediately after a bracket character.
 */
export function findMatchingBracketInLines(
  lines: readonly string[],
  pos: EditorPosition,
): MatchingBracketResult | null {
  const lineIdx = pos.line - 1;
  const line = lines[lineIdx];
  if (line === undefined) {
    return null;
  }

  const pairs: Record<string, string> = { '(': ')', '[': ']', '{': '}' };
  const revPairs: Record<string, string> = { ')': '(', ']': '[', '}': '{' };

  const candidates = [pos.column - 1, pos.column - 2];
  let anchorCol = -1;
  let ch = '';
  for (const c of candidates) {
    if (c >= 0 && c < line.length && (line[c] in pairs || line[c] in revPairs)) {
      anchorCol = c;
      ch = line[c] ?? '';
      break;
    }
  }
  if (anchorCol < 0) {
    return null;
  }

  if (ch in pairs) {
    const closeCh = pairs[ch] ?? '';
    let depth = 0;
    for (let li = lineIdx; li < lines.length; li += 1) {
      const cur = lines[li] ?? '';
      const startC = li === lineIdx ? anchorCol : 0;
      for (let ci = startC; ci < cur.length; ci += 1) {
        if (cur[ci] === ch) depth += 1;
        else if (cur[ci] === closeCh) {
          depth -= 1;
          if (depth === 0) {
            return {
              open: { line: lineIdx + 1, column: anchorCol + 1 },
              close: { line: li + 1, column: ci + 1 },
            };
          }
        }
      }
    }
  } else if (ch in revPairs) {
    const openCh = revPairs[ch] ?? '';
    let depth = 0;
    for (let li = lineIdx; li >= 0; li -= 1) {
      const cur = lines[li] ?? '';
      const startC = li === lineIdx ? anchorCol : cur.length - 1;
      for (let ci = startC; ci >= 0; ci -= 1) {
        if (cur[ci] === ch) depth += 1;
        else if (cur[ci] === openCh) {
          depth -= 1;
          if (depth === 0) {
            return {
              open: { line: li + 1, column: ci + 1 },
              close: { line: lineIdx + 1, column: anchorCol + 1 },
            };
          }
        }
      }
    }
  }

  return null;
}

/**
 * WebStorm-style Postfix Completion engine for JS/TS, Rust, and Python (`expr.log`, `expr.print`, `expr.if`, `expr.for`, `expr.dbg`, etc.).
 */
export function expandPostfixClient(linePrefix: string, lang: LanguageId): PostfixResult | null {
  const match = /^(\s*)(.+?)\.([a-zA-Z]+)$/.exec(linePrefix);
  if (!match) {
    return null;
  }
  const indent = match[1] ?? '';
  const expr = (match[2] ?? '').trim();
  const trigger = match[3] ?? '';
  if (!expr) {
    return null;
  }
  const replaceStartCol = indent.length + 1;

  if (lang === 'java') {
    const escapedExpr = expr.replace(/\\/g, '\\\\').replace(/"/g, '\\"');
    const negated = expr.startsWith('!') ? expr.slice(1) : `!${expr}`;
    switch (trigger) {
      case 'sout':
        return {
          replaceStartCol,
          replacement: `System.out.println(${expr});`,
          caretOffset: 0,
          description: 'Print expression with System.out.println',
        };
      case 'soutv':
        return {
          replaceStartCol,
          replacement: `System.out.println("${escapedExpr} = " + ${expr});`,
          caretOffset: 0,
          description: 'Print expression name and value',
        };
      case 'souf':
        return {
          replaceStartCol,
          replacement: `System.out.printf("%s%n", ${expr});`,
          caretOffset: 0,
          description: 'Format expression with System.out.printf',
        };
      case 'serr':
        return {
          replaceStartCol,
          replacement: `System.err.println(${expr});`,
          caretOffset: 0,
          description: 'Print expression to stderr',
        };
      case 'var':
        return {
          replaceStartCol,
          replacement: `var value = ${expr};`,
          caretOffset: 0,
          description: 'Introduce local var variable',
        };
      case 'field':
        return {
          replaceStartCol,
          replacement: `this.field = ${expr};`,
          caretOffset: 0,
          description: 'Assign expression to instance field',
        };
      case 'if':
        return {
          replaceStartCol,
          replacement: `if (${expr}) {\n${indent}    \n${indent}}`,
          caretOffset: 0,
          description: 'Wrap expression in if block',
        };
      case 'else':
        return {
          replaceStartCol,
          replacement: `if (${negated}) {\n${indent}    \n${indent}}`,
          caretOffset: 0,
          description: 'Wrap negated expression in if (!...) block',
        };
      case 'not':
        return {
          replaceStartCol,
          replacement: negated,
          caretOffset: 0,
          description: 'Negate boolean expression',
        };
      case 'null':
        return {
          replaceStartCol,
          replacement: `if (${expr} == null) {\n${indent}    \n${indent}}`,
          caretOffset: 0,
          description: 'Check if expression is null',
        };
      case 'nn':
        return {
          replaceStartCol,
          replacement: `if (${expr} != null) {\n${indent}    \n${indent}}`,
          caretOffset: 0,
          description: 'Check if expression is non-null',
        };
      case 'for':
        return {
          replaceStartCol,
          replacement: `for (var item : ${expr}) {\n${indent}    \n${indent}}`,
          caretOffset: 0,
          description: 'Iterate with enhanced for-each loop',
        };
      case 'fori':
        return {
          replaceStartCol,
          replacement: `for (int i = 0; i < ${expr}.size(); i++) {\n${indent}    \n${indent}}`,
          caretOffset: 0,
          description: 'Iterate with indexed for loop',
        };
      case 'forr':
        return {
          replaceStartCol,
          replacement: `for (int i = ${expr}.size() - 1; i >= 0; i--) {\n${indent}    \n${indent}}`,
          caretOffset: 0,
          description: 'Iterate in reverse with indexed for loop',
        };
      case 'return':
        return {
          replaceStartCol,
          replacement: `return ${expr};`,
          caretOffset: 0,
          description: 'Return expression',
        };
      case 'try':
        return {
          replaceStartCol,
          replacement: `try {\n${indent}    ${expr}\n${indent}} catch (Exception e) {\n${indent}    \n${indent}}`,
          caretOffset: 0,
          description: 'Wrap expression in try / catch',
        };
      case 'opt':
        return {
          replaceStartCol,
          replacement: `Optional.ofNullable(${expr})`,
          caretOffset: 0,
          description: 'Wrap in Optional.ofNullable(...)',
        };
      case 'cast':
        return {
          replaceStartCol,
          replacement: `((Type) ${expr})`,
          caretOffset: 0,
          description: 'Cast expression to target type',
        };
      case 'inst':
        return {
          replaceStartCol,
          replacement: `if (${expr} instanceof Type value) {\n${indent}    \n${indent}}`,
          caretOffset: 0,
          description: 'Pattern-match with instanceof',
        };
      case 'synchronized':
        return {
          replaceStartCol,
          replacement: `synchronized (${expr}) {\n${indent}    \n${indent}}`,
          caretOffset: 0,
          description: 'Wrap expression in synchronized block',
        };
      case 'switch':
        return {
          replaceStartCol,
          replacement: `switch (${expr}) {\n${indent}    case value -> {}\n${indent}    default -> throw new IllegalStateException("Unexpected value: " + ${expr});\n${indent}}`,
          caretOffset: 0,
          description: 'Expand Java 21 switch expression',
        };
      case 'lambda':
        return {
          replaceStartCol,
          replacement: `() -> ${expr}`,
          caretOffset: 0,
          description: 'Wrap expression in lambda',
        };
      default:
        return null;
    }
  }

  if (lang === 'rust') {
    switch (trigger) {
      case 'dbg':
        return {
          replaceStartCol,
          replacement: `dbg!(${expr})`,
          caretOffset: 0,
          description: 'Wrap with dbg!(expr)',
        };
      case 'println':
        return {
          replaceStartCol,
          replacement: `println!("{:?}", ${expr});`,
          caretOffset: 0,
          description: 'Print debug value',
        };
      case 'if':
        return {
          replaceStartCol,
          replacement: `if ${expr} {\n${indent}    \n${indent}}`,
          caretOffset: 0,
          description: 'Wrap in if block',
        };
      case 'let':
        return {
          replaceStartCol,
          replacement: `let value = ${expr};`,
          caretOffset: 0,
          description: 'Bind to immutable let',
        };
      case 'letm':
        return {
          replaceStartCol,
          replacement: `let mut value = ${expr};`,
          caretOffset: 0,
          description: 'Bind to mutable let',
        };
      case 'some':
        return {
          replaceStartCol,
          replacement: `Some(${expr})`,
          caretOffset: 0,
          description: 'Wrap in Some(...)',
        };
      case 'ok':
        return {
          replaceStartCol,
          replacement: `Ok(${expr})`,
          caretOffset: 0,
          description: 'Wrap in Ok(...)',
        };
      case 'err':
        return {
          replaceStartCol,
          replacement: `Err(${expr})`,
          caretOffset: 0,
          description: 'Wrap in Err(...)',
        };
      case 'match':
        return {
          replaceStartCol,
          replacement: `match ${expr} {\n${indent}    _ => todo!(),\n${indent}}`,
          caretOffset: 0,
          description: 'Expand match expression',
        };
      case 'ref':
        return {
          replaceStartCol,
          replacement: `&${expr}`,
          caretOffset: 0,
          description: 'Borrow expression',
        };
      case 'box':
        return {
          replaceStartCol,
          replacement: `Box::new(${expr})`,
          caretOffset: 0,
          description: 'Heap allocate in Box',
        };
      default:
        return null;
    }
  }

  if (lang === 'typeScript' || lang === 'javaScript') {
    switch (trigger) {
      case 'log':
        return {
          replaceStartCol,
          replacement: `console.log(${expr});`,
          caretOffset: 0,
          description: 'Log expression to console',
        };
      case 'if':
        return {
          replaceStartCol,
          replacement: `if (${expr}) {\n${indent}  \n${indent}}`,
          caretOffset: 0,
          description: 'Wrap in if statement',
        };
      case 'else':
        return {
          replaceStartCol,
          replacement: `if (!(${expr})) {\n${indent}  \n${indent}}`,
          caretOffset: 0,
          description: 'Wrap in negated if',
        };
      case 'not':
        return {
          replaceStartCol,
          replacement: `!${expr}`,
          caretOffset: 0,
          description: 'Negate boolean expression',
        };
      case 'for':
        return {
          replaceStartCol,
          replacement: `for (const item of ${expr}) {\n${indent}  \n${indent}}`,
          caretOffset: 0,
          description: 'Iterate with for...of',
        };
      case 'fori':
        return {
          replaceStartCol,
          replacement: `for (let i = 0; i < ${expr}.length; i += 1) {\n${indent}  \n${indent}}`,
          caretOffset: 0,
          description: 'Indexed for loop',
        };
      case 'await':
        return {
          replaceStartCol,
          replacement: `await ${expr}`,
          caretOffset: 0,
          description: 'Await promise expression',
        };
      case 'return':
        return {
          replaceStartCol,
          replacement: `return ${expr};`,
          caretOffset: 0,
          description: 'Return expression',
        };
      case 'const':
        return {
          replaceStartCol,
          replacement: `const value = ${expr};`,
          caretOffset: 0,
          description: 'Extract const binding',
        };
      case 'let':
        return {
          replaceStartCol,
          replacement: `let value = ${expr};`,
          caretOffset: 0,
          description: 'Extract let binding',
        };
      case 'try':
        return {
          replaceStartCol,
          replacement: `try {\n${indent}  ${expr};\n${indent}} catch (err) {\n${indent}  console.error(err);\n${indent}}`,
          caretOffset: 0,
          description: 'Wrap in try/catch',
        };
      case 'typeof':
        return {
          replaceStartCol,
          replacement: `typeof ${expr}`,
          caretOffset: 0,
          description: 'Wrap with typeof',
        };
      case 'par':
        return {
          replaceStartCol,
          replacement: `(${expr})`,
          caretOffset: 0,
          description: 'Wrap in parentheses',
        };
      default:
        return null;
    }
  }

  if (lang === 'python') {
    switch (trigger) {
      case 'print':
        return {
          replaceStartCol,
          replacement: `print(${expr})`,
          caretOffset: 0,
          description: 'Wrap expression in print(...)',
        };
      case 'if':
        return {
          replaceStartCol,
          replacement: `if ${expr}:\n${indent}    `,
          caretOffset: 0,
          description: 'Wrap expression in if block',
        };
      case 'not':
        return {
          replaceStartCol,
          replacement: expr.startsWith('not ') ? expr.slice(4) : `not ${expr}`,
          caretOffset: 0,
          description: 'Negate boolean expression with not',
        };
      case 'for':
        return {
          replaceStartCol,
          replacement: `for item in ${expr}:\n${indent}    `,
          caretOffset: 0,
          description: 'Iterate with for..in',
        };
      case 'fori':
        return {
          replaceStartCol,
          replacement: `for i, item in enumerate(${expr}):\n${indent}    `,
          caretOffset: 0,
          description: 'Iterate with enumerate(...)',
        };
      case 'len':
        return {
          replaceStartCol,
          replacement: `len(${expr})`,
          caretOffset: 0,
          description: 'Wrap expression in len(...)',
        };
      case 'none':
      case 'isnone':
        return {
          replaceStartCol,
          replacement: `if ${expr} is None:\n${indent}    `,
          caretOffset: 0,
          description: 'Check if expression is None',
        };
      case 'notnull':
        return {
          replaceStartCol,
          replacement: `if ${expr} is not None:\n${indent}    `,
          caretOffset: 0,
          description: 'Check if expression is not None',
        };
      case 'return':
        return {
          replaceStartCol,
          replacement: `return ${expr}`,
          caretOffset: 0,
          description: 'Return expression from function',
        };
      case 'var':
        return {
          replaceStartCol,
          replacement: `value = ${expr}`,
          caretOffset: 0,
          description: 'Assign expression to local variable',
        };
      case 'await':
        return {
          replaceStartCol,
          replacement: `await ${expr}`,
          caretOffset: 0,
          description: 'Await coroutine expression',
        };
      case 'try':
        return {
          replaceStartCol,
          replacement: `try:\n${indent}    ${expr}\n${indent}except Exception as err:\n${indent}    `,
          caretOffset: 0,
          description: 'Wrap expression in try / except',
        };
      case 'with':
        return {
          replaceStartCol,
          replacement: `with ${expr} as ctx:\n${indent}    `,
          caretOffset: 0,
          description: 'Wrap context manager in with statement',
        };
      case 'list':
        return {
          replaceStartCol,
          replacement: `list(${expr})`,
          caretOffset: 0,
          description: 'Convert iterable to list(...)',
        };
      default:
        return null;
    }
  }

  return null;
}

/**
 * Returns the auto-closing pair partner for a typed opening character, respecting language rules.
 */
export function autoClosePartnerFor(ch: string, lang: LanguageId, nextChar: string): string | null {
  if (ch === "'" && lang === 'rust') {
    return null;
  }
  const map: Record<string, string> = {
    '(': ')',
    '[': ']',
    '{': '}',
    '"': '"',
    "'": "'",
    '`': '`',
  };
  const closing = map[ch];
  if (!closing) {
    return null;
  }
  if (nextChar && /[A-Za-z0-9_$]/.test(nextChar)) {
    return null;
  }
  return closing;
}

/**
 * Transforms text between common code identifier and prose casing styles.
 */
export function transformTextCase(
  text: string,
  mode: 'upper' | 'lower' | 'title' | 'camel' | 'pascal' | 'snake' | 'kebab' | 'screamingSnake',
): string {
  if (mode === 'upper') return text.toUpperCase();
  if (mode === 'lower') return text.toLowerCase();
  if (mode === 'title') {
    return text.replace(/\b\w/g, (m) => m.toUpperCase());
  }
  const words = text
    .replace(/([a-z0-9])([A-Z])/g, '$1 $2')
    .replace(/[_\-\s]+/g, ' ')
    .trim()
    .split(/\s+/)
    .filter(Boolean)
    .map((w) => w.toLowerCase());
  if (words.length === 0) return text;

  switch (mode) {
    case 'camel':
      return words.map((w, i) => (i === 0 ? w : w[0].toUpperCase() + w.slice(1))).join('');
    case 'pascal':
      return words.map((w) => w[0].toUpperCase() + w.slice(1)).join('');
    case 'snake':
      return words.join('_');
    case 'kebab':
      return words.join('-');
    case 'screamingSnake':
      return words.join('_').toUpperCase();
  }
}
