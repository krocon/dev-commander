//! Automatic port-forwarding coordinator for Remote Workspaces, integrated directly with
//! the IDE's existing Ports Monitor (`dc_core::ListeningPortInfo`).

use crate::protocol::{RemotePortForwardInfo, RemoteTargetSpec};
use crate::ssh::{SshHostConfig, SshTunnelKind, SshTunnelManager, SshTunnelSpec};
use dc_core::{DcError, DcErrorCode, DcResult, ListeningPortInfo};
use std::collections::BTreeMap;
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

/// Manages active automatic and manual port forwards for the current remote workspace.
pub struct RemotePortForwardManager {
    ssh_tunnels: Arc<SshTunnelManager>,
    forwards: Mutex<BTreeMap<u16, RemotePortForwardInfo>>,
}

impl Default for RemotePortForwardManager {
    fn default() -> Self {
        Self::new(Arc::new(SshTunnelManager::new()))
    }
}

impl RemotePortForwardManager {
    pub fn new(ssh_tunnels: Arc<SshTunnelManager>) -> Self {
        Self {
            ssh_tunnels,
            forwards: Mutex::new(BTreeMap::new()),
        }
    }

    /// Picks `preferred_port` on `127.0.0.1` if free, otherwise allocates an ephemeral local port.
    pub fn choose_available_local_port(preferred_port: u16) -> DcResult<u16> {
        if preferred_port >= 1024 && TcpListener::bind(("127.0.0.1", preferred_port)).is_ok() {
            return Ok(preferred_port);
        }
        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to allocate local loopback port for forwarding: {err}"),
            )
        })?;
        let port = listener
            .local_addr()
            .map_err(|err| DcError::new(DcErrorCode::IoError, err.to_string()))?
            .port();
        Ok(port)
    }

    /// Forwards `remote_port` on `target` to `127.0.0.1:<local_port>` (reusing an existing
    /// forward when already active).
    pub fn forward_port(
        &self,
        target: &RemoteTargetSpec,
        remote_port: u16,
        preferred_local_port: Option<u16>,
        process_name: &str,
        auto_forwarded: bool,
    ) -> DcResult<RemotePortForwardInfo> {
        if remote_port == 0 {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Remote port must be between 1 and 65535",
            ));
        }

        if let Ok(guard) = self.forwards.lock()
            && let Some(existing) = guard.get(&remote_port)
            && existing.active
        {
            return Ok(existing.clone());
        }

        let desired_local = preferred_local_port.unwrap_or(remote_port);
        let local_port = match target {
            RemoteTargetSpec::Ssh {
                host_alias,
                host_name,
                user,
                port,
                identity_file,
                proxy_jump,
                forward_agent,
                ..
            } => {
                let lp = Self::choose_available_local_port(desired_local)?;
                let ssh_host = SshHostConfig {
                    alias: host_alias.clone(),
                    host_name: host_name.clone(),
                    user: user.clone(),
                    port: *port,
                    identity_file: identity_file.clone(),
                    proxy_jump: proxy_jump.clone(),
                    forward_agent: *forward_agent,
                    local_forwards: Vec::new(),
                    remote_forwards: Vec::new(),
                };
                let spec = SshTunnelSpec {
                    id: format!("remote-auto-{remote_port}"),
                    kind: SshTunnelKind::Local,
                    bind_address: Some("127.0.0.1".to_string()),
                    local_port: lp,
                    remote_host: Some("127.0.0.1".to_string()),
                    remote_port: Some(remote_port),
                    label: Some(format!("Remote :{remote_port}")),
                };
                self.ssh_tunnels.start_tunnel(&ssh_host, spec)?;
                lp
            }
            // DevContainer (published via docker -p), WSL (Windows localhostForwarding), and
            // DirectStdio share or map loopback ports directly.
            RemoteTargetSpec::DevContainer { .. }
            | RemoteTargetSpec::Wsl { .. }
            | RemoteTargetSpec::DirectStdio { .. } => desired_local,
        };

        let info = RemotePortForwardInfo {
            remote_port,
            local_port,
            protocol: "TCP".to_string(),
            process_name: if process_name.trim().is_empty() {
                "remote-service".to_string()
            } else {
                process_name.trim().to_string()
            },
            local_url: format!("http://127.0.0.1:{local_port}"),
            auto_forwarded,
            active: true,
        };

        if let Ok(mut guard) = self.forwards.lock() {
            guard.insert(remote_port, info.clone());
        }
        Ok(info)
    }

    /// Reconciles listening ports reported by `dc-server` (`ports.detect_listening`), automatically
    /// forwarding newly discovered user-space listening ports (`>= 1024`, excluding SSH port 22).
    pub fn reconcile_detected_ports(
        &self,
        target: &RemoteTargetSpec,
        detected: &[ListeningPortInfo],
        auto_forward: bool,
    ) -> Vec<RemotePortForwardInfo> {
        for item in detected {
            if item.port < 1024 || item.port == 22 {
                continue;
            }
            if auto_forward {
                let _ =
                    self.forward_port(target, item.port, Some(item.port), &item.process_name, true);
            }
        }
        self.list_forwards()
    }

    /// Stops forwarding a single remote port.
    pub fn stop_forward(&self, remote_port: u16) -> DcResult<bool> {
        let tunnel_id = format!("remote-auto-{remote_port}");
        let _ = self.ssh_tunnels.stop_tunnel(&tunnel_id);
        let removed = self
            .forwards
            .lock()
            .map(|mut g| g.remove(&remote_port).is_some())
            .unwrap_or(false);
        Ok(removed)
    }

    /// Stops all active remote port forwards (called on disconnect).
    pub fn stop_all(&self) {
        let ports: Vec<u16> = self
            .forwards
            .lock()
            .map(|mut g| {
                let keys: Vec<u16> = g.keys().copied().collect();
                g.clear();
                keys
            })
            .unwrap_or_default();
        for port in ports {
            let _ = self.ssh_tunnels.stop_tunnel(&format!("remote-auto-{port}"));
        }
    }

    pub fn list_forwards(&self) -> Vec<RemotePortForwardInfo> {
        self.forwards
            .lock()
            .map(|g| g.values().cloned().collect())
            .unwrap_or_default()
    }

    /// Converts active remote forwarded ports into [`ListeningPortInfo`] entries so they appear
    /// natively in the IDE's existing Ports Monitor (`Services > Ports`).
    pub fn as_listening_port_infos(&self, target_label: &str) -> Vec<ListeningPortInfo> {
        self.list_forwards()
            .into_iter()
            .filter(|f| f.active)
            .map(|f| ListeningPortInfo {
                port: f.local_port,
                protocol: f.protocol,
                address: "127.0.0.1".to_string(),
                pid: None,
                process_name: format!(
                    "[{target_label}] {} (remote :{} -> local :{})",
                    f.process_name, f.remote_port, f.local_port
                ),
                url: f.local_url,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_forwards_detected_ports_and_converts_to_ports_monitor_rows() {
        let mgr = RemotePortForwardManager::default();
        let target = RemoteTargetSpec::DirectStdio {
            label: Some("test-remote".to_string()),
            server_binary: None,
            extra_args: Vec::new(),
        };
        let detected = vec![
            ListeningPortInfo {
                port: 22,
                protocol: "TCP".to_string(),
                address: "0.0.0.0".to_string(),
                pid: Some(100),
                process_name: "sshd".to_string(),
                url: "http://127.0.0.1:22".to_string(),
            },
            ListeningPortInfo {
                port: 5173,
                protocol: "TCP".to_string(),
                address: "127.0.0.1".to_string(),
                pid: Some(420),
                process_name: "vite".to_string(),
                url: "http://127.0.0.1:5173".to_string(),
            },
        ];

        let forwards = mgr.reconcile_detected_ports(&target, &detected, true);
        assert_eq!(forwards.len(), 1);
        assert_eq!(forwards[0].remote_port, 5173);
        assert_eq!(forwards[0].local_port, 5173);
        assert!(forwards[0].auto_forwarded);

        let monitor_rows = mgr.as_listening_port_infos("Remote: test-remote");
        assert_eq!(monitor_rows.len(), 1);
        assert_eq!(monitor_rows[0].port, 5173);
        assert!(monitor_rows[0].process_name.contains("vite"));
        assert!(monitor_rows[0].process_name.contains("remote :5173"));

        assert!(mgr.stop_forward(5173).expect("stop"));
        assert!(mgr.list_forwards().is_empty());
    }
}
