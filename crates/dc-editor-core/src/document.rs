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

/// A single char-range replacement inside an atomic edit transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditChange {
    pub start_char: usize,
    pub end_char: usize,
    pub old_text: String,
    pub new_text: String,
}

/// Coalescing category for adjacent single-step typing edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoalesceKind {
    None,
    Insert,
    DeleteBackward,
    DeleteForward,
}

/// Atomic group of changes undone or redone together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditTransaction {
    pub changes: Vec<EditChange>,
    /// Optional sequential sub-transactions grouped into a single atomic undo/redo step
    /// (used for Vim insert sessions and compound operator actions).
    pub compound_steps: Vec<EditTransaction>,
    pub coalesce: CoalesceKind,
    pub before_state_id: u64,
    pub after_state_id: u64,
}

/// `(from_char, to_char, inserted_char_len)` edit delta used for range tracking.
pub type EditDelta = (usize, usize, usize);

/// A single sequential replacement applied to a [`Document`] Rope, capturing exact
/// pre-edit 0-based coordinates in Unicode scalar, UTF-8 byte, and UTF-16 code-unit columns.
///
/// Emitted in exact execution order so an LSP client can forward incremental
/// `textDocument/didChange` events directly from Rust without ever copying full text over IPC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentChangeRecord {
    #[serde(default)]
    pub start_char: usize,
    #[serde(default)]
    pub end_char: usize,
    pub start_line: usize,
    pub start_col: usize,
    pub end_line: usize,
    pub end_col: usize,
    pub start_utf8_col: usize,
    pub end_utf8_col: usize,
    pub start_utf16_col: usize,
    pub end_utf16_col: usize,
    pub new_text: String,
}

/// Recorded mutation batch drained by the Rust LSP sync bridge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DocumentMutationEvent {
    Incremental { changes: Vec<DocumentChangeRecord> },
    FullReset,
}

/// Bounded undo/redo stack with word-boundary and time-window typing coalescing,
/// plus explicit compound undo grouping (`begin_group` / `end_group`) for Vim sessions.
#[derive(Debug, Clone, Default)]
pub struct UndoStack {
    undo: Vec<EditTransaction>,
    redo: Vec<EditTransaction>,
    group_broken: bool,
    last_edit_ms: u64,
    group_depth: usize,
    pending_group: Vec<EditTransaction>,
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '$'
}

fn char_class(ch: char) -> u8 {
    if ch.is_whitespace() {
        0
    } else if is_word_char(ch) {
        1
    } else {
        2
    }
}

impl UndoStack {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn break_group(&mut self) {
        self.group_broken = true;
    }

    /// Starts an explicit compound undo group. All edits until the matching [`Self::end_group`]
    /// are committed as one atomic undo/redo step.
    pub fn begin_group(&mut self) {
        self.group_depth = self.group_depth.saturating_add(1);
        self.group_broken = true;
    }

    /// Ends the current explicit compound undo group and commits buffered steps atomically.
    pub fn end_group(&mut self) {
        if self.group_depth == 0 {
            return;
        }
        self.group_depth -= 1;
        if self.group_depth > 0 {
            return;
        }
        let steps = std::mem::take(&mut self.pending_group);
        if steps.is_empty() {
            return;
        }
        self.redo.clear();
        let tx = if steps.len() == 1 {
            let mut single = steps.into_iter().next().unwrap_or(EditTransaction {
                changes: Vec::new(),
                compound_steps: Vec::new(),
                coalesce: CoalesceKind::None,
                before_state_id: 0,
                after_state_id: 0,
            });
            single.coalesce = CoalesceKind::None;
            single
        } else {
            let before_state_id = steps.first().map(|s| s.before_state_id).unwrap_or(0);
            let after_state_id = steps.last().map(|s| s.after_state_id).unwrap_or(0);
            EditTransaction {
                changes: Vec::new(),
                compound_steps: steps,
                coalesce: CoalesceKind::None,
                before_state_id,
                after_state_id,
            }
        };
        self.group_broken = true;
        self.last_edit_ms = now_millis();
        self.undo.push(tx);
        if self.undo.len() > MAX_UNDO_ENTRIES {
            let overflow = self.undo.len() - MAX_UNDO_ENTRIES;
            self.undo.drain(0..overflow);
        }
    }

    pub fn in_group(&self) -> bool {
        self.group_depth > 0
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty() || !self.pending_group.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo_len(&self) -> usize {
        self.undo.len() + usize::from(!self.pending_group.is_empty())
    }

    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.pending_group.clear();
        self.group_depth = 0;
        self.group_broken = false;
        self.last_edit_ms = 0;
    }

    pub fn push(&mut self, tx: EditTransaction) {
        if tx.changes.is_empty() && tx.compound_steps.is_empty() {
            return;
        }
        self.redo.clear();
        if self.group_depth > 0 {
            self.pending_group.push(tx);
            return;
        }
        let now = now_millis();
        let within_window = self.last_edit_ms == 0
            || now.saturating_sub(self.last_edit_ms) <= UNDO_COALESCE_WINDOW_MS;

        if !self.group_broken
            && within_window
            && tx.coalesce != CoalesceKind::None
            && tx.changes.len() == 1
            && tx.compound_steps.is_empty()
            && let Some(prev) = self.undo.last_mut()
            && prev.coalesce == tx.coalesce
            && prev.changes.len() == 1
            && prev.compound_steps.is_empty()
            && let (Some(prev_change), Some(next_change)) =
                (prev.changes.first_mut(), tx.changes.first())
            && Self::try_coalesce(prev_change, next_change, tx.coalesce)
        {
            prev.after_state_id = tx.after_state_id;
            self.last_edit_ms = now;
            return;
        }

        self.group_broken = false;
        self.last_edit_ms = now;
        self.undo.push(tx);
        if self.undo.len() > MAX_UNDO_ENTRIES {
            let overflow = self.undo.len() - MAX_UNDO_ENTRIES;
            self.undo.drain(0..overflow);
        }
    }

