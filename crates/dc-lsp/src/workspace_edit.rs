//! Confined, Workspace-Trust-checked preview and atomic execution of LSP `WorkspaceEdit`
//! payloads including `CreateFile`, `RenameFile`, and `DeleteFile` resource operations.

use crate::client::{file_uri_to_path, path_to_file_uri};
use crate::position::{DocumentRopeStore, apply_editor_text_edits};
use crate::protocol::{FileChangeType, LspFileEvent, LspWorkspaceEdit};
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_bytes, resolve_confined_path};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// LSP 3.17 resource operation inside `WorkspaceEdit.documentChanges`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum LspResourceOperation {
    #[serde(rename_all = "camelCase")]
    CreateFile {
        uri: String,
        #[serde(default)]
        overwrite: bool,
        #[serde(default)]
        ignore_if_exists: bool,
    },
    #[serde(rename_all = "camelCase")]
    RenameFile {
        old_uri: String,
        new_uri: String,
        #[serde(default)]
        overwrite: bool,
        #[serde(default)]
        ignore_if_exists: bool,
    },
    #[serde(rename_all = "camelCase")]
    DeleteFile {
        uri: String,
        #[serde(default)]
        recursive: bool,
        #[serde(default)]
        ignore_if_not_exists: bool,
    },
}

/// Preview summary of edits affecting a single file before the user confirms `workspace/applyEdit`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspWorkspaceEditFilePreview {
    pub uri: String,
    pub path: String,
    pub edit_count: usize,
    pub before_snippet: String,
    pub after_snippet: String,
}

/// Preview summary of a single `CreateFile` / `RenameFile` / `DeleteFile` operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspResourceOperationPreview {
    pub kind: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub target_path: Option<String>,
    pub detail: String,
}

/// Structured preview returned by `lsp_preview_workspace_edit` for UI confirmation dialogs.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LspWorkspaceEditPreview {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub label: Option<String>,
    #[serde(default)]
    pub file_edits: Vec<LspWorkspaceEditFilePreview>,
    #[serde(default)]
    pub resource_operations: Vec<LspResourceOperationPreview>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// Result of atomically applying a workspace edit on disk.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LspAppliedWorkspaceEdit {
    pub modified_paths: Vec<String>,
    pub created_paths: Vec<String>,
    pub renamed_paths: Vec<(String, String)>,
    pub deleted_paths: Vec<String>,
    pub watched_file_events: Vec<LspFileEvent>,
}

impl LspAppliedWorkspaceEdit {
    /// Returns a deduplicated list of all filesystem paths touched by this edit.
    #[must_use]
    pub fn all_touched_paths(&self) -> Vec<String> {
        let mut seen = BTreeSet::new();
        for p in &self.modified_paths {
            seen.insert(p.clone());
        }
        for p in &self.created_paths {
            seen.insert(p.clone());
        }
        for (old_p, new_p) in &self.renamed_paths {
            seen.insert(old_p.clone());
            seen.insert(new_p.clone());
        }
        for p in &self.deleted_paths {
            seen.insert(p.clone());
        }
        seen.into_iter().collect()
    }
}

fn confine_uri(workspace_root: &Path, uri: &str) -> DcResult<PathBuf> {
    let target = file_uri_to_path(uri).ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("invalid file URI in workspace edit: {uri}"),
        )
    })?;
    resolve_confined_path(workspace_root, &target)
}

fn truncate_preview_snippet(text: &str, max_lines: usize) -> String {
    let lines: Vec<&str> = text.lines().take(max_lines).collect();
    let mut joined = lines.join("\n");
    if text.lines().count() > max_lines {
        joined.push_str("\n...");
    }
    joined
}

