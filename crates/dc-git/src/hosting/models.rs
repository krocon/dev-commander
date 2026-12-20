//! IPC DTOs, error classification, and server URL validation for VCS Hosting Accounts (Prompt 035).

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, Ipv6Addr};

use dc_core::{DcError, DcErrorCode, DcResult, redact_secrets_in_text};
use serde::{Deserialize, Serialize};
use url::Url;

/// Maximum length for bounded untrusted strings coming from hosting REST APIs.
pub const MAX_API_SHORT_TEXT_LEN: usize = 256;
pub const MAX_API_FULL_NAME_LEN: usize = 512;
pub const MAX_API_DESCRIPTION_LEN: usize = 500;
pub const MAX_SERVER_URL_LEN: usize = 512;

/// Supported Git hosting providers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
pub enum VcsHostingProvider {
    #[serde(rename = "github")]
    GitHub,
    #[serde(rename = "githubEnterprise")]
    GitHubEnterprise,
    #[serde(rename = "gitlab")]
    GitLab,
}

impl VcsHostingProvider {
    pub const fn slug(self) -> &'static str {
        match self {
            Self::GitHub => "github",
            Self::GitHubEnterprise => "github-enterprise",
            Self::GitLab => "gitlab",
        }
    }
}

/// How credentials for a [`VcsAccount`] are obtained.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum VcsAuthSource {
    /// Discovered via `gh` or `glab`; token stays in the CLI and is fetched on-demand only.
    Cli,
    /// Personal Access Token stored exclusively in the OS keyring (`dev.devcommander.vcs-tokens`).
    Token,
}

/// Current health/validation status of a connected hosting account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum VcsAccountState {
    Ok,
    TokenInvalid,
    CliUnavailable,
    Unreachable,
}

/// Persisted and IPC-visible metadata of a hosting account.
///
/// SECURITY: This struct intentionally contains NO token or secret field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct VcsAccount {
    pub id: String,
    pub provider: VcsHostingProvider,
    /// Normalized `host` or `host:port` (default ports `:443`/`:80` stripped).
    pub host: String,
    pub api_base_url: String,
    pub username: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub display_name: Option<String>,
    pub auth_source: VcsAuthSource,
    pub state: VcsAccountState,
}

/// One repository entry returned by a hosting provider API.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RemoteRepositorySummary {
    pub id: String,
    pub account_id: String,
    pub owner: String,
    pub name: String,
    pub full_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub clone_url_https: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub clone_url_ssh: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub default_branch: Option<String>,
    pub is_private: bool,
    pub is_fork: bool,
    pub is_archived: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub updated_at: Option<String>,
}

/// One paginated slice of repositories from a hosting account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RemoteRepositoryPage {
    pub items: Vec<RemoteRepositorySummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub next_cursor: Option<String>,
    /// Unix timestamp in seconds when the API rate limit resets, if reported by the server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub rate_limit_reset_at: Option<u64>,
}

/// Typed classification for hosting API and server-URL failures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum HostingFailureKind {
    Unauthorized,
    InsufficientScope,
    SsoRequired,
    RateLimited,
    NotFound,
    ValidationFailed,
    Network,
    InvalidServerUrl,
    Other,
}

impl HostingFailureKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unauthorized => "unauthorized",
            Self::InsufficientScope => "insufficientScope",
            Self::SsoRequired => "ssoRequired",
            Self::RateLimited => "rateLimited",
            Self::NotFound => "notFound",
            Self::ValidationFailed => "validationFailed",
            Self::Network => "network",
            Self::InvalidServerUrl => "invalidServerUrl",
            Self::Other => "other",
        }
    }

    /// Literal i18n keys so `pnpm i18n:check` verifies every key statically.
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::Unauthorized => "errors.hosting.unauthorized",
            Self::InsufficientScope => "errors.hosting.insufficientScope",
            Self::SsoRequired => "errors.hosting.ssoRequired",
            Self::RateLimited => "errors.hosting.rateLimited",
            Self::NotFound => "errors.hosting.notFound",
            Self::ValidationFailed => "errors.hosting.validationFailed",
            Self::Network => "errors.hosting.network",
            Self::InvalidServerUrl => "errors.hosting.invalidServerUrl",
            Self::Other => "errors.hosting.other",
        }
    }

    pub fn to_error(self, detail: &str, rate_limit_reset_at: Option<u64>) -> DcError {
        let code = match self {
            Self::Unauthorized | Self::InsufficientScope | Self::SsoRequired => {
                DcErrorCode::PermissionDenied
            }
            Self::InvalidServerUrl | Self::ValidationFailed => DcErrorCode::InvalidInput,
            Self::NotFound => DcErrorCode::NotFound,
            Self::RateLimited | Self::Network => DcErrorCode::IoError,
            Self::Other => DcErrorCode::Internal,
        };
        let safe_detail = truncate_clean(&redact_secrets_in_text(detail), 400);
        let mut params = BTreeMap::new();
        params.insert("kind".to_string(), self.as_str().to_string());
        params.insert("detail".to_string(), safe_detail.clone());
        if let Some(reset_at) = rate_limit_reset_at {
            params.insert("resetAt".to_string(), reset_at.to_string());
        }
        DcError::localized(code, self.message_key(), params, safe_detail)
    }
}

