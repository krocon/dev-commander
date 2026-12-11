//! Single authoritative coordinate conversion boundary between Editor coordinates
//! (1-based line, 1-based Unicode scalar column) and LSP wire coordinates
//! (0-based line, negotiated `utf-8` byte or `utf-16` code-unit offset) backed by `ropey::Rope`.

use crate::client::file_uri_to_path;
use crate::protocol::{LspPosition, LspRange, LspTextEdit};
use ropey::Rope;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;
use std::sync::RwLock;

/// Maximum disk file size loaded on-demand when converting coordinates for an unopened file.
const MAX_DISK_ROPE_BYTES: u64 = 16 * 1024 * 1024;

/// LSP 3.17 negotiated position encoding (`capabilities.positionEncoding`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "kebab-case")]
pub enum PositionEncoding {
    /// UTF-8 byte offsets within each line (preferred when server supports it).
    Utf8,
    /// UTF-16 code-unit offsets within each line (mandatory LSP 3.17 fallback).
    #[default]
    Utf16,
    /// Unicode scalar (UTF-32) offsets within each line.
    Utf32,
}

impl PositionEncoding {
    /// Parses a server-returned `capabilities.positionEncoding` string, defaulting to `Utf16`.
    #[must_use]
    pub fn from_lsp_str(raw: Option<&str>) -> Self {
        match raw.map(str::trim) {
            Some("utf-8") => Self::Utf8,
            Some("utf-32") => Self::Utf32,
            _ => Self::Utf16,
        }
    }

    /// Returns the wire string identifier defined by LSP 3.17.
    #[must_use]
    pub const fn as_lsp_str(self) -> &'static str {
        match self {
            Self::Utf8 => "utf-8",
            Self::Utf16 => "utf-16",
            Self::Utf32 => "utf-32",
        }
    }
}

/// Raw 0-based JSON-RPC wire position (`line`, `character` in negotiated [`PositionEncoding`]).
///
/// Strictly internal to `dc-lsp` wire serialization/deserialization; never exposed to the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WirePosition {
    pub line: u32,
    pub character: u32,
}

impl WirePosition {
    pub const fn new(line: u32, character: u32) -> Self {
        Self { line, character }
    }
}

/// Raw 0-based JSON-RPC wire half-open range `[start, end)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireRange {
    pub start: WirePosition,
    pub end: WirePosition,
}

impl WireRange {
    pub const fn new(start: WirePosition, end: WirePosition) -> Self {
        Self { start, end }
    }
}

/// Incremental document edit captured directly from `dc-editor-core::Document` Rope,
/// carrying exact pre-edit 0-based line + UTF-8 byte + UTF-16 code-unit + scalar columns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LspIncrementalChange {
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

impl LspIncrementalChange {
    /// Projects this Rope change record into a wire [`WireRange`] for the target `encoding`.
    #[must_use]
    pub fn to_wire_range(&self, encoding: PositionEncoding) -> WireRange {
        let (start_char, end_char) = match encoding {
            PositionEncoding::Utf8 => (self.start_utf8_col, self.end_utf8_col),
            PositionEncoding::Utf16 => (self.start_utf16_col, self.end_utf16_col),
            PositionEncoding::Utf32 => (self.start_col, self.end_col),
        };
        WireRange::new(
            WirePosition::new(self.start_line as u32, start_char as u32),
            WirePosition::new(self.end_line as u32, end_char as u32),
        )
    }

    /// Serializes this change into a standard LSP 3.17 `TextDocumentContentChangeEvent` wire JSON object.
    #[must_use]
    pub fn to_wire_json(&self, encoding: PositionEncoding) -> Value {
        let range = self.to_wire_range(encoding);
        json!({
            "range": range,
            "text": self.new_text,
        })
    }
}

/// Mutation batch emitted by the Rust editor layer for synchronization to all attached LSP servers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LspSyncMutation {
    Incremental(Vec<LspIncrementalChange>),
    FullReset,
}

