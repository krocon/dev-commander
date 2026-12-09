use crate::ai_commands::AiRuntimeRegistry;
use crate::debug_test_http_commands::{DebugSessionRegistry, TestRuntimeRegistry};
use crate::devtools_profiler_commands::DevToolsRuntimeRegistry;
use crate::indexer_arch_commands::IndexRuntimeRegistry;
use crate::platform_wave4_commands::CollabRuntimeRegistry;
use crate::sql_docker_commands::{DockerStreamRegistry, SqlRuntimeRegistry};
use crate::trust::{
    is_workspace_trusted, require_trusted_workspace, require_trusted_workspace_or_active,
};
use dc_ai::{
    CliAgentProfile, ContextBundle, McpIdeToolDescriptor, McpServerConfig,
    collect_project_rule_files, detect_cli_agents, list_exposed_ide_tools, load_mcp_servers,
    save_mcp_servers,
};
use dc_core::{
    AppInfo, AppearanceSettings, BookmarkEntry, BookmarkStore, DcError, DcErrorCode, DcResult,
    DeleteResult, DirectoryMark, FrameworkGeneratorKind, GeneratedFile, HistoryAction,
    HistorySnapshot, KeyBindingEntry, KeymapConfig, KeymapConflict, LocalHistoryStore,
    ProjectTreeNode, ReplaceSummary, RunConfiguration, ThemeDescriptor, WorkspaceFileEntry,
    WorkspaceLayout, WorkspacePackagesReport, WorkspaceSearchHit, WorkspaceSearchOptions,
    WorkspaceState, WorkspaceWatcher, atomic_write_bytes, builtin_themes, current_app_info,
    find_linked_files, generate_framework_files, load_run_configurations, save_run_configurations,
    scan_workspace_packages, write_generated_files,
};
use dc_diff::{DiffOptions, FullDiffResult, MergeResult, compute_diff, merge_three_way};
use dc_docker::{
    ComposeAction, ComposeProject, ContainerAction, ContainerInfo, ContainerStats, DaemonStatus,
    DockerClient, ImageInfo, NetworkInfo, RegistryConfig, VolumeInfo, discover_compose_projects,
    load_registries, save_registries,
};
use dc_git::{
    BlameLine, BranchRef, CommitDetail, CommitFilter, CommitGraphRow, GitRepo, GitStatusSummary,
    GutterDiffHunk, MergeBranchResult, RemoteInfo, StashEntry, WorktreeInfo,
};
use dc_lsp::{
    DetectedServer, RustRunnableTarget, detect_language_servers_for_trust,
    extract_rust_runnable_targets,
};
use dc_shell::{
    PtyManager, ShellOutputChunk, ShellProfile, ShellSessionInfo, ShellSignal, SpawnShellRequest,
    detect_profiles,
};
use dc_sql::{
    ConnectionConfig, ConnectionTestResult, DatabaseSchema, ExportFormat, QueryResult,
    SqlCancelHandle, SqlDialect, SqlQueryOptions, execute_sql_query,
    export_query_result_for_dialect, format_sql, introspect_sql_schema, load_connections,
    save_connections, test_sql_connection,
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

pub(crate) const PREVIEW_PORT_MIN: u16 = 41730;
pub(crate) const PREVIEW_PORT_MAX: u16 = 41737;

/// Binds a loopback listener for static/live preview servers.
/// When `preferred_port` is `None` or `Some(0)`, picks an available port inside the dedicated
/// CSP-allowlisted preview pool `127.0.0.1:41730..=41737` before falling back to an ephemeral port.
pub(crate) fn bind_preview_listener(
    preferred_port: Option<u16>,
) -> DcResult<std::net::TcpListener> {
    if let Some(port) = preferred_port.filter(|&p| p > 0) {
        if !(PREVIEW_PORT_MIN..=PREVIEW_PORT_MAX).contains(&port) {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "Preview server port {port} is outside the managed loopback pool ({PREVIEW_PORT_MIN}..={PREVIEW_PORT_MAX})"
                ),
            ));
        }
        return std::net::TcpListener::bind(("127.0.0.1", port)).map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to bind local preview server on 127.0.0.1:{port}: {err}"),
            )
        });
    }
    for port in PREVIEW_PORT_MIN..=PREVIEW_PORT_MAX {
        if let Ok(listener) = std::net::TcpListener::bind(("127.0.0.1", port)) {
            return Ok(listener);
        }
    }
    Err(DcError::new(
        DcErrorCode::IoError,
        format!(
            "All managed loopback preview ports ({PREVIEW_PORT_MIN}..={PREVIEW_PORT_MAX}) are currently in use"
        ),
    ))
}

struct ActiveWorkspaceWatcher {
    root: PathBuf,
    _watcher: WorkspaceWatcher,
}

struct ActiveStaticServer {
    root: PathBuf,
    port: u16,
    stop: Arc<AtomicBool>,
    active_preview_ports: Arc<RwLock<BTreeSet<u16>>>,
}

impl Drop for ActiveStaticServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Ok(mut guard) = self.active_preview_ports.write() {
            guard.remove(&self.port);
        }
    }
}

#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct StaticServerInfo {
    pub port: u16,
    pub url: String,
    pub root_dir: String,
}

/// Bounded per-terminal ring buffer `(cwd, recent_lines)` for `@terminal` context mentions.
pub type TerminalOutputRingMap = HashMap<String, (Option<String>, VecDeque<String>)>;

/// Shared native backend state owned by Tauri and accessed with short-lived locks.
pub struct BackendState {
    pub editors: Arc<dc_editor_core::EditorSessionStore>,
    pub derived_hub: Arc<crate::editor_commands::EditorDerivedHub>,
    pub editor_order: Arc<Mutex<Vec<String>>>,
    pub editor_titles: Arc<Mutex<HashMap<String, String>>>,
    pub frecency: Arc<Mutex<dc_editor_core::CompletionFrecencyScorer>>,
    pub pty: Arc<PtyManager>,
    pub recent_terminal_output: Arc<Mutex<TerminalOutputRingMap>>,
    pub last_terminal_session_id: Arc<Mutex<Option<String>>>,
    pub lsp: Arc<dc_lsp::LspOrchestrator>,
    pub debug_registry: DebugSessionRegistry,
    pub test_registry: TestRuntimeRegistry,
    pub sql_registry: SqlRuntimeRegistry,
    pub docker_stream_registry: DockerStreamRegistry,
    pub ai_registry: AiRuntimeRegistry,
    pub session_hub: Arc<crate::session_commands::SessionHubRuntime>,
    pub ide_mcp_server: Arc<dc_mcp::IdeMcpServerManager>,
    pub acp_manager: Arc<dc_acp::AcpSessionManager>,
    pub acp_remote_registry_cache: Arc<Mutex<HashMap<String, dc_acp::AcpAgentDescriptor>>>,
    pub index_registry: IndexRuntimeRegistry,
    pub devtools_registry: DevToolsRuntimeRegistry,
    pub ssh_tunnel_manager: dc_remote::SshTunnelManager,
    pub k8s_runtime_manager: dc_k8s::K8sRuntimeManager,
    pub collab_registry: CollabRuntimeRegistry,
    pub self_profiler: Arc<Mutex<dc_profile::IdeSelfProfiler>>,
    pub http_cookie_jar: dc_http::HttpCookieJar,
    pub has_unsaved_changes: AtomicBool,
    pub allow_close: AtomicBool,
    active_workspace_root: Arc<Mutex<Option<PathBuf>>>,
    pub(crate) active_preview_ports: Arc<RwLock<BTreeSet<u16>>>,
    watcher: Mutex<Option<ActiveWorkspaceWatcher>>,
    static_server: Mutex<Option<ActiveStaticServer>>,
    next_editor_id: AtomicU64,
}

