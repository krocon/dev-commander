use crate::commands::{BackendState, app_config_dir};
use crate::trust::{require_trusted_workspace, require_trusted_workspace_or_active};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_debug::{
    AdapterLaunchSpec, BreakpointSpec, DapClient, DataBreakpoint, DataBreakpointInfoResponse,
    DebugAdapterInstallProgress, DebugAdapterInstallResult, DebugAdapterInstaller,
    DebugAdapterKind, DebugAdapterRegistryStatus, DebugEvaluateContext, DebugEvent, DebugScope,
    DebugSessionManager, DebugSessionSnapshot, DebugSessionState, DebugVariable,
    DisassemblyInstruction, FunctionBreakpoint, GotoTarget, HexMemorySnapshot, InlineDebugValue,
    LaunchConfiguration, LaunchRequestKind, LoadedSourceInfo, OutputCategory, StepInTarget,
    VariableExpansionContext, WatchEvaluationResult, ZeroConfigLaunchRequest,
    build_zero_config_launch, default_extension_search_dirs,
    detect_debug_adapters_with_adapters_dir, expand_launch_configuration, extract_inline_values,
    list_adapter_registry_for_trust, resolve_cargo_launch_executable,
    resolve_java_debug_plugin_jar,
};
use dc_http::{
    HISTORY_FILE_NAME, HttpEnvConfig, HttpHistoryStore, current_iso8601_utc, load_env_config,
};
use dc_shell::PtyManager;
use dc_test::{
    CoverageReport, LiveTestWatcher, LiveTestingPlan, TestCaseResult, TestRunEvent, TestRunRequest,
    TestRunSummary, discover_workspace_coverage, run_tests_streaming,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::State;
use tauri::ipc::Channel;

const MAX_CONSOLE_ENTRIES: usize = 500;
const MAX_OUTPUT_LINES: usize = 2_000;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("task join error: {err}"))
}

/// Returns the IDE-owned debug adapter installation directory determined strictly in Rust.
pub(crate) fn debug_adapters_dir() -> PathBuf {
    app_config_dir().join("debug-adapters")
}

