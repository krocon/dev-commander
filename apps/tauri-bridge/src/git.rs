//! Thin async Tauri IPC commands for complete Git workflows, PR/MR actions, real Gist creation,
//! and File-Compare / 3-way Merge persistence (`crates/dc-git`, `crates/dc-diff`).

use std::path::PathBuf;

use dc_core::{DcError, DcErrorCode, DcResult};
use dc_git::{
    BlameLine, BranchRef, CommitDetail, CommitFilter, CommitGraphRow, GitStatusSummary,
    GutterDiffHunk, PullRequestSummary, RemoteInfo, StashEntry, WorktreeInfo, list_pull_requests,
    stage_hunk_patch, suggest_conventional_scopes,
};
use dc_git::{
    ChangelistState, CreateGistRequest, CreateGistResult, GitRepo, HunkPatchRequest,
    InteractiveRebaseResult, MergeBranchResult, PrMergeStrategy, PullRequestDetail, RebasePlanItem,
    ResetMode, abort_rebase, approve_pull_request, assign_files_to_changelist, build_hunk_patch,
    checkout_pull_request, comment_pull_request, continue_rebase, create_changelist,
    delete_changelist, execute_create_gist, execute_interactive_rebase, get_pull_request_detail,
    get_pull_request_diff, load_changelist_state, merge_pull_request, parse_unified_diff_hunks,
    read_shelved_patch, revert_hunk_patch, save_changelist_state, shelve_changes, unshelve_patch,
    unstage_hunk_patch,
};
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;

use crate::{app_config_dir, require_trusted_workspace};

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("worker task failed: {err}"))
}

