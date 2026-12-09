//! Remote RPC handlers for `sys.*`, `fs.*`, and `search.*`.
//!
//! All blocking disk work runs inside `tokio::task::spawn_blocking`, enforcing
//! strict workspace confinement (including symlink escape rejection) and Workspace Trust.

use crate::state::RemoteServerState;
use dc_core::{
    DcError, DcErrorCode, DcResult, DirectoryMark, WorkspaceSearchOptions, WorkspaceState,
    atomic_write_bytes, attach_project, copy_entry, create_directory, create_file, delete_entry,
    list_workspace_files, move_entry, open_project as core_open_project, read_directory_tree_node,
    read_text_preview, rename_entry, replace_in_files, resolve_confined_path, search_workspace,
};
use dc_remote::{REMOTE_PROTOCOL_VERSION, RemoteDirEntry};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const MAX_READ_TEXT_BYTES: u64 = 16 * 1024 * 1024;

fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(
        DcErrorCode::Internal,
        format!("Remote worker task failed: {err}"),
    )
}

/// Dispatches `sys.*`, `fs.*`, and `search.*` requests.
pub async fn dispatch_fs_search(
    state: &Arc<RemoteServerState>,
    method: &str,
    params: Value,
) -> DcResult<Option<Value>> {
    match method {
        "sys.handshake" => Ok(Some(handle_handshake(state, params).await?)),
        "sys.ping" => Ok(Some(json!({
            "pong": true,
            "serverVersion": state.reported_version,
            "trusted": state.is_trusted(),
        }))),
        "sys.set_trust" => {
            let trusted = params
                .get("trusted")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            state.set_trusted(trusted);
            Ok(Some(json!({ "trusted": state.is_trusted() })))
        }
        "sys.list_dirs" => Ok(Some(handle_list_dirs(state, params).await?)),
        "sys.shutdown" => {
            state
                .shutdown_requested
                .store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(Some(json!({ "ok": true })))
        }
        "workspace.load_state" => Ok(Some(handle_workspace_load_state(state).await?)),
        "workspace.open_project" => Ok(Some(handle_workspace_open_project(state, params).await?)),
        "fs.read_directory_tree" => Ok(Some(handle_read_directory_tree(state, params).await?)),
        "fs.read_text_file" => Ok(Some(handle_read_text_file(state, params).await?)),
        "fs.read_text_file_safe" => Ok(Some(handle_read_text_file_safe(state, params).await?)),
        "fs.write_text_file" => Ok(Some(handle_write_text_file(state, params).await?)),
        "fs.create_entry" => Ok(Some(handle_create_entry(state, params).await?)),
        "fs.rename_entry" => Ok(Some(handle_rename_entry(state, params).await?)),
        "fs.copy_entry" => Ok(Some(handle_copy_entry(state, params).await?)),
        "fs.move_entry" => Ok(Some(handle_move_entry(state, params).await?)),
        "fs.delete_entry" => Ok(Some(handle_delete_entry(state, params).await?)),
        "fs.list_workspace_files" => Ok(Some(handle_list_workspace_files(state, params).await?)),
        "search.workspace" => Ok(Some(handle_search_workspace(state, params).await?)),
        "search.replace" => Ok(Some(handle_search_replace(state, params).await?)),
        _ => Ok(None),
    }
}

async fn handle_handshake(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    let client_proto = params
        .get("protocolVersion")
        .and_then(Value::as_u64)
        .unwrap_or(REMOTE_PROTOCOL_VERSION as u64) as u32;
    if client_proto != REMOTE_PROTOCOL_VERSION {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "Protocol version mismatch: client={client_proto}, server={REMOTE_PROTOCOL_VERSION}"
            ),
        ));
    }
    if let Some(ws) = params
        .get("workspaceRoot")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let root = PathBuf::from(ws);
        let st = Arc::clone(state);
        tokio::task::spawn_blocking(move || st.set_workspace_root(root))
            .await
            .map_err(join_err)??;
    }
    if let Some(trusted) = params.get("trusted").and_then(Value::as_bool) {
        state.set_trusted(trusted);
    }
    Ok(json!({
        "protocolVersion": REMOTE_PROTOCOL_VERSION,
        "serverVersion": state.reported_version,
        "workspaceRoot": state.workspace_root().to_string_lossy(),
        "trusted": state.is_trusted(),
    }))
}

