//! Thin async Tauri IPC commands for complete Git workflows, PR/MR actions, real Gist creation,
//! and File-Compare / 3-way Merge persistence (`crates/dc-git`, `crates/dc-diff`).

use std::path::PathBuf;

use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_bytes};
use dc_diff::{
    ConflictResolution, DiffHunk, DirCompareOptions, DirDiffEntry, DirDiffFilter, MergeResult,
    apply_hunk_to_left, apply_hunk_to_right, apply_non_conflicting,
    compare_directories_with_options, resolve_conflict, sync_entry_left_to_right_with_options,
    sync_entry_right_to_left_with_options,
};
use dc_git::{
    ChangedFileEntry, ChangelistState, CreateGistRequest, CreateGistResult, FileAtRevisionResult,
    GitRepo, HunkPatchRequest, InteractiveRebaseResult, MergeBranchResult, PrMergeStrategy,
    PullRequestDetail, RebasePlanItem, ResetMode, RollbackResult, abort_rebase,
    approve_pull_request, assign_files_to_changelist, build_hunk_patch, checkout_pull_request,
    comment_pull_request, continue_rebase, create_changelist, delete_changelist,
    execute_create_gist, execute_interactive_rebase, get_pull_request_detail,
    get_pull_request_diff, load_changelist_state, merge_pull_request, parse_unified_diff_hunks,
    read_shelved_patch, revert_hunk_patch, save_changelist_state, shelve_changes, unshelve_patch,
    unstage_hunk_patch,
};
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;

use crate::commands::{BackendState, app_config_dir};
use crate::trust::{require_trusted_workspace, require_trusted_workspace_or_active};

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
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        crate::remote_routing::require_trusted_remote_conn(&conn).await?;
        return crate::remote_routing::remote_call_conn(
            &conn,
            "git.push",
            serde_json::json!({
                "remote": remote,
                "branch": branch,
                "setUpstream": set_upstream.unwrap_or(false),
                "forceWithLease": force_with_lease.unwrap_or(false),
            }),
        )
        .await;
    }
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
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        crate::remote_routing::require_trusted_remote_conn(&conn).await?;
        return crate::remote_routing::remote_call_conn(
            &conn,
            "git.pull",
            serde_json::json!({
                "remote": remote,
                "branch": branch,
                "rebase": rebase.unwrap_or(false),
            }),
        )
        .await;
    }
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
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        crate::remote_routing::require_trusted_remote_conn(&conn).await?;
        return crate::remote_routing::remote_call_conn(
            &conn,
            "git.fetch",
            serde_json::json!({
                "remote": remote,
                "prune": prune.unwrap_or(true),
            }),
        )
        .await;
    }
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
pub async fn git_stage_paths(repo_path: String, paths: Vec<String>) -> DcResult<usize> {
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        crate::remote_routing::require_trusted_remote_conn(&conn).await?;
        let fallback = paths.len();
        let reply: serde_json::Value = crate::remote_routing::remote_call_conn(
            &conn,
            "git.stage",
            serde_json::json!({ "paths": paths }),
        )
        .await?;
        let count = reply.get("count").and_then(serde_json::Value::as_u64);
        return Ok(count.map_or(fallback, |c| usize::try_from(c).unwrap_or(fallback)));
    }
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).stage_paths(&paths)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_unstage_paths(repo_path: String, paths: Vec<String>) -> DcResult<()> {
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        crate::remote_routing::require_trusted_remote_conn(&conn).await?;
        let _: serde_json::Value = crate::remote_routing::remote_call_conn(
            &conn,
            "git.unstage",
            serde_json::json!({ "paths": paths }),
        )
        .await?;
        return Ok(());
    }
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).unstage_paths(&paths)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_rollback_paths(
    repo_path: String,
    paths: Vec<String>,
    delete_untracked: bool,
) -> DcResult<RollbackResult> {
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        crate::remote_routing::require_trusted_remote_conn(&conn).await?;
        return crate::remote_routing::remote_call_conn(
            &conn,
            "git.rollback_paths",
            serde_json::json!({ "paths": paths, "deleteUntracked": delete_untracked }),
        )
        .await;
    }
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).rollback_paths(&paths, delete_untracked)
    })
    .await
    .map_err(join_err)?
}

