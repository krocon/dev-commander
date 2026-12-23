//! Super-Editor part of the IPC contract export (`export_ipc_types`): the editor type
//! registrations and the fixtures for the bounded `editor_get_text_context` excerpt, the
//! `Compare with Clipboard` inputs (Prompt 036) and the
//! viewport-structure answers (sticky scope headers, HTML/XML tag depths).

use super::TypeCollector;
use dc_editor_core::{
    AstNodeKind, BracketColorSpan, ClipboardText, CompareApplyResult, CompareEol, CompareSource,
    Document, EditorDerivedEvent, EditorPosition, EditorSession, EditorSessionStore,
    EnclosingBlockRange, FoldKind, FoldRange, LargeFileProfile, LargeFileTier, MatchingBracketPair,
    ReadOnlyReason, RecentEditEntry, SearchMatch, SpellIssue, SsrMatch, StickyLine, TagLineDepths,
    TextContextLimits, TextContextSlice, TextSafetyFinding, TextSafetyIssueKind,
    TrackedBookmarkLine, ViewportFrame, VimHostAction, VimKeyInput, VimKeyResponse, VimMode,
    VimStatusDto, buffer_sticky_lines, buffer_tag_depths,
};
use dev_commander_ide_lib::ipc_dtos::BufferSummaryDto;

pub(super) fn register_types(c: &mut TypeCollector) {
    c.register::<BufferSummaryDto>();
    c.register::<EnclosingBlockRange>();
    c.register::<RecentEditEntry>();
    c.register::<TextContextLimits>();
    c.register::<TextContextSlice>();
    c.register::<ReadOnlyReason>();
    c.register::<CompareEol>();
    c.register::<CompareSource>();
    c.register::<CompareApplyResult>();
    c.register::<ClipboardText>();
    c.register::<AstNodeKind>();
    c.register::<StickyLine>();
    c.register::<TagLineDepths>();
    c.register::<TrackedBookmarkLine>();
    c.register::<ViewportFrame>();
    c.register::<EditorDerivedEvent>();
    c.register::<LargeFileTier>();
    c.register::<LargeFileProfile>();
    c.register::<MatchingBracketPair>();
    c.register::<BracketColorSpan>();
    c.register::<FoldKind>();
    c.register::<FoldRange>();
    c.register::<SearchMatch>();
    c.register::<SsrMatch>();
    c.register::<TextSafetyIssueKind>();
    c.register::<TextSafetyFinding>();
    c.register::<SpellIssue>();
    c.register::<VimMode>();
    c.register::<VimKeyInput>();
    c.register::<VimHostAction>();
    c.register::<VimStatusDto>();
    c.register::<VimKeyResponse>();
}

/// Request limits and the excerpt Rust really produces for them on the fixture session.
pub(super) fn text_context_fixtures(
    session: &EditorSession,
) -> (TextContextLimits, TextContextSlice) {
    let limits = TextContextLimits {
        max_prefix_chars: 4_000,
        max_suffix_chars: 1_500,
        head_lines: 1,
        head_max_chars: 400,
    };
    let position = EditorPosition { line: 2, column: 3 };
    (limits, session.text_context(Some(position), limits))
}

/// `editor_compare_source` / `clipboard_read_text` answers Rust really produces (Prompt 036): a
/// selection of a CRLF buffer and CRLF clipboard text, plus the empty clipboard.
pub(super) fn compare_fixtures() -> Result<serde_json::Value, String> {
    let mut session = EditorSession::from_text("one\r\ntwo\r\nthree\r\n");
    session.set_selection(
        EditorPosition { line: 2, column: 1 },
        EditorPosition { line: 4, column: 1 },
    );
    let source = session
        .compare_source()
        .map_err(|err| format!("compare fixture: {err:?}"))?;
    let apply_outcome = session
        .apply_compare_result(source.start, source.end, "two\r\n3\r\n", source.revision)
        .map_err(|err| format!("compare apply fixture: {err:?}"))?;
    let apply_result = CompareApplyResult {
        frame: session.viewport_frame(1, 20, 0, 120),
        end: apply_outcome.end,
        revision: apply_outcome.revision,
        changed: apply_outcome.changed,
        line_count: apply_outcome.line_count,
        byte_len: apply_outcome.byte_len,
        eol: apply_outcome.eol,
    };
    let clipboard = dc_editor_core::classify_clipboard_text("two\r\n3\r\n".to_string())
        .map_err(|err| format!("clipboard fixture: {err:?}"))?;
    serde_json::to_value(serde_json::json!({
        "source": source,
        "applyResult": apply_result,
        "clipboardText": clipboard,
        "clipboardEmpty": ClipboardText::Empty,
    }))
    .map_err(|err| format!("failed to serialize compare fixture: {err}"))
}

/// Sticky scope headers and tag depths Rust really produces for two small open buffers: the
/// headers above line 4 of a TypeScript class and the depths of lines 2-5 of an HTML page.
pub(super) fn structure_fixtures() -> Result<(Vec<StickyLine>, TagLineDepths), String> {
    let store = EditorSessionStore::new();
    let open = |id: &str, path: &str, text: &str| {
        let document = Document::from_text(text).with_path(path);
        store
            .insert(id.to_owned(), EditorSession::from_document(document))
            .map(|_| ())
            .map_err(|err| format!("structure fixture {id}: {err:?}"))
    };
    open(
        "buf-ts",
        "/workspace/greeter.ts",
        "export class Greeter {\n  greet(): string {\n    const name = 'x';\n    return name;\n  }\n}\n",
    )?;
    open(
        "buf-html",
        "/workspace/page.html",
        "<main>\n  <section>\n    <p>one</p>\n  </section>\n</main>\n",
    )?;
    let sticky = buffer_sticky_lines(&store, "buf-ts", 4, 5)
        .map_err(|err| format!("sticky fixture: {err:?}"))?;
    let depths = buffer_tag_depths(&store, "buf-html", &[2, 3, 4, 5])
        .map_err(|err| format!("tag depth fixture: {err:?}"))?;
    Ok((sticky, depths))
}
