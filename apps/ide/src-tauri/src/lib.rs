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
            commands::structured_format_json,
            commands::structured_render_markdown,
            commands::structured_expand_emmet,
            commands::git_status,
            commands::git_log_graph,
            commands::git_branches,
            commands::git_commit_detail,
            commands::git_worktrees,
            commands::workspace_scan_packages,
            commands::framework_generate_preview,
            commands::lsp_detect_servers,
            commands::lsp_extract_rust_runnables,
            commands::sql_test_connection,
            commands::sql_introspect_schema,
            commands::sql_execute_query,
            commands::sql_export_result,
            commands::ai_detect_cli_agents,
            commands::ai_collect_project_rules,
            commands::ai_load_mcp_servers,
            commands::ai_save_mcp_servers,
            commands::ai_list_exposed_mcp_tools,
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
