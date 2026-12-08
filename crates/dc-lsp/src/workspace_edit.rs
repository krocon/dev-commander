//! Confined, Workspace-Trust-checked preview and ordered atomic execution of LSP `WorkspaceEdit`
//! payloads including `CreateFile`, `RenameFile`, and `DeleteFile` resource operations.

use crate::client::{file_uri_to_path, path_to_file_uri};
use crate::position::{DocumentRopeStore, apply_editor_text_edits};
use crate::protocol::{FileChangeType, LspFileEvent, LspTextEdit, LspWorkspaceEdit};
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

/// Typed operation kind rendered in `LspResourceOperationPreview`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum LspResourceOperationKind {
    CreateFile,
    RenameFile,
    DeleteFile,
}

/// A single ordered operation inside `WorkspaceEdit.documentChanges`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "stepKind", rename_all = "camelCase")]
pub enum LspDocumentChangeStep {
    #[serde(rename_all = "camelCase")]
    TextEdits {
        uri: String,
        edits: Vec<LspTextEdit>,
    },
    #[serde(rename_all = "camelCase")]
    ResourceOp { operation: LspResourceOperation },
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
    pub kind: LspResourceOperationKind,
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

/// Result of atomically applying a workspace edit.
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

/// A pre-validated, path-confined execution step produced by [`validate_workspace_edit_steps`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidatedEditStep {
    Create {
        path: PathBuf,
        overwrite: bool,
        ignore_if_exists: bool,
    },
    TextEdits {
        uri: String,
        path: PathBuf,
        edits: Vec<LspTextEdit>,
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

/// Resolves the ordered sequence of steps for `edit`.
///
/// When `edit.ordered_operations` is populated (parsed from `WorkspaceEdit.documentChanges`),
/// its exact LSP sequence is preserved verbatim. Otherwise falls back to the legacy ordering
/// (`CreateFile` -> `changes` text edits -> `RenameFile` / `DeleteFile`).
#[must_use]
pub fn effective_ordered_steps(edit: &LspWorkspaceEdit) -> Vec<LspDocumentChangeStep> {
    if !edit.ordered_operations.is_empty() {
        return edit.ordered_operations.clone();
    }

    let mut steps = Vec::new();
    for op in &edit.resource_operations {
        if matches!(op, LspResourceOperation::CreateFile { .. }) {
            steps.push(LspDocumentChangeStep::ResourceOp {
                operation: op.clone(),
            });
        }
    }
    for (uri, edits) in &edit.changes {
        if !edits.is_empty() {
            steps.push(LspDocumentChangeStep::TextEdits {
                uri: uri.clone(),
                edits: edits.clone(),
            });
        }
    }
    for op in &edit.resource_operations {
        if !matches!(op, LspResourceOperation::CreateFile { .. }) {
            steps.push(LspDocumentChangeStep::ResourceOp {
                operation: op.clone(),
            });
        }
    }
    steps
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

fn virtual_read(
    path: &Path,
    uri: &str,
    virtual_files: &BTreeMap<PathBuf, Option<String>>,
    ropes: &DocumentRopeStore,
) -> DcResult<Option<String>> {
    if let Some(entry) = virtual_files.get(path) {
        return Ok(entry.clone());
    }
    if let Some(open_rope) = ropes.get_open(uri) {
        return Ok(Some(open_rope.to_string()));
    }
    let canonical_uri = path_to_file_uri(path);
    if canonical_uri != uri
        && let Some(open_rope) = ropes.get_open(&canonical_uri)
    {
        return Ok(Some(open_rope.to_string()));
    }
    if path.is_file() {
        let disk = std::fs::read_to_string(path).map_err(|err| DcError::from_io(err, path))?;
        return Ok(Some(disk));
    }
    Ok(None)
}

fn virtual_exists(
    path: &Path,
    uri: &str,
    virtual_files: &BTreeMap<PathBuf, Option<String>>,
    ropes: &DocumentRopeStore,
) -> bool {
    if let Some(entry) = virtual_files.get(path) {
        return entry.is_some();
    }
    if ropes.get_open(uri).is_some() {
        return true;
    }
    path.exists()
}

/// Validates path confinement and virtual-filesystem preconditions for every step in `edit`
/// BEFORE mutating any open editor buffer or disk file.
pub fn validate_workspace_edit_steps(
    workspace_root: &Path,
    edit: &LspWorkspaceEdit,
    open_paths: &BTreeSet<PathBuf>,
) -> DcResult<Vec<ValidatedEditStep>> {
    // Defense-in-depth: verify path confinement for every URI in `changes` and `resource_operations`
    // even when `ordered_operations` drives the execution sequence.
    for uri in edit.changes.keys() {
        let _ = confine_uri(workspace_root, uri)?;
    }
    for op in &edit.resource_operations {
        match op {
            LspResourceOperation::CreateFile { uri, .. }
            | LspResourceOperation::DeleteFile { uri, .. } => {
                let _ = confine_uri(workspace_root, uri)?;
            }
            LspResourceOperation::RenameFile {
                old_uri, new_uri, ..
            } => {
                let _ = confine_uri(workspace_root, old_uri)?;
                let _ = confine_uri(workspace_root, new_uri)?;
            }
        }
    }

    let steps = effective_ordered_steps(edit);
    let mut validated: Vec<ValidatedEditStep> = Vec::with_capacity(steps.len());
    // Simulated virtual existence table (`Some(true)` = exists, `Some(false)` = deleted).
    let mut virtual_present: BTreeMap<PathBuf, bool> = BTreeMap::new();

    let exists_now = |p: &Path, vp: &BTreeMap<PathBuf, bool>| -> bool {
        if let Some(&present) = vp.get(p) {
            return present;
        }
        open_paths.contains(p) || p.exists()
    };

    for step in steps {
        match step {
            LspDocumentChangeStep::ResourceOp { operation } => match operation {
                LspResourceOperation::CreateFile {
                    uri,
                    overwrite,
                    ignore_if_exists,
                } => {
                    let path = confine_uri(workspace_root, &uri)?;
                    if exists_now(&path, &virtual_present) && !overwrite && !ignore_if_exists {
                        return Err(DcError::with_path(
                            DcErrorCode::InvalidInput,
                            "Refusing to overwrite existing file in LSP CreateFile",
                            &path,
                        ));
                    }
                    virtual_present.insert(path.clone(), true);
                    validated.push(ValidatedEditStep::Create {
                        path,
                        overwrite,
                        ignore_if_exists,
                    });
                }
                LspResourceOperation::RenameFile {
                    old_uri,
                    new_uri,
                    overwrite,
                    ignore_if_exists,
                } => {
                    let old_path = confine_uri(workspace_root, &old_uri)?;
                    let new_path = confine_uri(workspace_root, &new_uri)?;
                    if !exists_now(&old_path, &virtual_present) {
                        return Err(DcError::with_path(
                            DcErrorCode::NotFound,
                            "Source path for LSP RenameFile does not exist",
                            &old_path,
                        ));
                    }
                    let target_exists = exists_now(&new_path, &virtual_present);
                    if target_exists && !overwrite && !ignore_if_exists {
                        return Err(DcError::with_path(
                            DcErrorCode::InvalidInput,
                            "Refusing to overwrite existing target in LSP RenameFile",
                            &new_path,
                        ));
                    }
                    if !target_exists || overwrite {
                        virtual_present.insert(old_path.clone(), false);
                        virtual_present.insert(new_path.clone(), true);
                    }
                    validated.push(ValidatedEditStep::Rename {
                        old_path,
                        new_path,
                        overwrite,
                        ignore_if_exists,
                    });
                }
                LspResourceOperation::DeleteFile {
                    uri,
                    recursive,
                    ignore_if_not_exists,
                } => {
                    let path = confine_uri(workspace_root, &uri)?;
                    if !exists_now(&path, &virtual_present) && !ignore_if_not_exists {
                        return Err(DcError::with_path(
                            DcErrorCode::NotFound,
                            "Target path for LSP DeleteFile does not exist",
                            &path,
                        ));
                    }
                    virtual_present.insert(path.clone(), false);
                    validated.push(ValidatedEditStep::Delete {
                        path,
                        recursive,
                        ignore_if_not_exists,
                    });
                }
            },
            LspDocumentChangeStep::TextEdits { uri, edits } => {
                if edits.is_empty() {
                    continue;
                }
                let path = confine_uri(workspace_root, &uri)?;
                if !exists_now(&path, &virtual_present) {
                    return Err(DcError::with_path(
                        DcErrorCode::NotFound,
                        "Target file for LSP text edit does not exist",
                        &path,
                    ));
                }
                validated.push(ValidatedEditStep::TextEdits { uri, path, edits });
            }
        }
    }

    Ok(validated)
}

/// Validates path confinement for every text edit and resource operation inside `edit` and builds
/// a human-readable before/after preview in exact LSP execution order without mutating disk.
pub fn preview_workspace_edit(
    workspace_root: &Path,
    edit: &LspWorkspaceEdit,
    label: Option<String>,
    ropes: &DocumentRopeStore,
) -> DcResult<LspWorkspaceEditPreview> {
    // Defense-in-depth: validate confinement of all URIs even when `ordered_operations` is used.
    for uri in edit.changes.keys() {
        let _ = confine_uri(workspace_root, uri)?;
    }
    for op in &edit.resource_operations {
        match op {
            LspResourceOperation::CreateFile { uri, .. }
            | LspResourceOperation::DeleteFile { uri, .. } => {
                let _ = confine_uri(workspace_root, uri)?;
            }
            LspResourceOperation::RenameFile {
                old_uri, new_uri, ..
            } => {
                let _ = confine_uri(workspace_root, old_uri)?;
                let _ = confine_uri(workspace_root, new_uri)?;
            }
        }
    }

    let mut preview = LspWorkspaceEditPreview {
        label,
        file_edits: Vec::new(),
        resource_operations: Vec::new(),
        warnings: Vec::new(),
    };

    let mut virtual_files: BTreeMap<PathBuf, Option<String>> = BTreeMap::new();
    let mut edited_order: Vec<PathBuf> = Vec::new();
    let mut edit_meta: BTreeMap<PathBuf, (String, String, usize)> = BTreeMap::new();

    for step in effective_ordered_steps(edit) {
        match step {
            LspDocumentChangeStep::ResourceOp { operation } => match operation {
                LspResourceOperation::CreateFile {
                    uri,
                    overwrite,
                    ignore_if_exists,
                } => {
                    let confined = confine_uri(workspace_root, &uri)?;
                    let exists = virtual_exists(&confined, &uri, &virtual_files, ropes);
                    if exists && !overwrite && !ignore_if_exists {
                        preview.warnings.push(format!(
                            "File already exists: {}",
                            confined.to_string_lossy()
                        ));
                    }
                    if !exists || overwrite {
                        virtual_files.insert(confined.clone(), Some(String::new()));
                    }
                    preview
                        .resource_operations
                        .push(LspResourceOperationPreview {
                            kind: LspResourceOperationKind::CreateFile,
                            path: confined.to_string_lossy().into_owned(),
                            target_path: None,
                            detail: if overwrite {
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
                    let old_path = confine_uri(workspace_root, &old_uri)?;
                    let new_path = confine_uri(workspace_root, &new_uri)?;
                    let old_content = virtual_read(&old_path, &old_uri, &virtual_files, ropes)?;
                    let old_exists = old_content.is_some()
                        || virtual_exists(&old_path, &old_uri, &virtual_files, ropes);
                    let new_exists = virtual_exists(&new_path, &new_uri, &virtual_files, ropes);
                    if !old_exists {
                        preview.warnings.push(format!(
                            "Rename source does not exist: {}",
                            old_path.to_string_lossy()
                        ));
                    }
                    if new_exists && !overwrite && !ignore_if_exists {
                        preview.warnings.push(format!(
                            "Rename target already exists: {}",
                            new_path.to_string_lossy()
                        ));
                    }
                    if old_exists && (!new_exists || overwrite) {
                        virtual_files.insert(old_path.clone(), None);
                        virtual_files.insert(
                            new_path.clone(),
                            old_content.or_else(|| Some(String::new())),
                        );
                    }
                    preview
                        .resource_operations
                        .push(LspResourceOperationPreview {
                            kind: LspResourceOperationKind::RenameFile,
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
                    let confined = confine_uri(workspace_root, &uri)?;
                    if !virtual_exists(&confined, &uri, &virtual_files, ropes)
                        && !ignore_if_not_exists
                    {
                        preview.warnings.push(format!(
                            "Delete target does not exist: {}",
                            confined.to_string_lossy()
                        ));
                    }
                    virtual_files.insert(confined.clone(), None);
                    preview
                        .resource_operations
                        .push(LspResourceOperationPreview {
                            kind: LspResourceOperationKind::DeleteFile,
                            path: confined.to_string_lossy().into_owned(),
                            target_path: None,
                            detail: if recursive {
                                "Delete recursively".to_owned()
                            } else {
                                "Delete file".to_owned()
                            },
                        });
                }
            },
            LspDocumentChangeStep::TextEdits { uri, edits } => {
                if edits.is_empty() {
                    continue;
                }
                let confined = confine_uri(workspace_root, &uri)?;
                let original =
                    virtual_read(&confined, &uri, &virtual_files, ropes)?.ok_or_else(|| {
                        DcError::with_path(
                            DcErrorCode::NotFound,
                            "Target file in workspace edit does not exist",
                            &confined,
                        )
                    })?;
                let updated = apply_editor_text_edits(&original, &edits);
                virtual_files.insert(confined.clone(), Some(updated));
                if let Some((_, _, count)) = edit_meta.get_mut(&confined) {
                    *count += edits.len();
                } else {
                    edited_order.push(confined.clone());
                    edit_meta.insert(confined, (uri, original, edits.len()));
                }
            }
        }
    }

    for path in edited_order {
        if let Some((uri, initial, count)) = edit_meta.remove(&path) {
            let final_text = virtual_files
                .get(&path)
                .and_then(|opt| opt.as_deref())
                .unwrap_or(&initial);
            preview.file_edits.push(LspWorkspaceEditFilePreview {
                uri,
                path: path.to_string_lossy().into_owned(),
                edit_count: count,
                before_snippet: truncate_preview_snippet(&initial, 20),
                after_snippet: truncate_preview_snippet(final_text, 20),
            });
        }
    }

    Ok(preview)
}

/// Applies all text edits and `CreateFile` / `RenameFile` / `DeleteFile` resource operations
/// in exact LSP execution order inside `workspace_root` with strict symlink-safe path confinement.
///
/// Callers MUST verify Workspace Trust before invoking this function.
/// For open dirty editor buffers, use the IDE command layer (`lsp_commands.rs`) which applies
/// text edits directly onto open `EditorSession`s via `apply_batch_edits` without overwriting
/// unsaved changes on disk.
pub fn apply_workspace_edit_confined(
    workspace_root: &Path,
    edit: &LspWorkspaceEdit,
) -> DcResult<LspAppliedWorkspaceEdit> {
    let steps = validate_workspace_edit_steps(workspace_root, edit, &BTreeSet::new())?;
    let mut result = LspAppliedWorkspaceEdit::default();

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
                result
                    .created_paths
                    .push(path.to_string_lossy().into_owned());
                result.watched_file_events.push(LspFileEvent {
                    uri: path_to_file_uri(&path),
                    change_type: FileChangeType::Created,
                });
            }
            ValidatedEditStep::TextEdits { path, edits, .. } => {
                let original = if path.is_file() {
                    std::fs::read_to_string(&path).map_err(|err| DcError::from_io(err, &path))?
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
                std::fs::rename(&old_path, &new_path)
                    .map_err(|err| DcError::from_io(err, &old_path))?;
                result.renamed_paths.push((
                    old_path.to_string_lossy().into_owned(),
                    new_path.to_string_lossy().into_owned(),
                ));
                result.watched_file_events.push(LspFileEvent {
                    uri: path_to_file_uri(&old_path),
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
                result
                    .deleted_paths
                    .push(path.to_string_lossy().into_owned());
                result.watched_file_events.push(LspFileEvent {
                    uri: path_to_file_uri(&path),
                    change_type: FileChangeType::Deleted,
                });
            }
        }
    }

    Ok(result)
}
