use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PathSegment {
    Property(String),
    Index(usize),
    Wildcard,
    RecursiveProperty(String),
}

pub(super) fn parse_json_path(expr: &str) -> Result<Vec<PathSegment>, String> {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return Err("JSONPath expression cannot be empty".to_string());
    }
    let chars: Vec<char> = trimmed.chars().collect();
    let mut i = 0usize;
    if chars[0] == '$' {
        i = 1;
    }

    let mut segments = Vec::new();
    while i < chars.len() {
        if chars[i] == '.' {
            if i + 1 < chars.len() && chars[i + 1] == '.' {
                i += 2;
                let start = i;
                while i < chars.len() && chars[i] != '.' && chars[i] != '[' {
                    i += 1;
                }
                let key: String = chars[start..i].iter().collect();
                if key.is_empty() {
                    return Err("Expected property name after '..'".to_string());
                }
                segments.push(PathSegment::RecursiveProperty(key));
            } else {
                i += 1;
                if i < chars.len() && chars[i] == '*' {
                    segments.push(PathSegment::Wildcard);
                    i += 1;
                    continue;
                }
                let start = i;
                while i < chars.len() && chars[i] != '.' && chars[i] != '[' {
                    i += 1;
                }
                let key: String = chars[start..i].iter().collect();
                if key.is_empty() {
                    return Err("Expected property name after '.'".to_string());
                }
                segments.push(PathSegment::Property(key));
            }
        } else if chars[i] == '[' {
            i += 1;
            let start = i;
            while i < chars.len() && chars[i] != ']' {
                i += 1;
            }
            if i >= chars.len() {
                return Err("Unterminated '[' in JSONPath expression".to_string());
            }
            let inner: String = chars[start..i].iter().collect();
            let inner = inner.trim();
            i += 1; // consume ']'

            if inner == "*" {
                segments.push(PathSegment::Wildcard);
            } else if (inner.starts_with('\'') && inner.ends_with('\''))
                || (inner.starts_with('"') && inner.ends_with('"'))
            {
                if inner.len() < 2 {
                    return Err("Invalid quoted key in JSONPath".to_string());
                }
                segments.push(PathSegment::Property(inner[1..inner.len() - 1].to_string()));
            } else {
                let idx = inner
                    .parse::<usize>()
                    .map_err(|_| format!("Invalid array index '{inner}' in JSONPath"))?;
                segments.push(PathSegment::Index(idx));
            }
        } else if i == 0 {
            // Allow shorthand leading property name without leading '$'
            let start = i;
            while i < chars.len() && chars[i] != '.' && chars[i] != '[' {
                i += 1;
            }
            let key: String = chars[start..i].iter().collect();
            segments.push(PathSegment::Property(key));
        } else {
            return Err(format!(
                "Unexpected character '{}' at offset {i} in JSONPath",
                chars[i]
            ));
        }
    }

    Ok(segments)
}

pub(super) fn format_path_property(parent: &str, key: &str) -> String {
    let simple = !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if simple {
        format!("{parent}.{key}")
    } else {
        format!("{parent}[\"{}\"]", key.replace('"', "\\\""))
    }
}

pub(super) fn collect_recursive_property<'a>(
    value: &'a Value,
    current_path: &str,
    target_key: &str,
    out: &mut Vec<(String, &'a Value)>,
) {
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                let child_path = format_path_property(current_path, k);
                if k == target_key {
                    out.push((child_path.clone(), v));
                }
                collect_recursive_property(v, &child_path, target_key, out);
            }
        }
        Value::Array(items) => {
            for (idx, item) in items.iter().enumerate() {
                let child_path = format!("{current_path}[{idx}]");
                collect_recursive_property(item, &child_path, target_key, out);
            }
        }
        _ => {}
    }
}

pub(super) fn classify_value(value: &Value) -> JsonValueKind {
    match value {
        Value::Object(_) => JsonValueKind::Object,
        Value::Array(_) => JsonValueKind::Array,
        Value::String(_) => JsonValueKind::String,
        Value::Number(_) => JsonValueKind::Number,
        Value::Bool(_) => JsonValueKind::Boolean,
        Value::Null => JsonValueKind::Null,
    }
}

pub(super) fn preview_value(value: &Value, max_chars: usize) -> String {
    let raw = match value {
        Value::Object(map) => format!("{{ {} keys }}", map.len()),
        Value::Array(items) => format!("[ {} items ]", items.len()),
        Value::String(s) => format!("\"{s}\""),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".to_string(),
    };
    if raw.chars().count() <= max_chars {
        raw
    } else {
        let truncated: String = raw.chars().take(max_chars.saturating_sub(3)).collect();
        format!("{truncated}...")
    }
}

pub(super) fn cell_string(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        Value::Array(items) => format!("[{} items]", items.len()),
        Value::Object(map) => format!("{{{} keys}}", map.len()),
    }
}

