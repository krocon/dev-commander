use crate::error::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;

// ---------------------------------------------------------------------------
// .env & Environment Profile Manager
// ---------------------------------------------------------------------------

const MASKED_SECRET_VALUE: &str = "******";

/// Single parsed key-value entry from a `.env` file with automatic secret masking metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct EnvVarEntry {
    pub key: String,
    pub value: String,
    pub display_value: String,
    pub is_secret: bool,
    pub line: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub comment: Option<String>,
}

/// Named environment variable profile backed by a `.env*` file or custom user configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct EnvProfile {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub source_file: Option<String>,
    pub entries: Vec<EnvVarEntry>,
}

/// Diagnostic diff comparing an active `.env` entry list against `.env.example`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvDiffReport {
    pub missing_keys: Vec<String>,
    pub extra_keys: Vec<String>,
    pub empty_keys: Vec<String>,
}

/// Parses `.env` content supporting comments, `export ` prefixes, single/double quotes, multiline
/// values, `${VAR}` / `${VAR:-default}` variable expansion, and automatic secret masking.
pub fn parse_dotenv_file(content: &str) -> Vec<EnvVarEntry> {
    let normalized = content.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut entries = Vec::new();
    let mut resolved_vars: HashMap<String, String> = HashMap::new();

    let mut idx = 0usize;
    while idx < lines.len() {
        let start_line = idx + 1;
        let raw_line = lines[idx];
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            idx += 1;
            continue;
        }

        let after_export = trimmed
            .strip_prefix("export ")
            .or_else(|| trimmed.strip_prefix("export\t"))
            .unwrap_or(trimmed)
            .trim_start();

        let Some((raw_key, raw_val_part)) = after_export.split_once('=') else {
            idx += 1;
            continue;
        };

        let key = raw_key.trim().to_string();
        if key.is_empty() || !is_valid_env_key(&key) {
            idx += 1;
            continue;
        }

        let val_start = raw_val_part.trim_start();
        let (value, comment) = if let Some(rest) = val_start.strip_prefix('"') {
            let (raw_quoted, inline_comment, consumed_until) =
                collect_quoted_value(rest, '"', &lines, idx, true);
            idx = consumed_until;
            let unescaped = unescape_double_quoted(&raw_quoted);
            (expand_env_vars(&unescaped, &resolved_vars), inline_comment)
        } else if let Some(rest) = val_start.strip_prefix('\'') {
            let (raw_quoted, inline_comment, consumed_until) =
                collect_quoted_value(rest, '\'', &lines, idx, false);
            idx = consumed_until;
            (raw_quoted, inline_comment)
        } else {
            let (unquoted, inline_comment) = split_unquoted_and_comment(val_start);
            (expand_env_vars(unquoted, &resolved_vars), inline_comment)
        };

        let is_secret = is_secret_env_key(&key);
        let display_value = if is_secret {
            MASKED_SECRET_VALUE.to_string()
        } else {
            value.clone()
        };

        resolved_vars.insert(key.clone(), value.clone());
        entries.push(EnvVarEntry {
            key,
            value,
            display_value,
            is_secret,
            line: start_line,
            comment,
        });

        idx += 1;
    }

    entries
}

/// Compares `actual` `.env` entries against `example` (`.env.example`) entries.
pub fn diff_env_against_example(actual: &[EnvVarEntry], example: &[EnvVarEntry]) -> EnvDiffReport {
    let actual_map: HashMap<&str, &str> = actual
        .iter()
        .map(|e| (e.key.as_str(), e.value.as_str()))
        .collect();
    let example_keys: HashSet<&str> = example.iter().map(|e| e.key.as_str()).collect();

    let mut missing_keys = Vec::new();
    let mut empty_keys = Vec::new();
    for ex in example {
        match actual_map.get(ex.key.as_str()) {
            None => missing_keys.push(ex.key.clone()),
            Some(val) if val.trim().is_empty() => empty_keys.push(ex.key.clone()),
            Some(_) => {}
        }
    }

    let mut extra_keys: Vec<String> = actual
        .iter()
        .filter(|e| !example_keys.contains(e.key.as_str()))
        .map(|e| e.key.clone())
        .collect();

    missing_keys.sort();
    missing_keys.dedup();
    empty_keys.sort();
    empty_keys.dedup();
    extra_keys.sort();
    extra_keys.dedup();

    EnvDiffReport {
        missing_keys,
        extra_keys,
        empty_keys,
    }
}

