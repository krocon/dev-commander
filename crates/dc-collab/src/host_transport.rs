//! Transport layer for [`crate::host_engine::CollabEncryptedHost`]: direct WebSocket (+ optional
//! TLS / ephemeral Ed25519 LAN TLS) and self-hosted `dc-collab-relay` (`ws://` / `wss://`) client.

use crate::crypto::{CollabInviteLink, CollabInviteMode, EncryptedFrameEnvelope, RoomKey};
use crate::host_dispatch::{dispatch_incoming_envelope, handle_peer_disconnect};
use crate::host_engine::{
    CollabHostStartConfig, HostSharedState, MAX_COLLAB_FRAME_BYTES, OutboundWireTx,
};
use crate::protocol::{CollabConnectionMode, CollabSessionEvent, CollabWireV2};
use crate::tls::{
    CollabTlsClientConfig, build_tls_acceptor_from_identity, build_tls_acceptor_from_pem_files,
    build_tls_connector, generate_ephemeral_ed25519_cert,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_rustls::TlsAcceptor;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

/// Wire envelope matching `dc-collab-relay::RelayWireMessage` (zero crate cycle).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "relayType",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum RelayEnvelopeMsg {
    RegisterHost {
        room_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        auth_token: Option<String>,
    },
    RegisterGuest {
        room_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        auth_token: Option<String>,
    },
    Registered {
        room_id: String,
        conn_id: String,
        role: String,
    },
    Forward {
        room_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_conn_id: Option<String>,
        payload: String,
    },
    Delivered {
        room_id: String,
        from_conn_id: String,
        payload: String,
    },
    PeerLeft {
        room_id: String,
        conn_id: String,
    },
    RoomClosed {
        room_id: String,
        reason: String,
    },
    RelayError {
        code: String,
        message: String,
    },
}

pub(crate) struct StartedHostTransport {
    pub(crate) endpoint_url: String,
    pub(crate) invite_link: String,
    pub(crate) tls_fingerprint: Option<String>,
    pub(crate) driver_task: JoinHandle<()>,
}

pub(crate) fn ws_client_config() -> WebSocketConfig {
    let mut cfg = WebSocketConfig::default();
    cfg.max_message_size = Some(MAX_COLLAB_FRAME_BYTES);
    cfg.max_frame_size = Some(MAX_COLLAB_FRAME_BYTES);
    cfg
}

pub(crate) async fn connect_ws_endpoint(
    url: &str,
    tls_cfg: &CollabTlsClientConfig,
) -> DcResult<tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>> {
    let req = url.into_client_request().map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid WebSocket URL '{url}': {err}"),
        )
    })?;
    let ws_cfg = ws_client_config();
    let connector = if url.starts_with("wss://") {
        Some(build_tls_connector(tls_cfg)?)
    } else {
        None
    };
    let (stream, _) =
        tokio_tungstenite::connect_async_tls_with_config(req, Some(ws_cfg), false, connector)
            .await
            .map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("Failed to connect WebSocket '{url}': {err}"),
                )
            })?;
    Ok(stream)
}

pub(crate) async fn start_direct_transport(
    config: &CollabHostStartConfig,
    room_id: &str,
    invite_token: String,
    room_key: RoomKey,
    shared: Arc<Mutex<HostSharedState>>,
) -> DcResult<StartedHostTransport> {
    let bind_ip = match config.mode {
        CollabConnectionMode::Localhost => "127.0.0.1".to_string(),
        CollabConnectionMode::Lan => config
            .bind_interface
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidInput,
                    "LAN mode requires an explicitly selected network interface IP",
                )
            })?
            .to_string(),
        CollabConnectionMode::Relay => {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "start_direct_transport called in Relay mode",
            ));
        }
    };

    let (tls_acceptor, tls_fp) = match (&config.tls_cert_path, &config.tls_key_path) {
        (Some(cert), Some(key)) => {
            let c = cert.clone();
            let k = key.clone();
            let (acc, fp) =
                tokio::task::spawn_blocking(move || build_tls_acceptor_from_pem_files(&c, &k))
                    .await
                    .map_err(|err| {
                        DcError::new(DcErrorCode::Internal, format!("TLS init failed: {err}"))
                    })??;
            (Some(acc), Some(fp))
        }
        (None, None)
            if config.mode == CollabConnectionMode::Lan && config.enable_ephemeral_lan_tls =>
        {
            let san = vec![bind_ip.clone(), "localhost".to_string()];
            let identity = generate_ephemeral_ed25519_cert(&san)?;
            let acc = build_tls_acceptor_from_identity(&identity)?;
            (Some(acc), Some(identity.sha256_fingerprint_hex))
        }
        (None, None) => (None, None),
        _ => {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Both TLS certificate and private key paths must be provided together",
            ));
        }
    };

    let bind_addr = if bind_ip.contains(':') && !bind_ip.starts_with('[') {
        format!("[{bind_ip}]:0")
    } else {
        format!("{bind_ip}:0")
    };
    let listener = TcpListener::bind(&bind_addr).await.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed to bind Live Share listener on '{bind_addr}': {err}"),
        )
    })?;
    let local_addr: SocketAddr = listener.local_addr().map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("Failed to query Live Share listener address: {err}"),
        )
    })?;
    let scheme = if tls_acceptor.is_some() { "wss" } else { "ws" };
    let endpoint_url = format!("{scheme}://{local_addr}");
    let invite_link = CollabInviteLink {
        mode: CollabInviteMode::Direct,
        endpoint_url: endpoint_url.clone(),
        room_id: room_id.to_string(),
        invite_token,
        room_key,
        tls_cert_fingerprint: tls_fp.clone(),
    }
    .to_uri()?;

    let shared_accept = Arc::clone(&shared);
    let driver_task = tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else {
                break;
            };
            let st = Arc::clone(&shared_accept);
            let acc = tls_acceptor.clone();
            tokio::spawn(async move {
                handle_direct_peer_tcp(tcp, acc, st).await;
            });
        }
    });

    Ok(StartedHostTransport {
        endpoint_url,
        invite_link,
        tls_fingerprint: tls_fp,
        driver_task,
    })
}

