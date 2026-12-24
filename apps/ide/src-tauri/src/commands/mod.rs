mod app_settings;
mod docker_sql_ai_shell;
mod git_diff;
mod history_search;
mod os_server_watch;
#[cfg(test)]
mod tests;
mod workspace_fs;

pub use app_settings::*;
pub use docker_sql_ai_shell::*;
pub use git_diff::*;
pub use history_search::*;
pub use os_server_watch::*;
pub use workspace_fs::*;

use crate::ai_commands::AiRuntimeRegistry;
use crate::collab_bridge::CollabRuntimeRegistry;
use crate::debug_test_http_commands::{DebugSessionRegistry, TestRuntimeRegistry};
use crate::devtools_profiler_commands::DevToolsRuntimeRegistry;
use crate::indexer_arch_commands::IndexRuntimeRegistry;
use crate::sql_docker_commands::{DockerStreamRegistry, SqlRuntimeRegistry};
use crate::trust::{
    is_workspace_trusted, require_trusted_workspace, require_trusted_workspace_or_active,
};
use dc_ai::{
    CliAgentProfile, ContextBundle, McpIdeToolDescriptor, McpServerConfig,
    collect_project_rule_files, detect_cli_agents, list_exposed_ide_tools, save_mcp_servers,
};
use dc_core::{
    AppInfo, AppearanceSettings, BookmarkEntry, BookmarkStore, DcError, DcErrorCode, DcResult,
    DeleteResult, DirectoryMark, FrameworkGeneratorKind, GeneratedFile, HistoryAction,
    HistorySnapshot, KeyBindingEntry, KeymapConfig, KeymapConflict, LocalHistoryStore,
    ProjectTreeNode, ReplaceSummary, RunConfiguration, ThemeDescriptor, UserTheme, UserThemeDraft,
    WorkspaceFileEntry, WorkspaceLayout, WorkspacePackagesReport, WorkspaceSearchHit,
    WorkspaceSearchOptions, WorkspaceState, WorkspaceWatcher, atomic_write_bytes, builtin_themes,
    current_app_info, find_linked_files, generate_framework_files, load_run_configurations,
    save_run_configurations, scan_workspace_packages, write_generated_files,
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
use tauri::{AppHandle, Emitter, State};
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
    pub connection: Arc<crate::backend_connection::BackendConnectionManager>,
    pub k8s_runtime_manager: dc_k8s::K8sRuntimeManager,
    pub collab_registry: Arc<CollabRuntimeRegistry>,
    pub notebooks: Arc<dc_notebook::NotebookKernelManager>,
    pub self_profiler: Arc<Mutex<dc_profile::IdeSelfProfiler>>,
    pub extension_host: Arc<dc_ext::ExtensionHostManager>,
    pub updater_runtime: crate::release_commands::UpdaterRuntimeState,
    pub http_cookie_jar: dc_http::HttpCookieJar,
    /// Labels of the windows whose frontend holds unsaved changes.
    unsaved_windows: Mutex<BTreeSet<String>>,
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
        let connection = Arc::new(crate::backend_connection::BackendConnectionManager::new_local());
        crate::backend_connection::register_active_connection(Arc::clone(&connection));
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
            connection,
            k8s_runtime_manager: dc_k8s::K8sRuntimeManager::new(),
            collab_registry: Arc::new(CollabRuntimeRegistry::default()),
            notebooks: Arc::new(dc_notebook::NotebookKernelManager::new()),
            self_profiler: Arc::new(Mutex::new(dc_profile::IdeSelfProfiler::new())),
            extension_host: Arc::new(dc_ext::ExtensionHostManager::new()),
            updater_runtime: crate::release_commands::UpdaterRuntimeState::default(),
            http_cookie_jar: dc_http::new_cookie_jar(),
            unsaved_windows: Mutex::new(BTreeSet::new()),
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

    fn unsaved_windows(&self) -> std::sync::MutexGuard<'_, BTreeSet<String>> {
        self.unsaved_windows
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn set_window_unsaved(&self, label: &str, unsaved: bool) {
        let mut windows = self.unsaved_windows();
        if unsaved {
            windows.insert(label.to_string());
        } else {
            windows.remove(label);
        }
    }

    pub fn forget_window(&self, label: &str) {
        self.set_window_unsaved(label, false);
    }

    pub fn has_any_unsaved_changes(&self) -> bool {
        !self.unsaved_windows().is_empty() || self.editors.has_any_dirty()
    }

    /// Buffers in Rust do not know their window, so a dirty one counts for each of them; the
    /// frontend of a window without changes confirms at once.
    pub fn window_may_have_unsaved_changes(&self, label: &str) -> bool {
        self.unsaved_windows().contains(label) || self.editors.has_any_dirty()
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

pub(crate) fn app_config_dir() -> PathBuf {
    crate::trust::trust_store_dir()
}
