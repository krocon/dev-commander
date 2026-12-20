use super::*;
use crate::deco::{Decoration, DecorationKind};
use std::time::Instant;

#[test]
fn handles_unicode_graphemes_and_wide_display_width() {
    // Combining mark + emoji + CJK
    let line = "e\u{0301}\u{4E2D}\u{6587}a";
    assert_eq!(grapheme_display_width(line), 1 + 2 + 2 + 1);
    // Column 1 is 'e' + combining acute (2 scalars), next grapheme starts at scalar col 3
    assert_eq!(next_grapheme_col(line, 1), 3);
    assert_eq!(prev_grapheme_col(line, 3), 1);

    let (sliced, width) = slice_visible_columns(line, 2, 2);
    assert_eq!(sliced, "\u{4E2D}\u{6587}");
    assert_eq!(width, 4);
}

#[test]
fn supports_multi_caret_block_selection_and_virtual_space() {
    let mut session = EditorSession::from_text("alpha\nbeta\ngamma");
    session.set_virtual_space(true);
    session.set_caret(EditorPosition::new(1, 20));
    assert_eq!(session.primary_caret().head, EditorPosition::new(1, 6));
    assert_eq!(session.primary_caret().virtual_col, Some(20));

    session.set_block_selection(EditorPosition::new(1, 2), EditorPosition::new(3, 4));
    assert_eq!(session.carets().len(), 3);
    assert_eq!(session.carets()[0].anchor, EditorPosition::new(1, 2));
    assert_eq!(session.carets()[0].head, EditorPosition::new(1, 4));
    assert_eq!(session.carets()[2].anchor, EditorPosition::new(3, 2));
    assert_eq!(session.carets()[2].head, EditorPosition::new(3, 4));

    session.clear_secondary_carets();
    assert_eq!(session.carets().len(), 1);
}

#[test]
fn renders_viewport_frame_with_spans_decorations_colors_and_runnable_scripts() {
    let pkg = Document::from_text(
            "{\n  \"name\": \"demo\",\n  \"scripts\": {\n    \"build\": \"pnpm build\",\n    \"test\": \"vitest\"\n  }\n}",
        )
        .with_path("package.json");
    let mut session = EditorSession::from_document(pkg);
    let (line4_start, _) = session.document().line_char_range(3);
    session.decorations_mut().add(
        Decoration::new(
            "lint",
            DecorationKind::Info,
            line4_start + 4,
            line4_start + 11,
        )
        .with_message("runnable script"),
    );

    let frame = session.viewport_frame(1, 10, 0, 120);
    assert_eq!(frame.total_lines, 7);
    assert_eq!(frame.language, LanguageId::Json);
    assert_eq!(frame.lines[3].runnable_script.as_deref(), Some("build"));
    assert_eq!(frame.lines[4].runnable_script.as_deref(), Some("test"));
    assert_eq!(frame.decorations.len(), 1);
    assert!(!frame.spans[3].is_empty());
}

#[test]
fn viewport_frame_on_100k_lines_is_bounded_and_fast() {
    let mut buf = String::with_capacity(100_000 * 32);
    for i in 1..=100_000_usize {
        buf.push_str("const item_");
        buf.push_str(&i.to_string());
        buf.push_str(": number = ");
        buf.push_str(&i.to_string());
        buf.push_str("; // #2563eb\n");
    }
    let mut session = EditorSession::from_text(&buf);
    session.set_language(LanguageId::TypeScript);
    assert!(session.line_count() >= 100_000);

    let start = Instant::now();
    let frame = session.viewport_frame(99_940, 40, 0, 120);
    let elapsed = start.elapsed();

    assert_eq!(frame.lines.len(), 40);
    assert_eq!(frame.spans.len(), 40);
    assert_eq!(frame.lines[0].line_number, 99_940);
    assert!(frame.lines[0].text.contains("item_99940"));
    assert_eq!(frame.colors.len(), 40);
    assert!(
        elapsed.as_millis() < 250,
        "100k-line viewport_frame should be O(viewport), took {elapsed:?}"
    );
}

