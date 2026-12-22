use super::{AI_PROVIDERS_FILE_NAME, MAX_RULE_FILE_BYTES, PROJECT_RULE_FILES};
use crate::catalog::embedded_model_catalog;
use crate::claude_cli::{CliAuthStatus, resolve_cli_binary};
use crate::credentials::SecretStore;
use crate::models::{
    AiProviderKind, AiUsageMetrics, AiWorkflow, ApiProviderConfig, CliAgentKind, CliAgentProfile,
    ContextBundle, ContextItem, ContextItemKind, ProviderCredentialStatus, QuickAiActionKind,
    unsupported_workflow_error,
};
use dc_core::{
    DcError, DcErrorCode, DcResult, atomic_write_json, read_json_optional, read_text_preview,
};
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::path::Path;

/// Estimates USD cost strictly from the versioned model catalog (zero substring guessing).
///
/// Returns `None` for any model not present in `crates/dc-ai/data/model-catalog.json`.
pub fn estimate_cost_usd(
    model: &str,
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
) -> Option<f64> {
    let usage = AiUsageMetrics {
        input_tokens,
        output_tokens,
        ..AiUsageMetrics::default()
    };
    embedded_model_catalog().estimate_cost_for_usage(None, model, &usage)
}

/// Estimates USD cost from full usage metrics (including cache read/write & thinking tokens)
/// strictly via the versioned model catalog.
pub fn estimate_cost_for_usage(
    kind: Option<AiProviderKind>,
    model: &str,
    usage: &AiUsageMetrics,
) -> Option<f64> {
    embedded_model_catalog().estimate_cost_for_usage(kind, model, usage)
}

/// Built-in provider descriptor for locally authenticated Claude Code CLI (`claude auth login`).
pub fn default_claude_code_cli_provider() -> ApiProviderConfig {
    let catalog = embedded_model_catalog();
    ApiProviderConfig {
        id: "claude-code-cli".to_string(),
        kind: AiProviderKind::ClaudeCodeCli,
        label: "Claude Code (CLI / Login)".to_string(),
        model: catalog
            .default_model_for(AiProviderKind::ClaudeCodeCli)
            .to_string(),
        base_url: "https://claude.ai".to_string(),
        api_key_env_var: None,
        enabled: true,
    }
}

/// Loads persisted API provider configs from `<config_dir>/ai_providers.json`, falling back to
/// [`default_api_providers`] if no file exists yet. Automatically merges the built-in
/// `claude-code-cli` entry into legacy config files so existing installations see it immediately.
/// Never stores or reads plaintext API keys.
pub fn load_api_providers(config_dir: &Path) -> DcResult<Vec<ApiProviderConfig>> {
    let target = config_dir.join(AI_PROVIDERS_FILE_NAME);
    let stored: Option<Vec<ApiProviderConfig>> = read_json_optional(&target)?;
    match stored {
        Some(mut list) if !list.is_empty() => {
            if !list
                .iter()
                .any(|p| p.kind == AiProviderKind::ClaudeCodeCli || p.id == "claude-code-cli")
            {
                list.insert(0, default_claude_code_cli_provider());
            }
            Ok(list)
        }
        _ => Ok(default_api_providers()),
    }
}

/// Reads the persisted Settings > Tools `languagesAndTools.aiDefaultProvider` preference
/// (`"claude-code"`, `"gemini-cli"`, or `"codex"`) from `<config_dir>/ide_settings.json`.
pub fn load_default_ai_provider_setting(config_dir: &Path) -> Option<String> {
    let settings_path = config_dir.join("ide_settings.json");
    let doc: serde_json::Value = read_json_optional(&settings_path).ok().flatten()?;
    doc.get("languagesAndTools")
        .and_then(|section| section.get("aiDefaultProvider"))
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

fn preferred_provider_kinds_for_setting(setting: &str) -> &'static [AiProviderKind] {
    match setting.trim() {
        "claude-code" => &[AiProviderKind::ClaudeCodeCli, AiProviderKind::Anthropic],
        "gemini-cli" => &[AiProviderKind::Gemini],
        "codex" => &[AiProviderKind::OpenAi],
        _ => &[],
    }
}

