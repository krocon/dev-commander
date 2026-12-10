use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::{atomic_write_json, read_json_optional};
use crate::keymap::{KeymapConfig, KeymapProfileId, load_keymap_config, save_keymap_config};
use crate::layout::{
    BottomDockState, SideDockState, WorkspaceLayout, load_workspace_layout, save_workspace_layout,
};
use crate::settings::{AppearanceSettings, load_appearance_settings, save_appearance_settings};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const PROFILES_FILE_NAME: &str = "profiles.json";
pub const SETTINGS_ARCHIVE_VERSION: u32 = 1;

/// Named workbench layout preset (e.g. `Default`, `Coding Focus`, `Debugging`, `Git Review`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct NamedLayoutPreset {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub builtin: bool,
    pub layout: WorkspaceLayout,
}

/// Switchable IDE profile bundling appearance, keymap, layout preset, and editor defaults.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct IdeProfile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub builtin: bool,
    pub ide_theme_id: String,
    pub editor_scheme_id: String,
    pub icon_theme_id: String,
    pub keymap_profile: KeymapProfileId,
    pub layout_preset_id: String,
    #[serde(default)]
    pub active_tool_windows: Vec<String>,
    #[serde(default)]
    pub format_on_save: bool,
    #[serde(default)]
    pub editor_options: BTreeMap<String, serde_json::Value>,
}

/// Persisted state of all IDE profiles, named layouts, active selections, and project bindings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", default)]
pub struct ProfileStoreState {
    pub active_profile_id: String,
    pub active_layout_id: String,
    pub profiles: Vec<IdeProfile>,
    pub layouts: Vec<NamedLayoutPreset>,
    pub project_profiles: BTreeMap<String, String>,
}

impl ProfileStoreState {
    /// Constructs a platform-independent default profile store using an explicit keymap profile.
    pub fn with_keymap_profile(default_keymap: KeymapProfileId) -> Self {
        Self {
            active_profile_id: "default".to_string(),
            active_layout_id: "default".to_string(),
            profiles: builtin_ide_profiles_for(default_keymap),
            layouts: builtin_layout_presets(),
            project_profiles: BTreeMap::new(),
        }
    }
}

impl Default for ProfileStoreState {
    fn default() -> Self {
        Self::with_keymap_profile(KeymapConfig::default().active_profile)
    }
}

/// Versioned full settings export/import archive (`dev-commander-settings.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsArchive {
    pub version: u32,
    pub exported_at_ms: u64,
    pub appearance: AppearanceSettings,
    pub keymap: KeymapConfig,
    pub layout: WorkspaceLayout,
    pub profiles: ProfileStoreState,
}

/// Summary of differences between the current local settings and a candidate settings archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsImportPreview {
    pub archive_version: u32,
    pub changed_sections: Vec<String>,
    pub profile_count: usize,
    pub layout_count: usize,
    pub keymap_override_count: usize,
}

/// Returns the built-in IDE profiles (`Default`, `Fullstack TypeScript`, `Rust Systems`, `Minimal`).
pub fn builtin_ide_profiles() -> Vec<IdeProfile> {
    builtin_ide_profiles_for(KeymapConfig::default().active_profile)
}

