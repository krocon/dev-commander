//! Remote RPC handlers for the Prompt 033 Git context menu: `git.push_preview`,
//! `git.repo_context_summary` and `git.build_remote_web_url` (all require a trusted workspace).

use crate::state::RemoteServerState;
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_git::GitRepo;
use serde_json::Value;
use std::sync::Arc;

/// Default number of outgoing commits a push preview lists.
const DEFAULT_PUSH_PREVIEW_LIMIT: usize = 200;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(
        DcErrorCode::Internal,
        format!("Remote worker task failed: {err}"),
    )
}

fn to_value<T: serde::Serialize>(value: T) -> DcResult<Value> {
    serde_json::to_value(value).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

fn opt_str(params: &Value, key: &str) -> Option<String> {
    params.get(key).and_then(Value::as_str).map(String::from)
}

fn opt_usize(params: &Value, key: &str) -> Option<usize> {
    params
        .get(key)
        .and_then(Value::as_u64)
        .and_then(|v| usize::try_from(v).ok())
}

pub async fn dispatch_git_sync(
    state: &Arc<RemoteServerState>,
    method: &str,
    params: Value,
) -> DcResult<Option<Value>> {
    match method {
        "git.push_preview" => Ok(Some(handle_push_preview(state, params).await?)),
        "git.repo_context_summary" => Ok(Some(handle_context_summary(state).await?)),
        "git.build_remote_web_url" => Ok(Some(handle_web_url(state, params).await?)),
        "git.abort_operation" => Ok(Some(handle_abort(state).await?)),
        _ => Ok(None),
    }
}

async fn handle_push_preview(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("git.push_preview")?;
    let remote = opt_str(&params, "remote");
    let branch = opt_str(&params, "branch");
    let limit = opt_usize(&params, "limit").unwrap_or(DEFAULT_PUSH_PREVIEW_LIMIT);
    let root = state.workspace_root();
    let preview = tokio::task::spawn_blocking(move || {
        GitRepo::new(root).push_preview(remote.as_deref(), branch.as_deref(), limit)
    })
    .await
    .map_err(join_err)??;
    to_value(preview)
}

async fn handle_context_summary(state: &Arc<RemoteServerState>) -> DcResult<Value> {
    state.require_trusted("git.repo_context_summary")?;
    let root = state.workspace_root();
    let summary = tokio::task::spawn_blocking(move || GitRepo::new(root).context_summary())
        .await
        .map_err(join_err)??;
    to_value(summary)
}

async fn handle_web_url(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("git.build_remote_web_url")?;
    let rel_path = opt_str(&params, "relPath");
    let is_dir = params
        .get("isDir")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let start_line = opt_usize(&params, "startLine");
    let end_line = opt_usize(&params, "endLine");
    let prefer_commit_sha = params
        .get("preferCommitSha")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let root = state.workspace_root();
    let link = tokio::task::spawn_blocking(move || {
        GitRepo::new(root).build_remote_web_url(
            rel_path.as_deref(),
            is_dir,
            start_line,
            end_line,
            prefer_commit_sha,
        )
    })
    .await
    .map_err(join_err)??;
    to_value(link)
}

async fn handle_abort(state: &Arc<RemoteServerState>) -> DcResult<Value> {
    state.require_trusted("git.abort_operation")?;
    let root = state.workspace_root();
    let kind = tokio::task::spawn_blocking(move || GitRepo::new(root).abort_operation())
        .await
        .map_err(join_err)??;
    to_value(kind)
}
