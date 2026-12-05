use crate::models::{
    ComposeAction, ContainerAction, ContainerInfo, ContainerRunRequest, ContainerStats,
    DaemonRuntime, DaemonStatus, DockerStreamEvent, ImageInfo, NetworkInfo, RegistryConfig,
    VolumeInfo,
};
use crate::parser::{
    parse_containers_json, parse_images_json, parse_networks_json, parse_stats_json,
    parse_volumes_json,
};
use dc_core::{
    DcError, DcErrorCode, DcResult, atomic_write_json, default_config_dir, read_json_optional,
};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command as AsyncCommand;

/// Filename used to persist configured container registries under the Dev Commander config dir.
pub const REGISTRIES_FILE_NAME: &str = "registries.json";

const OFFLINE_HINT: &str = "No local Docker or Podman daemon detected. Start Docker Desktop, OrbStack, Colima, or Podman and click Retry.";
const CLI_STATUS_TIMEOUT: Duration = Duration::from_secs(5);
const CLI_DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
const CLI_LONG_TIMEOUT: Duration = Duration::from_secs(300);

/// Separated `stdout` and `stderr` output of a Docker/Podman CLI invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliOutput {
    pub stdout: String,
    pub stderr: String,
}

impl CliOutput {
    /// Returns `stdout` if non-empty, otherwise combined diagnostic text (only for human-readable commands, never JSON parsers!).
    #[must_use]
    pub fn display_text(&self) -> String {
        if !self.stdout.trim().is_empty() {
            self.stdout.clone()
        } else {
            self.stderr.clone()
        }
    }
}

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

/// Infers a `DaemonRuntime` variant from a socket path, named pipe, or `DOCKER_HOST` endpoint.
pub fn infer_runtime_from_endpoint(endpoint: &str) -> DaemonRuntime {
    let lower = endpoint.to_ascii_lowercase();
    if lower.contains("orbstack") {
        DaemonRuntime::OrbStack
    } else if lower.contains("colima") {
        DaemonRuntime::Colima
    } else if lower.contains("podman") {
        DaemonRuntime::Podman
    } else if lower.contains("desktop") || lower.contains(".docker/run") {
        DaemonRuntime::DockerDesktop
    } else {
        DaemonRuntime::NativeDocker
    }
}

/// Detects the local Docker/Podman daemon across macOS, Linux, and Windows without panicking.
pub fn detect_daemon_status() -> DaemonStatus {
    let docker_host = std::env::var("DOCKER_HOST")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let candidates = platform_daemon_candidates();
    detect_daemon_status_with_probe(docker_host.as_deref(), &candidates, probe_endpoint_exists)
}

/// Pure, testable daemon detection accepting an explicit `DOCKER_HOST`, candidate list, and probe closure.
pub fn detect_daemon_status_with_probe<F>(
    docker_host: Option<&str>,
    candidates: &[(DaemonRuntime, String)],
    mut probe: F,
) -> DaemonStatus
where
    F: FnMut(&str) -> bool,
{
    if let Some(host) = docker_host.map(str::trim).filter(|s| !s.is_empty()) {
        let runtime = infer_runtime_from_endpoint(host);
        if let Some(local_path) = strip_local_scheme(host) {
            if probe(local_path) {
                return DaemonStatus {
                    available: true,
                    runtime,
                    socket_path: Some(local_path.to_string()),
                    version: None,
                    message: format!(
                        "Connected to {} via DOCKER_HOST ({})",
                        runtime.display_name(),
                        local_path
                    ),
                };
            }
            return DaemonStatus {
                available: false,
                runtime: DaemonRuntime::Unavailable,
                socket_path: Some(local_path.to_string()),
                version: None,
                message: format!(
                    "DOCKER_HOST points to '{host}' which is not reachable. Start the daemon and click Retry."
                ),
            };
        }

        // Remote TCP / SSH DOCKER_HOST endpoints are marked configured here and actively verified
        // with a bounded `docker version` probe in `DockerClient::daemon_status()`.
        return DaemonStatus {
            available: true,
            runtime,
            socket_path: Some(host.to_string()),
            version: None,
            message: format!(
                "Configured remote {} endpoint via DOCKER_HOST ({})",
                runtime.display_name(),
                host
            ),
        };
    }

    for (runtime, endpoint) in candidates {
        if probe(endpoint) {
            return DaemonStatus {
                available: true,
                runtime: *runtime,
                socket_path: Some(endpoint.clone()),
                version: None,
                message: format!("Detected {} at {}", runtime.display_name(), endpoint),
            };
        }
    }

    DaemonStatus {
        available: false,
        runtime: DaemonRuntime::Unavailable,
        socket_path: None,
        version: None,
        message: OFFLINE_HINT.to_string(),
    }
}

