use super::*;

/// Extracts the hierarchical Structure / Outline symbol tree for `text` and `lang`.
pub fn extract_structure_outline(text: &str, lang: LanguageId) -> Vec<SymbolNode> {
    let tree = parse_syntax_tree(text, lang);
    extract_structure_from_tree(&tree)
}

/// Converts a parsed `SyntaxTree` into a hierarchical `Vec<SymbolNode>`.
pub fn extract_structure_from_tree(tree: &SyntaxTree) -> Vec<SymbolNode> {
    collect_symbols_from_nodes(&tree.root.children)
}

pub(super) fn collect_symbols_from_nodes(nodes: &[AstNode]) -> Vec<SymbolNode> {
    let mut out = Vec::new();
    for node in nodes {
        let child_symbols = collect_symbols_from_nodes(&node.children);
        if let Some((kind, name)) = ast_node_to_symbol(node) {
            out.push(SymbolNode {
                kind,
                name,
                signature: node.signature.clone(),
                start_line: node.start_line,
                end_line: node.end_line,
                children: child_symbols,
            });
        } else {
            out.extend(child_symbols);
        }
    }
    out
}

pub(super) fn ast_node_to_symbol(node: &AstNode) -> Option<(SymbolKind, String)> {
    let kind = match node.kind {
        AstNodeKind::Module => SymbolKind::Module,
        AstNodeKind::Class => SymbolKind::Class,
        AstNodeKind::Interface => SymbolKind::Interface,
        AstNodeKind::Struct => SymbolKind::Struct,
        AstNodeKind::Enum => SymbolKind::Enum,
        AstNodeKind::Trait => SymbolKind::Trait,
        AstNodeKind::Impl => SymbolKind::Impl,
        AstNodeKind::Function => SymbolKind::Function,
        AstNodeKind::Method => SymbolKind::Method,
        AstNodeKind::Property => SymbolKind::Property,
        AstNodeKind::Constant => SymbolKind::Constant,
        AstNodeKind::Variable => SymbolKind::Variable,
        AstNodeKind::RuleSet | AstNodeKind::AtRule => SymbolKind::Selector,
        AstNodeKind::SqlStatement => {
            let is_ddl = node
                .signature
                .as_deref()
                .is_some_and(|sig| sig.starts_with("CREATE") || sig.starts_with("ALTER"));
            if is_ddl {
                SymbolKind::Table
            } else {
                SymbolKind::Query
            }
        }
        AstNodeKind::Tag => SymbolKind::Tag,
        AstNodeKind::JsonPair => SymbolKind::Key,
        AstNodeKind::Heading => SymbolKind::Heading,
        AstNodeKind::Document
        | AstNodeKind::ImportGroup
        | AstNodeKind::Block
        | AstNodeKind::Statement
        | AstNodeKind::JsonObject
        | AstNodeKind::JsonArray
        | AstNodeKind::CodeFence
        | AstNodeKind::Comment => return None,
    };
    let name = node.name.clone()?;
    Some((kind, name))
}

/// Expands `selection` outward to the next enclosing AST scope (word -> line -> node -> parent -> document).
pub fn extend_selection(tree: &SyntaxTree, selection: SelectionRange) -> SelectionRange {
    let mut candidates = Vec::new();

    // Candidate 1: identifier word under cursor if selection is collapsed or inside a word.
    if selection.start_line == selection.end_line
        && let Some(line_text) = tree.line_text(selection.start_line)
        && let Some((word_start, word_end)) = word_bounds_at_col(line_text, selection.start_col)
    {
        let word_sel = SelectionRange::new(
            selection.start_line,
            word_start,
            selection.start_line,
            word_end,
        );
        if word_sel.strictly_larger_than(selection) {
            candidates.push(word_sel);
        }
    }

    // Candidate 2: trimmed non-whitespace content of the current line (plus full line when no TS tree).
    if selection.start_line == selection.end_line
        && let Some(line_text) = tree.line_text(selection.start_line)
    {
        let trimmed_start = line_text.chars().take_while(|c| c.is_whitespace()).count();
        let trimmed_end = line_text.trim_end().chars().count();
        if trimmed_start < trimmed_end {
            let line_inner = SelectionRange::new(
                selection.start_line,
                trimmed_start,
                selection.start_line,
                trimmed_end,
            );
            if line_inner.strictly_larger_than(selection) {
                candidates.push(line_inner);
            }
        }
        if tree.ts_tree.is_none() {
            let full_line = SelectionRange::new(
                selection.start_line,
                0,
                selection.start_line,
                line_text.chars().count(),
            );
            if full_line.strictly_larger_than(selection) {
                candidates.push(full_line);
            }
        }
    }

    // Candidate 3..N: genuine Tree-sitter AST ancestors + structural AST nodes strictly containing `selection`.
    if let Some(ref ts) = tree.ts_tree {
        for range in ts_selection_ancestors(ts, &tree.lines, selection) {
            if range.strictly_larger_than(selection) {
                candidates.push(range);
            }
        }
    }
    collect_enclosing_ranges(&tree.root, selection, &mut candidates);

    candidates
        .into_iter()
        .min_by_key(|r| selection_span_score(*r))
        .unwrap_or(selection)
}

