//! Static Extension Registry Index (Git-repo / local directory / private HTTPS) and
//! workspace `.dc/extensions.json` recommendations loader (`crates/dc-ext`).
//!
//! No fictitious default registry URLs exist anywhere in production code:
//! - Open VSX (`https://open-vsx.org/api`) is the default public declarative VSIX source.
//! - Users and teams can configure any static index registry (local Git checkout path or HTTPS
//!   JSON index with mandatory 64-char hex SHA-256 checksums for every release archive).

use crate::importer::strip_jsonc;
use crate::manifest_ext::UnifiedExtensionInstallResult;
use crate::manifest_io::install_unified_extension;
use crate::marketplace::{
    RegistryKind, RegistrySourceConfig, WorkspaceRecommendations, verify_package_sha256,
};
use crate::models::{CURRENT_ENGINE_VERSION, ExtensionPermission};
use crate::net_security::{ExtensionNetworkPolicy, GuardedHttpRequest, http_fetch_guarded};
use crate::registry::{parse_semver, version_satisfies_requirement};
use dc_core::{
    DcError, DcErrorCode, DcResult, atomic_write_json, read_json_optional, resolve_confined_path,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Persisted list of configured extension registries under `<config_dir>/extensions/`.
pub const REGISTRIES_CONFIG_FILE_NAME: &str = "registries.json";
/// Standard static index filename inside a static registry root (e.g. Git repository).
pub const STATIC_REGISTRY_INDEX_FILE_NAME: &str = "index.json";

/// Single versioned release record inside a static registry `index.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct StaticRegistryRelease {
    pub version: String,
    pub engine_requirement: String,
    /// Relative path inside a local/Git registry OR full `https://` archive URL.
    pub archive_path: String,
    /// Mandatory 64-character lowercase hex SHA-256 checksum of the `.dc-ext` archive.
    pub sha256: String,
    pub released_at: String,
    #[serde(default)]
    pub changelog: String,
}

/// Package catalog record inside a static registry `index.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct StaticRegistryPackage {
    pub id: String,
    pub name: String,
    pub publisher: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub permissions: Vec<ExtensionPermission>,
    #[serde(default)]
    pub contributions_summary: Vec<String>,
    #[serde(default)]
    pub has_wasm: bool,
    pub latest_version: String,
    pub releases: Vec<StaticRegistryRelease>,
}

/// Top-level static registry index file (`index.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct StaticRegistryIndex {
    pub schema_version: u32,
    pub registry_id: String,
    pub name: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub packages: Vec<StaticRegistryPackage>,
}

/// Serializable DTO for configured registry sources (never carries plaintext tokens).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionRegistrySourceDto {
    pub id: String,
    pub name: String,
    pub kind: RegistryKind,
    pub base_url: String,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub auth_keyring_key: Option<String>,
}

impl From<RegistrySourceConfig> for ExtensionRegistrySourceDto {
    fn from(c: RegistrySourceConfig) -> Self {
        Self {
            id: c.id,
            name: c.name,
            kind: c.kind,
            base_url: c.base_url,
            enabled: c.enabled,
            auth_keyring_key: c.auth_keyring_key,
        }
    }
}

impl From<ExtensionRegistrySourceDto> for RegistrySourceConfig {
    fn from(c: ExtensionRegistrySourceDto) -> Self {
        Self {
            id: c.id,
            name: c.name,
            kind: c.kind,
            base_url: c.base_url,
            enabled: c.enabled,
            auth_keyring_key: c.auth_keyring_key,
        }
    }
}

/// Returns honest default registry sources (Open VSX only; zero fictitious URLs).
pub fn default_registry_sources() -> Vec<ExtensionRegistrySourceDto> {
    vec![ExtensionRegistrySourceDto {
        id: "open-vsx".to_string(),
        name: "Open VSX Registry (Declarative VSIX)".to_string(),
        kind: RegistryKind::OpenVsx,
        base_url: "https://open-vsx.org/api".to_string(),
        enabled: true,
        auth_keyring_key: None,
    }]
}

