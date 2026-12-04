use crate::error::DcResult;
use crate::fs::{atomic_write_json, read_json_optional};
use crate::theme::find_theme;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const SETTINGS_FILE_NAME: &str = "settings.json";
pub const MIN_UI_ZOOM: u16 = 80;
pub const MAX_UI_ZOOM: u16 = 150;
pub const MIN_FONT_SIZE: u16 = 10;
pub const MAX_FONT_SIZE: u16 = 24;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppearanceSettings {
    pub ide_theme_id: String,
    pub editor_scheme_id: String,
    pub link_editor_to_ide_theme: bool,
    pub sync_with_os: bool,
    pub compact_mode: bool,
    pub ui_zoom: u16,
    pub custom_ui_font: Option<String>,
    pub custom_ui_font_size: u16,
    pub different_tool_window_background: bool,
    pub use_project_colors_in_main_toolbar: bool,
    pub project_accent_color: Option<String>,
    pub use_contrast_scrollbars: bool,
    pub color_vision_deficiency: bool,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            ide_theme_id: "islands-light".to_string(),
            editor_scheme_id: "islands-light".to_string(),
            link_editor_to_ide_theme: true,
            sync_with_os: false,
            compact_mode: false,
            ui_zoom: 100,
            custom_ui_font: None,
            custom_ui_font_size: 13,
            different_tool_window_background: false,
            use_project_colors_in_main_toolbar: true,
            project_accent_color: None,
            use_contrast_scrollbars: false,
            color_vision_deficiency: false,
        }
    }
}

impl AppearanceSettings {
    /// Clamps numeric fields and resolves unknown theme IDs back to valid defaults.
    pub fn sanitized(mut self) -> Self {
        if find_theme(&self.ide_theme_id).is_none() {
            self.ide_theme_id = "islands-light".to_string();
        }
        if self.link_editor_to_ide_theme || find_theme(&self.editor_scheme_id).is_none() {
            self.editor_scheme_id = self.ide_theme_id.clone();
        }
        self.ui_zoom = self.ui_zoom.clamp(MIN_UI_ZOOM, MAX_UI_ZOOM);
        self.custom_ui_font_size = self.custom_ui_font_size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
        self.custom_ui_font = self
            .custom_ui_font
            .map(|f| f.trim().to_string())
            .filter(|f| !f.is_empty());
        self.project_accent_color = self
            .project_accent_color
            .map(|c| c.trim().to_string())
            .filter(|c| c.starts_with('#') && c.len() == 7);
        self
    }
}

pub fn load_appearance_settings(config_dir: &Path) -> DcResult<AppearanceSettings> {
    let path = config_dir.join(SETTINGS_FILE_NAME);
    match read_json_optional::<AppearanceSettings>(&path)? {
        Some(settings) => Ok(settings.sanitized()),
        None => Ok(AppearanceSettings::default()),
    }
}

pub fn save_appearance_settings(
    config_dir: &Path,
    settings: AppearanceSettings,
) -> DcResult<AppearanceSettings> {
    let clean = settings.sanitized();
    let path = config_dir.join(SETTINGS_FILE_NAME);
    atomic_write_json(&path, &clean)?;
    Ok(clean)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn loads_defaults_when_settings_file_missing() {
        let dir = TempDir::new().expect("temp dir");
        let loaded = load_appearance_settings(dir.path()).expect("load default");
        assert_eq!(loaded, AppearanceSettings::default());
    }

    #[test]
    fn sanitizes_and_persists_appearance_settings_atomically() {
        let dir = TempDir::new().expect("temp dir");
        let input = AppearanceSettings {
            ide_theme_id: "moonlight".to_string(),
            editor_scheme_id: "dracula".to_string(),
            link_editor_to_ide_theme: false,
            sync_with_os: false,
            compact_mode: true,
            ui_zoom: 250,
            custom_ui_font: Some("  IBM Plex Sans  ".to_string()),
            custom_ui_font_size: 4,
            different_tool_window_background: true,
            use_project_colors_in_main_toolbar: true,
            project_accent_color: Some("#3b82f6".to_string()),
            use_contrast_scrollbars: true,
            color_vision_deficiency: true,
        };

        let saved = save_appearance_settings(dir.path(), input).expect("save settings");
        assert_eq!(saved.ui_zoom, MAX_UI_ZOOM);
        assert_eq!(saved.custom_ui_font_size, MIN_FONT_SIZE);
        assert_eq!(saved.custom_ui_font.as_deref(), Some("IBM Plex Sans"));
        assert_eq!(saved.editor_scheme_id, "dracula");

        let reloaded = load_appearance_settings(dir.path()).expect("reload settings");
        assert_eq!(reloaded, saved);
    }
}
