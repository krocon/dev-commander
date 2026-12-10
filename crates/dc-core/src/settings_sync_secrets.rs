//! Defense-in-depth secret stripping, URL/path hardening, symlink-safe bounded I/O,
//! and fail-closed verification for Settings Sync.
//!
//! Ensures API keys, OAuth tokens, passwords, relay auth tokens, database credentials,
//! keychain references, SSH passphrases, private keys, query-string tokens, unsafe URLs,
//! machine-specific executable paths, and privacy opt-ins are NEVER exported or overwritten
//! across devices.

use crate::error::{DcError, DcErrorCode, DcResult};
use crate::security::scan_text_for_secrets;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Component, Path};
use std::sync::atomic::{AtomicU64, Ordering};

static NO_SYMLINK_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Transparent audit summary of secrets stripped before exporting or syncing a profile.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SyncSecretStripReport {
    pub stripped_count: usize,
    #[serde(default)]
    pub stripped_paths: Vec<String>,
}

impl SyncSecretStripReport {
    pub fn record(&mut self, path: impl Into<String>) {
        self.stripped_count += 1;
        let path_str = path.into();
        if self.stripped_paths.len() < 128 && !self.stripped_paths.contains(&path_str) {
            self.stripped_paths.push(path_str);
        }
    }
}

/// Substrings (lowercased, stripped of `_` and `-`) identifying JSON object keys that may
/// carry secrets, credentials, session tokens, or keychain references.
const SECRET_KEY_FRAGMENTS: &[&str] = &[
    "apikey",
    "xapikey",
    "authtoken",
    "relayauthtoken",
    "accesstoken",
    "refreshtoken",
    "oauthtoken",
    "oauth",
    "bearertoken",
    "bearer",
    "clientsecret",
    "secret",
    "password",
    "passwd",
    "passphrase",
    "privatekey",
    "sshkey",
    "sshpassphrase",
    "certkey",
    "signingkey",
    "encryptionkey",
    "keychain",
    "keyring",
    "credential",
    "authorization",
    "cookie",
    "connectionstring",
    "pem",
    "jwt",
    "sessionid",
    "auth",
    "pass",
    "pwd",
];

/// Explicit allowlist of harmless UI / editor / limit keys that would otherwise collide
/// with secret key fragments (`token`, `pass`, `auth`).
/// NOTE: `"tokens"` is intentionally NOT allowlisted so `"tokens": { "github": "..." }`
/// is always stripped!
const SAFE_NON_SECRET_KEYS: &[&str] = &[
    "maxtokens",
    "maxoutputtokens",
    "contexttokens",
    "tokenlimit",
    "tokenbudget",
    "tokenestimate",
    "colorschemetokens",
    "tokencount",
    "semantictokens",
    "tokenstyle",
    "tokenoverrides",
    "customtokens",
    "authmode",
    "authenticationmode",
    "passthrough",
    "vimpassthroughkeys",
];

/// Returns `true` when `raw` is a clean POSIX environment variable identifier (`OPENAI_API_KEY`)
/// that cannot be a raw secret or credential value.
#[must_use]
pub fn is_safe_env_var_name(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.len() < 2 || trimmed.len() > 64 {
        return false;
    }
    let bytes = trimmed.as_bytes();
    if !bytes[0].is_ascii_uppercase() && bytes[0] != b'_' {
        return false;
    }
    bytes
        .iter()
        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b'_')
        && !looks_like_secret_value(trimmed)
}

/// Returns `true` when a JSON property name represents a secret, credential, or keychain reference.
#[must_use]
pub fn is_secret_key_name(raw_key: &str) -> bool {
    let norm: String = raw_key
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if norm.is_empty() || SAFE_NON_SECRET_KEYS.contains(&norm.as_str()) {
        return false;
    }
    if norm == "token"
        || norm == "tokens"
        || norm == "pwd"
        || norm.ends_with("token")
        || norm.ends_with("tokens")
        || norm.ends_with("pwd")
        || norm == "headers"
        || norm.ends_with("headers")
    {
        return true;
    }
    SECRET_KEY_FRAGMENTS
        .iter()
        .any(|fragment| norm.contains(fragment))
}

