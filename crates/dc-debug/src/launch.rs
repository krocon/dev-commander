//! Launch configuration parsing/generation (`.dev-commander/launch.json` and `.vscode/launch.json`),
//! JSONC sanitization, variable expansion, preset generation, and cross-platform adapter discovery.

use crate::models::{
    AdapterDiscoverySource, AdapterTransportKind, CargoLaunchSpec, DebugAdapterKind,
    DetectedDebugAdapter, LaunchConfigFile, LaunchConfigSource, LaunchConfiguration,
    LaunchRequestKind, LoadedLaunchConfig, WorkspaceLaunchConfigs,
};
use crate::registry::{find_ide_managed_adapter, resolve_java_debug_plugin_jar};
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_json};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Preset kinds supported by [`generate_launch_preset`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LaunchPresetKind {
    Node,
    Vitest,
    Python,
    CargoBin,
    CargoTest,
    Go,
    Java,
    AttachNode,
    Mock,
}

/// Context used to expand VS Code / Dev Commander `${...}` placeholders in launch configurations.
#[derive(Debug, Clone, Default)]
pub struct VariableExpansionContext {
    pub workspace_folder: PathBuf,
    pub file: Option<PathBuf>,
    /// Explicit environment variable overrides (checked before process environment).
    pub env: BTreeMap<String, String>,
    /// When `true`, `${env:VAR}` falls back to `std::env::var(VAR)` if not present in `env`.
    pub fallback_process_env: bool,
}

impl VariableExpansionContext {
    /// Creates an expansion context for a workspace root with process environment fallback enabled.
    pub fn new(workspace_folder: impl Into<PathBuf>) -> Self {
        Self {
            workspace_folder: workspace_folder.into(),
            file: None,
            env: BTreeMap::new(),
            fallback_process_env: true,
        }
    }

    /// Sets the active editor file path for `${file}` and related placeholders.
    pub fn with_file(mut self, file: impl Into<PathBuf>) -> Self {
        self.file = Some(file.into());
        self
    }

    /// Adds a deterministic environment variable override.
    pub fn with_env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.insert(key.into(), value.into());
        self
    }
}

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

/// Expands `${workspaceFolder}`, `${file}`, `${fileBasename}`, `${env:VAR}`, and related
/// placeholders inside `input`.
pub fn expand_launch_variables(input: &str, ctx: &VariableExpansionContext) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + 2..];
        let Some(end) = after_open.find('}') else {
            out.push_str(&rest[start..]);
            return out;
        };

        let token = &after_open[..end];
        if let Some(resolved) = resolve_placeholder(token, ctx) {
            out.push_str(&resolved);
        } else {
            out.push_str("${");
            out.push_str(token);
            out.push('}');
        }

        rest = &after_open[end + 1..];
    }

    out.push_str(rest);
    out
}

fn resolve_placeholder(token: &str, ctx: &VariableExpansionContext) -> Option<String> {
    if let Some(env_key) = token.strip_prefix("env:") {
        if let Some(val) = ctx.env.get(env_key) {
            return Some(val.clone());
        }
        if ctx.fallback_process_env {
            return Some(std::env::var(env_key).unwrap_or_default());
        }
        return Some(String::new());
    }

    match token {
        "workspaceFolder" => Some(ctx.workspace_folder.to_string_lossy().into_owned()),
        "workspaceFolderBasename" => Some(
            ctx.workspace_folder
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        ),
        "file" => ctx.file.as_ref().map(|f| f.to_string_lossy().into_owned()),
        "fileBasename" => ctx
            .file
            .as_ref()
            .and_then(|f| f.file_name())
            .map(|n| n.to_string_lossy().into_owned()),
        "fileBasenameNoExtension" => ctx
            .file
            .as_ref()
            .and_then(|f| f.file_stem())
            .map(|n| n.to_string_lossy().into_owned()),
        "fileDirname" => ctx
            .file
            .as_ref()
            .and_then(|f| f.parent())
            .map(|p| p.to_string_lossy().into_owned()),
        "relativeFile" => ctx.file.as_ref().map(|f| {
            f.strip_prefix(&ctx.workspace_folder)
                .unwrap_or(f.as_path())
                .to_string_lossy()
                .into_owned()
        }),
        "pathSeparator" => Some(std::path::MAIN_SEPARATOR_STR.to_owned()),
        _ => None,
    }
}

fn expand_json_value(value: &Value, ctx: &VariableExpansionContext) -> Value {
    match value {
        Value::String(s) => Value::String(expand_launch_variables(s, ctx)),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| expand_json_value(item, ctx))
                .collect(),
        ),
        Value::Object(map) => {
            let expanded = map
                .iter()
                .map(|(k, v)| (k.clone(), expand_json_value(v, ctx)))
                .collect();
            Value::Object(expanded)
        }
        other => other.clone(),
    }
}

/// Returns a new [`LaunchConfiguration`] with all `${...}` variables expanded using `ctx`.
pub fn expand_launch_configuration(
    config: &LaunchConfiguration,
    ctx: &VariableExpansionContext,
) -> LaunchConfiguration {
    let mut expanded = config.clone();
    expanded.program = expanded
        .program
        .as_deref()
        .map(|s| expand_launch_variables(s, ctx));
    expanded.args = expanded
        .args
        .iter()
        .map(|a| expand_launch_variables(a, ctx))
        .collect();
    expanded.cwd = expanded
        .cwd
        .as_deref()
        .map(|s| expand_launch_variables(s, ctx));
    expanded.env = expanded
        .env
        .iter()
        .map(|(k, v)| (k.clone(), expand_launch_variables(v, ctx)))
        .collect();
    expanded.runtime_executable = expanded
        .runtime_executable
        .as_deref()
        .map(|s| expand_launch_variables(s, ctx));
    expanded.runtime_args = expanded
        .runtime_args
        .iter()
        .map(|a| expand_launch_variables(a, ctx))
        .collect();
    expanded.extra = expanded
        .extra
        .iter()
        .map(|(k, v)| (k.clone(), expand_json_value(v, ctx)))
        .collect();
    if matches!(
        expanded.try_adapter_kind(),
        Some(DebugAdapterKind::Node | DebugAdapterKind::Browser)
    ) {
        let ws = ctx.workspace_folder.to_string_lossy().into_owned();
        if !ws.is_empty() {
            expanded
                .extra
                .entry("__workspaceFolder".to_owned())
                .or_insert_with(|| Value::String(ws.clone()));
            expanded
                .extra
                .entry("rootPath".to_owned())
                .or_insert_with(|| Value::String(ws));
        }
    }
    expanded
}

/// Extracts the `[package] name = "..."` from a `Cargo.toml` file if present.
fn read_cargo_package_name(workspace_root: &Path) -> Option<String> {
    let cargo_toml = workspace_root.join("Cargo.toml");
    let raw = std::fs::read_to_string(cargo_toml).ok()?;
    let mut in_package_section = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_package_section = trimmed == "[package]";
            continue;
        }
        if in_package_section
            && let Some(rest) = trimmed.strip_prefix("name")
            && let Some((_, value)) = rest.split_once('=')
        {
            let name = value.trim().trim_matches('"').trim_matches('\'');
            if !name.is_empty() {
                return Some(name.to_owned());
            }
        }
    }
    None
}

