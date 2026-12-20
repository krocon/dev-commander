use super::js_parser::push_unique_tag;
use crate::models::{TestFramework, TestNode, TestNodeKind, TestStatus, normalize_rel_path};
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq)]
enum RustTokenKind {
    Ident(String),
    Hash,
    Bang,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    LParen,
    RParen,
    Semi,
    ColonColon,
    Other(char),
}

#[derive(Debug, Clone)]
struct RustToken {
    kind: RustTokenKind,
    line: u32,
    column: u32,
}

fn tokenize_rust(source: &str) -> Vec<RustToken> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut line = 1u32;
    let mut col = 1u32;
    let mut tokens: Vec<RustToken> = Vec::new();

    while i < len {
        let b = bytes[i];

        // Newlines and whitespace
        if b == b'\n' {
            i += 1;
            line += 1;
            col = 1;
            continue;
        }
        if b == b'\r' {
            i += 1;
            if i < len && bytes[i] == b'\n' {
                i += 1;
            }
            line += 1;
            col = 1;
            continue;
        }
        if b.is_ascii_whitespace() {
            i += 1;
            col += 1;
            continue;
        }

        // Line comment //
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            i += 2;
            col += 2;
            while i < len && bytes[i] != b'\n' && bytes[i] != b'\r' {
                i += 1;
                col += 1;
            }
            continue;
        }

        // Nested block comments /* ... */
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let mut depth = 1u32;
            i += 2;
            col += 2;
            while i < len && depth > 0 {
                if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
                    depth += 1;
                    i += 2;
                    col += 2;
                } else if bytes[i] == b'*' && i + 1 < len && bytes[i + 1] == b'/' {
                    depth -= 1;
                    i += 2;
                    col += 2;
                } else if bytes[i] == b'\n' {
                    i += 1;
                    line += 1;
                    col = 1;
                } else {
                    i += 1;
                    col += 1;
                }
            }
            continue;
        }

        // Raw strings: r"...", r#"..."#, br#"..."#, cr#"..."#
        if let Some((next_i, next_line, next_col)) = try_skip_rust_raw_string(bytes, i, line, col) {
            i = next_i;
            line = next_line;
            col = next_col;
            continue;
        }

        // Normal string literal "..." (or b"..." / c"...")
        if b == b'"' || ((b == b'b' || b == b'c') && i + 1 < len && bytes[i + 1] == b'"') {
            if b != b'"' {
                i += 1;
                col += 1;
            }
            i += 1;
            col += 1;
            while i < len {
                let c = bytes[i];
                if c == b'\\' && i + 1 < len {
                    if bytes[i + 1] == b'\n' {
                        i += 2;
                        line += 1;
                        col = 1;
                    } else {
                        i += 2;
                        col += 2;
                    }
                    continue;
                }
                if c == b'"' {
                    i += 1;
                    col += 1;
                    break;
                }
                if c == b'\n' {
                    i += 1;
                    line += 1;
                    col = 1;
                } else {
                    i += 1;
                    col += 1;
                }
            }
            continue;
        }

        // Char literals ('a', '\n', '\u{...}') vs lifetimes ('a, 'static)
        if b == b'\'' || (b == b'b' && i + 1 < len && bytes[i + 1] == b'\'') {
            let quote_idx = if b == b'\'' { i } else { i + 1 };
            if let Some(after_char_lit) = try_skip_rust_char_literal(source, quote_idx) {
                col += (after_char_lit - i) as u32;
                i = after_char_lit;
                continue;
            }
            // Otherwise it is a lifetime (`'a` / `'static`); consume `'` as punctuation.
            tokens.push(RustToken {
                kind: RustTokenKind::Other('\''),
                line,
                column: col,
            });
            i += 1;
            col += 1;
            continue;
        }

        // Path separator ::
        if b == b':' && i + 1 < len && bytes[i + 1] == b':' {
            tokens.push(RustToken {
                kind: RustTokenKind::ColonColon,
                line,
                column: col,
            });
            i += 2;
            col += 2;
            continue;
        }

        // Identifiers (including raw identifiers r#ident)
        if b == b'r' && i + 2 < len && bytes[i + 1] == b'#' && is_rust_ident_start(bytes[i + 2]) {
            let start_line = line;
            let start_col = col;
            i += 2;
            col += 2;
            let start = i;
            while i < len && is_rust_ident_continue(bytes[i]) {
                i += 1;
                col += 1;
            }
            tokens.push(RustToken {
                kind: RustTokenKind::Ident(source[start..i].to_string()),
                line: start_line,
                column: start_col,
            });
            continue;
        }

        if is_rust_ident_start(b) {
            let start_line = line;
            let start_col = col;
            let start = i;
            i += 1;
            col += 1;
            while i < len && is_rust_ident_continue(bytes[i]) {
                i += 1;
                col += 1;
            }
            tokens.push(RustToken {
                kind: RustTokenKind::Ident(source[start..i].to_string()),
                line: start_line,
                column: start_col,
            });
            continue;
        }

        let start_line = line;
        let start_col = col;
        let Some(ch) = source[i..].chars().next() else {
            break;
        };
        let kind = match ch {
            '#' => RustTokenKind::Hash,
            '!' => RustTokenKind::Bang,
            '[' => RustTokenKind::LBracket,
            ']' => RustTokenKind::RBracket,
            '{' => RustTokenKind::LBrace,
            '}' => RustTokenKind::RBrace,
            '(' => RustTokenKind::LParen,
            ')' => RustTokenKind::RParen,
            ';' => RustTokenKind::Semi,
            other => RustTokenKind::Other(other),
        };
        tokens.push(RustToken {
            kind,
            line: start_line,
            column: start_col,
        });
        i += ch.len_utf8();
        col += 1;
    }

    tokens
}

