import { InjectionToken } from '@angular/core';

export type BranchKind = 'local' | 'remote' | 'tag';

export interface BranchRef {
  readonly name: string;
  readonly kind: BranchKind;
  readonly isHead: boolean;
  readonly targetHash: string;
}

export interface BranchTreeNode {
  readonly id: string;
  readonly label: string;
  readonly fullName?: string;
  readonly kind?: BranchKind;
  readonly isFolder: boolean;
  readonly isHead: boolean;
  readonly targetHash?: string;
  readonly children: readonly BranchTreeNode[];
}

export interface CommitEntry {
  readonly hash: string;
  readonly shortHash: string;
  readonly author: string;
  readonly timestamp: string;
  readonly subject: string;
  readonly parents: readonly string[];
  readonly refs: readonly string[];
  readonly lane: number;
}

export interface GraphEdge {
  readonly fromLane: number;
  readonly toLane: number;
  readonly colorIndex: number;
}

export interface CommitGraphRow {
  readonly commit: CommitEntry;
  readonly lane: number;
  readonly colorIndex: number;
  readonly edges: readonly GraphEdge[];
  readonly activeLanes: readonly number[];
}

export interface CommitFilter {
  readonly text?: string;
  readonly regex?: boolean;
  readonly caseSensitive?: boolean;
  readonly branch?: string;
  readonly author?: string;
  readonly since?: string;
  readonly until?: string;
  readonly path?: string;
  readonly limit?: number;
  readonly offset?: number;
}

export type FileStatusKind =
  'modified' | 'added' | 'deleted' | 'renamed' | 'untracked' | 'conflicted';

export interface WorkingTreeFile {
  readonly path: string;
  readonly oldPath?: string;
  readonly status: FileStatusKind;
  readonly staged: boolean;
  readonly unstaged: boolean;
}

export interface GitStatusSummary {
  readonly branch?: string;
  readonly headHash?: string;
  readonly detached: boolean;
  readonly ahead: number;
  readonly behind: number;
  readonly files: readonly WorkingTreeFile[];
  readonly hasConflicts: boolean;
}

export interface ChangedFileEntry {
  readonly path: string;
  readonly oldPath?: string;
  readonly status: FileStatusKind;
  readonly additions: number;
  readonly deletions: number;
}

export interface CommitDetail {
  readonly commit: CommitEntry;
  readonly authorEmail: string;
  readonly body: string;
  readonly changedFiles: readonly ChangedFileEntry[];
}

export interface MergeBranchResult {
  readonly merged: boolean;
  readonly hasConflicts: boolean;
  readonly conflictingFiles: readonly string[];
  readonly output: string;
}

export interface WorktreeInfo {
  readonly path: string;
  readonly headHash: string;
  readonly branch?: string;
  readonly isBare: boolean;
  readonly isMain: boolean;
  readonly isDetached: boolean;
}

export interface StashEntry {
  readonly index: number;
  readonly reference: string;
  readonly branch: string;
  readonly message: string;
  readonly timestamp: string;
}

export interface BlameLine {
  readonly lineNumber: number;
  readonly commitHash: string;
  readonly shortHash: string;
  readonly author: string;
  readonly timestamp: string;
  readonly summary: string;
  readonly content: string;
}

export type GutterDiffHunkKind = 'added' | 'modified' | 'deleted';

export interface GutterDiffHunk {
  readonly startLine: number;
  readonly lineCount: number;
  readonly kind: GutterDiffHunkKind;
  readonly oldStartLine: number;
  readonly oldLineCount: number;
  readonly originalLines: readonly string[];
}

export interface RemoteInfo {
  readonly name: string;
  readonly fetchUrl: string;
  readonly pushUrl: string;
}

export interface GitFileDiffPair {
  readonly path: string;
  readonly leftLabel: string;
  readonly rightLabel: string;
  readonly leftContent: string;
  readonly rightContent: string;
}

export type ResetMode = 'soft' | 'mixed' | 'hard';
export type PrMergeStrategy = 'merge' | 'squash' | 'rebase';
export type RebaseTodoAction = 'pick' | 'reword' | 'edit' | 'squash' | 'fixup' | 'drop';

export interface GitHunkPatchRequest {
  readonly filePath: string;
  readonly oldStart: number;
  readonly oldCount: number;
  readonly newStart: number;
  readonly newCount: number;
  readonly lines: readonly string[];
  readonly selectedLineIndices?: readonly number[];
  readonly reverse?: boolean;
}

export interface GitChangelistRecord {
  readonly id: string;
  readonly name: string;
  readonly comment: string;
  readonly isDefault: boolean;
  readonly files: readonly string[];
}

export interface GitShelvedPatchRecord {
  readonly id: string;
  readonly name: string;
  readonly createdAtMs: number;
  readonly files: readonly string[];
  readonly patchFile: string;
  readonly baseCommit?: string | null;
}

export interface GitChangelistState {
  readonly activeChangelistId: string;
  readonly changelists: readonly GitChangelistRecord[];
  readonly shelf: readonly GitShelvedPatchRecord[];
}

export interface GitRebasePlanItem {
  readonly hash: string;
  readonly action: RebaseTodoAction;
  readonly subject: string;
  readonly newMessage?: string | null;
}

export interface GitInteractiveRebaseResult {
  readonly completed: boolean;
  readonly hasConflicts: boolean;
  readonly pausedForEdit: boolean;
  readonly recoveryRef: string;
  readonly recoveryCommit: string;
  readonly output: string;
}

export interface GitPullRequestSummary {
  readonly number: number;
  readonly title: string;
  readonly author: string;
  readonly sourceBranch: string;
  readonly targetBranch: string;
  readonly state: 'open' | 'merged' | 'closed' | 'draft';
  readonly ciStatus: 'passed' | 'failed' | 'pending' | 'unknown';
  readonly reviewDecision: string;
  readonly commentCount: number;
  readonly url: string;
  readonly updatedAt: string;
  readonly provider: 'gitHub' | 'gitLab' | 'mock';
}

export interface GitPullRequestComment {
  readonly id: string;
  readonly author: string;
  readonly body: string;
  readonly createdAt: string;
  readonly filePath?: string | null;
  readonly line?: number | null;
  readonly resolved: boolean;
}

export interface GitPullRequestDetail {
  readonly summary: GitPullRequestSummary;
  readonly body: string;
  readonly changedFiles: readonly string[];
  readonly comments: readonly GitPullRequestComment[];
}

export interface GitConflictThreeWayPayload {
  readonly path: string;
  readonly base: string;
  readonly left: string;
  readonly right: string;
}

export type GitCommitStyle = 'conventional' | 'freeform';

export interface GitCommitMessageResult {
  readonly message: string;
  readonly styleDetected: GitCommitStyle;
  readonly excludedFiles: number;
  readonly redactedSecrets: number;
  readonly truncated: boolean;
  readonly providerLabel: string;
  readonly model: string;
}

export interface GitPrDescriptionResult {
  readonly title: string;
  readonly description: string;
  readonly baseBranch: string;
  readonly headBranch: string;
  readonly commitCount: number;
  readonly excludedFiles: number;
  readonly redactedSecrets: number;
  readonly truncated: boolean;
  readonly providerLabel: string;
  readonly model: string;
}

export interface GitExplainChangesResult {
  readonly target: string;
  readonly summary: string;
  readonly keyChanges: readonly string[];
  readonly risks: readonly string[];
  readonly excludedFiles: number;
  readonly redactedSecrets: number;
  readonly truncated: boolean;
  readonly providerLabel: string;
  readonly model: string;
}

export interface GitMergeSuggestionResult {
  readonly filePath: string;
  readonly resolvedContent: string;
  readonly explanation: string;
  readonly redactedSecrets: number;
  readonly providerLabel: string;
  readonly model: string;
}

export interface GitBranchReviewFinding {
  readonly id: string;
  readonly filePath: string;
  readonly line: number;
  readonly category: 'bug' | 'security' | 'performance' | 'maintainability' | 'missingTest';
  readonly severity: 'critical' | 'high' | 'medium' | 'low';
  readonly title: string;
  readonly message: string;
  readonly suggestedFix?: string | null;
}

export interface GitBranchReviewResult {
  readonly baseBranch: string;
  readonly headBranch: string;
  readonly findings: readonly GitBranchReviewFinding[];
  readonly excludedFiles: number;
  readonly redactedSecrets: number;
  readonly truncated: boolean;
  readonly providerLabel: string;
  readonly model: string;
}

export interface GitFileHistoryOptions {
  readonly branch?: string;
  readonly startLine?: number;
  readonly endLine?: number;
}

export interface GitFileRevisionDiffOptions {
  readonly commitHash: string;
  readonly baseCommitHash?: string;
  readonly compareWithLocal?: boolean;
}