/// Evaluates a JSONPath query (`$`, `.key`, `['key']`, `[idx]`, `[*]`, `..key`) against JSON/JSONC text.
pub fn query_json_path(text: &str, expr: &str) -> Result<Vec<JsonPathMatch>, String> {
    let root = parse_json_internal(text, true).map_err(|err| {
        format!(
            "JSON parse error at {}:{}: {}",
            err.line, err.column, err.message
        )
    })?;
    let segments = parse_json_path(expr)?;

    let mut current: Vec<(String, &Value)> = vec![("$".to_string(), &root)];

    for seg in segments {
        let mut next: Vec<(String, &Value)> = Vec::new();
        for (path, val) in current {
            match &seg {
                PathSegment::Property(key) => {
                    if let Value::Object(map) = val
                        && let Some(found) = map.get(key)
                    {
                        next.push((format_path_property(&path, key), found));
                    }
                }
                PathSegment::Index(idx) => {
                    if let Value::Array(items) = val
                        && let Some(found) = items.get(*idx)
                    {
                        next.push((format!("{path}[{idx}]"), found));
                    }
                }
                PathSegment::Wildcard => match val {
                    Value::Array(items) => {
                        for (idx, item) in items.iter().enumerate() {
                            next.push((format!("{path}[{idx}]"), item));
                        }
                    }
                    Value::Object(map) => {
                        for (k, v) in map {
                            next.push((format_path_property(&path, k), v));
                        }
                    }
                    _ => {}
                },
                PathSegment::RecursiveProperty(key) => {
                    collect_recursive_property(val, &path, key, &mut next);
                }
            }
        }
        current = next;
    }

    Ok(current
        .into_iter()
        .map(|(path, val)| JsonPathMatch {
            path,
            value_preview: preview_value(val, 120),
            value_kind: classify_value(val),
            value: val.clone(),
        })
        .collect())
}

pub(super) fn flatten_recursive(
    value: &Value,
    path: String,
    key: String,
    depth: usize,
    max_nodes: usize,
    out: &mut Vec<JsonTreeNode>,
) {
    if out.len() >= max_nodes {
        return;
    }
    let child_count = match value {
        Value::Object(map) => map.len(),
        Value::Array(items) => items.len(),
        _ => 0,
    };
    out.push(JsonTreeNode {
        path: path.clone(),
        key,
        depth,
        kind: classify_value(value),
        value_preview: preview_value(value, 96),
        child_count,
    });

    match value {
        Value::Object(map) => {
            for (k, v) in map {
                if out.len() >= max_nodes {
                    break;
                }
                let child_path = format_path_property(&path, k);
                flatten_recursive(v, child_path, k.clone(), depth + 1, max_nodes, out);
            }
        }
        Value::Array(items) => {
            for (idx, item) in items.iter().enumerate() {
                if out.len() >= max_nodes {
                    break;
                }
                let child_path = format!("{path}[{idx}]");
                flatten_recursive(
                    item,
                    child_path,
                    format!("[{idx}]"),
                    depth + 1,
                    max_nodes,
                    out,
                );
            }
        }
        _ => {}
    }
}

/// Flattens a JSON/JSONC document into a bounded depth-first `Vec<JsonTreeNode>` for UI tree views.
pub fn flatten_json_tree(
    text: &str,
    max_nodes: usize,
) -> Result<Vec<JsonTreeNode>, JsonValidationError> {
    let root = parse_json_internal(text, true)?;
    let limit = max_nodes.max(1);
    let mut out = Vec::new();
    flatten_recursive(&root, "$".to_string(), "$".to_string(), 0, limit, &mut out);
    Ok(out)
}

/// Extracts a JSON array into columnar table data suitable for GuiExpert Table (`<dc-data-grid>`).
///
/// If `array_path` is `None`, inspects the root value when it is an array, or the first top-level
/// array property in a root object. Returns `Ok(None)` if no array is found.
pub fn extract_json_table(
    text: &str,
    array_path: Option<&str>,
    max_rows: usize,
) -> Result<Option<JsonTableData>, JsonValidationError> {
    let root = parse_json_internal(text, true)?;
    let (source_path, array_items): (String, Vec<Value>) = if let Some(path_expr) = array_path {
        let matches = query_json_path(text, path_expr).map_err(|message| JsonValidationError {
            line: 1,
            column: 1,
            message,
        })?;
        if let Some(first) = matches.into_iter().next() {
            if let Value::Array(items) = first.value {
                (first.path, items)
            } else {
                return Ok(None);
            }
        } else {
            return Ok(None);
        }
    } else {
        match root {
            Value::Array(items) => ("$".to_string(), items),
            Value::Object(map) => {
                let mut found: Option<(String, Vec<Value>)> = None;
                for (k, v) in map {
                    if let Value::Array(items) = v {
                        found = Some((format_path_property("$", &k), items));
                        break;
                    }
                }
                match found {
                    Some(pair) => pair,
                    None => return Ok(None),
                }
            }
            _ => return Ok(None),
        }
    };

    let total_rows = array_items.len();
    let limit = max_rows.max(1);
    let truncated = total_rows > limit;
    let slice = &array_items[..total_rows.min(limit)];

    let has_objects = slice.iter().any(Value::is_object);
    if !has_objects {
        let columns = vec!["index".to_string(), "value".to_string()];
        let rows = slice
            .iter()
            .enumerate()
            .map(|(idx, item)| vec![idx.to_string(), cell_string(item)])
            .collect();
        return Ok(Some(JsonTableData {
            source_path,
            columns,
            rows,
            total_rows,
            truncated,
        }));
    }

    let mut columns: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for item in slice {
        if let Value::Object(map) = item {
            for key in map.keys() {
                if seen.insert(key.clone()) {
                    columns.push(key.clone());
                }
            }
        }
    }

    let rows: Vec<Vec<String>> = slice
        .iter()
        .map(|item| match item {
            Value::Object(map) => columns
                .iter()
                .map(|col| map.get(col).map(cell_string).unwrap_or_default())
                .collect(),
            other => {
                let mut row = vec![String::new(); columns.len()];
                if let Some(first) = row.first_mut() {
                    *first = cell_string(other);
                }
                row
            }
        })
        .collect();

    Ok(Some(JsonTableData {
        source_path,
        columns,
        rows,
        total_rows,
        truncated,
    }))
}