impl Default for BackendState {
    fn default() -> Self {
        let pty = Arc::new(PtyManager::new());
        let lsp = Arc::new(dc_lsp::LspOrchestrator::new());
        crate::debug_test_http_commands::sync_java_debug_bundles_to_lsp(&lsp);
        let debug_registry = DebugSessionRegistry::with_pty(Arc::clone(&pty));
        Self {
            editors: Arc::new(dc_editor_core::EditorSessionStore::new()),
            derived_hub: Arc::new(crate::editor_commands::EditorDerivedHub::default()),
            editor_order: Arc::new(Mutex::new(Vec::new())),
            editor_titles: Arc::new(Mutex::new(HashMap::new())),
            frecency: Arc::new(Mutex::new(
                dc_editor_core::CompletionFrecencyScorer::load_from_dir(&app_config_dir()),
            )),
            pty,
            recent_terminal_output: Arc::new(Mutex::new(HashMap::new())),
            last_terminal_session_id: Arc::new(Mutex::new(None)),
            lsp,
            debug_registry,
            test_registry: TestRuntimeRegistry::default(),
            sql_registry: SqlRuntimeRegistry::default(),
            docker_stream_registry: DockerStreamRegistry::default(),
            ai_registry: AiRuntimeRegistry::default(),
            session_hub: Arc::new(crate::session_commands::SessionHubRuntime::new()),
            ide_mcp_server: Arc::new(dc_mcp::IdeMcpServerManager::new()),
            acp_manager: Arc::new(dc_acp::AcpSessionManager::new()),
            acp_remote_registry_cache: Arc::new(Mutex::new(HashMap::new())),
            index_registry: IndexRuntimeRegistry::default(),
            devtools_registry: DevToolsRuntimeRegistry::default(),
            ssh_tunnel_manager: dc_remote::SshTunnelManager::new(),
            k8s_runtime_manager: dc_k8s::K8sRuntimeManager::new(),
            collab_registry: CollabRuntimeRegistry::default(),
            self_profiler: Arc::new(Mutex::new(dc_profile::IdeSelfProfiler::new())),
            http_cookie_jar: dc_http::new_cookie_jar(),
            has_unsaved_changes: AtomicBool::new(false),
            allow_close: AtomicBool::new(false),
            active_workspace_root: Arc::new(Mutex::new(None)),
            active_preview_ports: Arc::new(RwLock::new(BTreeSet::new())),
            watcher: Mutex::new(None),
            static_server: Mutex::new(None),
            next_editor_id: AtomicU64::new(1),
        }
    }
}

impl BackendState {
    pub fn next_buffer_id(&self) -> String {
        let id = self.next_editor_id.fetch_add(1, Ordering::Relaxed);
        format!("buf-{id}")
    }

    pub fn has_any_unsaved_changes(&self) -> bool {
        if self.has_unsaved_changes.load(Ordering::SeqCst) {
            return true;
        }
        self.editors.has_any_dirty()
    }

    pub fn set_active_workspace_root(&self, root: Option<PathBuf>) {
        if let Ok(mut guard) = self.active_workspace_root.lock() {
            *guard = root.filter(|p| !p.as_os_str().is_empty());
        }
    }

    pub fn active_workspace_root(&self) -> Option<PathBuf> {
        self.active_workspace_root
            .lock()
            .ok()
            .and_then(|guard| guard.clone())
    }

    pub(crate) fn active_workspace_root_handle(&self) -> Arc<Mutex<Option<PathBuf>>> {
        Arc::clone(&self.active_workspace_root)
    }

    pub fn sync_active_workspace_from_state(&self, ws: &WorkspaceState) {
        let active = ws
            .active_project_id
            .as_deref()
            .and_then(|id| ws.open_projects.iter().find(|p| p.id == id))
            .or_else(|| ws.open_projects.first())
            .map(|p| PathBuf::from(&p.root_path));
        self.set_active_workspace_root(active);
        let folders: Vec<PathBuf> = ws
            .open_projects
            .iter()
            .map(|p| PathBuf::from(&p.root_path))
            .collect();
        self.lsp.update_workspace_folders(folders);
    }

    pub fn register_preview_port(&self, port: u16) {
        if port > 0
            && let Ok(mut guard) = self.active_preview_ports.write()
        {
            guard.insert(port);
        }
    }

    pub fn unregister_preview_port(&self, port: u16) {
        if let Ok(mut guard) = self.active_preview_ports.write() {
            guard.remove(&port);
        }
    }

    #[cfg(test)]
    pub fn active_preview_ports_snapshot(&self) -> Vec<u16> {
        self.active_preview_ports
            .read()
            .map(|guard| guard.iter().copied().collect())
            .unwrap_or_default()
    }
}

#[tauri::command]
pub async fn set_unsaved_changes_state(
    has_unsaved: bool,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    state
        .has_unsaved_changes
        .store(has_unsaved, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
pub async fn confirm_close_window(app: AppHandle, state: State<'_, BackendState>) -> DcResult<()> {
    state.allow_close.store(true, Ordering::SeqCst);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.close();
    }
    Ok(())
}

/// Returns the authoritative OS application configuration directory determined strictly in Rust
/// (never supplied by WebView IPC arguments). Under `#[cfg(test)]`, honors `TestTrustDirGuard`.
pub(crate) fn app_config_dir() -> PathBuf {
    crate::trust::trust_store_dir()
}

#[tauri::command]
pub async fn get_app_info() -> DcResult<AppInfo> {
    Ok(current_app_info(tauri::VERSION))
}

#[tauri::command]
pub async fn list_themes() -> DcResult<Vec<ThemeDescriptor>> {
    Ok(builtin_themes())
}

#[tauri::command]
pub async fn load_appearance_settings() -> DcResult<AppearanceSettings> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || dc_core::load_appearance_settings(&dir))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn save_appearance_settings(
    settings: AppearanceSettings,
) -> DcResult<AppearanceSettings> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || dc_core::save_appearance_settings(&dir, settings))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn load_workspace_layout() -> DcResult<WorkspaceLayout> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || dc_core::load_workspace_layout(&dir))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn save_workspace_layout(layout: WorkspaceLayout) -> DcResult<WorkspaceLayout> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || dc_core::save_workspace_layout(&dir, layout))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn load_keymap_config() -> DcResult<KeymapConfig> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || dc_core::load_keymap_config(&dir))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn save_keymap_config(config: KeymapConfig) -> DcResult<KeymapConfig> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || dc_core::save_keymap_config(&dir, config))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn detect_keymap_conflicts(
    bindings: Vec<KeyBindingEntry>,
) -> DcResult<Vec<KeymapConflict>> {
    Ok(dc_core::detect_keymap_conflicts(&bindings))
}

// --- Prompt 004: Workspace, Project Explorer & Local History ---

#[tauri::command]
pub async fn load_workspace_state(backend: State<'_, BackendState>) -> DcResult<WorkspaceState> {
    let dir = app_config_dir();
    let ws = tokio::task::spawn_blocking(move || dc_core::load_workspace_state(&dir))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))??;
    backend.sync_active_workspace_from_state(&ws);
    Ok(ws)
}

#[tauri::command]
pub async fn open_project(
    root_path: String,
    attach: Option<bool>,
    backend: State<'_, BackendState>,
) -> DcResult<WorkspaceState> {
    let dir = app_config_dir();
    let path = PathBuf::from(root_path);
    let attach_mode = attach.unwrap_or(false);
    let ws = tokio::task::spawn_blocking(move || {
        let mut state = dc_core::load_workspace_state(&dir)?;
        if attach_mode {
            dc_core::attach_project(&mut state, &path)?;
        } else {
            dc_core::open_project(&mut state, &path)?;
        }
        dc_core::save_workspace_state(&dir, &state)?;
        Ok(state)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))??;
    backend.sync_active_workspace_from_state(&ws);
    Ok(ws)
}

