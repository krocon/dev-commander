use super::*;

// ---------------------------------------------------------------------------
// Utility helpers
// ---------------------------------------------------------------------------

pub(super) fn split_line_slices(text: &str) -> Vec<LineSlice<'_>> {
    if text.is_empty() {
        return vec![LineSlice {
            line_number: 1,
            text: "",
            start_byte: 0,
            end_byte: 0,
        }];
    }
    let mut slices = Vec::new();
    let mut offset = 0_usize;
    for (idx, raw) in text.split('\n').enumerate() {
        let stripped = raw.strip_suffix('\r').unwrap_or(raw);
        let end_byte = offset + stripped.len();
        slices.push(LineSlice {
            line_number: idx + 1,
            text: stripped,
            start_byte: offset,
            end_byte,
        });
        offset += raw.len() + 1;
    }
    slices
}

pub(super) fn hash_line(line: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    line.hash(&mut hasher);
    hasher.finish()
}

pub(super) fn lines_hashes_match(
    old_hashes: &[u64],
    new_hashes: &[u64],
    start_line: usize,
    end_line: usize,
    line_delta: isize,
) -> bool {
    for old_line in start_line..=end_line {
        let Some(new_line) = shift_usize(old_line, line_delta) else {
            return false;
        };
        let old_h = old_hashes.get(old_line.saturating_sub(1));
        let new_h = new_hashes.get(new_line.saturating_sub(1));
        if old_h.is_none() || old_h != new_h {
            return false;
        }
    }
    true
}

pub(super) fn shift_usize(value: usize, delta: isize) -> Option<usize> {
    let shifted = value as isize + delta;
    if shifted < 1 {
        None
    } else {
        Some(shifted as usize)
    }
}

pub(super) fn shift_node(node: &mut AstNode, line_delta: isize, byte_delta: isize) {
    node.start_line = (node.start_line as isize + line_delta).max(1) as usize;
    node.end_line = (node.end_line as isize + line_delta).max(node.start_line as isize) as usize;
    node.start_byte = (node.start_byte as isize + byte_delta).max(0) as usize;
    node.end_byte = (node.end_byte as isize + byte_delta).max(node.start_byte as isize) as usize;
    for child in &mut node.children {
        shift_node(child, line_delta, byte_delta);
    }
}

pub(super) fn slice_is_brace_balanced(
    slices: &[LineSlice<'_>],
    start_line: usize,
    end_line: usize,
) -> bool {
    if start_line > end_line {
        return true;
    }
    let mut depth = 0_isize;
    let mut in_block_comment = false;
    for line_num in start_line..=end_line {
        let Some(slice) = slices.get(line_num.saturating_sub(1)) else {
            break;
        };
        let bytes = slice.text.as_bytes();
        let mut i = 0;
        let mut quote: Option<u8> = None;
        while i < bytes.len() {
            let b = bytes[i];
            if in_block_comment {
                if b == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                    in_block_comment = false;
                    i += 2;
                } else {
                    i += 1;
                }
                continue;
            }
            if let Some(q) = quote {
                if b == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if b == q {
                    quote = None;
                }
                i += 1;
                continue;
            }
            if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                break;
            }
            if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                in_block_comment = true;
                i += 2;
                continue;
            }
            if b == b'"' || b == b'`' {
                quote = Some(b);
                i += 1;
                continue;
            }
            if b == b'{' {
                depth += 1;
            } else if b == b'}' {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            i += 1;
        }
    }
    depth == 0 && !in_block_comment
}

pub(super) fn assign_node_ids(node: &mut AstNode, next_id: &mut usize) {
    node.id = *next_id;
    *next_id += 1;
    for child in &mut node.children {
        assign_node_ids(child, next_id);
    }
}

pub(super) fn find_deepest_node_at_line(node: &AstNode, line: usize) -> &AstNode {
    for child in &node.children {
        if line >= child.start_line && line <= child.end_line {
            return find_deepest_node_at_line(child, line);
        }
    }
    node
}

pub(super) fn nest_by_byte_span(mut nodes: Vec<AstNode>) -> Vec<AstNode> {
    nodes.sort_by_key(|n| (n.start_byte, std::cmp::Reverse(n.end_byte)));
    let mut stack: Vec<AstNode> = Vec::new();
    let mut roots: Vec<AstNode> = Vec::new();

    for node in nodes {
        while let Some(top) = stack.last() {
            if node.start_byte >= top.end_byte {
                if let Some(finished) = stack.pop() {
                    if let Some(parent) = stack.last_mut() {
                        parent.children.push(finished);
                    } else {
                        roots.push(finished);
                    }
                }
            } else {
                break;
            }
        }
        stack.push(node);
    }

    while let Some(finished) = stack.pop() {
        if let Some(parent) = stack.last_mut() {
            parent.children.push(finished);
        } else {
            roots.push(finished);
        }
    }

    roots
}

