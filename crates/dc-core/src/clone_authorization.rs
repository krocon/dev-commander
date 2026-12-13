//! Clone destination grants (Prompt 034).
//!
//! `git clone` may only write below a parent folder the user released for that purpose. A parent
//! is released when it is inside a trusted local workspace, when it was picked in this app
//! session through the dedicated native clone-folder dialog (session grant, kept in Rust only),
//! or when the user allowed it in a native confirmation dialog (persisted grant in
//! `clone-destinations.json` next to `workspace-trust.json`). A grant is not Workspace Trust: it
//! only allows cloning into a new or empty subfolder.

use std::path::Path;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::{atomic_write_json, read_json_optional};
use crate::remote_trust::{is_remote_trust_uri, trust_path_is_same_or_descendant};
use crate::security::{is_path_trusted, load_workspace_trust, normalize_trust_path};

/// File in the app config directory holding the persisted clone destination grants.
pub const CLONE_DESTINATIONS_FILE_NAME: &str = "clone-destinations.json";

/// Persisted clone destination grants.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CloneDestinationGrants {
    /// Normalized folders (same normalization as the Workspace Trust store).
    pub authorized_parents: Vec<String>,
}

/// Normalizes a local folder for a clone grant (symlinks resolved, `..` reduced, no remote URIs).
pub fn normalize_clone_grant_path(path: &Path) -> DcResult<String> {
    if path.to_str().is_some_and(is_remote_trust_uri) {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "A remote workspace path cannot be a local clone destination",
            path,
        ));
    }
    if !path.is_absolute() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Clone destination folders must be absolute paths",
            path,
        ));
    }
    if is_too_broad_for_clone_grant(path) {
        return Err(DcError::localized(
            DcErrorCode::InvalidPath,
            "errors.clone.grant.tooBroad",
            std::collections::BTreeMap::new(),
            "A filesystem or drive root cannot be released for cloning; choose a subfolder.",
        ));
    }
    normalize_trust_path(path)
}

/// Loads the persisted grants (empty when the file does not exist).
pub fn load_clone_destination_grants(config_dir: &Path) -> DcResult<CloneDestinationGrants> {
    let path = config_dir.join(CLONE_DESTINATIONS_FILE_NAME);
    Ok(read_json_optional::<CloneDestinationGrants>(&path)?.unwrap_or_default())
}

fn save_clone_destination_grants(
    config_dir: &Path,
    grants: &CloneDestinationGrants,
) -> DcResult<()> {
    atomic_write_json(&config_dir.join(CLONE_DESTINATIONS_FILE_NAME), grants)
}

/// Lists the persisted grants (for the Security Center).
pub fn list_clone_parents(config_dir: &Path) -> DcResult<Vec<String>> {
    Ok(load_clone_destination_grants(config_dir)?.authorized_parents)
}

/// Persists a grant for `parent` (call only after a native confirmation outside the WebView).
pub fn authorize_clone_parent(config_dir: &Path, parent: &Path) -> DcResult<Vec<String>> {
    let key = normalize_clone_grant_path(parent)?;
    let mut grants = load_clone_destination_grants(config_dir)?;
    if !grants.authorized_parents.contains(&key) {
        grants.authorized_parents.push(key);
        grants.authorized_parents.sort();
    }
    save_clone_destination_grants(config_dir, &grants)?;
    Ok(grants.authorized_parents)
}

/// Removes the grant for `parent` (as listed or as a path that normalizes to it).
pub fn revoke_clone_parent(config_dir: &Path, parent: &Path) -> DcResult<Vec<String>> {
    let raw = parent.to_string_lossy().into_owned();
    let key = normalize_clone_grant_path(parent).unwrap_or_else(|_| raw.clone());
    let mut grants = load_clone_destination_grants(config_dir)?;
    grants.authorized_parents.retain(|p| p != &key && p != &raw);
    save_clone_destination_grants(config_dir, &grants)?;
    Ok(grants.authorized_parents)
}

/// Whether `parent` may receive a new clone: trusted local workspace, session grant or persisted
/// grant (the folder itself or one of its ancestors). Fails closed on any error.
pub fn is_clone_parent_authorized(
    config_dir: &Path,
    session_grants: &[String],
    parent: &Path,
) -> bool {
    let Ok(key) = normalize_clone_grant_path(parent) else {
        return false;
    };
    // A hidden folder below the released folder (`~/.config`, `~/.ssh`, ...) is never a clone
    // target: a repository there can become configuration that runs code. A folder the user
    // released explicitly (even a hidden one) counts as its own root.
    authorized_clone_roots(config_dir, session_grants, &key)
        .iter()
        .any(|root| !has_hidden_segment_below(&key, root))
}

