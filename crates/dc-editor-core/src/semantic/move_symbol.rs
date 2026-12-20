use super::*;

/// Updated file content for an importer whose import statement was rewritten by Move Symbol.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveSymbolFileUpdate {
    pub file_path: String,
    pub updated_text: String,
}

/// Complete dry-run plan for moving a top-level symbol to another module and rewriting imports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveSymbolPlan {
    pub symbol_name: String,
    pub source_file: String,
    pub target_file: String,
    pub extracted_snippet: String,
    pub updated_source_text: String,
    pub target_append_text: String,
    pub importer_updates: Vec<MoveSymbolFileUpdate>,
}

/// Extracts top-level TS/JS or Rust symbol `symbol_name` from `source_text`, ensures `export` /
/// `pub` visibility, removes it from `source_text`, and rewrites matching imports in `importers`.
pub fn plan_move_symbol(
    source_file: &str,
    source_text: &str,
    symbol_name: &str,
    target_file: &str,
    importers: &[(String, String)],
) -> DcResult<MoveSymbolPlan> {
    let symbol = symbol_name.trim();
    if symbol.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Symbol name cannot be empty",
        ));
    }
    if source_file == target_file {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Target file must differ from source file",
        ));
    }

    let is_rust = source_file.ends_with(".rs") || target_file.ends_with(".rs");
    let lines: Vec<&str> = source_text.lines().collect();

    let (start_line, end_line) =
        find_top_level_symbol_lines(&lines, symbol, is_rust).ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Top-level symbol '{symbol}' not found in '{source_file}'"),
            )
        })?;

    let raw_snippet = lines[start_line..=end_line].join("\n");
    let extracted_snippet = ensure_symbol_visibility(&raw_snippet, is_rust);

    // Build updated source text removing the moved symbol cleanly.
    let mut remaining_lines: Vec<String> = Vec::with_capacity(lines.len());
    for (idx, line) in lines.iter().enumerate() {
        if idx >= start_line && idx <= end_line {
            continue;
        }
        // Collapse double blank lines left around removed declaration.
        if idx == end_line + 1
            && line.trim().is_empty()
            && remaining_lines.last().is_some_and(|l| l.trim().is_empty())
        {
            continue;
        }
        remaining_lines.push((*line).to_owned());
    }
    let mut updated_source_text = remaining_lines
        .join("\n")
        .trim_start_matches('\n')
        .to_owned();
    if source_text.ends_with('\n') && !updated_source_text.is_empty() {
        updated_source_text.push('\n');
    }

    // If remaining code in source still references the moved symbol, insert an import from target.
    if contains_identifier(&updated_source_text, symbol) {
        let import_line = if is_rust {
            let target_mod = rust_module_stem(target_file);
            format!("use crate::{target_mod}::{symbol};")
        } else {
            let rel = compute_relative_ts_import(source_file, target_file);
            format!("import {{ {symbol} }} from '{rel}';")
        };
        updated_source_text = if updated_source_text.is_empty() {
            format!("{import_line}\n")
        } else {
            format!("{import_line}\n{updated_source_text}")
        };
    }

    let target_append_text = format!("\n{extracted_snippet}\n");

    // Rewrite importers
    let mut importer_updates = Vec::new();
    for (importer_path, importer_text) in importers {
        let rewritten = if is_rust {
            rewrite_rust_importer(importer_text, source_file, target_file, symbol)
        } else {
            rewrite_ts_importer(importer_path, importer_text, target_file, symbol)
        };
        if rewritten != *importer_text {
            importer_updates.push(MoveSymbolFileUpdate {
                file_path: importer_path.clone(),
                updated_text: rewritten,
            });
        }
    }

    Ok(MoveSymbolPlan {
        symbol_name: symbol.to_owned(),
        source_file: source_file.to_owned(),
        target_file: target_file.to_owned(),
        extracted_snippet,
        updated_source_text,
        target_append_text,
        importer_updates,
    })
}