export interface GitBackendApi {
  readonly isDesktopLive?: boolean;
  getStatus(repoPath: string): Promise<GitStatusSummary>;
  logCommits(repoPath: string, filter: CommitFilter): Promise<readonly CommitGraphRow[]>;
  getCommitDetail(repoPath: string, hash: string): Promise<CommitDetail>;
  getCommitFileDiff(repoPath: string, hash: string, filePath: string): Promise<GitFileDiffPair>;
  getWorkingTreeFileDiff(repoPath: string, filePath: string): Promise<GitFileDiffPair>;
  listBranchesAndTags(repoPath: string): Promise<readonly BranchRef[]>;
  checkoutBranch(repoPath: string, name: string): Promise<void>;
  createBranch(
    repoPath: string,
    name: string,
    startPoint?: string,
    checkout?: boolean,
  ): Promise<void>;
  renameBranch?(repoPath: string, oldName: string, newName: string): Promise<void>;
  deleteBranch(repoPath: string, name: string, force?: boolean): Promise<void>;
  mergeBranch(repoPath: string, branch: string): Promise<MergeBranchResult>;
  stageFile(repoPath: string, filePath: string): Promise<void>;
  unstageFile(repoPath: string, filePath: string): Promise<void>;
  rollbackFile?(repoPath: string, filePath: string): Promise<void>;
  commit(repoPath: string, message: string, amend?: boolean, sign?: boolean): Promise<string>;
  push(
    repoPath: string,
    options?: {
      readonly remote?: string;
      readonly branch?: string;
      readonly setUpstream?: boolean;
      readonly forceWithLease?: boolean;
    },
  ): Promise<string>;
  pull?(
    repoPath: string,
    options?: { readonly remote?: string; readonly branch?: string; readonly rebase?: boolean },
  ): Promise<string>;
  fetch?(repoPath: string, remote?: string, prune?: boolean): Promise<string>;
  cloneRepo?(
    url: string,
    destination: string,
    onProgress?: (line: string) => void,
  ): Promise<string>;
  reset?(repoPath: string, target: string, mode: ResetMode): Promise<string>;
  rebase?(repoPath: string, upstream: string): Promise<MergeBranchResult>;
  cherryPick?(repoPath: string, commit: string): Promise<MergeBranchResult>;
  revertCommit?(repoPath: string, commit: string): Promise<MergeBranchResult>;
  createTag?(repoPath: string, name: string, target?: string, message?: string): Promise<void>;
  deleteTag?(repoPath: string, name: string): Promise<void>;
  addRemote?(repoPath: string, name: string, url: string): Promise<void>;
  removeRemote?(repoPath: string, name: string): Promise<void>;
  applyPatch?(repoPath: string, patch: string, checkOnly?: boolean): Promise<string>;
  listWorktrees(repoPath: string): Promise<readonly WorktreeInfo[]>;
  addWorktree(
    repoPath: string,
    worktreePath: string,
    branch: string,
    createBranch: boolean,
  ): Promise<WorktreeInfo>;
  removeWorktree(repoPath: string, worktreePath: string, force?: boolean): Promise<void>;
  stashPush(repoPath: string, message?: string, includeUntracked?: boolean): Promise<void>;
  stashList(repoPath: string): Promise<readonly StashEntry[]>;
  stashPop(repoPath: string, index: number): Promise<void>;
  stashApply?(repoPath: string, index: number): Promise<void>;
  stashDrop?(repoPath: string, index: number): Promise<void>;
  createPatch(repoPath: string, commitOrRange?: string): Promise<string>;
  blameFile(repoPath: string, filePath: string, revision?: string): Promise<readonly BlameLine[]>;
  fileHistory(
    repoPath: string,
    filePath: string,
    limit?: number,
    options?: GitFileHistoryOptions,
  ): Promise<readonly CommitGraphRow[]>;
  getFileRevisionsDiff?(
    repoPath: string,
    filePath: string,
    options: GitFileRevisionDiffOptions,
  ): Promise<GitFileDiffPair>;
  gutterDiffHunks(repoPath: string, filePath: string): Promise<readonly GutterDiffHunk[]>;
  listRemotes(repoPath: string): Promise<readonly RemoteInfo[]>;
  suggestCommitMessage(repoPath: string, stagedFiles: readonly WorkingTreeFile[]): Promise<string>;
  suggestConventionalScopes?(changedPaths: readonly string[]): Promise<readonly string[]>;
  // Real LLM-backed AI Git Workflows (Prompt 017)
  generateCommitMessageAi?(
    repoPath: string,
    providerId?: string | null,
    model?: string | null,
  ): Promise<GitCommitMessageResult>;
  generatePrDescriptionAi?(
    repoPath: string,
    baseBranch: string,
    headBranch?: string | null,
    providerId?: string | null,
    model?: string | null,
  ): Promise<GitPrDescriptionResult>;
  explainChangesAi?(
    repoPath: string,
    commitOrRange: string,
    providerId?: string | null,
    model?: string | null,
  ): Promise<GitExplainChangesResult>;
  suggestMergeResolutionAi?(
    repoPath: string | null,
    filePath: string,
    baseContent: string,
    leftContent: string,
    rightContent: string,
    providerId?: string | null,
    model?: string | null,
  ): Promise<GitMergeSuggestionResult>;
  reviewBranchDiffAi?(
    repoPath: string,
    baseBranch: string,
    headBranch?: string | null,
    providerId?: string | null,
    model?: string | null,
  ): Promise<GitBranchReviewResult>;
  // Hunk / Line Staging & Conflict 3-Way
  diffFileUnified?(repoPath: string, filePath: string, cached?: boolean): Promise<string>;
  parseDiffHunks?(unifiedDiff: string): Promise<readonly GitHunkPatchRequest[]>;
  buildHunkPatch?(request: GitHunkPatchRequest): Promise<string>;
  stageHunkPatch?(repoPath: string, patch: string): Promise<void>;
  unstageHunkPatch?(repoPath: string, patch: string): Promise<void>;
  revertHunkPatch?(repoPath: string, patch: string): Promise<void>;
  getConflictVersions?(repoPath: string, filePath: string): Promise<GitConflictThreeWayPayload>;
  // Changelists & Shelf
  loadChangelists?(repoPath: string): Promise<GitChangelistState>;
  createChangelist?(repoPath: string, name: string, comment?: string): Promise<GitChangelistState>;
  deleteChangelist?(repoPath: string, changelistId: string): Promise<GitChangelistState>;
  assignChangelistFiles?(
    repoPath: string,
    changelistId: string,
    files: readonly string[],
  ): Promise<GitChangelistState>;
  shelveChanges?(
    repoPath: string,
    name: string,
    files: readonly string[],
    revertAfterShelve?: boolean,
  ): Promise<GitChangelistState>;
  unshelvePatch?(
    repoPath: string,
    shelfId: string,
    selectedFiles?: readonly string[],
    removeAfterUnshelve?: boolean,
  ): Promise<GitChangelistState>;
  readShelvedPatch?(repoPath: string, shelfId: string): Promise<string>;
  // Interactive Rebase
  executeInteractiveRebase?(
    repoPath: string,
    baseCommit: string,
    plan: readonly GitRebasePlanItem[],
  ): Promise<GitInteractiveRebaseResult>;
  abortRebase?(repoPath: string): Promise<void>;
  continueRebase?(repoPath: string): Promise<string>;
  // Pull Requests / Merge Requests
  listPullRequests?(repoPath: string): Promise<readonly GitPullRequestSummary[]>;
  getPullRequestDetail?(repoPath: string, number: number): Promise<GitPullRequestDetail | null>;
  getPullRequestDiff?(repoPath: string, number: number): Promise<string>;
  checkoutPullRequest?(repoPath: string, number: number): Promise<string>;
  commentPullRequest?(repoPath: string, number: number, body: string): Promise<string>;
  approvePullRequest?(repoPath: string, number: number, body?: string): Promise<string>;
  mergePullRequest?(repoPath: string, number: number, strategy?: PrMergeStrategy): Promise<string>;
}

export const GIT_BACKEND_API = new InjectionToken<GitBackendApi>('DC_GIT_BACKEND_API', {
  providedIn: 'root',
  factory: () => new InMemoryGitBackend(),
});

const GRAPH_COLOR_COUNT = 8;

interface TrieNode {
  readonly folders: Map<string, TrieNode>;
  readonly leaves: Map<string, BranchRef>;
}

/**
 * Deterministically groups flat branch/tag references into `HEAD`, `Local`, `Remote`, and `Tags`
 * sections with nested prefix folders (`feat/`, `fix/`, `origin/`).
 */
export function buildBranchTree(refs: readonly BranchRef[]): BranchTreeNode[] {
  const sections: BranchTreeNode[] = [];
  const headRef = refs.find((r) => r.isHead);
  if (headRef) {
    sections.push({
      id: 'section:head',
      label: `HEAD (${headRef.name})`,
      fullName: headRef.name,
      kind: headRef.kind,
      isFolder: false,
      isHead: true,
      targetHash: headRef.targetHash,
      children: [],
    });
  }

  sections.push({
    id: 'section:local',
    label: 'Local',
    kind: 'local',
    isFolder: true,
    isHead: false,
    children: buildPrefixChildren(
      'local',
      refs.filter((r) => r.kind === 'local'),
    ),
  });

  sections.push({
    id: 'section:remote',
    label: 'Remote',
    kind: 'remote',
    isFolder: true,
    isHead: false,
    children: buildPrefixChildren(
      'remote',
      refs.filter((r) => r.kind === 'remote'),
    ),
  });

  sections.push({
    id: 'section:tags',
    label: 'Tags',
    kind: 'tag',
    isFolder: true,
    isHead: false,
    children: buildPrefixChildren(
      'tag',
      refs.filter((r) => r.kind === 'tag'),
    ),
  });

  return sections;
}

function buildPrefixChildren(prefix: string, refs: readonly BranchRef[]): BranchTreeNode[] {
  const root: TrieNode = { folders: new Map(), leaves: new Map() };

  for (const ref of refs) {
    const segments = ref.name.split('/').filter((s) => s.length > 0);
    if (segments.length === 0) {
      continue;
    }
    let cursor = root;
    for (let i = 0; i < segments.length - 1; i++) {
      const seg = segments[i];
      let next = cursor.folders.get(seg);
      if (!next) {
        next = { folders: new Map(), leaves: new Map() };
        cursor.folders.set(seg, next);
      }
      cursor = next;
    }
    cursor.leaves.set(segments[segments.length - 1], ref);
  }

  return flattenTrie(root, prefix);
}

function flattenTrie(node: TrieNode, idPrefix: string): BranchTreeNode[] {
  const result: BranchTreeNode[] = [];

  const folderNames = [...node.folders.keys()].sort((a, b) => a.localeCompare(b));
  for (const name of folderNames) {
    const child = node.folders.get(name);
    if (!child) {
      continue;
    }
    const id = `${idPrefix}/${name}`;
    result.push({
      id,
      label: name,
      isFolder: true,
      isHead: false,
      children: flattenTrie(child, id),
    });
  }

  const leafNames = [...node.leaves.keys()].sort((a, b) => a.localeCompare(b));
  for (const name of leafNames) {
    const branch = node.leaves.get(name);
    if (!branch) {
      continue;
    }
    result.push({
      id: `${idPrefix}/${name}`,
      label: name,
      fullName: branch.name,
      kind: branch.kind,
      isFolder: false,
      isHead: branch.isHead,
      targetHash: branch.targetHash,
      children: [],
    });
  }

  return result;
}

