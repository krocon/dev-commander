//! Host-authoritative path confinement, `.dccollabignore` loading & write-protection,
//! symlink-target filtering, and stream/transcript secret redaction.

use crate::protocol::{CollabSharedAgentDiffFile, CollabSharedAgentTranscriptItem};
use crate::session::{CollabSecurityPolicy, is_file_allowed_for_collab};
use dc_core::{
    DcError, DcErrorCode, DcResult, redact_secrets_in_text, resolve_confined_relative_path,
};
use std::path::{Path, PathBuf};

/// Host-side security guard enforcing `.dccollabignore`, built-in secret rules,
/// `.dccollabignore` self-protection, and canonical symlink confinement inside `workspace_root`.
#[derive(Debug, Clone, Default)]
pub struct CollabPathGuard {
    workspace_root: Option<PathBuf>,
    canonical_workspace_root: Option<PathBuf>,
    policy: CollabSecurityPolicy,
}

impl CollabPathGuard {
    /// Creates a policy-only guard (without on-disk workspace root).
    pub fn policy_only(policy: CollabSecurityPolicy) -> Self {
        Self {
            workspace_root: None,
            canonical_workspace_root: None,
            policy,
        }
    }

    /// Loads `<workspace_root>/.dccollabignore` (if present), merges `extra_patterns`, and binds
    /// canonical path confinement to `workspace_root`.
    pub fn from_workspace_root(workspace_root: PathBuf, extra_patterns: &[String]) -> Self {
        let mut patterns = Vec::new();
        let ignore_path = workspace_root.join(".dccollabignore");
        if let Ok(content) = std::fs::read_to_string(&ignore_path) {
            let parsed = CollabSecurityPolicy::from_dccollabignore(&content);
            patterns.extend(parsed.extra_ignore_patterns);
        }
        for raw in extra_patterns {
            let trimmed = raw.trim();
            if !trimmed.is_empty() && !patterns.iter().any(|p| p == trimmed) {
                patterns.push(trimmed.to_string());
            }
        }
        let canonical_workspace_root = dc_core::canonicalize(&workspace_root).ok();
        Self {
            workspace_root: Some(workspace_root),
            canonical_workspace_root,
            policy: CollabSecurityPolicy::new(patterns),
        }
    }

    pub fn workspace_root(&self) -> Option<&Path> {
        self.workspace_root.as_deref()
    }

    pub fn canonical_workspace_root(&self) -> Option<&Path> {
        self.canonical_workspace_root.as_deref()
    }

    pub fn policy(&self) -> &CollabSecurityPolicy {
        &self.policy
    }

    pub fn policy_mut(&mut self) -> &mut CollabSecurityPolicy {
        &mut self.policy
    }

    /// Returns `true` iff `raw_path` looks like an absolute path, URI scheme (`file://`),
    /// null byte, or percent-encoded path traversal/separator bypass (`%2e`, `%2f`, `%5c`, `%00`).
    pub fn is_absolute_or_escaped_path(raw_path: &str) -> bool {
        let trimmed = raw_path.trim();
        if trimmed.is_empty()
            || trimmed.starts_with('/')
            || trimmed.starts_with('\\')
            || trimmed.contains('\0')
        {
            return true;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("file:") || lower.contains("://") {
            return true;
        }
        if lower.contains("%00")
            || lower.contains("%2e")
            || lower.contains("%2f")
            || lower.contains("%5c")
        {
            return true;
        }
        let bytes = trimmed.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            return true;
        }
        Path::new(trimmed).is_absolute()
    }

    /// Returns `true` iff `rel_path` targets `.dccollabignore`, `.dcaiignore`, `.aiignore`,
    /// or any entry inside `.dc/**`, `.dev-commander/**`, or `.git/**` (case-insensitive).
    pub fn is_collab_ignore_file(rel_path: &str) -> bool {
        let norm = normalize_rel_path(rel_path).to_ascii_lowercase();
        let name = norm.rsplit('/').next().unwrap_or(&norm);
        if matches!(name, ".dccollabignore" | ".dcaiignore" | ".aiignore") {
            return true;
        }
        norm.split('/')
            .any(|seg| matches!(seg, ".dc" | ".dev-commander" | ".git"))
    }

