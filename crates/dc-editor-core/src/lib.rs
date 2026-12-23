//! Super-Editor Rust engine for Dev Commander.
//!
//! Derived from `krocon/editlicious` (MIT) (`ed-core`), modularized for IDE integration:
//! the engine owns rope buffers, encodings, undo/redo, multi-caret sessions, syntax highlighting,
//! search/replace, and edit-tracking decorations in Rust, sending only bounded `O(viewport)` frames
//! across IPC.

pub mod angular_template;
pub mod ast;
pub mod bookmarks;
pub mod brackets;
pub mod collab_hooks;
pub mod compare_apply;
pub mod compare_source;
pub mod deco;
pub mod document;
pub mod expected_type;
pub mod extras;
pub mod folding;
pub mod gutter;
pub mod highlight;
pub mod hippie;
pub mod language_pack;
pub mod language_pack_runners;
pub mod ops;
pub mod path_completion;
pub mod postfix;
pub mod read_only_encoding;
pub mod search;
pub mod semantic;
pub mod session;
pub mod snippets;
pub mod spellcheck;
pub mod ssr;
pub mod statement_complete;
pub mod sticky;
pub mod structured;
pub mod tag_depth;
pub mod text_context;
pub mod text_safety;
pub mod treesitter;
pub mod vim;
pub mod vscode_ops;
pub mod web_studio;

