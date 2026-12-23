use crate::models::{DebugAdapterKind, LaunchConfiguration};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;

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
