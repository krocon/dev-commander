use crate::commands::{BackendState, PREVIEW_PORT_MAX, PREVIEW_PORT_MIN};
use crate::trust::{require_trusted_workspace, require_trusted_workspace_or_active};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_devtools::{
    CdpClient, CdpEvalResult, CdpStreamMessage, CdpTargetInfo, DevToolsSnapshot,
    StaticPreviewServer, StaticServerConfig, discover_cdp_targets,
};
use dc_profile::{
    CpuProfileReport, DiffFlameNode, HeapSnapshotDeltaRow, HeapSnapshotReport,
    IdeSelfProfileReport, NativeProfilerTool, capture_v8_cpu_profile, capture_v8_heap_snapshot,
    compare_cpu_profiles_with_mode, compare_heap_snapshots, detect_native_profilers,
    load_cpu_profile_file, load_heap_snapshot_file,
};
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
use tauri::ipc::Channel;
use tokio::sync::Mutex as AsyncMutex;

/// Metadata for a running loopback static live-reload preview server.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewServerHandleInfo {
    pub id: String,
    pub url: String,
    pub port: u16,
    pub root_dir: String,
    pub live_reload: bool,
}

struct RunningPreviewServer {
    info: PreviewServerHandleInfo,
    server: StaticPreviewServer,
}

/// Runtime registry owning live loopback preview servers and active CDP WebSocket sessions.
#[derive(Default)]
pub struct DevToolsRuntimeRegistry {
    servers: AsyncMutex<HashMap<String, RunningPreviewServer>>,
    cdp_client: AsyncMutex<Option<Arc<CdpClient>>>,
    next_server_id: AtomicU64,
}

impl DevToolsRuntimeRegistry {
    fn next_id(&self) -> String {
        let seq = self.next_server_id.fetch_add(1, Ordering::Relaxed) + 1;
        format!("preview-{seq}")
    }
}

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("task join error: {err}"))
}

fn record_ipc(state: &BackendState, cmd: &str, started: Instant) {
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    if let Ok(mut guard) = state.self_profiler.lock() {
        guard.record_ipc_latency(cmd, ms);
    }
}

// ---------------------------------------------------------------------------
// Live-Reload Static Preview Server (Prompt 057)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn devtools_start_preview_server(
    root_dir: String,
    port: Option<u16>,
    inject_live_reload: Option<bool>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<PreviewServerHandleInfo> {
    let started = Instant::now();
    let root_path = PathBuf::from(&root_dir);
    require_trusted_workspace(&root_path)?;

    let mut cfg = StaticServerConfig::new(root_path);
    cfg.inject_live_reload = inject_live_reload.unwrap_or(true);

    let server = match port.filter(|&p| p > 0) {
        Some(explicit) => {
            if !(PREVIEW_PORT_MIN..=PREVIEW_PORT_MAX).contains(&explicit) {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    format!(
                        "Preview server port {explicit} is outside the managed loopback pool ({PREVIEW_PORT_MIN}..={PREVIEW_PORT_MAX})"
                    ),
                ));
            }
            cfg.port = explicit;
            StaticPreviewServer::start(cfg.clone()).await?
        }
        None => {
            let mut bound: Option<StaticPreviewServer> = None;
            for candidate in PREVIEW_PORT_MIN..=PREVIEW_PORT_MAX {
                cfg.port = candidate;
                if let Ok(srv) = StaticPreviewServer::start(cfg.clone()).await {
                    bound = Some(srv);
                    break;
                }
            }
            match bound {
                Some(srv) => srv,
                None => {
                    return Err(DcError::new(
                        DcErrorCode::IoError,
                        format!(
                            "All managed loopback preview ports ({PREVIEW_PORT_MIN}..={PREVIEW_PORT_MAX}) are currently in use"
                        ),
                    ));
                }
            }
        }
    };
    let id = state.devtools_registry.next_id();
    let bound_port = server.addr().port();
    state.register_preview_port(bound_port);
    let info = PreviewServerHandleInfo {
        id: id.clone(),
        url: server.url(),
        port: bound_port,
        root_dir: server.root_dir().to_string_lossy().into_owned(),
        live_reload: cfg.inject_live_reload,
    };

    let mut guard = state.devtools_registry.servers.lock().await;
    guard.insert(
        id,
        RunningPreviewServer {
            info: info.clone(),
            server,
        },
    );
    drop(guard);

    record_ipc(&state, "devtools_start_preview_server", started);
    Ok(info)
}