fn changelist_storage_dir(repo_path: &std::path::Path) -> PathBuf {
    let base = app_config_dir().join("git-changelists");
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in repo_path.to_string_lossy().as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    base.join(format!("repo-{hash:016x}"))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictThreeWayPayload {
    pub path: String,
    pub base: String,
    pub left: String,
    pub right: String,
}

// ---------------------------------------------------------------------------
// Core Git Workflows
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn git_push(
    repo_path: String,
    remote: Option<String>,
    branch: Option<String>,
    set_upstream: Option<bool>,
    force_with_lease: Option<bool>,
) -> DcResult<String> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).push(
            remote.as_deref(),
            branch.as_deref(),
            set_upstream.unwrap_or(false),
            force_with_lease.unwrap_or(false),
        )
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_pull(
    repo_path: String,
    remote: Option<String>,
    branch: Option<String>,
    rebase: Option<bool>,
) -> DcResult<String> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).pull(
            remote.as_deref(),
            branch.as_deref(),
            rebase.unwrap_or(false),
        )
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_fetch(
    repo_path: String,
    remote: Option<String>,
    prune: Option<bool>,
) -> DcResult<String> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).fetch(remote.as_deref(), prune.unwrap_or(true))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_clone(
    url: String,
    destination: String,
    on_progress: Channel<String>,
) -> DcResult<String> {
    tokio::task::spawn_blocking(move || {
        let dest = PathBuf::from(&destination);
        require_trusted_workspace(&dest)?;
        let repo = GitRepo::clone_repo(&url, &dest, |line| {
            let _ = on_progress.send(line.to_string());
        })?;
        Ok(repo.root().to_string_lossy().into_owned())
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_reset(repo_path: String, target: String, mode: ResetMode) -> DcResult<String> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).reset(&target, mode)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_rebase(repo_path: String, upstream: String) -> DcResult<MergeBranchResult> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).rebase(&upstream)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_cherry_pick(repo_path: String, commit: String) -> DcResult<MergeBranchResult> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).cherry_pick(&commit)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_revert_commit(repo_path: String, commit: String) -> DcResult<MergeBranchResult> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).revert_commit(&commit)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_create_tag(
    repo_path: String,
    name: String,
    target: Option<String>,
    message: Option<String>,
) -> DcResult<()> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).create_tag(&name, target.as_deref(), message.as_deref())
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_delete_tag(repo_path: String, name: String) -> DcResult<()> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).delete_tag(&name)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_add_remote(repo_path: String, name: String, url: String) -> DcResult<()> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).add_remote(&name, &url)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_remove_remote(repo_path: String, name: String) -> DcResult<()> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).remove_remote(&name)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_rollback_file(repo_path: String, file_path: String) -> DcResult<()> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).rollback_file(&file_path)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_apply_patch(
    repo_path: String,
    patch: String,
    check_only: Option<bool>,
) -> DcResult<String> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).apply_patch(&patch, check_only.unwrap_or(false))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_stash_apply(repo_path: String, index: usize) -> DcResult<()> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).stash_apply(index)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_stash_drop(repo_path: String, index: usize) -> DcResult<()> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).stash_drop(index)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_rename_branch(
    repo_path: String,
    old_name: String,
    new_name: String,
) -> DcResult<()> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).rename_branch(&old_name, &new_name)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_diff_file_unified(
    repo_path: String,
    file_path: String,
    cached: Option<bool>,
) -> DcResult<String> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).diff_file_unified(&file_path, cached.unwrap_or(false))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_conflict_versions(
    repo_path: String,
    file_path: String,
) -> DcResult<ConflictThreeWayPayload> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        let repo = GitRepo::new(root);
        let base = repo
            .file_content_at_revision(":1", &file_path)
            .unwrap_or_default();
        let left = repo
            .file_content_at_revision(":2", &file_path)
            .unwrap_or_default();
        let right = repo
            .file_content_at_revision(":3", &file_path)
            .unwrap_or_default();
        Ok(ConflictThreeWayPayload {
            path: file_path,
            base,
            left,
            right,
        })
    })
    .await
    .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// Advanced Git: Hunks, Changelists, Shelf & Interactive Rebase
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn git_parse_diff_hunks(unified_diff: String) -> DcResult<Vec<HunkPatchRequest>> {
    tokio::task::spawn_blocking(move || Ok(parse_unified_diff_hunks(&unified_diff)))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn git_build_hunk_patch(request: HunkPatchRequest) -> DcResult<String> {
    tokio::task::spawn_blocking(move || build_hunk_patch(&request))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn git_unstage_hunk_patch(repo_path: String, patch: String) -> DcResult<()> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        unstage_hunk_patch(&root, &patch)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_revert_hunk_patch(repo_path: String, patch: String) -> DcResult<()> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        revert_hunk_patch(&root, &patch)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_load_changelists(repo_path: String) -> DcResult<ChangelistState> {
    tokio::task::spawn_blocking(move || {
        let dir = changelist_storage_dir(&PathBuf::from(repo_path));
        load_changelist_state(&dir)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_create_changelist(
    repo_path: String,
    name: String,
    comment: Option<String>,
) -> DcResult<ChangelistState> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        let dir = changelist_storage_dir(&root);
        let mut state = load_changelist_state(&dir)?;
        let _ = create_changelist(&mut state, &name, comment.as_deref().unwrap_or(""))?;
        save_changelist_state(&dir, &state)?;
        Ok(state)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_delete_changelist(
    repo_path: String,
    changelist_id: String,
) -> DcResult<ChangelistState> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        let dir = changelist_storage_dir(&root);
        let mut state = load_changelist_state(&dir)?;
        delete_changelist(&mut state, &changelist_id)?;
        save_changelist_state(&dir, &state)?;
        Ok(state)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_assign_changelist_files(
    repo_path: String,
    changelist_id: String,
    files: Vec<String>,
) -> DcResult<ChangelistState> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        let dir = changelist_storage_dir(&root);
        let mut state = load_changelist_state(&dir)?;
        assign_files_to_changelist(&mut state, &changelist_id, &files)?;
        save_changelist_state(&dir, &state)?;
        Ok(state)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_shelve_changes(
    repo_path: String,
    name: String,
    files: Vec<String>,
    revert_after_shelve: Option<bool>,
) -> DcResult<ChangelistState> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(&repo_path);
        require_trusted_workspace(&root)?;
        let dir = changelist_storage_dir(&root);
        let _ = shelve_changes(
            &root,
            &dir,
            &name,
            &files,
            revert_after_shelve.unwrap_or(true),
        )?;
        load_changelist_state(&dir)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_unshelve_patch(
    repo_path: String,
    shelf_id: String,
    selected_files: Option<Vec<String>>,
    remove_after_unshelve: Option<bool>,
) -> DcResult<ChangelistState> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(&repo_path);
        require_trusted_workspace(&root)?;
        let dir = changelist_storage_dir(&root);
        unshelve_patch(
            &root,
            &dir,
            &shelf_id,
            selected_files.as_deref(),
            remove_after_unshelve.unwrap_or(true),
        )?;
        load_changelist_state(&dir)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_read_shelved_patch(repo_path: String, shelf_id: String) -> DcResult<String> {
    tokio::task::spawn_blocking(move || {
        let dir = changelist_storage_dir(&PathBuf::from(repo_path));
        read_shelved_patch(&dir, &shelf_id)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_execute_interactive_rebase(
    repo_path: String,
    base_commit: String,
    plan: Vec<RebasePlanItem>,
) -> DcResult<InteractiveRebaseResult> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        execute_interactive_rebase(&root, &base_commit, &plan)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_abort_rebase(repo_path: String) -> DcResult<()> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        abort_rebase(&root)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_continue_rebase(repo_path: String) -> DcResult<String> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        continue_rebase(&root)
    })
    .await
    .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// Pull Requests / Merge Requests & Real Gist
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn git_pr_detail(repo_path: String, number: u64) -> DcResult<Option<PullRequestDetail>> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        get_pull_request_detail(&root, number)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_pr_diff(repo_path: String, number: u64) -> DcResult<String> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        get_pull_request_diff(&root, number)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_pr_checkout(repo_path: String, number: u64) -> DcResult<String> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        checkout_pull_request(&root, number)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_pr_comment(repo_path: String, number: u64, body: String) -> DcResult<String> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        comment_pull_request(&root, number, &body)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_pr_approve(
    repo_path: String,
    number: u64,
    body: Option<String>,
) -> DcResult<String> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        approve_pull_request(&root, number, body.as_deref())
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_pr_merge(
    repo_path: String,
    number: u64,
    strategy: Option<PrMergeStrategy>,
) -> DcResult<String> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        merge_pull_request(&root, number, strategy.unwrap_or_default())
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_create_gist(
    request: CreateGistRequest,
    workspace_root: Option<String>,
) -> DcResult<CreateGistResult> {
    tokio::task::spawn_blocking(move || {
        let root = workspace_root
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_default();
        require_trusted_workspace(&root)?;
        execute_create_gist(&request)
    })
    .await
    .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// File-Compare & 3-Way Merge IPC
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitFileDiffPairDto {
    pub path: String,
    pub left_label: String,
    pub right_label: String,
    pub left_content: String,
    pub right_content: String,
}

#[tauri::command]
pub async fn git_status(repo_path: String) -> DcResult<GitStatusSummary> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).status()
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_log_graph(
    repo_path: String,
    filter: Option<CommitFilter>,
) -> DcResult<Vec<CommitGraphRow>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).log_commits(&filter.unwrap_or_default())
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_branches(repo_path: String) -> DcResult<Vec<BranchRef>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).list_branches_and_tags()
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_commit_detail(repo_path: String, hash: String) -> DcResult<CommitDetail> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).commit_detail(&hash)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_worktrees(repo_path: String) -> DcResult<Vec<WorktreeInfo>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).list_worktrees()
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_checkout_branch(repo_path: String, name: String) -> DcResult<()> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).checkout_branch(&name)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_create_branch(
    repo_path: String,
    name: String,
    start_point: Option<String>,
    checkout: Option<bool>,
) -> DcResult<()> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).create_branch(&name, start_point.as_deref(), checkout.unwrap_or(true))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_delete_branch(
    repo_path: String,
    name: String,
    force: Option<bool>,
) -> DcResult<()> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).delete_branch(&name, force.unwrap_or(false))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_merge_branch(repo_path: String, branch: String) -> DcResult<MergeBranchResult> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).merge_branch(&branch)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_stage_file(repo_path: String, file_path: String) -> DcResult<()> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).stage_file(&file_path)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_unstage_file(repo_path: String, file_path: String) -> DcResult<()> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).unstage_file(&file_path)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_commit(
    repo_path: String,
    message: String,
    amend: Option<bool>,
    sign: Option<bool>,
) -> DcResult<String> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).commit_with_options(
            &message,
            amend.unwrap_or(false),
            sign.unwrap_or(false),
        )
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_add_worktree(
    repo_path: String,
    worktree_path: String,
    branch: String,
    create_branch: bool,
) -> DcResult<WorktreeInfo> {
    let path = PathBuf::from(repo_path);
    let wt = PathBuf::from(worktree_path);
    tokio::task::spawn_blocking(move || {
        let wt_resolved = if wt.is_absolute() { wt } else { path.join(&wt) };
        require_trusted_workspace(&path)?;
        require_trusted_workspace(&wt_resolved)?;
        GitRepo::new(path).add_worktree(&wt_resolved, &branch, create_branch)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_remove_worktree(
    repo_path: String,
    worktree_path: String,
    force: Option<bool>,
) -> DcResult<()> {
    let path = PathBuf::from(repo_path);
    let wt = PathBuf::from(worktree_path);
    tokio::task::spawn_blocking(move || {
        let wt_resolved = if wt.is_absolute() { wt } else { path.join(&wt) };
        require_trusted_workspace(&path)?;
        require_trusted_workspace(&wt_resolved)?;
        GitRepo::new(path).remove_worktree(&wt_resolved, force.unwrap_or(false))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_stash_push(
    repo_path: String,
    message: Option<String>,
    include_untracked: Option<bool>,
) -> DcResult<()> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).stash_push(message.as_deref(), include_untracked.unwrap_or(false))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_stash_list(repo_path: String) -> DcResult<Vec<StashEntry>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).stash_list()
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_stash_pop(repo_path: String, index: usize) -> DcResult<()> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).stash_pop(index)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_create_patch(
    repo_path: String,
    commit_or_range: Option<String>,
) -> DcResult<String> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).create_patch(commit_or_range.as_deref())
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_blame_file(
    repo_path: String,
    file_path: String,
    revision: Option<String>,
) -> DcResult<Vec<BlameLine>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).blame_file(&file_path, revision.as_deref())
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_file_history(
    repo_path: String,
    file_path: String,
    limit: Option<usize>,
    branch: Option<String>,
    start_line: Option<usize>,
    end_line: Option<usize>,
) -> DcResult<Vec<CommitGraphRow>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).file_history_with_options(
            &file_path,
            branch.as_deref(),
            start_line,
            end_line,
            limit,
        )
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_gutter_diff_hunks(
    repo_path: String,
    file_path: String,
) -> DcResult<Vec<GutterDiffHunk>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).gutter_diff_hunks(&file_path)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_list_remotes(repo_path: String) -> DcResult<Vec<RemoteInfo>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).list_remotes()
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_file_diff_pair(
    repo_path: String,
    file_path: String,
    commit_hash: Option<String>,
    base_commit_hash: Option<String>,
    compare_with_local: Option<bool>,
) -> DcResult<GitFileDiffPairDto> {
    let root = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&root)?;
        let repo = GitRepo::new(&root);
        if let Some(hash) = commit_hash {
            let short: String = hash.chars().take(8).collect();
            if compare_with_local.unwrap_or(false) {
                let (left_content, right_content) =
                    repo.compare_file_revisions(&file_path, &hash, None)?;
                return Ok(GitFileDiffPairDto {
                    path: file_path.clone(),
                    left_label: format!("{short} {file_path}"),
                    right_label: format!("{file_path} (Current)"),
                    left_content,
                    right_content,
                });
            }
            if let Some(base) = base_commit_hash
                .as_deref()
                .map(str::trim)
                .filter(|b| !b.is_empty())
            {
                let base_short: String = base.chars().take(8).collect();
                let (left_content, right_content) =
                    repo.compare_file_revisions(&file_path, base, Some(&hash))?;
                return Ok(GitFileDiffPairDto {
                    path: file_path.clone(),
                    left_label: format!("{base_short} {file_path}"),
                    right_label: format!("{short} {file_path}"),
                    left_content,
                    right_content,
                });
            }
            let (left_content, right_content) =
                repo.compare_file_revisions(&file_path, &format!("{hash}^"), Some(&hash))?;
            Ok(GitFileDiffPairDto {
                path: file_path.clone(),
                left_label: format!("{short}^ {file_path}"),
                right_label: format!("{short} {file_path}"),
                left_content,
                right_content,
            })
        } else {
            let (left_content, right_content) =
                repo.compare_file_revisions(&file_path, "HEAD", None)?;
            Ok(GitFileDiffPairDto {
                path: file_path.clone(),
                left_label: format!("{file_path} (HEAD)"),
                right_label: format!("{file_path} (Working Tree)"),
                left_content,
                right_content,
            })
        }
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_stage_hunk_patch(repo_path: String, patch: String) -> DcResult<()> {
    let root = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&root)?;
        stage_hunk_patch(&root, &patch)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_suggest_conventional_scopes(changed_paths: Vec<String>) -> DcResult<Vec<String>> {
    Ok(suggest_conventional_scopes(&changed_paths))
}

