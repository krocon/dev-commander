//! Inputs of `Compare with Clipboard` (Prompt 036): an atomic snapshot of the editor side and the
//! classification of clipboard text, both bounded before any text crosses IPC.
//!
//! Editor side: the primary selection of a view when it is not empty, otherwise the whole
//! document, taken under the buffer lock together with its range, line ending and revision.
//! The rope is LF-normalized; the snapshot re-applies the document's own line ending so the
//! compared text is the text as it is stored on disk.
//!
//! Limits ([`MAX_COMPARE_TEXT_BYTES`], [`MAX_COMPARE_LINES`]) were measured against the
//! `dc-diff` engine (see `prompts/036-...design.md`, E8): its run time grows quadratically with
//! the number of lines of one large changed block, so both bytes and lines are bounded.

use std::collections::BTreeMap;

use crate::document::{Document, EditorPosition, LineEnding};
use crate::session::{EditorSession, EditorSessionStore};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};

/// Largest text (UTF-8 bytes, with the side's own line endings) one side of a clipboard
/// comparison may have.
pub const MAX_COMPARE_TEXT_BYTES: u64 = 1024 * 1024;

/// Largest number of lines one side of a clipboard comparison may have.
pub const MAX_COMPARE_LINES: u32 = 20_000;

/// Line ending found in one side of a comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum CompareEol {
    Lf,
    Crlf,
    Cr,
    /// More than one kind of line ending (only possible for clipboard text).
    Mixed,
    /// The text has no line break at all.
    None,
}

impl From<LineEnding> for CompareEol {
    fn from(value: LineEnding) -> Self {
        match value {
            LineEnding::Lf => Self::Lf,
            LineEnding::Crlf => Self::Crlf,
            LineEnding::Cr => Self::Cr,
        }
    }
}

/// Which side of a comparison a limit error refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareSide {
    Editor,
    Clipboard,
}

impl CompareSide {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Editor => "editor",
            Self::Clipboard => "clipboard",
        }
    }
}

/// Atomic snapshot of the editor side of `Compare with Clipboard`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CompareSource {
    /// Selected text (or whole document) with the document's line ending.
    pub text: String,
    /// `true` when no (primary) selection existed and the whole document was taken.
    pub whole_document: bool,
    /// Start of the compared range (1-based, columns in Unicode scalar values).
    pub start: EditorPosition,
    /// End of the compared range (exclusive, same units as `start`).
    pub end: EditorPosition,
    /// 1-based document line of the first compared line.
    pub start_line: u32,
    /// Number of lines of `text` (a trailing line break opens no extra line; empty text: 0).
    pub line_count: u32,
    /// UTF-8 length of `text`.
    pub byte_len: u64,
    pub eol: CompareEol,
    /// `Document::revision()` at snapshot time (base for applying changes later, Prompt 037).
    pub revision: u64,
}

/// Content of the system clipboard as read for a comparison.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ClipboardText {
    Text {
        text: String,
        byte_len: u64,
        line_count: u32,
        eol: CompareEol,
    },
    /// The clipboard holds no text (empty, an image, files, ...).
    Empty,
    /// The clipboard could not be read; `reason` never contains clipboard content.
    Unavailable { reason: String },
}

