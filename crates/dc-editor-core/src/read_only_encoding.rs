//! Read-only buffer policy, extended encoding conversion with loss detection,
//! and large-file protection guardrails (Prompt 035).

use encoding_rs::{
    EUC_KR, EncoderResult, Encoding, GB18030, SHIFT_JIS, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252,
};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Default large-file byte threshold (20 MiB).
pub const DEFAULT_LARGE_FILE_MAX_BYTES: usize = 20 * 1024 * 1024;

/// Default large-file line threshold (500,000 lines).
pub const DEFAULT_LARGE_FILE_MAX_LINES: usize = 500_000;

/// Byte threshold for Elevated tier (async Tree-sitter, no full-text IPC, folds/brackets stay active).
pub const ELEVATED_FILE_MAX_BYTES: usize = 1024 * 1024;

/// Line threshold for Elevated tier (above 50k lines, folds/brackets switch to viewport windows).
pub const ELEVATED_FILE_MAX_LINES: usize = 50_000;

/// Byte threshold for Extreme tier (100 MiB).
pub const EXTREME_FILE_MAX_BYTES: usize = 100 * 1024 * 1024;

/// Line threshold for Extreme tier (2,000,000 lines).
pub const EXTREME_FILE_MAX_LINES: usize = 2_000_000;

/// Single-line length threshold above which word wrap is automatically disabled.
pub const LONG_LINE_WRAP_THRESHOLD: usize = 20_000;

/// Single-line length threshold above which full-line features (brackets/folding/minimap) are disabled.
pub const LONG_LINE_FEATURE_THRESHOLD: usize = 100_000;

/// Maximum byte size for synchronous Tree-sitter incremental reparsing inside edit calls.
pub const SYNC_TREESITTER_MAX_BYTES: usize = 256 * 1024;

/// Maximum byte size for asynchronous cancellable background Tree-sitter parsing.
pub const ASYNC_TREESITTER_MAX_BYTES: usize = 4 * 1024 * 1024;

/// Reason a buffer is locked into read-only mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ReadOnlyReason {
    ManualToggle,
    OsPermission,
    LibraryPath,
    BinaryAsset,
}

impl ReadOnlyReason {
    /// Returns the canonical camelCase code matching the serde/TypeScript representation.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::ManualToggle => "manualToggle",
            Self::OsPermission => "osPermission",
            Self::LibraryPath => "libraryPath",
            Self::BinaryAsset => "binaryAsset",
        }
    }

    /// Returns a human-readable ASCII label suitable for status bars and errors.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ManualToggle => "manual toggle",
            Self::OsPermission => "OS read-only file",
            Self::LibraryPath => "library/vendor path",
            Self::BinaryAsset => "binary image asset",
        }
    }
}

/// Returns `true` when `path` resides inside a dependency, build artifact, vendor,
/// or Git internals directory (`node_modules/`, `target/`, `vendor/`, `.git/`).
#[must_use]
pub fn is_library_readonly_path(path: &str) -> bool {
    path.split(['/', '\\'])
        .any(|segment| matches!(segment, "node_modules" | "target" | "vendor" | ".git"))
}

/// Detects whether an on-disk path should automatically open in read-only mode.
///
/// Checks library/vendor paths first, then falls back to OS read-only file permissions.
#[must_use]
pub fn detect_read_only_reason(path: &Path) -> Option<ReadOnlyReason> {
    let raw = path.to_string_lossy();
    if is_library_readonly_path(&raw) {
        return Some(ReadOnlyReason::LibraryPath);
    }
    if std::fs::metadata(path)
        .ok()
        .is_some_and(|meta| meta.permissions().readonly())
    {
        return Some(ReadOnlyReason::OsPermission);
    }
    None
}

/// Extended set of text encodings supported for Reopen/Save with Encoding via `encoding_rs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExtendedEncoding {
    #[default]
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Iso88591,
    Windows1252,
    ShiftJis,
    EucKr,
    Gb18030,
}

