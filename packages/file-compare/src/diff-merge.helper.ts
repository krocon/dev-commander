import type { ConflictResolution, MergeChunk, MergeResult } from './diff-backend.api';
import { computeMyersSteps, groupStepsToOps, splitDisplayLines } from './diff-backend.in-memory';

interface MergeEditSpan {
  readonly baseStart: number;
  readonly baseEnd: number;
  readonly sideStart: number;
  readonly sideEnd: number;
}

function extractMergeEdits(base: readonly string[], side: readonly string[]): MergeEditSpan[] {
  const ops = groupStepsToOps(computeMyersSteps(base, side));
  const spans: MergeEditSpan[] = [];
  for (const op of ops) {
    if (op.kind === 'delete') {
      spans.push({
        baseStart: op.oldIndex,
        baseEnd: op.oldIndex + op.oldLen,
        sideStart: op.newIndex,
        sideEnd: op.newIndex,
      });
    } else if (op.kind === 'insert') {
      spans.push({
        baseStart: op.oldIndex,
        baseEnd: op.oldIndex,
        sideStart: op.newIndex,
        sideEnd: op.newIndex + op.newLen,
      });
    } else if (op.kind === 'replace') {
      spans.push({
        baseStart: op.oldIndex,
        baseEnd: op.oldIndex + op.oldLen,
        sideStart: op.newIndex,
        sideEnd: op.newIndex + op.newLen,
      });
    }
  }
  return spans;
}

function materializeWindow(
  base: readonly string[],
  side: readonly string[],
  edits: readonly MergeEditSpan[],
  winStart: number,
  winEnd: number,
): string[] {
  const out: string[] = [];
  let cursor = winStart;
  for (const edit of edits) {
    if (edit.baseStart > cursor) {
      out.push(...base.slice(cursor, edit.baseStart));
    }
    out.push(...side.slice(edit.sideStart, edit.sideEnd));
    cursor = edit.baseEnd;
  }
  if (cursor < winEnd) {
    out.push(...base.slice(cursor, winEnd));
  }
  return out;
}

function arraysEqual(a: readonly string[], b: readonly string[]): boolean {
  if (a.length !== b.length) {
    return false;
  }
  for (let i = 0; i < a.length; i += 1) {
    if (a[i] !== b[i]) {
      return false;
    }
  }
  return true;
}

function summarizeMerge(chunks: readonly MergeChunk[]): MergeResult {
  const conflictCount = chunks.filter(
    (c) => c.kind === 'conflict' && c.resolvedLines === null,
  ).length;
  const autoMergedCount = chunks.filter(
    (c) => c.kind === 'autoMergedLeft' || c.kind === 'autoMergedRight',
  ).length;
  return {
    chunks,
    conflictCount,
    autoMergedCount,
    hasConflicts: conflictCount > 0,
  };
}

