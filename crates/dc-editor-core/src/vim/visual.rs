use super::*;

pub(super) fn handle_visual_key(
    session: &mut EditorSession,
    input: &VimKeyInput,
) -> VimStepOutcome {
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

pub(super) fn exit_visual_mode(session: &mut EditorSession) {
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

pub(super) fn sync_visual_selection(session: &mut EditorSession) {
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

pub(super) fn apply_visual_operator(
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

pub(super) fn apply_visual_block_operator(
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