/// Resolves the effective AI provider and optional API key for a given [`AiWorkflow`].
///
/// When `provider_id` is omitted or blank, auto-selection honors:
/// 1. The user's persisted `languagesAndTools.aiDefaultProvider` preference when ready and
///    compatible with `workflow` (including an authenticated Claude Code CLI session).
/// 2. Any enabled cloud HTTP provider compatible with `workflow` that has credentials.
/// 3. An enabled, authenticated Claude Code CLI provider when `workflow` supports CLI execution.
/// 4. Local OpenAI-compatible runtime (`LocalOpenAi` / Ollama) as the final fallback.
pub fn resolve_provider_for_workflow(
    config_dir: &Path,
    provider_id: Option<&str>,
    workflow: AiWorkflow,
    secret_store: &dyn SecretStore,
    claude_auth: Option<&CliAuthStatus>,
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
        let claude_cli_ready =
            claude_auth.is_some_and(|status| status.installed && status.logged_in);
        let is_non_local_ready = |p: &ApiProviderConfig| -> bool {
            if !p.enabled || !p.kind.supports_workflow(workflow) {
                return false;
            }
            match p.kind {
                AiProviderKind::ClaudeCodeCli => claude_cli_ready,
                AiProviderKind::LocalOpenAi => false,
                AiProviderKind::Anthropic | AiProviderKind::OpenAi | AiProviderKind::Gemini => {
                    resolve_provider_api_key_with_store(p, secret_store).is_some()
                }
            }
        };

        let preferred = load_default_ai_provider_setting(config_dir).and_then(|setting| {
            preferred_provider_kinds_for_setting(&setting)
                .iter()
                .find_map(|kind| {
                    providers
                        .iter()
                        .find(|p| p.kind == *kind && is_non_local_ready(p))
                })
        });

        preferred
            .or_else(|| {
                providers.iter().find(|p| {
                    p.enabled
                        && p.kind.supports_workflow(workflow)
                        && p.kind.capabilities().supports_http_chat
                        && p.kind != AiProviderKind::LocalOpenAi
                        && resolve_provider_api_key_with_store(p, secret_store).is_some()
                })
            })
            .or_else(|| {
                providers.iter().find(|p| {
                    p.enabled
                        && p.kind.supports_workflow(workflow)
                        && p.kind == AiProviderKind::ClaudeCodeCli
                        && claude_cli_ready
                })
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
                    "No compatible AI provider configured. Sign in with Claude Code, save an API key in Keychain, set ANTHROPIC_API_KEY / OPENAI_API_KEY / GEMINI_API_KEY, or enable Local Ollama.",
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

/// Validates and atomically persists API provider configs to `<config_dir>/ai_providers.json`.
/// Rejects any raw secret accidentally entered in `api_key_env_var` or `base_url`.
pub fn save_api_providers(config_dir: &Path, providers: &[ApiProviderConfig]) -> DcResult<()> {
    for cfg in providers {
        cfg.validate()?;
    }
    let target = config_dir.join(AI_PROVIDERS_FILE_NAME);
    atomic_write_json(&target, &providers)
}

/// Resolves a provider's API key securely from its configured environment variable (never persisted).
pub fn resolve_provider_api_key(config: &ApiProviderConfig) -> Option<String> {
    let env_name = config.api_key_env_var.as_deref()?.trim();
    if env_name.is_empty() {
        return None;
    }
    std::env::var(env_name)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// Resolves a provider's API key from environment variable first, then from the provided OS keyring
/// `SecretStore`. Returns `(secret, credential_source)` where source is `env:<VAR>` or `keyring:<VAR>`.
pub fn resolve_provider_api_key_with_store(
    config: &ApiProviderConfig,
    store: &dyn SecretStore,
) -> Option<(String, String)> {
    let env_name = config.api_key_env_var.as_deref()?.trim();
    if env_name.is_empty() {
        return None;
    }
    if let Ok(val) = std::env::var(env_name) {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return Some((trimmed.to_string(), format!("env:{env_name}")));
        }
    }
    if let Ok(Some(val)) = store.get_secret(env_name) {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return Some((trimmed.to_string(), format!("keyring:{env_name}")));
        }
    }
    None
}

/// Computes non-sensitive credential readiness status for every configured API provider using
/// environment variables only (deterministic for pure unit tests).
pub fn provider_credential_statuses(
    providers: &[ApiProviderConfig],
) -> Vec<ProviderCredentialStatus> {
    providers
        .iter()
        .map(|cfg| {
            let (has_credentials, credential_source) = match cfg.kind {
                AiProviderKind::ClaudeCodeCli => (false, "claude-login-required".to_string()),
                AiProviderKind::LocalOpenAi => {
                    if let Some(env_var) = cfg.api_key_env_var.as_deref()
                        && resolve_provider_api_key(cfg).is_some()
                    {
                        (true, format!("env:{env_var}"))
                    } else {
                        (true, "local-no-key".to_string())
                    }
                }
                _ => match cfg.api_key_env_var.as_deref() {
                    Some(env_var) if resolve_provider_api_key(cfg).is_some() => {
                        (true, format!("env:{env_var}"))
                    }
                    Some(env_var) => (false, format!("missing:{env_var}")),
                    None => (false, "missing".to_string()),
                },
            };
            let ready = cfg.enabled && has_credentials && cfg.validate().is_ok();
            ProviderCredentialStatus {
                id: cfg.id.clone(),
                kind: cfg.kind,
                label: cfg.label.clone(),
                model: cfg.model.clone(),
                base_url: cfg.base_url.clone(),
                api_key_env_var: cfg.api_key_env_var.clone(),
                enabled: cfg.enabled,
                has_credentials,
                ready,
                credential_source,
                capabilities: cfg.kind.capabilities(),
            }
        })
        .collect()
}

/// Computes non-sensitive credential readiness status combining environment variables,
/// the OS keyring `SecretStore`, and the live Claude Code CLI authentication status.
pub fn provider_credential_statuses_with_store(
    providers: &[ApiProviderConfig],
    store: &dyn SecretStore,
    claude_auth: Option<&CliAuthStatus>,
) -> Vec<ProviderCredentialStatus> {
    providers
        .iter()
        .map(|cfg| {
            let (has_credentials, credential_source) = match cfg.kind {
                AiProviderKind::ClaudeCodeCli => match claude_auth {
                    Some(status) => (
                        status.installed && status.logged_in,
                        status.display_credential_source(),
                    ),
                    None => (false, "claude-login-required".to_string()),
                },
                AiProviderKind::LocalOpenAi => {
                    if let Some((_, source)) = resolve_provider_api_key_with_store(cfg, store) {
                        (true, source)
                    } else {
                        (true, "local-no-key".to_string())
                    }
                }
                _ => {
                    if let Some((_, source)) = resolve_provider_api_key_with_store(cfg, store) {
                        (true, source)
                    } else if let Some(env_var) = cfg.api_key_env_var.as_deref() {
                        (false, format!("missing:{env_var}"))
                    } else {
                        (false, "missing".to_string())
                    }
                }
            };
            let ready = cfg.enabled && has_credentials && cfg.validate().is_ok();
            ProviderCredentialStatus {
                id: cfg.id.clone(),
                kind: cfg.kind,
                label: cfg.label.clone(),
                model: cfg.model.clone(),
                base_url: cfg.base_url.clone(),
                api_key_env_var: cfg.api_key_env_var.clone(),
                enabled: cfg.enabled,
                has_credentials,
                ready,
                credential_source,
                capabilities: cfg.kind.capabilities(),
            }
        })
        .collect()
}

/// Built-in default API provider configurations (zero raw API keys; model IDs come exclusively
/// from `crates/dc-ai/data/model-catalog.json`).
pub fn default_api_providers() -> Vec<ApiProviderConfig> {
    let catalog = embedded_model_catalog();
    vec![
        default_claude_code_cli_provider(),
        ApiProviderConfig {
            id: "anthropic-claude".to_string(),
            kind: AiProviderKind::Anthropic,
            label: "Anthropic Claude".to_string(),
            model: catalog
                .default_model_for(AiProviderKind::Anthropic)
                .to_string(),
            base_url: "https://api.anthropic.com".to_string(),
            api_key_env_var: Some("ANTHROPIC_API_KEY".to_string()),
            enabled: true,
        },
        ApiProviderConfig {
            id: "openai-gpt".to_string(),
            kind: AiProviderKind::OpenAi,
            label: "OpenAI ChatGPT / Codex".to_string(),
            model: catalog
                .default_model_for(AiProviderKind::OpenAi)
                .to_string(),
            base_url: "https://api.openai.com".to_string(),
            api_key_env_var: Some("OPENAI_API_KEY".to_string()),
            enabled: true,
        },
        ApiProviderConfig {
            id: "google-gemini".to_string(),
            kind: AiProviderKind::Gemini,
            label: "Google Gemini".to_string(),
            model: catalog
                .default_model_for(AiProviderKind::Gemini)
                .to_string(),
            base_url: "https://generativelanguage.googleapis.com".to_string(),
            api_key_env_var: Some("GEMINI_API_KEY".to_string()),
            enabled: true,
        },
        ApiProviderConfig {
            id: "local-ollama".to_string(),
            kind: AiProviderKind::LocalOpenAi,
            label: "Local Ollama".to_string(),
            model: catalog
                .default_model_for(AiProviderKind::LocalOpenAi)
                .to_string(),
            base_url: "http://127.0.0.1:11434".to_string(),
            api_key_env_var: None,
            enabled: true,
        },
    ]
}

/// Execution mode for launching a local CLI coding agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CliAgentMode {
    Interactive,
    HeadlessJson,
}

/// Constructed command invocation for a CLI coding agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CliAgentCommand {
    pub program: String,
    pub args: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
}