/// Generates a ready-to-use [`LaunchConfiguration`] preset for common JS/TS/Rust/Mock workflows.
pub fn generate_launch_preset(
    kind: LaunchPresetKind,
    workspace_root: Option<&Path>,
) -> LaunchConfiguration {
    let cargo_pkg = workspace_root.and_then(read_cargo_package_name);

    match kind {
        LaunchPresetKind::Node => LaunchConfiguration {
            name: "Debug Current JS/TS File (Node)".to_owned(),
            r#type: "pwa-node".to_owned(),
            request: LaunchRequestKind::Launch,
            program: Some("${file}".to_owned()),
            cwd: Some("${workspaceFolder}".to_owned()),
            source_maps: Some(true),
            console: Some("integratedTerminal".to_owned()),
            extra: BTreeMap::from([(
                "skipFiles".to_owned(),
                json!(["<node_internals>/**", "**/node_modules/**"]),
            )]),
            ..LaunchConfiguration::default()
        },
        LaunchPresetKind::Vitest => LaunchConfiguration {
            name: "Debug Vitest Tests".to_owned(),
            r#type: "pwa-node".to_owned(),
            request: LaunchRequestKind::Launch,
            runtime_executable: Some("pnpm".to_owned()),
            runtime_args: vec![
                "exec".to_owned(),
                "vitest".to_owned(),
                "run".to_owned(),
                "${relativeFile}".to_owned(),
            ],
            cwd: Some("${workspaceFolder}".to_owned()),
            source_maps: Some(true),
            console: Some("integratedTerminal".to_owned()),
            ..LaunchConfiguration::default()
        },
        LaunchPresetKind::Python => LaunchConfiguration {
            name: "Debug Current Python File (debugpy)".to_owned(),
            r#type: "debugpy".to_owned(),
            request: LaunchRequestKind::Launch,
            program: Some("${file}".to_owned()),
            cwd: Some("${workspaceFolder}".to_owned()),
            console: Some("integratedTerminal".to_owned()),
            extra: BTreeMap::from([("justMyCode".to_owned(), json!(true))]),
            ..LaunchConfiguration::default()
        },
        LaunchPresetKind::CargoBin => {
            let pkg_name = cargo_pkg.unwrap_or_else(|| "${workspaceFolderBasename}".to_owned());
            let mut build_args = vec!["build".to_owned(), "--bin".to_owned(), pkg_name.clone()];
            if let Some(root) = workspace_root
                && read_cargo_package_name(root).is_some()
            {
                build_args.push("--package".to_owned());
                build_args.push(pkg_name.clone());
            }
            LaunchConfiguration {
                name: format!("Debug Cargo Binary ({pkg_name})"),
                r#type: "lldb".to_owned(),
                request: LaunchRequestKind::Launch,
                cwd: Some("${workspaceFolder}".to_owned()),
                cargo: Some(CargoLaunchSpec {
                    args: build_args,
                    package: Some(pkg_name.clone()),
                    bin: Some(pkg_name),
                    test: None,
                }),
                ..LaunchConfiguration::default()
            }
        }
        LaunchPresetKind::CargoTest => {
            let pkg_name = cargo_pkg.unwrap_or_else(|| "${workspaceFolderBasename}".to_owned());
            LaunchConfiguration {
                name: format!("Debug Cargo Tests ({pkg_name})"),
                r#type: "lldb".to_owned(),
                request: LaunchRequestKind::Launch,
                cwd: Some("${workspaceFolder}".to_owned()),
                cargo: Some(CargoLaunchSpec {
                    args: vec![
                        "test".to_owned(),
                        "--no-run".to_owned(),
                        "--package".to_owned(),
                        pkg_name.clone(),
                    ],
                    package: Some(pkg_name),
                    bin: None,
                    test: Some("unit".to_owned()),
                }),
                ..LaunchConfiguration::default()
            }
        }
        LaunchPresetKind::Go => LaunchConfiguration {
            name: "Debug Go Package (Delve)".to_owned(),
            r#type: "go".to_owned(),
            request: LaunchRequestKind::Launch,
            program: Some("${fileDirname}".to_owned()),
            cwd: Some("${workspaceFolder}".to_owned()),
            extra: BTreeMap::from([("mode".to_owned(), json!("debug"))]),
            ..LaunchConfiguration::default()
        },
        LaunchPresetKind::Java => LaunchConfiguration {
            name: "Debug Java Main Class".to_owned(),
            r#type: "java".to_owned(),
            request: LaunchRequestKind::Launch,
            cwd: Some("${workspaceFolder}".to_owned()),
            extra: BTreeMap::from([("mainClass".to_owned(), json!("${fileBasenameNoExtension}"))]),
            ..LaunchConfiguration::default()
        },
        LaunchPresetKind::AttachNode => LaunchConfiguration {
            name: "Attach to Node (--inspect)".to_owned(),
            r#type: "pwa-node".to_owned(),
            request: LaunchRequestKind::Attach,
            host: Some("127.0.0.1".to_owned()),
            port: Some(9229),
            cwd: Some("${workspaceFolder}".to_owned()),
            source_maps: Some(true),
            extra: BTreeMap::from([("restart".to_owned(), json!(true))]),
            ..LaunchConfiguration::default()
        },
        LaunchPresetKind::Mock => LaunchConfiguration {
            name: "Simulated Debug Session (Mock DAP)".to_owned(),
            r#type: "mock".to_owned(),
            request: LaunchRequestKind::Launch,
            program: Some("${workspaceFolder}/src/checkout.ts".to_owned()),
            cwd: Some("${workspaceFolder}".to_owned()),
            stop_on_entry: Some(false),
            ..LaunchConfiguration::default()
        },
    }
}

/// Generates recommended presets tailored to the files detected in `workspace_root`.
pub fn default_launch_presets(workspace_root: &Path) -> Vec<LaunchConfiguration> {
    let mut presets = Vec::new();
    let has_package_json = workspace_root.join("package.json").is_file();
    let has_cargo_toml = workspace_root.join("Cargo.toml").is_file();
    let has_python = workspace_root.join("pyproject.toml").is_file()
        || workspace_root.join("requirements.txt").is_file()
        || workspace_root.join("setup.py").is_file();
    let has_go = workspace_root.join("go.mod").is_file();
    let has_java = workspace_root.join("pom.xml").is_file()
        || workspace_root.join("build.gradle").is_file()
        || workspace_root.join("build.gradle.kts").is_file();

    if has_package_json || (!has_cargo_toml && !has_python && !has_go && !has_java) {
        presets.push(generate_launch_preset(
            LaunchPresetKind::Node,
            Some(workspace_root),
        ));
        presets.push(generate_launch_preset(
            LaunchPresetKind::Vitest,
            Some(workspace_root),
        ));
        presets.push(generate_launch_preset(
            LaunchPresetKind::AttachNode,
            Some(workspace_root),
        ));
    }

    if has_cargo_toml {
        presets.push(generate_launch_preset(
            LaunchPresetKind::CargoBin,
            Some(workspace_root),
        ));
        presets.push(generate_launch_preset(
            LaunchPresetKind::CargoTest,
            Some(workspace_root),
        ));
    }

    if has_python {
        presets.push(generate_launch_preset(
            LaunchPresetKind::Python,
            Some(workspace_root),
        ));
    }

    if has_go {
        presets.push(generate_launch_preset(
            LaunchPresetKind::Go,
            Some(workspace_root),
        ));
    }

    if has_java {
        presets.push(generate_launch_preset(
            LaunchPresetKind::Java,
            Some(workspace_root),
        ));
    }

    presets
}

