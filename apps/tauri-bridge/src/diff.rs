//! Shared `dc-diff` Tauri commands for File-Compare and Git-Browser standalone apps.

use crate::{join_err, require_trusted_workspace};
use dc_core::{DcResult, atomic_write_bytes};
use dc_diff::{
    ConflictResolution, DiffHunk, DiffOptions, DirCompareOptions, DirDiffEntry, DirDiffFilter,
    FullDiffResult, MergeResult, apply_hunk_to_left, apply_hunk_to_right, apply_non_conflicting,
    compare_directories, compare_directories_with_options, compute_diff, merge_three_way,
    resolve_conflict, sync_entry_left_to_right, sync_entry_left_to_right_with_options,
    sync_entry_right_to_left, sync_entry_right_to_left_with_options,
};
use std::path::PathBuf;

#[tauri::command]
pub async fn diff_compute(
    left: String,
    right: String,
    options: Option<DiffOptions>,
) -> DcResult<FullDiffResult> {
    let opts = options.unwrap_or_default();
    tokio::task::spawn_blocking(move || compute_diff(&left, &right, &opts))
        .await
        .map_err(join_err)
}

#[tauri::command]
pub async fn diff_merge_three_way(
    base: String,
    left: String,
    right: String,
) -> DcResult<MergeResult> {
    tokio::task::spawn_blocking(move || merge_three_way(&base, &left, &right))
        .await
        .map_err(join_err)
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
    let f = filter.unwrap_or(DirDiffFilter::All);
    tokio::task::spawn_blocking(move || compare_directories(&left, &right, use_sha256, f))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn diff_compare_directories_with_options(
    left_dir: String,
    right_dir: String,
    use_sha256: bool,
    filter: DirDiffFilter,
    options: Option<DirCompareOptions>,
) -> DcResult<Vec<DirDiffEntry>> {
    let left = PathBuf::from(left_dir);
    let right = PathBuf::from(right_dir);
    let opts = options.unwrap_or_default();
    tokio::task::spawn_blocking(move || {
        compare_directories_with_options(&left, &right, use_sha256, filter, &opts)
    })
    .await
    .map_err(join_err)?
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
        let target = if left_to_right { &right } else { &left };
        require_trusted_workspace(target)?;
        if left_to_right {
            sync_entry_left_to_right(&left, &right, &rel_path)
        } else {
            sync_entry_right_to_left(&left, &right, &rel_path)
        }
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn diff_sync_entry_with_options(
    left_dir: String,
    right_dir: String,
    rel_path: String,
    left_to_right: bool,
    delete_stale: Option<bool>,
) -> DcResult<()> {
    let left = PathBuf::from(left_dir);
    let right = PathBuf::from(right_dir);
    let stale = delete_stale.unwrap_or(false);
    tokio::task::spawn_blocking(move || {
        let target = if left_to_right { &right } else { &left };
        require_trusted_workspace(target)?;
        if left_to_right {
            sync_entry_left_to_right_with_options(&left, &right, &rel_path, stale)
        } else {
            sync_entry_right_to_left_with_options(&left, &right, &rel_path, stale)
        }
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn diff_apply_hunk_to_left(
    left: String,
    right: String,
    hunk: DiffHunk,
) -> DcResult<String> {
    tokio::task::spawn_blocking(move || apply_hunk_to_left(&left, &right, &hunk))
        .await
        .map_err(join_err)
}

#[tauri::command]
pub async fn diff_apply_hunk_to_right(
    left: String,
    right: String,
    hunk: DiffHunk,
) -> DcResult<String> {
    tokio::task::spawn_blocking(move || apply_hunk_to_right(&left, &right, &hunk))
        .await
        .map_err(join_err)
}

#[tauri::command]
pub async fn diff_resolve_conflict(
    mut result: MergeResult,
    chunk_id: usize,
    resolution: ConflictResolution,
) -> DcResult<MergeResult> {
    tokio::task::spawn_blocking(move || {
        let _ = resolve_conflict(&mut result, chunk_id, resolution);
        Ok(result)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn diff_apply_non_conflicting(result: MergeResult) -> DcResult<String> {
    tokio::task::spawn_blocking(move || apply_non_conflicting(&result))
        .await
        .map_err(join_err)
}

#[tauri::command]
pub async fn diff_save_text_file(path: String, content: String) -> DcResult<()> {
    let target = PathBuf::from(path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&target)?;
        atomic_write_bytes(&target, content.as_bytes())
    })
    .await
    .map_err(join_err)?
}
