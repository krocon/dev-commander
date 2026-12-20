use super::*;

pub(super) fn project_json_root(root: Node<'_>, source: &str, lines: &[String]) -> Vec<AstNode> {
    let mut cursor = root.walk();
    for child in root.children(&mut cursor) {
        if child.kind() == "object" {
            let pairs = project_json_object_pairs(child, source, lines);
            return vec![make_ast_node(
                child,
                AstNodeKind::JsonObject,
                None,
                None,
                pairs,
                lines,
            )];
        }
        if child.kind() == "array" {
            return vec![project_json_array(child, source, lines)];
        }
    }
    Vec::new()
}

pub(super) fn project_json_object_pairs(
    obj: Node<'_>,
    source: &str,
    lines: &[String],
) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut cursor = obj.walk();
    for child in obj.children(&mut cursor) {
        if child.kind() == "pair" {
            let key_raw = child
                .child_by_field_name("key")
                .map(|k| node_text(k, source))
                .unwrap_or("");
            let key = unquote_json_key(key_raw);
            let value_node = child.child_by_field_name("value");
            let children = match value_node {
                Some(v) if v.kind() == "object" => project_json_object_pairs(v, source, lines),
                Some(v) if v.kind() == "array" => project_json_array_children(v, source, lines),
                _ => Vec::new(),
            };
            out.push(make_ast_node(
                child,
                AstNodeKind::JsonPair,
                Some(key),
                None,
                children,
                lines,
            ));
        }
    }
    out
}

pub(super) fn project_json_array(arr: Node<'_>, source: &str, lines: &[String]) -> AstNode {
    let children = project_json_array_children(arr, source, lines);
    make_ast_node(arr, AstNodeKind::JsonArray, None, None, children, lines)
}

pub(super) fn project_json_array_children(
    arr: Node<'_>,
    source: &str,
    lines: &[String],
) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut cursor = arr.walk();
    for child in arr.children(&mut cursor) {
        if child.kind() == "object" {
            let nested = project_json_object_pairs(child, source, lines);
            out.push(make_ast_node(
                child,
                AstNodeKind::JsonObject,
                None,
                None,
                nested,
                lines,
            ));
        } else if child.kind() == "array" {
            out.push(project_json_array(child, source, lines));
        }
    }
    out
}

pub(super) fn unquote_json_key(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        trimmed[1..trimmed.len() - 1].to_owned()
    } else {
        trimmed.to_owned()
    }
}

pub(super) fn project_html_children(
    parent: Node<'_>,
    source: &str,
    lines: &[String],
) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut cursor = parent.walk();
    for child in parent.children(&mut cursor) {
        if matches!(child.kind(), "element" | "script_element" | "style_element") {
            let (tag_name, sig) = extract_html_element_meta(child, source);
            let nested = project_html_children(child, source, lines);
            if !tag_name.is_empty() {
                out.push(make_ast_node(
                    child,
                    AstNodeKind::Tag,
                    Some(tag_name),
                    sig,
                    nested,
                    lines,
                ));
            }
        }
    }
    out
}

pub(super) fn extract_html_element_meta(elem: Node<'_>, source: &str) -> (String, Option<String>) {
    let mut tag_name = String::new();
    let mut id_attr: Option<String> = None;
    let mut class_attr: Option<String> = None;

    let mut cursor = elem.walk();
    for child in elem.children(&mut cursor) {
        if matches!(child.kind(), "start_tag" | "self_closing_tag") {
            let mut inner_cursor = child.walk();
            for part in child.children(&mut inner_cursor) {
                if part.kind() == "tag_name" && tag_name.is_empty() {
                    tag_name = node_text(part, source).to_owned();
                } else if part.kind() == "attribute" {
                    let mut attr_name = None;
                    let mut attr_val = None;
                    let mut attr_cursor = part.walk();
                    for ac in part.children(&mut attr_cursor) {
                        if ac.kind() == "attribute_name" {
                            attr_name = Some(node_text(ac, source));
                        } else if matches!(ac.kind(), "quoted_attribute_value" | "attribute_value")
                        {
                            let raw = node_text(ac, source).trim();
                            let unquoted = raw
                                .strip_prefix('"')
                                .and_then(|s| s.strip_suffix('"'))
                                .or_else(|| {
                                    raw.strip_prefix('\'').and_then(|s| s.strip_suffix('\''))
                                })
                                .unwrap_or(raw);
                            if !unquoted.is_empty() {
                                attr_val = Some(unquoted.to_owned());
                            }
                        }
                    }
                    if attr_name == Some("id") {
                        id_attr = attr_val;
                    } else if attr_name == Some("class") {
                        class_attr = attr_val
                            .and_then(|v| v.split_whitespace().next().map(ToOwned::to_owned));
                    }
                }
            }
            break;
        }
    }

    let mut parts = Vec::new();
    if let Some(id) = id_attr {
        parts.push(format!("#{id}"));
    }
    if let Some(cls) = class_attr {
        parts.push(format!(".{cls}"));
    }
    let sig = if parts.is_empty() {
        None
    } else {
        Some(parts.join(""))
    };
    (tag_name, sig)
}

