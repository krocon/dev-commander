import {
  codePointLength,
  codePointToUtf16Index,
  expandPostfixClient,
  sliceCodePoints,
  toCodePoints,
  transformTextCase,
} from '../editor-hit-test';
import {
  Caret,
  EditOperation,
  EditorPosition,
  EditorViewId,
  MoveDirection,
  MoveGranularity,
  ViewportFrame,
} from '../editor-backend.models';
import {
  MemoryBuffer,
  comparePos,
  offsetToPos,
  orderedCaret,
  posToOffset,
  splitLines,
} from './in-memory-syntax.helper';
import type { InMemoryEditorBackend } from './in-memory-editor.backend';

export async function setCaretInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  position: EditorPosition,
  viewId: EditorViewId = 'primary',
): Promise<ViewportFrame> {
  const buf = host.requireBuffer(bufferId);
  return host.withView(buf, viewId, () => {
    buf.lastCoalesce = null;
    host.pushCursorHistory(buf);
    const clamped = host.clampPosition(buf.text, position);
    buf.carets = [{ anchor: clamped, head: clamped }];
    return host.frameFromLastViewport(buf);
  });
}

export async function addCaretInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  position: EditorPosition,
  viewId: EditorViewId = 'primary',
): Promise<ViewportFrame> {
  const buf = host.requireBuffer(bufferId);
  return host.withView(buf, viewId, () => {
    buf.lastCoalesce = null;
    host.pushCursorHistory(buf);
    const clamped = host.clampPosition(buf.text, position);
    const exists = buf.carets.some(
      (c) => c.head.line === clamped.line && c.head.column === clamped.column,
    );
    if (!exists) {
      buf.carets = [...buf.carets, { anchor: clamped, head: clamped }].sort((a, b) =>
        comparePos(a.head, b.head),
      );
    }
    return host.frameFromLastViewport(buf);
  });
}

export async function toggleCaretInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  position: EditorPosition,
  viewId: EditorViewId = 'primary',
): Promise<ViewportFrame> {
  const buf = host.requireBuffer(bufferId);
  return host.withView(buf, viewId, () => {
    buf.lastCoalesce = null;
    host.pushCursorHistory(buf);
    const clamped = host.clampPosition(buf.text, position);
    const existingIdx = buf.carets.findIndex(
      (c) => c.head.line === clamped.line && c.head.column === clamped.column,
    );
    if (existingIdx >= 0 && buf.carets.length > 1) {
      buf.carets = buf.carets.filter((_, idx) => idx !== existingIdx);
    } else if (existingIdx < 0) {
      buf.carets = [...buf.carets, { anchor: clamped, head: clamped }].sort((a, b) =>
        comparePos(a.head, b.head),
      );
    }
    return host.frameFromLastViewport(buf);
  });
}

export async function setSelectionInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  anchor: EditorPosition,
  head: EditorPosition,
  viewId: EditorViewId = 'primary',
): Promise<ViewportFrame> {
  const buf = host.requireBuffer(bufferId);
  return host.withView(buf, viewId, () => {
    buf.lastCoalesce = null;
    host.pushCursorHistory(buf);
    buf.carets = [
      {
        anchor: host.clampPosition(buf.text, anchor),
        head: host.clampPosition(buf.text, head),
      },
    ];
    return host.frameFromLastViewport(buf);
  });
}

export async function setBlockSelectionInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  anchor: EditorPosition,
  head: EditorPosition,
  viewId: EditorViewId = 'primary',
): Promise<ViewportFrame> {
  const buf = host.requireBuffer(bufferId);
  return host.withView(buf, viewId, () => {
    buf.lastCoalesce = null;
    host.pushCursorHistory(buf);
    const lines = splitLines(buf.text);
    const minLine = Math.max(1, Math.min(anchor.line, head.line));
    const maxLine = Math.min(lines.length, Math.max(anchor.line, head.line));
    const minCol = Math.max(1, Math.min(anchor.column, head.column));
    const maxCol = Math.max(1, Math.max(anchor.column, head.column));
    const nextCarets: Caret[] = [];
    for (let line = minLine; line <= maxLine; line += 1) {
      const maxAllowed = codePointLength(lines[line - 1] ?? '') + 1;
      nextCarets.push({
        anchor: { line, column: Math.min(minCol, maxAllowed) },
        head: { line, column: Math.min(maxCol, maxAllowed) },
      });
    }
    if (nextCarets.length > 0) {
      buf.carets = nextCarets;
    }
    return host.frameFromLastViewport(buf);
  });
}

