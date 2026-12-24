//! Secret-free Settings & Profile Sync engine (file export/import, folder/cloud-drive sync,
//! and self-managed Git repository sync with 3-way conflict detection).

use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::{atomic_write_json, read_json_optional};
use crate::keymap::{KeymapConfig, load_keymap_config, save_keymap_config};
use crate::profiles::{ProfileStoreState, load_profile_store, save_profile_store};
use crate::settings::{
    AppearanceSettings, CodeCompletionSettings, VALID_LOCALE_PREFERENCES, load_appearance_settings,
    load_code_completion_settings, save_appearance_settings, save_code_completion_settings,
};
use crate::settings_sync_secrets::{
    SyncSecretStripReport, assert_no_secrets_in_serialized_json, atomic_write_no_symlink,
    has_embedded_uri_password, has_secret_query_param, is_safe_env_var_name,
    is_safe_https_or_loopback_url, read_regular_file_bounded, sanitize_ide_settings_doc,
    strip_secrets_from_json, validate_sync_target_path,
};
use crate::user_themes::{keep_local_theme_ids, to_portable_theme_ids};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const SYNC_PROFILE_SCHEMA_VERSION: u32 = 2;
pub const SYNC_PROFILE_FILE_NAME: &str = "dev-commander-profile.json";
pub const SETTINGS_SYNC_CONFIG_FILE: &str = "settings_sync.json";
pub const SETTINGS_SYNC_BASE_FILE: &str = "settings_sync_base.json";
pub const SETTINGS_SYNC_GIT_DIR: &str = "settings-sync-git";
const IDE_SETTINGS_DOC_FILE: &str = "ide_settings.json";
const LIVE_TEMPLATES_FILE: &str = "live-templates.json";
const EXTENSIONS_STATE_FILE: &str = "extensions-state.json";
const AI_PROVIDERS_FILE: &str = "ai_providers.json";
pub(crate) const MAX_IMPORT_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum SyncBackendMode {
    #[default]
    Disabled,
    Folder,
    Git,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", default)]
pub struct SettingsSyncConfig {
    pub mode: SyncBackendMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub folder_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub git_repo_url: Option<String>,
    pub git_branch: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub device_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    #[ts(type = "number | null")]
    pub last_sync_at_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub last_sync_hash: Option<String>,
}

impl Default for SettingsSyncConfig {
    fn default() -> Self {
        Self {
            mode: SyncBackendMode::Disabled,
            folder_path: None,
            git_repo_url: None,
            git_branch: "main".to_string(),
            device_label: None,
            last_sync_at_ms: None,
            last_sync_hash: None,
        }
    }
}

/// Sanitized snippet/live-template entry included in a portable profile bundle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SyncedSnippetEntry {
    pub trigger: String,
    pub description: String,
    #[serde(default)]
    pub languages: Vec<String>,
    pub body: String,
    #[serde(default = "default_snippet_source")]
    pub source: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_snippet_source() -> String {
    "user".to_string()
}

fn default_true() -> bool {
    true
}

/// Sanitized extension list state (no credentials or local workspace paths).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", default)]
pub struct SyncedExtensionsSnapshot {
    pub active_profile_id: String,
    pub enabled_by_profile: BTreeMap<String, Vec<String>>,
    pub disabled_by_profile: BTreeMap<String, Vec<String>>,
}

/// Sanitized AI provider configuration matching `dc_ai::ApiProviderConfig` 1:1
/// (STRICTLY WITHOUT raw API keys, tokens, or keychain values; `api_key_env_var` is only
/// preserved when it is a clean POSIX env-var identifier such as `OPENAI_API_KEY`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SyncedAiProviderEntry {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub model: String,
    pub base_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub api_key_env_var: Option<String>,
    pub enabled: bool,
}