/// Synchronizes any installed `java-debug` OSGi bundle JAR into `LspOrchestrator` for `jdtls`.
pub(crate) fn sync_java_debug_bundles_to_lsp(lsp: &dc_lsp::LspOrchestrator) {
    let adapters_dir = debug_adapters_dir();
    let ext_dirs = default_extension_search_dirs();
    let bundles: Vec<String> = resolve_java_debug_plugin_jar(Some(&adapters_dir), &ext_dirs)
        .map(|p| vec![p.to_string_lossy().into_owned()])
        .unwrap_or_default();
    lsp.set_java_bundles(bundles);
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DebugConsoleEntryDto {
    pub id: String,
    pub timestamp: String,
    pub kind: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
}

pub use crate::remote_dev_routing::DcShellTerminalRunner;
#[cfg(test)]
use crate::remote_dev_routing::build_run_in_terminal_shell_request;
#[cfg(test)]
use dc_debug::TerminalSpawnRequest;
#[cfg(test)]
use std::collections::BTreeMap;

type SessionConsoleBuffer = Arc<Mutex<VecDeque<DebugConsoleEntryDto>>>;
type SessionMemoryCache = Arc<Mutex<HashMap<String, Vec<u8>>>>;

pub struct DebugSessionRegistry {
    pub manager: Arc<DebugSessionManager>,
    consoles: Arc<Mutex<HashMap<String, SessionConsoleBuffer>>>,
    memory_snapshots: Arc<Mutex<HashMap<String, SessionMemoryCache>>>,
}

impl Default for DebugSessionRegistry {
    fn default() -> Self {
        Self {
            manager: Arc::new(DebugSessionManager::new()),
            consoles: Arc::new(Mutex::new(HashMap::new())),
            memory_snapshots: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

impl DebugSessionRegistry {
    pub fn with_pty(pty: Arc<PtyManager>) -> Self {
        let runner = Arc::new(DcShellTerminalRunner::new(pty));
        Self {
            manager: Arc::new(DebugSessionManager::new().with_terminal_runner(runner)),
            consoles: Arc::new(Mutex::new(HashMap::new())),
            memory_snapshots: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn console_for(&self, session_id: &str) -> Arc<Mutex<VecDeque<DebugConsoleEntryDto>>> {
        let mut guard = self
            .consoles
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Arc::clone(
            guard
                .entry(session_id.to_owned())
                .or_insert_with(|| Arc::new(Mutex::new(VecDeque::new()))),
        )
    }

    fn memory_cache_for(&self, session_id: &str) -> Arc<Mutex<HashMap<String, Vec<u8>>>> {
        let mut guard = self
            .memory_snapshots
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Arc::clone(
            guard
                .entry(session_id.to_owned())
                .or_insert_with(|| Arc::new(Mutex::new(HashMap::new()))),
        )
    }

    fn cleanup_session_buffers(&self, session_id: &str) {
        if let Ok(mut guard) = self.consoles.lock() {
            guard.remove(session_id);
        }
        if let Ok(mut guard) = self.memory_snapshots.lock() {
            guard.remove(session_id);
        }
    }
}

#[derive(Default)]
pub struct TestRuntimeRegistry {
    active_runs: Mutex<HashMap<String, Arc<AtomicBool>>>,
    live_watcher: Mutex<Option<LiveTestWatcher>>,
    last_failures: Mutex<Vec<TestCaseResult>>,
}

impl TestRuntimeRegistry {
    pub(crate) fn last_failures_snapshot(&self) -> Vec<TestCaseResult> {
        self.last_failures
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestRunExecutionDto {
    pub summary: TestRunSummary,
    pub results: Vec<TestCaseResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coverage: Option<CoverageReport>,
    pub output_lines: Vec<String>,
}

// ---------------------------------------------------------------------------
// Prompt 020: Debug Adapter Registry & Verified Installation Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn debug_list_adapter_registry(
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<DebugAdapterRegistryStatus>> {
    let root = workspace_root
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| state.active_workspace_root())
        .unwrap_or_else(|| PathBuf::from("."));
    let adapters_dir = debug_adapters_dir();
    tokio::task::spawn_blocking(move || {
        let trusted = crate::trust::is_workspace_trusted(&root);
        list_adapter_registry_for_trust(&root, Some(&adapters_dir), trusted)
    })
    .await
    .map_err(join_err)?
}

/// Resolves the [`DebugAdapterKind`] for a launch configuration, supporting both built-in
/// launch types and extension-contributed DAP adapters (by `id` or `adapter_type`).
pub(crate) fn resolve_launch_adapter_kind(
    config: &LaunchConfiguration,
    trusted: bool,
) -> Option<DebugAdapterKind> {
    if let Some(kind) = config.try_adapter_kind() {
        return Some(kind);
    }
    if !trusted {
        return None;
    }
    dc_debug::list_extension_debug_adapters()
        .into_iter()
        .find(|ext| {
            ext.id.eq_ignore_ascii_case(&config.r#type)
                || ext.adapter_type.eq_ignore_ascii_case(&config.r#type)
        })
        .map(|ext| {
            DebugAdapterKind::from_launch_type(&ext.adapter_type)
                .unwrap_or(DebugAdapterKind::LldbDap)
        })
}

/// Resolves an available [`dc_debug::DetectedDebugAdapter`] for `debug_start_session`, including
/// extension-contributed DAP adapters ONLY when `trusted` is `true`.
///
/// When `trusted == true` and `launch_type` matches a registered extension DAP adapter (by `id`
/// or `adapter_type`), ONLY that extension's detected adapter (matched by its `ext.id`) is
/// returned — or `None` (`NotFound`) if its executable is unavailable — never falling back to a
/// system `lldb-dap` or a different extension.
pub(crate) fn resolve_launch_debug_adapter_with_env(
    root: &Path,
    adapters_dir: Option<&Path>,
    launch_type: &str,
    adapter_kind: DebugAdapterKind,
    trusted: bool,
    path_env: Option<&std::ffi::OsStr>,
) -> Option<dc_debug::DetectedDebugAdapter> {
    if trusted {
        let ext_adapters = dc_debug::list_extension_debug_adapters();
        let matched_ext_id = ext_adapters
            .iter()
            .find(|ext| ext.id.eq_ignore_ascii_case(launch_type))
            .or_else(|| {
                ext_adapters
                    .iter()
                    .find(|ext| ext.adapter_type.eq_ignore_ascii_case(launch_type))
            })
            .map(|ext| ext.id.clone());
        if let Some(ext_id) = matched_ext_id {
            return dc_debug::list_extension_detected_debug_adapters(path_env)
                .into_iter()
                .find(|a| {
                    a.available
                        && a.adapter_id
                            .as_deref()
                            .is_some_and(|id| id.eq_ignore_ascii_case(&ext_id))
                });
        }
    }

    let detected = detect_debug_adapters_with_adapters_dir(root, adapters_dir);
    detected
        .iter()
        .find(|a| {
            a.available
                && a.adapter_id
                    .as_deref()
                    .is_some_and(|id| id.eq_ignore_ascii_case(launch_type))
        })
        .or_else(|| {
            detected
                .iter()
                .find(|a| a.kind == adapter_kind && a.available)
        })
        .or_else(|| {
            if adapter_kind == DebugAdapterKind::CodeLldb {
                detected
                    .iter()
                    .find(|a| a.kind == DebugAdapterKind::LldbDap && a.available)
            } else {
                None
            }
        })
        .cloned()
}

#[tauri::command]
pub async fn debug_install_adapter(
    adapter_id: String,
    confirmed: bool,
    workspace_root: Option<String>,
    on_progress: Channel<DebugAdapterInstallProgress>,
    state: State<'_, BackendState>,
) -> DcResult<DebugAdapterInstallResult> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    if !confirmed {
        return Err(DcError::new(
            DcErrorCode::Cancelled,
            "Debug adapter installation requires explicit user confirmation.",
        ));
    }

    let root = workspace_root
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| state.active_workspace_root())
        .unwrap_or_else(|| PathBuf::from("."));
    let adapters_dir = debug_adapters_dir();
    let installer = DebugAdapterInstaller::new(adapters_dir);
    let result = installer
        .install_from_manifest(&adapter_id, &root, |progress| {
            let _ = on_progress.send(progress);
        })
        .await?;

    if adapter_id == "java-debug" {
        sync_java_debug_bundles_to_lsp(&state.lsp);
    }

    Ok(result)
}

#[tauri::command]
pub async fn debug_uninstall_adapter(
    adapter_id: String,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<bool> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let adapters_dir = debug_adapters_dir();
    let id_clone = adapter_id.clone();
    let removed = tokio::task::spawn_blocking(move || {
        let installer = DebugAdapterInstaller::new(adapters_dir);
        installer.uninstall(&id_clone)
    })
    .await
    .map_err(join_err)??;

    if adapter_id == "java-debug" {
        sync_java_debug_bundles_to_lsp(&state.lsp);
    }

    Ok(removed)
}

// ---------------------------------------------------------------------------
// Live DAP Debugger IPC Commands (Stdio + TCP + Child Session Trees)
// ---------------------------------------------------------------------------

async fn wait_for_fresh_stop_event(
    rx: &mut tokio::sync::broadcast::Receiver<DebugEvent>,
    timeout: Duration,
) {
    let deadline = tokio::time::Instant::now() + timeout;
    while tokio::time::Instant::now() < deadline {
        match tokio::time::timeout(Duration::from_millis(40), rx.recv()).await {
            Ok(Ok(DebugEvent::Stopped { .. } | DebugEvent::Terminated { .. })) => break,
            Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => continue,
            Ok(Err(tokio::sync::broadcast::error::RecvError::Closed)) => break,
            _ => {}
        }
    }
}

async fn wait_for_initial_stop_or_ready(client: &DapClient, timeout: Duration) {
    let mut rx = client.subscribe();
    let deadline = tokio::time::Instant::now() + timeout;
    while tokio::time::Instant::now() < deadline {
        if matches!(
            client.state(),
            DebugSessionState::Paused | DebugSessionState::Terminated | DebugSessionState::Error
        ) {
            break;
        }
        match tokio::time::timeout(Duration::from_millis(40), rx.recv()).await {
            Ok(Ok(DebugEvent::Stopped { .. } | DebugEvent::Terminated { .. })) => break,
            Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => continue,
            Ok(Err(tokio::sync::broadcast::error::RecvError::Closed)) => break,
            _ => {}
        }
    }
}

fn parse_debug_server_addr(config: &LaunchConfiguration) -> Option<SocketAddr> {
    let val = config.extra.get("debugServer")?;
    let port: u16 = val
        .as_u64()
        .and_then(|n| u16::try_from(n).ok())
        .or_else(|| val.as_str().and_then(|s| s.parse::<u16>().ok()))
        .filter(|&p| p > 0)?;
    let host_ip: IpAddr = config
        .host
        .as_deref()
        .and_then(|h| h.parse::<IpAddr>().ok())
        .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
    Some(SocketAddr::new(host_ip, port))
}

#[tauri::command]
pub async fn debug_start_session(
    config: LaunchConfiguration,
    breakpoints: Vec<BreakpointSpec>,
    workspace_root: Option<String>,
    active_file: Option<String>,
    exception_filters: Option<Vec<String>>,
    on_event: Channel<DebugEvent>,
    state: State<'_, BackendState>,
) -> DcResult<DebugSessionSnapshot> {
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        return crate::remote_dev_routing::remote_debug_start_session(
            &state,
            config,
            breakpoints,
            active_file,
            exception_filters,
            on_event,
        )
        .await;
    }
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;

    let root = workspace_root
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| state.active_workspace_root())
        .unwrap_or_default();

    let adapter_kind = match resolve_launch_adapter_kind(&config, true) {
        Some(DebugAdapterKind::Mock) => {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Mock DAP adapter is disabled in the desktop IDE. Select a real installed debug adapter (Node, Python, CodeLLDB, LLDB-DAP, GDB, Delve, or Java).",
            ));
        }
        Some(kind) => kind,
        None => {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "Unsupported debug adapter type '{}'. Use 'pwa-node'/'node', 'chrome', 'debugpy'/'python', 'lldb'/'codelldb', 'lldb-dap', 'gdb', 'go', 'java', or an installed extension DAP adapter.",
                    config.r#type
                ),
            ));
        }
    };

    let ctx = VariableExpansionContext {
        workspace_folder: root.clone(),
        file: active_file
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from),
        env: std::env::vars().collect(),
        fallback_process_env: true,
    };
    let mut expanded = expand_launch_configuration(&config, &ctx);
    let resolved_cwd = expanded
        .cwd
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|raw| {
            let candidate = PathBuf::from(raw);
            if candidate.is_absolute() {
                candidate
            } else {
                root.join(candidate)
            }
        })
        .unwrap_or_else(|| root.clone());
    require_trusted_workspace(&resolved_cwd)?;

    let root_session_id = state.debug_registry.manager.allocate_session_id();

    if let Some(pre_task) = expanded
        .pre_launch_task
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        crate::remote_dev_routing::run_local_pre_launch_task(
            &root,
            &resolved_cwd,
            pre_task,
            &root_session_id,
            &on_event,
        )
        .await?;
    }

    // Resolve Cargo build specification into a compiled debug binary when `program` is absent.
    if let Some(ref cargo_spec) = expanded.cargo
        && expanded
            .program
            .as_deref()
            .map(str::trim)
            .is_none_or(str::is_empty)
    {
        let _ = on_event.send(DebugEvent::Output {
            session_id: root_session_id.clone(),
            category: OutputCategory::Console,
            output: format!(
                "[cargo] Building debug target: cargo {}\n",
                cargo_spec.args.join(" ")
            ),
            source: None,
            line: None,
        });
        let exe = resolve_cargo_launch_executable(&root, cargo_spec, Some(&resolved_cwd)).await?;
        expanded.program = Some(exe.to_string_lossy().into_owned());
    }

    let (effective_kind, launch_spec) = if let Some(addr) = parse_debug_server_addr(&expanded) {
        (adapter_kind, AdapterLaunchSpec::TcpAttach { addr })
    } else if adapter_kind == DebugAdapterKind::Java {
        // Java Debug Server runs inside Eclipse jdtls and returns a local DAP TCP port.
        let java_port = state
            .lsp
            .execute_command(
                dc_lsp::LspServerKind::Java,
                "vscode.java.startDebugSession",
                Vec::new(),
            )
            .await
            .ok()
            .and_then(|v| v.as_u64())
            .and_then(|p| u16::try_from(p).ok())
            .filter(|&p| p > 0);
        if let Some(port) = java_port {
            let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
            (adapter_kind, AdapterLaunchSpec::TcpAttach { addr })
        } else if expanded.request == LaunchRequestKind::Attach
            && let Some(port) = expanded.port
        {
            let host_ip: IpAddr = expanded
                .host
                .as_deref()
                .and_then(|h| h.parse::<IpAddr>().ok())
                .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
            (
                adapter_kind,
                AdapterLaunchSpec::TcpAttach {
                    addr: SocketAddr::new(host_ip, port),
                },
            )
        } else {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                "Java Debug Server requires Eclipse jdtls running with the 'java-debug' bundle installed from the Debug Adapter Registry.",
            ));
        }
    } else {
        let root_for_detect = root.clone();
        let adapters_dir = debug_adapters_dir();
        let launch_type = expanded.r#type.clone();
        let matching = tokio::task::spawn_blocking(move || {
            let path_env = std::env::var_os("PATH");
            resolve_launch_debug_adapter_with_env(
                &root_for_detect,
                Some(&adapters_dir),
                &launch_type,
                adapter_kind,
                true,
                path_env.as_deref(),
            )
        })
        .await
        .map_err(join_err)?;

        let Some(adapter) = matching else {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!(
                    "Debug adapter for '{}' is not installed or unavailable. Open the Debug Adapter Registry tab to install '{}'.",
                    expanded.r#type,
                    match adapter_kind {
                        DebugAdapterKind::Node | DebugAdapterKind::Browser => "vscode-js-debug",
                        DebugAdapterKind::Python => "debugpy",
                        DebugAdapterKind::CodeLldb => "codelldb (or lldb-dap)",
                        DebugAdapterKind::LldbDap => "lldb-dap (Xcode Command Line Tools / LLVM)",
                        DebugAdapterKind::Gdb => "gdb (14+ with --interpreter=dap)",
                        DebugAdapterKind::Go => "delve (dlv dap)",
                        DebugAdapterKind::Java => "java-debug (jdtls bundle)",
                        DebugAdapterKind::Mock => "mock",
                    }
                ),
            ));
        };

        let spec = AdapterLaunchSpec::from_transport(
            adapter.transport,
            adapter.command,
            adapter.args,
            Some(resolved_cwd.clone()),
            adapter.env,
        );
        (adapter.kind, spec)
    };

    // Subscribe BEFORE starting root session so early output, child sessions, and stops are captured.
    let mut rx = state.debug_registry.manager.subscribe();
    let consoles_map = Arc::clone(&state.debug_registry.consoles);
    let mem_map = Arc::clone(&state.debug_registry.memory_snapshots);
    let root_id_for_relay = root_session_id.clone();
    let seq_counter = Arc::new(AtomicU64::new(1));

    let relay_handle = tokio::spawn(async move {
        let mut owned_ids: HashSet<String> = HashSet::from([root_id_for_relay.clone()]);
        loop {
            let ev = match rx.recv().await {
                Ok(ev) => ev,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            };
            let belongs = match &ev {
                DebugEvent::SessionStarted { session } => {
                    if session.session_id == root_id_for_relay
                        || session
                            .parent_session_id
                            .as_deref()
                            .is_some_and(|pid| owned_ids.contains(pid))
                    {
                        owned_ids.insert(session.session_id.clone());
                        true
                    } else {
                        false
                    }
                }
                _ => owned_ids.contains(ev.session_id()),
            };
            if !belongs {
                continue;
            }

            if let DebugEvent::Output {
                ref session_id,
                category,
                ref output,
                ref source,
                line,
            } = ev
            {
                let id_num = seq_counter.fetch_add(1, Ordering::Relaxed);
                let kind = match category {
                    OutputCategory::Console => "console",
                    OutputCategory::Stdout => "stdout",
                    OutputCategory::Stderr => "stderr",
                    OutputCategory::Telemetry => "telemetry",
                    OutputCategory::Logpoint => "logpoint",
                };
                let console_buf = {
                    let mut map_guard = consoles_map
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    Arc::clone(
                        map_guard
                            .entry(session_id.clone())
                            .or_insert_with(|| Arc::new(Mutex::new(VecDeque::new()))),
                    )
                };
                if let Ok(mut guard) = console_buf.lock() {
                    if guard.len() >= MAX_CONSOLE_ENTRIES {
                        guard.pop_front();
                    }
                    guard.push_back(DebugConsoleEntryDto {
                        id: format!("dap-out-{id_num}"),
                        timestamp: current_iso8601_utc(),
                        kind: kind.to_owned(),
                        text: output.trim_end_matches('\n').to_owned(),
                        source: source.clone(),
                        line,
                    });
                }
            }

            let is_root_removed = matches!(
                &ev,
                DebugEvent::SessionRemoved { session_id, .. } if session_id == &root_id_for_relay
            );
            if let DebugEvent::SessionRemoved { ref session_id, .. } = ev {
                if let Ok(mut guard) = consoles_map.lock() {
                    guard.remove(session_id);
                }
                if let Ok(mut guard) = mem_map.lock() {
                    guard.remove(session_id);
                }
            }

            if on_event.send(ev).is_err() || is_root_removed {
                break;
            }
        }
    });

    let exc_filters = exception_filters.unwrap_or_default();
    let start_res = state
        .debug_registry
        .manager
        .start_root_session_with_id(
            root_session_id.clone(),
            effective_kind,
            launch_spec,
            &expanded,
            &breakpoints,
            &exc_filters,
        )
        .await;

    let mut snapshot = match start_res {
        Ok(snap) => snap,
        Err(err) => {
            relay_handle.abort();
            state
                .debug_registry
                .cleanup_session_buffers(&root_session_id);
            return Err(err);
        }
    };

    if let Ok(client) = state
        .debug_registry
        .manager
        .get_client(&root_session_id)
        .await
    {
        wait_for_initial_stop_or_ready(&client, Duration::from_millis(600)).await;
        if let Ok(refreshed) = state
            .debug_registry
            .manager
            .refresh_session_snapshot(&root_session_id)
            .await
        {
            snapshot = refreshed;
        }
    }

    Ok(snapshot)
}