export async function clearSecondaryCaretsInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  viewId: EditorViewId = 'primary',
): Promise<ViewportFrame> {
  const buf = host.requireBuffer(bufferId);
  return host.withView(buf, viewId, () => {
    buf.lastCoalesce = null;
    host.pushCursorHistory(buf);
    const primary = buf.carets[0] ?? {
      anchor: { line: 1, column: 1 },
      head: { line: 1, column: 1 },
    };
    buf.carets = [primary];
    return host.frameFromLastViewport(buf);
  });
}

export async function undoCursorInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  viewId: EditorViewId = 'primary',
): Promise<ViewportFrame> {
  const buf = host.requireBuffer(bufferId);
  return host.withView(buf, viewId, () => {
    const prev = buf.cursorHistory.pop();
    if (prev && prev.length > 0) {
      buf.carets = prev;
    }
    return host.frameFromLastViewport(buf);
  });
}

export async function moveCaretsInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  direction: MoveDirection,
  granularity: MoveGranularity,
  extend = false,
  viewId: EditorViewId = 'primary',
): Promise<ViewportFrame> {
  const buf = host.requireBuffer(bufferId);
  return host.withView(buf, viewId, () => {
    buf.lastCoalesce = null;
    const lines = splitLines(buf.text);
    const totalLines = Math.max(1, lines.length);
    const hidden = host.computeHiddenLineSet(buf);
    const lineLen = (line1: number): number => codePointLength(lines[line1 - 1] ?? '');

    const nextVisibleLine = (fromLine: number, delta: -1 | 1): number => {
      let candidate = fromLine + delta;
      while (candidate >= 1 && candidate <= totalLines && hidden.has(candidate)) {
        candidate += delta;
      }
      if (candidate < 1 || candidate > totalLines) {
        return fromLine;
      }
      return candidate;
    };

    const stepWordLeft = (pos: EditorPosition, subword: boolean): EditorPosition => {
      const chars = toCodePoints(lines[pos.line - 1] ?? '');
      let col0 = Math.max(0, Math.min(pos.column - 1, chars.length));
      if (col0 === 0) {
        if (pos.line > 1) {
          const prevLine = nextVisibleLine(pos.line, -1);
          return { line: prevLine, column: lineLen(prevLine) + 1 };
        }
        return pos;
      }
      const isWord = (c: string): boolean => /[A-Za-z0-9_$]/.test(c);
      const isSpace = (c: string): boolean => /\s/.test(c);
      while (col0 > 0 && isSpace(chars[col0 - 1] ?? '')) {
        col0 -= 1;
      }
      if (col0 === 0) {
        return { line: pos.line, column: 1 };
      }
      if (subword && isWord(chars[col0 - 1] ?? '')) {
        col0 -= 1;
        while (col0 > 0 && isWord(chars[col0 - 1] ?? '')) {
          const cur = chars[col0] ?? '';
          const prev = chars[col0 - 1] ?? '';
          if (cur === '_' || (/[A-Z]/.test(cur) && /[a-z0-9]/.test(prev))) {
            break;
          }
          col0 -= 1;
        }
        return { line: pos.line, column: col0 + 1 };
      }
      const wordTarget = isWord(chars[col0 - 1] ?? '');
      while (
        col0 > 0 &&
        !isSpace(chars[col0 - 1] ?? '') &&
        isWord(chars[col0 - 1] ?? '') === wordTarget
      ) {
        col0 -= 1;
      }
      return { line: pos.line, column: col0 + 1 };
    };

    const stepWordRight = (pos: EditorPosition, subword: boolean): EditorPosition => {
      const chars = toCodePoints(lines[pos.line - 1] ?? '');
      let col0 = Math.max(0, Math.min(pos.column - 1, chars.length));
      if (col0 >= chars.length) {
        if (pos.line < totalLines) {
          const nextLine = nextVisibleLine(pos.line, 1);
          return { line: nextLine, column: 1 };
        }
        return pos;
      }
      const isWord = (c: string): boolean => /[A-Za-z0-9_$]/.test(c);
      const isSpace = (c: string): boolean => /\s/.test(c);
      if (subword && isWord(chars[col0] ?? '')) {
        col0 += 1;
        while (col0 < chars.length && isWord(chars[col0] ?? '')) {
          const cur = chars[col0] ?? '';
          const prev = chars[col0 - 1] ?? '';
          if (cur === '_' || (/[A-Z]/.test(cur) && /[a-z0-9]/.test(prev))) {
            break;
          }
          col0 += 1;
        }
        return { line: pos.line, column: col0 + 1 };
      }
      while (col0 < chars.length && isSpace(chars[col0] ?? '')) {
        col0 += 1;
      }
      if (col0 >= chars.length) {
        return { line: pos.line, column: col0 + 1 };
      }
      const wordTarget = isWord(chars[col0] ?? '');
      while (
        col0 < chars.length &&
        !isSpace(chars[col0] ?? '') &&
        isWord(chars[col0] ?? '') === wordTarget
      ) {
        col0 += 1;
      }
      return { line: pos.line, column: col0 + 1 };
    };

    const moved: Caret[] = buf.carets.map((caret) => {
      const hasSelection = comparePos(caret.anchor, caret.head) !== 0;
      const [selStart, selEnd] = orderedCaret(caret);
      let newHead: EditorPosition = { ...caret.head };
      let virtualCol: number | null = null;

      if (!extend && hasSelection && granularity === 'char') {
        if (direction === 'left') {
          return { anchor: selStart, head: selStart, virtualCol: null };
        }
        if (direction === 'right') {
          return { anchor: selEnd, head: selEnd, virtualCol: null };
        }
      }

      switch (direction) {
        case 'left': {
          if (granularity === 'word' || granularity === 'subword') {
            newHead = stepWordLeft(caret.head, granularity === 'subword');
          } else if (caret.head.column > 1) {
            newHead = { line: caret.head.line, column: caret.head.column - 1 };
          } else if (caret.head.line > 1) {
            const prevLine = nextVisibleLine(caret.head.line, -1);
            newHead = { line: prevLine, column: lineLen(prevLine) + 1 };
          }
          break;
        }
        case 'right': {
          const maxCol = lineLen(caret.head.line) + 1;
          if (granularity === 'word' || granularity === 'subword') {
            newHead = stepWordRight(caret.head, granularity === 'subword');
          } else if (caret.head.column < maxCol) {
            newHead = { line: caret.head.line, column: caret.head.column + 1 };
          } else if (caret.head.line < totalLines) {
            const nextLine = nextVisibleLine(caret.head.line, 1);
            newHead = { line: nextLine, column: 1 };
          }
          break;
        }
        case 'up': {
          const desiredCol = caret.virtualCol ?? caret.head.column;
          const targetLine = nextVisibleLine(caret.head.line, -1);
          if (targetLine === caret.head.line) {
            newHead = { line: 1, column: 1 };
          } else {
            newHead = {
              line: targetLine,
              column: Math.min(desiredCol, lineLen(targetLine) + 1),
            };
            virtualCol = desiredCol;
          }
          break;
        }
        case 'down': {
          const desiredCol = caret.virtualCol ?? caret.head.column;
          const targetLine = nextVisibleLine(caret.head.line, 1);
          if (targetLine === caret.head.line) {
            newHead = { line: totalLines, column: lineLen(totalLines) + 1 };
          } else {
            newHead = {
              line: targetLine,
              column: Math.min(desiredCol, lineLen(targetLine) + 1),
            };
            virtualCol = desiredCol;
          }
          break;
        }
        case 'lineStart': {
          const lineText = lines[caret.head.line - 1] ?? '';
          const firstNonWs = lineText.search(/\S/);
          const smartCol = firstNonWs >= 0 ? firstNonWs + 1 : 1;
          const targetCol = caret.head.column === smartCol ? 1 : smartCol;
          newHead = { line: caret.head.line, column: targetCol };
          break;
        }
        case 'lineEnd': {
          newHead = { line: caret.head.line, column: lineLen(caret.head.line) + 1 };
          break;
        }
        case 'docStart': {
          newHead = { line: 1, column: 1 };
          break;
        }
        case 'docEnd': {
          newHead = { line: totalLines, column: lineLen(totalLines) + 1 };
          break;
        }
      }

      return {
        anchor: extend ? caret.anchor : newHead,
        head: newHead,
        virtualCol,
      };
    });

    // Sort and merge overlapping carets while preserving distinct multi-cursors
    moved.sort((a, b) => comparePos(orderedCaret(a)[0], orderedCaret(b)[0]));
    const merged: Caret[] = [];
    for (const c of moved) {
      const prev = merged[merged.length - 1];
      if (prev) {
        const [ps, pe] = orderedCaret(prev);
        const [cs, ce] = orderedCaret(c);
        if (comparePos(cs, pe) < 0 || (comparePos(ps, cs) === 0 && comparePos(pe, ce) === 0)) {
          const end = comparePos(pe, ce) >= 0 ? pe : ce;
          merged[merged.length - 1] = { anchor: ps, head: end, virtualCol: c.virtualCol };
          continue;
        }
      }
      merged.push(c);
    }
    buf.carets = merged;
    return host.frameFromLastViewport(buf);
  });
}