fn strip_local_scheme(host: &str) -> Option<&str> {
    if let Some(rest) = host.strip_prefix("unix://") {
        Some(rest)
    } else if let Some(rest) = host.strip_prefix("npipe://") {
        Some(rest)
    } else if host.starts_with('/') || host.starts_with(r"\\.\pipe\") {
        Some(host)
    } else {
        None
    }
}

#[cfg(unix)]
fn platform_daemon_candidates() -> Vec<(DaemonRuntime, String)> {
    let mut out = Vec::new();

    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        out.push((
            DaemonRuntime::OrbStack,
            home.join(".orbstack")
                .join("run")
                .join("docker.sock")
                .to_string_lossy()
                .into_owned(),
        ));
        out.push((
            DaemonRuntime::Colima,
            home.join(".colima")
                .join("default")
                .join("docker.sock")
                .to_string_lossy()
                .into_owned(),
        ));
        out.push((
            DaemonRuntime::Colima,
            home.join(".config")
                .join("colima")
                .join("default")
                .join("docker.sock")
                .to_string_lossy()
                .into_owned(),
        ));
        out.push((
            DaemonRuntime::DockerDesktop,
            home.join(".docker")
                .join("run")
                .join("docker.sock")
                .to_string_lossy()
                .into_owned(),
        ));
        out.push((
            DaemonRuntime::DockerDesktop,
            home.join(".docker")
                .join("desktop")
                .join("docker.sock")
                .to_string_lossy()
                .into_owned(),
        ));
        out.push((
            DaemonRuntime::Podman,
            home.join(".local")
                .join("share")
                .join("containers")
                .join("podman")
                .join("machine")
                .join("podman.sock")
                .to_string_lossy()
                .into_owned(),
        ));
    }

    if let Some(xdg_runtime) = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from) {
        out.push((
            DaemonRuntime::Podman,
            xdg_runtime
                .join("podman")
                .join("podman.sock")
                .to_string_lossy()
                .into_owned(),
        ));
    }

    out.push((DaemonRuntime::Podman, "/run/podman/podman.sock".to_string()));
    out.push((
        DaemonRuntime::NativeDocker,
        "/var/run/docker.sock".to_string(),
    ));

    out
}

#[cfg(windows)]
fn platform_daemon_candidates() -> Vec<(DaemonRuntime, String)> {
    vec![
        (
            DaemonRuntime::DockerDesktop,
            r"\\.\pipe\dockerDesktopLinuxEngine".to_string(),
        ),
        (
            DaemonRuntime::NativeDocker,
            r"\\.\pipe\docker_engine".to_string(),
        ),
        (
            DaemonRuntime::Podman,
            r"\\.\pipe\podman-machine-default".to_string(),
        ),
    ]
}

#[cfg(unix)]
fn probe_endpoint_exists(endpoint: &str) -> bool {
    use std::os::unix::fs::FileTypeExt;

    let path = Path::new(endpoint);
    match std::fs::metadata(path) {
        Ok(meta) => meta.file_type().is_socket() || meta.is_file(),
        Err(_) => false,
    }
}

#[cfg(windows)]
fn probe_endpoint_exists(endpoint: &str) -> bool {
    // Query pipe directory listing instead of opening the named pipe (which can block if busy).
    if let Some(pipe_name) = endpoint.strip_prefix(r"\\.\pipe\") {
        if let Ok(entries) = std::fs::read_dir(r"\\.\pipe\") {
            return entries.flatten().any(|e| {
                e.file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(pipe_name)
            });
        }
    }
    std::fs::symlink_metadata(endpoint).is_ok()
}