#[tauri::command]
pub async fn git_list_pull_requests(repo_path: String) -> DcResult<Vec<PullRequestSummary>> {
    let root = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&root)?;
        list_pull_requests(&root)
    })
    .await
    .map_err(join_err)?
}

fn resolve_standalone_git_ai_provider_with_store(
    config_dir: &std::path::Path,
    provider_id: Option<&str>,
    workflow: dc_ai::AiWorkflow,
    store: &dyn dc_ai::SecretStore,
) -> DcResult<(dc_ai::ApiProviderConfig, Option<String>)> {
    let providers = dc_ai::load_api_providers(config_dir)?;
    let chosen = if let Some(pid) = provider_id.map(str::trim).filter(|s| !s.is_empty()) {
        providers
            .iter()
            .find(|p| p.id == pid)
            .cloned()
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Configured AI provider not found: {pid}"),
                )
            })?
    } else {
        providers
            .iter()
            .find(|p| {
                p.enabled
                    && p.kind.supports_workflow(workflow)
                    && p.kind.capabilities().supports_http_chat
                    && p.kind != dc_ai::AiProviderKind::LocalOpenAi
                    && dc_ai::resolve_provider_api_key_with_store(p, store).is_some()
            })
            .or_else(|| {
                providers.iter().find(|p| {
                    p.enabled
                        && p.kind.supports_workflow(workflow)
                        && p.kind == dc_ai::AiProviderKind::LocalOpenAi
                })
            })
            .cloned()
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::PermissionDenied,
                    "No configured AI provider available. Configure an AI provider in Settings.",
                )
            })?
    };

    chosen.validate()?;
    if !chosen.kind.supports_workflow(workflow) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "Provider {} ({:?}) does not support workflow {:?}",
                chosen.label, chosen.kind, workflow
            ),
        ));
    }
    if chosen.kind.capabilities().is_cli {
        return Ok((chosen, None));
    }
    let key = dc_ai::resolve_provider_api_key_with_store(&chosen, store).map(|(k, _)| k);
    if chosen.kind != dc_ai::AiProviderKind::LocalOpenAi && key.is_none() {
        let env_hint = chosen.api_key_env_var.as_deref().unwrap_or("API_KEY");
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "No API key found for {} ({}). Save a key in OS Keychain or set {}.",
                chosen.label, chosen.model, env_hint
            ),
        ));
    }
    Ok((chosen, key))
}

