use super::ai::{
    ai_git_suggest_merge_resolution, resolve_standalone_git_ai_provider_with_store,
    resolve_standalone_git_ai_provider_with_store_and_auth,
};
use crate::TestTrustDirGuard;
use dc_core::DcErrorCode;
use tempfile::TempDir;

#[tokio::test]
async fn merge_resolution_fails_closed_when_repo_path_is_none_or_empty() {
    let trust_dir = TempDir::new().expect("temp trust dir");
    let _guard = TestTrustDirGuard::new(trust_dir.path());

    let err_none = ai_git_suggest_merge_resolution(
        None,
        "src/conflict.ts".to_string(),
        "base".to_string(),
        "left".to_string(),
        "right".to_string(),
        None,
        None,
    )
    .await
    .expect_err("repo_path: None must fail closed with PermissionDenied");
    assert_eq!(err_none.code, DcErrorCode::PermissionDenied);

    let err_empty = ai_git_suggest_merge_resolution(
        Some("   ".to_string()),
        "src/conflict.ts".to_string(),
        "base".to_string(),
        "left".to_string(),
        "right".to_string(),
        None,
        None,
    )
    .await
    .expect_err("empty repo_path must fail closed with PermissionDenied");
    assert_eq!(err_empty.code, DcErrorCode::PermissionDenied);
}

#[test]
fn standalone_provider_resolution_validates_explicit_provider_id_and_credentials() {
    let cfg_dir = TempDir::new().expect("temp cfg dir");
    let store = dc_ai::InMemorySecretStore::new();

    // Unknown explicit provider_id -> NotFound
    let missing = resolve_standalone_git_ai_provider_with_store(
        cfg_dir.path(),
        Some("does-not-exist"),
        dc_ai::AiWorkflow::GitWorkflow,
        &store,
    )
    .expect_err("unknown provider_id must fail");
    assert_eq!(missing.code, DcErrorCode::NotFound);

    // Explicit cloud provider without API key -> PermissionDenied (never skips key check!)
    let providers = vec![dc_ai::ApiProviderConfig {
        id: "cloud-no-key".to_string(),
        kind: dc_ai::AiProviderKind::OpenAi,
        label: "OpenAI Missing Key".to_string(),
        model: "gpt-4.1-mini".to_string(),
        base_url: "https://api.openai.com/v1".to_string(),
        api_key_env_var: Some("DC_BRIDGE_TEST_UNSET_KEY_999".to_string()),
        enabled: true,
    }];
    dc_ai::save_api_providers(cfg_dir.path(), &providers).expect("save providers");

    let no_key = resolve_standalone_git_ai_provider_with_store(
        cfg_dir.path(),
        Some("cloud-no-key"),
        dc_ai::AiWorkflow::GitWorkflow,
        &store,
    )
    .expect_err("explicit cloud provider without key must fail");
    assert_eq!(no_key.code, DcErrorCode::PermissionDenied);

    // Explicit provider with invalid base_url (e.g. non-HTTP scheme) -> InvalidInput via validate()
    let bad_json = serde_json::json!([
        {
            "id": "bad-url",
            "kind": "openAi",
            "label": "Bad URL",
            "model": "gpt-4.1-mini",
            "baseUrl": "file:///etc/passwd",
            "apiKeyEnvVar": "DC_BRIDGE_TEST_UNSET_KEY_999",
            "enabled": true
        }
    ]);
    std::fs::write(
        cfg_dir.path().join("ai_providers.json"),
        serde_json::to_string_pretty(&bad_json).expect("json"),
    )
    .expect("write bad providers");

    let invalid = resolve_standalone_git_ai_provider_with_store(
        cfg_dir.path(),
        Some("bad-url"),
        dc_ai::AiWorkflow::GitWorkflow,
        &store,
    )
    .expect_err("explicit provider with invalid URL must fail validate()");
    assert_eq!(invalid.code, DcErrorCode::InvalidInput);
}

#[test]
fn standalone_provider_resolution_auto_selects_logged_in_claude_cli_over_ollama() {
    let cfg_dir = TempDir::new().expect("temp cfg dir");
    let store = dc_ai::InMemorySecretStore::new();
    let providers = vec![
        dc_ai::default_claude_code_cli_provider(),
        dc_ai::ApiProviderConfig {
            id: "openai-gpt".to_string(),
            kind: dc_ai::AiProviderKind::OpenAi,
            label: "OpenAI".to_string(),
            model: "gpt-6.2-sol".to_string(),
            base_url: "https://api.openai.com".to_string(),
            api_key_env_var: Some("DC_BRIDGE_TEST_UNSET_OPENAI_999".to_string()),
            enabled: true,
        },
        dc_ai::ApiProviderConfig {
            id: "local-ollama".to_string(),
            kind: dc_ai::AiProviderKind::LocalOpenAi,
            label: "Local Ollama".to_string(),
            model: "qwen2.5-coder:14b".to_string(),
            base_url: "http://127.0.0.1:11434".to_string(),
            api_key_env_var: None,
            enabled: true,
        },
    ];
    dc_ai::save_api_providers(cfg_dir.path(), &providers).expect("save providers");

    let logged_in = dc_ai::CliAuthStatus {
        agent: dc_ai::CliAgentKind::ClaudeCode,
        installed: true,
        logged_in: true,
        auth_method: Some("claude.ai".to_string()),
        account_label: Some("dev@example.com".to_string()),
        subscription: Some("pro".to_string()),
        detail: None,
    };

    let (cfg, key) = resolve_standalone_git_ai_provider_with_store_and_auth(
        cfg_dir.path(),
        None,
        dc_ai::AiWorkflow::GitWorkflow,
        &store,
        Some(&logged_in),
    )
    .expect("standalone git AI must select logged-in Claude CLI");
    assert_eq!(cfg.id, "claude-code-cli");
    assert_eq!(cfg.kind, dc_ai::AiProviderKind::ClaudeCodeCli);
    assert!(key.is_none());
}
