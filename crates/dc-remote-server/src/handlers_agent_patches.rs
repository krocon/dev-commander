//! Remote RPC handlers for built-in AI Agent patch application & checkpoint restoration
//! (`agent.apply_change_set`, `agent.restore_checkpoint`, `agent.rollback_to_checkpoint`).
//!
//! Ensures accepted AI Agent edits ALWAYS land atomically on the remote workspace disk
//! (confined, Workspace-Trust-checked, with remote open buffer + LSP reload) and NEVER touch
//! the local client filesystem.

use crate::handlers_fs_editor::required_str;
use crate::state::RemoteServerState;
use dc_ai::{
    AgentApprovalPolicy, AgentCheckpoint, AgentRollbackResult, AgentSessionEngine,
    AgentSessionStore, AiChangeSet,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::Value;
use std::sync::Arc;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(
        DcErrorCode::Internal,
        format!("Remote agent patch worker task failed: {err}"),
    )
}

pub async fn dispatch_agent_patches(
    state: &Arc<RemoteServerState>,
    method: &str,
    params: Value,
) -> DcResult<Option<Value>> {
    match method {
        "agent.apply_change_set" => Ok(Some(handle_apply_change_set(state, params).await?)),
        "agent.restore_checkpoint" => Ok(Some(handle_restore_checkpoint(state, params).await?)),
        "agent.rollback_to_checkpoint" => {
            Ok(Some(handle_rollback_to_checkpoint(state, params).await?))
        }
        _ => Ok(None),
    }
}

fn ensure_engine<'a>(
    guard: &'a mut Option<AgentSessionEngine>,
    state: &RemoteServerState,
) -> DcResult<&'a mut AgentSessionEngine> {
    if guard.is_none() {
        let ws = state.workspace_root();
        let hist_dir = state.config_dir.join("local-history");
        *guard = Some(AgentSessionEngine::new(
            &ws,
            &hist_dir,
            true,
            AgentApprovalPolicy::Ask,
        )?);
    }
    guard
        .as_mut()
        .ok_or_else(|| DcError::new(DcErrorCode::Internal, "Remote agent engine unavailable"))
}

async fn handle_apply_change_set(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("agent.apply_change_set")?;
    let mut change_set: AiChangeSet =
        serde_json::from_value(params.get("changeSet").cloned().unwrap_or(Value::Null))
            .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    let checkpoint_label = params
        .get("checkpointLabel")
        .and_then(Value::as_str)
        .map(String::from);
    let session_id = params
        .get("sessionId")
        .and_then(Value::as_str)
        .map(String::from);
    let message_id = params
        .get("messageId")
        .and_then(Value::as_str)
        .map(String::from);
    let history_len = params
        .get("historyLen")
        .and_then(Value::as_u64)
        .map(|v| v as usize);
    let transcript_len = params
        .get("transcriptLen")
        .and_then(Value::as_u64)
        .map(|v| v as usize);

    let st = Arc::clone(state);
    let checkpoint = tokio::task::spawn_blocking(move || -> DcResult<AgentCheckpoint> {
        let mut guard = st.agent_engine.lock().map_err(|_| {
            DcError::new(DcErrorCode::Internal, "Remote agent engine lock poisoned")
        })?;
        let engine = ensure_engine(&mut guard, &st)?;
        let cp = engine.apply_change_set_with_metadata(
            &mut change_set,
            checkpoint_label.as_deref(),
            session_id,
            message_id,
            history_len,
            transcript_len,
        )?;
        let ws = st.workspace_root();
        for entry in &cp.files {
            let abs = ws.join(&entry.relative_path);
            st.reload_open_buffers_for_path(&abs);
        }
        Ok(cp)
    })
    .await
    .map_err(join_err)??;

    serde_json::to_value(checkpoint).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_restore_checkpoint(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    state.require_trusted("agent.restore_checkpoint")?;
    let checkpoint_id = required_str(&params, "checkpointId")?;
    let st = Arc::clone(state);
    let restored = tokio::task::spawn_blocking(move || -> DcResult<usize> {
        let mut guard = st.agent_engine.lock().map_err(|_| {
            DcError::new(DcErrorCode::Internal, "Remote agent engine lock poisoned")
        })?;
        let engine = ensure_engine(&mut guard, &st)?;
        let cp_files = engine
            .get_checkpoint(&checkpoint_id)
            .map(|cp| cp.files)
            .unwrap_or_default();
        let count = engine.restore_checkpoint(&checkpoint_id)?;
        let ws = st.workspace_root();
        for entry in &cp_files {
            let abs = ws.join(&entry.relative_path);
            st.reload_open_buffers_for_path(&abs);
        }
        Ok(count)
    })
    .await
    .map_err(join_err)??;

    serde_json::to_value(restored).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_rollback_to_checkpoint(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    state.require_trusted("agent.rollback_to_checkpoint")?;
    let checkpoint_id = required_str(&params, "checkpointId")?;
    let session_id = params
        .get("sessionId")
        .and_then(Value::as_str)
        .map(String::from);
    let st = Arc::clone(state);
    let result = tokio::task::spawn_blocking(move || -> DcResult<AgentRollbackResult> {
        let mut guard = st.agent_engine.lock().map_err(|_| {
            DcError::new(DcErrorCode::Internal, "Remote agent engine lock poisoned")
        })?;
        let engine = ensure_engine(&mut guard, &st)?;
        let cp_files = engine
            .get_checkpoint(&checkpoint_id)
            .map(|cp| cp.files)
            .unwrap_or_default();
        let sessions_dir = st.config_dir.join("agent-sessions");
        let store = AgentSessionStore::new(&sessions_dir);
        let res = store.rollback_to_checkpoint(engine, session_id.as_deref(), &checkpoint_id)?;
        let ws = st.workspace_root();
        for entry in &cp_files {
            let abs = ws.join(&entry.relative_path);
            st.reload_open_buffers_for_path(&abs);
        }
        Ok(res)
    })
    .await
    .map_err(join_err)??;

    serde_json::to_value(result).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}
