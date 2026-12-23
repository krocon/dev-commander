use super::host::{
    IdeMcpHostImpl, ensure_not_ai_ignored, load_ai_ignore, paths_match, rel_display_path,
};
use super::join_err;
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_mcp::{IdeMcpHost, IdeMcpServerEvent};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;
use tokio::sync::broadcast;

const MAX_BUFFER_TOOL_BYTES: usize = 256 * 1024;

impl IdeMcpHostImpl {
    pub(super) fn tool_get_open_files(&self) -> DcResult<Value> {
        let ws = self.active_workspace_root();
        let rules = ws.as_deref().map(load_ai_ignore);
        let active_id = self.active_buffer_id();
        let order: Vec<String> = self
            .editor_order
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let titles: HashMap<String, String> = self
            .editor_titles
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let handles: HashMap<String, _> = self.editors.snapshot_handles().into_iter().collect();

        let mut ids = order;
        for k in handles.keys() {
            if !ids.contains(k) {
                ids.push(k.clone());
            }
        }

        let mut files = Vec::new();
        for id in ids {
            let Some(handle) = handles.get(&id) else {
                continue;
            };
            let Ok(session) = handle.lock() else {
                continue;
            };
            let abs_path = session.document().path().map(Path::to_path_buf);
            if let (Some(ws_root), Some(p), Some(r)) = (&ws, &abs_path, &rules) {
                let rel = rel_display_path(ws_root, p);
                if r.is_ignored(&rel) {
                    continue;
                }
            }
            let display_path = match (&ws, &abs_path) {
                (Some(ws_root), Some(p)) => Some(rel_display_path(ws_root, p)),
                (_, Some(p)) => Some(p.to_string_lossy().into_owned()),
                _ => None,
            };
            files.push(json!({
                "bufferId": id,
                "title": titles.get(&id).cloned().unwrap_or_else(|| id.clone()),
                "path": display_path,
                "language": format!("{:?}", session.language()),
                "dirty": session.is_dirty(),
                "lineCount": session.line_count(),
                "active": active_id.as_deref() == Some(id.as_str()),
            }));
        }

        Ok(json!({
            "workspaceRoot": ws.map(|p| p.to_string_lossy().into_owned()),
            "openFiles": files
        }))
    }

