mod builtin;
mod state;
mod validate;

pub use builtin::{SAMPLE_LANGUAGE_PACK_ID, builtin_extensions};
pub use state::{
    collect_active_contributions, collect_active_contributions_for_profile,
    install_extension_from_dir, is_extension_enabled, load_registry_state, save_registry_state,
    set_extension_enabled, uninstall_extension,
};
pub use validate::{
    SemVer, is_valid_extension_id, is_validation_passing, parse_semver, validate_manifest,
    validate_manifest_with_engine, version_satisfies_requirement,
};

use crate::importer::{import_vscode_theme_json, normalize_hex_color};
use crate::models::{
    EXTENSION_MANIFEST_FILE_NAME, ExtensionEngines, ExtensionManifest, ExtensionRegistryState,
    ExtensionSource, ExtensionValidationIssue, InstalledExtension, ValidationSeverity,
};
use dc_core::{DcError, DcErrorCode, DcResult, read_text_preview};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use validate::is_safe_relative_path;

const MAX_README_BYTES: usize = 128 * 1024;

/// Parses `dc-extension.json` strictly from `dir`, returning a `DcError` on I/O or JSON errors.
pub fn load_manifest_from_dir(dir: &Path) -> DcResult<ExtensionManifest> {
    let manifest_path = dir.join(EXTENSION_MANIFEST_FILE_NAME);
    if !manifest_path.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            format!("Missing {EXTENSION_MANIFEST_FILE_NAME} in extension directory"),
            &manifest_path,
        ));
    }
    let raw =
        fs::read_to_string(&manifest_path).map_err(|err| DcError::from_io(err, &manifest_path))?;
    serde_json::from_str::<ExtensionManifest>(&raw).map_err(|err| {
        DcError::with_path(
            DcErrorCode::InvalidInput,
            format!("Invalid {EXTENSION_MANIFEST_FILE_NAME}: {err}"),
            &manifest_path,
        )
    })
}

pub(super) fn hydrate_theme_tokens_from_files(dir: &Path, manifest: &mut ExtensionManifest) {
    for theme in &mut manifest.contributes.themes {
        if !theme.tokens.is_empty() {
            continue;
        }
        let Some(ref rel_path) = theme.path else {
            continue;
        };
        if !is_safe_relative_path(rel_path) {
            continue;
        }
        let full_path = dir.join(rel_path);
        let Ok(raw) = fs::read_to_string(&full_path) else {
            continue;
        };
        if let Ok(parsed) = serde_json::from_str::<Value>(&raw)
            && let Some(tokens_obj) = parsed.get("tokens").and_then(Value::as_object)
        {
            for (k, v) in tokens_obj {
                if let Some(s) = v.as_str() {
                    let clean = normalize_hex_color(s).unwrap_or_else(|| s.trim().to_string());
                    theme.tokens.insert(k.clone(), clean);
                }
            }
            continue;
        }
        if let Ok(imported) = import_vscode_theme_json(&raw, Some(&theme.label)) {
            theme.tokens = imported.all_tokens;
        }
    }
}

fn load_optional_readme(dir: &Path, manifest: &ExtensionManifest) -> Option<String> {
    let candidate = match manifest.readme_path {
        Some(ref rel) if is_safe_relative_path(rel) => dir.join(rel),
        _ => dir.join("README.md"),
    };
    if !candidate.is_file() {
        return None;
    }
    read_text_preview(&candidate, Some(MAX_README_BYTES))
        .ok()
        .filter(|p| !p.is_binary)
        .map(|p| p.content)
}

/// Loads and validates a single extension directory, converting malformed manifests into
/// structured invalid `InstalledExtension` diagnostics instead of aborting discovery.
pub fn load_extension_from_dir(
    dir: &Path,
    source: ExtensionSource,
    enabled: bool,
) -> InstalledExtension {
    let dir_str = dir.to_string_lossy().into_owned();
    let folder_name = dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("unknown-extension")
        .to_string();

    match load_manifest_from_dir(dir) {
        Ok(mut manifest) => {
            hydrate_theme_tokens_from_files(dir, &mut manifest);
            let readme_markdown = load_optional_readme(dir, &manifest);
            let issues = validate_manifest(&manifest);
            let valid = is_validation_passing(&issues);
            InstalledExtension {
                manifest,
                source,
                enabled: enabled && valid,
                install_dir: Some(dir_str),
                readme_markdown,
                issues,
                valid,
            }
        }
        Err(err) => {
            let placeholder_id = format!("invalid.{folder_name}");
            let placeholder = ExtensionManifest {
                id: placeholder_id.clone(),
                name: folder_name,
                version: "0.0.0".to_string(),
                publisher: "unknown".to_string(),
                description: String::new(),
                license: String::new(),
                icon: None,
                readme_path: None,
                categories: Vec::new(),
                engines: ExtensionEngines {
                    dev_commander: "*".to_string(),
                },
                ..ExtensionManifest::default()
            };
            InstalledExtension {
                manifest: placeholder,
                source,
                enabled: false,
                install_dir: Some(dir_str),
                readme_markdown: None,
                issues: vec![ExtensionValidationIssue {
                    extension_id: placeholder_id,
                    severity: ValidationSeverity::Error,
                    code: "malformedManifest".to_string(),
                    message: err.message,
                    field: Some(EXTENSION_MANIFEST_FILE_NAME.to_string()),
                }],
                valid: false,
            }
        }
    }
}

