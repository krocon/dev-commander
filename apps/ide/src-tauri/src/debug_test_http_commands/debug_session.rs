use super::debug_adapters::{
    debug_adapters_dir, resolve_launch_adapter_kind, resolve_launch_debug_adapter_with_env,
};
use super::join_err;
use super::registry::{DebugConsoleEntryDto, MAX_CONSOLE_ENTRIES};
use crate::commands::BackendState;
use crate::trust::{require_trusted_workspace, require_trusted_workspace_or_active};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_debug::{
    AdapterLaunchSpec, BreakpointSpec, DapClient, DebugAdapterKind, DebugEvent,
    DebugSessionSnapshot, DebugSessionState, LaunchConfiguration, LaunchRequestKind,
    OutputCategory, VariableExpansionContext, ZeroConfigLaunchRequest, build_zero_config_launch,
    expand_launch_configuration, resolve_cargo_launch_executable,
};
use dc_http::current_iso8601_utc;
use std::collections::{HashSet, VecDeque};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::State;
use tauri::ipc::Channel;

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
