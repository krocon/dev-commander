import {
  autoClosePartnerFor,
  codePointLength,
  codePointToUtf16Index,
  computeBracketColorMap,
  sliceCodePoints,
} from '../editor-hit-test';
import {
  BatchTextEdit,
  BracketColorSpan,
  Caret,
  EditorPosition,
  EditorViewId,
  SearchMatch,
  SearchOptions,
  SelectionCopyPayload,
  ViewportFrame,
} from '../editor-backend.models';
import {
  MemoryBuffer,
  buildSearchRegex,
  classifyUndoChar,
  comparePos,
  normalizeNewlines,
  offsetToPos,
  orderedCaret,
  posToOffset,
  preserveReplacementCase,
  splitLines,
} from './in-memory-syntax.helper';
import type { InMemoryEditorBackend } from './in-memory-editor.backend';

export async function insertTextInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  text: string,
  viewId: EditorViewId = 'primary',
): Promise<ViewportFrame> {
  const buf = host.requireBuffer(bufferId);
  if (buf.readOnly) {
    return host.withView(buf, viewId, () => host.frameFromLastViewport(buf));
  }
  return host.withView(buf, viewId, () => {
    const normalizedInsert = normalizeNewlines(text);
    const isPlainSingleTyping =
      buf.carets.length === 1 &&
      buf.carets[0] !== undefined &&
      comparePos(buf.carets[0].anchor, buf.carets[0].head) === 0 &&
      codePointLength(normalizedInsert) === 1 &&
      normalizedInsert !== '\n';
    if (isPlainSingleTyping) {
      host.pushSnapshotCoalesced(buf, 'insert', classifyUndoChar(normalizedInsert));
    } else {
      host.pushSnapshot(buf);
    }

    const ranges = buf.carets
      .map((c) => {
        const [s, e] = orderedCaret(c);
        return { start: posToOffset(buf.text, s), end: posToOffset(buf.text, e) };
      })
      .sort((a, b) => a.start - b.start);

    let nextText = buf.text;
    for (let i = ranges.length - 1; i >= 0; i -= 1) {
      const r = ranges[i];
      if (!r) {
        continue;
      }
      nextText = nextText.slice(0, r.start) + normalizedInsert + nextText.slice(r.end);
    }

    let shift = 0;
    buf.text = nextText;
    buf.carets = ranges.map((r) => {
      const caretOffset = r.start + shift + normalizedInsert.length;
      shift += normalizedInsert.length - (r.end - r.start);
      const pos = offsetToPos(buf.text, caretOffset);
      return { anchor: pos, head: pos };
    });

    host.clampOtherViewCarets(buf);
    return host.frameFromLastViewport(buf);
  });
}

export async function deleteBackwardInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  viewId: EditorViewId = 'primary',
): Promise<ViewportFrame> {
  const buf = host.requireBuffer(bufferId);
  if (buf.readOnly) {
    return host.withView(buf, viewId, () => host.frameFromLastViewport(buf));
  }
  return host.withView(buf, viewId, () => {
    const singleCollapsed =
      buf.carets.length === 1 &&
      buf.carets[0] !== undefined &&
      comparePos(buf.carets[0].anchor, buf.carets[0].head) === 0;
    if (singleCollapsed && buf.carets[0]) {
      const off = posToOffset(buf.text, buf.carets[0].head);
      const prevCh = off > 0 ? buf.text.slice(Math.max(0, off - 2), off) : '';
      host.pushSnapshotCoalesced(buf, 'deleteBackward', classifyUndoChar(prevCh.slice(-1)));
    } else {
      host.pushSnapshot(buf);
    }

    const ranges = buf.carets
      .map((c) => {
        const [s, e] = orderedCaret(c);
        const start = posToOffset(buf.text, s);
        const end = posToOffset(buf.text, e);
        if (start < end) {
          return { start, end };
        }
        if (start > 0) {
          const step =
            start >= 2 &&
            buf.text.charCodeAt(start - 1) >= 0xdc00 &&
            buf.text.charCodeAt(start - 1) <= 0xdfff &&
            buf.text.charCodeAt(start - 2) >= 0xd800 &&
            buf.text.charCodeAt(start - 2) <= 0xdbff
              ? 2
              : 1;
          return { start: start - step, end: start };
        }
        return { start, end };
      })
      .sort((a, b) => a.start - b.start);

    let nextText = buf.text;
    for (let i = ranges.length - 1; i >= 0; i -= 1) {
      const r = ranges[i];
      if (!r || r.start === r.end) {
        continue;
      }
      nextText = nextText.slice(0, r.start) + nextText.slice(r.end);
    }

    let shift = 0;
    buf.text = nextText;
    buf.carets = ranges.map((r) => {
      const pos = offsetToPos(buf.text, Math.max(0, r.start + shift));
      shift -= r.end - r.start;
      return { anchor: pos, head: pos };
    });

    host.clampOtherViewCarets(buf);
    return host.frameFromLastViewport(buf);
  });
}

