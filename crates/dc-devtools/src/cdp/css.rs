use super::CdpSessionState;
use super::dom::format_dom_selector_summary;
use crate::models::{
    CssBoxEdges, CssBoxModel, CssComputedStyleEntry, CssMatchedRule, CssNodeInspection,
    CssPropertyEntry,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::Value;
use std::collections::HashMap;

impl CdpSessionState {
    pub(super) fn handle_css_matched_styles(
        &mut self,
        result: &Value,
        command_params: Option<&Value>,
    ) -> DcResult<()> {
        let node_id = command_params
            .and_then(|p| p.get("nodeId"))
            .and_then(Value::as_u64)
            .or_else(|| result.get("nodeId").and_then(Value::as_u64))
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    "CSS.getMatchedStylesForNode missing nodeId",
                )
            })?;

        let mut rules: Vec<CssMatchedRule> = Vec::new();

        if let Some(inline_style) = result.get("inlineStyle") {
            let props = parse_css_properties(inline_style);
            if !props.is_empty() {
                rules.push(CssMatchedRule {
                    selector: "element.style".to_owned(),
                    origin: "inline".to_owned(),
                    specificity: [u32::MAX, 0, 0],
                    source_url: None,
                    line_number: None,
                    properties: props,
                });
            }
        }

        if let Some(matched) = result.get("matchedCSSRules").and_then(Value::as_array) {
            for item in matched {
                let Some(rule) = item.get("rule") else {
                    continue;
                };
                let selector = rule
                    .get("selectorList")
                    .and_then(|sl| sl.get("text"))
                    .and_then(Value::as_str)
                    .unwrap_or("*")
                    .to_owned();
                let origin = rule
                    .get("origin")
                    .and_then(Value::as_str)
                    .unwrap_or("regular")
                    .to_owned();
                let source_url = rule
                    .get("sourceURL")
                    .or_else(|| rule.get("styleSheetId"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                let line_number = rule
                    .get("style")
                    .and_then(|st| st.get("range"))
                    .and_then(|r| r.get("startLine"))
                    .and_then(Value::as_u64)
                    .map(|l| (l + 1) as u32);
                let properties = rule
                    .get("style")
                    .map(parse_css_properties)
                    .unwrap_or_default();
                let specificity = compute_css_specificity(&selector);
                rules.push(CssMatchedRule {
                    selector,
                    origin,
                    specificity,
                    source_url,
                    line_number,
                    properties,
                });
            }
        }

        // Order matched rules from highest cascade priority to lowest (inline -> specificity desc -> later rule first).
        let mut with_order: Vec<(usize, CssMatchedRule)> = rules.into_iter().enumerate().collect();
        with_order.sort_by(|(idx_a, a), (idx_b, b)| {
            let rank_a = rule_origin_rank(&a.origin);
            let rank_b = rule_origin_rank(&b.origin);
            rank_b
                .cmp(&rank_a)
                .then_with(|| b.specificity.cmp(&a.specificity))
                .then_with(|| idx_b.cmp(idx_a))
        });
        let mut sorted_rules: Vec<CssMatchedRule> =
            with_order.into_iter().map(|(_, r)| r).collect();
        mark_overridden_properties(&mut sorted_rules);

        let selector_summary = self
            .find_dom_node(node_id)
            .map(format_dom_selector_summary)
            .unwrap_or_else(|| format!("node#{node_id}"));

        let entry = self
            .css_inspections
            .entry(node_id)
            .or_insert_with(|| CssNodeInspection {
                node_id,
                selector_summary: selector_summary.clone(),
                matched_rules: Vec::new(),
                computed_styles: Vec::new(),
                box_model: CssBoxModel::default(),
            });
        entry.selector_summary = selector_summary;
        entry.matched_rules = sorted_rules;
        Ok(())
    }

    pub(super) fn handle_css_computed_styles(
        &mut self,
        result: &Value,
        command_params: Option<&Value>,
    ) -> DcResult<()> {
        let node_id = command_params
            .and_then(|p| p.get("nodeId"))
            .and_then(Value::as_u64)
            .or_else(|| result.get("nodeId").and_then(Value::as_u64))
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    "CSS.getComputedStyleForNode missing nodeId",
                )
            })?;

        let mut computed_styles = result
            .get("computedStyle")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        let name = item.get("name").and_then(Value::as_str)?.to_owned();
                        let value = item.get("value").and_then(Value::as_str)?.to_owned();
                        Some(CssComputedStyleEntry { name, value })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        computed_styles.sort_by(|a, b| a.name.cmp(&b.name));

        let derived_box = derive_box_model_from_computed(&computed_styles);
        let selector_summary = self
            .find_dom_node(node_id)
            .map(format_dom_selector_summary)
            .unwrap_or_else(|| format!("node#{node_id}"));

        let entry = self
            .css_inspections
            .entry(node_id)
            .or_insert_with(|| CssNodeInspection {
                node_id,
                selector_summary: selector_summary.clone(),
                matched_rules: Vec::new(),
                computed_styles: Vec::new(),
                box_model: CssBoxModel::default(),
            });
        entry.selector_summary = selector_summary;
        entry.computed_styles = computed_styles;
        if entry.box_model.content_width == 0.0 && entry.box_model.content_height == 0.0 {
            entry.box_model = derived_box;
        }
        Ok(())
    }

    pub(super) fn handle_dom_box_model(
        &mut self,
        result: &Value,
        command_params: Option<&Value>,
    ) -> DcResult<()> {
        let node_id = command_params
            .and_then(|p| p.get("nodeId"))
            .and_then(Value::as_u64)
            .or_else(|| result.get("nodeId").and_then(Value::as_u64))
            .ok_or_else(|| {
                DcError::new(DcErrorCode::InvalidInput, "DOM.getBoxModel missing nodeId")
            })?;
        let Some(model) = result.get("model") else {
            return Ok(());
        };
        let content = parse_quad(model.get("content"));
        let padding = parse_quad(model.get("padding"));
        let border = parse_quad(model.get("border"));
        let margin = parse_quad(model.get("margin"));

        let box_model = CssBoxModel {
            content_width: (content.right - content.left).max(0.0),
            content_height: (content.bottom - content.top).max(0.0),
            padding: quad_diff(padding, content),
            border: quad_diff(border, padding),
            margin: quad_diff(margin, border),
        };

        let selector_summary = self
            .find_dom_node(node_id)
            .map(format_dom_selector_summary)
            .unwrap_or_else(|| format!("node#{node_id}"));

        let entry = self
            .css_inspections
            .entry(node_id)
            .or_insert_with(|| CssNodeInspection {
                node_id,
                selector_summary: selector_summary.clone(),
                matched_rules: Vec::new(),
                computed_styles: Vec::new(),
                box_model,
            });
        entry.selector_summary = selector_summary;
        entry.box_model = box_model;
        Ok(())
    }
}

