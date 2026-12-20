mod build_systems;
mod dotenv;
#[cfg(test)]
mod tests;

pub use build_systems::{BuildSystemKind, DiscoveredBuildTarget, discover_build_systems};
pub use dotenv::{
    EnvDiffReport, EnvProfile, EnvVarEntry, diff_env_against_example, discover_env_files,
    parse_dotenv_file,
};

use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::atomic_write_json;
use crate::tasks::strip_jsonc;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

// ---------------------------------------------------------------------------
// Multi-Root Custom Workspaces (.dc-workspace & .code-workspace)
// ---------------------------------------------------------------------------

/// A single root folder entry inside a multi-root `.dc-workspace` or `.code-workspace` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceFolderEntry {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// Persistent multi-root workspace document compatible with `.dc-workspace` and `.code-workspace`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MultiRootWorkspaceDoc {
    pub folders: Vec<WorkspaceFolderEntry>,
    pub settings: BTreeMap<String, serde_json::Value>,
    pub tasks: Vec<serde_json::Value>,
    pub launch: Vec<serde_json::Value>,
    pub extensions_recommendations: Vec<String>,
    pub files_exclude: Vec<String>,
    pub search_exclude: Vec<String>,
}

/// Loads a `.dc-workspace` or VS Code `.code-workspace` file (JSONC-safe).
pub fn load_multi_root_workspace(path: &Path) -> DcResult<MultiRootWorkspaceDoc> {
    if !path.is_file() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace file does not exist",
            path,
        ));
    }

    let raw = std::fs::read_to_string(path).map_err(|err| DcError::from_io(err, path))?;
    let clean = strip_jsonc(&raw);
    let root: serde_json::Value = serde_json::from_str(&clean).map_err(|err| {
        DcError::with_path(
            DcErrorCode::InvalidInput,
            format!("Invalid workspace JSONC: {err}"),
            path,
        )
    })?;

    let folders = root
        .get("folders")
        .and_then(serde_json::Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let path_val = item.get("path").and_then(serde_json::Value::as_str)?.trim();
                    if path_val.is_empty() {
                        return None;
                    }
                    Some(WorkspaceFolderEntry {
                        path: path_val.replace('\\', "/"),
                        name: item
                            .get("name")
                            .and_then(serde_json::Value::as_str)
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty()),
                        color: item
                            .get("color")
                            .and_then(serde_json::Value::as_str)
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty()),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let settings = root
        .get("settings")
        .and_then(serde_json::Value::as_object)
        .map(|map| {
            map.iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect::<BTreeMap<_, _>>()
        })
        .unwrap_or_default();

    let tasks = match root.get("tasks") {
        Some(serde_json::Value::Array(arr)) => arr.clone(),
        Some(serde_json::Value::Object(obj)) => obj
            .get("tasks")
            .and_then(serde_json::Value::as_array)
            .cloned()
            .unwrap_or_default(),
        _ => Vec::new(),
    };

    let launch = match root.get("launch") {
        Some(serde_json::Value::Array(arr)) => arr.clone(),
        Some(serde_json::Value::Object(obj)) => obj
            .get("configurations")
            .and_then(serde_json::Value::as_array)
            .cloned()
            .unwrap_or_default(),
        _ => Vec::new(),
    };

    let extensions_recommendations = root
        .get("extensionsRecommendations")
        .and_then(serde_json::Value::as_array)
        .or_else(|| {
            root.get("extensions")
                .and_then(|e| e.get("recommendations"))
                .and_then(serde_json::Value::as_array)
        })
        .map(|arr| {
            arr.iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let files_exclude =
        extract_exclude_patterns(root.get("filesExclude"), settings.get("files.exclude"));
    let search_exclude =
        extract_exclude_patterns(root.get("searchExclude"), settings.get("search.exclude"));

    Ok(MultiRootWorkspaceDoc {
        folders,
        settings,
        tasks,
        launch,
        extensions_recommendations,
        files_exclude,
        search_exclude,
    })
}

/// Persists `MultiRootWorkspaceDoc` atomically as pretty JSON.
pub fn save_multi_root_workspace(path: &Path, doc: &MultiRootWorkspaceDoc) -> DcResult<()> {
    atomic_write_json(path, doc)
}

fn extract_exclude_patterns(
    direct: Option<&serde_json::Value>,
    from_settings: Option<&serde_json::Value>,
) -> Vec<String> {
    if let Some(arr) = direct.and_then(serde_json::Value::as_array) {
        return arr
            .iter()
            .filter_map(serde_json::Value::as_str)
            .map(str::to_string)
            .collect();
    }
    if let Some(obj) = from_settings.and_then(serde_json::Value::as_object) {
        return obj
            .iter()
            .filter_map(|(pattern, enabled)| {
                enabled.as_bool().filter(|&v| v).map(|_| pattern.clone())
            })
            .collect();
    }
    Vec::new()
}

// ---------------------------------------------------------------------------
// 3-Level Layered Settings (Default -> User -> Profile -> Workspace)
// ---------------------------------------------------------------------------

/// Configuration layer that provided the effective value for a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SettingScope {
    Default,
    User,
    Profile,
    Workspace,
}

/// Resolved setting entry including effective scope and Workspace Trust enforcement metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedSetting {
    pub key: String,
    pub value: serde_json::Value,
    pub effective_scope: SettingScope,
    pub modified_in_workspace: bool,
    pub blocked_by_trust: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ignored_workspace_value: Option<serde_json::Value>,
}