impl ExtendedEncoding {
    /// Human-readable display label for the status bar and encoding picker.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 with BOM",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
            Self::Iso88591 => "ISO-8859-1",
            Self::Windows1252 => "Windows-1252",
            Self::ShiftJis => "Shift-JIS",
            Self::EucKr => "EUC-KR",
            Self::Gb18030 => "GB18030",
        }
    }

    fn encoding_rs(self) -> Option<&'static Encoding> {
        match self {
            Self::Utf8 | Self::Utf8Bom => Some(UTF_8),
            Self::Utf16Le => Some(UTF_16LE),
            Self::Utf16Be => Some(UTF_16BE),
            Self::Iso88591 => None,
            Self::Windows1252 => Some(WINDOWS_1252),
            Self::ShiftJis => Some(SHIFT_JIS),
            Self::EucKr => Some(EUC_KR),
            Self::Gb18030 => Some(GB18030),
        }
    }
}

/// A single character that cannot be represented losslessly in the target encoding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EncodingLossIssue {
    /// 1-based line number where the unrepresentable character appears.
    pub line: usize,
    /// 1-based Unicode scalar column within `line`.
    pub column: usize,
    /// The character that could not be encoded losslessly.
    pub ch: char,
}

/// Output of encoding text with loss detection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EncodingConversionResult {
    pub bytes: Vec<u8>,
    pub lossy_issues: Vec<EncodingLossIssue>,
}

/// Decodes raw file `bytes` using an explicit [`ExtendedEncoding`].
#[must_use]
pub fn decode_with_encoding(bytes: &[u8], enc: ExtendedEncoding) -> String {
    match enc {
        ExtendedEncoding::Utf8 => UTF_8.decode_without_bom_handling(bytes).0.into_owned(),
        ExtendedEncoding::Utf8Bom => {
            let rest = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
            UTF_8.decode_without_bom_handling(rest).0.into_owned()
        }
        ExtendedEncoding::Utf16Le => {
            let rest = bytes.strip_prefix(&[0xFF, 0xFE]).unwrap_or(bytes);
            UTF_16LE.decode_without_bom_handling(rest).0.into_owned()
        }
        ExtendedEncoding::Utf16Be => {
            let rest = bytes.strip_prefix(&[0xFE, 0xFF]).unwrap_or(bytes);
            UTF_16BE.decode_without_bom_handling(rest).0.into_owned()
        }
        ExtendedEncoding::Iso88591 => {
            // Strict ISO-8859-1 maps every byte 0x00..=0xFF directly to U+0000..=U+00FF.
            bytes.iter().map(|&b| char::from(b)).collect()
        }
        ExtendedEncoding::Windows1252 => WINDOWS_1252
            .decode_without_bom_handling(bytes)
            .0
            .into_owned(),
        ExtendedEncoding::ShiftJis => SHIFT_JIS.decode_without_bom_handling(bytes).0.into_owned(),
        ExtendedEncoding::EucKr => EUC_KR.decode_without_bom_handling(bytes).0.into_owned(),
        ExtendedEncoding::Gb18030 => GB18030.decode_without_bom_handling(bytes).0.into_owned(),
    }
}

