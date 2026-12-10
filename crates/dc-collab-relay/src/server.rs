//! Hardened zero-knowledge WebSocket relay server implementation.

use dc_core::{DcError, DcErrorCode, DcResult};
use futures_util::{SinkExt, StreamExt};
use rustls_pki_types::pem::PemObject;
use rustls_pki_types::{CertificateDer, PrivateKeyDer};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

/// Default maximum WebSocket message/frame size (512 KiB).
pub const DEFAULT_MAX_FRAME_BYTES: usize = 512 * 1024;
/// Default maximum concurrent rooms hosted by a single relay instance.
pub const DEFAULT_MAX_ROOMS: usize = 256;
/// Default maximum clients (1 host + guests) permitted in a single room.
pub const DEFAULT_MAX_CLIENTS_PER_ROOM: usize = 16;
/// Default global concurrent TCP/WebSocket connections limit.
pub const DEFAULT_MAX_CONNECTIONS: usize = 1024;
/// Default per-connection sustained message rate limit (messages per second).
pub const DEFAULT_MAX_MESSAGES_PER_SEC: u32 = 120;
/// Default idle timeout before closing an inactive connection (seconds).
pub const DEFAULT_IDLE_TIMEOUT_SECS: u64 = 300;
/// Maximum allowed `room_id` byte length.
const MAX_ROOM_ID_LEN: usize = 128;

static RUSTLS_PROVIDER_INIT: Once = Once::new();

#[allow(deprecated)] // Workspace standardizes on the ring rustls provider (no CMake/aws-lc-rs build dependency).
fn ensure_rustls_provider() {
    RUSTLS_PROVIDER_INIT.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

/// Optional test/telemetry hook invoked with every opaque forwarded ciphertext payload.
pub type RelayFrameObserver = Arc<dyn Fn(&str, &str, &str) + Send + Sync>;

/// Runtime configuration and security limits for [`RelayServer`].
#[derive(Clone)]
pub struct RelayConfig {
    pub bind_addr: String,
    pub max_frame_bytes: usize,
    pub max_rooms: usize,
    pub max_clients_per_room: usize,
    pub max_connections: usize,
    pub max_messages_per_sec: u32,
    pub idle_timeout: Duration,
    /// Optional pre-shared bearer token required on `RegisterHost` / `RegisterGuest`.
    pub auth_token: Option<String>,
    /// Optional TLS certificate chain PEM file path (`wss://`).
    pub tls_cert_path: Option<PathBuf>,
    /// Optional TLS private key PEM file path (`wss://`).
    pub tls_key_path: Option<PathBuf>,
    /// Optional observer callback for forwarded ciphertext frames (used in E2EE verification tests).
    pub frame_observer: Option<RelayFrameObserver>,
}

impl std::fmt::Debug for RelayConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RelayConfig")
            .field("bind_addr", &self.bind_addr)
            .field("max_frame_bytes", &self.max_frame_bytes)
            .field("max_rooms", &self.max_rooms)
            .field("max_clients_per_room", &self.max_clients_per_room)
            .field("max_connections", &self.max_connections)
            .field("max_messages_per_sec", &self.max_messages_per_sec)
            .field("idle_timeout", &self.idle_timeout)
            .field("has_auth_token", &self.auth_token.is_some())
            .field("tls_enabled", &self.tls_cert_path.is_some())
            .finish()
    }
}

impl Default for RelayConfig {
    fn default() -> Self {
        Self {
            bind_addr: "127.0.0.1:8787".to_string(),
            max_frame_bytes: DEFAULT_MAX_FRAME_BYTES,
            max_rooms: DEFAULT_MAX_ROOMS,
            max_clients_per_room: DEFAULT_MAX_CLIENTS_PER_ROOM,
            max_connections: DEFAULT_MAX_CONNECTIONS,
            max_messages_per_sec: DEFAULT_MAX_MESSAGES_PER_SEC,
            idle_timeout: Duration::from_secs(DEFAULT_IDLE_TIMEOUT_SECS),
            auth_token: None,
            tls_cert_path: None,
            tls_key_path: None,
            frame_observer: None,
        }
    }
}

