use super::builtin::builtin_extensions;
use super::validate::{is_valid_extension_id, is_validation_passing, validate_manifest};
use super::{
    hydrate_theme_tokens_from_files, load_extension_from_dir, load_manifest_from_dir,
    scan_extensions_root,
};
use crate::models::{
    ActiveContributions, DEFAULT_PROFILE_ID, EXTENSIONS_STATE_FILE_NAME, ExtensionRegistryState,
    ExtensionSource, InstalledExtension, ValidationSeverity,
};
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_json, read_json_optional};
use std::fs;
use std::path::Path;

const MAX_COPY_DEPTH: usize = 16;

/// Loads `extensions-state.json` from `config_dir`, returning defaults if missing.
pub fn load_registry_state(config_dir: &Path) -> DcResult<ExtensionRegistryState> {
    let path = config_dir.join(EXTENSIONS_STATE_FILE_NAME);
    match read_json_optional::<ExtensionRegistryState>(&path)? {
        Some(mut state) => {
            if state.active_profile_id.trim().is_empty() {
                state.active_profile_id = DEFAULT_PROFILE_ID.to_string();
            }
            normalize_state(&mut state);
            Ok(state)
        }
        None => Ok(ExtensionRegistryState::default()),
    }
}

/// Persists `extensions-state.json` atomically to `config_dir` via `dc_core::atomic_write_json`.
pub fn save_registry_state(
    config_dir: &Path,
    mut state: ExtensionRegistryState,
) -> DcResult<ExtensionRegistryState> {
    if state.active_profile_id.trim().is_empty() {
        state.active_profile_id = DEFAULT_PROFILE_ID.to_string();
    }
    normalize_state(&mut state);
    let path = config_dir.join(EXTENSIONS_STATE_FILE_NAME);
    atomic_write_json(&path, &state)?;
    Ok(state)
}

fn normalize_state(state: &mut ExtensionRegistryState) {
    for list in state.disabled_by_profile.values_mut() {
        list.sort();
        list.dedup();
    }
    state.disabled_by_profile.retain(|_, list| !list.is_empty());

    for list in state.enabled_by_profile.values_mut() {
        list.sort();
        list.dedup();
    }
    state.enabled_by_profile.retain(|_, list| !list.is_empty());

    state.local_dev_paths.sort();
    state.local_dev_paths.dedup();
}

/// Returns whether `extension_id` is enabled in `profile_id` (enabled by default unless disabled).
pub fn is_extension_enabled(
    state: &ExtensionRegistryState,
    profile_id: &str,
    extension_id: &str,
) -> bool {
    let profile = if profile_id.trim().is_empty() {
        DEFAULT_PROFILE_ID
    } else {
        profile_id
    };
    state
        .disabled_by_profile
        .get(profile)
        .is_none_or(|disabled| !disabled.iter().any(|id| id == extension_id))
}

/// Toggles enable/disable state for `extension_id` in `profile_id` and persists atomically.
pub fn set_extension_enabled(
    config_dir: &Path,
    profile_id: &str,
    extension_id: &str,
    enabled: bool,
) -> DcResult<ExtensionRegistryState> {
    let clean_ext_id = extension_id.trim();
    if clean_ext_id.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Extension id must not be empty",
        ));
    }
    let profile = if profile_id.trim().is_empty() {
        DEFAULT_PROFILE_ID.to_string()
    } else {
        profile_id.trim().to_string()
    };

    let mut state = load_registry_state(config_dir)?;
    if enabled {
        if let Some(disabled) = state.disabled_by_profile.get_mut(&profile) {
            disabled.retain(|id| id != clean_ext_id);
        }
        let enabled_list = state.enabled_by_profile.entry(profile).or_default();
        if !enabled_list.iter().any(|id| id == clean_ext_id) {
            enabled_list.push(clean_ext_id.to_string());
        }
    } else {
        if let Some(enabled_list) = state.enabled_by_profile.get_mut(&profile) {
            enabled_list.retain(|id| id != clean_ext_id);
        }
        let disabled = state.disabled_by_profile.entry(profile).or_default();
        if !disabled.iter().any(|id| id == clean_ext_id) {
            disabled.push(clean_ext_id.to_string());
        }
    }

    save_registry_state(config_dir, state)
}

/// Installs an extension from a local folder into `global_extensions_dir` after validating its
/// `dc-extension.json` manifest (rejecting error-level issues and built-in ID collisions).
pub fn install_extension_from_dir(
    source_dir: &Path,
    global_extensions_dir: &Path,
) -> DcResult<InstalledExtension> {
    if !source_dir.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Extension source folder does not exist or is not a directory",
            source_dir,
        ));
    }

    let mut manifest = load_manifest_from_dir(source_dir)?;
    hydrate_theme_tokens_from_files(source_dir, &mut manifest);
    let issues = validate_manifest(&manifest);
    if !is_validation_passing(&issues) {
        let error_summary = issues
            .iter()
            .filter(|i| i.severity == ValidationSeverity::Error)
            .map(|i| format!("{}: {}", i.code, i.message))
            .collect::<Vec<_>>()
            .join("; ");
        return Err(DcError::with_path(
            DcErrorCode::InvalidInput,
            format!("Extension manifest validation failed: {error_summary}"),
            source_dir,
        ));
    }

    let is_builtin = builtin_extensions()
        .iter()
        .any(|ext| ext.manifest.id == manifest.id);
    if is_builtin {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            format!("Cannot overwrite built-in extension '{}'", manifest.id),
            source_dir,
        ));
    }

    fs::create_dir_all(global_extensions_dir)
        .map_err(|err| DcError::from_io(err, global_extensions_dir))?;

    let target_dir = global_extensions_dir.join(&manifest.id);
    if target_dir.exists() {
        fs::remove_dir_all(&target_dir).map_err(|err| DcError::from_io(err, &target_dir))?;
    }
    copy_dir_safely(source_dir, &target_dir, 0)?;

    Ok(load_extension_from_dir(
        &target_dir,
        ExtensionSource::Global,
        true,
    ))
}

