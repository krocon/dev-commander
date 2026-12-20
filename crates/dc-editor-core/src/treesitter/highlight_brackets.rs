use super::*;

/// Highlights a single 0-based `line_idx` from a parsed Tree-sitter [`Tree`] in
/// `O(log N + visible_tokens)` by pruning subtrees outside `line_idx`.
#[must_use]
pub fn ts_highlight_line(
    ts_tree: &Tree,
    line_text: &str,
    line_idx: usize,
    lang: LanguageId,
) -> Vec<HighlightSpan> {
    if line_text.is_empty() {
        return Vec::new();
    }
    let mut spans: Vec<HighlightSpan> = Vec::new();
    let mut cursor = ts_tree.root_node().walk();
    let target_point = Point::new(line_idx, 0);

    // O(log N) DFS using Tree-sitter's binary-search `goto_first_child_for_point` and early exit
    // as soon as sibling nodes start past `line_idx` (avoids scanning thousands of top-level nodes).
    let mut visit_children = true;
    loop {
        let node = cursor.node();
        let start = node.start_position();
        let end = node.end_position();

        // Siblings are ordered by source position: once past `line_idx`, pop up to parent immediately.
        if start.row > line_idx {
            if cursor.goto_parent() {
                visit_children = false;
                continue;
            }
            break;
        }

        let overlaps = start.row <= line_idx && end.row >= line_idx;

        if visit_children && overlaps {
            if let Some(token_kind) = classify_ts_highlight_node(node, lang) {
                let s_byte = if start.row == line_idx {
                    start.column.min(line_text.len())
                } else {
                    0
                };
                let e_byte = if end.row == line_idx {
                    end.column.min(line_text.len())
                } else {
                    line_text.len()
                };
                if e_byte > s_byte {
                    let start_col = byte_to_char_col(line_text, s_byte);
                    let end_col = byte_to_char_col(line_text, e_byte);
                    push_ts_span(&mut spans, start_col, end_col, token_kind);
                }
                // Don't descend into comments/strings/regexes except template substitutions.
                let descend = matches!(
                    node.kind(),
                    "template_string" | "template_substitution" | "jsx_expression"
                );
                if descend && cursor.goto_first_child_for_point(target_point).is_some() {
                    continue;
                }
            } else if cursor.goto_first_child_for_point(target_point).is_some() {
                continue;
            }
        }

        if cursor.goto_next_sibling() {
            visit_children = true;
        } else if cursor.goto_parent() {
            visit_children = false;
        } else {
            break;
        }
    }

    spans
}

pub(super) fn byte_to_char_col(line: &str, byte_col: usize) -> usize {
    let mut safe = byte_col.min(line.len());
    while safe > 0 && !line.is_char_boundary(safe) {
        safe -= 1;
    }
    line[..safe].chars().count()
}

pub(super) fn push_ts_span(
    spans: &mut Vec<HighlightSpan>,
    start_col: usize,
    end_col: usize,
    kind: TokenKind,
) {
    if start_col >= end_col || kind == TokenKind::Plain {
        return;
    }
    if let Some(last) = spans.last_mut() {
        if last.end_col > start_col {
            return;
        }
        if last.token_kind == kind && last.end_col == start_col {
            last.end_col = end_col;
            return;
        }
    }
    spans.push(HighlightSpan {
        start_col,
        end_col,
        token_kind: kind,
    });
}

