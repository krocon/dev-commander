//! Bounded HTML/XML tag nesting depths for the visible lines of a buffer (tag-tree highlighting).
//!
//! The editor colors each visible HTML/XML row by how deeply it is nested. Nesting depends on
//! every tag above the viewport, so it is computed here from the rope and only one small integer
//! per requested line crosses IPC; the document text never does.

use crate::highlight::LanguageId;
use crate::session::EditorSessionStore;
use crate::structured::analyze_html_tag_tree;
use dc_core::DcResult;
use serde::{Deserialize, Serialize};

/// Hard upper bound for the number of lines answered by one [`TagLineDepths`].
pub const MAX_TAG_DEPTH_LINES: usize = 1_024;

/// Deepest nesting level reported; deeper tags are clamped (the UI offers six level colors).
pub const MAX_TAG_DEPTH: u8 = 6;

/// Tag nesting depths for a bounded set of lines of an HTML/XML buffer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct TagLineDepths {
    /// Depth of the deepest tag covering each requested line (`1..=6`), in request order;
    /// `0` for a line outside every tag. Empty when the buffer is not HTML/XML or runs in a
    /// degraded large-file tier.
    pub depths: Vec<u8>,
    /// Document revision the depths were computed for.
    pub document_revision: u64,
}

/// Depth of the deepest tag covering each of the 1-based `lines` of `text`, in the order given
/// (at most [`MAX_TAG_DEPTH_LINES`] lines; the rest is ignored).
///
/// Lines need not be contiguous, so a viewport with folded regions is answered exactly. Uses the
/// same tolerant tag scanner as the structured HTML mode ([`analyze_html_tag_tree`]), so depths
/// match its spans: unclosed tags reach the end of the document, tags dropped by a mismatched
/// close do not count.
pub fn tag_depths_for_lines(text: &str, lines: &[usize]) -> Vec<u8> {
    let lines = &lines[..lines.len().min(MAX_TAG_DEPTH_LINES)];
    let mut depths = vec![0_u8; lines.len()];
    if lines.is_empty() {
        return depths;
    }
    // Request positions ordered by line, so each tag span maps to one contiguous run.
    let mut by_line: Vec<usize> = (0..lines.len()).collect();
    by_line.sort_unstable_by_key(|&idx| lines[idx]);

    for span in analyze_html_tag_tree(text, usize::from(MAX_TAG_DEPTH)) {
        let depth = u8::try_from(span.depth).map_or(MAX_TAG_DEPTH, |d| d.min(MAX_TAG_DEPTH));
        let from = by_line.partition_point(|&idx| lines[idx] < span.start_line);
        for &idx in by_line[from..]
            .iter()
            .take_while(|&&idx| lines[idx] <= span.end_line)
        {
            depths[idx] = depths[idx].max(depth);
        }
    }
    depths
}

