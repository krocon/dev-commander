use super::{
    ai_join_err, load_claude_auth_for_auto_resolve, load_workspace_ignore,
    resolve_provider_and_key_with_claude_auth, resolve_provider_for_command,
};
use crate::commands::{BackendState, app_config_dir};
use crate::trust::{require_trusted_workspace, require_trusted_workspace_or_active};
use dc_ai::{
    AiCodeReviewFinding, AiIgnoreRules, AiProviderKind, AiStreamChunk, AiStreamResult, AiWorkflow,
    CancellationHandle, ChatMessage, CodebaseQaAnswer, ContextBundle, InlineCodeResult,
    InlineEditScopeMode, InlineEditStreamEvent, InlineEditTurn, TerminalAiSuggestion,
    ThinkingConfig, answer_codebase_question_live, generate_doc_comment_live,
    stream_inline_edit_live, suggest_terminal_command_live,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::State;
use tauri::ipc::Channel;

fn collect_git_diff_for_scope(workspace_root: &Path, scope: &str) -> String {
    let args: &[&str] = match scope {
        "branchVsBase" | "openPr" => &["diff", "HEAD~1..HEAD"],
        _ => &["diff", "HEAD"],
    };
    let mut cmd = std::process::Command::new("git");
    dc_git::apply_hardened_git_args(&mut cmd, args);
    let output = cmd
        .current_dir(workspace_root)
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output();
    match output {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).into_owned(),
        _ => String::new(),
    }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn ai_stream_chat(
    stream_id: String,
    provider_id: String,
    model: String,
    messages: Vec<ChatMessage>,
    context: ContextBundle,
    workspace_root: Option<String>,
    system_prompt: Option<String>,
    thinking: Option<ThinkingConfig>,
    enable_read_tools: Option<bool>,
    on_chunk: Channel<AiStreamChunk>,
    state: State<'_, BackendState>,
) -> DcResult<AiStreamResult> {
    let access = crate::remote_routing::resolve_trusted_ai_workspace_access(
        workspace_root.as_deref(),
        enable_read_tools.unwrap_or(true),
        &state,
    )
    .await?;
    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let pid_clone = provider_id.clone();
    let dir_clone = dir.clone();
    let local_ws_for_setup = access.local_workspace_path.clone();
    let is_remote_target = access.is_remote_target;
    let claude_auth = if is_remote_target {
        None
    } else {
        load_claude_auth_for_auto_resolve(&state, Some(&provider_id), AiWorkflow::Chat).await
    };
    let (provider_cfg, api_key, ignore_rules, index_db, user_rules, embed_cfg, embed_api_key) =
        tokio::task::spawn_blocking(move || {
            if let Some(ref local_ws) = local_ws_for_setup {
                require_trusted_workspace(local_ws)?;
            }
            let (provider_cfg, api_key) = resolve_provider_and_key_with_claude_auth(
                &dir_clone,
                Some(&pid_clone),
                AiWorkflow::Chat,
                secret_store.as_ref(),
                claude_auth.as_ref(),
            )?;
            if is_remote_target && provider_cfg.kind == AiProviderKind::ClaudeCodeCli {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "Local Claude Code CLI provider cannot run against a Remote Workspace; use an API provider or launch Claude Code via ACP on the remote host.",
                ));
            }
            let local_ws_str = local_ws_for_setup
                .as_deref()
                .map(|p| p.to_string_lossy().into_owned());
            let ignore_rules = load_workspace_ignore(local_ws_str.as_deref());
            let index_db = local_ws_for_setup
                .as_deref()
                .map(|ws| crate::indexer_arch_commands::workspace_index_db_path(&dir_clone, ws));
            let trusted = local_ws_for_setup
                .as_deref()
                .is_some_and(crate::trust::is_workspace_trusted);
            let (embed_cfg, embed_api_key) =
                crate::context_commands::load_effective_embedding_runtime_sync(
                    &dir_clone,
                    trusted,
                    secret_store.as_ref(),
                );
            let user_rules = dc_ai::load_user_rules(&dir_clone).unwrap_or_default();
            Ok::<_, DcError>((
                provider_cfg,
                api_key,
                ignore_rules,
                index_db,
                user_rules,
                embed_cfg,
                embed_api_key,
            ))
        })
        .await
        .map_err(ai_join_err)??;

    let cancel = CancellationHandle::new();

    state
        .ai_registry
        .active_streams
        .lock()
        .await
        .insert(stream_id.clone(), cancel.clone());

    let result = dc_ai::run_streaming_chat_with_context_options(
        &provider_cfg,
        &model,
        api_key.as_deref(),
        messages,
        context,
        system_prompt.as_deref(),
        thinking,
        access.allow_local_read_tools,
        access.local_workspace_path.as_deref(),
        index_db.as_deref(),
        ignore_rules.as_ref(),
        &user_rules,
        Some(&embed_cfg),
        embed_api_key.as_deref(),
        &state.ai_registry.transport,
        &cancel,
        |chunk| {
            let _ = on_chunk.send(chunk);
        },
    )
    .await;

    state
        .ai_registry
        .active_streams
        .lock()
        .await
        .remove(&stream_id);
    result
}