export function mergeJsThreeWay(base: string, left: string, right: string): MergeResult {
  const baseLines = splitDisplayLines(base);
  const leftLines = splitDisplayLines(left);
  const rightLines = splitDisplayLines(right);

  const leftEdits = extractMergeEdits(baseLines, leftLines);
  const rightEdits = extractMergeEdits(baseLines, rightLines);

  const chunks: MergeChunk[] = [];
  let li = 0;
  let ri = 0;
  let baseCursor = 0;

  const pushClean = (lines: string[]): void => {
    if (lines.length === 0) {
      return;
    }
    const prev = chunks[chunks.length - 1];
    if (prev && prev.kind === 'clean') {
      const merged = [...prev.baseLines, ...lines];
      chunks[chunks.length - 1] = {
        ...prev,
        baseLines: merged,
        leftLines: merged,
        rightLines: merged,
        resolvedLines: merged,
      };
      return;
    }
    chunks.push({
      id: chunks.length,
      kind: 'clean',
      baseLines: [...lines],
      leftLines: [...lines],
      rightLines: [...lines],
      resolvedLines: [...lines],
    });
  };

  while (li < leftEdits.length || ri < rightEdits.length) {
    const nextLeft = li < leftEdits.length ? leftEdits[li].baseStart : Number.POSITIVE_INFINITY;
    const nextRight = ri < rightEdits.length ? rightEdits[ri].baseStart : Number.POSITIVE_INFINITY;
    const winStart = Math.min(nextLeft, nextRight);

    if (winStart > baseCursor) {
      pushClean(baseLines.slice(baseCursor, winStart));
    }

    let winEnd = winStart;
    const lStartIdx = li;
    const rStartIdx = ri;

    while (li < leftEdits.length && leftEdits[li].baseStart === winStart) {
      winEnd = Math.max(winEnd, leftEdits[li].baseEnd);
      li += 1;
    }
    while (ri < rightEdits.length && rightEdits[ri].baseStart === winStart) {
      winEnd = Math.max(winEnd, rightEdits[ri].baseEnd);
      ri += 1;
    }

    let expanded = true;
    while (expanded) {
      expanded = false;
      while (li < leftEdits.length && leftEdits[li].baseStart < winEnd) {
        winEnd = Math.max(winEnd, leftEdits[li].baseEnd);
        li += 1;
        expanded = true;
      }
      while (ri < rightEdits.length && rightEdits[ri].baseStart < winEnd) {
        winEnd = Math.max(winEnd, rightEdits[ri].baseEnd);
        ri += 1;
        expanded = true;
      }
    }

    const baseSlice = baseLines.slice(winStart, winEnd);
    const leftSlice = materializeWindow(
      baseLines,
      leftLines,
      leftEdits.slice(lStartIdx, li),
      winStart,
      winEnd,
    );
    const rightSlice = materializeWindow(
      baseLines,
      rightLines,
      rightEdits.slice(rStartIdx, ri),
      winStart,
      winEnd,
    );

    if (arraysEqual(leftSlice, baseSlice) && arraysEqual(rightSlice, baseSlice)) {
      pushClean(baseSlice);
    } else if (arraysEqual(leftSlice, rightSlice) || arraysEqual(rightSlice, baseSlice)) {
      chunks.push({
        id: chunks.length,
        kind: 'autoMergedLeft',
        baseLines: baseSlice,
        leftLines: leftSlice,
        rightLines: rightSlice,
        resolvedLines: [...leftSlice],
      });
    } else if (arraysEqual(leftSlice, baseSlice)) {
      chunks.push({
        id: chunks.length,
        kind: 'autoMergedRight',
        baseLines: baseSlice,
        leftLines: leftSlice,
        rightLines: rightSlice,
        resolvedLines: [...rightSlice],
      });
    } else {
      chunks.push({
        id: chunks.length,
        kind: 'conflict',
        baseLines: baseSlice,
        leftLines: leftSlice,
        rightLines: rightSlice,
        resolvedLines: null,
      });
    }

    baseCursor = winEnd;
  }

  if (baseCursor < baseLines.length) {
    pushClean(baseLines.slice(baseCursor));
  }

  return summarizeMerge(chunks);
}

export function resolveJsConflict(
  result: MergeResult,
  chunkId: number,
  resolution: ConflictResolution,
): MergeResult {
  const nextChunks = result.chunks.map((chunk) => {
    if (chunk.id !== chunkId) {
      return chunk;
    }
    let resolved: readonly string[];
    switch (resolution.kind) {
      case 'acceptLeft':
        resolved = [...chunk.leftLines];
        break;
      case 'acceptRight':
        resolved = [...chunk.rightLines];
        break;
      case 'acceptBoth':
        resolved = [...chunk.leftLines, ...chunk.rightLines];
        break;
      case 'acceptBase':
        resolved = [...chunk.baseLines];
        break;
      case 'custom':
        resolved = [...resolution.lines];
        break;
    }
    return { ...chunk, resolvedLines: resolved };
  });
  return summarizeMerge(nextChunks);
}

export function applyJsNonConflicting(result: MergeResult): string {
  const lines: string[] = [];
  for (const chunk of result.chunks) {
    if (chunk.resolvedLines !== null) {
      lines.push(...chunk.resolvedLines);
    } else {
      lines.push(
        '<<<<<<< LEFT',
        ...chunk.leftLines,
        '=======',
        ...chunk.rightLines,
        '>>>>>>> RIGHT',
      );
    }
  }
  return lines.length === 0 ? '' : `${lines.join('\n')}\n`;
}
