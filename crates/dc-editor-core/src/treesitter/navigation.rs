use super::*;

// 2. AST-Parent Smart Selection (`extend_selection`)
// ---------------------------------------------------------------------------

/// Collects strictly nested AST node selection candidates walking upward from the deepest
/// Tree-sitter node covering `selection` up to the root node.
#[must_use]
pub fn ts_selection_ancestors(
    ts_tree: &Tree,
    lines: &[String],
    selection: SelectionRange,
) -> Vec<SelectionRange> {
    let start_point = line_col_to_point(selection.start_line, selection.start_col, lines);
    let end_point = line_col_to_point(selection.end_line, selection.end_col, lines);

    let root = ts_tree.root_node();
    let mut current = root.descendant_for_point_range(start_point, end_point);
    let mut out = Vec::new();

    while let Some(node) = current {
        let (sl, sc) = point_to_line_col(node.start_position(), lines);
        let (el, ec) = point_to_line_col(node.end_position(), lines);
        out.push(SelectionRange::new(sl, sc, el, ec));
        current = node.parent();
    }
    out
}

/// Returns `true` if a Tree-sitter node kind represents a meaningful editable semantic block
/// (function, method, class, struct, impl, control-flow block, or element) for Inline-Edit.
pub(super) fn is_editable_enclosing_block_kind(kind: &str) -> bool {
    matches!(
        kind,
        "function_declaration"
            | "function_expression"
            | "generator_function_declaration"
            | "arrow_function"
            | "method_definition"
            | "class_declaration"
            | "interface_declaration"
            | "type_alias_declaration"
            | "enum_declaration"
            | "if_statement"
            | "for_statement"
            | "for_in_statement"
            | "while_statement"
            | "switch_statement"
            | "try_statement"
            | "function_item"
            | "impl_item"
            | "struct_item"
            | "enum_item"
            | "trait_item"
            | "mod_item"
            | "match_expression"
            | "if_expression"
            | "loop_expression"
            | "for_expression"
            | "while_expression"
            | "function_definition"
            | "class_definition"
            | "method_declaration"
            | "constructor_declaration"
            | "jsx_element"
            | "jsx_self_closing_element"
            | "element"
            | "rule_set"
            | "object"
            | "statement_block"
            | "block"
    )
}

/// Resolves the tightest meaningful Tree-sitter AST block enclosing `caret`, anchored to exact
/// Rope 1-based `(line, column)` coordinates and UTF-8 byte offsets `[start_byte, end_byte)`.
#[must_use]
pub fn ts_enclosing_block(
    ts_tree: &Tree,
    doc: &Document,
    caret: EditorPosition,
) -> Option<EnclosingBlockRange> {
    let rope = doc.rope();
    if rope.len_bytes() == 0 {
        return None;
    }
    let char_idx = doc.pos_to_char(caret);
    let byte_idx = rope.char_to_byte(char_idx).min(rope.len_bytes());
    let row = caret
        .line
        .saturating_sub(1)
        .min(doc.line_count().saturating_sub(1));
    let line_start_byte = rope.line_to_byte(row);
    let col_byte = byte_idx.saturating_sub(line_start_byte);
    let point = Point::new(row, col_byte);

    let root = ts_tree.root_node();
    let mut current = root.descendant_for_point_range(point, point);
    let mut fallback_block: Option<Node<'_>> = None;

    while let Some(node) = current {
        let kind = node.kind();
        let is_root = node.parent().is_none();
        if !is_root && is_editable_enclosing_block_kind(kind) {
            if matches!(kind, "block" | "statement_block" | "object") {
                if fallback_block.is_none() {
                    fallback_block = Some(node);
                }
            } else {
                return build_enclosing_block_range(node, doc);
            }
        }
        current = node.parent();
    }

    fallback_block.and_then(|node| build_enclosing_block_range(node, doc))
}

pub(super) fn build_enclosing_block_range(
    node: Node<'_>,
    doc: &Document,
) -> Option<EnclosingBlockRange> {
    let rope = doc.rope();
    let total_bytes = rope.len_bytes();
    let start_byte = node.start_byte().min(total_bytes);
    let end_byte = node.end_byte().clamp(start_byte, total_bytes);
    if start_byte >= end_byte {
        return None;
    }
    let start_char = rope.byte_to_char(start_byte);
    let end_char = rope.byte_to_char(end_byte);
    let start_pos = doc.char_to_pos(start_char);
    let end_pos = doc.char_to_pos(end_char);
    let text = doc.slice_chars(start_char, end_char);
    Some(EnclosingBlockRange {
        node_kind: node.kind().to_string(),
        start_line: start_pos.line,
        start_column: start_pos.column,
        end_line: end_pos.line,
        end_column: end_pos.column,
        start_byte,
        end_byte,
        text,
        buffer_version: doc.revision(),
    })
}

/// Tree-sitter semantic text-object category for Vim (`if`/`af`, `ic`/`ac`, `ia`/`aa`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TsTextObjectKind {
    Function,
    Class,
    Parameter,
}

pub(super) fn is_ts_function_node(kind: &str) -> bool {
    matches!(
        kind,
        "function_declaration"
            | "function_expression"
            | "generator_function_declaration"
            | "method_definition"
            | "arrow_function"
            | "function_item"
            | "closure_expression"
            | "function_definition"
            | "method_declaration"
            | "constructor_declaration"
            | "func_literal"
    )
}

