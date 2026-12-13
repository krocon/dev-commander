//! Clone Repository (Prompt 034): IPC types and pure helpers for URL validation, target folder
//! derivation and validation, progress parsing and failure classification.
//!
//! The process side (`GitRepo::clone_with_options`, cancellation, cleanup, registry, history)
//! lives in `clone_run.rs`.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};

/// Largest accepted `--depth` (a sanity bound, far beyond any real history to truncate to).
pub const MAX_CLONE_DEPTH: u32 = 1_000_000;
/// Longest accepted repository URL.
pub const MAX_CLONE_URL_LEN: usize = 4096;
/// Folder below the home directory used when nothing else is configured.
pub const DEFAULT_CLONE_DIRECTORY_NAME: &str = "DevCommanderProjects";

/// What `git_clone_start` clones where.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CloneOptions {
    pub url: String,
    /// New or empty folder for the clone; `~` is resolved in Rust.
    pub destination: String,
    /// `Some(n)` with `n >= 1`: shallow clone (`--depth n`).
    #[serde(default)]
    #[ts(optional = nullable)]
    pub depth: Option<u32>,
}

/// Phase of a running clone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum CloneProgressPhase {
    Connecting,
    Counting,
    Compressing,
    Receiving,
    Resolving,
    CheckingOut,
    Done,
}

/// One progress update; `message` is already redacted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CloneProgressEvent {
    pub phase: CloneProgressPhase,
    #[ts(optional = nullable)]
    pub percent: Option<u8>,
    pub message: String,
}

/// Why a clone failed; the UI shows a localized hint per kind (`errors.clone.<kind>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum CloneFailureKind {
    AuthenticationFailed,
    HostKeyVerificationFailed,
    RepositoryNotFound,
    NetworkUnreachable,
    DestinationNotEmpty,
    InvalidUrl,
    GitNotInstalled,
    Cancelled,
    Other,
}

impl CloneFailureKind {
    /// Stable camelCase name (`authenticationFailed`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AuthenticationFailed => "authenticationFailed",
            Self::HostKeyVerificationFailed => "hostKeyVerificationFailed",
            Self::RepositoryNotFound => "repositoryNotFound",
            Self::NetworkUnreachable => "networkUnreachable",
            Self::DestinationNotEmpty => "destinationNotEmpty",
            Self::InvalidUrl => "invalidUrl",
            Self::GitNotInstalled => "gitNotInstalled",
            Self::Cancelled => "cancelled",
            Self::Other => "other",
        }
    }

    /// i18n key of the hint (`errors.clone.authenticationFailed`).
    pub fn message_key(self) -> &'static str {
        match self {
            Self::AuthenticationFailed => "errors.clone.authenticationFailed",
            Self::HostKeyVerificationFailed => "errors.clone.hostKeyVerificationFailed",
            Self::RepositoryNotFound => "errors.clone.repositoryNotFound",
            Self::NetworkUnreachable => "errors.clone.networkUnreachable",
            Self::DestinationNotEmpty => "errors.clone.destinationNotEmpty",
            Self::InvalidUrl => "errors.clone.invalidUrl",
            Self::GitNotInstalled => "errors.clone.gitNotInstalled",
            Self::Cancelled => "errors.clone.cancelled",
            Self::Other => "errors.clone.other",
        }
    }

    /// Error with this kind's key; `detail` (already redacted) is the English fallback and the
    /// `{detail}` parameter.
    pub fn to_error(self, detail: &str) -> DcError {
        let code = match self {
            Self::Cancelled => DcErrorCode::Cancelled,
            Self::InvalidUrl | Self::DestinationNotEmpty => DcErrorCode::InvalidInput,
            Self::AuthenticationFailed | Self::HostKeyVerificationFailed => {
                DcErrorCode::PermissionDenied
            }
            Self::RepositoryNotFound | Self::GitNotInstalled => DcErrorCode::NotFound,
            Self::NetworkUnreachable => DcErrorCode::IoError,
            Self::Other => DcErrorCode::Internal,
        };
        let mut params = BTreeMap::new();
        params.insert("kind".to_string(), self.as_str().to_string());
        params.insert("detail".to_string(), detail.to_string());
        DcError::localized(code, self.message_key(), params, detail.to_string())
    }
}

/// Non-blocking remarks about a URL.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum CloneUrlWarning {
    /// `http://` or `git://`: nothing is encrypted.
    Unencrypted,
    /// The URL carries credentials; Git stores them in `.git/config` of the clone.
    CredentialsInUrl,
}

/// State of the target folder as far as the WebView may learn it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum CloneDestinationState {
    Free,
    ExistsEmpty,
    ExistsNotEmpty,
    ParentMissing,
    ParentNotWritable,
    Invalid,
    /// The parent folder is not released for cloning: nothing about it is disclosed.
    Unchecked,
}