    /// Validates that `rel_path` is safe to READ/SHARE with guests (lexical + canonical symlink check).
    /// Returns the normalized workspace-relative path and optional confined absolute path on disk.
    pub fn validate_read_path(&self, rel_path: &str) -> DcResult<(String, Option<PathBuf>)> {
        if Self::is_absolute_or_escaped_path(rel_path) {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Absolute or null-containing paths are blocked in Live Share",
                rel_path,
            ));
        }
        let normalized = normalize_rel_path(rel_path);
        if normalized.is_empty()
            || Self::is_collab_ignore_file(&normalized)
            || !self.policy.is_file_allowed(&normalized)
        {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "File is blocked by .dccollabignore or built-in secret policy",
                rel_path,
            ));
        }

        if let Some(ref root) = self.workspace_root {
            let confined =
                resolve_confined_relative_path(root, Path::new(&normalized)).map_err(|_| {
                    DcError::with_path(
                        DcErrorCode::PermissionDenied,
                        "File escapes workspace root or resolves through a disallowed symlink",
                        rel_path,
                    )
                })?;

            // Also verify the canonicalized target relative to canonical root against `.dccollabignore`
            // so an internal symlink like `src/link.ts -> ../.env` is ALWAYS blocked!
            if let Ok(canon_root) = dc_core::canonicalize(root)
                && let Ok(canon_rel) = confined.strip_prefix(&canon_root)
            {
                let canon_rel_str = path_to_posix(canon_rel);
                if canon_rel_str.is_empty()
                    || Self::is_collab_ignore_file(&canon_rel_str)
                    || !is_file_allowed_for_collab(
                        &canon_rel_str,
                        &self.policy.extra_ignore_patterns,
                    )
                {
                    return Err(DcError::with_path(
                        DcErrorCode::PermissionDenied,
                        "Symlink target is blocked by .dccollabignore or secret policy",
                        rel_path,
                    ));
                }
            }
            return Ok((normalized, Some(confined)));
        }

        Ok((normalized, None))
    }

    /// Validates that a guest may WRITE, SAVE, or RENAME `rel_path` (additionally blocks `.dccollabignore`).
    pub fn validate_guest_write_path(&self, rel_path: &str) -> DcResult<(String, Option<PathBuf>)> {
        let (normalized, confined) = self.validate_read_path(rel_path)?;
        if Self::is_collab_ignore_file(&normalized) {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Guests are never permitted to modify or overwrite .dccollabignore",
                rel_path,
            ));
        }
        if let (Some(root), Some(abs_path)) = (&self.workspace_root, &confined)
            && let Ok(canon_root) = dc_core::canonicalize(root)
            && let Ok(canon_rel) = abs_path.strip_prefix(&canon_root)
            && Self::is_collab_ignore_file(&path_to_posix(canon_rel))
        {
            return Err(DcError::with_path(
                DcErrorCode::PermissionDenied,
                "Guests are never permitted to modify .dccollabignore via symlink",
                rel_path,
            ));
        }
        Ok((normalized, confined))
    }

    /// Converts an absolute host file path inside `workspace_root` to a validated POSIX `rel_path`.
    pub fn relativize_host_path(&self, abs_path: &Path) -> Option<String> {
        let root = self.workspace_root.as_deref()?;
        let canon_root = dc_core::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let canon_file = dc_core::canonicalize(abs_path).unwrap_or_else(|_| abs_path.to_path_buf());
        let rel = canon_file.strip_prefix(&canon_root).ok()?;
        let posix = path_to_posix(rel);
        if posix.is_empty() || !self.policy.is_file_allowed(&posix) {
            return None;
        }
        Some(posix)
    }

    /// Filters a list of candidate relative paths to only those permitted by this guard.
    pub fn filter_allowed_paths(&self, paths: Vec<String>) -> Vec<String> {
        paths
            .into_iter()
            .filter_map(|p| self.validate_read_path(&p).ok().map(|(norm, _)| norm))
            .collect()
    }
}

