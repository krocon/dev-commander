use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::{atomic_write_json, read_json_optional};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

pub const EDITOR_TABS_SETTINGS_FILE_NAME: &str = "editor-tabs.json";
pub const FILE_TYPE_OVERRIDES_FILE_NAME: &str = "file-type-overrides.json";

const MIN_TAB_LIMIT: u16 = 1;
const MAX_TAB_LIMIT: u16 = 200;

/// Placement of the editor tab bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TabPosition {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
    None,
}

/// Placement of the close (`x`) button on each editor tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TabCloseButtonPosition {
    Left,
    #[default]
    Right,
    None,
}

/// Policy for closing tabs automatically when `tab_limit` is reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TabClosingPolicy {
    #[default]
    CloseUnused,
    CloseNonModifiedFirst,
}

/// Policy for selecting the next active tab after closing the current tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TabActivationPolicy {
    #[default]
    MostRecentlyUsed,
    RightNeighbor,
    LeftNeighbor,
}

/// Persistent settings for `Editor > General > Editor Tabs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EditorTabsSettings {
    pub tab_position: TabPosition,
    pub show_tabs_in_one_row: bool,
    pub show_pinned_tabs_in_separate_row: bool,
    pub hide_file_extension: bool,
    pub show_directory_for_non_unique_filenames: bool,
    pub mark_modified_with_asterisk: bool,
    pub show_vcs_status_colors: bool,
    pub color_coded_tabs: bool,
    pub close_button_position: TabCloseButtonPosition,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tab_limit: Option<u16>,
    pub closing_policy: TabClosingPolicy,
    pub activation_policy: TabActivationPolicy,
    pub enable_preview_tab: bool,
    pub open_declaration_in_same_tab: bool,
}

impl Default for EditorTabsSettings {
    fn default() -> Self {
        Self {
            tab_position: TabPosition::Top,
            show_tabs_in_one_row: true,
            show_pinned_tabs_in_separate_row: false,
            hide_file_extension: false,
            show_directory_for_non_unique_filenames: true,
            mark_modified_with_asterisk: true,
            show_vcs_status_colors: true,
            color_coded_tabs: true,
            close_button_position: TabCloseButtonPosition::Right,
            tab_limit: Some(20),
            closing_policy: TabClosingPolicy::CloseUnused,
            activation_policy: TabActivationPolicy::MostRecentlyUsed,
            enable_preview_tab: true,
            open_declaration_in_same_tab: false,
        }
    }
}

impl EditorTabsSettings {
    /// Clamps numeric fields into safe UI bounds.
    pub fn sanitized(mut self) -> Self {
        self.tab_limit = self
            .tab_limit
            .map(|limit| limit.clamp(MIN_TAB_LIMIT, MAX_TAB_LIMIT));
        self
    }
}

/// Loads `EditorTabsSettings` from `config_dir/editor-tabs.json`, defaulting if absent.
pub fn load_editor_tabs_settings(config_dir: &Path) -> DcResult<EditorTabsSettings> {
    let path = config_dir.join(EDITOR_TABS_SETTINGS_FILE_NAME);
    match read_json_optional::<EditorTabsSettings>(&path)? {
        Some(settings) => Ok(settings.sanitized()),
        None => Ok(EditorTabsSettings::default()),
    }
}

/// Persists `EditorTabsSettings` atomically to `config_dir/editor-tabs.json`.
pub fn save_editor_tabs_settings(
    config_dir: &Path,
    settings: EditorTabsSettings,
) -> DcResult<EditorTabsSettings> {
    let clean = settings.sanitized();
    let path = config_dir.join(EDITOR_TABS_SETTINGS_FILE_NAME);
    atomic_write_json(&path, &clean)?;
    Ok(clean)
}

/// Per-file language / file-type overrides persisted in the configuration directory.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", default)]
pub struct FileTypeOverrides {
    pub overrides: BTreeMap<String, String>,
}

