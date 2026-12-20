use super::*;

#[test]
fn copy_cut_and_multi_cursor_paste_handle_empty_selections_and_1to1_distribution() {
    let mut session = EditorSession::from_text("alpha\nbeta\ngamma");
    session.set_caret(EditorPosition::new(2, 3));

    // Empty selection copies whole line
    let (copied, whole_line) = session.copy_selection_or_lines();
    assert!(whole_line);
    assert_eq!(copied, vec!["beta".to_owned()]);

    // Empty selection cuts whole line
    let (cut, cut_whole) = session.cut_selection_or_lines();
    assert!(cut_whole);
    assert_eq!(cut, vec!["beta".to_owned()]);
    assert_eq!(session.text(), "alpha\ngamma");

    // Explicit selection copies and cuts only selection
    session.set_selection(EditorPosition::new(1, 1), EditorPosition::new(1, 4));
    assert_eq!(session.get_selected_texts(), vec!["alp".to_owned()]);
    let (sel_copy, sel_whole) = session.copy_selection_or_lines();
    assert!(!sel_whole);
    assert_eq!(sel_copy, vec!["alp".to_owned()]);

    // 1:1 paste distribution across 3 carets
    let mut multi = EditorSession::from_text("a=\nb=\nc=");
    multi.set_caret(EditorPosition::new(1, 3));
    multi.add_caret(EditorPosition::new(2, 3));
    multi.add_caret(EditorPosition::new(3, 3));
    multi.paste_lines(&["1".to_owned(), "2".to_owned(), "3".to_owned()]);
    assert_eq!(multi.text(), "a=1\nb=2\nc=3");

    // Mismatched line count inserts joined block at every caret
    let mut multi2 = EditorSession::from_text("x\ny");
    multi2.set_caret(EditorPosition::new(1, 2));
    multi2.add_caret(EditorPosition::new(2, 2));
    multi2.paste_lines(&["!".to_owned()]);
    assert_eq!(multi2.text(), "x!\ny!");
}

#[test]
fn toggle_caret_adds_and_removes_without_dropping_last_caret() {
    let mut session = EditorSession::from_text("one\ntwo\nthree");
    session.set_caret(EditorPosition::new(1, 2));
    session.toggle_caret_at(EditorPosition::new(2, 2));
    assert_eq!(session.carets().len(), 2);

    // Removing existing secondary caret works
    session.toggle_caret_at(EditorPosition::new(2, 2));
    assert_eq!(session.carets().len(), 1);

    // Toggling the sole remaining caret does not leave 0 carets
    session.toggle_caret_at(EditorPosition::new(1, 2));
    assert_eq!(session.carets().len(), 1);
}

#[test]
fn move_carets_supports_char_word_subword_camel_humps_smart_home_and_document() {
    let mut session = EditorSession::from_text("  parseHTMLDocument snake_case_name\nsecond");
    session.set_caret(EditorPosition::new(1, 10));

    // Smart Home toggles between first non-whitespace (col 3) and col 1
    session.move_carets(MoveDirection::LineStart, MoveGranularity::Line, false);
    assert_eq!(session.primary_caret().head, EditorPosition::new(1, 3));
    session.move_carets(MoveDirection::LineStart, MoveGranularity::Line, false);
    assert_eq!(session.primary_caret().head, EditorPosition::new(1, 1));

    // CamelHumps subword navigation: parse | HTML | Document
    session.set_caret(EditorPosition::new(1, 3));
    session.move_carets(MoveDirection::Right, MoveGranularity::Subword, true);
    assert_eq!(session.get_selected_texts(), vec!["parse".to_owned()]);
    session.move_carets(MoveDirection::Right, MoveGranularity::Subword, true);
    assert_eq!(session.get_selected_texts(), vec!["parseHTML".to_owned()]);
    session.move_carets(MoveDirection::Right, MoveGranularity::Subword, true);
    assert_eq!(
        session.get_selected_texts(),
        vec!["parseHTMLDocument".to_owned()]
    );

    // Move left by subword inside snake_case_name
    session.move_carets(MoveDirection::LineEnd, MoveGranularity::Line, false);
    session.move_carets(MoveDirection::Left, MoveGranularity::Subword, true);
    assert_eq!(session.get_selected_texts(), vec!["name".to_owned()]);
    session.move_carets(MoveDirection::Left, MoveGranularity::Subword, true);
    assert_eq!(session.get_selected_texts(), vec!["case_name".to_owned()]);

    // Document start and end
    session.move_carets(MoveDirection::DocEnd, MoveGranularity::Document, false);
    assert_eq!(session.primary_caret().head, EditorPosition::new(2, 7));
    session.move_carets(MoveDirection::DocStart, MoveGranularity::Document, false);
    assert_eq!(session.primary_caret().head, EditorPosition::new(1, 1));
}

