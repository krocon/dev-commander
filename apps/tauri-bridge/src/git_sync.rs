//! Thin async Tauri IPC commands for push previews, stash options and previews, repository facts
//! and GitHub/GitLab web links (Prompt 033).

use std::path::PathBuf;

use dc_core::{DcError, DcErrorCode, DcResult};
use dc_git::{
    GitOperationKind, GitRepo, GitRepoContextSummary, PushPreview, RemoteWebLink,
    UpstreamResetResult,
};

use crate::require_trusted_workspace;

/// Default number of outgoing commits a push preview lists.
const DEFAULT_PUSH_PREVIEW_LIMIT: usize = 200;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("worker task failed: {err}"))
}

/// Pushes the working-tree changes onto the stash (`-u`, `--keep-index` on request).
#[tauri::command]
pub async fn git_stash_push(
    repo_path: String,
    message: Option<String>,
    include_untracked: Option<bool>,
    keep_index: Option<bool>,
) -> DcResult<()> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).stash_push_with_options(
            message.as_deref(),
            include_untracked.unwrap_or(false),
            keep_index.unwrap_or(false),
        )
    })
    .await
    .map_err(join_err)?
}

/// Patch of `stash@{index}` for the Unstash preview.
#[tauri::command]
pub async fn git_stash_show_patch(repo_path: String, index: usize) -> DcResult<String> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).stash_show_patch(index)
    })
    .await
    .map_err(join_err)?
}

/// What a push of the checked out branch would send.
#[tauri::command]
pub async fn git_push_preview(
    repo_path: String,
    remote: Option<String>,
    branch: Option<String>,
    limit: Option<usize>,
) -> DcResult<PushPreview> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).push_preview(
            remote.as_deref(),
            branch.as_deref(),
            limit.unwrap_or(DEFAULT_PUSH_PREVIEW_LIMIT),
        )
    })
    .await
    .map_err(join_err)?
}

/// Stash count, remotes, hosting provider and local changes for the `Git >` menu.
#[tauri::command]
pub async fn git_repo_context_summary(repo_path: String) -> DcResult<GitRepoContextSummary> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        let repo = GitRepo::new(root);
        let mut summary = repo.context_summary()?;
        if summary.is_git_repo
            && summary.remote_count > 0
            && summary.hosting_provider.is_none()
            && let Ok(accounts) = dc_git::list_accounts(&crate::trust_store_dir())
        {
            summary.hosting_provider =
                dc_git::detect_hosting_provider_from_accounts(&repo, &accounts);
        }
        Ok(summary)
    })
    .await
    .map_err(join_err)?
}

/// Browser link to the repository, a folder or a file on GitHub/GitLab.
#[tauri::command]
pub async fn git_build_remote_web_url(
    repo_path: String,
    rel_path: Option<String>,
    is_dir: bool,
    start_line: Option<usize>,
    end_line: Option<usize>,
    prefer_commit_sha: Option<bool>,
) -> DcResult<RemoteWebLink> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).build_remote_web_url(
            rel_path.as_deref(),
            is_dir,
            start_line,
            end_line,
            prefer_commit_sha.unwrap_or(false),
        )
    })
    .await
    .map_err(join_err)?
}

/// Aborts the merge, rebase, cherry-pick, revert or bisect Git stopped in.
#[tauri::command]
pub async fn git_abort_operation(repo_path: String) -> DcResult<Option<GitOperationKind>> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).abort_operation()
    })
    .await
    .map_err(join_err)?
}

/// Stashes open changes, then makes the branch equal to its remote branch (Design 043).
#[tauri::command]
pub async fn git_reset_to_upstream(
    repo_path: String,
    expected_head: String,
) -> DcResult<UpstreamResetResult> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).reset_to_upstream(&expected_head)
    })
    .await
    .map_err(join_err)?
}
