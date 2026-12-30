import type { GitCloneApi } from './clone/git-clone.api';
import type { GitHostingApi } from './clone/git-hosting.api';

export type * from './clone/git-clone.api';
export type * from './clone/git-hosting.api';
export type BranchKind = 'local' | 'remote' | 'tag';

export interface BranchRef {
  /**
   * Short name as Git abbreviates it. Not always the name below `refs/heads`, `refs/remotes` or
   * `refs/tags`: a branch and a tag of the same name arrive as `heads/<name>` and `tags/<name>`.
   */
  readonly name: string;
  /** Full, unambiguous ref name, e.g. `refs/heads/feature`. Pass this to Git. */
  readonly fullRef: string;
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

/** Outcome of `rollbackPaths`: every file that was touched, by kind of change. */
export interface GitRollbackResult {
  /** Files restored from `HEAD` (index and working tree). */
  readonly revertedFiles: readonly string[];
  /** Files removed from the index because they are not part of `HEAD`. */
  readonly unstagedFiles: readonly string[];
  /** Working copies deleted because deleting untracked files was requested. */
  readonly deletedUntracked: readonly string[];
}

/** One file as it is stored in a revision, see `readFileAtRevision`. */
export interface GitFileAtRevision {
  /** Normalized repository-relative path. */
  readonly path: string;
  /** The revision as requested (`HEAD`, a branch, a tag or a commit hash). */
  readonly revision: string;
  /** Abbreviated hash of the commit the revision resolves to. */
  readonly resolvedShortHash: string;
  /** Text content; empty when `isBinary` is true. */
  readonly content: string;
  readonly isBinary: boolean;
  readonly byteLen: number;
}

/** What `git push` would send, see `pushPreview`. */
export interface GitPushPreview {
  /** Checked out local branch; null for a detached or unborn HEAD. */
  readonly branch?: string | null;
  readonly detached: boolean;
  /** HEAD points at a commit; false in a repository without commits (nothing to push). */
  readonly hasCommits: boolean;
  /** Remote the push goes to; null when the repository has no remote. */
  readonly remote?: string | null;
  /** Branch on the remote the push updates. */
  readonly remoteBranch?: string | null;
  readonly hasUpstream: boolean;
  /** The remote-tracking branch of the target exists locally. */
  readonly remoteBranchExists: boolean;
  /** Outgoing commits, newest first. */
  readonly commits: readonly CommitEntry[];
  /** More outgoing commits exist than were listed. */
  readonly truncated: boolean;
}

/** Outcome of `resetToUpstream`. */
export interface GitUpstreamResetResult {
  /** Remote branch the local branch now equals, e.g. `origin/main`. */
  readonly upstream: string;
  /** Commit the branch pointed to before the reset. */
  readonly previousHead: string;
  /** The uncommitted changes were saved as `stash@{0}` first. */
  readonly stashed: boolean;
}

export type GitHostingProvider = 'gitHub' | 'gitLab';

/** A multi-step Git operation that stopped and waits for the user. */
export type GitOperationKind = 'merge' | 'rebase' | 'cherryPick' | 'revert' | 'bisect';

/** Repository facts for the `Git >` context menu, see `repoContextSummary`. */
export interface GitRepoContextSummary {
  readonly isGitRepo: boolean;
  readonly branch?: string | null;
  readonly headShortHash?: string | null;
  readonly stashCount: number;
  readonly remoteCount: number;
  readonly hostingProvider?: GitHostingProvider | null;
  readonly hasLocalChanges: boolean;
  /** Merge, rebase, cherry-pick, revert or bisect in progress (also without conflict entries). */
  readonly operationInProgress?: GitOperationKind | null;
}

/** Request of `buildRemoteWebUrl`; `relPath` is relative to the project folder. */
export interface GitRemoteWebUrlRequest {
  readonly relPath?: string | null;
  readonly isDir: boolean;
  readonly startLine?: number | null;
  readonly endLine?: number | null;
  /** Link the full HEAD hash (permalink) instead of the upstream branch. */
  readonly preferCommitSha?: boolean;
}

/** Browser link into GitHub or GitLab. */
export interface GitRemoteWebLink {
  readonly url: string;
  /** `https://<host>/<owner>/<repo>`. */
  readonly repoUrl: string;
  readonly provider: GitHostingProvider;
  readonly remote: string;
  /** Branch name or full commit hash used in the link. */
  readonly gitRef: string;
  readonly refIsCommit: boolean;
  /** Branch of the checked out branch's upstream on that remote. */
  readonly upstreamBranch?: string | null;
}

export interface GitBackendApi extends GitCloneApi, GitHostingApi {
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
  /** Stages files, directories or `.`; resolves with the number of entries added to the index. */
  stagePaths?(repoPath: string, paths: readonly string[]): Promise<number>;
  /** Removes files, directories or `.` from the index without touching the working tree. */
  unstagePaths?(repoPath: string, paths: readonly string[]): Promise<void>;
  /** Discards local changes below `paths`; untracked files are deleted only on request. */
  rollbackPaths?(
    repoPath: string,
    paths: readonly string[],
    deleteUntracked: boolean,
  ): Promise<GitRollbackResult>;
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
  reset?(repoPath: string, target: string, mode: ResetMode): Promise<string>;
  /**
   * Stashes uncommitted changes (untracked files included), then makes the checked out branch
   * equal to its upstream. Rejects without touching anything when `HEAD` is no longer
   * `expectedHead` (full hash). Does not fetch.
   */
  resetToUpstream?(repoPath: string, expectedHead: string): Promise<GitUpstreamResetResult>;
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
  stashPush(
    repoPath: string,
    message?: string,
    includeUntracked?: boolean,
    keepIndex?: boolean,
  ): Promise<void>;
  /** Patch of `stash@{index}` (with the untracked files of a `-u` stash), capped at 1 MiB. */
  stashShowPatch(repoPath: string, index: number): Promise<string>;
  /** Remote, target branch and outgoing commits of a push of the checked out branch. */
  pushPreview(
    repoPath: string,
    options?: { readonly remote?: string; readonly branch?: string; readonly limit?: number },
  ): Promise<GitPushPreview>;
  /** Cheap repository facts for the `Git >` menu; never rejects for a folder outside Git. */
  repoContextSummary(repoPath: string): Promise<GitRepoContextSummary>;
  /** Aborts the operation Git stopped in; resolves with its kind, `null` when none was running. */
  abortOperation(repoPath: string): Promise<GitOperationKind | null>;
  /** GitHub/GitLab browser link; rejects when no hosted remote or no commit exists. */
  buildRemoteWebUrl(repoPath: string, request: GitRemoteWebUrlRequest): Promise<GitRemoteWebLink>;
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
  /**
   * Reads a file as stored in `revision` without touching the working tree. Rejects with code
   * `notFound` when the file or the revision does not exist.
   */
  readFileAtRevision(
    repoPath: string,
    revision: string,
    filePath: string,
  ): Promise<GitFileAtRevision>;
  /**
   * Lists the files below `path` (omitted, empty or `.` = whole repository) that differ between
   * `rev` and the working tree. `added`/`untracked` exist only locally, `deleted` only in `rev`.
   */
  diffPathAgainstRev(
    repoPath: string,
    rev: string,
    path?: string | null,
    includeUntracked?: boolean,
  ): Promise<readonly ChangedFileEntry[]>;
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

import { GIT_BACKEND_API } from './git-backend.token';
export { GIT_BACKEND_API };
export * from './git-backend.in-memory';