/// Normalizes a workspace-relative path to clean POSIX slashes (trimming leading & trailing `/`).
pub fn normalize_rel_path(raw: &str) -> String {
    let replaced = raw.trim().replace('\\', "/");
    let mut s = replaced.as_str();
    while let Some(rest) = s.strip_prefix("./") {
        s = rest;
    }
    s.trim_matches('/').to_string()
}

fn path_to_posix(path: &Path) -> String {
    let mut out = String::new();
    for comp in path.components() {
        match comp {
            std::path::Component::RootDir => {
                if !out.ends_with('/') {
                    out.push('/');
                }
            }
            other => {
                if !out.is_empty() && !out.ends_with('/') {
                    out.push('/');
                }
                out.push_str(&other.as_os_str().to_string_lossy());
            }
        }
    }
    out
}

/// Sensitive environment/config assignment key fragments redacted in shared terminal & agent streams.
const SENSITIVE_ASSIGNMENT_KEYS: &[&str] = &[
    "API_KEY",
    "SECRET",
    "PASSWORD",
    "PASSWD",
    "TOKEN",
    "PRIVATE_KEY",
    "ACCESS_KEY",
    "DATABASE_URL",
    "DB_PASS",
    "AUTH_HEADER",
    "BEARER",
    "COOKIE",
];

/// Scrubs secrets from shared terminal output, search snippets, and shared agent transcripts/diffs.
pub fn sanitize_collab_stream_output(raw: &str) -> String {
    let base_redacted = redact_secrets_in_text(raw);
    let mut out = String::with_capacity(base_redacted.len());
    for (idx, line) in base_redacted.split('\n').enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        out.push_str(&redact_sensitive_env_assignments(line));
    }
    out
}

fn redact_sensitive_env_assignments(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut cursor = 0usize;

    while let Some(rel_eq) = line[cursor..].find('=') {
        let eq_idx = cursor + rel_eq;
        // Extract contiguous identifier token immediately preceding `=`.
        let mut key_start = eq_idx;
        while key_start > cursor {
            let b = bytes[key_start - 1];
            if b.is_ascii_alphanumeric() || b == b'_' {
                key_start -= 1;
            } else {
                break;
            }
        }
        let key_token = &line[key_start..eq_idx];
        let val_start = eq_idx + 1;
        let is_sensitive = !key_token.is_empty() && {
            let upper = key_token.to_ascii_uppercase();
            SENSITIVE_ASSIGNMENT_KEYS
                .iter()
                .any(|needle| upper.contains(needle))
        };

        if !is_sensitive || val_start >= line.len() {
            out.push_str(&line[cursor..val_start]);
            cursor = val_start;
            continue;
        }

        // Determine the end of this assignment value (supporting single/double quoted values).
        let val_end = if bytes[val_start] == b'"' || bytes[val_start] == b'\'' {
            let quote = bytes[val_start];
            let mut i = val_start + 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            i
        } else {
            let mut i = val_start;
            while i < bytes.len() {
                let b = bytes[i];
                if b.is_ascii_whitespace() || matches!(b, b';' | b',' | b'&' | b')') {
                    break;
                }
                i += 1;
            }
            i
        };

        if val_end == val_start {
            out.push_str(&line[cursor..val_start]);
            cursor = val_start;
            continue;
        }

        out.push_str(&line[cursor..val_start]);
        out.push_str("[REDACTED:COLLAB_SECRET]");
        cursor = val_end;
    }

    out.push_str(&line[cursor..]);
    out
}

/// Filters shared agent diff files through `guard` (dropping any ignored/secret file) and redacts hunks.
pub fn sanitize_agent_diff_files(
    guard: &CollabPathGuard,
    diffs: Vec<CollabSharedAgentDiffFile>,
) -> Vec<CollabSharedAgentDiffFile> {
    diffs
        .into_iter()
        .filter(|d| guard.validate_read_path(&d.path).is_ok())
        .map(|d| CollabSharedAgentDiffFile {
            path: normalize_rel_path(&d.path),
            status: d.status,
            unified_diff: sanitize_collab_stream_output(&d.unified_diff),
        })
        .collect()
}

