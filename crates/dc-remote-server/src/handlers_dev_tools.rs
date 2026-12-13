//! Remote RPC handlers for `git.*`, `shell.*`, `lsp.*`, and `ports.*`.

use crate::handlers_fs_editor::required_str;
use crate::state::RemoteServerState;
use dc_core::{DcError, DcErrorCode, DcResult, detect_listening_ports};
use dc_git::{CommitFilter, GitRepo};
use dc_lsp::{
    CustomLspServerSpec, LocationQueryKind, LspCompletionContext, LspDiagnostic, LspPosition,
    LspRange, LspServerKind, LspServerState, LspServerStatus, LspWorkspaceEdit, PositionEncoding,
    apply_workspace_edit_confined, detect_language_servers_for_trust, file_uri_to_path,
    path_to_file_uri, preview_workspace_edit,
};
use dc_shell::{ShellSignal, SpawnShellRequest, detect_profiles};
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
        "git.rollback_paths" => Ok(Some(handle_git_rollback_paths(state, params).await?)),
        "git.read_file_at_revision" => {
            Ok(Some(handle_git_read_file_at_revision(state, params).await?))
        }
        "git.diff_path_against_rev" => {
            Ok(Some(handle_git_diff_path_against_rev(state, params).await?))
        }
        "git.commit" => Ok(Some(handle_git_commit(state, params).await?)),
        "git.diff_file" => Ok(Some(handle_git_diff_file(state, params).await?)),
        "git.file_diff_pair" => Ok(Some(handle_git_file_diff_pair(state, params).await?)),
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
        "lsp.subscribe_events" => {
            ensure_lsp_event_relay(state);
            Ok(Some(json!({ "ok": true })))
        }
        "lsp.start_server" => Ok(Some(handle_lsp_start_server(state, params).await?)),
        "lsp.start_custom_server" => Ok(Some(handle_lsp_start_custom_server(state, params).await?)),
        "lsp.stop_server" => Ok(Some(handle_lsp_stop_server(state, params).await?)),
        "lsp.restart_server" => Ok(Some(handle_lsp_restart_server(state, params).await?)),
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
        "lsp.code_action" => Ok(Some(handle_lsp_code_action(state, params).await?)),
        "lsp.prepare_rename" => Ok(Some(handle_lsp_prepare_rename(state, params).await?)),
        "lsp.rename" => Ok(Some(handle_lsp_rename(state, params).await?)),
        "lsp.preview_workspace_edit" => Ok(Some(
            handle_lsp_preview_workspace_edit(state, params).await?,
        )),
        "lsp.apply_workspace_edit" => {
            Ok(Some(handle_lsp_apply_workspace_edit(state, params).await?))
        }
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
    let count = tokio::task::spawn_blocking(move || -> DcResult<usize> {
        let repo = GitRepo::new(root);
        if paths.is_empty() {
            return Ok(0);
        }
        if stage {
            repo.stage_paths(&paths)
        } else {
            repo.unstage_paths(&paths).map(|()| paths.len())
        }
    })
    .await
    .map_err(join_err)??;
    Ok(json!({ "ok": true, "count": count }))
}