/// Returns the default CLI agent profile definitions before `PATH` probing.
pub fn default_cli_agent_profiles() -> Vec<CliAgentProfile> {
    vec![
        CliAgentProfile {
            id: "cli-claude-code".to_string(),
            kind: CliAgentKind::ClaudeCode,
            label: "Claude Code".to_string(),
            binary: "claude".to_string(),
            default_args: Vec::new(),
            available: false,
        },
        CliAgentProfile {
            id: "cli-gemini".to_string(),
            kind: CliAgentKind::GeminiCli,
            label: "Gemini CLI".to_string(),
            binary: "gemini".to_string(),
            default_args: Vec::new(),
            available: false,
        },
        CliAgentProfile {
            id: "cli-codex".to_string(),
            kind: CliAgentKind::CodexCli,
            label: "Codex CLI".to_string(),
            binary: "codex".to_string(),
            default_args: Vec::new(),
            available: false,
        },
    ]
}

/// Detects locally installed CLI agents (`claude`, `gemini`, `codex`) using `PATH` plus common
/// user-local install paths (so Finder-launched desktop bundles also find `~/.local/bin/claude`).
pub fn detect_cli_agents() -> Vec<CliAgentProfile> {
    let mut profiles = default_cli_agent_profiles();
    for profile in &mut profiles {
        profile.available = resolve_cli_binary(&profile.binary).is_some();
    }
    profiles
}

