use super::presets::read_cargo_package_name;
use crate::models::{CargoLaunchSpec, LaunchConfiguration, LaunchRequestKind};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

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
    crate::test_launch::build_zero_config_test_launch(
        workspace_root,
        file_path,
        test_name,
        runner_hint,
    )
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
