//! Common Tauri commands shared by every standalone Dev Commander desktop app
//! (appearance/themes, window title, dirty-close guard, native OS file dialogs).

use crate::{StandaloneBridgeState, join_err, resolve_config_dir};
use dc_core::{
    AppearanceSettings, DcError, DcErrorCode, DcResult, ThemeDescriptor, builtin_themes,
};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

const MAX_DIRECT_READ_BYTES: u64 = 16 * 1024 * 1024;

#[tauri::command]
pub async fn list_themes() -> DcResult<Vec<ThemeDescriptor>> {
    Ok(builtin_themes())
}

#[tauri::command]
pub async fn load_appearance_settings(config_dir: Option<String>) -> DcResult<AppearanceSettings> {
    let dir = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || dc_core::load_appearance_settings(&dir))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn save_appearance_settings(
    settings: AppearanceSettings,
    config_dir: Option<String>,
) -> DcResult<AppearanceSettings> {
    let dir = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || dc_core::save_appearance_settings(&dir, settings))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn set_unsaved_changes_state(
    dirty: bool,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<()> {
    state.has_unsaved_changes.store(dirty, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
pub async fn confirm_close_window(
    app: AppHandle,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<()> {
    state.allow_close.store(true, Ordering::SeqCst);
    state.has_unsaved_changes.store(false, Ordering::SeqCst);
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.close();
    }
    Ok(())
}

#[tauri::command]
pub async fn set_window_title(app: AppHandle, title: String) -> DcResult<()> {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_title(&title);
    }
    Ok(())
}

#[tauri::command]
pub async fn pick_file_dialog(
    app: AppHandle,
    title: Option<String>,
    extensions: Option<Vec<String>>,
) -> DcResult<Option<String>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut builder = app.dialog().file();
    if let Some(t) = title.filter(|s| !s.trim().is_empty()) {
        builder = builder.set_title(t);
    }
    if let Some(exts) = extensions.filter(|e| !e.is_empty()) {
        let ext_refs: Vec<&str> = exts.iter().map(String::as_str).collect();
        builder = builder.add_filter("Files", &ext_refs);
    }
    builder.pick_file(move |picked| {
        let path = picked
            .and_then(|p| p.into_path().ok())
            .map(|p| p.to_string_lossy().into_owned());
        let _ = tx.send(path);
    });
    rx.await
        .map_err(|_| DcError::new(DcErrorCode::Cancelled, "File dialog cancelled"))
}

#[tauri::command]
pub async fn pick_folder_dialog(app: AppHandle, title: Option<String>) -> DcResult<Option<String>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut builder = app.dialog().file();
    if let Some(t) = title.filter(|s| !s.trim().is_empty()) {
        builder = builder.set_title(t);
    }
    builder.pick_folder(move |picked| {
        let path = picked
            .and_then(|p| p.into_path().ok())
            .map(|p| p.to_string_lossy().into_owned());
        let _ = tx.send(path);
    });
    rx.await
        .map_err(|_| DcError::new(DcErrorCode::Cancelled, "Folder dialog cancelled"))
}

#[tauri::command]
pub async fn save_file_dialog(
    app: AppHandle,
    title: Option<String>,
    default_file_name: Option<String>,
) -> DcResult<Option<String>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut builder = app.dialog().file();
    if let Some(t) = title.filter(|s| !s.trim().is_empty()) {
        builder = builder.set_title(t);
    }
    if let Some(name) = default_file_name.filter(|s| !s.trim().is_empty()) {
        builder = builder.set_file_name(name);
    }
    builder.save_file(move |picked| {
        let path = picked
            .and_then(|p| p.into_path().ok())
            .map(|p| p.to_string_lossy().into_owned());
        let _ = tx.send(path);
    });
    rx.await
        .map_err(|_| DcError::new(DcErrorCode::Cancelled, "Save dialog cancelled"))
}

/// Reads a local image (size-capped, content-sniffed) for inline Markdown / HTML previews.
#[tauri::command]
pub async fn read_preview_image(path: String) -> DcResult<dc_core::PreviewImage> {
    let file_path = PathBuf::from(path);
    tokio::task::spawn_blocking(move || dc_core::read_preview_image(&file_path))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

/// Reads a local image file (content-sniffed, up to 32 MiB) for the editor image viewer.
#[tauri::command]
pub async fn read_image_file(path: String) -> DcResult<dc_core::PreviewImage> {
    let file_path = PathBuf::from(path);
    tokio::task::spawn_blocking(move || dc_core::read_image_file(&file_path))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn read_text_file(path: String) -> DcResult<String> {
    let file_path = PathBuf::from(path);
    tokio::task::spawn_blocking(move || {
        let meta = std::fs::metadata(&file_path).map_err(|err| {
            DcError::with_path(
                DcErrorCode::IoError,
                format!("Failed to stat {}: {err}", file_path.display()),
                &file_path,
            )
        })?;
        if meta.len() > MAX_DIRECT_READ_BYTES {
            return Err(DcError::with_path(
                DcErrorCode::InvalidInput,
                format!(
                    "File size ({} bytes) exceeds 16 MB direct-read limit; use streaming editor instead",
                    meta.len()
                ),
                &file_path,
            ));
        }
        std::fs::read_to_string(&file_path).map_err(|err| {
            DcError::with_path(
                DcErrorCode::IoError,
                format!("Failed to read {}: {err}", file_path.display()),
                &file_path,
            )
        })
    })
    .await
    .map_err(join_err)?
}