export async function deleteForwardInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  viewId: EditorViewId = 'primary',
): Promise<ViewportFrame> {
  const buf = host.requireBuffer(bufferId);
  if (buf.readOnly) {
    return host.withView(buf, viewId, () => host.frameFromLastViewport(buf));
  }
  return host.withView(buf, viewId, () => {
    host.pushSnapshot(buf);

    const ranges = buf.carets
      .map((c) => {
        const [s, e] = orderedCaret(c);
        const start = posToOffset(buf.text, s);
        const end = posToOffset(buf.text, e);
        if (start < end) {
          return { start, end };
        }
        if (start < buf.text.length) {
          const step =
            start + 1 < buf.text.length &&
            buf.text.charCodeAt(start) >= 0xd800 &&
            buf.text.charCodeAt(start) <= 0xdbff &&
            buf.text.charCodeAt(start + 1) >= 0xdc00 &&
            buf.text.charCodeAt(start + 1) <= 0xdfff
              ? 2
              : 1;
          return { start, end: start + step };
        }
        return { start, end };
      })
      .sort((a, b) => a.start - b.start);

    let nextText = buf.text;
    for (let i = ranges.length - 1; i >= 0; i -= 1) {
      const r = ranges[i];
      if (!r || r.start === r.end) {
        continue;
      }
      nextText = nextText.slice(0, r.start) + nextText.slice(r.end);
    }

    let shift = 0;
    buf.text = nextText;
    buf.carets = ranges.map((r) => {
      const pos = offsetToPos(buf.text, Math.max(0, r.start + shift));
      shift -= r.end - r.start;
      return { anchor: pos, head: pos };
    });

    host.clampOtherViewCarets(buf);
    return host.frameFromLastViewport(buf);
  });
}

export async function insertWithAutoCloseInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  ch: string,
  viewId: EditorViewId = 'primary',
): Promise<ViewportFrame> {
  const buf = host.requireBuffer(bufferId);
  if (buf.readOnly) {
    return host.withView(buf, viewId, () => host.frameFromLastViewport(buf));
  }
  return host.withView(buf, viewId, () => {
    const closingChars = new Set([')', ']', '}', '"', "'", '`']);
    const hasSelection = buf.carets.some((c) => comparePos(c.anchor, c.head) !== 0);
    const partner = autoClosePartnerFor(ch, buf.language, '');

    if (hasSelection && partner) {
      host.pushSnapshot(buf);
      const ranges = buf.carets
        .map((c) => {
          const [s, e] = orderedCaret(c);
          return { start: posToOffset(buf.text, s), end: posToOffset(buf.text, e) };
        })
        .sort((a, b) => a.start - b.start);
      let nextText = buf.text;
      for (let i = ranges.length - 1; i >= 0; i -= 1) {
        const r = ranges[i];
        if (!r) continue;
        const inner = nextText.slice(r.start, r.end);
        nextText = nextText.slice(0, r.start) + ch + inner + partner + nextText.slice(r.end);
      }
      let shift = 0;
      buf.text = nextText;
      buf.carets = ranges.map((r) => {
        const startPos = offsetToPos(buf.text, r.start + shift + 1);
        const endPos = offsetToPos(buf.text, r.end + shift + 1);
        shift += 2;
        return { anchor: startPos, head: endPos };
      });
      host.clampOtherViewCarets(buf);
      return host.frameFromLastViewport(buf);
    }

    if (!hasSelection && buf.carets.length === 1) {
      const primary = buf.carets[0];
      if (primary) {
        const offset = posToOffset(buf.text, primary.head);
        const nextChar = buf.text[offset] ?? '';
        if (closingChars.has(ch) && nextChar === ch) {
          const nextPos = offsetToPos(buf.text, offset + 1);
          buf.carets = [{ anchor: nextPos, head: nextPos }];
          return host.frameFromLastViewport(buf);
        }
        const pairClose = autoClosePartnerFor(ch, buf.language, nextChar);
        if (pairClose) {
          host.pushSnapshot(buf);
          buf.text = buf.text.slice(0, offset) + ch + pairClose + buf.text.slice(offset);
          const insidePos = offsetToPos(buf.text, offset + 1);
          buf.carets = [{ anchor: insidePos, head: insidePos }];
          host.clampOtherViewCarets(buf);
          return host.frameFromLastViewport(buf);
        }
        if (
          ch === '>' &&
          (buf.language === 'html' ||
            buf.language === 'xml' ||
            buf.language === 'typeScript' ||
            buf.language === 'javaScript')
        ) {
          const before = buf.text.slice(Math.max(0, offset - 64), offset);
          const tagMatch = /<([A-Za-z][A-Za-z0-9_-]*)(?:\s[^<>]*)?$/.exec(before);
          const tagName = tagMatch?.[1];
          const voids = new Set(['br', 'hr', 'img', 'input', 'meta', 'link', 'area', 'col', 'wbr']);
          if (tagName && !before.endsWith('/') && !voids.has(tagName.toLowerCase())) {
            host.pushSnapshot(buf);
            const insertion = `></${tagName}>`;
            buf.text = buf.text.slice(0, offset) + insertion + buf.text.slice(offset);
            const insidePos = offsetToPos(buf.text, offset + 1);
            buf.carets = [{ anchor: insidePos, head: insidePos }];
            host.clampOtherViewCarets(buf);
            return host.frameFromLastViewport(buf);
          }
        }
      }
    }

    return host.insertTextSync(buf, ch);
  });
}

