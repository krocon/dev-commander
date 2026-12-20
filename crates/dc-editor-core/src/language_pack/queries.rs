use super::*;

/// Maps standard Tree-sitter highlight capture names (nvim-treesitter / Helix / Zed)
/// to Dev Commander's [`TokenKind`] (`--syn-*` design tokens).
#[must_use]
pub fn capture_name_to_token_kind(capture: &str) -> TokenKind {
    let root = capture.split('.').next().unwrap_or(capture);
    match capture {
        "none" | "nospell" | "spell" => return TokenKind::Plain,
        "variable.builtin" | "variable.parameter.builtin" => return TokenKind::Keyword,
        "variable.member" | "variable.field" => return TokenKind::Property,
        "constant.builtin" => return TokenKind::Keyword,
        "text.title" | "markup.heading" => return TokenKind::Keyword,
        "text.uri" | "markup.link.url" => return TokenKind::String,
        "text.literal" | "markup.raw" => return TokenKind::String,
        _ => {}
    }
    match root {
        "keyword" | "conditional" | "repeat" | "include" | "exception" | "storageclass"
        | "preproc" | "define" | "boolean" => TokenKind::Keyword,
        "string" | "character" | "text" | "markup" => TokenKind::String,
        "number" | "float" => TokenKind::Number,
        "type" | "constructor" | "module" | "namespace" | "tag" | "label" => TokenKind::Type,
        "function" | "method" => TokenKind::Function,
        "property" | "field" | "attribute" | "constant" => TokenKind::Property,
        "comment" => TokenKind::Comment,
        "operator" | "punctuation" => TokenKind::Operator,
        _ => TokenKind::Plain,
    }
}

/// Highlights a single line using a compiled language pack's `highlights.scm` query.
///
/// Restricted strictly to `line_start_byte..line_end_byte` via `QueryCursor::set_byte_range`
/// so highlighting stays `O(line)` regardless of total document size.
#[must_use]
pub fn highlight_line_with_pack_query(
    pack: &CompiledLanguagePack,
    tree: &Tree,
    rope: &ropey::Rope,
    line_idx: usize,
    line_text: &str,
) -> Vec<HighlightSpan> {
    if line_text.is_empty() {
        return Vec::new();
    }
    let Some(query) = pack.highlights.as_ref() else {
        return Vec::new();
    };
    if line_idx >= rope.len_lines() {
        return Vec::new();
    }
    let line_start_byte = rope.line_to_byte(line_idx);
    let line_end_byte = line_start_byte.saturating_add(line_text.len());
    if line_end_byte <= line_start_byte {
        return Vec::new();
    }

    let char_count = line_text.chars().count();
    let mut cell_kinds = vec![TokenKind::Plain; char_count];

    let mut cursor = QueryCursor::new();
    cursor.set_byte_range(line_start_byte..line_end_byte);
    let capture_names = query.capture_names();

    let provider = |node: tree_sitter::Node<'_>| {
        let start = node.start_byte();
        let end = node.end_byte();
        let slice = if start < end && end <= rope.len_bytes() {
            rope.byte_slice(start..end).to_string()
        } else {
            String::new()
        };
        std::iter::once(slice.into_bytes())
    };

    let mut captures = cursor.captures(query, tree.root_node(), provider);
    while let Some((m, cap_idx)) = captures.next() {
        let cap = m.captures[*cap_idx];
        let Some(name) = capture_names.get(cap.index as usize) else {
            continue;
        };
        if name.starts_with('_') {
            continue;
        }
        let kind = capture_name_to_token_kind(name);
        if kind == TokenKind::Plain {
            continue;
        }
        let node = cap.node;
        let s_byte = node.start_byte().max(line_start_byte);
        let e_byte = node.end_byte().min(line_end_byte);
        if e_byte <= s_byte {
            continue;
        }
        let rel_start = s_byte - line_start_byte;
        let rel_end = e_byte - line_start_byte;
        let start_col = byte_to_char_col(line_text, rel_start);
        let end_col = byte_to_char_col(line_text, rel_end).min(char_count);
        for slot in cell_kinds.iter_mut().take(end_col).skip(start_col) {
            *slot = kind;
        }
    }

    collapse_cell_kinds(&cell_kinds)
}

