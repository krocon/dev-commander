//! Serializable domain DTOs shared across `dc-debug`, Tauri IPC commands, and Angular UI panels.

use crate::protocol::DapCapabilities;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Supported Debug Adapter Protocol backend kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum DebugAdapterKind {
    Node,
    Browser,
    Python,
    CodeLldb,
    LldbDap,
    Gdb,
    Go,
    Java,
    Mock,
}

impl DebugAdapterKind {
    /// Canonical DAP `adapterID` string sent during `initialize`.
    pub fn adapter_id(self) -> &'static str {
        match self {
            Self::Node => "pwa-node",
            Self::Browser => "pwa-chrome",
            Self::Python => "debugpy",
            Self::CodeLldb => "lldb",
            Self::LldbDap => "lldb-dap",
            Self::Gdb => "gdb",
            Self::Go => "delve",
            Self::Java => "java",
            Self::Mock => "mock",
        }
    }

    /// Human-readable adapter label for UI dropdowns and status badges.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Node => "Node.js / JS / TS",
            Self::Browser => "Browser (Chrome / Edge)",
            Self::Python => "Python (debugpy)",
            Self::CodeLldb => "CodeLLDB (Rust / Native)",
            Self::LldbDap => "LLDB-DAP (Rust / Native)",
            Self::Gdb => "GDB DAP (Rust / Native)",
            Self::Go => "Go (Delve DAP)",
            Self::Java => "Java (java-debug / jdtls)",
            Self::Mock => "Mock DAP Adapter (Simulated)",
        }
    }

    /// Resolves a VS Code or Dev Commander `launch.json` `"type"` field to a [`DebugAdapterKind`].
    pub fn from_launch_type(launch_type: &str) -> Option<Self> {
        match launch_type.trim().to_ascii_lowercase().as_str() {
            "node" | "pwa-node" | "node-terminal" | "vitest" | "ts-node" | "deno" | "bun" => {
                Some(Self::Node)
            }
            "chrome" | "pwa-chrome" | "msedge" | "pwa-msedge" | "browser" => Some(Self::Browser),
            "python" | "debugpy" => Some(Self::Python),
            "lldb" | "codelldb" => Some(Self::CodeLldb),
            "lldb-dap" | "lldb-vscode" => Some(Self::LldbDap),
            "gdb" | "cppdbg" => Some(Self::Gdb),
            "go" | "delve" | "dlv" => Some(Self::Go),
            "java" | "java-debug" => Some(Self::Java),
            "mock" | "dc-mock" => Some(Self::Mock),
            _ => None,
        }
    }
}

/// Wire transport spoken by a debug adapter binary.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum AdapterTransportKind {
    #[default]
    Stdio,
    TcpServer,
    TcpAttach,
}

/// Where a debug adapter executable was discovered on the host machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum AdapterDiscoverySource {
    IdeManaged,
    WorkspaceNodeModules,
    SystemPath,
    XcodeToolchain,
    VsCodeExtension,
    Builtin,
}

/// A discovered debug adapter binary and launch command metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DetectedDebugAdapter {
    pub kind: DebugAdapterKind,
    pub name: String,
    pub command: PathBuf,
    pub args: Vec<String>,
    pub source: AdapterDiscoverySource,
    #[serde(default)]
    pub transport: AdapterTransportKind,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub adapter_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub description: Option<String>,
}

/// Launch mode for a debug configuration (`launch` starts a new target, `attach` connects to one).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum LaunchRequestKind {
    #[default]
    Launch,
    Attach,
}

/// Optional Cargo build configuration used by Rust `codelldb` / `lldb-dap` launch entries.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CargoLaunchSpec {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub package: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub bin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub test: Option<String>,
}

/// A single debug launch or attach configuration compatible with `.dev-commander/launch.json`
/// and `.vscode/launch.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LaunchConfiguration {
    pub name: String,
    #[serde(rename = "type")]
    pub r#type: String,
    #[serde(default)]
    pub request: LaunchRequestKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub program: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub runtime_executable: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runtime_args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub source_maps: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub stop_on_entry: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub pre_launch_task: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub console: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub cargo: Option<CargoLaunchSpec>,
    /// Preserves adapter-specific VS Code attributes (`skipFiles`, `outFiles`, `url`, `webRoot`, etc.).
    #[serde(default, flatten)]
    #[ts(skip)]
    pub extra: BTreeMap<String, Value>,
}

