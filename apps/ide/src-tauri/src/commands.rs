use dc_ai::{
    CliAgentProfile, ContextBundle, McpIdeToolDescriptor, McpServerConfig,
    collect_project_rule_files, detect_cli_agents, list_exposed_ide_tools, load_mcp_servers,
    save_mcp_servers,
};
use dc_core::{
    AppInfo, AppearanceSettings, BookmarkEntry, BookmarkStore, DcError, DcErrorCode, DcResult,
    DeleteResult, DirEntry, DirectoryMark, FilePreview, FrameworkGeneratorKind, GeneratedFile,
    HistoryAction, HistorySnapshot, KeyBindingEntry, KeymapConfig, KeymapConflict,
    LocalHistoryStore, ProjectTreeNode, ReplaceSummary, RunConfiguration, ThemeDescriptor,
    WorkspaceFileEntry, WorkspaceLayout, WorkspacePackagesReport, WorkspaceSearchHit,
    WorkspaceSearchOptions, WorkspaceState, WorkspaceWatcher, atomic_write_bytes, builtin_themes,
    current_app_info, default_config_dir, find_linked_files, generate_framework_files,
    load_run_configurations, save_run_configurations, scan_workspace_packages,
    write_generated_files,
};
use dc_diff::{
    DiffOptions, DirDiffEntry, DirDiffFilter, FullDiffResult, MergeResult, compare_directories,
    compute_diff, merge_three_way, sync_entry_left_to_right, sync_entry_right_to_left,
};
use dc_docker::{
    ComposeAction, ComposeProject, ContainerAction, ContainerInfo, ContainerStats, DaemonStatus,
    DockerClient, ImageInfo, NetworkInfo, RegistryConfig, VolumeInfo, detect_daemon_status,
    discover_compose_projects, load_registries, save_registries,
};
use dc_editor_core::structured::{
    JsonFormatMode, MarkdownRenderResult, expand_emmet, format_json, render_markdown_to_html,
};
use dc_editor_core::{
    EditorSession, FoldRange, LanguageId, SearchMatch, SearchOptions, StickyLine, SymbolNode,
    ViewportFrame, compute_fold_ranges, compute_sticky_lines, extract_structure_outline,
    parse_syntax_tree, search_document,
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
    SqliteEngine, export_query_result, format_sql, load_connections, save_connections,
};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

struct ActiveWorkspaceWatcher {
    root: PathBuf,
    _watcher: WorkspaceWatcher,
}

struct ActiveStaticServer {
    root: PathBuf,
    port: u16,
    stop: Arc<AtomicBool>,
}

impl Drop for ActiveStaticServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StaticServerInfo {
    pub port: u16,
    pub url: String,
    pub root_dir: String,
}

/// Shared native backend state owned by Tauri and accessed with short-lived locks.
pub struct BackendState {
    pub editors: Arc<Mutex<HashMap<String, EditorSession>>>,
    pub pty: Arc<PtyManager>,
    pub has_unsaved_changes: AtomicBool,
    pub allow_close: AtomicBool,
    watcher: Mutex<Option<ActiveWorkspaceWatcher>>,
    static_server: Mutex<Option<ActiveStaticServer>>,
    next_editor_id: AtomicU64,
}