/// Rejects a side above [`MAX_COMPARE_TEXT_BYTES`] or [`MAX_COMPARE_LINES`] with a localized
/// error (`errors.compare.tooLarge` / `errors.compare.tooManyLines`).
pub fn check_compare_text_limits(
    side: CompareSide,
    byte_len: u64,
    line_count: u64,
) -> DcResult<()> {
    if byte_len > MAX_COMPARE_TEXT_BYTES {
        let mut params = BTreeMap::new();
        params.insert("size".to_string(), byte_len.to_string());
        params.insert("limit".to_string(), MAX_COMPARE_TEXT_BYTES.to_string());
        params.insert("side".to_string(), side.as_str().to_string());
        return Err(DcError::localized(
            DcErrorCode::InvalidInput,
            "errors.compare.tooLarge",
            params,
            format!(
                "The {} text is too large to compare ({byte_len} bytes, limit {MAX_COMPARE_TEXT_BYTES} bytes).",
                side.as_str()
            ),
        ));
    }
    if line_count > u64::from(MAX_COMPARE_LINES) {
        let mut params = BTreeMap::new();
        params.insert("lines".to_string(), line_count.to_string());
        params.insert("limit".to_string(), MAX_COMPARE_LINES.to_string());
        params.insert("side".to_string(), side.as_str().to_string());
        return Err(DcError::localized(
            DcErrorCode::InvalidInput,
            "errors.compare.tooManyLines",
            params,
            format!(
                "The {} text has too many lines to compare ({line_count} lines, limit {MAX_COMPARE_LINES}).",
                side.as_str()
            ),
        ));
    }
    Ok(())
}

/// Line ending(s) used in `text` (`\r\n`, lone `\n`, lone `\r`).
pub fn detect_compare_eol(text: &str) -> CompareEol {
    let stats = line_break_stats(text);
    match (stats.crlf > 0, stats.lf > 0, stats.cr > 0) {
        (false, false, false) => CompareEol::None,
        (true, false, false) => CompareEol::Crlf,
        (false, true, false) => CompareEol::Lf,
        (false, false, true) => CompareEol::Cr,
        _ => CompareEol::Mixed,
    }
}

/// Number of lines of `text` for any line ending; a trailing break opens no extra line.
pub fn count_compare_lines(text: &str) -> u64 {
    if text.is_empty() {
        return 0;
    }
    let stats = line_break_stats(text);
    let breaks = stats.crlf + stats.lf + stats.cr;
    let trailing = u64::from(text.ends_with('\n') || text.ends_with('\r'));
    breaks + 1 - trailing
}

#[derive(Default)]
struct LineBreakStats {
    crlf: u64,
    lf: u64,
    cr: u64,
}

fn line_break_stats(text: &str) -> LineBreakStats {
    let mut stats = LineBreakStats::default();
    let mut bytes = text.as_bytes().iter().peekable();
    while let Some(&b) = bytes.next() {
        match b {
            b'\r' if bytes.peek() == Some(&&b'\n') => {
                bytes.next();
                stats.crlf += 1;
            }
            b'\r' => stats.cr += 1,
            b'\n' => stats.lf += 1,
            _ => {}
        }
    }
    stats
}

/// Classifies clipboard text read by the host and enforces the limits **before** the text is
/// handed to the WebView. An empty string counts as "no text".
pub fn classify_clipboard_text(text: String) -> DcResult<ClipboardText> {
    if text.is_empty() {
        return Ok(ClipboardText::Empty);
    }
    let byte_len = text.len() as u64;
    let lines = count_compare_lines(&text);
    check_compare_text_limits(CompareSide::Clipboard, byte_len, lines)?;
    let eol = detect_compare_eol(&text);
    Ok(ClipboardText::Text {
        text,
        byte_len,
        line_count: u32::try_from(lines).unwrap_or(u32::MAX),
        eol,
    })
}

/// Size of a char range of the (LF-normalized) rope, measured in O(log n) without building a string.
struct RangeMetrics {
    raw_bytes: u64,
    newlines: u64,
    ends_with_newline: bool,
}

fn range_metrics(document: &Document, start: usize, end: usize) -> RangeMetrics {
    let rope = document.rope();
    let raw_bytes = (rope.char_to_byte(end) - rope.char_to_byte(start)) as u64;
    // O(log n): the rope is LF-normalized on load and ropey counts only LF/CR/CRLF breaks
    // (`cr_lines` feature), so the line index difference is the number of `\n` in the range.
    let newlines = (rope.char_to_line(end) - rope.char_to_line(start)) as u64;
    let ends_with_newline = end > start && rope.char(end - 1) == '\n';
    RangeMetrics {
        raw_bytes,
        newlines,
        ends_with_newline,
    }
}