/// Validates path confinement for every text edit and resource operation inside `edit` and builds
/// a human-readable before/after preview without mutating disk.
pub fn preview_workspace_edit(
    workspace_root: &Path,
    edit: &LspWorkspaceEdit,
    label: Option<String>,
    ropes: &DocumentRopeStore,
) -> DcResult<LspWorkspaceEditPreview> {
    let mut preview = LspWorkspaceEditPreview {
        label,
        file_edits: Vec::new(),
        resource_operations: Vec::new(),
        warnings: Vec::new(),
    };

    let mut created_set: BTreeSet<PathBuf> = BTreeSet::new();

    for op in &edit.resource_operations {
        match op {
            LspResourceOperation::CreateFile {
                uri,
                overwrite,
                ignore_if_exists,
            } => {
                let confined = confine_uri(workspace_root, uri)?;
                if confined.exists() && !*overwrite && !*ignore_if_exists {
                    preview.warnings.push(format!(
                        "File already exists: {}",
                        confined.to_string_lossy()
                    ));
                }
                created_set.insert(confined.clone());
                preview
                    .resource_operations
                    .push(LspResourceOperationPreview {
                        kind: "create".to_owned(),
                        path: confined.to_string_lossy().into_owned(),
                        target_path: None,
                        detail: if *overwrite {
                            "Create file (overwrite)".to_owned()
                        } else {
                            "Create file".to_owned()
                        },
                    });
            }
            LspResourceOperation::RenameFile {
                old_uri,
                new_uri,
                overwrite,
                ignore_if_exists,
            } => {
                let old_path = confine_uri(workspace_root, old_uri)?;
                let new_path = confine_uri(workspace_root, new_uri)?;
                if !old_path.exists() {
                    preview.warnings.push(format!(
                        "Rename source does not exist: {}",
                        old_path.to_string_lossy()
                    ));
                }
                if new_path.exists() && !*overwrite && !*ignore_if_exists {
                    preview.warnings.push(format!(
                        "Rename target already exists: {}",
                        new_path.to_string_lossy()
                    ));
                }
                preview
                    .resource_operations
                    .push(LspResourceOperationPreview {
                        kind: "rename".to_owned(),
                        path: old_path.to_string_lossy().into_owned(),
                        target_path: Some(new_path.to_string_lossy().into_owned()),
                        detail: format!(
                            "Rename {} -> {}",
                            old_path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("file"),
                            new_path
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("file")
                        ),
                    });
            }
            LspResourceOperation::DeleteFile {
                uri,
                recursive,
                ignore_if_not_exists,
            } => {
                let confined = confine_uri(workspace_root, uri)?;
                if !confined.exists() && !*ignore_if_not_exists {
                    preview.warnings.push(format!(
                        "Delete target does not exist: {}",
                        confined.to_string_lossy()
                    ));
                }
                preview
                    .resource_operations
                    .push(LspResourceOperationPreview {
                        kind: "delete".to_owned(),
                        path: confined.to_string_lossy().into_owned(),
                        target_path: None,
                        detail: if *recursive {
                            "Delete recursively".to_owned()
                        } else {
                            "Delete file".to_owned()
                        },
                    });
            }
        }
    }

    for (uri, edits) in &edit.changes {
        if edits.is_empty() {
            continue;
        }
        let confined = confine_uri(workspace_root, uri)?;
        let original = if let Some(open_rope) = ropes.get_open(uri) {
            open_rope.to_string()
        } else if confined.is_file() {
            std::fs::read_to_string(&confined).map_err(|err| DcError::from_io(err, &confined))?
        } else if created_set.contains(&confined) {
            String::new()
        } else {
            return Err(DcError::with_path(
                DcErrorCode::NotFound,
                "Target file in workspace edit does not exist",
                &confined,
            ));
        };
        let updated = apply_editor_text_edits(&original, edits);
        preview.file_edits.push(LspWorkspaceEditFilePreview {
            uri: uri.clone(),
            path: confined.to_string_lossy().into_owned(),
            edit_count: edits.len(),
            before_snippet: truncate_preview_snippet(&original, 20),
            after_snippet: truncate_preview_snippet(&updated, 20),
        });
    }

    Ok(preview)
}

