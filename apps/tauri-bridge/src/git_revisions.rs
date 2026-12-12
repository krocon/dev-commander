//! Thin async Tauri IPC commands that read other Git revisions (file content, path diff).

use std::path::PathBuf;

use dc_core::{DcError, DcErrorCode, DcResult};
use dc_git::{ChangedFileEntry, FileAtRevisionResult, GitRepo};

use crate::require_trusted_workspace;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("worker task failed: {err}"))
}

/// Reads one file as it is stored in `revision` without touching the working tree.
#[tauri::command]
pub async fn git_read_file_at_revision(
    repo_path: String,
    revision: String,
    file_path: String,
) -> DcResult<FileAtRevisionResult> {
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
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).diff_path_against_rev(
            &rev,
            path.as_deref(),
            include_untracked.unwrap_or(false),
        )
    })
    .await
    .map_err(join_err)?
}
