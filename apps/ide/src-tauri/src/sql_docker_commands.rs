use crate::commands::BackendState;
use crate::trust::{require_trusted_workspace, require_trusted_workspace_or_active};
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_docker::{
    ContainerRunRequest, ContainerStats, DockerClient, DockerStreamEvent, RegistryConfig,
    RegistryHttpClient, RegistryRepository, RegistryTag, build_exec_shell_args,
};
use dc_sql::{
    ConnectionConfig, ExplainPlanResult, ExportFormat, InlineUpdatePreview, QueryResult,
    SqlCancelHandle, SqlCellValue, SqlDialect, SqlStatementSpan, build_inline_update_preview,
    explain_sql_query, export_query_result_for_dialect, split_sql_statements_for_dialect,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::State;
use tauri::ipc::Channel;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("task join error: {err}"))
}

/// Tracks active cancellable SQL queries by `query_id`.
#[derive(Default)]
pub struct SqlRuntimeRegistry {
    active_queries: Mutex<HashMap<String, SqlCancelHandle>>,
}

impl SqlRuntimeRegistry {
    pub fn register(&self, query_id: String, handle: SqlCancelHandle) {
        let mut guard = self
            .active_queries
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        guard.insert(query_id, handle);
    }

    pub fn remove(&self, query_id: &str) {
        let mut guard = self
            .active_queries
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        guard.remove(query_id);
    }

    pub fn cancel(&self, query_id: &str) -> bool {
        let handle = {
            let guard = self
                .active_queries
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            guard.get(query_id).cloned()
        };
        if let Some(h) = handle {
            h.cancel();
            true
        } else {
            false
        }
    }
}

/// Tracks active cancellable Docker log/stats/pull/build streams by `stream_id`.
#[derive(Default)]
pub struct DockerStreamRegistry {
    active_streams: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

impl DockerStreamRegistry {
    pub fn register(&self, stream_id: String) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(false));
        let mut guard = self
            .active_streams
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if let Some(prev) = guard.insert(stream_id, Arc::clone(&flag)) {
            prev.store(true, Ordering::Relaxed);
        }
        flag
    }

    pub fn remove(&self, stream_id: &str) {
        let mut guard = self
            .active_streams
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        guard.remove(stream_id);
    }

    pub fn cancel(&self, stream_id: &str) -> bool {
        let guard = self
            .active_streams
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if let Some(flag) = guard.get(stream_id) {
            flag.store(true, Ordering::Relaxed);
            true
        } else {
            false
        }
    }
}

// ---------------------------------------------------------------------------
// Prompt 054-A: Multi-Dialect Live SQL Commands (SQLite, PostgreSQL, MySQL)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn sql_cancel_query(query_id: String, state: State<'_, BackendState>) -> DcResult<bool> {
    Ok(state.sql_registry.cancel(query_id.trim()))
}

