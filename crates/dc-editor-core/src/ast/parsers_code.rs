use super::*;

#[derive(Debug, Clone, Copy)]
pub(super) struct BraceSpan {
    pub(super) open_line: usize,
    pub(super) open_col: usize,
    pub(super) open_byte: usize,
    pub(super) close_line: usize,
    pub(super) close_col: usize,
    pub(super) close_byte: usize,
}

/// Scans `{ ... }` pairs ignoring strings and comments.
pub(super) fn scan_brace_pairs(text: &str, lang: LanguageId) -> Vec<BraceSpan> {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut stack: Vec<(usize, usize, usize)> = Vec::new();
    let mut pairs = Vec::new();
    let mut line = 1_usize;
    let mut col = 0_usize;
    let mut i = 0_usize;

    let mut in_line_comment = false;
    let mut in_block_comment = false;
    let mut string_quote: Option<u8> = None;

    while i < len {
        let b = bytes[i];
        if b == b'\n' {
            line += 1;
            col = 0;
            in_line_comment = false;
            i += 1;
            continue;
        }

        if in_line_comment {
            i += 1;
            col += 1;
            continue;
        }

        if in_block_comment {
            if b == b'*' && i + 1 < len && bytes[i + 1] == b'/' {
                in_block_comment = false;
                i += 2;
                col += 2;
            } else {
                i += 1;
                col += 1;
            }
            continue;
        }

        if let Some(q) = string_quote {
            if b == b'\\' && i + 1 < len {
                let next = bytes[i + 1];
                if next == b'\n' {
                    line += 1;
                    col = 0;
                } else {
                    col += 2;
                }
                i += 2;
                continue;
            }
            if b == q {
                string_quote = None;
            }
            i += 1;
            col += 1;
            continue;
        }

        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            in_line_comment = true;
            i += 2;
            col += 2;
            continue;
        }
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            in_block_comment = true;
            i += 2;
            col += 2;
            continue;
        }

        if b == b'"'
            || (b == b'`' && matches!(lang, LanguageId::JavaScript | LanguageId::TypeScript))
            || (b == b'\'' && (lang != LanguageId::Rust || is_rust_char_literal_bytes(bytes, i)))
        {
            string_quote = Some(b);
            i += 1;
            col += 1;
            continue;
        }

        if b == b'{' {
            stack.push((line, col, i));
        } else if b == b'}'
            && let Some((open_line, open_col, open_byte)) = stack.pop()
        {
            pairs.push(BraceSpan {
                open_line,
                open_col,
                open_byte,
                close_line: line,
                close_col: col + 1,
                close_byte: i + 1,
            });
        }

        i += 1;
        col += 1;
    }

    pairs.sort_by_key(|p| (p.open_byte, std::cmp::Reverse(p.close_byte)));
    pairs
}

pub(super) fn is_rust_char_literal_bytes(bytes: &[u8], idx: usize) -> bool {
    if idx + 2 < bytes.len() && bytes[idx + 1] != b'\\' && bytes[idx + 2] == b'\'' {
        return true;
    }
    if idx + 3 < bytes.len() && bytes[idx + 1] == b'\\' && bytes[idx + 3] == b'\'' {
        return true;
    }
    false
}

