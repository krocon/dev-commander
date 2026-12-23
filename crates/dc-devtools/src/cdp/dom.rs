use super::CdpSessionState;
use crate::models::DomNodeSnapshot;
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::Value;
use std::collections::BTreeMap;

const MAX_DOM_DEPTH: usize = 128;

impl CdpSessionState {
    pub(super) fn handle_dom_get_document(&mut self, result: &Value) -> DcResult<()> {
        let root_val = result.get("root").ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                "DOM.getDocument result missing root node",
            )
        })?;
        let root = parse_dom_node(root_val, 0)?;
        self.dom_document = Some(root);
        Ok(())
    }
}

fn parse_dom_node(val: &Value, depth: usize) -> DcResult<DomNodeSnapshot> {
    if depth > MAX_DOM_DEPTH {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "DOM snapshot exceeded maximum nesting depth",
        ));
    }
    let node_id = val.get("nodeId").and_then(Value::as_u64).unwrap_or(0);
    let node_type = val.get("nodeType").and_then(Value::as_u64).unwrap_or(1) as u16;
    let node_name = val
        .get("nodeName")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let local_name = val
        .get("localName")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let node_value = val
        .get("nodeValue")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();

    let mut attributes = BTreeMap::new();
    if let Some(attr_arr) = val.get("attributes").and_then(Value::as_array) {
        for pair in attr_arr.as_chunks::<2>().0 {
            if let (Some(k), Some(v)) = (pair[0].as_str(), pair[1].as_str()) {
                attributes.insert(k.to_owned(), v.to_owned());
            }
        }
    }

    let mut children = Vec::new();
    if let Some(child_arr) = val.get("children").and_then(Value::as_array) {
        children.reserve(child_arr.len());
        for child in child_arr {
            children.push(parse_dom_node(child, depth + 1)?);
        }
    }

    Ok(DomNodeSnapshot {
        node_id,
        node_type,
        node_name,
        local_name,
        node_value,
        attributes,
        children,
    })
}

pub(super) fn find_dom_node_recursive(
    node: &DomNodeSnapshot,
    target_id: u64,
) -> Option<&DomNodeSnapshot> {
    if node.node_id == target_id {
        return Some(node);
    }
    for child in &node.children {
        if let Some(found) = find_dom_node_recursive(child, target_id) {
            return Some(found);
        }
    }
    None
}

pub(super) fn search_dom_nodes_recursive<'a>(
    node: &'a DomNodeSnapshot,
    query: &str,
    out: &mut Vec<&'a DomNodeSnapshot>,
) {
    let matched = if let Some(id_query) = query.strip_prefix('#') {
        node.attributes
            .get("id")
            .is_some_and(|v| v.eq_ignore_ascii_case(id_query))
    } else if let Some(class_query) = query.strip_prefix('.') {
        node.attributes.get("class").is_some_and(|cls| {
            cls.split_whitespace()
                .any(|c| c.eq_ignore_ascii_case(class_query))
        })
    } else {
        let lower = query.to_ascii_lowercase();
        node.local_name.to_ascii_lowercase().contains(&lower)
            || node.node_name.to_ascii_lowercase().contains(&lower)
            || node.node_value.to_ascii_lowercase().contains(&lower)
    };
    if matched {
        out.push(node);
    }
    for child in &node.children {
        search_dom_nodes_recursive(child, query, out);
    }
}

pub(super) fn format_dom_selector_summary(node: &DomNodeSnapshot) -> String {
    let mut out = if node.local_name.is_empty() {
        node.node_name.to_ascii_lowercase()
    } else {
        node.local_name.clone()
    };
    if let Some(id) = node.attributes.get("id")
        && !id.is_empty()
    {
        out.push('#');
        out.push_str(id);
    }
    if let Some(classes) = node.attributes.get("class") {
        for cls in classes.split_whitespace() {
            out.push('.');
            out.push_str(cls);
        }
    }
    out
}
