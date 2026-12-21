# Design Note 039: IntelliJ-Style Mnemonic Bookmarks

Date: 2026-12-21
Status: Implemented & Verified

---

## 0. Verified Existing Codebase State

Before designing additions, the following existing modules were verified:

1. **Rust persistence (`crates/dc-core/src/bookmarks.rs`):**
   - `BookmarkStore` persists `bookmarks.json` atomically inside `app_config_dir()` using `atomic_write_json` under an internal `Mutex<()>`.
   - `BookmarkEntry` (`ts_rs::TS`, `camelCase`) already models `id`, `file_path`, `line`, `mnemonic: Option<char>`, `description`, and `created_at_ms`.
   - Existing methods: `list_bookmarks`, `toggle_bookmark`, `set_mnemonic` (normalizes `0-9`/`A-Z` to uppercase and cleanly reassigns unique mnemonics), `find_by_mnemonic`, `update_description`, `remove_bookmark`.
   - Missing atomic helper: upserting a bookmark at `(file_path, line)` and assigning a mnemonic in a single lock/write cycle (`upsert_mnemonic_bookmark`).
2. **Tauri IPC (`apps/ide/src-tauri/src/commands/history_search.rs`, `lib.rs`, `command_manifest.rs`):**
   - Existing commands: `list_bookmarks`, `toggle_bookmark`, `set_bookmark_mnemonic`, `remove_bookmark`.
   - `update_description` was implemented in `dc-core` but not yet wired as an IPC command.
3. **Frontend service & tool window (`packages/ide-workbench/src/search/`):**
   - `SearchReplaceService` manages `bookmarks()`, `mnemonicBookmarks()`, `anonymousBookmarks()`, `loadBookmarks()`, `toggleBookmark()`, `setBookmarkMnemonic()`, `removeBookmark()`, and `findBookmarkByMnemonic()`.
   - `BookmarksPanelComponent` (`dc-bookmarks-panel`) is mounted in the left dock (`bookmarks` tool window) and lets users filter, jump, change mnemonic via `<select>`, and remove bookmarks.
   - `BrowserWorkspaceSearchFake` provides full in-memory browser/test parity.
4. **Action Catalog & Keymaps (`packages/ui-kit/src/actions/`):**
   - Only `edit.bookmarks` (`Toggle Bookmark`: `F3` macOS / `F11` Win+Linux) existed.
   - `action-catalog.service.ts` is at 1,332 lines (allowlist cap 1,334), so bookmark actions belong in a dedicated module `packages/ui-kit/src/actions/bookmark-actions.ts`.
   - `debug.stepOut` occupies `Shift+F11` across all 3 presets.
   - `view.resetFontSize` occupies `Cmd+0` (`webstorm-macos`, `vscode`) and `Ctrl+0` (`webstorm-win-linux`, and `vscode` on Win/Linux due to automatic `Cmd+ -> Ctrl+` mapping). `onWorkbenchKeydown` also intercepts `Ctrl+0`/`Cmd+0` for font-size reset.
5. **Super-Editor (`packages/super-editor/src/`):**
   - `super-editor.component.ts` is at 992 lines (cap 1,000), so new inputs/outputs must stay concise (<= 4 lines).
   - Gutter decorations (`breakpoints`, `gitHunks`, `coverageLines`, `testMarkers`) flow cleanly from `SuperEditorComponent` -> `EditorRenderStateService` -> `buildRenderedLines()` -> `EditorPrimaryPaneComponent`.
   - `ModalDialogComponent` (`dc-modal-dialog`) uses native `<dialog>` with `showModal()`, `::backdrop`, `overscroll-behavior: contain`, `Tab`/`Shift+Tab` focus wrapping, and focus restoration on close.

---

## 1. Keymap & Action Matrix (Zero Conflicts Across All 3 Presets)

