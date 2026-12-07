//! Official Claude Code CLI authentication & live NDJSON streaming bridge (`crates/dc-ai`).
//!
//! Uses the user's installed `claude` binary directly so Dev Commander can:
//! 1. Check login state via `claude auth status --json` without touching raw OAuth tokens.
//! 2. Launch the official browser OAuth flow via `claude auth login --claudeai` (or `--console`).
//! 3. Sign out cleanly via `claude auth logout`.
//! 4. Stream chat responses directly into the AI Assistant via
//!    `claude -p --output-format stream-json --verbose --include-partial-messages --tools ""`.

use crate::agent::AiIgnoreRules;
use crate::models::{
    AiStreamChunk, AiUsageMetrics, ApiProviderConfig, ChatRole, CliAgentKind,
    redact_secrets_in_text,
};
use crate::providers::{AiChatRequest, estimate_cost_usd};
use crate::transport::{AiStreamResult, CancellationHandle, sanitize_chat_request};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

const AUTH_STATUS_TIMEOUT: Duration = Duration::from_secs(12);
const AUTH_LOGIN_TIMEOUT: Duration = Duration::from_secs(300);
const CLI_CHAT_TIMEOUT: Duration = Duration::from_secs(180);

/// Login mode passed to `claude auth login`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ClaudeLoginMode {
    /// Standard Claude.ai Pro / Max / Team subscription login (default).
    #[default]
    ClaudeAi,
    /// Anthropic Console API usage billing login.
    Console,
}

impl ClaudeLoginMode {
    pub fn parse_optional(raw: Option<&str>) -> Self {
        match raw.map(str::trim).unwrap_or("") {
            "console" => Self::Console,
            _ => Self::ClaudeAi,
        }
    }

    pub fn cli_flag(self) -> &'static str {
        match self {
            Self::ClaudeAi => "--claudeai",
            Self::Console => "--console",
        }
    }
}

/// Non-sensitive authentication snapshot for a local CLI coding agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CliAuthStatus {
    pub agent: CliAgentKind,
    pub installed: bool,
    pub logged_in: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_method: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subscription: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl CliAuthStatus {
    pub fn not_installed(agent: CliAgentKind) -> Self {
        Self {
            agent,
            installed: false,
            logged_in: false,
            auth_method: None,
            account_label: None,
            subscription: None,
            detail: Some(
                "Claude Code CLI (`claude`) was not found on PATH. Install it from https://claude.ai/code"
                    .to_string(),
            ),
        }
    }

    pub fn display_credential_source(&self) -> String {
        if !self.installed {
            return "cli-not-installed".to_string();
        }
        if !self.logged_in {
            return "claude-login-required".to_string();
        }
        if let Some(sub) = self.subscription.as_deref().filter(|s| !s.is_empty()) {
            format!("claude-login:{sub}")
        } else if let Some(acct) = self.account_label.as_deref().filter(|s| !s.is_empty()) {
            format!("claude-login:{acct}")
        } else {
            "claude-login".to_string()
        }
    }
}

/// Resolves a CLI binary on `PATH` and common macOS/Linux/Windows user-local install directories
/// so Finder-launched desktop bundles still discover `~/.local/bin/claude` or `/opt/homebrew/bin/claude`.
pub fn resolve_cli_binary(binary: &str) -> Option<PathBuf> {
    let trimmed = binary.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            if let Some(found) = find_executable_in_dir(&dir, trimmed) {
                return Some(found);
            }
        }
    }

    for dir in extra_cli_search_dirs() {
        if let Some(found) = find_executable_in_dir(&dir, trimmed) {
            return Some(found);
        }
    }

    None
}

fn extra_cli_search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    #[cfg(unix)]
    {
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            dirs.push(home.join(".local").join("bin"));
            dirs.push(home.join(".claude").join("local"));
            dirs.push(home.join(".npm-global").join("bin"));
            dirs.push(home.join(".volta").join("bin"));
            dirs.push(home.join(".bun").join("bin"));
            dirs.push(home.join("Library").join("pnpm"));
        }
        dirs.push(PathBuf::from("/opt/homebrew/bin"));
        dirs.push(PathBuf::from("/usr/local/bin"));
    }
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) {
            dirs.push(appdata.join("npm"));
        }
        if let Some(profile) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
            dirs.push(profile.join(".local").join("bin"));
            dirs.push(profile.join(".claude").join("local"));
        }
    }
    dirs
}