pub(super) fn find_top_level_symbol_lines(
    lines: &[&str],
    symbol: &str,
    is_rust: bool,
) -> Option<(usize, usize)> {
    // Prefer genuine Tree-sitter AST bounds so braces in raw strings, regexes, or block comments
    // never corrupt symbol extraction.
    let lang = if is_rust {
        crate::LanguageId::Rust
    } else {
        crate::LanguageId::TypeScript
    };
    let joined = lines.join("\n");
    let tree = crate::ast::parse_syntax_tree(&joined, lang);
    if let Some(node) = tree
        .root
        .children
        .iter()
        .find(|n| n.name.as_deref() == Some(symbol))
    {
        let start_idx = node
            .start_line
            .saturating_sub(1)
            .min(lines.len().saturating_sub(1));
        let end_idx = node
            .end_line
            .saturating_sub(1)
            .min(lines.len().saturating_sub(1));
        return Some((start_idx, end_idx.max(start_idx)));
    }

    let mut brace_depth = 0_usize;

    for (idx, line) in lines.iter().enumerate() {
        if brace_depth == 0 && matches_symbol_declaration(line, symbol, is_rust) {
            let mut end_idx = idx;
            let mut local_depth = brace_delta_in_line(line);
            let mut saw_open_brace = line.contains('{');

            if saw_open_brace && local_depth == 0 {
                return Some((idx, idx));
            }
            if !saw_open_brace && line.trim_end().ends_with(';') {
                return Some((idx, idx));
            }

            while end_idx + 1 < lines.len() {
                end_idx += 1;
                let cur = lines[end_idx];
                if cur.contains('{') {
                    saw_open_brace = true;
                }
                local_depth += brace_delta_in_line(cur);
                if saw_open_brace && local_depth <= 0 {
                    return Some((idx, end_idx));
                }
                if !saw_open_brace && cur.trim_end().ends_with(';') {
                    return Some((idx, end_idx));
                }
            }
            return Some((idx, end_idx));
        }

        let delta = brace_delta_in_line(line);
        if delta >= 0 {
            brace_depth = brace_depth.saturating_add(delta as usize);
        } else {
            brace_depth = brace_depth.saturating_sub(delta.unsigned_abs());
        }
    }

    None
}

pub(super) fn brace_delta_in_line(line: &str) -> isize {
    let mut delta = 0_isize;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0_usize;

    while i < chars.len() {
        let ch = chars[i];
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            break;
        }
        if matches!(ch, '"' | '\'' | '`') {
            quote = Some(ch);
            i += 1;
            continue;
        }
        if ch == '{' {
            delta += 1;
        } else if ch == '}' {
            delta -= 1;
        }
        i += 1;
    }

    delta
}

pub(super) fn matches_symbol_declaration(line: &str, symbol: &str, is_rust: bool) -> bool {
    let trimmed = line.trim_start();
    if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with("/*") {
        return false;
    }

    let mut rest = trimmed;
    if is_rust {
        loop {
            rest = rest.trim_start();
            if let Some(after_pub) = rest.strip_prefix("pub") {
                if after_pub.starts_with('(')
                    && let Some(close) = after_pub.find(')')
                {
                    rest = &after_pub[close + 1..];
                    continue;
                }
                if after_pub.chars().next().is_some_and(char::is_whitespace) {
                    rest = after_pub;
                    continue;
                }
            }
            let mut stripped = false;
            for kw in ["async", "const", "unsafe"] {
                if let Some(after) = strip_word(rest, kw) {
                    // `const NAME:` is a const item, not a modifier before `fn`
                    if kw == "const" && !after.trim_start().starts_with("fn") {
                        break;
                    }
                    rest = after;
                    stripped = true;
                    break;
                }
            }
            if !stripped {
                break;
            }
        }
        for decl_kw in ["fn", "struct", "enum", "trait", "type", "const", "static"] {
            if let Some(after) = strip_word(rest, decl_kw) {
                return extract_leading_ident(after.trim_start()) == symbol;
            }
        }
        false
    } else {
        loop {
            rest = rest.trim_start();
            let mut stripped = false;
            for kw in ["export", "default", "declare", "abstract", "async"] {
                if let Some(after) = strip_word(rest, kw) {
                    rest = after;
                    stripped = true;
                    break;
                }
            }
            if !stripped {
                break;
            }
        }
        for decl_kw in [
            "function",
            "class",
            "interface",
            "type",
            "enum",
            "const",
            "let",
            "var",
        ] {
            if let Some(after) = strip_word(rest, decl_kw) {
                return extract_leading_ident(after.trim_start()) == symbol;
            }
        }
        false
    }
}