async fn handle_list_dirs(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("sys.list_dirs")?;
    let raw_path = params
        .get("path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("/")
        .to_string();
    if raw_path.contains('\0') {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Directory path must not contain NUL bytes",
        ));
    }

    let entries = tokio::task::spawn_blocking(move || -> DcResult<Vec<RemoteDirEntry>> {
        let target = if raw_path == "~" {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("/"))
        } else {
            let p = PathBuf::from(&raw_path);
            if p.components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
            {
                return Err(DcError::new(
                    DcErrorCode::PermissionDenied,
                    "Parent directory traversal ('..') is forbidden in sys.list_dirs",
                ));
            }
            p
        };
        let mut out = Vec::new();
        let rd = std::fs::read_dir(&target).map_err(|err| DcError::from_io(err, &target))?;
        for entry in rd.flatten() {
            let path = entry.path();
            let meta = match entry.metadata() {
                Ok(m) => m,
                Err(_) => continue,
            };
            let name = entry.file_name().to_string_lossy().into_owned();
            out.push(RemoteDirEntry {
                name,
                path: path.to_string_lossy().into_owned(),
                is_dir: meta.is_dir(),
                size_bytes: if meta.is_dir() { 0 } else { meta.len() },
            });
        }
        out.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.cmp(&b.name)));
        Ok(out)
    })
    .await
    .map_err(join_err)??;

    serde_json::to_value(entries).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_read_directory_tree(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    let dir_arg = params
        .get("dirPath")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let marks: BTreeMap<String, DirectoryMark> = params
        .get("marks")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let st = Arc::clone(state);

    let nodes = tokio::task::spawn_blocking(move || {
        let root = st.workspace_root();
        let target = match dir_arg {
            Some(ref p) => st.resolve_confined(p)?,
            None => root.clone(),
        };
        read_directory_tree_node(&root, &target, &marks)
    })
    .await
    .map_err(join_err)??;

    serde_json::to_value(nodes).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_read_text_file(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    let raw = required_str(&params, "path")?;
    let st = Arc::clone(state);
    let content = tokio::task::spawn_blocking(move || {
        let target = st.resolve_confined(&raw)?;
        let meta = std::fs::metadata(&target).map_err(|err| DcError::from_io(err, &target))?;
        if meta.len() > MAX_READ_TEXT_BYTES {
            return Err(DcError::with_path(
                DcErrorCode::InvalidInput,
                "File exceeds 16 MiB direct read limit; use editor.open_file or fs.read_text_file_safe",
                &target,
            ));
        }
        std::fs::read_to_string(&target).map_err(|err| DcError::from_io(err, &target))
    })
    .await
    .map_err(join_err)??;
    Ok(Value::String(content))
}

async fn handle_read_text_file_safe(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    let raw = required_str(&params, "path")?;
    let max_bytes = params
        .get("maxBytes")
        .and_then(Value::as_u64)
        .unwrap_or(512 * 1024)
        .min(MAX_READ_TEXT_BYTES) as usize;
    let st = Arc::clone(state);
    let preview = tokio::task::spawn_blocking(move || {
        let target = st.resolve_confined(&raw)?;
        read_text_preview(&target, Some(max_bytes))
    })
    .await
    .map_err(join_err)??;
    serde_json::to_value(preview).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_write_text_file(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("fs.write_text_file")?;
    let raw = required_str(&params, "path")?;
    let content = params
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let st = Arc::clone(state);
    tokio::task::spawn_blocking(move || {
        let target = st.resolve_confined(&raw)?;
        atomic_write_bytes(&target, content.as_bytes())
    })
    .await
    .map_err(join_err)??;
    Ok(json!({ "ok": true }))
}

async fn handle_create_entry(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("fs.create_entry")?;
    let raw = required_str(&params, "path")?;
    let is_dir = params
        .get("isDir")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let st = Arc::clone(state);
    tokio::task::spawn_blocking(move || {
        let target = st.resolve_confined(&raw)?;
        if is_dir {
            create_directory(&target)
        } else {
            create_file(&target, Some(b""))
        }
    })
    .await
    .map_err(join_err)??;
    Ok(json!({ "ok": true }))
}

async fn handle_rename_entry(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("fs.rename_entry")?;
    let from = required_str(&params, "from")?;
    let to = required_str(&params, "to")?;
    let st = Arc::clone(state);
    tokio::task::spawn_blocking(move || {
        let src = st.resolve_confined(&from)?;
        let dst = st.resolve_confined(&to)?;
        rename_entry(&src, &dst)
    })
    .await
    .map_err(join_err)??;
    Ok(json!({ "ok": true }))
}

async fn handle_workspace_load_state(state: &Arc<RemoteServerState>) -> DcResult<Value> {
    let st = Arc::clone(state);
    let ws = tokio::task::spawn_blocking(move || -> DcResult<WorkspaceState> {
        let mut guard = st.workspace_state.lock().map_err(|_| {
            DcError::new(
                DcErrorCode::Internal,
                "Remote workspace state lock poisoned",
            )
        })?;
        if guard.open_projects.is_empty() {
            let root = st.workspace_root();
            let _ = core_open_project(&mut guard, &root);
        }
        Ok(guard.clone())
    })
    .await
    .map_err(join_err)??;
    serde_json::to_value(ws).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_workspace_open_project(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    let raw_path = params
        .get("rootPath")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let attach = params
        .get("attach")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let st = Arc::clone(state);
    let ws = tokio::task::spawn_blocking(move || -> DcResult<WorkspaceState> {
        let target = match raw_path {
            Some(ref p) => st.resolve_confined(p)?,
            None => st.workspace_root(),
        };
        let mut guard = st.workspace_state.lock().map_err(|_| {
            DcError::new(
                DcErrorCode::Internal,
                "Remote workspace state lock poisoned",
            )
        })?;
        if attach {
            attach_project(&mut guard, &target)?;
        } else {
            core_open_project(&mut guard, &target)?;
        }
        Ok(guard.clone())
    })
    .await
    .map_err(join_err)??;
    serde_json::to_value(ws).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_copy_entry(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("fs.copy_entry")?;
    let from = required_str(&params, "from")?;
    let to = required_str(&params, "to")?;
    let st = Arc::clone(state);
    tokio::task::spawn_blocking(move || {
        let src = st.resolve_confined(&from)?;
        let dst = st.resolve_confined(&to)?;
        copy_entry(&src, &dst)
    })
    .await
    .map_err(join_err)??;
    Ok(json!({ "ok": true }))
}

async fn handle_move_entry(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("fs.move_entry")?;
    let from = required_str(&params, "from")?;
    let to = required_str(&params, "to")?;
    let st = Arc::clone(state);
    tokio::task::spawn_blocking(move || {
        let src = st.resolve_confined(&from)?;
        let dst = st.resolve_confined(&to)?;
        move_entry(&src, &dst)
    })
    .await
    .map_err(join_err)??;
    Ok(json!({ "ok": true }))
}

async fn handle_delete_entry(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("fs.delete_entry")?;
    let raw = required_str(&params, "path")?;
    let permanent = params
        .get("permanent")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let st = Arc::clone(state);
    let res = tokio::task::spawn_blocking(move || {
        let root = st.workspace_root();
        let target = st.resolve_confined(&raw)?;
        delete_entry(&target, permanent, Some(&root))
    })
    .await
    .map_err(join_err)??;
    serde_json::to_value(res).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_list_workspace_files(
    state: &Arc<RemoteServerState>,
    params: Value,
) -> DcResult<Value> {
    let query = params
        .get("query")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let limit = params
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(200)
        .clamp(1, 5000) as usize;
    let st = Arc::clone(state);
    let files = tokio::task::spawn_blocking(move || {
        let root = st.workspace_root();
        list_workspace_files(&root, &query, limit)
    })
    .await
    .map_err(join_err)??;
    serde_json::to_value(files).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

async fn handle_search_workspace(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    let search_id = params
        .get("searchId")
        .and_then(Value::as_str)
        .unwrap_or("default")
        .to_string();
    let options: WorkspaceSearchOptions =
        serde_json::from_value(params.get("options").cloned().unwrap_or(Value::Null))
            .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    let st = Arc::clone(state);

    let (total_hits, hits) = tokio::task::spawn_blocking(move || {
        let root = st.workspace_root();
        let collected = std::sync::Mutex::new(Vec::new());
        let stats = search_workspace(&root, &options, None, |hit| {
            if let Ok(val) = serde_json::to_value(&hit) {
                st.emit_event("search", &search_id, val);
            }
            if let Ok(mut guard) = collected.lock() {
                guard.push(hit);
            }
        })?;
        let out = collected.into_inner().unwrap_or_default();
        Ok::<_, DcError>((stats.total_hits, out))
    })
    .await
    .map_err(join_err)??;

    Ok(json!({
        "totalHits": total_hits,
        "hits": hits,
    }))
}

async fn handle_search_replace(state: &Arc<RemoteServerState>, params: Value) -> DcResult<Value> {
    state.require_trusted("search.replace")?;
    let options: WorkspaceSearchOptions =
        serde_json::from_value(params.get("options").cloned().unwrap_or(Value::Null))
            .map_err(|err| DcError::new(DcErrorCode::InvalidInput, err.to_string()))?;
    let replacement = params
        .get("replacement")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let selected_files: Option<Vec<String>> = params
        .get("selectedFiles")
        .and_then(|v| serde_json::from_value(v.clone()).ok());
    let st = Arc::clone(state);

    let summary = tokio::task::spawn_blocking(move || {
        let root = st.workspace_root();
        replace_in_files(
            &root,
            &options,
            &replacement,
            selected_files.as_deref(),
            None,
            None,
        )
    })
    .await
    .map_err(join_err)??;

    serde_json::to_value(summary).map_err(|e| DcError::new(DcErrorCode::Internal, e.to_string()))
}

pub fn required_str(params: &Value, key: &str) -> DcResult<String> {
    params
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Missing required string parameter '{key}'"),
            )
        })
}

pub fn path_is_inside(root: &Path, target: &Path) -> bool {
    resolve_confined_path(root, target).is_ok()
}
