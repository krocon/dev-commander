use super::{ai_join_err, resolve_provider_and_key, resolve_provider_for_command};
use crate::commands::{BackendState, app_config_dir};
use crate::trust::require_trusted_workspace_or_active;
use dc_ai::{
    AiIgnoreRules, AiProviderKind, AiWorkflow, ApiProviderConfig, CancellationHandle,
    DEFAULT_GIT_DIFF_MAX_TOKENS, GitBranchReviewResult, GitCommitMessageResult,
    GitExplainChangesResult, GitMergeSuggestionResult, GitPrDescriptionResult,
    InlineCompletionMode, InlineCompletionRecentEdit, InlineCompletionRequest,
    InlineCompletionResponse, InlineCompletionStatusDto, LocalFimModelInfo, NextEditHistoryEntry,
    NextEditMode, NextEditRequest, NextEditResponse, TerminalErrorFixResult,
    collect_index_signatures_for_completion, detect_local_fim_models,
    evaluate_inline_completion_status, explain_and_fix_terminal_output_live,
    explain_git_changes_live, extract_imports_from_source, generate_commit_message_live,
    generate_pr_description_live, load_api_providers, resolve_provider_api_key_with_store,
    review_git_branch_diff_live, suggest_merge_conflict_resolution_live,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub async fn ai_inline_completion(
    mut request: InlineCompletionRequest,
    state: State<'_, BackendState>,
) -> DcResult<InlineCompletionResponse> {
    require_trusted_workspace_or_active(request.workspace_root.as_deref(), &state)?;
    let dir = app_config_dir();

    // Enrich extended context (imports, dc-index symbol signatures, recent buffer edits) in spawn_blocking.
    let editors = Arc::clone(&state.editors);
    let ws_for_ctx = request.workspace_root.clone();
    let dir_for_ctx = dir.clone();
    let file_for_ctx = request.file_path.clone();
    let lang_for_ctx = request.language.clone();
    let buf_for_ctx = request.buffer_id.clone();
    let prefix_tail: String = request
        .prefix
        .chars()
        .rev()
        .take(320)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let need_imports = request.imports.is_empty();
    let need_sigs = request.index_signatures.is_empty();
    let need_recent = request.recent_edits.is_empty();
    let existing_imports = request.imports.clone();

    if need_imports || need_sigs || need_recent {
        let enriched = tokio::task::spawn_blocking(move || {
            let mut imports = existing_imports;
            let mut recent_edits = Vec::new();
            if need_imports
                && let Some(handle) = editors.get(&buf_for_ctx)
                && let Ok(session) = handle.lock()
            {
                let doc_head = session
                    .document()
                    .slice_chars(0, session.document().len_chars().min(4_000));
                imports = extract_imports_from_source(&doc_head, &lang_for_ctx);
            }
            if need_recent {
                for (_, handle) in editors.snapshot_handles() {
                    let Ok(sess) = handle.lock() else {
                        continue;
                    };
                    let p = sess
                        .document()
                        .path()
                        .map(|path| path.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    if p.is_empty() {
                        continue;
                    }
                    for entry in sess.recent_edits(2) {
                        let snippet = if !entry.new_text.trim().is_empty() {
                            entry.new_text
                        } else {
                            entry.old_text
                        };
                        if !snippet.trim().is_empty() {
                            recent_edits.push(InlineCompletionRecentEdit {
                                file_path: p.clone(),
                                line: entry.start_line,
                                snippet,
                            });
                        }
                    }
                }
                recent_edits.truncate(4);
            }
            let mut sigs = Vec::new();
            if need_sigs
                && let Some(ws) = ws_for_ctx
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            {
                let ws_path = PathBuf::from(ws);
                let db_path =
                    crate::indexer_arch_commands::workspace_index_db_path(&dir_for_ctx, &ws_path);
                let ignore_rules = AiIgnoreRules::load_from_workspace(&ws_path).ok();
                sigs = collect_index_signatures_for_completion(
                    &ws_path,
                    Some(&db_path),
                    &file_for_ctx,
                    &imports,
                    &prefix_tail,
                    ignore_rules.as_ref(),
                );
            }
            (imports, sigs, recent_edits)
        })
        .await
        .ok();
        if let Some((imports, sigs, recent_edits)) = enriched {
            if request.imports.is_empty() {
                request.imports = imports;
            }
            if request.index_signatures.is_empty() {
                request.index_signatures = sigs;
            }
            if request.recent_edits.is_empty() {
                request.recent_edits = recent_edits;
            }
        }
    }

    let cloud_creds: Option<(ApiProviderConfig, Option<String>)> = if request.mode
        == InlineCompletionMode::CloudFim
    {
        let secret_store = Arc::clone(&state.ai_registry.secret_store);
        let provider_id = request.provider_id.clone();
        let resolved = tokio::task::spawn_blocking(move || {
            resolve_provider_and_key(
                &dir,
                provider_id.as_deref(),
                AiWorkflow::InlineFim,
                secret_store.as_ref(),
            )
        })
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))?;
        resolved.ok()
    } else {
        None
    };

    let cloud_ref = cloud_creds.as_ref().map(|(cfg, key)| (cfg, key.as_deref()));

    state
        .ai_registry
        .inline_completion
        .complete(&request, cloud_ref, &state.ai_registry.transport)
        .await
}

