use super::{DetectedLink, DetectedLinkKind};

/// Detects clickable `https?://` URLs and file locations (`path:line[:col]` or `path(line,col)`).
pub fn detect_links(text: &str) -> Vec<DetectedLink> {
    let mut links = Vec::new();
    let url_links = detect_urls(text);
    let url_ranges: Vec<(usize, usize)> = url_links.iter().map(|l| (l.start, l.end)).collect();
    links.extend(url_links);

    for file_link in detect_file_links(text) {
        let overlaps_url = url_ranges
            .iter()
            .any(|&(u_start, u_end)| file_link.start < u_end && file_link.end > u_start);
        if !overlaps_url {
            links.push(file_link);
        }
    }

    links.sort_by_key(|link| link.start);
    links
}

fn detect_urls(text: &str) -> Vec<DetectedLink> {
    let mut results = Vec::new();
    let mut cursor = 0usize;

    while cursor < text.len() {
        let remainder = &text[cursor..];
        let next_https = remainder.find("https://");
        let next_http = remainder.find("http://");
        let rel_start = match (next_https, next_http) {
            (Some(a), Some(b)) => a.min(b),
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => break,
        };

        let start = cursor + rel_start;
        let tail = &text[start..];
        let mut end_rel = tail
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '`'))
            .unwrap_or(tail.len());

        // Trim common sentence punctuation from the tail of a URL.
        while end_rel > 0 {
            let last = tail[..end_rel].chars().next_back();
            let should_trim = matches!(last, Some('.' | ',' | ';' | ':' | ')' | ']' | '}' | '!'));
            if should_trim {
                if let Some(ch) = last {
                    end_rel -= ch.len_utf8();
                }
            } else {
                break;
            }
        }

        let end = start + end_rel;
        let url = &text[start..end];
        if url.len() > "http://".len() {
            results.push(DetectedLink {
                kind: DetectedLinkKind::Url,
                text: url.to_string(),
                target: url.to_string(),
                line: None,
                column: None,
                start,
                end,
            });
        }
        cursor = end.max(start + 1);
    }

    results
}

fn detect_file_links(text: &str) -> Vec<DetectedLink> {
    let mut results = Vec::new();
    let bytes = text.as_bytes();
    let mut idx = 0usize;

    while idx < bytes.len() {
        if is_token_delimiter(bytes[idx]) {
            idx += 1;
            continue;
        }
        let token_start = idx;
        while idx < bytes.len() && !is_token_delimiter(bytes[idx]) {
            idx += 1;
        }
        let token_end = idx;
        let raw_token = &text[token_start..token_end];
        if let Some((trimmed, lead_bytes)) = trim_token_wrappers(raw_token) {
            let start = token_start + lead_bytes;
            let end = start + trimmed.len();
            if let Some((target, line, column)) = parse_file_location(trimmed) {
                results.push(DetectedLink {
                    kind: DetectedLinkKind::File,
                    text: trimmed.to_string(),
                    target,
                    line: Some(line),
                    column,
                    start,
                    end,
                });
            }
        }
    }

    results
}

fn is_token_delimiter(b: u8) -> bool {
    b.is_ascii_whitespace() || matches!(b, b'"' | b'\'' | b'`' | b'<' | b'>' | b';')
}

fn trim_token_wrappers(token: &str) -> Option<(&str, usize)> {
    let mut start = 0usize;
    let mut end = token.len();

    while start < end {
        let ch = token[start..end].chars().next()?;
        if matches!(ch, '(' | '[' | '{') {
            start += ch.len_utf8();
        } else {
            break;
        }
    }

    // Do not strip a closing `)` that belongs to TypeScript `path(line,col)` syntax.
    while end > start {
        let slice = &token[start..end];
        let ch = slice.chars().next_back()?;
        let is_ts_paren = ch == ')' && has_ts_paren_location(slice);
        if !is_ts_paren && matches!(ch, ')' | ']' | '}' | ',' | '.' | ':') {
            end -= ch.len_utf8();
        } else {
            break;
        }
    }

    if start < end {
        Some((&token[start..end], start))
    } else {
        None
    }
}

fn has_ts_paren_location(s: &str) -> bool {
    let Some(inner) = s.strip_suffix(')') else {
        return false;
    };
    let Some(open_idx) = inner.rfind('(') else {
        return false;
    };
    let coords = &inner[open_idx + 1..];
    let Some((line_str, col_str)) = coords.split_once(',') else {
        return false;
    };
    !line_str.is_empty()
        && line_str.bytes().all(|b| b.is_ascii_digit())
        && !col_str.is_empty()
        && col_str.bytes().all(|b| b.is_ascii_digit())
}

fn parse_file_location(token: &str) -> Option<(String, u32, Option<u32>)> {
    if token.starts_with("http://") || token.starts_with("https://") {
        return None;
    }

    // Format 1: TypeScript `path/to/file.ts(45,12)`
    if let Some(inner) = token.strip_suffix(')')
        && let Some(open_idx) = inner.rfind('(')
    {
        let path_part = &inner[..open_idx];
        let coords = &inner[open_idx + 1..];
        if let Some((line_str, col_str)) = coords.split_once(',')
            && let (Ok(line), Ok(col)) = (line_str.parse::<u32>(), col_str.parse::<u32>())
            && line > 0
            && looks_like_file_path(path_part)
        {
            return Some((path_part.to_string(), line, Some(col)));
        }
    }

    // Format 2: `path/to/file.rs:42:13` or `path/to/file.ts:42`
    let (prefix, last_num) = split_trailing_colon_number(token)?;
    if let Some((path_part, line_num)) = split_trailing_colon_number(prefix)
        && line_num > 0
        && looks_like_file_path(path_part)
    {
        return Some((path_part.to_string(), line_num, Some(last_num)));
    }

    if last_num > 0 && looks_like_file_path(prefix) {
        return Some((prefix.to_string(), last_num, None));
    }

    None
}

fn split_trailing_colon_number(s: &str) -> Option<(&str, u32)> {
    let colon_idx = s.rfind(':')?;
    let num_str = &s[colon_idx + 1..];
    if num_str.is_empty() || !num_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let num = num_str.parse::<u32>().ok()?;
    Some((&s[..colon_idx], num))
}

fn looks_like_file_path(candidate: &str) -> bool {
    if candidate.is_empty() || candidate.len() > 512 {
        return false;
    }
    // Reject pure digits / timestamps like `12:34`
    if candidate
        .bytes()
        .all(|b| b.is_ascii_digit() || b == b':' || b == b'-')
    {
        return false;
    }
    let file_name = candidate.rsplit(['/', '\\']).next().unwrap_or(candidate);
    let Some((_, ext)) = file_name.rsplit_once('.') else {
        return false;
    };
    if ext.is_empty() || ext.len() > 10 || !ext.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return false;
    }
    // Require either a path separator or a known source/config extension.
    candidate.contains('/') || candidate.contains('\\') || is_common_code_extension(ext)
}

fn is_common_code_extension(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "rs" | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "mjs"
            | "cjs"
            | "html"
            | "css"
            | "scss"
            | "json"
            | "toml"
            | "md"
            | "yaml"
            | "yml"
            | "sql"
            | "py"
            | "go"
            | "sh"
            | "zsh"
            | "bash"
            | "xml"
            | "c"
            | "h"
            | "cpp"
            | "hpp"
            | "java"
            | "kt"
            | "swift"
            | "vue"
            | "svelte"
    )
}
