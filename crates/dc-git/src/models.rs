//! Domain models for `crates/dc-git`, serialized in camelCase for TypeScript/IPC alignment.

use serde::{Deserialize, Serialize};

/// Classification of a Git reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum BranchKind {
    Local,
    Remote,
    Tag,
}

/// A local branch, remote-tracking branch, or tag reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct BranchRef {
    /// Short name as Git abbreviates it (`%(refname:short)`). Not always the name below
    /// `refs/heads`, `refs/remotes` or `refs/tags`: a branch and a tag of the same name are
    /// reported as `heads/<name>` and `tags/<name>`.
    pub name: String,
    /// Full, unambiguous ref name (`refs/heads/feature`, `refs/remotes/origin/main`,
    /// `refs/tags/v1.0`). Pass this to Git when a specific ref is meant. Empty only when the
    /// list came from an older `dc-server` that does not report it yet.
    #[serde(default)]
    pub full_ref: String,
    pub kind: BranchKind,
    pub is_head: bool,
    pub target_hash: String,
}

/// Hierarchical node in the Git Log branch/tag sidebar tree (e.g. `Local -> feat -> super-editor`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchTreeNode {
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub full_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<BranchKind>,
    pub is_folder: bool,
    pub is_head: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_hash: Option<String>,
    pub children: Vec<BranchTreeNode>,
}

/// A single commit entry from `git log`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CommitEntry {
    pub hash: String,
    pub short_hash: String,
    pub author: String,
    pub timestamp: String,
    pub subject: String,
    pub parents: Vec<String>,
    pub refs: Vec<String>,
    pub lane: usize,
}

/// A visual connection segment from a commit row down to the next row in the Metro branch graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct GraphEdge {
    pub from_lane: usize,
    pub to_lane: usize,
    pub color_index: usize,
}

/// A commit enriched with deterministic Metro branch-graph layout geometry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CommitGraphRow {
    pub commit: CommitEntry,
    pub lane: usize,
    pub color_index: usize,
    pub edges: Vec<GraphEdge>,
    pub active_lanes: Vec<usize>,
}

/// Query filters for `GitRepo::log_commits`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitFilter {
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub regex: bool,
    #[serde(default)]
    pub case_sensitive: bool,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub since: Option<String>,
    #[serde(default)]
    pub until: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub offset: Option<usize>,
}

/// Status of a file in the working tree or a commit diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum FileStatusKind {
    Modified,
    Added,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
}

/// A file with uncommitted changes in the working tree or index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct WorkingTreeFile {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub old_path: Option<String>,
    pub status: FileStatusKind,
    pub staged: bool,
    pub unstaged: bool,
}

/// Summary of the repository's current HEAD and working tree status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct GitStatusSummary {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub head_hash: Option<String>,
    pub detached: bool,
    pub ahead: usize,
    pub behind: usize,
    pub files: Vec<WorkingTreeFile>,
    pub has_conflicts: bool,
}

/// A file modified by a specific commit, or differing between a revision and the working tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ChangedFileEntry {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub old_path: Option<String>,
    pub status: FileStatusKind,
    pub additions: usize,
    pub deletions: usize,
}

/// Full metadata and changed files for a selected commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitDetail {
    pub commit: CommitEntry,
    pub author_email: String,
    pub body: String,
    pub changed_files: Vec<ChangedFileEntry>,
}

/// Content of one file as stored in a revision, see [`crate::GitRepo::read_file_at_revision`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct FileAtRevisionResult {
    /// Normalized path relative to the folder the repository handle was opened for.
    pub path: String,
    /// The revision as it was requested (`HEAD`, a branch, a tag or a commit hash).
    pub revision: String,
    /// Abbreviated hash of the commit `revision` resolves to.
    pub resolved_short_hash: String,
    /// Text content; empty when `is_binary` is true.
    pub content: String,
    pub is_binary: bool,
    /// Size of the stored blob in bytes.
    pub byte_len: usize,
}

/// Structured outcome of a merge attempt, surfacing conflicts without losing detail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeBranchResult {
    pub merged: bool,
    pub has_conflicts: bool,
    pub conflicting_files: Vec<String>,
    pub output: String,
}

/// Outcome of [`crate::GitRepo::rollback_paths`], listing every file that was touched.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RollbackResult {
    /// Files restored from `HEAD` in index and working tree.
    pub reverted_files: Vec<String>,
    /// Files removed from the index because they are not part of `HEAD`.
    pub unstaged_files: Vec<String>,
    /// Working copies deleted because the caller opted in to deleting untracked files.
    pub deleted_untracked: Vec<String>,
}

