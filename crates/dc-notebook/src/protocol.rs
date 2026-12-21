//! Jupyter Kernel Wire Protocol v5.3 message framing, HMAC-SHA256 signing, and output decoding.

use crate::models::{NotebookExecutionState, NotebookOutput, NotebookOutputKind};
use crate::nbformat::{normalize_mime_bundle, parse_multiline_string};
use dc_core::{DcError, DcErrorCode, DcResult};
use ring::hmac;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Standard Jupyter multipart delimiter frame.
pub const JUPYTER_DELIMITER: &[u8] = b"<IDS|MSG>";

/// Protocol version declared in outgoing message headers.
pub const JUPYTER_PROTOCOL_VERSION: &str = "5.3";

static MSG_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Standard Jupyter kernel connection file structure (`-f {connection_file}`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JupyterConnectionFile {
    pub ip: String,
    pub transport: String,
    pub shell_port: u16,
    pub iopub_port: u16,
    pub stdin_port: u16,
    pub control_port: u16,
    pub hb_port: u16,
    pub key: String,
    pub signature_scheme: String,
}

/// Decoded Jupyter wire protocol v5.3 message.
#[derive(Debug, Clone)]
pub struct JupyterMessage {
    pub identities: Vec<Vec<u8>>,
    pub header: Value,
    pub parent_header: Value,
    pub metadata: Value,
    pub content: Value,
    pub buffers: Vec<Vec<u8>>,
}

impl JupyterMessage {
    /// Constructs a new outgoing request message.
    #[must_use]
    pub fn new_request(session_id: &str, msg_type: &str, content: Value) -> (String, Self) {
        let seq = MSG_COUNTER.fetch_add(1, Ordering::Relaxed);
        let msg_id = format!("dc-{session_id}-{seq}");
        let header = json!({
            "msg_id": msg_id,
            "session": session_id,
            "username": "dev-commander",
            "date": iso8601_now(),
            "msg_type": msg_type,
            "version": JUPYTER_PROTOCOL_VERSION,
        });
        let msg = Self {
            identities: Vec::new(),
            header,
            parent_header: json!({}),
            metadata: json!({}),
            content,
            buffers: Vec::new(),
        };
        (msg_id, msg)
    }

    #[must_use]
    pub fn msg_type(&self) -> &str {
        self.header
            .get("msg_type")
            .and_then(Value::as_str)
            .unwrap_or("")
    }

    #[must_use]
    pub fn msg_id(&self) -> &str {
        self.header
            .get("msg_id")
            .and_then(Value::as_str)
            .unwrap_or("")
    }

    #[must_use]
    pub fn parent_msg_id(&self) -> Option<&str> {
        self.parent_header.get("msg_id").and_then(Value::as_str)
    }

    /// Encodes this message into ZMTP multipart frames signed with HMAC-SHA256 (`key`).
    pub fn encode_frames(&self, hmac_key: &str) -> DcResult<Vec<Vec<u8>>> {
        let header_bytes = serde_json::to_vec(&self.header).map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Failed to encode Jupyter header: {err}"),
            )
        })?;
        let parent_bytes = serde_json::to_vec(&self.parent_header).map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Failed to encode Jupyter parent_header: {err}"),
            )
        })?;
        let meta_bytes = serde_json::to_vec(&self.metadata).map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Failed to encode Jupyter metadata: {err}"),
            )
        })?;
        let content_bytes = serde_json::to_vec(&self.content).map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Failed to encode Jupyter content: {err}"),
            )
        })?;

        let signature = compute_hmac_sha256_hex(
            hmac_key,
            &header_bytes,
            &parent_bytes,
            &meta_bytes,
            &content_bytes,
        );

        let mut frames = Vec::with_capacity(self.identities.len() + 6 + self.buffers.len());
        frames.extend(self.identities.iter().cloned());
        frames.push(JUPYTER_DELIMITER.to_vec());
        frames.push(signature.into_bytes());
        frames.push(header_bytes);
        frames.push(parent_bytes);
        frames.push(meta_bytes);
        frames.push(content_bytes);
        frames.extend(self.buffers.iter().cloned());
        Ok(frames)
    }

    /// Decodes ZMTP multipart frames and verifies the HMAC-SHA256 signature when `hmac_key` is non-empty.
    pub fn decode_frames(frames: &[Vec<u8>], hmac_key: &str) -> DcResult<Self> {
        let Some(delim_idx) = frames
            .iter()
            .position(|frame| frame.as_slice() == JUPYTER_DELIMITER)
        else {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Jupyter multipart frame missing <IDS|MSG> delimiter",
            ));
        };

        if frames.len() < delim_idx + 6 {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "Jupyter multipart message too short: got {} frames after delimiter",
                    frames.len().saturating_sub(delim_idx + 1)
                ),
            ));
        }

        let identities = frames[..delim_idx].to_vec();
        let sig_bytes = &frames[delim_idx + 1];
        let header_bytes = &frames[delim_idx + 2];
        let parent_bytes = &frames[delim_idx + 3];
        let meta_bytes = &frames[delim_idx + 4];
        let content_bytes = &frames[delim_idx + 5];
        let buffers = frames[delim_idx + 6..].to_vec();

        if !hmac_key.is_empty() {
            let expected = compute_hmac_sha256_hex(
                hmac_key,
                header_bytes,
                parent_bytes,
                meta_bytes,
                content_bytes,
            );
            let provided = std::str::from_utf8(sig_bytes).unwrap_or("");
            if !constant_time_eq_ascii(expected.as_bytes(), provided.as_bytes()) {
                return Err(DcError::new(
                    DcErrorCode::PermissionDenied,
                    "Jupyter message HMAC-SHA256 signature verification failed",
                ));
            }
        }

        let header: Value = serde_json::from_slice(header_bytes).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Invalid Jupyter header JSON: {err}"),
            )
        })?;
        let parent_header: Value = serde_json::from_slice(parent_bytes).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Invalid Jupyter parent_header JSON: {err}"),
            )
        })?;
        let metadata: Value = serde_json::from_slice(meta_bytes).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Invalid Jupyter metadata JSON: {err}"),
            )
        })?;
        let content: Value = serde_json::from_slice(content_bytes).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Invalid Jupyter content JSON: {err}"),
            )
        })?;

        Ok(Self {
            identities,
            header,
            parent_header,
            metadata,
            content,
            buffers,
        })
    }
}

