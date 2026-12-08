//! Live Tauri 2 IPC commands for streaming LLM providers, real MCP JSON-RPC 2.0 runtime,
//! autonomous multi-step AI Agent, Code Review, Doc Gen, Terminal AI, and Codebase Q&A.

use crate::commands::{BackendState, app_config_dir};
use crate::trust::{require_trusted_workspace, require_trusted_workspace_or_active};
use dc_ai::{
    AgentApprovalPolicy, AgentCheckpoint, AgentEvent, AgentSessionEngine, AiChangeSet,
    AiCodeReviewFinding, AiHttpTransport, AiIgnoreRules, AiProviderKind, AiStreamChunk,
    AiStreamResult, AiWorkflow, ApiProviderConfig, AsyncToolApprover, CachedSecretStore,
    CancellationHandle, ChatMessage, ClaudeLoginMode, CliAgentKind, CliAuthStatus,
    CodebaseQaAnswer, ContextBundle, DiscoveredModelsResult, InlineCodeResult,
    InlineCompletionCoordinator, InlineCompletionMode, InlineCompletionRequest,
    InlineCompletionResponse, LiveAgentSessionResult, LocalFimModelInfo, McpClientManager,
    McpResourceContent, McpResourceInfo, McpServerStatus, McpToolCallResult, McpToolInfo,
    ModelDiscoveryCache, OsKeyringStore, ProviderCredentialStatus, SandboxStatus, SecretStore,
    TerminalAiSuggestion, ThinkingConfig, answer_codebase_question_live, check_claude_auth_status,
    detect_local_fim_models, detect_sandbox_status, generate_doc_comment_live,
    generate_inline_code_live, load_api_providers, load_mcp_servers,
    provider_credential_statuses_with_store, resolve_provider_api_key_with_store,
    run_ai_code_review_live, run_claude_auth_login, run_claude_auth_logout, run_live_agent_session,
    run_streaming_chat_with_read_tools, save_api_providers, suggest_terminal_command_live,
    unsupported_workflow_error,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_index::WorkspaceIndexStore;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};
use tauri::State;
use tauri::ipc::Channel;
use tokio::sync::{Mutex as AsyncMutex, oneshot};

struct ActiveAgentControl {
    cancel: CancellationHandle,
    pending_approvals: Arc<AsyncMutex<HashMap<String, oneshot::Sender<bool>>>>,
}

/// Shared native AI, Agent, and MCP runtime owned by [`BackendState`].
pub struct AiRuntimeRegistry {
    pub transport: AiHttpTransport,
    pub mcp_manager: Arc<McpClientManager>,
    pub secret_store: Arc<CachedSecretStore<OsKeyringStore>>,
    pub inline_completion: Arc<InlineCompletionCoordinator>,
    pub model_discovery: Arc<ModelDiscoveryCache>,
    active_streams: AsyncMutex<HashMap<String, CancellationHandle>>,
    active_agents: AsyncMutex<HashMap<String, ActiveAgentControl>>,
    active_claude_login: AsyncMutex<Option<CancellationHandle>>,
    cached_claude_auth: AsyncMutex<Option<CliAuthStatus>>,
    agent_engines: StdMutex<HashMap<String, AgentSessionEngine>>,
}

impl Default for AiRuntimeRegistry {
    fn default() -> Self {
        Self {
            transport: AiHttpTransport::default(),
            mcp_manager: Arc::new(McpClientManager::new()),
            secret_store: Arc::new(CachedSecretStore::new(OsKeyringStore)),
            inline_completion: Arc::new(InlineCompletionCoordinator::default()),
            model_discovery: Arc::new(ModelDiscoveryCache::default()),
            active_streams: AsyncMutex::new(HashMap::new()),
            active_agents: AsyncMutex::new(HashMap::new()),
            active_claude_login: AsyncMutex::new(None),
            cached_claude_auth: AsyncMutex::new(None),
            agent_engines: StdMutex::new(HashMap::new()),
        }
    }
}

