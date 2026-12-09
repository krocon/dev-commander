import { BatchTextEdit, EditorPosition, IndentStyle } from './editor-backend.models';

export interface SnippetContextInput {
  readonly baseIndent: string;
  readonly filePath?: string | null;
  readonly currentLine?: string | null;
  readonly selectedText?: string | null;
  readonly clipboard?: string | null;
  readonly currentYear?: string | null;
  readonly currentMonth?: string | null;
  readonly currentDate?: string | null;
}

export interface SnippetOffsetRange {
  readonly startOffset: number;
  readonly endOffset: number;
}

export interface ParsedSnippetTabstopGroup {
  readonly index: number;
  readonly ranges: readonly SnippetOffsetRange[];
  readonly defaultText: string;
  readonly choices: readonly string[];
}

export interface ParsedSnippetResult {
  readonly expandedText: string;
  readonly tabstops: readonly ParsedSnippetTabstopGroup[];
}

export interface SnippetPosRange {
  readonly start: EditorPosition;
  readonly end: EditorPosition;
}

export interface ActiveSnippetGroup {
  readonly index: number;
  readonly ranges: readonly SnippetPosRange[];
  readonly choices: readonly string[];
}

export interface ActiveSnippetSession {
  readonly groups: readonly ActiveSnippetGroup[];
  readonly activeGroupIdx: number;
  readonly bounds: SnippetPosRange;
}

function defaultDateParts(): { year: string; month: string; date: string } {
  const now = new Date();
  return {
    year: String(now.getFullYear()),
    month: String(now.getMonth() + 1).padStart(2, '0'),
    date: String(now.getDate()).padStart(2, '0'),
  };
}

function resolveSnippetVariable(name: string, ctx: SnippetContextInput): string | null {
  const filePath = ctx.filePath ?? '';
  const normalized = filePath.replace(/\\/g, '/');
  const lastSlash = normalized.lastIndexOf('/');
  const fileName = lastSlash >= 0 ? normalized.slice(lastSlash + 1) : normalized;
  const dotIdx = fileName.lastIndexOf('.');
  const fileBase = dotIdx > 0 ? fileName.slice(0, dotIdx) : fileName;
  const dir = lastSlash > 0 ? normalized.slice(0, lastSlash) : '';
  const dates = defaultDateParts();

  switch (name) {
    case 'TM_FILENAME':
      return fileName;
    case 'TM_FILENAME_BASE':
      return fileBase;
    case 'TM_DIRECTORY':
      return dir;
    case 'TM_FILEPATH':
      return filePath;
    case 'TM_CURRENT_LINE':
      return ctx.currentLine ?? '';
    case 'TM_SELECTED_TEXT':
      return ctx.selectedText ?? '';
    case 'CLIPBOARD':
      return ctx.clipboard ?? '';
    case 'CURRENT_YEAR':
      return ctx.currentYear ?? dates.year;
    case 'CURRENT_MONTH':
      return ctx.currentMonth ?? dates.month;
    case 'CURRENT_DATE':
      return ctx.currentDate ?? dates.date;
    default:
      return null;
  }
}

/**
 * Full LSP 3.17 / TextMate snippet parser (mirrors `crates/dc-editor-core/src/snippets.rs`).
 */
