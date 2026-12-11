//! Confined filesystem sandbox for WASM extensions (`crates/dc-ext`).
//!
//! Enforces:
//! - Strict root confinement to either the active workspace root or the extension's own data
//!   directory (`<config_dir>/extensions/data/<extension_id>`), rejecting `..`, absolute paths,
//!   null bytes, and symlink escapes via `dc_core::resolve_confined_relative_path`.
//! - `.dcaiignore` and `.aiignore` exclusion rules on workspace file reads/writes (matching
//!   `dc-ai` semantics with an O(P * T) dynamic-programming glob matcher immune to ReDoS).
//! - Explicit byte caps on file reads and writes.

use dc_core::{
    DcError, DcErrorCode, DcResult, atomic_write_bytes, resolve_confined_path,
    resolve_confined_relative_path,
};
use std::fs;
use std::path::{Path, PathBuf};

/// Maximum file size readable by a WASM extension in a single call (2 MiB).
pub const MAX_EXT_FS_READ_BYTES: usize = 2 * 1024 * 1024;
/// Maximum file size writable by a WASM extension in a single call (2 MiB).
pub const MAX_EXT_FS_WRITE_BYTES: usize = 2 * 1024 * 1024;

const AIIGNORE_FILE_NAME: &str = ".aiignore";
const DCAIIGNORE_FILE_NAME: &str = ".dcaiignore";

/// Allowed filesystem scopes exposed to WASM extensions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtensionFsScope {
    Workspace,
    ExtensionData,
}

/// Parsed `.dcaiignore` / `.aiignore` rules protecting sensitive workspace files from extensions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExtensionIgnoreRules {
    patterns: Vec<IgnorePattern>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct IgnorePattern {
    pattern: String,
    negated: bool,
    dir_only: bool,
}

impl ExtensionIgnoreRules {
    /// Parses `.dcaiignore` / `.aiignore` text into ordered match rules.
    pub fn parse(content: &str) -> Self {
        let mut patterns = Vec::new();
        for raw_line in content.lines() {
            let trimmed = raw_line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            let (negated, rest) = match trimmed.strip_prefix('!') {
                Some(after) => (true, after.trim()),
                None => (false, trimmed),
            };
            if rest.is_empty() {
                continue;
            }
            let dir_only = rest.ends_with('/');
            let normalized = rest
                .trim_start_matches("./")
                .trim_start_matches('/')
                .trim_end_matches('/')
                .replace('\\', "/");
            if !normalized.is_empty() {
                patterns.push(IgnorePattern {
                    pattern: normalized,
                    negated,
                    dir_only,
                });
            }
        }
        Self { patterns }
    }

    /// Loads `<workspace_root>/.aiignore` and `<workspace_root>/.dcaiignore` if present.
    pub fn load_from_workspace(workspace_root: &Path) -> DcResult<Self> {
        let mut combined = String::new();
        for name in [AIIGNORE_FILE_NAME, DCAIIGNORE_FILE_NAME] {
            let path = workspace_root.join(name);
            if path.is_file() {
                let text = fs::read_to_string(&path).map_err(|err| DcError::from_io(err, &path))?;
                if !combined.is_empty() {
                    combined.push('\n');
                }
                combined.push_str(&text);
            }
        }
        if combined.is_empty() {
            return Ok(Self::default());
        }
        Ok(Self::parse(&combined))
    }

    /// Returns `true` if `relative_path` matches a `.dcaiignore` / `.aiignore` exclusion rule.
    pub fn is_ignored(&self, relative_path: &str) -> bool {
        let normalized = normalize_rel_path(relative_path);
        if normalized.is_empty() {
            return false;
        }
        let mut ignored = false;
        for rule in &self.patterns {
            if rule_matches(rule, &normalized) {
                ignored = !rule.negated;
            }
        }
        ignored
    }
}

fn normalize_rel_path(raw: &str) -> String {
    raw.trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .trim_start_matches('/')
        .to_string()
}

