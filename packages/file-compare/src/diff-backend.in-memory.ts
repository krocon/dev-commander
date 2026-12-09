import { applyJsNonConflicting, mergeJsThreeWay, resolveJsConflict } from './diff-merge.helper';
export { applyJsNonConflicting, mergeJsThreeWay, resolveJsConflict } from './diff-merge.helper';
import { DEFAULT_DIFF_OPTIONS } from './diff-backend.api';
import type {
  DiffOptions,
  InlineSegment,
  DiffLine,
  SideBySideRow,
  DiffHunk,
  FullDiffResult,
  MergeChunk,
  ConflictResolution,
  MergeResult,
  DirDiffStatus,
  DirDiffFilter,
  DirDiffEntry,
  FileComparePair,
  DiffBackendApi,
} from './diff-backend.api';

interface ParsedLine {
  readonly display: string;
  readonly eol: string;
}

type EditOp =
  | {
      readonly kind: 'equal';
      readonly oldIndex: number;
      readonly newIndex: number;
      readonly len: number;
    }
  | {
      readonly kind: 'delete';
      readonly oldIndex: number;
      readonly oldLen: number;
      readonly newIndex: number;
    }
  | {
      readonly kind: 'insert';
      readonly oldIndex: number;
      readonly newIndex: number;
      readonly newLen: number;
    }
  | {
      readonly kind: 'replace';
      readonly oldIndex: number;
      readonly oldLen: number;
      readonly newIndex: number;
      readonly newLen: number;
    };

function parseLines(input: string): ParsedLine[] {
  if (input.length === 0) {
    return [];
  }
  const result: ParsedLine[] = [];
  let start = 0;
  for (let i = 0; i < input.length; i += 1) {
    if (input[i] === '\n') {
      if (i > start && input[i - 1] === '\r') {
        result.push({ display: input.slice(start, i - 1), eol: '\r\n' });
      } else {
        result.push({ display: input.slice(start, i), eol: '\n' });
      }
      start = i + 1;
    }
  }
  if (start < input.length) {
    const tail = input.slice(start);
    if (tail.endsWith('\r')) {
      result.push({ display: tail.slice(0, -1), eol: '\r' });
    } else {
      result.push({ display: tail, eol: '' });
    }
  }
  return result;
}

export function splitDisplayLines(input: string): string[] {
  return parseLines(input).map((line) => line.display);
}

function normalizeLine(line: ParsedLine, options: DiffOptions): string {
  let body = line.display;
  if (options.whitespace === 'ignoreTrim') {
    body = body.trim();
  } else if (options.whitespace === 'ignoreAll') {
    body = body.replace(/\s+/g, '');
  }
  if (options.ignoreCase) {
    body = body.toLowerCase();
  }
  return options.ignoreEol ? body : `${body}${line.eol}`;
}

interface RawStep {
  readonly tag: 'equal' | 'delete' | 'insert';
  readonly oldIndex: number;
  readonly newIndex: number;
}

/**
 * Computes Myers O(ND) shortest edit script over two string key arrays.
 */
