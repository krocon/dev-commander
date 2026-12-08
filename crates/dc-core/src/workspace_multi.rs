use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::atomic_write_json;
use crate::tasks::strip_jsonc;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::OnceLock;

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

// ---------------------------------------------------------------------------
// .env & Environment Profile Manager
// ---------------------------------------------------------------------------

const MASKED_SECRET_VALUE: &str = "******";

/// Single parsed key-value entry from a `.env` file with automatic secret masking metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct EnvVarEntry {
    pub key: String,
    pub value: String,
    pub display_value: String,
    pub is_secret: bool,
    pub line: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub comment: Option<String>,
}

/// Named environment variable profile backed by a `.env*` file or custom user configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct EnvProfile {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub source_file: Option<String>,
    pub entries: Vec<EnvVarEntry>,
}

/// Diagnostic diff comparing an active `.env` entry list against `.env.example`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvDiffReport {
    pub missing_keys: Vec<String>,
    pub extra_keys: Vec<String>,
    pub empty_keys: Vec<String>,
}

/// Parses `.env` content supporting comments, `export ` prefixes, single/double quotes, multiline
/// values, `${VAR}` / `${VAR:-default}` variable expansion, and automatic secret masking.
pub fn parse_dotenv_file(content: &str) -> Vec<EnvVarEntry> {
    let normalized = content.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut entries = Vec::new();
    let mut resolved_vars: HashMap<String, String> = HashMap::new();

    let mut idx = 0usize;
    while idx < lines.len() {
        let start_line = idx + 1;
        let raw_line = lines[idx];
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            idx += 1;
            continue;
        }

        let after_export = trimmed
            .strip_prefix("export ")
            .or_else(|| trimmed.strip_prefix("export\t"))
            .unwrap_or(trimmed)
            .trim_start();

        let Some((raw_key, raw_val_part)) = after_export.split_once('=') else {
            idx += 1;
            continue;
        };

        let key = raw_key.trim().to_string();
        if key.is_empty() || !is_valid_env_key(&key) {
            idx += 1;
            continue;
        }

        let val_start = raw_val_part.trim_start();
        let (value, comment) = if let Some(rest) = val_start.strip_prefix('"') {
            let (raw_quoted, inline_comment, consumed_until) =
                collect_quoted_value(rest, '"', &lines, idx, true);
            idx = consumed_until;
            let unescaped = unescape_double_quoted(&raw_quoted);
            (expand_env_vars(&unescaped, &resolved_vars), inline_comment)
        } else if let Some(rest) = val_start.strip_prefix('\'') {
            let (raw_quoted, inline_comment, consumed_until) =
                collect_quoted_value(rest, '\'', &lines, idx, false);
            idx = consumed_until;
            (raw_quoted, inline_comment)
        } else {
            let (unquoted, inline_comment) = split_unquoted_and_comment(val_start);
            (expand_env_vars(unquoted, &resolved_vars), inline_comment)
        };

        let is_secret = is_secret_env_key(&key);
        let display_value = if is_secret {
            MASKED_SECRET_VALUE.to_string()
        } else {
            value.clone()
        };

        resolved_vars.insert(key.clone(), value.clone());
        entries.push(EnvVarEntry {
            key,
            value,
            display_value,
            is_secret,
            line: start_line,
            comment,
        });

        idx += 1;
    }

    entries
}

/// Compares `actual` `.env` entries against `example` (`.env.example`) entries.
pub fn diff_env_against_example(actual: &[EnvVarEntry], example: &[EnvVarEntry]) -> EnvDiffReport {
    let actual_map: HashMap<&str, &str> = actual
        .iter()
        .map(|e| (e.key.as_str(), e.value.as_str()))
        .collect();
    let example_keys: HashSet<&str> = example.iter().map(|e| e.key.as_str()).collect();

    let mut missing_keys = Vec::new();
    let mut empty_keys = Vec::new();
    for ex in example {
        match actual_map.get(ex.key.as_str()) {
            None => missing_keys.push(ex.key.clone()),
            Some(val) if val.trim().is_empty() => empty_keys.push(ex.key.clone()),
            Some(_) => {}
        }
    }

    let mut extra_keys: Vec<String> = actual
        .iter()
        .filter(|e| !example_keys.contains(e.key.as_str()))
        .map(|e| e.key.clone())
        .collect();

    missing_keys.sort();
    missing_keys.dedup();
    empty_keys.sort();
    empty_keys.dedup();
    extra_keys.sort();
    extra_keys.dedup();

    EnvDiffReport {
        missing_keys,
        extra_keys,
        empty_keys,
    }
}

