use super::*;

#[test]
fn parses_typescript_outline_and_hierarchy() {
    let src = r#"export interface User {
  id: string;
}

export class UserService {
  constructor(private readonly baseUrl: string) {
    this.baseUrl = baseUrl;
  }

  async fetchUser(id: string): Promise<User> {
    return { id };
  }
}

export const helper = (x: number) => {
  return x * 2;
};"#;

    let symbols = extract_structure_outline(src, LanguageId::TypeScript);
    assert_eq!(symbols.len(), 3);
    assert_eq!(symbols[0].kind, SymbolKind::Interface);
    assert_eq!(symbols[0].name, "User");
    assert_eq!(symbols[1].kind, SymbolKind::Class);
    assert_eq!(symbols[1].name, "UserService");
    assert_eq!(symbols[1].children.len(), 2);
    assert_eq!(symbols[1].children[0].kind, SymbolKind::Method);
    assert_eq!(symbols[1].children[0].name, "constructor");
    assert_eq!(symbols[1].children[1].kind, SymbolKind::Method);
    assert_eq!(symbols[1].children[1].name, "fetchUser");
    assert_eq!(symbols[2].kind, SymbolKind::Function);
    assert_eq!(symbols[2].name, "helper");
}

#[test]
fn parses_javascript_outline() {
    let src = r#"function bootstrap() {
  return true;
}

class Counter {
  increment(step) {
    return step + 1;
  }
}"#;
    let symbols = extract_structure_outline(src, LanguageId::JavaScript);
    assert_eq!(symbols.len(), 2);
    assert_eq!(symbols[0].name, "bootstrap");
    assert_eq!(symbols[0].kind, SymbolKind::Function);
    assert_eq!(symbols[1].name, "Counter");
    assert_eq!(symbols[1].children.len(), 1);
    assert_eq!(symbols[1].children[0].name, "increment");
}

#[test]
fn parses_rust_outline_and_impl_methods() {
    let src = r#"pub struct Engine {
    version: u32,
}

pub enum Mode {
    Fast,
    Safe,
}

pub trait Runner {
    fn run(&self);
}

impl Engine {
    pub fn new() -> Self {
        Self { version: 1 }
    }

    pub async fn start(&mut self) {
        self.version += 1;
    }
}"#;
    let symbols = extract_structure_outline(src, LanguageId::Rust);
    assert_eq!(symbols.len(), 4);
    assert_eq!(symbols[0].kind, SymbolKind::Struct);
    assert_eq!(symbols[0].name, "Engine");
    assert_eq!(symbols[1].kind, SymbolKind::Enum);
    assert_eq!(symbols[1].name, "Mode");
    assert_eq!(symbols[2].kind, SymbolKind::Trait);
    assert_eq!(symbols[2].name, "Runner");
    assert_eq!(symbols[3].kind, SymbolKind::Impl);
    assert_eq!(symbols[3].name, "Engine");
    assert_eq!(symbols[3].children.len(), 2);
    assert_eq!(symbols[3].children[0].kind, SymbolKind::Method);
    assert_eq!(symbols[3].children[0].name, "new");
    assert_eq!(symbols[3].children[1].name, "start");
}

#[test]
fn parses_sql_statements() {
    let src = r#"CREATE TABLE users (
  id INTEGER PRIMARY KEY,
  email TEXT NOT NULL
);

SELECT id, email
FROM users
WHERE id > 10;

UPDATE users SET email = 'a@b.com' WHERE id = 1;"#;

    let symbols = extract_structure_outline(src, LanguageId::Sql);
    assert_eq!(symbols.len(), 3);
    assert_eq!(symbols[0].kind, SymbolKind::Table);
    assert_eq!(symbols[0].name, "users");
    assert_eq!(symbols[0].start_line, 1);
    assert_eq!(symbols[0].end_line, 4);
    assert_eq!(symbols[1].kind, SymbolKind::Query);
    assert_eq!(symbols[1].name, "SELECT FROM users");
    assert_eq!(symbols[2].name, "UPDATE users");
}