/// Complete portable, secret-free IDE profile bundle (`dev-commander-profile.json`, v2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncProfileBundle {
    pub version: u32,
    pub exported_at_ms: u64,
    pub device_label: String,
    pub locale: String,
    pub appearance: AppearanceSettings,
    pub keymap: KeymapConfig,
    pub code_completion: CodeCompletionSettings,
    pub profiles: ProfileStoreState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ide_settings_doc: Option<Value>,
    #[serde(default)]
    pub snippets: Vec<SyncedSnippetEntry>,
    #[serde(default)]
    pub extensions: SyncedExtensionsSnapshot,
    #[serde(default)]
    pub ai_providers: Vec<SyncedAiProviderEntry>,
}

/// Result returned when exporting a profile as JSON or to a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SyncExportResult {
    pub json: String,
    pub content_hash: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub written_path: Option<String>,
    pub secret_audit: SyncSecretStripReport,
    pub snippet_count: usize,
    pub extension_profile_count: usize,
    pub ai_provider_count: usize,
}

/// Preview of differences before applying an imported profile archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SyncImportPreview {
    pub schema_version: u32,
    pub device_label: String,
    pub locale: String,
    pub changed_sections: Vec<String>,
    pub snippet_count: usize,
    pub ai_provider_count: usize,
    pub keymap_override_count: usize,
    pub secret_audit: SyncSecretStripReport,
}

/// Outcome of importing a profile archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SyncImportResult {
    pub applied_sections: Vec<String>,
    pub snippet_count: usize,
    pub ai_provider_count: usize,
    pub secret_audit: SyncSecretStripReport,
    pub effective_locale: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum SyncOutcomeStatus {
    UpToDate,
    Pushed,
    Pulled,
    Conflict,
}

/// Payload handed to the IDE Diff-Viewer (`<dc-file-compare>`) when local and remote diverged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SyncConflictPayload {
    pub local_json: String,
    pub remote_json: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub base_json: Option<String>,
    pub changed_sections: Vec<String>,
    pub remote_label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum SyncConflictResolution {
    UseLocal,
    UseRemote,
    UseMerged,
}

/// Result of running a Folder or Git sync cycle or resolving a conflict.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SyncRunOutcome {
    pub status: SyncOutcomeStatus,
    pub message_key: String,
    pub changed_sections: Vec<String>,
    pub secret_audit: SyncSecretStripReport,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub conflict: Option<SyncConflictPayload>,
    pub config: SettingsSyncConfig,
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub(crate) fn canonical_bundle_hash(bundle: &SyncProfileBundle) -> DcResult<String> {
    let mut normalized = bundle.clone();
    // Exclude volatile timestamp/device label so identical settings hash identically.
    normalized.exported_at_ms = 0;
    normalized.device_label.clear();
    let bytes = serde_json::to_vec(&normalized).map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("Failed to hash sync bundle: {err}"),
        )
    })?;
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    Ok(format!("{:x}", hasher.finalize()))
}

/// Validates a Git remote URL or local bare repository path against Option-Injection,
/// embedded credentials, SSH flag-injection hostnames, and unsafe schemes/paths.
pub fn validate_sync_git_remote(raw: &str) -> DcResult<String> {
    validate_sync_git_remote_with_config(raw, None)
}