export async function getSelectedTextInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  viewId: EditorViewId = 'primary',
): Promise<SelectionCopyPayload> {
  const buf = host.requireBuffer(bufferId);
  return host.withView(buf, viewId, () => {
    const hasNonEmpty = buf.carets.some((c) => comparePos(c.anchor, c.head) !== 0);
    if (hasNonEmpty) {
      const segments = buf.carets.map((c) => {
        const [s, e] = orderedCaret(c);
        return buf.text.slice(posToOffset(buf.text, s), posToOffset(buf.text, e));
      });
      return { text: segments.join('\n'), wholeLine: false, segments };
    }
    const lines = splitLines(buf.text);
    const indices = host.selectedLineIndices(buf);
    const segments = indices.map((idx) => lines[idx] ?? '');
    return { text: `${segments.join('\n')}\n`, wholeLine: true, segments };
  });
}

export async function cutSelectionInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  viewId: EditorViewId = 'primary',
): Promise<SelectionCopyPayload & { readonly frame: ViewportFrame }> {
  const payload = await host.getSelectedText(bufferId, viewId);
  const buf = host.requireBuffer(bufferId);
  if (buf.readOnly) {
    return {
      ...payload,
      frame: host.withView(buf, viewId, () => host.frameFromLastViewport(buf)),
    };
  }
  if (payload.wholeLine) {
    const frame = await host.runOperation(bufferId, 'deleteLines', viewId);
    return { ...payload, frame };
  }
  const frame = await host.deleteBackward(bufferId, viewId);
  return { ...payload, frame };
}

export async function pasteTextInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  text: string,
  wholeLine = false,
  viewId: EditorViewId = 'primary',
): Promise<ViewportFrame> {
  const buf = host.requireBuffer(bufferId);
  if (buf.readOnly) {
    return host.withView(buf, viewId, () => host.frameFromLastViewport(buf));
  }
  return host.withView(buf, viewId, () => {
    const normalized = normalizeNewlines(text);
    if (!normalized) {
      return host.frameFromLastViewport(buf);
    }
    const pasteLines = normalized.split('\n');
    if (buf.carets.length > 1 && pasteLines.length === buf.carets.length) {
      host.pushSnapshot(buf);
      const ranges = buf.carets
        .map((c, idx) => {
          const [s, e] = orderedCaret(c);
          return {
            start: posToOffset(buf.text, s),
            end: posToOffset(buf.text, e),
            value: pasteLines[idx] ?? '',
          };
        })
        .sort((a, b) => a.start - b.start);
      let nextText = buf.text;
      for (let i = ranges.length - 1; i >= 0; i -= 1) {
        const r = ranges[i];
        if (!r) continue;
        nextText = nextText.slice(0, r.start) + r.value + nextText.slice(r.end);
      }
      let shift = 0;
      buf.text = nextText;
      buf.carets = ranges.map((r) => {
        const endOffset = r.start + shift + r.value.length;
        shift += r.value.length - (r.end - r.start);
        const pos = offsetToPos(buf.text, endOffset);
        return { anchor: pos, head: pos };
      });
      host.clampOtherViewCarets(buf);
      return host.frameFromLastViewport(buf);
    }

    const primary = buf.carets[0];
    if (
      wholeLine &&
      buf.carets.length === 1 &&
      primary &&
      comparePos(primary.anchor, primary.head) === 0
    ) {
      host.pushSnapshot(buf);
      const lineStartOffset = posToOffset(buf.text, { line: primary.head.line, column: 1 });
      const withNewline = normalized.endsWith('\n') ? normalized : `${normalized}\n`;
      buf.text = buf.text.slice(0, lineStartOffset) + withNewline + buf.text.slice(lineStartOffset);
      const nextPos = { line: primary.head.line + 1, column: primary.head.column };
      const clamped = host.clampPosition(buf.text, nextPos);
      buf.carets = [{ anchor: clamped, head: clamped }];
      host.clampOtherViewCarets(buf);
      return host.frameFromLastViewport(buf);
    }

    return host.insertTextSync(buf, normalized, false);
  });
}

