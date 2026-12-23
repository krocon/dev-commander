use super::helpers::title_for_path;
use super::{sync_session_mutations_to_lsp, sync_session_open_to_lsp, sync_session_save_to_lsp};
use crate::editor_bookmarks::paths_match;
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_bytes};
use dc_editor_core::{BatchTextEdit, EditorPosition, EditorSessionStore};
use dc_lsp::{
    FileChangeType, LspAppliedWorkspaceEdit, LspFileEvent, LspOrchestrator, LspWorkspaceEdit,
    ValidatedEditStep, apply_editor_text_edits, path_to_file_uri, validate_workspace_edit_steps,
};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Applies an LSP [`LspWorkspaceEdit`] in exact `documentChanges` execution order while protecting
/// open dirty `EditorSession` buffers from stale-disk corruption and data loss.
///
/// - **Open dirty buffers (`dirty == true`):** text edits are applied strictly in-memory via
///   `EditorSession::apply_batch_edits` (atomic undo entry + immediate incremental LSP sync),
///   preserving unsaved user edits without overwriting disk or reloading from stale disk content.
/// - **Open clean buffers (`dirty == false`):** text edits are applied via
///   `EditorSession::apply_batch_edits` (undoable + immediate incremental LSP sync) and atomically
///   saved to disk so cross-file refactors remain synchronized on disk.
/// - **Closed files & resource operations (`CreateFile` / `RenameFile` / `DeleteFile`):** executed
///   with strict symlink-safe path confinement, keeping open session paths/LSP sync coherent across
///   renames and deletions.
pub(crate) fn apply_workspace_edit_with_open_buffers(
    workspace_root: &Path,
    edit: &LspWorkspaceEdit,
    editors: &Arc<EditorSessionStore>,
    editor_titles: &Arc<Mutex<HashMap<String, String>>>,
    lsp: &Arc<LspOrchestrator>,
) -> DcResult<LspAppliedWorkspaceEdit> {
    let handles = editors.snapshot_handles();

    // Collect open buffer paths (both raw and canonicalized) so Phase-1 validation sees open files.
    let mut open_paths: BTreeSet<PathBuf> = BTreeSet::new();
    for (_, handle) in &handles {
        if let Ok(session) = handle.lock()
            && let Some(p) = session.document().path()
        {
            open_paths.insert(p.to_path_buf());
            if let Ok(canon) = dc_core::canonicalize(p) {
                open_paths.insert(canon);
            }
        }
    }

    // Phase 1: Validate confinement + virtual preconditions BEFORE mutating any buffer or file!
    let steps = validate_workspace_edit_steps(workspace_root, edit, &open_paths)?;

    // Also pre-check writability of any open buffer targeted by text edits.
    for step in &steps {
        if let ValidatedEditStep::TextEdits { path, .. } = step {
            for (_, handle) in &handles {
                if let Ok(session) = handle.lock()
                    && session
                        .document()
                        .path()
                        .is_some_and(|p| paths_match(p, path))
                {
                    session.enforce_writable()?;
                }
            }
        }
    }

    let mut result = LspAppliedWorkspaceEdit::default();

    // Phase 2: Execute every validated step in exact LSP order.
    for step in steps {
        match step {
            ValidatedEditStep::Create {
                path,
                overwrite,
                ignore_if_exists,
            } => {
                if path.exists() {
                    if ignore_if_exists && !overwrite {
                        continue;
                    }
                    if !overwrite {
                        continue;
                    }
                }
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
                }
                atomic_write_bytes(&path, b"")?;
                if overwrite {
                    for (_, handle) in &handles {
                        if let Ok(mut session) = handle.lock()
                            && !session.is_dirty()
                            && session
                                .document()
                                .path()
                                .is_some_and(|p| paths_match(p, &path))
                        {
                            let enc = session.encoding();
                            if session.reopen_with_encoding(enc).is_ok() {
                                sync_session_open_to_lsp(&mut session, lsp);
                            }
                        }
                    }
                }
                result
                    .created_paths
                    .push(path.to_string_lossy().into_owned());
                result.watched_file_events.push(LspFileEvent {
                    uri: path_to_file_uri(&path),
                    change_type: FileChangeType::Created,
                });
            }
            ValidatedEditStep::TextEdits { path, edits, .. } => {
                let matching_handles: Vec<(String, _)> = handles
                    .iter()
                    .filter(|(_, h)| {
                        h.lock().ok().is_some_and(|s| {
                            s.document().path().is_some_and(|p| paths_match(p, &path))
                        })
                    })
                    .map(|(id, h)| (id.clone(), Arc::clone(h)))
                    .collect();

                if !matching_handles.is_empty() {
                    let batch: Vec<BatchTextEdit> = edits
                        .iter()
                        .map(|e| BatchTextEdit {
                            start: EditorPosition::new(
                                e.range.start.line.max(1) as usize,
                                e.range.start.column.max(1) as usize,
                            ),
                            end: EditorPosition::new(
                                e.range.end.line.max(1) as usize,
                                e.range.end.column.max(1) as usize,
                            ),
                            new_text: e.new_text.clone(),
                            utf16_columns: false,
                        })
                        .collect();

                    let mut any_saved_to_disk = false;
                    for (_, handle) in matching_handles {
                        if let Ok(mut session) = handle.lock() {
                            let was_dirty = session.is_dirty();
                            session.apply_batch_edits(&batch, None);
                            sync_session_mutations_to_lsp(&mut session, lsp);
                            if !was_dirty {
                                session.atomic_save(None)?;
                                sync_session_save_to_lsp(&mut session, lsp);
                                any_saved_to_disk = true;
                            }
                        }
                    }
                    result
                        .modified_paths
                        .push(path.to_string_lossy().into_owned());
                    if any_saved_to_disk {
                        result.watched_file_events.push(LspFileEvent {
                            uri: path_to_file_uri(&path),
                            change_type: FileChangeType::Changed,
                        });
                    }
                } else {
                    let original = if path.is_file() {
                        std::fs::read_to_string(&path)
                            .map_err(|err| DcError::from_io(err, &path))?
                    } else {
                        return Err(DcError::with_path(
                            DcErrorCode::NotFound,
                            "Target file for LSP text edit does not exist",
                            &path,
                        ));
                    };
                    let updated = apply_editor_text_edits(&original, &edits);
                    atomic_write_bytes(&path, updated.as_bytes())?;
                    result
                        .modified_paths
                        .push(path.to_string_lossy().into_owned());
                    result.watched_file_events.push(LspFileEvent {
                        uri: path_to_file_uri(&path),
                        change_type: FileChangeType::Changed,
                    });
                }
            }
            ValidatedEditStep::Rename {
                old_path,
                new_path,
                overwrite,
                ignore_if_exists,
            } => {
                if new_path.exists() {
                    if ignore_if_exists && !overwrite {
                        continue;
                    }
                    if overwrite {
                        if new_path.is_dir() {
                            std::fs::remove_dir_all(&new_path)
                                .map_err(|err| DcError::from_io(err, &new_path))?;
                        } else {
                            std::fs::remove_file(&new_path)
                                .map_err(|err| DcError::from_io(err, &new_path))?;
                        }
                    }
                }
                if let Some(parent) = new_path.parent() {
                    std::fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
                }
                let old_uri = path_to_file_uri(&old_path);
                let matching_sessions: Vec<(String, String, _)> = handles
                    .iter()
                    .filter_map(|(id, h)| {
                        let s = h.lock().ok()?;
                        let doc_path = s.document().path()?;
                        if paths_match(doc_path, &old_path) {
                            Some((id.clone(), path_to_file_uri(doc_path), Arc::clone(h)))
                        } else {
                            None
                        }
                    })
                    .collect();
                if old_path.exists() {
                    std::fs::rename(&old_path, &new_path)
                        .map_err(|err| DcError::from_io(err, &old_path))?;
                }
                for (id, session_old_uri, handle) in matching_sessions {
                    if let Ok(mut session) = handle.lock() {
                        lsp.sync_close_document(&session_old_uri);
                        if session_old_uri != old_uri {
                            lsp.sync_close_document(&old_uri);
                        }
                        session.rename_path(new_path.clone());
                        if let Ok(mut titles_guard) = editor_titles.lock() {
                            titles_guard.insert(id, title_for_path(&new_path));
                        }
                        sync_session_open_to_lsp(&mut session, lsp);
                    }
                }
                result.renamed_paths.push((
                    old_path.to_string_lossy().into_owned(),
                    new_path.to_string_lossy().into_owned(),
                ));
                result.watched_file_events.push(LspFileEvent {
                    uri: old_uri,
                    change_type: FileChangeType::Deleted,
                });
                result.watched_file_events.push(LspFileEvent {
                    uri: path_to_file_uri(&new_path),
                    change_type: FileChangeType::Created,
                });
            }
            ValidatedEditStep::Delete {
                path,
                recursive,
                ignore_if_not_exists,
            } => {
                if !path.exists() {
                    if ignore_if_not_exists {
                        continue;
                    }
                    return Err(DcError::with_path(
                        DcErrorCode::NotFound,
                        "Target path for LSP DeleteFile does not exist",
                        &path,
                    ));
                }
                let deleted_uri = path_to_file_uri(&path);
                let matching_uris: Vec<String> = handles
                    .iter()
                    .filter_map(|(_, h)| {
                        let s = h.lock().ok()?;
                        let doc_path = s.document().path()?;
                        if paths_match(doc_path, &path) {
                            Some(path_to_file_uri(doc_path))
                        } else {
                            None
                        }
                    })
                    .collect();
                if path.is_dir() {
                    if recursive {
                        std::fs::remove_dir_all(&path)
                            .map_err(|err| DcError::from_io(err, &path))?;
                    } else {
                        std::fs::remove_dir(&path).map_err(|err| DcError::from_io(err, &path))?;
                    }
                } else {
                    std::fs::remove_file(&path).map_err(|err| DcError::from_io(err, &path))?;
                }
                if !matching_uris.is_empty() {
                    for session_uri in matching_uris {
                        lsp.sync_close_document(&session_uri);
                    }
                    lsp.sync_close_document(&deleted_uri);
                }
                result
                    .deleted_paths
                    .push(path.to_string_lossy().into_owned());
                result.watched_file_events.push(LspFileEvent {
                    uri: deleted_uri,
                    change_type: FileChangeType::Deleted,
                });
            }
        }
    }

    Ok(result)
}
