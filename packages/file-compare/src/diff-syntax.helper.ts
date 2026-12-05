import { MergeChunk, MergeResult } from './diff-backend.api';

export type DiffSyntaxKind = 'plain' | 'keyword' | 'string' | 'comment' | 'number' | 'type';

export interface DiffSyntaxToken {
  readonly text: string;
  readonly kind: DiffSyntaxKind;
}

const KEYWORDS = new Set([
  'async',
  'await',
  'break',
  'case',
  'catch',
  'class',
  'const',
  'continue',
  'default',
  'else',
  'enum',
  'export',
  'extends',
  'false',
  'fn',
  'for',
  'from',
  'function',
  'if',
  'impl',
  'import',
  'in',
  'interface',
  'let',
  'match',
  'mod',
  'mut',
  'new',
  'null',
  'private',
  'protected',
  'pub',
  'public',
  'readonly',
  'return',
  'select',
  'static',
  'struct',
  'switch',
  'this',
  'throw',
  'trait',
  'true',
  'try',
  'type',
  'typeof',
  'undefined',
  'use',
  'var',
  'void',
  'where',
  'while',
]);

/**
 * Fast, deterministic single-line syntax tokenizer for virtualized File-Compare rows.
 * Only runs on currently visible rows (~60 rows max) and maps strictly to `--syn-*` CSS tokens.
 */
export function tokenizeDiffSyntaxLine(line: string): readonly DiffSyntaxToken[] {
  if (!line) return [];
  const tokens: DiffSyntaxToken[] = [];
  let i = 0;

  const push = (text: string, kind: DiffSyntaxKind) => {
    if (!text) return;
    const prev = tokens[tokens.length - 1];
    if (prev && prev.kind === kind) {
      tokens[tokens.length - 1] = { text: prev.text + text, kind };
    } else {
      tokens.push({ text, kind });
    }
  };

  while (i < line.length) {
    const ch = line[i];
    const next = line[i + 1] ?? '';

    // Line comments (`//`, `--`, `#` when starting a comment)
    if ((ch === '/' && next === '/') || (ch === '-' && next === '-')) {
      push(line.slice(i), 'comment');
      break;
    }

    // String literals
    if (ch === '"' || ch === "'" || ch === '`') {
      const quote = ch;
      let j = i + 1;
      while (j < line.length) {
        if (line[j] === '\\' && j + 1 < line.length) {
          j += 2;
          continue;
        }
        if (line[j] === quote) {
          j += 1;
          break;
        }
        j += 1;
      }
      push(line.slice(i, j), 'string');
      i = j;
      continue;
    }

    // Numbers
    if (/[0-9]/.test(ch)) {
      let j = i + 1;
      while (j < line.length && /[0-9a-fA-FxX._]/.test(line[j])) {
        j += 1;
      }
      push(line.slice(i, j), 'number');
      i = j;
      continue;
    }

    // Identifiers, keywords, PascalCase types
    if (/[A-Za-z_$]/.test(ch)) {
      let j = i + 1;
      while (j < line.length && /[A-Za-z0-9_$]/.test(line[j])) {
        j += 1;
      }
      const word = line.slice(i, j);
      const kind: DiffSyntaxKind = KEYWORDS.has(word)
        ? 'keyword'
        : /^[A-Z][A-Za-z0-9_]*$/.test(word)
          ? 'type'
          : 'plain';
      push(word, kind);
      i = j;
      continue;
    }

    push(ch, 'plain');
    i += 1;
  }

  return tokens;
}

/**
 * Region-preserving 3-way merge patcher: when the user has manually edited `currentOutput` outside
 * a conflict block, resolving `chunk` patches ONLY that conflict's rendered block inside
 * `currentOutput`, preserving every manual edit elsewhere in the document.
 *
 * Returns `null` if the previous conflict region can no longer be uniquely located in
 * `currentOutput` (e.g. user manually rewrote the conflict lines), so the UI can warn explicitly
 * instead of silently overwriting manual edits.
 */
export function patchMergeOutputForChunk(
  currentOutput: string,
  prevChunk: MergeChunk,
  nextChunk: MergeChunk,
  mergeResult: MergeResult,
): string | null {
  const eol =
    mergeResult.lineEnding && mergeResult.lineEnding.length > 0 ? mergeResult.lineEnding : '\n';
  const renderChunkLines = (chunk: MergeChunk): readonly string[] => {
    if (chunk.resolvedLines !== null) {
      return chunk.resolvedLines;
    }
    return ['<<<<<<< LEFT', ...chunk.leftLines, '=======', ...chunk.rightLines, '>>>>>>> RIGHT'];
  };

  const prevLines = renderChunkLines(prevChunk);
  const nextLines = renderChunkLines(nextChunk);
  const prevBlock = prevLines.join(eol);
  const nextBlock = nextLines.join(eol);

  if (prevBlock.length === 0) {
    return null;
  }

  const firstIdx = currentOutput.indexOf(prevBlock);
  if (firstIdx < 0) {
    return null;
  }
  // Ensure we don't accidentally patch an ambiguous duplicate block when markers aren't present.
  const secondIdx = currentOutput.indexOf(prevBlock, firstIdx + 1);
  if (secondIdx >= 0 && prevChunk.resolvedLines !== null) {
    return null;
  }

  return (
    currentOutput.slice(0, firstIdx) + nextBlock + currentOutput.slice(firstIdx + prevBlock.length)
  );
}