async fn get_debug_client(state: &BackendState, session_id: &str) -> DcResult<Arc<DapClient>> {
    state.debug_registry.manager.get_client(session_id).await
}

#[tauri::command]
pub async fn debug_build_zero_config_launch(
    mut request: ZeroConfigLaunchRequest,
    state: State<'_, BackendState>,
) -> DcResult<LaunchConfiguration> {
    if state.connection.is_remote() {
        return crate::remote_routing::remote_call(
            &state,
            "debug.build_zero_config_launch",
            serde_json::json!({ "request": request }),
        )
        .await;
    }
    let fallback_root = state
        .active_workspace_root()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    match &mut request {
        ZeroConfigLaunchRequest::File { workspace_root, .. }
        | ZeroConfigLaunchRequest::NpmScript { workspace_root, .. }
        | ZeroConfigLaunchRequest::Test { workspace_root, .. }
        | ZeroConfigLaunchRequest::Cargo { workspace_root, .. } => {
            if workspace_root.trim().is_empty() && !fallback_root.is_empty() {
                *workspace_root = fallback_root;
            }
        }
    }
    tokio::task::spawn_blocking(move || build_zero_config_launch(&request))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn debug_list_sessions(
    state: State<'_, BackendState>,
) -> DcResult<Vec<DebugSessionSnapshot>> {
    if state.connection.is_remote() {
        return crate::remote_routing::remote_call(
            &state,
            "debug.list_sessions",
            serde_json::json!({}),
        )
        .await;
    }
    Ok(state.debug_registry.manager.list_sessions().await)
}

#[tauri::command]
pub async fn debug_get_session_snapshot(
    session_id: String,
    thread_id: Option<u64>,
    state: State<'_, BackendState>,
) -> DcResult<DebugSessionSnapshot> {
    if state.connection.is_remote() {
        return crate::remote_routing::remote_call(
            &state,
            "debug.get_session_snapshot",
            serde_json::json!({ "sessionId": session_id, "threadId": thread_id }),
        )
        .await;
    }
    state
        .debug_registry
        .manager
        .refresh_session_snapshot_for_thread(&session_id, thread_id)
        .await
}

#[tauri::command]
pub async fn debug_set_exception_breakpoints(
    session_id: String,
    filters: Vec<String>,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        let _: serde_json::Value = crate::remote_routing::remote_call(
            &state,
            "debug.set_exception_breakpoints",
            serde_json::json!({ "sessionId": session_id, "filters": filters }),
        )
        .await?;
        return Ok(());
    }
    state
        .debug_registry
        .manager
        .set_exception_breakpoints(&session_id, &filters)
        .await
}

