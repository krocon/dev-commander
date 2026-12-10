//! Data-driven Debug Adapter Registry (`crates/dc-debug/data/adapters.json`).
//!
//! Provides version-pinned, SHA-256-verified metadata for supported debug adapters
//! (`vscode-js-debug`, `debugpy`, `codelldb`, `lldb-dap`, `delve`, `java-debug`),
//! lockfile persistence inside the IDE-owned adapters directory, and truthful
//! discovery status combining IDE-managed, workspace, PATH, Xcode, and editor-extension
//! installations.

use crate::launch::{
    default_extension_search_dirs, detect_debug_adapters_in_dirs, find_executable_in_path,
};
use crate::models::{
    AdapterDiscoverySource, AdapterTransportKind, DebugAdapterKind, DetectedDebugAdapter,
};
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_json};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

/// Extension-contributed DAP debug adapter synced from `dc-extension.toml` or WIT `configure-server`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionDebugAdapterEntry {
    pub id: String,
    pub display_name: String,
    pub adapter_type: String,
    pub languages: Vec<String>,
    pub command: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub download_url: Option<String>,
    pub download_sha256: Option<String>,
    pub extension_id: String,
}

static EXTENSION_DEBUG_ADAPTERS: OnceLock<RwLock<Vec<ExtensionDebugAdapterEntry>>> =
    OnceLock::new();

fn extension_debug_store() -> &'static RwLock<Vec<ExtensionDebugAdapterEntry>> {
    EXTENSION_DEBUG_ADAPTERS.get_or_init(|| RwLock::new(Vec::new()))
}

/// Replaces the process-wide extension-contributed DAP adapters list.
pub fn sync_extension_debug_adapters(entries: Vec<ExtensionDebugAdapterEntry>) {
    if let Ok(mut guard) = extension_debug_store().write() {
        *guard = entries;
    }
}

/// Returns all currently active extension-contributed DAP adapters.
pub fn list_extension_debug_adapters() -> Vec<ExtensionDebugAdapterEntry> {
    extension_debug_store()
        .read()
        .map(|g| g.clone())
        .unwrap_or_default()
}

/// Resolves active extension-contributed DAP adapters into [`DetectedDebugAdapter`] records.
pub fn list_extension_detected_debug_adapters(
    path_env: Option<&OsStr>,
) -> Vec<DetectedDebugAdapter> {
    list_extension_debug_adapters()
        .into_iter()
        .map(|ext| {
            let cmd_path = PathBuf::from(&ext.command);
            let resolved = if cmd_path.is_file() {
                Some(cmd_path)
            } else {
                path_env.and_then(|p| find_executable_in_path(p, &ext.command))
            };
            let available = resolved.is_some();
            let kind = DebugAdapterKind::from_launch_type(&ext.adapter_type)
                .unwrap_or(DebugAdapterKind::LldbDap);
            DetectedDebugAdapter {
                kind,
                name: ext.display_name,
                command: resolved.unwrap_or_else(|| PathBuf::from(&ext.command)),
                args: ext.args,
                source: AdapterDiscoverySource::VsCodeExtension,
                transport: AdapterTransportKind::Stdio,
                env: ext.env,
                available,
                adapter_id: Some(ext.id),
                version: None,
                description: Some(format!("Contributed by extension '{}'", ext.extension_id)),
            }
        })
        .collect()
}

const ADAPTERS_MANIFEST_JSON: &str = include_str!("../data/adapters.json");
const INSTALLED_LOCKFILE_NAME: &str = "installed-adapters.json";

/// Archive container format for a downloadable debug adapter artifact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum DebugAdapterArchiveKind {
    TarGz,
    Zip,
    Vsix,
    Wheel,
}

/// Platform-specific pinned download artifact for a debug adapter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DebugAdapterManifestArtifact {
    pub url: String,
    pub sha256: String,
    pub archive_kind: DebugAdapterArchiveKind,
    pub entrypoint_rel_path: String,
}

