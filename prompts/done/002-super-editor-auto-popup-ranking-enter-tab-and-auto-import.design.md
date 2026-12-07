# Design Note 002: WebStorm Basic Completion UX - Auto-Popup, Frecency, `Enter` vs. `Tab` & Atomic Auto-Imports

## Decisions

- **E1 (Frecency, Case Sensitivity & Match Indices in `dc-editor-core`):** Extend `CompletionFrecencyScorer` with `CompletionCaseSensitivity` (`firstLetter` | `all` | `none`), `filter_text`/`preselect`/`deprecated` support, exact character `match_indices: Vec<usize>` computation for `<mark>` highlighting, `filter_and_rank_candidates`, and atomic JSON persistence (`load_from_dir` / `save_to_dir` -> `<config_dir>/frecency.json`). Persist a shared `CompletionFrecencyScorer` inside `BackendState` and expose thin async Tauri commands `editor_rank_completions` and `editor_record_completion_selection`.
- **E2 (Atomic Multi-Edit Batch with UTF-16 Column Conversion):** Add `BatchTextEdit { start, end, new_text, utf16_columns }` and `EditorSession::apply_batch_edits` on top of `Document::apply_edits` so primary completion replacement and all LSP `additionalTextEdits` (auto-imports) execute in a single Rope undo group (`Cmd+Z` reverts both atomically) with exact UTF-16 -> Unicode scalar column conversion (safe for emojis/surrogate pairs) and `EditMap`-tracked caret positioning. Expose via `EditorEditRequest::ApplyBatchEdits` in both `apps/ide` and `apps/tauri-bridge` plus `InMemoryEditorBackend.applyBatchEdits`.
- **E3 (Auto-Popup Lifecycle, Live Filtering & 2nd `Ctrl+Space`):** `SuperEditorComponent` opens completions automatically after `autoPopupDelayMs` (default 60 ms) when typing identifier characters outside comments/strings (and immediately on trigger chars `.`, `:`, `@`, `/`, `<`). Subsequent identifier keystrokes and `Backspace` re-filter and re-rank locally in `< 16 ms` using the mirrored TypeScript frecency/match-index helper, re-querying LSP when `isIncomplete === true` or when backspacing past the initial query anchor. Pressing `Ctrl+Space` a second time while open merges workspace symbols from `CodeAnalysisService` (`index_query_symbols`).
- **E4 (`Enter` Insert vs. `Tab` Replace & Lazy Resolve):** `Enter` accepts in `'insert'` mode (`InsertReplaceEdit.insert` or `[wordStart..caret]`), `Tab` accepts in `tabAcceptMode` (default `'replace'`: `InsertReplaceEdit.replace` or `[wordStart..wordEnd]`). Optional `commitCharacters` auto-accept when enabled. Active selection changes trigger a debounced 80 ms lazy `completionItem/resolve`; accepting an unresolved item awaits resolve with a 250 ms timeout before applying the atomic edit batch.
- **E5 (Accessible WebStorm Popup UI):** `EditorCompletionPopupComponent` highlights matched characters via `<mark class="ov-comp-match">`, displays `labelDetails.detail`, right-aligned `labelDetails.description`, `deprecated` strikethrough, `scrollIntoView({ block: 'nearest' })` for `ArrowUp`/`ArrowDown`/`PageUp`/`PageDown`/`Home`/`End`, `Ctrl+Q`/`F1` doc toggle, ARIA `role="listbox"` + `aria-activedescendant`, and sanitized Markdown docs via `[dcSafeHtml]` + `renderMarkdownGfm`.

## IPC Contracts

| Command | Input | Output |
|---|---|---|
| `editor_apply_edit` (`applyBatchEdits`) | `bufferId, edit: { kind: 'applyBatchEdits', edits: BatchTextEdit[], primaryIndex? }, window?` | `ViewportFrame` |
| `editor_rank_completions` | `language, prefix, candidates, caseSensitivity?` | `ScoredCompletion[]` |
| `editor_record_completion_selection` | `language, symbol, configDir?` | `()` |

## Test Plan

1. **Rust (`crates/dc-editor-core`):**
   - `CompletionFrecencyScorer`: `FirstLetter`/`All`/`None` case sensitivity, exact `match_indices` (exact, prefix, CamelCase, snake_case, middle-match, subsequence), `preselect`/`deprecated` ranking, and `TempDir` JSON save/load roundtrip.
   - `EditorSession::apply_batch_edits`: UTF-16 columns with emojis (`🚀`) + auto-import inserted above caret + single `undo()` reverting both edits atomically.
2. **Frontend (Vitest):**
   - Auto-popup on identifier typing, live filtering, `Backspace` update, closing on empty match / `Escape`.
   - `Enter` preserves right-side word suffix (`foo|Bar` -> `foobarBar`), `Tab` replaces full identifier (`foo|Bar` -> `foobar`).
   - Atomic `additionalTextEdits` auto-import inserts at line N (after shebang/existing imports, never blind 1:1) and single `undo()` reverts both.
   - Lazy `completionItem/resolve` loads documentation on `ArrowDown` and renders sanitized Markdown (blocking `<script>`).
   - Frecency promotes repeatedly selected symbols to top.
   - `TauriLspBackend` / `IdeBackendApi` contract tests for `editor_rank_completions` and `editor_record_completion_selection`.
3. **Full Gate:** `pnpm check` green.