/// Number of Unicode scalar characters on 0-based `line_idx` excluding trailing `\n` / `\r`.
#[must_use]
pub fn rope_line_content_chars(rope: &Rope, line_idx: usize) -> usize {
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

/// Converts a 1-based Unicode scalar Editor position [`LspPosition`] into a 0-based LSP
/// [`WirePosition`] encoded in `encoding` against `rope`.
#[must_use]
pub fn editor_pos_to_wire(
    rope: &Rope,
    pos: LspPosition,
    encoding: PositionEncoding,
) -> WirePosition {
    let total_lines = rope.len_lines().max(1);
    let requested_line = pos.line.saturating_sub(1) as usize;
    if requested_line >= total_lines {
        return WirePosition::new(total_lines as u32, 0);
    }

    let line_start_char = rope.line_to_char(requested_line);
    let content_chars = rope_line_content_chars(rope, requested_line);
    let scalar_col = (pos.column.saturating_sub(1) as usize).min(content_chars);
    let target_char = line_start_char + scalar_col;

    let wire_char = match encoding {
        PositionEncoding::Utf8 => rope
            .char_to_byte(target_char)
            .saturating_sub(rope.char_to_byte(line_start_char)),
        PositionEncoding::Utf16 => rope
            .char_to_utf16_cu(target_char)
            .saturating_sub(rope.char_to_utf16_cu(line_start_char)),
        PositionEncoding::Utf32 => scalar_col,
    };

    WirePosition::new(requested_line as u32, wire_char as u32)
}

/// Converts a 0-based LSP [`WirePosition`] (encoded in `encoding`) into a 1-based Unicode scalar
/// Editor position [`LspPosition`] against `rope`.
#[must_use]
pub fn wire_pos_to_editor(
    rope: &Rope,
    wire: WirePosition,
    encoding: PositionEncoding,
) -> LspPosition {
    let total_lines = rope.len_lines().max(1);
    let line_idx = wire.line as usize;

    // Preserve explicit EOF sentinel line (`line == total_lines, character == 0`) used by formatters.
    if line_idx >= total_lines {
        if line_idx == total_lines && wire.character == 0 {
            return LspPosition::new((total_lines + 1) as u32, 1);
        }
        let last_idx = total_lines.saturating_sub(1);
        let last_len = rope_line_content_chars(rope, last_idx);
        return LspPosition::new((last_idx + 1) as u32, (last_len + 1) as u32);
    }

    let line_start_char = rope.line_to_char(line_idx);
    let content_chars = rope_line_content_chars(rope, line_idx);
    let line_end_char = line_start_char + content_chars;

    let scalar_col = match encoding {
        PositionEncoding::Utf8 => {
            let line_start_byte = rope.char_to_byte(line_start_char);
            let line_end_byte = rope.char_to_byte(line_end_char);
            let target_byte = line_start_byte
                .saturating_add(wire.character as usize)
                .min(line_end_byte);
            let target_char = rope.byte_to_char(target_byte);
            target_char
                .saturating_sub(line_start_char)
                .min(content_chars)
        }
        PositionEncoding::Utf16 => {
            let line_start_u16 = rope.char_to_utf16_cu(line_start_char);
            let line_end_u16 = rope.char_to_utf16_cu(line_end_char);
            let target_u16 = line_start_u16
                .saturating_add(wire.character as usize)
                .min(line_end_u16);
            let target_char = rope.utf16_cu_to_char(target_u16);
            target_char
                .saturating_sub(line_start_char)
                .min(content_chars)
        }
        PositionEncoding::Utf32 => (wire.character as usize).min(content_chars),
    };

    LspPosition::new((line_idx + 1) as u32, (scalar_col + 1) as u32)
}

/// Converts a 1-based Editor [`LspRange`] into a 0-based LSP [`WireRange`].
#[must_use]
pub fn editor_range_to_wire(rope: &Rope, range: LspRange, encoding: PositionEncoding) -> WireRange {
    WireRange::new(
        editor_pos_to_wire(rope, range.start, encoding),
        editor_pos_to_wire(rope, range.end, encoding),
    )
}

/// Converts a 0-based LSP [`WireRange`] into a 1-based Editor [`LspRange`].
#[must_use]
pub fn wire_range_to_editor(rope: &Rope, range: WireRange, encoding: PositionEncoding) -> LspRange {
    LspRange::new(
        wire_pos_to_editor(rope, range.start, encoding),
        wire_pos_to_editor(rope, range.end, encoding),
    )
}

/// Converts a decoded semantic token span `(line_0based, wire_start, wire_len)` in `encoding`
/// into 0-based `(line_0based, start_scalar_col, scalar_len)` aligned with `dc-editor-core`.
#[must_use]
pub fn wire_semantic_span_to_scalar(
    rope: &Rope,
    line_0: u32,
    wire_start: u32,
    wire_len: u32,
    encoding: PositionEncoding,
) -> (u32, u32, u32) {
    if wire_len == 0 {
        return (line_0, 0, 0);
    }
    let start_ed = wire_pos_to_editor(rope, WirePosition::new(line_0, wire_start), encoding);
    let end_ed = wire_pos_to_editor(
        rope,
        WirePosition::new(line_0, wire_start.saturating_add(wire_len)),
        encoding,
    );
    let start_col_0 = start_ed.column.saturating_sub(1);
    let end_col_0 = if end_ed.line == start_ed.line {
        end_ed.column.saturating_sub(1)
    } else {
        start_col_0
    };
    (line_0, start_col_0, end_col_0.saturating_sub(start_col_0))
}

/// Converts a 1-based Editor [`LspPosition`] into a char offset within `rope`.
#[must_use]
pub fn editor_pos_to_rope_char(rope: &Rope, pos: LspPosition) -> usize {
    let total_lines = rope.len_lines().max(1);
    let line_idx = pos.line.saturating_sub(1) as usize;
    if line_idx >= total_lines {
        return rope.len_chars();
    }
    let line_start = rope.line_to_char(line_idx);
    let content_chars = rope_line_content_chars(rope, line_idx);
    let col = (pos.column.saturating_sub(1) as usize).min(content_chars);
    line_start + col
}

/// Converts a 0-based [`WirePosition`] directly into a char offset within `rope`.
#[must_use]
pub fn wire_pos_to_rope_char(rope: &Rope, wire: WirePosition, encoding: PositionEncoding) -> usize {
    let total_lines = rope.len_lines().max(1);
    let line_idx = wire.line as usize;
    if line_idx >= total_lines {
        return rope.len_chars();
    }
    let line_start_char = rope.line_to_char(line_idx);
    let content_chars = rope_line_content_chars(rope, line_idx);
    let line_end_char = line_start_char + content_chars;

    match encoding {
        PositionEncoding::Utf8 => {
            let start_b = rope.char_to_byte(line_start_char);
            let end_b = rope.char_to_byte(line_end_char);
            let target_b = start_b.saturating_add(wire.character as usize).min(end_b);
            rope.byte_to_char(target_b)
        }
        PositionEncoding::Utf16 => {
            let start_u16 = rope.char_to_utf16_cu(line_start_char);
            let end_u16 = rope.char_to_utf16_cu(line_end_char);
            let target_u16 = start_u16
                .saturating_add(wire.character as usize)
                .min(end_u16);
            rope.utf16_cu_to_char(target_u16)
        }
        PositionEncoding::Utf32 => line_start_char + (wire.character as usize).min(content_chars),
    }
}

/// Applies an LSP wire incremental or full `didChange` directly onto `rope` using `encoding`.
///
/// Mirrors exact LSP 3.17 server-side document semantics for deterministic fake-server tests
/// and verification.
pub fn apply_wire_change_to_rope(
    rope: &mut Rope,
    range: Option<WireRange>,
    text: &str,
    encoding: PositionEncoding,
) {
    let Some(wire_range) = range else {
        *rope = Rope::from_str(text);
        return;
    };
    let start_char = wire_pos_to_rope_char(rope, wire_range.start, encoding);
    let end_char = wire_pos_to_rope_char(rope, wire_range.end, encoding).max(start_char);
    if start_char < end_char {
        rope.remove(start_char..end_char);
    }
    if !text.is_empty() {
        rope.insert(start_char, text);
    }
}

/// Applies [`LspTextEdit`]s expressed in **1-based Unicode scalar Editor coordinates** to `source`
/// in reverse position order so earlier offsets never drift.
///
/// Preserves original line endings cleanly when `source` uses `\n` or `\r\n`.
#[must_use]
pub fn apply_editor_text_edits(source: &str, edits: &[LspTextEdit]) -> String {
    if edits.is_empty() {
        return source.to_owned();
    }
    let mut rope = Rope::from_str(source);
    let mut char_edits: Vec<(usize, usize, &str)> = edits
        .iter()
        .map(|edit| {
            let s = editor_pos_to_rope_char(&rope, edit.range.start);
            let e = editor_pos_to_rope_char(&rope, edit.range.end).max(s);
            (s, e, edit.new_text.as_str())
        })
        .collect();

    // Reverse sort so later edits apply first without shifting earlier char offsets.
    char_edits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));

    for (start, end, replacement) in char_edits {
        let len = rope.len_chars();
        let s = start.min(len);
        let e = end.clamp(s, len);
        if s < e {
            rope.remove(s..e);
        }
        if !replacement.is_empty() {
            rope.insert(s, replacement);
        }
    }
    rope.to_string()
}

