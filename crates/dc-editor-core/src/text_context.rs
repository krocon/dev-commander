//! Bounded text excerpts of a [`Document`]: the text around a position plus the top of the file.
//!
//! Consumers that run while the user types (AI inline completion prefix/suffix, imports, open-tab
//! headers) read these instead of transferring the whole document over IPC.

use crate::document::{Document, EditorPosition};
use serde::{Deserialize, Serialize};

/// Hard upper bound (Unicode scalar values) for each part of a [`TextContextSlice`], whatever
/// limits the caller asks for. Keeps the IPC payload bounded even on a 50 MB single-line file.
pub const MAX_TEXT_CONTEXT_PART_CHARS: usize = 16_384;

/// Hard upper bound for the number of leading lines in [`TextContextSlice::head`].
pub const MAX_TEXT_CONTEXT_HEAD_LINES: usize = 400;

/// Caller-supplied limits for [`Document::text_context`]. A limit of `0` skips that part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct TextContextLimits {
    /// Characters kept immediately before the position.
    pub max_prefix_chars: usize,
    /// Characters kept immediately after the position.
    pub max_suffix_chars: usize,
    /// Leading document lines returned in `head`.
    pub head_lines: usize,
    /// Characters kept from those leading lines.
    pub head_max_chars: usize,
}

/// Bounded excerpt of a buffer for consumers that need text around a position (AI inline
/// completion prefix/suffix) or the top of a file (imports, open-tab headers) without ever
/// transferring the whole document over IPC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct TextContextSlice {
    pub prefix: String,
    pub suffix: String,
    pub head: String,
}

impl Document {
    /// Cuts a bounded excerpt out of the rope: up to `max_prefix_chars` before and
    /// `max_suffix_chars` after `position` (both empty without a position), plus the first
    /// `head_lines` lines capped at `head_max_chars`. Every part is additionally clamped to
    /// [`MAX_TEXT_CONTEXT_PART_CHARS`], so the cost is O(log N + returned chars) and independent
    /// of the document size.
    pub fn text_context(
        &self,
        position: Option<EditorPosition>,
        limits: TextContextLimits,
    ) -> TextContextSlice {
        let (prefix, suffix) = match position {
            Some(pos) => {
                let caret = self.pos_to_char(pos);
                let start =
                    caret.saturating_sub(limits.max_prefix_chars.min(MAX_TEXT_CONTEXT_PART_CHARS));
                let end = caret
                    .saturating_add(limits.max_suffix_chars.min(MAX_TEXT_CONTEXT_PART_CHARS))
                    .min(self.rope().len_chars());
                (
                    self.rope().slice(start..caret).to_string(),
                    self.rope().slice(caret..end).to_string(),
                )
            }
            None => (String::new(), String::new()),
        };
        TextContextSlice {
            prefix,
            suffix,
            head: self.head_text(limits.head_lines, limits.head_max_chars),
        }
    }