#[tauri::command]
pub async fn debug_control_session(
    session_id: String,
    action: String,
    thread_id: Option<u64>,
    state: State<'_, BackendState>,
) -> DcResult<DebugSessionSnapshot> {
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        return crate::remote_routing::remote_call(
            &state,
            "debug.control_session",
            serde_json::json!({ "sessionId": session_id, "action": action, "threadId": thread_id }),
        )
        .await;
    }
    match action.as_str() {
        "terminate" => {
            return state
                .debug_registry
                .manager
                .stop_session_tree(&session_id, true)
                .await;
        }
        "disconnect" | "stop" => {
            return state
                .debug_registry
                .manager
                .stop_session_tree(&session_id, false)
                .await;
        }
        _ => {}
    }

    let client = get_debug_client(&state, &session_id).await?;
    let tid = thread_id
        .or_else(|| client.snapshot().active_thread_id)
        .unwrap_or(1);

    let mut step_rx = client.subscribe();
    match action.as_str() {
        "continue" => {
            let _ = client.continue_execution(tid).await?;
            wait_for_fresh_stop_event(&mut step_rx, Duration::from_millis(400)).await;
        }
        "next" | "stepOver" => {
            client.next(tid).await?;
            wait_for_fresh_stop_event(&mut step_rx, Duration::from_millis(1200)).await;
        }
        "stepIn" => {
            client.step_in(tid).await?;
            wait_for_fresh_stop_event(&mut step_rx, Duration::from_millis(1200)).await;
        }
        "stepOut" => {
            client.step_out(tid).await?;
            wait_for_fresh_stop_event(&mut step_rx, Duration::from_millis(1200)).await;
        }
        "pause" => {
            client.pause(tid).await?;
            wait_for_fresh_stop_event(&mut step_rx, Duration::from_millis(1200)).await;
        }
        "restart" => {
            client.restart(None).await?;
            wait_for_fresh_stop_event(&mut step_rx, Duration::from_millis(1200)).await;
        }
        other => {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Unsupported debug control action '{other}'"),
            ));
        }
    }

    state
        .debug_registry
        .manager
        .refresh_session_snapshot(&session_id)
        .await
}

