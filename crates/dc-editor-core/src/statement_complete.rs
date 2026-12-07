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

#[allow(clippy::too_many_arguments)]
fn complete_ts_js_statement(
    line_1based: usize,
    line_char_len: usize,
    code_trimmed: &str,
    code_end_col: usize,
    closing_suffix: &str,
    base_indent: &str,
    base_indent_cols: usize,
    inner_indent: &str,
    inner_indent_cols: usize,
) -> StatementCompletionEdit {
    let insert_at = EditorPosition::new(line_1based, code_end_col);

    // 1. Control-flow & declaration headers -> close missing parens + open `{ \n  |\n}`
    if is_ts_js_block_header(code_trimmed) && !code_trimmed.ends_with(';') {
        let mut suffix = String::new();
        suffix.push_str(closing_suffix);
        if needs_empty_parens_for_ts_header(code_trimmed, closing_suffix) {
            suffix.push_str("()");
        }
        suffix.push_str(&format!(" {{\n{inner_indent}\n{base_indent}}}"));
        return StatementCompletionEdit {
            edits: vec![BatchTextEdit {
                start: insert_at,
                end: insert_at,
                new_text: suffix,
                utf16_columns: false,
            }],
            next_caret: EditorPosition::new(line_1based + 1, inner_indent_cols + 1),
            description: "Complete block statement".to_owned(),
            changed: true,
        };
    }

    // 2. Arrow function header ending in `=>` -> open `{ \n  |\n}`
    if code_trimmed.ends_with("=>") && closing_suffix.is_empty() {
        return StatementCompletionEdit {
            edits: vec![BatchTextEdit {
                start: insert_at,
                end: insert_at,
                new_text: format!(" {{\n{inner_indent}\n{base_indent}}}"),
                utf16_columns: false,
            }],
            next_caret: EditorPosition::new(line_1based + 1, inner_indent_cols + 1),
            description: "Complete arrow function block".to_owned(),
            changed: true,
        };
    }

    // 3. Already-complete statement (`;` / `}` / `,`) with balanced delimiters -> insert indented newline
    if closing_suffix.is_empty()
        && (code_trimmed.ends_with(';')
            || code_trimmed.ends_with('}')
            || code_trimmed.ends_with(','))
    {
        let end_pos = EditorPosition::new(line_1based, line_char_len + 1);
        return StatementCompletionEdit {
            edits: vec![BatchTextEdit {
                start: end_pos,
                end: end_pos,
                new_text: format!("\n{base_indent}"),
                utf16_columns: false,
            }],
            next_caret: EditorPosition::new(line_1based + 1, base_indent_cols + 1),
            description: "Start next statement".to_owned(),
            changed: true,
        };
    }

    // 4. Incomplete expression / declaration -> close delimiters and append `;`
    let mut suffix = closing_suffix.to_owned();
    if !code_trimmed.ends_with(';') && !code_trimmed.ends_with(':') {
        suffix.push(';');
    }
    let next_col = code_end_col + suffix.chars().count();
    StatementCompletionEdit {
        edits: vec![BatchTextEdit {
            start: insert_at,
            end: insert_at,
            new_text: suffix,
            utf16_columns: false,
        }],
        next_caret: EditorPosition::new(line_1based, next_col),
        description: "Complete statement with semicolon".to_owned(),
        changed: true,
    }
}

