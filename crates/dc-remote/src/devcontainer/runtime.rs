use super::{DevContainerConfig, DevContainerRunResult, DevContainerStartupPlan};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::Value;
use std::path::Path;

fn is_dangerous_run_arg(arg: &str) -> bool {
    let lower = arg.trim().to_ascii_lowercase();
    lower == "--privileged"
        || lower.starts_with("--privileged=")
        || lower == "--cap-add"
        || lower.starts_with("--cap-add=")
        || lower == "--security-opt"
        || lower.starts_with("--security-opt=")
        || lower == "--device"
        || lower.starts_with("--device=")
        || lower == "--pid=host"
        || lower == "--net=host"
        || lower == "--network=host"
        || lower == "--ipc=host"
        || lower == "-v"
        || lower.starts_with("-v=")
        || lower == "--volume"
        || lower.starts_with("--volume=")
        || lower == "--mount"
        || lower.starts_with("--mount=")
}

/// Builds a startup plan for a Dev Container, strictly enforcing Workspace Trust.
///
/// When `workspace_trusted` is `false` (Restricted Mode), ALL lifecycle hooks
/// (`initializeCommand`, `onCreateCommand`, `updateContentCommand`, `postCreateCommand`,
/// `postStartCommand`, `postAttachCommand`), third-party `features`, host `mounts`, and
/// privileged/host-mount `runArgs` are stripped from execution and recorded in
/// `blocked_commands` + `warnings`.
pub fn plan_devcontainer_startup(
    config: &DevContainerConfig,
    workspace_trusted: bool,
) -> DevContainerStartupPlan {
    let mut blocked_commands = Vec::new();
    let mut warnings = Vec::new();

    if workspace_trusted {
        return DevContainerStartupPlan {
            container_name: config.name.clone(),
            source_path: config.source_path.clone(),
            workspace_folder: config
                .workspace_folder
                .clone()
                .unwrap_or_else(|| "/workspaces/project".to_string()),
            workspace_trusted: true,
            image: config.image.clone(),
            build: config.build.clone(),
            docker_compose_file: config.docker_compose_file.clone(),
            service: config.service.clone(),
            forward_ports: config.forward_ports.clone(),
            remote_env: config.remote_env.clone(),
            initialize_command: config.initialize_command.clone(),
            on_create_command: config.on_create_command.clone(),
            update_content_command: config.update_content_command.clone(),
            post_create_command: config.post_create_command.clone(),
            post_start_command: config.post_start_command.clone(),
            post_attach_command: config.post_attach_command.clone(),
            features: config.features.clone(),
            run_args: config.run_args.clone(),
            mounts: config.mounts.clone(),
            blocked_commands,
            warnings,
        };
    }

    let hooks: [(&str, Option<&String>); 6] = [
        ("initializeCommand", config.initialize_command.as_ref()),
        ("onCreateCommand", config.on_create_command.as_ref()),
        (
            "updateContentCommand",
            config.update_content_command.as_ref(),
        ),
        ("postCreateCommand", config.post_create_command.as_ref()),
        ("postStartCommand", config.post_start_command.as_ref()),
        ("postAttachCommand", config.post_attach_command.as_ref()),
    ];
    for (name, cmd_opt) in hooks {
        if let Some(cmd) = cmd_opt {
            blocked_commands.push(format!("{name}: {cmd}"));
            warnings.push(format!(
                "Workspace Trust Restricted Mode: blocked {name} from executing automatically."
            ));
        }
    }

    for feature in &config.features {
        blocked_commands.push(format!("features: {feature}"));
        warnings.push(format!(
            "Workspace Trust Restricted Mode: blocked devcontainer feature '{feature}'."
        ));
    }

    let mut safe_run_args = Vec::new();
    let mut skip_next_arg_value = false;
    for arg in &config.run_args {
        if skip_next_arg_value {
            blocked_commands.push(format!("runArgs: {arg}"));
            skip_next_arg_value = false;
            continue;
        }
        if is_dangerous_run_arg(arg) {
            blocked_commands.push(format!("runArgs: {arg}"));
            warnings.push(format!(
                "Workspace Trust Restricted Mode: blocked dangerous container runArg '{arg}'."
            ));
            let lower = arg.trim().to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                "-v" | "--volume" | "--mount" | "--cap-add" | "--security-opt" | "--device"
            ) {
                skip_next_arg_value = true;
            }
        } else {
            safe_run_args.push(arg.clone());
        }
    }

    for mount in &config.mounts {
        blocked_commands.push(format!("mounts: {mount}"));
        warnings.push(format!(
            "Workspace Trust Restricted Mode: blocked host mount '{mount}'."
        ));
    }

    if blocked_commands.is_empty() {
        warnings.push(
            "Workspace is open in Restricted Mode; container lifecycle hooks remain disabled."
                .to_string(),
        );
    }

    DevContainerStartupPlan {
        container_name: config.name.clone(),
        source_path: config.source_path.clone(),
        workspace_folder: config
            .workspace_folder
            .clone()
            .unwrap_or_else(|| "/workspaces/project".to_string()),
        workspace_trusted: false,
        image: config.image.clone(),
        build: config.build.clone(),
        docker_compose_file: config.docker_compose_file.clone(),
        service: config.service.clone(),
        forward_ports: config.forward_ports.clone(),
        remote_env: config.remote_env.clone(),
        initialize_command: None,
        on_create_command: None,
        update_content_command: None,
        post_create_command: None,
        post_start_command: None,
        post_attach_command: None,
        features: Vec::new(),
        run_args: safe_run_args,
        mounts: Vec::new(),
        blocked_commands,
        warnings,
    }
}

