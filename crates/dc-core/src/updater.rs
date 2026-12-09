use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::{atomic_write_json, read_json_optional};
use base64::Engine;
use futures_util::StreamExt;
use minisign_verify::{PublicKey, Signature};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;
use url::Url;

pub const RELEASE_SETTINGS_FILE_NAME: &str = "release_settings.json";
pub const ENTERPRISE_POLICY_FILE_NAME: &str = "policy.json";
pub const ENV_DISABLE_AUTO_UPDATER: &str = "DC_DISABLE_AUTO_UPDATER";

pub const STABLE_UPDATER_ENDPOINT: &str =
    "https://github.com/krocon/dev-commander/releases/latest/download/latest.json";
pub const BETA_UPDATER_ENDPOINT: &str =
    "https://github.com/krocon/dev-commander/releases/download/beta/latest.json";

/// Placeholder Minisign public key matching `apps/ide/src-tauri/tauri.conf.json`.
/// Replace with the owner's public key generated via `tauri signer generate` before
/// publishing the first signed public release. Private keys are NEVER committed.
pub const DEFAULT_UPDATER_PUBKEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXkgRUZDREFCODk2NzQ1MjMwMSAoRGV2IENvbW1hbmRlciByZWxlYXNlIHBsYWNlaG9sZGVyIC0gcmVwbGFjZSB3aXRoIG93bmVyIGtleSkKUldRQkkwVm5pYXZONzRCaG5oZnBPS3VENURPd2ZZcDk0S1N1Szg1K3pnN2V3bEpTVHNGdlBxaysK";

pub const MAX_MANIFEST_BYTES: usize = 1024 * 1024; // 1 MiB
pub const MAX_UPDATE_ARTIFACT_BYTES: usize = 512 * 1024 * 1024; // 512 MiB
const MAX_UPDATER_REDIRECTS: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum UpdateChannel {
    #[default]
    Stable,
    Beta,
}