#[tauri::command]
pub async fn mark_directory(
    project_id: String,
    rel_path: String,
    mark: Option<DirectoryMark>,
) -> DcResult<WorkspaceState> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || {
        let mut state = dc_core::load_workspace_state(&dir)?;
        dc_core::mark_directory(&mut state, &project_id, &rel_path, mark)?;
        dc_core::save_workspace_state(&dir, &state)?;
        Ok(state)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn read_directory_tree(
    project_root: String,
    dir_path: String,
    marks: Option<BTreeMap<String, DirectoryMark>>,
) -> DcResult<Vec<ProjectTreeNode>> {
    let root = PathBuf::from(project_root);
    let target = PathBuf::from(dir_path);
    let mark_map = marks.unwrap_or_default();
    tokio::task::spawn_blocking(move || {
        dc_core::read_directory_tree_node(&root, &target, &mark_map)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn create_fs_entry(
    path: String,
    is_dir: bool,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    let target = PathBuf::from(path);
    let lsp_target = target.clone();
    let history_dir = app_config_dir().join("local-history");
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&target)?;
        if is_dir {
            dc_core::create_directory(&target)
        } else {
            dc_core::create_file(&target, Some(b""))?;
            let store = LocalHistoryStore::new(&history_dir);
            let _ = store.record_snapshot(&target, b"", HistoryAction::Create, None);
            Ok(())
        }
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))??;
    state
        .lsp
        .did_change_watched_files_all(&[dc_lsp::LspFileEvent {
            uri: dc_lsp::path_to_file_uri(&lsp_target),
            change_type: dc_lsp::FileChangeType::Created,
        }]);
    Ok(())
}

#[tauri::command]
pub async fn rename_fs_entry(
    from: String,
    to: String,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    let src = PathBuf::from(from);
    let dst = PathBuf::from(to);
    let lsp_src = src.clone();
    let lsp_dst = dst.clone();
    let history_dir = app_config_dir().join("local-history");
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&src)?;
        require_trusted_workspace(&dst)?;
        let pre_bytes = if src.is_file()
            && std::fs::metadata(&src)
                .map(|m| m.len() <= 2 * 1024 * 1024)
                .unwrap_or(false)
        {
            std::fs::read(&src).ok()
        } else {
            None
        };
        dc_core::rename_entry(&src, &dst)?;
        if let Some(bytes) = pre_bytes {
            let store = LocalHistoryStore::new(&history_dir);
            let old_name = src
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let _ = store.record_snapshot(
                &dst,
                &bytes,
                HistoryAction::Rename,
                Some(format!("Renamed from {old_name}")),
            );
        }
        Ok(())
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))??;
    state.lsp.did_change_watched_files_all(&[
        dc_lsp::LspFileEvent {
            uri: dc_lsp::path_to_file_uri(&lsp_src),
            change_type: dc_lsp::FileChangeType::Deleted,
        },
        dc_lsp::LspFileEvent {
            uri: dc_lsp::path_to_file_uri(&lsp_dst),
            change_type: dc_lsp::FileChangeType::Created,
        },
    ]);
    Ok(())
}

#[tauri::command]
pub async fn delete_fs_entry(
    path: String,
    workspace_root: String,
    permanent: bool,
    state: State<'_, BackendState>,
) -> DcResult<DeleteResult> {
    let target = PathBuf::from(path);
    let lsp_target = target.clone();
    let root = PathBuf::from(workspace_root);
    let history_dir = app_config_dir().join("local-history");
    let res = tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&root)?;
        let confined_target = dc_core::resolve_confined_path(&root, &target)?;
        if confined_target.is_file()
            && std::fs::metadata(&confined_target)
                .map(|m| m.len() <= 2 * 1024 * 1024)
                .unwrap_or(false)
            && let Ok(bytes) = std::fs::read(&confined_target)
        {
            let store = LocalHistoryStore::new(&history_dir);
            let _ = store.record_snapshot(
                &confined_target,
                &bytes,
                HistoryAction::Delete,
                Some("Deleted file".to_string()),
            );
        }
        dc_core::delete_entry(&confined_target, permanent, Some(&root))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))??;
    state
        .lsp
        .did_change_watched_files_all(&[dc_lsp::LspFileEvent {
            uri: dc_lsp::path_to_file_uri(&lsp_target),
            change_type: dc_lsp::FileChangeType::Deleted,
        }]);
    Ok(res)
}

