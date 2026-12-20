use super::*;

pub(super) fn analyze_ts_js_ast(
    text: &str,
    start_node: Node<'_>,
    byte_offset: usize,
    line_before: &str,
) -> Option<ExpectedTypeHint> {
    let mut cur = Some(start_node);
    while let Some(node) = cur {
        let kind = node.kind();

        // 1. Return statement: resolve enclosing function/method/arrow return type
        if kind == "return_statement"
            && let Some(ret_type) = find_enclosing_ts_return_type(text, node)
        {
            return Some(hint_from_type(
                ret_type,
                ExpectedTypeContextKind::Return,
                0.95,
            ));
        }

        // 2. Variable declarator with type annotation: `const x: Foo = |`
        if kind == "variable_declarator"
            && let Some(value_node) = node.child_by_field_name("value")
            && byte_offset >= value_node.start_byte()
            && let Some(type_node) = node.child_by_field_name("type")
            && let Some(cleaned) = extract_clean_type_annotation(node_text(text, type_node))
        {
            return Some(hint_from_type(
                cleaned,
                ExpectedTypeContextKind::Declaration,
                0.95,
            ));
        }

        // 3. Call arguments: `foo(a, |)`
        if kind == "arguments" && byte_offset > node.start_byte() && byte_offset <= node.end_byte()
        {
            let arg_index = count_commas_before(text, node.start_byte(), byte_offset);
            return Some(ExpectedTypeHint {
                type_name: None,
                category: ExpectedTypeCategory::Unknown,
                context_kind: ExpectedTypeContextKind::CallArgument,
                is_boolean_context: false,
                is_numeric_context: false,
                confidence: 0.85,
                arg_index: Some(arg_index),
                property_name: None,
            });
        }

        // 4. Conditions: `if (|)`, `while (|)`
        if matches!(kind, "if_statement" | "while_statement" | "do_statement")
            && let Some(cond) = node.child_by_field_name("condition")
            && byte_offset >= cond.start_byte()
            && byte_offset <= cond.end_byte()
        {
            return Some(boolean_condition_hint("boolean", 0.9));
        }

        // 5. Object literal pair: `{ field: | }`
        if kind == "pair"
            && let Some(key_node) = node.child_by_field_name("key")
            && byte_offset > key_node.end_byte()
        {
            let key_text = node_text(text, key_node)
                .trim()
                .trim_matches(|c| c == '"' || c == '\'')
                .to_owned();
            if !key_text.is_empty() {
                return Some(ExpectedTypeHint {
                    type_name: None,
                    category: ExpectedTypeCategory::Unknown,
                    context_kind: ExpectedTypeContextKind::PropertyValue,
                    is_boolean_context: false,
                    is_numeric_context: false,
                    confidence: 0.8,
                    arg_index: None,
                    property_name: Some(key_text),
                });
            }
        }

        // 6. Binary expression (boolean or numeric)
        if kind == "binary_expression"
            && let Some(op_node) = node.child_by_field_name("operator")
            && byte_offset >= op_node.end_byte()
        {
            let op = node_text(text, op_node).trim();
            if matches!(op, "&&" | "||") {
                return Some(boolean_condition_hint("boolean", 0.8));
            }
            if matches!(op, "-" | "*" | "/" | "%" | "**" | "<" | ">" | "<=" | ">=") {
                return Some(numeric_context_hint("number", 0.8));
            }
        }

        // Handle incomplete `return |` inside an ERROR node where enclosing function is valid
        if kind == "ERROR" {
            let trimmed = line_before.trim_start();
            if trimmed.starts_with("return ")
                && let Some(ret_type) = find_enclosing_ts_return_type(text, node)
            {
                return Some(hint_from_type(
                    ret_type,
                    ExpectedTypeContextKind::Return,
                    0.9,
                ));
            }
        }

        cur = node.parent();
    }
    None
}

pub(super) fn find_enclosing_ts_return_type(text: &str, from: Node<'_>) -> Option<String> {
    let mut cur = from.parent();
    while let Some(node) = cur {
        if matches!(
            node.kind(),
            "function_declaration"
                | "function_expression"
                | "arrow_function"
                | "method_definition"
                | "generator_function_declaration"
        ) {
            if let Some(ret) = node.child_by_field_name("return_type") {
                return extract_clean_type_annotation(node_text(text, ret));
            }
            return None;
        }
        cur = node.parent();
    }
    None
}

