use crate::commands::{BackendState, ensure_workspace_trusted, resolve_config_dir};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_debug::{
    BreakpointSpec, DapClient, DataBreakpoint, DataBreakpointInfoResponse, DebugAdapterKind,
    DebugEvaluateContext, DebugEvent, DebugScope, DebugSessionSnapshot, DebugSessionState,
    DebugVariable, DisassemblyInstruction, FunctionBreakpoint, GotoTarget, HexMemorySnapshot,
    InlineDebugValue, LaunchConfiguration, LaunchRequestKind, LoadedSourceInfo, MockDapSession,
    OutputCategory, StepInTarget, VariableExpansionContext, WatchEvaluationResult,
    detect_debug_adapters, expand_launch_configuration, extract_inline_values,
};
use dc_http::{
    HISTORY_FILE_NAME, HttpEnvConfig, HttpExecutionOptions, HttpHistoryStore, HttpRequestBlock,
    HttpResponseData, current_iso8601_utc, load_env_config, send_http_request_with_jar,
};
use dc_test::{
    CoverageReport, LiveTestWatcher, LiveTestingPlan, TestCaseResult, TestRunEvent, TestRunRequest,
    TestRunSummary, discover_workspace_coverage, run_tests_streaming,
};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::State;
use tauri::ipc::Channel;
use tokio::sync::Mutex as AsyncMutex;

const MAX_CONSOLE_ENTRIES: usize = 500;
const MAX_OUTPUT_LINES: usize = 2_000;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("task join error: {err}"))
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

struct ManagedDebugSession {
    client: Arc<DapClient>,
    mock_server_handle: Option<tokio::task::JoinHandle<DcResult<()>>>,
    console: Arc<Mutex<VecDeque<DebugConsoleEntryDto>>>,
    memory_snapshots: Arc<Mutex<HashMap<String, Vec<u8>>>>,
}

impl Drop for ManagedDebugSession {
    fn drop(&mut self) {
        if let Some(handle) = self.mock_server_handle.take() {
            handle.abort();
        }
    }
}

#[derive(Default)]
pub struct DebugSessionRegistry {
    sessions: AsyncMutex<HashMap<String, ManagedDebugSession>>,
    next_id: AtomicU64,
}

impl DebugSessionRegistry {
    pub fn next_session_id(&self) -> String {
        let n = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        format!("dap-session-{n}")
    }
}

