# @dev-commander/git-browser

Standalone Angular 22 (zoneless) Git-Browser package providing a 3-column commit log with SVG Metro branch graph via GuiExpert Table, branch tree, staging/commit panel, inline diff via `@dev-commander/file-compare`, worktrees, stash, and blame.

## Architecture Boundary

- **Layer**: Standalone product library (`packages/git-browser`), paired with Rust crate `crates/dc-git` and standalone app `apps/git-browser-app`.
- **Allowed workspace dependencies**: `@dev-commander/ui-kit`, `@dev-commander/file-compare`. Must never import `@dev-commander/ide-workbench` or `apps/*`.

## Key Exports

- **Components**: `GitBrowserComponent` (`<dc-git-browser>`)
- **Backend Contract**: `GIT_BACKEND_API`, `GitBackendApi`, `InMemoryGitBackend`
- **Git Domain Helpers**: `buildBranchTree`, `CommitGraphRow`, `GitStatusSummary`, `BranchRef`, `WorktreeInfo`, `StashEntry`

## Usage

```ts
import { Component } from '@angular/core';
import { GitBrowserComponent } from '@dev-commander/git-browser';

@Component({
  selector: 'dc-git-host',
  imports: [GitBrowserComponent],
  template: `<dc-git-browser repoPath="/path/to/repo" />`,
})
export class GitHostComponent {}
```

## Verification

```bash
pnpm --filter @dev-commander/git-browser build
```
