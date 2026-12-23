//! Live IDE MCP Server host implementation (`IdeMcpHostImpl`) and thin async Tauri 2 IPC commands
//! for both the local Streamable HTTP IDE MCP Server and the upgraded MCP Client (`crates/dc-mcp`).

mod client_commands;
mod host;
mod host_editor_tools;
mod host_git_debug_tools;
mod host_lsp_search_tools;
mod server_commands;

pub use client_commands::*;
pub(crate) use host::IdeMcpHostImpl;
pub use server_commands::*;

use dc_core::{DcError, DcErrorCode};

pub(super) fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("task join error: {err}"))
}