pub(super) fn find_brace_for_decl(
    pairs: &[BraceSpan],
    used: &[bool],
    decl_line: usize,
    slices: &[LineSlice<'_>],
) -> Option<usize> {
    // Allow multiline signatures up to 4 lines below the declaration line.
    let max_open_line = (decl_line + 4).min(slices.len());
    for (idx, pair) in pairs.iter().enumerate() {
        if used[idx] {
            continue;
        }
        if pair.open_line >= decl_line && pair.open_line <= max_open_line {
            // Ensure no semicolon terminated the declaration on an earlier line.
            let terminated_early = (decl_line..pair.open_line).any(|ln| {
                slices
                    .get(ln.saturating_sub(1))
                    .is_some_and(|s| s.text.trim_end().ends_with(';'))
            });
            if !terminated_early {
                return Some(idx);
            }
        }
    }
    None
}

pub(super) fn byte_to_line_col(slices: &[LineSlice<'_>], byte_offset: usize) -> (usize, usize) {
    let idx = slices
        .partition_point(|s| s.start_byte <= byte_offset)
        .saturating_sub(1);
    let Some(slice) = slices.get(idx) else {
        return (1, 0);
    };
    let mut rel = byte_offset
        .saturating_sub(slice.start_byte)
        .min(slice.text.len());
    while rel > 0 && !slice.text.is_char_boundary(rel) {
        rel -= 1;
    }
    let col = slice.text[..rel].chars().count();
    (slice.line_number, col)
}

pub(super) fn leading_whitespace(line: &str) -> &str {
    let len = line
        .bytes()
        .take_while(|b| *b == b' ' || *b == b'\t')
        .count();
    &line[..len]
}

pub(super) fn is_ident_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_' || ch == '$'
}

pub(super) fn word_bounds_at_col(line: &str, col: usize) -> Option<(usize, usize)> {
    let chars: Vec<char> = line.chars().collect();
    if chars.is_empty() {
        return None;
    }
    let idx = col.min(chars.len().saturating_sub(1));
    let pivot = if is_ident_char(chars[idx]) {
        idx
    } else if idx > 0 && is_ident_char(chars[idx - 1]) {
        idx - 1
    } else {
        return None;
    };
    let mut start = pivot;
    while start > 0 && is_ident_char(chars[start - 1]) {
        start -= 1;
    }
    let mut end = pivot + 1;
    while end < chars.len() && is_ident_char(chars[end]) {
        end += 1;
    }
    Some((start, end))
}

pub(super) fn strip_keyword<'a>(input: &'a str, kw: &str) -> Option<&'a str> {
    let rest = input.strip_prefix(kw)?;
    if rest.is_empty() {
        return Some(rest);
    }
    let first = rest.chars().next()?;
    if first.is_whitespace() || first == '<' || first == '(' || first == '*' {
        Some(rest.trim_start())
    } else {
        None
    }
}

pub(super) fn strip_js_ts_modifiers(mut s: &str) -> &str {
    loop {
        let mut changed = false;
        for kw in [
            "export",
            "default",
            "declare",
            "abstract",
            "async",
            "public",
            "private",
            "protected",
            "static",
            "readonly",
            "override",
            "get",
            "set",
        ] {
            if let Some(rest) = strip_keyword(s, kw) {
                s = rest;
                changed = true;
                break;
            }
        }
        if !changed {
            return s;
        }
    }
}

pub(super) fn strip_rust_modifiers(mut s: &str) -> &str {
    loop {
        let mut changed = false;
        if let Some(after_pub) = strip_keyword(s, "pub") {
            let trimmed = if let Some(inner) = after_pub.strip_prefix('(')
                && let Some(close) = inner.find(')')
            {
                inner[close + 1..].trim_start()
            } else {
                after_pub
            };
            s = trimmed;
            continue;
        }
        for kw in ["async", "unsafe", "const", "extern"] {
            if kw == "const" && strip_keyword(s, "const").is_some_and(|r| !r.starts_with("fn")) {
                continue;
            }
            if let Some(rest) = strip_keyword(s, kw) {
                // Skip ABI string after `extern`, e.g. `extern "C"`
                s = if kw == "extern" && rest.starts_with('"') {
                    rest[1..]
                        .find('"')
                        .map(|end| rest[end + 2..].trim_start())
                        .unwrap_or(rest)
                } else {
                    rest
                };
                changed = true;
                break;
            }
        }
        if !changed {
            return s;
        }
    }
}

