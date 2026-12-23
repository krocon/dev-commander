# Design 040 - Dynamic Bookmark Line-Tracking on Edits (3.3a)

> **Status:** Done (`2026-12-23`, verified by Rust unit tests, `perf:gate`, Vitest `mnemonic-bookmarks.spec.ts`, and real Tauri 2 Desktop E2E `e2e/desktop/mnemonic-bookmarks.spec.ts`)
> **Origin:** Explicit future enhancement from `prompts/039-mnemonic-bookmarks.design.md` Section 4.2 ("in-memory edit-delta line shifting inside `dc-editor-core` with debounced save on buffer save").

## 1. Goals & Non-Negotiable Constraints

1. **Zero extra IPCs per keystroke:** Preserves the strict `1.0` editor IPC / keystroke and `0` full-text IPC budgets (`e2e/desktop/editor-performance.spec.ts`, `pnpm perf:gate`).
2. **Zero disk writes while typing:** `bookmarks.json` is never written on keystrokes; shifted line numbers are persisted atomically on buffer save (`editor_save_file`) and flushed before any bookmark CRUD mutation on an open dirty buffer.
3. **Zero payload bloat on files without bookmarks:** `ViewportFrame::tracked_bookmarks` uses `#[serde(default, skip_serializing_if = "Vec::is_empty")]`, adding 0 bytes for files without bookmarks.
4. **Full edit & history fidelity:** Tracks edits across `apply_document_edits`, `undo`, `redo`, `replace_search_match`, `replace_search_all`, Vim operations, compare-with-clipboard apply, LSP workspace edits, Live Share `apply_collab_patches`, and external reloads (`reload_from_text`, `reopen_with_encoding`).
5. **Lossless Undo/Redo:** Snapshots bookmark positions per `Document::state_id` (bounded at 256 states, only allocated when a file has bookmarks) so deleting a bookmarked line and pressing Undo restores the exact original line even when multiple bookmarks collapsed during deletion.
6. **Desktop & Browser parity:** Implemented natively in `dc-editor-core` + `apps/ide/src-tauri` and mirrored in `InMemoryEditorBackend` for `pnpm start` and Vitest.

## 2. Line-Shifting Semantics

Each tracked bookmark anchors at column 1 (`line_start_char = doc.line_to_char(line - 1)`) of its current 1-based line:
- **Insert newline above line `L`:** `from < line_start_char` -> shifts down by inserted newline count.
- **Insert newline at column 1 of line `L`:** `from == to == line_start_char` -> mapped with `Bias::Right` so the bookmark follows the original line's code down to `L + 1`.
- **Insert text (no newline) at column 1 of line `L`, then press Enter at end of line `L`:** Anchor is re-snapped to column 1 of the resulting line after every edit, so typing on an empty bookmarked line and pressing Enter afterwards keeps the bookmark on line `L`.
- **Insert newline at column >= 2 of line `L`:** `from > line_start_char` -> stays on line `L`.
- **Delete lines above `L`:** Shifts up cleanly.
- **Delete line `L` itself:** Clamps safely to `[1, total_lines]` (never silently destroys a user's mnemonic bookmark); Undo restores exact line `L` from the `state_id` snapshot.

## 3. Dataflow & Persistence Architecture

- `crates/dc-core/src/bookmarks.rs`: adds `list_bookmarks_for_file` and atomic `update_lines_for_file`.
- `crates/dc-editor-core/src/bookmarks.rs`: adds `TrackedBookmarkLine` (`ts-rs`) and `BookmarkLineTracker` owned by `EditorSession`.
- `ViewportFrame.tracked_bookmarks`: returns live tracked bookmark lines in every existing frame response (0 extra IPCs).
- `apps/ide/src-tauri/src/editor_bookmarks.rs`:
  - `seed_session_bookmarks`: seeds open sessions from `BookmarkStore` on `editor_open_file` and `editor_reload_buffer`.
  - `persist_session_bookmarks_if_dirty`: flushes shifted lines atomically on `editor_save_file` (handling both normal save and Save As cleanly).
  - `flush_open_session_bookmarks_for_path` & `sync_open_sessions_for_path`: called by bookmark commands (`toggle_bookmark`, `set_line_bookmark_mnemonic`, `set_bookmark_mnemonic`, `remove_bookmark`) so CRUD on an unsaved edited file never reverts shifted in-memory lines.
- `packages/ide-workbench/src/search/search-replace.service.ts`: adds `applyTrackedBookmarkLines(filePath, tracked)` (pure in-memory signal update, no-op when lines already match).
- `apps/ide/src/app/workbench/services/workbench-editor-tabs.service.ts`: applies `frame.trackedBookmarks` on `onActiveEditorFrameChange` and reloads persisted bookmarks when discarding an unsaved dirty buffer on close.

## 4. Verification Plan

- Rust unit tests: `crates/dc-core/src/bookmarks.rs`, `crates/dc-editor-core/src/bookmarks.rs`, `crates/dc-editor-core/src/session/tests.rs`.
- Type generation & IPC gates: `pnpm ipc:types:generate`, `pnpm ipc:types:check`, `pnpm ipc:check`, `pnpm boundaries:check`.
- Vitest tests: extend `apps/ide/src/app/mnemonic-bookmarks.spec.ts` for live shift, undo/redo restore, and gutter badge update.
- Real Desktop E2E: extend `e2e/desktop/mnemonic-bookmarks.spec.ts` to insert lines above mnemonic `1`, verify live gutter shift without saving, verify `Cmd/Ctrl+Z` restore, insert + save, and verify persisted line after app restart.
