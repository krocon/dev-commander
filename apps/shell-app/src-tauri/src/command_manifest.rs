/// Authoritative list of IPC commands exposed by Shell Console.
///
/// Included by `build.rs` to feed `tauri_build::AppManifest::new().commands(APP_COMMANDS)`
/// so Tauri 2 generates per-command permissions and enforces explicit capability scoping.
pub const APP_COMMANDS: &[&str] = &[
    "get_cli_launch_context",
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
    "detect_shell_profiles",
    "shell_spawn_session",
    "shell_write_input",
    "shell_resize",
    "shell_signal",
    "shell_close_session",
];