/// Sanitizes shared agent transcript entries: redacts secrets and replaces content referencing
/// blocked/secret filenames (e.g. `.env`, `*.pem`, custom `.dccollabignore` files).
pub fn sanitize_agent_transcript(
    guard: &CollabPathGuard,
    entries: Vec<CollabSharedAgentTranscriptItem>,
) -> Vec<CollabSharedAgentTranscriptItem> {
    entries
        .into_iter()
        .map(|entry| {
            let mentions_blocked = entry
                .text
                .split_whitespace()
                .map(|tok| {
                    tok.trim_matches(|c: char| {
                        matches!(c, '"' | '\'' | '`' | '(' | ')' | ',' | ';')
                    })
                })
                .any(|tok| looks_like_blocked_file_ref(guard, tok));
            let text = if mentions_blocked {
                "[Content redacted: references file excluded by .dccollabignore / secret policy]"
                    .to_string()
            } else {
                sanitize_collab_stream_output(&entry.text)
            };
            CollabSharedAgentTranscriptItem {
                id: entry.id,
                kind: entry.kind,
                text,
                timestamp_ms: entry.timestamp_ms,
            }
        })
        .collect()
}

fn strip_trailing_line_col(token: &str) -> &str {
    // Preserve Windows drive prefix like `C:\...` or `C:/...` before stripping `:line[:col]`.
    let bytes = token.as_bytes();
    let search_from = if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        2
    } else {
        0
    };
    if let Some(rel_colon) = token[search_from..].find(':') {
        let colon_idx = search_from + rel_colon;
        let rest = &token[colon_idx + 1..];
        if rest
            .split(':')
            .all(|seg| !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_digit()))
        {
            return &token[..colon_idx];
        }
    }
    token
}

fn is_candidate_path_blocked(guard: &CollabPathGuard, candidate: &str) -> bool {
    let norm = normalize_rel_path(candidate);
    if norm.is_empty() {
        return false;
    }
    if CollabPathGuard::is_collab_ignore_file(&norm) || !guard.policy().is_file_allowed(&norm) {
        return true;
    }
    false
}