/// Loads persisted `FileTypeOverrides` from `config_dir/file-type-overrides.json`.
pub fn load_file_type_overrides(config_dir: &Path) -> DcResult<FileTypeOverrides> {
    let path = config_dir.join(FILE_TYPE_OVERRIDES_FILE_NAME);
    Ok(read_json_optional::<FileTypeOverrides>(&path)?.unwrap_or_default())
}

/// Sets a persistent language/file-type override for `file_path` and saves atomically.
pub fn set_file_type_override(
    config_dir: &Path,
    file_path: &Path,
    language_id: &str,
) -> DcResult<FileTypeOverrides> {
    let key = normalize_file_key(file_path)?;
    let lang = language_id.trim().to_ascii_lowercase();
    if lang.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "File type language ID must not be empty",
        ));
    }

    let mut state = load_file_type_overrides(config_dir)?;
    state.overrides.insert(key, lang);
    let path = config_dir.join(FILE_TYPE_OVERRIDES_FILE_NAME);
    atomic_write_json(&path, &state)?;
    Ok(state)
}

/// Removes any active file-type override for `file_path` and saves atomically.
pub fn revert_file_type_override(
    config_dir: &Path,
    file_path: &Path,
) -> DcResult<FileTypeOverrides> {
    let key = normalize_file_key(file_path)?;
    let mut state = load_file_type_overrides(config_dir)?;
    state.overrides.remove(&key);
    let path = config_dir.join(FILE_TYPE_OVERRIDES_FILE_NAME);
    atomic_write_json(&path, &state)?;
    Ok(state)
}

/// Supported formats in the interactive `Copy Path/Reference...` popup (`Cmd+Shift+C`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum CopyReferenceFormat {
    AbsolutePath,
    FileName,
    FromContentRoot,
    FromRepoRoot,
    WithLineColumn,
    RemotePermalink,
}

/// Single selectable option in the `Copy Path/Reference...` popup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CopyReferenceOption {
    pub format: CopyReferenceFormat,
    pub shortcut_key: u8,
    pub label: String,
    pub value: String,
    pub available: bool,
}

/// Generates all 6 `Copy Path/Reference...` options for a file location and optional Git context.
pub fn build_copy_path_references(
    target_path: &Path,
    content_root: Option<&Path>,
    repo_root: Option<&Path>,
    line: Option<u32>,
    column: Option<u32>,
    remote_url: Option<&str>,
    git_ref: Option<&str>,
) -> DcResult<Vec<CopyReferenceOption>> {
    if target_path.as_os_str().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Target path must not be empty",
        ));
    }

    let abs_path = if target_path.is_absolute() {
        normalize_slash_path(target_path)
    } else if let Some(root) = content_root {
        normalize_slash_path(&root.join(target_path))
    } else {
        normalize_slash_path(target_path)
    };

    let file_name = target_path
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::to_string)
        .unwrap_or_else(|| abs_path.clone());

    let content_rel = content_root.and_then(|root| compute_relative_posix(root, target_path));
    let repo_rel = repo_root.and_then(|root| compute_relative_posix(root, target_path));

    let location_base = content_rel
        .as_deref()
        .or(repo_rel.as_deref())
        .unwrap_or(file_name.as_str());
    let (with_line_col, has_line_col) = match (line.filter(|&l| l > 0), column.filter(|&c| c > 0)) {
        (Some(l), Some(c)) => (format!("{location_base}:{l}:{c}"), true),
        (Some(l), None) => (format!("{location_base}:{l}"), true),
        _ => (location_base.to_string(), false),
    };

    let permalink = build_remote_permalink(
        remote_url,
        git_ref,
        repo_rel.as_deref().or(content_rel.as_deref()),
        line.filter(|&l| l > 0),
    );

    Ok(vec![
        CopyReferenceOption {
            format: CopyReferenceFormat::AbsolutePath,
            shortcut_key: 1,
            label: "Absolute Path".to_string(),
            value: abs_path,
            available: true,
        },
        CopyReferenceOption {
            format: CopyReferenceFormat::FileName,
            shortcut_key: 2,
            label: "File Name".to_string(),
            value: file_name.clone(),
            available: true,
        },
        CopyReferenceOption {
            format: CopyReferenceFormat::FromContentRoot,
            shortcut_key: 3,
            label: "Path From Content Root".to_string(),
            value: content_rel.clone().unwrap_or_else(|| file_name.clone()),
            available: content_rel.is_some(),
        },
        CopyReferenceOption {
            format: CopyReferenceFormat::FromRepoRoot,
            shortcut_key: 4,
            label: "Path From Repository Root".to_string(),
            value: repo_rel.clone().unwrap_or_else(|| file_name.clone()),
            available: repo_rel.is_some(),
        },
        CopyReferenceOption {
            format: CopyReferenceFormat::WithLineColumn,
            shortcut_key: 5,
            label: "Path With Line:Column".to_string(),
            value: with_line_col,
            available: has_line_col,
        },
        CopyReferenceOption {
            format: CopyReferenceFormat::RemotePermalink,
            shortcut_key: 6,
            label: "Remote Repository URL / Permalink".to_string(),
            value: permalink.clone().unwrap_or_default(),
            available: permalink.is_some(),
        },
    ])
}

