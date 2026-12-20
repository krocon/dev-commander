//! WebStorm-style Postfix Completion templates (JS/TS and Rust) and
//! Language Injection detection (Angular `@Component`, tagged templates, and `/* language=... */`).

use crate::highlight::LanguageId;
use serde::{Deserialize, Serialize};

mod injected;
mod templates;
#[cfg(test)]
mod tests;

pub use injected::detect_injected_languages;

use templates::*;

/// Expansion result returned by `expand_postfix` / `expand_postfix_with_ast`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PostfixExpansion {
    /// 0-based Unicode scalar column on the current line where replacement begins.
    pub replace_start_col: usize,
    /// Plain expanded replacement code replacing `line_prefix[replace_start_col..]`.
    pub replacement: String,
    /// LSP/TextMate snippet body with real `$1`/`$0` tabstops for interactive snippet sessions.
    #[serde(default)]
    pub snippet_body: String,
    /// Character offset inside `replacement` where the caret should be placed.
    pub caret_offset: usize,
    /// Human-readable description shown in completion popups.
    pub description: String,
}

/// Detected embedded/injected language range inside a host source file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InjectedLanguageSpan {
    pub language: LanguageId,
    /// 1-based inclusive start line of the injected content.
    pub start_line: usize,
    /// 1-based inclusive end line of the injected content.
    pub end_line: usize,
    /// 0-based Unicode scalar start column on `start_line` (after opening delimiter).
    pub start_col: usize,
    /// 0-based exclusive Unicode scalar end column on `end_line` (before closing delimiter).
    pub end_col: usize,
}

/// Expands a postfix completion trigger at the end of `line_prefix` for `lang`.
///
/// Supported triggers:
/// - JS/TS: `.log`, `.if`, `.else`, `.not`, `.for`, `.fori`, `.await`, `.return`,
///   `.const`, `.let`, `.try`, `.typeof`, `.par`.
/// - Rust: `.dbg`, `.println`, `.if`, `.let`, `.letm`, `.match`, `.some`, `.ok`,
///   `.err`, `.ref`, `.box`, `.await`.
pub fn expand_postfix(line_prefix: &str, lang: LanguageId) -> Option<PostfixExpansion> {
    let dot_byte = line_prefix.rfind('.')?;
    let trigger = &line_prefix[dot_byte + 1..];
    if trigger.is_empty() || !trigger.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }

    let before_dot = &line_prefix[..dot_byte];
    let (replace_start_col, expr) = extract_postfix_expr(before_dot)?;
    if expr.is_empty() {
        return None;
    }

    let indent: String = line_prefix
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();

    let (replacement, snippet_body, caret_offset, description) = match lang {
        LanguageId::JavaScript | LanguageId::TypeScript => {
            expand_js_ts_postfix(expr, trigger, &indent)?
        }
        LanguageId::Java => expand_java_postfix(expr, trigger, &indent)?,
        LanguageId::Rust => expand_rust_postfix(expr, trigger, &indent)?,
        LanguageId::Python => expand_python_postfix(expr, trigger, &indent)?,
        _ => return None,
    };

    Some(PostfixExpansion {
        replace_start_col,
        replacement,
        snippet_body,
        caret_offset,
        description: description.to_owned(),
    })
}

/// Tree-sitter AST-backed postfix expansion that accurately resolves chained calls
/// (`a.b(1, 2).c.log`), generics/turbofish (`vec::<i32>().len().dbg`), and parenthesized
/// expressions before `.trigger`, falling back to the lexical scanner if AST parsing is
/// unavailable for `lang`.
pub fn expand_postfix_with_ast(
    full_source: &str,
    line_1based: usize,
    col_1based: usize,
    lang: LanguageId,
) -> Option<PostfixExpansion> {
    let line_text = full_source.split('\n').nth(line_1based.saturating_sub(1))?;
    let line_chars: Vec<(usize, char)> = line_text.char_indices().collect();
    let end_char = col_1based.saturating_sub(1).min(line_chars.len());
    let end_byte = if end_char < line_chars.len() {
        line_chars[end_char].0
    } else {
        line_text.len()
    };
    let line_prefix = &line_text[..end_byte];
    let dot_byte = line_prefix.rfind('.')?;
    let trigger = &line_prefix[dot_byte + 1..];
    if trigger.is_empty() || !trigger.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }

    let before_dot = &line_prefix[..dot_byte];
    let (replace_start_col, expr) = extract_postfix_expr_with_treesitter(before_dot, lang)
        .or_else(|| extract_postfix_expr(before_dot))?;
    if expr.is_empty() {
        return None;
    }

    let indent: String = line_prefix
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();

    let (replacement, snippet_body, caret_offset, description) = match lang {
        LanguageId::JavaScript | LanguageId::TypeScript => {
            expand_js_ts_postfix(expr, trigger, &indent)?
        }
        LanguageId::Java => expand_java_postfix(expr, trigger, &indent)?,
        LanguageId::Rust => expand_rust_postfix(expr, trigger, &indent)?,
        LanguageId::Python => expand_python_postfix(expr, trigger, &indent)?,
        _ => return None,
    };

    Some(PostfixExpansion {
        replace_start_col,
        replacement,
        snippet_body,
        caret_offset,
        description: description.to_owned(),
    })
}

