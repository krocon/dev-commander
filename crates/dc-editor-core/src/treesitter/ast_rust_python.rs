use super::*;

pub(super) fn project_rust_children(
    parent: Node<'_>,
    source: &str,
    lines: &[String],
    inside_impl_or_trait: bool,
) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut import_group: Option<AstNode> = None;
    let mut cursor = parent.walk();

    for child in parent.children(&mut cursor) {
        if child.kind() == "use_declaration" {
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
                        name: Some("use".to_owned()),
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

        if let Some(projected) = project_rust_node(child, source, lines, inside_impl_or_trait) {
            out.push(projected);
        }
    }

    if let Some(prev) = import_group.take() {
        out.push(prev);
    }
    out
}

pub(super) fn project_rust_node(
    node: Node<'_>,
    source: &str,
    lines: &[String],
    inside_impl_or_trait: bool,
) -> Option<AstNode> {
    match node.kind() {
        "mod_item" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let children = node
                .child_by_field_name("body")
                .map(|body| project_rust_children(body, source, lines, false))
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
        "struct_item" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            Some(make_ast_node(
                node,
                AstNodeKind::Struct,
                Some(name),
                None,
                Vec::new(),
                lines,
            ))
        }
        "enum_item" => {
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
        "trait_item" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let children = node
                .child_by_field_name("body")
                .map(|body| project_rust_children(body, source, lines, true))
                .unwrap_or_default();
            Some(make_ast_node(
                node,
                AstNodeKind::Trait,
                Some(name),
                None,
                children,
                lines,
            ))
        }
        "impl_item" => {
            let ty_name = node
                .child_by_field_name("type")
                .map(|n| clean_rust_type_name(node_text(n, source)))
                .unwrap_or_else(|| "impl".to_owned());
            let name = if let Some(trait_node) = node.child_by_field_name("trait") {
                format!(
                    "{} for {}",
                    clean_rust_type_name(node_text(trait_node, source)),
                    ty_name
                )
            } else {
                ty_name
            };
            let children = node
                .child_by_field_name("body")
                .map(|body| project_rust_children(body, source, lines, true))
                .unwrap_or_default();
            Some(make_ast_node(
                node,
                AstNodeKind::Impl,
                Some(name),
                None,
                children,
                lines,
            ))
        }
        "function_item" | "function_signature_item" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let sig = node
                .child_by_field_name("parameters")
                .map(|p| node_text(p, source).to_owned());
            let kind = if inside_impl_or_trait {
                AstNodeKind::Method
            } else {
                AstNodeKind::Function
            };
            Some(make_ast_node(
                node,
                kind,
                Some(name),
                sig,
                Vec::new(),
                lines,
            ))
        }
        "const_item" | "static_item" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            Some(make_ast_node(
                node,
                AstNodeKind::Constant,
                Some(name),
                None,
                Vec::new(),
                lines,
            ))
        }
        "type_item" => {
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
        _ => None,
    }
}

pub(super) fn clean_rust_type_name(raw: &str) -> String {
    let trimmed = raw.trim();
    trimmed
        .split('<')
        .next()
        .unwrap_or(trimmed)
        .trim()
        .to_owned()
}

pub(super) fn project_python_children(
    parent: Node<'_>,
    source: &str,
    lines: &[String],
    inside_class: bool,
) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut import_group: Option<AstNode> = None;
    let mut cursor = parent.walk();

    for child in parent.children(&mut cursor) {
        if matches!(child.kind(), "import_statement" | "import_from_statement") {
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

        if let Some(projected) = project_python_node(child, source, lines, inside_class) {
            out.push(projected);
        }
    }

    if let Some(prev) = import_group.take() {
        out.push(prev);
    }
    out
}

