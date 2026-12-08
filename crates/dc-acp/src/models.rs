//! Typed, `ts-rs`-exported domain and IPC models for the Agent Client Protocol (ACP) host.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Origin of an ACP agent entry in the Dev Commander registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum AcpAgentSource {
    Builtin,
    ProjectConfig,
    UserConfig,
    RemoteRegistry,
}

/// Resolved descriptor of an available or installable ACP agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AcpAgentDescriptor {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub version: Option<String>,
    pub source: AcpAgentSource,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    pub installed: bool,
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub resolved_binary: Option<String>,
    pub install_hint: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub homepage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub requires_runtime: Option<String>,
    pub runtime_available: bool,
    pub requires_workspace_trust: bool,
}

/// Custom ACP agent entry compatible with JetBrains/Zed `acp.json` (`agent_servers`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AcpCustomAgentSpec {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub description: Option<String>,
}

/// Default MCP forwarding policy stored in `acp.json` (`default_mcp_settings`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AcpDefaultMcpSettings {
    #[serde(default = "default_true", alias = "use_custom_mcp")]
    pub use_custom_mcp: bool,
    #[serde(default = "default_true", alias = "use_idea_mcp")]
    pub use_ide_mcp: bool,
}

fn default_true() -> bool {
    true
}

impl Default for AcpDefaultMcpSettings {
    fn default() -> Self {
        Self {
            use_custom_mcp: true,
            use_ide_mcp: true,
        }
    }
}

/// Default official ACP Registry CDN URL.
pub const DEFAULT_PUBLIC_ACP_REGISTRY_URL: &str =
    "https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json";

/// Persisted user-level ACP registry settings (`<app_config_dir>/acp.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AcpRegistrySettings {
    #[serde(default)]
    pub public_registry_enabled: bool,
    #[serde(default = "default_public_registry_url")]
    pub registry_url: String,
    #[serde(default)]
    pub default_mcp_settings: AcpDefaultMcpSettings,
    #[serde(default)]
    pub agent_servers: BTreeMap<String, AcpCustomAgentSpec>,
}

fn default_public_registry_url() -> String {
    DEFAULT_PUBLIC_ACP_REGISTRY_URL.to_string()
}

impl Default for AcpRegistrySettings {
    fn default() -> Self {
        Self {
            public_registry_enabled: false,
            registry_url: default_public_registry_url(),
            default_mcp_settings: AcpDefaultMcpSettings::default(),
            agent_servers: BTreeMap::new(),
        }
    }
}

/// Kind of context attachment forwarded as ACP `ContentBlock` in `session/prompt`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum AcpPromptAttachmentKind {
    File,
    Selection,
    ResourceLink,
    Image,
}

/// Context attachment supplied by the UI (@-mention, open selection, file, image).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AcpPromptAttachment {
    pub kind: AcpPromptAttachmentKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub uri: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub mime_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub data_base64: Option<String>,
}

/// Request payload to start (or load) an ACP agent session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AcpStartSessionRequest {
    pub agent_id: String,
    pub workspace_root: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub resume_acp_session_id: Option<String>,
    #[serde(default)]
    pub extra_env: BTreeMap<String, String>,
}

/// Lifecycle state of an ACP agent session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum AcpSessionStatus {
    Connecting,
    Ready,
    Running,
    AwaitingPermission,
    Exited,
    Crashed,
    Error,
}

/// Session mode offered by an ACP agent (`modes.availableModes`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AcpSessionMode {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub description: Option<String>,
}

/// Selectable choice within an ACP `SessionConfigOption`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AcpConfigChoice {
    pub value: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub group: Option<String>,
}

/// Session configuration option exposed by an ACP agent (e.g. model, mode, thought_level).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AcpConfigOption {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub category: Option<String>,
    pub kind: String,
    pub current_value: String,
    #[serde(default)]
    pub choices: Vec<AcpConfigChoice>,
}

/// Slash command advertised by an ACP agent (`available_commands_update`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AcpAvailableCommand {
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub input_hint: Option<String>,
}

/// Context window & cost metrics reported by an ACP agent (`usage_update` or `PromptResponse.usage`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AcpUsageSnapshot {
    pub used_tokens: u64,
    pub context_window: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub input_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub output_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub cached_read_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub thought_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub cost_amount: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub cost_currency: Option<String>,
}

/// Snapshot of an active ACP session returned to the frontend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AcpSessionInfo {
    pub session_id: String,
    pub acp_session_id: String,
    pub agent_id: String,
    pub agent_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub agent_version: Option<String>,
    pub workspace_root: String,
    pub status: AcpSessionStatus,
    #[serde(default)]
    pub modes: Vec<AcpSessionMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub current_mode_id: Option<String>,
    #[serde(default)]
    pub config_options: Vec<AcpConfigOption>,
    #[serde(default)]
    pub available_commands: Vec<AcpAvailableCommand>,
    pub supports_load_session: bool,
    pub supports_embedded_context: bool,
    pub supports_image: bool,
    #[serde(default)]
    pub forwarded_mcp_servers: Vec<String>,
    #[serde(default)]
    pub stderr_tail: Vec<String>,
}