pub(crate) fn validate_sync_git_remote_with_config(
    raw: &str,
    config_dir: Option<&Path>,
) -> DcResult<String> {
    let trimmed = raw.trim();
    let invalid = |msg: &str| {
        DcError::localized(
            DcErrorCode::InvalidInput,
            "errors.syncInvalidRemote",
            BTreeMap::new(),
            msg,
        )
    };
    if trimmed.is_empty() {
        return Err(invalid(
            "Git sync repository URL or path must not be empty.",
        ));
    }
    if trimmed.starts_with('-')
        || trimmed.contains('\0')
        || trimmed.contains('\n')
        || trimmed.contains('\r')
        || has_embedded_uri_password(trimmed)
        || has_secret_query_param(trimmed)
    {
        return Err(invalid(
            "Git remote must not contain credentials, option flags, or control characters.",
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("ext::")
        || lower.starts_with("fd::")
        || lower.starts_with("http://")
        || lower.starts_with("git://")
        || lower.starts_with("file://")
    {
        return Err(invalid(
            "Only https://, ssh://, git@host:path, or safe local bare repository paths are allowed.",
        ));
    }
    if let Some(rest) = lower.strip_prefix("https://") {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        if authority.is_empty() || authority.contains('@') || authority.starts_with('-') {
            return Err(invalid(
                "HTTPS Git remote must not embed credentials or start with '-'.",
            ));
        }
        return Ok(trimmed.to_string());
    }
    if let Some(rest) = lower.strip_prefix("ssh://") {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        if authority.is_empty() {
            return Err(invalid("SSH Git remote is missing a host."));
        }
        let host_part = if let Some((userinfo, host)) = authority.rsplit_once('@') {
            if userinfo.is_empty() || userinfo.contains(':') || userinfo.starts_with('-') {
                return Err(invalid(
                    "SSH Git remote must not embed passwords or option flags in userinfo.",
                ));
            }
            host
        } else {
            authority
        };
        if host_part.is_empty() || host_part.starts_with('-') {
            return Err(invalid("SSH Git remote hostname must not start with '-'."));
        }
        return Ok(trimmed.to_string());
    }
    let is_scp = !trimmed.contains("://")
        && trimmed.contains('@')
        && trimmed.contains(':')
        && !trimmed.starts_with('/');
    if is_scp {
        if trimmed.chars().any(char::is_whitespace) {
            return Err(invalid("SCP-style Git remote must not contain whitespace."));
        }
        let Some((user, after_at)) = trimmed.rsplit_once('@') else {
            return Err(invalid("Invalid SCP-style Git remote."));
        };
        let Some((host, repo_path)) = after_at.split_once(':') else {
            return Err(invalid("Invalid SCP-style Git remote."));
        };
        if user.is_empty()
            || user.contains('@')
            || user.contains(':')
            || user.starts_with('-')
            || host.is_empty()
            || host.contains('@')
            || host.starts_with('-')
            || repo_path.is_empty()
            || repo_path.starts_with('-')
        {
            return Err(invalid(
                "SCP-style Git remote must not embed passwords, extra '@', or leading '-' in host/user.",
            ));
        }
        return Ok(trimmed.to_string());
    }
    if !trimmed.contains("://") {
        let local_path = Path::new(trimmed);
        validate_sync_target_path(local_path, config_dir, true)?;
        if local_path.is_dir()
            && (local_path.join("HEAD").is_file() || local_path.join(".git").exists())
        {
            return Ok(trimmed.to_string());
        }
    }
    Err(invalid(
        "Git remote must be a valid https://, ssh://, git@host:repo URL, or an existing local bare Git repository path.",
    ))
}

/// Validates a Git branch name against Option-Injection and invalid Git ref sequences.
pub fn validate_sync_git_branch(raw: &str) -> DcResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('-')
        || trimmed.starts_with('/')
        || trimmed.ends_with('/')
        || trimmed.ends_with(".lock")
        || trimmed.contains("..")
        || trimmed.contains("@{")
        || trimmed.contains('\\')
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/'))
    {
        return Err(DcError::localized(
            DcErrorCode::InvalidInput,
            "errors.syncInvalidBranch",
            BTreeMap::new(),
            format!("Invalid Git branch name: {trimmed}"),
        ));
    }
    Ok(trimmed.to_string())
}

pub fn load_settings_sync_config(config_dir: &Path) -> DcResult<SettingsSyncConfig> {
    let path = config_dir.join(SETTINGS_SYNC_CONFIG_FILE);
    Ok(read_json_optional::<SettingsSyncConfig>(&path)?.unwrap_or_default())
}

pub fn save_settings_sync_config(
    config_dir: &Path,
    mut config: SettingsSyncConfig,
) -> DcResult<SettingsSyncConfig> {
    config.folder_path = config
        .folder_path
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    config.git_repo_url = config
        .git_repo_url
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    config.device_label = config
        .device_label
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if config.git_branch.trim().is_empty() {
        config.git_branch = "main".to_string();
    } else {
        config.git_branch = validate_sync_git_branch(&config.git_branch)?;
    }
    match config.mode {
        SyncBackendMode::Disabled => {}
        SyncBackendMode::Folder => {
            let Some(folder) = config.folder_path.as_deref() else {
                return Err(DcError::localized(
                    DcErrorCode::InvalidInput,
                    "errors.syncFolderRequired",
                    BTreeMap::new(),
                    "Choose a sync folder path before enabling folder sync.",
                ));
            };
            validate_sync_target_path(Path::new(folder), Some(config_dir), false)?;
        }
        SyncBackendMode::Git => {
            let url = config.git_repo_url.as_deref().unwrap_or("");
            let valid = validate_sync_git_remote_with_config(url, Some(config_dir))?;
            config.git_repo_url = Some(valid);
        }
    }
    let path = config_dir.join(SETTINGS_SYNC_CONFIG_FILE);
    atomic_write_json(&path, &config)?;
    Ok(config)
}

fn load_sanitized_ide_settings_doc(
    config_dir: &Path,
    audit: &mut SyncSecretStripReport,
) -> DcResult<Option<Value>> {
    let path = config_dir.join(IDE_SETTINGS_DOC_FILE);
    let Some(mut doc) = read_json_optional::<Value>(&path)? else {
        return Ok(None);
    };
    sanitize_ide_settings_doc(&mut doc, audit);
    Ok(Some(doc))
}

fn load_sanitized_snippets(
    config_dir: &Path,
    audit: &mut SyncSecretStripReport,
) -> DcResult<Vec<SyncedSnippetEntry>> {
    let path = config_dir.join(LIVE_TEMPLATES_FILE);
    let Some(raw_entries) = read_json_optional::<Vec<Value>>(&path)? else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for (idx, mut val) in raw_entries.into_iter().enumerate() {
        strip_secrets_from_json(&mut val, &format!("snippets[{idx}]"), audit);
        if let Ok(entry) = serde_json::from_value::<SyncedSnippetEntry>(val)
            && !entry.trigger.trim().is_empty()
        {
            out.push(entry);
        }
    }
    Ok(out)
}

fn load_sanitized_extensions(config_dir: &Path) -> DcResult<SyncedExtensionsSnapshot> {
    let path = config_dir.join(EXTENSIONS_STATE_FILE);
    let Some(raw) = read_json_optional::<Value>(&path)? else {
        return Ok(SyncedExtensionsSnapshot {
            active_profile_id: "default".to_string(),
            ..SyncedExtensionsSnapshot::default()
        });
    };
    let active_profile_id = raw
        .get("activeProfileId")
        .and_then(Value::as_str)
        .unwrap_or("default")
        .to_string();
    let parse_map = |field: &str| -> BTreeMap<String, Vec<String>> {
        let mut out = BTreeMap::new();
        if let Some(obj) = raw.get(field).and_then(Value::as_object) {
            for (k, v) in obj {
                if let Some(arr) = v.as_array() {
                    let mut ids: Vec<String> = arr
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(ToOwned::to_owned)
                        .collect();
                    ids.sort();
                    ids.dedup();
                    out.insert(k.clone(), ids);
                }
            }
        }
        out
    };
    Ok(SyncedExtensionsSnapshot {
        active_profile_id,
        enabled_by_profile: parse_map("enabledByProfile"),
        disabled_by_profile: parse_map("disabledByProfile"),
    })
}

fn load_sanitized_ai_providers(
    config_dir: &Path,
    audit: &mut SyncSecretStripReport,
) -> DcResult<Vec<SyncedAiProviderEntry>> {
    let path = config_dir.join(AI_PROVIDERS_FILE);
    let Some(raw_list) = read_json_optional::<Vec<Value>>(&path)? else {
        return Ok(Vec::new());
    };
    let mut providers = Vec::new();
    for (idx, mut item) in raw_list.into_iter().enumerate() {
        // Strip any secret/keychain fields while preserving validated env-var name references.
        strip_secrets_from_json(&mut item, &format!("aiProviders[{idx}]"), audit);
        let Some(obj) = item.as_object() else {
            continue;
        };
        let id = obj
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let kind = obj
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if id.is_empty() || kind.is_empty() {
            continue;
        }
        let label = obj
            .get("label")
            .or_else(|| obj.get("displayName"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&id)
            .to_string();
        let model = obj
            .get("model")
            .or_else(|| obj.get("defaultModel"))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        let raw_base_url = obj
            .get("baseUrl")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let base_url = if is_safe_https_or_loopback_url(raw_base_url) {
            raw_base_url.to_string()
        } else {
            String::new()
        };
        let api_key_env_var = obj
            .get("apiKeyEnvVar")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| is_safe_env_var_name(s))
            .map(ToOwned::to_owned);
        let enabled = obj.get("enabled").and_then(Value::as_bool).unwrap_or(true);
        providers.push(SyncedAiProviderEntry {
            id,
            kind,
            label,
            model,
            base_url,
            api_key_env_var,
            enabled,
        });
    }
    Ok(providers)
}

/// Builds a sanitized, secret-free `SyncProfileBundle` from `config_dir`.
pub fn build_sync_profile_bundle(
    config_dir: &Path,
    device_label: Option<&str>,
) -> DcResult<(SyncProfileBundle, SyncSecretStripReport)> {
    let mut audit = SyncSecretStripReport::default();
    let mut appearance = load_appearance_settings(config_dir)?;
    let keymap = load_keymap_config(config_dir)?;
    let code_completion = load_code_completion_settings(config_dir)?;
    let mut profiles = load_profile_store(config_dir)?;
    // Never sync machine-specific absolute project paths in project_profiles.
    profiles.project_profiles.clear();
    let mut ide_settings_doc = load_sanitized_ide_settings_doc(config_dir, &mut audit)?;
    to_portable_theme_ids(config_dir, &mut appearance, ide_settings_doc.as_mut());
    let snippets = load_sanitized_snippets(config_dir, &mut audit)?;
    let extensions = load_sanitized_extensions(config_dir)?;
    let ai_providers = load_sanitized_ai_providers(config_dir, &mut audit)?;

    let bundle = SyncProfileBundle {
        version: SYNC_PROFILE_SCHEMA_VERSION,
        exported_at_ms: now_ms(),
        device_label: device_label
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Dev Commander")
            .to_string(),
        locale: appearance.locale.clone(),
        appearance,
        keymap,
        code_completion,
        profiles,
        ide_settings_doc,
        snippets,
        extensions,
        ai_providers,
    };
    Ok((bundle, audit))
}

pub(crate) fn serialize_verified_bundle(
    bundle: &SyncProfileBundle,
    audit: &mut SyncSecretStripReport,
) -> DcResult<String> {
    let mut json_val = serde_json::to_value(bundle).map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("Failed to serialize sync profile: {err}"),
        )
    })?;
    strip_secrets_from_json(&mut json_val, "", audit);
    let pretty = serde_json::to_string_pretty(&json_val).map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("Failed to format sync profile JSON: {err}"),
        )
    })?;
    assert_no_secrets_in_serialized_json(&pretty)?;
    Ok(pretty)
}

