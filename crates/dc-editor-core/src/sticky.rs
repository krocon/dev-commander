//! Sticky Lines calculation for pinning enclosing AST scopes at the top of the editor viewport.
//!
//! Open buffers answer from the incremental Tree-sitter tree their [`EditorSession`] already
//! maintains ([`buffer_sticky_lines`]): one root-to-leaf walk along the scopes enclosing the top
//! visible line, so scrolling never re-parses or copies the document. [`compute_sticky_lines`]
//! over a freshly parsed [`SyntaxTree`] remains for raw text and for languages without a grammar.

use crate::ast::{AstNode, AstNodeKind, SyntaxTree, parse_syntax_tree};
use crate::document::Document;
use crate::highlight::LanguageId;
use crate::read_only_encoding::SYNC_TREESITTER_MAX_BYTES;
use crate::session::{EditorSession, EditorSessionStore};
use dc_core::DcResult;
use serde::{Deserialize, Serialize};
use tree_sitter::{Node, Tree, TreeCursor};

/// Longest header text (Unicode scalar values) kept per sticky line, so a minified one-line file
/// cannot inflate the IPC payload.
const MAX_STICKY_TEXT_CHARS: usize = 240;

/// Line-count guard for the structural fallback parse of buffers without a Tree-sitter tree.
const FALLBACK_MAX_LINES: usize = 25_000;

/// A single pinned scope header rendered at the top of the viewport.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct StickyLine {
    /// 1-based line number of the scope header in the document.
    pub line_number: usize,
    /// Display text of the header line (trimmed of trailing whitespace).
    pub text: String,
    pub kind: AstNodeKind,
    /// 0-based nesting depth among the returned sticky lines.
    pub depth: usize,
}

/// Computes up to `max_sticky` enclosing scope headers pinned above 1-based `top_visible_line`.
///
/// Only multi-line scope-bearing AST nodes that start strictly above `top_visible_line` and
/// extend to or past `top_visible_line` are returned, ordered outermost-to-innermost.
pub fn compute_sticky_lines(
    tree: &SyntaxTree,
    top_visible_line: usize,
    max_sticky: usize,
) -> Vec<StickyLine> {
    if top_visible_line <= 1 || max_sticky == 0 {
        return Vec::new();
    }

    let mut enclosing: Vec<&AstNode> = Vec::new();
    collect_enclosing_scopes(&tree.root.children, top_visible_line, &mut enclosing);

    // Deduplicate by `start_line` (keep the outermost scope when multiple nodes share a header line)
    // and cap to `max_sticky`.
    let mut sticky = Vec::with_capacity(enclosing.len().min(max_sticky));
    let mut last_line = 0_usize;

    for node in enclosing {
        if node.start_line == last_line {
            continue;
        }
        let text = tree
            .line_text(node.start_line)
            .map(|s| s.trim_end().to_owned())
            .or_else(|| node.name.clone())
            .unwrap_or_default();
        let depth = sticky.len();
        sticky.push(StickyLine {
            line_number: node.start_line,
            text,
            kind: node.kind,
            depth,
        });
        last_line = node.start_line;
        if sticky.len() >= max_sticky {
            break;
        }
    }

    sticky
}

fn collect_enclosing_scopes<'a>(
    nodes: &'a [AstNode],
    top_visible_line: usize,
    out: &mut Vec<&'a AstNode>,
) {
    for node in nodes {
        if top_visible_line < node.start_line || top_visible_line > node.end_line {
            continue;
        }
        if is_sticky_scope_kind(node.kind)
            && node.end_line > node.start_line
            && node.start_line < top_visible_line
        {
            out.push(node);
        }
        collect_enclosing_scopes(&node.children, top_visible_line, out);
    }
}

fn is_sticky_scope_kind(kind: AstNodeKind) -> bool {
    matches!(
        kind,
        AstNodeKind::Module
            | AstNodeKind::Class
            | AstNodeKind::Interface
            | AstNodeKind::Struct
            | AstNodeKind::Enum
            | AstNodeKind::Trait
            | AstNodeKind::Impl
            | AstNodeKind::Function
            | AstNodeKind::Method
            | AstNodeKind::Heading
            | AstNodeKind::AtRule
            | AstNodeKind::RuleSet
            | AstNodeKind::Tag
            | AstNodeKind::JsonPair
    )
}

