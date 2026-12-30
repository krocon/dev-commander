import {
  BlameLine,
  BranchRef,
  ChangedFileEntry,
  CommitDetail,
  CommitFilter,
  CommitGraphRow,
  GitBackendApi,
  GitBranchReviewResult,
  GitChangelistState,
  GitCommitMessageResult,
  GitConflictThreeWayPayload,
  GitExplainChangesResult,
  GitFileAtRevision,
  GitFileDiffPair,
  GitRollbackResult,
  GitFileHistoryOptions,
  GitFileRevisionDiffOptions,
  GitHunkPatchRequest,
  GitInteractiveRebaseResult,
  GitMergeSuggestionResult,
  GitPrDescriptionResult,
  GitPullRequestDetail,
  GitPullRequestSummary,
  GitOperationKind,
  GitPushPreview,
  GitRebasePlanItem,
  GitRemoteWebLink,
  GitRemoteWebUrlRequest,
  GitRepoContextSummary,
  GitStatusSummary,
  GitUpstreamResetResult,
  GutterDiffHunk,
  InMemoryGitBackend,
  MergeBranchResult,
  PrMergeStrategy,
  RemoteInfo,
  ResetMode,
  StashEntry,
  WorkingTreeFile,
  WorktreeInfo,
} from '@dev-commander/git-browser/backend';
import { TauriGitCloneBackend } from './git-clone';
import { invokeCommand, isDesktopRuntime } from './ipc';

export class TauriGitBackend extends TauriGitCloneBackend implements GitBackendApi {
  readonly isDesktopLive = true;

  async getStatus(repoPath: string): Promise<GitStatusSummary> {
    return invokeCommand<GitStatusSummary>('git_status', { repoPath });
  }

  async logCommits(repoPath: string, filter: CommitFilter): Promise<readonly CommitGraphRow[]> {
    return invokeCommand<CommitGraphRow[]>('git_log_graph', { repoPath, filter });
  }

  async getCommitDetail(repoPath: string, hash: string): Promise<CommitDetail> {
    return invokeCommand<CommitDetail>('git_commit_detail', { repoPath, hash });
  }

  async getCommitFileDiff(
    repoPath: string,
    hash: string,
    filePath: string,
  ): Promise<GitFileDiffPair> {
    return invokeCommand<GitFileDiffPair>('git_file_diff_pair', {
      repoPath,
      filePath,
      commitHash: hash,
    });
  }

  async getWorkingTreeFileDiff(repoPath: string, filePath: string): Promise<GitFileDiffPair> {
    return invokeCommand<GitFileDiffPair>('git_file_diff_pair', {
      repoPath,
      filePath,
      commitHash: null,
    });
  }

  async listBranchesAndTags(repoPath: string): Promise<readonly BranchRef[]> {
    return invokeCommand<BranchRef[]>('git_branches', { repoPath });
  }

  async checkoutBranch(repoPath: string, name: string): Promise<void> {
    await invokeCommand<void>('git_checkout_branch', { repoPath, name });
  }

  async createBranch(
    repoPath: string,
    name: string,
    startPoint?: string,
    checkout?: boolean,
  ): Promise<void> {
    await invokeCommand<void>('git_create_branch', {
      repoPath,
      name,
      startPoint: startPoint ?? null,
      checkout: checkout ?? true,
    });
  }

  async renameBranch(repoPath: string, oldName: string, newName: string): Promise<void> {
    await invokeCommand<void>('git_rename_branch', { repoPath, oldName, newName });
  }

  async deleteBranch(repoPath: string, name: string, force?: boolean): Promise<void> {
    await invokeCommand<void>('git_delete_branch', { repoPath, name, force: force ?? false });
  }

  async mergeBranch(repoPath: string, branch: string): Promise<MergeBranchResult> {
    return invokeCommand<MergeBranchResult>('git_merge_branch', { repoPath, branch });
  }

  async stageFile(repoPath: string, filePath: string): Promise<void> {
    await invokeCommand<void>('git_stage_file', { repoPath, filePath });
  }

  async unstageFile(repoPath: string, filePath: string): Promise<void> {
    await invokeCommand<void>('git_unstage_file', { repoPath, filePath });
  }

  async rollbackFile(repoPath: string, filePath: string): Promise<void> {
    await invokeCommand<void>('git_rollback_file', { repoPath, filePath });
  }

