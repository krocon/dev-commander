//! Structured JSON & JSONC engine for Dev Commander Super-Editor.
//!
//! Provides line-preserving JSONC comment/trailing-comma preprocessing, exact line/column
//! validation, formatting (`Pretty` / `Minify` / `SortKeys`), JSONPath evaluation,
//! bounded tree flattening, columnar array extraction for GuiExpert Table, and built-in
//! schema completion hints for common project configs (`package.json`, `tsconfig.json`,
//! `tauri.conf.json`).

use serde::{Deserialize, Serialize};
use serde_json::ser::PrettyFormatter;
use serde_json::{Map, Serializer, Value};
use std::collections::{BTreeMap, HashSet};

/// Formatting mode for JSON documents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JsonFormatMode {
    Pretty,
    Minify,
    SortKeys,
}

/// Exact 1-based line and column diagnostic for JSON/JSONC syntax errors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JsonValidationError {
    pub line: usize,
    pub column: usize,
    pub message: String,
}

/// Validation result for a JSON or JSONC document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JsonValidationResult {
    pub valid: bool,
    pub errors: Vec<JsonValidationError>,
}

/// Coarse JSON value kind for tree and query inspection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JsonValueKind {
    Object,
    Array,
    String,
    Number,
    Boolean,
    Null,
}

/// A single node in a flattened JSON tree representation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JsonTreeNode {
    pub path: String,
    pub key: String,
    pub depth: usize,
    pub kind: JsonValueKind,
    pub value_preview: String,
    pub child_count: usize,
}

/// Tabular projection of a JSON array for high-volume virtualized grids (GuiExpert Table).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JsonTableData {
    pub source_path: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub total_rows: usize,
    pub truncated: bool,
}

/// Match returned by `query_json_path`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JsonPathMatch {
    pub path: String,
    pub value_preview: String,
    pub value_kind: JsonValueKind,
    pub value: Value,
}

/// Schema completion hint for known JSON config files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JsonSchemaHint {
    pub key: String,
    pub value_type: String,
    pub description: String,
    pub insert_snippet: String,
}

/// Strips `//` and `/* ... */` JSONC comments while preserving `\n` characters so
/// downstream parser error line/column coordinates remain aligned with the original input.
pub fn strip_jsonc_comments(input: &str) -> Result<String, JsonValidationError> {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let mut line = 1usize;
    let mut col = 1usize;
    let mut in_string = false;
    let mut escaped = false;

    while i < chars.len() {
        let ch = chars[i];
        if in_string {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            if ch == '\n' {
                line += 1;
                col = 1;
            } else {
                col += 1;
            }
            i += 1;
            continue;
        }

        if ch == '"' {
            in_string = true;
            out.push(ch);
            col += 1;
            i += 1;
            continue;
        }

        if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
            out.push(' ');
            out.push(' ');
            i += 2;
            col += 2;
            while i < chars.len() && chars[i] != '\n' {
                if chars[i] == '\r' {
                    out.push('\r');
                } else {
                    out.push(' ');
                }
                i += 1;
                col += 1;
            }
            continue;
        }

        if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
            let start_line = line;
            let start_col = col;
            out.push(' ');
            out.push(' ');
            i += 2;
            col += 2;
            let mut closed = false;
            while i < chars.len() {
                if chars[i] == '*' && i + 1 < chars.len() && chars[i + 1] == '/' {
                    out.push(' ');
                    out.push(' ');
                    i += 2;
                    col += 2;
                    closed = true;
                    break;
                }
                let c = chars[i];
                if c == '\n' {
                    out.push('\n');
                    line += 1;
                    col = 1;
                } else if c == '\r' {
                    out.push('\r');
                    col += 1;
                } else {
                    out.push(' ');
                    col += 1;
                }
                i += 1;
            }
            if !closed {
                return Err(JsonValidationError {
                    line: start_line,
                    column: start_col,
                    message: "Unterminated block comment".to_string(),
                });
            }
            continue;
        }

        out.push(ch);
        if ch == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
        i += 1;
    }

    Ok(out)
}

