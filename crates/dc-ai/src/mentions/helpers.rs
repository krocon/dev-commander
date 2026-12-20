use crate::agent::{AiIgnoreRules, redact_agent_secrets};
use crate::models::{ContextItem, ContextItemKind, estimate_context_tokens};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::fs;
use std::path::{Path, PathBuf};

/// Applies secret redaction AND explicit, non-silent UTF-8 truncation with token estimation.
pub fn build_sanitized_text_item(
    id: String,
    kind: ContextItemKind,
    label: String,
    path: Option<String>,
    raw_content: &str,
    max_bytes: usize,
) -> ContextItem {
    let (redacted, redacted_secrets) = redact_agent_secrets(raw_content);
    let orig_bytes = redacted.len();

    let (final_content, truncated, original_bytes, truncation_notice) = if orig_bytes > max_bytes {
        let mut cut = max_bytes;
        while cut > 0 && !redacted.is_char_boundary(cut) {
            cut -= 1;
        }
        let orig_toks = estimate_context_tokens(&redacted);
        let kept = &redacted[..cut];
        let kept_toks = estimate_context_tokens(kept);
        let notice = format!(
            "Truncated from {} bytes (~{} tokens) to {} bytes (~{} tokens)",
            orig_bytes, orig_toks, cut, kept_toks
        );
        let content_with_notice = format!("{kept}\n\n... [{notice}]");
        (content_with_notice, true, Some(orig_bytes), Some(notice))
    } else {
        (redacted, false, None, None)
    };

    let byte_len = final_content.len();
    let token_estimate = estimate_context_tokens(&final_content);

    ContextItem {
        id,
        kind,
        label,
        path,
        content: final_content,
        byte_len,
        token_estimate,
        truncated,
        original_bytes,
        truncation_notice,
        redacted_secrets,
        mime_type: None,
        image_base64: None,
        included: true,
    }
}

/// Removes any unified diff `diff --git a/... b/...` section whose file path matches `.dcaiignore`.
pub fn filter_unified_diff_by_ignore(diff: &str, ignore: &AiIgnoreRules) -> (String, usize) {
    if diff.is_empty() {
        return (String::new(), 0);
    }
    let mut kept = String::new();
    let mut current_section = String::new();
    let mut current_ignored = false;
    let mut skipped_files = 0usize;

    let flush = |section: &mut String, ignored: bool, kept: &mut String, skipped: &mut usize| {
        if section.is_empty() {
            return;
        }
        if ignored {
            *skipped += 1;
        } else {
            kept.push_str(section);
        }
        section.clear();
    };

    for line in diff.split_inclusive('\n') {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            flush(
                &mut current_section,
                current_ignored,
                &mut kept,
                &mut skipped_files,
            );
            let mut paths = Vec::new();
            if let Some((a_part, b_part)) = rest.trim().split_once(" b/") {
                paths.push(a_part.trim_start_matches("a/").trim_matches('"'));
                paths.push(b_part.trim_matches('"'));
            }
            current_ignored = paths.iter().any(|p| ignore.is_ignored(p));
        }
        current_section.push_str(line);
    }
    flush(
        &mut current_section,
        current_ignored,
        &mut kept,
        &mut skipped_files,
    );
    (kept, skipped_files)
}

pub(super) fn require_workspace(workspace_root: Option<&Path>) -> DcResult<&Path> {
    let ws = workspace_root.ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidPath,
            "An open workspace is required to resolve this @-mention",
        )
    })?;
    if !ws.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace root directory does not exist",
            ws,
        ));
    }
    Ok(ws)
}

pub(super) fn to_workspace_rel(workspace_root: Option<&Path>, raw: &str) -> String {
    let p = Path::new(raw);
    if let Some(ws) = workspace_root {
        if let Ok(stripped) = p.strip_prefix(ws) {
            return stripped.to_string_lossy().replace('\\', "/");
        }
        if let (Ok(cws), Ok(cp)) = (dc_core::canonicalize(ws), dc_core::canonicalize(p))
            && let Ok(stripped) = cp.strip_prefix(&cws)
        {
            return stripped.to_string_lossy().replace('\\', "/");
        }
    }
    raw.replace('\\', "/").trim_start_matches("./").to_string()
}