pub(crate) async fn start_relay_transport(
    config: &CollabHostStartConfig,
    room_id: &str,
    invite_token: String,
    room_key: RoomKey,
    shared: Arc<Mutex<HostSharedState>>,
) -> DcResult<StartedHostTransport> {
    let relay_url = config
        .relay_url
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                "No Relay URL configured. Dev Commander does not operate a public default relay; self-host `dc-collab-relay` and configure your relay URL in Settings > Tools.",
            )
        })?
        .to_string();

    if !(relay_url.starts_with("ws://") || relay_url.starts_with("wss://")) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Relay URL must start with ws:// or wss://: '{relay_url}'"),
        ));
    }

    let ws_stream = connect_ws_endpoint(&relay_url, &config.relay_tls_config).await?;
    let (mut ws_write, mut ws_read) = ws_stream.split();

    let reg = RelayEnvelopeMsg::RegisterHost {
        room_id: room_id.to_string(),
        auth_token: config.relay_auth_token.clone(),
    };
    let reg_json = serde_json::to_string(&reg).map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("Relay serialize error: {err}"),
        )
    })?;
    ws_write
        .send(Message::Text(reg_json.into()))
        .await
        .map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to register host on relay: {err}"),
            )
        })?;

    loop {
        match tokio::time::timeout(Duration::from_secs(10), ws_read.next()).await {
            Ok(Some(Ok(Message::Text(t)))) => {
                let parsed: RelayEnvelopeMsg = serde_json::from_str(&t).map_err(|err| {
                    DcError::new(
                        DcErrorCode::InvalidInput,
                        format!("Invalid relay response: {err}"),
                    )
                })?;
                match parsed {
                    RelayEnvelopeMsg::Registered { .. } => break,
                    RelayEnvelopeMsg::RelayError { message, .. } => {
                        return Err(DcError::new(
                            DcErrorCode::PermissionDenied,
                            format!("Relay rejected host registration: {message}"),
                        ));
                    }
                    _ => {}
                }
            }
            Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => continue,
            _ => {
                return Err(DcError::new(
                    DcErrorCode::IoError,
                    "Relay closed connection before confirming host registration",
                ));
            }
        }
    }

    let tls_fp = config.relay_tls_config.pinned_cert_sha256.clone();
    let invite_link = CollabInviteLink {
        mode: CollabInviteMode::Relay,
        endpoint_url: relay_url.clone(),
        room_id: room_id.to_string(),
        invite_token,
        room_key,
        tls_cert_fingerprint: tls_fp.clone(),
    }
    .to_uri()?;

    let shared_relay = Arc::clone(&shared);
    let room_for_task = room_id.to_string();
    let driver_task = tokio::spawn(async move {
        run_relay_host_loop(ws_write, ws_read, room_for_task, shared_relay).await;
    });

    Ok(StartedHostTransport {
        endpoint_url: relay_url,
        invite_link,
        tls_fingerprint: tls_fp,
        driver_task,
    })
}

async fn handle_direct_peer_tcp(
    tcp: TcpStream,
    tls_acceptor: Option<TlsAcceptor>,
    shared: Arc<Mutex<HostSharedState>>,
) {
    let _ = tcp.set_nodelay(true);
    if let Some(acceptor) = tls_acceptor {
        let Ok(Ok(tls)) = tokio::time::timeout(Duration::from_secs(15), acceptor.accept(tcp)).await
        else {
            return;
        };
        handle_direct_peer_ws(tls, shared).await;
    } else {
        handle_direct_peer_ws(tcp, shared).await;
    }
}

