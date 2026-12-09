//! Tree-sitter AST-based symbol extraction (`crates/dc-index`).
//!
//! Uses compiled-in native Tree-sitter walkers for the 7 core native languages and
//! generically extracts symbols via the loaded language pack's `outline.scm` query
//! for all 19 bundled WASM language packs and any `dc-ext` installed language packs.

use crate::models::IndexedSymbol;
use std::path::Path;
use tree_sitter::{Language, Node, Parser};

const MAX_SIGNATURE_CHARS: usize = 160;

/// Extracts AST-accurate symbols using `tree-sitter` grammars (native walkers for core
/// languages, generic `outline.scm` query extraction for all WASM & extension language packs).
///
/// Returns `Some(symbols)` when a grammar or language pack handles `(rel_path, language)`,
/// or `None` for unsupported languages so callers can fall back cleanly.
pub fn extract_symbols_treesitter(
    rel_path: &str,
    language: &str,
    text: &str,
) -> Option<Vec<IndexedSymbol>> {
    if let Some(ts_lang) = resolve_language(rel_path, language) {
        let mut parser = Parser::new();
        parser.set_language(&ts_lang).ok()?;
        let tree = parser.parse(text, None)?;
        let root = tree.root_node();

        let mut symbols = Vec::new();
        match language {
            "typescript" | "javascript" => {
                walk_ts_js(rel_path, text, root, None, false, &mut symbols);
            }
            "java" => {
                walk_java(rel_path, text, root, None, &mut symbols);
            }
            "rust" => {
                walk_rust(rel_path, text, root, None, &mut symbols);
            }
            "python" => {
                walk_python(rel_path, text, root, None, &mut symbols);
            }
            "sql" => {
                walk_sql(rel_path, text, root, &mut symbols);
            }
            "css" | "scss" => {
                walk_css(rel_path, text, root, &mut symbols);
            }
            _ => return None,
        }
        return Some(symbols);
    }

    // Generic language-pack outline.scm extraction (covers all 19 WASM packs + dc-ext packs).
    let pack_id = resolve_pack_id(rel_path, language)?;
    let outline_symbols = dc_editor_core::extract_outline_symbols_for_pack(&pack_id, text)?;
    let symbols = outline_symbols
        .into_iter()
        .map(|sym| {
            let exported = is_pack_symbol_exported(&pack_id, &sym.name, &sym.signature);
            IndexedSymbol {
                rel_path: rel_path.to_owned(),
                name: sym.name,
                kind: sym.kind,
                container: None,
                signature: sym.signature,
                line: u32::try_from(sym.start_line).unwrap_or(u32::MAX),
                column: u32::try_from(sym.start_col + 1).unwrap_or(u32::MAX),
                exported,
            }
        })
        .collect();
    Some(symbols)
}

fn resolve_pack_id(rel_path: &str, language: &str) -> Option<String> {
    if let Some(detected) =
        dc_editor_core::detect_language_pack_id_for_path(Some(Path::new(rel_path)), None)
    {
        return Some(detected);
    }
    let lower = language.to_ascii_lowercase();
    let normalized = match lower.as_str() {
        "shell" | "sh" | "zsh" => "bash",
        "c_sharp" | "cs" => "csharp",
        "c++" | "cxx" => "cpp",
        "terraform" | "tf" => "hcl",
        "proto" => "protobuf",
        "gql" => "graphql",
        "yml" => "yaml",
        other => other,
    };
    if normalized.is_empty() || normalized == "text" || normalized == "plaintext" {
        None
    } else {
        Some(normalized.to_owned())
    }
}

fn is_pack_symbol_exported(pack_id: &str, name: &str, signature: &str) -> bool {
    match pack_id {
        "go" => name.chars().next().is_some_and(char::is_uppercase),
        "zig" | "kotlin" | "swift" | "csharp" | "php" => {
            signature.starts_with("pub ")
                || signature.starts_with("public ")
                || !signature.starts_with("private ")
        }
        _ => true,
    }
}