/// Exports the current IDE profile as pretty, verified secret-free JSON.
pub fn export_sync_profile_bundle(
    config_dir: &Path,
    device_label: Option<&str>,
) -> DcResult<SyncExportResult> {
    let (bundle, mut audit) = build_sync_profile_bundle(config_dir, device_label)?;
    let json = serialize_verified_bundle(&bundle, &mut audit)?;
    let content_hash = canonical_bundle_hash(&bundle)?;
    Ok(SyncExportResult {
        json,
        content_hash,
        written_path: None,
        secret_audit: audit,
        snippet_count: bundle.snippets.len(),
        extension_profile_count: bundle
            .extensions
            .enabled_by_profile
            .len()
            .max(bundle.extensions.disabled_by_profile.len()),
        ai_provider_count: bundle.ai_providers.len(),
    })
}

/// Exports the current IDE profile atomically to `target_path` (strictly secret-free and symlink-safe).
pub fn export_sync_profile_to_file(
    config_dir: &Path,
    target_path: &Path,
    device_label: Option<&str>,
) -> DcResult<SyncExportResult> {
    validate_sync_target_path(target_path, Some(config_dir), false)?;
    let mut result = export_sync_profile_bundle(config_dir, device_label)?;
    atomic_write_no_symlink(target_path, result.json.as_bytes())?;
    result.written_path = Some(target_path.to_string_lossy().into_owned());
    Ok(result)
}