#[tauri::command]
pub async fn list_local_history(file_path: String) -> DcResult<Vec<HistorySnapshot>> {
    let dir = app_config_dir().join("local-history");
    let path = PathBuf::from(file_path);
    tokio::task::spawn_blocking(move || {
        let store = LocalHistoryStore::new(&dir);
        store.list_snapshots(&path)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn list_project_local_history(
    project_root: String,
    limit: Option<usize>,
) -> DcResult<Vec<HistorySnapshot>> {
    let dir = app_config_dir().join("local-history");
    let root = PathBuf::from(project_root);
    tokio::task::spawn_blocking(move || {
        let store = LocalHistoryStore::new(&dir);
        store.list_project_snapshots(&root, limit.or(Some(500)))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn search_local_history(
    scope_path: String,
    query: String,
    is_project_scope: bool,
    limit: Option<usize>,
) -> DcResult<Vec<HistorySnapshot>> {
    let dir = app_config_dir().join("local-history");
    let scope = PathBuf::from(scope_path);
    tokio::task::spawn_blocking(move || {
        let store = LocalHistoryStore::new(&dir);
        store.search_snapshots(&scope, &query, is_project_scope, limit.or(Some(500)))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn record_local_history_snapshot(
    file_path: String,
    content: String,
    action: Option<HistoryAction>,
    label: Option<String>,
) -> DcResult<HistorySnapshot> {
    let dir = app_config_dir().join("local-history");
    let path = PathBuf::from(file_path);
    let act = action.unwrap_or(HistoryAction::Save);
    tokio::task::spawn_blocking(move || {
        let store = LocalHistoryStore::new(&dir);
        store.record_snapshot(&path, content.as_bytes(), act, label)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn restore_local_history(
    snapshot_id: String,
    target_path: String,
) -> DcResult<HistorySnapshot> {
    let dir = app_config_dir().join("local-history");
    let target = PathBuf::from(target_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&target)?;
        let store = LocalHistoryStore::new(&dir);
        store.restore_snapshot_with_backup(&snapshot_id, &target)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

// --- Prompt 005/006/049: Super-Editor commands moved to `editor_commands.rs` ---

// --- Prompt 008: Workspace Search, Replace & Bookmarks ---

#[tauri::command]
pub async fn workspace_search(
    root: String,
    options: WorkspaceSearchOptions,
    on_hit: Channel<WorkspaceSearchHit>,
) -> DcResult<usize> {
    let root_path = PathBuf::from(root);
    tokio::task::spawn_blocking(move || {
        let stats = dc_core::search_workspace(&root_path, &options, None, |hit| {
            let _ = on_hit.send(hit);
        })?;
        Ok(stats.total_hits)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn workspace_replace_in_files(
    root: String,
    options: WorkspaceSearchOptions,
    replacement: String,
    selected_files: Option<Vec<String>>,
) -> DcResult<ReplaceSummary> {
    let root_path = PathBuf::from(root);
    let history_dir = app_config_dir().join("local-history");
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&root_path)?;
        let history = LocalHistoryStore::new(&history_dir);
        dc_core::replace_in_files(
            &root_path,
            &options,
            &replacement,
            selected_files.as_deref(),
            Some(&history),
            None,
        )
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn list_workspace_files(
    root: String,
    query: String,
    limit: Option<usize>,
) -> DcResult<Vec<WorkspaceFileEntry>> {
    let root_path = PathBuf::from(root);
    tokio::task::spawn_blocking(move || {
        dc_core::list_workspace_files(&root_path, &query, limit.unwrap_or(100))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn list_bookmarks() -> DcResult<Vec<BookmarkEntry>> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || BookmarkStore::new(&dir).list_bookmarks())
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn toggle_bookmark(
    file_path: String,
    line: usize,
    description: Option<String>,
) -> DcResult<Option<BookmarkEntry>> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || {
        BookmarkStore::new(&dir).toggle_bookmark(&file_path, line, description)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

// --- Prompt 010: File-Compare & 3-Way Merge ---

#[tauri::command]
pub async fn diff_compute(
    left: String,
    right: String,
    options: Option<DiffOptions>,
) -> DcResult<FullDiffResult> {
    tokio::task::spawn_blocking(move || compute_diff(&left, &right, &options.unwrap_or_default()))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))
}

#[tauri::command]
pub async fn diff_merge_three_way(
    base: String,
    left: String,
    right: String,
) -> DcResult<MergeResult> {
    tokio::task::spawn_blocking(move || merge_three_way(&base, &left, &right))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))
}

// --- Prompt 015: Docker & Registry Explorer ---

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
pub async fn git_status(repo_path: String) -> DcResult<GitStatusSummary> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).status()
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_log_graph(
    repo_path: String,
    filter: Option<CommitFilter>,
) -> DcResult<Vec<CommitGraphRow>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).log_commits(&filter.unwrap_or_default())
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_branches(repo_path: String) -> DcResult<Vec<BranchRef>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).list_branches_and_tags()
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_commit_detail(repo_path: String, hash: String) -> DcResult<CommitDetail> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).commit_detail(&hash)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_worktrees(repo_path: String) -> DcResult<Vec<WorktreeInfo>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).list_worktrees()
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

// --- Prompt 012: npm/pnpm & Frameworks ---

#[tauri::command]
pub async fn workspace_scan_packages(workspace_root: String) -> DcResult<WorkspacePackagesReport> {
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || scan_workspace_packages(&root))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn framework_generate_preview(
    kind: FrameworkGeneratorKind,
    name: String,
    target_dir: String,
) -> DcResult<Vec<GeneratedFile>> {
    tokio::task::spawn_blocking(move || generate_framework_files(kind, &name, &target_dir))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

// --- Prompt 013: LSP JS/TS & Rust ---

#[tauri::command]
pub async fn lsp_detect_servers(workspace_root: String) -> DcResult<Vec<DetectedServer>> {
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || {
        let trusted = is_workspace_trusted(&root);
        detect_language_servers_for_trust(&root, trusted)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))
}

#[tauri::command]
pub async fn lsp_extract_rust_runnables(source: String) -> DcResult<Vec<RustRunnableTarget>> {
    Ok(extract_rust_runnable_targets(&source))
}

// --- Prompt 014: SQL & Database Studio ---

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
pub async fn ai_load_mcp_servers() -> DcResult<Vec<McpServerConfig>> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || load_mcp_servers(&dir))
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
    require_trusted_workspace_or_active(resolved_cwd_str.as_deref(), &state)?;
    if let Some(cwd_str) = resolved_cwd_str {
        request.cwd = Some(cwd_str);
    }

    let pty = Arc::clone(&state.pty);
    let term_buf = Arc::clone(&state.recent_terminal_output);
    let last_sid = Arc::clone(&state.last_terminal_session_id);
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
    let pty = Arc::clone(&state.pty);
    tokio::task::spawn_blocking(move || pty.close_session(&session_id))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

// --- Native OS Dialogs, Direct File I/O & Extended Live IPC ---

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitFileDiffPairDto {
    pub path: String,
    pub left_label: String,
    pub right_label: String,
    pub left_content: String,
    pub right_content: String,
}

#[tauri::command]
pub async fn pick_folder_dialog(
    app: AppHandle,
    title: Option<String>,
    default_path: Option<String>,
) -> DcResult<Option<String>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut builder = app.dialog().file();
    if let Some(t) = title.filter(|s| !s.trim().is_empty()) {
        builder = builder.set_title(t);
    }
    if let Some(dir) = default_path.filter(|s| !s.trim().is_empty()) {
        builder = builder.set_directory(PathBuf::from(dir));
    }
    builder.pick_folder(move |picked| {
        let path_str = picked
            .and_then(|p| p.into_path().ok())
            .map(|p| p.to_string_lossy().into_owned());
        let _ = tx.send(path_str);
    });
    rx.await.map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("folder dialog cancelled: {err}"),
        )
    })
}

#[tauri::command]
pub async fn pick_file_dialog(
    app: AppHandle,
    title: Option<String>,
    default_path: Option<String>,
) -> DcResult<Option<String>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut builder = app.dialog().file();
    if let Some(t) = title.filter(|s| !s.trim().is_empty()) {
        builder = builder.set_title(t);
    }
    if let Some(dir) = default_path.filter(|s| !s.trim().is_empty()) {
        builder = builder.set_directory(PathBuf::from(dir));
    }
    builder.pick_file(move |picked| {
        let path_str = picked
            .and_then(|p| p.into_path().ok())
            .map(|p| p.to_string_lossy().into_owned());
        let _ = tx.send(path_str);
    });
    rx.await.map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("file dialog cancelled: {err}"),
        )
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SafeTextFileRead {
    pub path: String,
    pub content: String,
    pub truncated: bool,
    pub read_only: bool,
    pub is_binary: bool,
    pub byte_len: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

const MAX_DIRECT_READ_BYTES: u64 = 16 * 1024 * 1024;
const LARGE_FILE_PREVIEW_BYTES: usize = 2 * 1024 * 1024;

#[tauri::command]
pub async fn read_text_file(path: String) -> DcResult<String> {
    let file_path = PathBuf::from(path);
    tokio::task::spawn_blocking(move || {
        let meta = std::fs::metadata(&file_path).map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to stat {}: {err}", file_path.display()),
            )
        })?;
        if meta.len() > MAX_DIRECT_READ_BYTES {
            return Err(DcError::with_path(
                DcErrorCode::InvalidInput,
                format!(
                    "File size ({} bytes) exceeds 16 MB direct-read limit; use read_text_file_safe or streaming editor to prevent data loss",
                    meta.len()
                ),
                &file_path,
            ));
        }
        let bytes = std::fs::read(&file_path).map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to read {}: {err}", file_path.display()),
            )
        })?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

/// Reads a local image (size-capped, content-sniffed) for inline Markdown / HTML previews.
#[tauri::command]
pub async fn read_preview_image(path: String) -> DcResult<dc_core::PreviewImage> {
    let file_path = PathBuf::from(path);
    tokio::task::spawn_blocking(move || dc_core::read_preview_image(&file_path))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

/// Reads a local image file (content-sniffed, up to 32 MiB) for the editor image viewer.
#[tauri::command]
pub async fn read_image_file(path: String) -> DcResult<dc_core::PreviewImage> {
    let file_path = PathBuf::from(path);
    tokio::task::spawn_blocking(move || dc_core::read_image_file(&file_path))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn read_text_file_safe(path: String) -> DcResult<SafeTextFileRead> {
    let file_path = PathBuf::from(path);
    tokio::task::spawn_blocking(move || {
        let meta = std::fs::metadata(&file_path).map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to stat {}: {err}", file_path.display()),
            )
        })?;
        if !meta.is_file() {
            return Err(DcError::with_path(
                DcErrorCode::InvalidPath,
                "Path is not a regular file",
                &file_path,
            ));
        }
        let byte_len = meta.len();
        if byte_len > MAX_DIRECT_READ_BYTES {
            let preview = dc_core::read_text_preview(&file_path, Some(LARGE_FILE_PREVIEW_BYTES))?;
            let size_mb = byte_len as f64 / (1024.0 * 1024.0);
            return Ok(SafeTextFileRead {
                path: preview.path,
                content: preview.content,
                truncated: true,
                read_only: true,
                is_binary: preview.is_binary,
                byte_len,
                warning: Some(format!(
                    "Large file ({size_mb:.1} MB > 16 MB) opened as a 2 MB read-only preview to prevent accidental truncation on save."
                )),
            });
        }
        let bytes = std::fs::read(&file_path).map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to read {}: {err}", file_path.display()),
            )
        })?;
        let is_binary = bytes.iter().take(8192).any(|&b| b == 0);
        let content = if is_binary {
            String::new()
        } else {
            String::from_utf8_lossy(&bytes).into_owned()
        };
        Ok(SafeTextFileRead {
            path: file_path.to_string_lossy().into_owned(),
            content,
            truncated: false,
            read_only: is_binary,
            is_binary,
            byte_len,
            warning: if is_binary {
                Some("Binary file detected; opened in read-only mode.".to_string())
            } else {
                None
            },
        })
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn write_text_file(
    path: String,
    content: String,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    let file_path = PathBuf::from(path);
    let lsp_path = file_path.clone();
    let history_dir = app_config_dir().join("local-history");
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&file_path)?;
        let bytes = content.as_bytes();
        atomic_write_bytes(&file_path, bytes)?;
        let store = LocalHistoryStore::new(&history_dir);
        let _ = store.record_snapshot(&file_path, bytes, HistoryAction::Save, None);
        Ok(())
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))??;
    state
        .lsp
        .did_change_watched_files_all(&[dc_lsp::LspFileEvent {
            uri: dc_lsp::path_to_file_uri(&lsp_path),
            change_type: dc_lsp::FileChangeType::Changed,
        }]);
    Ok(())
}

