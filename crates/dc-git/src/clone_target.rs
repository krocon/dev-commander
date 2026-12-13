//! Clone Repository (Prompt 034): target folders. Resolving and validating the destination,
//! the clone guard's release decision, folders to release, warnings and the default folder.
//! Split from `clone.rs` (1.000-line gate); re-exported there.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use dc_core::{DcError, DcErrorCode, DcResult};

use crate::clone::{
    CloneDestinationState, CloneTargetValidation, DEFAULT_CLONE_DIRECTORY_NAME,
    derive_repo_directory_name, directory_name_problem, validate_clone_url,
};

/// The current user's home directory (`HOME`, on Windows `USERPROFILE`).
pub fn user_home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    #[cfg(not(windows))]
    let home = std::env::var_os("HOME");
    home.filter(|h| !h.is_empty()).map(PathBuf::from)
}

/// Resolves `~` / `~/x` with `home`; everything else is returned unchanged.
pub fn expand_home(raw: &str, home: Option<&Path>) -> Option<PathBuf> {
    let raw = raw.trim();
    if raw == "~" {
        return home.map(Path::to_path_buf);
    }
    if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        return home.map(|h| h.join(rest));
    }
    Some(PathBuf::from(raw))
}

/// Why a raw destination could not be resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloneDestinationProblem {
    /// Syntactically invalid (i18n key).
    Invalid(&'static str),
    /// More than one folder level above the target is missing.
    ParentMissing,
}

/// A target whose parent folder is canonical (symlinks resolved).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedCloneTarget {
    /// `~` resolved, as typed (shown in the dialog).
    pub expanded: PathBuf,
    /// Canonical parent joined with the folder name.
    pub destination: PathBuf,
    /// Canonical parent (or canonical grandparent + name when the parent is missing).
    pub parent: PathBuf,
    /// The parent does not exist yet and will be created (exactly one level).
    pub parent_missing: bool,
}

/// Lexical checks shared by targets and folders to release: `~` resolved, absolute, no `.`/`..`.
pub fn expand_clone_path(raw: &str, home: Option<&Path>) -> Result<PathBuf, &'static str> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("errors.clone.destination.empty");
    }
    if raw.chars().any(char::is_control) {
        return Err("errors.clone.destination.characters");
    }
    if raw.starts_with('-') {
        return Err("errors.clone.destination.option");
    }
    let expanded = expand_home(raw, home).ok_or("errors.clone.destination.noHome")?;
    if !expanded.is_absolute() {
        return Err("errors.clone.destination.relative");
    }
    if expanded
        .components()
        .any(|c| matches!(c, Component::CurDir | Component::ParentDir))
    {
        return Err("errors.clone.destination.traversal");
    }
    Ok(expanded)
}

fn canonical_dir(path: &Path) -> Option<PathBuf> {
    if !path.is_dir() {
        return None;
    }
    dc_core::canonicalize(path).ok()
}

/// Resolves a typed target (Prompt 034 2.A.1). Probes only the parent and grandparent folders.
pub fn resolve_clone_destination(
    raw: &str,
    home: Option<&Path>,
) -> Result<ResolvedCloneTarget, CloneDestinationProblem> {
    let expanded = expand_clone_path(raw, home).map_err(CloneDestinationProblem::Invalid)?;
    let name = expanded
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(CloneDestinationProblem::Invalid(
            "errors.clone.destination.empty",
        ))?
        .to_string();
    if let Some(problem) = directory_name_problem(&name) {
        return Err(CloneDestinationProblem::Invalid(problem));
    }
    let parent_raw = expanded.parent().ok_or(CloneDestinationProblem::Invalid(
        "errors.clone.destination.root",
    ))?;
    if parent_raw.exists() && !parent_raw.is_dir() {
        return Err(CloneDestinationProblem::Invalid(
            "errors.clone.destination.parentIsFile",
        ));
    }
    if let Some(parent) = canonical_dir(parent_raw) {
        return Ok(ResolvedCloneTarget {
            destination: parent.join(&name),
            parent,
            expanded,
            parent_missing: false,
        });
    }
    let parent_name = parent_raw
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(CloneDestinationProblem::ParentMissing)?;
    if let Some(problem) = directory_name_problem(parent_name) {
        return Err(CloneDestinationProblem::Invalid(problem));
    }
    let grandparent = parent_raw
        .parent()
        .and_then(canonical_dir)
        .ok_or(CloneDestinationProblem::ParentMissing)?;
    let parent = grandparent.join(parent_name);
    Ok(ResolvedCloneTarget {
        destination: parent.join(&name),
        parent,
        expanded,
        parent_missing: true,
    })
}