/// Shrinks `selection` inward to the largest child AST scope strictly contained within `selection`.
pub fn shrink_selection(tree: &SyntaxTree, selection: SelectionRange) -> SelectionRange {
    let mut candidates = Vec::new();
    collect_contained_ranges(&tree.root, selection, &mut candidates);

    if let Some(best) = candidates
        .into_iter()
        .max_by_key(|r| selection_span_score(*r))
    {
        return best;
    }

    // If no smaller AST node exists, shrink from full line to trimmed line or word.
    if selection.start_line == selection.end_line
        && let Some(line_text) = tree.line_text(selection.start_line)
    {
        let trimmed_start = line_text.chars().take_while(|c| c.is_whitespace()).count();
        let trimmed_end = line_text.trim_end().chars().count();
        if trimmed_start < trimmed_end {
            let trimmed = SelectionRange::new(
                selection.start_line,
                trimmed_start,
                selection.start_line,
                trimmed_end,
            );
            if selection.strictly_larger_than(trimmed) {
                return trimmed;
            }
        }
        if let Some((ws, we)) = word_bounds_at_col(line_text, trimmed_start) {
            let word = SelectionRange::new(selection.start_line, ws, selection.start_line, we);
            if selection.strictly_larger_than(word) {
                return word;
            }
        }
    }

    // Collapse to caret at start of selection as final shrink step.
    SelectionRange::new(
        selection.start_line,
        selection.start_col,
        selection.start_line,
        selection.start_col,
    )
}

pub(super) fn collect_enclosing_ranges(
    node: &AstNode,
    selection: SelectionRange,
    out: &mut Vec<SelectionRange>,
) {
    let range = SelectionRange::new(node.start_line, node.start_col, node.end_line, node.end_col);
    if range.strictly_larger_than(selection) {
        out.push(range);
    }
    if range.contains(selection) {
        for child in &node.children {
            collect_enclosing_ranges(child, selection, out);
        }
    }
}

pub(super) fn collect_contained_ranges(
    node: &AstNode,
    selection: SelectionRange,
    out: &mut Vec<SelectionRange>,
) {
    let range = SelectionRange::new(node.start_line, node.start_col, node.end_line, node.end_col);
    if selection.strictly_larger_than(range) {
        out.push(range);
    }
    for child in &node.children {
        collect_contained_ranges(child, selection, out);
    }
}

pub(super) fn selection_span_score(range: SelectionRange) -> (usize, usize) {
    let line_span = range.end_line.saturating_sub(range.start_line);
    let col_span = if line_span == 0 {
        range.end_col.saturating_sub(range.start_col)
    } else {
        range.end_col + 10_000
    };
    (line_span, col_span)
}

/// Moves the AST statement/block at 1-based `line` up past its previous sibling.
/// Returns `Some((updated_text, new_start_line))` or `None` if already at the top of its scope.
pub fn move_statement_up(text: &str, lang: LanguageId, line: usize) -> Option<(String, usize)> {
    move_statement(text, lang, line, true)
}

/// Moves the AST statement/block at 1-based `line` down past its next sibling.
/// Returns `Some((updated_text, new_start_line))` or `None` if already at the bottom of its scope.
pub fn move_statement_down(text: &str, lang: LanguageId, line: usize) -> Option<(String, usize)> {
    move_statement(text, lang, line, false)
}

pub(super) fn move_statement(
    text: &str,
    lang: LanguageId,
    line: usize,
    up: bool,
) -> Option<(String, usize)> {
    let tree = parse_syntax_tree(text, lang);
    let mut lines: Vec<&str> = text.split('\n').collect();
    if line == 0 || line > lines.len() {
        return None;
    }

    let (curr_range, swap_range) =
        find_sibling_swap_ranges(&tree.root, line, up).or_else(|| {
            let idx = line - 1;
            if up && idx > 0 {
                Some(((line, line), (line - 1, line - 1)))
            } else if !up && idx + 1 < lines.len() {
                Some(((line, line), (line + 1, line + 1)))
            } else {
                None
            }
        })?;

    let (first, second) = if up {
        (swap_range, curr_range)
    } else {
        (curr_range, swap_range)
    };

    if first.0 == 0 || second.1 > lines.len() || first.1 >= second.0 {
        return None;
    }

    let first_start = first.0 - 1;
    let first_end = first.1; // exclusive
    let second_start = second.0 - 1;
    let second_end = second.1; // exclusive

    let first_block: Vec<&str> = lines[first_start..first_end].to_vec();
    let between_block: Vec<&str> = lines[first_end..second_start].to_vec();
    let second_block: Vec<&str> = lines[second_start..second_end].to_vec();

    let mut rebuilt = Vec::with_capacity(lines.len());
    rebuilt.extend_from_slice(&lines[..first_start]);
    rebuilt.extend_from_slice(&second_block);
    rebuilt.extend_from_slice(&between_block);
    rebuilt.extend_from_slice(&first_block);
    rebuilt.extend_from_slice(&lines[second_end..]);
    lines = rebuilt;

    let new_line = if up {
        first.0
    } else {
        first.0 + second_block.len() + between_block.len()
    };

    Some((lines.join("\n"), new_line))
}