pub(super) fn is_ts_class_node(kind: &str) -> bool {
    matches!(
        kind,
        "class_declaration"
            | "abstract_class_declaration"
            | "class_definition"
            | "interface_declaration"
            | "struct_item"
            | "enum_item"
            | "trait_item"
            | "impl_item"
            | "record_declaration"
            | "enum_declaration"
            | "type_spec"
    )
}

pub(super) fn is_ts_param_container(kind: &str) -> bool {
    matches!(
        kind,
        "formal_parameters"
            | "parameters"
            | "arguments"
            | "argument_list"
            | "parameter_list"
            | "type_parameters"
            | "type_arguments"
    )
}

pub(super) fn find_inner_body_node<'a>(node: Node<'a>) -> Option<Node<'a>> {
    if let Some(body) = node.child_by_field_name("body") {
        return Some(body);
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if matches!(
            child.kind(),
            "statement_block"
                | "block"
                | "class_body"
                | "declaration_list"
                | "field_declaration_list"
                | "enum_variant_list"
                | "interface_body"
                | "object_type"
                | "suite"
        ) {
            return Some(child);
        }
    }
    None
}

/// Resolves a Tree-sitter text-object char range `[start_char, end_char)` around `caret`
/// for Vim `if`/`af`, `ic`/`ac`, and `ia`/`aa`.
#[must_use]
pub fn ts_text_object_char_range(
    ts_tree: &Tree,
    doc: &Document,
    caret: EditorPosition,
    kind: TsTextObjectKind,
    around: bool,
) -> Option<(usize, usize)> {
    let rope = doc.rope();
    let total_bytes = rope.len_bytes();
    if total_bytes == 0 {
        return None;
    }
    let char_idx = doc.pos_to_char(caret);
    let byte_idx = rope.char_to_byte(char_idx).min(total_bytes);
    let row = caret
        .line
        .saturating_sub(1)
        .min(doc.line_count().saturating_sub(1));
    let line_start_byte = rope.line_to_byte(row);
    let col_byte = byte_idx.saturating_sub(line_start_byte);
    let point = Point::new(row, col_byte);

    let root = ts_tree.root_node();
    let mut current = root.descendant_for_point_range(point, point);

    if kind == TsTextObjectKind::Parameter {
        while let Some(node) = current {
            if let Some(parent) = node.parent()
                && is_ts_param_container(parent.kind())
                && node.is_named()
            {
                let mut start_byte = node.start_byte().min(total_bytes);
                let mut end_byte = node.end_byte().clamp(start_byte, total_bytes);
                if around {
                    // Expand to consume trailing `, ` or leading `, ` if last parameter.
                    let mut next = node.next_sibling();
                    while let Some(s) = next {
                        if s.kind() == "," {
                            end_byte = s.end_byte().clamp(start_byte, total_bytes);
                            let mut next_char = rope.byte_to_char(end_byte);
                            while next_char < rope.len_chars() && rope.char(next_char) == ' ' {
                                next_char += 1;
                            }
                            end_byte = rope.char_to_byte(next_char);
                            break;
                        }
                        if s.is_named() {
                            break;
                        }
                        next = s.next_sibling();
                    }
                    if end_byte == node.end_byte().clamp(start_byte, total_bytes) {
                        let mut prev = node.prev_sibling();
                        while let Some(s) = prev {
                            if s.kind() == "," {
                                start_byte = s.start_byte().min(total_bytes);
                                break;
                            }
                            if s.is_named() {
                                break;
                            }
                            prev = s.prev_sibling();
                        }
                    }
                }
                let sc = rope.byte_to_char(start_byte);
                let ec = rope.byte_to_char(end_byte);
                return (ec > sc).then_some((sc, ec));
            }
            current = node.parent();
        }
        return None;
    }

    while let Some(node) = current {
        let matches_kind = match kind {
            TsTextObjectKind::Function => is_ts_function_node(node.kind()),
            TsTextObjectKind::Class => is_ts_class_node(node.kind()),
            TsTextObjectKind::Parameter => false,
        };
        if matches_kind {
            if around {
                let sc = rope.byte_to_char(node.start_byte().min(total_bytes));
                let ec = rope.byte_to_char(node.end_byte().min(total_bytes));
                return (ec > sc).then_some((sc, ec));
            }
            if let Some(body) = find_inner_body_node(node) {
                let mut sc = rope.byte_to_char(body.start_byte().min(total_bytes));
                let mut ec = rope.byte_to_char(body.end_byte().min(total_bytes));
                if ec > sc + 1 && rope.char(sc) == '{' && rope.char(ec - 1) == '}' {
                    sc += 1;
                    ec -= 1;
                    if sc < ec && rope.char(sc) == '\n' {
                        sc += 1;
                    }
                }
                return (ec >= sc).then_some((sc, ec));
            }
            let sc = rope.byte_to_char(node.start_byte().min(total_bytes));
            let ec = rope.byte_to_char(node.end_byte().min(total_bytes));
            return (ec > sc).then_some((sc, ec));
        }
        current = node.parent();
    }
    None
}

pub(super) fn line_col_to_point(line_1: usize, col_0: usize, lines: &[String]) -> Point {
    let row = line_1.saturating_sub(1);
    let byte_col = lines
        .get(row)
        .map(|line| {
            line.char_indices()
                .nth(col_0)
                .map(|(idx, _)| idx)
                .unwrap_or(line.len())
        })
        .unwrap_or(0);
    Point::new(row, byte_col)
}

// ---------------------------------------------------------------------------
// 3. Viewport-Bounded Tree-sitter Syntax Highlighting
// ---------------------------------------------------------------------------
