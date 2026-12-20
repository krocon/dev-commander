//! Dev Container (`.devcontainer/devcontainer.json`) JSONC parser, discovery,
//! Workspace Trust startup planner, and configuration template generator.

mod parser;
mod runtime;

#[cfg(test)]
mod tests;

pub use parser::{discover_devcontainers, generate_devcontainer_template, parse_devcontainer_json};
pub use runtime::{plan_devcontainer_startup, start_devcontainer_live};

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Build specification inside `devcontainer.json`'s `"build"` object.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DevContainerBuildSpec {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub dockerfile: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub context: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub target: Option<String>,
    #[serde(default)]
    pub args: BTreeMap<String, String>,
}

/// Parsed Dev Container configuration from `.devcontainer/devcontainer.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DevContainerConfig {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub build: Option<DevContainerBuildSpec>,
    #[serde(default)]
    pub docker_compose_file: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub service: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub workspace_folder: Option<String>,
    #[serde(default)]
    pub forward_ports: Vec<u16>,
    #[serde(default)]
    pub remote_env: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub initialize_command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub on_create_command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub update_content_command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub post_create_command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub post_start_command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub post_attach_command: Option<String>,
    #[serde(default)]
    pub features: Vec<String>,
    #[serde(default)]
    pub run_args: Vec<String>,
    #[serde(default)]
    pub mounts: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub source_path: Option<String>,
}

/// Built-in Dev Container configuration templates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DevContainerTemplateKind {
    NodeTypeScript,
    Rust,
    Fullstack,
}

/// Startup execution plan produced from a `DevContainerConfig` and Workspace Trust state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevContainerStartupPlan {
    pub container_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    pub workspace_folder: String,
    pub workspace_trusted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build: Option<DevContainerBuildSpec>,
    #[serde(default)]
    pub docker_compose_file: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service: Option<String>,
    #[serde(default)]
    pub forward_ports: Vec<u16>,
    #[serde(default)]
    pub remote_env: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub initialize_command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_create_command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_content_command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub post_create_command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub post_start_command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub post_attach_command: Option<String>,
    #[serde(default)]
    pub features: Vec<String>,
    #[serde(default)]
    pub run_args: Vec<String>,
    #[serde(default)]
    pub mounts: Vec<String>,
    #[serde(default)]
    pub blocked_commands: Vec<String>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

/// Result of starting a Dev Container via `devcontainer` CLI or `docker`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevContainerRunResult {
    pub started: bool,
    pub blocked_by_trust: bool,
    pub backend: String,
    pub container_id: Option<String>,
    pub logs: Vec<String>,
    pub plan: DevContainerStartupPlan,
}