/// Workspace setting keys that execute local binaries/tools and MUST be ignored in Restricted Mode.
pub const SECURITY_SENSITIVE_SETTING_KEYS: &[&str] = &[
    "terminal.external.command",
    "terminal.integrated.shell",
    "terminal.integrated.defaultProfile",
    "lsp.typescript.path",
    "lsp.rustAnalyzer.path",
    "lsp.serverPath",
    "git.path",
    "git.hooksPath",
    "tasks.autoRun",
    "mcp.servers",
    "ai.shellCommand",
    "extensions.localPath",
    "prettier.path",
    "eslint.path",
    "formatter.command",
    "build.command",
];

/// Returns `true` if `key` is security-sensitive and restricted in untrusted workspaces.
pub fn is_security_sensitive_setting_key(key: &str) -> bool {
    SECURITY_SENSITIVE_SETTING_KEYS.contains(&key)
        || key.ends_with(".executablePath")
        || key.ends_with(".commandPath")
        || key.ends_with(".shellPath")
}

/// Resolves layered settings in strict `Default -> User -> Profile -> Workspace` precedence.
///
/// When `trusted == false` (Restricted Mode), security-sensitive workspace overrides are ignored
/// and flagged with `blocked_by_trust = true`.
pub fn resolve_layered_settings(
    defaults: &BTreeMap<String, serde_json::Value>,
    user: &BTreeMap<String, serde_json::Value>,
    profile: &BTreeMap<String, serde_json::Value>,
    workspace: &BTreeMap<String, serde_json::Value>,
    trusted: bool,
) -> BTreeMap<String, ResolvedSetting> {
    let mut resolved: BTreeMap<String, ResolvedSetting> = BTreeMap::new();

    for (key, val) in defaults {
        resolved.insert(
            key.clone(),
            ResolvedSetting {
                key: key.clone(),
                value: val.clone(),
                effective_scope: SettingScope::Default,
                modified_in_workspace: false,
                blocked_by_trust: false,
                ignored_workspace_value: None,
            },
        );
    }

    for (key, val) in user {
        resolved.insert(
            key.clone(),
            ResolvedSetting {
                key: key.clone(),
                value: val.clone(),
                effective_scope: SettingScope::User,
                modified_in_workspace: false,
                blocked_by_trust: false,
                ignored_workspace_value: None,
            },
        );
    }

    for (key, val) in profile {
        resolved.insert(
            key.clone(),
            ResolvedSetting {
                key: key.clone(),
                value: val.clone(),
                effective_scope: SettingScope::Profile,
                modified_in_workspace: false,
                blocked_by_trust: false,
                ignored_workspace_value: None,
            },
        );
    }

    for (key, ws_val) in workspace {
        if !trusted && is_security_sensitive_setting_key(key) {
            resolved
                .entry(key.clone())
                .and_modify(|entry| {
                    entry.blocked_by_trust = true;
                    entry.modified_in_workspace = false;
                    entry.ignored_workspace_value = Some(ws_val.clone());
                })
                .or_insert_with(|| ResolvedSetting {
                    key: key.clone(),
                    value: serde_json::Value::Null,
                    effective_scope: SettingScope::Default,
                    modified_in_workspace: false,
                    blocked_by_trust: true,
                    ignored_workspace_value: Some(ws_val.clone()),
                });
        } else {
            resolved.insert(
                key.clone(),
                ResolvedSetting {
                    key: key.clone(),
                    value: ws_val.clone(),
                    effective_scope: SettingScope::Workspace,
                    modified_in_workspace: true,
                    blocked_by_trust: false,
                    ignored_workspace_value: None,
                },
            );
        }
    }

    resolved
}
