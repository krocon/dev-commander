use super::*;

#[test]
fn expands_all_js_ts_postfix_templates() {
    let cases = [
        ("  user.name.log", 2, "console.log(user.name)"),
        ("  isReady.if", 2, "if (isReady) {\n    \n  }"),
        ("  isReady.else", 2, "if (!isReady) {\n    \n  }"),
        ("  flag.not", 2, "!flag"),
        ("  !flag.not", 2, "flag"),
        ("  items.for", 2, "for (const item of items) {\n    \n  }"),
        (
            "  items.fori",
            2,
            "for (let i = 0; i < items.length; i++) {\n    \n  }",
        ),
        ("  const r = fetch(url).await", 12, "await fetch(url)"),
        ("  total.return", 2, "return total;"),
        ("  compute(1, 2).const", 2, "const name = compute(1, 2);"),
        ("  items[0].let", 2, "let name = items[0];"),
        (
            "  risky().try",
            2,
            "try {\n    risky()\n  } catch (err) {\n    \n  }",
        ),
        ("  value.typeof", 2, "typeof value"),
        ("  a.par", 2, "(a)"),
    ];

    for (prefix, expected_col, expected_rep) in cases {
        let exp = expand_postfix(prefix, LanguageId::TypeScript)
            .unwrap_or_else(|| panic!("expected expansion for {prefix}"));
        assert_eq!(exp.replace_start_col, expected_col, "col for {prefix}");
        assert_eq!(exp.replacement, expected_rep, "rep for {prefix}");
        assert!(exp.caret_offset <= exp.replacement.chars().count());
        assert!(!exp.description.is_empty());
    }
}

#[test]
fn expands_all_rust_postfix_templates() {
    let cases = [
        ("    value.dbg", 4, "dbg!(value)"),
        ("    value.println", 4, "println!(\"{:?}\", value);"),
        ("    ready.if", 4, "if ready {\n        \n    }"),
        (
            "    std::env::var(\"A\").let",
            4,
            "let name = std::env::var(\"A\");",
        ),
        ("    vec.letm", 4, "let mut name = vec;"),
        (
            "    res.match",
            4,
            "match res {\n        _ => todo!(),\n    }",
        ),
        ("    val.some", 4, "Some(val)"),
        ("    val.ok", 4, "Ok(val)"),
        ("    err.err", 4, "Err(err)"),
        ("    item.ref", 4, "&item"),
        ("    node.box", 4, "Box::new(node)"),
        ("    fut.await", 4, "fut.await"),
    ];

    for (prefix, expected_col, expected_rep) in cases {
        let exp = expand_postfix(prefix, LanguageId::Rust)
            .unwrap_or_else(|| panic!("expected expansion for {prefix}"));
        assert_eq!(exp.replace_start_col, expected_col, "col for {prefix}");
        assert_eq!(exp.replacement, expected_rep, "rep for {prefix}");
        assert!(exp.caret_offset <= exp.replacement.chars().count());
    }

    // Unknown triggers or unsupported languages return None
    assert!(expand_postfix("foo.unknown", LanguageId::Rust).is_none());
    assert!(expand_postfix("foo.log", LanguageId::PlainText).is_none());
}

#[test]
fn detects_angular_component_tagged_templates_and_comment_language_injections() {
    let ts_src = r#"@Component({
  selector: 'app-demo',
  template: `
    <div class="card">Hello</div>
  `,
  styles: `
    .card { color: #2563eb; }
  `,
})
export class DemoComponent {
  q = sql`SELECT * FROM users WHERE id = 1`;
  view = html`<section>ok</section>`;
  style = css`.pill { padding: 4px; }`;
  raw = /* language=SQL */ "DELETE FROM sessions";
}"#;

    let spans = detect_injected_languages(ts_src, LanguageId::TypeScript);
    assert_eq!(spans.len(), 6);

    // Angular template (Html)
    assert_eq!(spans[0].language, LanguageId::Html);
    assert_eq!(spans[0].start_line, 3);
    assert_eq!(spans[0].end_line, 5);

    // Angular styles (Css)
    assert_eq!(spans[1].language, LanguageId::Css);
    assert_eq!(spans[1].start_line, 6);
    assert_eq!(spans[1].end_line, 8);

    // Tagged templates: sql, html, css
    assert_eq!(spans[2].language, LanguageId::Sql);
    assert_eq!(spans[2].start_line, 11);
    assert_eq!(spans[3].language, LanguageId::Html);
    assert_eq!(spans[3].start_line, 12);
    assert_eq!(spans[4].language, LanguageId::Css);
    assert_eq!(spans[4].start_line, 13);

    // Explicit `/* language=SQL */` comment injection
    assert_eq!(spans[5].language, LanguageId::Sql);
    assert_eq!(spans[5].start_line, 14);
    assert_eq!(spans[5].end_line, 14);
}