export function computeMyersSteps(left: readonly string[], right: readonly string[]): RawStep[] {
  const n = left.length;
  const m = right.length;
  if (n === 0 && m === 0) {
    return [];
  }
  if (n === 0) {
    return right.map((_, idx) => ({ tag: 'insert', oldIndex: 0, newIndex: idx }));
  }
  if (m === 0) {
    return left.map((_, idx) => ({ tag: 'delete', oldIndex: idx, newIndex: 0 }));
  }

  const maxD = n + m;
  const offset = maxD;
  const v = new Int32Array(2 * maxD + 1);
  const trace: Int32Array[] = [];

  let foundD = maxD;
  outer: for (let d = 0; d <= maxD; d += 1) {
    trace.push(v.slice());
    for (let k = -d; k <= d; k += 2) {
      let x: number;
      if (k === -d || (k !== d && v[offset + k - 1] < v[offset + k + 1])) {
        x = v[offset + k + 1];
      } else {
        x = v[offset + k - 1] + 1;
      }
      let y = x - k;
      while (x < n && y < m && left[x] === right[y]) {
        x += 1;
        y += 1;
      }
      v[offset + k] = x;
      if (x >= n && y >= m) {
        foundD = d;
        break outer;
      }
    }
  }

  const steps: RawStep[] = [];
  let x = n;
  let y = m;

  for (let d = foundD; d > 0; d -= 1) {
    const prevV = trace[d];
    const k = x - y;
    let prevK: number;
    if (k === -d || (k !== d && prevV[offset + k - 1] < prevV[offset + k + 1])) {
      prevK = k + 1;
    } else {
      prevK = k - 1;
    }
    const prevX = prevV[offset + prevK];
    const prevY = prevX - prevK;

    while (x > prevX && y > prevY) {
      x -= 1;
      y -= 1;
      steps.push({ tag: 'equal', oldIndex: x, newIndex: y });
    }

    if (x === prevX) {
      y -= 1;
      steps.push({ tag: 'insert', oldIndex: x, newIndex: y });
    } else {
      x -= 1;
      steps.push({ tag: 'delete', oldIndex: x, newIndex: y });
    }
  }

  while (x > 0 && y > 0) {
    x -= 1;
    y -= 1;
    steps.push({ tag: 'equal', oldIndex: x, newIndex: y });
  }

  steps.reverse();
  return steps;
}

export function groupStepsToOps(steps: readonly RawStep[]): EditOp[] {
  const ops: EditOp[] = [];
  let idx = 0;

  while (idx < steps.length) {
    const current = steps[idx];
    if (current.tag === 'equal') {
      const oldStart = current.oldIndex;
      const newStart = current.newIndex;
      let len = 0;
      while (idx < steps.length && steps[idx].tag === 'equal') {
        len += 1;
        idx += 1;
      }
      ops.push({ kind: 'equal', oldIndex: oldStart, newIndex: newStart, len });
      continue;
    }

    let oldStart = current.oldIndex;
    let newStart = current.newIndex;
    let oldLen = 0;
    let newLen = 0;
    let sawDelete = false;
    let sawInsert = false;

    while (idx < steps.length && steps[idx].tag !== 'equal') {
      const step = steps[idx];
      if (step.tag === 'delete') {
        if (!sawDelete) {
          oldStart = step.oldIndex;
          sawDelete = true;
        }
        oldLen += 1;
      } else {
        if (!sawInsert) {
          newStart = step.newIndex;
          sawInsert = true;
        }
        newLen += 1;
      }
      idx += 1;
    }

    if (oldLen > 0 && newLen > 0) {
      ops.push({ kind: 'replace', oldIndex: oldStart, oldLen, newIndex: newStart, newLen });
    } else if (oldLen > 0) {
      ops.push({ kind: 'delete', oldIndex: oldStart, oldLen, newIndex: newStart });
    } else if (newLen > 0) {
      ops.push({ kind: 'insert', oldIndex: oldStart, newIndex: newStart, newLen });
    }
  }

  return ops;
}

function tokenizeInline(text: string): string[] {
  const matches = text.match(/[A-Za-z0-9_]+|\s+|[^\sA-Za-z0-9_]/g);
  return matches ?? [];
}

function pushSegment(segments: InlineSegment[], text: string, emphasized: boolean): void {
  if (text.length === 0) {
    return;
  }
  const last = segments[segments.length - 1];
  if (last && last.emphasized === emphasized) {
    segments[segments.length - 1] = { text: `${last.text}${text}`, emphasized };
    return;
  }
  segments.push({ text, emphasized });
}

function normalizeInlineToken(token: string, options: DiffOptions): string {
  let out = token;
  if (options.whitespace === 'ignoreAll' && /^\s+$/.test(out)) {
    out = '';
  }
  if (options.ignoreCase) {
    out = out.toLowerCase();
  }
  return out;
}