pub(super) fn walk_workspace_rel_entries(
    ws: &Path,
    ignore: &AiIgnoreRules,
    dirs_only: bool,
    limit: usize,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![ws.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if out.len() >= limit {
            break;
        }
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        let mut children: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        children.sort();
        for child in children {
            if out.len() >= limit {
                break;
            }
            let name = child.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if matches!(
                name,
                ".git" | "node_modules" | "target" | "dist" | ".angular"
            ) {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&child) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            let rel = to_workspace_rel(Some(ws), &child.to_string_lossy());
            if ignore.is_ignored(&rel) {
                continue;
            }
            if meta.is_dir() {
                if dirs_only {
                    out.push(rel);
                }
                stack.push(child);
            } else if !dirs_only && meta.is_file() {
                out.push(rel);
            }
        }
    }
    out.sort();
    out
}

pub(super) fn fuzzy_matches(haystack: &str, needle_lower: &str) -> bool {
    let h = haystack.to_ascii_lowercase();
    if h.contains(needle_lower) {
        return true;
    }
    let mut chars = h.chars();
    for nc in needle_lower.chars() {
        if !chars.any(|hc| hc == nc) {
            return false;
        }
    }
    true
}

pub(super) fn strip_html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let mut in_tag = false;
    let mut in_script_or_style = false;
    let lower = html.to_ascii_lowercase();
    let bytes = html.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if !in_tag && bytes[i] == b'<' {
            if lower[i..].starts_with("<script") || lower[i..].starts_with("<style") {
                in_script_or_style = true;
            } else if lower[i..].starts_with("</script") || lower[i..].starts_with("</style") {
                in_script_or_style = false;
            }
            in_tag = true;
            i += 1;
            continue;
        }
        if in_tag {
            if bytes[i] == b'>' {
                in_tag = false;
                if !in_script_or_style && !out.ends_with([' ', '\n']) {
                    out.push(' ');
                }
            }
            i += 1;
            continue;
        }
        if let Some(ch) = html[i..].chars().next() {
            if !in_script_or_style {
                out.push(ch);
            }
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn sniff_image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 8 && bytes[..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        return Some("image/png");
    }
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return Some("image/jpeg");
    }
    if bytes.len() >= 6 && (&bytes[..6] == b"GIF87a" || &bytes[..6] == b"GIF89a") {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    None
}

pub(super) fn encode_base64_standard(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 {
            u32::from(chunk[1])
        } else {
            0
        };
        let b2 = if chunk.len() > 2 {
            u32::from(chunk[2])
        } else {
            0
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

pub(super) fn decode_base64_standard(input: &str) -> Option<Vec<u8>> {
    let cleaned: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !cleaned.len().is_multiple_of(4) {
        return None;
    }
    let val = |b: u8| -> Option<u32> {
        match b {
            b'A'..=b'Z' => Some(u32::from(b - b'A')),
            b'a'..=b'z' => Some(u32::from(b - b'a' + 26)),
            b'0'..=b'9' => Some(u32::from(b - b'0' + 52)),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(cleaned.len() / 4 * 3);
    for chunk in cleaned.as_chunks::<4>().0 {
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        let pad1 = chunk[2] == b'=';
        let pad2 = chunk[3] == b'=';
        let c = if pad1 { 0 } else { val(chunk[2])? };
        let d = if pad2 { 0 } else { val(chunk[3])? };
        let triple = (a << 18) | (b << 12) | (c << 6) | d;
        out.push(((triple >> 16) & 0xFF) as u8);
        if !pad1 {
            out.push(((triple >> 8) & 0xFF) as u8);
        }
        if !pad2 {
            out.push((triple & 0xFF) as u8);
        }
    }
    Some(out)
}