All bookmark actions live in `packages/ui-kit/src/actions/bookmark-actions.ts` and are spread into `BUILTIN_ACTIONS` (moving `edit.bookmarks` from `action-catalog.service.ts` into `bookmark-actions.ts` to keep `action-catalog.service.ts` below its allowlist cap).

| Action ID | Category | When | `webstorm-macos` | `webstorm-win-linux` | `vscode` (macOS / Win+Linux) | Conflict Audit |
|---|---|---|---|---|---|---|
| `edit.bookmarks` | Edit | `editor` | `F3` | `F11` | `` | Existing; 0 conflicts |
| `edit.toggleBookmarkWithMnemonic` | Edit | `editor` | `Alt+F3` | `Ctrl+F11` | `Ctrl+Alt+K` | Verified free in all 3 presets & macOS system shortcuts |
| `navigate.showBookmarks` | Navigate | `global` | `Cmd+F3` | `Alt+Shift+F11` | `Alt+Shift+F11` | Avoids `Shift+F11` (`debug.stepOut`); no `Cmd+` in `vscode` so identical on Win/Linux |
| `navigate.goToBookmark.1` .. `navigate.goToBookmark.9` | Navigate | `global` | `Ctrl+1` .. `Ctrl+9` | `Ctrl+1` .. `Ctrl+9` | `Ctrl+1` .. `Ctrl+9` | Verified free in all 3 presets (`view.toggle*` uses `Cmd+1..9` on macOS, `Alt+1..9` on Win/Linux; `vscode` has no `Cmd+1..9`) |
| `navigate.goToBookmark.0` | Navigate | `global` | `` | `` | `` | Intentionally unbound by default to avoid `view.resetFontSize` (`Ctrl+0` on Win/Linux & `vscode` Win/Linux) and `onWorkbenchKeydown` zoom reset; user-bindable in Settings > Keymap |
| `navigate.nextBookmark` | Navigate | `global` | `` | `` | `` | User-bindable in Settings > Keymap |
| `navigate.previousBookmark` | Navigate | `global` | `` | `` | `` | User-bindable in Settings > Keymap |

### Native OS Menu (`apps/ide/src-tauri/src/menu.rs`)
- Add `edit.bookmarks` and `edit.toggleBookmarkWithMnemonic` to `Edit`, and `navigate.showBookmarks` to `Navigate` with genuine EN/DE labels (no accelerator overrides that collide with OS shortcuts).

### Handler Registration
- Dedicated `WorkbenchBookmarksService` (`apps/ide/src/app/workbench/services/workbench-bookmarks.service.ts`) registers 100% of bookmark actions on boot:
  - `edit.bookmarks`: toggles bookmark at active file + caret line and reports status toast.
  - `edit.toggleBookmarkWithMnemonic`: opens lazy Mnemonic Picker modal for active file + caret line (or shows honest toast if no file is open).
  - `navigate.showBookmarks`: opens lazy Bookmarks Overview modal (with search, keyboard navigation, jump, rename, mnemonic reassign, delete, and "Open in Bookmarks Tool Window").
  - `navigate.goToBookmark.0` .. `9`: jumps immediately via `SearchReplaceService.findBookmarkByMnemonic(digit)` -> opens file in Super-Editor, moves caret to line (including line 1 via `goToPosition`), scrolls into view, and focuses the editor IME input. If unassigned, shows an honest localized toast (`No bookmark assigned to 'N'` / `Kein Lesezeichen für 'N' zugewiesen`).
  - `navigate.nextBookmark` / `navigate.previousBookmark`: cycles through all bookmarks in sorted order (relative to active file/line) and jumps to the next/previous entry; shows honest toast if no bookmarks exist.

---

## 2. Rust & IPC Contract Extensions