pub(super) fn classify_ts_highlight_node(node: Node<'_>, lang: LanguageId) -> Option<TokenKind> {
    let kind = node.kind();

    // Comments across all grammars
    if kind.contains("comment") {
        return Some(TokenKind::Comment);
    }

    // Strings / chars / regexes
    if kind == "string" && lang == LanguageId::Python {
        // Let Python f-strings with `{expr}` interpolations descend so expressions highlight.
        let mut cursor = node.walk();
        let has_interpolation = node
            .named_children(&mut cursor)
            .any(|c| c.kind() == "interpolation");
        if has_interpolation {
            return None;
        }
        return Some(TokenKind::String);
    }

    if matches!(
        kind,
        "string"
            | "string_start"
            | "string_content"
            | "string_end"
            | "escape_sequence"
            | "string_literal"
            | "raw_string_literal"
            | "char_literal"
            | "character_literal"
            | "string_fragment"
            | "multiline_string_fragment"
            | "regex"
            | "regex_pattern"
            | "quoted_attribute_value"
            | "string_value"
            | "literal"
            | "code_fence_content"
    ) {
        if lang == LanguageId::Json
            && node
                .parent()
                .is_some_and(|p| p.kind() == "pair" && p.child_by_field_name("key") == Some(node))
        {
            return Some(TokenKind::Property);
        }
        return Some(TokenKind::String);
    }

    if kind == "template_string" {
        return None; // Let children highlight fragments vs `${...}` expressions
    }

    // Numbers & booleans
    if matches!(
        kind,
        "number"
            | "integer"
            | "float"
            | "integer_literal"
            | "float_literal"
            | "decimal_integer_literal"
            | "hex_integer_literal"
            | "octal_integer_literal"
            | "binary_integer_literal"
            | "decimal_floating_point_literal"
            | "hex_floating_point_literal"
            | "integer_value"
            | "float_value"
            | "color_value"
            | "plain_value"
    ) {
        return Some(TokenKind::Number);
    }

    if matches!(
        kind,
        "true" | "false" | "null" | "null_literal" | "none" | "undefined" | "boolean_literal"
    ) {
        return Some(TokenKind::Keyword);
    }

    // Java annotations (`@Override`, `@Test`, etc.)
    if lang == LanguageId::Java
        && matches!(kind, "identifier" | "scoped_identifier")
        && node.parent().is_some_and(|p| {
            matches!(p.kind(), "marker_annotation" | "annotation")
                && p.child_by_field_name("name") == Some(node)
        })
    {
        return Some(TokenKind::Type);
    }

    // Types
    if matches!(
        kind,
        "type_identifier"
            | "predefined_type"
            | "primitive_type"
            | "integral_type"
            | "floating_point_type"
            | "boolean_type"
            | "void_type"
            | "metavariable"
            | "tag_name"
            | "class_name"
            | "id_name"
    ) {
        if lang == LanguageId::Java && kind == "type_identifier" && node.byte_range().len() == 3 {
            // Contextual `var` local variable type inference parses as `type_identifier` in some Java grammars.
            if node.parent().is_some_and(|p| {
                matches!(
                    p.kind(),
                    "local_variable_declaration" | "enhanced_for_statement" | "inferred_parameters"
                )
            }) {
                // Keep `type_identifier` as Type except exact `var` handled in keyword check below when unnamed.
            }
        }
        return Some(TokenKind::Type);
    }

    // Function & method identifiers (checked BEFORE properties so member calls
    // like `document.getElementById(...)`, `vec.push(...)`, and `items.append(...)` get Function tokens).
    if matches!(
        kind,
        "identifier" | "field_identifier" | "property_identifier"
    ) && let Some(parent) = node.parent()
    {
        let pk = parent.kind();
        if lang == LanguageId::Python {
            if pk == "class_definition" && parent.child_by_field_name("name") == Some(node) {
                return Some(TokenKind::Type);
            }
            if pk == "type"
                || parent
                    .parent()
                    .is_some_and(|gp| gp.kind() == "type" || gp.kind() == "generic_type")
            {
                return Some(TokenKind::Type);
            }
            if pk == "decorator" {
                return Some(TokenKind::Keyword);
            }
        }
        let is_decl_name = parent.child_by_field_name("name") == Some(node)
            && matches!(
                pk,
                "function_declaration"
                    | "generator_function_declaration"
                    | "function_definition"
                    | "function_item"
                    | "function_signature_item"
                    | "method_definition"
                    | "method_signature"
                    | "method_declaration"
                    | "constructor_declaration"
                    | "compact_constructor_declaration"
            );
        let is_call_fn = (parent.child_by_field_name("function") == Some(node)
            && matches!(pk, "call_expression" | "call" | "macro_invocation"))
            || (parent.child_by_field_name("name") == Some(node) && pk == "method_invocation")
            || (parent.child_by_field_name("constructor") == Some(node) && pk == "new_expression");
        let is_member_call = matches!(pk, "member_expression" | "field_expression" | "attribute")
            && (parent.child_by_field_name("property") == Some(node)
                || parent.child_by_field_name("field") == Some(node)
                || parent.child_by_field_name("attribute") == Some(node))
            && parent.parent().is_some_and(|gp| {
                matches!(gp.kind(), "call_expression" | "call")
                    && gp.child_by_field_name("function") == Some(parent)
            });
        if is_decl_name || is_call_fn || is_member_call {
            return Some(TokenKind::Function);
        }
        if lang == LanguageId::Python
            && pk == "attribute"
            && parent.child_by_field_name("attribute") == Some(node)
        {
            return Some(TokenKind::Property);
        }
        if lang == LanguageId::Java {
            if pk == "field_access" && parent.child_by_field_name("field") == Some(node) {
                return Some(TokenKind::Property);
            }
            if matches!(
                pk,
                "class_declaration"
                    | "interface_declaration"
                    | "enum_declaration"
                    | "record_declaration"
                    | "annotation_type_declaration"
            ) && parent.child_by_field_name("name") == Some(node)
            {
                return Some(TokenKind::Type);
            }
        }
    }

    // Properties & attributes
    if matches!(
        kind,
        "property_identifier"
            | "shorthand_property_identifier"
            | "shorthand_property_identifier_pattern"
            | "field_identifier"
            | "property_name"
            | "attribute_name"
    ) {
        return Some(TokenKind::Property);
    }

    // Markdown headings
    if matches!(kind, "atx_heading" | "setext_heading") {
        return Some(TokenKind::Keyword);
    }

    // Unnamed leaf tokens: keywords vs operators
    if !node.is_named() && node.child_count() == 0 {
        if kind == "non-sealed"
            || kind.starts_with('@')
            || (kind.len() >= 2 && kind.bytes().all(|b| b.is_ascii_alphabetic() || b == b'_'))
        {
            return Some(TokenKind::Keyword);
        }
        if matches!(
            kind,
            "+" | "-"
                | "*"
                | "/"
                | "%"
                | "="
                | "=="
                | "==="
                | "!="
                | "!=="
                | "<"
                | "<="
                | ">"
                | ">="
                | "=>"
                | "->"
                | "&&"
                | "||"
                | "!"
                | "&"
                | "|"
                | "::"
                | "?"
                | ":"
                | "??"
        ) {
            if kind == ":"
                && node
                    .parent()
                    .is_some_and(|p| matches!(p.kind(), "pair" | "type_annotation"))
            {
                return None;
            }
            return Some(TokenKind::Operator);
        }
    }

    // SQL keyword nodes (`keyword_select`, `keyword_from`, etc.)
    if lang == LanguageId::Sql && kind.starts_with("keyword_") {
        return Some(TokenKind::Keyword);
    }

    None
}

