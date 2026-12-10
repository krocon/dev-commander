//! Remote RPC handlers for `test.*` and `debug.*` (streaming test runner, live watch,
//! and real `dc-debug` DAP sessions running on the remote host).

use crate::handlers_fs_editor::required_str;
use crate::state::RemoteServerState;
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_debug::{
    AdapterLaunchSpec, BreakpointSpec, DebugAdapterKind, DebugEvaluateContext, DebugEvent,
    DebugSessionState, LaunchConfigFile, LaunchConfiguration, LaunchRequestKind,
    VariableExpansionContext, ZeroConfigLaunchRequest, build_zero_config_launch,
    detect_debug_adapters_with_adapters_dir, expand_launch_configuration,
    load_workspace_launch_configs, save_dev_commander_launch_config,
};
use dc_test::{
    CoverageReport, DiscoveryOptions, LiveTestWatcher, StructuredTestRunRequest, TestCaseResult,
    TestNode, TestRunEvent, TestRunRequest, discover_workspace_coverage,
    discover_workspace_tests_with_options, execute_structured_test_run,
    list_registered_test_runners, plan_affected_tests_with_arch, run_tests_streaming,
};
use serde_json::{Value, json};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::sync::broadcast;

const MAX_REMOTE_TEST_OUTPUT_LINES: usize = 2_000;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(
        DcErrorCode::Internal,
        format!("Remote test/debug worker task failed: {err}"),
    )
}

pub async fn dispatch_debug_test(
    state: &Arc<RemoteServerState>,
    method: &str,
    params: Value,
) -> DcResult<Option<Value>> {
    match method {
        // Test Runner
        "test.list_runners" => Ok(Some(handle_test_list_runners().await?)),
        "test.discover" => Ok(Some(handle_test_discover(state).await?)),
        "test.plan_live_affected" => Ok(Some(handle_test_plan_live_affected(state, params).await?)),
        "test.run" => Ok(Some(handle_test_run(state, params).await?)),
        "test.run_suite" => Ok(Some(handle_test_run_suite(state, params).await?)),
        "test.cancel_run" => Ok(Some(handle_test_cancel_run(state, params).await?)),
        "test.run_structured" => Ok(Some(handle_test_run_structured(state, params).await?)),
        "test.load_coverage" => Ok(Some(handle_test_load_coverage(state).await?)),
        "test.start_live_watch" => Ok(Some(handle_test_start_live_watch(state, params).await?)),
        "test.stop_live_watch" => Ok(Some(handle_test_stop_live_watch(state).await?)),
        // Debugger (Real DAP Sessions)
        "debug.detect_adapters" => Ok(Some(handle_debug_detect_adapters(state).await?)),
        "debug.load_launch_configs" => Ok(Some(handle_debug_load_launch_configs(state).await?)),
        "debug.save_launch_configs" => {
            Ok(Some(handle_debug_save_launch_configs(state, params).await?))
        }
        "debug.build_zero_config_launch" => Ok(Some(
            handle_debug_build_zero_config_launch(state, params).await?,
        )),
        "debug.start_session" => Ok(Some(handle_debug_start_session(state, params).await?)),
        "debug.list_sessions" => Ok(Some(handle_debug_list_sessions(state).await?)),
        "debug.get_session_snapshot" => Ok(Some(
            handle_debug_get_session_snapshot(state, params).await?,
        )),
        "debug.set_exception_breakpoints" => Ok(Some(
            handle_debug_set_exception_breakpoints(state, params).await?,
        )),
        "debug.control_session" => Ok(Some(handle_debug_control_session(state, params).await?)),
        "debug.stop_session" => Ok(Some(handle_debug_stop_session(state, params).await?)),
        "debug.sync_breakpoints" => Ok(Some(handle_debug_sync_breakpoints(state, params).await?)),
        "debug.get_scopes" => Ok(Some(handle_debug_get_scopes(state, params).await?)),
        "debug.get_variables" => Ok(Some(handle_debug_get_variables(state, params).await?)),
        "debug.set_variable" => Ok(Some(handle_debug_set_variable(state, params).await?)),
        "debug.evaluate" => Ok(Some(handle_debug_evaluate(state, params).await?)),
        "debug.loaded_sources" => Ok(Some(handle_debug_loaded_sources(state, params).await?)),
        _ => Ok(None),
    }
}