#[tauri::command]
pub async fn devtools_stop_preview_server(
    server_id: String,
    state: tauri::State<'_, BackendState>,
) -> DcResult<bool> {
    let started = Instant::now();
    let removed = {
        let mut guard = state.devtools_registry.servers.lock().await;
        guard.remove(&server_id)
    };
    let stopped = if let Some(entry) = removed {
        state.unregister_preview_port(entry.info.port);
        entry.server.shutdown().await;
        true
    } else {
        false
    };
    record_ipc(&state, "devtools_stop_preview_server", started);
    Ok(stopped)
}

#[tauri::command]
pub async fn devtools_list_preview_servers(
    state: tauri::State<'_, BackendState>,
) -> DcResult<Vec<PreviewServerHandleInfo>> {
    let guard = state.devtools_registry.servers.lock().await;
    Ok(guard.values().map(|entry| entry.info.clone()).collect())
}

// ---------------------------------------------------------------------------
// Live Chrome DevTools Protocol (CDP) WebSocket Client (Prompt 057)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn devtools_discover_cdp_targets(
    port: u16,
    state: tauri::State<'_, BackendState>,
) -> DcResult<Vec<CdpTargetInfo>> {
    require_trusted_workspace_or_active(None, &state)?;
    let started = Instant::now();
    let targets = discover_cdp_targets(port).await?;
    record_ipc(&state, "devtools_discover_cdp_targets", started);
    Ok(targets)
}

#[tauri::command]
pub async fn devtools_cdp_connect(
    ws_url: String,
    workspace_root: Option<String>,
    on_event: Channel<CdpStreamMessage>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<DevToolsSnapshot> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let started = Instant::now();
    let client = CdpClient::connect(&ws_url, move |msg| {
        let _ = on_event.send(msg);
    })
    .await?;
    client.enable_domains().await?;
    let _ = client.get_document(3).await;
    let snapshot = client.snapshot();

    let mut guard = state.devtools_registry.cdp_client.lock().await;
    *guard = Some(Arc::new(client));
    drop(guard);

    record_ipc(&state, "devtools_cdp_connect", started);
    Ok(snapshot)
}

#[tauri::command]
pub async fn devtools_cdp_disconnect(state: tauri::State<'_, BackendState>) -> DcResult<bool> {
    let mut guard = state.devtools_registry.cdp_client.lock().await;
    let existed = guard.take().is_some();
    Ok(existed)
}

#[tauri::command]
pub async fn devtools_cdp_evaluate(
    expression: String,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<CdpEvalResult> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let started = Instant::now();
    let client = {
        let guard = state.devtools_registry.cdp_client.lock().await;
        guard.clone()
    }
    .ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "No active CDP DevTools session connected",
        )
    })?;
    let res = client.evaluate(&expression).await?;
    record_ipc(&state, "devtools_cdp_evaluate", started);
    Ok(res)
}

#[tauri::command]
pub async fn devtools_cdp_get_dom(
    depth: Option<i64>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<DevToolsSnapshot> {
    let client = {
        let guard = state.devtools_registry.cdp_client.lock().await;
        guard.clone()
    }
    .ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "No active CDP DevTools session connected",
        )
    })?;
    client.get_document(depth.unwrap_or(4)).await
}

#[tauri::command]
pub async fn devtools_cdp_inspect_node(
    node_id: u64,
    state: tauri::State<'_, BackendState>,
) -> DcResult<DevToolsSnapshot> {
    let client = {
        let guard = state.devtools_registry.cdp_client.lock().await;
        guard.clone()
    }
    .ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "No active CDP DevTools session connected",
        )
    })?;
    client.inspect_node(node_id).await
}

#[tauri::command]
pub async fn devtools_cdp_reload(
    ignore_cache: Option<bool>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<()> {
    let client = {
        let guard = state.devtools_registry.cdp_client.lock().await;
        guard.clone()
    }
    .ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "No active CDP DevTools session connected",
        )
    })?;
    client.reload(ignore_cache.unwrap_or(false)).await
}

#[tauri::command]
pub async fn devtools_cdp_snapshot(
    state: tauri::State<'_, BackendState>,
) -> DcResult<DevToolsSnapshot> {
    let guard = state.devtools_registry.cdp_client.lock().await;
    Ok(guard.as_ref().map(|c| c.snapshot()).unwrap_or_default())
}

// ---------------------------------------------------------------------------
// Live Performance Profiler & Bounded IDE Self-Profiler (Prompt 057)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn profile_load_cpu_file(
    file_path: String,
    state: tauri::State<'_, BackendState>,
) -> DcResult<CpuProfileReport> {
    let started = Instant::now();
    let path = PathBuf::from(file_path);
    let report = tokio::task::spawn_blocking(move || load_cpu_profile_file(&path))
        .await
        .map_err(join_err)??;
    record_ipc(&state, "profile_load_cpu_file", started);
    Ok(report)
}

