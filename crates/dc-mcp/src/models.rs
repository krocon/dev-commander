//! Shared domain models and `ts-rs` IPC DTOs for `crates/dc-mcp`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Preferred MCP protocol version advertised by Dev Commander client & IDE server.
pub const MCP_LATEST_PROTOCOL_VERSION: &str = "2025-11-25";

/// Supported MCP protocol versions ordered from newest to oldest for negotiation.
pub const MCP_SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &[
    "2026-07-28",
    "2025-11-25",
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
];

/// Persistent filename for user-configured MCP client servers inside `<config_dir>`.
pub const MCP_SERVERS_FILE_NAME: &str = "mcp_servers.json";

/// Persistent filename for project-scoped MCP server approval hashes inside `<config_dir>`.
pub const MCP_PROJECT_APPROVALS_FILE_NAME: &str = "mcp_project_approvals.json";

/// Atomic discovery lockfile written while the local IDE MCP server is running.
pub const IDE_MCP_LOCKFILE_NAME: &str = "ide-mcp-server.json";

/// Transport protocol used to communicate with an external MCP server.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum McpTransportKind {
    #[default]
    Stdio,
    /// Legacy SSE or Streamable HTTP endpoint (normalized transparently at runtime).
    Sse,
    /// Modern MCP Streamable HTTP transport (`POST` + `GET` SSE + `DELETE`).
    StreamableHttp,
}

impl McpTransportKind {
    pub fn is_http(self) -> bool {
        matches!(self, Self::Sse | Self::StreamableHttp)
    }
}

/// Authentication mechanism for remote HTTP/Streamable-HTTP MCP servers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum McpAuthKind {
    #[default]
    None,
    /// Bearer token resolved from `${ENV_VAR}` or OS Keychain reference (never stored raw).
    Bearer,
    /// OAuth 2.1 + PKCE (RFC 9728 / RFC 8414 / RFC 7591) with tokens in OS Keychain.
    OAuth2,
}

/// Optional OAuth 2.1 configuration for an MCP server.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct McpOAuthConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub client_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scopes: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub authorization_server: Option<String>,
}

/// Origin of an MCP server configuration entry.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum McpServerSource {
    #[default]
    User,
    ProjectMcpJson,
    ProjectVscodeMcpJson,
    ImportedClaudeDesktop,
    ImportedCursor,
}

impl McpServerSource {
    pub fn is_project_scoped(self) -> bool {
        matches!(self, Self::ProjectMcpJson | Self::ProjectVscodeMcpJson)
    }
}

/// Persistent configuration for an external MCP server.
///
/// Never stores raw secrets on disk; headers and bearer tokens must use `${ENV_VAR}` placeholders
/// or OS Keychain references via OAuth.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct McpServerConfig {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    pub enabled: bool,
    #[serde(default)]
    pub expose_ide_context_opt_in: bool,
    #[serde(default)]
    pub transport: McpTransportKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub auth_kind: McpAuthKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub bearer_token_env_var: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub oauth: Option<McpOAuthConfig>,
    #[serde(default)]
    pub source: McpServerSource,
}

/// Lifecycle state of a managed MCP server connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum McpServerHealth {
    Stopped,
    Starting,
    Running,
    AuthRequired,
    Error,
}

/// Live status snapshot of a managed MCP server connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct McpServerStatus {
    pub server_id: String,
    pub transport: McpTransportKind,
    pub health: McpServerHealth,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub server_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub server_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub protocol_version: Option<String>,
    pub tool_count: usize,
    pub resource_count: usize,
    #[serde(default)]
    pub prompt_count: usize,
    #[serde(default)]
    pub oauth_authenticated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub recent_stderr: Vec<String>,
}

/// Tool descriptor returned by an MCP server's `tools/list` JSON-RPC method.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct McpToolInfo {
    pub server_id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub input_schema: Value,
}

/// Result returned by an MCP server's `tools/call` JSON-RPC method.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct McpToolCallResult {
    pub server_id: String,
    pub tool_name: String,
    pub is_error: bool,
    pub content_text: String,
    pub raw_content: Value,
}

/// Resource descriptor returned by an MCP server's `resources/list` JSON-RPC method.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct McpResourceInfo {
    pub server_id: String,
    pub uri: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub mime_type: Option<String>,
}

/// Content returned by an MCP server's `resources/read` JSON-RPC method.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct McpResourceContent {
    pub server_id: String,
    pub uri: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub mime_type: Option<String>,
    pub text: String,
}

/// Argument definition for an MCP prompt (`prompts/list`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct McpPromptArgument {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub description: Option<String>,
    #[serde(default)]
    pub required: bool,
}

/// Prompt descriptor returned by an MCP server's `prompts/list` JSON-RPC method.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct McpPromptInfo {
    pub server_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub description: Option<String>,
    #[serde(default)]
    pub arguments: Vec<McpPromptArgument>,
}

/// Single rendered prompt message returned by `prompts/get`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct McpPromptMessage {
    pub role: String,
    pub text: String,
}

/// Result returned by an MCP server's `prompts/get` JSON-RPC method.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct McpPromptGetResult {
    pub server_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub description: Option<String>,
    pub messages: Vec<McpPromptMessage>,
}

/// Mode of an MCP `elicitation/create` request (`2025-11-25`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum McpElicitationMode {
    #[default]
    Form,
    Url,
}

/// User decision action for an MCP `elicitation/create` request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum McpElicitationAction {
    Accept,
    Decline,
    Cancel,
}