/// Platform-independent variant of [`builtin_ide_profiles`] using an explicit default keymap.
pub fn builtin_ide_profiles_for(default_keymap: KeymapProfileId) -> Vec<IdeProfile> {
    vec![
        IdeProfile {
            id: "default".to_string(),
            name: "Default".to_string(),
            description: "Balanced Dev Commander workspace with Islands Light theme".to_string(),
            builtin: true,
            ide_theme_id: "islands-light".to_string(),
            editor_scheme_id: "islands-light".to_string(),
            icon_theme_id: "islands".to_string(),
            keymap_profile: default_keymap,
            layout_preset_id: "default".to_string(),
            active_tool_windows: vec!["project".to_string(), "git".to_string()],
            format_on_save: true,
            editor_options: BTreeMap::new(),
        },
        IdeProfile {
            id: "fullstack-ts".to_string(),
            name: "Fullstack TypeScript".to_string(),
            description: "Angular/Node web stack with npm Scripts, Terminal, and HTTP Client"
                .to_string(),
            builtin: true,
            ide_theme_id: "islands-dark".to_string(),
            editor_scheme_id: "tokyo-night".to_string(),
            icon_theme_id: "material".to_string(),
            keymap_profile: KeymapProfileId::VsCode,
            layout_preset_id: "default".to_string(),
            active_tool_windows: vec![
                "project".to_string(),
                "npm".to_string(),
                "terminal".to_string(),
                "git".to_string(),
            ],
            format_on_save: true,
            editor_options: BTreeMap::new(),
        },
        IdeProfile {
            id: "rust-systems".to_string(),
            name: "Rust Systems".to_string(),
            description: "Cargo, Clippy, Problems, and Structure focused dark layout".to_string(),
            builtin: true,
            ide_theme_id: "darcula".to_string(),
            editor_scheme_id: "darcula".to_string(),
            icon_theme_id: "codicons".to_string(),
            keymap_profile: default_keymap,
            layout_preset_id: "debugging".to_string(),
            active_tool_windows: vec![
                "project".to_string(),
                "structure".to_string(),
                "problems".to_string(),
                "terminal".to_string(),
            ],
            format_on_save: true,
            editor_options: BTreeMap::new(),
        },
        IdeProfile {
            id: "minimal".to_string(),
            name: "Minimal".to_string(),
            description: "Distraction-reduced editor focus with closed side docks".to_string(),
            builtin: true,
            ide_theme_id: "quiet-light".to_string(),
            editor_scheme_id: "quiet-light".to_string(),
            icon_theme_id: "monochrome-hc".to_string(),
            keymap_profile: default_keymap,
            layout_preset_id: "coding-focus".to_string(),
            active_tool_windows: Vec::new(),
            format_on_save: false,
            editor_options: BTreeMap::new(),
        },
    ]
}

/// Returns the built-in named workbench layout presets.
pub fn builtin_layout_presets() -> Vec<NamedLayoutPreset> {
    let default_layout = WorkspaceLayout::default();

    let coding_focus = WorkspaceLayout {
        left_dock: SideDockState {
            open: false,
            ..default_layout.left_dock.clone()
        },
        right_dock: SideDockState {
            open: false,
            ..default_layout.right_dock.clone()
        },
        bottom_dock: BottomDockState {
            open: false,
            ..default_layout.bottom_dock.clone()
        },
        ..default_layout.clone()
    };

    let debugging = WorkspaceLayout {
        left_dock: SideDockState {
            open: true,
            size_px: 260,
            primary_tool_id: "project".to_string(),
            secondary_tool_id: Some("structure".to_string()),
            split_ratio: 0.55,
        },
        right_dock: SideDockState {
            open: false,
            ..default_layout.right_dock.clone()
        },
        bottom_dock: BottomDockState {
            open: true,
            height_px: 300,
            active_tool_id: "debug".to_string(),
        },
        ..default_layout.clone()
    };

    let git_review = WorkspaceLayout {
        left_dock: SideDockState {
            open: true,
            size_px: 250,
            primary_tool_id: "project".to_string(),
            secondary_tool_id: None,
            split_ratio: 0.6,
        },
        right_dock: SideDockState {
            open: true,
            size_px: 320,
            primary_tool_id: "notifications".to_string(),
            secondary_tool_id: None,
            split_ratio: 0.55,
        },
        bottom_dock: BottomDockState {
            open: true,
            height_px: 320,
            active_tool_id: "git".to_string(),
        },
        ..default_layout.clone()
    };

    let database_api = WorkspaceLayout {
        left_dock: SideDockState {
            open: true,
            size_px: 280,
            primary_tool_id: "database".to_string(),
            secondary_tool_id: Some("project".to_string()),
            split_ratio: 0.55,
        },
        right_dock: SideDockState {
            open: true,
            size_px: 340,
            primary_tool_id: "http".to_string(),
            secondary_tool_id: None,
            split_ratio: 0.55,
        },
        bottom_dock: BottomDockState {
            open: true,
            height_px: 260,
            active_tool_id: "services".to_string(),
        },
        ..default_layout.clone()
    };

    vec![
        NamedLayoutPreset {
            id: "default".to_string(),
            name: "Default".to_string(),
            description: "Project Explorer on left and Git tool window on bottom".to_string(),
            builtin: true,
            layout: default_layout,
        },
        NamedLayoutPreset {
            id: "coding-focus".to_string(),
            name: "Coding Focus".to_string(),
            description: "Maximizes editor space by collapsing side and bottom docks".to_string(),
            builtin: true,
            layout: coding_focus,
        },
        NamedLayoutPreset {
            id: "debugging".to_string(),
            name: "Debugging".to_string(),
            description: "Project + Structure sidebar with tall Debug panel".to_string(),
            builtin: true,
            layout: debugging,
        },
        NamedLayoutPreset {
            id: "git-review".to_string(),
            name: "Git Review".to_string(),
            description: "Tall Git Browser with Notifications on the right".to_string(),
            builtin: true,
            layout: git_review,
        },
        NamedLayoutPreset {
            id: "database-api".to_string(),
            name: "Database & API".to_string(),
            description: "Database Studio, HTTP Client, and Services panel".to_string(),
            builtin: true,
            layout: database_api,
        },
    ]
}

