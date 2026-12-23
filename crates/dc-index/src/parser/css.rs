use crate::models::CssVariableRecord;
use regex::Regex;
use std::sync::OnceLock;

/// Extracts CSS custom property (`--name: value;`) declarations from CSS/SCSS files.
pub fn extract_css_variables(rel_path: &str, language: &str, text: &str) -> Vec<CssVariableRecord> {
    if language != "css" && language != "scss" {
        return Vec::new();
    }
    static CSS_VAR_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    let Ok(var_re) = CSS_VAR_RE.get_or_init(|| Regex::new(r"(--[A-Za-z0-9_-]+)\s*:\s*([^;{}]+)"))
    else {
        return Vec::new();
    };

    let mut out = Vec::new();
    let mut in_block_comment = false;
    let mut selector_stack: Vec<String> = Vec::new();
    let mut pending_selector = String::new();

    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = u32::try_from(idx + 1).unwrap_or(u32::MAX);
        let cleaned = strip_css_comments_line(raw_line, &mut in_block_comment);
        let trimmed = cleaned.trim();
        if trimmed.is_empty() {
            continue;
        }

        if let Some(cap) = var_re.captures(trimmed) {
            let name = cap.get(1).map(|m| m.as_str()).unwrap_or("").to_string();
            let value = cap
                .get(2)
                .map(|m| m.as_str().trim())
                .unwrap_or("")
                .to_string();
            if !name.is_empty() && !value.is_empty() {
                let selector = selector_stack.last().cloned().filter(|s| !s.is_empty());
                out.push(CssVariableRecord {
                    name,
                    value,
                    rel_path: rel_path.to_string(),
                    line: line_no,
                    selector,
                });
            }
        }

        for ch in trimmed.chars() {
            match ch {
                '{' => {
                    let sel = pending_selector.trim().to_string();
                    selector_stack.push(sel);
                    pending_selector.clear();
                }
                '}' => {
                    selector_stack.pop();
                    pending_selector.clear();
                }
                ';' => {
                    pending_selector.clear();
                }
                _ => {
                    pending_selector.push(ch);
                }
            }
        }
        if !pending_selector.is_empty() {
            pending_selector.push(' ');
        }
    }

    out
}

fn strip_css_comments_line(line: &str, in_block_comment: &mut bool) -> String {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut out = String::with_capacity(len);
    while i < len {
        if *in_block_comment {
            if i + 1 < len && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                *in_block_comment = false;
                i += 2;
            } else {
                i += 1;
            }
        } else if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            *in_block_comment = true;
            i += 2;
        } else if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            break;
        } else if let Some(ch) = line[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}
