//! Remote routing helpers for Debug (DAP), Test Runner, LSP event relay, ACP restart,
//! and Built-in AI Agent tools & patch/checkpoint application.

use crate::backend_connection::BackendConnectionManager;
use crate::commands::BackendState;
use crate::debug_test_http_commands::TestRunExecutionDto;
use crate::trust::{is_workspace_trusted, require_trusted_workspace};
use dc_acp::{AcpEvent, AcpSessionInfo};
use dc_ai::agent_tools::{AgentToolHost, HostFileEdit};
use dc_ai::{AgentCheckpoint, AgentRollbackResult, AiChangeSet, CancellationHandle};
use dc_core::{DcError, DcErrorCode, DcResult, load_workspace_tasks};
use dc_debug::{
    BreakpointSpec, DebugEvent, DebugSessionSnapshot, LaunchConfiguration, OutputCategory,
    RunInTerminalResponse, TerminalRunner, TerminalRunnerFuture, TerminalSpawnRequest,
};
use dc_lsp::{LspEvent, LspServerKind, LspServerState, LspServerStatus, PositionEncoding};
use dc_shell::{PtyManager, SpawnShellRequest};
use dc_test::{LiveTestingPlan, TestRunEvent, TestRunRequest};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::ipc::Channel;
use tokio::sync::broadcast;

/// Relays `stream == "lsp"` push events from `dc-server` into the frontend's Tauri `Channel<LspEvent>`.
pub(crate) async fn remote_lsp_subscribe_events(
    state: &BackendState,
    on_event: Channel<LspEvent>,
) -> DcResult<()> {
    let client = state.connection.active_client().await?;
    let mut rx = client.subscribe_events();
    let _: Value = client.request("lsp.subscribe_events", json!({})).await?;
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) if ev.stream == "lsp" => {
                    if let Ok(lsp_ev) = serde_json::from_value::<LspEvent>(ev.payload)
                        && on_event.send(lsp_ev).is_err()
                    {
                        break;
                    }
                }
                Ok(_) => continue,
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });
    Ok(())
}

/// Executes `test.run_suite` on `dc-server` while streaming live `TestRunEvent`s into `on_event`.
pub(crate) async fn remote_test_run_suite(
    state: &BackendState,
    request: TestRunRequest,
    on_event: Channel<TestRunEvent>,
) -> DcResult<TestRunExecutionDto> {
    let client = state.connection.active_client().await?;
    let mut rx = client.subscribe_events();
    let target_run_id = request.run_id.clone();

    let relay = tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) if ev.stream == "test" && ev.session_id == target_run_id => {
                    if let Ok(test_ev) = serde_json::from_value::<TestRunEvent>(ev.payload)
                        && on_event.send(test_ev).is_err()
                    {
                        break;
                    }
                }
                Ok(_) => continue,
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    let params = serde_json::to_value(&request)
        .map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))?;
    let res: DcResult<TestRunExecutionDto> = client.request("test.run_suite", params).await;
    relay.abort();
    res
}

/// Starts `test.start_live_watch` on `dc-server` and streams `LiveTestingPlan` updates into `on_plan`.
pub(crate) async fn remote_test_start_live_watch(
    state: &BackendState,
    debounce_ms: Option<u64>,
    on_plan: Channel<LiveTestingPlan>,
) -> DcResult<bool> {
    let client = state.connection.active_client().await?;
    let mut rx = client.subscribe_events();
    let started: bool = client
        .request(
            "test.start_live_watch",
            json!({ "debounceMs": debounce_ms.unwrap_or(200) }),
        )
        .await?;
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) if ev.stream == "test_watch" => {
                    if let Ok(plan) = serde_json::from_value::<LiveTestingPlan>(ev.payload)
                        && on_plan.send(plan).is_err()
                    {
                        break;
                    }
                }
                Ok(_) => continue,
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });
    Ok(started)
}

/// Starts a real DAP debug session on `dc-server` and streams `DebugEvent`s into `on_event`.
pub(crate) async fn remote_debug_start_session(
    state: &BackendState,
    config: LaunchConfiguration,
    breakpoints: Vec<BreakpointSpec>,
    active_file: Option<String>,
    exception_filters: Option<Vec<String>>,
    on_event: Channel<DebugEvent>,
) -> DcResult<DebugSessionSnapshot> {
    let client = state.connection.active_client().await?;
    let mut rx = client.subscribe_events();
    let snapshot: DebugSessionSnapshot = client
        .request(
            "debug.start_session",
            json!({
                "config": config,
                "breakpoints": breakpoints,
                "activeFile": active_file,
                "exceptionFilters": exception_filters.unwrap_or_default(),
            }),
        )
        .await?;

    let root_sid = snapshot.session_id.clone();
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) if ev.stream == "debug" => {
                    if let Ok(debug_ev) = serde_json::from_value::<DebugEvent>(ev.payload) {
                        let is_root_removed = matches!(
                            &debug_ev,
                            DebugEvent::SessionRemoved { session_id, .. } if session_id == &root_sid
                        );
                        if on_event.send(debug_ev).is_err() || is_root_removed {
                            break;
                        }
                    }
                }
                Ok(_) => continue,
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    Ok(snapshot)
}