/// Normalizes a URI key for lookup across percent-encoding and drive-letter-case differences.
///
/// Servers do not echo the URI they were given: those built on `vscode-uri` (for example
/// typescript-language-server) answer `file:///c%3A/Users/x.ts` for `file:///C:/Users/x.ts`.
/// Without one canonical key, diagnostics published under the server's spelling are never
/// found under the editor's.
#[must_use]
pub fn normalize_uri_key(uri: &str) -> String {
    if let Some(path) = file_uri_to_path(uri) {
        return lowercase_drive_letter(crate::client::path_to_file_uri(&path));
    }
    uri.trim().to_owned()
}

/// Lowercases the drive letter of a `file:///C:/...` URI; drive letters are case-insensitive.
fn lowercase_drive_letter(mut file_uri: String) -> String {
    const DRIVE_AT: usize = "file:///".len();
    let bytes = file_uri.as_bytes();
    if file_uri.starts_with("file:///")
        && bytes.len() > DRIVE_AT + 1
        && bytes[DRIVE_AT].is_ascii_uppercase()
        && bytes[DRIVE_AT + 1] == b':'
    {
        // An ASCII letter, so changing its case in place keeps the string valid UTF-8.
        file_uri[DRIVE_AT..=DRIVE_AT].make_ascii_lowercase();
    }
    file_uri
}

