//! Bridges persisted [`BookmarkStore`] entries with live in-memory [`EditorSession`]
//! line tracking (Design 040).
//!
//! Keeps keystrokes completely free of extra IPCs and disk writes:
//! - Opening/reloading a buffer seeds `EditorSession::sync_tracked_bookmarks`.
//! - Saving a buffer flushes any shifted bookmark lines atomically to `bookmarks.json`.
//! - Bookmark CRUD commands flush shifted lines first and re-seed open sessions after mutating.

use dc_core::BookmarkStore;
use dc_editor_core::{EditorSession, EditorSessionStore, TrackedBookmarkLine};
use std::path::Path;
use std::sync::Arc;

pub(crate) fn paths_match(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    if let (Ok(ca), Ok(cb)) = (dc_core::canonicalize(a), dc_core::canonicalize(b)) {
        return ca == cb;
    }
    false
}

fn bookmark_path_matches_session(session_path: &Path, bookmark_path: &str) -> bool {
    paths_match(session_path, Path::new(bookmark_path))
}

/// Loads persisted bookmarks for `file_path` from `BookmarkStore` and seeds `session`'s
/// in-memory line tracker.
pub(crate) fn seed_session_bookmarks(
    session: &mut EditorSession,
    file_path: &Path,
    config_dir: &Path,
) {
    let store = BookmarkStore::new(config_dir);
    let Ok(all) = store.list_bookmarks() else {
        return;
    };
    let tracked: Vec<TrackedBookmarkLine> = all
        .into_iter()
        .filter(|entry| bookmark_path_matches_session(file_path, &entry.file_path))
        .map(|entry| TrackedBookmarkLine {
            id: entry.id,
            line: entry.line,
        })
        .collect();
    session.sync_tracked_bookmarks(tracked);
}

/// Persists any shifted tracked bookmark lines for `file_path` to `BookmarkStore` in a single
/// atomic write and clears the session's dirty bookmark flag.
pub(crate) fn persist_session_bookmarks_if_dirty(
    session: &mut EditorSession,
    file_path: &Path,
    config_dir: &Path,
) {
    if !session.has_dirty_tracked_bookmarks() {
        return;
    }
    let updates: Vec<(String, usize)> = session
        .tracked_bookmarks()
        .iter()
        .map(|entry| (entry.id.clone(), entry.line))
        .collect();
    if updates.is_empty() {
        session.mark_tracked_bookmarks_persisted();
        return;
    }
    let store = BookmarkStore::new(config_dir);
    let Ok(all) = store.list_bookmarks() else {
        return;
    };
    // Group updates by stored canonical file_path string so macOS symlink/slash variations match.
    let mut matching_paths: Vec<String> = all
        .iter()
        .filter(|entry| bookmark_path_matches_session(file_path, &entry.file_path))
        .map(|entry| entry.file_path.clone())
        .collect();
    matching_paths.sort();
    matching_paths.dedup();

    let mut persisted_ok = true;
    for stored_path in matching_paths {
        if store.update_lines_for_file(&stored_path, &updates).is_err() {
            persisted_ok = false;
        }
    }
    if persisted_ok {
        session.mark_tracked_bookmarks_persisted();
    }
}

/// Flushes any dirty tracked bookmark lines on open editor sessions matching `file_path`
/// before a bookmark CRUD operation mutates `bookmarks.json`.
pub(crate) fn flush_open_session_bookmarks_for_path(
    editors: &Arc<EditorSessionStore>,
    file_path: &str,
    config_dir: &Path,
) {
    let target = Path::new(file_path);
    for (_, handle) in editors.snapshot_handles() {
        if let Ok(mut session) = handle.lock()
            && let Some(doc_path) = session.document().path().map(Path::to_path_buf)
            && paths_match(&doc_path, target)
        {
            persist_session_bookmarks_if_dirty(&mut session, &doc_path, config_dir);
        }
    }
}

/// Re-seeds open editor sessions matching `file_path` from `BookmarkStore` after a bookmark CRUD
/// mutation.
pub(crate) fn sync_open_sessions_for_path(
    editors: &Arc<EditorSessionStore>,
    file_path: &str,
    config_dir: &Path,
) {
    let target = Path::new(file_path);
    for (_, handle) in editors.snapshot_handles() {
        if let Ok(mut session) = handle.lock()
            && let Some(doc_path) = session.document().path().map(Path::to_path_buf)
            && paths_match(&doc_path, target)
        {
            seed_session_bookmarks(&mut session, &doc_path, config_dir);
        }
    }
}

/// Re-seeds all open editor sessions from `BookmarkStore` (used when a bookmark is modified or
/// removed by ID without a path argument).
pub(crate) fn sync_all_open_session_bookmarks(
    editors: &Arc<EditorSessionStore>,
    config_dir: &Path,
) {
    for (_, handle) in editors.snapshot_handles() {
        if let Ok(mut session) = handle.lock()
            && let Some(doc_path) = session.document().path().map(Path::to_path_buf)
        {
            seed_session_bookmarks(&mut session, &doc_path, config_dir);
        }
    }
}