/**
 * Deterministic O(N) Metro branch-graph lane & edge computation mirrored from `crates/dc-git`.
 */
export function computeGraphRows(commits: readonly CommitEntry[]): CommitGraphRow[] {
  const laneExpected: (string | null)[] = [];
  const laneColors: number[] = [];
  const hashToLane = new Map<string, number>();
  let nextColor = 0;

  const allocateLane = (): { lane: number; color: number } => {
    const color = nextColor % GRAPH_COLOR_COUNT;
    nextColor += 1;
    const freeIdx = laneExpected.findIndex((slot) => slot === null);
    if (freeIdx >= 0) {
      laneColors[freeIdx] = color;
      return { lane: freeIdx, color };
    }
    laneExpected.push(null);
    laneColors.push(color);
    return { lane: laneExpected.length - 1, color };
  };

  const releaseLane = (lane: number): void => {
    if (lane < laneExpected.length) {
      laneExpected[lane] = null;
    }
    while (laneExpected.length > 0 && laneExpected[laneExpected.length - 1] === null) {
      laneExpected.pop();
      laneColors.pop();
    }
  };

  const rows: CommitGraphRow[] = [];

  for (const commit of commits) {
    let commitLane: number;
    let commitColor: number;
    const mapped = hashToLane.get(commit.hash);
    if (mapped !== undefined) {
      hashToLane.delete(commit.hash);
      commitLane = mapped;
      commitColor = laneColors[mapped] ?? 0;
    } else {
      const alloc = allocateLane();
      commitLane = alloc.lane;
      commitColor = alloc.color;
    }

    const activeLanes: number[] = [];
    const edges: GraphEdge[] = [];

    for (let i = 0; i < laneExpected.length; i++) {
      if (i === commitLane) {
        activeLanes.push(i);
      } else if (laneExpected[i] !== null) {
        activeLanes.push(i);
        edges.push({ fromLane: i, toLane: i, colorIndex: laneColors[i] ?? 0 });
      }
    }

    if (commit.parents.length === 0) {
      releaseLane(commitLane);
    } else {
      const firstParent = commit.parents[0];
      const existingFirst = hashToLane.get(firstParent);
      if (existingFirst !== undefined) {
        edges.push({ fromLane: commitLane, toLane: existingFirst, colorIndex: commitColor });
        releaseLane(commitLane);
      } else {
        laneExpected[commitLane] = firstParent;
        hashToLane.set(firstParent, commitLane);
        edges.push({ fromLane: commitLane, toLane: commitLane, colorIndex: commitColor });
      }

      for (let p = 1; p < commit.parents.length; p++) {
        const parentHash = commit.parents[p];
        const existing = hashToLane.get(parentHash);
        if (existing !== undefined) {
          edges.push({
            fromLane: commitLane,
            toLane: existing,
            colorIndex: laneColors[existing] ?? commitColor,
          });
        } else {
          const alloc = allocateLane();
          laneExpected[alloc.lane] = parentHash;
          hashToLane.set(parentHash, alloc.lane);
          edges.push({
            fromLane: commitLane,
            toLane: alloc.lane,
            colorIndex: alloc.color,
          });
        }
      }
    }

    rows.push({
      commit: { ...commit, lane: commitLane },
      lane: commitLane,
      colorIndex: commitColor,
      edges,
      activeLanes,
    });
  }

  return rows;
}

interface StoredCommitRecord {
  readonly commit: CommitEntry;
  readonly authorEmail: string;
  readonly body: string;
  readonly changedFiles: readonly ChangedFileEntry[];
  readonly fileDiffs: Readonly<Record<string, { readonly left: string; readonly right: string }>>;
}

interface StoredWorkingFile extends WorkingTreeFile {
  readonly headContent: string;
  readonly workContent: string;
}

function makeHash(seed: number): string {
  let h = (seed ^ 0x9e3779b9) >>> 0;
  const parts: string[] = [];
  for (let i = 0; i < 5; i += 1) {
    h = Math.imul(h ^ (h >>> 16), 0x85ebca6b) >>> 0;
    h = Math.imul(h ^ (h >>> 13), 0xc2b2ae35) >>> 0;
    h = (h ^ (h >>> 16)) >>> 0;
    parts.push(h.toString(16).padStart(8, '0'));
    h = (h + 0x9e3779b9 + i * 0x7f4a7c15) >>> 0;
  }
  return parts.join('');
}

