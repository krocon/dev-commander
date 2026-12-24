#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli;

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use dc_core::{DcError, DcErrorCode, atomic_write_bytes};
use dc_diff::{MergeChunkKind, MergeResult, merge_three_way};
use dc_tauri_bridge::{StandaloneBridgeState, build_standalone_menu, emit_menu_action};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_dialog::DialogExt;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct FileCompareCliContext {
    mode: String,
    left_path: Option<String>,
    right_path: Option<String>,
    base_path: Option<String>,
    output_path: Option<String>,
    left_content: Option<String>,
    right_content: Option<String>,
    base_content: Option<String>,
}

struct LaunchState {
    context: Arc<FileCompareCliContext>,
    authorized_save_paths: Mutex<HashSet<PathBuf>>,
    merge_saved: Arc<AtomicBool>,
}

/// Normalizes a filesystem path into a canonical lexical absolute path so
/// `../` segments or symlinked parents cannot bypass save-path authorization.
fn normalize_auth_path(path: &Path) -> PathBuf {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };

    let mut stack: Vec<Component<'_>> = Vec::new();
    for comp in abs.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(stack.last(), Some(Component::Normal(_))) {
                    stack.pop();
                }
            }
            other => stack.push(other),
        }
    }
    let normalized: PathBuf = stack.iter().collect();

    if let Ok(canon) = dc_core::canonicalize(&normalized) {
        return canon;
    }
    if let (Some(parent), Some(file_name)) = (normalized.parent(), normalized.file_name())
        && let Ok(canon_parent) = dc_core::canonicalize(parent)
    {
        return canon_parent.join(file_name);
    }
    normalized
}

fn is_authorized_merge_output(target: &Path, authorized: &HashSet<PathBuf>) -> bool {
    if target.as_os_str().is_empty() {
        return false;
    }
    let normalized = normalize_auth_path(target);
    authorized.contains(&normalized)
}

/// Computes the process exit code for `git mergetool` compatibility:
/// - In merge mode without a completed save -> exit code `1` (signals aborted merge).
/// - After saving resolved merge output or in non-merge modes -> exit code `0`.
fn compute_mergetool_exit_code(is_merge_mode: bool, merge_saved: bool) -> i32 {
    if is_merge_mode && !merge_saved { 1 } else { 0 }
}

fn render_auto_merge_output(result: &MergeResult) -> String {
    let mut lines: Vec<String> = Vec::new();
    for chunk in &result.chunks {
        match chunk.kind {
            MergeChunkKind::Clean
            | MergeChunkKind::AutoMergedLeft
            | MergeChunkKind::AutoMergedRight => {
                if let Some(resolved) = chunk.resolved_lines.as_ref() {
                    lines.extend(resolved.iter().cloned());
                } else {
                    lines.extend(chunk.base_lines.iter().cloned());
                }
            }
            MergeChunkKind::Conflict => {
                lines.push("<<<<<<< LOCAL".to_string());
                lines.extend(chunk.left_lines.iter().cloned());
                lines.push("||||||| BASE".to_string());
                lines.extend(chunk.base_lines.iter().cloned());
                lines.push("=======".to_string());
                lines.extend(chunk.right_lines.iter().cloned());
                lines.push(">>>>>>> REMOTE".to_string());
            }
        }
    }
    if lines.is_empty() {
        String::new()
    } else {
        format!("{}\n", lines.join("\n"))
    }
}

#[tauri::command]
async fn get_cli_launch_context(
    state: tauri::State<'_, LaunchState>,
) -> Result<FileCompareCliContext, DcError> {
    Ok((*state.context).clone())
}

/// Opens a native OS Save dialog and authorizes the chosen destination path for
/// `save_merge_output`.
#[tauri::command]
async fn authorize_save_merge_dialog(
    app: AppHandle,
    title: Option<String>,
    default_file_name: Option<String>,
    state: tauri::State<'_, LaunchState>,
) -> Result<Option<String>, DcError> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut builder = app.dialog().file();
    if let Some(t) = title.filter(|s| !s.trim().is_empty()) {
        builder = builder.set_title(t);
    }
    if let Some(name) = default_file_name.filter(|s| !s.trim().is_empty()) {
        builder = builder.set_file_name(name);
    }
    builder.save_file(move |picked| {
        let path = picked.and_then(|p| p.into_path().ok());
        let _ = tx.send(path);
    });
    let chosen = rx
        .await
        .map_err(|_| DcError::new(DcErrorCode::Cancelled, "Save dialog cancelled"))?;

    if let Some(path) = chosen {
        let normalized = normalize_auth_path(&path);
        let mut guard = state.authorized_save_paths.lock().map_err(|_| {
            DcError::new(
                DcErrorCode::Internal,
                "save authorization state lock poisoned",
            )
        })?;
        guard.insert(normalized);
        return Ok(Some(path.to_string_lossy().into_owned()));
    }
    Ok(None)
}

#[tauri::command]
async fn save_merge_output(
    output_path: String,
    content: String,
    launch_state: tauri::State<'_, LaunchState>,
    bridge_state: tauri::State<'_, StandaloneBridgeState>,
) -> Result<(), DcError> {
    let path = PathBuf::from(&output_path);
    {
        let guard = launch_state.authorized_save_paths.lock().map_err(|_| {
            DcError::new(
                DcErrorCode::Internal,
                "save authorization state lock poisoned",
            )
        })?;
        if !is_authorized_merge_output(&path, &guard) {
            return Err(DcError::new(
                DcErrorCode::PermissionDenied,
                "Refused to write merge output to an unauthorized path; use the CLI output target or Save As dialog",
            ));
        }
    }

    let write_path = normalize_auth_path(&path);
    tokio::task::spawn_blocking(move || atomic_write_bytes(&write_path, content.as_bytes()))
        .await
        .map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("merge write join error: {err}"),
            )
        })??;

    launch_state.merge_saved.store(true, Ordering::SeqCst);
    bridge_state
        .has_unsaved_changes
        .store(false, Ordering::SeqCst);
    Ok(())
}