/// Returns `true` when a URL carries secret-bearing query parameters (`?api_key=...`, `&token=...`, etc.)
/// regardless of value length or entropy.
#[must_use]
pub fn has_secret_query_param(raw: &str) -> bool {
    let trimmed = raw.trim();
    let Some(q_pos) = trimmed.find('?') else {
        return false;
    };
    let query = trimmed[q_pos + 1..].split('#').next().unwrap_or("");
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if v.trim().is_empty() {
                continue;
            }
            let key_norm: String = k
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .map(|c| c.to_ascii_lowercase())
                .collect();
            if matches!(
                key_norm.as_str(),
                "apikey"
                    | "token"
                    | "accesstoken"
                    | "authtoken"
                    | "refreshtoken"
                    | "key"
                    | "secret"
                    | "clientsecret"
                    | "sig"
                    | "signature"
                    | "password"
                    | "passwd"
                    | "pwd"
                    | "auth"
                    | "xamzcredential"
                    | "xamzsecuritytoken"
                    | "xamzsignature"
            ) {
                return true;
            }
        }
    }
    false
}

/// Returns `true` when a string value looks like a raw credential, private key, JWT, URI password,
/// or URL with secret query parameters.
#[must_use]
pub fn looks_like_secret_value(raw: &str) -> bool {
    let trimmed = raw.trim();
    if has_secret_query_param(trimmed) {
        return true;
    }
    if has_embedded_uri_password(trimmed) {
        return true;
    }
    if trimmed.len() < 8 {
        return false;
    }
    if !scan_text_for_secrets("settings-sync.json", trimmed).is_empty() {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("-----begin ") && lower.contains("private key-----") {
        return true;
    }
    if lower.starts_with("bearer ") && trimmed.len() >= 14 {
        return true;
    }
    if lower.starts_with("basic ") && trimmed.len() >= 12 {
        return true;
    }
    if trimmed.starts_with("sk-")
        || trimmed.starts_with("sk-ant-")
        || trimmed.starts_with("sk-proj-")
        || trimmed.starts_with("ghp_")
        || trimmed.starts_with("gho_")
        || trimmed.starts_with("ghs_")
        || trimmed.starts_with("github_pat_")
        || trimmed.starts_with("glpat-")
        || trimmed.starts_with("AIza")
        || trimmed.starts_with("AKIA")
        || trimmed.starts_with("xoxb-")
        || trimmed.starts_with("xoxp-")
        || trimmed.starts_with("xoxa-")
    {
        return trimmed.len() >= 14;
    }
    is_jwt_like(trimmed)
}

fn is_jwt_like(s: &str) -> bool {
    if !s.starts_with("eyJ") || s.contains(char::is_whitespace) {
        return false;
    }
    let mut parts = s.split('.');
    let (Some(p1), Some(p2), Some(p3), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    p1.len() >= 10
        && p2.len() >= 10
        && p3.len() >= 10
        && [p1, p2, p3].iter().all(|part| {
            part.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'=')
        })
}

pub(crate) fn has_embedded_uri_password(s: &str) -> bool {
    let Some(scheme_pos) = s.find("://") else {
        return false;
    };
    let after_scheme = &s[scheme_pos + 3..];
    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(after_scheme);
    let Some(at_pos) = authority.rfind('@') else {
        return false;
    };
    let userinfo = &authority[..at_pos];
    if let Some(colon_pos) = userinfo.find(':') {
        let pass = &userinfo[colon_pos + 1..];
        return !pass.is_empty();
    }
    false
}

/// Validates that a non-empty HTTP(S) endpoint URL uses `https://` or explicit loopback `http://`
/// (`127.0.0.1`, `localhost`, `[::1]`) with NO embedded credentials and NO secret query parameters.
#[must_use]
pub fn is_safe_https_or_loopback_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return true;
    }
    if trimmed.contains(char::is_whitespace)
        || trimmed.contains('\0')
        || has_secret_query_param(trimmed)
        || has_embedded_uri_password(trimmed)
    {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let (is_https, rest) = if let Some(r) = lower.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = lower.strip_prefix("http://") {
        (false, r)
    } else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    if is_https {
        return true;
    }
    is_loopback_authority(authority)
}

/// Validates a WebSocket relay URL: empty, `wss://...`, or loopback `ws://127.0.0.1|localhost|[::1]`,
/// with NO embedded credentials or secret query params.
#[must_use]
pub fn is_safe_wss_or_loopback_ws_url(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return true;
    }
    if trimmed.contains(char::is_whitespace)
        || trimmed.contains('\0')
        || has_secret_query_param(trimmed)
        || has_embedded_uri_password(trimmed)
    {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let (is_wss, rest) = if let Some(r) = lower.strip_prefix("wss://") {
        (true, r)
    } else if let Some(r) = lower.strip_prefix("ws://") {
        (false, r)
    } else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    if is_wss {
        return true;
    }
    is_loopback_authority(authority)
}

