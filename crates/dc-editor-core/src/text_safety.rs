//! Text safety & bidirectional (Bidi) analysis for Super-Editor.
//!
//! Detects:
//! - Invisible Unicode bidirectional control characters (Trojan Source, CVE-2021-42574)
//! - Zero-width / invisible formatting characters outside valid emoji ZWJ sequences
//! - Mixed-script Cyrillic/Greek confusable homoglyphs inside ASCII identifiers (UTS #39)
//! - Right-to-left (RTL) script presence per line for proper `dir="auto"` / `unicode-bidi: plaintext`

use serde::{Deserialize, Serialize};

/// Category of potentially deceptive or invisible character detected in visible text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum TextSafetyIssueKind {
    /// Trojan Source bidirectional override/isolate/embedding control character.
    BidiControl,
    /// Invisible zero-width or formatting character (ZWSP, ZWNJ, stray ZWJ, mid-file BOM, WJ).
    InvisibleChar,
    /// Cyrillic or Greek confusable homoglyph mixed with ASCII inside the same identifier.
    ConfusableHomoglyph,
}

/// Single safety finding anchored to 1-based line and 1-based Unicode scalar columns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct TextSafetyFinding {
    pub line_number: usize,
    /// 1-based inclusive Unicode scalar column.
    pub start_col: usize,
    /// 1-based exclusive Unicode scalar column.
    pub end_col: usize,
    /// Formatted code point such as `"U+202E"`.
    pub code_point: String,
    /// Short human-readable marker tag such as `"RLO"` or `"ZWSP"`.
    pub label: String,
    pub kind: TextSafetyIssueKind,
    pub message: String,
}

/// Returns `true` if `ch` is a strong right-to-left (Arabic, Hebrew, Syriac, Thaana, NKo) scalar.
#[inline]
pub fn is_rtl_char(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x0590..=0x05FF   // Hebrew
        | 0x0600..=0x06FF // Arabic
        | 0x0700..=0x074F // Syriac
        | 0x0750..=0x077F // Arabic Supplement
        | 0x0780..=0x07BF // Thaana
        | 0x07C0..=0x07FF // NKo
        | 0x08A0..=0x08FF // Arabic Extended-A
        | 0xFB1D..=0xFB4F // Hebrew Presentation Forms
        | 0xFB50..=0xFDFF // Arabic Presentation Forms-A
        | 0xFE70..=0xFEFF // Arabic Presentation Forms-B (excluding FEFF BOM handled below)
    ) && cp != 0xFEFF
}

/// Fast-path check for whether `text` contains any strong RTL character.
#[inline]
pub fn line_has_rtl(text: &str) -> bool {
    if text.is_ascii() {
        return false;
    }
    text.chars().any(is_rtl_char)
}

fn classify_bidi_control(ch: char) -> Option<(&'static str, &'static str)> {
    match ch {
        '\u{202A}' => Some(("LRE", "Left-to-Right Embedding (Trojan Source risk)")),
        '\u{202B}' => Some(("RLE", "Right-to-Left Embedding (Trojan Source risk)")),
        '\u{202C}' => Some(("PDF", "Pop Directional Formatting (Trojan Source risk)")),
        '\u{202D}' => Some(("LRO", "Left-to-Right Override (Trojan Source risk)")),
        '\u{202E}' => Some(("RLO", "Right-to-Left Override (Trojan Source risk)")),
        '\u{2066}' => Some(("LRI", "Left-to-Right Isolate (Trojan Source risk)")),
        '\u{2067}' => Some(("RLI", "Right-to-Left Isolate (Trojan Source risk)")),
        '\u{2068}' => Some(("FSI", "First Strong Isolate (Trojan Source risk)")),
        '\u{2069}' => Some(("PDI", "Pop Directional Isolate (Trojan Source risk)")),
        '\u{200E}' => Some(("LRM", "Left-to-Right Mark (invisible Bidi control)")),
        '\u{200F}' => Some(("RLM", "Right-to-Left Mark (invisible Bidi control)")),
        '\u{061C}' => Some(("ALM", "Arabic Letter Mark (invisible Bidi control)")),
        _ => None,
    }
}

fn is_emoji_joinable(ch: char) -> bool {
    let cp = ch as u32;
    cp >= 0x1F000
        || matches!(
            cp,
            0x2600..=0x27BF | 0xFE0F | 0x1F3FB..=0x1F3FF | 0x200D
        )
}

