use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::{atomic_write_json, read_json_optional};
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

pub const WORKSPACE_TRUST_FILE_NAME: &str = "workspace-trust.json";

/// Effective trust decision for a workspace directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum TrustDecision {
    Trusted,
    Restricted,
}

/// Persisted list of trusted and explicitly restricted workspace folders.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkspaceTrustState {
    pub trusted_folders: Vec<String>,
    pub restricted_folders: Vec<String>,
    pub trust_all: bool,
}

/// Security-sensitive workspace capabilities gated by Workspace Trust (Restricted Mode).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum TrustCapability {
    RunWorkspaceTasks,
    SpawnWorkspaceLsp,
    LoadWorkspaceExtensions,
    RunGitHooks,
    RunHttpScripts,
    RunMcpServers,
    RunAiShellCommands,
    RunDevContainerPostCreate,
}

/// Loads `WorkspaceTrustState` from `config_dir/workspace-trust.json`, defaulting to empty (restricted).
pub fn load_workspace_trust(config_dir: &Path) -> DcResult<WorkspaceTrustState> {
    let path = config_dir.join(WORKSPACE_TRUST_FILE_NAME);
    Ok(read_json_optional::<WorkspaceTrustState>(&path)?.unwrap_or_default())
}

/// Persists `WorkspaceTrustState` atomically to `config_dir/workspace-trust.json`.
pub fn save_workspace_trust(config_dir: &Path, state: &WorkspaceTrustState) -> DcResult<()> {
    let path = config_dir.join(WORKSPACE_TRUST_FILE_NAME);
    atomic_write_json(&path, state)
}

/// Marks `folder` (and its descendants via parent inheritance) as trusted and persists the state.
pub fn trust_folder(config_dir: &Path, folder: &Path) -> DcResult<WorkspaceTrustState> {
    let key = normalize_trust_path(folder)?;
    let mut state = load_workspace_trust(config_dir)?;
    state.restricted_folders.retain(|p| p != &key);
    if !state.trusted_folders.contains(&key) {
        state.trusted_folders.push(key);
        state.trusted_folders.sort();
    }
    save_workspace_trust(config_dir, &state)?;
    Ok(state)
}

/// Revokes trust from `folder` and records it as restricted (overriding any trusted parent folder).
pub fn revoke_trust(config_dir: &Path, folder: &Path) -> DcResult<WorkspaceTrustState> {
    let key = normalize_trust_path(folder)?;
    let mut state = load_workspace_trust(config_dir)?;
    state.trusted_folders.retain(|p| p != &key);
    if !state.restricted_folders.contains(&key) {
        state.restricted_folders.push(key);
        state.restricted_folders.sort();
    }
    save_workspace_trust(config_dir, &state)?;
    Ok(state)
}

/// Returns whether `target` is trusted according to `state`, supporting parent folder inheritance
/// and more-specific explicit restrictions.
pub fn is_path_trusted(state: &WorkspaceTrustState, target: &Path) -> bool {
    let Ok(normalized) = normalize_trust_path(target) else {
        return false;
    };

    let best_trusted = state
        .trusted_folders
        .iter()
        .filter(|root| path_is_same_or_descendant(&normalized, root))
        .map(|root| root.len())
        .max();

    let best_restricted = state
        .restricted_folders
        .iter()
        .filter(|root| path_is_same_or_descendant(&normalized, root))
        .map(|root| root.len())
        .max();

    match (best_trusted, best_restricted) {
        (Some(t_len), Some(r_len)) => t_len > r_len,
        (Some(_), None) => true,
        (None, Some(_)) => false,
        (None, None) => state.trust_all,
    }
}

/// Whether the user has already made a trust decision that covers a workspace folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum TrustPromptState {
    /// The folder (or a parent) is trusted.
    Trusted,
    /// The folder (or a parent) was explicitly kept in Restricted Mode.
    Restricted,
    /// Nobody decided yet: the folder is restricted by default and the UI should ask.
    Undecided,
}

/// Distinguishes an explicit "stay restricted" decision from a folder nobody decided on,
/// so the IDE can ask exactly once when an unknown folder is opened.
pub fn workspace_trust_prompt_state(
    state: &WorkspaceTrustState,
    target: &Path,
) -> TrustPromptState {
    if is_path_trusted(state, target) {
        return TrustPromptState::Trusted;
    }
    let Ok(normalized) = normalize_trust_path(target) else {
        return TrustPromptState::Undecided;
    };
    let explicitly_restricted = state
        .restricted_folders
        .iter()
        .any(|root| path_is_same_or_descendant(&normalized, root));
    if explicitly_restricted {
        TrustPromptState::Restricted
    } else {
        TrustPromptState::Undecided
    }
}

/// Evaluates the effective `TrustDecision` for `target`.
pub fn workspace_trust_decision(state: &WorkspaceTrustState, target: &Path) -> TrustDecision {
    if is_path_trusted(state, target) {
        TrustDecision::Trusted
    } else {
        TrustDecision::Restricted
    }
}

/// Enforces the Restricted Mode security boundary for all `TrustCapability` operations.
pub const fn is_capability_allowed(decision: TrustDecision, capability: TrustCapability) -> bool {
    match (decision, capability) {
        (
            TrustDecision::Trusted,
            TrustCapability::RunWorkspaceTasks
            | TrustCapability::SpawnWorkspaceLsp
            | TrustCapability::LoadWorkspaceExtensions
            | TrustCapability::RunGitHooks
            | TrustCapability::RunHttpScripts
            | TrustCapability::RunMcpServers
            | TrustCapability::RunAiShellCommands
            | TrustCapability::RunDevContainerPostCreate,
        ) => true,
        (TrustDecision::Restricted, _) => false,
    }
}

