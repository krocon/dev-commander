//! Automatic port-forwarding coordinator for Remote Workspaces, integrated directly with
//! the IDE's existing Ports Monitor (`dc_core::ListeningPortInfo`).
//!
//! - **SSH:** Launches hardened `ssh -N -T -o ExitOnForwardFailure=yes [-F <cfg>] [-p <port>]
//!   [-i <id>] [-J <jump>] -L 127.0.0.1:<local>:127.0.0.1:<remote> -- <dest>` child tunnels.
//! - **Dev Container:** Spawns a real local `tokio::net::TcpListener` on `127.0.0.1:<local>`
//!   and tunnels every accepted TCP stream over the single multiplexed `dc-server` channel
//!   (`tcp.open` / `tcp.write` / `tcp.close` + `stream: "tcp"` events), supporting ANY
//!   dynamically started port inside the container without `docker run -p`.
//! - **Reconnect:** `restore_all` cleanly tears down dead tunnels and re-establishes every
//!   active forward after reconnection.

use crate::client::RemoteWorkspaceClient;
use crate::protocol::{RemotePortForwardInfo, RemoteTargetSpec};
use crate::ssh::SshTunnelManager;
use crate::transport::{ssh_bin, validate_ssh_file_path, validate_ssh_token};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use dc_core::{DcError, DcErrorCode, DcResult, ListeningPortInfo};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::net::TcpListener as StdTcpListener;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener as AsyncTcpListener, TcpStream};
use tokio::process::{Child, Command};
use tokio::task::JoinHandle;

static NEXT_TCP_TUNNEL_ID: AtomicU64 = AtomicU64::new(1);

/// Builds a hardened, option-injection-safe OpenSSH `-L` local port-forwarding argv vector
/// honoring `-F <ssh_config_file>`, `-p`, `-i`, `-J`, and `host_name` (even when `user` is `None`).
#[allow(clippy::too_many_arguments)]
pub fn build_ssh_port_forward_argv(
    host_alias: &str,
    host_name: Option<&str>,
    user: Option<&str>,
    port: Option<u16>,
    identity_file: Option<&str>,
    proxy_jump: Option<&str>,
    ssh_config_file: Option<&str>,
    local_port: u16,
    remote_port: u16,
) -> DcResult<Vec<String>> {
    let alias = validate_ssh_token(host_alias, "hostAlias")?;
    let mut argv = vec![
        ssh_bin().to_string(),
        "-N".to_string(),
        "-T".to_string(),
        "-o".to_string(),
        "BatchMode=yes".to_string(),
        "-o".to_string(),
        "ExitOnForwardFailure=yes".to_string(),
        "-o".to_string(),
        "ServerAliveInterval=15".to_string(),
        "-o".to_string(),
        "ServerAliveCountMax=3".to_string(),
    ];

    if let Some(cfg) = ssh_config_file.map(str::trim).filter(|s| !s.is_empty()) {
        argv.push("-F".to_string());
        argv.push(validate_ssh_file_path(cfg, "sshConfigFile")?);
    }
    if let Some(p) = port.filter(|&p| p > 0) {
        argv.push("-p".to_string());
        argv.push(p.to_string());
    }
    if let Some(id) = identity_file.map(str::trim).filter(|s| !s.is_empty()) {
        argv.push("-i".to_string());
        argv.push(validate_ssh_file_path(id, "identityFile")?);
    }
    if let Some(jump) = proxy_jump.map(str::trim).filter(|s| !s.is_empty()) {
        argv.push("-J".to_string());
        argv.push(validate_ssh_token(jump, "proxyJump")?);
    }

    argv.push("-L".to_string());
    argv.push(format!("127.0.0.1:{local_port}:127.0.0.1:{remote_port}"));

    let target_host = if ssh_config_file.is_some() {
        alias
    } else if let Some(hn) = host_name.map(str::trim).filter(|s| !s.is_empty()) {
        validate_ssh_token(hn, "hostName")?
    } else {
        alias
    };
    let destination = if let Some(u) = user.map(str::trim).filter(|s| !s.is_empty()) {
        let clean_u = validate_ssh_token(u, "user")?;
        if target_host.contains('@') {
            target_host
        } else {
            format!("{clean_u}@{target_host}")
        }
    } else {
        target_host
    };

    argv.push("--".to_string());
    argv.push(destination);
    Ok(argv)
}