fn is_loopback_authority(authority: &str) -> bool {
    if let Some(bracket_end) = authority.find(']') {
        return &authority[..=bracket_end] == "[::1]";
    }
    let host = authority.split(':').next().unwrap_or("");
    matches!(host, "localhost" | "127.0.0.1")
}

/// Recursively removes all secret keys and secret-looking string values from a JSON document,
/// recording every stripped JSON path in `report`. Preserves `apiKeyEnvVar` ONLY when its value
/// is a pure POSIX environment variable identifier (`OPENAI_API_KEY`).
pub fn strip_secrets_from_json(
    value: &mut Value,
    path_prefix: &str,
    report: &mut SyncSecretStripReport,
) {
    match value {
        Value::Object(map) => {
            let keys: Vec<String> = map.keys().cloned().collect();
            for key in keys {
                let child_path = if path_prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{path_prefix}.{key}")
                };
                let key_norm: String = key
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric())
                    .map(|c| c.to_ascii_lowercase())
                    .collect();
                if key_norm == "apikeyenvvar" {
                    match map.get(&key) {
                        Some(Value::Null) => continue,
                        Some(Value::String(s)) if is_safe_env_var_name(s) => continue,
                        _ => {
                            map.remove(&key);
                            report.record(child_path);
                            continue;
                        }
                    }
                }
                if is_secret_key_name(&key) {
                    map.remove(&key);
                    report.record(child_path);
                    continue;
                }
                if let Some(child) = map.get_mut(&key) {
                    if let Value::String(text) = child
                        && looks_like_secret_value(text)
                    {
                        map.remove(&key);
                        report.record(child_path);
                        continue;
                    }
                    strip_secrets_from_json(child, &child_path, report);
                }
            }
        }
        Value::Array(items) => {
            let mut idx = 0usize;
            while idx < items.len() {
                let child_path = format!("{path_prefix}[{idx}]");
                if let Value::String(text) = &items[idx]
                    && looks_like_secret_value(text)
                {
                    items.remove(idx);
                    report.record(child_path);
                    continue;
                }
                strip_secrets_from_json(&mut items[idx], &child_path, report);
                idx += 1;
            }
        }
        Value::String(text) => {
            if looks_like_secret_value(text) {
                text.clear();
                report.record(path_prefix.to_string());
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// Strips machine-specific executable binary paths, unsafe remote URLs, and privacy/cloud consent
/// opt-ins from `ide_settings.json` so synced profiles never overwrite local executables or silently
/// enable cloud sharing / telemetry.
pub fn sanitize_ide_settings_doc(doc: &mut Value, audit: &mut SyncSecretStripReport) {
    strip_secrets_from_json(doc, "ideSettingsDoc", audit);
    strip_unsafe_ide_settings_fields(doc, "ideSettingsDoc");
}

const MACHINE_SPECIFIC_EXEC_KEYS: &[&str] = &[
    "rustanalyzerpath",
    "nodepath",
    "packagemanagerpath",
    "dockersocket",
    "interpreterpath",
    "javahome",
    "jdkhome",
    "jdtlspath",
    "shellpath",
    "gitpath",
    "pythonpath",
    "javapath",
    "ruffpath",
    "pyrightpath",
    "mavenpath",
    "gradlepath",
    "executablepath",
    "binarypath",
];

const PRIVACY_OPTIN_KEYS: &[&str] = &[
    "cloudcompletionconsent",
    "cloudonboardingdismissed",
    "usagetelemetryoptin",
    "crashreportingenabled",
];

fn strip_unsafe_ide_settings_fields(val: &mut Value, path_prefix: &str) {
    let Some(obj) = val.as_object_mut() else {
        if let Some(arr) = val.as_array_mut() {
            for (idx, item) in arr.iter_mut().enumerate() {
                strip_unsafe_ide_settings_fields(item, &format!("{path_prefix}[{idx}]"));
            }
        }
        return;
    };

    let keys: Vec<String> = obj.keys().cloned().collect();
    for key in keys {
        let norm: String = key
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .map(|c| c.to_ascii_lowercase())
            .collect();
        let child_path = format!("{path_prefix}.{key}");

        if MACHINE_SPECIFIC_EXEC_KEYS.contains(&norm.as_str())
            || norm.ends_with("binarypath")
            || norm.ends_with("executablepath")
            || norm.ends_with("socketpath")
            || norm.ends_with("interpreterpath")
            || PRIVACY_OPTIN_KEYS.contains(&norm.as_str())
        {
            obj.remove(&key);
            continue;
        }

        if norm == "crashreporting" {
            obj.remove(&key);
            continue;
        }

        if matches!(
            norm.as_str(),
            "localfimbaseurl" | "nexteditbaseurl" | "dockerdefaultregistry"
        ) {
            let valid = obj
                .get(&key)
                .and_then(Value::as_str)
                .is_some_and(is_safe_https_or_loopback_url);
            if !valid {
                obj.remove(&key);
                continue;
            }
        }

        if norm == "collabrelayurl" {
            let valid = obj
                .get(&key)
                .and_then(Value::as_str)
                .is_some_and(is_safe_wss_or_loopback_ws_url);
            if !valid {
                obj.remove(&key);
                continue;
            }
        }

        if let Some(child) = obj.get_mut(&key) {
            strip_unsafe_ide_settings_fields(child, &child_path);
        }
    }
}

/// Validates a target export file, sync folder, or local Git sync repository path against `..`,
/// symlinks, sensitive user credential directories (`.ssh`, `.gnupg`, `.aws`, `.kube`),
/// `config_dir` self-overwrite, and critical OS system directories.
pub fn validate_sync_target_path(
    target: &Path,
    config_dir: Option<&Path>,
    allow_git_segment: bool,
) -> DcResult<()> {
    if target.as_os_str().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Target sync path must not be empty.",
        ));
    }
    let raw_str = target.to_string_lossy();
    if raw_str.contains('\0') {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Target sync path must not contain NUL bytes.",
        ));
    }

    for comp in target.components() {
        match comp {
            Component::ParentDir => {
                return Err(DcError::with_path(
                    DcErrorCode::PermissionDenied,
                    "Refusing sync target path containing parent traversal ('..').",
                    target,
                ));
            }
            Component::Normal(seg) => {
                let s = seg.to_string_lossy().to_ascii_lowercase();
                if matches!(s.as_str(), ".ssh" | ".gnupg" | ".aws" | ".kube")
                    || (!allow_git_segment && s == ".git")
                {
                    return Err(DcError::with_path(
                        DcErrorCode::PermissionDenied,
                        "Refusing sync target inside sensitive directory.",
                        target,
                    ));
                }
            }
            _ => {}
        }
    }

    // Reject if the target itself or its immediate parent is a symlink.
    if let Ok(meta) = std::fs::symlink_metadata(target)
        && meta.file_type().is_symlink()
    {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "Refusing to read or write through a symlink.",
            target,
        ));
    }
    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
        && let Ok(pmeta) = std::fs::symlink_metadata(parent)
        && pmeta.file_type().is_symlink()
    {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "Refusing sync target whose parent directory is a symlink.",
            parent,
        ));
    }

    // Check critical system paths on both raw and canonicalized ancestor paths.
    let canonical_probe = canonicalize_nearest_existing(target);
    for candidate in [target.to_path_buf(), canonical_probe.clone()] {
        if is_critical_system_path(&candidate) {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Refusing sync target inside critical operating system directory.",
                target,
            ));
        }
    }

    if let Some(cfg_dir) = config_dir {
        let canon_cfg = std::fs::canonicalize(cfg_dir).unwrap_or_else(|_| cfg_dir.to_path_buf());
        if canonical_probe == canon_cfg || canonical_probe.starts_with(&canon_cfg) {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Refusing sync target inside Dev Commander's own application config directory.",
                target,
            ));
        }
    }

    Ok(())
}