/// Loads configured extension registry sources from `<config_dir>/extensions/registries.json`.
pub fn load_registry_sources(config_dir: &Path) -> DcResult<Vec<ExtensionRegistrySourceDto>> {
    let path = config_dir
        .join("extensions")
        .join(REGISTRIES_CONFIG_FILE_NAME);
    let saved = read_json_optional::<Vec<ExtensionRegistrySourceDto>>(&path)?;
    match saved {
        Some(list) if !list.is_empty() => Ok(list),
        _ => Ok(default_registry_sources()),
    }
}

/// Validates and atomically persists configured extension registry sources.
pub fn save_registry_sources(
    config_dir: &Path,
    sources: &[ExtensionRegistrySourceDto],
) -> DcResult<Vec<ExtensionRegistrySourceDto>> {
    for src in sources {
        let cfg: RegistrySourceConfig = src.clone().into();
        cfg.validate()?;
        validate_static_or_openvsx_url(&src.base_url)?;
    }
    let dir = config_dir.join("extensions");
    fs::create_dir_all(&dir).map_err(|err| DcError::from_io(err, &dir))?;
    let path = dir.join(REGISTRIES_CONFIG_FILE_NAME);
    atomic_write_json(&path, &sources)?;
    Ok(sources.to_vec())
}

fn validate_static_or_openvsx_url(raw: &str) -> DcResult<()> {
    let trimmed = raw.trim();
    if trimmed.starts_with("https://") || trimmed.starts_with("file://") {
        return Ok(());
    }
    let path = Path::new(trimmed);
    if path.is_absolute() {
        return Ok(());
    }
    Err(DcError::new(
        DcErrorCode::InvalidInput,
        format!(
            "Registry baseUrl '{trimmed}' must be an https:// URL, file:// URI, or absolute local directory path"
        ),
    ))
}

fn resolve_local_registry_root(base_url: &str) -> Option<PathBuf> {
    let trimmed = base_url.trim();
    if let Some(rest) = trimmed.strip_prefix("file://") {
        return Some(PathBuf::from(rest));
    }
    let path = Path::new(trimmed);
    if path.is_absolute() {
        return Some(path.to_path_buf());
    }
    None
}

/// Loads a [`StaticRegistryIndex`] from either a local/Git-cloned directory OR an SSRF-hardened
/// HTTPS URL (`<base_url>/index.json` or direct `.json` URL).
pub async fn fetch_static_registry_index(
    base_url: &str,
    allow_loopback_for_tests: bool,
) -> DcResult<StaticRegistryIndex> {
    if let Some(local_root) = resolve_local_registry_root(base_url) {
        return tokio::task::spawn_blocking(move || {
            let index_path = if local_root.is_file() {
                local_root
            } else {
                local_root.join(STATIC_REGISTRY_INDEX_FILE_NAME)
            };
            if !index_path.is_file() {
                return Err(DcError::with_path(
                    DcErrorCode::NotFound,
                    format!(
                        "Static registry index file not found at {}",
                        index_path.display()
                    ),
                    &index_path,
                ));
            }
            let raw = fs::read_to_string(&index_path)
                .map_err(|err| DcError::from_io(err, &index_path))?;
            let index: StaticRegistryIndex = serde_json::from_str(&raw).map_err(|err| {
                DcError::with_path(
                    DcErrorCode::InvalidInput,
                    format!("Invalid static registry index JSON: {err}"),
                    &index_path,
                )
            })?;
            validate_static_index(&index)?;
            Ok(index)
        })
        .await
        .map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Static registry local read task failed: {err}"),
            )
        })?;
    }

    let trimmed = base_url.trim().trim_end_matches('/');
    let index_url = if trimmed.ends_with(".json") {
        trimmed.to_string()
    } else {
        format!("{trimmed}/{STATIC_REGISTRY_INDEX_FILE_NAME}")
    };
    let parsed = reqwest::Url::parse(&index_url).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid static registry URL '{index_url}': {err}"),
        )
    })?;
    let host = parsed
        .host_str()
        .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Registry URL lacks host"))?
        .to_string();

    let policy = ExtensionNetworkPolicy::for_hosts(vec![host])
        .with_loopback_for_tests(allow_loopback_for_tests);
    let resp = http_fetch_guarded(
        &GuardedHttpRequest {
            method: "GET".to_string(),
            url: index_url.clone(),
            headers: vec![("Accept".to_string(), "application/json".to_string())],
            body: None,
        },
        &policy,
    )
    .await?;
    if !(200..300).contains(&resp.status) {
        return Err(DcError::new(
            DcErrorCode::IoError,
            format!(
                "Static registry index returned HTTP {} from {index_url}",
                resp.status
            ),
        ));
    }
    let index: StaticRegistryIndex = serde_json::from_slice(&resp.body_bytes).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid static registry index JSON from {index_url}: {err}"),
        )
    })?;
    validate_static_index(&index)?;
    Ok(index)
}