#[cfg(unix)]
fn find_executable_in_dir(dir: &Path, binary: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;

    let candidate = dir.join(binary);
    let meta = std::fs::metadata(&candidate).ok()?;
    if meta.is_file() && (meta.permissions().mode() & 0o111 != 0) {
        Some(candidate)
    } else {
        None
    }
}

#[cfg(windows)]
fn find_executable_in_dir(dir: &Path, binary: &str) -> Option<PathBuf> {
    let direct = dir.join(binary);
    if direct.is_file() {
        return Some(direct);
    }
    for ext in ["exe", "cmd", "bat", "com"] {
        let candidate = dir.join(format!("{binary}.{ext}"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Parses output from `claude auth status --json` (or plain-text fallback) into a safe [`CliAuthStatus`].
pub fn parse_claude_auth_status(
    installed: bool,
    stdout: &str,
    stderr: &str,
    exit_ok: bool,
) -> CliAuthStatus {
    if !installed {
        return CliAuthStatus::not_installed(CliAgentKind::ClaudeCode);
    }

    let trimmed = stdout.trim();
    if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
        let logged_in = val
            .get("loggedIn")
            .or_else(|| val.get("logged_in"))
            .or_else(|| val.get("authenticated"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let auth_method = val
            .get("authMethod")
            .or_else(|| val.get("auth_method"))
            .or_else(|| val.get("apiProvider"))
            .or_else(|| val.get("api_provider"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let account_label = val
            .get("email")
            .or_else(|| val.get("account"))
            .or_else(|| val.get("orgName"))
            .or_else(|| val.get("org_name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let subscription = val
            .get("subscriptionType")
            .or_else(|| val.get("subscription_type"))
            .or_else(|| val.get("plan"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);

        return CliAuthStatus {
            agent: CliAgentKind::ClaudeCode,
            installed: true,
            logged_in,
            auth_method,
            account_label,
            subscription,
            detail: None,
        };
    }

    // Fallback for plain-text output on older CLI versions.
    let combined = format!("{trimmed}\n{}", stderr.trim());
    let lower = combined.to_ascii_lowercase();
    let logged_in = exit_ok
        && (lower.contains("logged in") || lower.contains("authenticated"))
        && !lower.contains("not logged in")
        && !lower.contains("unauthenticated");
    let detail = if combined.trim().is_empty() {
        None
    } else {
        Some(redact_secrets_in_text(combined.trim()))
    };

    CliAuthStatus {
        agent: CliAgentKind::ClaudeCode,
        installed: true,
        logged_in,
        auth_method: logged_in.then(|| "claude-cli".to_string()),
        account_label: None,
        subscription: None,
        detail,
    }
}

/// Checks whether Claude Code CLI is installed and currently signed in.
pub async fn check_claude_auth_status() -> CliAuthStatus {
    let Some(binary) = resolve_cli_binary("claude") else {
        return CliAuthStatus::not_installed(CliAgentKind::ClaudeCode);
    };

    let fut = Command::new(&binary)
        .args(["auth", "status", "--json"])
        .env_remove("CLAUDECODE")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .output();

    match tokio::time::timeout(AUTH_STATUS_TIMEOUT, fut).await {
        Ok(Ok(output)) => parse_claude_auth_status(
            true,
            &String::from_utf8_lossy(&output.stdout),
            &String::from_utf8_lossy(&output.stderr),
            output.status.success(),
        ),
        Ok(Err(err)) => CliAuthStatus {
            agent: CliAgentKind::ClaudeCode,
            installed: true,
            logged_in: false,
            auth_method: None,
            account_label: None,
            subscription: None,
            detail: Some(format!("Failed to check Claude auth status: {err}")),
        },
        Err(_) => CliAuthStatus {
            agent: CliAgentKind::ClaudeCode,
            installed: true,
            logged_in: false,
            auth_method: None,
            account_label: None,
            subscription: None,
            detail: Some("Timed out checking Claude Code auth status".to_string()),
        },
    }
}

/// Launches the official `claude auth login` browser flow and returns the resulting auth status.
pub async fn run_claude_auth_login(
    mode: ClaudeLoginMode,
    cancel: &CancellationHandle,
) -> DcResult<CliAuthStatus> {
    let Some(binary) = resolve_cli_binary("claude") else {
        return Err(DcError::new(
            DcErrorCode::NotFound,
            "Claude Code CLI (`claude`) is not installed. Install it first from https://claude.ai/code",
        ));
    };

    let mut child = Command::new(&binary)
        .args(["auth", "login", mode.cli_flag()])
        .env_remove("CLAUDECODE")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to start Claude Code browser login: {err}"),
            )
        })?;

    let mut stdout_pipe = child.stdout.take();
    let mut stderr_pipe = child.stderr.take();
    let stdout_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        if let Some(ref mut pipe) = stdout_pipe {
            let _ = pipe.read_to_end(&mut buf).await;
        }
        String::from_utf8_lossy(&buf).into_owned()
    });
    let stderr_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        if let Some(ref mut pipe) = stderr_pipe {
            let _ = pipe.read_to_end(&mut buf).await;
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let status = tokio::select! {
        _ = cancel.cancelled() => {
            let _ = child.kill().await;
            return Err(DcError::new(DcErrorCode::Cancelled, "Claude Code login cancelled"));
        }
        res = tokio::time::timeout(AUTH_LOGIN_TIMEOUT, child.wait()) => {
            match res {
                Ok(Ok(exit_status)) => exit_status,
                Ok(Err(err)) => {
                    return Err(DcError::new(
                        DcErrorCode::IoError,
                        format!("Claude Code login process failed: {err}"),
                    ));
                }
                Err(_) => {
                    let _ = child.kill().await;
                    return Err(DcError::new(
                        DcErrorCode::Cancelled,
                        "Claude Code browser login timed out after 5 minutes",
                    ));
                }
            }
        }
    };

    let stdout = stdout_task.await.unwrap_or_default();
    let stderr = stderr_task.await.unwrap_or_default();

    if !status.success() {
        let raw_msg = if !stderr.trim().is_empty() {
            stderr.trim()
        } else if !stdout.trim().is_empty() {
            stdout.trim()
        } else {
            "Login did not complete"
        };
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "Claude Code login failed: {}",
                redact_secrets_in_text(raw_msg)
            ),
        ));
    }

    Ok(check_claude_auth_status().await)
}

/// Signs out of the local Claude Code CLI session via `claude auth logout`.
pub async fn run_claude_auth_logout() -> DcResult<CliAuthStatus> {
    let Some(binary) = resolve_cli_binary("claude") else {
        return Ok(CliAuthStatus::not_installed(CliAgentKind::ClaudeCode));
    };

    let output = tokio::time::timeout(
        AUTH_STATUS_TIMEOUT,
        Command::new(&binary)
            .args(["auth", "logout"])
            .env_remove("CLAUDECODE")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| DcError::new(DcErrorCode::Cancelled, "Claude Code logout timed out"))?
    .map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed to execute `claude auth logout`: {err}"),
        )
    })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(DcError::new(
            DcErrorCode::IoError,
            format!(
                "Claude Code logout failed: {}",
                redact_secrets_in_text(stderr.trim())
            ),
        ));
    }

    Ok(check_claude_auth_status().await)
}