impl Default for BackendState {
    fn default() -> Self {
        Self {
            editors: Arc::new(Mutex::new(HashMap::new())),
            pty: Arc::new(PtyManager::new()),
            has_unsaved_changes: AtomicBool::new(false),
            allow_close: AtomicBool::new(false),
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
        self.editors
            .lock()
            .map(|guard| guard.values().any(EditorSession::is_dirty))
            .unwrap_or(false)
    }
}

pub(crate) fn ensure_workspace_trusted(
    target: &std::path::Path,
    config_dir: Option<&str>,
) -> DcResult<()> {
    let dir = resolve_config_dir(config_dir.map(str::to_owned));
    let state = dc_core::load_workspace_trust(&dir)?;
    if dc_core::is_path_trusted(&state, target) {
        return Ok(());
    }
    Err(DcError::with_path(
        DcErrorCode::PermissionDenied,
        "Workspace is in Restricted Mode. Trust this folder in Security Center before modifying files or running commands.",
        target,
    ))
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

fn resolve_config_dir(config_dir: Option<String>) -> PathBuf {
    config_dir
        .filter(|dir| !dir.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(default_config_dir)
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
pub async fn load_appearance_settings(config_dir: Option<String>) -> DcResult<AppearanceSettings> {
    let dir = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || dc_core::load_appearance_settings(&dir))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn save_appearance_settings(
    settings: AppearanceSettings,
    config_dir: Option<String>,
) -> DcResult<AppearanceSettings> {
    let dir = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || dc_core::save_appearance_settings(&dir, settings))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn load_workspace_layout(config_dir: Option<String>) -> DcResult<WorkspaceLayout> {
    let dir = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || dc_core::load_workspace_layout(&dir))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn save_workspace_layout(
    layout: WorkspaceLayout,
    config_dir: Option<String>,
) -> DcResult<WorkspaceLayout> {
    let dir = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || dc_core::save_workspace_layout(&dir, layout))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn load_keymap_config(config_dir: Option<String>) -> DcResult<KeymapConfig> {
    let dir = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || dc_core::load_keymap_config(&dir))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn save_keymap_config(
    config: KeymapConfig,
    config_dir: Option<String>,
) -> DcResult<KeymapConfig> {
    let dir = resolve_config_dir(config_dir);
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
pub async fn load_workspace_state(config_dir: Option<String>) -> DcResult<WorkspaceState> {
    let dir = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || dc_core::load_workspace_state(&dir))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn open_project(
    root_path: String,
    attach: Option<bool>,
    config_dir: Option<String>,
) -> DcResult<WorkspaceState> {
    let dir = resolve_config_dir(config_dir);
    let path = PathBuf::from(root_path);
    let attach_mode = attach.unwrap_or(false);
    tokio::task::spawn_blocking(move || {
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
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn mark_directory(
    project_id: String,
    rel_path: String,
    mark: Option<DirectoryMark>,
    config_dir: Option<String>,
) -> DcResult<WorkspaceState> {
    let dir = resolve_config_dir(config_dir);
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
    config_dir: Option<String>,
) -> DcResult<()> {
    let target = PathBuf::from(path);
    tokio::task::spawn_blocking(move || {
        ensure_workspace_trusted(&target, config_dir.as_deref())?;
        if is_dir {
            dc_core::create_directory(&target)
        } else {
            dc_core::create_file(&target, Some(b""))
        }
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn rename_fs_entry(from: String, to: String, config_dir: Option<String>) -> DcResult<()> {
    let src = PathBuf::from(from);
    let dst = PathBuf::from(to);
    tokio::task::spawn_blocking(move || {
        ensure_workspace_trusted(&src, config_dir.as_deref())?;
        ensure_workspace_trusted(&dst, config_dir.as_deref())?;
        dc_core::rename_entry(&src, &dst)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn delete_fs_entry(
    path: String,
    workspace_root: String,
    permanent: bool,
    config_dir: Option<String>,
) -> DcResult<DeleteResult> {
    let target = PathBuf::from(path);
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || {
        ensure_workspace_trusted(&root, config_dir.as_deref())?;
        let confined_target = dc_core::resolve_confined_path(&root, &target)?;
        dc_core::delete_entry(&confined_target, permanent, Some(&root))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn list_local_history(
    file_path: String,
    config_dir: Option<String>,
) -> DcResult<Vec<HistorySnapshot>> {
    let dir = resolve_config_dir(config_dir).join("local-history");
    let path = PathBuf::from(file_path);
    tokio::task::spawn_blocking(move || {
        let store = LocalHistoryStore::new(&dir);
        store.list_snapshots(&path)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn restore_local_history(
    snapshot_id: String,
    target_path: String,
    config_dir: Option<String>,
) -> DcResult<HistorySnapshot> {
    let dir = resolve_config_dir(config_dir).join("local-history");
    let target = PathBuf::from(target_path);
    tokio::task::spawn_blocking(move || {
        let store = LocalHistoryStore::new(&dir);
        let bytes = store.read_snapshot_content(&snapshot_id)?;
        let snap = store.record_snapshot(
            &target,
            &bytes,
            HistoryAction::Save,
            Some("Restored from Local History".to_string()),
        )?;
        store.restore_snapshot(&snapshot_id, &target)?;
        Ok(snap)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

// --- Prompt 005: Super-Editor Core ---

#[tauri::command]
pub async fn editor_open_file(
    path: String,
    state: State<'_, BackendState>,
) -> DcResult<(String, ViewportFrame)> {
    let editors = Arc::clone(&state.editors);
    let buffer_id = state.next_buffer_id();
    let file_path = PathBuf::from(path);
    tokio::task::spawn_blocking(move || {
        let cancel = AtomicBool::new(false);
        let session = EditorSession::open_file(&file_path, Some(&cancel))?;
        let frame = session.viewport_frame(1, 60, 0, 160);
        let mut guard = editors
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "editor state lock poisoned"))?;
        guard.insert(buffer_id.clone(), session);
        Ok((buffer_id, frame))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn editor_create_buffer(
    text: String,
    language: Option<LanguageId>,
    state: State<'_, BackendState>,
) -> DcResult<(String, ViewportFrame)> {
    let editors = Arc::clone(&state.editors);
    let buffer_id = state.next_buffer_id();
    tokio::task::spawn_blocking(move || {
        let mut session = EditorSession::from_text(&text);
        if let Some(lang) = language {
            session.set_language(lang);
        }
        let frame = session.viewport_frame(1, 60, 0, 160);
        let mut guard = editors
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "editor state lock poisoned"))?;
        guard.insert(buffer_id.clone(), session);
        Ok((buffer_id, frame))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn editor_get_frame(
    buffer_id: String,
    first_line: usize,
    visible_rows: usize,
    state: State<'_, BackendState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        let guard = editors
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "editor state lock poisoned"))?;
        let session = guard.get(&buffer_id).ok_or_else(|| {
            DcError::new(DcErrorCode::NotFound, format!("Unknown buffer {buffer_id}"))
        })?;
        Ok(session.viewport_frame(first_line, visible_rows, 0, 160))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn editor_search(
    buffer_id: String,
    query: String,
    options: SearchOptions,
    state: State<'_, BackendState>,
) -> DcResult<Vec<SearchMatch>> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        let guard = editors
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "editor state lock poisoned"))?;
        let session = guard.get(&buffer_id).ok_or_else(|| {
            DcError::new(DcErrorCode::NotFound, format!("Unknown buffer {buffer_id}"))
        })?;
        search_document(session.document(), &query, options)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn editor_close_buffer(
    buffer_id: String,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    let mut guard = state
        .editors
        .lock()
        .map_err(|_| DcError::new(DcErrorCode::Internal, "editor state lock poisoned"))?;
    guard.remove(&buffer_id);
    Ok(())
}

// --- Prompt 006: Super-Editor IDE Features ---

#[tauri::command]
pub async fn editor_get_outline(text: String, language: LanguageId) -> DcResult<Vec<SymbolNode>> {
    tokio::task::spawn_blocking(move || extract_structure_outline(&text, language))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))
}

#[tauri::command]
pub async fn editor_get_folds(text: String, language: LanguageId) -> DcResult<Vec<FoldRange>> {
    tokio::task::spawn_blocking(move || compute_fold_ranges(&text, language))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))
}

#[tauri::command]
pub async fn editor_get_sticky_lines(
    text: String,
    language: LanguageId,
    top_line: usize,
    max_sticky: Option<usize>,
) -> DcResult<Vec<StickyLine>> {
    tokio::task::spawn_blocking(move || {
        let tree = parse_syntax_tree(&text, language);
        compute_sticky_lines(&tree, top_line, max_sticky.unwrap_or(5))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))
}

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
    config_dir: Option<String>,
) -> DcResult<ReplaceSummary> {
    let root_path = PathBuf::from(root);
    let cfg_opt = config_dir.clone();
    let history_dir = resolve_config_dir(config_dir).join("local-history");
    tokio::task::spawn_blocking(move || {
        ensure_workspace_trusted(&root_path, cfg_opt.as_deref())?;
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
pub async fn list_bookmarks(config_dir: Option<String>) -> DcResult<Vec<BookmarkEntry>> {
    let dir = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || BookmarkStore::new(&dir).list_bookmarks())
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn toggle_bookmark(
    file_path: String,
    line: usize,
    description: Option<String>,
    config_dir: Option<String>,
) -> DcResult<Option<BookmarkEntry>> {
    let dir = resolve_config_dir(config_dir);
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

#[tauri::command]
pub async fn diff_compare_directories(
    left_dir: String,
    right_dir: String,
    use_sha256: bool,
    filter: Option<DirDiffFilter>,
) -> DcResult<Vec<DirDiffEntry>> {
    let left = PathBuf::from(left_dir);
    let right = PathBuf::from(right_dir);
    tokio::task::spawn_blocking(move || {
        compare_directories(
            &left,
            &right,
            use_sha256,
            filter.unwrap_or(DirDiffFilter::All),
        )
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

// --- Prompt 015: Docker & Registry Explorer ---

#[tauri::command]
pub async fn docker_daemon_status() -> DcResult<DaemonStatus> {
    tokio::task::spawn_blocking(detect_daemon_status)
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
pub async fn docker_load_registries(config_dir: Option<String>) -> DcResult<Vec<RegistryConfig>> {
    let path = resolve_config_dir(config_dir).join("registries.json");
    tokio::task::spawn_blocking(move || load_registries(&path))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn docker_save_registries(
    registries: Vec<RegistryConfig>,
    config_dir: Option<String>,
) -> DcResult<()> {
    let path = resolve_config_dir(config_dir).join("registries.json");
    tokio::task::spawn_blocking(move || {
        let _client = DockerClient::new();
        save_registries(&path, &registries)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

// --- Prompt 007: Structured Editor Modes ---

#[tauri::command]
pub async fn structured_format_json(text: String, mode: JsonFormatMode) -> DcResult<String> {
    tokio::task::spawn_blocking(move || {
        format_json(&text, mode, 2, true)
            .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.message))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn structured_render_markdown(text: String) -> DcResult<MarkdownRenderResult> {
    tokio::task::spawn_blocking(move || render_markdown_to_html(&text))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))
}

#[tauri::command]
pub async fn structured_expand_emmet(abbreviation: String) -> DcResult<String> {
    expand_emmet(&abbreviation).map_err(|err| DcError::new(DcErrorCode::InvalidInput, err))
}

// --- Prompt 011: Git-Browser ---

#[tauri::command]
pub async fn git_status(repo_path: String) -> DcResult<GitStatusSummary> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || GitRepo::new(path).status())
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_log_graph(
    repo_path: String,
    filter: Option<CommitFilter>,
) -> DcResult<Vec<CommitGraphRow>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || GitRepo::new(path).log_commits(&filter.unwrap_or_default()))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_branches(repo_path: String) -> DcResult<Vec<BranchRef>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || GitRepo::new(path).list_branches_and_tags())
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_commit_detail(repo_path: String, hash: String) -> DcResult<CommitDetail> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || GitRepo::new(path).commit_detail(&hash))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_worktrees(repo_path: String) -> DcResult<Vec<WorktreeInfo>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || GitRepo::new(path).list_worktrees())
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
pub async fn lsp_detect_servers(
    workspace_root: String,
    config_dir: Option<String>,
) -> DcResult<Vec<DetectedServer>> {
    let root = PathBuf::from(workspace_root);
    let cfg = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || {
        let trusted = dc_core::load_workspace_trust(&cfg)
            .map(|state| dc_core::is_path_trusted(&state, &root))
            .unwrap_or(false);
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
pub async fn sql_test_connection(config: ConnectionConfig) -> DcResult<ConnectionTestResult> {
    tokio::task::spawn_blocking(move || SqliteEngine::test_config(&config))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn sql_introspect_schema(config: ConnectionConfig) -> DcResult<DatabaseSchema> {
    tokio::task::spawn_blocking(move || {
        let engine = SqliteEngine::open_config(&config)?;
        engine.introspect_schema(&config.id)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn sql_execute_query(
    config: ConnectionConfig,
    sql: String,
    limit: Option<usize>,
    offset: Option<usize>,
) -> DcResult<QueryResult> {
    tokio::task::spawn_blocking(move || {
        let engine = SqliteEngine::open_config(&config)?;
        engine.execute_query(&sql, limit, offset)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn sql_export_result(
    result: QueryResult,
    table_name: String,
    format: ExportFormat,
) -> DcResult<String> {
    Ok(export_query_result(&result, &table_name, format))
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
pub async fn ai_load_mcp_servers(config_dir: Option<String>) -> DcResult<Vec<McpServerConfig>> {
    let dir = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || load_mcp_servers(&dir))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn ai_save_mcp_servers(
    servers: Vec<McpServerConfig>,
    config_dir: Option<String>,
) -> DcResult<()> {
    let dir = resolve_config_dir(config_dir);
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
pub async fn detect_shell_profiles() -> DcResult<Vec<ShellProfile>> {
    tokio::task::spawn_blocking(detect_profiles)
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))
}

#[tauri::command]
pub async fn shell_spawn_session(
    request: SpawnShellRequest,
    on_chunk: Channel<ShellOutputChunk>,
    state: State<'_, BackendState>,
    config_dir: Option<String>,
) -> DcResult<ShellSessionInfo> {
    let pty = Arc::clone(&state.pty);
    tokio::task::spawn_blocking(move || {
        let cwd_check = request
            .cwd
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."));
        ensure_workspace_trusted(&cwd_check, config_dir.as_deref())?;
        pty.spawn_session(request, move |chunk| {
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

#[tauri::command]
pub async fn read_directory(path: String) -> DcResult<Vec<DirEntry>> {
    let dir_path = PathBuf::from(path);
    tokio::task::spawn_blocking(move || dc_core::read_directory(&dir_path))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn read_text_preview(path: String, max_bytes: Option<usize>) -> DcResult<FilePreview> {
    let file_path = PathBuf::from(path);
    tokio::task::spawn_blocking(move || dc_core::read_text_preview(&file_path, max_bytes))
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
    config_dir: Option<String>,
) -> DcResult<()> {
    let file_path = PathBuf::from(path);
    let cfg_opt = config_dir.clone();
    let history_dir = resolve_config_dir(config_dir).join("local-history");
    tokio::task::spawn_blocking(move || {
        ensure_workspace_trusted(&file_path, cfg_opt.as_deref())?;
        let bytes = content.as_bytes();
        atomic_write_bytes(&file_path, bytes)?;
        let store = LocalHistoryStore::new(&history_dir);
        let _ = store.record_snapshot(&file_path, bytes, HistoryAction::Save, None);
        Ok(())
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn close_project(
    project_id: String,
    config_dir: Option<String>,
) -> DcResult<WorkspaceState> {
    let dir = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || {
        let mut state = dc_core::load_workspace_state(&dir)?;
        dc_core::close_project(&mut state, &project_id)?;
        dc_core::save_workspace_state(&dir, &state)?;
        Ok(state)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn close_other_projects(
    keep_project_id: String,
    config_dir: Option<String>,
) -> DcResult<WorkspaceState> {
    let dir = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || {
        let mut state = dc_core::load_workspace_state(&dir)?;
        dc_core::close_other_projects(&mut state, &keep_project_id)?;
        dc_core::save_workspace_state(&dir, &state)?;
        Ok(state)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn close_all_projects(config_dir: Option<String>) -> DcResult<WorkspaceState> {
    let dir = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || {
        let mut state = dc_core::load_workspace_state(&dir)?;
        dc_core::close_all_projects(&mut state);
        dc_core::save_workspace_state(&dir, &state)?;
        Ok(state)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn rename_project(
    project_id: String,
    new_name: String,
    config_dir: Option<String>,
) -> DcResult<WorkspaceState> {
    let dir = resolve_config_dir(config_dir);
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
pub async fn copy_fs_entry(from: String, to: String, config_dir: Option<String>) -> DcResult<()> {
    let src = PathBuf::from(from);
    let dst = PathBuf::from(to);
    tokio::task::spawn_blocking(move || {
        ensure_workspace_trusted(&dst, config_dir.as_deref())?;
        dc_core::copy_entry(&src, &dst)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn move_fs_entry(from: String, to: String, config_dir: Option<String>) -> DcResult<()> {
    let src = PathBuf::from(from);
    let dst = PathBuf::from(to);
    tokio::task::spawn_blocking(move || {
        ensure_workspace_trusted(&src, config_dir.as_deref())?;
        ensure_workspace_trusted(&dst, config_dir.as_deref())?;
        dc_core::move_entry(&src, &dst)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn read_history_snapshot(
    snapshot_id: String,
    config_dir: Option<String>,
) -> DcResult<String> {
    let dir = resolve_config_dir(config_dir).join("local-history");
    tokio::task::spawn_blocking(move || {
        let store = LocalHistoryStore::new(&dir);
        let bytes = store.read_snapshot_content(&snapshot_id)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn reveal_in_os_file_manager(path: String) -> DcResult<()> {
    let target = PathBuf::from(path);
    tokio::task::spawn_blocking(move || reveal_path_native(&target))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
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
pub async fn open_external_url(url: String) -> DcResult<()> {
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

    std::thread::spawn(move || {
        while let Ok(batch) = rx.recv() {
            if !batch.is_empty() {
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

fn spawn_static_server(root_dir: &std::path::Path) -> DcResult<ActiveStaticServer> {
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
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed to bind local web server: {err}"),
        )
    })?;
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

    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop);
    let thread_root = canonical_root.clone();
    std::thread::spawn(move || {
        while !thread_stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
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
    })
}

#[tauri::command]
pub async fn start_static_web_server(
    state: State<'_, BackendState>,
    root_dir: String,
    entry_file: String,
    config_dir: Option<String>,
) -> DcResult<StaticServerInfo> {
    let target_root = PathBuf::from(root_dir.trim());
    let canonical_target = tokio::task::spawn_blocking(move || {
        ensure_workspace_trusted(&target_root, config_dir.as_deref())?;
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
    let active = tokio::task::spawn_blocking(move || spawn_static_server(&spawn_root))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))??;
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
pub async fn load_ide_settings_doc(config_dir: Option<String>) -> DcResult<Option<String>> {
    let file = resolve_config_dir(config_dir).join("ide_settings.json");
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
pub async fn save_ide_settings_doc(
    settings_json: String,
    config_dir: Option<String>,
) -> DcResult<()> {
    let file = resolve_config_dir(config_dir).join("ide_settings.json");
    tokio::task::spawn_blocking(move || atomic_write_bytes(&file, settings_json.as_bytes()))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn set_bookmark_mnemonic(
    bookmark_id: String,
    mnemonic: Option<String>,
    config_dir: Option<String>,
) -> DcResult<BookmarkEntry> {
    let dir = resolve_config_dir(config_dir);
    let ch = mnemonic.and_then(|s| s.chars().next());
    tokio::task::spawn_blocking(move || BookmarkStore::new(&dir).set_mnemonic(&bookmark_id, ch))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn remove_bookmark(bookmark_id: String, config_dir: Option<String>) -> DcResult<bool> {
    let dir = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || BookmarkStore::new(&dir).remove_bookmark(&bookmark_id))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_checkout_branch(repo_path: String, name: String) -> DcResult<()> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || GitRepo::new(path).checkout_branch(&name))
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
        GitRepo::new(path).delete_branch(&name, force.unwrap_or(false))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_merge_branch(repo_path: String, branch: String) -> DcResult<MergeBranchResult> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || GitRepo::new(path).merge_branch(&branch))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_stage_file(repo_path: String, file_path: String) -> DcResult<()> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || GitRepo::new(path).stage_file(&file_path))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_unstage_file(repo_path: String, file_path: String) -> DcResult<()> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || GitRepo::new(path).unstage_file(&file_path))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_commit(
    repo_path: String,
    message: String,
    amend: Option<bool>,
) -> DcResult<String> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || GitRepo::new(path).commit(&message, amend.unwrap_or(false)))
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
        GitRepo::new(path).add_worktree(&wt, &branch, create_branch)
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
        GitRepo::new(path).remove_worktree(&wt, force.unwrap_or(false))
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
        GitRepo::new(path).stash_push(message.as_deref(), include_untracked.unwrap_or(false))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_stash_list(repo_path: String) -> DcResult<Vec<StashEntry>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || GitRepo::new(path).stash_list())
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_stash_pop(repo_path: String, index: usize) -> DcResult<()> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || GitRepo::new(path).stash_pop(index))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_create_patch(
    repo_path: String,
    commit_or_range: Option<String>,
) -> DcResult<String> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || GitRepo::new(path).create_patch(commit_or_range.as_deref()))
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
) -> DcResult<Vec<CommitGraphRow>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || GitRepo::new(path).file_history(&file_path, limit))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_gutter_diff_hunks(
    repo_path: String,
    file_path: String,
) -> DcResult<Vec<GutterDiffHunk>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || GitRepo::new(path).gutter_diff_hunks(&file_path))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_list_remotes(repo_path: String) -> DcResult<Vec<RemoteInfo>> {
    let path = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || GitRepo::new(path).list_remotes())
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn git_file_diff_pair(
    repo_path: String,
    file_path: String,
    commit_hash: Option<String>,
) -> DcResult<GitFileDiffPairDto> {
    let root = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        let repo = GitRepo::new(&root);
        if let Some(hash) = commit_hash {
            let short: String = hash.chars().take(7).collect();
            let left_content = repo
                .file_content_at_revision(&format!("{hash}^"), &file_path)
                .unwrap_or_default();
            let right_content = repo
                .file_content_at_revision(&hash, &file_path)
                .unwrap_or_default();
            Ok(GitFileDiffPairDto {
                path: file_path.clone(),
                left_label: format!("{file_path} ({short}^)"),
                right_label: format!("{file_path} ({short})"),
                left_content,
                right_content,
            })
        } else {
            let left_content = repo
                .file_content_at_revision("HEAD", &file_path)
                .unwrap_or_default();
            let full_path = root.join(&file_path);
            let right_content = std::fs::read(&full_path)
                .map(|b| String::from_utf8_lossy(&b).into_owned())
                .unwrap_or_default();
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
pub async fn docker_list_containers(include_all: Option<bool>) -> DcResult<Vec<ContainerInfo>> {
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
) -> DcResult<String> {
    tokio::task::spawn_blocking(move || {
        DockerClient::new().container_action(&container_id, action, force.unwrap_or(false))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn docker_container_logs(container_id: String, tail: Option<usize>) -> DcResult<String> {
    tokio::task::spawn_blocking(move || {
        DockerClient::new().container_logs(&container_id, tail.unwrap_or(200))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn docker_container_stats() -> DcResult<Vec<ContainerStats>> {
    tokio::task::spawn_blocking(|| DockerClient::new().container_stats())
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn docker_list_images() -> DcResult<Vec<ImageInfo>> {
    tokio::task::spawn_blocking(|| DockerClient::new().list_images())
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn docker_list_volumes() -> DcResult<Vec<VolumeInfo>> {
    tokio::task::spawn_blocking(|| DockerClient::new().list_volumes())
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn docker_list_networks() -> DcResult<Vec<NetworkInfo>> {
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
        DockerClient::new().run_compose(&path, action, service.as_deref())
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn sql_load_connections(config_dir: Option<String>) -> DcResult<Vec<ConnectionConfig>> {
    let dir = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || load_connections(&dir))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn sql_save_connections(
    connections: Vec<ConnectionConfig>,
    config_dir: Option<String>,
) -> DcResult<()> {
    let dir = resolve_config_dir(config_dir);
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
    let path = PathBuf::from(workspace_root)
        .join(".dev-commander")
        .join("run-configs.json");
    tokio::task::spawn_blocking(move || save_run_configurations(&path, &configs))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn framework_write_generated_files(
    workspace_root: String,
    kind: FrameworkGeneratorKind,
    name: String,
    target_dir: String,
    config_dir: Option<String>,
) -> DcResult<Vec<GeneratedFile>> {
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || {
        ensure_workspace_trusted(&root, config_dir.as_deref())?;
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

#[tauri::command]
pub async fn diff_sync_entry(
    left_dir: String,
    right_dir: String,
    rel_path: String,
    left_to_right: bool,
) -> DcResult<()> {
    let left = PathBuf::from(left_dir);
    let right = PathBuf::from(right_dir);
    tokio::task::spawn_blocking(move || {
        if left_to_right {
            sync_entry_left_to_right(&left, &right, &rel_path)
        } else {
            sync_entry_right_to_left(&left, &right, &rel_path)
        }
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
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
        assert_eq!(themes.len(), 24);

        let shells = detect_shell_profiles()
            .await
            .expect("detect_shell_profiles");
        assert!(!shells.is_empty());
    }

    #[tokio::test]
    async fn settings_and_layout_commands_roundtrip() {
        let dir = TempDir::new().expect("temp dir");
        let dir_str = dir.path().to_string_lossy().into_owned();

        let mut settings = load_appearance_settings(Some(dir_str.clone()))
            .await
            .expect("load settings");
        settings.ide_theme_id = "moonlight".to_string();
        settings.ui_zoom = 115;

        let saved_settings = save_appearance_settings(settings, Some(dir_str.clone()))
            .await
            .expect("save settings");
        assert_eq!(saved_settings.ide_theme_id, "moonlight");
        assert_eq!(saved_settings.ui_zoom, 115);

        let mut layout = load_workspace_layout(Some(dir_str.clone()))
            .await
            .expect("load layout");
        layout.left_dock.size_px = 300;
        let saved_layout = save_workspace_layout(layout, Some(dir_str))
            .await
            .expect("save layout");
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

        let server = spawn_static_server(dir.path()).expect("spawn static server");
        assert!(server.port > 0);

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
        let cfg_str = cfg.path().to_string_lossy().into_owned();
        let file_path = ws.path().join("notes.txt");
        let file_str = file_path.to_string_lossy().into_owned();
        let ws_str = ws.path().to_string_lossy().into_owned();

        // Untrusted workspace must reject writes and deletes.
        let write_err =
            write_text_file(file_str.clone(), "hello".to_string(), Some(cfg_str.clone()))
                .await
                .expect_err("untrusted write must fail");
        assert_eq!(write_err.code, DcErrorCode::PermissionDenied);

        // After trusting folder, writes and deletes succeed.
        dc_core::trust_folder(cfg.path(), ws.path()).expect("trust folder");
        write_text_file(file_str.clone(), "hello".to_string(), Some(cfg_str.clone()))
            .await
            .expect("trusted write succeeds");
        assert_eq!(std::fs::read_to_string(&file_path).expect("read"), "hello");

        // After revoking trust, delete is blocked again.
        dc_core::revoke_trust(cfg.path(), ws.path()).expect("revoke trust");
        let del_err = delete_fs_entry(file_str, ws_str, true, Some(cfg_str))
            .await
            .expect_err("revoked trust delete must fail");
        assert_eq!(del_err.code, DcErrorCode::PermissionDenied);
        assert!(file_path.exists());
    }
}
