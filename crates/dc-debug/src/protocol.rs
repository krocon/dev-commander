//! DAP 1.60+ `Content-Length` framing codec (sync and async Tokio) and typed protocol envelopes.

use crate::models::ExceptionBreakpointFilter;
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{BufRead, Write};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Upper bound on a single framed DAP payload (64 MiB).
pub const MAX_DAP_MESSAGE_BYTES: usize = 64 * 1024 * 1024;

/// Maximum number of header lines accepted before the empty header-terminator line.
pub const MAX_DAP_HEADERS: usize = 64;

/// Typed Debug Adapter Protocol (DAP 1.60+) wire message envelope.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum DapMessage {
    Request(DapRequest),
    Response(DapResponse),
    Event(DapEventMessage),
}

impl DapMessage {
    /// Creates a typed DAP request envelope.
    pub fn request(seq: u64, command: impl Into<String>, arguments: Option<Value>) -> Self {
        Self::Request(DapRequest {
            seq,
            command: command.into(),
            arguments,
        })
    }

    /// Creates a successful DAP response envelope.
    pub fn response_ok(
        seq: u64,
        request_seq: u64,
        command: impl Into<String>,
        body: Option<Value>,
    ) -> Self {
        Self::Response(DapResponse {
            seq,
            request_seq,
            success: true,
            command: command.into(),
            message: None,
            body,
        })
    }

    /// Creates a failed DAP response envelope.
    pub fn response_err(
        seq: u64,
        request_seq: u64,
        command: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self::Response(DapResponse {
            seq,
            request_seq,
            success: false,
            command: command.into(),
            message: Some(message.into()),
            body: None,
        })
    }

    /// Creates a DAP event envelope.
    pub fn event(seq: u64, event: impl Into<String>, body: Option<Value>) -> Self {
        Self::Event(DapEventMessage {
            seq,
            event: event.into(),
            body,
        })
    }

    /// Returns the protocol sequence number of any DAP message.
    pub fn seq(&self) -> u64 {
        match self {
            Self::Request(r) => r.seq,
            Self::Response(r) => r.seq,
            Self::Event(e) => e.seq,
        }
    }
}

/// A DAP client-to-adapter (or reverse adapter-to-client) request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DapRequest {
    pub seq: u64,
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Value>,
}

/// A DAP response correlating to a prior [`DapRequest`] via `request_seq`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DapResponse {
    pub seq: u64,
    #[serde(rename = "request_seq")]
    pub request_seq: u64,
    pub success: bool,
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Value>,
}

/// A DAP asynchronous event notification emitted by the debug adapter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DapEventMessage {
    pub seq: u64,
    pub event: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Value>,
}

/// DAP `initialize` request arguments sent by Dev Commander.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DapInitializeArgs {
    #[serde(rename = "clientID")]
    pub client_id: String,
    pub client_name: String,
    #[serde(rename = "adapterID")]
    pub adapter_id: String,
    pub locale: String,
    pub lines_start_at1: bool,
    pub columns_start_at1: bool,
    pub path_format: String,
    pub supports_variable_type: bool,
    pub supports_variable_paging: bool,
    pub supports_run_in_terminal_request: bool,
    pub supports_memory_references: bool,
    pub supports_invalidated_event: bool,
    pub supports_start_debugging_request: bool,
}

impl DapInitializeArgs {
    /// Creates standard Dev Commander client initialize arguments for an adapter ID.
    pub fn for_adapter(adapter_id: impl Into<String>) -> Self {
        Self {
            client_id: "dev-commander".to_owned(),
            client_name: "Dev Commander".to_owned(),
            adapter_id: adapter_id.into(),
            locale: "en-US".to_owned(),
            lines_start_at1: true,
            columns_start_at1: true,
            path_format: "path".to_owned(),
            supports_variable_type: true,
            supports_variable_paging: true,
            supports_run_in_terminal_request: true,
            supports_memory_references: true,
            supports_invalidated_event: true,
            supports_start_debugging_request: true,
        }
    }
}