pub(super) fn analyze_rust_ast(
    text: &str,
    start_node: Node<'_>,
    byte_offset: usize,
    line_before: &str,
) -> Option<ExpectedTypeHint> {
    let mut cur = Some(start_node);
    while let Some(node) = cur {
        let kind = node.kind();

        // 1. Return expression -> enclosing `function_item` return type
        if kind == "return_expression"
            && let Some(ret_type) = find_enclosing_rust_return_type(text, node)
        {
            return Some(hint_from_type(
                ret_type,
                ExpectedTypeContextKind::Return,
                0.95,
            ));
        }

        // 2. Typed `let` / `const` / `static` declaration: `let x: Foo = |`
        if matches!(kind, "let_declaration" | "const_item" | "static_item")
            && let Some(type_node) = node.child_by_field_name("type")
            && byte_offset > type_node.end_byte()
            && let Some(cleaned) = extract_clean_type_annotation(node_text(text, type_node))
        {
            return Some(hint_from_type(
                cleaned,
                ExpectedTypeContextKind::Declaration,
                0.95,
            ));
        }

        // 3. Call arguments: `foo(a, |)`
        if kind == "arguments" && byte_offset > node.start_byte() && byte_offset <= node.end_byte()
        {
            let arg_index = count_commas_before(text, node.start_byte(), byte_offset);
            return Some(ExpectedTypeHint {
                type_name: None,
                category: ExpectedTypeCategory::Unknown,
                context_kind: ExpectedTypeContextKind::CallArgument,
                is_boolean_context: false,
                is_numeric_context: false,
                confidence: 0.85,
                arg_index: Some(arg_index),
                property_name: None,
            });
        }

        // 4. Conditions: `if |`, `while |`
        if matches!(kind, "if_expression" | "while_expression")
            && let Some(cond) = node.child_by_field_name("condition")
            && byte_offset >= cond.start_byte()
            && byte_offset <= cond.end_byte()
        {
            return Some(boolean_condition_hint("bool", 0.9));
        }

        // 5. Struct field initializer: `Config { timeout: | }`
        if kind == "field_initializer"
            && let Some(field_node) = node
                .child_by_field_name("field")
                .or_else(|| node.child_by_field_name("name"))
            && byte_offset > field_node.end_byte()
        {
            let field = node_text(text, field_node).trim().to_owned();
            if !field.is_empty() {
                return Some(ExpectedTypeHint {
                    type_name: None,
                    category: ExpectedTypeCategory::Unknown,
                    context_kind: ExpectedTypeContextKind::PropertyValue,
                    is_boolean_context: false,
                    is_numeric_context: false,
                    confidence: 0.8,
                    arg_index: None,
                    property_name: Some(field),
                });
            }
        }

        // 6. Binary expression
        if kind == "binary_expression"
            && let Some(op_node) = node.child_by_field_name("operator")
            && byte_offset >= op_node.end_byte()
        {
            let op = node_text(text, op_node).trim();
            if matches!(op, "&&" | "||") {
                return Some(boolean_condition_hint("bool", 0.8));
            }
            if matches!(op, "-" | "*" | "/" | "%" | "<" | ">" | "<=" | ">=") {
                return Some(numeric_context_hint("i32", 0.75));
            }
        }

        // Handle incomplete `return |` inside an ERROR node where enclosing `function_item` is valid
        if kind == "ERROR" {
            let trimmed = line_before.trim_start();
            if trimmed.starts_with("return ")
                && let Some(ret_type) = find_enclosing_rust_return_type(text, node)
            {
                return Some(hint_from_type(
                    ret_type,
                    ExpectedTypeContextKind::Return,
                    0.9,
                ));
            }
        }

        cur = node.parent();
    }
    None
}

pub(super) fn find_enclosing_rust_return_type(text: &str, from: Node<'_>) -> Option<String> {
    let mut cur = from.parent();
    while let Some(node) = cur {
        if matches!(node.kind(), "function_item" | "closure_expression") {
            if let Some(ret) = node.child_by_field_name("return_type") {
                return extract_clean_type_annotation(node_text(text, ret));
            }
            return None;
        }
        cur = node.parent();
    }
    None
}

pub(super) fn analyze_python_ast(
    text: &str,
    start_node: Node<'_>,
    byte_offset: usize,
    line_before: &str,
) -> Option<ExpectedTypeHint> {
    let mut cur = Some(start_node);
    while let Some(node) = cur {
        let kind = node.kind();
        if kind == "return_statement"
            && let Some(ret) = find_enclosing_python_return_type(text, node)
        {
            return Some(hint_from_type(ret, ExpectedTypeContextKind::Return, 0.95));
        }
        if kind == "assignment"
            && let Some(ty) = node.child_by_field_name("type")
            && byte_offset > ty.end_byte()
            && let Some(cleaned) = extract_clean_type_annotation(node_text(text, ty))
        {
            return Some(hint_from_type(
                cleaned,
                ExpectedTypeContextKind::Declaration,
                0.95,
            ));
        }
        if kind == "argument_list"
            && byte_offset > node.start_byte()
            && byte_offset <= node.end_byte()
        {
            let arg_index = count_commas_before(text, node.start_byte(), byte_offset);
            return Some(ExpectedTypeHint {
                type_name: None,
                category: ExpectedTypeCategory::Unknown,
                context_kind: ExpectedTypeContextKind::CallArgument,
                is_boolean_context: false,
                is_numeric_context: false,
                confidence: 0.85,
                arg_index: Some(arg_index),
                property_name: None,
            });
        }
        if matches!(kind, "if_statement" | "elif_clause" | "while_statement")
            && let Some(cond) = node.child_by_field_name("condition")
            && byte_offset >= cond.start_byte()
            && byte_offset <= cond.end_byte()
        {
            return Some(boolean_condition_hint("bool", 0.9));
        }
        if matches!(kind, "ERROR" | "block" | "module" | "expression_statement") {
            let trimmed = line_before.trim_start();
            if (trimmed == "return" || trimmed.starts_with("return "))
                && let Some(ret) = find_enclosing_python_return_type(text, node)
            {
                return Some(hint_from_type(ret, ExpectedTypeContextKind::Return, 0.9));
            }
            if let Some(eq_idx) = trimmed.rfind('=')
                && let Some(colon_idx) = trimmed[..eq_idx].rfind(':')
            {
                let raw_ty = trimmed[colon_idx + 1..eq_idx].trim();
                if let Some(cleaned) = extract_clean_type_annotation(raw_ty) {
                    return Some(hint_from_type(
                        cleaned,
                        ExpectedTypeContextKind::Declaration,
                        0.85,
                    ));
                }
            }
        }
        cur = node.parent();
    }
    None
}

