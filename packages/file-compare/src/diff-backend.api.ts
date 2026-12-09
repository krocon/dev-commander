export type DiffAlgorithm = 'myers' | 'patience' | 'histogram';

export type WhitespaceMode = 'exact' | 'ignoreTrim' | 'ignoreAll';

export interface DiffOptions {
  readonly algorithm: DiffAlgorithm;
  readonly whitespace: WhitespaceMode;
  readonly ignoreEol: boolean;
  readonly ignoreCase: boolean;
}

export const DEFAULT_DIFF_OPTIONS: DiffOptions = {
  algorithm: 'histogram',
  whitespace: 'exact',
  ignoreEol: true,
  ignoreCase: false,
};

export type DiffLineKind = 'equal' | 'added' | 'removed' | 'modified';

export interface InlineSegment {
  readonly text: string;
  readonly emphasized: boolean;
}

export interface DiffLine {
  readonly kind: DiffLineKind;
  readonly leftLine: number | null;
  readonly rightLine: number | null;
  readonly text: string;
}

export interface SideBySideRow {
  readonly leftLine: number | null;
  readonly rightLine: number | null;
  readonly leftText: string | null;
  readonly rightText: string | null;
  readonly kind: DiffLineKind;
  readonly leftSegments: readonly InlineSegment[];
  readonly rightSegments: readonly InlineSegment[];
  readonly hunkId: number | null;
}

export interface DiffHunk {
  readonly id: number;
  readonly leftStart: number;
  readonly leftCount: number;
  readonly rightStart: number;
  readonly rightCount: number;
  readonly kind: DiffLineKind;
}

export interface FullDiffResult {
  readonly added: number;
  readonly removed: number;
  readonly modified: number;
  readonly unchanged: number;
  readonly hunks: readonly DiffHunk[];
  readonly rows: readonly SideBySideRow[];
  readonly unifiedLines: readonly DiffLine[];
}

export type MergeChunkKind = 'clean' | 'autoMergedLeft' | 'autoMergedRight' | 'conflict';

export interface MergeChunk {
  readonly id: number;
  readonly kind: MergeChunkKind;
  readonly baseLines: readonly string[];
  readonly leftLines: readonly string[];
  readonly rightLines: readonly string[];
  readonly resolvedLines: readonly string[] | null;
}

export type ConflictResolution =
  | { readonly kind: 'acceptLeft' }
  | { readonly kind: 'acceptRight' }
  | { readonly kind: 'acceptBoth' }
  | { readonly kind: 'acceptBase' }
  | { readonly kind: 'custom'; readonly lines: readonly string[] };

export interface MergeResult {
  readonly chunks: readonly MergeChunk[];
  readonly conflictCount: number;
  readonly autoMergedCount: number;
  readonly hasConflicts: boolean;
  readonly lineEnding?: string;
  readonly trailingNewline?: boolean;
}

export type DirDiffStatus = 'identical' | 'modified' | 'leftOnly' | 'rightOnly';

export type DirDiffFilter = 'all' | 'differencesOnly' | 'leftOnly' | 'rightOnly' | 'identical';

export interface DirCompareOptions {
  readonly ignorePatterns: readonly string[];
  readonly respectGitignore: boolean;
  readonly detectBinary: boolean;
}

export const DEFAULT_DIR_COMPARE_OPTIONS: DirCompareOptions = {
  ignorePatterns: ['.git', 'node_modules', 'target', '.DS_Store', 'dist', '.angular'],
  respectGitignore: true,
  detectBinary: true,
};

export interface DirDiffEntry {
  readonly relPath: string;
  readonly isDir: boolean;
  readonly status: DirDiffStatus;
  readonly leftSize: number | null;
  readonly rightSize: number | null;
  readonly leftModifiedMs: number | null;
  readonly rightModifiedMs: number | null;
  readonly leftSha256: string | null;
  readonly rightSha256: string | null;
  readonly isBinary?: boolean;
}

export interface FileComparePair {
  readonly relPath: string;
  readonly leftLabel: string;
  readonly rightLabel: string;
  readonly leftContent: string;
  readonly rightContent: string;
}

export interface DiffBackendApi {
  readonly isDesktopLive?: boolean;
  computeDiff(left: string, right: string, options: DiffOptions): Promise<FullDiffResult>;
  applyHunkToLeft(left: string, right: string, hunk: DiffHunk): Promise<string>;
  applyHunkToRight(left: string, right: string, hunk: DiffHunk): Promise<string>;
  mergeThreeWay(base: string, left: string, right: string): Promise<MergeResult>;
  resolveConflict(
    result: MergeResult,
    chunkId: number,
    resolution: ConflictResolution,
  ): Promise<MergeResult>;
  applyNonConflicting(result: MergeResult): Promise<string>;
  compareDirectories(
    leftDir: string,
    rightDir: string,
    useSha256: boolean,
    filter: DirDiffFilter,
    options?: DirCompareOptions,
  ): Promise<DirDiffEntry[]>;
  syncEntryLeftToRight(
    leftDir: string,
    rightDir: string,
    relPath: string,
    deleteStale?: boolean,
  ): Promise<void>;
  syncEntryRightToLeft(
    leftDir: string,
    rightDir: string,
    relPath: string,
    deleteStale?: boolean,
  ): Promise<void>;
  readFilePair(leftDir: string, rightDir: string, relPath: string): Promise<FileComparePair>;
  readTextFile?(path: string): Promise<string>;
  saveTextFile?(path: string, content: string): Promise<void>;
}

import { DIFF_BACKEND_API } from './diff-backend.token';
export { DIFF_BACKEND_API };
export * from './diff-backend.in-memory';