/// Validated, normalized server coordinates for a hosting account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedServerUrl {
    /// `"https"` or (strictly for loopback) `"http"`.
    pub scheme: String,
    /// Lowercased `host` or `host:port` (default port `:443`/`:80` stripped).
    pub host: String,
    pub api_base_url: String,
    pub web_base_url: String,
    pub is_loopback: bool,
}

/// Strictly checks whether a host (with optional `:port`) is a local loopback address
/// (`localhost`, `127.0.0.0/8`, `::1`). Private LAN ranges are NOT loopback.
pub fn is_strict_loopback_host(host_port: &str) -> bool {
    let bare = if let Some(rest) = host_port.strip_prefix('[') {
        rest.split(']').next().unwrap_or_default()
    } else {
        host_port.split(':').next().unwrap_or_default()
    }
    .to_ascii_lowercase();

    if bare == "localhost" {
        return true;
    }
    if let Ok(ip) = bare.parse::<Ipv4Addr>() {
        return ip.is_loopback();
    }
    if let Ok(ip) = bare.parse::<Ipv6Addr>() {
        return ip.is_loopback();
    }
    false
}

/// Formats `host` (lowercased, IPv6 bracketed) plus `:port` only when non-default for `scheme`.
pub fn format_normalized_host_port(url: &Url) -> Option<String> {
    let host = url.host_str()?.to_ascii_lowercase();
    if host.is_empty() || host.starts_with('-') || host.starts_with('.') {
        return None;
    }
    let port = url.port();
    let default_port = match url.scheme() {
        "https" => Some(443),
        "http" => Some(80),
        _ => None,
    };
    let effective_port = port.filter(|p| Some(*p) != default_port);
    match effective_port {
        Some(p) => Some(format!("{host}:{p}")),
        None => Some(host),
    }
}

