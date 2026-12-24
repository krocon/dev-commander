//! Common Tauri commands shared by every standalone Dev Commander desktop app
//! (appearance/themes, window title, dirty-close guard, native OS file dialogs).

use crate::{
    StandaloneBridgeState, app_config_dir, join_err, require_welcome_or_trusted_local_workspace,
};
use dc_core::{
    AppearanceSettings, DcError, DcErrorCode, DcResult, ThemeDescriptor, UserTheme, builtin_themes,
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
pub async fn load_appearance_settings() -> DcResult<AppearanceSettings> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || dc_core::load_appearance_settings(&dir))
        .await
        .map_err(join_err)?
}

/// The themes the user saved in the IDE; the standalone apps only show them.
#[tauri::command]
pub async fn load_user_themes() -> DcResult<Vec<UserTheme>> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || dc_core::load_user_themes(&dir))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn save_appearance_settings(
    settings: AppearanceSettings,
) -> DcResult<AppearanceSettings> {
    let dir = app_config_dir();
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

/// Updates the standalone app's active workspace/repository root for Workspace Trust enforcement.
/// Pass `None` or an empty string to clear the active root when no repository is open.
#[tauri::command]
pub async fn set_active_workspace_root(
    root: Option<String>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<()> {
    let normalized = root
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    state.set_active_workspace_root(normalized);
    Ok(())
}

pub(crate) fn validate_external_url(url: &str) -> DcResult<String> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "URL must not be empty",
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "URL must not contain control characters",
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Only http:// and https:// URLs can be opened in the browser",
        ));
    }
    Ok(trimmed.to_string())
}

#[cfg(target_os = "macos")]
fn open_url_native(url: &str) -> DcResult<()> {
    std::process::Command::new("open")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|err| DcError::new(DcErrorCode::IoError, format!("Failed to open URL: {err}")))
}

#[cfg(target_os = "windows")]
fn open_url_native(url: &str) -> DcResult<()> {
    std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn()
        .map(|_| ())
        .map_err(|err| DcError::new(DcErrorCode::IoError, format!("Failed to open URL: {err}")))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_url_native(url: &str) -> DcResult<()> {
    std::process::Command::new("xdg-open")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|err| DcError::new(DcErrorCode::IoError, format!("Failed to open URL: {err}")))
}

/// Opens a validated `http://` or `https://` URL in the OS default browser (allowed on Welcome
/// screen with no open workspace or in a trusted local workspace; blocked in Restricted Mode and
/// remote sessions).
#[tauri::command]
pub async fn open_external_url(
    url: String,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<()> {
    require_welcome_or_trusted_local_workspace(&state)?;
    let validated = validate_external_url(&url)?;
    tokio::task::spawn_blocking(move || open_url_native(&validated))
        .await
        .map_err(join_err)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TestTrustDirGuard;
    use tempfile::TempDir;

    #[test]
    fn validate_external_url_allows_http_https_and_rejects_unsafe_schemes() {
        assert_eq!(
            validate_external_url(" https://github.com/settings/tokens ").expect("https"),
            "https://github.com/settings/tokens"
        );
        assert!(validate_external_url("http://127.0.0.1:8080/tokens").is_ok());
        for bad in [
            "",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "https://github.com\n/evil",
        ] {
            assert!(
                validate_external_url(bad).is_err(),
                "expected rejection for {bad:?}"
            );
        }
    }

    #[tokio::test]
    async fn open_external_url_blocks_untrusted_workspace() {
        let cfg = TempDir::new().expect("cfg");
        let _guard = TestTrustDirGuard::new(cfg.path());
        let untrusted = TempDir::new().expect("untrusted");

        let app = tauri::test::mock_app();
        let state_val = StandaloneBridgeState::default();
        state_val.set_active_workspace_root(Some(untrusted.path().to_path_buf()));
        app.manage(state_val);
        let err = open_external_url(
            "https://github.com/settings/tokens".to_string(),
            app.state::<StandaloneBridgeState>(),
        )
        .await
        .expect_err("untrusted must fail");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);

        // Welcome screen (no active repo) passes the trust guard and reaches URL validation.
        app.state::<StandaloneBridgeState>()
            .set_active_workspace_root(None);
        let welcome_err = open_external_url(
            "javascript:alert(1)".to_string(),
            app.state::<StandaloneBridgeState>(),
        )
        .await
        .expect_err("invalid scheme still rejected on welcome");
        assert_eq!(welcome_err.code, DcErrorCode::InvalidInput);
    }
}
