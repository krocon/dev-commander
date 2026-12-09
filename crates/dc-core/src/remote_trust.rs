//! Canonical Remote Workspace Trust URI parsing, validation, and descendant matching.
//!
//! Supported URI formats:
//! - `remote://ssh/<host>/<abs_path>`
//! - `remote://devcontainer/<container_or_config_id>/<abs_path>`
//! - `remote://wsl/<distro>/<abs_path>`
//! - `remote://direct/<target_id>/<abs_path>`
//!
//! Security invariants:
//! - Remote trust URIs are strictly isolated from local filesystem paths (trusting local `/`
//!   never trusts any `remote://` target, and trusting a `remote://` target never trusts local
//!   paths or a different remote authority).
//! - Path traversal (`..`), NUL/control bytes, and empty/malformed authorities are rejected
//!   fail-closed.

use crate::error::{DcError, DcErrorCode, DcResult};

pub const REMOTE_TRUST_SCHEME_PREFIX: &str = "remote://";

/// Returns `true` if `raw` uses the canonical `remote://` Workspace Trust URI scheme.
pub fn is_remote_trust_uri(raw: &str) -> bool {
    raw.trim_start().starts_with(REMOTE_TRUST_SCHEME_PREFIX)
}

/// Validates and builds a canonical Remote Workspace Trust URI.
pub fn build_remote_trust_uri(
    scheme: &str,
    authority: &str,
    remote_path: &str,
) -> DcResult<String> {
    let clean_scheme = validate_remote_scheme(scheme)?;
    let clean_authority = validate_remote_authority(authority)?;
    let clean_path = normalize_remote_uri_path(remote_path)?;
    if clean_path == "/" {
        Ok(format!(
            "{REMOTE_TRUST_SCHEME_PREFIX}{clean_scheme}/{clean_authority}"
        ))
    } else {
        Ok(format!(
            "{REMOTE_TRUST_SCHEME_PREFIX}{clean_scheme}/{clean_authority}{clean_path}"
        ))
    }
}

/// Parses and canonicalizes a `remote://<scheme>/<authority>[/<path>]` trust URI.
pub fn normalize_remote_trust_uri(raw: &str) -> DcResult<String> {
    let trimmed = raw.trim();
    if trimmed.contains('\0') || trimmed.chars().any(|c| c.is_control()) {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Remote workspace trust URI must not contain control characters",
        ));
    }
    let rest = trimmed
        .strip_prefix(REMOTE_TRUST_SCHEME_PREFIX)
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidPath,
                "Remote workspace trust URI must start with remote://",
            )
        })?;

    let mut parts = rest.splitn(3, '/');
    let scheme = parts.next().unwrap_or("");
    let authority = parts.next().unwrap_or("");
    let tail = parts.next().unwrap_or("");
    let path_str = if tail.is_empty() {
        "/".to_string()
    } else {
        format!("/{tail}")
    };

    build_remote_trust_uri(scheme, authority, &path_str)
}

/// Returns `true` when both `candidate` and `ancestor` are valid `remote://` URIs sharing the
/// exact same `(scheme, authority)` and `candidate` is equal to or inside `ancestor`.
pub fn remote_trust_uri_is_same_or_descendant(candidate: &str, ancestor: &str) -> bool {
    let Ok(cand) = normalize_remote_trust_uri(candidate) else {
        return false;
    };
    let Ok(anc) = normalize_remote_trust_uri(ancestor) else {
        return false;
    };
    let Some((c_scheme, c_auth, c_path)) = split_canonical_remote_uri(&cand) else {
        return false;
    };
    let Some((a_scheme, a_auth, a_path)) = split_canonical_remote_uri(&anc) else {
        return false;
    };
    if c_scheme != a_scheme || c_auth != a_auth {
        return false;
    }
    if a_path.is_empty() {
        return true;
    }
    if c_path == a_path {
        return true;
    }
    c_path
        .strip_prefix(a_path)
        .is_some_and(|rest| rest.starts_with('/'))
}

fn split_canonical_remote_uri(canonical: &str) -> Option<(&str, &str, &str)> {
    let rest = canonical.strip_prefix(REMOTE_TRUST_SCHEME_PREFIX)?;
    let (scheme, after_scheme) = rest.split_once('/')?;
    match after_scheme.split_once('/') {
        Some((auth, path)) => Some((scheme, auth, path)),
        None => Some((scheme, after_scheme, "")),
    }
}

