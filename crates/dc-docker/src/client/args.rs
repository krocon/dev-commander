use crate::models::{ComposeAction, ContainerAction, ContainerRunRequest};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::path::Path;

/// Allowlisted Compose flags accepted in `extra_args` to prevent flag/argument injection.
const ALLOWED_COMPOSE_EXTRA_ARGS: &[&str] = &[
    "-d",
    "--detach",
    "--build",
    "--no-cache",
    "--pull",
    "--remove-orphans",
    "--force-recreate",
    "--no-recreate",
    "--wait",
    "--timestamps",
    "--volumes",
    "-v",
    "--quiet",
    "-q",
];

/// Validates a container ID, image ref, volume, or network identifier to prevent flag/shell injection.
pub(super) fn validate_identifier(value: &str, label: &str) -> DcResult<()> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("{label} must not be empty"),
        ));
    }
    if trimmed.starts_with('-') {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("{label} must not start with '-'"),
        ));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-' | ':' | '/' | '@'))
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("{label} contains unsupported characters: {trimmed}"),
        ));
    }
    Ok(())
}

/// Validates a filesystem path passed as a CLI operand so a path starting with `-` can never be parsed as a flag.
fn validate_cli_path(path: &Path, label: &str) -> DcResult<String> {
    let raw = path.to_string_lossy().trim().to_string();
    if raw.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            format!("{label} must not be empty"),
        ));
    }
    if raw.contains('\0') {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            format!("{label} must not contain NUL bytes"),
        ));
    }
    if raw.starts_with('-') {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("{label} must not start with '-' (argument injection rejected): {raw}"),
        ));
    }
    Ok(raw)
}

/// Builds validated `docker exec -it <container_id> <shell>` arguments for `dc-shell`.
pub fn build_exec_shell_args(container_id: &str, shell: Option<&str>) -> DcResult<Vec<String>> {
    validate_identifier(container_id, "Container ID")?;
    let resolved_shell = shell
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("/bin/sh");

    if resolved_shell.starts_with('-')
        || !resolved_shell
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '\\' | '_' | '.' | '-'))
    {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid container shell path: {resolved_shell}"),
        ));
    }

    Ok(vec![
        "exec".to_string(),
        "-it".to_string(),
        container_id.trim().to_string(),
        resolved_shell.to_string(),
    ])
}

/// Builds validated `docker compose -f <compose_file> <action> [service]` arguments.
pub fn build_compose_args(
    compose_file: &Path,
    action: ComposeAction,
    service: Option<&str>,
    extra_args: &[&str],
) -> DcResult<Vec<String>> {
    let file_str = validate_cli_path(compose_file, "Compose file path")?;

    let mut args = vec!["compose".to_string(), "-f".to_string(), file_str];
    match action {
        ComposeAction::Up => {
            args.push("up".to_string());
            args.push("-d".to_string());
        }
        ComposeAction::Down => {
            args.push("down".to_string());
        }
        ComposeAction::Restart => {
            args.push("restart".to_string());
        }
        ComposeAction::Logs => {
            args.push("logs".to_string());
            args.push("--tail".to_string());
            args.push("200".to_string());
        }
        ComposeAction::Build => {
            args.push("build".to_string());
        }
        ComposeAction::Pull => {
            args.push("pull".to_string());
        }
    }

    for extra in extra_args {
        let trimmed = extra.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !ALLOWED_COMPOSE_EXTRA_ARGS.contains(&trimmed) {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Unsupported or disallowed docker compose extra flag: '{trimmed}'"),
            ));
        }
        args.push(trimmed.to_string());
    }

    if let Some(svc) = service.map(str::trim).filter(|s| !s.is_empty()) {
        validate_identifier(svc, "Compose service")?;
        args.push(svc.to_string());
    }

    Ok(args)
}

/// Builds validated Docker CLI arguments for a single container lifecycle action.
pub fn build_container_action_args(
    container_id: &str,
    action: ContainerAction,
    force: bool,
) -> DcResult<Vec<String>> {
    validate_identifier(container_id, "Container ID")?;
    let mut args = vec![action.as_docker_subcommand().to_string()];
    if matches!(action, ContainerAction::Remove) && force {
        args.push("-f".to_string());
    }
    args.push(container_id.trim().to_string());
    Ok(args)
}

/// Builds validated `docker build -f <dockerfile> -t <tag> <context>` arguments for Dockerfile gutter builds.
pub fn build_dockerfile_build_args(
    dockerfile_path: &Path,
    context_dir: &Path,
    tag: &str,
) -> DcResult<Vec<String>> {
    let df_str = validate_cli_path(dockerfile_path, "Dockerfile path")?;
    let ctx_str = validate_cli_path(context_dir, "Build context path")?;
    validate_identifier(tag, "Image tag")?;

    Ok(vec![
        "build".to_string(),
        "-f".to_string(),
        df_str,
        "-t".to_string(),
        tag.trim().to_string(),
        ctx_str,
    ])
}

/// Builds validated `docker run` arguments for launching a container from an image.
pub fn build_run_container_args(req: &ContainerRunRequest) -> DcResult<Vec<String>> {
    validate_identifier(&req.image, "Image reference")?;
    let mut args = vec!["run".to_string()];
    if req.detach {
        args.push("-d".to_string());
    }
    if let Some(name) = req.name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        validate_identifier(name, "Container name")?;
        args.push("--name".to_string());
        args.push(name.to_string());
    }
    for port in &req.ports {
        let trimmed = port.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('-')
            || !trimmed
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '.' | '/' | '-'))
        {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Invalid port mapping: '{trimmed}'"),
            ));
        }
        args.push("-p".to_string());
        args.push(trimmed.to_string());
    }
    for env_entry in &req.env {
        let trimmed = env_entry.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('-') || trimmed.contains('\0') || trimmed.contains('\n') {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Invalid container env entry: '{trimmed}'"),
            ));
        }
        args.push("-e".to_string());
        args.push(trimmed.to_string());
    }
    args.push(req.image.trim().to_string());
    Ok(args)
}
