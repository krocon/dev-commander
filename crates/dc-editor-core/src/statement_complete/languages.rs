use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn complete_ts_js_statement(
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
pub(super) fn complete_rust_statement(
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
pub(super) fn complete_css_statement(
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

pub(super) fn complete_json_statement(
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

pub(super) fn complete_generic_statement(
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

pub(super) fn is_python_block_header(trimmed: &str) -> bool {
    let stripped = trimmed
        .strip_prefix("async ")
        .unwrap_or(trimmed)
        .trim_start();
    if stripped == "else" || stripped == "try" || stripped == "finally" || stripped == "except" {
        return true;
    }
    const PREFIXES: &[&str] = &[
        "def ", "class ", "if ", "if(", "elif ", "elif(", "for ", "while ", "while(", "except ",
        "with ", "match ", "case ",
    ];
    PREFIXES.iter().any(|p| stripped.starts_with(p))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn complete_python_statement(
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

    // Block headers (`def`, `class`, `if`, `elif`, `else`, `for`, `while`, `try`, `except`, `with`, `match`, `case`)
    if code_trimmed.ends_with(':') && closing_suffix.is_empty() {
        let end_pos = EditorPosition::new(line_1based, line_char_len + 1);
        return StatementCompletionEdit {
            edits: vec![BatchTextEdit {
                start: end_pos,
                end: end_pos,
                new_text: format!("\n{inner_indent}"),
                utf16_columns: false,
            }],
            next_caret: EditorPosition::new(line_1based + 1, inner_indent_cols + 1),
            description: "Open Python block body".to_owned(),
            changed: true,
        };
    }

    if is_python_block_header(code_trimmed) {
        let mut suffix = closing_suffix.to_owned();
        if !code_trimmed.ends_with(':') {
            suffix.push(':');
        }
        suffix.push_str(&format!("\n{inner_indent}"));
        return StatementCompletionEdit {
            edits: vec![BatchTextEdit {
                start: insert_at,
                end: insert_at,
                new_text: suffix,
                utf16_columns: false,
            }],
            next_caret: EditorPosition::new(line_1based + 1, inner_indent_cols + 1),
            description: "Complete Python block statement".to_owned(),
            changed: true,
        };
    }

    if !closing_suffix.is_empty() {
        let next_col = code_end_col + closing_suffix.chars().count();
        return StatementCompletionEdit {
            edits: vec![BatchTextEdit {
                start: insert_at,
                end: insert_at,
                new_text: closing_suffix.to_owned(),
                utf16_columns: false,
            }],
            next_caret: EditorPosition::new(line_1based, next_col),
            description: "Close Python delimiters".to_owned(),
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
        description: "Start next Python statement".to_owned(),
        changed: true,
    }
}

pub(super) fn is_java_block_header(trimmed: &str) -> bool {
    if trimmed.ends_with('}') || trimmed.ends_with(';') {
        return false;
    }
    let mut rest = trimmed;
    loop {
        let mut matched = false;
        for kw in [
            "public ",
            "private ",
            "protected ",
            "static ",
            "final ",
            "abstract ",
            "sealed ",
            "non-sealed ",
            "synchronized ",
            "default ",
        ] {
            if let Some(after) = rest.strip_prefix(kw) {
                rest = after.trim_start();
                matched = true;
                break;
            }
        }
        if !matched {
            break;
        }
    }
    if matches!(rest, "else" | "try" | "finally") {
        return true;
    }
    const PREFIXES: &[&str] = &[
        "if ",
        "if(",
        "else if ",
        "else if(",
        "for ",
        "for(",
        "while ",
        "while(",
        "switch ",
        "switch(",
        "catch ",
        "catch(",
        "synchronized ",
        "synchronized(",
        "class ",
        "interface ",
        "enum ",
        "record ",
        "@interface ",
    ];
    if PREFIXES.iter().any(|p| rest.starts_with(p)) {
        return true;
    }
    // Method / constructor declaration heuristic: `<ReturnType> <name>(` with no `=` before `(`
    if let Some(paren_idx) = rest.find('(') {
        let before_paren = rest[..paren_idx].trim();
        if !before_paren.contains('=')
            && !before_paren.contains('.')
            && before_paren.split_whitespace().count() >= 2
        {
            return true;
        }
    }
    false
}

#[allow(clippy::too_many_arguments)]
pub(super) fn complete_java_statement(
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

    if is_java_block_header(code_trimmed) {
        let suffix = format!("{closing_suffix} {{\n{inner_indent}\n{base_indent}}}");
        return StatementCompletionEdit {
            edits: vec![BatchTextEdit {
                start: insert_at,
                end: insert_at,
                new_text: suffix,
                utf16_columns: false,
            }],
            next_caret: EditorPosition::new(line_1based + 1, inner_indent_cols + 1),
            description: "Complete Java block statement".to_owned(),
            changed: true,
        };
    }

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
            description: "Start next Java statement".to_owned(),
            changed: true,
        };
    }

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
        description: "Complete Java statement".to_owned(),
        changed: true,
    }
}
