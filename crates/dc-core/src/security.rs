use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::{atomic_write_json, read_json_optional};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

pub const WORKSPACE_TRUST_FILE_NAME: &str = "workspace-trust.json";

/// Effective trust decision for a workspace directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum TrustDecision {
    Trusted,
    Restricted,
}

/// Persisted list of trusted and explicitly restricted workspace folders.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkspaceTrustState {
    pub trusted_folders: Vec<String>,
    pub restricted_folders: Vec<String>,
    pub trust_all: bool,
}

/// Security-sensitive workspace capabilities gated by Workspace Trust (Restricted Mode).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum TrustCapability {
    RunWorkspaceTasks,
    SpawnWorkspaceLsp,
    LoadWorkspaceExtensions,
    RunGitHooks,
    RunHttpScripts,
    RunMcpServers,
    RunAiShellCommands,
    RunDevContainerPostCreate,
}

/// Loads `WorkspaceTrustState` from `config_dir/workspace-trust.json`, defaulting to empty (restricted).
pub fn load_workspace_trust(config_dir: &Path) -> DcResult<WorkspaceTrustState> {
    let path = config_dir.join(WORKSPACE_TRUST_FILE_NAME);
    Ok(read_json_optional::<WorkspaceTrustState>(&path)?.unwrap_or_default())
}

/// Persists `WorkspaceTrustState` atomically to `config_dir/workspace-trust.json`.
pub fn save_workspace_trust(config_dir: &Path, state: &WorkspaceTrustState) -> DcResult<()> {
    let path = config_dir.join(WORKSPACE_TRUST_FILE_NAME);
    atomic_write_json(&path, state)
}

/// Marks `folder` (and its descendants via parent inheritance) as trusted and persists the state.
pub fn trust_folder(config_dir: &Path, folder: &Path) -> DcResult<WorkspaceTrustState> {
    let key = normalize_trust_path(folder)?;
    let mut state = load_workspace_trust(config_dir)?;
    state.restricted_folders.retain(|p| p != &key);
    if !state.trusted_folders.contains(&key) {
        state.trusted_folders.push(key);
        state.trusted_folders.sort();
    }
    save_workspace_trust(config_dir, &state)?;
    Ok(state)
}

/// Revokes trust from `folder` and records it as restricted (overriding any trusted parent folder).
pub fn revoke_trust(config_dir: &Path, folder: &Path) -> DcResult<WorkspaceTrustState> {
    let key = normalize_trust_path(folder)?;
    let mut state = load_workspace_trust(config_dir)?;
    state.trusted_folders.retain(|p| p != &key);
    if !state.restricted_folders.contains(&key) {
        state.restricted_folders.push(key);
        state.restricted_folders.sort();
    }
    save_workspace_trust(config_dir, &state)?;
    Ok(state)
}

/// Returns whether `target` is trusted according to `state`, supporting parent folder inheritance
/// and more-specific explicit restrictions.
pub fn is_path_trusted(state: &WorkspaceTrustState, target: &Path) -> bool {
    let Ok(normalized) = normalize_trust_path(target) else {
        return false;
    };

    let best_trusted = state
        .trusted_folders
        .iter()
        .filter(|root| path_is_same_or_descendant(&normalized, root))
        .map(|root| root.len())
        .max();

    let best_restricted = state
        .restricted_folders
        .iter()
        .filter(|root| path_is_same_or_descendant(&normalized, root))
        .map(|root| root.len())
        .max();

    match (best_trusted, best_restricted) {
        (Some(t_len), Some(r_len)) => t_len > r_len,
        (Some(_), None) => true,
        (None, Some(_)) => false,
        (None, None) => state.trust_all,
    }
}

/// Whether the user has already made a trust decision that covers a workspace folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum TrustPromptState {
    /// The folder (or a parent) is trusted.
    Trusted,
    /// The folder (or a parent) was explicitly kept in Restricted Mode.
    Restricted,
    /// Nobody decided yet: the folder is restricted by default and the UI should ask.
    Undecided,
}

/// Distinguishes an explicit "stay restricted" decision from a folder nobody decided on,
/// so the IDE can ask exactly once when an unknown folder is opened.
pub fn workspace_trust_prompt_state(
    state: &WorkspaceTrustState,
    target: &Path,
) -> TrustPromptState {
    if is_path_trusted(state, target) {
        return TrustPromptState::Trusted;
    }
    let Ok(normalized) = normalize_trust_path(target) else {
        return TrustPromptState::Undecided;
    };
    let explicitly_restricted = state
        .restricted_folders
        .iter()
        .any(|root| path_is_same_or_descendant(&normalized, root));
    if explicitly_restricted {
        TrustPromptState::Restricted
    } else {
        TrustPromptState::Undecided
    }
}

/// Evaluates the effective `TrustDecision` for `target`.
pub fn workspace_trust_decision(state: &WorkspaceTrustState, target: &Path) -> TrustDecision {
    if is_path_trusted(state, target) {
        TrustDecision::Trusted
    } else {
        TrustDecision::Restricted
    }
}

/// Enforces the Restricted Mode security boundary for all `TrustCapability` operations.
pub const fn is_capability_allowed(decision: TrustDecision, capability: TrustCapability) -> bool {
    match (decision, capability) {
        (
            TrustDecision::Trusted,
            TrustCapability::RunWorkspaceTasks
            | TrustCapability::SpawnWorkspaceLsp
            | TrustCapability::LoadWorkspaceExtensions
            | TrustCapability::RunGitHooks
            | TrustCapability::RunHttpScripts
            | TrustCapability::RunMcpServers
            | TrustCapability::RunAiShellCommands
            | TrustCapability::RunDevContainerPostCreate,
        ) => true,
        (TrustDecision::Restricted, _) => false,
    }
}

/// Returns the authoritative OS application configuration directory where the Workspace Trust
/// store (`workspace-trust.json`) is persisted. Callers from untrusted boundaries (such as
/// WebView IPC) must never override this directory.
pub fn app_trust_config_dir() -> std::path::PathBuf {
    crate::fs::default_config_dir()
}

/// Returns a clean canonical display representation of `path` for native confirmation dialogs.
pub fn canonical_display_path(path: &Path) -> String {
    normalize_trust_path(path).unwrap_or_else(|_| path.to_string_lossy().into_owned())
}

/// Enforces that `target` is inside a trusted workspace according to the trust store at
/// `config_dir`. Returns `DcErrorCode::PermissionDenied` if `target` is empty or restricted.
pub fn require_trusted_workspace_in(config_dir: &Path, target: &Path) -> DcResult<()> {
    if target.as_os_str().is_empty() {
        return Err(DcError::localized(
            DcErrorCode::PermissionDenied,
            "errors.noTrustedWorkspace",
            std::collections::BTreeMap::new(),
            "No trusted workspace is active. Open and trust a workspace folder in Security Center before modifying files or running commands.",
        ));
    }
    let state = load_workspace_trust(config_dir)?;
    if is_path_trusted(&state, target) {
        return Ok(());
    }
    let mut params = std::collections::BTreeMap::new();
    params.insert("path".to_string(), target.to_string_lossy().into_owned());
    Err(DcError::localized(
        DcErrorCode::PermissionDenied,
        "errors.restrictedMode",
        params,
        "Workspace is in Restricted Mode. Trust this folder in Security Center before modifying files or running commands.",
    ))
}

