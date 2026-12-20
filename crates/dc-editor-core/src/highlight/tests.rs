
use super::*;

#[test]
fn highlights_typescript_and_rust_tokens_mapped_to_syn_vars() {
    let (ts_spans, _) = tokenize_line(
        LanguageId::TypeScript,
        "export const count: number = compute(42); // ok",
        LexState::Normal,
    );
    assert!(ts_spans.iter().any(|s| s.token_kind == TokenKind::Keyword));
    assert!(ts_spans.iter().any(|s| s.token_kind == TokenKind::Type));
    assert!(ts_spans.iter().any(|s| s.token_kind == TokenKind::Function));
    assert!(ts_spans.iter().any(|s| s.token_kind == TokenKind::Number));
    assert!(ts_spans.iter().any(|s| s.token_kind == TokenKind::Comment));
    assert_eq!(TokenKind::Keyword.css_var(), "--syn-keyword");
    assert_eq!(TokenKind::Comment.css_class(), "syn-comment");

    let (rs_spans, _) = tokenize_line(
        LanguageId::Rust,
        "pub fn greet<'a>(name: &'a str) -> String { \"hi\".into() }",
        LexState::Normal,
    );
    assert!(rs_spans.iter().any(|s| s.token_kind == TokenKind::Keyword));
    assert!(rs_spans.iter().any(|s| s.token_kind == TokenKind::String));
}

#[test]
fn tracks_multiline_block_comments_across_checkpoints() {
    let mut lines = Vec::new();
    lines.push("/* start comment".to_owned());
    for idx in 0..70 {
        lines.push(format!("inside comment line {idx}"));
    }
    lines.push("end comment */".to_owned());
    lines.push("const x = 1;".to_owned());
    let doc = Document::from_text(&lines.join("\n"));

    let mut hl = Highlighter::new(LanguageId::TypeScript);
    hl.build_checkpoints(&doc, 72);

    let mid_state = hl.state_at_line(&doc, 65);
    assert_eq!(mid_state, LexState::BlockComment);

    let end_state = hl.state_at_line(&doc, 72);
    assert_eq!(end_state, LexState::Normal);
}

#[test]
fn supports_all_twelve_languages() {
    let samples = [
        (LanguageId::JavaScript, "const s = `hi`;"),
        (LanguageId::TypeScript, "interface Foo { bar: string }"),
        (LanguageId::Rust, "let x: usize = 10;"),
        (LanguageId::Sql, "SELECT COUNT(*) FROM users WHERE id = 1;"),
        (LanguageId::Json, "{\"name\": \"dev\", \"active\": true}"),
        (LanguageId::Xml, "<root id=\"1\">text</root>"),
        (LanguageId::Html, "<div class=\"card\">hello</div>"),
        (LanguageId::Css, ".btn { color: #2563eb; }"),
        (LanguageId::Markdown, "# Heading"),
        (LanguageId::Dockerfile, "FROM rust:1.88"),
        (LanguageId::Toml, "version = \"0.1.0\""),
        (LanguageId::Yaml, "enabled: true"),
        (
            LanguageId::Http,
            "GET https://api.example.com/{{version}}/users HTTP/1.1",
        ),
        (LanguageId::Svelte, "{#if active}<Counter count={n} />{/if}"),
    ];
    for (lang, line) in samples {
        let (spans, _) = tokenize_line(lang, line, LexState::Normal);
        assert!(!spans.is_empty(), "expected spans for {lang:?}");
    }
}

#[test]
fn highlights_http_methods_urls_vars_headers_separators_and_comments() {
    assert_eq!(LanguageId::from_extension("http"), LanguageId::Http);
    assert_eq!(LanguageId::from_extension(".rest"), LanguageId::Http);
    assert_eq!(
        LanguageId::from_path(Path::new("requests/api.http")),
        LanguageId::Http
    );

    let (req_spans, _) = tokenize_line(
        LanguageId::Http,
        "POST https://{{host}}/v1/orders HTTP/1.1",
        LexState::Normal,
    );
    assert!(
        req_spans
            .iter()
            .any(|s| s.token_kind == TokenKind::Keyword && s.start_col == 0 && s.end_col == 4)
    );
    assert!(req_spans.iter().any(|s| s.token_kind == TokenKind::String));
    assert!(req_spans.iter().any(|s| s.token_kind == TokenKind::Type));
    assert!(req_spans.iter().any(|s| s.token_kind == TokenKind::Number));

    let (gql_spans, _) = tokenize_line(
        LanguageId::Http,
        "GRAPHQL https://api.example.com/graphql",
        LexState::Normal,
    );
    assert!(
        gql_spans
            .iter()
            .any(|s| s.token_kind == TokenKind::Keyword && s.end_col == 7)
    );

    let (sep_spans, _) = tokenize_line(LanguageId::Http, "### Create user", LexState::Normal);
    assert!(
        sep_spans
            .iter()
            .any(|s| s.token_kind == TokenKind::Operator && s.end_col == 3)
    );
    assert!(sep_spans.iter().any(|s| s.token_kind == TokenKind::Comment));

    let (hdr_spans, _) = tokenize_line(
        LanguageId::Http,
        "Authorization: Bearer {{token}}",
        LexState::Normal,
    );
    assert!(
        hdr_spans
            .iter()
            .any(|s| s.token_kind == TokenKind::Property && s.end_col == 13)
    );
    assert!(
        hdr_spans
            .iter()
            .any(|s| s.token_kind == TokenKind::Operator)
    );
    assert!(hdr_spans.iter().any(|s| s.token_kind == TokenKind::String));
    assert!(hdr_spans.iter().any(|s| s.token_kind == TokenKind::Type));

    let (cmt_spans, _) = tokenize_line(LanguageId::Http, "# @name login", LexState::Normal);
    assert_eq!(cmt_spans.len(), 1);
    assert_eq!(cmt_spans[0].token_kind, TokenKind::Comment);

    let (var_spans, _) = tokenize_line(
        LanguageId::Http,
        "@baseUrl = http://localhost:3000",
        LexState::Normal,
    );
    assert!(
        var_spans
            .iter()
            .any(|s| s.token_kind == TokenKind::Property)
    );
    assert!(var_spans.iter().any(|s| s.token_kind == TokenKind::String));

    let (slash_cmt, _) = tokenize_line(LanguageId::Http, "// request note", LexState::Normal);
    assert_eq!(slash_cmt.len(), 1);
    assert_eq!(slash_cmt[0].token_kind, TokenKind::Comment);

    for method in ["GET", "PUT", "PATCH", "DELETE"] {
        let line = format!("{method} https://api.example.com/items/1");
        let (m_spans, _) = tokenize_line(LanguageId::Http, &line, LexState::Normal);
        assert_eq!(m_spans[0].token_kind, TokenKind::Keyword);
        assert_eq!(m_spans[0].end_col, method.len());
    }

    let (body_spans, _) = tokenize_line(
        LanguageId::Http,
        "  \"userId\": \"{{uid}}\", \"limit\": 25",
        LexState::Normal,
    );
    assert!(
        body_spans
            .iter()
            .any(|s| s.token_kind == TokenKind::Property)
    );
    assert!(body_spans.iter().any(|s| s.token_kind == TokenKind::Type));
    assert!(body_spans.iter().any(|s| s.token_kind == TokenKind::Number));
}