fn validate_static_index(index: &StaticRegistryIndex) -> DcResult<()> {
    if index.schema_version != 1 {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "Unsupported static registry schemaVersion {} (expected 1)",
                index.schema_version
            ),
        ));
    }
    for pkg in &index.packages {
        for rel in &pkg.releases {
            let sha = rel.sha256.trim();
            if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    format!(
                        "Static registry package '{}' v{} has invalid SHA-256 digest",
                        pkg.id, rel.version
                    ),
                ));
            }
        }
    }
    Ok(())
}

/// Fetches (from local directory or SSRF-hardened HTTPS), strictly verifies SHA-256 against the
/// static registry index, and installs a package through the unified extension pipeline.
#[allow(clippy::too_many_arguments)]
pub async fn install_from_static_registry(
    base_url: &str,
    package_id: &str,
    version: Option<&str>,
    config_dir: &Path,
    confirmed: bool,
    workspace_trusted: bool,
    approved_permissions: &[ExtensionPermission],
    allow_loopback_for_tests: bool,
) -> DcResult<UnifiedExtensionInstallResult> {
    if !workspace_trusted {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            "Installing extensions from static registries is blocked in Restricted Mode",
        ));
    }
    if !confirmed {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            "Installing an extension requires explicit user confirmation",
        ));
    }

    let index = fetch_static_registry_index(base_url, allow_loopback_for_tests).await?;
    let pkg = index
        .packages
        .iter()
        .find(|p| p.id == package_id)
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!(
                    "Package '{package_id}' not found in static registry '{}'",
                    index.name
                ),
            )
        })?;

    let target_ver = version.unwrap_or(pkg.latest_version.as_str());
    let release = pkg
        .releases
        .iter()
        .find(|r| r.version == target_ver)
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Version '{target_ver}' not found for package '{package_id}'"),
            )
        })?;

    if let Some(host_sv) = parse_semver(CURRENT_ENGINE_VERSION)
        && version_satisfies_requirement(host_sv, &release.engine_requirement) == Some(false)
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "Package '{}' v{} requires engine '{}', current engine is '{}'",
                pkg.id, release.version, release.engine_requirement, CURRENT_ENGINE_VERSION
            ),
        ));
    }

    let archive_bytes: Vec<u8> = if let Some(local_root) = resolve_local_registry_root(base_url) {
        let archive_rel = release.archive_path.clone();
        tokio::task::spawn_blocking(move || {
            let root_dir = if local_root.is_file() {
                local_root.parent().unwrap_or(&local_root).to_path_buf()
            } else {
                local_root
            };
            let confined = resolve_confined_path(&root_dir, &root_dir.join(&archive_rel))?;
            fs::read(&confined).map_err(|err| DcError::from_io(err, &confined))
        })
        .await
        .map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Static registry archive read task failed: {err}"),
            )
        })??
    } else {
        let trimmed = base_url.trim().trim_end_matches('/');
        let base_dir = trimmed
            .strip_suffix(&format!("/{STATIC_REGISTRY_INDEX_FILE_NAME}"))
            .unwrap_or(trimmed);
        let archive_url = if release.archive_path.starts_with("https://")
            || release.archive_path.starts_with("http://")
        {
            release.archive_path.clone()
        } else {
            format!(
                "{base_dir}/{}",
                release.archive_path.trim_start_matches('/')
            )
        };
        let parsed = reqwest::Url::parse(&archive_url).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Invalid archive URL '{archive_url}': {err}"),
            )
        })?;
        let host = parsed
            .host_str()
            .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Archive URL lacks host"))?
            .to_string();
        let policy = ExtensionNetworkPolicy::for_hosts(vec![host])
            .with_loopback_for_tests(allow_loopback_for_tests)
            .with_max_body_bytes(64 * 1024 * 1024);
        let resp = http_fetch_guarded(
            &GuardedHttpRequest {
                method: "GET".to_string(),
                url: archive_url.clone(),
                headers: Vec::new(),
                body: None,
            },
            &policy,
        )
        .await?;
        if !(200..300).contains(&resp.status) {
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!(
                    "Archive download returned HTTP {} from {archive_url}",
                    resp.status
                ),
            ));
        }
        resp.body_bytes
    };

    // Mandatory SHA-256 verification BEFORE touching disk or extracting!
    verify_package_sha256(&archive_bytes, &release.sha256)?;

    let cfg_owned = config_dir.to_path_buf();
    let approved_owned = approved_permissions.to_vec();
    tokio::task::spawn_blocking(move || {
        let tmp_dir = cfg_owned.join("extensions").join(".staging");
        fs::create_dir_all(&tmp_dir).map_err(|err| DcError::from_io(err, &tmp_dir))?;
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp_archive = tmp_dir.join(format!("reg-{nonce}.dc-ext"));
        fs::write(&tmp_archive, &archive_bytes)
            .map_err(|err| DcError::from_io(err, &tmp_archive))?;

        let install_res = install_unified_extension(
            &cfg_owned,
            &tmp_archive,
            confirmed,
            workspace_trusted,
            &approved_owned,
        );
        let _ = fs::remove_file(&tmp_archive);
        install_res
    })
    .await
    .map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("Static registry install task failed: {err}"),
        )
    })?
}

