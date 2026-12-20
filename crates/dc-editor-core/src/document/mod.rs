//! Core text buffer, encoding/BOM detection, streaming open, atomic save, and undo/redo history.
//!
//! Derived from `krocon/editlicious` (MIT) (`ed-core/src/document/`).

use crate::collab_hooks::rope_change_record;
use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_bytes, atomic_write_with};
use encoding_rs::{EUC_KR, Encoding, GB18030, SHIFT_JIS, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252};
use ropey::{Rope, RopeBuilder};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

mod edits;
mod io_queries;
#[cfg(test)]
mod tests;
mod undo;

use undo::now_millis;
pub use undo::{
    CoalesceKind, DocumentChangeRecord, DocumentMutationEvent, EditChange, EditDelta,
    EditTransaction, UndoStack,
};

const STREAM_CHUNK_BYTES: usize = 64 * 1024;
const MAX_UNDO_ENTRIES: usize = 512;
const UNDO_COALESCE_WINDOW_MS: u64 = 750;
const MAX_RECENT_EDIT_HISTORY: usize = 16;
const MAX_RECENT_EDIT_SNIPPET_BYTES: usize = 2048;

/// Bounded per-buffer edit history record anchored to a monotonic document revision.
/// Used by Next-Edit prediction and extended Inline-Completion context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct RecentEditEntry {
    pub version: u64,
    pub start_line: usize,
    pub end_line: usize,
    pub old_text: String,
    pub new_text: String,
    pub timestamp_ms: u64,
}

/// Line ending convention preserved on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum LineEnding {
    #[default]
    Lf,
    Crlf,
    Cr,
}

impl LineEnding {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::Crlf => "\r\n",
            Self::Cr => "\r",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Lf => "LF",
            Self::Crlf => "CRLF",
            Self::Cr => "CR",
        }
    }
}

/// Text encoding detected on open and used on save.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum EncodingKind {
    #[default]
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Windows1252,
    Latin1,
    ShiftJis,
    EucKr,
    Gb18030,
}

impl EncodingKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 BOM",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
            Self::Windows1252 => "Windows-1252",
            Self::Latin1 => "ISO-8859-1",
            Self::ShiftJis => "Shift-JIS",
            Self::EucKr => "EUC-KR",
            Self::Gb18030 => "GB18030",
        }
    }

    pub(crate) fn encoding_rs(self) -> &'static Encoding {
        match self {
            Self::Utf8 | Self::Utf8Bom => UTF_8,
            Self::Utf16Le => UTF_16LE,
            Self::Utf16Be => UTF_16BE,
            Self::Windows1252 | Self::Latin1 => WINDOWS_1252,
            Self::ShiftJis => SHIFT_JIS,
            Self::EucKr => EUC_KR,
            Self::Gb18030 => GB18030,
        }
    }
}

/// 1-based cursor/document position (Unicode scalar column).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct EditorPosition {
    /// 1-based line number.
    pub line: usize,
    /// 1-based column (Unicode scalar count).
    pub column: usize,
}

impl EditorPosition {
    pub const fn new(line: usize, column: usize) -> Self {
        Self { line, column }
    }
}

/// Detects the dominant line ending in `text`.
pub fn detect_line_ending(text: &str) -> LineEnding {
    if text.contains("\r\n") {
        LineEnding::Crlf
    } else if text.contains('\r') {
        LineEnding::Cr
    } else {
        LineEnding::Lf
    }
}

/// Detects BOM or character encoding from raw file bytes and decodes into a Rust `String`.
/// Atomically streams a `ropey::Rope` snapshot to `target` without materializing a full-file
/// `String` for UTF-8 / UTF-8-BOM files (safe for 100+ MB files outside any session lock).
pub fn save_rope_atomic(
    rope: &Rope,
    target: &Path,
    encoding: EncodingKind,
    line_ending: LineEnding,
) -> DcResult<()> {
    match encoding {
        EncodingKind::Utf8 | EncodingKind::Utf8Bom => atomic_write_with(target, |writer| {
            if encoding == EncodingKind::Utf8Bom {
                writer.write_all(&[0xEF, 0xBB, 0xBF])?;
            }
            match line_ending {
                LineEnding::Lf => {
                    for chunk in rope.chunks() {
                        writer.write_all(chunk.as_bytes())?;
                    }
                }
                LineEnding::Crlf => {
                    let mut buf = Vec::with_capacity(8192);
                    for chunk in rope.chunks() {
                        buf.clear();
                        for &b in chunk.as_bytes() {
                            if b == b'\n' {
                                buf.extend_from_slice(b"\r\n");
                            } else {
                                buf.push(b);
                            }
                        }
                        writer.write_all(&buf)?;
                    }
                }
                LineEnding::Cr => {
                    let mut buf = Vec::with_capacity(8192);
                    for chunk in rope.chunks() {
                        buf.clear();
                        for &b in chunk.as_bytes() {
                            buf.push(if b == b'\n' { b'\r' } else { b });
                        }
                        writer.write_all(&buf)?;
                    }
                }
            }
            Ok(())
        }),
        _ => {
            let full_text = rope.to_string();
            let bytes = encode_text(&full_text, encoding, line_ending);
            atomic_write_bytes(target, &bytes)
        }
    }
}

