//! Conditional, minimal apply for `Compare with Clipboard` (Prompt 037).
//!
//! Replaces `[start, end)` with `text` under a single buffer lock **only** when the buffer is
//! writable and `Document::revision() == expected_revision`. Before writing, identical leading
//! and trailing lines are trimmed so Undo, incremental LSP `didChange` (UTF-16 positions),
//! Collab CRDT, and Local History see only the changed block. All mutations flow through
//! `EditorSession::apply_document_edits` (no side channel).

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::compare_source::{CompareEol, count_compare_lines};
use crate::document::{
    CoalesceKind, Document, DocumentMutationEvent, EditDelta, EditorPosition, LineEnding,
    normalize_line_endings,
};
use crate::read_only_encoding::{ReadOnlyReason, detect_read_only_reason};
use crate::session::{Caret, EditorSession, EditorSessionStore, ViewportFrame};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};

/// Pure core outcome returned by [`EditorSession::apply_compare_result`] before frame projection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompareApplyOutcome {
    pub end: EditorPosition,
    pub revision: u64,
    pub changed: bool,
    pub line_count: u32,
    pub byte_len: u64,
    pub eol: CompareEol,
}

/// IPC payload returned by `editor_apply_compare_result`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CompareApplyResult {
    pub frame: ViewportFrame,
    pub end: EditorPosition,
    pub revision: u64,
    pub changed: bool,
    pub line_count: u32,
    pub byte_len: u64,
    pub eol: CompareEol,
}

/// Minimal pre-edit replacement inside `[start, end)` (used locally and for remote routing).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompareMinimalEdit {
    pub start_char: usize,
    pub end_char: usize,
    pub start: EditorPosition,
    pub end: EditorPosition,
    pub replacement: String,
}

/// Validated plan produced under the session lock before mutating the rope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompareApplyPlan {
    pub range_start: usize,
    pub range_end: usize,
    pub ordered_start: EditorPosition,
    pub ordered_end: EditorPosition,
    pub new_lf_chars: usize,
    pub minimal_edit: Option<CompareMinimalEdit>,
    pub line_count: u32,
    pub byte_len: u64,
    pub eol: CompareEol,
}

/// Pre- or post-edit caret ranges restored alongside an undo/redo step.
pub(crate) type HistorySelection = Vec<(EditorPosition, EditorPosition)>;
/// Deltas and optional restored caret ranges returned by undo/redo.
pub(crate) type HistoryStepResult = (Vec<EditDelta>, Option<HistorySelection>);

impl Document {
    /// Overrides the document revision (used to keep revisions strictly monotonic across reloads).
    pub(crate) fn with_revision(mut self, revision: u64) -> Self {
        self.revision = revision;
        self
    }

    /// Attaches pre-/post-edit caret ranges to the latest undo transaction so one undo/redo step
    /// restores the exact selection alongside the text.
    pub(crate) fn set_last_undo_selection(
        &mut self,
        before: HistorySelection,
        after: HistorySelection,
    ) {
        if let Some(last) = self.undo.undo.last_mut() {
            last.selection_snapshot = Some((before, after));
        }
    }

    /// Undoes the latest transaction and returns `(deltas, optional_before_selection)`.
    pub(crate) fn undo_with_selection(&mut self) -> Option<HistoryStepResult> {
        let tx = self.undo.pop_undo()?;
        let mut deltas = Vec::new();
        let mut incremental_changes = Vec::new();
        let rev = self.revision.saturating_add(1);
        self.apply_undo_transaction_steps(&tx, &mut deltas, &mut incremental_changes, rev);
        if !incremental_changes.is_empty() {
            self.pending_changes
                .push(DocumentMutationEvent::Incremental {
                    changes: incremental_changes,
                });
        }
        self.state_id = tx.before_state_id;
        self.revision = rev;
        Some((deltas, tx.selection_snapshot.map(|(before, _)| before)))
    }