  async stagePaths(repoPath: string, paths: readonly string[]): Promise<number> {
    return invokeCommand<number>('git_stage_paths', { repoPath, paths: [...paths] });
  }

  async unstagePaths(repoPath: string, paths: readonly string[]): Promise<void> {
    await invokeCommand<void>('git_unstage_paths', { repoPath, paths: [...paths] });
  }

  async rollbackPaths(
    repoPath: string,
    paths: readonly string[],
    deleteUntracked: boolean,
  ): Promise<GitRollbackResult> {
    return invokeCommand<GitRollbackResult>('git_rollback_paths', {
      repoPath,
      paths: [...paths],
      deleteUntracked,
    });
  }

  async commit(
    repoPath: string,
    message: string,
    amend?: boolean,
    sign?: boolean,
  ): Promise<string> {
    return invokeCommand<string>('git_commit', {
      repoPath,
      message,
      amend: amend ?? false,
      sign: sign ?? false,
    });
  }

  async push(
    repoPath: string,
    options?: {
      readonly remote?: string;
      readonly branch?: string;
      readonly setUpstream?: boolean;
      readonly forceWithLease?: boolean;
    },
  ): Promise<string> {
    return invokeCommand<string>('git_push', {
      repoPath,
      remote: options?.remote ?? null,
      branch: options?.branch ?? null,
      setUpstream: options?.setUpstream ?? false,
      forceWithLease: options?.forceWithLease ?? false,
    });
  }

  async pull(
    repoPath: string,
    options?: { readonly remote?: string; readonly branch?: string; readonly rebase?: boolean },
  ): Promise<string> {
    return invokeCommand<string>('git_pull', {
      repoPath,
      remote: options?.remote ?? null,
      branch: options?.branch ?? null,
      // Omitted: no explicit choice, the user's `pull.rebase` decides (Git browser toolbar).
      rebase: options?.rebase ?? null,
    });
  }

  async fetch(repoPath: string, remote?: string, prune = true): Promise<string> {
    return invokeCommand<string>('git_fetch', {
      repoPath,
      remote: remote ?? null,
      prune,
    });
  }

  async reset(repoPath: string, target: string, mode: ResetMode): Promise<string> {
    return invokeCommand<string>('git_reset', { repoPath, target, mode });
  }

  async rebase(repoPath: string, upstream: string): Promise<MergeBranchResult> {
    return invokeCommand<MergeBranchResult>('git_rebase', { repoPath, upstream });
  }

  async cherryPick(repoPath: string, commit: string): Promise<MergeBranchResult> {
    return invokeCommand<MergeBranchResult>('git_cherry_pick', { repoPath, commit });
  }

  async revertCommit(repoPath: string, commit: string): Promise<MergeBranchResult> {
    return invokeCommand<MergeBranchResult>('git_revert_commit', { repoPath, commit });
  }

  async createTag(
    repoPath: string,
    name: string,
    target?: string,
    message?: string,
  ): Promise<void> {
    await invokeCommand<void>('git_create_tag', {
      repoPath,
      name,
      target: target ?? null,
      message: message ?? null,
    });
  }

  async deleteTag(repoPath: string, name: string): Promise<void> {
    await invokeCommand<void>('git_delete_tag', { repoPath, name });
  }

  async addRemote(repoPath: string, name: string, url: string): Promise<void> {
    await invokeCommand<void>('git_add_remote', { repoPath, name, url });
  }

  async removeRemote(repoPath: string, name: string): Promise<void> {
    await invokeCommand<void>('git_remove_remote', { repoPath, name });
  }

  async applyPatch(repoPath: string, patch: string, checkOnly = false): Promise<string> {
    return invokeCommand<string>('git_apply_patch', { repoPath, patch, checkOnly });
  }

  async listWorktrees(repoPath: string): Promise<readonly WorktreeInfo[]> {
    return invokeCommand<WorktreeInfo[]>('git_worktrees', { repoPath });
  }

  async addWorktree(
    repoPath: string,
    worktreePath: string,
    branch: string,
    createBranch: boolean,
  ): Promise<WorktreeInfo> {
    return invokeCommand<WorktreeInfo>('git_add_worktree', {
      repoPath,
      worktreePath,
      branch,
      createBranch,
    });
  }

  async removeWorktree(repoPath: string, worktreePath: string, force?: boolean): Promise<void> {
    await invokeCommand<void>('git_remove_worktree', {
      repoPath,
      worktreePath,
      force: force ?? false,
    });
  }

