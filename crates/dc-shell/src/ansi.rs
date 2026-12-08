//! Fast ANSI/VT100 SGR, OSC-7 CWD, OSC-0/2 title, and clickable link parser.
//!
//! Designed to run incrementally on streaming PTY output chunks without allocating
//! regex engines or panicking on malformed or partial escape sequences.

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
    fn reset(&mut self) {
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

enum EscapeAction<'a> {
    Sgr(&'a str),
    Osc(&'a str),
    Ignore,
}

enum EscapeOutcome<'a> {
    Complete {
        consumed: usize,
        action: EscapeAction<'a>,
    },
    Incomplete,
    Invalid {
        consumed: usize,
    },
}

fn parse_escape_sequence(slice: &str) -> EscapeOutcome<'_> {
    let bytes = slice.as_bytes();
    if bytes.len() < 2 {
        return EscapeOutcome::Incomplete;
    }

    match bytes[1] {
        // CSI: ESC [ params final
        b'[' => {
            for (idx, &b) in bytes.iter().enumerate().skip(2) {
                if (0x40..=0x7E).contains(&b) {
                    let params = &slice[2..idx];
                    let action = if b == b'm' {
                        EscapeAction::Sgr(params)
                    } else {
                        EscapeAction::Ignore
                    };
                    return EscapeOutcome::Complete {
                        consumed: idx + 1,
                        action,
                    };
                }
            }
            EscapeOutcome::Incomplete
        }
        // OSC: ESC ] payload (BEL | ESC \)
        b']' => {
            let mut idx = 2usize;
            while idx < bytes.len() {
                if bytes[idx] == b'\x07' {
                    return EscapeOutcome::Complete {
                        consumed: idx + 1,
                        action: EscapeAction::Osc(&slice[2..idx]),
                    };
                }
                if bytes[idx] == b'\x1b' {
                    if idx + 1 >= bytes.len() {
                        return EscapeOutcome::Incomplete;
                    }
                    if bytes[idx + 1] == b'\\' {
                        return EscapeOutcome::Complete {
                            consumed: idx + 2,
                            action: EscapeAction::Osc(&slice[2..idx]),
                        };
                    }
                }
                idx += 1;
            }
            EscapeOutcome::Incomplete
        }
        // Character set designation: ESC ( X, ESC ) X, etc.
        b'(' | b')' | b'*' | b'+' => {
            if bytes.len() < 3 {
                EscapeOutcome::Incomplete
            } else if (0x20..=0x7E).contains(&bytes[2]) {
                EscapeOutcome::Complete {
                    consumed: 3,
                    action: EscapeAction::Ignore,
                }
            } else {
                // Only consume ESC + intermediate ASCII byte so multi-byte UTF-8 starts cleanly.
                EscapeOutcome::Invalid { consumed: 2 }
            }
        }
        // DCS / APC / PM / SOS terminated by ST (ESC \)
        b'P' | b'_' | b'^' | b'X' => {
            let mut idx = 2usize;
            while idx < bytes.len() {
                if bytes[idx] == b'\x1b' {
                    if idx + 1 >= bytes.len() {
                        return EscapeOutcome::Incomplete;
                    }
                    if bytes[idx + 1] == b'\\' {
                        return EscapeOutcome::Complete {
                            consumed: idx + 2,
                            action: EscapeAction::Ignore,
                        };
                    }
                }
                idx += 1;
            }
            EscapeOutcome::Incomplete
        }
        // Simple two-byte ESC sequence (e.g. ESC =, ESC >, ESC 7, ESC 8, ESC c)
        0x30..=0x7E => EscapeOutcome::Complete {
            consumed: 2,
            action: EscapeAction::Ignore,
        },
        // Only consume the single ASCII ESC byte so following multi-byte UTF-8 is never split.
        _ => EscapeOutcome::Invalid { consumed: 1 },
    }
}

fn normalize_control_chars(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    let mut chars = segment.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    // CRLF -> LF
                    continue;
                }
                // Bare CR: keep newline-safe spacing by omitting raw control char.
            }
            '\n' | '\t' => out.push(ch),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

