use super::*;

/// Projects a parsed Tree-sitter [`Tree`] into Dev Commander's structured `AstNode` children.
#[must_use]
pub fn build_ast_children_from_ts(
    ts_tree: &Tree,
    text: &str,
    lines: &[String],
    lang: LanguageId,
) -> Vec<AstNode> {
    let root = ts_tree.root_node();
    match lang {
        LanguageId::TypeScript | LanguageId::JavaScript => {
            project_js_ts_children(root, text, lines, false)
        }
        LanguageId::Java => project_java_children(root, text, lines),
        LanguageId::Rust => project_rust_children(root, text, lines, false),
        LanguageId::Python => project_python_children(root, text, lines, false),
        LanguageId::Json => project_json_root(root, text, lines),
        LanguageId::Html => project_html_children(root, text, lines),
        LanguageId::Css => project_css_children(root, text, lines),
        LanguageId::Sql => project_sql_children(root, text, lines),
        LanguageId::Markdown => project_markdown_children(root, text, lines),
        other => {
            if let Some(pack_id) = pack_id_for_language_id(other)
                && let Ok(Some(pack)) = get_or_load_wasm_pack(pack_id)
            {
                return extract_ast_nodes_with_pack_query(&pack, ts_tree, text);
            }
            Vec::new()
        }
    }
}

pub(super) fn project_js_ts_children(
    parent: Node<'_>,
    source: &str,
    lines: &[String],
    inside_class: bool,
) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut import_group: Option<AstNode> = None;
    let mut cursor = parent.walk();

    for child in parent.children(&mut cursor) {
        if child.kind() == "import_statement" {
            let (sl, sc) = point_to_line_col(child.start_position(), lines);
            let (el, ec) = point_to_line_col(child.end_position(), lines);
            match import_group.as_mut() {
                Some(grp) if sl <= grp.end_line + 1 => {
                    grp.end_line = el.max(grp.end_line);
                    grp.end_col = ec;
                    grp.end_byte = child.end_byte();
                }
                _ => {
                    if let Some(prev) = import_group.take() {
                        out.push(prev);
                    }
                    import_group = Some(AstNode {
                        id: 0,
                        kind: AstNodeKind::ImportGroup,
                        name: Some("imports".to_owned()),
                        signature: None,
                        start_line: sl,
                        end_line: el,
                        start_col: sc,
                        end_col: ec,
                        start_byte: child.start_byte(),
                        end_byte: child.end_byte(),
                        children: Vec::new(),
                    });
                }
            }
            continue;
        } else if let Some(prev) = import_group.take() {
            out.push(prev);
        }

        if child.kind() == "export_statement" {
            if let Some(decl) = child.child_by_field_name("declaration") {
                if let Some(mut projected) = project_js_ts_node(decl, source, lines, inside_class) {
                    // Expand outer node span to cover the `export` keyword so move/fold cover it.
                    let (sl, sc) = point_to_line_col(child.start_position(), lines);
                    let (el, ec) = point_to_line_col(child.end_position(), lines);
                    projected.start_line = sl;
                    projected.start_col = sc;
                    projected.end_line = el.max(projected.end_line);
                    projected.end_col = ec;
                    projected.start_byte = child.start_byte();
                    projected.end_byte = child.end_byte();
                    out.push(projected);
                }
            } else {
                let nested = project_js_ts_children(child, source, lines, inside_class);
                out.extend(nested);
            }
            continue;
        }

        if let Some(projected) = project_js_ts_node(child, source, lines, inside_class) {
            out.push(projected);
        }
    }

    if let Some(prev) = import_group.take() {
        out.push(prev);
    }

    out
}

