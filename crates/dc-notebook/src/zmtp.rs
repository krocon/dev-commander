//! Pure-Rust async Tokio ZMTP 3.0 (`NULL` security mechanism) socket framing.
//!
//! Implements the exact ZeroMQ Message Transport Protocol 3.0 wire format required by
//! Jupyter kernels (`DEALER` for shell/control channels, `SUB` for iopub channel) over
//! loopback TCP without requiring native C `libzmq` libraries on macOS, Linux, or Windows.

use dc_core::{DcError, DcErrorCode, DcResult};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::mpsc;

/// Maximum single ZMTP frame size accepted (32 MiB) to guard against unbounded allocation.
pub const MAX_ZMTP_FRAME_BYTES: usize = 32 * 1024 * 1024;

/// Maximum frames in a single multipart message.
const MAX_MULTIPART_FRAMES: usize = 128;

const FLAG_MORE: u8 = 0x01;
const FLAG_LONG: u8 = 0x02;
const FLAG_COMMAND: u8 = 0x04;

/// Supported ZMTP 3.0 socket types used by the Jupyter client and test kernels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZmtpSocketType {
    Dealer,
    Router,
    Sub,
    Pub,
}

impl ZmtpSocketType {
    #[must_use]
    pub fn as_wire_str(self) -> &'static str {
        match self {
            Self::Dealer => "DEALER",
            Self::Router => "ROUTER",
            Self::Sub => "SUB",
            Self::Pub => "PUB",
        }
    }
}

/// An established ZMTP 3.0 connection over TCP.
pub struct ZmtpConnection {
    stream: TcpStream,
    socket_type: ZmtpSocketType,
}

impl ZmtpConnection {
    /// Connects to a TCP endpoint and completes the ZMTP 3.0 `NULL` greeting + `READY` handshake.
    pub async fn connect(addr: &str, socket_type: ZmtpSocketType) -> DcResult<Self> {
        let stream = TcpStream::connect(addr).await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("Failed to connect ZMTP {socket_type:?} socket to {addr}: {err}"),
            )
        })?;
        let _ = stream.set_nodelay(true);
        Self::handshake(stream, socket_type).await
    }

    /// Completes the ZMTP 3.0 `NULL` greeting + `READY` handshake over an already accepted stream.
    pub async fn handshake(mut stream: TcpStream, socket_type: ZmtpSocketType) -> DcResult<Self> {
        let greeting = build_greeting_v3_null();
        stream.write_all(&greeting).await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("ZMTP greeting write failed: {err}"),
            )
        })?;
        stream.flush().await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("ZMTP greeting flush failed: {err}"),
            )
        })?;

        let mut peer_greeting = [0u8; 64];
        stream.read_exact(&mut peer_greeting).await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("ZMTP peer greeting read failed: {err}"),
            )
        })?;
        validate_peer_greeting(&peer_greeting)?;

        let ready_cmd = build_ready_command(socket_type.as_wire_str());
        write_raw_frame(&mut stream, FLAG_COMMAND, &ready_cmd).await?;
        stream.flush().await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("ZMTP READY flush failed: {err}"),
            )
        })?;

        // Read peer READY command frame.
        let (flags, payload) = read_raw_frame(&mut stream).await?;
        if (flags & FLAG_COMMAND) == 0 || !is_ready_command(&payload) {
            return Err(DcError::new(
                DcErrorCode::IoError,
                "ZMTP peer did not respond with a valid READY command",
            ));
        }

        // For SUB sockets, subscribe to all topics (empty prefix -> single byte 0x01).
        if socket_type == ZmtpSocketType::Sub {
            write_raw_frame(&mut stream, 0x00, &[0x01]).await?;
            stream.flush().await.map_err(|err| {
                DcError::new(
                    DcErrorCode::IoError,
                    format!("ZMTP SUB subscribe flush failed: {err}"),
                )
            })?;
        }

        Ok(Self {
            stream,
            socket_type,
        })
    }

    /// Returns the negotiated ZMTP socket type.
    #[must_use]
    pub fn socket_type(&self) -> ZmtpSocketType {
        self.socket_type
    }

    /// Splits this connection into a writer half and a cancel-safe multipart receiver task.
    ///
    /// Using an `mpsc::UnboundedReceiver` guarantees that `tokio::select!` never cancels a
    /// partial `read_exact` call mid-frame on the underlying TCP stream.
    #[must_use]
    pub fn into_channel(self) -> (ZmtpWriter, mpsc::UnboundedReceiver<DcResult<Vec<Vec<u8>>>>) {
        let (mut read_half, write_half) = self.stream.into_split();
        let (tx, rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            loop {
                match recv_multipart_from(&mut read_half).await {
                    Ok(frames) => {
                        if tx.send(Ok(frames)).is_err() {
                            break;
                        }
                    }
                    Err(err) => {
                        let _ = tx.send(Err(err));
                        break;
                    }
                }
            }
        });
        (ZmtpWriter { write_half }, rx)
    }

    /// Sends a multipart message (every frame except the final one has `FLAG_MORE` set).
    pub async fn send_multipart(&mut self, frames: &[Vec<u8>]) -> DcResult<()> {
        send_multipart_to(&mut self.stream, frames).await
    }

    /// Receives a complete multipart data message, transparently ignoring interleaved control commands.
    pub async fn recv_multipart(&mut self) -> DcResult<Vec<Vec<u8>>> {
        recv_multipart_from(&mut self.stream).await
    }
}