impl UpdateChannel {
    pub fn default_endpoint(self) -> &'static str {
        match self {
            Self::Stable => STABLE_UPDATER_ENDPOINT,
            Self::Beta => BETA_UPDATER_ENDPOINT,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", default)]
pub struct ReleaseSettings {
    pub auto_update_enabled: bool,
    pub update_channel: UpdateChannel,
    pub crash_reporting_opt_in: bool,
    pub usage_telemetry_opt_in: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub crash_report_endpoint: Option<String>,
}

impl Default for ReleaseSettings {
    fn default() -> Self {
        Self {
            auto_update_enabled: true,
            update_channel: UpdateChannel::Stable,
            crash_reporting_opt_in: false,
            usage_telemetry_opt_in: false,
            crash_report_endpoint: None,
        }
    }
}

impl ReleaseSettings {
    pub fn sanitized(mut self) -> Self {
        self.crash_report_endpoint = self
            .crash_report_endpoint
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty() && value.starts_with("https://"));
        self
    }
}

pub fn load_release_settings(config_dir: &Path) -> DcResult<ReleaseSettings> {
    let path = config_dir.join(RELEASE_SETTINGS_FILE_NAME);
    match read_json_optional::<ReleaseSettings>(&path)? {
        Some(settings) => Ok(settings.sanitized()),
        None => Ok(ReleaseSettings::default()),
    }
}

pub fn save_release_settings(
    config_dir: &Path,
    settings: ReleaseSettings,
) -> DcResult<ReleaseSettings> {
    let clean = settings.sanitized();
    let path = config_dir.join(RELEASE_SETTINGS_FILE_NAME);
    atomic_write_json(&path, &clean)?;
    Ok(clean)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum UpdaterPolicySource {
    Environment,
    PolicyFile,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct UpdaterPolicyStatus {
    pub disabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub source: Option<UpdaterPolicySource>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EnterprisePolicyFile {
    #[serde(default)]
    disable_auto_updater: bool,
    #[serde(default)]
    reason: Option<String>,
}

fn is_truthy_env_value(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

/// Evaluates whether enterprise policy disables the auto-updater via either
/// `DC_DISABLE_AUTO_UPDATER=1` or `<app_config_dir>/policy.json`.
pub fn evaluate_updater_policy(config_dir: &Path) -> UpdaterPolicyStatus {
    let env_val = std::env::var(ENV_DISABLE_AUTO_UPDATER).ok();
    evaluate_updater_policy_with_env(config_dir, env_val.as_deref())
}

/// Deterministic helper accepting an explicit env override for unit testing.
pub fn evaluate_updater_policy_with_env(
    config_dir: &Path,
    env_value: Option<&str>,
) -> UpdaterPolicyStatus {
    if let Some(raw) = env_value
        && is_truthy_env_value(raw)
    {
        return UpdaterPolicyStatus {
            disabled: true,
            source: Some(UpdaterPolicySource::Environment),
            reason: Some(format!(
                "Disabled by enterprise policy ({ENV_DISABLE_AUTO_UPDATER} environment variable)."
            )),
        };
    }

    let policy_path = config_dir.join(ENTERPRISE_POLICY_FILE_NAME);
    if !policy_path.exists() {
        return UpdaterPolicyStatus::default();
    }

    match std::fs::read_to_string(&policy_path) {
        Ok(raw) => match serde_json::from_str::<EnterprisePolicyFile>(&raw) {
            Ok(doc) if doc.disable_auto_updater => {
                let reason = doc
                    .reason
                    .map(|r| r.trim().to_string())
                    .filter(|r| !r.is_empty())
                    .unwrap_or_else(|| {
                        format!("Disabled by enterprise policy ({ENTERPRISE_POLICY_FILE_NAME}).")
                    });
                UpdaterPolicyStatus {
                    disabled: true,
                    source: Some(UpdaterPolicySource::PolicyFile),
                    reason: Some(reason),
                }
            }
            Ok(_) => UpdaterPolicyStatus::default(),
            Err(_) => UpdaterPolicyStatus {
                disabled: true,
                source: Some(UpdaterPolicySource::PolicyFile),
                reason: Some(format!(
                    "Disabled by enterprise policy (unreadable or malformed {ENTERPRISE_POLICY_FILE_NAME}; failing closed)."
                )),
            },
        },
        Err(_) => UpdaterPolicyStatus {
            disabled: true,
            source: Some(UpdaterPolicySource::PolicyFile),
            reason: Some(format!(
                "Disabled by enterprise policy (unable to read {ENTERPRISE_POLICY_FILE_NAME}; failing closed)."
            )),
        },
    }
}

/// Returns the current Tauri updater platform key (`<os>-<arch>`).
pub fn current_updater_target() -> &'static str {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "darwin-aarch64"
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        "darwin-x86_64"
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        "windows-x86_64"
    }
    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    {
        "windows-aarch64"
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        "linux-x86_64"
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        "linux-aarch64"
    }
    #[cfg(not(any(
        all(
            target_os = "macos",
            any(target_arch = "aarch64", target_arch = "x86_64")
        ),
        all(
            target_os = "windows",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ),
        all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        )
    )))]
    {
        "unknown"
    }
}

/// Validates that an updater URL strictly uses HTTPS (with an explicit loopback-only
/// HTTP exception for tests/desktop-e2e) and carries no embedded credentials.
pub fn validate_updater_url(raw: &str, allow_loopback_http: bool) -> DcResult<Url> {
    let trimmed = raw.trim();
    let parsed = Url::parse(trimmed).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid updater URL '{trimmed}': {err}"),
        )
    })?;

    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            "Updater URL must not contain embedded credentials",
        ));
    }

    match parsed.scheme() {
        "https" => {
            if parsed.host_str().is_none() {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "Updater HTTPS URL is missing a host",
                ));
            }
            Ok(parsed)
        }
        "http" if allow_loopback_http => {
            let is_loopback = matches!(
                parsed.host_str(),
                Some("127.0.0.1" | "localhost" | "::1" | "[::1]")
            );
            if is_loopback {
                Ok(parsed)
            } else {
                Err(DcError::new(
                    DcErrorCode::PermissionDenied,
                    "Updater HTTP URLs are restricted to loopback addresses in test mode; HTTPS is required",
                ))
            }
        }
        other => Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("Updater URL scheme '{other}' is forbidden; HTTPS is required"),
        )),
    }
}

