//! Multiplexed async JSON-RPC client speaking to a headless `dc-server` over a single
//! stdio channel (SSH, `docker exec`, WSL, or direct local stdio).
//!
//! Includes pre-ready banner skipping, strict version/protocol handshake validation,
//! periodic heartbeat health checks, disconnect signaling, and dirty-buffer re-hydration.

use crate::protocol::{
    MAX_WIRE_FRAME_BYTES, REMOTE_PROTOCOL_VERSION, REMOTE_SERVER_VERSION,
    RemoteDirtyBufferSnapshot, RemoteWireEvent, ServerReadyInfo, WirePayload, decode_wire_frame,
    encode_wire_frame,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{Mutex as AsyncMutex, broadcast, mpsc, oneshot};

const READY_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(20);
const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const DEFAULT_HEARTBEAT_INTERVAL: Duration = Duration::from_secs(10);
const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_STDERR_TAIL: usize = 40;

/// Special error prefix allowing callers to distinguish client/server version conflicts
/// from generic transport failures and trigger automatic upgrade.
pub const VERSION_MISMATCH_PREFIX: &str = "REMOTE_SERVER_VERSION_MISMATCH:";

/// Thread-safe dirty buffer journal preserved across disconnects so unsaved edits survive
/// network drops and `dc-server` restarts without data loss.
#[derive(Debug, Default)]
pub struct DirtyBufferJournal {
    buffers: Mutex<HashMap<String, RemoteDirtyBufferSnapshot>>,
}

impl DirtyBufferJournal {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn upsert(&self, snapshot: RemoteDirtyBufferSnapshot) {
        if let Ok(mut guard) = self.buffers.lock() {
            guard.insert(snapshot.buffer_id.clone(), snapshot);
        }
    }

    pub fn remove(&self, buffer_id: &str) {
        if let Ok(mut guard) = self.buffers.lock() {
            guard.remove(buffer_id);
        }
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.buffers.lock() {
            guard.clear();
        }
    }

    pub fn len(&self) -> usize {
        self.buffers.lock().map(|g| g.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn snapshot_all(&self) -> Vec<RemoteDirtyBufferSnapshot> {
        let mut out: Vec<RemoteDirtyBufferSnapshot> = self
            .buffers
            .lock()
            .map(|g| g.values().cloned().collect())
            .unwrap_or_default();
        out.sort_by(|a, b| a.buffer_id.cmp(&b.buffer_id));
        out
    }
}

/// Options controlling client connection handshake and heartbeat cadence.
#[derive(Debug, Clone)]
pub struct RemoteClientOptions {
    pub expected_server_version: String,
    pub strict_version_match: bool,
    pub workspace_root: String,
    pub workspace_trusted: bool,
    pub heartbeat_interval: Duration,
    pub request_timeout: Duration,
}

impl Default for RemoteClientOptions {
    fn default() -> Self {
        Self {
            expected_server_version: REMOTE_SERVER_VERSION.to_string(),
            strict_version_match: true,
            workspace_root: "/".to_string(),
            workspace_trusted: false,
            heartbeat_interval: DEFAULT_HEARTBEAT_INTERVAL,
            request_timeout: DEFAULT_REQUEST_TIMEOUT,
        }
    }
}

type PendingMap = HashMap<u64, oneshot::Sender<DcResult<Value>>>;
type TcpTunnelMap = HashMap<String, mpsc::UnboundedSender<RemoteWireEvent>>;

/// Active multiplexed client session connected to a single `dc-server` process.
pub struct RemoteWorkspaceClient {
    ready_info: ServerReadyInfo,
    stdin: Arc<AsyncMutex<Option<ChildStdin>>>,
    pending: Arc<Mutex<PendingMap>>,
    events_tx: broadcast::Sender<RemoteWireEvent>,
    tcp_tunnels: Arc<Mutex<TcpTunnelMap>>,
    connected: Arc<AtomicBool>,
    next_id: AtomicU64,
    request_timeout: Duration,
    child: Arc<Mutex<Option<Child>>>,
    stderr_tail: Arc<Mutex<Vec<String>>>,
    tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
}

impl RemoteWorkspaceClient {
    /// Spawns a transport process from `argv`, waits for the `dc-server` `Ready` frame,
    /// validates protocol & server version, and starts the background event + heartbeat loops.
    pub async fn spawn_and_connect(
        argv: &[String],
        options: RemoteClientOptions,
    ) -> DcResult<Arc<Self>> {
        if argv.is_empty() || argv[0].trim().is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Remote transport argv must not be empty",
            ));
        }

        let mut cmd = Command::new(&argv[0]);
        cmd.args(&argv[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let mut child = cmd.spawn().map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to start remote transport '{}': {err}", argv[0]),
            )
        })?;

        let stdin = child.stdin.take().ok_or_else(|| {
            DcError::new(DcErrorCode::IoError, "Remote transport stdin unavailable")
        })?;
        let stdout = child.stdout.take().ok_or_else(|| {
            DcError::new(DcErrorCode::IoError, "Remote transport stdout unavailable")
        })?;
        let stderr = child.stderr.take();

        let stderr_tail = Arc::new(Mutex::new(Vec::<String>::new()));
        let mut tasks = Vec::new();

        if let Some(err_pipe) = stderr {
            let tail_ref = Arc::clone(&stderr_tail);
            tasks.push(tokio::spawn(async move {
                let mut reader = BufReader::new(err_pipe);
                let mut line = String::new();
                loop {
                    line.clear();
                    match reader.read_line(&mut line).await {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            let clean = line.trim().to_string();
                            if !clean.is_empty()
                                && let Ok(mut guard) = tail_ref.lock()
                            {
                                if guard.len() >= MAX_STDERR_TAIL {
                                    guard.remove(0);
                                }
                                guard.push(clean);
                            }
                        }
                    }
                }
            }));
        }

        let (ready_tx, ready_rx) = oneshot::channel::<DcResult<ServerReadyInfo>>();
        let pending: Arc<Mutex<PendingMap>> = Arc::new(Mutex::new(HashMap::new()));
        let (events_tx, _) = broadcast::channel::<RemoteWireEvent>(512);
        let tcp_tunnels: Arc<Mutex<TcpTunnelMap>> = Arc::new(Mutex::new(HashMap::new()));
        let connected = Arc::new(AtomicBool::new(true));

        let pending_reader = Arc::clone(&pending);
        let events_reader = events_tx.clone();
        let tcp_tunnels_reader = Arc::clone(&tcp_tunnels);
        let connected_reader = Arc::clone(&connected);
        let stderr_reader = Arc::clone(&stderr_tail);

        tasks.push(tokio::spawn(async move {
            let mut reader = BufReader::new(stdout);
            let mut ready_slot = Some(ready_tx);
            let mut buf = Vec::new();
            let disconnect_reason: String;

            loop {
                buf.clear();
                match reader.read_until(b'\n', &mut buf).await {
                    Ok(0) => {
                        let tail = stderr_reader
                            .lock()
                            .map(|g| g.join(" | "))
                            .unwrap_or_default();
                        disconnect_reason = if tail.is_empty() {
                            "Remote server stream closed (EOF)".to_string()
                        } else {
                            format!("Remote server closed: {tail}")
                        };
                        break;
                    }
                    Err(err) => {
                        disconnect_reason = format!("Remote transport read error: {err}");
                        break;
                    }
                    Ok(n) if n > MAX_WIRE_FRAME_BYTES => {
                        disconnect_reason =
                            "Incoming remote wire frame exceeded 16 MiB limit".to_string();
                        break;
                    }
                    Ok(_) => {
                        let line = String::from_utf8_lossy(&buf);
                        match decode_wire_frame(&line) {
                            Ok(None) => continue,
                            Err(err) => {
                                if let Some(tx) = ready_slot.take() {
                                    let _ = tx.send(Err(err));
                                    disconnect_reason = "Protocol error during startup".to_string();
                                    break;
                                }
                            }
                            Ok(Some(WirePayload::Ready(info))) => {
                                if let Some(tx) = ready_slot.take() {
                                    let _ = tx.send(Ok(info));
                                }
                            }
                            Ok(Some(WirePayload::Response {
                                id,
                                ok,
                                result,
                                error,
                            })) => {
                                let waiter = pending_reader
                                    .lock()
                                    .ok()
                                    .and_then(|mut map| map.remove(&id));
                                if let Some(tx) = waiter {
                                    if ok {
                                        let _ = tx.send(Ok(result.unwrap_or(Value::Null)));
                                    } else {
                                        let err = error.unwrap_or_else(|| {
                                            DcError::new(
                                                DcErrorCode::Internal,
                                                "Remote server returned error without details",
                                            )
                                        });
                                        let _ = tx.send(Err(err));
                                    }
                                }
                            }
                            Ok(Some(WirePayload::Event(ev))) => {
                                if ev.stream == "tcp" {
                                    // Route TCP tunnel data directly to its dedicated lossless mpsc channel
                                    // so high-throughput bursts never suffer broadcast lag/drops or starve
                                    // LSP/PTY/ACP events on the general broadcast bus.
                                    let routed = tcp_tunnels_reader
                                        .lock()
                                        .ok()
                                        .and_then(|map| map.get(&ev.session_id).cloned());
                                    if let Some(tx) = routed {
                                        let _ = tx.send(ev);
                                    } else {
                                        let _ = events_reader.send(ev);
                                    }
                                } else {
                                    let _ = events_reader.send(ev);
                                }
                            }
                            Ok(Some(WirePayload::Request { .. } | WirePayload::Cancel { .. })) => {}
                        }
                    }
                }
            }

            connected_reader.store(false, Ordering::SeqCst);
            if let Some(tx) = ready_slot.take() {
                let _ = tx.send(Err(DcError::new(
                    DcErrorCode::IoError,
                    disconnect_reason.clone(),
                )));
            }
            if let Ok(mut map) = pending_reader.lock() {
                for (_, waiter) in map.drain() {
                    let _ = waiter.send(Err(DcError::new(
                        DcErrorCode::IoError,
                        disconnect_reason.clone(),
                    )));
                }
            }
            if let Ok(mut tunnels) = tcp_tunnels_reader.lock() {
                tunnels.clear();
            }
            let _ = events_reader.send(RemoteWireEvent {
                stream: "lifecycle".to_string(),
                session_id: "connection".to_string(),
                payload: json!({
                    "kind": "disconnected",
                    "reason": disconnect_reason,
                }),
            });
        }));

        let ready_info = match tokio::time::timeout(READY_HANDSHAKE_TIMEOUT, ready_rx).await {
            Ok(Ok(Ok(info))) => info,
            Ok(Ok(Err(err))) => {
                let _ = child.start_kill();
                return Err(err);
            }
            Ok(Err(_)) => {
                let _ = child.start_kill();
                return Err(DcError::new(
                    DcErrorCode::IoError,
                    "Remote server exited before sending Ready handshake",
                ));
            }
            Err(_) => {
                let _ = child.start_kill();
                return Err(DcError::new(
                    DcErrorCode::Cancelled,
                    "Timed out waiting for dc-server Ready handshake",
                ));
            }
        };

        // Strict protocol and server version validation.
        if ready_info.protocol_version != REMOTE_PROTOCOL_VERSION {
            let _ = child.start_kill();
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "{VERSION_MISMATCH_PREFIX} protocol version {} != expected {REMOTE_PROTOCOL_VERSION}",
                    ready_info.protocol_version
                ),
            ));
        }
        if options.strict_version_match
            && ready_info.server_version != options.expected_server_version
        {
            let _ = child.start_kill();
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "{VERSION_MISMATCH_PREFIX} server={} client={}",
                    ready_info.server_version, options.expected_server_version
                ),
            ));
        }

        let client = Arc::new(Self {
            ready_info,
            stdin: Arc::new(AsyncMutex::new(Some(stdin))),
            pending,
            events_tx,
            tcp_tunnels,
            connected,
            next_id: AtomicU64::new(1),
            request_timeout: options.request_timeout,
            child: Arc::new(Mutex::new(Some(child))),
            stderr_tail,
            tasks: Mutex::new(tasks),
        });

        // Perform explicit handshake configuring workspace root and authoritative trust bit.
        let _: Value = client
            .request_raw(
                "sys.handshake",
                json!({
                    "clientVersion": options.expected_server_version,
                    "protocolVersion": REMOTE_PROTOCOL_VERSION,
                    "workspaceRoot": options.workspace_root,
                    "trusted": options.workspace_trusted,
                }),
            )
            .await?;

        // Start periodic heartbeat monitor.
        if !options.heartbeat_interval.is_zero() {
            let weak_client = Arc::downgrade(&client);
            let interval = options.heartbeat_interval;
            let hb_handle = tokio::spawn(async move {
                let mut ticker = tokio::time::interval(interval);
                ticker.tick().await; // skip immediate tick
                loop {
                    ticker.tick().await;
                    let Some(c) = weak_client.upgrade() else {
                        break;
                    };
                    if !c.is_connected() {
                        break;
                    }
                    let ping_res = tokio::time::timeout(
                        HEARTBEAT_TIMEOUT,
                        c.request_raw("sys.ping", json!({})),
                    )
                    .await;
                    if !matches!(ping_res, Ok(Ok(_))) {
                        c.mark_disconnected("Remote server heartbeat timed out");
                        break;
                    }
                }
            });
            if let Ok(mut guard) = client.tasks.lock() {
                guard.push(hb_handle);
            }
        }

        Ok(client)
    }

    pub fn ready_info(&self) -> &ServerReadyInfo {
        &self.ready_info
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Acquire)
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<RemoteWireEvent> {
        self.events_tx.subscribe()
    }

    /// Registers a dedicated lossless `mpsc` receiver for incoming `stream == "tcp"` frames
    /// belonging to `tunnel_id` (eliminates broadcast ring-buffer drops during high-throughput bursts).
    pub fn register_tcp_tunnel(&self, tunnel_id: &str) -> mpsc::UnboundedReceiver<RemoteWireEvent> {
        let (tx, rx) = mpsc::unbounded_channel();
        if let Ok(mut guard) = self.tcp_tunnels.lock() {
            guard.insert(tunnel_id.to_string(), tx);
        }
        rx
    }

    /// Unregisters a previously registered TCP tunnel demux channel.
    pub fn unregister_tcp_tunnel(&self, tunnel_id: &str) {
        if let Ok(mut guard) = self.tcp_tunnels.lock() {
            guard.remove(tunnel_id);
        }
    }

    pub fn stderr_tail(&self) -> Vec<String> {
        self.stderr_tail
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    /// Sends a typed JSON-RPC request over the multiplexed channel and deserializes the result.
    pub async fn request<T: DeserializeOwned>(&self, method: &str, params: Value) -> DcResult<T> {
        let value = self.request_raw(method, params).await?;
        serde_json::from_value(value).map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Failed to decode remote response for '{method}': {err}"),
            )
        })
    }

    /// Sends a raw JSON-RPC request over the multiplexed channel.
    pub async fn request_raw(&self, method: &str, params: Value) -> DcResult<Value> {
        if !self.is_connected() {
            return Err(DcError::new(
                DcErrorCode::IoError,
                "Remote workspace is disconnected; reconnect to continue",
            ));
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let frame = encode_wire_frame(&WirePayload::Request {
            id,
            method: method.to_string(),
            params,
        })?;

        let (tx, rx) = oneshot::channel();
        {
            let mut guard = self.pending.lock().map_err(|_| {
                DcError::new(DcErrorCode::Internal, "Remote pending map mutex poisoned")
            })?;
            guard.insert(id, tx);
        }

        let write_result = {
            let mut guard = self.stdin.lock().await;
            match guard.as_mut() {
                Some(pipe) => {
                    let w = pipe.write_all(frame.as_bytes()).await;
                    if w.is_ok() { pipe.flush().await } else { w }
                }
                None => Err(std::io::Error::new(
                    std::io::ErrorKind::BrokenPipe,
                    "Remote stdin already closed",
                )),
            }
        };

        if let Err(err) = write_result {
            if let Ok(mut guard) = self.pending.lock() {
                guard.remove(&id);
            }
            self.mark_disconnected(&format!("Failed writing to remote server: {err}"));
            return Err(DcError::new(
                DcErrorCode::IoError,
                format!("Failed sending '{method}' to remote server: {err}"),
            ));
        }

        match tokio::time::timeout(self.request_timeout, rx).await {
            Ok(Ok(res)) => res,
            Ok(Err(_)) => Err(DcError::new(
                DcErrorCode::IoError,
                format!("Remote server closed while awaiting '{method}'"),
            )),
            Err(_) => {
                if let Ok(mut guard) = self.pending.lock() {
                    guard.remove(&id);
                }
                Err(DcError::new(
                    DcErrorCode::Cancelled,
                    format!("Remote request '{method}' timed out"),
                ))
            }
        }
    }

    /// Re-hydrates all dirty unsaved buffers onto a freshly connected `dc-server` instance.
    pub async fn rehydrate_dirty_buffers(
        &self,
        snapshots: &[RemoteDirtyBufferSnapshot],
    ) -> DcResult<usize> {
        let mut restored = 0usize;
        for snap in snapshots {
            let _: Value = self
                .request_raw(
                    "editor.rehydrate_buffer",
                    json!({
                        "bufferId": snap.buffer_id,
                        "path": snap.path,
                        "content": snap.content,
                        "language": snap.language,
                        "caretLine": snap.caret_line,
                        "caretCol": snap.caret_col,
                    }),
                )
                .await?;
            restored += 1;
        }
        Ok(restored)
    }

    /// Propagates an authoritative Workspace Trust change (`true` / `false`) to `dc-server`.
    pub async fn set_workspace_trusted(&self, trusted: bool) -> DcResult<()> {
        let _: Value = self
            .request_raw("sys.set_trust", json!({ "trusted": trusted }))
            .await?;
        Ok(())
    }

    /// Terminates the underlying child process to simulate or enforce disconnect.
    pub fn force_kill_transport(&self) {
        self.connected.store(false, Ordering::SeqCst);
        if let Ok(mut guard) = self.child.lock()
            && let Some(mut ch) = guard.take()
        {
            let _ = ch.start_kill();
        }
    }

    /// Gracefully shuts down `dc-server` and cleans up transport handles.
    pub async fn shutdown(&self) {
        if self.is_connected() {
            let _ = tokio::time::timeout(
                Duration::from_secs(2),
                self.request_raw("sys.shutdown", json!({})),
            )
            .await;
        }
        self.connected.store(false, Ordering::SeqCst);
        {
            let mut stdin_guard = self.stdin.lock().await;
            *stdin_guard = None;
        }
        if let Ok(mut guard) = self.child.lock()
            && let Some(mut ch) = guard.take()
        {
            let _ = ch.start_kill();
        }
        if let Ok(mut guard) = self.tasks.lock() {
            for handle in guard.drain(..) {
                handle.abort();
            }
        }
        if let Ok(mut tunnels) = self.tcp_tunnels.lock() {
            tunnels.clear();
        }
    }

    fn mark_disconnected(&self, reason: &str) {
        if self.connected.swap(false, Ordering::SeqCst) {
            if let Ok(mut map) = self.pending.lock() {
                for (_, waiter) in map.drain() {
                    let _ =
                        waiter.send(Err(DcError::new(DcErrorCode::IoError, reason.to_string())));
                }
            }
            if let Ok(mut tunnels) = self.tcp_tunnels.lock() {
                tunnels.clear();
            }
            let _ = self.events_tx.send(RemoteWireEvent {
                stream: "lifecycle".to_string(),
                session_id: "connection".to_string(),
                payload: json!({
                    "kind": "disconnected",
                    "reason": reason,
                }),
            });
        }
    }
}