/// The clone guard's decision (Prompt 034, review round 2): lexical checks first, then the
/// release check; for a folder that is not released the answer is the same whatever exists
/// there (`errors.clone.destinationNotAuthorized` with the parent as typed, never a resolved
/// path). Filesystem details (missing parent, a file as parent) are reported only inside a
/// released folder.
pub fn authorize_clone_target(
    raw: &str,
    home: Option<&Path>,
    is_authorized: impl Fn(&Path) -> bool,
) -> DcResult<ResolvedCloneTarget> {
    let invalid = |key: &str| {
        DcError::localized(
            DcErrorCode::InvalidPath,
            key,
            BTreeMap::new(),
            format!("Invalid clone destination: {raw}"),
        )
    };
    let expanded = expand_clone_path(raw, home).map_err(invalid)?;
    match expanded.file_name().and_then(|n| n.to_str()) {
        Some(name) => {
            if let Some(key) = directory_name_problem(name) {
                return Err(invalid(key));
            }
        }
        None => return Err(invalid("errors.clone.destination.root")),
    }
    let denied = || {
        let mut params = BTreeMap::new();
        params.insert(
            "path".to_string(),
            expanded
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
        );
        DcError::localized(
            DcErrorCode::PermissionDenied,
            "errors.clone.destinationNotAuthorized",
            params,
            "Cloning into this folder is not allowed yet. Pick the folder with the folder button or allow it when asked.",
        )
    };
    let anchor_authorized = || {
        expanded
            .ancestors()
            .skip(1)
            .find(|a| a.is_dir())
            .and_then(canonical_dir)
            .is_some_and(|a| is_authorized(&a))
    };
    match resolve_clone_destination(raw, home) {
        Ok(target) if is_authorized(&target.parent) => Ok(target),
        Ok(_) => Err(denied()),
        Err(problem) if anchor_authorized() => Err(match problem {
            CloneDestinationProblem::Invalid(key) => invalid(key),
            CloneDestinationProblem::ParentMissing => {
                invalid("errors.clone.destination.parentMissing")
            }
        }),
        Err(_) => Err(denied()),
    }
}

/// Resolves a folder to release for cloning (exists, or exactly its last level is missing).
pub fn resolve_clone_parent_for_grant(raw: &str, home: Option<&Path>) -> DcResult<PathBuf> {
    let invalid = |key: &'static str| {
        DcError::localized(
            DcErrorCode::InvalidPath,
            key,
            BTreeMap::new(),
            "The folder cannot be released for cloning",
        )
    };
    let expanded = expand_clone_path(raw, home).map_err(invalid)?;
    if let Some(dir) = canonical_dir(&expanded) {
        if dc_core::is_too_broad_for_clone_grant(&dir) {
            return Err(invalid("errors.clone.grant.tooBroad"));
        }
        return Ok(dir);
    }
    if expanded.exists() {
        return Err(invalid("errors.clone.grant.unavailable"));
    }
    let name = expanded
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| invalid("errors.clone.destination.empty"))?;
    if let Some(problem) = directory_name_problem(name) {
        return Err(invalid(problem));
    }
    let parent = expanded
        .parent()
        .and_then(canonical_dir)
        .ok_or_else(|| invalid("errors.clone.grant.unavailable"))?;
    Ok(parent.join(name))
}

