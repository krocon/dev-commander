use super::*;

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
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        return crate::remote_routing::remote_workspace_search_conn(&conn, &options, &on_hit).await;
    }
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
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        crate::remote_routing::require_trusted_remote_conn(&conn).await?;
        return crate::remote_routing::remote_call_conn(
            &conn,
            "search.replace",
            serde_json::json!({
                "options": options,
                "replacement": replacement,
                "selectedFiles": selected_files,
            }),
        )
        .await;
    }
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
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        return crate::remote_routing::remote_call_conn(
            &conn,
            "fs.list_workspace_files",
            serde_json::json!({ "query": query, "limit": limit.unwrap_or(100) }),
        )
        .await;
    }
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
    state: State<'_, BackendState>,
) -> DcResult<Option<BookmarkEntry>> {
    let dir = app_config_dir();
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        crate::editor_bookmarks::flush_open_session_bookmarks_for_path(&editors, &file_path, &dir);
        let result = BookmarkStore::new(&dir).toggle_bookmark(&file_path, line, description)?;
        crate::editor_bookmarks::sync_open_sessions_for_path(&editors, &file_path, &dir);
        Ok(result)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

// --- Prompt 010: File-Compare & 3-Way Merge ---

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
        let mut servers = detect_language_servers_for_trust(&root, trusted);
        if trusted {
            for ext in dc_lsp::custom::list_extension_lsp_servers() {
                if ext.enabled
                    && !servers
                        .iter()
                        .any(|s| s.server_id.as_deref() == Some(ext.id.as_str()))
                {
                    servers.push(ext.to_detected_server());
                }
            }
        }
        servers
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
pub async fn set_bookmark_mnemonic(
    bookmark_id: String,
    mnemonic: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<BookmarkEntry> {
    let dir = app_config_dir();
    let ch = mnemonic.and_then(|s| s.chars().next());
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        let store = BookmarkStore::new(&dir);
        if let Ok(all) = store.list_bookmarks()
            && let Some(target) = all.into_iter().find(|b| b.id == bookmark_id)
        {
            crate::editor_bookmarks::flush_open_session_bookmarks_for_path(
                &editors,
                &target.file_path,
                &dir,
            );
        }
        let updated = store.set_mnemonic(&bookmark_id, ch)?;
        crate::editor_bookmarks::sync_all_open_session_bookmarks(&editors, &dir);
        Ok(updated)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn set_line_bookmark_mnemonic(
    file_path: String,
    line: usize,
    mnemonic: String,
    description: Option<String>,
    state: State<'_, BackendState>,
) -> DcResult<BookmarkEntry> {
    let trimmed = mnemonic.trim();
    let mut chars = trimmed.chars();
    let ch = match (chars.next(), chars.next()) {
        (Some(c), None) => c,
        _ => {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "Bookmark mnemonic must be a single 0-9 or A-Z character, got '{mnemonic}'"
                ),
            ));
        }
    };
    let dir = app_config_dir();
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        crate::editor_bookmarks::flush_open_session_bookmarks_for_path(&editors, &file_path, &dir);
        let updated =
            BookmarkStore::new(&dir).upsert_mnemonic_bookmark(&file_path, line, ch, description)?;
        crate::editor_bookmarks::sync_open_sessions_for_path(&editors, &file_path, &dir);
        Ok(updated)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn update_bookmark_description(
    bookmark_id: String,
    description: String,
) -> DcResult<BookmarkEntry> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || {
        BookmarkStore::new(&dir).update_description(&bookmark_id, description)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn remove_bookmark(
    bookmark_id: String,
    state: State<'_, BackendState>,
) -> DcResult<bool> {
    let dir = app_config_dir();
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        let store = BookmarkStore::new(&dir);
        if let Ok(all) = store.list_bookmarks()
            && let Some(target) = all.into_iter().find(|b| b.id == bookmark_id)
        {
            crate::editor_bookmarks::flush_open_session_bookmarks_for_path(
                &editors,
                &target.file_path,
                &dir,
            );
        }
        let removed = store.remove_bookmark(&bookmark_id)?;
        crate::editor_bookmarks::sync_all_open_session_bookmarks(&editors, &dir);
        Ok(removed)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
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