fn canonicalize_nearest_existing(path: &Path) -> std::path::PathBuf {
    if let Ok(c) = std::fs::canonicalize(path) {
        return c;
    }
    let mut suffix = Vec::new();
    let mut cur = path;
    while let Some(name) = cur.file_name() {
        suffix.push(name.to_os_string());
        if let Some(parent) = cur.parent() {
            cur = parent;
            if let Ok(mut canon) = std::fs::canonicalize(cur) {
                for seg in suffix.into_iter().rev() {
                    canon.push(seg);
                }
                return canon;
            }
        } else {
            break;
        }
    }
    path.to_path_buf()
}

fn is_critical_system_path(path: &Path) -> bool {
    let lower = path
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    let forbidden_prefixes = [
        "/etc",
        "/private/etc",
        "/system",
        "/usr",
        "/bin",
        "/sbin",
        "/boot",
        "/proc",
        "/sys",
        "/dev",
        "c:/windows",
        "c:/program files",
    ];
    forbidden_prefixes
        .iter()
        .any(|prefix| lower == *prefix || lower.starts_with(&format!("{prefix}/")))
}

/// Reads a regular, non-symlink file with a hard byte limit enforced both via metadata AND
/// via a bounded `.take(max_bytes + 1)` reader so huge files can never cause OOM.
pub fn read_regular_file_bounded(path: &Path, max_bytes: usize) -> DcResult<String> {
    let meta = std::fs::symlink_metadata(path).map_err(|err| DcError::from_io(err, path))?;
    if meta.file_type().is_symlink() {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "Refusing to read symlink file in Settings Sync.",
            path,
        ));
    }
    if !meta.file_type().is_file() {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "Refusing to read non-regular file in Settings Sync.",
            path,
        ));
    }
    if meta.len() > max_bytes as u64 {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("File exceeds maximum allowed size ({max_bytes} bytes)."),
        ));
    }
    let file = std::fs::File::open(path).map_err(|err| DcError::from_io(err, path))?;
    let mut buf = Vec::with_capacity((meta.len() as usize).min(64 * 1024));
    file.take((max_bytes as u64).saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|err| DcError::from_io(err, path))?;
    if buf.len() > max_bytes {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("File exceeds maximum allowed size ({max_bytes} bytes)."),
        ));
    }
    String::from_utf8(buf).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Sync profile file is not valid UTF-8: {err}"),
        )
    })
}