#[cfg(unix)]
fn is_dir_writable(dir: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c_path) = std::ffi::CString::new(dir.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: `c_path` is a valid NUL-terminated C string that outlives the call.
    unsafe { libc::access(c_path.as_ptr(), libc::W_OK) == 0 }
}

#[cfg(not(unix))]
fn is_dir_writable(dir: &Path) -> bool {
    std::fs::metadata(dir)
        .map(|m| !m.permissions().readonly())
        .unwrap_or(false)
}

/// Probes the (authorized) target: free, empty, not empty, a symlink or file, parent writable.
pub fn inspect_clone_destination(target: &ResolvedCloneTarget) -> CloneDestinationState {
    match std::fs::symlink_metadata(&target.destination) {
        Ok(meta) if meta.file_type().is_symlink() => CloneDestinationState::Invalid,
        Ok(meta) if meta.is_dir() => match std::fs::read_dir(&target.destination) {
            Ok(mut entries) => match entries.next() {
                None => CloneDestinationState::ExistsEmpty,
                Some(_) => CloneDestinationState::ExistsNotEmpty,
            },
            Err(_) => CloneDestinationState::ExistsNotEmpty,
        },
        Ok(_) => CloneDestinationState::ExistsNotEmpty,
        Err(_) => {
            let writable_dir = if target.parent_missing {
                target.parent.parent().unwrap_or(&target.parent)
            } else {
                &target.parent
            };
            if is_dir_writable(writable_dir) {
                CloneDestinationState::Free
            } else {
                CloneDestinationState::ParentNotWritable
            }
        }
    }
}

/// Reads `versionControl.defaultCloneDirectory` from `ide_settings.json` (empty = unset).
pub fn configured_clone_directory(config_dir: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(config_dir.join("ide_settings.json")).ok()?;
    let doc: serde_json::Value = serde_json::from_str(&raw).ok()?;
    doc.get("versionControl")?
        .get("defaultCloneDirectory")?
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Warning for the native release dialog when `folder` is unusually broad or sensitive: the
/// home folder (every project folder below it would accept clones) or a hidden folder.
pub fn clone_grant_warning(folder: &Path, home: Option<&Path>) -> Option<&'static str> {
    if home.is_some_and(|h| same_folder(folder, h)) {
        return Some(
            "WARNING: This is your home folder. Every folder below it (hidden folders excepted) \
             would accept clones. Prefer a dedicated folder such as ~/DevCommanderProjects.",
        );
    }
    let contains_home = home.is_some_and(|h| {
        let h = dc_core::canonicalize(h).unwrap_or_else(|_| h.to_path_buf());
        let f = dc_core::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
        h.starts_with(&f) && h != f
    });
    if contains_home {
        return Some(
            "WARNING: This folder contains your home folder (and those of other users). Every \
             folder below it (hidden folders excepted) would accept clones. Prefer a dedicated \
             folder such as ~/DevCommanderProjects.",
        );
    }
    if folder
        .components()
        .any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
    {
        return Some(
            "WARNING: This is a hidden folder. Hidden folders usually hold configuration of other \
             programs; a repository there can change how they behave or run code.",
        );
    }
    None
}

