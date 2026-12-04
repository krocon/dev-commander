#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli;

use std::fs;
use std::path::Path;
use std::sync::Arc;

use dc_core::DcError;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CliOpenFilePayload {
    path: String,
    title: String,
    text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SuperEditorCliContext {
    files: Vec<CliOpenFilePayload>,
    mode: Option<String>,
}

struct LaunchState(Arc<SuperEditorCliContext>);

fn load_file_payload(path: &Path) -> Option<CliOpenFilePayload> {
    let text = fs::read_to_string(path).ok()?;
    let title = path
        .file_name()
        .and_then(|name| name.to_str())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| path.to_string_lossy().into_owned());
    Some(CliOpenFilePayload {
        path: path.to_string_lossy().into_owned(),
        title,
        text,
    })
}

#[tauri::command]
async fn get_cli_launch_context(
    state: tauri::State<'_, LaunchState>,
) -> Result<SuperEditorCliContext, DcError> {
    Ok((*state.0).clone())
}

fn main() {
    let action = match cli::parse_args(std::env::args().skip(1)) {
        Ok(action) => action,
        Err(err) => {
            eprintln!("super-editor: {err}\n\n{}", cli::USAGE_TEXT);
            std::process::exit(2);
        }
    };

    let args = match action {
        cli::CliAction::ShowHelp => {
            println!("{}", cli::USAGE_TEXT);
            return;
        }
        cli::CliAction::ShowVersion => {
            println!("super-editor {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        cli::CliAction::Run(args) => args,
    };

    let files = args
        .files
        .iter()
        .filter_map(|path| load_file_payload(path))
        .collect();

    let context = SuperEditorCliContext {
        files,
        mode: args.mode.map(|m| m.as_str().to_string()),
    };

    tauri::Builder::default()
        .manage(LaunchState(Arc::new(context)))
        .invoke_handler(tauri::generate_handler![get_cli_launch_context])
        .run(tauri::generate_context!())
        .unwrap_or_else(|err| eprintln!("error while running Super-Editor: {err}"));
}