pub use angular_template::{
    AngularTemplateState, AngularViewportHighlighter, EmbeddedRegion, EmbeddedRegionKind,
    find_angular_regions_from_tree, tokenize_angular_template_line,
};
pub use ast::{
    AstNode, AstNodeKind, OccurrenceSpan, SelectionRange, SurroundKind, SymbolKind, SymbolNode,
    SyntaxTree, TagDepthSpan, auto_indent_lines, extend_selection, extract_structure_from_tree,
    extract_structure_outline, extract_tag_tree_spans, highlight_occurrences, move_statement_down,
    move_statement_up, parse_syntax_tree, reparse_after_edit, shrink_selection, surround_with,
};
pub use bookmarks::{BookmarkLineTracker, TrackedBookmarkLine};
pub use brackets::{
    BracketColorSpan, MatchingBracketPair, compute_bracket_color_spans, compute_linked_tag_edit,
    compute_viewport_brackets_and_match, find_matching_bracket,
};
pub use collab_hooks::CollabRopePatch;
pub use compare_apply::{
    CompareApplyOutcome, CompareApplyPlan, CompareApplyResult, CompareMinimalEdit,
    compute_minimal_line_edit,
};
pub use compare_source::{
    ClipboardText, CompareEol, CompareSide, CompareSource, MAX_COMPARE_LINES,
    MAX_COMPARE_TEXT_BYTES, check_compare_text_limits, classify_clipboard_text,
    count_compare_lines, detect_compare_eol,
};
pub use deco::{
    Bias, Decoration, DecorationKind, DecorationOnEdit, DecorationStore, EditMap, FrameDecoration,
};
pub use document::{
    CoalesceKind, Document, DocumentChangeRecord, DocumentMutationEvent, EditChange, EditDelta,
    EditTransaction, EditorPosition, EncodingKind, LineEnding, RecentEditEntry, UndoStack,
    decode_bytes, detect_line_ending, encode_text, save_rope_atomic,
};
pub use expected_type::{
    ExpectedTypeCategory, ExpectedTypeContextKind, ExpectedTypeHint, analyze_expected_type,
    classify_type_name, types_are_compatible, unwrap_type_wrappers,
};
pub use extras::{
    ColorSwatch, CommentStyle, CompletionItem, FrameColorSwatch, OwnedCommentStyle,
    SnippetExpansion, TabStop, comment_style_for, comment_style_for_session, complete_words,
    detect_runnable_script, expand_snippet, extract_css_colors, toggle_block_comment,
    toggle_line_comment,
};
pub use folding::{
    FoldKind, FoldRange, FoldingState, compute_fold_ranges, compute_fold_ranges_windowed,
};
pub use gutter::{
    GutterIconKind, GutterMarker, LineNumberMode, OverviewStripeKind, ScrollbarStripe,
    compute_gutter_display_number, compute_overview_stripes, extract_gutter_markers,
};
pub use highlight::{HighlightSpan, Highlighter, LanguageId, LexState, TokenKind, tokenize_line};
pub use hippie::{
    HippieCandidate, HippieCompletionResult, HippieCycleSession, collect_hippie_candidates,
};
pub use language_pack::{
    BUNDLED_WASM_PACK_IDS, CompiledLanguagePack, GrammarRuntimeKind, LanguageEditorConfig,
    LanguageFileAssociations, LanguageGrammarSpec, LanguagePackManifest, LanguagePackPayload,
    LanguagePackQuerySources, LanguagePackRegistry, LanguagePackSource, LanguagePackStatus,
    LanguagePackSuggestion, LanguagePackTestRunnerSpec, LanguageQueryPaths, MAX_WASM_GRAMMAR_BYTES,
    PackOutlineSymbol, capture_name_to_token_kind, decompress_wasm_bytes,
    detect_language_pack_id_for_path, editor_config_for_pack, extract_ast_nodes_with_pack_query,
    extract_folds_with_pack_query, extract_outline_symbols_for_pack,
    extract_outline_symbols_with_pack_query, get_or_load_wasm_pack, global_language_pack_registry,
    highlight_line_str_with_pack_query, highlight_line_with_pack_query, is_wasm_builtin_language,
    language_id_for_pack_id, list_language_packs, pack_id_for_language_id,
    parse_rope_with_wasm_pack, parse_str_with_wasm_pack, sha256_hex,
    suggest_language_pack_for_path, validate_declarative_runner_id,
    validate_declarative_runner_program, validate_language_pack_test_runner,
    validate_wasm_language_pack, with_wasm_parser,
};
pub use ops::{
    convert_indents, duplicate_line_or_selection, expand_word_selection, indent_lines, join_lines,
    reverse_lines, sort_lines, toggle_case, transpose_lines, unindent_lines,
};
pub use path_completion::{
    PathCompletionContext, PathCompletionItem, detect_path_completion_context,
    resolve_path_completions,
};
pub use postfix::{
    InjectedLanguageSpan, PostfixExpansion, detect_injected_languages, expand_postfix,
    expand_postfix_with_ast,
};
pub use read_only_encoding::{
    ASYNC_TREESITTER_MAX_BYTES, DEFAULT_LARGE_FILE_MAX_BYTES, DEFAULT_LARGE_FILE_MAX_LINES,
    ELEVATED_FILE_MAX_BYTES, ELEVATED_FILE_MAX_LINES, EXTREME_FILE_MAX_BYTES,
    EXTREME_FILE_MAX_LINES, EncodingConversionResult, EncodingLossIssue, ExtendedEncoding,
    LONG_LINE_FEATURE_THRESHOLD, LONG_LINE_WRAP_THRESHOLD, LargeFileGuardrailConfig,
    LargeFileGuardrailStatus, LargeFileProfile, LargeFileTier, ReadOnlyReason,
    SYNC_TREESITTER_MAX_BYTES, decode_with_encoding, detect_read_only_reason,
    encode_with_loss_check, evaluate_large_file_guardrails, evaluate_large_file_profile,
    is_library_readonly_path,
};
pub use search::{
    SearchMatch, SearchOptions, replace_all, replace_match, search_document, search_in_selection,
    search_rope,
};
pub use semantic::{
    CompletionCandidate, CompletionCaseSensitivity, CompletionFrecencyScorer, FrecencyEntry,
    MergedHighlightSpan, MoveSymbolFileUpdate, MoveSymbolPlan, ScoredCompletion,
    SemanticTokenLegend, SemanticTokenModifier, SemanticTokenSpan, SemanticTokenType,
    SemanticTokensEdit, SyntaxConversionResult, SyntaxConvertKind, apply_semantic_tokens_delta,
    convert_syntax, decode_semantic_tokens_data, merge_semantic_over_syntax, plan_move_symbol,
};
pub use session::{
    BatchTextEdit, Caret, EditorDerivedEvent, EditorSession, EditorSessionHandle,
    EditorSessionStore, FrameLine, FrameSpan, IndentStyle, ScrollOffset, ViewportFrame,
    grapheme_display_width, grapheme_display_width_with_tab, minimap_slice_from_rope,
    next_grapheme_col, prev_grapheme_col, slice_visible_columns,
};
pub use snippets::{
    LiveTemplateEntry, ParsedSnippet, SnippetContext, SnippetTabstopGroup, SnippetTabstopRange,
    load_user_live_templates, parse_snippet, save_user_live_templates,
};
pub use spellcheck::{
    SPELLCHECK_DICTIONARY_FILE, SpellIssue, add_user_spell_word, check_session_spelling,
    damerau_levenshtein, load_user_spell_dictionary, save_user_spell_dictionary,
};
pub use ssr::{SsrMatch, structural_replace, structural_search};
pub use statement_complete::{StatementCompletionEdit, complete_current_statement};
pub use sticky::{
    StickyLine, buffer_sticky_lines, compute_sticky_lines, compute_sticky_lines_from_ts,
};
pub use tag_depth::{
    MAX_TAG_DEPTH, MAX_TAG_DEPTH_LINES, TagLineDepths, buffer_tag_depths, tag_depths_for_lines,
};
pub use text_context::{
    MAX_TEXT_CONTEXT_HEAD_LINES, MAX_TEXT_CONTEXT_PART_CHARS, TextContextLimits, TextContextSlice,
};
pub use text_safety::{
    TextSafetyFinding, TextSafetyIssueKind, is_rtl_char, line_has_rtl, scan_line_text_safety,
};
pub use treesitter::{
    BackgroundParseJob, EnclosingBlockRange, IncrementalTsState, MAX_TREESITTER_BYTES,
    TsTextObjectKind, parse_rope_snapshot_cancellable, parse_with_tree_sitter,
    ts_compute_bracket_color_spans, ts_enclosing_block, ts_highlight_line, ts_language_for,
    ts_text_object_char_range,
};
pub use vim::{
    VimHostAction, VimKeyInput, VimKeyResponse, VimMode, VimState, VimStatusDto, process_vim_key,
};
pub use vscode_ops::{
    CaseTransformKind, MoveDirection, MoveGranularity, add_cursor_above, add_cursor_below,
    add_cursors_to_line_ends, add_selection_to_next_find_match, copy_lines_down, copy_lines_up,
    copy_selection_or_lines, cut_selection_or_lines, delete_lines, delete_word_left,
    delete_word_right, get_selected_texts, insert_line_above, insert_line_below,
    insert_with_auto_close, move_carets, move_lines_down, move_lines_up, paste_lines,
    remove_duplicate_lines, select_all_occurrences, skip_last_selection_to_next_find_match,
    toggle_caret_at, transform_case, trim_trailing_whitespace,
};
pub use web_studio::{
    SvgInspectInfo, balance_html_tag, expand_css_emmet, format_svg, inspect_svg, optimize_svg,
    wrap_with_emmet_abbreviation,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_bounded_viewport_frame_and_detects_crlf() {
        let session = EditorSession::from_text("line 1\r\nline 2\r\nline 3\r\nline 4");
        assert_eq!(session.line_ending(), LineEnding::Crlf);
        assert_eq!(session.line_count(), 4);

        let frame = session.viewport_frame(2, 2, 0, 120);
        assert_eq!(frame.total_lines, 4);
        assert_eq!(frame.lines.len(), 2);
        assert_eq!(frame.lines[0].line_number, 2);
        assert_eq!(frame.lines[0].text, "line 2");
        assert_eq!(frame.lines[1].line_number, 3);
        assert_eq!(frame.lines[1].text, "line 3");
    }

    #[test]
    fn decorations_track_edits_through_session_undo_and_redo() {
        let mut session = EditorSession::from_text("const foo = 1;\nconst bar = 2;");
        session.set_language(LanguageId::TypeScript);
        let (line2_start, _) = session.document().line_char_range(1);
        session.decorations_mut().add(
            Decoration::new(
                "lsp",
                DecorationKind::Error,
                line2_start + 6,
                line2_start + 9,
            )
            .with_message("cannot find bar"),
        );

        session.set_caret(EditorPosition::new(1, 1));
        session.insert_text("// header\n");
        let frame_after_insert = session.viewport_frame(1, 10, 0, 80);
        assert_eq!(frame_after_insert.decorations.len(), 1);
        assert_eq!(frame_after_insert.decorations[0].line_number, 3);

        assert!(session.undo());
        let frame_after_undo = session.viewport_frame(1, 10, 0, 80);
        assert_eq!(frame_after_undo.decorations.len(), 1);
        assert_eq!(frame_after_undo.decorations[0].line_number, 2);

        assert!(session.redo());
        let frame_after_redo = session.viewport_frame(1, 10, 0, 80);
        assert_eq!(frame_after_redo.decorations.len(), 1);
        assert_eq!(frame_after_redo.decorations[0].line_number, 3);
    }

    #[test]
    fn enclosing_block_resolves_ts_and_rust_functions_with_exact_rope_anchors() {
        let ts_src = "const a = 1;\n\nfunction computeSum(x: number, y: number): number {\n  const total = x + y;\n  return total;\n}\n\nconst b = 2;\n";
        let mut ts_session = EditorSession::from_text(ts_src);
        ts_session.set_language(LanguageId::TypeScript);
        let block = ts_session
            .enclosing_block_at(EditorPosition::new(4, 10))
            .expect("enclosing function block");
        assert_eq!(block.node_kind, "function_declaration");
        assert_eq!(block.start_line, 3);
        assert_eq!(block.start_column, 1);
        assert_eq!(block.end_line, 6);
        assert!(block.text.starts_with("function computeSum"));
        assert!(block.text.ends_with('}'));
        assert_eq!(&ts_src[block.start_byte..block.end_byte], block.text);

        let rs_src = "fn helper(n: i32) -> i32 {\n    if n > 0 {\n        n * 2\n    } else {\n        0\n    }\n}\n";
        let mut rs_session = EditorSession::from_text(rs_src);
        rs_session.set_language(LanguageId::Rust);
        let rs_block = rs_session
            .enclosing_block_at(EditorPosition::new(3, 10))
            .expect("enclosing rust block");
        assert_eq!(rs_block.node_kind, "if_expression");
        assert_eq!(
            &rs_src[rs_block.start_byte..rs_block.end_byte],
            rs_block.text
        );

        let mut plain = EditorSession::from_text("just plain text");
        plain.set_language(LanguageId::PlainText);
        assert!(
            plain
                .enclosing_block_at(EditorPosition::new(1, 3))
                .is_none()
        );
    }

    #[test]
    fn document_records_bounded_recent_edit_history_with_versions() {
        let mut session = EditorSession::from_text("const count = 1;\nconst next = 2;\n");
        session.set_caret(EditorPosition::new(1, 15));
        session.insert_text("0");
        session.set_caret(EditorPosition::new(2, 14));
        session.insert_text("5");

        let history = session.recent_edits(10);
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].start_line, 1);
        assert_eq!(history[0].new_text, "0");
        assert_eq!(history[1].start_line, 2);
        assert_eq!(history[1].new_text, "5");
        assert!(history[1].version > history[0].version);
        assert_eq!(history[1].version, session.document().revision());
    }
}
