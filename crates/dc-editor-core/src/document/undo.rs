use super::*;

/// A single char-range replacement inside an atomic edit transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditChange {
    pub start_char: usize,
    pub end_char: usize,
    pub old_text: String,
    pub new_text: String,
}

/// Coalescing category for adjacent single-step typing edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoalesceKind {
    None,
    Insert,
    DeleteBackward,
    DeleteForward,
}

/// Pre- and post-edit caret ranges `(anchor, head)` optionally attached to an undo step.
pub type UndoCaretPair = (
    Vec<(EditorPosition, EditorPosition)>,
    Vec<(EditorPosition, EditorPosition)>,
);

/// Atomic group of changes undone or redone together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditTransaction {
    pub changes: Vec<EditChange>,
    /// Optional sequential sub-transactions grouped into a single atomic undo/redo step
    /// (used for Vim insert sessions and compound operator actions).
    pub compound_steps: Vec<EditTransaction>,
    pub coalesce: CoalesceKind,
    pub before_state_id: u64,
    pub after_state_id: u64,
    pub selection_snapshot: Option<UndoCaretPair>,
}

/// `(from_char, to_char, inserted_char_len)` edit delta used for range tracking.
pub type EditDelta = (usize, usize, usize);

/// A single sequential replacement applied to a [`Document`] Rope, capturing exact
/// pre-edit 0-based coordinates in Unicode scalar, UTF-8 byte, and UTF-16 code-unit columns.
///
/// Emitted in exact execution order so an LSP client can forward incremental
/// `textDocument/didChange` events directly from Rust without ever copying full text over IPC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentChangeRecord {
    #[serde(default)]
    pub start_char: usize,
    #[serde(default)]
    pub end_char: usize,
    pub start_line: usize,
    pub start_col: usize,
    pub end_line: usize,
    pub end_col: usize,
    pub start_utf8_col: usize,
    pub end_utf8_col: usize,
    pub start_utf16_col: usize,
    pub end_utf16_col: usize,
    pub new_text: String,
}

/// Recorded mutation batch drained by the Rust LSP sync bridge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DocumentMutationEvent {
    Incremental { changes: Vec<DocumentChangeRecord> },
    FullReset,
}

/// Bounded undo/redo stack with word-boundary and time-window typing coalescing,
/// plus explicit compound undo grouping (`begin_group` / `end_group`) for Vim sessions.
#[derive(Debug, Clone, Default)]
pub struct UndoStack {
    pub(crate) undo: Vec<EditTransaction>,
    pub(crate) redo: Vec<EditTransaction>,
    group_broken: bool,
    last_edit_ms: u64,
    group_depth: usize,
    pending_group: Vec<EditTransaction>,
}

pub(super) fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub(super) fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '$'
}

pub(super) fn char_class(ch: char) -> u8 {
    if ch.is_whitespace() {
        0
    } else if is_word_char(ch) {
        1
    } else {
        2
    }
}

impl UndoStack {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn break_group(&mut self) {
        self.group_broken = true;
    }

    /// Starts an explicit compound undo group. All edits until the matching [`Self::end_group`]
    /// are committed as one atomic undo/redo step.
    pub fn begin_group(&mut self) {
        self.group_depth = self.group_depth.saturating_add(1);
        self.group_broken = true;
    }

    /// Ends the current explicit compound undo group and commits buffered steps atomically.
    pub fn end_group(&mut self) {
        if self.group_depth == 0 {
            return;
        }
        self.group_depth -= 1;
        if self.group_depth > 0 {
            return;
        }
        let steps = std::mem::take(&mut self.pending_group);
        if steps.is_empty() {
            return;
        }
        self.redo.clear();
        let tx = if steps.len() == 1 {
            let Some(mut single) = steps.into_iter().next() else {
                return;
            };
            single.coalesce = CoalesceKind::None;
            single
        } else {
            let before_state_id = steps.first().map(|s| s.before_state_id).unwrap_or(0);
            let after_state_id = steps.last().map(|s| s.after_state_id).unwrap_or(0);
            EditTransaction {
                changes: Vec::new(),
                compound_steps: steps,
                coalesce: CoalesceKind::None,
                before_state_id,
                after_state_id,
                selection_snapshot: None,
            }
        };
        self.group_broken = true;
        self.last_edit_ms = now_millis();
        self.undo.push(tx);
        if self.undo.len() > MAX_UNDO_ENTRIES {
            let overflow = self.undo.len() - MAX_UNDO_ENTRIES;
            self.undo.drain(0..overflow);
        }
    }