/// Capabilities returned by a debug adapter in its `initialize` response body.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DapCapabilities {
    #[serde(default)]
    pub supports_configuration_done_request: bool,
    #[serde(default)]
    pub supports_function_breakpoints: bool,
    #[serde(default)]
    pub supports_conditional_breakpoints: bool,
    #[serde(default)]
    pub supports_hit_conditional_breakpoints: bool,
    #[serde(default)]
    pub supports_evaluate_for_hovers: bool,
    #[serde(default)]
    pub supports_set_variable: bool,
    #[serde(default)]
    pub supports_log_points: bool,
    #[serde(default)]
    pub supports_terminate_request: bool,
    #[serde(default)]
    pub supports_restart_request: bool,
    #[serde(default)]
    pub supports_exception_options: bool,
    #[serde(default)]
    pub supports_exception_filter_options: bool,
    #[serde(default)]
    pub supports_step_back: bool,
    #[serde(default)]
    pub supports_stepping_granularity: bool,
    #[serde(default)]
    pub supports_instruction_breakpoints: bool,
    #[serde(default)]
    pub supports_value_formatting_options: bool,
    #[serde(default)]
    pub supports_disassemble_request: bool,
    #[serde(default)]
    pub supports_read_memory_request: bool,
    #[serde(default)]
    pub supports_write_memory_request: bool,
    #[serde(default)]
    pub supports_data_breakpoints: bool,
    #[serde(default)]
    pub supports_step_in_targets_request: bool,
    #[serde(default)]
    pub supports_goto_targets_request: bool,
    #[serde(default)]
    pub supports_loaded_sources_request: bool,
    #[serde(default)]
    pub exception_breakpoint_filters: Vec<ExceptionBreakpointFilter>,
}

/// Encodes a pre-serialized JSON payload with the DAP `Content-Length` framing header.
pub fn encode_dap_bytes(body: &[u8]) -> Vec<u8> {
    let header = format!("Content-Length: {}\r\n\r\n", body.len());
    let mut framed = Vec::with_capacity(header.len() + body.len());
    framed.extend_from_slice(header.as_bytes());
    framed.extend_from_slice(body);
    framed
}

/// Serializes a typed [`DapMessage`] and wraps it with `Content-Length` framing headers.
pub fn encode_dap_message(message: &DapMessage) -> DcResult<Vec<u8>> {
    let body = serde_json::to_vec(message).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("failed to serialize DAP message: {err}"),
        )
    })?;
    Ok(encode_dap_bytes(&body))
}

/// Serializes an arbitrary JSON payload and wraps it with `Content-Length` framing headers.
pub fn encode_dap_value(payload: &Value) -> DcResult<Vec<u8>> {
    let body = serde_json::to_vec(payload).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("failed to serialize DAP JSON value: {err}"),
        )
    })?;
    Ok(encode_dap_bytes(&body))
}

fn parse_content_length_header(line: &str) -> DcResult<Option<usize>> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let Some((name, value)) = trimmed.split_once(':') else {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("malformed DAP header line: {trimmed}"),
        ));
    };
    if name.trim().eq_ignore_ascii_case("content-length") {
        let len = value.trim().parse::<usize>().map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("invalid Content-Length value '{}': {err}", value.trim()),
            )
        })?;
        if len > MAX_DAP_MESSAGE_BYTES {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("DAP frame size {len} exceeds limit of {MAX_DAP_MESSAGE_BYTES} bytes"),
            ));
        }
        return Ok(Some(len));
    }
    Ok(None)
}

fn deserialize_dap_body(body: &[u8]) -> DcResult<DapMessage> {
    serde_json::from_slice(body).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("invalid DAP message JSON payload: {err}"),
        )
    })
}

/// Reads a single `Content-Length` framed [`DapMessage`] asynchronously from a Tokio `AsyncBufRead`.
///
/// Returns `Ok(None)` on a clean EOF before any header bytes are read.
pub async fn read_dap_message<R: AsyncBufRead + Unpin>(
    reader: &mut R,
) -> DcResult<Option<DapMessage>> {
    let mut content_length: Option<usize> = None;
    let mut saw_any_header = false;
    let mut header_count: usize = 0;
    let mut line = String::new();

    loop {
        line.clear();
        let bytes_read = reader.read_line(&mut line).await.map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("failed reading DAP header: {err}"),
            )
        })?;

        if bytes_read == 0 {
            if !saw_any_header {
                return Ok(None);
            }
            return Err(DcError::new(
                DcErrorCode::IoError,
                "unexpected EOF while reading DAP headers",
            ));
        }

        if line == "\r\n" || line == "\n" {
            break;
        }

        header_count += 1;
        if header_count > MAX_DAP_HEADERS {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("DAP frame exceeded maximum header count ({MAX_DAP_HEADERS})"),
            ));
        }

        saw_any_header = true;
        if let Some(len) = parse_content_length_header(&line)? {
            content_length = Some(len);
        }
    }

    let length = content_length.ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "missing Content-Length header in DAP message",
        )
    })?;

    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).await.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("failed reading DAP payload ({length} bytes): {err}"),
        )
    })?;

    deserialize_dap_body(&body).map(Some)
}

