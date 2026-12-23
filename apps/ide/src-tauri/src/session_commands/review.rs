use super::provisioning::spawn_managed_session_turn;
use super::runtime::{hub_store_dir, join_err, persist_and_emit};
use crate::acp_commands::reload_open_buffers_for_path;
use crate::commands::{BackendState, app_config_dir};
use crate::trust::require_trusted_workspace_or_active;
use dc_ai::{
    InlineReviewCommentRequest, ManagedAgentSession, MultiSessionStore, PatchReviewStatus,
    SessionReviewDiff, apply_accepted_markers_to_review_diff, apply_session_review_decision,
    compute_session_review_diff, format_inline_review_prompt,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub async fn agent_session_get_review_diff(
    workspace_root: String,
    session_id: String,
    state: State<'_, BackendState>,
) -> DcResult<SessionReviewDiff> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let dir = hub_store_dir(&app_config_dir());
    let ws = PathBuf::from(&workspace_root);
    let hub = Arc::clone(&state.session_hub);
    tokio::task::spawn_blocking(move || {
        let store = MultiSessionStore::new(dir);
        let mut sess = store.load_session(&ws, &session_id)?;
        let mut diff = compute_session_review_diff(
            &sess.id,
            Path::new(&sess.effective_root),
            sess.base_commit.as_deref(),
            sess.branch_name.as_deref(),
            sess.change_set.as_ref(),
        )?;
        apply_accepted_markers_to_review_diff(
            &mut diff,
            &sess.accepted_review_files,
            &sess.accepted_review_hunks,
        );
        if sess.changed_files_count != diff.files.len()
            || sess.additions != diff.total_additions
            || sess.deletions != diff.total_deletions
        {
            sess.changed_files_count = diff.files.len();
            sess.additions = diff.total_additions;
            sess.deletions = diff.total_deletions;
            persist_and_emit(&store, &hub, &mut sess);
        }
        Ok(diff)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn agent_session_apply_review_decision(
    workspace_root: String,
    session_id: String,
    file_path: String,
    hunk_id: Option<String>,
    decision: String,
    state: State<'_, BackendState>,
) -> DcResult<SessionReviewDiff> {
    require_trusted_workspace_or_active(Some(&workspace_root), &state)?;
    let status = match decision.trim().to_ascii_lowercase().as_str() {
        "accept" | "accepted" => PatchReviewStatus::Accepted,
        "reject" | "rejected" => PatchReviewStatus::Rejected,
        other => {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Invalid review decision `{other}` (expected 'accept' or 'reject')"),
            ));
        }
    };
    let dir = hub_store_dir(&app_config_dir());
    let ws = PathBuf::from(&workspace_root);
    let hub = Arc::clone(&state.session_hub);
    let editors = Arc::clone(&state.editors);
    let lsp = Arc::clone(&state.lsp);
    tokio::task::spawn_blocking(move || {
        let store = MultiSessionStore::new(dir);
        let mut sess = store.load_session(&ws, &session_id)?;
        let eff = PathBuf::from(&sess.effective_root);
        let normalized_path = file_path.trim().replace('\\', "/");
        apply_session_review_decision(
            &eff,
            sess.base_commit.as_deref(),
            &normalized_path,
            hunk_id.as_deref(),
            status,
            sess.change_set.as_mut(),
        )?;
        let abs = eff.join(&normalized_path);
        reload_open_buffers_for_path(&editors, &lsp, &abs, None);

        // Update persisted file-/hunk-level accept markers for visible review progress.
        match (status, hunk_id.as_deref()) {
            (PatchReviewStatus::Accepted, None) => {
                if !sess
                    .accepted_review_files
                    .iter()
                    .any(|f| f == &normalized_path)
                {
                    sess.accepted_review_files.push(normalized_path.clone());
                }
            }
            (PatchReviewStatus::Accepted, Some(hid)) => {
                let key = format!("{normalized_path}::{hid}");
                if !sess.accepted_review_hunks.iter().any(|h| h == &key) {
                    sess.accepted_review_hunks.push(key);
                }
            }
            (PatchReviewStatus::Rejected, None) => {
                sess.accepted_review_files.retain(|f| f != &normalized_path);
                let prefix = format!("{normalized_path}::");
                sess.accepted_review_hunks
                    .retain(|h| !h.starts_with(&prefix));
            }
            (PatchReviewStatus::Rejected, Some(hid)) => {
                sess.accepted_review_files.retain(|f| f != &normalized_path);
                let key = format!("{normalized_path}::{hid}");
                sess.accepted_review_hunks.retain(|h| h != &key && h != hid);
            }
            _ => {}
        }

        let mut diff = compute_session_review_diff(
            &sess.id,
            &eff,
            sess.base_commit.as_deref(),
            sess.branch_name.as_deref(),
            sess.change_set.as_ref(),
        )?;
        apply_accepted_markers_to_review_diff(
            &mut diff,
            &sess.accepted_review_files,
            &sess.accepted_review_hunks,
        );
        sess.accepted_review_files = diff.accepted_files.clone();
        sess.accepted_review_hunks = diff.accepted_hunks.clone();
        sess.changed_files_count = diff.files.len();
        sess.additions = diff.total_additions;
        sess.deletions = diff.total_deletions;
        persist_and_emit(&store, &hub, &mut sess);
        Ok(diff)
    })
    .await
    .map_err(join_err)?
}

#[tauri::command]
pub async fn agent_session_send_inline_comment(
    request: InlineReviewCommentRequest,
    state: State<'_, BackendState>,
) -> DcResult<ManagedAgentSession> {
    require_trusted_workspace_or_active(Some(&request.workspace_root), &state)?;
    if request.comment.trim().is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Inline review comment must not be empty",
        ));
    }
    let prompt = format_inline_review_prompt(&request);
    let dir = hub_store_dir(&app_config_dir());
    let ws = PathBuf::from(&request.workspace_root);
    let sid = request.session_id.clone();
    let session =
        tokio::task::spawn_blocking(move || MultiSessionStore::new(dir).load_session(&ws, &sid))
            .await
            .map_err(join_err)??;

    spawn_managed_session_turn(&state, session, prompt, true, None).await
}