export function runOperationSyncInMemory(
  host: InMemoryEditorBackend,
  buf: MemoryBuffer,
  operation: EditOperation,
): ViewportFrame {
  const selectionOnlyOps = new Set<EditOperation>([
    'selectAll',
    'addCursorAbove',
    'addCursorBelow',
    'addCursorsToLineEnds',
    'addNextOccurrence',
    'skipNextOccurrence',
    'selectAllOccurrences',
    'expandWordSelection',
  ]);
  if (buf.readOnly && !selectionOnlyOps.has(operation)) {
    return host.frameFromLastViewport(buf);
  }
  const lines = splitLines(buf.text);
  const selectedLineIndexes = host.selectedLineIndices(buf);
  const primary = buf.carets[0] ?? {
    anchor: { line: 1, column: 1 },
    head: { line: 1, column: 1 },
  };

  if (operation === 'selectAll') {
    host.pushCursorHistory(buf);
    const lastLine = lines.length;
    const lastCol = (lines[lastLine - 1]?.length ?? 0) + 1;
    buf.carets = [{ anchor: { line: 1, column: 1 }, head: { line: lastLine, column: lastCol } }];
    return host.frameFromLastViewport(buf);
  }

  if (operation === 'addCursorAbove' || operation === 'addCursorBelow') {
    host.pushCursorHistory(buf);
    const delta = operation === 'addCursorAbove' ? -1 : 1;
    const refCaret =
      delta < 0 ? buf.carets[0] : (buf.carets[buf.carets.length - 1] ?? buf.carets[0]);
    if (refCaret) {
      const nextLine = Math.max(1, Math.min(lines.length, refCaret.head.line + delta));
      if (nextLine !== refCaret.head.line) {
        const nextPos = host.clampPosition(buf.text, {
          line: nextLine,
          column: refCaret.head.column,
        });
        buf.carets = [...buf.carets, { anchor: nextPos, head: nextPos }].sort((a, b) =>
          comparePos(a.head, b.head),
        );
      }
    }
    return host.frameFromLastViewport(buf);
  }

  if (operation === 'addCursorsToLineEnds') {
    host.pushCursorHistory(buf);
    buf.carets = selectedLineIndexes.map((idx) => {
      const col = (lines[idx]?.length ?? 0) + 1;
      return { anchor: { line: idx + 1, column: col }, head: { line: idx + 1, column: col } };
    });
    return host.frameFromLastViewport(buf);
  }

  if (
    operation === 'addNextOccurrence' ||
    operation === 'skipNextOccurrence' ||
    operation === 'selectAllOccurrences'
  ) {
    host.pushCursorHistory(buf);
    const lastCaret = buf.carets[buf.carets.length - 1] ?? primary;
    const [sPos, ePos] = orderedCaret(lastCaret);
    let sOff = posToOffset(buf.text, sPos);
    let eOff = posToOffset(buf.text, ePos);
    if (sOff === eOff) {
      const frame = host.runOperationSync(buf, 'expandWordSelection');
      if (operation !== 'selectAllOccurrences') {
        return frame;
      }
      const updatedPrimary = buf.carets[0] ?? primary;
      const [ns, ne] = orderedCaret(updatedPrimary);
      sOff = posToOffset(buf.text, ns);
      eOff = posToOffset(buf.text, ne);
    }
    const needle = buf.text.slice(sOff, eOff);
    if (!needle) {
      return host.frameFromLastViewport(buf);
    }
    const allOffsets: number[] = [];
    let searchFrom = 0;
    while (searchFrom <= buf.text.length) {
      const found = buf.text.indexOf(needle, searchFrom);
      if (found < 0) break;
      allOffsets.push(found);
      searchFrom = found + Math.max(1, needle.length);
    }
    if (operation === 'selectAllOccurrences') {
      buf.carets = allOffsets.map((off) => ({
        anchor: offsetToPos(buf.text, off),
        head: offsetToPos(buf.text, off + needle.length),
      }));
    } else {
      const existingStarts = new Set(
        buf.carets.map((c) => posToOffset(buf.text, orderedCaret(c)[0])),
      );
      const nextOff =
        allOffsets.find((off) => off > sOff && !existingStarts.has(off)) ??
        allOffsets.find((off) => !existingStarts.has(off));
      if (nextOff !== undefined) {
        const nextCaret: Caret = {
          anchor: offsetToPos(buf.text, nextOff),
          head: offsetToPos(buf.text, nextOff + needle.length),
        };
        if (operation === 'skipNextOccurrence' && buf.carets.length > 0) {
          buf.carets = [...buf.carets.slice(0, -1), nextCaret];
        } else {
          buf.carets = [...buf.carets, nextCaret];
        }
      }
    }
    return host.frameFromLastViewport(buf);
  }

  if (operation === 'expandWordSelection') {
    const lineIdx = Math.max(0, Math.min(primary.head.line - 1, lines.length - 1));
    const line = lines[lineIdx] ?? '';
    const col0 = Math.max(0, Math.min(primary.head.column - 1, line.length));
    const [sPos, ePos] = orderedCaret(primary);
    const isEmpty = comparePos(sPos, ePos) === 0;
    let startCol = col0;
    let endCol = col0;
    if (isEmpty) {
      while (startCol > 0 && /[a-zA-Z0-9_$]/.test(line[startCol - 1] ?? '')) {
        startCol -= 1;
      }
      while (endCol < line.length && /[a-zA-Z0-9_$]/.test(line[endCol] ?? '')) {
        endCol += 1;
      }
    }
    if (startCol === endCol) {
      buf.carets = [
        {
          anchor: { line: lineIdx + 1, column: 1 },
          head: { line: lineIdx + 1, column: line.length + 1 },
        },
      ];
    } else {
      buf.carets = [
        {
          anchor: { line: lineIdx + 1, column: startCol + 1 },
          head: { line: lineIdx + 1, column: endCol + 1 },
        },
      ];
    }
    return host.frameFromLastViewport(buf);
  }

  host.pushSnapshot(buf);

  switch (operation) {
    case 'duplicateLine': {
      for (let i = selectedLineIndexes.length - 1; i >= 0; i -= 1) {
        const idx = selectedLineIndexes[i];
        if (idx !== undefined) {
          lines.splice(idx + 1, 0, lines[idx] ?? '');
        }
      }
      buf.text = lines.join('\n');
      break;
    }
    case 'joinLines': {
      const first = selectedLineIndexes[0] ?? 0;
      const last =
        selectedLineIndexes.length > 1
          ? (selectedLineIndexes[selectedLineIndexes.length - 1] ?? first)
          : Math.min(first + 1, lines.length - 1);
      if (last > first) {
        let joined = lines[first] ?? '';
        for (let i = first + 1; i <= last; i += 1) {
          const trimmed = (lines[i] ?? '').trimStart();
          if (trimmed) {
            joined = joined && !joined.endsWith(' ') ? `${joined} ${trimmed}` : joined + trimmed;
          }
        }
        lines.splice(first, last - first + 1, joined);
        buf.text = lines.join('\n');
      }
      break;
    }
    case 'toggleCase': {
      const [s, e] = orderedCaret(primary);
      const start = posToOffset(buf.text, s);
      const end = posToOffset(buf.text, e);
      if (start < end) {
        const slice = buf.text.slice(start, end);
        const toggled = /[a-z]/.test(slice) ? slice.toUpperCase() : slice.toLowerCase();
        buf.text = buf.text.slice(0, start) + toggled + buf.text.slice(end);
      }
      break;
    }
    case 'sortLinesAsc':
    case 'sortLinesDesc': {
      const asc = operation === 'sortLinesAsc';
      const hasRange = selectedLineIndexes.length > 1;
      const first = hasRange ? (selectedLineIndexes[0] ?? 0) : 0;
      const last = hasRange
        ? (selectedLineIndexes[selectedLineIndexes.length - 1] ?? lines.length - 1)
        : lines.length - 1;
      const slice = lines.slice(first, last + 1).sort((a, b) => {
        const cmp = a.toLowerCase().localeCompare(b.toLowerCase());
        return asc ? cmp : -cmp;
      });
      lines.splice(first, last - first + 1, ...slice);
      buf.text = lines.join('\n');
      break;
    }
    case 'reverseLines': {
      const hasRange = selectedLineIndexes.length > 1;
      const first = hasRange ? (selectedLineIndexes[0] ?? 0) : 0;
      const last = hasRange
        ? (selectedLineIndexes[selectedLineIndexes.length - 1] ?? lines.length - 1)
        : lines.length - 1;
      const slice = lines.slice(first, last + 1).reverse();
      lines.splice(first, last - first + 1, ...slice);
      buf.text = lines.join('\n');
      break;
    }
    case 'transposeLines': {
      const cur = Math.max(0, Math.min(primary.head.line - 1, lines.length - 1));
      if (lines.length >= 2) {
        const a = cur + 1 < lines.length ? cur : cur - 1;
        const b = a + 1;
        const tmp = lines[a] ?? '';
        lines[a] = lines[b] ?? '';
        lines[b] = tmp;
        buf.text = lines.join('\n');
      }
      break;
    }
    case 'indentLines': {
      const unit = buf.indentStyle.useTabs ? '\t' : ' '.repeat(Math.max(1, buf.indentStyle.size));
      const indented = new Set(selectedLineIndexes);
      for (const idx of selectedLineIndexes) {
        lines[idx] = unit + (lines[idx] ?? '');
      }
      buf.text = lines.join('\n');
      buf.carets = buf.carets.map((c) => ({
        anchor: indented.has(c.anchor.line - 1)
          ? { line: c.anchor.line, column: c.anchor.column + unit.length }
          : c.anchor,
        head: indented.has(c.head.line - 1)
          ? { line: c.head.line, column: c.head.column + unit.length }
          : c.head,
      }));
      break;
    }
    case 'unindentLines': {
      const tabWidth = Math.max(1, buf.indentStyle.size);
      const removedByLine = new Map<number, number>();
      for (const idx of selectedLineIndexes) {
        const line = lines[idx] ?? '';
        let remove = 0;
        if (line.startsWith('\t')) {
          remove = 1;
        } else {
          while (remove < tabWidth && line[remove] === ' ') {
            remove += 1;
          }
        }
        if (remove > 0) {
          lines[idx] = line.slice(remove);
          removedByLine.set(idx, remove);
        }
      }
      buf.text = lines.join('\n');
      buf.carets = buf.carets.map((c) => {
        const anchorDelta = removedByLine.get(c.anchor.line - 1) ?? 0;
        const headDelta = removedByLine.get(c.head.line - 1) ?? 0;
        return {
          anchor:
            anchorDelta > 0
              ? { line: c.anchor.line, column: Math.max(1, c.anchor.column - anchorDelta) }
              : c.anchor,
          head:
            headDelta > 0
              ? { line: c.head.line, column: Math.max(1, c.head.column - headDelta) }
              : c.head,
        };
      });
      break;
    }
    case 'convertIndentsToSpaces':
    case 'convertIndentsToTabs': {
      const toTabs = operation === 'convertIndentsToTabs';
      const tabWidth = Math.max(1, buf.indentStyle.size);
      for (let i = 0; i < lines.length; i += 1) {
        const line = lines[i] ?? '';
        const match = /^[\t ]+/.exec(line);
        if (!match) {
          continue;
        }
        const lead = match[0];
        let spaces = 0;
        for (const ch of lead) {
          spaces += ch === '\t' ? tabWidth : 1;
        }
        const nextLead = toTabs
          ? '\t'.repeat(Math.floor(spaces / tabWidth)) + ' '.repeat(spaces % tabWidth)
          : ' '.repeat(spaces);
        lines[i] = nextLead + line.slice(lead.length);
      }
      buf.indentStyle = { ...buf.indentStyle, useTabs: toTabs };
      buf.text = lines.join('\n');
      break;
    }
    case 'toggleLineComment': {
      const prefix =
        buf.language === 'sql'
          ? '--'
          : buf.language === 'yaml' ||
              buf.language === 'toml' ||
              buf.language === 'dockerfile' ||
              buf.language === 'plainText'
            ? '#'
            : '//';
      const allCommented = selectedLineIndexes.every((idx) => {
        const trimmed = (lines[idx] ?? '').trimStart();
        return !trimmed || trimmed.startsWith(prefix);
      });
      for (const idx of selectedLineIndexes) {
        const line = lines[idx] ?? '';
        const trimmed = line.trimStart();
        if (!trimmed) {
          continue;
        }
        const indent = line.slice(0, line.length - trimmed.length);
        if (allCommented) {
          const stripped = trimmed.startsWith(`${prefix} `)
            ? trimmed.slice(prefix.length + 1)
            : trimmed.startsWith(prefix)
              ? trimmed.slice(prefix.length)
              : trimmed;
          lines[idx] = indent + stripped;
        } else {
          lines[idx] = `${indent}${prefix} ${trimmed}`;
        }
      }
      buf.text = lines.join('\n');
      break;
    }
    case 'toggleBlockComment': {
      const [open, close] =
        buf.language === 'html' || buf.language === 'xml' || buf.language === 'markdown'
          ? ['<!--', '-->']
          : ['/*', '*/'];
      const [s, e] = orderedCaret(primary);
      const start = posToOffset(buf.text, s);
      const end = posToOffset(buf.text, e);
      if (start < end) {
        const selected = buf.text.slice(start, end);
        const trimmed = selected.trim();
        const replacement =
          trimmed.startsWith(open) && trimmed.endsWith(close)
            ? trimmed.slice(open.length, trimmed.length - close.length).trim()
            : `${open} ${selected} ${close}`;
        buf.text = buf.text.slice(0, start) + replacement + buf.text.slice(end);
      }
      break;
    }
    case 'moveLinesUp': {
      const first = selectedLineIndexes[0] ?? 0;
      const last = selectedLineIndexes[selectedLineIndexes.length - 1] ?? first;
      if (first > 0) {
        const above = lines[first - 1] ?? '';
        lines.splice(first - 1, 1);
        lines.splice(last, 0, above);
        buf.text = lines.join('\n');
        buf.carets = buf.carets.map((c) => ({
          anchor: { line: Math.max(1, c.anchor.line - 1), column: c.anchor.column },
          head: { line: Math.max(1, c.head.line - 1), column: c.head.column },
        }));
      }
      break;
    }
    case 'moveLinesDown': {
      const first = selectedLineIndexes[0] ?? 0;
      const last = selectedLineIndexes[selectedLineIndexes.length - 1] ?? first;
      if (last + 1 < lines.length) {
        const below = lines[last + 1] ?? '';
        lines.splice(last + 1, 1);
        lines.splice(first, 0, below);
        buf.text = lines.join('\n');
        buf.carets = buf.carets.map((c) => ({
          anchor: { line: Math.min(lines.length, c.anchor.line + 1), column: c.anchor.column },
          head: { line: Math.min(lines.length, c.head.line + 1), column: c.head.column },
        }));
      }
      break;
    }
    case 'copyLinesUp':
    case 'copyLinesDown': {
      const first = selectedLineIndexes[0] ?? 0;
      const last = selectedLineIndexes[selectedLineIndexes.length - 1] ?? first;
      const block = lines.slice(first, last + 1);
      const insertAt = operation === 'copyLinesUp' ? first : last + 1;
      lines.splice(insertAt, 0, ...block);
      buf.text = lines.join('\n');
      if (operation === 'copyLinesDown') {
        const delta = block.length;
        buf.carets = buf.carets.map((c) => ({
          anchor: { line: c.anchor.line + delta, column: c.anchor.column },
          head: { line: c.head.line + delta, column: c.head.column },
        }));
      }
      break;
    }
    case 'deleteLines': {
      for (let i = selectedLineIndexes.length - 1; i >= 0; i -= 1) {
        const idx = selectedLineIndexes[i];
        if (idx !== undefined && lines.length > 1) {
          lines.splice(idx, 1);
        } else if (idx !== undefined) {
          lines[0] = '';
        }
      }
      buf.text = lines.join('\n');
      const nextLine = Math.min(lines.length, Math.max(1, (selectedLineIndexes[0] ?? 0) + 1));
      buf.carets = [{ anchor: { line: nextLine, column: 1 }, head: { line: nextLine, column: 1 } }];
      break;
    }
    case 'insertLineBelow': {
      const lineIdx = Math.max(0, Math.min(primary.head.line - 1, lines.length - 1));
      const indent = /^[\t ]*/.exec(lines[lineIdx] ?? '')?.[0] ?? '';
      lines.splice(lineIdx + 1, 0, indent);
      buf.text = lines.join('\n');
      const pos = { line: lineIdx + 2, column: indent.length + 1 };
      buf.carets = [{ anchor: pos, head: pos }];
      break;
    }
    case 'insertLineAbove': {
      const lineIdx = Math.max(0, Math.min(primary.head.line - 1, lines.length - 1));
      const indent = /^[\t ]*/.exec(lines[lineIdx] ?? '')?.[0] ?? '';
      lines.splice(lineIdx, 0, indent);
      buf.text = lines.join('\n');
      const pos = { line: lineIdx + 1, column: indent.length + 1 };
      buf.carets = [{ anchor: pos, head: pos }];
      break;
    }
    case 'deleteWordLeft': {
      const offset = posToOffset(buf.text, primary.head);
      let start = offset;
      while (start > 0 && /\s/.test(buf.text[start - 1] ?? '')) start -= 1;
      while (start > 0 && /[A-Za-z0-9_$]/.test(buf.text[start - 1] ?? '')) start -= 1;
      if (start === offset && start > 0) start -= 1;
      buf.text = buf.text.slice(0, start) + buf.text.slice(offset);
      const pos = offsetToPos(buf.text, start);
      buf.carets = [{ anchor: pos, head: pos }];
      break;
    }
    case 'deleteWordRight': {
      const offset = posToOffset(buf.text, primary.head);
      let end = offset;
      while (end < buf.text.length && /\s/.test(buf.text[end] ?? '')) end += 1;
      while (end < buf.text.length && /[A-Za-z0-9_$]/.test(buf.text[end] ?? '')) end += 1;
      if (end === offset && end < buf.text.length) end += 1;
      buf.text = buf.text.slice(0, offset) + buf.text.slice(end);
      const pos = offsetToPos(buf.text, offset);
      buf.carets = [{ anchor: pos, head: pos }];
      break;
    }
    case 'trimTrailingWhitespace': {
      buf.text = lines.map((l) => l.replace(/[ \t]+$/g, '')).join('\n');
      break;
    }
    case 'removeDuplicateLines': {
      const seen = new Set<string>();
      const deduped = lines.filter((l) => {
        if (seen.has(l)) return false;
        seen.add(l);
        return true;
      });
      buf.text = deduped.join('\n');
      break;
    }
    case 'transformUpper':
    case 'transformLower':
    case 'transformTitle':
    case 'transformCamel':
    case 'transformPascal':
    case 'transformSnake':
    case 'transformKebab':
    case 'transformScreamingSnake': {
      const modeMap = {
        transformUpper: 'upper',
        transformLower: 'lower',
        transformTitle: 'title',
        transformCamel: 'camel',
        transformPascal: 'pascal',
        transformSnake: 'snake',
        transformKebab: 'kebab',
        transformScreamingSnake: 'screamingSnake',
      } as const;
      const mode = modeMap[operation];
      const ranges = buf.carets
        .map((c) => {
          const [s, e] = orderedCaret(c);
          return { start: posToOffset(buf.text, s), end: posToOffset(buf.text, e) };
        })
        .sort((a, b) => a.start - b.start);
      let nextText = buf.text;
      for (let i = ranges.length - 1; i >= 0; i -= 1) {
        const r = ranges[i];
        if (!r || r.start >= r.end) continue;
        const replaced = transformTextCase(nextText.slice(r.start, r.end), mode);
        nextText = nextText.slice(0, r.start) + replaced + nextText.slice(r.end);
      }
      buf.text = nextText;
      break;
    }
    case 'expandPostfix': {
      const lineIdx = Math.max(0, Math.min(primary.head.line - 1, lines.length - 1));
      const currentLine = lines[lineIdx] ?? '';
      const prefix = currentLine.slice(0, primary.head.column - 1);
      const expanded = expandPostfixClient(prefix, buf.language);
      if (expanded) {
        const rest = currentLine.slice(primary.head.column - 1);
        const before = currentLine.slice(0, expanded.replaceStartCol - 1);
        lines[lineIdx] = before + expanded.replacement + rest;
        buf.text = lines.join('\n');
        const endOffset =
          posToOffset(buf.text, { line: lineIdx + 1, column: expanded.replaceStartCol }) +
          expanded.replacement.length;
        const pos = offsetToPos(buf.text, endOffset);
        buf.carets = [{ anchor: pos, head: pos }];
      }
      break;
    }
  }

  return host.frameFromLastViewport(buf);
}