/// Tag nesting depths for the 1-based `lines` of the open buffer `buffer_id`.
///
/// Takes an O(1) rope snapshot under the session lock and scans it after the lock is released.
/// Only HTML and XML buffers in the standard large-file tier (below 1 MiB / 50,000 lines) are
/// scanned; every other buffer answers with empty `depths`.
pub fn buffer_tag_depths(
    store: &EditorSessionStore,
    buffer_id: &str,
    lines: &[usize],
) -> DcResult<TagLineDepths> {
    let (rope, document_revision) = store.with_session(buffer_id, |session| {
        let applicable = matches!(session.language(), LanguageId::Html | LanguageId::Xml)
            && !session.large_file_profile().active;
        Ok((
            applicable.then(|| session.document().rope().clone()),
            session.document().revision(),
        ))
    })?;
    let depths = rope.map_or_else(Vec::new, |rope| {
        tag_depths_for_lines(&rope.to_string(), lines)
    });
    Ok(TagLineDepths {
        depths,
        document_revision,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::EditorSession;

    const PAGE: &str = "<!DOCTYPE html>\n<html>\n  <body>\n    <main>\n      <p>one</p>\n      <br>\n    </main>\n  </body>\n</html>\n";

    fn range(first: usize, count: usize) -> Vec<usize> {
        (first..first + count).collect()
    }

    fn store_with(id: &str, path: &str, text: &str) -> EditorSessionStore {
        let store = EditorSessionStore::new();
        let document = crate::Document::from_text(text).with_path(path);
        store
            .insert(id.to_owned(), EditorSession::from_document(document))
            .expect("insert session");
        store
    }

    #[test]
    fn reports_the_deepest_tag_per_line_and_zero_outside_tags() {
        // doctype, html, body, main, p, br (void), /main, /body, /html, trailing empty line
        assert_eq!(
            tag_depths_for_lines(PAGE, &range(1, 10)),
            vec![0, 1, 2, 3, 4, 4, 3, 2, 1, 0]
        );
    }

    #[test]
    fn answers_only_the_requested_lines_with_the_nesting_inherited_from_above() {
        assert_eq!(tag_depths_for_lines(PAGE, &[5, 6]), vec![4, 4]);
        assert_eq!(tag_depths_for_lines(PAGE, &range(7, 50))[..3], [3, 2, 1]);
        assert!(tag_depths_for_lines(PAGE, &[]).is_empty());
        // Non-contiguous (folded viewport), unordered and repeated lines keep the request order;
        // lines past the end of the document are outside every tag.
        assert_eq!(
            tag_depths_for_lines(PAGE, &[9, 2, 5, 5, 400, 3]),
            vec![1, 1, 4, 4, 0, 2]
        );
    }

    #[test]
    fn clamps_depth_to_six_levels_and_the_answer_to_its_hard_cap() {
        let nested = "<a>\n<b>\n<c>\n<d>\n<e>\n<f>\n<g>\n<h>\nx\n</h>\n</g>\n</f>\n</e>\n</d>\n</c>\n</b>\n</a>";
        assert_eq!(
            tag_depths_for_lines(nested, &range(1, 9)),
            vec![1, 2, 3, 4, 5, 6, 6, 6, 6]
        );
        let tall = "<r>\n".repeat(3_000);
        assert_eq!(
            tag_depths_for_lines(&tall, &range(1, 5_000)).len(),
            MAX_TAG_DEPTH_LINES
        );
    }

    #[test]
    fn keeps_unclosed_tags_open_to_the_end_and_ignores_tags_dropped_by_a_mismatched_close() {
        // `<li>` is never closed: `</ul>` drops it, so only `<ul>` covers the lines.
        assert_eq!(
            tag_depths_for_lines("<ul>\n<li>\nx\n</ul>\ny", &range(1, 5)),
            vec![1, 1, 1, 1, 0]
        );
        // `<section>` is never closed at all and reaches the last line.
        assert_eq!(
            tag_depths_for_lines("<section>\n<p>\nx\n</p>\ny", &range(1, 5)),
            vec![1, 2, 2, 2, 1]
        );
    }

    #[test]
    fn serves_html_and_xml_buffers_and_follows_edits_by_revision() {
        let store = store_with("b1", "/tmp/page.html", PAGE);
        let before = buffer_tag_depths(&store, "b1", &range(4, 3)).expect("depths");
        assert_eq!(before.depths, vec![3, 4, 4]);

        // Wrap `<p>` and `<br>` into a new `<div>` line pair: the lines below shift and deepen.
        store
            .with_session("b1", |session| {
                session.set_caret(crate::EditorPosition::new(5, 1));
                session.insert_text("<div>\n");
                session.set_caret(crate::EditorPosition::new(8, 1));
                session.insert_text("</div>\n");
                Ok(())
            })
            .expect("edit");
        let edited = buffer_tag_depths(&store, "b1", &range(4, 6)).expect("depths after edit");
        assert_eq!(edited.depths, vec![3, 4, 5, 5, 4, 3]);
        assert!(edited.document_revision > before.document_revision);

        let xml = store_with(
            "x1",
            "/tmp/pom.xml",
            "<project>\n  <name>a</name>\n</project>\n",
        );
        assert_eq!(
            buffer_tag_depths(&xml, "x1", &range(1, 4))
                .expect("xml")
                .depths,
            vec![1, 2, 1, 0]
        );
    }

    #[test]
    fn answers_empty_for_other_languages_and_unknown_buffers_fail() {
        let ts = store_with("t1", "/tmp/app.ts", "const a = <T>(x: T) => x;\n");
        assert!(
            buffer_tag_depths(&ts, "t1", &range(1, 10))
                .expect("ts")
                .depths
                .is_empty()
        );
        assert!(buffer_tag_depths(&ts, "missing", &[1]).is_err());
    }
}