/// Decodes a Minisign public key from either Tauri's base64-encoded `.pub` text or a raw `RW...` key.
pub fn decode_minisign_public_key(pubkey_str: &str) -> DcResult<PublicKey> {
    let trimmed = pubkey_str.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Updater public key is empty",
        ));
    }

    if let Ok(pk) = PublicKey::from_base64(trimmed) {
        return Ok(pk);
    }
    if let Ok(pk) = PublicKey::decode(trimmed) {
        return Ok(pk);
    }

    if let Ok(decoded_bytes) = base64::engine::general_purpose::STANDARD.decode(trimmed)
        && let Ok(decoded_text) = String::from_utf8(decoded_bytes)
        && let Ok(pk) = PublicKey::decode(decoded_text.trim())
    {
        return Ok(pk);
    }

    Err(DcError::new(
        DcErrorCode::InvalidInput,
        "Invalid Minisign/Ed25519 updater public key format",
    ))
}

/// Decodes a Minisign signature from either Tauri's base64-encoded `.sig` text or raw `.sig` lines.
fn decode_minisign_signature(signature_str: &str) -> DcResult<Signature> {
    let trimmed = signature_str.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Update artifact signature is missing",
        ));
    }

    if let Ok(sig) = Signature::decode(trimmed) {
        return Ok(sig);
    }

    if let Ok(decoded_bytes) = base64::engine::general_purpose::STANDARD.decode(trimmed)
        && let Ok(decoded_text) = String::from_utf8(decoded_bytes)
        && let Ok(sig) = Signature::decode(decoded_text.trim())
    {
        return Ok(sig);
    }

    Err(DcError::new(
        DcErrorCode::InvalidInput,
        "Invalid Minisign/Ed25519 update signature format",
    ))
}

