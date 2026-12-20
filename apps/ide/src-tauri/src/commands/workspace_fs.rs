use super::*;

#[tauri::command]
pub async fn load_workspace_state(backend: State<'_, BackendState>) -> DcResult<WorkspaceState> {
    if backend.connection.is_remote() {
        return crate::remote_routing::remote_call(
            &backend,
            "workspace.load_state",
            serde_json::json!({}),
        )
        .await;
    }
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
    if backend.connection.is_remote() {
        return crate::remote_routing::remote_call(
            &backend,
            "workspace.open_project",
            serde_json::json!({ "rootPath": root_path, "attach": attach.unwrap_or(false) }),
        )
        .await;
    }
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
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        return crate::remote_routing::remote_call_conn(
            &conn,
            "fs.read_directory_tree",
            serde_json::json!({ "dirPath": dir_path, "marks": marks }),
        )
        .await;
    }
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
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        let _: serde_json::Value = crate::remote_routing::remote_call(
            &state,
            "fs.create_entry",
            serde_json::json!({ "path": path, "isDir": is_dir }),
        )
        .await?;
        return Ok(());
    }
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
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        let _: serde_json::Value = crate::remote_routing::remote_call(
            &state,
            "fs.rename_entry",
            serde_json::json!({ "from": from, "to": to }),
        )
        .await?;
        return Ok(());
    }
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
    crate::collab_hooks::on_host_fs_renamed(&lsp_src, &lsp_dst, &state).await;
    Ok(())
}

#[tauri::command]
pub async fn delete_fs_entry(
    path: String,
    workspace_root: String,
    permanent: bool,
    state: State<'_, BackendState>,
) -> DcResult<DeleteResult> {
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        return crate::remote_routing::remote_call(
            &state,
            "fs.delete_entry",
            serde_json::json!({ "path": path, "permanent": permanent }),
        )
        .await;
    }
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
pub(super) const LARGE_FILE_PREVIEW_BYTES: usize = 2 * 1024 * 1024;

#[tauri::command]
pub async fn read_text_file(path: String) -> DcResult<String> {
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        return crate::remote_routing::remote_call_conn(
            &conn,
            "fs.read_text_file",
            serde_json::json!({ "path": path }),
        )
        .await;
    }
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
    if let Some(conn) = crate::backend_connection::current_remote_connection() {
        let preview: dc_core::FilePreview = crate::remote_routing::remote_call_conn(
            &conn,
            "fs.read_text_file_safe",
            serde_json::json!({ "path": path, "maxBytes": LARGE_FILE_PREVIEW_BYTES }),
        )
        .await?;
        return Ok(SafeTextFileRead {
            path: preview.path,
            content: preview.content,
            truncated: preview.truncated,
            read_only: preview.truncated || preview.is_binary,
            is_binary: preview.is_binary,
            byte_len: preview.byte_len,
            warning: if preview.is_binary {
                Some("Binary file detected; opened in read-only mode.".to_string())
            } else if preview.truncated {
                Some("Large remote file opened as read-only preview.".to_string())
            } else {
                None
            },
        });
    }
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
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        let _: serde_json::Value = crate::remote_routing::remote_call(
            &state,
            "fs.write_text_file",
            serde_json::json!({ "path": path, "content": content }),
        )
        .await?;
        return Ok(());
    }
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
pub async fn remove_recent_project(project_id: String) -> DcResult<WorkspaceState> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || {
        let mut state = dc_core::load_workspace_state(&dir)?;
        if dc_core::remove_recent_project(&mut state, &project_id) {
            dc_core::save_workspace_state(&dir, &state)?;
        }
        Ok(state)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn clear_recent_projects() -> DcResult<WorkspaceState> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || {
        let mut state = dc_core::load_workspace_state(&dir)?;
        if dc_core::clear_recent_projects(&mut state) > 0 {
            dc_core::save_workspace_state(&dir, &state)?;
        }
        Ok(state)
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn prune_missing_recent_projects() -> DcResult<WorkspaceState> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || {
        let mut state = dc_core::load_workspace_state(&dir)?;
        if dc_core::prune_missing_recent_projects(&mut state) > 0 {
            dc_core::save_workspace_state(&dir, &state)?;
        }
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
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        let _: serde_json::Value = crate::remote_routing::remote_call(
            &state,
            "fs.copy_entry",
            serde_json::json!({ "from": from, "to": to }),
        )
        .await?;
        return Ok(());
    }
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
    if state.connection.is_remote() {
        crate::remote_routing::require_trusted_remote_session(&state).await?;
        let _: serde_json::Value = crate::remote_routing::remote_call(
            &state,
            "fs.move_entry",
            serde_json::json!({ "from": from, "to": to }),
        )
        .await?;
        return Ok(());
    }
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
    crate::collab_hooks::on_host_fs_renamed(&lsp_src, &lsp_dst, &state).await;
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