#[test]
fn highlights_html_tags_doctype_attributes_and_values() {
    let doctype = "<!doctype html>";
    let (doc_spans, _) = tokenize_line(LanguageId::Html, doctype, LexState::Normal);
    assert!(doc_spans.iter().all(|s| s.token_kind == TokenKind::Keyword));
    let doc_tokens: Vec<&str> = doc_spans
        .iter()
        .map(|s| &doctype[s.start_col..s.end_col])
        .collect();
    assert_eq!(doc_tokens, vec!["<!doctype", "html>"]);

    let line = "<body class=\"main\"><div>Hi</div></body>";
    let (spans, _) = tokenize_line(LanguageId::Html, line, LexState::Normal);
    let keywords: Vec<&str> = spans
        .iter()
        .filter(|s| s.token_kind == TokenKind::Keyword)
        .map(|s| &line[s.start_col..s.end_col])
        .collect();
    assert_eq!(keywords, vec!["<body", "><div>", "</div></body>"]);
    assert!(
        spans.iter().any(
            |s| s.token_kind == TokenKind::Property && &line[s.start_col..s.end_col] == "class"
        )
    );
    assert!(
        spans
            .iter()
            .any(|s| s.token_kind == TokenKind::String
                && &line[s.start_col..s.end_col] == "\"main\"")
    );
}

#[test]
fn detects_python_extensions_and_shebangs_and_highlights_triple_quotes() {
    assert_eq!(
        LanguageId::from_path(Path::new("app.py")),
        LanguageId::Python
    );
    assert_eq!(
        LanguageId::from_path(Path::new("types.pyi")),
        LanguageId::Python
    );
    assert_eq!(
        LanguageId::from_path(Path::new("tray.pyw")),
        LanguageId::Python
    );
    assert_eq!(
        LanguageId::from_shebang("#!/usr/bin/env python3"),
        Some(LanguageId::Python)
    );
    assert_eq!(
        LanguageId::from_shebang("#!/usr/bin/python -u"),
        Some(LanguageId::Python)
    );
    assert_eq!(
        LanguageId::from_path_and_content(
            Some(Path::new("scripts/deploy")),
            Some("#!/usr/bin/env python3")
        ),
        LanguageId::Python
    );

    // Multi-line triple-quoted docstring state transitions
    let (s1, st1) = tokenize_line(
        LanguageId::Python,
        "    \"\"\"Start docstring",
        LexState::Normal,
    );
    assert_eq!(st1, LexState::PythonTripleDouble);
    assert!(s1.iter().any(|s| s.token_kind == TokenKind::String));

    let (s2, st2) = tokenize_line(LanguageId::Python, "    middle line", st1);
    assert_eq!(st2, LexState::PythonTripleDouble);
    assert!(s2.iter().any(|s| s.token_kind == TokenKind::String));

    let (s3, st3) = tokenize_line(LanguageId::Python, "    end\"\"\"  # done", st2);
    assert_eq!(st3, LexState::Normal);
    assert!(s3.iter().any(|s| s.token_kind == TokenKind::String));
    assert!(s3.iter().any(|s| s.token_kind == TokenKind::Comment));

    // Single triple quotes + decorator + f-string
    let (dec_spans, _) = tokenize_line(LanguageId::Python, "@dataclass", LexState::Normal);
    assert!(dec_spans.iter().any(|s| s.token_kind == TokenKind::Keyword));

    let (sq1, sq_st1) = tokenize_line(LanguageId::Python, "msg = f'''hello", LexState::Normal);
    assert_eq!(sq_st1, LexState::PythonTripleSingle);
    assert!(sq1.iter().any(|s| s.token_kind == TokenKind::String));
    let (_, sq_st2) = tokenize_line(LanguageId::Python, "world'''", sq_st1);
    assert_eq!(sq_st2, LexState::Normal);
}
