use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;

// ---------------------------------------------------------------------------
// Secret & Credential Detection + Redaction
// ---------------------------------------------------------------------------

/// Severity level shared across secret findings and dependency vulnerability reports.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ts_rs::TS,
)]
#[serde(rename_all = "camelCase")]
pub enum VulnerabilitySeverity {
    Low,
    Moderate,
    High,
    Critical,
}

/// Single potential secret or credential detected in source text.
///
/// `redacted_preview` NEVER contains the raw secret value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SecretFinding {
    pub file_path: String,
    pub line: usize,
    pub column: usize,
    pub rule_id: String,
    pub description: String,
    pub severity: VulnerabilitySeverity,
    pub redacted_preview: String,
}

struct SecretRule {
    id: &'static str,
    description: &'static str,
    severity: VulnerabilitySeverity,
    regex: fn() -> Option<&'static Regex>,
}

fn re_aws() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b").ok())
        .as_ref()
}

fn re_github() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"\b(?:gh[pous]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,})\b").ok()
    })
    .as_ref()
}
fn re_gitlab() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\bglpat-[A-Za-z0-9_-]{12,}\b").ok())
        .as_ref()
}
fn re_auth_header() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?i)\b(Authorization\s*:\s*(?:Bearer|Basic|token)\s+)([^\s"'<>]+)"#).ok()
    })
    .as_ref()
}

fn re_anthropic() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\bsk-ant-[A-Za-z0-9_-]{16,}\b").ok())
        .as_ref()
}

fn re_openai() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\bsk-(?:proj-)?[A-Za-z0-9_-]{20,}\b").ok())
        .as_ref()
}

fn re_google() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\bAIza[0-9A-Za-z_-]{35,}\b").ok())
        .as_ref()
}

fn re_stripe() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\bsk_live_[0-9A-Za-z]{16,}\b").ok())
        .as_ref()
}

fn re_slack() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\bxox[baprs]-[0-9A-Za-z-]{10,}\b").ok())
        .as_ref()
}

fn re_pem_header() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"-----BEGIN (?:RSA |EC |DSA |OPENSSH |PGP )?PRIVATE KEY-----").ok()
    })
    .as_ref()
}

fn re_pem_block() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?s)-----BEGIN (?:RSA |EC |DSA |OPENSSH |PGP )?PRIVATE KEY-----.*?-----END (?:RSA |EC |DSA |OPENSSH |PGP )?PRIVATE KEY-----",
        )
        .ok()
    })
    .as_ref()
}

fn re_basic_auth_url() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"(https?://)([^\s/:@"'<>]+:[^\s/@"'<>]+)(@[^\s"'<>]+)"#).ok())
        .as_ref()
}

fn re_high_entropy_assignment() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"(?i)\b[A-Z0-9_]*(?:SECRET|TOKEN|API_KEY|APIKEY|PASSWORD|PASSWD|PRIVATE_KEY|ACCESS_KEY|AUTH_KEY)[A-Z0-9_]*\s*[:=]\s*["']?([A-Za-z0-9+/=_-]{20,})["']?"#,
        )
        .ok()
    })
    .as_ref()
}

const SPECIFIC_SECRET_RULES: &[SecretRule] = &[
    SecretRule {
        id: "aws-access-key",
        description: "AWS Access Key ID detected",
        severity: VulnerabilitySeverity::Critical,
        regex: re_aws,
    },
    SecretRule {
        id: "github-pat",
        description: "GitHub Personal Access Token detected",
        severity: VulnerabilitySeverity::Critical,
        regex: re_github,
    },
    SecretRule {
        id: "gitlab-pat",
        description: "GitLab Personal Access Token detected",
        severity: VulnerabilitySeverity::Critical,
        regex: re_gitlab,
    },
    SecretRule {
        id: "anthropic-api-key",
        description: "Anthropic API key detected",
        severity: VulnerabilitySeverity::Critical,
        regex: re_anthropic,
    },
    SecretRule {
        id: "openai-api-key",
        description: "OpenAI API key detected",
        severity: VulnerabilitySeverity::Critical,
        regex: re_openai,
    },
    SecretRule {
        id: "google-api-key",
        description: "Google API key detected",
        severity: VulnerabilitySeverity::High,
        regex: re_google,
    },
    SecretRule {
        id: "stripe-live-key",
        description: "Stripe live secret key detected",
        severity: VulnerabilitySeverity::Critical,
        regex: re_stripe,
    },
    SecretRule {
        id: "slack-token",
        description: "Slack API token detected",
        severity: VulnerabilitySeverity::High,
        regex: re_slack,
    },
    SecretRule {
        id: "pem-private-key",
        description: "PEM private key material detected",
        severity: VulnerabilitySeverity::Critical,
        regex: re_pem_header,
    },
];