/// Loads `ProfileStoreState` from `config_dir/profiles.json`, ensuring built-ins and valid active IDs.
pub fn load_profile_store(config_dir: &Path) -> DcResult<ProfileStoreState> {
    let path = config_dir.join(PROFILES_FILE_NAME);
    let loaded = read_json_optional::<ProfileStoreState>(&path)?.unwrap_or_default();
    Ok(sanitize_profile_store(loaded))
}

/// Atomically persists `ProfileStoreState` to `config_dir/profiles.json`.
pub fn save_profile_store(
    config_dir: &Path,
    state: ProfileStoreState,
) -> DcResult<ProfileStoreState> {
    let clean = sanitize_profile_store(state);
    let path = config_dir.join(PROFILES_FILE_NAME);
    atomic_write_json(&path, &clean)?;
    Ok(clean)
}

/// Switches the active IDE profile and applies its appearance, keymap profile, and layout preset.
pub fn switch_ide_profile(config_dir: &Path, profile_id: &str) -> DcResult<ProfileStoreState> {
    let mut state = load_profile_store(config_dir)?;
    let profile = state
        .profiles
        .iter()
        .find(|p| p.id == profile_id)
        .cloned()
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("IDE profile not found: {profile_id}"),
            )
        })?;

    state.active_profile_id = profile.id.clone();
    if state
        .layouts
        .iter()
        .any(|l| l.id == profile.layout_preset_id)
    {
        state.active_layout_id = profile.layout_preset_id.clone();
    }

    // Apply profile settings to appearance, keymap, and layout stores.
    let mut appearance = load_appearance_settings(config_dir)?;
    appearance.ide_theme_id = profile.ide_theme_id.clone();
    appearance.editor_scheme_id = profile.editor_scheme_id.clone();
    appearance.link_editor_to_ide_theme = profile.ide_theme_id == profile.editor_scheme_id;
    appearance.icon_theme_id = profile.icon_theme_id.clone();
    save_appearance_settings(config_dir, appearance)?;

    let mut keymap = load_keymap_config(config_dir)?;
    keymap.active_profile = profile.keymap_profile;
    save_keymap_config(config_dir, keymap)?;

    if let Some(preset) = state
        .layouts
        .iter()
        .find(|l| l.id == state.active_layout_id)
    {
        save_workspace_layout(config_dir, preset.layout.clone())?;
    }

    save_profile_store(config_dir, state)
}

