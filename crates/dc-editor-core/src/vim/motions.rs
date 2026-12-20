use super::*;

pub(super) fn apply_find_motion(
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
pub(super) fn resolve_motion(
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

pub(super) fn find_matching_bracket_for_vim(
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
pub(super) fn vim_char_class(ch: char, big_word: bool) -> u8 {
    if ch.is_whitespace() {
        0
    } else if big_word || ch.is_alphanumeric() || ch == '_' {
        1
    } else {
        2
    }
}

pub(super) fn move_word_forward(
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

pub(super) fn move_word_backward(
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

pub(super) fn move_word_end_forward(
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

pub(super) fn move_word_end_backward(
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
pub(super) fn resolve_text_object(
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

pub(super) fn resolve_word_text_object(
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

pub(super) fn resolve_quote_text_object(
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

pub(super) fn resolve_delim_text_object(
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

pub(super) fn resolve_paragraph_text_object(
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