/// Scans `text` line-by-line for hardcoded secrets, tokens, PEM headers, Basic-Auth URLs, and
/// high-entropy credential assignments.
///
/// Honors `# dc-secret-ignore` (or `// dc-secret-ignore`) on the matching line or the immediately
/// preceding line. Returned findings NEVER expose raw secret values in `redacted_preview`.
pub fn scan_text_for_secrets(file_path: &str, text: &str) -> Vec<SecretFinding> {
    let mut findings = Vec::new();
    let lines: Vec<&str> = text.lines().collect();

    for (idx, line) in lines.iter().enumerate() {
        let prev_ignored = idx > 0 && line_has_ignore_directive(lines[idx - 1]);
        if prev_ignored || line_has_ignore_directive(line) {
            continue;
        }

        let line_no = idx + 1;
        let mut matched_ranges: Vec<(usize, usize)> = Vec::new();

        for rule in SPECIFIC_SECRET_RULES {
            let Some(regex) = (rule.regex)() else {
                continue;
            };
            for m in regex.find_iter(line) {
                if overlaps_any(m.start(), m.end(), &matched_ranges) {
                    continue;
                }
                matched_ranges.push((m.start(), m.end()));
                let preview = if rule.id == "pem-private-key" {
                    "[REDACTED:pem-private-key]".to_string()
                } else {
                    make_redacted_preview(m.as_str())
                };
                findings.push(SecretFinding {
                    file_path: file_path.to_string(),
                    line: line_no,
                    column: line[..m.start()].chars().count() + 1,
                    rule_id: rule.id.to_string(),
                    description: rule.description.to_string(),
                    severity: rule.severity,
                    redacted_preview: preview,
                });
            }
        }

        if let Some(re) = re_basic_auth_url() {
            for caps in re.captures_iter(line) {
                let Some(full) = caps.get(0) else {
                    continue;
                };
                let Some(creds) = caps.get(2) else {
                    continue;
                };
                if creds.as_str().contains("${") || creds.as_str().contains("[REDACTED]") {
                    continue;
                }
                if overlaps_any(full.start(), full.end(), &matched_ranges) {
                    continue;
                }
                matched_ranges.push((full.start(), full.end()));
                let scheme = caps.get(1).map_or("https://", |m| m.as_str());
                let host = caps.get(3).map_or("@host", |m| m.as_str());
                findings.push(SecretFinding {
                    file_path: file_path.to_string(),
                    line: line_no,
                    column: line[..full.start()].chars().count() + 1,
                    rule_id: "basic-auth-url".to_string(),
                    description: "Credentials embedded in Basic-Auth URL detected".to_string(),
                    severity: VulnerabilitySeverity::High,
                    redacted_preview: format!("{scheme}[REDACTED]{host}"),
                });
            }
        }

        if let Some(re) = re_high_entropy_assignment() {
            for caps in re.captures_iter(line) {
                let Some(val) = caps.get(1) else {
                    continue;
                };
                if overlaps_any(val.start(), val.end(), &matched_ranges) {
                    continue;
                }
                if shannon_entropy(val.as_str()) < 3.4 {
                    continue;
                }
                matched_ranges.push((val.start(), val.end()));
                findings.push(SecretFinding {
                    file_path: file_path.to_string(),
                    line: line_no,
                    column: line[..val.start()].chars().count() + 1,
                    rule_id: "high-entropy-secret".to_string(),
                    description: "High-entropy secret assignment detected".to_string(),
                    severity: VulnerabilitySeverity::Moderate,
                    redacted_preview: make_redacted_preview(val.as_str()),
                });
            }
        }
    }

    findings
}