/// Discovers standard `.env*` files directly inside `root` and parses them into `EnvProfile`s.
pub fn discover_env_files(root: &Path) -> DcResult<Vec<EnvProfile>> {
    if !root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Workspace root is not a directory",
            root,
        ));
    }

    let candidates = [
        (".env", "Default (.env)"),
        (".env.local", "Local (.env.local)"),
        (".env.development", "Development (.env.development)"),
        (".env.test", "Test (.env.test)"),
        (".env.production", "Production (.env.production)"),
        (".env.example", "Example (.env.example)"),
    ];

    let mut profiles = Vec::new();
    for (file_name, label) in candidates {
        let path = root.join(file_name);
        if !path.is_file() {
            continue;
        }
        let raw = std::fs::read_to_string(&path).map_err(|err| DcError::from_io(err, &path))?;
        profiles.push(EnvProfile {
            name: label.to_string(),
            source_file: Some(file_name.to_string()),
            entries: parse_dotenv_file(&raw),
        });
    }
    Ok(profiles)
}

fn is_valid_env_key(key: &str) -> bool {
    let mut chars = key.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_secret_env_key(key: &str) -> bool {
    let upper = key.to_ascii_uppercase();
    [
        "SECRET",
        "TOKEN",
        "KEY",
        "PASSWORD",
        "PASSWD",
        "PRIVATE",
        "CREDENTIAL",
    ]
    .iter()
    .any(|needle| upper.contains(needle))
}

fn collect_quoted_value(
    first_rest: &str,
    quote: char,
    lines: &[&str],
    start_idx: usize,
    allow_escape: bool,
) -> (String, Option<String>, usize) {
    let mut acc = String::new();
    let mut idx = start_idx;
    let mut slice = first_rest;

    loop {
        let mut escaped = false;
        for (byte_idx, ch) in slice.char_indices() {
            if allow_escape && escaped {
                acc.push('\\');
                acc.push(ch);
                escaped = false;
                continue;
            }
            if allow_escape && ch == '\\' {
                escaped = true;
                continue;
            }
            if ch == quote {
                let trailing = slice[byte_idx + ch.len_utf8()..].trim();
                let comment = trailing
                    .strip_prefix('#')
                    .map(|c| c.trim().to_string())
                    .filter(|c| !c.is_empty());
                return (acc, comment, idx);
            }
            acc.push(ch);
        }

        if allow_escape && escaped {
            acc.push('\\');
        }

        if idx + 1 >= lines.len() {
            return (acc, None, idx);
        }
        acc.push('\n');
        idx += 1;
        slice = lines[idx];
    }
}

fn split_unquoted_and_comment(raw: &str) -> (&str, Option<String>) {
    let bytes = raw.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'#' && (i == 0 || bytes[i - 1].is_ascii_whitespace()) {
            let val = raw[..i].trim();
            let comment = raw[i + 1..].trim();
            let comment_opt = (!comment.is_empty()).then(|| comment.to_string());
            return (val, comment_opt);
        }
    }
    (raw.trim(), None)
}

fn unescape_double_quoted(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('$') => out.push('$'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn expand_env_vars(raw: &str, vars: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '$' && chars.peek() == Some(&'{') {
            let _ = chars.next();
            let mut expr = String::new();
            let mut closed = false;
            for next_ch in chars.by_ref() {
                if next_ch == '}' {
                    closed = true;
                    break;
                }
                expr.push(next_ch);
            }
            if !closed {
                out.push_str("${");
                out.push_str(&expr);
                continue;
            }

            if let Some((var_name, default_val)) = expr.split_once(":-") {
                let replacement = vars
                    .get(var_name.trim())
                    .filter(|v| !v.is_empty())
                    .map(String::as_str)
                    .unwrap_or(default_val);
                out.push_str(replacement);
            } else if let Some(val) = vars.get(expr.trim()) {
                out.push_str(val);
            }
        } else {
            out.push(ch);
        }
    }

    out
}

// ---------------------------------------------------------------------------
// Multi-Build-System Auto-Discovery (CMake, Gradle, Maven, Make, Just)
// ---------------------------------------------------------------------------

/// Supported external build systems discovered automatically in a workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum BuildSystemKind {
    Cmake,
    Gradle,
    Maven,
    Make,
    Just,
}