#[allow(clippy::too_many_arguments)]
fn complete_rust_statement(
    line_1based: usize,
    line_char_len: usize,
    code_trimmed: &str,
    code_end_col: usize,
    closing_suffix: &str,
    base_indent: &str,
    base_indent_cols: usize,
    inner_indent: &str,
    inner_indent_cols: usize,
) -> StatementCompletionEdit {
    let insert_at = EditorPosition::new(line_1based, code_end_col);

    // 1. Rust block headers (`fn`, `if`, `else`, `while`, `for`, `match`, `loop`, `struct`, `enum`, `trait`, `impl`, `mod`)
    if is_rust_block_header(code_trimmed) && !code_trimmed.ends_with(';') {
        let mut suffix = closing_suffix.to_owned();
        if needs_empty_parens_for_rust_fn(code_trimmed, closing_suffix) {
            suffix.push_str("()");
        }
        suffix.push_str(&format!(" {{\n{inner_indent}\n{base_indent}}}"));
        return StatementCompletionEdit {
            edits: vec![BatchTextEdit {
                start: insert_at,
                end: insert_at,
                new_text: suffix,
                utf16_columns: false,
            }],
            next_caret: EditorPosition::new(line_1based + 1, inner_indent_cols + 1),
            description: "Complete Rust block".to_owned(),
            changed: true,
        };
    }

    // 2. Already complete statement (`;` / `}` / `,`) -> cleanly add indented line below
    if closing_suffix.is_empty()
        && (code_trimmed.ends_with(';')
            || code_trimmed.ends_with('}')
            || code_trimmed.ends_with(','))
    {
        let end_pos = EditorPosition::new(line_1based, line_char_len + 1);
        return StatementCompletionEdit {
            edits: vec![BatchTextEdit {
                start: end_pos,
                end: end_pos,
                new_text: format!("\n{base_indent}"),
                utf16_columns: false,
            }],
            next_caret: EditorPosition::new(line_1based + 1, base_indent_cols + 1),
            description: "Start next statement".to_owned(),
            changed: true,
        };
    }

    // 3. Rust `let` / expression / macro call -> close delimiters + `;`
    let mut suffix = closing_suffix.to_owned();
    if !code_trimmed.ends_with(';') {
        suffix.push(';');
    }
    let next_col = code_end_col + suffix.chars().count();
    StatementCompletionEdit {
        edits: vec![BatchTextEdit {
            start: insert_at,
            end: insert_at,
            new_text: suffix,
            utf16_columns: false,
        }],
        next_caret: EditorPosition::new(line_1based, next_col),
        description: "Complete Rust statement".to_owned(),
        changed: true,
    }
}

#[allow(clippy::too_many_arguments)]
fn complete_css_statement(
    line_1based: usize,
    line_char_len: usize,
    code_trimmed: &str,
    code_end_col: usize,
    closing_suffix: &str,
    base_indent: &str,
    base_indent_cols: usize,
    inner_indent: &str,
    inner_indent_cols: usize,
) -> StatementCompletionEdit {
    let insert_at = EditorPosition::new(line_1based, code_end_col);
    if closing_suffix.is_empty() && (code_trimmed.ends_with(';') || code_trimmed.ends_with('}')) {
        let end_pos = EditorPosition::new(line_1based, line_char_len + 1);
        return StatementCompletionEdit {
            edits: vec![BatchTextEdit {
                start: end_pos,
                end: end_pos,
                new_text: format!("\n{base_indent}"),
                utf16_columns: false,
            }],
            next_caret: EditorPosition::new(line_1based + 1, base_indent_cols + 1),
            description: "Start next CSS line".to_owned(),
            changed: true,
        };
    }
    if code_trimmed.contains(':')
        && !code_trimmed.starts_with('.')
        && !code_trimmed.starts_with('#')
    {
        let suffix = format!("{closing_suffix};");
        let next_col = code_end_col + suffix.chars().count();
        return StatementCompletionEdit {
            edits: vec![BatchTextEdit {
                start: insert_at,
                end: insert_at,
                new_text: suffix,
                utf16_columns: false,
            }],
            next_caret: EditorPosition::new(line_1based, next_col),
            description: "Complete CSS declaration".to_owned(),
            changed: true,
        };
    }
    let suffix = format!("{closing_suffix} {{\n{inner_indent}\n{base_indent}}}");
    StatementCompletionEdit {
        edits: vec![BatchTextEdit {
            start: insert_at,
            end: insert_at,
            new_text: suffix,
            utf16_columns: false,
        }],
        next_caret: EditorPosition::new(line_1based + 1, inner_indent_cols + 1),
        description: "Complete CSS rule block".to_owned(),
        changed: true,
    }
}