/// Restarts a remote ACP session on `dc-server` and re-attaches the event tunnel.
pub(crate) async fn remote_acp_restart_session(
    state: &BackendState,
    session_id: String,
    on_event: Channel<AcpEvent>,
) -> DcResult<AcpSessionInfo> {
    let client = state.connection.active_client().await?;
    let mut rx = client.subscribe_events();
    let info: AcpSessionInfo = client
        .request("acp.restart_session", json!({ "sessionId": session_id }))
        .await?;
    let target_sid = info.session_id.clone();
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) if ev.stream == "acp" && ev.session_id == target_sid => {
                    if let Ok(acp_ev) = serde_json::from_value::<AcpEvent>(ev.payload)
                        && on_event.send(acp_ev).is_err()
                    {
                        break;
                    }
                }
                Ok(_) => continue,
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });
    Ok(info)
}

// ---------------------------------------------------------------------------
// Remote Built-in AI Agent Tool Delegation & Patch/Checkpoint Application
// ---------------------------------------------------------------------------

pub(crate) async fn remote_agent_find_references(
    conn: Arc<BackendConnectionManager>,
    ws: std::path::PathBuf,
    rel_path: String,
    line: u32,
    column: u32,
    include_declaration: bool,
) -> Result<String, String> {
    let client = conn.active_client().await.map_err(|e| e.message)?;
    let remote = crate::remote_routing::RemoteAgentToolHost::new(client);
    remote
        .find_references(&ws, &rel_path, line, column, include_declaration)
        .await
}

pub(crate) async fn remote_agent_go_to_definition(
    conn: Arc<BackendConnectionManager>,
    ws: std::path::PathBuf,
    rel_path: String,
    line: u32,
    column: u32,
) -> Result<String, String> {
    let client = conn.active_client().await.map_err(|e| e.message)?;
    let remote = crate::remote_routing::RemoteAgentToolHost::new(client);
    remote.go_to_definition(&ws, &rel_path, line, column).await
}

pub(crate) async fn remote_agent_rename_symbol(
    conn: Arc<BackendConnectionManager>,
    rel_path: String,
    line: u32,
    column: u32,
    new_name: String,
) -> Result<Vec<HostFileEdit>, String> {
    let client = conn.active_client().await.map_err(|e| e.message)?;
    let resp: Value = client
        .request(
            "agent_tool.execute",
            json!({
                "toolName": "rename_symbol",
                "arguments": {
                    "path": rel_path,
                    "line": line,
                    "column": column,
                    "new_name": new_name,
                },
                "stagedPatches": BTreeMap::<String, Value>::new(),
            }),
        )
        .await
        .map_err(|e| e.message)?;
    if resp.get("ok").and_then(Value::as_bool) == Some(false) {
        return Err(resp
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("Remote rename_symbol failed")
            .to_string());
    }
    let raw_edits = resp
        .get("edits")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::with_capacity(raw_edits.len());
    for item in raw_edits {
        let file_path = item
            .get("filePath")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let original_content = item
            .get("originalContent")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let proposed_content = item
            .get("proposedContent")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if !file_path.is_empty() {
            out.push(HostFileEdit {
                file_path,
                original_content,
                proposed_content,
            });
        }
    }
    Ok(out)
}

pub(crate) async fn remote_agent_run_tests(
    conn: Arc<BackendConnectionManager>,
    ws: std::path::PathBuf,
    owned: dc_ai::agent_test_args::OwnedAgentRunTestsArgs,
    cancel: &CancellationHandle,
) -> Result<String, String> {
    let client = conn.active_client().await.map_err(|e| e.message)?;
    let remote = crate::remote_routing::RemoteAgentToolHost::new(client);
    let borrowed = owned.as_borrowed();
    remote.run_tests(&ws, &borrowed, cancel).await
}

pub(crate) async fn remote_agent_git_status(
    conn: Arc<BackendConnectionManager>,
    ws: std::path::PathBuf,
) -> Result<String, String> {
    let client = conn.active_client().await.map_err(|e| e.message)?;
    let remote = crate::remote_routing::RemoteAgentToolHost::new(client);
    remote.git_status(&ws).await
}