/// Shared O(1)-cloned `ropey::Rope` store owned by `LspOrchestrator` and referenced by every
/// [`crate::client::LspClient`] for exact Rope-backed coordinate conversion in both directions.
#[derive(Debug, Default)]
pub struct DocumentRopeStore {
    open_ropes: RwLock<HashMap<String, Rope>>,
}

impl DocumentRopeStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts or replaces the live open-buffer Rope for `uri` (O(1) structural clone).
    pub fn upsert(&self, uri: &str, rope: Rope) {
        let key = normalize_uri_key(uri);
        let mut guard = match self.open_ropes.write() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.insert(key, rope);
    }

    /// Removes the live open-buffer Rope for `uri` when the document is closed.
    pub fn remove(&self, uri: &str) {
        let key = normalize_uri_key(uri);
        let mut guard = match self.open_ropes.write() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.remove(&key);
    }

    /// Returns the live open-buffer Rope for `uri`, if open in the editor.
    #[must_use]
    pub fn get_open(&self, uri: &str) -> Option<Rope> {
        let key = normalize_uri_key(uri);
        let guard = match self.open_ropes.read() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.get(&key).cloned()
    }

    /// Resolves a Rope for `uri`: first checks open buffers, then falls back to a bounded
    /// disk read (up to 16 MiB, normalized to `\n`) for cross-file navigation/rename targets.
    #[must_use]
    pub fn resolve_rope(&self, uri: &str) -> Option<Rope> {
        if let Some(open) = self.get_open(uri) {
            return Some(open);
        }
        let path = file_uri_to_path(uri)?;
        read_bounded_disk_rope(&path)
    }

    /// Converts a 1-based Editor [`LspPosition`] in `uri` to a 0-based [`WirePosition`].
    #[must_use]
    pub fn editor_to_wire(
        &self,
        uri: &str,
        pos: LspPosition,
        encoding: PositionEncoding,
    ) -> WirePosition {
        if let Some(rope) = self.resolve_rope(uri) {
            editor_pos_to_wire(&rope, pos, encoding)
        } else {
            WirePosition::new(pos.line.saturating_sub(1), pos.column.saturating_sub(1))
        }
    }

    /// Converts a 1-based Editor [`LspRange`] in `uri` to a 0-based [`WireRange`].
    #[must_use]
    pub fn editor_range_to_wire(
        &self,
        uri: &str,
        range: LspRange,
        encoding: PositionEncoding,
    ) -> WireRange {
        if let Some(rope) = self.resolve_rope(uri) {
            editor_range_to_wire(&rope, range, encoding)
        } else {
            WireRange::new(
                WirePosition::new(
                    range.start.line.saturating_sub(1),
                    range.start.column.saturating_sub(1),
                ),
                WirePosition::new(
                    range.end.line.saturating_sub(1),
                    range.end.column.saturating_sub(1),
                ),
            )
        }
    }

    /// Converts a 0-based [`WirePosition`] in `uri` to a 1-based Editor [`LspPosition`].
    #[must_use]
    pub fn wire_to_editor(
        &self,
        uri: &str,
        wire: WirePosition,
        encoding: PositionEncoding,
    ) -> LspPosition {
        if let Some(rope) = self.resolve_rope(uri) {
            wire_pos_to_editor(&rope, wire, encoding)
        } else {
            LspPosition::new(
                wire.line.saturating_add(1),
                wire.character.saturating_add(1),
            )
        }
    }

    /// Converts a 0-based [`WireRange`] in `uri` to a 1-based Editor [`LspRange`].
    #[must_use]
    pub fn wire_range_to_editor(
        &self,
        uri: &str,
        range: WireRange,
        encoding: PositionEncoding,
    ) -> LspRange {
        if let Some(rope) = self.resolve_rope(uri) {
            wire_range_to_editor(&rope, range, encoding)
        } else {
            LspRange::new(
                LspPosition::new(
                    range.start.line.saturating_add(1),
                    range.start.character.saturating_add(1),
                ),
                LspPosition::new(
                    range.end.line.saturating_add(1),
                    range.end.character.saturating_add(1),
                ),
            )
        }
    }
}

