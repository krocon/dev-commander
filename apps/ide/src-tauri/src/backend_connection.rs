//! Backend connection abstraction (`Local` vs. active `Remote` workspace session).
//!
//! Local workspaces take a lock-free `AtomicBool` fast path with zero overhead.
//! Connected remote workspaces route workspace/editor/search/git/shell/LSP/test/debug/
//! agent/ACP operations through a single multiplexed `RemoteWorkspaceClient` connected
//! to headless `dc-server`, with automatic heartbeat/disconnect detection, lossless
//! dirty-buffer re-hydration on reconnect, and automatic port forwarding.

use dc_core::{DcError, DcErrorCode, DcResult, ListeningPortInfo};
use dc_remote::{
    DirtyBufferJournal, REMOTE_SERVER_VERSION, RemoteBootstrapReport, RemoteClientOptions,
    RemoteConnectRequest, RemoteConnectionPhase, RemoteConnectionStatusDto,
    RemoteDirtyBufferSnapshot, RemoteLifecycleEvent, RemotePortForwardInfo,
    RemotePortForwardManager, RemoteReconnectResult, RemoteTargetSpec, RemoteWorkspaceClient,
    SshTunnelManager, bootstrap_remote_server, build_server_launch_argv, is_version_mismatch_error,
    record_recent_remote_project, resolve_local_dc_server_binary, validate_remote_path,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::Duration;
use tokio::sync::{Mutex as AsyncMutex, broadcast};

const AUTO_RECONNECT_INITIAL_DELAY_MS: u64 = 2_500;
const AUTO_RECONNECT_MAX_ATTEMPTS: usize = 3;
const PORT_POLL_INTERVAL_SECS: u64 = 6;

static ACTIVE_BACKEND_CONNECTION: OnceLock<RwLock<Option<Arc<BackendConnectionManager>>>> =
    OnceLock::new();

pub(crate) fn register_active_connection(conn: Arc<BackendConnectionManager>) {
    let slot = ACTIVE_BACKEND_CONNECTION.get_or_init(|| RwLock::new(None));
    if let Ok(mut guard) = slot.write() {
        *guard = Some(conn);
    }
}

/// Returns the active [`BackendConnectionManager`] when connected to a remote workspace,
/// or `None` on the lock-free local fast path.
#[inline]
pub(crate) fn current_remote_connection() -> Option<Arc<BackendConnectionManager>> {
    let slot = ACTIVE_BACKEND_CONNECTION.get()?;
    let guard = slot.read().ok()?;
    let conn = guard.as_ref()?;
    if conn.is_remote() {
        Some(Arc::clone(conn))
    } else {
        None
    }
}

/// High-level execution mode for the IDE backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BackendConnectionMode {
    #[default]
    Local,
    Remote,
}

#[derive(Debug, Clone)]
struct ActiveRemoteMetadata {
    target: RemoteTargetSpec,
    remote_workspace_root: String,
    trust_uri: String,
    label: String,
    remote_binary_path: String,
    allow_version_upgrade: bool,
    auto_forward_ports: bool,
    workspace_trusted: bool,
    phase: RemoteConnectionPhase,
    server_version: Option<String>,
    target_platform: Option<String>,
    server_pid: Option<u32>,
    last_error: Option<String>,
}

/// Live remote workspace session owned by [`BackendConnectionManager`].
pub struct ActiveRemoteSession {
    meta: RwLock<ActiveRemoteMetadata>,
    client: AsyncMutex<Option<Arc<RemoteWorkspaceClient>>>,
    dirty_journal: Arc<DirtyBufferJournal>,
    port_forwards: Arc<RemotePortForwardManager>,
    reconnect_lock: AsyncMutex<()>,
    bg_tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
}

impl ActiveRemoteSession {
    fn new(meta: ActiveRemoteMetadata, ssh_tunnels: Arc<SshTunnelManager>) -> Self {
        Self {
            meta: RwLock::new(meta),
            client: AsyncMutex::new(None),
            dirty_journal: Arc::new(DirtyBufferJournal::new()),
            port_forwards: Arc::new(RemotePortForwardManager::new(ssh_tunnels)),
            reconnect_lock: AsyncMutex::new(()),
            bg_tasks: Mutex::new(Vec::new()),
        }
    }

