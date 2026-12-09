use super::*;

pub(super) fn parse_json(slices: &[LineSlice<'_>], text: &str) -> Vec<AstNode> {
    struct JsonContainer {
        kind: AstNodeKind,
        start_line: usize,
        start_col: usize,
        start_byte: usize,
        pending_key: Option<(String, usize, usize, usize)>,
        children: Vec<AstNode>,
    }

    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut stack: Vec<JsonContainer> = Vec::new();
    let mut roots: Vec<AstNode> = Vec::new();
    let mut i = 0;

    while i < len {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // JSONC comments
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(len);
            continue;
        }

        if b == b'{' || b == b'[' {
            let (line, col) = byte_to_line_col(slices, i);
            stack.push(JsonContainer {
                kind: if b == b'{' {
                    AstNodeKind::JsonObject
                } else {
                    AstNodeKind::JsonArray
                },
                start_line: line,
                start_col: col,
                start_byte: i,
                pending_key: None,
                children: Vec::new(),
            });
            i += 1;
            continue;
        }

        if b == b'}' || b == b']' {
            if let Some(container) = stack.pop() {
                let (end_line, end_col) = byte_to_line_col(slices, i);
                let container_sig = if container.kind == AstNodeKind::JsonObject {
                    format!("{{{}}}", container.children.len())
                } else {
                    format!("[{}]", container.children.len())
                };
                if let Some(parent) = stack.last_mut() {
                    if let Some((key, k_line, k_col, k_byte)) = parent.pending_key.take() {
                        parent.children.push(AstNode {
                            id: 0,
                            kind: AstNodeKind::JsonPair,
                            name: Some(key),
                            signature: Some(container_sig),
                            start_line: k_line,
                            end_line,
                            start_col: k_col,
                            end_col: end_col + 1,
                            start_byte: k_byte,
                            end_byte: i + 1,
                            children: container.children,
                        });
                    } else {
                        parent.children.push(AstNode {
                            id: 0,
                            kind: container.kind,
                            name: None,
                            signature: Some(container_sig),
                            start_line: container.start_line,
                            end_line,
                            start_col: container.start_col,
                            end_col: end_col + 1,
                            start_byte: container.start_byte,
                            end_byte: i + 1,
                            children: container.children,
                        });
                    }
                } else {
                    roots.push(AstNode {
                        id: 0,
                        kind: container.kind,
                        name: None,
                        signature: Some(container_sig),
                        start_line: container.start_line,
                        end_line,
                        start_col: container.start_col,
                        end_col: end_col + 1,
                        start_byte: container.start_byte,
                        end_byte: i + 1,
                        children: container.children,
                    });
                }
            }
            i += 1;
            continue;
        }

        if b == b'"' {
            let start = i;
            i += 1;
            let mut closed = false;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'"' {
                    i += 1;
                    closed = true;
                    break;
                }
                i += 1;
            }
            let content_end = if closed {
                i.saturating_sub(1).max(start + 1)
            } else {
                i
            };
            let raw_str = &text[start + 1..content_end];
            let mut look = i;
            while look < len && bytes[look].is_ascii_whitespace() {
                look += 1;
            }
            if look < len && bytes[look] == b':' {
                let (line, col) = byte_to_line_col(slices, start);
                if let Some(parent) = stack.last_mut()
                    && parent.kind == AstNodeKind::JsonObject
                {
                    parent.pending_key = Some((raw_str.to_owned(), line, col, start));
                }
                i = look + 1;
            } else if let Some(parent) = stack.last_mut()
                && let Some((key, k_line, k_col, k_byte)) = parent.pending_key.take()
            {
                let (end_line, end_col) = byte_to_line_col(slices, i.saturating_sub(1));
                parent.children.push(AstNode {
                    id: 0,
                    kind: AstNodeKind::JsonPair,
                    name: Some(key),
                    signature: Some("string".to_owned()),
                    start_line: k_line,
                    end_line,
                    start_col: k_col,
                    end_col: end_col + 1,
                    start_byte: k_byte,
                    end_byte: i,
                    children: Vec::new(),
                });
            }
            continue;
        }

        // Primitive value after a pending object key (number, boolean, null)
        if b != b',' && b != b':' {
            let start = i;
            while i < len && !matches!(bytes[i], b',' | b'}' | b']' | b'\n' | b'\r') {
                i += 1;
            }
            let val = text[start..i].trim();
            if !val.is_empty()
                && let Some(parent) = stack.last_mut()
                && let Some((key, k_line, k_col, k_byte)) = parent.pending_key.take()
            {
                let (end_line, end_col) = byte_to_line_col(slices, i.saturating_sub(1));
                parent.children.push(AstNode {
                    id: 0,
                    kind: AstNodeKind::JsonPair,
                    name: Some(key),
                    signature: Some(val.to_owned()),
                    start_line: k_line,
                    end_line,
                    start_col: k_col,
                    end_col: end_col + 1,
                    start_byte: k_byte,
                    end_byte: i,
                    children: Vec::new(),
                });
            }
            continue;
        }

        i += 1;
    }

    roots
}