fn apply_sgr_params(style: &mut AnsiStyle, raw_params: &str) {
    if raw_params.is_empty() {
        style.reset();
        return;
    }

    let tokens: Vec<&str> = raw_params.split(';').collect();
    let mut i = 0usize;

    while i < tokens.len() {
        let token = tokens[i];
        if token.contains(':') {
            apply_colon_sgr_token(style, token);
            i += 1;
            continue;
        }

        let code = if token.is_empty() {
            0u16
        } else {
            match token.parse::<u16>() {
                Ok(n) => n,
                Err(_) => {
                    i += 1;
                    continue;
                }
            }
        };

        match code {
            0 => style.reset(),
            1 => style.bold = true,
            2 => style.dim = true,
            3 => style.italic = true,
            4 => style.underline = true,
            7 => style.inverse = true,
            9 => style.strikethrough = true,
            22 => {
                style.bold = false;
                style.dim = false;
            }
            23 => style.italic = false,
            24 => style.underline = false,
            27 => style.inverse = false,
            29 => style.strikethrough = false,
            30..=37 => {
                style.fg = Some(AnsiColor::Palette {
                    index: (code - 30) as u8,
                });
            }
            39 => style.fg = None,
            40..=47 => {
                style.bg = Some(AnsiColor::Palette {
                    index: (code - 40) as u8,
                });
            }
            49 => style.bg = None,
            90..=97 => {
                style.fg = Some(AnsiColor::Palette {
                    index: (code - 90 + 8) as u8,
                });
            }
            100..=107 => {
                style.bg = Some(AnsiColor::Palette {
                    index: (code - 100 + 8) as u8,
                });
            }
            38 | 48 => {
                let is_fg = code == 38;
                if let Some((color, advance)) = parse_extended_sgr_color(&tokens[i + 1..]) {
                    if is_fg {
                        style.fg = Some(color);
                    } else {
                        style.bg = Some(color);
                    }
                    i += advance;
                }
            }
            _ => {}
        }

        i += 1;
    }
}

fn apply_colon_sgr_token(style: &mut AnsiStyle, token: &str) {
    let parts: Vec<&str> = token.split(':').collect();
    let Some(first) = parts.first().and_then(|s| s.parse::<u16>().ok()) else {
        return;
    };
    if first != 38 && first != 48 {
        return;
    }
    let is_fg = first == 38;
    let mode = parts.get(1).and_then(|s| s.parse::<u16>().ok());
    let color = match mode {
        Some(5) => parts
            .get(2)
            .and_then(|s| s.parse::<u8>().ok())
            .map(|index| AnsiColor::Indexed { index }),
        Some(2) => {
            // Supports both `38:2:r:g:b` and ISO `38:2:<cs>:r:g:b`.
            let rgb_slice = if parts.len() >= 6 {
                &parts[3..6]
            } else if parts.len() >= 5 {
                &parts[2..5]
            } else {
                &[]
            };
            if rgb_slice.len() == 3 {
                match (
                    rgb_slice[0].parse::<u8>(),
                    rgb_slice[1].parse::<u8>(),
                    rgb_slice[2].parse::<u8>(),
                ) {
                    (Ok(r), Ok(g), Ok(b)) => Some(AnsiColor::Rgb { r, g, b }),
                    _ => None,
                }
            } else {
                None
            }
        }
        _ => None,
    };

    if let Some(resolved) = color {
        if is_fg {
            style.fg = Some(resolved);
        } else {
            style.bg = Some(resolved);
        }
    }
}

fn parse_extended_sgr_color(rest: &[&str]) -> Option<(AnsiColor, usize)> {
    let mode = rest.first()?.parse::<u16>().ok()?;
    match mode {
        5 => {
            let index = rest.get(1)?.parse::<u8>().ok()?;
            Some((AnsiColor::Indexed { index }, 2))
        }
        2 => {
            let r = rest.get(1)?.parse::<u8>().ok()?;
            let g = rest.get(2)?.parse::<u8>().ok()?;
            let b = rest.get(3)?.parse::<u8>().ok()?;
            Some((AnsiColor::Rgb { r, g, b }, 4))
        }
        _ => None,
    }
}

