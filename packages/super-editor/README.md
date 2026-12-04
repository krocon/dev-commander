# @dev-commander/super-editor

Standalone Angular 22 (zoneless) Super-Editor package providing viewport-frame code editing, syntax highlighting, find/replace, breadcrumbs, gutter decorations, and structured JSON/XML/HTML/Markdown split editing.

## Architecture Boundary

- **Layer**: Standalone product library (`packages/super-editor`), paired with Rust crate `crates/dc-editor-core` and standalone app `apps/super-editor-app`.
- **Allowed workspace dependencies**: `@dev-commander/ui-kit`. Must never import `@dev-commander/ide-workbench` or `apps/*`.

## Key Exports

- **Components**: `SuperEditorComponent` (`<dc-super-editor>`), `StructuredEditorComponent` (`<dc-structured-editor>`)
- **Backend Contract**: `EDITOR_BACKEND_API`, `EditorBackendApi`, `InMemoryEditorBackend`
- **Structured & IDE Helpers**: `formatJsonText`, `validateJsonc`, `queryJsonPath`, `parseXmlTree`, `validateXml`, `queryXPath`, `renderMarkdownGfm`, `expandEmmet`

## Usage

```ts
import { Component } from '@angular/core';
import { SuperEditorComponent } from '@dev-commander/super-editor';

@Component({
  selector: 'dc-editor-host',
  imports: [SuperEditorComponent],
  template: `<dc-super-editor />`,
})
export class EditorHostComponent {}
```

## Verification

```bash
pnpm --filter @dev-commander/super-editor build
```