fn rule_matches(rule: &IgnorePattern, normalized: &str) -> bool {
    if rule.dir_only {
        if normalized == rule.pattern
            || normalized
                .strip_prefix(&rule.pattern)
                .is_some_and(|rest| rest.starts_with('/'))
        {
            return true;
        }
        let segments: Vec<&str> = normalized.split('/').collect();
        for idx in 0..segments.len().saturating_sub(1) {
            if glob_match(&rule.pattern, segments[idx]) {
                return true;
            }
            let prefix = segments[..=idx].join("/");
            if glob_match(&rule.pattern, &prefix) {
                return true;
            }
        }
        return false;
    }

    if !rule.pattern.contains('/') {
        if let Some(base) = normalized.rsplit('/').next()
            && glob_match(&rule.pattern, base)
        {
            return true;
        }
        for segment in normalized.split('/') {
            if glob_match(&rule.pattern, segment) {
                return true;
            }
        }
    }
    glob_match(&rule.pattern, normalized)
}

/// O(P * T) dynamic-programming glob matcher (`*`, `?`, `**`) immune to exponential backtracking.
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let p_len = p.len();
    let t_len = t.len();
    let mut dp = vec![vec![false; t_len + 1]; p_len + 1];
    dp[p_len][t_len] = true;

    for pi in (0..p_len).rev() {
        let is_double_star = pi + 1 < p_len && p[pi] == '*' && p[pi + 1] == '*';
        if is_double_star {
            let next_pi = if pi + 2 < p_len && p[pi + 2] == '/' {
                pi + 3
            } else {
                pi + 2
            };
            let mut suffix_any = false;
            for ti in (0..=t_len).rev() {
                if dp[next_pi][ti] {
                    suffix_any = true;
                }
                dp[pi][ti] = suffix_any;
            }
            continue;
        }
        match p[pi] {
            '*' => {
                for ti in (0..=t_len).rev() {
                    let empty = dp[pi + 1][ti];
                    let one = ti < t_len && t[ti] != '/' && dp[pi][ti + 1];
                    dp[pi][ti] = empty || one;
                }
            }
            '?' => {
                for ti in 0..t_len {
                    if t[ti] != '/' {
                        dp[pi][ti] = dp[pi + 1][ti + 1];
                    }
                }
            }
            ch => {
                for ti in 0..t_len {
                    if t[ti] == ch {
                        dp[pi][ti] = dp[pi + 1][ti + 1];
                    }
                }
            }
        }
    }
    dp[0][0]
}

/// Resolves a relative path strictly inside `root`, checking symlink confinement and (when
/// `scope == Workspace`) `.dcaiignore` / `.aiignore` rules.
pub fn resolve_extension_fs_path(
    scope: ExtensionFsScope,
    workspace_root: &Path,
    extension_data_dir: &Path,
    relative_path: &str,
) -> DcResult<PathBuf> {
    if relative_path.contains('\0') || relative_path.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            "Extension filesystem path must be a non-empty relative path without null bytes",
        ));
    }

    let root = match scope {
        ExtensionFsScope::Workspace => workspace_root,
        ExtensionFsScope::ExtensionData => {
            fs::create_dir_all(extension_data_dir)
                .map_err(|err| DcError::from_io(err, extension_data_dir))?;
            extension_data_dir
        }
    };

    let resolved =
        resolve_confined_relative_path(root, Path::new(relative_path)).map_err(|_| {
            DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "Extension path escape denied: '{relative_path}' resolves outside {:?}",
                    scope
                ),
            )
        })?;

    if scope == ExtensionFsScope::Workspace {
        let rules = ExtensionIgnoreRules::load_from_workspace(workspace_root)?;
        let canonical_root =
            dc_core::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
        let rel_for_ignore = resolved
            .strip_prefix(&canonical_root)
            .ok()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|| normalize_rel_path(relative_path));
        if rules.is_ignored(relative_path) || rules.is_ignored(&rel_for_ignore) {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "Workspace file '{relative_path}' is excluded by .dcaiignore / .aiignore policy"
                ),
            ));
        }
    }

    Ok(resolved)
}