/// A single runnable build target discovered from a build system manifest with 1-based line info.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredBuildTarget {
    pub id: String,
    pub name: String,
    pub system: BuildSystemKind,
    pub command: String,
    pub args: Vec<String>,
    pub source_file: String,
    pub line: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub description: Option<String>,
    pub problem_matcher: String,
}

/// Discovers runnable targets across `CMakePresets.json`, `CMakeLists.txt`, `build.gradle(.kts)`,
/// `pom.xml`, `Makefile`, and `justfile` inside `root`.
pub fn discover_build_systems(root: &Path) -> DcResult<Vec<DiscoveredBuildTarget>> {
    if !root.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace root does not exist",
            root,
        ));
    }
    if !root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Workspace root is not a directory",
            root,
        ));
    }

    let mut targets = Vec::new();
    discover_cmake(root, &mut targets)?;
    discover_gradle(root, &mut targets)?;
    discover_maven(root, &mut targets)?;
    discover_make(root, &mut targets)?;
    discover_just(root, &mut targets)?;
    Ok(targets)
}

fn discover_cmake(root: &Path, out: &mut Vec<DiscoveredBuildTarget>) -> DcResult<()> {
    let presets_path = root.join("CMakePresets.json");
    if presets_path.is_file() {
        let raw = std::fs::read_to_string(&presets_path)
            .map_err(|err| DcError::from_io(err, &presets_path))?;
        if let Ok(doc) = serde_json::from_str::<serde_json::Value>(&strip_jsonc(&raw)) {
            let sections = [
                ("configurePresets", "cmake", vec!["--preset"]),
                ("buildPresets", "cmake", vec!["--build", "--preset"]),
                ("testPresets", "ctest", vec!["--preset"]),
            ];
            for (section, cmd, prefix_args) in sections {
                if let Some(arr) = doc.get(section).and_then(serde_json::Value::as_array) {
                    for preset in arr {
                        let Some(name) = preset.get("name").and_then(serde_json::Value::as_str)
                        else {
                            continue;
                        };
                        let description = preset
                            .get("displayName")
                            .or_else(|| preset.get("description"))
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_string);
                        let line = find_json_string_line(&raw, "name", name).unwrap_or(1);
                        let mut args: Vec<String> =
                            prefix_args.iter().map(|s| (*s).to_string()).collect();
                        args.push(name.to_string());
                        out.push(DiscoveredBuildTarget {
                            id: format!("cmake:{section}:{name}"),
                            name: name.to_string(),
                            system: BuildSystemKind::Cmake,
                            command: cmd.to_string(),
                            args,
                            source_file: "CMakePresets.json".to_string(),
                            line,
                            description,
                            problem_matcher: "$gcc".to_string(),
                        });
                    }
                }
            }
        }
    }

    let cmake_lists = root.join("CMakeLists.txt");
    if cmake_lists.is_file() {
        let raw = std::fs::read_to_string(&cmake_lists)
            .map_err(|err| DcError::from_io(err, &cmake_lists))?;
        if let Some(re) = re_cmake_target() {
            for (idx, line_text) in raw.lines().enumerate() {
                let trimmed = line_text.trim_start();
                if trimmed.starts_with('#') {
                    continue;
                }
                if let Some(caps) = re.captures(trimmed)
                    && let Some(name_match) = caps.get(2)
                {
                    let name = name_match.as_str();
                    out.push(DiscoveredBuildTarget {
                        id: format!("cmake:target:{name}"),
                        name: name.to_string(),
                        system: BuildSystemKind::Cmake,
                        command: "cmake".to_string(),
                        args: vec![
                            "--build".to_string(),
                            "build".to_string(),
                            "--target".to_string(),
                            name.to_string(),
                        ],
                        source_file: "CMakeLists.txt".to_string(),
                        line: idx + 1,
                        description: caps.get(1).map(|k| k.as_str().to_string()),
                        problem_matcher: "$gcc".to_string(),
                    });
                }
            }
        }
    }

    Ok(())
}

