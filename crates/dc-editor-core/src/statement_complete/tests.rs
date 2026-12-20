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

#[test]
fn completes_python_blocks_and_calls_with_pep8_indentation() {
    let py_indent = IndentStyle {
        use_tabs: false,
        size: 4,
    };
    let (def_out, def_caret) = apply_completion(
        "def fetch(url: str",
        LanguageId::Python,
        EditorPosition::new(1, 19),
        py_indent,
    );
    assert_eq!(def_out, "def fetch(url: str):\n    ");
    assert_eq!(def_caret, EditorPosition::new(2, 5));

    let (if_out, if_caret) = apply_completion(
        "    if user.is_active",
        LanguageId::Python,
        EditorPosition::new(1, 22),
        py_indent,
    );
    assert_eq!(if_out, "    if user.is_active:\n        ");
    assert_eq!(if_caret, EditorPosition::new(2, 9));

    let (call_out, call_caret) = apply_completion(
        "    print(\"hello",
        LanguageId::Python,
        EditorPosition::new(1, 17),
        py_indent,
    );
    assert_eq!(call_out, "    print(\"hello\")");
    assert_eq!(call_caret, EditorPosition::new(1, 19));
}

#[test]
fn completes_java_blocks_methods_and_semicolons() {
    let java_indent = IndentStyle {
        use_tabs: false,
        size: 4,
    };
    let (if_out, if_caret) = apply_completion(
        "        if (ready",
        LanguageId::Java,
        EditorPosition::new(1, 18),
        java_indent,
    );
    assert_eq!(if_out, "        if (ready) {\n            \n        }");
    assert_eq!(if_caret, EditorPosition::new(2, 13));

    let (method_out, method_caret) = apply_completion(
        "    public void run(int count",
        LanguageId::Java,
        EditorPosition::new(1, 30),
        java_indent,
    );
    assert_eq!(
        method_out,
        "    public void run(int count) {\n        \n    }"
    );
    assert_eq!(method_caret, EditorPosition::new(2, 9));

    let (call_out, call_caret) = apply_completion(
        "        System.out.println(\"ok",
        LanguageId::Java,
        EditorPosition::new(1, 31),
        java_indent,
    );
    assert_eq!(call_out, "        System.out.println(\"ok\");");
    assert_eq!(call_caret, EditorPosition::new(1, 34));
}
