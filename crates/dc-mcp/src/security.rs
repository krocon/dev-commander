//! Security primitives for `crates/dc-mcp`:
//! - Constant-time token comparison
//! - CSPRNG bearer token / session ID generation (`getrandom`)
//! - Strict `Origin` validation against DNS rebinding
//! - HTTPS-only URL validation (loopback exemption)
//! - Safe `${VAR}` / `${env:VAR}` runtime expansion without secret leaks
//! - Secret redaction & `McpSecretStore` trait (backed by `dc_ai::credentials::OsKeyringStore`)
//! - Atomic `0600` discovery lockfile writes on Unix
//! - SHA-256 project MCP server signature & persistent approval store

use crate::models::{
    IDE_MCP_LOCKFILE_NAME, IdeMcpLockfile, MCP_PROJECT_APPROVALS_FILE_NAME, MCP_SERVERS_FILE_NAME,
    McpAuthKind, McpProjectApprovalRecord, McpServerConfig, McpTransportKind,
};
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_json, read_json_optional};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

/// Abstract OS-keychain / secret storage trait so `dc-mcp` stays independent of `dc-ai`
/// while seamlessly plugging into `dc_ai::credentials::OsKeyringStore` / `InMemorySecretStore`.
pub trait McpSecretStore: Send + Sync {
    fn get_secret(&self, account: &str) -> DcResult<Option<String>>;
    fn set_secret(&self, account: &str, secret: &str) -> DcResult<()>;
    fn delete_secret(&self, account: &str) -> DcResult<bool>;
}

/// Deterministic in-memory secret store for tests.
#[derive(Debug, Default)]
pub struct InMemoryMcpSecretStore {
    entries: RwLock<BTreeMap<String, String>>,
}

impl InMemoryMcpSecretStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl McpSecretStore for InMemoryMcpSecretStore {
    fn get_secret(&self, account: &str) -> DcResult<Option<String>> {
        let guard = self
            .entries
            .read()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "secret store lock poisoned"))?;
        Ok(guard.get(account).cloned())
    }

    fn set_secret(&self, account: &str, secret: &str) -> DcResult<()> {
        let mut guard = self
            .entries
            .write()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "secret store lock poisoned"))?;
        guard.insert(account.to_string(), secret.to_string());
        Ok(())
    }

    fn delete_secret(&self, account: &str) -> DcResult<bool> {
        let mut guard = self
            .entries
            .write()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "secret store lock poisoned"))?;
        Ok(guard.remove(account).is_some())
    }
}

/// Returns current UNIX epoch milliseconds.
pub fn current_epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Constant-time equality comparison for bearer tokens and secrets.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Encodes bytes as lowercase hexadecimal.
pub fn encode_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Encodes bytes using RFC 4648 URL-safe Base64 without padding (`base64url`).
pub fn encode_base64url_nopad(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        }
    }
    out
}

/// Generates a cryptographically secure random hex token of `num_bytes` entropy.
pub fn generate_random_hex(num_bytes: usize) -> DcResult<String> {
    let mut buf = vec![0u8; num_bytes];
    getrandom::fill(&mut buf).map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("OS CSPRNG failed to generate MCP token: {err}"),
        )
    })?;
    Ok(encode_hex_lower(&buf))
}

/// Generates a cryptographically secure random `base64url` string of `num_bytes` entropy.
pub fn generate_random_base64url(num_bytes: usize) -> DcResult<String> {
    let mut buf = vec![0u8; num_bytes];
    getrandom::fill(&mut buf).map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("OS CSPRNG failed to generate PKCE/state token: {err}"),
        )
    })?;
    Ok(encode_base64url_nopad(&buf))
}

/// Computes SHA-256 hex digest of `input`.
pub fn sha256_hex(input: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input);
    encode_hex_lower(&hasher.finalize())
}

/// Returns a deterministic, valid OS-keychain account name (`[A-Z0-9_]+`) for an MCP server's
/// OAuth token payload, compatible with `dc_ai::credentials::validate_secret_account`.
pub fn oauth_keychain_account(server_id: &str, url: &str) -> String {
    let digest = sha256_hex(format!("{server_id}\0{url}").as_bytes());
    format!("DC_MCP_OAUTH_{}", digest[..20].to_ascii_uppercase())
}