/// Starts a Dev Container via the `devcontainer` CLI (or `docker run -d` fallback for plain
/// image configs), streaming log lines to `on_log` while strictly enforcing Workspace Trust
/// across `initializeCommand`, lifecycle hooks, `features`, host `mounts`, and `runArgs`.
pub async fn start_devcontainer_live<F>(
    workspace_root: &Path,
    config: &DevContainerConfig,
    workspace_trusted: bool,
    mut on_log: F,
) -> DcResult<DevContainerRunResult>
where
    F: FnMut(String),
{
    let plan = plan_devcontainer_startup(config, workspace_trusted);
    if !workspace_trusted && !plan.blocked_commands.is_empty() {
        let msg = format!(
            "Workspace Trust Restricted Mode blocked Dev Container '{}': {}",
            config.name,
            plan.blocked_commands.join("; ")
        );
        on_log(msg.clone());
        return Err(DcError::new(DcErrorCode::PermissionDenied, msg));
    }

    let mut logs = Vec::new();
    let mut emit = |line: String| {
        on_log(line.clone());
        logs.push(line);
    };

    // 1. Prefer official `devcontainer up` CLI when installed.
    let mut dc_cmd = tokio::process::Command::new(devcontainer_executable());
    dc_cmd
        .arg("up")
        .arg("--workspace-folder")
        .arg(workspace_root);
    if let Some(src) = &config.source_path {
        dc_cmd.arg("--config").arg(src);
    }
    dc_cmd
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);

    match dc_cmd.output().await {
        Ok(output) => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            for line in stdout.lines().chain(stderr.lines()) {
                if !line.trim().is_empty() {
                    emit(line.to_string());
                }
            }
            if output.status.success() {
                let container_id = extract_container_id_from_json(&stdout);
                return Ok(DevContainerRunResult {
                    started: true,
                    blocked_by_trust: false,
                    backend: "devcontainer-cli".to_string(),
                    container_id,
                    logs,
                    plan,
                });
            }
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!(
                    "devcontainer up failed (exit {:?}): {}",
                    output.status.code(),
                    stderr.trim()
                ),
            ));
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            emit("devcontainer CLI not found on PATH; attempting Docker backend...".to_string());
        }
        Err(err) => {
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("Failed to invoke devcontainer CLI: {err}"),
            ));
        }
    }

    // 2. Fallback: start plain image Dev Container directly with `docker run -d`.
    let Some(image) = config.image.as_deref() else {
        return Err(DcError::new(
            DcErrorCode::NotFound,
            "Neither 'devcontainer' CLI is installed nor a direct 'image' is specified in devcontainer.json",
        ));
    };

    let mut docker_cmd = tokio::process::Command::new(docker_executable());
    docker_cmd.args(["run", "-d"]);
    for port in &plan.forward_ports {
        docker_cmd.arg("-p").arg(format!("127.0.0.1:{port}:{port}"));
    }
    for (k, v) in &plan.remote_env {
        docker_cmd.arg("-e").arg(format!("{k}={v}"));
    }
    for arg in &plan.run_args {
        docker_cmd.arg(arg);
    }
    docker_cmd
        .arg("-v")
        .arg(format!(
            "{}:{}",
            workspace_root.to_string_lossy(),
            plan.workspace_folder
        ))
        .arg("-w")
        .arg(&plan.workspace_folder)
        .arg(image)
        .args(["sleep", "infinity"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);

    let output = docker_cmd.output().await.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Docker CLI unavailable to start Dev Container: {err}"),
        )
    })?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    for line in stdout.lines().chain(stderr.lines()) {
        if !line.trim().is_empty() {
            emit(line.to_string());
        }
    }
    if !output.status.success() {
        return Err(DcError::new(
            DcErrorCode::IoError,
            format!(
                "docker run failed for Dev Container '{}': {stderr}",
                config.name
            ),
        ));
    }

    Ok(DevContainerRunResult {
        started: true,
        blocked_by_trust: false,
        backend: "docker".to_string(),
        container_id: (!stdout.is_empty()).then_some(stdout),
        logs,
        plan,
    })
}

fn extract_container_id_from_json(stdout: &str) -> Option<String> {
    for line in stdout.lines().rev() {
        if let Ok(val) = serde_json::from_str::<Value>(line.trim())
            && let Some(id) = val.get("containerId").and_then(Value::as_str)
        {
            return Some(id.to_string());
        }
    }
    None
}

#[cfg(windows)]
fn devcontainer_executable() -> &'static str {
    "devcontainer.cmd"
}

#[cfg(not(windows))]
fn devcontainer_executable() -> &'static str {
    "devcontainer"
}

#[cfg(windows)]
fn docker_executable() -> &'static str {
    "docker.exe"
}

#[cfg(not(windows))]
fn docker_executable() -> &'static str {
    "docker"
}
