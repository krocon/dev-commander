use super::*;

#[tauri::command]
pub async fn set_unsaved_changes_state(
    has_unsaved: bool,
    window: tauri::WebviewWindow,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    state.set_window_unsaved(window.label(), has_unsaved);
    Ok(())
}

/// The page of the calling window got the question whether it may close.
#[tauri::command]
pub async fn close_request_heard(app: AppHandle, window: tauri::WebviewWindow) -> DcResult<()> {
    crate::quit::close_request_heard(&app, window.label());
    Ok(())
}

/// The user has decided about the unsaved files of the calling window.
#[tauri::command]
pub async fn confirm_close_window(app: AppHandle, window: tauri::WebviewWindow) -> DcResult<()> {
    crate::quit::confirm_close(&app, window.label());
    Ok(())
}

/// Returns the authoritative OS application configuration directory determined strictly in Rust
/// (never supplied by WebView IPC arguments). Under `#[cfg(test)]`, honors `TestTrustDirGuard`.

#[tauri::command]
pub async fn get_app_info() -> DcResult<AppInfo> {
    Ok(current_app_info(tauri::VERSION))
}

#[tauri::command]
pub async fn list_themes() -> DcResult<Vec<ThemeDescriptor>> {
    Ok(builtin_themes())
}

#[tauri::command]
pub async fn load_appearance_settings() -> DcResult<AppearanceSettings> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || dc_core::load_appearance_settings(&dir))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn save_appearance_settings(
    settings: AppearanceSettings,
) -> DcResult<AppearanceSettings> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || dc_core::save_appearance_settings(&dir, settings))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn load_user_themes() -> DcResult<Vec<UserTheme>> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || dc_core::load_user_themes(&dir))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn save_user_theme(theme: UserThemeDraft) -> DcResult<UserTheme> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || dc_core::save_user_theme(&dir, theme))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn delete_user_theme(id: String) -> DcResult<()> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || dc_core::delete_user_theme(&dir, &id))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn load_workspace_layout() -> DcResult<WorkspaceLayout> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || dc_core::load_workspace_layout(&dir))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn save_workspace_layout(layout: WorkspaceLayout) -> DcResult<WorkspaceLayout> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || dc_core::save_workspace_layout(&dir, layout))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn load_keymap_config() -> DcResult<KeymapConfig> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || dc_core::load_keymap_config(&dir))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn save_keymap_config(config: KeymapConfig) -> DcResult<KeymapConfig> {
    let dir = app_config_dir();
    tokio::task::spawn_blocking(move || dc_core::save_keymap_config(&dir, config))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn detect_keymap_conflicts(
    bindings: Vec<KeyBindingEntry>,
) -> DcResult<Vec<KeymapConflict>> {
    Ok(dc_core::detect_keymap_conflicts(&bindings))
}

// --- Prompt 004: Workspace, Project Explorer & Local History ---

#[tauri::command]
pub async fn load_ide_settings_doc() -> DcResult<Option<String>> {
    let file = app_config_dir().join("ide_settings.json");
    tokio::task::spawn_blocking(move || {
        if !file.exists() {
            return Ok(None);
        }
        let raw = std::fs::read_to_string(&file).map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to read ide_settings.json: {err}"),
            )
        })?;
        Ok(Some(raw))
    })
    .await
    .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn save_ide_settings_doc(settings_json: String) -> DcResult<()> {
    let file = app_config_dir().join("ide_settings.json");
    tokio::task::spawn_blocking(move || atomic_write_bytes(&file, settings_json.as_bytes()))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}
