mod commands;
mod menu;

pub fn run() {
    tauri::Builder::default()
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
            commands::read_directory,
            commands::read_text_preview,
            commands::detect_shell_profiles,
        ])
        .run(tauri::generate_context!())
        .unwrap_or_else(|err| eprintln!("error while running Dev Commander: {err}"));
}
