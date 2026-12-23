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