impl EditorSession {
    /// Snapshot of the editor side of `Compare with Clipboard` for the current view (call it
    /// inside [`EditorSession::with_view`] for the secondary pane).
    ///
    /// The primary selection counts (`primary_caret()`); when it is empty the whole document is
    /// taken, even if a secondary caret has a selection. Limits are checked on rope metrics
    /// before the text is materialized.
    pub fn compare_source(&self) -> DcResult<CompareSource> {
        let document = &self.document;
        let primary = self.primary_caret();
        let (start, end, whole_document) = if primary.is_empty() {
            (0, document.len_chars(), true)
        } else {
            let (from, to) = primary.char_range(document);
            (from, to, false)
        };
        let metrics = range_metrics(document, start, end);
        let line_ending = document.line_ending();
        let extra_per_break = line_ending.as_str().len() as u64 - 1;
        let byte_len = metrics.raw_bytes + metrics.newlines * extra_per_break;
        let line_count = if end == start {
            0
        } else {
            metrics.newlines + 1 - u64::from(metrics.ends_with_newline)
        };
        check_compare_text_limits(CompareSide::Editor, byte_len, line_count)?;

        let raw = document.rope().slice(start..end).to_string();
        let text = match line_ending {
            LineEnding::Lf => raw,
            other => raw.replace('\n', other.as_str()),
        };
        let start_pos = document.char_to_pos(start);
        let eol = if metrics.newlines == 0 {
            CompareEol::None
        } else {
            CompareEol::from(line_ending)
        };
        Ok(CompareSource {
            text,
            whole_document,
            start: start_pos,
            end: document.char_to_pos(end),
            start_line: u32::try_from(start_pos.line).unwrap_or(u32::MAX),
            line_count: u32::try_from(line_count).unwrap_or(u32::MAX),
            byte_len,
            eol,
            revision: document.revision(),
        })
    }
}