pub(crate) fn parse_and_sanitize_incoming_bundle(
    raw_json: &str,
) -> DcResult<(SyncProfileBundle, SyncSecretStripReport)> {
    if raw_json.len() > MAX_IMPORT_BYTES {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Profile archive exceeds 8 MiB safety limit.",
        ));
    }
    let mut val: Value = serde_json::from_str(raw_json).map_err(|err| {
        DcError::localized(
            DcErrorCode::InvalidInput,
            "errors.syncInvalidProfileJson",
            BTreeMap::new(),
            format!("Invalid profile JSON: {err}"),
        )
    })?;
    let mut audit = SyncSecretStripReport::default();
    strip_secrets_from_json(&mut val, "", &mut audit);
    let mut bundle: SyncProfileBundle = serde_json::from_value(val).map_err(|err| {
        DcError::localized(
            DcErrorCode::InvalidInput,
            "errors.syncInvalidProfileJson",
            BTreeMap::new(),
            format!("Unsupported or incomplete profile archive schema: {err}"),
        )
    })?;
    if bundle.version == 0 || bundle.version > SYNC_PROFILE_SCHEMA_VERSION {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Unsupported profile archive version: {}", bundle.version),
        ));
    }
    bundle.appearance = bundle.appearance.sanitized();
    bundle.code_completion = bundle.code_completion.sanitized();
    if !is_safe_https_or_loopback_url(&bundle.code_completion.local_fim_base_url) {
        bundle.code_completion.local_fim_base_url = "http://127.0.0.1:11434".to_string();
    }
    if let Some(doc) = bundle.ide_settings_doc.as_mut() {
        sanitize_ide_settings_doc(doc, &mut audit);
    }
    for provider in &mut bundle.ai_providers {
        let trimmed_kind = provider.kind.trim().to_string();
        if !matches!(
            trimmed_kind.as_str(),
            "claudeCodeCli" | "anthropic" | "openAi" | "gemini" | "localOpenAi"
        ) {
            return Err(DcError::localized(
                DcErrorCode::InvalidInput,
                "errors.syncInvalidProfileJson",
                BTreeMap::new(),
                format!(
                    "AI provider '{}' has unsupported kind '{}'.",
                    provider.id, trimmed_kind
                ),
            ));
        }
        provider.kind = trimmed_kind;
        let trimmed_url = provider.base_url.trim().to_string();
        if !trimmed_url.is_empty() && !is_safe_https_or_loopback_url(&trimmed_url) {
            return Err(DcError::localized(
                DcErrorCode::InvalidInput,
                "errors.syncInvalidProfileJson",
                BTreeMap::new(),
                format!(
                    "AI provider '{}' has an unsafe baseUrl (only https:// or loopback http:// allowed).",
                    provider.id
                ),
            ));
        }
        provider.base_url = trimmed_url;
        provider.api_key_env_var = provider
            .api_key_env_var
            .as_deref()
            .map(str::trim)
            .filter(|s| is_safe_env_var_name(s))
            .map(ToOwned::to_owned);
    }
    if !VALID_LOCALE_PREFERENCES.contains(&bundle.locale.as_str()) {
        bundle.locale = bundle.appearance.locale.clone();
    } else {
        bundle.appearance.locale = bundle.locale.clone();
    }
    Ok((bundle, audit))
}