pub(super) fn project_css_children(
    parent: Node<'_>,
    source: &str,
    lines: &[String],
) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut cursor = parent.walk();
    for child in parent.children(&mut cursor) {
        match child.kind() {
            "rule_set" => {
                let mut sel_text = None;
                let mut rc = child.walk();
                for part in child.children(&mut rc) {
                    if part.kind() == "selectors" {
                        sel_text = Some(
                            node_text(part, source)
                                .split_whitespace()
                                .collect::<Vec<_>>()
                                .join(" "),
                        );
                        break;
                    }
                }
                if let Some(name) = sel_text {
                    out.push(make_ast_node(
                        child,
                        AstNodeKind::RuleSet,
                        Some(name),
                        None,
                        Vec::new(),
                        lines,
                    ));
                }
            }
            "media_statement"
            | "supports_statement"
            | "keyframes_statement"
            | "scope_statement"
            | "at_rule" => {
                let full = node_text(child, source);
                let header = full
                    .split('{')
                    .next()
                    .unwrap_or(full)
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                let mut nested = Vec::new();
                let mut ac = child.walk();
                for part in child.children(&mut ac) {
                    if matches!(part.kind(), "block" | "keyframe_block_list") {
                        nested.extend(project_css_children(part, source, lines));
                    }
                }
                if !header.is_empty() {
                    out.push(make_ast_node(
                        child,
                        AstNodeKind::AtRule,
                        Some(header),
                        None,
                        nested,
                        lines,
                    ));
                }
            }
            _ => {}
        }
    }
    out
}

pub(super) fn project_sql_children(
    parent: Node<'_>,
    source: &str,
    lines: &[String],
) -> Vec<AstNode> {
    let mut out = Vec::new();
    let mut cursor = parent.walk();
    for child in parent.children(&mut cursor) {
        if child.kind() == "statement" || child.kind() == "transaction" {
            let raw = node_text(child, source).trim();
            if raw.is_empty() {
                continue;
            }
            let (name, sig) = summarize_sql_statement(raw);
            out.push(make_ast_node(
                child,
                AstNodeKind::SqlStatement,
                Some(name),
                Some(sig),
                Vec::new(),
                lines,
            ));
        }
    }
    out
}

pub(super) fn summarize_sql_statement(raw: &str) -> (String, String) {
    let tokens: Vec<&str> = raw
        .split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | ',' | ';'))
        .filter(|t| !t.is_empty())
        .collect();
    let verb = tokens
        .first()
        .map(|t| t.to_ascii_uppercase())
        .unwrap_or_else(|| "SQL".to_owned());

    match verb.as_str() {
        "CREATE" | "ALTER" | "DROP" => {
            // Skip optional OR REPLACE / TEMPORARY / IF NOT EXISTS
            let mut idx = 1;
            while idx < tokens.len()
                && matches!(
                    tokens[idx].to_ascii_uppercase().as_str(),
                    "OR" | "REPLACE" | "TEMP" | "TEMPORARY" | "UNIQUE"
                )
            {
                idx += 1;
            }
            let obj_kind = tokens
                .get(idx)
                .map(|t| t.to_ascii_uppercase())
                .unwrap_or_default();
            idx += 1;
            while idx < tokens.len()
                && matches!(
                    tokens[idx].to_ascii_uppercase().as_str(),
                    "IF" | "NOT" | "EXISTS"
                )
            {
                idx += 1;
            }
            let target = tokens.get(idx).copied().unwrap_or(&obj_kind);
            let clean_name = target
                .trim_matches(|c| matches!(c, '"' | '`' | '[' | ']'))
                .to_owned();
            let sig = if obj_kind.is_empty() {
                verb
            } else {
                format!("{verb} {obj_kind}")
            };
            (clean_name, sig)
        }
        "SELECT" | "WITH" => {
            let from_table = tokens
                .windows(2)
                .find(|w| w[0].eq_ignore_ascii_case("FROM"))
                .map(|w| w[1].trim_matches(|c| matches!(c, '"' | '`' | '[' | ']')));
            let name = match from_table {
                Some(tbl) => format!("{verb} FROM {tbl}"),
                None => verb.clone(),
            };
            (name, verb)
        }
        "UPDATE" => {
            let tbl = tokens
                .get(1)
                .map(|t| t.trim_matches(|c| matches!(c, '"' | '`' | '[' | ']')))
                .unwrap_or("");
            let name = if tbl.is_empty() {
                verb.clone()
            } else {
                format!("UPDATE {tbl}")
            };
            (name, verb)
        }
        "INSERT" => {
            let into_tbl = tokens
                .windows(2)
                .find(|w| w[0].eq_ignore_ascii_case("INTO"))
                .map(|w| w[1].trim_matches(|c| matches!(c, '"' | '`' | '[' | ']')));
            let name = match into_tbl {
                Some(tbl) => format!("INSERT INTO {tbl}"),
                None => verb.clone(),
            };
            (name, verb)
        }
        "DELETE" => {
            let from_tbl = tokens
                .windows(2)
                .find(|w| w[0].eq_ignore_ascii_case("FROM"))
                .map(|w| w[1].trim_matches(|c| matches!(c, '"' | '`' | '[' | ']')));
            let name = match from_tbl {
                Some(tbl) => format!("DELETE FROM {tbl}"),
                None => verb.clone(),
            };
            (name, verb)
        }
        _ => (verb.clone(), verb),
    }
}

