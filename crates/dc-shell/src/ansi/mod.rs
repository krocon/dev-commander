//! Fast ANSI/VT100 SGR, OSC-7 CWD, OSC-0/2 title, and clickable link parser.
//!
//! Designed to run incrementally on streaming PTY output chunks without allocating
//! regex engines or panicking on malformed or partial escape sequences.

mod escape;
mod links;
#[cfg(test)]
mod tests;

pub use escape::parse_osc7_cwd;
pub use links::detect_links;

use escape::{
    EscapeAction, EscapeOutcome, apply_sgr_params, handle_osc_payload, normalize_control_chars,
    parse_escape_sequence,
};
use serde::{Deserialize, Serialize};

const MAX_PENDING_ESCAPE_BYTES: usize = 4096;

/// Terminal color value emitted by SGR sequences.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AnsiColor {
    /// Standard 16-color ANSI palette index (`0..=15`), mapped to `--term-ansi-0..15`.
    Palette { index: u8 },
    /// Extended xterm 256-color index (`0..=255`).
    Indexed { index: u8 },
    /// 24-bit TrueColor RGB.
    Rgb { r: u8, g: u8, b: u8 },
}

/// Active SGR text style state carried across spans and chunks.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AnsiStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fg: Option<AnsiColor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg: Option<AnsiColor>,
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub dim: bool,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub underline: bool,
    #[serde(default)]
    pub inverse: bool,
    #[serde(default)]
    pub strikethrough: bool,
}

impl AnsiStyle {
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }
}

/// A styled text fragment produced by parsing ANSI output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AnsiSpan {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fg: Option<AnsiColor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg: Option<AnsiColor>,
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub dim: bool,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub underline: bool,
    #[serde(default)]
    pub inverse: bool,
    #[serde(default)]
    pub strikethrough: bool,
}

impl AnsiSpan {
    fn from_style(text: String, style: &AnsiStyle) -> Self {
        Self {
            text,
            fg: style.fg.clone(),
            bg: style.bg.clone(),
            bold: style.bold,
            dim: style.dim,
            italic: style.italic,
            underline: style.underline,
            inverse: style.inverse,
            strikethrough: style.strikethrough,
        }
    }

    fn matches_style(&self, style: &AnsiStyle) -> bool {
        self.fg == style.fg
            && self.bg == style.bg
            && self.bold == style.bold
            && self.dim == style.dim
            && self.italic == style.italic
            && self.underline == style.underline
            && self.inverse == style.inverse
            && self.strikethrough == style.strikethrough
    }
}

/// Kind of clickable link detected in terminal output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum DetectedLinkKind {
    File,
    Url,
}

/// Clickable file location (`path:line:col`) or web URL (`https?://...`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DetectedLink {
    pub kind: DetectedLinkKind,
    pub text: String,
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    pub start: usize,
    pub end: usize,
}

/// Result of parsing one chunk of ANSI/VT100 terminal output.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedAnsiChunk {
    pub plain_text: String,
    pub spans: Vec<AnsiSpan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_title: Option<String>,
    pub links: Vec<DetectedLink>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiscardEscapeKind {
    /// Discard until BEL (`0x07`) or ST (`ESC \`).
    Osc,
    /// Discard until ST (`ESC \`).
    StOnly,
    /// Discard until CSI final byte (`0x40..=0x7E`).
    Csi,
}

/// Stateful incremental ANSI/VT100 parser for streaming PTY output.
#[derive(Debug, Default, Clone)]
pub struct AnsiParser {
    style: AnsiStyle,
    pending: String,
    discarding: Option<DiscardEscapeKind>,
    discard_saw_esc: bool,
}

impl AnsiParser {
    /// Creates a new parser with default reset style.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the currently active SGR style.
    pub fn current_style(&self) -> &AnsiStyle {
        &self.style
    }

    /// Resets style and clears any buffered partial escape sequence.
    pub fn reset(&mut self) {
        self.style.reset();
        self.pending.clear();
        self.discarding = None;
        self.discard_saw_esc = false;
    }