pub(super) fn project_js_ts_node(
    node: Node<'_>,
    source: &str,
    lines: &[String],
    inside_class: bool,
) -> Option<AstNode> {
    match node.kind() {
        "class_declaration" | "abstract_class_declaration" | "class" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let children = node
                .child_by_field_name("body")
                .map(|body| project_js_ts_children(body, source, lines, true))
                .unwrap_or_default();
            Some(make_ast_node(
                node,
                AstNodeKind::Class,
                Some(name),
                None,
                children,
                lines,
            ))
        }
        "interface_declaration" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let children = node
                .child_by_field_name("body")
                .map(|body| project_js_ts_interface_members(body, source, lines))
                .unwrap_or_default();
            Some(make_ast_node(
                node,
                AstNodeKind::Interface,
                Some(name),
                None,
                children,
                lines,
            ))
        }
        "type_alias_declaration" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            Some(make_ast_node(
                node,
                AstNodeKind::Interface,
                Some(name),
                None,
                Vec::new(),
                lines,
            ))
        }
        "enum_declaration" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            Some(make_ast_node(
                node,
                AstNodeKind::Enum,
                Some(name),
                None,
                Vec::new(),
                lines,
            ))
        }
        "function_declaration" | "generator_function_declaration" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let sig = node
                .child_by_field_name("parameters")
                .map(|p| node_text(p, source).to_owned());
            let kind = if inside_class {
                AstNodeKind::Method
            } else {
                AstNodeKind::Function
            };
            let children = node
                .child_by_field_name("body")
                .map(|body| collect_js_ts_nested_blocks(body, lines))
                .unwrap_or_default();
            Some(make_ast_node(node, kind, Some(name), sig, children, lines))
        }
        "method_definition" | "abstract_method_signature" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let sig = node
                .child_by_field_name("parameters")
                .map(|p| node_text(p, source).to_owned());
            let children = node
                .child_by_field_name("body")
                .map(|body| collect_js_ts_nested_blocks(body, lines))
                .unwrap_or_default();
            Some(make_ast_node(
                node,
                AstNodeKind::Method,
                Some(name),
                sig,
                children,
                lines,
            ))
        }
        "public_field_definition" | "field_definition" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let is_fn_val = node.child_by_field_name("value").is_some_and(|v| {
                matches!(
                    v.kind(),
                    "arrow_function" | "function_expression" | "function"
                )
            });
            let kind = if is_fn_val {
                AstNodeKind::Method
            } else {
                AstNodeKind::Property
            };
            Some(make_ast_node(
                node,
                kind,
                Some(name),
                None,
                Vec::new(),
                lines,
            ))
        }
        "lexical_declaration" | "variable_declaration" => {
            let mut cursor = node.walk();
            for decl in node.children(&mut cursor) {
                if decl.kind() == "variable_declarator" {
                    let Some(name_node) = decl.child_by_field_name("name") else {
                        continue;
                    };
                    if name_node.kind() != "identifier" {
                        continue;
                    }
                    let name = node_text(name_node, source).to_owned();
                    let val = decl.child_by_field_name("value");
                    let (kind, sig, children) = match val.map(|v| v.kind()) {
                        Some("arrow_function" | "function_expression" | "function") => {
                            let params = val
                                .and_then(|v| v.child_by_field_name("parameters"))
                                .map(|p| node_text(p, source).to_owned());
                            let nested = val
                                .and_then(|v| v.child_by_field_name("body"))
                                .map(|body| collect_js_ts_nested_blocks(body, lines))
                                .unwrap_or_default();
                            (AstNodeKind::Function, params, nested)
                        }
                        _ => {
                            let is_const =
                                node_text(node, source).trim_start().starts_with("const");
                            (
                                if is_const {
                                    AstNodeKind::Constant
                                } else {
                                    AstNodeKind::Variable
                                },
                                None,
                                Vec::new(),
                            )
                        }
                    };
                    return Some(make_ast_node(node, kind, Some(name), sig, children, lines));
                }
            }
            None
        }
        "internal_module" | "module" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let children = node
                .child_by_field_name("body")
                .map(|body| project_js_ts_children(body, source, lines, false))
                .unwrap_or_default();
            Some(make_ast_node(
                node,
                AstNodeKind::Module,
                Some(name),
                None,
                children,
                lines,
            ))
        }
        _ => None,
    }
}