#[derive(Default)]
pub struct TestRuntimeRegistry {
    active_runs: Mutex<HashMap<String, Arc<AtomicBool>>>,
    live_watcher: Mutex<Option<LiveTestWatcher>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestRunExecutionDto {
    pub summary: TestRunSummary,
    pub results: Vec<TestCaseResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coverage: Option<CoverageReport>,
    pub output_lines: Vec<String>,
}

// ---------------------------------------------------------------------------
// Prompt 053-A: Live DAP Debugger IPC Commands
// ---------------------------------------------------------------------------

async fn refresh_paused_snapshot(client: &DapClient) -> DebugSessionSnapshot {
    let mut snap = client.snapshot();
    if snap.state == DebugSessionState::Paused
        && let Ok(threads) = client.threads().await
    {
        let active_tid = snap
            .active_thread_id
            .or_else(|| threads.first().map(|t| t.id));
        if let Some(tid) = active_tid
            && let Ok(frames) = client.stack_trace(tid, Some(0), Some(50)).await
            && let Some(top) = frames.first()
        {
            let _ = client.scopes(top.id).await;
        }
        snap = client.snapshot();
    }
    snap
}

async fn wait_for_initial_stop_or_ready(client: &DapClient, timeout: Duration) {
    let mut rx = client.subscribe();
    let deadline = tokio::time::Instant::now() + timeout;
    while tokio::time::Instant::now() < deadline {
        if matches!(
            client.state(),
            DebugSessionState::Paused | DebugSessionState::Terminated
        ) {
            break;
        }
        match tokio::time::timeout(Duration::from_millis(40), rx.recv()).await {
            Ok(Ok(DebugEvent::Stopped { .. } | DebugEvent::Terminated { .. })) => break,
            Ok(Err(tokio::sync::broadcast::error::RecvError::Closed)) => break,
            _ => {}
        }
    }
}

#[tauri::command]
pub async fn debug_start_session(
    config: LaunchConfiguration,
    breakpoints: Vec<BreakpointSpec>,
    workspace_root: Option<String>,
    on_event: Channel<DebugEvent>,
    state: State<'_, BackendState>,
) -> DcResult<DebugSessionSnapshot> {
    let root = workspace_root
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));

    let adapter_kind = config.adapter_kind();
    if adapter_kind != DebugAdapterKind::Mock {
        ensure_workspace_trusted(&root, None)?;
    }

    let ctx = VariableExpansionContext {
        workspace_folder: root.clone(),
        file: None,
        env: std::env::vars().collect(),
        fallback_process_env: true,
    };
    let expanded = expand_launch_configuration(&config, &ctx);
    let session_id = state.debug_registry.next_session_id();
    let session_name = if expanded.name.trim().is_empty() {
        format!("{adapter_kind:?}")
    } else {
        expanded.name.clone()
    };

    let (client, mock_server_handle) = if adapter_kind == DebugAdapterKind::Mock {
        let (cli, handle) = MockDapSession::spawn(&session_id).into_parts();
        (Arc::new(cli), Some(handle))
    } else if expanded.request == LaunchRequestKind::Attach
        && let Some(port) = expanded.port
    {
        let host = expanded.host.as_deref().unwrap_or("127.0.0.1");
        let addr = format!("{host}:{port}");
        let cli = DapClient::connect_tcp(&session_id, &session_name, adapter_kind, &addr).await?;
        (Arc::new(cli), None)
    } else {
        let root_for_detect = root.clone();
        let detected = tokio::task::spawn_blocking(move || detect_debug_adapters(&root_for_detect))
            .await
            .map_err(join_err)?;
        let matching = detected
            .into_iter()
            .find(|a| a.kind == adapter_kind && a.available);
        let Some(adapter) = matching else {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!(
                    "Debug adapter for '{}' is not installed or unavailable. Install '{}' (or VS Code's adapter extension) and verify it is on PATH.",
                    expanded.r#type,
                    match adapter_kind {
                        DebugAdapterKind::Node | DebugAdapterKind::Browser =>
                            "js-debug-dap / ms-vscode.js-debug",
                        DebugAdapterKind::CodeLldb => "codelldb",
                        DebugAdapterKind::LldbDap => "lldb-dap",
                        DebugAdapterKind::Gdb => "gdb (14+ with --interpreter=dap)",
                        DebugAdapterKind::Mock => "mock",
                    }
                ),
            ));
        };
        let cwd = expanded
            .cwd
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| root.clone());
        let cli = DapClient::spawn_stdio(
            &session_id,
            &session_name,
            adapter_kind,
            &adapter.command,
            &adapter.args,
            Some(&cwd),
            &expanded.env,
        )?;
        (Arc::new(cli), None)
    };

    // Subscribe to events before initialize so no output/stopped events are missed.
    let console: Arc<Mutex<VecDeque<DebugConsoleEntryDto>>> = Arc::new(Mutex::new(VecDeque::new()));
    let console_bg = Arc::clone(&console);
    let mut rx = client.subscribe();
    let seq_counter = Arc::new(AtomicU64::new(1));
    tokio::spawn(async move {
        while let Ok(ev) = rx.recv().await {
            if let DebugEvent::Output {
                category,
                ref output,
                ref source,
                line,
                ..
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
                if let Ok(mut guard) = console_bg.lock() {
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
            let _ = on_event.send(ev);
        }
    });

    // Execute standard DAP 1.60 handshake.
    let adapter_id = if expanded.r#type.trim().is_empty() {
        "dev-commander"
    } else {
        expanded.r#type.as_str()
    };
    let caps = client.initialize(adapter_id).await?;

    // Sync initial breakpoints grouped by source file.
    let mut by_file: BTreeMap<String, Vec<BreakpointSpec>> = BTreeMap::new();
    for bp in breakpoints {
        if bp.enabled {
            by_file.entry(bp.file_path.clone()).or_default().push(bp);
        }
    }
    for (file, list) in &by_file {
        let _ = client.set_breakpoints(file, list).await;
    }

    match expanded.request {
        LaunchRequestKind::Launch => client.launch(&expanded).await?,
        LaunchRequestKind::Attach => client.attach(&expanded).await?,
    }
    if caps.supports_configuration_done_request {
        let _ = client.configuration_done().await;
    }

    wait_for_initial_stop_or_ready(&client, Duration::from_millis(600)).await;
    let snapshot = refresh_paused_snapshot(&client).await;

    let mut sessions = state.debug_registry.sessions.lock().await;
    sessions.insert(
        session_id,
        ManagedDebugSession {
            client,
            mock_server_handle,
            console,
            memory_snapshots: Arc::new(Mutex::new(HashMap::new())),
        },
    );

    Ok(snapshot)
}

async fn get_debug_client(state: &BackendState, session_id: &str) -> DcResult<Arc<DapClient>> {
    let sessions = state.debug_registry.sessions.lock().await;
    sessions
        .get(session_id)
        .map(|s| Arc::clone(&s.client))
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Active debug session not found: '{session_id}'"),
            )
        })
}