pub(crate) fn diff_bundle_sections(
    current: &SyncProfileBundle,
    other: &SyncProfileBundle,
) -> Vec<String> {
    let mut changed = Vec::new();
    if current.locale != other.locale {
        changed.push("locale".to_string());
    }
    if current.appearance != other.appearance {
        changed.push("appearance".to_string());
    }
    if current.keymap != other.keymap {
        changed.push("keymap".to_string());
    }
    if current.code_completion != other.code_completion {
        changed.push("codeCompletion".to_string());
    }
    if current.profiles != other.profiles {
        changed.push("profiles".to_string());
    }
    if current.ide_settings_doc != other.ide_settings_doc {
        changed.push("ideSettings".to_string());
    }
    if current.snippets != other.snippets {
        changed.push("snippets".to_string());
    }
    if current.extensions != other.extensions {
        changed.push("extensions".to_string());
    }
    if current.ai_providers != other.ai_providers {
        changed.push("aiProviders".to_string());
    }
    changed
}

/// Parses a candidate profile JSON string and previews changed sections without mutating disk.
pub fn preview_sync_profile_import(
    config_dir: &Path,
    raw_json: &str,
) -> DcResult<SyncImportPreview> {
    let (incoming, audit) = parse_and_sanitize_incoming_bundle(raw_json)?;
    let (current, _) = build_sync_profile_bundle(config_dir, None)?;
    let changed_sections = diff_bundle_sections(&current, &incoming);
    Ok(SyncImportPreview {
        schema_version: incoming.version,
        device_label: incoming.device_label,
        locale: incoming.locale,
        changed_sections,
        snippet_count: incoming.snippets.len(),
        ai_provider_count: incoming.ai_providers.len(),
        keymap_override_count: incoming.keymap.overrides.len(),
        secret_audit: audit,
    })
}