/// Enforces that `target` is trusted according to the authoritative OS app configuration store.
pub fn require_trusted_workspace(target: &Path) -> DcResult<()> {
    require_trusted_workspace_in(&app_trust_config_dir(), target)
}

/// Convenience helper checking whether `capability` is allowed for `workspace_path`.
pub fn is_workspace_capability_allowed(
    state: &WorkspaceTrustState,
    workspace_path: &Path,
    capability: TrustCapability,
) -> bool {
    is_capability_allowed(workspace_trust_decision(state, workspace_path), capability)
}

const MAX_TRUST_SYMLINK_HOPS: u8 = 32;

pub(crate) fn normalize_trust_path(path: &Path) -> DcResult<String> {
    if let Some(raw) = path.to_str()
        && crate::remote_trust::is_remote_trust_uri(raw)
    {
        return crate::remote_trust::normalize_remote_trust_uri(raw);
    }
    let resolved = normalize_trust_path_depth(path, 0)?;
    Ok(normalize_trust_path_str(
        &resolved.to_string_lossy().replace('\\', "/"),
        cfg!(windows),
    ))
}

fn normalize_trust_path_depth(path: &Path, depth: u8) -> DcResult<PathBuf> {
    if depth > MAX_TRUST_SYMLINK_HOPS {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Workspace trust path exceeded maximum symlink resolution depth",
            path,
        ));
    }
    if path.as_os_str().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Workspace trust path must not be empty",
        ));
    }
    if path.to_string_lossy().contains('\0') {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Workspace trust path must not contain NUL bytes",
            path,
        ));
    }

    // Anchor relative paths against cwd before normalizing so relative `..` segments
    // resolve deterministically and can never produce an unnormalized traversal path.
    let anchored: PathBuf = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|err| DcError::from_io(err, path))?
            .join(path)
    };

    // Walk components left-to-right: inspect each segment with `symlink_metadata` so BOTH
    // live symlinks and dangling symlinks (whose target does not yet exist) are followed
    // recursively via `read_link`, reduce `.` and `..` lexically without ever leaving
    // unresolved `ParentDir` segments, and canonicalize existing directories.
    let mut resolved = PathBuf::new();
    for comp in anchored.components() {
        match comp {
            Component::Prefix(prefix) => {
                resolved.push(prefix.as_os_str());
            }
            Component::RootDir => {
                resolved.push(comp.as_os_str());
                if let Ok(canon) = crate::canonicalize(&resolved) {
                    resolved = canon;
                }
            }
            Component::CurDir => {}
            Component::Normal(seg) => {
                let parent = resolved.clone();
                resolved.push(seg);
                if let Ok(meta) = std::fs::symlink_metadata(&resolved) {
                    if meta.file_type().is_symlink() {
                        let target = std::fs::read_link(&resolved)
                            .map_err(|err| DcError::from_io(err, &resolved))?;
                        let next_path = if target.is_absolute() {
                            target
                        } else {
                            parent.join(target)
                        };
                        resolved = normalize_trust_path_depth(&next_path, depth + 1)?;
                    } else if let Ok(canon) = crate::canonicalize(&resolved) {
                        resolved = canon;
                    }
                }
            }
            Component::ParentDir => {
                // `PathBuf::pop()` removes only normal segments and is a safe no-op at root.
                resolved.pop();
                if let Ok(canon) = crate::canonicalize(&resolved) {
                    resolved = canon;
                }
            }
        }
    }

    if resolved
        .components()
        .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Workspace trust path contains unresolved traversal segments",
            path,
        ));
    }

    Ok(resolved)
}

pub use crate::remote_trust::normalize_trust_path_str;

fn path_is_same_or_descendant(candidate: &str, ancestor: &str) -> bool {
    crate::remote_trust::trust_path_is_same_or_descendant(candidate, ancestor)
}

// ---------------------------------------------------------------------------
// Secret & Credential Detection + Redaction
// ---------------------------------------------------------------------------

/// Severity level shared across secret findings and dependency vulnerability reports.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ts_rs::TS,
)]
#[serde(rename_all = "camelCase")]
pub enum VulnerabilitySeverity {
    Low,
    Moderate,
    High,
    Critical,
}

/// Single potential secret or credential detected in source text.
///
/// `redacted_preview` NEVER contains the raw secret value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SecretFinding {
    pub file_path: String,
    pub line: usize,
    pub column: usize,
    pub rule_id: String,
    pub description: String,
    pub severity: VulnerabilitySeverity,
    pub redacted_preview: String,
}

struct SecretRule {
    id: &'static str,
    description: &'static str,
    severity: VulnerabilitySeverity,
    regex: fn() -> Option<&'static Regex>,
}

fn re_aws() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b").ok())
        .as_ref()
}

fn re_github() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"\b(?:gh[pous]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,})\b").ok()
    })
    .as_ref()
}
fn re_gitlab() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\bglpat-[A-Za-z0-9_-]{12,}\b").ok())
        .as_ref()
}
fn re_auth_header() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?i)\b(Authorization\s*:\s*(?:Bearer|Basic|token)\s+)([^\s"'<>]+)"#).ok()
    })
    .as_ref()
}

fn re_anthropic() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\bsk-ant-[A-Za-z0-9_-]{16,}\b").ok())
        .as_ref()
}

fn re_openai() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\bsk-(?:proj-)?[A-Za-z0-9_-]{20,}\b").ok())
        .as_ref()
}

fn re_google() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\bAIza[0-9A-Za-z_-]{35,}\b").ok())
        .as_ref()
}

fn re_stripe() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\bsk_live_[0-9A-Za-z]{16,}\b").ok())
        .as_ref()
}

fn re_slack() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\bxox[baprs]-[0-9A-Za-z-]{10,}\b").ok())
        .as_ref()
}

fn re_pem_header() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"-----BEGIN (?:RSA |EC |DSA |OPENSSH |PGP )?PRIVATE KEY-----").ok()
    })
    .as_ref()
}

fn re_pem_block() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?s)-----BEGIN (?:RSA |EC |DSA |OPENSSH |PGP )?PRIVATE KEY-----.*?-----END (?:RSA |EC |DSA |OPENSSH |PGP )?PRIVATE KEY-----",
        )
        .ok()
    })
    .as_ref()
}

fn re_basic_auth_url() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"(https?://)([^\s/:@"'<>]+:[^\s/@"'<>]+)(@[^\s"'<>]+)"#).ok())
        .as_ref()
}

fn re_high_entropy_assignment() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"(?i)\b[A-Z0-9_]*(?:SECRET|TOKEN|API_KEY|APIKEY|PASSWORD|PASSWD|PRIVATE_KEY|ACCESS_KEY|AUTH_KEY)[A-Z0-9_]*\s*[:=]\s*["']?([A-Za-z0-9+/=_-]{20,})["']?"#,
        )
        .ok()
    })
    .as_ref()
}