/// Metadata for a Git worktree returned by `git worktree list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeInfo {
    pub path: String,
    pub head_hash: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub branch: Option<String>,
    pub is_bare: bool,
    pub is_main: bool,
    pub is_detached: bool,
}

/// Entry from `git stash list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StashEntry {
    pub index: usize,
    pub reference: String,
    pub branch: String,
    pub message: String,
    pub timestamp: String,
}

/// Per-line blame annotation from `git blame --porcelain`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlameLine {
    pub line_number: usize,
    pub commit_hash: String,
    pub short_hash: String,
    pub author: String,
    pub timestamp: String,
    pub summary: String,
    pub content: String,
}

/// Classification of an editor gutter diff marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GutterDiffHunkKind {
    Added,
    Modified,
    Deleted,
}

/// A diff hunk mapped to 1-based editor lines for live gutter markers and rollback preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GutterDiffHunk {
    pub start_line: usize,
    pub line_count: usize,
    pub kind: GutterDiffHunkKind,
    pub old_start_line: usize,
    pub old_line_count: usize,
    pub original_lines: Vec<String>,
}

/// Configured Git remote URLs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteInfo {
    pub name: String,
    pub fetch_url: String,
    pub push_url: String,
}

/// Strategy for `git reset`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ResetMode {
    Soft,
    Mixed,
    Hard,
}

impl ResetMode {
    pub fn as_git_flag(self) -> &'static str {
        match self {
            Self::Soft => "--soft",
            Self::Mixed => "--mixed",
            Self::Hard => "--hard",
        }
    }
}

/// Strategy for merging a pull/merge request via `gh`/`glab`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PrMergeStrategy {
    #[default]
    Merge,
    Squash,
    Rebase,
}

/// What `git push` would send, see [`crate::GitRepo::push_preview`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct PushPreview {
    /// Checked out local branch; `None` for a detached or unborn `HEAD`.
    #[ts(optional = nullable)]
    pub branch: Option<String>,
    pub detached: bool,
    /// `HEAD` points at a commit (false in a repository without commits: nothing to push).
    #[serde(default = "default_true")]
    pub has_commits: bool,
    /// Remote the push goes to; `None` when the repository has no remote.
    #[ts(optional = nullable)]
    pub remote: Option<String>,
    /// Branch on the remote the push updates.
    #[ts(optional = nullable)]
    pub remote_branch: Option<String>,
    /// The local branch has a configured upstream (`branch.<name>.remote` / `.merge`).
    pub has_upstream: bool,
    /// `refs/remotes/<remote>/<remote_branch>` exists locally.
    pub remote_branch_exists: bool,
    /// Outgoing commits, newest first.
    pub commits: Vec<CommitEntry>,
    /// More outgoing commits exist than were requested.
    pub truncated: bool,
}

/// Outcome of [`crate::GitRepo::reset_to_upstream`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct UpstreamResetResult {
    /// Remote branch the local branch now equals, e.g. `origin/main`.
    pub upstream: String,
    /// Commit the branch pointed to before the reset.
    pub previous_head: String,
    /// The uncommitted changes were saved as `stash@{0}` first.
    pub stashed: bool,
}

/// Repository facts for the `Git >` context menu, see [`crate::GitRepo::context_summary`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct GitRepoContextSummary {
    pub is_git_repo: bool,
    #[ts(optional = nullable)]
    pub branch: Option<String>,
    #[ts(optional = nullable)]
    pub head_short_hash: Option<String>,
    pub stash_count: usize,
    pub remote_count: usize,
    /// Hosting provider of the preferred remote (upstream, `origin`, first remote).
    #[ts(optional = nullable)]
    pub hosting_provider: Option<crate::pr::PullRequestProvider>,
    pub has_local_changes: bool,
    /// A merge, rebase, cherry-pick, revert or bisect that stopped and waits for the user.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub operation_in_progress: Option<GitOperationKind>,
}

/// An unfinished multi-step Git operation (see [`crate::GitRepo::operation_in_progress`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum GitOperationKind {
    Merge,
    Rebase,
    CherryPick,
    Revert,
    Bisect,
}

/// Browser link into GitHub or GitLab, see [`crate::GitRepo::build_remote_web_url`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RemoteWebLink {
    /// Link to the repository, folder or file (with line anchor).
    pub url: String,
    /// `https://<host>/<owner>/<repo>`.
    pub repo_url: String,
    pub provider: crate::pr::PullRequestProvider,
    /// Name of the remote the link was built from.
    pub remote: String,
    /// Branch name or full commit hash used in the link.
    pub git_ref: String,
    pub ref_is_commit: bool,
    /// Branch of the checked out branch's upstream on that remote, if any.
    #[ts(optional = nullable)]
    pub upstream_branch: Option<String>,
}

fn default_true() -> bool {
    true
}