/// Redacts all detected secret tokens, PEM blocks, Basic-Auth credentials, and high-entropy
/// secret assignments from `text` so logs and diagnostics bundles never leak secrets.
pub fn redact_secrets_in_text(text: &str) -> String {
    let mut out = text.to_string();

    if let Some(re) = re_pem_block() {
        out = re.replace_all(&out, "[REDACTED:PRIVATE_KEY]").into_owned();
    }
    if let Some(re) = re_pem_header() {
        out = re.replace_all(&out, "[REDACTED:PRIVATE_KEY]").into_owned();
    }
    if let Some(re) = re_basic_auth_url() {
        out = re
            .replace_all(&out, |caps: &regex::Captures<'_>| {
                let scheme = caps.get(1).map_or("", |m| m.as_str());
                let creds = caps.get(2).map_or("", |m| m.as_str());
                let host = caps.get(3).map_or("", |m| m.as_str());
                if creds.contains("${") {
                    caps.get(0)
                        .map_or_else(String::new, |m| m.as_str().to_string())
                } else {
                    format!("{scheme}[REDACTED]{host}")
                }
            })
            .into_owned();
    }

    if let Some(re) = re_auth_header() {
        out = re.replace_all(&out, "${1}[REDACTED]").into_owned();
    }
    for rule in SPECIFIC_SECRET_RULES {
        if rule.id == "pem-private-key" {
            continue;
        }
        if let Some(re) = (rule.regex)() {
            out = re.replace_all(&out, "[REDACTED]").into_owned();
        }
    }

    if let Some(re) = re_high_entropy_assignment() {
        out = re
            .replace_all(&out, |caps: &regex::Captures<'_>| {
                let Some(full) = caps.get(0) else {
                    return String::new();
                };
                let Some(val) = caps.get(1) else {
                    return full.as_str().to_string();
                };
                if shannon_entropy(val.as_str()) < 3.4 {
                    return full.as_str().to_string();
                }
                let rel_start = val.start().saturating_sub(full.start());
                let rel_end = val.end().saturating_sub(full.start());
                let raw = full.as_str();
                format!("{}[REDACTED]{}", &raw[..rel_start], &raw[rel_end..])
            })
            .into_owned();
    }

    out
}

/// Honors `dc-secret-ignore` ONLY when it appears inside a comment (`//`, `#`, `/*`, `--`, `<!--`)
/// outside of string literals so code/strings containing the token cannot suppress secret scanning.
fn line_has_ignore_directive(line: &str) -> bool {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    let mut in_backtick = false;

    while i < len {
        let b = bytes[i];
        if in_single {
            if b == b'\\' && i + 1 < len {
                i += 2;
                continue;
            }
            if b == b'\'' {
                in_single = false;
            }
            i += 1;
            continue;
        }
        if in_double {
            if b == b'\\' && i + 1 < len {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_double = false;
            }
            i += 1;
            continue;
        }
        if in_backtick {
            if b == b'\\' && i + 1 < len {
                i += 2;
                continue;
            }
            if b == b'`' {
                in_backtick = false;
            }
            i += 1;
            continue;
        }

        match b {
            b'\'' => {
                in_single = true;
                i += 1;
            }
            b'"' => {
                in_double = true;
                i += 1;
            }
            b'`' => {
                in_backtick = true;
                i += 1;
            }
            b'#' => {
                return line[i..].contains("dc-secret-ignore");
            }
            b'/' if i + 1 < len && (bytes[i + 1] == b'/' || bytes[i + 1] == b'*') => {
                return line[i..].contains("dc-secret-ignore");
            }
            b'-' if i + 1 < len && bytes[i + 1] == b'-' => {
                return line[i..].contains("dc-secret-ignore");
            }
            b'<' if line[i..].starts_with("<!--") => {
                return line[i..].contains("dc-secret-ignore");
            }
            _ => i += 1,
        }
    }
    false
}

fn overlaps_any(start: usize, end: usize, ranges: &[(usize, usize)]) -> bool {
    ranges.iter().any(|&(s, e)| start < e && end > s)
}

fn make_redacted_preview(raw: &str) -> String {
    let prefix: String = raw.chars().take(4).collect();
    if raw.chars().count() >= 12 {
        format!("{prefix}...[REDACTED]")
    } else {
        "[REDACTED]".to_string()
    }
}

fn shannon_entropy(input: &str) -> f64 {
    let total = input.chars().count();
    if total == 0 {
        return 0.0;
    }
    let mut freq: HashMap<char, usize> = HashMap::new();
    for ch in input.chars() {
        *freq.entry(ch).or_insert(0) += 1;
    }
    let len = total as f64;
    let mut entropy = 0.0;
    for count in freq.values() {
        let p = (*count as f64) / len;
        if p > 0.0 {
            entropy -= p * p.log2();
        }
    }
    entropy
}