fn validate_remote_scheme(scheme: &str) -> DcResult<&'static str> {
    match scheme.trim().to_ascii_lowercase().as_str() {
        "ssh" => Ok("ssh"),
        "devcontainer" => Ok("devcontainer"),
        "wsl" => Ok("wsl"),
        "direct" => Ok("direct"),
        other => Err(DcError::new(
            DcErrorCode::InvalidPath,
            format!(
                "Unsupported remote trust URI scheme '{other}' (expected ssh, devcontainer, wsl, or direct)"
            ),
        )),
    }
}

fn validate_remote_authority(authority: &str) -> DcResult<String> {
    let trimmed = authority.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Remote workspace trust URI authority must not be empty",
        ));
    }
    if trimmed.starts_with('-')
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            format!("Invalid remote workspace trust authority '{trimmed}'"),
        ));
    }
    Ok(trimmed.to_string())
}

fn normalize_remote_uri_path(raw_path: &str) -> DcResult<String> {
    let unified = raw_path.trim().replace('\\', "/");
    if unified.contains('\0') || unified.chars().any(|c| c.is_control()) {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Remote workspace path must not contain control characters",
        ));
    }
    if unified.is_empty() || unified == "/" {
        return Ok("/".to_string());
    }
    let mut segments: Vec<&str> = Vec::new();
    for seg in unified.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                return Err(DcError::new(
                    DcErrorCode::InvalidPath,
                    "Remote workspace trust URI must not contain parent traversal ('..') segments",
                ));
            }
            normal => segments.push(normal),
        }
    }
    if segments.is_empty() {
        Ok("/".to_string())
    } else {
        Ok(format!("/{}", segments.join("/")))
    }
}

/// Normalizes a trust path string: strips Windows verbatim UNC prefixes (`\\?\` / `//?/`),
/// normalizes separators, and applies case-folding when `case_insensitive` is `true` (Windows).
/// Remote URIs (`remote://...`) are normalized case-sensitively via [`normalize_remote_trust_uri`].
pub fn normalize_trust_path_str(raw: &str, case_insensitive: bool) -> String {
    if is_remote_trust_uri(raw)
        && let Ok(norm) = normalize_remote_trust_uri(raw)
    {
        return norm;
    }
    let mut s = raw.replace('\\', "/");
    if let Some(rest) = s
        .strip_prefix("//?/UNC/")
        .or_else(|| s.strip_prefix("//?/unc/"))
    {
        s = format!("//{rest}");
    } else if let Some(rest) = s.strip_prefix("//?/") {
        s = rest.to_string();
    }
    let trimmed = s.trim_end_matches('/');
    let out = if trimmed.is_empty() {
        "/".to_string()
    } else {
        trimmed.to_string()
    };
    if case_insensitive {
        out.to_ascii_lowercase()
    } else {
        out
    }
}

