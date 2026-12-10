//! Pure, Tauri-free Agent Client Protocol (ACP v1) host, registry, and MCP bridge (`crates/dc-acp`).

pub mod client;
pub mod host;
pub mod manager;
pub mod mcp_bridge;
pub mod models;
pub mod process;
pub mod registry;
pub mod terminal;

pub use client::{AcpSession, AcpSessionLaunchConfig};
pub use host::{
    AcpHost, HostFuture, build_acp_diff_item, handle_read_text_file, handle_write_text_file,
    slice_text_lines, to_workspace_rel_path, validate_acp_file_access,
};
pub use manager::AcpSessionManager;
pub use mcp_bridge::{IdeMcpServerEndpoint, build_acp_mcp_servers};
pub use models::{
    AcpAgentDescriptor, AcpAgentSource, AcpAvailableCommand, AcpConfigChoice, AcpConfigOption,
    AcpCustomAgentSpec, AcpDefaultMcpSettings, AcpDiffHunkDto, AcpDiffItem, AcpEvent,
    AcpPermissionDecision, AcpPermissionOptionDto, AcpPermissionRequestDto, AcpPlanStepDto,
    AcpPromptAttachment, AcpPromptAttachmentKind, AcpPromptTurnResult, AcpRegistrySettings,
    AcpSessionInfo, AcpSessionMode, AcpSessionStatus, AcpStartSessionRequest, AcpToolCallDto,
    AcpToolLocationDto, AcpUsageSnapshot, DEFAULT_PUBLIC_ACP_REGISTRY_URL,
};
pub use process::{AcpChildProcess, StderrRingBuffer};
pub use registry::{
    ACP_CONFIG_FILE_NAME, detect_builtin_agents, discover_agents, discover_agents_with_trust,
    fetch_public_registry, find_executable_in_path, list_extension_acp_agents, load_project_agents,
    load_user_registry_settings, parse_public_registry_json, resolve_command_path,
    resolve_command_path_in_workspace, save_user_registry_settings, sync_extension_acp_agents,
    validate_https_registry_url, validate_registry_settings,
};
pub use terminal::{AcpTerminalExit, AcpTerminalManager, AcpTerminalOutputSnapshot};