fn complete_json_statement(
    line_1based: usize,
    line_char_len: usize,
    code_trimmed: &str,
    code_end_col: usize,
    closing_suffix: &str,
    base_indent: &str,
    base_indent_cols: usize,
) -> StatementCompletionEdit {
    if !closing_suffix.is_empty() {
        let insert_at = EditorPosition::new(line_1based, code_end_col);
        let next_col = code_end_col + closing_suffix.chars().count();
        return StatementCompletionEdit {
            edits: vec![BatchTextEdit {
                start: insert_at,
                end: insert_at,
                new_text: closing_suffix.to_owned(),
                utf16_columns: false,
            }],
            next_caret: EditorPosition::new(line_1based, next_col),
            description: "Close JSON delimiters".to_owned(),
            changed: true,
        };
    }
    let end_pos = EditorPosition::new(line_1based, line_char_len + 1);
    let prefix = if code_trimmed.ends_with(',')
        || code_trimmed.ends_with('{')
        || code_trimmed.ends_with('[')
    {
        ""
    } else {
        ","
    };
    StatementCompletionEdit {
        edits: vec![BatchTextEdit {
            start: end_pos,
            end: end_pos,
            new_text: format!("{prefix}\n{base_indent}"),
            utf16_columns: false,
        }],
        next_caret: EditorPosition::new(line_1based + 1, base_indent_cols + 1),
        description: "Continue JSON entry".to_owned(),
        changed: true,
    }
}

fn complete_generic_statement(
    line_1based: usize,
    line_char_len: usize,
    _code_trimmed: &str,
    code_end_col: usize,
    closing_suffix: &str,
    base_indent: &str,
    base_indent_cols: usize,
) -> StatementCompletionEdit {
    if !closing_suffix.is_empty() {
        let insert_at = EditorPosition::new(line_1based, code_end_col);
        let next_col = code_end_col + closing_suffix.chars().count();
        return StatementCompletionEdit {
            edits: vec![BatchTextEdit {
                start: insert_at,
                end: insert_at,
                new_text: closing_suffix.to_owned(),
                utf16_columns: false,
            }],
            next_caret: EditorPosition::new(line_1based, next_col),
            description: "Close unclosed delimiters".to_owned(),
            changed: true,
        };
    }
    let end_pos = EditorPosition::new(line_1based, line_char_len + 1);
    StatementCompletionEdit {
        edits: vec![BatchTextEdit {
            start: end_pos,
            end: end_pos,
            new_text: format!("\n{base_indent}"),
            utf16_columns: false,
        }],
        next_caret: EditorPosition::new(line_1based + 1, base_indent_cols + 1),
        description: "Insert new line".to_owned(),
        changed: true,
    }
}

fn is_ts_js_block_header(trimmed: &str) -> bool {
    if trimmed.ends_with('}') {
        return false;
    }
    let stripped = strip_ts_modifiers(trimmed);
    starts_with_keyword(stripped, "if")
        || starts_with_keyword(stripped, "else if")
        || stripped == "else"
        || starts_with_keyword(stripped, "for")
        || starts_with_keyword(stripped, "while")
        || starts_with_keyword(stripped, "switch")
        || stripped == "try"
        || starts_with_keyword(stripped, "catch")
        || stripped == "finally"
        || starts_with_keyword(stripped, "function")
        || starts_with_keyword(stripped, "class")
        || starts_with_keyword(stripped, "interface")
        || starts_with_keyword(stripped, "enum")
        || starts_with_keyword(stripped, "namespace")
}

fn needs_empty_parens_for_ts_header(trimmed: &str, closing_suffix: &str) -> bool {
    let stripped = strip_ts_modifiers(trimmed);
    starts_with_keyword(stripped, "function")
        && !stripped.contains('(')
        && !closing_suffix.contains(')')
}