fn handle_osc_payload(payload: &str, chunk: &mut ParsedAnsiChunk) {
    let Some((code_str, body)) = payload.split_once(';') else {
        return;
    };
    match code_str.trim() {
        "0" | "2" => {
            let title = body.trim();
            if !title.is_empty() {
                chunk.detected_title = Some(title.to_string());
            }
        }
        "7" => {
            if let Some(cwd) = parse_osc7_cwd(body) {
                chunk.detected_cwd = Some(cwd);
            }
        }
        _ => {}
    }
}

/// Extracts a local filesystem path from an OSC-7 URI (`file://host/path`).
pub fn parse_osc7_cwd(uri: &str) -> Option<String> {
    let trimmed = uri.trim();
    let rest = trimmed.strip_prefix("file://")?;
    let slash_idx = rest.find('/')?;
    let raw_path = &rest[slash_idx..];
    let decoded = percent_decode(raw_path);
    if decoded.is_empty() {
        return None;
    }

    // Normalize Windows drive URI `/C:/Users/...` -> `C:/Users/...`
    let bytes = decoded.as_bytes();
    if bytes.len() >= 3 && bytes[0] == b'/' && bytes[1].is_ascii_alphabetic() && bytes[2] == b':' {
        return Some(decoded[1..].to_string());
    }

    Some(decoded)
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2]))
        {
            decoded.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        decoded.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Detects clickable `https?://` URLs and file locations (`path:line[:col]` or `path(line,col)`).
pub fn detect_links(text: &str) -> Vec<DetectedLink> {
    let mut links = Vec::new();
    let url_links = detect_urls(text);
    let url_ranges: Vec<(usize, usize)> = url_links.iter().map(|l| (l.start, l.end)).collect();
    links.extend(url_links);

    for file_link in detect_file_links(text) {
        let overlaps_url = url_ranges
            .iter()
            .any(|&(u_start, u_end)| file_link.start < u_end && file_link.end > u_start);
        if !overlaps_url {
            links.push(file_link);
        }
    }

    links.sort_by_key(|link| link.start);
    links
}

fn detect_urls(text: &str) -> Vec<DetectedLink> {
    let mut results = Vec::new();
    let mut cursor = 0usize;

    while cursor < text.len() {
        let remainder = &text[cursor..];
        let next_https = remainder.find("https://");
        let next_http = remainder.find("http://");
        let rel_start = match (next_https, next_http) {
            (Some(a), Some(b)) => a.min(b),
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => break,
        };

        let start = cursor + rel_start;
        let tail = &text[start..];
        let mut end_rel = tail
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '`'))
            .unwrap_or(tail.len());

        // Trim common sentence punctuation from the tail of a URL.
        while end_rel > 0 {
            let last = tail[..end_rel].chars().next_back();
            let should_trim = matches!(last, Some('.' | ',' | ';' | ':' | ')' | ']' | '}' | '!'));
            if should_trim {
                if let Some(ch) = last {
                    end_rel -= ch.len_utf8();
                }
            } else {
                break;
            }
        }

        let end = start + end_rel;
        let url = &text[start..end];
        if url.len() > "http://".len() {
            results.push(DetectedLink {
                kind: DetectedLinkKind::Url,
                text: url.to_string(),
                target: url.to_string(),
                line: None,
                column: None,
                start,
                end,
            });
        }
        cursor = end.max(start + 1);
    }

    results
}

fn detect_file_links(text: &str) -> Vec<DetectedLink> {
    let mut results = Vec::new();
    let bytes = text.as_bytes();
    let mut idx = 0usize;

    while idx < bytes.len() {
        if is_token_delimiter(bytes[idx]) {
            idx += 1;
            continue;
        }
        let token_start = idx;
        while idx < bytes.len() && !is_token_delimiter(bytes[idx]) {
            idx += 1;
        }
        let token_end = idx;
        let raw_token = &text[token_start..token_end];
        if let Some((trimmed, lead_bytes)) = trim_token_wrappers(raw_token) {
            let start = token_start + lead_bytes;
            let end = start + trimmed.len();
            if let Some((target, line, column)) = parse_file_location(trimmed) {
                results.push(DetectedLink {
                    kind: DetectedLinkKind::File,
                    text: trimmed.to_string(),
                    target,
                    line: Some(line),
                    column,
                    start,
                    end,
                });
            }
        }
    }

    results
}