/// Applies all text edits and `CreateFile` / `RenameFile` / `DeleteFile` resource operations
/// atomically inside `workspace_root` with strict symlink-safe path confinement.
///
/// Callers MUST verify Workspace Trust before invoking this function.
pub fn apply_workspace_edit_confined(
    workspace_root: &Path,
    edit: &LspWorkspaceEdit,
) -> DcResult<LspAppliedWorkspaceEdit> {
    // Phase 1: Validate EVERY path before mutating anything on disk.
    let mut validated_ops: Vec<ValidatedResourceOp> =
        Vec::with_capacity(edit.resource_operations.len());
    let mut pending_creates: BTreeSet<PathBuf> = BTreeSet::new();

    for op in &edit.resource_operations {
        match op {
            LspResourceOperation::CreateFile {
                uri,
                overwrite,
                ignore_if_exists,
            } => {
                let path = confine_uri(workspace_root, uri)?;
                if path.exists() && !*overwrite && !*ignore_if_exists {
                    return Err(DcError::with_path(
                        DcErrorCode::InvalidInput,
                        "Refusing to overwrite existing file in LSP CreateFile",
                        &path,
                    ));
                }
                pending_creates.insert(path.clone());
                validated_ops.push(ValidatedResourceOp::Create {
                    path,
                    overwrite: *overwrite,
                    ignore_if_exists: *ignore_if_exists,
                });
            }
            LspResourceOperation::RenameFile {
                old_uri,
                new_uri,
                overwrite,
                ignore_if_exists,
            } => {
                let old_path = confine_uri(workspace_root, old_uri)?;
                let new_path = confine_uri(workspace_root, new_uri)?;
                if !old_path.exists() && !pending_creates.contains(&old_path) {
                    return Err(DcError::with_path(
                        DcErrorCode::NotFound,
                        "Source path for LSP RenameFile does not exist",
                        &old_path,
                    ));
                }
                if new_path.exists() && !*overwrite && !*ignore_if_exists {
                    return Err(DcError::with_path(
                        DcErrorCode::InvalidInput,
                        "Refusing to overwrite existing target in LSP RenameFile",
                        &new_path,
                    ));
                }
                validated_ops.push(ValidatedResourceOp::Rename {
                    old_path,
                    new_path,
                    overwrite: *overwrite,
                    ignore_if_exists: *ignore_if_exists,
                });
            }
            LspResourceOperation::DeleteFile {
                uri,
                recursive,
                ignore_if_not_exists,
            } => {
                let path = confine_uri(workspace_root, uri)?;
                if !path.exists() && !*ignore_if_not_exists {
                    return Err(DcError::with_path(
                        DcErrorCode::NotFound,
                        "Target path for LSP DeleteFile does not exist",
                        &path,
                    ));
                }
                validated_ops.push(ValidatedResourceOp::Delete {
                    path,
                    recursive: *recursive,
                    ignore_if_not_exists: *ignore_if_not_exists,
                });
            }
        }
    }

    let mut validated_text_targets: BTreeMap<PathBuf, Vec<crate::protocol::LspTextEdit>> =
        BTreeMap::new();
    for (uri, file_edits) in &edit.changes {
        if file_edits.is_empty() {
            continue;
        }
        let confined = confine_uri(workspace_root, uri)?;
        validated_text_targets
            .entry(confined)
            .or_default()
            .extend(file_edits.iter().cloned());
    }

    let mut result = LspAppliedWorkspaceEdit::default();

    // Phase 2: Execute CreateFile operations first so subsequent text edits can populate created files.
    for op in &validated_ops {
        if let ValidatedResourceOp::Create {
            path,
            overwrite,
            ignore_if_exists,
        } = op
        {
            if path.exists() {
                if *ignore_if_exists && !*overwrite {
                    continue;
                }
                if !*overwrite {
                    continue;
                }
            }
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
            }
            atomic_write_bytes(path, b"")?;
            let path_str = path.to_string_lossy().into_owned();
            result.created_paths.push(path_str);
            result.watched_file_events.push(LspFileEvent {
                uri: path_to_file_uri(path),
                change_type: FileChangeType::Created,
            });
        }
    }

    // Phase 3: Apply text edits (in Editor scalar coordinates) atomically.
    let mut staged: Vec<(PathBuf, String)> = Vec::with_capacity(validated_text_targets.len());
    for (path, file_edits) in &validated_text_targets {
        let original = if path.is_file() {
            std::fs::read_to_string(path).map_err(|err| DcError::from_io(err, path))?
        } else {
            return Err(DcError::with_path(
                DcErrorCode::NotFound,
                "Target file for LSP text edit does not exist",
                path,
            ));
        };
        let updated = apply_editor_text_edits(&original, file_edits);
        staged.push((path.clone(), updated));
    }

    for (path, content) in staged {
        atomic_write_bytes(&path, content.as_bytes())?;
        result
            .modified_paths
            .push(path.to_string_lossy().into_owned());
        result.watched_file_events.push(LspFileEvent {
            uri: path_to_file_uri(&path),
            change_type: FileChangeType::Changed,
        });
    }

    // Phase 4: Execute RenameFile and DeleteFile operations.
    for op in &validated_ops {
        match op {
            ValidatedResourceOp::Create { .. } => {}
            ValidatedResourceOp::Rename {
                old_path,
                new_path,
                overwrite,
                ignore_if_exists,
            } => {
                if new_path.exists() {
                    if *ignore_if_exists && !*overwrite {
                        continue;
                    }
                    if *overwrite {
                        if new_path.is_dir() {
                            std::fs::remove_dir_all(new_path)
                                .map_err(|err| DcError::from_io(err, new_path))?;
                        } else {
                            std::fs::remove_file(new_path)
                                .map_err(|err| DcError::from_io(err, new_path))?;
                        }
                    }
                }
                if let Some(parent) = new_path.parent() {
                    std::fs::create_dir_all(parent).map_err(|err| DcError::from_io(err, parent))?;
                }
                std::fs::rename(old_path, new_path)
                    .map_err(|err| DcError::from_io(err, old_path))?;
                result.renamed_paths.push((
                    old_path.to_string_lossy().into_owned(),
                    new_path.to_string_lossy().into_owned(),
                ));
                result.watched_file_events.push(LspFileEvent {
                    uri: path_to_file_uri(old_path),
                    change_type: FileChangeType::Deleted,
                });
                result.watched_file_events.push(LspFileEvent {
                    uri: path_to_file_uri(new_path),
                    change_type: FileChangeType::Created,
                });
            }
            ValidatedResourceOp::Delete {
                path,
                recursive,
                ignore_if_not_exists,
            } => {
                if !path.exists() {
                    if *ignore_if_not_exists {
                        continue;
                    }
                    return Err(DcError::with_path(
                        DcErrorCode::NotFound,
                        "Target path for LSP DeleteFile does not exist",
                        path,
                    ));
                }
                if path.is_dir() {
                    if *recursive {
                        std::fs::remove_dir_all(path).map_err(|err| DcError::from_io(err, path))?;
                    } else {
                        std::fs::remove_dir(path).map_err(|err| DcError::from_io(err, path))?;
                    }
                } else {
                    std::fs::remove_file(path).map_err(|err| DcError::from_io(err, path))?;
                }
                result
                    .deleted_paths
                    .push(path.to_string_lossy().into_owned());
                result.watched_file_events.push(LspFileEvent {
                    uri: path_to_file_uri(path),
                    change_type: FileChangeType::Deleted,
                });
            }
        }
    }

    Ok(result)
}

enum ValidatedResourceOp {
    Create {
        path: PathBuf,
        overwrite: bool,
        ignore_if_exists: bool,
    },
    Rename {
        old_path: PathBuf,
        new_path: PathBuf,
        overwrite: bool,
        ignore_if_exists: bool,
    },
    Delete {
        path: PathBuf,
        recursive: bool,
        ignore_if_not_exists: bool,
    },
}