pub fn decode_bytes(raw: &[u8]) -> (String, EncodingKind) {
    let (encoding, bom_len) = detect_encoding_from_sample(raw, true);
    let body = &raw[bom_len.min(raw.len())..];
    (decode_body_with_encoding(body, encoding), encoding)
}

/// Detects encoding + BOM byte prefix length from an initial sample slice.
pub(crate) fn detect_encoding_from_sample(
    sample: &[u8],
    is_complete: bool,
) -> (EncodingKind, usize) {
    if sample.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return (EncodingKind::Utf8Bom, 3);
    }
    if sample.starts_with(&[0xFF, 0xFE]) {
        return (EncodingKind::Utf16Le, 2);
    }
    if sample.starts_with(&[0xFE, 0xFF]) {
        return (EncodingKind::Utf16Be, 2);
    }

    if is_complete {
        if std::str::from_utf8(sample).is_ok() {
            return (EncodingKind::Utf8, 0);
        }
    } else if is_valid_utf8_prefix(sample) {
        return (EncodingKind::Utf8, 0);
    }

    let mut detector = EncodingDetector::new(Iso2022JpDetection::Allow);
    detector.feed(sample, is_complete);
    let detected = detector.guess(None, Utf8Detection::Allow);

    if detected == UTF_8 {
        (EncodingKind::Utf8, 0)
    } else if detected == WINDOWS_1252 {
        (EncodingKind::Windows1252, 0)
    } else if detected == SHIFT_JIS {
        (EncodingKind::ShiftJis, 0)
    } else if detected == EUC_KR {
        (EncodingKind::EucKr, 0)
    } else if detected == GB18030 {
        (EncodingKind::Gb18030, 0)
    } else {
        (EncodingKind::Latin1, 0)
    }
}

fn is_valid_utf8_prefix(bytes: &[u8]) -> bool {
    match std::str::from_utf8(bytes) {
        Ok(_) => true,
        Err(err) => err.error_len().is_none(),
    }
}

fn decode_body_with_encoding(body: &[u8], encoding: EncodingKind) -> String {
    match encoding {
        EncodingKind::Latin1 => body.iter().map(|&b| char::from(b)).collect(),
        _ => encoding
            .encoding_rs()
            .decode_without_bom_handling(body)
            .0
            .into_owned(),
    }
}

/// Encodes `text` (with `\n` line endings) into raw bytes with the requested `EncodingKind` and `LineEnding`.
pub fn encode_text(text: &str, encoding: EncodingKind, line_ending: LineEnding) -> Vec<u8> {
    let serialized = match line_ending {
        LineEnding::Lf => std::borrow::Cow::Borrowed(text),
        LineEnding::Crlf => std::borrow::Cow::Owned(text.replace('\n', "\r\n")),
        LineEnding::Cr => std::borrow::Cow::Owned(text.replace('\n', "\r")),
    };

    match encoding {
        EncodingKind::Utf8 => serialized.as_bytes().to_vec(),
        EncodingKind::Utf8Bom => {
            let mut out = Vec::with_capacity(3 + serialized.len());
            out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            out.extend_from_slice(serialized.as_bytes());
            out
        }
        EncodingKind::Utf16Le => {
            let mut out = Vec::with_capacity(2 + serialized.len() * 2);
            out.extend_from_slice(&[0xFF, 0xFE]);
            for unit in serialized.encode_utf16() {
                out.extend_from_slice(&unit.to_le_bytes());
            }
            out
        }
        EncodingKind::Utf16Be => {
            let mut out = Vec::with_capacity(2 + serialized.len() * 2);
            out.extend_from_slice(&[0xFE, 0xFF]);
            for unit in serialized.encode_utf16() {
                out.extend_from_slice(&unit.to_be_bytes());
            }
            out
        }
        EncodingKind::Latin1 => serialized
            .chars()
            .map(|ch| {
                let code = u32::from(ch);
                if code <= 0xFF { code as u8 } else { b'?' }
            })
            .collect(),
        EncodingKind::Windows1252
        | EncodingKind::ShiftJis
        | EncodingKind::EucKr
        | EncodingKind::Gb18030 => {
            let (encoded, _, _) = encoding.encoding_rs().encode(&serialized);
            encoded.into_owned()
        }
    }
}

/// Rope-backed text document with encoding, line ending, dirty tracking, and undo/redo history.
#[derive(Debug, Clone)]
pub struct Document {
    pub(crate) rope: Rope,
    encoding: EncodingKind,
    line_ending: LineEnding,
    path: Option<PathBuf>,
    pub(crate) revision: u64,
    pub(crate) state_id: u64,
    pub(crate) saved_state_id: u64,
    pub(crate) next_state_id: u64,
    pub(crate) undo: UndoStack,
    pub(crate) pending_changes: Vec<DocumentMutationEvent>,
    recent_edits: VecDeque<RecentEditEntry>,
    pub(crate) cached_sampled_max_line_chars: usize,
    /// The text had more than one kind of line ending when it was loaded (it is normalized to
    /// `line_ending`); shown honestly by `Compare with Clipboard` (Prompt 036).
    mixed_line_endings: bool,
}

fn truncate_utf8_bytes(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_string();
    }
    let mut end = max_bytes.min(text.len());
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

fn is_cancelled(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|flag| flag.load(Ordering::Relaxed))
}

pub(crate) fn normalize_line_endings(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                let _ = chars.next();
            }
            out.push('\n');
        } else {
            out.push(ch);
        }
    }
    out
}
