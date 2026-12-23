use super::join_err;
use super::registry::{MAX_OUTPUT_LINES, TestRunExecutionDto};
use crate::commands::BackendState;
use crate::trust::require_trusted_workspace;
use dc_core::DcResult;
use dc_test::{
    CoverageReport, LiveTestWatcher, LiveTestingPlan, TestCaseResult, TestRunEvent, TestRunRequest,
    discover_workspace_coverage, run_tests_streaming,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::State;
use tauri::ipc::Channel;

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