/// Returns `true` if `host` refers to the local loopback interface (`localhost`, IPv4 `127.0.0.0/8`
/// via [`std::net::Ipv4Addr::is_loopback`], or IPv6 `::1` via [`std::net::Ipv6Addr::is_loopback`]).
pub fn is_loopback_host(host: &str) -> bool {
    let lower = host.trim().to_ascii_lowercase();
    if lower == "localhost" {
        return true;
    }
    let unbracketed = lower
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(&lower);
    if let Ok(v4) = unbracketed.parse::<std::net::Ipv4Addr>() {
        return v4.is_loopback();
    }
    if let Ok(v6) = unbracketed.parse::<std::net::Ipv6Addr>() {
        return v6.is_loopback();
    }
    false
}

/// Validates that an MCP / OAuth endpoint URL uses `https://`, or `http://` strictly for loopback
/// addresses (`localhost`, `127.0.0.1`, `[::1]`), with no embedded credentials or control chars.
pub fn validate_mcp_url(raw_url: &str) -> DcResult<reqwest::Url> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "MCP URL must be a valid URL without control characters",
        ));
    }
    let parsed = reqwest::Url::parse(trimmed).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid MCP URL '{trimmed}': {err}"),
        )
    })?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "MCP URL must not contain embedded username/password credentials",
        ));
    }
    let Some(host) = parsed.host_str() else {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "MCP URL must include a host",
        ));
    };
    match parsed.scheme() {
        "https" => Ok(parsed),
        "http" => {
            if is_loopback_host(host) {
                Ok(parsed)
            } else {
                Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    format!(
                        "Insecure http:// MCP URL is only allowed for loopback hosts (localhost / 127.0.0.1 / [::1]); use https:// for '{host}'"
                    ),
                ))
            }
        }
        other => Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Unsupported URL scheme '{other}' for MCP endpoint; use https://"),
        )),
    }
}

/// Validates the HTTP `Origin` header on requests hitting the local IDE MCP Server (DNS rebinding
/// protection per MCP Streamable HTTP specification).
///
/// - Absent `Origin` header is allowed (standard for CLI/non-browser MCP clients like `dc mcp`).
/// - Present `Origin` header MUST be a loopback origin (`http://127.0.0.1`, `http://localhost`,
///   `http://[::1]`, or `tauri://localhost` / `https://tauri.localhost`).
/// - `"null"` and any external domain are strictly rejected.
pub fn validate_ide_server_origin(origin: Option<&str>) -> bool {
    let Some(raw) = origin.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    if raw.eq_ignore_ascii_case("null") {
        return false;
    }
    let Ok(parsed) = reqwest::Url::parse(raw) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    match parsed.scheme() {
        "http" | "https" => is_loopback_host(host) || host.eq_ignore_ascii_case("tauri.localhost"),
        "tauri" => host.eq_ignore_ascii_case("localhost"),
        _ => false,
    }
}

/// Validates an environment variable identifier (`[A-Za-z_][A-Za-z0-9_]*`).
pub fn is_valid_env_var_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Returns `true` if `value` resembles a raw API key, GitHub token, or bearer token literal.
pub fn looks_like_raw_secret(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return false;
    }
    // Allow placeholder expressions like `Bearer ${MY_TOKEN}` or `${API_KEY}`.
    if trimmed.contains("${") {
        // Check if any non-placeholder literal segment still looks like a raw secret.
        let stripped = strip_env_placeholders(trimmed);
        return raw_secret_heuristic(&stripped);
    }
    raw_secret_heuristic(trimmed)
}

fn raw_secret_heuristic(trimmed: &str) -> bool {
    let t = trimmed.trim();
    if t.is_empty() {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("bearer ") {
        let token = rest.trim();
        return !token.is_empty();
    }
    t.starts_with("sk-")
        || t.starts_with("AIza")
        || t.starts_with("ghp_")
        || t.starts_with("github_pat_")
        || t.starts_with("xoxb-")
        || lower.contains("sk-ant-")
        || lower.contains("sk-proj-")
}

fn strip_env_placeholders(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        if let Some(end) = after.find('}') {
            rest = &after[end + 1..];
        } else {
            out.push_str(&rest[start..]);
            break;
        }
    }
    out.push_str(rest);
    out
}

