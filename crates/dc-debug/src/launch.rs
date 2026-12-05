//! Launch configuration parsing/generation (`.dev-commander/launch.json` and `.vscode/launch.json`),
//! JSONC sanitization, variable expansion, preset generation, and cross-platform adapter discovery.

use crate::models::{
    AdapterDiscoverySource, CargoLaunchSpec, DebugAdapterKind, DetectedDebugAdapter,
    LaunchConfigFile, LaunchConfigSource, LaunchConfiguration, LaunchRequestKind,
    LoadedLaunchConfig, WorkspaceLaunchConfigs,
};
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
    CargoBin,
    CargoTest,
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

    if has_package_json || !has_cargo_toml {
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

    presets.push(generate_launch_preset(
        LaunchPresetKind::Mock,
        Some(workspace_root),
    ));
    presets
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

fn find_in_path_env(path_env: &OsStr, binary: &str) -> Option<PathBuf> {
    for dir in std::env::split_paths(path_env) {
        if let Some(found) = resolve_executable_in_dir(&dir, binary) {
            return Some(found);
        }
    }
    None
}

fn default_vscode_extensions_dir() -> Option<PathBuf> {
    #[cfg(unix)]
    let home = std::env::var_os("HOME");
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    #[cfg(not(any(unix, windows)))]
    let home: Option<std::ffi::OsString> = None;

    home.map(|h| PathBuf::from(h).join(".vscode").join("extensions"))
}

fn find_codelldb_in_vscode_extensions(extensions_dir: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(extensions_dir).ok()?;
    let mut matches: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let name_str = name.to_str()?;
            if name_str.starts_with("vadimcn.vscode-lldb-") {
                let adapter_dir = entry.path().join("adapter");
                resolve_executable_in_dir(&adapter_dir, "codelldb")
            } else {
                None
            }
        })
        .collect();
    matches.sort();
    matches.pop()
}

fn find_js_debug_in_vscode_extensions(extensions_dir: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(extensions_dir).ok()?;
    let mut matches: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let name_str = name.to_str()?;
            if name_str.starts_with("ms-vscode.js-debug-") {
                let server = entry.path().join("src").join("dapDebugServer.js");
                if server.is_file() {
                    return Some(server);
                }
            }
            None
        })
        .collect();
    matches.sort();
    matches.pop()
}

/// Discovers available debug adapters (`node`, `codelldb`, `lldb-dap`, `gdb`, and built-in `mock`)
/// across workspace `node_modules/.bin`, system `PATH`, and VS Code extensions.
pub fn detect_debug_adapters(workspace_root: &Path) -> Vec<DetectedDebugAdapter> {
    let path_env = std::env::var_os("PATH");
    let vscode_ext = default_vscode_extensions_dir();
    detect_debug_adapters_with_env(workspace_root, path_env.as_deref(), vscode_ext.as_deref())
}