/// Computes up to `max_sticky` scope headers pinned above 1-based `top_visible_line` straight
/// from a Tree-sitter `tree` of `doc`.
///
/// Walks one path from the root through the nodes that start above the top line and reach it,
/// so the cost is O(tree depth x fan-out) and independent of the document size. Header texts are
/// read from the rope line by line; the document is never materialized.
pub fn compute_sticky_lines_from_ts(
    tree: &Tree,
    doc: &Document,
    lang: LanguageId,
    top_visible_line: usize,
    max_sticky: usize,
) -> Vec<StickyLine> {
    if top_visible_line <= 1 || max_sticky == 0 {
        return Vec::new();
    }
    let top_row = top_visible_line - 1;
    let mut sticky: Vec<StickyLine> = Vec::new();
    let mut inside_type = false;
    let mut cursor = tree.walk();

    while descend_to_enclosing_child(&mut cursor, top_row) {
        let node = cursor.node();
        let Some(kind) = ts_sticky_scope_kind(node, lang, inside_type) else {
            continue;
        };
        inside_type = is_type_scope(kind);
        // Decorators and annotations belong to the declaration node: pin the line that carries
        // the name instead of the first decorator line.
        let header_row = node
            .child_by_field_name("name")
            .map_or(node.start_position().row, |name| name.start_position().row);
        let line_number = header_row + 1;
        if header_row >= top_row || sticky.last().is_some_and(|l| l.line_number == line_number) {
            continue;
        }
        let depth = sticky.len();
        sticky.push(StickyLine {
            line_number,
            text: doc
                .line_prefix_chars(header_row, MAX_STICKY_TEXT_CHARS)
                .trim_end()
                .to_owned(),
            kind,
            depth,
        });
        if sticky.len() >= max_sticky {
            break;
        }
    }

    sticky
}

/// Moves `cursor` to the child of its node that starts above `top_row` and still covers it.
/// Siblings are ordered and do not overlap, so at most one child qualifies.
fn descend_to_enclosing_child(cursor: &mut TreeCursor<'_>, top_row: usize) -> bool {
    if !cursor.goto_first_child() {
        return false;
    }
    loop {
        let node = cursor.node();
        if node.start_position().row >= top_row {
            return false;
        }
        if last_covered_row(node) >= top_row {
            return true;
        }
        if !cursor.goto_next_sibling() {
            return false;
        }
    }
}

/// Last row holding text of `node`. A node that ends at column 0 (Markdown sections, fenced code
/// blocks) stops on the previous row.
fn last_covered_row(node: Node<'_>) -> usize {
    let end = node.end_position();
    if end.column == 0 && end.row > node.start_position().row {
        end.row - 1
    } else {
        end.row
    }
}

fn is_type_scope(kind: AstNodeKind) -> bool {
    matches!(
        kind,
        AstNodeKind::Class
            | AstNodeKind::Interface
            | AstNodeKind::Struct
            | AstNodeKind::Enum
            | AstNodeKind::Trait
            | AstNodeKind::Impl
    )
}