#[tauri::command]
pub async fn profile_compare_cpu_files(
    before_path: String,
    after_path: String,
    normalized: Option<bool>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<Vec<DiffFlameNode>> {
    let started = Instant::now();
    let before = PathBuf::from(before_path);
    let after = PathBuf::from(after_path);
    let norm = normalized.unwrap_or(true);
    let diffs = tokio::task::spawn_blocking(move || {
        let b = load_cpu_profile_file(&before)?;
        let a = load_cpu_profile_file(&after)?;
        Ok::<Vec<DiffFlameNode>, DcError>(compare_cpu_profiles_with_mode(&b, &a, norm))
    })
    .await
    .map_err(join_err)??;
    record_ipc(&state, "profile_compare_cpu_files", started);
    Ok(diffs)
}

#[tauri::command]
pub async fn profile_load_heap_file(
    file_path: String,
    state: tauri::State<'_, BackendState>,
) -> DcResult<HeapSnapshotReport> {
    let started = Instant::now();
    let path = PathBuf::from(file_path);
    let report = tokio::task::spawn_blocking(move || load_heap_snapshot_file(&path))
        .await
        .map_err(join_err)??;
    record_ipc(&state, "profile_load_heap_file", started);
    Ok(report)
}

#[tauri::command]
pub async fn profile_compare_heap_files(
    before_path: String,
    after_path: String,
    state: tauri::State<'_, BackendState>,
) -> DcResult<Vec<HeapSnapshotDeltaRow>> {
    let started = Instant::now();
    let before = PathBuf::from(before_path);
    let after = PathBuf::from(after_path);
    let delta = tokio::task::spawn_blocking(move || {
        let b = load_heap_snapshot_file(&before)?;
        let a = load_heap_snapshot_file(&after)?;
        Ok::<Vec<HeapSnapshotDeltaRow>, DcError>(compare_heap_snapshots(&b, &a))
    })
    .await
    .map_err(join_err)??;
    record_ipc(&state, "profile_compare_heap_files", started);
    Ok(delta)
}

#[tauri::command]
pub async fn profile_capture_v8_cpu(
    ws_url: String,
    duration_ms: Option<u64>,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<CpuProfileReport> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let started = Instant::now();
    let report = capture_v8_cpu_profile(&ws_url, duration_ms.unwrap_or(3_000)).await?;
    record_ipc(&state, "profile_capture_v8_cpu", started);
    Ok(report)
}

#[tauri::command]
pub async fn profile_capture_v8_heap(
    ws_url: String,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<HeapSnapshotReport> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let started = Instant::now();
    let report = capture_v8_heap_snapshot(&ws_url).await?;
    record_ipc(&state, "profile_capture_v8_heap", started);
    Ok(report)
}

#[tauri::command]
pub async fn profile_detect_native_profilers() -> DcResult<Vec<NativeProfilerTool>> {
    tokio::task::spawn_blocking(|| Ok(detect_native_profilers()))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn profile_record_editor_frame(
    frame_ms: f64,
    state: tauri::State<'_, BackendState>,
) -> DcResult<()> {
    if let Ok(mut guard) = state.self_profiler.lock() {
        guard.record_editor_frame(frame_ms);
    }
    Ok(())
}

#[tauri::command]
pub async fn profile_record_ipc_metric(
    command: String,
    duration_ms: f64,
    state: tauri::State<'_, BackendState>,
) -> DcResult<()> {
    if let Ok(mut guard) = state.self_profiler.lock() {
        guard.record_ipc_latency(command, duration_ms);
    }
    Ok(())
}

#[tauri::command]
pub async fn profile_reset_ide_self(
    state: tauri::State<'_, BackendState>,
) -> DcResult<IdeSelfProfileReport> {
    if let Ok(mut guard) = state.self_profiler.lock() {
        guard.reset();
        return Ok(guard.report());
    }
    Ok(IdeSelfProfileReport {
        total_cold_start_ms: 0.0,
        startup_phases: Vec::new(),
        ipc_latencies: Vec::new(),
        overall_ipc_p50_ms: 0.0,
        overall_ipc_p95_ms: 0.0,
        overall_ipc_p99_ms: 0.0,
        editor_frame_budget: dc_profile::EditorFrameBudgetSummary {
            sample_count: 0,
            budget_ms: dc_profile::DEFAULT_EDITOR_FRAME_BUDGET_MS,
            avg_frame_ms: 0.0,
            p95_frame_ms: 0.0,
            p99_frame_ms: 0.0,
            max_frame_ms: 0.0,
            dropped_frames: 0,
            within_budget_pct: 100.0,
        },
    })
}