#[tauri::command]
pub async fn ai_cancel_stream(stream_id: String, state: State<'_, BackendState>) -> DcResult<bool> {
    if let Some(handle) = state
        .ai_registry
        .active_streams
        .lock()
        .await
        .get(&stream_id)
    {
        handle.cancel();
        return Ok(true);
    }
    Ok(false)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn ai_generate_inline_code(
    provider_id: String,
    model: String,
    file_path: String,
    language: String,
    original_code: String,
    prompt: String,
    previous_proposal: Option<String>,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<InlineCodeResult> {
    let access = crate::remote_routing::resolve_trusted_ai_workspace_access(
        workspace_root.as_deref(),
        false,
        &state,
    )
    .await?;
    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let pid_clone = provider_id.clone();
    let local_ws_for_setup = access.local_workspace_path.clone();
    let is_remote_target = access.is_remote_target;
    let claude_auth = if is_remote_target {
        None
    } else {
        load_claude_auth_for_auto_resolve(&state, Some(&provider_id), AiWorkflow::InlineCode).await
    };
    let (provider_cfg, api_key, user_rules, ignore_rules) =
        tokio::task::spawn_blocking(move || {
            if let Some(ref local_ws) = local_ws_for_setup {
                require_trusted_workspace(local_ws)?;
            }
            let (provider_cfg, api_key) = resolve_provider_and_key_with_claude_auth(
                &dir,
                Some(&pid_clone),
                AiWorkflow::InlineCode,
                secret_store.as_ref(),
                claude_auth.as_ref(),
            )?;
            if is_remote_target && provider_cfg.kind == AiProviderKind::ClaudeCodeCli {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "Local Claude Code CLI provider cannot run against a Remote Workspace; use an API provider or launch Claude Code via ACP on the remote host.",
                ));
            }
            let user_rules = dc_ai::load_user_rules(&dir).unwrap_or_default();
            let local_ws_str = local_ws_for_setup
                .as_deref()
                .map(|p| p.to_string_lossy().into_owned());
            let ignore_rules = load_workspace_ignore(local_ws_str.as_deref());
            Ok::<_, DcError>((provider_cfg, api_key, user_rules, ignore_rules))
        })
        .await
        .map_err(ai_join_err)??;
    let cancel = CancellationHandle::new();

    dc_ai::generate_inline_code_live_with_rules(
        &provider_cfg,
        &model,
        api_key.as_deref(),
        &file_path,
        &language,
        &original_code,
        &prompt,
        previous_proposal.as_deref(),
        access.local_workspace_path.as_deref(),
        &user_rules,
        ignore_rules.as_ref(),
        &state.ai_registry.transport,
        &cancel,
    )
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn ai_stream_inline_edit(
    stream_id: String,
    provider_id: Option<String>,
    model: Option<String>,
    file_path: String,
    language: String,
    original_code: String,
    prompt: String,
    scope_mode: Option<InlineEditScopeMode>,
    enclosing_node_kind: Option<String>,
    surrounding_prefix: Option<String>,
    surrounding_suffix: Option<String>,
    conversation_history: Option<Vec<InlineEditTurn>>,
    extra_context: Option<ContextBundle>,
    workspace_root: Option<String>,
    on_event: Channel<InlineEditStreamEvent>,
    state: State<'_, BackendState>,
) -> DcResult<InlineCodeResult> {
    let access = crate::remote_routing::resolve_trusted_ai_workspace_access(
        workspace_root.as_deref(),
        false,
        &state,
    )
    .await?;
    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let pid_clone = provider_id.clone();
    let local_ws_for_setup = access.local_workspace_path.clone();
    let is_remote_target = access.is_remote_target;
    let claude_auth = if is_remote_target {
        None
    } else {
        load_claude_auth_for_auto_resolve(&state, provider_id.as_deref(), AiWorkflow::InlineCode)
            .await
    };
    let (provider_cfg, api_key, user_rules, ignore_rules) =
        tokio::task::spawn_blocking(move || {
            if let Some(ref local_ws) = local_ws_for_setup {
                require_trusted_workspace(local_ws)?;
            }
            let (provider_cfg, api_key) = resolve_provider_and_key_with_claude_auth(
                &dir,
                pid_clone.as_deref(),
                AiWorkflow::InlineCode,
                secret_store.as_ref(),
                claude_auth.as_ref(),
            )?;
            if is_remote_target && provider_cfg.kind == AiProviderKind::ClaudeCodeCli {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "Local Claude Code CLI provider cannot run against a Remote Workspace; use an API provider or launch Claude Code via ACP on the remote host.",
                ));
            }
            let user_rules = dc_ai::load_user_rules(&dir).unwrap_or_default();
            let local_ws_str = local_ws_for_setup
                .as_deref()
                .map(|p| p.to_string_lossy().into_owned());
            let ignore_rules = load_workspace_ignore(local_ws_str.as_deref());
            Ok::<_, DcError>((provider_cfg, api_key, user_rules, ignore_rules))
        })
        .await
        .map_err(ai_join_err)??;

    let cancel = CancellationHandle::new();
    state
        .ai_registry
        .active_streams
        .lock()
        .await
        .insert(stream_id.clone(), cancel.clone());

    let history = conversation_history.unwrap_or_default();
    let res = stream_inline_edit_live(
        &stream_id,
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        &file_path,
        &language,
        &original_code,
        &prompt,
        scope_mode.unwrap_or_default(),
        enclosing_node_kind.as_deref(),
        surrounding_prefix.as_deref(),
        surrounding_suffix.as_deref(),
        &history,
        extra_context,
        access.local_workspace_path.as_deref(),
        &user_rules,
        ignore_rules.as_ref(),
        &state.ai_registry.transport,
        &cancel,
        |ev| {
            let _ = on_event.send(ev);
        },
    )
    .await;

    state
        .ai_registry
        .active_streams
        .lock()
        .await
        .remove(&stream_id);
    res
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn ai_code_review_live(
    workspace_root: String,
    scope: String,
    file_path: Option<String>,
    diff_or_code: Option<String>,
    provider_id: Option<String>,
    model: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<AiCodeReviewFinding>> {
    require_trusted_workspace(Path::new(&workspace_root))?;
    let (provider_cfg, api_key) =
        resolve_provider_for_command(&state, provider_id, AiWorkflow::CodeReview).await?;
    let ws_path = PathBuf::from(&workspace_root);
    let ignore_rules = AiIgnoreRules::load_from_workspace(&ws_path).ok();

    let payload = match diff_or_code
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(provided) => provided.to_string(),
        None => {
            let ws_clone = ws_path.clone();
            let scope_clone = scope.clone();
            tokio::task::spawn_blocking(move || collect_git_diff_for_scope(&ws_clone, &scope_clone))
                .await
                .map_err(|err| {
                    DcError::new(DcErrorCode::Internal, format!("Git diff join: {err}"))
                })?
        }
    };

    if payload.trim().is_empty() {
        return Ok(Vec::new());
    }

    let cfg_review = app_config_dir();
    let user_rules = tokio::task::spawn_blocking(move || {
        dc_ai::load_user_rules(&cfg_review).unwrap_or_default()
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("User rules join: {err}")))?;
    let cancel = CancellationHandle::new();
    dc_ai::run_ai_code_review_live_with_rules(
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        &payload,
        file_path.as_deref().unwrap_or(&scope),
        Some(&ws_path),
        &user_rules,
        ignore_rules.as_ref(),
        &state.ai_registry.transport,
        &cancel,
    )
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn ai_generate_docs_live(
    code: String,
    language: String,
    symbol_name: String,
    provider_id: Option<String>,
    model: Option<String>,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<String> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let (provider_cfg, api_key) =
        resolve_provider_for_command(&state, provider_id, AiWorkflow::DocGeneration).await?;
    let ignore_rules = load_workspace_ignore(workspace_root.as_deref());
    let cancel = CancellationHandle::new();

    generate_doc_comment_live(
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        &code,
        &language,
        &symbol_name,
        ignore_rules.as_ref(),
        &state.ai_registry.transport,
        &cancel,
    )
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn ai_suggest_terminal_command_live(
    goal: String,
    shell: String,
    os: String,
    cwd: Option<String>,
    provider_id: Option<String>,
    model: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<TerminalAiSuggestion> {
    require_trusted_workspace_or_active(cwd.as_deref(), &state)?;
    let (provider_cfg, api_key) =
        resolve_provider_for_command(&state, provider_id, AiWorkflow::TerminalSuggest).await?;
    let cancel = CancellationHandle::new();

    suggest_terminal_command_live(
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        &goal,
        &shell,
        &os,
        cwd.as_deref(),
        &state.ai_registry.transport,
        &cancel,
    )
    .await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn ai_codebase_qa_live(
    workspace_root: String,
    question: String,
    max_tokens: Option<usize>,
    provider_id: Option<String>,
    model: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<CodebaseQaAnswer> {
    require_trusted_workspace(Path::new(&workspace_root))?;
    let dir = app_config_dir();
    let (provider_cfg, api_key) =
        resolve_provider_for_command(&state, provider_id, AiWorkflow::CodebaseQa).await?;
    let ws_path = PathBuf::from(&workspace_root);
    let index_db = crate::indexer_arch_commands::workspace_index_db_path(&dir, &ws_path);
    let cancel = CancellationHandle::new();

    answer_codebase_question_live(
        &ws_path,
        &question,
        max_tokens.unwrap_or(128_000),
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        Some(&index_db),
        &state.ai_registry.transport,
        &cancel,
    )
    .await
}
