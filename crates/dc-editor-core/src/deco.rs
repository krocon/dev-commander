//! External decorations (diagnostics, search hits, markers) with automatic edit range tracking.
//!
//! Derived from `krocon/editlicious` (MIT) (`ed-core/src/editor/deco.rs` & `track.rs`).

use crate::document::{Document, EditDelta};
use serde::{Deserialize, Serialize};

/// Visual category of an editor decoration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum DecorationKind {
    Error,
    Warning,
    Info,
    Hint,
    Deprecated,
    Unused,
    SearchHit,
}

/// How a decoration reacts when text inside its range is edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DecorationOnEdit {
    /// Shift and resize the range with the surrounding text.
    #[default]
    Track,
    /// Remove the decoration if any edit touches its interior.
    Remove,
}

/// Direction bias when mapping a position through an insertion at that exact offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bias {
    Left,
    Right,
}

/// Maps pre-edit char offsets through a sorted, non-overlapping batch of edit deltas.
#[derive(Debug)]
pub struct EditMap<'a> {
    changes: &'a [EditDelta],
    deltas: Vec<isize>,
}

impl<'a> EditMap<'a> {
    pub fn new(changes: &'a [EditDelta]) -> Self {
        let mut deltas = Vec::with_capacity(changes.len() + 1);
        let mut running = 0_isize;
        for &(from, to, inserted) in changes {
            deltas.push(running);
            running += inserted as isize - (to.saturating_sub(from)) as isize;
        }
        deltas.push(running);
        Self { changes, deltas }
    }

    /// Returns `true` if any change overlapped `[start, end)` or inserted strictly inside it.
    pub fn touches(&self, start: usize, end: usize) -> bool {
        let idx = self.changes.partition_point(|c| c.1 <= start);
        self.changes.get(idx).is_some_and(|&(from, to, _)| {
            if from == to {
                from > start && from < end
            } else {
                from < end
            }
        })
    }

    /// Maps pre-edit char offset `pos` to its post-edit offset.
    pub fn map(&self, pos: usize, bias: Bias) -> usize {
        let idx = self.changes.partition_point(|c| c.1 < pos);
        let shift = |value: usize, delta: isize| (value as isize + delta).max(0) as usize;
        let Some(&(from, to, inserted)) = self.changes.get(idx) else {
            return shift(pos, self.deltas[idx]);
        };
        if from > pos {
            return shift(pos, self.deltas[idx]);
        }
        let mapped_start = shift(from, self.deltas[idx]);
        let behind = match (from == to, pos == from, pos == to) {
            (true, _, _) => bias == Bias::Right,
            (false, true, _) => false,
            (false, _, true) => true,
            _ => bias == Bias::Right,
        };
        if behind {
            mapped_start + inserted
        } else {
            mapped_start
        }
    }
}

/// Stored decoration anchored by character offsets `[start_char, end_char)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Decoration {
    pub owner: String,
    pub kind: DecorationKind,
    pub start_char: usize,
    pub end_char: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gutter: Option<String>,
    #[serde(default)]
    pub whole_line: bool,
    #[serde(default)]
    pub on_edit: DecorationOnEdit,
}

impl Decoration {
    pub fn new(
        owner: impl Into<String>,
        kind: DecorationKind,
        start_char: usize,
        end_char: usize,
    ) -> Self {
        let (a, b) = if start_char <= end_char {
            (start_char, end_char)
        } else {
            (end_char, start_char)
        };
        Self {
            owner: owner.into(),
            kind,
            start_char: a,
            end_char: b,
            message: None,
            gutter: None,
            whole_line: false,
            on_edit: DecorationOnEdit::Track,
        }
    }

    pub fn with_message(mut self, message: impl Into<String>) -> Self {
        self.message = Some(message.into());
        self
    }

    pub fn with_gutter(mut self, gutter: impl Into<String>) -> Self {
        self.gutter = Some(gutter.into());
        self
    }

    pub fn with_whole_line(mut self, whole_line: bool) -> Self {
        self.whole_line = whole_line;
        self
    }

    pub fn with_on_edit(mut self, on_edit: DecorationOnEdit) -> Self {
        self.on_edit = on_edit;
        self
    }
}