async fn handle_git_rollback_paths(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    state.require_trusted("git.rollback_paths")?;
    let paths: Vec<String> = params
        .get("paths")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let delete_untracked = params
        .get("deleteUntracked")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let root = state.workspace_root();
    let result = tokio::task::spawn_blocking(move || {
        GitRepo::new(root).rollback_paths(&paths, delete_untracked)
    })
    .await
    .map_err(join_err)??;
    serde_json::to_value(result).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_git_read_file_at_revision(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    state.require_trusted("git.read_file_at_revision")?;
    let revision = required_str(&params, "revision")?;
    let file_path = required_str(&params, "filePath")?;
    let root = state.workspace_root();
    let result = tokio::task::spawn_blocking(move || {
        GitRepo::new(root).read_file_at_revision(&revision, &file_path)
    })
    .await
    .map_err(join_err)??;
    serde_json::to_value(result).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_git_diff_path_against_rev(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    state.require_trusted("git.diff_path_against_rev")?;
    let rev = required_str(&params, "rev")?;
    let path = params.get("path").and_then(Value::as_str).map(String::from);
    let include_untracked = params
        .get("includeUntracked")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let root = state.workspace_root();
    let entries = tokio::task::spawn_blocking(move || {
        GitRepo::new(root).diff_path_against_rev(&rev, path.as_deref(), include_untracked)
    })
    .await
    .map_err(join_err)??;
    serde_json::to_value(entries).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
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
    let revision = params
        .get("revision")
        .and_then(Value::as_str)
        .map(String::from);
    let root = state.workspace_root();
    let lines = tokio::task::spawn_blocking(move || {
        GitRepo::new(root).blame_file(&rel_path, revision.as_deref())
    })
    .await
    .map_err(join_err)??;
    serde_json::to_value(lines).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_git_file_diff_pair(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    state.require_trusted("git.file_diff_pair")?;
    let file_path = required_str(&params, "filePath")?;
    let commit_hash = params
        .get("commitHash")
        .and_then(Value::as_str)
        .map(String::from);
    let base_commit_hash = params
        .get("baseCommitHash")
        .and_then(Value::as_str)
        .map(String::from);
    let compare_with_local = params
        .get("compareWithLocal")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let root = state.workspace_root();
    let dto = tokio::task::spawn_blocking(move || -> DcResult<Value> {
        let repo = GitRepo::new(&root);
        let (left_label, right_label, left_content, right_content) = if let Some(hash) = commit_hash
        {
            let short: String = hash.chars().take(8).collect();
            if compare_with_local {
                let (l, r) = repo.compare_revision_with_local(&file_path, &hash)?;
                (
                    format!("{short} {file_path}"),
                    format!("{file_path} (Current)"),
                    l,
                    r,
                )
            } else if let Some(base) = base_commit_hash
                .as_deref()
                .map(str::trim)
                .filter(|b| !b.is_empty())
            {
                let base_short: String = base.chars().take(8).collect();
                let (l, r) = repo.compare_file_revisions(&file_path, base, Some(&hash))?;
                (
                    format!("{base_short} {file_path}"),
                    format!("{short} {file_path}"),
                    l,
                    r,
                )
            } else {
                let (l, r) =
                    repo.compare_file_revisions(&file_path, &format!("{hash}^"), Some(&hash))?;
                (
                    format!("{short}^ {file_path}"),
                    format!("{short} {file_path}"),
                    l,
                    r,
                )
            }
        } else {
            let (l, r) = repo.compare_file_revisions(&file_path, "HEAD", None)?;
            (
                format!("{file_path} (HEAD)"),
                format!("{file_path} (Working Tree)"),
                l,
                r,
            )
        };
        Ok(json!({
            "path": file_path,
            "leftLabel": left_label,
            "rightLabel": right_label,
            "leftContent": left_content,
            "rightContent": right_content,
        }))
    })
    .await
    .map_err(join_err)??;
    Ok(dto)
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
    // Absent or null: no explicit choice, the user's `pull.rebase` decides.
    let rebase = params.get("rebase").and_then(Value::as_bool);
    let root = state.workspace_root();
    let out = tokio::task::spawn_blocking(move || {
        GitRepo::new(root).pull_choice(remote.as_deref(), branch.as_deref(), rebase)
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
    let statuses = tokio::task::spawn_blocking(move || -> Vec<LspServerStatus> {
        let running = st.lsp.statuses();
        let root = st.workspace_root();
        let root_str = root.to_string_lossy().into_owned();
        let detected = detect_language_servers_for_trust(&root, st.is_trusted());
        let mut merged = Vec::new();
        let core_kinds = [
            LspServerKind::TypeScript,
            LspServerKind::Eslint,
            LspServerKind::RustAnalyzer,
            LspServerKind::Python,
            LspServerKind::PythonRuff,
            LspServerKind::Java,
            LspServerKind::Angular,
            LspServerKind::Vue,
            LspServerKind::Html,
            LspServerKind::Css,
            LspServerKind::Json,
            LspServerKind::Tailwind,
            LspServerKind::Svelte,
            LspServerKind::Sql,
            LspServerKind::Go,
            LspServerKind::Clangd,
            LspServerKind::CSharp,
            LspServerKind::Php,
            LspServerKind::Ruby,
            LspServerKind::Kotlin,
            LspServerKind::Swift,
            LspServerKind::Bash,
            LspServerKind::Yaml,
            LspServerKind::Toml,
            LspServerKind::Dockerfile,
            LspServerKind::Lua,
            LspServerKind::Zig,
            LspServerKind::Terraform,
            LspServerKind::GraphQl,
            LspServerKind::Protobuf,
        ];
        for kind in core_kinds {
            let matching_running: Vec<&LspServerStatus> =
                running.iter().filter(|s| s.kind == kind).collect();
            if !matching_running.is_empty() {
                for active in matching_running {
                    merged.push(active.clone());
                }
            } else if let Some(found) = detected.iter().find(|d| d.kind == kind) {
                merged.push(LspServerStatus {
                    kind,
                    server_id: found.server_id.clone(),
                    name: found.name.clone(),
                    version: None,
                    state: LspServerState::Stopped,
                    binary_path: Some(found.command.to_string_lossy().into_owned()),
                    workspace_root: Some(root_str.clone()),
                    position_encoding: PositionEncoding::Utf16,
                    progress: None,
                    message: Some("Detected (click to start)".to_owned()),
                    restart_count: 0,
                });
            } else if matches!(
                kind,
                LspServerKind::TypeScript | LspServerKind::RustAnalyzer | LspServerKind::Python
            ) {
                merged.push(LspServerStatus {
                    kind,
                    server_id: None,
                    name: kind.display_name().to_owned(),
                    version: None,
                    state: LspServerState::Stopped,
                    binary_path: None,
                    workspace_root: Some(root_str.clone()),
                    position_encoding: PositionEncoding::Utf16,
                    progress: None,
                    message: Some(format!("Not found - install: {}", kind.install_hint())),
                    restart_count: 0,
                });
            }
        }
        merged
    })
    .await
    .map_err(join_err)?;
    serde_json::to_value(statuses).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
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

async fn handle_lsp_restart_server(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    state.require_trusted("lsp.restart_server")?;
    let kind: LspServerKind =
        serde_json::from_value(params.get("kind").cloned().unwrap_or(Value::Null))
            .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    let root = state.workspace_root();
    let status = state
        .lsp
        .restart_server_with_trust(&root, kind, true)
        .await?;
    ensure_lsp_event_relay(state);
    serde_json::to_value(status).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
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

async fn handle_lsp_code_action(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    let uri = resolve_uri_from_params(state, &params).await?;
    let range: LspRange =
        serde_json::from_value(params.get("range").cloned().unwrap_or(Value::Null))
            .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    let diagnostics: Vec<LspDiagnostic> = params
        .get("diagnostics")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    state.lsp.ensure_document_synced(&uri, None);
    let actions = state
        .lsp
        .merged_code_actions(&uri, None, range, &diagnostics)
        .await?;
    serde_json::to_value(actions).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_lsp_prepare_rename(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    let uri = resolve_uri_from_params(state, &params).await?;
    let pos: LspPosition =
        serde_json::from_value(params.get("position").cloned().unwrap_or(Value::Null))
            .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    state.lsp.ensure_document_synced(&uri, None);
    let res = state.lsp.prepare_rename(&uri, None, pos).await?;
    serde_json::to_value(res).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_lsp_rename(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("lsp.rename")?;
    let uri = resolve_uri_from_params(state, &params).await?;
    let pos: LspPosition =
        serde_json::from_value(params.get("position").cloned().unwrap_or(Value::Null))
            .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    let new_name = required_str(&params, "newName")?;
    state.lsp.ensure_document_synced(&uri, None);
    let edit = state.lsp.rename(&uri, None, pos, &new_name).await?;
    serde_json::to_value(edit).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_lsp_preview_workspace_edit(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    state.require_trusted("lsp.preview_workspace_edit")?;
    let edit: LspWorkspaceEdit =
        serde_json::from_value(params.get("edit").cloned().unwrap_or(Value::Null))
            .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    let label = params
        .get("label")
        .and_then(Value::as_str)
        .map(String::from);
    let root = state.workspace_root();
    let ropes = state.lsp.ropes();
    let preview =
        tokio::task::spawn_blocking(move || preview_workspace_edit(&root, &edit, label, &ropes))
            .await
            .map_err(join_err)??;
    serde_json::to_value(preview).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_lsp_apply_workspace_edit(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    state.require_trusted("lsp.apply_workspace_edit")?;
    let edit: LspWorkspaceEdit =
        serde_json::from_value(params.get("edit").cloned().unwrap_or(Value::Null))
            .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    let st = Arc::clone(state);
    let touched = tokio::task::spawn_blocking(move || -> DcResult<Vec<String>> {
        let root = st.workspace_root();
        let applied = apply_workspace_edit_confined(&root, &edit)?;
        let paths = applied.all_touched_paths();
        for p in &paths {
            st.reload_open_buffers_for_path(std::path::Path::new(p));
        }
        st.lsp
            .did_change_watched_files_all(&applied.watched_file_events);
        Ok(paths)
    })
    .await
    .map_err(join_err)??;
    serde_json::to_value(touched).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

// ---------------------------------------------------------------------------
// Listening Ports
// ---------------------------------------------------------------------------

async fn handle_ports_detect_listening() -> DcResult<Value> {
    let ports = tokio::task::spawn_blocking(detect_listening_ports)
        .await
        .map_err(join_err)??;
    serde_json::to_value(ports).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}
