//! Buffer settings, syntax/structure inspection, Vim mode, and spell-check commands for Super-Editor.

use super::derived::schedule_derived_and_reparse;
use super::join_err;
use super::types::{DecorationInputDto, FrameWindowArgs, frame_for_window};
use crate::StandaloneBridgeState;
use dc_core::{DcResult, default_config_dir};
use dc_editor_core::{
    BracketColorSpan, Decoration, EditorPosition, EnclosingBlockRange, EncodingKind, FoldRange,
    IndentStyle, LanguageId, LineEnding, RecentEditEntry, SpellIssue, StickyLine, SymbolNode,
    ViewportFrame, VimKeyInput, VimKeyResponse, add_user_spell_word, check_session_spelling,
    complete_words, compute_fold_ranges, compute_fold_ranges_windowed, compute_sticky_lines,
    extract_structure_outline, load_user_spell_dictionary, minimap_slice_from_rope,
    parse_syntax_tree,
};
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub async fn editor_set_read_only(
    buffer_id: String,
    read_only: bool,
    window: Option<FrameWindowArgs>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            session.set_read_only(read_only);
            Ok(frame_for_window(session, window.as_ref()))
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_reopen_with_encoding(
    buffer_id: String,
    encoding: EncodingKind,
    window: Option<FrameWindowArgs>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            session.reopen_with_encoding(encoding)?;
            Ok(frame_for_window(session, window.as_ref()))
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_set_save_encoding(
    buffer_id: String,
    encoding: EncodingKind,
    window: Option<FrameWindowArgs>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            session.set_encoding(encoding);
            Ok(frame_for_window(session, window.as_ref()))
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_set_eol(
    buffer_id: String,
    line_ending: LineEnding,
    window: Option<FrameWindowArgs>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            session.set_line_ending(line_ending);
            Ok(frame_for_window(session, window.as_ref()))
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_set_indent_style(
    buffer_id: String,
    indent_style: IndentStyle,
    tab_size: Option<u8>,
    window: Option<FrameWindowArgs>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            session.set_indent_style(indent_style);
            if let Some(ts) = tab_size {
                session.set_tab_size(ts);
            }
            Ok(frame_for_window(session, window.as_ref()))
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_set_language(
    buffer_id: String,
    language: LanguageId,
    window: Option<FrameWindowArgs>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let buf_id_for_sched = buffer_id.clone();

    let frame = tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            session.set_language(language);
            Ok(frame_for_window(session, window.as_ref()))
        })
    })
    .await
    .map_err(join_err)??;

    schedule_derived_and_reparse(
        Arc::clone(&state.editors),
        derived_hub,
        buf_id_for_sched,
        true,
    );
    Ok(frame)
}

#[tauri::command]
pub async fn editor_set_decorations(
    buffer_id: String,
    owner: String,
    items: Vec<DecorationInputDto>,
    window: Option<FrameWindowArgs>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            let mut decos = Vec::with_capacity(items.len());
            for item in items {
                let start = session
                    .document()
                    .pos_to_char(EditorPosition::new(item.start_line, item.start_col));
                let end = session
                    .document()
                    .pos_to_char(EditorPosition::new(item.end_line, item.end_col));
                let mut deco = Decoration::new(owner.clone(), item.kind, start, end.max(start));
                if let Some(msg) = item.message {
                    deco = deco.with_message(msg);
                }
                if let Some(gutter) = item.gutter {
                    deco = deco.with_gutter(gutter);
                }
                if item.whole_line {
                    deco = deco.with_whole_line(true);
                }
                decos.push(deco);
            }
            session.decorations_mut().set_owner(&owner, decos);
            Ok(frame_for_window(session, window.as_ref()))
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_toggle_fold(
    buffer_id: String,
    start_line: usize,
    collapsed_starts: Option<Vec<usize>>,
    window: Option<FrameWindowArgs>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            if let Some(starts) = collapsed_starts {
                session.set_collapsed_folds(starts);
            } else {
                let _ = session.toggle_fold(start_line);
            }
            Ok(frame_for_window(session, window.as_ref()))
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_get_minimap_slice(
    buffer_id: String,
    max_samples: Option<usize>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<Vec<String>> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        let rope =
            editors.with_session(&buffer_id, |session| Ok(session.document().rope().clone()))?;
        Ok(minimap_slice_from_rope(&rope, max_samples.unwrap_or(280)))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_get_viewport_brackets(
    buffer_id: String,
    first_line: usize,
    visible_rows: usize,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<Vec<BracketColorSpan>> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            Ok(session.viewport_bracket_colors(first_line, visible_rows))
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_complete_words(
    buffer_id: String,
    prefix: String,
    limit: Option<usize>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<Vec<String>> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            let items = complete_words(session.document(), &prefix, limit.unwrap_or(16));
            Ok(items.into_iter().map(|i| i.label).collect())
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_get_buffer_outline(
    buffer_id: String,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<Vec<SymbolNode>> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        let (rope, lang, profile) = editors.with_session(&buffer_id, |session| {
            Ok((
                session.document().rope().clone(),
                session.language(),
                session.large_file_profile(),
            ))
        })?;
        if profile.disable_treesitter {
            return Ok(Vec::new());
        }
        Ok(extract_structure_outline(&rope.to_string(), lang))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_get_buffer_folds(
    buffer_id: String,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<Vec<FoldRange>> {
    let editors = Arc::clone(&state.editors);
    let (first_line, visible_rows, _, _) = state.derived_hub.window_for(&buffer_id);
    tokio::task::spawn_blocking(move || {
        let (rope, lang, profile) = editors.with_session(&buffer_id, |session| {
            Ok((
                session.document().rope().clone(),
                session.language(),
                session.large_file_profile(),
            ))
        })?;
        if profile.disable_folding {
            return Ok(Vec::new());
        }
        if profile.viewport_folds_only {
            return Ok(compute_fold_ranges_windowed(
                &rope,
                lang,
                first_line,
                visible_rows,
            ));
        }
        Ok(compute_fold_ranges(&rope.to_string(), lang))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_get_outline(text: String, language: LanguageId) -> DcResult<Vec<SymbolNode>> {
    tokio::task::spawn_blocking(move || extract_structure_outline(&text, language))
        .await
        .map_err(join_err)
}

#[tauri::command]
pub async fn editor_get_folds(text: String, language: LanguageId) -> DcResult<Vec<FoldRange>> {
    tokio::task::spawn_blocking(move || compute_fold_ranges(&text, language))
        .await
        .map_err(join_err)
}

#[tauri::command]
pub async fn editor_get_sticky_lines(
    text: String,
    language: LanguageId,
    top_line: usize,
    max_sticky: Option<usize>,
) -> DcResult<Vec<StickyLine>> {
    tokio::task::spawn_blocking(move || {
        let tree = parse_syntax_tree(&text, language);
        compute_sticky_lines(&tree, top_line, max_sticky.unwrap_or(5))
    })
    .await
    .map_err(join_err)
}

#[tauri::command]
pub async fn editor_get_enclosing_block(
    state: State<'_, StandaloneBridgeState>,
    buffer_id: String,
    position: EditorPosition,
) -> DcResult<Option<EnclosingBlockRange>> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            Ok(session.enclosing_block_at(position))
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_get_recent_edits(
    state: State<'_, StandaloneBridgeState>,
    buffer_id: String,
    limit: Option<usize>,
) -> DcResult<Vec<RecentEditEntry>> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            Ok(session.recent_edits(limit.unwrap_or(8)))
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_vim_set_enabled(
    buffer_id: String,
    enabled: bool,
    window: Option<FrameWindowArgs>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<ViewportFrame> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            session.set_vim_enabled(enabled);
            Ok(frame_for_window(session, window.as_ref()))
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_vim_key(
    buffer_id: String,
    input: VimKeyInput,
    window: Option<FrameWindowArgs>,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<VimKeyResponse> {
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let buf_id_for_sched = buffer_id.clone();

    let (response, mutated) = tokio::task::spawn_blocking(move || {
        let (first_line, visible_rows, first_col, visible_cols, view_id) = match window.as_ref() {
            Some(win) => win.resolve(),
            None => (1, 60, 0, 240, None),
        };

        editors.with_session(&buffer_id, |session| {
            let before_rev = session.document().revision();
            let resp = session.with_view(view_id, |s| {
                s.handle_vim_key(&input, first_line, visible_rows, first_col, visible_cols)
            });
            let did_mutate = session.document().revision() != before_rev;
            Ok((resp, did_mutate))
        })
    })
    .await
    .map_err(join_err)??;

    if mutated {
        schedule_derived_and_reparse(
            Arc::clone(&state.editors),
            derived_hub,
            buf_id_for_sched,
            false,
        );
    }
    Ok(response)
}

#[tauri::command]
pub async fn editor_check_spelling(
    buffer_id: String,
    first_line: usize,
    last_line: usize,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<Vec<SpellIssue>> {
    let editors = Arc::clone(&state.editors);
    let cfg_dir = default_config_dir();
    tokio::task::spawn_blocking(move || {
        let user_words = load_user_spell_dictionary(&cfg_dir).unwrap_or_default();
        editors.with_session(&buffer_id, |session| {
            Ok(check_session_spelling(
                session,
                first_line,
                last_line,
                &user_words,
                session.ignored_spell_words(),
            ))
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_spell_add_word(word: String) -> DcResult<Vec<String>> {
    let cfg_dir = default_config_dir();
    tokio::task::spawn_blocking(move || add_user_spell_word(&cfg_dir, &word))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_spell_ignore_word(
    buffer_id: String,
    word: String,
    state: State<'_, StandaloneBridgeState>,
) -> DcResult<bool> {
    let editors = Arc::clone(&state.editors);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            session.ignore_spell_word(&word);
            Ok(true)
        })
    })
    .await
    .map_err(join_err)?
}