pub(super) fn parse_markup(
    slices: &[LineSlice<'_>],
    text: &str,
    html_void_elements: bool,
) -> Vec<AstNode> {
    struct OpenTag {
        name: String,
        signature: Option<String>,
        start_line: usize,
        start_col: usize,
        start_byte: usize,
        children: Vec<AstNode>,
    }

    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut stack: Vec<OpenTag> = Vec::new();
    let mut roots: Vec<AstNode> = Vec::new();
    let mut i = 0;

    while i < len {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }

        // HTML/XML comment <!-- ... -->
        if text[i..].starts_with("<!--") {
            let close = text[i + 4..]
                .find("-->")
                .map(|p| i + 4 + p + 3)
                .unwrap_or(len);
            i = close;
            continue;
        }
        // CDATA <![CDATA[ ... ]]>
        if text[i..].starts_with("<![CDATA[") {
            let close = text[i + 9..]
                .find("]]>")
                .map(|p| i + 9 + p + 3)
                .unwrap_or(len);
            i = close;
            continue;
        }
        // Processing instruction <?...?> or doctype <!...>
        if i + 1 < len && (bytes[i + 1] == b'?' || bytes[i + 1] == b'!') {
            let close = find_tag_close(bytes, i + 2).unwrap_or(len);
            i = close;
            continue;
        }

        let Some(tag_end) = find_tag_close(bytes, i + 1) else {
            break;
        };
        let raw_tag = &text[i + 1..tag_end.saturating_sub(1)];
        let trimmed_tag = raw_tag.trim();
        if trimmed_tag.is_empty() {
            i = tag_end;
            continue;
        }

        if let Some(closing_rest) = trimmed_tag.strip_prefix('/') {
            let close_name = take_tag_name(closing_rest.trim_start());
            if !close_name.is_empty()
                && let Some(pos) = stack
                    .iter()
                    .rposition(|open| open.name.eq_ignore_ascii_case(close_name))
            {
                let (end_line, end_col) = byte_to_line_col(slices, tag_end.saturating_sub(1));
                while stack.len() > pos {
                    if let Some(popped) = stack.pop() {
                        let node = AstNode {
                            id: 0,
                            kind: AstNodeKind::Tag,
                            name: Some(popped.name),
                            signature: popped.signature,
                            start_line: popped.start_line,
                            end_line,
                            start_col: popped.start_col,
                            end_col: end_col + 1,
                            start_byte: popped.start_byte,
                            end_byte: tag_end,
                            children: popped.children,
                        };
                        if let Some(parent) = stack.last_mut() {
                            parent.children.push(node);
                        } else {
                            roots.push(node);
                        }
                    }
                }
            }
            i = tag_end;
            continue;
        }

        let tag_name = take_tag_name(trimmed_tag);
        if tag_name.is_empty() {
            i = tag_end;
            continue;
        }
        let self_closing =
            trimmed_tag.ends_with('/') || (html_void_elements && is_html_void_tag(tag_name));
        let attr_slice = &trimmed_tag[tag_name.len()..];
        let signature = extract_tag_signature(attr_slice);
        let (start_line, start_col) = byte_to_line_col(slices, i);

        if self_closing {
            let (end_line, end_col) = byte_to_line_col(slices, tag_end.saturating_sub(1));
            let node = AstNode {
                id: 0,
                kind: AstNodeKind::Tag,
                name: Some(tag_name.to_owned()),
                signature,
                start_line,
                end_line,
                start_col,
                end_col: end_col + 1,
                start_byte: i,
                end_byte: tag_end,
                children: Vec::new(),
            };
            if let Some(parent) = stack.last_mut() {
                parent.children.push(node);
            } else {
                roots.push(node);
            }
        } else {
            stack.push(OpenTag {
                name: tag_name.to_owned(),
                signature,
                start_line,
                start_col,
                start_byte: i,
                children: Vec::new(),
            });
        }

        i = tag_end;
    }

    // Close any unclosed tags cleanly at EOF.
    let eof_line = slices.len().max(1);
    let eof_col = slices.last().map(|s| s.text.chars().count()).unwrap_or(0);
    while let Some(popped) = stack.pop() {
        let node = AstNode {
            id: 0,
            kind: AstNodeKind::Tag,
            name: Some(popped.name),
            signature: popped.signature,
            start_line: popped.start_line,
            end_line: eof_line,
            start_col: popped.start_col,
            end_col: eof_col,
            start_byte: popped.start_byte,
            end_byte: len,
            children: popped.children,
        };
        if let Some(parent) = stack.last_mut() {
            parent.children.push(node);
        } else {
            roots.push(node);
        }
    }

    roots
}