    fn try_coalesce(prev: &mut EditChange, next: &EditChange, kind: CoalesceKind) -> bool {
        match kind {
            CoalesceKind::Insert => {
                if prev.old_text.is_empty()
                    && next.old_text.is_empty()
                    && !next.new_text.contains('\n')
                    && prev.start_char + prev.new_text.chars().count() == next.start_char
                {
                    // Start a new undo group on word/whitespace/punctuation boundary transitions
                    // (e.g. typing "hello world" yields 2 crisp undo steps instead of 11 chars).
                    if let (Some(prev_last), Some(next_first)) =
                        (prev.new_text.chars().last(), next.new_text.chars().next())
                        && char_class(prev_last) != char_class(next_first)
                    {
                        return false;
                    }
                    prev.new_text.push_str(&next.new_text);
                    return true;
                }
                false
            }
            CoalesceKind::DeleteBackward => {
                if prev.new_text.is_empty()
                    && next.new_text.is_empty()
                    && !next.old_text.contains('\n')
                    && next.end_char == prev.start_char
                {
                    if let (Some(prev_first), Some(next_last)) =
                        (prev.old_text.chars().next(), next.old_text.chars().last())
                        && char_class(prev_first) != char_class(next_last)
                    {
                        return false;
                    }
                    let mut combined = next.old_text.clone();
                    combined.push_str(&prev.old_text);
                    prev.start_char = next.start_char;
                    prev.old_text = combined;
                    return true;
                }
                false
            }
            CoalesceKind::DeleteForward => {
                if prev.new_text.is_empty()
                    && next.new_text.is_empty()
                    && !next.old_text.contains('\n')
                    && next.start_char == prev.start_char
                {
                    if let (Some(prev_last), Some(next_first)) =
                        (prev.old_text.chars().last(), next.old_text.chars().next())
                        && char_class(prev_last) != char_class(next_first)
                    {
                        return false;
                    }
                    prev.end_char += next.old_text.chars().count();
                    prev.old_text.push_str(&next.old_text);
                    return true;
                }
                false
            }
            CoalesceKind::None => false,
        }
    }

    pub fn pop_undo(&mut self) -> Option<EditTransaction> {
        if self.group_depth > 0 && !self.pending_group.is_empty() {
            self.group_depth = 1;
            self.end_group();
        }
        self.group_broken = true;
        let tx = self.undo.pop()?;
        self.redo.push(tx.clone());
        Some(tx)
    }

    pub fn pop_redo(&mut self) -> Option<EditTransaction> {
        self.group_broken = true;
        let tx = self.redo.pop()?;
        self.undo.push(tx.clone());
        Some(tx)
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
    undo: UndoStack,
    pub(crate) pending_changes: Vec<DocumentMutationEvent>,
    recent_edits: VecDeque<RecentEditEntry>,
    pub(crate) cached_sampled_max_line_chars: usize,
    /// The text had more than one kind of line ending when it was loaded (it is normalized to
    /// `line_ending`); shown honestly by `Compare with Clipboard` (Prompt 036).
    mixed_line_endings: bool,
}

impl Document {
    pub fn from_text(text: &str) -> Self {
        let line_ending = detect_line_ending(text);
        let mixed_line_endings = crate::compare_source::detect_compare_eol(text)
            == crate::compare_source::CompareEol::Mixed;
        let normalized = normalize_line_endings(text);
        let rope = Rope::from_str(&normalized);
        let cached_sampled_max_line_chars = Self::compute_sampled_max_line_chars(&rope);
        Self {
            rope,
            encoding: EncodingKind::Utf8,
            line_ending,
            path: None,
            revision: 0,
            state_id: 0,
            saved_state_id: 0,
            next_state_id: 1,
            undo: UndoStack::new(),
            pending_changes: Vec::new(),
            recent_edits: VecDeque::with_capacity(MAX_RECENT_EDIT_HISTORY),
            cached_sampled_max_line_chars,
            mixed_line_endings,
        }
    }

    pub fn with_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.path = Some(path.into());
        self
    }

    /// Streams a file directly into a `RopeBuilder` in 64 KiB chunks, honouring an optional
    /// `AtomicBool` cancellation token without materializing multiple full-file copies in RAM.
    pub fn open_file(path: &Path, cancel: Option<&AtomicBool>) -> DcResult<Self> {
        Self::open_file_internal(path, None, cancel)
    }

    /// Streams a file using an explicit `EncodingKind` override (used for "Reopen with Encoding").
    pub fn open_file_with_encoding(
        path: &Path,
        encoding_override: EncodingKind,
        cancel: Option<&AtomicBool>,
    ) -> DcResult<Self> {
        Self::open_file_internal(path, Some(encoding_override), cancel)
    }

    /// Reopens this document from disk using `encoding` (re-decoding original disk bytes).
    pub fn reopen_with_encoding(&mut self, encoding: EncodingKind) -> DcResult<()> {
        let Some(path) = self.path.clone() else {
            self.encoding = encoding;
            return Ok(());
        };
        let reopened = Self::open_file_with_encoding(&path, encoding, None)?;
        self.rope = reopened.rope;
        self.encoding = reopened.encoding;
        self.line_ending = reopened.line_ending;
        self.mixed_line_endings = reopened.mixed_line_endings;
        self.cached_sampled_max_line_chars = reopened.cached_sampled_max_line_chars;
        self.revision = self.revision.saturating_add(1);
        self.state_id = 0;
        self.saved_state_id = 0;
        self.next_state_id = 1;
        self.undo.clear();
        self.pending_changes.clear();
        self.recent_edits.clear();
        self.pending_changes.push(DocumentMutationEvent::FullReset);
        Ok(())
    }

