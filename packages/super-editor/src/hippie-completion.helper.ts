import { EditorPosition } from './editor-backend.models';

export interface HippieCandidate {
  readonly word: string;
  readonly sourceBufferId?: string | null;
  readonly lineDistance: number;
  readonly aboveCaret: boolean;
}

export interface HippieCompletionResult {
  readonly prefix: string;
  readonly replaceStart: EditorPosition;
  readonly replaceEnd: EditorPosition;
  readonly candidates: readonly HippieCandidate[];
}

export interface ActiveHippieSession {
  readonly bufferId: string;
  readonly prefix: string;
  readonly replaceStart: EditorPosition;
  readonly currentEnd: EditorPosition;
  readonly candidates: readonly HippieCandidate[];
  readonly activeIndex: number;
}

function scanLineWords(
  line: string,
): { readonly startCol0: number; readonly endCol0: number; readonly word: string }[] {
  const out: { startCol0: number; endCol0: number; word: string }[] = [];
  const regex = /[\p{L}\p{N}_$]+/gu;
  let m: RegExpExecArray | null;
  while ((m = regex.exec(line)) !== null) {
    out.push({ startCol0: m.index, endCol0: m.index + m[0].length, word: m[0] });
  }
  return out;
}

/**
 * Browser/test fallback mirroring Rust `dc_editor_core::collect_hippie_candidates`.
 *
 * Ordering:
 * 1. Active document words matching prefix, ordered by smallest line distance (above/before
 *    caret before below/after caret on ties).
 * 2. Words from other open buffers, globally deduplicated.
 */
export function collectHippieCandidatesClient(
  activeText: string,
  pos: EditorPosition,
  otherBuffers: readonly (readonly [string, string])[] = [],
  maxCandidates = 64,
): HippieCompletionResult {
  const limit = Math.max(1, Math.min(500, maxCandidates));
  const lines = activeText.split('\n').map((l) => (l.endsWith('\r') ? l.slice(0, -1) : l));
  const caretLine = Math.max(1, Math.min(Math.max(1, lines.length), pos.line));
  const activeLine = lines[caretLine - 1] ?? '';
  const caretCol0 = Math.max(0, Math.min(activeLine.length, pos.column - 1));

  let startCol0 = caretCol0;
  while (startCol0 > 0 && /[\p{L}\p{N}_$]/u.test(activeLine[startCol0 - 1] ?? '')) {
    startCol0 -= 1;
  }
  const prefix = activeLine.slice(startCol0, caretCol0);
  const replaceStart: EditorPosition = { line: caretLine, column: startCol0 + 1 };
  const replaceEnd: EditorPosition = { line: caretLine, column: caretCol0 + 1 };

  if (!prefix) {
    return { prefix, replaceStart, replaceEnd, candidates: [] };
  }

  const prefixLower = prefix.toLowerCase();
  interface RawHit {
    word: string;
    lineDistance: number;
    isAboveOrBefore: boolean;
    colDistance: number;
    caseExact: boolean;
  }
  const hits: RawHit[] = [];

  for (let idx = 0; idx < lines.length; idx += 1) {
    const lineNo = idx + 1;
    const lineDist = Math.abs(lineNo - caretLine);
    for (const tok of scanLineWords(lines[idx] ?? '')) {
      if (lineNo === caretLine && tok.startCol0 === startCol0 && tok.endCol0 >= caretCol0) {
        continue;
      }
      if (tok.word === prefix || tok.word.length <= prefix.length) {
        continue;
      }
      const caseExact = tok.word.startsWith(prefix);
      const caseInsensitive = !caseExact && tok.word.toLowerCase().startsWith(prefixLower);
      if (!caseExact && !caseInsensitive) continue;

      const isAboveOrBefore =
        lineNo < caretLine ? true : lineNo > caretLine ? false : tok.endCol0 <= startCol0;
      const colDistance =
        lineNo === caretLine
          ? isAboveOrBefore
            ? Math.max(0, startCol0 - tok.endCol0)
            : Math.max(0, tok.startCol0 - caretCol0)
          : isAboveOrBefore
            ? Number.MAX_SAFE_INTEGER - tok.startCol0
            : tok.startCol0;

      hits.push({
        word: tok.word,
        lineDistance: lineDist,
        isAboveOrBefore,
        colDistance,
        caseExact,
      });
    }
  }

  hits.sort((a, b) => {
    if (a.caseExact !== b.caseExact) return a.caseExact ? -1 : 1;
    if (a.lineDistance !== b.lineDistance) return a.lineDistance - b.lineDistance;
    if (a.isAboveOrBefore !== b.isAboveOrBefore) return a.isAboveOrBefore ? -1 : 1;
    return a.colDistance - b.colDistance;
  });

  const seen = new Set<string>([prefix]);
  const candidates: HippieCandidate[] = [];

  for (const hit of hits) {
    if (candidates.length >= limit) break;
    if (!seen.has(hit.word)) {
      seen.add(hit.word);
      candidates.push({
        word: hit.word,
        sourceBufferId: null,
        lineDistance: hit.lineDistance,
        aboveCaret: hit.isAboveOrBefore,
      });
    }
  }

  if (candidates.length < limit) {
    const ciFallback: { bufId: string; word: string }[] = [];
    for (const [bufId, bufText] of otherBuffers) {
      if (candidates.length >= limit) break;
      for (const line of bufText.split('\n')) {
        for (const tok of scanLineWords(line)) {
          if (tok.word.length <= prefix.length || seen.has(tok.word)) continue;
          if (tok.word.startsWith(prefix)) {
            seen.add(tok.word);
            candidates.push({
              word: tok.word,
              sourceBufferId: bufId,
              lineDistance: Number.MAX_SAFE_INTEGER,
              aboveCaret: false,
            });
            if (candidates.length >= limit) break;
          } else if (tok.word.toLowerCase().startsWith(prefixLower)) {
            ciFallback.push({ bufId, word: tok.word });
          }
        }
        if (candidates.length >= limit) break;
      }
    }
    for (const fb of ciFallback) {
      if (candidates.length >= limit) break;
      if (!seen.has(fb.word)) {
        seen.add(fb.word);
        candidates.push({
          word: fb.word,
          sourceBufferId: fb.bufId,
          lineDistance: Number.MAX_SAFE_INTEGER,
          aboveCaret: false,
        });
      }
    }
  }

  return { prefix, replaceStart, replaceEnd, candidates };
}