pub(super) fn find_sibling_swap_ranges(
    parent: &AstNode,
    line: usize,
    up: bool,
) -> Option<((usize, usize), (usize, usize))> {
    for (idx, child) in parent.children.iter().enumerate() {
        if line >= child.start_line && line <= child.end_line {
            // Try deeper sibling container first if the cursor is strictly inside a child's body.
            if let Some(inner) = find_sibling_swap_ranges(child, line, up) {
                return Some(inner);
            }
            if up && idx > 0 {
                let prev = &parent.children[idx - 1];
                return Some((
                    (child.start_line, child.end_line),
                    (prev.start_line, prev.end_line),
                ));
            }
            if !up && idx + 1 < parent.children.len() {
                let next = &parent.children[idx + 1];
                return Some((
                    (child.start_line, child.end_line),
                    (next.start_line, next.end_line),
                ));
            }
            return None;
        }
    }
    None
}

/// Surrounds 1-based lines `start_line..=end_line` with a `SurroundKind` template.
pub fn surround_with(
    text: &str,
    start_line: usize,
    end_line: usize,
    kind: SurroundKind,
    indent_unit: &str,
) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    if lines.is_empty() || start_line == 0 || start_line > lines.len() {
        return text.to_owned();
    }
    let s_idx = start_line.saturating_sub(1);
    let e_idx = end_line.max(start_line).min(lines.len()) - 1;

    let base_indent = lines[s_idx..=e_idx]
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| leading_whitespace(l))
        .min_by_key(|ws| ws.len())
        .unwrap_or("");

    let mut out = Vec::with_capacity(lines.len() + 3);
    for line in &lines[..s_idx] {
        out.push((*line).to_owned());
    }

    let (open_line, close_line) = match kind {
        SurroundKind::TryCatch => (
            format!("{base_indent}try {{"),
            format!(
                "{base_indent}}} catch (err) {{\n{base_indent}{indent_unit}// handle error\n{base_indent}}}"
            ),
        ),
        SurroundKind::IfBlock => (
            format!("{base_indent}if (condition) {{"),
            format!("{base_indent}}}"),
        ),
        SurroundKind::Block => (format!("{base_indent}{{"), format!("{base_indent}}}")),
        SurroundKind::HtmlTag(ref tag) => {
            let safe_tag = tag.trim();
            let tag_name = if safe_tag.is_empty() { "div" } else { safe_tag };
            (
                format!("{base_indent}<{tag_name}>"),
                format!("{base_indent}</{tag_name}>"),
            )
        }
    };

    out.push(open_line);
    for line in &lines[s_idx..=e_idx] {
        if line.trim().is_empty() {
            out.push(String::new());
        } else {
            let stripped = line.strip_prefix(base_indent).unwrap_or(line);
            out.push(format!("{base_indent}{indent_unit}{stripped}"));
        }
    }
    out.push(close_line);

    for line in &lines[e_idx + 1..] {
        out.push((*line).to_owned());
    }

    out.join("\n")
}

/// Auto-indents 1-based lines `start_line..=end_line` according to structural nesting depth.
pub fn auto_indent_lines(
    text: &str,
    lang: LanguageId,
    start_line: usize,
    end_line: usize,
    indent_unit: &str,
) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    if lines.is_empty() {
        return String::new();
    }
    let s_idx = start_line
        .saturating_sub(1)
        .min(lines.len().saturating_sub(1));
    let e_idx = end_line
        .max(start_line)
        .saturating_sub(1)
        .min(lines.len().saturating_sub(1));

    let is_markup = matches!(
        lang,
        LanguageId::Html | LanguageId::Xml | LanguageId::Svelte
    );
    let mut depth = 0_usize;
    let mut result = Vec::with_capacity(lines.len());

    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        let leading_close = if is_markup {
            usize::from(trimmed.starts_with("</"))
        } else {
            count_leading_closers(trimmed)
        };
        let effective_depth = depth.saturating_sub(leading_close);

        if idx >= s_idx && idx <= e_idx {
            if trimmed.is_empty() {
                result.push(String::new());
            } else {
                result.push(format!("{}{trimmed}", indent_unit.repeat(effective_depth)));
            }
        } else {
            result.push((*line).to_owned());
        }

        if is_markup {
            depth = next_markup_depth(
                depth,
                trimmed,
                matches!(lang, LanguageId::Html | LanguageId::Svelte),
            );
        } else {
            depth = next_brace_depth(depth, trimmed);
        }
    }

    result.join("\n")
}