function buildInitialCommits(): StoredCommitRecord[] {
  const h = (n: number) => makeHash(1000 + n);

  const specs: {
    id: number;
    parents: number[];
    author: string;
    email: string;
    timestamp: string;
    subject: string;
    body: string;
    refs: string[];
    files: ChangedFileEntry[];
    diffs?: Record<string, { left: string; right: string }>;
  }[] = [
    {
      id: 32,
      parents: [31, 30],
      author: 'Marc Kronberg',
      email: 'marc@dev-commander.dev',
      timestamp: '2026-12-04T18:42:00Z',
      subject: "Merge branch 'feat/super-editor' into main",
      body: 'Integrates structured Tree-sitter folding and multi-caret editor frames into main.',
      refs: ['HEAD', 'main', 'origin/main', 'v0.2.0'],
      files: [
        {
          path: 'crates/dc-editor-core/src/frame.rs',
          status: 'modified',
          additions: 48,
          deletions: 12,
        },
        {
          path: 'packages/super-editor/src/super-editor.component.ts',
          status: 'modified',
          additions: 94,
          deletions: 19,
        },
      ],
      diffs: {
        'crates/dc-editor-core/src/frame.rs': {
          left: [
            'pub struct EditorFrame {',
            '    pub first_line: usize,',
            '    pub lines: Vec<String>,',
            '}',
            '',
            'pub fn slice_frame(lines: &[String], start: usize, count: usize) -> EditorFrame {',
            '    EditorFrame {',
            '        first_line: start,',
            '        lines: lines.iter().skip(start).take(count).cloned().collect(),',
            '    }',
            '}',
          ].join('\n'),
          right: [
            'pub struct EditorFrame {',
            '    pub first_line: usize,',
            '    pub lines: Vec<String>,',
            '    pub folded_ranges: Vec<(usize, usize)>,',
            '    pub active_carets: usize,',
            '}',
            '',
            'pub fn slice_frame(lines: &[String], start: usize, count: usize) -> EditorFrame {',
            '    EditorFrame {',
            '        first_line: start,',
            '        lines: lines.iter().skip(start).take(count).cloned().collect(),',
            '        folded_ranges: Vec::new(),',
            '        active_carets: 1,',
            '    }',
            '}',
          ].join('\n'),
        },
        'packages/super-editor/src/super-editor.component.ts': {
          left: [
            'export class SuperEditorComponent {',
            '  readonly mode = signal<"source" | "preview">("source");',
            '  readonly lineNumbers = input<boolean>(true);',
            '}',
          ].join('\n'),
          right: [
            'export class SuperEditorComponent {',
            '  readonly mode = signal<"source" | "tree" | "split" | "preview">("source");',
            '  readonly lineNumbers = input<"absolute" | "relative" | "hybrid">("absolute");',
            '  readonly showGutterDiff = input<boolean>(true);',
            '}',
          ].join('\n'),
        },
      },
    },
    {
      id: 31,
      parents: [29, 28],
      author: 'Elena Voss',
      email: 'elena@dev-commander.dev',
      timestamp: '2026-12-04T17:15:00Z',
      subject: "Merge branch 'fix/pty-cleanup' into main",
      body: 'Ensures PTY child processes terminate cleanly on tab close across macOS and Windows.',
      refs: [],
      files: [
        {
          path: 'crates/dc-shell/src/pty.rs',
          status: 'modified',
          additions: 31,
          deletions: 7,
        },
      ],
    },
    {
      id: 30,
      parents: [27],
      author: 'Marc Kronberg',
      email: 'marc@dev-commander.dev',
      timestamp: '2026-12-04T16:50:00Z',
      subject: 'feat(super-editor): wire Tree-sitter fold ranges into viewport frame',
      body: 'Computes foldable AST blocks in dc-editor-core and streams collapsed line maps.',
      refs: ['feat/super-editor', 'origin/feat/super-editor'],
      files: [
        {
          path: 'crates/dc-editor-core/src/folding.rs',
          status: 'added',
          additions: 142,
          deletions: 0,
        },
        {
          path: 'crates/dc-editor-core/src/frame.rs',
          status: 'modified',
          additions: 22,
          deletions: 5,
        },
      ],
    },
    {
      id: 29,
      parents: [26],
      author: 'Lukas Meyer',
      email: 'lukas@dev-commander.dev',
      timestamp: '2026-12-04T15:30:00Z',
      subject: 'feat(git-browser): add O(N) Metro branch graph layout in dc-git',
      body: 'Replaces O(N*L) scan with hash-indexed lane allocation and min-heap slot recycling.',
      refs: ['feat/metro-graph'],
      files: [
        { path: 'crates/dc-git/src/graph.rs', status: 'added', additions: 188, deletions: 0 },
        { path: 'crates/dc-git/src/models.rs', status: 'added', additions: 165, deletions: 0 },
      ],
    },
    {
      id: 28,
      parents: [25],
      author: 'Elena Voss',
      email: 'elena@dev-commander.dev',
      timestamp: '2026-12-04T14:40:00Z',
      subject: 'fix(shell): reap PTY process group on session drop',
      body: 'Sends SIGHUP/SIGTERM on Unix and closes ConPTY handles on Windows when tabs close.',
      refs: ['fix/pty-cleanup', 'origin/fix/pty-cleanup'],
      files: [
        { path: 'crates/dc-shell/src/pty.rs', status: 'modified', additions: 27, deletions: 6 },
        {
          path: 'packages/shell-console/src/shell-console.component.ts',
          status: 'modified',
          additions: 14,
          deletions: 4,
        },
      ],
    },
    {
      id: 27,
      parents: [24],
      author: 'Marc Kronberg',
      email: 'marc@dev-commander.dev',
      timestamp: '2026-12-04T13:18:00Z',
      subject: 'feat(super-editor): support relative and hybrid gutter line numbers',
      body: 'Adds Absolute, Relative, and Hybrid line numbering options matching WebStorm.',
      refs: [],
      files: [
        {
          path: 'packages/super-editor/src/super-editor.component.ts',
          status: 'modified',
          additions: 63,
          deletions: 11,
        },
      ],
    },
    {
      id: 26,
      parents: [24],
      author: 'Hannah Stein',
      email: 'hannah@dev-commander.dev',
      timestamp: '2026-12-04T12:05:00Z',
      subject: 'feat(file-compare): add 3-way merge conflict resolution bar',
      body: 'Implements Accept Left, Accept Right, Accept Both, Accept Base, and Apply Non-Conflicting.',
      refs: [],
      files: [
        { path: 'crates/dc-diff/src/merge.rs', status: 'modified', additions: 118, deletions: 24 },
        {
          path: 'packages/file-compare/src/file-compare.component.ts',
          status: 'modified',
          additions: 136,
          deletions: 18,
        },
      ],
    },
    {
      id: 25,
      parents: [23],
      author: 'Elena Voss',
      email: 'elena@dev-commander.dev',
      timestamp: '2026-12-04T11:20:00Z',
      subject: 'fix(shell): flush partial UTF-8 sequences in ANSI stream decoder',
      body: 'Buffers incomplete multi-byte sequences across PTY read chunks.',
      refs: [],
      files: [
        { path: 'crates/dc-shell/src/ansi.rs', status: 'modified', additions: 39, deletions: 14 },
      ],
    },
    {
      id: 24,
      parents: [23, 22],
      author: 'Marc Kronberg',
      email: 'marc@dev-commander.dev',
      timestamp: '2026-12-04T10:02:00Z',
      subject: "Merge branch 'fix/theme-contrast' into main",
      body: 'Improves WCAG AA contrast ratios across Islands Light, Darcula, and Solarized themes.',
      refs: [],
      files: [
        {
          path: 'packages/ui-kit/styles/themes.css',
          status: 'modified',
          additions: 44,
          deletions: 44,
        },
      ],
    },
    {
      id: 23,
      parents: [21],
      author: 'Lukas Meyer',
      email: 'lukas@dev-commander.dev',
      timestamp: '2026-12-03T19:45:00Z',
      subject: 'feat(docker): stream container logs via channel pagination',
      body: 'Adds live tailing and registry tag browsing to dc-docker.',
      refs: [],
      files: [
        { path: 'crates/dc-docker/src/logs.rs', status: 'added', additions: 112, deletions: 0 },
      ],
    },
    {
      id: 22,
      parents: [20],
      author: 'Hannah Stein',
      email: 'hannah@dev-commander.dev',
      timestamp: '2026-12-03T18:10:00Z',
      subject: 'fix(ui-kit): tune CVD diff highlight palette for deuteranopia',
      body: 'Switches diff added/removed/modified colors to high-contrast blue/orange/magenta.',
      refs: ['fix/theme-contrast'],
      files: [
        {
          path: 'packages/ui-kit/styles/themes.css',
          status: 'modified',
          additions: 16,
          deletions: 12,
        },
      ],
    },
  ];

  const olderSubjects: readonly [string, string, string, string][] = [
    [
      'feat(search): add regex and glob filters to workspace find-in-files',
      'Lukas Meyer',
      'lukas@dev-commander.dev',
      'crates/dc-core/src/search.rs',
    ],
    [
      'feat(ui-kit): wrap GuiExpert Table in zoneless <dc-data-grid>',
      'Hannah Stein',
      'hannah@dev-commander.dev',
      'packages/ui-kit/src/components/data-grid.component.ts',
    ],
    [
      'feat(file-compare): render SVG Bezier hunk connectors in center gutter',
      'Marc Kronberg',
      'marc@dev-commander.dev',
      'packages/file-compare/src/file-compare.component.ts',
    ],
    [
      'refactor(dc-diff): optimize patience line diff for 50k+ line files',
      'Marc Kronberg',
      'marc@dev-commander.dev',
      'crates/dc-diff/src/diff.rs',
    ],
    [
      'feat(shell): add AI Agents dropdown for Claude Code, Gemini CLI, Codex',
      'Elena Voss',
      'elena@dev-commander.dev',
      'packages/shell-console/src/shell-console.component.ts',
    ],
    [
      'feat(workspace): persist recent projects and directory marks atomically',
      'Lukas Meyer',
      'lukas@dev-commander.dev',
      'crates/dc-core/src/workspace.rs',
    ],
    [
      'feat(ui-kit): implement modal dialog focus trap and Escape dismissal',
      'Hannah Stein',
      'hannah@dev-commander.dev',
      'packages/ui-kit/src/components/modal-dialog.component.ts',
    ],
    [
      'feat(keymap): add WebStorm, macOS, and VS Code keymap profiles',
      'Marc Kronberg',
      'marc@dev-commander.dev',
      'crates/dc-core/src/keymap.rs',
    ],
    [
      'feat(ui-kit): implement split-pane docking and bottom tool-window strip',
      'Hannah Stein',
      'hannah@dev-commander.dev',
      'packages/ui-kit/src/components/split-pane.component.ts',
    ],
    [
      'feat(dc-core): add local history snapshots before atomic file writes',
      'Lukas Meyer',
      'lukas@dev-commander.dev',
      'crates/dc-core/src/local_history.rs',
    ],
    [
      'feat(themes): curate 24 light and dark IDE themes and editor schemes',
      'Hannah Stein',
      'hannah@dev-commander.dev',
      'packages/ui-kit/src/themes.ts',
    ],
    [
      'feat(super-editor): fork editlicious rope buffer into dc-editor-core',
      'Marc Kronberg',
      'marc@dev-commander.dev',
      'crates/dc-editor-core/src/lib.rs',
    ],
    [
      'test(dc-core): add TempDir integration tests for atomic file I/O',
      'Elena Voss',
      'elena@dev-commander.dev',
      'crates/dc-core/src/fs.rs',
    ],
    [
      'feat(ui-kit): build command palette and Search Everywhere overlay',
      'Hannah Stein',
      'hannah@dev-commander.dev',
      'packages/ui-kit/src/components/command-palette.component.ts',
    ],
    [
      'feat(actions): add central ActionCatalogService and keyboard dispatcher',
      'Marc Kronberg',
      'marc@dev-commander.dev',
      'packages/ui-kit/src/actions/action-catalog.service.ts',
    ],
    [
      'chore(tauri): configure thin async command layer and capabilities',
      'Elena Voss',
      'elena@dev-commander.dev',
      'apps/ide/src-tauri/src/commands.rs',
    ],
    [
      'feat(dc-core): define structured DcError and camelCase IPC contracts',
      'Lukas Meyer',
      'lukas@dev-commander.dev',
      'crates/dc-core/src/error.rs',
    ],
    [
      'docs(architecture): document dual pnpm + Cargo workspace boundaries',
      'Marc Kronberg',
      'marc@dev-commander.dev',
      'docs/architecture.md',
    ],
    [
      'chore(lint): enable strict Angular 22 ESLint and Clippy -D warnings',
      'Elena Voss',
      'elena@dev-commander.dev',
      'eslint.config.js',
    ],
    [
      'feat(ide): bootstrap zoneless Angular 22 workbench shell',
      'Marc Kronberg',
      'marc@dev-commander.dev',
      'apps/ide/src/app/app.ts',
    ],
    [
      'chore(init): initialize Dev Commander monorepo workspace',
      'Marc Kronberg',
      'marc@dev-commander.dev',
      'Cargo.toml',
    ],
  ];

  for (let i = 0; i < olderSubjects.length; i++) {
    const id = 21 - i;
    const [subject, author, email, filePath] = olderSubjects[i];
    const day = Math.max(1, 3 - Math.floor(i / 7));
    const hour = String(22 - (i % 12)).padStart(2, '0');
    specs.push({
      id,
      parents: id > 1 ? [id - 1] : [],
      author,
      email,
      timestamp: `2026-12-0${day}T${hour}:15:00Z`,
      subject,
      body: `${subject}.\n\nVerified with pnpm check and Rust workspace tests.`,
      refs: id === 12 ? ['v0.1.0'] : [],
      files: [
        {
          path: filePath,
          status: id === 1 ? 'added' : 'modified',
          additions: 18 + (i % 7) * 9,
          deletions: id === 1 ? 0 : (i % 4) * 5,
        },
      ],
    });
  }

  return specs.map((spec) => {
    const hash = h(spec.id);
    const diffs: Record<string, { left: string; right: string }> = { ...(spec.diffs ?? {}) };
    for (const file of spec.files) {
      if (!diffs[file.path]) {
        diffs[file.path] = {
          left: [
            `// ${file.path} (before ${hash.slice(0, 7)})`,
            `export const revision = '${spec.parents[0] ? h(spec.parents[0]).slice(0, 7) : '0000000'}';`,
            `export const status = 'previous';`,
          ].join('\n'),
          right: [
            `// ${file.path} (${hash.slice(0, 7)})`,
            `export const revision = '${hash.slice(0, 7)}';`,
            `export const summary = '${spec.subject.replace(/'/g, '')}';`,
            `export const status = '${file.status}';`,
          ].join('\n'),
        };
      }
    }

    return {
      commit: {
        hash,
        shortHash: hash.slice(0, 7),
        author: spec.author,
        timestamp: spec.timestamp,
        subject: spec.subject,
        parents: spec.parents.map((p) => h(p)),
        refs: spec.refs,
        lane: 0,
      },
      authorEmail: spec.email,
      body: spec.body,
      changedFiles: spec.files,
      fileDiffs: diffs,
    };
  });
}

