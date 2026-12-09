//! Remote RPC handlers for `git.*`, `shell.*`, `lsp.*`, `test.*`, `debug.*`, and `ports.*`.

use crate::handlers_fs_editor::required_str;
use crate::state::RemoteServerState;
use dc_core::{DcError, DcErrorCode, DcResult, detect_listening_ports};
use dc_debug::{detect_debug_adapters_with_adapters_dir, load_workspace_launch_configs};
use dc_git::{CommitFilter, GitRepo};
use dc_lsp::{
    CustomLspServerSpec, LocationQueryKind, LspCompletionContext, LspPosition, LspServerKind,
    detect_language_servers_for_trust, file_uri_to_path, path_to_file_uri,
};
use dc_shell::{ShellSignal, SpawnShellRequest, detect_profiles};
use dc_test::{
    DiscoveryOptions, StructuredTestRunRequest, TestRunRequest,
    discover_workspace_tests_with_options, execute_structured_test_run, run_tests_streaming,
};
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::sync::broadcast;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(
        DcErrorCode::Internal,
        format!("Remote worker task failed: {err}"),
    )
}

pub async fn dispatch_dev_tools(
    state: &Arc<RemoteServerState>,
    method: &str,
    params: Value,
) -> DcResult<Option<Value>> {
    match method {
        // Git
        "git.status" => Ok(Some(handle_git_status(state).await?)),
        "git.log_graph" => Ok(Some(handle_git_log_graph(state, params).await?)),
        "git.branches" => Ok(Some(handle_git_branches(state).await?)),
        "git.stage" => Ok(Some(handle_git_stage(state, params, true).await?)),
        "git.unstage" => Ok(Some(handle_git_stage(state, params, false).await?)),
        "git.commit" => Ok(Some(handle_git_commit(state, params).await?)),
        "git.diff_file" => Ok(Some(handle_git_diff_file(state, params).await?)),
        "git.gutter_hunks" => Ok(Some(handle_git_gutter_hunks(state, params).await?)),
        "git.blame" => Ok(Some(handle_git_blame(state, params).await?)),
        "git.push" => Ok(Some(handle_git_push(state, params).await?)),
        "git.pull" => Ok(Some(handle_git_pull(state, params).await?)),
        "git.fetch" => Ok(Some(handle_git_fetch(state, params).await?)),
        // Shell PTY
        "shell.detect_profiles" => Ok(Some(handle_shell_detect_profiles().await?)),
        "shell.spawn" => Ok(Some(handle_shell_spawn(state, params).await?)),
        "shell.write" => Ok(Some(handle_shell_write(state, params).await?)),
        "shell.resize" => Ok(Some(handle_shell_resize(state, params).await?)),
        "shell.signal" => Ok(Some(handle_shell_signal(state, params).await?)),
        "shell.close" => Ok(Some(handle_shell_close(state, params).await?)),
        // LSP
        "lsp.list_statuses" => Ok(Some(handle_lsp_list_statuses(state).await?)),
        "lsp.start_server" => Ok(Some(handle_lsp_start_server(state, params).await?)),
        "lsp.start_custom_server" => Ok(Some(handle_lsp_start_custom_server(state, params).await?)),
        "lsp.stop_server" => Ok(Some(handle_lsp_stop_server(state, params).await?)),
        "lsp.diagnostics" => Ok(Some(handle_lsp_diagnostics(state, params).await?)),
        "lsp.hover" => Ok(Some(handle_lsp_hover(state, params).await?)),
        "lsp.completion" => Ok(Some(handle_lsp_completion(state, params).await?)),
        "lsp.definition" => Ok(Some(
            handle_lsp_locations(state, params, LocationQueryKind::Definition).await?,
        )),
        "lsp.references" => {
            let include_decl = params
                .get("includeDeclaration")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            Ok(Some(
                handle_lsp_locations(
                    state,
                    params,
                    LocationQueryKind::References {
                        include_declaration: include_decl,
                    },
                )
                .await?,
            ))
        }
        "lsp.document_symbols" => Ok(Some(handle_lsp_document_symbols(state, params).await?)),
        "lsp.format" => Ok(Some(handle_lsp_format(state, params).await?)),
        // Test Runner
        "test.discover" => Ok(Some(handle_test_discover(state).await?)),
        "test.run" => Ok(Some(handle_test_run(state, params).await?)),
        "test.run_structured" => Ok(Some(handle_test_run_structured(state, params).await?)),
        // Debug Adapter Discovery
        "debug.detect_adapters" => Ok(Some(handle_debug_detect_adapters(state).await?)),
        "debug.load_launch_configs" => Ok(Some(handle_debug_load_launch_configs(state).await?)),
        // Listening Ports
        "ports.detect_listening" => Ok(Some(handle_ports_detect_listening().await?)),
        _ => Ok(None),
    }
}