/// Wire envelope exchanged exclusively between relay endpoints and [`RelayServer`].
///
/// The `payload` field carries opaque end-to-end encrypted JSON (`EncryptedFrameEnvelope`).
/// The relay never decrypts or inspects inner application messages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "relayType",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum RelayWireMessage {
    /// Host registers a new encrypted room under `room_id`.
    RegisterHost {
        room_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        auth_token: Option<String>,
    },
    /// Guest attaches to an existing `room_id` to reach its host.
    RegisterGuest {
        room_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        auth_token: Option<String>,
    },
    /// Confirmation returned by the relay with the relay-assigned authenticated `conn_id`.
    Registered {
        room_id: String,
        conn_id: String,
        role: String,
    },
    /// Client -> Relay: forwards an opaque encrypted payload to the host (if guest)
    /// or to a specific guest `target_conn_id` / all guests in the room (if host).
    Forward {
        room_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_conn_id: Option<String>,
        payload: String,
    },
    /// Relay -> Client: delivers an opaque encrypted payload tagged with the relay-authenticated
    /// `from_conn_id` so the host can bind every connection slot without spoofing.
    Delivered {
        room_id: String,
        from_conn_id: String,
        payload: String,
    },
    /// Relay -> Host: notifies the host that a guest connection dropped.
    PeerLeft { room_id: String, conn_id: String },
    /// Relay -> Guests: notifies all guests that the host closed or disconnected from the room.
    RoomClosed { room_id: String, reason: String },
    /// Relay -> Client: structured error before closing or rejecting a frame.
    RelayError { code: String, message: String },
}

/// Live operational counters exposed for monitoring and tests.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayStatsSnapshot {
    pub active_connections: usize,
    pub active_rooms: usize,
    pub forwarded_frames: u64,
    pub rejected_frames: u64,
}

type OutTx = mpsc::Sender<RelayWireMessage>;

struct RoomEntry {
    host_conn_id: String,
    host_tx: OutTx,
    guests: HashMap<String, OutTx>,
}

struct RelayState {
    config: RelayConfig,
    rooms: Mutex<HashMap<String, RoomEntry>>,
    client_tasks: Mutex<HashMap<u64, JoinHandle<()>>>,
    next_task_id: AtomicU64,
    active_connections: AtomicUsize,
    forwarded_frames: AtomicU64,
    rejected_frames: AtomicU64,
}

impl RelayState {
    fn stats(&self) -> RelayStatsSnapshot {
        let active_rooms = self.rooms.lock().map(|g| g.len()).unwrap_or(0);
        RelayStatsSnapshot {
            active_connections: self.active_connections.load(Ordering::Relaxed),
            active_rooms,
            forwarded_frames: self.forwarded_frames.load(Ordering::Relaxed),
            rejected_frames: self.rejected_frames.load(Ordering::Relaxed),
        }
    }
}

struct ConnectionSlotGuard {
    state: Arc<RelayState>,
}

