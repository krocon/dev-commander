//! OpenAPI 3.x and Swagger 2.0 JSON schema parser.

use super::{ApiEndpointNode, ApiExplorerTree, ApiParameterSpec, ApiSpecKind};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

const HTTP_METHOD_KEYS: &[&str] = &["get", "post", "put", "patch", "delete", "head", "options"];

/// Parses an OpenAPI 3.x or Swagger 2.0 JSON specification into an [`ApiExplorerTree`].
pub fn parse_openapi_json(spec_json: &str) -> DcResult<ApiExplorerTree> {
    let root: Value = serde_json::from_str(spec_json).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid OpenAPI/Swagger JSON: {err}"),
        )
    })?;

    let kind = if root
        .get("openapi")
        .and_then(Value::as_str)
        .is_some_and(|v| v.starts_with("3."))
    {
        ApiSpecKind::OpenApi3
    } else if root
        .get("swagger")
        .and_then(Value::as_str)
        .is_some_and(|v| v.starts_with("2."))
    {
        ApiSpecKind::Swagger2
    } else {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "JSON document is neither OpenAPI 3.x nor Swagger 2.0",
        ));
    };

    let info = root.get("info");
    let title = info
        .and_then(|i| i.get("title"))
        .and_then(Value::as_str)
        .unwrap_or("Untitled API")
        .to_owned();
    let version = info
        .and_then(|i| i.get("version"))
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);

    let base_url = match kind {
        ApiSpecKind::OpenApi3 => root
            .get("servers")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|s| s.get("url"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned),
        ApiSpecKind::Swagger2 => extract_swagger2_base_url(&root),
        ApiSpecKind::GraphQl => None,
    };

    let security_schemes = extract_security_schemes(&root, kind);
    let root_security = extract_security_requirement_names(root.get("security"));

    let mut endpoints = Vec::new();
    if let Some(paths) = root.get("paths").and_then(Value::as_object) {
        for (path_key, path_item) in paths {
            let Some(path_obj) = path_item.as_object() else {
                continue;
            };
            let path_level_params = parse_parameter_list(path_obj.get("parameters"), &root);

            for &method_key in HTTP_METHOD_KEYS {
                let Some(op) = path_obj.get(method_key).and_then(Value::as_object) else {
                    continue;
                };
                let method = method_key.to_ascii_uppercase();
                let operation_id = op
                    .get("operationId")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                let summary = op
                    .get("summary")
                    .or_else(|| op.get("description"))
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned);
                let tags = op
                    .get("tags")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|t| t.as_str().map(ToOwned::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();

                let op_params = parse_parameter_list(op.get("parameters"), &root);
                let merged_params = merge_parameters(&path_level_params, &op_params);

                let mut parameters = Vec::new();
                let mut request_body_content_type: Option<String> = None;
                let mut request_body_example: Option<String> = None;

                if kind == ApiSpecKind::Swagger2 {
                    // Separate Swagger 2.0 `in: "body"` parameter into request body example.
                    for param in merged_params {
                        if param.location == "body" {
                            request_body_content_type = Some("application/json".to_owned());
                            request_body_example = param.example;
                        } else {
                            parameters.push(param);
                        }
                    }
                    if request_body_example.is_none()
                        && let Some((ct, ex)) =
                            extract_swagger2_body_example(op.get("parameters"), &root)
                    {
                        request_body_content_type = Some(ct);
                        request_body_example = Some(ex);
                    }
                } else {
                    parameters = merged_params;
                    if let Some((ct, ex)) =
                        extract_openapi3_request_body(op.get("requestBody"), &root)
                    {
                        request_body_content_type = Some(ct);
                        request_body_example = ex;
                    }
                }

                let op_security = if op.contains_key("security") {
                    extract_security_requirement_names(op.get("security"))
                } else {
                    root_security.clone()
                };

                let id = operation_id
                    .clone()
                    .unwrap_or_else(|| format!("{method}:{path_key}"));

                endpoints.push(ApiEndpointNode {
                    id,
                    method,
                    path: path_key.clone(),
                    operation_id,
                    summary,
                    tags,
                    parameters,
                    request_body_content_type,
                    request_body_example,
                    graphql_operation: None,
                    security_schemes: op_security,
                });
            }
        }
    }

    Ok(ApiExplorerTree {
        kind,
        title,
        version,
        base_url,
        security_schemes,
        endpoints,
    })
}