fn history_dir_for_workspace(config_dir: &Path) -> PathBuf {
    config_dir.join("local-history")
}

fn resolve_provider_and_key(
    config_dir: &Path,
    provider_id: Option<&str>,
    workflow: AiWorkflow,
    secret_store: &dyn SecretStore,
) -> DcResult<(ApiProviderConfig, Option<String>)> {
    let providers = load_api_providers(config_dir)?;
    let chosen = if let Some(pid) = provider_id.map(str::trim).filter(|s| !s.is_empty()) {
        providers
            .iter()
            .find(|p| p.id == pid)
            .cloned()
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Configured AI provider not found: {pid}"),
                )
            })?
    } else {
        providers
            .iter()
            .find(|p| {
                p.enabled
                    && p.kind.supports_workflow(workflow)
                    && p.kind.capabilities().supports_http_chat
                    && p.kind != AiProviderKind::LocalOpenAi
                    && resolve_provider_api_key_with_store(p, secret_store).is_some()
            })
            .or_else(|| {
                providers.iter().find(|p| {
                    p.enabled
                        && p.kind.supports_workflow(workflow)
                        && p.kind == AiProviderKind::LocalOpenAi
                })
            })
            .cloned()
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::PermissionDenied,
                    "No compatible AI provider configured. Save an API key in Keychain, set ANTHROPIC_API_KEY / OPENAI_API_KEY / GEMINI_API_KEY, or enable Local Ollama.",
                )
            })?
    };

    chosen.validate()?;
    if !chosen.kind.supports_workflow(workflow) {
        return Err(unsupported_workflow_error(&chosen, workflow));
    }
    if chosen.kind.capabilities().is_cli {
        return Ok((chosen, None));
    }
    let key = resolve_provider_api_key_with_store(&chosen, secret_store).map(|(k, _)| k);
    if chosen.kind != AiProviderKind::LocalOpenAi && key.is_none() {
        let env_hint = chosen.api_key_env_var.as_deref().unwrap_or("API_KEY");
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "No API key found for {} ({}). Save a key in OS Keychain, set environment variable {}, or switch to Claude Code (CLI / Login) / Local Ollama.",
                chosen.label, chosen.model, env_hint
            ),
        ));
    }
    Ok((chosen, key))
}

fn resolve_provider_for_discovery(
    config_dir: &Path,
    provider_id: &str,
    secret_store: &dyn SecretStore,
) -> DcResult<(ApiProviderConfig, Option<String>)> {
    let providers = load_api_providers(config_dir)?;
    let chosen = providers
        .into_iter()
        .find(|p| p.id == provider_id.trim())
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Configured AI provider not found: {provider_id}"),
            )
        })?;
    chosen.validate()?;
    let key = if chosen.kind.capabilities().is_cli {
        None
    } else {
        resolve_provider_api_key_with_store(&chosen, secret_store).map(|(k, _)| k)
    };
    Ok((chosen, key))
}

async fn get_or_refresh_claude_auth(state: &BackendState, force_refresh: bool) -> CliAuthStatus {
    let registry = &state.ai_registry;
    if !force_refresh {
        if let Some(cached) = registry.cached_claude_auth.lock().await.clone() {
            return cached;
        }
        if require_trusted_workspace_or_active(None, state).is_err() {
            return CliAuthStatus {
                agent: CliAgentKind::ClaudeCode,
                installed: false,
                logged_in: false,
                auth_method: None,
                account_label: None,
                subscription: None,
                detail: Some("Workspace restricted; Claude CLI probe skipped".to_string()),
            };
        }
    }
    let fresh = check_claude_auth_status().await;
    *registry.cached_claude_auth.lock().await = Some(fresh.clone());
    fresh
}

fn parse_approval_policy(raw: &str) -> AgentApprovalPolicy {
    match raw.trim() {
        "allowlist" | "autoSafeAskCommands" | "autoApproveSafeAskCommands" => {
            AgentApprovalPolicy::Allowlist
        }
        "auto" | "supervisedWorkspace" | "supervisedWorkspaceOnly" => AgentApprovalPolicy::Auto,
        _ => AgentApprovalPolicy::Ask,
    }
}

