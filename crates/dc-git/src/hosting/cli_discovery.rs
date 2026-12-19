//! CLI account discovery & on-demand token retrieval via `gh` and `glab` (Prompt 035).
//!
//! Verified flags (2026-12-19):
//! - `gh version 2.106.0`: `gh auth status --json hosts` (JSON output, always exits 0 unless fatal)
//!   with plain-text fallback for older `gh` versions; token via `gh auth token --hostname <host> --user <user>`.
//! - `glab` (docs verified): `glab auth status --all --output json` with fallback to `glab auth status --all`
//!   text output; token via `glab config get token --host <host>` (fallback `glab auth status --hostname <host> --show-token`).
//!
//! All invocations run with `LC_ALL=C`, non-interactive env vars, `stdin=null`, and a 5 s timeout.
//! Missing CLIs or unauthenticated setups yield an empty list, never an error.
//! Tokens returned by CLI commands are never persisted and never logged.

use std::io::{ErrorKind, Read};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use dc_core::{DcResult, validate_secret_value};
use serde::Deserialize;
use serde_json::Value;

use super::accounts::account_id_for;
use super::models::{
    HostingFailureKind, VcsAccount, VcsAccountState, VcsAuthSource, VcsHostingProvider,
    normalize_server_url,
};

const CLI_TIMEOUT: Duration = Duration::from_secs(5);
/// Maximum bytes read from each of stdout and stderr during a CLI invocation (256 KiB).
const MAX_CLI_OUTPUT_BYTES: u64 = 256 * 1024;

/// Result of running a CLI command (`gh` or `glab`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliOutput {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// Abstract subprocess runner so unit tests validate CLI parsers against real fixtures offline.
pub trait CliRunner: Send + Sync {
    /// Returns `Ok(None)` when the executable is not installed (`ErrorKind::NotFound`).
    fn run(&self, program: &str, args: &[&str], timeout: Duration) -> DcResult<Option<CliOutput>>;
}

/// Real OS subprocess runner with non-interactive environment and hard timeout.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemCliRunner;

fn spawn_bounded_reader<R: Read + Send + 'static>(
    mut stream: R,
) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stream
            .by_ref()
            .take(MAX_CLI_OUTPUT_BYTES)
            .read_to_end(&mut buf);
        buf
    })
}

impl CliRunner for SystemCliRunner {
    fn run(&self, program: &str, args: &[&str], timeout: Duration) -> DcResult<Option<CliOutput>> {
        let mut cmd = Command::new(program);
        cmd.args(args)
            .env("LC_ALL", "C")
            .env("NO_COLOR", "1")
            .env("GH_PROMPT_DISABLED", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GCM_INTERACTIVE", "never")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }

        let mut child = match cmd.spawn() {
            Ok(child) => child,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
            Err(err) => {
                return Err(HostingFailureKind::Other
                    .to_error(&format!("Failed to launch {program}: {err}"), None));
            }
        };

        // Drain stdout and stderr concurrently on bounded reader threads immediately after spawn
        // so outputs exceeding the OS pipe buffer (~4 KiB on Windows, ~64 KiB on Linux) never
        // deadlock the child process.
        let stdout_handle = child.stdout.take().map(spawn_bounded_reader);
        let stderr_handle = child.stderr.take().map(spawn_bounded_reader);

        let deadline = Instant::now() + timeout;
        let mut poll_delay = Duration::from_millis(2);
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {
                    let now = Instant::now();
                    if now >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(HostingFailureKind::Network
                            .to_error(&format!("{program} CLI command timed out"), None));
                    }
                    let remaining = deadline.saturating_duration_since(now);
                    std::thread::sleep(poll_delay.min(remaining));
                    poll_delay = (poll_delay * 2).min(Duration::from_millis(25));
                }
                Err(err) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(HostingFailureKind::Other
                        .to_error(&format!("Failed waiting for {program}: {err}"), None));
                }
            }
        };

        let stdout_bytes = stdout_handle
            .and_then(|h| h.join().ok())
            .unwrap_or_default();
        let stderr_bytes = stderr_handle
            .and_then(|h| h.join().ok())
            .unwrap_or_default();

        Ok(Some(CliOutput {
            exit_code: status.code(),
            stdout: String::from_utf8_lossy(&stdout_bytes).into_owned(),
            stderr: String::from_utf8_lossy(&stderr_bytes).into_owned(),
        }))
    }
}

