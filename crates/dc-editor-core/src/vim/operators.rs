use super::*;

pub(super) fn apply_line_operator(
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

pub(super) fn apply_operator_between(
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

pub(super) fn apply_operator_char_range(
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

pub(super) fn apply_put(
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