/// Switches the active named layout preset and applies it to `workspace_layout.json`.
pub fn switch_layout_preset(config_dir: &Path, layout_id: &str) -> DcResult<ProfileStoreState> {
    let mut state = load_profile_store(config_dir)?;
    let preset = state
        .layouts
        .iter()
        .find(|l| l.id == layout_id)
        .cloned()
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Layout preset not found: {layout_id}"),
            )
        })?;

    state.active_layout_id = preset.id;
    save_workspace_layout(config_dir, preset.layout)?;
    save_profile_store(config_dir, state)
}

/// Creates or updates an IDE profile in `ProfileStoreState`.
pub fn upsert_ide_profile(config_dir: &Path, profile: IdeProfile) -> DcResult<ProfileStoreState> {
    if profile.id.trim().is_empty() || profile.name.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Profile id and name must not be empty",
        ));
    }
    let mut state = load_profile_store(config_dir)?;
    if let Some(existing) = state.profiles.iter_mut().find(|p| p.id == profile.id) {
        *existing = profile;
    } else {
        state.profiles.push(profile);
    }
    save_profile_store(config_dir, state)
}

/// Deletes a custom (non-builtin) IDE profile.
pub fn delete_ide_profile(config_dir: &Path, profile_id: &str) -> DcResult<ProfileStoreState> {
    let mut state = load_profile_store(config_dir)?;
    let target = state
        .profiles
        .iter()
        .find(|p| p.id == profile_id)
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("IDE profile not found: {profile_id}"),
            )
        })?;
    if target.builtin {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Cannot delete built-in IDE profile: {profile_id}"),
        ));
    }

    state.profiles.retain(|p| p.id != profile_id);
    state.project_profiles.retain(|_, v| v != profile_id);
    if state.active_profile_id == profile_id {
        state.active_profile_id = "default".to_string();
    }
    save_profile_store(config_dir, state)
}

/// Saves or updates a named layout preset.
pub fn save_named_layout_preset(
    config_dir: &Path,
    mut preset: NamedLayoutPreset,
) -> DcResult<ProfileStoreState> {
    if preset.id.trim().is_empty() || preset.name.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Layout preset id and name must not be empty",
        ));
    }
    preset.layout = preset.layout.sanitized();
    let mut state = load_profile_store(config_dir)?;
    if let Some(existing) = state.layouts.iter_mut().find(|l| l.id == preset.id) {
        *existing = preset;
    } else {
        state.layouts.push(preset);
    }
    save_profile_store(config_dir, state)
}

/// Deletes a custom (non-builtin) layout preset.
pub fn delete_layout_preset(config_dir: &Path, layout_id: &str) -> DcResult<ProfileStoreState> {
    let mut state = load_profile_store(config_dir)?;
    let target = state
        .layouts
        .iter()
        .find(|l| l.id == layout_id)
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Layout preset not found: {layout_id}"),
            )
        })?;
    if target.builtin {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Cannot delete built-in layout preset: {layout_id}"),
        ));
    }

    state.layouts.retain(|l| l.id != layout_id);
    if state.active_layout_id == layout_id {
        state.active_layout_id = "default".to_string();
    }
    save_profile_store(config_dir, state)
}

/// Binds a project identifier or workspace path to a specific IDE profile.
pub fn assign_project_profile(
    config_dir: &Path,
    project_key: &str,
    profile_id: &str,
) -> DcResult<ProfileStoreState> {
    let key = project_key.trim();
    if key.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Project key must not be empty",
        ));
    }
    let mut state = load_profile_store(config_dir)?;
    if !state.profiles.iter().any(|p| p.id == profile_id) {
        return Err(DcError::new(
            DcErrorCode::NotFound,
            format!("IDE profile not found: {profile_id}"),
        ));
    }
    state
        .project_profiles
        .insert(key.to_string(), profile_id.to_string());
    save_profile_store(config_dir, state)
}

/// Builds a versioned `SettingsArchive` snapshot of appearance, keymap, layout, and profiles.
pub fn export_settings_archive(config_dir: &Path) -> DcResult<SettingsArchive> {
    Ok(SettingsArchive {
        version: SETTINGS_ARCHIVE_VERSION,
        exported_at_ms: current_epoch_ms(),
        appearance: load_appearance_settings(config_dir)?,
        keymap: load_keymap_config(config_dir)?,
        layout: load_workspace_layout(config_dir)?,
        profiles: load_profile_store(config_dir)?,
    })
}

