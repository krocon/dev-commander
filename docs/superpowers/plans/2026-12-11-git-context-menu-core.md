# Git Context Menu Core (Prompt 031) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** One shared `Git >` context menu for Project Explorer, editor tabs and editor canvas with real Add, path-scoped Commit, Show Diff, inline Blame, History and a safe Rollback dialog, backed by directory-aware Git status.

**Architecture:** Rust (`crates/dc-git`) gains multi-path stage/unstage/rollback and a folder-safe history; three thin trusted Tauri commands expose them. A pure menu builder in `ui-kit` is the single source for order, labels, icons, shortcuts and disabled rules. `ProjectExplorerService` pre-indexes the working tree per project root; a new IDE service turns menu commands into backend calls and refreshes.

**Tech Stack:** Rust 2024 + git CLI, Tauri 2, Angular 22 zoneless (signals), Vitest, Playwright desktop E2E.

**Spec:** `prompts/done/031-git-context-menu-core-add-commit-rollback-and-dir-status.md` and its design note `prompts/done/031-git-context-menu-core-add-commit-rollback-and-dir-status.design.md` (decisions E1-E9, IPC contracts, ID table, rule table). Executors read both; this plan does not repeat them.

## Global Constraints

- Work directly on `main`, small thematic commits, `pnpm check` green before the final commit.
- No source file above 1,000 lines and no allowlisted file above its cap in `scripts/file-size-allowlist.json` (caps are never raised). Tight files: `apps/tauri-bridge/src/git.rs` 1401/1402, `action-catalog.service.ts` 1643/1650, `project-explorer.service.ts` 1376/1377, `project-explorer.component.ts` 1872/1875, `git-backend.in-memory.ts` 964/1000, `git-browser.component.ts` 983/1000.
- Rust: no `.unwrap()`/`.expect()` outside tests, `#[cfg]` not `cfg!`, clippy `-D warnings`.
- Every Tauri command: `async`, `spawn_blocking`, `require_trusted_workspace(&root)?`.
- New Rust DTOs derive `ts_rs::TS`; `pnpm ipc:types:check` must pass.
- Angular: standalone, signals, `input()`/`output()`, `host` object, no `ngClass`, only `--dc-*` tokens.
- New UI copy in EN and DE catalogs with real umlauts; `pnpm i18n:check` green; code and Markdown stay ASCII.
- No mocks or demo data on the desktop path. Tests are not weakened; changed assertions are justified in the design note (A6).
- New Vitest specs live in `apps/ide/src/app/` (only those run in `pnpm test`).

## Review Focus

1. A folder that mixes tracked edits and untracked files is rolled back with the option off: untracked files must survive. (Task 2 test c)
2. A path with `..`, an absolute path or pathspec magic reaches stage/unstage/rollback: rejected before git runs, nothing outside the repo changes. (Task 1 and 2 tests)
3. A file staged for the first time (not in `HEAD`) is rolled back: it is unstaged, not a git error, and stays on disk unless deletion was chosen. (Task 2 test b)
4. Two projects are attached and both have `src/a.ts` changed differently: each explorer root shows its own status. (Task 6 multi-root test)
5. The project is not a Git repository: every repo-dependent entry is disabled and no handler fires. (Task 5 builder test, Task 9 integration test)

---

### Task 1: Multi-path staging in `dc-git`

**Files:**
- Create: `crates/dc-git/src/repo/path_ops.rs`
- Modify: `crates/dc-git/src/repo/mod.rs` (add `mod path_ops;`)
- Test: `crates/dc-git/src/repo/tests.rs`

**Interfaces:**
- Produces: `GitRepo::stage_paths(&self, paths: &[String]) -> DcResult<usize>`, `GitRepo::unstage_paths(&self, paths: &[String]) -> DcResult<()>`, `pub(super) fn normalize_pathspecs(paths: &[String]) -> DcResult<Vec<String>>`, `pub(super) fn path_matches_spec(file: &str, spec: &str) -> bool`.