/// The released folders (normalized) that cover `key`: the most specific trusted local workspace
/// (`""` when everything is trusted), session grants and persisted grants.
fn authorized_clone_roots(config_dir: &Path, session_grants: &[String], key: &str) -> Vec<String> {
    let covering = |root: &String| trust_path_is_same_or_descendant(key, root);
    let mut roots: Vec<String> = Vec::new();
    if let Ok(trust) = load_workspace_trust(config_dir)
        && is_path_trusted(&trust, Path::new(key))
    {
        match trust
            .trusted_folders
            .iter()
            .filter(|r| covering(r))
            .max_by_key(|r| r.len())
        {
            Some(root) => roots.push(root.clone()),
            None => roots.push(String::new()),
        }
    }
    roots.extend(session_grants.iter().filter(|r| covering(r)).cloned());
    if let Ok(grants) = load_clone_destination_grants(config_dir) {
        roots.extend(
            grants
                .authorized_parents
                .into_iter()
                .filter(|r| covering(r)),
        );
    }
    roots
}

/// Whether a segment of `key` below `root` starts with `.`.
fn has_hidden_segment_below(key: &str, root: &str) -> bool {
    let key = key.replace('\\', "/");
    let root = root.replace('\\', "/");
    let rest = if root.is_empty() {
        key.as_str()
    } else {
        key.get(root.trim_end_matches('/').len()..).unwrap_or("")
    };
    rest.split('/').any(|segment| segment.starts_with('.'))
}

/// A filesystem or drive root (`/`, `C:\\`, `\\\\server\\share`) is never released for cloning.
pub fn is_too_broad_for_clone_grant(folder: &Path) -> bool {
    folder.parent().is_none()
}

/// Folders picked in this app session through the dedicated native clone-folder dialog.
#[derive(Debug, Default)]
pub struct CloneSessionGrants {
    folders: Mutex<Vec<String>>,
}

impl CloneSessionGrants {
    /// Empty grant list (usable in a `static`).
    pub const fn new() -> Self {
        Self {
            folders: Mutex::new(Vec::new()),
        }
    }

    /// Records a folder the user picked natively; returns its normalized form.
    pub fn grant(&self, folder: &Path) -> DcResult<String> {
        let key = normalize_clone_grant_path(folder)?;
        let mut folders = self
            .folders
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !folders.contains(&key) {
            folders.push(key.clone());
        }
        Ok(key)
    }