#[test]
fn read_only_blocks_atomic_save_and_convert_indents() {
    let dir = tempfile::TempDir::new().expect("temp dir");
    let path = dir.path().join("locked.txt");
    std::fs::write(&path, "    indented\n").expect("write");

    let mut session = EditorSession::open_file(&path, None).expect("open");
    session.set_read_only(true);
    assert!(!session.indent_style().use_tabs);

    session.convert_indents(true);
    assert!(!session.indent_style().use_tabs);
    assert_eq!(session.document().text(), "    indented\n");

    let err = session
        .atomic_save(None)
        .expect_err("read-only buffer must reject save");
    assert_eq!(err.code, dc_core::DcErrorCode::PermissionDenied);
}

#[test]
fn folding_fills_visible_rows_without_empty_gap_and_long_lines_preserve_lex_state() {
    let mut src = String::from("function big() {\n");
    for i in 1..=20 {
        src.push_str(&format!("  const a{i} = {i};\n"));
    }
    src.push_str("}\n");
    for i in 1..=10 {
        src.push_str(&format!("export const after{i} = {i};\n"));
    }
    let mut session = EditorSession::from_text(&src);
    session.set_language(LanguageId::TypeScript);
    assert!(session.toggle_fold(1));

    // Asking for 10 visible rows must return 10 visible rows (line 1 + lines after fold),
    // never shrinking to 1 line with 9 empty rows at the bottom!
    let frame = session.viewport_frame(1, 10, 0, 120);
    assert_eq!(frame.lines.len(), 10);
    assert_eq!(frame.lines[0].line_number, 1);
    assert_eq!(frame.lines[1].line_number, 23);

    // Long line (> 4096 chars) containing `/*` in the visible slice must NOT turn next line into a comment
    let long_line = format!("const huge = \"/*\"; {}", "x".repeat(5000));
    let doc_text = format!("{long_line}\nexport const clean = 42;\n");
    let mut long_session = EditorSession::from_text(&doc_text);
    long_session.set_language(LanguageId::TypeScript);
    let long_frame = long_session.viewport_frame(1, 5, 0, 80);
    assert_eq!(long_frame.lines[0].raw_length, long_line.chars().count());
    assert!(long_frame.max_line_cols >= 5000);
    // Line 2 (`export const clean = 42;`) must highlight `export` as Keyword, not Comment!
    assert!(
        long_frame.spans[1]
            .iter()
            .any(|s| s.token_kind == crate::highlight::TokenKind::Keyword),
        "Line after >4096-char line lost syntax highlighting: {:?}",
        long_frame.spans[1]
    );
}