/// Deterministic variant of [`detect_debug_adapters`] taking explicit `PATH` and VS Code extension
/// directory values for cross-platform unit testing without mutating global environment variables.
pub fn detect_debug_adapters_with_env(
    workspace_root: &Path,
    path_env: Option<&OsStr>,
    vscode_extensions_dir: Option<&Path>,
) -> Vec<DetectedDebugAdapter> {
    let mut adapters = Vec::new();
    let local_bin = workspace_root.join("node_modules").join(".bin");
    let node_bin = path_env.and_then(|p| find_in_path_env(p, "node"));

    // 1. Node / JS / TS DAP server (never fall back to `node --inspect-brk=0`, which speaks CDP/WebSocket, not DAP).
    if let Some(js_debug) = resolve_executable_in_dir(&local_bin, "js-debug-dap")
        .or_else(|| resolve_executable_in_dir(&local_bin, "js-debug-adapter"))
    {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::Node,
            name: "js-debug-dap (workspace)".to_owned(),
            command: js_debug,
            args: Vec::new(),
            source: AdapterDiscoverySource::WorkspaceNodeModules,
            available: true,
            description: Some("Workspace-local JavaScript/TypeScript DAP server".to_owned()),
        });
    } else if let Some(js_debug) = path_env.and_then(|p| {
        find_in_path_env(p, "js-debug-dap").or_else(|| find_in_path_env(p, "js-debug-adapter"))
    }) {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::Node,
            name: "js-debug-dap".to_owned(),
            command: js_debug,
            args: Vec::new(),
            source: AdapterDiscoverySource::SystemPath,
            available: true,
            description: Some("System JavaScript/TypeScript DAP server via PATH".to_owned()),
        });
    } else if let (Some(node_exe), Some(dap_server_js)) = (
        node_bin.as_ref(),
        vscode_extensions_dir.and_then(find_js_debug_in_vscode_extensions),
    ) {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::Node,
            name: "vscode-js-debug (VS Code extension)".to_owned(),
            command: node_exe.clone(),
            args: vec![dap_server_js.to_string_lossy().into_owned(), "0".to_owned()],
            source: AdapterDiscoverySource::VsCodeExtension,
            available: true,
            description: Some(
                "JavaScript/TypeScript DAP server from ~/.vscode/extensions/ms-vscode.js-debug"
                    .to_owned(),
            ),
        });
    } else {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::Node,
            name: "js-debug-dap (not installed)".to_owned(),
            command: node_bin.unwrap_or_else(|| PathBuf::from("js-debug-dap")),
            args: Vec::new(),
            source: AdapterDiscoverySource::SystemPath,
            available: false,
            description: Some(
                "Install 'js-debug-dap' (or VS Code's 'ms-vscode.js-debug' extension) for JS/TS DAP debugging; plain 'node --inspect-brk' speaks CDP, not DAP."
                    .to_owned(),
            ),
        });
    }

    // 2. CodeLLDB (Rust / C / C++)
    if let Some(codelldb) = path_env.and_then(|p| find_in_path_env(p, "codelldb")) {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::CodeLldb,
            name: "CodeLLDB".to_owned(),
            command: codelldb,
            args: Vec::new(),
            source: AdapterDiscoverySource::SystemPath,
            available: true,
            description: Some("Native Rust/LLVM debug adapter via PATH".to_owned()),
        });
    } else if let Some(codelldb) =
        vscode_extensions_dir.and_then(find_codelldb_in_vscode_extensions)
    {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::CodeLldb,
            name: "CodeLLDB (VS Code extension)".to_owned(),
            command: codelldb,
            args: Vec::new(),
            source: AdapterDiscoverySource::VsCodeExtension,
            available: true,
            description: Some(
                "Native Rust/LLVM debug adapter from ~/.vscode/extensions".to_owned(),
            ),
        });
    }

    // 3. lldb-dap (or legacy lldb-vscode)
    if let Some(lldb_dap) = path_env.and_then(|p| {
        find_in_path_env(p, "lldb-dap").or_else(|| find_in_path_env(p, "lldb-vscode"))
    }) {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::LldbDap,
            name: "LLDB-DAP".to_owned(),
            command: lldb_dap,
            args: Vec::new(),
            source: AdapterDiscoverySource::SystemPath,
            available: true,
            description: Some("LLVM native DAP server".to_owned()),
        });
    }

    // 4. GNU GDB with native DAP interpreter (GDB 14+)
    if let Some(gdb) = path_env.and_then(|p| find_in_path_env(p, "gdb")) {
        adapters.push(DetectedDebugAdapter {
            kind: DebugAdapterKind::Gdb,
            name: "GDB (--interpreter=dap)".to_owned(),
            command: gdb,
            args: vec!["--interpreter=dap".to_owned()],
            source: AdapterDiscoverySource::SystemPath,
            available: true,
            description: Some("GNU Debugger DAP mode".to_owned()),
        });
    }

    // 5. Built-in deterministic Mock DAP adapter (always available)
    adapters.push(DetectedDebugAdapter {
        kind: DebugAdapterKind::Mock,
        name: "Mock DAP Adapter".to_owned(),
        command: PathBuf::from("builtin://mock-dap"),
        args: Vec::new(),
        source: AdapterDiscoverySource::Builtin,
        available: true,
        description: Some("In-process deterministic DAP server for tests and preview".to_owned()),
    });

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
        assert!(names.iter().any(|n| n.contains("Mock")));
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
        create_fake_executable(&bin_dir.join("lldb-dap"));
        create_fake_executable(&bin_dir.join("gdb"));

        let vscode_ext = temp.path().join("vscode-ext");
        let codelldb_dir = vscode_ext
            .join("vadimcn.vscode-lldb-1.10.0")
            .join("adapter");
        std::fs::create_dir_all(&codelldb_dir).expect("codelldb dir");
        create_fake_executable(&codelldb_dir.join("codelldb"));

        let path_env = std::env::join_paths([bin_dir.as_path()]).expect("join PATH");
        let detected = detect_debug_adapters_with_env(
            temp.path(),
            Some(path_env.as_os_str()),
            Some(vscode_ext.as_path()),
        );

        let kinds: Vec<DebugAdapterKind> = detected.iter().map(|a| a.kind).collect();
        assert!(kinds.contains(&DebugAdapterKind::Node));
        assert!(kinds.contains(&DebugAdapterKind::CodeLldb));
        assert!(kinds.contains(&DebugAdapterKind::LldbDap));
        assert!(kinds.contains(&DebugAdapterKind::Gdb));
        assert!(kinds.contains(&DebugAdapterKind::Mock));

        // Node without js-debug-dap MUST NOT fall back to broken `node --inspect-brk=0`
        let node_adapter = detected
            .iter()
            .find(|a| a.kind == DebugAdapterKind::Node)
            .expect("node entry");
        assert!(!node_adapter.available);
        assert!(!node_adapter.args.iter().any(|a| a.contains("inspect-brk")));

        // Installing VS Code ms-vscode.js-debug extension makes Node DAP available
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
        assert!(
            node_ext
                .args
                .first()
                .is_some_and(|a| a.ends_with("dapDebugServer.js"))
        );
    }
}