    pub async fn active_client(&self) -> DcResult<Arc<RemoteWorkspaceClient>> {
        let guard = self.client.lock().await;
        match guard.as_ref() {
            Some(c) if c.is_connected() => Ok(Arc::clone(c)),
            _ => Err(DcError::new(
                DcErrorCode::IoError,
                "Remote workspace is currently disconnected. Reconnect to resume.",
            )),
        }
    }

    pub fn port_forwards(&self) -> Arc<RemotePortForwardManager> {
        Arc::clone(&self.port_forwards)
    }

    pub fn target(&self) -> RemoteTargetSpec {
        self.meta
            .read()
            .map(|m| m.target.clone())
            .unwrap_or(RemoteTargetSpec::DirectStdio {
                label: None,
                server_binary: None,
                extra_args: Vec::new(),
            })
    }

    pub fn label(&self) -> String {
        self.meta
            .read()
            .map(|m| m.label.clone())
            .unwrap_or_else(|_| "Remote".to_string())
    }

    pub fn trust_uri(&self) -> String {
        self.meta
            .read()
            .map(|m| m.trust_uri.clone())
            .unwrap_or_default()
    }

    pub fn status_dto(&self) -> RemoteConnectionStatusDto {
        let Ok(m) = self.meta.read() else {
            return RemoteConnectionStatusDto::local();
        };
        RemoteConnectionStatusDto {
            kind: m.target.kind(),
            phase: m.phase,
            label: m.label.clone(),
            authority: Some(m.target.authority()),
            remote_workspace_root: Some(m.remote_workspace_root.clone()),
            trust_uri: Some(m.trust_uri.clone()),
            target: Some(m.target.clone()),
            server_version: m.server_version.clone(),
            client_version: REMOTE_SERVER_VERSION.to_string(),
            target_platform: m.target_platform.clone(),
            server_pid: m.server_pid,
            last_error: m.last_error.clone(),
            protected_dirty_buffers: self.dirty_journal.len(),
            forwarded_ports_count: self.port_forwards.list_forwards().len(),
            workspace_trusted: m.workspace_trusted,
        }
    }

    fn cancel_background_tasks(&self) {
        if let Ok(mut guard) = self.bg_tasks.lock() {
            for handle in guard.drain(..) {
                handle.abort();
            }
        }
    }

    fn push_bg_task(&self, handle: tokio::task::JoinHandle<()>) {
        if let Ok(mut guard) = self.bg_tasks.lock() {
            guard.push(handle);
        }
    }
}

/// Thread-safe coordinator tracking whether the IDE backend currently operates locally
/// or against an active headless `dc-server` remote session.
pub struct BackendConnectionManager {
    remote_active: AtomicBool,
    session: RwLock<Option<Arc<ActiveRemoteSession>>>,
    editor_mirror: Arc<crate::remote_editor_mirror::RemoteEditorMirror>,
    lifecycle_tx: broadcast::Sender<RemoteLifecycleEvent>,
}

impl Default for BackendConnectionManager {
    fn default() -> Self {
        Self::new_local()
    }
}

impl BackendConnectionManager {
    pub fn new_local() -> Self {
        let (lifecycle_tx, _) = broadcast::channel(128);
        Self {
            remote_active: AtomicBool::new(false),
            session: RwLock::new(None),
            editor_mirror: Arc::new(crate::remote_editor_mirror::RemoteEditorMirror::new()),
            lifecycle_tx,
        }
    }

    pub fn editor_mirror(&self) -> Arc<crate::remote_editor_mirror::RemoteEditorMirror> {
        Arc::clone(&self.editor_mirror)
    }

    /// Lock-free hot-path check used by high-frequency commands (such as keystroke editor frames).
    #[inline]
    pub fn is_remote(&self) -> bool {
        self.remote_active.load(Ordering::Acquire)
    }