fn resolve_standalone_git_ai_provider(
    config_dir: &std::path::Path,
    provider_id: Option<&str>,
    workflow: dc_ai::AiWorkflow,
) -> DcResult<(dc_ai::ApiProviderConfig, Option<String>)> {
    let store = dc_ai::OsKeyringStore;
    resolve_standalone_git_ai_provider_with_store(config_dir, provider_id, workflow, &store)
}

#[tauri::command]
pub async fn ai_git_generate_commit_message(
    repo_path: String,
    provider_id: Option<String>,
    model: Option<String>,
) -> DcResult<dc_ai::GitCommitMessageResult> {
    let root = PathBuf::from(&repo_path);
    let cfg_dir = app_config_dir();
    let (provider_cfg, api_key) = tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&root)?;
        resolve_standalone_git_ai_provider(
            &cfg_dir,
            provider_id.as_deref(),
            dc_ai::AiWorkflow::GitWorkflow,
        )
    })
    .await
    .map_err(join_err)??;
    let transport = dc_ai::AiHttpTransport::default();
    let cancel = dc_ai::CancellationHandle::new();
    dc_ai::generate_commit_message_live(
        std::path::Path::new(&repo_path),
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        dc_ai::DEFAULT_GIT_DIFF_MAX_TOKENS,
        &transport,
        &cancel,
    )
    .await
}

