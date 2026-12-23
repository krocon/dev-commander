//! Pull Request / Merge Request and Gist Tauri IPC commands.

use std::path::PathBuf;

use dc_core::DcResult;
use dc_git::{
    CreateGistRequest, CreateGistResult, PrMergeStrategy, PullRequestDetail, PullRequestSummary,
    approve_pull_request, checkout_pull_request, comment_pull_request, execute_create_gist,
    get_pull_request_detail, get_pull_request_diff, list_pull_requests, merge_pull_request,
};

use super::join_err;
use crate::require_trusted_workspace;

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