/// Computes the Jupyter HMAC-SHA256 lowercase hex digest over the 4 canonical JSON frames.
#[must_use]
pub fn compute_hmac_sha256_hex(
    hmac_key: &str,
    header: &[u8],
    parent_header: &[u8],
    metadata: &[u8],
    content: &[u8],
) -> String {
    if hmac_key.is_empty() {
        return String::new();
    }
    let key = hmac::Key::new(hmac::HMAC_SHA256, hmac_key.as_bytes());
    let mut ctx = hmac::Context::with_key(&key);
    ctx.update(header);
    ctx.update(parent_header);
    ctx.update(metadata);
    ctx.update(content);
    let tag = ctx.sign();
    let mut hex = String::with_capacity(64);
    for b in tag.as_ref() {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

fn constant_time_eq_ascii(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Decodes a Jupyter `iopub` message into an actionable [`IopubEvent`].
#[derive(Debug, Clone)]
pub enum IopubEvent {
    Status(NotebookExecutionState),
    Output(NotebookOutput),
    ClearOutput { wait: bool },
    Ignored,
}

/// Maps a Jupyter `iopub` message into a strongly typed [`IopubEvent`].
#[must_use]
pub fn decode_iopub_message(msg: &JupyterMessage) -> IopubEvent {
    match msg.msg_type() {
        "status" => {
            let state = match msg
                .content
                .get("execution_state")
                .and_then(Value::as_str)
                .unwrap_or("")
            {
                "busy" => NotebookExecutionState::Busy,
                "idle" => NotebookExecutionState::Idle,
                "starting" => NotebookExecutionState::Starting,
                _ => NotebookExecutionState::Idle,
            };
            IopubEvent::Status(state)
        }
        "stream" => {
            let name = msg
                .content
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("stdout")
                .to_owned();
            let text = msg
                .content
                .get("text")
                .cloned()
                .map(parse_multiline_string)
                .unwrap_or_default();
            IopubEvent::Output(NotebookOutput {
                kind: NotebookOutputKind::Stream,
                name: Some(name),
                text: Some(text),
                data: BTreeMap::new(),
                metadata: BTreeMap::new(),
                execution_count: None,
                ename: None,
                evalue: None,
                traceback: Vec::new(),
            })
        }
        "execute_result" | "display_data" | "update_display_data" => {
            let kind = if msg.msg_type() == "execute_result" {
                NotebookOutputKind::ExecuteResult
            } else {
                NotebookOutputKind::DisplayData
            };
            let data = msg
                .content
                .get("data")
                .and_then(Value::as_object)
                .map(normalize_mime_bundle)
                .unwrap_or_default();
            let metadata = msg
                .content
                .get("metadata")
                .and_then(Value::as_object)
                .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                .unwrap_or_default();
            let execution_count = msg
                .content
                .get("execution_count")
                .and_then(Value::as_u64)
                .map(|n| n as u32);
            IopubEvent::Output(NotebookOutput {
                kind,
                name: None,
                text: None,
                data,
                metadata,
                execution_count,
                ename: None,
                evalue: None,
                traceback: Vec::new(),
            })
        }
        "error" => {
            let ename = msg
                .content
                .get("ename")
                .and_then(Value::as_str)
                .unwrap_or("Error")
                .to_owned();
            let evalue = msg
                .content
                .get("evalue")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let traceback = msg
                .content
                .get("traceback")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            IopubEvent::Output(NotebookOutput {
                kind: NotebookOutputKind::Error,
                name: None,
                text: None,
                data: BTreeMap::new(),
                metadata: BTreeMap::new(),
                execution_count: None,
                ename: Some(ename),
                evalue: Some(evalue),
                traceback,
            })
        }
        "clear_output" => {
            let wait = msg
                .content
                .get("wait")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            IopubEvent::ClearOutput { wait }
        }
        _ => IopubEvent::Ignored,
    }
}

/// Generates a 32-byte CSPRNG hex string for Jupyter HMAC-SHA256 signing keys.
pub fn generate_hmac_key_hex() -> DcResult<String> {
    let mut raw = [0u8; 32];
    getrandom::fill(&mut raw).map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("CSPRNG failure generating Jupyter HMAC key: {err}"),
        )
    })?;
    let mut out = String::with_capacity(64);
    for b in raw {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    Ok(out)
}

fn iso8601_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    format!("{secs}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jupyter_message_hmac_sign_verify_and_tamper_rejection() {
        let key = "test-secret-key-0123456789abcdef";
        let (msg_id, msg) = JupyterMessage::new_request(
            "sess-1",
            "execute_request",
            json!({
                "code": "print(42)",
                "silent": false,
                "store_history": true,
                "user_expressions": {},
                "allow_stdin": false,
                "stop_on_error": true,
            }),
        );
        let mut frames = msg.encode_frames(key).expect("encode");
        let decoded = JupyterMessage::decode_frames(&frames, key).expect("decode");
        assert_eq!(decoded.msg_id(), msg_id);
        assert_eq!(decoded.msg_type(), "execute_request");
        assert_eq!(decoded.content["code"], "print(42)");

        // Tampering with content frame must fail HMAC verification.
        let last = frames.len() - 1;
        frames[last] = br#"{"code":"malicious()"}"#.to_vec();
        let err = JupyterMessage::decode_frames(&frames, key).expect_err("tamper must fail");
        assert_eq!(err.code, DcErrorCode::PermissionDenied);
    }
}