  async stashPush(
    repoPath: string,
    message?: string,
    includeUntracked?: boolean,
    keepIndex?: boolean,
  ): Promise<void> {
    await invokeCommand<void>('git_stash_push', {
      repoPath,
      message: message ?? null,
      includeUntracked: includeUntracked ?? false,
      keepIndex: keepIndex ?? false,
    });
  }

  async stashShowPatch(repoPath: string, index: number): Promise<string> {
    return invokeCommand<string>('git_stash_show_patch', { repoPath, index });
  }

  async pushPreview(
    repoPath: string,
    options?: { readonly remote?: string; readonly branch?: string; readonly limit?: number },
  ): Promise<GitPushPreview> {
    return invokeCommand<GitPushPreview>('git_push_preview', {
      repoPath,
      remote: options?.remote ?? null,
      branch: options?.branch ?? null,
      limit: options?.limit ?? null,
    });
  }

  async abortOperation(repoPath: string): Promise<GitOperationKind | null> {
    return invokeCommand<GitOperationKind | null>('git_abort_operation', { repoPath });
  }

  async resetToUpstream(repoPath: string, expectedHead: string): Promise<GitUpstreamResetResult> {
    return invokeCommand<GitUpstreamResetResult>('git_reset_to_upstream', {
      repoPath,
      expectedHead,
    });
  }

  async repoContextSummary(repoPath: string): Promise<GitRepoContextSummary> {
    return invokeCommand<GitRepoContextSummary>('git_repo_context_summary', { repoPath });
  }

  async buildRemoteWebUrl(
    repoPath: string,
    request: GitRemoteWebUrlRequest,
  ): Promise<GitRemoteWebLink> {
    return invokeCommand<GitRemoteWebLink>('git_build_remote_web_url', {
      repoPath,
      relPath: request.relPath || null,
      isDir: request.isDir,
      startLine: request.startLine ?? null,
      endLine: request.endLine ?? null,
      preferCommitSha: request.preferCommitSha ?? false,
    });
  }

  async stashList(repoPath: string): Promise<readonly StashEntry[]> {
    return invokeCommand<StashEntry[]>('git_stash_list', { repoPath });
  }

  async stashPop(repoPath: string, index: number): Promise<void> {
    await invokeCommand<void>('git_stash_pop', { repoPath, index });
  }

  async stashApply(repoPath: string, index: number): Promise<void> {
    await invokeCommand<void>('git_stash_apply', { repoPath, index });
  }

  async stashDrop(repoPath: string, index: number): Promise<void> {
    await invokeCommand<void>('git_stash_drop', { repoPath, index });
  }

  async createPatch(repoPath: string, commitOrRange?: string): Promise<string> {
    return invokeCommand<string>('git_create_patch', {
      repoPath,
      commitOrRange: commitOrRange ?? null,
    });
  }

  async blameFile(
    repoPath: string,
    filePath: string,
    revision?: string,
  ): Promise<readonly BlameLine[]> {
    return invokeCommand<BlameLine[]>('git_blame_file', {
      repoPath,
      filePath,
      revision: revision ?? null,
    });
  }

  async fileHistory(
    repoPath: string,
    filePath: string,
    limit?: number,
    options?: GitFileHistoryOptions,
  ): Promise<readonly CommitGraphRow[]> {
    return invokeCommand<CommitGraphRow[]>('git_file_history', {
      repoPath,
      filePath,
      limit: limit ?? 200,
      branch: options?.branch ?? null,
      startLine: options?.startLine ?? null,
      endLine: options?.endLine ?? null,
    });
  }

  async getFileRevisionsDiff(
    repoPath: string,
    filePath: string,
    options: GitFileRevisionDiffOptions,
  ): Promise<GitFileDiffPair> {
    return invokeCommand<GitFileDiffPair>('git_file_diff_pair', {
      repoPath,
      filePath,
      commitHash: options.commitHash,
      baseCommitHash: options.baseCommitHash ?? null,
      compareWithLocal: options.compareWithLocal ?? false,
    });
  }

  async readFileAtRevision(
    repoPath: string,
    revision: string,
    filePath: string,
  ): Promise<GitFileAtRevision> {
    return invokeCommand<GitFileAtRevision>('git_read_file_at_revision', {
      repoPath,
      revision,
      filePath,
    });
  }