impl LaunchConfiguration {
    /// Resolves the [`DebugAdapterKind`] implied by this configuration's `"type"` field,
    /// returning `None` for unrecognized adapter types instead of falling back to `Mock`.
    pub fn try_adapter_kind(&self) -> Option<DebugAdapterKind> {
        DebugAdapterKind::from_launch_type(&self.r#type)
    }

    /// Resolves the [`DebugAdapterKind`] implied by this configuration's `"type"` field (tests only).
    #[cfg(test)]
    pub fn adapter_kind(&self) -> DebugAdapterKind {
        DebugAdapterKind::from_launch_type(&self.r#type).unwrap_or(DebugAdapterKind::Mock)
    }

    /// Converts this launch configuration into a DAP `launch` or `attach` arguments JSON object.
    pub fn to_dap_arguments(&self) -> Value {
        serde_json::to_value(self).unwrap_or_else(|_| Value::Object(serde_json::Map::new()))
    }

    /// Converts this launch configuration into adapter-normalized DAP `launch`/`attach` arguments.
    ///
    /// For `vscode-js-debug` (`Node` / `Chrome`), standalone `dapDebugServer.js` requires:
    /// - canonical `pwa-*` adapter types (`node` -> `pwa-node`, `chrome` -> `pwa-chrome`, `msedge` -> `pwa-msedge`)
    /// - `__workspaceFolder` and `rootPath` populated so `OutFiles` and `BreakpointsPredictor`
    ///   resolve TypeScript/bundled Source Maps before `Runtime.runIfWaitingForDebugger`.
    pub fn to_dap_arguments_for_adapter(&self, adapter_kind: DebugAdapterKind) -> Value {
        let mut value = self.to_dap_arguments();
        let Some(obj) = value.as_object_mut() else {
            return value;
        };

        if matches!(
            adapter_kind,
            DebugAdapterKind::Node | DebugAdapterKind::Browser
        ) {
            let normalized_type = match self.r#type.trim().to_ascii_lowercase().as_str() {
                "" | "node" | "node2" | "javascript" | "typescript" => Some("pwa-node"),
                "chrome" => Some("pwa-chrome"),
                "edge" | "msedge" => Some("pwa-msedge"),
                _ => None,
            };
            if let Some(canonical) = normalized_type {
                obj.insert("type".to_owned(), Value::String(canonical.to_owned()));
            }

            let existing_ws = obj
                .get("__workspaceFolder")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);

            let derived_ws = existing_ws
                .or_else(|| {
                    self.cwd
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                })
                .or_else(|| {
                    self.program
                        .as_deref()
                        .map(std::path::Path::new)
                        .and_then(std::path::Path::parent)
                        .map(|p| p.to_string_lossy().into_owned())
                        .filter(|s| !s.is_empty())
                });

            if let Some(ws) = derived_ws {
                obj.entry("__workspaceFolder".to_owned())
                    .or_insert_with(|| Value::String(ws.clone()));
                obj.entry("rootPath".to_owned())
                    .or_insert_with(|| Value::String(ws));
            }
        }

        value
    }
}

/// Optional VS Code compound launch entry that starts multiple configurations together.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompoundLaunchConfiguration {
    pub name: String,
    #[serde(default)]
    pub configurations: Vec<String>,
    #[serde(default)]
    pub stop_all: bool,
}

fn default_launch_version() -> String {
    "0.2.0".to_owned()
}

/// Root schema for `.dev-commander/launch.json` and `.vscode/launch.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchConfigFile {
    #[serde(default = "default_launch_version")]
    pub version: String,
    #[serde(default)]
    pub configurations: Vec<LaunchConfiguration>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub compounds: Vec<CompoundLaunchConfiguration>,
}

impl Default for LaunchConfigFile {
    fn default() -> Self {
        Self {
            version: default_launch_version(),
            configurations: Vec::new(),
            compounds: Vec::new(),
        }
    }
}

/// Origin of a loaded launch configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LaunchConfigSource {
    DevCommander,
    VsCode,
    Preset,
}

/// Zero-configuration debug launch request dispatched to `dc-debug`'s Single-Source-of-Truth builders.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum ZeroConfigLaunchRequest {
    #[serde(rename_all = "camelCase")]
    File {
        workspace_root: String,
        file_path: String,
    },
    #[serde(rename_all = "camelCase")]
    NpmScript {
        workspace_root: String,
        script_name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        package_manager: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Test {
        workspace_root: String,
        file_path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        test_name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        runner_hint: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Cargo {
        workspace_root: String,
        mode: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        package_name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        test_name: Option<String>,
    },
}

/// A launch configuration annotated with where it was loaded from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoadedLaunchConfig {
    pub config: LaunchConfiguration,
    pub source: LaunchConfigSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<PathBuf>,
}