/// Verifies an Ed25519/Minisign signature over `payload` against `pubkey_str`.
/// Supports both prehashed (`ED`, Blake2b-512) and legacy (`Ed`) Minisign signatures.
pub fn verify_minisign_signature(
    pubkey_str: &str,
    signature_str: &str,
    payload: &[u8],
) -> DcResult<()> {
    let public_key = decode_minisign_public_key(pubkey_str)?;
    let signature = decode_minisign_signature(signature_str)?;
    public_key.verify(payload, &signature, true).map_err(|err| {
        DcError::new(
            DcErrorCode::PermissionDenied,
            format!("Cryptographic update signature verification failed: {err}"),
        )
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedSemVer {
    major: u64,
    minor: u64,
    patch: u64,
    prerelease: Option<String>,
}

fn parse_semver(raw: &str) -> Option<ParsedSemVer> {
    let trimmed = raw.trim().strip_prefix('v').unwrap_or(raw.trim());
    let without_build = trimmed.split('+').next()?;
    let (core, pre) = match without_build.split_once('-') {
        Some((c, p)) => (c, Some(p.to_string())),
        None => (without_build, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(ParsedSemVer {
        major,
        minor,
        patch,
        prerelease: pre.filter(|p| !p.is_empty()),
    })
}

fn compare_prerelease(a: &str, b: &str) -> std::cmp::Ordering {
    let mut a_parts = a.split('.');
    let mut b_parts = b.split('.');
    loop {
        match (a_parts.next(), b_parts.next()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(x), Some(y)) => {
                let ord = match (x.parse::<u64>(), y.parse::<u64>()) {
                    (Ok(nx), Ok(ny)) => nx.cmp(&ny),
                    (Ok(_), Err(_)) => std::cmp::Ordering::Less,
                    (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
                    (Err(_), Err(_)) => x.cmp(y),
                };
                if ord != std::cmp::Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

/// Returns `true` if `candidate` is strictly newer than `current` according to SemVer 2.0.
pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    let Some(cur) = parse_semver(current) else {
        return false;
    };
    let Some(cand) = parse_semver(candidate) else {
        return false;
    };

    let core_ord = (cand.major, cand.minor, cand.patch).cmp(&(cur.major, cur.minor, cur.patch));
    if core_ord != std::cmp::Ordering::Equal {
        return core_ord == std::cmp::Ordering::Greater;
    }

    match (&cur.prerelease, &cand.prerelease) {
        (None, None) => false,
        (Some(_), None) => true,
        (None, Some(_)) => false,
        (Some(cur_pre), Some(cand_pre)) => {
            compare_prerelease(cand_pre, cur_pre) == std::cmp::Ordering::Greater
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdaterPlatformEntry {
    pub signature: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdaterManifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub pub_date: Option<String>,
    #[serde(default)]
    pub platforms: HashMap<String, UpdaterPlatformEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum UpdateCheckStatus {
    Available,
    UpToDate,
    DisabledByPolicy,
    DisabledBySetting,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckOutcome {
    pub status: UpdateCheckStatus,
    pub current_version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub available_version: Option<String>,
    pub channel: UpdateChannel,
    pub target: String,
    pub release_notes: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub pub_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub download_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub signature: Option<String>,
    pub policy: UpdaterPolicyStatus,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedUpdateArtifact {
    pub version: String,
    pub sha256: String,
    pub byte_length: usize,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStageResult {
    pub version: String,
    pub verified: bool,
    pub sha256: String,
    pub byte_length: u64,
    pub has_unsaved_changes: bool,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum UnsavedRestartMode {
    AbortIfDirty,
    HotExitSnapshot,
    DiscardConfirmed,
    SavedAll,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInstallRequest {
    pub version: String,
    pub unsaved_mode: UnsavedRestartMode,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInstallOutcome {
    pub installed: bool,
    pub restarted: bool,
    pub hot_exit_saved_count: u32,
    pub version: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseStatusSnapshot {
    pub current_version: String,
    pub platform_target: String,
    pub active_endpoint: String,
    pub settings: ReleaseSettings,
    pub policy: UpdaterPolicyStatus,
}

fn build_updater_http_client(allow_loopback_http: bool) -> DcResult<reqwest::Client> {
    let redirect_policy = reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= MAX_UPDATER_REDIRECTS {
            return attempt.error("Updater exceeded maximum redirect depth");
        }
        if let Err(err) = validate_updater_url(attempt.url().as_str(), allow_loopback_http) {
            return attempt.error(err.message);
        }
        attempt.follow()
    });

    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(60))
        .redirect(redirect_policy)
        .user_agent(format!("DevCommander/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Failed to initialize updater HTTP client: {err}"),
            )
        })
}

async fn read_bounded_response(response: reqwest::Response, max_bytes: usize) -> DcResult<Vec<u8>> {
    if let Some(content_len) = response.content_length()
        && content_len > max_bytes as u64
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "Updater payload size ({content_len} bytes) exceeds maximum allowed limit ({max_bytes} bytes)"
            ),
        ));
    }

    let mut out = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed while streaming updater response: {err}"),
            )
        })?;
        if out.len().saturating_add(chunk.len()) > max_bytes {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Updater download exceeded maximum allowed size ({max_bytes} bytes)"),
            ));
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

fn resolve_platform_entry<'a>(
    platforms: &'a HashMap<String, UpdaterPlatformEntry>,
    target: &str,
) -> Option<&'a UpdaterPlatformEntry> {
    if let Some(exact) = platforms.get(target) {
        return Some(exact);
    }
    if target.starts_with("darwin-")
        && let Some(universal) = platforms.get("darwin-universal")
    {
        return Some(universal);
    }
    None
}

/// Async wrapper offloading `policy.json` disk reads to `tokio::task::spawn_blocking`.
pub async fn evaluate_updater_policy_async(
    config_dir: std::path::PathBuf,
    env_override: Option<String>,
) -> DcResult<UpdaterPolicyStatus> {
    tokio::task::spawn_blocking(move || match env_override.as_deref() {
        Some(v) => evaluate_updater_policy_with_env(&config_dir, Some(v)),
        None => evaluate_updater_policy(&config_dir),
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))
}

/// Checks the configured updater endpoint for a newer signed release.
#[allow(clippy::too_many_arguments)]
pub async fn check_for_update_with_options(
    config_dir: &Path,
    current_version: &str,
    settings: &ReleaseSettings,
    manual: bool,
    endpoint_override: Option<&str>,
    target_override: Option<&str>,
    allow_loopback_http: bool,
    policy_env_override: Option<&str>,
) -> DcResult<UpdateCheckOutcome> {
    let policy = evaluate_updater_policy_async(
        config_dir.to_path_buf(),
        policy_env_override.map(str::to_string),
    )
    .await?;
    let target = target_override
        .unwrap_or(current_updater_target())
        .to_string();

    if policy.disabled {
        return Ok(UpdateCheckOutcome {
            status: UpdateCheckStatus::DisabledByPolicy,
            current_version: current_version.to_string(),
            available_version: None,
            channel: settings.update_channel,
            target,
            release_notes: String::new(),
            pub_date: None,
            download_url: None,
            signature: None,
            message: policy
                .reason
                .clone()
                .unwrap_or_else(|| "Auto-updater is disabled by enterprise policy.".to_string()),
            policy,
        });
    }

    if !manual && !settings.auto_update_enabled {
        return Ok(UpdateCheckOutcome {
            status: UpdateCheckStatus::DisabledBySetting,
            current_version: current_version.to_string(),
            available_version: None,
            channel: settings.update_channel,
            target,
            release_notes: String::new(),
            pub_date: None,
            download_url: None,
            signature: None,
            policy,
            message: "Automatic update checks are disabled in Settings.".to_string(),
        });
    }

    let endpoint_str =
        endpoint_override.unwrap_or_else(|| settings.update_channel.default_endpoint());
    let endpoint_url = validate_updater_url(endpoint_str, allow_loopback_http)?;
    let client = build_updater_http_client(allow_loopback_http)?;

    let response = client.get(endpoint_url).send().await.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed to fetch update manifest: {err}"),
        )
    })?;

    if !response.status().is_success() {
        return Err(DcError::new(
            DcErrorCode::IoError,
            format!(
                "Update manifest endpoint returned HTTP {}",
                response.status().as_u16()
            ),
        ));
    }

    let body = read_bounded_response(response, MAX_MANIFEST_BYTES).await?;
    let manifest: UpdaterManifest = serde_json::from_slice(&body).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid updater manifest JSON: {err}"),
        )
    })?;

    if !is_newer_version(current_version, &manifest.version) {
        return Ok(UpdateCheckOutcome {
            status: UpdateCheckStatus::UpToDate,
            current_version: current_version.to_string(),
            available_version: None,
            channel: settings.update_channel,
            target,
            release_notes: String::new(),
            pub_date: manifest.pub_date,
            download_url: None,
            signature: None,
            policy,
            message: format!("Dev Commander {current_version} is up to date."),
        });
    }

    let Some(platform_entry) = resolve_platform_entry(&manifest.platforms, &target) else {
        return Err(DcError::new(
            DcErrorCode::NotFound,
            format!(
                "Release {} does not contain a signed updater artifact for platform '{}'",
                manifest.version, target
            ),
        ));
    };

    // Pre-validate artifact URL and signature format before advertising the update.
    validate_updater_url(&platform_entry.url, allow_loopback_http)?;
    let _ = decode_minisign_signature(&platform_entry.signature)?;

    Ok(UpdateCheckOutcome {
        status: UpdateCheckStatus::Available,
        current_version: current_version.to_string(),
        available_version: Some(manifest.version.clone()),
        channel: settings.update_channel,
        target,
        release_notes: manifest.notes,
        pub_date: manifest.pub_date,
        download_url: Some(platform_entry.url.clone()),
        signature: Some(platform_entry.signature.clone()),
        policy,
        message: format!("Dev Commander {} is available.", manifest.version),
    })
}

