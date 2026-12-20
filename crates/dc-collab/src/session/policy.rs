use serde::{Deserialize, Serialize};

/// Server-side security policy controlling which workspace files may be shared with guests.
///
/// Built-in hard blocks (`.env`, `.env.*`, `*.pem`, `*.key`, `.git/config`, and path
/// traversal segments) cannot be disabled by custom patterns.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollabSecurityPolicy {
    #[serde(default)]
    pub extra_ignore_patterns: Vec<String>,
}

impl CollabSecurityPolicy {
    pub fn new(extra_ignore_patterns: Vec<String>) -> Self {
        Self {
            extra_ignore_patterns,
        }
    }

    /// Parses a `.dccollabignore` file (one glob pattern per line, `#` comments ignored).
    pub fn from_dccollabignore(content: &str) -> Self {
        let patterns = content
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(String::from)
            .collect();
        Self {
            extra_ignore_patterns: patterns,
        }
    }

    /// Checks whether `rel_path` is permitted for sharing with collaboration guests.
    pub fn is_file_allowed(&self, rel_path: &str) -> bool {
        is_file_allowed_for_collab(rel_path, &self.extra_ignore_patterns)
    }
}

/// Determines whether a workspace-relative file path may be shared with collaboration guests.
///
/// Hard-blocks `.env`, `.env.*`, `*.pem`, `*.key`, `.git/config`, path traversal (`..`),
/// and any custom `.dccollabignore` glob pattern.
pub fn is_file_allowed_for_collab(rel_path: &str, extra_ignore_patterns: &[String]) -> bool {
    let normalized = normalize_collab_path(rel_path);
    if normalized.is_empty() {
        return false;
    }

    // Reject path traversal or null bytes.
    if normalized.contains('\0') || normalized.split('/').any(|seg| seg == "..") {
        return false;
    }

    let lower_path = normalized.to_ascii_lowercase();
    let file_name = lower_path.rsplit('/').next().unwrap_or(&lower_path);

    // Non-overridable built-in secret exclusions.
    if file_name == ".env" || file_name.starts_with(".env.") {
        return false;
    }
    if file_name.ends_with(".pem")
        || file_name.ends_with(".key")
        || file_name.ends_with(".p12")
        || file_name.ends_with(".pfx")
        || file_name.ends_with(".jks")
        || file_name.ends_with(".keystore")
    {
        return false;
    }
    if file_name == "id_rsa"
        || file_name.starts_with("id_rsa.")
        || file_name == "id_ed25519"
        || file_name.starts_with("id_ed25519.")
        || file_name == "id_ecdsa"
        || file_name.starts_with("id_ecdsa.")
        || file_name == "id_dsa"
        || file_name == ".npmrc"
        || file_name == ".netrc"
        || file_name == ".pypirc"
        || file_name == ".dockercfg"
        || file_name == "http-client.private.env.json"
        || file_name == ".dccollabignore"
        || file_name == ".dcaiignore"
        || file_name == ".aiignore"
    {
        return false;
    }
    if lower_path
        .split('/')
        .any(|seg| matches!(seg, ".git" | ".dc" | ".dev-commander"))
    {
        return false;
    }

    // Evaluate custom `.dccollabignore` glob patterns.
    for raw_pattern in extra_ignore_patterns {
        let pattern = raw_pattern.trim();
        if pattern.is_empty() || pattern.starts_with('#') {
            continue;
        }
        if collab_glob_matches(pattern, &normalized) {
            return false;
        }
    }

    true
}

pub(super) fn normalize_collab_path(raw: &str) -> String {
    let replaced = raw.trim().replace('\\', "/");
    let mut s = replaced.as_str();
    while let Some(rest) = s.strip_prefix("./") {
        s = rest;
    }
    s.trim_matches('/').to_string()
}

fn collab_glob_matches(pattern: &str, normalized_path: &str) -> bool {
    let raw_posix = pattern.trim().replace('\\', "/");
    let is_dir_prefix = raw_posix.ends_with('/');
    let pat = normalize_collab_path(&raw_posix).to_ascii_lowercase();
    if pat.is_empty() {
        return false;
    }
    let path_lower = normalized_path.to_ascii_lowercase();

    // Directory prefix pattern like `secrets/` or `infra/certs/`.
    if is_dir_prefix {
        return path_lower == pat
            || path_lower.starts_with(&format!("{pat}/"))
            || path_lower.contains(&format!("/{pat}/"));
    }

    // Basename/segment pattern when no `/` is present.
    if !pat.contains('/') {
        let file_name = path_lower.rsplit('/').next().unwrap_or(&path_lower);
        if glob_match_chars(&pat, file_name, false) {
            return true;
        }
        return path_lower
            .split('/')
            .any(|seg| glob_match_chars(&pat, seg, false));
    }

    glob_match_chars(&pat, &path_lower, true)
}

fn glob_match_chars(pattern: &str, text: &str, slash_aware: bool) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    glob_match_dp(&p, &t, slash_aware)
}

fn glob_match_dp(p: &[char], t: &[char], slash_aware: bool) -> bool {
    let n = p.len();
    let m = t.len();
    let mut dp = vec![vec![false; m + 1]; n + 1];
    dp[0][0] = true;

    for i in 1..=n {
        if p[i - 1] == '*' {
            dp[i][0] = dp[i - 1][0];
        } else if i >= 2 && p[i - 2] == '*' && p[i - 1] == '/' {
            // `**/` can match zero leading directories.
            if i >= 3 && p[i - 3] == '*' {
                dp[i][0] = dp[i - 3][0];
            }
        }
    }

    for i in 1..=n {
        let is_double_star = p[i - 1] == '*' && i < n && p[i] == '*';
        let prev_is_double_star = p[i - 1] == '*' && i >= 2 && p[i - 2] == '*';

        for j in 1..=m {
            if p[i - 1] == '*' {
                if !slash_aware || is_double_star || prev_is_double_star {
                    dp[i][j] = dp[i - 1][j] || dp[i][j - 1];
                } else if t[j - 1] == '/' {
                    dp[i][j] = dp[i - 1][j];
                } else {
                    dp[i][j] = dp[i - 1][j] || dp[i][j - 1];
                }
            } else if p[i - 1] == '?' {
                if !slash_aware || t[j - 1] != '/' {
                    dp[i][j] = dp[i - 1][j - 1];
                }
            } else if p[i - 1] == t[j - 1] {
                dp[i][j] = dp[i - 1][j - 1];
            }

            // Allow `**/` to match zero directory segments before `t[..j]`.
            if i >= 3 && p[i - 3] == '*' && p[i - 2] == '*' && p[i - 1] == '/' && dp[i - 3][j] {
                dp[i][j] = true;
            }
        }
    }

    dp[n][m]
}