// ---------------------------------------------------------------------------
// Git
// ---------------------------------------------------------------------------

async fn handle_git_status(state: &Arc<RemoteServerState>) -> DcResult<Value> {
    state.require_trusted("git.status")?;
    let root = state.workspace_root();
    let summary = tokio::task::spawn_blocking(move || GitRepo::new(root).status())
        .await
        .map_err(join_err)??;
    serde_json::to_value(summary).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_git_log_graph(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("git.log_graph")?;
    let filter: CommitFilter = params
        .get("filter")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let root = state.workspace_root();
    let rows = tokio::task::spawn_blocking(move || GitRepo::new(root).log_commits(&filter))
        .await
        .map_err(join_err)??;
    serde_json::to_value(rows).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_git_branches(state: &Arc<RemoteServerState>) -> DcResult<Value> {
    state.require_trusted("git.branches")?;
    let root = state.workspace_root();
    let branches = tokio::task::spawn_blocking(move || GitRepo::new(root).list_branches_and_tags())
        .await
        .map_err(join_err)??;
    serde_json::to_value(branches).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_git_stage(
    state: &Arc<RemoteServerState>,
    params: Value,
    stage: bool,
) -> DcResult<Value> {
    state.require_trusted(if stage { "git.stage" } else { "git.unstage" })?;
    let paths: Vec<String> = params
        .get("paths")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let root = state.workspace_root();
    tokio::task::spawn_blocking(move || -> DcResult<()> {
        let repo = GitRepo::new(root);
        for p in &paths {
            if stage {
                repo.stage_file(p)?;
            } else {
                repo.unstage_file(p)?;
            }
        }
        Ok(())
    })
    .await
    .map_err(join_err)??;
    Ok(json!({ "ok": true }))
}

async fn handle_git_commit(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("git.commit")?;
    let message = required_str(&params, "message")?;
    let amend = params
        .get("amend")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let sign = params.get("sign").and_then(Value::as_bool).unwrap_or(false);
    let root = state.workspace_root();
    let hash = tokio::task::spawn_blocking(move || {
        GitRepo::new(root).commit_with_options(&message, amend, sign)
    })
    .await
    .map_err(join_err)??;
    Ok(Value::String(hash))
}

async fn handle_git_diff_file(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("git.diff_file")?;
    let rel_path = required_str(&params, "filePath")?;
    let staged = params
        .get("staged")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let root = state.workspace_root();
    let diff = tokio::task::spawn_blocking(move || {
        GitRepo::new(root).diff_file_unified(&rel_path, staged)
    })
    .await
    .map_err(join_err)??;
    Ok(Value::String(diff))
}

async fn handle_git_gutter_hunks(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("git.gutter_hunks")?;
    let rel_path = required_str(&params, "filePath")?;
    let root = state.workspace_root();
    let hunks =
        tokio::task::spawn_blocking(move || GitRepo::new(root).gutter_diff_hunks(&rel_path))
            .await
            .map_err(join_err)??;
    serde_json::to_value(hunks).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_git_blame(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("git.blame")?;
    let rel_path = required_str(&params, "filePath")?;
    let root = state.workspace_root();
    let lines = tokio::task::spawn_blocking(move || GitRepo::new(root).blame_file(&rel_path, None))
        .await
        .map_err(join_err)??;
    serde_json::to_value(lines).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_git_push(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("git.push")?;
    let remote = params
        .get("remote")
        .and_then(Value::as_str)
        .map(String::from);
    let branch = params
        .get("branch")
        .and_then(Value::as_str)
        .map(String::from);
    let set_upstream = params
        .get("setUpstream")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let force_with_lease = params
        .get("forceWithLease")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let root = state.workspace_root();
    let out = tokio::task::spawn_blocking(move || {
        GitRepo::new(root).push(
            remote.as_deref(),
            branch.as_deref(),
            set_upstream,
            force_with_lease,
        )
    })
    .await
    .map_err(join_err)??;
    Ok(Value::String(out))
}

async fn handle_git_pull(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("git.pull")?;
    let remote = params
        .get("remote")
        .and_then(Value::as_str)
        .map(String::from);
    let branch = params
        .get("branch")
        .and_then(Value::as_str)
        .map(String::from);
    let rebase = params
        .get("rebase")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let root = state.workspace_root();
    let out = tokio::task::spawn_blocking(move || {
        GitRepo::new(root).pull(remote.as_deref(), branch.as_deref(), rebase)
    })
    .await
    .map_err(join_err)??;
    Ok(Value::String(out))
}

async fn handle_git_fetch(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("git.fetch")?;
    let remote = params
        .get("remote")
        .and_then(Value::as_str)
        .map(String::from);
    let prune = params.get("prune").and_then(Value::as_bool).unwrap_or(true);
    let root = state.workspace_root();
    let out =
        tokio::task::spawn_blocking(move || GitRepo::new(root).fetch(remote.as_deref(), prune))
            .await
            .map_err(join_err)??;
    Ok(Value::String(out))
}

// ---------------------------------------------------------------------------
// Shell PTY
// ---------------------------------------------------------------------------

async fn handle_shell_detect_profiles() -> DcResult<Value> {
    let profiles = tokio::task::spawn_blocking(detect_profiles)
        .await
        .map_err(join_err)?;
    serde_json::to_value(profiles).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_shell_spawn(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("shell.spawn")?;
    let mut req: SpawnShellRequest = serde_json::from_value(params)
        .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    if req.cwd.as_deref().map(str::trim).unwrap_or("").is_empty() {
        req.cwd = Some(state.workspace_root().to_string_lossy().into_owned());
    }
    let st = Arc::clone(state);
    let info = tokio::task::spawn_blocking(move || {
        let emit_state = Arc::clone(&st);
        st.pty.spawn_session(req, move |chunk| {
            let sid = chunk.session_id.clone();
            if let Ok(val) = serde_json::to_value(&chunk) {
                emit_state.emit_event("shell", &sid, val);
            }
        })
    })
    .await
    .map_err(join_err)??;
    serde_json::to_value(info).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_shell_write(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("shell.write")?;
    let session_id = required_str(&params, "sessionId")?;
    let data = params
        .get("data")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let pty = Arc::clone(&state.pty);
    tokio::task::spawn_blocking(move || pty.write_input(&session_id, data.as_bytes()))
        .await
        .map_err(join_err)??;
    Ok(json!({ "ok": true }))
}

async fn handle_shell_resize(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    let session_id = required_str(&params, "sessionId")?;
    let cols = params.get("cols").and_then(Value::as_u64).unwrap_or(80) as u16;
    let rows = params.get("rows").and_then(Value::as_u64).unwrap_or(24) as u16;
    let pty = Arc::clone(&state.pty);
    tokio::task::spawn_blocking(move || pty.resize(&session_id, cols, rows))
        .await
        .map_err(join_err)??;
    Ok(json!({ "ok": true }))
}

async fn handle_shell_signal(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("shell.signal")?;
    let session_id = required_str(&params, "sessionId")?;
    let signal: ShellSignal =
        serde_json::from_value(params.get("signal").cloned().unwrap_or(Value::Null))
            .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    let pty = Arc::clone(&state.pty);
    tokio::task::spawn_blocking(move || pty.send_signal(&session_id, signal))
        .await
        .map_err(join_err)??;
    Ok(json!({ "ok": true }))
}

async fn handle_shell_close(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    let session_id = required_str(&params, "sessionId")?;
    let pty = Arc::clone(&state.pty);
    let code = tokio::task::spawn_blocking(move || pty.close_session(&session_id))
        .await
        .map_err(join_err)??;
    Ok(json!({ "exitCode": code }))
}

// ---------------------------------------------------------------------------
// LSP
// ---------------------------------------------------------------------------

async fn handle_lsp_list_statuses(state: &Arc<RemoteServerState>) -> DcResult<Value> {
    let st = Arc::clone(state);
    let statuses = tokio::task::spawn_blocking(move || {
        let running = st.lsp.statuses();
        let root = st.workspace_root();
        let detected = detect_language_servers_for_trust(&root, st.is_trusted());
        json!({ "running": running, "detected": detected })
    })
    .await
    .map_err(join_err)?;
    Ok(statuses)
}

fn ensure_lsp_event_relay(state: &Arc<RemoteServerState>) {
    if state
        .lsp_relay_started
        .swap(true, std::sync::atomic::Ordering::AcqRel)
    {
        return;
    }
    let mut rx = state.lsp.subscribe();
    let st = Arc::clone(state);
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    if let Ok(val) = serde_json::to_value(&ev) {
                        st.emit_event("lsp", "orchestrator", val);
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });
}

async fn handle_lsp_start_server(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("lsp.start_server")?;
    let kind: LspServerKind =
        serde_json::from_value(params.get("kind").cloned().unwrap_or(Value::Null))
            .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    let root = state.workspace_root();
    let status = state.lsp.start_server_with_trust(&root, kind, true).await?;
    ensure_lsp_event_relay(state);
    serde_json::to_value(status).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_lsp_start_custom_server(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    state.require_trusted("lsp.start_custom_server")?;
    let spec: CustomLspServerSpec = serde_json::from_value(params)
        .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    let root = state.workspace_root();
    let status = state
        .lsp
        .start_custom_server_with_trust(&spec, &root, true)
        .await?;
    ensure_lsp_event_relay(state);
    serde_json::to_value(status).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_lsp_stop_server(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    let kind: LspServerKind =
        serde_json::from_value(params.get("kind").cloned().unwrap_or(Value::Null))
            .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    state.lsp.stop_server(kind).await?;
    Ok(json!({ "ok": true }))
}

async fn resolve_confined_uri(
    state: &Arc<RemoteServerState>,
    raw_uri_or_path: String,
    is_uri: bool,
) -> DcResult<String> {
    let st = Arc::clone(state);
    tokio::task::spawn_blocking(move || -> DcResult<String> {
        let raw_path = if is_uri {
            let decoded = file_uri_to_path(&raw_uri_or_path).ok_or_else(|| {
                DcError::new(
                    DcErrorCode::PermissionDenied,
                    format!("Unsupported or invalid LSP document URI: {raw_uri_or_path}"),
                )
            })?;
            decoded.to_string_lossy().into_owned()
        } else {
            raw_uri_or_path
        };
        let confined = st.resolve_confined(&raw_path)?;
        Ok(path_to_file_uri(&confined))
    })
    .await
    .map_err(join_err)?
}

async fn handle_lsp_diagnostics(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    let uri = if let Some(raw_uri) = params
        .get("uri")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(resolve_confined_uri(state, raw_uri.to_string(), true).await?)
    } else if let Some(raw_path) = params
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(resolve_confined_uri(state, raw_path.to_string(), false).await?)
    } else {
        None
    };
    let diags = match uri {
        Some(ref u) => state.lsp.diagnostics_for_uri(u),
        None => state.lsp.all_diagnostics(),
    };
    serde_json::to_value(diags).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn resolve_uri_from_params(
    state: &Arc<RemoteServerState>,
    params: &Value,
) -> DcResult<String> {
    if let Some(uri) = params
        .get("uri")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return resolve_confined_uri(state, uri.to_string(), true).await;
    }
    let path = required_str(params, "path")?;
    resolve_confined_uri(state, path, false).await
}

async fn handle_lsp_hover(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    let uri = resolve_uri_from_params(state, &params).await?;
    let pos: LspPosition =
        serde_json::from_value(params.get("position").cloned().unwrap_or(Value::Null))
            .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    state.lsp.ensure_document_synced(&uri, None);
    let hover = state.lsp.merged_hover(&uri, None, pos).await?;
    serde_json::to_value(hover).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_lsp_completion(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    let uri = resolve_uri_from_params(state, &params).await?;
    let pos: LspPosition =
        serde_json::from_value(params.get("position").cloned().unwrap_or(Value::Null))
            .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    let ctx: Option<LspCompletionContext> = params
        .get("context")
        .and_then(|v| serde_json::from_value(v.clone()).ok());
    state.lsp.ensure_document_synced(&uri, None);
    let list = state.lsp.merged_completion(&uri, None, pos, ctx).await?;
    serde_json::to_value(list).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_lsp_locations(
    state: &Arc<RemoteServerState>,
    params: Value,
    kind: LocationQueryKind,
) -> DcResult<Value> {
    let uri = resolve_uri_from_params(state, &params).await?;
    let pos: LspPosition =
        serde_json::from_value(params.get("position").cloned().unwrap_or(Value::Null))
            .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    state.lsp.ensure_document_synced(&uri, None);
    let locs = state.lsp.merged_locations(&uri, None, kind, pos).await?;
    serde_json::to_value(locs).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_lsp_document_symbols(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    let uri = resolve_uri_from_params(state, &params).await?;
    state.lsp.ensure_document_synced(&uri, None);
    let syms = state.lsp.document_symbols(&uri, None).await?;
    serde_json::to_value(syms).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_lsp_format(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    let uri = resolve_uri_from_params(state, &params).await?;
    let tab_size = params.get("tabSize").and_then(Value::as_u64).unwrap_or(2) as u32;
    let insert_spaces = params
        .get("insertSpaces")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let language_id = params
        .get("languageId")
        .and_then(Value::as_str)
        .unwrap_or("plaintext");
    state.lsp.ensure_document_synced(&uri, Some(language_id));
    let edits = state
        .lsp
        .formatted_edits(&uri, language_id, tab_size, insert_spaces)
        .await?;
    serde_json::to_value(edits).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

// ---------------------------------------------------------------------------
// Test Runner, Debug Discovery, and Listening Ports
// ---------------------------------------------------------------------------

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

async fn handle_test_run(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("test.run")?;
    let mut req: TestRunRequest = serde_json::from_value(params)
        .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    req.workspace_root = state.workspace_root().to_string_lossy().into_owned();
    let run_id = req.run_id.clone();
    let st = Arc::clone(state);
    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let summary = run_tests_streaming(&req, cancel, move |ev| {
        if let Ok(val) = serde_json::to_value(&ev) {
            st.emit_event("test", &run_id, val);
        }
    })
    .await?;
    serde_json::to_value(summary).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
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
    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let report = execute_structured_test_run(&req, cancel).await?;
    serde_json::to_value(report).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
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

async fn handle_ports_detect_listening() -> DcResult<Value> {
    let ports = tokio::task::spawn_blocking(detect_listening_ports)
        .await
        .map_err(join_err)??;
    serde_json::to_value(ports).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}