pub(super) fn take_ident(input: &str) -> Option<&str> {
    let trimmed = input.trim_start();
    let end = trimmed
        .char_indices()
        .take_while(|(idx, ch)| {
            if *idx == 0 {
                ch.is_ascii_alphabetic() || *ch == '_' || *ch == '$'
            } else {
                is_ident_char(*ch)
            }
        })
        .last()
        .map(|(idx, ch)| idx + ch.len_utf8())?;
    Some(&trimmed[..end])
}

pub(super) fn starts_with_control_keyword(s: &str) -> bool {
    [
        "if", "else", "for", "while", "switch", "catch", "try", "return", "throw", "new", "await",
        "yield", "typeof", "delete",
    ]
    .iter()
    .any(|kw| strip_keyword(s, kw).is_some())
}

pub(super) fn skip_angle_generics(s: &str) -> &str {
    if !s.starts_with('<') {
        return s;
    }
    let mut depth = 0_usize;
    for (idx, ch) in s.char_indices() {
        match ch {
            '<' => depth += 1,
            '>' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return &s[idx + 1..];
                }
            }
            _ => {}
        }
    }
    s
}

pub(super) fn extract_paren_signature(s: &str) -> Option<String> {
    let start = s.find('(')?;
    let mut depth = 0_usize;
    for (rel, ch) in s[start..].char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(s[start..=start + rel].to_owned());
                }
            }
            _ => {}
        }
    }
    None
}

pub(super) fn find_tag_close(bytes: &[u8], start: usize) -> Option<usize> {
    let mut i = start;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            quote = Some(b);
        } else if b == b'>' {
            return Some(i + 1);
        }
        i += 1;
    }
    None
}

pub(super) fn take_tag_name(s: &str) -> &str {
    let end = s
        .char_indices()
        .take_while(|(idx, ch)| {
            if *idx == 0 {
                ch.is_ascii_alphabetic() || *ch == '_'
            } else {
                ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | ':' | '.')
            }
        })
        .last()
        .map(|(idx, ch)| idx + ch.len_utf8())
        .unwrap_or(0);
    &s[..end]
}

pub(super) fn is_html_void_tag(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

pub(super) fn extract_tag_signature(attr_slice: &str) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(id_val) = extract_attr_value(attr_slice, "id") {
        parts.push(format!("#{id_val}"));
    }
    if let Some(class_val) = extract_attr_value(attr_slice, "class")
        && let Some(first_cls) = class_val.split_whitespace().next()
    {
        parts.push(format!(".{first_cls}"));
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(""))
    }
}

pub(super) fn extract_attr_value<'a>(attrs: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("{key}=");
    let idx = attrs.find(&needle)?;
    let rest = attrs[idx + needle.len()..].trim_start();
    let quote = rest.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let after = &rest[1..];
    let end = after.find(quote)?;
    let val = &after[..end];
    if val.is_empty() { None } else { Some(val) }
}

pub(super) fn count_leading_closers(trimmed: &str) -> usize {
    trimmed
        .chars()
        .take_while(|c| matches!(c, '}' | ']' | ')'))
        .count()
}

pub(super) fn next_brace_depth(mut depth: usize, trimmed: &str) -> usize {
    let mut quote: Option<char> = None;
    let chars: Vec<char> = trimmed.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if let Some(q) = quote {
            if ch == '\\' && i + 1 < chars.len() {
                i += 2;
                continue;
            }
            if ch == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            break;
        }
        if ch == '"' || ch == '\'' || ch == '`' {
            quote = Some(ch);
            i += 1;
            continue;
        }
        if matches!(ch, '{' | '[') {
            depth += 1;
        } else if matches!(ch, '}' | ']') {
            depth = depth.saturating_sub(1);
        }
        i += 1;
    }
    depth
}

pub(super) fn next_markup_depth(mut depth: usize, trimmed: &str, html_voids: bool) -> usize {
    let bytes = trimmed.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        if let Some(end) = find_tag_close(bytes, i + 1) {
            let inner = trimmed[i + 1..end - 1].trim();
            if inner.starts_with('/') {
                depth = depth.saturating_sub(1);
            } else if !inner.starts_with('!') && !inner.starts_with('?') && !inner.ends_with('/') {
                let tag = take_tag_name(inner);
                if !tag.is_empty() && !(html_voids && is_html_void_tag(tag)) {
                    depth += 1;
                }
            }
            i = end;
        } else {
            break;
        }
    }
    depth
}
