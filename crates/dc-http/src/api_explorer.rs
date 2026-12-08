//! OpenAPI 3.x, Swagger 2.0, and GraphQL (SDL & Introspection JSON) API Explorer
//! with `.http` request block generation (Prompt 039).

use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// API schema specification format imported into the API Explorer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ApiSpecKind {
    OpenApi3,
    Swagger2,
    GraphQl,
}

/// Typed description of a path, query, header, cookie, body, or GraphQL argument parameter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ApiParameterSpec {
    pub name: String,
    /// Parameter location: `"path"`, `"query"`, `"header"`, `"cookie"`, `"body"`, or `"argument"`.
    pub location: String,
    pub required: bool,
    pub schema_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub example: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub description: Option<String>,
}

/// Single REST endpoint or GraphQL query/mutation leaf in the API Explorer tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ApiEndpointNode {
    pub id: String,
    /// Canonical uppercase verb (`"GET"`, `"POST"`, `"PUT"`, `"PATCH"`, `"DELETE"`, `"HEAD"`, `"OPTIONS"`, or `"GRAPHQL"`).
    pub method: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub operation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub summary: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub parameters: Vec<ApiParameterSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub request_body_content_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub request_body_example: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub graphql_operation: Option<String>,
    #[serde(default)]
    pub security_schemes: Vec<String>,
}

/// Root tree model rendered in the HTTP Client's API Explorer tool window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ApiExplorerTree {
    pub kind: ApiSpecKind,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub base_url: Option<String>,
    /// Named security schemes (e.g. `"bearerAuth" -> "http:bearer"`, `"apiKey" -> "apiKey:header:X-API-Key"`).
    #[serde(default)]
    pub security_schemes: BTreeMap<String, String>,
    #[serde(default)]
    pub endpoints: Vec<ApiEndpointNode>,
}

// ---------------------------------------------------------------------------
// 1. OpenAPI 3.x & Swagger 2.0 Parser
// ---------------------------------------------------------------------------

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

// ---------------------------------------------------------------------------
// 2. GraphQL Schema Parser (SDL & Introspection JSON)
// ---------------------------------------------------------------------------

/// Parses a GraphQL SDL schema (`type Query`, `type Mutation`) OR a GraphQL Introspection
/// JSON document (`{"data":{"__schema":...}}` / `{"__schema":...}`) into an [`ApiExplorerTree`].
pub fn parse_graphql_schema(sdl_or_introspection: &str) -> DcResult<ApiExplorerTree> {
    let trimmed = sdl_or_introspection.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "GraphQL schema input cannot be empty",
        ));
    }

    if trimmed.starts_with('{') {
        parse_graphql_introspection_json(trimmed)
    } else {
        parse_graphql_sdl(trimmed)
    }
}