  async diffPathAgainstRev(
    repoPath: string,
    rev: string,
    path?: string | null,
    includeUntracked?: boolean,
  ): Promise<readonly ChangedFileEntry[]> {
    return invokeCommand<ChangedFileEntry[]>('git_diff_path_against_rev', {
      repoPath,
      rev,
      path: path || null,
      includeUntracked: includeUntracked ?? false,
    });
  }

  async gutterDiffHunks(repoPath: string, filePath: string): Promise<readonly GutterDiffHunk[]> {
    return invokeCommand<GutterDiffHunk[]>('git_gutter_diff_hunks', { repoPath, filePath });
  }

  async listRemotes(repoPath: string): Promise<readonly RemoteInfo[]> {
    return invokeCommand<RemoteInfo[]>('git_list_remotes', { repoPath });
  }

  async suggestCommitMessage(
    repoPath: string,
    stagedFiles: readonly WorkingTreeFile[],
  ): Promise<string> {
    if (stagedFiles.length === 0) {
      throw new Error('Stage at least one file before generating an AI commit message.');
    }
    const result = await this.generateCommitMessageAi(repoPath);
    return result.message;
  }

  async suggestConventionalScopes(changedPaths: readonly string[]): Promise<readonly string[]> {
    return invokeCommand<string[]>('git_suggest_conventional_scopes', {
      changedPaths: [...changedPaths],
    });
  }

  async generateCommitMessageAi(
    repoPath: string,
    providerId?: string | null,
    model?: string | null,
  ): Promise<GitCommitMessageResult> {
    return invokeCommand<GitCommitMessageResult>('ai_git_generate_commit_message', {
      repoPath,
      providerId: providerId ?? null,
      model: model ?? null,
    });
  }

  async generatePrDescriptionAi(
    repoPath: string,
    baseBranch: string,
    headBranch?: string | null,
    providerId?: string | null,
    model?: string | null,
  ): Promise<GitPrDescriptionResult> {
    return invokeCommand<GitPrDescriptionResult>('ai_git_generate_pr_description', {
      repoPath,
      baseBranch,
      headBranch: headBranch ?? null,
      providerId: providerId ?? null,
      model: model ?? null,
    });
  }

  async explainChangesAi(
    repoPath: string,
    commitOrRange: string,
    providerId?: string | null,
    model?: string | null,
  ): Promise<GitExplainChangesResult> {
    return invokeCommand<GitExplainChangesResult>('ai_git_explain_changes', {
      repoPath,
      commitOrRange,
      providerId: providerId ?? null,
      model: model ?? null,
    });
  }

  async suggestMergeResolutionAi(
    repoPath: string | null,
    filePath: string,
    baseContent: string,
    leftContent: string,
    rightContent: string,
    providerId?: string | null,
    model?: string | null,
  ): Promise<GitMergeSuggestionResult> {
    return invokeCommand<GitMergeSuggestionResult>('ai_git_suggest_merge_resolution', {
      repoPath: repoPath ?? null,
      filePath,
      baseContent,
      leftContent,
      rightContent,
      providerId: providerId ?? null,
      model: model ?? null,
    });
  }

  async reviewBranchDiffAi(
    repoPath: string,
    baseBranch: string,
    headBranch?: string | null,
    providerId?: string | null,
    model?: string | null,
  ): Promise<GitBranchReviewResult> {
    return invokeCommand<GitBranchReviewResult>('ai_git_review_branch_diff', {
      repoPath,
      baseBranch,
      headBranch: headBranch ?? null,
      providerId: providerId ?? null,
      model: model ?? null,
    });
  }

  async diffFileUnified(repoPath: string, filePath: string, cached = false): Promise<string> {
    return invokeCommand<string>('git_diff_file_unified', { repoPath, filePath, cached });
  }

  async parseDiffHunks(unifiedDiff: string): Promise<readonly GitHunkPatchRequest[]> {
    return invokeCommand<GitHunkPatchRequest[]>('git_parse_diff_hunks', { unifiedDiff });
  }

  async buildHunkPatch(request: GitHunkPatchRequest): Promise<string> {
    return invokeCommand<string>('git_build_hunk_patch', { request });
  }

  async stageHunkPatch(repoPath: string, patch: string): Promise<void> {
    await invokeCommand<void>('git_stage_hunk_patch', { repoPath, patch });
  }

  async unstageHunkPatch(repoPath: string, patch: string): Promise<void> {
    await invokeCommand<void>('git_unstage_hunk_patch', { repoPath, patch });
  }

