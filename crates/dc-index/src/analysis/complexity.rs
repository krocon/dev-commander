use crate::models::FunctionComplexityMetric;
use crate::parser::{count_brace_delta, rust_char_literal_end, strip_c_style_comments_line};
use regex::Regex;
use std::sync::OnceLock;

#[derive(Debug)]
struct RawFuncHeader {
    name: String,
    kind: String,
    start_line_idx: usize,
    param_count: u32,
}

pub(super) fn extract_brace_function_metrics(
    text: &str,
    is_rust: bool,
) -> Vec<FunctionComplexityMetric> {
    let mut stripped_lines = Vec::new();
    let mut in_block = false;
    for line in text.lines() {
        stripped_lines.push(strip_c_style_comments_line(line, &mut in_block, is_rust));
    }

    let mut results = Vec::new();
    let mut idx = 0usize;
    let total = stripped_lines.len();

    while idx < total {
        let trimmed = stripped_lines[idx].trim();
        let header = if is_rust {
            detect_rust_fn_header(trimmed, idx)
        } else {
            detect_ts_fn_header(trimmed, idx)
        };

        if let Some(hdr) = header {
            // Find opening brace `{` (may be on the same line or within next 6 lines for multi-line signatures).
            let mut body_start = idx;
            let mut found_open = false;
            let search_end = (idx + 8).min(total);
            for (look, line) in stripped_lines[idx..search_end].iter().enumerate() {
                let candidate = idx + look;
                if line.contains('{') {
                    body_start = candidate;
                    found_open = true;
                    break;
                }
                if line.trim_end().ends_with(';') {
                    break;
                }
            }

            if found_open {
                let mut depth: i32 = 0;
                let mut end_idx = body_start;
                for (j, line) in stripped_lines[body_start..].iter().enumerate() {
                    depth += count_brace_delta(line, is_rust);
                    end_idx = body_start + j;
                    if depth <= 0 {
                        break;
                    }
                }

                // Collect signature text from `idx..=body_start` for accurate multi-line param counts.
                let sig_joined = stripped_lines[idx..=body_start].join(" ");
                let param_count = count_function_params(&sig_joined, is_rust).max(hdr.param_count);

                let body_joined = stripped_lines[body_start..=end_idx].join("\n");
                let (cyclomatic, cognitive, max_nesting) =
                    compute_body_complexity(&body_joined, is_rust);

                let start_line = u32::try_from(hdr.start_line_idx + 1).unwrap_or(u32::MAX);
                let end_line = u32::try_from(end_idx + 1).unwrap_or(u32::MAX);
                let line_count = end_line.saturating_sub(start_line) + 1;

                results.push(FunctionComplexityMetric {
                    name: hdr.name,
                    kind: hdr.kind,
                    start_line,
                    end_line,
                    line_count,
                    param_count,
                    max_nesting,
                    cyclomatic_complexity: cyclomatic,
                    cognitive_complexity: cognitive,
                });

                idx = end_idx + 1;
                continue;
            }
        }
        idx += 1;
    }

    results
}

fn detect_rust_fn_header(trimmed: &str, line_idx: usize) -> Option<RawFuncHeader> {
    static RS_FN_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    let re = RS_FN_RE
        .get_or_init(|| {
            Regex::new(
                r"^(?:pub(?:\s*\([^)]*\))?\s+)?(?:default\s+)?(?:const\s+)?(?:async\s+)?(?:unsafe\s+)?(?:extern\s+\S+\s+)?fn\s+(?P<name>[A-Za-z_][A-Za-z0-9_]*)",
            )
        })
        .as_ref()
        .ok()?;
    let cap = re.captures(trimmed)?;
    let name = cap.name("name")?.as_str().to_string();
    let param_count = count_function_params(trimmed, true);
    Some(RawFuncHeader {
        name,
        kind: "function".to_string(),
        start_line_idx: line_idx,
        param_count,
    })
}