#[tauri::command]
pub async fn close_project(
    project_id: String,
    backend: State<'_, BackendState>,
) -> DcResult<WorkspaceState> {
    let dir = app_config_dir();
    let ws = tokio::task::spawn_blocking(move || {
        let mut state = dc_core::load_workspace_state(&dir)?;
        dc_core::close_project(&mut state, &project_id)?;
        dc_core::save_workspace_state(&dir, &state)?;
        Ok(state)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))??;
    backend.sync_active_workspace_from_state(&ws);
    Ok(ws)
}

#[tauri::command]
pub async fn close_other_projects(
    keep_project_id: String,
    backend: State<'_, BackendState>,
) -> DcResult<WorkspaceState> {
    let dir = app_config_dir();
    let ws = tokio::task::spawn_blocking(move || {
        let mut state = dc_core::load_workspace_state(&dir)?;
        dc_core::close_other_projects(&mut state, &keep_project_id)?;
        dc_core::save_workspace_state(&dir, &state)?;
        Ok(state)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))??;
    backend.sync_active_workspace_from_state(&ws);
    Ok(ws)
}

#[tauri::command]
pub async fn close_all_projects(backend: State<'_, BackendState>) -> DcResult<WorkspaceState> {
    let dir = app_config_dir();
    let ws = tokio::task::spawn_blocking(move || {
        let mut state = dc_core::load_workspace_state(&dir)?;
        dc_core::close_all_projects(&mut state);
        dc_core::save_workspace_state(&dir, &state)?;
        Ok(state)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))??;
    backend.sync_active_workspace_from_state(&ws);
    Ok(ws)
}

#[tauri::command]
pub async fn rename_project(project_id: String, new_name: String) -> DcResult<WorkspaceState> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || {
        let mut state = dc_core::load_workspace_state(&dir)?;
        dc_core::rename_project(&mut state, &project_id, &new_name)?;
        dc_core::save_workspace_state(&dir, &state)?;
        Ok(state)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn copy_fs_entry(
    from: String,
    to: String,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    let src = PathBuf::from(from);
    let dst = PathBuf::from(to);
    let lsp_dst = dst.clone();
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&dst)?;
        dc_core::copy_entry(&src, &dst)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))??;
    state
        .lsp
        .did_change_watched_files_all(&[dc_lsp::LspFileEvent {
            uri: dc_lsp::path_to_file_uri(&lsp_dst),
            change_type: dc_lsp::FileChangeType::Created,
        }]);
    Ok(())
}

#[tauri::command]
pub async fn move_fs_entry(
    from: String,
    to: String,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    let src = PathBuf::from(from);
    let dst = PathBuf::from(to);
    let lsp_src = src.clone();
    let lsp_dst = dst.clone();
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&src)?;
        require_trusted_workspace(&dst)?;
        dc_core::move_entry(&src, &dst)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))??;
    state.lsp.did_change_watched_files_all(&[
        dc_lsp::LspFileEvent {
            uri: dc_lsp::path_to_file_uri(&lsp_src),
            change_type: dc_lsp::FileChangeType::Deleted,
        },
        dc_lsp::LspFileEvent {
            uri: dc_lsp::path_to_file_uri(&lsp_dst),
            change_type: dc_lsp::FileChangeType::Created,
        },
    ]);
    Ok(())
}

#[tauri::command]
pub async fn read_history_snapshot(snapshot_id: String) -> DcResult<String> {
    let dir = app_config_dir().join("local-history");
    tokio::task::spawn_blocking(move || {
        let store = LocalHistoryStore::new(&dir);
        let bytes = store.read_snapshot_content(&snapshot_id)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn reveal_in_os_file_manager(
    path: String,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    require_trusted_workspace_or_active(Some(&path), &state)?;
    let target = PathBuf::from(path);
    tokio::task::spawn_blocking(move || reveal_path_native(&target))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

pub(crate) fn validate_associated_app_path(path: &str) -> DcResult<PathBuf> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Path must not be empty",
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Path must not contain control characters",
        ));
    }
    let target = PathBuf::from(trimmed);
    if !target.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Target path does not exist",
            &target,
        ));
    }
    Ok(target)
}

#[tauri::command]
pub async fn open_in_associated_app(path: String) -> DcResult<()> {
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(std::path::Path::new(path.trim()))?;
        let target = validate_associated_app_path(&path)?;
        open_associated_path_native(&target)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[cfg(target_os = "macos")]
fn open_associated_path_native(path: &std::path::Path) -> DcResult<()> {
    std::process::Command::new("open")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to open path in associated application: {err}"),
            )
        })
}

#[cfg(target_os = "windows")]
fn open_associated_path_native(path: &std::path::Path) -> DcResult<()> {
    std::process::Command::new("rundll32")
        .arg("url.dll,FileProtocolHandler")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to open path in associated application: {err}"),
            )
        })
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_associated_path_native(path: &std::path::Path) -> DcResult<()> {
    std::process::Command::new("xdg-open")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to open path in associated application: {err}"),
            )
        })
}

#[cfg(target_os = "macos")]
fn reveal_path_native(path: &std::path::Path) -> DcResult<()> {
    let mut cmd = std::process::Command::new("open");
    if path.is_file() {
        cmd.arg("-R");
    }
    cmd.arg(path);
    cmd.spawn().map(|_| ()).map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed to reveal path: {err}"),
        )
    })
}

#[cfg(target_os = "windows")]
fn reveal_path_native(path: &std::path::Path) -> DcResult<()> {
    let mut cmd = std::process::Command::new("explorer");
    if path.is_file() {
        cmd.arg(format!("/select,{}", path.display()));
    } else {
        cmd.arg(path);
    }
    cmd.spawn().map(|_| ()).map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed to reveal path: {err}"),
        )
    })
}

#[cfg(all(unix, not(target_os = "macos")))]
fn reveal_path_native(path: &std::path::Path) -> DcResult<()> {
    let dir = if path.is_file() {
        path.parent().unwrap_or(path)
    } else {
        path
    };
    std::process::Command::new("xdg-open")
        .arg(dir)
        .spawn()
        .map(|_| ())
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to reveal path: {err}"),
            )
        })
}

pub(crate) fn validate_external_url(url: &str) -> DcResult<String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "URL must not be empty",
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "URL must not contain control characters",
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Only http:// and https:// URLs can be opened in the browser",
        ));
    }
    Ok(trimmed.to_string())
}