impl Drop for RemoteWorkspaceClient {
    fn drop(&mut self) {
        self.connected.store(false, Ordering::SeqCst);
        if let Ok(mut guard) = self.child.lock()
            && let Some(mut ch) = guard.take()
        {
            let _ = ch.start_kill();
        }
        if let Ok(mut guard) = self.tasks.lock() {
            for handle in guard.drain(..) {
                handle.abort();
            }
        }
    }
}

/// Checks if a `DcError` indicates a client/server version conflict eligible for auto-upgrade.
pub fn is_version_mismatch_error(err: &DcError) -> bool {
    err.message.contains(VERSION_MISMATCH_PREFIX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dirty_buffer_journal_tracks_upserts_and_clears_deterministically() {
        let journal = DirtyBufferJournal::new();
        assert!(journal.is_empty());

        journal.upsert(RemoteDirtyBufferSnapshot {
            buffer_id: "buf-2".to_string(),
            path: Some("/srv/app/b.ts".to_string()),
            content: "const b = 2;".to_string(),
            language: "typescript".to_string(),
            caret_line: 0,
            caret_col: 12,
            revision: 3,
        });
        journal.upsert(RemoteDirtyBufferSnapshot {
            buffer_id: "buf-1".to_string(),
            path: Some("/srv/app/a.ts".to_string()),
            content: "const a = 1;".to_string(),
            language: "typescript".to_string(),
            caret_line: 0,
            caret_col: 5,
            revision: 1,
        });
        assert_eq!(journal.len(), 2);
        let snap = journal.snapshot_all();
        assert_eq!(snap[0].buffer_id, "buf-1");
        assert_eq!(snap[1].buffer_id, "buf-2");

        journal.remove("buf-1");
        assert_eq!(journal.len(), 1);
        journal.clear();
        assert!(journal.is_empty());
    }
}