/// Maps a Tree-sitter node to the sticky scope it opens, if any. Node kinds are grammar names of
/// the native grammars (TS/JS, Rust, Java, Python, JSON, HTML, CSS, Markdown) plus the common
/// declaration names of the bundled language packs (Go, C/C++, C#, PHP, Ruby, Kotlin, Swift, ...).
fn ts_sticky_scope_kind(
    node: Node<'_>,
    lang: LanguageId,
    inside_type: bool,
) -> Option<AstNodeKind> {
    if !node.is_named() {
        return None;
    }
    let callable = if inside_type {
        AstNodeKind::Method
    } else {
        AstNodeKind::Function
    };
    let kind = match node.kind() {
        "class_declaration"
        | "abstract_class_declaration"
        | "class_definition"
        | "class_specifier"
        | "record_declaration"
        | "object_declaration"
        | "class" => AstNodeKind::Class,
        "interface_declaration" | "annotation_type_declaration" | "protocol_declaration" => {
            AstNodeKind::Interface
        }
        "struct_item" | "struct_specifier" | "struct_declaration" | "type_declaration" => {
            AstNodeKind::Struct
        }
        "enum_declaration" | "enum_item" | "enum_specifier" => AstNodeKind::Enum,
        "trait_item" | "trait_declaration" => AstNodeKind::Trait,
        "impl_item" => AstNodeKind::Impl,
        "mod_item"
        | "internal_module"
        | "module"
        | "namespace_definition"
        | "namespace_declaration" => AstNodeKind::Module,
        "function_declaration"
        | "generator_function_declaration"
        | "function_definition"
        | "function_item" => callable,
        "method_definition"
        | "method_declaration"
        | "constructor_declaration"
        | "compact_constructor_declaration"
        | "method"
        | "singleton_method" => AstNodeKind::Method,
        "lexical_declaration" | "variable_declaration" if declares_js_function(node) => callable,
        "public_field_definition" | "field_definition" if has_js_function_value(node) => {
            AstNodeKind::Method
        }
        "element" | "script_element" | "style_element" => AstNodeKind::Tag,
        "rule_set" => AstNodeKind::RuleSet,
        "media_statement"
        | "supports_statement"
        | "keyframes_statement"
        | "scope_statement"
        | "at_rule" => AstNodeKind::AtRule,
        "pair" if lang == LanguageId::Json => AstNodeKind::JsonPair,
        "block_mapping_pair" if lang == LanguageId::Yaml => AstNodeKind::JsonPair,
        "table" | "table_array_element" if lang == LanguageId::Toml => AstNodeKind::JsonPair,
        "section" if starts_with_markdown_heading(node) => AstNodeKind::Heading,
        _ => return None,
    };
    Some(kind)
}

/// `const run = () => { ... }` / `var run = function () { ... }` (JavaScript, TypeScript).
fn declares_js_function(node: Node<'_>) -> bool {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .find(|child| child.kind() == "variable_declarator")
        .is_some_and(has_js_function_value)
}

fn has_js_function_value(node: Node<'_>) -> bool {
    node.child_by_field_name("value").is_some_and(|value| {
        matches!(
            value.kind(),
            "arrow_function" | "function_expression" | "function"
        )
    })
}

fn starts_with_markdown_heading(node: Node<'_>) -> bool {
    node.named_child(0)
        .is_some_and(|first| matches!(first.kind(), "atx_heading" | "setext_heading"))
}

impl EditorSession {
    /// Sticky scope headers above 1-based `top_visible_line`, read from this session's
    /// incremental Tree-sitter tree.
    ///
    /// Returns `None` when the buffer is small but has no tree (language without a grammar), so
    /// the caller can fall back to the structural parser outside the session lock. Buffers on the
    /// asynchronous parse tier answer from whatever tree is installed and never parse here.
    pub fn sticky_lines(
        &mut self,
        top_visible_line: usize,
        max_sticky: usize,
    ) -> Option<Vec<StickyLine>> {
        if self.large_file_profile().disable_treesitter {
            return Some(Vec::new());
        }
        let language = self.language();
        match self.ts_state.ensure_parsed_if_sync(&self.document) {
            Some(tree) => Some(compute_sticky_lines_from_ts(
                tree,
                &self.document,
                language,
                top_visible_line,
                max_sticky,
            )),
            None if self.document.len_bytes() > SYNC_TREESITTER_MAX_BYTES => Some(Vec::new()),
            None => None,
        }
    }
}

/// Outcome of the in-lock lookup in [`buffer_sticky_lines`].
enum StickyLookup {
    Ready(Vec<StickyLine>),
    /// No Tree-sitter tree: parse this O(1) rope snapshot structurally outside the lock.
    StructuralParse {
        rope: ropey::Rope,
        language: LanguageId,
    },
}