fn read_bounded_disk_rope(path: &Path) -> Option<Rope> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_DISK_ROPE_BYTES {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    let normalized = if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text
    };
    Some(Rope::from_str(&normalized))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_keys_agree_on_drive_letter_case_and_colon_encoding() {
        // What the editor sends, and what a vscode-uri based server answers for the same file.
        let from_editor = normalize_uri_key("file:///C:/Users/dev/src/emoji%20caller.ts");
        let from_server = normalize_uri_key("file:///c%3A/Users/dev/src/emoji%20caller.ts");
        assert_eq!(from_editor, from_server);
        assert_eq!(from_editor, "file:///c:/Users/dev/src/emoji%20caller.ts");

        // Only the drive letter is folded: the rest of the path keeps its case.
        assert_ne!(
            normalize_uri_key("file:///C:/Users/Dev/a.ts"),
            normalize_uri_key("file:///C:/Users/dev/a.ts")
        );
        // Unix paths and non-file URIs are untouched.
        assert_eq!(
            normalize_uri_key("file:///Users/dev/a.ts"),
            "file:///Users/dev/a.ts"
        );
        assert_eq!(
            normalize_uri_key("untitled:Untitled-1"),
            "untitled:Untitled-1"
        );
    }

    #[test]
    fn converts_emoji_cjk_and_combining_marks_for_utf8_and_utf16() {
        // Line 1: `const 🚀 = 日本語(é);`
        // Scalars: "const "(6) + '🚀'(1) + " = "(3) + "日本語"(3) + "(" (1) + 'e'(1) + '\u{0301}'(1) + ");"(2)
        // Scalar cols (1-based):
        //   '🚀' = 7, ' ' after 🚀 = 8, '日' = 11, '(' = 14, 'e' = 15, '\u{0301}' = 16, ')' = 17
        // UTF-16 (0-based):
        //   "const "(6) + '🚀'(2) + " = "(3) = 11 ('日'), "日本語"(3) -> 14 ('('), 'e'(1) -> 15 ('\u{0301}'), '\u{0301}'(1) -> 16 (')')
        // UTF-8 (0-based):
        //   "const "(6) + '🚀'(4) + " = "(3) = 13 ('日'), "日本語"(9) -> 22 ('('), 'e'(1) -> 23 ('\u{0301}'), '\u{0301}'(2) -> 25 (')')
        let rope = Rope::from_str("const 🚀 = 日本語(e\u{0301});\nlet ok = 1;\n");

        // Target '日' (line 1, scalar col 11)
        let pos_cjk = LspPosition::new(1, 11);
        assert_eq!(
            editor_pos_to_wire(&rope, pos_cjk, PositionEncoding::Utf16),
            WirePosition::new(0, 11)
        );
        assert_eq!(
            editor_pos_to_wire(&rope, pos_cjk, PositionEncoding::Utf8),
            WirePosition::new(0, 13)
        );
        assert_eq!(
            wire_pos_to_editor(&rope, WirePosition::new(0, 11), PositionEncoding::Utf16),
            pos_cjk
        );
        assert_eq!(
            wire_pos_to_editor(&rope, WirePosition::new(0, 13), PositionEncoding::Utf8),
            pos_cjk
        );

        // Target ')' after combining mark `e\u{0301}` (line 1, scalar col 17)
        let pos_paren = LspPosition::new(1, 17);
        assert_eq!(
            editor_pos_to_wire(&rope, pos_paren, PositionEncoding::Utf16),
            WirePosition::new(0, 17)
        );
        assert_eq!(
            editor_pos_to_wire(&rope, pos_paren, PositionEncoding::Utf8),
            WirePosition::new(0, 26)
        );
        assert_eq!(
            wire_pos_to_editor(&rope, WirePosition::new(0, 17), PositionEncoding::Utf16),
            pos_paren
        );
        assert_eq!(
            wire_pos_to_editor(&rope, WirePosition::new(0, 26), PositionEncoding::Utf8),
            pos_paren
        );

        // Semantic token on "日本語":
        // UTF-16: start=11, len=3 -> scalar start=10, len=3
        // UTF-8:  start=13, len=9 -> scalar start=10, len=3
        assert_eq!(
            wire_semantic_span_to_scalar(&rope, 0, 11, 3, PositionEncoding::Utf16),
            (0, 10, 3)
        );
        assert_eq!(
            wire_semantic_span_to_scalar(&rope, 0, 13, 9, PositionEncoding::Utf8),
            (0, 10, 3)
        );
    }

    #[test]
    fn applies_editor_scalar_text_edits_cleanly_after_emoji() {
        let src = "const 🚀 = oldName();\nconst x = oldName();\n";
        // Scalar cols (1-based): "const "(6) + "🚀"(1) + " = "(3) = 10 -> "oldName" is col 11..18
        let edits = vec![
            LspTextEdit {
                range: LspRange::new(LspPosition::new(1, 11), LspPosition::new(1, 18)),
                new_text: "newName".to_owned(),
            },
            LspTextEdit {
                range: LspRange::new(LspPosition::new(2, 11), LspPosition::new(2, 18)),
                new_text: "newName".to_owned(),
            },
        ];
        assert_eq!(
            apply_editor_text_edits(src, &edits),
            "const 🚀 = newName();\nconst x = newName();\n"
        );
    }
}