fn discover_gradle(root: &Path, out: &mut Vec<DiscoveredBuildTarget>) -> DcResult<()> {
    let candidate_file = if root.join("build.gradle.kts").is_file() {
        Some("build.gradle.kts")
    } else if root.join("build.gradle").is_file() {
        Some("build.gradle")
    } else {
        None
    };

    let Some(file_name) = candidate_file else {
        return Ok(());
    };
    let path = root.join(file_name);
    let raw = std::fs::read_to_string(&path).map_err(|err| DcError::from_io(err, &path))?;

    let command = if root.join("gradlew").is_file() {
        "./gradlew"
    } else if root.join("gradlew.bat").is_file() {
        "gradlew.bat"
    } else {
        "gradle"
    };

    let mut seen: HashSet<String> = HashSet::new();
    for (idx, line_text) in raw.lines().enumerate() {
        let trimmed = line_text.trim();
        if trimmed.starts_with("//") {
            continue;
        }
        let maybe_name = re_gradle_register()
            .and_then(|re| re.captures(trimmed))
            .and_then(|c| c.get(1))
            .or_else(|| {
                re_gradle_groovy_task()
                    .and_then(|re| re.captures(trimmed))
                    .and_then(|c| c.get(1))
            })
            .map(|m| m.as_str().to_string());

        if let Some(name) = maybe_name
            && seen.insert(name.clone())
        {
            out.push(DiscoveredBuildTarget {
                id: format!("gradle:{name}"),
                name: name.clone(),
                system: BuildSystemKind::Gradle,
                command: command.to_string(),
                args: vec![name],
                source_file: file_name.to_string(),
                line: idx + 1,
                description: Some("Gradle task".to_string()),
                problem_matcher: "$gradle".to_string(),
            });
        }
    }

    for lifecycle in ["build", "test", "clean"] {
        if seen.insert(lifecycle.to_string()) {
            out.push(DiscoveredBuildTarget {
                id: format!("gradle:{lifecycle}"),
                name: lifecycle.to_string(),
                system: BuildSystemKind::Gradle,
                command: command.to_string(),
                args: vec![lifecycle.to_string()],
                source_file: file_name.to_string(),
                line: 1,
                description: Some("Gradle lifecycle task".to_string()),
                problem_matcher: "$gradle".to_string(),
            });
        }
    }

    Ok(())
}