/// Generates a zero-configuration [`LaunchConfiguration`] for debugging `file_path`.
pub fn build_zero_config_file_launch(
    workspace_root: &Path,
    file_path: &Path,
) -> DcResult<LaunchConfiguration> {
    let ext = file_path
        .extension()
        .and_then(OsStr::to_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    let file_name = file_path
        .file_name()
        .and_then(OsStr::to_str)
        .unwrap_or("file");

    match ext.as_str() {
        "js" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" => {
            let mut extra = BTreeMap::from([
                (
                    "skipFiles".to_owned(),
                    json!(["<node_internals>/**", "**/node_modules/**"]),
                ),
                ("autoAttachChildProcesses".to_owned(), json!(true)),
            ]);
            let mut runtime_args = Vec::new();
            let mut runtime_executable = None;

            if matches!(ext.as_str(), "ts" | "tsx" | "mts" | "cts") {
                let tsx_bin = workspace_root.join("node_modules").join(".bin").join("tsx");
                if tsx_bin.is_file() {
                    runtime_executable = Some(tsx_bin.to_string_lossy().into_owned());
                } else {
                    runtime_args.push("--enable-source-maps".to_owned());
                }
                extra.insert(
                    "outFiles".to_owned(),
                    json!(["${workspaceFolder}/**/*.js", "!**/node_modules/**"]),
                );
            }

            Ok(LaunchConfiguration {
                name: format!("Debug {file_name}"),
                r#type: "pwa-node".to_owned(),
                request: LaunchRequestKind::Launch,
                program: Some(file_path.to_string_lossy().into_owned()),
                cwd: Some(workspace_root.to_string_lossy().into_owned()),
                runtime_executable,
                runtime_args,
                source_maps: Some(true),
                console: Some("integratedTerminal".to_owned()),
                extra,
                ..LaunchConfiguration::default()
            })
        }
        "py" => Ok(LaunchConfiguration {
            name: format!("Debug {file_name}"),
            r#type: "debugpy".to_owned(),
            request: LaunchRequestKind::Launch,
            program: Some(file_path.to_string_lossy().into_owned()),
            cwd: Some(workspace_root.to_string_lossy().into_owned()),
            console: Some("integratedTerminal".to_owned()),
            extra: BTreeMap::from([("justMyCode".to_owned(), json!(true))]),
            ..LaunchConfiguration::default()
        }),
        "rs" => {
            let pkg = find_nearest_cargo_package(file_path, workspace_root)
                .or_else(|| read_cargo_package_name(workspace_root));
            let mut build_args = vec!["build".to_owned()];
            if let Some(ref p) = pkg {
                build_args.push("--package".to_owned());
                build_args.push(p.clone());
            }
            Ok(LaunchConfiguration {
                name: format!("Debug Cargo ({})", pkg.as_deref().unwrap_or(file_name)),
                r#type: "lldb".to_owned(),
                request: LaunchRequestKind::Launch,
                cwd: Some(workspace_root.to_string_lossy().into_owned()),
                cargo: Some(CargoLaunchSpec {
                    args: build_args,
                    package: pkg.clone(),
                    bin: pkg,
                    test: None,
                }),
                ..LaunchConfiguration::default()
            })
        }
        "go" => {
            let pkg_dir = file_path.parent().unwrap_or(workspace_root);
            Ok(LaunchConfiguration {
                name: format!("Debug {file_name}"),
                r#type: "go".to_owned(),
                request: LaunchRequestKind::Launch,
                program: Some(pkg_dir.to_string_lossy().into_owned()),
                cwd: Some(workspace_root.to_string_lossy().into_owned()),
                extra: BTreeMap::from([("mode".to_owned(), json!("debug"))]),
                ..LaunchConfiguration::default()
            })
        }
        "java" => {
            let stem = file_path
                .file_stem()
                .and_then(OsStr::to_str)
                .unwrap_or("Main");
            Ok(LaunchConfiguration {
                name: format!("Debug {file_name}"),
                r#type: "java".to_owned(),
                request: LaunchRequestKind::Launch,
                cwd: Some(workspace_root.to_string_lossy().into_owned()),
                extra: BTreeMap::from([("mainClass".to_owned(), json!(stem))]),
                ..LaunchConfiguration::default()
            })
        }
        _ => Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "Cannot derive a zero-config debug launch configuration for '{}'",
                file_path.display()
            ),
        )),
    }
}

/// Detects the preferred Node package manager for `workspace_root` from lockfiles.
pub fn detect_workspace_package_manager(workspace_root: &Path) -> &'static str {
    if workspace_root.join("pnpm-lock.yaml").is_file() {
        "pnpm"
    } else if workspace_root.join("yarn.lock").is_file() {
        "yarn"
    } else if workspace_root.join("bun.lock").is_file()
        || workspace_root.join("bun.lockb").is_file()
    {
        "bun"
    } else {
        "npm"
    }
}

/// Generates a zero-configuration [`LaunchConfiguration`] for debugging `cargo run` or `cargo test`.
pub fn build_zero_config_cargo_launch(
    workspace_root: &Path,
    mode: &str,
    package_name: Option<&str>,
    test_name: Option<&str>,
) -> LaunchConfiguration {
    let is_test = mode.eq_ignore_ascii_case("test");
    let pkg = package_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| read_cargo_package_name(workspace_root));
    let mut cargo_args = if is_test {
        vec!["test".to_owned(), "--no-run".to_owned()]
    } else {
        vec!["build".to_owned()]
    };
    if let Some(ref p) = pkg {
        cargo_args.push("--package".to_owned());
        cargo_args.push(p.clone());
    }
    let trimmed_test = test_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let args = if is_test {
        trimmed_test
            .as_ref()
            .map(|t| vec![t.clone(), "--exact".to_owned(), "--nocapture".to_owned()])
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let name = match (is_test, pkg.as_deref()) {
        (true, Some(p)) => format!("Debug cargo test ({p})"),
        (true, None) => "Debug cargo test".to_owned(),
        (false, Some(p)) => format!("Debug cargo run ({p})"),
        (false, None) => "Debug cargo run".to_owned(),
    };
    LaunchConfiguration {
        name,
        r#type: "lldb".to_owned(),
        request: LaunchRequestKind::Launch,
        args,
        cwd: Some(workspace_root.to_string_lossy().into_owned()),
        cargo: Some(CargoLaunchSpec {
            args: cargo_args,
            package: pkg.clone(),
            bin: if is_test { None } else { pkg },
            test: if is_test {
                Some(trimmed_test.unwrap_or_else(|| "unit".to_owned()))
            } else {
                None
            },
        }),
        ..LaunchConfiguration::default()
    }
}

/// Dispatches any [`crate::models::ZeroConfigLaunchRequest`] through `dc-debug`'s Single Source of Truth.
pub fn build_zero_config_launch(
    req: &crate::models::ZeroConfigLaunchRequest,
) -> DcResult<LaunchConfiguration> {
    match req {
        crate::models::ZeroConfigLaunchRequest::File {
            workspace_root,
            file_path,
        } => build_zero_config_file_launch(Path::new(workspace_root), Path::new(file_path)),
        crate::models::ZeroConfigLaunchRequest::NpmScript {
            workspace_root,
            script_name,
            package_manager,
        } => {
            let root = Path::new(workspace_root);
            let pm = package_manager
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| detect_workspace_package_manager(root));
            Ok(build_zero_config_npm_script_launch(root, script_name, pm))
        }
        crate::models::ZeroConfigLaunchRequest::Test {
            workspace_root,
            file_path,
            test_name,
            runner_hint,
        } => build_zero_config_test_launch(
            Path::new(workspace_root),
            Path::new(file_path),
            test_name.as_deref(),
            runner_hint.as_deref(),
        ),
        crate::models::ZeroConfigLaunchRequest::Cargo {
            workspace_root,
            mode,
            package_name,
            test_name,
        } => Ok(build_zero_config_cargo_launch(
            Path::new(workspace_root),
            mode,
            package_name.as_deref(),
            test_name.as_deref(),
        )),
    }
}

/// Generates a zero-configuration [`LaunchConfiguration`] for debugging a `package.json` script.
pub fn build_zero_config_npm_script_launch(
    package_dir: &Path,
    script_name: &str,
    package_manager: &str,
) -> LaunchConfiguration {
    let pm = if package_manager.trim().is_empty() {
        "npm"
    } else {
        package_manager.trim()
    };
    LaunchConfiguration {
        name: format!("Debug script: {script_name}"),
        r#type: "pwa-node".to_owned(),
        request: LaunchRequestKind::Launch,
        runtime_executable: Some(pm.to_owned()),
        runtime_args: vec!["run".to_owned(), script_name.to_owned()],
        cwd: Some(package_dir.to_string_lossy().into_owned()),
        source_maps: Some(true),
        console: Some("integratedTerminal".to_owned()),
        extra: BTreeMap::from([
            ("autoAttachChildProcesses".to_owned(), json!(true)),
            (
                "skipFiles".to_owned(),
                json!(["<node_internals>/**", "**/node_modules/**"]),
            ),
        ]),
        ..LaunchConfiguration::default()
    }
}