    /// First `max_lines` lines joined by `\n` (no trailing line break), cut to `max_chars`.
    fn head_text(&self, max_lines: usize, max_chars: usize) -> String {
        let max_lines = max_lines.min(MAX_TEXT_CONTEXT_HEAD_LINES);
        let max_chars = max_chars.min(MAX_TEXT_CONTEXT_PART_CHARS);
        if max_lines == 0 || max_chars == 0 {
            return String::new();
        }
        let ends_at_line_break = max_lines < self.rope().len_lines();
        let line_bound = if ends_at_line_break {
            self.rope().line_to_char(max_lines)
        } else {
            self.rope().len_chars()
        };
        let end = line_bound.min(max_chars);
        let mut head = self.rope().slice(..end).to_string();
        // Drop the line break that terminates the last requested line.
        if ends_at_line_break && end == line_bound && head.ends_with('\n') {
            head.pop();
            if head.ends_with('\r') {
                head.pop();
            }
        }
        head
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::CoalesceKind;

    #[test]
    fn text_context_cuts_prefix_suffix_and_head_around_a_position() {
        let doc = Document::from_text("import a;\nimport b;\nconst x = 1;\nreturn x;\n");
        let all = TextContextLimits {
            max_prefix_chars: 1_000,
            max_suffix_chars: 1_000,
            head_lines: 2,
            head_max_chars: 1_000,
        };
        // Caret between `const x = ` and `1;` on line 3.
        let pos = EditorPosition {
            line: 3,
            column: 11,
        };
        let ctx = doc.text_context(Some(pos), all);
        assert_eq!(ctx.prefix, "import a;\nimport b;\nconst x = ");
        assert_eq!(ctx.suffix, "1;\nreturn x;\n");
        assert_eq!(ctx.head, "import a;\nimport b;");

        let tight = TextContextLimits {
            max_prefix_chars: 4,
            max_suffix_chars: 2,
            head_lines: 2,
            head_max_chars: 6,
        };
        let ctx = doc.text_context(Some(pos), tight);
        assert_eq!(ctx.prefix, "x = ");
        assert_eq!(ctx.suffix, "1;");
        assert_eq!(ctx.head, "import");

        // Without a position only the head is returned; zero limits skip a part entirely.
        let head_only = doc.text_context(None, all);
        assert_eq!(head_only.prefix, "");
        assert_eq!(head_only.suffix, "");
        assert_eq!(head_only.head, "import a;\nimport b;");
        let nothing = doc.text_context(Some(pos), TextContextLimits::default());
        assert_eq!(
            (nothing.prefix, nothing.suffix, nothing.head),
            (String::new(), String::new(), String::new())
        );

        // More head lines than the document has: the whole text, trailing newline included.
        let whole = doc.text_context(
            None,
            TextContextLimits {
                head_lines: 50,
                head_max_chars: 1_000,
                ..TextContextLimits::default()
            },
        );
        assert_eq!(whole.head, doc.text());
    }

    #[test]
    fn text_context_clamps_positions_counts_scalars_and_follows_edits() {
        let mut doc = Document::from_text("aé😀b\nzweite");
        let limits = TextContextLimits {
            max_prefix_chars: 2,
            max_suffix_chars: 2,
            head_lines: 1,
            head_max_chars: 3,
        };
        // Columns are Unicode scalar values, so multi-byte characters are never split.
        let ctx = doc.text_context(Some(EditorPosition { line: 1, column: 4 }), limits);
        assert_eq!(ctx.prefix, "é😀");
        assert_eq!(ctx.suffix, "b\n");
        assert_eq!(ctx.head, "aé😀");

        // Out-of-range positions clamp to the end of the last line.
        let ctx = doc.text_context(
            Some(EditorPosition {
                line: 99,
                column: 99,
            }),
            limits,
        );
        assert_eq!(ctx.prefix, "te");
        assert_eq!(ctx.suffix, "");

        doc.replace_range(0, 0, "x", CoalesceKind::Insert);
        assert_eq!(doc.text_context(None, limits).head, "xaé");
    }

    #[test]
    fn text_context_stays_bounded_on_a_huge_single_line() {
        let doc = Document::from_text(&"x".repeat(2 * 1024 * 1024));
        let greedy = TextContextLimits {
            max_prefix_chars: usize::MAX,
            max_suffix_chars: usize::MAX,
            head_lines: usize::MAX,
            head_max_chars: usize::MAX,
        };
        let ctx = doc.text_context(
            Some(EditorPosition {
                line: 1,
                column: 1_000_001,
            }),
            greedy,
        );
        assert_eq!(ctx.prefix.len(), MAX_TEXT_CONTEXT_PART_CHARS);
        assert_eq!(ctx.suffix.len(), MAX_TEXT_CONTEXT_PART_CHARS);
        assert_eq!(ctx.head.len(), MAX_TEXT_CONTEXT_PART_CHARS);

        let many_lines = Document::from_text(&"l\n".repeat(1_000));
        let head = many_lines.text_context(None, greedy).head;
        assert_eq!(head.lines().count(), MAX_TEXT_CONTEXT_HEAD_LINES);
        assert!(!head.ends_with('\n'));
    }
}