/// Atomically writes `bytes` to `path` while STRICTLY refusing to follow symlinks at `path` or
/// its immediate parent directory.
pub fn atomic_write_no_symlink(path: &Path, bytes: &[u8]) -> DcResult<()> {
    if path.as_os_str().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Target path must not be empty.",
        ));
    }
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Refusing to overwrite symlink file.",
                path,
            ));
        }
        if !meta.file_type().is_file() {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Refusing to overwrite non-regular file.",
                path,
            ));
        }
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if parent != Path::new(".") {
        if let Ok(pmeta) = std::fs::symlink_metadata(parent)
            && pmeta.file_type().is_symlink()
        {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Refusing to write inside a symlink parent directory.",
                parent,
            ));
        }
        std::fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
    }

    let seq = NO_SYMLINK_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let fname = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("sync-profile");
    let tmp = parent.join(format!(".{fname}.{}.{seq}.tmp", std::process::id()));

    let res = (|| -> DcResult<()> {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|err| DcError::from_io(err, &tmp))?;
        use std::io::Write;
        f.write_all(bytes)
            .map_err(|err| DcError::from_io(err, &tmp))?;
        f.sync_all().map_err(|err| DcError::from_io(err, &tmp))?;
        Ok(())
    })();

    if let Err(err) = res {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }

    // Re-check target immediately before rename to close TOCTOU window as tightly as possible.
    if let Ok(meta) = std::fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        let _ = std::fs::remove_file(&tmp);
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "Refusing to overwrite symlink file.",
            path,
        ));
    }

    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(DcError::from_io(err, path));
    }
    Ok(())
}