/// Validates a container ID, image ref, volume, or network identifier to prevent flag/shell injection.
fn validate_identifier(value: &str, label: &str) -> DcResult<()> {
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

/// CLI & async streaming adapter for Docker / Podman daemons.
#[derive(Debug, Clone)]
pub struct DockerClient {
    binary: String,
    socket_path: Option<String>,
}

impl Default for DockerClient {
    fn default() -> Self {
        Self::new()
    }
}

impl DockerClient {
    /// Creates a client using auto-detected daemon settings.
    pub fn new() -> Self {
        let status = detect_daemon_status();
        Self::for_status(&status)
    }

    /// Creates a client bound to a specific CLI binary name or path.
    pub fn with_binary(binary: impl Into<String>) -> Self {
        Self {
            binary: binary.into(),
            socket_path: None,
        }
    }

    /// Creates a client bound to a specific binary and explicit socket/DOCKER_HOST endpoint.
    pub fn with_endpoint(binary: impl Into<String>, socket_path: Option<String>) -> Self {
        Self {
            binary: binary.into(),
            socket_path,
        }
    }

    /// Creates a client configured for a previously detected `DaemonStatus`.
    pub fn for_status(status: &DaemonStatus) -> Self {
        Self {
            binary: status.runtime.default_binary().to_string(),
            socket_path: status.socket_path.clone(),
        }
    }

    /// Returns the CLI binary name used by this client.
    pub fn binary(&self) -> &str {
        &self.binary
    }

    /// Returns the configured socket / endpoint override, if any.
    pub fn socket_path(&self) -> Option<&str> {
        self.socket_path.as_deref()
    }

    /// Returns the live daemon status, respecting `self.socket_path` and probing the daemon
    /// actively (including remote `tcp://`/`ssh://` `DOCKER_HOST` targets) with a bounded 5s timeout.
    pub fn daemon_status(&self) -> DaemonStatus {
        let mut status = if let Some(endpoint) = &self.socket_path {
            let runtime = infer_runtime_from_endpoint(endpoint);
            DaemonStatus {
                available: true,
                runtime,
                socket_path: Some(endpoint.clone()),
                version: None,
                message: format!("Probing {} at {}", runtime.display_name(), endpoint),
            }
        } else {
            detect_daemon_status()
        };

        if !status.available {
            return status;
        }

        match self.run_cli_detailed(
            &["version", "--format", "{{.Server.Version}}"],
            CLI_STATUS_TIMEOUT,
        ) {
            Ok(out) => {
                let ver = out.stdout.trim();
                if !ver.is_empty() {
                    status.version = Some(ver.to_string());
                    status.message =
                        format!("Connected to {} {}", status.runtime.display_name(), ver);
                }
                status
            }
            Err(err) => DaemonStatus {
                available: false,
                runtime: DaemonRuntime::Unavailable,
                socket_path: status.socket_path,
                version: None,
                message: format!(
                    "Container runtime endpoint configured, but daemon did not respond: {}. Click Retry after starting the daemon.",
                    err.message
                ),
            },
        }
    }

    /// Lists running containers (or all containers when `include_all` is true).
    /// Uses `--format "{{json .}}"` for Docker < 23, Docker >= 23, and Podman compatibility
    /// and reads strictly `stdout` (ignoring stderr warnings!).
    pub fn list_containers(&self, include_all: bool) -> DcResult<Vec<ContainerInfo>> {
        let args: &[&str] = if include_all {
            &["ps", "-a", "--no-trunc", "--format", "{{json .}}"]
        } else {
            &["ps", "--no-trunc", "--format", "{{json .}}"]
        };
        let out = self.run_cli_detailed(args, CLI_DEFAULT_TIMEOUT)?;
        parse_containers_json(&out.stdout)
    }

    /// Executes a lifecycle action (`start`, `stop`, `restart`, `pause`, `unpause`, `rm`) on a container.
    pub fn container_action(
        &self,
        container_id: &str,
        action: ContainerAction,
        force: bool,
    ) -> DcResult<String> {
        let args = build_container_action_args(container_id, action, force)?;
        Ok(self
            .run_cli_owned(&args, CLI_DEFAULT_TIMEOUT)?
            .display_text())
    }

    /// Runs a new container from an image reference.
    pub fn run_container(&self, req: &ContainerRunRequest) -> DcResult<String> {
        let args = build_run_container_args(req)?;
        Ok(self
            .run_cli_owned(&args, CLI_DEFAULT_TIMEOUT)?
            .display_text())
    }

    /// Reads the trailing `tail` log lines of a container (merging stdout/stderr logs cleanly).
    pub fn container_logs(&self, container_id: &str, tail: usize) -> DcResult<String> {
        validate_identifier(container_id, "Container ID")?;
        let tail_str = tail.clamp(1, 10_000).to_string();
        let out = self.run_cli_detailed(
            &["logs", "--tail", &tail_str, container_id.trim()],
            CLI_DEFAULT_TIMEOUT,
        )?;
        let mut combined = String::new();
        if !out.stdout.is_empty() {
            combined.push_str(&out.stdout);
        }
        if !out.stderr.is_empty() {
            if !combined.is_empty() && !combined.ends_with('\n') {
                combined.push('\n');
            }
            combined.push_str(&out.stderr);
        }
        Ok(combined)
    }

    /// Returns parsed `docker inspect` JSON for a container.
    pub fn inspect_container(&self, container_id: &str) -> DcResult<serde_json::Value> {
        validate_identifier(container_id, "Container ID")?;
        let out = self.run_cli_detailed(&["inspect", container_id.trim()], CLI_DEFAULT_TIMEOUT)?;
        serde_json::from_str(&out.stdout).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Failed to parse container inspect JSON: {err}"),
            )
        })
    }

    /// Collects a one-shot stats snapshot for all running containers.
    pub fn container_stats(&self) -> DcResult<Vec<ContainerStats>> {
        let out = self.run_cli_detailed(
            &["stats", "--no-stream", "--format", "{{json .}}"],
            CLI_DEFAULT_TIMEOUT,
        )?;
        parse_stats_json(&out.stdout)
    }

    /// Lists local container images.
    pub fn list_images(&self) -> DcResult<Vec<ImageInfo>> {
        let out = self.run_cli_detailed(
            &[
                "images",
                "--digests",
                "--no-trunc",
                "--format",
                "{{json .}}",
            ],
            CLI_DEFAULT_TIMEOUT,
        )?;
        parse_images_json(&out.stdout)
    }

    /// Pulls a container image reference synchronously.
    pub fn pull_image(&self, image_ref: &str) -> DcResult<String> {
        validate_identifier(image_ref, "Image reference")?;
        Ok(self
            .run_cli_detailed(&["pull", image_ref.trim()], CLI_LONG_TIMEOUT)?
            .display_text())
    }

    /// Builds a Docker image from a Dockerfile and context directory synchronously.
    pub fn build_image(
        &self,
        dockerfile_path: &Path,
        context_dir: &Path,
        tag: &str,
    ) -> DcResult<String> {
        let args = build_dockerfile_build_args(dockerfile_path, context_dir, tag)?;
        Ok(self.run_cli_owned(&args, CLI_LONG_TIMEOUT)?.display_text())
    }

    /// Removes a local container image.
    pub fn remove_image(&self, image_id: &str, force: bool) -> DcResult<String> {
        validate_identifier(image_id, "Image ID")?;
        let out = if force {
            self.run_cli_detailed(&["rmi", "-f", image_id.trim()], CLI_DEFAULT_TIMEOUT)?
        } else {
            self.run_cli_detailed(&["rmi", image_id.trim()], CLI_DEFAULT_TIMEOUT)?
        };
        Ok(out.display_text())
    }

    /// Prunes unused local container images.
    pub fn prune_images(&self) -> DcResult<String> {
        Ok(self
            .run_cli_detailed(&["image", "prune", "-f"], CLI_DEFAULT_TIMEOUT)?
            .display_text())
    }

    /// Lists local volumes.
    pub fn list_volumes(&self) -> DcResult<Vec<VolumeInfo>> {
        let out = self.run_cli_detailed(
            &["volume", "ls", "--format", "{{json .}}"],
            CLI_DEFAULT_TIMEOUT,
        )?;
        parse_volumes_json(&out.stdout)
    }

    /// Removes a local volume by name.
    pub fn remove_volume(&self, name: &str) -> DcResult<String> {
        validate_identifier(name, "Volume name")?;
        Ok(self
            .run_cli_detailed(&["volume", "rm", name.trim()], CLI_DEFAULT_TIMEOUT)?
            .display_text())
    }

    /// Lists local networks.
    pub fn list_networks(&self) -> DcResult<Vec<NetworkInfo>> {
        let out = self.run_cli_detailed(
            &["network", "ls", "--no-trunc", "--format", "{{json .}}"],
            CLI_DEFAULT_TIMEOUT,
        )?;
        parse_networks_json(&out.stdout)
    }

    /// Removes a local network by ID or name.
    pub fn remove_network(&self, id_or_name: &str) -> DcResult<String> {
        validate_identifier(id_or_name, "Network identifier")?;
        Ok(self
            .run_cli_detailed(&["network", "rm", id_or_name.trim()], CLI_DEFAULT_TIMEOUT)?
            .display_text())
    }

    /// Executes a Docker Compose action on the given compose file and optional service.
    pub fn run_compose(
        &self,
        compose_file: &Path,
        action: ComposeAction,
        service: Option<&str>,
    ) -> DcResult<String> {
        let args = build_compose_args(compose_file, action, service, &[])?;
        Ok(self.run_cli_owned(&args, CLI_LONG_TIMEOUT)?.display_text())
    }

    /// Streams live container logs (`docker logs -f --tail <n> <id>`) until cancelled or EOF.
    pub async fn stream_container_logs<F>(
        &self,
        stream_id: &str,
        container_id: &str,
        tail: usize,
        follow: bool,
        cancel: Arc<AtomicBool>,
        on_event: F,
    ) -> DcResult<()>
    where
        F: FnMut(DockerStreamEvent) + Send,
    {
        validate_identifier(container_id, "Container ID")?;
        let mut args = vec!["logs".to_string()];
        if follow {
            args.push("-f".to_string());
        }
        args.push("--tail".to_string());
        args.push(tail.clamp(1, 10_000).to_string());
        args.push(container_id.trim().to_string());
        self.stream_cli_process(stream_id, &args, cancel, on_event)
            .await
    }

    /// Streams `docker pull <image>` progress output until complete or cancelled.
    pub async fn stream_pull_image<F>(
        &self,
        stream_id: &str,
        image_ref: &str,
        cancel: Arc<AtomicBool>,
        on_event: F,
    ) -> DcResult<String>
    where
        F: FnMut(DockerStreamEvent) + Send,
    {
        validate_identifier(image_ref, "Image reference")?;
        let args = vec!["pull".to_string(), image_ref.trim().to_string()];
        let mut collected = Vec::new();
        let mut user_cb = on_event;
        self.stream_cli_process(stream_id, &args, cancel, |ev| {
            if let DockerStreamEvent::Stdout { ref line, .. }
            | DockerStreamEvent::Stderr { ref line, .. } = ev
            {
                collected.push(line.clone());
            }
            user_cb(ev);
        })
        .await?;
        Ok(collected.join("\n"))
    }

    /// Streams `docker build -f <dockerfile> -t <tag> <context>` output until complete or cancelled.
    pub async fn stream_build_image<F>(
        &self,
        stream_id: &str,
        dockerfile_path: &Path,
        context_dir: &Path,
        tag: &str,
        cancel: Arc<AtomicBool>,
        on_event: F,
    ) -> DcResult<String>
    where
        F: FnMut(DockerStreamEvent) + Send,
    {
        let args = build_dockerfile_build_args(dockerfile_path, context_dir, tag)?;
        let mut collected = Vec::new();
        let mut user_cb = on_event;
        self.stream_cli_process(stream_id, &args, cancel, |ev| {
            if let DockerStreamEvent::Stdout { ref line, .. }
            | DockerStreamEvent::Stderr { ref line, .. } = ev
            {
                collected.push(line.clone());
            }
            user_cb(ev);
        })
        .await?;
        Ok(collected.join("\n"))
    }

    /// Streams periodic live `docker stats --no-stream --format "{{json .}}"` snapshots until cancelled.
    pub async fn stream_container_stats<F>(
        &self,
        interval_ms: u64,
        cancel: Arc<AtomicBool>,
        mut on_stats: F,
    ) -> DcResult<()>
    where
        F: FnMut(Vec<ContainerStats>) + Send,
    {
        let delay = Duration::from_millis(interval_ms.clamp(500, 30_000));
        while !cancel.load(Ordering::Relaxed) {
            let client = self.clone();
            let batch = tokio::task::spawn_blocking(move || client.container_stats())
                .await
                .map_err(|err| {
                    DcError::new(DcErrorCode::Internal, format!("Stats task error: {err}"))
                })?;
            match batch {
                Ok(stats) => on_stats(stats),
                Err(_) => break,
            }
            let steps = (delay.as_millis() / 100).max(1);
            for _ in 0..steps {
                if cancel.load(Ordering::Relaxed) {
                    return Ok(());
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
        Ok(())
    }

    async fn stream_cli_process<F>(
        &self,
        stream_id: &str,
        args: &[String],
        cancel: Arc<AtomicBool>,
        mut on_event: F,
    ) -> DcResult<()>
    where
        F: FnMut(DockerStreamEvent) + Send,
    {
        let mut cmd = AsyncCommand::new(&self.binary);
        cmd.args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        self.apply_socket_env_async(&mut cmd);

        let mut child = cmd.spawn().map_err(|err| {
            let code = if err.kind() == std::io::ErrorKind::NotFound {
                DcErrorCode::NotFound
            } else {
                DcErrorCode::IoError
            };
            DcError::new(code, format!("Failed to spawn '{}': {err}", self.binary))
        })?;

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let (tx, mut rx) = tokio::sync::mpsc::channel::<DockerStreamEvent>(256);

        if let Some(out) = stdout {
            let tx_out = tx.clone();
            let sid = stream_id.to_owned();
            tokio::spawn(async move {
                let mut reader = BufReader::new(out).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    if tx_out
                        .send(DockerStreamEvent::Stdout {
                            stream_id: sid.clone(),
                            line,
                        })
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            });
        }
        if let Some(err) = stderr {
            let tx_err = tx.clone();
            let sid = stream_id.to_owned();
            tokio::spawn(async move {
                let mut reader = BufReader::new(err).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    if tx_err
                        .send(DockerStreamEvent::Stderr {
                            stream_id: sid.clone(),
                            line,
                        })
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            });
        }
        drop(tx);

        loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = child.kill().await;
                let _ = child.wait().await;
                on_event(DockerStreamEvent::Done {
                    stream_id: stream_id.to_owned(),
                    exit_code: 0,
                    message: "Stream stopped".to_owned(),
                });
                return Ok(());
            }
            match tokio::time::timeout(Duration::from_millis(120), rx.recv()).await {
                Ok(Some(ev)) => on_event(ev),
                Ok(None) => break,
                Err(_) => continue,
            }
        }

        let status = child.wait().await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed waiting for '{}': {err}", self.binary),
            )
        })?;
        let code = status.code().unwrap_or(-1);
        on_event(DockerStreamEvent::Done {
            stream_id: stream_id.to_owned(),
            exit_code: code,
            message: if status.success() {
                "Completed".to_owned()
            } else {
                format!("Exited with status {code}")
            },
        });
        if !status.success() {
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("{} exited with status {code}", self.binary),
            ));
        }
        Ok(())
    }

    /// Runs the CLI command with bounded timeout and returns `stdout` and `stderr` strictly separated.
    pub fn run_cli_detailed(&self, args: &[&str], timeout: Duration) -> DcResult<CliOutput> {
        let mut cmd = Command::new(&self.binary);
        cmd.args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        self.apply_socket_env(&mut cmd);

        let mut child = cmd.spawn().map_err(|err| {
            let code = if err.kind() == std::io::ErrorKind::NotFound {
                DcErrorCode::NotFound
            } else {
                DcErrorCode::IoError
            };
            DcError::new(code, format!("Failed to execute '{}': {err}", self.binary))
        })?;

        let stdout_pipe = child.stdout.take();
        let stderr_pipe = child.stderr.take();
        let stdout_handle = std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut pipe) = stdout_pipe {
                let _ = pipe.read_to_end(&mut buf);
            }
            buf
        });
        let stderr_handle = std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut pipe) = stderr_pipe {
                let _ = pipe.read_to_end(&mut buf);
            }
            buf
        });

        let started = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {
                    if started.elapsed() >= timeout {
                        let _ = child.kill();
                        let _ = child.wait();
                        let _ = stdout_handle.join();
                        let _ = stderr_handle.join();
                        return Err(DcError::new(
                            DcErrorCode::Cancelled,
                            format!(
                                "Command '{} {}' timed out after {}s",
                                self.binary,
                                args.first().copied().unwrap_or_default(),
                                timeout.as_secs()
                            ),
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(err) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(DcError::new(
                        DcErrorCode::IoError,
                        format!("Failed waiting for '{}': {err}", self.binary),
                    ));
                }
            }
        };

        let stdout_bytes = stdout_handle.join().unwrap_or_default();
        let stderr_bytes = stderr_handle.join().unwrap_or_default();
        let stdout = String::from_utf8_lossy(&stdout_bytes).into_owned();
        let stderr = String::from_utf8_lossy(&stderr_bytes).into_owned();

        if !status.success() {
            let detail = if stderr.trim().is_empty() {
                if stdout.trim().is_empty() {
                    format!("Command exited with status {status}")
                } else {
                    stdout.trim().to_string()
                }
            } else {
                stderr.trim().to_string()
            };
            return Err(DcError::new(DcErrorCode::IoError, detail));
        }

        // Never copy `stderr` into `stdout`! Callers parsing JSON read `.stdout` only.
        Ok(CliOutput { stdout, stderr })
    }

    fn run_cli_owned(&self, args: &[String], timeout: Duration) -> DcResult<CliOutput> {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.run_cli_detailed(&refs, timeout)
    }

    fn resolved_docker_host(&self) -> Option<String> {
        if let Some(socket) = &self.socket_path {
            if socket.starts_with("unix://")
                || socket.starts_with("npipe://")
                || socket.starts_with("tcp://")
                || socket.starts_with("ssh://")
            {
                return Some(socket.clone());
            } else if socket.starts_with('/') {
                return Some(format!("unix://{socket}"));
            } else if socket.starts_with(r"\\.\pipe\") {
                return Some(format!("npipe://{socket}"));
            }
        }
        None
    }

    fn apply_socket_env(&self, cmd: &mut Command) {
        if let Some(host) = self.resolved_docker_host() {
            cmd.env("DOCKER_HOST", host);
        }
    }

    fn apply_socket_env_async(&self, cmd: &mut AsyncCommand) {
        if let Some(host) = self.resolved_docker_host() {
            cmd.env("DOCKER_HOST", host);
        }
    }
}