    pub fn in_group(&self) -> bool {
        self.group_depth > 0
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty() || !self.pending_group.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo_len(&self) -> usize {
        self.undo.len() + usize::from(!self.pending_group.is_empty())
    }

    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.pending_group.clear();
        self.group_depth = 0;
        self.group_broken = false;
        self.last_edit_ms = 0;
    }

    pub fn push(&mut self, tx: EditTransaction) {
        if tx.changes.is_empty() && tx.compound_steps.is_empty() {
            return;
        }
        self.redo.clear();
        if self.group_depth > 0 {
            self.pending_group.push(tx);
            return;
        }
        let now = now_millis();
        let within_window = self.last_edit_ms == 0
            || now.saturating_sub(self.last_edit_ms) <= UNDO_COALESCE_WINDOW_MS;

        if !self.group_broken
            && within_window
            && tx.coalesce != CoalesceKind::None
            && tx.changes.len() == 1
            && tx.compound_steps.is_empty()
            && let Some(prev) = self.undo.last_mut()
            && prev.coalesce == tx.coalesce
            && prev.changes.len() == 1
            && prev.compound_steps.is_empty()
            && let (Some(prev_change), Some(next_change)) =
                (prev.changes.first_mut(), tx.changes.first())
            && Self::try_coalesce(prev_change, next_change, tx.coalesce)
        {
            prev.after_state_id = tx.after_state_id;
            self.last_edit_ms = now;
            return;
        }

        self.group_broken = false;
        self.last_edit_ms = now;
        self.undo.push(tx);
        if self.undo.len() > MAX_UNDO_ENTRIES {
            let overflow = self.undo.len() - MAX_UNDO_ENTRIES;
            self.undo.drain(0..overflow);
        }
    }

    fn try_coalesce(prev: &mut EditChange, next: &EditChange, kind: CoalesceKind) -> bool {
        match kind {
            CoalesceKind::Insert => {
                if prev.old_text.is_empty()
                    && next.old_text.is_empty()
                    && !next.new_text.contains('\n')
                    && prev.start_char + prev.new_text.chars().count() == next.start_char
                {
                    // Start a new undo group on word/whitespace/punctuation boundary transitions
                    // (e.g. typing "hello world" yields 2 crisp undo steps instead of 11 chars).
                    if let (Some(prev_last), Some(next_first)) =
                        (prev.new_text.chars().last(), next.new_text.chars().next())
                        && char_class(prev_last) != char_class(next_first)
                    {
                        return false;
                    }
                    prev.new_text.push_str(&next.new_text);
                    return true;
                }
                false
            }
            CoalesceKind::DeleteBackward => {
                if prev.new_text.is_empty()
                    && next.new_text.is_empty()
                    && !next.old_text.contains('\n')
                    && next.end_char == prev.start_char
                {
                    if let (Some(prev_first), Some(next_last)) =
                        (prev.old_text.chars().next(), next.old_text.chars().last())
                        && char_class(prev_first) != char_class(next_last)
                    {
                        return false;
                    }
                    let mut combined = next.old_text.clone();
                    combined.push_str(&prev.old_text);
                    prev.start_char = next.start_char;
                    prev.old_text = combined;
                    return true;
                }
                false
            }
            CoalesceKind::DeleteForward => {
                if prev.new_text.is_empty()
                    && next.new_text.is_empty()
                    && !next.old_text.contains('\n')
                    && next.start_char == prev.start_char
                {
                    if let (Some(prev_last), Some(next_first)) =
                        (prev.old_text.chars().last(), next.old_text.chars().next())
                        && char_class(prev_last) != char_class(next_first)
                    {
                        return false;
                    }
                    prev.end_char += next.old_text.chars().count();
                    prev.old_text.push_str(&next.old_text);
                    return true;
                }
                false
            }
            CoalesceKind::None => false,
        }
    }

    pub fn pop_undo(&mut self) -> Option<EditTransaction> {
        if self.group_depth > 0 && !self.pending_group.is_empty() {
            self.group_depth = 1;
            self.end_group();
        }
        self.group_broken = true;
        let tx = self.undo.pop()?;
        self.redo.push(tx.clone());
        Some(tx)
    }

    pub fn pop_redo(&mut self) -> Option<EditTransaction> {
        self.group_broken = true;
        let tx = self.redo.pop()?;
        self.undo.push(tx.clone());
        Some(tx)
    }
}