fn strip_ts_modifiers(mut s: &str) -> &str {
    loop {
        let next = s
            .strip_prefix("export ")
            .or_else(|| s.strip_prefix("default "))
            .or_else(|| s.strip_prefix("async "))
            .or_else(|| s.strip_prefix("abstract "))
            .or_else(|| s.strip_prefix("declare "))
            .or_else(|| s.strip_prefix("public "))
            .or_else(|| s.strip_prefix("private "))
            .or_else(|| s.strip_prefix("protected "));
        if let Some(rest) = next {
            s = rest.trim_start();
        } else {
            return s;
        }
    }
}

fn is_rust_block_header(trimmed: &str) -> bool {
    if trimmed.ends_with('}') {
        return false;
    }
    // `let x = match y` opens a block, whereas plain `let x = foo()` does not
    if let Some(eq_idx) = trimmed.find('=')
        && trimmed.starts_with("let ")
    {
        let rhs = trimmed[eq_idx + 1..].trim_start();
        return starts_with_keyword(rhs, "match") || starts_with_keyword(rhs, "if");
    }
    let stripped = strip_rust_modifiers(trimmed);
    starts_with_keyword(stripped, "fn")
        || starts_with_keyword(stripped, "if")
        || starts_with_keyword(stripped, "else if")
        || stripped == "else"
        || starts_with_keyword(stripped, "while")
        || starts_with_keyword(stripped, "for")
        || starts_with_keyword(stripped, "match")
        || stripped == "loop"
        || starts_with_keyword(stripped, "struct")
        || starts_with_keyword(stripped, "enum")
        || starts_with_keyword(stripped, "trait")
        || starts_with_keyword(stripped, "impl")
        || starts_with_keyword(stripped, "mod")
}

fn needs_empty_parens_for_rust_fn(trimmed: &str, closing_suffix: &str) -> bool {
    let stripped = strip_rust_modifiers(trimmed);
    starts_with_keyword(stripped, "fn") && !stripped.contains('(') && !closing_suffix.contains(')')
}

fn strip_rust_modifiers(mut s: &str) -> &str {
    loop {
        let next = if let Some(rest) = s.strip_prefix("pub(") {
            rest.find(')').map(|idx| &rest[idx + 1..])
        } else {
            s.strip_prefix("pub ")
                .or_else(|| s.strip_prefix("async "))
                .or_else(|| s.strip_prefix("unsafe "))
                .or_else(|| s.strip_prefix("const "))
                .or_else(|| s.strip_prefix("extern "))
        };
        if let Some(rest) = next {
            s = rest.trim_start();
        } else {
            return s;
        }
    }
}

fn starts_with_keyword(text: &str, kw: &str) -> bool {
    let Some(rest) = text.strip_prefix(kw) else {
        return false;
    };
    rest.is_empty()
        || rest.starts_with(' ')
        || rest.starts_with('(')
        || rest.starts_with('<')
        || rest.starts_with('{')
}

struct LineDelimiterBalance {
    unclosed_quote: Option<char>,
    unclosed_stack: Vec<char>,
}

fn scan_line_delimiters(line: &str, language: LanguageId) -> LineDelimiterBalance {
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    let mut stack: Vec<char> = Vec::new();
    let chars: Vec<char> = line.chars().collect();

    for (idx, &ch) in chars.iter().enumerate() {
        if let Some(q) = in_quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                in_quote = None;
            }
            continue;
        }
        match ch {
            '"' | '`' => in_quote = Some(ch),
            '\'' => {
                // In Rust, skip lifetimes like `'a` or `'static` (not string quotes)
                let is_rust_lifetime = language == LanguageId::Rust
                    && chars
                        .get(idx + 1)
                        .is_some_and(|next| next.is_alphabetic() || *next == '_')
                    && chars.get(idx + 2) != Some(&'\'');
                if !is_rust_lifetime {
                    in_quote = Some('\'');
                }
            }
            '(' | '[' => stack.push(ch),
            ')' if stack.last() == Some(&'(') => {
                stack.pop();
            }
            ']' if stack.last() == Some(&'[') => {
                stack.pop();
            }
            _ => {}
        }
    }

    LineDelimiterBalance {
        unclosed_quote: in_quote,
        unclosed_stack: stack,
    }
}

