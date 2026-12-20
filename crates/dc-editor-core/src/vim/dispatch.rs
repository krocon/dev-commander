use super::*;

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

pub(super) fn execute_vim_key_inner(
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

pub(super) fn begin_change_recording(session: &mut EditorSession, seed_keys: Vec<VimKeyInput>) {
    if !session.vim.replaying_dot {
        session.vim.recording_change = true;
        session.vim.current_change_keys = seed_keys;
    }
}

pub(super) fn enter_insert_mode(session: &mut EditorSession) {
    session.document_mut().begin_undo_group();
    session.vim.mode = VimMode::Insert;
    session.vim.clear_pending();
    session.vim.visual_anchor = None;
}

pub(super) fn exit_insert_mode(session: &mut EditorSession) {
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

pub(super) fn clamp_normal_caret(session: &mut EditorSession) {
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

pub(super) fn handle_insert_key(
    session: &mut EditorSession,
    input: &VimKeyInput,
) -> VimStepOutcome {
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

pub(super) fn handle_replace_key(
    session: &mut EditorSession,
    input: &VimKeyInput,
) -> VimStepOutcome {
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

pub(super) fn handle_command_line_key(
    session: &mut EditorSession,
    input: &VimKeyInput,
) -> VimStepOutcome {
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
