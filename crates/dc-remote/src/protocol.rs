//! Shared wire protocol and IPC DTOs for Dev Commander Remote Workspaces (`dc-server`).
//!
//! All control commands and multiplexed event streams flow over a single NDJSON stdio channel
//! tagged with `"dcRemoteFrame": 1` so login-shell MOTD/banner lines are safely skipped before
//! the server's `Ready` frame.

use dc_core::{DcError, DcErrorCode, DcResult, build_remote_trust_uri};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Wire protocol version negotiated during `sys.handshake`.
pub const REMOTE_PROTOCOL_VERSION: u32 = 1;

/// Expected `dc-server` package version matching this client build.
pub const REMOTE_SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Hard upper bound for a single framed JSON-RPC message (16 MiB).
pub const MAX_WIRE_FRAME_BYTES: usize = 16 * 1024 * 1024;

/// High-level remote target kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum RemoteTargetKind {
    #[default]
    Local,
    Ssh,
    DevContainer,
    Wsl,
    DirectStdio,
}

/// Lifecycle phase of the active remote workspace connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum RemoteConnectionPhase {
    #[default]
    Local,
    Connecting,
    Connected,
    Reconnecting,
    Disconnected,
}

/// Concrete remote target specification for SSH, Dev Container, WSL, or direct stdio `dc-server`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum RemoteTargetSpec {
    Ssh {
        host_alias: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        host_name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        user: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        port: Option<u16>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        identity_file: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        proxy_jump: Option<String>,
        #[serde(default)]
        forward_agent: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        ssh_config_file: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        remote_server_path: Option<String>,
    },
    DevContainer {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        container_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        config_path: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        local_workspace_root: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        image: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        remote_user: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        remote_server_path: Option<String>,
    },
    Wsl {
        distro: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        user: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        remote_server_path: Option<String>,
    },
    DirectStdio {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional = nullable)]
        server_binary: Option<String>,
        #[serde(default)]
        extra_args: Vec<String>,
    },
}

impl RemoteTargetSpec {
    pub fn kind(&self) -> RemoteTargetKind {
        match self {
            Self::Ssh { .. } => RemoteTargetKind::Ssh,
            Self::DevContainer { .. } => RemoteTargetKind::DevContainer,
            Self::Wsl { .. } => RemoteTargetKind::Wsl,
            Self::DirectStdio { .. } => RemoteTargetKind::DirectStdio,
        }
    }

    pub fn trust_scheme(&self) -> &'static str {
        match self {
            Self::Ssh { .. } => "ssh",
            Self::DevContainer { .. } => "devcontainer",
            Self::Wsl { .. } => "wsl",
            Self::DirectStdio { .. } => "direct",
        }
    }

    /// Returns a validated, URL-safe authority segment identifying this remote target.
    pub fn authority(&self) -> String {
        match self {
            Self::Ssh { host_alias, .. } => sanitize_authority(host_alias, "ssh-host"),
            Self::DevContainer {
                container_id, name, ..
            } => {
                // Always prefer the stable Dev Container identifier (`name`) over an ephemeral
                // Docker container ID so Workspace Trust survives container creation/restarts.
                let raw = if !name.trim().is_empty() {
                    name.as_str()
                } else {
                    container_id
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or("devcontainer")
                };
                sanitize_authority(raw, "devcontainer")
            }
            Self::Wsl { distro, .. } => sanitize_authority(distro, "wsl"),
            Self::DirectStdio { label, .. } => {
                sanitize_authority(label.as_deref().unwrap_or("local-server"), "local-server")
            }
        }
    }

    /// Builds the canonical Workspace Trust URI (`remote://<scheme>/<authority>/<path>`).
    pub fn trust_uri(&self, remote_path: &str) -> DcResult<String> {
        let auth = match self {
            Self::Ssh { host_alias, .. } => host_alias.trim().to_string(),
            Self::DevContainer { .. } | Self::Wsl { .. } | Self::DirectStdio { .. } => {
                self.authority()
            }
        };
        build_remote_trust_uri(self.trust_scheme(), &auth, remote_path)
    }

    /// Human-readable status-bar label (`SSH: host`, `Dev Container: name`, `WSL: distro`).
    pub fn display_label(&self) -> String {
        match self {
            Self::Ssh { host_alias, .. } => format!("SSH: {}", host_alias.trim()),
            Self::DevContainer { name, .. } => format!("Dev Container: {}", name.trim()),
            Self::Wsl { distro, .. } => format!("WSL: {}", distro.trim()),
            Self::DirectStdio { label, .. } => {
                let name = label
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("dc-server");
                format!("Remote: {name}")
            }
        }
    }
}

fn sanitize_authority(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | ':' | '@' | '-') {
                ch
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_start_matches('-').trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

/// Request payload for `remote_connect_workspace`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RemoteConnectRequest {
    pub target: RemoteTargetSpec,
    pub remote_path: String,
    #[serde(default = "default_true")]
    pub auto_bootstrap: bool,
    #[serde(default = "default_true")]
    pub allow_version_upgrade: bool,
    #[serde(default = "default_true")]
    pub auto_forward_ports: bool,
}

