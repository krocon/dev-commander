use crate::error::DcResult;
use crate::fs::{atomic_write_json, read_json_optional};
use crate::theme::find_theme;
use crate::user_themes::is_user_theme_id;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const SETTINGS_FILE_NAME: &str = "settings.json";
pub const MIN_UI_ZOOM: u16 = 80;
pub const MAX_UI_ZOOM: u16 = 150;
pub const MIN_FONT_SIZE: u16 = 10;
pub const MAX_FONT_SIZE: u16 = 24;

pub const VALID_ICON_THEMES: &[&str] = &["islands", "codicons", "material", "monochrome-hc"];
pub const VALID_STRIPE_STYLES: &[&str] = &["iconsAndLabels", "iconsOnly"];
pub const VALID_LOCALE_PREFERENCES: &[&str] = &["auto", "en", "de", "fr", "es", "pl", "ru"];
pub const CODE_COMPLETION_SETTINGS_FILE_NAME: &str = "code_completion_settings.json";
pub const VALID_CASE_SENSITIVITIES: &[&str] = &["firstLetter", "all", "none"];
pub const VALID_TAB_ACCEPT_MODES: &[&str] = &["replace", "insert"];
pub const VALID_INLINE_COMPLETION_MODES: &[&str] =
    &["off", "localFullLine", "localMultiLine", "cloud"];
pub const VALID_POSTFIX_EXPAND_KEYS: &[&str] = &["tab", "enter", "space"];
pub const VALID_PYTHON_SERVERS: &[&str] = &["auto", "basedpyright", "pyright", "pylsp"];
pub const VALID_PYTHON_TYPE_CHECK_MODES: &[&str] = &["off", "basic", "standard", "strict"];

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
    pub locale: String,
    pub onboarding_completed: bool,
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
            locale: "auto".to_string(),
            onboarding_completed: false,
        }
    }
}

impl AppearanceSettings {
    /// Clamps numeric fields and resolves unknown theme IDs back to valid defaults.
    pub fn sanitized(mut self) -> Self {
        // Whether a user theme still exists is for the frontend: it falls back to a built-in.
        let known = |id: &str| find_theme(id).is_some() || is_user_theme_id(id);
        if !known(&self.ide_theme_id) {
            self.ide_theme_id = "islands-light".to_string();
        }
        if self.link_editor_to_ide_theme || !known(&self.editor_scheme_id) {
            self.editor_scheme_id = self.ide_theme_id.clone();
        }
        if !VALID_ICON_THEMES.contains(&self.icon_theme_id.as_str()) {
            self.icon_theme_id = "islands".to_string();
        }
        if !VALID_STRIPE_STYLES.contains(&self.tool_window_stripe_style.as_str()) {
            self.tool_window_stripe_style = "iconsAndLabels".to_string();
        }
        if !VALID_LOCALE_PREFERENCES.contains(&self.locale.as_str()) {
            self.locale = "auto".to_string();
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

/// Normalizes a raw OS locale tag (e.g. `de_DE.UTF-8`, `fr-CA`, `pl_PL`, `ru_RU`) to a supported
/// UI locale (`"en"`, `"de"`, `"fr"`, `"es"`, `"pl"`, or `"ru"`).
pub fn normalize_locale_tag(raw: &str) -> &'static str {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty()
        || trimmed == "c"
        || trimmed == "posix"
        || trimmed.starts_with("c.")
        || trimmed.starts_with("posix.")
    {
        return "en";
    }
    let primary = trimmed.split(['_', '-', '.']).next().unwrap_or_default();
    match primary {
        "de" => "de",
        "fr" => "fr",
        "es" => "es",
        "pl" => "pl",
        "ru" => "ru",
        _ => "en",
    }
}

fn is_meaningful_locale_env(raw: &str) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    !lower.is_empty()
        && lower != "c"
        && lower != "posix"
        && !lower.starts_with("c.")
        && !lower.starts_with("posix.")
}

/// Detects the preferred supported UI locale (`"en"`, `"de"`, `"fr"`, `"es"`, `"pl"`, or `"ru"`) from the host OS / environment.
pub fn detect_system_locale() -> String {
    if let Ok(explicit) = std::env::var("DC_LOCALE")
        && !explicit.trim().is_empty()
    {
        return normalize_locale_tag(&explicit).to_string();
    }
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(key)
            && is_meaningful_locale_env(&val)
        {
            return normalize_locale_tag(&val).to_string();
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(output) = std::process::Command::new("defaults")
            .args(["read", "-g", "AppleLocale"])
            .output()
            && output.status.success()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            if is_meaningful_locale_env(&text) {
                return normalize_locale_tag(&text).to_string();
            }
        }
    }
    "en".to_string()
}

