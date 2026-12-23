use super::store::trust_store_dir;
use crate::commands::BackendState;
use dc_core::DcResult;
use std::path::{Path, PathBuf};

/// Single authoritative Workspace Trust guard for every dangerous IDE command.
pub(crate) fn require_trusted_workspace(target: &Path) -> DcResult<()> {
    let dir = trust_store_dir();
    dc_core::require_trusted_workspace_in(&dir, target)
}

/// Enforces Workspace Trust on active local workspace and caller-supplied `explicit_root` (fail-closed).
///
/// Never allows an active trusted `remote://` workspace to bypass trust for a local path.
pub(crate) fn require_trusted_workspace_or_active(
    explicit_root: Option<&str>,
    state: &BackendState,
) -> DcResult<()> {
    let active = state.active_workspace_root();
    let explicit = explicit_root
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);

    if let Some(active_root) = active.as_ref() {
        require_trusted_workspace(active_root)?;
    }
    if let Some(explicit_path) = explicit.as_ref() {
        require_trusted_workspace(explicit_path)?;
    }
    if active.is_none() && explicit.is_none() {
        return require_trusted_workspace(Path::new(""));
    }
    Ok(())
}

/// Read-only helper used by discovery/status commands that degrade gracefully in Restricted Mode.
pub(crate) fn is_workspace_trusted(target: &Path) -> bool {
    require_trusted_workspace(target).is_ok()
}