fn default_true() -> bool {
    true
}

/// Snapshot of the active remote workspace connection reported to the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RemoteConnectionStatusDto {
    pub kind: RemoteTargetKind,
    pub phase: RemoteConnectionPhase,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub authority: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub remote_workspace_root: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub trust_uri: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub target: Option<RemoteTargetSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub server_version: Option<String>,
    pub client_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub target_platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub server_pid: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub last_error: Option<String>,
    pub protected_dirty_buffers: usize,
    pub forwarded_ports_count: usize,
    pub workspace_trusted: bool,
}

impl RemoteConnectionStatusDto {
    pub fn local() -> Self {
        Self {
            kind: RemoteTargetKind::Local,
            phase: RemoteConnectionPhase::Local,
            label: "Local".to_string(),
            authority: None,
            remote_workspace_root: None,
            trust_uri: None,
            target: None,
            server_version: None,
            client_version: REMOTE_SERVER_VERSION.to_string(),
            target_platform: None,
            server_pid: None,
            last_error: None,
            protected_dirty_buffers: 0,
            forwarded_ports_count: 0,
            workspace_trusted: false,
        }
    }
}

/// Directory entry returned when browsing folders on a remote host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RemoteDirEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
}

/// Persisted recently opened remote project entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RemoteRecentProject {
    pub id: String,
    pub name: String,
    pub label: String,
    pub trust_uri: String,
    pub remote_path: String,
    pub target: RemoteTargetSpec,
    pub last_opened_ms: u64,
}

/// Automatically or manually forwarded port from the remote workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RemotePortForwardInfo {
    pub remote_port: u16,
    pub local_port: u16,
    pub protocol: String,
    pub process_name: String,
    pub local_url: String,
    pub auto_forwarded: bool,
    pub active: bool,
}

/// Result of verifying / bootstrapping / upgrading `dc-server` on a remote host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RemoteBootstrapReport {
    pub target_platform: String,
    pub remote_binary_path: String,
    pub client_version: String,
    pub server_version: String,
    pub sha256: String,
    pub uploaded: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub upgraded_from_version: Option<String>,
}

/// Local safety copy of an unsaved remote editor buffer used for lossless reconnect re-hydration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RemoteDirtyBufferSnapshot {
    pub buffer_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub path: Option<String>,
    pub content: String,
    pub language: String,
    pub caret_line: usize,
    pub caret_col: usize,
    pub revision: u64,
}

/// Outcome of reconnecting an interrupted remote workspace session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RemoteReconnectResult {
    pub status: RemoteConnectionStatusDto,
    pub restored_buffers: usize,
    pub restored_buffer_paths: Vec<String>,
    pub restored_ports: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub upgraded_from_version: Option<String>,
}

/// Detected WSL distribution entry (populated on Windows, honestly empty on macOS/Linux).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct WslDistroInfo {
    pub name: String,
    pub state: String,
    pub wsl_version: u8,
    pub is_default: bool,
}

/// Streaming lifecycle events delivered from Rust to the Angular workbench over a Tauri `Channel`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum RemoteLifecycleEvent {
    StateChanged {
        status: RemoteConnectionStatusDto,
    },
    BootstrapProgress {
        stage: String,
        message: String,
    },
    Disconnected {
        reason: String,
        protected_dirty_buffers: usize,
        dirty_paths: Vec<String>,
    },
    Reconnected {
        status: RemoteConnectionStatusDto,
        restored_buffers: usize,
        restored_ports: usize,
    },
    PortsUpdated {
        ports: Vec<RemotePortForwardInfo>,
    },
}

/// Initial handshake metadata emitted by `dc-server` on startup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerReadyInfo {
    pub protocol_version: u32,
    pub server_version: String,
    pub os: String,
    pub arch: String,
    pub pid: u32,
    pub workspace_root: String,
    #[serde(default)]
    pub capabilities: Vec<String>,
}

/// Multiplexed event pushed by `dc-server` to the local client.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteWireEvent {
    pub stream: String,
    pub session_id: String,
    pub payload: Value,
}

/// Wire-level message framed with `"dcRemoteFrame": 1` over the multiplexed stdio transport.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum WirePayload {
    Ready(ServerReadyInfo),
    Request {
        id: u64,
        method: String,
        #[serde(default)]
        params: Value,
    },
    Response {
        id: u64,
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        result: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<DcError>,
    },
    Event(RemoteWireEvent),
    Cancel {
        request_id: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireEnvelope {
    pub dc_remote_frame: u32,
    #[serde(flatten)]
    pub payload: WirePayload,
}

impl WireEnvelope {
    pub fn new(payload: WirePayload) -> Self {
        Self {
            dc_remote_frame: REMOTE_PROTOCOL_VERSION,
            payload,
        }
    }
}

/// Serializes a wire frame as a single newline-terminated JSON line with size enforcement.
pub fn encode_wire_frame(payload: &WirePayload) -> DcResult<String> {
    let envelope = WireEnvelope {
        dc_remote_frame: REMOTE_PROTOCOL_VERSION,
        payload: payload.clone(),
    };
    let mut json = serde_json::to_string(&envelope).map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("Failed to encode remote wire frame: {err}"),
        )
    })?;
    if json.len() > MAX_WIRE_FRAME_BYTES {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "Remote wire frame exceeds maximum limit ({} > {MAX_WIRE_FRAME_BYTES} bytes)",
                json.len()
            ),
        ));
    }
    json.push('\n');
    Ok(json)
}