fn extract_postfix_expr_with_treesitter(
    before_dot: &str,
    lang: LanguageId,
) -> Option<(usize, &str)> {
    let ts_lang = crate::treesitter::ts_language_for(lang)?;
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&ts_lang).ok()?;

    // Parse the line slice up to the dot so Tree-sitter produces clean expression nodes
    // even for incomplete lines. Java requires a class/method wrapper around statements.
    let (probe, offset_bias) = if lang == LanguageId::Java {
        let prefix = "class _ { void _() { ";
        (format!("{prefix}{before_dot}; }}"), prefix.len())
    } else {
        (format!("{before_dot};"), 0)
    };
    let tree = parser.parse(&probe, None)?;
    let root = tree.root_node();
    let trimmed_len = before_dot.trim_end().len();
    let target_byte = offset_bias + trimmed_len.checked_sub(1)?;
    let mut node = root.descendant_for_byte_range(target_byte, target_byte)?;

    let mut best_start = node.start_byte().saturating_sub(offset_bias);
    let end_byte = trimmed_len;
    let probe_end_byte = offset_bias + end_byte;

    loop {
        if node.end_byte() == probe_end_byte
            && node.start_byte() >= offset_bias
            && is_postfix_expr_node_kind(node.kind())
        {
            best_start = node.start_byte() - offset_bias;
        }
        let Some(parent) = node.parent() else {
            break;
        };
        if parent.start_byte() < offset_bias {
            break;
        }
        if parent.end_byte() > probe_end_byte {
            // Do not climb into a statement/assignment that extends past the expression
            // (except when the extra byte is only our synthetic trailing `;`).
            let trailing_only_semi =
                parent.end_byte() == probe_end_byte + 1 && is_postfix_expr_node_kind(parent.kind());
            if !trailing_only_semi {
                break;
            }
        }
        if is_postfix_boundary_node_kind(parent.kind()) {
            break;
        }
        node = parent;
    }

    if best_start >= end_byte || !before_dot.is_char_boundary(best_start) {
        return None;
    }
    let expr = before_dot[best_start..end_byte].trim();
    if expr.is_empty() {
        return None;
    }
    let replace_start_col = before_dot[..best_start].chars().count();
    Some((replace_start_col, expr))
}

fn is_postfix_expr_node_kind(kind: &str) -> bool {
    matches!(
        kind,
        "identifier"
            | "property_identifier"
            | "field_identifier"
            | "member_expression"
            | "subscript_expression"
            | "call_expression"
            | "new_expression"
            | "parenthesized_expression"
            | "await_expression"
            | "unary_expression"
            | "non_null_expression"
            | "as_expression"
            | "type_assertion"
            | "this"
            | "super"
            | "string"
            | "template_string"
            | "number"
            | "true"
            | "false"
            | "array"
            | "object"
            // Rust AST expression kinds
            | "field_expression"
            | "index_expression"
            | "scoped_identifier"
            | "generic_function"
            | "macro_invocation"
            | "reference_expression"
            | "dereference_expression"
            | "try_expression"
            | "tuple_expression"
            | "array_expression"
            | "struct_expression"
            | "self"
            | "string_literal"
            | "integer_literal"
            | "float_literal"
            | "boolean_literal"
            // Python AST expression kinds
            | "attribute"
            | "call"
            | "subscript"
            | "list"
            | "dictionary"
            | "tuple"
            | "set"
            | "integer"
            | "float"
            | "none"
            | "not_operator"
            | "await"
            // Java AST expression kinds
            | "method_invocation"
            | "field_access"
            | "array_access"
            | "object_creation_expression"
            | "cast_expression"
            | "character_literal"
            | "decimal_integer_literal"
            | "decimal_floating_point_literal"
            | "null_literal"
            | "class_literal"
            | "lambda_expression"
    )
}

fn is_postfix_boundary_node_kind(kind: &str) -> bool {
    matches!(
        kind,
        "program"
            | "source_file"
            | "module"
            | "expression_statement"
            | "lexical_declaration"
            | "local_variable_declaration"
            | "variable_declarator"
            | "assignment_expression"
            | "assignment"
            | "binary_expression"
            | "return_statement"
            | "let_declaration"
            | "block"
            | "statement_block"
            | "method_declaration"
            | "constructor_declaration"
            | "class_body"
            | "ERROR"
    )
}