impl EditorSessionStore {
    /// [`EditorSession::compare_source`] of `buffer_id` in `view_id` under the session lock;
    /// shared by the IDE and the standalone bridge command. Unknown buffers fail with `NotFound`.
    pub fn compare_source(
        &self,
        buffer_id: &str,
        view_id: Option<&str>,
    ) -> DcResult<CompareSource> {
        self.with_session(buffer_id, |session| {
            session.with_view(view_id, |view| view.compare_source())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(line: usize, column: usize) -> EditorPosition {
        EditorPosition::new(line, column)
    }

    fn key(err: &DcError) -> Option<&str> {
        err.message_key.as_deref()
    }

    #[test]
    fn forward_selection_mid_line_is_exact() {
        let mut s = EditorSession::from_text("alpha beta\ngamma delta\n");
        s.set_selection(pos(1, 7), pos(2, 6));
        let src = s.compare_source().expect("snapshot");
        assert_eq!(src.text, "beta\ngamma");
        assert!(!src.whole_document);
        assert_eq!(src.start, pos(1, 7));
        assert_eq!(src.end, pos(2, 6));
        assert_eq!(src.start_line, 1);
        assert_eq!(src.line_count, 2);
        assert_eq!(src.byte_len, 10);
        assert_eq!(src.eol, CompareEol::Lf);
    }

    #[test]
    fn backward_selection_is_ordered() {
        let mut s = EditorSession::from_text("one\ntwo\nthree\nfour\n");
        s.set_selection(pos(4, 3), pos(2, 2));
        let src = s.compare_source().expect("snapshot");
        assert_eq!(src.text, "wo\nthree\nfo");
        assert_eq!(src.start, pos(2, 2));
        assert_eq!(src.end, pos(4, 3));
        assert_eq!(src.start_line, 2);
        assert_eq!(src.line_count, 3);
    }

    #[test]
    fn selection_across_the_line_end_counts_no_extra_line() {
        let mut s = EditorSession::from_text("a\nb\nc\n");
        s.set_selection(pos(2, 1), pos(3, 1));
        let src = s.compare_source().expect("snapshot");
        assert_eq!(src.text, "b\n");
        assert_eq!(src.line_count, 1);
        assert_eq!(src.start_line, 2);
        assert_eq!(src.eol, CompareEol::Lf);
    }

    #[test]
    fn multibyte_selection_uses_scalar_columns_and_utf8_bytes() {
        let mut s = EditorSession::from_text("x \u{e4}\u{f6}\u{fc} \u{1f600} \u{6f22}\u{5b57} y");
        // Columns count Unicode scalars: "x äöü 😀 漢字 y" -> select "öü 😀 漢".
        s.set_selection(pos(1, 4), pos(1, 10));
        let src = s.compare_source().expect("snapshot");
        assert_eq!(src.text, "\u{f6}\u{fc} \u{1f600} \u{6f22}");
        assert_eq!(src.byte_len, src.text.len() as u64);
        assert_eq!(src.byte_len, 2 + 2 + 1 + 4 + 1 + 3);
        assert_eq!(src.end, pos(1, 10));
        assert_eq!(src.eol, CompareEol::None);
        assert_eq!(src.line_count, 1);
    }

    #[test]
    fn empty_selection_takes_the_whole_document() {
        let mut s = EditorSession::from_text("first\nsecond\nthird");
        s.set_selection(pos(2, 3), pos(2, 3));
        let src = s.compare_source().expect("snapshot");
        assert!(src.whole_document);
        assert_eq!(src.text, "first\nsecond\nthird");
        assert_eq!(src.start, pos(1, 1));
        assert_eq!(src.end, pos(3, 6));
        assert_eq!(src.start_line, 1);
        assert_eq!(src.line_count, 3);
    }

    #[test]
    fn primary_selection_wins_over_secondary_carets() {
        let mut s = EditorSession::from_text("aaa\nbbb\nccc\n");
        // Primary (first) caret empty, secondary caret selects: the whole document counts.
        s.set_selection(pos(2, 1), pos(2, 4));
        s.add_caret(pos(1, 1));
        let src = s.compare_source().expect("snapshot");
        assert!(src.whole_document, "empty primary caret -> whole document");

        // Primary caret selects, a secondary caret exists: only the primary selection counts.
        let mut s = EditorSession::from_text("aaa\nbbb\nccc\n");
        s.set_selection(pos(1, 1), pos(1, 3));
        s.add_caret(pos(3, 2));
        let src = s.compare_source().expect("snapshot");
        assert!(!src.whole_document);
        assert_eq!(src.text, "aa");
    }

    #[test]
    fn secondary_view_has_its_own_selection() {
        let mut s = EditorSession::from_text("left\nright\n");
        s.set_selection(pos(1, 1), pos(1, 5));
        let src = s
            .with_view(Some("secondary"), |view| view.compare_source())
            .expect("snapshot");
        assert!(src.whole_document, "secondary pane has no selection");
        let primary = s.compare_source().expect("snapshot");
        assert_eq!(primary.text, "left");
    }

    #[test]
    fn empty_document_has_no_lines() {
        let s = EditorSession::from_text("");
        let src = s.compare_source().expect("snapshot");
        assert!(src.whole_document);
        assert_eq!(src.text, "");
        assert_eq!(src.line_count, 0);
        assert_eq!(src.byte_len, 0);
        assert_eq!(src.eol, CompareEol::None);
        assert_eq!(src.start_line, 1);
    }

    #[test]
    fn crlf_and_cr_documents_keep_their_line_ending() {
        let s = EditorSession::from_text("one\r\ntwo\r\nthree\r\n");
        let src = s.compare_source().expect("snapshot");
        assert_eq!(src.text, "one\r\ntwo\r\nthree\r\n");
        assert_eq!(src.eol, CompareEol::Crlf);
        assert_eq!(src.byte_len, src.text.len() as u64);
        assert_eq!(src.line_count, 3);

        let s = EditorSession::from_text("one\rtwo\r");
        let src = s.compare_source().expect("snapshot");
        assert_eq!(src.text, "one\rtwo\r");
        assert_eq!(src.eol, CompareEol::Cr);
        assert_eq!(src.line_count, 2);

        let mut s = EditorSession::from_text("one\r\ntwo\r\n");
        s.set_selection(pos(1, 2), pos(1, 4));
        let src = s.compare_source().expect("snapshot");
        assert_eq!(src.text, "ne");
        assert_eq!(src.eol, CompareEol::None);
    }

    #[test]
    fn revision_changes_after_an_edit() {
        let mut s = EditorSession::from_text("abc");
        let before = s.compare_source().expect("snapshot").revision;
        s.set_selection(pos(1, 4), pos(1, 4));
        s.insert_text("d");
        let after = s.compare_source().expect("snapshot");
        assert_ne!(before, after.revision);
        assert_eq!(after.text, "abcd");
    }

    #[test]
    fn range_above_the_byte_limit_is_rejected_before_materializing() {
        // 64 MiB document: the rejection must come from rope metrics, not from a copied string.
        let line = "x".repeat(1023) + "\n";
        let big = line.repeat(64 * 1024);
        let s = EditorSession::from_text(&big);
        let started = std::time::Instant::now();
        let err = s.compare_source().expect_err("too large");
        assert!(
            started.elapsed() < std::time::Duration::from_millis(500),
            "limit check must not copy the document"
        );
        assert_eq!(err.code, DcErrorCode::InvalidInput);
        assert_eq!(key(&err), Some("errors.compare.tooLarge"));
        assert_eq!(err.params.get("size"), Some(&big.len().to_string()));
        assert_eq!(
            err.params.get("limit"),
            Some(&MAX_COMPARE_TEXT_BYTES.to_string())
        );
        assert_eq!(err.params.get("side").map(String::as_str), Some("editor"));
    }

    #[test]
    fn crlf_bytes_count_toward_the_limit() {
        // LF text exactly at the limit grows above it with CRLF line endings.
        let lines = 1024usize;
        let body = "y".repeat(1023);
        let lf_doc = format!("{body}\n").repeat(lines);
        assert_eq!(lf_doc.len() as u64, MAX_COMPARE_TEXT_BYTES);
        assert!(EditorSession::from_text(&lf_doc).compare_source().is_ok());
        let crlf_doc = lf_doc.replace('\n', "\r\n");
        let err = EditorSession::from_text(&crlf_doc)
            .compare_source()
            .expect_err("CRLF exceeds the limit");
        assert_eq!(key(&err), Some("errors.compare.tooLarge"));
    }

    #[test]
    fn too_many_lines_are_rejected() {
        let doc = "a\n".repeat(MAX_COMPARE_LINES as usize + 1);
        let err = EditorSession::from_text(&doc)
            .compare_source()
            .expect_err("too many lines");
        assert_eq!(key(&err), Some("errors.compare.tooManyLines"));
        assert_eq!(
            err.params.get("lines"),
            Some(&(MAX_COMPARE_LINES + 1).to_string())
        );
        let at_limit = "a\n".repeat(MAX_COMPARE_LINES as usize);
        assert!(EditorSession::from_text(&at_limit).compare_source().is_ok());
    }

    #[test]
    fn small_selection_of_a_huge_document_works() {
        let doc = "z\n".repeat(MAX_COMPARE_LINES as usize * 3);
        let mut s = EditorSession::from_text(&doc);
        s.set_selection(pos(30_001, 1), pos(30_003, 1));
        let src = s.compare_source().expect("selection below the limit");
        assert_eq!(src.text, "z\nz\n");
        assert_eq!(src.start_line, 30_001);
    }

    #[test]
    fn store_snapshot_reports_unknown_buffers() {
        let store = EditorSessionStore::new();
        let err = store
            .compare_source("missing", None)
            .expect_err("unknown buffer");
        assert_eq!(err.code, DcErrorCode::NotFound);
        let mut session = EditorSession::from_text("abc\ndef\n");
        session.set_selection(pos(2, 1), pos(2, 4));
        store.insert("buf-1".into(), session).expect("insert");
        let src = store
            .compare_source("buf-1", Some("primary"))
            .expect("snapshot");
        assert_eq!(src.text, "def");
        assert_eq!(src.start_line, 2);
    }

    #[test]
    fn detects_every_line_ending_kind() {
        assert_eq!(detect_compare_eol(""), CompareEol::None);
        assert_eq!(detect_compare_eol("abc"), CompareEol::None);
        assert_eq!(detect_compare_eol("a\nb\n"), CompareEol::Lf);
        assert_eq!(detect_compare_eol("a\r\nb\r\n"), CompareEol::Crlf);
        assert_eq!(detect_compare_eol("a\rb"), CompareEol::Cr);
        assert_eq!(detect_compare_eol("a\r\nb\nc"), CompareEol::Mixed);
        assert_eq!(detect_compare_eol("a\rb\n"), CompareEol::Mixed);
    }

    #[test]
    fn counts_lines_for_every_line_ending_kind() {
        assert_eq!(count_compare_lines(""), 0);
        assert_eq!(count_compare_lines("a"), 1);
        assert_eq!(count_compare_lines("a\n"), 1);
        assert_eq!(count_compare_lines("a\r\nb"), 2);
        assert_eq!(count_compare_lines("a\rb\r"), 2);
        assert_eq!(count_compare_lines("\n\n"), 2);
    }

    #[test]
    fn classifies_clipboard_text() {
        assert_eq!(
            classify_clipboard_text(String::new()).expect("empty"),
            ClipboardText::Empty
        );
        let text = classify_clipboard_text("x\r\ny\r\n".into()).expect("text");
        assert_eq!(
            text,
            ClipboardText::Text {
                text: "x\r\ny\r\n".into(),
                byte_len: 6,
                line_count: 2,
                eol: CompareEol::Crlf,
            }
        );
    }

    #[test]
    fn clipboard_limits_count_utf8_bytes_and_lines() {
        let too_large = "\u{e4}".repeat(MAX_COMPARE_TEXT_BYTES as usize / 2 + 1);
        let err = classify_clipboard_text(too_large).expect_err("too large");
        assert_eq!(key(&err), Some("errors.compare.tooLarge"));
        assert_eq!(
            err.params.get("side").map(String::as_str),
            Some("clipboard")
        );

        let too_many = "l\r\n".repeat(MAX_COMPARE_LINES as usize + 1);
        let err = classify_clipboard_text(too_many).expect_err("too many lines");
        assert_eq!(key(&err), Some("errors.compare.tooManyLines"));

        let at_limit = "a".repeat(MAX_COMPARE_TEXT_BYTES as usize);
        assert!(matches!(
            classify_clipboard_text(at_limit),
            Ok(ClipboardText::Text { .. })
        ));
    }

    #[test]
    fn serializes_with_camel_case_and_kind_tag() {
        let json = serde_json::to_value(ClipboardText::Unavailable {
            reason: "busy".into(),
        })
        .expect("json");
        assert_eq!(
            json,
            serde_json::json!({ "kind": "unavailable", "reason": "busy" })
        );
        let json = serde_json::to_value(ClipboardText::Text {
            text: "a".into(),
            byte_len: 1,
            line_count: 1,
            eol: CompareEol::None,
        })
        .expect("json");
        assert_eq!(json["byteLen"], 1);
        assert_eq!(json["lineCount"], 1);
        assert_eq!(json["eol"], "none");
    }
}
