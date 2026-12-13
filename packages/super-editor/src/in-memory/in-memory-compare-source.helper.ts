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
 * `getCompareSource` of the in-memory backend (web mode and Vitest only): same semantics as
 * Rust `EditorSession::compare_source` - primary caret (first caret), whole document when it is
 * empty, the document's own line ending re-applied, and the compare limits.
 */
export async function getCompareSourceInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  viewId: EditorViewId = 'primary',
): Promise<EditorCompareSource> {
  const buf = host.requireBuffer(bufferId);
  return host.withView(buf, viewId, () => {
    const primary = buf.carets[0];
    const empty = !primary || comparePos(primary.anchor, primary.head) === 0;
    const [startPos, endPos] = empty
      ? [{ line: 1, column: 1 }, offsetToPos(buf.text, buf.text.length)]
      : orderedCaret(primary);
    const start = empty ? 0 : posToOffset(buf.text, startPos);
    const end = empty ? buf.text.length : posToOffset(buf.text, endPos);
    const raw = buf.text.slice(start, end);
    const newlines = raw.split('\n').length - 1;
    const eolText = buf.lineEnding === 'crlf' ? '\r\n' : buf.lineEnding === 'cr' ? '\r' : '\n';
    const text = eolText === '\n' ? raw : raw.replace(/\n/g, eolText);
    const lineCount = raw.length === 0 ? 0 : newlines + 1 - (raw.endsWith('\n') ? 1 : 0);
    const byteLen = utf8ByteLength(text);
    const exceeded = compareLimitExceeded('editor', byteLen, lineCount);
    if (exceeded) {
      throw new CompareLimitError(exceeded);
    }
    return {
      text,
      wholeDocument: empty,
      start: offsetToPos(buf.text, start),
      end: offsetToPos(buf.text, end),
      startLine: offsetToPos(buf.text, start).line,
      lineCount,
      byteLen,
      eol: newlines === 0 ? 'none' : buf.lineEnding,
      revision: buf.revision,
    };
  });
}
