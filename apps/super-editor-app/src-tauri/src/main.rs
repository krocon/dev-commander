#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use dc_core::DcError;
use dc_tauri_bridge::{StandaloneBridgeState, build_standalone_menu, emit_menu_action};
use serde::Serialize;
use tauri::{Emitter, Manager};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct SuperEditorCliContext {
    file_paths: Vec<String>,
    mode: Option<String>,
}

struct LaunchState(Arc<SuperEditorCliContext>);

fn resolve_cli_path(path: &PathBuf) -> String {
    if path.is_absolute() {
        return path.to_string_lossy().into_owned();
    }
    std::env::current_dir()
        .map(|cwd| cwd.join(path))
        .unwrap_or_else(|_| path.clone())
        .to_string_lossy()
        .into_owned()
}

fn build_cli_context(args: &cli::SuperEditorCliArgs) -> SuperEditorCliContext {
    // Pass file paths directly so the frontend opens them via streaming
    // `editor_open_file` backed by `dc-editor-core` (no eager `read_to_string` OOM
    // and full non-UTF-8 encoding detection support).
    let file_paths = args.files.iter().map(resolve_cli_path).collect();
    SuperEditorCliContext {
        file_paths,
        mode: args.mode.map(|m| m.as_str().to_string()),
    }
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

    let context = build_cli_context(&args);

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(LaunchState(Arc::new(context)))
        .manage(StandaloneBridgeState::default())
        .setup(|app| {
            let native_menu = build_standalone_menu(app.handle(), "Super-Editor")?;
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
            dc_tauri_bridge::common::read_preview_image,
            dc_tauri_bridge::common::read_image_file,
            dc_tauri_bridge::editor::editor_list_buffers,
            dc_tauri_bridge::editor::editor_open_file,
            dc_tauri_bridge::editor::editor_create_buffer,
            dc_tauri_bridge::editor::editor_close_buffer,
            dc_tauri_bridge::editor::editor_reload_buffer,
            dc_tauri_bridge::editor::editor_save_file,
            dc_tauri_bridge::editor::editor_get_frame,
            dc_tauri_bridge::editor::editor_get_text,
            dc_tauri_bridge::editor::editor_apply_edit,
            dc_tauri_bridge::editor::editor_apply_multi_edit,
            dc_tauri_bridge::editor::editor_undo,
            dc_tauri_bridge::editor::editor_redo,
            dc_tauri_bridge::editor::editor_set_caret,
            dc_tauri_bridge::editor::editor_set_selections,
            dc_tauri_bridge::editor::editor_get_selected_text,
            dc_tauri_bridge::editor::editor_cut_selection,
            dc_tauri_bridge::editor::editor_search,
            dc_tauri_bridge::editor::editor_replace_matches,
            dc_tauri_bridge::editor::editor_set_read_only,
            dc_tauri_bridge::editor::editor_reopen_with_encoding,
            dc_tauri_bridge::editor::editor_set_save_encoding,
            dc_tauri_bridge::editor::editor_set_eol,
            dc_tauri_bridge::editor::editor_set_indent_style,
            dc_tauri_bridge::editor::editor_set_language,
            dc_tauri_bridge::editor::editor_set_decorations,
            dc_tauri_bridge::editor::editor_toggle_fold,
            dc_tauri_bridge::editor::editor_get_minimap_slice,
            dc_tauri_bridge::editor::editor_get_viewport_brackets,
            dc_tauri_bridge::editor::editor_complete_words,
            dc_tauri_bridge::editor::editor_get_buffer_outline,
            dc_tauri_bridge::editor::editor_get_buffer_folds,
            dc_tauri_bridge::editor_structure::editor_get_buffer_sticky_lines,
            dc_tauri_bridge::editor_structure::editor_get_tag_depths,
            dc_tauri_bridge::editor::editor_get_outline,
            dc_tauri_bridge::editor::editor_get_folds,
            dc_tauri_bridge::editor::editor_get_sticky_lines,
            dc_tauri_bridge::editor::editor_get_enclosing_block,
            dc_tauri_bridge::editor::editor_get_recent_edits,
            dc_tauri_bridge::editor_text_context::editor_get_text_context,
            dc_tauri_bridge::editor_compare::editor_compare_source,
            dc_tauri_bridge::editor_compare::editor_apply_compare_result,
            dc_tauri_bridge::editor::editor_subscribe_derived,
            dc_tauri_bridge::editor::editor_unsubscribe_derived,
            dc_tauri_bridge::editor::editor_vim_set_enabled,
            dc_tauri_bridge::editor::editor_vim_key,
            dc_tauri_bridge::editor::editor_check_spelling,
            dc_tauri_bridge::editor::editor_spell_add_word,
            dc_tauri_bridge::editor::editor_spell_ignore_word,
        ])
        .run(tauri::generate_context!())
        .unwrap_or_else(|err| eprintln!("error while running Super-Editor: {err}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_context_passes_file_paths_for_streaming_without_eager_reading() {
        // `temp_dir()` is absolute on every OS; a literal `/tmp/...` is drive-relative on Windows.
        let missing = std::env::temp_dir().join("dc-does-not-need-to-be-read-eagerly.ts");
        let args = cli::SuperEditorCliArgs {
            files: vec![missing.clone()],
            mode: Some(cli::RequestedMode::Json),
        };
        let ctx = build_cli_context(&args);
        assert_eq!(ctx.file_paths, vec![missing.to_string_lossy().into_owned()]);
        assert_eq!(ctx.mode.as_deref(), Some("json"));
    }
}
