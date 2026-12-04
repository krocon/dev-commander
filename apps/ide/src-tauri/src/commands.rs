use dc_core::{
    AppInfo, AppearanceSettings, DcError, DcErrorCode, DcResult, DirEntry, FilePreview,
    KeyBindingEntry, KeymapConfig, KeymapConflict, ThemeDescriptor, WorkspaceLayout,
    builtin_themes, current_app_info, default_config_dir,
};
use dc_shell::{ShellProfile, detect_profiles};
use std::path::PathBuf;

fn resolve_config_dir(config_dir: Option<String>) -> PathBuf {
    config_dir
        .filter(|dir| !dir.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(default_config_dir)
}

#[tauri::command]
pub async fn get_app_info() -> DcResult<AppInfo> {
    Ok(current_app_info(tauri::VERSION))
}

#[tauri::command]
pub async fn list_themes() -> DcResult<Vec<ThemeDescriptor>> {
    Ok(builtin_themes())
}

#[tauri::command]
pub async fn load_appearance_settings(config_dir: Option<String>) -> DcResult<AppearanceSettings> {
    let dir = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || dc_core::load_appearance_settings(&dir))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn save_appearance_settings(
    settings: AppearanceSettings,
    config_dir: Option<String>,
) -> DcResult<AppearanceSettings> {
    let dir = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || dc_core::save_appearance_settings(&dir, settings))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn load_workspace_layout(config_dir: Option<String>) -> DcResult<WorkspaceLayout> {
    let dir = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || dc_core::load_workspace_layout(&dir))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn save_workspace_layout(
    layout: WorkspaceLayout,
    config_dir: Option<String>,
) -> DcResult<WorkspaceLayout> {
    let dir = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || dc_core::save_workspace_layout(&dir, layout))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn load_keymap_config(config_dir: Option<String>) -> DcResult<KeymapConfig> {
    let dir = resolve_config_dir(config_dir);
    tokio::task::spawn_blocking(move || dc_core::load_keymap_config(&dir))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn save_keymap_config(
    config: KeymapConfig,
    config_dir: Option<String>,
) -> DcResult<KeymapConfig> {
    let dir = resolve_config_dir(config_dir);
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

#[tauri::command]
pub async fn read_directory(path: String) -> DcResult<Vec<DirEntry>> {
    let dir_path = PathBuf::from(path);
    tokio::task::spawn_blocking(move || dc_core::read_directory(&dir_path))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn read_text_preview(path: String, max_bytes: Option<usize>) -> DcResult<FilePreview> {
    let file_path = PathBuf::from(path);
    tokio::task::spawn_blocking(move || dc_core::read_text_preview(&file_path, max_bytes))
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))?
}

#[tauri::command]
pub async fn detect_shell_profiles() -> DcResult<Vec<ShellProfile>> {
    tokio::task::spawn_blocking(detect_profiles)
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("task join error: {err}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[tokio::test]
    async fn app_info_and_themes_commands_return_data() {
        let info = get_app_info().await.expect("get_app_info");
        assert_eq!(info.name, "Dev Commander");

        let themes = list_themes().await.expect("list_themes");
        assert_eq!(themes.len(), 24);

        let shells = detect_shell_profiles()
            .await
            .expect("detect_shell_profiles");
        assert!(!shells.is_empty());
    }

    #[tokio::test]
    async fn settings_and_layout_commands_roundtrip() {
        let dir = TempDir::new().expect("temp dir");
        let dir_str = dir.path().to_string_lossy().into_owned();

        let mut settings = load_appearance_settings(Some(dir_str.clone()))
            .await
            .expect("load settings");
        settings.ide_theme_id = "moonlight".to_string();
        settings.ui_zoom = 115;

        let saved_settings = save_appearance_settings(settings, Some(dir_str.clone()))
            .await
            .expect("save settings");
        assert_eq!(saved_settings.ide_theme_id, "moonlight");
        assert_eq!(saved_settings.ui_zoom, 115);

        let mut layout = load_workspace_layout(Some(dir_str.clone()))
            .await
            .expect("load layout");
        layout.left_dock.size_px = 300;
        let saved_layout = save_workspace_layout(layout, Some(dir_str))
            .await
            .expect("save layout");
        assert_eq!(saved_layout.left_dock.size_px, 300);
    }
}