fn parse_css_properties(style_obj: &Value) -> Vec<CssPropertyEntry> {
    let Some(props) = style_obj.get("cssProperties").and_then(Value::as_array) else {
        return Vec::new();
    };
    props
        .iter()
        .filter_map(|prop| {
            let name = prop.get("name").and_then(Value::as_str)?.trim().to_owned();
            if name.is_empty() {
                return None;
            }
            let value = prop.get("value").and_then(Value::as_str)?.trim().to_owned();
            let important = prop
                .get("important")
                .and_then(Value::as_bool)
                .unwrap_or(false)
                || value.to_ascii_lowercase().contains("!important");
            let variable_ref = extract_css_var_ref(&value);
            Some(CssPropertyEntry {
                name,
                value,
                important,
                overridden: false,
                variable_ref,
            })
        })
        .collect()
}

fn extract_css_var_ref(value: &str) -> Option<String> {
    let start = value.find("var(")? + 4;
    let rest = &value[start..];
    let end = rest.find([',', ')'])?;
    let name = rest[..end].trim();
    if name.starts_with("--") {
        Some(name.to_owned())
    } else {
        None
    }
}

fn rule_origin_rank(origin: &str) -> u8 {
    match origin {
        "inline" => 4,
        "inspector" => 3,
        "regular" => 2,
        "injected" => 1,
        _ => 0,
    }
}

/// Computes CSS selector specificity `[id, class_or_attr_or_pseudoclass, element]`
/// taking the highest-specificity selector in a comma-separated selector list.
#[must_use]
pub fn compute_css_specificity(selector_list: &str) -> [u32; 3] {
    selector_list
        .split(',')
        .map(compute_single_selector_specificity)
        .max()
        .unwrap_or([0, 0, 0])
}

fn compute_single_selector_specificity(selector: &str) -> [u32; 3] {
    let bytes = selector.as_bytes();
    let mut ids = 0u32;
    let mut classes = 0u32;
    let mut elements = 0u32;
    let mut i = 0;

    while i < bytes.len() {
        match bytes[i] {
            b'#' => {
                ids += 1;
                i = advance_ident(bytes, i + 1);
            }
            b'.' => {
                classes += 1;
                i = advance_ident(bytes, i + 1);
            }
            b'[' => {
                classes += 1;
                i += 1;
                while i < bytes.len() && bytes[i] != b']' {
                    i += 1;
                }
                if i < bytes.len() {
                    i += 1;
                }
            }
            b':' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b':' {
                    elements += 1;
                    i = advance_ident(bytes, i + 2);
                } else {
                    classes += 1;
                    i = advance_ident(bytes, i + 1);
                }
            }
            b'*' | b'>' | b'+' | b'~' | b' ' | b'\t' | b'\n' | b'\r' | b'(' | b')' => {
                i += 1;
            }
            b if b.is_ascii_alphabetic() || b == b'_' || b == b'-' => {
                elements += 1;
                i = advance_ident(bytes, i + 1);
            }
            _ => {
                i += 1;
            }
        }
    }

    [ids, classes, elements]
}