/// Manages active automatic and manual port forwards for the current remote workspace.
pub struct RemotePortForwardManager {
    ssh_tunnels: Arc<SshTunnelManager>,
    forwards: Mutex<BTreeMap<u16, RemotePortForwardInfo>>,
    ssh_children: Mutex<BTreeMap<u16, Child>>,
    proxy_tasks: Mutex<BTreeMap<u16, JoinHandle<()>>>,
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
            ssh_children: Mutex::new(BTreeMap::new()),
            proxy_tasks: Mutex::new(BTreeMap::new()),
        }
    }

    /// Picks `preferred_port` on `127.0.0.1` if free, otherwise allocates an ephemeral local port.
    pub fn choose_available_local_port(preferred_port: u16) -> DcResult<u16> {
        if preferred_port >= 1024 && StdTcpListener::bind(("127.0.0.1", preferred_port)).is_ok() {
            return Ok(preferred_port);
        }
        let listener = StdTcpListener::bind(("127.0.0.1", 0)).map_err(|err| {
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

    /// Synchronous port-forward entry point (for SSH/WSL/DirectStdio without an async TCP proxy).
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
                ssh_config_file,
                ..
            } => {
                let lp = Self::choose_available_local_port(desired_local)?;
                let argv = build_ssh_port_forward_argv(
                    host_alias,
                    host_name.as_deref(),
                    user.as_deref(),
                    *port,
                    identity_file.as_deref(),
                    proxy_jump.as_deref(),
                    ssh_config_file.as_deref(),
                    lp,
                    remote_port,
                )?;
                let mut cmd = Command::new(&argv[0]);
                cmd.args(&argv[1..])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::piped())
                    .kill_on_drop(true);
                let child = cmd.spawn().map_err(|err| {
                    DcError::new(
                        DcErrorCode::IoError,
                        format!("Failed to launch SSH port forward: {err}"),
                    )
                })?;
                if let Ok(mut children) = self.ssh_children.lock() {
                    if let Some(mut old) = children.remove(&remote_port) {
                        let _ = old.start_kill();
                    }
                    children.insert(remote_port, child);
                }
                lp
            }
            RemoteTargetSpec::DevContainer { .. }
            | RemoteTargetSpec::Wsl { .. }
            | RemoteTargetSpec::DirectStdio { .. } => desired_local,
        };

        Ok(self.record_forward(remote_port, local_port, process_name, auto_forwarded))
    }

    /// Async port-forward entry point supporting real multiplexed TCP tunneling for Dev Containers
    /// (and any target with an active [`RemoteWorkspaceClient`]) as well as hardened SSH `-F` tunnels.
    pub async fn forward_port_async(
        &self,
        target: &RemoteTargetSpec,
        client: Option<Arc<RemoteWorkspaceClient>>,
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

        if matches!(target, RemoteTargetSpec::DevContainer { .. })
            && let Some(active_client) = client
        {
            let desired = preferred_local_port.unwrap_or(remote_port);
            let listener = match AsyncTcpListener::bind(("127.0.0.1", desired)).await {
                Ok(l) => l,
                Err(_) => AsyncTcpListener::bind(("127.0.0.1", 0))
                    .await
                    .map_err(|err| {
                        DcError::new(
                            DcErrorCode::IoError,
                            format!("Failed binding DevContainer local forward port: {err}"),
                        )
                    })?,
            };
            let local_port = listener
                .local_addr()
                .map_err(|err| DcError::new(DcErrorCode::IoError, err.to_string()))?
                .port();

            let handle = spawn_multiplexed_tcp_forwarder(listener, active_client, remote_port);
            if let Ok(mut tasks) = self.proxy_tasks.lock() {
                if let Some(old) = tasks.remove(&remote_port) {
                    old.abort();
                }
                tasks.insert(remote_port, handle);
            }
            return Ok(self.record_forward(remote_port, local_port, process_name, auto_forwarded));
        }

        self.forward_port(
            target,
            remote_port,
            preferred_local_port,
            process_name,
            auto_forwarded,
        )
    }

    fn record_forward(
        &self,
        remote_port: u16,
        local_port: u16,
        process_name: &str,
        auto_forwarded: bool,
    ) -> RemotePortForwardInfo {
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
        info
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

    /// Async reconciliation using [`Self::forward_port_async`] so DevContainer ports bind real
    /// multiplexed loopback TCP forwarders.
    pub async fn reconcile_detected_ports_async(
        &self,
        target: &RemoteTargetSpec,
        client: Option<Arc<RemoteWorkspaceClient>>,
        detected: &[ListeningPortInfo],
        auto_forward: bool,
    ) -> Vec<RemotePortForwardInfo> {
        for item in detected {
            if item.port < 1024 || item.port == 22 {
                continue;
            }
            if auto_forward {
                let _ = self
                    .forward_port_async(
                        target,
                        client.clone(),
                        item.port,
                        Some(item.port),
                        &item.process_name,
                        true,
                    )
                    .await;
            }
        }
        self.list_forwards()
    }

    /// Tears down stale tunnel processes/listeners from a dropped session and re-establishes
    /// every previously active port forward after reconnect.
    pub async fn restore_all(
        &self,
        target: &RemoteTargetSpec,
        client: Option<Arc<RemoteWorkspaceClient>>,
    ) -> usize {
        let previous = self.list_forwards();
        let handles: Vec<tokio::task::JoinHandle<()>> = self
            .proxy_tasks
            .lock()
            .map(|mut g| std::mem::take(&mut *g).into_values().collect())
            .unwrap_or_default();
        for handle in handles {
            handle.abort();
            let _ = handle.await;
        }
        self.stop_all();
        let mut restored = 0usize;
        for entry in previous {
            if self
                .forward_port_async(
                    target,
                    client.clone(),
                    entry.remote_port,
                    Some(entry.local_port),
                    &entry.process_name,
                    entry.auto_forwarded,
                )
                .await
                .is_ok()
            {
                restored += 1;
            }
        }
        restored
    }

    /// Stops forwarding a single remote port.
    pub fn stop_forward(&self, remote_port: u16) -> DcResult<bool> {
        let tunnel_id = format!("remote-auto-{remote_port}");
        let _ = self.ssh_tunnels.stop_tunnel(&tunnel_id);
        if let Ok(mut children) = self.ssh_children.lock()
            && let Some(mut child) = children.remove(&remote_port)
        {
            let _ = child.start_kill();
        }
        if let Ok(mut tasks) = self.proxy_tasks.lock()
            && let Some(handle) = tasks.remove(&remote_port)
        {
            handle.abort();
        }
        let removed = self
            .forwards
            .lock()
            .map(|mut g| g.remove(&remote_port).is_some())
            .unwrap_or(false);
        Ok(removed)
    }

    /// Stops all active remote port forwards (called on disconnect or before restore).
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
        if let Ok(mut children) = self.ssh_children.lock() {
            for (_, mut child) in std::mem::take(&mut *children) {
                let _ = child.start_kill();
            }
        }
        if let Ok(mut tasks) = self.proxy_tasks.lock() {
            for (_, handle) in std::mem::take(&mut *tasks) {
                handle.abort();
            }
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

fn spawn_multiplexed_tcp_forwarder(
    listener: AsyncTcpListener,
    client: Arc<RemoteWorkspaceClient>,
    remote_port: u16,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            let Ok((stream, _peer)) = listener.accept().await else {
                break;
            };
            if !client.is_connected() {
                break;
            }
            let c = Arc::clone(&client);
            tokio::spawn(async move {
                bridge_tcp_stream_over_remote_client(stream, c, remote_port).await;
            });
        }
    })
}

