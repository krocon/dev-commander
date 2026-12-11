//! Shared Rust <-> TypeScript editor engine conformance test runner (Prompt 021 Requirement E).
//!
//! Reads `tests/conformance/editor-engine-conformance.json` and executes every vector
//! against `dc_editor_core::EditorSession`, `evaluate_large_file_profile` and
//! `Document::text_context`.
//! The exact same JSON file is executed against `InMemoryEditorBackend` in Vitest
//! (`apps/ide/src/app/editor-engine-conformance.spec.ts`).

use std::path::PathBuf;

use dc_editor_core::{
    Document, EditorPosition, EditorSession, LargeFileTier, MoveDirection, MoveGranularity,
    TextContextLimits, TextContextSlice, evaluate_large_file_profile,
};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConformanceSuite {
    schema_version: u32,
    large_file_profile_vectors: Vec<LargeFileProfileVector>,
    text_context_vectors: Vec<TextContextVector>,
    tag_depth_vectors: Vec<TagDepthVector>,
    session_cases: Vec<SessionCase>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TagDepthVector {
    name: String,
    text: String,
    lines: Vec<usize>,
    expected: Vec<u8>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TextContextVector {
    name: String,
    text: String,
    position: Option<EditorPosition>,
    limits: TextContextLimits,
    expected: TextContextSlice,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LargeFileProfileVector {
    name: String,
    byte_len: usize,
    line_count: usize,
    max_line_chars: usize,
    expected: ExpectedLargeFileProfile,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExpectedLargeFileProfile {
    tier: String,
    active: bool,
    async_treesitter: bool,
    disable_treesitter: bool,
    disable_full_text_sync: bool,
    disable_lsp_sync: bool,
    disable_semantic_tokens: bool,
    disable_folding: bool,
    disable_brackets: bool,
    disable_minimap: bool,
    disable_word_wrap: bool,
    disable_live_linting: bool,
    viewport_folds_only: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SessionCase {
    name: String,
    path: String,
    initial_text: Option<String>,
    repeat_char: Option<String>,
    repeat_count: Option<usize>,
    #[serde(default)]
    steps: Vec<SessionStep>,
    frame_request: Option<FrameRequestSpec>,
    expect: SessionExpect,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum SessionStep {
    SetCaret {
        line: usize,
        column: usize,
    },
    AddCaret {
        line: usize,
        column: usize,
    },
    SetSelection {
        anchor: PosSpec,
        head: PosSpec,
    },
    MoveCarets {
        direction: MoveDirection,
        granularity: MoveGranularity,
        #[serde(default)]
        extend: bool,
    },
    InsertText {
        text: String,
    },
    InsertWithAutoClose {
        text: String,
    },
    InsertNewline,
    DeleteBackward,
    DeleteForward,
    Undo,
    Redo,
    #[serde(rename_all = "camelCase")]
    ToggleFold {
        start_line: usize,
    },
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FrameRequestSpec {
    first_line: usize,
    visible_rows: usize,
    first_col: usize,
    visible_cols: usize,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PosSpec {
    line: usize,
    column: usize,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BracketPairSpec {
    open: PosSpec,
    close: PosSpec,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SessionExpect {
    text: Option<String>,
    caret: Option<PosSpec>,
    anchor: Option<PosSpec>,
    virtual_col: Option<usize>,
    caret_count: Option<usize>,
    dirty: Option<bool>,
    total_lines: Option<usize>,
    total_bytes: Option<usize>,
    min_revision: Option<u64>,
    tier: Option<String>,
    matching_bracket: Option<BracketPairSpec>,
    min_viewport_brackets: Option<usize>,
    first_col: Option<usize>,
    first_line_text_len: Option<usize>,
    first_line_raw_len: Option<usize>,
    max_line_cols: Option<usize>,
    folded_line_starts: Option<Vec<usize>>,
    max_visible_lines: Option<usize>,
}

fn load_suite() -> ConformanceSuite {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let suite_path = manifest_dir
        .join("..")
        .join("..")
        .join("tests")
        .join("conformance")
        .join("editor-engine-conformance.json");
    let raw = std::fs::read_to_string(&suite_path)
        .unwrap_or_else(|err| panic!("failed to read {}: {err}", suite_path.display()));
    let suite: ConformanceSuite = serde_json::from_str(&raw)
        .unwrap_or_else(|err| panic!("failed to parse {}: {err}", suite_path.display()));
    assert_eq!(suite.schema_version, 1);
    suite
}

fn tier_to_str(tier: LargeFileTier) -> &'static str {
    match tier {
        LargeFileTier::Standard => "standard",
        LargeFileTier::Elevated => "elevated",
        LargeFileTier::Large => "large",
        LargeFileTier::Extreme => "extreme",
    }
}

#[test]
fn conformance_large_file_profile_matrix() {
    let suite = load_suite();
    assert!(
        !suite.large_file_profile_vectors.is_empty(),
        "largeFileProfileVectors must not be empty"
    );

    for vec in &suite.large_file_profile_vectors {
        let actual = evaluate_large_file_profile(vec.byte_len, vec.line_count, vec.max_line_chars);
        let exp = &vec.expected;
        assert_eq!(tier_to_str(actual.tier), exp.tier, "case {} tier", vec.name);
        assert_eq!(actual.active, exp.active, "case {} active", vec.name);
        assert_eq!(
            actual.async_treesitter, exp.async_treesitter,
            "case {} async_treesitter",
            vec.name
        );
        assert_eq!(
            actual.disable_treesitter, exp.disable_treesitter,
            "case {} disable_treesitter",
            vec.name
        );
        assert_eq!(
            actual.disable_full_text_sync, exp.disable_full_text_sync,
            "case {} disable_full_text_sync",
            vec.name
        );
        assert_eq!(
            actual.disable_lsp_sync, exp.disable_lsp_sync,
            "case {} disable_lsp_sync",
            vec.name
        );
        assert_eq!(
            actual.disable_semantic_tokens, exp.disable_semantic_tokens,
            "case {} disable_semantic_tokens",
            vec.name
        );
        assert_eq!(
            actual.disable_folding, exp.disable_folding,
            "case {} disable_folding",
            vec.name
        );
        assert_eq!(
            actual.disable_brackets, exp.disable_brackets,
            "case {} disable_brackets",
            vec.name
        );
        assert_eq!(
            actual.disable_minimap, exp.disable_minimap,
            "case {} disable_minimap",
            vec.name
        );
        assert_eq!(
            actual.disable_word_wrap, exp.disable_word_wrap,
            "case {} disable_word_wrap",
            vec.name
        );
        assert_eq!(
            actual.disable_live_linting, exp.disable_live_linting,
            "case {} disable_live_linting",
            vec.name
        );
        assert_eq!(
            actual.viewport_folds_only, exp.viewport_folds_only,
            "case {} viewport_folds_only",
            vec.name
        );
    }
}

#[test]
fn conformance_text_context_vectors() {
    let suite = load_suite();
    assert!(
        !suite.text_context_vectors.is_empty(),
        "textContextVectors must not be empty"
    );

    for vec in &suite.text_context_vectors {
        let doc = Document::from_text(&vec.text);
        assert_eq!(
            doc.text_context(vec.position, vec.limits),
            vec.expected,
            "text context mismatch for vector '{}'",
            vec.name
        );
    }
}

#[test]
fn conformance_tag_depth_vectors() {
    let suite = load_suite();
    assert!(
        !suite.tag_depth_vectors.is_empty(),
        "tagDepthVectors must not be empty"
    );

    for vec in &suite.tag_depth_vectors {
        assert_eq!(
            dc_editor_core::tag_depths_for_lines(&vec.text, &vec.lines),
            vec.expected,
            "tag depth mismatch for vector '{}'",
            vec.name
        );
    }
}

#[test]
fn conformance_editor_session_cases() {
    let suite = load_suite();
    assert!(
        !suite.session_cases.is_empty(),
        "sessionCases must not be empty"
    );

    for case in &suite.session_cases {
        let initial = match (&case.initial_text, &case.repeat_char, case.repeat_count) {
            (Some(t), _, _) => t.clone(),
            (None, Some(ch), Some(n)) => ch.repeat(n),
            _ => String::new(),
        };
        let doc = Document::from_text(&initial).with_path(PathBuf::from(&case.path));
        let mut session = EditorSession::from_document(doc);

        for step in &case.steps {
            match step {
                SessionStep::SetCaret { line, column } => {
                    session.set_caret(EditorPosition::new(*line, *column));
                }
                SessionStep::AddCaret { line, column } => {
                    session.add_caret(EditorPosition::new(*line, *column));
                }
                SessionStep::SetSelection { anchor, head } => {
                    session.set_selection(
                        EditorPosition::new(anchor.line, anchor.column),
                        EditorPosition::new(head.line, head.column),
                    );
                }
                SessionStep::MoveCarets {
                    direction,
                    granularity,
                    extend,
                } => {
                    session.move_carets(*direction, *granularity, *extend);
                }
                SessionStep::InsertText { text } => {
                    session.insert_text(text);
                }
                SessionStep::InsertWithAutoClose { text } => {
                    if let Some(ch) = text.chars().next() {
                        session.insert_with_auto_close(ch);
                    }
                }
                SessionStep::InsertNewline => {
                    session.insert_newline();
                }
                SessionStep::DeleteBackward => {
                    session.delete_backward();
                }
                SessionStep::DeleteForward => {
                    session.delete_forward();
                }
                SessionStep::Undo => {
                    session.undo();
                }
                SessionStep::Redo => {
                    session.redo();
                }
                SessionStep::ToggleFold { start_line } => {
                    session.toggle_fold(*start_line);
                }
            }
        }

        let req = case.frame_request.as_ref();
        let frame = session.viewport_frame(
            req.map_or(1, |r| r.first_line),
            req.map_or(40, |r| r.visible_rows),
            req.map_or(0, |r| r.first_col),
            req.map_or(240, |r| r.visible_cols),
        );

        let exp = &case.expect;
        if let Some(ref expected_text) = exp.text {
            assert_eq!(
                session.document().text(),
                *expected_text,
                "case {} text mismatch",
                case.name
            );
        }
        if let Some(ref c) = exp.caret {
            assert_eq!(
                frame.caret,
                EditorPosition::new(c.line, c.column),
                "case {} caret mismatch",
                case.name
            );
        }
        if let Some(ref a) = exp.anchor {
            assert_eq!(
                frame.carets[0].anchor,
                EditorPosition::new(a.line, a.column),
                "case {} anchor mismatch",
                case.name
            );
        }
        if let Some(vcol) = exp.virtual_col {
            assert_eq!(
                frame.carets[0].virtual_col,
                Some(vcol),
                "case {} virtualCol mismatch",
                case.name
            );
        }
        if let Some(count) = exp.caret_count {
            assert_eq!(frame.carets.len(), count, "case {} caretCount", case.name);
        }
        if let Some(dirty) = exp.dirty {
            assert_eq!(frame.dirty, dirty, "case {} dirty", case.name);
        }
        if let Some(total_lines) = exp.total_lines {
            assert_eq!(
                frame.total_lines, total_lines,
                "case {} totalLines",
                case.name
            );
        }
        if let Some(total_bytes) = exp.total_bytes {
            assert_eq!(
                frame.total_bytes, total_bytes,
                "case {} totalBytes",
                case.name
            );
        }
        if let Some(min_rev) = exp.min_revision {
            assert!(
                frame.document_revision >= min_rev,
                "case {} revision {} < {}",
                case.name,
                frame.document_revision,
                min_rev
            );
        }
        if let Some(ref tier) = exp.tier {
            assert_eq!(
                tier_to_str(frame.large_file_profile.tier),
                tier,
                "case {} tier",
                case.name
            );
        }
        if let Some(ref pair) = exp.matching_bracket {
            let actual = frame
                .matching_bracket
                .unwrap_or_else(|| panic!("case {} expected matchingBracket", case.name));
            assert_eq!(
                actual.open,
                EditorPosition::new(pair.open.line, pair.open.column),
                "case {} matchingBracket.open",
                case.name
            );
            assert_eq!(
                actual.close,
                EditorPosition::new(pair.close.line, pair.close.column),
                "case {} matchingBracket.close",
                case.name
            );
        }
        if let Some(min_brackets) = exp.min_viewport_brackets {
            assert!(
                frame.viewport_brackets.len() >= min_brackets,
                "case {} viewportBrackets {} < {}",
                case.name,
                frame.viewport_brackets.len(),
                min_brackets
            );
        }
        if let Some(first_col) = exp.first_col {
            assert_eq!(frame.first_col, first_col, "case {} firstCol", case.name);
        }
        if let Some(len) = exp.first_line_text_len {
            assert_eq!(
                frame.lines[0].text.chars().count(),
                len,
                "case {} firstLineTextLen",
                case.name
            );
        }
        if let Some(raw_len) = exp.first_line_raw_len {
            assert_eq!(
                frame.lines[0].raw_length, raw_len,
                "case {} firstLineRawLen",
                case.name
            );
        }
        if let Some(max_cols) = exp.max_line_cols {
            assert_eq!(
                frame.max_line_cols, max_cols,
                "case {} maxLineCols",
                case.name
            );
        }
        if let Some(ref folded) = exp.folded_line_starts {
            assert_eq!(
                frame.folded_line_starts, *folded,
                "case {} foldedLineStarts",
                case.name
            );
        }
        if let Some(max_vis) = exp.max_visible_lines {
            assert!(
                frame.total_visible_lines <= max_vis,
                "case {} totalVisibleLines {} > {}",
                case.name,
                frame.total_visible_lines,
                max_vis
            );
        }
    }
}