/// Sticky scope headers for the open buffer `buffer_id`.
///
/// Holds the session lock only for the bounded tree walk. A buffer without a Tree-sitter tree
/// (for example XML) is parsed structurally from a rope snapshot after the lock is released,
/// limited to [`FALLBACK_MAX_LINES`] lines.
pub fn buffer_sticky_lines(
    store: &EditorSessionStore,
    buffer_id: &str,
    top_visible_line: usize,
    max_sticky: usize,
) -> DcResult<Vec<StickyLine>> {
    let lookup = store.with_session(buffer_id, |session| {
        if let Some(lines) = session.sticky_lines(top_visible_line, max_sticky) {
            return Ok(StickyLookup::Ready(lines));
        }
        let language = session.language();
        if language == LanguageId::PlainText || session.line_count() > FALLBACK_MAX_LINES {
            return Ok(StickyLookup::Ready(Vec::new()));
        }
        Ok(StickyLookup::StructuralParse {
            rope: session.document().rope().clone(),
            language,
        })
    })?;
    Ok(match lookup {
        StickyLookup::Ready(lines) => lines,
        StickyLookup::StructuralParse { rope, language } => {
            let tree = parse_syntax_tree(&rope.to_string(), language);
            compute_sticky_lines(&tree, top_visible_line, max_sticky)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::parse_syntax_tree;
    use crate::highlight::LanguageId;

    #[test]
    fn computes_nested_class_and_method_sticky_scopes() {
        let src = r#"export class WorkspaceService {
  private readonly items: string[] = [];

  loadProject(path: string): string[] {
    const normalized = path.trim();
    const list = [normalized];
    return list;
  }
}"#;
        let tree = parse_syntax_tree(src, LanguageId::TypeScript);

        // At line 1 nothing is scrolled past yet.
        assert!(compute_sticky_lines(&tree, 1, 5).is_empty());

        // Inside `loadProject` body (line 6): class (line 1) -> method (line 4).
        let sticky = compute_sticky_lines(&tree, 6, 5);
        assert_eq!(sticky.len(), 2);
        assert_eq!(sticky[0].line_number, 1);
        assert_eq!(sticky[0].kind, AstNodeKind::Class);
        assert_eq!(sticky[0].depth, 0);
        assert!(sticky[0].text.contains("class WorkspaceService"));

        assert_eq!(sticky[1].line_number, 4);
        assert_eq!(sticky[1].kind, AstNodeKind::Method);
        assert_eq!(sticky[1].depth, 1);
        assert!(sticky[1].text.contains("loadProject"));

        // Capped by max_sticky = 1
        let capped = compute_sticky_lines(&tree, 6, 1);
        assert_eq!(capped.len(), 1);
        assert_eq!(capped[0].line_number, 1);
    }

    #[test]
    fn computes_nested_rust_impl_and_fn_sticky_scopes() {
        let src = r#"impl EditorEngine {
    pub fn render(&self) {
        let a = 1;
        let b = a + 2;
        println!("{b}");
    }
}"#;
        let tree = parse_syntax_tree(src, LanguageId::Rust);
        let sticky = compute_sticky_lines(&tree, 5, 5);
        assert_eq!(sticky.len(), 2);
        assert_eq!(sticky[0].kind, AstNodeKind::Impl);
        assert_eq!(sticky[0].line_number, 1);
        assert_eq!(sticky[1].kind, AstNodeKind::Method);
        assert_eq!(sticky[1].line_number, 2);
    }

    fn session_for(path: &str, text: &str) -> EditorSession {
        EditorSession::from_document(Document::from_text(text).with_path(path))
    }

    /// `(line, text)` pairs of the sticky lines the session tree yields above `top_line`.
    fn pinned(session: &mut EditorSession, top_line: usize) -> Vec<(usize, String)> {
        session
            .sticky_lines(top_line, 5)
            .expect("session has a Tree-sitter tree")
            .into_iter()
            .map(|line| (line.line_number, line.text))
            .collect()
    }

    /// The incremental-tree walk must agree with the structural reference for every top line.
    fn assert_matches_structural_reference(path: &str, text: &str) {
        let mut session = session_for(path, text);
        let reference = parse_syntax_tree(text, session.language());
        for top_line in 1..=text.lines().count() + 1 {
            let from_tree = session.sticky_lines(top_line, 5).expect("tree");
            let expected = compute_sticky_lines(&reference, top_line, 5);
            assert_eq!(from_tree, expected, "{path}: top line {top_line}");
        }
    }

    #[test]
    fn session_tree_walk_matches_the_structural_reference_across_native_grammars() {
        assert_matches_structural_reference(
            "/w/service.ts",
            "import { a } from './a';\n\nexport class WorkspaceService {\n  private readonly items: string[] = [];\n\n  loadProject(path: string): string[] {\n    const normalized = path.trim();\n    return [normalized];\n  }\n\n  readonly save = (): void => {\n    this.items.push('x');\n  };\n}\n\nexport function helper(\n  value: number,\n): number {\n  return value + 1;\n}\n\nexport const compute = (n: number) => {\n  return n * 2;\n};\n\nexport interface Shape {\n  area(): number;\n  name: string;\n}\n",
        );
        assert_matches_structural_reference(
            "/w/engine.rs",
            "use std::fmt;\n\npub mod inner {\n    pub struct Engine {\n        pub id: u32,\n    }\n\n    impl Engine {\n        pub fn render(&self) {\n            let a = 1;\n            println!(\"{a}\");\n        }\n    }\n\n    pub trait Draw {\n        fn draw(&self) {\n            let b = 2;\n        }\n    }\n}\n\npub fn free_fn(\n    x: u32,\n) -> u32 {\n    x + 1\n}\n\npub enum Mode {\n    A,\n    B,\n}\n",
        );
        assert_matches_structural_reference(
            "/w/App.java",
            "package demo;\n\npublic class App {\n    private int count;\n\n    public App() {\n        this.count = 0;\n    }\n\n    public int next() {\n        count += 1;\n        return count;\n    }\n\n    interface Shape {\n        double area();\n    }\n\n    enum Mode {\n        A,\n        B\n    }\n}\n",
        );
        assert_matches_structural_reference(
            "/w/app.py",
            "import os\n\nclass Service:\n    def load(self, path):\n        value = path.strip()\n        return value\n\n    def save(self):\n        pass\n\ndef helper(x):\n    y = x + 1\n    return y\n",
        );
        assert_matches_structural_reference(
            "/w/data.json",
            "{\n  \"name\": \"demo\",\n  \"scripts\": {\n    \"build\": \"x\",\n    \"nested\": {\n      \"a\": 1,\n      \"b\": 2\n    }\n  },\n  \"list\": [\n    1,\n    2\n  ]\n}\n",
        );
        assert_matches_structural_reference(
            "/w/page.html",
            "<!DOCTYPE html>\n<html>\n  <head>\n    <style>\n      p { color: red; }\n    </style>\n  </head>\n  <body>\n    <main class=\"a\">\n      <p>one</p>\n      <ul>\n        <li>x</li>\n      </ul>\n    </main>\n    <script>\n      const a = 1;\n    </script>\n  </body>\n</html>\n",
        );
        assert_matches_structural_reference(
            "/w/site.css",
            ".card {\n  color: red;\n  padding: 0;\n}\n\n@media (min-width: 10px) {\n  .card {\n    color: blue;\n    margin: 0;\n  }\n}\n",
        );
    }

    #[test]
    fn pins_the_declaration_line_instead_of_a_leading_decorator_or_annotation() {
        let mut ts = session_for(
            "/w/app.component.ts",
            "@Component({\n  selector: 'app-root',\n})\nexport class AppComponent {\n  @Input()\n  title = '';\n\n  @HostListener('click')\n  onClick(): void {\n    this.title = 'x';\n  }\n}\n",
        );
        // Inside the decorator object the class is not entered yet.
        assert!(pinned(&mut ts, 2).is_empty());
        assert_eq!(
            pinned(&mut ts, 10),
            vec![
                (4, "export class AppComponent {".to_owned()),
                (9, "  onClick(): void {".to_owned()),
            ]
        );

        let mut py = session_for(
            "/w/routes.py",
            "class Api:\n    @route('/x')\n    @cached\n    def get(self):\n        value = 1\n        return value\n",
        );
        assert_eq!(
            pinned(&mut py, 6),
            vec![
                (1, "class Api:".to_owned()),
                (4, "    def get(self):".to_owned()),
            ]
        );
    }

    #[test]
    fn pins_nested_functions_markdown_sections_and_language_pack_declarations() {
        let mut ts = session_for(
            "/w/nested.ts",
            "export function outer(): void {\n  function inner(): void {\n    const a = 1;\n    use(a);\n  }\n  inner();\n}\n",
        );
        let nested = ts.sticky_lines(4, 5).expect("tree");
        assert_eq!(nested.len(), 2);
        assert_eq!(
            (nested[0].line_number, nested[0].kind),
            (1, AstNodeKind::Function)
        );
        assert_eq!((nested[1].line_number, nested[1].depth), (2, 1));

        // The TypeScript grammar wraps `namespace` in an expression statement.
        let mut ns = session_for(
            "/w/ns.ts",
            "namespace Inner {\n  export class Box {\n    size = 1;\n    grow(): void {\n      this.size += 1;\n    }\n  }\n}\n",
        );
        let scoped = ns.sticky_lines(5, 5).expect("tree");
        assert_eq!(
            scoped
                .iter()
                .map(|l| (l.line_number, l.kind))
                .collect::<Vec<_>>(),
            vec![
                (1, AstNodeKind::Module),
                (2, AstNodeKind::Class),
                (4, AstNodeKind::Method),
            ]
        );

        let mut md = session_for(
            "/w/guide.md",
            "# Guide\n\nIntro.\n\n## Editor\n\nDetails.\nMore.\n\n## Shell\n\nText.\n",
        );
        assert_eq!(
            pinned(&mut md, 8),
            vec![(1, "# Guide".to_owned()), (5, "## Editor".to_owned())]
        );
        // A section stops in front of the next heading of the same level.
        assert_eq!(pinned(&mut md, 10), vec![(1, "# Guide".to_owned())]);
        assert_eq!(
            pinned(&mut md, 12),
            vec![(1, "# Guide".to_owned()), (10, "## Shell".to_owned())]
        );

        let mut yaml = session_for(
            "/w/compose.yaml",
            "services:\n  web:\n    image: nginx\n    ports:\n      - 80\n      - 443\n",
        );
        assert_eq!(
            pinned(&mut yaml, 6),
            vec![
                (1, "services:".to_owned()),
                (2, "  web:".to_owned()),
                (4, "    ports:".to_owned()),
            ]
        );

        let mut go = session_for(
            "/w/main.go",
            "package main\n\ntype Config struct {\n\tPort int\n\tHost string\n}\n\nfunc Serve(cfg Config) string {\n\tvalue := cfg.Host\n\treturn value\n}\n",
        );
        assert_eq!(
            pinned(&mut go, 5),
            vec![(3, "type Config struct {".to_owned())]
        );
        assert_eq!(
            pinned(&mut go, 10),
            vec![(8, "func Serve(cfg Config) string {".to_owned())]
        );
    }

    #[test]
    fn follows_edits_through_the_incremental_session_tree_and_caps_the_result() {
        let mut session = session_for(
            "/w/service.ts",
            "export class Service {\n  load(): number {\n    const a = 1;\n    return a;\n  }\n}\n",
        );
        assert_eq!(
            pinned(&mut session, 4),
            vec![
                (1, "export class Service {".to_owned()),
                (2, "  load(): number {".to_owned()),
            ]
        );

        // Two lines above the class shift every header; renaming the method changes its text.
        session.set_caret(crate::EditorPosition::new(1, 1));
        session.insert_text("// header\n// more\n");
        session.set_caret(crate::EditorPosition::new(4, 3));
        session.insert_text("re");
        assert_eq!(
            pinned(&mut session, 6),
            vec![
                (3, "export class Service {".to_owned()),
                (4, "  reload(): number {".to_owned()),
            ]
        );

        let capped = session.sticky_lines(6, 1).expect("tree");
        assert_eq!(capped.len(), 1);
        assert_eq!(capped[0].line_number, 3);
        assert!(session.sticky_lines(1, 5).expect("tree").is_empty());
        assert!(session.sticky_lines(6, 0).expect("tree").is_empty());
        assert!(session.sticky_lines(999, 5).expect("tree").is_empty());
    }

    #[test]
    fn bounds_the_header_text_of_very_long_lines() {
        let long_name = "x".repeat(2_000);
        let mut session = session_for(
            "/w/long.ts",
            &format!("export function {long_name}(): void {{\n  const a = 1;\n  use(a);\n}}\n"),
        );
        let lines = session.sticky_lines(3, 5).expect("tree");
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text.chars().count(), MAX_STICKY_TEXT_CHARS);
    }

    #[test]
    fn buffers_without_a_grammar_fall_back_to_the_structural_parser() {
        let store = EditorSessionStore::new();
        let xml = "<project>\n  <build>\n    <plugins>\n      <plugin>a</plugin>\n    </plugins>\n  </build>\n</project>\n";
        store
            .insert("x1".to_owned(), session_for("/w/pom.xml", xml))
            .expect("insert xml");
        store
            .insert(
                "t1".to_owned(),
                session_for(
                    "/w/a.ts",
                    "export class A {\n  b(): void {\n    c();\n  }\n}\n",
                ),
            )
            .expect("insert ts");
        store
            .insert("p1".to_owned(), session_for("/w/notes.txt", "a\nb\nc\n"))
            .expect("insert text");

        // XML has no Tree-sitter grammar: the session reports that, the store-level lookup
        // answers from the structural markup parser.
        store
            .with_session("x1", |session| {
                assert!(session.sticky_lines(4, 5).is_none());
                Ok(())
            })
            .expect("xml session");
        let xml_lines = buffer_sticky_lines(&store, "x1", 4, 5).expect("xml sticky");
        assert_eq!(
            xml_lines.iter().map(|l| l.line_number).collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        assert!(xml_lines.iter().all(|l| l.kind == AstNodeKind::Tag));

        let ts_lines = buffer_sticky_lines(&store, "t1", 3, 5).expect("ts sticky");
        assert_eq!(
            ts_lines.iter().map(|l| l.line_number).collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert!(
            buffer_sticky_lines(&store, "p1", 3, 5)
                .expect("plain")
                .is_empty()
        );
        assert!(buffer_sticky_lines(&store, "missing", 3, 5).is_err());
    }

    #[test]
    fn computes_nested_markdown_h1_h2_sticky_scopes() {
        let src = r#"# Dev Commander Guide

Overview paragraph.

## Super-Editor

Details about sticky lines.
More lines here.

### Keyboard Shortcuts

Cmd+K Cmd+0 folds all."#;
        let tree = parse_syntax_tree(src, LanguageId::Markdown);

        let inside_h2 = compute_sticky_lines(&tree, 8, 5);
        assert_eq!(inside_h2.len(), 2);
        assert_eq!(inside_h2[0].line_number, 1);
        assert_eq!(inside_h2[0].text, "# Dev Commander Guide");
        assert_eq!(inside_h2[0].depth, 0);
        assert_eq!(inside_h2[1].line_number, 5);
        assert_eq!(inside_h2[1].text, "## Super-Editor");
        assert_eq!(inside_h2[1].depth, 1);

        let inside_h3 = compute_sticky_lines(&tree, 12, 5);
        assert_eq!(inside_h3.len(), 3);
        assert_eq!(inside_h3[2].line_number, 10);
        assert_eq!(inside_h3[2].text, "### Keyboard Shortcuts");
        assert_eq!(inside_h3[2].depth, 2);
    }
}