/// Combined launch configurations discovered across `.dev-commander/launch.json` and `.vscode/launch.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceLaunchConfigs {
    pub entries: Vec<LoadedLaunchConfig>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub compounds: Vec<CompoundLaunchConfiguration>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dev_commander_path: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vscode_path: Option<PathBuf>,
}

impl WorkspaceLaunchConfigs {
    /// Converts the merged workspace entries into a [`LaunchConfigFile`].
    pub fn to_launch_config_file(&self) -> LaunchConfigFile {
        LaunchConfigFile {
            version: default_launch_version(),
            configurations: self.entries.iter().map(|e| e.config.clone()).collect(),
            compounds: self.compounds.clone(),
        }
    }
}

/// Derived visual classification of a breakpoint for editor gutter rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum BreakpointKind {
    Line,
    Conditional,
    HitCount,
    Logpoint,
}

/// Full specification of a source breakpoint, including conditional, hit-count, logpoint, and group fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct BreakpointSpec {
    pub id: String,
    pub file_path: String,
    /// 1-based line number.
    pub line: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub column: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub condition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub hit_condition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub log_message: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub group: Option<String>,
    #[serde(default)]
    pub verified: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub adapter_id: Option<u64>,
    #[serde(default)]
    pub hit_count: u64,
}

fn default_true() -> bool {
    true
}

impl BreakpointSpec {
    /// Creates a new enabled line breakpoint with the given identifier, file path, and 1-based line.
    pub fn new(id: impl Into<String>, file_path: impl Into<String>, line: u32) -> Self {
        Self {
            id: id.into(),
            file_path: file_path.into(),
            line,
            column: None,
            condition: None,
            hit_condition: None,
            log_message: None,
            enabled: true,
            group: None,
            verified: false,
            message: None,
            adapter_id: None,
            hit_count: 0,
        }
    }

    /// Returns the effective [`BreakpointKind`] based on configured logpoint/condition/hit-count fields.
    pub fn kind(&self) -> BreakpointKind {
        if self
            .log_message
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
        {
            BreakpointKind::Logpoint
        } else if self
            .condition
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
        {
            BreakpointKind::Conditional
        } else if self
            .hit_condition
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
        {
            BreakpointKind::HitCount
        } else {
            BreakpointKind::Line
        }
    }
}

/// An exception breakpoint filter advertised by the debug adapter (e.g. `uncaught`, `all`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ExceptionBreakpointFilter {
    pub filter: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub description: Option<String>,
    #[serde(default, alias = "default")]
    pub default_enabled: bool,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub supports_condition: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub condition: Option<String>,
}

/// Execution state of a debuggee thread.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ThreadState {
    #[default]
    Running,
    Stopped,
    Exited,
}

/// A thread reported by the debug adapter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DebugThread {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub state: ThreadState,
}

/// A single stack frame in a thread's call stack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DebugStackFrame {
    pub id: u64,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub source_name: Option<String>,
    /// 1-based line number.
    pub line: u32,
    /// 1-based column number.
    pub column: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub end_line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub end_column: Option<u32>,
    /// True when the adapter marks this frame as internal/subtle/library code ("Just My Code").
    #[serde(default)]
    pub is_library: bool,
    /// True when this frame represents an async stack boundary label.
    #[serde(default)]
    pub is_async_boundary: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub presentation_hint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub instruction_pointer_reference: Option<String>,
}

/// A lexical scope (`Locals`, `Closure`, `Globals`) for a stack frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DebugScope {
    pub name: String,
    pub variables_reference: u64,
    #[serde(default)]
    pub expensive: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub named_variables: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub indexed_variables: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub presentation_hint: Option<String>,
}

/// A variable in a scope or structured object/array expansion (Variables tree & Hover DataTips).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DebugVariable {
    pub name: String,
    pub value: String,
    #[serde(default, alias = "type", skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub var_type: Option<String>,
    /// Non-zero when this variable has expandable child properties.
    #[serde(default)]
    pub variables_reference: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub evaluate_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub named_variables: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub indexed_variables: Option<u32>,
    /// True when the variable's value changed since the previous pause/step.
    #[serde(default)]
    pub changed: bool,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub memory_reference: Option<String>,
}