impl Drop for ConnectionSlotGuard {
    fn drop(&mut self) {
        self.state.active_connections.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Simple token-bucket rate limiter per WebSocket connection.
struct TokenBucket {
    rate_per_sec: f64,
    burst: f64,
    tokens: f64,
    last_refill: Instant,
}

impl TokenBucket {
    fn new(rate_per_sec: u32) -> Self {
        let rate = f64::from(rate_per_sec.max(1));
        let burst = (rate * 2.0).max(16.0);
        Self {
            rate_per_sec: rate,
            burst,
            tokens: burst,
            last_refill: Instant::now(),
        }
    }

    fn allow(&mut self) -> bool {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_refill).as_secs_f64();
        self.last_refill = now;
        self.tokens = (self.tokens + elapsed * self.rate_per_sec).min(self.burst);
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff: u8 = if a.len() == b.len() { 0 } else { 1 };
    let max_len = a.len().max(b.len());
    for i in 0..max_len {
        let ba = a.get(i).copied().unwrap_or(0);
        let bb = b.get(i).copied().unwrap_or(0);
        diff |= std::hint::black_box(ba ^ bb);
    }
    std::hint::black_box(diff) == 0
}

fn validate_room_id(room_id: &str) -> bool {
    !room_id.is_empty()
        && room_id.len() <= MAX_ROOM_ID_LEN
        && room_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

static FALLBACK_CONN_SEQ: AtomicU64 = AtomicU64::new(1);

fn generate_conn_id(prefix: &str) -> DcResult<String> {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(|err| {
        let seq = FALLBACK_CONN_SEQ.fetch_add(1, Ordering::Relaxed);
        DcError::new(
            DcErrorCode::Internal,
            format!("OS CSPRNG failed generating relay conn_id ({seq}): {err}"),
        )
    })?;
    let mut hex = String::with_capacity(16);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Ok(format!("{prefix}-{hex}"))
}

fn build_tls_acceptor(cert_path: &PathBuf, key_path: &PathBuf) -> DcResult<TlsAcceptor> {
    ensure_rustls_provider();
    let certs: Vec<CertificateDer<'static>> = CertificateDer::pem_file_iter(cert_path)
        .map_err(|err| {
            DcError::with_path(
                DcErrorCode::IoError,
                format!("Failed to read TLS certificate PEM: {err}"),
                cert_path,
            )
        })?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| {
            DcError::with_path(
                DcErrorCode::InvalidInput,
                format!("Invalid TLS certificate PEM: {err}"),
                cert_path,
            )
        })?;
    if certs.is_empty() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidInput,
            "TLS certificate PEM contains no certificates",
            cert_path,
        ));
    }
    let key = PrivateKeyDer::from_pem_file(key_path).map_err(|err| {
        DcError::with_path(
            DcErrorCode::InvalidInput,
            format!("Failed to load TLS private key PEM: {err}"),
            key_path,
        )
    })?;
    let server_cfg = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Failed to build TLS server configuration: {err}"),
            )
        })?;
    Ok(TlsAcceptor::from(Arc::new(server_cfg)))
}

/// Running zero-knowledge WebSocket relay server instance.
pub struct RelayServer {
    local_addr: SocketAddr,
    tls_enabled: bool,
    state: Arc<RelayState>,
    accept_task: JoinHandle<()>,
}