/// Parses workspace extension recommendations from `.dc/extensions.json` (primary),
/// `.dev-commander/extensions.json`, and `.vscode/extensions.json`.
pub fn parse_workspace_recommendations_unified(
    workspace_root: &Path,
) -> DcResult<WorkspaceRecommendations> {
    if !workspace_root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace root directory does not exist",
            workspace_root,
        ));
    }

    let candidates = [
        (
            workspace_root.join(".dc").join("extensions.json"),
            ".dc/extensions.json",
        ),
        (
            workspace_root
                .join(".dev-commander")
                .join("extensions.json"),
            ".dev-commander/extensions.json",
        ),
        (
            workspace_root.join(".vscode").join("extensions.json"),
            ".vscode/extensions.json",
        ),
    ];

    let mut raw_recommended = Vec::new();
    let mut unwanted_set = BTreeSet::new();
    let mut sources = Vec::new();

    for (path, label) in candidates {
        if !path.is_file() {
            continue;
        }
        let content = fs::read_to_string(&path).map_err(|err| DcError::from_io(err, &path))?;
        let cleaned = strip_jsonc(&content);
        let parsed: serde_json::Value = serde_json::from_str(&cleaned).map_err(|err| {
            DcError::with_path(
                DcErrorCode::InvalidInput,
                format!("Invalid JSONC in {label}: {err}"),
                &path,
            )
        })?;
        sources.push(label.to_string());

        if let Some(arr) = parsed.get("recommendations").and_then(|v| v.as_array()) {
            for id in arr.iter().filter_map(|v| v.as_str()).map(str::trim) {
                if !id.is_empty() {
                    raw_recommended.push(id.to_string());
                }
            }
        }
        if let Some(arr) = parsed
            .get("unwantedRecommendations")
            .and_then(|v| v.as_array())
        {
            for id in arr.iter().filter_map(|v| v.as_str()).map(str::trim) {
                if !id.is_empty() {
                    unwanted_set.insert(id.to_string());
                }
            }
        }
    }

    let mut seen = BTreeSet::new();
    let mut recommendations = Vec::new();
    for id in raw_recommended {
        let lower = id.to_ascii_lowercase();
        let is_unwanted = unwanted_set.iter().any(|u| u.eq_ignore_ascii_case(&id));
        if !is_unwanted && seen.insert(lower) {
            recommendations.push(id);
        }
    }

    Ok(WorkspaceRecommendations {
        recommendations,
        unwanted_recommendations: unwanted_set.into_iter().collect(),
        sources,
    })
}