pub(crate) fn apply_sync_profile_bundle(
    config_dir: &Path,
    bundle: &SyncProfileBundle,
) -> DcResult<Vec<String>> {
    let (current, _) = build_sync_profile_bundle(config_dir, None)?;
    let changed = diff_bundle_sections(&current, bundle);

    let mut appearance = bundle.appearance.clone().sanitized();
    if VALID_LOCALE_PREFERENCES.contains(&bundle.locale.as_str()) {
        appearance.locale = bundle.locale.clone();
    }
    let mut ide_settings_doc = bundle.ide_settings_doc.clone();
    keep_local_theme_ids(config_dir, &mut appearance, ide_settings_doc.as_mut())?;
    save_appearance_settings(config_dir, appearance)?;
    save_keymap_config(config_dir, bundle.keymap.clone())?;
    save_code_completion_settings(config_dir, bundle.code_completion.clone())?;
    // Preserve local machine-specific project_profiles while applying synced profile definitions.
    let existing_profiles = load_profile_store(config_dir)?;
    let mut merged_profiles = bundle.profiles.clone();
    merged_profiles.project_profiles = existing_profiles.project_profiles;
    save_profile_store(config_dir, merged_profiles)?;

    if let Some(mut clean_doc) = ide_settings_doc {
        let mut audit = SyncSecretStripReport::default();
        sanitize_ide_settings_doc(&mut clean_doc, &mut audit);
        // Merge sanitized synced settings on top of existing local ide_settings.json so local
        // machine-specific executable paths and local consent flags remain untouched.
        let ide_settings_path = config_dir.join(IDE_SETTINGS_DOC_FILE);
        let merged_doc =
            if let Some(mut existing) = read_json_optional::<Value>(&ide_settings_path)? {
                merge_json_objects(&mut existing, &clean_doc);
                existing
            } else {
                clean_doc
            };
        atomic_write_json(&ide_settings_path, &merged_doc)?;
    }

    atomic_write_json(&config_dir.join(LIVE_TEMPLATES_FILE), &bundle.snippets)?;

    // Merge extension enable/disable maps while preserving local workspace-specific overrides.
    let ext_path = config_dir.join(EXTENSIONS_STATE_FILE);
    let mut ext_val = read_json_optional::<Value>(&ext_path)?.unwrap_or_else(|| {
        serde_json::json!({
            "schemaVersion": 1,
            "activeProfileId": "default",
            "disabledByProfile": {},
            "enabledByProfile": {},
            "disabledByWorkspace": {},
            "localDevPaths": []
        })
    });
    if let Some(obj) = ext_val.as_object_mut() {
        obj.insert(
            "activeProfileId".to_string(),
            Value::String(bundle.extensions.active_profile_id.clone()),
        );
        obj.insert(
            "enabledByProfile".to_string(),
            serde_json::to_value(&bundle.extensions.enabled_by_profile).unwrap_or(Value::Null),
        );
        obj.insert(
            "disabledByProfile".to_string(),
            serde_json::to_value(&bundle.extensions.disabled_by_profile).unwrap_or(Value::Null),
        );
    }
    atomic_write_json(&ext_path, &ext_val)?;

    // Merge sanitized AI provider configs matching `dc_ai::ApiProviderConfig` 1:1 without ever
    // touching OS keychain secrets.
    let ai_path = config_dir.join(AI_PROVIDERS_FILE);
    if !bundle.ai_providers.is_empty() {
        let mut existing_list = read_json_optional::<Vec<Value>>(&ai_path)?.unwrap_or_default();
        for incoming_p in &bundle.ai_providers {
            let entry_val = serde_json::json!({
                "id": incoming_p.id,
                "kind": incoming_p.kind,
                "label": incoming_p.label,
                "model": incoming_p.model,
                "baseUrl": incoming_p.base_url,
                "apiKeyEnvVar": incoming_p.api_key_env_var,
                "enabled": incoming_p.enabled
            });
            if let Some(existing) = existing_list
                .iter_mut()
                .find(|v| v.get("id").and_then(Value::as_str) == Some(incoming_p.id.as_str()))
            {
                if let (Some(dst), Some(src)) = (existing.as_object_mut(), entry_val.as_object()) {
                    for (k, v) in src {
                        dst.insert(k.clone(), v.clone());
                    }
                }
            } else {
                existing_list.push(entry_val);
            }
        }
        atomic_write_json(&ai_path, &existing_list)?;
    }

    Ok(changed)
}

