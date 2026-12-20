mod generator;
mod scanner;
#[cfg(test)]
mod tests;

pub use generator::{generate_framework_files, write_generated_files};
pub use scanner::{
    detect_package_manager, extract_script_line_numbers, find_linked_files, scan_workspace_packages,
};

use crate::error::DcResult;
use crate::fs::{atomic_write_json, read_json_optional};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const RUN_CONFIGS_FILE_NAME: &str = "run_configs.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum PackageManagerKind {
    Pnpm,
    Npm,
    Yarn,
    Bun,
}

impl PackageManagerKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pnpm => "pnpm",
            Self::Npm => "npm",
            Self::Yarn => "yarn",
            Self::Bun => "bun",
        }
    }

    pub fn run_script_command(self, script_name: &str) -> String {
        match self {
            Self::Pnpm => format!("pnpm run {script_name}"),
            Self::Npm => format!("npm run {script_name}"),
            Self::Yarn => format!("yarn run {script_name}"),
            Self::Bun => format!("bun run {script_name}"),
        }
    }

    pub fn install_command(self) -> &'static str {
        match self {
            Self::Pnpm => "pnpm install",
            Self::Npm => "npm install",
            Self::Yarn => "yarn install",
            Self::Bun => "bun install",
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, ts_rs::TS,
)]
#[serde(rename_all = "camelCase")]
pub enum FrameworkKind {
    Angular,
    NestJs,
    Vue,
    React,
    Tauri,
    RustCargo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct PackageScript {
    pub name: String,
    pub command: String,
    pub line_number: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct WorkspacePackageInfo {
    pub name: String,
    pub version: String,
    pub manifest_path: String,
    pub rel_dir: String,
    pub scripts: Vec<PackageScript>,
    pub dependencies: Vec<String>,
    pub dev_dependencies: Vec<String>,
    pub frameworks: Vec<FrameworkKind>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct WorkspacePackagesReport {
    pub package_manager: PackageManagerKind,
    pub is_monorepo: bool,
    pub workspace_globs: Vec<String>,
    pub packages: Vec<WorkspacePackageInfo>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RunConfigKind {
    NpmScript,
    NodeTsx,
    Cargo,
    Compound,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunConfiguration {
    pub id: String,
    pub name: String,
    pub kind: RunConfigKind,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    pub cwd: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub package_manager: Option<PackageManagerKind>,
    #[serde(default)]
    pub compound_ids: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FrameworkGeneratorKind {
    AngularComponent,
    AngularService,
    AngularDirective,
    AngularPipe,
    AngularGuard,
    NestModule,
    NestController,
    NestService,
    NestDto,
    VueComponent,
    VueComposable,
    VuePiniaStore,
    ReactComponent,
    ReactHook,
    ReactContext,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedFile {
    pub rel_path: String,
    pub content: String,
}

/// Loads saved run configurations from `path` (typically `run_configs.json`).
pub fn load_run_configurations(path: &Path) -> DcResult<Vec<RunConfiguration>> {
    let loaded: Option<Vec<RunConfiguration>> = read_json_optional(path)?;
    Ok(loaded.unwrap_or_default())
}

/// Atomically persists run configurations to `path` (typically `run_configs.json`).
pub fn save_run_configurations(path: &Path, configs: &[RunConfiguration]) -> DcResult<()> {
    atomic_write_json(path, &configs)
}