export function parseSnippetClient(
  body: string,
  context: SnippetContextInput,
  indentStyle: IndentStyle = { useTabs: false, size: 2 },
): ParsedSnippetResult {
  const normalized = body.replace(/\r\n/g, '\n').replace(/\r/g, '\n');
  const chars = Array.from(normalized);
  const indentUnit = indentStyle.useTabs ? '\t' : ' '.repeat(Math.max(1, indentStyle.size));
  const baseIndentLen = Array.from(context.baseIndent).length;
  const indentUnitLen = Array.from(indentUnit).length;

  let pos = 0;
  let out = '';
  let charLen = 0;
  const groups = new Map<
    number,
    { ranges: SnippetOffsetRange[]; defaultText: string; choices: string[] }
  >();

  const peek = (): string | undefined => chars[pos];

  const pushChar = (ch: string): void => {
    if (ch === '\n') {
      out += '\n';
      charLen += 1;
      if (context.baseIndent.length > 0) {
        out += context.baseIndent;
        charLen += baseIndentLen;
      }
    } else if (ch === '\t') {
      out += indentUnit;
      charLen += indentUnitLen;
    } else {
      out += ch;
      charLen += 1;
    }
  };

  const pushStr = (s: string): void => {
    for (const ch of s) {
      pushChar(ch);
    }
  };

  const recordTabstop = (
    index: number,
    startOffset: number,
    endOffset: number,
    defaultText: string,
    choices: string[],
  ): void => {
    let entry = groups.get(index);
    if (!entry) {
      entry = { ranges: [], defaultText: '', choices: [] };
      groups.set(index, entry);
    }
    entry.ranges.push({ startOffset, endOffset });
    if (!entry.defaultText && defaultText) {
      entry.defaultText = defaultText;
    }
    if (entry.choices.length === 0 && choices.length > 0) {
      entry.choices = choices;
    }
  };

  const readUint = (): number | null => {
    const start = pos;
    while (pos < chars.length && /^[0-9]$/.test(chars[pos] ?? '')) {
      pos += 1;
    }
    if (pos === start) return null;
    return Number.parseInt(chars.slice(start, pos).join(''), 10);
  };

  const readIdent = (): string => {
    const start = pos;
    while (pos < chars.length && /^[A-Za-z0-9_]$/.test(chars[pos] ?? '')) {
      pos += 1;
    }
    return chars.slice(start, pos).join('');
  };

  const readChoices = (): string[] => {
    const choices: string[] = [];
    let current = '';
    while (pos < chars.length) {
      const ch = chars[pos] ?? '';
      if (ch === '\\' && pos + 1 < chars.length) {
        const next = chars[pos + 1] ?? '';
        if (next === ',' || next === '|' || next === '\\') {
          current += next;
          pos += 2;
          continue;
        }
      }
      if (ch === ',') {
        choices.push(current);
        current = '';
        pos += 1;
        continue;
      }
      if (ch === '|') {
        choices.push(current);
        pos += 1;
        if (peek() === '}') {
          pos += 1;
        }
        break;
      }
      current += ch;
      pos += 1;
    }
    return choices;
  };

  const skipUntilClosingBrace = (): void => {
    let depth = 1;
    while (pos < chars.length) {
      const ch = chars[pos] ?? '';
      if (ch === '\\') {
        pos = Math.min(chars.length, pos + 2);
        continue;
      }
      pos += 1;
      if (ch === '{') depth += 1;
      else if (ch === '}') {
        depth -= 1;
        if (depth === 0) return;
      }
    }
  };

  const tryParseBraced = (): boolean => {
    const first = peek();
    if (!first) return false;

    if (/^[0-9]$/.test(first)) {
      const num = readUint();
      if (num === null) return false;
      const sep = peek();
      if (sep === '}') {
        pos += 1;
        const start = charLen;
        const mirrored = groups.get(num)?.defaultText ?? '';
        if (mirrored) pushStr(mirrored);
        recordTabstop(num, start, charLen, mirrored, []);
        return true;
      }
      if (sep === ':') {
        pos += 1;
        const start = charLen;
        const outStart = out.length;
        parseUntil('}');
        const defText = out.slice(outStart);
        recordTabstop(num, start, charLen, defText, []);
        return true;
      }
      if (sep === '|') {
        pos += 1;
        const choices = readChoices();
        const firstChoice = choices[0] ?? '';
        const start = charLen;
        pushStr(firstChoice);
        recordTabstop(num, start, charLen, firstChoice, choices);
        return true;
      }
      return false;
    }

    if (/^[A-Za-z_]$/.test(first)) {
      const varName = readIdent();
      const sep = peek();
      if (sep === '}') {
        pos += 1;
        const val = resolveSnippetVariable(varName, context);
        if (val !== null) pushStr(val);
        return true;
      }
      if (sep === ':') {
        pos += 1;
        const val = resolveSnippetVariable(varName, context);
        if (val) {
          skipUntilClosingBrace();
          pushStr(val);
        } else {
          parseUntil('}');
        }
        return true;
      }
      return false;
    }

    return false;
  };

  const tryParseDollar = (): boolean => {
    const next = peek();
    if (!next) return false;
    if (/^[0-9]$/.test(next)) {
      const num = readUint();
      if (num === null) return false;
      const start = charLen;
      const mirrored = groups.get(num)?.defaultText ?? '';
      if (mirrored) pushStr(mirrored);
      recordTabstop(num, start, charLen, mirrored, []);
      return true;
    }
    if (/^[A-Za-z_]$/.test(next)) {
      const varName = readIdent();
      const val = resolveSnippetVariable(varName, context);
      if (val !== null) {
        pushStr(val);
        return true;
      }
      return false;
    }
    if (next === '{') {
      pos += 1;
      return tryParseBraced();
    }
    return false;
  };

  const parseUntil = (stopChar: string | null): void => {
    while (pos < chars.length) {
      const ch = chars[pos] ?? '';
      if (stopChar !== null && ch === stopChar) {
        pos += 1;
        return;
      }
      if (ch === '\\') {
        const next = chars[pos + 1];
        if (
          next &&
          (next === '$' || next === '}' || next === '\\' || next === ',' || next === '|')
        ) {
          pos += 2;
          pushChar(next);
          continue;
        }
        pos += 1;
        pushChar('\\');
        continue;
      }
      if (ch === '$') {
        const saved = pos;
        pos += 1;
        if (tryParseDollar()) {
          continue;
        }
        pos = saved + 1;
        pushChar('$');
        continue;
      }
      pos += 1;
      pushChar(ch);
    }
  };

  parseUntil(null);

  if (!groups.has(0)) {
    groups.set(0, {
      ranges: [{ startOffset: charLen, endOffset: charLen }],
      defaultText: '',
      choices: [],
    });
  }

  const sortedKeys = [...groups.keys()].filter((k) => k !== 0).sort((a, b) => a - b);
  sortedKeys.push(0);

  const tabstops: ParsedSnippetTabstopGroup[] = sortedKeys.map((index) => {
    const g = groups.get(index)!;
    return {
      index,
      ranges: g.ranges,
      defaultText: g.defaultText,
      choices: g.choices,
    };
  });

  return { expandedText: out, tabstops };
}

