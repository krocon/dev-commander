use super::*;

pub(super) fn handle_normal_key(
    session: &mut EditorSession,
    input: &VimKeyInput,
) -> VimStepOutcome {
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

pub(super) fn handle_normal_ctrl_key(
    session: &mut EditorSession,
    input: &VimKeyInput,
) -> VimStepOutcome {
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