/// Encodes `text` into `enc` and reports exact 1-based `(line, column, ch)` locations for any
/// unrepresentable characters instead of silently losing data.
#[must_use]
pub fn encode_with_loss_check(text: &str, enc: ExtendedEncoding) -> EncodingConversionResult {
    match enc {
        ExtendedEncoding::Utf8 => EncodingConversionResult {
            bytes: text.as_bytes().to_vec(),
            lossy_issues: Vec::new(),
        },
        ExtendedEncoding::Utf8Bom => {
            let mut bytes = Vec::with_capacity(3 + text.len());
            bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            bytes.extend_from_slice(text.as_bytes());
            EncodingConversionResult {
                bytes,
                lossy_issues: Vec::new(),
            }
        }
        ExtendedEncoding::Utf16Le => {
            let mut bytes = Vec::with_capacity(2 + text.len() * 2);
            bytes.extend_from_slice(&[0xFF, 0xFE]);
            for unit in text.encode_utf16() {
                bytes.extend_from_slice(&unit.to_le_bytes());
            }
            EncodingConversionResult {
                bytes,
                lossy_issues: Vec::new(),
            }
        }
        ExtendedEncoding::Utf16Be => {
            let mut bytes = Vec::with_capacity(2 + text.len() * 2);
            bytes.extend_from_slice(&[0xFE, 0xFF]);
            for unit in text.encode_utf16() {
                bytes.extend_from_slice(&unit.to_be_bytes());
            }
            EncodingConversionResult {
                bytes,
                lossy_issues: Vec::new(),
            }
        }
        ExtendedEncoding::Iso88591 => encode_iso_8859_1(text),
        ExtendedEncoding::Windows1252
        | ExtendedEncoding::ShiftJis
        | ExtendedEncoding::EucKr
        | ExtendedEncoding::Gb18030 => {
            let Some(encoding) = enc.encoding_rs() else {
                return encode_iso_8859_1(text);
            };
            encode_with_encoding_rs(text, encoding)
        }
    }
}

fn encode_iso_8859_1(text: &str) -> EncodingConversionResult {
    let mut bytes = Vec::with_capacity(text.len());
    let mut lossy_issues = Vec::new();
    let mut line = 1_usize;
    let mut column = 1_usize;

    for ch in text.chars() {
        let code = u32::from(ch);
        if code <= 0xFF {
            bytes.push(code as u8);
        } else {
            lossy_issues.push(EncodingLossIssue { line, column, ch });
            bytes.push(b'?');
        }
        if ch == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }

    EncodingConversionResult {
        bytes,
        lossy_issues,
    }
}

fn advance_line_col(slice: &str, line: &mut usize, column: &mut usize) {
    for ch in slice.chars() {
        if ch == '\n' {
            *line += 1;
            *column = 1;
        } else {
            *column += 1;
        }
    }
}

fn encode_with_encoding_rs(text: &str, encoding: &'static Encoding) -> EncodingConversionResult {
    // Fast path when all characters are representable without loss.
    let (cow, _, had_errors) = encoding.encode(text);
    if !had_errors {
        return EncodingConversionResult {
            bytes: cow.into_owned(),
            lossy_issues: Vec::new(),
        };
    }

    let mut encoder = encoding.new_encoder();
    let mut bytes = Vec::with_capacity(text.len().saturating_mul(2));
    let mut lossy_issues = Vec::new();
    let mut chunk_buf = [0_u8; 4096];

    let mut offset = 0_usize;
    let mut line = 1_usize;
    let mut column = 1_usize;

    while offset < text.len() {
        let src = &text[offset..];
        let (result, read, written) =
            encoder.encode_from_utf8_without_replacement(src, &mut chunk_buf, true);
        bytes.extend_from_slice(&chunk_buf[..written]);

        match result {
            EncoderResult::InputEmpty => {
                advance_line_col(&src[..read], &mut line, &mut column);
                break;
            }
            EncoderResult::OutputFull => {
                advance_line_col(&src[..read], &mut line, &mut column);
                offset += read;
            }
            EncoderResult::Unmappable(ch) => {
                // `read` includes the unmappable character at the end of `&src[..read]`.
                let before_len = read.saturating_sub(ch.len_utf8());
                advance_line_col(&src[..before_len], &mut line, &mut column);
                lossy_issues.push(EncodingLossIssue { line, column, ch });
                bytes.push(b'?');
                if ch == '\n' {
                    line += 1;
                    column = 1;
                } else {
                    column += 1;
                }
                offset += read;
            }
        }
    }

    EncodingConversionResult {
        bytes,
        lossy_issues,
    }
}