#[test]
fn find_match_multi_cursor_add_skip_and_select_all_work() {
    let mut session = EditorSession::from_text("foo + bar + foo + baz + foo");
    session.set_caret(EditorPosition::new(1, 2)); // inside first "foo"

    // First call selects word under caret
    assert!(session.add_selection_to_next_find_match());
    assert_eq!(session.carets().len(), 1);
    assert_eq!(session.get_selected_texts(), vec!["foo".to_owned()]);

    // Second call adds 2nd occurrence
    assert!(session.add_selection_to_next_find_match());
    assert_eq!(session.carets().len(), 2);

    // Skip moves 2nd selection to 3rd occurrence
    assert!(session.skip_last_selection_to_next_find_match());
    assert_eq!(session.carets().len(), 2);
    assert_eq!(session.carets()[1].anchor, EditorPosition::new(1, 25));

    // Wrap-around adds the skipped 2nd occurrence
    assert!(session.add_selection_to_next_find_match());
    assert_eq!(session.carets().len(), 3);
    assert!(!session.add_selection_to_next_find_match());

    // Select all occurrences from collapsed caret
    session.set_caret(EditorPosition::new(1, 2));
    let count = session.select_all_occurrences();
    assert_eq!(count, 3);
    session.insert_text("qux");
    assert_eq!(session.text(), "qux + bar + qux + baz + qux");
}

#[test]
fn add_cursors_above_below_and_to_line_ends() {
    let mut session = EditorSession::from_text("alpha\nbeta\ngamma");
    session.set_caret(EditorPosition::new(2, 3));
    session.add_cursor_above();
    session.add_cursor_below();
    assert_eq!(session.carets().len(), 3);
    assert_eq!(session.carets()[0].head, EditorPosition::new(1, 3));
    assert_eq!(session.carets()[1].head, EditorPosition::new(2, 3));
    assert_eq!(session.carets()[2].head, EditorPosition::new(3, 3));

    session.set_selection(EditorPosition::new(1, 2), EditorPosition::new(3, 2));
    session.add_cursors_to_line_ends();
    assert_eq!(session.carets().len(), 3);
    assert_eq!(session.carets()[0].head, EditorPosition::new(1, 6));
    assert_eq!(session.carets()[1].head, EditorPosition::new(2, 5));
    assert_eq!(session.carets()[2].head, EditorPosition::new(3, 6));
}

#[test]
fn line_and_word_mutations_preserve_positions_and_undo() {
    let mut session = EditorSession::from_text("one\ntwo\nthree\nfour");
    session.set_caret(EditorPosition::new(3, 2));
    session.move_lines_up();
    assert_eq!(session.text(), "one\nthree\ntwo\nfour");
    assert_eq!(session.primary_caret().head, EditorPosition::new(2, 2));

    session.move_lines_down();
    assert_eq!(session.text(), "one\ntwo\nthree\nfour");
    assert_eq!(session.primary_caret().head, EditorPosition::new(3, 2));

    session.copy_lines_down();
    assert_eq!(session.text(), "one\ntwo\nthree\nthree\nfour");
    assert_eq!(session.primary_caret().head, EditorPosition::new(4, 2));

    session.copy_lines_up();
    assert_eq!(session.text(), "one\ntwo\nthree\nthree\nthree\nfour");
    assert_eq!(session.primary_caret().head, EditorPosition::new(4, 2));

    session.delete_lines();
    assert_eq!(session.text(), "one\ntwo\nthree\nthree\nfour");

    // Insert line below and above keep leading indent
    let mut indented = EditorSession::from_text("  alpha\n  beta");
    indented.set_caret(EditorPosition::new(1, 4));
    indented.insert_line_below();
    assert_eq!(indented.text(), "  alpha\n  \n  beta");
    assert_eq!(indented.primary_caret().head, EditorPosition::new(2, 3));

    indented.set_caret(EditorPosition::new(3, 4));
    indented.insert_line_above();
    assert_eq!(indented.text(), "  alpha\n  \n  \n  beta");
    assert_eq!(indented.primary_caret().head, EditorPosition::new(3, 3));

    // Word deletions
    let mut words = EditorSession::from_text("hello world rust");
    words.set_caret(EditorPosition::new(1, 12));
    words.delete_word_left();
    assert_eq!(words.text(), "hello  rust");
    words.set_caret(EditorPosition::new(1, 7));
    words.delete_word_right();
    assert_eq!(words.text(), "hello ");
}