/// Compact inline variable annotation displayed at the end of a code line while paused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct InlineDebugValue {
    pub file_path: String,
    /// 1-based line number.
    pub line: u32,
    pub name: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub var_type: Option<String>,
    #[serde(default)]
    pub changed: bool,
}

/// Context hint for DAP `evaluate` requests.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DebugEvaluateContext {
    Watch,
    #[default]
    Repl,
    Hover,
    Variables,
    Clipboard,
}

impl DebugEvaluateContext {
    /// Returns the DAP protocol wire string for the `context` argument.
    pub fn as_dap_str(self) -> &'static str {
        match self {
            Self::Watch => "watch",
            Self::Repl => "repl",
            Self::Hover => "hover",
            Self::Variables => "variables",
            Self::Clipboard => "clipboard",
        }
    }
}

/// Result of evaluating a Watch, Debug Console (REPL), or Hover DataTip expression.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchEvaluationResult {
    pub expression: String,
    pub result: String,
    #[serde(default, alias = "type", skip_serializing_if = "Option::is_none")]
    pub var_type: Option<String>,
    #[serde(default)]
    pub variables_reference: u64,
    #[serde(default)]
    pub is_error: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
}

/// Lifecycle state of an active debug session.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum DebugSessionState {
    #[default]
    Idle,
    Initializing,
    Running,
    Paused,
    Terminated,
    Error,
}

/// Point-in-time snapshot of a debug session for initial UI hydration and reconnects.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DebugSessionSnapshot {
    pub session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub parent_session_id: Option<String>,
    #[serde(default)]
    pub child_session_ids: Vec<String>,
    pub name: String,
    pub adapter_kind: DebugAdapterKind,
    pub state: DebugSessionState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub active_thread_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub active_frame_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub stop_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub active_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub active_line: Option<u32>,
    #[serde(default)]
    pub threads: Vec<DebugThread>,
    #[serde(default)]
    pub stack_frames: Vec<DebugStackFrame>,
    #[serde(default)]
    pub scopes: Vec<DebugScope>,
    #[serde(default)]
    pub breakpoints: Vec<BreakpointSpec>,
    #[serde(default)]
    pub breakpoints_muted: bool,
    #[serde(default)]
    pub exception_filters: Vec<ExceptionBreakpointFilter>,
    #[serde(default)]
    pub inline_values: Vec<InlineDebugValue>,
    #[serde(default)]
    pub capabilities: DapCapabilities,
}

/// Category of a DAP `output` event for Debug Console filtering and styling.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OutputCategory {
    #[default]
    Console,
    Stdout,
    Stderr,
    Telemetry,
    Logpoint,
}

impl OutputCategory {
    /// Parses a DAP `output` event category string.
    pub fn from_dap_str(category: Option<&str>) -> Self {
        match category
            .unwrap_or("console")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "stdout" => Self::Stdout,
            "stderr" => Self::Stderr,
            "telemetry" => Self::Telemetry,
            "logpoint" => Self::Logpoint,
            _ => Self::Console,
        }
    }
}

/// Live events emitted by [`crate::client::DapClient`] for streaming to Tauri IPC channels and UI panels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum DebugEvent {
    Initialized {
        session_id: String,
    },
    Stopped {
        session_id: String,
        reason: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread_id: Option<u64>,
        #[serde(default)]
        all_threads_stopped: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        hit_breakpoint_ids: Vec<u64>,
    },
    Continued {
        session_id: String,
        thread_id: u64,
        #[serde(default)]
        all_threads_continued: bool,
    },
    Output {
        session_id: String,
        category: OutputCategory,
        output: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        line: Option<u32>,
    },
    Breakpoint {
        session_id: String,
        reason: String,
        breakpoint: BreakpointSpec,
    },
    Thread {
        session_id: String,
        reason: String,
        thread_id: u64,
    },
    Exited {
        session_id: String,
        exit_code: i64,
    },
    Terminated {
        session_id: String,
        #[serde(default)]
        restart: bool,
    },
    StateChanged {
        session_id: String,
        state: DebugSessionState,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
    SessionStarted {
        session: Box<DebugSessionSnapshot>,
    },
    SessionRemoved {
        session_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent_session_id: Option<String>,
    },
    CapabilitiesChanged {
        session_id: String,
        capabilities: Box<DapCapabilities>,
    },
    RunInTerminal {
        session_id: String,
        terminal_session_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        command: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pid: Option<u32>,
    },
}