- [ ] **Step 1: Failing tests** in `tests.rs` using a helper `fn init_repo_with_commit() -> (TempDir, GitRepo)` (one committed `README.md`):
  - `stage_paths_stages_single_file_directory_and_repo_root`: untracked `a.txt`, `site/index.html`, `site/css/app.css`, `other/x.txt`; `stage_paths(["a.txt"]) == 1`; `stage_paths(["site/"]) == 2` and `other/x.txt` still untracked; `stage_paths(["."]) == 1`; afterwards every file has `staged == true`.
  - `unstage_paths_handles_head_and_unborn_head`: after a commit, stage `site/` then `unstage_paths(["site"])` leaves both files `Untracked`; in a fresh repo without commits the same sequence also ends with `Untracked` files.
  - `path_ops_reject_traversal_and_absolute_paths`: `stage_paths(["../outside"])`, `unstage_paths(["/etc/passwd"])`, `stage_paths([":/"])`, `stage_paths([])` all return `Err` with `DcErrorCode::InvalidPath`.
- [ ] **Step 2:** `cargo test -p dc-git path_ops stage_paths unstage_paths` fails to compile (methods missing).
- [ ] **Step 3:** Implement per design E4. `path_matches_spec`: spec `.` matches everything, otherwise equality or prefix `spec + "/"`.
- [ ] **Step 4:** `cargo test -p dc-git` passes.
- [ ] **Step 5:** Commit `feat(dc-git): stage and unstage multiple paths and directories`.

### Task 2: Safe `rollback_paths`

**Files:**
- Modify: `crates/dc-git/src/models.rs` (add `RollbackResult`), `crates/dc-git/src/lib.rs` (re-export), `crates/dc-git/src/repo/path_ops.rs`, `crates/dc-git/src/repo/staging_worktree.rs:5-34` (`rollback_file` delegates)
- Test: `crates/dc-git/src/repo/tests.rs`

**Interfaces:**
- Produces: `pub struct RollbackResult { pub reverted_files: Vec<String>, pub unstaged_files: Vec<String>, pub deleted_untracked: Vec<String> }` (camelCase serde, `ts_rs::TS`); `GitRepo::rollback_paths(&self, paths: &[String], delete_untracked: bool) -> DcResult<RollbackResult>`.

- [ ] **Step 1: Failing tests**
  - `rollback_paths_restores_modified_tracked_file` (a): content equals HEAD, `reverted_files == ["README.md"]`, status clean.
  - `rollback_paths_unstages_newly_added_file_without_head_entry` (b): staged new `new.txt`; result `unstaged_files == ["new.txt"]`, file still on disk and `Untracked`; with `delete_untracked = true` it is gone and listed in `deleted_untracked`.
  - `rollback_paths_mixed_directory_keeps_untracked_unless_opted_in` (c): `site/index.html` tracked and modified, `site/notes.txt` and `site/tmp/x.log` untracked; `rollback_paths(["site"], false)` restores `index.html`, both untracked files exist, `deleted_untracked` empty; `rollback_paths(["site"], true)` removes both, removes the now empty `site/tmp`, keeps `site/index.html`.
  - `rollback_paths_rejects_path_traversal` (d): a file next to the repo dir survives `rollback_paths(["../outside.txt"], true)`, error code `InvalidPath`.
  - `rollback_paths_restores_staged_rename`: `git mv a.txt b.txt`; afterwards `a.txt` exists with HEAD content and is clean, `b.txt` is untracked.
  - `rollback_paths_removes_untracked_symlink_without_touching_target` (`#[cfg(unix)]`): link inside repo to a file outside; link gone, target intact.
  - `rollback_file_keeps_legacy_behaviour`: tracked edit restored, untracked file deleted, staged-new file unstaged and kept.
- [ ] **Step 2:** tests fail (method missing).
- [ ] **Step 3:** Implement per design E4 steps 1-6; `git checkout` in chunks of 200 paths.
- [ ] **Step 4:** `cargo test -p dc-git` passes, including the existing lifecycle test in `lib.rs`.
- [ ] **Step 5:** Commit `feat(dc-git): safe rollback_paths with opt-in untracked deletion`.

### Task 3: Folder history without `--follow`