#[tauri::command]
pub async fn ai_git_generate_pr_description(
    repo_path: String,
    base_branch: String,
    head_branch: Option<String>,
    provider_id: Option<String>,
    model: Option<String>,
) -> DcResult<dc_ai::GitPrDescriptionResult> {
    let root = PathBuf::from(&repo_path);
    let cfg_dir = app_config_dir();
    let (provider_cfg, api_key) = tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&root)?;
        resolve_standalone_git_ai_provider(
            &cfg_dir,
            provider_id.as_deref(),
            dc_ai::AiWorkflow::GitWorkflow,
        )
    })
    .await
    .map_err(join_err)??;
    let transport = dc_ai::AiHttpTransport::default();
    let cancel = dc_ai::CancellationHandle::new();
    dc_ai::generate_pr_description_live(
        std::path::Path::new(&repo_path),
        &base_branch,
        head_branch.as_deref(),
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        dc_ai::DEFAULT_GIT_DIFF_MAX_TOKENS,
        &transport,
        &cancel,
    )
    .await
}

#[tauri::command]
pub async fn ai_git_explain_changes(
    repo_path: String,
    commit_or_range: String,
    provider_id: Option<String>,
    model: Option<String>,
) -> DcResult<dc_ai::GitExplainChangesResult> {
    let root = PathBuf::from(&repo_path);
    let cfg_dir = app_config_dir();
    let (provider_cfg, api_key) = tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&root)?;
        resolve_standalone_git_ai_provider(
            &cfg_dir,
            provider_id.as_deref(),
            dc_ai::AiWorkflow::GitWorkflow,
        )
    })
    .await
    .map_err(join_err)??;
    let transport = dc_ai::AiHttpTransport::default();
    let cancel = dc_ai::CancellationHandle::new();
    dc_ai::explain_git_changes_live(
        std::path::Path::new(&repo_path),
        &commit_or_range,
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        dc_ai::DEFAULT_GIT_DIFF_MAX_TOKENS,
        &transport,
        &cancel,
    )
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn ai_git_suggest_merge_resolution(
    repo_path: Option<String>,
    file_path: String,
    base_content: String,
    left_content: String,
    right_content: String,
    provider_id: Option<String>,
    model: Option<String>,
) -> DcResult<dc_ai::GitMergeSuggestionResult> {
    let root_str = repo_path.clone().unwrap_or_default();
    let cfg_dir = app_config_dir();
    let (provider_cfg, api_key) = tokio::task::spawn_blocking(move || {
        // Fail closed: empty or missing repo_path must be rejected when workspace trust is required.
        require_trusted_workspace(&PathBuf::from(&root_str))?;
        resolve_standalone_git_ai_provider(
            &cfg_dir,
            provider_id.as_deref(),
            dc_ai::AiWorkflow::GitWorkflow,
        )
    })
    .await
    .map_err(join_err)??;
    let transport = dc_ai::AiHttpTransport::default();
    let cancel = dc_ai::CancellationHandle::new();
    dc_ai::suggest_merge_conflict_resolution_live(
        repo_path.as_deref().map(std::path::Path::new),
        &file_path,
        &base_content,
        &left_content,
        &right_content,
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        &transport,
        &cancel,
    )
    .await
}

