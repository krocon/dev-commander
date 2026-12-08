//! Linear-time plain and regex search & replace over documents and selections.
//!
//! Derived from `krocon/editlicious` (MIT) (`ed-core/src/search.rs`).

use crate::document::{CoalesceKind, Document, EditDelta, EditorPosition};
use dc_core::{DcError, DcErrorCode, DcResult};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

/// Configuration flags for document search and replace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
}

/// A matched character range in the document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct SearchMatch {
    pub start_char: usize,
    pub end_char: usize,
    pub start: EditorPosition,
    pub end: EditorPosition,
    pub matched_text: String,
}

fn compile_pattern(query: &str, opts: SearchOptions) -> DcResult<Regex> {
    let base = if opts.regex {
        query.to_owned()
    } else {
        regex::escape(query)
    };
    let pattern = if opts.whole_word {
        format!(r"\b(?:{base})\b")
    } else {
        base
    };

    RegexBuilder::new(&pattern)
        .case_insensitive(!opts.case_sensitive)
        .multi_line(true)
        .build()
        .map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Invalid search regex: {err}"),
            )
        })
}

/// Searches the entire document for `query`.
pub fn search_document(
    doc: &Document,
    query: &str,
    opts: SearchOptions,
) -> DcResult<Vec<SearchMatch>> {
    search_in_selection(doc, query, opts, (0, doc.len_chars()))
}

/// Searches only within character range `[start_char, end_char)` of `doc`.
pub fn search_in_selection(
    doc: &Document,
    query: &str,
    opts: SearchOptions,
    char_range: (usize, usize),
) -> DcResult<Vec<SearchMatch>> {
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let re = compile_pattern(query, opts)?;
    let doc_len = doc.len_chars();
    let range_start = char_range.0.min(doc_len);
    let range_end = char_range.1.clamp(range_start, doc_len);
    if range_start >= range_end {
        return Ok(Vec::new());
    }

    let base_byte = doc.rope().char_to_byte(range_start);
    let text = doc.slice_chars(range_start, range_end);
    let mut matches = Vec::new();

    for m in re.find_iter(&text) {
        if m.start() == m.end() {
            continue;
        }
        let start_char = doc.rope().byte_to_char(base_byte + m.start());
        let end_char = doc.rope().byte_to_char(base_byte + m.end());
        matches.push(SearchMatch {
            start_char,
            end_char,
            start: doc.char_to_pos(start_char),
            end: doc.char_to_pos(end_char),
            matched_text: m.as_str().to_owned(),
        });
    }

    Ok(matches)
}

/// Replaces a single `SearchMatch` with `replacement` as one atomic edit.
pub fn replace_match(
    doc: &mut Document,
    matched: &SearchMatch,
    replacement: &str,
) -> Vec<EditDelta> {
    doc.replace_range(
        matched.start_char,
        matched.end_char,
        replacement,
        CoalesceKind::None,
    )
}

/// Replaces all occurrences of `query` in the whole document or an optional selection char range.
///
/// Returns `(replacement_count, edit_deltas)`.
pub fn replace_all(
    doc: &mut Document,
    query: &str,
    replacement: &str,
    opts: SearchOptions,
    char_range: Option<(usize, usize)>,
) -> DcResult<(usize, Vec<EditDelta>)> {
    if query.is_empty() {
        return Ok((0, Vec::new()));
    }
    let re = compile_pattern(query, opts)?;
    let doc_len = doc.len_chars();
    let (range_start, range_end) = match char_range {
        Some((a, b)) => {
            let s = a.min(doc_len);
            (s, b.clamp(s, doc_len))
        }
        None => (0, doc_len),
    };
    if range_start >= range_end {
        return Ok((0, Vec::new()));
    }

    let base_byte = doc.rope().char_to_byte(range_start);
    let text = doc.slice_chars(range_start, range_end);
    let mut edits = Vec::new();

    for caps in re.captures_iter(&text) {
        let Some(full) = caps.get(0) else {
            continue;
        };
        if full.start() == full.end() {
            continue;
        }
        let start_char = doc.rope().byte_to_char(base_byte + full.start());
        let end_char = doc.rope().byte_to_char(base_byte + full.end());
        let resolved = if opts.regex {
            let mut expanded = String::new();
            caps.expand(replacement, &mut expanded);
            expanded
        } else {
            replacement.to_owned()
        };
        edits.push((start_char, end_char, resolved));
    }

    let count = edits.len();
    if count == 0 {
        return Ok((0, Vec::new()));
    }
    let deltas = doc.apply_edits(edits, CoalesceKind::None);
    Ok((count, deltas))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_plain_whole_word_and_regex_with_unicode() {
        let doc = Document::from_text("caf\u{00E9} foo foobar\nFOO bar caf\u{00E9}");

        let ci = search_document(
            &doc,
            "foo",
            SearchOptions {
                case_sensitive: false,
                whole_word: false,
                regex: false,
            },
        )
        .expect("search");
        assert_eq!(ci.len(), 3);

        let ww = search_document(
            &doc,
            "foo",
            SearchOptions {
                case_sensitive: true,
                whole_word: true,
                regex: false,
            },
        )
        .expect("whole word");
        assert_eq!(ww.len(), 1);
        assert_eq!(ww[0].start, EditorPosition::new(1, 6));

        let unicode = search_document(
            &doc,
            "caf\u{00E9}",
            SearchOptions {
                case_sensitive: true,
                whole_word: false,
                regex: false,
            },
        )
        .expect("unicode search");
        assert_eq!(unicode.len(), 2);
        assert_eq!(unicode[1].start, EditorPosition::new(2, 9));

        let bad_re = search_document(
            &doc,
            "[unclosed",
            SearchOptions {
                regex: true,
                ..SearchOptions::default()
            },
        );
        assert!(bad_re.is_err());
    }

    #[test]
    fn searches_in_selection_and_replaces_with_regex_captures() {
        let mut doc = Document::from_text("alpha=1\nbeta=2\ngamma=3");
        let (line2_start, line2_end) = doc.line_char_range(1);

        let sel_hits = search_in_selection(
            &doc,
            r"(\w+)=(\d+)",
            SearchOptions {
                regex: true,
                ..SearchOptions::default()
            },
            (line2_start, line2_end),
        )
        .expect("selection search");
        assert_eq!(sel_hits.len(), 1);
        assert_eq!(sel_hits[0].matched_text, "beta=2");

        let (count, deltas) = replace_all(
            &mut doc,
            r"(\w+)=(\d+)",
            "$1:$2",
            SearchOptions {
                regex: true,
                ..SearchOptions::default()
            },
            None,
        )
        .expect("replace all");
        assert_eq!(count, 3);
        assert_eq!(deltas.len(), 3);
        assert_eq!(doc.text(), "alpha:1\nbeta:2\ngamma:3");
    }
}