    #[inline]
    pub fn mode(&self) -> BackendConnectionMode {
        if self.is_remote() {
            BackendConnectionMode::Remote
        } else {
            BackendConnectionMode::Local
        }
    }

    pub fn subscribe_lifecycle(&self) -> broadcast::Receiver<RemoteLifecycleEvent> {
        self.lifecycle_tx.subscribe()
    }

    pub fn emit_lifecycle(&self, event: RemoteLifecycleEvent) {
        let _ = self.lifecycle_tx.send(event);
    }

    pub fn active_session(&self) -> Option<Arc<ActiveRemoteSession>> {
        if !self.is_remote() {
            return None;
        }
        self.session.read().ok().and_then(|g| g.clone())
    }

    pub async fn active_client(&self) -> DcResult<Arc<RemoteWorkspaceClient>> {
        let Some(sess) = self.active_session() else {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "No active remote workspace connection",
            ));
        };
        sess.active_client().await
    }

    pub fn status_dto(&self) -> RemoteConnectionStatusDto {
        match self.mode() {
            BackendConnectionMode::Remote => self
                .active_session()
                .map(|s| s.status_dto())
                .unwrap_or_else(RemoteConnectionStatusDto::local),
            BackendConnectionMode::Local => RemoteConnectionStatusDto::local(),
        }
    }

    /// Returns the active remote Workspace Trust URI (`remote://...`) when connected remotely.
    pub fn active_remote_trust_uri(&self) -> Option<String> {
        self.active_session().map(|s| s.trust_uri())
    }

    #[cfg(test)]
    pub fn active_label(&self) -> Option<String> {
        self.active_session().map(|s| s.label())
    }

    /// Records a lightweight descriptor without spawning a transport (used in unit tests).
    #[cfg(test)]
    pub fn set_remote_descriptor(
        &self,
        trust_uri: String,
        remote_workspace_root: String,
        label: String,
    ) {
        let meta = ActiveRemoteMetadata {
            target: RemoteTargetSpec::DirectStdio {
                label: Some(label.clone()),
                server_binary: None,
                extra_args: Vec::new(),
            },
            remote_workspace_root,
            trust_uri,
            label,
            remote_binary_path: String::new(),
            allow_version_upgrade: false,
            auto_forward_ports: false,
            workspace_trusted: false,
            phase: RemoteConnectionPhase::Connected,
            server_version: Some(REMOTE_SERVER_VERSION.to_string()),
            target_platform: None,
            server_pid: None,
            last_error: None,
        };
        let sess = Arc::new(ActiveRemoteSession::new(
            meta,
            Arc::new(SshTunnelManager::new()),
        ));
        if let Ok(mut guard) = self.session.write() {
            *guard = Some(sess);
        }
        self.remote_active.store(true, Ordering::Release);
    }

    /// Connects to a remote workspace target (bootstrapping/upgrading `dc-server` if needed),
    /// transitions the backend into `Remote` mode, starts heartbeat/disconnect/port monitors,
    /// and records the entry in Recent Remote Projects.
    pub async fn connect_remote(
        self: &Arc<Self>,
        req: RemoteConnectRequest,
        config_dir: &Path,
        workspace_trusted: bool,
        ssh_tunnels: Arc<SshTunnelManager>,
    ) -> DcResult<RemoteConnectionStatusDto> {
        let remote_path = validate_remote_path(&req.remote_path)?;
        let trust_uri = req.target.trust_uri(&remote_path)?;
        let label = req.target.display_label();

        // Tear down any previous remote session cleanly before connecting a new one.
        self.disconnect_remote().await;

        let initial_meta = ActiveRemoteMetadata {
            target: req.target.clone(),
            remote_workspace_root: remote_path.clone(),
            trust_uri: trust_uri.clone(),
            label: label.clone(),
            remote_binary_path: String::new(),
            allow_version_upgrade: req.allow_version_upgrade,
            auto_forward_ports: req.auto_forward_ports,
            workspace_trusted,
            phase: RemoteConnectionPhase::Connecting,
            server_version: None,
            target_platform: None,
            server_pid: None,
            last_error: None,
        };

        let sess = Arc::new(ActiveRemoteSession::new(initial_meta, ssh_tunnels));
        if let Ok(mut guard) = self.session.write() {
            *guard = Some(Arc::clone(&sess));
        }
        self.remote_active.store(true, Ordering::Release);
        self.emit_lifecycle(RemoteLifecycleEvent::StateChanged {
            status: sess.status_dto(),
        });

        let connect_outcome = self
            .establish_transport(&sess, config_dir, req.auto_bootstrap, false)
            .await;

        match connect_outcome {
            Ok((client, report_opt)) => {
                let ready = client.ready_info().clone();
                if let Ok(mut m) = sess.meta.write() {
                    m.phase = RemoteConnectionPhase::Connected;
                    m.server_version = Some(ready.server_version.clone());
                    m.target_platform = Some(format!("{}-{}", ready.os, ready.arch));
                    m.server_pid = Some(ready.pid);
                    m.last_error = None;
                    if let Some(rep) = report_opt {
                        m.remote_binary_path = rep.remote_binary_path;
                    }
                }
                {
                    let mut cguard = sess.client.lock().await;
                    *cguard = Some(Arc::clone(&client));
                }

                // Persist to recent-remote-projects.json off the async executor
                let cfg_owned = config_dir.to_path_buf();
                let target_owned = req.target.clone();
                let path_owned = remote_path.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    record_recent_remote_project(&cfg_owned, &target_owned, &path_owned)
                })
                .await;

                self.spawn_session_monitors(Arc::clone(&sess), client, config_dir.to_path_buf());

                let status = sess.status_dto();
                self.emit_lifecycle(RemoteLifecycleEvent::StateChanged {
                    status: status.clone(),
                });
                Ok(status)
            }
            Err(err) => {
                self.disconnect_remote().await;
                Err(err)
            }
        }
    }

    async fn establish_transport(
        &self,
        sess: &Arc<ActiveRemoteSession>,
        config_dir: &Path,
        auto_bootstrap: bool,
        force_upgrade: bool,
    ) -> DcResult<(Arc<RemoteWorkspaceClient>, Option<RemoteBootstrapReport>)> {
        let (target, remote_root, trusted, allow_upgrade, existing_bin) = {
            let m = sess
                .meta
                .read()
                .map_err(|_| DcError::new(DcErrorCode::Internal, "remote meta lock poisoned"))?;
            (
                m.target.clone(),
                m.remote_workspace_root.clone(),
                m.workspace_trusted,
                m.allow_version_upgrade,
                m.remote_binary_path.clone(),
            )
        };

        let mut report_opt: Option<RemoteBootstrapReport> = None;
        let mut remote_bin = if !existing_bin.is_empty() && !force_upgrade {
            existing_bin
        } else if auto_bootstrap || force_upgrade {
            let tx = self.lifecycle_tx.clone();
            let rep = bootstrap_remote_server(&target, config_dir, force_upgrade, |stage, msg| {
                let _ = tx.send(RemoteLifecycleEvent::BootstrapProgress {
                    stage: stage.to_string(),
                    message: msg,
                });
            })
            .await?;
            let bin = rep.remote_binary_path.clone();
            report_opt = Some(rep);
            bin
        } else {
            match &target {
                RemoteTargetSpec::DirectStdio { server_binary, .. } => {
                    let bin_override = server_binary.clone();
                    tokio::task::spawn_blocking(move || {
                        resolve_local_dc_server_binary(bin_override.as_deref())
                    })
                    .await
                    .map_err(|err| {
                        DcError::new(DcErrorCode::Internal, format!("task join error: {err}"))
                    })??
                    .to_string_lossy()
                    .into_owned()
                }
                RemoteTargetSpec::Ssh {
                    remote_server_path, ..
                }
                | RemoteTargetSpec::DevContainer {
                    remote_server_path, ..
                }
                | RemoteTargetSpec::Wsl {
                    remote_server_path, ..
                } => remote_server_path.clone().unwrap_or_else(|| {
                    format!("$HOME/.dev-commander/server/{REMOTE_SERVER_VERSION}/dc-server")
                }),
            }
        };

        let launch_target = target.clone();
        let launch_bin = remote_bin.clone();
        let launch_root = remote_root.clone();
        let launch_argv = tokio::task::spawn_blocking(move || {
            build_server_launch_argv(&launch_target, &launch_bin, &launch_root, trusted)
        })
        .await
        .map_err(|err| DcError::new(DcErrorCode::Internal, format!("Task join error: {err}")))??;
        let opts = RemoteClientOptions {
            workspace_root: remote_root.clone(),
            workspace_trusted: trusted,
            strict_version_match: true,
            ..RemoteClientOptions::default()
        };

        match RemoteWorkspaceClient::spawn_and_connect(&launch_argv, opts.clone()).await {
            Ok(client) => Ok((client, report_opt)),
            Err(err) if is_version_mismatch_error(&err) && allow_upgrade && !force_upgrade => {
                // Automatic version conflict recovery: upgrade remote binary and retry once!
                let tx = self.lifecycle_tx.clone();
                let rep = bootstrap_remote_server(&target, config_dir, true, |stage, msg| {
                    let _ = tx.send(RemoteLifecycleEvent::BootstrapProgress {
                        stage: stage.to_string(),
                        message: msg,
                    });
                })
                .await?;
                remote_bin = rep.remote_binary_path.clone();
                let up_target = target.clone();
                let up_bin = remote_bin.clone();
                let up_root = remote_root.clone();
                let upgraded_argv = tokio::task::spawn_blocking(move || {
                    build_server_launch_argv(&up_target, &up_bin, &up_root, trusted)
                })
                .await
                .map_err(|err| {
                    DcError::new(DcErrorCode::Internal, format!("Task join error: {err}"))
                })??;
                let client = RemoteWorkspaceClient::spawn_and_connect(&upgraded_argv, opts).await?;
                Ok((client, Some(rep)))
            }
            Err(err) => Err(err),
        }
    }

    fn spawn_session_monitors(
        self: &Arc<Self>,
        sess: Arc<ActiveRemoteSession>,
        client: Arc<RemoteWorkspaceClient>,
        config_dir: PathBuf,
    ) {
        sess.cancel_background_tasks();

        // 1. Disconnect monitor & lossless automatic reconnect loop
        let mgr_ref = Arc::clone(self);
        let sess_watch = Arc::clone(&sess);
        let client_watch = Arc::clone(&client);
        let mut events_rx = client.subscribe_events();
        let watch_handle = tokio::spawn(async move {
            if !client_watch.is_connected() {
                mgr_ref
                    .handle_unexpected_disconnect(
                        &sess_watch,
                        "Remote transport closed unexpectedly".to_string(),
                        &config_dir,
                    )
                    .await;
                return;
            }
            loop {
                match events_rx.recv().await {
                    Ok(ev)
                        if ev.stream == "lifecycle"
                            && (ev.session_id == "disconnected"
                                || ev.payload.get("kind").and_then(Value::as_str)
                                    == Some("disconnected")) =>
                    {
                        let reason = ev
                            .payload
                            .get("reason")
                            .and_then(Value::as_str)
                            .unwrap_or("Remote transport closed unexpectedly")
                            .to_string();
                        mgr_ref
                            .handle_unexpected_disconnect(&sess_watch, reason, &config_dir)
                            .await;
                        break;
                    }
                    Ok(_) => continue,
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => {
                        if sess_watch.status_dto().phase == RemoteConnectionPhase::Connected {
                            mgr_ref
                                .handle_unexpected_disconnect(
                                    &sess_watch,
                                    "Remote transport closed".to_string(),
                                    &config_dir,
                                )
                                .await;
                        }
                        break;
                    }
                }
            }
        });
        sess.push_bg_task(watch_handle);

        // 2. Automatic remote port detection & forwarding poller (fed into Ports Monitor)
        let auto_forward = sess
            .meta
            .read()
            .map(|m| m.auto_forward_ports)
            .unwrap_or(true);
        if auto_forward {
            let mgr_ports = Arc::clone(self);
            let sess_ports = Arc::clone(&sess);
            let client_ports = Arc::clone(&client);
            let ports_handle = tokio::spawn(async move {
                let mut ticker =
                    tokio::time::interval(Duration::from_secs(PORT_POLL_INTERVAL_SECS));
                ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                loop {
                    ticker.tick().await;
                    if !client_ports.is_connected() {
                        break;
                    }
                    if let Ok(detected) = client_ports
                        .request::<Vec<ListeningPortInfo>>("ports.detect_listening", json!({}))
                        .await
                    {
                        let target = sess_ports.target();
                        let pf = sess_ports.port_forwards();
                        let prev_len = pf.list_forwards().len();
                        let updated = pf
                            .reconcile_detected_ports_async(
                                &target,
                                Some(Arc::clone(&client_ports)),
                                &detected,
                                true,
                            )
                            .await;
                        if updated.len() != prev_len {
                            mgr_ports.emit_lifecycle(RemoteLifecycleEvent::PortsUpdated {
                                ports: updated,
                            });
                        }
                    }
                }
            });
            sess.push_bg_task(ports_handle);
        }
    }

    async fn handle_unexpected_disconnect(
        self: &Arc<Self>,
        sess: &Arc<ActiveRemoteSession>,
        reason: String,
        config_dir: &Path,
    ) {
        // Ignore if this session is no longer the active session (user disconnected manually).
        let is_current = self
            .active_session()
            .is_some_and(|active| Arc::ptr_eq(&active, sess));
        if !is_current {
            return;
        }

        let dirty = sess.dirty_journal.snapshot_all();
        let dirty_paths: Vec<String> = dirty
            .iter()
            .map(|b| b.path.clone().unwrap_or_else(|| b.buffer_id.clone()))
            .collect();

        if let Ok(mut m) = sess.meta.write() {
            m.phase = RemoteConnectionPhase::Disconnected;
            m.last_error = Some(reason.clone());
        }
        self.emit_lifecycle(RemoteLifecycleEvent::Disconnected {
            reason,
            protected_dirty_buffers: dirty.len(),
            dirty_paths,
        });
        self.emit_lifecycle(RemoteLifecycleEvent::StateChanged {
            status: sess.status_dto(),
        });

        // Background lossless automatic reconnect with backoff (spawned outside `sess.bg_tasks`
        // so `reconnect_active_remote` replacing monitors never aborts its own task).
        let mgr_auto = Arc::clone(self);
        let sess_auto = Arc::clone(sess);
        let cfg_auto = config_dir.to_path_buf();
        tokio::spawn(async move {
            for attempt in 1..=AUTO_RECONNECT_MAX_ATTEMPTS {
                tokio::time::sleep(Duration::from_millis(
                    AUTO_RECONNECT_INITIAL_DELAY_MS * attempt as u64,
                ))
                .await;

                let still_current = mgr_auto
                    .active_session()
                    .is_some_and(|active| Arc::ptr_eq(&active, &sess_auto));
                if !still_current {
                    return;
                }
                if sess_auto.status_dto().phase == RemoteConnectionPhase::Connected {
                    return;
                }
                if mgr_auto.reconnect_active_remote(&cfg_auto).await.is_ok() {
                    return;
                }
            }
        });
    }

    /// Reconnects an interrupted remote session and re-hydrates ALL unsaved dirty buffers
    /// without data loss.
    pub async fn reconnect_active_remote(
        self: &Arc<Self>,
        config_dir: &Path,
    ) -> DcResult<RemoteReconnectResult> {
        let Some(sess) = self.active_session() else {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "No remote workspace session to reconnect",
            ));
        };
        let _guard = sess.reconnect_lock.lock().await;

        // If already connected (e.g. concurrent manual + auto reconnect), return current snapshot.
        if let Some(existing) = sess.client.lock().await.as_ref()
            && existing.is_connected()
        {
            return Ok(RemoteReconnectResult {
                status: sess.status_dto(),
                restored_buffers: 0,
                restored_buffer_paths: Vec::new(),
                restored_ports: sess.port_forwards.list_forwards().len(),
                upgraded_from_version: None,
            });
        }

        if let Ok(mut m) = sess.meta.write() {
            m.phase = RemoteConnectionPhase::Reconnecting;
        }
        self.emit_lifecycle(RemoteLifecycleEvent::StateChanged {
            status: sess.status_dto(),
        });

        let (client, report_opt) = match self
            .establish_transport(&sess, config_dir, false, false)
            .await
        {
            Ok(pair) => pair,
            Err(err) => {
                if let Ok(mut m) = sess.meta.write() {
                    m.phase = RemoteConnectionPhase::Disconnected;
                    m.last_error = Some(err.message.clone());
                }
                self.emit_lifecycle(RemoteLifecycleEvent::StateChanged {
                    status: sess.status_dto(),
                });
                return Err(err);
            }
        };

        // Re-hydrate ALL unsaved dirty buffers onto the freshly started dc-server!
        let snapshots = sess.dirty_journal.snapshot_all();
        let restored_paths: Vec<String> = snapshots
            .iter()
            .map(|s| s.path.clone().unwrap_or_else(|| s.buffer_id.clone()))
            .collect();
        let restored_buffers = match client.rehydrate_dirty_buffers(&snapshots).await {
            Ok(n) => {
                self.editor_mirror.clear_all();
                for snap in &snapshots {
                    self.editor_mirror.seed_from_dirty_snapshot(snap);
                }
                n
            }
            Err(err) => {
                client.shutdown().await;
                if let Ok(mut m) = sess.meta.write() {
                    m.phase = RemoteConnectionPhase::Disconnected;
                    m.last_error = Some(err.message.clone());
                }
                self.emit_lifecycle(RemoteLifecycleEvent::StateChanged {
                    status: sess.status_dto(),
                });
                return Err(err);
            }
        };

        let ready = client.ready_info().clone();
        let upgraded_from = report_opt
            .as_ref()
            .and_then(|r| r.upgraded_from_version.clone());

        if let Ok(mut m) = sess.meta.write() {
            m.phase = RemoteConnectionPhase::Connected;
            m.server_version = Some(ready.server_version.clone());
            m.target_platform = Some(format!("{}-{}", ready.os, ready.arch));
            m.server_pid = Some(ready.pid);
            m.last_error = None;
            if let Some(ref rep) = report_opt {
                m.remote_binary_path = rep.remote_binary_path.clone();
            }
        }
        {
            let mut cguard = sess.client.lock().await;
            *cguard = Some(Arc::clone(&client));
        }

        // Re-establish all previously active port forwards against the freshly connected transport.
        let target = sess.target();
        let restored_ports = sess
            .port_forwards
            .restore_all(&target, Some(Arc::clone(&client)))
            .await;

        self.spawn_session_monitors(Arc::clone(&sess), client, config_dir.to_path_buf());

        let status = sess.status_dto();
        if restored_ports > 0 {
            self.emit_lifecycle(RemoteLifecycleEvent::PortsUpdated {
                ports: sess.port_forwards.list_forwards(),
            });
        }
        self.emit_lifecycle(RemoteLifecycleEvent::Reconnected {
            status: status.clone(),
            restored_buffers,
            restored_ports,
        });
        self.emit_lifecycle(RemoteLifecycleEvent::StateChanged {
            status: status.clone(),
        });

        Ok(RemoteReconnectResult {
            status,
            restored_buffers,
            restored_buffer_paths: restored_paths,
            restored_ports,
            upgraded_from_version: upgraded_from,
        })
    }

    /// Cleanly disconnects the active remote session, stops forwarded ports, kills child process,
    /// and returns the backend to `Local` mode.
    pub async fn disconnect_remote(&self) -> RemoteConnectionStatusDto {
        self.remote_active.store(false, Ordering::Release);
        self.editor_mirror.clear_all();
        let prev = self.session.write().ok().and_then(|mut g| g.take());
        if let Some(sess) = prev {
            sess.cancel_background_tasks();
            sess.port_forwards.stop_all();
            sess.dirty_journal.clear();
            let client_opt = sess.client.lock().await.take();
            if let Some(client) = client_opt {
                client.shutdown().await;
            }
        }
        let status = RemoteConnectionStatusDto::local();
        self.emit_lifecycle(RemoteLifecycleEvent::StateChanged {
            status: status.clone(),
        });
        status
    }

    /// Recomputes effective Workspace Trust for the active remote workspace from the authoritative
    /// trust store (respecting parent inheritance & explicit restrictions) and propagates it to `dc-server`.
    pub async fn sync_remote_trust(&self, _changed_uri: &str) {
        let Some(sess) = self.active_session() else {
            return;
        };
        let active_uri = sess.trust_uri();
        let trust_dir = crate::trust::trust_store_dir();
        let check_uri = active_uri.clone();
        let effective_trusted = tokio::task::spawn_blocking(move || {
            dc_core::require_trusted_workspace_in(&trust_dir, Path::new(&check_uri)).is_ok()
        })
        .await
        .unwrap_or(false);
        if let Ok(mut m) = sess.meta.write() {
            m.workspace_trusted = effective_trusted;
        }
        if let Ok(client) = sess.active_client().await {
            let _ = client
                .request::<Value>("sys.set_trust", json!({ "trusted": effective_trusted }))
                .await;
        }
        self.emit_lifecycle(RemoteLifecycleEvent::StateChanged {
            status: sess.status_dto(),
        });
    }

    /// Records/updates a dirty remote buffer snapshot so it survives unexpected disconnects.
    pub fn record_dirty_buffer(&self, snapshot: RemoteDirtyBufferSnapshot) {
        if let Some(sess) = self.active_session() {
            sess.dirty_journal.upsert(snapshot);
        }
    }

    /// Removes a buffer from the local dirty journal (on save or close).
    pub fn clear_dirty_buffer(&self, buffer_id: &str) {
        if let Some(sess) = self.active_session() {
            sess.dirty_journal.remove(buffer_id);
        }
    }

    /// Returns active remote forwarded ports formatted as [`ListeningPortInfo`] for Ports Monitor.
    pub fn forwarded_ports_as_listening(&self) -> Vec<ListeningPortInfo> {
        let Some(sess) = self.active_session() else {
            return Vec::new();
        };
        sess.port_forwards.as_listening_port_infos(&sess.label())
    }

    /// Lists active remote port forwards.
    pub fn list_forwarded_ports(&self) -> Vec<RemotePortForwardInfo> {
        let Some(sess) = self.active_session() else {
            return Vec::new();
        };
        sess.port_forwards.list_forwards()
    }

    /// Synchronously resets to `Local` mode (unit tests).
    #[cfg(test)]
    pub fn reset_to_local(&self) {
        self.remote_active.store(false, Ordering::Release);
        if let Ok(mut guard) = self.session.write() {
            *guard = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dc_remote::RemoteTargetKind;

    #[test]
    fn defaults_to_local_and_switches_trust_target_cleanly() {
        let mgr = BackendConnectionManager::new_local();
        assert_eq!(mgr.mode(), BackendConnectionMode::Local);
        assert!(!mgr.is_remote());
        assert_eq!(mgr.status_dto().kind, RemoteTargetKind::Local);
        assert_eq!(mgr.active_remote_trust_uri(), None);

        mgr.set_remote_descriptor(
            "remote://ssh/devbox/srv/app".to_string(),
            "/srv/app".to_string(),
            "SSH: devbox".to_string(),
        );
        assert_eq!(mgr.mode(), BackendConnectionMode::Remote);
        assert!(mgr.is_remote());
        assert_eq!(
            mgr.active_remote_trust_uri().as_deref(),
            Some("remote://ssh/devbox/srv/app")
        );
        assert_eq!(mgr.active_label().as_deref(), Some("SSH: devbox"));

        mgr.reset_to_local();
        assert_eq!(mgr.mode(), BackendConnectionMode::Local);
        assert_eq!(mgr.active_remote_trust_uri(), None);
    }
}