/// Reads one file as it is stored in `revision` without touching the working tree.
#[tauri::command]
pub async fn git_read_file_at_revision(
    repo_path: String,
    revision: String,
    file_path: String,
) -> DcResult<FileAtRevisionResult> {
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        crate::remote_routing::require_trusted_remote_conn(&conn).await?;
        return crate::remote_routing::remote_call_conn(
            &conn,
            "git.read_file_at_revision",
            serde_json::json!({ "revision": revision, "filePath": file_path }),
        )
        .await;
    }
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).read_file_at_revision(&revision, &file_path)
    })
    .await
    .map_err(join_err)?
}

/// Lists the files below `path` that differ between `rev` and the working tree.
#[tauri::command]
pub async fn git_diff_path_against_rev(
    repo_path: String,
    rev: String,
    path: Option<String>,
    include_untracked: Option<bool>,
) -> DcResult<Vec<ChangedFileEntry>> {
    let include_untracked = include_untracked.unwrap_or(false);
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        crate::remote_routing::require_trusted_remote_conn(&conn).await?;
        return crate::remote_routing::remote_call_conn(
            &conn,
            "git.diff_path_against_rev",
            serde_json::json!({
                "rev": rev,
                "path": path,
                "includeUntracked": include_untracked,
            }),
        )
        .await;
    }
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).diff_path_against_rev(&rev, path.as_deref(), include_untracked)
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
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        crate::remote_routing::require_trusted_remote_conn(&conn).await?;
        return crate::remote_routing::remote_call_conn(
            &conn,
            "git.diff_file",
            serde_json::json!({
                "filePath": file_path,
                "staged": cached.unwrap_or(false),
            }),
        )
        .await;
    }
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
    state: tauri::State<'_, BackendState>,
) -> DcResult<CreateGistResult> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    tokio::task::spawn_blocking(move || execute_create_gist(&request))
        .await
        .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// File-Compare & 3-Way Merge IPC
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn diff_apply_hunk_to_left(
    left: String,
    right: String,
    hunk: DiffHunk,
) -> DcResult<String> {
    tokio::task::spawn_blocking(move || Ok(apply_hunk_to_left(&left, &right, &hunk)))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn diff_apply_hunk_to_right(
    left: String,
    right: String,
    hunk: DiffHunk,
) -> DcResult<String> {
    tokio::task::spawn_blocking(move || Ok(apply_hunk_to_right(&left, &right, &hunk)))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn diff_resolve_conflict(
    mut result: MergeResult,
    chunk_id: usize,
    resolution: ConflictResolution,
) -> DcResult<MergeResult> {
    tokio::task::spawn_blocking(move || {
        let _ = resolve_conflict(&mut result, chunk_id, resolution);
        Ok(result)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn diff_apply_non_conflicting(result: MergeResult) -> DcResult<String> {
    tokio::task::spawn_blocking(move || Ok(apply_non_conflicting(&result)))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn diff_compare_directories_with_options(
    left_dir: String,
    right_dir: String,
    use_sha256: bool,
    filter: DirDiffFilter,
    options: Option<DirCompareOptions>,
) -> DcResult<Vec<DirDiffEntry>> {
    tokio::task::spawn_blocking(move || {
        compare_directories_with_options(
            &PathBuf::from(left_dir),
            &PathBuf::from(right_dir),
            use_sha256,
            filter,
            &options.unwrap_or_default(),
        )
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn diff_sync_entry_with_options(
    left_dir: String,
    right_dir: String,
    rel_path: String,
    left_to_right: bool,
    delete_stale: Option<bool>,
) -> DcResult<()> {
    tokio::task::spawn_blocking(move || {
        let left = PathBuf::from(left_dir);
        let right = PathBuf::from(right_dir);
        let target = if left_to_right { &right } else { &left };
        require_trusted_workspace(target)?;
        if left_to_right {
            sync_entry_left_to_right_with_options(
                &left,
                &right,
                &rel_path,
                delete_stale.unwrap_or(false),
            )
        } else {
            sync_entry_right_to_left_with_options(
                &left,
                &right,
                &rel_path,
                delete_stale.unwrap_or(false),
            )
        }
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn diff_save_text_file(path: String, content: String) -> DcResult<()> {
    tokio::task::spawn_blocking(move || {
        let target = PathBuf::from(path);
        require_trusted_workspace(&target)?;
        atomic_write_bytes(&target, content.as_bytes())
    })
    .await
    .map_err(join_err)?
}
