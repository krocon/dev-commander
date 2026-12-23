//! Core Git remote sync, history rewrite, tags, patches, and conflict-version Tauri commands.

use std::path::PathBuf;

use dc_core::DcResult;
use dc_git::{GitRepo, MergeBranchResult, ResetMode};
use serde::{Deserialize, Serialize};

use super::join_err;
use crate::require_trusted_workspace;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictThreeWayPayload {
    pub path: String,
    pub base: String,
    pub left: String,
    pub right: String,
}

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
        GitRepo::new(root).pull_choice(remote.as_deref(), branch.as_deref(), rebase)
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
