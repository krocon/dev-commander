//! Model Context Protocol (MCP) crate for Dev Commander (`crates/dc-mcp`).
//!
//! Provides:
//! - Real local Streamable HTTP IDE MCP Server (`127.0.0.1:0`, Bearer token, `Origin` check,
//!   `POST` + `GET` SSE + `DELETE`, atomic `0600` lockfile, live call log, approval gate)
//! - Upgraded MCP Client (`2025-11-25`..`2024-11-05` negotiation, OAuth 2.1 + PKCE + Keychain,
//!   custom headers + `${VAR}` expansion, Resources, Prompts, Elicitation, `tools/list_changed`)
//! - Project config discovery (`.mcp.json`, `.vscode/mcp.json`) with SHA-256 approval hashes
//! - External client config import preview (Claude Desktop & Cursor)
//! - Real `dc mcp` stdio-to-Streamable-HTTP bridge

pub mod bridge;
pub mod client;
pub mod config_import;
pub mod models;
pub mod oauth;
pub mod security;
pub mod server;

pub use bridge::{
    discover_running_ide_mcp_server, resolve_bridge_lockfile_path, run_stdio_bridge,
    run_stdio_bridge_io,
};
pub use client::McpClientManager;
pub use config_import::{
    default_external_mcp_config_paths, discover_project_mcp_servers, parse_mcp_json_servers,
    scan_external_mcp_imports, scan_external_mcp_imports_from_paths,
};
pub use models::{
    ExternalMcpImportCandidate, IDE_MCP_LOCKFILE_NAME, IdeMcpApprovalRequest, IdeMcpCallLogEntry,
    IdeMcpCallStatus, IdeMcpClientConfigSnippet, IdeMcpClientInfo, IdeMcpLockfile,
    IdeMcpServerConfig, IdeMcpServerEvent, IdeMcpServerStatus, MCP_LATEST_PROTOCOL_VERSION,
    MCP_PROJECT_APPROVALS_FILE_NAME, MCP_SERVERS_FILE_NAME, MCP_SUPPORTED_PROTOCOL_VERSIONS,
    McpAuthKind, McpClientEvent, McpClientSnippetKind, McpElicitationAction, McpElicitationMode,
    McpElicitationRequest, McpElicitationResponse, McpIdeToolDescriptor, McpOAuthConfig,
    McpOAuthStartResult, McpProjectApprovalRecord, McpPromptArgument, McpPromptGetResult,
    McpPromptInfo, McpPromptMessage, McpResourceContent, McpResourceInfo, McpServerConfig,
    McpServerHealth, McpServerSource, McpServerStatus, McpToolCallResult, McpToolInfo,
    McpTransportKind, ProjectMcpServerEntry,
};
pub use oauth::{
    AuthorizationServerMetadata, OAuthTokenRecord, PendingOAuthFlow, ProtectedResourceMetadata,
    compute_pkce_s256_challenge, delete_oauth_token_record, discover_oauth_metadata,
    load_oauth_token_record, parse_www_authenticate_resource_metadata, read_bounded_response_bytes,
    refresh_oauth_token, save_oauth_token_record, start_oauth_pkce_flow,
};
pub use security::{
    InMemoryMcpSecretStore, McpSecretStore, approve_project_mcp_server,
    compute_mcp_server_signature, constant_time_eq, current_epoch_ms, encode_base64url_nopad,
    encode_hex_lower, expand_env_placeholders, expand_env_placeholders_with,
    generate_random_base64url, generate_random_hex, ide_mcp_lockfile_path, is_loopback_host,
    is_project_mcp_server_approved, is_valid_env_var_name, list_extension_mcp_servers,
    load_mcp_servers, load_mcp_servers_with_trust, load_project_mcp_approvals,
    looks_like_raw_secret, oauth_keychain_account, read_ide_mcp_lockfile, redact_secrets_in_text,
    remove_ide_mcp_lockfile_if_owned, save_mcp_servers, sha256_hex, sync_extension_mcp_servers,
    validate_ide_server_origin, validate_mcp_server, validate_mcp_url, write_ide_mcp_lockfile,
};
pub use server::{
    IdeMcpHost, IdeMcpHostFuture, IdeMcpServerManager, IdeMcpToolSpec, ide_mcp_tool_catalog,
    list_active_ide_tools, list_exposed_ide_tools,
};