#[tauri::command]
pub async fn ai_sandbox_status() -> DcResult<SandboxStatus> {
    tokio::task::spawn_blocking(detect_sandbox_status)
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))
}

fn load_workspace_ignore(workspace_root: Option<&str>) -> Option<AiIgnoreRules> {
    let root = workspace_root.map(str::trim).filter(|s| !s.is_empty())?;
    AiIgnoreRules::load_from_workspace(Path::new(root)).ok()
}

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

// ---------------------------------------------------------------------------
// Direct LLM Provider Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn ai_list_providers(
    state: State<'_, BackendState>,
) -> DcResult<Vec<ProviderCredentialStatus>> {
    let dir = app_config_dir();
    let claude_auth = get_or_refresh_claude_auth(&state, false).await;
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    tokio::task::spawn_blocking(move || {
        let providers = load_api_providers(&dir)?;
        Ok(provider_credential_statuses_with_store(
            &providers,
            secret_store.as_ref(),
            Some(&claude_auth),
        ))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))?
}

#[tauri::command]
pub async fn ai_save_providers(
    providers: Vec<ApiProviderConfig>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<ProviderCredentialStatus>> {
    let dir = app_config_dir();
    let claude_auth = get_or_refresh_claude_auth(&state, false).await;
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let statuses = tokio::task::spawn_blocking(move || {
        save_api_providers(&dir, &providers)?;
        Ok::<Vec<ProviderCredentialStatus>, DcError>(provider_credential_statuses_with_store(
            &providers,
            secret_store.as_ref(),
            Some(&claude_auth),
        ))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
    state.ai_registry.model_discovery.clear().await;
    Ok(statuses)
}

#[tauri::command]
pub async fn ai_set_provider_api_key(
    provider_id: String,
    api_key: String,
    state: State<'_, BackendState>,
) -> DcResult<Vec<ProviderCredentialStatus>> {
    let dir = app_config_dir();
    let claude_auth = get_or_refresh_claude_auth(&state, false).await;
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let statuses = tokio::task::spawn_blocking(move || {
        let providers = load_api_providers(&dir)?;
        let target = providers
            .iter()
            .find(|p| p.id == provider_id)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Configured AI provider not found: {provider_id}"),
                )
            })?;
        let account = target
            .api_key_env_var
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Provider '{}' does not use an API key", target.label),
                )
            })?;
        secret_store.set_secret(account, &api_key)?;
        Ok::<Vec<ProviderCredentialStatus>, DcError>(provider_credential_statuses_with_store(
            &providers,
            secret_store.as_ref(),
            Some(&claude_auth),
        ))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
    state.ai_registry.model_discovery.clear().await;
    Ok(statuses)
}

#[tauri::command]
pub async fn ai_delete_provider_api_key(
    provider_id: String,
    state: State<'_, BackendState>,
) -> DcResult<Vec<ProviderCredentialStatus>> {
    let dir = app_config_dir();
    let claude_auth = get_or_refresh_claude_auth(&state, false).await;
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let statuses = tokio::task::spawn_blocking(move || {
        let providers = load_api_providers(&dir)?;
        let target = providers
            .iter()
            .find(|p| p.id == provider_id)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Configured AI provider not found: {provider_id}"),
                )
            })?;
        let account = target
            .api_key_env_var
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Provider '{}' does not use an API key", target.label),
                )
            })?;
        let _ = secret_store.delete_secret(account)?;
        Ok::<Vec<ProviderCredentialStatus>, DcError>(provider_credential_statuses_with_store(
            &providers,
            secret_store.as_ref(),
            Some(&claude_auth),
        ))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
    state.ai_registry.model_discovery.clear().await;
    Ok(statuses)
}

#[tauri::command]
pub async fn ai_claude_auth_status(state: State<'_, BackendState>) -> DcResult<CliAuthStatus> {
    require_trusted_workspace_or_active(None, &state)?;
    Ok(get_or_refresh_claude_auth(&state, true).await)
}

