use crate::models::{
    ComposeAction, ContainerAction, ContainerInfo, ContainerStats, DaemonRuntime, DaemonStatus,
    ImageInfo, NetworkInfo, RegistryConfig, VolumeInfo,
};
use crate::parser::{
    parse_containers_json, parse_images_json, parse_networks_json, parse_stats_json,
    parse_volumes_json,
};
use dc_core::{
    DcError, DcErrorCode, DcResult, atomic_write_json, default_config_dir, read_json_optional,
};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Filename used to persist configured container registries under the Dev Commander config dir.
pub const REGISTRIES_FILE_NAME: &str = "registries.json";

const OFFLINE_HINT: &str = "No local Docker or Podman daemon detected. Start Docker Desktop, OrbStack, Colima, or Podman and click Retry.";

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
                    "DOCKER_HOST points to '{}' which is not reachable. Start the daemon and click Retry.",
                    host
                ),
            };
        }

        // Remote TCP / SSH DOCKER_HOST endpoints are considered configured.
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
    Path::new(endpoint).exists()
}

/// Validates a container ID or name to prevent flag/shell injection.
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
    let file_str = compose_file.to_string_lossy().trim().to_string();
    if file_str.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Compose file path must not be empty",
        ));
    }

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
        if !trimmed.is_empty() {
            args.push(trimmed.to_string());
        }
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
    let df_str = dockerfile_path.to_string_lossy().trim().to_string();
    let ctx_str = context_dir.to_string_lossy().trim().to_string();
    if df_str.is_empty() || ctx_str.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            "Dockerfile and build context paths must not be empty",
        ));
    }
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