fn extract_swagger2_base_url(root: &Value) -> Option<String> {
    let host = root.get("host").and_then(Value::as_str)?;
    let scheme = root
        .get("schemes")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(Value::as_str)
        .unwrap_or("https");
    let base_path = root.get("basePath").and_then(Value::as_str).unwrap_or("");
    Some(format!("{scheme}://{host}{base_path}"))
}

fn extract_security_schemes(root: &Value, kind: ApiSpecKind) -> BTreeMap<String, String> {
    let mut schemes = BTreeMap::new();
    let container = match kind {
        ApiSpecKind::OpenApi3 => root
            .get("components")
            .and_then(|c| c.get("securitySchemes"))
            .and_then(Value::as_object),
        ApiSpecKind::Swagger2 => root.get("securityDefinitions").and_then(Value::as_object),
        ApiSpecKind::GraphQl => None,
    };

    if let Some(map) = container {
        for (name, def) in map {
            let kind_str = def.get("type").and_then(Value::as_str).unwrap_or("unknown");
            let detail = match kind_str {
                "http" => {
                    let scheme = def
                        .get("scheme")
                        .and_then(Value::as_str)
                        .unwrap_or("bearer");
                    format!("http:{scheme}")
                }
                "apiKey" => {
                    let loc = def.get("in").and_then(Value::as_str).unwrap_or("header");
                    let key_name = def
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("X-API-Key");
                    format!("apiKey:{loc}:{key_name}")
                }
                other => other.to_owned(),
            };
            schemes.insert(name.clone(), detail);
        }
    }

    schemes
}

fn extract_security_requirement_names(security: Option<&Value>) -> Vec<String> {
    let Some(arr) = security.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for entry in arr {
        if let Some(obj) = entry.as_object() {
            for key in obj.keys() {
                if !names.contains(key) {
                    names.push(key.clone());
                }
            }
        }
    }
    names
}

fn resolve_ref<'a>(value: &'a Value, root: &'a Value, depth: usize) -> &'a Value {
    if depth >= 8 {
        return value;
    }
    if let Some(ref_path) = value.get("$ref").and_then(Value::as_str)
        && let Some(pointer) = ref_path.strip_prefix('#')
        && let Some(target) = root.pointer(pointer)
    {
        return resolve_ref(target, root, depth + 1);
    }
    value
}

fn parse_parameter_list(raw: Option<&Value>, root: &Value) -> Vec<ApiParameterSpec> {
    let Some(arr) = raw.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(arr.len());
    for entry in arr {
        let resolved = resolve_ref(entry, root, 0);
        let Some(name) = resolved.get("name").and_then(Value::as_str) else {
            continue;
        };
        let location = resolved
            .get("in")
            .and_then(Value::as_str)
            .unwrap_or("query")
            .to_owned();
        let required = resolved
            .get("required")
            .and_then(Value::as_bool)
            .unwrap_or(location == "path");

        let schema = resolved
            .get("schema")
            .map(|s| resolve_ref(s, root, 0))
            .unwrap_or(resolved);
        let schema_type = schema
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("string")
            .to_owned();

        let example = resolved
            .get("example")
            .or_else(|| schema.get("example"))
            .or_else(|| schema.get("default"))
            .map(scalar_json_to_string);

        let description = resolved
            .get("description")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);

        out.push(ApiParameterSpec {
            name: name.to_owned(),
            location,
            required,
            schema_type,
            example,
            description,
        });
    }
    out
}

fn merge_parameters(
    path_level: &[ApiParameterSpec],
    op_level: &[ApiParameterSpec],
) -> Vec<ApiParameterSpec> {
    let mut merged: Vec<ApiParameterSpec> = path_level.to_vec();
    for param in op_level {
        if let Some(existing) = merged
            .iter_mut()
            .find(|p| p.name == param.name && p.location == param.location)
        {
            *existing = param.clone();
        } else {
            merged.push(param.clone());
        }
    }
    merged
}

