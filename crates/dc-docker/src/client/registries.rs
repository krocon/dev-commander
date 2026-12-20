use crate::models::RegistryConfig;
use dc_core::{
    DcError, DcErrorCode, DcResult, atomic_write_json, default_config_dir, read_json_optional,
};
use std::path::{Path, PathBuf};

/// Filename used to persist configured container registries under the Dev Commander config dir.
pub const REGISTRIES_FILE_NAME: &str = "registries.json";

/// Returns the default path to `registries.json` inside Dev Commander's config directory.
pub fn default_registries_path() -> PathBuf {
    default_config_dir().join(REGISTRIES_FILE_NAME)
}

/// Loads configured container registries from `path`, returning an empty list if not yet created.
pub fn load_registries(path: &Path) -> DcResult<Vec<RegistryConfig>> {
    let loaded: Option<Vec<RegistryConfig>> = read_json_optional(path)?;
    Ok(loaded.unwrap_or_default())
}

/// Atomically persists configured container registries to `path` via `dc_core::atomic_write_json`.
pub fn save_registries(path: &Path, registries: &[RegistryConfig]) -> DcResult<()> {
    for reg in registries {
        validate_registry_config(reg)?;
    }
    atomic_write_json(path, &registries)
}

/// Inserts or updates a registry entry in `path` and returns the updated list.
pub fn upsert_registry(path: &Path, registry: RegistryConfig) -> DcResult<Vec<RegistryConfig>> {
    validate_registry_config(&registry)?;
    let mut list = load_registries(path)?;
    if let Some(existing) = list.iter_mut().find(|r| r.id == registry.id) {
        *existing = registry;
    } else {
        list.push(registry);
    }
    save_registries(path, &list)?;
    Ok(list)
}

/// Removes a registry by ID from `path` and returns the remaining list.
pub fn remove_registry(path: &Path, registry_id: &str) -> DcResult<Vec<RegistryConfig>> {
    let mut list = load_registries(path)?;
    list.retain(|r| r.id != registry_id);
    save_registries(path, &list)?;
    Ok(list)
}

fn validate_registry_config(reg: &RegistryConfig) -> DcResult<()> {
    if reg.id.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Registry id must not be empty",
        ));
    }
    if reg.name.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Registry name must not be empty",
        ));
    }
    if reg.url.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Registry URL must not be empty",
        ));
    }
    Ok(())
}
