use crate::models::{McpIdeToolDescriptor, McpServerConfig, looks_like_raw_secret};
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_json, read_json_optional};
use std::path::Path;

/// Persistent filename stored inside the Dev Commander configuration directory.
pub const MCP_SERVERS_FILE_NAME: &str = "mcp_servers.json";

/// Loads configured MCP servers from `<config_dir>/mcp_servers.json`.
///
/// Returns an empty list if the file does not exist yet.
pub fn load_mcp_servers(config_dir: &Path) -> DcResult<Vec<McpServerConfig>> {
    let target = config_dir.join(MCP_SERVERS_FILE_NAME);
    Ok(read_json_optional(&target)?.unwrap_or_default())
}

/// Validates and atomically persists MCP server configurations to `<config_dir>/mcp_servers.json`.
pub fn save_mcp_servers(config_dir: &Path, servers: &[McpServerConfig]) -> DcResult<()> {
    for server in servers {
        validate_mcp_server(server)?;
    }
    let target = config_dir.join(MCP_SERVERS_FILE_NAME);
    atomic_write_json(&target, &servers)
}

/// Validates an individual MCP server configuration and prevents plaintext secret persistence.
pub fn validate_mcp_server(server: &McpServerConfig) -> DcResult<()> {
    if server.id.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "MCP server id must not be empty",
        ));
    }
    if server.name.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "MCP server name must not be empty",
        ));
    }
    if server.command.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "MCP server command must not be empty",
        ));
    }
    for arg in &server.args {
        if looks_like_raw_secret(arg) {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "MCP server args must not contain raw API keys or bearer tokens; pass environment variables instead",
            ));
        }
    }
    Ok(())
}

/// Returns the list of IDE context tools exposed over MCP.
///
/// Enforces an explicit opt-in security boundary: returns an empty list unless `opt_in == true`.
pub fn list_exposed_ide_tools(opt_in: bool) -> Vec<McpIdeToolDescriptor> {
    if !opt_in {
        return Vec::new();
    }

    vec![
        McpIdeToolDescriptor {
            name: "ide_get_open_files".to_string(),
            title: "Read Open Editor Files".to_string(),
            description: "Lists currently open editor tabs and returns bounded previews of active workspace buffers.".to_string(),
            read_only: true,
            requires_opt_in: true,
        },
        McpIdeToolDescriptor {
            name: "ide_get_diagnostics".to_string(),
            title: "Read LSP Diagnostics".to_string(),
            description: "Returns current compiler, TypeScript, and Rust Clippy diagnostics for open workspace files.".to_string(),
            read_only: true,
            requires_opt_in: true,
        },
        McpIdeToolDescriptor {
            name: "ide_get_selection".to_string(),
            title: "Read Active Selection".to_string(),
            description: "Returns the active editor selection and surrounding line numbers for targeted assistance.".to_string(),
            read_only: true,
            requires_opt_in: true,
        },
        McpIdeToolDescriptor {
            name: "ide_get_git_diff".to_string(),
            title: "Read Working Tree Diff".to_string(),
            description: "Returns staged or unstaged git diff hunks for the active workspace repository.".to_string(),
            read_only: true,
            requires_opt_in: true,
        },
    ]
}

/// Returns the exposed IDE context tools for a specific MCP server config.
///
/// Both `server.enabled` and `server.expose_ide_context_opt_in` must be `true`.
pub fn list_exposed_tools_for_server(server: &McpServerConfig) -> Vec<McpIdeToolDescriptor> {
    list_exposed_ide_tools(server.enabled && server.expose_ide_context_opt_in)
}