/// Returns the default path to `registries.json` inside Dev Commander's config directory.
pub fn default_registries_path() -> PathBuf {
    default_config_dir().join(REGISTRIES_FILE_NAME)
}

/// Loads configured container registries from `path`, returning an empty list if not yet created.
pub fn load_registries(path: &Path) -> DcResult<Vec<RegistryConfig>> {
    let loaded: Option<Vec<RegistryConfig>> = read_json_optional(path)?;
    Ok(loaded.unwrap_or_default())
}

/// Atomically persists configured container registries to `path` via `dc_core::atomic_write_json`.
pub fn save_registries(path: &Path, registries: &[RegistryConfig]) -> DcResult<()> {
    for reg in registries {
        validate_registry_config(reg)?;
    }
    atomic_write_json(path, &registries)
}

/// Inserts or updates a registry entry in `path` and returns the updated list.
pub fn upsert_registry(path: &Path, registry: RegistryConfig) -> DcResult<Vec<RegistryConfig>> {
    validate_registry_config(&registry)?;
    let mut list = load_registries(path)?;
    if let Some(existing) = list.iter_mut().find(|r| r.id == registry.id) {
        *existing = registry;
    } else {
        list.push(registry);
    }
    save_registries(path, &list)?;
    Ok(list)
}

/// Removes a registry by ID from `path` and returns the remaining list.
pub fn remove_registry(path: &Path, registry_id: &str) -> DcResult<Vec<RegistryConfig>> {
    let mut list = load_registries(path)?;
    list.retain(|r| r.id != registry_id);
    save_registries(path, &list)?;
    Ok(list)
}

fn validate_registry_config(reg: &RegistryConfig) -> DcResult<()> {
    if reg.id.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Registry id must not be empty",
        ));
    }
    if reg.name.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Registry name must not be empty",
        ));
    }
    if reg.url.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Registry URL must not be empty",
        ));
    }
    Ok(())
}