/**
 * Expands a snippet body into clean code for documentation preview without mutating any buffer.
 */
export function previewSnippetExpanded(body: string): string {
  return parseSnippetClient(body, { baseIndent: '' }).expandedText;
}

/**
 * Advances a 1-based Unicode scalar `EditorPosition` by `scalarOffset` characters inside `text`.
 */
export function advancePositionByTextOffset(
  origin: EditorPosition,
  text: string,
  scalarOffset: number,
): EditorPosition {
  let line = origin.line;
  let col = origin.column;
  let count = 0;
  for (const ch of text) {
    if (count >= scalarOffset) {
      break;
    }
    if (ch === '\n') {
      line += 1;
      col = 1;
    } else {
      col += 1;
    }
    count += 1;
  }
  return { line, column: col };
}

export function comparePositions(a: EditorPosition, b: EditorPosition): number {
  if (a.line !== b.line) return a.line - b.line;
  return a.column - b.column;
}

export function isPositionInRange(pos: EditorPosition, range: SnippetPosRange): boolean {
  return comparePositions(pos, range.start) >= 0 && comparePositions(pos, range.end) <= 0;
}

/**
 * Builds an `ActiveSnippetSession` anchored at `insertOrigin` in the document.
 */
export function buildActiveSnippetSession(
  insertOrigin: EditorPosition,
  parsed: ParsedSnippetResult,
): ActiveSnippetSession | null {
  if (parsed.tabstops.length === 0) {
    return null;
  }
  const endPos = advancePositionByTextOffset(
    insertOrigin,
    parsed.expandedText,
    Array.from(parsed.expandedText).length,
  );
  const groups: ActiveSnippetGroup[] = parsed.tabstops.map((group) => ({
    index: group.index,
    choices: group.choices,
    ranges: group.ranges.map((r) => ({
      start: advancePositionByTextOffset(insertOrigin, parsed.expandedText, r.startOffset),
      end: advancePositionByTextOffset(insertOrigin, parsed.expandedText, r.endOffset),
    })),
  }));

  // If the only tabstop is `$0` (no interactive `$1..$N`), no lingering session is needed.
  if (groups.length === 1 && groups[0]?.index === 0) {
    return null;
  }

  return {
    groups,
    activeGroupIdx: 0,
    bounds: { start: insertOrigin, end: endPos },
  };
}

/**
 * Converts a 1-based `EditorPosition` into a 0-based Unicode scalar offset inside `fullText`.
 */