const SPECIFIC_SECRET_RULES: &[SecretRule] = &[
    SecretRule {
        id: "aws-access-key",
        description: "AWS Access Key ID detected",
        severity: VulnerabilitySeverity::Critical,
        regex: re_aws,
    },
    SecretRule {
        id: "github-pat",
        description: "GitHub Personal Access Token detected",
        severity: VulnerabilitySeverity::Critical,
        regex: re_github,
    },
    SecretRule {
        id: "gitlab-pat",
        description: "GitLab Personal Access Token detected",
        severity: VulnerabilitySeverity::Critical,
        regex: re_gitlab,
    },
    SecretRule {
        id: "anthropic-api-key",
        description: "Anthropic API key detected",
        severity: VulnerabilitySeverity::Critical,
        regex: re_anthropic,
    },
    SecretRule {
        id: "openai-api-key",
        description: "OpenAI API key detected",
        severity: VulnerabilitySeverity::Critical,
        regex: re_openai,
    },
    SecretRule {
        id: "google-api-key",
        description: "Google API key detected",
        severity: VulnerabilitySeverity::High,
        regex: re_google,
    },
    SecretRule {
        id: "stripe-live-key",
        description: "Stripe live secret key detected",
        severity: VulnerabilitySeverity::Critical,
        regex: re_stripe,
    },
    SecretRule {
        id: "slack-token",
        description: "Slack API token detected",
        severity: VulnerabilitySeverity::High,
        regex: re_slack,
    },
    SecretRule {
        id: "pem-private-key",
        description: "PEM private key material detected",
        severity: VulnerabilitySeverity::Critical,
        regex: re_pem_header,
    },
];

/// Scans `text` line-by-line for hardcoded secrets, tokens, PEM headers, Basic-Auth URLs, and
/// high-entropy credential assignments.
///
/// Honors `# dc-secret-ignore` (or `// dc-secret-ignore`) on the matching line or the immediately
/// preceding line. Returned findings NEVER expose raw secret values in `redacted_preview`.
pub fn scan_text_for_secrets(file_path: &str, text: &str) -> Vec<SecretFinding> {
    let mut findings = Vec::new();
    let lines: Vec<&str> = text.lines().collect();

    for (idx, line) in lines.iter().enumerate() {
        let prev_ignored = idx > 0 && line_has_ignore_directive(lines[idx - 1]);
        if prev_ignored || line_has_ignore_directive(line) {
            continue;
        }

        let line_no = idx + 1;
        let mut matched_ranges: Vec<(usize, usize)> = Vec::new();

        for rule in SPECIFIC_SECRET_RULES {
            let Some(regex) = (rule.regex)() else {
                continue;
            };
            for m in regex.find_iter(line) {
                if overlaps_any(m.start(), m.end(), &matched_ranges) {
                    continue;
                }
                matched_ranges.push((m.start(), m.end()));
                let preview = if rule.id == "pem-private-key" {
                    "[REDACTED:pem-private-key]".to_string()
                } else {
                    make_redacted_preview(m.as_str())
                };
                findings.push(SecretFinding {
                    file_path: file_path.to_string(),
                    line: line_no,
                    column: line[..m.start()].chars().count() + 1,
                    rule_id: rule.id.to_string(),
                    description: rule.description.to_string(),
                    severity: rule.severity,
                    redacted_preview: preview,
                });
            }
        }

        if let Some(re) = re_basic_auth_url() {
            for caps in re.captures_iter(line) {
                let Some(full) = caps.get(0) else {
                    continue;
                };
                let Some(creds) = caps.get(2) else {
                    continue;
                };
                if creds.as_str().contains("${") || creds.as_str().contains("[REDACTED]") {
                    continue;
                }
                if overlaps_any(full.start(), full.end(), &matched_ranges) {
                    continue;
                }
                matched_ranges.push((full.start(), full.end()));
                let scheme = caps.get(1).map_or("https://", |m| m.as_str());
                let host = caps.get(3).map_or("@host", |m| m.as_str());
                findings.push(SecretFinding {
                    file_path: file_path.to_string(),
                    line: line_no,
                    column: line[..full.start()].chars().count() + 1,
                    rule_id: "basic-auth-url".to_string(),
                    description: "Credentials embedded in Basic-Auth URL detected".to_string(),
                    severity: VulnerabilitySeverity::High,
                    redacted_preview: format!("{scheme}[REDACTED]{host}"),
                });
            }
        }

        if let Some(re) = re_high_entropy_assignment() {
            for caps in re.captures_iter(line) {
                let Some(val) = caps.get(1) else {
                    continue;
                };
                if overlaps_any(val.start(), val.end(), &matched_ranges) {
                    continue;
                }
                if shannon_entropy(val.as_str()) < 3.4 {
                    continue;
                }
                matched_ranges.push((val.start(), val.end()));
                findings.push(SecretFinding {
                    file_path: file_path.to_string(),
                    line: line_no,
                    column: line[..val.start()].chars().count() + 1,
                    rule_id: "high-entropy-secret".to_string(),
                    description: "High-entropy secret assignment detected".to_string(),
                    severity: VulnerabilitySeverity::Moderate,
                    redacted_preview: make_redacted_preview(val.as_str()),
                });
            }
        }
    }

    findings
}

/// Redacts all detected secret tokens, PEM blocks, Basic-Auth credentials, and high-entropy
/// secret assignments from `text` so logs and diagnostics bundles never leak secrets.
pub fn redact_secrets_in_text(text: &str) -> String {
    let mut out = text.to_string();

    if let Some(re) = re_pem_block() {
        out = re.replace_all(&out, "[REDACTED:PRIVATE_KEY]").into_owned();
    }
    if let Some(re) = re_pem_header() {
        out = re.replace_all(&out, "[REDACTED:PRIVATE_KEY]").into_owned();
    }
    if let Some(re) = re_basic_auth_url() {
        out = re
            .replace_all(&out, |caps: &regex::Captures<'_>| {
                let scheme = caps.get(1).map_or("", |m| m.as_str());
                let creds = caps.get(2).map_or("", |m| m.as_str());
                let host = caps.get(3).map_or("", |m| m.as_str());
                if creds.contains("${") {
                    caps.get(0)
                        .map_or_else(String::new, |m| m.as_str().to_string())
                } else {
                    format!("{scheme}[REDACTED]{host}")
                }
            })
            .into_owned();
    }

    if let Some(re) = re_auth_header() {
        out = re.replace_all(&out, "${1}[REDACTED]").into_owned();
    }
    for rule in SPECIFIC_SECRET_RULES {
        if rule.id == "pem-private-key" {
            continue;
        }
        if let Some(re) = (rule.regex)() {
            out = re.replace_all(&out, "[REDACTED]").into_owned();
        }
    }

    if let Some(re) = re_high_entropy_assignment() {
        out = re
            .replace_all(&out, |caps: &regex::Captures<'_>| {
                let Some(full) = caps.get(0) else {
                    return String::new();
                };
                let Some(val) = caps.get(1) else {
                    return full.as_str().to_string();
                };
                if shannon_entropy(val.as_str()) < 3.4 {
                    return full.as_str().to_string();
                }
                let rel_start = val.start().saturating_sub(full.start());
                let rel_end = val.end().saturating_sub(full.start());
                let raw = full.as_str();
                format!("{}[REDACTED]{}", &raw[..rel_start], &raw[rel_end..])
            })
            .into_owned();
    }

    out
}