/// Expands `${VAR}` and `${env:VAR}` placeholders using `lookup`.
///
/// Only valid environment variable identifiers are expanded. Unset variables expand to empty
/// string or return an error when `require_present` is true. Never embeds expanded secrets in errors.
pub fn expand_env_placeholders_with<F>(
    input: &str,
    require_present: bool,
    mut lookup: F,
) -> DcResult<String>
where
    F: FnMut(&str) -> Option<String>,
{
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        };
        let raw_expr = after[..end].trim();
        let var_name = raw_expr.strip_prefix("env:").unwrap_or(raw_expr).trim();
        if !is_valid_env_var_name(var_name) {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Invalid environment variable placeholder '${{{raw_expr}}}'"),
            ));
        }
        match lookup(var_name) {
            Some(val) => out.push_str(&val),
            None if require_present => {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Required environment variable '{var_name}' is not set"),
                ));
            }
            None => {}
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// Expands `${VAR}` / `${env:VAR}` placeholders using process environment variables.
pub fn expand_env_placeholders(input: &str, require_present: bool) -> DcResult<String> {
    expand_env_placeholders_with(input, require_present, |name| std::env::var(name).ok())
}

/// Scrubs recognizable API keys, bearer tokens, and `key=` parameters from text/error messages.
pub fn redact_secrets_in_text(input: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let mut rest = input;

    while !rest.is_empty() {
        if let Some((prefix_len, after_prefix)) = match_secret_prefix(rest) {
            result.push_str(&rest[..prefix_len]);
            let token_len = after_prefix
                .find(|c: char| {
                    c.is_whitespace() || matches!(c, '"' | '\'' | '&' | ',' | ';' | ')' | ']')
                })
                .unwrap_or(after_prefix.len());
            if token_len > 0 {
                result.push_str("[REDACTED]");
                rest = &after_prefix[token_len..];
            } else {
                rest = after_prefix;
            }
            continue;
        }
        if let Some(ch) = rest.chars().next() {
            result.push(ch);
            rest = &rest[ch.len_utf8()..];
        } else {
            break;
        }
    }
    result
}

fn match_secret_prefix(text: &str) -> Option<(usize, &str)> {
    const LABELED_PREFIXES: &[&str] = &[
        "Bearer ",
        "bearer ",
        "Authorization: Bearer ",
        "authorization: bearer ",
        "x-api-key: ",
        "x-goog-api-key: ",
        "api_key=",
        "access_token=",
        "refresh_token=",
        "key=",
    ];
    for prefix in LABELED_PREFIXES {
        if let Some(after) = text.strip_prefix(prefix) {
            return Some((prefix.len(), after));
        }
    }
    const RAW_TOKEN_PREFIXES: &[&str] = &[
        "sk-ant-",
        "sk-proj-",
        "sk-",
        "AIza",
        "ghp_",
        "github_pat_",
        "xoxb-",
    ];
    for prefix in RAW_TOKEN_PREFIXES {
        if text.starts_with(prefix) {
            return Some((0, text));
        }
    }
    None
}

// ---------------------------------------------------------------------------
// MCP Server Config Persistence & Validation
// ---------------------------------------------------------------------------

static EXTENSION_MCP_SERVERS: std::sync::OnceLock<std::sync::RwLock<Vec<McpServerConfig>>> =
    std::sync::OnceLock::new();

fn extension_mcp_store() -> &'static std::sync::RwLock<Vec<McpServerConfig>> {
    EXTENSION_MCP_SERVERS.get_or_init(|| std::sync::RwLock::new(Vec::new()))
}

/// Replaces the active process-wide extension-contributed MCP servers (trusted mode only).
pub fn sync_extension_mcp_servers(servers: Vec<McpServerConfig>) {
    if let Ok(mut guard) = extension_mcp_store().write() {
        *guard = servers;
    }
}

/// Returns all currently active extension-contributed MCP servers.
pub fn list_extension_mcp_servers() -> Vec<McpServerConfig> {
    extension_mcp_store()
        .read()
        .map(|g| g.clone())
        .unwrap_or_default()
}

/// Loads configured MCP servers from `<config_dir>/mcp_servers.json` merged with active
/// extension-contributed MCP servers (deduplicated by `id`).
pub fn load_mcp_servers(config_dir: &Path) -> DcResult<Vec<McpServerConfig>> {
    load_mcp_servers_with_trust(config_dir, true)
}

/// Trust-aware variant of [`load_mcp_servers`]: only merges active extension-contributed MCP
/// servers (`ext:*`) when `workspace_trusted` is `true` (fail-closed in Restricted Mode).
pub fn load_mcp_servers_with_trust(
    config_dir: &Path,
    workspace_trusted: bool,
) -> DcResult<Vec<McpServerConfig>> {
    let target = config_dir.join(MCP_SERVERS_FILE_NAME);
    let mut servers: Vec<McpServerConfig> = read_json_optional(&target)?.unwrap_or_default();
    if workspace_trusted {
        for ext in list_extension_mcp_servers() {
            if !servers.iter().any(|s| s.id == ext.id) {
                servers.push(ext);
            }
        }
    }
    Ok(servers)
}