  async revertHunkPatch(repoPath: string, patch: string): Promise<void> {
    await invokeCommand<void>('git_revert_hunk_patch', { repoPath, patch });
  }

  async getConflictVersions(
    repoPath: string,
    filePath: string,
  ): Promise<GitConflictThreeWayPayload> {
    return invokeCommand<GitConflictThreeWayPayload>('git_conflict_versions', {
      repoPath,
      filePath,
    });
  }

  async loadChangelists(repoPath: string): Promise<GitChangelistState> {
    return invokeCommand<GitChangelistState>('git_load_changelists', { repoPath });
  }

  async createChangelist(
    repoPath: string,
    name: string,
    comment?: string,
  ): Promise<GitChangelistState> {
    return invokeCommand<GitChangelistState>('git_create_changelist', {
      repoPath,
      name,
      comment: comment ?? null,
    });
  }

  async deleteChangelist(repoPath: string, changelistId: string): Promise<GitChangelistState> {
    return invokeCommand<GitChangelistState>('git_delete_changelist', { repoPath, changelistId });
  }

  async assignChangelistFiles(
    repoPath: string,
    changelistId: string,
    files: readonly string[],
  ): Promise<GitChangelistState> {
    return invokeCommand<GitChangelistState>('git_assign_changelist_files', {
      repoPath,
      changelistId,
      files: [...files],
    });
  }

  async shelveChanges(
    repoPath: string,
    name: string,
    files: readonly string[],
    revertAfterShelve = true,
  ): Promise<GitChangelistState> {
    return invokeCommand<GitChangelistState>('git_shelve_changes', {
      repoPath,
      name,
      files: [...files],
      revertAfterShelve,
    });
  }

  async unshelvePatch(
    repoPath: string,
    shelfId: string,
    selectedFiles?: readonly string[],
    removeAfterUnshelve = true,
  ): Promise<GitChangelistState> {
    return invokeCommand<GitChangelistState>('git_unshelve_patch', {
      repoPath,
      shelfId,
      selectedFiles: selectedFiles ? [...selectedFiles] : null,
      removeAfterUnshelve,
    });
  }

  async readShelvedPatch(repoPath: string, shelfId: string): Promise<string> {
    return invokeCommand<string>('git_read_shelved_patch', { repoPath, shelfId });
  }

  async executeInteractiveRebase(
    repoPath: string,
    baseCommit: string,
    plan: readonly GitRebasePlanItem[],
  ): Promise<GitInteractiveRebaseResult> {
    return invokeCommand<GitInteractiveRebaseResult>('git_execute_interactive_rebase', {
      repoPath,
      baseCommit,
      plan: [...plan],
    });
  }

  async abortRebase(repoPath: string): Promise<void> {
    await invokeCommand<void>('git_abort_rebase', { repoPath });
  }

  async continueRebase(repoPath: string): Promise<string> {
    return invokeCommand<string>('git_continue_rebase', { repoPath });
  }

  async listPullRequests(repoPath: string): Promise<readonly GitPullRequestSummary[]> {
    return invokeCommand<GitPullRequestSummary[]>('git_list_pull_requests', { repoPath });
  }

  async getPullRequestDetail(
    repoPath: string,
    number: number,
  ): Promise<GitPullRequestDetail | null> {
    return invokeCommand<GitPullRequestDetail | null>('git_pr_detail', { repoPath, number });
  }

  async getPullRequestDiff(repoPath: string, number: number): Promise<string> {
    return invokeCommand<string>('git_pr_diff', { repoPath, number });
  }

  async checkoutPullRequest(repoPath: string, number: number): Promise<string> {
    return invokeCommand<string>('git_pr_checkout', { repoPath, number });
  }

  async commentPullRequest(repoPath: string, number: number, body: string): Promise<string> {
    return invokeCommand<string>('git_pr_comment', { repoPath, number, body });
  }

  async approvePullRequest(repoPath: string, number: number, body?: string): Promise<string> {
    return invokeCommand<string>('git_pr_approve', { repoPath, number, body: body ?? null });
  }

  async mergePullRequest(
    repoPath: string,
    number: number,
    strategy: PrMergeStrategy = 'merge',
  ): Promise<string> {
    return invokeCommand<string>('git_pr_merge', { repoPath, number, strategy });
  }
}

export function createGitBackend(): GitBackendApi {
  return isDesktopRuntime() ? new TauriGitBackend() : new InMemoryGitBackend();
}