pub(crate) async fn remote_agent_git_diff(
    conn: Arc<BackendConnectionManager>,
    ws: std::path::PathBuf,
    rel_path: Option<String>,
    staged: bool,
) -> Result<String, String> {
    let client = conn.active_client().await.map_err(|e| e.message)?;
    let remote = crate::remote_routing::RemoteAgentToolHost::new(client);
    remote.git_diff(&ws, rel_path.as_deref(), staged).await
}

pub(crate) async fn remote_agent_apply_changeset(
    state: &BackendState,
    change_set: AiChangeSet,
    checkpoint_label: Option<String>,
    session_id: Option<String>,
    message_id: Option<String>,
) -> DcResult<AgentCheckpoint> {
    crate::remote_routing::remote_call(
        state,
        "agent.apply_change_set",
        json!({
            "changeSet": change_set,
            "checkpointLabel": checkpoint_label,
            "sessionId": session_id,
            "messageId": message_id,
        }),
    )
    .await
}

pub(crate) async fn remote_agent_restore_checkpoint(
    state: &BackendState,
    checkpoint_id: &str,
) -> DcResult<usize> {
    crate::remote_routing::remote_call(
        state,
        "agent.restore_checkpoint",
        json!({ "checkpointId": checkpoint_id }),
    )
    .await
}

pub(crate) async fn remote_agent_rollback_to_checkpoint(
    state: &BackendState,
    checkpoint_id: &str,
    session_id: Option<&str>,
) -> DcResult<AgentRollbackResult> {
    crate::remote_routing::remote_call(
        state,
        "agent.rollback_to_checkpoint",
        json!({ "checkpointId": checkpoint_id, "sessionId": session_id }),
    )
    .await
}

#[allow(dead_code)]
fn _ensure_path_used(_: &Path) {}

/// Shared local `preLaunchTask` runner extracted from `debug_test_http_commands.rs`.
pub(crate) async fn run_local_pre_launch_task(
    workspace_root: &Path,
    cwd: &Path,
    task_label: &str,
    root_session_id: &str,
    on_event: &Channel<DebugEvent>,
) -> DcResult<()> {
    let root_owned = workspace_root.to_path_buf();
    let tasks = tokio::task::spawn_blocking(move || load_workspace_tasks(&root_owned))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
        .unwrap_or_default();

    let (program, args, task_cwd) = if let Some(task) = tasks
        .into_iter()
        .find(|t| t.label.eq_ignore_ascii_case(task_label.trim()))
    {
        let resolved_task_cwd = task
            .cwd
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|c| {
                let p = PathBuf::from(c);
                if p.is_absolute() {
                    p
                } else {
                    workspace_root.join(p)
                }
            })
            .unwrap_or_else(|| cwd.to_path_buf());
        (task.command, task.args, resolved_task_cwd)
    } else if let Some(script) = task_label.trim().strip_prefix("npm:") {
        (
            "npm".to_owned(),
            vec!["run".to_owned(), script.trim().to_owned()],
            cwd.to_path_buf(),
        )
    } else if let Some(script) = task_label.trim().strip_prefix("pnpm:") {
        (
            "pnpm".to_owned(),
            vec!["run".to_owned(), script.trim().to_owned()],
            cwd.to_path_buf(),
        )
    } else if let Some(rest) = task_label.trim().strip_prefix("cargo:") {
        let cargo_args: Vec<String> = rest.split_whitespace().map(str::to_owned).collect();
        ("cargo".to_owned(), cargo_args, cwd.to_path_buf())
    } else {
        return Err(DcError::new(
            DcErrorCode::NotFound,
            format!("preLaunchTask '{task_label}' not found in workspace tasks"),
        ));
    };

    let cwd_check = task_cwd.clone();
    tokio::task::spawn_blocking(move || require_trusted_workspace(&cwd_check))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))??;

    let _ = on_event.send(DebugEvent::Output {
        session_id: root_session_id.to_owned(),
        category: OutputCategory::Console,
        output: format!(
            "[preLaunchTask] Running '{task_label}': {program} {}\n",
            args.join(" ")
        ),
        source: None,
        line: None,
    });

    let output = tokio::process::Command::new(&program)
        .args(&args)
        .current_dir(&task_cwd)
        .output()
        .await
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to start preLaunchTask '{task_label}' ({program}): {err}"),
            )
        })?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    if !stdout.trim().is_empty() {
        let _ = on_event.send(DebugEvent::Output {
            session_id: root_session_id.to_owned(),
            category: OutputCategory::Stdout,
            output: stdout.into_owned(),
            source: None,
            line: None,
        });
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !stderr.trim().is_empty() {
        let _ = on_event.send(DebugEvent::Output {
            session_id: root_session_id.to_owned(),
            category: OutputCategory::Stderr,
            output: stderr.into_owned(),
            source: None,
            line: None,
        });
    }
    if !output.status.success() {
        return Err(DcError::new(
            DcErrorCode::Internal,
            format!(
                "preLaunchTask '{task_label}' failed with exit status {}",
                output.status
            ),
        ));
    }
    Ok(())
}