/// Honors `dc-secret-ignore` ONLY when it appears inside a comment (`//`, `#`, `/*`, `--`, `<!--`)
/// outside of string literals so code/strings containing the token cannot suppress secret scanning.
fn line_has_ignore_directive(line: &str) -> bool {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    let mut in_backtick = false;

    while i < len {
        let b = bytes[i];
        if in_single {
            if b == b'\\' && i + 1 < len {
                i += 2;
                continue;
            }
            if b == b'\'' {
                in_single = false;
            }
            i += 1;
            continue;
        }
        if in_double {
            if b == b'\\' && i + 1 < len {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_double = false;
            }
            i += 1;
            continue;
        }
        if in_backtick {
            if b == b'\\' && i + 1 < len {
                i += 2;
                continue;
            }
            if b == b'`' {
                in_backtick = false;
            }
            i += 1;
            continue;
        }

        match b {
            b'\'' => {
                in_single = true;
                i += 1;
            }
            b'"' => {
                in_double = true;
                i += 1;
            }
            b'`' => {
                in_backtick = true;
                i += 1;
            }
            b'#' => {
                return line[i..].contains("dc-secret-ignore");
            }
            b'/' if i + 1 < len && (bytes[i + 1] == b'/' || bytes[i + 1] == b'*') => {
                return line[i..].contains("dc-secret-ignore");
            }
            b'-' if i + 1 < len && bytes[i + 1] == b'-' => {
                return line[i..].contains("dc-secret-ignore");
            }
            b'<' if line[i..].starts_with("<!--") => {
                return line[i..].contains("dc-secret-ignore");
            }
            _ => i += 1,
        }
    }
    false
}

fn overlaps_any(start: usize, end: usize, ranges: &[(usize, usize)]) -> bool {
    ranges.iter().any(|&(s, e)| start < e && end > s)
}

fn make_redacted_preview(raw: &str) -> String {
    let prefix: String = raw.chars().take(4).collect();
    if raw.chars().count() >= 12 {
        format!("{prefix}...[REDACTED]")
    } else {
        "[REDACTED]".to_string()
    }
}

fn shannon_entropy(input: &str) -> f64 {
    let total = input.chars().count();
    if total == 0 {
        return 0.0;
    }
    let mut freq: HashMap<char, usize> = HashMap::new();
    for ch in input.chars() {
        *freq.entry(ch).or_insert(0) += 1;
    }
    let len = total as f64;
    let mut entropy = 0.0;
    for count in freq.values() {
        let p = (*count as f64) / len;
        if p > 0.0 {
            entropy -= p * p.log2();
        }
    }
    entropy
}

// ---------------------------------------------------------------------------
// Dependency Vulnerability Scanner
// ---------------------------------------------------------------------------

/// Single dependency vulnerability parsed from `pnpm audit`, `npm audit`, or `cargo audit`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DependencyVulnerability {
    pub package_name: String,
    pub installed_version: String,
    pub advisory_id: String,
    pub title: String,
    pub severity: VulnerabilitySeverity,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub fixed_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub url: Option<String>,
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub license: Option<String>,
}

/// Parses `pnpm audit --json` output into normalized `DependencyVulnerability` records.
pub fn parse_pnpm_audit_json(raw: &str) -> DcResult<Vec<DependencyVulnerability>> {
    let root: serde_json::Value = serde_json::from_str(raw).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid pnpm audit JSON: {err}"),
        )
    })?;

    if let Some(advisories) = root
        .get("advisories")
        .and_then(serde_json::Value::as_object)
    {
        return Ok(parse_advisories_map(advisories, "pnpm-audit"));
    }
    if let Some(vulns) = root
        .get("vulnerabilities")
        .and_then(serde_json::Value::as_object)
    {
        return Ok(parse_npm_v2_vulnerabilities_map(vulns, "pnpm-audit"));
    }

    Ok(Vec::new())
}

/// Parses `npm audit --json` output (v2 `vulnerabilities` or v1 `advisories`) into normalized rows.
pub fn parse_npm_audit_json(raw: &str) -> DcResult<Vec<DependencyVulnerability>> {
    let root: serde_json::Value = serde_json::from_str(raw).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid npm audit JSON: {err}"),
        )
    })?;

    if let Some(vulns) = root
        .get("vulnerabilities")
        .and_then(serde_json::Value::as_object)
    {
        return Ok(parse_npm_v2_vulnerabilities_map(vulns, "npm-audit"));
    }
    if let Some(advisories) = root
        .get("advisories")
        .and_then(serde_json::Value::as_object)
    {
        return Ok(parse_advisories_map(advisories, "npm-audit"));
    }

    Ok(Vec::new())
}

