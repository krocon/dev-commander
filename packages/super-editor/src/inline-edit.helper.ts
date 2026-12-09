export type InlineEditScopeMode = 'selection' | 'enclosingBlock' | 'insertAtCaret';

/**
 * Exact Rope-anchored range for Inline-Edit replacement (completely replaces text search / `indexOf`).
 */
export interface InlineEditAnchor {
  readonly bufferId: string;
  readonly bufferVersion: number;
  readonly startLine: number;
  readonly startColumn: number;
  readonly endLine: number;
  readonly endColumn: number;
  readonly startByte?: number;
  readonly endByte?: number;
  readonly mode: InlineEditScopeMode;
  readonly nodeKind?: string | null;
}

export type InlineEditHunkStatus = 'pending' | 'accepted' | 'rejected';

export interface InlineEditHunk {
  readonly id: string;
  readonly oldStartIndex: number;
  readonly oldEndIndex: number;
  readonly oldLines: readonly string[];
  readonly newLines: readonly string[];
  readonly status: InlineEditHunkStatus;
}

/**
 * Computes line-level diff hunks between `originalCode` and `proposedCode` (LCS-based)
 * so the user can accept or reject each hunk individually inside `<dc-super-editor>`.
 */
export function computeInlineEditHunks(
  originalCode: string,
  proposedCode: string,
): readonly InlineEditHunk[] {
  const oldLines = originalCode.length === 0 ? [] : originalCode.split('\n');
  const newLines = proposedCode.length === 0 ? [] : proposedCode.split('\n');

  if (oldLines.length === 0 && newLines.length === 0) {
    return [];
  }
  if (oldLines.length === 0) {
    return [
      {
        id: 'hunk-0',
        oldStartIndex: 0,
        oldEndIndex: 0,
        oldLines: [],
        newLines,
        status: 'pending',
      },
    ];
  }
  if (newLines.length === 0) {
    return [
      {
        id: 'hunk-0',
        oldStartIndex: 0,
        oldEndIndex: oldLines.length,
        oldLines,
        newLines: [],
        status: 'pending',
      },
    ];
  }

  // Compute LCS table for bounded inline edit blocks (cap DP at 400x400 for fast streaming).
  if (oldLines.length * newLines.length > 160_000) {
    if (originalCode === proposedCode) {
      return [];
    }
    return [
      {
        id: 'hunk-0',
        oldStartIndex: 0,
        oldEndIndex: oldLines.length,
        oldLines,
        newLines,
        status: 'pending',
      },
    ];
  }

  const m = oldLines.length;
  const n = newLines.length;
  const dp: Uint16Array[] = Array.from({ length: m + 1 }, () => new Uint16Array(n + 1));

  for (let i = m - 1; i >= 0; i -= 1) {
    for (let j = n - 1; j >= 0; j -= 1) {
      if (oldLines[i] === newLines[j]) {
        dp[i][j] = dp[i + 1][j + 1] + 1;
      } else {
        dp[i][j] = dp[i + 1][j] >= dp[i][j + 1] ? dp[i + 1][j] : dp[i][j + 1];
      }
    }
  }

  const hunks: InlineEditHunk[] = [];
  let i = 0;
  let j = 0;
  let hunkSeq = 0;

  while (i < m || j < n) {
    if (i < m && j < n && oldLines[i] === newLines[j]) {
      i += 1;
      j += 1;
      continue;
    }
    const oldStart = i;
    const newStart = j;
    while (i < m || j < n) {
      if (i < m && j < n && oldLines[i] === newLines[j]) {
        break;
      }
      if (i < m && (j >= n || dp[i + 1][j] >= dp[i][j + 1])) {
        i += 1;
      } else {
        j += 1;
      }
    }
    hunks.push({
      id: `hunk-${hunkSeq++}`,
      oldStartIndex: oldStart,
      oldEndIndex: i,
      oldLines: oldLines.slice(oldStart, i),
      newLines: newLines.slice(newStart, j),
      status: 'pending',
    });
  }

  return hunks;
}

/**
 * Materializes the final replacement text by applying only accepted (or pending when
 * `acceptPending = true`) hunks over `originalCode`, keeping rejected hunks untouched.
 */
export function composeInlineEditFromHunks(
  originalCode: string,
  hunks: readonly InlineEditHunk[],
  acceptPending = true,
): string {
  const oldLines = originalCode.length === 0 ? [] : originalCode.split('\n');
  const out: string[] = [];
  let cursor = 0;

  for (const hunk of hunks) {
    if (hunk.oldStartIndex > cursor) {
      out.push(...oldLines.slice(cursor, hunk.oldStartIndex));
    }
    const useNew = hunk.status === 'accepted' || (acceptPending && hunk.status === 'pending');
    if (useNew) {
      out.push(...hunk.newLines);
    } else {
      out.push(...hunk.oldLines);
    }
    cursor = hunk.oldEndIndex;
  }

  if (cursor < oldLines.length) {
    out.push(...oldLines.slice(cursor));
  }
  return out.join('\n');
}