/// Plan step received via `plan` or `plan_update`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AcpPlanStepDto {
    pub id: String,
    pub content: String,
    pub priority: String,
    pub status: String,
}

/// File location referenced by an ACP tool call (powers "Follow Agent").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AcpToolLocationDto {
    pub path: String,
    pub rel_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub line: Option<u32>,
}

/// Granular line-based diff hunk inside an [`AcpDiffItem`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AcpDiffHunkDto {
    pub id: String,
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    pub old_text: String,
    pub new_text: String,
}

/// File diff reported by an ACP tool call or `fs/write_text_file`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AcpDiffItem {
    pub path: String,
    pub rel_path: String,
    pub old_text: String,
    pub new_text: String,
    pub added_lines: usize,
    pub removed_lines: usize,
    #[serde(default)]
    pub hunks: Vec<AcpDiffHunkDto>,
    #[serde(default)]
    pub existed_before: bool,
    #[serde(default)]
    pub applied_to_disk: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub tool_call_id: Option<String>,
}

/// Tool call card state streamed via `tool_call` / `tool_call_update`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AcpToolCallDto {
    pub tool_call_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub name: Option<String>,
    pub kind: String,
    pub status: String,
    #[serde(default)]
    pub locations: Vec<AcpToolLocationDto>,
    #[serde(default)]
    pub diffs: Vec<AcpDiffItem>,
    #[serde(default)]
    pub terminal_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub text_preview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub raw_input_preview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub raw_output_preview: Option<String>,
}

/// Single user-selectable option inside `session/request_permission`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AcpPermissionOptionDto {
    pub option_id: String,
    pub name: String,
    pub kind: String,
}

/// Permission dialog payload sent to the frontend UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AcpPermissionRequestDto {
    pub request_id: String,
    pub session_id: String,
    pub tool_call_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub tool_name: Option<String>,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub preview: Option<String>,
    pub options: Vec<AcpPermissionOptionDto>,
}

/// User decision returned to `session/request_permission`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "camelCase")]
pub enum AcpPermissionDecision {
    Selected { option_id: String },
    Cancelled,
}

/// Result returned when a `session/prompt` turn completes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AcpPromptTurnResult {
    pub session_id: String,
    pub stop_reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub usage: Option<AcpUsageSnapshot>,
}

/// Streaming event union delivered from `dc-acp` to the UI via Tauri Channel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AcpEvent {
    #[serde(rename_all = "camelCase")]
    SessionStateChanged {
        session_id: String,
        status: AcpSessionStatus,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        detail: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    MessageDelta { session_id: String, text: String },
    #[serde(rename_all = "camelCase")]
    ThoughtDelta { session_id: String, text: String },
    #[serde(rename_all = "camelCase")]
    PlanUpdated {
        session_id: String,
        steps: Vec<AcpPlanStepDto>,
    },
    #[serde(rename_all = "camelCase")]
    ToolCall {
        session_id: String,
        call: AcpToolCallDto,
    },
    #[serde(rename_all = "camelCase")]
    ToolCallUpdate {
        session_id: String,
        call: AcpToolCallDto,
    },
    #[serde(rename_all = "camelCase")]
    DiffReported {
        session_id: String,
        diff: AcpDiffItem,
    },
    #[serde(rename_all = "camelCase")]
    FileLocationTouched {
        session_id: String,
        path: String,
        rel_path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        line: Option<u32>,
    },
    #[serde(rename_all = "camelCase")]
    TerminalOutput {
        session_id: String,
        terminal_id: String,
        output: String,
        exited: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        exit_code: Option<i32>,
    },
    #[serde(rename_all = "camelCase")]
    PermissionRequested {
        session_id: String,
        request: AcpPermissionRequestDto,
    },
    #[serde(rename_all = "camelCase")]
    ModesUpdated {
        session_id: String,
        modes: Vec<AcpSessionMode>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        current_mode_id: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    ConfigOptionsUpdated {
        session_id: String,
        config_options: Vec<AcpConfigOption>,
    },
    #[serde(rename_all = "camelCase")]
    AvailableCommandsUpdated {
        session_id: String,
        commands: Vec<AcpAvailableCommand>,
    },
    #[serde(rename_all = "camelCase")]
    UsageUpdated {
        session_id: String,
        usage: AcpUsageSnapshot,
    },
    #[serde(rename_all = "camelCase")]
    StderrLine { session_id: String, line: String },
    #[serde(rename_all = "camelCase")]
    TurnCompleted {
        session_id: String,
        stop_reason: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        usage: Option<AcpUsageSnapshot>,
    },
    #[serde(rename_all = "camelCase")]
    Error { session_id: String, message: String },
}