pub(super) fn parse_js_ts(slices: &[LineSlice<'_>], text: &str) -> Vec<AstNode> {
    let brace_pairs = scan_brace_pairs(text, LanguageId::TypeScript);
    let mut raw_nodes = Vec::new();
    let mut used_brace_indices = vec![false; brace_pairs.len()];

    for slice in slices {
        let trimmed = slice.text.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with('*') {
            continue;
        }

        if let Some((kind, name, signature, expects_block)) = classify_js_ts_decl(trimmed) {
            let brace_idx = if expects_block {
                find_brace_for_decl(&brace_pairs, &used_brace_indices, slice.line_number, slices)
            } else {
                None
            };

            let (end_line, end_col, end_byte) = if let Some(bi) = brace_idx {
                used_brace_indices[bi] = true;
                let pair = brace_pairs[bi];
                (pair.close_line, pair.close_col, pair.close_byte)
            } else {
                (
                    slice.line_number,
                    slice.text.chars().count(),
                    slice.end_byte,
                )
            };

            let start_col = leading_whitespace(slice.text).chars().count();
            raw_nodes.push(AstNode {
                id: 0,
                kind,
                name: Some(name),
                signature,
                start_line: slice.line_number,
                end_line,
                start_col,
                end_col,
                start_byte: slice.start_byte + leading_whitespace(slice.text).len(),
                end_byte,
                children: Vec::new(),
            });
        }
    }

    // Add remaining multi-line generic blocks (if / for / switch / try / etc.)
    for (idx, pair) in brace_pairs.iter().enumerate() {
        if used_brace_indices[idx] || pair.close_line <= pair.open_line {
            continue;
        }
        raw_nodes.push(AstNode {
            id: 0,
            kind: AstNodeKind::Block,
            name: None,
            signature: None,
            start_line: pair.open_line,
            end_line: pair.close_line,
            start_col: pair.open_col,
            end_col: pair.close_col,
            start_byte: pair.open_byte,
            end_byte: pair.close_byte,
            children: Vec::new(),
        });
    }

    let mut nested = nest_by_byte_span(raw_nodes);
    promote_methods_inside_types(&mut nested);
    nested
}

pub(super) fn promote_methods_inside_types(nodes: &mut [AstNode]) {
    for node in nodes {
        let is_type_container = matches!(
            node.kind,
            AstNodeKind::Class | AstNodeKind::Interface | AstNodeKind::Impl | AstNodeKind::Trait
        );
        if is_type_container {
            for child in &mut node.children {
                if child.kind == AstNodeKind::Function {
                    child.kind = AstNodeKind::Method;
                }
            }
        }
        promote_methods_inside_types(&mut node.children);
    }
}

pub(super) fn classify_js_ts_decl(
    trimmed: &str,
) -> Option<(AstNodeKind, String, Option<String>, bool)> {
    let rest = strip_js_ts_modifiers(trimmed);

    if let Some(after) = strip_keyword(rest, "class") {
        let name = take_ident(after)?;
        return Some((
            AstNodeKind::Class,
            name.to_owned(),
            Some("class".to_owned()),
            true,
        ));
    }
    if let Some(after) = strip_keyword(rest, "interface") {
        let name = take_ident(after)?;
        return Some((
            AstNodeKind::Interface,
            name.to_owned(),
            Some("interface".to_owned()),
            true,
        ));
    }
    if let Some(after) = strip_keyword(rest, "enum") {
        let name = take_ident(after)?;
        return Some((
            AstNodeKind::Enum,
            name.to_owned(),
            Some("enum".to_owned()),
            true,
        ));
    }
    if let Some(after) = strip_keyword(rest, "namespace") {
        let name = take_ident(after)?;
        return Some((
            AstNodeKind::Module,
            name.to_owned(),
            Some("namespace".to_owned()),
            true,
        ));
    }
    if let Some(after) = strip_keyword(rest, "type") {
        let name = take_ident(after)?;
        return Some((
            AstNodeKind::Interface,
            name.to_owned(),
            Some("type".to_owned()),
            trimmed.contains('{'),
        ));
    }
    if let Some(after) = strip_keyword(rest, "function") {
        let after_star = after
            .trim_start()
            .strip_prefix('*')
            .unwrap_or(after)
            .trim_start();
        let name = take_ident(after_star)?;
        let sig = extract_paren_signature(after_star);
        return Some((AstNodeKind::Function, name.to_owned(), sig, true));
    }

    // Arrow function or const/let/var declaration
    for kw in ["const", "let", "var"] {
        if let Some(after) = strip_keyword(rest, kw) {
            let name = take_ident(after)?;
            let is_arrow = after.contains("=>");
            let has_brace = trimmed.contains('{');
            let kind = if is_arrow {
                AstNodeKind::Function
            } else if kw == "const" {
                AstNodeKind::Constant
            } else {
                AstNodeKind::Variable
            };
            let sig = if is_arrow {
                extract_paren_signature(after).or_else(|| Some("() =>".to_owned()))
            } else {
                Some(kw.to_owned())
            };
            return Some((kind, name.to_owned(), sig, has_brace));
        }
    }

    // Class / interface method: `name(args): Ret {` or `constructor(...) {`
    if !starts_with_control_keyword(rest)
        && let Some(name) = take_ident(rest)
    {
        let after_name = rest[name.len()..].trim_start();
        let after_generics = skip_angle_generics(after_name).trim_start();
        if after_generics.starts_with('(') && (trimmed.contains('{') || trimmed.ends_with(';')) {
            let sig = extract_paren_signature(after_generics);
            return Some((
                AstNodeKind::Method,
                name.to_owned(),
                sig,
                trimmed.contains('{'),
            ));
        }
    }

    None
}

pub(super) fn parse_rust(slices: &[LineSlice<'_>], text: &str) -> Vec<AstNode> {
    let brace_pairs = scan_brace_pairs(text, LanguageId::Rust);
    let mut raw_nodes = Vec::new();
    let mut used_brace_indices = vec![false; brace_pairs.len()];

    for slice in slices {
        let trimmed = slice.text.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("//")
            || trimmed.starts_with('#')
            || trimmed.starts_with('*')
        {
            continue;
        }

        if let Some((kind, name, signature, expects_block)) = classify_rust_decl(trimmed) {
            let brace_idx = if expects_block {
                find_brace_for_decl(&brace_pairs, &used_brace_indices, slice.line_number, slices)
            } else {
                None
            };

            let (end_line, end_col, end_byte) = if let Some(bi) = brace_idx {
                used_brace_indices[bi] = true;
                let pair = brace_pairs[bi];
                (pair.close_line, pair.close_col, pair.close_byte)
            } else {
                (
                    slice.line_number,
                    slice.text.chars().count(),
                    slice.end_byte,
                )
            };

            let start_col = leading_whitespace(slice.text).chars().count();
            raw_nodes.push(AstNode {
                id: 0,
                kind,
                name: Some(name),
                signature,
                start_line: slice.line_number,
                end_line,
                start_col,
                end_col,
                start_byte: slice.start_byte + leading_whitespace(slice.text).len(),
                end_byte,
                children: Vec::new(),
            });
        }
    }

    for (idx, pair) in brace_pairs.iter().enumerate() {
        if used_brace_indices[idx] || pair.close_line <= pair.open_line {
            continue;
        }
        raw_nodes.push(AstNode {
            id: 0,
            kind: AstNodeKind::Block,
            name: None,
            signature: None,
            start_line: pair.open_line,
            end_line: pair.close_line,
            start_col: pair.open_col,
            end_col: pair.close_col,
            start_byte: pair.open_byte,
            end_byte: pair.close_byte,
            children: Vec::new(),
        });
    }

    let mut nested = nest_by_byte_span(raw_nodes);
    promote_methods_inside_types(&mut nested);
    nested
}

pub(super) fn classify_rust_decl(
    trimmed: &str,
) -> Option<(AstNodeKind, String, Option<String>, bool)> {
    let rest = strip_rust_modifiers(trimmed);

    if let Some(after) = strip_keyword(rest, "mod") {
        let name = take_ident(after)?;
        return Some((
            AstNodeKind::Module,
            name.to_owned(),
            Some("mod".to_owned()),
            !trimmed.ends_with(';'),
        ));
    }
    if let Some(after) = strip_keyword(rest, "struct") {
        let name = take_ident(after)?;
        return Some((
            AstNodeKind::Struct,
            name.to_owned(),
            Some("struct".to_owned()),
            !trimmed.ends_with(';'),
        ));
    }
    if let Some(after) = strip_keyword(rest, "enum") {
        let name = take_ident(after)?;
        return Some((
            AstNodeKind::Enum,
            name.to_owned(),
            Some("enum".to_owned()),
            true,
        ));
    }
    if let Some(after) = strip_keyword(rest, "trait") {
        let name = take_ident(after)?;
        return Some((
            AstNodeKind::Trait,
            name.to_owned(),
            Some("trait".to_owned()),
            true,
        ));
    }
    if let Some(after) = strip_keyword(rest, "impl") {
        let header = after
            .split('{')
            .next()
            .unwrap_or(after)
            .split("where")
            .next()
            .unwrap_or(after)
            .trim();
        let cleaned = skip_angle_generics(header).trim();
        let name = if cleaned.is_empty() {
            "impl".to_owned()
        } else {
            cleaned.to_owned()
        };
        return Some((AstNodeKind::Impl, name, Some("impl".to_owned()), true));
    }
    if let Some(after) = strip_keyword(rest, "fn") {
        let name = take_ident(after)?;
        let after_name = &after[name.len()..];
        let sig = extract_paren_signature(skip_angle_generics(after_name));
        let expects_block = !trimmed.ends_with(';');
        return Some((AstNodeKind::Function, name.to_owned(), sig, expects_block));
    }
    if let Some(after) = strip_keyword(rest, "const") {
        let name = take_ident(after)?;
        return Some((
            AstNodeKind::Constant,
            name.to_owned(),
            Some("const".to_owned()),
            false,
        ));
    }
    if let Some(after) = strip_keyword(rest, "static") {
        let name = take_ident(after)?;
        return Some((
            AstNodeKind::Constant,
            name.to_owned(),
            Some("static".to_owned()),
            false,
        ));
    }
    if let Some(after) = strip_keyword(rest, "type") {
        let name = take_ident(after)?;
        return Some((
            AstNodeKind::Interface,
            name.to_owned(),
            Some("type".to_owned()),
            false,
        ));
    }

    None
}

pub(super) fn parse_css(slices: &[LineSlice<'_>], text: &str) -> Vec<AstNode> {
    let brace_pairs = scan_brace_pairs(text, LanguageId::Css);
    let mut raw_nodes = Vec::new();

    for pair in brace_pairs {
        let Some(open_slice) = slices.get(pair.open_line.saturating_sub(1)) else {
            continue;
        };
        let header = open_slice
            .text
            .split('{')
            .next()
            .unwrap_or(open_slice.text)
            .trim();
        let label = if header.is_empty() && pair.open_line > 1 {
            slices
                .get(pair.open_line - 2)
                .map(|s| s.text.trim())
                .unwrap_or("rule")
        } else if header.is_empty() {
            "rule"
        } else {
            header
        };

        let is_at_rule = label.starts_with('@');
        let start_col = leading_whitespace(open_slice.text).chars().count();
        raw_nodes.push(AstNode {
            id: 0,
            kind: if is_at_rule {
                AstNodeKind::AtRule
            } else {
                AstNodeKind::RuleSet
            },
            name: Some(label.to_owned()),
            signature: Some(if is_at_rule {
                "at-rule".to_owned()
            } else {
                "selector".to_owned()
            }),
            start_line: pair.open_line,
            end_line: pair.close_line,
            start_col,
            end_col: pair.close_col,
            start_byte: open_slice.start_byte + leading_whitespace(open_slice.text).len(),
            end_byte: pair.close_byte,
            children: Vec::new(),
        });
    }

    nest_by_byte_span(raw_nodes)
}

pub(super) fn parse_sql(slices: &[LineSlice<'_>], text: &str) -> Vec<AstNode> {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut statements = Vec::new();
    let mut stmt_start: Option<usize> = None;
    let mut i = 0;
    let mut in_line_comment = false;
    let mut in_block_comment = false;
    let mut quote: Option<u8> = None;

    while i < len {
        let b = bytes[i];
        if b == b'\n' {
            in_line_comment = false;
            i += 1;
            continue;
        }
        if in_line_comment {
            i += 1;
            continue;
        }
        if in_block_comment {
            if b == b'*' && i + 1 < len && bytes[i + 1] == b'/' {
                in_block_comment = false;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if let Some(q) = quote {
            if b == q {
                if i + 1 < len && bytes[i + 1] == q {
                    i += 2;
                    continue;
                }
                quote = None;
            }
            i += 1;
            continue;
        }

        if b == b'-' && i + 1 < len && bytes[i + 1] == b'-' {
            in_line_comment = true;
            i += 2;
            continue;
        }
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            in_block_comment = true;
            i += 2;
            continue;
        }
        if b == b'\'' || b == b'"' {
            if stmt_start.is_none() {
                stmt_start = Some(i);
            }
            quote = Some(b);
            i += 1;
            continue;
        }

        if stmt_start.is_none() && !b.is_ascii_whitespace() && b != b';' {
            stmt_start = Some(i);
        }

        if b == b';'
            && let Some(start) = stmt_start.take()
        {
            statements.push((start, i + 1));
        }
        i += 1;
    }
    if let Some(start) = stmt_start {
        let trimmed_end = text[start..].trim_end().len() + start;
        if trimmed_end > start {
            statements.push((start, trimmed_end));
        }
    }

    let mut nodes = Vec::new();
    for (start_byte, end_byte) in statements {
        let snippet = text[start_byte..end_byte].trim();
        if snippet.is_empty() {
            continue;
        }
        let (start_line, start_col) = byte_to_line_col(slices, start_byte);
        let (end_line, end_col) = byte_to_line_col(slices, end_byte.saturating_sub(1));
        let (name, signature) = summarize_sql_statement(snippet);
        nodes.push(AstNode {
            id: 0,
            kind: AstNodeKind::SqlStatement,
            name: Some(name),
            signature: Some(signature),
            start_line,
            end_line,
            start_col,
            end_col: end_col + 1,
            start_byte,
            end_byte,
            children: Vec::new(),
        });
    }
    nodes
}

pub(super) fn summarize_sql_statement(snippet: &str) -> (String, String) {
    let tokens: Vec<&str> = snippet
        .split(|c: char| c.is_whitespace() || c == '(' || c == ';' || c == ',')
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.is_empty() {
        return ("SQL".to_owned(), "SQL".to_owned());
    }
    let upper: Vec<String> = tokens.iter().map(|t| t.to_ascii_uppercase()).collect();
    let first = upper[0].as_str();

    if first == "CREATE" || first == "ALTER" || first == "DROP" {
        let mut idx = 1;
        if upper.get(idx).map(String::as_str) == Some("OR")
            && upper.get(idx + 1).map(String::as_str) == Some("REPLACE")
        {
            idx += 2;
        }
        if matches!(
            upper.get(idx).map(String::as_str),
            Some("TEMP" | "TEMPORARY" | "UNIQUE" | "MATERIALIZED")
        ) {
            idx += 1;
        }
        let object_kind = upper.get(idx).map(String::as_str).unwrap_or("OBJECT");
        idx += 1;
        if upper.get(idx).map(String::as_str) == Some("IF") {
            while idx < upper.len() && matches!(upper[idx].as_str(), "IF" | "NOT" | "EXISTS") {
                idx += 1;
            }
        }
        let obj_name = tokens
            .get(idx)
            .copied()
            .unwrap_or("unnamed")
            .trim_matches(['"', '`', '[', ']']);
        return (obj_name.to_owned(), format!("{first} {object_kind}"));
    }

    if first == "INSERT" {
        let table = tokens
            .iter()
            .position(|t| t.eq_ignore_ascii_case("INTO"))
            .and_then(|pos| tokens.get(pos + 1))
            .copied()
            .unwrap_or("table");
        return (format!("INSERT {table}"), "INSERT".to_owned());
    }
    if first == "UPDATE" {
        let table = tokens.get(1).copied().unwrap_or("table");
        return (format!("UPDATE {table}"), "UPDATE".to_owned());
    }
    if first == "DELETE" {
        let table = tokens
            .iter()
            .position(|t| t.eq_ignore_ascii_case("FROM"))
            .and_then(|pos| tokens.get(pos + 1))
            .copied()
            .unwrap_or("table");
        return (format!("DELETE {table}"), "DELETE".to_owned());
    }
    if first == "WITH" {
        let cte = tokens.get(1).copied().unwrap_or("cte");
        return (format!("WITH {cte}"), "CTE".to_owned());
    }
    if first == "SELECT" {
        let table = tokens
            .iter()
            .position(|t| t.eq_ignore_ascii_case("FROM"))
            .and_then(|pos| tokens.get(pos + 1))
            .copied();
        let name = match table {
            Some(t) => format!("SELECT FROM {t}"),
            None => "SELECT".to_owned(),
        };
        return (name, "SELECT".to_owned());
    }

    (first.to_owned(), first.to_owned())
}
