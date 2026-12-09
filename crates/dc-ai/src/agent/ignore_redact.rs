use super::*;

/// Parsed `.dcaiignore` exclusion rules protecting sensitive files from AI context.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AiIgnoreRules {
    patterns: Vec<IgnorePattern>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct IgnorePattern {
    pattern: String,
    negated: bool,
    dir_only: bool,
}

impl AiIgnoreRules {
    /// Parses `.dcaiignore` file content into matchable rules.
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

    /// Loads `<workspace_root>/.aiignore` and `<workspace_root>/.dcaiignore` if present;
    /// returns empty rules if neither exists.
    pub fn load_from_workspace(workspace_root: &Path) -> DcResult<Self> {
        let mut combined = String::new();
        for file_name in [AIIGNORE_FILE_NAME, DCAIIGNORE_FILE_NAME] {
            let ignore_path = workspace_root.join(file_name);
            if ignore_path.is_file() {
                let content = fs::read_to_string(&ignore_path)
                    .map_err(|err| DcError::from_io(err, &ignore_path))?;
                if !combined.is_empty() {
                    combined.push('\n');
                }
                combined.push_str(&content);
            }
        }
        if combined.is_empty() {
            return Ok(Self::default());
        }
        Ok(Self::parse(&combined))
    }

    /// Returns `true` if `relative_path` is excluded by the `.dcaiignore` rules.
    pub fn is_ignored(&self, relative_path: &str) -> bool {
        let normalized = normalize_rel_path_str(relative_path);
        if normalized.is_empty() {
            return false;
        }
        let mut ignored = false;
        for rule in &self.patterns {
            if rule_matches_path(rule, &normalized) {
                ignored = !rule.negated;
            }
        }
        ignored
    }
}

pub(super) fn rule_matches_path(rule: &IgnorePattern, normalized_path: &str) -> bool {
    if rule.dir_only {
        if normalized_path == rule.pattern
            || normalized_path
                .strip_prefix(&rule.pattern)
                .is_some_and(|rest| rest.starts_with('/'))
        {
            return true;
        }
        // Check any parent directory segment matches the pattern.
        let segments: Vec<&str> = normalized_path.split('/').collect();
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
        // Basename or any path segment match (gitignore semantics).
        if let Some(file_name) = normalized_path.rsplit('/').next()
            && glob_match(&rule.pattern, file_name)
        {
            return true;
        }
        for segment in normalized_path.split('/') {
            if glob_match(&rule.pattern, segment) {
                return true;
            }
        }
    }

    glob_match(&rule.pattern, normalized_path)
}

pub(crate) fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    glob_match_slice(&p, &t)
}

pub(super) fn glob_match_slice(pattern: &[char], text: &[char]) -> bool {
    // O(P * T) dynamic programming matcher to guarantee zero exponential ReDoS backtracking.
    let p_len = pattern.len();
    let t_len = text.len();
    let mut dp = vec![vec![false; t_len + 1]; p_len + 1];
    dp[p_len][t_len] = true;

    for pi in (0..p_len).rev() {
        let is_double_star = pi + 1 < p_len && pattern[pi] == '*' && pattern[pi + 1] == '*';
        if is_double_star {
            let next_pi = if pi + 2 < p_len && pattern[pi + 2] == '/' {
                pi + 3
            } else {
                pi + 2
            };
            // `**` (or `**/`) matches 0..=remaining characters in `text`.
            let mut suffix_any = false;
            for ti in (0..=t_len).rev() {
                if dp[next_pi][ti] {
                    suffix_any = true;
                }
                dp[pi][ti] = suffix_any;
            }
            continue;
        }

        match pattern[pi] {
            '*' => {
                // Single `*` matches zero or more non-'/' characters.
                for ti in (0..=t_len).rev() {
                    let match_empty = dp[pi + 1][ti];
                    let match_one = ti < t_len && text[ti] != '/' && dp[pi][ti + 1];
                    dp[pi][ti] = match_empty || match_one;
                }
            }
            '?' => {
                for ti in 0..t_len {
                    if text[ti] != '/' {
                        dp[pi][ti] = dp[pi + 1][ti + 1];
                    }
                }
            }
            ch => {
                for ti in 0..t_len {
                    if text[ti] == ch {
                        dp[pi][ti] = dp[pi + 1][ti + 1];
                    }
                }
            }
        }
    }

    dp[0][0]
}

/// Redacts AWS, GitHub, OpenAI, Anthropic, Google, Slack, generic bearer/key tokens,
/// and PEM private key blocks from `input`. Returns `(redacted_text, redaction_count)`.
pub fn redact_agent_secrets(input: &str) -> (String, usize) {
    let mut count = 0usize;

    // 1. Redact multi-line PEM private key blocks completely.
    let (after_pem, pem_count) = redact_pem_blocks(input);
    count = count.saturating_add(pem_count);

    // 2. Redact AWS access keys, GitHub tokens, OpenAI/Anthropic/Google/Slack tokens, and labeled secrets.
    let (after_tokens, token_count) = redact_structured_tokens(&after_pem);
    count = count.saturating_add(token_count);

    // 3. Pass through the base crate redactor as a final defense-in-depth layer.
    let final_text = redact_secrets_in_text(&after_tokens);
    if final_text != after_tokens {
        count = count.saturating_add(1);
    }

    (final_text, count)
}

