//! Tauri-free Debug Adapter Protocol (DAP 1.60+) engine for Dev Commander.
//!
//! Provides:
//! - [`protocol`]: Sync and async Tokio `Content-Length` DAP framing codec and typed wire envelopes.
//! - [`models`]: CamelCase serializable domain DTOs for Tauri IPC and Angular UI panels.
//! - [`launch`]: `.dev-commander/launch.json` + `.vscode/launch.json` (JSONC) parser/generator,
//!   variable expansion, presets, and cross-platform debug adapter discovery.
//! - [`breakpoints`]: [`BreakpointManager`] with Visual Studio-style Breakpoint Groups, Mute All,
//!   hit-count matching, logpoint interpolation, and WebStorm-style inline variable extraction.
//! - [`client`]: Async [`DapClient`] over child-process stdio, TCP, or `tokio::io::duplex`.
//! - [`mock`]: Deterministic in-process [`MockDapServer`] and [`MockDapSession`] over duplex streams.

pub mod advanced;
pub mod breakpoints;
pub mod client;
pub mod launch;
pub mod mock;
pub mod models;
pub mod protocol;

pub use advanced::{
    CompoundSessionCoordinator, CompoundSessionEntry, DataBreakpoint, DataBreakpointAccess,
    DisassemblyInstruction, FunctionBreakpoint, GotoTarget, HexMemorySnapshot, MemoryRow,
    OsProcessInfo, SourcePathMapping, StepInTarget, WatchpointRegistry, build_hex_memory_rows,
    detect_debug_port_and_runtime, filter_attachable_processes, list_attachable_processes,
    map_local_to_remote, map_remote_to_local, mock_attachable_processes, mock_disassembly_listing,
    mock_goto_targets, mock_memory_snapshot, mock_step_in_targets, parse_unix_ps_output,
    parse_windows_process_output,
};

pub use breakpoints::{
    BreakpointGroup, BreakpointGroupSummary, BreakpointManager, BreakpointUpdate,
    ToggleBreakpointResult, extract_inline_values, interpolate_logpoint,
    interpolate_logpoint_from_variables, matches_hit_condition,
};
pub use client::{DapClient, DataBreakpointInfoResponse, LoadedSourceInfo};
pub use launch::{
    LaunchPresetKind, VariableExpansionContext, default_launch_presets, detect_debug_adapters,
    detect_debug_adapters_with_env, dev_commander_launch_path, expand_launch_configuration,
    expand_launch_variables, generate_launch_config_file, generate_launch_preset,
    load_workspace_launch_configs, parse_cargo_artifact_executable, parse_launch_json,
    read_launch_config_file, save_dev_commander_launch_config, strip_jsonc, vscode_launch_path,
};
pub use mock::{MOCK_DEFAULT_PROGRAM, MOCK_DEFAULT_SOURCE_LINES, MockDapServer, MockDapSession};
pub use models::{
    AdapterDiscoverySource, BreakpointKind, BreakpointSpec, CargoLaunchSpec,
    CompoundLaunchConfiguration, DebugAdapterKind, DebugEvaluateContext, DebugEvent, DebugScope,
    DebugSessionSnapshot, DebugSessionState, DebugStackFrame, DebugThread, DebugVariable,
    DetectedDebugAdapter, ExceptionBreakpointFilter, InlineDebugValue, LaunchConfigFile,
    LaunchConfigSource, LaunchConfiguration, LaunchRequestKind, LoadedLaunchConfig, OutputCategory,
    ThreadState, WatchEvaluationResult, WorkspaceLaunchConfigs,
};
pub use protocol::{
    DapCapabilities, DapEventMessage, DapInitializeArgs, DapMessage, DapRequest, DapResponse,
    MAX_DAP_HEADERS, MAX_DAP_MESSAGE_BYTES, encode_dap_bytes, encode_dap_message, encode_dap_value,
    read_dap_message, read_dap_message_sync, write_dap_message, write_dap_message_sync,
};