/// Discovers standard `.env*` files directly inside `root` and parses them into `EnvProfile`s.
pub fn discover_env_files(root: &Path) -> DcResult<Vec<EnvProfile>> {
    if !root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Workspace root is not a directory",
            root,
        ));
    }

    let candidates = [
        (".env", "Default (.env)"),
        (".env.local", "Local (.env.local)"),
        (".env.development", "Development (.env.development)"),
        (".env.test", "Test (.env.test)"),
        (".env.production", "Production (.env.production)"),
        (".env.example", "Example (.env.example)"),
    ];

    let mut profiles = Vec::new();
    for (file_name, label) in candidates {
        let path = root.join(file_name);
        if !path.is_file() {
            continue;
        }
        let raw = std::fs::read_to_string(&path).map_err(|err| DcError::from_io(err, &path))?;
        profiles.push(EnvProfile {
            name: label.to_string(),
            source_file: Some(file_name.to_string()),
            entries: parse_dotenv_file(&raw),
        });
    }
    Ok(profiles)
}

fn is_valid_env_key(key: &str) -> bool {
    let mut chars = key.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_secret_env_key(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    [
        "SECRET",
        "TOKEN",
        "KEY",
        "PASSWORD",
        "PASSWD",
        "PRIVATE",
        "CREDENTIAL",
    ]
    .iter()
    .any(|needle| upper.contains(needle))
}

fn collect_quoted_value(
    first_rest: &str,
    quote: char,
    lines: &[&str],
    start_idx: usize,
    allow_escape: bool,
) -> (String, Option<String>, usize) {
    let mut acc = String::new();
    let mut idx = start_idx;
    let mut slice = first_rest;

    loop {
        let mut escaped = false;
        for (byte_idx, ch) in slice.char_indices() {
            if allow_escape && escaped {
                acc.push('\\');
                acc.push(ch);
                escaped = false;
                continue;
            }
            if allow_escape && ch == '\\' {
                escaped = true;
                continue;
            }
            if ch == quote {
                let trailing = slice[byte_idx + ch.len_utf8()..].trim();
                let comment = trailing
                    .strip_prefix('#')
                    .map(|c| c.trim().to_string())
                    .filter(|c| !c.is_empty());
                return (acc, comment, idx);
            }
            acc.push(ch);
        }

        if allow_escape && escaped {
            acc.push('\\');
        }

        if idx + 1 >= lines.len() {
            return (acc, None, idx);
        }
        acc.push('\n');
        idx += 1;
        slice = lines[idx];
    }
}

fn split_unquoted_and_comment(raw: &str) -> (&str, Option<String>) {
    let bytes = raw.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'#' && (i == 0 || bytes[i - 1].is_ascii_whitespace()) {
            let val = raw[..i].trim();
            let comment = raw[i + 1..].trim();
            let comment_opt = (!comment.is_empty()).then(|| comment.to_string());
            return (val, comment_opt);
        }
    }
    (raw.trim(), None)
}

fn unescape_double_quoted(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('$') => out.push('$'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn expand_env_vars(raw: &str, vars: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '$' && chars.peek() == Some(&'{') {
            let _ = chars.next();
            let mut expr = String::new();
            let mut closed = false;
            for next_ch in chars.by_ref() {
                if next_ch == '}' {
                    closed = true;
                    break;
                }
                expr.push(next_ch);
            }
            if !closed {
                out.push_str("${");
                out.push_str(&expr);
                continue;
            }

            if let Some((var_name, default_val)) = expr.split_once(":-") {
                let replacement = vars
                    .get(var_name.trim())
                    .filter(|v| !v.is_empty())
                    .map(String::as_str)
                    .unwrap_or(default_val);
                out.push_str(replacement);
            } else if let Some(val) = vars.get(expr.trim()) {
                out.push_str(val);
            }
        } else {
            out.push(ch);
        }
    }

    out
}