    pub(super) fn tool_get_active_file(&self) -> DcResult<Value> {
        let ws = self.active_workspace_root();
        let Some(active_id) = self.active_buffer_id() else {
            return Ok(json!({ "active": null }));
        };
        let title = self
            .editor_titles
            .lock()
            .ok()
            .and_then(|t| t.get(&active_id).cloned())
            .unwrap_or_else(|| active_id.clone());
        let Some(handle) = self.editors.get(&active_id) else {
            return Ok(json!({ "active": null }));
        };
        let session = handle
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "editor state lock poisoned"))?;
        let path_str = if let Some(p) = session.document().path() {
            if let Some(ref ws_root) = ws {
                ensure_not_ai_ignored(ws_root, p)?;
                Some(rel_display_path(ws_root, p))
            } else {
                Some(p.to_string_lossy().into_owned())
            }
        } else {
            None
        };
        let caret = session.primary_caret();
        Ok(json!({
            "bufferId": active_id,
            "title": title,
            "path": path_str,
            "language": format!("{:?}", session.language()),
            "dirty": session.is_dirty(),
            "lineCount": session.line_count(),
            "caret": { "line": caret.head.line + 1, "column": caret.head.column + 1 },
            "anchor": { "line": caret.anchor.line + 1, "column": caret.anchor.column + 1 },
            "hasSelection": caret.head != caret.anchor,
        }))
    }

    pub(super) fn tool_get_selection(&self) -> DcResult<Value> {
        let ws = self.active_workspace_root();
        let Some(active_id) = self.active_buffer_id() else {
            return Ok(json!({ "selection": "", "hasSelection": false }));
        };
        let Some(handle) = self.editors.get(&active_id) else {
            return Ok(json!({ "selection": "", "hasSelection": false }));
        };
        let session = handle
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "editor state lock poisoned"))?;
        let path_str = if let Some(p) = session.document().path() {
            if let Some(ref ws_root) = ws {
                ensure_not_ai_ignored(ws_root, p)?;
                Some(rel_display_path(ws_root, p))
            } else {
                Some(p.to_string_lossy().into_owned())
            }
        } else {
            None
        };
        let caret = session.primary_caret();
        let selected = session.get_selected_texts().join("\n");
        let (start, end) =
            if (caret.anchor.line, caret.anchor.column) <= (caret.head.line, caret.head.column) {
                (caret.anchor, caret.head)
            } else {
                (caret.head, caret.anchor)
            };
        Ok(json!({
            "bufferId": active_id,
            "path": path_str,
            "hasSelection": !selected.is_empty(),
            "startLine": start.line + 1,
            "startColumn": start.column + 1,
            "endLine": end.line + 1,
            "endColumn": end.column + 1,
            "text": selected,
        }))
    }

    pub(super) async fn tool_get_buffer_content(&self, arguments: &Value) -> DcResult<Value> {
        let ws = self.active_workspace_root();
        let req_path = arguments
            .get("path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let start_line = arguments
            .get("startLine")
            .and_then(Value::as_u64)
            .map(|v| v.max(1) as usize);
        let end_line = arguments
            .get("endLine")
            .and_then(Value::as_u64)
            .map(|v| v.max(1) as usize);

        let (display_path, dirty, from_open_buffer, full_text) = if let Some(p_str) = req_path {
            let ws_root = self.require_workspace()?;
            let confined = self.resolve_confined_allowed(&ws_root, p_str)?;
            let rel = rel_display_path(&ws_root, &confined);
            let open_hit = self
                .editors
                .snapshot_handles()
                .into_iter()
                .find_map(|(_, h)| {
                    let s = h.lock().ok()?;
                    if s.document()
                        .path()
                        .is_some_and(|p| paths_match(p, &confined))
                    {
                        Some((s.is_dirty(), s.text()))
                    } else {
                        None
                    }
                });
            if let Some((is_dirty, text)) = open_hit {
                (rel, is_dirty, true, text)
            } else {
                let disk_path = confined.clone();
                let disk_text = tokio::task::spawn_blocking(move || {
                    let meta = std::fs::metadata(&disk_path)
                        .map_err(|e| DcError::from_io(e, &disk_path))?;
                    if meta.len() > 8 * 1024 * 1024 {
                        return Err(DcError::new(
                            DcErrorCode::InvalidInput,
                            "File exceeds 8 MiB MCP buffer read cap",
                        ));
                    }
                    std::fs::read_to_string(&disk_path).map_err(|e| DcError::from_io(e, &disk_path))
                })
                .await
                .map_err(join_err)??;
                (rel, false, false, disk_text)
            }
        } else {
            let active_id = self.active_buffer_id().ok_or_else(|| {
                DcError::new(DcErrorCode::NotFound, "No active editor buffer open")
            })?;
            let handle = self.editors.get(&active_id).ok_or_else(|| {
                DcError::new(DcErrorCode::NotFound, "Active editor buffer not found")
            })?;
            let session = handle
                .lock()
                .map_err(|_| DcError::new(DcErrorCode::Internal, "editor state lock poisoned"))?;
            let rel = if let Some(p) = session.document().path() {
                if let Some(ref ws_root) = ws {
                    ensure_not_ai_ignored(ws_root, p)?;
                    rel_display_path(ws_root, p)
                } else {
                    p.to_string_lossy().into_owned()
                }
            } else {
                active_id.clone()
            };
            (rel, session.is_dirty(), true, session.text())
        };

        let all_lines: Vec<&str> = full_text.lines().collect();
        let total_lines = all_lines.len();
        let s_idx = start_line.unwrap_or(1).saturating_sub(1).min(total_lines);
        let e_idx = end_line.unwrap_or(total_lines).min(total_lines);
        let mut sliced = if s_idx < e_idx {
            all_lines[s_idx..e_idx].join("\n")
        } else {
            String::new()
        };
        let mut truncated = false;
        if sliced.len() > MAX_BUFFER_TOOL_BYTES {
            let mut cut = MAX_BUFFER_TOOL_BYTES;
            while cut > 0 && !sliced.is_char_boundary(cut) {
                cut -= 1;
            }
            sliced.truncate(cut);
            truncated = true;
        }

        Ok(json!({
            "path": display_path,
            "dirty": dirty,
            "fromOpenBuffer": from_open_buffer,
            "totalLines": total_lines,
            "startLine": s_idx + 1,
            "endLine": e_idx,
            "truncated": truncated,
            "content": sliced,
        }))
    }

    pub(super) fn tool_open_file(
        &self,
        arguments: &Value,
        event_tx: &broadcast::Sender<IdeMcpServerEvent>,
    ) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let raw_path = arguments
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Missing required 'path'"))?;
        let confined = self.resolve_confined_allowed(&ws_root, raw_path)?;
        if !confined.is_file() {
            return Err(DcError::with_path(
                DcErrorCode::NotFound,
                "Target file does not exist",
                &confined,
            ));
        }
        let line = arguments
            .get("line")
            .and_then(Value::as_u64)
            .map(|v| v.max(1) as u32);
        let column = arguments
            .get("column")
            .and_then(Value::as_u64)
            .map(|v| v.max(1) as u32);
        let abs_str = confined.to_string_lossy().into_owned();
        let rel = rel_display_path(&ws_root, &confined);
        let _ = self.sync_abs_path_to_lsp(&confined);
        let _ = event_tx.send(IdeMcpServerEvent::OpenFileRequested {
            path: abs_str.clone(),
            line,
            column,
        });
        Ok(json!({
            "opened": rel,
            "absolutePath": abs_str,
            "line": line,
            "column": column,
        }))
    }

    pub(super) async fn tool_show_diff(
        &self,
        arguments: &Value,
        event_tx: &broadcast::Sender<IdeMcpServerEvent>,
    ) -> DcResult<Value> {
        let right_content = arguments
            .get("rightContent")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                DcError::new(DcErrorCode::InvalidInput, "Missing required 'rightContent'")
            })?
            .to_string();

        let explicit_left = arguments
            .get("leftContent")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let req_path = arguments
            .get("path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let (left_content, display_path) = if let Some(left) = explicit_left {
            (left, req_path.map(ToOwned::to_owned))
        } else if let Some(p_str) = req_path {
            let ws_root = self.require_workspace()?;
            let confined = self.resolve_confined_allowed(&ws_root, p_str)?;
            let rel = rel_display_path(&ws_root, &confined);
            let open_text = self
                .editors
                .snapshot_handles()
                .into_iter()
                .find_map(|(_, h)| {
                    let s = h.lock().ok()?;
                    s.document()
                        .path()
                        .is_some_and(|p| paths_match(p, &confined))
                        .then(|| s.text())
                });
            let left = if let Some(t) = open_text {
                t
            } else {
                let p_owned = confined.clone();
                tokio::task::spawn_blocking(move || std::fs::read_to_string(&p_owned))
                    .await
                    .map_err(join_err)?
                    .unwrap_or_default()
            };
            (left, Some(rel))
        } else {
            (String::new(), None)
        };

        let title = arguments
            .get("title")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| {
                display_path
                    .as_deref()
                    .map(|p| format!("MCP Diff Preview: {p}"))
                    .unwrap_or_else(|| "MCP Diff Preview".to_string())
            });
        let left_label = arguments
            .get("leftLabel")
            .and_then(Value::as_str)
            .unwrap_or("Current")
            .to_string();
        let right_label = arguments
            .get("rightLabel")
            .and_then(Value::as_str)
            .unwrap_or("Proposed")
            .to_string();

        let _ = event_tx.send(IdeMcpServerEvent::ShowDiffRequested {
            title: title.clone(),
            left_label,
            right_label,
            left_content,
            right_content,
            file_path: display_path.clone(),
        });

        Ok(json!({
            "diffOpened": true,
            "title": title,
            "path": display_path,
        }))
    }
}
