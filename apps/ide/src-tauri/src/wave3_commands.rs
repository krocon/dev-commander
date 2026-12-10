use crate::ai_commands::ai_suggest_terminal_command_live;
use crate::commands::BackendState;
use crate::trust::{
    confirm_trust_folder_natively, require_trusted_workspace, require_trusted_workspace_or_active,
    trust_store_dir,
};
use dc_ai::TerminalAiSuggestion;
use dc_arch::{
    ArchGraphReport, export_graph_to_mermaid, export_graph_to_svg, extract_workspace_graph,
};
use dc_collab::is_file_allowed_for_collab;
use dc_core::{
    CopyReferenceOption, DcError, DcErrorCode, DcResult, DiagnosticsBundleReport,
    DiscoveredBuildTarget, EditorTabsSettings, ExternalTerminalCommandSpec,
    ExternalTerminalProfile, FileTypeOverrides, HistorySnapshot, IgnoreFileKind, IgnoreFileStatus,
    LocalHistoryStore, ProcessResourceSnapshot, RecoveryBufferEntry, RecoveryJournal,
    SecretFinding, WorkspaceTrustState, add_to_ignore_file, build_copy_path_references,
    collect_process_snapshots, detect_external_terminals, discover_build_systems,
    export_sanitized_diagnostics_bundle, inspect_ignore_status, is_path_trusted,
    load_editor_tabs_settings, load_file_type_overrides, load_workspace_trust, remove_or_unignore,
    revoke_trust, save_editor_tabs_settings, scan_text_for_secrets, set_file_type_override,
    spawn_external_terminal, trust_folder,
};
use dc_debug::{OsProcessInfo, list_attachable_processes};
use dc_http::{ApiExplorerTree, parse_graphql_schema, parse_openapi_json};
use dc_index::{
    FileMetricsSummary, IndexStats, SymbolQueryHit, WorkspaceIndexStore, analyze_workspace_metrics,
};
use dc_k8s::{K8sYamlDryRunDiff, dry_run_yaml_diff};
use dc_profile::IdeSelfProfileReport;
use dc_remote::{DevContainerConfig, discover_devcontainers};
use std::path::PathBuf;

use crate::commands::app_config_dir;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("task join error: {err}"))
}

// ---------------------------------------------------------------------------
// Prompt 034: Tab Actions, Ignore Files, External Terminal, Gist, Put Label
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn ignore_inspect_status(
    project_root: String,
    target_path: String,
) -> DcResult<Vec<IgnoreFileStatus>> {
    let root = PathBuf::from(project_root);
    let target = PathBuf::from(target_path);
    tokio::task::spawn_blocking(move || inspect_ignore_status(&root, &target))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn ignore_add_entry(
    project_root: String,
    target_path: String,
    kind: IgnoreFileKind,
) -> DcResult<IgnoreFileStatus> {
    let root = PathBuf::from(project_root);
    let target = PathBuf::from(target_path);
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&root)?;
        add_to_ignore_file(&root, &target, kind, &cfg)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn ignore_remove_or_unignore(
    project_root: String,
    target_path: String,
    kind: IgnoreFileKind,
) -> DcResult<IgnoreFileStatus> {
    let root = PathBuf::from(project_root);
    let target = PathBuf::from(target_path);
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&root)?;
        remove_or_unignore(&root, &target, kind, &cfg)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_tabs_load_settings() -> DcResult<EditorTabsSettings> {
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || load_editor_tabs_settings(&cfg))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_tabs_save_settings(
    settings: EditorTabsSettings,
) -> DcResult<EditorTabsSettings> {
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || save_editor_tabs_settings(&cfg, settings))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_file_type_overrides_load() -> DcResult<FileTypeOverrides> {
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || load_file_type_overrides(&cfg))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_file_type_override_set(
    file_path: String,
    language_id: String,
) -> DcResult<FileTypeOverrides> {
    let cfg = app_config_dir();
    let path = PathBuf::from(file_path);
    tokio::task::spawn_blocking(move || set_file_type_override(&cfg, &path, &language_id))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn copy_path_build_references(
    file_path: String,
    content_root: Option<String>,
    repo_root: Option<String>,
    line: Option<u32>,
    column: Option<u32>,
    remote_url: Option<String>,
    git_ref: Option<String>,
) -> DcResult<Vec<CopyReferenceOption>> {
    let path = PathBuf::from(file_path);
    let c_root = content_root.map(PathBuf::from);
    let r_root = repo_root.map(PathBuf::from);
    build_copy_path_references(
        &path,
        c_root.as_deref(),
        r_root.as_deref(),
        line,
        column,
        remote_url.as_deref(),
        git_ref.as_deref(),
    )
}

#[tauri::command]
pub async fn external_terminal_detect() -> DcResult<Vec<ExternalTerminalProfile>> {
    tokio::task::spawn_blocking(|| Ok(detect_external_terminals()))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn external_terminal_open(
    directory: String,
    profile_id: Option<String>,
) -> DcResult<ExternalTerminalCommandSpec> {
    let dir = PathBuf::from(directory);
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&dir)?;
        spawn_external_terminal(&dir, profile_id.as_deref(), &cfg)
    })
    .await
    .map_err(join_err)?
}

