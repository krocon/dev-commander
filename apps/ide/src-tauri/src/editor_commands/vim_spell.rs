use super::helpers::{FrameWindowArgs, frame_for_window, join_err, schedule_derived_and_reparse};
use crate::commands::{BackendState, app_config_dir};
use dc_core::DcResult;
use dc_editor_core::{
    SpellIssue, ViewportFrame, VimKeyInput, VimKeyResponse, add_user_spell_word,
    check_session_spelling, load_user_spell_dictionary,
};
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub async fn editor_vim_set_enabled(
    buffer_id: String,
    enabled: bool,
    window: Option<FrameWindowArgs>,
    state: State<'_, BackendState>,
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
    state: State<'_, BackendState>,
) -> DcResult<VimKeyResponse> {
    let editors = Arc::clone(&state.editors);
    let derived_hub = Arc::clone(&state.derived_hub);
    let lsp = Arc::clone(&state.lsp);
    let collab = Arc::clone(&state.collab_registry);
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
            let after_rev = session.document().revision();
            let did_mutate = after_rev != before_rev;
            if did_mutate {
                crate::collab_hooks::sync_session_mutations_lsp_and_collab(
                    &buffer_id, session, &lsp, &collab,
                );
            }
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
    state: State<'_, BackendState>,
) -> DcResult<Vec<SpellIssue>> {
    let editors = Arc::clone(&state.editors);
    let cfg_dir = app_config_dir();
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
    let cfg_dir = app_config_dir();
    tokio::task::spawn_blocking(move || add_user_spell_word(&cfg_dir, &word))
        .await
        .map_err(join_err)?
}

#[tauri::command]
pub async fn editor_spell_ignore_word(
    buffer_id: String,
    word: String,
    state: State<'_, BackendState>,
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