/// Live validation result for the dialog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CloneTargetValidation {
    pub url_valid: bool,
    /// i18n key why the URL is invalid.
    #[ts(optional = nullable)]
    pub url_error: Option<String>,
    pub url_warnings: Vec<CloneUrlWarning>,
    /// Target folder (`~` resolved; derived from the base folder in automatic mode).
    #[ts(optional = nullable)]
    pub destination: Option<String>,
    pub destination_state: CloneDestinationState,
    /// i18n key why the target is invalid.
    #[ts(optional = nullable)]
    pub destination_error: Option<String>,
    pub parent_authorized: bool,
    /// Folder the native confirmation would release (canonical parent of the target).
    #[ts(optional = nullable)]
    pub parent_to_authorize: Option<String>,
    #[ts(optional = nullable)]
    pub suggested_directory_name: Option<String>,
}

/// Validated repository URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloneUrlInfo {
    /// Trimmed URL passed to Git.
    pub url: String,
    /// URL without credentials (shown, logged and stored in the history).
    pub display_url: String,
    /// Credentials or user name embedded in the URL (redacted wherever text reaches the UI).
    pub userinfo: Option<String>,
    /// Query string and fragment of an http(s)/ssh/git URL (may carry tokens such as
    /// `?private_token=`): never shown, logged or stored in the history.
    pub query: Option<String>,
    pub warnings: Vec<CloneUrlWarning>,
}

fn url_error(key: &str, message: &str) -> DcError {
    DcError::localized(
        DcErrorCode::InvalidInput,
        key.to_string(),
        BTreeMap::new(),
        message.to_string(),
    )
}

fn is_windows_drive_path(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
}

fn is_local_absolute_path(s: &str) -> bool {
    s.starts_with('/') || s.starts_with("\\\\") || is_windows_drive_path(s)
}

/// Splits `scheme://rest`; the scheme must look like an RFC 3986 scheme.
fn split_scheme(url: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    let mut chars = scheme.chars();
    let first = chars.next()?;
    if !first.is_ascii_alphabetic()
        || !chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    {
        return None;
    }
    Some((scheme, rest))
}

/// `user@host:path` (SCP syntax); the host has no `/` and is longer than a drive letter.
fn split_scp(url: &str) -> Option<(Option<&str>, &str, &str)> {
    let (left, path) = url.split_once(':')?;
    if path.is_empty() || left.contains('/') || left.contains('\\') {
        return None;
    }
    let (user, host) = match left.rsplit_once('@') {
        Some((user, host)) => (Some(user), host),
        None => (None, left),
    };
    if host.len() < 2 || host.contains(char::is_whitespace) {
        return None;
    }
    Some((user, host, path))
}