#[test]
fn parses_json_nested_keys() {
    let src = r#"{
  "name": "dev-commander",
  "scripts": {
    "build": "pnpm -r build",
    "test": "vitest run"
  },
  "private": true
}"#;
    let symbols = extract_structure_outline(src, LanguageId::Json);
    assert_eq!(symbols.len(), 3);
    assert_eq!(symbols[0].kind, SymbolKind::Key);
    assert_eq!(symbols[0].name, "name");
    assert_eq!(symbols[1].name, "scripts");
    assert_eq!(symbols[1].children.len(), 2);
    assert_eq!(symbols[1].children[0].name, "build");
    assert_eq!(symbols[1].children[1].name, "test");
    assert_eq!(symbols[2].name, "private");
}

#[test]
fn parses_html_and_tag_tree_depth_up_to_six() {
    let src = r#"<html>
  <body id="root" class="dark">
    <main>
      <section>
        <article>
          <div>
            <span>Hello</span>
          </div>
        </article>
      </section>
    </main>
  </body>
</html>"#;
    let symbols = extract_structure_outline(src, LanguageId::Html);
    assert_eq!(symbols.len(), 1);
    assert_eq!(symbols[0].name, "html");
    assert_eq!(symbols[0].children[0].name, "body");
    assert_eq!(
        symbols[0].children[0].signature.as_deref(),
        Some("#root.dark")
    );

    let spans = extract_tag_tree_spans(src, LanguageId::Html, 6);
    assert_eq!(spans.len(), 7);
    assert_eq!(spans[0].depth, 1);
    assert_eq!(spans[5].depth, 6);
    assert_eq!(spans[6].depth, 6); // clamped to 6
}

#[test]
fn parses_xml_hierarchy() {
    let src = r#"<?xml version="1.0" encoding="UTF-8"?>
<project>
  <dependencies>
    <dependency id="core"/>
  </dependencies>
</project>"#;
    let symbols = extract_structure_outline(src, LanguageId::Xml);
    assert_eq!(symbols.len(), 1);
    assert_eq!(symbols[0].kind, SymbolKind::Tag);
    assert_eq!(symbols[0].name, "project");
    assert_eq!(symbols[0].children[0].name, "dependencies");
    assert_eq!(symbols[0].children[0].children[0].name, "dependency");
    assert_eq!(
        symbols[0].children[0].children[0].signature.as_deref(),
        Some("#core")
    );
}

#[test]
fn parses_css_at_rules_and_selectors() {
    let src = r#"@media (min-width: 768px) {
  .toolbar {
    display: flex;
  }
}

#editor {
  color: var(--ed-text);
}"#;
    let symbols = extract_structure_outline(src, LanguageId::Css);
    assert_eq!(symbols.len(), 2);
    assert_eq!(symbols[0].kind, SymbolKind::Selector);
    assert_eq!(symbols[0].name, "@media (min-width: 768px)");
    assert_eq!(symbols[0].children.len(), 1);
    assert_eq!(symbols[0].children[0].name, ".toolbar");
    assert_eq!(symbols[1].name, "#editor");
}

#[test]
fn parses_markdown_headings_and_ignores_code_fences() {
    let src = r#"# Architecture

Intro text.

## Core Engine

```rust
# not a heading
```

### Folding

## UI Layer"#;

    let symbols = extract_structure_outline(src, LanguageId::Markdown);
    assert_eq!(symbols.len(), 1);
    assert_eq!(symbols[0].kind, SymbolKind::Heading);
    assert_eq!(symbols[0].name, "Architecture");
    assert_eq!(symbols[0].children.len(), 2);
    assert_eq!(symbols[0].children[0].name, "Core Engine");
    assert_eq!(symbols[0].children[0].children.len(), 1);
    assert_eq!(symbols[0].children[0].children[0].name, "Folding");
    assert_eq!(symbols[0].children[1].name, "UI Layer");
}