/// Single adapter entry from `crates/dc-debug/data/adapters.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DebugAdapterManifestEntry {
    pub id: String,
    pub display_name: String,
    pub adapter_kinds: Vec<DebugAdapterKind>,
    pub languages: Vec<String>,
    pub version: String,
    pub license: String,
    pub homepage: String,
    pub description: String,
    pub transport: AdapterTransportKind,
    pub supports_auto_install: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub requires_runtime: Option<String>,
    pub install_hint: String,
    #[serde(default)]
    pub artifacts: BTreeMap<String, DebugAdapterManifestArtifact>,
}

impl DebugAdapterManifestEntry {
    /// Resolves the artifact matching `platform` (falling back to `"any"`).
    pub fn artifact_for_platform(&self, platform: &str) -> Option<&DebugAdapterManifestArtifact> {
        self.artifacts
            .get(platform)
            .or_else(|| self.artifacts.get("any"))
    }
}

/// Persisted metadata for an IDE-managed adapter installed into `<adapters_dir>/<id>/<version>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct InstalledDebugAdapterLock {
    pub adapter_id: String,
    pub version: String,
    pub sha256: String,
    pub installed_at_epoch_secs: u64,
    pub install_dir: PathBuf,
    pub entrypoint: PathBuf,
}

/// Root lockfile schema written to `<adapters_dir>/installed-adapters.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledAdaptersLockFile {
    pub schema_version: u32,
    #[serde(default)]
    pub adapters: BTreeMap<String, InstalledDebugAdapterLock>,
}

/// Combined registry + host discovery status returned to the IDE UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DebugAdapterRegistryStatus {
    pub id: String,
    pub display_name: String,
    pub adapter_kinds: Vec<DebugAdapterKind>,
    pub languages: Vec<String>,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub installed_version: Option<String>,
    pub license: String,
    pub homepage: String,
    pub description: String,
    pub transport: AdapterTransportKind,
    pub installed: bool,
    pub managed_by_ide: bool,
    pub supports_auto_install: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub download_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub download_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub requires_runtime: Option<String>,
    pub runtime_available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub source: Option<AdapterDiscoverySource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub resolved_command: Option<String>,
    pub install_hint: String,
}

/// Progress phase emitted while downloading, verifying, and extracting an adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum DebugAdapterInstallStage {
    Downloading,
    Verifying,
    Extracting,
    Completed,
    Failed,
}

/// Streaming progress payload emitted over Tauri `Channel` during adapter installation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DebugAdapterInstallProgress {
    pub adapter_id: String,
    pub stage: DebugAdapterInstallStage,
    pub bytes_downloaded: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub total_bytes: Option<u64>,
    pub message: String,
}

/// Outcome returned by `debug_install_adapter` upon verified installation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DebugAdapterInstallResult {
    pub adapter_id: String,
    pub version: String,
    pub sha256: String,
    pub install_dir: String,
    pub entrypoint: String,
    pub status: DebugAdapterRegistryStatus,
}

/// Returns the canonical platform identifier matching keys in `adapters.json`.
pub fn current_target_platform() -> &'static str {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "macos-arm64"
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        "macos-x64"
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        "linux-x64"
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        "linux-arm64"
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        "windows-x64"
    }
    #[cfg(not(any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "aarch64"),
        all(target_os = "windows", target_arch = "x86_64"),
    )))]
    {
        "unknown"
    }
}

/// Parses and caches the embedded `crates/dc-debug/data/adapters.json` manifest.
pub fn builtin_adapter_manifest() -> DcResult<&'static [DebugAdapterManifestEntry]> {
    static CACHE: OnceLock<Result<Vec<DebugAdapterManifestEntry>, String>> = OnceLock::new();
    let parsed = CACHE.get_or_init(|| {
        serde_json::from_str::<Vec<DebugAdapterManifestEntry>>(ADAPTERS_MANIFEST_JSON)
            .map_err(|err| format!("failed to parse embedded debug adapter manifest: {err}"))
    });
    match parsed {
        Ok(entries) => Ok(entries.as_slice()),
        Err(msg) => Err(DcError::new(DcErrorCode::Internal, msg.clone())),
    }
}

