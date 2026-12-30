# Design 043: Update Project Dialog

> Date: 2026-12-30. Status: approved by the owner in the chat (whole design, stash before reset).
> Plan: `043-update-project-dialog.plan.md`.

## Intent

`Update Project` (`Cmd+T` / `Ctrl+T`) existed, but always ran `git pull --rebase` without asking.
Like in WebStorm the user decides per update between merge and rebase, or drops the local state
in favor of the remote branch, without a detour through menus.

## Behavior

- **Entry points:** `Cmd+T` / `Ctrl+T`, `Git > Update Project...`, the branch popup and the VCS
  popup run the same action `git.updateProject` and open one dialog. `Enter` starts.
- **Choice:** merge (first start, as in WebStorm) or rebase; afterwards the last used method is
  preselected. The dialog names the branch and its upstream.
- **Don't show again:** stored when `OK` is pressed; the action then runs the stored method
  directly. Both values are editable in `Settings > Version Control`. A reset is never stored.
- **Reset to Remote Branch:** fetches the upstream remote, then lists the local commits that
  leave the branch and the uncommitted files. Only a second confirmation resets. Uncommitted
  changes (also untracked files) go to the stash first and come back with `Unstash Changes...`.
- **Conflicts** and stopped operations are shown as in the Pull dialog.
- **No upstream:** the dialog says so and leads to `Pull...`, also with "Don't show again" set.
- **Remote workspaces:** merge and rebase work; the reset button is disabled with a reason,
  because stash and reset are local only so far.

## Decisions

- **D1 Reset is one Rust operation** (`GitRepo::reset_to_upstream`), not stash + reset over two
  IPC calls: it refuses when `HEAD` is no longer the commit of the preview, and never resets when
  the stash failed.
- **D2 Preview reuses** `fetch`, `getStatus` and `pushPreview`. The status (with the expected
  `HEAD`) is read before the commit list, so a commit made in between makes the reset refuse.
- **D3 Unsaved editor changes** are saved first by the existing working-copy protection and
  therefore end up in the stash as well.
- **D4 Ignored files** are not stashed (they can be huge build folders); Git replaces one only if
  the remote branch tracks the same path.

## Approaches

1. **Own small dialog on the existing pull logic (chosen).**
2. Extending `Pull...`: rejected, that dialog is about choosing remote and branch.
3. Only a setting "merge or rebase": rejected, it does not ask per update and offers no reset.

## Out of scope

Reset in remote workspaces, updating several attached projects at once, the standalone Git app.