#[tauri::command]
pub async fn open_external_url(url: String, state: State<'_, BackendState>) -> DcResult<()> {
    require_trusted_workspace_or_active(None, &state)?;
    let validated = validate_external_url(&url)?;
    tokio::task::spawn_blocking(move || open_url_native(&validated))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn watch_workspace_files(
    app: AppHandle,
    state: State<'_, BackendState>,
    root_path: String,
) -> DcResult<()> {
    let target = PathBuf::from(root_path.trim());
    if !target.exists() || !target.is_dir() {
        return Ok(());
    }
    state.set_active_workspace_root(Some(target.clone()));
    if state.lsp.workspace_folders().is_empty() {
        state.lsp.update_workspace_folders(vec![target.clone()]);
    }

    {
        let guard = state
            .watcher
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "watcher lock poisoned"))?;
        if guard.as_ref().is_some_and(|active| active.root == target) {
            return Ok(());
        }
    }

    let watch_root = target.clone();
    let (watcher, rx) = tokio::task::spawn_blocking(move || {
        WorkspaceWatcher::new(&watch_root, std::time::Duration::from_millis(200))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))??;

    {
        let mut guard = state
            .watcher
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "watcher lock poisoned"))?;
        *guard = Some(ActiveWorkspaceWatcher {
            root: target,
            _watcher: watcher,
        });
    }

    let lsp = Arc::clone(&state.lsp);
    std::thread::spawn(move || {
        while let Ok(batch) = rx.recv() {
            if !batch.is_empty() {
                let lsp_events: Vec<dc_lsp::LspFileEvent> = batch
                    .iter()
                    .map(|ev| dc_lsp::LspFileEvent {
                        uri: dc_lsp::path_to_file_uri(std::path::Path::new(&ev.path)),
                        change_type: match ev.kind {
                            dc_core::FsChangeKind::Created => dc_lsp::FileChangeType::Created,
                            dc_core::FsChangeKind::Removed => dc_lsp::FileChangeType::Deleted,
                            dc_core::FsChangeKind::Modified | dc_core::FsChangeKind::Renamed => {
                                dc_lsp::FileChangeType::Changed
                            }
                        },
                    })
                    .collect();
                lsp.did_change_watched_files_all(&lsp_events);
                let _ = app.emit("dc://file-changed", &batch);
            }
        }
    });

    Ok(())
}

fn content_type_for_path(path: &std::path::Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js" | "mjs") => "application/javascript; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        Some("wasm") => "application/wasm",
        Some("txt" | "md") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn decode_url_path(raw: &str) -> String {
    let without_query = raw.split(['?', '#']).next().unwrap_or("/");
    let bytes = without_query.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn handle_static_http_client(mut stream: std::net::TcpStream, canonical_root: &std::path::Path) {
    use std::io::{Read, Write};

    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
    let mut buf = [0u8; 4096];
    let n = match stream.read(&mut buf) {
        Ok(n) if n > 0 => n,
        _ => return,
    };
    let req = String::from_utf8_lossy(&buf[..n]);
    let first_line = req.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_target = parts.next().unwrap_or("/");
    if method != "GET" && method != "HEAD" {
        let _ = stream.write_all(
            b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
        return;
    }

    let decoded = decode_url_path(raw_target);
    let rel = decoded.trim_start_matches('/');
    let mut candidate = if rel.is_empty() {
        canonical_root.join("index.html")
    } else {
        canonical_root.join(rel)
    };
    if candidate.is_dir() {
        candidate = candidate.join("index.html");
    }

    let Ok(canonical_file) = std::fs::canonicalize(&candidate) else {
        let _ = stream.write_all(
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\nNot Found",
        );
        return;
    };
    if !canonical_file.starts_with(canonical_root) || !canonical_file.is_file() {
        let _ = stream.write_all(
            b"HTTP/1.1 403 Forbidden\r\nContent-Length: 9\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\nForbidden",
        );
        return;
    }

    let Ok(body) = std::fs::read(&canonical_file) else {
        let _ = stream.write_all(
            b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
        return;
    };
    let mime = content_type_for_path(&canonical_file);
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    if method == "GET" {
        let _ = stream.write_all(&body);
    }
}

fn spawn_static_server(
    root_dir: &std::path::Path,
    active_preview_ports: Arc<RwLock<BTreeSet<u16>>>,
) -> DcResult<ActiveStaticServer> {
    if !root_dir.exists() || !root_dir.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Static web server root must be an existing directory",
            root_dir,
        ));
    }
    let canonical_root = std::fs::canonicalize(root_dir).map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed to resolve web server root: {err}"),
        )
    })?;
    let listener = bind_preview_listener(None)?;
    let port = listener
        .local_addr()
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to read local web server address: {err}"),
            )
        })?
        .port();
    listener.set_nonblocking(true).map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed to configure local web server socket: {err}"),
        )
    })?;

    if let Ok(mut guard) = active_preview_ports.write() {
        guard.insert(port);
    }

    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop);
    let thread_root = canonical_root.clone();
    std::thread::spawn(move || {
        while !thread_stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    // On macOS/BSD an accepted socket inherits the listener's non-blocking
                    // flag, so a read can fail with WouldBlock before the request arrives.
                    if stream.set_nonblocking(false).is_err() {
                        continue;
                    }
                    let root = thread_root.clone();
                    std::thread::spawn(move || handle_static_http_client(stream, &root));
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
                Err(_) => break,
            }
        }
    });

    Ok(ActiveStaticServer {
        root: canonical_root,
        port,
        stop,
        active_preview_ports,
    })
}

#[tauri::command]
pub async fn start_static_web_server(
    state: State<'_, BackendState>,
    root_dir: String,
    entry_file: String,
) -> DcResult<StaticServerInfo> {
    let target_root = PathBuf::from(root_dir.trim());
    let canonical_target = tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&target_root)?;
        if !target_root.exists() || !target_root.is_dir() {
            return Err(DcError::with_path(
                DcErrorCode::InvalidPath,
                "Static web server root must be an existing directory",
                &target_root,
            ));
        }
        std::fs::canonicalize(&target_root).map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to resolve web server root: {err}"),
            )
        })
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))??;

    let clean_entry = entry_file.trim().trim_start_matches('/').to_string();
    {
        let guard = state
            .static_server
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "static server lock poisoned"))?;
        if let Some(active) = guard.as_ref()
            && active.root == canonical_target
        {
            let url = if clean_entry.is_empty() {
                format!("http://127.0.0.1:{}/", active.port)
            } else {
                format!("http://127.0.0.1:{}/{clean_entry}", active.port)
            };
            return Ok(StaticServerInfo {
                port: active.port,
                url,
                root_dir: active.root.to_string_lossy().into_owned(),
            });
        }
    }

    let spawn_root = canonical_target.clone();
    let preview_ports = Arc::clone(&state.active_preview_ports);
    let active =
        tokio::task::spawn_blocking(move || spawn_static_server(&spawn_root, preview_ports))
            .await
            .map_err(|err| {
                DcError::new(DcErrorCode::Internal, format!("task join error: {err}"))
            })??;
    let port = active.port;
    let root_str = active.root.to_string_lossy().into_owned();

    {
        let mut guard = state
            .static_server
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "static server lock poisoned"))?;
        *guard = Some(active);
    }

    let url = if clean_entry.is_empty() {
        format!("http://127.0.0.1:{port}/")
    } else {
        format!("http://127.0.0.1:{port}/{clean_entry}")
    };
    Ok(StaticServerInfo {
        port,
        url,
        root_dir: root_str,
    })
}

#[cfg(target_os = "macos")]
fn open_url_native(url: &str) -> DcResult<()> {
    std::process::Command::new("open")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|err| DcError::new(DcErrorCode::IoError, format!("Failed to open URL: {err}")))
}

#[cfg(target_os = "windows")]
fn open_url_native(url: &str) -> DcResult<()> {
    std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn()
        .map(|_| ())
        .map_err(|err| DcError::new(DcErrorCode::IoError, format!("Failed to open URL: {err}")))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_url_native(url: &str) -> DcResult<()> {
    std::process::Command::new("xdg-open")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|err| DcError::new(DcErrorCode::IoError, format!("Failed to open URL: {err}")))
}