impl RelayServer {
    /// Starts the relay server with the provided [`RelayConfig`].
    pub async fn start(config: RelayConfig) -> DcResult<Self> {
        let tls_acceptor = match (&config.tls_cert_path, &config.tls_key_path) {
            (Some(cert), Some(key)) => {
                let cert_c = cert.clone();
                let key_c = key.clone();
                let acc = tokio::task::spawn_blocking(move || build_tls_acceptor(&cert_c, &key_c))
                    .await
                    .map_err(|err| {
                        DcError::new(
                            DcErrorCode::Internal,
                            format!("TLS loader task failed: {err}"),
                        )
                    })??;
                Some(acc)
            }
            (None, None) => None,
            _ => {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "Both --tls-cert and --tls-key must be provided together to enable TLS",
                ));
            }
        };

        let listener = TcpListener::bind(&config.bind_addr).await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!(
                    "Failed to bind dc-collab-relay on '{}': {err}",
                    config.bind_addr
                ),
            )
        })?;
        let local_addr = listener.local_addr().map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to query relay listener address: {err}"),
            )
        })?;

        let tls_enabled = tls_acceptor.is_some();
        let state = Arc::new(RelayState {
            config,
            rooms: Mutex::new(HashMap::new()),
            client_tasks: Mutex::new(HashMap::new()),
            next_task_id: AtomicU64::new(1),
            active_connections: AtomicUsize::new(0),
            forwarded_frames: AtomicU64::new(0),
            rejected_frames: AtomicU64::new(0),
        });

        let state_accept = Arc::clone(&state);
        let accept_task = tokio::spawn(async move {
            loop {
                let Ok((tcp, _peer)) = listener.accept().await else {
                    break;
                };
                let prev = state_accept
                    .active_connections
                    .fetch_add(1, Ordering::AcqRel);
                if prev >= state_accept.config.max_connections {
                    state_accept
                        .active_connections
                        .fetch_sub(1, Ordering::AcqRel);
                    state_accept.rejected_frames.fetch_add(1, Ordering::Relaxed);
                    drop(tcp);
                    continue;
                }
                let conn_guard = ConnectionSlotGuard {
                    state: Arc::clone(&state_accept),
                };
                let st = Arc::clone(&state_accept);
                let st_done = Arc::clone(&state_accept);
                let acc = tls_acceptor.clone();
                let task_id = state_accept.next_task_id.fetch_add(1, Ordering::Relaxed);
                let handle = tokio::spawn(async move {
                    let _guard = conn_guard;
                    handle_tcp_connection(tcp, acc, st).await;
                    if let Ok(mut tasks) = st_done.client_tasks.lock() {
                        tasks.remove(&task_id);
                    }
                });
                if let Ok(mut tasks) = state_accept.client_tasks.lock() {
                    tasks.insert(task_id, handle);
                }
            }
        });

        Ok(Self {
            local_addr,
            tls_enabled,
            state,
            accept_task,
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    pub fn tls_enabled(&self) -> bool {
        self.tls_enabled
    }

    pub fn ws_url(&self) -> String {
        let scheme = if self.tls_enabled { "wss" } else { "ws" };
        format!("{scheme}://{}", self.local_addr)
    }

    pub fn stats(&self) -> RelayStatsSnapshot {
        self.state.stats()
    }

    /// Gracefully stops accepting new connections, closes all active rooms, and aborts active client tasks.
    pub fn shutdown(&self) {
        self.accept_task.abort();
        if let Ok(mut rooms) = self.state.rooms.lock() {
            for (room_id, room) in rooms.drain() {
                for tx in room.guests.values() {
                    let _ = tx.try_send(RelayWireMessage::RoomClosed {
                        room_id: room_id.clone(),
                        reason: "Relay shutting down".to_string(),
                    });
                }
                let _ = room.host_tx.try_send(RelayWireMessage::RoomClosed {
                    room_id,
                    reason: "Relay shutting down".to_string(),
                });
            }
        }
        let handles: Vec<JoinHandle<()>> = if let Ok(mut tasks) = self.state.client_tasks.lock() {
            tasks.drain().map(|(_, h)| h).collect()
        } else {
            Vec::new()
        };
        for handle in handles {
            handle.abort();
        }
    }
}

impl Drop for RelayServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn ws_config(max_frame_bytes: usize) -> WebSocketConfig {
    let mut cfg = WebSocketConfig::default();
    cfg.max_message_size = Some(max_frame_bytes);
    cfg.max_frame_size = Some(max_frame_bytes);
    cfg
}

async fn handle_tcp_connection(
    tcp: TcpStream,
    tls_acceptor: Option<TlsAcceptor>,
    state: Arc<RelayState>,
) {
    let _ = tcp.set_nodelay(true);
    let handshake_timeout = Duration::from_secs(15);
    if let Some(acceptor) = tls_acceptor {
        let Ok(Ok(tls_stream)) =
            tokio::time::timeout(handshake_timeout, acceptor.accept(tcp)).await
        else {
            state.rejected_frames.fetch_add(1, Ordering::Relaxed);
            return;
        };
        handle_ws_stream(tls_stream, state).await;
    } else {
        handle_ws_stream(tcp, state).await;
    }
}

async fn handle_ws_stream<S>(stream: S, state: Arc<RelayState>)
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let ws_cfg = ws_config(state.config.max_frame_bytes);
    let Ok(Ok(ws_stream)) = tokio::time::timeout(
        Duration::from_secs(15),
        tokio_tungstenite::accept_async_with_config(stream, Some(ws_cfg)),
    )
    .await
    else {
        state.rejected_frames.fetch_add(1, Ordering::Relaxed);
        return;
    };

    let (mut ws_write, mut ws_read) = ws_stream.split();
    let (out_tx, mut out_rx) = mpsc::channel::<RelayWireMessage>(256);

    let writer = tokio::spawn(async move {
        while let Some(msg) = out_rx.recv().await {
            if let Ok(json) = serde_json::to_string(&msg)
                && ws_write.send(Message::Text(json.into())).await.is_err()
            {
                break;
            }
        }
    });

    // Step 1: Expect RegisterHost or RegisterGuest within 15 seconds.
    let reg_msg =
        match tokio::time::timeout(Duration::from_secs(15), read_next_text(&mut ws_read)).await {
            Ok(Some(text)) if text.len() <= state.config.max_frame_bytes => {
                serde_json::from_str::<RelayWireMessage>(&text).ok()
            }
            _ => None,
        };

    let Some(reg) = reg_msg else {
        state.rejected_frames.fetch_add(1, Ordering::Relaxed);
        let _ = out_tx
            .send(RelayWireMessage::RelayError {
                code: "invalidRegistration".to_string(),
                message: "Expected RegisterHost or RegisterGuest frame".to_string(),
            })
            .await;
        tokio::time::sleep(Duration::from_millis(25)).await;
        writer.abort();
        return;
    };

    let registration = match reg {
        RelayWireMessage::RegisterHost {
            room_id,
            auth_token,
        } => register_connection(
            &state,
            &room_id,
            auth_token.as_deref(),
            true,
            out_tx.clone(),
        ),
        RelayWireMessage::RegisterGuest {
            room_id,
            auth_token,
        } => register_connection(
            &state,
            &room_id,
            auth_token.as_deref(),
            false,
            out_tx.clone(),
        ),
        _ => Err((
            "invalidRegistration".to_string(),
            "First frame must register as host or guest".to_string(),
        )),
    };

    let (room_id, conn_id, is_host) = match registration {
        Ok(info) => info,
        Err((code, message)) => {
            state.rejected_frames.fetch_add(1, Ordering::Relaxed);
            let _ = out_tx
                .send(RelayWireMessage::RelayError { code, message })
                .await;
            tokio::time::sleep(Duration::from_millis(25)).await;
            writer.abort();
            return;
        }
    };

    let _ = out_tx
        .send(RelayWireMessage::Registered {
            room_id: room_id.clone(),
            conn_id: conn_id.clone(),
            role: if is_host {
                "host".to_string()
            } else {
                "guest".to_string()
            },
        })
        .await;

    // Step 2: Forward opaque encrypted frames with rate-limiting and idle timeout.
    let mut bucket = TokenBucket::new(state.config.max_messages_per_sec);
    let idle_timeout = state.config.idle_timeout;

    loop {
        let next_frame = tokio::time::timeout(idle_timeout, ws_read.next()).await;
        let frame = match next_frame {
            Ok(Some(Ok(f))) => f,
            _ => break,
        };

        let text = match frame {
            Message::Text(t) => t,
            Message::Close(_) => break,
            Message::Ping(_) | Message::Pong(_) => continue,
            _ => {
                state.rejected_frames.fetch_add(1, Ordering::Relaxed);
                continue;
            }
        };

        if text.len() > state.config.max_frame_bytes {
            state.rejected_frames.fetch_add(1, Ordering::Relaxed);
            let _ = out_tx.try_send(RelayWireMessage::RelayError {
                code: "frameTooLarge".to_string(),
                message: "Frame exceeds relay maximum size".to_string(),
            });
            break;
        }

        if !bucket.allow() {
            state.rejected_frames.fetch_add(1, Ordering::Relaxed);
            let _ = out_tx.try_send(RelayWireMessage::RelayError {
                code: "rateLimited".to_string(),
                message: "Relay rate limit exceeded".to_string(),
            });
            continue;
        }

        let Ok(msg) = serde_json::from_str::<RelayWireMessage>(&text) else {
            state.rejected_frames.fetch_add(1, Ordering::Relaxed);
            continue;
        };

        if let RelayWireMessage::Forward {
            room_id: msg_room,
            target_conn_id,
            payload,
        } = msg
        {
            if msg_room != room_id || payload.len() > state.config.max_frame_bytes {
                state.rejected_frames.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            if let Some(ref obs) = state.config.frame_observer {
                obs(&room_id, &conn_id, &payload);
            }
            route_encrypted_payload(
                &state,
                &room_id,
                &conn_id,
                is_host,
                target_conn_id.as_deref(),
                payload,
            );
        }
    }

    cleanup_connection(&state, &room_id, &conn_id, is_host);
    writer.abort();
}

async fn read_next_text<S>(ws_read: &mut S) -> Option<String>
where
    S: futures_util::Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    while let Some(Ok(frame)) = ws_read.next().await {
        match frame {
            Message::Text(t) => return Some(t.to_string()),
            Message::Ping(_) | Message::Pong(_) => continue,
            Message::Close(_) => return None,
            _ => return None,
        }
    }
    None
}