fn parse_graphql_introspection_json(raw: &str) -> DcResult<ApiExplorerTree> {
    let root: Value = serde_json::from_str(raw).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid GraphQL Introspection JSON: {err}"),
        )
    })?;

    let schema = root
        .get("data")
        .and_then(|d| d.get("__schema"))
        .or_else(|| root.get("__schema"))
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                "Missing '__schema' object in GraphQL Introspection JSON",
            )
        })?;

    let query_type_name = schema
        .get("queryType")
        .and_then(|q| q.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("Query");
    let mutation_type_name = schema
        .get("mutationType")
        .and_then(|m| m.get("name"))
        .and_then(Value::as_str);

    let types_arr = schema
        .get("types")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                "Missing '__schema.types' array in GraphQL Introspection JSON",
            )
        })?;

    // Map object types to their scalar field names for automatic selection-set generation.
    let mut object_scalar_fields: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut type_map: BTreeMap<String, &Value> = BTreeMap::new();
    for ty in types_arr {
        let Some(name) = ty.get("name").and_then(Value::as_str) else {
            continue;
        };
        if name.starts_with("__") {
            continue;
        }
        type_map.insert(name.to_owned(), ty);
        if ty.get("kind").and_then(Value::as_str) == Some("OBJECT")
            && let Some(fields) = ty.get("fields").and_then(Value::as_array)
        {
            let scalars: Vec<String> = fields
                .iter()
                .filter_map(|f| {
                    let f_name = f.get("name").and_then(Value::as_str)?;
                    let named_kind = introspection_named_kind(f.get("type")?);
                    if matches!(named_kind, Some("SCALAR" | "ENUM")) {
                        Some(f_name.to_owned())
                    } else {
                        None
                    }
                })
                .take(6)
                .collect();
            object_scalar_fields.insert(name.to_owned(), scalars);
        }
    }

    let mut endpoints = Vec::new();
    for (op_kind, root_name_opt) in [
        ("query", Some(query_type_name)),
        ("mutation", mutation_type_name),
    ] {
        let Some(root_name) = root_name_opt else {
            continue;
        };
        let Some(root_ty) = type_map.get(root_name) else {
            continue;
        };
        let Some(fields) = root_ty.get("fields").and_then(Value::as_array) else {
            continue;
        };

        for field in fields {
            let Some(field_name) = field.get("name").and_then(Value::as_str) else {
                continue;
            };
            let description = field
                .get("description")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);

            let mut params = Vec::new();
            if let Some(args) = field.get("args").and_then(Value::as_array) {
                for arg in args {
                    let Some(arg_name) = arg.get("name").and_then(Value::as_str) else {
                        continue;
                    };
                    let type_str = arg
                        .get("type")
                        .map(format_introspection_type)
                        .unwrap_or_else(|| "String".to_owned());
                    let required = type_str.ends_with('!');
                    params.push(ApiParameterSpec {
                        name: arg_name.to_owned(),
                        location: "argument".to_owned(),
                        required,
                        schema_type: type_str,
                        example: arg
                            .get("defaultValue")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned),
                        description: arg
                            .get("description")
                            .and_then(Value::as_str)
                            .map(ToOwned::to_owned),
                    });
                }
            }

            let return_named = field
                .get("type")
                .and_then(introspection_named_type_name)
                .unwrap_or("");
            let return_kind = field.get("type").and_then(introspection_named_kind);
            let selection_fields = if matches!(return_kind, Some("OBJECT" | "INTERFACE")) {
                object_scalar_fields.get(return_named).cloned()
            } else {
                None
            };

            let (graphql_op, vars_json) =
                build_graphql_operation(op_kind, field_name, &params, selection_fields.as_deref());

            let tag = if op_kind == "mutation" {
                "Mutation"
            } else {
                "Query"
            };
            endpoints.push(ApiEndpointNode {
                id: format!("{op_kind}:{field_name}"),
                method: "GRAPHQL".to_owned(),
                path: "/graphql".to_owned(),
                operation_id: Some(field_name.to_owned()),
                summary: description.or_else(|| Some(format!("{tag} {field_name}"))),
                tags: vec![tag.to_owned()],
                parameters: params,
                request_body_content_type: Some("application/json".to_owned()),
                request_body_example: vars_json,
                graphql_operation: Some(graphql_op),
                security_schemes: Vec::new(),
            });
        }
    }

    if endpoints.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "No GraphQL Query or Mutation fields found in Introspection JSON",
        ));
    }

    Ok(ApiExplorerTree {
        kind: ApiSpecKind::GraphQl,
        title: "GraphQL Schema".to_owned(),
        version: None,
        base_url: None,
        security_schemes: BTreeMap::new(),
        endpoints,
    })
}

fn format_introspection_type(ty: &Value) -> String {
    let kind = ty.get("kind").and_then(Value::as_str).unwrap_or("");
    match kind {
        "NON_NULL" => {
            let inner = ty
                .get("ofType")
                .map(format_introspection_type)
                .unwrap_or_else(|| "String".to_owned());
            format!("{inner}!")
        }
        "LIST" => {
            let inner = ty
                .get("ofType")
                .map(format_introspection_type)
                .unwrap_or_else(|| "String".to_owned());
            format!("[{inner}]")
        }
        _ => ty
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("String")
            .to_owned(),
    }
}

fn introspection_named_type_name(ty: &Value) -> Option<&str> {
    if let Some(name) = ty.get("name").and_then(Value::as_str) {
        return Some(name);
    }
    ty.get("ofType").and_then(introspection_named_type_name)
}

fn introspection_named_kind(ty: &Value) -> Option<&str> {
    let kind = ty.get("kind").and_then(Value::as_str)?;
    if matches!(kind, "NON_NULL" | "LIST") {
        ty.get("ofType").and_then(introspection_named_kind)
    } else {
        Some(kind)
    }
}

