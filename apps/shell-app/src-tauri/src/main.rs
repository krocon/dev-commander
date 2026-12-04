#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli;

use std::sync::Arc;

use dc_core::DcError;
use serde::Serialize;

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
        .manage(LaunchState(Arc::new(context)))
        .invoke_handler(tauri::generate_handler![get_cli_launch_context])
        .run(tauri::generate_context!())
        .unwrap_or_else(|err| eprintln!("error while running Shell Console: {err}"));
}
