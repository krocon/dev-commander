use super::*;

// --- Internal helpers ---

pub(super) fn collapse_carets_after_deltas(
    session: &mut EditorSession,
    deltas: &[(usize, usize, usize)],
) {
    if deltas.is_empty() {
        return;
    }
    let mut shift: isize = 0;
    let mut next_carets = Vec::with_capacity(deltas.len());
    for &(from, to, inserted) in deltas {
        let new_start = (from as isize + shift).max(0) as usize;
        let caret_char = (new_start + inserted).min(session.document.len_chars());
        next_carets.push(Caret::at(session.document.char_to_pos(caret_char)));
        shift += inserted as isize - (to.saturating_sub(from)) as isize;
    }
    session.carets = next_carets;
    session.normalize_carets();
}

pub(super) fn target_line_span_for_bulk(session: &EditorSession) -> (usize, usize) {
    let selected = session.selected_line_indices();
    let has_multi_line_selection =
        selected.len() > 1 || session.carets.iter().any(|c| !c.is_empty());
    if has_multi_line_selection && !selected.is_empty() {
        (selected[0], selected[selected.len() - 1])
    } else {
        (0, session.line_count().saturating_sub(1))
    }
}

pub(super) fn group_contiguous_runs(indices: &[usize]) -> Vec<(usize, usize)> {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for &idx in indices {
        if let Some(last) = runs.last_mut()
            && idx <= last.1 + 1
        {
            last.1 = last.1.max(idx);
            continue;
        }
        runs.push((idx, idx));
    }
    runs
}

pub(super) fn shift_caret_lines_for_move(
    caret: Caret,
    moved_runs: &[(usize, usize)],
    delta: isize,
    session: &EditorSession,
) -> Caret {
    let anchor_line = shift_line_if_in_runs(caret.anchor.line, moved_runs, delta);
    let head_line = shift_line_if_in_runs(caret.head.line, moved_runs, delta);
    let (anchor, _) = session.clamp_position(EditorPosition::new(anchor_line, caret.anchor.column));
    let (head, virtual_col) =
        session.clamp_position(EditorPosition::new(head_line, caret.head.column));
    Caret {
        anchor,
        head,
        virtual_col,
    }
}

pub(super) fn shift_line_if_in_runs(
    line_1: usize,
    moved_runs: &[(usize, usize)],
    delta: isize,
) -> usize {
    let idx = line_1.saturating_sub(1);
    if moved_runs
        .iter()
        .any(|&(first, last)| idx >= first && idx <= last)
    {
        (line_1 as isize + delta).max(1) as usize
    } else {
        line_1
    }
}

pub(super) fn lines_inserted_before_run(
    line_idx: usize,
    runs: &[(usize, usize)],
    include_self: bool,
) -> usize {
    let mut total = 0_usize;
    for &(first, last) in runs {
        let height = last - first + 1;
        if line_idx > last || (include_self && line_idx >= first && line_idx <= last) {
            total += height;
        }
    }
    total
}

