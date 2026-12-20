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

mod analyzers;
mod fallback_compat;
#[cfg(test)]
mod tests;

pub use fallback_compat::{types_are_compatible, unwrap_type_wrappers};

use analyzers::*;
use fallback_compat::*;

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