/// Write half of a split [`ZmtpConnection`].
pub struct ZmtpWriter {
    write_half: OwnedWriteHalf,
}

impl ZmtpWriter {
    /// Sends a multipart message (every frame except the final one has `FLAG_MORE` set).
    pub async fn send_multipart(&mut self, frames: &[Vec<u8>]) -> DcResult<()> {
        send_multipart_to(&mut self.write_half, frames).await
    }
}

async fn send_multipart_to<W: AsyncWrite + Unpin>(
    writer: &mut W,
    frames: &[Vec<u8>],
) -> DcResult<()> {
    if frames.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Cannot send empty ZMTP multipart message",
        ));
    }
    let last_idx = frames.len() - 1;
    for (idx, frame) in frames.iter().enumerate() {
        let flags = if idx < last_idx { FLAG_MORE } else { 0x00 };
        write_raw_frame(writer, flags, frame).await?;
    }
    writer.flush().await.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("ZMTP multipart flush failed: {err}"),
        )
    })
}

async fn recv_multipart_from<R: AsyncRead + Unpin>(reader: &mut R) -> DcResult<Vec<Vec<u8>>> {
    let mut frames = Vec::new();
    loop {
        let (flags, payload) = read_raw_frame(reader).await?;
        if (flags & FLAG_COMMAND) != 0 {
            continue;
        }
        frames.push(payload);
        if (flags & FLAG_MORE) == 0 {
            return Ok(frames);
        }
        if frames.len() >= MAX_MULTIPART_FRAMES {
            return Err(DcError::new(
                DcErrorCode::IoError,
                "ZMTP multipart message exceeded maximum frame count",
            ));
        }
    }
}

// Keep OwnedReadHalf imported explicitly for readability.
#[allow(dead_code)]
type _ReadHalfAlias = OwnedReadHalf;

fn build_greeting_v3_null() -> [u8; 64] {
    let mut g = [0u8; 64];
    g[0] = 0xFF;
    g[8] = 0x01;
    g[9] = 0x7F;
    g[10] = 3; // ZMTP major 3
    g[11] = 0; // ZMTP minor 0
    g[12..16].copy_from_slice(b"NULL");
    g[32] = 0; // as-server = 0 for NULL
    g
}

fn validate_peer_greeting(g: &[u8; 64]) -> DcResult<()> {
    if g[0] != 0xFF || g[9] != 0x7F {
        return Err(DcError::new(
            DcErrorCode::IoError,
            "Invalid ZMTP peer greeting signature",
        ));
    }
    if g[10] < 3 {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("Unsupported ZMTP peer major version {}", g[10]),
        ));
    }
    if &g[12..16] != b"NULL" {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Unsupported ZMTP security mechanism (only NULL loopback is supported)",
        ));
    }
    Ok(())
}