/// Validates and normalizes a hosting server URL according to Prompt 035 Section 2.A.5:
/// - `https://` required; `http://` strictly allowed ONLY for loopback (`localhost`, `127.0.0.0/8`, `::1`).
/// - No userinfo, no query, no fragment, no control characters, no `.` or `..` path segments.
/// - Optional clean base path allowed (e.g. `https://git.corp.example/gitlab`).
/// - Scheme-less hostnames (e.g. `gitlab.com`, `git.corp.example`) default to `https://`.
pub fn normalize_server_url(
    provider: VcsHostingProvider,
    raw: Option<&str>,
) -> DcResult<NormalizedServerUrl> {
    if provider == VcsHostingProvider::GitHub {
        return Ok(NormalizedServerUrl {
            scheme: "https".to_string(),
            host: "github.com".to_string(),
            api_base_url: "https://api.github.com".to_string(),
            web_base_url: "https://github.com".to_string(),
            is_loopback: false,
        });
    }

    let trimmed = raw.map(str::trim).unwrap_or("");
    let effective_raw = if trimmed.is_empty() {
        if provider == VcsHostingProvider::GitLab {
            "https://gitlab.com"
        } else {
            return Err(HostingFailureKind::InvalidServerUrl
                .to_error("Enter a GitHub Enterprise server URL", None));
        }
    } else {
        trimmed
    };

    if effective_raw.len() > MAX_SERVER_URL_LEN
        || effective_raw.chars().any(char::is_control)
        || effective_raw.chars().any(char::is_whitespace)
    {
        return Err(HostingFailureKind::InvalidServerUrl.to_error(
            "Server URL contains invalid characters or is too long",
            None,
        ));
    }

    // Reject path-tricks and embedded credentials before URL parsing can normalize them away.
    let lower_raw = effective_raw.to_ascii_lowercase();
    if lower_raw.contains("%2e") || lower_raw.contains('\\') {
        return Err(HostingFailureKind::InvalidServerUrl
            .to_error("Server URL contains forbidden path characters", None));
    }

    let candidate = if effective_raw.contains("://") {
        effective_raw.to_string()
    } else {
        // Reject non-HTTP schemes like `javascript:alert(1)`, `file:/etc/passwd`, `ext::sh`.
        let before_slash = effective_raw.split('/').next().unwrap_or(effective_raw);
        let looks_like_host_port = if before_slash.starts_with('[') {
            before_slash.contains(']')
        } else if let Some((_, after_colon)) = before_slash.split_once(':') {
            !after_colon.is_empty()
                && after_colon.len() <= 5
                && after_colon.chars().all(|c| c.is_ascii_digit())
        } else {
            true
        };
        if !looks_like_host_port || effective_raw.contains("::") && !before_slash.starts_with('[') {
            return Err(HostingFailureKind::InvalidServerUrl.to_error(
                "Server URL must use https:// (or http:// for localhost)",
                None,
            ));
        }
        format!("https://{effective_raw}")
    };

    // Check raw path segments BEFORE `url::Url::parse` resolves `/../` away!
    if let Some((_, after_scheme)) = candidate.split_once("://")
        && let Some((_, raw_path)) = after_scheme.split_once('/')
    {
        let path_only = raw_path.split(['?', '#']).next().unwrap_or(raw_path);
        for seg in path_only.split('/') {
            if seg == "." || seg == ".." {
                return Err(HostingFailureKind::InvalidServerUrl.to_error(
                    "Server URL must not contain '.' or '..' path segments",
                    None,
                ));
            }
        }
    }

    let parsed = Url::parse(&candidate).map_err(|_| {
        HostingFailureKind::InvalidServerUrl.to_error("Invalid server URL format", None)
    })?;

    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(HostingFailureKind::InvalidServerUrl
            .to_error("Server URL must not contain credentials or userinfo", None));
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(HostingFailureKind::InvalidServerUrl.to_error(
            "Server URL must not contain query parameters or fragments",
            None,
        ));
    }

    let scheme = parsed.scheme().to_ascii_lowercase();
    let Some(host) = format_normalized_host_port(&parsed) else {
        return Err(HostingFailureKind::InvalidServerUrl
            .to_error("Server URL must specify a valid host", None));
    };
    let is_loopback = is_strict_loopback_host(&host);

    match scheme.as_str() {
        "https" => {}
        "http" if is_loopback => {}
        "http" => {
            return Err(HostingFailureKind::InvalidServerUrl.to_error(
                "Plain http:// is only allowed for local loopback servers (localhost / 127.0.0.1)",
                None,
            ));
        }
        _ => {
            return Err(HostingFailureKind::InvalidServerUrl.to_error(
                "Only https:// (or http:// for localhost) is supported",
                None,
            ));
        }
    }

    // Validate host characters (excluding brackets for IPv6).
    let bare_host = parsed.host_str().unwrap_or_default();
    if !bare_host.starts_with('[')
        && !bare_host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    {
        return Err(HostingFailureKind::InvalidServerUrl
            .to_error("Server host contains unsupported characters", None));
    }

    let mut clean_path = parsed.path().trim_end_matches('/').to_string();
    if clean_path == "/" {
        clean_path.clear();
    }
    for seg in clean_path.split('/').filter(|s| !s.is_empty()) {
        if seg == "." || seg == ".." {
            return Err(HostingFailureKind::InvalidServerUrl.to_error(
                "Server URL must not contain '.' or '..' path segments",
                None,
            ));
        }
    }

    match provider {
        VcsHostingProvider::GitHub => unreachable!(),
        VcsHostingProvider::GitHubEnterprise => {
            if let Some(stripped) = clean_path.strip_suffix("/api/v3") {
                clean_path = stripped.trim_end_matches('/').to_string();
            }
            let web_base_url = format!("{scheme}://{host}{clean_path}");
            // GitHub Enterprise Cloud Data Residency (`*.ghe.com`) uses `https://api.<tenant>.ghe.com`
            // rather than `/api/v3` (verified against GitHub REST docs 2026-12-19).
            let api_base_url = if scheme == "https"
                && clean_path.is_empty()
                && !host.contains(':')
                && host.ends_with(".ghe.com")
                && !host.starts_with("api.")
            {
                format!("https://api.{host}")
            } else {
                format!("{web_base_url}/api/v3")
            };
            Ok(NormalizedServerUrl {
                scheme,
                host,
                api_base_url,
                web_base_url,
                is_loopback,
            })
        }
        VcsHostingProvider::GitLab => {
            if let Some(stripped) = clean_path.strip_suffix("/api/v4") {
                clean_path = stripped.trim_end_matches('/').to_string();
            }
            let web_base_url = format!("{scheme}://{host}{clean_path}");
            let api_base_url = format!("{web_base_url}/api/v4");
            Ok(NormalizedServerUrl {
                scheme,
                host,
                api_base_url,
                web_base_url,
                is_loopback,
            })
        }
    }
}