/// Looks up a single adapter entry by `id` in the embedded manifest.
pub fn find_manifest_entry(adapter_id: &str) -> DcResult<&'static DebugAdapterManifestEntry> {
    let entries = builtin_adapter_manifest()?;
    entries
        .iter()
        .find(|entry| entry.id == adapter_id)
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Unknown debug adapter '{adapter_id}' in registry"),
            )
        })
}

/// Returns the lockfile path inside `adapters_dir`.
pub fn installed_lockfile_path(adapters_dir: &Path) -> PathBuf {
    adapters_dir.join(INSTALLED_LOCKFILE_NAME)
}

/// Loads `installed-adapters.json` from `adapters_dir`, returning an empty lockfile if absent.
pub fn load_installed_adapters_lock(adapters_dir: &Path) -> DcResult<InstalledAdaptersLockFile> {
    let path = installed_lockfile_path(adapters_dir);
    if !path.is_file() {
        return Ok(InstalledAdaptersLockFile {
            schema_version: 1,
            adapters: BTreeMap::new(),
        });
    }
    let raw = std::fs::read_to_string(&path).map_err(|err| DcError::from_io(err, &path))?;
    serde_json::from_str::<InstalledAdaptersLockFile>(&raw).map_err(|err| {
        DcError::with_path(
            DcErrorCode::InvalidInput,
            format!("failed to parse installed-adapters.json: {err}"),
            &path,
        )
    })
}

/// Atomically persists `installed-adapters.json` inside `adapters_dir`.
pub fn save_installed_adapters_lock(
    adapters_dir: &Path,
    lock: &InstalledAdaptersLockFile,
) -> DcResult<()> {
    let path = installed_lockfile_path(adapters_dir);
    atomic_write_json(&path, lock)
}

/// Resolves an IDE-managed adapter installation directory and entrypoint if present on disk.
pub fn find_ide_managed_adapter(
    adapters_dir: &Path,
    adapter_id: &str,
) -> Option<InstalledDebugAdapterLock> {
    if let Ok(lock) = load_installed_adapters_lock(adapters_dir)
        && let Some(entry) = lock.adapters.get(adapter_id)
        && entry.entrypoint.is_file()
    {
        return Some(entry.clone());
    }

    // Fallback: verify pinned manifest layout on disk even if lockfile was not yet written.
    let manifest = find_manifest_entry(adapter_id).ok()?;
    let artifact = manifest.artifact_for_platform(current_target_platform())?;
    let install_dir = adapters_dir.join(&manifest.id).join(&manifest.version);
    let entrypoint = install_dir.join(&artifact.entrypoint_rel_path);
    if entrypoint.is_file() {
        Some(InstalledDebugAdapterLock {
            adapter_id: manifest.id.clone(),
            version: manifest.version.clone(),
            sha256: artifact.sha256.clone(),
            installed_at_epoch_secs: 0,
            install_dir,
            entrypoint,
        })
    } else {
        None
    }
}

/// Resolves the `com.microsoft.java.debug.plugin-*.jar` bundle path for `jdtls` if installed
/// in `adapters_dir` or known editor extension directories.
pub fn resolve_java_debug_plugin_jar(
    adapters_dir: Option<&Path>,
    extension_dirs: &[PathBuf],
) -> Option<PathBuf> {
    if let Some(dir) = adapters_dir
        && let Some(managed) = find_ide_managed_adapter(dir, "java-debug")
        && managed.entrypoint.is_file()
    {
        return Some(managed.entrypoint);
    }

    for ext_dir in extension_dirs {
        let Ok(entries) = std::fs::read_dir(ext_dir) else {
            continue;
        };
        let mut matches: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let name = entry.file_name();
                let name_str = name.to_str()?;
                if !name_str.starts_with("vscjava.vscode-java-debug-") {
                    return None;
                }
                let server_dir = entry.path().join("server");
                let jars = std::fs::read_dir(server_dir).ok()?;
                jars.filter_map(Result::ok).map(|j| j.path()).find(|p| {
                    p.file_name().and_then(OsStr::to_str).is_some_and(|n| {
                        n.starts_with("com.microsoft.java.debug.plugin-") && n.ends_with(".jar")
                    })
                })
            })
            .collect();
        matches.sort();
        if let Some(found) = matches.pop() {
            return Some(found);
        }
    }
    None
}