#[tauri::command]
pub async fn debug_sync_breakpoints(
    session_id: Option<String>,
    file_path: String,
    breakpoints: Vec<BreakpointSpec>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<BreakpointSpec>> {
    let Some(sid) = session_id.filter(|s| !s.trim().is_empty()) else {
        return Ok(breakpoints);
    };
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        return crate::remote_routing::remote_call(&state, "debug.sync_breakpoints", serde_json::json!({ "sessionId": sid, "filePath": file_path, "breakpoints": breakpoints })).await;
    }
    state
        .debug_registry
        .manager
        .sync_breakpoints(&sid, &file_path, &breakpoints)
        .await
}

#[tauri::command]
pub async fn debug_get_scopes(
    session_id: String,
    frame_id: u64,
    state: State<'_, BackendState>,
) -> DcResult<Vec<DebugScope>> {
    if state.connection.is_remote() {
        return crate::remote_routing::remote_call(
            &state,
            "debug.get_scopes",
            serde_json::json!({ "sessionId": session_id, "frameId": frame_id }),
        )
        .await;
    }
    let client = get_debug_client(&state, &session_id).await?;
    client.scopes(frame_id).await
}

#[tauri::command]
pub async fn debug_get_variables(
    session_id: String,
    variables_reference: u64,
    state: State<'_, BackendState>,
) -> DcResult<Vec<DebugVariable>> {
    if state.connection.is_remote() {
        return crate::remote_routing::remote_call(&state, "debug.get_variables", serde_json::json!({ "sessionId": session_id, "variablesReference": variables_reference })).await;
    }
    let client = get_debug_client(&state, &session_id).await?;
    client.variables(variables_reference).await
}