function buildInitialBranches(commits: readonly StoredCommitRecord[]): BranchRef[] {
  const hashOf = (idx: number) => commits[idx]?.commit.hash ?? makeHash(1032);
  return [
    { name: 'main', kind: 'local', isHead: true, targetHash: hashOf(0) },
    { name: 'feat/super-editor', kind: 'local', isHead: false, targetHash: hashOf(2) },
    { name: 'feat/metro-graph', kind: 'local', isHead: false, targetHash: hashOf(3) },
    { name: 'fix/pty-cleanup', kind: 'local', isHead: false, targetHash: hashOf(4) },
    { name: 'fix/theme-contrast', kind: 'local', isHead: false, targetHash: hashOf(10) },
    { name: 'origin/main', kind: 'remote', isHead: false, targetHash: hashOf(0) },
    { name: 'origin/feat/super-editor', kind: 'remote', isHead: false, targetHash: hashOf(2) },
    { name: 'origin/fix/pty-cleanup', kind: 'remote', isHead: false, targetHash: hashOf(4) },
    { name: 'v0.2.0', kind: 'tag', isHead: false, targetHash: hashOf(0) },
    { name: 'v0.1.0', kind: 'tag', isHead: false, targetHash: hashOf(20) },
  ];
}

function buildInitialWorkingFiles(): StoredWorkingFile[] {
  return [
    {
      path: 'packages/git-browser/src/git-browser.component.ts',
      status: 'modified',
      staged: true,
      unstaged: false,
      headContent: [
        'export class GitBrowserComponent {',
        '  readonly activeTab = signal<string>("log");',
        '  readonly filterText = signal<string>("");',
        '}',
      ].join('\n'),
      workContent: [
        'export class GitBrowserComponent {',
        '  readonly activeTab = signal<"log" | "commit" | "worktrees" | "stash">("log");',
        '  readonly filterText = signal<string>("");',
        '  readonly useRegex = signal<boolean>(false);',
        '  readonly matchCase = signal<boolean>(false);',
        '}',
      ].join('\n'),
    },
    {
      path: 'crates/dc-git/src/graph.rs',
      status: 'modified',
      staged: true,
      unstaged: false,
      headContent: [
        'pub const GRAPH_COLOR_PALETTE_SIZE: usize = 6;',
        'pub fn assign_commit_lanes(commits: &mut [CommitEntry]) {',
        '    // linear lane scan',
        '}',
      ].join('\n'),
      workContent: [
        'pub const GRAPH_COLOR_PALETTE_SIZE: usize = 8;',
        'pub fn assign_commit_lanes(commits: &mut [CommitEntry]) {',
        '    // O(N) hash-indexed lane assignment with slot recycling',
        '}',
      ].join('\n'),
    },
    {
      path: 'crates/dc-git/src/repo.rs',
      status: 'modified',
      staged: false,
      unstaged: true,
      headContent: [
        'pub fn gutter_diff_hunks(&self, path: &str) -> DcResult<Vec<GutterDiffHunk>> {',
        '    Ok(Vec::new())',
        '}',
      ].join('\n'),
      workContent: [
        'pub fn gutter_diff_hunks(&self, path: &str) -> DcResult<Vec<GutterDiffHunk>> {',
        '    let diff = self.run_git(&["diff", "-U0", "--no-color", "HEAD", "--", path])?;',
        '    Ok(parse_gutter_diff_hunks(&diff))',
        '}',
      ].join('\n'),
    },
    {
      path: 'docs/git-browser-shortcuts.md',
      status: 'untracked',
      staged: false,
      unstaged: true,
      headContent: '',
      workContent: [
        '# Git Browser Shortcuts',
        '',
        '- `Ctrl+V`: Open VCS Operations Popup',
        '- `Cmd+K`: Switch to Commit panel',
        '- `F7` / `Shift+F7`: Navigate file diff hunks',
      ].join('\n'),
    },
  ];
}

/**
 * Complete browser-mode and unit-test fallback implementing every `GitBackendApi` operation
 * with realistic commit graphs, branches, working tree files, worktrees, stashes, and blame data.
 */
export class InMemoryGitBackend implements GitBackendApi {
  private commits: StoredCommitRecord[] = buildInitialCommits();
  private branches: BranchRef[] = buildInitialBranches(this.commits);
  private workingFiles: StoredWorkingFile[] = buildInitialWorkingFiles();
  private worktrees: WorktreeInfo[] = [
    {
      path: '/workspace/dev-commander',
      headHash: this.commits[0].commit.hash,
      branch: 'main',
      isBare: false,
      isMain: true,
      isDetached: false,
    },
    {
      path: '/workspace/dev-commander-wt-editor',
      headHash: this.commits[2].commit.hash,
      branch: 'feat/super-editor',
      isBare: false,
      isMain: false,
      isDetached: false,
    },
  ];
  private stashes: { entry: StashEntry; files: StoredWorkingFile[] }[] = [
    {
      entry: {
        index: 0,
        reference: 'stash@{0}',
        branch: 'main',
        message: 'WIP: experiment with commit graph bezier tension',
        timestamp: '2026-12-04T16:10:00Z',
      },
      files: [],
    },
    {
      entry: {
        index: 1,
        reference: 'stash@{1}',
        branch: 'feat/super-editor',
        message: 'WIP: prototype inline blame annotations',
        timestamp: '2026-12-03T14:22:00Z',
      },
      files: [],
    },
  ];
  private remotes: RemoteInfo[] = [
    {
      name: 'origin',
      fetchUrl: 'https://github.com/krocon/dev-commander.git',
      pushUrl: 'https://github.com/krocon/dev-commander.git',
    },
  ];
  private ahead = 1;
  private behind = 0;
  private nextCommitSeq = 2000;

  async getStatus(): Promise<GitStatusSummary> {
    const head = this.branches.find((b) => b.isHead);
    return {
      branch: head?.name,
      headHash: head?.targetHash ?? this.commits[0]?.commit.hash,
      detached: !head,
      ahead: this.ahead,
      behind: this.behind,
      files: this.workingFiles.map((f) => ({
        path: f.path,
        oldPath: f.oldPath,
        status: f.status,
        staged: f.staged,
        unstaged: f.unstaged,
      })),
      hasConflicts: this.workingFiles.some((f) => f.status === 'conflicted'),
    };
  }

  async logCommits(_repoPath: string, filter: CommitFilter): Promise<readonly CommitGraphRow[]> {
    let entries = this.commits.map((r) => r.commit);

    if (filter.branch && filter.branch.trim().length > 0) {
      const target = this.branches.find((b) => b.name === filter.branch);
      if (target) {
        const reachable = this.collectReachableHashes(target.targetHash);
        entries = entries.filter((c) => reachable.has(c.hash));
      }
    }

    if (filter.author && filter.author.trim().length > 0) {
      const needle = filter.author.trim().toLowerCase();
      entries = entries.filter((c) => c.author.toLowerCase().includes(needle));
    }

    if (filter.path && filter.path.trim().length > 0) {
      const pathNeedle = filter.path.trim();
      const matchingHashes = new Set(
        this.commits
          .filter((r) => r.changedFiles.some((f) => f.path.includes(pathNeedle)))
          .map((r) => r.commit.hash),
      );
      entries = entries.filter((c) => matchingHashes.has(c.hash));
    }

    if (filter.text && filter.text.trim().length > 0) {
      const query = filter.text.trim();
      if (filter.regex) {
        try {
          const flags = filter.caseSensitive ? '' : 'i';
          const re = new RegExp(query, flags);
          entries = entries.filter(
            (c) =>
              re.test(c.subject) ||
              re.test(c.hash) ||
              re.test(c.shortHash) ||
              re.test(c.author) ||
              c.refs.some((r) => re.test(r)),
          );
        } catch {
          return [];
        }
      } else if (filter.caseSensitive) {
        entries = entries.filter(
          (c) =>
            c.subject.includes(query) ||
            c.hash.includes(query) ||
            c.shortHash.includes(query) ||
            c.author.includes(query) ||
            c.refs.some((r) => r.includes(query)),
        );
      } else {
        const needle = query.toLowerCase();
        entries = entries.filter(
          (c) =>
            c.subject.toLowerCase().includes(needle) ||
            c.hash.toLowerCase().includes(needle) ||
            c.shortHash.toLowerCase().includes(needle) ||
            c.author.toLowerCase().includes(needle) ||
            c.refs.some((r) => r.toLowerCase().includes(needle)),
        );
      }
    }

    const offset = filter.offset ?? 0;
    const sliced =
      filter.limit !== undefined
        ? entries.slice(offset, offset + filter.limit)
        : entries.slice(offset);

    return computeGraphRows(sliced);
  }

  async getCommitDetail(_repoPath: string, hash: string): Promise<CommitDetail> {
    const record = this.commits.find((r) => r.commit.hash === hash || r.commit.shortHash === hash);
    if (!record) {
      throw new Error(`Commit not found: ${hash}`);
    }
    return {
      commit: record.commit,
      authorEmail: record.authorEmail,
      body: record.body,
      changedFiles: record.changedFiles,
    };
  }

  async getCommitFileDiff(
    _repoPath: string,
    hash: string,
    filePath: string,
  ): Promise<GitFileDiffPair> {
    const record = this.commits.find((r) => r.commit.hash === hash || r.commit.shortHash === hash);
    const diff = record?.fileDiffs[filePath];
    const short = record?.commit.shortHash ?? hash.slice(0, 7);
    return {
      path: filePath,
      leftLabel: `${filePath} (${short}^)`,
      rightLabel: `${filePath} (${short})`,
      leftContent: diff?.left ?? `// ${filePath} (parent)\n`,
      rightContent: diff?.right ?? `// ${filePath} (${short})\n`,
    };
  }