fn is_rust_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_rust_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn try_skip_rust_raw_string(
    bytes: &[u8],
    start: usize,
    mut line: u32,
    mut col: u32,
) -> Option<(usize, u32, u32)> {
    let len = bytes.len();
    let mut j = start;
    if bytes[j] == b'b' || bytes[j] == b'c' {
        j += 1;
        if j >= len || bytes[j] != b'r' {
            return None;
        }
    } else if bytes[j] != b'r' {
        return None;
    }
    j += 1;
    let mut hashes = 0usize;
    while j < len && bytes[j] == b'#' {
        hashes += 1;
        j += 1;
    }
    if j >= len || bytes[j] != b'"' {
        return None;
    }
    j += 1;
    col += (j - start) as u32;

    while j < len {
        if bytes[j] == b'"' {
            let mut matched = 0usize;
            while matched < hashes && j + 1 + matched < len && bytes[j + 1 + matched] == b'#' {
                matched += 1;
            }
            if matched == hashes {
                let end = j + 1 + hashes;
                col += (1 + hashes) as u32;
                return Some((end, line, col));
            }
        }
        if bytes[j] == b'\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
        j += 1;
    }
    Some((len, line, col))
}

fn try_skip_rust_char_literal(source: &str, quote_idx: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    if quote_idx + 1 >= len {
        return None;
    }
    if bytes[quote_idx + 1] == b'\\' {
        // Escaped char literal like '\n', '\'', '\x7f', '\u{1234}'
        let mut j = quote_idx + 2;
        while j < len && bytes[j] != b'\n' && bytes[j] != b'\r' {
            if bytes[j] == b'\'' {
                return Some(j + 1);
            }
            j += 1;
        }
        return None;
    }
    let ch = source[quote_idx + 1..].chars().next()?;
    let close_idx = quote_idx + 1 + ch.len_utf8();
    if close_idx < len && bytes[close_idx] == b'\'' {
        Some(close_idx + 1)
    } else {
        None
    }
}

struct ActiveRustMod {
    name: String,
    line: u32,
    column: u32,
    inner_brace_depth: usize,
    children: Vec<TestNode>,
}

