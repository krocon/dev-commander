//! Tree-sitter-backed expected-type analyzer & type compatibility matcher for Smart
//! Type-Matching Completion (`Ctrl+Shift+Space`, Prompt 004).
//!
//! Analyzes the syntactic target context at the caret across TypeScript/JavaScript and Rust
//! (with clean language dispatch so Python/Java arms plug in seamlessly) to infer:
//! - Typed declarations & assignments (`const x: Foo = |`, `let x: Foo = |`)
//! - Return statements (`return |` -> enclosing function return type)
//! - Function/method call arguments (`foo(a, |)` -> `CallArgument` with `arg_index`)
//! - Boolean conditions (`if (|)`, `while (|)`, `if | {`)
//! - Numeric operator contexts (`count + |`, `total * |`)
//! - Object literal / struct field values (`{ field: | }`, `Config { field: | }`)

use crate::document::EditorPosition;
use crate::highlight::LanguageId;
use crate::treesitter::parse_with_tree_sitter;
use serde::{Deserialize, Serialize};
use tree_sitter::Node;

/// Coarse semantic category of an expected target type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExpectedTypeCategory {
    #[default]
    Unknown,
    Boolean,
    Number,
    String,
    Array,
    Object,
    Function,
    Promise,
    Option,
    Result,
    Enum,
    Class,
    Interface,
    Struct,
    Custom,
}

/// Syntactic context from which [`ExpectedTypeHint`] was derived.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExpectedTypeContextKind {
    Declaration,
    Assignment,
    Return,
    CallArgument,
    Condition,
    PropertyValue,
    #[default]
    Unknown,
}

/// Expected target type inferred at the caret position for Smart Completion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpectedTypeHint {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub type_name: Option<String>,
    pub category: ExpectedTypeCategory,
    #[serde(default)]
    pub context_kind: ExpectedTypeContextKind,
    pub is_boolean_context: bool,
    pub is_numeric_context: bool,
    pub confidence: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arg_index: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub property_name: Option<String>,
}

impl Default for ExpectedTypeHint {
    fn default() -> Self {
        Self {
            type_name: None,
            category: ExpectedTypeCategory::Unknown,
            context_kind: ExpectedTypeContextKind::Unknown,
            is_boolean_context: false,
            is_numeric_context: false,
            confidence: 0.0,
            arg_index: None,
            property_name: None,
        }
    }
}

impl ExpectedTypeHint {
    /// Returns `true` when the analyzer produced an actionable type or context constraint.
    #[must_use]
    pub fn is_actionable(&self) -> bool {
        self.type_name.is_some()
            || self.is_boolean_context
            || self.is_numeric_context
            || self.arg_index.is_some()
            || self.property_name.is_some()
            || self.category != ExpectedTypeCategory::Unknown
    }
}

/// Classifies a normalized type annotation string into an [`ExpectedTypeCategory`].
#[must_use]
pub fn classify_type_name(raw: &str) -> ExpectedTypeCategory {
    let core = unwrap_type_wrappers(raw);
    let lower = core.to_ascii_lowercase();
    if lower.is_empty() {
        return ExpectedTypeCategory::Unknown;
    }
    let raw_trimmed = raw.trim();
    if raw_trimmed.starts_with("Promise<") || raw_trimmed.starts_with("CompletableFuture<") {
        return ExpectedTypeCategory::Promise;
    }
    if raw_trimmed.starts_with("Option<")
        || raw_trimmed.starts_with("Optional<")
        || raw_trimmed.starts_with("Optional[")
    {
        return ExpectedTypeCategory::Option;
    }
    if raw_trimmed.starts_with("Result<") {
        return ExpectedTypeCategory::Result;
    }
    if matches!(lower.as_str(), "bool" | "boolean") {
        return ExpectedTypeCategory::Boolean;
    }
    if matches!(
        lower.as_str(),
        "number"
            | "bigint"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
            | "i128"
            | "isize"
            | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "u128"
            | "usize"
            | "f32"
            | "f64"
            | "int"
            | "float"
            | "double"
            | "long"
    ) {
        return ExpectedTypeCategory::Number;
    }
    if matches!(lower.as_str(), "string" | "str" | "&str" | "char") {
        return ExpectedTypeCategory::String;
    }
    if raw_trimmed.ends_with("[]")
        || raw_trimmed.starts_with("Array<")
        || raw_trimmed.starts_with("ReadonlyArray<")
        || raw_trimmed.starts_with("Vec<")
        || raw_trimmed.starts_with("List<")
        || raw_trimmed.starts_with("ArrayList<")
        || raw_trimmed.starts_with("list[")
        || raw_trimmed.starts_with("List[")
        || raw_trimmed.starts_with("Sequence[")
        || raw_trimmed.starts_with("&[")
    {
        return ExpectedTypeCategory::Array;
    }
    if raw_trimmed.contains("=>")
        || raw_trimmed.starts_with("fn(")
        || raw_trimmed.starts_with("Fn(")
        || raw_trimmed.starts_with("FnMut(")
        || raw_trimmed.starts_with("FnOnce(")
        || lower == "function"
    {
        return ExpectedTypeCategory::Function;
    }
    if lower == "object"
        || raw_trimmed.starts_with('{')
        || raw_trimmed.starts_with("Record<")
        || raw_trimmed.starts_with("HashMap<")
        || raw_trimmed.starts_with("BTreeMap<")
    {
        return ExpectedTypeCategory::Object;
    }
    if core.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
        return ExpectedTypeCategory::Custom;
    }
    ExpectedTypeCategory::Unknown
}