fn is_token_delimiter(b: u8) -> bool {
    b.is_ascii_whitespace() || matches!(b, b'"' | b'\'' | b'`' | b'<' | b'>' | b';')
}

fn trim_token_wrappers(token: &str) -> Option<(&str, usize)> {
    let mut start = 0usize;
    let mut end = token.len();

    while start < end {
        let ch = token[start..end].chars().next()?;
        if matches!(ch, '(' | '[' | '{') {
            start += ch.len_utf8();
        } else {
            break;
        }
    }

    // Do not strip a closing `)` that belongs to TypeScript `path(line,col)` syntax.
    while end > start {
        let slice = &token[start..end];
        let ch = slice.chars().next_back()?;
        let is_ts_paren = ch == ')' && has_ts_paren_location(slice);
        if !is_ts_paren && matches!(ch, ')' | ']' | '}' | ',' | '.' | ':') {
            end -= ch.len_utf8();
        } else {
            break;
        }
    }

    if start < end {
        Some((&token[start..end], start))
    } else {
        None
    }
}

fn has_ts_paren_location(s: &str) -> bool {
    let Some(inner) = s.strip_suffix(')') else {
        return false;
    };
    let Some(open_idx) = inner.rfind('(') else {
        return false;
    };
    let coords = &inner[open_idx + 1..];
    let Some((line_str, col_str)) = coords.split_once(',') else {
        return false;
    };
    !line_str.is_empty()
        && line_str.bytes().all(|b| b.is_ascii_digit())
        && !col_str.is_empty()
        && col_str.bytes().all(|b| b.is_ascii_digit())
}

fn parse_file_location(token: &str) -> Option<(String, u32, Option<u32>)> {
    if token.starts_with("http://") || token.starts_with("https://") {
        return None;
    }

    // Format 1: TypeScript `path/to/file.ts(45,12)`
    if let Some(inner) = token.strip_suffix(')')
        && let Some(open_idx) = inner.rfind('(')
    {
        let path_part = &inner[..open_idx];
        let coords = &inner[open_idx + 1..];
        if let Some((line_str, col_str)) = coords.split_once(',')
            && let (Ok(line), Ok(col)) = (line_str.parse::<u32>(), col_str.parse::<u32>())
            && line > 0
            && looks_like_file_path(path_part)
        {
            return Some((path_part.to_string(), line, Some(col)));
        }
    }

    // Format 2: `path/to/file.rs:42:13` or `path/to/file.ts:42`
    let (prefix, last_num) = split_trailing_colon_number(token)?;
    if let Some((path_part, line_num)) = split_trailing_colon_number(prefix)
        && line_num > 0
        && looks_like_file_path(path_part)
    {
        return Some((path_part.to_string(), line_num, Some(last_num)));
    }

    if last_num > 0 && looks_like_file_path(prefix) {
        return Some((prefix.to_string(), last_num, None));
    }

    None
}

fn split_trailing_colon_number(s: &str) -> Option<(&str, u32)> {
    let colon_idx = s.rfind(':')?;
    let num_str = &s[colon_idx + 1..];
    if num_str.is_empty() || !num_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let num = num_str.parse::<u32>().ok()?;
    Some((&s[..colon_idx], num))
}

fn looks_like_file_path(candidate: &str) -> bool {
    if candidate.is_empty() || candidate.len() > 512 {
        return false;
    }
    // Reject pure digits / timestamps like `12:34`
    if candidate
        .bytes()
        .all(|b| b.is_ascii_digit() || b == b':' || b == b'-')
    {
        return false;
    }
    let file_name = candidate.rsplit(['/', '\\']).next().unwrap_or(candidate);
    let Some((_, ext)) = file_name.rsplit_once('.') else {
        return false;
    };
    if ext.is_empty() || ext.len() > 10 || !ext.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return false;
    }
    // Require either a path separator or a known source/config extension.
    candidate.contains('/') || candidate.contains('\\') || is_common_code_extension(ext)
}

