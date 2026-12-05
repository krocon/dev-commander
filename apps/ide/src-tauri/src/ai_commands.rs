//! Live Tauri 2 IPC commands for streaming LLM providers, real MCP JSON-RPC 2.0 runtime,
//! autonomous multi-step AI Agent, Code Review, Doc Gen, Terminal AI, and Codebase Q&A.

use crate::commands::{BackendState, ensure_workspace_trusted, resolve_config_dir};
use dc_ai::{
    AgentApprovalPolicy, AgentCheckpoint, AgentEvent, AgentSessionEngine, AiChangeSet,
    AiChatRequest, AiCodeReviewFinding, AiHttpTransport, AiIgnoreRules, AiProviderKind,
    AiStreamChunk, AiStreamResult, ApiProviderConfig, AsyncToolApprover, CancellationHandle,
    ChatMessage, CodebaseQaAnswer, ContextBundle, InlineCodeResult, LiveAgentSessionResult,
    McpClientManager, McpResourceContent, McpResourceInfo, McpServerStatus, McpToolCallResult,
    McpToolInfo, ProviderCredentialStatus, TerminalAiSuggestion, answer_codebase_question_live,
    generate_doc_comment_live, generate_inline_code_live, load_api_providers, load_mcp_servers,
    provider_credential_statuses, resolve_provider_api_key, run_ai_code_review_live,
    run_live_agent_session, save_api_providers, suggest_terminal_command_live,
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
    active_streams: AsyncMutex<HashMap<String, CancellationHandle>>,
    active_agents: AsyncMutex<HashMap<String, ActiveAgentControl>>,
    agent_engines: StdMutex<HashMap<String, AgentSessionEngine>>,
}

impl Default for AiRuntimeRegistry {
    fn default() -> Self {
        Self {
            transport: AiHttpTransport::default(),
            mcp_manager: Arc::new(McpClientManager::new()),
            active_streams: AsyncMutex::new(HashMap::new()),
            active_agents: AsyncMutex::new(HashMap::new()),
            agent_engines: StdMutex::new(HashMap::new()),
        }
    }
}

fn history_dir_for_workspace(config_dir: &Path) -> PathBuf {
    config_dir.join("local-history")
}

fn is_workspace_trusted_bool(workspace_root: &Path, config_dir: Option<&str>) -> bool {
    ensure_workspace_trusted(workspace_root, config_dir).is_ok()
}

fn resolve_provider_and_key(
    config_dir: &Path,
    provider_id: Option<&str>,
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
        // Pick the first enabled provider that has live credentials (preferring cloud with key, then local Ollama).
        providers
            .iter()
            .find(|p| {
                p.enabled
                    && p.kind != AiProviderKind::LocalOpenAi
                    && resolve_provider_api_key(p).is_some()
            })
            .or_else(|| {
                providers
                    .iter()
                    .find(|p| p.enabled && p.kind == AiProviderKind::LocalOpenAi)
            })
            .cloned()
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::PermissionDenied,
                    "No AI provider configured. Set ANTHROPIC_API_KEY, OPENAI_API_KEY, or GEMINI_API_KEY, or enable Local Ollama.",
                )
            })?
    };

    chosen.validate()?;
    let key = resolve_provider_api_key(&chosen);
    if chosen.kind != AiProviderKind::LocalOpenAi && key.is_none() {
        let env_hint = chosen.api_key_env_var.as_deref().unwrap_or("API_KEY");
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "No API key found for {} ({}). Set environment variable {} or switch to Local Ollama / CLI Agent.",
                chosen.label, chosen.model, env_hint
            ),
        ));
    }
    Ok((chosen, key))
}

fn parse_approval_policy(raw: &str) -> AgentApprovalPolicy {
    match raw.trim() {
        "askEvery" | "askBeforeEveryEditAndCommand" => {
            AgentApprovalPolicy::AskBeforeEveryEditAndCommand
        }
        "supervisedWorkspace" | "supervisedWorkspaceOnly" => {
            AgentApprovalPolicy::SupervisedWorkspaceOnly
        }
        _ => AgentApprovalPolicy::AutoApproveSafeAskCommands,
    }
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
    let output = std::process::Command::new("git")
        .args(args)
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
    config_dir: Option<String>,
) -> DcResult<Vec<ProviderCredentialStatus>> {
    let dir = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || {
        let providers = load_api_providers(&dir)?;
        Ok(provider_credential_statuses(&providers))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))?
}