fn looks_like_blocked_file_ref(guard: &CollabPathGuard, token: &str) -> bool {
    if token.len() < 2 || token.starts_with("http://") || token.starts_with("https://") {
        return false;
    }
    let without_scheme = token
        .strip_prefix("file:///")
        .or_else(|| token.strip_prefix("file://"))
        .unwrap_or(token);
    let clean = strip_trailing_line_col(without_scheme);
    if !(clean.contains('/')
        || clean.contains('\\')
        || clean.contains('.')
        || clean.starts_with('.'))
    {
        return false;
    }

    // 1. If the token is an absolute path inside the host workspace, strip the workspace root
    //    (both lexical and pre-canonicalized) so workspace-relative `.dccollabignore` globs match.
    let posix = clean.replace('\\', "/");
    if let Some(root) = guard.workspace_root() {
        let root_posix = path_to_posix(root);
        let root_prefix = format!("{}/", root_posix.trim_end_matches('/'));
        if let Some(rel) = posix.strip_prefix(&root_prefix)
            && is_candidate_path_blocked(guard, rel)
        {
            return true;
        }
        if let Some(canon_root) = guard.canonical_workspace_root() {
            let cp = path_to_posix(canon_root);
            let canon_prefix = format!("{}/", cp.trim_end_matches('/'));
            if let Some(rel) = posix.strip_prefix(&canon_prefix)
                && is_candidate_path_blocked(guard, rel)
            {
                return true;
            }
        }
    }

    // 2. Strip any leading Windows drive (`C:/`) or leading `/` and check the full path AND
    //    every trailing path suffix (handles `/repo/private/secret.txt`, `C:\repo\.dc\mcp.json`,
    //    `/etc/ssl/private.key`, `.env.local`, etc.).
    let stripped = {
        let b = posix.as_bytes();
        let no_drive = if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
            &posix[2..]
        } else {
            posix.as_str()
        };
        no_drive.trim_start_matches('/')
    };
    if is_candidate_path_blocked(guard, stripped) {
        return true;
    }
    let mut rest = stripped;
    while let Some(slash) = rest.find('/') {
        rest = &rest[slash + 1..];
        if !rest.is_empty() && is_candidate_path_blocked(guard, rest) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn guard_blocks_dccollabignore_writes_absolute_paths_and_symlinks_to_secrets() {
        let dir = TempDir::new().expect("tempdir");
        std::fs::write(dir.path().join(".dccollabignore"), "private/**\n*.secret\n").expect("w");
        std::fs::write(dir.path().join(".env"), "DB_PASS=supersecret123\n").expect("env");
        std::fs::create_dir_all(dir.path().join("src")).expect("src");
        std::fs::write(dir.path().join("src/main.rs"), "fn main() {}\n").expect("main");

        let guard = CollabPathGuard::from_workspace_root(dir.path().to_path_buf(), &[]);
        assert!(guard.validate_read_path("src/main.rs").is_ok());
        assert!(guard.validate_guest_write_path("src/main.rs").is_ok());

        // Built-in secret, custom ignore, absolute path, and .dccollabignore write all blocked!
        assert!(guard.validate_read_path(".env").is_err());
        assert!(guard.validate_read_path("private/keys.txt").is_err());
        assert!(guard.validate_read_path("data/token.secret").is_err());
        assert!(guard.validate_read_path("/etc/passwd").is_err());
        assert!(guard.validate_read_path("C:\\Windows\\win.ini").is_err());
        assert!(guard.validate_guest_write_path(".dccollabignore").is_err());

        #[cfg(unix)]
        {
            let link_to_env = dir.path().join("src/disguised.rs");
            std::os::unix::fs::symlink(dir.path().join(".env"), &link_to_env).expect("symlink");
            assert!(
                guard.validate_read_path("src/disguised.rs").is_err(),
                "symlink pointing to .env inside workspace MUST be blocked"
            );

            let outside = TempDir::new().expect("outside");
            std::fs::write(outside.path().join("escape.txt"), "secret").expect("w");
            let link_out = dir.path().join("src/escape.rs");
            std::os::unix::fs::symlink(outside.path().join("escape.txt"), &link_out)
                .expect("symlink out");
            assert!(
                guard.validate_read_path("src/escape.rs").is_err(),
                "symlink escaping workspace root MUST be blocked"
            );
        }
    }

    #[test]
    fn stream_and_agent_sanitization_redacts_secrets_and_drops_ignored_diffs() {
        let dir = TempDir::new().expect("tempdir");
        std::fs::write(dir.path().join(".dccollabignore"), "secrets/**\n").expect("w");
        let guard = CollabPathGuard::from_workspace_root(dir.path().to_path_buf(), &[]);

        let out = sanitize_collab_stream_output(
            "ok line\nexport STRIPE_API_KEY=sk_live_abc1234567890\nDATABASE_URL=postgres://u:p@h/db",
        );
        assert!(out.contains("ok line"));
        assert!(!out.contains("sk_live_abc1234567890"));
        assert!(!out.contains("postgres://u:p@h/db"));

        let diffs = sanitize_agent_diff_files(
            &guard,
            vec![
                CollabSharedAgentDiffFile {
                    path: ".env".to_string(),
                    status: "modified".to_string(),
                    unified_diff: "+SECRET=123".to_string(),
                },
                CollabSharedAgentDiffFile {
                    path: "secrets/prod.yaml".to_string(),
                    status: "added".to_string(),
                    unified_diff: "+token: xyz".to_string(),
                },
                CollabSharedAgentDiffFile {
                    path: "src/app.ts".to_string(),
                    status: "modified".to_string(),
                    unified_diff: "+const ok = 1;\n+API_KEY=should_hide_me".to_string(),
                },
            ],
        );
        assert_eq!(diffs.len(), 1);
        assert_eq!(diffs[0].path, "src/app.ts");
        assert!(diffs[0].unified_diff.contains("const ok = 1;"));
        assert!(!diffs[0].unified_diff.contains("should_hide_me"));
    }
}
