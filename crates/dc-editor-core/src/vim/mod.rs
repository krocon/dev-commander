//! Full modal Vim engine embedded in `dc-editor-core`.
//!
//! Runs directly against [`EditorSession`] in Rust so multi-caret/block edits, exact insert-session
//! undo grouping (`u` / `Ctrl+r`), registers, marks, macros, Tree-sitter text objects
//! (`if`/`af`/`ic`/`ac`/`ia`/`aa`), and `.` dot-repeat are deterministic across Desktop,
//! Standalone, and unit tests.

use crate::brackets::find_matching_bracket;
use crate::deco::{Decoration, DecorationKind};
use crate::document::{CoalesceKind, EditorPosition};
use crate::search::{SearchOptions, search_document};
use crate::session::{Caret, EditorSession, IndentStyle, ViewportFrame};
use crate::treesitter::{TsTextObjectKind, ts_text_object_char_range};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

mod commands;
mod dispatch;
mod motions;
mod normal;
mod operators;
mod pending;
#[cfg(test)]
mod tests;
mod visual;

pub use dispatch::process_vim_key;

use commands::*;
use dispatch::*;
use motions::*;
use normal::*;
use operators::*;
use pending::*;
use visual::*;

const MAX_MACRO_DEPTH: usize = 16;
const MAX_MACRO_STEPS: usize = 4096;

/// Active modal state of the Vim engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum VimMode {
    #[default]
    Normal,
    Insert,
    Visual,
    VisualLine,
    VisualBlock,
    CommandLine,
    Replace,
}

impl VimMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Normal => "NORMAL",
            Self::Insert => "INSERT",
            Self::Visual => "VISUAL",
            Self::VisualLine => "V-LINE",
            Self::VisualBlock => "V-BLOCK",
            Self::CommandLine => "COMMAND",
            Self::Replace => "REPLACE",
        }
    }
}

/// Keystroke descriptor sent from the editor UI to the Rust Vim engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct VimKeyInput {
    pub key: String,
    #[serde(default)]
    pub ctrl: bool,
    #[serde(default)]
    pub alt: bool,
    #[serde(default)]
    pub shift: bool,
    #[serde(default)]
    pub meta: bool,
    /// Optional OS clipboard text supplied when pasting from `+`/`*` register.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub clipboard_text: Option<String>,
}

impl VimKeyInput {
    pub fn plain(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            ctrl: false,
            alt: false,
            shift: false,
            meta: false,
            clipboard_text: None,
        }
    }

    pub fn ctrl(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            ctrl: true,
            alt: false,
            shift: false,
            meta: false,
            clipboard_text: None,
        }
    }
}

/// Host-level action requested by an Ex command (e.g. `:w`, `:q`, `:set wrap`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum VimHostAction {
    Save,
    Close,
    SaveAndClose,
    ForceClose,
    SetLineNumbers { enabled: bool, relative: bool },
    SetWordWrap { enabled: bool },
    SetTabSize { tab_size: u8 },
}

/// Lightweight Vim status snapshot included in [`ViewportFrame`] and [`VimKeyResponse`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct VimStatusDto {
    pub enabled: bool,
    pub mode: VimMode,
    pub pending_keys: String,
    pub command_prefix: String,
    pub command_line: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub recording_register: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub active_register: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub search_pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub status_message: Option<String>,
}