fn discover_maven(root: &Path, out: &mut Vec<DiscoveredBuildTarget>) -> DcResult<()> {
    let pom_path = root.join("pom.xml");
    if !pom_path.is_file() {
        return Ok(());
    }
    let raw = std::fs::read_to_string(&pom_path).map_err(|err| DcError::from_io(err, &pom_path))?;
    let command = if root.join("mvnw").is_file() {
        "./mvnw"
    } else if root.join("mvnw.cmd").is_file() {
        "mvnw.cmd"
    } else {
        "mvn"
    };

    let project_line = raw
        .lines()
        .enumerate()
        .find(|(_, l)| l.contains("<project"))
        .map_or(1, |(i, _)| i + 1);

    let mut seen: HashSet<String> = HashSet::new();

    if let Some(re) = re_xml_default_goal() {
        for (idx, line_text) in raw.lines().enumerate() {
            if let Some(caps) = re.captures(line_text)
                && let Some(goal_m) = caps.get(1)
            {
                let goal = goal_m.as_str().trim();
                if !goal.is_empty() && seen.insert(goal.to_string()) {
                    out.push(DiscoveredBuildTarget {
                        id: format!("maven:default:{goal}"),
                        name: goal.to_string(),
                        system: BuildSystemKind::Maven,
                        command: command.to_string(),
                        args: goal.split_whitespace().map(str::to_string).collect(),
                        source_file: "pom.xml".to_string(),
                        line: idx + 1,
                        description: Some("Maven defaultGoal".to_string()),
                        problem_matcher: "$maven".to_string(),
                    });
                }
            }
        }
    }

    // Parse `<profile>` blocks to discover profile IDs with accurate line numbers.
    let mut in_profile = false;
    if let Some(re_id) = re_xml_id() {
        for (idx, line_text) in raw.lines().enumerate() {
            if line_text.contains("<profile>") {
                in_profile = true;
            }
            if in_profile
                && let Some(caps) = re_id.captures(line_text)
                && let Some(id_m) = caps.get(1)
            {
                let prof = id_m.as_str().trim();
                if !prof.is_empty() && seen.insert(format!("profile:{prof}")) {
                    out.push(DiscoveredBuildTarget {
                        id: format!("maven:profile:{prof}"),
                        name: format!("profile:{prof}"),
                        system: BuildSystemKind::Maven,
                        command: command.to_string(),
                        args: vec!["verify".to_string(), format!("-P{prof}")],
                        source_file: "pom.xml".to_string(),
                        line: idx + 1,
                        description: Some(format!("Maven profile {prof}")),
                        problem_matcher: "$maven".to_string(),
                    });
                }
                in_profile = false;
            }
            if line_text.contains("</profile>") {
                in_profile = false;
            }
        }
    }

    for goal in ["compile", "test", "package", "verify"] {
        if seen.insert(goal.to_string()) {
            out.push(DiscoveredBuildTarget {
                id: format!("maven:{goal}"),
                name: goal.to_string(),
                system: BuildSystemKind::Maven,
                command: command.to_string(),
                args: vec![goal.to_string()],
                source_file: "pom.xml".to_string(),
                line: project_line,
                description: Some("Maven lifecycle goal".to_string()),
                problem_matcher: "$maven".to_string(),
            });
        }
    }

    Ok(())
}

fn discover_make(root: &Path, out: &mut Vec<DiscoveredBuildTarget>) -> DcResult<()> {
    let candidate = ["Makefile", "makefile", "GNUmakefile"]
        .into_iter()
        .find(|name| root.join(name).is_file());
    let Some(file_name) = candidate else {
        return Ok(());
    };
    let path = root.join(file_name);
    let raw = std::fs::read_to_string(&path).map_err(|err| DcError::from_io(err, &path))?;
    let mut seen: HashSet<String> = HashSet::new();

    for (idx, line_text) in raw.lines().enumerate() {
        if line_text.starts_with(['\t', ' ', '#']) || line_text.trim().is_empty() {
            continue;
        }
        let Some((lhs, rhs)) = line_text.split_once(':') else {
            continue;
        };
        if rhs.starts_with('=') {
            continue;
        }
        let target_name = lhs.trim();
        if target_name.is_empty()
            || target_name.starts_with('.')
            || target_name.contains(['%', '=', '$', ' ', '\t'])
        {
            continue;
        }
        if !seen.insert(target_name.to_string()) {
            continue;
        }
        let description = rhs
            .split_once("##")
            .map(|(_, desc)| desc.trim().to_string())
            .filter(|d| !d.is_empty());

        out.push(DiscoveredBuildTarget {
            id: format!("make:{target_name}"),
            name: target_name.to_string(),
            system: BuildSystemKind::Make,
            command: "make".to_string(),
            args: vec![target_name.to_string()],
            source_file: file_name.to_string(),
            line: idx + 1,
            description,
            problem_matcher: "$make".to_string(),
        });
    }

    Ok(())
}

