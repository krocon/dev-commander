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

mod query;
mod schema_hints;
#[cfg(test)]
mod tests;

pub use query::{extract_json_table, flatten_json_tree, query_json_path};
pub use schema_hints::json_schema_hints;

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