fn percent_encode_query_value(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.as_bytes() {
        let is_unreserved =
            byte.is_ascii_alphanumeric() || matches!(*byte, b'-' | b'_' | b'.' | b'~');
        if is_unreserved {
            out.push(*byte as char);
        } else {
            out.push_str(&format!("%{:02X}", byte));
        }
    }
    out
}

fn detached_window_error(err: impl std::fmt::Display) -> DcError {
    DcError::new(
        DcErrorCode::Internal,
        format!("Failed to create detached editor window: {err}"),
    )
}

#[tauri::command]
pub async fn open_file_in_new_window(
    app: tauri::AppHandle,
    file_path: String,
    title: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<String> {
    let trimmed = file_path.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "File path must not be empty",
        ));
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let label = format!("editor-tab-{stamp}");
    let encoded = percent_encode_query_value(trimmed);
    let url = tauri::WebviewUrl::App(PathBuf::from(format!("index.html?openFile={encoded}")));
    let window_title = title
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .map(|t| format!("{t} - Dev Commander"))
        .unwrap_or_else(|| "Dev Commander".to_string());

    // Windows are built on the main thread so that the IDE webview configuration
    // (see `webview_windows`) can be applied on macOS.
    let (result_tx, result_rx) = tokio::sync::oneshot::channel();
    let handle = app.clone();
    let window_label = label.clone();
    let active_ports = std::sync::Arc::clone(&state.active_preview_ports);
    app.run_on_main_thread(move || {
        let builder = tauri::WebviewWindowBuilder::new(&handle, &window_label, url)
            .title(&window_title)
            .inner_size(1160.0, 800.0)
            .min_inner_size(760.0, 520.0)
            .resizable(true);
        let _ = result_tx.send(
            crate::webview_windows::build_ide_window(builder, &window_label, active_ports)
                .map(|_| ()),
        );
    })
    .map_err(detached_window_error)?;
    result_rx
        .await
        .map_err(detached_window_error)?
        .map_err(detached_window_error)?;

    Ok(label)
}