#[test]
fn trim_whitespace_remove_duplicates_and_transform_all_case_kinds() {
    let mut session = EditorSession::from_text("foo   \nbar\t \nfoo\nbar\nbaz");
    let trimmed = session.trim_trailing_whitespace();
    assert_eq!(trimmed, 2);
    assert_eq!(session.text(), "foo\nbar\nfoo\nbar\nbaz");

    let removed = session.remove_duplicate_lines();
    assert_eq!(removed, 2);
    assert_eq!(session.text(), "foo\nbar\nbaz");

    let cases = [
        (CaseTransformKind::Upper, "helloWorld", "HELLOWORLD"),
        (CaseTransformKind::Lower, "HelloWorld", "helloworld"),
        (CaseTransformKind::Title, "hello world", "Hello World"),
        (CaseTransformKind::Camel, "parse_html_doc", "parseHtmlDoc"),
        (CaseTransformKind::Pascal, "parse_html_doc", "ParseHtmlDoc"),
        (
            CaseTransformKind::Snake,
            "parseHTMLDocument",
            "parse_html_document",
        ),
        (
            CaseTransformKind::Kebab,
            "parseHTMLDocument",
            "parse-html-document",
        ),
        (
            CaseTransformKind::ScreamingSnake,
            "myServiceUrl",
            "MY_SERVICE_URL",
        ),
    ];

    for (kind, input, expected) in cases {
        let mut s = EditorSession::from_text(input);
        s.set_selection(
            EditorPosition::new(1, 1),
            EditorPosition::new(1, input.chars().count() + 1),
        );
        transform_case(&mut s, kind);
        assert_eq!(s.text(), expected, "failed for {kind:?}");
    }
}

#[test]
fn auto_close_overtype_auto_surround_and_rust_lifetimes() {
    let mut ts = EditorSession::from_text("");
    ts.set_language(LanguageId::TypeScript);
    ts.insert_with_auto_close('(');
    assert_eq!(ts.text(), "()");
    assert_eq!(ts.primary_caret().head, EditorPosition::new(1, 2));

    // Overtype closing bracket instead of duplicating
    ts.insert_with_auto_close(')');
    assert_eq!(ts.text(), "()");
    assert_eq!(ts.primary_caret().head, EditorPosition::new(1, 3));

    // Auto-surround selection
    let mut sur = EditorSession::from_text("value");
    sur.set_selection(EditorPosition::new(1, 1), EditorPosition::new(1, 6));
    sur.insert_with_auto_close('"');
    assert_eq!(sur.text(), "\"value\"");
    assert_eq!(sur.get_selected_texts(), vec!["value".to_owned()]);

    // Rust lifetimes must NOT auto-close single quote, while char literals do
    let mut rs = EditorSession::from_text("fn foo<");
    rs.set_language(LanguageId::Rust);
    rs.set_caret(EditorPosition::new(1, 8));
    rs.insert_with_auto_close('\'');
    assert_eq!(rs.text(), "fn foo<'");
    assert_eq!(rs.primary_caret().head, EditorPosition::new(1, 9));

    let mut rs_ref = EditorSession::from_text("x: &");
    rs_ref.set_language(LanguageId::Rust);
    rs_ref.set_caret(EditorPosition::new(1, 5));
    rs_ref.insert_with_auto_close('\'');
    assert_eq!(rs_ref.text(), "x: &'");

    let mut rs_char = EditorSession::from_text("let c = ");
    rs_char.set_language(LanguageId::Rust);
    rs_char.set_caret(EditorPosition::new(1, 9));
    rs_char.insert_with_auto_close('\'');
    assert_eq!(rs_char.text(), "let c = ''");
    assert_eq!(rs_char.primary_caret().head, EditorPosition::new(1, 10));

    // All bracket & quote pairs auto-close and overtype in JS/TS
    for (open, close) in [
        ('(', ')'),
        ('[', ']'),
        ('{', '}'),
        ('"', '"'),
        ('\'', '\''),
        ('`', '`'),
    ] {
        let mut s = EditorSession::from_text("");
        s.set_language(LanguageId::TypeScript);
        insert_with_auto_close(&mut s, open);
        assert_eq!(s.text(), format!("{open}{close}"));
        assert_eq!(s.primary_caret().head, EditorPosition::new(1, 2));
        insert_with_auto_close(&mut s, close);
        assert_eq!(s.text(), format!("{open}{close}"));
        assert_eq!(s.primary_caret().head, EditorPosition::new(1, 3));
    }
}

#[test]
fn multiline_move_and_copy_lines_handle_blocks_and_boundaries() {
    let mut session = EditorSession::from_text("a\nb\nc\nd");
    session.set_selection(EditorPosition::new(2, 1), EditorPosition::new(3, 2));

    move_lines_up(&mut session);
    assert_eq!(session.text(), "b\nc\na\nd");
    assert_eq!(session.primary_caret().anchor, EditorPosition::new(1, 1));
    assert_eq!(session.primary_caret().head, EditorPosition::new(2, 2));

    // Moving up at line 1 is a safe no-op
    move_lines_up(&mut session);
    assert_eq!(session.text(), "b\nc\na\nd");

    // Copy multi-line block down keeps block contiguous
    copy_lines_down(&mut session);
    assert_eq!(session.text(), "b\nc\nb\nc\na\nd");
    assert_eq!(session.primary_caret().anchor, EditorPosition::new(3, 1));
    assert_eq!(session.primary_caret().head, EditorPosition::new(4, 2));

    // Move down to bottom and verify bottom boundary no-op
    move_lines_down(&mut session);
    move_lines_down(&mut session);
    assert_eq!(session.text(), "b\nc\na\nd\nb\nc");
    move_lines_down(&mut session);
    assert_eq!(session.text(), "b\nc\na\nd\nb\nc");
}