/// Serializes the full settings archive as pretty JSON (`dev-commander-settings.json`).
pub fn export_settings_archive_json(config_dir: &Path) -> DcResult<String> {
    let archive = export_settings_archive(config_dir)?;
    serde_json::to_string_pretty(&archive).map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("Failed to serialize settings archive: {err}"),
        )
    })
}

/// Parses a settings archive JSON string and previews which sections differ from local settings.
pub fn preview_import_settings_archive(
    config_dir: &Path,
    archive_json: &str,
) -> DcResult<SettingsImportPreview> {
    let incoming = parse_settings_archive(archive_json)?;
    let current = export_settings_archive(config_dir)?;

    let mut changed_sections = Vec::new();
    if incoming.appearance.clone().sanitized() != current.appearance {
        changed_sections.push("appearance".to_string());
    }
    if incoming.keymap != current.keymap {
        changed_sections.push("keymap".to_string());
    }
    if incoming.layout.clone().sanitized() != current.layout {
        changed_sections.push("layout".to_string());
    }
    if sanitize_profile_store(incoming.profiles.clone()) != current.profiles {
        changed_sections.push("profiles".to_string());
    }

    Ok(SettingsImportPreview {
        archive_version: incoming.version,
        changed_sections,
        profile_count: incoming.profiles.profiles.len(),
        layout_count: incoming.profiles.layouts.len(),
        keymap_override_count: incoming.keymap.overrides.len(),
    })
}

/// Imports and atomically persists a settings archive JSON into `config_dir`.
pub fn import_settings_archive_json(
    config_dir: &Path,
    archive_json: &str,
) -> DcResult<SettingsArchive> {
    let incoming = parse_settings_archive(archive_json)?;
    let appearance = save_appearance_settings(config_dir, incoming.appearance)?;
    let keymap = save_keymap_config(config_dir, incoming.keymap)?;
    let layout = save_workspace_layout(config_dir, incoming.layout)?;
    let profiles = save_profile_store(config_dir, incoming.profiles)?;

    Ok(SettingsArchive {
        version: SETTINGS_ARCHIVE_VERSION,
        exported_at_ms: incoming.exported_at_ms,
        appearance,
        keymap,
        layout,
        profiles,
    })
}

/// Resets appearance, keymap, layout, and profiles back to clean Dev Commander defaults.
pub fn restore_default_settings(config_dir: &Path) -> DcResult<SettingsArchive> {
    let appearance = save_appearance_settings(config_dir, AppearanceSettings::default())?;
    let keymap = save_keymap_config(config_dir, KeymapConfig::default())?;
    let layout = save_workspace_layout(config_dir, WorkspaceLayout::default())?;
    let profiles = save_profile_store(config_dir, ProfileStoreState::default())?;

    Ok(SettingsArchive {
        version: SETTINGS_ARCHIVE_VERSION,
        exported_at_ms: current_epoch_ms(),
        appearance,
        keymap,
        layout,
        profiles,
    })
}

fn parse_settings_archive(archive_json: &str) -> DcResult<SettingsArchive> {
    let archive: SettingsArchive = serde_json::from_str(archive_json).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid settings archive JSON: {err}"),
        )
    })?;
    if archive.version == 0 || archive.version > SETTINGS_ARCHIVE_VERSION {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Unsupported settings archive version: {}", archive.version),
        ));
    }
    Ok(archive)
}