#[tauri::command]
pub async fn ai_claude_auth_login(
    mode: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<CliAuthStatus> {
    require_trusted_workspace_or_active(None, &state)?;
    let cancel = CancellationHandle::new();
    {
        let mut active = state.ai_registry.active_claude_login.lock().await;
        if let Some(prev) = active.replace(cancel.clone()) {
            prev.cancel();
        }
    }

    let login_mode = ClaudeLoginMode::parse_optional(mode.as_deref());
    let result = run_claude_auth_login(login_mode, &cancel).await;

    {
        let mut active = state.ai_registry.active_claude_login.lock().await;
        *active = None;
    }

    if let Ok(ref status) = result {
        *state.ai_registry.cached_claude_auth.lock().await = Some(status.clone());
    }
    result
}

#[tauri::command]
pub async fn ai_claude_auth_cancel(state: State<'_, BackendState>) -> DcResult<bool> {
    let mut active = state.ai_registry.active_claude_login.lock().await;
    if let Some(handle) = active.take() {
        handle.cancel();
        return Ok(true);
    }
    Ok(false)
}

#[tauri::command]
pub async fn ai_claude_auth_logout(state: State<'_, BackendState>) -> DcResult<CliAuthStatus> {
    require_trusted_workspace_or_active(None, &state)?;
    let status = run_claude_auth_logout().await?;
    *state.ai_registry.cached_claude_auth.lock().await = Some(status.clone());
    Ok(status)
}

#[tauri::command]
pub async fn ai_discover_models(
    provider_id: String,
    force_refresh: Option<bool>,
    state: State<'_, BackendState>,
) -> DcResult<DiscoveredModelsResult> {
    require_trusted_workspace_or_active(None, &state)?;
    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let (provider_cfg, api_key) = tokio::task::spawn_blocking(move || {
        resolve_provider_for_discovery(&dir, &provider_id, secret_store.as_ref())
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;

    Ok(state
        .ai_registry
        .model_discovery
        .discover(
            &provider_cfg,
            api_key.as_deref(),
            &state.ai_registry.transport,
            force_refresh.unwrap_or(false),
        )
        .await)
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
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let pid_clone = provider_id.clone();
    let dir_clone = dir.clone();
    let (provider_cfg, api_key) = tokio::task::spawn_blocking(move || {
        resolve_provider_and_key(
            &dir_clone,
            Some(&pid_clone),
            AiWorkflow::Chat,
            secret_store.as_ref(),
        )
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;

    let ignore_rules = load_workspace_ignore(workspace_root.as_deref());
    let index_db = workspace_root
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|ws| WorkspaceIndexStore::default_cache_db_path(&dir.join("cache"), Path::new(ws)));
    let cancel = CancellationHandle::new();

    state
        .ai_registry
        .active_streams
        .lock()
        .await
        .insert(stream_id.clone(), cancel.clone());

    let result = run_streaming_chat_with_read_tools(
        &provider_cfg,
        &model,
        api_key.as_deref(),
        messages,
        context,
        system_prompt.as_deref(),
        thinking,
        enable_read_tools.unwrap_or(true),
        workspace_root.as_deref().map(Path::new),
        index_db.as_deref(),
        ignore_rules.as_ref(),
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
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let pid_clone = provider_id.clone();
    let (provider_cfg, api_key) = tokio::task::spawn_blocking(move || {
        resolve_provider_and_key(
            &dir,
            Some(&pid_clone),
            AiWorkflow::InlineCode,
            secret_store.as_ref(),
        )
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
    let ignore_rules = load_workspace_ignore(workspace_root.as_deref());
    let cancel = CancellationHandle::new();

    generate_inline_code_live(
        &provider_cfg,
        &model,
        api_key.as_deref(),
        &file_path,
        &language,
        &original_code,
        &prompt,
        previous_proposal.as_deref(),
        ignore_rules.as_ref(),
        &state.ai_registry.transport,
        &cancel,
    )
    .await
}

// ---------------------------------------------------------------------------
// Autonomous AI Agent, Diff Review, Code Review, Docs, Terminal AI & Q&A
// ---------------------------------------------------------------------------

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn ai_agent_run(
    session_id: String,
    workspace_root: String,
    goal: String,
    provider_id: Option<String>,
    model: Option<String>,
    approval_policy: String,
    command_allowlist: Option<Vec<String>>,
    max_tokens: Option<usize>,
    on_event: Channel<AgentEvent>,
    state: State<'_, BackendState>,
) -> DcResult<LiveAgentSessionResult> {
    let ws_path = PathBuf::from(&workspace_root);
    require_trusted_workspace(&ws_path)?;

    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let dir_clone = dir.clone();
    let pid_clone = provider_id.clone();
    let (mut provider_cfg, api_key) = tokio::task::spawn_blocking(move || {
        resolve_provider_and_key(
            &dir_clone,
            pid_clone.as_deref(),
            AiWorkflow::AgentLoop,
            secret_store.as_ref(),
        )
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
    if let Some(m) = model.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        provider_cfg.model = m.to_string();
    }

    let policy = parse_approval_policy(&approval_policy);
    let hist_dir = history_dir_for_workspace(&dir);
    let mut engine = AgentSessionEngine::new(&ws_path, &hist_dir, true, policy)?;
    if let Some(prefixes) = command_allowlist.filter(|p| !p.is_empty()) {
        engine = engine.with_command_allowlist(prefixes);
    }

    let cancel = CancellationHandle::new();
    let pending_approvals: Arc<AsyncMutex<HashMap<String, oneshot::Sender<bool>>>> =
        Arc::new(AsyncMutex::new(HashMap::new()));

    state.ai_registry.active_agents.lock().await.insert(
        session_id.clone(),
        ActiveAgentControl {
            cancel: cancel.clone(),
            pending_approvals: Arc::clone(&pending_approvals),
        },
    );

    let approvals_for_cb = Arc::clone(&pending_approvals);
    let cancel_for_cb = cancel.clone();
    let approver: AsyncToolApprover = Box::new(move |call| {
        let map = Arc::clone(&approvals_for_cb);
        let cancel_handle = cancel_for_cb.clone();
        Box::pin(async move {
            let (tx, rx) = oneshot::channel();
            map.lock().await.insert(call.id.clone(), tx);
            let approved = tokio::select! {
                _ = cancel_handle.cancelled() => false,
                res = rx => res.unwrap_or(false),
            };
            map.lock().await.remove(&call.id);
            approved
        })
    });

    let index_db = WorkspaceIndexStore::default_cache_db_path(&dir.join("cache"), &ws_path);

    let res = run_live_agent_session(
        &engine,
        &goal,
        &provider_cfg,
        api_key.as_deref(),
        &state.ai_registry.transport,
        Some(&state.ai_registry.mcp_manager),
        Some(&index_db),
        max_tokens.unwrap_or(128_000),
        &cancel,
        Some(&approver),
        |ev| {
            let _ = on_event.send(ev);
        },
    )
    .await;

    state
        .ai_registry
        .active_agents
        .lock()
        .await
        .remove(&session_id);
    res
}

#[tauri::command]
pub async fn ai_agent_respond_approval(
    session_id: String,
    call_id: String,
    approved: bool,
    state: State<'_, BackendState>,
) -> DcResult<bool> {
    let maybe_map = state
        .ai_registry
        .active_agents
        .lock()
        .await
        .get(&session_id)
        .map(|ctrl| Arc::clone(&ctrl.pending_approvals));
    let Some(map) = maybe_map else {
        return Ok(false);
    };
    let sender = map.lock().await.remove(&call_id);
    if let Some(tx) = sender {
        let _ = tx.send(approved);
        return Ok(true);
    }
    Ok(false)
}

#[tauri::command]
pub async fn ai_agent_cancel(session_id: String, state: State<'_, BackendState>) -> DcResult<bool> {
    if let Some(ctrl) = state
        .ai_registry
        .active_agents
        .lock()
        .await
        .get(&session_id)
    {
        ctrl.cancel.cancel();
        let mut pending = ctrl.pending_approvals.lock().await;
        for (_, tx) in pending.drain() {
            let _ = tx.send(false);
        }
        return Ok(true);
    }
    Ok(false)
}

#[tauri::command]
pub async fn ai_agent_apply_changeset(
    workspace_root: String,
    mut change_set: AiChangeSet,
    checkpoint_label: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<AgentCheckpoint> {
    let ws_path = PathBuf::from(&workspace_root);
    require_trusted_workspace(&ws_path)?;
    let dir = app_config_dir();
    let hist_dir = history_dir_for_workspace(&dir);

    let mut guard =
        state.ai_registry.agent_engines.lock().map_err(|_| {
            DcError::new(DcErrorCode::Internal, "Agent engine registry lock poisoned")
        })?;
    let engine = match guard.entry(workspace_root.clone()) {
        std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
        std::collections::hash_map::Entry::Vacant(v) => v.insert(AgentSessionEngine::new(
            &ws_path,
            &hist_dir,
            true,
            AgentApprovalPolicy::Ask,
        )?),
    };
    engine.apply_change_set(&mut change_set, checkpoint_label.as_deref())
}

#[tauri::command]
pub async fn ai_agent_restore_checkpoint(
    workspace_root: String,
    checkpoint_id: String,
    state: State<'_, BackendState>,
) -> DcResult<usize> {
    let ws_path = PathBuf::from(&workspace_root);
    require_trusted_workspace(&ws_path)?;
    let guard =
        state.ai_registry.agent_engines.lock().map_err(|_| {
            DcError::new(DcErrorCode::Internal, "Agent engine registry lock poisoned")
        })?;
    let engine = guard.get(&workspace_root).ok_or_else(|| {
        DcError::new(
            DcErrorCode::NotFound,
            format!("No recorded checkpoints for workspace {workspace_root}"),
        )
    })?;
    engine.restore_checkpoint(&checkpoint_id)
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
    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let (provider_cfg, api_key) = tokio::task::spawn_blocking(move || {
        resolve_provider_and_key(
            &dir,
            provider_id.as_deref(),
            AiWorkflow::CodeReview,
            secret_store.as_ref(),
        )
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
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

    let cancel = CancellationHandle::new();
    run_ai_code_review_live(
        &provider_cfg,
        model.as_deref().unwrap_or(""),
        api_key.as_deref(),
        &payload,
        file_path.as_deref().unwrap_or(&scope),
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
    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let (provider_cfg, api_key) = tokio::task::spawn_blocking(move || {
        resolve_provider_and_key(
            &dir,
            provider_id.as_deref(),
            AiWorkflow::DocGeneration,
            secret_store.as_ref(),
        )
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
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
    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let (provider_cfg, api_key) = tokio::task::spawn_blocking(move || {
        resolve_provider_and_key(
            &dir,
            provider_id.as_deref(),
            AiWorkflow::TerminalSuggest,
            secret_store.as_ref(),
        )
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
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
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    let dir_clone = dir.clone();
    let (provider_cfg, api_key) = tokio::task::spawn_blocking(move || {
        resolve_provider_and_key(
            &dir_clone,
            provider_id.as_deref(),
            AiWorkflow::CodebaseQa,
            secret_store.as_ref(),
        )
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
    let ws_path = PathBuf::from(&workspace_root);
    let index_db = WorkspaceIndexStore::default_cache_db_path(&dir.join("cache"), &ws_path);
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

// ---------------------------------------------------------------------------
// Real Async MCP Client Commands (Stdio & SSE/Streamable HTTP)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn mcp_start_server(
    server_id: String,
    workspace_root: String,
    state: State<'_, BackendState>,
) -> DcResult<McpServerStatus> {
    let ws_path = PathBuf::from(&workspace_root);
    require_trusted_workspace(&ws_path)?;
    let dir = app_config_dir();
    let servers = load_mcp_servers(&dir)?;
    let cfg = servers
        .into_iter()
        .find(|s| s.id == server_id)
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("MCP server configuration not found: {server_id}"),
            )
        })?;
    state
        .ai_registry
        .mcp_manager
        .start_server(&cfg, &ws_path, true)
        .await
}

#[tauri::command]
pub async fn mcp_stop_server(server_id: String, state: State<'_, BackendState>) -> DcResult<()> {
    state.ai_registry.mcp_manager.stop_server(&server_id).await
}

#[tauri::command]
pub async fn mcp_server_statuses(state: State<'_, BackendState>) -> DcResult<Vec<McpServerStatus>> {
    Ok(state.ai_registry.mcp_manager.list_all_statuses().await)
}

#[tauri::command]
pub async fn mcp_list_tools(
    server_id: String,
    state: State<'_, BackendState>,
) -> DcResult<Vec<McpToolInfo>> {
    state.ai_registry.mcp_manager.list_tools(&server_id).await
}

#[tauri::command]
pub async fn mcp_call_tool(
    server_id: String,
    tool_name: String,
    arguments: Value,
    workspace_root: String,
    state: State<'_, BackendState>,
) -> DcResult<McpToolCallResult> {
    require_trusted_workspace(Path::new(&workspace_root))?;
    state
        .ai_registry
        .mcp_manager
        .call_tool(&server_id, &tool_name, arguments)
        .await
}

#[tauri::command]
pub async fn mcp_list_resources(
    server_id: String,
    state: State<'_, BackendState>,
) -> DcResult<Vec<McpResourceInfo>> {
    state
        .ai_registry
        .mcp_manager
        .list_resources(&server_id)
        .await
}

#[tauri::command]
pub async fn mcp_read_resource(
    server_id: String,
    uri: String,
    workspace_root: String,
    state: State<'_, BackendState>,
) -> DcResult<McpResourceContent> {
    require_trusted_workspace(Path::new(&workspace_root))?;
    state
        .ai_registry
        .mcp_manager
        .read_resource(&server_id, &uri)
        .await
}

// ---------------------------------------------------------------------------
// Inline Ghost-Text / Fill-in-the-Middle (FIM) Completion Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn ai_inline_completion(
    request: InlineCompletionRequest,
    state: State<'_, BackendState>,
) -> DcResult<InlineCompletionResponse> {
    require_trusted_workspace_or_active(request.workspace_root.as_deref(), &state)?;
    let cloud_creds: Option<(ApiProviderConfig, Option<String>)> = if request.mode
        == InlineCompletionMode::CloudFim
    {
        let dir = app_config_dir();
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

#[cfg(test)]
mod tests {
    use super::*;
    use dc_ai::InMemorySecretStore;
    use tempfile::TempDir;

    #[test]
    fn tauri_resolve_provider_blocks_cli_for_agent_loop_and_auto_picks_http_only() {
        let dir = TempDir::new().expect("tempdir");
        let store = InMemorySecretStore::new();

        // Explicit CLI provider selection for AgentLoop must fail with ACP (Prompt 013) error.
        let err = resolve_provider_and_key(
            dir.path(),
            Some("claude-code-cli"),
            AiWorkflow::AgentLoop,
            &store,
        )
        .expect_err("CLI provider must be rejected for AgentLoop in Tauri command layer");
        assert!(err.message.contains("ACP"));
        assert!(err.message.contains("013"));

        // Explicit CLI provider selection for InlineFim must also fail cleanly.
        let fim_err = resolve_provider_and_key(
            dir.path(),
            Some("claude-code-cli"),
            AiWorkflow::InlineFim,
            &store,
        )
        .expect_err("CLI provider must be rejected for InlineFim in Tauri command layer");
        assert!(fim_err.message.contains("CLI"));

        // Explicit CLI provider selection for Chat succeeds without requiring an API key.
        let (chat_cfg, chat_key) = resolve_provider_and_key(
            dir.path(),
            Some("claude-code-cli"),
            AiWorkflow::Chat,
            &store,
        )
        .expect("CLI provider must resolve cleanly for Chat");
        assert_eq!(chat_cfg.kind, AiProviderKind::ClaudeCodeCli);
        assert!(chat_key.is_none());

        // Auto-selection (provider_id = None) for AgentLoop picks HTTP provider (Local Ollama when no cloud key), never CLI.
        let (auto_cfg, _) =
            resolve_provider_and_key(dir.path(), None, AiWorkflow::AgentLoop, &store)
                .expect("AgentLoop auto-resolve should fall back to Local Ollama");
        assert!(auto_cfg.kind.capabilities().supports_agent_loop);
        assert_ne!(auto_cfg.kind, AiProviderKind::ClaudeCodeCli);

        // With Anthropic key stored in secret store, AgentLoop auto-selects Anthropic HTTP provider with current catalog default model.
        store
            .set_secret("ANTHROPIC_API_KEY", "sk-ant-test-tauri-key-12345")
            .expect("store key");
        let (cloud_cfg, cloud_key) =
            resolve_provider_and_key(dir.path(), None, AiWorkflow::AgentLoop, &store)
                .expect("AgentLoop should prefer configured HTTP cloud provider");
        assert_eq!(cloud_cfg.kind, AiProviderKind::Anthropic);
        assert_eq!(cloud_cfg.model, "claude-sonnet-5-5");
        assert_eq!(cloud_key.as_deref(), Some("sk-ant-test-tauri-key-12345"));
    }

    #[tokio::test]
    async fn tauri_registry_model_discovery_returns_offline_catalog_for_cli_and_unauthenticated_http()
     {
        let dir = TempDir::new().expect("tempdir");
        let store = InMemorySecretStore::new();
        let registry = AiRuntimeRegistry::default();

        let (ant_cfg, ant_key) =
            resolve_provider_for_discovery(dir.path(), "anthropic-claude", &store)
                .expect("resolve anthropic provider");
        assert!(ant_key.is_none());
        let ant_res = registry
            .model_discovery
            .discover(&ant_cfg, ant_key.as_deref(), &registry.transport, false)
            .await;
        assert!(!ant_res.from_discovery);
        assert_eq!(ant_res.default_model, "claude-sonnet-5-5");
        assert!(ant_res.models.iter().any(|m| m.id == "claude-opus-5-5"));
        assert!(ant_res.models.iter().any(|m| m.id == "claude-fable-5-2"));

        let (cli_cfg, cli_key) =
            resolve_provider_for_discovery(dir.path(), "claude-code-cli", &store)
                .expect("resolve cli provider");
        assert!(cli_key.is_none());
        let cli_res = registry
            .model_discovery
            .discover(&cli_cfg, None, &registry.transport, false)
            .await;
        assert_eq!(cli_res.default_model, "claude-sonnet-5-5");
        assert!(!cli_res.models.is_empty());
    }

    #[tokio::test]
    async fn restricted_mode_skips_claude_cli_probe_without_poisoning_cache() {
        let trust_dir = TempDir::new().expect("trust tempdir");
        let untrusted_ws = TempDir::new().expect("workspace tempdir");
        let _trust_guard = crate::trust::TestTrustDirGuard::new(trust_dir.path());

        let state = BackendState::default();
        state.set_active_workspace_root(Some(untrusted_ws.path().to_path_buf()));

        let status = get_or_refresh_claude_auth(&state, false).await;
        assert_eq!(status.agent, CliAgentKind::ClaudeCode);
        assert!(!status.installed);
        assert!(!status.logged_in);
        assert_eq!(
            status.detail.as_deref(),
            Some("Workspace restricted; Claude CLI probe skipped")
        );
        assert!(
            state.ai_registry.cached_claude_auth.lock().await.is_none(),
            "restricted mode fallback must not poison cached_claude_auth"
        );
    }
}