pub(super) fn leading_indent(line: &str) -> String {
    line.chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

pub(super) fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '$'
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CharClass {
    Whitespace,
    Word,
    Punct,
}

pub(super) fn classify_char(ch: char) -> CharClass {
    if ch.is_whitespace() {
        CharClass::Whitespace
    } else if is_word_char(ch) {
        CharClass::Word
    } else {
        CharClass::Punct
    }
}

pub(super) fn word_char_range_at(doc: &Document, pos: EditorPosition) -> (usize, usize) {
    let line_idx = pos
        .line
        .saturating_sub(1)
        .min(doc.line_count().saturating_sub(1));
    let line = doc.line_text(line_idx);
    let chars: Vec<char> = line.chars().collect();
    let (line_start, _) = doc.line_char_range(line_idx);
    if chars.is_empty() {
        return (line_start, line_start);
    }
    let mut pivot = pos.column.saturating_sub(1).min(chars.len());
    if pivot == chars.len() || !is_word_char(chars[pivot]) {
        if pivot > 0 && is_word_char(chars[pivot - 1]) {
            pivot -= 1;
        } else {
            return (line_start + pivot, line_start + pivot);
        }
    }
    let mut start = pivot;
    while start > 0 && is_word_char(chars[start - 1]) {
        start -= 1;
    }
    let mut end = pivot + 1;
    while end < chars.len() && is_word_char(chars[end]) {
        end += 1;
    }
    (line_start + start, line_start + end)
}

pub(super) fn find_all_char_ranges(doc: &Document, needle: &str) -> Vec<(usize, usize)> {
    if needle.is_empty() {
        return Vec::new();
    }
    let full = doc.text();
    let needle_chars = needle.chars().count();
    let mut out = Vec::new();
    for (byte_idx, _) in full.match_indices(needle) {
        let start_char = doc.rope().byte_to_char(byte_idx);
        out.push((start_char, start_char + needle_chars));
    }
    out
}

pub(super) fn compute_moved_position(
    doc: &Document,
    pos: EditorPosition,
    dir: MoveDirection,
    granularity: MoveGranularity,
) -> EditorPosition {
    let line_count = doc.line_count();
    let line = pos.line.clamp(1, line_count);
    let line_idx = line - 1;
    let line_len = doc.line_len_chars(line_idx);
    let col = pos.column.clamp(1, line_len + 1);

    // Document boundaries override direction/granularity cleanly.
    if dir == MoveDirection::DocStart
        || (granularity == MoveGranularity::Document
            && matches!(dir, MoveDirection::Left | MoveDirection::Up))
    {
        return EditorPosition::new(1, 1);
    }
    if dir == MoveDirection::DocEnd
        || (granularity == MoveGranularity::Document
            && matches!(dir, MoveDirection::Right | MoveDirection::Down))
    {
        let last_len = doc.line_len_chars(line_count - 1);
        return EditorPosition::new(line_count, last_len + 1);
    }

    // Smart Home / Line Start (bounded prefix scan — O(log N) on 50 MB single lines)
    if dir == MoveDirection::LineStart
        || (granularity == MoveGranularity::Line && dir == MoveDirection::Left)
    {
        let prefix = doc.line_prefix_chars(line_idx, 256);
        let first_non_ws = prefix
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .count()
            + 1;
        let target_col = if first_non_ws > 1 && first_non_ws <= line_len && col != first_non_ws {
            first_non_ws
        } else {
            1
        };
        return EditorPosition::new(line, target_col);
    }

    // Line End
    if dir == MoveDirection::LineEnd
        || (granularity == MoveGranularity::Line && dir == MoveDirection::Right)
    {
        return EditorPosition::new(line, line_len + 1);
    }

    // Vertical moves never need the current line's string at all.
    match dir {
        MoveDirection::Up => {
            return if line > 1 {
                let prev_len = doc.line_len_chars(line_idx - 1);
                EditorPosition::new(line - 1, col.min(prev_len + 1))
            } else {
                EditorPosition::new(1, col)
            };
        }
        MoveDirection::Down => {
            return if line < line_count {
                let next_len = doc.line_len_chars(line_idx + 1);
                EditorPosition::new(line + 1, col.min(next_len + 1))
            } else {
                EditorPosition::new(line, col)
            };
        }
        _ => {}
    }

    // Local bounded window around `col` so ultra-long single lines (50 MB) stay O(log N).
    const WINDOW_RADIUS: usize = 512;
    let col0 = col.saturating_sub(1);
    let win_start = col0.saturating_sub(WINDOW_RADIUS);
    let win_end = col0.saturating_add(WINDOW_RADIUS).min(line_len);
    let line_slice = doc.rope().line(line_idx);
    let win_text = if win_start < win_end {
        line_slice.slice(win_start..win_end).to_string()
    } else {
        String::new()
    };
    let rel_col = col0.saturating_sub(win_start) + 1;

    match dir {
        MoveDirection::Left => match granularity {
            MoveGranularity::Char => {
                if col > 1 {
                    let prev_rel = prev_grapheme_col(&win_text, rel_col);
                    EditorPosition::new(line, win_start + prev_rel)
                } else if line > 1 {
                    let prev_len = doc.line_len_chars(line_idx - 1);
                    EditorPosition::new(line - 1, prev_len + 1)
                } else {
                    EditorPosition::new(1, 1)
                }
            }
            MoveGranularity::Word => {
                if col == 1 {
                    if line > 1 {
                        let prev_len = doc.line_len_chars(line_idx - 1);
                        EditorPosition::new(line - 1, prev_len + 1)
                    } else {
                        EditorPosition::new(1, 1)
                    }
                } else {
                    let chars: Vec<char> = win_text.chars().collect();
                    let next_idx = prev_word_boundary(&chars, rel_col.saturating_sub(1));
                    EditorPosition::new(line, win_start + next_idx + 1)
                }
            }
            MoveGranularity::Subword => {
                if col == 1 {
                    if line > 1 {
                        let prev_len = doc.line_len_chars(line_idx - 1);
                        EditorPosition::new(line - 1, prev_len + 1)
                    } else {
                        EditorPosition::new(1, 1)
                    }
                } else {
                    let chars: Vec<char> = win_text.chars().collect();
                    let next_idx = prev_subword_boundary(&chars, rel_col.saturating_sub(1));
                    EditorPosition::new(line, win_start + next_idx + 1)
                }
            }
            MoveGranularity::Line | MoveGranularity::Document => EditorPosition::new(line, 1),
        },
        MoveDirection::Right => match granularity {
            MoveGranularity::Char => {
                if col <= line_len {
                    let next_rel = next_grapheme_col(&win_text, rel_col);
                    EditorPosition::new(line, (win_start + next_rel).min(line_len + 1))
                } else if line < line_count {
                    EditorPosition::new(line + 1, 1)
                } else {
                    EditorPosition::new(line, line_len + 1)
                }
            }
            MoveGranularity::Word => {
                if col > line_len {
                    if line < line_count {
                        EditorPosition::new(line + 1, 1)
                    } else {
                        EditorPosition::new(line, line_len + 1)
                    }
                } else {
                    let chars: Vec<char> = win_text.chars().collect();
                    let next_idx = next_word_boundary(&chars, rel_col.saturating_sub(1));
                    EditorPosition::new(line, (win_start + next_idx + 1).min(line_len + 1))
                }
            }
            MoveGranularity::Subword => {
                if col > line_len {
                    if line < line_count {
                        EditorPosition::new(line + 1, 1)
                    } else {
                        EditorPosition::new(line, line_len + 1)
                    }
                } else {
                    let chars: Vec<char> = win_text.chars().collect();
                    let next_idx = next_subword_boundary(&chars, rel_col.saturating_sub(1));
                    EditorPosition::new(line, (win_start + next_idx + 1).min(line_len + 1))
                }
            }
            MoveGranularity::Line | MoveGranularity::Document => {
                EditorPosition::new(line, line_len + 1)
            }
        },
        MoveDirection::Up
        | MoveDirection::Down
        | MoveDirection::LineStart
        | MoveDirection::LineEnd
        | MoveDirection::DocStart
        | MoveDirection::DocEnd => pos,
    }
}

pub(super) fn prev_word_boundary(chars: &[char], mut idx: usize) -> usize {
    idx = idx.min(chars.len());
    while idx > 0 && chars[idx - 1].is_whitespace() {
        idx -= 1;
    }
    if idx == 0 {
        return 0;
    }
    let cls = classify_char(chars[idx - 1]);
    while idx > 0 && classify_char(chars[idx - 1]) == cls {
        idx -= 1;
    }
    idx
}

pub(super) fn next_word_boundary(chars: &[char], mut idx: usize) -> usize {
    let len = chars.len();
    idx = idx.min(len);
    while idx < len && chars[idx].is_whitespace() {
        idx += 1;
    }
    if idx >= len {
        return len;
    }
    let cls = classify_char(chars[idx]);
    while idx < len && classify_char(chars[idx]) == cls {
        idx += 1;
    }
    idx
}

/// Splits a contiguous word run `chars[start..end]` into CamelHumps / snake_case subword ranges.
pub(super) fn split_subword_ranges(
    chars: &[char],
    start: usize,
    end: usize,
) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut cur_start: Option<usize> = None;

    for i in start..end {
        let ch = chars[i];
        if ch == '_' || ch == '$' {
            if let Some(s) = cur_start.take() {
                ranges.push((s, i));
            }
            continue;
        }

        if let Some(s) = cur_start {
            let prev = chars[i - 1];
            let next = if i + 1 < end {
                Some(chars[i + 1])
            } else {
                None
            };
            let split_here = (prev.is_lowercase() && ch.is_uppercase())
                || (prev.is_uppercase()
                    && ch.is_uppercase()
                    && next.is_some_and(char::is_lowercase))
                || (prev.is_alphabetic() != ch.is_alphabetic());
            if split_here {
                ranges.push((s, i));
                cur_start = Some(i);
            }
        } else {
            cur_start = Some(i);
        }
    }

    if let Some(s) = cur_start {
        ranges.push((s, end));
    }

    if ranges.is_empty() && start < end {
        ranges.push((start, end));
    }
    ranges
}