fn merge_json_objects(dst: &mut Value, src: &Value) {
    if let (Some(dst_obj), Some(src_obj)) = (dst.as_object_mut(), src.as_object()) {
        for (k, v) in src_obj {
            if let Some(existing) = dst_obj.get_mut(k)
                && existing.is_object()
                && v.is_object()
            {
                merge_json_objects(existing, v);
            } else {
                dst_obj.insert(k.clone(), v.clone());
            }
        }
    }
}

/// Imports a profile JSON string into `config_dir` (strictly stripping any incoming secrets).
pub fn import_sync_profile_json(config_dir: &Path, raw_json: &str) -> DcResult<SyncImportResult> {
    let (bundle, audit) = parse_and_sanitize_incoming_bundle(raw_json)?;
    let applied_sections = apply_sync_profile_bundle(config_dir, &bundle)?;
    Ok(SyncImportResult {
        applied_sections,
        snippet_count: bundle.snippets.len(),
        ai_provider_count: bundle.ai_providers.len(),
        secret_audit: audit,
        effective_locale: bundle.locale,
    })
}

/// Reads and imports a profile file from disk with strict symlink & 8 MiB size protection.
pub fn import_sync_profile_from_file(
    config_dir: &Path,
    source_path: &Path,
) -> DcResult<SyncImportResult> {
    let raw = read_regular_file_bounded(source_path, MAX_IMPORT_BYTES)?;
    import_sync_profile_json(config_dir, &raw)
}
