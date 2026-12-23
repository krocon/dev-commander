use super::{node_text, push_symbol};
use crate::models::IndexedSymbol;
use tree_sitter::Node;

pub(super) fn walk_ts_js(
    rel_path: &str,
    source: &str,
    node: Node<'_>,
    container: Option<&str>,
    parent_exported: bool,
    out: &mut Vec<IndexedSymbol>,
) {
    match node.kind() {
        "export_statement" => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                walk_ts_js(rel_path, source, child, container, true, out);
            }
            return;
        }
        "class_declaration" | "abstract_class_declaration" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source))
                .unwrap_or("");
            if !name.is_empty() {
                push_symbol(
                    out,
                    rel_path,
                    name,
                    "class",
                    container,
                    node,
                    source,
                    parent_exported,
                );
            }
            let next_container = if name.is_empty() {
                container
            } else {
                Some(name)
            };
            if let Some(body) = node.child_by_field_name("body") {
                let mut cursor = body.walk();
                for child in body.named_children(&mut cursor) {
                    walk_ts_js(rel_path, source, child, next_container, false, out);
                }
            }
            return;
        }
        "interface_declaration" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source))
                .unwrap_or("");
            if !name.is_empty() {
                push_symbol(
                    out,
                    rel_path,
                    name,
                    "interface",
                    container,
                    node,
                    source,
                    parent_exported,
                );
            }
            return;
        }
        "type_alias_declaration" => {
            if let Some(name_node) = node.child_by_field_name("name") {
                push_symbol(
                    out,
                    rel_path,
                    node_text(name_node, source),
                    "type",
                    container,
                    node,
                    source,
                    parent_exported,
                );
            }
            return;
        }
        "enum_declaration" => {
            if let Some(name_node) = node.child_by_field_name("name") {
                push_symbol(
                    out,
                    rel_path,
                    node_text(name_node, source),
                    "enum",
                    container,
                    node,
                    source,
                    parent_exported,
                );
            }
            return;
        }
        "function_declaration" | "generator_function_declaration" => {
            if let Some(name_node) = node.child_by_field_name("name") {
                push_symbol(
                    out,
                    rel_path,
                    node_text(name_node, source),
                    "function",
                    container,
                    node,
                    source,
                    parent_exported,
                );
            }
            return;
        }
        "method_definition" | "method_signature" => {
            if let Some(name_node) = node.child_by_field_name("name") {
                let method_name = node_text(name_node, source);
                if method_name != "constructor" {
                    push_symbol(
                        out,
                        rel_path,
                        method_name,
                        "method",
                        container,
                        node,
                        source,
                        false,
                    );
                }
            }
            return;
        }
        "lexical_declaration" | "variable_declaration" => {
            // Only index top-level or exported variable/const declarations (including destructuring).
            if container.is_none() || parent_exported {
                let mut cursor = node.walk();
                for child in node.named_children(&mut cursor) {
                    if child.kind() == "variable_declarator"
                        && let Some(name_node) = child.child_by_field_name("name")
                    {
                        let kind = child
                            .child_by_field_name("value")
                            .map(|v| {
                                if matches!(v.kind(), "arrow_function" | "function_expression") {
                                    "function"
                                } else {
                                    "const"
                                }
                            })
                            .unwrap_or("const");
                        collect_ts_binding_names(
                            rel_path,
                            source,
                            name_node,
                            kind,
                            container,
                            node,
                            parent_exported,
                            out,
                        );
                    }
                }
            }
            return;
        }
        _ => {}
    }

    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        walk_ts_js(rel_path, source, child, container, false, out);
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_ts_binding_names(
    rel_path: &str,
    source: &str,
    node: Node<'_>,
    kind: &str,
    container: Option<&str>,
    decl_node: Node<'_>,
    exported: bool,
    out: &mut Vec<IndexedSymbol>,
) {
    match node.kind() {
        "identifier" | "shorthand_property_identifier_pattern" => {
            push_symbol(
                out,
                rel_path,
                node_text(node, source),
                kind,
                container,
                decl_node,
                source,
                exported,
            );
        }
        "pair_pattern" => {
            if let Some(val) = node.child_by_field_name("value") {
                collect_ts_binding_names(
                    rel_path, source, val, kind, container, decl_node, exported, out,
                );
            }
        }
        "assignment_pattern" => {
            if let Some(left) = node.child_by_field_name("left") {
                collect_ts_binding_names(
                    rel_path, source, left, kind, container, decl_node, exported, out,
                );
            }
        }
        _ => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                collect_ts_binding_names(
                    rel_path, source, child, kind, container, decl_node, exported, out,
                );
            }
        }
    }
}

fn is_java_public(node: Node<'_>, source: &str) -> bool {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() == "modifiers" {
            return node_text(child, source)
                .split_whitespace()
                .any(|tok| tok == "public");
        }
    }
    false
}

pub(super) fn walk_java(
    rel_path: &str,
    source: &str,
    node: Node<'_>,
    container: Option<&str>,
    out: &mut Vec<IndexedSymbol>,
) {
    match node.kind() {
        "package_declaration" => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                if matches!(child.kind(), "scoped_identifier" | "identifier") {
                    push_symbol(
                        out,
                        rel_path,
                        node_text(child, source),
                        "package",
                        container,
                        node,
                        source,
                        true,
                    );
                    break;
                }
            }
            return;
        }
        "class_declaration"
        | "interface_declaration"
        | "enum_declaration"
        | "record_declaration"
        | "annotation_type_declaration" => {
            let kind = match node.kind() {
                "class_declaration" => "class",
                "interface_declaration" => "interface",
                "enum_declaration" => "enum",
                "record_declaration" => "record",
                _ => "annotation",
            };
            let exported = is_java_public(node, source);
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source))
                .unwrap_or("");
            if !name.is_empty() {
                push_symbol(out, rel_path, name, kind, container, node, source, exported);
            }
            let next_container = if name.is_empty() {
                container
            } else {
                Some(name)
            };
            if let Some(body) = node.child_by_field_name("body") {
                let mut cursor = body.walk();
                for child in body.named_children(&mut cursor) {
                    walk_java(rel_path, source, child, next_container, out);
                }
            }
            return;
        }
        "enum_body_declarations" => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                walk_java(rel_path, source, child, container, out);
            }
            return;
        }
        "method_declaration" => {
            let exported = is_java_public(node, source);
            if let Some(name_node) = node.child_by_field_name("name") {
                push_symbol(
                    out,
                    rel_path,
                    node_text(name_node, source),
                    "method",
                    container,
                    node,
                    source,
                    exported,
                );
            }
            return;
        }
        "constructor_declaration" | "compact_constructor_declaration" => {
            let exported = is_java_public(node, source);
            if let Some(name_node) = node.child_by_field_name("name") {
                push_symbol(
                    out,
                    rel_path,
                    node_text(name_node, source),
                    "constructor",
                    container,
                    node,
                    source,
                    exported,
                );
            }
            return;
        }
        "field_declaration" | "constant_declaration" => {
            let exported = is_java_public(node, source);
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                if child.kind() == "variable_declarator"
                    && let Some(name_node) = child.child_by_field_name("name")
                {
                    push_symbol(
                        out,
                        rel_path,
                        node_text(name_node, source),
                        "field",
                        container,
                        node,
                        source,
                        exported,
                    );
                }
            }
            return;
        }
        _ => {}
    }

    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        walk_java(rel_path, source, child, container, out);
    }
}