/// Validates a repository URL (Prompt 034 2.A.5): `https://`, `http://`, `ssh://`, `git://`,
/// `file://`, SCP syntax and absolute local paths. Rejects options, transport helpers
/// (`ext::`, `fd::`, `<x>::`), control characters, unknown schemes and relative paths.
pub fn validate_clone_url(url: &str) -> DcResult<CloneUrlInfo> {
    let url = url.trim();
    if url.is_empty() {
        return Err(url_error(
            "errors.clone.url.empty",
            "Enter a repository URL",
        ));
    }
    if url.len() > MAX_CLONE_URL_LEN {
        return Err(url_error(
            "errors.clone.url.tooLong",
            "The repository URL is too long",
        ));
    }
    if url.chars().any(char::is_control) {
        return Err(url_error(
            "errors.clone.url.control",
            "The repository URL contains control characters",
        ));
    }
    if url.starts_with('-') {
        return Err(url_error(
            "errors.clone.url.option",
            "The repository URL must not start with '-'",
        ));
    }
    let mut warnings = Vec::new();
    if let Some((scheme, rest)) = split_scheme(url) {
        let scheme_lower = scheme.to_ascii_lowercase();
        if !matches!(
            scheme_lower.as_str(),
            "https" | "http" | "ssh" | "git" | "git+ssh" | "ssh+git" | "file"
        ) {
            return Err(url_error(
                "errors.clone.url.scheme",
                "Only https, http, ssh, git and file URLs can be cloned",
            ));
        }
        if scheme_lower == "file" {
            if rest.trim_start_matches('/').is_empty() {
                return Err(url_error(
                    "errors.clone.url.invalid",
                    "The file URL has no path",
                ));
            }
            return Ok(CloneUrlInfo {
                url: url.to_string(),
                display_url: url.to_string(),
                userinfo: None,
                query: None,
                warnings,
            });
        }
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        let (userinfo, host) = match authority.rsplit_once('@') {
            Some((user, host)) => (Some(user), host),
            None => (None, authority),
        };
        if host.is_empty() || host.starts_with(':') {
            return Err(url_error(
                "errors.clone.url.invalid",
                "The repository URL has no host",
            ));
        }
        if matches!(scheme_lower.as_str(), "http" | "git") {
            warnings.push(CloneUrlWarning::Unencrypted);
        }
        let is_http = matches!(scheme_lower.as_str(), "http" | "https");
        // HTTP(S) userinfo is always a credential (user:password or a token); for SSH only a
        // password part is one, a plain user name (`git@`) is not.
        let credential = userinfo.filter(|u| !u.is_empty() && (is_http || u.contains(':')));
        let query = url
            .find(['?', '#'])
            .map(|at| url[at + 1..].to_string())
            .filter(|q| !q.is_empty());
        let without_query = url.find(['?', '#']).map_or(url, |at| &url[..at]);
        let display_url = match credential {
            Some(user) => without_query.replacen(&format!("{user}@"), "", 1),
            None => without_query.to_string(),
        };
        if credential.is_some() {
            warnings.push(CloneUrlWarning::CredentialsInUrl);
        }
        return Ok(CloneUrlInfo {
            url: url.to_string(),
            display_url,
            userinfo: credential.map(str::to_string),
            query,
            warnings,
        });
    }
    if url.contains("::") {
        return Err(url_error(
            "errors.clone.url.transport",
            "Git transport helpers ('<transport>::') are not allowed",
        ));
    }
    if is_local_absolute_path(url) {
        return Ok(CloneUrlInfo {
            url: url.to_string(),
            display_url: url.to_string(),
            userinfo: None,
            query: None,
            warnings,
        });
    }
    if let Some((user, _host, _path)) = split_scp(url) {
        let credential = user.filter(|u| u.contains(':'));
        if credential.is_some() {
            warnings.push(CloneUrlWarning::CredentialsInUrl);
        }
        let display_url = match credential {
            Some(user) => url.replacen(&format!("{user}@"), "", 1),
            None => url.to_string(),
        };
        return Ok(CloneUrlInfo {
            url: url.to_string(),
            display_url,
            userinfo: credential.map(str::to_string),
            query: None,
            warnings,
        });
    }
    Err(url_error(
        "errors.clone.url.invalid",
        "Not a repository URL (use https://, ssh://, user@host:path or an absolute path)",
    ))
}

/// Validates `--depth`.
pub fn validate_clone_depth(depth: Option<u32>) -> DcResult<()> {
    match depth {
        Some(n) if n == 0 || n > MAX_CLONE_DEPTH => Err(DcError::localized(
            DcErrorCode::InvalidInput,
            "errors.clone.depth",
            BTreeMap::new(),
            format!("The shallow clone depth must be between 1 and {MAX_CLONE_DEPTH}"),
        )),
        _ => Ok(()),
    }
}

fn percent_decode(segment: &str) -> String {
    let bytes = segment.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(value) = u8::from_str_radix(&segment[i + 1..i + 3], 16)
        {
            out.push(value);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

const WINDOWS_RESERVED_NAMES: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

fn is_windows_reserved_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    WINDOWS_RESERVED_NAMES.contains(&stem.to_ascii_lowercase().as_str())
}

/// Why a folder name is invalid on at least one platform (`None` when valid).
pub fn directory_name_problem(name: &str) -> Option<&'static str> {
    if name.is_empty() || name == "." || name == ".." {
        return Some("errors.clone.destination.empty");
    }
    if name.chars().any(|c| {
        c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
    }) {
        return Some("errors.clone.destination.characters");
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Some("errors.clone.destination.trailing");
    }
    if name.starts_with('-') {
        return Some("errors.clone.destination.option");
    }
    // Hidden folders (`.config`, `.ssh`, ...) can hold configuration that runs code.
    if name.starts_with('.') {
        return Some("errors.clone.destination.hidden");
    }
    if is_windows_reserved_name(name) {
        return Some("errors.clone.destination.reserved");
    }
    None
}

