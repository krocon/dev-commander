import type { BufferSummary, EditorPosition, EditorViewId } from '../editor-backend.models';
import {
  CompareApplyError,
  CompareEol,
  CompareLimitError,
  EditorCompareApplyResult,
  EditorCompareSource,
  compareLimitExceeded,
  countCompareLines,
  utf8ByteLength,
} from '../editor-compare-clipboard.models';
import type { InMemoryEditorBackend } from './in-memory-editor.backend';
import { comparePos, offsetToPos, orderedCaret, posToOffset } from './in-memory-syntax.helper';

function normalizeLineEndings(text: string): string {
  return text.replace(/\r\n|\r/g, '\n');
}

function splitInclusiveLines(text: string): string[] {
  if (text.length === 0) return [];
  const out: string[] = [];
  let start = 0;
  for (let i = 0; i < text.length; i += 1) {
    if (text.charCodeAt(i) === 10) {
      out.push(text.slice(start, i + 1));
      start = i + 1;
    }
  }
  if (start < text.length) {
    out.push(text.slice(start));
  }
  return out;
}

/**
 * Computes the minimal line-wise edit `[startOffset, endOffset) -> replacement` in UTF-16 JS string
 * offsets (matching Rust `compute_minimal_line_edit`). Returns `null` when texts are identical.
 */
export function computeMinimalLineEditInMemory(
  oldLf: string,
  newLf: string,
  rangeStartOffset: number,
): {
  readonly startOffset: number;
  readonly endOffset: number;
  readonly replacement: string;
} | null {
  if (oldLf === newLf) return null;
  const oldLines = splitInclusiveLines(oldLf);
  const newLines = splitInclusiveLines(newLf);
  let prefix = 0;
  while (
    prefix < oldLines.length &&
    prefix < newLines.length &&
    oldLines[prefix] === newLines[prefix]
  ) {
    prefix += 1;
  }
  let oldEnd = oldLines.length;
  let newEnd = newLines.length;
  while (oldEnd > prefix && newEnd > prefix && oldLines[oldEnd - 1] === newLines[newEnd - 1]) {
    oldEnd -= 1;
    newEnd -= 1;
  }
  let prefixLen = 0;
  for (let i = 0; i < prefix; i += 1) prefixLen += oldLines[i].length;
  let oldMidLen = 0;
  for (let i = prefix; i < oldEnd; i += 1) oldMidLen += oldLines[i].length;
  let replacement = newLines.slice(prefix, newEnd).join('');
  if (oldEnd > prefix && oldLines[oldEnd - 1].endsWith('\n') && replacement.endsWith('\n')) {
    oldMidLen -= 1;
    replacement = replacement.slice(0, -1);
  }
  return {
    startOffset: rangeStartOffset + prefixLen,
    endOffset: rangeStartOffset + prefixLen + oldMidLen,
    replacement,
  };
}

/**
 * `getCompareSource` of the in-memory backend (web mode and Vitest only), same semantics as Rust
 * `EditorSession::compare_source`: exactly what Cmd/Ctrl+C copies (`getSelectedTextInMemory`) -
 * once one caret has a selection every caret contributes its segment in document order, joined
 * with line breaks; without any selection the whole document. The document's own line ending is
 * re-applied and the compare limits are checked. (The in-memory buffer keeps no record of mixed
 * line endings on load.)
 */
export async function getCompareSourceInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  viewId: EditorViewId = 'primary',
): Promise<EditorCompareSource> {
  const buf = host.requireBuffer(bufferId);
  return host.withView(buf, viewId, () => {
    const text = buf.text;
    const anySelection = buf.carets.some((c) => comparePos(c.anchor, c.head) !== 0);
    const segments: (readonly [number, number])[] = anySelection
      ? buf.carets
          .map((c) => orderedCaret(c))
          .sort((a, b) => comparePos(a[0], b[0]))
          .map(([s, e]) => [posToOffset(text, s), posToOffset(text, e)] as const)
      : [[0, text.length] as const];
    const raw = segments.map(([s, e]) => text.slice(s, e)).join('\n');
    const breaks = raw.split('\n').length - 1;
    const eolText = buf.lineEnding === 'crlf' ? '\r\n' : buf.lineEnding === 'cr' ? '\r' : '\n';
    const out = eolText === '\n' ? raw : raw.replace(/\n/g, eolText);
    const lineCount = raw.length === 0 ? 0 : breaks + 1 - (raw.endsWith('\n') ? 1 : 0);
    const byteLen = utf8ByteLength(out);
    const exceeded = compareLimitExceeded('editor', byteLen, lineCount);
    if (exceeded) {
      throw new CompareLimitError(exceeded);
    }
    const first = segments[0]?.[0] ?? 0;
    const last = segments[segments.length - 1]?.[1] ?? 0;
    // Same rule as Rust: consecutive lines, and no segment ends with its own line break.
    const lineNumbersExact = segments.every((seg, i) => {
      if (i === 0) return true;
      const prev = segments[i - 1];
      if (!prev) return true;
      const prevEndsWithBreak = prev[1] > prev[0] && text[prev[1] - 1] === '\n';
      return (
        !prevEndsWithBreak && offsetToPos(text, seg[0]).line === offsetToPos(text, prev[1]).line + 1
      );
    });
    const start = offsetToPos(text, first);
    return {
      text: out,
      wholeDocument: !anySelection,
      start,
      end: offsetToPos(text, last),
      startLine: start.line,
      lineCount,
      byteLen,
      eol: breaks === 0 ? 'none' : buf.lineEnding,
      mixedEolOnLoad: false,
      lineNumbersExact,
      singleRange: !anySelection || segments.length === 1,
      readOnly: buf.readOnly,
      readOnlyReason: buf.readOnly ? 'manualToggle' : null,
      revision: buf.revision,
    };
  });
}