fn strip_trailing_line_comment(line: &str) -> &str {
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    let bytes = line.as_bytes();
    let mut i = 0_usize;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q as u8 {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        if matches!(b, b'"' | b'\'' | b'`') {
            in_quote = Some(b as char);
            i += 1;
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            return &line[..i];
        }
        i += 1;
    }
    line
}

fn count_unmatched_open_braces(text: &str) -> isize {
    let mut balance = 0_isize;
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    for ch in text.chars() {
        if let Some(q) = in_quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                in_quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' | '`' => in_quote = Some(ch),
            '{' => balance += 1,
            '}' => balance -= 1,
            _ => {}
        }
    }
    balance
}

fn leading_whitespace(line: &str) -> String {
    line.chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::EditorSession;

    fn apply_completion(
        text: &str,
        lang: LanguageId,
        pos: EditorPosition,
        indent: IndentStyle,
    ) -> (String, EditorPosition) {
        let edit = complete_current_statement(text, lang, pos, indent);
        let mut session = EditorSession::from_text(text);
        session.set_language(lang);
        session.set_indent_style(indent);
        session.apply_batch_edits(&edit.edits, Some(0));
        session.set_caret(edit.next_caret);
        (session.text(), session.carets()[0].head)
    }

    #[test]
    fn closes_unclosed_call_and_appends_semicolon() {
        let (out, caret) = apply_completion(
            "foo(a, b",
            LanguageId::TypeScript,
            EditorPosition::new(1, 9),
            IndentStyle {
                use_tabs: false,
                size: 2,
            },
        );
        assert_eq!(out, "foo(a, b);");
        assert_eq!(caret, EditorPosition::new(1, 11));
    }

    #[test]
    fn expands_ts_if_and_function_headers_with_indented_caret() {
        let (out, caret) = apply_completion(
            "  if (ready",
            LanguageId::TypeScript,
            EditorPosition::new(1, 12),
            IndentStyle {
                use_tabs: false,
                size: 2,
            },
        );
        assert_eq!(out, "  if (ready) {\n    \n  }");
        assert_eq!(caret, EditorPosition::new(2, 5));

        let (fn_out, fn_caret) = apply_completion(
            "function foo(a",
            LanguageId::TypeScript,
            EditorPosition::new(1, 15),
            IndentStyle {
                use_tabs: false,
                size: 2,
            },
        );
        assert_eq!(fn_out, "function foo(a) {\n  \n}");
        assert_eq!(fn_caret, EditorPosition::new(2, 3));
    }

    #[test]
    fn completes_rust_fn_match_and_let_statements() {
        let rust_indent = IndentStyle {
            use_tabs: false,
            size: 4,
        };
        let (fn_out, fn_caret) = apply_completion(
            "fn run(x: i32",
            LanguageId::Rust,
            EditorPosition::new(1, 14),
            rust_indent,
        );
        assert_eq!(fn_out, "fn run(x: i32) {\n    \n}");
        assert_eq!(fn_caret, EditorPosition::new(2, 5));

        let (match_out, match_caret) = apply_completion(
            "    match status",
            LanguageId::Rust,
            EditorPosition::new(1, 17),
            rust_indent,
        );
        assert_eq!(match_out, "    match status {\n        \n    }");
        assert_eq!(match_caret, EditorPosition::new(2, 9));

        let (let_out, let_caret) = apply_completion(
            "    let name = format!(\"hello",
            LanguageId::Rust,
            EditorPosition::new(1, 30),
            rust_indent,
        );
        assert_eq!(let_out, "    let name = format!(\"hello\");");
        assert_eq!(let_caret, EditorPosition::new(1, 33));
    }

    #[test]
    fn preserves_already_complete_statement_and_starts_indented_line() {
        let (out, caret) = apply_completion(
            "  const total = compute(1, 2);",
            LanguageId::TypeScript,
            EditorPosition::new(1, 31),
            IndentStyle {
                use_tabs: false,
                size: 2,
            },
        );
        assert_eq!(out, "  const total = compute(1, 2);\n  ");
        assert_eq!(caret, EditorPosition::new(2, 3));
    }
}
