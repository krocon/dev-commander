#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use dc_core::DcError;
use dc_tauri_bridge::{StandaloneBridgeState, build_standalone_menu, emit_menu_action};
use serde::Serialize;
use tauri::{Emitter, Manager};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct GitBrowserCliContext {
    repo_path: String,
}

struct LaunchState(Arc<GitBrowserCliContext>);

#[tauri::command]
async fn get_cli_launch_context(
    state: tauri::State<'_, LaunchState>,
) -> Result<GitBrowserCliContext, DcError> {
    Ok((*state.0).clone())
}

fn init_bridge_state(repo_path: &str) -> StandaloneBridgeState {
    let state = StandaloneBridgeState::default();
    let trimmed = repo_path.trim();
    if !trimmed.is_empty() {
        state.set_active_workspace_root(Some(PathBuf::from(trimmed)));
    }
    state
}

fn main() {
    let action = match cli::parse_args(std::env::args().skip(1)) {
        Ok(action) => action,
        Err(err) => {
            eprintln!("git-browser: {err}\n\n{}", cli::USAGE_TEXT);
            std::process::exit(2);
        }
    };

    let args = match action {
        cli::CliAction::ShowHelp => {
            println!("{}", cli::USAGE_TEXT);
            return;
        }
        cli::CliAction::ShowVersion => {
            println!("git-browser {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        cli::CliAction::Run(args) => args,
    };

    let repo_path = cli::resolve_repo_path(&args).to_string_lossy().into_owned();
    let bridge_state = init_bridge_state(&repo_path);

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(LaunchState(Arc::new(GitBrowserCliContext { repo_path })))
        .manage(bridge_state)
        .setup(|app| {
            let native_menu = build_standalone_menu(app.handle(), "Git-Browser")?;
            app.set_menu(native_menu)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let state = window.state::<StandaloneBridgeState>();
                if !state.allow_close.load(Ordering::SeqCst) && state.has_any_unsaved_changes() {
                    api.prevent_close();
                    let _ = window.emit("dc://close-requested", ());
                }
            }
        })
        .on_menu_event(|app, event| {
            emit_menu_action(app, event.id().as_ref());
        })
        .invoke_handler(tauri::generate_handler![
            get_cli_launch_context,
            dc_tauri_bridge::common::list_themes,
            dc_tauri_bridge::common::load_appearance_settings,
            dc_tauri_bridge::common::load_user_themes,
            dc_tauri_bridge::common::save_appearance_settings,
            dc_tauri_bridge::common::set_unsaved_changes_state,
            dc_tauri_bridge::common::confirm_close_window,
            dc_tauri_bridge::common::set_window_title,
            dc_tauri_bridge::common::set_active_workspace_root,
            dc_tauri_bridge::common::open_external_url,
            dc_tauri_bridge::common::pick_file_dialog,
            dc_tauri_bridge::common::pick_folder_dialog,
            dc_tauri_bridge::common::save_file_dialog,
            dc_tauri_bridge::common::read_text_file,
            dc_tauri_bridge::diff::diff_compute,
            dc_tauri_bridge::diff::diff_merge_three_way,
            dc_tauri_bridge::diff::diff_compare_directories,
            dc_tauri_bridge::diff::diff_compare_directories_with_options,
            dc_tauri_bridge::diff::diff_sync_entry,
            dc_tauri_bridge::diff::diff_sync_entry_with_options,
            dc_tauri_bridge::diff::diff_apply_hunk_to_left,
            dc_tauri_bridge::diff::diff_apply_hunk_to_right,
            dc_tauri_bridge::diff::diff_resolve_conflict,
            dc_tauri_bridge::diff::diff_apply_non_conflicting,
            dc_tauri_bridge::diff::diff_save_text_file,
            dc_tauri_bridge::git::git_status,
            dc_tauri_bridge::git::git_log_graph,
            dc_tauri_bridge::git::git_branches,
            dc_tauri_bridge::git::git_commit_detail,
            dc_tauri_bridge::git::git_worktrees,
            dc_tauri_bridge::git::git_checkout_branch,
            dc_tauri_bridge::git::git_create_branch,
            dc_tauri_bridge::git::git_delete_branch,
            dc_tauri_bridge::git::git_merge_branch,
            dc_tauri_bridge::git::git_stage_file,
            dc_tauri_bridge::git::git_unstage_file,
            dc_tauri_bridge::git::git_commit,
            dc_tauri_bridge::git::git_add_worktree,
            dc_tauri_bridge::git::git_remove_worktree,
            dc_tauri_bridge::git_sync::git_stash_push,
            dc_tauri_bridge::git::git_stash_list,
            dc_tauri_bridge::git::git_stash_pop,
            dc_tauri_bridge::git::git_stash_apply,
            dc_tauri_bridge::git::git_stash_drop,
            dc_tauri_bridge::git::git_create_patch,
            dc_tauri_bridge::git::git_blame_file,
            dc_tauri_bridge::git::git_file_history,
            dc_tauri_bridge::git::git_gutter_diff_hunks,
            dc_tauri_bridge::git::git_list_remotes,
            dc_tauri_bridge::git::git_file_diff_pair,
            dc_tauri_bridge::git::git_stage_hunk_patch,
            dc_tauri_bridge::git::git_unstage_hunk_patch,
            dc_tauri_bridge::git::git_revert_hunk_patch,
            dc_tauri_bridge::git::git_suggest_conventional_scopes,
            dc_tauri_bridge::git::git_list_pull_requests,
            dc_tauri_bridge::git::git_push,
            dc_tauri_bridge::git::git_pull,
            dc_tauri_bridge::git::git_fetch,
            dc_tauri_bridge::git_clone::git_clone_start,
            dc_tauri_bridge::git_clone::git_clone_cancel,
            dc_tauri_bridge::git_clone::git_clone_validate_target,
            dc_tauri_bridge::git_clone::git_clone_default_directory,
            dc_tauri_bridge::git_clone::git_clone_pick_directory,
            dc_tauri_bridge::git_clone::git_clone_authorize_parent,
            dc_tauri_bridge::git_clone::git_clone_list_parents,
            dc_tauri_bridge::git_clone::git_clone_revoke_parent,
            dc_tauri_bridge::git_clone::git_clone_url_history,
            dc_tauri_bridge::git_clone::git_clone_clear_url_history,
            dc_tauri_bridge::git_hosting::git_hosting_list_accounts,
            dc_tauri_bridge::git_hosting::git_hosting_discover_cli_accounts,
            dc_tauri_bridge::git_hosting::git_hosting_add_token_account,
            dc_tauri_bridge::git_hosting::git_hosting_add_cli_account,
            dc_tauri_bridge::git_hosting::git_hosting_remove_account,
            dc_tauri_bridge::git_hosting::git_hosting_revalidate_account,
            dc_tauri_bridge::git_hosting::git_hosting_list_repositories,
            dc_tauri_bridge::git_hosting::git_hosting_prepare_pull_request,
            dc_tauri_bridge::git_hosting::git_hosting_create_pull_request,
            dc_tauri_bridge::git::git_reset,
            dc_tauri_bridge::git::git_rebase,
            dc_tauri_bridge::git::git_cherry_pick,
            dc_tauri_bridge::git::git_revert_commit,
            dc_tauri_bridge::git::git_create_tag,
            dc_tauri_bridge::git::git_delete_tag,
            dc_tauri_bridge::git::git_add_remote,
            dc_tauri_bridge::git::git_remove_remote,
            dc_tauri_bridge::git::git_rollback_file,
            dc_tauri_bridge::git_paths::git_stage_paths,
            dc_tauri_bridge::git_paths::git_unstage_paths,
            dc_tauri_bridge::git_paths::git_rollback_paths,
            dc_tauri_bridge::git_revisions::git_read_file_at_revision,
            dc_tauri_bridge::git_revisions::git_diff_path_against_rev,
            dc_tauri_bridge::git_sync::git_stash_show_patch,
            dc_tauri_bridge::git_sync::git_push_preview,
            dc_tauri_bridge::git_sync::git_repo_context_summary,
            dc_tauri_bridge::git_sync::git_build_remote_web_url,
            dc_tauri_bridge::git_sync::git_abort_operation,
            dc_tauri_bridge::git_sync::git_reset_to_upstream,
            dc_tauri_bridge::git::git_apply_patch,
            dc_tauri_bridge::git::git_rename_branch,
            dc_tauri_bridge::git::git_diff_file_unified,
            dc_tauri_bridge::git::git_conflict_versions,
            dc_tauri_bridge::git::git_parse_diff_hunks,
            dc_tauri_bridge::git::git_build_hunk_patch,
            dc_tauri_bridge::git::git_load_changelists,
            dc_tauri_bridge::git::git_create_changelist,
            dc_tauri_bridge::git::git_delete_changelist,
            dc_tauri_bridge::git::git_assign_changelist_files,
            dc_tauri_bridge::git::git_shelve_changes,
            dc_tauri_bridge::git::git_unshelve_patch,
            dc_tauri_bridge::git::git_read_shelved_patch,
            dc_tauri_bridge::git::git_execute_interactive_rebase,
            dc_tauri_bridge::git::git_abort_rebase,
            dc_tauri_bridge::git::git_continue_rebase,
            dc_tauri_bridge::git::git_pr_detail,
            dc_tauri_bridge::git::git_pr_diff,
            dc_tauri_bridge::git::git_pr_checkout,
            dc_tauri_bridge::git::git_pr_comment,
            dc_tauri_bridge::git::git_pr_approve,
            dc_tauri_bridge::git::git_pr_merge,
            dc_tauri_bridge::git::git_create_gist,
            dc_tauri_bridge::git::ai_git_generate_commit_message,
            dc_tauri_bridge::git::ai_git_generate_pr_description,
            dc_tauri_bridge::git::ai_git_explain_changes,
            dc_tauri_bridge::git::ai_git_suggest_merge_resolution,
            dc_tauri_bridge::git::ai_git_review_branch_diff,
        ])
        .build(tauri::generate_context!())
        .map(|app| {
            app.run(|_, event| {
                if let tauri::RunEvent::Exit = event {
                    dc_tauri_bridge::git_clone::cancel_all_clones_on_exit();
                }
            })
        })
        .unwrap_or_else(|err| eprintln!("error while running Git-Browser: {err}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_bridge_state_tracks_startup_repo_and_clears_when_empty() {
        let with_repo = init_bridge_state("/tmp/example-repo");
        assert_eq!(
            with_repo.active_workspace_root(),
            Some(PathBuf::from("/tmp/example-repo"))
        );

        let empty = init_bridge_state("   ");
        assert_eq!(empty.active_workspace_root(), None);
    }
}
