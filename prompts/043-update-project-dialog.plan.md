# Update Project Dialog Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `Cmd+T` asks for merge, rebase or a safe reset to the remote branch.

**Architecture:** One new Rust operation behind one IPC command; a new dialog in
`packages/git-browser` next to the Pull dialog; two settings; the existing action opens the
dialog or runs the stored method.

**Tech Stack:** Rust + git CLI, Tauri 2, Angular 22 zoneless, Vitest, desktop E2E.

**Spec:** `043-update-project-dialog.design.md`

## Global Constraints

- Branch `feat/update-project-dialog` from `origin/main`; `pnpm check` green before the end.
- Commands: `async`, `spawn_blocking`, `require_trusted_workspace`. No file above 1,000 lines.
- UI copy in all six catalogs (EN, DE, FR, ES, PL, RU); only `--dc-*` tokens.
- Vitest specs live in `apps/ide/src/app/`.

## Review Focus

1. A commit is made in a terminal after the preview: the reset refuses, nothing changes. (Task 1)
2. An untracked file has the same path as a file of the remote branch: it is in the stash. (Task 1)
3. "Don't show again" is set and the branch has no upstream: the dialog explains it. (Task 4)
4. The remote branch was deleted: no reset, the reason is shown. (Tasks 1 and 3)
5. `Enter` pressed twice on the reset button must not reset: the focus starts on Back. (Task 3)

### Task 1: `GitRepo::reset_to_upstream` and IPC

**Files:** create `crates/dc-git/src/repo/upstream_reset.rs`; modify `repo/mod.rs`, `models.rs`,
`lib.rs`, `git_sync_commands.rs`, `command_manifest.rs`, `lib.rs` (IDE), `git_sync_trust_tests.rs`,
`ipc_export_git/mod.rs`, `check-ipc-wiring.mjs`, `git-backend.api.ts`, fake and Tauri adapter.

**Produces:** `reset_to_upstream(&self, expected_head: &str) -> DcResult<UpstreamResetResult>`
with `{ upstream: String, previous_head: String, stashed: bool }`; command
`git_reset_to_upstream(repoPath, expectedHead)`; `GitBackendApi.resetToUpstream?(repoPath, expectedHead)`.

- [ ] Failing tests: diverged and dirty; clean; `HEAD` moved; no upstream; upstream gone; operation in progress; colliding untracked file; Restricted Mode
- [ ] Implement, `cargo test -p dc-git`, regenerate IPC types, commit

### Task 2: Settings

**Produces:** `VersionControlSettings.updateProjectMethod: 'merge' | 'rebase'` (default `merge`)
and `showUpdateProjectDialog: boolean` (default `true`); component `dc-settings-update-project`.

- [ ] Failing test: defaults, import of invalid values, editing on the settings page
- [ ] Implement, commit

### Task 3: `GitUpdateDialogComponent`

**Produces:** `dc-git-update-dialog` with inputs `open`, `repoPath`, `workingCopy`, `method`,
`resetSupported`; outputs `updated: GitSyncCompletedEvent`, `preferenceChanged: { method, showDialog }`,
`resolveConflictsRequested`, `pullRequested`, `closed`. New event kinds `update` and `reset`.

- [ ] Failing tests: merge default, rebase, don't show again, no upstream, conflict, reset preview and confirmation, focus on Back, disabled reset
- [ ] Implement, commit

### Task 4: Wiring

- [ ] Failing tests in `git-sync-actions.spec.ts`: action opens the dialog; direct run with the stored method; no upstream opens the dialog; preferences are stored
- [ ] Implement in `workbench-git-sync-actions.ops.ts` and `workbench-git-sync-dialogs.component.ts`; titles with `...` in menu, catalogs and popups; desktop E2E follows the dialog
- [ ] Docs (`architecture.md`, `ui-spec.md`, `CHANGELOG.md`), `pnpm check`, commit