pub(super) fn scan_extensions_root(root: &Path) -> DcResult<Vec<PathBuf>> {
    if !root.exists() {
        return Ok(Vec::new());
    }
    if !root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Extensions root path is not a directory",
            root,
        ));
    }
    let mut dirs = Vec::new();
    let iter = fs::read_dir(root).map_err(|err| DcError::from_io(err, root))?;
    for entry_res in iter {
        let entry = entry_res.map_err(|err| DcError::from_io(err, root))?;
        let path = entry.path();
        if path.is_dir() && path.join(EXTENSION_MANIFEST_FILE_NAME).exists() {
            dirs.push(path);
        }
    }
    dirs.sort();
    Ok(dirs)
}

/// Discovers, loads, and validates extensions across built-in, global, workspace, and local-dev
/// sources, detecting duplicate extension IDs and applying profile-aware enable/disable state.
pub fn discover_extensions(
    global_extensions_dir: Option<&Path>,
    workspace_extensions_dir: Option<&Path>,
    local_dev_dirs: &[PathBuf],
    state: &ExtensionRegistryState,
    profile_id: Option<&str>,
) -> DcResult<Vec<InstalledExtension>> {
    let effective_profile = profile_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&state.active_profile_id);

    let mut loaded: Vec<InstalledExtension> = Vec::new();

    for mut ext in builtin_extensions() {
        ext.enabled = ext.valid && is_extension_enabled(state, effective_profile, &ext.manifest.id);
        loaded.push(ext);
    }

    if let Some(global_dir) = global_extensions_dir {
        for ext_dir in scan_extensions_root(global_dir)? {
            let mut ext = load_extension_from_dir(&ext_dir, ExtensionSource::Global, true);
            ext.enabled =
                ext.valid && is_extension_enabled(state, effective_profile, &ext.manifest.id);
            loaded.push(ext);
        }
    }

    if let Some(workspace_dir) = workspace_extensions_dir {
        for ext_dir in scan_extensions_root(workspace_dir)? {
            let mut ext = load_extension_from_dir(&ext_dir, ExtensionSource::Workspace, true);
            ext.enabled =
                ext.valid && is_extension_enabled(state, effective_profile, &ext.manifest.id);
            loaded.push(ext);
        }
    }

    let mut dev_paths: Vec<PathBuf> = local_dev_dirs.to_vec();
    for persisted_path in &state.local_dev_paths {
        let candidate = PathBuf::from(persisted_path);
        if !dev_paths.contains(&candidate) {
            dev_paths.push(candidate);
        }
    }
    for dev_dir in dev_paths {
        if dev_dir.is_dir() {
            let mut ext = load_extension_from_dir(&dev_dir, ExtensionSource::LocalDev, true);
            ext.enabled =
                ext.valid && is_extension_enabled(state, effective_profile, &ext.manifest.id);
            loaded.push(ext);
        }
    }

    // Duplicate extension ID detection and cross-extension contribution collision warnings.
    let mut seen_ids: BTreeSet<String> = BTreeSet::new();
    let mut seen_theme_ids: BTreeMap<String, String> = BTreeMap::new();
    let mut seen_command_ids: BTreeMap<String, String> = BTreeMap::new();

    for ext in &mut loaded {
        let id = ext.manifest.id.clone();
        if !seen_ids.insert(id.clone()) {
            ext.issues.push(ExtensionValidationIssue {
                extension_id: id.clone(),
                severity: ValidationSeverity::Error,
                code: "duplicateExtensionId".to_string(),
                message: format!("Duplicate extension id '{id}' is already registered"),
                field: Some("id".to_string()),
            });
            ext.valid = false;
            ext.enabled = false;
            continue;
        }

        if ext.valid && ext.enabled {
            for theme in &ext.manifest.contributes.themes {
                if let Some(owner) = seen_theme_ids.get(&theme.id) {
                    ext.issues.push(ExtensionValidationIssue {
                        extension_id: id.clone(),
                        severity: ValidationSeverity::Warning,
                        code: "duplicateContributionId".to_string(),
                        message: format!(
                            "Theme id '{}' is already contributed by extension '{owner}'",
                            theme.id
                        ),
                        field: Some("contributes.themes".to_string()),
                    });
                } else {
                    seen_theme_ids.insert(theme.id.clone(), id.clone());
                }
            }
            for cmd in &ext.manifest.contributes.commands {
                if let Some(owner) = seen_command_ids.get(&cmd.id) {
                    ext.issues.push(ExtensionValidationIssue {
                        extension_id: id.clone(),
                        severity: ValidationSeverity::Warning,
                        code: "duplicateContributionId".to_string(),
                        message: format!(
                            "Command id '{}' is already contributed by extension '{owner}'",
                            cmd.id
                        ),
                        field: Some("contributes.commands".to_string()),
                    });
                } else {
                    seen_command_ids.insert(cmd.id.clone(), id.clone());
                }
            }
        }
    }

    Ok(loaded)
}