fn extract_openapi3_request_body(
    raw_body: Option<&Value>,
    root: &Value,
) -> Option<(String, Option<String>)> {
    let body = resolve_ref(raw_body?, root, 0);
    let content = body.get("content")?.as_object()?;

    let (content_type, media) = if let Some(json_media) = content.get("application/json") {
        ("application/json".to_owned(), json_media)
    } else {
        let (k, v) = content.iter().next()?;
        (k.clone(), v)
    };

    let example_value = media
        .get("example")
        .cloned()
        .or_else(|| {
            media
                .get("examples")
                .and_then(Value::as_object)
                .and_then(|ex_map| ex_map.values().next())
                .and_then(|first| resolve_ref(first, root, 0).get("value"))
                .cloned()
        })
        .or_else(|| {
            media
                .get("schema")
                .map(|schema| synthesize_json_example(schema, root, 0))
        });

    let formatted = example_value.and_then(|v| serde_json::to_string_pretty(&v).ok());
    Some((content_type, formatted))
}

fn extract_swagger2_body_example(
    raw_params: Option<&Value>,
    root: &Value,
) -> Option<(String, String)> {
    let arr = raw_params?.as_array()?;
    for entry in arr {
        let resolved = resolve_ref(entry, root, 0);
        if resolved.get("in").and_then(Value::as_str) == Some("body")
            && let Some(schema) = resolved.get("schema")
        {
            let sample = synthesize_json_example(schema, root, 0);
            if let Ok(pretty) = serde_json::to_string_pretty(&sample) {
                return Some(("application/json".to_owned(), pretty));
            }
        }
    }
    None
}

fn synthesize_json_example(schema_raw: &Value, root: &Value, depth: usize) -> Value {
    if depth >= 6 {
        return json!({});
    }
    let schema = resolve_ref(schema_raw, root, 0);

    if let Some(ex) = schema.get("example") {
        return ex.clone();
    }
    if let Some(def) = schema.get("default") {
        return def.clone();
    }
    if let Some(first_enum) = schema
        .get("enum")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
    {
        return first_enum.clone();
    }

    if let Some(all_of) = schema.get("allOf").and_then(Value::as_array) {
        let mut combined = Map::new();
        for sub in all_of {
            if let Value::Object(map) = synthesize_json_example(sub, root, depth + 1) {
                for (k, v) in map {
                    combined.insert(k, v);
                }
            }
        }
        return Value::Object(combined);
    }

    if let Some(branch) = schema
        .get("oneOf")
        .or_else(|| schema.get("anyOf"))
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
    {
        return synthesize_json_example(branch, root, depth + 1);
    }

    let schema_type = schema
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            if schema.get("properties").is_some() {
                "object"
            } else if schema.get("items").is_some() {
                "array"
            } else {
                "string"
            }
        });

    match schema_type {
        "object" => {
            let mut obj = Map::new();
            if let Some(props) = schema.get("properties").and_then(Value::as_object) {
                for (prop_name, prop_schema) in props {
                    obj.insert(
                        prop_name.clone(),
                        synthesize_json_example(prop_schema, root, depth + 1),
                    );
                }
            }
            Value::Object(obj)
        }
        "array" => {
            if let Some(items) = schema.get("items") {
                Value::Array(vec![synthesize_json_example(items, root, depth + 1)])
            } else {
                Value::Array(Vec::new())
            }
        }
        "integer" => json!(0),
        "number" => json!(0.0),
        "boolean" => json!(true),
        "string" => match schema.get("format").and_then(Value::as_str) {
            Some("email") => json!("user@example.com"),
            Some("uuid") => json!("00000000-0000-0000-0000-000000000000"),
            Some("date-time") => json!("2026-01-01T00:00:00Z"),
            Some("date") => json!("2026-01-01"),
            Some("uri") | Some("url") => json!("https://example.com"),
            _ => json!("string"),
        },
        _ => json!(null),
    }
}

fn scalar_json_to_string(val: &Value) -> String {
    match val {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}