pub(super) fn prev_subword_boundary(chars: &[char], mut idx: usize) -> usize {
    idx = idx.min(chars.len());
    while idx > 0 && chars[idx - 1].is_whitespace() {
        idx -= 1;
    }
    if idx == 0 {
        return 0;
    }
    let cls = classify_char(chars[idx - 1]);
    if cls != CharClass::Word {
        while idx > 0 && classify_char(chars[idx - 1]) == cls {
            idx -= 1;
        }
        return idx;
    }

    // Find full enclosing word run `[run_start, run_end)`.
    let mut run_start = idx;
    while run_start > 0 && classify_char(chars[run_start - 1]) == CharClass::Word {
        run_start -= 1;
    }
    let mut run_end = idx;
    while run_end < chars.len() && classify_char(chars[run_end]) == CharClass::Word {
        run_end += 1;
    }

    let subwords = split_subword_ranges(chars, run_start, run_end);
    for &(s, _) in subwords.iter().rev() {
        if s < idx {
            return s;
        }
    }
    run_start
}

pub(super) fn next_subword_boundary(chars: &[char], mut idx: usize) -> usize {
    let len = chars.len();
    idx = idx.min(len);
    while idx < len && chars[idx].is_whitespace() {
        idx += 1;
    }
    if idx >= len {
        return len;
    }
    let cls = classify_char(chars[idx]);
    if cls != CharClass::Word {
        while idx < len && classify_char(chars[idx]) == cls {
            idx += 1;
        }
        return idx;
    }

    let mut run_start = idx;
    while run_start > 0 && classify_char(chars[run_start - 1]) == CharClass::Word {
        run_start -= 1;
    }
    let mut run_end = idx;
    while run_end < len && classify_char(chars[run_end]) == CharClass::Word {
        run_end += 1;
    }

    let subwords = split_subword_ranges(chars, run_start, run_end);
    for &(_, e) in &subwords {
        if e > idx {
            return e;
        }
    }
    run_end
}