#[tauri::command]
pub async fn debug_control_session(
    session_id: String,
    action: String,
    thread_id: Option<u64>,
    state: State<'_, BackendState>,
) -> DcResult<DebugSessionSnapshot> {
    let client = get_debug_client(&state, &session_id).await?;
    let tid = thread_id
        .or_else(|| client.snapshot().active_thread_id)
        .unwrap_or(1);

    match action.as_str() {
        "continue" => {
            let _ = client.continue_execution(tid).await?;
            wait_for_initial_stop_or_ready(&client, Duration::from_millis(400)).await;
        }
        "next" | "stepOver" => {
            client.next(tid).await?;
            wait_for_initial_stop_or_ready(&client, Duration::from_millis(400)).await;
        }
        "stepIn" => {
            client.step_in(tid).await?;
            wait_for_initial_stop_or_ready(&client, Duration::from_millis(400)).await;
        }
        "stepOut" => {
            client.step_out(tid).await?;
            wait_for_initial_stop_or_ready(&client, Duration::from_millis(400)).await;
        }
        "pause" => {
            client.pause(tid).await?;
            wait_for_initial_stop_or_ready(&client, Duration::from_millis(400)).await;
        }
        "restart" => {
            client.restart(None).await?;
            wait_for_initial_stop_or_ready(&client, Duration::from_millis(400)).await;
        }
        "terminate" => {
            let _ = client.terminate(false).await;
            let _ = client.shutdown().await;
            let mut sessions = state.debug_registry.sessions.lock().await;
            sessions.remove(&session_id);
            return Ok(client.snapshot());
        }
        "disconnect" | "stop" => {
            let _ = client.disconnect(true).await;
            let _ = client.shutdown().await;
            let mut sessions = state.debug_registry.sessions.lock().await;
            sessions.remove(&session_id);
            return Ok(client.snapshot());
        }
        other => {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Unsupported debug control action '{other}'"),
            ));
        }
    }

    Ok(refresh_paused_snapshot(&client).await)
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
    let client = get_debug_client(&state, &sid).await?;
    client.set_breakpoints(&file_path, &breakpoints).await
}

#[tauri::command]
pub async fn debug_get_scopes(
    session_id: String,
    frame_id: u64,
    state: State<'_, BackendState>,
) -> DcResult<Vec<DebugScope>> {
    let client = get_debug_client(&state, &session_id).await?;
    client.scopes(frame_id).await
}

#[tauri::command]
pub async fn debug_get_variables(
    session_id: String,
    variables_reference: u64,
    state: State<'_, BackendState>,
) -> DcResult<Vec<DebugVariable>> {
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
    let sessions = state.debug_registry.sessions.lock().await;
    let Some(managed) = sessions.get(&session_id) else {
        return Ok(Vec::new());
    };
    let mut guard = managed
        .console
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
    let (client, mem_cache) = {
        let sessions = state.debug_registry.sessions.lock().await;
        let managed = sessions.get(&session_id).ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Active debug session not found: '{session_id}'"),
            )
        })?;
        (
            Arc::clone(&managed.client),
            Arc::clone(&managed.memory_snapshots),
        )
    };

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
    let root = PathBuf::from(&request.workspace_root);
    ensure_workspace_trusted(&root, None)?;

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
        match &event {
            TestRunEvent::TestFinished {
                test_id,
                full_name,
                file_path,
                line,
                status,
                duration_ms,
                failure,
                stdout,
                stderr,
                ..
            } => {
                let item = TestCaseResult {
                    test_id: test_id.clone(),
                    full_name: full_name.clone(),
                    file_path: file_path.clone(),
                    line: *line,
                    status: *status,
                    duration_ms: *duration_ms,
                    failure: failure.clone(),
                    stdout: stdout.clone(),
                    stderr: stderr.clone(),
                };
                if let Some(existing) = results.iter_mut().find(|r| r.test_id == item.test_id) {
                    *existing = item;
                } else {
                    results.push(item);
                }
            }
            TestRunEvent::Output { line, .. } => {
                if output_lines.len() >= MAX_OUTPUT_LINES {
                    output_lines.remove(0);
                }
                output_lines.push(line.clone());
            }
            TestRunEvent::CoverageReady { report, .. } => {
                coverage = Some(report.clone());
            }
            _ => {}
        }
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
    Ok(TestRunExecutionDto {
        summary,
        results,
        coverage,
        output_lines,
    })
}

#[tauri::command]
pub async fn test_cancel_run(run_id: String, state: State<'_, BackendState>) -> DcResult<bool> {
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
    let root = PathBuf::from(&workspace_root);
    ensure_workspace_trusted(&root, None)?;

    let (watcher, mut rx) = LiveTestWatcher::start(root, debounce_ms.unwrap_or(200))?;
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
pub async fn http_clear_history(config_dir: Option<String>) -> DcResult<()> {
    let dir = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || {
        let store = HttpHistoryStore::new(dir.join(HISTORY_FILE_NAME));
        store.clear()
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn http_execute_request_live(
    request: HttpRequestBlock,
    options: Option<HttpExecutionOptions>,
    config_dir: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<HttpResponseData> {
    let opts = options.unwrap_or_default();
    let response =
        send_http_request_with_jar(&request, &opts, Some(Arc::clone(&state.http_cookie_jar)))
            .await?;

    let dir = resolve_config_dir(config_dir);
    let req_clone = request.clone();
    let resp_clone = response.clone();
    let env_name = opts.environment.clone();
    let _ = tokio::task::spawn_blocking(move || {
        let store = HttpHistoryStore::new(dir.join(HISTORY_FILE_NAME));
        let _ = store.record(&req_clone, &resp_clone, env_name.as_deref(), &[]);
    })
    .await;

    Ok(response)
}