#[test]
fn detects_angular_styles_array_and_rust_raw_string_injection() {
    let angular_arr = "@Component({\n  styles: [`.a { color: red; }`, `.b { color: blue; }`],\n})";
    let arr_spans = detect_injected_languages(angular_arr, LanguageId::TypeScript);
    assert_eq!(arr_spans.len(), 2);
    assert!(arr_spans.iter().all(|s| s.language == LanguageId::Css));

    let rust_src = "/* language=SQL */\nconst QUERY: &str = r#\"SELECT id FROM items\"#;";
    let rust_spans = detect_injected_languages(rust_src, LanguageId::Rust);
    assert_eq!(rust_spans.len(), 1);
    assert_eq!(rust_spans[0].language, LanguageId::Sql);
    assert_eq!(rust_spans[0].start_line, 2);
}

#[test]
fn ast_postfix_handles_chains_call_args_generics_and_emits_snippet_tabstops() {
    let ts_line = "  const x = a.b(1, 2).c.log";
    let ts_exp = expand_postfix_with_ast(
        ts_line,
        1,
        ts_line.chars().count() + 1,
        LanguageId::TypeScript,
    )
    .expect("TS AST postfix");
    assert_eq!(ts_exp.replace_start_col, 12);
    assert_eq!(ts_exp.replacement, "console.log(a.b(1, 2).c)");
    assert_eq!(ts_exp.snippet_body, "console.log(a.b(1, 2).c)$0");

    let ts_const = "  items.filter((x) => x > 0).const";
    let ts_const_exp = expand_postfix_with_ast(
        ts_const,
        1,
        ts_const.chars().count() + 1,
        LanguageId::TypeScript,
    )
    .expect("TS const postfix");
    assert_eq!(ts_const_exp.replace_start_col, 2);
    assert_eq!(
        ts_const_exp.snippet_body,
        "const ${1:value} = items.filter((x) => x > 0);$0"
    );

    let rust_line = "    vec::<i32>().len().dbg";
    let rust_exp = expand_postfix_with_ast(
        rust_line,
        1,
        rust_line.chars().count() + 1,
        LanguageId::Rust,
    )
    .expect("Rust turbofish AST postfix");
    assert_eq!(rust_exp.replace_start_col, 4);
    assert_eq!(rust_exp.replacement, "dbg!(vec::<i32>().len())");
    assert_eq!(rust_exp.snippet_body, "dbg!(vec::<i32>().len())$0");
}