pub(super) fn split_identifier_words(input: &str) -> Vec<String> {
    let chars: Vec<char> = input.chars().collect();
    let len = chars.len();
    let mut words = Vec::new();
    let mut i = 0;

    while i < len {
        if !chars[i].is_alphanumeric() {
            i += 1;
            continue;
        }
        let run_start = i;
        while i < len && chars[i].is_alphanumeric() {
            i += 1;
        }
        for (s, e) in split_subword_ranges(&chars, run_start, i) {
            let piece: String = chars[s..e].iter().collect();
            if !piece.is_empty() {
                words.push(piece);
            }
        }
    }
    words
}

pub(super) fn capitalize_word(word: &str) -> String {
    let mut chars = word.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::with_capacity(word.len());
    for c in first.to_uppercase() {
        out.push(c);
    }
    for c in chars {
        for lc in c.to_lowercase() {
            out.push(lc);
        }
    }
    out
}

pub(super) fn transform_case_str(input: &str, kind: CaseTransformKind) -> String {
    match kind {
        CaseTransformKind::Upper => input.to_uppercase(),
        CaseTransformKind::Lower => input.to_lowercase(),
        CaseTransformKind::Title => {
            let mut out = String::with_capacity(input.len());
            let mut word_start = true;
            for ch in input.chars() {
                if ch.is_alphanumeric() {
                    if word_start {
                        for uc in ch.to_uppercase() {
                            out.push(uc);
                        }
                        word_start = false;
                    } else {
                        for lc in ch.to_lowercase() {
                            out.push(lc);
                        }
                    }
                } else {
                    out.push(ch);
                    word_start = true;
                }
            }
            out
        }
        CaseTransformKind::Camel => {
            let words = split_identifier_words(input);
            if words.is_empty() {
                return input.to_owned();
            }
            let mut out = String::new();
            for (idx, word) in words.iter().enumerate() {
                if idx == 0 {
                    out.push_str(&word.to_lowercase());
                } else {
                    out.push_str(&capitalize_word(word));
                }
            }
            out
        }
        CaseTransformKind::Pascal => {
            let words = split_identifier_words(input);
            if words.is_empty() {
                return input.to_owned();
            }
            words.iter().map(|w| capitalize_word(w)).collect()
        }
        CaseTransformKind::Snake => {
            let words = split_identifier_words(input);
            if words.is_empty() {
                return input.to_owned();
            }
            words
                .iter()
                .map(|w| w.to_lowercase())
                .collect::<Vec<_>>()
                .join("_")
        }
        CaseTransformKind::Kebab => {
            let words = split_identifier_words(input);
            if words.is_empty() {
                return input.to_owned();
            }
            words
                .iter()
                .map(|w| w.to_lowercase())
                .collect::<Vec<_>>()
                .join("-")
        }
        CaseTransformKind::ScreamingSnake => {
            let words = split_identifier_words(input);
            if words.is_empty() {
                return input.to_owned();
            }
            words
                .iter()
                .map(|w| w.to_uppercase())
                .collect::<Vec<_>>()
                .join("_")
        }
    }
}

