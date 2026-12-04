mod commands;

pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            commands::get_app_info,
            commands::list_themes,
            commands::load_appearance_settings,
            commands::save_appearance_settings,
            commands::load_workspace_layout,
            commands::save_workspace_layout,
            commands::read_directory,
            commands::read_text_preview,
            commands::detect_shell_profiles,
        ])
        .run(tauri::generate_context!())
        .unwrap_or_else(|err| eprintln!("error while running Dev Commander: {err}"));
}