/// Highlights a single line when the full document text is available as `&str`.
#[must_use]
pub fn highlight_line_str_with_pack_query(
    pack: &CompiledLanguagePack,
    tree: &Tree,
    source: &str,
    line_start_byte: usize,
    line_text: &str,
) -> Vec<HighlightSpan> {
    if line_text.is_empty() {
        return Vec::new();
    }
    let Some(query) = pack.highlights.as_ref() else {
        return Vec::new();
    };
    let line_end_byte = line_start_byte
        .saturating_add(line_text.len())
        .min(source.len());
    if line_end_byte <= line_start_byte {
        return Vec::new();
    }

    let char_count = line_text.chars().count();
    let mut cell_kinds = vec![TokenKind::Plain; char_count];

    let mut cursor = QueryCursor::new();
    cursor.set_byte_range(line_start_byte..line_end_byte);
    let capture_names = query.capture_names();
    let source_bytes = source.as_bytes();

    let mut captures = cursor.captures(query, tree.root_node(), source_bytes);
    while let Some((m, cap_idx)) = captures.next() {
        let cap = m.captures[*cap_idx];
        let Some(name) = capture_names.get(cap.index as usize) else {
            continue;
        };
        if name.starts_with('_') {
            continue;
        }
        let kind = capture_name_to_token_kind(name);
        if kind == TokenKind::Plain {
            continue;
        }
        let node = cap.node;
        let s_byte = node.start_byte().max(line_start_byte);
        let e_byte = node.end_byte().min(line_end_byte);
        if e_byte <= s_byte {
            continue;
        }
        let rel_start = s_byte - line_start_byte;
        let rel_end = e_byte - line_start_byte;
        let start_col = byte_to_char_col(line_text, rel_start);
        let end_col = byte_to_char_col(line_text, rel_end).min(char_count);
        for slot in cell_kinds.iter_mut().take(end_col).skip(start_col) {
            *slot = kind;
        }
    }

    collapse_cell_kinds(&cell_kinds)
}

/// Extracts folding ranges using a compiled language pack's `folds.scm` query.
#[must_use]
pub fn extract_folds_with_pack_query(
    pack: &CompiledLanguagePack,
    tree: &Tree,
    source: &str,
) -> Vec<FoldRange> {
    let Some(query) = pack.folds.as_ref() else {
        return Vec::new();
    };
    let mut cursor = QueryCursor::new();
    let mut seen_starts = std::collections::BTreeSet::new();
    let mut folds = Vec::new();
    let capture_names = query.capture_names();
    let mut captures = cursor.captures(query, tree.root_node(), source.as_bytes());
    while let Some((m, cap_idx)) = captures.next() {
        let cap = m.captures[*cap_idx];
        let Some(name) = capture_names.get(cap.index as usize) else {
            continue;
        };
        if *name != "fold" {
            continue;
        }
        let node = cap.node;
        let start_line = node.start_position().row + 1;
        let end_line = node.end_position().row + 1;
        if end_line <= start_line || !seen_starts.insert(start_line) {
            continue;
        }
        let kind = if node.kind().contains("comment") {
            FoldKind::Comment
        } else if node.kind().contains("import") {
            FoldKind::Imports
        } else {
            FoldKind::Block
        };
        folds.push(FoldRange {
            start_line,
            end_line,
            kind,
            label: format!("... ({} lines)", end_line.saturating_sub(start_line)),
            collapsed: false,
        });
    }
    folds.sort_by_key(|f| (f.start_line, f.end_line));
    folds
}

