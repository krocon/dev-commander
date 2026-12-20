//! JSON-RPC 2.0 `Content-Length` stdio framing codec and typed LSP models.

use crate::position::{
    DocumentRopeStore, PositionEncoding, WirePosition, WireRange, normalize_uri_key,
};
use crate::workspace_edit::{LspDocumentChangeStep, LspResourceOperation};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::io::BufRead;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt};

mod parse_advanced;
mod parse_diag_completion;
mod parse_navigation;
#[cfg(test)]
mod tests;
mod types_core;
mod types_extended;

pub use parse_advanced::*;
pub use parse_diag_completion::*;
pub use parse_navigation::*;
pub use types_core::*;
pub use types_extended::*;

use parse_diag_completion::{
    parse_documentation, parse_editor_position_for_uri, parse_editor_range_for_uri,
    parse_text_edit_for_uri,
};

/// Upper bound on a single framed JSON-RPC 2.0 payload (64 MiB).
pub const MAX_RPC_MESSAGE_BYTES: usize = 64 * 1024 * 1024;
/// Upper bound on any single LSP header line (16 KiB) to prevent unbounded memory allocation.
pub const MAX_HEADER_LINE_BYTES: usize = 16 * 1024;
/// Upper bound on total header lines per JSON-RPC frame.
pub const MAX_HEADERS_PER_MESSAGE: usize = 64;

/// Encodes a pre-serialized JSON body with the LSP `Content-Length` framing header.
pub fn encode_rpc_bytes(body: &[u8]) -> Vec<u8> {
    let header = format!("Content-Length: {}\r\n\r\n", body.len());
    let mut framed = Vec::with_capacity(header.len() + body.len());
    framed.extend_from_slice(header.as_bytes());
    framed.extend_from_slice(body);
    framed
}

/// Serializes a JSON-RPC 2.0 payload and wraps it with `Content-Length` framing headers.
pub fn encode_rpc_message(payload: &Value) -> DcResult<Vec<u8>> {
    let body = serde_json::to_vec(payload).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("failed to serialize JSON-RPC message: {err}"),
        )
    })?;
    Ok(encode_rpc_bytes(&body))
}

fn parse_content_length_header(line: &str) -> DcResult<Option<usize>> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let Some((name, value)) = trimmed.split_once(':') else {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("malformed LSP header line: {trimmed}"),
        ));
    };
    if name.trim().eq_ignore_ascii_case("content-length") {
        let len = value.trim().parse::<usize>().map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("invalid Content-Length value '{}': {err}", value.trim()),
            )
        })?;
        if len > MAX_RPC_MESSAGE_BYTES {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("LSP frame size {len} exceeds limit of {MAX_RPC_MESSAGE_BYTES} bytes"),
            ));
        }
        return Ok(Some(len));
    }
    Ok(None)
}

async fn read_header_line_bounded_async<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    buf: &mut Vec<u8>,
) -> DcResult<usize> {
    buf.clear();
    let mut limited = reader.take((MAX_HEADER_LINE_BYTES + 1) as u64);
    let bytes_read = limited.read_until(b'\n', buf).await.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("failed reading LSP header: {err}"),
        )
    })?;
    if buf.len() > MAX_HEADER_LINE_BYTES {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("LSP header line exceeds limit of {MAX_HEADER_LINE_BYTES} bytes"),
        ));
    }
    Ok(bytes_read)
}

fn read_header_line_bounded_sync<R: BufRead>(reader: &mut R, buf: &mut Vec<u8>) -> DcResult<usize> {
    use std::io::Read;

    buf.clear();
    let mut limited = reader.take((MAX_HEADER_LINE_BYTES + 1) as u64);
    let bytes_read = limited.read_until(b'\n', buf).map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("failed reading LSP header: {err}"),
        )
    })?;
    if buf.len() > MAX_HEADER_LINE_BYTES {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!("LSP header line exceeds limit of {MAX_HEADER_LINE_BYTES} bytes"),
        ));
    }
    Ok(bytes_read)
}

/// Reads a single `Content-Length` framed JSON-RPC 2.0 message asynchronously.
///
/// Returns `Ok(None)` on a clean EOF before any header bytes are read.
pub async fn read_rpc_message<R: AsyncBufRead + Unpin>(reader: &mut R) -> DcResult<Option<Value>> {
    let mut content_length: Option<usize> = None;
    let mut saw_any_header = false;
    let mut header_count = 0_usize;
    let mut raw_line = Vec::with_capacity(128);

    loop {
        let bytes_read = read_header_line_bounded_async(reader, &mut raw_line).await?;

        if bytes_read == 0 {
            if !saw_any_header {
                return Ok(None);
            }
            return Err(DcError::new(
                DcErrorCode::IoError,
                "unexpected EOF while reading LSP headers",
            ));
        }

        let line = std::str::from_utf8(&raw_line).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("non-UTF-8 LSP header line: {err}"),
            )
        })?;

        if line == "\r\n" || line == "\n" {
            break;
        }

        header_count += 1;
        if header_count > MAX_HEADERS_PER_MESSAGE {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("too many LSP headers (>{MAX_HEADERS_PER_MESSAGE})"),
            ));
        }

        saw_any_header = true;
        if let Some(len) = parse_content_length_header(line)? {
            content_length = Some(len);
        }
    }

    let length = content_length.ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "missing Content-Length header in LSP message",
        )
    })?;

    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).await.map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("failed reading LSP payload ({length} bytes): {err}"),
        )
    })?;

    let value: Value = serde_json::from_slice(&body).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("invalid JSON in LSP payload: {err}"),
        )
    })?;
    Ok(Some(value))
}

/// Reads a single `Content-Length` framed JSON-RPC 2.0 message synchronously from a `BufRead`.
///
/// Returns `Ok(None)` on a clean EOF before any header bytes are read.
pub fn read_rpc_message_sync<R: BufRead>(reader: &mut R) -> DcResult<Option<Value>> {
    let mut content_length: Option<usize> = None;
    let mut saw_any_header = false;
    let mut header_count = 0_usize;
    let mut raw_line = Vec::with_capacity(128);

    loop {
        let bytes_read = read_header_line_bounded_sync(reader, &mut raw_line)?;

        if bytes_read == 0 {
            if !saw_any_header {
                return Ok(None);
            }
            return Err(DcError::new(
                DcErrorCode::IoError,
                "unexpected EOF while reading LSP headers",
            ));
        }

        let line = std::str::from_utf8(&raw_line).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("non-UTF-8 LSP header line: {err}"),
            )
        })?;

        if line == "\r\n" || line == "\n" {
            break;
        }

        header_count += 1;
        if header_count > MAX_HEADERS_PER_MESSAGE {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("too many LSP headers (>{MAX_HEADERS_PER_MESSAGE})"),
            ));
        }

        saw_any_header = true;
        if let Some(len) = parse_content_length_header(line)? {
            content_length = Some(len);
        }
    }

    let length = content_length.ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "missing Content-Length header in LSP message",
        )
    })?;

    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).map_err(|err| {
        DcError::new(
            DcErrorCode::IoError,
            format!("failed reading LSP payload ({length} bytes): {err}"),
        )
    })?;

    let value: Value = serde_json::from_slice(&body).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("invalid JSON in LSP payload: {err}"),
        )
    })?;
    Ok(Some(value))
}