fn normalize_file_key(file_path: &Path) -> DcResult<String> {
    let raw = file_path.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "File path must not be empty",
        ));
    }
    Ok(trimmed.replace('\\', "/"))
}

fn normalize_slash_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn compute_relative_posix(root: &Path, target: &Path) -> Option<String> {
    if let Ok(rel) = target.strip_prefix(root) {
        let s = normalize_slash_path(rel);
        return (!s.is_empty()).then_some(s);
    }

    let root_canon = std::fs::canonicalize(root).ok();
    let target_canon = std::fs::canonicalize(target).ok();
    if let (Some(r), Some(t)) = (root_canon, target_canon)
        && let Ok(rel) = t.strip_prefix(&r)
    {
        let s = normalize_slash_path(rel);
        return (!s.is_empty()).then_some(s);
    }

    if !target.is_absolute() {
        let s = normalize_slash_path(target)
            .trim_start_matches("./")
            .to_string();
        return (!s.is_empty() && !s.starts_with("..")).then_some(s);
    }

    None
}

fn build_remote_permalink(
    remote_url: Option<&str>,
    git_ref: Option<&str>,
    repo_rel_path: Option<&str>,
    line: Option<u32>,
) -> Option<String> {
    let raw_remote = remote_url?.trim();
    let reference = git_ref?.trim();
    let rel_path = repo_rel_path?.trim().trim_start_matches('/');
    if raw_remote.is_empty() || reference.is_empty() || rel_path.is_empty() {
        return None;
    }

    let base_https = normalize_git_remote_to_https(raw_remote)?;
    let is_gitlab = base_https.to_ascii_lowercase().contains("gitlab");
    let encoded_path = rel_path.replace(' ', "%20");
    let blob_segment = if is_gitlab { "-/blob" } else { "blob" };

    let mut url = format!("{base_https}/{blob_segment}/{reference}/{encoded_path}");
    if let Some(line_no) = line {
        url.push_str(&format!("#L{line_no}"));
    }
    Some(url)
}