/**
 * `applyCompareResult` of the in-memory backend (web mode and Vitest), matching Rust
 * `EditorSession::apply_compare_result` semantics (read-only check, revision conflict,
 * EOL normalization, minimal edit, single undo step restoring selection).
 */
export async function applyCompareResultInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  start: EditorPosition,
  end: EditorPosition,
  text: string,
  expectedRevision: number,
  viewId: EditorViewId = 'primary',
): Promise<EditorCompareApplyResult> {
  const buf = host.requireBuffer(bufferId);
  return host.withView(buf, viewId, () => {
    if (buf.readOnly) {
      throw new CompareApplyError(
        'permissionDenied',
        'errors.compare.readOnly',
        { reason: 'manual toggle', reasonCode: 'manualToggle' },
        'Cannot apply changes to a read-only buffer (manual toggle).',
      );
    }
    if (buf.revision !== expectedRevision) {
      throw new CompareApplyError(
        'invalidInput',
        'errors.compare.documentChanged',
        { expected: String(expectedRevision), actual: String(buf.revision) },
        `The editor content changed since the comparison snapshot (expected revision ${expectedRevision}, actual ${buf.revision}).`,
      );
    }

    const sOff = posToOffset(buf.text, start);
    const eOff = posToOffset(buf.text, end);
    const rangeStart = Math.min(sOff, eOff);
    const rangeEnd = Math.max(sOff, eOff);
    const orderedStart = offsetToPos(buf.text, rangeStart);
    const orderedEnd = offsetToPos(buf.text, rangeEnd);

    const oldLf = buf.text.slice(rangeStart, rangeEnd);
    const newLf = normalizeLineEndings(text);
    const breaks = newLf.split('\n').length - 1;
    const eolText = buf.lineEnding === 'crlf' ? '\r\n' : buf.lineEnding === 'cr' ? '\r' : '\n';
    const outText = eolText === '\n' ? newLf : newLf.replace(/\n/g, eolText);
    const byteLen = utf8ByteLength(outText);
    const lineCount = countCompareLines(newLf);
    const eol: CompareEol = breaks === 0 ? 'none' : buf.lineEnding;

    const minimal = computeMinimalLineEditInMemory(oldLf, newLf, rangeStart);
    if (!minimal) {
      return {
        frame: host.frameFromLastViewport(buf),
        end: orderedEnd,
        revision: buf.revision,
        changed: false,
        lineCount,
        byteLen,
        eol,
      };
    }

    const beforeCarets = host.cloneCarets(buf.carets);
    let matchedSelectionBackward: boolean | null = null;
    if (buf.carets.length === 1 && rangeStart < rangeEnd) {
      const only = buf.carets[0];
      const [csPos, cePos] = orderedCaret(only);
      if (
        posToOffset(buf.text, csPos) === rangeStart &&
        posToOffset(buf.text, cePos) === rangeEnd
      ) {
        matchedSelectionBackward = comparePos(only.anchor, only.head) > 0;
      }
    }

    buf.lastCoalesce = null;
    buf.undoStack.push({ text: buf.text, carets: beforeCarets });
    if (buf.undoStack.length > 100) buf.undoStack.shift();
    buf.redoStack = [];

    buf.text =
      buf.text.slice(0, minimal.startOffset) +
      minimal.replacement +
      buf.text.slice(minimal.endOffset);

    const newEnd = offsetToPos(buf.text, rangeStart + newLf.length);
    if (matchedSelectionBackward !== null) {
      buf.carets = [
        matchedSelectionBackward
          ? { anchor: newEnd, head: orderedStart }
          : { anchor: orderedStart, head: newEnd },
      ];
    } else {
      const clamped = (p: EditorPosition) => offsetToPos(buf.text, posToOffset(buf.text, p));
      buf.carets = buf.carets.map((c) => ({ anchor: clamped(c.anchor), head: clamped(c.head) }));
    }
    host.clampOtherViewCarets(buf);

    const frame = host.frameFromLastViewport(buf);
    return {
      frame,
      end: newEnd,
      revision: buf.revision,
      changed: true,
      lineCount,
      byteLen,
      eol,
    };
  });
}

/** Reloads an in-memory buffer from disk text while monotonically incrementing `revision`. */
export function reloadBufferInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  diskText: string,
): BufferSummary {
  const buf = host.requireBuffer(bufferId);
  const normalized = diskText.replace(/\r\n/g, '\n');
  buf.text = normalized;
  buf.savedText = normalized;
  buf.lineEnding = diskText.includes('\r\n') ? 'crlf' : 'lf';
  buf.revision += 1;
  buf.lastRevisionText = normalized;
  host.scheduleDerivedPush(buf);
  const lines = normalized.split('\n');
  const maxLine = Math.max(1, lines.length);
  const clampPos = (pos: EditorPosition): EditorPosition => {
    const line = Math.max(1, Math.min(maxLine, pos.line));
    const lineLen = (lines[line - 1] ?? '').length;
    return { line, column: Math.max(1, Math.min(lineLen + 1, pos.column)) };
  };
  buf.carets = buf.carets.map((c) => ({ anchor: clampPos(c.anchor), head: clampPos(c.head) }));
  if (buf.carets.length === 0) {
    buf.carets = [{ anchor: { line: 1, column: 1 }, head: { line: 1, column: 1 } }];
  }
  return host.toSummary(buf);
}
