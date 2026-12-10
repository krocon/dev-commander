use super::*;

#[tauri::command]
pub async fn docker_daemon_status(state: State<'_, BackendState>) -> DcResult<DaemonStatus> {
    require_trusted_workspace_or_active(None, &state)?;
    tokio::task::spawn_blocking(|| DockerClient::new().daemon_status())
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))
}

#[tauri::command]
pub async fn docker_discover_compose(workspace_root: String) -> DcResult<Vec<ComposeProject>> {
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || discover_compose_projects(&root))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn docker_load_registries() -> DcResult<Vec<RegistryConfig>> {
    let path = app_config_dir().join("registries.json");
    tokio::task::spawn_blocking(move || load_registries(&path))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn docker_save_registries(registries: Vec<RegistryConfig>) -> DcResult<()> {
    let path = app_config_dir().join("registries.json");
    tokio::task::spawn_blocking(move || {
        let _client = DockerClient::new();
        save_registries(&path, &registries)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

// --- Prompt 011: Git-Browser ---

#[tauri::command]
pub async fn sql_test_connection(
    config: ConnectionConfig,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<ConnectionTestResult> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    test_sql_connection(&config).await
}

#[tauri::command]
pub async fn sql_introspect_schema(
    config: ConnectionConfig,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<DatabaseSchema> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    introspect_sql_schema(&config).await
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn sql_execute_query(
    config: ConnectionConfig,
    sql: String,
    limit: Option<usize>,
    offset: Option<usize>,
    query_id: Option<String>,
    timeout_ms: Option<u64>,
    read_only: Option<bool>,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<QueryResult> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let cancel = SqlCancelHandle::new();
    let qid = query_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if let Some(ref id) = qid {
        state.sql_registry.register(id.clone(), cancel.clone());
    }
    let opts = SqlQueryOptions {
        limit,
        offset,
        timeout_ms,
        read_only: read_only.unwrap_or(config.read_only),
    };
    let res = execute_sql_query(&config, &sql, &opts, cancel).await;
    if let Some(ref id) = qid {
        state.sql_registry.remove(id);
    }
    res
}

#[tauri::command]
pub async fn sql_export_result(
    result: QueryResult,
    table_name: String,
    format: ExportFormat,
    dialect: Option<SqlDialect>,
) -> DcResult<String> {
    Ok(export_query_result_for_dialect(
        &result,
        &table_name,
        format,
        dialect.unwrap_or(SqlDialect::Sqlite),
    ))
}

// --- Prompt 016: AI Assistants, CLI Agents & MCP ---

#[tauri::command]
pub async fn ai_detect_cli_agents() -> DcResult<Vec<CliAgentProfile>> {
    tokio::task::spawn_blocking(detect_cli_agents)
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))
}

#[tauri::command]
pub async fn ai_collect_project_rules(workspace_root: String) -> DcResult<ContextBundle> {
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || collect_project_rule_files(&root))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn ai_load_mcp_servers(state: State<'_, BackendState>) -> DcResult<Vec<McpServerConfig>> {
    let dir = app_config_dir();
    let active_ws = state.active_workspace_root();
    tokio::task::spawn_blocking(move || {
        let trusted = active_ws.as_deref().is_some_and(is_workspace_trusted);
        dc_mcp::load_mcp_servers_with_trust(&dir, trusted)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn ai_save_mcp_servers(servers: Vec<McpServerConfig>) -> DcResult<()> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || save_mcp_servers(&dir, &servers))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn ai_list_exposed_mcp_tools(opt_in: bool) -> DcResult<Vec<McpIdeToolDescriptor>> {
    Ok(list_exposed_ide_tools(opt_in))
}

// --- Prompt 009: Shell Console PTY ---

#[tauri::command]
pub async fn detect_shell_profiles(
    custom_profiles: Option<Vec<dc_shell::CustomProfileSpec>>,
    workspace_root: Option<String>,
) -> DcResult<Vec<ShellProfile>> {
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        return crate::remote_routing::remote_call_conn(
            &conn,
            "shell.detect_profiles",
            serde_json::json!({}),
        )
        .await;
    }
    tokio::task::spawn_blocking(move || {
        let specs = custom_profiles.unwrap_or_default();
        if specs.is_empty() {
            return detect_profiles();
        }
        let trusted = workspace_root
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|root| is_workspace_trusted(std::path::Path::new(root)))
            .unwrap_or(false);
        dc_shell::detect_profiles_for_workspace(&specs, trusted)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))
}

#[tauri::command]
pub async fn shell_spawn_session(
    mut request: SpawnShellRequest,
    on_chunk: Channel<ShellOutputChunk>,
    state: State<'_, BackendState>,
) -> DcResult<ShellSessionInfo> {
    let active_root = state.active_workspace_root();
    let resolved_cwd = request
        .cwd
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|raw| {
            let candidate = PathBuf::from(raw);
            if candidate.is_absolute() {
                candidate
            } else if let Some(ref root) = active_root {
                root.join(candidate)
            } else {
                candidate
            }
        });
    let resolved_cwd_str = resolved_cwd
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned());
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        return crate::remote_routing::remote_shell_spawn(&state, request, on_chunk).await;
    }
    require_trusted_workspace_or_active(resolved_cwd_str.as_deref(), &state)?;
    if let Some(cwd_str) = resolved_cwd_str {
        request.cwd = Some(cwd_str);
    }

    let pty = Arc::clone(&state.pty);
    let term_buf = Arc::clone(&state.recent_terminal_output);
    let last_sid = Arc::clone(&state.last_terminal_session_id);
    let collab = Arc::clone(&state.collab_registry);
    let req_cwd = request.cwd.clone();
    tokio::task::spawn_blocking(move || {
        pty.spawn_session(request, move |chunk| {
            let text = if !chunk.spans.is_empty() {
                chunk
                    .spans
                    .iter()
                    .map(|s| s.text.as_str())
                    .collect::<String>()
            } else {
                chunk.raw.clone()
            };
            if !text.is_empty() {
                collab.publish_pty_output(&chunk.session_id, &text);
                if let Ok(mut guard) = term_buf.lock() {
                    let entry = guard
                        .entry(chunk.session_id.clone())
                        .or_insert_with(|| (req_cwd.clone(), VecDeque::with_capacity(200)));
                    for line in text.lines() {
                        if entry.1.len() >= 200 {
                            entry.1.pop_front();
                        }
                        entry.1.push_back(line.to_string());
                    }
                }
                if let Ok(mut sid_guard) = last_sid.lock() {
                    *sid_guard = Some(chunk.session_id.clone());
                }
            }
            let _ = on_chunk.send(chunk);
        })
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn shell_write_input(
    session_id: String,
    data: String,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        let _: serde_json::Value = crate::remote_routing::remote_call(
            &state,
            "shell.write",
            serde_json::json!({ "sessionId": session_id, "data": data }),
        )
        .await?;
        return Ok(());
    }
    let pty = Arc::clone(&state.pty);
    tokio::task::spawn_blocking(move || pty.write_input(&session_id, data.as_bytes()))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn shell_resize(
    session_id: String,
    cols: u16,
    rows: u16,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    if state.connection.is_remote() {
        let _: serde_json::Value = crate::remote_routing::remote_call(
            &state,
            "shell.resize",
            serde_json::json!({ "sessionId": session_id, "cols": cols, "rows": rows }),
        )
        .await?;
        return Ok(());
    }
    let pty = Arc::clone(&state.pty);
    tokio::task::spawn_blocking(move || pty.resize(&session_id, cols, rows))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn shell_signal(
    session_id: String,
    signal: ShellSignal,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        let _: serde_json::Value = crate::remote_routing::remote_call(
            &state,
            "shell.signal",
            serde_json::json!({ "sessionId": session_id, "signal": signal }),
        )
        .await?;
        return Ok(());
    }
    let pty = Arc::clone(&state.pty);
    tokio::task::spawn_blocking(move || pty.send_signal(&session_id, signal))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn shell_close_session(
    session_id: String,
    state: State<'_, BackendState>,
) -> DcResult<Option<i32>> {
    if state.connection.is_remote() {
        let val: serde_json::Value = crate::remote_routing::remote_call(
            &state,
            "shell.close",
            serde_json::json!({ "sessionId": session_id }),
        )
        .await?;
        return Ok(val
            .get("exitCode")
            .and_then(|v| v.as_i64())
            .map(|c| c as i32));
    }
    let pty = Arc::clone(&state.pty);
    tokio::task::spawn_blocking(move || pty.close_session(&session_id))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

// --- Native OS Dialogs, Direct File I/O & Extended Live IPC ---

#[tauri::command]
pub async fn docker_list_containers(
    include_all: Option<bool>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<ContainerInfo>> {
    require_trusted_workspace_or_active(None, &state)?;
    tokio::task::spawn_blocking(move || {
        DockerClient::new().list_containers(include_all.unwrap_or(true))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn docker_container_action(
    container_id: String,
    action: ContainerAction,
    force: Option<bool>,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<String> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    tokio::task::spawn_blocking(move || {
        DockerClient::new().container_action(&container_id, action, force.unwrap_or(false))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn docker_container_logs(
    container_id: String,
    tail: Option<usize>,
    state: State<'_, BackendState>,
) -> DcResult<String> {
    require_trusted_workspace_or_active(None, &state)?;
    tokio::task::spawn_blocking(move || {
        DockerClient::new().container_logs(&container_id, tail.unwrap_or(200))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn docker_container_stats(
    state: State<'_, BackendState>,
) -> DcResult<Vec<ContainerStats>> {
    require_trusted_workspace_or_active(None, &state)?;
    tokio::task::spawn_blocking(|| DockerClient::new().container_stats())
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn docker_list_images(state: State<'_, BackendState>) -> DcResult<Vec<ImageInfo>> {
    require_trusted_workspace_or_active(None, &state)?;
    tokio::task::spawn_blocking(|| DockerClient::new().list_images())
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn docker_list_volumes(state: State<'_, BackendState>) -> DcResult<Vec<VolumeInfo>> {
    require_trusted_workspace_or_active(None, &state)?;
    tokio::task::spawn_blocking(|| DockerClient::new().list_volumes())
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn docker_list_networks(state: State<'_, BackendState>) -> DcResult<Vec<NetworkInfo>> {
    require_trusted_workspace_or_active(None, &state)?;
    tokio::task::spawn_blocking(|| DockerClient::new().list_networks())
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn docker_compose_action(
    file_path: String,
    action: ComposeAction,
    service: Option<String>,
) -> DcResult<String> {
    let path = PathBuf::from(file_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        DockerClient::new().run_compose(&path, action, service.as_deref())
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn sql_load_connections() -> DcResult<Vec<ConnectionConfig>> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || load_connections(&dir))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn sql_save_connections(connections: Vec<ConnectionConfig>) -> DcResult<()> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || save_connections(&dir, &connections))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn sql_format(sql: String) -> DcResult<String> {
    Ok(format_sql(&sql))
}