  async getWorkingTreeFileDiff(_repoPath: string, filePath: string): Promise<GitFileDiffPair> {
    const found = this.workingFiles.find((f) => f.path === filePath);
    return {
      path: filePath,
      leftLabel: `${filePath} (HEAD)`,
      rightLabel: `${filePath} (Working Tree)`,
      leftContent: found?.headContent ?? '',
      rightContent: found?.workContent ?? '',
    };
  }

  async listBranchesAndTags(): Promise<readonly BranchRef[]> {
    return [...this.branches];
  }

  async checkoutBranch(_repoPath: string, name: string): Promise<void> {
    const exists = this.branches.some((b) => b.name === name);
    if (!exists) {
      throw new Error(`Branch not found: ${name}`);
    }
    this.branches = this.branches.map((b) => ({
      ...b,
      isHead: b.kind === 'local' && b.name === name,
    }));
    const head = this.branches.find((b) => b.isHead);
    if (head && this.worktrees.length > 0) {
      this.worktrees = this.worktrees.map((wt, idx) =>
        idx === 0 ? { ...wt, branch: head.name, headHash: head.targetHash } : wt,
      );
    }
  }

  async createBranch(
    _repoPath: string,
    name: string,
    startPoint?: string,
    checkout = true,
  ): Promise<void> {
    const trimmed = name.trim();
    if (!trimmed) {
      throw new Error('Branch name must not be empty');
    }
    if (this.branches.some((b) => b.kind === 'local' && b.name === trimmed)) {
      throw new Error(`Branch already exists: ${trimmed}`);
    }
    const baseBranch = startPoint
      ? this.branches.find((b) => b.name === startPoint)
      : this.branches.find((b) => b.isHead);
    const targetHash = baseBranch?.targetHash ?? this.commits[0]?.commit.hash ?? makeHash(1032);

    const next = this.branches.map((b) => (checkout ? { ...b, isHead: false } : b));
    next.push({ name: trimmed, kind: 'local', isHead: checkout, targetHash });
    this.branches = next;

    this.commits = this.commits.map((r) =>
      r.commit.hash === targetHash
        ? { ...r, commit: { ...r.commit, refs: [...r.commit.refs, trimmed] } }
        : r,
    );
  }

  async deleteBranch(_repoPath: string, name: string): Promise<void> {
    const target = this.branches.find((b) => b.kind === 'local' && b.name === name);
    if (!target) {
      throw new Error(`Local branch not found: ${name}`);
    }
    if (target.isHead) {
      throw new Error(`Cannot delete checked-out branch: ${name}`);
    }
    this.branches = this.branches.filter((b) => !(b.kind === 'local' && b.name === name));
  }

  async mergeBranch(_repoPath: string, branch: string): Promise<MergeBranchResult> {
    const head = this.branches.find((b) => b.isHead);
    const source = this.branches.find((b) => b.name === branch);
    if (!head || !source) {
      throw new Error(`Branch not found: ${branch}`);
    }
    if (head.targetHash === source.targetHash) {
      return {
        merged: true,
        hasConflicts: false,
        conflictingFiles: [],
        output: 'Already up to date.',
      };
    }

    const hash = makeHash(++this.nextCommitSeq);
    const subject = `Merge branch '${branch}' into ${head.name}`;
    const newRecord: StoredCommitRecord = {
      commit: {
        hash,
        shortHash: hash.slice(0, 7),
        author: 'Marc Kronberg',
        timestamp: new Date().toISOString(),
        subject,
        parents: [head.targetHash, source.targetHash],
        refs: ['HEAD', head.name],
        lane: 0,
      },
      authorEmail: 'marc@dev-commander.dev',
      body: `Merged ${branch} cleanly into ${head.name}.`,
      changedFiles: [
        {
          path: 'packages/git-browser/src/git-browser.component.ts',
          status: 'modified',
          additions: 12,
          deletions: 3,
        },
      ],
      fileDiffs: {},
    };

    this.commits = [newRecord, ...this.commits];
    this.branches = this.branches.map((b) => (b.isHead ? { ...b, targetHash: hash } : b));
    this.ahead += 1;

    return {
      merged: true,
      hasConflicts: false,
      conflictingFiles: [],
      output: `Merge made by the 'ort' strategy (${hash.slice(0, 7)}).`,
    };
  }

  async stageFile(_repoPath: string, filePath: string): Promise<void> {
    this.workingFiles = this.workingFiles.map((f) =>
      f.path === filePath
        ? {
            ...f,
            staged: true,
            unstaged: false,
            status: f.status === 'untracked' ? 'added' : f.status,
          }
        : f,
    );
  }

  async unstageFile(_repoPath: string, filePath: string): Promise<void> {
    this.workingFiles = this.workingFiles.map((f) =>
      f.path === filePath ? { ...f, staged: false, unstaged: true } : f,
    );
  }

  async commit(_repoPath: string, message: string, amend = false, _sign = false): Promise<string> {
    const trimmed = message.trim();
    if (!trimmed) {
      throw new Error('Commit message must not be empty');
    }
    const staged = this.workingFiles.filter((f) => f.staged);
    if (staged.length === 0 && !amend) {
      throw new Error('No staged changes to commit');
    }

    const head = this.branches.find((b) => b.isHead);
    const parentHash = head?.targetHash ?? this.commits[0]?.commit.hash;
    const hash = makeHash(++this.nextCommitSeq);
    const lines = trimmed.split('\n');
    const subject = lines[0];
    const body = lines.slice(1).join('\n').trim();

    const changedFiles: ChangedFileEntry[] = staged.map((f) => ({
      path: f.path,
      oldPath: f.oldPath,
      status: f.status,
      additions: Math.max(1, f.workContent.split('\n').length),
      deletions: f.headContent ? Math.max(1, Math.floor(f.headContent.split('\n').length / 2)) : 0,
    }));

    const fileDiffs: Record<string, { left: string; right: string }> = {};
    for (const f of staged) {
      fileDiffs[f.path] = { left: f.headContent, right: f.workContent };
    }

    const newRecord: StoredCommitRecord = {
      commit: {
        hash,
        shortHash: hash.slice(0, 7),
        author: 'Marc Kronberg',
        timestamp: new Date().toISOString(),
        subject,
        parents: amend ? (this.commits[0]?.commit.parents ?? []) : parentHash ? [parentHash] : [],
        refs: head ? ['HEAD', head.name] : ['HEAD'],
        lane: 0,
      },
      authorEmail: 'marc@dev-commander.dev',
      body: body || subject,
      changedFiles: changedFiles.length > 0 ? changedFiles : (this.commits[0]?.changedFiles ?? []),
      fileDiffs,
    };

    if (amend && this.commits.length > 0) {
      this.commits = [newRecord, ...this.commits.slice(1)];
    } else {
      this.commits = [
        newRecord,
        ...this.commits.map((r) => ({
          ...r,
          commit: {
            ...r.commit,
            refs: r.commit.refs.filter((ref) => ref !== 'HEAD' && ref !== head?.name),
          },
        })),
      ];
      this.ahead += 1;
    }

    this.workingFiles = this.workingFiles.filter((f) => !f.staged);
    this.branches = this.branches.map((b) => (b.isHead ? { ...b, targetHash: hash } : b));
    return hash;
  }

  async push(): Promise<string> {
    const head = this.branches.find((b) => b.isHead);
    const branchName = head?.name ?? 'main';
    const pushedCount = this.ahead;
    this.ahead = 0;
    if (head) {
      const remoteName = `origin/${head.name}`;
      const existing = this.branches.some((b) => b.name === remoteName);
      if (existing) {
        this.branches = this.branches.map((b) =>
          b.name === remoteName ? { ...b, targetHash: head.targetHash } : b,
        );
      } else {
        this.branches = [
          ...this.branches,
          { name: remoteName, kind: 'remote', isHead: false, targetHash: head.targetHash },
        ];
      }
    }
    return `Pushed ${pushedCount} commit(s) to origin/${branchName}.`;
  }

  async listWorktrees(): Promise<readonly WorktreeInfo[]> {
    return [...this.worktrees];
  }

  async addWorktree(
    _repoPath: string,
    worktreePath: string,
    branch: string,
    createBranch: boolean,
  ): Promise<WorktreeInfo> {
    const trimmedPath = worktreePath.trim();
    const trimmedBranch = branch.trim();
    if (!trimmedPath || !trimmedBranch) {
      throw new Error('Worktree path and branch are required');
    }
    if (createBranch && !this.branches.some((b) => b.name === trimmedBranch)) {
      await this.createBranch(_repoPath, trimmedBranch, undefined, false);
    }
    const target = this.branches.find((b) => b.name === trimmedBranch);
    const wt: WorktreeInfo = {
      path: trimmedPath,
      headHash: target?.targetHash ?? this.commits[0]?.commit.hash ?? makeHash(1032),
      branch: trimmedBranch,
      isBare: false,
      isMain: false,
      isDetached: false,
    };
    this.worktrees = [...this.worktrees, wt];
    return wt;
  }

  async removeWorktree(_repoPath: string, worktreePath: string): Promise<void> {
    const target = this.worktrees.find((w) => w.path === worktreePath);
    if (!target) {
      throw new Error(`Worktree not found: ${worktreePath}`);
    }
    if (target.isMain) {
      throw new Error('Cannot remove the main repository worktree');
    }
    this.worktrees = this.worktrees.filter((w) => w.path !== worktreePath);
  }