#[tauri::command]
pub async fn ai_git_review_branch_diff(
    repo_path: String,
    base_branch: String,
    head_branch: Option<String>,
    provider_id: Option<String>,
    model: Option<String>,
) -> DcResult<dc_ai::GitBranchReviewResult> {
    let root = PathBuf::from(&repo_path);
    let cfg_dir = app_config_dir();
    let (provider_cfg, api_key, user_rules) = tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&root)?;
        let (cfg, key) = resolve_standalone_git_ai_provider(
            &cfg_dir,
            provider_id.as_deref(),
            dc_ai::AiWorkflow::CodeReview,
        )?;
        let rules = dc_ai::load_user_rules(&cfg_dir).unwrap_or_default();
        Ok::<_, DcError>((cfg, key, rules))
    })
    .await
    .map_err(join_err)??;
    let transport = dc_ai::AiHttpTransport::default();
    let cancel = dc_ai::CancellationHandle::new();
    dc_ai::review_git_branch_diff_live(
        std::path::Path::new(&repo_path),
        &base_branch,
        head_branch.as_deref(),
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        &user_rules,
        dc_ai::DEFAULT_GIT_DIFF_MAX_TOKENS,
        &transport,
        &cancel,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TestTrustDirGuard;
    use tempfile::TempDir;

    #[tokio::test]
    async fn merge_resolution_fails_closed_when_repo_path_is_none_or_empty() {
        let trust_dir = TempDir::new().expect("temp trust dir");
        let _guard = TestTrustDirGuard::new(trust_dir.path());

        let err_none = ai_git_suggest_merge_resolution(
            None,
            "src/conflict.ts".to_string(),
            "base".to_string(),
            "left".to_string(),
            "right".to_string(),
            None,
            None,
        )
        .await
        .expect_err("repo_path: None must fail closed with PermissionDenied");
        assert_eq!(err_none.code, DcErrorCode::PermissionDenied);

        let err_empty = ai_git_suggest_merge_resolution(
            Some("   ".to_string()),
            "src/conflict.ts".to_string(),
            "base".to_string(),
            "left".to_string(),
            "right".to_string(),
            None,
            None,
        )
        .await
        .expect_err("empty repo_path must fail closed with PermissionDenied");
        assert_eq!(err_empty.code, DcErrorCode::PermissionDenied);
    }

    #[test]
    fn standalone_provider_resolution_validates_explicit_provider_id_and_credentials() {
        let cfg_dir = TempDir::new().expect("temp cfg dir");
        let store = dc_ai::InMemorySecretStore::new();

        // Unknown explicit provider_id -> NotFound
        let missing = resolve_standalone_git_ai_provider_with_store(
            cfg_dir.path(),
            Some("does-not-exist"),
            dc_ai::AiWorkflow::GitWorkflow,
            &store,
        )
        .expect_err("unknown provider_id must fail");
        assert_eq!(missing.code, DcErrorCode::NotFound);

        // Explicit cloud provider without API key -> PermissionDenied (never skips key check!)
        let providers = vec![dc_ai::ApiProviderConfig {
            id: "cloud-no-key".to_string(),
            kind: dc_ai::AiProviderKind::OpenAi,
            label: "OpenAI Missing Key".to_string(),
            model: "gpt-4.1-mini".to_string(),
            base_url: "https://api.openai.com/v1".to_string(),
            api_key_env_var: Some("DC_BRIDGE_TEST_UNSET_KEY_999".to_string()),
            enabled: true,
        }];
        dc_ai::save_api_providers(cfg_dir.path(), &providers).expect("save providers");

        let no_key = resolve_standalone_git_ai_provider_with_store(
            cfg_dir.path(),
            Some("cloud-no-key"),
            dc_ai::AiWorkflow::GitWorkflow,
            &store,
        )
        .expect_err("explicit cloud provider without key must fail");
        assert_eq!(no_key.code, DcErrorCode::PermissionDenied);

        // Explicit provider with invalid base_url (e.g. non-HTTP scheme) -> InvalidInput via validate()
        let bad_json = serde_json::json!([
            {
                "id": "bad-url",
                "kind": "openAi",
                "label": "Bad URL",
                "model": "gpt-4.1-mini",
                "baseUrl": "file:///etc/passwd",
                "apiKeyEnvVar": "DC_BRIDGE_TEST_UNSET_KEY_999",
                "enabled": true
            }
        ]);
        std::fs::write(
            cfg_dir.path().join("ai_providers.json"),
            serde_json::to_string_pretty(&bad_json).expect("json"),
        )
        .expect("write bad providers");

        let invalid = resolve_standalone_git_ai_provider_with_store(
            cfg_dir.path(),
            Some("bad-url"),
            dc_ai::AiWorkflow::GitWorkflow,
            &store,
        )
        .expect_err("explicit provider with invalid URL must fail validate()");
        assert_eq!(invalid.code, DcErrorCode::InvalidInput);
    }
}