/// Statically parses a Rust source file into hierarchical `TestNode` trees (`mod` suites -> `fn` tests).
///
/// Recognizes `#[test]`, `#[tokio::test]`, `#[rstest]`, `#[async_std::test]`, `#[actix_rt::test]`,
/// `#[sqlx::test]`, `#[wasm_bindgen_test]`, `#[ignore]`, `#[should_panic]`, and nested `mod tests`.
/// `line` and `column` are 1-based positions of each `mod` or `fn` declaration.
pub fn parse_rust_tests(
    source: &str,
    file_path: &str,
    framework: TestFramework,
    module_prefix: Option<&str>,
) -> Vec<TestNode> {
    let normalized_file = normalize_rel_path(file_path);
    let tokens = tokenize_rust(source);
    let mut roots: Vec<TestNode> = Vec::new();
    let mut mod_stack: Vec<ActiveRustMod> = Vec::new();
    let mut pending_attrs: Vec<String> = Vec::new();
    let mut brace_depth = 0usize;
    let mut i = 0usize;

    while i < tokens.len() {
        match &tokens[i].kind {
            RustTokenKind::Hash => {
                // Skip inner attributes `#![...]`; parse outer attributes `#[...]`.
                if tokens.get(i + 1).map(|t| &t.kind) == Some(&RustTokenKind::Bang) {
                    if let Some(close) = find_matching_rust_bracket(&tokens, i + 2) {
                        i = close + 1;
                        continue;
                    }
                    i += 1;
                    continue;
                }
                if tokens.get(i + 1).map(|t| &t.kind) == Some(&RustTokenKind::LBracket)
                    && let Some(close) = find_matching_rust_bracket(&tokens, i + 1)
                {
                    if let Some(attr_path) = extract_rust_attr_path(&tokens[i + 2..close]) {
                        pending_attrs.push(attr_path);
                    }
                    i = close + 1;
                    continue;
                }
                i += 1;
            }
            RustTokenKind::LBrace => {
                brace_depth += 1;
                pending_attrs.clear();
                i += 1;
            }
            RustTokenKind::RBrace => {
                brace_depth = brace_depth.saturating_sub(1);
                pending_attrs.clear();
                while let Some(top) = mod_stack.last() {
                    if brace_depth < top.inner_brace_depth {
                        if let Some(finished) = mod_stack.pop()
                            && !finished.children.is_empty()
                        {
                            let full_name =
                                build_rust_full_name(module_prefix, &mod_stack, &finished.name);
                            let suite = TestNode {
                                id: format!("suite:{normalized_file}:{full_name}"),
                                label: finished.name,
                                full_name,
                                kind: TestNodeKind::Suite,
                                framework,
                                runner_id: None,
                                file_path: Some(normalized_file.clone()),
                                line: Some(finished.line),
                                column: Some(finished.column),
                                status: TestStatus::Pending,
                                duration_ms: None,
                                tags: Vec::new(),
                                failure: None,
                                children: finished.children,
                            };
                            if let Some(parent) = mod_stack.last_mut() {
                                parent.children.push(suite);
                            } else {
                                roots.push(suite);
                            }
                        }
                    } else {
                        break;
                    }
                }
                i += 1;
            }
            RustTokenKind::Ident(kw) if kw == "mod" => {
                let mod_line = tokens[i].line;
                let mod_col = tokens[i].column;
                pending_attrs.clear();
                if let Some(RustTokenKind::Ident(mod_name)) = tokens.get(i + 1).map(|t| &t.kind)
                    && tokens.get(i + 2).map(|t| &t.kind) == Some(&RustTokenKind::LBrace)
                {
                    brace_depth += 1;
                    mod_stack.push(ActiveRustMod {
                        name: mod_name.clone(),
                        line: mod_line,
                        column: mod_col,
                        inner_brace_depth: brace_depth,
                        children: Vec::new(),
                    });
                    i += 3;
                    continue;
                }
                i += 1;
            }
            RustTokenKind::Ident(kw) if kw == "fn" => {
                let fn_line = tokens[i].line;
                let fn_col = tokens[i].column;
                let test_attrs = classify_rust_test_attrs(&pending_attrs);
                pending_attrs.clear();

                if let Some((tags, is_ignored)) = test_attrs
                    && let Some(RustTokenKind::Ident(fn_name)) = tokens.get(i + 1).map(|t| &t.kind)
                {
                    let full_name = build_rust_full_name(module_prefix, &mod_stack, fn_name);
                    let mut final_tags = tags;
                    if i > 0
                        && matches!(&tokens[i - 1].kind, RustTokenKind::Ident(prev) if prev == "async")
                    {
                        push_unique_tag(&mut final_tags, "async");
                    }
                    let node = TestNode {
                        id: format!("test:{normalized_file}:{full_name}"),
                        label: fn_name.clone(),
                        full_name,
                        kind: TestNodeKind::Test,
                        framework,
                        runner_id: None,
                        file_path: Some(normalized_file.clone()),
                        line: Some(fn_line),
                        column: Some(fn_col),
                        status: if is_ignored {
                            TestStatus::Skipped
                        } else {
                            TestStatus::Pending
                        },
                        duration_ms: None,
                        tags: final_tags,
                        failure: None,
                        children: Vec::new(),
                    };
                    if let Some(parent) = mod_stack.last_mut() {
                        parent.children.push(node);
                    } else {
                        roots.push(node);
                    }
                    i += 2;
                    continue;
                }
                i += 1;
            }
            RustTokenKind::Ident(kw)
                if matches!(
                    kw.as_str(),
                    "struct" | "enum" | "trait" | "impl" | "type" | "static" | "use" | "extern"
                ) =>
            {
                if kw != "extern" {
                    pending_attrs.clear();
                }
                i += 1;
            }
            RustTokenKind::Semi => {
                pending_attrs.clear();
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }

    // Drain any unclosed module blocks defensively.
    while let Some(finished) = mod_stack.pop() {
        if !finished.children.is_empty() {
            let full_name = build_rust_full_name(module_prefix, &mod_stack, &finished.name);
            let suite = TestNode {
                id: format!("suite:{normalized_file}:{full_name}"),
                label: finished.name,
                full_name,
                kind: TestNodeKind::Suite,
                framework,
                runner_id: None,
                file_path: Some(normalized_file.clone()),
                line: Some(finished.line),
                column: Some(finished.column),
                status: TestStatus::Pending,
                duration_ms: None,
                tags: Vec::new(),
                failure: None,
                children: finished.children,
            };
            if let Some(parent) = mod_stack.last_mut() {
                parent.children.push(suite);
            } else {
                roots.push(suite);
            }
        }
    }

    roots
}

fn find_matching_rust_bracket(tokens: &[RustToken], open_idx: usize) -> Option<usize> {
    if tokens.get(open_idx)?.kind != RustTokenKind::LBracket {
        return None;
    }
    let mut depth = 0usize;
    for (idx, tok) in tokens.iter().enumerate().skip(open_idx) {
        match tok.kind {
            RustTokenKind::LBracket => depth += 1,
            RustTokenKind::RBracket => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(idx);
                }
            }
            _ => {}
        }
    }
    None
}

