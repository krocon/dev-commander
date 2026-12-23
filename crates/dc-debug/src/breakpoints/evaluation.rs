use crate::models::DebugVariable;
use serde_json::Value;
use std::collections::BTreeMap;

/// Evaluates standard DAP / Visual Studio hit-count expressions against `hit_count`.
///
/// Supported forms: `"5"`, `"== 5"`, `"!= 5"`, `"> 5"`, `">= 5"`, `"< 5"`, `"<= 5"`, `"% 5"`.
pub fn matches_hit_condition(hit_condition: &str, hit_count: u64) -> bool {
    let trimmed = hit_condition.trim();
    if trimmed.is_empty() {
        return true;
    }

    if let Some(rest) = trimmed.strip_prefix(">=") {
        return rest
            .trim()
            .parse::<u64>()
            .is_ok_and(|target| hit_count >= target);
    }
    if let Some(rest) = trimmed.strip_prefix("<=") {
        return rest
            .trim()
            .parse::<u64>()
            .is_ok_and(|target| hit_count <= target);
    }
    if let Some(rest) = trimmed.strip_prefix("==") {
        return rest
            .trim()
            .parse::<u64>()
            .is_ok_and(|target| hit_count == target);
    }
    if let Some(rest) = trimmed.strip_prefix("!=") {
        return rest
            .trim()
            .parse::<u64>()
            .is_ok_and(|target| hit_count != target);
    }
    if let Some(rest) = trimmed.strip_prefix('>') {
        return rest
            .trim()
            .parse::<u64>()
            .is_ok_and(|target| hit_count > target);
    }
    if let Some(rest) = trimmed.strip_prefix('<') {
        return rest
            .trim()
            .parse::<u64>()
            .is_ok_and(|target| hit_count < target);
    }
    if let Some(rest) = trimmed.strip_prefix('%') {
        return rest.trim().parse::<u64>().is_ok_and(|modulus| {
            modulus > 0 && hit_count > 0 && hit_count.is_multiple_of(modulus)
        });
    }

    trimmed
        .parse::<u64>()
        .is_ok_and(|target| hit_count == target)
}

/// Interpolates `{expr}` placeholders inside a logpoint template using `vars`.
///
/// Supports direct dotted keys (e.g. `vars["user.name"]`), nested JSON object values
/// (e.g. `vars["user"] = "{\"name\":\"Ada\"}"`), and escaped braces (`{{` -> `{`, `}}` -> `}`).
/// Placeholders not found in `vars` are preserved verbatim as `{expr}`.
pub fn interpolate_logpoint(template: &str, vars: &BTreeMap<String, String>) -> String {
    let mut out = String::with_capacity(template.len());
    let mut chars = template.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '{' {
            if chars.peek() == Some(&'{') {
                let _ = chars.next();
                out.push('{');
                continue;
            }

            let mut expr = String::new();
            let mut closed = false;
            for inner in chars.by_ref() {
                if inner == '}' {
                    closed = true;
                    break;
                }
                expr.push(inner);
            }

            if !closed {
                out.push('{');
                out.push_str(&expr);
                break;
            }

            let key = expr.trim();
            if let Some(value) = resolve_logpoint_variable(key, vars) {
                out.push_str(&value);
            } else {
                out.push('{');
                out.push_str(&expr);
                out.push('}');
            }
        } else if ch == '}' && chars.peek() == Some(&'}') {
            let _ = chars.next();
            out.push('}');
        } else {
            out.push(ch);
        }
    }

    out
}

fn resolve_logpoint_variable(key: &str, vars: &BTreeMap<String, String>) -> Option<String> {
    if let Some(direct) = vars.get(key) {
        return Some(direct.clone());
    }

    let (root, path) = key.split_once('.')?;
    let root_raw = vars.get(root)?;
    let parsed: Value = serde_json::from_str(root_raw).ok()?;
    let mut cursor = &parsed;
    for segment in path.split('.') {
        if let Ok(index) = segment.parse::<usize>() {
            cursor = cursor.get(index)?;
        } else {
            cursor = cursor.get(segment)?;
        }
    }

    match cursor {
        Value::String(s) => Some(s.clone()),
        Value::Null => Some("null".to_owned()),
        other => Some(other.to_string()),
    }
}

/// Convenience helper that builds a lookup map from [`DebugVariable`]s and calls [`interpolate_logpoint`].
pub fn interpolate_logpoint_from_variables(template: &str, variables: &[DebugVariable]) -> String {
    let mut map = BTreeMap::new();
    for var in variables {
        map.insert(var.name.clone(), var.value.clone());
        if let Some(ref eval_name) = var.evaluate_name {
            map.insert(eval_name.clone(), var.value.clone());
        }
    }
    interpolate_logpoint(template, &map)
}
