use super::*;

pub(super) fn start_operator(
    session: &mut EditorSession,
    op: VimOperator,
    key_str: &str,
) -> VimStepOutcome {
    session.vim.pending_operator = Some(op);
    session.vim.pending_keys_display.push_str(key_str);
    VimStepOutcome {
        handled: true,
        ..Default::default()
    }
}

pub(super) fn handle_operator_pending_key(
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

pub(super) fn handle_pending_target(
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
