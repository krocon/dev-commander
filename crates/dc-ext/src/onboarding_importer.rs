//! First-run onboarding editor importer for VS Code, Cursor, JetBrains (WebStorm / IntelliJ),
//! and Zed.
//!
//! Provides honest pre-import previews clearly separating what **will** be imported (settings,
//! theme mapping, keymap, snippets, sanitized MCP servers, AI rules) from what **will not**
//! be imported (JS/Node extensions, JetBrains proprietary plugins, secrets/API keys, unmapped
//! editor-specific settings).

use crate::onboarding_parsers::parse_editor_bundle;
use dc_core::{
    DcError, DcErrorCode, DcResult, KeymapProfileId, atomic_write_json, load_appearance_settings,
    load_keymap_config, read_json_optional, save_appearance_settings, save_keymap_config,
    validate_sync_target_path,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum OnboardingSourceEditor {
    VsCode,
    Cursor,
    JetBrains,
    Zed,
}

impl OnboardingSourceEditor {
    pub const ALL: [Self; 4] = [Self::VsCode, Self::Cursor, Self::JetBrains, Self::Zed];

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::VsCode => "VS Code",
            Self::Cursor => "Cursor",
            Self::JetBrains => "JetBrains (WebStorm / IntelliJ)",
            Self::Zed => "Zed",
        }
    }

    pub const fn default_keymap_profile(self) -> &'static str {
        match self {
            Self::JetBrains => {
                #[cfg(target_os = "macos")]
                {
                    "webstorm-macos"
                }
                #[cfg(not(target_os = "macos"))]
                {
                    "webstorm-win-linux"
                }
            }
            Self::VsCode | Self::Cursor | Self::Zed => "vscode",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DetectedExternalEditor {
    pub editor: OnboardingSourceEditor,
    pub display_name: String,
    pub installed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub config_dir: Option<String>,
    pub detected_categories: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingMappedSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub theme_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub mapped_theme_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub font_size: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub tab_size: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub insert_spaces: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub word_wrap: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub vim_mode: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingPreviewItem {
    pub id: String,
    pub category: String,
    pub title_key: String,
    pub detail: String,
    pub item_count: usize,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingSkippedItem {
    pub category: String,
    pub reason_key: String,
    pub detail: String,
    pub item_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingMcpServerPreview {
    pub id: String,
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub url: Option<String>,
    pub stripped_secret_env_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingRulePreview {
    pub id: String,
    pub title: String,
    pub source_file: String,
    pub globs: Vec<String>,
    pub content_chars: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingImportPreview {
    pub editor: OnboardingSourceEditor,
    pub display_name: String,
    pub found: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub source_dir: Option<String>,
    pub recommended_keymap_profile: String,
    pub mapped_settings: OnboardingMappedSettings,
    pub will_import: Vec<OnboardingPreviewItem>,
    pub will_not_import: Vec<OnboardingSkippedItem>,
    pub keybindings_count: usize,
    pub snippets_count: usize,
    pub mcp_servers: Vec<OnboardingMcpServerPreview>,
    pub rules: Vec<OnboardingRulePreview>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingImportApplyRequest {
    pub editor: OnboardingSourceEditor,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub source_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub workspace_root: Option<String>,
    pub selected_categories: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingImportApplyResult {
    pub editor: OnboardingSourceEditor,
    pub applied_categories: Vec<String>,
    pub settings_applied: usize,
    pub keybindings_imported: usize,
    pub snippets_imported: usize,
    pub mcp_servers_imported: usize,
    pub rules_imported: usize,
    pub secrets_stripped: usize,
    pub skipped_items_count: usize,
}

fn user_home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE").map(PathBuf::from)
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME").map(PathBuf::from)
    }
}

/// Resolves standard OS installation config directory for an external editor (honest: `None` if absent).
pub fn default_editor_config_dir(editor: OnboardingSourceEditor) -> Option<PathBuf> {
    let home = user_home_dir()?;
    let candidates: Vec<PathBuf> = match editor {
        OnboardingSourceEditor::VsCode => {
            #[cfg(target_os = "macos")]
            {
                vec![home.join("Library/Application Support/Code/User")]
            }
            #[cfg(windows)]
            {
                std::env::var_os("APPDATA")
                    .map(|a| vec![PathBuf::from(a).join("Code/User")])
                    .unwrap_or_default()
            }
            #[cfg(all(unix, not(target_os = "macos")))]
            {
                vec![home.join(".config/Code/User")]
            }
        }
        OnboardingSourceEditor::Cursor => {
            #[cfg(target_os = "macos")]
            {
                vec![home.join("Library/Application Support/Cursor/User")]
            }
            #[cfg(windows)]
            {
                std::env::var_os("APPDATA")
                    .map(|a| vec![PathBuf::from(a).join("Cursor/User")])
                    .unwrap_or_default()
            }
            #[cfg(all(unix, not(target_os = "macos")))]
            {
                vec![home.join(".config/Cursor/User")]
            }
        }
        OnboardingSourceEditor::JetBrains => {
            let jb_root = {
                #[cfg(target_os = "macos")]
                {
                    home.join("Library/Application Support/JetBrains")
                }
                #[cfg(windows)]
                {
                    std::env::var_os("APPDATA")
                        .map(|a| PathBuf::from(a).join("JetBrains"))
                        .unwrap_or_else(|| home.join("AppData/Roaming/JetBrains"))
                }
                #[cfg(all(unix, not(target_os = "macos")))]
                {
                    home.join(".config/JetBrains")
                }
            };
            let mut dirs = Vec::new();
            if let Ok(entries) = std::fs::read_dir(&jb_root) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if entry.path().is_dir()
                        && (name.starts_with("WebStorm")
                            || name.starts_with("IntelliJIdea")
                            || name.starts_with("IdeaIC")
                            || name.starts_with("RustRover"))
                    {
                        dirs.push(entry.path());
                    }
                }
            }
            dirs.sort();
            dirs.reverse();
            dirs
        }
        OnboardingSourceEditor::Zed => {
            #[cfg(windows)]
            {
                std::env::var_os("APPDATA")
                    .map(|a| vec![PathBuf::from(a).join("Zed")])
                    .unwrap_or_default()
            }
            #[cfg(not(windows))]
            {
                vec![home.join(".config/zed")]
            }
        }
    };
    candidates.into_iter().find(|p| p.is_dir())
}

/// Detects installed external editors honestly (zero demo/fabricated entries).
pub fn detect_installed_editors(workspace_root: Option<&Path>) -> Vec<DetectedExternalEditor> {
    OnboardingSourceEditor::ALL
        .into_iter()
        .map(|editor| {
            let dir = default_editor_config_dir(editor);
            let installed = dir.is_some();
            let detected_categories = if let Some(ref d) = dir {
                let preview = preview_onboarding_editor_import(editor, Some(d), workspace_root);
                preview
                    .map(|p| {
                        p.will_import
                            .into_iter()
                            .map(|item| item.category)
                            .collect()
                    })
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            DetectedExternalEditor {
                editor,
                display_name: editor.display_name().to_string(),
                installed,
                config_dir: dir.map(|d| d.to_string_lossy().into_owned()),
                detected_categories,
            }
        })
        .collect()
}

/// Maps a VS Code / Cursor / JetBrains / Zed theme name to the closest built-in Dev Commander theme ID.
pub fn map_external_theme_to_dc_theme(raw_name: &str) -> String {
    let lower = raw_name.trim().to_ascii_lowercase();
    if lower.contains("dracula") {
        "dracula"
    } else if lower.contains("nord") {
        "nord"
    } else if lower.contains("tokyo") {
        "tokyo-night"
    } else if lower.contains("one dark") || lower.contains("onedark") {
        "one-dark"
    } else if lower.contains("catppuccin") && lower.contains("latte") {
        "catppuccin-latte"
    } else if lower.contains("catppuccin") {
        "catppuccin-mocha"
    } else if lower.contains("github") && lower.contains("light") {
        "github-light"
    } else if lower.contains("github") {
        "github-dark"
    } else if lower.contains("gruvbox") && lower.contains("light") {
        "gruvbox-light-hard"
    } else if lower.contains("gruvbox") {
        "gruvbox-material-dark"
    } else if lower.contains("solarized") && lower.contains("light") {
        "solarized-light"
    } else if lower.contains("monokai") {
        "monokai-pro"
    } else if lower.contains("high contrast") && lower.contains("light") {
        "high-contrast-light"
    } else if lower.contains("high contrast") {
        "high-contrast-dark"
    } else if lower.contains("darcula") || lower.contains("new dark") {
        "darcula"
    } else if lower.contains("intellij") || lower.contains("light") {
        "intellij-light"
    } else if lower.contains("dark") || lower.contains("night") || lower.contains("moon") {
        "islands-dark"
    } else {
        "islands-light"
    }
    .to_string()
}

/// Returns `true` when `candidate` resolves to the canonical auto-detected configuration directory
/// of `editor`.
#[must_use]
pub fn is_known_editor_config_dir(editor: OnboardingSourceEditor, candidate: &Path) -> bool {
    let Some(known) = default_editor_config_dir(editor) else {
        return false;
    };
    let Ok(canon_known) = dc_core::canonicalize(&known) else {
        return false;
    };
    let Ok(canon_cand) = dc_core::canonicalize(candidate) else {
        return false;
    };
    canon_cand == canon_known
}

/// Scans an external editor's real configuration directory and produces an honest preview
/// listing what WILL be imported vs. what WILL NOT be imported.
pub fn preview_onboarding_editor_import(
    editor: OnboardingSourceEditor,
    source_dir_override: Option<&Path>,
    workspace_root: Option<&Path>,
) -> DcResult<OnboardingImportPreview> {
    let resolved_dir = match source_dir_override {
        Some(explicit) if !explicit.as_os_str().is_empty() => {
            validate_sync_target_path(explicit, None, false)?;
            if !explicit.is_dir() {
                let mut params = BTreeMap::new();
                params.insert("path".to_string(), explicit.to_string_lossy().into_owned());
                return Err(DcError::localized(
                    DcErrorCode::NotFound,
                    "errors.onboardingSourceNotFound",
                    params,
                    format!(
                        "Selected editor configuration folder does not exist: {}",
                        explicit.display()
                    ),
                ));
            }
            Some(explicit.to_path_buf())
        }
        _ => default_editor_config_dir(editor),
    };

    let Some(dir) = resolved_dir else {
        return Ok(OnboardingImportPreview {
            editor,
            display_name: editor.display_name().to_string(),
            found: false,
            source_dir: None,
            recommended_keymap_profile: editor.default_keymap_profile().to_string(),
            mapped_settings: OnboardingMappedSettings::default(),
            will_import: Vec::new(),
            will_not_import: Vec::new(),
            keybindings_count: 0,
            snippets_count: 0,
            mcp_servers: Vec::new(),
            rules: Vec::new(),
        });
    };

    let bundle = parse_editor_bundle(editor, &dir, workspace_root);
    let mut will_import = Vec::new();

    if let Some(ref theme_id) = bundle.mapped_settings.mapped_theme_id {
        let orig = bundle
            .mapped_settings
            .theme_name
            .as_deref()
            .unwrap_or(theme_id);
        will_import.push(OnboardingPreviewItem {
            id: "theme".to_string(),
            category: "theme".to_string(),
            title_key: "onboarding.import.cat.theme".to_string(),
            detail: format!("{orig} -> {theme_id}"),
            item_count: 1,
            selected: true,
        });
    }

    let settings_fields_count = usize::from(bundle.mapped_settings.font_size.is_some())
        + usize::from(bundle.mapped_settings.tab_size.is_some())
        + usize::from(bundle.mapped_settings.insert_spaces.is_some())
        + usize::from(bundle.mapped_settings.word_wrap.is_some())
        + usize::from(bundle.mapped_settings.vim_mode.is_some());
    if settings_fields_count > 0 {
        will_import.push(OnboardingPreviewItem {
            id: "settings".to_string(),
            category: "settings".to_string(),
            title_key: "onboarding.import.cat.settings".to_string(),
            detail: format!("{settings_fields_count} editor setting(s)"),
            item_count: settings_fields_count,
            selected: true,
        });
    }

    will_import.push(OnboardingPreviewItem {
        id: "keymap".to_string(),
        category: "keymap".to_string(),
        title_key: "onboarding.import.cat.keymap".to_string(),
        detail: format!(
            "{} (+{} custom binding(s))",
            editor.default_keymap_profile(),
            bundle.keybindings.len()
        ),
        item_count: bundle.keybindings.len().max(1),
        selected: true,
    });

    if !bundle.snippets.is_empty() {
        will_import.push(OnboardingPreviewItem {
            id: "snippets".to_string(),
            category: "snippets".to_string(),
            title_key: "onboarding.import.cat.snippets".to_string(),
            detail: format!("{} snippet(s)", bundle.snippets.len()),
            item_count: bundle.snippets.len(),
            selected: true,
        });
    }

    if !bundle.mcp_servers.is_empty() {
        let names: Vec<&str> = bundle
            .mcp_servers
            .iter()
            .map(|(m, _)| m.name.as_str())
            .collect();
        will_import.push(OnboardingPreviewItem {
            id: "mcp".to_string(),
            category: "mcp".to_string(),
            title_key: "onboarding.import.cat.mcp".to_string(),
            detail: names.join(", "),
            item_count: bundle.mcp_servers.len(),
            selected: true,
        });
    }

    if !bundle.rules.is_empty() {
        let names: Vec<&str> = bundle.rules.iter().map(|(r, _)| r.title.as_str()).collect();
        will_import.push(OnboardingPreviewItem {
            id: "rules".to_string(),
            category: "rules".to_string(),
            title_key: "onboarding.import.cat.rules".to_string(),
            detail: names.join(", "),
            item_count: bundle.rules.len(),
            selected: true,
        });
    }

    Ok(OnboardingImportPreview {
        editor,
        display_name: editor.display_name().to_string(),
        found: true,
        source_dir: Some(dir.to_string_lossy().into_owned()),
        recommended_keymap_profile: editor.default_keymap_profile().to_string(),
        mapped_settings: bundle.mapped_settings,
        will_import,
        will_not_import: bundle.will_not_import,
        keybindings_count: bundle.keybindings.len(),
        snippets_count: bundle.snippets.len(),
        mcp_servers: bundle.mcp_servers.into_iter().map(|(m, _)| m).collect(),
        rules: bundle.rules.into_iter().map(|(r, _)| r).collect(),
    })
}

/// Applies the user-selected categories from an external editor into Dev Commander's `config_dir`.
pub fn apply_onboarding_editor_import(
    config_dir: &Path,
    request: &OnboardingImportApplyRequest,
) -> DcResult<OnboardingImportApplyResult> {
    let source_override = request.source_dir.as_deref().map(Path::new);
    let ws_root = request.workspace_root.as_deref().map(Path::new);
    let resolved_dir = match source_override {
        Some(p) if !p.as_os_str().is_empty() => {
            validate_sync_target_path(p, Some(config_dir), false)?;
            p.to_path_buf()
        }
        _ => default_editor_config_dir(request.editor).ok_or_else(|| {
            DcError::localized(
                DcErrorCode::NotFound,
                "errors.onboardingSourceNotFound",
                BTreeMap::new(),
                format!(
                    "{} configuration directory not found.",
                    request.editor.display_name()
                ),
            )
        })?,
    };
    if !resolved_dir.is_dir() {
        return Err(DcError::localized(
            DcErrorCode::NotFound,
            "errors.onboardingSourceNotFound",
            BTreeMap::new(),
            format!(
                "Editor configuration directory does not exist: {}",
                resolved_dir.display()
            ),
        ));
    }

    let selected: BTreeSet<&str> = request
        .selected_categories
        .iter()
        .map(String::as_str)
        .collect();
    let bundle = parse_editor_bundle(request.editor, &resolved_dir, ws_root);
    let mut applied_categories = Vec::new();
    let mut settings_applied = 0usize;
    let mut keybindings_imported = 0usize;
    let mut snippets_imported = 0usize;
    let mut mcp_servers_imported = 0usize;
    let mut rules_imported = 0usize;

    // 1. Theme (keep both `appearance.json` and `ide_settings.json` synchronized)
    if selected.contains("theme")
        && let Some(ref theme_id) = bundle.mapped_settings.mapped_theme_id
    {
        let mut appearance = load_appearance_settings(config_dir)?;
        appearance.ide_theme_id = theme_id.clone();
        appearance.editor_scheme_id = theme_id.clone();
        appearance.link_editor_to_ide_theme = true;
        save_appearance_settings(config_dir, appearance)?;

        let ide_path = config_dir.join("ide_settings.json");
        let mut doc =
            read_json_optional::<Value>(&ide_path)?.unwrap_or_else(|| serde_json::json!({}));
        if let Some(root_obj) = doc.as_object_mut() {
            let app_entry = root_obj
                .entry("appearance")
                .or_insert_with(|| Value::Object(Map::new()));
            if let Some(app_obj) = app_entry.as_object_mut() {
                app_obj.insert("ideThemeId".to_string(), Value::String(theme_id.clone()));
                app_obj.insert(
                    "editorSchemeId".to_string(),
                    Value::String(theme_id.clone()),
                );
                app_obj.insert("linkEditorToIdeTheme".to_string(), Value::Bool(true));
                app_obj.insert("syncWithOs".to_string(), Value::Bool(false));
            }
            atomic_write_json(&ide_path, &doc)?;
        }
        applied_categories.push("theme".to_string());
    }

    // 2. Settings (fontSize, tabSize, insertSpaces, wordWrap, vimMode)
    if selected.contains("settings") {
        let ide_path = config_dir.join("ide_settings.json");
        let mut doc =
            read_json_optional::<Value>(&ide_path)?.unwrap_or_else(|| serde_json::json!({}));
        if let Some(root_obj) = doc.as_object_mut() {
            let ed_gen = root_obj
                .entry("editorGeneral")
                .or_insert_with(|| Value::Object(Map::new()));
            if let Some(ed_obj) = ed_gen.as_object_mut() {
                if let Some(tab) = bundle.mapped_settings.tab_size {
                    ed_obj.insert("tabSize".to_string(), Value::from(tab));
                    settings_applied += 1;
                }
                if let Some(spaces) = bundle.mapped_settings.insert_spaces {
                    ed_obj.insert("insertSpaces".to_string(), Value::from(spaces));
                    settings_applied += 1;
                }
                if let Some(wrap) = bundle.mapped_settings.word_wrap {
                    ed_obj.insert("softWrapsEnabled".to_string(), Value::from(wrap));
                    settings_applied += 1;
                }
                if let Some(vim) = bundle.mapped_settings.vim_mode {
                    ed_obj.insert("vimModeEnabled".to_string(), Value::from(vim));
                    settings_applied += 1;
                }
            }
            if let Some(font_sz) = bundle.mapped_settings.font_size {
                let mut appearance = load_appearance_settings(config_dir)?;
                appearance.custom_ui_font_size = font_sz;
                save_appearance_settings(config_dir, appearance)?;
                settings_applied += 1;
            }
        }
        if settings_applied > 0 {
            atomic_write_json(&ide_path, &doc)?;
            applied_categories.push("settings".to_string());
        }
    }

    // 3. Keymap
    if selected.contains("keymap") {
        let mut km = load_keymap_config(config_dir)?;
        km.active_profile = match request.editor.default_keymap_profile() {
            "vscode" => KeymapProfileId::VsCode,
            "webstorm-win-linux" => KeymapProfileId::WebstormWinLinux,
            _ => KeymapProfileId::WebstormMacos,
        };
        for (action_id, shortcut) in &bundle.keybindings {
            km.overrides.insert(action_id.clone(), shortcut.clone());
            keybindings_imported += 1;
        }
        save_keymap_config(config_dir, km)?;
        applied_categories.push("keymap".to_string());
    }

    // 4. Snippets
    if selected.contains("snippets") && !bundle.snippets.is_empty() {
        let path = config_dir.join("live-templates.json");
        let mut existing = read_json_optional::<Vec<Value>>(&path)?.unwrap_or_default();
        for sn in &bundle.snippets {
            let trigger = sn.get("trigger").and_then(Value::as_str).unwrap_or("");
            if !trigger.is_empty()
                && !existing
                    .iter()
                    .any(|e| e.get("trigger").and_then(Value::as_str) == Some(trigger))
            {
                existing.push(sn.clone());
                snippets_imported += 1;
            }
        }
        atomic_write_json(&path, &existing)?;
        applied_categories.push("snippets".to_string());
    }

    // 5. MCP servers (sanitized, zero secrets)
    if selected.contains("mcp") && !bundle.mcp_servers.is_empty() {
        let path = config_dir.join("mcp_servers.json");
        let mut existing = read_json_optional::<Vec<Value>>(&path)?.unwrap_or_default();
        for (_, server_val) in &bundle.mcp_servers {
            let id = server_val.get("id").and_then(Value::as_str).unwrap_or("");
            if !id.is_empty()
                && !existing
                    .iter()
                    .any(|e| e.get("id").and_then(Value::as_str) == Some(id))
            {
                existing.push(server_val.clone());
                mcp_servers_imported += 1;
            }
        }
        atomic_write_json(&path, &existing)?;
        applied_categories.push("mcp".to_string());
    }

    // 6. User rules (`.cursorrules`, `AGENTS.md`, etc.)
    if selected.contains("rules") && !bundle.rules.is_empty() {
        let path = config_dir.join("user_rules.json");
        let mut existing = read_json_optional::<Vec<Value>>(&path)?.unwrap_or_default();
        for (rule, content) in &bundle.rules {
            if !existing
                .iter()
                .any(|e| e.get("id").and_then(Value::as_str) == Some(rule.id.as_str()))
            {
                existing.push(serde_json::json!({
                    "id": rule.id,
                    "title": rule.title,
                    "content": content,
                    "globs": rule.globs,
                    "enabled": true
                }));
                rules_imported += 1;
            }
        }
        atomic_write_json(&path, &existing)?;
        applied_categories.push("rules".to_string());
    }

    Ok(OnboardingImportApplyResult {
        editor: request.editor,
        applied_categories,
        settings_applied,
        keybindings_imported,
        snippets_imported,
        mcp_servers_imported,
        rules_imported,
        secrets_stripped: bundle.secrets_stripped,
        skipped_items_count: bundle.will_not_import.len(),
    })
}