function posToScalarOffset(fullText: string, pos: EditorPosition): number {
  let line = 1;
  let col = 1;
  let offset = 0;
  for (const ch of fullText) {
    if (line > pos.line || (line === pos.line && col >= pos.column)) {
      return offset;
    }
    if (ch === '\n') {
      line += 1;
      col = 1;
    } else {
      col += 1;
    }
    offset += 1;
  }
  return offset;
}

function scalarOffsetToPos(fullText: string, targetOffset: number): EditorPosition {
  let line = 1;
  let col = 1;
  let offset = 0;
  for (const ch of fullText) {
    if (offset >= targetOffset) {
      return { line, column: col };
    }
    if (ch === '\n') {
      line += 1;
      col = 1;
    } else {
      col += 1;
    }
    offset += 1;
  }
  return { line, column: col };
}

interface OffsetEdit {
  readonly start: number;
  readonly end: number;
  readonly newText: string;
  readonly insertedLen: number;
}

function mapOffsetThroughEdits(
  offset: number,
  editsAsc: readonly OffsetEdit[],
  biasRight: boolean,
): number {
  let delta = 0;
  for (const edit of editsAsc) {
    if (edit.end < offset) {
      delta += edit.insertedLen - (edit.end - edit.start);
    } else if (edit.start > offset) {
      break;
    } else if (edit.start === offset && edit.end === offset) {
      if (biasRight) {
        delta += edit.insertedLen;
      }
    } else if (offset === edit.start) {
      if (biasRight && edit.start === edit.end) {
        delta += edit.insertedLen;
      }
    } else if (offset === edit.end) {
      delta += edit.insertedLen - (edit.end - edit.start);
    } else {
      // Inside replaced span
      return edit.start + delta + (biasRight ? edit.insertedLen : 0);
    }
  }
  return Math.max(0, offset + delta);
}

/**
 * Synchronously replaces every mirrored occurrence of the active tabstop group with `replacementText`
 * (or applies an incremental edit inside the active tabstop range) and returns both the atomic
 * `BatchTextEdit[]` and the updated `ActiveSnippetSession` with every tabstop range shifted.
 */
export function replaceActiveTabstopText(
  session: ActiveSnippetSession,
  fullText: string,
  replacementText: string,
): {
  readonly edits: readonly BatchTextEdit[];
  readonly primaryIndex: number;
  readonly nextSession: ActiveSnippetSession;
} {
  const activeGroup = session.groups[session.activeGroupIdx];
  if (!activeGroup || activeGroup.ranges.length === 0) {
    return { edits: [], primaryIndex: 0, nextSession: session };
  }

  const insertedLen = Array.from(replacementText).length;
  const offsetEdits: OffsetEdit[] = activeGroup.ranges
    .map((r) => ({
      start: posToScalarOffset(fullText, r.start),
      end: posToScalarOffset(fullText, r.end),
      newText: replacementText,
      insertedLen,
    }))
    .sort((a, b) => a.start - b.start || a.end - b.end);

  const chars = Array.from(fullText);
  const mutatedChars = [...chars];
  for (let i = offsetEdits.length - 1; i >= 0; i -= 1) {
    const e = offsetEdits[i]!;
    mutatedChars.splice(e.start, e.end - e.start, ...Array.from(e.newText));
  }
  const nextText = mutatedChars.join('');

  const remapRange = (r: SnippetPosRange, isActiveMember: boolean): SnippetPosRange => {
    const oldStart = posToScalarOffset(fullText, r.start);
    const oldEnd = posToScalarOffset(fullText, r.end);
    if (isActiveMember) {
      const idx = offsetEdits.findIndex((e) => e.start === oldStart && e.end === oldEnd);
      if (idx >= 0) {
        let shift = 0;
        for (let k = 0; k < idx; k += 1) {
          const prev = offsetEdits[k]!;
          shift += prev.insertedLen - (prev.end - prev.start);
        }
        const newStart = oldStart + shift;
        return {
          start: scalarOffsetToPos(nextText, newStart),
          end: scalarOffsetToPos(nextText, newStart + insertedLen),
        };
      }
    }
    const mappedStart = mapOffsetThroughEdits(oldStart, offsetEdits, false);
    const mappedEnd = mapOffsetThroughEdits(oldEnd, offsetEdits, true);
    return {
      start: scalarOffsetToPos(nextText, mappedStart),
      end: scalarOffsetToPos(nextText, Math.max(mappedStart, mappedEnd)),
    };
  };

  const nextGroups: ActiveSnippetGroup[] = session.groups.map((g, idx) => ({
    index: g.index,
    choices: g.choices,
    ranges: g.ranges.map((r) => remapRange(r, idx === session.activeGroupIdx)),
  }));

  const nextBounds = remapRange(session.bounds, false);
  const edits: BatchTextEdit[] = activeGroup.ranges.map((r) => ({
    start: r.start,
    end: r.end,
    newText: replacementText,
  }));

  return {
    edits,
    primaryIndex: 0,
    nextSession: {
      groups: nextGroups,
      activeGroupIdx: session.activeGroupIdx,
      bounds: nextBounds,
    },
  };
}