/// Folder name `git clone` would choose for `url`, made valid on all three platforms.
pub fn derive_repo_directory_name(url: &str) -> Option<String> {
    let url = url.trim();
    if url.is_empty() {
        return None;
    }
    let (path, decode) = if let Some((scheme, rest)) = split_scheme(url) {
        let scheme = scheme.to_ascii_lowercase();
        if scheme == "file" {
            (rest.to_string(), true)
        } else {
            let without_query = rest.split(['?', '#']).next().unwrap_or_default();
            let path = without_query
                .split_once('/')
                .map(|(_, p)| p)
                .unwrap_or_default();
            (path.to_string(), true)
        }
    } else if is_local_absolute_path(url) {
        (url.to_string(), false)
    } else if let Some((_, _, path)) = split_scp(url) {
        (path.to_string(), false)
    } else {
        (url.to_string(), false)
    };
    let segments: Vec<&str> = path.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
    let mut name = String::new();
    for segment in segments.iter().rev() {
        let segment = if decode {
            percent_decode(segment)
        } else {
            (*segment).to_string()
        };
        let stripped = if segment.to_ascii_lowercase().ends_with(".git") {
            segment[..segment.len() - 4].to_string()
        } else {
            segment
        };
        if !stripped.is_empty() {
            name = stripped;
            break;
        }
    }
    let mut cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    while cleaned.ends_with('.') || cleaned.ends_with(' ') {
        cleaned.pop();
    }
    let mut cleaned = cleaned.trim_start().trim_start_matches('.').to_string();
    if cleaned.starts_with('-') {
        cleaned.replace_range(0..1, "_");
    }
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        return None;
    }
    if is_windows_reserved_name(&cleaned) {
        cleaned.push('_');
    }
    Some(cleaned)
}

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

/// Phase of a `git clone --progress` stderr line; `None` for every other line.
pub fn parse_clone_progress_line(line: &str) -> Option<CloneProgressEvent> {
    let trimmed = line.trim();
    let body = trimmed.strip_prefix("remote:").map_or(trimmed, str::trim);
    let phase = if body.starts_with("Cloning into") {
        CloneProgressPhase::Connecting
    } else if body.starts_with("Enumerating objects") || body.starts_with("Counting objects") {
        CloneProgressPhase::Counting
    } else if body.starts_with("Compressing objects") {
        CloneProgressPhase::Compressing
    } else if body.starts_with("Receiving objects") {
        CloneProgressPhase::Receiving
    } else if body.starts_with("Resolving deltas") {
        CloneProgressPhase::Resolving
    } else if body.starts_with("Updating files") || body.starts_with("Checking out files") {
        CloneProgressPhase::CheckingOut
    } else {
        return None;
    };
    let percent = body.find('%').and_then(|end| {
        let start = body[..end]
            .rfind(|c: char| !c.is_ascii_digit())
            .map_or(0, |i| i + 1);
        body[start..end]
            .parse::<u16>()
            .ok()
            .map(|p| p.min(100) as u8)
    });
    Some(CloneProgressEvent {
        phase,
        percent,
        message: trimmed.to_string(),
    })
}

/// Classifies the tail of Git's stderr after a failed clone.
pub fn classify_clone_failure(stderr: &str) -> CloneFailureKind {
    let text = stderr.to_ascii_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|n| text.contains(n));
    if has(&["already exists and is not an empty directory"]) {
        CloneFailureKind::DestinationNotEmpty
    } else if has(&["host key verification failed"]) {
        CloneFailureKind::HostKeyVerificationFailed
    } else if has(&[
        "authentication failed",
        "could not read username",
        "could not read password",
        "permission denied (publickey",
        "invalid username or password",
        "returned error: 401",
        "returned error: 403",
        "terminal prompts disabled",
    ]) {
        CloneFailureKind::AuthenticationFailed
    } else if has(&[
        "unsupported protocol",
        "not allowed",
        "unable to find remote helper",
        "invalid url",
        "url malformed",
    ]) {
        CloneFailureKind::InvalidUrl
    } else if has(&[
        "repository not found",
        "does not appear to be a git repository",
        "does not exist",
        "returned error: 404",
        "project not found",
    ]) {
        CloneFailureKind::RepositoryNotFound
    } else if has(&[
        "could not resolve host",
        "could not resolve hostname",
        "connection refused",
        "failed to connect",
        "timed out",
        "network is unreachable",
        "no route to host",
        "connection reset",
    ]) {
        CloneFailureKind::NetworkUnreachable
    } else {
        CloneFailureKind::Other
    }
}

/// Redacts secrets in a line for the UI: the generic rules plus the URL's own credentials.
pub fn redact_clone_line(line: &str, info: Option<&CloneUrlInfo>) -> String {
    let mut out = line.to_string();
    if let Some(user) = info.and_then(|i| i.userinfo.as_deref())
        && !user.is_empty()
    {
        out = out.replace(user, "[REDACTED]");
        // Git prints `user@host` without the password; the password alone is redacted too.
        if let Some((_, password)) = user.split_once(':')
            && !password.is_empty()
        {
            out = out.replace(password, "[REDACTED]");
        }
    }
    if let Some(query) = info.and_then(|i| i.query.as_deref())
        && !query.is_empty()
    {
        out = out.replace(query, "[REDACTED]");
    }
    dc_core::redact_secrets_in_text(&out)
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