export async function moveSelectedTextInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  targetPos: EditorPosition,
  copyOnly = false,
  viewId: EditorViewId = 'primary',
): Promise<ViewportFrame> {
  const buf = host.requireBuffer(bufferId);
  if (buf.readOnly) {
    return host.withView(buf, viewId, () => host.frameFromLastViewport(buf));
  }
  return host.withView(buf, viewId, () => {
    const primary = buf.carets[0];
    if (!primary || comparePos(primary.anchor, primary.head) === 0) {
      return host.frameFromLastViewport(buf);
    }
    const [s, e] = orderedCaret(primary);
    const startOffset = posToOffset(buf.text, s);
    const endOffset = posToOffset(buf.text, e);
    const targetOffset = posToOffset(buf.text, host.clampPosition(buf.text, targetPos));
    if (!copyOnly && targetOffset >= startOffset && targetOffset <= endOffset) {
      return host.frameFromLastViewport(buf);
    }
    const fragment = buf.text.slice(startOffset, endOffset);
    host.pushSnapshot(buf);
    if (copyOnly) {
      buf.text = buf.text.slice(0, targetOffset) + fragment + buf.text.slice(targetOffset);
      const newStart = offsetToPos(buf.text, targetOffset);
      const newEnd = offsetToPos(buf.text, targetOffset + fragment.length);
      buf.carets = [{ anchor: newStart, head: newEnd }];
    } else {
      const removed = buf.text.slice(0, startOffset) + buf.text.slice(endOffset);
      const adjustedTarget =
        targetOffset > endOffset ? targetOffset - (endOffset - startOffset) : targetOffset;
      buf.text = removed.slice(0, adjustedTarget) + fragment + removed.slice(adjustedTarget);
      const newStart = offsetToPos(buf.text, adjustedTarget);
      const newEnd = offsetToPos(buf.text, adjustedTarget + fragment.length);
      buf.carets = [{ anchor: newStart, head: newEnd }];
    }
    host.clampOtherViewCarets(buf);
    return host.frameFromLastViewport(buf);
  });
}

export async function replaceRangeInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  start: EditorPosition,
  end: EditorPosition,
  text: string,
  viewId: EditorViewId = 'primary',
): Promise<ViewportFrame> {
  const buf = host.requireBuffer(bufferId);
  if (buf.readOnly) {
    return host.withView(buf, viewId, () => host.frameFromLastViewport(buf));
  }
  return host.withView(buf, viewId, () => {
    const s = posToOffset(buf.text, host.clampPosition(buf.text, start));
    const e = posToOffset(buf.text, host.clampPosition(buf.text, end));
    const lo = Math.min(s, e);
    const hi = Math.max(s, e);
    const normalized = normalizeNewlines(text);
    host.pushSnapshot(buf);
    buf.text = buf.text.slice(0, lo) + normalized + buf.text.slice(hi);
    const endPos = offsetToPos(buf.text, lo + normalized.length);
    buf.carets = [{ anchor: endPos, head: endPos }];
    host.clampOtherViewCarets(buf);
    return host.frameFromLastViewport(buf);
  });
}