  async stashPush(_repoPath: string, message?: string, includeUntracked = false): Promise<void> {
    const toStash = this.workingFiles.filter((f) => includeUntracked || f.status !== 'untracked');
    if (toStash.length === 0) {
      throw new Error('No local changes to save');
    }
    const head = this.branches.find((b) => b.isHead);
    const branch = head?.name ?? 'main';
    const nextEntry: StashEntry = {
      index: 0,
      reference: 'stash@{0}',
      branch,
      message: message?.trim() || `WIP on ${branch}: ${this.commits[0]?.commit.subject ?? 'HEAD'}`,
      timestamp: new Date().toISOString(),
    };
    this.stashes = [
      { entry: nextEntry, files: toStash },
      ...this.stashes.map((item, idx) => ({
        ...item,
        entry: { ...item.entry, index: idx + 1, reference: `stash@{${idx + 1}}` },
      })),
    ];
    const stashedPaths = new Set(toStash.map((f) => f.path));
    this.workingFiles = this.workingFiles.filter((f) => !stashedPaths.has(f.path));
  }

  async stashList(): Promise<readonly StashEntry[]> {
    return this.stashes.map((s) => s.entry);
  }

  async stashPop(_repoPath: string, index: number): Promise<void> {
    const found = this.stashes[index];
    if (!found) {
      throw new Error(`Stash entry stash@{${index}} not found`);
    }
    if (found.files.length > 0) {
      const existingPaths = new Set(this.workingFiles.map((f) => f.path));
      const restored = found.files.filter((f) => !existingPaths.has(f.path));
      this.workingFiles = [...restored, ...this.workingFiles];
    }
    this.stashes = this.stashes
      .filter((_, idx) => idx !== index)
      .map((item, idx) => ({
        ...item,
        entry: { ...item.entry, index: idx, reference: `stash@{${idx}}` },
      }));
  }

  async createPatch(_repoPath: string, commitOrRange?: string): Promise<string> {
    if (commitOrRange) {
      const rec = this.commits.find(
        (c) => c.commit.hash === commitOrRange || c.commit.shortHash === commitOrRange,
      );
      if (rec) {
        const filesSummary = rec.changedFiles
          .map((f) => `--- a/${f.path}\n+++ b/${f.path}\n@@ -1,2 +1,3 @@\n+${rec.commit.subject}`)
          .join('\n');
        return [
          `From ${rec.commit.hash} Mon Sep 17 00:00:00 2001`,
          `From: ${rec.commit.author} <${rec.authorEmail}>`,
          `Date: ${rec.commit.timestamp}`,
          `Subject: [PATCH] ${rec.commit.subject}`,
          '',
          filesSummary,
        ].join('\n');
      }
    }

    if (this.workingFiles.length === 0) {
      return '# Working tree is clean (no diff hunks).';
    }

    return this.workingFiles
      .map(
        (f) =>
          `diff --git a/${f.path} b/${f.path}\n--- a/${f.path}\n+++ b/${f.path}\n@@ -1,2 +1,3 @@\n${f.workContent
            .split('\n')
            .slice(0, 4)
            .map((line) => `+${line}`)
            .join('\n')}`,
      )
      .join('\n\n');
  }

  async blameFile(_repoPath: string, filePath: string): Promise<readonly BlameLine[]> {
    const file = this.workingFiles.find((f) => f.path === filePath);
    const content =
      file?.workContent ??
      [
        `// Blame annotations for ${filePath}`,
        'export function runGitBrowser(): void {',
        '  console.log("Dev Commander Git-Browser");',
        '}',
      ].join('\n');

    return content.split('\n').map((line, idx) => {
      const commitRec = this.commits[idx % Math.min(5, this.commits.length)];
      return {
        lineNumber: idx + 1,
        commitHash: commitRec.commit.hash,
        shortHash: commitRec.commit.shortHash,
        author: commitRec.commit.author,
        timestamp: commitRec.commit.timestamp.slice(0, 10),
        summary: commitRec.commit.subject,
        content: line,
      };
    });
  }

  async fileHistory(
    repoPath: string,
    filePath: string,
    limit?: number,
    options?: GitFileHistoryOptions,
  ): Promise<readonly CommitGraphRow[]> {
    const branch = options?.branch && options.branch !== 'HEAD' ? options.branch : undefined;
    const rows = await this.logCommits(repoPath, { branch, path: filePath, limit });
    if (rows.length > 0) {
      return rows;
    }
    // In browser demo mode, synthesize deterministic file-scoped history from recent commits
    // when an arbitrary workspace file is inspected.
    const fallback = await this.logCommits(repoPath, { branch, limit: Math.min(limit ?? 12, 12) });
    return fallback;
  }

  async getFileRevisionsDiff(
    repoPath: string,
    filePath: string,
    options: GitFileRevisionDiffOptions,
  ): Promise<GitFileDiffPair> {
    const short = options.commitHash.slice(0, 8);
    if (options.compareWithLocal) {
      const pair = await this.getCommitFileDiff(repoPath, options.commitHash, filePath);
      const working = this.workingFiles.find((f) => f.path === filePath);
      return {
        path: filePath,
        leftLabel: `${short} ${filePath}`,
        rightLabel: `${filePath} (Current)`,
        leftContent: pair.rightContent,
        rightContent:
          working?.workContent ?? `${pair.rightContent}\n// Current working copy edit\n`,
      };
    }
    if (options.baseCommitHash) {
      const baseShort = options.baseCommitHash.slice(0, 8);
      const basePair = await this.getCommitFileDiff(repoPath, options.baseCommitHash, filePath);
      const headPair = await this.getCommitFileDiff(repoPath, options.commitHash, filePath);
      return {
        path: filePath,
        leftLabel: `${baseShort} ${filePath}`,
        rightLabel: `${short} ${filePath}`,
        leftContent: basePair.rightContent,
        rightContent: headPair.rightContent,
      };
    }
    return this.getCommitFileDiff(repoPath, options.commitHash, filePath);
  }

  async gutterDiffHunks(_repoPath: string, filePath: string): Promise<readonly GutterDiffHunk[]> {
    const file = this.workingFiles.find((f) => f.path === filePath);
    if (!file) {
      return [];
    }
    return [
      {
        startLine: 2,
        lineCount: 2,
        kind: file.status === 'untracked' ? 'added' : 'modified',
        oldStartLine: 2,
        oldLineCount: file.status === 'untracked' ? 0 : 1,
        originalLines: file.headContent ? [file.headContent.split('\n')[1] ?? ''] : [],
      },
    ];
  }

  async listRemotes(): Promise<readonly RemoteInfo[]> {
    return [...this.remotes];
  }

  async pull(): Promise<string> {
    this.behind = 0;
    return 'Already up to date.';
  }

  async fetch(): Promise<string> {
    return 'Fetched all remotes.';
  }

  async renameBranch(_repoPath: string, oldName: string, newName: string): Promise<void> {
    const idx = this.branches.findIndex((b) => b.name === oldName && b.kind === 'local');
    if (idx < 0) throw new Error(`Branch '${oldName}' not found`);
    const prev = this.branches[idx];
    this.branches[idx] = { ...prev, name: newName };
  }

  async rollbackFile(_repoPath: string, filePath: string): Promise<void> {
    this.workingFiles = this.workingFiles.filter((f) => f.path !== filePath);
  }

  async reset(_repoPath: string, target: string, mode: ResetMode): Promise<string> {
    return `HEAD is now at ${target} (${mode})`;
  }

  async rebase(_repoPath: string, upstream: string): Promise<MergeBranchResult> {
    return {
      merged: true,
      hasConflicts: false,
      conflictingFiles: [],
      output: `Rebased onto ${upstream}`,
    };
  }

  async cherryPick(_repoPath: string, commit: string): Promise<MergeBranchResult> {
    return {
      merged: true,
      hasConflicts: false,
      conflictingFiles: [],
      output: `Cherry-picked ${commit.slice(0, 7)}`,
    };
  }

  async revertCommit(_repoPath: string, commit: string): Promise<MergeBranchResult> {
    return {
      merged: true,
      hasConflicts: false,
      conflictingFiles: [],
      output: `Reverted ${commit.slice(0, 7)}`,
    };
  }

  async createTag(_repoPath: string, name: string, target?: string): Promise<void> {
    const hash = target || this.commits[0]?.commit.hash || '0000000';
    this.branches.push({ name, kind: 'tag', isHead: false, targetHash: hash });
  }

  async deleteTag(_repoPath: string, name: string): Promise<void> {
    this.branches = this.branches.filter((b) => !(b.kind === 'tag' && b.name === name));
  }

  async stashApply(_repoPath: string, index: number): Promise<void> {
    if (!this.stashes[index]) throw new Error(`stash@{${index}} not found`);
  }

  async stashDrop(_repoPath: string, index: number): Promise<void> {
    this.stashes = this.stashes.filter((_, idx) => idx !== index);
  }

  async diffFileUnified(_repoPath: string, filePath: string): Promise<string> {
    const file = this.workingFiles.find((f) => f.path === filePath);
    if (!file) return '';
    const oldLines = file.headContent.split('\n');
    const newLines = file.workContent.split('\n');
    const body: string[] = [];
    const maxLen = Math.max(oldLines.length, newLines.length);
    for (let i = 0; i < maxLen; i += 1) {
      if (oldLines[i] === newLines[i]) {
        if (oldLines[i] !== undefined) body.push(` ${oldLines[i]}`);
      } else {
        if (oldLines[i] !== undefined) body.push(`-${oldLines[i]}`);
        if (newLines[i] !== undefined) body.push(`+${newLines[i]}`);
      }
    }
    return `diff --git a/${file.path} b/${file.path}\n--- a/${file.path}\n+++ b/${file.path}\n@@ -1,${oldLines.length} +1,${newLines.length} @@\n${body.join('\n')}\n`;
  }