/// Threshold configuration for automatic Large-File protection mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LargeFileGuardrailConfig {
    pub max_bytes: usize,
    pub max_lines: usize,
}

impl Default for LargeFileGuardrailConfig {
    fn default() -> Self {
        Self {
            max_bytes: DEFAULT_LARGE_FILE_MAX_BYTES,
            max_lines: DEFAULT_LARGE_FILE_MAX_LINES,
        }
    }
}

/// Evaluation result specifying which expensive editor features are automatically
/// suspended to keep viewport rendering at 60 FPS on massive files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LargeFileGuardrailStatus {
    pub active: bool,
    pub exceeded_bytes: bool,
    pub exceeded_lines: bool,
    pub byte_len: usize,
    pub line_count: usize,
    pub disable_lsp_sync: bool,
    pub disable_minimap: bool,
    pub disable_word_wrap: bool,
    pub disable_semantic_tokens: bool,
    pub disable_live_linting: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub banner_message: Option<String>,
}

/// Evaluates whether a buffer exceeds the configured large-file byte or line thresholds.
#[must_use]
pub fn evaluate_large_file_guardrails(
    byte_len: usize,
    line_count: usize,
    cfg: &LargeFileGuardrailConfig,
) -> LargeFileGuardrailStatus {
    let exceeded_bytes = byte_len > cfg.max_bytes;
    let exceeded_lines = line_count > cfg.max_lines;
    let active = exceeded_bytes || exceeded_lines;

    let banner_message = if active {
        let size_mb = (byte_len as f64) / (1024.0 * 1024.0);
        Some(format!(
            "Large file mode active ({size_mb:.1} MB, {line_count} lines): LSP sync, minimap, word wrap, semantic tokens, and live linting paused for smooth scrolling."
        ))
    } else {
        None
    };

    LargeFileGuardrailStatus {
        active,
        exceeded_bytes,
        exceeded_lines,
        byte_len,
        line_count,
        disable_lsp_sync: active,
        disable_minimap: active,
        disable_word_wrap: active,
        disable_semantic_tokens: active,
        disable_live_linting: active,
        banner_message,
    }
}

/// Graded performance tier for large or ultra-long-line files (Prompt 021).
///
/// Replaces the flat 10,000-line frontend cutoff with a single Rust-owned source of truth
/// that degrades expensive capabilities incrementally while keeping editing and viewport
/// features responsive up to 100+ MB and 50+ MB single lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum LargeFileTier {
    #[default]
    Standard,
    Elevated,
    Large,
    Extreme,
}

/// Single-source-of-truth per-feature degradation profile embedded in `ViewportFrame` and `BufferSummaryDto`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct LargeFileProfile {
    pub tier: LargeFileTier,
    pub active: bool,
    pub byte_len: usize,
    pub line_count: usize,
    pub max_line_chars: usize,
    pub async_treesitter: bool,
    pub disable_treesitter: bool,
    pub disable_full_text_sync: bool,
    pub disable_lsp_sync: bool,
    pub disable_semantic_tokens: bool,
    pub disable_folding: bool,
    pub disable_brackets: bool,
    pub disable_minimap: bool,
    pub disable_word_wrap: bool,
    pub disable_live_linting: bool,
    pub viewport_folds_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub banner_message: Option<String>,
}

impl Default for LargeFileProfile {
    fn default() -> Self {
        evaluate_large_file_profile(0, 1, 0)
    }
}

