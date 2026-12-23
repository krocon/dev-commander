//! Changelist management and shelf persistence outside the Git working tree.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use dc_core::{
    DcError, DcErrorCode, DcResult, atomic_write_bytes, atomic_write_json, read_json_optional,
};
use serde::{Deserialize, Serialize};

use super::helpers::{
    current_epoch_ms, extract_diff_git_path, next_seq, normalize_repo_rel_path, run_git_capture,
    run_git_with_stdin,
};

pub const CHANGELISTS_FILE_NAME: &str = "changelists.json";
const SHELF_DIR_NAME: &str = "shelf";

/// Named group of uncommitted working-tree files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Changelist {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub comment: String,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default)]
    pub files: Vec<String>,
}

/// Metadata for a shelved unified-diff patch stored outside the Git working tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShelvedPatch {
    pub id: String,
    pub name: String,
    pub created_at_ms: u64,
    pub files: Vec<String>,
    pub patch_file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_commit: Option<String>,
}

/// Persisted changelists and shelf state for a repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChangelistState {
    pub active_changelist_id: String,
    pub changelists: Vec<Changelist>,
    pub shelf: Vec<ShelvedPatch>,
}

impl Default for ChangelistState {
    fn default() -> Self {
        Self {
            active_changelist_id: "default".to_string(),
            changelists: vec![Changelist {
                id: "default".to_string(),
                name: "Changes".to_string(),
                comment: String::new(),
                is_default: true,
                files: Vec::new(),
            }],
            shelf: Vec::new(),
        }
    }
}

/// Loads persisted changelists and shelf metadata from `storage_dir/changelists.json`.
pub fn load_changelist_state(storage_dir: &Path) -> DcResult<ChangelistState> {
    let path = storage_dir.join(CHANGELISTS_FILE_NAME);
    let state = read_json_optional::<ChangelistState>(&path)?.unwrap_or_default();
    Ok(sanitize_changelist_state(state))
}

/// Atomically persists `ChangelistState` into `storage_dir/changelists.json`.
pub fn save_changelist_state(storage_dir: &Path, state: &ChangelistState) -> DcResult<()> {
    let clean = sanitize_changelist_state(state.clone());
    let path = storage_dir.join(CHANGELISTS_FILE_NAME);
    atomic_write_json(&path, &clean)
}

/// Creates a new named changelist inside `state`.
pub fn create_changelist(
    state: &mut ChangelistState,
    name: &str,
    comment: &str,
) -> DcResult<Changelist> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Changelist name must not be empty",
        ));
    }
    if state
        .changelists
        .iter()
        .any(|c| c.name.eq_ignore_ascii_case(trimmed))
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Changelist already exists: {trimmed}"),
        ));
    }

    let seq = next_seq();
    let id = format!("cl-{}-{seq}", current_epoch_ms());
    let entry = Changelist {
        id,
        name: trimmed.to_string(),
        comment: comment.trim().to_string(),
        is_default: false,
        files: Vec::new(),
    };
    state.changelists.push(entry.clone());
    Ok(entry)
}

/// Assigns `files` exclusively to `changelist_id`, removing them from any other changelist.
pub fn assign_files_to_changelist(
    state: &mut ChangelistState,
    changelist_id: &str,
    files: &[String],
) -> DcResult<()> {
    if !state.changelists.iter().any(|c| c.id == changelist_id) {
        return Err(DcError::new(
            DcErrorCode::NotFound,
            format!("Changelist not found: {changelist_id}"),
        ));
    }

    let normalized: Vec<String> = files
        .iter()
        .map(|f| normalize_repo_rel_path(f))
        .collect::<DcResult<Vec<_>>>()?;
    let move_set: HashSet<&str> = normalized.iter().map(String::as_str).collect();

    for cl in &mut state.changelists {
        cl.files.retain(|f| !move_set.contains(f.as_str()));
        if cl.id == changelist_id {
            for file in &normalized {
                if !cl.files.contains(file) {
                    cl.files.push(file.clone());
                }
            }
            cl.files.sort();
        }
    }

    Ok(())
}