#[tauri::command]
pub async fn local_history_put_label(
    file_path: String,
    content: String,
    label: String,
) -> DcResult<HistorySnapshot> {
    let cfg = app_config_dir();
    let path = PathBuf::from(file_path);
    tokio::task::spawn_blocking(move || {
        let store = LocalHistoryStore::new(cfg.join("local-history"));
        store.put_label(&path, content.as_bytes(), &label)
    })
    .await
    .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// Prompt 035 & 036: Recovery, Trust, Secrets, Diagnostics, .env, Build Systems
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn recovery_list_buffers(workspace_root: String) -> DcResult<Vec<RecoveryBufferEntry>> {
    let cfg = app_config_dir();
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || {
        let journal = RecoveryJournal::new(&cfg, &root);
        journal.list_recoverable_buffers()
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn security_load_trust() -> DcResult<WorkspaceTrustState> {
    let cfg = trust_store_dir();
    tokio::task::spawn_blocking(move || load_workspace_trust(&cfg))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn security_trust_folder(
    app: tauri::AppHandle,
    folder_path: String,
) -> DcResult<WorkspaceTrustState> {
    let folder = PathBuf::from(&folder_path);
    confirm_trust_folder_natively(&app, &folder).await?;
    let cfg = trust_store_dir();
    let folder_for_io = folder.clone();
    let updated = tokio::task::spawn_blocking(move || trust_folder(&cfg, &folder_for_io))
        .await
        .map_err(join_err)??;
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        conn.sync_remote_trust(&folder_path).await;
    }
    Ok(updated)
}

#[tauri::command]
pub async fn security_revoke_trust(
    folder_path: String,
    state: tauri::State<'_, crate::commands::BackendState>,
) -> DcResult<WorkspaceTrustState> {
    let cfg = trust_store_dir();
    let app_cfg = app_config_dir();
    let folder = PathBuf::from(&folder_path);
    let folder_sync = folder.clone();
    let host = std::sync::Arc::clone(&state.extension_host);
    let editors = std::sync::Arc::clone(&state.editors);
    let updated = tokio::task::spawn_blocking(move || {
        let res = revoke_trust(&cfg, &folder)?;
        let _ = host.sync_workspace_trust(false);
        crate::extension_contributions_sync::sync_all_extension_contributions(
            &app_cfg,
            Some(&folder_sync),
            false,
            Some(&host),
            Some(&editors),
        );
        Ok::<_, DcError>(res)
    })
    .await
    .map_err(join_err)??;
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        conn.sync_remote_trust(&folder_path).await;
    }
    Ok(updated)
}

#[tauri::command]
pub async fn security_trust_prompt_state(
    folder_path: String,
) -> DcResult<dc_core::TrustPromptState> {
    let cfg = trust_store_dir();
    let folder = PathBuf::from(folder_path);
    tokio::task::spawn_blocking(move || {
        let state = load_workspace_trust(&cfg)?;
        Ok(dc_core::workspace_trust_prompt_state(&state, &folder))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn security_check_path_trusted(folder_path: String) -> DcResult<bool> {
    let cfg = trust_store_dir();
    let folder = PathBuf::from(folder_path);
    tokio::task::spawn_blocking(move || {
        let state = load_workspace_trust(&cfg)?;
        Ok(is_path_trusted(&state, &folder))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn security_scan_secrets(
    file_path: String,
    text: String,
) -> DcResult<Vec<SecretFinding>> {
    Ok(scan_text_for_secrets(&file_path, &text))
}

#[tauri::command]
pub async fn diagnostics_list_processes() -> DcResult<Vec<ProcessResourceSnapshot>> {
    tokio::task::spawn_blocking(|| Ok(collect_process_snapshots()))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn diagnostics_export_bundle(
    output_path: String,
    workspace_root: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<DiagnosticsBundleReport> {
    require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?;
    let out = PathBuf::from(output_path);
    require_trusted_workspace(&out)?;
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || export_sanitized_diagnostics_bundle(&cfg, &out))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn workspace_discover_build_systems(
    workspace_root: String,
) -> DcResult<Vec<DiscoveredBuildTarget>> {
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || discover_build_systems(&root))
        .await
        .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// Prompt 036 & 037: Background Indexer, Metrics, Semantic, Syntax Convert
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn index_workspace_summary(workspace_root: String) -> DcResult<IndexStats> {
    let root = PathBuf::from(workspace_root);
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || {
        let db_path = crate::indexer_arch_commands::workspace_index_db_path(&cfg, &root);
        let mut store = WorkspaceIndexStore::open(&db_path)?;
        store.index_workspace(&root, None)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn index_search_symbols(
    workspace_root: String,
    query: String,
    limit: usize,
) -> DcResult<Vec<SymbolQueryHit>> {
    let root = PathBuf::from(workspace_root);
    let cfg = app_config_dir();
    tokio::task::spawn_blocking(move || {
        let db_path = crate::indexer_arch_commands::workspace_index_db_path(&cfg, &root);
        let store = WorkspaceIndexStore::open(&db_path)?;
        store.search_symbols(&query, limit)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn analysis_workspace_metrics(
    workspace_root: String,
) -> DcResult<Vec<FileMetricsSummary>> {
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || analyze_workspace_metrics(&root))
        .await
        .map_err(join_err)?
}

// ---------------------------------------------------------------------------
// Prompt 038: AI Agent, Code Review, Doc Gen & Terminal AI Agent
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn ai_suggest_terminal_command(
    goal: String,
    shell: String,
    os: String,
    cwd: Option<String>,
    provider_id: Option<String>,
    model: Option<String>,
    state: tauri::State<'_, BackendState>,
) -> DcResult<TerminalAiSuggestion> {
    require_trusted_workspace_or_active(cwd.as_deref(), &state)?;
    ai_suggest_terminal_command_live(goal, shell, os, cwd, provider_id, model, state).await
}

// ---------------------------------------------------------------------------
// Prompt 039: OpenAPI/GraphQL API Explorer (Live CDP moved to devtools_profiler_commands.rs)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn http_parse_api_spec(spec: String, is_graphql: bool) -> DcResult<ApiExplorerTree> {
    if is_graphql {
        parse_graphql_schema(&spec)
    } else {
        parse_openapi_json(&spec)
    }
}

// ---------------------------------------------------------------------------
// Prompt 040: Advanced Debug & Performance Profiler
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn debug_list_attachable_processes() -> DcResult<Vec<OsProcessInfo>> {
    tokio::task::spawn_blocking(|| Ok(list_attachable_processes()))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn profile_ide_self(
    state: tauri::State<'_, BackendState>,
) -> DcResult<IdeSelfProfileReport> {
    let guard = state
        .self_profiler
        .lock()
        .map_err(|_| DcError::new(DcErrorCode::Internal, "IdeSelfProfiler mutex poisoned"))?;
    Ok(guard.report())
}

// ---------------------------------------------------------------------------
// Prompt 042: DevContainers & YAML Dry-Run Diff (Live SSH/SFTP/K8s in platform_wave4_commands.rs)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn remote_discover_devcontainers(
    workspace_root: String,
) -> DcResult<Vec<DevContainerConfig>> {
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || discover_devcontainers(&root))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn k8s_dry_run_yaml_diff(
    original_yaml: String,
    modified_yaml: String,
) -> DcResult<K8sYamlDryRunDiff> {
    Ok(dry_run_yaml_diff(&original_yaml, &modified_yaml))
}

// ---------------------------------------------------------------------------
// Prompt 043: Architecture & Dependency Graph
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn arch_extract_workspace_graph(workspace_root: String) -> DcResult<ArchGraphReport> {
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || extract_workspace_graph(&root))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn arch_export_graph(report: ArchGraphReport, format: String) -> DcResult<String> {
    Ok(if format.eq_ignore_ascii_case("svg") {
        export_graph_to_svg(&report)
    } else {
        export_graph_to_mermaid(&report)
    })
}

// ---------------------------------------------------------------------------
// Prompt 044: Collaboration Security Policy (Live WS Server in platform_wave4_commands.rs)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn collab_check_file_allowed(
    rel_path: String,
    extra_patterns: Vec<String>,
) -> DcResult<bool> {
    Ok(is_file_allowed_for_collab(&rel_path, &extra_patterns))
}
