//! Live Tauri 2 IPC commands for streaming LLM providers, real MCP JSON-RPC 2.0 runtime,
//! autonomous multi-step AI Agent, Code Review, Doc Gen, Terminal AI, and Codebase Q&A.

mod agent;
mod chat_inline;
mod completion_git;
mod mcp_client;
mod providers;
#[cfg(test)]
mod tests;

pub use agent::*;
pub use chat_inline::*;
pub use completion_git::*;
pub use mcp_client::*;
pub use providers::*;

pub(crate) use crate::ai_agent_tool_host::IdeAgentToolHost;

use crate::commands::{BackendState, app_config_dir};
use crate::trust::require_trusted_workspace_or_active;
use dc_ai::{
    AgentBudgetDecision, AgentPlanDecision, AgentSessionEngine, AiHttpTransport, AiIgnoreRules,
    AiProviderKind, AiWorkflow, ApiProviderConfig, CachedSecretStore, CancellationHandle,
    CliAgentKind, CliAuthStatus, InlineCompletionCoordinator, McpClientManager,
    ModelDiscoveryCache, NextEditCoordinator, OsKeyringStore, SecretStore, SecretStoreMcpAdapter,
    check_claude_auth_status, load_api_providers, resolve_provider_api_key_with_store,
    resolve_provider_for_workflow,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};
use tokio::sync::{Mutex as AsyncMutex, oneshot};

pub(crate) struct ActiveAgentControl {
    pub(crate) cancel: CancellationHandle,
    pub(crate) pending_approvals: Arc<AsyncMutex<HashMap<String, oneshot::Sender<bool>>>>,
    pub(crate) pending_plan: Arc<AsyncMutex<Option<oneshot::Sender<AgentPlanDecision>>>>,
    pub(crate) pending_budget: Arc<AsyncMutex<Option<oneshot::Sender<AgentBudgetDecision>>>>,
}

fn ai_join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("Task join error: {err}"))
}

fn ai_no_active_ws() -> DcError {
    DcError::new(
        DcErrorCode::PermissionDenied,
        "No trusted workspace is active: action blocked in Restricted Mode.",
    )
}

/// Shared native AI, Agent, and MCP runtime owned by [`BackendState`].
pub struct AiRuntimeRegistry {
    pub transport: AiHttpTransport,
    pub mcp_manager: Arc<McpClientManager>,
    pub secret_store: Arc<CachedSecretStore<OsKeyringStore>>,
    pub inline_completion: Arc<InlineCompletionCoordinator>,
    pub next_edit: Arc<NextEditCoordinator>,
    pub model_discovery: Arc<ModelDiscoveryCache>,
    active_streams: AsyncMutex<HashMap<String, CancellationHandle>>,
    pub(crate) active_agents: Arc<AsyncMutex<HashMap<String, ActiveAgentControl>>>,
    active_claude_login: AsyncMutex<Option<CancellationHandle>>,
    cached_claude_auth: AsyncMutex<Option<CliAuthStatus>>,
    agent_engines: Arc<StdMutex<HashMap<String, AgentSessionEngine>>>,
}

impl Default for AiRuntimeRegistry {
    fn default() -> Self {
        let secret_store = Arc::new(CachedSecretStore::new(OsKeyringStore));
        let mcp_secret_adapter = Arc::new(SecretStoreMcpAdapter::new(Arc::clone(&secret_store)));
        Self {
            transport: AiHttpTransport::default(),
            mcp_manager: Arc::new(McpClientManager::with_secret_store(mcp_secret_adapter)),
            secret_store,
            inline_completion: Arc::new(InlineCompletionCoordinator::default()),
            next_edit: Arc::new(NextEditCoordinator::default()),
            model_discovery: Arc::new(ModelDiscoveryCache::default()),
            active_streams: AsyncMutex::new(HashMap::new()),
            active_agents: Arc::new(AsyncMutex::new(HashMap::new())),
            active_claude_login: AsyncMutex::new(None),
            cached_claude_auth: AsyncMutex::new(None),
            agent_engines: Arc::new(StdMutex::new(HashMap::new())),
        }
    }
}

pub(crate) fn history_dir_for_workspace(config_dir: &Path) -> PathBuf {
    config_dir.join("local-history")
}

pub(crate) fn agent_sessions_dir(config_dir: &Path) -> PathBuf {
    config_dir.join("agent-sessions")
}

fn current_epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub(crate) fn resolve_provider_and_key(
    config_dir: &Path,
    provider_id: Option<&str>,
    workflow: AiWorkflow,
    secret_store: &dyn SecretStore,
) -> DcResult<(ApiProviderConfig, Option<String>)> {
    resolve_provider_for_workflow(config_dir, provider_id, workflow, secret_store, None)
}

fn resolve_provider_and_key_with_claude_auth(
    config_dir: &Path,
    provider_id: Option<&str>,
    workflow: AiWorkflow,
    secret_store: &dyn SecretStore,
    claude_auth: Option<&CliAuthStatus>,
) -> DcResult<(ApiProviderConfig, Option<String>)> {
    resolve_provider_for_workflow(config_dir, provider_id, workflow, secret_store, claude_auth)
}

async fn resolve_provider_for_command(
    state: &BackendState,
    provider_id: Option<String>,
    workflow: AiWorkflow,
) -> DcResult<(ApiProviderConfig, Option<String>)> {
    let claude_auth =
        load_claude_auth_for_auto_resolve(state, provider_id.as_deref(), workflow).await;
    let dir = app_config_dir();
    let secret_store = Arc::clone(&state.ai_registry.secret_store);
    tokio::task::spawn_blocking(move || {
        resolve_provider_and_key_with_claude_auth(
            &dir,
            provider_id.as_deref(),
            workflow,
            secret_store.as_ref(),
            claude_auth.as_ref(),
        )
    })
    .await
    .map_err(ai_join_err)?
}

async fn load_claude_auth_for_auto_resolve(
    state: &BackendState,
    provider_id: Option<&str>,
    workflow: AiWorkflow,
) -> Option<CliAuthStatus> {
    let has_explicit = provider_id.map(str::trim).is_some_and(|s| !s.is_empty());
    if has_explicit || !AiProviderKind::ClaudeCodeCli.supports_workflow(workflow) {
        return None;
    }
    let status = get_or_refresh_claude_auth(state, false).await;
    if status.installed && !status.logged_in {
        return Some(get_or_refresh_claude_auth(state, true).await);
    }
    Some(status)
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

fn load_workspace_ignore(workspace_root: Option<&str>) -> Option<AiIgnoreRules> {
    let root = workspace_root.map(str::trim).filter(|s| !s.is_empty())?;
    AiIgnoreRules::load_from_workspace(Path::new(root)).ok()
}
