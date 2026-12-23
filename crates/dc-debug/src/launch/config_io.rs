use crate::models::{
    LaunchConfigFile, LaunchConfigSource, LoadedLaunchConfig, WorkspaceLaunchConfigs,
};
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_json};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Returns the canonical path to `.dev-commander/launch.json` inside `workspace_root`.
pub fn dev_commander_launch_path(workspace_root: &Path) -> PathBuf {
    workspace_root.join(".dev-commander").join("launch.json")
}

/// Returns the canonical path to `.vscode/launch.json` inside `workspace_root`.
pub fn vscode_launch_path(workspace_root: &Path) -> PathBuf {
    workspace_root.join(".vscode").join("launch.json")
}

/// Strips JSONC `//` line comments, `/* ... */` block comments, and trailing commas outside string literals.
pub fn strip_jsonc(input: &str) -> String {
    let without_comments = strip_jsonc_comments(input);
    strip_trailing_commas(&without_comments)
}

fn strip_jsonc_comments(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    let mut in_string = false;
    let mut escaped = false;
    let mut in_line_comment = false;
    let mut in_block_comment = false;

    while let Some(ch) = chars.next() {
        if in_string {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }

        if in_line_comment {
            if ch == '\n' {
                in_line_comment = false;
                out.push('\n');
            }
            continue;
        }

        if in_block_comment {
            if ch == '*' && chars.peek() == Some(&'/') {
                let _ = chars.next();
                in_block_comment = false;
            } else if ch == '\n' {
                out.push('\n');
            }
            continue;
        }

        if ch == '"' {
            in_string = true;
            out.push(ch);
        } else if ch == '/' && chars.peek() == Some(&'/') {
            let _ = chars.next();
            in_line_comment = true;
        } else if ch == '/' && chars.peek() == Some(&'*') {
            let _ = chars.next();
            in_block_comment = true;
        } else {
            out.push(ch);
        }
    }

    out
}

fn strip_trailing_commas(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut in_string = false;
    let mut escaped = false;

    let mut idx = 0;
    while idx < chars.len() {
        let ch = chars[idx];
        if in_string {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            idx += 1;
            continue;
        }

        if ch == '"' {
            in_string = true;
            out.push(ch);
            idx += 1;
            continue;
        }

        if ch == ',' {
            let mut lookahead = idx + 1;
            while lookahead < chars.len() && chars[lookahead].is_whitespace() {
                lookahead += 1;
            }
            if lookahead < chars.len() && matches!(chars[lookahead], '}' | ']') {
                idx += 1;
                continue;
            }
        }

        out.push(ch);
        idx += 1;
    }

    out
}

/// Parses a JSON or JSONC `launch.json` payload into a [`LaunchConfigFile`].
pub fn parse_launch_json(raw: &str) -> DcResult<LaunchConfigFile> {
    let sanitized = strip_jsonc(raw);
    serde_json::from_str::<LaunchConfigFile>(&sanitized).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("failed to parse launch.json: {err}"),
        )
    })
}

/// Reads and parses a single `launch.json` file if it exists, returning `Ok(None)` when absent.
pub fn read_launch_config_file(path: &Path) -> DcResult<Option<LaunchConfigFile>> {
    if !path.exists() {
        return Ok(None);
    }
    let raw = std::fs::read_to_string(path).map_err(|err| DcError::from_io(err, path))?;
    parse_launch_json(&raw)
        .map(Some)
        .map_err(|err| DcError::with_path(err.code, err.message, path))
}

/// Atomically writes a [`LaunchConfigFile`] to `.dev-commander/launch.json`.
pub fn save_dev_commander_launch_config(
    workspace_root: &Path,
    config_file: &LaunchConfigFile,
) -> DcResult<PathBuf> {
    let target = dev_commander_launch_path(workspace_root);
    atomic_write_json(&target, config_file)?;
    Ok(target)
}

/// Loads launch configurations from `.dev-commander/launch.json` and automatically merges
/// existing `.vscode/launch.json` entries (Dev Commander entries take precedence on name clashes).
pub fn load_workspace_launch_configs(workspace_root: &Path) -> DcResult<WorkspaceLaunchConfigs> {
    let dc_path = dev_commander_launch_path(workspace_root);
    let vscode_path = vscode_launch_path(workspace_root);

    let mut result = WorkspaceLaunchConfigs::default();
    let mut seen_names: HashSet<String> = HashSet::new();
    let mut seen_compounds: HashSet<String> = HashSet::new();

    if let Some(dc_file) = read_launch_config_file(&dc_path)? {
        result.dev_commander_path = Some(dc_path.clone());
        for config in dc_file.configurations {
            seen_names.insert(config.name.clone());
            result.entries.push(LoadedLaunchConfig {
                config,
                source: LaunchConfigSource::DevCommander,
                source_path: Some(dc_path.clone()),
            });
        }
        for compound in dc_file.compounds {
            seen_compounds.insert(compound.name.clone());
            result.compounds.push(compound);
        }
    }

    if let Some(vs_file) = read_launch_config_file(&vscode_path)? {
        result.vscode_path = Some(vscode_path.clone());
        for config in vs_file.configurations {
            if seen_names.insert(config.name.clone()) {
                result.entries.push(LoadedLaunchConfig {
                    config,
                    source: LaunchConfigSource::VsCode,
                    source_path: Some(vscode_path.clone()),
                });
            }
        }
        for compound in vs_file.compounds {
            if seen_compounds.insert(compound.name.clone()) {
                result.compounds.push(compound);
            }
        }
    }

    Ok(result)
}