/// Builds the browser URL where a user can generate a Personal Access Token for a provider/host.
pub fn token_creation_url_for_account(
    provider: VcsHostingProvider,
    server_url: Option<&str>,
) -> Option<String> {
    let normalized = normalize_server_url(provider, server_url).ok()?;
    let path = match provider {
        VcsHostingProvider::GitHub | VcsHostingProvider::GitHubEnterprise => "/settings/tokens",
        VcsHostingProvider::GitLab => "/-/user_settings/personal_access_tokens",
    };
    Some(format!("{}{path}", normalized.web_base_url))
}

/// Truncates an untrusted API string to `max_chars` Unicode scalar values, stripping control chars.
pub(crate) fn truncate_clean(raw: &str, max_chars: usize) -> String {
    let cleaned: String = raw
        .chars()
        .map(|ch| {
            if ch.is_control() && ch != ' ' {
                ' '
            } else {
                ch
            }
        })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        trimmed.chars().take(max_chars).collect()
    }
}

/// Validates an untrusted clone URL returned by a hosting API:
/// - Must pass [`crate::clone::validate_clone_url`].
/// - For HTTP(S): scheme must be `https` (or `http` strictly when account host is loopback),
///   no embedded credentials, and normalized host+port must EXACTLY match `account_host`.
pub(crate) fn sanitize_api_https_clone_url(
    raw: Option<&str>,
    account_host: &str,
) -> Option<String> {
    let url_str = raw?.trim();
    if url_str.is_empty() {
        return None;
    }
    let info = crate::clone::validate_clone_url(url_str).ok()?;
    if info.userinfo.is_some() {
        return None;
    }
    let parsed = Url::parse(&info.url).ok()?;
    let scheme = parsed.scheme().to_ascii_lowercase();
    let host_port = format_normalized_host_port(&parsed)?;
    let account_norm = account_host.to_ascii_lowercase();
    if host_port != account_norm {
        return None;
    }
    match scheme.as_str() {
        "https" => Some(info.display_url),
        "http" if is_strict_loopback_host(&account_norm) => Some(info.display_url),
        _ => None,
    }
}

/// Validates an untrusted SSH clone URL returned by a hosting API:
/// - Must pass [`crate::clone::validate_clone_url`].
/// - Must be `ssh://`, `git+ssh://`, `ssh+git://`, or SCP `user@host:path` matching the account hostname.
pub(crate) fn sanitize_api_ssh_clone_url(raw: Option<&str>, account_host: &str) -> Option<String> {
    let url_str = raw?.trim();
    if url_str.is_empty() {
        return None;
    }
    let info = crate::clone::validate_clone_url(url_str).ok()?;
    if info.userinfo.is_some() {
        return None;
    }
    let account_bare = bare_hostname(account_host);
    let remote = crate::hosting_links::parse_remote_url(&info.url).ok()?;
    let is_ssh_form = info.url.to_ascii_lowercase().starts_with("ssh://")
        || info.url.to_ascii_lowercase().starts_with("git+ssh://")
        || info.url.to_ascii_lowercase().starts_with("ssh+git://")
        || !info.url.contains("://");
    if !is_ssh_form {
        return None;
    }
    if bare_hostname(&remote.host) != account_bare {
        return None;
    }
    Some(info.display_url)
}

/// Validates an untrusted browser URL (`html_url` / `web_url`) returned by a hosting API:
/// must use `https://` (or `http://` strictly for loopback), contain no embedded credentials,
/// and match `account_host` exactly.
pub(crate) fn sanitize_api_web_url(raw: Option<&str>, account_host: &str) -> Option<String> {
    let url_str = raw?.trim();
    if url_str.is_empty() || url_str.chars().any(char::is_control) {
        return None;
    }
    let parsed = Url::parse(url_str).ok()?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    let scheme = parsed.scheme().to_ascii_lowercase();
    let host_port = format_normalized_host_port(&parsed)?;
    let account_norm = account_host.to_ascii_lowercase();
    if host_port != account_norm {
        return None;
    }
    match scheme.as_str() {
        "https" => Some(parsed.into()),
        "http" if is_strict_loopback_host(&account_norm) => Some(parsed.into()),
        _ => None,
    }
}

pub(crate) fn bare_hostname(host_port: &str) -> String {
    if let Some(rest) = host_port.strip_prefix('[') {
        rest.split(']')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase()
    } else {
        host_port
            .split(':')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase()
    }
}