/// Resolves an explicit or `"auto"` locale preference into a concrete supported locale
/// (`"en"`, `"de"`, `"fr"`, `"es"`, `"pl"`, or `"ru"`).
pub fn resolve_effective_locale(preference: &str) -> String {
    match preference.trim() {
        "en" => "en".to_string(),
        "de" => "de".to_string(),
        "fr" => "fr".to_string(),
        "es" => "es".to_string(),
        "pl" => "pl".to_string(),
        "ru" => "ru".to_string(),
        _ => detect_system_locale(),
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CodeCompletionSettings {
    pub auto_popup_enabled: bool,
    pub auto_popup_delay_ms: u16,
    pub case_sensitivity: String,
    pub sort_by_frecency: bool,
    pub show_parameter_info_popup: bool,
    pub show_documentation_popup: bool,
    pub insert_selected_on_commit_chars: bool,
    pub tab_accept_mode: String,
    pub inline_completion_mode: String,
    pub inline_completion_delay_ms: u16,
    pub local_fim_base_url: String,
    pub local_fim_model: String,
    pub postfix_expand_key: String,
    pub disabled_postfix_ids: Vec<String>,
}

impl Default for CodeCompletionSettings {
    fn default() -> Self {
        Self {
            auto_popup_enabled: true,
            auto_popup_delay_ms: 60,
            case_sensitivity: "firstLetter".to_string(),
            sort_by_frecency: true,
            show_parameter_info_popup: true,
            show_documentation_popup: true,
            insert_selected_on_commit_chars: false,
            tab_accept_mode: "replace".to_string(),
            inline_completion_mode: "localFullLine".to_string(),
            inline_completion_delay_ms: 140,
            local_fim_base_url: "http://127.0.0.1:11434".to_string(),
            local_fim_model: String::new(),
            postfix_expand_key: "tab".to_string(),
            disabled_postfix_ids: Vec::new(),
        }
    }
}

impl CodeCompletionSettings {
    pub fn sanitized(mut self) -> Self {
        self.auto_popup_delay_ms = self.auto_popup_delay_ms.min(500);
        if !VALID_CASE_SENSITIVITIES.contains(&self.case_sensitivity.as_str()) {
            self.case_sensitivity = "firstLetter".to_string();
        }
        if !VALID_TAB_ACCEPT_MODES.contains(&self.tab_accept_mode.as_str()) {
            self.tab_accept_mode = "replace".to_string();
        }
        if !VALID_INLINE_COMPLETION_MODES.contains(&self.inline_completion_mode.as_str()) {
            self.inline_completion_mode = "localFullLine".to_string();
        }
        self.inline_completion_delay_ms = self.inline_completion_delay_ms.clamp(50, 1000);
        self.local_fim_base_url = self.local_fim_base_url.trim().to_string();
        if self.local_fim_base_url.is_empty() {
            self.local_fim_base_url = "http://127.0.0.1:11434".to_string();
        }
        self.local_fim_model = self.local_fim_model.trim().to_string();
        if !VALID_POSTFIX_EXPAND_KEYS.contains(&self.postfix_expand_key.as_str()) {
            self.postfix_expand_key = "tab".to_string();
        }
        self.disabled_postfix_ids.retain(|id| !id.trim().is_empty());
        self.disabled_postfix_ids.sort();
        self.disabled_postfix_ids.dedup();
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PythonLanguageSettings {
    pub interpreter_path: String,
    pub server_preference: String,
    pub ruff_enabled: bool,
    pub type_checking_mode: String,
}

impl Default for PythonLanguageSettings {
    fn default() -> Self {
        Self {
            interpreter_path: String::new(),
            server_preference: "auto".to_string(),
            ruff_enabled: true,
            type_checking_mode: "standard".to_string(),
        }
    }
}

impl PythonLanguageSettings {
    pub fn sanitized(mut self) -> Self {
        self.interpreter_path = self.interpreter_path.trim().to_string();
        if !VALID_PYTHON_SERVERS.contains(&self.server_preference.as_str()) {
            self.server_preference = "auto".to_string();
        }
        if !VALID_PYTHON_TYPE_CHECK_MODES.contains(&self.type_checking_mode.as_str()) {
            self.type_checking_mode = "standard".to_string();
        }
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct JavaLanguageSettings {
    pub java_home: String,
    pub jdtls_path: String,
    pub maven_import_enabled: bool,
    pub gradle_import_enabled: bool,
}

impl Default for JavaLanguageSettings {
    fn default() -> Self {
        Self {
            java_home: String::new(),
            jdtls_path: String::new(),
            maven_import_enabled: true,
            gradle_import_enabled: true,
        }
    }
}

impl JavaLanguageSettings {
    pub fn sanitized(mut self) -> Self {
        self.java_home = self.java_home.trim().to_string();
        self.jdtls_path = self.jdtls_path.trim().to_string();
        self
    }
}

pub fn load_code_completion_settings(config_dir: &Path) -> DcResult<CodeCompletionSettings> {
    let path = config_dir.join(CODE_COMPLETION_SETTINGS_FILE_NAME);
    match read_json_optional::<CodeCompletionSettings>(&path)? {
        Some(settings) => Ok(settings.sanitized()),
        None => Ok(CodeCompletionSettings::default()),
    }
}

pub fn save_code_completion_settings(
    config_dir: &Path,
    settings: CodeCompletionSettings,
) -> DcResult<CodeCompletionSettings> {
    let clean = settings.sanitized();
    let path = config_dir.join(CODE_COMPLETION_SETTINGS_FILE_NAME);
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
            locale: "de".to_string(),
            onboarding_completed: true,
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

        let bad_locale = AppearanceSettings {
            locale: "xx-XX".to_string(),
            ..AppearanceSettings::default()
        };
        assert_eq!(bad_locale.sanitized().locale, "auto");
        for valid in ["en", "de", "fr", "es", "pl", "ru"] {
            let valid_locale = AppearanceSettings {
                locale: valid.to_string(),
                ..AppearanceSettings::default()
            };
            assert_eq!(valid_locale.sanitized().locale, valid);
        }
        assert_eq!(normalize_locale_tag("de_DE.UTF-8"), "de");
        assert_eq!(normalize_locale_tag("de-AT"), "de");
        assert_eq!(normalize_locale_tag("de_CH"), "de");
        assert_eq!(normalize_locale_tag("fr_FR.UTF-8"), "fr");
        assert_eq!(normalize_locale_tag("fr-CA"), "fr");
        assert_eq!(normalize_locale_tag("es_MX.UTF-8"), "es");
        assert_eq!(normalize_locale_tag("pl_PL.UTF-8"), "pl");
        assert_eq!(normalize_locale_tag("ru_RU.UTF-8"), "ru");
        assert_eq!(normalize_locale_tag("en_US.UTF-8"), "en");
        assert_eq!(normalize_locale_tag("C.UTF-8"), "en");
        assert_eq!(normalize_locale_tag(""), "en");
    }

    #[test]
    fn sanitizes_and_persists_code_completion_python_and_java_settings() {
        let dir = TempDir::new().expect("temp dir");
        assert_eq!(
            load_code_completion_settings(dir.path()).expect("default"),
            CodeCompletionSettings::default()
        );

        let dirty = CodeCompletionSettings {
            auto_popup_enabled: false,
            auto_popup_delay_ms: 9999,
            case_sensitivity: "invalid".to_string(),
            sort_by_frecency: false,
            show_parameter_info_popup: false,
            show_documentation_popup: false,
            insert_selected_on_commit_chars: true,
            tab_accept_mode: "bogus".to_string(),
            inline_completion_mode: "cloud".to_string(),
            inline_completion_delay_ms: 10,
            local_fim_base_url: "   ".to_string(),
            local_fim_model: "  qwen2.5-coder:1.5b  ".to_string(),
            postfix_expand_key: "enter".to_string(),
            disabled_postfix_ids: vec!["rust:.ok".to_string(), "rust:.ok".to_string()],
        };
        let saved = save_code_completion_settings(dir.path(), dirty).expect("save");
        assert_eq!(saved.auto_popup_delay_ms, 500);
        assert_eq!(saved.case_sensitivity, "firstLetter");
        assert_eq!(saved.tab_accept_mode, "replace");
        assert_eq!(saved.inline_completion_mode, "cloud");
        assert_eq!(saved.inline_completion_delay_ms, 50);
        assert_eq!(saved.local_fim_base_url, "http://127.0.0.1:11434");
        assert_eq!(saved.local_fim_model, "qwen2.5-coder:1.5b");
        assert_eq!(saved.postfix_expand_key, "enter");
        assert_eq!(saved.disabled_postfix_ids, vec!["rust:.ok".to_string()]);
        assert_eq!(
            load_code_completion_settings(dir.path()).expect("reload"),
            saved
        );

        let py = PythonLanguageSettings {
            interpreter_path: "  /repo/.venv/bin/python  ".to_string(),
            server_preference: "unknown".to_string(),
            ruff_enabled: false,
            type_checking_mode: "strict".to_string(),
        }
        .sanitized();
        assert_eq!(py.interpreter_path, "/repo/.venv/bin/python");
        assert_eq!(py.server_preference, "auto");
        assert_eq!(py.type_checking_mode, "strict");

        let java = JavaLanguageSettings {
            java_home: " /Library/Java/Home ".to_string(),
            jdtls_path: " /opt/homebrew/bin/jdtls ".to_string(),
            maven_import_enabled: false,
            gradle_import_enabled: true,
        }
        .sanitized();
        assert_eq!(java.java_home, "/Library/Java/Home");
        assert_eq!(java.jdtls_path, "/opt/homebrew/bin/jdtls");
    }
}