/// Composes `(append_system_prompt, stdin_prompt)` from a sanitized [`AiChatRequest`].
pub fn build_claude_cli_prompts(request: &AiChatRequest) -> (Option<String>, String) {
    let mut system_parts = Vec::new();
    if let Some(sys) = request.composed_system_prompt() {
        system_parts.push(sys);
    }

    let mut conversation = Vec::new();
    for msg in &request.messages {
        match msg.role {
            ChatRole::System => {
                if !msg.content.trim().is_empty() {
                    system_parts.push(msg.content.trim().to_string());
                }
            }
            ChatRole::User | ChatRole::Assistant => {
                conversation.push(msg);
            }
        }
    }

    let append_system = if system_parts.is_empty() {
        None
    } else {
        Some(system_parts.join("\n\n"))
    };

    let user_prompt = if conversation.len() == 1 && conversation[0].role == ChatRole::User {
        conversation[0].content.clone()
    } else {
        let mut lines = Vec::new();
        for msg in conversation {
            let label = match msg.role {
                ChatRole::User => "User",
                ChatRole::Assistant => "Assistant",
                ChatRole::System => "System",
            };
            lines.push(format!("{label}:\n{}", msg.content));
        }
        lines.join("\n\n")
    };

    (append_system, user_prompt)
}

