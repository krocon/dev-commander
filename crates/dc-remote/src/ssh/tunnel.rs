use super::config::normalize_forward_directive;
use super::{
    SshHostConfig, SshTunnelKind, SshTunnelSpec, is_safe_ssh_arg, is_safe_ssh_path, ssh_executable,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;
use tokio::process::{Child, Command};

/// Builds a safe `ssh` argv vector (no shell interpolation) with `-p`, `-i`, `-J`, `-A`,
/// and `-L` / `-R` / `-D` tunnel forwarding flags.
///
/// Any host/tunnel argument containing control characters or leading `-` option injection
/// is sanitized/skipped before assembling the argv vector.
pub fn build_ssh_terminal_command(host: &SshHostConfig, tunnels: &[SshTunnelSpec]) -> Vec<String> {
    let mut argv = vec![ssh_executable().to_string()];

    if let Some(port) = host.port
        && port > 0
    {
        argv.push("-p".to_string());
        argv.push(port.to_string());
    }

    if let Some(identity) = &host.identity_file
        && is_safe_ssh_path(identity)
    {
        argv.push("-i".to_string());
        argv.push(identity.clone());
    }

    if let Some(jump) = &host.proxy_jump
        && is_safe_ssh_arg(jump)
    {
        argv.push("-J".to_string());
        argv.push(jump.clone());
    }

    if host.forward_agent {
        argv.push("-A".to_string());
    }

    for fwd in &host.local_forwards {
        if let Some(spec) = normalize_forward_directive(fwd)
            && is_safe_ssh_arg(&spec)
        {
            argv.push("-L".to_string());
            argv.push(spec);
        }
    }

    for fwd in &host.remote_forwards {
        if let Some(spec) = normalize_forward_directive(fwd)
            && is_safe_ssh_arg(&spec)
        {
            argv.push("-R".to_string());
            argv.push(spec);
        }
    }

    for tunnel in tunnels {
        let bind_prefix = tunnel
            .bind_address
            .as_deref()
            .filter(|addr| !addr.is_empty() && is_safe_ssh_arg(addr))
            .map_or_else(String::new, |addr| format!("{addr}:"));

        match tunnel.kind {
            SshTunnelKind::Local => {
                let remote_host = tunnel
                    .remote_host
                    .as_deref()
                    .filter(|h| !h.is_empty() && is_safe_ssh_arg(h))
                    .unwrap_or("127.0.0.1");
                let remote_port = tunnel.remote_port.unwrap_or(tunnel.local_port);
                argv.push("-L".to_string());
                argv.push(format!(
                    "{bind_prefix}{}:{remote_host}:{remote_port}",
                    tunnel.local_port
                ));
            }
            SshTunnelKind::Remote => {
                let target_host = tunnel
                    .remote_host
                    .as_deref()
                    .filter(|h| !h.is_empty() && is_safe_ssh_arg(h))
                    .unwrap_or("127.0.0.1");
                let remote_port = tunnel.remote_port.unwrap_or(tunnel.local_port);
                argv.push("-R".to_string());
                argv.push(format!(
                    "{bind_prefix}{remote_port}:{target_host}:{}",
                    tunnel.local_port
                ));
            }
            SshTunnelKind::DynamicSocks => {
                argv.push("-D".to_string());
                argv.push(format!("{bind_prefix}{}", tunnel.local_port));
            }
        }
    }

    // Prefer `host.alias` so OpenSSH honors `ProxyCommand`, `ControlMaster`, and `IdentityAgent`
    // configured in `~/.ssh/config`. Fall back to `host_name` only when `alias` is invalid.
    let target_host = if is_safe_ssh_arg(&host.alias) {
        host.alias.as_str()
    } else if let Some(h) = host
        .host_name
        .as_deref()
        .map(|raw| raw.trim_start_matches('-'))
        .filter(|h| is_safe_ssh_arg(h))
    {
        h
    } else {
        host.alias.trim_start_matches('-')
    };

    let clean_host: String = target_host
        .chars()
        .filter(|ch| !ch.is_control() && !ch.is_whitespace())
        .collect();
    let destination = match host.user.as_deref().filter(|u| is_safe_ssh_arg(u)) {
        Some(user) if !clean_host.contains('@') && !is_safe_ssh_arg(&host.alias) => {
            format!("{user}@{clean_host}")
        }
        _ => clean_host,
    };

    argv.push("--".to_string());
    argv.push(destination);
    argv
}

/// Metadata for a running managed SSH port-forwarding tunnel process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ActiveSshTunnelInfo {
    pub id: String,
    pub host_alias: String,
    pub kind: SshTunnelKind,
    pub local_port: u16,
    pub remote_target: String,
    pub pid: Option<u32>,
    pub active: bool,
}