    /// Advances past an overlong escape sequence (> `MAX_PENDING_ESCAPE_BYTES`) without
    /// discarding any normal text or subsequent OSC/CSI sequences in the same chunk.
    fn consume_discarded_escape(&mut self, bytes: &[u8], start: usize) -> usize {
        let Some(kind) = self.discarding else {
            return start;
        };
        let mut idx = start;
        while idx < bytes.len() {
            let b = bytes[idx];
            match kind {
                DiscardEscapeKind::Osc => {
                    if self.discard_saw_esc {
                        self.discard_saw_esc = false;
                        if b == b'\\' {
                            self.discarding = None;
                            return idx + 1;
                        }
                    }
                    if b == b'\x07' {
                        self.discarding = None;
                        return idx + 1;
                    }
                    if b == b'\x1b' {
                        self.discard_saw_esc = true;
                    }
                }
                DiscardEscapeKind::StOnly => {
                    if self.discard_saw_esc {
                        self.discard_saw_esc = false;
                        if b == b'\\' {
                            self.discarding = None;
                            return idx + 1;
                        }
                    }
                    if b == b'\x1b' {
                        self.discard_saw_esc = true;
                    }
                }
                DiscardEscapeKind::Csi => {
                    if (0x40..=0x7E).contains(&b) {
                        self.discarding = None;
                        return idx + 1;
                    }
                }
            }
            idx += 1;
        }
        bytes.len()
    }

    /// Parses a chunk of raw UTF-8 terminal text, preserving SGR style and incomplete
    /// escape sequences across chunk boundaries.
    pub fn parse_chunk(&mut self, input: &str) -> ParsedAnsiChunk {
        let mut combined = String::with_capacity(self.pending.len() + input.len());
        combined.push_str(&self.pending);
        combined.push_str(input);
        self.pending.clear();

        let mut chunk = ParsedAnsiChunk::default();
        let bytes = combined.as_bytes();
        let mut pos = 0usize;
        if self.discarding.is_some() {
            pos = self.consume_discarded_escape(bytes, 0);
        }
        let mut text_start = pos;

        while pos < bytes.len() {
            if bytes[pos] == b'\x1b' {
                if pos > text_start {
                    let segment = &combined[text_start..pos];
                    self.push_text_segment(segment, &mut chunk);
                }

                match parse_escape_sequence(&combined[pos..]) {
                    EscapeOutcome::Complete { consumed, action } => {
                        self.apply_action(action, &mut chunk);
                        pos += consumed;
                        text_start = pos;
                    }
                    EscapeOutcome::Incomplete => {
                        let remainder = &combined[pos..];
                        if remainder.len() <= MAX_PENDING_ESCAPE_BYTES {
                            self.pending.push_str(remainder);
                            text_start = bytes.len();
                            break;
                        }
                        // Overlong escape sequence (e.g. OSC-52 clipboard payload > 4096 B):
                        // skip only until its terminator so trailing text & OSC-7 are never lost.
                        let kind = match bytes.get(pos + 1).copied() {
                            Some(b']') => DiscardEscapeKind::Osc,
                            Some(b'[') => DiscardEscapeKind::Csi,
                            _ => DiscardEscapeKind::StOnly,
                        };
                        self.discarding = Some(kind);
                        self.discard_saw_esc = false;
                        pos = self.consume_discarded_escape(bytes, (pos + 2).min(bytes.len()));
                        text_start = pos;
                    }
                    EscapeOutcome::Invalid { consumed } => {
                        pos += consumed.max(1);
                        text_start = pos;
                    }
                }
            } else {
                pos += 1;
            }
        }

        if text_start < combined.len() {
            self.push_text_segment(&combined[text_start..], &mut chunk);
        }

        chunk.links = detect_links(&chunk.plain_text);
        chunk
    }

    fn push_text_segment(&mut self, segment: &str, chunk: &mut ParsedAnsiChunk) {
        if segment.is_empty() {
            return;
        }
        let cleaned = normalize_control_chars(segment);
        if cleaned.is_empty() {
            return;
        }
        chunk.plain_text.push_str(&cleaned);
        if let Some(last) = chunk.spans.last_mut()
            && last.matches_style(&self.style)
        {
            last.text.push_str(&cleaned);
            return;
        }
        chunk.spans.push(AnsiSpan::from_style(cleaned, &self.style));
    }

    fn apply_action(&mut self, action: EscapeAction<'_>, chunk: &mut ParsedAnsiChunk) {
        match action {
            EscapeAction::Sgr(params) => apply_sgr_params(&mut self.style, params),
            EscapeAction::Osc(payload) => handle_osc_payload(payload, chunk),
            EscapeAction::Ignore => {}
        }
    }
}

/// Stateless convenience helper that parses a complete ANSI string in one call.
pub fn parse_ansi(input: &str) -> ParsedAnsiChunk {
    let mut parser = AnsiParser::new();
    parser.parse_chunk(input)
}