fn normalize_git_remote_to_https(remote: &str) -> Option<String> {
    let trimmed = remote.trim().trim_end_matches('/');
    let without_git = trimmed.strip_suffix(".git").unwrap_or(trimmed);

    // SCP-like SSH form: `git@github.com:owner/repo`
    if !without_git.contains("://")
        && let Some((left, path)) = without_git.split_once(':')
    {
        let host = left.rsplit('@').next().unwrap_or(left).trim();
        let clean_path = path.trim_start_matches('/');
        if host.is_empty() || clean_path.is_empty() {
            return None;
        }
        return Some(format!("https://{host}/{clean_path}"));
    }

    let (scheme, rest) = without_git.split_once("://")?;
    let clean_scheme = match scheme.to_ascii_lowercase().as_str() {
        "http" => "http",
        "https" | "ssh" | "git" => "https",
        _ => return None,
    };

    // Strip any embedded credentials (`user:token@host/...`) so secrets never leak in permalinks.
    let (authority, path) = rest.split_once('/')?;
    let host_part = authority.rsplit('@').next().unwrap_or(authority);
    let clean_path = path.trim_start_matches('/');
    if host_part.is_empty() || clean_path.is_empty() {
        return None;
    }

    Some(format!("{clean_scheme}://{host_part}/{clean_path}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn persists_and_sanitizes_editor_tabs_settings() {
        let dir = TempDir::new().expect("temp dir");
        let defaults = load_editor_tabs_settings(dir.path()).expect("load defaults");
        assert_eq!(defaults, EditorTabsSettings::default());

        let custom = EditorTabsSettings {
            tab_position: TabPosition::Left,
            show_tabs_in_one_row: false,
            show_pinned_tabs_in_separate_row: true,
            hide_file_extension: true,
            close_button_position: TabCloseButtonPosition::Left,
            tab_limit: Some(999),
            closing_policy: TabClosingPolicy::CloseNonModifiedFirst,
            activation_policy: TabActivationPolicy::RightNeighbor,
            enable_preview_tab: false,
            open_declaration_in_same_tab: true,
            ..EditorTabsSettings::default()
        };

        let saved = save_editor_tabs_settings(dir.path(), custom).expect("save settings");
        assert_eq!(saved.tab_limit, Some(MAX_TAB_LIMIT));
        assert_eq!(saved.tab_position, TabPosition::Left);

        let reloaded = load_editor_tabs_settings(dir.path()).expect("reload settings");
        assert_eq!(reloaded, saved);
    }

    #[test]
    fn persists_and_reverts_file_type_overrides() {
        let dir = TempDir::new().expect("temp dir");
        let file = Path::new("config/app.conf");

        let empty = load_file_type_overrides(dir.path()).expect("load empty");
        assert!(empty.overrides.is_empty());

        let after_set = set_file_type_override(dir.path(), file, "  JSONC ").expect("set override");
        assert_eq!(
            after_set
                .overrides
                .get("config/app.conf")
                .map(String::as_str),
            Some("jsonc")
        );

        let reloaded = load_file_type_overrides(dir.path()).expect("reload overrides");
        assert_eq!(reloaded, after_set);

        let after_revert = revert_file_type_override(dir.path(), file).expect("revert override");
        assert!(!after_revert.overrides.contains_key("config/app.conf"));
    }

    #[test]
    fn builds_all_six_copy_path_reference_formats_for_github_and_gitlab() {
        let root = Path::new("/workspace/dev-commander");
        let target = Path::new("/workspace/dev-commander/apps/ide/package.json");

        let gh_options = build_copy_path_references(
            target,
            Some(root),
            Some(root),
            Some(14),
            Some(5),
            Some("git@github.com:krocon/dev-commander.git"),
            Some("main"),
        )
        .expect("build github refs");

        assert_eq!(gh_options.len(), 6);
        assert_eq!(
            gh_options[0].value,
            "/workspace/dev-commander/apps/ide/package.json"
        );
        assert_eq!(gh_options[1].value, "package.json");
        assert_eq!(gh_options[2].value, "apps/ide/package.json");
        assert_eq!(gh_options[3].value, "apps/ide/package.json");
        assert_eq!(gh_options[4].value, "apps/ide/package.json:14:5");
        assert_eq!(
            gh_options[5].value,
            "https://github.com/krocon/dev-commander/blob/main/apps/ide/package.json#L14"
        );
        assert!(gh_options.iter().all(|opt| opt.available));

        let gl_options = build_copy_path_references(
            target,
            Some(root),
            Some(root),
            Some(42),
            None,
            Some("https://oauth2:ghp_secret123456@gitlab.example.com/group/dev-commander.git"),
            Some("abc1234"),
        )
        .expect("build gitlab refs");
        assert_eq!(
            gl_options[5].value,
            "https://gitlab.example.com/group/dev-commander/-/blob/abc1234/apps/ide/package.json#L42"
        );
        assert!(!gl_options[5].value.contains("ghp_secret"));
    }
}