pub(super) fn redact_pem_blocks(input: &str) -> (String, usize) {
    const BEGIN_PREFIX: &str = "-----BEGIN ";
    const PRIVATE_KEY_MARKER: &str = "PRIVATE KEY-----";
    const END_PREFIX: &str = "-----END ";

    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    let mut count = 0usize;

    while let Some(start_idx) = rest.find(BEGIN_PREFIX) {
        let candidate = &rest[start_idx..];
        let header_end = candidate.find('\n').unwrap_or(candidate.len());
        let header_line = &candidate[..header_end];

        if header_line.contains(PRIVATE_KEY_MARKER) {
            out.push_str(&rest[..start_idx]);
            out.push_str("[REDACTED_PEM_KEY]");
            count = count.saturating_add(1);

            if let Some(end_marker_pos) = candidate.find(END_PREFIX) {
                let after_end_prefix = &candidate[end_marker_pos..];
                let end_line_len = after_end_prefix
                    .find('\n')
                    .map(|idx| idx + 1)
                    .unwrap_or(after_end_prefix.len());
                rest = &after_end_prefix[end_line_len..];
            } else {
                // Unterminated PEM private key block: scrub remainder of text safely.
                rest = "";
            }
        } else {
            let advance = start_idx + BEGIN_PREFIX.len();
            out.push_str(&rest[..advance]);
            rest = &rest[advance..];
        }
    }
    out.push_str(rest);
    (out, count)
}

pub(super) fn redact_structured_tokens(input: &str) -> (String, usize) {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    let mut count = 0usize;

    while !rest.is_empty() {
        if let Some((prefix_len, after_prefix)) = match_extended_secret_prefix(rest) {
            out.push_str(&rest[..prefix_len]);
            let token_len = after_prefix
                .find(|c: char| {
                    c.is_whitespace() || matches!(c, '"' | '\'' | '&' | ',' | ';' | ')' | ']' | '}')
                })
                .unwrap_or(after_prefix.len());
            if token_len > 0 {
                out.push_str("[REDACTED]");
                count = count.saturating_add(1);
                rest = &after_prefix[token_len..];
            } else {
                rest = after_prefix;
            }
            continue;
        }

        if let Some(aws_len) = match_aws_access_key_id(rest) {
            out.push_str("[REDACTED]");
            count = count.saturating_add(1);
            rest = &rest[aws_len..];
            continue;
        }

        if let Some(ch) = rest.chars().next() {
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
        } else {
            break;
        }
    }

    (out, count)
}

pub(super) fn match_aws_access_key_id(text: &str) -> Option<usize> {
    if !(text.starts_with("AKIA") || text.starts_with("ASIA")) {
        return None;
    }
    let bytes = text.as_bytes();
    if bytes.len() < 20 {
        return None;
    }
    let is_key_chars = bytes[..20]
        .iter()
        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
    if !is_key_chars {
        return None;
    }
    if let Some(&next) = bytes.get(20)
        && (next.is_ascii_alphanumeric() || next == b'_')
    {
        return None;
    }
    Some(20)
}

pub(super) fn match_extended_secret_prefix(text: &str) -> Option<(usize, &str)> {
    const LABELED: &[&str] = &[
        "AWS_SECRET_ACCESS_KEY=",
        "aws_secret_access_key=",
        "OPENAI_API_KEY=",
        "ANTHROPIC_API_KEY=",
        "GITHUB_TOKEN=",
        "Bearer ",
        "bearer ",
        "x-api-key: ",
        "x-goog-api-key: ",
        "api_key=",
        "secret_key=",
        "key=",
    ];
    for prefix in LABELED {
        if let Some(after) = text.strip_prefix(prefix) {
            // Avoid double-redacting already redacted placeholders.
            if after.starts_with("[REDACTED]") {
                return None;
            }
            return Some((prefix.len(), after));
        }
    }

    const RAW_PREFIXES: &[&str] = &[
        "sk-ant-",
        "sk-proj-",
        "sk-live-",
        "sk-test-",
        "github_pat_",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "AIza",
        "xoxb-",
        "xoxp-",
        "xoxa-",
    ];
    for prefix in RAW_PREFIXES {
        if text.starts_with(prefix) {
            return Some((0, text));
        }
    }

    // Generic OpenAI-style `sk-` keys of length >= 12 characters.
    if text.starts_with("sk-") {
        let token_len = text
            .find(|c: char| {
                c.is_whitespace() || matches!(c, '"' | '\'' | '&' | ',' | ';' | ')' | ']' | '}')
            })
            .unwrap_or(text.len());
        if token_len >= 12 {
            return Some((0, text));
        }
    }

    None
}