/// Detects CLI agents using an explicit `PATH` value (deterministic for unit tests).
pub fn detect_cli_agents_in_path(path_var: Option<&OsStr>) -> Vec<CliAgentProfile> {
    let mut profiles = default_cli_agent_profiles();
    for profile in &mut profiles {
        profile.available = find_executable_in_path(&profile.binary, path_var);
    }
    profiles
}

fn find_executable_in_path(binary: &str, path_var: Option<&OsStr>) -> bool {
    let Some(paths) = path_var else {
        return false;
    };
    for dir in std::env::split_paths(paths) {
        if is_executable_in_dir(&dir, binary) {
            return true;
        }
    }
    false
}

#[cfg(unix)]
fn is_executable_in_dir(dir: &Path, binary: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;

    let candidate = dir.join(binary);
    let Ok(meta) = std::fs::metadata(&candidate) else {
        return false;
    };
    meta.is_file() && (meta.permissions().mode() & 0o111 != 0)
}

#[cfg(windows)]
fn is_executable_in_dir(dir: &Path, binary: &str) -> bool {
    let direct = dir.join(binary);
    if direct.is_file() {
        return true;
    }
    const EXTS: &[&str] = &["exe", "cmd", "bat", "com"];
    for ext in EXTS {
        let candidate = dir.join(format!("{binary}.{ext}"));
        if candidate.is_file() {
            return true;
        }
    }
    false
}

