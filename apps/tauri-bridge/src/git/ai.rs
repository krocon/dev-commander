//! AI-assisted Git workflow Tauri IPC commands for the standalone Git-Browser app.

use std::path::{Path, PathBuf};

use dc_core::DcResult;

use super::join_err;
use crate::{app_config_dir, require_trusted_workspace};

pub(super) fn resolve_standalone_git_ai_provider_with_store_and_auth(
    config_dir: &Path,
    provider_id: Option<&str>,
    workflow: dc_ai::AiWorkflow,
    store: &dyn dc_ai::SecretStore,
    claude_auth: Option<&dc_ai::CliAuthStatus>,
) -> DcResult<(dc_ai::ApiProviderConfig, Option<String>)> {
    dc_ai::resolve_provider_for_workflow(config_dir, provider_id, workflow, store, claude_auth)
}

#[cfg(test)]
pub(super) fn resolve_standalone_git_ai_provider_with_store(
    config_dir: &Path,
    provider_id: Option<&str>,
    workflow: dc_ai::AiWorkflow,
    store: &dyn dc_ai::SecretStore,
) -> DcResult<(dc_ai::ApiProviderConfig, Option<String>)> {
    resolve_standalone_git_ai_provider_with_store_and_auth(
        config_dir,
        provider_id,
        workflow,
        store,
        None,
    )
}

async fn resolve_standalone_git_ai_for_command(
    provider_id: Option<String>,
    workflow: dc_ai::AiWorkflow,
) -> DcResult<(dc_ai::ApiProviderConfig, Option<String>)> {
    let has_explicit = provider_id
        .as_deref()
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    let claude_auth =
        if !has_explicit && dc_ai::AiProviderKind::ClaudeCodeCli.supports_workflow(workflow) {
            Some(dc_ai::check_claude_auth_status().await)
        } else {
            None
        };
    let cfg_dir = app_config_dir();
    tokio::task::spawn_blocking(move || {
        let store = dc_ai::OsKeyringStore;
        resolve_standalone_git_ai_provider_with_store_and_auth(
            &cfg_dir,
            provider_id.as_deref(),
            workflow,
            &store,
            claude_auth.as_ref(),
        )
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn ai_git_generate_commit_message(
    repo_path: String,
    provider_id: Option<String>,
    model: Option<String>,
) -> DcResult<dc_ai::GitCommitMessageResult> {
    let root = PathBuf::from(&repo_path);
    tokio::task::spawn_blocking(move || require_trusted_workspace(&root))
        .await
        .map_err(join_err)??;
    let (provider_cfg, api_key) =
        resolve_standalone_git_ai_for_command(provider_id, dc_ai::AiWorkflow::GitWorkflow).await?;
    let transport = dc_ai::AiHttpTransport::default();
    let cancel = dc_ai::CancellationHandle::new();
    dc_ai::generate_commit_message_live(
        Path::new(&repo_path),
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
    tokio::task::spawn_blocking(move || require_trusted_workspace(&root))
        .await
        .map_err(join_err)??;
    let (provider_cfg, api_key) =
        resolve_standalone_git_ai_for_command(provider_id, dc_ai::AiWorkflow::GitWorkflow).await?;
    let transport = dc_ai::AiHttpTransport::default();
    let cancel = dc_ai::CancellationHandle::new();
    dc_ai::generate_pr_description_live(
        Path::new(&repo_path),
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
    tokio::task::spawn_blocking(move || require_trusted_workspace(&root))
        .await
        .map_err(join_err)??;
    let (provider_cfg, api_key) =
        resolve_standalone_git_ai_for_command(provider_id, dc_ai::AiWorkflow::GitWorkflow).await?;
    let transport = dc_ai::AiHttpTransport::default();
    let cancel = dc_ai::CancellationHandle::new();
    dc_ai::explain_git_changes_live(
        Path::new(&repo_path),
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
    // Fail closed: empty or missing repo_path must be rejected when workspace trust is required.
    let root = PathBuf::from(repo_path.as_deref().unwrap_or(""));
    tokio::task::spawn_blocking(move || require_trusted_workspace(&root))
        .await
        .map_err(join_err)??;
    let (provider_cfg, api_key) =
        resolve_standalone_git_ai_for_command(provider_id, dc_ai::AiWorkflow::GitWorkflow).await?;
    let transport = dc_ai::AiHttpTransport::default();
    let cancel = dc_ai::CancellationHandle::new();
    dc_ai::suggest_merge_conflict_resolution_live(
        repo_path.as_deref().map(Path::new),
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
    tokio::task::spawn_blocking(move || require_trusted_workspace(&root))
        .await
        .map_err(join_err)??;
    let (provider_cfg, api_key) =
        resolve_standalone_git_ai_for_command(provider_id, dc_ai::AiWorkflow::CodeReview).await?;
    let cfg_dir = app_config_dir();
    let user_rules = tokio::task::spawn_blocking(move || dc_ai::load_user_rules(&cfg_dir))
        .await
        .map_err(join_err)?
        .unwrap_or_default();
    let transport = dc_ai::AiHttpTransport::default();
    let cancel = dc_ai::CancellationHandle::new();
    dc_ai::review_git_branch_diff_live(
        Path::new(&repo_path),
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