fn resolve_language(rel_path: &str, language: &str) -> Option<Language> {
    match language {
        "typescript" => {
            if rel_path.ends_with(".tsx") {
                Some(tree_sitter_typescript::LANGUAGE_TSX.into())
            } else {
                Some(tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
            }
        }
        "javascript" => Some(tree_sitter_javascript::LANGUAGE.into()),
        "java" => Some(tree_sitter_java::LANGUAGE.into()),
        "rust" => Some(tree_sitter_rust::LANGUAGE.into()),
        "python" => Some(tree_sitter_python::LANGUAGE.into()),
        "sql" => Some(tree_sitter_sequel::LANGUAGE.into()),
        "css" | "scss" => Some(tree_sitter_css::LANGUAGE.into()),
        _ => None,
    }
}

fn node_text<'a>(node: Node<'_>, source: &'a str) -> &'a str {
    source.get(node.byte_range()).unwrap_or("")
}

fn node_signature(node: Node<'_>, source: &str) -> String {
    let raw = node_text(node, source);
    let first_line = raw
        .split(['{', '\n'])
        .next()
        .unwrap_or(raw)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if first_line.chars().count() <= MAX_SIGNATURE_CHARS {
        first_line
    } else {
        let mut s: String = first_line.chars().take(MAX_SIGNATURE_CHARS - 3).collect();
        s.push_str("...");
        s
    }
}

#[allow(clippy::too_many_arguments)]
fn push_symbol(
    out: &mut Vec<IndexedSymbol>,
    rel_path: &str,
    name: &str,
    kind: &str,
    container: Option<&str>,
    node: Node<'_>,
    source: &str,
    exported: bool,
) {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return;
    }
    let pos = node.start_position();
    out.push(IndexedSymbol {
        rel_path: rel_path.to_string(),
        name: trimmed.to_string(),
        kind: kind.to_string(),
        container: container.map(ToOwned::to_owned),
        signature: node_signature(node, source),
        line: u32::try_from(pos.row + 1).unwrap_or(u32::MAX),
        column: u32::try_from(pos.column + 1).unwrap_or(u32::MAX),
        exported,
    });
}

fn walk_ts_js(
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

fn walk_java(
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

fn is_rust_pub(node: Node<'_>, source: &str) -> bool {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() == "visibility_modifier" {
            return node_text(child, source).starts_with("pub");
        }
    }
    false
}

