use crate::models::{DaemonRuntime, DaemonStatus};
#[cfg(unix)]
use std::path::{Path, PathBuf};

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
    if let Some(pipe_name) = endpoint.strip_prefix(r"\\.\pipe\")
        && let Ok(entries) = std::fs::read_dir(r"\\.\pipe\")
    {
        return entries.flatten().any(|e| {
            e.file_name()
                .to_string_lossy()
                .eq_ignore_ascii_case(pipe_name)
        });
    }
    std::fs::symlink_metadata(endpoint).is_ok()
}