fn classify_invisible_char(
    ch: char,
    prev: Option<char>,
    next: Option<char>,
) -> Option<(&'static str, &'static str)> {
    match ch {
        '\u{200B}' => Some(("ZWSP", "Zero-Width Space (invisible character)")),
        '\u{200C}' => Some(("ZWNJ", "Zero-Width Non-Joiner (invisible character)")),
        '\u{200D}' => {
            // Permit ZWJ inside legitimate emoji sequences (e.g. family/profession emojis).
            if prev.is_some_and(is_emoji_joinable) && next.is_some_and(is_emoji_joinable) {
                None
            } else {
                Some(("ZWJ", "Zero-Width Joiner outside emoji sequence"))
            }
        }
        '\u{FEFF}' => Some(("BOM", "Zero-Width No-Break Space / BOM inside text")),
        '\u{2060}' => Some(("WJ", "Word Joiner (invisible character)")),
        '\u{00AD}' => Some(("SHY", "Soft Hyphen (invisible character)")),
        _ => None,
    }
}

/// Returns the ASCII lookalike description for common Cyrillic/Greek confusable characters.
fn confusable_ascii_lookalike(ch: char) -> Option<(&'static str, char)> {
    match ch {
        // Cyrillic lookalikes
        '\u{0410}' => Some(("Cyrillic A", 'A')),
        '\u{0412}' => Some(("Cyrillic Ve", 'B')),
        '\u{0421}' => Some(("Cyrillic Es", 'C')),
        '\u{0415}' => Some(("Cyrillic Ie", 'E')),
        '\u{041D}' => Some(("Cyrillic En", 'H')),
        '\u{0406}' => Some(("Cyrillic I", 'I')),
        '\u{0408}' => Some(("Cyrillic Je", 'J')),
        '\u{041A}' => Some(("Cyrillic Ka", 'K')),
        '\u{041C}' => Some(("Cyrillic Em", 'M')),
        '\u{041E}' => Some(("Cyrillic O", 'O')),
        '\u{0420}' => Some(("Cyrillic Er", 'P')),
        '\u{0405}' => Some(("Cyrillic Dze", 'S')),
        '\u{0422}' => Some(("Cyrillic Te", 'T')),
        '\u{0425}' => Some(("Cyrillic Ha", 'X')),
        '\u{0430}' => Some(("Cyrillic a", 'a')),
        '\u{0441}' => Some(("Cyrillic es", 'c')),
        '\u{0435}' => Some(("Cyrillic ie", 'e')),
        '\u{0456}' => Some(("Cyrillic i", 'i')),
        '\u{0458}' => Some(("Cyrillic je", 'j')),
        '\u{043E}' => Some(("Cyrillic o", 'o')),
        '\u{0440}' => Some(("Cyrillic er", 'p')),
        '\u{0455}' => Some(("Cyrillic dze", 's')),
        '\u{0445}' => Some(("Cyrillic ha", 'x')),
        '\u{0443}' => Some(("Cyrillic u", 'y')),
        // Greek lookalikes
        '\u{0391}' => Some(("Greek Alpha", 'A')),
        '\u{0392}' => Some(("Greek Beta", 'B')),
        '\u{0395}' => Some(("Greek Epsilon", 'E')),
        '\u{0396}' => Some(("Greek Zeta", 'Z')),
        '\u{0397}' => Some(("Greek Eta", 'H')),
        '\u{0399}' => Some(("Greek Iota", 'I')),
        '\u{039A}' => Some(("Greek Kappa", 'K')),
        '\u{039C}' => Some(("Greek Mu", 'M')),
        '\u{039D}' => Some(("Greek Nu", 'N')),
        '\u{039F}' => Some(("Greek Omicron", 'O')),
        '\u{03A1}' => Some(("Greek Rho", 'P')),
        '\u{03A4}' => Some(("Greek Tau", 'T')),
        '\u{03A7}' => Some(("Greek Chi", 'X')),
        '\u{03B1}' => Some(("Greek alpha", 'a')),
        '\u{03BF}' => Some(("Greek omicron", 'o')),
        '\u{03C1}' => Some(("Greek rho", 'p')),
        '\u{03BD}' => Some(("Greek nu", 'v')),
        _ => None,
    }
}

#[inline]
fn is_ident_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '$'
}