/// Result of processing one keystroke through the Vim engine (1 IPC roundtrip per key!).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct VimKeyResponse {
    pub frame: ViewportFrame,
    pub handled: bool,
    pub status: VimStatusDto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub host_action: Option<VimHostAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub clipboard_write: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub status_message: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VimOperator {
    Delete,
    Change,
    Yank,
    Indent,
    Outdent,
    AutoIndent,
    Lowercase,
    Uppercase,
    ToggleCase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RegisterKind {
    Charwise,
    Linewise,
    Blockwise,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RegisterEntry {
    text: String,
    kind: RegisterKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingCharTarget {
    FindForward,
    FindBackward,
    TillForward,
    TillBackward,
    ReplaceChar,
    SetMark,
    JumpMarkExact,
    JumpMarkLine,
    SelectRegister,
    StartMacro,
    PlayMacro,
    TextObjectInner,
    TextObjectAround,
    PrefixG,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FindCharKind {
    FindForward,
    FindBackward,
    TillForward,
    TillBackward,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CommandPrefix {
    Ex,
    SearchForward,
    SearchBackward,
}

impl CommandPrefix {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Ex => ":",
            Self::SearchForward => "/",
            Self::SearchBackward => "?",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct BlockInsertPending {
    start_line: usize,
    end_line: usize,
    insert_col: usize,
    after: bool,
}

/// Complete per-session Vim modal state.
#[derive(Debug, Clone)]
pub struct VimState {
    pub enabled: bool,
    pub mode: VimMode,
    count_prefix: Option<usize>,
    operator_count: Option<usize>,
    pending_operator: Option<VimOperator>,
    pending_target: Option<PendingCharTarget>,
    selected_register: Option<char>,
    registers: HashMap<char, RegisterEntry>,
    marks: HashMap<char, EditorPosition>,
    macros: HashMap<char, Vec<VimKeyInput>>,
    recording_macro: Option<(char, bool)>,
    recording_buffer: Vec<VimKeyInput>,
    last_macro: Option<char>,
    macro_depth: usize,
    last_find: Option<(FindCharKind, char)>,
    last_search: Option<(String, bool)>,
    command_prefix: Option<CommandPrefix>,
    command_line: String,
    visual_anchor: Option<EditorPosition>,
    last_visual_range: Option<(EditorPosition, EditorPosition)>,
    block_insert: Option<BlockInsertPending>,
    block_insert_text: String,
    // Dot-repeat recording
    recording_change: bool,
    current_change_keys: Vec<VimKeyInput>,
    last_change_keys: Vec<VimKeyInput>,
    replaying_dot: bool,
    status_message: Option<String>,
    pending_keys_display: String,
    /// Viewport hint (first visible line & rows) for `H`/`M`/`L` motions.
    viewport_first_line: usize,
    viewport_rows: usize,
}

impl Default for VimState {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: VimMode::Normal,
            count_prefix: None,
            operator_count: None,
            pending_operator: None,
            pending_target: None,
            selected_register: None,
            registers: HashMap::new(),
            marks: HashMap::new(),
            macros: HashMap::new(),
            recording_macro: None,
            recording_buffer: Vec::new(),
            last_macro: None,
            macro_depth: 0,
            last_find: None,
            last_search: None,
            command_prefix: None,
            command_line: String::new(),
            visual_anchor: None,
            last_visual_range: None,
            block_insert: None,
            block_insert_text: String::new(),
            recording_change: false,
            current_change_keys: Vec::new(),
            last_change_keys: Vec::new(),
            replaying_dot: false,
            status_message: None,
            pending_keys_display: String::new(),
            viewport_first_line: 1,
            viewport_rows: 40,
        }
    }
}

impl VimState {
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        self.mode = VimMode::Normal;
        self.clear_pending();
        self.command_prefix = None;
        self.command_line.clear();
        self.visual_anchor = None;
        self.block_insert = None;
        self.status_message = None;
    }

    pub fn update_viewport_hint(&mut self, first_line: usize, visible_rows: usize) {
        self.viewport_first_line = first_line.max(1);
        self.viewport_rows = visible_rows.max(1);
    }

    pub fn status_dto(&self) -> VimStatusDto {
        VimStatusDto {
            enabled: self.enabled,
            mode: self.mode,
            pending_keys: self.pending_keys_display.clone(),
            command_prefix: self
                .command_prefix
                .map(|p| p.as_str().to_owned())
                .unwrap_or_default(),
            command_line: self.command_line.clone(),
            recording_register: self.recording_macro.map(|(ch, _)| ch.to_string()),
            active_register: self.selected_register.map(|ch| ch.to_string()),
            search_pattern: self.last_search.as_ref().map(|(pat, _)| pat.clone()),
            status_message: self.status_message.clone(),
        }
    }

    fn clear_pending(&mut self) {
        self.count_prefix = None;
        self.operator_count = None;
        self.pending_operator = None;
        self.pending_target = None;
        self.selected_register = None;
        self.pending_keys_display.clear();
    }

    fn effective_count(&self) -> usize {
        match (self.count_prefix, self.operator_count) {
            (Some(a), Some(b)) => a.saturating_mul(b).max(1),
            (Some(a), None) => a.max(1),
            (None, Some(b)) => b.max(1),
            (None, None) => 1,
        }
    }

    fn write_register(
        &mut self,
        reg: Option<char>,
        text: String,
        kind: RegisterKind,
        is_yank: bool,
    ) -> Option<String> {
        let target = reg.unwrap_or('"');
        if target == '_' {
            return None;
        }
        let mut clipboard_out = None;
        let entry = RegisterEntry {
            text: text.clone(),
            kind,
        };
        if target == '+' || target == '*' {
            clipboard_out = Some(text.clone());
            self.registers.insert(target, entry.clone());
            self.registers.insert('"', entry.clone());
        } else if target.is_ascii_uppercase() {
            let lower = target.to_ascii_lowercase();
            let updated = if let Some(existing) = self.registers.get_mut(&lower) {
                existing.text.push_str(&text);
                if kind == RegisterKind::Linewise {
                    existing.kind = RegisterKind::Linewise;
                }
                existing.clone()
            } else {
                self.registers.insert(lower, entry.clone());
                entry.clone()
            };
            self.registers.insert('"', updated);
        } else {
            self.registers.insert(target, entry.clone());
            if target != '"' {
                self.registers.insert('"', entry.clone());
            }
        }
        if is_yank {
            self.registers.insert('0', entry);
        }
        clipboard_out
    }

    fn read_register(
        &self,
        reg: Option<char>,
        clipboard_text: Option<&str>,
    ) -> Option<RegisterEntry> {
        let target = reg.unwrap_or('"');
        if target == '_' {
            return None;
        }
        if (target == '+' || target == '*')
            && let Some(clip) = clipboard_text
        {
            let kind = if clip.ends_with('\n') {
                RegisterKind::Linewise
            } else {
                RegisterKind::Charwise
            };
            return Some(RegisterEntry {
                text: clip.to_owned(),
                kind,
            });
        }
        let key = if target.is_ascii_uppercase() {
            target.to_ascii_lowercase()
        } else {
            target
        };
        self.registers.get(&key).cloned()
    }
}

/// Internal step result returned by Vim execution helpers.
#[derive(Debug, Default)]
struct VimStepOutcome {
    handled: bool,
    host_action: Option<VimHostAction>,
    clipboard_write: Option<String>,
}