/// Builds the command and arguments to run a CLI agent interactively or in headless JSON mode.
pub fn build_cli_agent_command(
    profile: &CliAgentProfile,
    mode: CliAgentMode,
    prompt: Option<&str>,
    workspace_root: Option<&Path>,
) -> DcResult<CliAgentCommand> {
    if profile.binary.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "CLI agent binary must not be empty",
        ));
    }

    let mut args = profile.default_args.clone();
    match mode {
        CliAgentMode::Interactive => {
            if let Some(p) = prompt.map(str::trim).filter(|s| !s.is_empty()) {
                args.push(p.to_string());
            }
        }
        CliAgentMode::HeadlessJson => {
            let prompt_text = prompt
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    DcError::new(
                        DcErrorCode::InvalidInput,
                        "Headless CLI agent execution requires a non-empty prompt",
                    )
                })?;

            match profile.kind {
                CliAgentKind::ClaudeCode => {
                    args.push("-p".to_string());
                    args.push(prompt_text.to_string());
                    args.push("--output-format".to_string());
                    args.push("stream-json".to_string());
                    args.push("--verbose".to_string());
                }
                CliAgentKind::GeminiCli => {
                    args.push("-p".to_string());
                    args.push(prompt_text.to_string());
                    args.push("--output-format".to_string());
                    args.push("stream-json".to_string());
                }
                CliAgentKind::CodexCli => {
                    args.push("exec".to_string());
                    args.push("--json".to_string());
                    args.push(prompt_text.to_string());
                }
            }
        }
    }

    Ok(CliAgentCommand {
        program: profile.binary.clone(),
        args,
        cwd: workspace_root.map(|p| p.to_string_lossy().into_owned()),
    })
}

/// Discovers `AGENTS.md`, `CLAUDE.md`, and `GEMINI.md` at `workspace_root` into a transparent `ContextBundle`.
pub fn collect_project_rule_files(workspace_root: &Path) -> DcResult<ContextBundle> {
    if !workspace_root.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace root does not exist",
            workspace_root,
        ));
    }
    if !workspace_root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Workspace root is not a directory",
            workspace_root,
        ));
    }

    let mut bundle = ContextBundle::default();
    for file_name in PROJECT_RULE_FILES {
        let candidate = workspace_root.join(file_name);
        if !candidate.is_file() {
            continue;
        }
        let preview = read_text_preview(&candidate, Some(MAX_RULE_FILE_BYTES))?;
        if preview.is_binary {
            continue;
        }
        let id = format!("rule-{}", file_name.to_ascii_lowercase().replace('.', "-"));
        let item = ContextItem::new(
            id,
            ContextItemKind::ProjectRules,
            format!("@{file_name}"),
            Some(preview.path),
            preview.content,
            true,
        );
        bundle.add_item(item);
    }

    Ok(bundle)
}

/// Builds a deterministic prompt string for IDE Quick AI actions.
pub fn build_quick_action_prompt(
    action: QuickAiActionKind,
    code_or_input: &str,
    language: Option<&str>,
    extra_instruction: Option<&str>,
) -> String {
    let lang = language.unwrap_or("").trim();
    let fenced = format!("```{lang}\n{code_or_input}\n```");
    let extra = extra_instruction
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("\n\nAdditional context:\n{s}"))
        .unwrap_or_default();

    match action {
        QuickAiActionKind::ExplainCode => {
            format!(
                "Explain the following code concisely, highlighting control flow, edge cases, and potential pitfalls:\n\n{fenced}{extra}"
            )
        }
        QuickAiActionKind::FixDiagnostic => {
            format!(
                "Fix the reported diagnostic/compiler error in the following code and return a minimal corrected version:\n\n{fenced}{extra}"
            )
        }
        QuickAiActionKind::GenerateUnitTests => {
            format!(
                "Generate comprehensive, deterministic unit tests covering normal and boundary cases for the following code:\n\n{fenced}{extra}"
            )
        }
        QuickAiActionKind::GenerateCommitMessage => {
            format!(
                "Generate a concise Conventional Commit message (subject <= 72 chars plus optional bullet body) for the following git diff:\n\n```diff\n{code_or_input}\n```{extra}"
            )
        }
        QuickAiActionKind::GenerateInlineCode => {
            let instruction = extra_instruction
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Improve and complete the selected code.");
            format!(
                "Apply the following inline edit instruction and return ONLY the updated code block for diff preview.\n\nInstruction: {instruction}\n\nOriginal code:\n{fenced}"
            )
        }
    }
}