export async function applyBatchEditsInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  edits: readonly BatchTextEdit[],
  primaryIndex?: number,
  viewId: EditorViewId = 'primary',
): Promise<ViewportFrame> {
  const buf = host.requireBuffer(bufferId);
  if (buf.readOnly || edits.length === 0) {
    return host.withView(buf, viewId, () => host.frameFromLastViewport(buf));
  }
  return host.withView(buf, viewId, () => {
    const lines = buf.text.split('\n');
    const toScalarPos = (pos: EditorPosition, utf16: boolean): EditorPosition => {
      if (!utf16) {
        return host.clampPosition(buf.text, pos);
      }
      const lineIdx = Math.max(0, Math.min(lines.length - 1, pos.line - 1));
      const lineText = lines[lineIdx] ?? '';
      const target = Math.max(0, pos.column - 1);
      let utf16Seen = 0;
      let scalarCol = 0;
      for (const ch of lineText) {
        if (utf16Seen >= target) break;
        utf16Seen += ch.length;
        scalarCol += 1;
      }
      return host.clampPosition(buf.text, { line: lineIdx + 1, column: scalarCol + 1 });
    };

    const resolved = edits.map((edit, idx) => {
      const sPos = toScalarPos(edit.start, Boolean(edit.utf16Columns));
      const ePos = toScalarPos(edit.end, Boolean(edit.utf16Columns));
      const sOff = posToOffset(buf.text, sPos);
      const eOff = posToOffset(buf.text, ePos);
      return {
        idx,
        lo: Math.min(sOff, eOff),
        hi: Math.max(sOff, eOff),
        text: normalizeNewlines(edit.newText),
      };
    });

    host.pushSnapshot(buf);

    // Sort reverse by offset to apply cleanly without shifting earlier indices
    const desc = [...resolved].sort((a, b) => b.lo - a.lo || b.hi - a.hi);
    let nextText = buf.text;
    for (const item of desc) {
      nextText = nextText.slice(0, item.lo) + item.text + nextText.slice(item.hi);
    }
    buf.text = nextText;

    if (primaryIndex !== undefined) {
      const primary = resolved.find((r) => r.idx === primaryIndex);
      if (primary) {
        let shift = 0;
        for (const item of resolved) {
          if (item.idx === primaryIndex) continue;
          if (item.hi <= primary.lo) {
            shift += item.text.length - (item.hi - item.lo);
          }
        }
        const caretOffset = Math.max(
          0,
          Math.min(buf.text.length, primary.lo + shift + primary.text.length),
        );
        const endPos = offsetToPos(buf.text, caretOffset);
        buf.carets = [{ anchor: endPos, head: endPos }];
      }
    }

    host.clampOtherViewCarets(buf);
    return host.frameFromLastViewport(buf);
  });
}

export async function searchInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  query: string,
  options: SearchOptions,
): Promise<SearchMatch[]> {
  const buf = host.requireBuffer(bufferId);
  if (!query) {
    return [];
  }
  let minOffset = 0;
  let maxOffset = buf.text.length;
  if (options.inSelection) {
    const primary = buf.carets[0];
    if (primary && comparePos(primary.anchor, primary.head) !== 0) {
      const [s, e] = orderedCaret(primary);
      minOffset = posToOffset(buf.text, s);
      maxOffset = posToOffset(buf.text, e);
    }
  }
  const regex = buildSearchRegex(query, options);
  const matches: SearchMatch[] = [];
  let m = regex.exec(buf.text);
  while (m) {
    if (m[0].length === 0) {
      regex.lastIndex += 1;
    } else {
      const startChar = m.index;
      const endChar = startChar + m[0].length;
      if (startChar >= minOffset && endChar <= maxOffset) {
        matches.push({
          startChar,
          endChar,
          start: offsetToPos(buf.text, startChar),
          end: offsetToPos(buf.text, endChar),
          matchedText: m[0],
        });
      }
    }
    m = regex.exec(buf.text);
  }
  return matches;
}

export async function replaceAllInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  query: string,
  replacement: string,
  options: SearchOptions,
): Promise<{ replaced: number; frame: ViewportFrame }> {
  const buf = host.requireBuffer(bufferId);
  if (!query) {
    return { replaced: 0, frame: host.frameFromLastViewport(buf) };
  }
  const matches = await host.search(bufferId, query, options);
  if (matches.length === 0) {
    return { replaced: 0, frame: host.frameFromLastViewport(buf) };
  }
  host.pushSnapshot(buf);
  let nextText = buf.text;
  for (let i = matches.length - 1; i >= 0; i -= 1) {
    const m = matches[i];
    if (!m) continue;
    let rep = replacement;
    if (options.regex) {
      const singleRe = buildSearchRegex(query, options);
      rep = m.matchedText.replace(singleRe, replacement);
    }
    if (options.preserveCase) {
      rep = preserveReplacementCase(m.matchedText, rep);
    }
    nextText = nextText.slice(0, m.startChar) + rep + nextText.slice(m.endChar);
  }
  buf.text = nextText;
  return {
    replaced: matches.length,
    frame: host.frameFromLastViewport(buf),
  };
}