#[tauri::command]
pub async fn ai_save_providers(
    providers: Vec<ApiProviderConfig>,
    config_dir: Option<String>,
) -> DcResult<Vec<ProviderCredentialStatus>> {
    let dir = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || {
        save_api_providers(&dir, &providers)?;
        Ok(provider_credential_statuses(&providers))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))?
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
    config_dir: Option<String>,
    on_chunk: Channel<AiStreamChunk>,
    state: State<'_, BackendState>,
) -> DcResult<AiStreamResult> {
    let dir = resolve_config_dir(config_dir);
    let (provider_cfg, api_key) = resolve_provider_and_key(&dir, Some(&provider_id))?;
    let ignore_rules = load_workspace_ignore(workspace_root.as_deref());
    let cancel = CancellationHandle::new();

    state
        .ai_registry
        .active_streams
        .lock()
        .await
        .insert(stream_id.clone(), cancel.clone());

    let request = AiChatRequest {
        model,
        system_prompt: Some(
            "You are Dev Commander AI, a precise software engineering assistant.".to_string(),
        ),
        messages,
        context,
        max_tokens: Some(4096),
        temperature: Some(0.2),
        stream: true,
    };

    let result = state
        .ai_registry
        .transport
        .stream_chat(
            &provider_cfg,
            &request,
            api_key.as_deref(),
            ignore_rules.as_ref(),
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
    config_dir: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<InlineCodeResult> {
    let dir = resolve_config_dir(config_dir);
    let (provider_cfg, api_key) = resolve_provider_and_key(&dir, Some(&provider_id))?;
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
    max_tokens: Option<usize>,
    config_dir: Option<String>,
    on_event: Channel<AgentEvent>,
    state: State<'_, BackendState>,
) -> DcResult<LiveAgentSessionResult> {
    let dir = resolve_config_dir(config_dir.clone());
    let (mut provider_cfg, api_key) = resolve_provider_and_key(&dir, provider_id.as_deref())?;
    if let Some(m) = model.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        provider_cfg.model = m.to_string();
    }

    let ws_path = PathBuf::from(&workspace_root);
    let trusted = is_workspace_trusted_bool(&ws_path, config_dir.as_deref());
    let policy = parse_approval_policy(&approval_policy);
    let hist_dir = history_dir_for_workspace(&dir);
    let engine = AgentSessionEngine::new(&ws_path, &hist_dir, trusted, policy)?;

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
    config_dir: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<AgentCheckpoint> {
    let ws_path = PathBuf::from(&workspace_root);
    ensure_workspace_trusted(&ws_path, config_dir.as_deref())?;
    let dir = resolve_config_dir(config_dir);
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
            AgentApprovalPolicy::SupervisedWorkspaceOnly,
        )?),
    };
    engine.apply_change_set(&mut change_set, checkpoint_label.as_deref())
}

#[tauri::command]
pub async fn ai_agent_restore_checkpoint(
    workspace_root: String,
    checkpoint_id: String,
    config_dir: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<usize> {
    let ws_path = PathBuf::from(&workspace_root);
    ensure_workspace_trusted(&ws_path, config_dir.as_deref())?;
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
    config_dir: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<AiCodeReviewFinding>> {
    let dir = resolve_config_dir(config_dir);
    let (provider_cfg, api_key) = resolve_provider_and_key(&dir, provider_id.as_deref())?;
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
    config_dir: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<String> {
    let dir = resolve_config_dir(config_dir);
    let (provider_cfg, api_key) = resolve_provider_and_key(&dir, provider_id.as_deref())?;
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
    config_dir: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<TerminalAiSuggestion> {
    let dir = resolve_config_dir(config_dir);
    let (provider_cfg, api_key) = resolve_provider_and_key(&dir, provider_id.as_deref())?;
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
    config_dir: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<CodebaseQaAnswer> {
    let dir = resolve_config_dir(config_dir);
    let (provider_cfg, api_key) = resolve_provider_and_key(&dir, provider_id.as_deref())?;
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
    config_dir: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<McpServerStatus> {
    let dir = resolve_config_dir(config_dir.clone());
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
    let ws_path = PathBuf::from(&workspace_root);
    let trusted = is_workspace_trusted_bool(&ws_path, config_dir.as_deref());
    state
        .ai_registry
        .mcp_manager
        .start_server(&cfg, &ws_path, trusted)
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
    config_dir: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<McpToolCallResult> {
    ensure_workspace_trusted(Path::new(&workspace_root), config_dir.as_deref())?;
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
    config_dir: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<McpResourceContent> {
    ensure_workspace_trusted(Path::new(&workspace_root), config_dir.as_deref())?;
    state
        .ai_registry
        .mcp_manager
        .read_resource(&server_id, &uri)
        .await
}
