//! Tauri-free Debug Adapter Protocol (DAP 1.60+) engine for Dev Commander.
//!
//! Provides:
//! - [`protocol`]: Sync and async Tokio `Content-Length` DAP framing codec and typed wire envelopes.
//! - [`models`]: CamelCase serializable domain DTOs for Tauri IPC and Angular UI panels.
//! - [`transport`]: TCP DAP server process spawning, port banner parsing, and connect retries.
//! - [`launch`]: `.dev-commander/launch.json` + `.vscode/launch.json` (JSONC) parser/generator,
//!   variable expansion, presets, zero-config launch builders, and cross-platform adapter discovery.
//! - [`registry`]: Data-driven pinned adapter manifest (`data/adapters.json`), lockfile storage,
//!   and truthful host/registry availability status.
//! - [`installer`]: HTTPS streaming downloader with strict SHA-256 verification and zip-slip-safe
//!   archive extraction into the IDE-owned adapters directory.
//! - [`breakpoints`]: [`BreakpointManager`] with Visual Studio-style Breakpoint Groups, Mute All,
//!   hit-count matching, logpoint interpolation, and WebStorm-style inline variable extraction.
//! - [`client`]: Async [`DapClient`] over child-process stdio, TCP, or `tokio::io::duplex` with
//!   universal non-deadlocking handshake and reverse-request (`startDebugging`, `runInTerminal`) support.
//! - [`session_manager`]: Multi-session parent/child DAP tree coordinator with cascading teardown.
//! - [`mock`]: Deterministic in-process [`MockDapServer`] and [`MockDapSession`] over duplex streams.

pub mod advanced;
pub mod breakpoints;
pub mod client;
pub mod installer;
pub mod launch;
pub mod mock;
pub mod models;
pub mod protocol;
pub mod registry;
pub mod session_manager;
pub mod test_launch;
pub mod transport;

pub use advanced::{
    CompoundSessionCoordinator, CompoundSessionEntry, DataBreakpoint, DataBreakpointAccess,
    DisassemblyInstruction, FunctionBreakpoint, GotoTarget, HexMemorySnapshot, MemoryRow,
    OsProcessInfo, SourcePathMapping, StepInTarget, WatchpointRegistry, build_hex_memory_rows,
    detect_debug_port_and_runtime, filter_attachable_processes, list_attachable_processes,
    map_local_to_remote, map_remote_to_local, mock_disassembly_listing, mock_goto_targets,
    mock_memory_snapshot, mock_step_in_targets, parse_unix_ps_output, parse_windows_process_output,
};

pub use breakpoints::{
    BreakpointGroup, BreakpointGroupSummary, BreakpointManager, BreakpointUpdate,
    ToggleBreakpointResult, extract_inline_values, interpolate_logpoint,
    interpolate_logpoint_from_variables, matches_hit_condition,
};
pub use client::{
    DapClient, DapHandshakeParams, DataBreakpointInfoResponse, LoadedSourceInfo, PendingDapRequest,
    ReverseRequestHooks, RunInTerminalRequest, RunInTerminalResponse, StartDebuggingRequest,
};
pub use installer::{
    DebugAdapterInstaller, MAX_ADAPTER_ARCHIVE_ENTRIES, MAX_ADAPTER_DOWNLOAD_BYTES,
    MAX_ADAPTER_EXTRACTED_BYTES,
};
pub use launch::{
    LaunchPresetKind, VariableExpansionContext, build_zero_config_cargo_launch,
    build_zero_config_file_launch, build_zero_config_launch, build_zero_config_npm_script_launch,
    build_zero_config_test_launch, default_extension_search_dirs, default_launch_presets,
    detect_debug_adapters, detect_debug_adapters_in_dirs, detect_debug_adapters_with_adapters_dir,
    detect_debug_adapters_with_env, detect_workspace_package_manager, dev_commander_launch_path,
    expand_launch_configuration, expand_launch_variables, find_executable_in_path,
    generate_launch_config_file, generate_launch_preset, load_workspace_launch_configs,
    parse_cargo_artifact_executable, parse_launch_json, read_launch_config_file,
    resolve_cargo_launch_executable, save_dev_commander_launch_config, strip_jsonc,
    vscode_launch_path,
};
pub use mock::{MOCK_DEFAULT_PROGRAM, MOCK_DEFAULT_SOURCE_LINES, MockDapServer, MockDapSession};
pub use models::{
    AdapterDiscoverySource, AdapterTransportKind, BreakpointKind, BreakpointSpec, CargoLaunchSpec,
    CompoundLaunchConfiguration, DebugAdapterKind, DebugEvaluateContext, DebugEvent, DebugScope,
    DebugSessionSnapshot, DebugSessionState, DebugStackFrame, DebugThread, DebugVariable,
    DetectedDebugAdapter, ExceptionBreakpointFilter, InlineDebugValue, LaunchConfigFile,
    LaunchConfigSource, LaunchConfiguration, LaunchRequestKind, LoadedLaunchConfig, OutputCategory,
    ThreadState, WatchEvaluationResult, WorkspaceLaunchConfigs, ZeroConfigLaunchRequest,
};
pub use protocol::{
    DapCapabilities, DapEventMessage, DapInitializeArgs, DapMessage, DapRequest, DapResponse,
    MAX_DAP_HEADERS, MAX_DAP_MESSAGE_BYTES, encode_dap_bytes, encode_dap_message, encode_dap_value,
    read_dap_message, read_dap_message_sync, write_dap_message, write_dap_message_sync,
};
pub use registry::{
    DebugAdapterArchiveKind, DebugAdapterInstallProgress, DebugAdapterInstallResult,
    DebugAdapterInstallStage, DebugAdapterManifestArtifact, DebugAdapterManifestEntry,
    DebugAdapterRegistryStatus, ExtensionDebugAdapterEntry, InstalledAdaptersLockFile,
    InstalledDebugAdapterLock, builtin_adapter_manifest, current_target_platform,
    find_ide_managed_adapter, find_manifest_entry, installed_lockfile_path, list_adapter_registry,
    list_adapter_registry_for_trust, list_adapter_registry_with_env,
    list_adapter_registry_with_env_and_trust, list_extension_debug_adapters,
    list_extension_detected_debug_adapters, load_installed_adapters_lock,
    resolve_java_debug_plugin_jar, save_installed_adapters_lock, sync_extension_debug_adapters,
};
pub use session_manager::{
    AdapterLaunchSpec, DebugSessionManager, TerminalRunner, TerminalRunnerFuture,
    TerminalSpawnRequest, refresh_client_snapshot, refresh_client_snapshot_for_thread,
};
pub use transport::{
    AdapterOutputCallback, DEFAULT_TCP_CONNECT_TIMEOUT, DEFAULT_TCP_STARTUP_TIMEOUT,
    TcpAdapterServer, connect_tcp_with_retry, parse_listening_addr_from_line,
};