// ---------------------------------------------------------------------------
// Test Runner
// ---------------------------------------------------------------------------

async fn handle_test_list_runners() -> DcResult<Value> {
    let runners = tokio::task::spawn_blocking(list_registered_test_runners)
        .await
        .map_err(join_err)?;
    serde_json::to_value(runners).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_test_discover(state: &Arc<RemoteServerState>) -> DcResult<Value> {
    let root = state.workspace_root();
    let trusted = state.is_trusted();
    let res = tokio::task::spawn_blocking(move || {
        discover_workspace_tests_with_options(
            &root,
            &DiscoveryOptions {
                workspace_trusted: trusted,
                ..DiscoveryOptions::default()
            },
        )
    })
    .await
    .map_err(join_err)??;
    serde_json::to_value(res).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_test_plan_live_affected(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    let changed_files: Vec<String> = params
        .get("changedFiles")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let discovered_tests: Vec<TestNode> = params
        .get("discoveredTests")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let root = state.workspace_root();
    let plan = tokio::task::spawn_blocking(move || {
        plan_affected_tests_with_arch(&changed_files, &root, &discovered_tests)
    })
    .await
    .map_err(join_err)??;
    serde_json::to_value(plan).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_test_run(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("test.run")?;
    let mut req: TestRunRequest = serde_json::from_value(params)
        .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    req.workspace_root = state.workspace_root().to_string_lossy().into_owned();
    let run_id = req.run_id.clone();
    let st = Arc::clone(state);
    let cancel = Arc::new(AtomicBool::new(false));
    if let Ok(mut runs) = state.active_test_runs.lock() {
        runs.insert(run_id.clone(), Arc::clone(&cancel));
    }
    let res = run_tests_streaming(&req, cancel, move |ev| {
        if let Ok(val) = serde_json::to_value(&ev) {
            st.emit_event("test", &run_id, val);
        }
    })
    .await;
    if let Ok(mut runs) = state.active_test_runs.lock() {
        runs.remove(&req.run_id);
    }
    let summary = res?;
    serde_json::to_value(summary).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_test_run_suite(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("test.run_suite")?;
    let mut req: TestRunRequest = serde_json::from_value(params)
        .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    req.workspace_root = state.workspace_root().to_string_lossy().into_owned();
    let run_id = req.run_id.clone();
    let cancel = Arc::new(AtomicBool::new(false));
    if let Ok(mut runs) = state.active_test_runs.lock() {
        runs.insert(run_id.clone(), Arc::clone(&cancel));
    }

    let mut results: Vec<TestCaseResult> = Vec::new();
    let mut output_lines: Vec<String> = Vec::new();
    let mut coverage: Option<CoverageReport> = None;
    let st = Arc::clone(state);
    let run_id_for_emit = run_id.clone();

    let res = run_tests_streaming(&req, Arc::clone(&cancel), |event| {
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
                if let Some(slot) = results.iter_mut().find(|r| r.test_id == item.test_id) {
                    *slot = item;
                } else {
                    results.push(item);
                }
            }
            TestRunEvent::Output { line, .. } => {
                if output_lines.len() < MAX_REMOTE_TEST_OUTPUT_LINES {
                    output_lines.push(line.clone());
                }
            }
            TestRunEvent::CoverageReady { report, .. } => {
                coverage = Some(report.clone());
            }
            _ => {}
        }
        if let Ok(val) = serde_json::to_value(&event) {
            st.emit_event("test", &run_id_for_emit, val);
        }
    })
    .await;

    if let Ok(mut runs) = state.active_test_runs.lock() {
        runs.remove(&run_id);
    }
    let summary = res?;
    Ok(json!({
        "summary": summary,
        "results": results,
        "coverage": coverage,
        "outputLines": output_lines,
    }))
}

async fn handle_test_cancel_run(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    let run_id = required_str(&params, "runId")?;
    let cancelled = if let Ok(runs) = state.active_test_runs.lock() {
        if let Some(flag) = runs.get(&run_id) {
            flag.store(true, Ordering::Relaxed);
            true
        } else {
            false
        }
    } else {
        false
    };
    Ok(Value::Bool(cancelled))
}

async fn handle_test_run_structured(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    state.require_trusted("test.run_structured")?;
    let mut req = StructuredTestRunRequest::new(state.workspace_root());
    req.filter = params
        .get("filter")
        .and_then(Value::as_str)
        .map(String::from);
    req.file_path = params
        .get("filePath")
        .or_else(|| params.get("file_path"))
        .and_then(Value::as_str)
        .map(String::from);
    req.runner_id = params
        .get("runnerId")
        .or_else(|| params.get("runner_id"))
        .and_then(Value::as_str)
        .map(String::from);
    req.affected = params
        .get("affected")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    req.failed_only = params
        .get("failedOnly")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    req.workspace_trusted = state.is_trusted();
    let cancel = Arc::new(AtomicBool::new(false));
    let report = execute_structured_test_run(&req, cancel).await?;
    serde_json::to_value(report).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_test_load_coverage(state: &Arc<RemoteServerState>) -> DcResult<Value> {
    let root = state.workspace_root();
    let cov = tokio::task::spawn_blocking(move || discover_workspace_coverage(&root))
        .await
        .map_err(join_err)??;
    serde_json::to_value(cov).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_test_start_live_watch(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    state.require_trusted("test.start_live_watch")?;
    let debounce = params
        .get("debounceMs")
        .and_then(Value::as_u64)
        .unwrap_or(200);
    let root = state.workspace_root();
    let (watcher, mut rx) = tokio::task::spawn_blocking(move || {
        LiveTestWatcher::start_with_trust(root, debounce, true)
    })
    .await
    .map_err(join_err)??;
    if let Ok(mut guard) = state.live_test_watcher.lock() {
        if let Some(prev) = guard.take() {
            prev.stop();
        }
        *guard = Some(watcher);
    }
    let st = Arc::clone(state);
    tokio::spawn(async move {
        while let Some(plan) = rx.recv().await {
            if let Ok(val) = serde_json::to_value(&plan) {
                st.emit_event("test_watch", "live", val);
            }
        }
    });
    Ok(Value::Bool(true))
}

async fn handle_test_stop_live_watch(state: &Arc<RemoteServerState>) -> DcResult<Value> {
    if let Ok(mut guard) = state.live_test_watcher.lock()
        && let Some(prev) = guard.take()
    {
        prev.stop();
    }
    Ok(json!({ "ok": true }))
}

// ---------------------------------------------------------------------------
// Debugger (Real DAP Sessions on Remote Host)
// ---------------------------------------------------------------------------

fn ensure_debug_event_relay(state: &Arc<RemoteServerState>) {
    if state.debug_relay_started.swap(true, Ordering::AcqRel) {
        return;
    }
    let mut rx = state.debug_manager.subscribe();
    let st = Arc::clone(state);
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    let sid = ev.session_id().to_string();
                    if let Ok(val) = serde_json::to_value(&ev) {
                        st.emit_event("debug", &sid, val);
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });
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

async fn handle_debug_detect_adapters(state: &Arc<RemoteServerState>) -> DcResult<Value> {
    let root = state.workspace_root();
    let adapters_dir = state.config_dir.join("debug-adapters");
    let detected = tokio::task::spawn_blocking(move || {
        detect_debug_adapters_with_adapters_dir(&root, Some(&adapters_dir))
    })
    .await
    .map_err(join_err)?;
    serde_json::to_value(detected).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_debug_load_launch_configs(state: &Arc<RemoteServerState>) -> DcResult<Value> {
    let root = state.workspace_root();
    let configs = tokio::task::spawn_blocking(move || load_workspace_launch_configs(&root))
        .await
        .map_err(join_err)??;
    serde_json::to_value(configs).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_debug_save_launch_configs(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    state.require_trusted("debug.save_launch_configs")?;
    let config_file: LaunchConfigFile =
        serde_json::from_value(params.get("configFile").cloned().unwrap_or(Value::Null))
            .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    let root = state.workspace_root();
    let saved = tokio::task::spawn_blocking(move || {
        save_dev_commander_launch_config(&root, &config_file)
            .map(|p| p.to_string_lossy().into_owned())
    })
    .await
    .map_err(join_err)??;
    Ok(Value::String(saved))
}

async fn handle_debug_build_zero_config_launch(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    let mut request: ZeroConfigLaunchRequest =
        serde_json::from_value(params.get("request").cloned().unwrap_or(params))
            .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    let fallback_root = state.workspace_root().to_string_lossy().into_owned();
    match &mut request {
        ZeroConfigLaunchRequest::File { workspace_root, .. }
        | ZeroConfigLaunchRequest::NpmScript { workspace_root, .. }
        | ZeroConfigLaunchRequest::Test { workspace_root, .. }
        | ZeroConfigLaunchRequest::Cargo { workspace_root, .. } => {
            if workspace_root.trim().is_empty() {
                *workspace_root = fallback_root;
            }
        }
    }
    let cfg = tokio::task::spawn_blocking(move || build_zero_config_launch(&request))
        .await
        .map_err(join_err)??;
    serde_json::to_value(cfg).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn wait_for_initial_stop(client: &dc_debug::DapClient, timeout: Duration) {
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
            Ok(Err(broadcast::error::RecvError::Lagged(_))) => continue,
            Ok(Err(broadcast::error::RecvError::Closed)) => break,
            _ => {}
        }
    }
}

async fn handle_debug_start_session(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    state.require_trusted("debug.start_session")?;
    let config: LaunchConfiguration =
        serde_json::from_value(params.get("config").cloned().unwrap_or(Value::Null))
            .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    let breakpoints: Vec<BreakpointSpec> = params
        .get("breakpoints")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let active_file = params
        .get("activeFile")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    let exc_filters: Vec<String> = params
        .get("exceptionFilters")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();

    let adapter_kind = match config.try_adapter_kind() {
        Some(DebugAdapterKind::Mock) => {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Mock DAP adapter is disabled on remote dc-server; configure a real debug adapter or debugServer TCP address.",
            ));
        }
        Some(kind) => kind,
        None => {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Unsupported debug adapter type '{}'", config.r#type),
            ));
        }
    };

    let root = state.workspace_root();
    let ctx = VariableExpansionContext {
        workspace_folder: root.clone(),
        file: active_file,
        env: std::env::vars().collect(),
        fallback_process_env: true,
    };
    let expanded = expand_launch_configuration(&config, &ctx);
    let resolved_cwd = if let Some(raw) = expanded
        .cwd
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let st = Arc::clone(state);
        let raw_owned = raw.to_string();
        tokio::task::spawn_blocking(move || st.resolve_confined(&raw_owned))
            .await
            .map_err(join_err)??
    } else {
        root.clone()
    };

    let (effective_kind, launch_spec) = if let Some(addr) = parse_debug_server_addr(&expanded) {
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
        let root_for_detect = root.clone();
        let adapters_dir = state.config_dir.join("debug-adapters");
        let detected = tokio::task::spawn_blocking(move || {
            detect_debug_adapters_with_adapters_dir(&root_for_detect, Some(&adapters_dir))
        })
        .await
        .map_err(join_err)?;

        let matching = detected
            .iter()
            .find(|a| a.kind == adapter_kind && a.available)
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
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!(
                        "Debug adapter for '{}' is not installed on the remote host",
                        expanded.r#type
                    ),
                )
            })?;

        let spec = AdapterLaunchSpec::from_transport(
            matching.transport,
            matching.command,
            matching.args,
            Some(resolved_cwd),
            matching.env,
        );
        (matching.kind, spec)
    };

    ensure_debug_event_relay(state);
    let session_id = state.debug_manager.allocate_session_id();
    let mut snapshot = state
        .debug_manager
        .start_root_session_with_id(
            session_id.clone(),
            effective_kind,
            launch_spec,
            &expanded,
            &breakpoints,
            &exc_filters,
        )
        .await?;

    if let Ok(client) = state.debug_manager.get_client(&session_id).await {
        wait_for_initial_stop(&client, Duration::from_millis(500)).await;
        if let Ok(refreshed) = state
            .debug_manager
            .refresh_session_snapshot(&session_id)
            .await
        {
            snapshot = refreshed;
        }
    }
    serde_json::to_value(snapshot).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_debug_list_sessions(state: &Arc<RemoteServerState>) -> DcResult<Value> {
    let sessions = state.debug_manager.list_sessions().await;
    serde_json::to_value(sessions).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_debug_get_session_snapshot(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    let sid = required_str(&params, "sessionId")?;
    let thread_id = params.get("threadId").and_then(Value::as_u64);
    let snap = state
        .debug_manager
        .refresh_session_snapshot_for_thread(&sid, thread_id)
        .await?;
    serde_json::to_value(snap).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_debug_set_exception_breakpoints(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    state.require_trusted("debug.set_exception_breakpoints")?;
    let sid = required_str(&params, "sessionId")?;
    let filters: Vec<String> = params
        .get("filters")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    state
        .debug_manager
        .set_exception_breakpoints(&sid, &filters)
        .await?;
    Ok(json!({ "ok": true }))
}

async fn handle_debug_control_session(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    state.require_trusted("debug.control_session")?;
    let sid = required_str(&params, "sessionId")?;
    let action = required_str(&params, "action")?;
    let thread_id = params.get("threadId").and_then(Value::as_u64);
    match action.as_str() {
        "terminate" => {
            let snap = state.debug_manager.stop_session_tree(&sid, true).await?;
            return serde_json::to_value(snap)
                .map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()));
        }
        "disconnect" | "stop" => {
            let snap = state.debug_manager.stop_session_tree(&sid, false).await?;
            return serde_json::to_value(snap)
                .map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()));
        }
        _ => {}
    }
    let client = state.debug_manager.get_client(&sid).await?;
    let tid = thread_id
        .or_else(|| client.snapshot().active_thread_id)
        .unwrap_or(1);
    match action.as_str() {
        "continue" => {
            let _ = client.continue_execution(tid).await?;
        }
        "next" | "stepOver" => client.next(tid).await?,
        "stepIn" => client.step_in(tid).await?,
        "stepOut" => client.step_out(tid).await?,
        "pause" => client.pause(tid).await?,
        "restart" => client.restart(None).await?,
        other => {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Unsupported remote debug control action '{other}'"),
            ));
        }
    }
    let snap = state.debug_manager.refresh_session_snapshot(&sid).await?;
    serde_json::to_value(snap).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_debug_stop_session(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    let sid = required_str(&params, "sessionId")?;
    let terminate = params
        .get("terminate")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let snap = state
        .debug_manager
        .stop_session_tree(&sid, terminate)
        .await?;
    serde_json::to_value(snap).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_debug_sync_breakpoints(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    state.require_trusted("debug.sync_breakpoints")?;
    let sid = required_str(&params, "sessionId")?;
    let file_path = required_str(&params, "filePath")?;
    let breakpoints: Vec<BreakpointSpec> = params
        .get("breakpoints")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let verified = state
        .debug_manager
        .sync_breakpoints(&sid, &file_path, &breakpoints)
        .await?;
    serde_json::to_value(verified).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_debug_get_scopes(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    let sid = required_str(&params, "sessionId")?;
    let frame_id = params.get("frameId").and_then(Value::as_u64).unwrap_or(0);
    let client = state.debug_manager.get_client(&sid).await?;
    let scopes = client.scopes(frame_id).await?;
    serde_json::to_value(scopes).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_debug_get_variables(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    let sid = required_str(&params, "sessionId")?;
    let var_ref = params
        .get("variablesReference")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let client = state.debug_manager.get_client(&sid).await?;
    let vars = client.variables(var_ref).await?;
    serde_json::to_value(vars).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_debug_set_variable(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    state.require_trusted("debug.set_variable")?;
    let sid = required_str(&params, "sessionId")?;
    let var_ref = params
        .get("variablesReference")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let name = required_str(&params, "name")?;
    let value = params
        .get("value")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let client = state.debug_manager.get_client(&sid).await?;
    let updated = client.set_variable(var_ref, &name, &value).await?;
    serde_json::to_value(updated).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_debug_evaluate(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("debug.evaluate")?;
    let sid = required_str(&params, "sessionId")?;
    let expression = required_str(&params, "expression")?;
    let frame_id = params.get("frameId").and_then(Value::as_u64);
    let context: DebugEvaluateContext = params
        .get("context")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or(DebugEvaluateContext::Repl);
    let client = state.debug_manager.get_client(&sid).await?;
    let res = client.evaluate(&expression, frame_id, context).await?;
    serde_json::to_value(res).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_debug_loaded_sources(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    let sid = required_str(&params, "sessionId")?;
    let client = state.debug_manager.get_client(&sid).await?;
    let sources = client.loaded_sources().await?;
    serde_json::to_value(sources).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}