/// Finds all whole-word occurrences of the symbol at 1-based `line`, 0-based `col`,
/// ignoring occurrences inside strings and comments.
pub fn highlight_occurrences(
    text: &str,
    lang: LanguageId,
    line: usize,
    col: usize,
) -> Vec<OccurrenceSpan> {
    let lines: Vec<&str> = text.split('\n').collect();
    let Some(target_line) = line.checked_sub(1).and_then(|idx| lines.get(idx)) else {
        return Vec::new();
    };
    let clean_target = target_line.trim_end_matches('\r');
    let Some((ws, we)) = word_bounds_at_col(clean_target, col) else {
        return Vec::new();
    };
    let target: String = clean_target.chars().skip(ws).take(we - ws).collect();
    if target.is_empty() {
        return Vec::new();
    }

    let target_chars: Vec<char> = target.chars().collect();
    let target_len = target_chars.len();
    let mut occurrences = Vec::new();
    let mut in_block_comment = false;

    for (idx, raw_line) in lines.iter().enumerate() {
        let clean = raw_line.trim_end_matches('\r');
        let chars: Vec<char> = clean.chars().collect();
        let len = chars.len();
        let mut i = 0;

        while i < len {
            if in_block_comment {
                if i + 1 < len && chars[i] == '*' && chars[i + 1] == '/' {
                    in_block_comment = false;
                    i += 2;
                } else {
                    i += 1;
                }
                continue;
            }

            if chars[i] == '/' && i + 1 < len && chars[i + 1] == '/' {
                break;
            }
            if lang == LanguageId::Sql && chars[i] == '-' && i + 1 < len && chars[i + 1] == '-' {
                break;
            }
            if chars[i] == '/' && i + 1 < len && chars[i + 1] == '*' {
                in_block_comment = true;
                i += 2;
                continue;
            }
            if chars[i] == '"'
                || (chars[i] == '`'
                    && matches!(lang, LanguageId::JavaScript | LanguageId::TypeScript))
                || (chars[i] == '\'' && lang != LanguageId::Rust)
            {
                let quote = chars[i];
                i += 1;
                while i < len {
                    if chars[i] == '\\' && i + 1 < len {
                        i += 2;
                        continue;
                    }
                    if chars[i] == quote {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                continue;
            }

            if is_ident_char(chars[i]) {
                let start = i;
                while i < len && is_ident_char(chars[i]) {
                    i += 1;
                }
                if i - start == target_len && chars[start..i] == target_chars[..] {
                    occurrences.push(OccurrenceSpan {
                        line: idx + 1,
                        start_col: start,
                        end_col: i,
                        text: target.clone(),
                    });
                }
                continue;
            }
            i += 1;
        }
    }

    occurrences
}

/// Extracts HTML/XML tag nesting depth spans up to `max_depth` (clamped to `1..=6`).
pub fn extract_tag_tree_spans(text: &str, lang: LanguageId, max_depth: usize) -> Vec<TagDepthSpan> {
    if !matches!(
        lang,
        LanguageId::Html
            | LanguageId::Xml
            | LanguageId::Svelte
            | LanguageId::TypeScript
            | LanguageId::JavaScript
    ) {
        return Vec::new();
    }
    let clamped_max = max_depth.clamp(1, 6);
    let slices = split_line_slices(text);
    let html_voids = lang != LanguageId::Xml;
    let nodes = parse_markup(&slices, text, html_voids);
    let mut out = Vec::new();
    collect_tag_depth_spans(&nodes, 1, clamped_max, &mut out);
    out
}

pub(super) fn collect_tag_depth_spans(
    nodes: &[AstNode],
    depth: usize,
    max_depth: usize,
    out: &mut Vec<TagDepthSpan>,
) {
    for node in nodes {
        if node.kind == AstNodeKind::Tag
            && let Some(tag_name) = &node.name
        {
            out.push(TagDepthSpan {
                tag_name: tag_name.clone(),
                depth: depth.min(max_depth),
                start_line: node.start_line,
                end_line: node.end_line,
                start_col: node.start_col,
                end_col: node.end_col,
            });
            collect_tag_depth_spans(&node.children, depth + 1, max_depth, out);
        }
    }
}

// ---------------------------------------------------------------------------