/// Replaces trailing commas before `}` or `]` with spaces (preserving line/column offsets).
fn strip_trailing_commas(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = chars.clone();
    let mut in_string = false;
    let mut escaped = false;

    for i in 0..chars.len() {
        let ch = chars[i];
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }

        if ch == '"' {
            in_string = true;
            continue;
        }

        if ch == ',' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j < chars.len() && (chars[j] == '}' || chars[j] == ']') {
                out[i] = ' ';
            }
        }
    }

    out.into_iter().collect()
}

fn parse_json_internal(input: &str, allow_jsonc: bool) -> Result<Value, JsonValidationError> {
    let prepared = if allow_jsonc {
        let without_comments = strip_jsonc_comments(input)?;
        strip_trailing_commas(&without_comments)
    } else {
        input.to_string()
    };

    serde_json::from_str::<Value>(&prepared).map_err(|err| JsonValidationError {
        line: err.line(),
        column: err.column(),
        message: err.to_string(),
    })
}

/// Validates JSON (or JSONC with comments and trailing commas when `allow_jsonc` is `true`).
pub fn validate_json(input: &str, allow_jsonc: bool) -> JsonValidationResult {
    match parse_json_internal(input, allow_jsonc) {
        Ok(_) => JsonValidationResult {
            valid: true,
            errors: Vec::new(),
        },
        Err(err) => JsonValidationResult {
            valid: false,
            errors: vec![err],
        },
    }
}

fn sort_json_value_keys(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let sorted: BTreeMap<String, Value> = map
                .into_iter()
                .map(|(k, v)| (k, sort_json_value_keys(v)))
                .collect();
            let mut out = Map::with_capacity(sorted.len());
            for (k, v) in sorted {
                out.insert(k, v);
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.into_iter().map(sort_json_value_keys).collect()),
        other => other,
    }
}

fn serialize_pretty(value: &Value, indent_spaces: usize) -> Result<String, JsonValidationError> {
    let spaces = indent_spaces.clamp(1, 8);
    let indent_bytes = vec![b' '; spaces];
    let formatter = PrettyFormatter::with_indent(&indent_bytes);
    let mut buf = Vec::new();
    let mut serializer = Serializer::with_formatter(&mut buf, formatter);
    value
        .serialize(&mut serializer)
        .map_err(|err| JsonValidationError {
            line: 1,
            column: 1,
            message: err.to_string(),
        })?;
    String::from_utf8(buf).map_err(|err| JsonValidationError {
        line: 1,
        column: 1,
        message: err.to_string(),
    })
}