/// Discovers authenticated GitHub / GitHub Enterprise (`gh`) and GitLab (`glab`) CLI accounts.
pub fn discover_cli_accounts() -> Vec<VcsAccount> {
    discover_cli_accounts_with(&SystemCliRunner)
}

/// Discovers CLI accounts using the supplied [`CliRunner`]. Never fails if CLIs are missing.
pub fn discover_cli_accounts_with(runner: &dyn CliRunner) -> Vec<VcsAccount> {
    let mut accounts = Vec::new();
    accounts.extend(discover_gh_accounts(runner));
    accounts.extend(discover_glab_accounts(runner));
    deduplicate_accounts(accounts)
}

fn discover_gh_accounts(runner: &dyn CliRunner) -> Vec<VcsAccount> {
    if let Ok(Some(out)) = runner.run("gh", &["auth", "status", "--json", "hosts"], CLI_TIMEOUT)
        && out.exit_code == Some(0)
        && !out.stdout.trim().is_empty()
    {
        let parsed = parse_gh_auth_status_json(&out.stdout);
        if !parsed.is_empty() {
            return parsed;
        }
    }
    // Fallback for older `gh` builds without `--json hosts`.
    if let Ok(Some(out)) = runner.run("gh", &["auth", "status"], CLI_TIMEOUT) {
        let combined = format!("{}\n{}", out.stdout, out.stderr);
        return parse_gh_auth_status_text(&combined);
    }
    Vec::new()
}

fn discover_glab_accounts(runner: &dyn CliRunner) -> Vec<VcsAccount> {
    if let Ok(Some(out)) = runner.run(
        "glab",
        &["auth", "status", "--all", "--output", "json"],
        CLI_TIMEOUT,
    ) && out.exit_code == Some(0)
        && !out.stdout.trim().is_empty()
    {
        let parsed = parse_glab_auth_status_json(&out.stdout);
        if !parsed.is_empty() {
            return parsed;
        }
    }
    if let Ok(Some(out)) = runner.run("glab", &["auth", "status", "--all"], CLI_TIMEOUT) {
        let combined = format!("{}\n{}", out.stdout, out.stderr);
        return parse_glab_auth_status_text(&combined);
    }
    Vec::new()
}

#[derive(Debug, Deserialize)]
struct GhAuthStatusJson {
    #[serde(default)]
    hosts: std::collections::BTreeMap<String, Vec<GhHostEntry>>,
}

#[derive(Debug, Deserialize)]
struct GhHostEntry {
    #[serde(default)]
    host: Option<String>,
    #[serde(default)]
    login: Option<String>,
    #[serde(default)]
    state: Option<Value>,
}

/// Parses `gh auth status --json hosts` output (supports multi-host & multi-account entries).
pub fn parse_gh_auth_status_json(raw: &str) -> Vec<VcsAccount> {
    let Ok(parsed) = serde_json::from_str::<GhAuthStatusJson>(raw) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (host_key, entries) in parsed.hosts {
        for entry in entries {
            let host_raw = entry
                .host
                .as_deref()
                .filter(|h| !h.trim().is_empty())
                .unwrap_or(&host_key);
            let Some(login) = entry
                .login
                .as_deref()
                .map(str::trim)
                .filter(|u| !u.is_empty())
            else {
                continue;
            };
            let state = classify_gh_json_state(entry.state.as_ref());
            if let Some(acc) = build_discovered_gh_account(host_raw, login, state) {
                out.push(acc);
            }
        }
    }
    deduplicate_accounts(out)
}

fn classify_gh_json_state(val: Option<&Value>) -> VcsAccountState {
    match val {
        None => VcsAccountState::Ok,
        Some(Value::String(s)) => {
            if s.eq_ignore_ascii_case("success") || s.eq_ignore_ascii_case("ok") {
                VcsAccountState::Ok
            } else {
                VcsAccountState::TokenInvalid
            }
        }
        Some(Value::Object(map)) => match map.get("error") {
            None | Some(Value::Null) => VcsAccountState::Ok,
            Some(Value::String(s)) if s.trim().is_empty() => VcsAccountState::Ok,
            Some(_) => VcsAccountState::TokenInvalid,
        },
        _ => VcsAccountState::Ok,
    }
}