struct ActiveSshTunnelProcess {
    info: ActiveSshTunnelInfo,
    child: Child,
}

/// Manages real background `ssh -N -L/-R/-D` tunnel child processes with kill handles.
#[derive(Default)]
pub struct SshTunnelManager {
    tunnels: Mutex<HashMap<String, ActiveSshTunnelProcess>>,
}

impl SshTunnelManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Builds the exact non-interactive `ssh -N` argv vector for a managed port-forward tunnel.
    pub fn build_tunnel_argv(
        host: &SshHostConfig,
        tunnel: &SshTunnelSpec,
    ) -> DcResult<Vec<String>> {
        let mut argv = vec![
            ssh_executable().to_string(),
            "-N".to_string(),
            "-o".to_string(),
            "ExitOnForwardFailure=yes".to_string(),
            "-o".to_string(),
            "ServerAliveInterval=30".to_string(),
            "-o".to_string(),
            "BatchMode=yes".to_string(),
        ];
        let base = build_ssh_terminal_command(host, std::slice::from_ref(tunnel));
        if base.len() < 3 {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "SSH host configuration produced an invalid destination",
            ));
        }
        argv.extend(base.into_iter().skip(1));
        Ok(argv)
    }

    /// Spawns a real `ssh -N` background tunnel process and tracks its handle by `tunnel.id`.
    pub fn start_tunnel(
        &self,
        host: &SshHostConfig,
        tunnel: SshTunnelSpec,
    ) -> DcResult<ActiveSshTunnelInfo> {
        if tunnel.id.trim().is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Tunnel id must not be empty",
            ));
        }
        let argv = Self::build_tunnel_argv(host, &tunnel)?;
        let remote_target = match tunnel.kind {
            SshTunnelKind::DynamicSocks => "SOCKS5".to_string(),
            SshTunnelKind::Local | SshTunnelKind::Remote => format!(
                "{}:{}",
                tunnel.remote_host.as_deref().unwrap_or("127.0.0.1"),
                tunnel.remote_port.unwrap_or(tunnel.local_port)
            ),
        };

        let mut cmd = Command::new(&argv[0]);
        cmd.args(&argv[1..])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);

        let child = cmd.spawn().map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to launch SSH tunnel process '{}': {err}", argv[0]),
            )
        })?;
        let pid = child.id();

        let info = ActiveSshTunnelInfo {
            id: tunnel.id.clone(),
            host_alias: host.alias.clone(),
            kind: tunnel.kind,
            local_port: tunnel.local_port,
            remote_target,
            pid,
            active: true,
        };

        let mut guard = self
            .tunnels
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "SshTunnelManager mutex poisoned"))?;
        if let Some(mut old) = guard.remove(&tunnel.id) {
            let _ = old.child.start_kill();
        }
        guard.insert(
            tunnel.id,
            ActiveSshTunnelProcess {
                info: info.clone(),
                child,
            },
        );
        Ok(info)
    }

    /// Stops and kills a running SSH tunnel process by ID.
    pub fn stop_tunnel(&self, tunnel_id: &str) -> DcResult<bool> {
        let mut guard = self
            .tunnels
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "SshTunnelManager mutex poisoned"))?;
        if let Some(mut active) = guard.remove(tunnel_id) {
            let _ = active.child.start_kill();
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Lists currently active SSH tunnel processes, pruning any that have exited.
    pub fn list_active_tunnels(&self) -> DcResult<Vec<ActiveSshTunnelInfo>> {
        let mut guard = self
            .tunnels
            .lock()
            .map_err(|_| DcError::new(DcErrorCode::Internal, "SshTunnelManager mutex poisoned"))?;
        let mut live = Vec::new();
        let mut dead_ids = Vec::new();
        for (id, entry) in guard.iter_mut() {
            match entry.child.try_wait() {
                Ok(Some(_)) => dead_ids.push(id.clone()),
                Ok(None) => live.push(entry.info.clone()),
                Err(_) => dead_ids.push(id.clone()),
            }
        }
        for id in dead_ids {
            guard.remove(&id);
        }
        live.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(live)
    }
}