/// Lists all debug adapters in the embedded registry enriched with live installation and runtime status.
pub fn list_adapter_registry(
    workspace_root: &Path,
    adapters_dir: Option<&Path>,
) -> DcResult<Vec<DebugAdapterRegistryStatus>> {
    list_adapter_registry_for_trust(workspace_root, adapters_dir, true)
}

/// Trust-aware variant of [`list_adapter_registry`]: excludes extension-contributed DAP adapters
/// when `include_extensions` is `false` (Restricted Mode / untrusted workspace).
pub fn list_adapter_registry_for_trust(
    workspace_root: &Path,
    adapters_dir: Option<&Path>,
    include_extensions: bool,
) -> DcResult<Vec<DebugAdapterRegistryStatus>> {
    let path_env = std::env::var_os("PATH");
    let ext_dirs = default_extension_search_dirs();
    list_adapter_registry_with_env_and_trust(
        workspace_root,
        adapters_dir,
        path_env.as_deref(),
        &ext_dirs,
        current_target_platform(),
        include_extensions,
    )
}

/// Deterministic variant of [`list_adapter_registry`] for unit tests.
pub fn list_adapter_registry_with_env(
    workspace_root: &Path,
    adapters_dir: Option<&Path>,
    path_env: Option<&OsStr>,
    extension_dirs: &[PathBuf],
    platform: &str,
) -> DcResult<Vec<DebugAdapterRegistryStatus>> {
    list_adapter_registry_with_env_and_trust(
        workspace_root,
        adapters_dir,
        path_env,
        extension_dirs,
        platform,
        true,
    )
}