/// Writes and flushes a single `Content-Length` framed [`DapMessage`] asynchronously.
pub async fn write_dap_message<W: AsyncWrite + Unpin>(
    writer: &mut W,
    message: &DapMessage,
) -> DcResult<()> {
    let framed = encode_dap_message(message)?;
    writer.write_all(&framed).await.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("failed writing DAP message: {err}"),
        )
    })?;
    writer.flush().await.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("failed flushing DAP message: {err}"),
        )
    })?;
    Ok(())
}

/// Reads a single `Content-Length` framed [`DapMessage`] synchronously from a `std::io::BufRead`.
///
/// Returns `Ok(None)` on a clean EOF before any header bytes are read.
pub fn read_dap_message_sync<R: BufRead>(reader: &mut R) -> DcResult<Option<DapMessage>> {
    let mut content_length: Option<usize> = None;
    let mut saw_any_header = false;
    let mut header_count: usize = 0;
    let mut line = String::new();

    loop {
        line.clear();
        let bytes_read = reader.read_line(&mut line).map_err(|err| {
            DcError::new(
                DcErrorCode::IoError,
                format!("failed reading DAP header: {err}"),
            )
        })?;

        if bytes_read == 0 {
            if !saw_any_header {
                return Ok(None);
            }
            return Err(DcError::new(
                DcErrorCode::IoError,
                "unexpected EOF while reading DAP headers",
            ));
        }

        if line == "\r\n" || line == "\n" {
            break;
        }

        header_count += 1;
        if header_count > MAX_DAP_HEADERS {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("DAP frame exceeded maximum header count ({MAX_DAP_HEADERS})"),
            ));
        }

        saw_any_header = true;
        if let Some(len) = parse_content_length_header(&line)? {
            content_length = Some(len);
        }
    }

    let length = content_length.ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "missing Content-Length header in DAP message",
        )
    })?;

    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("failed reading DAP payload ({length} bytes): {err}"),
        )
    })?;

    deserialize_dap_body(&body).map(Some)
}