/// Returns `true` if `candidate` is the same path or a descendant of `ancestor`.
/// Handles both local filesystem paths and canonical `remote://` trust URIs cleanly.
pub fn trust_path_is_same_or_descendant(candidate: &str, ancestor: &str) -> bool {
    if is_remote_trust_uri(candidate) || is_remote_trust_uri(ancestor) {
        return remote_trust_uri_is_same_or_descendant(candidate, ancestor);
    }
    let cand_norm = normalize_trust_path_str(candidate, cfg!(windows));
    let anc_norm = normalize_trust_path_str(ancestor, cfg!(windows));
    if cand_norm.split('/').any(|seg| seg == "..") || anc_norm.split('/').any(|seg| seg == "..") {
        return false;
    }
    let anc = anc_norm.trim_end_matches('/');
    if anc.is_empty() {
        return cand_norm.starts_with('/');
    }
    cand_norm == anc
        || cand_norm
            .strip_prefix(anc)
            .is_some_and(|rest| rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::{
        TrustDecision, TrustPromptState, is_path_trusted, require_trusted_workspace_in,
        revoke_trust, trust_folder, workspace_trust_decision, workspace_trust_prompt_state,
    };
    use std::path::Path;
    use tempfile::TempDir;

    #[test]
    fn canonicalizes_ssh_devcontainer_wsl_and_direct_uris() {
        assert_eq!(
            build_remote_trust_uri("ssh", "prod-box", "/srv/app/").expect("ssh uri"),
            "remote://ssh/prod-box/srv/app"
        );
        assert_eq!(
            build_remote_trust_uri("devcontainer", "dc-rust-1", "/workspaces/demo")
                .expect("devcontainer uri"),
            "remote://devcontainer/dc-rust-1/workspaces/demo"
        );
        assert_eq!(
            build_remote_trust_uri("wsl", "Ubuntu-24.04", "/home/dev/proj").expect("wsl uri"),
            "remote://wsl/Ubuntu-24.04/home/dev/proj"
        );
        assert_eq!(
            build_remote_trust_uri("ssh", "prod-box", "/").expect("ssh root"),
            "remote://ssh/prod-box"
        );
        assert_eq!(
            normalize_remote_trust_uri("remote://ssh/prod-box/./srv//app/").expect("norm"),
            "remote://ssh/prod-box/srv/app"
        );
    }

    #[test]
    fn rejects_traversal_bad_scheme_and_option_injection_authorities() {
        assert!(normalize_remote_trust_uri("remote://ssh/host/a/../b").is_err());
        assert!(normalize_remote_trust_uri("remote://ftp/host/srv").is_err());
        assert!(normalize_remote_trust_uri("remote://ssh/-oProxyCommand=x/srv").is_err());
        assert!(normalize_remote_trust_uri("remote://ssh//srv").is_err());
        assert!(normalize_remote_trust_uri("remote://ssh/host with space/srv").is_err());
        assert!(normalize_remote_trust_uri("remote://ssh/host/srv\0bad").is_err());
    }

    #[test]
    fn isolates_remote_authorities_and_integrates_with_workspace_trust_store() {
        let cfg = TempDir::new().expect("cfg tempdir");
        let ssh_app = Path::new("remote://ssh/staging/srv/app");
        let ssh_sub = Path::new("remote://ssh/staging/srv/app/packages/ui");
        let ssh_sibling_host = Path::new("remote://ssh/staging2/srv/app");
        let ssh_other_host = Path::new("remote://ssh/prod/srv/app");
        let wsl_proj = Path::new("remote://wsl/Ubuntu-24.04/home/dev/app");

        let state = crate::security::load_workspace_trust(cfg.path()).expect("load empty");
        assert_eq!(
            workspace_trust_prompt_state(&state, ssh_app),
            TrustPromptState::Undecided
        );
        assert!(require_trusted_workspace_in(cfg.path(), ssh_app).is_err());

        // Trusting staging/srv/app inherits to subpaths on the same host only.
        let state = trust_folder(cfg.path(), ssh_app).expect("trust remote folder");
        assert!(is_path_trusted(&state, ssh_app));
        assert!(is_path_trusted(&state, ssh_sub));
        assert!(!is_path_trusted(&state, ssh_sibling_host));
        assert!(!is_path_trusted(&state, ssh_other_host));
        assert!(!is_path_trusted(&state, wsl_proj));
        assert!(require_trusted_workspace_in(cfg.path(), ssh_sub).is_ok());
        assert!(require_trusted_workspace_in(cfg.path(), ssh_other_host).is_err());

        // Revoking a subdirectory overrides its trusted remote parent.
        let state = revoke_trust(cfg.path(), ssh_sub).expect("revoke remote subdir");
        assert_eq!(
            workspace_trust_decision(&state, ssh_app),
            TrustDecision::Trusted
        );
        assert_eq!(
            workspace_trust_decision(&state, ssh_sub),
            TrustDecision::Restricted
        );
        assert_eq!(
            workspace_trust_prompt_state(&state, ssh_sub),
            TrustPromptState::Restricted
        );
    }

    #[test]
    fn local_root_trust_never_trusts_remote_targets() {
        let cfg = TempDir::new().expect("cfg tempdir");
        let state = trust_folder(cfg.path(), cfg.path()).expect("trust local dir");
        assert!(!is_path_trusted(
            &state,
            Path::new("remote://ssh/host/srv/app")
        ));
    }
}