/// Deterministic trust-aware variant of [`list_adapter_registry_with_env`].
pub fn list_adapter_registry_with_env_and_trust(
    workspace_root: &Path,
    adapters_dir: Option<&Path>,
    path_env: Option<&OsStr>,
    extension_dirs: &[PathBuf],
    platform: &str,
    include_extensions: bool,
) -> DcResult<Vec<DebugAdapterRegistryStatus>> {
    let manifest = builtin_adapter_manifest()?;
    let detected =
        detect_debug_adapters_in_dirs(workspace_root, adapters_dir, path_env, extension_dirs);

    let mut statuses = Vec::with_capacity(manifest.len());
    for entry in manifest {
        let artifact = entry.artifact_for_platform(platform);
        let managed = adapters_dir.and_then(|dir| find_ide_managed_adapter(dir, &entry.id));
        let runtime_available = match entry.requires_runtime.as_deref() {
            None => true,
            Some("python3") => path_env.is_some_and(|p| {
                find_executable_in_path(p, "python3").is_some()
                    || find_executable_in_path(p, "python").is_some()
            }),
            Some(bin) => path_env.is_some_and(|p| find_executable_in_path(p, bin).is_some()),
        };

        // Match the best available discovered adapter entry for this registry item.
        let matched = detected.iter().find(|d| {
            d.available
                && (d.adapter_id.as_deref() == Some(entry.id.as_str())
                    || entry.adapter_kinds.contains(&d.kind))
        });

        let installed = matched.is_some();
        let managed_by_ide = managed.is_some();
        let installed_version = managed
            .as_ref()
            .map(|m| m.version.clone())
            .or_else(|| matched.and_then(|d| d.version.clone()));
        let resolved_command = matched.map(|d| {
            if d.args.is_empty() {
                d.command.to_string_lossy().into_owned()
            } else {
                format!("{} {}", d.command.display(), d.args.join(" "))
            }
        });
        let source = matched.map(|d| d.source);

        statuses.push(DebugAdapterRegistryStatus {
            id: entry.id.clone(),
            display_name: entry.display_name.clone(),
            adapter_kinds: entry.adapter_kinds.clone(),
            languages: entry.languages.clone(),
            version: entry.version.clone(),
            installed_version,
            license: entry.license.clone(),
            homepage: entry.homepage.clone(),
            description: entry.description.clone(),
            transport: entry.transport,
            installed,
            managed_by_ide,
            supports_auto_install: entry.supports_auto_install && artifact.is_some(),
            download_url: artifact.map(|a| a.url.clone()),
            download_sha256: artifact.map(|a| a.sha256.clone()),
            requires_runtime: entry.requires_runtime.clone(),
            runtime_available,
            source,
            resolved_command,
            install_hint: entry.install_hint.clone(),
        });
    }

    if include_extensions {
        for ext in list_extension_debug_adapters() {
            if statuses.iter().any(|s| s.id == ext.id) {
                continue;
            }
            let cmd_path = PathBuf::from(&ext.command);
            let resolved = if cmd_path.is_file() {
                Some(cmd_path)
            } else {
                path_env.and_then(|p| find_executable_in_path(p, &ext.command))
            };
            let installed = resolved.is_some();
            let resolved_command = resolved.map(|p| {
                if ext.args.is_empty() {
                    p.to_string_lossy().into_owned()
                } else {
                    format!("{} {}", p.display(), ext.args.join(" "))
                }
            });
            let kind = DebugAdapterKind::from_launch_type(&ext.adapter_type)
                .unwrap_or(DebugAdapterKind::LldbDap);
            statuses.push(DebugAdapterRegistryStatus {
                id: ext.id.clone(),
                display_name: ext.display_name.clone(),
                adapter_kinds: vec![kind],
                languages: ext.languages.clone(),
                version: "extension".to_string(),
                installed_version: installed.then(|| "extension".to_string()),
                license: "Extension".to_string(),
                homepage: String::new(),
                description: format!("Contributed by extension '{}'", ext.extension_id),
                transport: AdapterTransportKind::Stdio,
                installed,
                managed_by_ide: false,
                supports_auto_install: ext.download_url.is_some() && ext.download_sha256.is_some(),
                download_url: ext.download_url,
                download_sha256: ext.download_sha256,
                requires_runtime: None,
                runtime_available: true,
                source: installed.then_some(AdapterDiscoverySource::VsCodeExtension),
                resolved_command,
                install_hint: format!(
                    "Provided by extension '{}' (command: {})",
                    ext.extension_id, ext.command
                ),
            });
        }
    }

    Ok(statuses)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_manifest_parses_with_valid_sha256_and_required_adapters() {
        let entries = builtin_adapter_manifest().expect("parse embedded adapters.json");
        let ids: Vec<&str> = entries.iter().map(|e| e.id.as_str()).collect();
        for required in [
            "vscode-js-debug",
            "debugpy",
            "codelldb",
            "lldb-dap",
            "delve",
            "java-debug",
        ] {
            assert!(
                ids.contains(&required),
                "manifest must contain '{required}', found {ids:?}"
            );
        }

        for entry in entries {
            assert!(
                !entry.license.trim().is_empty(),
                "license missing for {}",
                entry.id
            );
            for (platform, artifact) in &entry.artifacts {
                assert!(
                    artifact.url.starts_with("https://"),
                    "non-HTTPS url for {} ({platform})",
                    entry.id
                );
                assert_eq!(
                    artifact.sha256.len(),
                    64,
                    "invalid SHA-256 length for {} ({platform})",
                    entry.id
                );
                assert!(
                    artifact.sha256.chars().all(|c| c.is_ascii_hexdigit()),
                    "non-hex SHA-256 for {} ({platform})",
                    entry.id
                );
                assert!(
                    !artifact.entrypoint_rel_path.is_empty(),
                    "missing entrypoint for {} ({platform})",
                    entry.id
                );
            }
        }
    }
}
