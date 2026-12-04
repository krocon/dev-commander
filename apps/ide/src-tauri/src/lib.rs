mod commands;
mod menu;

pub fn run() {
    tauri::Builder::default()
        .manage(commands::BackendState::default())
        .setup(|app| {
            let native_menu = menu::build_native_menu(app.handle())?;
            app.set_menu(native_menu)?;
            Ok(())
        })
        .on_menu_event(|app, event| {
            menu::emit_menu_action(app, event.id().as_ref());
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_app_info,
            commands::list_themes,
            commands::load_appearance_settings,
            commands::save_appearance_settings,
            commands::load_workspace_layout,
            commands::save_workspace_layout,
            commands::load_keymap_config,
            commands::save_keymap_config,
            commands::detect_keymap_conflicts,
            commands::load_workspace_state,
            commands::open_project,
            commands::mark_directory,
            commands::read_directory_tree,
            commands::create_fs_entry,
            commands::rename_fs_entry,
            commands::delete_fs_entry,
            commands::list_local_history,
            commands::restore_local_history,
            commands::editor_open_file,
            commands::editor_create_buffer,
            commands::editor_get_frame,
            commands::editor_search,
            commands::editor_close_buffer,
            commands::editor_get_outline,
            commands::editor_get_folds,
            commands::editor_get_sticky_lines,
            commands::workspace_search,
            commands::workspace_replace_in_files,
            commands::list_workspace_files,
            commands::list_bookmarks,
            commands::toggle_bookmark,
            commands::diff_compute,
            commands::diff_merge_three_way,
            commands::diff_compare_directories,
            commands::docker_daemon_status,
            commands::docker_discover_compose,
            commands::docker_load_registries,
            commands::docker_save_registries,
            commands::detect_shell_profiles,
            commands::shell_spawn_session,
            commands::shell_write_input,
            commands::shell_resize,
            commands::shell_signal,
            commands::shell_close_session,
            commands::read_directory,
            commands::read_text_preview,
        ])
        .run(tauri::generate_context!())
        .unwrap_or_else(|err| eprintln!("error while running Dev Commander: {err}"));
}
