use super::{node_text, push_symbol};
use crate::models::IndexedSymbol;
use tree_sitter::Node;

fn is_rust_pub(node: Node<'_>, source: &str) -> bool {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() == "visibility_modifier" {
            return node_text(child, source).starts_with("pub");
        }
    }
    false
}

pub(super) fn walk_rust(
    rel_path: &str,
    source: &str,
    node: Node<'_>,
    container: Option<&str>,
    out: &mut Vec<IndexedSymbol>,
) {
    match node.kind() {
        "struct_item" | "enum_item" | "trait_item" | "type_item" | "const_item" | "static_item" => {
            let kind = match node.kind() {
                "struct_item" => "struct",
                "enum_item" => "enum",
                "trait_item" => "trait",
                "type_item" => "type",
                "const_item" => "const",
                _ => "static",
            };
            let exported = is_rust_pub(node, source);
            if let Some(name_node) = node.child_by_field_name("name") {
                let name = node_text(name_node, source);
                push_symbol(out, rel_path, name, kind, container, node, source, exported);
                if node.kind() == "trait_item"
                    && let Some(body) = node.child_by_field_name("body")
                {
                    let mut cursor = body.walk();
                    for child in body.named_children(&mut cursor) {
                        walk_rust(rel_path, source, child, Some(name), out);
                    }
                }
            }
            return;
        }
        "function_item" | "function_signature_item" => {
            let exported = is_rust_pub(node, source);
            let kind = if container.is_some() {
                "method"
            } else {
                "function"
            };
            if let Some(name_node) = node.child_by_field_name("name") {
                push_symbol(
                    out,
                    rel_path,
                    node_text(name_node, source),
                    kind,
                    container,
                    node,
                    source,
                    exported,
                );
            }
            return;
        }
        "impl_item" => {
            let ty_name = node
                .child_by_field_name("type")
                .map(|n| {
                    let raw = node_text(n, source);
                    raw.split('<').next().unwrap_or(raw).trim()
                })
                .filter(|s| !s.is_empty());
            if let Some(body) = node.child_by_field_name("body") {
                let mut cursor = body.walk();
                for child in body.named_children(&mut cursor) {
                    walk_rust(rel_path, source, child, ty_name.or(container), out);
                }
            }
            return;
        }
        "mod_item" => {
            let exported = is_rust_pub(node, source);
            if let Some(name_node) = node.child_by_field_name("name") {
                let name = node_text(name_node, source);
                push_symbol(
                    out, rel_path, name, "module", container, node, source, exported,
                );
                if let Some(body) = node.child_by_field_name("body") {
                    let mut cursor = body.walk();
                    for child in body.named_children(&mut cursor) {
                        walk_rust(rel_path, source, child, Some(name), out);
                    }
                }
            }
            return;
        }
        _ => {}
    }

    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        walk_rust(rel_path, source, child, container, out);
    }
}

pub(super) fn walk_python(
    rel_path: &str,
    source: &str,
    node: Node<'_>,
    container: Option<&str>,
    out: &mut Vec<IndexedSymbol>,
) {
    match node.kind() {
        "decorated_definition" => {
            if let Some(def) = node.child_by_field_name("definition") {
                walk_python_definition(rel_path, source, def, Some(node), container, out);
            }
            return;
        }
        "class_definition" | "function_definition" => {
            walk_python_definition(rel_path, source, node, None, container, out);
            return;
        }
        "type_alias_statement" => {
            let mut cursor = node.walk();
            if let Some(name_node) = node.named_children(&mut cursor).next() {
                let name = node_text(name_node, source).trim();
                let exported = !name.starts_with('_');
                push_symbol(
                    out, rel_path, name, "type", container, node, source, exported,
                );
            }
            return;
        }
        "expression_statement" if container.is_none() => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                if child.kind() == "assignment"
                    && let Some(left) = child.child_by_field_name("left")
                {
                    collect_python_assignment_targets(rel_path, source, left, node, out);
                }
            }
            return;
        }
        "import_statement" if container.is_none() => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                match child.kind() {
                    "dotted_name" => {
                        let name = node_text(child, source);
                        push_symbol(out, rel_path, name, "import", None, node, source, false);
                    }
                    "aliased_import" => {
                        let target = child
                            .child_by_field_name("alias")
                            .or_else(|| child.child_by_field_name("name"));
                        if let Some(n) = target {
                            push_symbol(
                                out,
                                rel_path,
                                node_text(n, source),
                                "import",
                                None,
                                node,
                                source,
                                false,
                            );
                        }
                    }
                    _ => {}
                }
            }
            return;
        }
        "import_from_statement" if container.is_none() => {
            let module_name = node
                .child_by_field_name("module_name")
                .map(|n| node_text(n, source));
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                if node.child_by_field_name("module_name") == Some(child) {
                    continue;
                }
                match child.kind() {
                    "dotted_name" | "identifier" => {
                        push_symbol(
                            out,
                            rel_path,
                            node_text(child, source),
                            "import",
                            module_name,
                            node,
                            source,
                            false,
                        );
                    }
                    "aliased_import" => {
                        let target = child
                            .child_by_field_name("alias")
                            .or_else(|| child.child_by_field_name("name"));
                        if let Some(n) = target {
                            push_symbol(
                                out,
                                rel_path,
                                node_text(n, source),
                                "import",
                                module_name,
                                node,
                                source,
                                false,
                            );
                        }
                    }
                    "wildcard_import" => {
                        push_symbol(
                            out,
                            rel_path,
                            "*",
                            "import",
                            module_name,
                            node,
                            source,
                            false,
                        );
                    }
                    _ => {}
                }
            }
            return;
        }
        _ => {}
    }

    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        walk_python(rel_path, source, child, container, out);
    }
}