/// Parses plain-text `gh auth status` output (older `gh` versions without `--json hosts`).
pub fn parse_gh_auth_status_text(raw: &str) -> Vec<VcsAccount> {
    let mut out = Vec::new();
    let mut current_host: Option<String> = None;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Host header lines are unindented hostnames (e.g. `github.com` or `github.corp.example`).
        if !line.starts_with(' ')
            && !line.starts_with('\t')
            && !trimmed.contains(' ')
            && trimmed.contains('.')
        {
            current_host = Some(trimmed.trim_end_matches(':').to_string());
            continue;
        }

        if let Some(rest) = trimmed.split_once("Logged in to ").map(|(_, r)| r) {
            if let Some((host_part, after_host)) = rest.split_once(" account ") {
                let username = after_host
                    .split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .trim_matches(|c| c == '(' || c == ')' || c == ',');
                let host = host_part.trim();
                let state = if trimmed.contains("failed") || trimmed.starts_with('X') {
                    VcsAccountState::TokenInvalid
                } else {
                    VcsAccountState::Ok
                };
                if !host.is_empty()
                    && !username.is_empty()
                    && let Some(acc) = build_discovered_gh_account(host, username, state)
                {
                    out.push(acc);
                }
            } else if let Some((host_part, after_host)) = rest.split_once(" as ") {
                let username = after_host
                    .split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .trim_matches(|c| c == '(' || c == ')' || c == ',');
                let host = host_part.trim();
                if !host.is_empty()
                    && !username.is_empty()
                    && let Some(acc) =
                        build_discovered_gh_account(host, username, VcsAccountState::Ok)
                {
                    out.push(acc);
                }
            }
        } else if let Some(ref host) = current_host
            && let Some(rest) = trimmed.split_once("Failed to log in to ").map(|(_, r)| r)
            && let Some((_, after_acc)) = rest.split_once(" account ")
        {
            let username = after_acc
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .trim_matches(|c| c == '(' || c == ')' || c == ',');
            if !username.is_empty()
                && let Some(acc) =
                    build_discovered_gh_account(host, username, VcsAccountState::TokenInvalid)
            {
                out.push(acc);
            }
        }
    }

    deduplicate_accounts(out)
}

#[derive(Debug, Deserialize)]
struct GlabAuthEntry {
    #[serde(default)]
    host: Option<String>,
    #[serde(default)]
    username: Option<String>,
    #[serde(default)]
    authenticated: Option<bool>,
}

/// Parses `glab auth status --all --output json` output.
pub fn parse_glab_auth_status_json(raw: &str) -> Vec<VcsAccount> {
    let entries: Vec<GlabAuthEntry> = if let Ok(list) = serde_json::from_str(raw) {
        list
    } else if let Ok(single) = serde_json::from_str::<GlabAuthEntry>(raw) {
        vec![single]
    } else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries {
        let Some(host) = entry
            .host
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(username) = entry
            .username
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let state = if entry.authenticated == Some(false) {
            VcsAccountState::TokenInvalid
        } else {
            VcsAccountState::Ok
        };
        if let Some(acc) = build_discovered_glab_account(host, username, state) {
            out.push(acc);
        }
    }
    deduplicate_accounts(out)
}

/// Parses plain-text `glab auth status --all` output (`Logged in to <host> as <user>`).
pub fn parse_glab_auth_status_text(raw: &str) -> Vec<VcsAccount> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.split_once("Logged in to ").map(|(_, r)| r) else {
            continue;
        };
        let Some((host_part, after_as)) = rest.split_once(" as ") else {
            continue;
        };
        let host = host_part.trim();
        let username = after_as
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .trim_matches(|c| c == '(' || c == ')' || c == ',');
        if host.is_empty() || username.is_empty() {
            continue;
        }
        if let Some(acc) = build_discovered_glab_account(host, username, VcsAccountState::Ok) {
            out.push(acc);
        }
    }
    deduplicate_accounts(out)
}

