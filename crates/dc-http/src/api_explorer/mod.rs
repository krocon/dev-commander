//! OpenAPI 3.x, Swagger 2.0, and GraphQL (SDL & Introspection JSON) API Explorer
//! with `.http` request block generation (Prompt 039).

mod graphql;
mod http_gen;
mod openapi;
#[cfg(test)]
mod tests;

pub use graphql::parse_graphql_schema;
pub use http_gen::generate_http_request_for_endpoint;
pub use openapi::parse_openapi_json;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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