#[tauri::command]
pub async fn debug_set_variable(
    session_id: String,
    variables_reference: u64,
    name: String,
    value: String,
    state: State<'_, BackendState>,
) -> DcResult<DebugVariable> {
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        return crate::remote_routing::remote_call(&state, "debug.set_variable", serde_json::json!({ "sessionId": session_id, "variablesReference": variables_reference, "name": name, "value": value })).await;
    }
    let client = get_debug_client(&state, &session_id).await?;
    client
        .set_variable(variables_reference, &name, &value)
        .await
}

#[tauri::command]
pub async fn debug_evaluate(
    session_id: String,
    expression: String,
    frame_id: Option<u64>,
    context: Option<DebugEvaluateContext>,
    state: State<'_, BackendState>,
) -> DcResult<WatchEvaluationResult> {
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        return crate::remote_routing::remote_call(&state, "debug.evaluate", serde_json::json!({ "sessionId": session_id, "expression": expression, "frameId": frame_id, "context": context })).await;
    }
    let client = get_debug_client(&state, &session_id).await?;
    client
        .evaluate(
            &expression,
            frame_id,
            context.unwrap_or(DebugEvaluateContext::Repl),
        )
        .await
}

#[tauri::command]
pub async fn debug_get_inline_values(
    session_id: String,
    file_path: String,
    active_line: u32,
    state: State<'_, BackendState>,
) -> DcResult<Vec<InlineDebugValue>> {
    let client = get_debug_client(&state, &session_id).await?;
    let snap = client.snapshot();
    let Some(scope_ref) = snap
        .scopes
        .iter()
        .find(|s| !s.expensive && s.variables_reference > 0)
        .or_else(|| snap.scopes.first())
        .map(|s| s.variables_reference)
    else {
        return Ok(Vec::new());
    };
    let vars = client.variables(scope_ref).await.unwrap_or_default();
    let prev = client.previous_variables_map();
    let path_owned = file_path.clone();

    let source_text =
        tokio::task::spawn_blocking(move || std::fs::read_to_string(Path::new(&path_owned)).ok())
            .await
            .map_err(join_err)?;

    let Some(content) = source_text else {
        return Ok(Vec::new());
    };
    let lines: Vec<&str> = content.lines().collect();
    Ok(extract_inline_values(
        &file_path,
        &lines,
        active_line,
        &vars,
        &prev,
    ))
}

#[tauri::command]
pub async fn debug_drain_console(
    session_id: String,
    state: State<'_, BackendState>,
) -> DcResult<Vec<DebugConsoleEntryDto>> {
    let console = state.debug_registry.console_for(&session_id);
    let mut guard = console
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    Ok(guard.drain(..).collect())
}

