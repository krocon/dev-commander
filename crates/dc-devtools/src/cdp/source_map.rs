use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::Value;

/// Simple per-script source-map hint mapping generated lines to workspace source lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceMapHint {
    pub original_file: String,
    pub line_offset: i32,
}

/// Decoded Source Map v3 segment on a single generated line (0-based positions).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SourceMapSegment {
    generated_col: u32,
    source_idx: usize,
    original_line: u32,
    original_col: u32,
}

/// Parsed subset of a standard Source Map v3 document for stack-frame resolution.
#[derive(Debug, Clone)]
pub(super) struct ParsedSourceMap {
    sources: Vec<String>,
    lines: Vec<Vec<SourceMapSegment>>,
}

impl ParsedSourceMap {
    pub(super) fn parse_json(raw: &str) -> DcResult<Self> {
        let value: Value = serde_json::from_str(raw).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Invalid source map JSON: {err}"),
            )
        })?;
        let source_root = value
            .get("sourceRoot")
            .and_then(Value::as_str)
            .unwrap_or("");
        let sources = value
            .get("sources")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(|src| {
                        if source_root.is_empty() {
                            src.to_owned()
                        } else {
                            format!(
                                "{}/{}",
                                source_root.trim_end_matches('/'),
                                src.trim_start_matches('/')
                            )
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let mappings = value.get("mappings").and_then(Value::as_str).unwrap_or("");
        let lines = decode_vlq_mappings(mappings)?;
        Ok(Self { sources, lines })
    }

    /// Resolves a 1-based generated `(line, column)` to `(original_file, 1-based line, 1-based col)`.
    pub(super) fn resolve(&self, line_1based: u32, col_1based: u32) -> Option<(String, u32, u32)> {
        let line_idx = line_1based.checked_sub(1)? as usize;
        let target_col = col_1based.saturating_sub(1);
        let segments = self.lines.get(line_idx)?;
        if segments.is_empty() {
            return None;
        }
        let mut best = segments[0];
        for seg in segments {
            if seg.generated_col <= target_col {
                best = *seg;
            } else {
                break;
            }
        }
        let file = self.sources.get(best.source_idx)?.clone();
        Some((file, best.original_line + 1, best.original_col + 1))
    }
}

/// Decodes Source Map v3 Base64-VLQ `mappings` string into per-line segments.
fn decode_vlq_mappings(mappings: &str) -> DcResult<Vec<Vec<SourceMapSegment>>> {
    let mut lines = Vec::new();
    let mut prev_source: i64 = 0;
    let mut prev_orig_line: i64 = 0;
    let mut prev_orig_col: i64 = 0;

    for raw_line in mappings.split(';') {
        let mut prev_gen_col: i64 = 0;
        let mut line_segments = Vec::new();
        for segment_str in raw_line.split(',') {
            if segment_str.is_empty() {
                continue;
            }
            let fields = decode_vlq_segment(segment_str)?;
            if fields.is_empty() {
                continue;
            }
            prev_gen_col += fields[0];
            if fields.len() >= 4 {
                prev_source += fields[1];
                prev_orig_line += fields[2];
                prev_orig_col += fields[3];
                if prev_gen_col >= 0
                    && prev_source >= 0
                    && prev_orig_line >= 0
                    && prev_orig_col >= 0
                {
                    line_segments.push(SourceMapSegment {
                        generated_col: prev_gen_col as u32,
                        source_idx: prev_source as usize,
                        original_line: prev_orig_line as u32,
                        original_col: prev_orig_col as u32,
                    });
                }
            }
        }
        lines.push(line_segments);
    }

    Ok(lines)
}

fn decode_vlq_segment(input: &str) -> DcResult<Vec<i64>> {
    let mut out = Vec::with_capacity(5);
    let mut shift = 0u32;
    let mut result = 0u64;

    for byte in input.bytes() {
        let digit = base64_vlq_value(byte).ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!(
                    "Invalid Base64 VLQ character in source map: {}",
                    byte as char
                ),
            )
        })?;
        let continuation = (digit & 32) != 0;
        let payload = u64::from(digit & 31);
        result |= payload.checked_shl(shift).ok_or_else(|| {
            DcError::new(
                DcErrorCode::InvalidInput,
                "VLQ shift overflow in source map",
            )
        })?;
        shift += 5;

        if !continuation {
            let is_neg = (result & 1) == 1;
            let magnitude = (result >> 1) as i64;
            out.push(if is_neg { -magnitude } else { magnitude });
            result = 0;
            shift = 0;
        }
    }

    Ok(out)
}

fn base64_vlq_value(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}
