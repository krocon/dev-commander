//! Process-local, host-scoped Git HTTP authentication via `GIT_CONFIG_COUNT` and
//! `credential.<origin>.helper` (Prompt 035 Section 2.A.4).
//!
//! Security properties (verified against `git-config(1)` and `gitcredentials(7)`, Git >= 2.31):
//! 1. Credentials are NEVER placed in the clone URL, NEVER in `argv` (process list), NEVER in
//!    `GIT_CONFIG_VALUE_*`, and NEVER written to `.git/config`.
//! 2. `credential.<scheme>://<host>.helper = ""` resets any inherited user credential helpers for
//!    that origin so the selected account is authoritative and Git does not `store` our token into
//!    the user's global credential helper.
//! 3. The inline helper verifies `operation == get` AND exact `(protocol, host)` match on `stdin`
//!    before printing `username=...\npassword=...\nquit=1\n`.
//! 4. On HTTP redirects to a foreign host or port, `libcurl` strips Basic Auth by default and Git
//!    evaluates credentials for the new origin, failing both Git's config scope and the helper's
//!    `stdin` host check.

use std::process::Command;

use url::Url;

use super::models::{format_normalized_host_port, is_strict_loopback_host};

/// Static POSIX shell credential helper snippet (works with Unix `/bin/sh` and Git for Windows
/// bundled `sh.exe`). Contains ZERO secret material; reads secrets strictly from process env vars.
pub const GIT_CREDENTIAL_HELPER_SNIPPET: &str = concat!(
    "!f() { ",
    "[ \"$1\" = get ] || exit 0; ",
    "p=''; h=''; cr=$(printf '\\r'); ",
    "while IFS='=' read -r k v; do ",
    "v=${v%\"$cr\"}; ",
    "case \"$k\" in protocol) p=\"$v\" ;; host) h=\"$v\" ;; esac; ",
    "done; ",
    "if [ \"$p\" = \"$DC_GIT_CRED_PROTOCOL\" ] && [ \"$h\" = \"$DC_GIT_CRED_HOST\" ]; then ",
    "printf 'username=%s\\npassword=%s\\nquit=1\\n' \"$DC_GIT_CRED_USER\" \"$DC_GIT_CRED_TOKEN\"; ",
    "fi; ",
    "}; f"
);

/// Process-local HTTP(S) credentials for one authenticated `git clone` invocation.
#[derive(Clone)]
pub struct CloneHttpCredentials {
    /// `"https"` (or `"http"` strictly for loopback accounts).
    pub scheme: String,
    /// Lowercased normalized `host` or `host:port` (default port stripped).
    pub host: String,
    pub username: String,
    pub token: String,
}

impl std::fmt::Debug for CloneHttpCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CloneHttpCredentials")
            .field("scheme", &self.scheme)
            .field("host", &self.host)
            .field("username", &self.username)
            .field("token", &"[REDACTED]")
            .finish()
    }
}

/// Extracts `(scheme, normalized_host_port)` for an HTTP(S) clone URL without embedded userinfo.
/// Returns `None` for SSH, SCP, `file://`, `git://`, local paths, or URLs that already carry userinfo.
pub fn clone_url_origin(raw_url: &str) -> Option<(String, String)> {
    let parsed = Url::parse(raw_url.trim()).ok()?;
    let scheme = parsed.scheme().to_ascii_lowercase();
    if scheme != "https" && scheme != "http" {
        return None;
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    let host_port = format_normalized_host_port(&parsed)?;
    Some((scheme, host_port))
}

/// Enforces the strict host & scheme rule (Prompt 035 Section 2.A.4):
/// - `https://`: exact normalized `host[:port]` match required.
/// - `http://`: allowed ONLY when BOTH account and URL are `http` on strict loopback (`localhost`,
///   `127.0.0.0/8`, `::1`) with exact `host[:port]` match.
/// - Any other scheme or host mismatch returns `false` (clone proceeds unauthenticated).
pub fn credentials_match_url(creds: &CloneHttpCredentials, url: &str) -> bool {
    let Some((url_scheme, url_host)) = clone_url_origin(url) else {
        return false;
    };
    let cred_scheme = creds.scheme.to_ascii_lowercase();
    let cred_host = creds.host.to_ascii_lowercase();
    if url_scheme != cred_scheme || url_host != cred_host {
        return false;
    }
    match url_scheme.as_str() {
        "https" => true,
        "http" => is_strict_loopback_host(&url_host),
        _ => false,
    }
}

/// Builds the environment variable pairs injected into the `git clone` child process.
/// Preserves any existing `GIT_CONFIG_COUNT` entries by appending at `existing_config_count`.
pub fn build_git_credential_env(
    creds: &CloneHttpCredentials,
    existing_config_count: usize,
) -> Vec<(String, String)> {
    let scheme = creds.scheme.to_ascii_lowercase();
    let host = creds.host.to_ascii_lowercase();
    let helper_key = format!("credential.{scheme}://{host}.helper");
    let idx0 = existing_config_count;
    let idx1 = existing_config_count + 1;
    let new_count = existing_config_count + 2;

    vec![
        ("GIT_CONFIG_COUNT".to_string(), new_count.to_string()),
        (format!("GIT_CONFIG_KEY_{idx0}"), helper_key.clone()),
        (format!("GIT_CONFIG_VALUE_{idx0}"), String::new()),
        (format!("GIT_CONFIG_KEY_{idx1}"), helper_key),
        (
            format!("GIT_CONFIG_VALUE_{idx1}"),
            GIT_CREDENTIAL_HELPER_SNIPPET.to_string(),
        ),
        ("DC_GIT_CRED_PROTOCOL".to_string(), scheme),
        ("DC_GIT_CRED_HOST".to_string(), host),
        ("DC_GIT_CRED_USER".to_string(), creds.username.clone()),
        ("DC_GIT_CRED_TOKEN".to_string(), creds.token.clone()),
    ]
}

fn has_unsafe_credential_chars(value: &str) -> bool {
    value.is_empty()
        || value
            .chars()
            .any(|ch| matches!(ch, '\r' | '\n' | '\0') || ch.is_control())
}

/// Applies process-local, host-scoped credentials to `cmd` if and only if `creds` matches `url`
/// and both `username` and `token` are free of `\r`, `\n`, `\0`, and control characters.
/// Returns `true` when credentials were attached, `false` when declined.
pub fn apply_process_local_git_credentials(
    cmd: &mut Command,
    creds: &CloneHttpCredentials,
    url: &str,
) -> bool {
    if has_unsafe_credential_chars(&creds.username)
        || has_unsafe_credential_chars(&creds.token)
        || !credentials_match_url(creds, url)
    {
        return false;
    }
    let existing_count = std::env::var("GIT_CONFIG_COUNT")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(0);
    for (k, v) in build_git_credential_env(creds, existing_count) {
        cmd.env(k, v);
    }
    true
}
