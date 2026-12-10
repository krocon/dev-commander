//! Versioned, data-driven LSP Server Registry (`crates/dc-lsp/data/lsp-registry.json`).
//!
//! Covers 30+ language servers (including `gopls`, `clangd`, `csharp-ls`, `phpactor`,
//! `ruby-lsp`, `kotlin-lsp`, `sourcekit-lsp`, `bash-language-server`, `yaml-language-server`,
//! `taplo`, `dockerfile-language-server`, `lua-language-server`, `zls`, `terraform-ls`,
//! `vue-language-server`, `eslint`, plus TypeScript/Rust/Python/Java/Web/SQL/GraphQL/Protobuf),
//! tracks IDE-managed lockfile state in `<lsp_servers_dir>/installed-servers.json`, detects
//! pinned version updates, and computes active-file server recommendations.

use crate::discovery::{
    ServerDiscoverySource, detect_language_servers_for_trust_with_dir, find_executable_in_path,
};
use crate::protocol::LspServerKind;
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_json, read_json_optional};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const LSP_REGISTRY_JSON: &str = include_str!("../data/lsp-registry.json");
const INSTALLED_SERVERS_LOCKFILE: &str = "installed-servers.json";

/// Archive container format for `githubRelease` LSP server artifacts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum LspArchiveKind {
    TarGz,
    TarXz,
    Zip,
    Binary,
}

/// Supported isolated installation strategies in `lsp-registry.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum LspInstallStrategy {
    Npm,
    GithubRelease,
    GoInstall,
    Cargo,
    Pip,
    Uv,
    DotnetTool,
    Gem,
    System,
}

/// Platform-specific pinned download artifact for a GitHub/HTTPS release binary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspRegistryArtifact {
    pub url: String,
    pub sha256: String,
    pub archive_kind: LspArchiveKind,
    pub entrypoint_rel_path: String,
}

/// Single server entry from `crates/dc-lsp/data/lsp-registry.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspRegistryEntry {
    pub id: String,
    pub display_name: String,
    pub server_kind: LspServerKind,
    #[serde(default)]
    pub languages: Vec<String>,
    #[serde(default)]
    pub file_extensions: Vec<String>,
    #[serde(default)]
    pub root_markers: Vec<String>,
    #[serde(default)]
    pub binary_names: Vec<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub initialization_options: Value,
    pub version: String,
    pub license: String,
    pub homepage: String,
    pub description: String,
    pub install_strategy: LspInstallStrategy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub package_spec: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub requires_runtime: Option<String>,
    pub supports_auto_install: bool,
    pub install_hint: String,
    #[serde(default)]
    pub artifacts: BTreeMap<String, LspRegistryArtifact>,
}

impl LspRegistryEntry {
    /// Resolves the pinned release artifact matching `platform` (falling back to `"any"`).
    pub fn artifact_for_platform(&self, platform: &str) -> Option<&LspRegistryArtifact> {
        self.artifacts
            .get(platform)
            .or_else(|| self.artifacts.get("any"))
    }

    /// Returns `true` when `path` matches one of this server's file extensions or filenames.
    pub fn matches_file_path(&self, path: &Path) -> bool {
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            let lower = name.to_ascii_lowercase();
            if self.languages.iter().any(|l| l == "dockerfile")
                && (lower == "dockerfile"
                    || lower.starts_with("dockerfile.")
                    || lower == "containerfile"
                    || lower.starts_with("containerfile."))
            {
                return true;
            }
            if self.languages.iter().any(|l| l == "ruby")
                && matches!(lower.as_str(), "gemfile" | "rakefile")
            {
                return true;
            }
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            return false;
        };
        let ext_lower = ext.trim_start_matches('.').to_ascii_lowercase();
        self.file_extensions
            .iter()
            .any(|e| e.trim_start_matches('.').eq_ignore_ascii_case(&ext_lower))
    }
}

/// Root schema of `crates/dc-lsp/data/lsp-registry.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LspRegistryFile {
    pub schema_version: u32,
    pub servers: Vec<LspRegistryEntry>,
}