fn detect_ts_fn_header(trimmed: &str, line_idx: usize) -> Option<RawFuncHeader> {
    static TS_FN_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    static TS_ARROW_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();
    static TS_METHOD_RE: OnceLock<Result<Regex, regex::Error>> = OnceLock::new();

    if let Ok(re) = TS_FN_RE.get_or_init(|| {
        Regex::new(
            r"^(?:export\s+)?(?:default\s+)?(?:async\s+)?function\s*\*?\s*(?P<name>[A-Za-z_$][A-Za-z0-9_$]*)\s*(?:<[^>]*>)?\s*\(",
        )
    }) && let Some(cap) = re.captures(trimmed)
        && let Some(name) = cap.name("name")
    {
        return Some(RawFuncHeader {
            name: name.as_str().to_string(),
            kind: "function".to_string(),
            start_line_idx: line_idx,
            param_count: count_function_params(trimmed, false),
        });
    }

    if let Ok(re) = TS_ARROW_RE.get_or_init(|| {
        Regex::new(
            r"^(?:export\s+)?(?:const|let|var)\s+(?P<name>[A-Za-z_$][A-Za-z0-9_$]*)\s*(?::[^=]+)?=\s*(?:async\s+)?\([^)]*\)\s*(?::[^=]+)?=>\s*\{",
        )
    }) && let Some(cap) = re.captures(trimmed)
        && let Some(name) = cap.name("name")
    {
        return Some(RawFuncHeader {
            name: name.as_str().to_string(),
            kind: "arrow".to_string(),
            start_line_idx: line_idx,
            param_count: count_function_params(trimmed, false),
        });
    }

    if let Ok(re) = TS_METHOD_RE.get_or_init(|| {
        Regex::new(
            r"^(?:(?:public|private|protected|readonly|static|override|async|get|set)\s+)*(?P<name>[A-Za-z_$][A-Za-z0-9_$]*)\s*(?:<[^>]*>)?\s*\([^)]*\)\s*(?::[^{;]+)?\{",
        )
    }) && let Some(cap) = re.captures(trimmed)
        && let Some(name_m) = cap.name("name")
    {
        let name = name_m.as_str();
        if !matches!(
            name,
            "if" | "for" | "while" | "switch" | "catch" | "return" | "else" | "do" | "try"
        ) {
            return Some(RawFuncHeader {
                name: name.to_string(),
                kind: "method".to_string(),
                start_line_idx: line_idx,
                param_count: count_function_params(trimmed, false),
            });
        }
    }

    None
}

pub(super) fn count_function_params(signature: &str, is_rust: bool) -> u32 {
    let Some(open) = signature.find('(') else {
        return 0;
    };
    let mut depth = 0i32;
    let mut angle = 0i32;
    let mut bracket = 0i32;
    let mut brace = 0i32;
    let mut close = None;

    for (offset, ch) in signature[open..].char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(open + offset);
                    break;
                }
            }
            _ => {}
        }
    }

    let Some(close_idx) = close else {
        return 0;
    };
    let inner = signature[open + 1..close_idx].trim();
    if inner.is_empty() {
        return 0;
    }

    let mut params = Vec::new();
    let mut start = 0usize;
    let mut paren = 0i32;
    for (idx, ch) in inner.char_indices() {
        match ch {
            '(' => paren += 1,
            ')' => paren -= 1,
            '<' => angle += 1,
            '>' => angle = (angle - 1).max(0),
            '[' => bracket += 1,
            ']' => bracket -= 1,
            '{' => brace += 1,
            '}' => brace -= 1,
            ',' if paren == 0 && angle == 0 && bracket == 0 && brace == 0 => {
                params.push(inner[start..idx].trim());
                start = idx + 1;
            }
            _ => {}
        }
    }
    params.push(inner[start..].trim());

    let count = params
        .into_iter()
        .filter(|p| {
            if p.is_empty() {
                return false;
            }
            if is_rust {
                let compact: String = p.split_whitespace().collect::<Vec<_>>().join(" ");
                !matches!(
                    compact.as_str(),
                    "self" | "&self" | "&mut self" | "mut self"
                )
            } else {
                true
            }
        })
        .count();
    u32::try_from(count).unwrap_or(u32::MAX)
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum BodyToken {
    Word(String),
    Op(String),
    OpenBrace,
    CloseBrace,
    Punct(char),
}