#[test]
fn expands_all_14_python_postfix_templates_and_ast_chains() {
    let cases = [
        (
            "    user.name.print",
            4,
            "print(user.name)",
            "print(user.name)$0",
        ),
        (
            "    is_ready.if",
            4,
            "if is_ready:\n        ",
            "if is_ready:\n    $0",
        ),
        ("    flag.not", 4, "not flag", "not flag$0"),
        (
            "    items.for",
            4,
            "for item in items:\n        ",
            "for ${1:item} in items:\n    $0",
        ),
        (
            "    items.fori",
            4,
            "for i, item in enumerate(items):\n        ",
            "for ${1:i}, ${2:item} in enumerate(items):\n    $0",
        ),
        ("    items.len", 4, "len(items)", "len(items)$0"),
        (
            "    user.none",
            4,
            "if user is None:\n        ",
            "if user is None:\n    $0",
        ),
        (
            "    user.notnull",
            4,
            "if user is not None:\n        ",
            "if user is not None:\n    $0",
        ),
        ("    result.return", 4, "return result", "return result$0"),
        (
            "    compute().var",
            4,
            "value = compute()",
            "${1:value} = compute()$0",
        ),
        ("    fetch().await", 4, "await fetch()", "await fetch()$0"),
        (
            "    parse().try",
            4,
            "try:\n        parse()\n    except Exception as err:\n        ",
            "try:\n    parse()\nexcept ${1:Exception} as ${2:err}:\n    $0",
        ),
        (
            "    open(p).with",
            4,
            "with open(p) as ctx:\n        ",
            "with open(p) as ${1:ctx}:\n    $0",
        ),
        ("    gen.list", 4, "list(gen)", "list(gen)$0"),
    ];

    for (line, expected_col, expected_out, expected_snippet) in cases {
        let exp = expand_postfix(line, LanguageId::Python)
            .unwrap_or_else(|| panic!("expected Python postfix expansion for {line}"));
        assert_eq!(exp.replace_start_col, expected_col, "col for {line}");
        assert_eq!(exp.replacement, expected_out, "out for {line}");
        assert_eq!(exp.snippet_body, expected_snippet, "snippet for {line}");
    }

    // AST-backed extraction on chained Python call
    let chained = "    result = client.fetch(1, 2).items.print";
    let ast_exp =
        expand_postfix_with_ast(chained, 1, chained.chars().count() + 1, LanguageId::Python)
            .expect("Python AST postfix");
    assert_eq!(ast_exp.replace_start_col, 13);
    assert_eq!(ast_exp.replacement, "print(client.fetch(1, 2).items)");
    assert_eq!(ast_exp.snippet_body, "print(client.fetch(1, 2).items)$0");
}

#[test]
fn expands_all_java_postfix_templates_with_snippets_and_ast() {
    let triggers = [
        ("user.sout", "System.out.println(user);", "$0"),
        (
            "user.soutv",
            "System.out.println(\"user = \" + user);",
            "$0",
        ),
        ("user.souf", "System.out.printf(\"%s%n\", user);", "${1:%s}"),
        ("err.serr", "System.err.println(err);", "$0"),
        ("compute().var", "var value = compute();", "${1:value}"),
        ("name.field", "this.field = name;", "${1:field}"),
        ("isValid.if", "if (isValid) {", "$0"),
        ("isValid.else", "if (!isValid) {", "$0"),
        ("isValid.not", "!isValid", "$0"),
        ("user.null", "if (user == null) {", "$0"),
        ("user.nn", "if (user != null) {", "$0"),
        ("users.for", "for (var item : users) {", "${1:var}"),
        (
            "users.fori",
            "for (int i = 0; i < users.size(); i++) {",
            "${1:i}",
        ),
        (
            "users.forr",
            "for (int i = users.size() - 1; i >= 0; i--) {",
            "${1:i}",
        ),
        ("result.return", "return result;", "$0"),
        ("load().try", "try {", "${1:Exception}"),
        ("maybe.opt", "Optional.ofNullable(maybe)", "$0"),
        ("obj.cast", "((Type) obj)", "${1:Type}"),
        ("obj.inst", "if (obj instanceof Type value) {", "${1:Type}"),
        ("lock.synchronized", "synchronized (lock) {", "$0"),
        ("state.switch", "switch (state) {", "${1:value}"),
        (
            "item.toString().lambda",
            "() -> item.toString()",
            "${1:item}",
        ),
    ];

    for (input, expected_prefix, expected_snippet_marker) in triggers {
        let line = format!("        {input}");
        let exp = expand_postfix(&line, LanguageId::Java)
            .unwrap_or_else(|| panic!("expected Java postfix expansion for {input}"));
        assert!(
            exp.replacement.starts_with(expected_prefix),
            "for {input}: got '{}', expected prefix '{expected_prefix}'",
            exp.replacement
        );
        assert!(
            exp.snippet_body.contains(expected_snippet_marker),
            "for {input}: snippet '{}' missing '{expected_snippet_marker}'",
            exp.snippet_body
        );
    }

    // Verify Tree-sitter AST postfix on chained Java call expression
    let java_chain = "        users.stream().toList().for";
    let ast_exp = expand_postfix_with_ast(
        java_chain,
        1,
        java_chain.chars().count() + 1,
        LanguageId::Java,
    )
    .expect("Java AST postfix");
    assert_eq!(ast_exp.replace_start_col, 8);
    assert!(ast_exp.snippet_body.contains("users.stream().toList()"));
    assert!(ast_exp.snippet_body.contains("${1:var} ${2:item}"));
}