pub(super) fn find_enclosing_python_return_type(text: &str, from: Node<'_>) -> Option<String> {
    let mut cur = Some(from);
    while let Some(node) = cur {
        if node.kind() == "function_definition"
            && let Some(ret) = node.child_by_field_name("return_type")
            && let Some(cleaned) = extract_clean_type_annotation(node_text(text, ret))
        {
            return Some(cleaned);
        }
        cur = node.parent();
    }
    None
}

pub(super) fn analyze_java_ast(
    text: &str,
    start_node: Node<'_>,
    byte_offset: usize,
    line_before: &str,
) -> Option<ExpectedTypeHint> {
    let mut cur = Some(start_node);
    while let Some(node) = cur {
        let kind = node.kind();
        if kind == "return_statement"
            && let Some(ret) = find_enclosing_java_return_type(text, node)
        {
            return Some(hint_from_type(ret, ExpectedTypeContextKind::Return, 0.95));
        }
        if matches!(kind, "local_variable_declaration" | "field_declaration")
            && let Some(ty) = node.child_by_field_name("type")
            && byte_offset > ty.end_byte()
            && let Some(cleaned) = extract_clean_type_annotation(node_text(text, ty))
            && cleaned != "var"
        {
            return Some(hint_from_type(
                cleaned,
                ExpectedTypeContextKind::Declaration,
                0.95,
            ));
        }
        if kind == "argument_list"
            && byte_offset > node.start_byte()
            && byte_offset <= node.end_byte()
        {
            let arg_index = count_commas_before(text, node.start_byte(), byte_offset);
            return Some(ExpectedTypeHint {
                type_name: None,
                category: ExpectedTypeCategory::Unknown,
                context_kind: ExpectedTypeContextKind::CallArgument,
                is_boolean_context: false,
                is_numeric_context: false,
                confidence: 0.85,
                arg_index: Some(arg_index),
                property_name: None,
            });
        }
        if matches!(kind, "if_statement" | "while_statement" | "do_statement")
            && let Some(cond) = node.child_by_field_name("condition")
            && byte_offset >= cond.start_byte()
            && byte_offset <= cond.end_byte()
        {
            return Some(boolean_condition_hint("boolean", 0.9));
        }
        if matches!(kind, "ERROR" | "block" | "program" | "expression_statement") {
            let trimmed = line_before.trim_start();
            if (trimmed == "return" || trimmed.starts_with("return "))
                && let Some(ret) = find_enclosing_java_return_type(text, node)
            {
                return Some(hint_from_type(ret, ExpectedTypeContextKind::Return, 0.9));
            }
            if let Some(eq_idx) = trimmed.rfind('=') {
                let lhs_tokens: Vec<&str> = trimmed[..eq_idx]
                    .split_whitespace()
                    .filter(|t| {
                        !matches!(*t, "final" | "private" | "public" | "protected" | "static")
                    })
                    .collect();
                if lhs_tokens.len() >= 2 {
                    let raw_ty = lhs_tokens[lhs_tokens.len() - 2];
                    if raw_ty != "var"
                        && let Some(cleaned) = extract_clean_type_annotation(raw_ty)
                    {
                        return Some(hint_from_type(
                            cleaned,
                            ExpectedTypeContextKind::Declaration,
                            0.85,
                        ));
                    }
                }
            }
        }
        cur = node.parent();
    }
    None
}

pub(super) fn find_enclosing_java_return_type(text: &str, from: Node<'_>) -> Option<String> {
    let mut cur = Some(from);
    while let Some(node) = cur {
        if node.kind() == "method_declaration"
            && let Some(ty) = node.child_by_field_name("type")
            && let Some(cleaned) = extract_clean_type_annotation(node_text(text, ty))
            && cleaned != "void"
        {
            return Some(cleaned);
        }
        cur = node.parent();
    }
    None
}