/**
 * Extracts the current text inside `range` from `fullText`.
 */
export function sliceTextInPosRange(fullText: string, range: SnippetPosRange): string {
  const start = posToScalarOffset(fullText, range.start);
  const end = posToScalarOffset(fullText, range.end);
  return Array.from(fullText).slice(Math.min(start, end), Math.max(start, end)).join('');
}

/**
 * Applies a single-caret edit (`insert`, `deleteBackward`, `deleteForward`) inside the primary
 * range of the active tabstop group and mirrors the resulting text across every mirrored range
 * of that group!
 */
export function editActiveTabstopMirrored(
  session: ActiveSnippetSession,
  fullText: string,
  caretAnchor: EditorPosition,
  caretHead: EditorPosition,
  kind: 'insert' | 'deleteBackward' | 'deleteForward',
  insertedText = '',
): {
  readonly edits: readonly BatchTextEdit[];
  readonly primaryIndex: number;
  readonly nextCaret: EditorPosition;
  readonly nextSession: ActiveSnippetSession;
} | null {
  const activeGroup = session.groups[session.activeGroupIdx];
  const primaryRange = activeGroup?.ranges[0];
  if (!activeGroup || !primaryRange) {
    return null;
  }
  const lo = comparePositions(caretAnchor, caretHead) <= 0 ? caretAnchor : caretHead;
  const hi = comparePositions(caretAnchor, caretHead) <= 0 ? caretHead : caretAnchor;
  if (!isPositionInRange(lo, primaryRange) || !isPositionInRange(hi, primaryRange)) {
    return null;
  }

  const rangeStartOff = posToScalarOffset(fullText, primaryRange.start);
  const rangeEndOff = posToScalarOffset(fullText, primaryRange.end);
  const selStartRel = Math.max(0, posToScalarOffset(fullText, lo) - rangeStartOff);
  const selEndRel = Math.max(selStartRel, posToScalarOffset(fullText, hi) - rangeStartOff);

  const curChars = Array.from(fullText).slice(rangeStartOff, rangeEndOff);
  let nextChars: string[];
  let caretRelAfter: number;

  if (kind === 'insert') {
    const insChars = Array.from(insertedText);
    nextChars = [...curChars.slice(0, selStartRel), ...insChars, ...curChars.slice(selEndRel)];
    caretRelAfter = selStartRel + insChars.length;
  } else if (kind === 'deleteBackward') {
    if (selEndRel > selStartRel) {
      nextChars = [...curChars.slice(0, selStartRel), ...curChars.slice(selEndRel)];
      caretRelAfter = selStartRel;
    } else if (selStartRel > 0) {
      nextChars = [...curChars.slice(0, selStartRel - 1), ...curChars.slice(selStartRel)];
      caretRelAfter = selStartRel - 1;
    } else {
      return null;
    }
  } else {
    if (selEndRel > selStartRel) {
      nextChars = [...curChars.slice(0, selStartRel), ...curChars.slice(selEndRel)];
      caretRelAfter = selStartRel;
    } else if (selStartRel < curChars.length) {
      nextChars = [...curChars.slice(0, selStartRel), ...curChars.slice(selStartRel + 1)];
      caretRelAfter = selStartRel;
    } else {
      return null;
    }
  }

  const replacementText = nextChars.join('');
  const result = replaceActiveTabstopText(session, fullText, replacementText);
  const nextPrimaryRange = result.nextSession.groups[result.nextSession.activeGroupIdx]?.ranges[0];
  const nextCaret = nextPrimaryRange
    ? advancePositionByTextOffset(nextPrimaryRange.start, replacementText, caretRelAfter)
    : primaryRange.start;

  return {
    edits: result.edits,
    primaryIndex: result.primaryIndex,
    nextCaret,
    nextSession: result.nextSession,
  };
}
