use super::join_err;
use super::registry::DebugConsoleEntryDto;
use crate::commands::BackendState;
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_debug::{
    BreakpointSpec, DapClient, DataBreakpoint, DataBreakpointInfoResponse, DebugEvaluateContext,
    DebugEvent, DebugScope, DebugSessionSnapshot, DebugVariable, DisassemblyInstruction,
    FunctionBreakpoint, GotoTarget, HexMemorySnapshot, InlineDebugValue, LoadedSourceInfo,
    StepInTarget, WatchEvaluationResult, extract_inline_values,
};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tauri::State;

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

async fn get_debug_client(state: &BackendState, session_id: &str) -> DcResult<Arc<DapClient>> {
    state.debug_registry.manager.get_client(session_id).await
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