pub(super) fn parse_markdown(slices: &[LineSlice<'_>]) -> Vec<AstNode> {
    struct OpenHeading {
        level: usize,
        node: AstNode,
    }

    let mut stack: Vec<OpenHeading> = Vec::new();
    let mut roots: Vec<AstNode> = Vec::new();
    let mut fence_start: Option<(usize, usize, usize, String)> = None;

    let close_heading = |item: OpenHeading,
                         end_line: usize,
                         end_col: usize,
                         end_byte: usize,
                         stack: &mut Vec<OpenHeading>,
                         roots: &mut Vec<AstNode>| {
        let mut node = item.node;
        node.end_line = end_line.max(node.start_line);
        node.end_col = end_col;
        node.end_byte = end_byte.max(node.start_byte);
        if let Some(parent) = stack.last_mut() {
            parent.node.children.push(node);
        } else {
            roots.push(node);
        }
    };

    for slice in slices {
        let trimmed = slice.text.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let marker = &trimmed[..3];
            if let Some((f_line, f_col, f_byte, f_marker)) = &fence_start {
                if trimmed.starts_with(f_marker.as_str()) {
                    let fence_node = AstNode {
                        id: 0,
                        kind: AstNodeKind::CodeFence,
                        name: None,
                        signature: Some(f_marker.clone()),
                        start_line: *f_line,
                        end_line: slice.line_number,
                        start_col: *f_col,
                        end_col: slice.text.chars().count(),
                        start_byte: *f_byte,
                        end_byte: slice.end_byte,
                        children: Vec::new(),
                    };
                    if let Some(parent) = stack.last_mut() {
                        parent.node.children.push(fence_node);
                    } else {
                        roots.push(fence_node);
                    }
                    fence_start = None;
                }
            } else {
                let start_col = leading_whitespace(slice.text).chars().count();
                fence_start = Some((
                    slice.line_number,
                    start_col,
                    slice.start_byte,
                    marker.to_owned(),
                ));
            }
            continue;
        }

        if fence_start.is_some() {
            continue;
        }

        if let Some((level, title)) = parse_atx_heading(trimmed) {
            let prev_line = slice.line_number.saturating_sub(1);
            let prev_slice = prev_line.checked_sub(1).and_then(|idx| slices.get(idx));
            let prev_end_col = prev_slice.map(|s| s.text.chars().count()).unwrap_or(0);
            let prev_end_byte = prev_slice.map(|s| s.end_byte).unwrap_or(slice.start_byte);

            while let Some(top) = stack.last() {
                if top.level >= level {
                    if let Some(popped) = stack.pop() {
                        close_heading(
                            popped,
                            prev_line,
                            prev_end_col,
                            prev_end_byte,
                            &mut stack,
                            &mut roots,
                        );
                    }
                } else {
                    break;
                }
            }

            let start_col = leading_whitespace(slice.text).chars().count();
            stack.push(OpenHeading {
                level,
                node: AstNode {
                    id: 0,
                    kind: AstNodeKind::Heading,
                    name: Some(title.to_owned()),
                    signature: Some(format!("H{level}")),
                    start_line: slice.line_number,
                    end_line: slice.line_number,
                    start_col,
                    end_col: slice.text.chars().count(),
                    start_byte: slice.start_byte,
                    end_byte: slice.end_byte,
                    children: Vec::new(),
                },
            });
        }
    }

    let last_line = slices.len().max(1);
    let last_col = slices.last().map(|s| s.text.chars().count()).unwrap_or(0);
    let last_byte = slices.last().map(|s| s.end_byte).unwrap_or(0);

    while let Some(popped) = stack.pop() {
        close_heading(
            popped, last_line, last_col, last_byte, &mut stack, &mut roots,
        );
    }

    roots
}

pub(super) fn parse_atx_heading(trimmed: &str) -> Option<(usize, &str)> {
    let level = trimmed.bytes().take_while(|&b| b == b'#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    let rest = &trimmed[level..];
    if !rest.is_empty() && !rest.starts_with([' ', '\t']) {
        return None;
    }
    let title = rest.trim().trim_end_matches('#').trim();
    if title.is_empty() {
        None
    } else {
        Some((level, title))
    }
}