/// Extracts outline symbols using a compiled language pack's `outline.scm` query.
#[must_use]
pub fn extract_outline_symbols_with_pack_query(
    pack: &CompiledLanguagePack,
    tree: &Tree,
    source: &str,
) -> Vec<PackOutlineSymbol> {
    let Some(query) = pack.outline.as_ref() else {
        return Vec::new();
    };
    let mut cursor = QueryCursor::new();
    let capture_names = query.capture_names();
    let mut matches = cursor.matches(query, tree.root_node(), source.as_bytes());
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();

    while let Some(m) = matches.next() {
        let mut def_node = None;
        let mut def_kind = "symbol";
        let mut name_node = None;

        for cap in m.captures {
            let Some(cap_name) = capture_names.get(cap.index as usize) else {
                continue;
            };
            if *cap_name == "name" {
                name_node = Some(cap.node);
            } else if let Some(rest) = cap_name.strip_prefix("definition.") {
                def_node = Some(cap.node);
                def_kind = rest;
            } else if *cap_name == "item" && def_node.is_none() {
                def_node = Some(cap.node);
            }
        }

        let Some(item_node) = def_node.or(name_node) else {
            continue;
        };
        let raw_name = name_node
            .and_then(|n| source.get(n.byte_range()))
            .or_else(|| {
                let text = source.get(item_node.byte_range())?;
                text.lines().next()
            })
            .unwrap_or("")
            .trim()
            .trim_matches('"')
            .trim_matches('\'')
            .to_owned();
        if raw_name.is_empty() {
            continue;
        }
        let start = item_node.start_position();
        let end = item_node.end_position();
        let key = (start.row, start.column, raw_name.clone());
        if !seen.insert(key) {
            continue;
        }

        let sig_raw = source.get(item_node.byte_range()).unwrap_or("");
        let first_line = sig_raw
            .split(['{', '\n'])
            .next()
            .unwrap_or(sig_raw)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let signature = if first_line.chars().count() <= 160 {
            first_line
        } else {
            let mut s: String = first_line.chars().take(157).collect();
            s.push_str("...");
            s
        };

        out.push(PackOutlineSymbol {
            name: raw_name,
            kind: def_kind.to_owned(),
            signature,
            start_line: start.row + 1,
            start_col: start.column,
            end_line: end.row + 1,
            end_col: end.column,
            start_byte: item_node.start_byte(),
            end_byte: item_node.end_byte(),
        });
    }

    out.sort_by_key(|s| (s.start_line, s.start_col));
    out
}

/// High-level helper used by `dc-index`: parses `text` with `pack_id` and extracts symbols
/// generically via the pack's `outline.scm` query.
pub fn extract_outline_symbols_for_pack(
    pack_id: &str,
    text: &str,
) -> Option<Vec<PackOutlineSymbol>> {
    let (pack, tree) = parse_str_with_wasm_pack(pack_id, text, None).ok()??;
    Some(extract_outline_symbols_with_pack_query(&pack, &tree, text))
}

/// Projects `outline.scm` symbols into [`AstNode`] entries for the Super-Editor Structure panel.
#[must_use]
pub fn extract_ast_nodes_with_pack_query(
    pack: &CompiledLanguagePack,
    tree: &Tree,
    source: &str,
) -> Vec<AstNode> {
    extract_outline_symbols_with_pack_query(pack, tree, source)
        .into_iter()
        .enumerate()
        .map(|(idx, sym)| {
            let kind = match sym.kind.as_str() {
                "function" => AstNodeKind::Function,
                "method" => AstNodeKind::Method,
                "class" | "service" | "resource" => AstNodeKind::Class,
                "struct" => AstNodeKind::Struct,
                "interface" => AstNodeKind::Interface,
                "enum" => AstNodeKind::Enum,
                "type" => AstNodeKind::Struct,
                "module" | "section" => AstNodeKind::Module,
                "constant" => AstNodeKind::Constant,
                "field" | "property" => AstNodeKind::Property,
                _ => AstNodeKind::Block,
            };
            AstNode {
                id: idx + 1,
                kind,
                name: Some(sym.name),
                signature: Some(sym.signature),
                start_line: sym.start_line,
                end_line: sym.end_line,
                start_col: sym.start_col,
                end_col: sym.end_col,
                start_byte: sym.start_byte,
                end_byte: sym.end_byte,
                children: Vec::new(),
            }
        })
        .collect()
}

pub(super) fn byte_to_char_col(line: &str, byte_col: usize) -> usize {
    let mut safe = byte_col.min(line.len());
    while safe > 0 && !line.is_char_boundary(safe) {
        safe -= 1;
    }
    line[..safe].chars().count()
}

pub(super) fn collapse_cell_kinds(cells: &[TokenKind]) -> Vec<HighlightSpan> {
    let mut spans = Vec::new();
    let mut idx = 0_usize;
    while idx < cells.len() {
        let kind = cells[idx];
        let start = idx;
        while idx < cells.len() && cells[idx] == kind {
            idx += 1;
        }
        if kind != TokenKind::Plain {
            spans.push(HighlightSpan {
                start_col: start,
                end_col: idx,
                token_kind: kind,
            });
        }
    }
    spans
}