#[tauri::command]
pub async fn debug_disassemble(
    session_id: String,
    memory_reference: String,
    offset: Option<i64>,
    instruction_offset: Option<i64>,
    instruction_count: Option<u32>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<DisassemblyInstruction>> {
    let client = get_debug_client(&state, &session_id).await?;
    client
        .disassemble(
            &memory_reference,
            offset.unwrap_or(0),
            instruction_offset.unwrap_or(0),
            instruction_count.unwrap_or(32),
            true,
        )
        .await
}

#[tauri::command]
pub async fn debug_read_memory(
    session_id: String,
    memory_reference: String,
    offset: Option<i64>,
    count: Option<usize>,
    state: State<'_, BackendState>,
) -> DcResult<HexMemorySnapshot> {
    let client = get_debug_client(&state, &session_id).await?;
    let mem_cache = state.debug_registry.memory_cache_for(&session_id);

    let prev_bytes = mem_cache
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&memory_reference)
        .cloned();

    let (snapshot, raw) = client
        .read_memory(
            &memory_reference,
            offset.unwrap_or(0),
            count.unwrap_or(256),
            prev_bytes.as_deref(),
        )
        .await?;

    mem_cache
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(memory_reference, raw);

    Ok(snapshot)
}

#[tauri::command]
pub async fn debug_write_memory(
    session_id: String,
    memory_reference: String,
    offset: Option<i64>,
    bytes: Vec<u8>,
    state: State<'_, BackendState>,
) -> DcResult<usize> {
    let client = get_debug_client(&state, &session_id).await?;
    client
        .write_memory(&memory_reference, offset.unwrap_or(0), &bytes, false)
        .await
}

#[tauri::command]
pub async fn debug_set_function_breakpoints(
    session_id: String,
    breakpoints: Vec<FunctionBreakpoint>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<FunctionBreakpoint>> {
    let client = get_debug_client(&state, &session_id).await?;
    client.set_function_breakpoints(&breakpoints).await
}

#[tauri::command]
pub async fn debug_data_breakpoint_info(
    session_id: String,
    variables_reference: Option<u64>,
    name: String,
    frame_id: Option<u64>,
    state: State<'_, BackendState>,
) -> DcResult<DataBreakpointInfoResponse> {
    let client = get_debug_client(&state, &session_id).await?;
    client
        .data_breakpoint_info(variables_reference, &name, frame_id)
        .await
}

#[tauri::command]
pub async fn debug_set_data_breakpoints(
    session_id: String,
    breakpoints: Vec<DataBreakpoint>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<DataBreakpoint>> {
    let client = get_debug_client(&state, &session_id).await?;
    client.set_data_breakpoints(&breakpoints).await
}

#[tauri::command]
pub async fn debug_step_in_targets(
    session_id: String,
    frame_id: u64,
    state: State<'_, BackendState>,
) -> DcResult<Vec<StepInTarget>> {
    let client = get_debug_client(&state, &session_id).await?;
    client.step_in_targets(frame_id).await
}

#[tauri::command]
pub async fn debug_goto_targets(
    session_id: String,
    source_path: String,
    line: u32,
    column: Option<u32>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<GotoTarget>> {
    let client = get_debug_client(&state, &session_id).await?;
    client.goto_targets(&source_path, line, column).await
}

#[tauri::command]
pub async fn debug_goto(
    session_id: String,
    thread_id: u64,
    target_id: u64,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    let client = get_debug_client(&state, &session_id).await?;
    client.goto(thread_id, target_id).await
}

#[tauri::command]
pub async fn debug_loaded_sources(
    session_id: String,
    state: State<'_, BackendState>,
) -> DcResult<Vec<LoadedSourceInfo>> {
    if state.connection.is_remote() {
        return crate::remote_routing::remote_call(
            &state,
            "debug.loaded_sources",
            serde_json::json!({ "sessionId": session_id }),
        )
        .await;
    }
    let client = get_debug_client(&state, &session_id).await?;
    client.loaded_sources().await
}

// ---------------------------------------------------------------------------
// Prompt 053-B: Streaming Test Runner & Live Unit Testing Watcher IPC
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn test_run_suite(
    request: TestRunRequest,
    on_event: Channel<TestRunEvent>,
    state: State<'_, BackendState>,
) -> DcResult<TestRunExecutionDto> {
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        return crate::remote_dev_routing::remote_test_run_suite(&state, request, on_event).await;
    }
    let active_ws = state.active_workspace_root();
    let explicit_ws = request.workspace_root.trim().to_string();
    tokio::task::spawn_blocking(move || -> DcResult<()> {
        if let Some(ref active) = active_ws {
            require_trusted_workspace(active)?;
        }
        if !explicit_ws.is_empty() {
            require_trusted_workspace(Path::new(&explicit_ws))?;
        }
        if active_ws.is_none() && explicit_ws.is_empty() {
            require_trusted_workspace(Path::new(""))?;
        }
        Ok(())
    })
    .await
    .map_err(join_err)??;

    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut runs = state
            .test_registry
            .active_runs
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        runs.insert(request.run_id.clone(), Arc::clone(&cancel));
    }

    let mut results: Vec<TestCaseResult> = Vec::new();
    let mut output_lines: Vec<String> = Vec::new();
    let mut coverage: Option<CoverageReport> = None;

    let run_result = run_tests_streaming(&request, Arc::clone(&cancel), |event| {
        crate::test_runner_helpers::record_streamed_test_event(
            &event,
            &mut results,
            &mut output_lines,
            &mut coverage,
            MAX_OUTPUT_LINES,
        );
        let _ = on_event.send(event);
    })
    .await;

    {
        let mut runs = state
            .test_registry
            .active_runs
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        runs.remove(&request.run_id);
    }

    let summary = run_result?;
    crate::test_runner_helpers::prune_redundant_go_parent_failures(&mut results);
    if let Ok(mut guard) = state.test_registry.last_failures.lock() {
        *guard = results
            .iter()
            .filter(|r| {
                matches!(
                    r.status,
                    dc_test::TestStatus::Failed | dc_test::TestStatus::Error
                )
            })
            .cloned()
            .collect();
    }
    Ok(TestRunExecutionDto {
        summary,
        results,
        coverage,
        output_lines,
    })
}

#[tauri::command]
pub async fn test_cancel_run(run_id: String, state: State<'_, BackendState>) -> DcResult<bool> {
    if state.connection.is_remote() {
        return crate::remote_routing::remote_call(
            &state,
            "test.cancel_run",
            serde_json::json!({ "runId": run_id }),
        )
        .await;
    }
    let runs = state
        .test_registry
        .active_runs
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    if let Some(flag) = runs.get(&run_id) {
        flag.store(true, Ordering::Relaxed);
        Ok(true)
    } else {
        Ok(false)
    }
}

#[tauri::command]
pub async fn test_load_workspace_coverage(
    workspace_root: String,
) -> DcResult<Option<CoverageReport>> {
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        return crate::remote_routing::remote_call_conn(
            &conn,
            "test.load_coverage",
            serde_json::json!({}),
        )
        .await;
    }
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || discover_workspace_coverage(&root))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn test_start_live_watch(
    workspace_root: String,
    debounce_ms: Option<u64>,
    on_plan: Channel<LiveTestingPlan>,
    state: State<'_, BackendState>,
) -> DcResult<bool> {
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        return crate::remote_dev_routing::remote_test_start_live_watch(
            &state,
            debounce_ms,
            on_plan,
        )
        .await;
    }
    let active_ws = state.active_workspace_root();
    let explicit_ws = workspace_root.trim().to_string();
    let debounce = debounce_ms.unwrap_or(200);
    let (watcher, mut rx) = tokio::task::spawn_blocking(move || {
        if let Some(ref active) = active_ws {
            require_trusted_workspace(active)?;
        }
        if !explicit_ws.is_empty() {
            require_trusted_workspace(Path::new(&explicit_ws))?;
        }
        if active_ws.is_none() && explicit_ws.is_empty() {
            require_trusted_workspace(Path::new(""))?;
        }
        LiveTestWatcher::start_with_trust(PathBuf::from(&explicit_ws), debounce, true)
    })
    .await
    .map_err(join_err)??;
    {
        let mut guard = state
            .test_registry
            .live_watcher
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if let Some(prev) = guard.take() {
            prev.stop();
        }
        *guard = Some(watcher);
    }

    tokio::spawn(async move {
        while let Some(plan) = rx.recv().await {
            if on_plan.send(plan).is_err() {
                break;
            }
        }
    });

    Ok(true)
}