fn is_common_code_extension(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "rs" | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "mjs"
            | "cjs"
            | "html"
            | "css"
            | "scss"
            | "json"
            | "toml"
            | "md"
            | "yaml"
            | "yml"
            | "sql"
            | "py"
            | "go"
            | "sh"
            | "zsh"
            | "bash"
            | "xml"
            | "c"
            | "h"
            | "cpp"
            | "hpp"
            | "java"
            | "kt"
            | "swift"
            | "vue"
            | "svelte"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_16_color_bold_italic_underline_and_reset() {
        let input = "\x1b[1;3;4;31mError\x1b[0m plain \x1b[92;44mOK\x1b[m";
        let parsed = parse_ansi(input);

        assert_eq!(parsed.plain_text, "Error plain OK");
        assert_eq!(parsed.spans.len(), 3);

        assert_eq!(parsed.spans[0].text, "Error");
        assert!(parsed.spans[0].bold);
        assert!(parsed.spans[0].italic);
        assert!(parsed.spans[0].underline);
        assert_eq!(parsed.spans[0].fg, Some(AnsiColor::Palette { index: 1 }));

        assert_eq!(parsed.spans[1].text, " plain ");
        assert!(!parsed.spans[1].bold);
        assert_eq!(parsed.spans[1].fg, None);

        assert_eq!(parsed.spans[2].text, "OK");
        assert_eq!(parsed.spans[2].fg, Some(AnsiColor::Palette { index: 10 }));
        assert_eq!(parsed.spans[2].bg, Some(AnsiColor::Palette { index: 4 }));
    }

    #[test]
    fn parses_256_color_and_24_bit_truecolor() {
        let input = "\x1b[38;5;208mOrange\x1b[48;2;16;32;48mTrue\x1b[38:2:255:128:64mColon\x1b[0m";
        let parsed = parse_ansi(input);

        assert_eq!(parsed.plain_text, "OrangeTrueColon");
        assert_eq!(parsed.spans.len(), 3);
        assert_eq!(parsed.spans[0].fg, Some(AnsiColor::Indexed { index: 208 }));
        assert_eq!(
            parsed.spans[1].bg,
            Some(AnsiColor::Rgb {
                r: 16,
                g: 32,
                b: 48
            })
        );
        assert_eq!(
            parsed.spans[2].fg,
            Some(AnsiColor::Rgb {
                r: 255,
                g: 128,
                b: 64
            })
        );
    }

    #[test]
    fn preserves_escape_sequences_split_across_chunks() {
        let mut parser = AnsiParser::new();
        let first = parser.parse_chunk("hello \x1b[38;2;10;");
        assert_eq!(first.plain_text, "hello ");

        let second = parser.parse_chunk("20;30mworld\x1b[0m");
        assert_eq!(second.plain_text, "world");
        assert_eq!(second.spans.len(), 1);
        assert_eq!(
            second.spans[0].fg,
            Some(AnsiColor::Rgb {
                r: 10,
                g: 20,
                b: 30
            })
        );
    }

    #[test]
    fn extracts_osc7_cwd_and_osc_titles_with_bel_and_st() {
        let bel = "\x1b]7;file://MacBook/Users/dev/my%20project\x07\x1b]2;zsh - dev\x07prompt$ ";
        let parsed_bel = parse_ansi(bel);
        assert_eq!(
            parsed_bel.detected_cwd.as_deref(),
            Some("/Users/dev/my project")
        );
        assert_eq!(parsed_bel.detected_title.as_deref(), Some("zsh - dev"));
        assert_eq!(parsed_bel.plain_text, "prompt$ ");

        let st = "\x1b]7;file://WINHOST/C:/Users/dev/repo\x1b\\\x1b]0;pwsh\x1b\\ready";
        let parsed_st = parse_ansi(st);
        assert_eq!(parsed_st.detected_cwd.as_deref(), Some("C:/Users/dev/repo"));
        assert_eq!(parsed_st.detected_title.as_deref(), Some("pwsh"));
        assert_eq!(parsed_st.plain_text, "ready");
    }

    #[test]
    fn detects_cargo_typescript_vitest_stacktrace_paths_and_urls() {
        let sample = "\
error[E0308]: mismatched types\n\
  --> crates/dc-shell/src/pty.rs:42:13\n\
TS2322 at packages/shell-console/src/shell-console.component.ts(108,5)\n\
    at runTest (/Users/dev/app/src/app.spec.ts:19:7)\n\
Windows: C:\\repo\\src\\index.ts:12:4\n\
Docs: https://docs.rs/portable-pty/0.9.0/portable_pty/ (see also http://localhost:1460/shell).\n\
Time: 12:34:56 should not match.";

        let links = detect_links(sample);

        let cargo_link = links
            .iter()
            .find(|l| l.target == "crates/dc-shell/src/pty.rs")
            .expect("cargo link");
        assert_eq!(cargo_link.kind, DetectedLinkKind::File);
        assert_eq!(cargo_link.line, Some(42));
        assert_eq!(cargo_link.column, Some(13));

        let ts_link = links
            .iter()
            .find(|l| l.target == "packages/shell-console/src/shell-console.component.ts")
            .expect("ts paren link");
        assert_eq!(ts_link.line, Some(108));
        assert_eq!(ts_link.column, Some(5));

        let stack_link = links
            .iter()
            .find(|l| l.target == "/Users/dev/app/src/app.spec.ts")
            .expect("stacktrace link");
        assert_eq!(stack_link.line, Some(19));
        assert_eq!(stack_link.column, Some(7));

        let win_link = links
            .iter()
            .find(|l| l.target == "C:\\repo\\src\\index.ts")
            .expect("windows path link");
        assert_eq!(win_link.line, Some(12));
        assert_eq!(win_link.column, Some(4));

        assert!(links.iter().any(|l| {
            l.kind == DetectedLinkKind::Url
                && l.target == "https://docs.rs/portable-pty/0.9.0/portable_pty/"
        }));
        assert!(links.iter().any(|l| {
            l.kind == DetectedLinkKind::Url && l.target == "http://localhost:1460/shell"
        }));
        assert!(!links.iter().any(|l| l.text.contains("12:34:56")));
    }

    #[test]
    fn handles_invalid_escape_sequences_followed_by_multibyte_utf8_without_panicking() {
        let parsed1 = parse_ansi("\x1b\u{00E4}hello");
        assert!(parsed1.plain_text.contains('\u{00E4}'));
        assert!(parsed1.plain_text.contains("hello"));

        let parsed2 = parse_ansi("\x1b(\u{00E4}world");
        assert!(parsed2.plain_text.contains('\u{00E4}'));
        assert!(parsed2.plain_text.contains("world"));

        let parsed3 = parse_ansi("before\x1b\u{20AC}\x1b(\u{20AC}after");
        assert!(parsed3.plain_text.contains("before"));
        assert!(parsed3.plain_text.contains("after"));
    }

    #[test]
    fn long_osc_sequence_over_4096_bytes_preserves_trailing_text_and_osc7() {
        let mut parser = AnsiParser::new();
        let big_payload = "A".repeat(6000);
        // Split an overlong OSC-52 payload across two chunks, followed by real text + OSC-7 CWD.
        let chunk1 = format!("prefix\x1b]52;c;{}", &big_payload[..4500]);
        let chunk2 = format!(
            "{}\x07trailing-ok\x1b]7;file://localhost/tmp/after-osc52\x07",
            &big_payload[4500..]
        );

        let p1 = parser.parse_chunk(&chunk1);
        assert_eq!(p1.plain_text, "prefix");

        let p2 = parser.parse_chunk(&chunk2);
        assert_eq!(p2.plain_text, "trailing-ok");
        assert_eq!(p2.detected_cwd.as_deref(), Some("/tmp/after-osc52"));
    }
}