/// Generates a zero-configuration [`LaunchConfiguration`] for debugging a test file or single test.
pub fn build_zero_config_test_launch(
    workspace_root: &Path,
    file_path: &Path,
    test_name: Option<&str>,
    runner_hint: Option<&str>,
) -> DcResult<LaunchConfiguration> {
    let ext = file_path
        .extension()
        .and_then(OsStr::to_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    let runner = runner_hint.unwrap_or_default().to_ascii_lowercase();
    let label = test_name.unwrap_or_else(|| {
        file_path
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or("test")
    });

    if runner == "cargo" || ext == "rs" {
        let pkg = find_nearest_cargo_package(file_path, workspace_root)
            .or_else(|| read_cargo_package_name(workspace_root));
        let mut cargo_args = vec!["test".to_owned(), "--no-run".to_owned()];
        if let Some(ref p) = pkg {
            cargo_args.push("--package".to_owned());
            cargo_args.push(p.clone());
        }
        let mut test_args = Vec::new();
        if let Some(name) = test_name.filter(|s| !s.trim().is_empty()) {
            test_args.push(name.to_owned());
            test_args.push("--exact".to_owned());
            test_args.push("--nocapture".to_owned());
        }
        return Ok(LaunchConfiguration {
            name: format!("Debug Cargo Test: {label}"),
            r#type: "lldb".to_owned(),
            request: LaunchRequestKind::Launch,
            args: test_args,
            cwd: Some(workspace_root.to_string_lossy().into_owned()),
            cargo: Some(CargoLaunchSpec {
                args: cargo_args,
                package: pkg,
                bin: None,
                test: Some(label.to_owned()),
            }),
            ..LaunchConfiguration::default()
        });
    }

    if runner == "pytest" || ext == "py" {
        let mut args = vec![file_path.to_string_lossy().into_owned()];
        if let Some(name) = test_name.filter(|s| !s.trim().is_empty()) {
            args.push("-k".to_owned());
            args.push(name.to_owned());
        }
        return Ok(LaunchConfiguration {
            name: format!("Debug Pytest: {label}"),
            r#type: "debugpy".to_owned(),
            request: LaunchRequestKind::Launch,
            args,
            cwd: Some(workspace_root.to_string_lossy().into_owned()),
            console: Some("integratedTerminal".to_owned()),
            extra: BTreeMap::from([
                ("module".to_owned(), json!("pytest")),
                ("justMyCode".to_owned(), json!(true)),
            ]),
            ..LaunchConfiguration::default()
        });
    }

    if runner == "go" || ext == "go" {
        let pkg_dir = file_path.parent().unwrap_or(workspace_root);
        let mut args = Vec::new();
        if let Some(name) = test_name.filter(|s| !s.trim().is_empty()) {
            args.push("-test.run".to_owned());
            args.push(format!("^{name}$"));
        }
        return Ok(LaunchConfiguration {
            name: format!("Debug Go Test: {label}"),
            r#type: "go".to_owned(),
            request: LaunchRequestKind::Launch,
            program: Some(pkg_dir.to_string_lossy().into_owned()),
            args,
            cwd: Some(workspace_root.to_string_lossy().into_owned()),
            extra: BTreeMap::from([("mode".to_owned(), json!("test"))]),
            ..LaunchConfiguration::default()
        });
    }

    // Default JS/TS test runner: Vitest (or Jest when requested).
    let relative = file_path
        .strip_prefix(workspace_root)
        .unwrap_or(file_path)
        .to_string_lossy()
        .into_owned();
    let pm = if workspace_root.join("pnpm-lock.yaml").is_file() {
        "pnpm"
    } else {
        "npx"
    };
    let mut runtime_args = if pm == "pnpm" {
        vec!["exec".to_owned()]
    } else {
        Vec::new()
    };
    if runner == "jest" {
        runtime_args.push("jest".to_owned());
        runtime_args.push("--runInBand".to_owned());
        runtime_args.push(relative);
    } else {
        runtime_args.push("vitest".to_owned());
        runtime_args.push("run".to_owned());
        runtime_args.push(relative);
    }
    if let Some(name) = test_name.filter(|s| !s.trim().is_empty()) {
        runtime_args.push("-t".to_owned());
        runtime_args.push(name.to_owned());
    }

    Ok(LaunchConfiguration {
        name: format!("Debug Test: {label}"),
        r#type: "pwa-node".to_owned(),
        request: LaunchRequestKind::Launch,
        runtime_executable: Some(pm.to_owned()),
        runtime_args,
        cwd: Some(workspace_root.to_string_lossy().into_owned()),
        source_maps: Some(true),
        console: Some("integratedTerminal".to_owned()),
        extra: BTreeMap::from([
            ("autoAttachChildProcesses".to_owned(), json!(true)),
            (
                "skipFiles".to_owned(),
                json!(["<node_internals>/**", "**/node_modules/**"]),
            ),
        ]),
        ..LaunchConfiguration::default()
    })
}

fn find_nearest_cargo_package(file_path: &Path, workspace_root: &Path) -> Option<String> {
    let mut cursor = file_path.parent()?;
    loop {
        if let Some(name) = read_cargo_package_name(cursor) {
            return Some(name);
        }
        if cursor == workspace_root {
            break;
        }
        cursor = cursor.parent()?;
    }
    None
}

/// Runs `cargo <spec.args> --message-format=json` in `cwd` and extracts the compiled executable path.
pub async fn resolve_cargo_launch_executable(
    workspace_root: &Path,
    cargo_spec: &CargoLaunchSpec,
    cwd: Option<&Path>,
) -> DcResult<PathBuf> {
    let mut args = if cargo_spec.args.is_empty() {
        vec!["build".to_owned()]
    } else {
        cargo_spec.args.clone()
    };
    if !args.iter().any(|a| a.starts_with("--message-format")) {
        args.push("--message-format=json".to_owned());
    }

    let workdir = cwd.unwrap_or(workspace_root);
    let output = tokio::process::Command::new("cargo")
        .args(&args)
        .current_dir(workdir)
        .output()
        .await
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("failed to invoke 'cargo' for debug build: {err}"),
            )
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(DcError::new(
            DcErrorCode::Internal,
            format!(
                "cargo build failed with status {}: {}",
                output.status,
                stderr.trim()
            ),
        ));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let preferred = cargo_spec.bin.as_deref().or(cargo_spec.package.as_deref());
    parse_cargo_artifact_executable(&stdout, preferred).ok_or_else(|| {
        DcError::new(
            DcErrorCode::NotFound,
            "cargo succeeded but produced no debuggable executable artifact".to_owned(),
        )
    })
}

/// Generates a full [`LaunchConfigFile`] with workspace-tailored presets.
pub fn generate_launch_config_file(workspace_root: &Path) -> LaunchConfigFile {
    LaunchConfigFile {
        version: "0.2.0".to_owned(),
        configurations: default_launch_presets(workspace_root),
        compounds: Vec::new(),
    }
}

/// Parses JSON lines produced by `cargo build --message-format=json` or
/// `cargo test --no-run --message-format=json` and returns the compiled executable path.
pub fn parse_cargo_artifact_executable(
    cargo_json_output: &str,
    preferred_target: Option<&str>,
) -> Option<PathBuf> {
    let mut fallback: Option<PathBuf> = None;

    for line in cargo_json_output.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if val.get("reason").and_then(Value::as_str) != Some("compiler-artifact") {
            continue;
        }
        let Some(executable) = val.get("executable").and_then(Value::as_str) else {
            continue;
        };
        if executable.is_empty() {
            continue;
        }
        let target_name = val
            .get("target")
            .and_then(|t| t.get("name"))
            .and_then(Value::as_str);

        if let Some(wanted) = preferred_target {
            if target_name == Some(wanted) {
                return Some(PathBuf::from(executable));
            }
            if fallback.is_none() {
                fallback = Some(PathBuf::from(executable));
            }
        } else {
            return Some(PathBuf::from(executable));
        }
    }

    fallback
}

// ---------------------------------------------------------------------------
// Cross-platform debug adapter discovery
// ---------------------------------------------------------------------------

#[cfg(unix)]
fn resolve_executable_in_dir(dir: &Path, binary: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;

    let candidate = dir.join(binary);
    let metadata = std::fs::metadata(&candidate).ok()?;
    if metadata.is_file() && (metadata.permissions().mode() & 0o111 != 0) {
        Some(candidate)
    } else {
        None
    }
}

#[cfg(windows)]
fn resolve_executable_in_dir(dir: &Path, binary: &str) -> Option<PathBuf> {
    const EXTENSIONS: &[&str] = &[".exe", ".cmd", ".bat", ""];
    for ext in EXTENSIONS {
        let candidate = dir.join(format!("{binary}{ext}"));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(not(any(unix, windows)))]
fn resolve_executable_in_dir(dir: &Path, binary: &str) -> Option<PathBuf> {
    let candidate = dir.join(binary);
    if candidate.is_file() {
        Some(candidate)
    } else {
        None
    }
}

/// Searches `path_env` for an executable matching `binary`.
pub fn find_executable_in_path(path_env: &OsStr, binary: &str) -> Option<PathBuf> {
    for dir in std::env::split_paths(path_env) {
        if let Some(found) = resolve_executable_in_dir(&dir, binary) {
            return Some(found);
        }
    }
    None
}

fn user_home_dir() -> Option<PathBuf> {
    #[cfg(unix)]
    let home = std::env::var_os("HOME");
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    #[cfg(not(any(unix, windows)))]
    let home: Option<std::ffi::OsString> = None;

    home.map(PathBuf::from)
}

/// Returns standard editor extension directories on the host (`~/.vscode/extensions`,
/// `~/.antigravity/extensions`, `~/.cursor/extensions`).
pub fn default_extension_search_dirs() -> Vec<PathBuf> {
    let Some(home) = user_home_dir() else {
        return Vec::new();
    };
    vec![
        home.join(".vscode").join("extensions"),
        home.join(".antigravity").join("extensions"),
        home.join(".cursor").join("extensions"),
    ]
}

fn find_codelldb_in_extensions(extensions_dirs: &[PathBuf]) -> Option<PathBuf> {
    let mut matches: Vec<PathBuf> = Vec::new();
    for dir in extensions_dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name();
            if name
                .to_str()
                .is_some_and(|s| s.starts_with("vadimcn.vscode-lldb-"))
            {
                let adapter_dir = entry.path().join("adapter");
                if let Some(bin) = resolve_executable_in_dir(&adapter_dir, "codelldb") {
                    matches.push(bin);
                }
            }
        }
    }
    matches.sort();
    matches.pop()
}

