use super::*;
use crate::highlight::LanguageId;

mod cases_motions_insert;
mod cases_operators_objects;
mod cases_visual_ex;

#[allow(clippy::type_complexity)]
pub(super) type VimTestCase = (
    &'static str,
    &'static str,
    LanguageId,
    (usize, usize),
    &'static str,
    &'static str,
    Option<(usize, usize)>,
    VimMode,
);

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
    let mut cases: Vec<VimTestCase> = Vec::new();
    cases.extend(cases_motions_insert::cases());
    cases.extend(cases_operators_objects::cases());
    cases.extend(cases_visual_ex::cases());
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
