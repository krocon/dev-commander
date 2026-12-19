//! Inputs of `Compare with Clipboard` (Prompt 036): an atomic snapshot of the editor side and the
//! classification of clipboard text, both bounded before any text crosses IPC.
//!
//! Editor side: exactly what Cmd/Ctrl+C copies from the selection(s) of a view (every caret's
//! segment joined with line breaks, block selection included), otherwise the whole document, taken under the buffer lock together with range,
//! line ending and revision.
//! The rope is LF-normalized; the snapshot re-applies the document's own line ending so the
//! compared text is the text as it is stored on disk.
//!
//! Limits ([`MAX_COMPARE_TEXT_BYTES`], [`MAX_COMPARE_LINES`]) were measured against the
//! `dc-diff` engine (see `prompts/036-...design.md`, E8): its run time grows quadratically with
//! the number of lines of one large changed block, so both bytes and lines are bounded.

use std::collections::BTreeMap;

use crate::document::{Document, EditorPosition, LineEnding};
use crate::read_only_encoding::ReadOnlyReason;
#[cfg(test)]
use crate::session::Caret;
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

const fn default_true() -> bool {
    true
}

/// Atomic snapshot of the editor side of `Compare with Clipboard`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CompareSource {
    /// Selected text (or whole document) with the document's line ending.
    pub text: String,
    /// `true` when no caret had a selection and the whole document was taken.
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
    /// The file mixed line endings when it was loaded; the editor normalized them to `eol`.
    pub mixed_eol_on_load: bool,
    /// `true` when the compared lines are consecutive document lines, so the dialog can number
    /// them from `start_line` (false for several selections on non-adjacent lines).
    pub line_numbers_exact: bool,
    /// `true` when the compared text comes from one contiguous range `[start, end)` (whole
    /// document or single selection) and can be written back safely (Prompt 037).
    #[serde(default = "default_true")]
    pub single_range: bool,
    /// Buffer read-only state at snapshot time (Prompt 037).
    #[serde(default)]
    pub read_only: bool,
    /// Detailed read-only reason when `read_only` is true (Prompt 037).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub read_only_reason: Option<ReadOnlyReason>,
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
    /// The clipboard could not be read; `reason` never contains clipboard content. `denied` is
    /// set when the operating system refused the read (macOS pasteboard privacy).
    Unavailable { reason: String, denied: bool },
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
    /// Char ranges the editor side consists of: exactly what Cmd/Ctrl+C copies
    /// (`copy_selection_or_lines`) - as soon as one caret has a selection, every caret
    /// contributes its (possibly empty) segment in document order, block rows included; `None`
    /// without any selection (then the whole document is compared, where Cmd/Ctrl+C would copy
    /// whole lines). Prompt 036, Abnahme Runde 2.
    fn compare_segments(&self) -> Option<Vec<(usize, usize)>> {
        let document = &self.document;
        let ranges: Vec<_> = self
            .carets
            .iter()
            .map(|caret| caret.char_range(document))
            .collect();
        ranges.iter().any(|(s, e)| s < e).then_some(ranges)
    }

    /// Snapshot of the editor side of `Compare with Clipboard` for the current view (call it
    /// inside [`EditorSession::with_view`] for the secondary pane).
    ///
    /// Segments (see `compare_segments`) are joined with line breaks exactly like Cmd/Ctrl+C
    /// joins them; without any selection the whole document is taken. Limits are checked on rope
    /// metrics before the text is materialized.
    pub fn compare_source(&self) -> DcResult<CompareSource> {
        let document = &self.document;
        let segments = self.compare_segments();
        let whole_document = segments.is_none();
        let segments = segments.unwrap_or_else(|| vec![(0, document.len_chars())]);
        let mut raw_bytes = 0u64;
        let mut breaks = 0u64;
        for (index, (start, end)) in segments.iter().enumerate() {
            let metrics = range_metrics(document, *start, *end);
            raw_bytes += metrics.raw_bytes;
            breaks += metrics.newlines + u64::from(index > 0);
        }
        let ends_with_break = match segments.last() {
            Some((start, end)) if end > start => {
                range_metrics(document, *start, *end).ends_with_newline
            }
            Some(_) => segments.len() > 1,
            None => false,
        };
        let line_ending = document.line_ending();
        let extra_per_break = line_ending.as_str().len() as u64 - 1;
        // Separators between segments are one `\n` each before the line ending is applied.
        let byte_len = raw_bytes + (segments.len() as u64 - 1) + breaks * extra_per_break;
        let empty = byte_len == 0;
        let line_count = if empty {
            0
        } else {
            breaks + 1 - u64::from(ends_with_break)
        };
        check_compare_text_limits(CompareSide::Editor, byte_len, line_count)?;

        let rope = document.rope();
        let raw = segments
            .iter()
            .map(|(start, end)| rope.slice(*start..*end).to_string())
            .collect::<Vec<_>>()
            .join("\n");
        let text = match line_ending {
            LineEnding::Lf => raw,
            other => raw.replace('\n', other.as_str()),
        };
        let first = segments.first().map_or(0, |(start, _)| *start);
        let last = segments.last().map_or(0, |(_, end)| *end);
        let start_pos = document.char_to_pos(first);
        // The joined text numbers lines consecutively; that matches the document only when each
        // segment starts on the line after the previous one ended and the previous one does not
        // end with its own line break (the separator would then add a blank line).
        let line_numbers_exact = segments.windows(2).all(|pair| {
            let (prev_start, prev_end) = pair[0];
            let (next_start, _) = pair[1];
            let prev_ends_with_break = prev_end > prev_start
                && range_metrics(document, prev_start, prev_end).ends_with_newline;
            !prev_ends_with_break
                && document.char_to_pos(next_start).line == document.char_to_pos(prev_end).line + 1
        });
        let eol = if breaks == 0 {
            CompareEol::None
        } else {
            CompareEol::from(line_ending)
        };
        let single_range = whole_document || segments.len() == 1;
        Ok(CompareSource {
            text,
            whole_document,
            start: start_pos,
            end: document.char_to_pos(last),
            start_line: u32::try_from(start_pos.line).unwrap_or(u32::MAX),
            line_count: u32::try_from(line_count).unwrap_or(u32::MAX),
            byte_len,
            eol,
            mixed_eol_on_load: breaks > 0 && document.had_mixed_line_endings(),
            line_numbers_exact,
            single_range,
            read_only: self.is_read_only(),
            read_only_reason: self.read_only_reason(),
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
    fn a_caret_without_selection_contributes_like_copy() {
        // Abnahme Runde 2: selection in line 5 plus a caret in line 2 - Cmd+C copies "\nline".
        let mut s = EditorSession::from_text("l1\nl2\nl3\nl4\nline five\nl6\n");
        s.set_selection(pos(5, 1), pos(5, 5));
        s.add_caret(pos(2, 1));
        let (copied, whole_line) = s.copy_selection_or_lines();
        assert!(!whole_line);
        let src = s.compare_source().expect("snapshot");
        assert!(!src.whole_document, "a selection is never discarded");
        assert_eq!(src.text, copied.join("\n"));
        assert_eq!(src.text, "\nline");
        assert_eq!(src.start_line, 2);
        assert!(!src.line_numbers_exact, "lines 2 and 5 are not adjacent");

        // Only collapsed carets: the whole document.
        let mut s = EditorSession::from_text("aaa\nbbb\n");
        s.set_selection(pos(1, 2), pos(1, 2));
        s.add_caret(pos(2, 2));
        assert!(s.compare_source().expect("snapshot").whole_document);
    }

    #[test]
    fn selection_ending_with_a_line_break_is_not_numbered_as_exact() {
        // Abnahme Runde 2: "ab\ncd\n" twice, separated by "XX"; the separator would show a
        // blank line where the document has "XX".
        let mut s = EditorSession::from_text("ab\ncd\nXX\nab\ncd\n");
        s.set_selection(pos(1, 1), pos(3, 1));
        s.carets.push(Caret {
            anchor: pos(4, 1),
            head: pos(6, 1),
            virtual_col: None,
        });
        s.normalize_carets();
        let src = s.compare_source().expect("snapshot");
        assert_eq!(src.text, "ab\ncd\n\nab\ncd\n");
        assert!(!src.line_numbers_exact);
        // Adjacent segments without a trailing break stay exact (block rows).
        let mut s = EditorSession::from_text("xab\nxcd\n");
        s.set_block_selection(pos(1, 2), pos(2, 4));
        assert!(s.compare_source().expect("snapshot").line_numbers_exact);
    }

    #[test]
    fn editorconfig_on_open_keeps_the_mixed_flag_user_choice_and_save_clear_it() {
        let mut s = EditorSession::from_text("one\r\ntwo\nthree\r\n");
        let props = dc_core::EditorConfigProps {
            end_of_line: Some("lf".into()),
            ..Default::default()
        };
        s.apply_editorconfig(&props);
        let src = s.compare_source().expect("snapshot");
        assert_eq!(src.eol, CompareEol::Lf);
        assert!(
            src.mixed_eol_on_load,
            "EditorConfig applied on open keeps the open state"
        );
        s.set_line_ending(LineEnding::Crlf);
        assert!(!s.compare_source().expect("snapshot").mixed_eol_on_load);

        let dir = std::env::temp_dir().join(format!("dc-036-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("mixed.txt");
        let mut doc = Document::from_text("a\r\nb\n");
        assert!(doc.had_mixed_line_endings());
        doc.atomic_save(Some(&path)).expect("save");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!doc.had_mixed_line_endings(), "the saved file is uniform");
    }

    #[test]
    fn several_selections_are_joined_like_copy() {
        let mut s = EditorSession::from_text("alpha\nbeta\ngamma\ndelta\n");
        s.set_selection(pos(1, 1), pos(1, 3));
        s.add_caret(pos(3, 1));
        // Turn the second caret into a selection through the multi-caret API.
        s.carets[1].head = pos(3, 4);
        s.normalize_carets();
        let src = s.compare_source().expect("snapshot");
        let (copied, whole_line) = s.copy_selection_or_lines();
        assert!(!whole_line);
        assert_eq!(src.text, copied.join("\n"));
        assert_eq!(src.text, "al\ngam");
        assert_eq!(src.line_count, 2);
        assert_eq!(src.start_line, 1);
        assert!(!src.line_numbers_exact, "lines 1 and 3 are not adjacent");
    }

    #[test]
    fn block_selection_compares_what_copy_copies() {
        let mut s = EditorSession::from_text("xabcx\nxdefx\nxghix\nrest\n");
        s.set_block_selection(pos(1, 2), pos(3, 5));
        let src = s.compare_source().expect("snapshot");
        let (copied, _) = s.copy_selection_or_lines();
        assert_eq!(src.text, copied.join("\n"));
        assert_eq!(src.text, "abc\ndef\nghi");
        assert_eq!(src.start_line, 1);
        assert_eq!(src.line_count, 3);
        assert!(src.line_numbers_exact);
        assert_eq!(src.byte_len, src.text.len() as u64);
    }

    #[test]
    fn block_selection_with_an_empty_first_row_keeps_the_block() {
        let mut s = EditorSession::from_text("x\nxdefx\nxghix\n");
        s.set_block_selection(pos(1, 3), pos(3, 5));
        let src = s.compare_source().expect("snapshot");
        assert!(
            !src.whole_document,
            "a marked block is never the whole document"
        );
        let (copied, _) = s.copy_selection_or_lines();
        assert_eq!(src.text, copied.join("\n"));
        assert_eq!(src.text, "\nef\nhi");
        assert_eq!(src.line_count, 3);

        // CRLF document: separators get the file's line ending as well.
        let mut s = EditorSession::from_text("xabcx\r\nxdefx\r\n");
        s.set_block_selection(pos(1, 2), pos(2, 5));
        let src = s.compare_source().expect("snapshot");
        assert_eq!(src.text, "abc\r\ndef");
        assert_eq!(src.byte_len, 8);
        assert_eq!(src.eol, CompareEol::Crlf);
    }

    #[test]
    fn mixed_line_endings_on_load_are_reported() {
        let s = EditorSession::from_text("one\r\ntwo\nthree\r\nfour\n");
        let src = s.compare_source().expect("snapshot");
        assert_eq!(src.eol, CompareEol::Crlf);
        assert!(src.mixed_eol_on_load);
        let uniform = EditorSession::from_text("one\r\ntwo\r\n");
        assert!(
            !uniform
                .compare_source()
                .expect("snapshot")
                .mixed_eol_on_load
        );
        // A selection without a line break has no line ending to report.
        let mut s = EditorSession::from_text("one\r\ntwo\n");
        s.set_selection(pos(1, 1), pos(1, 3));
        assert!(!s.compare_source().expect("snapshot").mixed_eol_on_load);
        // Choosing a line ending explicitly clears the flag.
        let mut s = EditorSession::from_text("one\r\ntwo\n");
        s.set_line_ending(LineEnding::Lf);
        assert!(!s.compare_source().expect("snapshot").mixed_eol_on_load);
    }

    #[test]
    fn streaming_load_detects_mixed_line_endings() {
        let dir = std::env::temp_dir().join(format!("dc-036-mixed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let mixed = dir.join("mixed.txt");
        std::fs::write(&mixed, "one\r\ntwo\nthree\r\n").expect("write");
        let uniform = dir.join("uniform.txt");
        std::fs::write(&uniform, "one\r\ntwo\r\n").expect("write");
        let mixed_doc = Document::open_file(&mixed, None).expect("open");
        let uniform_doc = Document::open_file(&uniform, None).expect("open");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(mixed_doc.had_mixed_line_endings());
        assert_eq!(mixed_doc.line_ending(), LineEnding::Crlf);
        assert!(!uniform_doc.had_mixed_line_endings());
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
            denied: true,
        })
        .expect("json");
        assert_eq!(
            json,
            serde_json::json!({ "kind": "unavailable", "reason": "busy", "denied": true })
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
