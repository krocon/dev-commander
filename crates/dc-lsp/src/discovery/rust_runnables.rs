use super::*;

// Rust Cargo Gutter Runnable Target Extractor
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PendingTestAttr {
    None,
    SyncTest,
    AsyncTest,
}

pub(super) fn strip_comments_preserving_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    let mut block_depth: usize = 0;
    let mut in_string = false;
    let mut raw_string_hashes: Option<usize> = None;

    while i < bytes.len() {
        let ch = bytes[i];

        if ch == b'\n' {
            lines.push(std::mem::take(&mut current));
            if raw_string_hashes.is_none() {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if ch == b'\r' {
            i += 1;
            continue;
        }

        if block_depth > 0 {
            if ch == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                block_depth += 1;
                i += 2;
            } else if ch == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                block_depth -= 1;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }

        if let Some(hashes) = raw_string_hashes {
            if ch == b'"' {
                let mut matched = 0_usize;
                while matched < hashes && bytes.get(i + 1 + matched) == Some(&b'#') {
                    matched += 1;
                }
                if matched == hashes {
                    current.push('"');
                    for _ in 0..hashes {
                        current.push('#');
                    }
                    raw_string_hashes = None;
                    i += 1 + hashes;
                    continue;
                }
            }
            if let Some(c) = text.get(i..).and_then(|s| s.chars().next()) {
                current.push(c);
                i += c.len_utf8();
            } else {
                i += 1;
            }
            continue;
        }

        if in_string {
            if ch == b'\\' && i + 1 < bytes.len() {
                current.push('\\');
                if let Some(c) = text.get(i + 1..).and_then(|s| s.chars().next()) {
                    current.push(c);
                    i += 1 + c.len_utf8();
                } else {
                    i += 2;
                }
                continue;
            }
            if ch == b'"' {
                current.push('"');
                in_string = false;
                i += 1;
                continue;
            }
            if let Some(c) = text.get(i..).and_then(|s| s.chars().next()) {
                current.push(c);
                i += c.len_utf8();
            } else {
                i += 1;
            }
            continue;
        }

        // Rust raw string literal: r"..." / r#"..."# / br#"..."#
        let raw_start = if ch == b'r' {
            Some(i + 1)
        } else if ch == b'b' && bytes.get(i + 1) == Some(&b'r') {
            Some(i + 2)
        } else {
            None
        };
        if let Some(mut j) = raw_start {
            let prev_is_ident = i > 0
                && text[..i]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
            if !prev_is_ident {
                let mut hashes = 0_usize;
                while bytes.get(j) == Some(&b'#') {
                    hashes += 1;
                    j += 1;
                }
                if bytes.get(j) == Some(&b'"') {
                    current.push_str(&text[i..=j]);
                    raw_string_hashes = Some(hashes);
                    i = j + 1;
                    continue;
                }
            }
        }

        // Rust char literal: `'a'`, `'"'`, `'\''`
        if ch == b'\''
            && let Some(rest) = text.get(i + 1..)
        {
            if let Some(after_esc) = rest.strip_prefix('\\')
                && let Some(escaped_ch) = after_esc.chars().next()
                && after_esc[escaped_ch.len_utf8()..].starts_with('\'')
            {
                let total = 1 + 1 + escaped_ch.len_utf8() + 1;
                current.push_str(&text[i..i + total]);
                i += total;
                continue;
            }
            if let Some(ch_lit) = rest.chars().next()
                && ch_lit != '\''
                && ch_lit != '\n'
                && rest[ch_lit.len_utf8()..].starts_with('\'')
            {
                let total = 1 + ch_lit.len_utf8() + 1;
                current.push_str(&text[i..i + total]);
                i += total;
                continue;
            }
        }

        if ch == b'"' {
            in_string = true;
            current.push('"');
            i += 1;
            continue;
        }

        if ch == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            // Skip to end of line.
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }

        if ch == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            block_depth = 1;
            i += 2;
            continue;
        }

        // Preserve UTF-8 multi-byte characters accurately.
        if let Some(rest) = text.get(i..)
            && let Some(c) = rest.chars().next()
        {
            current.push(c);
            i += c.len_utf8();
        } else {
            i += 1;
        }
    }

    lines.push(current);
    lines
}

pub(super) fn classify_test_attribute(trimmed: &str) -> PendingTestAttr {
    if !trimmed.starts_with("#[") {
        return PendingTestAttr::None;
    }
    let normalized: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();

    if normalized.starts_with("#[tokio::test")
        || normalized.starts_with("#[async_std::test")
        || normalized.starts_with("#[actix_rt::test")
    {
        return PendingTestAttr::AsyncTest;
    }

    if normalized == "#[test]"
        || normalized.starts_with("#[test]")
        || normalized.starts_with("#[core::prelude::v1::test]")
        || normalized.starts_with("#[std::prelude::v1::test]")
    {
        return PendingTestAttr::SyncTest;
    }

    PendingTestAttr::None
}

