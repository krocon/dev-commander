
use super::*;

#[test]
fn highlights_js_member_method_calls_as_function_and_object_keys_as_property() {
    let src = "const el = {\n  scrollProgress: document.getElementById('scroll-progress'),\n  map: new Map(),\n};\n";
    let tree = parse_with_tree_sitter(src, LanguageId::JavaScript, None).expect("js tree");
    let lines: Vec<&str> = src.lines().collect();

    let line2_text = lines[1];
    let line2 = ts_highlight_line(&tree, line2_text, 1, LanguageId::JavaScript);
    let key_start = line2_text.find("scrollProgress").expect("key");
    let call_start = line2_text.find("getElementById").expect("call");
    let colon_pos = line2_text.find(':').expect("colon");

    assert!(line2.iter().any(|s| {
        s.start_col == key_start
            && s.end_col == key_start + "scrollProgress".len()
            && s.token_kind == TokenKind::Property
    }));
    assert!(line2.iter().any(|s| {
        s.start_col == call_start
            && s.end_col == call_start + "getElementById".len()
            && s.token_kind == TokenKind::Function
    }));
    assert!(
        !line2
            .iter()
            .any(|s| s.start_col == colon_pos && s.token_kind == TokenKind::Operator)
    );

    let line3_text = lines[2];
    let line3 = ts_highlight_line(&tree, line3_text, 2, LanguageId::JavaScript);
    let map_start = line3_text.find("Map").expect("Map");
    assert!(line3.iter().any(|s| {
        s.start_col == map_start
            && s.end_col == map_start + 3
            && s.token_kind == TokenKind::Function
    }));
}

#[test]
fn highlights_and_projects_python_ast_with_decorators_fstrings_and_types() {
    let src = r#"import os
from dataclasses import dataclass

@dataclass
class UserService:
    """Service docstring."""

    async def greet(self, names: list[str]) -> str:
        msg = f"Hello {names[0]}"
        self.items.append(msg)
        return msg
"#;
    let tree = parse_with_tree_sitter(src, LanguageId::Python, None).expect("python tree");
    let lines: Vec<String> = src.lines().map(ToOwned::to_owned).collect();

    // Check Tree-sitter AST projection (imports, class, method with signature)
    let children = build_ast_children_from_ts(&tree, src, &lines, LanguageId::Python);
    assert!(children.iter().any(|n| n.kind == AstNodeKind::ImportGroup));
    let cls = children
        .iter()
        .find(|n| n.kind == AstNodeKind::Class && n.name.as_deref() == Some("UserService"))
        .expect("UserService class node");
    assert!(
        cls.signature
            .as_deref()
            .is_some_and(|s| s.contains("@dataclass"))
    );
    let method = cls
        .children
        .iter()
        .find(|n| n.kind == AstNodeKind::Method && n.name.as_deref() == Some("greet"))
        .expect("greet method node");
    assert!(
        method
            .signature
            .as_deref()
            .is_some_and(|s| s.contains("-> str"))
    );

    // Check viewport highlighting: class name as Type, function name as Function, member call as Function
    let class_line = &lines[4];
    let class_spans = ts_highlight_line(&tree, class_line, 4, LanguageId::Python);
    let svc_col = class_line.find("UserService").expect("UserService col");
    assert!(
        class_spans
            .iter()
            .any(|s| { s.start_col == svc_col && s.token_kind == TokenKind::Type })
    );

    let fn_line = &lines[7];
    let fn_spans = ts_highlight_line(&tree, fn_line, 7, LanguageId::Python);
    let greet_col = fn_line.find("greet").expect("greet col");
    assert!(
        fn_spans
            .iter()
            .any(|s| { s.start_col == greet_col && s.token_kind == TokenKind::Function })
    );

    let call_line = &lines[9];
    let call_spans = ts_highlight_line(&tree, call_line, 9, LanguageId::Python);
    let append_col = call_line.find("append").expect("append col");
    let items_col = call_line.find("items").expect("items col");
    assert!(
        call_spans
            .iter()
            .any(|s| { s.start_col == append_col && s.token_kind == TokenKind::Function })
    );
    assert!(
        call_spans
            .iter()
            .any(|s| { s.start_col == items_col && s.token_kind == TokenKind::Property })
    );
}