#[derive(Debug, Clone)]
struct SdlField {
    name: String,
    args: Vec<ApiParameterSpec>,
    return_type: String,
}

fn strip_graphql_comments_and_docstrings(src: &str) -> String {
    let chars: Vec<char> = src.chars().collect();
    let len = chars.len();
    let mut out = String::with_capacity(src.len());
    let mut i = 0_usize;

    while i < len {
        // Block docstring `"""..."""`
        if i + 2 < len && chars[i] == '"' && chars[i + 1] == '"' && chars[i + 2] == '"' {
            i += 3;
            while i + 2 < len && !(chars[i] == '"' && chars[i + 1] == '"' && chars[i + 2] == '"') {
                if chars[i] == '\n' {
                    out.push('\n');
                }
                i += 1;
            }
            i = (i + 3).min(len);
            continue;
        }
        // Line comment `# ...`
        if chars[i] == '#' {
            while i < len && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }

    out
}

fn parse_graphql_sdl(sdl: &str) -> DcResult<ApiExplorerTree> {
    let cleaned = strip_graphql_comments_and_docstrings(sdl);
    let mut object_types: BTreeMap<String, Vec<SdlField>> = BTreeMap::new();
    let mut non_scalar_names: BTreeMap<String, ()> = BTreeMap::new();

    let chars: Vec<char> = cleaned.chars().collect();
    let len = chars.len();
    let mut i = 0_usize;

    while i < len {
        while i < len && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= len {
            break;
        }
        let kw_start = i;
        while i < len && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
            i += 1;
        }
        let kw: String = chars[kw_start..i].iter().collect();

        let decl_kw = if kw == "extend" {
            while i < len && chars[i].is_whitespace() {
                i += 1;
            }
            let sub_start = i;
            while i < len && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            chars[sub_start..i].iter().collect::<String>()
        } else {
            kw
        };

        if matches!(decl_kw.as_str(), "type" | "interface" | "input") {
            while i < len && chars[i].is_whitespace() {
                i += 1;
            }
            let name_start = i;
            while i < len && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let type_name: String = chars[name_start..i].iter().collect();

            // Skip optional `implements ...` or directives up to `{`
            while i < len && chars[i] != '{' {
                i += 1;
            }
            if i < len && chars[i] == '{' {
                i += 1;
                let body_start = i;
                let mut depth = 1_usize;
                while i < len && depth > 0 {
                    if chars[i] == '{' {
                        depth += 1;
                    } else if chars[i] == '}' {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    i += 1;
                }
                let body: String = chars[body_start..i].iter().collect();
                if i < len && chars[i] == '}' {
                    i += 1;
                }
                if !type_name.is_empty() {
                    non_scalar_names.insert(type_name.clone(), ());
                    if decl_kw != "input" {
                        let fields = parse_sdl_fields(&body);
                        object_types.entry(type_name).or_default().extend(fields);
                    }
                }
            }
        } else if i == kw_start {
            i += 1;
        }
    }

    let mut endpoints = Vec::new();
    for (op_kind, root_name, tag) in [
        ("query", "Query", "Query"),
        ("mutation", "Mutation", "Mutation"),
    ] {
        let Some(fields) = object_types.get(root_name) else {
            continue;
        };
        for field in fields {
            let base_ret = field
                .return_type
                .trim_matches(|c| matches!(c, '[' | ']' | '!'));
            let selection_fields = object_types.get(base_ret).map(|ret_fields| {
                ret_fields
                    .iter()
                    .filter(|rf| {
                        let inner = rf
                            .return_type
                            .trim_matches(|c| matches!(c, '[' | ']' | '!'));
                        !non_scalar_names.contains_key(inner)
                    })
                    .map(|rf| rf.name.clone())
                    .take(6)
                    .collect::<Vec<_>>()
            });

            let (graphql_op, vars_json) = build_graphql_operation(
                op_kind,
                &field.name,
                &field.args,
                selection_fields.as_deref(),
            );

            endpoints.push(ApiEndpointNode {
                id: format!("{op_kind}:{}", field.name),
                method: "GRAPHQL".to_owned(),
                path: "/graphql".to_owned(),
                operation_id: Some(field.name.clone()),
                summary: Some(format!("{tag} {}", field.name)),
                tags: vec![tag.to_owned()],
                parameters: field.args.clone(),
                request_body_content_type: Some("application/json".to_owned()),
                request_body_example: vars_json,
                graphql_operation: Some(graphql_op),
                security_schemes: Vec::new(),
            });
        }
    }

    if endpoints.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "No GraphQL 'type Query' or 'type Mutation' fields found in SDL",
        ));
    }

    Ok(ApiExplorerTree {
        kind: ApiSpecKind::GraphQl,
        title: "GraphQL Schema".to_owned(),
        version: None,
        base_url: None,
        security_schemes: BTreeMap::new(),
        endpoints,
    })
}