**Files:** Modify `crates/dc-git/src/repo/log_history.rs:67-76`; Test `crates/dc-git/src/repo/tests.rs`.

- [ ] **Step 1:** Failing test `file_history_for_directory_returns_commits`: commit `site/index.html`, then `file_history("site", Some(20))` has 1 row with that subject; `file_history(".", Some(20))` returns all commits; a renamed single file still follows (2 rows across the rename).
- [ ] **Step 2:** fails for `site` (git rejects `--follow` with a directory) or returns nothing.
- [ ] **Step 3:** Push `--follow` only when the path is not `.` and `!self.root.join(path).is_dir()`.
- [ ] **Step 4:** `cargo test -p dc-git` passes.
- [ ] **Step 5:** Commit `fix(dc-git): show history for directories without --follow`.

### Task 4: IPC commands, remote routing, adapters

**Files:**
- Create: `apps/tauri-bridge/src/git_paths.rs`
- Modify: `apps/tauri-bridge/src/lib.rs`, `apps/ide/src-tauri/src/git_commands.rs`, `apps/ide/src-tauri/src/lib.rs`, `apps/ide/src-tauri/src/command_manifest.rs`, `apps/ide/src-tauri/permissions/main-ide.toml`, `apps/git-browser-app/src-tauri/src/main.rs`, `apps/git-browser-app/src-tauri/src/command_manifest.rs`, `apps/git-browser-app/src-tauri/permissions/main-window.toml`, `scripts/check-ipc-wiring.mjs` (`DANGEROUS_COMMANDS`), `apps/ide/src-tauri/examples/export_ipc_types.rs` (register `dc_git::RollbackResult`), `crates/dc-remote-server/src/handlers_dev_tools.rs`, `packages/git-browser/src/git-backend.api.ts`, `packages/tauri-adapters/src/git.ts`, `packages/git-browser/src/git-backend.in-memory.ts`, generated `packages/tauri-adapters/src/generated/*`
- Test: `crates/dc-remote-server/tests/` (existing e2e test file that already drives `git.*`), `apps/ide/src/app/git-context-actions.spec.ts` (in-memory backend part)

**Interfaces:**
- Consumes: Task 1-2 methods.
- Produces: commands and TS methods exactly as in design E5/E6; remote method `git.rollback_paths` with params `{ paths: string[], deleteUntracked: boolean }` returning `RollbackResult`; `git.stage` / `git.unstage` answer `{ ok: true, count }`.

- [ ] **Step 1:** Remote-server test: `git.stage` with `["site"]` stages both files of the folder; `git.rollback_paths` restores a modified file; both refuse in an untrusted workspace.
- [ ] **Step 2:** Implement Rust commands (local + remote branch in the IDE), wiring lists, permissions.
- [ ] **Step 3:** TS API + `TauriGitBackend` + `InMemoryGitBackend` (in-memory: prefix match over `workingFiles`; rollback removes tracked entries, removes untracked only when asked; file stays below 1,000 lines).
- [ ] **Step 4:** `pnpm ipc:types:generate`, then `pnpm ipc:check && pnpm ipc:types:check && pnpm boundaries:check`, `cargo test -p dc-remote-server`, `cargo clippy --workspace --all-targets -- -D warnings`.
- [ ] **Step 5:** Commit `feat(ipc): git_stage_paths, git_unstage_paths and git_rollback_paths commands`.

### Task 5: Shared menu builder, actions, i18n

**Files:**
- Create: `packages/ui-kit/src/menus/git-context-menu.helper.ts`, `packages/ui-kit/src/actions/git-actions.ts`
- Modify: `packages/ui-kit/src/index.ts`, `packages/ui-kit/src/actions/action-catalog.service.ts` (Git block moves out, spread `GIT_ACTIONS`), `scripts/check-i18n.mjs` (scan `git-actions.ts`), `packages/ui-kit/src/i18n/catalogs/{en,de}-actions.ts`, `{en,de}-workbench.ts`
- Test: `apps/ide/src/app/git-context-menu-builder.spec.ts`