/// Parsed NDJSON event emitted by `claude -p --output-format stream-json --verbose --include-partial-messages`.
#[derive(Debug, Clone, PartialEq)]
pub enum ClaudeStreamEvent {
    MessageStart,
    Delta {
        text: String,
    },
    AssistantMessage {
        text: String,
        input_tokens: Option<u64>,
        output_tokens: Option<u64>,
    },
    Result {
        text: Option<String>,
        is_error: bool,
        input_tokens: Option<u64>,
        output_tokens: Option<u64>,
        total_cost_usd: Option<f64>,
        stop_reason: Option<String>,
    },
}

fn extract_usage_tokens(val: &Value) -> (Option<u64>, Option<u64>) {
    let Some(usage) = val.get("usage") else {
        return (None, None);
    };
    let input = usage.get("input_tokens").and_then(Value::as_u64);
    let output = usage.get("output_tokens").and_then(Value::as_u64);
    (input, output)
}

/// Parses a single NDJSON line from Claude Code's `stream-json` stdout.
pub fn parse_claude_stream_json_line(line: &str) -> Option<ClaudeStreamEvent> {
    let trimmed = line.trim();
    if trimmed.is_empty() || !trimmed.starts_with('{') {
        return None;
    }
    let val: Value = serde_json::from_str(trimmed).ok()?;
    let event_type = val.get("type").and_then(Value::as_str)?;

    match event_type {
        "stream_event" => {
            let inner = val.get("event")?;
            let inner_type = inner.get("type").and_then(Value::as_str)?;
            if inner_type == "message_start" {
                return Some(ClaudeStreamEvent::MessageStart);
            }
            if inner_type == "content_block_delta" {
                let delta = inner.get("delta")?;
                if delta.get("type").and_then(Value::as_str) == Some("text_delta") {
                    let text = delta.get("text").and_then(Value::as_str)?;
                    if !text.is_empty() {
                        return Some(ClaudeStreamEvent::Delta {
                            text: text.to_string(),
                        });
                    }
                }
            }
            None
        }
        "assistant" => {
            let message = val.get("message")?;
            let (input_tokens, output_tokens) = extract_usage_tokens(message);
            let mut text = String::new();
            if let Some(blocks) = message.get("content").and_then(Value::as_array) {
                for block in blocks {
                    if block.get("type").and_then(Value::as_str) == Some("text")
                        && let Some(t) = block.get("text").and_then(Value::as_str)
                    {
                        text.push_str(t);
                    }
                }
            }
            if text.is_empty() && input_tokens.is_none() && output_tokens.is_none() {
                None
            } else {
                Some(ClaudeStreamEvent::AssistantMessage {
                    text,
                    input_tokens,
                    output_tokens,
                })
            }
        }
        "result" => {
            let is_error = val
                .get("is_error")
                .and_then(Value::as_bool)
                .unwrap_or(false)
                || val.get("subtype").and_then(Value::as_str) == Some("error");
            let text = val
                .get("result")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let (input_tokens, output_tokens) = extract_usage_tokens(&val);
            let total_cost_usd = val.get("total_cost_usd").and_then(Value::as_f64);
            let stop_reason = val
                .get("stop_reason")
                .or_else(|| val.get("subtype"))
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            Some(ClaudeStreamEvent::Result {
                text,
                is_error,
                input_tokens,
                output_tokens,
                total_cost_usd,
                stop_reason,
            })
        }
        _ => None,
    }
}