/// Returns the authoritative OS application configuration directory where the Workspace Trust
/// store (`workspace-trust.json`) is persisted. Callers from untrusted boundaries (such as
/// WebView IPC) must never override this directory.
pub fn app_trust_config_dir() -> std::path::PathBuf {
    crate::fs::default_config_dir()
}

/// Returns a clean canonical display representation of `path` for native confirmation dialogs.
pub fn canonical_display_path(path: &Path) -> String {
    normalize_trust_path(path).unwrap_or_else(|_| path.to_string_lossy().into_owned())
}

/// Enforces that `target` is inside a trusted workspace according to the trust store at
/// `config_dir`. Returns `DcErrorCode::PermissionDenied` if `target` is empty or restricted.
pub fn require_trusted_workspace_in(config_dir: &Path, target: &Path) -> DcResult<()> {
    if target.as_os_str().is_empty() {
        return Err(DcError::localized(
            DcErrorCode::PermissionDenied,
            "errors.noTrustedWorkspace",
            std::collections::BTreeMap::new(),
            "No trusted workspace is active. Open and trust a workspace folder in Security Center before modifying files or running commands.",
        ));
    }
    let state = load_workspace_trust(config_dir)?;
    if is_path_trusted(&state, target) {
        return Ok(());
    }
    let mut params = std::collections::BTreeMap::new();
    params.insert("path".to_string(), target.to_string_lossy().into_owned());
    Err(DcError::localized(
        DcErrorCode::PermissionDenied,
        "errors.restrictedMode",
        params,
        "Workspace is in Restricted Mode. Trust this folder in Security Center before modifying files or running commands.",
    ))
}

/// Enforces that `target` is trusted according to the authoritative OS app configuration store.
pub fn require_trusted_workspace(target: &Path) -> DcResult<()> {
    require_trusted_workspace_in(&app_trust_config_dir(), target)
}

/// Convenience helper checking whether `capability` is allowed for `workspace_path`.
pub fn is_workspace_capability_allowed(
    state: &WorkspaceTrustState,
    workspace_path: &Path,
    capability: TrustCapability,
) -> bool {
    is_capability_allowed(workspace_trust_decision(state, workspace_path), capability)
}

const MAX_TRUST_SYMLINK_HOPS: u8 = 32;

pub(crate) fn normalize_trust_path(path: &Path) -> DcResult<String> {
    if let Some(raw) = path.to_str()
        && crate::remote_trust::is_remote_trust_uri(raw)
    {
        return crate::remote_trust::normalize_remote_trust_uri(raw);
    }
    let resolved = normalize_trust_path_depth(path, 0)?;
    Ok(normalize_trust_path_str(
        &resolved.to_string_lossy().replace('\\', "/"),
        cfg!(windows),
    ))
}

fn normalize_trust_path_depth(path: &Path, depth: u8) -> DcResult<PathBuf> {
    if depth > MAX_TRUST_SYMLINK_HOPS {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Workspace trust path exceeded maximum symlink resolution depth",
            path,
        ));
    }
    if path.as_os_str().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Workspace trust path must not be empty",
        ));
    }
    if path.to_string_lossy().contains('\0') {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Workspace trust path must not contain NUL bytes",
            path,
        ));
    }

    // Anchor relative paths against cwd before normalizing so relative `..` segments
    // resolve deterministically and can never produce an unnormalized traversal path.
    let anchored: PathBuf = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|err| DcError::from_io(err, path))?
            .join(path)
    };

    // Walk components left-to-right: inspect each segment with `symlink_metadata` so BOTH
    // live symlinks and dangling symlinks (whose target does not yet exist) are followed
    // recursively via `read_link`, reduce `.` and `..` lexically without ever leaving
    // unresolved `ParentDir` segments, and canonicalize existing directories.
    let mut resolved = PathBuf::new();
    for comp in anchored.components() {
        match comp {
            Component::Prefix(prefix) => {
                resolved.push(prefix.as_os_str());
            }
            Component::RootDir => {
                resolved.push(comp.as_os_str());
                if let Ok(canon) = crate::canonicalize(&resolved) {
                    resolved = canon;
                }
            }
            Component::CurDir => {}
            Component::Normal(seg) => {
                let parent = resolved.clone();
                resolved.push(seg);
                if let Ok(meta) = std::fs::symlink_metadata(&resolved) {
                    if meta.file_type().is_symlink() {
                        let target = std::fs::read_link(&resolved)
                            .map_err(|err| DcError::from_io(err, &resolved))?;
                        let next_path = if target.is_absolute() {
                            target
                        } else {
                            parent.join(target)
                        };
                        resolved = normalize_trust_path_depth(&next_path, depth + 1)?;
                    } else if let Ok(canon) = crate::canonicalize(&resolved) {
                        resolved = canon;
                    }
                }
            }
            Component::ParentDir => {
                // `PathBuf::pop()` removes only normal segments and is a safe no-op at root.
                resolved.pop();
                if let Ok(canon) = crate::canonicalize(&resolved) {
                    resolved = canon;
                }
            }
        }
    }

    if resolved
        .components()
        .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Workspace trust path contains unresolved traversal segments",
            path,
        ));
    }

    Ok(resolved)
}

pub use crate::remote_trust::normalize_trust_path_str;

fn path_is_same_or_descendant(candidate: &str, ancestor: &str) -> bool {
    crate::remote_trust::trust_path_is_same_or_descendant(candidate, ancestor)
}