/// Reads a UTF-8 text file within the confined scope with `.dcaiignore` and byte-size guards.
pub fn read_extension_fs_file(
    scope: ExtensionFsScope,
    workspace_root: &Path,
    extension_data_dir: &Path,
    relative_path: &str,
) -> DcResult<String> {
    let resolved =
        resolve_extension_fs_path(scope, workspace_root, extension_data_dir, relative_path)?;
    let meta = fs::metadata(&resolved).map_err(|err| DcError::from_io(err, &resolved))?;
    if !meta.is_file() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            format!("Extension read target '{relative_path}' is not a regular file"),
        ));
    }
    if meta.len() > MAX_EXT_FS_READ_BYTES as u64 {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "File '{relative_path}' exceeds extension read cap ({MAX_EXT_FS_READ_BYTES} bytes)"
            ),
        ));
    }
    let bytes = fs::read(&resolved).map_err(|err| DcError::from_io(err, &resolved))?;
    String::from_utf8(bytes).map_err(|_| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("File '{relative_path}' is not valid UTF-8 text"),
        )
    })
}

/// Returns `true` if `rel_path` targets a security-critical workspace config or VCS path
/// that extensions must never overwrite or edit (`.dcaiignore`, `.aiignore`, `.dc/`,
/// `.dev-commander/`, `.git/` — matched across ALL path segments).
pub fn is_protected_workspace_write_path(rel_path: &str) -> bool {
    let norm = normalize_rel_path(rel_path);
    for seg in norm.split('/').filter(|seg| !seg.is_empty() && *seg != ".") {
        let lower = seg.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            ".dc" | ".dev-commander" | ".git" | ".dcaiignore" | ".aiignore"
        ) {
            return true;
        }
    }
    false
}

/// Validates a file path referenced by a WASM extension's proposed `TextEdit` (accepting either
/// a workspace-relative path or an absolute path confined inside `workspace_root`).
/// Rejects URI schemes (`file://`, etc.), percent-encoding (`%`), control characters, path escapes,
/// `.dcaiignore`/`.aiignore` matches, and protected config/VCS segments.
/// Returns the canonical, workspace-confined path to be used by callers.
pub fn validate_extension_text_edit_path(
    workspace_root: &Path,
    extension_data_dir: &Path,
    file_path: &str,
) -> DcResult<PathBuf> {
    if file_path.bytes().any(|b| b < 0x20 || b == 0x7f) || file_path.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            "Extension TextEdit file path must be non-empty and contain no control characters",
        ));
    }
    let trimmed = file_path.trim();
    if trimmed.contains('%') {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "Percent-encoded characters are not permitted in extension TextEdit path '{file_path}'"
            ),
        ));
    }
    let has_win_drive = {
        let b = trimmed.as_bytes();
        b.len() >= 3
            && b[0].is_ascii_alphabetic()
            && b[1] == b':'
            && (b[2] == b'/' || b[2] == b'\\')
    };
    let path = Path::new(trimmed);
    let colon_slice = if cfg!(windows) && has_win_drive && path.is_absolute() {
        &trimmed[2..]
    } else {
        trimmed
    };
    if trimmed.contains("://") || colon_slice.contains(':') {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "URI schemes and colon prefixes are not permitted in extension TextEdit path '{file_path}'"
            ),
        ));
    }

    let resolved = if path.is_absolute() {
        resolve_confined_path(workspace_root, path).map_err(|_| {
            DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "Extension TextEdit path escape denied: '{file_path}' is outside workspace"
                ),
            )
        })?
    } else {
        resolve_extension_fs_path(
            ExtensionFsScope::Workspace,
            workspace_root,
            extension_data_dir,
            trimmed,
        )?
    };

    let canonical_root =
        dc_core::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
    let rel = resolved
        .strip_prefix(&canonical_root)
        .ok()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|| normalize_rel_path(trimmed));

    let rules = ExtensionIgnoreRules::load_from_workspace(workspace_root)?;
    if rules.is_ignored(&rel) || (!path.is_absolute() && rules.is_ignored(trimmed)) {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "Extension TextEdit target '{file_path}' is excluded by .dcaiignore / .aiignore"
            ),
        ));
    }
    if is_protected_workspace_write_path(&rel)
        || (!path.is_absolute() && is_protected_workspace_write_path(trimmed))
    {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "Extension TextEdit target '{file_path}' is a protected security/VCS configuration file"
            ),
        ));
    }
    Ok(resolved)
}