fn register_connection(
    state: &RelayState,
    room_id: &str,
    provided_auth: Option<&str>,
    is_host: bool,
    tx: OutTx,
) -> Result<(String, String, bool), (String, String)> {
    if !validate_room_id(room_id) {
        return Err((
            "invalidRoomId".to_string(),
            "Room ID must be 1..=128 ASCII alphanumeric, '-', or '_' characters".to_string(),
        ));
    }

    if let Some(expected) = state.config.auth_token.as_deref() {
        let actual = provided_auth.unwrap_or("");
        if !constant_time_eq(expected.as_bytes(), actual.as_bytes()) {
            return Err((
                "unauthorized".to_string(),
                "Invalid relay authentication token".to_string(),
            ));
        }
    }

    let mut rooms = state
        .rooms
        .lock()
        .map_err(|_| ("internal".to_string(), "Relay state poisoned".to_string()))?;

    if is_host {
        if rooms.contains_key(room_id) {
            return Err((
                "roomExists".to_string(),
                "A host is already registered for this room".to_string(),
            ));
        }
        if rooms.len() >= state.config.max_rooms {
            return Err((
                "relayFull".to_string(),
                "Relay has reached maximum concurrent rooms".to_string(),
            ));
        }
        let conn_id = "host".to_string();
        rooms.insert(
            room_id.to_string(),
            RoomEntry {
                host_conn_id: conn_id.clone(),
                host_tx: tx,
                guests: HashMap::new(),
            },
        );
        Ok((room_id.to_string(), conn_id, true))
    } else {
        let Some(room) = rooms.get_mut(room_id) else {
            return Err((
                "roomNotFound".to_string(),
                "Collaboration room not found on this relay".to_string(),
            ));
        };
        if 1 + room.guests.len() >= state.config.max_clients_per_room {
            return Err((
                "roomFull".to_string(),
                "Collaboration room has reached maximum client capacity".to_string(),
            ));
        }
        let conn_id =
            generate_conn_id("rc").map_err(|err| ("internal".to_string(), err.message))?;
        room.guests.insert(conn_id.clone(), tx);
        Ok((room_id.to_string(), conn_id, false))
    }
}