#[tauri::command]
pub async fn sql_explain_query(
    config: ConnectionConfig,
    sql: String,
    query_id: Option<String>,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<ExplainPlanResult> {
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

    let result = explain_sql_query(&config, &sql, cancel).await;

    if let Some(ref id) = qid {
        state.sql_registry.remove(id);
    }
    result
}

#[tauri::command]
pub async fn sql_preview_cell_update(
    dialect: SqlDialect,
    table_name: String,
    column_name: String,
    new_value: SqlCellValue,
    pk_filters: Vec<(String, SqlCellValue)>,
) -> DcResult<InlineUpdatePreview> {
    Ok(build_inline_update_preview(
        dialect,
        &table_name,
        &column_name,
        &new_value,
        &pk_filters,
    ))
}

#[tauri::command]
pub async fn sql_split_statements(
    sql: String,
    dialect: Option<SqlDialect>,
) -> DcResult<Vec<SqlStatementSpan>> {
    Ok(split_sql_statements_for_dialect(
        &sql,
        dialect.unwrap_or(SqlDialect::Postgres),
    ))
}

#[tauri::command]
pub async fn sql_export_result_dialect(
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

// ---------------------------------------------------------------------------
// Prompt 054-B: Live Docker Operations, Streaming & OCI Registry Client
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn docker_pull_image(
    image_ref: String,
    stream_id: Option<String>,
    workspace_root: Option<String>,
    on_event: Channel<DockerStreamEvent>,
    state: State<'_, BackendState>,
) -> DcResult<String> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let sid = stream_id.unwrap_or_else(|| format!("pull-{image_ref}"));
    let cancel = state.docker_stream_registry.register(sid.clone());
    let client = DockerClient::new();
    let outcome = client
        .stream_pull_image(&sid, &image_ref, cancel, |ev| {
            let _ = on_event.send(ev);
        })
        .await;
    state.docker_stream_registry.remove(&sid);
    outcome
}

#[tauri::command]
pub async fn docker_remove_image(
    image_id: String,
    force: Option<bool>,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<String> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    tokio::task::spawn_blocking(move || {
        DockerClient::new().remove_image(&image_id, force.unwrap_or(false))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn docker_prune_images(
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<String> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    tokio::task::spawn_blocking(|| DockerClient::new().prune_images())
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn docker_remove_volume(
    name: String,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<String> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    tokio::task::spawn_blocking(move || DockerClient::new().remove_volume(&name))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn docker_remove_network(
    id_or_name: String,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<String> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    tokio::task::spawn_blocking(move || DockerClient::new().remove_network(&id_or_name))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn docker_build_image(
    dockerfile_path: String,
    context_dir: String,
    tag: String,
    stream_id: Option<String>,
    on_event: Channel<DockerStreamEvent>,
    state: State<'_, BackendState>,
) -> DcResult<String> {
    let ctx_path = PathBuf::from(&context_dir);
    let df_raw = PathBuf::from(&dockerfile_path);
    let df_path = if df_raw.is_absolute() {
        df_raw
    } else {
        ctx_path.join(df_raw)
    };
    require_trusted_workspace_or_active(Some(&context_dir), &state)?;
    require_trusted_workspace(&df_path)?;

    let sid = stream_id.unwrap_or_else(|| format!("build-{tag}"));
    let cancel = state.docker_stream_registry.register(sid.clone());
    let client = DockerClient::new();
    let outcome = client
        .stream_build_image(&sid, &df_path, &ctx_path, &tag, cancel, |ev| {
            let _ = on_event.send(ev);
        })
        .await;
    state.docker_stream_registry.remove(&sid);
    outcome
}

#[tauri::command]
pub async fn docker_stream_logs(
    container_id: String,
    tail: Option<usize>,
    follow: Option<bool>,
    stream_id: String,
    on_event: Channel<DockerStreamEvent>,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    require_trusted_workspace_or_active(None, &state)?;
    let cancel = state.docker_stream_registry.register(stream_id.clone());
    let client = DockerClient::new();
    let outcome = client
        .stream_container_logs(
            &stream_id,
            &container_id,
            tail.unwrap_or(200),
            follow.unwrap_or(true),
            cancel,
            |ev| {
                let _ = on_event.send(ev);
            },
        )
        .await;
    state.docker_stream_registry.remove(&stream_id);
    outcome
}

#[tauri::command]
pub async fn docker_stream_stats(
    interval_ms: Option<u64>,
    stream_id: String,
    on_stats: Channel<Vec<ContainerStats>>,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    require_trusted_workspace_or_active(None, &state)?;
    let cancel = state.docker_stream_registry.register(stream_id.clone());
    let client = DockerClient::new();
    let outcome = client
        .stream_container_stats(interval_ms.unwrap_or(2000), cancel, |batch| {
            let _ = on_stats.send(batch);
        })
        .await;
    state.docker_stream_registry.remove(&stream_id);
    outcome
}

#[tauri::command]
pub async fn docker_cancel_stream(
    stream_id: String,
    state: State<'_, BackendState>,
) -> DcResult<bool> {
    Ok(state.docker_stream_registry.cancel(stream_id.trim()))
}

#[tauri::command]
pub async fn docker_build_exec_shell_args(
    container_id: String,
    shell: Option<String>,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<String>> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    build_exec_shell_args(&container_id, shell.as_deref())
}

#[tauri::command]
pub async fn docker_run_container(
    request: ContainerRunRequest,
    workspace_root: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<String> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    tokio::task::spawn_blocking(move || DockerClient::new().run_container(&request))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn docker_registry_list_repos(
    registry: RegistryConfig,
    query: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<RegistryRepository>> {
    require_trusted_workspace_or_active(None, &state)?;
    let client = RegistryHttpClient::new();
    client.list_repositories(&registry, query.as_deref()).await
}

#[tauri::command]
pub async fn docker_registry_list_tags(
    registry: RegistryConfig,
    repository: String,
    state: State<'_, BackendState>,
) -> DcResult<Vec<RegistryTag>> {
    require_trusted_workspace_or_active(None, &state)?;
    let client = RegistryHttpClient::new();
    client.list_tags(&registry, &repository).await
}