fn copy_dir_safely(src: &Path, dst: &Path, depth: usize) -> DcResult<()> {
    if depth > MAX_COPY_DEPTH {
        return Err(DcError::with_path(
            DcErrorCode::InvalidInput,
            "Extension directory nesting exceeds maximum allowed depth",
            src,
        ));
    }
    fs::create_dir_all(dst).map_err(|err| DcError::from_io(err, dst))?;
    let iter = fs::read_dir(src).map_err(|err| DcError::from_io(err, src))?;
    for entry_res in iter {
        let entry = entry_res.map_err(|err| DcError::from_io(err, src))?;
        let src_path = entry.path();
        let meta =
            fs::symlink_metadata(&src_path).map_err(|err| DcError::from_io(err, &src_path))?;
        if meta.file_type().is_symlink() {
            continue;
        }
        let dst_path = dst.join(entry.file_name());
        if meta.is_dir() {
            copy_dir_safely(&src_path, &dst_path, depth + 1)?;
        } else if meta.is_file() {
            fs::copy(&src_path, &dst_path).map_err(|err| DcError::from_io(err, &dst_path))?;
        }
    }
    Ok(())
}

/// Uninstalls an extension by ID from `global_extensions_dir` and cleans persisted state entries.
/// Built-in extensions cannot be uninstalled and return `DcErrorCode::PermissionDenied`.
pub fn uninstall_extension(
    extension_id: &str,
    global_extensions_dir: &Path,
    config_dir: &Path,
) -> DcResult<bool> {
    if !is_valid_extension_id(extension_id) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid extension id '{extension_id}'"),
        ));
    }

    if builtin_extensions()
        .iter()
        .any(|ext| ext.manifest.id == extension_id)
    {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "Built-in extension '{extension_id}' cannot be uninstalled; disable it instead"
            ),
        ));
    }

    let mut removed = false;
    let direct_path = global_extensions_dir.join(extension_id);
    if direct_path.is_dir() {
        fs::remove_dir_all(&direct_path).map_err(|err| DcError::from_io(err, &direct_path))?;
        removed = true;
    } else if global_extensions_dir.is_dir() {
        for candidate in scan_extensions_root(global_extensions_dir)? {
            if let Ok(manifest) = load_manifest_from_dir(&candidate)
                && manifest.id == extension_id
            {
                fs::remove_dir_all(&candidate).map_err(|err| DcError::from_io(err, &candidate))?;
                removed = true;
                break;
            }
        }
    }

    let state_path = config_dir.join(EXTENSIONS_STATE_FILE_NAME);
    if state_path.exists() {
        let mut state = load_registry_state(config_dir)?;
        for list in state.disabled_by_profile.values_mut() {
            list.retain(|id| id != extension_id);
        }
        for list in state.enabled_by_profile.values_mut() {
            list.retain(|id| id != extension_id);
        }
        save_registry_state(config_dir, state)?;
    }

    Ok(removed)
}

/// Aggregates all contributions from valid and currently enabled extensions.
pub fn collect_active_contributions(
    extensions: &[InstalledExtension],
    profile_id: &str,
) -> ActiveContributions {
    let mut active = ActiveContributions {
        profile_id: if profile_id.trim().is_empty() {
            DEFAULT_PROFILE_ID.to_string()
        } else {
            profile_id.to_string()
        },
        ..ActiveContributions::default()
    };

    for ext in extensions {
        if !ext.valid || !ext.enabled {
            continue;
        }
        push_extension_contributions(&mut active, ext);
    }

    active
}

/// Aggregates contributions for a specific `profile_id` using `state` without reloading from disk.
pub fn collect_active_contributions_for_profile(
    extensions: &[InstalledExtension],
    state: &ExtensionRegistryState,
    profile_id: &str,
) -> ActiveContributions {
    let effective = if profile_id.trim().is_empty() {
        DEFAULT_PROFILE_ID
    } else {
        profile_id
    };
    let mut active = ActiveContributions {
        profile_id: effective.to_string(),
        ..ActiveContributions::default()
    };

    for ext in extensions {
        if !ext.valid || !is_extension_enabled(state, effective, &ext.manifest.id) {
            continue;
        }
        push_extension_contributions(&mut active, ext);
    }

    active
}

fn push_extension_contributions(active: &mut ActiveContributions, ext: &InstalledExtension) {
    active.active_extension_ids.push(ext.manifest.id.clone());
    let c = &ext.manifest.contributes;
    active.themes.extend(c.themes.iter().cloned());
    active.icon_themes.extend(c.icon_themes.iter().cloned());
    active.keymaps.extend(c.keymaps.iter().cloned());
    active.snippets.extend(c.snippets.iter().cloned());
    active
        .live_templates
        .extend(c.live_templates.iter().cloned());
    active.languages.extend(c.languages.iter().cloned());
    active
        .language_servers
        .extend(c.language_servers.iter().cloned());
    active.mcp_servers.extend(c.mcp_servers.iter().cloned());
    active.commands.extend(c.commands.iter().cloned());
    active.panels.extend(c.panels.iter().cloned());
}
