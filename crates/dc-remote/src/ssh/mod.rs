//! OpenSSH config parser (first-match-wins, `Include`, `Match`), safe SSH/SFTP command
//! builders, live SFTP client, and real SSH tunnel process manager.
//!
//! Security invariant: plaintext SSH passwords and passphrases are never stored,
//! serialized, or emitted in command arguments.

mod config;
mod sftp;
mod tunnel;

#[cfg(test)]
mod mock;
#[cfg(test)]
mod tests;

pub use config::{
    default_ssh_config_path, load_default_ssh_hosts, load_ssh_config_file, parse_ssh_config,
};
#[cfg(test)]
pub use mock::{mock_sftp_tree, mock_ssh_hosts};
pub use sftp::{list_sftp_dir_live, parse_sftp_ls_output};
pub use tunnel::{ActiveSshTunnelInfo, SshTunnelManager, build_ssh_terminal_command};

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Transport mode of the active IDE workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WorkspaceTransport {
    #[default]
    Local,
    SshRemote,
    DevContainer,
}

/// Direction and mode of an SSH port-forwarding tunnel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum SshTunnelKind {
    /// Local port forward (`-L [bind:]local_port:remote_host:remote_port`).
    Local,
    /// Remote port forward (`-R [bind:]remote_port:local_host:local_port`).
    Remote,
    /// Dynamic SOCKS5 proxy (`-D [bind:]local_port`).
    DynamicSocks,
}

/// Specification for an SSH tunnel managed by Dev Commander.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SshTunnelSpec {
    pub id: String,
    pub kind: SshTunnelKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bind_address: Option<String>,
    pub local_port: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_host: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// Parsed SSH host entry from `~/.ssh/config` or managed SSH profiles.
///
/// Plaintext passwords are intentionally excluded; authentication delegates to
/// SSH keys, `ssh-agent`, or interactive terminal prompts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SshHostConfig {
    pub alias: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub host_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub user: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub identity_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub proxy_jump: Option<String>,
    #[serde(default)]
    pub forward_agent: bool,
    #[serde(default)]
    pub local_forwards: Vec<String>,
    #[serde(default)]
    pub remote_forwards: Vec<String>,
}

/// Directory or file entry returned by the SFTP browser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SftpEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub permissions: String,
    pub modified_ms: u64,
}

#[cfg(unix)]
pub(super) fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

#[cfg(windows)]
pub(super) fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

#[cfg(not(any(unix, windows)))]
pub(super) fn home_dir() -> Option<PathBuf> {
    None
}

#[cfg(windows)]
pub(super) fn ssh_executable() -> &'static str {
    "ssh.exe"
}

#[cfg(not(windows))]
pub(super) fn ssh_executable() -> &'static str {
    "ssh"
}

#[cfg(windows)]
pub(super) fn sftp_executable() -> &'static str {
    "sftp.exe"
}

#[cfg(not(windows))]
pub(super) fn sftp_executable() -> &'static str {
    "sftp"
}

pub(super) fn is_safe_ssh_arg(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('-')
        && !value
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
}

pub(super) fn is_safe_ssh_path(value: &str) -> bool {
    !value.is_empty() && !value.starts_with('-') && !value.chars().any(|ch| ch.is_control())
}

pub(super) fn normalize_remote_path(path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed == "/" {
        return "/".to_string();
    }
    let with_leading = if trimmed.starts_with('/') {
        trimmed.to_string()
    } else {
        format!("/{trimmed}")
    };
    with_leading.trim_end_matches('/').to_string()
}