**Interfaces:**
- Produces: everything listed in design E1; `GIT_ACTIONS: readonly ActionDefinition[]` with new `git.add` (global) and `git.showDiff` (projectTree) and the `git.rollback` shortcut; i18n keys `git.menu.commit`, `git.menu.commitFile`, `git.menu.commitDirectory`, `git.menu.add`, `git.menu.addToGitignore`, `git.menu.removeFromGitignore`, `git.menu.blame`, `git.menu.showDiff`, `git.menu.showHistory`, `git.menu.showHistorySelection`, `git.menu.rollback`, `action.git.add`, `action.git.showDiff`.

- [ ] **Step 1: Failing spec** with a table-driven matrix:
  - order for explorer file `modified`: ids `[gitCommit, gitAdd, gitAddToGitignore, gitBlame, gitShowDiff, gitHistory, gitRollback]`, separator only on `gitBlame`;
  - editor surface adds `ed.git.showHistorySelection` after `ed.git.showHistory`;
  - labels `Commit File...` / `Commit Directory...` / `Commit...`, `Remove from .gitignore` when `ignored`;
  - disabled matrix for `untracked`, `modified` (unstaged), `added` (staged only), `clean`, `ignored`, `isDir`, `isRepoRoot`, `!isGitRepo` against the rule table in E1;
  - `shortcut` for Show Diff only on explorer; `checked` on blame only for tab/editor;
  - `run` receives the command; a disabled item has no effect when its action is invoked through the menu (action undefined or guarded);
  - German translator yields `Änderungen verwerfen...`-style labels from the DE catalog (`I18nService` with locale `de`).
  - Keymap: for each of `webstorm-macos`, `webstorm-win-linux`, `vscode`, `KeyboardDispatcherService.conflicts()` contains no `actionCollision` naming `git.add`, `git.showDiff` or `git.rollback`, and the total number of `actionCollision` entries equals the count before the change (measure first, assert that number is unchanged).
- [ ] **Step 2:** spec fails (module missing).
- [ ] **Step 3:** Implement builder, move actions, add catalog keys, extend `check-i18n.mjs`.
- [ ] **Step 4:** `pnpm --filter @dev-commander/ide test -- --include '**/git-context-menu-builder.spec.ts'` (or full `pnpm test`), `pnpm i18n:check`, `pnpm boundaries:check`.
- [ ] **Step 5:** Commit `feat(ui-kit): shared Git context menu builder, git.add and git.showDiff actions`.

### Task 6: Directory status aggregation and explorer menu

**Files:**
- Create: `packages/ide-workbench/src/project-explorer/project-explorer-git-index.ts`
- Modify: `packages/ide-workbench/src/project-explorer/project-explorer.service.ts` (`resolveGitStatus` shrinks to a lookup; `setWorkingTreeFiles`, `clearWorkingTree`, `gitContextFor`), `project-explorer.models.ts` (action kinds), `project-explorer.component.ts:1461-1502` (use builder), package exports if the index needs exporting, `apps/ide/src/app/workbench/services/workbench-git.service.ts` (`applyGitStatusSummary` feeds the tree, non-repo detection)
- Test: `apps/ide/src/app/git-dir-status-aggregation.spec.ts`

**Interfaces:**
- Produces: design E3 types; `ProjectExplorerService.setWorkingTreeFiles(root: string, files: readonly GitWorkingTreeEntry[]): void`, `clearWorkingTree(root?: string): void`, `gitContextFor(path: string, projectRoot?: string): GitPathContext`; action kinds `gitAdd | gitCommit | gitBlame | gitShowDiff | gitRollback | gitRemoveFromGitignore` (remove `gitCompareWithHead`).

- [ ] **Step 1: Failing spec**
  - index: `site/index.html` untracked -> `summary('site').status === 'untracked'`, `hasUntrackedChanges`; adding `site/app.js` modified -> `modified`; priority order checked with one conflict entry; ignored never bubbles; `summary('')` is the root aggregate; `affectedPaths('site')` lists exactly the two files; `site2/x` is not matched by `site`.
  - service: rows for folder `site` get `gitStatus === 'untracked'` after `setWorkingTreeFiles`; two roots with the same relative path keep separate statuses; `gitContextFor(root)` has `isRepoRoot`, a root without tree has `isGitRepo === false`; legacy `setGitStatuses` still colors files and now folders.
  - component: the `Git` submenu of a folder row with untracked children has `explorer.gitAdd` enabled and emits `{ kind: 'gitAdd' }`; a clean file has it disabled.