1. **`crates/dc-core/src/bookmarks.rs`:**
   - Add `upsert_mnemonic_bookmark(&self, file_path: &str, line: usize, mnemonic: char, description: Option<String>) -> DcResult<BookmarkEntry>`:
     - Validates path, `line >= 1`, and `mnemonic` (`0-9` / `A-Z`, normalized uppercase).
     - Under a single lock, finds an existing bookmark at `(normalized_path, line)` or creates a new one, clears `mnemonic` from any other bookmark currently holding it, assigns `Some(mnemonic)`, sorts, and writes `bookmarks.json` atomically once.
   - Add unit tests for `upsert_mnemonic_bookmark` (create new, update existing anonymous, reassign from another line/file, invalid line/mnemonic) and `update_description` (update + NotFound).
2. **Tauri IPC (`apps/ide/src-tauri/src/commands/history_search.rs`, `lib.rs`, `command_manifest.rs`):**
   - `set_line_bookmark_mnemonic(file_path: String, line: usize, mnemonic: String, description: Option<String>) -> DcResult<BookmarkEntry>`
   - `update_bookmark_description(bookmark_id: String, description: String) -> DcResult<BookmarkEntry>`
   - Neither command executes processes or touches untrusted workspace files (both write solely to the user's app config `bookmarks.json`), matching the existing bookmark commands.
   - Existing `BookmarkEntry` `ts-rs` DTO is unchanged.
3. **Frontend API (`WorkspaceSearchApi`, `TauriWorkspaceSearchBackend`, `BrowserWorkspaceSearchFake`, `SearchReplaceService`):**
   - Add `setLineBookmarkMnemonic(filePath, line, mnemonic, description?)` and `updateBookmarkDescription(bookmarkId, description)`.
   - Add `findBookmarkAt(filePath, line)` and `bookmarksForFile(filePath)` helpers in `SearchReplaceService` using path normalization (`searchNormalizePath` / case-safe comparison).

---

## 3. UI Components & Bundle Budget (`@defer`)

Both new modals are exported from a dedicated lazy entrypoint `@dev-commander/ide-workbench/bookmarks-modals` (`packages/ide-workbench/src/entrypoints/bookmarks-modals.ts`) and loaded inside `WorkbenchModalsHostComponent` behind `@if (...) { @defer (when ...) { ... } }`:

- **Initial Bundle Impact:** 0 bytes of modal template/component code in `main.js`. Only tiny signal flags (`mnemonicPickerOpen`, `bookmarksOverviewOpen`) and action registrations (~1-2 kB) enter the initial bundle, keeping the IDE initial bundle comfortably below the **1.35 MB** target (currently ~1.30 MB raw).
- **1. `MnemonicPickerDialogComponent` (`dc-mnemonic-picker-dialog`):**
  - Uses `<dc-modal-dialog>` (`width="480px"`, `lightDismiss="true"`).
  - Displays current target (`fileName:line`) and current assigned mnemonic (if any).
  - Compact accessible grid: Digits `0-9` (10 keys) + Letters `A-Z` (26 keys).
  - Each tile shows the character, visual occupancy indicator (accent fill/dot for occupied, active highlight for current line's mnemonic), `aria-pressed` when assigned to the current line, and tooltip/accessible description showing `file:line` when occupied.
  - **Single-key operation:** `keydown` on dialog captures bare `0-9` and `A-Z` (no Ctrl/Cmd/Alt) -> immediately assigns mnemonic via `SearchReplaceService.setLineBookmarkMnemonic(...)`, closes dialog, and returns focus to Super-Editor (`focusImeInput('primary')`).
  - `Backspace` / `Delete` removes the bookmark on the current line (or clears it cleanly), closes dialog, and restores editor focus.
  - `Escape` cancels and restores editor focus.
  - Footer buttons: "Remove Bookmark" (when current line is bookmarked), "Clear Mnemonic" (when current line has a mnemonic), "Cancel".
- **2. `BookmarksOverviewDialogComponent` (`dc-bookmarks-overview-dialog`):**
  - Uses `<dc-modal-dialog>` (`width="640px"`, `lightDismiss="true"`).
  - Searchable filter input (`autofocus` / `data-autofocus="true"`) matching mnemonic, filename/path, and description.
  - Filter tabs (`All`, `Mnemonic`, `Anonymous`) + quick jump list (`role="listbox"` / `role="option"` or semantic keyboard-navigable list with explicit active row highlight).
  - Shows per bookmark: Mnemonic badge (`1`..`9`/`A`..`Z`) or bookmark icon, `fileName:line`, relative path, and description / inline code preview snippet (loaded lazily on demand via `readFileContext` for the selected item without blocking initial render).
  - Keyboard shortcuts when dialog is open (and not editing description):
    - `ArrowDown` / `ArrowUp` / `Home` / `End` moves selection.
    - `Enter` jumps directly to the selected bookmark and focuses the editor.
    - `Delete` (or `Backspace` when filter input is empty) removes the selected bookmark.
    - `F2` opens inline description editor for the selected bookmark (`Enter` saves via `updateBookmarkDescription`, `Escape` cancels edit without closing modal).
    - Quick action buttons per row (and toolbar): Edit description, Change mnemonic (opens picker or inline selector), Remove bookmark.
    - Footer button: "Open in Bookmarks Tool Window" (`ensureLeftTool('bookmarks')` + closes modal).
- **3. Styling & i18n:**
  - Exclusively canonical `--dc-*` and `--ed-*` tokens from `packages/ui-kit/styles/themes.css` (zero hardcoded hex/rgb/hsl colors).
  - Complete EN/DE catalogs in `packages/ui-kit/src/i18n/catalogs/en-bookmarks.ts` and `de-bookmarks.ts` (genuine German umlauts) + action labels in `en-actions.ts` / `de-actions.ts`. Both new components added to `ENFORCED_TEMPLATES` in `scripts/check-i18n.mjs`.

---

## 4. Super-Editor Gutter Integration & Line Tracking

1. **Reactive Gutter Input (`packages/super-editor`):**
   - Add `EditorBookmarkMarker` (`{ readonly id: string; readonly lineNumber: number; readonly mnemonic?: string; readonly description?: string }`) in `editor-intelligence.models.ts`.
   - `SuperEditorComponent` accepts `bookmarks = input<readonly EditorBookmarkMarker[]>([])` and emits:
     - `bookmarkToggled = output<number>()` (line number)
     - `bookmarkMnemonicRequested = output<number>()` (line number)
   - `WorkbenchComputedService.activeEditorBookmarks` derives `EditorBookmarkMarker[]` reactively from `SearchReplaceService.bookmarks()` filtered to `activeFileDisplayPath()` (0 IPC calls per keystroke).
   - `EditorRenderStateService` passes `bookmarks` into `buildRenderedLines()`, attaching `line.bookmark: EditorBookmarkMarker | null` to each `RenderedLine`.
   - `EditorPrimaryPaneComponent` renders inside `.se-gutter-actions`:
     - Mnemonic bookmark: compact high-contrast pill badge (`data-testid="editor-gutter-bookmark"`, `data-mnemonic="1"`) displaying the character (`1`, `A`, ...).
     - Anonymous bookmark: compact bookmark icon badge (`data-testid="editor-gutter-bookmark"`, `data-anonymous="true"`).
     - Native `<button>` with `aria-label`, `title` (mnemonic + description), click -> opens Mnemonic Picker for that line (or Shift+click toggles bookmark), right-click gutter context menu -> "Toggle Bookmark", "Toggle Bookmark with Mnemonic...", "Show Bookmarks...".
   - `EditorMenusTabsService.onEditorContextMenu` detects clicks inside `.se-gutter` (`[data-line]`) and opens a dedicated gutter context menu (with Toggle Bookmark, Toggle Bookmark with Mnemonic..., Show Bookmarks..., and Toggle Breakpoint), while regular editor context menu continues to work unchanged.
2. **Honest Line-Tracking / Clamping Behavior:**
   - Stored bookmark line numbers in `bookmarks.json` are persisted as 1-based line numbers (`line >= 1`) and are **not** mutated over IPC on every keystroke (preserving the strict 1.0 IPC/keystroke editor performance budget and avoiding disk thrashing during typing).
   - When jumping to a bookmark whose stored line exceeds the file's current line count (for example after lines were deleted externally or in an earlier session), `SuperEditorComponent.openFileAt()` -> `goToPosition()` -> `dc-editor-core` clamps the target line stably into `[1, totalLines]` so navigation never fails or throws.
   - Gutter badges only render for lines currently present in the visible viewport frame (`1..totalLines`).
   - Future enhancement (out of scope for 039): in-memory edit-delta line shifting inside `dc-editor-core` with debounced save on buffer save.

---

## 5. Accessibility & Test Plan

1. **Accessibility (WCAG 2.1 AA):**
   - Native `<dialog>` via `ModalDialogComponent` (`showModal()`, inert background, `Tab` focus wrap, focus restore).
   - After closing Mnemonic Picker via keystroke or `Escape`, focus explicitly returns to Super-Editor's IME input so typing resumes immediately.
   - Contrast verified across `islands-light`, `islands-dark`, and `high-contrast-dark` using `--dc-accent` / `--dc-accent-fg` / `--dc-bg-selected` / `--dc-text`.
   - Screen reader announcements via `ToastHostComponent` live regions and `aria-label` / `aria-pressed` / `aria-selected` on interactive controls.
2. **Rust Unit Tests (`crates/dc-core/src/bookmarks.rs`):**
   - `upsert_mnemonic_bookmark` creation, update of existing anonymous bookmark, clean reassignment across files/lines, invalid mnemonic/line validation, persistence across store reload.
   - `update_description` success and `NotFound` error.
3. **Vitest Unit & Integration Tests (`apps/ide/src/app/mnemonic-bookmarks.spec.ts`):**
   - 0 keymap conflicts across all 3 presets (`webstorm-macos`, `webstorm-win-linux`, `vscode`, including simulated Win/Linux platform for `vscode`), 100% registered `BUILTIN_ACTIONS`.
   - Mnemonic Picker: single keypress `'3'` creates/assigns mnemonic `'3'`, closes modal, returns focus; reassigning `'3'` on another line moves it cleanly; `Backspace` removes bookmark; `Escape` cancels and restores focus.
   - `Ctrl+1..9` jump: assigned mnemonic opens target file & line; unassigned mnemonic shows honest status toast (`No bookmark assigned to 'N'`).
   - Bookmarks Overview: filtering, ArrowUp/ArrowDown + Enter jump, Delete removal, description rename, Open in Tool Window.
   - Super-Editor gutter: renders mnemonic badge (`1`) and anonymous bookmark icon for lines in the active file, omits bookmarks from other files.
4. **Playwright AXE Test (`e2e/bookmarks-a11y.spec.ts`):**
   - Opens Mnemonic Picker and Bookmarks Overview in `islands-light`, `islands-dark`, and `high-contrast-dark`, asserting 0 critical/serious WCAG 2.1 AA AXE violations.
5. **Real Desktop E2E Test (`e2e/desktop/mnemonic-bookmarks.spec.ts`):**
   - Runs against the compiled Tauri `dev-commander-ide` binary in an isolated temp workspace:
     1. Opens File A, navigates to target line, opens Mnemonic Picker, presses `1` to assign mnemonic `1`, verifies gutter badge `1`.
     2. Switches to File B.
     3. Presses `Ctrl+1` and verifies editor jumps back to File A at the bookmarked line.
     4. Opens Bookmarks Overview, verifies entry visibility & filtering.
     5. Reloads/re-queries persisted `bookmarks.json` (and reloads the webview) to verify real disk persistence across reload.
