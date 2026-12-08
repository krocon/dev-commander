//! MCP client/server facade re-exporting `crates/dc-mcp` and adapting `dc-ai`'s OS keyring
//! [`SecretStore`] to [`dc_mcp::McpSecretStore`].

use crate::agent::redact_agent_secrets;
use crate::credentials::SecretStore;
use dc_core::DcResult;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;

pub use dc_mcp::{
    MCP_LATEST_PROTOCOL_VERSION, MCP_SERVERS_FILE_NAME, McpClientManager, McpIdeToolDescriptor,
    McpSecretStore, McpServerConfig, list_exposed_ide_tools, load_mcp_servers, save_mcp_servers,
    validate_mcp_server,
};

/// Bridges any `dc_ai::credentials::SecretStore` (e.g. `CachedSecretStore<OsKeyringStore>`)
/// into `dc_mcp::McpSecretStore` so MCP OAuth 2.1 tokens live in the native OS Keychain.
pub struct SecretStoreMcpAdapter<S: SecretStore> {
    inner: Arc<S>,
}

impl<S: SecretStore> SecretStoreMcpAdapter<S> {
    pub fn new(inner: Arc<S>) -> Self {
        Self { inner }
    }
}

impl<S: SecretStore> McpSecretStore for SecretStoreMcpAdapter<S> {
    fn get_secret(&self, account: &str) -> DcResult<Option<String>> {
        self.inner.get_secret(account)
    }

    fn set_secret(&self, account: &str, secret: &str) -> DcResult<()> {
        self.inner.set_secret(account, secret)
    }

    fn delete_secret(&self, account: &str) -> DcResult<bool> {
        self.inner.delete_secret(account)
    }
}

/// Returns the exposed IDE context tools for a specific MCP server config.
///
/// Both `server.enabled` and `server.expose_ide_context_opt_in` must be `true`.
pub fn list_exposed_tools_for_server(server: &McpServerConfig) -> Vec<McpIdeToolDescriptor> {
    list_exposed_ide_tools(server.enabled && server.expose_ide_context_opt_in)
}

/// Bounded read-only IDE context snapshot retained for lightweight unit-test dispatchers.
/// Production IDE MCP serving runs live through `dc_mcp::IdeMcpServerManager` + `IdeMcpHost`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdeMcpBridgeSnapshot {
    pub open_files: Vec<String>,
    pub diagnostics_summary: String,
    pub active_selection: String,
    pub git_diff: String,
}

/// Pure JSON-RPC helper kept for backwards-compatible unit testing; live IDE MCP traffic is
/// served by `dc_mcp::IdeMcpServerManager`.
pub fn handle_ide_bridge_jsonrpc(
    request: &Value,
    opt_in: bool,
    snapshot: &IdeMcpBridgeSnapshot,
) -> Value {
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let method = request.get("method").and_then(Value::as_str).unwrap_or("");

    match method {
        "initialize" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": MCP_LATEST_PROTOCOL_VERSION,
                "capabilities": { "tools": {} },
                "serverInfo": {
                    "name": "dev-commander-ide-bridge",
                    "version": env!("CARGO_PKG_VERSION"),
                },
            },
        }),
        "tools/list" => {
            let tools: Vec<Value> = list_exposed_ide_tools(opt_in)
                .into_iter()
                .map(|t| {
                    json!({
                        "name": t.name,
                        "description": t.description,
                        "inputSchema": { "type": "object", "properties": {} },
                    })
                })
                .collect();
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "tools": tools },
            })
        }
        "tools/call" => {
            if !opt_in {
                return json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": {
                        "code": -32001,
                        "message": "IDE MCP context exposure is disabled; enable explicit opt-in first.",
                    },
                });
            }
            let tool_name = request
                .get("params")
                .and_then(|p| p.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let raw_text = match tool_name {
                "ide_get_open_files" => snapshot.open_files.join("\n"),
                "ide_get_diagnostics" => snapshot.diagnostics_summary.clone(),
                "ide_get_selection" => snapshot.active_selection.clone(),
                "ide_get_git_diff" => snapshot.git_diff.clone(),
                other => {
                    return json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {
                            "code": -32601,
                            "message": format!("Unknown IDE MCP tool: {other}"),
                        },
                    });
                }
            };
            let (clean, _) = redact_agent_secrets(&raw_text);
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "content": [{ "type": "text", "text": clean }],
                    "isError": false,
                },
            })
        }
        other => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": -32601,
                "message": format!("Unsupported MCP method: {other}"),
            },
        }),
    }
}
