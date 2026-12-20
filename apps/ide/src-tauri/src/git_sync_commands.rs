//! Thin async Tauri IPC commands for the Prompt 033 Git context menu: push preview, stash patch
//! preview, repository facts and GitHub/GitLab web links (`crates/dc-git`).

use std::path::PathBuf;

use dc_core::{DcError, DcErrorCode, DcResult};
use dc_git::{GitOperationKind, GitRepo, GitRepoContextSummary, PushPreview, RemoteWebLink};

use crate::trust::require_trusted_workspace;

/// Default number of outgoing commits a push preview lists.
const DEFAULT_PUSH_PREVIEW_LIMIT: usize = 200;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("worker task failed: {err}"))
}

/// What a push of the checked out branch would send (remote, target branch, outgoing commits).
#[tauri::command]
pub async fn git_push_preview(
    repo_path: String,
    remote: Option<String>,
    branch: Option<String>,
    limit: Option<usize>,
) -> DcResult<PushPreview> {
    let limit = limit.unwrap_or(DEFAULT_PUSH_PREVIEW_LIMIT);
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        crate::remote_routing::require_trusted_remote_conn(&conn).await?;
        return crate::remote_routing::remote_call_conn(
            &conn,
            "git.push_preview",
            serde_json::json!({ "remote": remote, "branch": branch, "limit": limit }),
        )
        .await;
    }
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).push_preview(remote.as_deref(), branch.as_deref(), limit)
    })
    .await
    .map_err(join_err)?
}

/// Stash count, remotes, hosting provider and local changes for the `Git >` context menu.
#[tauri::command]
pub async fn git_repo_context_summary(repo_path: String) -> DcResult<GitRepoContextSummary> {
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        crate::remote_routing::require_trusted_remote_conn(&conn).await?;
        return crate::remote_routing::remote_call_conn(
            &conn,
            "git.repo_context_summary",
            serde_json::json!({}),
        )
        .await;
    }
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        let repo = GitRepo::new(root);
        let mut summary = repo.context_summary()?;
        if summary.is_git_repo
            && summary.remote_count > 0
            && summary.hosting_provider.is_none()
            && let Ok(accounts) = dc_git::list_accounts(&crate::trust::trust_store_dir())
        {
            summary.hosting_provider =
                dc_git::detect_hosting_provider_from_accounts(&repo, &accounts);
        }
        Ok(summary)
    })
    .await
    .map_err(join_err)?
}

/// Browser link to the repository, a folder or a file (with lines) on GitHub/GitLab.
#[tauri::command]
pub async fn git_build_remote_web_url(
    repo_path: String,
    rel_path: Option<String>,
    is_dir: bool,
    start_line: Option<usize>,
    end_line: Option<usize>,
    prefer_commit_sha: Option<bool>,
) -> DcResult<RemoteWebLink> {
    let prefer_commit_sha = prefer_commit_sha.unwrap_or(false);
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        crate::remote_routing::require_trusted_remote_conn(&conn).await?;
        return crate::remote_routing::remote_call_conn(
            &conn,
            "git.build_remote_web_url",
            serde_json::json!({
                "relPath": rel_path,
                "isDir": is_dir,
                "startLine": start_line,
                "endLine": end_line,
                "preferCommitSha": prefer_commit_sha,
            }),
        )
        .await;
    }
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).build_remote_web_url(
            rel_path.as_deref(),
            is_dir,
            start_line,
            end_line,
            prefer_commit_sha,
        )
    })
    .await
    .map_err(join_err)?
}

/// Patch of `stash@{index}` for the Unstash preview (local only, like the other stash commands).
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

/// Aborts the merge, rebase, cherry-pick, revert or bisect Git stopped in.
#[tauri::command]
pub async fn git_abort_operation(repo_path: String) -> DcResult<Option<GitOperationKind>> {
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        crate::remote_routing::require_trusted_remote_conn(&conn).await?;
        return crate::remote_routing::remote_call_conn(
            &conn,
            "git.abort_operation",
            serde_json::json!({}),
        )
        .await;
    }
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        GitRepo::new(root).abort_operation()
    })
    .await
    .map_err(join_err)?
}