fn sanitize_profile_store(mut state: ProfileStoreState) -> ProfileStoreState {
    if state.profiles.is_empty() {
        state.profiles = builtin_ide_profiles();
    } else {
        for builtin in builtin_ide_profiles() {
            if !state.profiles.iter().any(|p| p.id == builtin.id) {
                state.profiles.push(builtin);
            }
        }
    }

    if state.layouts.is_empty() {
        state.layouts = builtin_layout_presets();
    } else {
        for builtin in builtin_layout_presets() {
            if !state.layouts.iter().any(|l| l.id == builtin.id) {
                state.layouts.push(builtin);
            }
        }
    }
    for preset in &mut state.layouts {
        preset.layout = preset.layout.clone().sanitized();
    }

    if !state
        .profiles
        .iter()
        .any(|p| p.id == state.active_profile_id)
    {
        state.active_profile_id = "default".to_string();
    }
    if !state.layouts.iter().any(|l| l.id == state.active_layout_id) {
        state.active_layout_id = "default".to_string();
    }

    state
}

fn current_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn loads_defaults_switches_profiles_and_persists_custom_presets() {
        let cfg = TempDir::new().expect("config temp dir");
        let initial = load_profile_store(cfg.path()).expect("load defaults");
        assert_eq!(initial.active_profile_id, "default");
        assert_eq!(initial.active_layout_id, "default");
        assert!(initial.profiles.len() >= 4);
        assert!(initial.layouts.len() >= 5);

        let switched = switch_ide_profile(cfg.path(), "fullstack-ts").expect("switch profile");
        assert_eq!(switched.active_profile_id, "fullstack-ts");

        let appearance = load_appearance_settings(cfg.path()).expect("load appearance");
        assert_eq!(appearance.ide_theme_id, "islands-dark");
        assert_eq!(appearance.editor_scheme_id, "tokyo-night");
        assert_eq!(appearance.icon_theme_id, "material");

        let keymap = load_keymap_config(cfg.path()).expect("load keymap");
        assert_eq!(keymap.active_profile, KeymapProfileId::VsCode);

        let custom_layout = NamedLayoutPreset {
            id: "dual-monitor".to_string(),
            name: "Dual Monitor".to_string(),
            description: "Wide side dock".to_string(),
            builtin: false,
            layout: WorkspaceLayout::default(),
        };
        let with_layout =
            save_named_layout_preset(cfg.path(), custom_layout).expect("save custom layout");
        assert!(with_layout.layouts.iter().any(|l| l.id == "dual-monitor"));

        let switched_layout =
            switch_layout_preset(cfg.path(), "dual-monitor").expect("switch layout");
        assert_eq!(switched_layout.active_layout_id, "dual-monitor");

        let assigned = assign_project_profile(cfg.path(), "/repo/app", "rust-systems")
            .expect("assign project profile");
        assert_eq!(
            assigned
                .project_profiles
                .get("/repo/app")
                .map(String::as_str),
            Some("rust-systems")
        );
    }

    #[test]
    fn exports_previews_imports_and_restores_settings_archive_roundtrip() {
        let src_cfg = TempDir::new().expect("source config dir");
        let dst_cfg = TempDir::new().expect("dest config dir");

        switch_ide_profile(src_cfg.path(), "rust-systems").expect("switch rust-systems");
        let json = export_settings_archive_json(src_cfg.path()).expect("export archive");

        let preview =
            preview_import_settings_archive(dst_cfg.path(), &json).expect("preview import");
        assert_eq!(preview.archive_version, SETTINGS_ARCHIVE_VERSION);
        assert!(preview.changed_sections.contains(&"appearance".to_string()));
        assert!(preview.changed_sections.contains(&"profiles".to_string()));

        let imported = import_settings_archive_json(dst_cfg.path(), &json).expect("import archive");
        assert_eq!(imported.profiles.active_profile_id, "rust-systems");
        assert_eq!(imported.appearance.ide_theme_id, "darcula");

        // Previewing identical archive now shows zero changed sections.
        let clean_preview =
            preview_import_settings_archive(dst_cfg.path(), &json).expect("clean preview");
        assert!(clean_preview.changed_sections.is_empty());

        let restored = restore_default_settings(dst_cfg.path()).expect("restore defaults");
        assert_eq!(restored.profiles.active_profile_id, "default");
        assert_eq!(restored.appearance, AppearanceSettings::default());
    }
}
