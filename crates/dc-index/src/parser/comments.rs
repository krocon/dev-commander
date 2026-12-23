pub(crate) fn strip_c_style_comments_line(
    line: &str,
    in_block_comment: &mut bool,
    is_rust: bool,
) -> String {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut out = String::with_capacity(len);
    let mut quote: Option<u8> = None;

    while i < len {
        if *in_block_comment {
            if i + 1 < len && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                *in_block_comment = false;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if let Some(q) = quote {
            if bytes[i] == b'\\' && i + 1 < len {
                out.push(bytes[i] as char);
                if let Some(ch) = line[i + 1..].chars().next() {
                    out.push(ch);
                    i += 1 + ch.len_utf8();
                } else {
                    i += 1;
                }
                continue;
            }
            if bytes[i] == q {
                quote = None;
            }
            if let Some(ch) = line[i..].chars().next() {
                out.push(ch);
                i += ch.len_utf8();
            } else {
                break;
            }
            continue;
        }
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            break;
        }
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            *in_block_comment = true;
            i += 2;
            continue;
        }
        if is_rust {
            if bytes[i] == b'"' {
                quote = Some(b'"');
            } else if bytes[i] == b'\''
                && let Some(char_lit_end) = rust_char_literal_end(bytes, i)
            {
                out.push_str(&line[i..char_lit_end]);
                i = char_lit_end;
                continue;
            }
        } else if bytes[i] == b'"' || bytes[i] == b'\'' || bytes[i] == b'`' {
            quote = Some(bytes[i]);
        }
        if let Some(ch) = line[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

/// If `bytes[start]` is `'` and starts a Rust char literal (not a lifetime), returns the byte index after the closing `'`.
pub(crate) fn rust_char_literal_end(bytes: &[u8], start: usize) -> Option<usize> {
    let len = bytes.len();
    if start + 2 >= len || bytes[start] != b'\'' {
        return None;
    }
    if bytes[start + 1] == b'\\' {
        let mut j = start + 2;
        while j < len && j <= start + 12 {
            if bytes[j] == b'\'' && j > start + 2 {
                return Some(j + 1);
            }
            if bytes[j] == b'\n' || bytes[j] == b'\r' {
                return None;
            }
            j += 1;
        }
        return None;
    }
    let j = start + 1;
    if bytes[j] != b'\'' && bytes[j] != b'\n' && bytes[j] != b'\r' {
        let char_len = if bytes[j] < 0x80 {
            1
        } else if bytes[j] & 0xE0 == 0xC0 {
            2
        } else if bytes[j] & 0xF0 == 0xE0 {
            3
        } else {
            4
        };
        let end = j + char_len;
        if end < len && bytes[end] == b'\'' {
            return Some(end + 1);
        }
    }
    None
}

pub(crate) fn strip_c_style_comments_preserve_lines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_block = false;
    for (idx, line) in text.lines().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        out.push_str(&strip_c_style_comments_line(line, &mut in_block, false));
    }
    out
}

pub(crate) fn count_brace_delta(code_without_comments: &str, is_rust: bool) -> i32 {
    let bytes = code_without_comments.as_bytes();
    let mut delta: i32 = 0;
    let mut quote: Option<u8> = None;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
        } else if is_rust && b == b'\'' {
            if let Some(end) = rust_char_literal_end(bytes, i) {
                i = end;
                continue;
            }
        } else {
            match b {
                b'"' => quote = Some(b),
                b'\'' | b'`' if !is_rust => quote = Some(b),
                b'{' => delta += 1,
                b'}' => delta -= 1,
                _ => {}
            }
        }
        i += 1;
    }
    delta
}