/// Persisted metadata for an IDE-managed LSP server installed into `<lsp_servers_dir>/<id>/<ver>/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct InstalledLspServerLock {
    pub server_id: String,
    pub version: String,
    pub sha256: String,
    pub installed_at_epoch_secs: u64,
    pub install_dir: PathBuf,
    pub entrypoint: PathBuf,
}

/// Root lockfile written to `<lsp_servers_dir>/installed-servers.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledLspLockFile {
    pub schema_version: u32,
    #[serde(default)]
    pub servers: BTreeMap<String, InstalledLspServerLock>,
}

/// Combined registry + host discovery status returned to the IDE UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspRegistryServerStatus {
    pub id: String,
    pub display_name: String,
    pub server_kind: LspServerKind,
    pub languages: Vec<String>,
    pub file_extensions: Vec<String>,
    pub root_markers: Vec<String>,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub installed_version: Option<String>,
    pub update_available: bool,
    pub license: String,
    pub homepage: String,
    pub description: String,
    pub install_strategy: LspInstallStrategy,
    pub installed: bool,
    pub managed_by_ide: bool,
    pub supports_auto_install: bool,
    pub matches_active_file: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub requires_runtime: Option<String>,
    pub runtime_available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub source: Option<ServerDiscoverySource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub resolved_command: Option<String>,
    pub install_hint: String,
}

/// Progress phase emitted over Tauri `Channel` during LSP server installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum LspInstallStage {
    Downloading,
    Verifying,
    Extracting,
    Installing,
    Completed,
    Failed,
}

/// Streaming progress payload emitted during LSP server installation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspInstallProgress {
    pub server_id: String,
    pub stage: LspInstallStage,
    pub bytes_downloaded: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub total_bytes: Option<u64>,
    pub message: String,
}

/// Result returned after verified isolated installation of an LSP server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspInstallResult {
    pub server_id: String,
    pub version: String,
    pub sha256: String,
    pub install_dir: String,
    pub entrypoint: String,
    pub status: LspRegistryServerStatus,
}

/// Canonical platform identifier matching artifact keys in `lsp-registry.json`.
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

static PARSED_REGISTRY: OnceLock<Result<LspRegistryFile, String>> = OnceLock::new();

/// Loads the embedded versioned LSP registry (`crates/dc-lsp/data/lsp-registry.json`).
pub fn lsp_registry_entries() -> DcResult<&'static [LspRegistryEntry]> {
    let parsed = PARSED_REGISTRY.get_or_init(|| {
        serde_json::from_str::<LspRegistryFile>(LSP_REGISTRY_JSON).map_err(|err| err.to_string())
    });
    match parsed {
        Ok(file) => Ok(&file.servers),
        Err(msg) => Err(DcError::new(
            DcErrorCode::Internal,
            format!("failed to parse embedded lsp-registry.json: {msg}"),
        )),
    }
}

/// Looks up a registry entry by exact `server_id`.
pub fn find_registry_entry(server_id: &str) -> DcResult<&'static LspRegistryEntry> {
    let entries = lsp_registry_entries()?;
    entries.iter().find(|e| e.id == server_id).ok_or_else(|| {
        DcError::new(
            DcErrorCode::NotFound,
            format!("unknown LSP registry server '{server_id}'"),
        )
    })
}

/// Loads the IDE-managed installed LSP servers lockfile from `<lsp_servers_dir>/installed-servers.json`.
pub fn load_installed_servers_lock(lsp_servers_dir: &Path) -> DcResult<InstalledLspLockFile> {
    let path = lsp_servers_dir.join(INSTALLED_SERVERS_LOCKFILE);
    Ok(
        read_json_optional::<InstalledLspLockFile>(&path)?.unwrap_or(InstalledLspLockFile {
            schema_version: 1,
            servers: BTreeMap::new(),
        }),
    )
}