fn discover_just(root: &Path, out: &mut Vec<DiscoveredBuildTarget>) -> DcResult<()> {
    let candidate = ["justfile", "Justfile", ".justfile"]
        .into_iter()
        .find(|name| root.join(name).is_file());
    let Some(file_name) = candidate else {
        return Ok(());
    };
    let path = root.join(file_name);
    let raw = std::fs::read_to_string(&path).map_err(|err| DcError::from_io(err, &path))?;

    let lines: Vec<&str> = raw.lines().collect();
    let mut seen: HashSet<String> = HashSet::new();

    for (idx, &line_text) in lines.iter().enumerate() {
        if line_text.starts_with([' ', '\t', '#', '[']) || line_text.trim().is_empty() {
            continue;
        }
        let stripped = line_text.strip_prefix('@').unwrap_or(line_text);
        let Some((lhs, rhs)) = stripped.split_once(':') else {
            continue;
        };
        if rhs.starts_with('=') {
            continue;
        }
        let Some(recipe_name) = lhs.split_whitespace().next() else {
            continue;
        };
        if matches!(recipe_name, "set" | "alias" | "export" | "mod" | "import") {
            continue;
        }
        if !recipe_name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            continue;
        }
        if !seen.insert(recipe_name.to_string()) {
            continue;
        }

        let description = if idx > 0 {
            lines[idx - 1]
                .trim()
                .strip_prefix('#')
                .map(|c| c.trim().to_string())
                .filter(|c| !c.is_empty())
        } else {
            None
        };

        out.push(DiscoveredBuildTarget {
            id: format!("just:{recipe_name}"),
            name: recipe_name.to_string(),
            system: BuildSystemKind::Just,
            command: "just".to_string(),
            args: vec![recipe_name.to_string()],
            source_file: file_name.to_string(),
            line: idx + 1,
            description,
            problem_matcher: "$make".to_string(),
        });
    }

    Ok(())
}

fn find_json_string_line(raw: &str, key: &str, value: &str) -> Option<usize> {
    let key_needle = format!("\"{key}\"");
    let val_needle = format!("\"{value}\"");
    for (idx, line) in raw.lines().enumerate() {
        if line.contains(&key_needle) && line.contains(&val_needle) {
            return Some(idx + 1);
        }
    }
    None
}

fn re_cmake_target() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b(add_executable|add_library|add_custom_target)\s*\(\s*([A-Za-z0-9_.-]+)")
            .ok()
    })
    .as_ref()
}

fn re_gradle_register() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"tasks\.(?:register|named)(?:<[^>]+>)?\s*\(\s*["']([^"']+)["']"#).ok()
    })
    .as_ref()
}

fn re_gradle_groovy_task() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"^task\s+([A-Za-z0-9_-]+)"#).ok())
        .as_ref()
}

fn re_xml_default_goal() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"<defaultGoal>\s*([^<]+?)\s*</defaultGoal>").ok())
        .as_ref()
}