  async parseDiffHunks(unifiedDiff: string): Promise<readonly GitHunkPatchRequest[]> {
    const hunks: GitHunkPatchRequest[] = [];
    let currentFile = '';
    let cur: {
      filePath: string;
      oldStart: number;
      oldCount: number;
      newStart: number;
      newCount: number;
      lines: string[];
    } | null = null;
    for (const line of unifiedDiff.split('\n')) {
      if (line.startsWith('diff --git ')) {
        if (cur) {
          hunks.push(cur);
          cur = null;
        }
        const m = /\sb\/(.+)$/.exec(line);
        currentFile = m ? m[1].replace(/^"|"$/g, '') : '';
      } else if (line.startsWith('@@ ')) {
        if (cur) hunks.push(cur);
        const m = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/.exec(line);
        if (m && currentFile) {
          cur = {
            filePath: currentFile,
            oldStart: Number(m[1]),
            oldCount: m[2] ? Number(m[2]) : 1,
            newStart: Number(m[3]),
            newCount: m[4] ? Number(m[4]) : 1,
            lines: [],
          };
        }
      } else if (cur && (line.startsWith(' ') || line.startsWith('+') || line.startsWith('-'))) {
        cur.lines.push(line);
      }
    }
    if (cur) hunks.push(cur);
    return hunks;
  }

  async buildHunkPatch(req: GitHunkPatchRequest): Promise<string> {
    const selected = req.selectedLineIndices ? new Set(req.selectedLineIndices) : null;
    const filtered: string[] = [];
    let oldCount = 0;
    let newCount = 0;
    req.lines.forEach((line, idx) => {
      if (line.startsWith('+')) {
        if (!selected || selected.has(idx)) {
          filtered.push(line);
          newCount += 1;
        }
      } else if (line.startsWith('-')) {
        if (!selected || selected.has(idx)) {
          filtered.push(line);
          oldCount += 1;
        } else {
          filtered.push(` ${line.slice(1)}`);
          oldCount += 1;
          newCount += 1;
        }
      } else {
        filtered.push(line);
        oldCount += 1;
        newCount += 1;
      }
    });
    return `diff --git a/${req.filePath} b/${req.filePath}\n--- a/${req.filePath}\n+++ b/${req.filePath}\n@@ -${req.oldStart},${oldCount} +${req.newStart},${newCount} @@\n${filtered.join('\n')}\n`;
  }

  async stageHunkPatch(_repoPath: string, patch: string): Promise<void> {
    const m = /^diff --git a\/.+ b\/(.+)$/m.exec(patch);
    const file = m?.[1];
    if (file) {
      await this.stageFile(_repoPath, file);
    }
  }

  async unstageHunkPatch(_repoPath: string, patch: string): Promise<void> {
    const m = /^diff --git a\/.+ b\/(.+)$/m.exec(patch);
    const file = m?.[1];
    if (file) {
      await this.unstageFile(_repoPath, file);
    }
  }

  async revertHunkPatch(_repoPath: string, patch: string): Promise<void> {
    const m = /^diff --git a\/.+ b\/(.+)$/m.exec(patch);
    const file = m?.[1];
    if (file) {
      await this.rollbackFile(_repoPath, file);
    }
  }

  async getConflictVersions(
    _repoPath: string,
    filePath: string,
  ): Promise<GitConflictThreeWayPayload> {
    const file = this.workingFiles.find((f) => f.path === filePath);
    return {
      path: filePath,
      base: file?.headContent ?? '',
      left: file?.workContent ?? '',
      right: file?.headContent ?? '',
    };
  }

  private changelistState: GitChangelistState = {
    activeChangelistId: 'default',
    changelists: [
      {
        id: 'default',
        name: 'Changes',
        comment: '',
        isDefault: true,
        files: [],
      },
    ],
    shelf: [],
  };
  private readonly shelfPatches = new Map<string, string>();

  async loadChangelists(): Promise<GitChangelistState> {
    const known = new Set(this.changelistState.changelists.flatMap((c) => c.files));
    const missing = this.workingFiles.map((f) => f.path).filter((p) => !known.has(p));
    if (missing.length > 0) {
      this.changelistState = {
        ...this.changelistState,
        changelists: this.changelistState.changelists.map((c) =>
          c.isDefault ? { ...c, files: [...c.files, ...missing] } : c,
        ),
      };
    }
    return this.changelistState;
  }

  async createChangelist(
    _repoPath: string,
    name: string,
    comment = '',
  ): Promise<GitChangelistState> {
    const id = `cl-${Date.now()}`;
    this.changelistState = {
      ...this.changelistState,
      changelists: [
        ...this.changelistState.changelists,
        { id, name, comment, isDefault: false, files: [] },
      ],
    };
    return this.changelistState;
  }

  async deleteChangelist(_repoPath: string, changelistId: string): Promise<GitChangelistState> {
    this.changelistState = {
      ...this.changelistState,
      changelists: this.changelistState.changelists.filter(
        (c) => c.isDefault || c.id !== changelistId,
      ),
    };
    return this.changelistState;
  }

  async assignChangelistFiles(
    _repoPath: string,
    changelistId: string,
    files: readonly string[],
  ): Promise<GitChangelistState> {
    const moving = new Set(files);
    this.changelistState = {
      ...this.changelistState,
      changelists: this.changelistState.changelists.map((c) => {
        const remaining = c.files.filter((f) => !moving.has(f));
        return c.id === changelistId
          ? { ...c, files: Array.from(new Set([...remaining, ...files])) }
          : { ...c, files: remaining };
      }),
    };
    return this.changelistState;
  }

  async shelveChanges(
    _repoPath: string,
    name: string,
    files: readonly string[],
  ): Promise<GitChangelistState> {
    const id = `shelf-${Date.now()}`;
    const patch = files.map((f) => `diff --git a/${f} b/${f}\n--- a/${f}\n+++ b/${f}`).join('\n');
    this.shelfPatches.set(id, patch);
    const moving = new Set(files);
    this.changelistState = {
      ...this.changelistState,
      changelists: this.changelistState.changelists.map((c) => ({
        ...c,
        files: c.files.filter((f) => !moving.has(f)),
      })),
      shelf: [
        {
          id,
          name,
          createdAtMs: Date.now(),
          files: [...files],
          patchFile: `${id}.patch`,
          baseCommit: this.commits[0]?.commit.hash ?? null,
        },
        ...this.changelistState.shelf,
      ],
    };
    return this.changelistState;
  }

  async unshelvePatch(
    _repoPath: string,
    shelfId: string,
    selectedFiles?: readonly string[],
    removeAfterUnshelve = true,
  ): Promise<GitChangelistState> {
    const target = this.changelistState.shelf.find((s) => s.id === shelfId);
    if (!target) return this.changelistState;
    const restored = selectedFiles?.length ? selectedFiles : target.files;
    this.changelistState = {
      ...this.changelistState,
      changelists: this.changelistState.changelists.map((c) =>
        c.isDefault ? { ...c, files: Array.from(new Set([...c.files, ...restored])) } : c,
      ),
      shelf: removeAfterUnshelve
        ? this.changelistState.shelf.filter((s) => s.id !== shelfId)
        : this.changelistState.shelf,
    };
    return this.changelistState;
  }

  async readShelvedPatch(_repoPath: string, shelfId: string): Promise<string> {
    return this.shelfPatches.get(shelfId) ?? '';
  }

  async executeInteractiveRebase(
    _repoPath: string,
    _baseCommit: string,
    plan: readonly GitRebasePlanItem[],
  ): Promise<GitInteractiveRebaseResult> {
    const kept = plan.filter((p) => p.action !== 'drop').length;
    return {
      completed: true,
      hasConflicts: false,
      pausedForEdit: false,
      recoveryRef: `refs/dev-commander/rebase-backup/${Date.now()}`,
      recoveryCommit: this.commits[0]?.commit.hash ?? '0000000',
      output: `Rebased ${kept} commit(s) (${plan.length - kept} dropped).`,
    };
  }

  async abortRebase(): Promise<void> {
    return;
  }

  async continueRebase(): Promise<string> {
    return 'Rebase continued.';
  }

  async listPullRequests(): Promise<readonly GitPullRequestSummary[]> {
    return [];
  }

  async getPullRequestDetail(): Promise<GitPullRequestDetail | null> {
    return null;
  }

  async getPullRequestDiff(): Promise<string> {
    return '';
  }

  async checkoutPullRequest(_repoPath: string, number: number): Promise<string> {
    return `Checked out PR #${number}`;
  }

  async commentPullRequest(_repoPath: string, number: number): Promise<string> {
    return `Commented on PR #${number}`;
  }

  async approvePullRequest(_repoPath: string, number: number): Promise<string> {
    return `Approved PR #${number}`;
  }

  async mergePullRequest(_repoPath: string, number: number): Promise<string> {
    return `Merged PR #${number}`;
  }

  async suggestCommitMessage(
    _repoPath: string,
    stagedFiles: readonly WorkingTreeFile[],
  ): Promise<string> {
    if (stagedFiles.length === 0) {
      return 'chore: update workspace configuration';
    }
    const hasRust = stagedFiles.some((f) => f.path.endsWith('.rs'));
    const hasUi = stagedFiles.some((f) => f.path.endsWith('.ts'));
    const hasDocs = stagedFiles.every((f) => f.path.endsWith('.md'));

    if (hasDocs) {
      return `docs: update ${stagedFiles[0].path.split('/').pop() ?? 'documentation'}`;
    }
    const scope = hasRust && hasUi ? 'git-browser' : hasRust ? 'dc-git' : 'git-browser';
    const fileList = stagedFiles
      .slice(0, 3)
      .map((f) => f.path.split('/').pop() ?? f.path)
      .join(', ');
    return `feat(${scope}): update ${fileList}`;
  }

  private collectReachableHashes(startHash: string): Set<string> {
    const byHash = new Map(this.commits.map((r) => [r.commit.hash, r.commit]));
    const visited = new Set<string>();
    const stack = [startHash];
    while (stack.length > 0) {
      const current = stack.pop();
      if (!current || visited.has(current)) {
        continue;
      }
      visited.add(current);
      const entry = byHash.get(current);
      if (entry) {
        for (const parent of entry.parents) {
          stack.push(parent);
        }
      }
    }
    return visited;
  }
}
