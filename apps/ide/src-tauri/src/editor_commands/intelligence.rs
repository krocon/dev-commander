use super::helpers::{join_err, lock_err};
use crate::commands::{BackendState, app_config_dir};
use dc_core::DcResult;
use dc_editor_core::{
    BracketColorSpan, CompletionCandidate, CompletionCaseSensitivity, EditorPosition,
    EnclosingBlockRange, ExpectedTypeHint, FoldRange, HippieCompletionResult, IndentStyle,
    LanguageId, LiveTemplateEntry, ParsedSnippet, PathCompletionItem, RecentEditEntry,
    ScoredCompletion, SnippetContext, StatementCompletionEdit, SymbolNode, TextContextLimits,
    TextContextSlice, analyze_expected_type, collect_hippie_candidates, complete_current_statement,
    complete_words, compute_fold_ranges, compute_fold_ranges_windowed, extract_structure_outline,
    load_user_live_templates, minimap_slice_from_rope, parse_snippet, resolve_path_completions,
    save_user_live_templates,
};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub async fn editor_get_minimap_slice(
    buffer_id: String,
    max_samples: Option<usize>,
    state: State<'_, BackendState>,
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
    state: State<'_, BackendState>,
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
    state: State<'_, BackendState>,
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
    state: State<'_, BackendState>,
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
    state: State<'_, BackendState>,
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
pub async fn editor_rank_completions(
    language: String,
    prefix: String,
    candidates: Vec<CompletionCandidate>,
    case_sensitivity: Option<CompletionCaseSensitivity>,
    filter_non_matching: Option<bool>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<ScoredCompletion>> {
    let frecency = Arc::clone(&state.frecency);
    tokio::task::spawn_blocking(move || {
        let guard = frecency.lock().map_err(|_| lock_err())?;
        Ok(guard.rank_candidates_with_options(
            &language,
            &prefix,
            &candidates,
            case_sensitivity.unwrap_or_default(),
            filter_non_matching.unwrap_or(true),
        ))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_record_completion_selection(
    language: String,
    symbol: String,
    state: State<'_, BackendState>,
) -> DcResult<()> {
    let frecency = Arc::clone(&state.frecency);
    tokio::task::spawn_blocking(move || {
        let snapshot = {
            let mut guard = frecency.lock().map_err(|_| lock_err())?;
            guard.record_selection(&language, &symbol);
            guard.clone()
        };
        let dir = app_config_dir();
        let _ = snapshot.save_to_dir(&dir);
        Ok(())
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_reset_completion_frecency(state: State<'_, BackendState>) -> DcResult<()> {
    let frecency = Arc::clone(&state.frecency);
    tokio::task::spawn_blocking(move || {
        let snapshot = {
            let mut guard = frecency.lock().map_err(|_| lock_err())?;
            guard.clear();
            guard.clone()
        };
        let dir = app_config_dir();
        let _ = snapshot.save_to_dir(&dir);
        Ok(())
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_parse_snippet(
    body: String,
    context: SnippetContext,
    indent_style: Option<IndentStyle>,
) -> DcResult<ParsedSnippet> {
    tokio::task::spawn_blocking(move || {
        Ok(parse_snippet(
            &body,
            &context,
            indent_style.unwrap_or_default(),
        ))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_load_live_templates() -> DcResult<Vec<LiveTemplateEntry>> {
    tokio::task::spawn_blocking(move || {
        let dir = app_config_dir();
        Ok(load_user_live_templates(&dir))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_save_live_templates(templates: Vec<LiveTemplateEntry>) -> DcResult<()> {
    tokio::task::spawn_blocking(move || {
        let dir = app_config_dir();
        save_user_live_templates(&dir, &templates)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_expected_type(
    text: String,
    language: LanguageId,
    position: EditorPosition,
) -> DcResult<ExpectedTypeHint> {
    tokio::task::spawn_blocking(move || Ok(analyze_expected_type(&text, language, position)))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_complete_statement(
    text: String,
    language: LanguageId,
    position: EditorPosition,
    indent_style: Option<IndentStyle>,
) -> DcResult<StatementCompletionEdit> {
    tokio::task::spawn_blocking(move || {
        Ok(complete_current_statement(
            &text,
            language,
            position,
            indent_style.unwrap_or_default(),
        ))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_hippie_candidates(
    text: String,
    position: EditorPosition,
    other_buffers: Option<Vec<(String, String)>>,
    max_candidates: Option<usize>,
) -> DcResult<HippieCompletionResult> {
    tokio::task::spawn_blocking(move || {
        let others = other_buffers.unwrap_or_default();
        Ok(collect_hippie_candidates(
            &text,
            position,
            &others,
            max_candidates.unwrap_or(64),
        ))
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_path_completions(
    workspace_root: String,
    file_path: String,
    text: String,
    language: LanguageId,
    position: EditorPosition,
) -> DcResult<Vec<PathCompletionItem>> {
    tokio::task::spawn_blocking(move || {
        resolve_path_completions(
            &PathBuf::from(&workspace_root),
            &PathBuf::from(&file_path),
            &text,
            language,
            position,
        )
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_get_enclosing_block(
    buffer_id: String,
    position: EditorPosition,
    state: State<'_, BackendState>,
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

/// Bounded text excerpt (prefix/suffix around `position`, leading lines) for typing-driven
/// consumers such as AI inline completion, which must never pull the whole document over IPC.
/// Remote buffers are answered from the local mirror, so this adds no network roundtrip either.
#[tauri::command]
pub async fn editor_get_text_context(
    buffer_id: String,
    position: Option<EditorPosition>,
    limits: TextContextLimits,
    state: State<'_, BackendState>,
) -> DcResult<TextContextSlice> {
    let editors = if state.connection.is_remote() {
        state.connection.editor_mirror().store()
    } else {
        Arc::clone(&state.editors)
    };
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| {
            Ok(session.text_context(position, limits))
        })
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_get_recent_edits(
    buffer_id: String,
    limit: Option<usize>,
    state: State<'_, BackendState>,
) -> DcResult<Vec<RecentEditEntry>> {
    let editors = Arc::clone(&state.editors);
    let max_items = limit.unwrap_or(8).clamp(1, 16);
    tokio::task::spawn_blocking(move || {
        editors.with_session(&buffer_id, |session| Ok(session.recent_edits(max_items)))
    })
    .await
    .map_err(join_err)?
}