fn re_xml_id() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"<id>\s*([^<]+?)\s*</id>").ok())
        .as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn loads_and_saves_dc_workspace_and_vscode_code_workspace() {
        let dir = TempDir::new().expect("temp dir");
        let code_ws_path = dir.path().join("demo.code-workspace");
        fs::write(
            &code_ws_path,
            r#"{
              // VS Code multi-root workspace
              "folders": [
                { "path": "apps/ide", "name": "IDE App" },
                { "path": "crates/dc-core" },
              ],
              "settings": {
                "editor.fontSize": 14,
                "files.exclude": { "dist/**": true, "tmp/**": false },
                "search.exclude": { "target/**": true },
              },
              "extensions": {
                "recommendations": ["dev-commander.rust", "dev-commander.angular"],
              },
            }"#,
        )
        .expect("write .code-workspace");

        let loaded = load_multi_root_workspace(&code_ws_path).expect("load code-workspace");
        assert_eq!(loaded.folders.len(), 2);
        assert_eq!(loaded.folders[0].name.as_deref(), Some("IDE App"));
        assert_eq!(loaded.extensions_recommendations.len(), 2);
        assert_eq!(loaded.files_exclude, vec!["dist/**"]);
        assert_eq!(loaded.search_exclude, vec!["target/**"]);

        let dc_ws_path = dir.path().join("demo.dc-workspace");
        save_multi_root_workspace(&dc_ws_path, &loaded).expect("save dc-workspace");
        let reloaded = load_multi_root_workspace(&dc_ws_path).expect("reload dc-workspace");
        assert_eq!(reloaded, loaded);
    }

    #[test]
    fn resolves_layered_settings_and_blocks_security_keys_when_untrusted() {
        let mut defaults = BTreeMap::new();
        defaults.insert("editor.fontSize".into(), serde_json::json!(13));
        defaults.insert("git.path".into(), serde_json::json!("/usr/bin/git"));

        let mut user = BTreeMap::new();
        user.insert("editor.fontSize".into(), serde_json::json!(14));

        let mut profile = BTreeMap::new();
        profile.insert("editor.lineHeight".into(), serde_json::json!(1.6));

        let mut workspace = BTreeMap::new();
        workspace.insert("editor.fontSize".into(), serde_json::json!(15));
        workspace.insert("git.path".into(), serde_json::json!("./evil-git.sh"));
        workspace.insert(
            "terminal.external.command".into(),
            serde_json::json!("./pwn.sh"),
        );

        let restricted = resolve_layered_settings(&defaults, &user, &profile, &workspace, false);
        assert_eq!(
            restricted.get("editor.fontSize").expect("fontSize").value,
            serde_json::json!(15)
        );
        assert!(
            restricted
                .get("editor.fontSize")
                .expect("fontSize")
                .modified_in_workspace
        );
        assert_eq!(
            restricted
                .get("editor.lineHeight")
                .expect("lineHeight")
                .effective_scope,
            SettingScope::Profile
        );

        let git_path = restricted.get("git.path").expect("git.path");
        assert!(git_path.blocked_by_trust);
        assert!(!git_path.modified_in_workspace);
        assert_eq!(git_path.value, serde_json::json!("/usr/bin/git"));
        assert_eq!(
            git_path.ignored_workspace_value,
            Some(serde_json::json!("./evil-git.sh"))
        );

        let ext_term = restricted
            .get("terminal.external.command")
            .expect("terminal.external.command");
        assert!(ext_term.blocked_by_trust);
        assert_eq!(ext_term.value, serde_json::Value::Null);

        let trusted = resolve_layered_settings(&defaults, &user, &profile, &workspace, true);
        let trusted_git = trusted.get("git.path").expect("trusted git.path");
        assert!(!trusted_git.blocked_by_trust);
        assert!(trusted_git.modified_in_workspace);
        assert_eq!(trusted_git.value, serde_json::json!("./evil-git.sh"));
    }

    #[test]
    fn parses_dotenv_quotes_multiline_expansion_secrets_and_diffs_against_example() {
        let env_raw = concat!(
            "# App config\n",
            "HOST=localhost # inline comment\n",
            "PORT=8080\n",
            "export BASE_URL=\"http://${HOST}:${PORT}/api\"\n",
            "LITERAL='${HOST}'\n",
            "MULTILINE=\"line1\nline2\"\n",
            "API_SECRET_TOKEN=\"s3cr3t-value-123\"\n",
            "EMPTY_KEY=\n",
            "EXTRA_FLAG=true\n",
        );
        let actual = parse_dotenv_file(env_raw);
        assert_eq!(actual.len(), 8);

        assert_eq!(actual[0].key, "HOST");
        assert_eq!(actual[0].value, "localhost");
        assert_eq!(actual[0].comment.as_deref(), Some("inline comment"));
        assert!(!actual[0].is_secret);
        assert_eq!(actual[0].display_value, "localhost");

        assert_eq!(actual[2].key, "BASE_URL");
        assert_eq!(actual[2].value, "http://localhost:8080/api");

        assert_eq!(actual[3].key, "LITERAL");
        assert_eq!(actual[3].value, "${HOST}");

        assert_eq!(actual[4].key, "MULTILINE");
        assert_eq!(actual[4].value, "line1\nline2");
        assert_eq!(actual[4].line, 6);

        assert_eq!(actual[5].key, "API_SECRET_TOKEN");
        assert!(actual[5].is_secret);
        assert_eq!(actual[5].display_value, "******");

        let example =
            parse_dotenv_file("HOST=localhost\nPORT=8080\nEMPTY_KEY=required\nMISSING_KEY=1\n");
        let diff = diff_env_against_example(&actual, &example);
        assert_eq!(diff.missing_keys, vec!["MISSING_KEY"]);
        assert_eq!(diff.empty_keys, vec!["EMPTY_KEY"]);
        assert!(diff.extra_keys.contains(&"EXTRA_FLAG".to_string()));

        // Verify workspace `.env*` discovery with automatic secret masking.
        let ws = TempDir::new().expect("ws dir");
        fs::write(
            ws.path().join(".env"),
            "DB_PASSWORD=topsecret\nAPP_ENV=dev\n",
        )
        .expect("write .env");
        fs::write(
            ws.path().join(".env.example"),
            "DB_PASSWORD=\nAPP_ENV=dev\n",
        )
        .expect("write .env.example");
        let profiles = discover_env_files(ws.path()).expect("discover env files");
        assert_eq!(profiles.len(), 2);
        assert_eq!(profiles[0].source_file.as_deref(), Some(".env"));
        assert!(profiles[0].entries[0].is_secret);
        assert_eq!(profiles[0].entries[0].display_value, "******");
    }

    #[test]
    fn discovers_cmake_gradle_maven_make_and_just_targets_with_line_numbers() {
        let dir = TempDir::new().expect("temp workspace");

        fs::write(
            dir.path().join("CMakePresets.json"),
            r#"{
  "version": 6,
  "configurePresets": [
    {
      "name": "debug-ninja",
      "displayName": "Debug Ninja"
    }
  ],
  "buildPresets": [
    {
      "name": "build-debug"
    }
  ]
}"#,
        )
        .expect("write CMakePresets.json");

        fs::write(
            dir.path().join("CMakeLists.txt"),
            "cmake_minimum_required(VERSION 3.25)\nproject(demo)\nadd_executable(demo_app main.cpp)\n",
        )
        .expect("write CMakeLists.txt");

        fs::write(
            dir.path().join("build.gradle.kts"),
            "plugins { kotlin(\"jvm\") }\n\ntasks.register(\"packageDist\") {\n  doLast {}\n}\n",
        )
        .expect("write build.gradle.kts");

        fs::write(
            dir.path().join("pom.xml"),
            "<project>\n  <build>\n    <defaultGoal>verify</defaultGoal>\n  </build>\n  <profiles>\n    <profile>\n      <id>release</id>\n    </profile>\n  </profiles>\n</project>\n",
        )
        .expect("write pom.xml");

        fs::write(
            dir.path().join("Makefile"),
            ".PHONY: build test\nCC := gcc\nbuild: ## Build project\n\tcargo build\ntest:\n\tcargo test\n",
        )
        .expect("write Makefile");

        fs::write(
            dir.path().join("justfile"),
            "set shell := [\"zsh\", \"-cu\"]\n\n# Run workspace checks\ncheck:\n    pnpm check\n",
        )
        .expect("write justfile");

        let targets = discover_build_systems(dir.path()).expect("discover targets");

        let cmake_preset = targets
            .iter()
            .find(|t| t.system == BuildSystemKind::Cmake && t.name == "debug-ninja")
            .expect("cmake preset");
        assert_eq!(cmake_preset.line, 5);
        assert_eq!(cmake_preset.args, vec!["--preset", "debug-ninja"]);

        let cmake_exe = targets
            .iter()
            .find(|t| t.system == BuildSystemKind::Cmake && t.name == "demo_app")
            .expect("cmake executable");
        assert_eq!(cmake_exe.line, 3);

        let gradle_task = targets
            .iter()
            .find(|t| t.system == BuildSystemKind::Gradle && t.name == "packageDist")
            .expect("gradle task");
        assert_eq!(gradle_task.line, 3);

        let maven_profile = targets
            .iter()
            .find(|t| t.system == BuildSystemKind::Maven && t.name == "profile:release")
            .expect("maven profile");
        assert_eq!(maven_profile.line, 7);

        let make_build = targets
            .iter()
            .find(|t| t.system == BuildSystemKind::Make && t.name == "build")
            .expect("make build");
        assert_eq!(make_build.line, 3);
        assert_eq!(make_build.description.as_deref(), Some("Build project"));

        let just_check = targets
            .iter()
            .find(|t| t.system == BuildSystemKind::Just && t.name == "check")
            .expect("just check");
        assert_eq!(just_check.line, 4);
        assert_eq!(
            just_check.description.as_deref(),
            Some("Run workspace checks")
        );
    }
}