pub(super) fn extract_fn_name(trimmed: &str) -> Option<String> {
    // Strip optional visibility (`pub`, `pub(crate)`, etc.) and modifiers (`async`, `unsafe`, `const`).
    let mut rest = trimmed;
    loop {
        rest = rest.trim_start();
        if let Some(after_pub) = rest.strip_prefix("pub") {
            let next = after_pub.as_bytes().first().copied();
            if next == Some(b'(') {
                if let Some(close_idx) = after_pub.find(')') {
                    rest = &after_pub[close_idx + 1..];
                    continue;
                }
            } else if next.is_some_and(|b| b.is_ascii_whitespace()) {
                rest = after_pub;
                continue;
            }
        }
        if let Some(after) = strip_keyword(rest, "async") {
            rest = after;
            continue;
        }
        if let Some(after) = strip_keyword(rest, "unsafe") {
            rest = after;
            continue;
        }
        if let Some(after) = strip_keyword(rest, "const") {
            rest = after;
            continue;
        }
        break;
    }

    let after_fn = strip_keyword(rest, "fn")?.trim_start();
    let ident: String = after_fn
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    if ident.is_empty() {
        return None;
    }
    let after_ident = after_fn[ident.len()..].trim_start();
    if after_ident.starts_with('(') || after_ident.starts_with('<') {
        Some(ident)
    } else {
        None
    }
}

pub(super) fn strip_keyword<'a>(input: &'a str, kw: &str) -> Option<&'a str> {
    let rest = input.strip_prefix(kw)?;
    if rest.chars().next().is_some_and(char::is_whitespace) {
        Some(rest)
    } else {
        None
    }
}

/// Extracts runnable Rust Cargo gutter targets (`fn main()`, `#[test]`, `#[tokio::test]`)
/// with exact 1-based line numbers and ready-to-run `cargo run` / `cargo test <fn_name>` commands.
pub fn extract_rust_runnable_targets(text: &str) -> Vec<RustRunnableTarget> {
    let cleaned_lines = strip_comments_preserving_lines(text);
    let mut targets = Vec::new();
    let mut pending_attr = PendingTestAttr::None;

    for (idx, line) in cleaned_lines.iter().enumerate() {
        let line_number = idx + 1;
        let trimmed = line.trim();

        if trimmed.is_empty() {
            continue;
        }

        if trimmed.starts_with("#[") {
            let classified = classify_test_attribute(trimmed);
            if classified != PendingTestAttr::None {
                pending_attr = classified;
            }
            // Handle single-line attribute + fn declaration: `#[test] fn foo() {}`
            if let Some(close_bracket) = trimmed.rfind(']') {
                let trailing = trimmed[close_bracket + 1..].trim();
                if let Some(fn_name) = extract_fn_name(trailing) {
                    push_target(&mut targets, &mut pending_attr, fn_name, line_number);
                }
            }
            continue;
        }

        if let Some(fn_name) = extract_fn_name(trimmed) {
            push_target(&mut targets, &mut pending_attr, fn_name, line_number);
        } else {
            // Any non-attribute, non-fn statement cancels a stale pending test attribute.
            pending_attr = PendingTestAttr::None;
        }
    }

    targets
}

pub(super) fn push_target(
    targets: &mut Vec<RustRunnableTarget>,
    pending_attr: &mut PendingTestAttr,
    fn_name: String,
    line: usize,
) {
    let attr = std::mem::replace(pending_attr, PendingTestAttr::None);
    match attr {
        PendingTestAttr::SyncTest => {
            let command = format!("cargo test {fn_name}");
            targets.push(RustRunnableTarget {
                kind: RustRunnableKind::Test,
                args: vec!["test".to_owned(), fn_name.clone()],
                name: fn_name,
                line,
                command,
            });
        }
        PendingTestAttr::AsyncTest => {
            let command = format!("cargo test {fn_name}");
            targets.push(RustRunnableTarget {
                kind: RustRunnableKind::AsyncTest,
                args: vec!["test".to_owned(), fn_name.clone()],
                name: fn_name,
                line,
                command,
            });
        }
        PendingTestAttr::None => {
            if fn_name == "main" {
                targets.push(RustRunnableTarget {
                    kind: RustRunnableKind::Main,
                    name: fn_name,
                    line,
                    command: "cargo run".to_owned(),
                    args: vec!["run".to_owned()],
                });
            }
        }
    }
}