fn parse_sdl_fields(body: &str) -> Vec<SdlField> {
    let mut fields = Vec::new();
    let chars: Vec<char> = body.chars().collect();
    let len = chars.len();
    let mut i = 0_usize;

    while i < len {
        while i < len && (chars[i].is_whitespace() || chars[i] == ',') {
            i += 1;
        }
        if i >= len {
            break;
        }
        // Skip quoted single-line descriptions `"desc"`
        if chars[i] == '"' {
            i += 1;
            while i < len && chars[i] != '"' {
                if chars[i] == '\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                i += 1;
            }
            if i < len {
                i += 1;
            }
            continue;
        }

        let name_start = i;
        while i < len && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
            i += 1;
        }
        let name: String = chars[name_start..i].iter().collect();
        if name.is_empty() {
            i += 1;
            continue;
        }

        while i < len && chars[i].is_whitespace() {
            i += 1;
        }

        let mut args = Vec::new();
        if i < len && chars[i] == '(' {
            i += 1;
            let arg_start = i;
            let mut depth = 1_usize;
            while i < len && depth > 0 {
                if chars[i] == '(' {
                    depth += 1;
                } else if chars[i] == ')' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                i += 1;
            }
            let arg_block: String = chars[arg_start..i].iter().collect();
            if i < len && chars[i] == ')' {
                i += 1;
            }
            args = parse_sdl_args(&arg_block);
        }

        while i < len && chars[i].is_whitespace() {
            i += 1;
        }
        if i < len && chars[i] == ':' {
            i += 1;
            while i < len && chars[i].is_whitespace() {
                i += 1;
            }
            let ty_start = i;
            while i < len
                && (chars[i].is_ascii_alphanumeric() || matches!(chars[i], '_' | '[' | ']' | '!'))
            {
                i += 1;
            }
            let return_type: String = chars[ty_start..i].iter().collect();

            // Skip optional field directives like `@deprecated(reason: "...")`
            while i < len && chars[i].is_whitespace() && chars[i] != '\n' {
                i += 1;
            }
            if i < len && chars[i] == '@' {
                while i < len && chars[i] != '\n' {
                    i += 1;
                }
            }

            if !return_type.is_empty() {
                fields.push(SdlField {
                    name,
                    args,
                    return_type,
                });
            }
        }
    }

    fields
}

fn parse_sdl_args(block: &str) -> Vec<ApiParameterSpec> {
    let mut args = Vec::new();
    for part in split_sdl_arg_list(block) {
        let trimmed = part.trim();
        let Some((lhs, rhs)) = trimmed.split_once(':') else {
            continue;
        };
        let arg_name = lhs.trim();
        if arg_name.is_empty() {
            continue;
        }
        let (type_part, default_val) = match rhs.split_once('=') {
            Some((t, d)) => (t.trim(), Some(d.trim().to_owned())),
            None => (rhs.trim(), None),
        };
        let schema_type = type_part
            .split_whitespace()
            .next()
            .unwrap_or("String")
            .to_owned();
        let required = schema_type.ends_with('!');
        args.push(ApiParameterSpec {
            name: arg_name.to_owned(),
            location: "argument".to_owned(),
            required,
            schema_type,
            example: default_val,
            description: None,
        });
    }
    args
}