#[tauri::command]
pub async fn load_ide_settings_doc() -> DcResult<Option<String>> {
    let file = app_config_dir().join("ide_settings.json");
    tokio::task::spawn_blocking(move || {
        if !file.exists() {
            return Ok(None);
        }
        let raw = std::fs::read_to_string(&file).map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to read ide_settings.json: {err}"),
            )
        })?;
        Ok(Some(raw))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn save_ide_settings_doc(settings_json: String) -> DcResult<()> {
    let file = app_config_dir().join("ide_settings.json");
    tokio::task::spawn_blocking(move || atomic_write_bytes(&file, settings_json.as_bytes()))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn set_bookmark_mnemonic(
    bookmark_id: String,
    mnemonic: Option<String>,
) -> DcResult<BookmarkEntry> {
    let dir = app_config_dir();
    let ch = mnemonic.and_then(|s| s.chars().next());
    tokio::task::spawn_blocking(move || BookmarkStore::new(&dir).set_mnemonic(&bookmark_id, ch))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn remove_bookmark(bookmark_id: String) -> DcResult<bool> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || BookmarkStore::new(&dir).remove_bookmark(&bookmark_id))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_checkout_branch(repo_path: String, name: String) -> DcResult<()> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).checkout_branch(&name)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_create_branch(
    repo_path: String,
    name: String,
    start_point: Option<String>,
    checkout: Option<bool>,
) -> DcResult<()> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).create_branch(&name, start_point.as_deref(), checkout.unwrap_or(true))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_delete_branch(
    repo_path: String,
    name: String,
    force: Option<bool>,
) -> DcResult<()> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).delete_branch(&name, force.unwrap_or(false))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_merge_branch(repo_path: String, branch: String) -> DcResult<MergeBranchResult> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).merge_branch(&branch)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_stage_file(repo_path: String, file_path: String) -> DcResult<()> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).stage_file(&file_path)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_unstage_file(repo_path: String, file_path: String) -> DcResult<()> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).unstage_file(&file_path)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_commit(
    repo_path: String,
    message: String,
    amend: Option<bool>,
    sign: Option<bool>,
) -> DcResult<String> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).commit_with_options(
            &message,
            amend.unwrap_or(false),
            sign.unwrap_or(false),
        )
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_add_worktree(
    repo_path: String,
    worktree_path: String,
    branch: String,
    create_branch: bool,
) -> DcResult<WorktreeInfo> {
    let path = PathBuf::from(repo_path);
    let wt = PathBuf::from(worktree_path);
    tokio::task::spawn_blocking(move || {
        let wt_resolved = if wt.is_absolute() { wt } else { path.join(&wt) };
        require_trusted_workspace(&path)?;
        require_trusted_workspace(&wt_resolved)?;
        GitRepo::new(path).add_worktree(&wt_resolved, &branch, create_branch)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_remove_worktree(
    repo_path: String,
    worktree_path: String,
    force: Option<bool>,
) -> DcResult<()> {
    let path = PathBuf::from(repo_path);
    let wt = PathBuf::from(worktree_path);
    tokio::task::spawn_blocking(move || {
        let wt_resolved = if wt.is_absolute() { wt } else { path.join(&wt) };
        require_trusted_workspace(&path)?;
        require_trusted_workspace(&wt_resolved)?;
        GitRepo::new(path).remove_worktree(&wt_resolved, force.unwrap_or(false))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_stash_push(
    repo_path: String,
    message: Option<String>,
    include_untracked: Option<bool>,
) -> DcResult<()> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).stash_push(message.as_deref(), include_untracked.unwrap_or(false))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_stash_list(repo_path: String) -> DcResult<Vec<StashEntry>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).stash_list()
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_stash_pop(repo_path: String, index: usize) -> DcResult<()> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).stash_pop(index)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_create_patch(
    repo_path: String,
    commit_or_range: Option<String>,
) -> DcResult<String> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).create_patch(commit_or_range.as_deref())
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_blame_file(
    repo_path: String,
    file_path: String,
    revision: Option<String>,
) -> DcResult<Vec<BlameLine>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).blame_file(&file_path, revision.as_deref())
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_file_history(
    repo_path: String,
    file_path: String,
    limit: Option<usize>,
    branch: Option<String>,
    start_line: Option<usize>,
    end_line: Option<usize>,
) -> DcResult<Vec<CommitGraphRow>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).file_history_with_options(
            &file_path,
            branch.as_deref(),
            start_line,
            end_line,
            limit,
        )
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_gutter_diff_hunks(
    repo_path: String,
    file_path: String,
) -> DcResult<Vec<GutterDiffHunk>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).gutter_diff_hunks(&file_path)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_list_remotes(repo_path: String) -> DcResult<Vec<RemoteInfo>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&path)?;
        GitRepo::new(path).list_remotes()
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_file_diff_pair(
    repo_path: String,
    file_path: String,
    commit_hash: Option<String>,
    base_commit_hash: Option<String>,
    compare_with_local: Option<bool>,
) -> DcResult<GitFileDiffPairDto> {
    let root = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&root)?;
        let repo = GitRepo::new(&root);
        if let Some(hash) = commit_hash {
            let short: String = hash.chars().take(8).collect();
            if compare_with_local.unwrap_or(false) {
                let (left_content, right_content) =
                    repo.compare_file_revisions(&file_path, &hash, None)?;
                return Ok(GitFileDiffPairDto {
                    path: file_path.clone(),
                    left_label: format!("{short} {file_path}"),
                    right_label: format!("{file_path} (Current)"),
                    left_content,
                    right_content,
                });
            }
            if let Some(base) = base_commit_hash
                .as_deref()
                .map(str::trim)
                .filter(|b| !b.is_empty())
            {
                let base_short: String = base.chars().take(8).collect();
                let (left_content, right_content) =
                    repo.compare_file_revisions(&file_path, base, Some(&hash))?;
                return Ok(GitFileDiffPairDto {
                    path: file_path.clone(),
                    left_label: format!("{base_short} {file_path}"),
                    right_label: format!("{short} {file_path}"),
                    left_content,
                    right_content,
                });
            }
            let (left_content, right_content) =
                repo.compare_file_revisions(&file_path, &format!("{hash}^"), Some(&hash))?;
            Ok(GitFileDiffPairDto {
                path: file_path.clone(),
                left_label: format!("{short}^ {file_path}"),
                right_label: format!("{short} {file_path}"),
                left_content,
                right_content,
            })
        } else {
            let (left_content, right_content) =
                repo.compare_file_revisions(&file_path, "HEAD", None)?;
            Ok(GitFileDiffPairDto {
                path: file_path.clone(),
                left_label: format!("{file_path} (HEAD)"),
                right_label: format!("{file_path} (Working Tree)"),
                left_content,
                right_content,
            })
        }
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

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