async fn handle_direct_peer_ws<S>(stream: S, shared: Arc<Mutex<HostSharedState>>)
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let Ok(Ok(ws_stream)) = tokio::time::timeout(
        Duration::from_secs(15),
        tokio_tungstenite::accept_async_with_config(stream, Some(ws_client_config())),
    )
    .await
    else {
        return;
    };

    let (mut ws_write, mut ws_read) = ws_stream.split();
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<CollabWireV2>();

    let conn_id = {
        let Ok(mut guard) = shared.lock() else { return };
        let id = format!("direct-{}", guard.next_conn_seq);
        guard.next_conn_seq += 1;
        id
    };

    let shared_writer = Arc::clone(&shared);
    let conn_for_writer = conn_id.clone();
    let writer_task = tokio::spawn(async move {
        while let Some(msg) = out_rx.recv().await {
            let envelope_json = {
                let Ok(mut guard) = shared_writer.lock() else {
                    break;
                };
                let target = guard.slots.get(&conn_for_writer).map(|s| {
                    s.participant_id
                        .clone()
                        .unwrap_or_else(|| s.ephemeral_sender_id.clone())
                });
                match guard.cipher.seal_json("host", target.as_deref(), &msg) {
                    Ok(env) => serde_json::to_string(&env).ok(),
                    Err(_) => None,
                }
            };
            if let Some(json) = envelope_json
                && ws_write.send(Message::Text(json.into())).await.is_err()
            {
                break;
            }
        }
    });

    while let Some(frame) = ws_read.next().await {
        let text = match frame {
            Ok(Message::Text(t)) => t,
            Ok(Message::Close(_)) | Err(_) => break,
            Ok(Message::Ping(_) | Message::Pong(_)) => continue,
            _ => continue,
        };
        if text.len() > MAX_COLLAB_FRAME_BYTES {
            break;
        }
        let Ok(envelope) = serde_json::from_str::<EncryptedFrameEnvelope>(&text) else {
            continue;
        };
        dispatch_incoming_envelope(&shared, &conn_id, &out_tx, envelope).await;
    }

    handle_peer_disconnect(&shared, &conn_id);
    writer_task.abort();
}

async fn run_relay_host_loop(
    mut ws_write: futures_util::stream::SplitSink<
        tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>,
        Message,
    >,
    mut ws_read: futures_util::stream::SplitStream<
        tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>,
    >,
    room_id: String,
    shared: Arc<Mutex<HostSharedState>>,
) {
    let (relay_out_tx, mut relay_out_rx) = mpsc::unbounded_channel::<(String, CollabWireV2)>();
    let mut guest_proxies: HashMap<String, OutboundWireTx> = HashMap::new();

    loop {
        tokio::select! {
            maybe_out = relay_out_rx.recv() => {
                let Some((target_conn_id, wire_msg)) = maybe_out else { break; };
                let fwd_json = {
                    let Ok(mut guard) = shared.lock() else { break; };
                    let target_sender = guard.slots.get(&target_conn_id).map(|s| {
                        s.participant_id
                            .clone()
                            .unwrap_or_else(|| s.ephemeral_sender_id.clone())
                    });
                    match guard.cipher.seal_json("host", target_sender.as_deref(), &wire_msg) {
                        Ok(env) => match serde_json::to_string(&env) {
                            Ok(payload) => serde_json::to_string(&RelayEnvelopeMsg::Forward {
                                room_id: room_id.clone(),
                                target_conn_id: Some(target_conn_id),
                                payload,
                            }).ok(),
                            Err(_) => None,
                        },
                        Err(_) => None,
                    }
                };
                if let Some(json) = fwd_json
                    && ws_write.send(Message::Text(json.into())).await.is_err()
                {
                    break;
                }
            }
            maybe_in = ws_read.next() => {
                let Some(Ok(frame)) = maybe_in else { break; };
                let text = match frame {
                    Message::Text(t) => t,
                    Message::Close(_) => break,
                    Message::Ping(_) | Message::Pong(_) => continue,
                    _ => continue,
                };
                let Ok(relay_msg) = serde_json::from_str::<RelayEnvelopeMsg>(&text) else {
                    continue;
                };
                match relay_msg {
                    RelayEnvelopeMsg::Delivered { from_conn_id, payload, .. } => {
                        let Ok(envelope) = serde_json::from_str::<EncryptedFrameEnvelope>(&payload) else {
                            continue;
                        };
                        let peer_tx = guest_proxies.entry(from_conn_id.clone()).or_insert_with(|| {
                            let (tx, mut rx) = mpsc::unbounded_channel::<CollabWireV2>();
                            let relay_tx = relay_out_tx.clone();
                            let cid = from_conn_id.clone();
                            tokio::spawn(async move {
                                while let Some(msg) = rx.recv().await {
                                    if relay_tx.send((cid.clone(), msg)).is_err() {
                                        break;
                                    }
                                }
                            });
                            tx
                        }).clone();
                        dispatch_incoming_envelope(&shared, &from_conn_id, &peer_tx, envelope).await;
                    }
                    RelayEnvelopeMsg::PeerLeft { conn_id, .. } => {
                        guest_proxies.remove(&conn_id);
                        handle_peer_disconnect(&shared, &conn_id);
                    }
                    RelayEnvelopeMsg::RoomClosed { reason, .. } => {
                        if let Ok(guard) = shared.lock() {
                            let _ = guard.events_tx.send(CollabSessionEvent::Ended { reason });
                        }
                        break;
                    }
                    _ => {}
                }
            }
        }
    }
}