pub(super) fn project_python_node(
    node: Node<'_>,
    source: &str,
    lines: &[String],
    inside_class: bool,
) -> Option<AstNode> {
    match node.kind() {
        "decorated_definition" => {
            let mut decorators = Vec::new();
            let mut dc = node.walk();
            for ch in node.children(&mut dc) {
                if ch.kind() == "decorator" {
                    let dec_text = node_text(ch, source).trim();
                    if !dec_text.is_empty() {
                        decorators.push(dec_text.to_owned());
                    }
                }
            }
            let def = node.child_by_field_name("definition")?;
            let mut projected = project_python_node(def, source, lines, inside_class)?;
            let (sl, sc) = point_to_line_col(node.start_position(), lines);
            let (el, ec) = point_to_line_col(node.end_position(), lines);
            projected.start_line = sl;
            projected.start_col = sc;
            projected.end_line = el.max(projected.end_line);
            projected.end_col = ec;
            projected.start_byte = node.start_byte();
            projected.end_byte = node.end_byte();
            if !decorators.is_empty() {
                let dec_prefix = decorators.join(" ");
                projected.signature = Some(match projected.signature {
                    Some(existing) => format!("{dec_prefix} {existing}"),
                    None => dec_prefix,
                });
            }
            Some(projected)
        }
        "class_definition" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let superclasses = node
                .child_by_field_name("superclasses")
                .map(|s| node_text(s, source).to_owned());
            let children = node
                .child_by_field_name("body")
                .map(|body| project_python_children(body, source, lines, true))
                .unwrap_or_default();
            Some(make_ast_node(
                node,
                AstNodeKind::Class,
                Some(name),
                superclasses,
                children,
                lines,
            ))
        }
        "function_definition" => {
            let name = node
                .child_by_field_name("name")
                .map(|n| node_text(n, source).to_owned())?;
            let params = node
                .child_by_field_name("parameters")
                .map(|p| node_text(p, source).to_owned());
            let ret = node
                .child_by_field_name("return_type")
                .map(|r| node_text(r, source).to_owned());
            let sig = match (params, ret) {
                (Some(p), Some(r)) => Some(format!("{p} -> {r}")),
                (Some(p), None) => Some(p),
                _ => None,
            };
            let kind = if inside_class {
                AstNodeKind::Method
            } else {
                AstNodeKind::Function
            };
            let children = node
                .child_by_field_name("body")
                .map(|body| collect_python_nested_blocks(body, source, lines))
                .unwrap_or_default();
            Some(make_ast_node(node, kind, Some(name), sig, children, lines))
        }
        "type_alias_statement" => {
            let mut cursor = node.walk();
            let name = node
                .named_children(&mut cursor)
                .next()
                .map(|n| node_text(n, source).trim().to_owned())
                .filter(|s| !s.is_empty())?;
            Some(make_ast_node(
                node,
                AstNodeKind::Interface,
                Some(name),
                None,
                Vec::new(),
                lines,
            ))
        }
        "expression_statement" if !inside_class => {
            let mut cursor = node.walk();
            for ch in node.named_children(&mut cursor) {
                if ch.kind() == "assignment"
                    && let Some(left) = ch.child_by_field_name("left")
                    && left.kind() == "identifier"
                {
                    let name = node_text(left, source).to_owned();
                    let is_const = name.len() >= 2
                        && name
                            .chars()
                            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
                    let kind = if is_const {
                        AstNodeKind::Constant
                    } else {
                        AstNodeKind::Variable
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
        "if_statement" | "for_statement" | "while_statement" | "try_statement"
        | "with_statement" | "match_statement" => {
            let (sl, _) = point_to_line_col(node.start_position(), lines);
            let (el, _) = point_to_line_col(node.end_position(), lines);
            if el > sl {
                let nested = collect_python_nested_blocks(node, source, lines);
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

pub(super) fn collect_python_nested_blocks(
    parent: Node<'_>,
    source: &str,
    lines: &[String],
) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut cursor = parent.walk();
    for child in parent.children(&mut cursor) {
        match child.kind() {
            "function_definition" | "class_definition" | "decorated_definition" => {
                if let Some(proj) = project_python_node(child, source, lines, false) {
                    out.push(proj);
                }
            }
            "if_statement" | "for_statement" | "while_statement" | "try_statement"
            | "with_statement" | "match_statement" => {
                let (sl, _) = point_to_line_col(child.start_position(), lines);
                let (el, _) = point_to_line_col(child.end_position(), lines);
                let nested = collect_python_nested_blocks(child, source, lines);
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
            }
            _ if child.child_count() > 0 => {
                out.extend(collect_python_nested_blocks(child, source, lines));
            }
            _ => {}
        }
    }
    out
}