pub(super) fn project_markdown_children(
    root: Node<'_>,
    source: &str,
    lines: &[String],
) -> Vec<AstNode> {
    let mut headings: Vec<(usize, AstNode)> = Vec::new();
    let mut fences: Vec<AstNode> = Vec::new();
    collect_markdown_leaves(root, source, lines, &mut headings, &mut fences);

    let total_lines = lines.len().max(1);
    // Compute exact inclusive end_line for each heading (up to the line before the next heading
    // of equal or shallower depth, trimming trailing blank lines).
    for i in 0..headings.len() {
        let level = headings[i].0;
        let next_start = headings[i + 1..]
            .iter()
            .find(|(lvl, _)| *lvl <= level)
            .map(|(_, node)| node.start_line.saturating_sub(1))
            .unwrap_or(total_lines);
        let mut end_line = next_start.max(headings[i].1.start_line);
        while end_line > headings[i].1.start_line
            && lines.get(end_line - 1).is_some_and(|l| l.trim().is_empty())
        {
            end_line -= 1;
        }
        headings[i].1.end_line = end_line;
        headings[i].1.end_col = lines
            .get(end_line.saturating_sub(1))
            .map(|l| l.chars().count())
            .unwrap_or(0);
    }

    // Build nested H1 -> H2 -> H3 hierarchy.
    let mut stack: Vec<(usize, AstNode)> = Vec::new();
    let mut roots: Vec<AstNode> = Vec::new();
    for (level, node) in headings {
        while let Some((top_level, _)) = stack.last() {
            if *top_level >= level {
                if let Some((_, finished)) = stack.pop() {
                    if let Some((_, parent)) = stack.last_mut() {
                        parent.children.push(finished);
                    } else {
                        roots.push(finished);
                    }
                }
            } else {
                break;
            }
        }
        stack.push((level, node));
    }
    while let Some((_, finished)) = stack.pop() {
        if let Some((_, parent)) = stack.last_mut() {
            parent.children.push(finished);
        } else {
            roots.push(finished);
        }
    }

    // Include top-level fenced code blocks for folding (never affects outline symbols).
    roots.extend(fences);
    roots.sort_by_key(|n| (n.start_line, n.start_col));
    roots
}

pub(super) fn collect_markdown_leaves(
    node: Node<'_>,
    source: &str,
    lines: &[String],
    headings: &mut Vec<(usize, AstNode)>,
    fences: &mut Vec<AstNode>,
) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        match child.kind() {
            "atx_heading" => {
                let raw = node_text(child, source).trim();
                let hashes = raw.bytes().take_while(|&b| b == b'#').count().clamp(1, 6);
                let title = raw[hashes..].trim().trim_end_matches('#').trim().to_owned();
                let (sl, sc) = point_to_line_col(child.start_position(), lines);
                let end_col = lines
                    .get(sl.saturating_sub(1))
                    .map(|l| l.chars().count())
                    .unwrap_or(0);
                headings.push((
                    hashes,
                    AstNode {
                        id: 0,
                        kind: AstNodeKind::Heading,
                        name: Some(title),
                        signature: Some(format!("H{hashes}")),
                        start_line: sl,
                        end_line: sl,
                        start_col: sc,
                        end_col,
                        start_byte: child.start_byte(),
                        end_byte: child.end_byte(),
                        children: Vec::new(),
                    },
                ));
            }
            "fenced_code_block" => {
                let mut ast =
                    make_ast_node(child, AstNodeKind::CodeFence, None, None, Vec::new(), lines);
                // Tree-sitter fenced_code_block often ends at col 0 of the line AFTER the closing ```.
                if child.end_position().column == 0 && ast.end_line > ast.start_line {
                    ast.end_line -= 1;
                    ast.end_col = lines
                        .get(ast.end_line.saturating_sub(1))
                        .map(|l| l.chars().count())
                        .unwrap_or(0);
                }
                fences.push(ast);
            }
            _ => {
                if child.child_count() > 0 {
                    collect_markdown_leaves(child, source, lines, headings, fences);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