fn split_sdl_arg_list(block: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut bracket_depth = 0_usize;
    let mut brace_depth = 0_usize;
    let mut in_string = false;

    for ch in block.chars() {
        if in_string {
            current.push(ch);
            if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => {
                in_string = true;
                current.push(ch);
            }
            '[' => {
                bracket_depth += 1;
                current.push(ch);
            }
            ']' => {
                bracket_depth = bracket_depth.saturating_sub(1);
                current.push(ch);
            }
            '{' => {
                brace_depth += 1;
                current.push(ch);
            }
            '}' => {
                brace_depth = brace_depth.saturating_sub(1);
                current.push(ch);
            }
            ',' | '\n' if bracket_depth == 0 && brace_depth == 0 => {
                if !current.trim().is_empty() {
                    parts.push(current.trim().to_owned());
                }
                current.clear();
            }
            _ => current.push(ch),
        }
    }
    if !current.trim().is_empty() {
        parts.push(current.trim().to_owned());
    }
    parts
}

fn build_graphql_operation(
    op_kind: &str,
    field_name: &str,
    params: &[ApiParameterSpec],
    selection_fields: Option<&[String]>,
) -> (String, Option<String>) {
    let op_name = capitalize_first(field_name);

    let (var_decls, call_args) = if params.is_empty() {
        (String::new(), String::new())
    } else {
        let decls: Vec<String> = params
            .iter()
            .map(|p| format!("${}: {}", p.name, p.schema_type))
            .collect();
        let args: Vec<String> = params
            .iter()
            .map(|p| format!("{}: ${}", p.name, p.name))
            .collect();
        (
            format!("({})", decls.join(", ")),
            format!("({})", args.join(", ")),
        )
    };

    let selection = match selection_fields {
        Some(fields) if !fields.is_empty() => {
            let body = fields
                .iter()
                .map(|f| format!("    {f}"))
                .collect::<Vec<_>>()
                .join("\n");
            format!(" {{\n{body}\n  }}")
        }
        Some(_) => " {\n    __typename\n  }".to_owned(),
        None => String::new(),
    };

    let op = format!("{op_kind} {op_name}{var_decls} {{\n  {field_name}{call_args}{selection}\n}}");

    let vars_json = if params.is_empty() {
        None
    } else {
        let mut obj = Map::new();
        for p in params {
            let val = graphql_sample_var_value(p);
            obj.insert(p.name.clone(), val);
        }
        serde_json::to_string_pretty(&Value::Object(obj)).ok()
    };

    (op, vars_json)
}

fn graphql_sample_var_value(param: &ApiParameterSpec) -> Value {
    let base = param
        .schema_type
        .trim_matches(|c| matches!(c, '[' | ']' | '!'));
    let scalar = match base {
        "Int" => json!(1),
        "Float" => json!(1.0),
        "Boolean" => json!(true),
        "ID" | "String" => Value::String(format!("{{{{{}}}}}", param.name)),
        _ => json!({}),
    };
    if param.schema_type.starts_with('[') {
        Value::Array(vec![scalar])
    } else {
        scalar
    }
}

fn capitalize_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => {
            let mut out = first.to_uppercase().to_string();
            out.push_str(chars.as_str());
            out
        }
        None => String::new(),
    }
}

// ---------------------------------------------------------------------------
// 3. `.http` Request Block Generator
// ---------------------------------------------------------------------------

/// Generates a valid `.http` request block for `endpoint` using `base_url_var`
/// (e.g. `"baseUrl"` -> `{{baseUrl}}`), including path/query variable placeholders,
/// auth headers, and sample JSON / GraphQL payloads.
#[must_use]
pub fn generate_http_request_for_endpoint(
    endpoint: &ApiEndpointNode,
    base_url_var: &str,
) -> String {
    let mut out = String::new();

    let title = endpoint
        .summary
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("{} {}", endpoint.method, endpoint.path));
    let _ = writeln!(out, "### {title}");

    if let Some(op_id) = &endpoint.operation_id
        && !op_id.trim().is_empty()
    {
        let _ = writeln!(out, "# @name {}", op_id.trim());
    }

    let base = format_base_url_prefix(base_url_var);
    let path_with_vars = replace_path_params_with_vars(&endpoint.path);
    let full_path = join_base_and_path(&base, &path_with_vars);

    // GraphQL endpoint block
    if endpoint.method.eq_ignore_ascii_case("GRAPHQL") {
        let _ = writeln!(out, "GRAPHQL {full_path}");
        append_auth_and_header_lines(&mut out, endpoint);

        if let Some(op) = &endpoint.graphql_operation {
            out.push('\n');
            out.push_str(op.trim());
            out.push('\n');
            if let Some(vars) = &endpoint.request_body_example {
                out.push('\n');
                out.push_str(vars.trim());
                out.push('\n');
            }
        }
        return out;
    }

    // REST endpoint block
    let query_params: Vec<&ApiParameterSpec> = endpoint
        .parameters
        .iter()
        .filter(|p| p.location == "query")
        .collect();

    let mut url = full_path;
    if !query_params.is_empty() {
        let sep = if url.contains('?') { '&' } else { '?' };
        url.push(sep);
        let pairs: Vec<String> = query_params
            .iter()
            .map(|p| {
                let val = p
                    .example
                    .clone()
                    .unwrap_or_else(|| format!("{{{{{}}}}}", p.name));
                format!("{}={val}", p.name)
            })
            .collect();
        url.push_str(&pairs.join("&"));
    }

    let _ = writeln!(out, "{} {url}", endpoint.method.to_ascii_uppercase());
    append_auth_and_header_lines(&mut out, endpoint);

    if let Some(body) = &endpoint.request_body_example {
        let ct = endpoint
            .request_body_content_type
            .as_deref()
            .unwrap_or("application/json");
        let _ = writeln!(out, "Content-Type: {ct}");
        out.push('\n');
        out.push_str(body.trim());
        out.push('\n');
    }

    out
}