- [ ] **Step 2:** fails.
- [ ] **Step 3:** Implement. Check line counts of the two capped files after `pnpm format`.
- [ ] **Step 4:** spec passes, `pnpm boundaries:check` passes.
- [ ] **Step 5:** Commit `feat(explorer): aggregate Git status onto folders and use the shared Git menu`.

### Task 7: Super-Editor tab and editor menus

**Files:**
- Modify: `packages/super-editor/src/editor-context-menus.helper.ts`, `packages/super-editor/src/editor/editor-menus-tabs.service.ts`, `packages/super-editor/src/editor-intelligence.models.ts`, `packages/super-editor/src/super-editor.component.ts` (input `gitContextResolver`), package exports
- Test: adapt `apps/ide/src/app/git-and-local-history.spec.ts`, `apps/ide/src/app/webstorm-parity-features.spec.ts`; new cases in `apps/ide/src/app/git-context-menu-builder.spec.ts`

**Interfaces:**
- Consumes: builder from Task 5.
- Produces: `EditorGitContext`, `EditorGitContextResolver`; callbacks `gitTarget` + `runGitCommand` in `TabContextMenuCallbacks` and `EditorContextMenuCallbacks` replacing the six `onGit*` callbacks; tab action kinds `gitAdd`, `gitShowDiff`, `gitRollback`.

- [ ] **Step 1:** Update/extend specs: tab and editor `Git` submenus have the E1 ids in order; without resolver the repo commands are disabled; with a resolver returning `modified` + unstaged, `tab.git.add` is enabled and emits `gitAdd`; blame toggles the `showInlineBlame` model and emits `gitAnnotateBlame`.
- [ ] **Step 2:** fails.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** specs pass; `pnpm lint` for the touched packages.
- [ ] **Step 5:** Commit `feat(super-editor): tab and editor Git menus from the shared builder`.

### Task 8: Git-Browser scope and rollback dialog

**Files:**
- Create: `packages/git-browser/src/git-browser-scope.service.ts`, `packages/git-browser/src/git-rollback-dialog.component.ts`
- Modify: `packages/git-browser/src/git-browser.component.ts` (provider + three delegates), `git-staging-view.component.ts` + `.css` (chip, filtered list, scoped Stage/Unstage All, focus), `packages/git-browser/src/index.ts`, `scripts/check-i18n.mjs` (`ENFORCED_TEMPLATES`), `{en,de}-workbench.ts`
- Test: `apps/ide/src/app/git-rollback-dialog.spec.ts`, scope cases in `apps/ide/src/app/git-context-actions.spec.ts`

**Interfaces:**
- Produces: design E8; `GitBrowserComponent.openCommitForPath(path: string, isDir: boolean): void`, `openChangesForPath(path: string, isDir: boolean): void`, `reloadStatus(): Promise<void>`; `GitRollbackDialogComponent` inputs/outputs as in E8 with `GitRollbackCompletedEvent { result: GitRollbackResult; paths: readonly string[]; deleteUntracked: boolean }`.

- [ ] **Step 1: Failing specs**
  - dialog: tracked rows checked, untracked rows unchecked and disabled; delete option unchecked by default; enabling it shows the warning (`role="alert"`) and enables untracked rows; Select None disables `Rollback`; confirm calls `rollbackPaths(repo, ['site/index.html'], false)` and emits `rolledBack`; a rejecting backend shows the error and keeps the dialog open; `Cancel` carries `data-autofocus`; `Escape` (dialog `cancel` event) emits `closed`; status badges `M`/`A`/`D`/`?`.
  - scope: `openCommitForPath('site', true)` switches to tab `commit`, list shows only `site/*`, chip text contains `site/`, clearing restores all files; for a file path the working diff is that file; with a staged file outside the scope the hint is rendered; scoped `Stage All` calls `stagePaths(repo, ['site'])`.