fn tokenize_body(body: &str, is_rust: bool) -> Vec<BodyToken> {
    let bytes = body.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut tokens = Vec::new();

    while i < len {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Skip string literals
        if b == b'"' || (!is_rust && (b == b'\'' || b == b'`')) {
            let quote = b;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if is_rust
            && b == b'\''
            && let Some(end) = rust_char_literal_end(bytes, i)
        {
            i = end;
            continue;
        }
        // Multi-char operators
        if i + 1 < len {
            let two = &bytes[i..i + 2];
            if matches!(two, b"&&" | b"||" | b"??" | b"=>" | b"?." | b"?:") {
                if let Ok(s) = std::str::from_utf8(two) {
                    tokens.push(BodyToken::Op(s.to_string()));
                }
                i += 2;
                continue;
            }
        }
        if b == b'{' {
            tokens.push(BodyToken::OpenBrace);
            i += 1;
            continue;
        }
        if b == b'}' {
            tokens.push(BodyToken::CloseBrace);
            i += 1;
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' || (!is_rust && b == b'$') {
            let start = i;
            i += 1;
            while i < len
                && (bytes[i].is_ascii_alphanumeric()
                    || bytes[i] == b'_'
                    || (!is_rust && bytes[i] == b'$'))
            {
                i += 1;
            }
            if let Ok(word) = std::str::from_utf8(&bytes[start..i]) {
                tokens.push(BodyToken::Word(word.to_string()));
            }
            continue;
        }
        tokens.push(BodyToken::Punct(b as char));
        i += 1;
    }

    tokens
}

fn compute_body_complexity(body: &str, is_rust: bool) -> (u32, u32, u32) {
    let tokens = tokenize_body(body, is_rust);
    let mut cyclomatic: u32 = 1;
    let mut cognitive: u32 = 0;
    let mut max_nesting: u32 = 0;

    // Stack of booleans: `true` if that brace opened a control-flow block (which raises nesting),
    // `false` for function root or plain object/struct/match-arm blocks.
    let mut brace_stack: Vec<bool> = Vec::new();
    let mut match_brace_depths: Vec<usize> = Vec::new();
    let mut nesting: u32 = 0;
    let mut pending_control_block = false;
    let mut pending_match_block = false;
    let mut last_logical_op: Option<&str> = None;

    for (idx, tok) in tokens.iter().enumerate() {
        let prev = idx.checked_sub(1).and_then(|p| tokens.get(p));
        let next = tokens.get(idx + 1);

        match tok {
            BodyToken::Word(w) => match w.as_str() {
                "if" => {
                    let is_else_if = matches!(prev, Some(BodyToken::Word(pw)) if pw == "else");
                    cyclomatic += 1;
                    if is_else_if {
                        cognitive += 1;
                    } else {
                        cognitive += 1 + nesting;
                    }
                    pending_control_block = true;
                    last_logical_op = None;
                }
                "else" => {
                    let followed_by_if = matches!(next, Some(BodyToken::Word(nw)) if nw == "if");
                    if !followed_by_if {
                        cognitive += 1;
                        pending_control_block = true;
                    }
                    last_logical_op = None;
                }
                "for" | "while" | "loop" | "catch" => {
                    cyclomatic += 1;
                    cognitive += 1 + nesting;
                    pending_control_block = true;
                    last_logical_op = None;
                }
                "switch" => {
                    cognitive += 1 + nesting;
                    pending_control_block = true;
                    last_logical_op = None;
                }
                "match" if is_rust => {
                    cognitive += 1 + nesting;
                    pending_control_block = true;
                    pending_match_block = true;
                    last_logical_op = None;
                }
                "case" if !is_rust => {
                    cyclomatic += 1;
                    last_logical_op = None;
                }
                _ => {}
            },
            BodyToken::Op(op) => match op.as_str() {
                "&&" | "||" | "??" => {
                    cyclomatic += 1;
                    if last_logical_op != Some(op.as_str()) {
                        cognitive += 1;
                        last_logical_op = Some(op.as_str());
                    }
                }
                "=>" if is_rust => {
                    if match_brace_depths.last().copied() == Some(brace_stack.len()) {
                        let is_wildcard = matches!(prev, Some(BodyToken::Word(pw)) if pw == "_");
                        if !is_wildcard {
                            cyclomatic += 1;
                        }
                    }
                    last_logical_op = None;
                }
                _ => {
                    last_logical_op = None;
                }
            },
            BodyToken::Punct('?') if !is_rust => {
                // Ternary operator `?` (skip TS optional param/property like `foo?:`).
                let is_optional_type = matches!(next, Some(BodyToken::Punct(':')));
                if !is_optional_type {
                    cyclomatic += 1;
                    cognitive += 1 + nesting;
                }
                last_logical_op = None;
            }
            BodyToken::OpenBrace => {
                let is_root = brace_stack.is_empty();
                let raises_nesting = !is_root && pending_control_block;
                brace_stack.push(raises_nesting);
                if raises_nesting {
                    nesting += 1;
                    if nesting > max_nesting {
                        max_nesting = nesting;
                    }
                }
                if pending_match_block {
                    match_brace_depths.push(brace_stack.len());
                    pending_match_block = false;
                }
                pending_control_block = false;
                last_logical_op = None;
            }
            BodyToken::CloseBrace => {
                if match_brace_depths.last().copied() == Some(brace_stack.len()) {
                    match_brace_depths.pop();
                }
                if let Some(raised) = brace_stack.pop()
                    && raised
                {
                    nesting = nesting.saturating_sub(1);
                }
                last_logical_op = None;
            }
            BodyToken::Punct(';') | BodyToken::Punct(',') => {
                last_logical_op = None;
            }
            BodyToken::Punct(_) => {}
        }
    }

    (cyclomatic, cognitive, max_nesting)
}