#[test]
fn java_treesitter_highlights_java21_syntax_folds_outline_and_default_indent() {
    use crate::ast::extract_structure_outline;
    use crate::document::Document;
    use crate::folding::{FoldKind, compute_fold_ranges};
    use crate::highlight::{LexState, tokenize_line};
    use crate::session::EditorSession;
    use std::path::Path;

    assert_eq!(LanguageId::from_extension("java"), LanguageId::Java);
    assert_eq!(
        LanguageId::from_path(Path::new("src/main/java/com/acme/OrderService.java")),
        LanguageId::Java
    );

    let src = r#"package com.acme;

import java.util.List;
import java.util.Optional;

/**
 * Order service Javadoc.
 * @since 21
 */
public sealed interface Shape permits Circle, Rect {
    double area();
}

public record Circle(double radius) implements Shape {
    @Override
    public double area() {
        var json = """
            {"kind": "circle"}
            """;
        var label = switch ((int) radius) {
            case 0 -> "zero";
            default -> json;
        };
        return Math.PI * radius * radius + label.length();
    }
}

public enum Status {
    OPEN,
    CLOSED;

    public boolean isDone() {
        return this == CLOSED;
    }
}

public class OrderService {
    private final List<String> items;

    public OrderService(List<String> items) {
        this.items = items;
    }
}
"#;

    // 1. Tree-sitter parse + Java 21 highlighting
    let tree = parse_with_tree_sitter(src, LanguageId::Java, None).expect("java tree");
    let lines: Vec<&str> = src.lines().collect();

    let sealed_idx = lines
        .iter()
        .position(|l| l.contains("public sealed interface Shape permits"))
        .expect("sealed line");
    let sealed_spans = ts_highlight_line(&tree, lines[sealed_idx], sealed_idx, LanguageId::Java);
    let sealed_col = lines[sealed_idx].find("sealed").expect("sealed");
    let permits_col = lines[sealed_idx].find("permits").expect("permits");
    assert!(
        sealed_spans
            .iter()
            .any(|s| { s.start_col == sealed_col && s.token_kind == TokenKind::Keyword })
    );
    assert!(
        sealed_spans
            .iter()
            .any(|s| { s.start_col == permits_col && s.token_kind == TokenKind::Keyword })
    );

    let record_idx = lines
        .iter()
        .position(|l| l.contains("public record Circle"))
        .expect("record line");
    let record_spans = ts_highlight_line(&tree, lines[record_idx], record_idx, LanguageId::Java);
    let record_col = lines[record_idx].find("record").expect("record");
    assert!(
        record_spans
            .iter()
            .any(|s| { s.start_col == record_col && s.token_kind == TokenKind::Keyword })
    );

    let ann_idx = lines
        .iter()
        .position(|l| l.contains("@Override"))
        .expect("annotation line");
    let ann_spans = ts_highlight_line(&tree, lines[ann_idx], ann_idx, LanguageId::Java);
    assert!(
        ann_spans
            .iter()
            .any(|s| s.token_kind == TokenKind::Type || s.token_kind == TokenKind::Keyword)
    );

    let text_block_idx = lines
        .iter()
        .position(|l| l.contains(r#"{"kind": "circle"}"#))
        .expect("text block line");
    let tb_spans = ts_highlight_line(
        &tree,
        lines[text_block_idx],
        text_block_idx,
        LanguageId::Java,
    );
    assert!(tb_spans.iter().any(|s| s.token_kind == TokenKind::String));

    // 2. Lexical fallback highlighter handles text blocks and annotations
    let (_, tb_state1) = tokenize_line(LanguageId::Java, "var s = \"\"\"", LexState::Normal);
    assert_eq!(tb_state1, LexState::TextBlock);
    let (tb_mid, tb_state2) = tokenize_line(LanguageId::Java, "  hello", tb_state1);
    assert_eq!(tb_state2, LexState::TextBlock);
    assert!(tb_mid.iter().any(|s| s.token_kind == TokenKind::String));
    let (_, tb_state3) = tokenize_line(LanguageId::Java, "  \"\"\";", tb_state2);
    assert_eq!(tb_state3, LexState::Normal);

    // 3. Outline includes package, interface, record, enum, class, methods, constructor, fields
    let outline = extract_structure_outline(src, LanguageId::Java);
    let top_names: Vec<&str> = outline.iter().map(|s| s.name.as_str()).collect();
    assert!(top_names.contains(&"com.acme"));
    assert!(top_names.contains(&"Shape"));
    assert!(top_names.contains(&"Circle"));
    assert!(top_names.contains(&"Status"));
    assert!(top_names.contains(&"OrderService"));

    // 4. Folding includes imports, Javadoc comment, interface, record, enum, class, methods, switch
    let folds = compute_fold_ranges(src, LanguageId::Java);
    assert!(folds.iter().any(|f| f.kind == FoldKind::Imports));
    assert!(folds.iter().any(|f| f.kind == FoldKind::Comment));
    assert!(
        folds
            .iter()
            .any(|f| f.kind == FoldKind::Class && f.label == "Circle")
    );
    assert!(
        folds
            .iter()
            .any(|f| f.kind == FoldKind::Class && f.label == "Shape")
    );
    assert!(
        folds
            .iter()
            .any(|f| f.kind == FoldKind::Class && f.label == "Status")
    );
    assert!(
        folds
            .iter()
            .any(|f| f.kind == FoldKind::Class && f.label == "OrderService")
    );
    assert!(
        folds
            .iter()
            .any(|f| f.kind == FoldKind::Function && f.label == "area")
    );
    assert!(
        folds
            .iter()
            .any(|f| f.kind == FoldKind::Function && f.label == "OrderService")
    );
    assert!(folds.iter().any(|f| f.kind == FoldKind::Block));

    // 5. Default 4-space indentation for Java files
    let doc = Document::from_text(src).with_path("src/OrderService.java");
    let session = EditorSession::from_document(doc);
    assert_eq!(session.language(), LanguageId::Java);
    assert!(!session.indent_style().use_tabs);
    assert_eq!(session.indent_style().size, 4);
}
