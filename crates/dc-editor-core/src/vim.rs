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

/// Executes a single keystroke against `session` using `session.vim`.
pub fn process_vim_key(
    session: &mut EditorSession,
    input: &VimKeyInput,
    first_line: usize,
    visible_rows: usize,
    first_col: usize,
    visible_cols: usize,
) -> VimKeyResponse {
    session.vim.update_viewport_hint(first_line, visible_rows);
    let outcome = execute_vim_key_inner(session, input, true);
    let status = session.vim.status_dto();
    let status_message = status.status_message.clone();
    let frame = session.viewport_frame(first_line, visible_rows, first_col, visible_cols);
    VimKeyResponse {
        frame,
        handled: outcome.handled,
        status,
        host_action: outcome.host_action,
        clipboard_write: outcome.clipboard_write,
        status_message,
    }
}

fn execute_vim_key_inner(
    session: &mut EditorSession,
    input: &VimKeyInput,
    allow_macro_record: bool,
) -> VimStepOutcome {
    if !session.vim.enabled {
        return VimStepOutcome::default();
    }

    // Record macro keys before execution unless this key terminates recording (`q` in Normal).
    let is_stop_macro_key = allow_macro_record
        && session.vim.recording_macro.is_some()
        && session.vim.mode == VimMode::Normal
        && session.vim.pending_target.is_none()
        && session.vim.pending_operator.is_none()
        && !input.ctrl
        && !input.alt
        && !input.meta
        && input.key == "q";

    if allow_macro_record && session.vim.recording_macro.is_some() && !is_stop_macro_key {
        session.vim.recording_buffer.push(input.clone());
    }

    // Clear stale transient status messages at start of new Normal command.
    if session.vim.mode == VimMode::Normal
        && session.vim.pending_target.is_none()
        && session.vim.pending_operator.is_none()
        && session.vim.count_prefix.is_none()
    {
        session.vim.status_message = None;
    }

    // If dot-repeat recording is active (e.g. during Insert/Change/Replace), capture keys.
    let was_recording_change = session.vim.recording_change && !session.vim.replaying_dot;
    if was_recording_change {
        session.vim.current_change_keys.push(input.clone());
    }

    let mode = session.vim.mode;
    let outcome = match mode {
        VimMode::Insert => handle_insert_key(session, input),
        VimMode::Replace => handle_replace_key(session, input),
        VimMode::CommandLine => handle_command_line_key(session, input),
        VimMode::Visual | VimMode::VisualLine | VimMode::VisualBlock => {
            handle_visual_key(session, input)
        }
        VimMode::Normal => handle_normal_key(session, input),
    };

    // Finalize dot-repeat recording when returning to Normal mode.
    if session.vim.recording_change
        && !session.vim.replaying_dot
        && session.vim.mode == VimMode::Normal
        && session.vim.pending_operator.is_none()
        && session.vim.pending_target.is_none()
    {
        session.vim.recording_change = false;
        let captured = std::mem::take(&mut session.vim.current_change_keys);
        if !captured.is_empty() {
            session.vim.last_change_keys = captured;
        }
    }

    outcome
}

fn begin_change_recording(session: &mut EditorSession, seed_keys: Vec<VimKeyInput>) {
    if !session.vim.replaying_dot {
        session.vim.recording_change = true;
        session.vim.current_change_keys = seed_keys;
    }
}

fn enter_insert_mode(session: &mut EditorSession) {
    session.document_mut().begin_undo_group();
    session.vim.mode = VimMode::Insert;
    session.vim.clear_pending();
    session.vim.visual_anchor = None;
}

fn exit_insert_mode(session: &mut EditorSession) {
    // Apply Visual-Block multi-line insert across remaining lines in the block.
    let was_block_insert = if let Some(bi) = session.vim.block_insert.take() {
        let inserted = std::mem::take(&mut session.vim.block_insert_text);
        if !inserted.is_empty() && bi.end_line > bi.start_line {
            for line_num in (bi.start_line + 1)..=bi.end_line {
                let line_len = session
                    .document()
                    .line_len_chars(line_num.saturating_sub(1));
                let col = if bi.after {
                    (bi.insert_col + 1).min(line_len + 1)
                } else {
                    bi.insert_col.min(line_len + 1)
                };
                session.set_caret(EditorPosition::new(line_num, col));
                session.insert_text(&inserted);
            }
            session.set_caret(EditorPosition::new(bi.start_line, bi.insert_col.max(1)));
        }
        true
    } else {
        false
    };
    session.document_mut().end_undo_group();
    session.vim.mode = VimMode::Normal;
    session.vim.clear_pending();
    // Standard Vim: step caret left by 1 when leaving normal Insert mode if column > 1.
    if !was_block_insert {
        let pos = session.primary_caret().head;
        if pos.column > 1 {
            session.set_caret(EditorPosition::new(pos.line, pos.column - 1));
        }
    }
    clamp_normal_caret(session);
}

fn clamp_normal_caret(session: &mut EditorSession) {
    let pos = session.primary_caret().head;
    let line = pos.line.clamp(1, session.line_count().max(1));
    let len = session.document().line_len_chars(line - 1);
    let col = if len == 0 {
        1
    } else {
        pos.column.clamp(1, len)
    };
    session.set_caret(EditorPosition::new(line, col));
}