/// Line-clipped decoration projected into a `ViewportFrame`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct FrameDecoration {
    /// 1-based line number.
    pub line_number: usize,
    /// 0-based start column relative to the clipped viewport slice.
    pub start_col: usize,
    /// 0-based exclusive end column relative to the clipped viewport slice.
    pub end_col: usize,
    pub kind: DecorationKind,
    pub owner: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gutter: Option<String>,
    pub whole_line: bool,
}

/// Sorted store of decorations that tracks document edits automatically.
#[derive(Debug, Clone, Default)]
pub struct DecorationStore {
    items: Vec<Decoration>,
    max_len: usize,
    generation: u64,
}

impl DecorationStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn all(&self) -> &[Decoration] {
        &self.items
    }

    /// Replaces all decorations belonging to `owner`.
    pub fn set_owner(&mut self, owner: &str, mut decorations: Vec<Decoration>) {
        self.items.retain(|item| item.owner != owner);
        for item in &mut decorations {
            item.owner = owner.to_owned();
            if item.start_char > item.end_char {
                std::mem::swap(&mut item.start_char, &mut item.end_char);
            }
        }
        self.items.extend(decorations);
        self.sort_and_reindex();
    }

    /// Appends a single decoration.
    pub fn add(&mut self, mut decoration: Decoration) {
        if decoration.start_char > decoration.end_char {
            std::mem::swap(&mut decoration.start_char, &mut decoration.end_char);
        }
        self.items.push(decoration);
        self.sort_and_reindex();
    }

    /// Clears all decorations belonging to `owner`.
    pub fn clear_owner(&mut self, owner: &str) {
        let before = self.items.len();
        self.items.retain(|item| item.owner != owner);
        if self.items.len() != before {
            self.sort_and_reindex();
        }
    }

    /// Clears every decoration in the store.
    pub fn clear_all(&mut self) {
        if !self.items.is_empty() {
            self.items.clear();
            self.max_len = 0;
            self.generation = self.generation.saturating_add(1);
        }
    }

    /// Shifts and filters all stored decorations across a sorted batch of edit deltas.
    pub fn track_edit(&mut self, changes: &[EditDelta]) {
        if changes.is_empty() || self.items.is_empty() {
            return;
        }
        let map = EditMap::new(changes);
        let mut updated = Vec::with_capacity(self.items.len());
        let mut max_len = 0_usize;

        for mut item in self.items.drain(..) {
            if item.on_edit == DecorationOnEdit::Remove
                && map.touches(item.start_char, item.end_char)
            {
                continue;
            }
            let was_non_empty = item.end_char > item.start_char;
            let new_start = map.map(item.start_char, Bias::Right);
            let new_end = map.map(item.end_char, Bias::Left);
            if was_non_empty && new_end <= new_start && !item.whole_line {
                continue;
            }
            item.start_char = new_start;
            item.end_char = new_end.max(new_start);
            max_len = max_len.max(item.end_char.saturating_sub(item.start_char));
            updated.push(item);
        }

        updated.sort_by_key(|item| (item.start_char, item.end_char));
        self.items = updated;
        self.max_len = max_len;
        self.generation = self.generation.saturating_add(1);
    }

    /// Returns decorations intersecting `[window_start, window_end)`.
    pub fn in_char_range(&self, window_start: usize, window_end: usize) -> Vec<&Decoration> {
        if self.items.is_empty() {
            return Vec::new();
        }
        let scan_from = window_start.saturating_sub(self.max_len);
        let first_idx = self
            .items
            .partition_point(|item| item.start_char < scan_from);

        let mut out = Vec::new();
        for item in &self.items[first_idx..] {
            if item.start_char > window_end {
                break;
            }
            let intersects = if item.start_char == item.end_char {
                item.start_char >= window_start && item.start_char <= window_end
            } else {
                item.end_char > window_start && item.start_char < window_end
            };
            if intersects {
                out.push(item);
            }
        }
        out
    }

    /// Projects decorations intersecting visible lines `[first_line_idx..end_line_idx)` and
    /// horizontal columns `[first_col..first_col + visible_cols)` into `FrameDecoration`s.
    pub fn project_viewport(
        &self,
        doc: &Document,
        first_line_idx: usize,
        end_line_idx: usize,
        first_col: usize,
        visible_cols: usize,
    ) -> Vec<FrameDecoration> {
        if self.items.is_empty() || first_line_idx >= end_line_idx {
            return Vec::new();
        }

        let (win_start, _) = doc.line_char_range(first_line_idx);
        let (_, win_end) = doc.line_full_char_range(end_line_idx.saturating_sub(1));
        let visible = self.in_char_range(win_start, win_end);
        let mut projected = Vec::new();

        for deco in visible {
            let start_pos = doc.char_to_pos(deco.start_char);
            let end_pos = doc.char_to_pos(deco.end_char);
            let deco_first_line = start_pos.line.saturating_sub(1).max(first_line_idx);
            let deco_last_line = end_pos
                .line
                .saturating_sub(1)
                .min(end_line_idx.saturating_sub(1));

            for line_idx in deco_first_line..=deco_last_line {
                let line_len = doc.line_len_chars(line_idx);
                let line_start_col = if line_idx == start_pos.line.saturating_sub(1) {
                    start_pos.column.saturating_sub(1)
                } else {
                    0
                };
                let line_end_col = if deco.whole_line {
                    line_len
                } else if line_idx == end_pos.line.saturating_sub(1) {
                    end_pos.column.saturating_sub(1).min(line_len)
                } else {
                    line_len
                };

                let col_window_end = first_col.saturating_add(visible_cols);
                let clipped_start = line_start_col.max(first_col).min(col_window_end);
                let clipped_end = line_end_col.max(first_col).min(col_window_end);

                if !deco.whole_line
                    && clipped_end <= clipped_start
                    && deco.end_char > deco.start_char
                {
                    continue;
                }

                projected.push(FrameDecoration {
                    line_number: line_idx + 1,
                    start_col: clipped_start.saturating_sub(first_col),
                    end_col: clipped_end.saturating_sub(first_col),
                    kind: deco.kind,
                    owner: deco.owner.clone(),
                    message: deco.message.clone(),
                    gutter: if line_idx == start_pos.line.saturating_sub(1) {
                        deco.gutter.clone()
                    } else {
                        None
                    },
                    whole_line: deco.whole_line,
                });
            }
        }

        projected
    }

    fn sort_and_reindex(&mut self) {
        self.items
            .sort_by_key(|item| (item.start_char, item.end_char));
        self.max_len = self
            .items
            .iter()
            .map(|item| item.end_char.saturating_sub(item.start_char))
            .max()
            .unwrap_or(0);
        self.generation = self.generation.saturating_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_map_shifts_and_tracks_decorations_across_edits() {
        let mut store = DecorationStore::new();
        store.add(
            Decoration::new("lsp", DecorationKind::Error, 10, 15)
                .with_message("type mismatch")
                .with_on_edit(DecorationOnEdit::Track),
        );
        store.add(
            Decoration::new("lsp", DecorationKind::Warning, 20, 25)
                .with_on_edit(DecorationOnEdit::Remove),
        );

        // Insert 4 chars before both decorations at offset 2
        store.track_edit(&[(2, 2, 4)]);
        assert_eq!(store.len(), 2);
        assert_eq!(store.all()[0].start_char, 14);
        assert_eq!(store.all()[0].end_char, 19);
        assert_eq!(store.all()[1].start_char, 24);
        assert_eq!(store.all()[1].end_char, 29);

        // Edit inside the second decoration -> Remove policy drops it
        store.track_edit(&[(25, 27, 1)]);
        assert_eq!(store.len(), 1);
        assert_eq!(store.all()[0].kind, DecorationKind::Error);

        // Delete the entire first decoration -> dropped
        store.track_edit(&[(14, 19, 0)]);
        assert!(store.is_empty());
    }

    #[test]
    fn projects_decorations_clipped_to_viewport_window() {
        let doc = Document::from_text("const alpha = 1;\nconst beta = 2;\nconst gamma = 3;");
        let mut store = DecorationStore::new();
        // Highlight "beta" on line 2 (offset 17 + 6..17 + 10)
        let (line2_start, _) = doc.line_char_range(1);
        store.add(
            Decoration::new(
                "ts",
                DecorationKind::Warning,
                line2_start + 6,
                line2_start + 10,
            )
            .with_message("unused"),
        );

        let visible = store.project_viewport(&doc, 1, 2, 4, 20);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].line_number, 2);
        assert_eq!(visible[0].start_col, 2);
        assert_eq!(visible[0].end_col, 6);
        assert_eq!(visible[0].message.as_deref(), Some("unused"));

        // Outside viewport returns empty
        let hidden = store.project_viewport(&doc, 0, 1, 0, 40);
        assert!(hidden.is_empty());
    }
}