pub(super) fn collect_js_ts_nested_blocks(parent: Node<'_>, lines: &[String]) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut cursor = parent.walk();
    for child in parent.children(&mut cursor) {
        if matches!(
            child.kind(),
            "if_statement"
                | "for_statement"
                | "for_in_statement"
                | "while_statement"
                | "do_statement"
                | "switch_statement"
                | "try_statement"
        ) {
            let (sl, _) = point_to_line_col(child.start_position(), lines);
            let (el, _) = point_to_line_col(child.end_position(), lines);
            let nested = collect_js_ts_nested_blocks(child, lines);
            if el > sl {
                out.push(make_ast_node(
                    child,
                    AstNodeKind::Block,
                    None,
                    None,
                    nested,
                    lines,
                ));
            } else {
                out.extend(nested);
            }
        } else if child.child_count() > 0 {
            out.extend(collect_js_ts_nested_blocks(child, lines));
        }
    }
    out
}

pub(super) fn project_js_ts_interface_members(
    body: Node<'_>,
    source: &str,
    lines: &[String],
) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut cursor = body.walk();
    for child in body.children(&mut cursor) {
        if child.kind() == "method_signature"
            && let Some(name) = child.child_by_field_name("name")
        {
            let sig = child
                .child_by_field_name("parameters")
                .map(|p| node_text(p, source).to_owned());
            out.push(make_ast_node(
                child,
                AstNodeKind::Method,
                Some(node_text(name, source).to_owned()),
                sig,
                Vec::new(),
                lines,
            ));
        }
    }
    out
}

pub(super) fn project_java_children(
    parent: Node<'_>,
    source: &str,
    lines: &[String],
) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut import_group: Option<AstNode> = None;
    let mut cursor = parent.walk();

    for child in parent.children(&mut cursor) {
        if child.kind() == "import_declaration" {
            let (sl, sc) = point_to_line_col(child.start_position(), lines);
            let (el, ec) = point_to_line_col(child.end_position(), lines);
            match import_group.as_mut() {
                Some(grp) if sl <= grp.end_line + 1 => {
                    grp.end_line = el.max(grp.end_line);
                    grp.end_col = ec;
                    grp.end_byte = child.end_byte();
                }
                _ => {
                    if let Some(prev) = import_group.take() {
                        out.push(prev);
                    }
                    import_group = Some(AstNode {
                        id: 0,
                        kind: AstNodeKind::ImportGroup,
                        name: Some("imports".to_owned()),
                        signature: None,
                        start_line: sl,
                        end_line: el,
                        start_col: sc,
                        end_col: ec,
                        start_byte: child.start_byte(),
                        end_byte: child.end_byte(),
                        children: Vec::new(),
                    });
                }
            }
            continue;
        } else if let Some(prev) = import_group.take() {
            out.push(prev);
        }

        if let Some(projected) = project_java_node(child, source, lines) {
            out.push(projected);
        }
    }

    if let Some(prev) = import_group.take() {
        out.push(prev);
    }

    out
}