async fn bridge_tcp_stream_over_remote_client(
    stream: TcpStream,
    client: Arc<RemoteWorkspaceClient>,
    remote_port: u16,
) {
    let _ = stream.set_nodelay(true);
    let tid = format!("tun-{}", NEXT_TCP_TUNNEL_ID.fetch_add(1, Ordering::Relaxed));
    // Register the lossless per-tunnel mpsc channel BEFORE opening the remote tunnel so
    // immediate server banners / burst responses are never missed or dropped.
    let mut tunnel_rx = client.register_tcp_tunnel(&tid);

    if client
        .request::<Value>("tcp.open", json!({ "tunnelId": tid, "port": remote_port }))
        .await
        .is_err()
    {
        client.unregister_tcp_tunnel(&tid);
        return;
    }

    let (mut local_read, mut local_write) = stream.into_split();
    let down_task = tokio::spawn(async move {
        while let Some(ev) = tunnel_rx.recv().await {
            match ev.payload.get("kind").and_then(Value::as_str) {
                Some("data") => {
                    if let Some(b64) = ev.payload.get("dataBase64").and_then(Value::as_str)
                        && let Ok(bytes) = BASE64.decode(b64)
                        && local_write.write_all(&bytes).await.is_err()
                    {
                        break;
                    }
                }
                Some("closed") => break,
                _ => {}
            }
        }
        let _ = local_write.shutdown().await;
    });

    let mut buf = vec![0u8; 32 * 1024];
    let mut local_eof_clean = false;
    loop {
        match local_read.read(&mut buf).await {
            Ok(0) => {
                local_eof_clean = true;
                break;
            }
            Err(_) => break,
            Ok(n) => {
                let encoded = BASE64.encode(&buf[..n]);
                if client
                    .request::<Value>(
                        "tcp.write",
                        json!({ "tunnelId": tid, "dataBase64": encoded }),
                    )
                    .await
                    .is_err()
                {
                    break;
                }
            }
        }
    }

    if local_eof_clean {
        // Propagate half-close (SHUT_WR) and allow the remote server to finish streaming its full response.
        let _ = client
            .request::<Value>("tcp.eof", json!({ "tunnelId": tid }))
            .await;
        let _ = tokio::time::timeout(Duration::from_secs(30), down_task).await;
    } else {
        down_task.abort();
    }

    let _ = client
        .request::<Value>("tcp.close", json!({ "tunnelId": tid }))
        .await;
    client.unregister_tcp_tunnel(&tid);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_ssh_port_forward_argv_with_config_file_and_hostname_without_user() {
        let argv_cfg = build_ssh_port_forward_argv(
            "devbox",
            Some("10.0.0.9"),
            Some("dev"),
            Some(2222),
            Some("/tmp/id_ed25519"),
            Some("bastion"),
            Some("/tmp/custom_ssh_config"),
            8080,
            3000,
        )
        .expect("ssh forward argv with -F");
        assert!(
            argv_cfg
                .windows(2)
                .any(|w| w == ["-F", "/tmp/custom_ssh_config"])
        );
        assert!(
            argv_cfg
                .windows(2)
                .any(|w| w == ["-L", "127.0.0.1:8080:127.0.0.1:3000"])
        );
        assert!(argv_cfg.contains(&"ExitOnForwardFailure=yes".to_string()));
        let dd = argv_cfg.iter().position(|a| a == "--").expect("--");
        assert_eq!(argv_cfg[dd + 1], "dev@devbox");

        let argv_no_user = build_ssh_port_forward_argv(
            "devbox",
            Some("10.0.0.9"),
            None,
            None,
            None,
            None,
            None,
            8080,
            3000,
        )
        .expect("ssh forward argv without user");
        let dd2 = argv_no_user.iter().position(|a| a == "--").expect("--");
        assert_eq!(argv_no_user[dd2 + 1], "10.0.0.9");
    }

    #[tokio::test]
    async fn auto_forwards_detected_ports_restores_after_reconnect_and_converts_to_monitor_rows() {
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

        // Reconnect restoration preserves all previously active port forwards cleanly.
        let restored = mgr.restore_all(&target, None).await;
        assert_eq!(restored, 1);
        assert_eq!(mgr.list_forwards().len(), 1);

        let monitor_rows = mgr.as_listening_port_infos("Remote: test-remote");
        assert_eq!(monitor_rows.len(), 1);
        assert_eq!(monitor_rows[0].port, 5173);
        assert!(monitor_rows[0].process_name.contains("vite"));
        assert!(monitor_rows[0].process_name.contains("remote :5173"));

        assert!(mgr.stop_forward(5173).expect("stop"));
        assert!(mgr.list_forwards().is_empty());
    }
}
