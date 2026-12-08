use serde::{Deserialize, Serialize};

/// Detected local container runtime powering Docker-compatible operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum DaemonRuntime {
    DockerDesktop,
    OrbStack,
    Colima,
    Podman,
    NativeDocker,
    Unavailable,
}

impl DaemonRuntime {
    /// Human-readable label shown in the IDE Docker status header.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::DockerDesktop => "Docker Desktop",
            Self::OrbStack => "OrbStack",
            Self::Colima => "Colima",
            Self::Podman => "Podman",
            Self::NativeDocker => "Docker Engine",
            Self::Unavailable => "Offline",
        }
    }

    /// Default CLI binary associated with this runtime.
    pub fn default_binary(self) -> &'static str {
        match self {
            Self::Podman => "podman",
            _ => "docker",
        }
    }
}

/// Availability and endpoint summary of the local container daemon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DaemonStatus {
    pub available: bool,
    pub runtime: DaemonRuntime,
    pub socket_path: Option<String>,
    pub version: Option<String>,
    pub message: String,
}

/// Normalized lifecycle state of a container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ContainerState {
    Running,
    Exited,
    Paused,
    Created,
    Restarting,
}

impl ContainerState {
    /// Maps Docker CLI `State` or `Status` strings into a normalized `ContainerState`.
    pub fn from_docker_str(raw: &str) -> Self {
        let lower = raw.trim().to_ascii_lowercase();
        if lower == "running" || lower.starts_with("up ") || lower == "up" {
            Self::Running
        } else if lower == "paused" || lower.contains("(paused)") {
            Self::Paused
        } else if lower == "restarting" || lower.starts_with("restarting") {
            Self::Restarting
        } else if lower == "created" {
            Self::Created
        } else {
            Self::Exited
        }
    }
}

/// Container summary row rendered in the Docker Explorer Containers table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ContainerInfo {
    pub id: String,
    pub short_id: String,
    pub name: String,
    pub image: String,
    pub state: ContainerState,
    pub status: String,
    pub ports: Vec<String>,
    pub created_at: String,
    pub compose_project: Option<String>,
    pub compose_service: Option<String>,
}

/// Snapshot of live CPU, memory, network, and block I/O metrics for a container.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContainerStats {
    pub container_id: String,
    pub name: String,
    pub cpu_percent: f64,
    pub mem_usage: String,
    pub mem_percent: f64,
    pub net_io: String,
    pub block_io: String,
    pub pids: u64,
}

/// Local container image summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageInfo {
    pub id: String,
    pub repository: String,
    pub tag: String,
    pub size: String,
    pub created_since: String,
    pub digest: Option<String>,
}

/// Local Docker volume summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VolumeInfo {
    pub name: String,
    pub driver: String,
    pub mountpoint: String,
    pub scope: String,
}

/// Local Docker network summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkInfo {
    pub id: String,
    pub name: String,
    pub driver: String,
    pub scope: String,
    pub internal: bool,
}

/// Service definition extracted from `docker-compose.yml` or `compose.yaml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ComposeService {
    pub name: String,
    pub image: Option<String>,
    pub build_context: Option<String>,
    pub ports: Vec<String>,
    pub line_number: usize,
    pub container_name: Option<String>,
    pub depends_on: Vec<String>,
}

/// Discovered Compose stack file in a workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ComposeProject {
    pub name: String,
    pub file_path: String,
    pub services: Vec<ComposeService>,
}

/// Supported Docker Compose subcommands invoked from the IDE.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ComposeAction {
    Up,
    Down,
    Restart,
    Logs,
    Build,
    Pull,
}

/// Supported container registry provider types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(rename = "DockerRegistryKind")]
#[serde(rename_all = "camelCase")]
pub enum RegistryKind {
    DockerHub,
    Ghcr,
    GitLab,
    Private,
}

/// Persisted container registry connection metadata (stored in `registries.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RegistryConfig {
    pub id: String,
    pub name: String,
    pub kind: RegistryKind,
    pub url: String,
    pub username: Option<String>,
    pub namespace: Option<String>,
    pub enabled: bool,
}

/// Tag metadata returned by a container registry for a repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryTag {
    pub name: String,
    pub digest: Option<String>,
    pub size_bytes: Option<u64>,
    pub pushed_at: Option<String>,
}

/// Repository entry inside a configured container registry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegistryRepository {
    pub registry_id: String,
    pub name: String,
    pub full_name: String,
    pub tags: Vec<RegistryTag>,
}

/// Lifecycle actions executable against a single container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ContainerAction {
    Start,
    Stop,
    Restart,
    Pause,
    Unpause,
    Remove,
}

impl ContainerAction {
    /// Returns the Docker CLI subcommand for this action.
    pub fn as_docker_subcommand(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
            Self::Pause => "pause",
            Self::Unpause => "unpause",
            Self::Remove => "rm",
        }
    }
}

/// Request payload for launching a container from an image (`docker run`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ContainerRunRequest {
    pub image: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub name: Option<String>,
    #[serde(default)]
    pub ports: Vec<String>,
    #[serde(default)]
    pub env: Vec<String>,
    #[serde(default = "default_detach")]
    pub detach: bool,
}

const fn default_detach() -> bool {
    true
}

/// Streaming event emitted during `docker logs -f`, `docker pull`, or `docker build`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DockerStreamEvent {
    Stdout {
        stream_id: String,
        line: String,
    },
    Stderr {
        stream_id: String,
        line: String,
    },
    Progress {
        stream_id: String,
        message: String,
    },
    Done {
        stream_id: String,
        exit_code: i32,
        message: String,
    },
    Error {
        stream_id: String,
        message: String,
    },
}
