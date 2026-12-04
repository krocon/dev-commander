# @dev-commander/file-compare

Standalone Angular 22 (zoneless) File-Compare package delivering 2-way side-by-side and unified diff, 3-way conflict resolution/merge, and GuiExpert Table directory comparison.

## Architecture Boundary

- **Layer**: Standalone product library (`packages/file-compare`), paired with Rust crate `crates/dc-diff` and standalone app `apps/file-compare-app`.
- **Allowed workspace dependencies**: `@dev-commander/ui-kit`, `@dev-commander/super-editor`. Must never import `@dev-commander/ide-workbench` or `apps/*`.

## Key Exports

- **Components**: `FileCompareComponent` (`<dc-file-compare>`)
- **Backend Contract**: `DIFF_BACKEND_API`, `DiffBackendApi`, `InMemoryDiffBackend`
- **Diff & Merge Models**: `DiffAlgorithm`, `DiffOptions`, `FullDiffResult`, `MergeResult`, `DirDiffEntry`, `computeJsDiff`, `mergeJsThreeWay`

## Usage

```ts
import { Component } from '@angular/core';
import { FileCompareComponent } from '@dev-commander/file-compare';

@Component({
  selector: 'dc-compare-host',
  imports: [FileCompareComponent],
  template: `<dc-file-compare />`,
})
export class CompareHostComponent {}
```

## Verification

```bash
pnpm --filter @dev-commander/file-compare build
```