/// Builds the CLI arguments for `claude -p` streaming invocations.
///
/// When `allow_read_tools` is `true`, Claude Code gets safe read-only workspace inspection tools
/// (`Read`, `Glob`, `Grep`) under `--permission-mode plan` so it can look up code in the repo
/// without ever editing files or prompting for permission.
/// When `allow_read_tools` is `false`, tools are disabled (`--tools ""`) and `--system-prompt`
/// replaces Claude Code's agentic prompt so the model never hallucinates `<invoke>` XML blocks.
pub fn build_claude_cli_args(
    model: &str,
    system_prompt: Option<&str>,
    allow_read_tools: bool,
) -> Vec<String> {
    let mut args = vec![
        "-p".to_string(),
        "--output-format".to_string(),
        "stream-json".to_string(),
        "--verbose".to_string(),
        "--include-partial-messages".to_string(),
        "--no-session-persistence".to_string(),
    ];

    if allow_read_tools {
        args.extend([
            "--tools".to_string(),
            "Read,Glob,Grep".to_string(),
            "--allowedTools".to_string(),
            "Read,Glob,Grep".to_string(),
            "--permission-mode".to_string(),
            "plan".to_string(),
        ]);
    } else {
        args.extend(["--tools".to_string(), String::new()]);
    }

    if !model.trim().is_empty() {
        args.extend(["--model".to_string(), model.trim().to_string()]);
    }

    let trimmed_sys = system_prompt.map(str::trim).filter(|s| !s.is_empty());
    if allow_read_tools {
        if let Some(sys) = trimmed_sys {
            args.extend(["--append-system-prompt".to_string(), sys.to_string()]);
        }
    } else {
        let effective_sys = trimmed_sys
            .unwrap_or("You are Dev Commander AI, a concise software engineering assistant.");
        args.extend(["--system-prompt".to_string(), effective_sys.to_string()]);
    }

    args
}

/// Streams a chat completion through the locally authenticated `claude` CLI using NDJSON output.
/// Automatically enables read-only workspace tools (`Read`, `Glob`, `Grep`) when `workspace_root`
/// is an existing directory.
pub async fn stream_claude_cli_chat<F>(
    config: &ApiProviderConfig,
    request: &AiChatRequest,
    workspace_root: Option<&Path>,
    ignore_rules: Option<&AiIgnoreRules>,
    cancel: &CancellationHandle,
    on_chunk: F,
) -> DcResult<AiStreamResult>
where
    F: FnMut(AiStreamChunk),
{
    let allow_read_tools = workspace_root.is_some_and(Path::is_dir);
    stream_claude_cli_chat_with_options(
        config,
        request,
        workspace_root,
        ignore_rules,
        allow_read_tools,
        cancel,
        on_chunk,
    )
    .await
}