pub(super) fn project_java_node(node: Node<'_>, source: &str, lines: &[String]) -> Option<AstNode> {
    match node.kind() {
        "package_declaration" => {
            let mut pkg_name = None;
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                if matches!(child.kind(), "scoped_identifier" | "identifier") {
                    pkg_name = Some(node_text(child, source).to_owned());
                    break;
                }
            }
            let name = pkg_name?;
            Some(make_ast_node(
                node,
                AstNodeKind::Module,
                Some(name),
                Some("package".to_owned()),
                Vec::new(),
                lines,
            ))
        }
        "class_declaration" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let children = node
                .child_by_field_name("body")
                .map(|body| project_java_children(body, source, lines))
                .unwrap_or_default();
            Some(make_ast_node(
                node,
                AstNodeKind::Class,
                Some(name),
                None,
                children,
                lines,
            ))
        }
        "interface_declaration" | "annotation_type_declaration" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let children = node
                .child_by_field_name("body")
                .map(|body| project_java_children(body, source, lines))
                .unwrap_or_default();
            let sig = if node.kind() == "annotation_type_declaration" {
                Some("@interface".to_owned())
            } else {
                None
            };
            Some(make_ast_node(
                node,
                AstNodeKind::Interface,
                Some(name),
                sig,
                children,
                lines,
            ))
        }
        "enum_declaration" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let children = node
                .child_by_field_name("body")
                .map(|body| project_java_enum_body(body, source, lines))
                .unwrap_or_default();
            Some(make_ast_node(
                node,
                AstNodeKind::Enum,
                Some(name),
                None,
                children,
                lines,
            ))
        }
        "record_declaration" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let sig = node
                .child_by_field_name("parameters")
                .map(|p| node_text(p, source).to_owned());
            let children = node
                .child_by_field_name("body")
                .map(|body| project_java_children(body, source, lines))
                .unwrap_or_default();
            Some(make_ast_node(
                node,
                AstNodeKind::Class,
                Some(name),
                sig,
                children,
                lines,
            ))
        }
        "method_declaration" | "constructor_declaration" | "compact_constructor_declaration" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let sig = node
                .child_by_field_name("parameters")
                .map(|p| node_text(p, source).to_owned());
            let children = node
                .child_by_field_name("body")
                .map(|body| collect_java_nested_blocks(body, lines))
                .unwrap_or_default();
            Some(make_ast_node(
                node,
                AstNodeKind::Method,
                Some(name),
                sig,
                children,
                lines,
            ))
        }
        "field_declaration" | "constant_declaration" => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                if child.kind() == "variable_declarator"
                    && let Some(name_node) = child.child_by_field_name("name")
                {
                    let name = node_text(name_node, source).to_owned();
                    let raw = node_text(node, source);
                    let kind = if node.kind() == "constant_declaration"
                        || (raw.contains("static") && raw.contains("final"))
                    {
                        AstNodeKind::Constant
                    } else {
                        AstNodeKind::Property
                    };
                    return Some(make_ast_node(
                        node,
                        kind,
                        Some(name),
                        None,
                        Vec::new(),
                        lines,
                    ));
                }
            }
            None
        }
        "static_initializer" | "block" => {
            let (sl, _) = point_to_line_col(node.start_position(), lines);
            let (el, _) = point_to_line_col(node.end_position(), lines);
            if el > sl {
                let nested = collect_java_nested_blocks(node, lines);
                Some(make_ast_node(
                    node,
                    AstNodeKind::Block,
                    None,
                    None,
                    nested,
                    lines,
                ))
            } else {
                None
            }
        }
        _ => None,
    }
}

pub(super) fn project_java_enum_body(
    body: Node<'_>,
    source: &str,
    lines: &[String],
) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut cursor = body.walk();
    for child in body.named_children(&mut cursor) {
        if child.kind() == "enum_body_declarations" {
            out.extend(project_java_children(child, source, lines));
        } else if let Some(projected) = project_java_node(child, source, lines) {
            out.push(projected);
        }
    }
    out
}

pub(super) fn collect_java_nested_blocks(parent: Node<'_>, lines: &[String]) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut cursor = parent.walk();
    for child in parent.children(&mut cursor) {
        if matches!(
            child.kind(),
            "if_statement"
                | "for_statement"
                | "enhanced_for_statement"
                | "while_statement"
                | "do_statement"
                | "switch_expression"
                | "try_statement"
                | "try_with_resources_statement"
                | "synchronized_statement"
                | "block"
        ) {
            let (sl, _) = point_to_line_col(child.start_position(), lines);
            let (el, _) = point_to_line_col(child.end_position(), lines);
            let nested = collect_java_nested_blocks(child, lines);
            if el > sl {
                out.push(make_ast_node(
                    child,
                    AstNodeKind::Block,
                    None,
                    None,
                    nested,
                    lines,
                ));
            } else {
                out.extend(nested);
            }
        } else if child.child_count() > 0 {
            out.extend(collect_java_nested_blocks(child, lines));
        }
    }
    out
}