pub(super) fn strip_word<'a>(input: &'a str, kw: &str) -> Option<&'a str> {
    let rest = input.strip_prefix(kw)?;
    if rest.chars().next().is_some_and(char::is_whitespace) {
        Some(rest)
    } else {
        None
    }
}

pub(super) fn extract_leading_ident(s: &str) -> &str {
    let end = s
        .char_indices()
        .find(|&(_, c)| !(c.is_ascii_alphanumeric() || c == '_' || c == '$'))
        .map_or(s.len(), |(idx, _)| idx);
    &s[..end]
}

pub(super) fn ensure_symbol_visibility(snippet: &str, is_rust: bool) -> String {
    let trimmed = snippet.trim_start();
    if is_rust {
        if trimmed.starts_with("pub ") || trimmed.starts_with("pub(") {
            snippet.to_owned()
        } else {
            let lead_len = snippet.len() - trimmed.len();
            format!("{}pub {trimmed}", &snippet[..lead_len])
        }
    } else if trimmed.starts_with("export ") {
        snippet.to_owned()
    } else {
        let lead_len = snippet.len() - trimmed.len();
        format!("{}export {trimmed}", &snippet[..lead_len])
    }
}

pub(super) fn contains_identifier(text: &str, ident: &str) -> bool {
    let mut start = 0_usize;
    while let Some(rel) = text[start..].find(ident) {
        let abs = start + rel;
        let end = abs + ident.len();
        let before_ok = abs == 0
            || !text[..abs]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$');
        let after_ok = end == text.len()
            || !text[end..]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$');
        if before_ok && after_ok {
            return true;
        }
        start = end;
    }
    false
}

pub(super) fn strip_ts_ext(path: &str) -> String {
    let normalized = path.replace('\\', "/");
    for ext in [".tsx", ".ts", ".mts", ".cts", ".jsx", ".js", ".mjs", ".cjs"] {
        if let Some(stem) = normalized.strip_suffix(ext) {
            return stem.to_owned();
        }
    }
    normalized
}

pub(super) fn compute_relative_ts_import(from_file: &str, to_file: &str) -> String {
    let from_norm = from_file.replace('\\', "/");
    let to_no_ext = strip_ts_ext(to_file);

    let from_parts: Vec<&str> = from_norm
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    let from_dir = if from_parts.len() > 1 {
        &from_parts[..from_parts.len() - 1]
    } else {
        &[][..]
    };
    let to_parts: Vec<&str> = to_no_ext
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();

    let mut common = 0_usize;
    while common < from_dir.len() && common < to_parts.len() && from_dir[common] == to_parts[common]
    {
        common += 1;
    }

    let up_count = from_dir.len().saturating_sub(common);
    let mut rel_parts: Vec<String> = Vec::new();
    if up_count == 0 {
        rel_parts.push(".".to_owned());
    } else {
        for _ in 0..up_count {
            rel_parts.push("..".to_owned());
        }
    }
    for part in &to_parts[common..] {
        rel_parts.push((*part).to_owned());
    }
    rel_parts.join("/")
}