pub(super) fn closing_pair_for(ch: char) -> Option<char> {
    match ch {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        '"' => Some('"'),
        '\'' => Some('\''),
        '`' => Some('`'),
        _ => None,
    }
}

pub(super) fn is_closing_bracket(ch: char) -> bool {
    matches!(ch, ')' | ']' | '}')
}

pub(super) fn should_auto_close_bracket(next_char: Option<char>) -> bool {
    next_char.is_none_or(|c| {
        c.is_whitespace()
            || matches!(
                c,
                ')' | ']' | '}' | ',' | ';' | ':' | '.' | '"' | '\'' | '`'
            )
    })
}

pub(super) fn should_auto_close_quote(
    ch: char,
    lang: LanguageId,
    line_chars: &[char],
    col0: usize,
    next_char: Option<char>,
) -> bool {
    let prev_char = col0.checked_sub(1).and_then(|i| line_chars.get(i).copied());
    if prev_char.is_some_and(|c| c == '\\' || c.is_alphanumeric() || c == '_') {
        return false;
    }
    if next_char.is_some_and(|c| c.is_alphanumeric() || c == '_') {
        return false;
    }

    // Respect Rust lifetimes (`&'a`, `<'a>`, `&mut 'a`, `where 'a: 'b`, `T + 'static`, `break 'lbl`).
    if lang == LanguageId::Rust && ch == '\'' {
        let mut scan = col0;
        while scan > 0 && line_chars[scan - 1].is_whitespace() {
            scan -= 1;
        }
        if let Some(prev_non_ws) = scan.checked_sub(1).and_then(|i| line_chars.get(i).copied())
            && matches!(prev_non_ws, '&' | '<' | ',' | '+' | ':')
        {
            return false;
        }
        let prefix: String = line_chars[..scan].iter().collect();
        let last_word = prefix
            .rsplit(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .next()
            .unwrap_or_default();
        if matches!(last_word, "mut" | "where" | "break" | "continue" | "for") {
            return false;
        }
    }

    true
}
