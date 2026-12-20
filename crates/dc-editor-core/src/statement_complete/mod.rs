//! Structural Complete Current Statement engine (`Cmd/Ctrl+Shift+Enter`, Prompt 004).
//!
//! Uses Tree-sitter + line-aware structural analysis to complete the statement on the active line
//! atomically:
//! - Closes unclosed quotes, `()`, `[]`, and incomplete call expressions (`foo(a, b` -> `foo(a, b);`).
//! - Expands control structures & declarations (`if (ready` -> `if (ready) {\n  |\n}`,
//!   `function foo(a` -> `function foo(a) {\n  |\n}`, Rust `fn run(x: i32` -> `fn run(x: i32) {\n    |\n}`).
//! - Inserts a cleanly indented newline below an already-complete statement without corrupting it.
//! - Returns an atomic [`StatementCompletionEdit`] (`edits: Vec<BatchTextEdit>`, `next_caret`).

use crate::document::EditorPosition;
use crate::highlight::LanguageId;
use crate::session::{BatchTextEdit, IndentStyle};
use crate::treesitter::parse_with_tree_sitter;
use serde::{Deserialize, Serialize};

mod helpers;
mod languages;
#[cfg(test)]
mod tests;

use helpers::*;
use languages::*;

/// Atomic edit result returned by [`complete_current_statement`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatementCompletionEdit {
    pub edits: Vec<BatchTextEdit>,
    pub next_caret: EditorPosition,
    pub description: String,
    pub changed: bool,
}

/// Computes an atomic statement completion edit at 1-based `pos` in `text`.
#[must_use]
pub fn complete_current_statement(
    text: &str,
    language: LanguageId,
    pos: EditorPosition,
    indent_style: IndentStyle,
) -> StatementCompletionEdit {
    let lines: Vec<&str> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    let line_1based = pos.line.clamp(1, lines.len().max(1));
    let line_str = lines.get(line_1based - 1).copied().unwrap_or("");
    let line_char_len = line_str.chars().count();
    let base_indent = leading_whitespace(line_str);
    let base_indent_cols = base_indent.chars().count();
    let indent_unit = indent_style.unit_str();
    let inner_indent = format!("{base_indent}{indent_unit}");
    let inner_indent_cols = inner_indent.chars().count();
    let trimmed = line_str.trim();

    // Empty / whitespace-only line: insert indented newline cleanly
    if trimmed.is_empty() {
        let insert_pos = EditorPosition::new(line_1based, line_char_len + 1);
        return StatementCompletionEdit {
            edits: vec![BatchTextEdit {
                start: insert_pos,
                end: insert_pos,
                new_text: format!("\n{base_indent}"),
                utf16_columns: false,
            }],
            next_caret: EditorPosition::new(line_1based + 1, base_indent_cols + 1),
            description: "Insert new line".to_owned(),
            changed: true,
        };
    }

    // Comment line: jump cleanly to next line with same indentation
    if trimmed.starts_with("//") || trimmed.starts_with('#') || trimmed.starts_with("/*") {
        let end_pos = EditorPosition::new(line_1based, line_char_len + 1);
        return StatementCompletionEdit {
            edits: vec![BatchTextEdit {
                start: end_pos,
                end: end_pos,
                new_text: format!("\n{base_indent}"),
                utf16_columns: false,
            }],
            next_caret: EditorPosition::new(line_1based + 1, base_indent_cols + 1),
            description: "Continue after comment".to_owned(),
            changed: true,
        };
    }

    // Consult Tree-sitter syntax tree to check if document currently has syntax errors on this line
    let has_ts_error = parse_with_tree_sitter(text, language, None)
        .map(|tree| tree.root_node().has_error())
        .unwrap_or(false);

    // Strip inline trailing comment when computing syntactic structure, keeping original length
    let code_part = strip_trailing_line_comment(line_str);
    let code_trimmed = code_part.trim();
    let code_trim_end = code_part.trim_end();
    let code_end_col = code_trim_end.chars().count() + 1;
    let line_end_pos = EditorPosition::new(line_1based, line_char_len + 1);

    // Compute missing closing quote & delimiters (`)`, `]`) on this line
    let balance = scan_line_delimiters(code_trim_end, language);
    let mut closing_suffix = String::new();
    if let Some(q) = balance.unclosed_quote {
        closing_suffix.push(q);
    }
    for delim in balance.unclosed_stack.iter().rev() {
        match delim {
            '(' => closing_suffix.push(')'),
            '[' => closing_suffix.push(']'),
            '<' => closing_suffix.push('>'),
            _ => {}
        }
    }

    // Check if the line already opens a `{` block at end (e.g. `if (ready) {`)
    if code_trim_end.ends_with('{') && closing_suffix.is_empty() {
        let needs_closing_brace = count_unmatched_open_braces(text) > 0 || has_ts_error;
        let insertion = if needs_closing_brace {
            format!("\n{inner_indent}\n{base_indent}}}")
        } else {
            format!("\n{inner_indent}")
        };
        return StatementCompletionEdit {
            edits: vec![BatchTextEdit {
                start: line_end_pos,
                end: line_end_pos,
                new_text: insertion,
                utf16_columns: false,
            }],
            next_caret: EditorPosition::new(line_1based + 1, inner_indent_cols + 1),
            description: "Open block body".to_owned(),
            changed: true,
        };
    }

    // Language-specific structural completion
    match language {
        LanguageId::TypeScript | LanguageId::JavaScript => complete_ts_js_statement(
            line_1based,
            line_char_len,
            code_trimmed,
            code_end_col,
            &closing_suffix,
            &base_indent,
            base_indent_cols,
            &inner_indent,
            inner_indent_cols,
        ),
        LanguageId::Rust => complete_rust_statement(
            line_1based,
            line_char_len,
            code_trimmed,
            code_end_col,
            &closing_suffix,
            &base_indent,
            base_indent_cols,
            &inner_indent,
            inner_indent_cols,
        ),
        LanguageId::Python => complete_python_statement(
            line_1based,
            line_char_len,
            code_trimmed,
            code_end_col,
            &closing_suffix,
            &base_indent,
            base_indent_cols,
            &inner_indent,
            inner_indent_cols,
        ),
        LanguageId::Java => complete_java_statement(
            line_1based,
            line_char_len,
            code_trimmed,
            code_end_col,
            &closing_suffix,
            &base_indent,
            base_indent_cols,
            &inner_indent,
            inner_indent_cols,
        ),
        LanguageId::Css => complete_css_statement(
            line_1based,
            line_char_len,
            code_trimmed,
            code_end_col,
            &closing_suffix,
            &base_indent,
            base_indent_cols,
            &inner_indent,
            inner_indent_cols,
        ),
        LanguageId::Json => complete_json_statement(
            line_1based,
            line_char_len,
            code_trimmed,
            code_end_col,
            &closing_suffix,
            &base_indent,
            base_indent_cols,
        ),
        _ => complete_generic_statement(
            line_1based,
            line_char_len,
            code_trimmed,
            code_end_col,
            &closing_suffix,
            &base_indent,
            base_indent_cols,
        ),
    }
}
