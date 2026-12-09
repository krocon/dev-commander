# @dev-commander/file-compare

Standalone Angular 22 (zoneless) File-Compare package delivering 2-way side-by-side and unified diff, 3-way conflict resolution/merge, and GuiExpert Table directory comparison.

## Architecture Boundary

- **Layer**: Standalone product library (`packages/file-compare`), paired with Rust crate `crates/dc-diff` and standalone app `apps/file-compare-app`.
- **Allowed workspace dependencies**: `@dev-commander/ui-kit`, `@dev-commander/super-editor`. Must never import `@dev-commander/ide-workbench` or `apps/*`.

## Subpath Entry Points

- `@dev-commander/file-compare` - Full package barrel (`FileCompareComponent`, models, helpers)
- `@dev-commander/file-compare/token` - `DIFF_BACKEND_API` injection token and DTO types only
- `@dev-commander/file-compare/in-memory` - `InMemoryDiffBackend` browser/test fallback

## Main Modules

- `src/file-compare.component.ts` - Orchestrator component managing compare mode, options, and state
- `src/file-compare-toolbar.component.ts` - Mode switcher, diff algorithm/whitespace options, and hunk navigation
- `src/file-compare-diff-view.component.ts` - Side-by-side and unified 2-way diff viewer with inline syntax highlighting
- `src/file-compare-merge-view.component.ts` - 3-way conflict resolution and merge editor
- `src/file-compare-folder-view.component.ts` - Deferred directory comparison grid (`GuiExpert Table`)
- `src/diff-backend.api.ts`, `src/diff-backend.in-memory.ts`, `src/diff-merge.helper.ts`, `src/diff-syntax.helper.ts`, `src/file-compare.models.ts`

## Verification

```bash
pnpm --filter @dev-commander/ide test
pnpm --filter @dev-commander/file-compare-app build
```