fn handle_insert_key(session: &mut EditorSession, input: &VimKeyInput) -> VimStepOutcome {
    if input.key == "Escape" || (input.ctrl && (input.key == "[" || input.key == "c")) {
        exit_insert_mode(session);
        return VimStepOutcome {
            handled: true,
            ..Default::default()
        };
    }
    if input.meta || input.alt {
        return VimStepOutcome::default();
    }
    if input.ctrl {
        match input.key.as_str() {
            "h" | "H" => {
                session.backspace();
                if session.vim.block_insert.is_some() {
                    session.vim.block_insert_text.pop();
                }
                return VimStepOutcome {
                    handled: true,
                    ..Default::default()
                };
            }
            "w" | "W" => {
                crate::vscode_ops::delete_word_left(session);
                return VimStepOutcome {
                    handled: true,
                    ..Default::default()
                };
            }
            _ => return VimStepOutcome::default(),
        }
    }

    match input.key.as_str() {
        "Backspace" => {
            session.backspace();
            if session.vim.block_insert.is_some() {
                session.vim.block_insert_text.pop();
            }
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "Delete" => {
            session.delete_forward();
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "Enter" => {
            session.insert_newline();
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "Tab" => {
            let unit = session.indent_style().unit_str();
            session.insert_text(&unit);
            if session.vim.block_insert.is_some() {
                session.vim.block_insert_text.push_str(&unit);
            }
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "ArrowLeft" => {
            let pos = session.primary_caret().head;
            if pos.column > 1 {
                session.set_caret(EditorPosition::new(pos.line, pos.column - 1));
            }
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "ArrowRight" => {
            let pos = session.primary_caret().head;
            let len = session.document().line_len_chars(pos.line - 1);
            if pos.column <= len {
                session.set_caret(EditorPosition::new(pos.line, pos.column + 1));
            }
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "ArrowUp" => {
            let pos = session.primary_caret().head;
            if pos.line > 1 {
                let target_line = pos.line - 1;
                let max_col = session.document().line_len_chars(target_line - 1) + 1;
                session.set_caret(EditorPosition::new(target_line, pos.column.min(max_col)));
            }
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "ArrowDown" => {
            let pos = session.primary_caret().head;
            if pos.line < session.line_count() {
                let target_line = pos.line + 1;
                let max_col = session.document().line_len_chars(target_line - 1) + 1;
                session.set_caret(EditorPosition::new(target_line, pos.column.min(max_col)));
            }
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        key if key.chars().count() == 1 => {
            session.insert_text(key);
            if session.vim.block_insert.is_some() {
                session.vim.block_insert_text.push_str(key);
            }
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        _ => VimStepOutcome::default(),
    }
}

fn handle_replace_key(session: &mut EditorSession, input: &VimKeyInput) -> VimStepOutcome {
    if input.key == "Escape" || (input.ctrl && (input.key == "[" || input.key == "c")) {
        exit_insert_mode(session);
        return VimStepOutcome {
            handled: true,
            ..Default::default()
        };
    }
    if input.ctrl || input.alt || input.meta {
        return VimStepOutcome::default();
    }
    if input.key == "Backspace" {
        let pos = session.primary_caret().head;
        if pos.column > 1 {
            session.set_caret(EditorPosition::new(pos.line, pos.column - 1));
        }
        return VimStepOutcome {
            handled: true,
            ..Default::default()
        };
    }
    if input.key.chars().count() == 1 {
        let pos = session.primary_caret().head;
        let line_len = session.document().line_len_chars(pos.line - 1);
        let char_idx = session.document().pos_to_char(pos);
        if pos.column <= line_len {
            session.replace_char_range(char_idx, char_idx + 1, &input.key, CoalesceKind::None);
        } else {
            session.replace_char_range(char_idx, char_idx, &input.key, CoalesceKind::None);
        }
        session.set_caret(EditorPosition::new(pos.line, pos.column + 1));
        return VimStepOutcome {
            handled: true,
            ..Default::default()
        };
    }
    VimStepOutcome::default()
}

fn handle_command_line_key(session: &mut EditorSession, input: &VimKeyInput) -> VimStepOutcome {
    if input.key == "Escape" || (input.ctrl && (input.key == "[" || input.key == "c")) {
        session.vim.mode = VimMode::Normal;
        session.vim.command_prefix = None;
        session.vim.command_line.clear();
        session.vim.clear_pending();
        return VimStepOutcome {
            handled: true,
            ..Default::default()
        };
    }
    if input.key == "Backspace" {
        if session.vim.command_line.pop().is_none() {
            session.vim.mode = VimMode::Normal;
            session.vim.command_prefix = None;
        }
        return VimStepOutcome {
            handled: true,
            ..Default::default()
        };
    }
    if input.key == "Enter" {
        let prefix = session
            .vim
            .command_prefix
            .take()
            .unwrap_or(CommandPrefix::Ex);
        let cmd = std::mem::take(&mut session.vim.command_line);
        session.vim.mode = VimMode::Normal;
        session.vim.clear_pending();
        return match prefix {
            CommandPrefix::Ex => execute_ex_command(session, &cmd),
            CommandPrefix::SearchForward => execute_search(session, &cmd, true),
            CommandPrefix::SearchBackward => execute_search(session, &cmd, false),
        };
    }
    if !input.ctrl && !input.alt && !input.meta && input.key.chars().count() == 1 {
        session.vim.command_line.push_str(&input.key);
        return VimStepOutcome {
            handled: true,
            ..Default::default()
        };
    }
    VimStepOutcome {
        handled: true,
        ..Default::default()
    }
}

fn handle_normal_key(session: &mut EditorSession, input: &VimKeyInput) -> VimStepOutcome {
    if input.meta || input.alt {
        return VimStepOutcome::default();
    }

    if input.key == "Escape" || (input.ctrl && input.key == "[") {
        session.vim.clear_pending();
        clamp_normal_caret(session);
        return VimStepOutcome {
            handled: true,
            ..Default::default()
        };
    }

    // Handle pending single-char target (`f`, `F`, `t`, `T`, `r`, `m`, `'`, `` ` ``, `"`, `q`, `@`, `i`/`a` textobj, `g`).
    if let Some(target) = session.vim.pending_target.take() {
        return handle_pending_target(session, target, input);
    }

    // Ctrl combinations in Normal mode.
    if input.ctrl {
        return handle_normal_ctrl_key(session, input);
    }

    // Count prefix digits (`1`-`9`, or `0` when a count is already started).
    if input.key.len() == 1 {
        let ch = input.key.chars().next().unwrap_or('\0');
        let in_count = if session.vim.pending_operator.is_some() {
            session.vim.operator_count.is_some()
        } else {
            session.vim.count_prefix.is_some()
        };
        if ch.is_ascii_digit() && (ch != '0' || in_count) {
            let digit = (ch as u8 - b'0') as usize;
            if session.vim.pending_operator.is_some() {
                let next = session
                    .vim
                    .operator_count
                    .unwrap_or(0)
                    .saturating_mul(10)
                    .saturating_add(digit)
                    .min(100_000);
                session.vim.operator_count = Some(next);
            } else {
                let next = session
                    .vim
                    .count_prefix
                    .unwrap_or(0)
                    .saturating_mul(10)
                    .saturating_add(digit)
                    .min(100_000);
                session.vim.count_prefix = Some(next);
            }
            session.vim.pending_keys_display.push(ch);
            return VimStepOutcome {
                handled: true,
                ..Default::default()
            };
        }
    }

    // If an operator is pending, handle doubled-line operator, text-object introducers, or motions!
    if let Some(op) = session.vim.pending_operator {
        return handle_operator_pending_key(session, op, input);
    }

    let count = session.vim.effective_count();
    let reg = session.vim.selected_register;

    match input.key.as_str() {
        // Register prefix
        "\"" => {
            session.vim.pending_target = Some(PendingCharTarget::SelectRegister);
            session.vim.pending_keys_display.push('"');
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        // Prefix `g`
        "g" => {
            session.vim.pending_target = Some(PendingCharTarget::PrefixG);
            session.vim.pending_keys_display.push('g');
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        // Marks & Macros
        "m" => {
            session.vim.pending_target = Some(PendingCharTarget::SetMark);
            session.vim.pending_keys_display.push('m');
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "`" => {
            session.vim.pending_target = Some(PendingCharTarget::JumpMarkExact);
            session.vim.pending_keys_display.push('`');
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "'" => {
            session.vim.pending_target = Some(PendingCharTarget::JumpMarkLine);
            session.vim.pending_keys_display.push('\'');
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "q" => {
            if let Some((rec_reg, append)) = session.vim.recording_macro.take() {
                let recorded = std::mem::take(&mut session.vim.recording_buffer);
                if append {
                    session
                        .vim
                        .macros
                        .entry(rec_reg)
                        .or_default()
                        .extend(recorded);
                } else {
                    session.vim.macros.insert(rec_reg, recorded);
                }
                session.vim.status_message = Some(format!("Recorded macro @{rec_reg}"));
                session.vim.clear_pending();
            } else {
                session.vim.pending_target = Some(PendingCharTarget::StartMacro);
                session.vim.pending_keys_display.push('q');
            }
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "@" => {
            session.vim.pending_target = Some(PendingCharTarget::PlayMacro);
            session.vim.pending_keys_display.push('@');
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        // Operators
        "d" => start_operator(session, VimOperator::Delete, "d"),
        "c" => start_operator(session, VimOperator::Change, "c"),
        "y" => start_operator(session, VimOperator::Yank, "y"),
        ">" => start_operator(session, VimOperator::Indent, ">"),
        "<" => start_operator(session, VimOperator::Outdent, "<"),
        "=" => start_operator(session, VimOperator::AutoIndent, "="),

        // Find/Till in line
        "f" => {
            session.vim.pending_target = Some(PendingCharTarget::FindForward);
            session.vim.pending_keys_display.push('f');
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "F" => {
            session.vim.pending_target = Some(PendingCharTarget::FindBackward);
            session.vim.pending_keys_display.push('F');
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "t" => {
            session.vim.pending_target = Some(PendingCharTarget::TillForward);
            session.vim.pending_keys_display.push('t');
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "T" => {
            session.vim.pending_target = Some(PendingCharTarget::TillBackward);
            session.vim.pending_keys_display.push('T');
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        ";" => {
            if let Some((kind, ch)) = session.vim.last_find {
                apply_find_motion(session, kind, ch, count, None);
            }
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "," => {
            if let Some((kind, ch)) = session.vim.last_find {
                let rev = match kind {
                    FindCharKind::FindForward => FindCharKind::FindBackward,
                    FindCharKind::FindBackward => FindCharKind::FindForward,
                    FindCharKind::TillForward => FindCharKind::TillBackward,
                    FindCharKind::TillBackward => FindCharKind::TillForward,
                };
                apply_find_motion(session, rev, ch, count, None);
            }
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }

        // Replace single char / Replace mode
        "r" => {
            session.vim.pending_target = Some(PendingCharTarget::ReplaceChar);
            session.vim.pending_keys_display.push('r');
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "R" => {
            begin_change_recording(session, vec![input.clone()]);
            session.document_mut().begin_undo_group();
            session.vim.mode = VimMode::Replace;
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }

        // Insert mode entries
        "i" => {
            begin_change_recording(session, build_seed_keys(session.vim.count_prefix, "i"));
            enter_insert_mode(session);
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "I" => {
            begin_change_recording(session, vec![VimKeyInput::plain("I")]);
            let pos = session.primary_caret().head;
            let col = first_non_blank_col(session, pos.line);
            session.set_caret(EditorPosition::new(pos.line, col));
            enter_insert_mode(session);
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "a" => {
            begin_change_recording(session, vec![VimKeyInput::plain("a")]);
            let pos = session.primary_caret().head;
            let len = session.document().line_len_chars(pos.line - 1);
            let next_col = (pos.column + 1).min(len + 1);
            session.set_caret(EditorPosition::new(pos.line, next_col));
            enter_insert_mode(session);
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "A" => {
            begin_change_recording(session, vec![VimKeyInput::plain("A")]);
            let pos = session.primary_caret().head;
            let len = session.document().line_len_chars(pos.line - 1);
            session.set_caret(EditorPosition::new(pos.line, len + 1));
            enter_insert_mode(session);
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "o" => {
            begin_change_recording(session, vec![VimKeyInput::plain("o")]);
            session.document_mut().begin_undo_group();
            let pos = session.primary_caret().head;
            let len = session.document().line_len_chars(pos.line - 1);
            session.set_caret(EditorPosition::new(pos.line, len + 1));
            session.insert_newline();
            session.vim.mode = VimMode::Insert;
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "O" => {
            begin_change_recording(session, vec![VimKeyInput::plain("O")]);
            session.document_mut().begin_undo_group();
            let pos = session.primary_caret().head;
            let line_start = session.document().line_char_range(pos.line - 1).0;
            session.replace_char_range(line_start, line_start, "\n", CoalesceKind::None);
            session.set_caret(EditorPosition::new(pos.line, 1));
            session.vim.mode = VimMode::Insert;
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }

        // Single-key edit commands
        "x" => {
            record_complete_change(session, build_seed_keys(session.vim.count_prefix, "x"));
            let pos = session.primary_caret().head;
            let line_len = session.document().line_len_chars(pos.line - 1);
            let mut clip = None;
            if line_len > 0 && pos.column <= line_len {
                let start = session.document().pos_to_char(pos);
                let del_len = count.min(line_len + 1 - pos.column);
                let deleted = session.document().slice_chars(start, start + del_len);
                clip = session
                    .vim
                    .write_register(reg, deleted, RegisterKind::Charwise, false);
                session.replace_char_range(start, start + del_len, "", CoalesceKind::None);
                clamp_normal_caret(session);
            }
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                clipboard_write: clip,
                ..Default::default()
            }
        }
        "X" => {
            record_complete_change(session, build_seed_keys(session.vim.count_prefix, "X"));
            let pos = session.primary_caret().head;
            let mut clip = None;
            if pos.column > 1 {
                let end = session.document().pos_to_char(pos);
                let del_len = count.min(pos.column - 1);
                let start = end - del_len;
                let deleted = session.document().slice_chars(start, end);
                clip = session
                    .vim
                    .write_register(reg, deleted, RegisterKind::Charwise, false);
                session.replace_char_range(start, end, "", CoalesceKind::None);
                session.set_caret(EditorPosition::new(pos.line, pos.column - del_len));
                clamp_normal_caret(session);
            }
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                clipboard_write: clip,
                ..Default::default()
            }
        }
        "s" => {
            begin_change_recording(session, build_seed_keys(session.vim.count_prefix, "s"));
            session.document_mut().begin_undo_group();
            let pos = session.primary_caret().head;
            let line_len = session.document().line_len_chars(pos.line - 1);
            let mut clip = None;
            if line_len > 0 && pos.column <= line_len {
                let start = session.document().pos_to_char(pos);
                let del_len = count.min(line_len + 1 - pos.column);
                let deleted = session.document().slice_chars(start, start + del_len);
                clip = session
                    .vim
                    .write_register(reg, deleted, RegisterKind::Charwise, false);
                session.replace_char_range(start, start + del_len, "", CoalesceKind::None);
                session.set_caret(pos);
            }
            session.vim.mode = VimMode::Insert;
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                clipboard_write: clip,
                ..Default::default()
            }
        }
        "S" => {
            begin_change_recording(session, build_seed_keys(session.vim.count_prefix, "S"));
            let clip = apply_line_operator(session, VimOperator::Change, count, reg);
            VimStepOutcome {
                handled: true,
                clipboard_write: clip,
                ..Default::default()
            }
        }
        "D" => {
            record_complete_change(session, build_seed_keys(session.vim.count_prefix, "D"));
            let pos = session.primary_caret().head;
            let end_line = (pos.line + count - 1).min(session.line_count());
            let start = session.document().pos_to_char(pos);
            let end = session.document().line_char_range(end_line - 1).1;
            let mut clip = None;
            if end > start {
                let deleted = session.document().slice_chars(start, end);
                clip = session
                    .vim
                    .write_register(reg, deleted, RegisterKind::Charwise, false);
                session.replace_char_range(start, end, "", CoalesceKind::None);
                clamp_normal_caret(session);
            }
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                clipboard_write: clip,
                ..Default::default()
            }
        }
        "C" => {
            begin_change_recording(session, build_seed_keys(session.vim.count_prefix, "C"));
            session.document_mut().begin_undo_group();
            let pos = session.primary_caret().head;
            let end_line = (pos.line + count - 1).min(session.line_count());
            let start = session.document().pos_to_char(pos);
            let end = session.document().line_char_range(end_line - 1).1;
            let mut clip = None;
            if end > start {
                let deleted = session.document().slice_chars(start, end);
                clip = session
                    .vim
                    .write_register(reg, deleted, RegisterKind::Charwise, false);
                session.replace_char_range(start, end, "", CoalesceKind::None);
                session.set_caret(pos);
            }
            session.vim.mode = VimMode::Insert;
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                clipboard_write: clip,
                ..Default::default()
            }
        }
        "Y" => {
            let clip = apply_line_operator(session, VimOperator::Yank, count, reg);
            VimStepOutcome {
                handled: true,
                clipboard_write: clip,
                ..Default::default()
            }
        }
        "~" => {
            record_complete_change(session, build_seed_keys(session.vim.count_prefix, "~"));
            let pos = session.primary_caret().head;
            let line_len = session.document().line_len_chars(pos.line - 1);
            if line_len > 0 && pos.column <= line_len {
                let start = session.document().pos_to_char(pos);
                let span = count.min(line_len + 1 - pos.column);
                let orig = session.document().slice_chars(start, start + span);
                let toggled = toggle_case_str(&orig);
                session.replace_char_range(start, start + span, &toggled, CoalesceKind::None);
                let next_col = (pos.column + span).min(line_len);
                session.set_caret(EditorPosition::new(pos.line, next_col));
            }
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "J" => {
            record_complete_change(session, build_seed_keys(session.vim.count_prefix, "J"));
            let joins = count.saturating_sub(1).max(1);
            session.document_mut().begin_undo_group();
            for _ in 0..joins {
                let line = session.primary_caret().head.line;
                if line >= session.line_count() {
                    break;
                }
                let (_, line_end) = session.document().line_char_range(line - 1);
                let (_, full_end) = session.document().line_full_char_range(line - 1);
                let next_text = session.document().line_text(line);
                let leading_ws = next_text.chars().take_while(|c| c.is_whitespace()).count();
                let current_text = session.document().line_text(line - 1);
                let sep = if current_text.is_empty() || current_text.ends_with(' ') {
                    ""
                } else {
                    " "
                };
                session.replace_char_range(
                    line_end,
                    full_end + leading_ws,
                    sep,
                    CoalesceKind::None,
                );
                let join_col = current_text.chars().count() + 1;
                session.set_caret(EditorPosition::new(line, join_col.max(1)));
            }
            session.document_mut().end_undo_group();
            clamp_normal_caret(session);
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "p" | "P" => {
            let after = input.key == "p";
            record_complete_change(
                session,
                build_seed_keys(session.vim.count_prefix, if after { "p" } else { "P" }),
            );
            apply_put(session, reg, input.clipboard_text.as_deref(), count, after);
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }

        // Undo / Dot-repeat
        "u" => {
            let mut last_start: Option<usize> = None;
            for _ in 0..count {
                match session.undo_returning_start_char() {
                    Some(start) => last_start = Some(start),
                    None => break,
                }
            }
            if let Some(start) = last_start {
                let pos = session.document().char_to_pos(start);
                session.set_caret(pos);
            }
            clamp_normal_caret(session);
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "." => {
            let override_count = session.vim.count_prefix;
            session.vim.clear_pending();
            let keys = session.vim.last_change_keys.clone();
            if !keys.is_empty() && !session.vim.replaying_dot {
                session.vim.replaying_dot = true;
                let replay_keys = if let Some(n) = override_count {
                    replace_leading_count(&keys, n)
                } else {
                    keys
                };
                for k in &replay_keys {
                    let _ = execute_vim_key_inner(session, k, false);
                }
                session.vim.replaying_dot = false;
            }
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }

        // Visual mode entries
        "v" => {
            let pos = session.primary_caret().head;
            session.vim.mode = VimMode::Visual;
            session.vim.visual_anchor = Some(pos);
            session.vim.clear_pending();
            sync_visual_selection(session);
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "V" => {
            let pos = session.primary_caret().head;
            session.vim.mode = VimMode::VisualLine;
            session.vim.visual_anchor = Some(pos);
            session.vim.clear_pending();
            sync_visual_selection(session);
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }

        // Command-line & Search
        ":" => {
            session.vim.mode = VimMode::CommandLine;
            session.vim.command_prefix = Some(CommandPrefix::Ex);
            session.vim.command_line.clear();
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "/" => {
            session.vim.mode = VimMode::CommandLine;
            session.vim.command_prefix = Some(CommandPrefix::SearchForward);
            session.vim.command_line.clear();
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "?" => {
            session.vim.mode = VimMode::CommandLine;
            session.vim.command_prefix = Some(CommandPrefix::SearchBackward);
            session.vim.command_line.clear();
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "n" | "N" => {
            let same_dir = input.key == "n";
            if let Some((pattern, forward)) = session.vim.last_search.clone() {
                let dir = if same_dir { forward } else { !forward };
                for _ in 0..count {
                    jump_search_match(session, &pattern, dir, false);
                }
            }
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "*" | "#" => {
            let forward = input.key == "*";
            if let Some(word) = word_under_caret(session) {
                session.vim.last_search = Some((word.clone(), forward));
                highlight_search_matches(session, &word);
                for _ in 0..count {
                    jump_search_match(session, &word, forward, true);
                }
            }
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }

        // Motions
        _ => {
            if let Some((target, _linewise, _inclusive)) = resolve_motion(
                session,
                &input.key,
                count,
                session.vim.count_prefix.is_some(),
            ) {
                session.set_caret(target);
                clamp_normal_caret(session);
                session.vim.clear_pending();
                VimStepOutcome {
                    handled: true,
                    ..Default::default()
                }
            } else {
                session.vim.clear_pending();
                VimStepOutcome {
                    handled: true,
                    ..Default::default()
                }
            }
        }
    }
}

fn handle_normal_ctrl_key(session: &mut EditorSession, input: &VimKeyInput) -> VimStepOutcome {
    let count = session.vim.effective_count();
    match input.key.to_ascii_lowercase().as_str() {
        "r" => {
            for _ in 0..count {
                if !session.redo() {
                    break;
                }
            }
            clamp_normal_caret(session);
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "v" => {
            let pos = session.primary_caret().head;
            session.vim.mode = VimMode::VisualBlock;
            session.vim.visual_anchor = Some(pos);
            session.vim.clear_pending();
            sync_visual_selection(session);
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "d" => {
            let half = (session.vim.viewport_rows / 2).max(1) * count;
            let pos = session.primary_caret().head;
            let target_line = (pos.line + half).min(session.line_count());
            session.set_caret(EditorPosition::new(
                target_line,
                first_non_blank_col(session, target_line),
            ));
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "u" => {
            let half = (session.vim.viewport_rows / 2).max(1) * count;
            let pos = session.primary_caret().head;
            let target_line = pos.line.saturating_sub(half).max(1);
            session.set_caret(EditorPosition::new(
                target_line,
                first_non_blank_col(session, target_line),
            ));
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "f" => {
            let step = session.vim.viewport_rows.max(1) * count;
            let pos = session.primary_caret().head;
            let target_line = (pos.line + step).min(session.line_count());
            session.set_caret(EditorPosition::new(
                target_line,
                first_non_blank_col(session, target_line),
            ));
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "b" => {
            let step = session.vim.viewport_rows.max(1) * count;
            let pos = session.primary_caret().head;
            let target_line = pos.line.saturating_sub(step).max(1);
            session.set_caret(EditorPosition::new(
                target_line,
                first_non_blank_col(session, target_line),
            ));
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "a" | "x" => {
            let delta = if input.key.eq_ignore_ascii_case("a") {
                count as i64
            } else {
                -(count as i64)
            };
            record_complete_change(session, vec![input.clone()]);
            increment_number_on_line(session, delta);
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        _ => VimStepOutcome::default(),
    }
}

fn start_operator(session: &mut EditorSession, op: VimOperator, key_str: &str) -> VimStepOutcome {
    session.vim.pending_operator = Some(op);
    session.vim.pending_keys_display.push_str(key_str);
    VimStepOutcome {
        handled: true,
        ..Default::default()
    }
}

fn handle_operator_pending_key(
    session: &mut EditorSession,
    op: VimOperator,
    input: &VimKeyInput,
) -> VimStepOutcome {
    let count = session.vim.effective_count();
    let reg = session.vim.selected_register;

    // Doubled operator operates on `count` full lines (`dd`, `cc`, `yy`, `>>`, `<<`, `==`).
    let is_doubled = matches!(
        (op, input.key.as_str()),
        (VimOperator::Delete, "d")
            | (VimOperator::Change, "c")
            | (VimOperator::Yank, "y")
            | (VimOperator::Indent, ">")
            | (VimOperator::Outdent, "<")
            | (VimOperator::AutoIndent, "=")
            | (VimOperator::Lowercase, "u")
            | (VimOperator::Uppercase, "U")
            | (VimOperator::ToggleCase, "~")
    );
    if is_doubled {
        let mut seed =
            build_operator_seed(session.vim.count_prefix, op, session.vim.operator_count);
        seed.push(input.clone());
        if op == VimOperator::Change {
            begin_change_recording(session, seed);
        } else if op != VimOperator::Yank {
            record_complete_change(session, seed);
        }
        let clip = apply_line_operator(session, op, count, reg);
        return VimStepOutcome {
            handled: true,
            clipboard_write: clip,
            ..Default::default()
        };
    }

    match input.key.as_str() {
        "i" => {
            session.vim.pending_target = Some(PendingCharTarget::TextObjectInner);
            session.vim.pending_keys_display.push('i');
            return VimStepOutcome {
                handled: true,
                ..Default::default()
            };
        }
        "a" => {
            session.vim.pending_target = Some(PendingCharTarget::TextObjectAround);
            session.vim.pending_keys_display.push('a');
            return VimStepOutcome {
                handled: true,
                ..Default::default()
            };
        }
        "f" => {
            session.vim.pending_target = Some(PendingCharTarget::FindForward);
            session.vim.pending_keys_display.push('f');
            return VimStepOutcome {
                handled: true,
                ..Default::default()
            };
        }
        "F" => {
            session.vim.pending_target = Some(PendingCharTarget::FindBackward);
            session.vim.pending_keys_display.push('F');
            return VimStepOutcome {
                handled: true,
                ..Default::default()
            };
        }
        "t" => {
            session.vim.pending_target = Some(PendingCharTarget::TillForward);
            session.vim.pending_keys_display.push('t');
            return VimStepOutcome {
                handled: true,
                ..Default::default()
            };
        }
        "T" => {
            session.vim.pending_target = Some(PendingCharTarget::TillBackward);
            session.vim.pending_keys_display.push('T');
            return VimStepOutcome {
                handled: true,
                ..Default::default()
            };
        }
        "g" => {
            session.vim.pending_target = Some(PendingCharTarget::PrefixG);
            session.vim.pending_keys_display.push('g');
            return VimStepOutcome {
                handled: true,
                ..Default::default()
            };
        }
        "`" => {
            session.vim.pending_target = Some(PendingCharTarget::JumpMarkExact);
            session.vim.pending_keys_display.push('`');
            return VimStepOutcome {
                handled: true,
                ..Default::default()
            };
        }
        "'" => {
            session.vim.pending_target = Some(PendingCharTarget::JumpMarkLine);
            session.vim.pending_keys_display.push('\'');
            return VimStepOutcome {
                handled: true,
                ..Default::default()
            };
        }
        _ => {}
    }

    // Special Vim rule: `cw` acts like `ce` when cursor is on a word char.
    let motion_key = if op == VimOperator::Change && input.key == "w" {
        let pos = session.primary_caret().head;
        let line = session.document().line_text(pos.line - 1);
        let ch = line.chars().nth(pos.column.saturating_sub(1));
        if ch.is_some_and(|c| !c.is_whitespace()) {
            "e"
        } else {
            "w"
        }
    } else if op == VimOperator::Change && input.key == "W" {
        let pos = session.primary_caret().head;
        let line = session.document().line_text(pos.line - 1);
        let ch = line.chars().nth(pos.column.saturating_sub(1));
        if ch.is_some_and(|c| !c.is_whitespace()) {
            "E"
        } else {
            "W"
        }
    } else {
        input.key.as_str()
    };

    let origin = session.primary_caret().head;
    if let Some((target, linewise, inclusive)) = resolve_motion(
        session,
        motion_key,
        count,
        session.vim.count_prefix.is_some() || session.vim.operator_count.is_some(),
    ) {
        let mut seed =
            build_operator_seed(session.vim.count_prefix, op, session.vim.operator_count);
        seed.push(input.clone());
        if op == VimOperator::Change {
            begin_change_recording(session, seed);
        } else if op != VimOperator::Yank {
            record_complete_change(session, seed);
        }
        let clip = apply_operator_between(session, op, origin, target, linewise, inclusive, reg);
        return VimStepOutcome {
            handled: true,
            clipboard_write: clip,
            ..Default::default()
        };
    }

    session.vim.clear_pending();
    VimStepOutcome {
        handled: true,
        ..Default::default()
    }
}

fn handle_pending_target(
    session: &mut EditorSession,
    target: PendingCharTarget,
    input: &VimKeyInput,
) -> VimStepOutcome {
    let ch = match input.key.chars().next() {
        Some(c) if input.key.chars().count() == 1 => c,
        _ => {
            session.vim.clear_pending();
            return VimStepOutcome {
                handled: true,
                ..Default::default()
            };
        }
    };
    let count = session.vim.effective_count();
    let reg = session.vim.selected_register;
    let op = session.vim.pending_operator;

    match target {
        PendingCharTarget::FindForward
        | PendingCharTarget::FindBackward
        | PendingCharTarget::TillForward
        | PendingCharTarget::TillBackward => {
            let kind = match target {
                PendingCharTarget::FindForward => FindCharKind::FindForward,
                PendingCharTarget::FindBackward => FindCharKind::FindBackward,
                PendingCharTarget::TillForward => FindCharKind::TillForward,
                _ => FindCharKind::TillBackward,
            };
            session.vim.last_find = Some((kind, ch));
            let clip = apply_find_motion(session, kind, ch, count, op);
            if matches!(
                session.vim.mode,
                VimMode::Visual | VimMode::VisualLine | VimMode::VisualBlock
            ) {
                sync_visual_selection(session);
            }
            if op != Some(VimOperator::Change) {
                session.vim.clear_pending();
            }
            VimStepOutcome {
                handled: true,
                clipboard_write: clip,
                ..Default::default()
            }
        }
        PendingCharTarget::ReplaceChar => {
            let mut seed = build_seed_keys(session.vim.count_prefix, "r");
            seed.push(input.clone());
            record_complete_change(session, seed);
            let pos = session.primary_caret().head;
            let line_len = session.document().line_len_chars(pos.line - 1);
            if line_len > 0 && pos.column + count - 1 <= line_len {
                let start = session.document().pos_to_char(pos);
                let replacement: String = std::iter::repeat_n(ch, count).collect();
                session.replace_char_range(start, start + count, &replacement, CoalesceKind::None);
                session.set_caret(EditorPosition::new(pos.line, pos.column + count - 1));
            }
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        PendingCharTarget::SetMark => {
            if ch.is_ascii_lowercase() {
                let pos = session.primary_caret().head;
                session.vim.marks.insert(ch, pos);
                session.vim.status_message =
                    Some(format!("Mark '{ch}' set at L{}:C{}", pos.line, pos.column));
            }
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        PendingCharTarget::JumpMarkExact | PendingCharTarget::JumpMarkLine => {
            let exact = target == PendingCharTarget::JumpMarkExact;
            let origin = session.primary_caret().head;
            let mut clip = None;
            if let Some(&mark_pos) = session.vim.marks.get(&ch) {
                let clamped_line = mark_pos.line.clamp(1, session.line_count());
                let dest = if exact {
                    let max_col = session.document().line_len_chars(clamped_line - 1).max(1);
                    EditorPosition::new(clamped_line, mark_pos.column.clamp(1, max_col))
                } else {
                    EditorPosition::new(clamped_line, first_non_blank_col(session, clamped_line))
                };
                if let Some(pending_op) = op {
                    clip = apply_operator_between(
                        session, pending_op, origin, dest, !exact, false, reg,
                    );
                } else {
                    session.set_caret(dest);
                    if matches!(
                        session.vim.mode,
                        VimMode::Visual | VimMode::VisualLine | VimMode::VisualBlock
                    ) {
                        sync_visual_selection(session);
                    }
                }
            }
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                clipboard_write: clip,
                ..Default::default()
            }
        }
        PendingCharTarget::SelectRegister => {
            if ch.is_ascii_alphanumeric() || matches!(ch, '"' | '_' | '+' | '*') {
                session.vim.selected_register = Some(ch);
                session.vim.pending_keys_display.push(ch);
            } else {
                session.vim.clear_pending();
            }
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        PendingCharTarget::StartMacro => {
            if ch.is_ascii_alphabetic() {
                let append = ch.is_ascii_uppercase();
                let reg_name = ch.to_ascii_lowercase();
                session.vim.recording_macro = Some((reg_name, append));
                session.vim.recording_buffer.clear();
                session.vim.status_message = Some(format!("recording @{reg_name}"));
            }
            session.vim.clear_pending();
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        PendingCharTarget::PlayMacro => {
            let macro_reg = if ch == '@' {
                session.vim.last_macro
            } else if ch.is_ascii_alphabetic() {
                Some(ch.to_ascii_lowercase())
            } else {
                None
            };
            session.vim.clear_pending();
            let mut last_outcome = VimStepOutcome {
                handled: true,
                ..Default::default()
            };
            if let Some(mreg) = macro_reg
                && session.vim.macro_depth < MAX_MACRO_DEPTH
                && let Some(keys) = session.vim.macros.get(&mreg).cloned()
            {
                session.vim.last_macro = Some(mreg);
                session.vim.macro_depth += 1;
                let mut steps = 0_usize;
                'outer: for _ in 0..count {
                    for k in &keys {
                        if steps >= MAX_MACRO_STEPS {
                            break 'outer;
                        }
                        steps += 1;
                        let step = execute_vim_key_inner(session, k, false);
                        if step.host_action.is_some() {
                            last_outcome.host_action = step.host_action;
                        }
                        if step.clipboard_write.is_some() {
                            last_outcome.clipboard_write = step.clipboard_write;
                        }
                    }
                }
                session.vim.macro_depth = session.vim.macro_depth.saturating_sub(1);
            }
            last_outcome
        }
        PendingCharTarget::TextObjectInner | PendingCharTarget::TextObjectAround => {
            let around = target == PendingCharTarget::TextObjectAround;
            let range = resolve_text_object(session, ch, around, count);
            let mut clip = None;
            if let Some((start_char, end_char)) = range {
                if let Some(pending_op) = op {
                    let mut seed = build_operator_seed(
                        session.vim.count_prefix,
                        pending_op,
                        session.vim.operator_count,
                    );
                    seed.push(VimKeyInput::plain(if around { "a" } else { "i" }));
                    seed.push(input.clone());
                    if pending_op == VimOperator::Change {
                        begin_change_recording(session, seed);
                    } else if pending_op != VimOperator::Yank {
                        record_complete_change(session, seed);
                    }
                    clip = apply_operator_char_range(
                        session, pending_op, start_char, end_char, false, reg,
                    );
                } else if matches!(
                    session.vim.mode,
                    VimMode::Visual | VimMode::VisualLine | VimMode::VisualBlock
                ) {
                    let start_pos = session.document().char_to_pos(start_char);
                    let end_pos = session
                        .document()
                        .char_to_pos(end_char.saturating_sub(1).max(start_char));
                    session.vim.visual_anchor = Some(start_pos);
                    session.set_caret(end_pos);
                    sync_visual_selection(session);
                    session.vim.clear_pending();
                } else {
                    session.vim.clear_pending();
                }
            } else {
                session.vim.clear_pending();
            }
            VimStepOutcome {
                handled: true,
                clipboard_write: clip,
                ..Default::default()
            }
        }
        PendingCharTarget::PrefixG => {
            let origin = session.primary_caret().head;
            let mut clip = None;
            match ch {
                'g' => {
                    let target_line = session
                        .vim
                        .count_prefix
                        .or(session.vim.operator_count)
                        .unwrap_or(1)
                        .clamp(1, session.line_count());
                    let dest =
                        EditorPosition::new(target_line, first_non_blank_col(session, target_line));
                    if let Some(pending_op) = op {
                        let mut seed = build_operator_seed(
                            session.vim.count_prefix,
                            pending_op,
                            session.vim.operator_count,
                        );
                        seed.push(VimKeyInput::plain("g"));
                        seed.push(VimKeyInput::plain("g"));
                        if pending_op == VimOperator::Change {
                            begin_change_recording(session, seed);
                        } else if pending_op != VimOperator::Yank {
                            record_complete_change(session, seed);
                        }
                        clip = apply_operator_between(
                            session, pending_op, origin, dest, true, false, reg,
                        );
                    } else {
                        session.set_caret(dest);
                        if matches!(
                            session.vim.mode,
                            VimMode::Visual | VimMode::VisualLine | VimMode::VisualBlock
                        ) {
                            sync_visual_selection(session);
                        }
                        session.vim.clear_pending();
                    }
                }
                'u' if op.is_none() => {
                    return start_operator(session, VimOperator::Lowercase, "u");
                }
                'U' if op.is_none() => {
                    return start_operator(session, VimOperator::Uppercase, "U");
                }
                '~' if op.is_none() => {
                    return start_operator(session, VimOperator::ToggleCase, "~");
                }
                '_' => {
                    let target_line = (origin.line + count - 1).min(session.line_count());
                    let col = last_non_blank_col(session, target_line);
                    let dest = EditorPosition::new(target_line, col);
                    if let Some(pending_op) = op {
                        clip = apply_operator_between(
                            session, pending_op, origin, dest, false, true, reg,
                        );
                    } else {
                        session.set_caret(dest);
                        if matches!(
                            session.vim.mode,
                            VimMode::Visual | VimMode::VisualLine | VimMode::VisualBlock
                        ) {
                            sync_visual_selection(session);
                        }
                        session.vim.clear_pending();
                    }
                }
                'e' | 'E' => {
                    let big_word = ch == 'E';
                    let dest = move_word_end_backward(session, origin, count, big_word);
                    if let Some(pending_op) = op {
                        clip = apply_operator_between(
                            session, pending_op, origin, dest, false, true, reg,
                        );
                    } else {
                        session.set_caret(dest);
                        if matches!(
                            session.vim.mode,
                            VimMode::Visual | VimMode::VisualLine | VimMode::VisualBlock
                        ) {
                            sync_visual_selection(session);
                        }
                        session.vim.clear_pending();
                    }
                }
                _ => {
                    session.vim.clear_pending();
                }
            }
            VimStepOutcome {
                handled: true,
                clipboard_write: clip,
                ..Default::default()
            }
        }
    }
}

fn handle_visual_key(session: &mut EditorSession, input: &VimKeyInput) -> VimStepOutcome {
    if input.meta || input.alt {
        return VimStepOutcome::default();
    }

    if input.key == "Escape" || (input.ctrl && (input.key == "[" || input.key == "c")) {
        exit_visual_mode(session);
        return VimStepOutcome {
            handled: true,
            ..Default::default()
        };
    }

    if let Some(target) = session.vim.pending_target.take() {
        return handle_pending_target(session, target, input);
    }

    // Switch between Visual modes or exit when pressing same key.
    if !input.ctrl {
        match input.key.as_str() {
            "v" => {
                if session.vim.mode == VimMode::Visual {
                    exit_visual_mode(session);
                } else {
                    session.vim.mode = VimMode::Visual;
                    sync_visual_selection(session);
                }
                return VimStepOutcome {
                    handled: true,
                    ..Default::default()
                };
            }
            "V" => {
                if session.vim.mode == VimMode::VisualLine {
                    exit_visual_mode(session);
                } else {
                    session.vim.mode = VimMode::VisualLine;
                    sync_visual_selection(session);
                }
                return VimStepOutcome {
                    handled: true,
                    ..Default::default()
                };
            }
            "o" => {
                if let Some(anchor) = session.vim.visual_anchor {
                    let head = session.primary_caret().head;
                    session.vim.visual_anchor = Some(head);
                    session.set_caret(anchor);
                    sync_visual_selection(session);
                }
                return VimStepOutcome {
                    handled: true,
                    ..Default::default()
                };
            }
            "\"" => {
                session.vim.pending_target = Some(PendingCharTarget::SelectRegister);
                session.vim.pending_keys_display.push('"');
                return VimStepOutcome {
                    handled: true,
                    ..Default::default()
                };
            }
            "i" => {
                session.vim.pending_target = Some(PendingCharTarget::TextObjectInner);
                return VimStepOutcome {
                    handled: true,
                    ..Default::default()
                };
            }
            "a" => {
                session.vim.pending_target = Some(PendingCharTarget::TextObjectAround);
                return VimStepOutcome {
                    handled: true,
                    ..Default::default()
                };
            }
            "g" => {
                session.vim.pending_target = Some(PendingCharTarget::PrefixG);
                return VimStepOutcome {
                    handled: true,
                    ..Default::default()
                };
            }
            "f" => {
                session.vim.pending_target = Some(PendingCharTarget::FindForward);
                return VimStepOutcome {
                    handled: true,
                    ..Default::default()
                };
            }
            "F" => {
                session.vim.pending_target = Some(PendingCharTarget::FindBackward);
                return VimStepOutcome {
                    handled: true,
                    ..Default::default()
                };
            }
            "t" => {
                session.vim.pending_target = Some(PendingCharTarget::TillForward);
                return VimStepOutcome {
                    handled: true,
                    ..Default::default()
                };
            }
            "T" => {
                session.vim.pending_target = Some(PendingCharTarget::TillBackward);
                return VimStepOutcome {
                    handled: true,
                    ..Default::default()
                };
            }
            ":" => {
                let anchor = session
                    .vim
                    .visual_anchor
                    .unwrap_or(session.primary_caret().head);
                let head = session.primary_caret().head;
                let (s, e) = if anchor <= head {
                    (anchor, head)
                } else {
                    (head, anchor)
                };
                session.vim.last_visual_range = Some((s, e));
                session.vim.mode = VimMode::CommandLine;
                session.vim.command_prefix = Some(CommandPrefix::Ex);
                session.vim.command_line = "'<,'>".to_owned();
                session.vim.visual_anchor = None;
                return VimStepOutcome {
                    handled: true,
                    ..Default::default()
                };
            }
            _ => {}
        }
    } else if input.key.eq_ignore_ascii_case("v") {
        if session.vim.mode == VimMode::VisualBlock {
            exit_visual_mode(session);
        } else {
            session.vim.mode = VimMode::VisualBlock;
            sync_visual_selection(session);
        }
        return VimStepOutcome {
            handled: true,
            ..Default::default()
        };
    }

    // Count digits in Visual mode
    if !input.ctrl && input.key.len() == 1 {
        let ch = input.key.chars().next().unwrap_or('\0');
        if ch.is_ascii_digit() && (ch != '0' || session.vim.count_prefix.is_some()) {
            let digit = (ch as u8 - b'0') as usize;
            let next = session
                .vim
                .count_prefix
                .unwrap_or(0)
                .saturating_mul(10)
                .saturating_add(digit)
                .min(100_000);
            session.vim.count_prefix = Some(next);
            return VimStepOutcome {
                handled: true,
                ..Default::default()
            };
        }
    }

    let reg = session.vim.selected_register;
    let mode = session.vim.mode;

    // Visual-Block `I` / `A`: multi-line block insert!
    if mode == VimMode::VisualBlock && !input.ctrl && (input.key == "I" || input.key == "A") {
        let after = input.key == "A";
        let anchor = session
            .vim
            .visual_anchor
            .unwrap_or(session.primary_caret().head);
        let head = session.primary_caret().head;
        let start_line = anchor.line.min(head.line);
        let end_line = anchor.line.max(head.line);
        let min_col = anchor.column.min(head.column);
        let max_col = anchor.column.max(head.column);
        let insert_col = if after { max_col } else { min_col };
        let first_len = session.document().line_len_chars(start_line - 1);
        let caret_col = if after {
            (insert_col + 1).min(first_len + 1)
        } else {
            insert_col.min(first_len + 1)
        };
        session.vim.block_insert = Some(BlockInsertPending {
            start_line,
            end_line,
            insert_col,
            after,
        });
        session.vim.block_insert_text.clear();
        session.set_caret(EditorPosition::new(start_line, caret_col));
        enter_insert_mode(session);
        return VimStepOutcome {
            handled: true,
            ..Default::default()
        };
    }

    // Visual operators (`d`/`x`, `c`/`s`, `y`, `>`, `<`, `=`, `u`, `U`, `~`, `p`).
    if !input.ctrl {
        let visual_op = match input.key.as_str() {
            "d" | "x" => Some(VimOperator::Delete),
            "c" | "s" => Some(VimOperator::Change),
            "y" => Some(VimOperator::Yank),
            ">" => Some(VimOperator::Indent),
            "<" => Some(VimOperator::Outdent),
            "=" => Some(VimOperator::AutoIndent),
            "u" => Some(VimOperator::Lowercase),
            "U" => Some(VimOperator::Uppercase),
            "~" => Some(VimOperator::ToggleCase),
            _ => None,
        };
        if let Some(op) = visual_op {
            let clip = apply_visual_operator(session, mode, op, reg);
            return VimStepOutcome {
                handled: true,
                clipboard_write: clip,
                ..Default::default()
            };
        }
        if input.key == "p" || input.key == "P" {
            let entry = session
                .vim
                .read_register(reg, input.clipboard_text.as_deref());
            let clip = apply_visual_operator(session, mode, VimOperator::Delete, None);
            if let Some(ent) = entry {
                let pos = session.primary_caret().head;
                let char_idx = session.document().pos_to_char(pos);
                session.replace_char_range(char_idx, char_idx, &ent.text, CoalesceKind::None);
                clamp_normal_caret(session);
            }
            return VimStepOutcome {
                handled: true,
                clipboard_write: clip,
                ..Default::default()
            };
        }
    }

    // Otherwise execute motion and extend visual selection!
    let count = session.vim.effective_count();
    if let Some((target, _, _)) = resolve_motion(
        session,
        &input.key,
        count,
        session.vim.count_prefix.is_some(),
    ) {
        session.set_caret(target);
        session.vim.count_prefix = None;
        sync_visual_selection(session);
    }
    VimStepOutcome {
        handled: true,
        ..Default::default()
    }
}

fn exit_visual_mode(session: &mut EditorSession) {
    let head = session.primary_caret().head;
    if let Some(anchor) = session.vim.visual_anchor.take() {
        let (s, e) = if anchor <= head {
            (anchor, head)
        } else {
            (head, anchor)
        };
        session.vim.last_visual_range = Some((s, e));
    }
    session.vim.mode = VimMode::Normal;
    session.vim.clear_pending();
    session.set_caret(head);
    clamp_normal_caret(session);
}

fn sync_visual_selection(session: &mut EditorSession) {
    let Some(anchor) = session.vim.visual_anchor else {
        return;
    };
    let head = session.primary_caret().head;
    match session.vim.mode {
        VimMode::Visual => {
            let (s, e) = if anchor <= head {
                let max_col = session.document().line_len_chars(head.line - 1) + 1;
                (
                    anchor,
                    EditorPosition::new(head.line, (head.column + 1).min(max_col)),
                )
            } else {
                let max_col = session.document().line_len_chars(anchor.line - 1) + 1;
                (
                    EditorPosition::new(anchor.line, (anchor.column + 1).min(max_col)),
                    head,
                )
            };
            session.set_selection(s, e);
            // Keep head at the logical cursor end for subsequent motions.
            session.carets[0].head = head;
            session.carets[0].anchor = s;
        }
        VimMode::VisualLine => {
            let top = anchor.line.min(head.line);
            let bot = anchor.line.max(head.line);
            let bot_len = session.document().line_len_chars(bot - 1) + 1;
            let sel_anchor = EditorPosition::new(top, 1);
            let sel_head = EditorPosition::new(bot, bot_len);
            if anchor <= head {
                session.set_selection(sel_anchor, sel_head);
            } else {
                session.set_selection(sel_head, sel_anchor);
            }
            session.carets[0].head = head;
        }
        VimMode::VisualBlock => {
            let top = anchor.line.min(head.line);
            let bot = anchor.line.max(head.line);
            let left = anchor.column.min(head.column);
            let right = anchor.column.max(head.column) + 1;
            let mut carets = Vec::with_capacity(bot - top + 1);
            for ln in top..=bot {
                let len = session.document().line_len_chars(ln - 1) + 1;
                let a = EditorPosition::new(ln, left.min(len));
                let h = EditorPosition::new(ln, right.min(len));
                carets.push(Caret::selection(a, h));
            }
            // Keep primary caret at index 0 with head on the moving cursor row/col
            // while still visualizing all rows of the block.
            if !carets.is_empty() {
                session.carets = carets;
                session.carets[0].head = head;
            }
        }
        _ => {}
    }
}

fn apply_visual_operator(
    session: &mut EditorSession,
    mode: VimMode,
    op: VimOperator,
    reg: Option<char>,
) -> Option<String> {
    let anchor = session
        .vim
        .visual_anchor
        .unwrap_or(session.primary_caret().head);
    let head = session.primary_caret().head;
    let (start_pos, end_pos) = if anchor <= head {
        (anchor, head)
    } else {
        (head, anchor)
    };
    session.vim.last_visual_range = Some((start_pos, end_pos));
    session.vim.visual_anchor = None;

    if mode == VimMode::VisualBlock {
        return apply_visual_block_operator(session, start_pos, end_pos, op, reg);
    }

    if mode == VimMode::VisualLine {
        let start_line = start_pos.line;
        let end_line = end_pos.line;
        let line_count = end_line - start_line + 1;
        session.set_caret(EditorPosition::new(start_line, 1));
        session.vim.mode = VimMode::Normal;
        return apply_line_operator(session, op, line_count, reg);
    }

    // Charwise Visual: inclusive of both start_pos and end_pos!
    let start_char = session.document().pos_to_char(start_pos);
    let end_line_len = session.document().line_len_chars(end_pos.line - 1);
    let end_char = if end_line_len == 0 {
        session.document().pos_to_char(end_pos)
    } else {
        let incl_col = (end_pos.column + 1).min(end_line_len + 1);
        session
            .document()
            .pos_to_char(EditorPosition::new(end_pos.line, incl_col))
    };
    session.vim.mode = VimMode::Normal;
    apply_operator_char_range(session, op, start_char, end_char, false, reg)
}

fn apply_visual_block_operator(
    session: &mut EditorSession,
    start_pos: EditorPosition,
    end_pos: EditorPosition,
    op: VimOperator,
    reg: Option<char>,
) -> Option<String> {
    let top = start_pos.line.min(end_pos.line);
    let bot = start_pos.line.max(end_pos.line);
    let left_col = start_pos.column.min(end_pos.column);
    let right_col = start_pos.column.max(end_pos.column);
    let mut block_lines = Vec::with_capacity(bot - top + 1);

    for ln in top..=bot {
        let line_len = session.document().line_len_chars(ln - 1);
        let s_col = left_col.min(line_len + 1);
        let e_col = (right_col + 1).min(line_len + 1);
        if e_col > s_col {
            let s = session
                .document()
                .pos_to_char(EditorPosition::new(ln, s_col));
            let e = session
                .document()
                .pos_to_char(EditorPosition::new(ln, e_col));
            block_lines.push(session.document().slice_chars(s, e));
        } else {
            block_lines.push(String::new());
        }
    }
    let yanked = block_lines.join("\n");

    match op {
        VimOperator::Yank => {
            let clip = session
                .vim
                .write_register(reg, yanked, RegisterKind::Blockwise, true);
            session.vim.mode = VimMode::Normal;
            session.set_caret(EditorPosition::new(top, left_col));
            clamp_normal_caret(session);
            session.vim.clear_pending();
            clip
        }
        VimOperator::Delete | VimOperator::Change => {
            let clip = session
                .vim
                .write_register(reg, yanked, RegisterKind::Blockwise, false);
            session.document_mut().begin_undo_group();
            for ln in (top..=bot).rev() {
                let line_len = session.document().line_len_chars(ln - 1);
                let s_col = left_col.min(line_len + 1);
                let e_col = (right_col + 1).min(line_len + 1);
                if e_col > s_col {
                    let s = session
                        .document()
                        .pos_to_char(EditorPosition::new(ln, s_col));
                    let e = session
                        .document()
                        .pos_to_char(EditorPosition::new(ln, e_col));
                    session.replace_char_range(s, e, "", CoalesceKind::None);
                }
            }
            if op == VimOperator::Change {
                session.vim.block_insert = Some(BlockInsertPending {
                    start_line: top,
                    end_line: bot,
                    insert_col: left_col,
                    after: false,
                });
                session.vim.block_insert_text.clear();
                session.set_caret(EditorPosition::new(top, left_col));
                session.vim.mode = VimMode::Insert;
                session.vim.clear_pending();
            } else {
                session.document_mut().end_undo_group();
                session.vim.mode = VimMode::Normal;
                session.set_caret(EditorPosition::new(top, left_col));
                clamp_normal_caret(session);
                session.vim.clear_pending();
            }
            clip
        }
        VimOperator::Lowercase | VimOperator::Uppercase | VimOperator::ToggleCase => {
            session.document_mut().begin_undo_group();
            for ln in (top..=bot).rev() {
                let line_len = session.document().line_len_chars(ln - 1);
                let s_col = left_col.min(line_len + 1);
                let e_col = (right_col + 1).min(line_len + 1);
                if e_col > s_col {
                    let s = session
                        .document()
                        .pos_to_char(EditorPosition::new(ln, s_col));
                    let e = session
                        .document()
                        .pos_to_char(EditorPosition::new(ln, e_col));
                    let orig = session.document().slice_chars(s, e);
                    let transformed = transform_case_by_op(&orig, op);
                    session.replace_char_range(s, e, &transformed, CoalesceKind::None);
                }
            }
            session.document_mut().end_undo_group();
            session.vim.mode = VimMode::Normal;
            session.set_caret(EditorPosition::new(top, left_col));
            clamp_normal_caret(session);
            session.vim.clear_pending();
            None
        }
        VimOperator::Indent | VimOperator::Outdent | VimOperator::AutoIndent => {
            session.vim.mode = VimMode::Normal;
            session.set_caret(EditorPosition::new(top, 1));
            apply_line_operator(session, op, bot - top + 1, reg)
        }
    }
}

fn apply_line_operator(
    session: &mut EditorSession,
    op: VimOperator,
    count: usize,
    reg: Option<char>,
) -> Option<String> {
    let start_line = session.primary_caret().head.line;
    let total_lines = session.line_count();
    let end_line = (start_line + count.saturating_sub(1)).min(total_lines);

    match op {
        VimOperator::Yank => {
            let mut text = String::new();
            for ln in start_line..=end_line {
                text.push_str(&session.document().line_text(ln - 1));
                text.push('\n');
            }
            let clip = session
                .vim
                .write_register(reg, text, RegisterKind::Linewise, true);
            session.vim.clear_pending();
            clip
        }
        VimOperator::Delete => {
            let mut yanked = String::new();
            for ln in start_line..=end_line {
                yanked.push_str(&session.document().line_text(ln - 1));
                yanked.push('\n');
            }
            let clip = session
                .vim
                .write_register(reg, yanked, RegisterKind::Linewise, false);

            let (start_char, _) = session.document().line_char_range(start_line - 1);
            let (_, end_full) = session.document().line_full_char_range(end_line - 1);

            if start_line == 1 && end_line == total_lines {
                let doc_len = session.document().len_chars();
                session.replace_char_range(0, doc_len, "", CoalesceKind::None);
                session.set_caret(EditorPosition::new(1, 1));
            } else if end_line == total_lines && start_line > 1 {
                // Remove preceding newline as well so no dangling blank line remains.
                let (_, prev_end) = session.document().line_char_range(start_line - 2);
                session.replace_char_range(prev_end, end_full, "", CoalesceKind::None);
                let target_line = (start_line - 1).max(1);
                session.set_caret(EditorPosition::new(
                    target_line,
                    first_non_blank_col(session, target_line),
                ));
            } else {
                session.replace_char_range(start_char, end_full, "", CoalesceKind::None);
                let target_line = start_line.min(session.line_count());
                session.set_caret(EditorPosition::new(
                    target_line,
                    first_non_blank_col(session, target_line),
                ));
            }
            session.vim.clear_pending();
            clip
        }
        VimOperator::Change => {
            let mut yanked = String::new();
            for ln in start_line..=end_line {
                yanked.push_str(&session.document().line_text(ln - 1));
                yanked.push('\n');
            }
            let clip = session
                .vim
                .write_register(reg, yanked, RegisterKind::Linewise, false);

            // Preserve leading indentation of first line when doing `cc`!
            let first_text = session.document().line_text(start_line - 1);
            let indent: String = first_text
                .chars()
                .take_while(|c| *c == ' ' || *c == '\t')
                .collect();
            let (start_char, _) = session.document().line_char_range(start_line - 1);
            let (_, end_content) = session.document().line_char_range(end_line - 1);
            session.document_mut().begin_undo_group();
            session.replace_char_range(start_char, end_content, &indent, CoalesceKind::None);
            session.set_caret(EditorPosition::new(start_line, indent.chars().count() + 1));
            session.vim.mode = VimMode::Insert;
            session.vim.clear_pending();
            clip
        }
        VimOperator::Indent | VimOperator::Outdent => {
            let unit = session.indent_style().unit_str();
            let step = usize::from(session.indent_style().size.max(1));
            session.document_mut().begin_undo_group();
            for ln in (start_line..=end_line).rev() {
                let text = session.document().line_text(ln - 1);
                let (ls, _) = session.document().line_char_range(ln - 1);
                if op == VimOperator::Indent {
                    if !text.is_empty() {
                        session.replace_char_range(ls, ls, &unit, CoalesceKind::None);
                    }
                } else {
                    let remove = if text.starts_with('\t') {
                        1
                    } else {
                        text.chars().take(step).take_while(|c| *c == ' ').count()
                    };
                    if remove > 0 {
                        session.replace_char_range(ls, ls + remove, "", CoalesceKind::None);
                    }
                }
            }
            session.document_mut().end_undo_group();
            session.set_caret(EditorPosition::new(
                start_line,
                first_non_blank_col(session, start_line),
            ));
            session.vim.clear_pending();
            None
        }
        VimOperator::AutoIndent => {
            // Simple brace-depth auto-indent across `[start_line..=end_line]`.
            let unit = session.indent_style().unit_str();
            let mut depth: usize = 0;
            for ln in 1..start_line {
                let t = session.document().line_text(ln - 1);
                for c in t.chars() {
                    if matches!(c, '{' | '(' | '[') {
                        depth += 1;
                    } else if matches!(c, '}' | ')' | ']') {
                        depth = depth.saturating_sub(1);
                    }
                }
            }
            session.document_mut().begin_undo_group();
            for ln in start_line..=end_line {
                let t = session.document().line_text(ln - 1);
                let trimmed = t.trim_start();
                let line_depth = if trimmed.starts_with('}')
                    || trimmed.starts_with(')')
                    || trimmed.starts_with(']')
                {
                    depth.saturating_sub(1)
                } else {
                    depth
                };
                let new_indent = unit.repeat(line_depth);
                let leading_chars = t.chars().count() - trimmed.chars().count();
                let (ls, _) = session.document().line_char_range(ln - 1);
                if !trimmed.is_empty() {
                    session.replace_char_range(
                        ls,
                        ls + leading_chars,
                        &new_indent,
                        CoalesceKind::None,
                    );
                }
                for c in trimmed.chars() {
                    if matches!(c, '{' | '(' | '[') {
                        depth += 1;
                    } else if matches!(c, '}' | ')' | ']') {
                        depth = depth.saturating_sub(1);
                    }
                }
            }
            session.document_mut().end_undo_group();
            session.set_caret(EditorPosition::new(
                start_line,
                first_non_blank_col(session, start_line),
            ));
            session.vim.clear_pending();
            None
        }
        VimOperator::Lowercase | VimOperator::Uppercase | VimOperator::ToggleCase => {
            let (start_char, _) = session.document().line_char_range(start_line - 1);
            let (_, end_char) = session.document().line_char_range(end_line - 1);
            let orig = session.document().slice_chars(start_char, end_char);
            let transformed = transform_case_by_op(&orig, op);
            session.replace_char_range(start_char, end_char, &transformed, CoalesceKind::None);
            clamp_normal_caret(session);
            session.vim.clear_pending();
            None
        }
    }
}

fn apply_operator_between(
    session: &mut EditorSession,
    op: VimOperator,
    origin: EditorPosition,
    target: EditorPosition,
    linewise: bool,
    inclusive: bool,
    reg: Option<char>,
) -> Option<String> {
    if linewise {
        let top = origin.line.min(target.line);
        let bot = origin.line.max(target.line);
        session.set_caret(EditorPosition::new(top, 1));
        return apply_line_operator(session, op, bot - top + 1, reg);
    }

    let (start_pos, end_pos) = if origin <= target {
        (origin, target)
    } else {
        (target, origin)
    };
    let start_char = session.document().pos_to_char(start_pos);
    let mut end_char = session.document().pos_to_char(end_pos);
    if inclusive {
        let line_len = session.document().line_len_chars(end_pos.line - 1);
        if end_pos.column <= line_len {
            end_char = (end_char + 1).min(session.document().len_chars());
        }
    }
    apply_operator_char_range(session, op, start_char, end_char, false, reg)
}

fn apply_operator_char_range(
    session: &mut EditorSession,
    op: VimOperator,
    start_char: usize,
    end_char: usize,
    linewise: bool,
    reg: Option<char>,
) -> Option<String> {
    if linewise {
        let start_line = session.document().char_to_pos(start_char).line;
        let end_line = session
            .document()
            .char_to_pos(end_char.saturating_sub(1).max(start_char))
            .line;
        session.set_caret(EditorPosition::new(start_line, 1));
        return apply_line_operator(session, op, end_line - start_line + 1, reg);
    }
    let doc_len = session.document().len_chars();
    let s = start_char.min(doc_len);
    let e = end_char.clamp(s, doc_len);

    match op {
        VimOperator::Yank => {
            let text = session.document().slice_chars(s, e);
            let clip = session
                .vim
                .write_register(reg, text, RegisterKind::Charwise, true);
            session.set_caret(session.document().char_to_pos(s));
            clamp_normal_caret(session);
            session.vim.clear_pending();
            clip
        }
        VimOperator::Delete => {
            let text = session.document().slice_chars(s, e);
            let clip = session
                .vim
                .write_register(reg, text, RegisterKind::Charwise, false);
            if e > s {
                session.replace_char_range(s, e, "", CoalesceKind::None);
            }
            session.set_caret(
                session
                    .document()
                    .char_to_pos(s.min(session.document().len_chars())),
            );
            clamp_normal_caret(session);
            session.vim.clear_pending();
            clip
        }
        VimOperator::Change => {
            let text = session.document().slice_chars(s, e);
            let clip = session
                .vim
                .write_register(reg, text, RegisterKind::Charwise, false);
            session.document_mut().begin_undo_group();
            if e > s {
                session.replace_char_range(s, e, "", CoalesceKind::None);
            }
            session.set_caret(
                session
                    .document()
                    .char_to_pos(s.min(session.document().len_chars())),
            );
            session.vim.mode = VimMode::Insert;
            session.vim.clear_pending();
            clip
        }
        VimOperator::Lowercase | VimOperator::Uppercase | VimOperator::ToggleCase => {
            if e > s {
                let orig = session.document().slice_chars(s, e);
                let transformed = transform_case_by_op(&orig, op);
                session.replace_char_range(s, e, &transformed, CoalesceKind::None);
            }
            session.set_caret(
                session
                    .document()
                    .char_to_pos(s.min(session.document().len_chars())),
            );
            clamp_normal_caret(session);
            session.vim.clear_pending();
            None
        }
        VimOperator::Indent | VimOperator::Outdent | VimOperator::AutoIndent => {
            let start_line = session.document().char_to_pos(s).line;
            let end_line = session
                .document()
                .char_to_pos(e.saturating_sub(1).max(s))
                .line;
            session.set_caret(EditorPosition::new(start_line, 1));
            apply_line_operator(session, op, end_line - start_line + 1, reg)
        }
    }
}

fn apply_put(
    session: &mut EditorSession,
    reg: Option<char>,
    clipboard_text: Option<&str>,
    count: usize,
    after: bool,
) {
    let Some(entry) = session.vim.read_register(reg, clipboard_text) else {
        return;
    };
    if entry.text.is_empty() {
        return;
    }
    let pos = session.primary_caret().head;
    match entry.kind {
        RegisterKind::Linewise => {
            let mut payload = entry.text.clone();
            if !payload.ends_with('\n') {
                payload.push('\n');
            }
            let repeated = payload.repeat(count);
            let trimmed_block = repeated.strip_suffix('\n').unwrap_or(&repeated);
            if after {
                let (_, line_end) = session.document().line_char_range(pos.line - 1);
                let insert_str = format!("\n{trimmed_block}");
                session.replace_char_range(line_end, line_end, &insert_str, CoalesceKind::None);
                let target_line = (pos.line + 1).min(session.line_count());
                session.set_caret(EditorPosition::new(
                    target_line,
                    first_non_blank_col(session, target_line),
                ));
            } else {
                let (line_start, _) = session.document().line_char_range(pos.line - 1);
                let insert_str = format!("{trimmed_block}\n");
                session.replace_char_range(line_start, line_start, &insert_str, CoalesceKind::None);
                session.set_caret(EditorPosition::new(
                    pos.line,
                    first_non_blank_col(session, pos.line),
                ));
            }
        }
        RegisterKind::Blockwise => {
            let lines: Vec<&str> = entry.text.split('\n').collect();
            let line_len = session.document().line_len_chars(pos.line - 1);
            let col = if after && line_len > 0 {
                (pos.column + 1).min(line_len + 1)
            } else {
                pos.column
            };
            session.document_mut().begin_undo_group();
            for (offset, seg) in lines.iter().enumerate() {
                let target_line = pos.line + offset;
                while session.line_count() < target_line {
                    let end = session.document().len_chars();
                    session.replace_char_range(end, end, "\n", CoalesceKind::None);
                }
                let tlen = session.document().line_len_chars(target_line - 1);
                let pad = col.saturating_sub(1).saturating_sub(tlen);
                let insert_col = col.min(tlen + 1);
                let idx = session
                    .document()
                    .pos_to_char(EditorPosition::new(target_line, insert_col));
                let mut text = " ".repeat(pad);
                text.push_str(&seg.repeat(count));
                session.replace_char_range(idx, idx, &text, CoalesceKind::None);
            }
            session.document_mut().end_undo_group();
            session.set_caret(EditorPosition::new(pos.line, col));
            clamp_normal_caret(session);
        }
        RegisterKind::Charwise => {
            let repeated = entry.text.repeat(count);
            let line_len = session.document().line_len_chars(pos.line - 1);
            let insert_col = if after && line_len > 0 {
                (pos.column + 1).min(line_len + 1)
            } else {
                pos.column
            };
            let idx = session
                .document()
                .pos_to_char(EditorPosition::new(pos.line, insert_col));
            let inserted_len = repeated.chars().count();
            session.replace_char_range(idx, idx, &repeated, CoalesceKind::None);
            let end_char = idx + inserted_len.saturating_sub(1);
            session.set_caret(session.document().char_to_pos(end_char));
            clamp_normal_caret(session);
        }
    }
}

fn apply_find_motion(
    session: &mut EditorSession,
    kind: FindCharKind,
    target_ch: char,
    count: usize,
    pending_op: Option<VimOperator>,
) -> Option<String> {
    let origin = session.primary_caret().head;
    let line_text = session.document().line_text(origin.line - 1);
    let chars: Vec<char> = line_text.chars().collect();
    if chars.is_empty() {
        return None;
    }
    let cur_idx = origin.column.saturating_sub(1).min(chars.len() - 1);
    let mut found_idx: Option<usize> = None;

    match kind {
        FindCharKind::FindForward | FindCharKind::TillForward => {
            let mut remaining = count;
            for (idx, &c) in chars.iter().enumerate().skip(cur_idx + 1) {
                if c == target_ch {
                    remaining -= 1;
                    if remaining == 0 {
                        found_idx = Some(idx);
                        break;
                    }
                }
            }
            if kind == FindCharKind::TillForward {
                found_idx = found_idx.map(|i| i.saturating_sub(1));
            }
        }
        FindCharKind::FindBackward | FindCharKind::TillBackward => {
            let mut remaining = count;
            for idx in (0..cur_idx).rev() {
                if chars[idx] == target_ch {
                    remaining -= 1;
                    if remaining == 0 {
                        found_idx = Some(idx);
                        break;
                    }
                }
            }
            if kind == FindCharKind::TillBackward {
                found_idx = found_idx.map(|i| (i + 1).min(chars.len() - 1));
            }
        }
    }

    let target_idx = found_idx?;
    let dest = EditorPosition::new(origin.line, target_idx + 1);
    if let Some(op) = pending_op {
        let reg = session.vim.selected_register;
        let is_forward = matches!(kind, FindCharKind::FindForward | FindCharKind::TillForward);
        let mut seed =
            build_operator_seed(session.vim.count_prefix, op, session.vim.operator_count);
        let fkey = match kind {
            FindCharKind::FindForward => "f",
            FindCharKind::FindBackward => "F",
            FindCharKind::TillForward => "t",
            FindCharKind::TillBackward => "T",
        };
        seed.push(VimKeyInput::plain(fkey));
        seed.push(VimKeyInput::plain(target_ch.to_string()));
        if op == VimOperator::Change {
            begin_change_recording(session, seed);
        } else if op != VimOperator::Yank {
            record_complete_change(session, seed);
        }
        apply_operator_between(session, op, origin, dest, false, is_forward, reg)
    } else {
        session.set_caret(dest);
        None
    }
}

/// Resolves a motion key from the current primary caret into `(target_pos, linewise, inclusive)`.
fn resolve_motion(
    session: &EditorSession,
    key: &str,
    count: usize,
    explicit_count: bool,
) -> Option<(EditorPosition, bool, bool)> {
    let pos = session.primary_caret().head;
    let total_lines = session.line_count().max(1);

    match key {
        "h" | "ArrowLeft" | "Backspace" => {
            let col = pos.column.saturating_sub(count).max(1);
            Some((EditorPosition::new(pos.line, col), false, false))
        }
        "l" | "ArrowRight" | " " => {
            let line_len = session.document().line_len_chars(pos.line - 1).max(1);
            let col = (pos.column + count).min(line_len);
            Some((EditorPosition::new(pos.line, col), false, false))
        }
        "j" | "ArrowDown" => {
            let line = (pos.line + count).min(total_lines);
            let max_col = session.document().line_len_chars(line - 1).max(1);
            Some((
                EditorPosition::new(line, pos.column.min(max_col)),
                true,
                false,
            ))
        }
        "k" | "ArrowUp" => {
            let line = pos.line.saturating_sub(count).max(1);
            let max_col = session.document().line_len_chars(line - 1).max(1);
            Some((
                EditorPosition::new(line, pos.column.min(max_col)),
                true,
                false,
            ))
        }
        "0" | "Home" => Some((EditorPosition::new(pos.line, 1), false, false)),
        "^" => Some((
            EditorPosition::new(pos.line, first_non_blank_col(session, pos.line)),
            false,
            false,
        )),
        "_" => {
            let line = (pos.line + count - 1).min(total_lines);
            Some((
                EditorPosition::new(line, first_non_blank_col(session, line)),
                true,
                false,
            ))
        }
        "$" | "End" => {
            let line = (pos.line + count - 1).min(total_lines);
            let len = session.document().line_len_chars(line - 1).max(1);
            Some((EditorPosition::new(line, len), false, true))
        }
        "G" => {
            let line = if explicit_count {
                count.clamp(1, total_lines)
            } else {
                total_lines
            };
            Some((
                EditorPosition::new(line, first_non_blank_col(session, line)),
                true,
                false,
            ))
        }
        "H" => {
            let line = (session.vim.viewport_first_line + count - 1).clamp(1, total_lines);
            Some((
                EditorPosition::new(line, first_non_blank_col(session, line)),
                true,
                false,
            ))
        }
        "M" => {
            let visible_end =
                (session.vim.viewport_first_line + session.vim.viewport_rows - 1).min(total_lines);
            let line = ((session.vim.viewport_first_line + visible_end) / 2).clamp(1, total_lines);
            Some((
                EditorPosition::new(line, first_non_blank_col(session, line)),
                true,
                false,
            ))
        }
        "L" => {
            let visible_end =
                (session.vim.viewport_first_line + session.vim.viewport_rows - 1).min(total_lines);
            let line = visible_end.saturating_sub(count - 1).clamp(
                session.vim.viewport_first_line.min(total_lines),
                total_lines,
            );
            Some((
                EditorPosition::new(line, first_non_blank_col(session, line)),
                true,
                false,
            ))
        }
        "w" => {
            let (dest, hit_eof) = move_word_forward(session, pos, count, false);
            Some((dest, false, hit_eof))
        }
        "W" => {
            let (dest, hit_eof) = move_word_forward(session, pos, count, true);
            Some((dest, false, hit_eof))
        }
        "b" => Some((move_word_backward(session, pos, count, false), false, false)),
        "B" => Some((move_word_backward(session, pos, count, true), false, false)),
        "e" => Some((
            move_word_end_forward(session, pos, count, false),
            false,
            true,
        )),
        "E" => Some((
            move_word_end_forward(session, pos, count, true),
            false,
            true,
        )),
        "%" => {
            let target = find_matching_bracket_for_vim(session, pos)?;
            Some((target, false, true))
        }
        "{" => {
            let mut line = pos.line;
            for _ in 0..count {
                while line > 1 && session.document().line_text(line - 1).trim().is_empty() {
                    line -= 1;
                }
                while line > 1 && !session.document().line_text(line - 2).trim().is_empty() {
                    line -= 1;
                }
                if line > 1 {
                    line -= 1;
                }
            }
            Some((EditorPosition::new(line, 1), true, false))
        }
        "}" => {
            let mut line = pos.line;
            for _ in 0..count {
                while line < total_lines && session.document().line_text(line - 1).trim().is_empty()
                {
                    line += 1;
                }
                while line < total_lines
                    && !session.document().line_text(line - 1).trim().is_empty()
                {
                    line += 1;
                }
            }
            Some((EditorPosition::new(line, 1), true, false))
        }
        _ => None,
    }
}

fn find_matching_bracket_for_vim(
    session: &EditorSession,
    pos: EditorPosition,
) -> Option<EditorPosition> {
    let line_text = session.document().line_text(pos.line - 1);
    let chars: Vec<char> = line_text.chars().collect();
    let cur = pos.column.saturating_sub(1);
    // Vim `%` scans forward on the current line to find the next bracket if not already on one.
    let bracket_col =
        (cur..chars.len()).find(|&i| matches!(chars[i], '(' | ')' | '[' | ']' | '{' | '}'))?;
    let probe = EditorPosition::new(pos.line, bracket_col + 1);
    let pair = find_matching_bracket(session.document(), probe)?;
    if pair.open == probe {
        Some(pair.close)
    } else {
        Some(pair.open)
    }
}

#[inline]
fn vim_char_class(ch: char, big_word: bool) -> u8 {
    if ch.is_whitespace() {
        0
    } else if big_word || ch.is_alphanumeric() || ch == '_' {
        1
    } else {
        2
    }
}

fn move_word_forward(
    session: &EditorSession,
    start: EditorPosition,
    count: usize,
    big_word: bool,
) -> (EditorPosition, bool) {
    let rope = session.document().rope();
    let total = rope.len_chars();
    if total == 0 {
        return (EditorPosition::new(1, 1), false);
    }
    let mut idx = session.document().pos_to_char(start).min(total - 1);
    let mut hit_eof = false;
    for _ in 0..count {
        if idx >= total {
            hit_eof = true;
            break;
        }
        let c0 = rope.char(idx);
        let cls = vim_char_class(c0, big_word);
        if cls != 0 {
            while idx < total && vim_char_class(rope.char(idx), big_word) == cls {
                idx += 1;
            }
        }
        while idx < total && rope.char(idx).is_whitespace() {
            if rope.char(idx) == '\n' && idx + 1 < total && rope.char(idx + 1) == '\n' {
                idx += 1;
                break;
            }
            idx += 1;
        }
        if idx >= total {
            hit_eof = true;
            break;
        }
    }
    (session.document().char_to_pos(idx.min(total - 1)), hit_eof)
}

fn move_word_backward(
    session: &EditorSession,
    start: EditorPosition,
    count: usize,
    big_word: bool,
) -> EditorPosition {
    let rope = session.document().rope();
    let total = rope.len_chars();
    if total == 0 {
        return EditorPosition::new(1, 1);
    }
    let mut idx = session.document().pos_to_char(start).min(total - 1);
    for _ in 0..count {
        if idx == 0 {
            break;
        }
        idx -= 1;
        while idx > 0 && rope.char(idx).is_whitespace() {
            idx -= 1;
        }
        let cls = vim_char_class(rope.char(idx), big_word);
        while idx > 0 && vim_char_class(rope.char(idx - 1), big_word) == cls {
            idx -= 1;
        }
    }
    session.document().char_to_pos(idx)
}

fn move_word_end_forward(
    session: &EditorSession,
    start: EditorPosition,
    count: usize,
    big_word: bool,
) -> EditorPosition {
    let rope = session.document().rope();
    let total = rope.len_chars();
    if total == 0 {
        return EditorPosition::new(1, 1);
    }
    let mut idx = session.document().pos_to_char(start).min(total - 1);
    for _ in 0..count {
        if idx + 1 >= total {
            break;
        }
        idx += 1;
        while idx < total && rope.char(idx).is_whitespace() {
            idx += 1;
        }
        if idx >= total {
            idx = total - 1;
            break;
        }
        let cls = vim_char_class(rope.char(idx), big_word);
        while idx + 1 < total && vim_char_class(rope.char(idx + 1), big_word) == cls {
            idx += 1;
        }
    }
    session.document().char_to_pos(idx.min(total - 1))
}

fn move_word_end_backward(
    session: &EditorSession,
    start: EditorPosition,
    count: usize,
    big_word: bool,
) -> EditorPosition {
    let rope = session.document().rope();
    let total = rope.len_chars();
    if total == 0 {
        return EditorPosition::new(1, 1);
    }
    let mut idx = session.document().pos_to_char(start).min(total - 1);
    for _ in 0..count {
        if idx == 0 {
            break;
        }
        let cls = vim_char_class(rope.char(idx), big_word);
        if cls != 0 {
            while idx > 0 && vim_char_class(rope.char(idx), big_word) == cls {
                idx -= 1;
            }
        }
        while idx > 0 && rope.char(idx).is_whitespace() {
            idx -= 1;
        }
    }
    session.document().char_to_pos(idx)
}

/// Resolves built-in AND Tree-sitter text objects (`iw`/`aw`, `iW`/`aW`, quotes, brackets,
/// `ip`/`ap`, `if`/`af`, `ic`/`ac`, `ia`/`aa`) into a char range `[start_char, end_char)`.
fn resolve_text_object(
    session: &mut EditorSession,
    obj: char,
    around: bool,
    count: usize,
) -> Option<(usize, usize)> {
    let pos = session.primary_caret().head;
    match obj {
        'w' | 'W' => resolve_word_text_object(session, pos, obj == 'W', around, count),
        '"' | '\'' | '`' => resolve_quote_text_object(session, pos, obj, around),
        '(' | ')' | 'b' => resolve_delim_text_object(session, pos, '(', ')', around, count),
        '[' | ']' => resolve_delim_text_object(session, pos, '[', ']', around, count),
        '{' | '}' | 'B' => resolve_delim_text_object(session, pos, '{', '}', around, count),
        '<' | '>' => resolve_delim_text_object(session, pos, '<', '>', around, count),
        'p' => resolve_paragraph_text_object(session, pos, around, count),
        'f' => {
            session.ts_state.ensure_parsed(&session.document);
            let tree = session.ts_state.tree()?;
            ts_text_object_char_range(
                tree,
                &session.document,
                pos,
                TsTextObjectKind::Function,
                around,
            )
        }
        'c' => {
            session.ts_state.ensure_parsed(&session.document);
            let tree = session.ts_state.tree()?;
            ts_text_object_char_range(
                tree,
                &session.document,
                pos,
                TsTextObjectKind::Class,
                around,
            )
        }
        'a' => {
            session.ts_state.ensure_parsed(&session.document);
            let tree = session.ts_state.tree()?;
            ts_text_object_char_range(
                tree,
                &session.document,
                pos,
                TsTextObjectKind::Parameter,
                around,
            )
        }
        _ => None,
    }
}

fn resolve_word_text_object(
    session: &EditorSession,
    pos: EditorPosition,
    big_word: bool,
    around: bool,
    count: usize,
) -> Option<(usize, usize)> {
    let (line_start, line_end) = session.document().line_char_range(pos.line - 1);
    if line_end <= line_start {
        return None;
    }
    let rope = session.document().rope();
    let idx = session
        .document()
        .pos_to_char(pos)
        .clamp(line_start, line_end - 1);
    let cls = vim_char_class(rope.char(idx), big_word);

    let mut start = idx;
    while start > line_start && vim_char_class(rope.char(start - 1), big_word) == cls {
        start -= 1;
    }
    let mut end = idx + 1;
    while end < line_end && vim_char_class(rope.char(end), big_word) == cls {
        end += 1;
    }

    // Expand for `count > 1` (e.g. `2ciw`).
    for _ in 1..count {
        if end >= line_end {
            break;
        }
        let next_cls = vim_char_class(rope.char(end), big_word);
        while end < line_end && vim_char_class(rope.char(end), big_word) == next_cls {
            end += 1;
        }
    }

    if around && cls != 0 {
        let orig_end = end;
        while end < line_end && rope.char(end).is_whitespace() {
            end += 1;
        }
        if end == orig_end {
            while start > line_start && rope.char(start - 1).is_whitespace() {
                start -= 1;
            }
        }
    }
    Some((start, end))
}

fn resolve_quote_text_object(
    session: &EditorSession,
    pos: EditorPosition,
    quote: char,
    around: bool,
) -> Option<(usize, usize)> {
    let (line_start, line_end) = session.document().line_char_range(pos.line - 1);
    let line = session.document().line_text(pos.line - 1);
    let chars: Vec<char> = line.chars().collect();
    let cur = pos.column.saturating_sub(1).min(chars.len());
    let mut positions = Vec::new();
    for (i, &c) in chars.iter().enumerate() {
        if c == quote && (i == 0 || chars[i - 1] != '\\') {
            positions.push(i);
        }
    }
    if positions.len() < 2 {
        return None;
    }
    // Find quote pair enclosing `cur`, or first pair starting at/after `cur`.
    let mut pair: Option<(usize, usize)> = None;
    for chunk in positions.chunks(2) {
        if chunk.len() == 2 && chunk[0] <= cur && cur <= chunk[1] {
            pair = Some((chunk[0], chunk[1]));
            break;
        }
    }
    if pair.is_none() {
        for chunk in positions.chunks(2) {
            if chunk.len() == 2 && chunk[0] >= cur {
                pair = Some((chunk[0], chunk[1]));
                break;
            }
        }
    }
    let (open_i, close_i) = pair?;
    let s = if around {
        line_start + open_i
    } else {
        line_start + open_i + 1
    };
    let e = if around {
        (line_start + close_i + 1).min(line_end)
    } else {
        line_start + close_i
    };
    Some((s, e))
}

fn resolve_delim_text_object(
    session: &EditorSession,
    pos: EditorPosition,
    open: char,
    close: char,
    around: bool,
    count: usize,
) -> Option<(usize, usize)> {
    let rope = session.document().rope();
    let total = rope.len_chars();
    if total == 0 {
        return None;
    }
    let cur = session.document().pos_to_char(pos).min(total - 1);

    // Search backwards for the `count`-th enclosing `open`, or forward on current line if not inside.
    let mut open_idx = None;
    let mut depth = 0_isize;
    let mut needed = count;

    if rope.char(cur) == open {
        needed -= 1;
        if needed == 0 {
            open_idx = Some(cur);
        }
    }
    if open_idx.is_none() {
        for i in (0..cur).rev() {
            let c = rope.char(i);
            if c == close {
                depth += 1;
            } else if c == open {
                if depth == 0 {
                    needed -= 1;
                    if needed == 0 {
                        open_idx = Some(i);
                        break;
                    }
                } else {
                    depth -= 1;
                }
            }
        }
    }
    if open_idx.is_none() {
        // Fallback: look forward on the same line for `open`
        let (_, line_end) = session.document().line_char_range(pos.line - 1);
        for i in cur..line_end {
            if rope.char(i) == open {
                open_idx = Some(i);
                break;
            }
        }
    }
    let oi = open_idx?;

    let mut close_idx = None;
    let mut fwd_depth = 0_usize;
    for i in (oi + 1)..total {
        let c = rope.char(i);
        if c == open {
            fwd_depth += 1;
        } else if c == close {
            if fwd_depth == 0 {
                close_idx = Some(i);
                break;
            }
            fwd_depth -= 1;
        }
    }
    let ci = close_idx?;
    if around {
        Some((oi, (ci + 1).min(total)))
    } else {
        Some((oi + 1, ci))
    }
}

fn resolve_paragraph_text_object(
    session: &EditorSession,
    pos: EditorPosition,
    around: bool,
    count: usize,
) -> Option<(usize, usize)> {
    let total = session.line_count();
    let is_blank = |ln: usize| session.document().line_text(ln - 1).trim().is_empty();
    let cur_blank = is_blank(pos.line);
    let mut start_line = pos.line;
    while start_line > 1 && is_blank(start_line - 1) == cur_blank {
        start_line -= 1;
    }
    let mut end_line = pos.line;
    for step in 0..count {
        let target_blank = if step == 0 {
            cur_blank
        } else {
            is_blank(end_line)
        };
        while end_line < total && is_blank(end_line + 1) == target_blank {
            end_line += 1;
        }
        if step + 1 < count && end_line < total {
            end_line += 1;
        }
    }
    if around && !cur_blank {
        while end_line < total && is_blank(end_line + 1) {
            end_line += 1;
        }
    }
    let (s, _) = session.document().line_char_range(start_line - 1);
    let (_, e) = session.document().line_full_char_range(end_line - 1);
    Some((s, e))
}

fn execute_search(session: &mut EditorSession, pattern: &str, forward: bool) -> VimStepOutcome {
    if pattern.is_empty() {
        return VimStepOutcome {
            handled: true,
            ..Default::default()
        };
    }
    session.vim.last_search = Some((pattern.to_owned(), forward));
    highlight_search_matches(session, pattern);
    let found = jump_search_match(session, pattern, forward, false);
    if !found {
        session.vim.status_message = Some(format!("Pattern not found: {pattern}"));
    }
    VimStepOutcome {
        handled: true,
        ..Default::default()
    }
}

fn highlight_search_matches(session: &mut EditorSession, pattern: &str) {
    session.decorations_mut().clear_owner("vim-search");
    let opts = SearchOptions {
        case_sensitive: pattern.chars().any(|c| c.is_uppercase()),
        regex: false,
        whole_word: false,
    };
    if let Ok(matches) = search_document(session.document(), pattern, opts) {
        for m in matches.into_iter().take(2000) {
            session.decorations_mut().add(Decoration::new(
                "vim-search",
                DecorationKind::SearchHit,
                m.start_char,
                m.end_char,
            ));
        }
    }
}

fn jump_search_match(
    session: &mut EditorSession,
    pattern: &str,
    forward: bool,
    whole_word: bool,
) -> bool {
    let opts = SearchOptions {
        case_sensitive: whole_word || pattern.chars().any(|c| c.is_uppercase()),
        regex: false,
        whole_word,
    };
    let Ok(matches) = search_document(session.document(), pattern, opts) else {
        return false;
    };
    if matches.is_empty() {
        return false;
    }
    let cur = session.primary_caret().head;
    let chosen = if forward {
        matches
            .iter()
            .find(|m| m.start > cur)
            .or_else(|| matches.first())
    } else {
        matches
            .iter()
            .rev()
            .find(|m| m.start < cur)
            .or_else(|| matches.last())
    };
    if let Some(m) = chosen {
        session.set_caret(m.start);
        true
    } else {
        false
    }
}

fn word_under_caret(session: &EditorSession) -> Option<String> {
    let pos = session.primary_caret().head;
    let line = session.document().line_text(pos.line - 1);
    let chars: Vec<char> = line.chars().collect();
    if chars.is_empty() {
        return None;
    }
    let idx = pos.column.saturating_sub(1).min(chars.len() - 1);
    if !(chars[idx].is_alphanumeric() || chars[idx] == '_') {
        return None;
    }
    let mut s = idx;
    while s > 0 && (chars[s - 1].is_alphanumeric() || chars[s - 1] == '_') {
        s -= 1;
    }
    let mut e = idx + 1;
    while e < chars.len() && (chars[e].is_alphanumeric() || chars[e] == '_') {
        e += 1;
    }
    Some(chars[s..e].iter().collect())
}

fn execute_ex_command(session: &mut EditorSession, raw: &str) -> VimStepOutcome {
    let cmd = raw.trim();
    if cmd.is_empty() {
        return VimStepOutcome {
            handled: true,
            ..Default::default()
        };
    }

    // Numeric line jump (`:42`)
    if let Ok(line_num) = cmd.parse::<usize>() {
        let clamped = line_num.clamp(1, session.line_count());
        session.set_caret(EditorPosition::new(
            clamped,
            first_non_blank_col(session, clamped),
        ));
        return VimStepOutcome {
            handled: true,
            ..Default::default()
        };
    }

    match cmd {
        "w" | "write" => {
            session.vim.status_message = Some("Write requested".to_owned());
            return VimStepOutcome {
                handled: true,
                host_action: Some(VimHostAction::Save),
                ..Default::default()
            };
        }
        "q" | "quit" => {
            return VimStepOutcome {
                handled: true,
                host_action: Some(VimHostAction::Close),
                ..Default::default()
            };
        }
        "wq" | "x" | "xit" => {
            return VimStepOutcome {
                handled: true,
                host_action: Some(VimHostAction::SaveAndClose),
                ..Default::default()
            };
        }
        "q!" | "quit!" => {
            return VimStepOutcome {
                handled: true,
                host_action: Some(VimHostAction::ForceClose),
                ..Default::default()
            };
        }
        "noh" | "nohlsearch" => {
            session.decorations_mut().clear_owner("vim-search");
            session.vim.last_search = None;
            return VimStepOutcome {
                handled: true,
                ..Default::default()
            };
        }
        _ => {}
    }

    // `:set ...`
    if let Some(rest) = cmd.strip_prefix("set ").or_else(|| cmd.strip_prefix("se ")) {
        return execute_set_command(session, rest.trim());
    }

    // `:s/pat/rep/flags`, `:%s/pat/rep/flags`, `:'<,'>s/pat/rep/flags`
    if let Some(sub_res) = try_execute_substitute(session, cmd) {
        return sub_res;
    }

    session.vim.status_message = Some(format!("Not an editor command: :{cmd}"));
    VimStepOutcome {
        handled: true,
        ..Default::default()
    }
}

fn execute_set_command(session: &mut EditorSession, arg: &str) -> VimStepOutcome {
    match arg {
        "nu" | "number" => VimStepOutcome {
            handled: true,
            host_action: Some(VimHostAction::SetLineNumbers {
                enabled: true,
                relative: false,
            }),
            ..Default::default()
        },
        "nonu" | "nonumber" => VimStepOutcome {
            handled: true,
            host_action: Some(VimHostAction::SetLineNumbers {
                enabled: false,
                relative: false,
            }),
            ..Default::default()
        },
        "rnu" | "relativenumber" => VimStepOutcome {
            handled: true,
            host_action: Some(VimHostAction::SetLineNumbers {
                enabled: true,
                relative: true,
            }),
            ..Default::default()
        },
        "nornu" | "norelativenumber" => VimStepOutcome {
            handled: true,
            host_action: Some(VimHostAction::SetLineNumbers {
                enabled: true,
                relative: false,
            }),
            ..Default::default()
        },
        "wrap" => VimStepOutcome {
            handled: true,
            host_action: Some(VimHostAction::SetWordWrap { enabled: true }),
            ..Default::default()
        },
        "nowrap" => VimStepOutcome {
            handled: true,
            host_action: Some(VimHostAction::SetWordWrap { enabled: false }),
            ..Default::default()
        },
        "et" | "expandtab" => {
            let mut style = session.indent_style();
            style.use_tabs = false;
            session.set_indent_style(style);
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        "noet" | "noexpandtab" => {
            let mut style = session.indent_style();
            style.use_tabs = true;
            session.set_indent_style(style);
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
        _ => {
            if let Some(val) = arg
                .strip_prefix("ts=")
                .or_else(|| arg.strip_prefix("tabstop="))
                && let Ok(n) = val.trim().parse::<u8>()
            {
                let clamped = n.clamp(1, 16);
                session.set_tab_size(clamped);
                return VimStepOutcome {
                    handled: true,
                    host_action: Some(VimHostAction::SetTabSize { tab_size: clamped }),
                    ..Default::default()
                };
            }
            if let Some(val) = arg
                .strip_prefix("sw=")
                .or_else(|| arg.strip_prefix("shiftwidth="))
                && let Ok(n) = val.trim().parse::<u8>()
            {
                let clamped = n.clamp(1, 16);
                let style = IndentStyle {
                    use_tabs: session.indent_style().use_tabs,
                    size: clamped,
                };
                session.set_indent_style(style);
                return VimStepOutcome {
                    handled: true,
                    ..Default::default()
                };
            }
            session.vim.status_message = Some(format!("Unknown option: {arg}"));
            VimStepOutcome {
                handled: true,
                ..Default::default()
            }
        }
    }
}

fn try_execute_substitute(session: &mut EditorSession, cmd: &str) -> Option<VimStepOutcome> {
    let (range_lines, rest) = if let Some(r) = cmd.strip_prefix("%s") {
        ((1, session.line_count()), r)
    } else if let Some(r) = cmd.strip_prefix("'<,'>s") {
        let (s, e) = session
            .vim
            .last_visual_range
            .unwrap_or((session.primary_caret().head, session.primary_caret().head));
        ((s.line.min(e.line), s.line.max(e.line)), r)
    } else {
        let r = cmd.strip_prefix('s')?;
        let cur = session.primary_caret().head.line;
        ((cur, cur), r)
    };

    let delim = rest.chars().next()?;
    if delim.is_alphanumeric() || delim.is_whitespace() {
        return None;
    }
    let after_delim = &rest[delim.len_utf8()..];
    let parts = split_unescaped(after_delim, delim);
    if parts.len() < 2 {
        return None;
    }
    let pattern = &parts[0];
    let replacement = &parts[1];
    let flags = parts.get(2).map(String::as_str).unwrap_or("");
    let global = flags.contains('g');
    let ignore_case = flags.contains('i');

    if pattern.is_empty() {
        return Some(VimStepOutcome {
            handled: true,
            ..Default::default()
        });
    }

    let regex_pat = if ignore_case {
        format!("(?i){pattern}")
    } else {
        pattern.to_owned()
    };
    let Ok(re) = regex::Regex::new(&regex_pat) else {
        session.vim.status_message = Some(format!("Invalid regex: {pattern}"));
        return Some(VimStepOutcome {
            handled: true,
            ..Default::default()
        });
    };

    let (start_ln, end_ln) = range_lines;
    let mut total_replacements = 0_usize;
    session.document_mut().begin_undo_group();
    for ln in (start_ln..=end_ln.min(session.line_count())).rev() {
        let line = session.document().line_text(ln - 1);
        let replaced = if global {
            let count = re.find_iter(&line).count();
            if count == 0 {
                continue;
            }
            total_replacements += count;
            re.replace_all(&line, replacement.as_str()).into_owned()
        } else {
            if !re.is_match(&line) {
                continue;
            }
            total_replacements += 1;
            re.replace(&line, replacement.as_str()).into_owned()
        };
        let (ls, le) = session.document().line_char_range(ln - 1);
        session.replace_char_range(ls, le, &replaced, CoalesceKind::None);
    }
    session.document_mut().end_undo_group();
    clamp_normal_caret(session);
    session.vim.status_message = Some(format!("{total_replacements} substitution(s)"));
    Some(VimStepOutcome {
        handled: true,
        ..Default::default()
    })
}

fn split_unescaped(input: &str, delim: char) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut escaped = false;
    for ch in input.chars() {
        if escaped {
            if ch != delim {
                cur.push('\\');
            }
            cur.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == delim {
            parts.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
    }
    parts.push(cur);
    parts
}

fn increment_number_on_line(session: &mut EditorSession, delta: i64) {
    let pos = session.primary_caret().head;
    let line = session.document().line_text(pos.line - 1);
    let chars: Vec<char> = line.chars().collect();
    let cur = pos.column.saturating_sub(1);
    let mut idx = cur;
    while idx < chars.len() && !chars[idx].is_ascii_digit() {
        idx += 1;
    }
    if idx >= chars.len() {
        return;
    }
    let mut start = idx;
    while start > 0 && chars[start - 1].is_ascii_digit() {
        start -= 1;
    }
    if start > 0 && chars[start - 1] == '-' {
        start -= 1;
    }
    let mut end = idx + 1;
    while end < chars.len() && chars[end].is_ascii_digit() {
        end += 1;
    }
    let num_str: String = chars[start..end].iter().collect();
    if let Ok(val) = num_str.parse::<i64>() {
        let next = val.saturating_add(delta).to_string();
        let (ls, _) = session.document().line_char_range(pos.line - 1);
        session.replace_char_range(ls + start, ls + end, &next, CoalesceKind::None);
        session.set_caret(EditorPosition::new(pos.line, start + next.chars().count()));
    }
}

fn first_non_blank_col(session: &EditorSession, line_1: usize) -> usize {
    let text = session.document().line_text(line_1.saturating_sub(1));
    text.chars()
        .position(|c| !c.is_whitespace())
        .map(|i| i + 1)
        .unwrap_or(1)
}

fn last_non_blank_col(session: &EditorSession, line_1: usize) -> usize {
    let text = session.document().line_text(line_1.saturating_sub(1));
    let chars: Vec<char> = text.chars().collect();
    chars
        .iter()
        .rposition(|c| !c.is_whitespace())
        .map(|i| i + 1)
        .unwrap_or(1)
}

fn toggle_case_str(input: &str) -> String {
    input
        .chars()
        .map(|c| {
            if c.is_uppercase() {
                c.to_lowercase().next().unwrap_or(c)
            } else if c.is_lowercase() {
                c.to_uppercase().next().unwrap_or(c)
            } else {
                c
            }
        })
        .collect()
}

fn transform_case_by_op(input: &str, op: VimOperator) -> String {
    match op {
        VimOperator::Lowercase => input.to_lowercase(),
        VimOperator::Uppercase => input.to_uppercase(),
        VimOperator::ToggleCase => toggle_case_str(input),
        _ => input.to_owned(),
    }
}

fn push_count_keys(out: &mut Vec<VimKeyInput>, count: Option<usize>) {
    if let Some(n) = count {
        for ch in n.to_string().chars() {
            out.push(VimKeyInput::plain(ch.to_string()));
        }
    }
}

fn build_seed_keys(count: Option<usize>, key: &str) -> Vec<VimKeyInput> {
    let mut out = Vec::new();
    push_count_keys(&mut out, count);
    out.push(VimKeyInput::plain(key));
    out
}

fn build_operator_seed(
    count1: Option<usize>,
    op: VimOperator,
    count2: Option<usize>,
) -> Vec<VimKeyInput> {
    let mut out = Vec::new();
    push_count_keys(&mut out, count1);
    match op {
        VimOperator::Delete => out.push(VimKeyInput::plain("d")),
        VimOperator::Change => out.push(VimKeyInput::plain("c")),
        VimOperator::Yank => out.push(VimKeyInput::plain("y")),
        VimOperator::Indent => out.push(VimKeyInput::plain(">")),
        VimOperator::Outdent => out.push(VimKeyInput::plain("<")),
        VimOperator::AutoIndent => out.push(VimKeyInput::plain("=")),
        VimOperator::Lowercase => {
            out.push(VimKeyInput::plain("g"));
            out.push(VimKeyInput::plain("u"));
        }
        VimOperator::Uppercase => {
            out.push(VimKeyInput::plain("g"));
            out.push(VimKeyInput::plain("U"));
        }
        VimOperator::ToggleCase => {
            out.push(VimKeyInput::plain("g"));
            out.push(VimKeyInput::plain("~"));
        }
    }
    push_count_keys(&mut out, count2);
    out
}

fn record_complete_change(session: &mut EditorSession, keys: Vec<VimKeyInput>) {
    if !session.vim.replaying_dot {
        session.vim.last_change_keys = keys;
    }
}

fn replace_leading_count(keys: &[VimKeyInput], count: usize) -> Vec<VimKeyInput> {
    let mut idx = 0;
    while idx < keys.len()
        && !keys[idx].ctrl
        && keys[idx].key.len() == 1
        && keys[idx]
            .key
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit())
    {
        idx += 1;
    }
    let mut out = Vec::new();
    push_count_keys(&mut out, Some(count));
    out.extend_from_slice(&keys[idx..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::highlight::LanguageId;

    /// Parses compact Vim test key sequences such as `"ihello<Esc>ciw<Esc>"` or `"<C-v>jI// <Esc>"`.
    fn parse_keys(seq: &str) -> Vec<VimKeyInput> {
        let mut out = Vec::new();
        let chars: Vec<char> = seq.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '<'
                && let Some(end) = chars[i + 1..].iter().position(|&c| c == '>')
            {
                let token: String = chars[i + 1..i + 1 + end].iter().collect();
                match token.as_str() {
                    "Esc" => out.push(VimKeyInput::plain("Escape")),
                    "CR" | "Enter" => out.push(VimKeyInput::plain("Enter")),
                    "BS" => out.push(VimKeyInput::plain("Backspace")),
                    "Tab" => out.push(VimKeyInput::plain("Tab")),
                    "Space" => out.push(VimKeyInput::plain(" ")),
                    "Left" => out.push(VimKeyInput::plain("ArrowLeft")),
                    "Right" => out.push(VimKeyInput::plain("ArrowRight")),
                    "Up" => out.push(VimKeyInput::plain("ArrowUp")),
                    "Down" => out.push(VimKeyInput::plain("ArrowDown")),
                    "lt" => out.push(VimKeyInput::plain("<")),
                    "gt" => out.push(VimKeyInput::plain(">")),
                    t if t.starts_with("C-") && t.len() == 3 => {
                        out.push(VimKeyInput::ctrl(&t[2..3]));
                    }
                    _ => {
                        out.push(VimKeyInput::plain("<"));
                        i += 1;
                        continue;
                    }
                }
                i += end + 2;
                continue;
            }
            out.push(VimKeyInput::plain(chars[i].to_string()));
            i += 1;
        }
        out
    }

    fn run_vim(
        initial: &str,
        lang: LanguageId,
        start_pos: (usize, usize),
        keys: &str,
    ) -> (EditorSession, Option<VimHostAction>, Option<String>) {
        let mut session = EditorSession::from_text(initial);
        session.set_language(lang);
        session.set_vim_enabled(true);
        session.set_caret(EditorPosition::new(start_pos.0, start_pos.1));
        let mut last_action = None;
        let mut last_clip = None;
        for k in parse_keys(keys) {
            let res = process_vim_key(&mut session, &k, 1, 20, 0, 120);
            if res.host_action.is_some() {
                last_action = res.host_action;
            }
            if res.clipboard_write.is_some() {
                last_clip = res.clipboard_write;
            }
        }
        (session, last_action, last_clip)
    }

    #[test]
    fn vim_table_driven_160_plus_command_to_result_cases() {
        // (name, initial_text, lang, start_(line,col), keys, expected_text, expected_caret_opt, expected_mode)
        #[allow(clippy::type_complexity)]
        let cases: Vec<(
            &str,
            &str,
            LanguageId,
            (usize, usize),
            &str,
            &str,
            Option<(usize, usize)>,
            VimMode,
        )> = vec![
            // --- 1. Basic motions (h/j/k/l, arrows, counts) ---
            (
                "motion_l",
                "abcdef",
                LanguageId::PlainText,
                (1, 1),
                "l",
                "abcdef",
                Some((1, 2)),
                VimMode::Normal,
            ),
            (
                "motion_3l",
                "abcdef",
                LanguageId::PlainText,
                (1, 1),
                "3l",
                "abcdef",
                Some((1, 4)),
                VimMode::Normal,
            ),
            (
                "motion_h",
                "abcdef",
                LanguageId::PlainText,
                (1, 4),
                "h",
                "abcdef",
                Some((1, 3)),
                VimMode::Normal,
            ),
            (
                "motion_2h",
                "abcdef",
                LanguageId::PlainText,
                (1, 5),
                "2h",
                "abcdef",
                Some((1, 3)),
                VimMode::Normal,
            ),
            (
                "motion_j",
                "aa\nbb\ncc",
                LanguageId::PlainText,
                (1, 2),
                "j",
                "aa\nbb\ncc",
                Some((2, 2)),
                VimMode::Normal,
            ),
            (
                "motion_2j",
                "aa\nbb\ncc\ndd",
                LanguageId::PlainText,
                (1, 1),
                "2j",
                "aa\nbb\ncc\ndd",
                Some((3, 1)),
                VimMode::Normal,
            ),
            (
                "motion_k",
                "aa\nbb\ncc",
                LanguageId::PlainText,
                (3, 2),
                "k",
                "aa\nbb\ncc",
                Some((2, 2)),
                VimMode::Normal,
            ),
            (
                "motion_2k",
                "aa\nbb\ncc",
                LanguageId::PlainText,
                (3, 1),
                "2k",
                "aa\nbb\ncc",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "motion_0",
                "  hello",
                LanguageId::PlainText,
                (1, 5),
                "0",
                "  hello",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "motion_caret",
                "  hello",
                LanguageId::PlainText,
                (1, 1),
                "^",
                "  hello",
                Some((1, 3)),
                VimMode::Normal,
            ),
            (
                "motion_dollar",
                "hello world",
                LanguageId::PlainText,
                (1, 1),
                "$",
                "hello world",
                Some((1, 11)),
                VimMode::Normal,
            ),
            (
                "motion_g_underscore",
                "hello   ",
                LanguageId::PlainText,
                (1, 1),
                "g_",
                "hello   ",
                Some((1, 5)),
                VimMode::Normal,
            ),
            (
                "motion_G",
                "a\nb\nc\nd",
                LanguageId::PlainText,
                (1, 1),
                "G",
                "a\nb\nc\nd",
                Some((4, 1)),
                VimMode::Normal,
            ),
            (
                "motion_2G",
                "a\nb\nc\nd",
                LanguageId::PlainText,
                (1, 1),
                "2G",
                "a\nb\nc\nd",
                Some((2, 1)),
                VimMode::Normal,
            ),
            (
                "motion_gg",
                "a\nb\nc\nd",
                LanguageId::PlainText,
                (4, 1),
                "gg",
                "a\nb\nc\nd",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "motion_3gg",
                "a\nb\nc\nd",
                LanguageId::PlainText,
                (1, 1),
                "3gg",
                "a\nb\nc\nd",
                Some((3, 1)),
                VimMode::Normal,
            ),
            (
                "motion_H",
                "1\n2\n3\n4\n5",
                LanguageId::PlainText,
                (5, 1),
                "H",
                "1\n2\n3\n4\n5",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "motion_M",
                "1\n2\n3\n4\n5",
                LanguageId::PlainText,
                (1, 1),
                "M",
                "1\n2\n3\n4\n5",
                Some((3, 1)),
                VimMode::Normal,
            ),
            (
                "motion_L",
                "1\n2\n3\n4\n5",
                LanguageId::PlainText,
                (1, 1),
                "L",
                "1\n2\n3\n4\n5",
                Some((5, 1)),
                VimMode::Normal,
            ),
            // --- 2. Word motions (w/W/b/B/e/E/ge/gE) ---
            (
                "motion_w",
                "foo bar baz",
                LanguageId::PlainText,
                (1, 1),
                "w",
                "foo bar baz",
                Some((1, 5)),
                VimMode::Normal,
            ),
            (
                "motion_2w",
                "foo bar baz",
                LanguageId::PlainText,
                (1, 1),
                "2w",
                "foo bar baz",
                Some((1, 9)),
                VimMode::Normal,
            ),
            (
                "motion_w_punct",
                "foo.bar",
                LanguageId::PlainText,
                (1, 1),
                "w",
                "foo.bar",
                Some((1, 4)),
                VimMode::Normal,
            ),
            (
                "motion_W",
                "foo.bar baz",
                LanguageId::PlainText,
                (1, 1),
                "W",
                "foo.bar baz",
                Some((1, 9)),
                VimMode::Normal,
            ),
            (
                "motion_b",
                "foo bar baz",
                LanguageId::PlainText,
                (1, 9),
                "b",
                "foo bar baz",
                Some((1, 5)),
                VimMode::Normal,
            ),
            (
                "motion_2b",
                "foo bar baz",
                LanguageId::PlainText,
                (1, 9),
                "2b",
                "foo bar baz",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "motion_B",
                "foo.bar baz",
                LanguageId::PlainText,
                (1, 9),
                "B",
                "foo.bar baz",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "motion_e",
                "foo bar baz",
                LanguageId::PlainText,
                (1, 1),
                "e",
                "foo bar baz",
                Some((1, 3)),
                VimMode::Normal,
            ),
            (
                "motion_2e",
                "foo bar baz",
                LanguageId::PlainText,
                (1, 1),
                "2e",
                "foo bar baz",
                Some((1, 7)),
                VimMode::Normal,
            ),
            (
                "motion_E",
                "foo.bar baz",
                LanguageId::PlainText,
                (1, 1),
                "E",
                "foo.bar baz",
                Some((1, 7)),
                VimMode::Normal,
            ),
            (
                "motion_ge",
                "foo bar baz",
                LanguageId::PlainText,
                (1, 9),
                "ge",
                "foo bar baz",
                Some((1, 7)),
                VimMode::Normal,
            ),
            (
                "motion_gE",
                "foo.bar baz",
                LanguageId::PlainText,
                (1, 9),
                "gE",
                "foo.bar baz",
                Some((1, 7)),
                VimMode::Normal,
            ),
            // --- 3. Character find/till (f/F/t/T/;/,), bracket %, paragraphs {/} ---
            (
                "motion_f",
                "abcde_f_g",
                LanguageId::PlainText,
                (1, 1),
                "f_",
                "abcde_f_g",
                Some((1, 6)),
                VimMode::Normal,
            ),
            (
                "motion_2f",
                "abcde_f_g",
                LanguageId::PlainText,
                (1, 1),
                "2f_",
                "abcde_f_g",
                Some((1, 8)),
                VimMode::Normal,
            ),
            (
                "motion_f_semi",
                "a_b_c_d",
                LanguageId::PlainText,
                (1, 1),
                "f_;",
                "a_b_c_d",
                Some((1, 4)),
                VimMode::Normal,
            ),
            (
                "motion_f_comma",
                "a_b_c_d",
                LanguageId::PlainText,
                (1, 1),
                "2f_,",
                "a_b_c_d",
                Some((1, 2)),
                VimMode::Normal,
            ),
            (
                "motion_F",
                "a_b_c_d",
                LanguageId::PlainText,
                (1, 7),
                "F_",
                "a_b_c_d",
                Some((1, 6)),
                VimMode::Normal,
            ),
            (
                "motion_t",
                "abcdef",
                LanguageId::PlainText,
                (1, 1),
                "te",
                "abcdef",
                Some((1, 4)),
                VimMode::Normal,
            ),
            (
                "motion_T",
                "abcdef",
                LanguageId::PlainText,
                (1, 6),
                "Tb",
                "abcdef",
                Some((1, 3)),
                VimMode::Normal,
            ),
            (
                "motion_percent_open",
                "fn(a, (b))",
                LanguageId::PlainText,
                (1, 1),
                "%",
                "fn(a, (b))",
                Some((1, 10)),
                VimMode::Normal,
            ),
            (
                "motion_percent_close",
                "fn(a, (b))",
                LanguageId::PlainText,
                (1, 10),
                "%",
                "fn(a, (b))",
                Some((1, 3)),
                VimMode::Normal,
            ),
            (
                "motion_para_down",
                "a\nb\n\nc\nd",
                LanguageId::PlainText,
                (1, 1),
                "}",
                "a\nb\n\nc\nd",
                Some((3, 1)),
                VimMode::Normal,
            ),
            (
                "motion_para_up",
                "a\nb\n\nc\nd",
                LanguageId::PlainText,
                (5, 1),
                "{",
                "a\nb\n\nc\nd",
                Some((3, 1)),
                VimMode::Normal,
            ),
            // --- 4. Insert / Replace modes (i/I/a/A/o/O/R/r/s/S/x/X/J) ---
            (
                "insert_i",
                "world",
                LanguageId::PlainText,
                (1, 1),
                "ihello <Esc>",
                "hello world",
                Some((1, 6)),
                VimMode::Normal,
            ),
            (
                "insert_I",
                "  world",
                LanguageId::PlainText,
                (1, 6),
                "Ihi <Esc>",
                "  hi world",
                Some((1, 5)),
                VimMode::Normal,
            ),
            (
                "insert_a",
                "hllo",
                LanguageId::PlainText,
                (1, 1),
                "ae<Esc>",
                "hello",
                Some((1, 2)),
                VimMode::Normal,
            ),
            (
                "insert_A",
                "hello",
                LanguageId::PlainText,
                (1, 1),
                "A!<Esc>",
                "hello!",
                Some((1, 6)),
                VimMode::Normal,
            ),
            (
                "insert_o",
                "line1\nline2",
                LanguageId::PlainText,
                (1, 2),
                "omid<Esc>",
                "line1\nmid\nline2",
                Some((2, 3)),
                VimMode::Normal,
            ),
            (
                "insert_O",
                "line1\nline2",
                LanguageId::PlainText,
                (2, 2),
                "Otop<Esc>",
                "line1\ntop\nline2",
                Some((2, 3)),
                VimMode::Normal,
            ),
            (
                "insert_bs",
                "abc",
                LanguageId::PlainText,
                (1, 3),
                "a<BS>X<Esc>",
                "abX",
                Some((1, 3)),
                VimMode::Normal,
            ),
            (
                "insert_cr",
                "ab",
                LanguageId::PlainText,
                (1, 2),
                "i<CR><Esc>",
                "a\nb",
                Some((2, 1)),
                VimMode::Normal,
            ),
            (
                "replace_r",
                "hallo",
                LanguageId::PlainText,
                (1, 2),
                "re",
                "hello",
                Some((1, 2)),
                VimMode::Normal,
            ),
            (
                "replace_3r",
                "aaaaa",
                LanguageId::PlainText,
                (1, 2),
                "3rb",
                "abbba",
                Some((1, 4)),
                VimMode::Normal,
            ),
            (
                "replace_R",
                "hello world",
                LanguageId::PlainText,
                (1, 7),
                "Rrust!<Esc>",
                "hello rust!",
                Some((1, 11)),
                VimMode::Normal,
            ),
            (
                "cmd_x",
                "abcdef",
                LanguageId::PlainText,
                (1, 2),
                "x",
                "acdef",
                Some((1, 2)),
                VimMode::Normal,
            ),
            (
                "cmd_3x",
                "abcdef",
                LanguageId::PlainText,
                (1, 2),
                "3x",
                "aef",
                Some((1, 2)),
                VimMode::Normal,
            ),
            (
                "cmd_X",
                "abcdef",
                LanguageId::PlainText,
                (1, 4),
                "X",
                "abdef",
                Some((1, 3)),
                VimMode::Normal,
            ),
            (
                "cmd_2X",
                "abcdef",
                LanguageId::PlainText,
                (1, 4),
                "2X",
                "adef",
                Some((1, 2)),
                VimMode::Normal,
            ),
            (
                "cmd_s",
                "cat",
                LanguageId::PlainText,
                (1, 1),
                "sb<Esc>",
                "bat",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "cmd_2s",
                "hello",
                LanguageId::PlainText,
                (1, 1),
                "2sH<Esc>",
                "Hllo",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "cmd_S",
                "  old line\nnext",
                LanguageId::PlainText,
                (1, 5),
                "Snew<Esc>",
                "  new\nnext",
                Some((1, 5)),
                VimMode::Normal,
            ),
            (
                "cmd_J",
                "foo\n  bar",
                LanguageId::PlainText,
                (1, 1),
                "J",
                "foo bar",
                Some((1, 4)),
                VimMode::Normal,
            ),
            (
                "cmd_3J",
                "a\nb\nc\nd",
                LanguageId::PlainText,
                (1, 1),
                "3J",
                "a b c\nd",
                None,
                VimMode::Normal,
            ),
            (
                "cmd_tilde",
                "AbCd",
                LanguageId::PlainText,
                (1, 1),
                "2~",
                "aBCd",
                Some((1, 3)),
                VimMode::Normal,
            ),
            (
                "cmd_D",
                "hello world",
                LanguageId::PlainText,
                (1, 6),
                "D",
                "hello",
                Some((1, 5)),
                VimMode::Normal,
            ),
            (
                "cmd_C",
                "hello world",
                LanguageId::PlainText,
                (1, 7),
                "Cvim<Esc>",
                "hello vim",
                Some((1, 9)),
                VimMode::Normal,
            ),
            // --- 5. Line operators (dd, cc, yy, p, P, >>, <<, ==, guu, gUU, g~~) ---
            (
                "op_dd_first",
                "one\ntwo\nthree",
                LanguageId::PlainText,
                (1, 1),
                "dd",
                "two\nthree",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_dd_last",
                "one\ntwo",
                LanguageId::PlainText,
                (2, 1),
                "dd",
                "one",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_dd_only",
                "only",
                LanguageId::PlainText,
                (1, 2),
                "dd",
                "",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_2dd",
                "a\nb\nc\nd",
                LanguageId::PlainText,
                (1, 1),
                "2dd",
                "c\nd",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_3dd",
                "a\nb\nc\nd",
                LanguageId::PlainText,
                (2, 1),
                "3dd",
                "a",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_cc",
                "  alpha\nbeta",
                LanguageId::PlainText,
                (1, 4),
                "ccgamma<Esc>",
                "  gamma\nbeta",
                Some((1, 7)),
                VimMode::Normal,
            ),
            (
                "op_2cc",
                "a\nb\nc",
                LanguageId::PlainText,
                (1, 1),
                "2ccX<Esc>",
                "X\nc",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_yy_p",
                "one\ntwo",
                LanguageId::PlainText,
                (1, 1),
                "yyp",
                "one\none\ntwo",
                Some((2, 1)),
                VimMode::Normal,
            ),
            (
                "op_yy_P",
                "one\ntwo",
                LanguageId::PlainText,
                (2, 1),
                "yyP",
                "one\ntwo\ntwo",
                Some((2, 1)),
                VimMode::Normal,
            ),
            (
                "op_2yy_p",
                "a\nb\nc",
                LanguageId::PlainText,
                (1, 1),
                "2yyGp",
                "a\nb\nc\na\nb",
                Some((4, 1)),
                VimMode::Normal,
            ),
            (
                "op_yy_2p",
                "hi",
                LanguageId::PlainText,
                (1, 1),
                "yy2p",
                "hi\nhi\nhi",
                Some((2, 1)),
                VimMode::Normal,
            ),
            (
                "op_indent_line",
                "foo\nbar",
                LanguageId::PlainText,
                (1, 1),
                ">>",
                "  foo\nbar",
                Some((1, 3)),
                VimMode::Normal,
            ),
            (
                "op_2indent",
                "foo\nbar\nbaz",
                LanguageId::PlainText,
                (1, 1),
                "2>>",
                "  foo\n  bar\nbaz",
                Some((1, 3)),
                VimMode::Normal,
            ),
            (
                "op_outdent_line",
                "  foo\nbar",
                LanguageId::PlainText,
                (1, 3),
                "<<",
                "foo\nbar",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_autoindent",
                "fn a() {\nlet x = 1;\n}",
                LanguageId::Rust,
                (1, 1),
                "3==",
                "fn a() {\n  let x = 1;\n}",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_guu",
                "HeLLo",
                LanguageId::PlainText,
                (1, 1),
                "guu",
                "hello",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_gUU",
                "HeLLo",
                LanguageId::PlainText,
                (1, 1),
                "gUU",
                "HELLO",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_g_tilde_tilde",
                "HeLLo",
                LanguageId::PlainText,
                (1, 1),
                "g~~",
                "hEllO",
                Some((1, 1)),
                VimMode::Normal,
            ),
            // --- 6. Operators + Motions (dw, cw, d$, d0, df, dt, d%, dj, dG, dgg, gUw, guw) ---
            (
                "op_dw",
                "one two three",
                LanguageId::PlainText,
                (1, 1),
                "dw",
                "two three",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_2dw",
                "one two three",
                LanguageId::PlainText,
                (1, 1),
                "2dw",
                "three",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_d2w",
                "one two three",
                LanguageId::PlainText,
                (1, 1),
                "d2w",
                "three",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_2d2w",
                "a b c d e",
                LanguageId::PlainText,
                (1, 1),
                "2d2w",
                "e",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_cw",
                "one two",
                LanguageId::PlainText,
                (1, 1),
                "cwONE<Esc>",
                "ONE two",
                Some((1, 3)),
                VimMode::Normal,
            ),
            (
                "op_de",
                "one two",
                LanguageId::PlainText,
                (1, 1),
                "de",
                " two",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_db",
                "one two",
                LanguageId::PlainText,
                (1, 5),
                "db",
                "two",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_d_dollar",
                "foo bar",
                LanguageId::PlainText,
                (1, 4),
                "d$",
                "foo",
                Some((1, 3)),
                VimMode::Normal,
            ),
            (
                "op_d_0",
                "foo bar",
                LanguageId::PlainText,
                (1, 5),
                "d0",
                "bar",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_df",
                "abc_def",
                LanguageId::PlainText,
                (1, 1),
                "df_",
                "def",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_dt",
                "abc_def",
                LanguageId::PlainText,
                (1, 1),
                "dt_",
                "_def",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_cf",
                "abc_def",
                LanguageId::PlainText,
                (1, 1),
                "cf_X<Esc>",
                "Xdef",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_ct",
                "abc_def",
                LanguageId::PlainText,
                (1, 1),
                "ct_X<Esc>",
                "X_def",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_d_percent",
                "fn(a, b) + 1",
                LanguageId::PlainText,
                (1, 3),
                "d%",
                "fn + 1",
                Some((1, 3)),
                VimMode::Normal,
            ),
            (
                "op_dj",
                "a\nb\nc",
                LanguageId::PlainText,
                (1, 1),
                "dj",
                "c",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_dk",
                "a\nb\nc",
                LanguageId::PlainText,
                (3, 1),
                "dk",
                "a",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_dG",
                "a\nb\nc",
                LanguageId::PlainText,
                (2, 1),
                "dG",
                "a",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_dgg",
                "a\nb\nc",
                LanguageId::PlainText,
                (2, 1),
                "dgg",
                "c",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_gUw",
                "hello world",
                LanguageId::PlainText,
                (1, 1),
                "gUw",
                "HELLO world",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_guw",
                "HELLO world",
                LanguageId::PlainText,
                (1, 1),
                "guw",
                "hello world",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "op_yw_p",
                "foo bar",
                LanguageId::PlainText,
                (1, 1),
                "yw$p",
                "foo barfoo ",
                None,
                VimMode::Normal,
            ),
            // --- 7. Text objects (iw/aw, iW/aW, quotes, brackets, ip/ap) ---
            (
                "to_diw",
                "hello world",
                LanguageId::PlainText,
                (1, 8),
                "diw",
                "hello ",
                Some((1, 6)),
                VimMode::Normal,
            ),
            (
                "to_daw",
                "hello world foo",
                LanguageId::PlainText,
                (1, 8),
                "daw",
                "hello foo",
                Some((1, 7)),
                VimMode::Normal,
            ),
            (
                "to_ciw",
                "const alpha = 1;",
                LanguageId::TypeScript,
                (1, 9),
                "ciwbeta<Esc>",
                "const beta = 1;",
                Some((1, 10)),
                VimMode::Normal,
            ),
            (
                "to_diW",
                "foo.bar baz",
                LanguageId::PlainText,
                (1, 5),
                "diW",
                " baz",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "to_daW",
                "foo.bar baz",
                LanguageId::PlainText,
                (1, 5),
                "daW",
                "baz",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "to_ci_dquote",
                "let s = \"hello\";",
                LanguageId::Rust,
                (1, 11),
                "ci\"world<Esc>",
                "let s = \"world\";",
                Some((1, 14)),
                VimMode::Normal,
            ),
            (
                "to_da_dquote",
                "let s = \"hello\";",
                LanguageId::Rust,
                (1, 11),
                "da\"",
                "let s = ;",
                Some((1, 9)),
                VimMode::Normal,
            ),
            (
                "to_ci_squote",
                "const s = 'old';",
                LanguageId::TypeScript,
                (1, 13),
                "ci'new<Esc>",
                "const s = 'new';",
                Some((1, 14)),
                VimMode::Normal,
            ),
            (
                "to_da_squote",
                "const s = 'old';",
                LanguageId::TypeScript,
                (1, 13),
                "da'",
                "const s = ;",
                Some((1, 11)),
                VimMode::Normal,
            ),
            (
                "to_ci_backtick",
                "const t = `old`;",
                LanguageId::TypeScript,
                (1, 13),
                "ci`new<Esc>",
                "const t = `new`;",
                Some((1, 14)),
                VimMode::Normal,
            ),
            (
                "to_da_backtick",
                "const t = `old`;",
                LanguageId::TypeScript,
                (1, 13),
                "da`",
                "const t = ;",
                Some((1, 11)),
                VimMode::Normal,
            ),
            (
                "to_di_paren",
                "call(arg1, arg2)",
                LanguageId::TypeScript,
                (1, 7),
                "di(",
                "call()",
                Some((1, 6)),
                VimMode::Normal,
            ),
            (
                "to_da_paren",
                "call(arg1, arg2)",
                LanguageId::TypeScript,
                (1, 7),
                "da(",
                "call",
                Some((1, 4)),
                VimMode::Normal,
            ),
            (
                "to_ci_paren_b",
                "fn(old)",
                LanguageId::TypeScript,
                (1, 5),
                "cibnew<Esc>",
                "fn(new)",
                Some((1, 6)),
                VimMode::Normal,
            ),
            (
                "to_di_bracket",
                "arr[1 + 2]",
                LanguageId::TypeScript,
                (1, 6),
                "di[",
                "arr[]",
                Some((1, 5)),
                VimMode::Normal,
            ),
            (
                "to_da_bracket",
                "arr[1 + 2]",
                LanguageId::TypeScript,
                (1, 6),
                "da[",
                "arr",
                Some((1, 3)),
                VimMode::Normal,
            ),
            (
                "to_di_brace",
                "if (x) { foo(); }",
                LanguageId::TypeScript,
                (1, 12),
                "di{",
                "if (x) {}",
                Some((1, 9)),
                VimMode::Normal,
            ),
            (
                "to_da_brace",
                "if (x) { foo(); }",
                LanguageId::TypeScript,
                (1, 12),
                "da{",
                "if (x) ",
                Some((1, 7)),
                VimMode::Normal,
            ),
            (
                "to_ci_angle",
                "Vec<String>",
                LanguageId::Rust,
                (1, 6),
                "ci<lt>u32<Esc>",
                "Vec<u32>",
                Some((1, 7)),
                VimMode::Normal,
            ),
            (
                "to_da_angle",
                "Vec<String>",
                LanguageId::Rust,
                (1, 6),
                "da<lt>",
                "Vec",
                Some((1, 3)),
                VimMode::Normal,
            ),
            (
                "to_dip",
                "p1a\np1b\n\np2a\np2b",
                LanguageId::PlainText,
                (1, 1),
                "dip",
                "\np2a\np2b",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "to_dap",
                "p1a\np1b\n\np2a\np2b",
                LanguageId::PlainText,
                (1, 1),
                "dap",
                "p2a\np2b",
                Some((1, 1)),
                VimMode::Normal,
            ),
            // --- 8. Tree-sitter Text Objects (if/af, ic/ac, ia/aa) ---
            (
                "ts_daf_ts",
                "const x = 1;\nfunction foo(a: number) {\n  return a + 1;\n}\nconst y = 2;",
                LanguageId::TypeScript,
                (3, 5),
                "daf",
                "const x = 1;\n\nconst y = 2;",
                None,
                VimMode::Normal,
            ),
            (
                "ts_dif_ts",
                "function foo() {\n  const a = 1;\n  return a;\n}",
                LanguageId::TypeScript,
                (2, 5),
                "dif",
                "function foo() {\n}",
                None,
                VimMode::Normal,
            ),
            (
                "ts_daf_rust",
                "fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\nfn main() {}",
                LanguageId::Rust,
                (2, 5),
                "daf",
                "\nfn main() {}",
                None,
                VimMode::Normal,
            ),
            (
                "ts_dac_ts",
                "class Box {\n  value = 1;\n}\nconst x = 2;",
                LanguageId::TypeScript,
                (2, 4),
                "dac",
                "\nconst x = 2;",
                None,
                VimMode::Normal,
            ),
            (
                "ts_dic_ts",
                "class Box {\n  value = 1;\n}",
                LanguageId::TypeScript,
                (2, 4),
                "dic",
                "class Box {\n}",
                None,
                VimMode::Normal,
            ),
            (
                "ts_dac_rust",
                "struct Point {\n    x: i32,\n}\nconst Z: i32 = 0;",
                LanguageId::Rust,
                (2, 5),
                "dac",
                "\nconst Z: i32 = 0;",
                None,
                VimMode::Normal,
            ),
            (
                "ts_dia_ts",
                "function sum(alpha: number, beta: number) {}",
                LanguageId::TypeScript,
                (1, 16),
                "dia",
                "function sum(, beta: number) {}",
                None,
                VimMode::Normal,
            ),
            (
                "ts_daa_ts",
                "function sum(alpha: number, beta: number) {}",
                LanguageId::TypeScript,
                (1, 16),
                "daa",
                "function sum(beta: number) {}",
                None,
                VimMode::Normal,
            ),
            (
                "ts_cia_rust",
                "fn f(first: i32, second: i32) {}",
                LanguageId::Rust,
                (1, 20),
                "ciax: u64<Esc>",
                "fn f(first: i32, x: u64) {}",
                None,
                VimMode::Normal,
            ),
            // --- 9. Visual, Visual-Line, Visual-Block modes ---
            (
                "vis_char_d",
                "hello world",
                LanguageId::PlainText,
                (1, 1),
                "v4ld",
                " world",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "vis_char_c",
                "hello world",
                LanguageId::PlainText,
                (1, 7),
                "v4lcV<Esc>",
                "hello V",
                Some((1, 7)),
                VimMode::Normal,
            ),
            (
                "vis_char_y_p",
                "abc def",
                LanguageId::PlainText,
                (1, 1),
                "v2ly$p",
                "abc defabc",
                None,
                VimMode::Normal,
            ),
            (
                "vis_char_upper",
                "hello world",
                LanguageId::PlainText,
                (1, 1),
                "v4lU",
                "HELLO world",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "vis_char_lower",
                "HELLO world",
                LanguageId::PlainText,
                (1, 1),
                "v4lu",
                "hello world",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "vis_char_toggle",
                "HeLLo",
                LanguageId::PlainText,
                (1, 1),
                "v4l~",
                "hEllO",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "vis_char_o",
                "abcdef",
                LanguageId::PlainText,
                (1, 3),
                "v2lohd",
                "af",
                Some((1, 2)),
                VimMode::Normal,
            ),
            (
                "vis_char_textobj",
                "foo (bar) baz",
                LanguageId::PlainText,
                (1, 7),
                "vi(d",
                "foo () baz",
                Some((1, 6)),
                VimMode::Normal,
            ),
            (
                "vis_line_d",
                "a\nb\nc\nd",
                LanguageId::PlainText,
                (2, 1),
                "Vjd",
                "a\nd",
                Some((2, 1)),
                VimMode::Normal,
            ),
            (
                "vis_line_y_p",
                "a\nb\nc",
                LanguageId::PlainText,
                (1, 1),
                "VjyGp",
                "a\nb\nc\na\nb",
                None,
                VimMode::Normal,
            ),
            (
                "vis_line_indent",
                "a\nb\nc",
                LanguageId::PlainText,
                (1, 1),
                "Vj>",
                "  a\n  b\nc",
                None,
                VimMode::Normal,
            ),
            (
                "vis_line_esc",
                "a\nb",
                LanguageId::PlainText,
                (1, 1),
                "V<Esc>",
                "a\nb",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "vis_block_d",
                "1234\nabcd\nwxyz",
                LanguageId::PlainText,
                (1, 2),
                "<C-v>2jld",
                "14\nad\nwz",
                Some((1, 2)),
                VimMode::Normal,
            ),
            (
                "vis_block_I",
                "one\ntwo\nthree",
                LanguageId::PlainText,
                (1, 1),
                "<C-v>2jI// <Esc>",
                "// one\n// two\n// three",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "vis_block_A",
                "one\ntwo\nthree",
                LanguageId::PlainText,
                (1, 3),
                "<C-v>2jA;<Esc>",
                "one;\ntwo;\nthr;ee",
                Some((1, 3)),
                VimMode::Normal,
            ),
            (
                "vis_block_upper",
                "abc\ndef",
                LanguageId::PlainText,
                (1, 1),
                "<C-v>jlU",
                "ABc\nDEf",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "vis_block_c",
                "foo1\nfoo2",
                LanguageId::PlainText,
                (1, 1),
                "<C-v>j2lcbar<Esc>",
                "bar1\nbar2",
                Some((1, 1)),
                VimMode::Normal,
            ),
            // --- 10. Registers (", a-z, A-Z, 0, _, +) ---
            (
                "reg_named_y_p",
                "one\ntwo",
                LanguageId::PlainText,
                (1, 1),
                "\"ayyj\"ap",
                "one\ntwo\none",
                None,
                VimMode::Normal,
            ),
            (
                "reg_named_append",
                "one\ntwo",
                LanguageId::PlainText,
                (1, 1),
                "\"ayej\"Aye$\"ap",
                "one\ntwoonetwo",
                None,
                VimMode::Normal,
            ),
            (
                "reg_blackhole",
                "one\ntwo\nthree",
                LanguageId::PlainText,
                (1, 1),
                "yyj\"_ddp",
                "one\nthree\none",
                None,
                VimMode::Normal,
            ),
            (
                "reg_yank_0",
                "one\ntwo\nthree",
                LanguageId::PlainText,
                (1, 1),
                "yyjdd\"0p",
                "one\nthree\none",
                None,
                VimMode::Normal,
            ),
            (
                "reg_named_d_p",
                "alpha beta",
                LanguageId::PlainText,
                (1, 1),
                "\"bdw$\"bp",
                "betaalpha ",
                None,
                VimMode::Normal,
            ),
            // --- 11. Dot-repeat (.) ---
            (
                "dot_dd",
                "a\nb\nc\nd",
                LanguageId::PlainText,
                (1, 1),
                "dd.",
                "c\nd",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "dot_dd_with_count",
                "a\nb\nc\nd\ne",
                LanguageId::PlainText,
                (1, 1),
                "dd2.",
                "d\ne",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "dot_ciw",
                "foo bar baz",
                LanguageId::PlainText,
                (1, 1),
                "ciwX<Esc>w.",
                "X X baz",
                None,
                VimMode::Normal,
            ),
            (
                "dot_x",
                "abcdef",
                LanguageId::PlainText,
                (1, 1),
                "x..",
                "def",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "dot_r",
                "aaaa",
                LanguageId::PlainText,
                (1, 1),
                "rbl.",
                "bbaa",
                Some((1, 2)),
                VimMode::Normal,
            ),
            (
                "dot_insert",
                "one\ntwo",
                LanguageId::PlainText,
                (1, 1),
                "A;<Esc>j.",
                "one;\ntwo;",
                None,
                VimMode::Normal,
            ),
            (
                "dot_indent",
                "a\nb",
                LanguageId::PlainText,
                (1, 1),
                ">>j.",
                "  a\n  b",
                None,
                VimMode::Normal,
            ),
            // --- 12. Undo grouping (u & Ctrl+r) ---
            (
                "undo_insert_session_atomic",
                "hello",
                LanguageId::PlainText,
                (1, 5),
                "a world!<Esc>u",
                "hello",
                Some((1, 5)),
                VimMode::Normal,
            ),
            (
                "redo_insert_session_atomic",
                "hello",
                LanguageId::PlainText,
                (1, 5),
                "a world!<Esc>u<C-r>",
                "hello world!",
                None,
                VimMode::Normal,
            ),
            (
                "undo_ciw_atomic",
                "const oldName = 1;",
                LanguageId::TypeScript,
                (1, 8),
                "ciwnewName<Esc>u",
                "const oldName = 1;",
                None,
                VimMode::Normal,
            ),
            (
                "redo_ciw_atomic",
                "const oldName = 1;",
                LanguageId::TypeScript,
                (1, 8),
                "ciwnewName<Esc>u<C-r>",
                "const newName = 1;",
                None,
                VimMode::Normal,
            ),
            (
                "undo_2u",
                "a\nb\nc",
                LanguageId::PlainText,
                (1, 1),
                "dddd2u",
                "a\nb\nc",
                None,
                VimMode::Normal,
            ),
            (
                "undo_block_insert_atomic",
                "a\nb\nc",
                LanguageId::PlainText,
                (1, 1),
                "<C-v>2jI- <Esc>u",
                "a\nb\nc",
                None,
                VimMode::Normal,
            ),
            // --- 13. Marks (m, `, ', d'a) ---
            (
                "mark_jump_exact",
                "hello\n  world",
                LanguageId::PlainText,
                (2, 5),
                "magg`a",
                "hello\n  world",
                Some((2, 5)),
                VimMode::Normal,
            ),
            (
                "mark_jump_line",
                "hello\n  world",
                LanguageId::PlainText,
                (2, 6),
                "magg'a",
                "hello\n  world",
                Some((2, 3)),
                VimMode::Normal,
            ),
            (
                "mark_delete_to_mark",
                "a\nb\nc\nd",
                LanguageId::PlainText,
                (3, 1),
                "maggd'a",
                "d",
                Some((1, 1)),
                VimMode::Normal,
            ),
            // --- 14. Macros (q, @, @@, count@) ---
            (
                "macro_record_play",
                "a\nb\nc",
                LanguageId::PlainText,
                (1, 1),
                "qaA;<Esc>jq@a@@",
                "a;\nb;\nc;",
                None,
                VimMode::Normal,
            ),
            (
                "macro_count_play",
                "1\n2\n3\n4",
                LanguageId::PlainText,
                (1, 1),
                "qbI- <Esc>jq3@b",
                "- 1\n- 2\n- 3\n- 4",
                None,
                VimMode::Normal,
            ),
            // --- 15. Search (/, ?, n, N, *, #, :noh) ---
            (
                "search_fwd",
                "foo bar foo baz",
                LanguageId::PlainText,
                (1, 1),
                "/bar<CR>",
                "foo bar foo baz",
                Some((1, 5)),
                VimMode::Normal,
            ),
            (
                "search_fwd_n",
                "foo bar foo baz",
                LanguageId::PlainText,
                (1, 1),
                "/foo<CR>n",
                "foo bar foo baz",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "search_bwd",
                "foo bar foo baz",
                LanguageId::PlainText,
                (1, 15),
                "?foo<CR>",
                "foo bar foo baz",
                Some((1, 9)),
                VimMode::Normal,
            ),
            (
                "search_bwd_N",
                "foo bar foo baz",
                LanguageId::PlainText,
                (1, 15),
                "?foo<CR>n",
                "foo bar foo baz",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "search_star",
                "cat dog cat bird",
                LanguageId::PlainText,
                (1, 1),
                "*",
                "cat dog cat bird",
                Some((1, 9)),
                VimMode::Normal,
            ),
            (
                "search_hash",
                "cat dog cat bird",
                LanguageId::PlainText,
                (1, 9),
                "#",
                "cat dog cat bird",
                Some((1, 1)),
                VimMode::Normal,
            ),
            (
                "search_noh",
                "foo bar foo",
                LanguageId::PlainText,
                (1, 1),
                "/foo<CR>:noh<CR>",
                "foo bar foo",
                Some((1, 9)),
                VimMode::Normal,
            ),
            // --- 16. Ex commands (:<line>, :s, :%s, :'<,'>s, :set ts=, :set et/noet) ---
            (
                "ex_goto_line",
                "1\n2\n3\n4",
                LanguageId::PlainText,
                (1, 1),
                ":3<CR>",
                "1\n2\n3\n4",
                Some((3, 1)),
                VimMode::Normal,
            ),
            (
                "ex_sub_single",
                "foo foo\nfoo",
                LanguageId::PlainText,
                (1, 1),
                ":s/foo/bar/<CR>",
                "bar foo\nfoo",
                None,
                VimMode::Normal,
            ),
            (
                "ex_sub_global_line",
                "foo foo\nfoo",
                LanguageId::PlainText,
                (1, 1),
                ":s/foo/bar/g<CR>",
                "bar bar\nfoo",
                None,
                VimMode::Normal,
            ),
            (
                "ex_sub_percent_global",
                "foo foo\nfoo baz",
                LanguageId::PlainText,
                (1, 1),
                ":%s/foo/bar/g<CR>",
                "bar bar\nbar baz",
                None,
                VimMode::Normal,
            ),
            (
                "ex_sub_case_insensitive",
                "Foo FOO",
                LanguageId::PlainText,
                (1, 1),
                ":s/foo/x/gi<CR>",
                "x x",
                None,
                VimMode::Normal,
            ),
            (
                "ex_sub_visual_range",
                "a\na\na",
                LanguageId::PlainText,
                (1, 1),
                "Vj:s/a/b/g<CR>",
                "b\nb\na",
                None,
                VimMode::Normal,
            ),
            (
                "ex_ctrl_a_inc",
                "val = 41",
                LanguageId::PlainText,
                (1, 1),
                "<C-a>",
                "val = 42",
                None,
                VimMode::Normal,
            ),
            (
                "ex_ctrl_x_dec",
                "val = 10",
                LanguageId::PlainText,
                (1, 1),
                "3<C-x>",
                "val = 7",
                None,
                VimMode::Normal,
            ),
            (
                "ex_ctrl_d",
                "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12",
                LanguageId::PlainText,
                (1, 1),
                "<C-d>",
                "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12",
                Some((11, 1)),
                VimMode::Normal,
            ),
            (
                "ex_ctrl_u",
                "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12",
                LanguageId::PlainText,
                (12, 1),
                "<C-u>",
                "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12",
                Some((2, 1)),
                VimMode::Normal,
            ),
        ];

        assert!(
            cases.len() >= 150,
            "Prompt 022 requires at least 150 Vim table-driven test cases, found {}",
            cases.len()
        );

        for (name, initial, lang, start_pos, keys, expected_text, expected_caret, expected_mode) in
            cases
        {
            let (session, _, _) = run_vim(initial, lang, start_pos, keys);
            assert_eq!(
                session.document().text(),
                expected_text,
                "case `{name}` text mismatch for keys `{keys}`"
            );
            if let Some((exp_line, exp_col)) = expected_caret {
                let caret = session.primary_caret().head;
                assert_eq!(
                    (caret.line, caret.column),
                    (exp_line, exp_col),
                    "case `{name}` caret mismatch for keys `{keys}`"
                );
            }
            assert_eq!(
                session.vim.mode, expected_mode,
                "case `{name}` mode mismatch for keys `{keys}`"
            );
        }
    }

    #[test]
    fn ex_host_actions_and_system_clipboard_register() {
        let (_, act_w, _) = run_vim("a", LanguageId::PlainText, (1, 1), ":w<CR>");
        assert_eq!(act_w, Some(VimHostAction::Save));

        let (_, act_q, _) = run_vim("a", LanguageId::PlainText, (1, 1), ":q<CR>");
        assert_eq!(act_q, Some(VimHostAction::Close));

        let (_, act_wq, _) = run_vim("a", LanguageId::PlainText, (1, 1), ":wq<CR>");
        assert_eq!(act_wq, Some(VimHostAction::SaveAndClose));

        let (_, act_qbang, _) = run_vim("a", LanguageId::PlainText, (1, 1), ":q!<CR>");
        assert_eq!(act_qbang, Some(VimHostAction::ForceClose));

        let (_, act_nu, _) = run_vim("a", LanguageId::PlainText, (1, 1), ":set nu<CR>");
        assert_eq!(
            act_nu,
            Some(VimHostAction::SetLineNumbers {
                enabled: true,
                relative: false
            })
        );

        let (_, act_nonu, _) = run_vim("a", LanguageId::PlainText, (1, 1), ":set nonu<CR>");
        assert_eq!(
            act_nonu,
            Some(VimHostAction::SetLineNumbers {
                enabled: false,
                relative: false
            })
        );

        let (_, act_wrap, _) = run_vim("a", LanguageId::PlainText, (1, 1), ":set wrap<CR>");
        assert_eq!(act_wrap, Some(VimHostAction::SetWordWrap { enabled: true }));

        let (_, act_nowrap, _) = run_vim("a", LanguageId::PlainText, (1, 1), ":set nowrap<CR>");
        assert_eq!(
            act_nowrap,
            Some(VimHostAction::SetWordWrap { enabled: false })
        );

        let (s_ts, act_ts, _) = run_vim("a", LanguageId::PlainText, (1, 1), ":set ts=8<CR>");
        assert_eq!(act_ts, Some(VimHostAction::SetTabSize { tab_size: 8 }));
        assert_eq!(s_ts.tab_size(), 8);

        let (_, _, clip) = run_vim("hello world", LanguageId::PlainText, (1, 1), "\"+yiw");
        assert_eq!(clip.as_deref(), Some("hello"));
    }
}