/// Validates and atomically persists user MCP server configurations to `<config_dir>/mcp_servers.json`.
/// Ephemeral extension-contributed servers (`ext:*`) are excluded from user config persistence.
pub fn save_mcp_servers(config_dir: &Path, servers: &[McpServerConfig]) -> DcResult<()> {
    let persisted: Vec<&McpServerConfig> = servers
        .iter()
        .filter(|s| !s.id.starts_with("ext:"))
        .collect();
    for server in &persisted {
        validate_mcp_server(server)?;
    }
    let target = config_dir.join(MCP_SERVERS_FILE_NAME);
    atomic_write_json(&target, &persisted)
}

/// Validates an MCP server configuration and blocks plaintext secret persistence.
pub fn validate_mcp_server(server: &McpServerConfig) -> DcResult<()> {
    if server.id.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "MCP server id must not be empty",
        ));
    }
    if server.name.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "MCP server name must not be empty",
        ));
    }
    match server.transport {
        McpTransportKind::Stdio => {
            if server.command.trim().is_empty() {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "MCP server command must not be empty for stdio transport",
                ));
            }
        }
        McpTransportKind::Sse | McpTransportKind::StreamableHttp => {
            let Some(url) = server
                .url
                .as_deref()
                .map(str::trim)
                .filter(|u| !u.is_empty())
            else {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "MCP server url must not be empty for HTTP/SSE transport",
                ));
            };
            validate_mcp_url(url)?;
        }
    }
    for arg in &server.args {
        if looks_like_raw_secret(arg) {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "MCP server args must not contain raw API keys or bearer tokens; use ${ENV_VAR} instead",
            ));
        }
    }
    for (k, v) in &server.env {
        if k.trim().is_empty() || looks_like_raw_secret(v) {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "MCP server env entries must not embed raw API keys or bearer tokens; use ${ENV_VAR} instead",
            ));
        }
    }
    for (k, v) in &server.headers {
        let key_trim = k.trim();
        if key_trim.is_empty()
            || key_trim.chars().any(char::is_control)
            || v.chars().any(char::is_control)
        {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "MCP server header names and values must be valid HTTP header strings",
            ));
        }
        if looks_like_raw_secret(v) {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "MCP server headers must not embed raw bearer tokens or API keys; use ${ENV_VAR} placeholders instead",
            ));
        }
    }
    if server.auth_kind == McpAuthKind::Bearer
        && let Some(env_var) = server.bearer_token_env_var.as_deref().map(str::trim)
        && !env_var.is_empty()
        && !is_valid_env_var_name(env_var)
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "bearerTokenEnvVar must be a valid environment variable name (e.g. MY_MCP_TOKEN)",
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Project MCP Server Signature & Persistent Approval Store
// ---------------------------------------------------------------------------

/// Computes a deterministic SHA-256 signature over the executable/network spec of an MCP server.
/// Any change to transport, command, args, URL, env, headers, or auth invalidates prior approvals.
pub fn compute_mcp_server_signature(cfg: &McpServerConfig) -> String {
    let canonical = serde_json::json!({
        "id": cfg.id,
        "transport": cfg.transport,
        "command": cfg.command,
        "args": cfg.args,
        "url": cfg.url,
        "env": cfg.env,
        "headers": cfg.headers,
        "authKind": cfg.auth_kind,
        "bearerTokenEnvVar": cfg.bearer_token_env_var,
        "oauth": cfg.oauth,
    });
    let bytes = serde_json::to_vec(&canonical).unwrap_or_default();
    sha256_hex(&bytes)
}

