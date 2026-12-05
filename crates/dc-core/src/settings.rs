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

pub const VALID_ICON_THEMES: &[&str] = &["islands", "codicons", "material", "monochrome-hc"];
pub const VALID_STRIPE_STYLES: &[&str] = &["iconsAndLabels", "iconsOnly"];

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
    pub icon_theme_id: String,
    pub show_icons_in_menus: bool,
    pub tool_window_stripe_style: String,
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
            icon_theme_id: "islands".to_string(),
            show_icons_in_menus: true,
            tool_window_stripe_style: "iconsAndLabels".to_string(),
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
        if !VALID_ICON_THEMES.contains(&self.icon_theme_id.as_str()) {
            self.icon_theme_id = "islands".to_string();
        }
        if !VALID_STRIPE_STYLES.contains(&self.tool_window_stripe_style.as_str()) {
            self.tool_window_stripe_style = "iconsAndLabels".to_string();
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
            .filter(|c| crate::theme::parse_hex_color(c).is_some());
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
            icon_theme_id: "material".to_string(),
            show_icons_in_menus: false,
            tool_window_stripe_style: "iconsOnly".to_string(),
        };

        let saved = save_appearance_settings(dir.path(), input).expect("save settings");
        assert_eq!(saved.ui_zoom, MAX_UI_ZOOM);
        assert_eq!(saved.custom_ui_font_size, MIN_FONT_SIZE);
        assert_eq!(saved.custom_ui_font.as_deref(), Some("IBM Plex Sans"));
        assert_eq!(saved.editor_scheme_id, "dracula");
        assert_eq!(saved.icon_theme_id, "material");
        assert!(!saved.show_icons_in_menus);
        assert_eq!(saved.tool_window_stripe_style, "iconsOnly");

        let reloaded = load_appearance_settings(dir.path()).expect("reload settings");
        assert_eq!(reloaded, saved);
    }

    #[test]
    fn sanitizes_unknown_icon_theme_and_stripe_style_to_defaults() {
        let dirty = AppearanceSettings {
            icon_theme_id: "unknown-pack".to_string(),
            tool_window_stripe_style: "invalid".to_string(),
            ..AppearanceSettings::default()
        };
        let clean = dirty.sanitized();
        assert_eq!(clean.icon_theme_id, "islands");
        assert_eq!(clean.tool_window_stripe_style, "iconsAndLabels");

        let utf8_accent = AppearanceSettings {
            project_accent_color: Some("#\u{20AC}\u{20AC}".to_string()),
            ..AppearanceSettings::default()
        };
        assert_eq!(utf8_accent.sanitized().project_accent_color, None);
    }
}