#[test]
fn incremental_reparse_updates_version_and_matches_full_parse() {
    let original = "function a() {\n  return 1;\n}\n\nfunction b() {\n  return 2;\n}\n\nfunction c() {\n  return 3;\n}";
    let tree = parse_syntax_tree(original, LanguageId::TypeScript);
    assert_eq!(tree.version, 1);

    let edited = "function a() {\n  return 1;\n}\n\nfunction bRenamed() {\n  const x = 42;\n  return x;\n}\n\nfunction c() {\n  return 3;\n}";
    let updated = reparse_after_edit(&tree, edited, 5, 7);
    assert_eq!(updated.version, 2);

    let full = parse_syntax_tree(edited, LanguageId::TypeScript);
    assert_eq!(
        extract_structure_from_tree(&updated),
        extract_structure_from_tree(&full)
    );
}

#[test]
fn extend_and_shrink_selection_along_ast_scopes() {
    let src = "class Box {\n  compute(val: number) {\n    return val + 1;\n  }\n}";
    let tree = parse_syntax_tree(src, LanguageId::TypeScript);
    let caret = SelectionRange::new(3, 12, 3, 12); // inside "val"
    let s1 = extend_selection(&tree, caret);
    assert_eq!(s1, SelectionRange::new(3, 11, 3, 14)); // "val"

    let s2 = extend_selection(&tree, s1);
    assert_eq!(s2.start_line, 3);
    assert_eq!(s2.end_line, 3);

    let s3 = extend_selection(&tree, s2);
    let s4 = extend_selection(&tree, s3);
    assert!(s4.start_line <= 2 && s4.end_line >= 4);

    let shrunk = shrink_selection(&tree, s4);
    assert!(s4.strictly_larger_than(shrunk));
}

#[test]
fn moves_statements_up_and_down() {
    let src = "function alpha() {\n  return 1;\n}\n\nfunction beta() {\n  return 2;\n}";
    let (moved_up, new_line) =
        move_statement_up(src, LanguageId::TypeScript, 5).expect("should move beta up");
    assert_eq!(new_line, 1);
    assert!(moved_up.starts_with("function beta()"));

    let (moved_down, back_line) = move_statement_down(&moved_up, LanguageId::TypeScript, 1)
        .expect("should move beta back down");
    assert_eq!(moved_down, src);
    assert_eq!(back_line, 5);
}

#[test]
fn surrounds_lines_and_auto_indents() {
    let src = "  const a = 1;\n  const b = 2;";
    let wrapped = surround_with(src, 1, 2, SurroundKind::TryCatch, "  ");
    assert!(wrapped.contains("  try {\n    const a = 1;\n    const b = 2;\n  } catch (err) {"));

    let html = surround_with(
        "  <span>Hi</span>",
        1,
        1,
        SurroundKind::HtmlTag("div".into()),
        "  ",
    );
    assert_eq!(html, "  <div>\n    <span>Hi</span>\n  </div>");

    let messy = "function f() {\nif (true) {\nreturn 1;\n}\n}";
    let indented = auto_indent_lines(messy, LanguageId::TypeScript, 1, 5, "  ");
    assert_eq!(
        indented,
        "function f() {\n  if (true) {\n    return 1;\n  }\n}"
    );
}

#[test]
fn highlights_same_symbol_occurrences_skipping_strings_and_comments() {
    let src =
        "const count = 1;\n// count in comment\nconst label = \"count\";\nreturn count + count;";
    let hits = highlight_occurrences(src, LanguageId::TypeScript, 1, 7);
    assert_eq!(hits.len(), 3);
    assert_eq!(hits[0].line, 1);
    assert_eq!(hits[1].line, 4);
    assert_eq!(hits[2].line, 4);
}

