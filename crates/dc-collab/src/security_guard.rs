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
    policy: CollabSecurityPolicy,
}

impl CollabPathGuard {
    /// Creates a policy-only guard (without on-disk workspace root).
    pub fn policy_only(policy: CollabSecurityPolicy) -> Self {
        Self {
            workspace_root: None,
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
        Self {
            workspace_root: Some(workspace_root),
            policy: CollabSecurityPolicy::new(patterns),
        }
    }

    pub fn workspace_root(&self) -> Option<&Path> {
        self.workspace_root.as_deref()
    }

    pub fn policy(&self) -> &CollabSecurityPolicy {
        &self.policy
    }

    pub fn policy_mut(&mut self) -> &mut CollabSecurityPolicy {
        &mut self.policy
    }

    /// Returns `true` iff `raw_path` looks like an absolute path (Unix `/`, Windows `C:` or `\\`).
    pub fn is_absolute_or_escaped_path(raw_path: &str) -> bool {
        let trimmed = raw_path.trim();
        if trimmed.is_empty()
            || trimmed.starts_with('/')
            || trimmed.starts_with('\\')
            || trimmed.contains('\0')
        {
            return true;
        }
        let bytes = trimmed.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            return true;
        }
        Path::new(trimmed).is_absolute()
    }

    /// Returns `true` iff `rel_path` targets `.dccollabignore` itself (always protected from guest writes).
    pub fn is_collab_ignore_file(rel_path: &str) -> bool {
        let norm = normalize_rel_path(rel_path).to_ascii_lowercase();
        let name = norm.rsplit('/').next().unwrap_or(&norm);
        name == ".dccollabignore"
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
            if let Ok(canon_root) = std::fs::canonicalize(root)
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
            && let Ok(canon_root) = std::fs::canonicalize(root)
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
        let canon_root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let canon_file = std::fs::canonicalize(abs_path).unwrap_or_else(|_| abs_path.to_path_buf());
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

/// Normalizes a workspace-relative path to clean POSIX slashes.
pub fn normalize_rel_path(raw: &str) -> String {
    let replaced = raw.trim().replace('\\', "/");
    let mut s = replaced.as_str();
    while let Some(rest) = s.strip_prefix("./") {
        s = rest;
    }
    s.trim_start_matches('/').to_string()
}

fn path_to_posix(path: &Path) -> String {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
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
    let Some(eq_idx) = line.find('=') else {
        return line.to_string();
    };
    let lhs = line[..eq_idx].trim();
    let rhs = &line[eq_idx + 1..];
    if rhs.trim().is_empty() {
        return line.to_string();
    }
    // Extract trailing identifier token on the LHS (handles `export MY_SECRET=foo` or `API_KEY=bar`).
    let key_token = lhs
        .rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .next()
        .unwrap_or(lhs);
    let upper = key_token.to_ascii_uppercase();
    if SENSITIVE_ASSIGNMENT_KEYS
        .iter()
        .any(|needle| upper.contains(needle))
    {
        return format!("{}=[REDACTED:COLLAB_SECRET]", &line[..eq_idx]);
    }
    line.to_string()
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

fn looks_like_blocked_file_ref(guard: &CollabPathGuard, token: &str) -> bool {
    if token.len() < 2 || token.starts_with("http://") || token.starts_with("https://") {
        return false;
    }
    let clean = token.split(':').next().unwrap_or(token);
    if !(clean.contains('/') || clean.contains('.') || clean.starts_with('.')) {
        return false;
    }
    if CollabPathGuard::is_absolute_or_escaped_path(clean) {
        return false;
    }
    !guard.policy().is_file_allowed(clean)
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