/// Analyzes `text` at 1-based `pos` using Tree-sitter (with line-aware recovery when incomplete
/// code creates `ERROR` nodes) and returns an [`ExpectedTypeHint`].
#[must_use]
pub fn analyze_expected_type(
    text: &str,
    language: LanguageId,
    pos: EditorPosition,
) -> ExpectedTypeHint {
    let byte_offset = position_to_byte_offset(text, pos);
    let line_before = line_prefix_at(text, pos);

    // 1. Try Tree-sitter AST analysis first (handles enclosing function return types, call args,
    //    variable declarations, conditions, and struct/object literals accurately across lines).
    if let Some(tree) = parse_with_tree_sitter(text, language, None)
        && let Some(hint) =
            analyze_with_tree_sitter(text, language, tree.root_node(), byte_offset, line_before)
        && hint.is_actionable()
    {
        return hint;
    }

    // 2. Fallback to language-dispatched line/context recovery for partial/unclosed syntax.
    analyze_line_fallback(text, language, pos, line_before)
}

fn analyze_with_tree_sitter(
    text: &str,
    language: LanguageId,
    root: Node<'_>,
    byte_offset: usize,
    line_before: &str,
) -> Option<ExpectedTypeHint> {
    let probe_byte = byte_offset
        .saturating_sub(1)
        .min(text.len().saturating_sub(1));
    let start_node = root
        .descendant_for_byte_range(probe_byte, probe_byte)
        .or_else(|| root.descendant_for_byte_range(byte_offset, byte_offset))?;

    match language {
        LanguageId::TypeScript | LanguageId::JavaScript => {
            analyze_ts_js_ast(text, start_node, byte_offset, line_before)
        }
        LanguageId::Rust => analyze_rust_ast(text, start_node, byte_offset, line_before),
        LanguageId::Python => analyze_python_ast(text, start_node, byte_offset, line_before),
        LanguageId::Java => analyze_java_ast(text, start_node, byte_offset, line_before),
        _ => None,
    }
}

