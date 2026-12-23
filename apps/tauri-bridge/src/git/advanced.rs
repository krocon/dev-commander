//! Advanced Git IPC commands: hunk patching, changelists, shelf, interactive rebase, and scopes.

use std::path::{Path, PathBuf};

use dc_core::DcResult;
use dc_git::{
    ChangelistState, HunkPatchRequest, InteractiveRebaseResult, RebasePlanItem, abort_rebase,
    assign_files_to_changelist, build_hunk_patch, continue_rebase, create_changelist,
    delete_changelist, execute_interactive_rebase, load_changelist_state, parse_unified_diff_hunks,
    read_shelved_patch, revert_hunk_patch, save_changelist_state, shelve_changes, stage_hunk_patch,
    suggest_conventional_scopes, unshelve_patch, unstage_hunk_patch,
};

use super::join_err;
use crate::{app_config_dir, require_trusted_workspace};

fn changelist_storage_dir(repo_path: &Path) -> PathBuf {
    let base = app_config_dir().join("git-changelists");
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in repo_path.to_string_lossy().as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    base.join(format!("repo-{hash:016x}"))
}

#[tauri::command]
pub async fn git_parse_diff_hunks(unified_diff: String) -> DcResult<Vec<HunkPatchRequest>> {
    tokio::task::spawn_blocking(move || Ok(parse_unified_diff_hunks(&unified_diff)))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn git_build_hunk_patch(request: HunkPatchRequest) -> DcResult<String> {
    tokio::task::spawn_blocking(move || build_hunk_patch(&request))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn git_stage_hunk_patch(repo_path: String, patch: String) -> DcResult<()> {
    let root = PathBuf::from(repo_path);
    tokio::task::spawn_blocking(move || {
        require_trusted_workspace(&root)?;
        stage_hunk_patch(&root, &patch)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_unstage_hunk_patch(repo_path: String, patch: String) -> DcResult<()> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        unstage_hunk_patch(&root, &patch)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_revert_hunk_patch(repo_path: String, patch: String) -> DcResult<()> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        revert_hunk_patch(&root, &patch)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_suggest_conventional_scopes(changed_paths: Vec<String>) -> DcResult<Vec<String>> {
    Ok(suggest_conventional_scopes(&changed_paths))
}

#[tauri::command]
pub async fn git_load_changelists(repo_path: String) -> DcResult<ChangelistState> {
    tokio::task::spawn_blocking(move || {
        let dir = changelist_storage_dir(&PathBuf::from(repo_path));
        load_changelist_state(&dir)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_create_changelist(
    repo_path: String,
    name: String,
    comment: Option<String>,
) -> DcResult<ChangelistState> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        let dir = changelist_storage_dir(&root);
        let mut state = load_changelist_state(&dir)?;
        let _ = create_changelist(&mut state, &name, comment.as_deref().unwrap_or(""))?;
        save_changelist_state(&dir, &state)?;
        Ok(state)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_delete_changelist(
    repo_path: String,
    changelist_id: String,
) -> DcResult<ChangelistState> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        let dir = changelist_storage_dir(&root);
        let mut state = load_changelist_state(&dir)?;
        delete_changelist(&mut state, &changelist_id)?;
        save_changelist_state(&dir, &state)?;
        Ok(state)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_assign_changelist_files(
    repo_path: String,
    changelist_id: String,
    files: Vec<String>,
) -> DcResult<ChangelistState> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        let dir = changelist_storage_dir(&root);
        let mut state = load_changelist_state(&dir)?;
        assign_files_to_changelist(&mut state, &changelist_id, &files)?;
        save_changelist_state(&dir, &state)?;
        Ok(state)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_shelve_changes(
    repo_path: String,
    name: String,
    files: Vec<String>,
    revert_after_shelve: Option<bool>,
) -> DcResult<ChangelistState> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(&repo_path);
        require_trusted_workspace(&root)?;
        let dir = changelist_storage_dir(&root);
        let _ = shelve_changes(
            &root,
            &dir,
            &name,
            &files,
            revert_after_shelve.unwrap_or(true),
        )?;
        load_changelist_state(&dir)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_unshelve_patch(
    repo_path: String,
    shelf_id: String,
    selected_files: Option<Vec<String>>,
    remove_after_unshelve: Option<bool>,
) -> DcResult<ChangelistState> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(&repo_path);
        require_trusted_workspace(&root)?;
        let dir = changelist_storage_dir(&root);
        unshelve_patch(
            &root,
            &dir,
            &shelf_id,
            selected_files.as_deref(),
            remove_after_unshelve.unwrap_or(true),
        )?;
        load_changelist_state(&dir)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_read_shelved_patch(repo_path: String, shelf_id: String) -> DcResult<String> {
    tokio::task::spawn_blocking(move || {
        let dir = changelist_storage_dir(&PathBuf::from(repo_path));
        read_shelved_patch(&dir, &shelf_id)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_execute_interactive_rebase(
    repo_path: String,
    base_commit: String,
    plan: Vec<RebasePlanItem>,
) -> DcResult<InteractiveRebaseResult> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        execute_interactive_rebase(&root, &base_commit, &plan)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_abort_rebase(repo_path: String) -> DcResult<()> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        abort_rebase(&root)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn git_continue_rebase(repo_path: String) -> DcResult<String> {
    tokio::task::spawn_blocking(move || {
        let root = PathBuf::from(repo_path);
        require_trusted_workspace(&root)?;
        continue_rebase(&root)
    })
    .await
    .map_err(join_err)?
}