export async function getBracketColorsInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  firstLine: number,
  visibleRows: number,
): Promise<BracketColorSpan[]> {
  const buf = host.requireBuffer(bufferId);
  const allLines = splitLines(buf.text);
  const total = allLines.length;
  const startLine = Math.max(1, Math.min(firstLine, total));
  const endLine = startLine + Math.max(1, visibleRows);
  const scanStart = total <= 50_000 ? 0 : Math.max(0, startLine - 1 - 2048);
  const scanEnd = total <= 50_000 ? total : Math.min(total, endLine + 2048);
  const sliceForScan = [];
  for (let i = scanStart; i < scanEnd; i += 1) {
    sliceForScan.push({ lineNumber: i + 1, text: allLines[i] ?? '' });
  }
  const map = computeBracketColorMap(sliceForScan);
  const out: BracketColorSpan[] = [];
  for (let ln = startLine; ln < endLine; ln += 1) {
    const lineMap = map.get(ln);
    if (!lineMap) continue;
    const lineText = allLines[ln - 1] ?? '';
    for (const info of lineMap.values()) {
      out.push({
        lineNumber: ln,
        col: info.col,
        ch: lineText[info.col] ?? '(',
        depth: info.depth,
        unmatched: info.unmatched,
      });
    }
  }
  return out;
}

export async function completeWordsInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  prefix: string,
  limit = 12,
): Promise<string[]> {
  const buf = host.requireBuffer(bufferId);
  if (!prefix) {
    return [];
  }
  const lowerPrefix = prefix.toLowerCase();
  const counts = new Map<string, number>();
  const regex = /[a-zA-Z_$][a-zA-Z0-9_$]*/g;
  let match = regex.exec(buf.text);
  while (match) {
    const word = match[0];
    if (word.length > prefix.length && word.toLowerCase().startsWith(lowerPrefix)) {
      counts.set(word, (counts.get(word) ?? 0) + 1);
    }
    match = regex.exec(buf.text);
  }
  return Array.from(counts.entries())
    .sort((a, b) => {
      const exactDiff = Number(b[0].startsWith(prefix)) - Number(a[0].startsWith(prefix));
      if (exactDiff !== 0) {
        return exactDiff;
      }
      return b[1] !== a[1] ? b[1] - a[1] : a[0].localeCompare(b[0]);
    })
    .slice(0, limit)
    .map(([word]) => word);
}

export function insertTextSyncInMemory(
  host: InMemoryEditorBackend,
  buf: MemoryBuffer,
  text: string,
  allowCoalesce = true,
): ViewportFrame {
  const normalizedInsert = normalizeNewlines(text);
  const isPlainSingleTyping =
    allowCoalesce &&
    buf.carets.length === 1 &&
    buf.carets[0] !== undefined &&
    comparePos(buf.carets[0].anchor, buf.carets[0].head) === 0 &&
    codePointLength(normalizedInsert) === 1 &&
    normalizedInsert !== '\n';
  if (isPlainSingleTyping) {
    host.pushSnapshotCoalesced(buf, 'insert', classifyUndoChar(normalizedInsert));
  } else {
    host.pushSnapshot(buf);
  }

  const ranges = buf.carets
    .map((c) => {
      const [s, e] = orderedCaret(c);
      return { start: posToOffset(buf.text, s), end: posToOffset(buf.text, e) };
    })
    .sort((a, b) => a.start - b.start);

  let nextText = buf.text;
  for (let i = ranges.length - 1; i >= 0; i -= 1) {
    const r = ranges[i];
    if (!r) continue;
    nextText = nextText.slice(0, r.start) + normalizedInsert + nextText.slice(r.end);
  }

  let shift = 0;
  buf.text = nextText;
  buf.carets = ranges.map((r) => {
    const caretOffset = r.start + shift + normalizedInsert.length;
    shift += normalizedInsert.length - (r.end - r.start);
    const pos = offsetToPos(buf.text, caretOffset);
    return { anchor: pos, head: pos };
  });

  host.clampOtherViewCarets(buf);
  return host.frameFromLastViewport(buf);
}