    /// Redoes the latest undone transaction and returns `(deltas, optional_after_selection)`.
    pub(crate) fn redo_with_selection(&mut self) -> Option<HistoryStepResult> {
        let tx = self.undo.pop_redo()?;
        let mut deltas = Vec::new();
        let mut incremental_changes = Vec::new();
        let rev = self.revision.saturating_add(1);
        self.apply_redo_transaction_steps(&tx, &mut deltas, &mut incremental_changes, rev);
        if !incremental_changes.is_empty() {
            self.pending_changes
                .push(DocumentMutationEvent::Incremental {
                    changes: incremental_changes,
                });
        }
        self.state_id = tx.after_state_id;
        self.revision = rev;
        Some((deltas, tx.selection_snapshot.map(|(_, after)| after)))
    }
}

/// Computes the minimal line-wise edit `(edit_start_char, edit_end_char, replacement)` transforming
/// `old_lf` (starting at `range_start_char` in the rope) into `new_lf`.
///
/// Both strings must already use `\n` line endings. Returns `None` when `old_lf == new_lf`.
pub fn compute_minimal_line_edit(
    old_lf: &str,
    new_lf: &str,
    range_start_char: usize,
) -> Option<(usize, usize, String)> {
    if old_lf == new_lf {
        return None;
    }

    let old_lines: Vec<&str> = old_lf.split_inclusive('\n').collect();
    let new_lines: Vec<&str> = new_lf.split_inclusive('\n').collect();

    let mut prefix = 0usize;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }

    let mut old_end = old_lines.len();
    let mut new_end = new_lines.len();
    while old_end > prefix && new_end > prefix && old_lines[old_end - 1] == new_lines[new_end - 1] {
        old_end -= 1;
        new_end -= 1;
    }

    let prefix_chars: usize = old_lines[..prefix].iter().map(|s| s.chars().count()).sum();
    let mut old_mid_chars: usize = old_lines[prefix..old_end]
        .iter()
        .map(|s| s.chars().count())
        .sum();
    let mut replacement = new_lines[prefix..new_end].concat();

    // When both changed blocks end with a line break, exclude that shared trailing `\n` so
    // replacing a single line keeps the edit strictly on that line (`start_line == end_line`).
    let old_mid_ends_lf = old_end > prefix
        && old_lines
            .get(old_end - 1)
            .is_some_and(|line| line.ends_with('\n'));
    if old_mid_ends_lf && replacement.ends_with('\n') {
        old_mid_chars = old_mid_chars.saturating_sub(1);
        replacement.pop();
    }

    let edit_start_char = range_start_char + prefix_chars;
    let edit_end_char = edit_start_char + old_mid_chars;
    Some((edit_start_char, edit_end_char, replacement))
}

fn metrics_for_lf_with_doc_eol(lf_text: &str, line_ending: LineEnding) -> (u32, u64, CompareEol) {
    let breaks = lf_text.as_bytes().iter().filter(|&&b| b == b'\n').count() as u64;
    let extra_per_break = line_ending.as_str().len() as u64 - 1;
    let byte_len = lf_text.len() as u64 + breaks * extra_per_break;
    let line_count = u32::try_from(count_compare_lines(lf_text)).unwrap_or(u32::MAX);
    let eol = if breaks == 0 {
        CompareEol::None
    } else {
        CompareEol::from(line_ending)
    };
    (line_count, byte_len, eol)
}

fn read_only_compare_error(reason: Option<ReadOnlyReason>) -> DcError {
    let mut params = BTreeMap::new();
    let label = reason.map(ReadOnlyReason::label).unwrap_or("read-only");
    params.insert("reason".to_string(), label.to_string());
    if let Some(r) = reason {
        params.insert("reasonCode".to_string(), r.code().to_string());
    }
    DcError::localized(
        DcErrorCode::PermissionDenied,
        "errors.compare.readOnly",
        params,
        format!("Cannot apply changes to a read-only buffer ({label})."),
    )
}

fn document_changed_error(expected: u64, actual: u64) -> DcError {
    let mut params = BTreeMap::new();
    params.insert("expected".to_string(), expected.to_string());
    params.insert("actual".to_string(), actual.to_string());
    DcError::localized(
        DcErrorCode::InvalidInput,
        "errors.compare.documentChanged",
        params,
        format!(
            "The editor content changed since the comparison snapshot (expected revision {expected}, actual {actual})."
        ),
    )
}