fn route_encrypted_payload(
    state: &RelayState,
    room_id: &str,
    from_conn_id: &str,
    is_host: bool,
    target_conn_id: Option<&str>,
    payload: String,
) {
    let recipients: Vec<OutTx> = {
        let Ok(rooms) = state.rooms.lock() else {
            return;
        };
        let Some(room) = rooms.get(room_id) else {
            return;
        };
        if is_host {
            if let Some(target) = target_conn_id {
                room.guests.get(target).cloned().into_iter().collect()
            } else {
                room.guests.values().cloned().collect()
            }
        } else {
            // Guests ALWAYS route exclusively to the room host (star topology).
            if room.host_conn_id.is_empty() {
                Vec::new()
            } else {
                vec![room.host_tx.clone()]
            }
        }
    };

    if recipients.is_empty() {
        return;
    }

    let delivered = RelayWireMessage::Delivered {
        room_id: room_id.to_string(),
        from_conn_id: from_conn_id.to_string(),
        payload,
    };
    for tx in recipients {
        if tx.try_send(delivered.clone()).is_ok() {
            state.forwarded_frames.fetch_add(1, Ordering::Relaxed);
        } else {
            state.rejected_frames.fetch_add(1, Ordering::Relaxed);
        }
    }
}

fn cleanup_connection(state: &RelayState, room_id: &str, conn_id: &str, is_host: bool) {
    let Ok(mut rooms) = state.rooms.lock() else {
        return;
    };
    if is_host {
        if let Some(room) = rooms.remove(room_id) {
            for tx in room.guests.values() {
                let _ = tx.try_send(RelayWireMessage::RoomClosed {
                    room_id: room_id.to_string(),
                    reason: "Host disconnected from relay".to_string(),
                });
            }
        }
    } else if let Some(room) = rooms.get_mut(room_id)
        && room.guests.remove(conn_id).is_some()
    {
        let _ = room.host_tx.try_send(RelayWireMessage::PeerLeft {
            room_id: room_id.to_string(),
            conn_id: conn_id.to_string(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_tungstenite::connect_async;

    #[tokio::test]
    async fn relay_forwards_opaque_frames_enforces_room_limits_and_cleans_up() {
        let seen = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen_obs = Arc::clone(&seen);
        let cfg = RelayConfig {
            bind_addr: "127.0.0.1:0".to_string(),
            max_rooms: 1,
            max_clients_per_room: 2, // 1 host + 1 guest
            max_frame_bytes: 16 * 1024,
            idle_timeout: Duration::from_secs(30),
            frame_observer: Some(Arc::new(move |_room, _from, payload| {
                if let Ok(mut g) = seen_obs.lock() {
                    g.push(payload.to_string());
                }
            })),
            ..RelayConfig::default()
        };
        let relay = RelayServer::start(cfg).await.expect("start relay");
        let url = relay.ws_url();

        // 1. Register host in room-alpha
        let (mut host_ws, _) = connect_async(&url).await.expect("connect host");
        host_ws
            .send(Message::Text(
                serde_json::to_string(&RelayWireMessage::RegisterHost {
                    room_id: "room-alpha".to_string(),
                    auth_token: None,
                })
                .expect("ser")
                .into(),
            ))
            .await
            .expect("send reg host");
        let reg_txt = host_ws
            .next()
            .await
            .expect("frame")
            .expect("ok")
            .into_text()
            .expect("text");
        let reg: RelayWireMessage = serde_json::from_str(&reg_txt).expect("parse");
        assert!(matches!(reg, RelayWireMessage::Registered { role, .. } if role == "host"));

        // 2. Second room MUST be rejected because max_rooms = 1
        let (mut host2_ws, _) = connect_async(&url).await.expect("connect host2");
        host2_ws
            .send(Message::Text(
                serde_json::to_string(&RelayWireMessage::RegisterHost {
                    room_id: "room-beta".to_string(),
                    auth_token: None,
                })
                .expect("ser")
                .into(),
            ))
            .await
            .expect("send");
        let err_txt = host2_ws
            .next()
            .await
            .expect("frame")
            .expect("ok")
            .into_text()
            .expect("text");
        let err_msg: RelayWireMessage = serde_json::from_str(&err_txt).expect("parse");
        assert!(
            matches!(err_msg, RelayWireMessage::RelayError { code, .. } if code == "relayFull")
        );

        // 3. Guest joins room-alpha and forwards opaque ciphertext to host
        let (mut guest_ws, _) = connect_async(&url).await.expect("connect guest");
        guest_ws
            .send(Message::Text(
                serde_json::to_string(&RelayWireMessage::RegisterGuest {
                    room_id: "room-alpha".to_string(),
                    auth_token: None,
                })
                .expect("ser")
                .into(),
            ))
            .await
            .expect("send");
        let g_reg_txt = guest_ws
            .next()
            .await
            .expect("frame")
            .expect("ok")
            .into_text()
            .expect("text");
        let guest_conn_id =
            match serde_json::from_str::<RelayWireMessage>(&g_reg_txt).expect("parse") {
                RelayWireMessage::Registered { conn_id, .. } => conn_id,
                other => panic!("unexpected {other:?}"),
            };

        guest_ws
            .send(Message::Text(
                serde_json::to_string(&RelayWireMessage::Forward {
                    room_id: "room-alpha".to_string(),
                    target_conn_id: None,
                    payload: "OPAQUE_CIPHERTEXT_BLOB_1".to_string(),
                })
                .expect("ser")
                .into(),
            ))
            .await
            .expect("send");

        let delivered_txt = host_ws
            .next()
            .await
            .expect("frame")
            .expect("ok")
            .into_text()
            .expect("text");
        let delivered: RelayWireMessage = serde_json::from_str(&delivered_txt).expect("parse");
        assert_eq!(
            delivered,
            RelayWireMessage::Delivered {
                room_id: "room-alpha".to_string(),
                from_conn_id: guest_conn_id,
                payload: "OPAQUE_CIPHERTEXT_BLOB_1".to_string(),
            }
        );
        assert_eq!(seen.lock().expect("lock").len(), 1);

        relay.shutdown();
    }
}