export function computeJsInlineSegments(
  left: string,
  right: string,
  options: DiffOptions,
): readonly [readonly InlineSegment[], readonly InlineSegment[]] {
  if (left.length === 0 && right.length === 0) {
    return [[], []];
  }
  if (left.length > 4096 || right.length > 4096) {
    return [
      [{ text: left, emphasized: left !== right }],
      [{ text: right, emphasized: left !== right }],
    ];
  }

  const leftTokens = tokenizeInline(left);
  const rightTokens = tokenizeInline(right);
  const leftKeys = leftTokens.map((t) => normalizeInlineToken(t, options));
  const rightKeys = rightTokens.map((t) => normalizeInlineToken(t, options));
  const ops = groupStepsToOps(computeMyersSteps(leftKeys, rightKeys));

  const leftSegments: InlineSegment[] = [];
  const rightSegments: InlineSegment[] = [];

  for (const op of ops) {
    if (op.kind === 'equal') {
      for (let i = 0; i < op.len; i += 1) {
        pushSegment(leftSegments, leftTokens[op.oldIndex + i], false);
        pushSegment(rightSegments, rightTokens[op.newIndex + i], false);
      }
    } else if (op.kind === 'delete') {
      for (let i = 0; i < op.oldLen; i += 1) {
        pushSegment(leftSegments, leftTokens[op.oldIndex + i], true);
      }
    } else if (op.kind === 'insert') {
      for (let i = 0; i < op.newLen; i += 1) {
        pushSegment(rightSegments, rightTokens[op.newIndex + i], true);
      }
    } else {
      for (let i = 0; i < op.oldLen; i += 1) {
        pushSegment(leftSegments, leftTokens[op.oldIndex + i], true);
      }
      for (let i = 0; i < op.newLen; i += 1) {
        pushSegment(rightSegments, rightTokens[op.newIndex + i], true);
      }
    }
  }

  return [leftSegments, rightSegments];
}