#[tauri::command]
pub async fn workspace_load_run_configs(workspace_root: String) -> DcResult<Vec<RunConfiguration>> {
    let path = PathBuf::from(workspace_root)
        .join(".dev-commander")
        .join("run-configs.json");
    tokio::task::spawn_blocking(move || load_run_configurations(&path))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn workspace_save_run_configs(
    workspace_root: String,
    configs: Vec<RunConfiguration>,
) -> DcResult<()> {
    let root = PathBuf::from(&workspace_root);
    let path = root.join(".dev-commander").join("run-configs.json");
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&root)?;
        save_run_configurations(&path, &configs)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn framework_write_generated_files(
    workspace_root: String,
    kind: FrameworkGeneratorKind,
    name: String,
    target_dir: String,
) -> DcResult<Vec<GeneratedFile>> {
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&root)?;
        let files = generate_framework_files(kind, &name, &target_dir)?;
        write_generated_files(&root, &files)?;
        Ok(files)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn workspace_find_linked_files(file_path: String) -> DcResult<Vec<String>> {
    let path = PathBuf::from(file_path);
    tokio::task::spawn_blocking(move || find_linked_files(&path))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[tokio::test]
    async fn app_info_and_themes_commands_return_data() {
        let info = get_app_info().await.expect("get_app_info");
        assert_eq!(info.name, "Dev Commander");

        let themes = list_themes().await.expect("list_themes");
        assert_eq!(themes.len(), 25);
        assert!(themes.iter().any(|t| t.id == "2026-dark-mid"));

        let shells = detect_shell_profiles(None, None)
            .await
            .expect("detect_shell_profiles");
        assert!(!shells.is_empty());
    }

    #[tokio::test]
    async fn settings_and_layout_commands_roundtrip() {
        let dir = TempDir::new().expect("temp dir");
        let _cfg_guard = crate::trust::TestTrustDirGuard::new(dir.path());

        let mut settings = load_appearance_settings().await.expect("load settings");
        settings.ide_theme_id = "moonlight".to_string();
        settings.ui_zoom = 115;

        let saved_settings = save_appearance_settings(settings)
            .await
            .expect("save settings");
        assert_eq!(saved_settings.ide_theme_id, "moonlight");
        assert_eq!(saved_settings.ui_zoom, 115);

        let mut layout = load_workspace_layout().await.expect("load layout");
        layout.left_dock.size_px = 300;
        let saved_layout = save_workspace_layout(layout).await.expect("save layout");
        assert_eq!(saved_layout.left_dock.size_px, 300);
    }

    #[test]
    fn validate_external_url_allows_http_and_https_only() {
        assert_eq!(
            validate_external_url("  http://localhost:1460  ").expect("valid http"),
            "http://localhost:1460"
        );
        assert_eq!(
            validate_external_url("https://example.com/path?q=1").expect("valid https"),
            "https://example.com/path?q=1"
        );
        assert!(validate_external_url("").is_err());
        assert!(validate_external_url("javascript:alert(1)").is_err());
        assert!(validate_external_url("file:///etc/passwd").is_err());
        assert!(validate_external_url("http://localhost:1460\nmalicious").is_err());
    }

    #[test]
    fn static_web_server_serves_html_and_blocks_path_traversal() {
        use std::io::{Read, Write};

        let dir = TempDir::new().expect("temp dir");
        std::fs::write(
            dir.path().join("index.html"),
            "<h1>Hello Dev Commander</h1>",
        )
        .expect("write index.html");

        let preview_ports = Arc::new(RwLock::new(BTreeSet::new()));
        let server = spawn_static_server(dir.path(), Arc::clone(&preview_ports))
            .expect("spawn static server");
        assert!(server.port > 0);
        assert!(
            preview_ports
                .read()
                .expect("read preview ports")
                .contains(&server.port)
        );

        let mut stream = std::net::TcpStream::connect(("127.0.0.1", server.port)).expect("connect");
        stream
            .write_all(b"GET /index.html HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .expect("write request");
        let mut response = String::new();
        stream.read_to_string(&mut response).expect("read response");
        assert!(response.starts_with("HTTP/1.1 200 OK"));
        assert!(response.contains("text/html"));
        assert!(response.contains("<h1>Hello Dev Commander</h1>"));

        let mut traversal =
            std::net::TcpStream::connect(("127.0.0.1", server.port)).expect("connect traversal");
        traversal
            .write_all(b"GET /../../etc/passwd HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .expect("write traversal");
        let mut bad_resp = String::new();
        traversal
            .read_to_string(&mut bad_resp)
            .expect("read traversal");
        assert!(
            bad_resp.starts_with("HTTP/1.1 403") || bad_resp.starts_with("HTTP/1.1 404"),
            "unexpected traversal response: {bad_resp}"
        );
    }

    #[tokio::test]
    async fn read_text_file_blocks_silent_truncation_over_16mb_and_safe_variant_sets_read_only() {
        let dir = TempDir::new().expect("temp dir");
        let huge_path = dir.path().join("huge.log");
        // Create a sparse/filled >16 MB file (16.5 MB).
        let payload = vec![b'A'; 16 * 1024 * 1024 + 512 * 1024];
        std::fs::write(&huge_path, &payload).expect("write >16MB file");
        let huge_str = huge_path.to_string_lossy().into_owned();

        let err = read_text_file(huge_str.clone())
            .await
            .expect_err("read_text_file must reject >16MB files");
        assert_eq!(err.code, DcErrorCode::InvalidInput);

        let safe = read_text_file_safe(huge_str)
            .await
            .expect("read_text_file_safe succeeds");
        assert!(safe.truncated);
        assert!(safe.read_only);
        assert!(safe.warning.is_some());
        assert_eq!(safe.byte_len, payload.len() as u64);
        assert!(safe.content.len() <= LARGE_FILE_PREVIEW_BYTES);
    }

    #[tokio::test]
    async fn backend_workspace_trust_blocks_writes_and_deletes_until_trusted() {
        let ws = TempDir::new().expect("ws dir");
        let cfg = TempDir::new().expect("cfg dir");
        let forged_cfg = TempDir::new().expect("forged cfg dir");
        let _trust_guard = crate::trust::TestTrustDirGuard::new(cfg.path());
        let file_path = ws.path().join("notes.txt");
        let file_str = file_path.to_string_lossy().into_owned();
        let ws_str = ws.path().to_string_lossy().into_owned();

        let app = tauri::test::mock_app();
        app.manage(BackendState::default());
        let state = app.state::<BackendState>();

        // Even if a separate forged trust store trusts ws, the Rust-owned trust store MUST reject writes.
        dc_core::trust_folder(forged_cfg.path(), ws.path()).expect("forged trust");
        let forged_err = write_text_file(file_str.clone(), "hello".to_string(), state.clone())
            .await
            .expect_err("forged trust store must not bypass workspace trust");
        assert_eq!(forged_err.code, DcErrorCode::PermissionDenied);

        // Untrusted workspace must reject writes and deletes.
        let write_err = write_text_file(file_str.clone(), "hello".to_string(), state.clone())
            .await
            .expect_err("untrusted write must fail");
        assert_eq!(write_err.code, DcErrorCode::PermissionDenied);

        // After trusting folder in the real trust store, writes succeed.
        dc_core::trust_folder(cfg.path(), ws.path()).expect("trust folder");
        write_text_file(file_str.clone(), "hello".to_string(), state.clone())
            .await
            .expect("trusted write succeeds");
        assert_eq!(std::fs::read_to_string(&file_path).expect("read"), "hello");

        // After revoking trust, delete is blocked again.
        dc_core::revoke_trust(cfg.path(), ws.path()).expect("revoke trust");
        let del_err = delete_fs_entry(file_str, ws_str, true, state)
            .await
            .expect_err("revoked trust delete must fail");
        assert_eq!(del_err.code, DcErrorCode::PermissionDenied);
        assert!(file_path.exists());
    }

    #[test]
    fn validate_associated_app_path_rejects_invalid_and_accepts_existing() {
        let empty = validate_associated_app_path("   ").expect_err("empty path must fail");
        assert_eq!(empty.code, DcErrorCode::InvalidPath);

        let ctrl =
            validate_associated_app_path("/tmp/foo\nbar").expect_err("control char must fail");
        assert_eq!(ctrl.code, DcErrorCode::InvalidPath);

        let dir = TempDir::new().expect("temp dir");
        let missing = dir.path().join("does-not-exist.json");
        let missing_err = validate_associated_app_path(&missing.to_string_lossy())
            .expect_err("missing path must fail");
        assert_eq!(missing_err.code, DcErrorCode::NotFound);

        let existing = dir.path().join("sample.json");
        std::fs::write(&existing, "{}").expect("write sample");
        let ok = validate_associated_app_path(&existing.to_string_lossy())
            .expect("existing path succeeds");
        assert_eq!(ok, existing);
    }
}