/// Downloads an update artifact with HTTPS/redirect/size enforcement and verifies its
/// Minisign/Ed25519 signature against `pubkey_str`.
#[allow(clippy::too_many_arguments)]
pub async fn download_and_verify_update_artifact(
    config_dir: &Path,
    version: &str,
    download_url: &str,
    signature_str: &str,
    pubkey_str: &str,
    allow_loopback_http: bool,
    max_bytes: usize,
    policy_env_override: Option<&str>,
) -> DcResult<VerifiedUpdateArtifact> {
    let policy = evaluate_updater_policy_async(
        config_dir.to_path_buf(),
        policy_env_override.map(str::to_string),
    )
    .await?;
    if policy.disabled {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            policy
                .reason
                .unwrap_or_else(|| "Auto-updater is disabled by enterprise policy.".to_string()),
        ));
    }

    let validated_url = validate_updater_url(download_url, allow_loopback_http)?;
    let client = build_updater_http_client(allow_loopback_http)?;

    let response = client.get(validated_url).send().await.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed to download update artifact: {err}"),
        )
    })?;

    if !response.status().is_success() {
        return Err(DcError::new(
            DcErrorCode::IoError,
            format!(
                "Update artifact download returned HTTP {}",
                response.status().as_u16()
            ),
        ));
    }

    let bytes = read_bounded_response(response, max_bytes).await?;
    verify_minisign_signature(pubkey_str, signature_str, &bytes)?;

    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let sha256 = format!("{:x}", hasher.finalize());

    Ok(VerifiedUpdateArtifact {
        version: version.to_string(),
        sha256,
        byte_length: bytes.len(),
        bytes,
    })
}