    fn open_file_internal(
        path: &Path,
        encoding_override: Option<EncodingKind>,
        cancel: Option<&AtomicBool>,
    ) -> DcResult<Self> {
        if is_cancelled(cancel) {
            return Err(DcError::with_path(
                DcErrorCode::Cancelled,
                "File open cancelled before start",
                path,
            ));
        }

        let meta = std::fs::metadata(path).map_err(|err| DcError::from_io(err, path))?;
        if !meta.is_file() {
            return Err(DcError::with_path(
                DcErrorCode::InvalidPath,
                "Path is not a regular file",
                path,
            ));
        }

        let mut file = File::open(path).map_err(|err| DcError::from_io(err, path))?;
        let mut first_buf = vec![0_u8; STREAM_CHUNK_BYTES];
        let mut first_len = 0_usize;
        while first_len < first_buf.len() {
            if is_cancelled(cancel) {
                return Err(DcError::with_path(
                    DcErrorCode::Cancelled,
                    "File open cancelled during read",
                    path,
                ));
            }
            let n = file
                .read(&mut first_buf[first_len..])
                .map_err(|err| DcError::from_io(err, path))?;
            if n == 0 {
                break;
            }
            first_len += n;
        }
        let first_slice = &first_buf[..first_len];
        let reached_eof_in_first = first_len < first_buf.len();

        let (encoding, bom_len) = match encoding_override {
            Some(explicit) => {
                let bom = match explicit {
                    EncodingKind::Utf8Bom if first_slice.starts_with(&[0xEF, 0xBB, 0xBF]) => 3,
                    EncodingKind::Utf16Le if first_slice.starts_with(&[0xFF, 0xFE]) => 2,
                    EncodingKind::Utf16Be if first_slice.starts_with(&[0xFE, 0xFF]) => 2,
                    _ => 0,
                };
                (explicit, bom)
            }
            None => detect_encoding_from_sample(first_slice, reached_eof_in_first),
        };

        let mut builder = RopeBuilder::new();
        let mut detected_eol: Option<LineEnding> = None;
        // Kinds seen while normalizing: bit 0 = CRLF, bit 1 = CR, bit 2 = LF.
        let mut seen_eol_kinds = 0u8;
        let mut pending_cr = false;

        let mut push_normalized_chunk = |decoded_chunk: &str, is_last: bool| {
            let mut normalized = String::with_capacity(decoded_chunk.len());
            let mut chars = decoded_chunk.chars().peekable();

            if pending_cr {
                if chars.peek() == Some(&'\n') {
                    let _ = chars.next();
                    detected_eol.get_or_insert(LineEnding::Crlf);
                    seen_eol_kinds |= 1;
                } else {
                    detected_eol.get_or_insert(LineEnding::Cr);
                    seen_eol_kinds |= 2;
                }
                normalized.push('\n');
                pending_cr = false;
            }

            while let Some(ch) = chars.next() {
                if ch == '\r' {
                    match chars.peek() {
                        Some(&'\n') => {
                            let _ = chars.next();
                            detected_eol.get_or_insert(LineEnding::Crlf);
                            seen_eol_kinds |= 1;
                            normalized.push('\n');
                        }
                        Some(_) => {
                            detected_eol.get_or_insert(LineEnding::Cr);
                            seen_eol_kinds |= 2;
                            normalized.push('\n');
                        }
                        None => {
                            if is_last {
                                detected_eol.get_or_insert(LineEnding::Cr);
                                seen_eol_kinds |= 2;
                                normalized.push('\n');
                            } else {
                                pending_cr = true;
                            }
                        }
                    }
                } else {
                    if ch == '\n' {
                        seen_eol_kinds |= 4;
                    }
                    normalized.push(ch);
                }
            }

            if !normalized.is_empty() {
                builder.append(&normalized);
            }
        };

        let mut decoder = encoding.encoding_rs().new_decoder_without_bom_handling();
        let mut decode_buf = String::with_capacity(STREAM_CHUNK_BYTES * 2);

        let mut feed_bytes = |bytes: &[u8], is_last: bool| {
            if encoding == EncodingKind::Latin1 {
                decode_buf.clear();
                decode_buf.extend(bytes.iter().map(|&b| char::from(b)));
                push_normalized_chunk(&decode_buf, is_last);
                return;
            }
            let mut offset = 0_usize;
            loop {
                decode_buf.clear();
                let (result, read, _) =
                    decoder.decode_to_string(&bytes[offset..], &mut decode_buf, is_last);
                offset += read;
                let done_with_slice =
                    matches!(result, encoding_rs::CoderResult::InputEmpty) && offset >= bytes.len();
                if !decode_buf.is_empty() || (is_last && done_with_slice) {
                    push_normalized_chunk(&decode_buf, is_last && done_with_slice);
                }
                if done_with_slice {
                    break;
                }
                if read == 0 && decode_buf.is_empty() {
                    // Ensure forward progress if buffer needs additional capacity.
                    decode_buf.reserve(4096);
                }
            }
        };

        let first_body = &first_slice[bom_len.min(first_slice.len())..];
        if reached_eof_in_first {
            feed_bytes(first_body, true);
        } else {
            feed_bytes(first_body, false);
            let mut chunk = vec![0_u8; STREAM_CHUNK_BYTES];
            loop {
                if is_cancelled(cancel) {
                    return Err(DcError::with_path(
                        DcErrorCode::Cancelled,
                        "File open cancelled during streaming decode",
                        path,
                    ));
                }
                let n = file
                    .read(&mut chunk)
                    .map_err(|err| DcError::from_io(err, path))?;
                if n == 0 {
                    feed_bytes(&[], true);
                    break;
                }
                feed_bytes(&chunk[..n], false);
            }
        }

        if pending_cr {
            detected_eol.get_or_insert(LineEnding::Cr);
            seen_eol_kinds |= 2;
            builder.append("\n");
        }

        let rope = builder.finish();
        let cached_sampled_max_line_chars = Self::compute_sampled_max_line_chars(&rope);
        Ok(Self {
            rope,
            encoding,
            line_ending: detected_eol.unwrap_or(LineEnding::Lf),
            path: Some(path.to_path_buf()),
            revision: 0,
            state_id: 0,
            saved_state_id: 0,
            next_state_id: 1,
            undo: UndoStack::new(),
            pending_changes: Vec::new(),
            recent_edits: VecDeque::with_capacity(MAX_RECENT_EDIT_HISTORY),
            cached_sampled_max_line_chars,
            mixed_line_endings: seen_eol_kinds.count_ones() > 1,
        })
    }