impl EditorSession {
    /// Replaces the buffer contents from freshly loaded disk text while keeping path, language,
    /// read-only state and a strictly monotonic revision (`prev_rev + 1`) so staleness guards
    /// always notice external reloads.
    pub fn reload_from_text(&mut self, text: &str) {
        let prev_rev = self.document.revision();
        let path = self.document.path().map(PathBuf::from);
        let lang = self.language();
        let prev_manual_ro = self.read_only_reason == Some(ReadOnlyReason::ManualToggle);

        let mut doc = Document::from_text(text).with_revision(prev_rev.saturating_add(1));
        if let Some(ref p) = path {
            doc = doc.with_path(p.clone());
        }
        let mut fresh = Self::from_document(doc);
        fresh.set_language(lang);
        if let Some(ref p) = path
            && let Some(reason) = detect_read_only_reason(p)
        {
            fresh.set_read_only_with_reason(Some(reason));
        } else if prev_manual_ro {
            fresh.set_read_only_with_reason(Some(ReadOnlyReason::ManualToggle));
        }
        fresh.bookmarks = std::mem::take(&mut self.bookmarks);
        fresh.bookmarks.on_full_reload(fresh.line_count());
        *self = fresh;
    }

    /// Validates writability and `expected_revision` and computes the minimal edit plan without
    /// modifying the document.
    pub fn plan_compare_apply(
        &self,
        start: EditorPosition,
        end: EditorPosition,
        text: &str,
        expected_revision: u64,
    ) -> DcResult<CompareApplyPlan> {
        if self.is_read_only() {
            return Err(read_only_compare_error(self.read_only_reason()));
        }
        let actual_rev = self.document.revision();
        if actual_rev != expected_revision {
            return Err(document_changed_error(expected_revision, actual_rev));
        }

        let s = self.document.pos_to_char(start);
        let e = self.document.pos_to_char(end);
        let (range_start, range_end) = if s <= e { (s, e) } else { (e, s) };
        let ordered_start = self.document.char_to_pos(range_start);
        let ordered_end = self.document.char_to_pos(range_end);

        let old_lf = self.document.slice_chars(range_start, range_end);
        let new_lf = normalize_line_endings(text);
        let new_lf_chars = new_lf.chars().count();
        let (line_count, byte_len, eol) =
            metrics_for_lf_with_doc_eol(&new_lf, self.document.line_ending());

        let minimal_edit = compute_minimal_line_edit(&old_lf, &new_lf, range_start).map(
            |(start_char, end_char, replacement)| CompareMinimalEdit {
                start_char,
                end_char,
                start: self.document.char_to_pos(start_char),
                end: self.document.char_to_pos(end_char),
                replacement,
            },
        );

        Ok(CompareApplyPlan {
            range_start,
            range_end,
            ordered_start,
            ordered_end,
            new_lf_chars,
            minimal_edit,
            line_count,
            byte_len,
            eol,
        })
    }

    /// Conditionally replaces `[start, end)` with `text` when writable and `revision == expected_revision`.
    ///
    /// Runs through the standard `apply_document_edits` pipeline in a single isolated undo step
    /// that restores both previous text and previous selection on undo.
    pub fn apply_compare_result(
        &mut self,
        start: EditorPosition,
        end: EditorPosition,
        text: &str,
        expected_revision: u64,
    ) -> DcResult<CompareApplyOutcome> {
        let plan = self.plan_compare_apply(start, end, text, expected_revision)?;
        let Some(minimal) = plan.minimal_edit else {
            return Ok(CompareApplyOutcome {
                end: plan.ordered_end,
                revision: self.document.revision(),
                changed: false,
                line_count: plan.line_count,
                byte_len: plan.byte_len,
                eol: plan.eol,
            });
        };

        let before_carets: Vec<(EditorPosition, EditorPosition)> =
            self.carets.iter().map(|c| (c.anchor, c.head)).collect();
        let matched_selection_direction =
            if self.carets.len() == 1 && plan.range_start < plan.range_end {
                self.carets.first().and_then(|c| {
                    let (cs, ce) = c.char_range(&self.document);
                    (cs == plan.range_start && ce == plan.range_end).then_some(c.anchor > c.head)
                })
            } else {
                None
            };

        self.document.break_undo_group();
        self.apply_document_edits(
            vec![(minimal.start_char, minimal.end_char, minimal.replacement)],
            CoalesceKind::None,
        );
        self.document.break_undo_group();

        let new_end = self
            .document
            .char_to_pos(plan.range_start + plan.new_lf_chars);
        if let Some(was_backward) = matched_selection_direction {
            let (anchor, head) = if was_backward {
                (new_end, plan.ordered_start)
            } else {
                (plan.ordered_start, new_end)
            };
            self.carets = vec![Caret {
                anchor,
                head,
                virtual_col: None,
            }];
            self.block_selection = None;
        }
        let after_carets: Vec<(EditorPosition, EditorPosition)> =
            self.carets.iter().map(|c| (c.anchor, c.head)).collect();
        self.document
            .set_last_undo_selection(before_carets, after_carets);

        Ok(CompareApplyOutcome {
            end: new_end,
            revision: self.document.revision(),
            changed: true,
            line_count: plan.line_count,
            byte_len: plan.byte_len,
            eol: plan.eol,
        })
    }
}

