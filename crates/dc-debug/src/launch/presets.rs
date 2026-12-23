use crate::models::{CargoLaunchSpec, LaunchConfigFile, LaunchConfiguration, LaunchRequestKind};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use std::path::Path;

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

/// Extracts the `[package] name = "..."` from a `Cargo.toml` file if present.
pub(super) fn read_cargo_package_name(workspace_root: &Path) -> Option<String> {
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

/// Generates a full [`LaunchConfigFile`] with workspace-tailored presets.
pub fn generate_launch_config_file(workspace_root: &Path) -> LaunchConfigFile {
    LaunchConfigFile {
        version: "0.2.0".to_owned(),
        configurations: default_launch_presets(workspace_root),
        compounds: Vec::new(),
    }
}