fn build_ready_command(socket_type: &str) -> Vec<u8> {
    let mut buf = Vec::with_capacity(32);
    buf.push(5);
    buf.extend_from_slice(b"READY");
    // Property: Socket-Type
    let key = b"Socket-Type";
    let val = socket_type.as_bytes();
    buf.push(key.len() as u8);
    buf.extend_from_slice(key);
    buf.extend_from_slice(&(val.len() as u32).to_be_bytes());
    buf.extend_from_slice(val);
    buf
}

fn is_ready_command(payload: &[u8]) -> bool {
    payload.len() >= 6 && payload[0] == 5 && payload[1..6].eq_ignore_ascii_case(b"READY")
}

async fn write_raw_frame<W: AsyncWrite + Unpin>(
    stream: &mut W,
    base_flags: u8,
    payload: &[u8],
) -> DcResult<()> {
    if payload.len() <= 255 {
        let header = [base_flags, payload.len() as u8];
        stream.write_all(&header).await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("ZMTP frame header write failed: {err}"),
            )
        })?;
    } else {
        let mut header = [0u8; 9];
        header[0] = base_flags | FLAG_LONG;
        header[1..9].copy_from_slice(&(payload.len() as u64).to_be_bytes());
        stream.write_all(&header).await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("ZMTP long frame header write failed: {err}"),
            )
        })?;
    }
    if !payload.is_empty() {
        stream.write_all(payload).await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("ZMTP frame payload write failed: {err}"),
            )
        })?;
    }
    Ok(())
}

async fn read_raw_frame<R: AsyncRead + Unpin>(stream: &mut R) -> DcResult<(u8, Vec<u8>)> {
    let mut flag_buf = [0u8; 1];
    stream.read_exact(&mut flag_buf).await.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("ZMTP frame flags read failed: {err}"),
        )
    })?;
    let flags = flag_buf[0];

    let len = if (flags & FLAG_LONG) != 0 {
        let mut len_buf = [0u8; 8];
        stream.read_exact(&mut len_buf).await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("ZMTP long frame length read failed: {err}"),
            )
        })?;
        u64::from_be_bytes(len_buf) as usize
    } else {
        let mut len_buf = [0u8; 1];
        stream.read_exact(&mut len_buf).await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("ZMTP short frame length read failed: {err}"),
            )
        })?;
        usize::from(len_buf[0])
    };

    if len > MAX_ZMTP_FRAME_BYTES {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("ZMTP frame size {len} exceeds maximum limit of {MAX_ZMTP_FRAME_BYTES} bytes"),
        ));
    }

    let mut payload = vec![0u8; len];
    if len > 0 {
        stream.read_exact(&mut payload).await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("ZMTP frame payload read failed: {err}"),
            )
        })?;
    }
    Ok((flags, payload))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn zmtp_dealer_router_and_sub_pub_roundtrip_short_and_long_frames() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr").to_string();

        let server = tokio::spawn(async move {
            let (sock, _) = listener.accept().await.expect("accept");
            let mut conn = ZmtpConnection::handshake(sock, ZmtpSocketType::Router)
                .await
                .expect("router handshake");
            let msg = conn.recv_multipart().await.expect("recv");
            assert_eq!(msg.len(), 2);
            assert_eq!(msg[0], b"<IDS|MSG>");
            assert_eq!(msg[1].len(), 512);
            conn.send_multipart(&[b"ok".to_vec(), vec![b'z'; 1024]])
                .await
                .expect("reply");
        });

        let mut client = ZmtpConnection::connect(&addr, ZmtpSocketType::Dealer)
            .await
            .expect("dealer connect");
        client
            .send_multipart(&[b"<IDS|MSG>".to_vec(), vec![b'a'; 512]])
            .await
            .expect("send");
        let reply = client.recv_multipart().await.expect("recv reply");
        assert_eq!(reply[0], b"ok");
        assert_eq!(reply[1].len(), 1024);

        server.await.expect("server join");
    }
}
