//! GraphQL Schema Parser (SDL and Introspection JSON).

use super::{ApiEndpointNode, ApiExplorerTree, ApiParameterSpec, ApiSpecKind};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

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