#[tauri::command]
pub async fn test_stop_live_watch(state: State<'_, BackendState>) -> DcResult<()> {
    if state.connection.is_remote() {
        let _: serde_json::Value = crate::remote_routing::remote_call(
            &state,
            "test.stop_live_watch",
            serde_json::json!({}),
        )
        .await?;
        return Ok(());
    }
    let mut guard = state
        .test_registry
        .live_watcher
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    if let Some(prev) = guard.take() {
        prev.stop();
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Prompt 053-C: Native HTTP Client Commands (Environments, History, Cookie Jar)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn http_list_environments(base_dir: Option<String>) -> DcResult<HttpEnvConfig> {
    let dir = base_dir
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    tokio::task::spawn_blocking(move || load_env_config(&dir))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn http_clear_history() -> DcResult<()> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || {
        let store = HttpHistoryStore::new(dir.join(HISTORY_FILE_NAME));
        store.clear()
    })
    .await
    .map_err(join_err)?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_in_terminal_respects_shell_interpretation_and_env_unset() {
        let shell_req = build_run_in_terminal_shell_request(TerminalSpawnRequest {
            session_id: "sess-1".to_owned(),
            title: Some("Debug Shell".to_owned()),
            cwd: Some("/tmp".to_owned()),
            args: vec!["node".to_owned(), "index.js".to_owned()],
            env: BTreeMap::from([
                ("NODE_ENV".to_owned(), Some("development".to_owned())),
                ("NODE_OPTIONS".to_owned(), None),
            ]),
            args_can_be_interpreted_by_shell: true,
        })
        .expect("shell interpreted request");

        #[cfg(windows)]
        {
            assert_eq!(shell_req.command.as_deref(), Some("cmd.exe"));
            assert_eq!(shell_req.args, vec!["/C", "node index.js"]);
        }
        #[cfg(not(windows))]
        {
            assert_eq!(shell_req.command.as_deref(), Some("/bin/sh"));
            assert_eq!(shell_req.args, vec!["-c", "node index.js"]);
        }
        assert_eq!(
            shell_req.env.get("NODE_ENV").map(String::as_str),
            Some("development")
        );
        assert_eq!(
            shell_req.env_remove.as_deref(),
            Some(&["NODE_OPTIONS".to_owned()][..])
        );

        let direct_req = build_run_in_terminal_shell_request(TerminalSpawnRequest {
            session_id: "sess-2".to_owned(),
            title: None,
            cwd: None,
            args: vec!["python3".to_owned(), "-m".to_owned(), "pytest".to_owned()],
            env: BTreeMap::new(),
            args_can_be_interpreted_by_shell: false,
        })
        .expect("direct exec request");
        assert_eq!(direct_req.command.as_deref(), Some("python3"));
        assert_eq!(direct_req.args, vec!["-m", "pytest"]);
        assert!(direct_req.env_remove.is_none());
    }
}