/// Parses `cargo audit --json` output into normalized `DependencyVulnerability` records.
pub fn parse_cargo_audit_json(raw: &str) -> DcResult<Vec<DependencyVulnerability>> {
    let root: serde_json::Value = serde_json::from_str(raw).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid cargo audit JSON: {err}"),
        )
    })?;

    let Some(list) = root
        .get("vulnerabilities")
        .and_then(|v| v.get("list"))
        .and_then(serde_json::Value::as_array)
    else {
        return Ok(Vec::new());
    };

    let mut out = Vec::with_capacity(list.len());
    for item in list {
        let advisory = item.get("advisory");
        let pkg = item.get("package");
        let package_name = pkg
            .and_then(|p| p.get("name"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let installed_version = pkg
            .and_then(|p| p.get("version"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let advisory_id = advisory
            .and_then(|a| a.get("id"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("RUSTSEC-UNKNOWN")
            .to_string();
        let title = advisory
            .and_then(|a| a.get("title"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("Cargo security advisory")
            .to_string();
        let url = advisory
            .and_then(|a| a.get("url"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string);
        let fixed_version = item
            .get("versions")
            .and_then(|v| v.get("patched"))
            .and_then(serde_json::Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(serde_json::Value::as_str)
            .map(str::to_string);
        let severity = parse_cargo_severity(advisory);

        out.push(DependencyVulnerability {
            package_name,
            installed_version,
            advisory_id,
            title,
            severity,
            fixed_version,
            url,
            source: "cargo-audit".to_string(),
            license: None,
        });
    }

    sort_vulnerabilities(&mut out);
    Ok(out)
}

/// Deterministic mock dependency vulnerability list for unit tests only.
#[cfg(test)]
pub fn mock_dependency_vulnerabilities() -> Vec<DependencyVulnerability> {
    vec![
        DependencyVulnerability {
            package_name: "lodash".to_string(),
            installed_version: "4.17.20".to_string(),
            advisory_id: "GHSA-35jh-r3h4-6jhm".to_string(),
            title: "Command Injection in lodash template".to_string(),
            severity: VulnerabilitySeverity::Critical,
            fixed_version: Some(">=4.17.21".to_string()),
            url: Some("https://github.com/advisories/GHSA-35jh-r3h4-6jhm".to_string()),
            source: "mock".to_string(),
            license: Some("MIT".to_string()),
        },
        DependencyVulnerability {
            package_name: "semver".to_string(),
            installed_version: "7.3.8".to_string(),
            advisory_id: "GHSA-c2qf-rxjj-qqgw".to_string(),
            title: "semver vulnerable to Regular Expression Denial of Service".to_string(),
            severity: VulnerabilitySeverity::High,
            fixed_version: Some(">=7.5.2".to_string()),
            url: Some("https://github.com/advisories/GHSA-c2qf-rxjj-qqgw".to_string()),
            source: "mock".to_string(),
            license: Some("ISC".to_string()),
        },
        DependencyVulnerability {
            package_name: "time".to_string(),
            installed_version: "0.1.45".to_string(),
            advisory_id: "RUSTSEC-2020-0071".to_string(),
            title: "Potential segfault in localtime_r invocations".to_string(),
            severity: VulnerabilitySeverity::Moderate,
            fixed_version: Some(">=0.2.23".to_string()),
            url: Some("https://rustsec.org/advisories/RUSTSEC-2020-0071".to_string()),
            source: "mock".to_string(),
            license: Some("MIT OR Apache-2.0".to_string()),
        },
        DependencyVulnerability {
            package_name: "cookie".to_string(),
            installed_version: "0.6.0".to_string(),
            advisory_id: "GHSA-pxg6-pf52-xh8x".to_string(),
            title: "cookie accepts cookie name, path, and domain with out of bounds characters"
                .to_string(),
            severity: VulnerabilitySeverity::Low,
            fixed_version: Some(">=0.7.0".to_string()),
            url: Some("https://github.com/advisories/GHSA-pxg6-pf52-xh8x".to_string()),
            source: "mock".to_string(),
            license: Some("MIT".to_string()),
        },
    ]
}

fn parse_advisories_map(
    advisories: &serde_json::Map<String, serde_json::Value>,
    source: &str,
) -> Vec<DependencyVulnerability> {
    let mut out = Vec::with_capacity(advisories.len());
    for (id, adv) in advisories {
        let package_name = adv
            .get("module_name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let installed_version = adv
            .get("findings")
            .and_then(serde_json::Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|f| f.get("version"))
            .and_then(serde_json::Value::as_str)
            .or_else(|| {
                adv.get("vulnerable_versions")
                    .and_then(serde_json::Value::as_str)
            })
            .unwrap_or("unknown")
            .to_string();
        let advisory_id = adv
            .get("github_advisory_id")
            .and_then(serde_json::Value::as_str)
            .or_else(|| {
                adv.get("cves")
                    .and_then(serde_json::Value::as_array)
                    .and_then(|c| c.first())
                    .and_then(serde_json::Value::as_str)
            })
            .unwrap_or(id.as_str())
            .to_string();
        let title = adv
            .get("title")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("Security advisory")
            .to_string();
        let severity = parse_severity_str(
            adv.get("severity")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("moderate"),
        );
        let fixed_version = adv
            .get("patched_versions")
            .and_then(serde_json::Value::as_str)
            .filter(|s| !s.is_empty() && *s != "<0.0.0")
            .map(str::to_string);
        let url = adv
            .get("url")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string);

        out.push(DependencyVulnerability {
            package_name,
            installed_version,
            advisory_id,
            title,
            severity,
            fixed_version,
            url,
            source: source.to_string(),
            license: None,
        });
    }
    sort_vulnerabilities(&mut out);
    out
}

fn parse_npm_v2_vulnerabilities_map(
    vulns: &serde_json::Map<String, serde_json::Value>,
    source: &str,
) -> Vec<DependencyVulnerability> {
    let mut out = Vec::new();
    for (pkg_key, entry) in vulns {
        let package_name = entry
            .get("name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(pkg_key.as_str())
            .to_string();
        let installed_version = entry
            .get("range")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let entry_severity = parse_severity_str(
            entry
                .get("severity")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("moderate"),
        );
        let fixed_version = match entry.get("fixAvailable") {
            Some(serde_json::Value::Object(obj)) => obj
                .get("version")
                .and_then(serde_json::Value::as_str)
                .map(|v| format!(">={v}")),
            Some(serde_json::Value::Bool(true)) => Some("fix available".to_string()),
            _ => None,
        };

        let mut emitted_detailed = false;
        if let Some(via_arr) = entry.get("via").and_then(serde_json::Value::as_array) {
            for via in via_arr {
                let Some(obj) = via.as_object() else {
                    continue;
                };
                emitted_detailed = true;
                let advisory_id = obj
                    .get("source")
                    .and_then(serde_json::Value::as_u64)
                    .map(|n| format!("NPM-{n}"))
                    .or_else(|| {
                        obj.get("url")
                            .and_then(serde_json::Value::as_str)
                            .and_then(|u| u.rsplit('/').next())
                            .map(str::to_string)
                    })
                    .unwrap_or_else(|| format!("NPM-{package_name}"));
                let title = obj
                    .get("title")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("Dependency vulnerability")
                    .to_string();
                let severity = obj
                    .get("severity")
                    .and_then(serde_json::Value::as_str)
                    .map(parse_severity_str)
                    .unwrap_or(entry_severity);
                let url = obj
                    .get("url")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string);

                out.push(DependencyVulnerability {
                    package_name: package_name.clone(),
                    installed_version: installed_version.clone(),
                    advisory_id,
                    title,
                    severity,
                    fixed_version: fixed_version.clone(),
                    url,
                    source: source.to_string(),
                    license: None,
                });
            }
        }

        if !emitted_detailed {
            out.push(DependencyVulnerability {
                package_name: package_name.clone(),
                installed_version,
                advisory_id: format!("NPM-{package_name}"),
                title: format!("Transitive vulnerability in {package_name}"),
                severity: entry_severity,
                fixed_version,
                url: None,
                source: source.to_string(),
                license: None,
            });
        }
    }

    sort_vulnerabilities(&mut out);
    out
}

fn parse_severity_str(raw: &str) -> VulnerabilitySeverity {
    match raw.trim().to_ascii_lowercase().as_str() {
        "critical" => VulnerabilitySeverity::Critical,
        "high" => VulnerabilitySeverity::High,
        "low" | "info" => VulnerabilitySeverity::Low,
        _ => VulnerabilitySeverity::Moderate,
    }
}

fn parse_cargo_severity(advisory: Option<&serde_json::Value>) -> VulnerabilitySeverity {
    let Some(adv) = advisory else {
        return VulnerabilitySeverity::High;
    };
    if let Some(sev) = adv.get("severity").and_then(serde_json::Value::as_str) {
        return parse_severity_str(sev);
    }
    if let Some(score) = adv.get("cvss_score").and_then(serde_json::Value::as_f64) {
        return if score >= 9.0 {
            VulnerabilitySeverity::Critical
        } else if score >= 7.0 {
            VulnerabilitySeverity::High
        } else if score >= 4.0 {
            VulnerabilitySeverity::Moderate
        } else {
            VulnerabilitySeverity::Low
        };
    }
    if let Some(cvss) = adv.get("cvss").and_then(serde_json::Value::as_str) {
        if cvss.contains("/C:H/I:H/A:H") {
            return VulnerabilitySeverity::Critical;
        }
        if cvss.contains(":H") {
            return VulnerabilitySeverity::High;
        }
        return VulnerabilitySeverity::Moderate;
    }
    VulnerabilitySeverity::High
}

/// Structured result of running live dependency vulnerability audits (`pnpm`, `npm`, `cargo`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DependencyAuditReport {
    pub vulnerabilities: Vec<DependencyVulnerability>,
    pub tools_executed: Vec<String>,
    pub warnings: Vec<String>,
    pub offline_or_unavailable: bool,
}

/// Runs real `pnpm audit --json`, `npm audit --json`, and/or `cargo audit --json` in `workspace_root`.
///
/// Enforces Workspace Trust (`workspace_trusted == true`) and a bounded timeout per tool so
/// untrusted workspaces never spawn external package manager processes and offline runs fail cleanly.
pub fn run_dependency_audit(
    workspace_root: &Path,
    workspace_trusted: bool,
) -> DcResult<DependencyAuditReport> {
    if !workspace_trusted {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "Refusing to run dependency audit tools in Restricted Mode; trust the workspace first.",
            workspace_root,
        ));
    }
    if !workspace_root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace root does not exist",
            workspace_root,
        ));
    }

    let mut report = DependencyAuditReport::default();
    let timeout = std::time::Duration::from_secs(30);

    // 1. JS/TS lockfiles: pnpm audit or npm audit
    if workspace_root.join("pnpm-lock.yaml").is_file() {
        run_audit_tool(
            workspace_root,
            "pnpm",
            &["audit", "--json"],
            timeout,
            &mut report,
            parse_pnpm_audit_json,
        );
    } else if workspace_root.join("package-lock.json").is_file() {
        run_audit_tool(
            workspace_root,
            "npm",
            &["audit", "--json"],
            timeout,
            &mut report,
            parse_npm_audit_json,
        );
    }

    // 2. Rust lockfile: cargo audit --json
    if workspace_root.join("Cargo.lock").is_file() {
        run_audit_tool(
            workspace_root,
            "cargo",
            &["audit", "--json"],
            timeout,
            &mut report,
            parse_cargo_audit_json,
        );
    }

    sort_vulnerabilities(&mut report.vulnerabilities);
    Ok(report)
}

fn run_audit_tool<F>(
    workspace_root: &Path,
    program: &str,
    args: &[&str],
    timeout: std::time::Duration,
    report: &mut DependencyAuditReport,
    parser: F,
) where
    F: Fn(&str) -> DcResult<Vec<DependencyVulnerability>>,
{
    use std::process::{Command, Stdio};

    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(workspace_root)
        .env("npm_config_yes", "true")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(err) => {
            report.offline_or_unavailable = true;
            report
                .warnings
                .push(format!("{program} audit unavailable: {err}"));
            return;
        }
    };

    let started = std::time::Instant::now();
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let stdout_handle = std::thread::spawn(move || {
        let mut buf = String::new();
        if let Some(mut pipe) = stdout_pipe {
            let _ = std::io::Read::read_to_string(&mut pipe, &mut buf);
        }
        buf
    });
    let stderr_handle = std::thread::spawn(move || {
        let mut buf = String::new();
        if let Some(mut pipe) = stderr_pipe {
            let _ = std::io::Read::read_to_string(&mut pipe, &mut buf);
        }
        buf
    });

    let mut timed_out = false;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if started.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    timed_out = true;
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(_) => break,
        }
    }

    let stdout = stdout_handle.join().unwrap_or_default();
    let stderr = stderr_handle.join().unwrap_or_default();

    if timed_out {
        report.offline_or_unavailable = true;
        report.warnings.push(format!(
            "{program} audit timed out after {}s",
            timeout.as_secs()
        ));
        return;
    }

    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        let err_hint = stderr.trim();
        report.offline_or_unavailable = true;
        report.warnings.push(if err_hint.is_empty() {
            format!("{program} audit returned no output (offline or subcommand not installed)")
        } else {
            format!(
                "{program} audit failed: {}",
                err_hint.chars().take(200).collect::<String>()
            )
        });
        return;
    }

    // Some CLIs print warnings before JSON; locate first `{`.
    let json_slice = trimmed
        .find('{')
        .map(|idx| &trimmed[idx..])
        .unwrap_or(trimmed);

    match parser(json_slice) {
        Ok(vulns) => {
            report.tools_executed.push(format!("{program} audit"));
            report.vulnerabilities.extend(vulns);
        }
        Err(err) => {
            report.offline_or_unavailable = true;
            report.warnings.push(format!(
                "Could not parse {program} audit output ({})",
                err.message
            ));
        }
    }
}