fn walk_rust(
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

fn walk_python(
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

fn walk_sql(rel_path: &str, source: &str, node: Node<'_>, out: &mut Vec<IndexedSymbol>) {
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

fn walk_css(rel_path: &str, source: &str, node: Node<'_>, out: &mut Vec<IndexedSymbol>) {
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

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn indexes_python_classes_functions_decorators_assignments_and_imports() {
        let src = r#"import os
import numpy as np
from pathlib import Path
from typing import List as PyList

MAX_RETRIES = 3
default_timeout = 30
type UserId = int

@dataclass
class UserRepo:
    @staticmethod
    def create(name: str) -> "UserRepo":
        return UserRepo()

    async def fetch_user(self, uid: UserId) -> dict:
        return {}

@app.get("/health")
async def health_check() -> bool:
    return True

def _internal_helper() -> None:
    pass
"#;
        let symbols =
            extract_symbols_treesitter("app/users.py", "python", src).expect("python symbols");
        let has = |name: &str, kind: &str, container: Option<&str>| {
            symbols
                .iter()
                .any(|s| s.name == name && s.kind == kind && s.container.as_deref() == container)
        };

        assert!(has("os", "import", None), "missing import os: {symbols:?}");
        assert!(
            has("np", "import", None),
            "missing aliased import np: {symbols:?}"
        );
        assert!(
            has("Path", "import", Some("pathlib")),
            "missing from import Path: {symbols:?}"
        );
        assert!(
            has("PyList", "import", Some("typing")),
            "missing aliased from import: {symbols:?}"
        );
        assert!(
            has("MAX_RETRIES", "const", None),
            "missing MAX_RETRIES const: {symbols:?}"
        );
        assert!(
            has("default_timeout", "variable", None),
            "missing default_timeout var: {symbols:?}"
        );
        assert!(
            has("UserId", "type", None),
            "missing type alias UserId: {symbols:?}"
        );
        assert!(
            has("UserRepo", "class", None),
            "missing class UserRepo: {symbols:?}"
        );
        assert!(
            has("create", "method", Some("UserRepo")),
            "missing decorated method create: {symbols:?}"
        );
        assert!(
            has("fetch_user", "method", Some("UserRepo")),
            "missing async method fetch_user: {symbols:?}"
        );
        assert!(
            has("health_check", "function", None),
            "missing decorated async fn health_check: {symbols:?}"
        );
        let internal = symbols
            .iter()
            .find(|s| s.name == "_internal_helper" && s.kind == "function")
            .expect("_internal_helper");
        assert!(!internal.exported);
    }

    use crate::parser::{detect_language, extract_imports};

    #[test]
    fn indexes_java_packages_types_records_annotations_methods_constructors_fields_and_imports() {
        assert_eq!(detect_language("src/main/java/com/acme/App.java"), "java");

        let src = r#"package com.acme.app;

import java.util.List;
import static java.util.Objects.requireNonNull;

public @interface Audited {
    String owner() default "core";
}

public interface Repository<T> {
    T findById(long id);
}

public enum Role {
    ADMIN,
    USER;
    public boolean isAdmin() { return this == ADMIN; }
}

public record UserDto(long id, String name) {
    public UserDto {
        requireNonNull(name);
    }
}

public class UserService {
    private final List<UserDto> cache;

    public UserService(List<UserDto> cache) {
        this.cache = cache;
    }

    public UserDto lookup(long id) {
        return cache.get((int) id);
    }
}
"#;

        let symbols = extract_symbols_treesitter("src/UserService.java", "java", src)
            .expect("java treesitter symbols");
        let has = |name: &str, kind: &str, container: Option<&str>| {
            symbols
                .iter()
                .any(|s| s.name == name && s.kind == kind && s.container.as_deref() == container)
        };

        assert!(has("com.acme.app", "package", None));
        assert!(has("Audited", "annotation", None));
        assert!(has("Repository", "interface", None));
        assert!(has("findById", "method", Some("Repository")));
        assert!(has("Role", "enum", None));
        assert!(has("isAdmin", "method", Some("Role")));
        assert!(has("UserDto", "record", None));
        assert!(has("UserDto", "constructor", Some("UserDto")));
        assert!(has("UserService", "class", None));
        assert!(has("cache", "field", Some("UserService")));
        assert!(has("UserService", "constructor", Some("UserService")));
        assert!(has("lookup", "method", Some("UserService")));

        let imports = extract_imports("src/UserService.java", "java", src);
        assert_eq!(imports.len(), 2);
        assert_eq!(imports[0].specifier, "java.util.List");
        assert_eq!(imports[0].kind, "import");
        assert_eq!(imports[1].specifier, "java.util.Objects.requireNonNull");
        assert_eq!(imports[1].kind, "import-static");
    }

    #[test]
    fn extracts_symbols_generically_via_outline_scm_for_wasm_language_packs() {
        let cases: &[(&str, &str, &[&str])] = &[
            (
                "cmd/server/main.go",
                "package main\ntype Server struct { Port int }\nfunc StartServer(s Server) {}\n",
                &["Server", "StartServer"],
            ),
            (
                "app/Service.php",
                "<?php\nnamespace App;\nclass PaymentService {\n  public function charge(): void {}\n}\n",
                &["PaymentService", "charge"],
            ),
            (
                "lib/billing.rb",
                "module Billing\n  class Ledger\n    def balance\n      0\n    end\n  end\nend\n",
                &["Billing", "Ledger", "balance"],
            ),
            (
                "src/Engine.kt",
                "package acme\nclass Engine {\n  fun boot() {}\n}\n",
                &["Engine", "boot"],
            ),
            (
                "include/widget.cpp",
                "namespace ui { class Widget { void render() {} }; }\n",
                &["Widget", "render"],
            ),
            (
                "src/Worker.cs",
                "namespace App { public class Worker { public void Execute() {} } }\n",
                &["Worker", "Execute"],
            ),
            (
                "schema/api.proto",
                "syntax = \"proto3\";\npackage acme.v1;\nmessage Order { string id = 1; }\nservice OrderApi { rpc GetOrder (Order) returns (Order); }\n",
                &["Order", "OrderApi", "GetOrder"],
            ),
            (
                "infra/main.tf",
                "resource \"aws_s3_bucket\" \"data\" {\n  bucket = \"acme\"\n}\n",
                &["resource", "bucket"],
            ),
            (
                "src/math.zig",
                "pub fn multiply(a: i32, b: i32) i32 { return a * b; }\n",
                &["multiply"],
            ),
            (
                "scripts/init.lua",
                "local function setup_env()\n  return true\nend\n",
                &["setup_env"],
            ),
        ];

        for &(rel_path, source, expected_names) in cases {
            let lang = detect_language(rel_path);
            let symbols = crate::parser::extract_symbols(rel_path, lang, source);
            for expected in expected_names {
                assert!(
                    symbols.iter().any(|s| s.name == *expected),
                    "expected symbol '{expected}' in {rel_path} (lang={lang}), got: {:?}",
                    symbols.iter().map(|s| &s.name).collect::<Vec<_>>()
                );
            }
        }
    }
}