/// Blocking CLI adapter for Docker / Podman daemons (designed to run inside `tokio::task::spawn_blocking`).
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

    /// Returns the detected daemon status, enriching it with server version when reachable.
    /// Never panics when no daemon or CLI binary is present.
    pub fn daemon_status(&self) -> DaemonStatus {
        let mut status = detect_daemon_status();
        if !status.available {
            return status;
        }

        match self.run_cli(&["version", "--format", "{{.Server.Version}}"]) {
            Ok(stdout) => {
                let ver = stdout.trim();
                if !ver.is_empty() {
                    status.version = Some(ver.to_string());
                }
                status
            }
            Err(err) => DaemonStatus {
                available: false,
                runtime: DaemonRuntime::Unavailable,
                socket_path: status.socket_path,
                version: None,
                message: format!(
                    "Container runtime socket found, but daemon did not respond: {}. Click Retry after starting the daemon.",
                    err.message
                ),
            },
        }
    }

    /// Lists running containers (or all containers when `include_all` is true).
    pub fn list_containers(&self, include_all: bool) -> DcResult<Vec<ContainerInfo>> {
        let args: &[&str] = if include_all {
            &["ps", "-a", "--no-trunc", "--format", "json"]
        } else {
            &["ps", "--no-trunc", "--format", "json"]
        };
        let stdout = self.run_cli(args)?;
        parse_containers_json(&stdout)
    }

    /// Executes a lifecycle action (`start`, `stop`, `restart`, `pause`, `unpause`, `rm`) on a container.
    pub fn container_action(
        &self,
        container_id: &str,
        action: ContainerAction,
        force: bool,
    ) -> DcResult<String> {
        let args = build_container_action_args(container_id, action, force)?;
        self.run_cli_owned(&args)
    }

    /// Reads the trailing `tail` log lines of a container.
    pub fn container_logs(&self, container_id: &str, tail: usize) -> DcResult<String> {
        validate_identifier(container_id, "Container ID")?;
        let tail_str = tail.clamp(1, 10_000).to_string();
        self.run_cli(&["logs", "--tail", &tail_str, container_id.trim()])
    }

    /// Returns parsed `docker inspect` JSON for a container.
    pub fn inspect_container(&self, container_id: &str) -> DcResult<serde_json::Value> {
        validate_identifier(container_id, "Container ID")?;
        let stdout = self.run_cli(&["inspect", container_id.trim()])?;
        serde_json::from_str(&stdout).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Failed to parse container inspect JSON: {err}"),
            )
        })
    }

    /// Collects a one-shot stats snapshot for all running containers.
    pub fn container_stats(&self) -> DcResult<Vec<ContainerStats>> {
        let stdout = self.run_cli(&["stats", "--no-stream", "--format", "json"])?;
        parse_stats_json(&stdout)
    }

    /// Lists local container images.
    pub fn list_images(&self) -> DcResult<Vec<ImageInfo>> {
        let stdout = self.run_cli(&["images", "--digests", "--no-trunc", "--format", "json"])?;
        parse_images_json(&stdout)
    }

    /// Pulls a container image reference.
    pub fn pull_image(&self, image_ref: &str) -> DcResult<String> {
        validate_identifier(image_ref, "Image reference")?;
        self.run_cli(&["pull", image_ref.trim()])
    }

    /// Removes a local container image.
    pub fn remove_image(&self, image_id: &str, force: bool) -> DcResult<String> {
        validate_identifier(image_id, "Image ID")?;
        if force {
            self.run_cli(&["rmi", "-f", image_id.trim()])
        } else {
            self.run_cli(&["rmi", image_id.trim()])
        }
    }

    /// Prunes unused local container images.
    pub fn prune_images(&self) -> DcResult<String> {
        self.run_cli(&["image", "prune", "-f"])
    }

    /// Lists local volumes.
    pub fn list_volumes(&self) -> DcResult<Vec<VolumeInfo>> {
        let stdout = self.run_cli(&["volume", "ls", "--format", "json"])?;
        parse_volumes_json(&stdout)
    }

    /// Removes a local volume by name.
    pub fn remove_volume(&self, name: &str) -> DcResult<String> {
        validate_identifier(name, "Volume name")?;
        self.run_cli(&["volume", "rm", name.trim()])
    }

    /// Lists local networks.
    pub fn list_networks(&self) -> DcResult<Vec<NetworkInfo>> {
        let stdout = self.run_cli(&["network", "ls", "--no-trunc", "--format", "json"])?;
        parse_networks_json(&stdout)
    }

    /// Removes a local network by ID or name.
    pub fn remove_network(&self, id_or_name: &str) -> DcResult<String> {
        validate_identifier(id_or_name, "Network identifier")?;
        self.run_cli(&["network", "rm", id_or_name.trim()])
    }

    /// Executes a Docker Compose action on the given compose file and optional service.
    pub fn run_compose(
        &self,
        compose_file: &Path,
        action: ComposeAction,
        service: Option<&str>,
    ) -> DcResult<String> {
        let args = build_compose_args(compose_file, action, service, &[])?;
        self.run_cli_owned(&args)
    }

    fn run_cli(&self, args: &[&str]) -> DcResult<String> {
        let mut cmd = Command::new(&self.binary);
        cmd.args(args);
        self.apply_socket_env(&mut cmd);

        let output = cmd.output().map_err(|err| {
            let code = if err.kind() == std::io::ErrorKind::NotFound {
                DcErrorCode::NotFound
            } else {
                DcErrorCode::IoError
            };
            DcError::new(code, format!("Failed to execute '{}': {err}", self.binary))
        })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let detail = if stderr.is_empty() {
                format!("Command exited with status {}", output.status)
            } else {
                stderr
            };
            return Err(DcError::new(DcErrorCode::IoError, detail));
        }

        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        if stdout.trim().is_empty() {
            Ok(String::from_utf8_lossy(&output.stderr).into_owned())
        } else {
            Ok(stdout)
        }
    }

    fn run_cli_owned(&self, args: &[String]) -> DcResult<String> {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.run_cli(&refs)
    }

    fn apply_socket_env(&self, cmd: &mut Command) {
        if std::env::var_os("DOCKER_HOST").is_some() {
            return;
        }
        if let Some(socket) = &self.socket_path {
            if socket.starts_with("unix://")
                || socket.starts_with("npipe://")
                || socket.starts_with("tcp://")
                || socket.starts_with("ssh://")
            {
                cmd.env("DOCKER_HOST", socket);
            } else if socket.starts_with('/') {
                cmd.env("DOCKER_HOST", format!("unix://{socket}"));
            } else if socket.starts_with(r"\\.\pipe\") {
                cmd.env("DOCKER_HOST", format!("npipe://{socket}"));
            }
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