fn canonical_workspace_key(workspace_root: &Path) -> String {
    std::fs::canonicalize(workspace_root)
        .unwrap_or_else(|_| workspace_root.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

/// Loads all persisted project MCP server approvals from `<config_dir>/mcp_project_approvals.json`.
pub fn load_project_mcp_approvals(config_dir: &Path) -> DcResult<Vec<McpProjectApprovalRecord>> {
    let target = config_dir.join(MCP_PROJECT_APPROVALS_FILE_NAME);
    Ok(read_json_optional(&target)?.unwrap_or_default())
}

/// Returns `true` if `(workspace_root, server_id, signature_sha256)` has been explicitly approved.
pub fn is_project_mcp_server_approved(
    config_dir: &Path,
    workspace_root: &Path,
    server_id: &str,
    signature_sha256: &str,
) -> DcResult<bool> {
    let ws_key = canonical_workspace_key(workspace_root);
    let records = load_project_mcp_approvals(config_dir)?;
    Ok(records.iter().any(|r| {
        r.workspace_root == ws_key
            && r.server_id == server_id
            && r.signature_sha256 == signature_sha256
    }))
}

/// Persists explicit user approval for a project-scoped MCP server spec hash.
pub fn approve_project_mcp_server(
    config_dir: &Path,
    workspace_root: &Path,
    server_id: &str,
    signature_sha256: &str,
) -> DcResult<()> {
    let ws_key = canonical_workspace_key(workspace_root);
    let mut records = load_project_mcp_approvals(config_dir)?;
    records.retain(|r| !(r.workspace_root == ws_key && r.server_id == server_id));
    records.push(McpProjectApprovalRecord {
        workspace_root: ws_key,
        server_id: server_id.to_string(),
        signature_sha256: signature_sha256.to_string(),
        approved_at_ms: current_epoch_ms(),
    });
    let target = config_dir.join(MCP_PROJECT_APPROVALS_FILE_NAME);
    atomic_write_json(&target, &records)
}

// ---------------------------------------------------------------------------
// Discovery Lockfile (Atomic write + 0600 permissions on Unix)
// ---------------------------------------------------------------------------

/// Default path for the IDE MCP Server discovery lockfile inside `config_dir`.
pub fn ide_mcp_lockfile_path(config_dir: &Path) -> PathBuf {
    config_dir.join(IDE_MCP_LOCKFILE_NAME)
}

/// Atomically writes the IDE MCP Server discovery lockfile with strict `0600` permissions on Unix.
pub fn write_ide_mcp_lockfile(path: &Path, lockfile: &IdeMcpLockfile) -> DcResult<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
    }
    let bytes = serde_json::to_vec_pretty(lockfile).map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("Failed to serialize IDE MCP lockfile: {err}"),
        )
    })?;

    let tmp_suffix = generate_random_hex(8).unwrap_or_else(|_| "tmp".to_string());
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(IDE_MCP_LOCKFILE_NAME);
    let tmp_path = path.with_file_name(format!(".{file_name}.{tmp_suffix}.tmp"));

    write_owner_only_file(&tmp_path, &bytes)?;
    std::fs::rename(&tmp_path, path).map_err(|err| {
        let _ = std::fs::remove_file(&tmp_path);
        DcError::from_io(err, path)
    })?;
    Ok(())
}

#[cfg(unix)]
fn write_owner_only_file(path: &Path, bytes: &[u8]) -> DcResult<()> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map_err(|err| DcError::from_io(err, path))?;
    file.write_all(bytes)
        .map_err(|err| DcError::from_io(err, path))?;
    file.sync_all().map_err(|err| DcError::from_io(err, path))?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        .map_err(|err| DcError::from_io(err, path))?;
    Ok(())
}

#[cfg(not(unix))]
fn write_owner_only_file(path: &Path, bytes: &[u8]) -> DcResult<()> {
    use std::io::Write;

    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|err| DcError::from_io(err, path))?;
    file.write_all(bytes)
        .map_err(|err| DcError::from_io(err, path))?;
    file.sync_all().map_err(|err| DcError::from_io(err, path))?;
    Ok(())
}

/// Reads and parses the IDE MCP Server discovery lockfile.
pub fn read_ide_mcp_lockfile(path: &Path) -> DcResult<IdeMcpLockfile> {
    let raw = std::fs::read_to_string(path).map_err(|err| DcError::from_io(err, path))?;
    serde_json::from_str(&raw).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid IDE MCP lockfile at {}: {err}", path.display()),
        )
    })
}

