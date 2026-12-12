# @dev-commander/git-browser

Standalone Angular 22 (zoneless) Git-Browser package providing a 3-column commit log with SVG Metro branch graph via GuiExpert Table, branch tree, staging/commit panel, AI commit/PR workflows, inline diff via `@dev-commander/file-compare`, worktrees, stash, file history, and blame.

## Architecture Boundary

- **Layer**: Standalone product library (`packages/git-browser`), paired with Rust crate `crates/dc-git` and standalone app `apps/git-browser-app`.
- **Allowed workspace dependencies**: `@dev-commander/ui-kit`, `@dev-commander/file-compare`. Must never import `@dev-commander/ide-workbench` or `apps/*`.

## Subpath Entry Points

- `@dev-commander/git-browser` - Full package barrel (`GitBrowserComponent`, models, helpers)
- `@dev-commander/git-browser/token` - `GIT_BACKEND_API` injection token and DTO types only
- `@dev-commander/git-browser/in-memory` - `InMemoryGitBackend` browser/test fallback

## Main Modules

- `src/git-browser.component.ts` - Top-level shell coordinating views, signals, and keyboard shortcuts
- `src/git-topbar.component.ts` - Branch selector, fetch/pull/push controls, and view switcher
- `src/git-log-view.component.ts` + `src/git-browser.renderers.ts` - 3-column Log + SVG Metro graph (`GuiExpert Table`)
- `src/git-staging-view.component.ts` - Changelists, hunk staging, commit composer, and AI commit actions
- `src/git-worktrees-stash-view.component.ts`, `src/git-file-history-tab.component.ts`, `src/git-advanced-panels.component.ts`, `src/git-modals.component.ts`
- `src/git-revision-picker-dialog.component.ts`, `src/git-branch-tag-picker-dialog.component.ts`, `src/git-directory-diff-dialog.component.ts` - Standalone dialogs for comparing a file or folder with a revision, branch or tag (`GuiExpert Table`), sharing `src/git-picker-grid.helper.ts` (selection, keyboard, badges)
- `src/git-rollback-dialog.component.ts`, `src/git-browser-scope.service.ts` - Rollback confirmation and path scope of the commit view
- `src/git-browser-ops.service.ts`, `src/git-browser-staging-ai.service.ts` - Component-scoped operation services
- `src/git-backend.api.ts`, `src/git-backend.in-memory.ts` (+ `-paths.ts`, `-revisions.ts`), `src/git-backend.fixtures.ts`, `src/git-graph.helper.ts`, `src/git-changelist.helper.ts`

## Verification

```bash
pnpm --filter @dev-commander/ide test
pnpm --filter @dev-commander/git-browser-app build
```