fn walk_python_definition(
    rel_path: &str,
    source: &str,
    def_node: Node<'_>,
    decorated_outer: Option<Node<'_>>,
    container: Option<&str>,
    out: &mut Vec<IndexedSymbol>,
) {
    let span_node = decorated_outer.unwrap_or(def_node);
    match def_node.kind() {
        "class_definition" => {
            let name = def_node
                .child_by_field_name("name")
                .map(|n| node_text(n, source))
                .unwrap_or("");
            if !name.is_empty() {
                let exported = !name.starts_with('_');
                push_symbol(
                    out, rel_path, name, "class", container, span_node, source, exported,
                );
            }
            let next_container = if name.is_empty() {
                container
            } else {
                Some(name)
            };
            if let Some(body) = def_node.child_by_field_name("body") {
                let mut cursor = body.walk();
                for child in body.named_children(&mut cursor) {
                    walk_python(rel_path, source, child, next_container, out);
                }
            }
        }
        "function_definition" => {
            if let Some(name_node) = def_node.child_by_field_name("name") {
                let name = node_text(name_node, source);
                let kind = if container.is_some() {
                    "method"
                } else {
                    "function"
                };
                let exported = !name.starts_with('_');
                push_symbol(
                    out, rel_path, name, kind, container, def_node, source, exported,
                );
            }
        }
        _ => {}
    }
}

fn collect_python_assignment_targets(
    rel_path: &str,
    source: &str,
    target: Node<'_>,
    stmt_node: Node<'_>,
    out: &mut Vec<IndexedSymbol>,
) {
    match target.kind() {
        "identifier" => {
            let name = node_text(target, source);
            let is_const = name.len() >= 2
                && name
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
            let kind = if is_const { "const" } else { "variable" };
            let exported = !name.starts_with('_');
            push_symbol(out, rel_path, name, kind, None, stmt_node, source, exported);
        }
        "pattern_list" | "tuple_pattern" | "list_pattern" => {
            let mut cursor = target.walk();
            for child in target.named_children(&mut cursor) {
                collect_python_assignment_targets(rel_path, source, child, stmt_node, out);
            }
        }
        _ => {}
    }
}

pub(super) fn walk_sql(rel_path: &str, source: &str, node: Node<'_>, out: &mut Vec<IndexedSymbol>) {
    let kind_str = match node.kind() {
        "create_table" => Some("table"),
        "create_view" => Some("view"),
        "create_function" => Some("function"),
        "create_index" => Some("index"),
        "create_trigger" => Some("trigger"),
        _ => None,
    };
    if let Some(kind) = kind_str {
        if let Some(ident) = find_first_sql_identifier(node, source) {
            push_symbol(out, rel_path, ident, kind, None, node, source, true);
        }
        return;
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        walk_sql(rel_path, source, child, out);
    }
}

fn find_first_sql_identifier<'a>(node: Node<'_>, source: &'a str) -> Option<&'a str> {
    if matches!(node.kind(), "object_reference" | "identifier") {
        let txt = node_text(node, source).trim();
        if !txt.is_empty() {
            return Some(txt.trim_matches(|c| c == '"' || c == '`' || c == '[' || c == ']'));
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if let Some(found) = find_first_sql_identifier(child, source) {
            return Some(found);
        }
    }
    None
}

pub(super) fn walk_css(rel_path: &str, source: &str, node: Node<'_>, out: &mut Vec<IndexedSymbol>) {
    if node.kind() == "keyframes_statement" {
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            if child.kind() == "keyframes_name" {
                push_symbol(
                    out,
                    rel_path,
                    node_text(child, source),
                    "keyframes",
                    None,
                    node,
                    source,
                    true,
                );
                return;
            }
        }
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        walk_css(rel_path, source, child, out);
    }
}