/// Safely removes the lockfile if it still belongs to the same PID/token (avoids deleting a newer
/// IDE instance's lockfile on overlapping restarts).
pub fn remove_ide_mcp_lockfile_if_owned(path: &Path, expected_token: &str) {
    if let Ok(existing) = read_ide_mcp_lockfile(path)
        && constant_time_eq(existing.token.as_bytes(), expected_token.as_bytes())
    {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn constant_time_eq_and_origin_validation_work_strictly() {
        assert!(constant_time_eq(b"secret123", b"secret123"));
        assert!(!constant_time_eq(b"secret123", b"secret124"));
        assert!(!constant_time_eq(b"short", b"longer"));

        assert!(validate_ide_server_origin(None));
        assert!(validate_ide_server_origin(Some("http://127.0.0.1:1460")));
        assert!(validate_ide_server_origin(Some("http://localhost:3000")));
        assert!(validate_ide_server_origin(Some("http://[::1]:8080")));
        assert!(validate_ide_server_origin(Some("tauri://localhost")));
        assert!(validate_ide_server_origin(Some("https://tauri.localhost")));

        assert!(!validate_ide_server_origin(Some("null")));
        assert!(!validate_ide_server_origin(Some(
            "https://evil.example.com"
        )));
        assert!(!validate_ide_server_origin(Some(
            "http://192.168.1.50:8080"
        )));
        assert!(!validate_ide_server_origin(Some("file:///etc/passwd")));
        assert!(!validate_ide_server_origin(Some("http://127.evil.com")));
        assert!(!validate_ide_server_origin(Some(
            "https://127.0.0.1.nip.io:8080"
        )));
        assert!(!validate_ide_server_origin(Some(
            "http://localhost.evil.com"
        )));
    }

    #[test]
    fn loopback_host_and_url_validation_reject_lookalike_domains() {
        assert!(is_loopback_host("localhost"));
        assert!(is_loopback_host("LOCALHOST"));
        assert!(is_loopback_host("127.0.0.1"));
        assert!(is_loopback_host("127.0.1.1"));
        assert!(is_loopback_host("::1"));
        assert!(is_loopback_host("[::1]"));

        for spoofed in [
            "127.evil.com",
            "127.0.0.1.nip.io",
            "127.0.0.1.evil.example",
            "localhost.evil.com",
            "[::1].evil.com",
            "127.0.0.999",
            "192.168.1.1",
            "0.0.0.0",
        ] {
            assert!(
                !is_loopback_host(spoofed),
                "is_loopback_host must reject spoofed host '{spoofed}'"
            );
            assert!(
                !validate_ide_server_origin(Some(&format!("http://{spoofed}:1460"))),
                "validate_ide_server_origin must reject spoofed origin '{spoofed}'"
            );
            assert!(
                validate_mcp_url(&format!("http://{spoofed}:8080/mcp")).is_err(),
                "validate_mcp_url must reject insecure http:// for spoofed host '{spoofed}'"
            );
        }

        assert!(validate_mcp_url("http://127.0.0.1:8080/mcp").is_ok());
        assert!(validate_mcp_url("http://localhost:8080/mcp").is_ok());
        assert!(validate_mcp_url("http://[::1]:8080/mcp").is_ok());
        assert!(validate_mcp_url("https://mcp.example.com/mcp").is_ok());
    }

    #[test]
    fn env_placeholder_expansion_and_secret_guards_work() {
        let expanded = expand_env_placeholders_with("Bearer ${MY_TOKEN}", true, |k| {
            if k == "MY_TOKEN" {
                Some("tok-xyz-123".to_string())
            } else {
                None
            }
        })
        .expect("expand");
        assert_eq!(expanded, "Bearer tok-xyz-123");

        assert!(
            expand_env_placeholders_with("Bearer ${MISSING_VAR}", true, |_| None).is_err(),
            "missing required var must fail"
        );
        assert!(!looks_like_raw_secret("Bearer ${MY_TOKEN}"));
        assert!(looks_like_raw_secret("Bearer hardcoded-secret"));
        assert!(looks_like_raw_secret("sk-ant-123456"));
    }

    #[test]
    fn lockfile_writes_atomically_with_owner_only_permissions() {
        let dir = TempDir::new().expect("tempdir");
        let path = ide_mcp_lockfile_path(dir.path());
        let lock = IdeMcpLockfile {
            pid: 1234,
            port: 49999,
            url: "http://127.0.0.1:49999/mcp".to_string(),
            token: "abcdef0123456789".to_string(),
            protocol_version: "2025-11-25".to_string(),
            workspace_root: Some("/tmp/ws".to_string()),
            started_at_ms: 1000,
        };
        write_ide_mcp_lockfile(&path, &lock).expect("write lockfile");
        let loaded = read_ide_mcp_lockfile(&path).expect("read lockfile");
        assert_eq!(loaded, lock);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).expect("meta").permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "lockfile must be owner-only 0600 on Unix");
        }

        // Wrong token must NOT remove the lockfile
        remove_ide_mcp_lockfile_if_owned(&path, "wrong-token");
        assert!(path.exists());
        // Matching token removes cleanly
        remove_ide_mcp_lockfile_if_owned(&path, &lock.token);
        assert!(!path.exists());
    }
}