/// Evaluates the graded `LargeFileProfile` from buffer byte size, line count, and sampled max line length.
#[must_use]
pub fn evaluate_large_file_profile(
    byte_len: usize,
    line_count: usize,
    max_line_chars: usize,
) -> LargeFileProfile {
    let ultra_long_line = max_line_chars > LONG_LINE_FEATURE_THRESHOLD;
    let long_line = max_line_chars > LONG_LINE_WRAP_THRESHOLD;

    let tier = if byte_len >= EXTREME_FILE_MAX_BYTES || line_count >= EXTREME_FILE_MAX_LINES {
        LargeFileTier::Extreme
    } else if byte_len >= DEFAULT_LARGE_FILE_MAX_BYTES
        || line_count >= DEFAULT_LARGE_FILE_MAX_LINES
        || ultra_long_line
    {
        LargeFileTier::Large
    } else if byte_len >= ELEVATED_FILE_MAX_BYTES
        || line_count >= ELEVATED_FILE_MAX_LINES
        || long_line
    {
        LargeFileTier::Elevated
    } else {
        LargeFileTier::Standard
    };

    let active = tier != LargeFileTier::Standard;
    let disable_treesitter = matches!(tier, LargeFileTier::Large | LargeFileTier::Extreme)
        || byte_len > ASYNC_TREESITTER_MAX_BYTES
        || ultra_long_line;
    let async_treesitter = !disable_treesitter && byte_len > SYNC_TREESITTER_MAX_BYTES;
    let disable_full_text_sync = active;
    let disable_lsp_sync = matches!(tier, LargeFileTier::Large | LargeFileTier::Extreme);
    let disable_semantic_tokens = matches!(tier, LargeFileTier::Large | LargeFileTier::Extreme);
    let disable_folding = tier == LargeFileTier::Extreme || ultra_long_line;
    let disable_brackets = tier == LargeFileTier::Extreme || ultra_long_line;
    let disable_minimap = tier == LargeFileTier::Extreme || ultra_long_line;
    let disable_word_wrap =
        matches!(tier, LargeFileTier::Large | LargeFileTier::Extreme) || long_line;
    let disable_live_linting = matches!(tier, LargeFileTier::Large | LargeFileTier::Extreme);
    let viewport_folds_only =
        matches!(tier, LargeFileTier::Elevated | LargeFileTier::Large) && !disable_folding;

    let size_mb = (byte_len as f64) / (1024.0 * 1024.0);
    let banner_message = match tier {
        LargeFileTier::Standard => None,
        LargeFileTier::Elevated => Some(format!(
            "Elevated performance mode ({size_mb:.1} MB, {line_count} lines): folding, brackets, and sampled minimap stay active; Tree-sitter runs asynchronously."
        )),
        LargeFileTier::Large if ultra_long_line => Some(format!(
            "Long-line virtualization active ({size_mb:.1} MB, max line {max_line_chars} chars): horizontal viewport slicing enabled; word wrap, LSP sync, and minimap paused."
        )),
        LargeFileTier::Large => Some(format!(
            "Large file mode active ({size_mb:.1} MB, {line_count} lines): viewport highlighting, folding, and brackets active; LSP sync, word wrap, and Tree-sitter paused."
        )),
        LargeFileTier::Extreme => Some(format!(
            "Extreme file mode active ({size_mb:.1} MB, {line_count} lines): O(viewport) streaming lexer active; folding, brackets, minimap, word wrap, and LSP sync paused."
        )),
    };

    LargeFileProfile {
        tier,
        active,
        byte_len,
        line_count,
        max_line_chars,
        async_treesitter,
        disable_treesitter,
        disable_full_text_sync,
        disable_lsp_sync,
        disable_semantic_tokens,
        disable_folding,
        disable_brackets,
        disable_minimap,
        disable_word_wrap,
        disable_live_linting,
        viewport_folds_only,
        banner_message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::EditorPosition;
    use crate::session::EditorSession;
    use tempfile::TempDir;

    #[test]
    fn detects_library_readonly_paths_across_platforms() {
        assert!(is_library_readonly_path(
            "/workspace/app/node_modules/lodash/index.js"
        ));
        assert!(is_library_readonly_path("target/debug/build/out.rs"));
        assert!(is_library_readonly_path(r"C:\repo\vendor\pkg\mod.go"));
        assert!(is_library_readonly_path("/repo/.git/HEAD"));

        assert!(!is_library_readonly_path("/workspace/src/main.rs"));
        assert!(!is_library_readonly_path("/workspace/my_target/file.rs"));
        assert!(!is_library_readonly_path("/workspace/src/retargeting.ts"));
        assert!(!is_library_readonly_path("/workspace/src/git_status.rs"));
    }

    #[test]
    fn detects_os_readonly_permission_and_library_path_on_open() {
        let dir = TempDir::new().expect("tempdir");

        // Library path file
        let dep_dir = dir.path().join("node_modules").join("demo");
        std::fs::create_dir_all(&dep_dir).expect("create node_modules");
        let dep_file = dep_dir.join("index.js");
        std::fs::write(&dep_file, "export const x = 1;").expect("write dep");
        assert_eq!(
            detect_read_only_reason(&dep_file),
            Some(ReadOnlyReason::LibraryPath)
        );

        let dep_session = EditorSession::open_file(&dep_file, None).expect("open dep");
        assert!(dep_session.is_read_only());
        assert_eq!(
            dep_session.read_only_reason(),
            Some(ReadOnlyReason::LibraryPath)
        );
        assert!(dep_session.enforce_writable().is_err());

        // OS read-only file
        let ro_file = dir.path().join("locked.txt");
        std::fs::write(&ro_file, "immutable").expect("write locked");
        let mut perms = std::fs::metadata(&ro_file).expect("meta").permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&ro_file, perms).expect("set readonly");

        assert_eq!(
            detect_read_only_reason(&ro_file),
            Some(ReadOnlyReason::OsPermission)
        );
        let ro_session = EditorSession::open_file(&ro_file, None).expect("open ro");
        assert!(ro_session.is_read_only());
        assert_eq!(
            ro_session.read_only_reason(),
            Some(ReadOnlyReason::OsPermission)
        );

        // Restore write permission so TempDir cleanup succeeds on Windows too.
        #[allow(clippy::permissions_set_readonly_false)]
        {
            let mut rw = std::fs::metadata(&ro_file).expect("meta").permissions();
            rw.set_readonly(false);
            let _ = std::fs::set_permissions(&ro_file, rw);
        }
    }

    #[test]
    fn editor_session_read_only_blocks_all_mutating_operations() {
        let mut session = EditorSession::from_text("hello world");
        assert!(!session.is_read_only());
        assert!(session.enforce_writable().is_ok());

        session.set_read_only(true);
        assert!(session.is_read_only());
        assert_eq!(
            session.read_only_reason(),
            Some(ReadOnlyReason::ManualToggle)
        );
        assert!(session.enforce_writable().is_err());

        session.set_caret(EditorPosition::new(1, 6));
        session.insert_text("XYZ");
        session.backspace();
        session.delete_backward();
        session.delete_forward();
        session.insert_newline();
        assert_eq!(session.text(), "hello world");
        assert!(!session.is_dirty());

        // Unlocking re-enables edits normally.
        session.set_read_only(false);
        assert!(session.enforce_writable().is_ok());
        session.set_caret(EditorPosition::new(1, 6));
        session.insert_text(",");
        assert_eq!(session.text(), "hello, world");
    }

    #[test]
    fn roundtrips_extended_encodings_via_encoding_rs() {
        for enc in [
            ExtendedEncoding::Utf8,
            ExtendedEncoding::Utf8Bom,
            ExtendedEncoding::Utf16Le,
            ExtendedEncoding::Utf16Be,
            ExtendedEncoding::Gb18030,
        ] {
            let sample = "Hello caf\u{00E9} \u{20AC} \u{65E5}\u{672C}\u{8A9E}";
            let res = encode_with_loss_check(sample, enc);
            assert!(res.lossy_issues.is_empty(), "unexpected loss for {enc:?}");
            let decoded = decode_with_encoding(&res.bytes, enc);
            assert_eq!(decoded, sample, "roundtrip failed for {enc:?}");
        }

        // Shift-JIS Japanese roundtrip
        let jp = "\u{3053}\u{3093}\u{306B}\u{3061}\u{306F}";
        let sjis = encode_with_loss_check(jp, ExtendedEncoding::ShiftJis);
        assert!(sjis.lossy_issues.is_empty());
        assert_eq!(
            decode_with_encoding(&sjis.bytes, ExtendedEncoding::ShiftJis),
            jp
        );

        // EUC-KR Korean roundtrip
        let kr = "\u{C548}\u{B155}\u{D558}\u{C138}\u{C694}";
        let euckr = encode_with_loss_check(kr, ExtendedEncoding::EucKr);
        assert!(euckr.lossy_issues.is_empty());
        assert_eq!(
            decode_with_encoding(&euckr.bytes, ExtendedEncoding::EucKr),
            kr
        );

        // Windows-1252 supports Euro sign U+20AC, while ISO-8859-1 does not
        let euro_text = "Price: 5\u{20AC}";
        let w1252 = encode_with_loss_check(euro_text, ExtendedEncoding::Windows1252);
        assert!(w1252.lossy_issues.is_empty());
        assert_eq!(
            decode_with_encoding(&w1252.bytes, ExtendedEncoding::Windows1252),
            euro_text
        );
    }

    #[test]
    fn reports_exact_line_and_column_for_encoding_loss() {
        let text = "line one\nprice: 10\u{20AC} and \u{1F680}!";

        // Windows-1252 can encode Euro sign, cannot encode rocket emoji at line 2 col 16
        let w1252 = encode_with_loss_check(text, ExtendedEncoding::Windows1252);
        assert_eq!(w1252.lossy_issues.len(), 1);
        assert_eq!(w1252.lossy_issues[0].line, 2);
        assert_eq!(w1252.lossy_issues[0].column, 16);
        assert_eq!(w1252.lossy_issues[0].ch, '\u{1F680}');

        // ISO-8859-1 cannot encode either Euro (line 2 col 10) or rocket (line 2 col 16)
        let latin1 = encode_with_loss_check(text, ExtendedEncoding::Iso88591);
        assert_eq!(latin1.lossy_issues.len(), 2);
        assert_eq!(latin1.lossy_issues[0].line, 2);
        assert_eq!(latin1.lossy_issues[0].column, 10);
        assert_eq!(latin1.lossy_issues[0].ch, '\u{20AC}');
        assert_eq!(latin1.lossy_issues[1].line, 2);
        assert_eq!(latin1.lossy_issues[1].column, 16);
        assert_eq!(latin1.lossy_issues[1].ch, '\u{1F680}');
    }

    #[test]
    fn evaluates_large_file_guardrails_on_byte_and_line_thresholds() {
        let cfg = LargeFileGuardrailConfig::default();
        assert_eq!(cfg.max_bytes, 20 * 1024 * 1024);
        assert_eq!(cfg.max_lines, 500_000);

        let normal = evaluate_large_file_guardrails(1024, 50, &cfg);
        assert!(!normal.active);
        assert!(!normal.disable_lsp_sync);
        assert!(normal.banner_message.is_none());

        let by_bytes = evaluate_large_file_guardrails(25 * 1024 * 1024, 1_000, &cfg);
        assert!(by_bytes.active);
        assert!(by_bytes.exceeded_bytes);
        assert!(!by_bytes.exceeded_lines);
        assert!(by_bytes.disable_lsp_sync);
        assert!(by_bytes.disable_minimap);
        assert!(by_bytes.disable_word_wrap);
        assert!(by_bytes.disable_semantic_tokens);
        assert!(by_bytes.disable_live_linting);
        assert!(by_bytes.banner_message.is_some());

        let by_lines = evaluate_large_file_guardrails(5 * 1024 * 1024, 600_000, &cfg);
        assert!(by_lines.active);
        assert!(!by_lines.exceeded_bytes);
        assert!(by_lines.exceeded_lines);
    }
}