pub(super) fn rust_module_stem(file_path: &str) -> String {
    Path::new(file_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("module")
        .to_owned()
}

pub(super) fn rewrite_ts_importer(
    importer_path: &str,
    importer_text: &str,
    target_file: &str,
    symbol: &str,
) -> String {
    let new_spec = compute_relative_ts_import(importer_path, target_file);
    let mut out_lines: Vec<String> = Vec::new();

    for line in importer_text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("import ")
            && let (Some(brace_open), Some(brace_close), Some(from_idx)) =
                (trimmed.find('{'), trimmed.find('}'), trimmed.find(" from "))
            && brace_open < brace_close
            && brace_close < from_idx
        {
            let inner = &trimmed[brace_open + 1..brace_close];
            let items: Vec<&str> = inner
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();

            let mut matched_item: Option<&str> = None;
            let mut remaining: Vec<&str> = Vec::new();
            for item in items {
                let imported_name = item.split_whitespace().next().unwrap_or("");
                if imported_name == symbol {
                    matched_item = Some(item);
                } else {
                    remaining.push(item);
                }
            }

            if let Some(moved) = matched_item {
                let after_from = trimmed[from_idx + 6..].trim();
                let quote = if after_from.starts_with('"') {
                    '"'
                } else {
                    '\''
                };
                let has_semi = trimmed.ends_with(';');
                let semi = if has_semi { ";" } else { "" };

                if remaining.is_empty() {
                    out_lines.push(format!(
                        "import {{ {moved} }} from {quote}{new_spec}{quote}{semi}"
                    ));
                } else {
                    let old_tail = &trimmed[from_idx..];
                    out_lines.push(format!("import {{ {} }}{old_tail}", remaining.join(", ")));
                    out_lines.push(format!(
                        "import {{ {moved} }} from {quote}{new_spec}{quote}{semi}"
                    ));
                }
                continue;
            }
        }
        out_lines.push(line.to_owned());
    }

    let mut result = out_lines.join("\n");
    if importer_text.ends_with('\n') && !result.ends_with('\n') {
        result.push('\n');
    }
    result
}

pub(super) fn rewrite_rust_importer(
    importer_text: &str,
    source_file: &str,
    target_file: &str,
    symbol: &str,
) -> String {
    let source_mod = rust_module_stem(source_file);
    let target_mod = rust_module_stem(target_file);
    let mut out_lines: Vec<String> = Vec::new();

    for line in importer_text.lines() {
        let trimmed = line.trim();
        let needle_single = format!("::{source_mod}::{symbol};");
        if trimmed.starts_with("use ") && trimmed.contains(&needle_single) {
            out_lines.push(line.replace(&needle_single, &format!("::{target_mod}::{symbol};")));
            continue;
        }
        let needle_group = format!("::{source_mod}::{{");
        if trimmed.starts_with("use ")
            && let Some(group_pos) = trimmed.find(&needle_group)
            && let Some(close_brace) = trimmed[group_pos..].find('}')
        {
            let prefix = &trimmed[..group_pos];
            let list_start = group_pos + needle_group.len();
            let list_end = group_pos + close_brace;
            let items: Vec<&str> = trimmed[list_start..list_end]
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();

            if items.contains(&symbol) {
                let remaining: Vec<&str> = items.into_iter().filter(|&s| s != symbol).collect();
                if remaining.is_empty() {
                    out_lines.push(format!("{prefix}::{target_mod}::{symbol};"));
                } else {
                    out_lines.push(format!(
                        "{prefix}::{source_mod}::{{{}}};",
                        remaining.join(", ")
                    ));
                    out_lines.push(format!("{prefix}::{target_mod}::{symbol};"));
                }
                continue;
            }
        }
        out_lines.push(line.to_owned());
    }

    let mut result = out_lines.join("\n");
    if importer_text.ends_with('\n') && !result.ends_with('\n') {
        result.push('\n');
    }
    result
}
