//! `.http` request block generator for API Explorer endpoints.

use super::{ApiEndpointNode, ApiParameterSpec};
use std::fmt::Write as _;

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