/// Streams a chat completion through the locally authenticated `claude` CLI with explicit control
/// over whether read-only workspace inspection tools (`Read`, `Glob`, `Grep`) are enabled.
pub async fn stream_claude_cli_chat_with_options<F>(
    config: &ApiProviderConfig,
    request: &AiChatRequest,
    workspace_root: Option<&Path>,
    ignore_rules: Option<&AiIgnoreRules>,
    allow_read_tools: bool,
    cancel: &CancellationHandle,
    mut on_chunk: F,
) -> DcResult<AiStreamResult>
where
    F: FnMut(AiStreamChunk),
{
    let Some(binary) = resolve_cli_binary("claude") else {
        return Err(DcError::new(
            DcErrorCode::NotFound,
            "Claude Code CLI (`claude`) was not found on PATH. Install it from https://claude.ai/code",
        ));
    };

    let (sanitized, sanitization) = sanitize_chat_request(request, ignore_rules);
    let (system_prompt, user_prompt) = build_claude_cli_prompts(&sanitized);
    if user_prompt.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Chat prompt must not be empty",
        ));
    }

    let model = if sanitized.model.trim().is_empty() {
        config.model.trim()
    } else {
        sanitized.model.trim()
    };

    let cli_args = build_claude_cli_args(model, system_prompt.as_deref(), allow_read_tools);
    let mut cmd = Command::new(&binary);
    cmd.args(&cli_args);
    if let Some(root) = workspace_root
        && root.is_dir()
    {
        cmd.current_dir(root);
    }
    cmd.env_remove("CLAUDECODE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = cmd.spawn().map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed to launch Claude Code CLI: {err}"),
        )
    })?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(user_prompt.as_bytes())
            .await
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("Failed to pipe prompt to Claude Code CLI: {err}"),
                )
            })?;
        let _ = stdin.shutdown().await;
    }

    let stdout = child.stdout.take().ok_or_else(|| {
        DcError::new(
            DcErrorCode::Internal,
            "Claude Code CLI stdout handle missing",
        )
    })?;
    let mut stderr_pipe = child.stderr.take();
    let stderr_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        if let Some(ref mut pipe) = stderr_pipe {
            let _ = pipe.read_to_end(&mut buf).await;
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let mut lines = BufReader::new(stdout).lines();
    let mut assembled = String::new();
    let mut emitted_partial_in_turn = false;
    let mut needs_turn_separator = false;
    let mut usage = AiUsageMetrics::default();
    let mut finish_reason: Option<String> = None;
    let mut result_error: Option<String> = None;
    let mut cancelled = false;
    let deadline = tokio::time::Instant::now() + CLI_CHAT_TIMEOUT;

    loop {
        tokio::select! {
            _ = cancel.cancelled() => {
                cancelled = true;
                let _ = child.kill().await;
                break;
            }
            _ = tokio::time::sleep_until(deadline) => {
                let _ = child.kill().await;
                return Err(DcError::new(
                    DcErrorCode::Cancelled,
                    "Claude Code CLI timed out while waiting for a response",
                ));
            }
            next = lines.next_line() => {
                match next {
                    Ok(Some(line)) => {
                        if let Some(event) = parse_claude_stream_json_line(&line) {
                            match event {
                                ClaudeStreamEvent::MessageStart => {
                                    emitted_partial_in_turn = false;
                                    if !assembled.is_empty() {
                                        needs_turn_separator = true;
                                    }
                                }
                                ClaudeStreamEvent::Delta { text } => {
                                    emitted_partial_in_turn = true;
                                    let out = if needs_turn_separator && !assembled.ends_with("\n\n") {
                                        needs_turn_separator = false;
                                        if assembled.ends_with('\n') {
                                            format!("\n{text}")
                                        } else {
                                            format!("\n\n{text}")
                                        }
                                    } else {
                                        needs_turn_separator = false;
                                        text
                                    };
                                    assembled.push_str(&out);
                                    on_chunk(AiStreamChunk {
                                        delta_text: out,
                                        done: false,
                                        finish_reason: None,
                                        usage_tokens: None,
                                        input_tokens: None,
                                        output_tokens: None,
                                        estimated_cost_usd: None,
                                    });
                                }
                                ClaudeStreamEvent::AssistantMessage {
                                    text,
                                    input_tokens,
                                    output_tokens,
                                } => {
                                    if input_tokens.is_some() {
                                        usage.input_tokens = input_tokens;
                                    }
                                    if output_tokens.is_some() {
                                        usage.output_tokens = output_tokens;
                                    }
                                    if !emitted_partial_in_turn && !text.is_empty() {
                                        let out = if needs_turn_separator && !assembled.ends_with("\n\n") {
                                            needs_turn_separator = false;
                                            if assembled.ends_with('\n') {
                                                format!("\n{text}")
                                            } else {
                                                format!("\n\n{text}")
                                            }
                                        } else {
                                            needs_turn_separator = false;
                                            text
                                        };
                                        assembled.push_str(&out);
                                        on_chunk(AiStreamChunk {
                                            delta_text: out,
                                            done: false,
                                            finish_reason: None,
                                            usage_tokens: None,
                                            input_tokens: None,
                                            output_tokens: None,
                                            estimated_cost_usd: None,
                                        });
                                    }
                                }
                                ClaudeStreamEvent::Result {
                                    text,
                                    is_error,
                                    input_tokens,
                                    output_tokens,
                                    total_cost_usd,
                                    stop_reason,
                                } => {
                                    if input_tokens.is_some() {
                                        usage.input_tokens = input_tokens;
                                    }
                                    if output_tokens.is_some() {
                                        usage.output_tokens = output_tokens;
                                    }
                                    if total_cost_usd.is_some() {
                                        usage.estimated_cost_usd = total_cost_usd;
                                    }
                                    if stop_reason.is_some() {
                                        finish_reason = stop_reason;
                                    }
                                    if is_error {
                                        result_error = text.or_else(|| {
                                            Some("Claude Code returned an error".to_string())
                                        });
                                    } else if assembled.is_empty()
                                        && let Some(full) = text
                                        && !full.is_empty()
                                    {
                                        assembled.push_str(&full);
                                        on_chunk(AiStreamChunk {
                                            delta_text: full,
                                            done: false,
                                            finish_reason: None,
                                            usage_tokens: None,
                                            input_tokens: None,
                                            output_tokens: None,
                                            estimated_cost_usd: None,
                                        });
                                    }
                                }
                            }
                        }
                    }
                    Ok(None) => break,
                    Err(err) => {
                        let _ = child.kill().await;
                        return Err(DcError::new(
                            DcErrorCode::IoError,
                            format!("Failed reading Claude Code stream: {err}"),
                        ));
                    }
                }
            }
        }
    }

    let exit_status = child.wait().await.ok();
    let stderr = stderr_task.await.unwrap_or_default();

    if cancelled {
        on_chunk(AiStreamChunk {
            delta_text: String::new(),
            done: true,
            finish_reason: Some("cancelled".to_string()),
            usage_tokens: None,
            input_tokens: None,
            output_tokens: None,
            estimated_cost_usd: None,
        });
        return Ok(AiStreamResult {
            text: assembled,
            finish_reason: Some("cancelled".to_string()),
            usage,
            excluded_by_ignore: sanitization.excluded_by_ignore,
            redacted_secrets: sanitization.redacted_secrets,
            cancelled: true,
        });
    }

    if let Some(err_text) = result_error {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            redact_secrets_in_text(&err_text),
        ));
    }

    if let Some(status) = exit_status
        && !status.success()
        && assembled.is_empty()
    {
        let err_detail = if !stderr.trim().is_empty() {
            redact_secrets_in_text(stderr.trim())
        } else {
            format!("Claude Code exited with status {status}. Run Sign in with Claude if needed.")
        };
        return Err(DcError::new(DcErrorCode::PermissionDenied, err_detail));
    }

    usage.total_tokens = match (usage.input_tokens, usage.output_tokens) {
        (Some(i), Some(o)) => Some(i.saturating_add(o)),
        (Some(i), None) => Some(i),
        (None, Some(o)) => Some(o),
        (None, None) => None,
    };
    if usage.estimated_cost_usd.is_none() {
        usage.estimated_cost_usd =
            estimate_cost_usd(model, usage.input_tokens, usage.output_tokens);
    }
    let final_reason = finish_reason.or_else(|| Some("stop".to_string()));
    on_chunk(AiStreamChunk {
        delta_text: String::new(),
        done: true,
        finish_reason: final_reason.clone(),
        usage_tokens: usage.total_tokens,
        input_tokens: usage.input_tokens,
        output_tokens: usage.output_tokens,
        estimated_cost_usd: usage.estimated_cost_usd,
    });

    Ok(AiStreamResult {
        text: assembled,
        finish_reason: final_reason,
        usage,
        excluded_by_ignore: sanitization.excluded_by_ignore,
        redacted_secrets: sanitization.redacted_secrets,
        cancelled: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ChatMessage, ContextBundle, ContextItem, ContextItemKind};

    #[test]
    fn parses_claude_auth_status_json_and_plain_text_fallbacks() {
        let logged_in_json = r#"{
            "loggedIn": true,
            "authMethod": "claude.ai",
            "email": "dev@example.com",
            "subscriptionType": "max"
        }"#;
        let status = parse_claude_auth_status(true, logged_in_json, "", true);
        assert!(status.installed);
        assert!(status.logged_in);
        assert_eq!(status.auth_method.as_deref(), Some("claude.ai"));
        assert_eq!(status.account_label.as_deref(), Some("dev@example.com"));
        assert_eq!(status.subscription.as_deref(), Some("max"));
        assert_eq!(status.display_credential_source(), "claude-login:max");

        let logged_out_json = r#"{"loggedIn": false}"#;
        let out = parse_claude_auth_status(true, logged_out_json, "", false);
        assert!(out.installed);
        assert!(!out.logged_in);
        assert_eq!(out.display_credential_source(), "claude-login-required");

        let plain = parse_claude_auth_status(true, "Not logged in", "", false);
        assert!(!plain.logged_in);

        let missing = parse_claude_auth_status(false, "", "", false);
        assert!(!missing.installed);
        assert_eq!(missing.display_credential_source(), "cli-not-installed");
    }

    #[test]
    fn parses_claude_stream_json_ndjson_events() {
        let delta_line = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hello "}}}"#;
        assert_eq!(
            parse_claude_stream_json_line(delta_line),
            Some(ClaudeStreamEvent::Delta {
                text: "Hello ".to_string(),
            })
        );

        let start_line =
            r#"{"type":"stream_event","event":{"type":"message_start","message":{"id":"msg_1"}}}"#;
        assert_eq!(
            parse_claude_stream_json_line(start_line),
            Some(ClaudeStreamEvent::MessageStart)
        );

        let chat_args = build_claude_cli_args("sonnet", Some("Be helpful."), true);
        assert!(chat_args.contains(&"Read,Glob,Grep".to_string()));
        assert!(chat_args.contains(&"--allowedTools".to_string()));
        assert!(chat_args.contains(&"--permission-mode".to_string()));
        assert!(chat_args.contains(&"--append-system-prompt".to_string()));

        let inline_args = build_claude_cli_args("sonnet", Some("Output code only."), false);
        assert!(inline_args.contains(&"--system-prompt".to_string()));
        assert!(!inline_args.contains(&"--append-system-prompt".to_string()));
        assert!(
            inline_args
                .windows(2)
                .any(|w| w[0] == "--tools" && w[1].is_empty())
        );

        let assistant_line = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Hello world"}],"usage":{"input_tokens":120,"output_tokens":15}}}"#;
        assert_eq!(
            parse_claude_stream_json_line(assistant_line),
            Some(ClaudeStreamEvent::AssistantMessage {
                text: "Hello world".to_string(),
                input_tokens: Some(120),
                output_tokens: Some(15),
            })
        );

        let result_line = r#"{"type":"result","subtype":"success","is_error":false,"result":"Hello world","total_cost_usd":0.0021,"usage":{"input_tokens":120,"output_tokens":15}}"#;
        assert_eq!(
            parse_claude_stream_json_line(result_line),
            Some(ClaudeStreamEvent::Result {
                text: Some("Hello world".to_string()),
                is_error: false,
                input_tokens: Some(120),
                output_tokens: Some(15),
                total_cost_usd: Some(0.0021),
                stop_reason: Some("success".to_string()),
            })
        );
    }

    #[test]
    fn builds_clean_single_and_multi_turn_prompts_with_attached_context() {
        let mut ctx = ContextBundle::default();
        ctx.add_item(ContextItem::new(
            "c1",
            ContextItemKind::Selection,
            "@selection",
            Some("src/app.ts".to_string()),
            "const x = 1;",
            true,
        ));
        let req = AiChatRequest {
            model: "sonnet".to_string(),
            system_prompt: Some("You are Dev Commander AI.".to_string()),
            messages: vec![
                ChatMessage {
                    id: "m1".to_string(),
                    role: ChatRole::User,
                    content: "Explain x".to_string(),
                    timestamp: String::new(),
                },
                ChatMessage {
                    id: "m2".to_string(),
                    role: ChatRole::Assistant,
                    content: "x is 1.".to_string(),
                    timestamp: String::new(),
                },
                ChatMessage {
                    id: "m3".to_string(),
                    role: ChatRole::User,
                    content: "Make it typed.".to_string(),
                    timestamp: String::new(),
                },
            ],
            context: ctx,
            max_tokens: Some(2048),
            temperature: Some(0.2),
            stream: true,
        };

        let (sys, prompt) = build_claude_cli_prompts(&req);
        let sys = sys.expect("system prompt with context");
        assert!(sys.contains("const x = 1;"));
        assert!(prompt.contains("User:\nExplain x"));
        assert!(prompt.contains("Assistant:\nx is 1."));
        assert!(prompt.contains("User:\nMake it typed."));
    }
}
