//! Official Claude Code CLI authentication & live NDJSON streaming bridge (`crates/dc-ai`).

mod stream;
#[cfg(test)]
mod tests;

pub use stream::{
    ClaudeStreamEvent, build_claude_cli_args, build_claude_cli_prompts,
    parse_claude_stream_json_line, stream_claude_cli_chat, stream_claude_cli_chat_with_options,
};

use crate::models::{CliAgentKind, redact_secrets_in_text};
use crate::transport::CancellationHandle;
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

const AUTH_STATUS_TIMEOUT: Duration = Duration::from_secs(12);
const AUTH_LOGIN_TIMEOUT: Duration = Duration::from_secs(300);
pub(super) const CLI_CHAT_TIMEOUT: Duration = Duration::from_secs(180);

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