/// Pending `elicitation/create` request emitted from a connected MCP server to the IDE UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct McpElicitationRequest {
    pub request_id: String,
    pub server_id: String,
    pub server_name: String,
    pub mode: McpElicitationMode,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub requested_schema: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub target_host: Option<String>,
}

/// User response returned to an MCP server's `elicitation/create` request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct McpElicitationResponse {
    pub action: McpElicitationAction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub content: Option<Value>,
}

/// Result returned when starting an OAuth 2.1 + PKCE browser flow for an MCP server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct McpOAuthStartResult {
    pub server_id: String,
    pub authorization_url: String,
    pub callback_port: u16,
    pub completed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub message: Option<String>,
}

/// Live events emitted from the MCP client runtime to the IDE WebView.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum McpClientEvent {
    ToolsListChanged {
        server_id: String,
        tools: Vec<McpToolInfo>,
    },
    PromptsListChanged {
        server_id: String,
        prompts: Vec<McpPromptInfo>,
    },
    ResourcesListChanged {
        server_id: String,
        resources: Vec<McpResourceInfo>,
    },
    ElicitationRequested {
        request: McpElicitationRequest,
    },
    ServerStatusChanged {
        status: McpServerStatus,
    },
}

// ---------------------------------------------------------------------------
// IDE MCP Server DTOs (Local Streamable HTTP Server + `dc mcp` Bridge)
// ---------------------------------------------------------------------------

/// Descriptor for an IDE context/action tool exposed by the local IDE MCP Server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct McpIdeToolDescriptor {
    pub name: String,
    pub title: String,
    pub description: String,
    #[serde(default)]
    pub category: String,
    pub read_only: bool,
    pub requires_opt_in: bool,
}

/// Runtime configuration for the local IDE MCP Server.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct IdeMcpServerConfig {
    /// When false (default), only read-only tools are advertised and callable.
    #[serde(default)]
    pub allow_write_tools: bool,
}

/// Connected client entry tracked by the IDE MCP Server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct IdeMcpClientInfo {
    pub session_id: String,
    pub client_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub client_version: Option<String>,
    pub protocol_version: String,
    pub connected_at_ms: u64,
    pub last_seen_ms: u64,
    pub call_count: u64,
}

/// Outcome of a single MCP tool invocation recorded in the IDE MCP Server call log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum IdeMcpCallStatus {
    Ok,
    Denied,
    Error,
}

/// Live call log entry recorded by the IDE MCP Server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct IdeMcpCallLogEntry {
    pub id: String,
    pub timestamp_ms: u64,
    pub session_id: String,
    pub client_name: String,
    pub tool_name: String,
    pub read_only: bool,
    pub duration_ms: u64,
    pub status: IdeMcpCallStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub error_message: Option<String>,
}

/// Pending approval prompt emitted when an external MCP client invokes a write/execute IDE tool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct IdeMcpApprovalRequest {
    pub request_id: String,
    pub session_id: String,
    pub client_name: String,
    pub tool_name: String,
    pub tool_title: String,
    pub summary: String,
    pub arguments_preview: String,
}

/// Live status snapshot of the local IDE MCP Server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct IdeMcpServerStatus {
    pub running: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub url: Option<String>,
    pub protocol_version: String,
    pub allow_write_tools: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub lockfile_path: Option<String>,
    pub exposed_tool_count: usize,
    pub connected_clients: Vec<IdeMcpClientInfo>,
    pub total_calls: u64,
}

/// Live events emitted from the IDE MCP Server to the IDE WebView.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum IdeMcpServerEvent {
    StatusChanged {
        status: IdeMcpServerStatus,
    },
    CallLogged {
        entry: IdeMcpCallLogEntry,
    },
    ApprovalRequested {
        request: IdeMcpApprovalRequest,
    },
    OpenFileRequested {
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        line: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        column: Option<u32>,
    },
    ShowDiffRequested {
        title: String,
        left_label: String,
        right_label: String,
        left_content: String,
        right_content: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        file_path: Option<String>,
    },
}

/// On-disk discovery lockfile written atomically with mode `0600` (Unix).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdeMcpLockfile {
    pub pid: u32,
    pub port: u16,
    pub url: String,
    pub token: String,
    pub protocol_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_root: Option<String>,
    pub started_at_ms: u64,
}

/// Supported external client targets for "Copy MCP Configuration".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum McpClientSnippetKind {
    ClaudeCode,
    Codex,
    Cursor,
    VsCode,
    GenericMcpJson,
}

/// Ready-to-paste client configuration snippet for connecting to Dev Commander's IDE MCP Server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct IdeMcpClientConfigSnippet {
    pub client_kind: McpClientSnippetKind,
    pub title: String,
    pub target_path_hint: String,
    pub format: String,
    pub content: String,
    pub notes: String,
}

// ---------------------------------------------------------------------------
// Project Discovery & External Import DTOs
// ---------------------------------------------------------------------------

/// Discovered project-scoped MCP server entry (`.mcp.json` or `.vscode/mcp.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMcpServerEntry {
    pub config: McpServerConfig,
    pub source_file: String,
    /// Deterministic SHA-256 over the executable/network spec; changes require re-approval.
    pub signature_sha256: String,
    pub approved: bool,
    pub workspace_trusted: bool,
}

/// Candidate MCP server discovered in an external tool config (Claude Desktop / Cursor).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExternalMcpImportCandidate {
    pub source: McpServerSource,
    pub source_path: String,
    pub config: McpServerConfig,
    pub already_configured: bool,
}

/// Persistent approval record binding a workspace + server id to a verified spec SHA-256.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpProjectApprovalRecord {
    pub workspace_root: String,
    pub server_id: String,
    pub signature_sha256: String,
    pub approved_at_ms: u64,
}