impl DebugEvent {
    /// Returns the debug session identifier associated with this event.
    pub fn session_id(&self) -> &str {
        match self {
            Self::Initialized { session_id }
            | Self::Stopped { session_id, .. }
            | Self::Continued { session_id, .. }
            | Self::Output { session_id, .. }
            | Self::Breakpoint { session_id, .. }
            | Self::Thread { session_id, .. }
            | Self::Exited { session_id, .. }
            | Self::Terminated { session_id, .. }
            | Self::StateChanged { session_id, .. }
            | Self::SessionRemoved { session_id, .. }
            | Self::CapabilitiesChanged { session_id, .. }
            | Self::RunInTerminal { session_id, .. } => session_id,
            Self::SessionStarted { session } => &session.session_id,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_adapter_kinds_from_vscode_launch_types() {
        assert_eq!(
            DebugAdapterKind::from_launch_type("pwa-node"),
            Some(DebugAdapterKind::Node)
        );
        assert_eq!(
            DebugAdapterKind::from_launch_type("chrome"),
            Some(DebugAdapterKind::Browser)
        );
        assert_eq!(
            DebugAdapterKind::from_launch_type("lldb"),
            Some(DebugAdapterKind::CodeLldb)
        );
        assert_eq!(
            DebugAdapterKind::from_launch_type("lldb-dap"),
            Some(DebugAdapterKind::LldbDap)
        );
        assert_eq!(
            DebugAdapterKind::from_launch_type("gdb"),
            Some(DebugAdapterKind::Gdb)
        );
        assert_eq!(
            DebugAdapterKind::from_launch_type("mock"),
            Some(DebugAdapterKind::Mock)
        );
        assert_eq!(DebugAdapterKind::from_launch_type("unknown"), None);
    }

    #[test]
    fn breakpoint_kind_prioritizes_logpoint_then_condition_then_hit_count() {
        let mut bp = BreakpointSpec::new("bp-1", "/src/app.ts", 12);
        assert_eq!(bp.kind(), BreakpointKind::Line);

        bp.hit_condition = Some(">= 3".to_owned());
        assert_eq!(bp.kind(), BreakpointKind::HitCount);

        bp.condition = Some("user.id === 42".to_owned());
        assert_eq!(bp.kind(), BreakpointKind::Conditional);

        bp.log_message = Some("Hit user {user.name}".to_owned());
        assert_eq!(bp.kind(), BreakpointKind::Logpoint);
    }

    #[test]
    fn serializes_debug_event_with_camel_case_tag() {
        let event = DebugEvent::Stopped {
            session_id: "sess-1".to_owned(),
            reason: "breakpoint".to_owned(),
            description: Some("Paused on breakpoint".to_owned()),
            thread_id: Some(1),
            all_threads_stopped: true,
            hit_breakpoint_ids: vec![7],
        };
        let json = serde_json::to_string(&event).expect("serialize DebugEvent");
        assert!(json.contains("\"type\":\"stopped\""));
        assert!(json.contains("\"sessionId\":\"sess-1\""));
        assert!(json.contains("\"hitBreakpointIds\":[7]"));
    }

    #[test]
    fn normalizes_js_debug_type_and_workspace_folder() {
        let cfg = LaunchConfiguration {
            name: "Legacy Node".to_owned(),
            r#type: "node".to_owned(),
            request: LaunchRequestKind::Launch,
            program: Some("/repo/dist/app.js".to_owned()),
            cwd: Some("/repo".to_owned()),
            ..LaunchConfiguration::default()
        };
        let dap_args = cfg.to_dap_arguments_for_adapter(DebugAdapterKind::Node);
        assert_eq!(
            dap_args.get("type").and_then(Value::as_str),
            Some("pwa-node")
        );
        assert_eq!(
            dap_args.get("__workspaceFolder").and_then(Value::as_str),
            Some("/repo")
        );
        assert_eq!(
            dap_args.get("rootPath").and_then(Value::as_str),
            Some("/repo")
        );

        let chrome = LaunchConfiguration {
            name: "Legacy Chrome".to_owned(),
            r#type: "chrome".to_owned(),
            request: LaunchRequestKind::Launch,
            cwd: Some("/web".to_owned()),
            ..LaunchConfiguration::default()
        };
        let chrome_args = chrome.to_dap_arguments_for_adapter(DebugAdapterKind::Browser);
        assert_eq!(
            chrome_args.get("type").and_then(Value::as_str),
            Some("pwa-chrome")
        );
        assert_eq!(
            chrome_args.get("__workspaceFolder").and_then(Value::as_str),
            Some("/web")
        );
    }
}