/// Deletes a non-default changelist, moving any assigned files back to the default changelist.
pub fn delete_changelist(state: &mut ChangelistState, changelist_id: &str) -> DcResult<()> {
    let idx = state
        .changelists
        .iter()
        .position(|c| c.id == changelist_id)
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Changelist not found: {changelist_id}"),
            )
        })?;

    if state.changelists[idx].is_default {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Cannot delete the default changelist",
        ));
    }

    let orphaned = state.changelists.remove(idx).files;
    if let Some(default_cl) = state.changelists.iter_mut().find(|c| c.is_default) {
        for file in orphaned {
            if !default_cl.files.contains(&file) {
                default_cl.files.push(file);
            }
        }
        default_cl.files.sort();
    }

    if state.active_changelist_id == changelist_id {
        state.active_changelist_id = state
            .changelists
            .iter()
            .find(|c| c.is_default)
            .map(|c| c.id.clone())
            .unwrap_or_else(|| "default".to_string());
    }

    Ok(())
}

/// Creates a shelved unified-diff patch from uncommitted changes for `files` (or all tracked
/// changes when `files` is empty), persists it under `storage_dir/shelf/`, and optionally reverts
/// those files in the working tree.
pub fn shelve_changes(
    repo: &Path,
    storage_dir: &Path,
    name: &str,
    files: &[String],
    revert_working_tree: bool,
) -> DcResult<ShelvedPatch> {
    let label = name.trim();
    if label.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Shelf patch name must not be empty",
        ));
    }

    let clean_files: Vec<String> = files
        .iter()
        .map(|f| normalize_repo_rel_path(f))
        .collect::<DcResult<Vec<_>>>()?;

    let base_commit = run_git_capture(repo, &["rev-parse", "HEAD"])
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let mut diff_args: Vec<String> = vec!["diff".to_string(), "--binary".to_string()];
    if base_commit.is_some() {
        diff_args.push("HEAD".to_string());
    }
    if !clean_files.is_empty() {
        diff_args.push("--".to_string());
        diff_args.extend(clean_files.iter().cloned());
    }

    let arg_refs: Vec<&str> = diff_args.iter().map(String::as_str).collect();
    let patch_content = run_git_capture(repo, &arg_refs)?;
    if patch_content.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "No uncommitted tracked changes found to shelve",
        ));
    }

    let patched_files = extract_patch_file_paths(&patch_content);
    let created_at_ms = current_epoch_ms();
    let seq = next_seq();
    let id = format!("shelf-{created_at_ms}-{seq}");
    let patch_file = format!("{id}.patch");
    let patch_path = storage_dir.join(SHELF_DIR_NAME).join(&patch_file);

    atomic_write_bytes(&patch_path, patch_content.as_bytes())?;

    let entry = ShelvedPatch {
        id,
        name: label.to_string(),
        created_at_ms,
        files: if patched_files.is_empty() {
            clean_files.clone()
        } else {
            patched_files
        },
        patch_file,
        base_commit: base_commit.clone(),
    };

    let mut state = load_changelist_state(storage_dir)?;
    state.shelf.insert(0, entry.clone());
    save_changelist_state(storage_dir, &state)?;

    if revert_working_tree {
        let mut revert_args: Vec<String> = vec!["checkout".to_string()];
        if base_commit.is_some() {
            revert_args.push("HEAD".to_string());
        }
        revert_args.push("--".to_string());
        if entry.files.is_empty() {
            revert_args.push(".".to_string());
        } else {
            revert_args.extend(entry.files.iter().cloned());
        }
        let revert_refs: Vec<&str> = revert_args.iter().map(String::as_str).collect();
        run_git_capture(repo, &revert_refs)?;
    }

    Ok(entry)
}