    /// Saves the document atomically using chunked Rope streaming (zero full-file String allocation
    /// for UTF-8/UTF-8-BOM files).
    pub fn atomic_save(&mut self, target: Option<&Path>) -> DcResult<()> {
        let save_path = match target {
            Some(path) => path.to_path_buf(),
            None => self.path.clone().ok_or_else(|| {
                DcError::new(
                    DcErrorCode::InvalidPath,
                    "Document has no associated file path; provide a target path",
                )
            })?,
        };

        save_rope_atomic(&self.rope, &save_path, self.encoding, self.line_ending)?;

        self.path = Some(save_path);
        self.saved_state_id = self.state_id;
        // The file on disk now uses one line ending throughout.
        self.mixed_line_endings = false;
        self.undo.break_group();
        Ok(())
    }

    /// Marks the document saved at `saved_path` only if its revision still matches
    /// `expected_revision` (used after an unlocked snapshot save so concurrent edits remain dirty).
    pub fn mark_saved_at_revision(&mut self, saved_path: PathBuf, expected_revision: u64) -> bool {
        self.path = Some(saved_path);
        // The snapshot was written with one line ending throughout.
        self.mixed_line_endings = false;
        if self.revision == expected_revision {
            self.saved_state_id = self.state_id;
            self.undo.break_group();
            true
        } else {
            false
        }
    }

