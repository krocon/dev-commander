use dc_core::{
    AppInfo, DcError, DcErrorCode, DcResult, DirEntry, FilePreview, ThemeDescriptor,
    builtin_themes, current_app_info,
};
use dc_shell::{ShellProfile, detect_profiles};
use std::path::PathBuf;

#[tauri::command]
pub async fn get_app_info() -> DcResult<AppInfo> {
    Ok(current_app_info(tauri::VERSION))
}

#[tauri::command]
pub async fn list_themes() -> DcResult<Vec<ThemeDescriptor>> {
    Ok(builtin_themes())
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

    #[tokio::test]
    async fn app_info_and_themes_commands_return_data() {
        let info = get_app_info().await.expect("get_app_info");
        assert_eq!(info.name, "Dev Commander");

        let themes = list_themes().await.expect("list_themes");
        assert!(themes.len() >= 20);

        let shells = detect_shell_profiles()
            .await
            .expect("detect_shell_profiles");
        assert!(!shells.is_empty());
    }
}
