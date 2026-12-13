import type { EditorViewId } from '../editor-backend.models';
import {
  CompareLimitError,
  EditorCompareSource,
  compareLimitExceeded,
  utf8ByteLength,
} from '../editor-compare-clipboard.models';
import type { InMemoryEditorBackend } from './in-memory-editor.backend';
import { comparePos, offsetToPos, orderedCaret, posToOffset } from './in-memory-syntax.helper';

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
      revision: buf.revision,
    };
  });
}
