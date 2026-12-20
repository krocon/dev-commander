use super::*;

pub(super) fn execute_search(
    session: &mut EditorSession,
    pattern: &str,
    forward: bool,
) -> VimStepOutcome {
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

pub(super) fn highlight_search_matches(session: &mut EditorSession, pattern: &str) {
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

pub(super) fn jump_search_match(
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

pub(super) fn word_under_caret(session: &EditorSession) -> Option<String> {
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

pub(super) fn execute_ex_command(session: &mut EditorSession, raw: &str) -> VimStepOutcome {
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

pub(super) fn execute_set_command(session: &mut EditorSession, arg: &str) -> VimStepOutcome {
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

pub(super) fn try_execute_substitute(
    session: &mut EditorSession,
    cmd: &str,
) -> Option<VimStepOutcome> {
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

pub(super) fn split_unescaped(input: &str, delim: char) -> Vec<String> {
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

pub(super) fn increment_number_on_line(session: &mut EditorSession, delta: i64) {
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

pub(super) fn first_non_blank_col(session: &EditorSession, line_1: usize) -> usize {
    let text = session.document().line_text(line_1.saturating_sub(1));
    text.chars()
        .position(|c| !c.is_whitespace())
        .map(|i| i + 1)
        .unwrap_or(1)
}

pub(super) fn last_non_blank_col(session: &EditorSession, line_1: usize) -> usize {
    let text = session.document().line_text(line_1.saturating_sub(1));
    let chars: Vec<char> = text.chars().collect();
    chars
        .iter()
        .rposition(|c| !c.is_whitespace())
        .map(|i| i + 1)
        .unwrap_or(1)
}

pub(super) fn toggle_case_str(input: &str) -> String {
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

pub(super) fn transform_case_by_op(input: &str, op: VimOperator) -> String {
    match op {
        VimOperator::Lowercase => input.to_lowercase(),
        VimOperator::Uppercase => input.to_uppercase(),
        VimOperator::ToggleCase => toggle_case_str(input),
        _ => input.to_owned(),
    }
}

pub(super) fn push_count_keys(out: &mut Vec<VimKeyInput>, count: Option<usize>) {
    if let Some(n) = count {
        for ch in n.to_string().chars() {
            out.push(VimKeyInput::plain(ch.to_string()));
        }
    }
}

pub(super) fn build_seed_keys(count: Option<usize>, key: &str) -> Vec<VimKeyInput> {
    let mut out = Vec::new();
    push_count_keys(&mut out, count);
    out.push(VimKeyInput::plain(key));
    out
}

pub(super) fn build_operator_seed(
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

pub(super) fn record_complete_change(session: &mut EditorSession, keys: Vec<VimKeyInput>) {
    if !session.vim.replaying_dot {
        session.vim.last_change_keys = keys;
    }
}

pub(super) fn replace_leading_count(keys: &[VimKeyInput], count: usize) -> Vec<VimKeyInput> {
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