fn find_js_debug_in_extensions(extensions_dirs: &[PathBuf]) -> Option<PathBuf> {
    let mut matches: Vec<PathBuf> = Vec::new();
    for dir in extensions_dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name();
            if name
                .to_str()
                .is_some_and(|s| s.starts_with("ms-vscode.js-debug-"))
            {
                let server = entry.path().join("src").join("dapDebugServer.js");
                if server.is_file() {
                    matches.push(server);
                }
            }
        }
    }
    matches.sort();
    matches.pop()
}

fn find_debugpy_bundled_libs_in_extensions(extensions_dirs: &[PathBuf]) -> Option<PathBuf> {
    let mut matches: Vec<PathBuf> = Vec::new();
    for dir in extensions_dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name();
            if name
                .to_str()
                .is_some_and(|s| s.starts_with("ms-python.debugpy-"))
            {
                let libs = entry.path().join("bundled").join("libs");
                if libs
                    .join("debugpy")
                    .join("adapter")
                    .join("__main__.py")
                    .is_file()
                {
                    matches.push(libs);
                }
            }
        }
    }
    matches.sort();
    matches.pop()
}

fn find_workspace_venv_python(workspace_root: &Path) -> Option<PathBuf> {
    for venv in [".venv", "venv"] {
        #[cfg(windows)]
        let candidate = workspace_root.join(venv).join("Scripts").join("python.exe");
        #[cfg(not(windows))]
        let candidate = workspace_root.join(venv).join("bin").join("python");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn probe_python_has_debugpy(python_exe: &Path) -> bool {
    std::process::Command::new(python_exe)
        .args([
            "-c",
            "import importlib.util; print('dc-debugpy-ok' if importlib.util.find_spec('debugpy') else '')",
        ])
        .output()
        .ok()
        .is_some_and(|out| {
            out.status.success()
                && String::from_utf8_lossy(&out.stdout).contains("dc-debugpy-ok")
        })
}

#[cfg(target_os = "macos")]
fn find_macos_xcode_lldb_dap() -> Option<PathBuf> {
    for fixed in [
        "/Applications/Xcode.app/Contents/Developer/usr/bin/lldb-dap",
        "/Library/Developer/CommandLineTools/usr/bin/lldb-dap",
    ] {
        let candidate = PathBuf::from(fixed);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let output = std::process::Command::new("xcrun")
        .args(["--find", "lldb-dap"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let found = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    if found.is_file() { Some(found) } else { None }
}

#[cfg(not(target_os = "macos"))]
fn find_macos_xcode_lldb_dap() -> Option<PathBuf> {
    None
}

fn find_host_go_bin_dlv() -> Option<PathBuf> {
    if let Some(gopath) = std::env::var_os("GOPATH") {
        for dir in std::env::split_paths(&gopath) {
            if let Some(found) = resolve_executable_in_dir(&dir.join("bin"), "dlv") {
                return Some(found);
            }
        }
    }
    if let Some(home) = user_home_dir()
        && let Some(found) = resolve_executable_in_dir(&home.join("go").join("bin"), "dlv")
    {
        return Some(found);
    }
    None
}

/// Discovers available debug adapters across the IDE-managed adapters directory,
/// workspace `node_modules/.bin`, system `PATH`, Xcode toolchain (macOS), and editor extensions.
pub fn detect_debug_adapters(workspace_root: &Path) -> Vec<DetectedDebugAdapter> {
    detect_debug_adapters_with_adapters_dir(workspace_root, None)
}

/// Discovers available debug adapters including IDE-managed installations under `adapters_dir`.
pub fn detect_debug_adapters_with_adapters_dir(
    workspace_root: &Path,
    adapters_dir: Option<&Path>,
) -> Vec<DetectedDebugAdapter> {
    let path_env = std::env::var_os("PATH");
    let ext_dirs = default_extension_search_dirs();
    detect_debug_adapters_internal(
        workspace_root,
        adapters_dir,
        path_env.as_deref(),
        &ext_dirs,
        true,
    )
}

/// Deterministic variant of [`detect_debug_adapters`] taking explicit `PATH` and VS Code extension
/// directory values for cross-platform unit testing without mutating global environment variables.
pub fn detect_debug_adapters_with_env(
    workspace_root: &Path,
    path_env: Option<&OsStr>,
    vscode_extensions_dir: Option<&Path>,
) -> Vec<DetectedDebugAdapter> {
    let ext_dirs: Vec<PathBuf> = vscode_extensions_dir
        .into_iter()
        .map(Path::to_path_buf)
        .collect();
    detect_debug_adapters_internal(workspace_root, None, path_env, &ext_dirs, false)
}

/// Deterministic discovery taking explicit IDE `adapters_dir`, `PATH`, and extension search directories.
pub fn detect_debug_adapters_in_dirs(
    workspace_root: &Path,
    adapters_dir: Option<&Path>,
    path_env: Option<&OsStr>,
    extension_dirs: &[PathBuf],
) -> Vec<DetectedDebugAdapter> {
    detect_debug_adapters_internal(workspace_root, adapters_dir, path_env, extension_dirs, true)
}

fn detect_debug_adapters_internal(
    workspace_root: &Path,
    adapters_dir: Option<&Path>,
    path_env: Option<&OsStr>,
    extension_dirs: &[PathBuf],
    allow_host_probes: bool,
) -> Vec<DetectedDebugAdapter> {
    let mut adapters = Vec::new();
    let local_bin = workspace_root.join("node_modules").join(".bin");
    let node_bin = path_env.and_then(|p| find_executable_in_path(p, "node"));
    let python_bin = find_workspace_venv_python(workspace_root).or_else(|| {
        path_env.and_then(|p| {
            find_executable_in_path(p, "python3").or_else(|| find_executable_in_path(p, "python"))
        })
    });

    // 1. JavaScript / TypeScript + Browser (`vscode-js-debug`, TCP DAP server).
    // Never fall back to `node --inspect-brk=0`, which speaks CDP/WebSocket, not DAP.
    let mut js_debug_resolved: Option<DetectedDebugAdapter> = None;

    if let (Some(node_exe), Some(managed)) = (
        node_bin.as_ref(),
        adapters_dir.and_then(|d| find_ide_managed_adapter(d, "vscode-js-debug")),
    ) {
        js_debug_resolved = Some(DetectedDebugAdapter {
            kind: DebugAdapterKind::Node,
            name: format!("vscode-js-debug v{} (IDE Registry)", managed.version),
            command: node_exe.clone(),
            args: vec![
                managed.entrypoint.to_string_lossy().into_owned(),
                "0".to_owned(),
                "127.0.0.1".to_owned(),
            ],
            source: AdapterDiscoverySource::IdeManaged,
            transport: AdapterTransportKind::TcpServer,
            env: BTreeMap::new(),
            available: true,
            adapter_id: Some("vscode-js-debug".to_owned()),
            version: Some(managed.version),
            description: Some(
                "IDE-managed vscode-js-debug TCP DAP server for Node.js, TypeScript, and Browser."
                    .to_owned(),
            ),
        });
    } else if let Some(js_debug) = resolve_executable_in_dir(&local_bin, "js-debug-dap")
        .or_else(|| resolve_executable_in_dir(&local_bin, "js-debug-adapter"))
    {
        js_debug_resolved = Some(DetectedDebugAdapter {
            kind: DebugAdapterKind::Node,
            name: "js-debug-dap (workspace)".to_owned(),
            command: js_debug,
            args: vec!["0".to_owned(), "127.0.0.1".to_owned()],
            source: AdapterDiscoverySource::WorkspaceNodeModules,
            transport: AdapterTransportKind::TcpServer,
            env: BTreeMap::new(),
            available: true,
            adapter_id: Some("vscode-js-debug".to_owned()),
            version: None,
            description: Some("Workspace-local JavaScript/TypeScript TCP DAP server".to_owned()),
        });
    } else if let Some(js_debug) = path_env.and_then(|p| {
        find_executable_in_path(p, "js-debug-dap")
            .or_else(|| find_executable_in_path(p, "js-debug-adapter"))
    }) {
        js_debug_resolved = Some(DetectedDebugAdapter {
            kind: DebugAdapterKind::Node,
            name: "js-debug-dap".to_owned(),
            command: js_debug,
            args: vec!["0".to_owned(), "127.0.0.1".to_owned()],
            source: AdapterDiscoverySource::SystemPath,
            transport: AdapterTransportKind::TcpServer,
            env: BTreeMap::new(),
            available: true,
            adapter_id: Some("vscode-js-debug".to_owned()),
            version: None,
            description: Some("System JavaScript/TypeScript TCP DAP server via PATH".to_owned()),
        });
    } else if let (Some(node_exe), Some(dap_server_js)) = (
        node_bin.as_ref(),
        find_js_debug_in_extensions(extension_dirs),
    ) {
        js_debug_resolved = Some(DetectedDebugAdapter {
            kind: DebugAdapterKind::Node,
            name: "vscode-js-debug (editor extension)".to_owned(),
            command: node_exe.clone(),
            args: vec![
                dap_server_js.to_string_lossy().into_owned(),
                "0".to_owned(),
                "127.0.0.1".to_owned(),
            ],
            source: AdapterDiscoverySource::VsCodeExtension,
            transport: AdapterTransportKind::TcpServer,
            env: BTreeMap::new(),
            available: true,
            adapter_id: Some("vscode-js-debug".to_owned()),
            version: None,
            description: Some(
                "JavaScript/TypeScript TCP DAP server from editor extensions (ms-vscode.js-debug)"
                    .to_owned(),
            ),
        });
    }

    if let Some(node_adapter) = js_debug_resolved {
        let mut browser_adapter = node_adapter.clone();
        browser_adapter.kind = DebugAdapterKind::Browser;
        browser_adapter.name = format!("{} (Chrome / Edge)", node_adapter.name);
        adapters.push(node_adapter);
        adapters.push(browser_adapter);
    } else {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::Node,
            name: "vscode-js-debug (not installed)".to_owned(),
            command: node_bin.unwrap_or_else(|| PathBuf::from("js-debug-dap")),
            args: Vec::new(),
            source: AdapterDiscoverySource::SystemPath,
            transport: AdapterTransportKind::TcpServer,
            env: BTreeMap::new(),
            available: false,
            adapter_id: Some("vscode-js-debug".to_owned()),
            version: None,
            description: Some(
                "Install 'vscode-js-debug' via the Debug Adapter Registry for JS/TS/Node/Browser debugging."
                    .to_owned(),
            ),
        });
    }

    // 2. Python (`debugpy`, stdio DAP adapter)
    if let (Some(py_exe), Some(managed)) = (
        python_bin.as_ref(),
        adapters_dir.and_then(|d| find_ide_managed_adapter(d, "debugpy")),
    ) {
        let mut env = BTreeMap::new();
        env.insert(
            "PYTHONPATH".to_owned(),
            managed.install_dir.to_string_lossy().into_owned(),
        );
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::Python,
            name: format!("debugpy v{} (IDE Registry)", managed.version),
            command: py_exe.clone(),
            args: vec!["-m".to_owned(), "debugpy.adapter".to_owned()],
            source: AdapterDiscoverySource::IdeManaged,
            transport: AdapterTransportKind::Stdio,
            env,
            available: true,
            adapter_id: Some("debugpy".to_owned()),
            version: Some(managed.version),
            description: Some("IDE-managed Python debugpy DAP adapter".to_owned()),
        });
    } else if let (Some(py_exe), Some(bundled_libs)) = (
        python_bin.as_ref(),
        find_debugpy_bundled_libs_in_extensions(extension_dirs),
    ) {
        let mut env = BTreeMap::new();
        env.insert(
            "PYTHONPATH".to_owned(),
            bundled_libs.to_string_lossy().into_owned(),
        );
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::Python,
            name: "debugpy (editor extension)".to_owned(),
            command: py_exe.clone(),
            args: vec!["-m".to_owned(), "debugpy.adapter".to_owned()],
            source: AdapterDiscoverySource::VsCodeExtension,
            transport: AdapterTransportKind::Stdio,
            env,
            available: true,
            adapter_id: Some("debugpy".to_owned()),
            version: None,
            description: Some(
                "Python debugpy DAP adapter bundled in ms-python.debugpy extension".to_owned(),
            ),
        });
    } else if let Some(py_exe) = python_bin.as_ref()
        && allow_host_probes
        && probe_python_has_debugpy(py_exe)
    {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::Python,
            name: "debugpy (Python environment)".to_owned(),
            command: py_exe.clone(),
            args: vec!["-m".to_owned(), "debugpy.adapter".to_owned()],
            source: AdapterDiscoverySource::SystemPath,
            transport: AdapterTransportKind::Stdio,
            env: BTreeMap::new(),
            available: true,
            adapter_id: Some("debugpy".to_owned()),
            version: None,
            description: Some(
                "Python debugpy module installed in active Python runtime".to_owned(),
            ),
        });
    }

    // 3. CodeLLDB (Rust / C / C++, TCP DAP server with `--port 0`)
    if let Some(managed) = adapters_dir.and_then(|d| find_ide_managed_adapter(d, "codelldb")) {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::CodeLldb,
            name: format!("CodeLLDB v{} (IDE Registry)", managed.version),
            command: managed.entrypoint,
            args: vec!["--port".to_owned(), "0".to_owned()],
            source: AdapterDiscoverySource::IdeManaged,
            transport: AdapterTransportKind::TcpServer,
            env: BTreeMap::new(),
            available: true,
            adapter_id: Some("codelldb".to_owned()),
            version: Some(managed.version),
            description: Some("IDE-managed CodeLLDB TCP DAP server".to_owned()),
        });
    } else if let Some(codelldb) = path_env.and_then(|p| find_executable_in_path(p, "codelldb")) {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::CodeLldb,
            name: "CodeLLDB".to_owned(),
            command: codelldb,
            args: vec!["--port".to_owned(), "0".to_owned()],
            source: AdapterDiscoverySource::SystemPath,
            transport: AdapterTransportKind::TcpServer,
            env: BTreeMap::new(),
            available: true,
            adapter_id: Some("codelldb".to_owned()),
            version: None,
            description: Some("Native Rust/LLVM debug adapter via PATH".to_owned()),
        });
    } else if let Some(codelldb) = find_codelldb_in_extensions(extension_dirs) {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::CodeLldb,
            name: "CodeLLDB (editor extension)".to_owned(),
            command: codelldb,
            args: vec!["--port".to_owned(), "0".to_owned()],
            source: AdapterDiscoverySource::VsCodeExtension,
            transport: AdapterTransportKind::TcpServer,
            env: BTreeMap::new(),
            available: true,
            adapter_id: Some("codelldb".to_owned()),
            version: None,
            description: Some("Native Rust/LLVM debug adapter from editor extensions".to_owned()),
        });
    }

    // 4. LLVM lldb-dap (PATH or macOS Xcode toolchain, stdio)
    if let Some(lldb_dap) = path_env.and_then(|p| {
        find_executable_in_path(p, "lldb-dap").or_else(|| find_executable_in_path(p, "lldb-vscode"))
    }) {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::LldbDap,
            name: "LLDB-DAP".to_owned(),
            command: lldb_dap,
            args: Vec::new(),
            source: AdapterDiscoverySource::SystemPath,
            transport: AdapterTransportKind::Stdio,
            env: BTreeMap::new(),
            available: true,
            adapter_id: Some("lldb-dap".to_owned()),
            version: None,
            description: Some("LLVM native DAP server via PATH".to_owned()),
        });
    } else if allow_host_probes && let Some(xcode_lldb) = find_macos_xcode_lldb_dap() {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::LldbDap,
            name: "LLDB-DAP (Xcode Toolchain)".to_owned(),
            command: xcode_lldb,
            args: Vec::new(),
            source: AdapterDiscoverySource::XcodeToolchain,
            transport: AdapterTransportKind::Stdio,
            env: BTreeMap::new(),
            available: true,
            adapter_id: Some("lldb-dap".to_owned()),
            version: None,
            description: Some("LLVM native DAP server from macOS Xcode toolchain".to_owned()),
        });
    }

    // 5. GNU GDB with native DAP interpreter (GDB 14+, stdio)
    if let Some(gdb) = path_env.and_then(|p| find_executable_in_path(p, "gdb")) {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::Gdb,
            name: "GDB (--interpreter=dap)".to_owned(),
            command: gdb,
            args: vec!["--interpreter=dap".to_owned()],
            source: AdapterDiscoverySource::SystemPath,
            transport: AdapterTransportKind::Stdio,
            env: BTreeMap::new(),
            available: true,
            adapter_id: None,
            version: None,
            description: Some("GNU Debugger DAP mode".to_owned()),
        });
    }

    // 6. Go Delve (`dlv dap --listen=127.0.0.1:0`, TCP DAP server)
    if let Some(managed) = adapters_dir.and_then(|d| find_ide_managed_adapter(d, "delve")) {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::Go,
            name: format!("Delve v{} (IDE Registry)", managed.version),
            command: managed.entrypoint,
            args: vec!["dap".to_owned(), "--listen=127.0.0.1:0".to_owned()],
            source: AdapterDiscoverySource::IdeManaged,
            transport: AdapterTransportKind::TcpServer,
            env: BTreeMap::new(),
            available: true,
            adapter_id: Some("delve".to_owned()),
            version: Some(managed.version),
            description: Some("IDE-managed Go Delve DAP server".to_owned()),
        });
    } else if let Some(dlv) = path_env
        .and_then(|p| find_executable_in_path(p, "dlv"))
        .or_else(|| {
            if allow_host_probes {
                find_host_go_bin_dlv()
            } else {
                None
            }
        })
    {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::Go,
            name: "Delve (dlv dap)".to_owned(),
            command: dlv,
            args: vec!["dap".to_owned(), "--listen=127.0.0.1:0".to_owned()],
            source: AdapterDiscoverySource::SystemPath,
            transport: AdapterTransportKind::TcpServer,
            env: BTreeMap::new(),
            available: true,
            adapter_id: Some("delve".to_owned()),
            version: None,
            description: Some("Go Delve native DAP server".to_owned()),
        });
    }

    // 7. Java Debug Server (`com.microsoft.java.debug.plugin-*.jar` for jdtls)
    if let Some(jar) = resolve_java_debug_plugin_jar(adapters_dir, extension_dirs) {
        let java_bin = path_env.and_then(|p| find_executable_in_path(p, "java"));
        let source = if adapters_dir
            .and_then(|d| find_ide_managed_adapter(d, "java-debug"))
            .is_some()
        {
            AdapterDiscoverySource::IdeManaged
        } else {
            AdapterDiscoverySource::VsCodeExtension
        };
        let version = adapters_dir
            .and_then(|d| find_ide_managed_adapter(d, "java-debug"))
            .map(|m| m.version);
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::Java,
            name: "Java Debug Server (jdtls bundle)".to_owned(),
            command: java_bin.clone().unwrap_or_else(|| PathBuf::from("java")),
            args: vec![jar.to_string_lossy().into_owned()],
            source,
            transport: AdapterTransportKind::TcpAttach,
            env: BTreeMap::new(),
            available: java_bin.is_some(),
            adapter_id: Some("java-debug".to_owned()),
            version,
            description: Some("Java Debug Server OSGi bundle JAR for Eclipse jdtls".to_owned()),
        });
    }

    adapters
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn strips_jsonc_comments_and_trailing_commas_while_preserving_urls() {
        let raw = r#"{
            // Top-level comment
            "version": "0.2.0",
            /* Multi-line
               block comment */
            "configurations": [
                {
                    "name": "Dev Server", // inline comment
                    "type": "chrome",
                    "request": "launch",
                    "url": "http://localhost:1460/*keep*/",
                    "args": ["--headless",],
                },
            ],
        }"#;

        let parsed = parse_launch_json(raw).expect("parse JSONC launch.json");
        assert_eq!(parsed.version, "0.2.0");
        assert_eq!(parsed.configurations.len(), 1);
        assert_eq!(parsed.configurations[0].name, "Dev Server");
        assert_eq!(
            parsed.configurations[0].extra.get("url"),
            Some(&json!("http://localhost:1460/*keep*/"))
        );
        assert_eq!(parsed.configurations[0].args, vec!["--headless"]);

        // Escaped quotes inside string literal containing comment tokens
        let escaped = r#"{"version":"0.2.0","configurations":[{"name":"Escaped \"// not a comment\"","type":"node","request":"launch"}]}"#;
        let parsed_escaped = parse_launch_json(escaped).expect("parse escaped string");
        assert_eq!(
            parsed_escaped.configurations[0].name,
            "Escaped \"// not a comment\""
        );
    }

    #[test]
    fn expands_workspace_file_and_env_variables() {
        let root = PathBuf::from("/workspace/dev-commander");
        let file = root.join("src").join("checkout.ts");
        let ctx = VariableExpansionContext {
            workspace_folder: root.clone(),
            file: Some(file.clone()),
            env: BTreeMap::from([("API_TOKEN".to_owned(), "secret-42".to_owned())]),
            fallback_process_env: false,
        };

        let mut cfg = generate_launch_preset(LaunchPresetKind::Node, None);
        cfg.args = vec![
            "--file=${fileBasename}".to_owned(),
            "--stem=${fileBasenameNoExtension}".to_owned(),
            "--token=${env:API_TOKEN}".to_owned(),
            "--missing=${env:NOT_SET}".to_owned(),
            "--keep=${unknownPlaceholder}".to_owned(),
        ];

        let expanded = expand_launch_configuration(&cfg, &ctx);
        assert_eq!(
            expanded.program.as_deref(),
            Some(file.to_string_lossy().as_ref())
        );
        assert_eq!(
            expanded.cwd.as_deref(),
            Some(root.to_string_lossy().as_ref())
        );
        assert_eq!(expanded.args[0], "--file=checkout.ts");
        assert_eq!(expanded.args[1], "--stem=checkout");
        assert_eq!(expanded.args[2], "--token=secret-42");
        assert_eq!(expanded.args[3], "--missing=");
        assert_eq!(expanded.args[4], "--keep=${unknownPlaceholder}");
    }

    #[test]
    fn loads_and_merges_dev_commander_and_vscode_launch_files() {
        let temp = TempDir::new().expect("temp dir");
        let root = temp.path();

        let vscode_dir = root.join(".vscode");
        std::fs::create_dir_all(&vscode_dir).expect("create .vscode");
        std::fs::write(
            vscode_dir.join("launch.json"),
            r#"{
                // Existing VS Code launch file
                "version": "0.2.0",
                "configurations": [
                    { "name": "Shared Name", "type": "node", "request": "launch", "program": "old.js" },
                    { "name": "VS Code Only", "type": "lldb", "request": "launch", "program": "target/debug/app" },
                ]
            }"#,
        )
        .expect("write .vscode/launch.json");

        let dc_file = LaunchConfigFile {
            version: "0.2.0".to_owned(),
            configurations: vec![LaunchConfiguration {
                name: "Shared Name".to_owned(),
                r#type: "pwa-node".to_owned(),
                request: LaunchRequestKind::Launch,
                program: Some("new.ts".to_owned()),
                ..LaunchConfiguration::default()
            }],
            compounds: Vec::new(),
        };
        save_dev_commander_launch_config(root, &dc_file).expect("save .dev-commander/launch.json");

        let loaded = load_workspace_launch_configs(root).expect("load workspace launch configs");
        assert_eq!(loaded.entries.len(), 2);
        assert_eq!(loaded.entries[0].config.name, "Shared Name");
        assert_eq!(loaded.entries[0].config.program.as_deref(), Some("new.ts"));
        assert_eq!(loaded.entries[0].source, LaunchConfigSource::DevCommander);

        assert_eq!(loaded.entries[1].config.name, "VS Code Only");
        assert_eq!(loaded.entries[1].source, LaunchConfigSource::VsCode);
    }

    #[test]
    fn generates_workspace_tailored_presets_for_node_and_cargo() {
        let temp = TempDir::new().expect("temp dir");
        let root = temp.path();
        std::fs::write(root.join("package.json"), r#"{"name":"demo"}"#).expect("package.json");
        std::fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"my-cli\"\nversion = \"0.1.0\"\n",
        )
        .expect("Cargo.toml");

        let presets = default_launch_presets(root);
        let names: Vec<&str> = presets.iter().map(|c| c.name.as_str()).collect();
        assert!(names.iter().any(|n| n.contains("Node")));
        assert!(names.iter().any(|n| n.contains("Vitest")));
        assert!(names.iter().any(|n| n.contains("Attach")));
        assert!(names.iter().any(|n| n.contains("Cargo Binary (my-cli)")));
        assert!(names.iter().any(|n| n.contains("Cargo Tests (my-cli)")));
        assert!(
            !names.iter().any(|n| n.contains("Mock")),
            "desktop presets must not advertise Mock DAP"
        );
    }

    #[test]
    fn extracts_cargo_artifact_executable_from_json_stream() {
        let output = r#"
{"reason":"compiler-message","message":{"rendered":"warning"}}
{"reason":"compiler-artifact","target":{"name":"dc-debug"},"executable":"/tmp/target/debug/deps/dc_debug-abc123"}
{"reason":"compiler-artifact","target":{"name":"other"},"executable":"/tmp/target/debug/deps/other-def456"}
"#;
        let bin = parse_cargo_artifact_executable(output, Some("dc-debug"))
            .expect("should find dc-debug executable");
        assert_eq!(bin, PathBuf::from("/tmp/target/debug/deps/dc_debug-abc123"));
    }

    #[cfg(unix)]
    fn create_fake_executable(path: &Path) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(path, "#!/bin/sh\nexit 0\n").expect("write script");
        let mut perms = std::fs::metadata(path).expect("metadata").permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(path, perms).expect("chmod");
    }

    #[cfg(windows)]
    fn create_fake_executable(path: &Path) {
        let with_ext = path.with_extension("exe");
        std::fs::write(with_ext, b"fake").expect("write exe");
    }

    #[test]
    fn discovers_adapters_from_path_and_vscode_extensions() {
        let temp = TempDir::new().expect("temp dir");
        let bin_dir = temp.path().join("bin");
        std::fs::create_dir_all(&bin_dir).expect("bin dir");
        create_fake_executable(&bin_dir.join("node"));
        create_fake_executable(&bin_dir.join("python3"));
        create_fake_executable(&bin_dir.join("lldb-dap"));
        create_fake_executable(&bin_dir.join("gdb"));
        create_fake_executable(&bin_dir.join("dlv"));

        let vscode_ext = temp.path().join("vscode-ext");
        let codelldb_dir = vscode_ext
            .join("vadimcn.vscode-lldb-1.10.0")
            .join("adapter");
        std::fs::create_dir_all(&codelldb_dir).expect("codelldb dir");
        create_fake_executable(&codelldb_dir.join("codelldb"));

        let debugpy_dir = vscode_ext
            .join("ms-python.debugpy-2026.6.0")
            .join("bundled")
            .join("libs")
            .join("debugpy")
            .join("adapter");
        std::fs::create_dir_all(&debugpy_dir).expect("debugpy dir");
        std::fs::write(debugpy_dir.join("__main__.py"), "# debugpy").expect("debugpy main");

        let path_env = std::env::join_paths([bin_dir.as_path()]).expect("join PATH");
        let detected = detect_debug_adapters_with_env(
            temp.path(),
            Some(path_env.as_os_str()),
            Some(vscode_ext.as_path()),
        );

        let kinds: Vec<DebugAdapterKind> = detected.iter().map(|a| a.kind).collect();
        assert!(kinds.contains(&DebugAdapterKind::Node));
        assert!(kinds.contains(&DebugAdapterKind::Python));
        assert!(kinds.contains(&DebugAdapterKind::CodeLldb));
        assert!(kinds.contains(&DebugAdapterKind::LldbDap));
        assert!(kinds.contains(&DebugAdapterKind::Gdb));
        assert!(kinds.contains(&DebugAdapterKind::Go));
        assert!(
            !kinds.contains(&DebugAdapterKind::Mock),
            "desktop adapter discovery must not advertise Mock DAP"
        );

        // Node without js-debug-dap MUST NOT fall back to broken `node --inspect-brk=0`
        let node_adapter = detected
            .iter()
            .find(|a| a.kind == DebugAdapterKind::Node)
            .expect("node entry");
        assert!(!node_adapter.available);
        assert!(!node_adapter.args.iter().any(|a| a.contains("inspect-brk")));

        // Installing VS Code ms-vscode.js-debug extension makes Node & Browser TCP DAP available
        let js_debug_dir = vscode_ext.join("ms-vscode.js-debug-1.93.0").join("src");
        std::fs::create_dir_all(&js_debug_dir).expect("js-debug dir");
        std::fs::write(js_debug_dir.join("dapDebugServer.js"), "// dap").expect("dap server");

        let detected_with_ext = detect_debug_adapters_with_env(
            temp.path(),
            Some(path_env.as_os_str()),
            Some(vscode_ext.as_path()),
        );
        let node_ext = detected_with_ext
            .iter()
            .find(|a| a.kind == DebugAdapterKind::Node)
            .expect("node ext entry");
        assert!(node_ext.available);
        assert_eq!(node_ext.transport, AdapterTransportKind::TcpServer);
        assert!(
            node_ext
                .args
                .first()
                .is_some_and(|a| a.ends_with("dapDebugServer.js"))
        );
        assert!(
            detected_with_ext
                .iter()
                .any(|a| a.kind == DebugAdapterKind::Browser && a.available)
        );
    }

    #[test]
    fn builds_zero_config_launches_for_ts_npm_and_tests() {
        let temp = TempDir::new().expect("temp dir");
        std::fs::write(temp.path().join("pnpm-lock.yaml"), "").expect("lockfile");
        let ts_file = temp.path().join("src").join("app.ts");
        let cfg = build_zero_config_file_launch(temp.path(), &ts_file).expect("ts launch");
        assert_eq!(cfg.r#type, "pwa-node");
        assert_eq!(cfg.source_maps, Some(true));

        let npm_cfg = build_zero_config_npm_script_launch(temp.path(), "test:unit", "pnpm");
        assert_eq!(npm_cfg.runtime_executable.as_deref(), Some("pnpm"));
        assert_eq!(npm_cfg.runtime_args, vec!["run", "test:unit"]);

        let test_cfg = build_zero_config_test_launch(
            temp.path(),
            &temp.path().join("src").join("math.spec.ts"),
            Some("adds numbers"),
            Some("vitest"),
        )
        .expect("vitest launch");
        assert_eq!(test_cfg.runtime_executable.as_deref(), Some("pnpm"));
        assert!(test_cfg.runtime_args.contains(&"vitest".to_owned()));
        assert!(test_cfg.runtime_args.contains(&"-t".to_owned()));
        assert!(test_cfg.runtime_args.contains(&"adds numbers".to_owned()));

        // Verify unified ZeroConfigLaunchRequest dispatcher (Single Source of Truth).
        std::fs::write(
            temp.path().join("Cargo.toml"),
            "[package]\nname = \"demo-bin\"\nversion = \"0.1.0\"\n",
        )
        .expect("Cargo.toml");
        let npm_auto =
            build_zero_config_launch(&crate::models::ZeroConfigLaunchRequest::NpmScript {
                workspace_root: temp.path().to_string_lossy().into_owned(),
                script_name: "dev".to_owned(),
                package_manager: None,
            })
            .expect("auto pm npm script");
        assert_eq!(npm_auto.runtime_executable.as_deref(), Some("pnpm"));
        assert_eq!(npm_auto.runtime_args, vec!["run", "dev"]);

        let cargo_run = build_zero_config_launch(&crate::models::ZeroConfigLaunchRequest::Cargo {
            workspace_root: temp.path().to_string_lossy().into_owned(),
            mode: "run".to_owned(),
            package_name: None,
            test_name: None,
        })
        .expect("cargo run");
        assert_eq!(cargo_run.r#type, "lldb");
        assert_eq!(
            cargo_run.cargo.as_ref().and_then(|c| c.package.as_deref()),
            Some("demo-bin")
        );
        assert!(
            cargo_run
                .cargo
                .as_ref()
                .is_some_and(|c| c.args == vec!["build", "--package", "demo-bin"])
        );
    }
}