/// Builds the merged running + detected local LSP server status list.
pub(crate) fn build_local_lsp_statuses(
    lsp: &dc_lsp::LspOrchestrator,
    workspace_root: Option<&str>,
) -> Vec<LspServerStatus> {
    let running = lsp.statuses();
    let root_str = workspace_root
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(".");
    let root_path = Path::new(root_str);
    let trusted = is_workspace_trusted(root_path);
    let servers_dir = crate::commands::app_config_dir().join("lsp-servers");
    let detected =
        dc_lsp::detect_language_servers_for_trust_with_dir(root_path, trusted, Some(&servers_dir));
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
                workspace_root: Some(root_str.to_owned()),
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
                workspace_root: Some(root_str.to_owned()),
                position_encoding: PositionEncoding::Utf16,
                progress: None,
                message: Some(format!("Not found - install: {}", kind.install_hint())),
                restart_count: 0,
            });
        }
    }
    merged
}

/// Bridges DAP `runInTerminal` reverse requests to the IDE's integrated `dc-shell::PtyManager`.
pub struct DcShellTerminalRunner {
    pty: Arc<PtyManager>,
}

impl DcShellTerminalRunner {
    pub fn new(pty: Arc<PtyManager>) -> Self {
        Self { pty }
    }
}

/// Translates a DAP `runInTerminal` [`TerminalSpawnRequest`] into a [`SpawnShellRequest`],
/// respecting `argsCanBeInterpretedByShell` and `env: null` (variable removal).
pub(crate) fn build_run_in_terminal_shell_request(
    request: TerminalSpawnRequest,
) -> Result<SpawnShellRequest, String> {
    if request.args.is_empty()
        || request
            .args
            .first()
            .is_none_or(|first| first.trim().is_empty())
    {
        return Err("runInTerminal requires a non-empty args array".to_owned());
    }

    let (command, rest_args) = if request.args_can_be_interpreted_by_shell {
        let joined = request.args.join(" ");
        #[cfg(windows)]
        {
            ("cmd.exe".to_owned(), vec!["/C".to_owned(), joined])
        }
        #[cfg(not(windows))]
        {
            ("/bin/sh".to_owned(), vec!["-c".to_owned(), joined])
        }
    } else {
        let mut iter = request.args.into_iter();
        let cmd = iter.next().unwrap_or_default();
        (cmd, iter.collect())
    };

    let mut clean_env = BTreeMap::new();
    let mut env_remove = Vec::new();
    for (k, v) in request.env {
        match v {
            Some(val) => {
                clean_env.insert(k, val);
            }
            None => {
                env_remove.push(k);
            }
        }
    }

    Ok(SpawnShellRequest {
        profile_id: None,
        command: Some(command),
        args: rest_args,
        cwd: request.cwd,
        cols: 120,
        rows: 32,
        env: clean_env,
        env_remove: if env_remove.is_empty() {
            None
        } else {
            Some(env_remove)
        },
    })
}

impl TerminalRunner for DcShellTerminalRunner {
    fn spawn_in_terminal(
        &self,
        request: TerminalSpawnRequest,
        on_output: Arc<dyn Fn(String) + Send + Sync>,
    ) -> TerminalRunnerFuture<RunInTerminalResponse> {
        let pty = Arc::clone(&self.pty);
        Box::pin(async move {
            if let Some(ref dir) = request.cwd
                && !dir.trim().is_empty()
            {
                let check_dir = PathBuf::from(dir);
                if let Err(err) =
                    tokio::task::spawn_blocking(move || require_trusted_workspace(&check_dir))
                        .await
                        .map_err(|e| format!("task join error: {e}"))?
                {
                    return Err(err.message);
                }
            }

            let req = build_run_in_terminal_shell_request(request)?;

            let spawned = tokio::task::spawn_blocking(move || {
                pty.spawn_session(req, move |chunk| {
                    if !chunk.raw.is_empty() {
                        on_output(chunk.raw);
                    }
                })
            })
            .await
            .map_err(|err| format!("runInTerminal task join error: {err}"))?
            .map_err(|err| err.message)?;

            let process_id = spawned.pid.filter(|&pid| pid <= i32::MAX as u32);
            Ok(RunInTerminalResponse {
                process_id,
                shell_process_id: None,
                terminal_session_id: Some(spawned.session_id),
            })
        })
    }

    fn close_terminal(&self, terminal_session_id: String) -> TerminalRunnerFuture<()> {
        let pty = Arc::clone(&self.pty);
        Box::pin(async move {
            let _ =
                tokio::task::spawn_blocking(move || pty.close_session(&terminal_session_id)).await;
            Ok(())
        })
    }
}