impl EditorSessionStore {
    /// Atomically applies a compare result under the session lock and projects a viewport frame.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_compare_result(
        &self,
        buffer_id: &str,
        view_id: Option<&str>,
        start: EditorPosition,
        end: EditorPosition,
        text: &str,
        expected_revision: u64,
        first_line: usize,
        visible_rows: usize,
        first_col: usize,
        visible_cols: usize,
    ) -> DcResult<CompareApplyResult> {
        self.with_session(buffer_id, |session| {
            session.with_view(view_id, |view| {
                let outcome = view.apply_compare_result(start, end, text, expected_revision)?;
                let frame = view.viewport_frame(first_line, visible_rows, first_col, visible_cols);
                Ok(CompareApplyResult {
                    frame,
                    end: outcome.end,
                    revision: outcome.revision,
                    changed: outcome.changed,
                    line_count: outcome.line_count,
                    byte_len: outcome.byte_len,
                    eol: outcome.eol,
                })
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::DocumentMutationEvent;

    fn pos(line: usize, column: usize) -> EditorPosition {
        EditorPosition::new(line, column)
    }

    #[test]
    fn matching_revision_replaces_range_and_one_undo_restores_text_and_selection() {
        let mut s = EditorSession::from_text("alpha\nbeta\ngamma\ndelta\n");
        s.set_selection(pos(2, 1), pos(4, 1));
        let snap = s.compare_source().expect("snapshot");
        assert_eq!(snap.text, "beta\ngamma\n");
        assert_eq!(snap.revision, 0);

        let out = s
            .apply_compare_result(
                snap.start,
                snap.end,
                "beta\nGAMMA_1\nGAMMA_2\n",
                snap.revision,
            )
            .expect("apply");
        assert!(out.changed);
        assert!(out.revision > snap.revision);
        assert_eq!(out.end, pos(5, 1));
        assert_eq!(out.line_count, 3);
        assert_eq!(s.text(), "alpha\nbeta\nGAMMA_1\nGAMMA_2\ndelta\n");
        assert!(s.is_dirty());
        assert_eq!(s.primary_caret().anchor, pos(2, 1));
        assert_eq!(s.primary_caret().head, pos(5, 1));

        // Exactly one undo restores previous text AND previous selection.
        assert!(s.undo());
        assert_eq!(s.text(), "alpha\nbeta\ngamma\ndelta\n");
        assert!(!s.is_dirty());
        assert_eq!(s.primary_caret().anchor, pos(2, 1));
        assert_eq!(s.primary_caret().head, pos(4, 1));
        assert!(!s.document().can_undo());

        // Redo re-applies both text and updated selection.
        assert!(s.redo());
        assert_eq!(s.text(), "alpha\nbeta\nGAMMA_1\nGAMMA_2\ndelta\n");
        assert!(s.is_dirty());
        assert_eq!(s.primary_caret().anchor, pos(2, 1));
        assert_eq!(s.primary_caret().head, pos(5, 1));
    }

    #[test]
    fn backward_selection_direction_is_preserved_across_apply_and_undo() {
        let mut s = EditorSession::from_text("one\ntwo\nthree\n");
        s.set_selection(pos(3, 1), pos(2, 1));
        let snap = s.compare_source().expect("snapshot");
        let out = s
            .apply_compare_result(snap.start, snap.end, "TWO\n", snap.revision)
            .expect("apply");
        assert!(out.changed);
        assert_eq!(s.primary_caret().anchor, pos(3, 1));
        assert_eq!(s.primary_caret().head, pos(2, 1));
        assert!(s.undo());
        assert_eq!(s.text(), "one\ntwo\nthree\n");
        assert_eq!(s.primary_caret().anchor, pos(3, 1));
        assert_eq!(s.primary_caret().head, pos(2, 1));
    }

    #[test]
    fn wrong_revision_fails_without_modifying_document_or_revision() {
        let mut s = EditorSession::from_text("one\ntwo\nthree\n");
        let snap = s.compare_source().expect("snapshot");
        s.set_caret(pos(1, 1));
        s.insert_text("// concurrent\n");
        let _ = s.drain_pending_changes();
        let before_bytes = s.text().into_bytes();
        let rev_before = s.document().revision();

        let err = s
            .apply_compare_result(snap.start, snap.end, "changed\n", snap.revision)
            .expect_err("revision mismatch");
        assert_eq!(err.code, DcErrorCode::InvalidInput);
        assert_eq!(
            err.message_key.as_deref(),
            Some("errors.compare.documentChanged")
        );
        assert_eq!(err.params.get("expected"), Some(&snap.revision.to_string()));
        assert_eq!(err.params.get("actual"), Some(&rev_before.to_string()));
        assert_eq!(s.text().into_bytes(), before_bytes);
        assert_eq!(s.document().revision(), rev_before);
        assert!(s.drain_pending_changes().is_empty());
    }

    #[test]
    fn read_only_buffer_fails_without_modifying_document() {
        for reason in [
            ReadOnlyReason::ManualToggle,
            ReadOnlyReason::OsPermission,
            ReadOnlyReason::LibraryPath,
            ReadOnlyReason::BinaryAsset,
        ] {
            let mut s = EditorSession::from_text("keep me\n");
            s.set_read_only_with_reason(Some(reason));
            let snap = s.compare_source().expect("snapshot");
            assert!(snap.read_only);
            assert_eq!(snap.read_only_reason, Some(reason));

            let err = s
                .apply_compare_result(snap.start, snap.end, "overwrite\n", snap.revision)
                .expect_err("read-only must fail");
            assert_eq!(err.code, DcErrorCode::PermissionDenied);
            assert_eq!(err.message_key.as_deref(), Some("errors.compare.readOnly"));
            assert_eq!(
                err.params.get("reason").map(String::as_str),
                Some(reason.label())
            );
            assert_eq!(
                err.params.get("reasonCode").map(String::as_str),
                Some(reason.code())
            );
            assert_eq!(s.text(), "keep me\n");
            assert_eq!(s.document().revision(), snap.revision);
        }
    }

    #[test]
    fn minimal_edit_on_10000_lines_only_emits_the_single_changed_line() {
        let lines: Vec<String> = (1..=10_000).map(|i| format!("line-{i:05}\n")).collect();
        let original = lines.concat();
        let mut modified_lines = lines;
        modified_lines[4999] = "LINE-05000-UPDATED\n".to_string();
        let updated = modified_lines.concat();

        let mut s = EditorSession::from_text(&original);
        let snap = s.compare_source().expect("snapshot");
        let _ = s.drain_pending_changes();

        let out = s
            .apply_compare_result(snap.start, snap.end, &updated, snap.revision)
            .expect("apply");
        assert!(out.changed);
        assert_eq!(s.text(), updated);

        // Verify the exact incremental LSP didChange payload: ONLY 0-based line 4999.
        let events = s.drain_pending_changes();
        assert_eq!(events.len(), 1);
        let DocumentMutationEvent::Incremental { changes } = &events[0] else {
            panic!("expected incremental mutation event");
        };
        assert_eq!(changes.len(), 1);
        let rec = &changes[0];
        assert_eq!(rec.start_line, 4999);
        assert_eq!(rec.end_line, 4999);
        assert_eq!(rec.start_col, 0);
        assert_eq!(rec.end_col, "line-05000".len());
        assert_eq!(rec.new_text, "LINE-05000-UPDATED");
    }

    #[test]
    fn unchanged_text_and_eol_only_diff_are_no_ops() {
        let mut s = EditorSession::from_text("alpha\nbeta\n");
        let snap = s.compare_source().expect("snapshot");
        let _ = s.drain_pending_changes();

        let same = s
            .apply_compare_result(snap.start, snap.end, "alpha\nbeta\n", snap.revision)
            .expect("no-op");
        assert!(!same.changed);
        assert_eq!(same.revision, snap.revision);
        assert!(!s.is_dirty());
        assert!(!s.document().can_undo());
        assert!(s.drain_pending_changes().is_empty());

        // CRLF text with identical lines applied to an LF document is also a no-op.
        let crlf_same = s
            .apply_compare_result(snap.start, snap.end, "alpha\r\nbeta\r\n", snap.revision)
            .expect("crlf no-op");
        assert!(!crlf_same.changed);
        assert_eq!(crlf_same.revision, snap.revision);
        assert!(!s.is_dirty());
    }

    #[test]
    fn multibyte_umlauts_emoji_cjk_boundaries_produce_exact_scalar_and_utf16_positions() {
        // Line 1: "x äöü 😀 漢字 y"
        // Scalar cols (1-based): x(1) ' '(2) ä(3) ö(4) ü(5) ' '(6) 😀(7) ' '(8) 漢(9) 字(10) ' '(11) y(12)
        // UTF-16 cols (0-based): x(0) ' '(1) ä(2) ö(3) ü(4) ' '(5) 😀(6..8) ' '(8) 漢(9) 字(10) ' '(11) y(12)
        let mut s =
            EditorSession::from_text("x \u{e4}\u{f6}\u{fc} \u{1f600} \u{6f22}\u{5b57} y\nsecond\n");
        // Select " 😀 漢" -> scalar cols 6..10 (exclusive).
        s.set_selection(pos(1, 6), pos(1, 10));
        let snap = s.compare_source().expect("snapshot");
        assert_eq!(snap.text, " \u{1f600} \u{6f22}");
        let _ = s.drain_pending_changes();

        let out = s
            .apply_compare_result(snap.start, snap.end, " \u{1f680} \u{8a9e}", snap.revision)
            .expect("apply");
        assert!(out.changed);
        assert_eq!(out.end, pos(1, 10));
        assert_eq!(
            s.text(),
            "x \u{e4}\u{f6}\u{fc} \u{1f680} \u{8a9e}\u{5b57} y\nsecond\n"
        );

        let events = s.drain_pending_changes();
        let DocumentMutationEvent::Incremental { changes } = &events[0] else {
            panic!("expected incremental");
        };
        assert_eq!(changes[0].start_line, 0);
        assert_eq!(changes[0].start_col, 5); // 0-based scalar col
        assert_eq!(changes[0].start_utf16_col, 5); // "x äöü" = 5 UTF-16 code units
        assert_eq!(changes[0].end_col, 9); // before 字
        assert_eq!(changes[0].end_utf16_col, 10); // 😀 occupies 2 UTF-16 code units!
    }

    #[test]
    fn boundaries_doc_start_doc_end_empty_replacement_and_whole_doc() {
        // Start of document
        let mut s = EditorSession::from_text("first\nsecond\nthird");
        s.set_selection(pos(1, 1), pos(1, 6));
        let snap = s.compare_source().expect("snap");
        let out = s
            .apply_compare_result(snap.start, snap.end, "FIRST", snap.revision)
            .expect("apply");
        assert_eq!(s.text(), "FIRST\nsecond\nthird");
        assert_eq!(out.end, pos(1, 6));

        // End of document + empty replacement (deletion)
        s.set_selection(pos(3, 1), pos(3, 6));
        let snap = s.compare_source().expect("snap");
        let out = s
            .apply_compare_result(snap.start, snap.end, "", snap.revision)
            .expect("apply");
        assert_eq!(s.text(), "FIRST\nsecond\n");
        assert_eq!(out.end, pos(3, 1));
        assert_eq!(out.line_count, 0);

        // Whole document replaced with empty text
        s.set_caret(pos(1, 1));
        let snap = s.compare_source().expect("snap");
        assert!(snap.whole_document);
        let out = s
            .apply_compare_result(snap.start, snap.end, "", snap.revision)
            .expect("apply");
        assert_eq!(s.text(), "");
        assert_eq!(out.end, pos(1, 1));
        assert_eq!(out.line_count, 0);
    }

    #[test]
    fn preserves_document_line_endings_for_lf_crlf_cr_and_mixed_on_load() {
        // CRLF clipboard text applied into LF document stays LF.
        let mut lf = EditorSession::from_text("a\nb\nc\n");
        let snap = lf.compare_source().expect("snap");
        let out = lf
            .apply_compare_result(snap.start, snap.end, "a\r\nB\r\nc\r\n", snap.revision)
            .expect("apply");
        assert_eq!(lf.line_ending(), LineEnding::Lf);
        assert_eq!(lf.text(), "a\nB\nc\n");
        assert_eq!(out.eol, CompareEol::Lf);
        assert_eq!(out.byte_len, 6);

        // LF text applied into CRLF document preserves CRLF (and reports CRLF byte_len).
        let mut crlf = EditorSession::from_text("a\r\nb\r\nc\r\n");
        let snap = crlf.compare_source().expect("snap");
        let out = crlf
            .apply_compare_result(snap.start, snap.end, "a\nB\nc\n", snap.revision)
            .expect("apply");
        assert_eq!(crlf.line_ending(), LineEnding::Crlf);
        assert_eq!(
            crlf.compare_source().expect("after").text,
            "a\r\nB\r\nc\r\n"
        );
        assert_eq!(out.eol, CompareEol::Crlf);
        assert_eq!(out.byte_len, 9);

        // Mixed-on-load file: editing one line keeps line_ending and mixed flag, touches only changed line.
        let mut mixed = EditorSession::from_text("one\r\ntwo\nthree\r\n");
        let snap = mixed.compare_source().expect("snap");
        assert!(snap.mixed_eol_on_load);
        let _ = mixed.drain_pending_changes();
        let out = mixed
            .apply_compare_result(snap.start, snap.end, "one\nTWO\nthree\n", snap.revision)
            .expect("apply");
        assert!(out.changed);
        assert_eq!(mixed.line_ending(), LineEnding::Crlf);
        assert!(mixed.document().had_mixed_line_endings());
        let events = mixed.drain_pending_changes();
        let DocumentMutationEvent::Incremental { changes } = &events[0] else {
            panic!("expected incremental");
        };
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].start_line, 1);
        assert_eq!(changes[0].end_line, 1);
    }

    #[test]
    fn consecutive_applies_advance_revision_and_each_is_one_undo_step() {
        let mut s = EditorSession::from_text("a\nb\nc\n");
        let snap = s.compare_source().expect("snap");
        let first = s
            .apply_compare_result(snap.start, snap.end, "a\nB1\nc\n", snap.revision)
            .expect("first");
        let second = s
            .apply_compare_result(snap.start, first.end, "a\nB2\nc\n", first.revision)
            .expect("second");
        assert!(second.revision > first.revision);
        assert_eq!(s.text(), "a\nB2\nc\n");
        assert!(s.undo());
        assert_eq!(s.text(), "a\nB1\nc\n");
        assert!(s.undo());
        assert_eq!(s.text(), "a\nb\nc\n");
    }

    #[test]
    fn reload_from_text_strictly_increments_revision() {
        let mut s = EditorSession::from_text("initial\n");
        let rev0 = s.document().revision();
        s.reload_from_text("changed on disk\n");
        let rev1 = s.document().revision();
        assert!(rev1 > rev0);
        assert_eq!(s.text(), "changed on disk\n");
        let err = s
            .apply_compare_result(pos(1, 1), pos(2, 1), "stale\n", rev0)
            .expect_err("must reject stale revision after reload");
        assert_eq!(
            err.message_key.as_deref(),
            Some("errors.compare.documentChanged")
        );
    }

    #[test]
    fn store_apply_reports_unknown_buffer() {
        let store = EditorSessionStore::new();
        let err = store
            .apply_compare_result("missing", None, pos(1, 1), pos(1, 1), "x", 0, 1, 40, 0, 120)
            .expect_err("unknown buffer");
        assert_eq!(err.code, DcErrorCode::NotFound);
    }
}