#[test]
fn parse_json_handles_unclosed_multibyte_string_and_crlf_reparse_without_panicking() {
    let tree = parse_syntax_tree("\"\u{00E4}", LanguageId::Json);
    assert_eq!(tree.line_count, 1);

    let crlf_before = "function alpha() {\r\n  return '\u{20AC}';\r\n}\r\n\r\nfunction beta() {\r\n  return '\u{00E4}';\r\n}\r\n";
    let initial = parse_syntax_tree(crlf_before, LanguageId::TypeScript);
    let crlf_after = "function alpha() {\r\n  return '\u{20AC}\u{20AC}';\r\n}\r\n\r\nfunction beta() {\r\n  return '\u{00E4}';\r\n}\r\n";
    let reparsed = reparse_after_edit(&initial, crlf_after, 2, 2);
    let full = parse_syntax_tree(crlf_after, LanguageId::TypeScript);
    assert_eq!(reparsed.root.children.len(), full.root.children.len());
    assert_eq!(reparsed.root.end_byte, full.root.end_byte);
    assert_eq!(
        reparsed.root.children.last().map(|n| n.start_byte),
        full.root.children.last().map(|n| n.start_byte)
    );
}

#[test]
fn treesitter_ignores_block_comments_raw_strings_regexes_and_handles_rust_deref_and_utf8() {
    // 1. TypeScript: block comment symbol must NOT appear; JS regex /}/ & nested template literals must NOT break outline or brackets
    let ts_src = "/*\nexport function ghostInComment() {}\n*/\nexport function realTs() {\n  const rx = /}/;\n  const tpl = `prefix ${ { inner: '🚀' } } suffix`;\n  return rx.test(tpl);\n}\n";
    let ts_symbols = extract_structure_outline(ts_src, LanguageId::TypeScript);
    assert_eq!(ts_symbols.len(), 1);
    assert_eq!(ts_symbols[0].name, "realTs");
    assert_eq!(ts_symbols[0].start_line, 4);
    assert_eq!(ts_symbols[0].end_line, 8);

    let mut ts_session = crate::EditorSession::from_text(ts_src);
    ts_session.set_language(LanguageId::TypeScript);
    let ts_brackets = ts_session.viewport_bracket_colors(1, 10);
    // None of the brackets in realTs should be unmatched, and regex /}/ must NOT produce a bracket span on line 5
    assert!(ts_brackets.iter().all(|b| !b.unmatched));
    assert!(ts_brackets.iter().all(|b| b.line_number != 5));

    // 2. Rust: block comment ignored, raw string r#"}"# ignored, `*ptr = 1;` preserved, UTF-8 scalar columns accurate
    let rs_src = "/*\npub fn fake_commented() {}\n*/\npub fn update_ptr(ptr: &mut i32) {\n    *ptr = 1;\n    let raw = r#\"}\"#;\n    let euro = \"€\";\n}\n";
    let rs_symbols = extract_structure_outline(rs_src, LanguageId::Rust);
    assert_eq!(rs_symbols.len(), 1);
    assert_eq!(rs_symbols[0].name, "update_ptr");
    assert_eq!(rs_symbols[0].start_line, 4);
    assert_eq!(rs_symbols[0].end_line, 8);

    let mut rs_session = crate::EditorSession::from_text(rs_src);
    rs_session.set_language(LanguageId::Rust);
    let rs_brackets = rs_session.viewport_bracket_colors(1, 10);
    assert!(rs_brackets.iter().all(|b| !b.unmatched));
    assert!(rs_brackets.iter().all(|b| b.line_number != 6));

    // Tree-sitter highlighting on line 4 classifies `pub`/`fn` as Keyword and `update_ptr` as Function
    let frame = rs_session.viewport_frame(4, 5, 0, 120);
    assert!(
        frame.spans[0]
            .iter()
            .any(|s| s.token_kind == crate::TokenKind::Keyword)
    );
    assert!(
        frame.spans[0]
            .iter()
            .any(|s| s.token_kind == crate::TokenKind::Function)
    );

    // Incremental edit on session keeps Tree-sitter tree synchronized
    rs_session.set_caret(crate::EditorPosition::new(8, 2));
    rs_session.insert_text("\npub fn added_live() {}\n");
    let updated_outline = extract_structure_outline(&rs_session.text(), LanguageId::Rust);
    assert_eq!(updated_outline.len(), 2);
    assert_eq!(updated_outline[1].name, "added_live");
}