fn build_discovered_gh_account(
    host_raw: &str,
    username: &str,
    state: VcsAccountState,
) -> Option<VcsAccount> {
    let host_clean = host_raw.trim().to_ascii_lowercase();
    let provider = if host_clean == "github.com" {
        VcsHostingProvider::GitHub
    } else {
        VcsHostingProvider::GitHubEnterprise
    };
    let normalized = normalize_server_url(provider, Some(&host_clean)).ok()?;
    Some(VcsAccount {
        id: account_id_for(provider, &normalized.host, username),
        provider,
        host: normalized.host,
        api_base_url: normalized.api_base_url,
        username: username.to_string(),
        display_name: None,
        auth_source: VcsAuthSource::Cli,
        state,
    })
}

fn build_discovered_glab_account(
    host_raw: &str,
    username: &str,
    state: VcsAccountState,
) -> Option<VcsAccount> {
    let normalized = normalize_server_url(VcsHostingProvider::GitLab, Some(host_raw)).ok()?;
    Some(VcsAccount {
        id: account_id_for(VcsHostingProvider::GitLab, &normalized.host, username),
        provider: VcsHostingProvider::GitLab,
        host: normalized.host,
        api_base_url: normalized.api_base_url,
        username: username.to_string(),
        display_name: None,
        auth_source: VcsAuthSource::Cli,
        state,
    })
}

fn deduplicate_accounts(accounts: Vec<VcsAccount>) -> Vec<VcsAccount> {
    let mut out: Vec<VcsAccount> = Vec::new();
    for acc in accounts {
        if !out.iter().any(|existing| existing.id == acc.id) {
            out.push(acc);
        }
    }
    out.sort_by(|a, b| {
        let rank = |p: VcsHostingProvider| match p {
            VcsHostingProvider::GitHub => 0u8,
            VcsHostingProvider::GitHubEnterprise => 1u8,
            VcsHostingProvider::GitLab => 2u8,
        };
        rank(a.provider)
            .cmp(&rank(b.provider))
            .then_with(|| a.host.cmp(&b.host))
    });
    out
}

/// Fetches a CLI account's token on demand without storing or logging it.
pub fn fetch_cli_token(account: &VcsAccount) -> DcResult<Option<String>> {
    fetch_cli_token_with(account, &SystemCliRunner)
}

fn validate_cli_token(raw: &str) -> DcResult<Option<String>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let clean = validate_secret_value(trimmed).map_err(|_| {
        HostingFailureKind::Unauthorized
            .to_error("CLI returned a token with invalid control characters", None)
    })?;
    Ok(Some(clean))
}

/// Fetches a CLI account's token using the supplied [`CliRunner`]. Returns `Ok(None)` if the CLI
/// is missing or has no token for this host/user.
pub fn fetch_cli_token_with(
    account: &VcsAccount,
    runner: &dyn CliRunner,
) -> DcResult<Option<String>> {
    match account.provider {
        VcsHostingProvider::GitHub | VcsHostingProvider::GitHubEnterprise => {
            let Some(out) = runner.run(
                "gh",
                &[
                    "auth",
                    "token",
                    "--hostname",
                    &account.host,
                    "--user",
                    &account.username,
                ],
                CLI_TIMEOUT,
            )?
            else {
                return Ok(None);
            };
            if out.exit_code == Some(0) {
                return validate_cli_token(&out.stdout);
            }
            Ok(None)
        }
        VcsHostingProvider::GitLab => {
            if let Some(out) = runner.run(
                "glab",
                &["config", "get", "token", "--host", &account.host],
                CLI_TIMEOUT,
            )? && out.exit_code == Some(0)
            {
                let token = out.stdout.trim();
                if !token.is_empty() && token != "null" {
                    return validate_cli_token(token);
                }
            }
            if let Some(out) = runner.run(
                "glab",
                &[
                    "auth",
                    "status",
                    "--hostname",
                    &account.host,
                    "--show-token",
                ],
                CLI_TIMEOUT,
            )? {
                let combined = format!("{}\n{}", out.stdout, out.stderr);
                for line in combined.lines() {
                    if let Some((_, rest)) = line.split_once("Token:") {
                        let token = rest.trim();
                        if !token.is_empty() && !token.contains('*') {
                            return validate_cli_token(token);
                        }
                    }
                }
            }
            Ok(None)
        }
    }
}
