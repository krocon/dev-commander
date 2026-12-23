use super::{
    AiRuntimeRegistry, get_or_refresh_claude_auth, resolve_provider_and_key,
    resolve_provider_and_key_with_claude_auth, resolve_provider_for_discovery,
};
use crate::commands::BackendState;
use dc_ai::{
    AiProviderKind, AiWorkflow, ApiProviderConfig, CliAgentKind, CliAuthStatus,
    InMemorySecretStore, SecretStore, save_api_providers,
};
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
    let (auto_cfg, _) = resolve_provider_and_key(dir.path(), None, AiWorkflow::AgentLoop, &store)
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

#[test]
fn tauri_resolve_provider_auto_picks_logged_in_claude_cli_for_git_workflows() {
    let dir = TempDir::new().expect("tempdir");
    let store = InMemorySecretStore::new();
    let providers = vec![
        dc_ai::default_claude_code_cli_provider(),
        ApiProviderConfig {
            id: "anthropic-claude".to_string(),
            kind: AiProviderKind::Anthropic,
            label: "Anthropic Claude".to_string(),
            model: "claude-sonnet-5-5".to_string(),
            base_url: "https://api.anthropic.com".to_string(),
            api_key_env_var: Some("DC_TAURI_TEST_UNSET_ANTHROPIC_KEY".to_string()),
            enabled: true,
        },
        ApiProviderConfig {
            id: "local-ollama".to_string(),
            kind: AiProviderKind::LocalOpenAi,
            label: "Local Ollama".to_string(),
            model: "qwen2.5-coder:14b".to_string(),
            base_url: "http://127.0.0.1:11434".to_string(),
            api_key_env_var: None,
            enabled: true,
        },
    ];
    save_api_providers(dir.path(), &providers).expect("save providers");

    let claude_auth = CliAuthStatus {
        agent: CliAgentKind::ClaudeCode,
        installed: true,
        logged_in: true,
        auth_method: Some("claude.ai".to_string()),
        account_label: Some("dev@example.com".to_string()),
        subscription: Some("max".to_string()),
        detail: None,
    };

    let (git_cfg, git_key) = resolve_provider_and_key_with_claude_auth(
        dir.path(),
        None,
        AiWorkflow::GitWorkflow,
        &store,
        Some(&claude_auth),
    )
    .expect("GitWorkflow must select logged-in Claude Code CLI");
    assert_eq!(git_cfg.id, "claude-code-cli");
    assert_eq!(git_cfg.kind, AiProviderKind::ClaudeCodeCli);
    assert!(git_key.is_none());

    let (agent_cfg, _) = resolve_provider_and_key_with_claude_auth(
        dir.path(),
        None,
        AiWorkflow::AgentLoop,
        &store,
        Some(&claude_auth),
    )
    .expect("AgentLoop must never pick Claude Code CLI");
    assert_eq!(agent_cfg.kind, AiProviderKind::LocalOpenAi);
}

#[tokio::test]
async fn tauri_registry_model_discovery_returns_offline_catalog_for_cli_and_unauthenticated_http() {
    let dir = TempDir::new().expect("tempdir");
    let store = InMemorySecretStore::new();
    let registry = AiRuntimeRegistry::default();

    let (ant_cfg, ant_key) = resolve_provider_for_discovery(dir.path(), "anthropic-claude", &store)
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

    let (cli_cfg, cli_key) = resolve_provider_for_discovery(dir.path(), "claude-code-cli", &store)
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