fn advance_ident(bytes: &[u8], mut idx: usize) -> usize {
    while idx < bytes.len()
        && (bytes[idx].is_ascii_alphanumeric() || bytes[idx] == b'-' || bytes[idx] == b'_')
    {
        idx += 1;
    }
    idx
}

/// Marks declarations in lower-priority rules as `overridden = true` when a higher-priority
/// declaration already sets the same property name (honoring `!important` overrides).
fn mark_overridden_properties(rules: &mut [CssMatchedRule]) {
    let mut winners: HashMap<String, (bool, usize, usize)> = HashMap::new();

    for (rule_idx, rule) in rules.iter().enumerate() {
        // Within a single rule, later declarations override earlier ones with equal importance.
        for (prop_idx, prop) in rule.properties.iter().enumerate() {
            let key = prop.name.to_ascii_lowercase();
            let replace = match winners.get(&key) {
                None => true,
                Some(&(win_imp, win_rule, _)) => {
                    if prop.important && !win_imp {
                        true
                    } else if !prop.important && win_imp {
                        false
                    } else {
                        // Same importance: rules are ordered highest cascade priority first,
                        // but within the SAME rule, later declaration wins.
                        rule_idx == win_rule
                    }
                }
            };
            if replace {
                winners.insert(key, (prop.important, rule_idx, prop_idx));
            }
        }
    }

    for (rule_idx, rule) in rules.iter_mut().enumerate() {
        for (prop_idx, prop) in rule.properties.iter_mut().enumerate() {
            let key = prop.name.to_ascii_lowercase();
            if let Some(&(_, win_rule, win_prop)) = winners.get(&key) {
                prop.overridden = !(win_rule == rule_idx && win_prop == prop_idx);
            }
        }
    }
}

fn derive_box_model_from_computed(computed: &[CssComputedStyleEntry]) -> CssBoxModel {
    let px = |name: &str| -> f64 {
        computed
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(name))
            .and_then(|e| {
                e.value
                    .strip_suffix("px")
                    .unwrap_or(&e.value)
                    .parse::<f64>()
                    .ok()
            })
            .filter(|v| v.is_finite())
            .unwrap_or(0.0)
    };
    CssBoxModel {
        content_width: px("width").max(0.0),
        content_height: px("height").max(0.0),
        padding: CssBoxEdges {
            top: px("padding-top"),
            right: px("padding-right"),
            bottom: px("padding-bottom"),
            left: px("padding-left"),
        },
        border: CssBoxEdges {
            top: px("border-top-width"),
            right: px("border-right-width"),
            bottom: px("border-bottom-width"),
            left: px("border-left-width"),
        },
        margin: CssBoxEdges {
            top: px("margin-top"),
            right: px("margin-right"),
            bottom: px("margin-bottom"),
            left: px("margin-left"),
        },
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct RectBounds {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

fn parse_quad(val: Option<&Value>) -> RectBounds {
    let Some(arr) = val.and_then(Value::as_array) else {
        return RectBounds::default();
    };
    if arr.len() < 8 {
        return RectBounds::default();
    }
    let coords: Vec<f64> = arr.iter().take(8).filter_map(Value::as_f64).collect();
    if coords.len() < 8 {
        return RectBounds::default();
    }
    let xs = [coords[0], coords[2], coords[4], coords[6]];
    let ys = [coords[1], coords[3], coords[5], coords[7]];
    let left = xs.into_iter().fold(f64::INFINITY, f64::min);
    let right = xs.into_iter().fold(f64::NEG_INFINITY, f64::max);
    let top = ys.into_iter().fold(f64::INFINITY, f64::min);
    let bottom = ys.into_iter().fold(f64::NEG_INFINITY, f64::max);
    RectBounds {
        left,
        top,
        right,
        bottom,
    }
}

fn quad_diff(outer: RectBounds, inner: RectBounds) -> CssBoxEdges {
    CssBoxEdges {
        top: (inner.top - outer.top).max(0.0),
        right: (outer.right - inner.right).max(0.0),
        bottom: (outer.bottom - inner.bottom).max(0.0),
        left: (inner.left - outer.left).max(0.0),
    }
}
