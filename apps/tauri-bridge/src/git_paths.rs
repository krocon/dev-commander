//! Thin async Tauri IPC commands for multi-path Git operations (files, directories, `.`).

use std::path::PathBuf;

use dc_core::{DcError, DcErrorCode, DcResult};
use dc_git::{GitRepo, RollbackResult};

use crate::require_trusted_workspace;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("worker task failed: {err}"))
}

#[tauri::command]
pub async fn git_stage_paths(repo_path: String, paths: Vec<String>) -> DcResult<usize> {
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
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).rollback_paths(&paths, delete_untracked)
    })
    .await
    .map_err(join_err)?
}
