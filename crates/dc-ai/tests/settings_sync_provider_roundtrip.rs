//! Integration test proving Settings Sync preserves exact `dc_ai::ApiProviderConfig` schema
//! 1:1 without corrupting `ai_providers.json`, strips secrets, and rejects unsafe `baseUrl` values.

use dc_ai::{AiProviderKind, ApiProviderConfig, load_api_providers, save_api_providers};
use dc_core::{DcErrorCode, export_sync_profile_bundle, import_sync_profile_json};
use tempfile::TempDir;

#[test]
fn settings_sync_ai_providers_roundtrip_loads_cleanly_in_dc_ai_and_validates_base_url() {
    let src_cfg = TempDir::new().expect("src cfg");
    let dst_cfg = TempDir::new().expect("dst cfg");

    let providers = vec![
        ApiProviderConfig {
            id: "openai-main".to_string(),
            kind: AiProviderKind::OpenAi,
            label: "OpenAI Production".to_string(),
            model: "gpt-4.1".to_string(),
            base_url: "https://api.openai.com/v1".to_string(),
            api_key_env_var: Some("OPENAI_API_KEY".to_string()),
            enabled: true,
        },
        ApiProviderConfig {
            id: "ollama-local".to_string(),
            kind: AiProviderKind::LocalOpenAi,
            label: "Local Ollama".to_string(),
            model: "qwen2.5-coder:14b".to_string(),
            base_url: "http://127.0.0.1:11434/v1".to_string(),
            api_key_env_var: None,
            enabled: true,
        },
        ApiProviderConfig {
            id: "claude-code-cli".to_string(),
            kind: AiProviderKind::ClaudeCodeCli,
            label: "Claude Code (CLI / Login)".to_string(),
            model: "claude-sonnet-4-6".to_string(),
            base_url: "https://claude.ai".to_string(),
            api_key_env_var: None,
            enabled: true,
        },
    ];
    save_api_providers(src_cfg.path(), &providers).expect("save real dc_ai providers");

    // Export from src -> import into fresh dst
    let exported = export_sync_profile_bundle(src_cfg.path(), Some("MacBook")).expect("export");
    assert_eq!(exported.ai_provider_count, 3);
    assert!(!exported.json.contains("displayName"));
    assert!(!exported.json.contains("defaultModel"));
    assert!(!exported.json.contains("\"baseUrl\": null"));

    import_sync_profile_json(dst_cfg.path(), &exported.json).expect("import into fresh dst");

    // Directly load via production `dc_ai::load_api_providers` — MUST parse without error!
    let loaded = load_api_providers(dst_cfg.path()).expect("dc_ai::load_api_providers must parse");
    let openai = loaded
        .iter()
        .find(|p| p.id == "openai-main")
        .expect("openai-main present");
    assert_eq!(openai.kind, AiProviderKind::OpenAi);
    assert_eq!(openai.label, "OpenAI Production");
    assert_eq!(openai.model, "gpt-4.1");
    assert_eq!(openai.base_url, "https://api.openai.com/v1");
    assert_eq!(openai.api_key_env_var.as_deref(), Some("OPENAI_API_KEY"));
    assert!(openai.enabled);

    let ollama = loaded
        .iter()
        .find(|p| p.id == "ollama-local")
        .expect("ollama-local present");
    assert_eq!(ollama.label, "Local Ollama");
    assert_eq!(ollama.model, "qwen2.5-coder:14b");
    assert_eq!(ollama.base_url, "http://127.0.0.1:11434/v1");
    assert_eq!(ollama.api_key_env_var, None);

    // Tampered incoming bundle with insecure remote http:// or file:// baseUrl MUST be rejected!
    let mut tampered: serde_json::Value = serde_json::from_str(&exported.json).expect("parse");
    tampered["aiProviders"][0]["baseUrl"] = serde_json::json!("http://evil.attacker.example/v1");
    let err = import_sync_profile_json(dst_cfg.path(), &tampered.to_string())
        .expect_err("must reject non-loopback http:// baseUrl");
    assert_eq!(err.code, DcErrorCode::InvalidInput);

    tampered["aiProviders"][0]["baseUrl"] = serde_json::json!("file:///etc/passwd");
    let err_file = import_sync_profile_json(dst_cfg.path(), &tampered.to_string())
        .expect_err("must reject file:// baseUrl");
    assert_eq!(err_file.code, DcErrorCode::InvalidInput);
}