/// Atomically writes UTF-8 text within the confined scope with `.dcaiignore`, protected-path,
/// and byte-size guards.
pub fn write_extension_fs_file(
    scope: ExtensionFsScope,
    workspace_root: &Path,
    extension_data_dir: &Path,
    relative_path: &str,
    content: &str,
) -> DcResult<()> {
    if content.len() > MAX_EXT_FS_WRITE_BYTES {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "Write payload ({} bytes) exceeds extension write cap ({MAX_EXT_FS_WRITE_BYTES} bytes)",
                content.len()
            ),
        ));
    }
    let resolved =
        resolve_extension_fs_path(scope, workspace_root, extension_data_dir, relative_path)?;
    if scope == ExtensionFsScope::Workspace {
        let canonical_root =
            dc_core::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
        let rel = resolved
            .strip_prefix(&canonical_root)
            .ok()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|| normalize_rel_path(relative_path));
        if is_protected_workspace_write_path(relative_path)
            || is_protected_workspace_write_path(&rel)
        {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                format!(
                    "Extension write to protected security/VCS path '{relative_path}' is forbidden"
                ),
            ));
        }
    }
    if let Some(parent) = resolved.parent() {
        fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
    }
    atomic_write_bytes(&resolved, content.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn enforces_dcaiignore_and_traversal_confinement() {
        let ws = TempDir::new().expect("ws");
        let ext_dir = TempDir::new().expect("ext_dir");
        fs::write(ws.path().join(".dcaiignore"), ".env\nsecrets/\n*.pem\n").expect("write ignore");
        fs::write(ws.path().join(".env"), "API_KEY=secret").expect("write env");
        fs::create_dir_all(ws.path().join("secrets")).expect("mkdir secrets");
        fs::write(ws.path().join("secrets/token.txt"), "top-secret").expect("write secret");
        fs::write(ws.path().join("src.rs"), "fn main() {}").expect("write src");

        // Allowed workspace file succeeds
        let ok = read_extension_fs_file(
            ExtensionFsScope::Workspace,
            ws.path(),
            ext_dir.path(),
            "src.rs",
        )
        .expect("read allowed file");
        assert_eq!(ok, "fn main() {}");

        // .dcaiignore files denied with PermissionDenied
        let env_err = read_extension_fs_file(
            ExtensionFsScope::Workspace,
            ws.path(),
            ext_dir.path(),
            ".env",
        )
        .expect_err(".env must be blocked by .dcaiignore");
        assert_eq!(env_err.code, DcErrorCode::PermissionDenied);

        let sec_err = read_extension_fs_file(
            ExtensionFsScope::Workspace,
            ws.path(),
            ext_dir.path(),
            "secrets/token.txt",
        )
        .expect_err("secrets/ must be blocked by .dcaiignore");
        assert_eq!(sec_err.code, DcErrorCode::PermissionDenied);

        // Traversal outside workspace denied
        let trav_err = read_extension_fs_file(
            ExtensionFsScope::Workspace,
            ws.path(),
            ext_dir.path(),
            "../outside.txt",
        )
        .expect_err("traversal must fail");
        assert_eq!(trav_err.code, DcErrorCode::PermissionDenied);

        // Extension-data scope write + read succeeds and is isolated
        write_extension_fs_file(
            ExtensionFsScope::ExtensionData,
            ws.path(),
            ext_dir.path(),
            "cache/state.json",
            "{\"ok\":true}",
        )
        .expect("write extension data");
        let back = read_extension_fs_file(
            ExtensionFsScope::ExtensionData,
            ws.path(),
            ext_dir.path(),
            "cache/state.json",
        )
        .expect("read extension data");
        assert_eq!(back, "{\"ok\":true}");
    }

    #[cfg(unix)]
    #[test]
    fn blocks_symlink_escape_outside_workspace() {
        use std::os::unix::fs::symlink;

        let outside = TempDir::new().expect("outside");
        let secret_outside = outside.path().join("secret.txt");
        fs::write(&secret_outside, "outside-secret").expect("write outside");

        let ws = TempDir::new().expect("ws");
        let ext_dir = TempDir::new().expect("ext_dir");
        symlink(&secret_outside, ws.path().join("link.txt")).expect("symlink");

        let err = read_extension_fs_file(
            ExtensionFsScope::Workspace,
            ws.path(),
            ext_dir.path(),
            "link.txt",
        )
        .expect_err("symlink pointing outside workspace must be denied");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);
    }
}
