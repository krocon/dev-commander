use dc_ai::{
    CliAgentProfile, ContextBundle, McpIdeToolDescriptor, McpServerConfig,
    collect_project_rule_files, detect_cli_agents, list_exposed_ide_tools, load_mcp_servers,
    save_mcp_servers,
};
use dc_core::{
    AppInfo, AppearanceSettings, BookmarkEntry, BookmarkStore, DcError, DcErrorCode, DcResult,
    DeleteResult, DirEntry, DirectoryMark, FilePreview, FrameworkGeneratorKind, GeneratedFile,
    HistoryAction, HistorySnapshot, KeyBindingEntry, KeymapConfig, KeymapConflict,
    LocalHistoryStore, ProjectTreeNode, ReplaceSummary, ThemeDescriptor, WorkspaceFileEntry,
    WorkspaceLayout, WorkspacePackagesReport, WorkspaceSearchHit, WorkspaceSearchOptions,
    WorkspaceState, builtin_themes, current_app_info, default_config_dir, generate_framework_files,
    scan_workspace_packages,
};
use dc_diff::{
    DiffOptions, DirDiffEntry, DirDiffFilter, FullDiffResult, MergeResult, compare_directories,
    compute_diff, merge_three_way,
};
use dc_docker::{
    ComposeProject, DaemonStatus, DockerClient, RegistryConfig, detect_daemon_status,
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
    BranchRef, CommitDetail, CommitFilter, CommitGraphRow, GitRepo, GitStatusSummary, WorktreeInfo,
};
use dc_lsp::{
    DetectedServer, RustRunnableTarget, detect_language_servers, extract_rust_runnable_targets,
};
use dc_shell::{
    PtyManager, ShellOutputChunk, ShellProfile, ShellSessionInfo, ShellSignal, SpawnShellRequest,
    detect_profiles,
};
use dc_sql::{
    ConnectionConfig, ConnectionTestResult, DatabaseSchema, ExportFormat, QueryResult,
    SqliteEngine, export_query_result,
};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::State;
use tauri::ipc::Channel;

/// Shared native backend state owned by Tauri and accessed with short-lived locks.
pub struct BackendState {
    pub editors: Arc<Mutex<HashMap<String, EditorSession>>>,
    pub pty: Arc<PtyManager>,
    next_editor_id: AtomicU64,
}

impl Default for BackendState {
    fn default() -> Self {
        Self {
            editors: Arc::new(Mutex::new(HashMap::new())),
            pty: Arc::new(PtyManager::new()),
            next_editor_id: AtomicU64::new(1),
        }
    }
}

impl BackendState {
    pub fn next_buffer_id(&self) -> String {
        let id = self.next_editor_id.fetch_add(1, Ordering::Relaxed);
        format!("buf-{id}")
    }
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
) -> DcResult<Vec<ProjectTreeNode>> {
    let root = PathBuf::from(project_root);
    let target = PathBuf::from(dir_path);
    tokio::task::spawn_blocking(move || {
        let marks = BTreeMap::new();
        dc_core::read_directory_tree_node(&root, &target, &marks)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn create_fs_entry(path: String, is_dir: bool) -> DcResult<()> {
    let target = PathBuf::from(path);
    tokio::task::spawn_blocking(move || {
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
pub async fn rename_fs_entry(from: String, to: String) -> DcResult<()> {
    let src = PathBuf::from(from);
    let dst = PathBuf::from(to);
    tokio::task::spawn_blocking(move || dc_core::rename_entry(&src, &dst))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn delete_fs_entry(
    path: String,
    workspace_root: String,
    permanent: bool,
) -> DcResult<DeleteResult> {
    let target = PathBuf::from(path);
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || dc_core::delete_entry(&target, permanent, Some(&root)))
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
    let history_dir = resolve_config_dir(config_dir).join("local-history");
    tokio::task::spawn_blocking(move || {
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
pub async fn lsp_detect_servers(workspace_root: String) -> DcResult<Vec<DetectedServer>> {
    let root = PathBuf::from(workspace_root);
    tokio::task::spawn_blocking(move || detect_language_servers(&root))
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
) -> DcResult<ShellSessionInfo> {
    let pty = Arc::clone(&state.pty);
    tokio::task::spawn_blocking(move || {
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
}