#[tauri::command]
pub async fn ai_cancel_inline_completion(
    request_id: String,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    let _ = state
        .ai_registry
        .inline_completion
        .cancel_request(&request_id);
    Ok(())
}

#[tauri::command]
pub async fn ai_detect_local_fim_models(
    base_url: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LocalFimModelInfo>> {
    require_trusted_workspace_or_active(None, &state)?;
    detect_local_fim_models(base_url.as_deref(), &state.ai_registry.transport).await
}

#[tauri::command]
pub async fn ai_inline_completion_status(
    configured_mode: InlineCompletionMode,
    cloud_opt_in_accepted: bool,
    local_base_url: Option<String>,
    configured_local_model: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<InlineCompletionStatusDto> {
    require_trusted_workspace_or_active(None, &state)?;
    let local_models = if configured_mode == InlineCompletionMode::Disabled {
        Vec::new()
    } else {
        detect_local_fim_models(local_base_url.as_deref(), &state.ai_registry.transport)
            .await
            .unwrap_or_default()
    };

    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let cloud_info: Option<(String, String)> = tokio::task::spawn_blocking(move || {
        let providers = load_api_providers(&dir).ok()?;
        providers.into_iter().find_map(|p| {
            if p.enabled
                && p.kind.supports_workflow(AiWorkflow::InlineFim)
                && p.kind != AiProviderKind::LocalOpenAi
                && resolve_provider_api_key_with_store(&p, secret_store.as_ref()).is_some()
            {
                Some((p.label, p.model))
            } else {
                None
            }
        })
    })
    .await
    .ok()
    .flatten();

    let telemetry = state.ai_registry.inline_completion.telemetry_snapshot();
    Ok(evaluate_inline_completion_status(
        configured_mode,
        cloud_opt_in_accepted,
        &local_models,
        configured_local_model.as_deref(),
        cloud_info.as_ref().map(|(l, _)| l.as_str()),
        cloud_info.as_ref().map(|(_, m)| m.as_str()),
        telemetry,
    ))
}

#[tauri::command]
pub async fn ai_next_edit_predict(
    mut request: NextEditRequest,
    state: State<'_, BackendState>,
) -> DcResult<NextEditResponse> {
    require_trusted_workspace_or_active(request.workspace_root.as_deref(), &state)?;

    // Pull live buffer edit history if the caller did not already include it.
    if request.recent_edits.is_empty() && !request.buffer_id.trim().is_empty() {
        let editors = Arc::clone(&state.editors);
        let buf_id = request.buffer_id.clone();
        let file_path = request.file_path.clone();
        if let Ok(entries) = tokio::task::spawn_blocking(move || {
            let handle = editors.get(&buf_id)?;
            let sess = handle.lock().ok()?;
            Some(
                sess.recent_edits(8)
                    .into_iter()
                    .map(|e| NextEditHistoryEntry {
                        file_path: file_path.clone(),
                        version: e.version,
                        start_line: e.start_line,
                        end_line: e.end_line,
                        old_text: e.old_text,
                        new_text: e.new_text,
                    })
                    .collect::<Vec<_>>(),
            )
        })
        .await
            && let Some(hist) = entries
        {
            request.recent_edits = hist;
        }
    }

    let cloud_creds: Option<(ApiProviderConfig, Option<String>)> = if request.mode
        == NextEditMode::CloudFastModel
    {
        let dir = app_config_dir();
        let secret_store = Arc::clone(&state.ai_registry.secret_store);
        let provider_id = request.provider_id.clone();
        let resolved = tokio::task::spawn_blocking(move || {
            resolve_provider_and_key(
                &dir,
                provider_id.as_deref(),
                AiWorkflow::NextEdit,
                secret_store.as_ref(),
            )
        })
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))?;
        resolved.ok()
    } else {
        None
    };

    let editors_for_ver = Arc::clone(&state.editors);
    let cloud_ref = cloud_creds.as_ref().map(|(cfg, key)| (cfg, key.as_deref()));

    state
        .ai_registry
        .next_edit
        .predict(&request, cloud_ref, &state.ai_registry.transport, |bid| {
            editors_for_ver
                .get(bid)
                .and_then(|h| h.lock().ok().map(|s| s.document().revision()))
        })
        .await
}