fn main() {
    let action = match cli::parse_args(std::env::args().skip(1)) {
        Ok(action) => action,
        Err(err) => {
            eprintln!("file-compare: {err}\n\n{}", cli::USAGE_TEXT);
            std::process::exit(2);
        }
    };

    let args = match action {
        cli::CliAction::ShowHelp => {
            println!("{}", cli::USAGE_TEXT);
            return;
        }
        cli::CliAction::ShowVersion => {
            println!("file-compare {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        cli::CliAction::Run(args) => args,
    };

    let loaded = match cli::load_compare_inputs(&args) {
        Ok(loaded) => loaded,
        Err(err) => {
            eprintln!("file-compare: {err}");
            std::process::exit(2);
        }
    };

    if args.auto_merge {
        let base = loaded.base_content.as_deref().unwrap_or_default();
        let left = loaded.left_content.as_deref().unwrap_or_default();
        let right = loaded.right_content.as_deref().unwrap_or_default();
        let merged = merge_three_way(base, left, right);
        let rendered = render_auto_merge_output(&merged);

        if let Some(output_path) = loaded.output_path.as_deref()
            && let Err(err) = cli::write_resolved_output(output_path, &rendered)
        {
            eprintln!("file-compare: {err}");
            std::process::exit(2);
        }

        if merged.has_conflicts {
            std::process::exit(1);
        }
        return;
    }

    let is_merge_mode = loaded.mode == cli::CompareCliMode::Merge;
    let mut authorized = HashSet::new();
    if let Some(ref output) = loaded.output_path {
        authorized.insert(normalize_auth_path(output));
    }

    let context = FileCompareCliContext {
        mode: loaded.mode.as_frontend_mode().to_string(),
        left_path: loaded.left_path.map(|p| p.to_string_lossy().into_owned()),
        right_path: loaded.right_path.map(|p| p.to_string_lossy().into_owned()),
        base_path: loaded.base_path.map(|p| p.to_string_lossy().into_owned()),
        output_path: loaded.output_path.map(|p| p.to_string_lossy().into_owned()),
        left_content: loaded.left_content,
        right_content: loaded.right_content,
        base_content: loaded.base_content,
    };

    let merge_saved = Arc::new(AtomicBool::new(false));
    let merge_saved_for_exit = Arc::clone(&merge_saved);

    let build_result = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(LaunchState {
            context: Arc::new(context),
            authorized_save_paths: Mutex::new(authorized),
            merge_saved,
        })
        .manage(StandaloneBridgeState::default())
        .setup(|app| {
            let native_menu = build_standalone_menu(app.handle(), "File-Compare")?;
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
            authorize_save_merge_dialog,
            save_merge_output,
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
            dc_tauri_bridge::diff::diff_compute,
            dc_tauri_bridge::diff::diff_merge_three_way,
            dc_tauri_bridge::diff::diff_compare_directories,
            dc_tauri_bridge::diff::diff_compare_directories_with_options,
            dc_tauri_bridge::diff::diff_sync_entry,
            dc_tauri_bridge::diff::diff_sync_entry_with_options,
            dc_tauri_bridge::diff::diff_apply_hunk_to_left,
            dc_tauri_bridge::diff::diff_apply_hunk_to_right,
            dc_tauri_bridge::diff::diff_resolve_conflict,
            dc_tauri_bridge::diff::diff_apply_non_conflicting,
            dc_tauri_bridge::diff::diff_save_text_file,
        ])
        .build(tauri::generate_context!());

    match build_result {
        Ok(app) => {
            app.run(move |_app_handle, event| {
                if let tauri::RunEvent::Exit = event {
                    let code = compute_mergetool_exit_code(
                        is_merge_mode,
                        merge_saved_for_exit.load(Ordering::SeqCst),
                    );
                    if code != 0 {
                        std::process::exit(code);
                    }
                }
            });
        }
        Err(err) => {
            eprintln!("error while building File-Compare: {err}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn mergetool_exit_code_returns_1_when_aborted_without_saving() {
        assert_eq!(compute_mergetool_exit_code(true, false), 1);
    }

    #[test]
    fn mergetool_exit_code_returns_0_after_save_and_in_non_merge_modes() {
        assert_eq!(compute_mergetool_exit_code(true, true), 0);
        assert_eq!(compute_mergetool_exit_code(false, false), 0);
        assert_eq!(compute_mergetool_exit_code(false, true), 0);
    }

    #[test]
    fn save_merge_output_authorization_allows_cli_target_and_rejects_arbitrary_paths() {
        let temp = TempDir::new().unwrap();
        let allowed_output = temp.path().join("merged.rs");
        let arbitrary_target = temp.path().join("unrelated.rs");
        let traversal_target = temp.path().join("sub").join("..").join("unrelated.rs");

        let mut authorized = HashSet::new();
        authorized.insert(normalize_auth_path(&allowed_output));

        assert!(is_authorized_merge_output(&allowed_output, &authorized));
        assert!(!is_authorized_merge_output(&arbitrary_target, &authorized));
        assert!(!is_authorized_merge_output(&traversal_target, &authorized));
        assert!(!is_authorized_merge_output(Path::new(""), &authorized));
    }
}