fn sort_vulnerabilities(items: &mut [DependencyVulnerability]) {
    items.sort_by(|a, b| {
        b.severity
            .cmp(&a.severity)
            .then_with(|| a.package_name.cmp(&b.package_name))
            .then_with(|| a.advisory_id.cmp(&b.advisory_id))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn trust_prompt_state_separates_undecided_from_explicit_decisions() {
        let config_dir = TempDir::new().expect("config dir");
        let root = TempDir::new().expect("workspace root");
        let child = root.path().join("packages").join("app");
        fs::create_dir_all(&child).expect("create child");
        let other = TempDir::new().expect("other root");

        let initial = load_workspace_trust(config_dir.path()).expect("load initial");
        assert_eq!(
            workspace_trust_prompt_state(&initial, root.path()),
            TrustPromptState::Undecided
        );

        let trusted = trust_folder(config_dir.path(), root.path()).expect("trust root");
        assert_eq!(
            workspace_trust_prompt_state(&trusted, &child),
            TrustPromptState::Trusted
        );
        assert_eq!(
            workspace_trust_prompt_state(&trusted, other.path()),
            TrustPromptState::Undecided
        );

        // "Stay in Restricted Mode" is remembered, also for folders below the decision.
        let restricted = revoke_trust(config_dir.path(), root.path()).expect("restrict root");
        assert_eq!(
            workspace_trust_prompt_state(&restricted, root.path()),
            TrustPromptState::Restricted
        );
        assert_eq!(
            workspace_trust_prompt_state(&restricted, &child),
            TrustPromptState::Restricted
        );

        let trust_all = WorkspaceTrustState {
            trust_all: true,
            ..WorkspaceTrustState::default()
        };
        assert_eq!(
            workspace_trust_prompt_state(&trust_all, other.path()),
            TrustPromptState::Trusted
        );
    }

    #[test]
    fn workspace_trust_supports_parent_inheritance_revocation_and_capability_gate() {
        let config_dir = TempDir::new().expect("config dir");
        let root = TempDir::new().expect("root dir");
        let child = root.path().join("packages").join("app");
        let sibling = TempDir::new().expect("sibling dir");
        fs::create_dir_all(&child).expect("create child");

        let initial = load_workspace_trust(config_dir.path()).expect("load initial");
        assert!(!is_path_trusted(&initial, &child));
        assert!(!is_workspace_capability_allowed(
            &initial,
            &child,
            TrustCapability::RunWorkspaceTasks
        ));

        // Trust parent -> child inherits trust, unrelated sibling stays restricted.
        let trusted_state = trust_folder(config_dir.path(), root.path()).expect("trust parent");
        assert!(is_path_trusted(&trusted_state, root.path()));
        assert!(is_path_trusted(&trusted_state, &child));
        assert!(!is_path_trusted(&trusted_state, sibling.path()));

        // Every security-sensitive capability is allowed in Trusted mode and blocked in Restricted mode.
        let all_caps = [
            TrustCapability::RunWorkspaceTasks,
            TrustCapability::SpawnWorkspaceLsp,
            TrustCapability::LoadWorkspaceExtensions,
            TrustCapability::RunGitHooks,
            TrustCapability::RunHttpScripts,
            TrustCapability::RunMcpServers,
            TrustCapability::RunAiShellCommands,
            TrustCapability::RunDevContainerPostCreate,
        ];
        for cap in all_caps {
            assert!(is_capability_allowed(TrustDecision::Trusted, cap));
            assert!(!is_capability_allowed(TrustDecision::Restricted, cap));
            assert!(is_workspace_capability_allowed(&trusted_state, &child, cap));
            assert!(!is_workspace_capability_allowed(
                &trusted_state,
                sibling.path(),
                cap
            ));
        }

        // Explicitly revoking trust on child overrides parent trust for child while keeping parent trusted.
        let revoked_child = revoke_trust(config_dir.path(), &child).expect("revoke child");
        assert!(is_path_trusted(&revoked_child, root.path()));
        assert!(!is_path_trusted(&revoked_child, &child));

        // Sibling directory with shared string prefix (`/app` vs `/app2`) must NOT inherit trust.
        // Real paths under the temp root keep this portable: on Windows a POSIX-style
        // `/workspace/app` resolves against the current drive and would never match.
        let app = root.path().join("app");
        let prefix_state = WorkspaceTrustState {
            trusted_folders: vec![normalize_trust_path(&app).expect("normalize app")],
            restricted_folders: Vec::new(),
            trust_all: false,
        };
        assert!(is_path_trusted(&prefix_state, &app.join("src")));
        assert!(!is_path_trusted(&prefix_state, &root.path().join("app2")));
    }

    #[test]
    fn redacts_multiline_pem_private_key_blocks_and_honors_prev_line_ignore() {
        let pem_block = [
            "-----BEGIN ",
            "PRIVATE KEY-----\nMIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQ\n-----END ",
            "PRIVATE KEY-----",
        ]
        .concat();
        let redacted = redact_secrets_in_text(&format!("key:\n{pem_block}\nend"));
        assert!(!redacted.contains("MIIEvQIBADAN"));
        assert!(redacted.contains("[REDACTED:PRIVATE_KEY]"));
        assert!(scan_text_for_secrets("key.pem", &redacted).is_empty());

        let ignored_next_line = format!(
            "// dc-secret-ignore\nconst k = \"{}\";\n",
            ["AKIA", "IOSFODNN7EXAMPLE"].concat()
        );
        assert!(scan_text_for_secrets("fixture.ts", &ignored_next_line).is_empty());
    }

    #[test]
    fn detects_all_secret_patterns_honors_ignore_directive_and_never_leaks_raw_secrets() {
        let fake_aws = ["AKIA", "IOSFODNN7EXAMPLE"].concat();
        let fake_gh = ["ghp_", "aBcDeFgHiJkLmNoPqRsTuVwXyZ123456"].concat();
        let fake_openai = ["sk-", "proj-AbCdEfGhIjKlMnOpQrStUvWxYz123456"].concat();
        let fake_anthropic = ["sk-ant-", "api03-AbCdEfGhIjKlMnOpQrStUvWxYz"].concat();
        let fake_google = ["AIza", "SyDaBcDeFgHiJkLmNoPqRsTuVwXyZ123456"].concat();
        let fake_stripe = ["sk_live_", "51AbCdEfGhIjKlMnOpQrStUv"].concat();
        let fake_slack = ["xoxb-", "1234567890-abcdefGHIJKL"].concat();
        let fake_pem = ["-----BEGIN ", "RSA PRIVATE KEY-----"].concat();
        let fake_basic = "https://admin:Sup3rS3cr3tPass@db.internal.local/prod";
        let fake_entropy = "MY_SERVICE_SECRET = \"9fK2mP8qR4vW7xZ1bN6cT3yL5jH0dG\"";
        let ignored_aws = ["AKIA", "IGNOREDKEY1234567890"].concat();

        let sample = format!(
            concat!(
                "aws={}\n",
                "gh={}\n",
                "openai={}\n",
                "anthropic={}\n",
                "google={}\n",
                "stripe={}\n",
                "slack={}\n",
                "{}\n",
                "url={}\n",
                "{}\n",
                "ignored={} # dc-secret-ignore\n",
            ),
            fake_aws,
            fake_gh,
            fake_openai,
            fake_anthropic,
            fake_google,
            fake_stripe,
            fake_slack,
            fake_pem,
            fake_basic,
            fake_entropy,
            ignored_aws
        );

        let findings = scan_text_for_secrets("src/config.ts", &sample);
        let rule_ids: Vec<&str> = findings.iter().map(|f| f.rule_id.as_str()).collect();
        assert!(rule_ids.contains(&"aws-access-key"));
        assert!(rule_ids.contains(&"github-pat"));
        assert!(rule_ids.contains(&"openai-api-key"));
        assert!(rule_ids.contains(&"anthropic-api-key"));
        assert!(rule_ids.contains(&"google-api-key"));
        assert!(rule_ids.contains(&"stripe-live-key"));
        assert!(rule_ids.contains(&"slack-token"));
        assert!(rule_ids.contains(&"pem-private-key"));
        assert!(rule_ids.contains(&"basic-auth-url"));
        assert!(rule_ids.contains(&"high-entropy-secret"));
        // Line 11 had `# dc-secret-ignore`, so only 10 findings must exist.
        assert_eq!(findings.len(), 10);

        // Verify ZERO raw secret values ever appear in `redacted_preview`.
        let raw_secrets = [
            fake_aws.as_str(),
            fake_gh.as_str(),
            fake_openai.as_str(),
            fake_anthropic.as_str(),
            fake_google.as_str(),
            fake_stripe.as_str(),
            fake_slack.as_str(),
            "Sup3rS3cr3tPass",
            "9fK2mP8qR4vW7xZ1bN6cT3yL5jH0dG",
        ];
        for finding in &findings {
            for secret in &raw_secrets {
                assert!(
                    !finding.redacted_preview.contains(secret),
                    "raw secret leaked in redacted_preview: {}",
                    finding.redacted_preview
                );
            }
        }

        // Verify full redaction strips every single secret cleanly.
        let redacted = redact_secrets_in_text(&sample);
        for secret in &raw_secrets {
            assert!(
                !redacted.contains(secret),
                "raw secret survived redact_secrets_in_text"
            );
        }
        assert!(scan_text_for_secrets("redacted.log", &redacted).is_empty());
    }

    #[test]
    fn parses_pnpm_npm_and_cargo_audit_json_fixtures() {
        let pnpm_json = r#"{
          "advisories": {
            "1098": {
              "module_name": "lodash",
              "title": "Prototype Pollution",
              "severity": "high",
              "github_advisory_id": "GHSA-jf85-cpcp-j695",
              "patched_versions": ">=4.17.21",
              "url": "https://github.com/advisories/GHSA-jf85-cpcp-j695",
              "findings": [{ "version": "4.17.19" }]
            }
          }
        }"#;
        let pnpm = parse_pnpm_audit_json(pnpm_json).expect("parse pnpm audit");
        assert_eq!(pnpm.len(), 1);
        assert_eq!(pnpm[0].package_name, "lodash");
        assert_eq!(pnpm[0].severity, VulnerabilitySeverity::High);
        assert_eq!(pnpm[0].fixed_version.as_deref(), Some(">=4.17.21"));

        let npm_json = r#"{
          "vulnerabilities": {
            "axios": {
              "name": "axios",
              "severity": "critical",
              "range": "<1.6.0",
              "via": [
                {
                  "source": 1094521,
                  "title": "Axios CSRF vulnerability",
                  "severity": "critical",
                  "url": "https://github.com/advisories/GHSA-wf5p-g6vw-rhxx"
                }
              ],
              "fixAvailable": { "name": "axios", "version": "1.6.0" }
            }
          }
        }"#;
        let npm = parse_npm_audit_json(npm_json).expect("parse npm audit");
        assert_eq!(npm.len(), 1);
        assert_eq!(npm[0].package_name, "axios");
        assert_eq!(npm[0].severity, VulnerabilitySeverity::Critical);
        assert_eq!(npm[0].fixed_version.as_deref(), Some(">=1.6.0"));

        let cargo_json = r#"{
          "vulnerabilities": {
            "list": [
              {
                "advisory": {
                  "id": "RUSTSEC-2023-0071",
                  "title": "Marvin Attack in rsa",
                  "url": "https://rustsec.org/advisories/RUSTSEC-2023-0071",
                  "cvss": "CVSS:3.1/AV:N/AC:H/PR:N/UI:N/S:U/C:H/I:N/A:N"
                },
                "versions": { "patched": [">=0.9.6"] },
                "package": { "name": "rsa", "version": "0.9.2" }
              }
            ]
          }
        }"#;
        let cargo = parse_cargo_audit_json(cargo_json).expect("parse cargo audit");
        assert_eq!(cargo.len(), 1);
        assert_eq!(cargo[0].package_name, "rsa");
        assert_eq!(cargo[0].advisory_id, "RUSTSEC-2023-0071");
        assert_eq!(cargo[0].severity, VulnerabilitySeverity::High);
        assert_eq!(cargo[0].fixed_version.as_deref(), Some(">=0.9.6"));

        let mocks = mock_dependency_vulnerabilities();
        assert_eq!(mocks.len(), 4);
    }

    #[test]
    fn require_trusted_workspace_in_rejects_empty_untrusted_and_revoked_paths() {
        let cfg = TempDir::new().expect("cfg tempdir");
        let ws = TempDir::new().expect("ws tempdir");
        let nested = ws.path().join("src").join("main.rs");

        // Empty path fails closed.
        let empty_err = require_trusted_workspace_in(cfg.path(), Path::new(""))
            .expect_err("empty target must fail closed");
        assert_eq!(empty_err.code, DcErrorCode::PermissionDenied);

        // Untrusted workspace and nested file both fail closed.
        let untrusted_err = require_trusted_workspace_in(cfg.path(), ws.path())
            .expect_err("untrusted workspace must fail");
        assert_eq!(untrusted_err.code, DcErrorCode::PermissionDenied);
        let nested_err = require_trusted_workspace_in(cfg.path(), &nested)
            .expect_err("untrusted nested file must fail");
        assert_eq!(nested_err.code, DcErrorCode::PermissionDenied);

        // Trusting the workspace allows both root and nested files.
        trust_folder(cfg.path(), ws.path()).expect("trust folder");
        require_trusted_workspace_in(cfg.path(), ws.path()).expect("trusted root allowed");
        require_trusted_workspace_in(cfg.path(), &nested).expect("trusted nested allowed");

        // Revoking trust blocks access again.
        revoke_trust(cfg.path(), ws.path()).expect("revoke trust");
        let revoked_err = require_trusted_workspace_in(cfg.path(), &nested)
            .expect_err("revoked workspace must fail again");
        assert_eq!(revoked_err.code, DcErrorCode::PermissionDenied);
    }

    #[test]
    fn normalize_trust_path_blocks_dotdot_and_symlink_traversal_escapes() {
        let cfg = TempDir::new().expect("cfg tempdir");
        let parent = TempDir::new().expect("parent tempdir");
        let trusted_ws = parent.path().join("trusted-ws");
        let outside_dir = parent.path().join("outside");
        std::fs::create_dir_all(&trusted_ws).expect("create trusted ws");
        std::fs::create_dir_all(&outside_dir).expect("create outside dir");

        trust_folder(cfg.path(), &trusted_ws).expect("trust workspace");

        // Critical regression: non-existent child followed by `..` escaping trusted root.
        let escape_outside = trusted_ws
            .join("nonexistent")
            .join("..")
            .join("..")
            .join("outside")
            .join("pwn.txt");
        let err1 = require_trusted_workspace_in(cfg.path(), &escape_outside)
            .expect_err("nonexistent/../.. traversal outside trusted root must be denied");
        assert_eq!(err1.code, DcErrorCode::PermissionDenied);

        let escape_trust_store = trusted_ws
            .join("ghost")
            .join("..")
            .join("..")
            .join("workspace-trust.json");
        let err2 = require_trusted_workspace_in(cfg.path(), &escape_trust_store)
            .expect_err("ghost/../../workspace-trust.json traversal must be denied");
        assert_eq!(err2.code, DcErrorCode::PermissionDenied);

        let escape_deep = trusted_ws
            .join("ghost")
            .join("..")
            .join("..")
            .join("..")
            .join("outside")
            .join("pwn.txt");
        let err3 = require_trusted_workspace_in(cfg.path(), &escape_deep)
            .expect_err("deep dotdot escape must be denied");
        assert_eq!(err3.code, DcErrorCode::PermissionDenied);

        // Internal `..` that legitimately stays inside the trusted workspace is still allowed.
        let internal_ok = trusted_ws.join("src").join("..").join("README.md");
        require_trusted_workspace_in(cfg.path(), &internal_ok)
            .expect("internal path remaining inside trusted root should be allowed");

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let link = trusted_ws.join("escape-link");
            symlink(&outside_dir, &link).expect("create escape symlink");
            let via_symlink = link.join("secret.txt");
            let err4 = require_trusted_workspace_in(cfg.path(), &via_symlink)
                .expect_err("symlink pointing outside trusted root must be denied");
            assert_eq!(err4.code, DcErrorCode::PermissionDenied);

            let via_symlink_dotdot = link.join("sub").join("..").join("..").join("secret.txt");
            let err5 = require_trusted_workspace_in(cfg.path(), &via_symlink_dotdot)
                .expect_err("symlink + dotdot escaping trusted root must be denied");
            assert_eq!(err5.code, DcErrorCode::PermissionDenied);

            // Dangling symlink pointing to a non-existent file outside the trusted workspace.
            let dangling = trusted_ws.join("dangling-escape");
            symlink(outside_dir.join("new-pwn.txt"), &dangling).expect("create dangling symlink");
            let err6 = require_trusted_workspace_in(cfg.path(), &dangling)
                .expect_err("dangling symlink targeting outside workspace must be denied");
            assert_eq!(err6.code, DcErrorCode::PermissionDenied);

            // Relative dangling symlink escaping via `..`.
            let rel_dangling = trusted_ws.join("rel-dangling");
            symlink(Path::new("../outside/future.txt"), &rel_dangling)
                .expect("create relative dangling symlink");
            let err7 = require_trusted_workspace_in(cfg.path(), &rel_dangling)
                .expect_err("relative dangling symlink escaping trusted root must be denied");
            assert_eq!(err7.code, DcErrorCode::PermissionDenied);

            // Symlink cycle must fail closed with PermissionDenied (not infinite recursion).
            let loop_a = trusted_ws.join("loop-a");
            let loop_b = trusted_ws.join("loop-b");
            symlink(&loop_b, &loop_a).expect("loop a");
            symlink(&loop_a, &loop_b).expect("loop b");
            let err8 = require_trusted_workspace_in(cfg.path(), &loop_a)
                .expect_err("symlink cycle must fail closed");
            assert_eq!(err8.code, DcErrorCode::PermissionDenied);
        }
    }
}