/// Formats JSON or JSONC according to `mode` (`Pretty`, `Minify`, or `SortKeys`).
pub fn format_json(
    input: &str,
    mode: JsonFormatMode,
    indent_spaces: usize,
    allow_jsonc: bool,
) -> Result<String, JsonValidationError> {
    let parsed = parse_json_internal(input, allow_jsonc)?;
    match mode {
        JsonFormatMode::Pretty => serialize_pretty(&parsed, indent_spaces),
        JsonFormatMode::Minify => {
            serde_json::to_string(&parsed).map_err(|err| JsonValidationError {
                line: 1,
                column: 1,
                message: err.to_string(),
            })
        }
        JsonFormatMode::SortKeys => {
            let sorted = sort_json_value_keys(parsed);
            serialize_pretty(&sorted, indent_spaces)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PathSegment {
    Property(String),
    Index(usize),
    Wildcard,
    RecursiveProperty(String),
}

fn parse_json_path(expr: &str) -> Result<Vec<PathSegment>, String> {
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

fn format_path_property(parent: &str, key: &str) -> String {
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

fn collect_recursive_property<'a>(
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

fn classify_value(value: &Value) -> JsonValueKind {
    match value {
        Value::Object(_) => JsonValueKind::Object,
        Value::Array(_) => JsonValueKind::Array,
        Value::String(_) => JsonValueKind::String,
        Value::Number(_) => JsonValueKind::Number,
        Value::Bool(_) => JsonValueKind::Boolean,
        Value::Null => JsonValueKind::Null,
    }
}

fn preview_value(value: &Value, max_chars: usize) -> String {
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

fn cell_string(value: &Value) -> String {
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

fn flatten_recursive(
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

fn hint(key: &str, value_type: &str, description: &str, insert_snippet: &str) -> JsonSchemaHint {
    JsonSchemaHint {
        key: key.to_string(),
        value_type: value_type.to_string(),
        description: description.to_string(),
        insert_snippet: insert_snippet.to_string(),
    }
}

/// Returns built-in JSON Schema completion hints for `package.json`, `tsconfig.json`, and `tauri.conf.json`.
pub fn json_schema_hints(file_name: &str, path_prefix: &str) -> Vec<JsonSchemaHint> {
    let base = file_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(file_name)
        .to_ascii_lowercase();
    let prefix = path_prefix.trim();

    if base == "package.json" {
        if prefix == "$.scripts" || prefix == "scripts" {
            return vec![
                hint(
                    "dev",
                    "string",
                    "Start local development server",
                    "\"dev\": \"vite\"",
                ),
                hint(
                    "build",
                    "string",
                    "Build production bundle",
                    "\"build\": \"tsc && vite build\"",
                ),
                hint(
                    "test",
                    "string",
                    "Run test suite",
                    "\"test\": \"vitest run\"",
                ),
                hint("lint", "string", "Run linter", "\"lint\": \"eslint .\""),
            ];
        }
        return vec![
            hint(
                "name",
                "string",
                "Package name in npm registry",
                "\"name\": \"my-app\"",
            ),
            hint(
                "version",
                "string",
                "Semantic version (semver)",
                "\"version\": \"0.1.0\"",
            ),
            hint(
                "private",
                "boolean",
                "Prevent accidental npm publish",
                "\"private\": true",
            ),
            hint(
                "type",
                "\"module\" | \"commonjs\"",
                "Module resolution format",
                "\"type\": \"module\"",
            ),
            hint(
                "scripts",
                "object",
                "Lifecycle & custom pnpm/npm scripts",
                "\"scripts\": {\n  \"build\": \"\"\n}",
            ),
            hint(
                "dependencies",
                "object",
                "Production runtime dependencies",
                "\"dependencies\": {}",
            ),
            hint(
                "devDependencies",
                "object",
                "Development & build dependencies",
                "\"devDependencies\": {}",
            ),
            hint(
                "exports",
                "object",
                "Package subpath exports map",
                "\"exports\": {\n  \".\": \"./src/index.ts\"\n}",
            ),
            hint(
                "engines",
                "object",
                "Supported Node/pnpm version ranges",
                "\"engines\": {\n  \"node\": \">=22.0.0\"\n}",
            ),
        ];
    }

    if base == "tsconfig.json" || base.starts_with("tsconfig.") && base.ends_with(".json") {
        if prefix == "$.compilerOptions" || prefix == "compilerOptions" {
            return vec![
                hint(
                    "strict",
                    "boolean",
                    "Enable all strict type-checking options",
                    "\"strict\": true",
                ),
                hint(
                    "target",
                    "string",
                    "ECMAScript target version",
                    "\"target\": \"ES2022\"",
                ),
                hint(
                    "module",
                    "string",
                    "Module code generation strategy",
                    "\"module\": \"preserve\"",
                ),
                hint(
                    "moduleResolution",
                    "string",
                    "Module resolution strategy",
                    "\"moduleResolution\": \"bundler\"",
                ),
                hint(
                    "noImplicitReturns",
                    "boolean",
                    "Report error when not all code paths return a value",
                    "\"noImplicitReturns\": true",
                ),
                hint(
                    "skipLibCheck",
                    "boolean",
                    "Skip type checking of declaration files",
                    "\"skipLibCheck\": true",
                ),
                hint(
                    "paths",
                    "object",
                    "Path mapping entries for module imports",
                    "\"paths\": {}",
                ),
            ];
        }
        return vec![
            hint(
                "extends",
                "string",
                "Base tsconfig path to inherit",
                "\"extends\": \"./tsconfig.base.json\"",
            ),
            hint(
                "compilerOptions",
                "object",
                "TypeScript compiler flags",
                "\"compilerOptions\": {\n  \"strict\": true\n}",
            ),
            hint(
                "include",
                "string[]",
                "Glob patterns of files to include",
                "\"include\": [\"src/**/*.ts\"]",
            ),
            hint(
                "exclude",
                "string[]",
                "Glob patterns of files to exclude",
                "\"exclude\": [\"dist\", \"node_modules\"]",
            ),
            hint(
                "references",
                "object[]",
                "Project references for composite builds",
                "\"references\": []",
            ),
        ];
    }

    if base == "tauri.conf.json" {
        if prefix == "$.app" || prefix == "app" {
            return vec![
                hint(
                    "windows",
                    "object[]",
                    "Window definitions created at startup",
                    "\"windows\": [\n  {\n    \"title\": \"App\",\n    \"width\": 1280,\n    \"height\": 800\n  }\n]",
                ),
                hint(
                    "security",
                    "object",
                    "CSP and asset protocol security settings",
                    "\"security\": {\n  \"csp\": null\n}",
                ),
                hint(
                    "withGlobalTauri",
                    "boolean",
                    "Expose window.__TAURI__ global",
                    "\"withGlobalTauri\": false",
                ),
            ];
        }
        if prefix == "$.build" || prefix == "build" {
            return vec![
                hint(
                    "beforeDevCommand",
                    "string",
                    "Command run before tauri dev",
                    "\"beforeDevCommand\": \"pnpm start\"",
                ),
                hint(
                    "beforeBuildCommand",
                    "string",
                    "Command run before tauri build",
                    "\"beforeBuildCommand\": \"pnpm build\"",
                ),
                hint(
                    "devUrl",
                    "string",
                    "Frontend dev server URL",
                    "\"devUrl\": \"http://localhost:1460\"",
                ),
                hint(
                    "frontendDist",
                    "string",
                    "Relative path to compiled frontend assets",
                    "\"frontendDist\": \"../dist/ide/browser\"",
                ),
            ];
        }
        return vec![
            hint(
                "$schema",
                "string",
                "Tauri 2 JSON schema URL",
                "\"$schema\": \"https://schema.tauri.app/config/2\"",
            ),
            hint(
                "productName",
                "string",
                "Application display name",
                "\"productName\": \"Dev Commander\"",
            ),
            hint(
                "version",
                "string",
                "Application version",
                "\"version\": \"0.1.0\"",
            ),
            hint(
                "identifier",
                "string",
                "Reverse-DNS bundle identifier",
                "\"identifier\": \"com.krocon.dev-commander\"",
            ),
            hint(
                "build",
                "object",
                "Frontend build & dev server configuration",
                "\"build\": {}",
            ),
            hint(
                "app",
                "object",
                "Desktop windows & security settings",
                "\"app\": {}",
            ),
            hint(
                "bundle",
                "object",
                "Installer packaging options (DMG, MSI, AppImage)",
                "\"bundle\": {\n  \"active\": true\n}",
            ),
        ];
    }

    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_jsonc_with_comments_and_trailing_commas() {
        let jsonc = r#"{
  // Single line comment with http://example.com
  "compilerOptions": {
    /* Multi-line
       block comment */
    "strict": true,
    "url": "https://example.com//keep",
  },
}"#;
        let result = validate_json(jsonc, true);
        assert!(result.valid);
        assert!(result.errors.is_empty());

        let strict_result = validate_json(jsonc, false);
        assert!(!strict_result.valid);
        assert_eq!(strict_result.errors[0].line, 2);
    }

    #[test]
    fn reports_exact_line_and_column_after_comments() {
        let broken = "{\n  // comment line 2\n  \"ok\": 1,\n  \"bad\": }\n}";
        let result = validate_json(broken, true);
        assert!(!result.valid);
        assert_eq!(result.errors.len(), 1);
        assert_eq!(result.errors[0].line, 4);
        assert!(result.errors[0].column >= 9);
    }

    #[test]
    fn formats_pretty_minify_and_sort_keys() {
        let input = r#"{"z": 1, "a": {"d": 4, "b": 2}}"#;
        let minified = format_json(input, JsonFormatMode::Minify, 2, true).unwrap();
        assert!(!minified.contains('\n'));
        assert!(!minified.contains(": "));
        assert!(minified.contains("\"z\":1"));

        let pretty = format_json(input, JsonFormatMode::Pretty, 4, true).unwrap();
        assert!(pretty.contains("\n    "));

        let sorted = format_json(input, JsonFormatMode::SortKeys, 2, true).unwrap();
        let a_idx = sorted.find("\"a\"").unwrap();
        let z_idx = sorted.find("\"z\"").unwrap();
        let b_idx = sorted.find("\"b\"").unwrap();
        let d_idx = sorted.find("\"d\"").unwrap();
        assert!(a_idx < z_idx);
        assert!(b_idx < d_idx);
    }

    #[test]
    fn queries_json_path_root_key_index_wildcard_and_recursive() {
        let sample = r#"{
          "project": "Dev Commander",
          "items": [
            { "id": 1, "name": "Editor", "meta": { "tag": "core" } },
            { "id": 2, "name": "Diff", "meta": { "tag": "vcs" } }
          ]
        }"#;

        let root = query_json_path(sample, "$").unwrap();
        assert_eq!(root.len(), 1);

        let first = query_json_path(sample, "$.items[0].name").unwrap();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].value, Value::String("Editor".to_string()));

        let all_names = query_json_path(sample, "$.items[*].name").unwrap();
        assert_eq!(all_names.len(), 2);
        assert_eq!(all_names[1].path, "$.items[1].name");
        assert_eq!(all_names[1].value, Value::String("Diff".to_string()));

        let tags = query_json_path(sample, "$..tag").unwrap();
        assert_eq!(tags.len(), 2);
        assert_eq!(tags[0].value, Value::String("core".to_string()));
        assert_eq!(tags[1].value, Value::String("vcs".to_string()));
    }

    #[test]
    fn flattens_tree_and_extracts_table_for_large_arrays() {
        let sample = r#"{
          "records": [
            { "id": 1, "name": "Alpha", "active": true },
            { "id": 2, "name": "Beta", "role": "admin" },
            { "id": 3, "name": "Gamma", "active": false }
          ]
        }"#;

        let tree = flatten_json_tree(sample, 100).unwrap();
        assert!(!tree.is_empty());
        assert_eq!(tree[0].path, "$");

        let table = extract_json_table(sample, None, 2).unwrap().unwrap();
        assert_eq!(table.source_path, "$.records");
        assert_eq!(table.total_rows, 3);
        assert!(table.truncated);
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.columns.len(), 4);
        assert!(table.columns.contains(&"id".to_string()));
        assert!(table.columns.contains(&"name".to_string()));
        assert!(table.columns.contains(&"active".to_string()));
        assert!(table.columns.contains(&"role".to_string()));
        let name_col = table.columns.iter().position(|c| c == "name").unwrap();
        let role_col = table.columns.iter().position(|c| c == "role").unwrap();
        assert_eq!(table.rows[0][name_col], "Alpha");
        assert_eq!(table.rows[0][role_col], "");
        assert_eq!(table.rows[1][name_col], "Beta");
        assert_eq!(table.rows[1][role_col], "admin");
    }

    #[test]
    fn provides_schema_hints_for_known_config_files() {
        let pkg = json_schema_hints("apps/ide/package.json", "$");
        assert!(pkg.iter().any(|h| h.key == "scripts"));

        let tsc = json_schema_hints("tsconfig.json", "$.compilerOptions");
        assert!(tsc.iter().any(|h| h.key == "strict"));

        let tauri = json_schema_hints("src-tauri/tauri.conf.json", "$");
        assert!(tauri.iter().any(|h| h.key == "identifier"));
    }
}