/// Writes and flushes a single `Content-Length` framed [`DapMessage`] synchronously.
pub fn write_dap_message_sync<W: Write>(writer: &mut W, message: &DapMessage) -> DcResult<()> {
    let framed = encode_dap_message(message)?;
    writer.write_all(&framed).map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("failed writing DAP message: {err}"),
        )
    })?;
    writer.flush().map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("failed flushing DAP message: {err}"),
        )
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Cursor;
    use tokio::io::BufReader;

    #[test]
    fn roundtrips_request_response_event_sync() {
        let messages = vec![
            DapMessage::request(
                1,
                "initialize",
                Some(serde_json::to_value(DapInitializeArgs::for_adapter("mock")).expect("args")),
            ),
            DapMessage::response_ok(
                2,
                1,
                "initialize",
                Some(json!({ "supportsConfigurationDoneRequest": true })),
            ),
            DapMessage::event(
                3,
                "stopped",
                Some(json!({ "reason": "breakpoint", "threadId": 1 })),
            ),
        ];

        let mut wire = Vec::new();
        for msg in &messages {
            write_dap_message_sync(&mut wire, msg).expect("write dap message");
        }

        let mut cursor = Cursor::new(wire);
        let mut decoded = Vec::new();
        while let Some(msg) = read_dap_message_sync(&mut cursor).expect("read dap message") {
            decoded.push(msg);
        }
        assert_eq!(decoded, messages);
    }

    #[test]
    fn serializes_spec_compliant_dap_wire_fields() {
        let resp = DapMessage::response_err(4, 2, "evaluate", "identifier not found");
        let raw = serde_json::to_string(&resp).expect("serialize response");
        assert!(raw.contains("\"type\":\"response\""));
        assert!(
            raw.contains("\"request_seq\":2"),
            "DAP 1.60 requires snake_case request_seq on the wire, got: {raw}"
        );
        assert!(!raw.contains("\"requestSeq\""));
        assert!(raw.contains("\"success\":false"));
        assert!(raw.contains("\"message\":\"identifier not found\""));

        // Verify deserialization of authentic real-world DAP responses from vscode-js-debug & codelldb.
        let codelldb_wire = r#"{"seq":1,"type":"response","request_seq":1,"success":true,"command":"initialize","body":{"supportsConfigurationDoneRequest":true,"supportsDisassembleRequest":true,"supportsReadMemoryRequest":true,"supportsWriteMemoryRequest":true,"supportsDataBreakpoints":true,"supportsStepInTargetsRequest":true,"supportsGotoTargetsRequest":true,"supportsLoadedSourcesRequest":true}}"#;
        let decoded: DapMessage =
            serde_json::from_str(codelldb_wire).expect("parse real codelldb DAP response");
        match decoded {
            DapMessage::Response(r) => {
                assert_eq!(r.request_seq, 1);
                assert!(r.success);
                assert_eq!(r.command, "initialize");
                let caps: DapCapabilities =
                    serde_json::from_value(r.body.expect("body")).expect("parse caps");
                assert!(caps.supports_disassemble_request);
                assert!(caps.supports_read_memory_request);
                assert!(caps.supports_data_breakpoints);
            }
            other => panic!("expected response, got {other:?}"),
        }
    }

    #[test]
    fn handles_unicode_payload_and_extra_headers() {
        let msg = DapMessage::event(
            9,
            "output",
            Some(json!({ "category": "console", "output": "Gruss aus Zurich: 42 EUR" })),
        );
        let body = serde_json::to_vec(&msg).expect("serialize body");
        let raw = format!(
            "Content-Type: application/vscode-jsonrpc; charset=utf-8\r\ncontent-length: {}\r\n\r\n",
            body.len()
        );
        let mut bytes = raw.into_bytes();
        bytes.extend_from_slice(&body);

        let mut cursor = Cursor::new(bytes);
        let parsed = read_dap_message_sync(&mut cursor)
            .expect("read message")
            .expect("some message");
        assert_eq!(parsed, msg);
    }

    #[test]
    fn rejects_missing_content_length_and_oversized_frame() {
        let mut missing = Cursor::new(b"Content-Type: text/plain\r\n\r\n{}".to_vec());
        let err = read_dap_message_sync(&mut missing).expect_err("should fail");
        assert_eq!(err.code, DcErrorCode::InvalidInput);

        let huge = format!("Content-Length: {}\r\n\r\n", MAX_DAP_MESSAGE_BYTES + 1);
        let mut cursor = Cursor::new(huge.into_bytes());
        let err = read_dap_message_sync(&mut cursor).expect_err("should fail");
        assert_eq!(err.code, DcErrorCode::InvalidInput);
    }

    #[test]
    fn handles_clean_eof_and_truncated_body() {
        let mut empty = Cursor::new(Vec::<u8>::new());
        assert_eq!(read_dap_message_sync(&mut empty).expect("clean eof"), None);

        let mut truncated = Cursor::new(b"Content-Length: 50\r\n\r\n{\"type\"".to_vec());
        let err = read_dap_message_sync(&mut truncated).expect_err("truncated payload");
        assert_eq!(err.code, DcErrorCode::IoError);
    }

    #[tokio::test]
    async fn roundtrips_async_over_tokio_duplex() {
        let (mut client_stream, server_stream) = tokio::io::duplex(4096);
        let req = DapMessage::request(1, "threads", None);

        write_dap_message(&mut client_stream, &req)
            .await
            .expect("async write");
        drop(client_stream);

        let mut reader = BufReader::new(server_stream);
        let first = read_dap_message(&mut reader)
            .await
            .expect("async read")
            .expect("message present");
        assert_eq!(first, req);
        assert_eq!(read_dap_message(&mut reader).await.expect("eof"), None);
    }
}