    /// Current session grants.
    pub fn snapshot(&self) -> Vec<String> {
        self.folders
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn canon(path: &Path) -> std::path::PathBuf {
        crate::canonicalize(path).expect("canonicalize")
    }

    #[test]
    fn grants_cover_the_folder_and_its_subfolders_and_persist() {
        let cfg = TempDir::new().expect("cfg");
        let base = TempDir::new().expect("base");
        let parent = canon(base.path());
        assert!(!is_clone_parent_authorized(cfg.path(), &[], &parent));

        let listed = authorize_clone_parent(cfg.path(), &parent).expect("authorize");
        assert_eq!(listed.len(), 1);
        assert!(is_clone_parent_authorized(cfg.path(), &[], &parent));
        assert!(is_clone_parent_authorized(
            cfg.path(),
            &[],
            &parent.join("sub")
        ));
        assert!(is_clone_parent_authorized(
            cfg.path(),
            &[],
            &parent.join("missing").join("deeper")
        ));
        // A sibling with the same prefix is not covered.
        let sibling = Path::new(&format!("{}-other", parent.display())).to_path_buf();
        assert!(!is_clone_parent_authorized(cfg.path(), &[], &sibling));

        // Reload from disk.
        assert_eq!(
            load_clone_destination_grants(cfg.path())
                .expect("load")
                .authorized_parents,
            listed
        );
        // Idempotent.
        assert_eq!(
            authorize_clone_parent(cfg.path(), &parent)
                .expect("again")
                .len(),
            1
        );

        let after = revoke_clone_parent(cfg.path(), Path::new(&listed[0])).expect("revoke");
        assert!(after.is_empty());
        assert!(!is_clone_parent_authorized(cfg.path(), &[], &parent));
    }

    #[test]
    fn session_grants_and_trusted_local_workspaces_authorize_remote_trust_never_does() {
        let cfg = TempDir::new().expect("cfg");
        let a = TempDir::new().expect("a");
        let b = TempDir::new().expect("b");
        let session = CloneSessionGrants::default();
        let key = session.grant(a.path()).expect("grant");
        assert_eq!(session.snapshot(), vec![key]);
        assert!(is_clone_parent_authorized(
            cfg.path(),
            &session.snapshot(),
            &canon(a.path()).join("x")
        ));
        assert!(!is_clone_parent_authorized(
            cfg.path(),
            &session.snapshot(),
            &canon(b.path())
        ));

        crate::trust_folder(cfg.path(), b.path()).expect("trust");
        assert!(is_clone_parent_authorized(
            cfg.path(),
            &[],
            &canon(b.path())
        ));

        // A trusted remote workspace never authorizes a local folder.
        let mut trust = load_workspace_trust(cfg.path()).expect("trust");
        trust.trusted_folders = vec!["remote://host/".to_string()];
        crate::save_workspace_trust(cfg.path(), &trust).expect("save");
        assert!(!is_clone_parent_authorized(
            cfg.path(),
            &[],
            &canon(b.path())
        ));
        assert!(session.grant(Path::new("remote://host/x")).is_err());
        assert!(normalize_clone_grant_path(Path::new("relative/dir")).is_err());
    }

    #[test]
    fn dotdot_and_symlink_escapes_are_resolved_before_the_check() {
        let cfg = TempDir::new().expect("cfg");
        let root = TempDir::new().expect("root");
        let granted = canon(root.path()).join("granted");
        let outside = canon(root.path()).join("outside");
        std::fs::create_dir_all(&granted).expect("granted");
        std::fs::create_dir_all(&outside).expect("outside");
        authorize_clone_parent(cfg.path(), &granted).expect("authorize");

        // `granted/../outside` is `outside`, which is not granted.
        assert!(!is_clone_parent_authorized(
            cfg.path(),
            &[],
            &granted.join("..").join("outside")
        ));

        #[cfg(unix)]
        {
            let link = granted.join("link");
            std::os::unix::fs::symlink(&outside, &link).expect("symlink");
            assert!(!is_clone_parent_authorized(cfg.path(), &[], &link));
            assert!(!is_clone_parent_authorized(
                cfg.path(),
                &[],
                &link.join("repo")
            ));
        }
    }

    #[test]
    fn hidden_folders_below_a_released_folder_and_root_grants_are_refused() {
        let cfg = TempDir::new().expect("cfg");
        let home = TempDir::new().expect("home");
        let home = canon(home.path());
        std::fs::create_dir_all(home.join(".config").join("git")).expect("config");
        std::fs::create_dir_all(home.join("src")).expect("src");
        authorize_clone_parent(cfg.path(), &home).expect("authorize home");
        assert!(is_clone_parent_authorized(
            cfg.path(),
            &[],
            &home.join("src")
        ));
        assert!(!is_clone_parent_authorized(
            cfg.path(),
            &[],
            &home.join(".config")
        ));
        assert!(!is_clone_parent_authorized(
            cfg.path(),
            &[],
            &home.join(".config").join("git")
        ));
        // A hidden folder the user released explicitly is fine; hidden folders below it are not.
        let session = CloneSessionGrants::new();
        session.grant(&home.join(".config")).expect("explicit");
        assert!(is_clone_parent_authorized(
            cfg.path(),
            &session.snapshot(),
            &home.join(".config")
        ));
        // Below the explicitly released hidden folder, a plain subfolder is fine again.
        assert!(is_clone_parent_authorized(
            cfg.path(),
            &session.snapshot(),
            &home.join(".config").join("git")
        ));

        // Trusted workspace with a hidden folder below it.
        let ws = TempDir::new().expect("ws");
        std::fs::create_dir_all(ws.path().join(".vscode")).expect("vscode");
        crate::trust_folder(cfg.path(), ws.path()).expect("trust");
        assert!(is_clone_parent_authorized(
            cfg.path(),
            &[],
            &canon(ws.path())
        ));
        assert!(!is_clone_parent_authorized(
            cfg.path(),
            &[],
            &canon(ws.path()).join(".vscode")
        ));

        let root = if cfg!(windows) {
            Path::new("C:\\")
        } else {
            Path::new("/")
        };
        assert!(is_too_broad_for_clone_grant(root));
        let err = authorize_clone_parent(cfg.path(), root).expect_err("root refused");
        assert_eq!(
            err.message_key.as_deref(),
            Some("errors.clone.grant.tooBroad")
        );
        assert!(CloneSessionGrants::new().grant(root).is_err());
        assert!(!is_clone_parent_authorized(cfg.path(), &[], root));
    }
}