/// Attempts to decode a line as a framed `dc-server` message.
///
/// Returns `Ok(None)` for non-protocol lines (such as SSH MOTD or login shell banners) and
/// `Err(...)` when a frame exceeds [`MAX_WIRE_FRAME_BYTES`] or carries a malformed payload.
pub fn decode_wire_frame(line: &str) -> DcResult<Option<WirePayload>> {
    if line.len() > MAX_WIRE_FRAME_BYTES {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "Incoming remote wire frame exceeds limit ({} > {MAX_WIRE_FRAME_BYTES} bytes)",
                line.len()
            ),
        ));
    }
    let trimmed = line.trim();
    if trimmed.is_empty() || !trimmed.starts_with('{') || !trimmed.contains("\"dcRemoteFrame\"") {
        return Ok(None);
    }
    let env: WireEnvelope = serde_json::from_str(trimmed).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Malformed remote wire frame: {err}"),
        )
    })?;
    if env.dc_remote_frame != REMOTE_PROTOCOL_VERSION {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "Unsupported remote wire frame version {} (expected {REMOTE_PROTOCOL_VERSION})",
                env.dc_remote_frame
            ),
        ));
    }
    Ok(Some(env.payload))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn round_trips_wire_frames_and_ignores_ssh_banner_noise() {
        assert_eq!(
            decode_wire_frame("Welcome to Ubuntu 24.04 LTS").expect("banner ignored"),
            None
        );
        assert_eq!(decode_wire_frame("   ").expect("blank ignored"), None);

        let req = WirePayload::Request {
            id: 42,
            method: "fs.read_text_file".to_string(),
            params: json!({ "path": "/srv/app/main.rs" }),
        };
        let encoded = encode_wire_frame(&req).expect("encode");
        assert!(encoded.ends_with('\n'));
        let decoded = decode_wire_frame(&encoded)
            .expect("decode")
            .expect("valid frame");
        assert_eq!(decoded, req);
    }

    #[test]
    fn builds_canonical_trust_uris_and_labels_for_all_target_kinds() {
        let ssh = RemoteTargetSpec::Ssh {
            host_alias: "devbox".to_string(),
            host_name: Some("10.0.0.5".to_string()),
            user: Some("dev".to_string()),
            port: Some(22),
            identity_file: None,
            proxy_jump: None,
            forward_agent: false,
            ssh_config_file: None,
            remote_server_path: None,
        };
        assert_eq!(ssh.display_label(), "SSH: devbox");
        assert_eq!(
            ssh.trust_uri("/srv/app").expect("ssh trust uri"),
            "remote://ssh/devbox/srv/app"
        );

        let dc = RemoteTargetSpec::DevContainer {
            name: "Rust Workspace".to_string(),
            container_id: Some("cid12345".to_string()),
            config_path: Some(".devcontainer/devcontainer.json".to_string()),
            local_workspace_root: None,
            image: Some("rust:1-bookworm".to_string()),
            remote_user: None,
            remote_server_path: None,
        };
        assert_eq!(dc.display_label(), "Dev Container: Rust Workspace");
        assert_eq!(
            dc.trust_uri("/workspaces/app").expect("dc trust uri"),
            "remote://devcontainer/Rust-Workspace/workspaces/app"
        );
        // Trust URI stays identical before and after attaching an ephemeral Docker containerId.
        let dc_before_start = RemoteTargetSpec::DevContainer {
            name: "Rust Workspace".to_string(),
            container_id: None,
            config_path: Some(".devcontainer/devcontainer.json".to_string()),
            local_workspace_root: None,
            image: Some("rust:1-bookworm".to_string()),
            remote_user: None,
            remote_server_path: None,
        };
        assert_eq!(
            dc_before_start
                .trust_uri("/workspaces/app")
                .expect("before"),
            dc.trust_uri("/workspaces/app").expect("after")
        );
        // Only fall back to container_id when `name` is empty.
        let dc_unnamed = RemoteTargetSpec::DevContainer {
            name: "   ".to_string(),
            container_id: Some("cid12345".to_string()),
            config_path: None,
            local_workspace_root: None,
            image: None,
            remote_user: None,
            remote_server_path: None,
        };
        assert_eq!(
            dc_unnamed.trust_uri("/workspaces/app").expect("unnamed dc"),
            "remote://devcontainer/cid12345/workspaces/app"
        );

        let wsl = RemoteTargetSpec::Wsl {
            distro: "Ubuntu-24.04".to_string(),
            user: None,
            remote_server_path: None,
        };
        assert_eq!(wsl.display_label(), "WSL: Ubuntu-24.04");
        assert_eq!(
            wsl.trust_uri("/home/dev/app").expect("wsl trust uri"),
            "remote://wsl/Ubuntu-24.04/home/dev/app"
        );
    }
}
