#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli;

use std::sync::Arc;
use std::sync::atomic::Ordering;

use dc_core::DcError;
use dc_tauri_bridge::{StandaloneBridgeState, build_standalone_menu, emit_menu_action};
use serde::Serialize;
use tauri::{Emitter, Manager};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ShellCliContext {
    cwd: String,
    profile: Option<String>,
}

struct LaunchState(Arc<ShellCliContext>);

#[tauri::command]
async fn get_cli_launch_context(
    state: tauri::State<'_, LaunchState>,
) -> Result<ShellCliContext, DcError> {
    Ok((*state.0).clone())
}

fn main() {
    let action = match cli::parse_args(std::env::args().skip(1)) {
        Ok(action) => action,
        Err(err) => {
            eprintln!("shell-app: {err}\n\n{}", cli::USAGE_TEXT);
            std::process::exit(2);
        }
    };

    let args = match action {
        cli::CliAction::ShowHelp => {
            println!("{}", cli::USAGE_TEXT);
            return;
        }
        cli::CliAction::ShowVersion => {
            println!("shell-app {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        cli::CliAction::Run(args) => args,
    };

    let cwd = cli::resolve_cwd(&args).to_string_lossy().into_owned();
    let context = ShellCliContext {
        cwd,
        profile: args.profile,
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(LaunchState(Arc::new(context)))
        .manage(StandaloneBridgeState::default())
        .setup(|app| {
            let native_menu = build_standalone_menu(app.handle(), "Shell Console")?;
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
            dc_tauri_bridge::common::pick_file_dialog,
            dc_tauri_bridge::common::pick_folder_dialog,
            dc_tauri_bridge::common::save_file_dialog,
            dc_tauri_bridge::common::read_text_file,
            dc_tauri_bridge::shell::detect_shell_profiles,
            dc_tauri_bridge::shell::shell_spawn_session,
            dc_tauri_bridge::shell::shell_write_input,
            dc_tauri_bridge::shell::shell_resize,
            dc_tauri_bridge::shell::shell_signal,
            dc_tauri_bridge::shell::shell_close_session,
        ])
        .run(tauri::generate_context!())
        .unwrap_or_else(|err| eprintln!("error while running Shell Console: {err}"));
}
