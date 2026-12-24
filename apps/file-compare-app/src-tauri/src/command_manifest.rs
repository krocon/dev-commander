/// Authoritative list of IPC commands exposed by File Compare.
///
/// Included by `build.rs` to feed `tauri_build::AppManifest::new().commands(APP_COMMANDS)`
/// so Tauri 2 generates per-command permissions and enforces explicit capability scoping.
pub const APP_COMMANDS: &[&str] = &[
    "get_cli_launch_context",
    "authorize_save_merge_dialog",
    "save_merge_output",
    "list_themes",
    "load_appearance_settings",
    "load_user_themes",
    "save_appearance_settings",
    "set_unsaved_changes_state",
    "confirm_close_window",
    "set_window_title",
    "pick_file_dialog",
    "pick_folder_dialog",
    "save_file_dialog",
    "read_text_file",
    "diff_compute",
    "diff_merge_three_way",
    "diff_compare_directories",
    "diff_compare_directories_with_options",
    "diff_sync_entry",
    "diff_sync_entry_with_options",
    "diff_apply_hunk_to_left",
    "diff_apply_hunk_to_right",
    "diff_resolve_conflict",
    "diff_apply_non_conflicting",
    "diff_save_text_file",
];