/// Fail-closed Layer-4 verification run on final serialized profile JSON before writing to disk
/// or committing to a sync Git repository.
pub fn assert_no_secrets_in_serialized_json(serialized_json: &str) -> DcResult<()> {
    let findings = scan_text_for_secrets("dev-commander-profile.json", serialized_json);
    if !findings.is_empty() {
        let mut params = BTreeMap::new();
        params.insert("count".to_string(), findings.len().to_string());
        return Err(DcError::localized(
            DcErrorCode::PermissionDenied,
            "errors.syncSecretDetected",
            params,
            format!(
                "Blocked settings export/sync: detected {} potential secret(s) in serialized payload.",
                findings.len()
            ),
        ));
    }
    let parsed: Value = serde_json::from_str(serialized_json).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid serialized settings JSON: {err}"),
        )
    })?;
    let mut probe = parsed;
    let mut audit = SyncSecretStripReport::default();
    strip_secrets_from_json(&mut probe, "", &mut audit);
    if audit.stripped_count > 0 {
        let mut params = BTreeMap::new();
        params.insert("count".to_string(), audit.stripped_count.to_string());
        return Err(DcError::localized(
            DcErrorCode::PermissionDenied,
            "errors.syncSecretDetected",
            params,
            format!(
                "Blocked settings export/sync: detected {} sensitive field(s) ({})",
                audit.stripped_count,
                audit.stripped_paths.join(", ")
            ),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn strips_all_secret_categories_and_preserves_safe_settings() {
        let mut doc = json!({
            "appearance": { "ideThemeId": "islands-dark", "uiZoom": 110 },
            "editorGeneral": { "vimPassthroughKeys": ["Ctrl+C"] },
            "ai": {
                "maxTokens": 8192,
                "maxOutputTokens": 4096,
                "apiKeyEnvVar": "OPENAI_API_KEY",
                "apiKey": "sk-proj-1234567890abcdefghijklmnop",
                "oauthToken": "ya29.a0AfH6SMBxSecretOAuthTokenValue",
                "refreshToken": "1//0gRefreshTokenValue123456",
                "keychainAccount": "anthropic:default",
                "secretAccount": "dc-openai-key",
                "headers": { "Authorization": "Bearer super-secret-jwt" },
                "customHeaders": { "X-Custom-Auth": "secret-val" },
                "httpHeaders": { "Cookie": "sid=abc" },
                "extraHeaders": { "X-API-Key": "secret-123" },
                "requestHeaders": { "Authorization": "Basic Zm9vOmJhcg==" },
                "tokens": { "github": "short-token" },
                "jwt": "raw-jwt-value",
                "sessionId": "sess-998877",
                "queryUrl": "https://api.example.com/v1?api_key=short1",
                "queryTokenUrl": "https://api.example.com/v1?foo=1&token=xyz"
            },
            "collab": {
                "relayUrl": "wss://relay.example.com",
                "relayAuthToken": "relay-secret-99999999"
            },
            "database": {
                "host": "localhost",
                "dbPassword": "super-secret-db-password",
                "connectionString": "postgres://admin:s3cr3tPass@db.internal:5432/app",
                "customUrl": "postgresql://user:hiddenpass@10.0.0.5:5432/prod"
            },
            "ssh": {
                "sshPassphrase": "my-ssh-passphrase",
                "privateKey": "-----BEGIN OPENSSH PRIVATE KEY-----\nAAAA...\n-----END OPENSSH PRIVATE KEY-----",
                "inlinePem": "-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEA\n-----END RSA PRIVATE KEY-----"
            },
            "misc": {
                "embeddedApiKey": "sk-ant-api03-1234567890abcdefghijklmnop",
                "embeddedGh": "ghp_1234567890abcdefghijklmnopqrstuvwxyz",
                "embeddedJwt": "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U"
            }
        });

        let mut report = SyncSecretStripReport::default();
        strip_secrets_from_json(&mut doc, "", &mut report);

        assert!(report.stripped_count >= 21);
        assert_eq!(doc["appearance"]["ideThemeId"], "islands-dark");
        assert_eq!(doc["editorGeneral"]["vimPassthroughKeys"][0], "Ctrl+C");
        assert_eq!(doc["ai"]["maxTokens"], 8192);
        assert_eq!(doc["ai"]["maxOutputTokens"], 4096);
        assert_eq!(doc["ai"]["apiKeyEnvVar"], "OPENAI_API_KEY");
        assert_eq!(doc["collab"]["relayUrl"], "wss://relay.example.com");
        assert_eq!(doc["database"]["host"], "localhost");

        let serialized = serde_json::to_string(&doc).expect("serialize");
        for forbidden in [
            "sk-proj-",
            "sk-ant-",
            "ya29.",
            "RefreshToken",
            "anthropic:default",
            "dc-openai-key",
            "relay-secret-",
            "super-secret-db-password",
            "s3cr3tPass",
            "hiddenpass",
            "my-ssh-passphrase",
            "PRIVATE KEY",
            "ghp_",
            "eyJhbGciOi",
            "customHeaders",
            "httpHeaders",
            "extraHeaders",
            "requestHeaders",
            "short-token",
            "sess-998877",
            "api_key=short1",
            "token=xyz",
        ] {
            assert!(
                !serialized.contains(forbidden),
                "leaked secret fragment: {forbidden}"
            );
        }
        assert!(assert_no_secrets_in_serialized_json(&serialized).is_ok());
    }

    #[test]
    fn post_serialize_check_blocks_leaked_secret_fail_closed() {
        let leaked = r#"{"note":"sk-ant-api03-1234567890abcdefghijklmnop"}"#;
        let err = assert_no_secrets_in_serialized_json(leaked).expect_err("must reject");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);
        assert_eq!(
            err.message_key.as_deref(),
            Some("errors.syncSecretDetected")
        );
    }
}