export function computeJsDiff(
  left: string,
  right: string,
  options: DiffOptions = DEFAULT_DIFF_OPTIONS,
): FullDiffResult {
  const leftParsed = parseLines(left);
  const rightParsed = parseLines(right);
  const leftKeys = leftParsed.map((line) => normalizeLine(line, options));
  const rightKeys = rightParsed.map((line) => normalizeLine(line, options));
  const ops = groupStepsToOps(computeMyersSteps(leftKeys, rightKeys));

  const hunks: DiffHunk[] = [];
  const rows: SideBySideRow[] = [];
  const unifiedLines: DiffLine[] = [];

  let added = 0;
  let removed = 0;
  let modified = 0;
  let unchanged = 0;

  for (const op of ops) {
    if (op.kind === 'equal') {
      unchanged += op.len;
      for (let i = 0; i < op.len; i += 1) {
        const lIdx = op.oldIndex + i;
        const rIdx = op.newIndex + i;
        const lText = leftParsed[lIdx].display;
        const rText = rightParsed[rIdx].display;
        rows.push({
          leftLine: lIdx + 1,
          rightLine: rIdx + 1,
          leftText: lText,
          rightText: rText,
          kind: 'equal',
          leftSegments: [],
          rightSegments: [],
          hunkId: null,
        });
        unifiedLines.push({
          kind: 'equal',
          leftLine: lIdx + 1,
          rightLine: rIdx + 1,
          text: lText,
        });
      }
    } else if (op.kind === 'delete') {
      const hunkId = hunks.length;
      hunks.push({
        id: hunkId,
        leftStart: op.oldIndex + 1,
        leftCount: op.oldLen,
        rightStart: op.newIndex + 1,
        rightCount: 0,
        kind: 'removed',
      });
      removed += op.oldLen;
      for (let i = 0; i < op.oldLen; i += 1) {
        const lIdx = op.oldIndex + i;
        const lText = leftParsed[lIdx].display;
        rows.push({
          leftLine: lIdx + 1,
          rightLine: null,
          leftText: lText,
          rightText: null,
          kind: 'removed',
          leftSegments: [],
          rightSegments: [],
          hunkId,
        });
        unifiedLines.push({
          kind: 'removed',
          leftLine: lIdx + 1,
          rightLine: null,
          text: lText,
        });
      }
    } else if (op.kind === 'insert') {
      const hunkId = hunks.length;
      hunks.push({
        id: hunkId,
        leftStart: op.oldIndex + 1,
        leftCount: 0,
        rightStart: op.newIndex + 1,
        rightCount: op.newLen,
        kind: 'added',
      });
      added += op.newLen;
      for (let i = 0; i < op.newLen; i += 1) {
        const rIdx = op.newIndex + i;
        const rText = rightParsed[rIdx].display;
        rows.push({
          leftLine: null,
          rightLine: rIdx + 1,
          leftText: null,
          rightText: rText,
          kind: 'added',
          leftSegments: [],
          rightSegments: [],
          hunkId,
        });
        unifiedLines.push({
          kind: 'added',
          leftLine: null,
          rightLine: rIdx + 1,
          text: rText,
        });
      }
    } else {
      const hunkId = hunks.length;
      hunks.push({
        id: hunkId,
        leftStart: op.oldIndex + 1,
        leftCount: op.oldLen,
        rightStart: op.newIndex + 1,
        rightCount: op.newLen,
        kind: 'modified',
      });
      const paired = Math.min(op.oldLen, op.newLen);
      modified += paired;
      removed += op.oldLen - paired;
      added += op.newLen - paired;

      for (let i = 0; i < paired; i += 1) {
        const lIdx = op.oldIndex + i;
        const rIdx = op.newIndex + i;
        const lText = leftParsed[lIdx].display;
        const rText = rightParsed[rIdx].display;
        const [leftSegments, rightSegments] = computeJsInlineSegments(lText, rText, options);
        rows.push({
          leftLine: lIdx + 1,
          rightLine: rIdx + 1,
          leftText: lText,
          rightText: rText,
          kind: 'modified',
          leftSegments,
          rightSegments,
          hunkId,
        });
      }
      for (let i = paired; i < op.oldLen; i += 1) {
        const lIdx = op.oldIndex + i;
        rows.push({
          leftLine: lIdx + 1,
          rightLine: null,
          leftText: leftParsed[lIdx].display,
          rightText: null,
          kind: 'removed',
          leftSegments: [],
          rightSegments: [],
          hunkId,
        });
      }
      for (let i = paired; i < op.newLen; i += 1) {
        const rIdx = op.newIndex + i;
        rows.push({
          leftLine: null,
          rightLine: rIdx + 1,
          leftText: null,
          rightText: rightParsed[rIdx].display,
          kind: 'added',
          leftSegments: [],
          rightSegments: [],
          hunkId,
        });
      }
      for (let i = 0; i < op.oldLen; i += 1) {
        const lIdx = op.oldIndex + i;
        unifiedLines.push({
          kind: 'removed',
          leftLine: lIdx + 1,
          rightLine: null,
          text: leftParsed[lIdx].display,
        });
      }
      for (let i = 0; i < op.newLen; i += 1) {
        const rIdx = op.newIndex + i;
        unifiedLines.push({
          kind: 'added',
          leftLine: null,
          rightLine: rIdx + 1,
          text: rightParsed[rIdx].display,
        });
      }
    }
  }

  return {
    added,
    removed,
    modified,
    unchanged,
    hunks,
    rows,
    unifiedLines,
  };
}

function joinLinesWithStyle(
  lines: readonly string[],
  trailingNewline: boolean,
  eol: string,
): string {
  if (lines.length === 0) {
    return '';
  }
  const joined = lines.join(eol);
  return trailingNewline ? `${joined}${eol}` : joined;
}

export function applyJsHunkToLeft(left: string, right: string, hunk: DiffHunk): string {
  const leftLines = splitDisplayLines(left);
  const rightLines = splitDisplayLines(right);
  const lStart = Math.min(Math.max(0, hunk.leftStart - 1), leftLines.length);
  const rStart = Math.min(Math.max(0, hunk.rightStart - 1), rightLines.length);
  const replacement = rightLines.slice(rStart, rStart + hunk.rightCount);
  leftLines.splice(lStart, hunk.leftCount, ...replacement);
  const eol = (left.length === 0 ? right : left).includes('\r\n') ? '\r\n' : '\n';
  const trailing = left.length === 0 ? right.endsWith('\n') : left.endsWith('\n');
  return joinLinesWithStyle(leftLines, trailing, eol);
}

