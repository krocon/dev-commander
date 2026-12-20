use super::{AnsiColor, AnsiStyle, ParsedAnsiChunk};

pub(super) enum EscapeAction<'a> {
    Sgr(&'a str),
    Osc(&'a str),
    Ignore,
}

pub(super) enum EscapeOutcome<'a> {
    Complete {
        consumed: usize,
        action: EscapeAction<'a>,
    },
    Incomplete,
    Invalid {
        consumed: usize,
    },
}

pub(super) fn parse_escape_sequence(slice: &str) -> EscapeOutcome<'_> {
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

pub(super) fn normalize_control_chars(segment: &str) -> String {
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

pub(super) fn apply_sgr_params(style: &mut AnsiStyle, raw_params: &str) {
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

pub(super) fn handle_osc_payload(payload: &str, chunk: &mut ParsedAnsiChunk) {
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