    pub fn rope(&self) -> &Rope {
        &self.rope
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Updates the document's associated file path (e.g. after an LSP `RenameFile` operation)
    /// without discarding unsaved in-memory edits or undo history.
    pub fn set_path(&mut self, path: PathBuf) {
        self.path = Some(path);
    }

    pub fn encoding(&self) -> EncodingKind {
        self.encoding
    }

    pub fn set_encoding(&mut self, encoding: EncodingKind) {
        if self.encoding != encoding {
            self.encoding = encoding;
            self.state_id = self.mint_state_id();
            self.revision = self.revision.saturating_add(1);
        }
    }

    pub fn line_ending(&self) -> LineEnding {
        self.line_ending
    }

    /// `true` when the loaded text mixed line endings (normalized to [`Self::line_ending`]).
    /// Describes the file as opened: an EditorConfig `end_of_line` applied on open keeps it;
    /// only an explicit user choice ([`Self::clear_mixed_line_endings`]) or saving clears it.
    pub fn had_mixed_line_endings(&self) -> bool {
        self.mixed_line_endings
    }

    /// The user chose a line ending for the whole file (status bar / File Properties).
    pub fn clear_mixed_line_endings(&mut self) {
        self.mixed_line_endings = false;
    }

    pub fn set_line_ending(&mut self, line_ending: LineEnding) {
        if self.line_ending != line_ending {
            self.line_ending = line_ending;
            self.state_id = self.mint_state_id();
            self.revision = self.revision.saturating_add(1);
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.state_id != self.saved_state_id
    }

    fn mint_state_id(&mut self) -> u64 {
        let id = self.next_state_id;
        self.next_state_id = self.next_state_id.saturating_add(1);
        id
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn len_chars(&self) -> usize {
        self.rope.len_chars()
    }

    pub fn len_bytes(&self) -> usize {
        self.rope.len_bytes()
    }

    pub fn is_empty(&self) -> bool {
        self.rope.len_chars() == 0
    }

    pub fn line_count(&self) -> usize {
        self.rope.len_lines().max(1)
    }

    pub fn text(&self) -> String {
        self.rope.to_string()
    }

    /// Returns up to `max_chars` prefix characters of 0-based `line_idx` without allocating the
    /// entire line (O(log N + max_chars), safe for 50+ MB single lines).
    pub fn line_prefix_chars(&self, line_idx: usize, max_chars: usize) -> String {
        if line_idx >= self.rope.len_lines() || max_chars == 0 {
            return String::new();
        }
        let slice = self.rope.line(line_idx);
        let take = slice.len_chars().min(max_chars);
        let mut owned = slice.slice(..take).to_string();
        while owned.ends_with('\n') || owned.ends_with('\r') {
            owned.pop();
        }
        owned
    }

    /// Samples up to 256 lines (head, middle, tail) in O(log N) to estimate maximum line length
    /// without scanning an entire multi-million-line file.
    #[must_use]
    fn rope_line_len_chars(rope: &Rope, line_idx: usize) -> usize {
        if line_idx >= rope.len_lines() {
            return 0;
        }
        let slice = rope.line(line_idx);
        let mut len = slice.len_chars();
        while len > 0 {
            let ch = slice.char(len - 1);
            if ch == '\n' || ch == '\r' {
                len -= 1;
            } else {
                break;
            }
        }
        len
    }

    fn compute_sampled_max_line_chars(rope: &Rope) -> usize {
        let total = rope.len_lines().max(1);
        let mut max_len = 0_usize;
        let head = total.min(128);
        for i in 0..head {
            max_len = max_len.max(Self::rope_line_len_chars(rope, i));
        }
        if total > 128 {
            let mid = total / 2;
            for i in mid.saturating_sub(32)..total.min(mid.saturating_add(32)) {
                max_len = max_len.max(Self::rope_line_len_chars(rope, i));
            }
            for i in total.saturating_sub(64)..total {
                max_len = max_len.max(Self::rope_line_len_chars(rope, i));
            }
        }
        max_len
    }

    /// Returns the cached O(1) sampled max line length (computed on load and updated on edits).
    pub fn sampled_max_line_chars(&self) -> usize {
        self.cached_sampled_max_line_chars
    }

    /// Returns the 0-based line content without trailing `\n` or `\r`.
    pub fn line_text(&self, line_idx: usize) -> String {
        if line_idx >= self.rope.len_lines() {
            return String::new();
        }
        let slice = self.rope.line(line_idx);
        let mut owned = slice.to_string();
        while owned.ends_with('\n') || owned.ends_with('\r') {
            owned.pop();
        }
        owned
    }

    /// Number of Unicode scalar characters on 0-based `line_idx` excluding line breaks.
    pub fn line_len_chars(&self, line_idx: usize) -> usize {
        if line_idx >= self.rope.len_lines() {
            return 0;
        }
        let slice = self.rope.line(line_idx);
        let mut len = slice.len_chars();
        while len > 0 {
            let ch = slice.char(len - 1);
            if ch == '\n' || ch == '\r' {
                len -= 1;
            } else {
                break;
            }
        }
        len
    }

    /// Returns `(start_char, content_end_char)` for 0-based `line_idx` (excluding trailing `\n`).
    pub fn line_char_range(&self, line_idx: usize) -> (usize, usize) {
        let clamped = line_idx.min(self.line_count().saturating_sub(1));
        let start = self.rope.line_to_char(clamped);
        let len = self.line_len_chars(clamped);
        (start, start + len)
    }

    /// Returns `(start_char, full_end_char)` including trailing `\n` if present.
    pub fn line_full_char_range(&self, line_idx: usize) -> (usize, usize) {
        let clamped = line_idx.min(self.line_count().saturating_sub(1));
        let start = self.rope.line_to_char(clamped);
        let end = if clamped + 1 < self.rope.len_lines() {
            self.rope.line_to_char(clamped + 1)
        } else {
            self.rope.len_chars()
        };
        (start, end)
    }

    /// Converts a 1-based `EditorPosition` into a clamped char offset.
    pub fn pos_to_char(&self, pos: EditorPosition) -> usize {
        let line_idx = pos
            .line
            .saturating_sub(1)
            .min(self.line_count().saturating_sub(1));
        let (line_start, line_end) = self.line_char_range(line_idx);
        let col_offset = pos.column.saturating_sub(1);
        (line_start + col_offset).min(line_end)
    }

    /// Converts a char offset into a 1-based `EditorPosition`.
    pub fn char_to_pos(&self, char_idx: usize) -> EditorPosition {
        let clamped = char_idx.min(self.rope.len_chars());
        let line_idx = self.rope.char_to_line(clamped);
        let line_start = self.rope.line_to_char(line_idx);
        EditorPosition {
            line: line_idx + 1,
            column: clamped.saturating_sub(line_start) + 1,
        }
    }

    pub fn slice_chars(&self, start: usize, end: usize) -> String {
        let len = self.rope.len_chars();
        let a = start.min(len);
        let b = end.min(len);
        if a >= b {
            return String::new();
        }
        self.rope.slice(a..b).to_string()
    }

    pub fn break_undo_group(&mut self) {
        self.undo.break_group();
    }

    pub fn can_undo(&self) -> bool {
        self.undo.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.undo.can_redo()
    }

    pub fn undo_stack(&self) -> &UndoStack {
        &self.undo
    }

    /// Drains all incremental or reset mutation events accumulated since the last drain.
    pub fn drain_pending_changes(&mut self) -> Vec<DocumentMutationEvent> {
        std::mem::take(&mut self.pending_changes)
    }

    /// Returns whether any unconsumed mutation events are waiting to be flushed to LSP.
    pub fn has_pending_changes(&self) -> bool {
        !self.pending_changes.is_empty()
    }

    /// Clears accumulated mutation events (e.g. immediately after sending a fresh `didOpen`).
    pub fn clear_pending_changes(&mut self) {
        self.pending_changes.clear();
    }

    /// Returns up to `limit` most recent buffer edit history entries in chronological order.
    pub fn recent_edits(&self, limit: usize) -> Vec<RecentEditEntry> {
        if limit == 0 || self.recent_edits.is_empty() {
            return Vec::new();
        }
        let skip = self.recent_edits.len().saturating_sub(limit);
        self.recent_edits.iter().skip(skip).cloned().collect()
    }

    fn push_recent_edit(
        &mut self,
        version: u64,
        start_line: usize,
        end_line: usize,
        old_text: &str,
        new_text: &str,
    ) {
        let entry = RecentEditEntry {
            version,
            start_line: start_line.max(1),
            end_line: end_line.max(start_line.max(1)),
            old_text: truncate_utf8_bytes(old_text, MAX_RECENT_EDIT_SNIPPET_BYTES),
            new_text: truncate_utf8_bytes(new_text, MAX_RECENT_EDIT_SNIPPET_BYTES),
            timestamp_ms: now_millis(),
        };
        if self.recent_edits.len() >= MAX_RECENT_EDIT_HISTORY {
            self.recent_edits.pop_front();
        }
        self.recent_edits.push_back(entry);
    }

    /// Applies a single replacement `[start_char, end_char) -> replacement` and pushes to undo history.
    pub fn replace_range(
        &mut self,
        start_char: usize,
        end_char: usize,
        replacement: &str,
        coalesce: CoalesceKind,
    ) -> Vec<EditDelta> {
        self.apply_edits(
            vec![(start_char, end_char, replacement.to_owned())],
            coalesce,
        )
    }

    /// Applies a batch of non-overlapping edits `(start_char, end_char, replacement)` expressed in
    /// pre-edit coordinates, recording them as one atomic undo transaction.
    ///
    /// Returns sorted pre-edit deltas `(from_char, to_char, inserted_char_len)`.
    pub fn apply_edits(
        &mut self,
        mut edits: Vec<(usize, usize, String)>,
        coalesce: CoalesceKind,
    ) -> Vec<EditDelta> {
        if edits.is_empty() {
            return Vec::new();
        }

        let doc_len = self.rope.len_chars();
        for (start, end, text) in &mut edits {
            *start = (*start).min(doc_len);
            *end = (*end).clamp(*start, doc_len);
            if text.contains('\r') {
                *text = normalize_line_endings(text);
            }
        }
        edits.sort_by_key(|(start, end, _)| (*start, *end));

        // Coalesce/clamp overlapping ranges so back-to-front rope mutations can never
        // observe out-of-bounds indices.
        let mut normalized_edits: Vec<(usize, usize, String)> = Vec::with_capacity(edits.len());
        for (start, end, text) in edits {
            if let Some(prev) = normalized_edits.last_mut()
                && start < prev.1
            {
                prev.1 = prev.1.max(end);
                prev.2.push_str(&text);
            } else {
                normalized_edits.push((start, end, text));
            }
        }

        let mut deltas = Vec::with_capacity(normalized_edits.len());
        let mut recorded = Vec::with_capacity(normalized_edits.len());
        let mut incremental_changes = Vec::with_capacity(normalized_edits.len());

        // Apply back-to-front so earlier char indices remain valid during batch application.
        for (start, end, new_text) in normalized_edits.into_iter().rev() {
            incremental_changes.push(rope_change_record(&self.rope, start, end, new_text.clone()));
            let old_text = self.rope.slice(start..end).to_string();
            let inserted_chars = new_text.chars().count();
            if start < end {
                self.rope.remove(start..end);
            }
            if !new_text.is_empty() {
                self.rope.insert(start, &new_text);
            }
            deltas.push((start, end, inserted_chars));
            recorded.push(EditChange {
                start_char: start,
                end_char: end,
                old_text,
                new_text,
            });
        }

        deltas.reverse();
        recorded.reverse();

        if !incremental_changes.is_empty() {
            self.pending_changes
                .push(DocumentMutationEvent::Incremental {
                    changes: incremental_changes,
                });
        }

        let before_state_id = self.state_id;
        let after_state_id = self.mint_state_id();
        self.state_id = after_state_id;
        let next_revision = self.revision.saturating_add(1);
        for change in &recorded {
            let start_pos = self.char_to_pos(change.start_char);
            let edited_line_len = self.line_len_chars(start_pos.line.saturating_sub(1));
            self.cached_sampled_max_line_chars =
                self.cached_sampled_max_line_chars.max(edited_line_len);
            let added_lines = change.new_text.matches('\n').count();
            let removed_lines = change.old_text.matches('\n').count();
            let end_line = start_pos.line + added_lines.max(removed_lines);
            self.push_recent_edit(
                next_revision,
                start_pos.line,
                end_line,
                &change.old_text,
                &change.new_text,
            );
        }
        self.undo.push(EditTransaction {
            changes: recorded,
            compound_steps: Vec::new(),
            coalesce,
            before_state_id,
            after_state_id,
        });
        self.revision = next_revision;
        deltas
    }

    pub fn begin_undo_group(&mut self) {
        self.undo.begin_group();
    }

    pub fn end_undo_group(&mut self) {
        self.undo.end_group();
    }

    pub fn in_undo_group(&self) -> bool {
        self.undo.in_group()
    }

    fn apply_undo_transaction_steps(
        &mut self,
        tx: &EditTransaction,
        deltas_out: &mut Vec<EditDelta>,
        incremental_out: &mut Vec<DocumentChangeRecord>,
        rev: u64,
    ) {
        if !tx.compound_steps.is_empty() {
            for step in tx.compound_steps.iter().rev() {
                self.apply_undo_transaction_steps(step, deltas_out, incremental_out, rev);
            }
            return;
        }

        let mut step_deltas = Vec::with_capacity(tx.changes.len());
        let mut shift: isize = 0;
        let mut reverse_ops = Vec::with_capacity(tx.changes.len());
        for change in &tx.changes {
            let cur_start = (change.start_char as isize + shift).max(0) as usize;
            let new_len = change.new_text.chars().count();
            let old_len = change.old_text.chars().count();
            let cur_end = (cur_start + new_len).min(self.rope.len_chars());
            reverse_ops.push((cur_start, cur_end, change.old_text.clone(), old_len));
            shift += new_len as isize - old_len as isize;
        }

        for (start, end, restore_text, restore_len) in reverse_ops.into_iter().rev() {
            incremental_out.push(rope_change_record(
                &self.rope,
                start,
                end,
                restore_text.clone(),
            ));
            if start < end {
                self.rope.remove(start..end);
            }
            if !restore_text.is_empty() {
                self.rope.insert(start, &restore_text);
            }
            step_deltas.push((start, end, restore_len));
        }
        step_deltas.reverse();
        deltas_out.extend(step_deltas);

        for change in &tx.changes {
            let start_pos = self.char_to_pos(change.start_char.min(self.rope.len_chars()));
            let edited_line_len = self.line_len_chars(start_pos.line.saturating_sub(1));
            self.cached_sampled_max_line_chars =
                self.cached_sampled_max_line_chars.max(edited_line_len);
            let span = change
                .old_text
                .matches('\n')
                .count()
                .max(change.new_text.matches('\n').count());
            self.push_recent_edit(
                rev,
                start_pos.line,
                start_pos.line + span,
                &change.new_text,
                &change.old_text,
            );
        }
    }

    fn apply_redo_transaction_steps(
        &mut self,
        tx: &EditTransaction,
        deltas_out: &mut Vec<EditDelta>,
        incremental_out: &mut Vec<DocumentChangeRecord>,
        rev: u64,
    ) {
        if !tx.compound_steps.is_empty() {
            for step in &tx.compound_steps {
                self.apply_redo_transaction_steps(step, deltas_out, incremental_out, rev);
            }
            return;
        }

        let mut step_deltas = Vec::with_capacity(tx.changes.len());
        for change in tx.changes.iter().rev() {
            let start = change.start_char.min(self.rope.len_chars());
            let end = change.end_char.clamp(start, self.rope.len_chars());
            let new_len = change.new_text.chars().count();
            incremental_out.push(rope_change_record(
                &self.rope,
                start,
                end,
                change.new_text.clone(),
            ));
            if start < end {
                self.rope.remove(start..end);
            }
            if !change.new_text.is_empty() {
                self.rope.insert(start, &change.new_text);
            }
            step_deltas.push((start, end, new_len));
        }
        step_deltas.reverse();
        deltas_out.extend(step_deltas);

        for change in &tx.changes {
            let start_pos = self.char_to_pos(change.start_char.min(self.rope.len_chars()));
            let edited_line_len = self.line_len_chars(start_pos.line.saturating_sub(1));
            self.cached_sampled_max_line_chars =
                self.cached_sampled_max_line_chars.max(edited_line_len);
            let span = change
                .old_text
                .matches('\n')
                .count()
                .max(change.new_text.matches('\n').count());
            self.push_recent_edit(
                rev,
                start_pos.line,
                start_pos.line + span,
                &change.old_text,
                &change.new_text,
            );
        }
    }

    /// Undoes the latest transaction and returns sorted edit deltas applied during undo.
    pub fn undo(&mut self) -> Option<Vec<EditDelta>> {
        let tx = self.undo.pop_undo()?;
        let mut deltas = Vec::new();
        let mut incremental_changes = Vec::new();
        let rev = self.revision.saturating_add(1);
        self.apply_undo_transaction_steps(&tx, &mut deltas, &mut incremental_changes, rev);

        if !incremental_changes.is_empty() {
            self.pending_changes
                .push(DocumentMutationEvent::Incremental {
                    changes: incremental_changes,
                });
        }
        self.state_id = tx.before_state_id;
        self.revision = rev;
        Some(deltas)
    }

    /// Redoes the latest undone transaction and returns sorted edit deltas applied during redo.
    pub fn redo(&mut self) -> Option<Vec<EditDelta>> {
        let tx = self.undo.pop_redo()?;
        let mut deltas = Vec::new();
        let mut incremental_changes = Vec::new();
        let rev = self.revision.saturating_add(1);
        self.apply_redo_transaction_steps(&tx, &mut deltas, &mut incremental_changes, rev);

        if !incremental_changes.is_empty() {
            self.pending_changes
                .push(DocumentMutationEvent::Incremental {
                    changes: incremental_changes,
                });
        }
        self.state_id = tx.after_state_id;
        self.revision = rev;
        Some(deltas)
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn detects_bom_and_roundtrips_encodings_and_line_endings() {
        let dir = TempDir::new().expect("temp dir");

        // UTF-8 BOM + CRLF
        let utf8_bom_path = dir.path().join("bom.txt");
        let bom_bytes = encode_text("hello\nworld", EncodingKind::Utf8Bom, LineEnding::Crlf);
        fs::write(&utf8_bom_path, &bom_bytes).expect("write bom");

        let mut doc = Document::open_file(&utf8_bom_path, None).expect("open utf8 bom");
        assert_eq!(doc.encoding(), EncodingKind::Utf8Bom);
        assert_eq!(doc.line_ending(), LineEnding::Crlf);
        assert_eq!(doc.text(), "hello\nworld");
        assert!(!doc.is_dirty());

        // Edit and atomic save preserves BOM + CRLF
        doc.replace_range(5, 5, "!", CoalesceKind::Insert);
        assert!(doc.is_dirty());
        doc.atomic_save(None).expect("atomic save");
        assert!(!doc.is_dirty());
        let saved = fs::read(&utf8_bom_path).expect("read saved");
        assert!(saved.starts_with(&[0xEF, 0xBB, 0xBF]));
        assert!(saved.windows(2).any(|w| w == b"\r\n"));

        // UTF-16 LE BOM
        let utf16_path = dir.path().join("utf16le.txt");
        let u16_bytes = encode_text("cafe\u{00E9}\nrust", EncodingKind::Utf16Le, LineEnding::Lf);
        fs::write(&utf16_path, &u16_bytes).expect("write utf16le");
        let u16_doc = Document::open_file(&utf16_path, None).expect("open utf16le");
        assert_eq!(u16_doc.encoding(), EncodingKind::Utf16Le);
        assert_eq!(u16_doc.text(), "cafe\u{00E9}\nrust");

        // UTF-16 BE BOM
        let utf16be_path = dir.path().join("utf16be.txt");
        let u16be_bytes = encode_text("alpha\nbeta", EncodingKind::Utf16Be, LineEnding::Cr);
        fs::write(&utf16be_path, &u16be_bytes).expect("write utf16be");
        let u16be_doc = Document::open_file(&utf16be_path, None).expect("open utf16be");
        assert_eq!(u16be_doc.encoding(), EncodingKind::Utf16Be);
        assert_eq!(u16be_doc.line_ending(), LineEnding::Cr);
        assert_eq!(u16be_doc.text(), "alpha\nbeta");
    }

    #[test]
    fn open_file_honours_cancellation_token() {
        let dir = TempDir::new().expect("temp dir");
        let path = dir.path().join("cancel.txt");
        fs::write(&path, "content").expect("write");

        let cancel = AtomicBool::new(true);
        let err = Document::open_file(&path, Some(&cancel)).expect_err("should cancel");
        assert_eq!(err.code, DcErrorCode::Cancelled);
    }

    #[test]
    fn undo_redo_coalesces_sequential_typing_and_supports_group_break() {
        let mut doc = Document::from_text("");
        doc.replace_range(0, 0, "a", CoalesceKind::Insert);
        doc.replace_range(1, 1, "b", CoalesceKind::Insert);
        doc.replace_range(2, 2, "c", CoalesceKind::Insert);
        assert_eq!(doc.text(), "abc");
        assert_eq!(doc.undo_stack().undo_len(), 1);

        doc.break_undo_group();
        doc.replace_range(3, 3, "d", CoalesceKind::Insert);
        assert_eq!(doc.text(), "abcd");
        assert_eq!(doc.undo_stack().undo_len(), 2);

        doc.undo();
        assert_eq!(doc.text(), "abc");
        doc.undo();
        assert_eq!(doc.text(), "");
        doc.redo();
        assert_eq!(doc.text(), "abc");
        doc.redo();
        assert_eq!(doc.text(), "abcd");
    }

    #[test]
    fn undo_to_saved_state_clears_dirty_and_overlapping_edits_do_not_panic() {
        let dir = TempDir::new().expect("temp dir");
        let path = dir.path().join("clean.txt");
        fs::write(&path, "hello world").expect("write file");

        let mut doc = Document::open_file(&path, None).expect("open");
        assert!(!doc.is_dirty());

        doc.replace_range(5, 5, "!", CoalesceKind::Insert);
        assert!(doc.is_dirty());
        doc.undo();
        assert!(!doc.is_dirty());
        doc.redo();
        assert!(doc.is_dirty());

        doc.atomic_save(None).expect("save");
        assert!(!doc.is_dirty());
        doc.replace_range(6, 6, "?", CoalesceKind::Insert);
        assert!(doc.is_dirty());
        doc.undo();
        assert!(!doc.is_dirty());

        // Overlapping ranges must coalesce safely without panicking.
        doc.apply_edits(
            vec![
                (0, 6, "AA".to_string()),
                (3, 9, "BB".to_string()),
                (1, 4, "CC".to_string()),
            ],
            CoalesceKind::None,
        );
        assert!(doc.text().starts_with("AACCBB"));
    }

    #[test]
    fn streams_multi_chunk_crlf_and_extended_encodings_via_rope_builder() {
        let dir = TempDir::new().expect("temp dir");

        // Place '\r' at byte 65535 and '\n' at byte 65536 across the 64 KiB chunk boundary
        let mut raw = vec![b'a'; STREAM_CHUNK_BYTES - 1];
        raw.extend_from_slice(b"\r\nsecond-line\r\n");
        let crlf_path = dir.path().join("chunk-boundary.txt");
        fs::write(&crlf_path, &raw).expect("write");

        let doc = Document::open_file(&crlf_path, None).expect("stream open");
        assert_eq!(doc.line_ending(), LineEnding::Crlf);
        assert_eq!(doc.line_count(), 3);
        assert_eq!(doc.line_len_chars(0), STREAM_CHUNK_BYTES - 1);
        assert_eq!(doc.line_text(1), "second-line");

        // Shift-JIS roundtrip & reopen_with_encoding
        let sjis_path = dir.path().join("japanese.txt");
        let sjis_bytes = encode_text(
            "日本語テスト\nline2",
            EncodingKind::ShiftJis,
            LineEnding::Lf,
        );
        fs::write(&sjis_path, &sjis_bytes).expect("write sjis");
        let mut sjis_doc =
            Document::open_file_with_encoding(&sjis_path, EncodingKind::ShiftJis, None)
                .expect("open sjis");
        assert_eq!(sjis_doc.encoding(), EncodingKind::ShiftJis);
        assert_eq!(sjis_doc.text(), "日本語テスト\nline2");

        // EUC-KR & GB18030 save + reopen
        let euckr_path = dir.path().join("korean.txt");
        let euckr_bytes = encode_text("한국어", EncodingKind::EucKr, LineEnding::Lf);
        fs::write(&euckr_path, &euckr_bytes).expect("write euckr");
        let euckr_doc = Document::open_file_with_encoding(&euckr_path, EncodingKind::EucKr, None)
            .expect("open euckr");
        assert_eq!(euckr_doc.text(), "한국어");

        let gb_path = dir.path().join("chinese.txt");
        let gb_bytes = encode_text("中文测试", EncodingKind::Gb18030, LineEnding::Lf);
        fs::write(&gb_path, &gb_bytes).expect("write gb18030");
        let gb_doc = Document::open_file_with_encoding(&gb_path, EncodingKind::Gb18030, None)
            .expect("open gb18030");
        assert_eq!(gb_doc.text(), "中文测试");

        // Reopen existing doc with explicit encoding resets dirty and re-decodes disk bytes
        sjis_doc.replace_range(0, 0, "dirty", CoalesceKind::Insert);
        assert!(sjis_doc.is_dirty());
        sjis_doc
            .reopen_with_encoding(EncodingKind::ShiftJis)
            .expect("reopen");
        assert!(!sjis_doc.is_dirty());
        assert_eq!(sjis_doc.text(), "日本語テスト\nline2");
    }

    #[test]
    fn coalesces_typing_by_word_boundaries() {
        let mut doc = Document::from_text("");
        for (idx, ch) in "hello world".chars().enumerate() {
            doc.replace_range(idx, idx, &ch.to_string(), CoalesceKind::Insert);
        }
        assert_eq!(doc.text(), "hello world");
        // "hello" | " " | "world" -> 3 undo groups instead of 11 single-char steps
        assert_eq!(doc.undo_stack().undo_len(), 3);
        doc.undo();
        assert_eq!(doc.text(), "hello ");
        doc.undo();
        assert_eq!(doc.text(), "hello");
        doc.undo();
        assert_eq!(doc.text(), "");
    }
}