/// Reads the raw unified-diff patch text for a shelved patch ID.
pub fn read_shelved_patch(storage_dir: &Path, shelf_id: &str) -> DcResult<String> {
    let state = load_changelist_state(storage_dir)?;
    let entry = state
        .shelf
        .iter()
        .find(|s| s.id == shelf_id)
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Shelved patch not found: {shelf_id}"),
            )
        })?;
    let shelf_root = storage_dir.join(SHELF_DIR_NAME);
    let patch_path =
        dc_core::resolve_confined_relative_path(&shelf_root, Path::new(&entry.patch_file))?;
    std::fs::read_to_string(&patch_path).map_err(|err| DcError::from_io(err, &patch_path))
}

/// Applies a shelved patch (optionally filtered to `selected_files`) back to `repo`.
///
/// When `keep_on_shelf` is `false`, removes the shelf entry and deletes its patch file after apply.
pub fn unshelve_patch(
    repo: &Path,
    storage_dir: &Path,
    shelf_id: &str,
    selected_files: Option<&[String]>,
    keep_on_shelf: bool,
) -> DcResult<()> {
    let mut state = load_changelist_state(storage_dir)?;
    let idx = state
        .shelf
        .iter()
        .position(|s| s.id == shelf_id)
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Shelved patch not found: {shelf_id}"),
            )
        })?;

    let shelf_root = storage_dir.join(SHELF_DIR_NAME);
    let patch_path = dc_core::resolve_confined_relative_path(
        &shelf_root,
        Path::new(&state.shelf[idx].patch_file),
    )?;
    let raw_patch =
        std::fs::read_to_string(&patch_path).map_err(|err| DcError::from_io(err, &patch_path))?;

    let patch_to_apply = match selected_files {
        Some(files) if !files.is_empty() => {
            let wanted: HashSet<String> = files
                .iter()
                .map(|f| normalize_repo_rel_path(f))
                .collect::<DcResult<HashSet<_>>>()?;
            let filtered = filter_patch_by_files(&raw_patch, &wanted);
            if filtered.trim().is_empty() {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "Selected files were not found inside the shelved patch",
                ));
            }
            filtered
        }
        _ => raw_patch,
    };

    run_git_with_stdin(repo, &["apply", "--unidiff-zero", "-"], &patch_to_apply)?;

    if !keep_on_shelf {
        state.shelf.remove(idx);
        save_changelist_state(storage_dir, &state)?;
        let _ = std::fs::remove_file(&patch_path);
    }

    Ok(())
}

fn sanitize_changelist_state(mut state: ChangelistState) -> ChangelistState {
    if !state.changelists.iter().any(|c| c.is_default) {
        state.changelists.insert(
            0,
            Changelist {
                id: "default".to_string(),
                name: "Changes".to_string(),
                comment: String::new(),
                is_default: true,
                files: Vec::new(),
            },
        );
    }
    if !state
        .changelists
        .iter()
        .any(|c| c.id == state.active_changelist_id)
    {
        state.active_changelist_id = state
            .changelists
            .iter()
            .find(|c| c.is_default)
            .map(|c| c.id.clone())
            .unwrap_or_else(|| "default".to_string());
    }
    state
}

fn extract_patch_file_paths(patch: &str) -> Vec<String> {
    let mut unique: BTreeMap<String, ()> = BTreeMap::new();
    for line in patch.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ")
            && let Some(path) = extract_diff_git_path(rest)
        {
            unique.insert(path, ());
        }
    }
    unique.into_keys().collect()
}

fn filter_patch_by_files(patch: &str, wanted: &HashSet<String>) -> String {
    let mut out = String::new();
    let mut include_section = false;

    for line in patch.split_inclusive('\n') {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            include_section = extract_diff_git_path(rest.trim_end_matches(['\r', '\n']))
                .is_some_and(|p| wanted.contains(&p));
        }
        if include_section {
            out.push_str(line);
        }
    }
    out
}