- [ ] **Step 2:** fails.
- [ ] **Step 3:** Implement; keep `git-browser.component.ts` under 1,000 lines.
- [ ] **Step 4:** specs pass, `pnpm i18n:check`, `pnpm boundaries:check`.
- [ ] **Step 5:** Commit `feat(git-browser): path scope for the commit view and rollback dialog`.

### Task 9: IDE wiring

**Files:**
- Create: `apps/ide/src/app/workbench/services/workbench-git-context-actions.service.ts`
- Modify: `apps/ide/src/app/workbench/ide-workbench.controller.ts`, `workbench.handles.ts` (`GitBrowserHandle`), `services/workbench-git.service.ts` (drop the two stubs), `services/workbench-editor-actions.service.ts` (explorer + tab cases delegate), `workbench-modals-host.component.ts` (dialog), `apps/ide/src/app/app.html` (`[gitContextResolver]`)
- Test: `apps/ide/src/app/git-context-actions.spec.ts`

**Interfaces:**
- Consumes: Tasks 4-8.
- Produces: design E9 service API; `GitBrowserHandle.openCommitForPath`, `openChangesForPath`, `reloadStatus`.

- [ ] **Step 1: Failing integration spec** (App with mocked `GIT_BACKEND_API`, pattern from `git-file-status-colors.spec.ts`)
  - right-click data path: explorer action `{ kind: 'gitAdd', node: site }` calls `stagePaths(root, ['site'])`, then `getStatus` again, explorer row status becomes `added`, toast text contains `Added site/`;
  - `git.blame` action and tab action `gitAnnotateBlame` set `versionControl.showInlineBlame`, call `blameFile`, and do not open the bottom Git tool;
  - `gitRollback` on a file opens the dialog with that file; completing it calls `syncOpenFilesWithDisk` with the absolute path and refreshes status;
  - `gitCommit` on a folder calls `openCommitForPath('site', true)` on the Git browser handle;
  - `gitShowDiff` on a file calls `getWorkingTreeFileDiff`, on a folder `openChangesForPath`;
  - non-repo project: `git.add` shows an info toast and calls nothing.
- [ ] **Step 2:** fails.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `pnpm test`, `pnpm lint`, `pnpm build`.
- [ ] **Step 5:** Commit `feat(ide): real Git Add, scoped Commit, Show Diff, inline Blame and Rollback from context menus`.

### Task 10: Real desktop proof

**Files:** Create `e2e/desktop/git-context-menu.spec.ts`.

- [ ] **Step 1:** Spec against the real binary with a temp repo and new `site/index.html`: (1) explorer row `site` carries the untracked status class; (2) context menu `Git > Add`, then `fixture.git(['status','--porcelain'])` contains `A  site/index.html`; (3) modify tracked `src/math.ts`, `Git > Show Diff` shows the added line in `dc-file-compare`; (4) `Git > Rollback...` opens the dialog, confirm, file on disk equals the original and the open editor shows the original; (5) commit `site`, `Git > Show History` on the folder shows the commit subject.
- [ ] **Step 2:** `pnpm test:e2e:desktop -- e2e/desktop/git-context-menu.spec.ts`; record the output. If the binary cannot be built or driven here, report that plainly and leave the README status at `Teilweise`.
- [ ] **Step 3:** Commit `test(e2e): desktop proof for the Git context menu core actions`.

### Task 11: Docs and gate

**Files:** `docs/architecture.md`, `prompts/README.md`, move prompt + design note to `prompts/done/`.

- [ ] **Step 1:** Architecture section for Prompt 031 (commands table rows, builder, index, dialog, scope).
- [ ] **Step 2:** `pnpm check` complete; read the output.
- [ ] **Step 3:** README status per result table (`Erledigt` only if nothing is partial or open), `git mv` to `prompts/done/` only in that case.
- [ ] **Step 4:** Commit `docs(prompts): record Prompt 031 result`.