// ---------------------------------------------------------------------------
// Live LLM-backed Git Workflows & Terminal Explain/Fix (Prompt 017)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn ai_git_generate_commit_message(
    repo_path: String,
    provider_id: Option<String>,
    model: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<GitCommitMessageResult> {
    require_trusted_workspace_or_active(Some(&repo_path), &state)?;
    let (provider_cfg, api_key) =
        resolve_provider_for_command(&state, provider_id, AiWorkflow::GitWorkflow).await?;
    let cancel = CancellationHandle::new();

    generate_commit_message_live(
        Path::new(&repo_path),
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        DEFAULT_GIT_DIFF_MAX_TOKENS,
        &state.ai_registry.transport,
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
    state: State<'_, BackendState>,
) -> DcResult<GitPrDescriptionResult> {
    require_trusted_workspace_or_active(Some(&repo_path), &state)?;
    let (provider_cfg, api_key) =
        resolve_provider_for_command(&state, provider_id, AiWorkflow::GitWorkflow).await?;
    let cancel = CancellationHandle::new();

    generate_pr_description_live(
        Path::new(&repo_path),
        &base_branch,
        head_branch.as_deref(),
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        DEFAULT_GIT_DIFF_MAX_TOKENS,
        &state.ai_registry.transport,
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
    state: State<'_, BackendState>,
) -> DcResult<GitExplainChangesResult> {
    require_trusted_workspace_or_active(Some(&repo_path), &state)?;
    let (provider_cfg, api_key) =
        resolve_provider_for_command(&state, provider_id, AiWorkflow::GitWorkflow).await?;
    let cancel = CancellationHandle::new();

    explain_git_changes_live(
        Path::new(&repo_path),
        &commit_or_range,
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        DEFAULT_GIT_DIFF_MAX_TOKENS,
        &state.ai_registry.transport,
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
    state: State<'_, BackendState>,
) -> DcResult<GitMergeSuggestionResult> {
    require_trusted_workspace_or_active(repo_path.as_deref(), &state)?;
    let (provider_cfg, api_key) =
        resolve_provider_for_command(&state, provider_id, AiWorkflow::GitWorkflow).await?;
    let cancel = CancellationHandle::new();

    suggest_merge_conflict_resolution_live(
        repo_path.as_deref().map(Path::new),
        &file_path,
        &base_content,
        &left_content,
        &right_content,
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        &state.ai_registry.transport,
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
    state: State<'_, BackendState>,
) -> DcResult<GitBranchReviewResult> {
    require_trusted_workspace_or_active(Some(&repo_path), &state)?;
    let (provider_cfg, api_key) =
        resolve_provider_for_command(&state, provider_id, AiWorkflow::CodeReview).await?;
    let dir = app_config_dir();
    let user_rules = tokio::task::spawn_blocking(move || dc_ai::load_user_rules(&dir))
        .await
        .map_err(ai_join_err)?
        .unwrap_or_default();
    let cancel = CancellationHandle::new();

    review_git_branch_diff_live(
        Path::new(&repo_path),
        &base_branch,
        head_branch.as_deref(),
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        &user_rules,
        DEFAULT_GIT_DIFF_MAX_TOKENS,
        &state.ai_registry.transport,
        &cancel,
    )
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn ai_terminal_explain_and_fix(
    selected_output: String,
    last_command: Option<String>,
    exit_code: Option<i32>,
    shell: String,
    os: String,
    cwd: Option<String>,
    provider_id: Option<String>,
    model: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<TerminalErrorFixResult> {
    require_trusted_workspace_or_active(cwd.as_deref(), &state)?;
    let (provider_cfg, api_key) =
        resolve_provider_for_command(&state, provider_id, AiWorkflow::TerminalSuggest).await?;
    let cancel = CancellationHandle::new();

    explain_and_fix_terminal_output_live(
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        &selected_output,
        last_command.as_deref(),
        exit_code,
        &shell,
        &os,
        cwd.as_deref(),
        &state.ai_registry.transport,
        &cancel,
    )
    .await
}