fn extract_rust_attr_path(inner: &[RustToken]) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    let mut idx = 0usize;
    while idx < inner.len() {
        match &inner[idx].kind {
            RustTokenKind::Ident(seg) => {
                parts.push(seg.as_str());
                idx += 1;
                if inner.get(idx).map(|t| &t.kind) == Some(&RustTokenKind::ColonColon) {
                    idx += 1;
                } else {
                    break;
                }
            }
            _ => break,
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("::"))
    }
}

fn classify_rust_test_attrs(attrs: &[String]) -> Option<(Vec<String>, bool)> {
    let mut is_test = false;
    let mut is_ignored = false;
    let mut tags: BTreeSet<String> = BTreeSet::new();

    for attr in attrs {
        match attr.as_str() {
            "test" | "core::prelude::v1::test" | "std::prelude::v1::test" => {
                is_test = true;
            }
            "tokio::test" => {
                is_test = true;
                tags.insert("tokio".to_string());
            }
            "rstest" | "rstest::rstest" => {
                is_test = true;
                tags.insert("rstest".to_string());
            }
            "async_std::test"
            | "actix_rt::test"
            | "sqlx::test"
            | "wasm_bindgen_test"
            | "wasm_bindgen_test::wasm_bindgen_test" => {
                is_test = true;
                tags.insert(attr.clone());
            }
            other if other.ends_with("::test") => {
                is_test = true;
                tags.insert(other.to_string());
            }
            "ignore" => {
                is_ignored = true;
                tags.insert("ignore".to_string());
            }
            "should_panic" => {
                tags.insert("should_panic".to_string());
            }
            "case" => {
                tags.insert("case".to_string());
            }
            _ => {}
        }
    }

    if is_test {
        Some((tags.into_iter().collect(), is_ignored))
    } else {
        None
    }
}

fn build_rust_full_name(
    module_prefix: Option<&str>,
    mod_stack: &[ActiveRustMod],
    leaf: &str,
) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if let Some(prefix) = module_prefix
        && !prefix.is_empty()
    {
        parts.push(prefix);
    }
    for m in mod_stack {
        parts.push(m.name.as_str());
    }
    parts.push(leaf);
    parts.join("::")
}