export function applyJsHunkToRight(left: string, right: string, hunk: DiffHunk): string {
  const leftLines = splitDisplayLines(left);
  const rightLines = splitDisplayLines(right);
  const lStart = Math.min(Math.max(0, hunk.leftStart - 1), leftLines.length);
  const rStart = Math.min(Math.max(0, hunk.rightStart - 1), rightLines.length);
  const replacement = leftLines.slice(lStart, lStart + hunk.leftCount);
  rightLines.splice(rStart, hunk.rightCount, ...replacement);
  const eol = (right.length === 0 ? left : right).includes('\r\n') ? '\r\n' : '\n';
  const trailing = right.length === 0 ? left.endsWith('\n') : right.endsWith('\n');
  return joinLinesWithStyle(rightLines, trailing, eol);
}

function deterministicPseudoHash(content: string): string {
  let h1 = 0xdeadbeef;
  let h2 = 0x41c6ce57;
  for (let i = 0; i < content.length; i += 1) {
    const ch = content.charCodeAt(i);
    h1 = Math.imul(h1 ^ ch, 2654435761);
    h2 = Math.imul(h2 ^ ch, 1597334677);
  }
  h1 = Math.imul(h1 ^ (h1 >>> 16), 2246822507) ^ Math.imul(h2 ^ (h2 >>> 13), 3266489909);
  h2 = Math.imul(h2 ^ (h2 >>> 16), 2246822507) ^ Math.imul(h1 ^ (h1 >>> 13), 3266489909);
  return `${(h1 >>> 0).toString(16).padStart(8, '0')}${(h2 >>> 0).toString(16).padStart(8, '0')}`;
}

interface VirtualFileRecord {
  content: string;
  modifiedMs: number;
}

/**
 * Pure TypeScript standalone backend fallback for browser dev mode and Vitest unit tests.
 */
export class InMemoryDiffBackend implements DiffBackendApi {
  private readonly leftTree = new Map<string, VirtualFileRecord>();
  private readonly rightTree = new Map<string, VirtualFileRecord>();

  constructor() {
    const now = 1_765_000_000_000;
    this.leftTree.set('Cargo.toml', {
      content: '[workspace]\nmembers = [\n  "crates/dc-core",\n  "crates/dc-diff",\n]\n',
      modifiedMs: now - 30_000,
    });
    this.rightTree.set('Cargo.toml', {
      content:
        '[workspace]\nmembers = [\n  "crates/dc-core",\n  "crates/dc-diff",\n  "crates/dc-git",\n]\n',
      modifiedMs: now - 10_000,
    });

    this.leftTree.set('src/diff.rs', {
      content:
        'pub fn compute_diff(left: &str, right: &str) -> usize {\n  let mode = "myers";\n  left.lines().count() + right.lines().count()\n}\n',
      modifiedMs: now - 40_000,
    });
    this.rightTree.set('src/diff.rs', {
      content:
        'pub fn compute_diff(left: &str, right: &str, ignore_ws: bool) -> usize {\n  let mode = "histogram";\n  if ignore_ws { return 0; }\n  left.lines().count() + right.lines().count()\n}\n',
      modifiedMs: now - 5_000,
    });

    this.leftTree.set('src/theme.css', {
      content: ':root {\n  --dc-accent: #2563eb;\n}\n',
      modifiedMs: now - 60_000,
    });
    this.rightTree.set('src/theme.css', {
      content: ':root {\n  --dc-accent: #2563eb;\n}\n',
      modifiedMs: now - 60_000,
    });

    this.leftTree.set('docs/legacy-notes.md', {
      content: '# Legacy Notes\n\nRemoved in the feature branch.\n',
      modifiedMs: now - 90_000,
    });

    this.rightTree.set('src/merge.rs', {
      content:
        'pub fn merge_three_way(base: &str, left: &str, right: &str) -> String {\n  format!("{base}{left}{right}")\n}\n',
      modifiedMs: now - 2_000,
    });
  }

  async computeDiff(left: string, right: string, options: DiffOptions): Promise<FullDiffResult> {
    return computeJsDiff(left, right, options);
  }

  async applyHunkToLeft(left: string, right: string, hunk: DiffHunk): Promise<string> {
    return applyJsHunkToLeft(left, right, hunk);
  }