#[test]
fn supports_multi_caret_sticky_col_secondary_split_view_and_proportional_minimap() {
    let mut session = EditorSession::from_text("const alpha = 12345;\nx\nconst omega = 67890;");
    session.set_language(LanguageId::TypeScript);

    // Multi-caret movement preserves all carets AND sticky virtual_col across short line 2
    session.set_caret(EditorPosition::new(1, 15));
    session.add_caret(EditorPosition::new(3, 15));
    session.move_carets(
        crate::vscode_ops::MoveDirection::Down,
        crate::vscode_ops::MoveGranularity::Line,
        false,
    );
    assert_eq!(session.carets().len(), 2);
    assert_eq!(session.carets()[0].head, EditorPosition::new(2, 2));
    assert_eq!(session.carets()[0].virtual_col, Some(15));

    // Moving down again restores sticky column 15 on line 3!
    session.set_caret(EditorPosition::new(1, 15));
    session.move_carets(
        crate::vscode_ops::MoveDirection::Down,
        crate::vscode_ops::MoveGranularity::Line,
        false,
    );
    session.move_carets(
        crate::vscode_ops::MoveDirection::Down,
        crate::vscode_ops::MoveGranularity::Line,
        false,
    );
    assert_eq!(session.primary_caret().head, EditorPosition::new(3, 15));

    // Secondary split view edits the same Rope while maintaining an independent caret
    session.set_caret(EditorPosition::new(1, 1));
    session.with_view(Some("secondary"), |view| {
        view.set_caret(EditorPosition::new(3, 1));
        view.insert_text("// split ");
    });
    assert!(session.document().line_text(2).starts_with("// split "));
    assert_eq!(session.primary_caret().head, EditorPosition::new(1, 1));

    // Proportional minimap slice covers 10,000 lines evenly
    let big_text = (1..=10_000)
        .map(|i| format!("line_{i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let big_session = EditorSession::from_text(&big_text);
    let slice = big_session.minimap_slice(200);
    assert_eq!(slice.len(), 200);
    assert_eq!(slice.first().map(String::as_str), Some("line_1"));
    assert_eq!(slice.last().map(String::as_str), Some("line_10000"));
}

#[test]
fn opens_raster_images_as_empty_read_only_sessions_without_decoding_binary_bytes() {
    let dir = tempfile::TempDir::new().expect("temp dir");
    let png_path = dir.path().join("favicon.png");
    let raw_png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR\x80\xfe\xff\x01binary";
    std::fs::write(&png_path, raw_png).expect("write png");

    let mut session = EditorSession::open_file(&png_path, None).expect("open png");
    assert!(
        session.text().is_empty(),
        "must not decode binary PNG bytes as text"
    );
    assert!(session.is_read_only());
    assert_eq!(
        session.read_only_reason(),
        Some(ReadOnlyReason::BinaryAsset)
    );

    // Attempting to unlock or save must never overwrite the binary image on disk.
    session.set_read_only(false);
    assert!(session.is_read_only());
    let save_err = session
        .atomic_save(None)
        .expect_err("refuse saving binary image as text");
    assert_eq!(save_err.code, DcErrorCode::PermissionDenied);
    assert_eq!(std::fs::read(&png_path).expect("re-read png"), raw_png);

    // Reopening with another encoding keeps the binary image session empty and read-only.
    session
        .reopen_with_encoding(EncodingKind::Windows1252)
        .expect("reopen_with_encoding no-op");
    assert!(session.text().is_empty());
    assert!(session.is_read_only());

    // Missing image file still yields NotFound.
    let missing =
        EditorSession::open_file(&dir.path().join("missing.webp"), None).expect_err("missing webp");
    assert_eq!(missing.code, DcErrorCode::NotFound);
}

#[test]
fn rejects_unsupported_binary_files_without_loading_into_editor() {
    let dir = tempfile::TempDir::new().expect("temp dir");

    let webm_path = dir.path().join("demo.webm");
    std::fs::write(&webm_path, b"\x1a\x45\xdf\xa3\x00\x00\x00\x20webm").expect("write webm");
    let webm_err = EditorSession::open_file(&webm_path, None).expect_err("must reject webm video");
    assert_eq!(webm_err.code, DcErrorCode::InvalidInput);
    assert!(
        webm_err
            .message
            .contains("cannot be displayed in the editor")
    );

    let mp4_path = dir.path().join("recording.mp4");
    std::fs::write(&mp4_path, b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42").expect("write mp4");
    let mp4_err = EditorSession::open_file(&mp4_path, None).expect_err("must reject mp4 video");
    assert_eq!(mp4_err.code, DcErrorCode::InvalidInput);

    let unknown_bin = dir.path().join("blob-without-ext");
    std::fs::write(&unknown_bin, b"\x7fELF\x02\x01\x01\x00\x00\x00binary")
        .expect("write raw binary");
    let bin_err =
        EditorSession::open_file(&unknown_bin, None).expect_err("must reject raw binary blob");
    assert_eq!(bin_err.code, DcErrorCode::InvalidInput);

    // TypeScript files (.ts/.mts/.cts) must still open normally.
    let ts_path = dir.path().join("module.ts");
    std::fs::write(&ts_path, "export const x = 42;\n").expect("write ts");
    let ts_session = EditorSession::open_file(&ts_path, None).expect("open ts");
    assert_eq!(ts_session.text(), "export const x = 42;\n");
}

#[test]
fn apply_batch_edits_handles_utf16_emojis_auto_import_and_single_undo() {
    let original = "#!/usr/bin/env node\nimport { a } from './a';\n\nconst 🚀ü = comp;\n";
    let mut session = EditorSession::from_text(original);

    // Line 4: "const " (6) + "🚀" (2 UTF-16 units) + "ü" (1) + " = " (3) = 12 UTF-16 -> col 13 (1-based)
    // "comp" spans UTF-16 cols 13..17 (1-based)
    session.apply_batch_edits(
        &[
            BatchTextEdit {
                start: EditorPosition::new(3, 1),
                end: EditorPosition::new(3, 1),
                new_text: "import { computeTotal } from './math';\n".to_owned(),
                utf16_columns: true,
            },
            BatchTextEdit {
                start: EditorPosition::new(4, 13),
                end: EditorPosition::new(4, 17),
                new_text: "computeTotal".to_owned(),
                utf16_columns: true,
            },
        ],
        Some(1),
    );

    assert_eq!(
        session.text(),
        "#!/usr/bin/env node\nimport { a } from './a';\nimport { computeTotal } from './math';\n\nconst 🚀ü = computeTotal;\n"
    );
    // Caret should be right after "computeTotal" on shifted line 5!
    // Scalar col: "const " (6) + "🚀" (1) + "ü" (1) + " = " (3) + "computeTotal" (12) = 23 -> 1-based col 24
    assert_eq!(session.primary_caret().head, EditorPosition::new(5, 24));

    // A single undo reverts BOTH the completion and the auto-import!
    assert!(session.undo());
    assert_eq!(session.text(), original);
}

#[test]
fn records_incremental_change_journal_with_utf8_and_utf16_columns_for_emoji_and_cjk() {
    let mut session = EditorSession::from_text("const 🚀 = 日本語(e\u{0301});\nlet next = 1;\n");
    session.set_language(LanguageId::TypeScript);
    assert!(!session.has_pending_changes());

    // Replace `日本語` on line 1 (1-based scalar cols 11..14) with `sum`
    session.replace_pos_range(
        EditorPosition::new(1, 11),
        EditorPosition::new(1, 14),
        "sum",
    );
    let events = session.drain_pending_changes();
    assert_eq!(events.len(), 1);
    let DocumentMutationEvent::Incremental { changes } = &events[0] else {
        panic!("expected incremental mutation");
    };
    assert_eq!(changes.len(), 1);
    let c = &changes[0];
    // "const " (6 bytes, 6 u16, 6 chars) + "🚀" (4 bytes, 2 u16, 1 char) + " = " (3 bytes, 3 u16, 3 chars)
    assert_eq!(c.start_line, 0);
    assert_eq!(c.start_col, 10);
    assert_eq!(c.start_utf8_col, 13);
    assert_eq!(c.start_utf16_col, 11);
    // "日本語" = 3 chars, 9 UTF-8 bytes, 3 UTF-16 code units
    assert_eq!(c.end_line, 0);
    assert_eq!(c.end_col, 13);
    assert_eq!(c.end_utf8_col, 22);
    assert_eq!(c.end_utf16_col, 14);
    assert_eq!(c.new_text, "sum");

    // Undo & Redo must also emit exact incremental change records
    assert!(session.undo());
    let undo_events = session.drain_pending_changes();
    assert_eq!(undo_events.len(), 1);
    let DocumentMutationEvent::Incremental {
        changes: undo_changes,
    } = &undo_events[0]
    else {
        panic!("expected undo incremental mutation");
    };
    assert_eq!(undo_changes[0].new_text, "日本語");
    assert_eq!(undo_changes[0].start_utf16_col, 11);
    assert_eq!(undo_changes[0].end_utf16_col, 14);

    assert!(session.redo());
    let redo_events = session.drain_pending_changes();
    assert_eq!(redo_events.len(), 1);
}

#[test]
fn merges_semantic_tokens_into_viewport_frame_with_emoji_offsets_and_clipping() {
    let mut session = EditorSession::from_text("const 🚀 = deprecatedFn(param);\nconst ok = 1;\n");
    session.set_language(LanguageId::TypeScript);

    // Scalar columns on line 0: "const " (6) + "🚀" (1) + " = " (3) = 10 -> "deprecatedFn" is 10..22
    session.set_semantic_tokens(vec![
        SemanticTokenSpan {
            line: 0,
            start_col: 10,
            length: 12,
            token_type: SemanticTokenType::Function,
            modifiers: vec![SemanticTokenModifier::Deprecated],
        },
        SemanticTokenSpan {
            line: 0,
            start_col: 23,
            length: 5,
            token_type: SemanticTokenType::Parameter,
            modifiers: vec![SemanticTokenModifier::Readonly],
        },
    ]);

    let frame = session.viewport_frame(1, 5, 0, 80);
    let fn_span = frame.spans[0]
        .iter()
        .find(|s| s.start_col == 10 && s.end_col == 22)
        .expect("semantic function span in viewport frame");
    assert_eq!(fn_span.semantic_type, Some(SemanticTokenType::Function));
    assert_eq!(
        fn_span.semantic_modifiers,
        vec![SemanticTokenModifier::Deprecated]
    );

    let param_span = frame.spans[0]
        .iter()
        .find(|s| s.start_col == 23 && s.end_col == 28)
        .expect("semantic parameter span in viewport frame");
    assert_eq!(param_span.semantic_type, Some(SemanticTokenType::Parameter));
    assert_eq!(
        param_span.semantic_modifiers,
        vec![SemanticTokenModifier::Readonly]
    );

    // Horizontal scroll clipping shifts semantic spans accurately by first_col
    let scrolled = session.viewport_frame(1, 5, 8, 20);
    let clipped_fn = scrolled.spans[0]
        .iter()
        .find(|s| s.semantic_type == Some(SemanticTokenType::Function))
        .expect("clipped semantic span");
    assert_eq!(clipped_fn.start_col, 2);
    assert_eq!(clipped_fn.end_col, 14);
}

#[test]
fn lsp_fold_ranges_drive_toggle_hidden_lines_and_viewport_frame() {
    use crate::folding::{FoldKind, FoldRange};

    let mut session = EditorSession::from_text(
        "// custom-section-start\nconst a = 1;\nconst b = 2;\nconst c = 3;\n// custom-section-end\nconst tail = 4;",
    );
    session.set_language(LanguageId::TypeScript);

    // Install an LSP-specific custom region fold (not recognized by heuristic AST folding)
    // with a custom end_line = 5.
    session.set_lsp_fold_ranges(vec![FoldRange {
        start_line: 1,
        end_line: 5,
        kind: FoldKind::Region,
        label: "region (4 lines)".to_owned(),
        collapsed: false,
    }]);

    assert_eq!(session.fold_ranges().len(), 1);
    assert_eq!(session.fold_ranges()[0].start_line, 1);
    assert_eq!(session.fold_ranges()[0].end_line, 5);
    assert_eq!(session.fold_ranges()[0].kind, FoldKind::Region);

    // Collapse via toggle_fold -> lines 2..=5 must be hidden in hidden_line_set & viewport_frame.
    assert!(session.toggle_fold(1));
    let hidden = session.hidden_line_set();
    assert_eq!(hidden, [2, 3, 4, 5].into_iter().collect());

    let collapsed_frame = session.viewport_frame(1, 10, 0, 80);
    assert_eq!(collapsed_frame.folded_line_starts, vec![1]);
    let visible_line_numbers: Vec<usize> = collapsed_frame
        .lines
        .iter()
        .map(|l| l.line_number)
        .collect();
    assert_eq!(visible_line_numbers, vec![1, 6]);

    // Unfold again -> all lines reappear.
    assert!(!session.toggle_fold(1));
    assert!(session.hidden_line_set().is_empty());
    let expanded_frame = session.viewport_frame(1, 10, 0, 80);
    assert!(expanded_frame.folded_line_starts.is_empty());
    assert_eq!(expanded_frame.lines.len(), 6);
}

#[test]
fn viewport_frame_reports_authoritative_document_revision_across_edits_and_undo() {
    let mut session = EditorSession::from_text("const a = 1;\n");
    let f0 = session.viewport_frame(1, 10, 0, 80);
    assert_eq!(f0.document_revision, session.document().revision());

    // Empty undo must NOT bump revision (frontend stays synchronized via frame.document_revision).
    session.undo();
    let f_empty_undo = session.viewport_frame(1, 10, 0, 80);
    assert_eq!(f_empty_undo.document_revision, f0.document_revision);

    // Real edit increments revision.
    session.insert_text("// comment\n");
    let f1 = session.viewport_frame(1, 10, 0, 80);
    assert_eq!(f1.document_revision, session.document().revision());
    assert!(f1.document_revision > f0.document_revision);

    // Undo updates revision to exact authoritative Document::revision().
    session.undo();
    let f2 = session.viewport_frame(1, 10, 0, 80);
    assert_eq!(f2.document_revision, session.document().revision());
    assert_ne!(f2.document_revision, f1.document_revision);

    // Redo updates revision again.
    session.redo();
    let f3 = session.viewport_frame(1, 10, 0, 80);
    assert_eq!(f3.document_revision, session.document().revision());
    assert_ne!(f3.document_revision, f2.document_revision);
}

#[test]
fn session_applies_manifest_editor_config_for_indent_comments_and_brackets() {
    let go_session = EditorSession::from_document(
        Document::from_text("package main\nfunc main() {}\n")
            .with_path(std::path::PathBuf::from("cmd/main.go")),
    );
    assert_eq!(go_session.language_pack_id(), Some("go"));
    assert!(
        go_session.indent_style().use_tabs,
        "Go manifest specifies useTabs: true"
    );
    assert_eq!(go_session.indent_style().size, 4);
    let go_cfg = go_session.editor_config().expect("go editor_config");
    assert_eq!(go_cfg.line_comment.as_deref(), Some("//"));
    assert!(!go_cfg.brackets.is_empty());

    let mut lua_session = EditorSession::from_document(
        Document::from_text("local x = 1\n").with_path(std::path::PathBuf::from("init.lua")),
    );
    assert!(!lua_session.indent_style().use_tabs);
    assert_eq!(lua_session.indent_style().size, 2);
    assert!(toggle_line_comment(&mut lua_session));
    assert!(lua_session.document().text().starts_with("-- local x = 1"));
}

#[test]
fn configurable_tab_width_2_4_8_updates_display_width_visual_columns_and_editorconfig() {
    let mut session = EditorSession::from_text("\tlet x = 1;\nab\tc");

    for (tab_width, expected_line1_w, expected_line2_col) in
        [(2_u8, 12, 5), (4_u8, 14, 5), (8_u8, 18, 9)]
    {
        session.set_tab_size(tab_width);
        let frame = session.viewport_frame(1, 5, 0, 80);
        assert_eq!(frame.tab_size, tab_width);
        assert_eq!(frame.lines[0].display_width, expected_line1_w);
        // Line 2 is `ab\tc`: column 4 (after `\t`) snaps to next tab stop multiple + 1.
        assert_eq!(
            session.visual_column_at(EditorPosition::new(2, 4)),
            expected_line2_col
        );
    }

    let props = EditorConfigProps {
        indent_style: Some("tab".to_owned()),
        indent_size: Some(4),
        tab_width: Some(8),
        end_of_line: Some("crlf".to_owned()),
        ..EditorConfigProps::default()
    };
    session.apply_editorconfig(&props);
    assert!(session.indent_style().use_tabs);
    assert_eq!(session.indent_style().size, 4);
    assert_eq!(session.tab_size(), 8);
    assert_eq!(session.line_ending(), LineEnding::Crlf);

    // Changing visual tab_size directly must preserve an explicit indent_size.
    session.set_tab_size(6);
    assert_eq!(session.tab_size(), 6);
    assert_eq!(session.indent_style().size, 4);
}

#[test]
fn viewport_frame_flags_rtl_lines_and_trojan_source_findings() {
    let src = "const ok = 1;\nconst rtl = \"مرحبا\";\nconst bad = \"\u{202E}admin\";\n";
    let session = EditorSession::from_text(src);
    let frame = session.viewport_frame(1, 10, 0, 120);
    assert!(!frame.lines[0].has_rtl);
    assert!(frame.lines[1].has_rtl);
    assert!(!frame.lines[2].has_rtl);
    assert_eq!(frame.text_safety_findings.len(), 1);
    assert_eq!(frame.text_safety_findings[0].line_number, 3);
    assert_eq!(frame.text_safety_findings[0].code_point, "U+202E");
}