fn format_base_url_prefix(base_url_var: &str) -> String {
    let trimmed = base_url_var.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        "{{baseUrl}}".to_owned()
    } else if trimmed.starts_with("{{") || trimmed.contains("://") {
        trimmed.to_owned()
    } else {
        format!("{{{{{trimmed}}}}}")
    }
}

fn join_base_and_path(base: &str, path: &str) -> String {
    if path.is_empty() {
        return base.to_owned();
    }
    if path.starts_with('/') {
        format!("{base}{path}")
    } else {
        format!("{base}/{path}")
    }
}

fn replace_path_params_with_vars(path: &str) -> String {
    let mut out = String::with_capacity(path.len() + 8);
    let chars: Vec<char> = path.chars().collect();
    let len = chars.len();
    let mut i = 0_usize;

    while i < len {
        if chars[i] == '{' {
            // Preserve already double-braced `{{var}}`
            if i + 1 < len && chars[i + 1] == '{' {
                out.push_str("{{");
                i += 2;
                continue;
            }
            let start = i + 1;
            let mut end = start;
            while end < len && chars[end] != '}' {
                end += 1;
            }
            if end < len && end > start {
                let param: String = chars[start..end].iter().collect();
                out.push_str("{{");
                out.push_str(param.trim());
                out.push_str("}}");
                i = end + 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }

    out
}

fn append_auth_and_header_lines(out: &mut String, endpoint: &ApiEndpointNode) {
    if let Some(first_sec) = endpoint.security_schemes.first() {
        let lower = first_sec.to_ascii_lowercase();
        if lower.contains("apikey") || lower.contains("api_key") || lower.contains("key") {
            let _ = writeln!(out, "X-API-Key: {{{{apiKey}}}}");
        } else {
            let _ = writeln!(out, "Authorization: Bearer {{{{token}}}}");
        }
    }

    for param in &endpoint.parameters {
        if param.location == "header" {
            let val = param
                .example
                .clone()
                .unwrap_or_else(|| format!("{{{{{}}}}}", param.name));
            let _ = writeln!(out, "{}: {val}", param.name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::HttpMethod;
    use crate::parser::parse_http_document;

    #[test]
    fn parses_openapi3_and_generates_valid_http_request_blocks() {
        let spec = r##"{
            "openapi": "3.0.3",
            "info": { "title": "Orders API", "version": "1.2.0" },
            "servers": [{ "url": "https://api.example.com/v1" }],
            "components": {
                "securitySchemes": {
                    "bearerAuth": { "type": "http", "scheme": "bearer" }
                },
                "schemas": {
                    "CreateOrder": {
                        "type": "object",
                        "properties": {
                            "customerEmail": { "type": "string", "format": "email" },
                            "quantity": { "type": "integer", "example": 3 },
                            "priority": { "type": "boolean" }
                        }
                    }
                }
            },
            "security": [{ "bearerAuth": [] }],
            "paths": {
                "/orders/{orderId}": {
                    "parameters": [
                        { "name": "orderId", "in": "path", "required": true, "schema": { "type": "string" } }
                    ],
                    "get": {
                        "operationId": "getOrder",
                        "summary": "Fetch order by ID",
                        "tags": ["Orders"],
                        "parameters": [
                            { "name": "expand", "in": "query", "schema": { "type": "string", "example": "items" } }
                        ]
                    }
                },
                "/orders": {
                    "post": {
                        "operationId": "createOrder",
                        "summary": "Create a new order",
                        "tags": ["Orders"],
                        "requestBody": {
                            "required": true,
                            "content": {
                                "application/json": {
                                    "schema": { "$ref": "#/components/schemas/CreateOrder" }
                                }
                            }
                        }
                    }
                }
            }
        }"##;

        let tree = parse_openapi_json(spec).expect("parse openapi 3");
        assert_eq!(tree.kind, ApiSpecKind::OpenApi3);
        assert_eq!(tree.title, "Orders API");
        assert_eq!(tree.version.as_deref(), Some("1.2.0"));
        assert_eq!(tree.base_url.as_deref(), Some("https://api.example.com/v1"));
        assert_eq!(
            tree.security_schemes.get("bearerAuth").map(String::as_str),
            Some("http:bearer")
        );
        assert_eq!(tree.endpoints.len(), 2);

        let get_ep = tree
            .endpoints
            .iter()
            .find(|e| e.operation_id.as_deref() == Some("getOrder"))
            .expect("getOrder");
        let get_http = generate_http_request_for_endpoint(get_ep, "baseUrl");
        assert!(get_http.contains("GET {{baseUrl}}/orders/{{orderId}}?expand=items"));
        assert!(get_http.contains("Authorization: Bearer {{token}}"));

        let parsed_get = parse_http_document(&get_http);
        assert!(
            parsed_get.warnings.is_empty(),
            "warnings: {:?}",
            parsed_get.warnings
        );
        assert_eq!(parsed_get.requests.len(), 1);
        assert_eq!(parsed_get.requests[0].method, HttpMethod::Get);

        let post_ep = tree
            .endpoints
            .iter()
            .find(|e| e.operation_id.as_deref() == Some("createOrder"))
            .expect("createOrder");
        let post_http = generate_http_request_for_endpoint(post_ep, "baseUrl");
        assert!(post_http.contains("POST {{baseUrl}}/orders"));
        assert!(post_http.contains("Content-Type: application/json"));
        assert!(post_http.contains("user@example.com"));
        assert!(post_http.contains("\"quantity\": 3"));

        let parsed_post = parse_http_document(&post_http);
        assert!(
            parsed_post.warnings.is_empty(),
            "warnings: {:?}",
            parsed_post.warnings
        );
        assert_eq!(parsed_post.requests.len(), 1);
        assert_eq!(parsed_post.requests[0].method, HttpMethod::Post);
        assert!(parsed_post.requests[0].body.is_some());
    }

    #[test]
    fn parses_swagger2_spec_with_body_definition_and_api_key() {
        let spec = r##"{
            "swagger": "2.0",
            "info": { "title": "Legacy Petstore", "version": "2.0" },
            "host": "pets.example.com",
            "basePath": "/api",
            "schemes": ["https"],
            "securityDefinitions": {
                "apiKeyHeader": { "type": "apiKey", "in": "header", "name": "X-API-Key" }
            },
            "definitions": {
                "Pet": {
                    "type": "object",
                    "properties": { "name": { "type": "string", "example": "Fido" } }
                }
            },
            "paths": {
                "/pets": {
                    "post": {
                        "operationId": "addPet",
                        "security": [{ "apiKeyHeader": [] }],
                        "parameters": [
                            { "name": "body", "in": "body", "schema": { "$ref": "#/definitions/Pet" } }
                        ]
                    }
                }
            }
        }"##;

        let tree = parse_openapi_json(spec).expect("parse swagger 2");
        assert_eq!(tree.kind, ApiSpecKind::Swagger2);
        assert_eq!(
            tree.base_url.as_deref(),
            Some("https://pets.example.com/api")
        );
        assert_eq!(tree.endpoints.len(), 1);

        let http = generate_http_request_for_endpoint(&tree.endpoints[0], "baseUrl");
        assert!(http.contains("X-API-Key: {{apiKey}}"));
        assert!(http.contains("\"name\": \"Fido\""));
        let doc = parse_http_document(&http);
        assert!(doc.warnings.is_empty());
        assert_eq!(doc.requests.len(), 1);
    }

    #[test]
    fn parses_graphql_sdl_and_generates_valid_graphql_http_block() {
        let sdl = r#"
            # User domain schema
            """Represents an application user."""
            type User {
                id: ID!
                name: String!
                email: String
                posts: [Post!]!
            }

            type Post {
                id: ID!
                title: String!
            }

            type Query {
                user(id: ID!): User
                users(limit: Int = 20): [User!]!
            }

            type Mutation {
                createUser(name: String!, email: String!): User!
            }
        "#;

        let tree = parse_graphql_schema(sdl).expect("parse sdl");
        assert_eq!(tree.kind, ApiSpecKind::GraphQl);
        assert_eq!(tree.endpoints.len(), 3);

        let user_q = tree
            .endpoints
            .iter()
            .find(|e| e.operation_id.as_deref() == Some("user"))
            .expect("user query");
        assert_eq!(user_q.tags, vec!["Query"]);
        let http_text = generate_http_request_for_endpoint(user_q, "baseUrl");
        assert!(http_text.contains("GRAPHQL {{baseUrl}}/graphql"));
        assert!(http_text.contains("query User($id: ID!)"));
        assert!(http_text.contains("id\n"));
        assert!(http_text.contains("name\n"));
        assert!(http_text.contains("\"id\": \"{{id}}\""));

        let parsed = parse_http_document(&http_text);
        assert!(
            parsed.warnings.is_empty(),
            "warnings: {:?}",
            parsed.warnings
        );
        assert_eq!(parsed.requests.len(), 1);
        assert_eq!(parsed.requests[0].method, HttpMethod::Graphql);
        assert!(parsed.requests[0].body.is_some());
        assert!(parsed.requests[0].graphql_variables.is_some());
    }

    #[test]
    fn parses_graphql_introspection_json_and_generates_http_block() {
        let introspection = r#"{
            "data": {
                "__schema": {
                    "queryType": { "name": "Query" },
                    "mutationType": { "name": "Mutation" },
                    "types": [
                        {
                            "kind": "OBJECT",
                            "name": "Query",
                            "fields": [
                                {
                                    "name": "project",
                                    "description": "Lookup project",
                                    "args": [
                                        {
                                            "name": "slug",
                                            "type": { "kind": "NON_NULL", "ofType": { "kind": "SCALAR", "name": "String" } }
                                        }
                                    ],
                                    "type": { "kind": "OBJECT", "name": "Project" }
                                }
                            ]
                        },
                        {
                            "kind": "OBJECT",
                            "name": "Mutation",
                            "fields": [
                                {
                                    "name": "deleteProject",
                                    "args": [
                                        {
                                            "name": "id",
                                            "type": { "kind": "NON_NULL", "ofType": { "kind": "SCALAR", "name": "ID" } }
                                        }
                                    ],
                                    "type": { "kind": "SCALAR", "name": "Boolean" }
                                }
                            ]
                        },
                        {
                            "kind": "OBJECT",
                            "name": "Project",
                            "fields": [
                                { "name": "id", "type": { "kind": "SCALAR", "name": "ID" } },
                                { "name": "title", "type": { "kind": "SCALAR", "name": "String" } }
                            ]
                        }
                    ]
                }
            }
        }"#;

        let tree = parse_graphql_schema(introspection).expect("parse introspection");
        assert_eq!(tree.kind, ApiSpecKind::GraphQl);
        assert_eq!(tree.endpoints.len(), 2);

        let proj_http = generate_http_request_for_endpoint(&tree.endpoints[0], "apiHost");
        assert!(proj_http.contains("GRAPHQL {{apiHost}}/graphql"));
        assert!(proj_http.contains("query Project($slug: String!)"));
        assert!(proj_http.contains("title"));

        let parsed = parse_http_document(&proj_http);
        assert!(parsed.warnings.is_empty());
        assert_eq!(parsed.requests.len(), 1);
        assert_eq!(parsed.requests[0].method, HttpMethod::Graphql);
    }

    #[test]
    fn rejects_invalid_openapi_and_graphql_inputs_gracefully() {
        assert!(parse_openapi_json("not json").is_err());
        assert!(parse_openapi_json("{}").is_err());
        assert!(parse_graphql_schema("   ").is_err());
        assert!(parse_graphql_schema("type Foo { id: ID }").is_err());
    }
}