/// Scans a single visible line (starting at 0-based `first_col`) for Bidi control characters,
/// invisible characters, and mixed-script homoglyphs inside ASCII identifiers.
///
/// Pure ASCII lines take an `O(len)` SIMD-accelerated `is_ascii()` fast-path and return an
/// empty vector with zero heap allocations.
pub fn scan_line_text_safety(
    line_number: usize,
    text: &str,
    first_col: usize,
) -> Vec<TextSafetyFinding> {
    if text.is_ascii() {
        return Vec::new();
    }

    let chars: Vec<char> = text.chars().collect();
    let mut findings = Vec::new();

    for (idx, &ch) in chars.iter().enumerate() {
        let col_1based = first_col + idx + 1;
        if let Some((tag, desc)) = classify_bidi_control(ch) {
            let cp = format!("U+{:04X}", ch as u32);
            findings.push(TextSafetyFinding {
                line_number,
                start_col: col_1based,
                end_col: col_1based + 1,
                code_point: cp.clone(),
                label: tag.to_owned(),
                kind: TextSafetyIssueKind::BidiControl,
                message: format!("Invisible Bidi control {cp} ({tag}): {desc}"),
            });
            continue;
        }
        let prev = idx.checked_sub(1).and_then(|i| chars.get(i).copied());
        let next = chars.get(idx + 1).copied();
        if let Some((tag, desc)) = classify_invisible_char(ch, prev, next) {
            let cp = format!("U+{:04X}", ch as u32);
            findings.push(TextSafetyFinding {
                line_number,
                start_col: col_1based,
                end_col: col_1based + 1,
                code_point: cp.clone(),
                label: tag.to_owned(),
                kind: TextSafetyIssueKind::InvisibleChar,
                message: format!("Invisible character {cp} ({tag}): {desc}"),
            });
        }
    }

    // Scan identifier runs for mixed-script confusable homoglyphs (ASCII + Cyrillic/Greek).
    let mut idx = 0;
    while idx < chars.len() {
        if !is_ident_char(chars[idx]) {
            idx += 1;
            continue;
        }
        let run_start = idx;
        let mut has_ascii_alpha = false;
        while idx < chars.len() && is_ident_char(chars[idx]) {
            if chars[idx].is_ascii_alphabetic() {
                has_ascii_alpha = true;
            }
            idx += 1;
        }
        if has_ascii_alpha {
            for (offset, &ch) in chars[run_start..idx].iter().enumerate() {
                if let Some((script_name, lookalike)) = confusable_ascii_lookalike(ch) {
                    let col_1based = first_col + run_start + offset + 1;
                    let cp = format!("U+{:04X}", ch as u32);
                    findings.push(TextSafetyFinding {
                        line_number,
                        start_col: col_1based,
                        end_col: col_1based + 1,
                        code_point: cp.clone(),
                        label: format!("≈'{lookalike}'"),
                        kind: TextSafetyIssueKind::ConfusableHomoglyph,
                        message: format!(
                            "Confusable homoglyph {cp} ({script_name}) looks like ASCII '{lookalike}' inside mixed-script identifier"
                        ),
                    });
                }
            }
        }
    }

    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_fast_path_produces_zero_findings() {
        assert!(scan_line_text_safety(1, "const total = computeSum(a, b);", 0).is_empty());
        assert!(!line_has_rtl("const total = 42;"));
    }

    #[test]
    fn detects_trojan_source_bidi_controls() {
        let line =
            "if (accessLevel != \"user\u{202E} \u{2066}// Check if admin\u{2069} \u{2066}\") {";
        let findings = scan_line_text_safety(5, line, 0);
        let bidi: Vec<&str> = findings
            .iter()
            .filter(|f| f.kind == TextSafetyIssueKind::BidiControl)
            .map(|f| f.code_point.as_str())
            .collect();
        assert_eq!(bidi, vec!["U+202E", "U+2066", "U+2069", "U+2066"]);
        assert_eq!(findings[0].label, "RLO");
        assert_eq!(findings[0].line_number, 5);
    }

    #[test]
    fn detects_invisible_chars_but_allows_emoji_zwj() {
        let bad = "const a\u{200B}b = \"\u{FEFF}hi\u{2060}\";";
        let findings = scan_line_text_safety(2, bad, 0);
        let codes: Vec<&str> = findings.iter().map(|f| f.code_point.as_str()).collect();
        assert_eq!(codes, vec!["U+200B", "U+FEFF", "U+2060"]);

        let family_emoji = "const icon = \"\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\";";
        assert!(scan_line_text_safety(3, family_emoji, 0).is_empty());
    }

    #[test]
    fn detects_mixed_script_homoglyph_without_false_positive_on_pure_cyrillic() {
        // Cyrillic 'а' (U+0430) mixed inside ASCII identifier `pаssword`
        let mixed = "const p\u{0430}ssword = get\u{03BF}ption();";
        let findings = scan_line_text_safety(10, mixed, 0);
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].kind, TextSafetyIssueKind::ConfusableHomoglyph);
        assert_eq!(findings[0].code_point, "U+0430");
        assert_eq!(findings[1].code_point, "U+03BF");

        // Pure Cyrillic comment word should NOT trigger a mixed-script confusable warning
        let pure_cyrillic = "// Привет мир";
        assert!(scan_line_text_safety(11, pure_cyrillic, 0).is_empty());
    }

    #[test]
    fn detects_arabic_and_hebrew_rtl_lines() {
        assert!(line_has_rtl("const greeting = \"مرحبا بالعالم\";"));
        assert!(line_has_rtl("const greeting = \"שלום עולם\";"));
        assert!(!line_has_rtl("const greeting = \"こんにちは世界\";"));
    }
}