  async applyHunkToRight(left: string, right: string, hunk: DiffHunk): Promise<string> {
    return applyJsHunkToRight(left, right, hunk);
  }

  async mergeThreeWay(base: string, left: string, right: string): Promise<MergeResult> {
    return mergeJsThreeWay(base, left, right);
  }

  async resolveConflict(
    result: MergeResult,
    chunkId: number,
    resolution: ConflictResolution,
  ): Promise<MergeResult> {
    return resolveJsConflict(result, chunkId, resolution);
  }

  async applyNonConflicting(result: MergeResult): Promise<string> {
    return applyJsNonConflicting(result);
  }

  async compareDirectories(
    _leftDir: string,
    _rightDir: string,
    useSha256: boolean,
    filter: DirDiffFilter,
  ): Promise<DirDiffEntry[]> {
    const keys = new Set<string>([...this.leftTree.keys(), ...this.rightTree.keys()]);
    const sorted = [...keys].sort((a, b) => a.localeCompare(b));
    const entries: DirDiffEntry[] = [];

    for (const relPath of sorted) {
      const left = this.leftTree.get(relPath);
      const right = this.rightTree.get(relPath);

      let status: DirDiffStatus;
      let leftSha256: string | null = null;
      let rightSha256: string | null = null;

      if (left && !right) {
        status = 'leftOnly';
        leftSha256 = useSha256 ? deterministicPseudoHash(left.content) : null;
      } else if (!left && right) {
        status = 'rightOnly';
        rightSha256 = useSha256 ? deterministicPseudoHash(right.content) : null;
      } else if (left && right) {
        if (useSha256) {
          leftSha256 = deterministicPseudoHash(left.content);
          rightSha256 = deterministicPseudoHash(right.content);
          status = leftSha256 === rightSha256 ? 'identical' : 'modified';
        } else {
          status =
            left.content.length === right.content.length && left.modifiedMs === right.modifiedMs
              ? 'identical'
              : 'modified';
        }
      } else {
        continue;
      }

      if (filter === 'differencesOnly' && status === 'identical') {
        continue;
      }
      if (filter === 'leftOnly' && status !== 'leftOnly') {
        continue;
      }
      if (filter === 'rightOnly' && status !== 'rightOnly') {
        continue;
      }
      if (filter === 'identical' && status !== 'identical') {
        continue;
      }

      entries.push({
        relPath,
        isDir: false,
        status,
        leftSize: left ? left.content.length : null,
        rightSize: right ? right.content.length : null,
        leftModifiedMs: left ? left.modifiedMs : null,
        rightModifiedMs: right ? right.modifiedMs : null,
        leftSha256,
        rightSha256,
      });
    }

    return entries;
  }

  async syncEntryLeftToRight(_leftDir: string, _rightDir: string, relPath: string): Promise<void> {
    const left = this.leftTree.get(relPath);
    if (left) {
      this.rightTree.set(relPath, { ...left });
    }
  }

  async syncEntryRightToLeft(_leftDir: string, _rightDir: string, relPath: string): Promise<void> {
    const right = this.rightTree.get(relPath);
    if (right) {
      this.leftTree.set(relPath, { ...right });
    }
  }

  async readFilePair(leftDir: string, rightDir: string, relPath: string): Promise<FileComparePair> {
    const left = this.leftTree.get(relPath);
    const right = this.rightTree.get(relPath);
    return {
      relPath,
      leftLabel: `${leftDir}/${relPath}`,
      rightLabel: `${rightDir}/${relPath}`,
      leftContent: left?.content ?? '',
      rightContent: right?.content ?? '',
    };
  }

  async readTextFile(path: string): Promise<string> {
    const norm = path.replace(/^[^/]+\//, '');
    return this.leftTree.get(norm)?.content ?? this.rightTree.get(norm)?.content ?? '';
  }

  async saveTextFile(path: string, content: string): Promise<void> {
    const norm = path.replace(/^[^/]+\//, '');
    if (this.leftTree.has(norm)) {
      this.leftTree.set(norm, { content, modifiedMs: Date.now() });
    } else {
      this.rightTree.set(norm, { content, modifiedMs: Date.now() });
    }
  }
}