fn analyze_ts_js_ast(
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

fn find_enclosing_ts_return_type(text: &str, from: Node<'_>) -> Option<String> {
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

fn analyze_rust_ast(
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

fn find_enclosing_rust_return_type(text: &str, from: Node<'_>) -> Option<String> {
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

/// Line-aware recovery analyzer for incomplete expressions where Tree-sitter wraps the line in `ERROR`.
fn analyze_line_fallback(
    text: &str,
    language: LanguageId,
    pos: EditorPosition,
    line_before: &str,
) -> ExpectedTypeHint {
    let trimmed = line_before.trim_start();

    // 1. Typed declaration / assignment: `const x: Foo = ...`, `let mut x: Vec<Bar> = ...`
    if let Some(eq_idx) = find_top_level_assignment_eq(trimmed) {
        let lhs = trimmed[..eq_idx].trim();
        if let Some(colon_idx) = find_type_annotation_colon(lhs) {
            let raw_ty = lhs[colon_idx + 1..].trim();
            if let Some(clean_ty) = extract_clean_type_annotation(raw_ty) {
                return hint_from_type(clean_ty, ExpectedTypeContextKind::Declaration, 0.9);
            }
        }
        if language == LanguageId::Java {
            let tokens: Vec<&str> = lhs
                .split_whitespace()
                .filter(|t| !matches!(*t, "final" | "private" | "public" | "protected" | "static"))
                .collect();
            if tokens.len() >= 2 {
                let raw_ty = tokens[tokens.len() - 2];
                if raw_ty != "var"
                    && let Some(clean_ty) = extract_clean_type_annotation(raw_ty)
                {
                    return hint_from_type(clean_ty, ExpectedTypeContextKind::Declaration, 0.9);
                }
            }
        }
    }

    // 2. Return statement fallback: scan upward for enclosing function signature
    if trimmed.starts_with("return ") || trimmed == "return" {
        if let Some(ret_ty) = scan_enclosing_return_type_lines(text, language, pos.line) {
            return hint_from_type(ret_ty, ExpectedTypeContextKind::Return, 0.85);
        }
        return ExpectedTypeHint {
            context_kind: ExpectedTypeContextKind::Return,
            confidence: 0.3,
            ..ExpectedTypeHint::default()
        };
    }

    // 3. Boolean condition: `if (`, `while (`, `else if (`, Rust `if `, `while `
    let bool_name = if language == LanguageId::Rust {
        "bool"
    } else {
        "boolean"
    };
    if is_boolean_condition_prefix(trimmed, language) {
        return boolean_condition_hint(bool_name, 0.85);
    }

    // 4. Open call argument: `foo(a, |`
    if let Some(arg_index) = find_open_call_arg_index(trimmed) {
        return ExpectedTypeHint {
            type_name: None,
            category: ExpectedTypeCategory::Unknown,
            context_kind: ExpectedTypeContextKind::CallArgument,
            is_boolean_context: false,
            is_numeric_context: false,
            confidence: 0.8,
            arg_index: Some(arg_index),
            property_name: None,
        };
    }

    // 5. Object / struct field value: `{ field: |` or `Config { timeout: |`
    if let Some(prop) = extract_trailing_property_name(trimmed) {
        return ExpectedTypeHint {
            type_name: None,
            category: ExpectedTypeCategory::Unknown,
            context_kind: ExpectedTypeContextKind::PropertyValue,
            is_boolean_context: false,
            is_numeric_context: false,
            confidence: 0.75,
            arg_index: None,
            property_name: Some(prop),
        };
    }

    // 6. Boolean / numeric binary operator right before caret
    let without_trailing_ident = trimmed
        .trim_end_matches(|c: char| is_ident_char(c))
        .trim_end();
    if without_trailing_ident.ends_with("&&")
        || without_trailing_ident.ends_with("||")
        || without_trailing_ident.ends_with('!')
    {
        return boolean_condition_hint(bool_name, 0.75);
    }
    if let Some(last_op) = without_trailing_ident.chars().last()
        && matches!(last_op, '-' | '*' | '/' | '%' | '<' | '>')
        && !without_trailing_ident.ends_with("=>")
        && !without_trailing_ident.ends_with("->")
    {
        let num_name = if language == LanguageId::Rust {
            "i32"
        } else {
            "number"
        };
        return numeric_context_hint(num_name, 0.7);
    }

    ExpectedTypeHint::default()
}

fn hint_from_type(
    type_name: String,
    context_kind: ExpectedTypeContextKind,
    confidence: f64,
) -> ExpectedTypeHint {
    let category = classify_type_name(&type_name);
    ExpectedTypeHint {
        type_name: Some(type_name),
        category,
        context_kind,
        is_boolean_context: category == ExpectedTypeCategory::Boolean,
        is_numeric_context: category == ExpectedTypeCategory::Number,
        confidence,
        arg_index: None,
        property_name: None,
    }
}

fn boolean_condition_hint(type_name: &str, confidence: f64) -> ExpectedTypeHint {
    ExpectedTypeHint {
        type_name: Some(type_name.to_owned()),
        category: ExpectedTypeCategory::Boolean,
        context_kind: ExpectedTypeContextKind::Condition,
        is_boolean_context: true,
        is_numeric_context: false,
        confidence,
        arg_index: None,
        property_name: None,
    }
}

fn numeric_context_hint(type_name: &str, confidence: f64) -> ExpectedTypeHint {
    ExpectedTypeHint {
        type_name: Some(type_name.to_owned()),
        category: ExpectedTypeCategory::Number,
        context_kind: ExpectedTypeContextKind::Unknown,
        is_boolean_context: false,
        is_numeric_context: true,
        confidence,
        arg_index: None,
        property_name: None,
    }
}

/// Checks whether a completion candidate's reported type/signature (`detail` / `labelDetails.detail`)
/// is compatible with `expected`, unwrapping `Promise<T>`, `Option<T>`, `Result<T, E>`,
/// `readonly T[]`, nullable unions `T | null | undefined`, and function return signatures.
#[must_use]
pub fn types_are_compatible(
    expected: &ExpectedTypeHint,
    candidate_type: &str,
    candidate_kind: Option<&str>,
) -> bool {
    let cand_trimmed = candidate_type.trim();
    if cand_trimmed.is_empty() {
        return false;
    }

    // Extract return type when candidate is a function/method signature.
    let effective_cand = extract_signature_return_type(cand_trimmed).unwrap_or(cand_trimmed);

    // Boolean context matching
    if expected.is_boolean_context {
        let cand_cat = classify_type_name(effective_cand);
        if cand_cat == ExpectedTypeCategory::Boolean {
            return true;
        }
    }

    // Numeric context matching
    if expected.is_numeric_context {
        let cand_cat = classify_type_name(effective_cand);
        if cand_cat == ExpectedTypeCategory::Number {
            return true;
        }
    }

    let Some(expected_raw) = expected.type_name.as_deref() else {
        return false;
    };

    let exp_core = unwrap_type_wrappers(expected_raw);
    let cand_core = unwrap_type_wrappers(effective_cand);
    if exp_core.is_empty() || cand_core.is_empty() {
        return false;
    }

    // Exact normalized match (case-sensitive for custom types, case-insensitive for primitives)
    if exp_core == cand_core {
        return true;
    }

    // Compatible primitive families (e.g. `boolean` vs `bool`, numeric types)
    let exp_cat = classify_type_name(&exp_core);
    let cand_cat = classify_type_name(&cand_core);
    if matches!(
        exp_cat,
        ExpectedTypeCategory::Boolean | ExpectedTypeCategory::Number | ExpectedTypeCategory::String
    ) && exp_cat == cand_cat
    {
        return true;
    }

    // Strip generic parameters for outer-container compatibility (e.g. `Array<User>` vs `readonly User[]`)
    let exp_base = strip_generic_args(&exp_core);
    let cand_base = strip_generic_args(&cand_core);
    if !exp_base.is_empty() && exp_base == cand_base {
        return true;
    }

    // Enum member compatibility: e.g. expected `Status`, candidate detail `Status.Active` or `Status::Active`
    if candidate_kind == Some("enumMember")
        && (cand_core.starts_with(&format!("{exp_base}."))
            || cand_core.starts_with(&format!("{exp_base}::")))
    {
        return true;
    }

    // Union compatibility on candidate side (e.g. `User | undefined` assignable when `User` expected)
    if effective_cand.contains('|') {
        for arm in effective_cand.split('|') {
            let arm_trimmed = arm.trim();
            if matches!(arm_trimmed, "null" | "undefined" | "never") {
                continue;
            }
            if unwrap_type_wrappers(arm_trimmed) == exp_core {
                return true;
            }
        }
    }

    false
}

/// Unwraps common wrapper types (`Promise<T>`, `Option<T>`, `Result<T, E>`, `readonly T[]`,
/// `&T`, `&mut T`, nullable `T | null | undefined`) into the core inner type name.
#[must_use]
pub fn unwrap_type_wrappers(raw: &str) -> String {
    let mut current = raw.trim().to_owned();
    // Strip leading `readonly ` or `&mut ` or `&`
    for _ in 0..4 {
        let trimmed = current.trim();
        let next = if let Some(rest) = trimmed.strip_prefix("readonly ") {
            rest.trim().to_owned()
        } else if let Some(rest) = trimmed.strip_prefix("&mut ") {
            rest.trim().to_owned()
        } else if let Some(rest) = trimmed.strip_prefix('&') {
            rest.trim().to_owned()
        } else if trimmed.starts_with('(') && trimmed.ends_with(')') && trimmed.len() > 2 {
            trimmed[1..trimmed.len() - 1].trim().to_owned()
        } else if let Some(inner) = strip_wrapper_generic(trimmed, "Promise")
            .or_else(|| strip_wrapper_generic(trimmed, "Option"))
            .or_else(|| strip_wrapper_generic(trimmed, "Box"))
            .or_else(|| strip_wrapper_generic(trimmed, "Arc"))
            .or_else(|| strip_wrapper_generic(trimmed, "Rc"))
        {
            inner
        } else if let Some(inner) = strip_first_generic_arg(trimmed, "Result") {
            inner
        } else if trimmed.contains('|') {
            // Strip `| null | undefined` from nullable unions
            let non_null: Vec<&str> = trimmed
                .split('|')
                .map(str::trim)
                .filter(|p| !p.is_empty() && !matches!(*p, "null" | "undefined"))
                .collect();
            if non_null.len() == 1 {
                non_null[0].to_owned()
            } else {
                break;
            }
        } else {
            break;
        };
        if next == current {
            break;
        }
        current = next;
    }
    current.trim().to_owned()
}

fn strip_wrapper_generic(text: &str, wrapper: &str) -> Option<String> {
    let rest = text.strip_prefix(wrapper)?.trim_start();
    let inner = rest.strip_prefix('<')?.strip_suffix('>')?.trim();
    if inner.is_empty() {
        None
    } else {
        Some(inner.to_owned())
    }
}

fn strip_first_generic_arg(text: &str, wrapper: &str) -> Option<String> {
    let inner = strip_wrapper_generic(text, wrapper)?;
    let mut depth = 0_usize;
    for (idx, ch) in inner.char_indices() {
        match ch {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                let first = inner[..idx].trim();
                return (!first.is_empty()).then(|| first.to_owned());
            }
            _ => {}
        }
    }
    Some(inner)
}

fn strip_generic_args(ty: &str) -> &str {
    ty.split('<').next().unwrap_or(ty).trim()
}

fn extract_signature_return_type(detail: &str) -> Option<&str> {
    // Rust style: `fn(...) -> RetType` or `pub fn foo(...) -> RetType`
    if let Some(arrow_idx) = detail.rfind("->") {
        let ret = detail[arrow_idx + 2..].trim();
        if !ret.is_empty() {
            return Some(ret);
        }
    }
    // TS arrow style: `(x: number) => RetType`
    if let Some(fat_idx) = detail.rfind("=>") {
        let ret = detail[fat_idx + 2..].trim();
        if !ret.is_empty() {
            return Some(ret);
        }
    }
    // TS method/property detail: `(method) UserService.getUser(id: string): User`
    // or `(property) Config.timeout: number` or `const user: User`
    if let Some(close_paren) = detail.rfind(')') {
        let after = detail[close_paren + 1..].trim();
        if let Some(rest) = after.strip_prefix(':') {
            let ret = rest.trim();
            if !ret.is_empty() {
                return Some(ret);
            }
        }
    }
    if !detail.contains('(')
        && let Some(colon_idx) = detail.rfind(':')
    {
        let ty = detail[colon_idx + 1..].trim();
        if !ty.is_empty() {
            return Some(ty);
        }
    }
    None
}

fn extract_clean_type_annotation(raw: &str) -> Option<String> {
    let trimmed = raw
        .trim()
        .trim_start_matches(':')
        .trim_start_matches("->")
        .trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn node_text<'a>(source: &'a str, node: Node<'_>) -> &'a str {
    let start = node.start_byte().min(source.len());
    let end = node.end_byte().min(source.len());
    source.get(start..end).unwrap_or("")
}

fn position_to_byte_offset(text: &str, pos: EditorPosition) -> usize {
    let target_line = pos.line.max(1);
    let target_col = pos.column.max(1);
    let mut cur_line = 1_usize;
    let mut line_start_byte = 0_usize;

    for (idx, b) in text.bytes().enumerate() {
        if cur_line == target_line {
            break;
        }
        if b == b'\n' {
            cur_line += 1;
            line_start_byte = idx + 1;
        }
    }

    let line_slice = &text[line_start_byte..];
    let line_end = line_slice.find('\n').unwrap_or(line_slice.len());
    let line_str = &line_slice[..line_end];

    for (chars_seen, (byte_i, _)) in line_str.char_indices().enumerate() {
        if chars_seen + 1 >= target_col {
            return line_start_byte + byte_i;
        }
    }
    line_start_byte + line_str.len()
}

fn line_prefix_at(text: &str, pos: EditorPosition) -> &str {
    let line_idx = pos.line.saturating_sub(1);
    let Some(line) = text.split('\n').nth(line_idx) else {
        return "";
    };
    let line = line.strip_suffix('\r').unwrap_or(line);
    let col_idx = pos.column.saturating_sub(1);
    let byte_end = line
        .char_indices()
        .nth(col_idx)
        .map(|(i, _)| i)
        .unwrap_or(line.len());
    &line[..byte_end]
}

fn count_commas_before(text: &str, start_byte: usize, end_byte: usize) -> usize {
    let slice = text
        .get(start_byte.min(text.len())..end_byte.min(text.len()))
        .unwrap_or("");
    let mut depth = 0_usize;
    let mut commas = 0_usize;
    let mut in_quote: Option<char> = None;
    let mut prev_escape = false;

    for (idx, ch) in slice.char_indices() {
        if idx == 0 && ch == '(' {
            continue;
        }
        if let Some(q) = in_quote {
            if prev_escape {
                prev_escape = false;
            } else if ch == '\\' {
                prev_escape = true;
            } else if ch == q {
                in_quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' | '`' => in_quote = Some(ch),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => commas += 1,
            _ => {}
        }
    }
    commas
}

fn find_top_level_assignment_eq(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut depth = 0_usize;
    let mut angle_depth = 0_usize;
    let mut i = 0_usize;
    while i < bytes.len() {
        let b = bytes[i];
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b'<' => angle_depth += 1,
            b'>' => angle_depth = angle_depth.saturating_sub(1),
            b'=' if depth == 0 && angle_depth == 0 => {
                let prev = if i > 0 { bytes[i - 1] } else { 0 };
                let next = bytes.get(i + 1).copied().unwrap_or(0);
                if !matches!(prev, b'=' | b'!' | b'<' | b'>') && !matches!(next, b'=' | b'>') {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn find_type_annotation_colon(lhs: &str) -> Option<usize> {
    let bytes = lhs.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b':' {
            let prev = if i > 0 { bytes[i - 1] } else { 0 };
            let next = bytes.get(i + 1).copied().unwrap_or(0);
            if prev != b':' && next != b':' {
                return Some(i);
            }
        }
    }
    None
}

fn is_boolean_condition_prefix(trimmed: &str, language: LanguageId) -> bool {
    if trimmed.starts_with("if (")
        || trimmed.starts_with("if(")
        || trimmed.starts_with("else if (")
        || trimmed.starts_with("else if(")
        || trimmed.starts_with("while (")
        || trimmed.starts_with("while(")
    {
        return !trimmed.contains('{');
    }
    if language == LanguageId::Rust
        && (trimmed.starts_with("if ")
            || trimmed.starts_with("else if ")
            || trimmed.starts_with("while "))
    {
        return !trimmed.contains('{');
    }
    false
}

fn find_open_call_arg_index(line: &str) -> Option<usize> {
    let mut paren_stack: Vec<usize> = Vec::new();
    let mut in_quote: Option<char> = None;
    let mut prev_escape = false;

    for (idx, ch) in line.char_indices() {
        if let Some(q) = in_quote {
            if prev_escape {
                prev_escape = false;
            } else if ch == '\\' {
                prev_escape = true;
            } else if ch == q {
                in_quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' | '`' => in_quote = Some(ch),
            '(' => paren_stack.push(idx),
            ')' => {
                paren_stack.pop();
            }
            _ => {}
        }
    }

    let open_idx = *paren_stack.last()?;
    let before_open = line[..open_idx].trim_end();
    let ident_start = before_open
        .rfind(|c: char| !is_ident_char(c))
        .map(|i| i + 1)
        .unwrap_or(0);
    let callee = &before_open[ident_start..];
    if callee.is_empty()
        || matches!(
            callee,
            "if" | "while" | "for" | "switch" | "catch" | "return" | "function"
        )
    {
        return None;
    }
    Some(count_commas_before(line, open_idx, line.len()))
}

fn extract_trailing_property_name(trimmed: &str) -> Option<String> {
    let open_brace = trimmed.rfind('{')?;
    let inside = &trimmed[open_brace + 1..];
    let segment = inside.rsplit(',').next().unwrap_or(inside).trim();
    let colon_idx = segment.find(':')?;
    // Ignore `::`
    if segment.as_bytes().get(colon_idx + 1) == Some(&b':') {
        return None;
    }
    let key = segment[..colon_idx]
        .trim()
        .trim_matches(|c| c == '"' || c == '\'');
    if !key.is_empty() && key.chars().all(is_ident_char) {
        Some(key.to_owned())
    } else {
        None
    }
}

fn scan_enclosing_return_type_lines(
    text: &str,
    language: LanguageId,
    caret_line_1based: usize,
) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let start_idx = caret_line_1based
        .saturating_sub(1)
        .min(lines.len().saturating_sub(1));
    for idx in (0..=start_idx).rev() {
        let line = lines.get(idx)?.trim();
        match language {
            LanguageId::Rust => {
                if line.contains("fn ")
                    && let Some(arrow_idx) = line.rfind("->")
                {
                    let rest = line[arrow_idx + 2..]
                        .trim()
                        .trim_end_matches('{')
                        .trim_end_matches("where")
                        .trim();
                    if !rest.is_empty() {
                        return Some(rest.to_owned());
                    }
                }
            }
            LanguageId::Python => {
                if line.contains("def ")
                    && let Some(arrow_idx) = line.rfind("->")
                {
                    let rest = line[arrow_idx + 2..].trim().trim_end_matches(':').trim();
                    if !rest.is_empty() && rest != "None" {
                        return Some(rest.to_owned());
                    }
                }
            }
            LanguageId::Java => {
                if let Some(paren_idx) = line.find('(')
                    && line.ends_with('{')
                {
                    let tokens: Vec<&str> = line[..paren_idx]
                        .split_whitespace()
                        .filter(|t| {
                            !matches!(
                                *t,
                                "public"
                                    | "private"
                                    | "protected"
                                    | "static"
                                    | "final"
                                    | "abstract"
                                    | "synchronized"
                                    | "default"
                            )
                        })
                        .collect();
                    if tokens.len() >= 2 {
                        let raw_ty = tokens[tokens.len() - 2];
                        if raw_ty != "void"
                            && !matches!(raw_ty, "if" | "for" | "while" | "switch" | "catch")
                        {
                            return Some(raw_ty.to_owned());
                        }
                    }
                }
            }
            LanguageId::TypeScript | LanguageId::JavaScript => {
                if (line.contains("function ") || line.contains("=>") || line.contains("):"))
                    && let Some(close_paren) = line.rfind(')')
                {
                    let after = line[close_paren + 1..].trim();
                    if let Some(rest) = after.strip_prefix(':') {
                        let ty = rest
                            .split('{')
                            .next()
                            .unwrap_or(rest)
                            .split("=>")
                            .next()
                            .unwrap_or(rest)
                            .trim();
                        if !ty.is_empty() {
                            return Some(ty.to_owned());
                        }
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn is_ident_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '$'
}

fn analyze_python_ast(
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

fn find_enclosing_python_return_type(text: &str, from: Node<'_>) -> Option<String> {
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

fn analyze_java_ast(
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

fn find_enclosing_java_return_type(text: &str, from: Node<'_>) -> Option<String> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_typescript_typed_declaration_return_call_and_condition() {
        let decl_src = "const user: UserProfile = ";
        let decl_hint = analyze_expected_type(
            decl_src,
            LanguageId::TypeScript,
            EditorPosition::new(1, decl_src.len() + 1),
        );
        assert_eq!(decl_hint.type_name.as_deref(), Some("UserProfile"));
        assert_eq!(decl_hint.context_kind, ExpectedTypeContextKind::Declaration);
        assert_eq!(decl_hint.category, ExpectedTypeCategory::Custom);

        let ret_src = "function loadOrder(): Promise<Order> {\n  return \n}";
        let ret_hint =
            analyze_expected_type(ret_src, LanguageId::TypeScript, EditorPosition::new(2, 10));
        assert_eq!(ret_hint.type_name.as_deref(), Some("Promise<Order>"));
        assert_eq!(ret_hint.context_kind, ExpectedTypeContextKind::Return);
        assert_eq!(ret_hint.category, ExpectedTypeCategory::Promise);

        let call_src = "saveOrder(orderId, ";
        let call_hint = analyze_expected_type(
            call_src,
            LanguageId::TypeScript,
            EditorPosition::new(1, call_src.len() + 1),
        );
        assert_eq!(
            call_hint.context_kind,
            ExpectedTypeContextKind::CallArgument
        );
        assert_eq!(call_hint.arg_index, Some(1));

        let cond_src = "if (";
        let cond_hint =
            analyze_expected_type(cond_src, LanguageId::TypeScript, EditorPosition::new(1, 5));
        assert!(cond_hint.is_boolean_context);
        assert_eq!(cond_hint.category, ExpectedTypeCategory::Boolean);
    }

    #[test]
    fn detects_rust_typed_let_return_and_condition() {
        let let_src = "fn demo() {\n    let cfg: AppConfig = \n}";
        let let_hint = analyze_expected_type(let_src, LanguageId::Rust, EditorPosition::new(2, 26));
        assert_eq!(let_hint.type_name.as_deref(), Some("AppConfig"));
        assert_eq!(let_hint.context_kind, ExpectedTypeContextKind::Declaration);

        let ret_src = "fn load_user() -> Result<User, DcError> {\n    return \n}";
        let ret_hint = analyze_expected_type(ret_src, LanguageId::Rust, EditorPosition::new(2, 12));
        assert_eq!(ret_hint.type_name.as_deref(), Some("Result<User, DcError>"));
        assert_eq!(ret_hint.category, ExpectedTypeCategory::Result);

        let cond_src = "fn check() {\n    if \n}";
        let cond_hint =
            analyze_expected_type(cond_src, LanguageId::Rust, EditorPosition::new(2, 8));
        assert!(cond_hint.is_boolean_context);
        assert_eq!(cond_hint.type_name.as_deref(), Some("bool"));
    }

    #[test]
    fn matches_compatible_types_across_wrappers_and_signatures() {
        let promise_order = hint_from_type(
            "Promise<Order>".to_owned(),
            ExpectedTypeContextKind::Return,
            0.95,
        );
        assert!(types_are_compatible(
            &promise_order,
            "(method) fetchOrder(id: string): Promise<Order>",
            Some("method")
        ));
        assert!(types_are_compatible(
            &promise_order,
            "Order | undefined",
            Some("variable")
        ));
        assert!(!types_are_compatible(
            &promise_order,
            "(property) count: number",
            Some("property")
        ));

        let rust_result = hint_from_type(
            "Result<User, DcError>".to_owned(),
            ExpectedTypeContextKind::Return,
            0.95,
        );
        assert!(types_are_compatible(
            &rust_result,
            "fn() -> Option<User>",
            Some("function")
        ));

        let bool_hint = boolean_condition_hint("boolean", 0.9);
        assert!(types_are_compatible(
            &bool_hint,
            "(method) isReady(): boolean",
            Some("method")
        ));
        assert!(types_are_compatible(
            &bool_hint,
            "fn(&self) -> bool",
            Some("method")
        ));
    }

    #[test]
    fn infers_python_pep484_and_java_static_expected_types() {
        let py_src = "def load_user(uid: int) -> UserProfile:\n    return ";
        let py_ret = analyze_expected_type(py_src, LanguageId::Python, EditorPosition::new(2, 12));
        assert_eq!(py_ret.type_name.as_deref(), Some("UserProfile"));
        assert_eq!(py_ret.context_kind, ExpectedTypeContextKind::Return);

        let py_ann = "active_order: Order = ";
        let py_decl = analyze_expected_type(py_ann, LanguageId::Python, EditorPosition::new(1, 23));
        assert_eq!(py_decl.type_name.as_deref(), Some("Order"));

        let java_src =
            "class Service {\n    public Order findOrder(long id) {\n        return \n    }\n}";
        let java_ret =
            analyze_expected_type(java_src, LanguageId::Java, EditorPosition::new(3, 16));
        assert_eq!(java_ret.type_name.as_deref(), Some("Order"));
        assert_eq!(java_ret.context_kind, ExpectedTypeContextKind::Return);

        let java_decl_src =
            "class Service {\n    void run() {\n        UserAccount account = \n    }\n}";
        let java_decl =
            analyze_expected_type(java_decl_src, LanguageId::Java, EditorPosition::new(3, 31));
        assert_eq!(java_decl.type_name.as_deref(), Some("UserAccount"));
    }
}