/// Whether two paths name the same folder (canonical when both exist, else lexical).
pub fn same_folder(a: &Path, b: &Path) -> bool {
    match (dc_core::canonicalize(a), dc_core::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Default base folder: configured folder, else the parent of the active local project, else
/// `<home>/DevCommanderProjects`.
pub fn default_clone_directory(
    config_dir: &Path,
    active_project: Option<&Path>,
    home: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(configured) = configured_clone_directory(config_dir)
        && let Some(path) = expand_home(&configured, home).filter(|p| p.is_absolute())
    {
        return Some(path);
    }
    if let Some(parent) = active_project
        .filter(|p| !p.to_string_lossy().starts_with("remote://") && p.is_absolute())
        .and_then(Path::parent)
        .filter(|p| p.parent().is_some())
        // A project directly in the home folder would suggest releasing the whole home folder.
        .filter(|p| !home.is_some_and(|h| same_folder(p, h)))
    {
        return Some(parent.to_path_buf());
    }
    home.map(|h| h.join(DEFAULT_CLONE_DIRECTORY_NAME))
}

/// Live validation (Prompt 034 2.C): either `destination` (typed) or `base_directory`
/// (automatic: `<base>/<derived name>`). Nothing about a folder whose parent is not released
/// is disclosed (`unchecked`).
pub fn validate_clone_target(
    url: &str,
    destination: Option<&str>,
    base_directory: Option<&str>,
    home: Option<&Path>,
    is_authorized: impl Fn(&Path) -> bool,
) -> CloneTargetValidation {
    let url_result = validate_clone_url(url);
    let suggested = derive_repo_directory_name(url);
    let (url_valid, url_error, url_warnings) = match &url_result {
        Ok(info) => (true, None, info.warnings.clone()),
        Err(err) => (false, err.message_key.clone(), Vec::new()),
    };
    let mut result = CloneTargetValidation {
        url_valid,
        url_error,
        url_warnings,
        destination: None,
        destination_state: CloneDestinationState::Unchecked,
        destination_error: None,
        parent_authorized: false,
        parent_to_authorize: None,
        suggested_directory_name: suggested.clone(),
    };
    let raw_destination = match (destination.map(str::trim), base_directory.map(str::trim)) {
        (Some(dest), _) if !dest.is_empty() => dest.to_string(),
        (_, Some(base)) if !base.is_empty() => {
            let Some(name) = suggested else {
                return result;
            };
            match expand_clone_path(base, home) {
                Ok(base) => base.join(name).to_string_lossy().into_owned(),
                Err(key) => {
                    result.destination_state = CloneDestinationState::Invalid;
                    result.destination_error = Some(key.to_string());
                    return result;
                }
            }
        }
        _ => {
            if destination.is_some() {
                result.destination_state = CloneDestinationState::Invalid;
                result.destination_error = Some("errors.clone.destination.empty".to_string());
            }
            return result;
        }
    };
    // Lexical checks first: they disclose nothing about the filesystem.
    let expanded = match expand_clone_path(&raw_destination, home) {
        Ok(expanded) => expanded,
        Err(key) => {
            result.destination =
                expand_home(&raw_destination, home).map(|p| p.to_string_lossy().into_owned());
            result.destination_state = CloneDestinationState::Invalid;
            result.destination_error = Some(key.to_string());
            return result;
        }
    };
    result.destination = Some(expanded.to_string_lossy().into_owned());
    let name_problem = match expanded.file_name().and_then(|n| n.to_str()) {
        Some(name) => directory_name_problem(name),
        None => Some("errors.clone.destination.root"),
    };
    if let Some(key) = name_problem {
        result.destination_state = CloneDestinationState::Invalid;
        result.destination_error = Some(key.to_string());
        return result;
    }
    // As typed, unresolved: for a folder that is not released the answer is the same whether
    // it exists, is a file or a symbolic link (the native confirmation shows the real path).
    result.parent_to_authorize = expanded.parent().map(|p| p.to_string_lossy().into_owned());
    // Everything below needs the filesystem and is disclosed only inside a released folder.
    let anchor_authorized = || {
        expanded
            .ancestors()
            .skip(1)
            .find(|a| a.is_dir())
            .and_then(canonical_dir)
            .is_some_and(|a| is_authorized(&a))
    };
    match resolve_clone_destination(&raw_destination, home) {
        Ok(target) => {
            if is_authorized(&target.parent) {
                result.parent_authorized = true;
                result.destination_state = inspect_clone_destination(&target);
            }
        }
        Err(CloneDestinationProblem::Invalid(key)) => {
            if anchor_authorized() {
                result.parent_authorized = true;
                result.destination_state = CloneDestinationState::Invalid;
                result.destination_error = Some(key.to_string());
            }
        }
        Err(CloneDestinationProblem::ParentMissing) => {
            if anchor_authorized() {
                result.parent_authorized = true;
                result.destination_state = CloneDestinationState::ParentMissing;
            }
        }
    }
    result
}