/// Atomically persists the installed LSP servers lockfile.
pub fn save_installed_servers_lock(
    lsp_servers_dir: &Path,
    lock: &InstalledLspLockFile,
) -> DcResult<()> {
    std::fs::create_dir_all(lsp_servers_dir)
        .map_err(|err| DcError::from_io(err, lsp_servers_dir))?;
    let path = lsp_servers_dir.join(INSTALLED_SERVERS_LOCKFILE);
    atomic_write_json(&path, lock)
}

fn check_runtime_available(runtime: Option<&str>) -> bool {
    let Some(bin) = runtime.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    if bin == "python3" {
        return find_executable_in_path("python3").is_some()
            || find_executable_in_path("python").is_some()
            || find_executable_in_path("uv").is_some();
    }
    find_executable_in_path(bin).is_some()
}

/// Computes the combined registry + discovery status for every server in `lsp-registry.json`.
pub fn list_lsp_registry_statuses(
    lsp_servers_dir: &Path,
    workspace_root: &Path,
    workspace_trusted: bool,
    active_file_path: Option<&Path>,
) -> DcResult<Vec<LspRegistryServerStatus>> {
    let entries = lsp_registry_entries()?;
    let lock = load_installed_servers_lock(lsp_servers_dir).unwrap_or_default();
    let detected = detect_language_servers_for_trust_with_dir(
        workspace_root,
        workspace_trusted,
        Some(lsp_servers_dir),
    );

    let mut statuses = Vec::with_capacity(entries.len());
    for entry in entries {
        let managed_lock = lock
            .servers
            .get(&entry.id)
            .filter(|l| l.entrypoint.is_file());
        let matching_detected = detected.iter().find(|d| {
            d.server_id.as_deref() == Some(entry.id.as_str())
                || (d.kind == entry.server_kind
                    && entry.binary_names.iter().any(|b| {
                        d.command
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .is_some_and(|stem| stem.eq_ignore_ascii_case(b))
                    }))
        });

        let (installed, managed_by_ide, installed_version, source, resolved_command) =
            if let Some(m) = managed_lock {
                (
                    true,
                    true,
                    Some(m.version.clone()),
                    Some(ServerDiscoverySource::IdeManaged),
                    Some(m.entrypoint.to_string_lossy().into_owned()),
                )
            } else if let Some(d) = matching_detected {
                (
                    true,
                    d.source == ServerDiscoverySource::IdeManaged,
                    None,
                    Some(d.source),
                    Some(d.command.to_string_lossy().into_owned()),
                )
            } else {
                (false, false, None, None, None)
            };

        let update_available = managed_by_ide
            && installed_version
                .as_deref()
                .is_some_and(|ver| ver != entry.version && entry.version != "system");

        let matches_active_file = active_file_path.is_some_and(|p| entry.matches_file_path(p));
        let runtime_available = check_runtime_available(entry.requires_runtime.as_deref());

        statuses.push(LspRegistryServerStatus {
            id: entry.id.clone(),
            display_name: entry.display_name.clone(),
            server_kind: entry.server_kind,
            languages: entry.languages.clone(),
            file_extensions: entry.file_extensions.clone(),
            root_markers: entry.root_markers.clone(),
            version: entry.version.clone(),
            installed_version,
            update_available,
            license: entry.license.clone(),
            homepage: entry.homepage.clone(),
            description: entry.description.clone(),
            install_strategy: entry.install_strategy,
            installed,
            managed_by_ide,
            supports_auto_install: entry.supports_auto_install,
            matches_active_file,
            requires_runtime: entry.requires_runtime.clone(),
            runtime_available,
            source,
            resolved_command,
            install_hint: entry.install_hint.clone(),
        });
    }

    // Include active extension-contributed LSP servers (manifest + WIT `configure-server`) when trusted.
    if workspace_trusted {
        for ext_spec in crate::custom::list_extension_lsp_servers() {
            if !ext_spec.enabled || statuses.iter().any(|s| s.id == ext_spec.id) {
                continue;
            }
            let cmd_path = PathBuf::from(&ext_spec.command);
            let resolved_bin = if cmd_path.is_file() {
                Some(cmd_path)
            } else {
                find_executable_in_path(&ext_spec.command)
            };
            let installed = resolved_bin.is_some();
            let resolved_command = resolved_bin.map(|p| p.to_string_lossy().into_owned());
            let source = installed.then_some(ServerDiscoverySource::CustomConfig);
            let matches_active_file =
                active_file_path.is_some_and(|p| ext_spec.matches_document(Some(p), None));
            statuses.push(LspRegistryServerStatus {
                id: ext_spec.id.clone(),
                display_name: if ext_spec.name.trim().is_empty() {
                    ext_spec.id.clone()
                } else {
                    ext_spec.name.clone()
                },
                server_kind: LspServerKind::Custom,
                languages: ext_spec.languages.clone(),
                file_extensions: ext_spec.file_extensions.clone(),
                root_markers: ext_spec.root_markers.clone(),
                version: "extension".to_string(),
                installed_version: installed.then(|| "extension".to_string()),
                update_available: false,
                license: "Extension".to_string(),
                homepage: String::new(),
                description: format!("Extension-contributed LSP server ({})", ext_spec.command),
                install_strategy: LspInstallStrategy::System,
                installed,
                managed_by_ide: false,
                supports_auto_install: false,
                matches_active_file,
                requires_runtime: None,
                runtime_available: true,
                source,
                resolved_command,
                install_hint: format!(
                    "Provided by an installed extension (command: {})",
                    ext_spec.command
                ),
            });
        }
    }

    Ok(statuses)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn embedded_registry_contains_all_16_required_and_existing_servers() {
        let entries = lsp_registry_entries().expect("parse embedded lsp-registry.json");
        assert!(
            entries.len() >= 25,
            "expected >= 25 servers in registry, got {}",
            entries.len()
        );
        let required = [
            "gopls",
            "clangd",
            "csharp-ls",
            "phpactor",
            "ruby-lsp",
            "kotlin-lsp",
            "sourcekit-lsp",
            "bash-language-server",
            "yaml-language-server",
            "taplo",
            "dockerfile-language-server",
            "lua-language-server",
            "zls",
            "terraform-ls",
            "vue-language-server",
            "eslint",
            "typescript-language-server",
            "rust-analyzer",
            "basedpyright",
            "jdtls",
        ];
        for id in required {
            assert!(
                entries.iter().any(|e| e.id == id),
                "required LSP server '{id}' missing from lsp-registry.json"
            );
        }
        let gopls = find_registry_entry("gopls").expect("gopls entry");
        assert!(gopls.matches_file_path(Path::new("cmd/app/main.go")));
        assert!(!gopls.matches_file_path(Path::new("src/main.rs")));

        // Verify PHP server is MIT-licensed phpactor (no mislabeled proprietary server)
        let php = find_registry_entry("phpactor").expect("phpactor entry");
        assert_eq!(php.license, "MIT");
    }

    #[test]
    fn all_github_release_artifacts_have_valid_https_urls_formats_and_sha256_hex() {
        let entries = lsp_registry_entries().expect("parse embedded lsp-registry.json");
        let mut artifact_count = 0usize;
        for entry in entries {
            if entry.install_strategy == LspInstallStrategy::GithubRelease {
                assert!(
                    !entry.artifacts.is_empty(),
                    "githubRelease server '{}' must define at least one artifact",
                    entry.id
                );
            }
            for (platform, artifact) in &entry.artifacts {
                artifact_count += 1;
                assert!(
                    artifact.url.starts_with("https://"),
                    "{} ({platform}): URL must be https://, got {}",
                    entry.id,
                    artifact.url
                );
                let sha = artifact.sha256.as_str();
                assert_eq!(
                    sha.len(),
                    64,
                    "{} ({platform}): sha256 must be 64 hex chars, got {}",
                    entry.id,
                    sha.len()
                );
                assert!(
                    sha.chars()
                        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
                    "{} ({platform}): sha256 contains non-lowercase-hex char: {sha}",
                    entry.id
                );
                // Reject trivially synthetic repeating-character or repeating-byte patterns
                let first_byte = &sha[0..2];
                assert!(
                    !(sha.chars().all(|c| c == sha.chars().next().unwrap_or('0'))
                        || sha
                            .as_bytes()
                            .chunks(2)
                            .all(|chunk| chunk == first_byte.as_bytes())),
                    "{} ({platform}): sha256 appears synthetic: {sha}",
                    entry.id
                );
                // Reject obviously ascending fake nibble templates (e.g. matching 0..2 == 62..64)
                let distinct_chars: std::collections::BTreeSet<char> = sha.chars().collect();
                assert!(
                    distinct_chars.len() >= 10,
                    "{} ({platform}): sha256 has implausibly low entropy: {sha}",
                    entry.id
                );
                // Verify URL extension matches declared archiveKind
                match artifact.archive_kind {
                    LspArchiveKind::Zip => assert!(
                        artifact.url.ends_with(".zip"),
                        "{} ({platform}): zip archiveKind mismatch for URL {}",
                        entry.id,
                        artifact.url
                    ),
                    LspArchiveKind::TarGz => assert!(
                        artifact.url.ends_with(".tar.gz") || artifact.url.ends_with(".tgz"),
                        "{} ({platform}): tarGz archiveKind mismatch for URL {}",
                        entry.id,
                        artifact.url
                    ),
                    LspArchiveKind::TarXz => assert!(
                        artifact.url.ends_with(".tar.xz"),
                        "{} ({platform}): tarXz archiveKind mismatch for URL {}",
                        entry.id,
                        artifact.url
                    ),
                    LspArchiveKind::Binary => assert!(
                        !artifact.url.ends_with(".zip")
                            && !artifact.url.ends_with(".tar.gz")
                            && !artifact.url.ends_with(".tar.xz"),
                        "{} ({platform}): binary archiveKind must not point to compressed archive {}",
                        entry.id,
                        artifact.url
                    ),
                }
                assert!(
                    !artifact.entrypoint_rel_path.trim().is_empty()
                        && !artifact.entrypoint_rel_path.contains(".."),
                    "{} ({platform}): invalid entrypointRelPath {}",
                    entry.id,
                    artifact.entrypoint_rel_path
                );
            }
        }
        assert!(
            artifact_count >= 15,
            "expected >= 15 verified release artifacts across githubRelease servers, got {artifact_count}"
        );
    }

    #[test]
    fn detects_update_available_and_active_file_match_in_registry_statuses() {
        let servers_dir = TempDir::new().expect("servers dir");
        let ws = TempDir::new().expect("workspace");
        let fake_bin = servers_dir
            .path()
            .join("gopls")
            .join("0.15.0")
            .join("gopls");
        std::fs::create_dir_all(fake_bin.parent().expect("parent")).expect("mkdir");
        std::fs::write(&fake_bin, b"#!/bin/sh\n").expect("write bin");

        let mut lock = InstalledLspLockFile {
            schema_version: 1,
            servers: BTreeMap::new(),
        };
        lock.servers.insert(
            "gopls".to_owned(),
            InstalledLspServerLock {
                server_id: "gopls".to_owned(),
                version: "0.15.0".to_owned(),
                sha256: "a".repeat(64),
                installed_at_epoch_secs: 1,
                install_dir: fake_bin.parent().expect("parent").to_path_buf(),
                entrypoint: fake_bin,
            },
        );
        save_installed_servers_lock(servers_dir.path(), &lock).expect("save lock");

        let statuses = list_lsp_registry_statuses(
            servers_dir.path(),
            ws.path(),
            true,
            Some(Path::new("main.go")),
        )
        .expect("list statuses");
        let gopls = statuses
            .iter()
            .find(|s| s.id == "gopls")
            .expect("gopls status");
        assert!(gopls.installed);
        assert!(gopls.managed_by_ide);
        assert!(gopls.matches_active_file);
        assert!(
            gopls.update_available,
            "older lockfile version 0.15.0 should flag update_available"
        );
    }
}