// ---------------------------------------------------------------------------
// 4. Grammar-Aware Bracket Colorization
// ---------------------------------------------------------------------------

/// Computes grammar-aware bracket colorization spans from a Tree-sitter [`Tree`],
/// guaranteeing brackets inside strings, Rust raw strings (`r#"}"#`), JS regexes (`/}/`),
/// and comments are never treated as code delimiters.
#[must_use]
pub fn ts_compute_bracket_color_spans(
    ts_tree: &Tree,
    text: &str,
    lines: &[String],
    first_line_1: usize,
    visible_rows: usize,
) -> Vec<BracketColorSpan> {
    if visible_rows == 0 || lines.is_empty() {
        return Vec::new();
    }
    let end_line_1 = first_line_1.saturating_add(visible_rows);
    let mut spans: Vec<BracketColorSpan> = Vec::new();
    let mut stack: Vec<(usize, char, u8)> = Vec::new();

    let mut cursor = ts_tree.root_node().walk();
    let mut visit_children = true;

    loop {
        let node = cursor.node();
        let kind = node.kind();

        // Skip comments, string literals, raw strings, and regexes completely.
        let skip_subtree = visit_children
            && (kind.contains("comment")
                || matches!(
                    kind,
                    "string"
                        | "string_literal"
                        | "raw_string_literal"
                        | "char_literal"
                        | "character_literal"
                        | "multiline_string_fragment"
                        | "regex"
                        | "regex_pattern"
                        | "quoted_attribute_value"
                        | "string_fragment"
                ));

        if visit_children && !skip_subtree {
            if node.child_count() == 0 {
                let raw = node_text(node, text);
                let bracket_ch = match raw {
                    "(" => Some('('),
                    ")" => Some(')'),
                    "[" => Some('['),
                    "]" => Some(']'),
                    "{" | "${" => Some('{'),
                    "}" => Some('}'),
                    _ => None,
                };
                if let Some(ch) = bracket_ch {
                    let mut pos = node.start_position();
                    if raw == "${" {
                        pos.column = pos.column.saturating_add(1);
                    }
                    let (line_number, col) = point_to_line_col(pos, lines);
                    if matches!(ch, '(' | '[' | '{') {
                        let depth = (stack.len() % 6) as u8;
                        let span_idx = spans.len();
                        spans.push(BracketColorSpan {
                            line_number,
                            col,
                            ch,
                            depth,
                            unmatched: true,
                        });
                        stack.push((span_idx, ch, depth));
                    } else if let Some(match_idx) = stack
                        .iter()
                        .rposition(|(_, open, _)| matches_pair(*open, ch))
                    {
                        let (open_span_idx, _, depth) = stack.remove(match_idx);
                        if let Some(open_span) = spans.get_mut(open_span_idx) {
                            open_span.unmatched = false;
                        }
                        spans.push(BracketColorSpan {
                            line_number,
                            col,
                            ch,
                            depth,
                            unmatched: false,
                        });
                    } else {
                        spans.push(BracketColorSpan {
                            line_number,
                            col,
                            ch,
                            depth: 0,
                            unmatched: true,
                        });
                    }
                }
            } else if cursor.goto_first_child() {
                continue;
            }
        }

        if cursor.goto_next_sibling() {
            visit_children = true;
        } else if cursor.goto_parent() {
            visit_children = false;
        } else {
            break;
        }
    }

    spans
        .into_iter()
        .filter(|s| s.line_number >= first_line_1 && s.line_number < end_line_1)
        .collect()
}

pub(super) const fn matches_pair(open: char, close: char) -> bool {
    matches!((open, close), ('(', ')') | ('[', ']') | ('{', '}'))
}
