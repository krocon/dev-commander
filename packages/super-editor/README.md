# @dev-commander/super-editor

Standalone Angular 22 (zoneless) Super-Editor package providing viewport-frame code editing, syntax highlighting, multi-cursor/IME/Vim input, IntelliSense popups, inline AI/ghost text, find/replace, minimap, image/SVG/Markdown preview, and structured JSON/XML/HTML editing.

## Architecture Boundary

- **Layer**: Standalone product library (`packages/super-editor`), paired with Rust crate `crates/dc-editor-core` and standalone app `apps/super-editor-app`.
- **Allowed workspace dependencies**: `@dev-commander/ui-kit`. Must never import `@dev-commander/ide-workbench` or `apps/*`.

## Subpath Entry Points

- `@dev-commander/super-editor` - Full package barrel
- `@dev-commander/super-editor/core` - Lean startup entrypoint (`SuperEditorComponent` + core models/helpers without `StructuredEditorComponent` / GuiExpert Table)
- `@dev-commander/super-editor/structured` - Lazy entrypoint for `StructuredEditorComponent`
- `@dev-commander/super-editor/token` - `EDITOR_BACKEND_API` injection token & models only
- `@dev-commander/super-editor/in-memory` - `InMemoryEditorBackend` browser/test fallback
- `@dev-commander/super-editor/default-intelligence` - `DefaultEditorIntelligenceProvider`
- `@dev-commander/super-editor/jsdoc`, `/completion-helpers` - On-demand completion/JSDoc helpers

## Main Modules

- `src/super-editor.component.ts` + `.html` + `.css` - Thin editor shell coordinating modular services via `SUPER_EDITOR_HOST`
- `src/editor/` - Focused component-scoped services & panes:
  - `editor-buffers.service.ts`, `editor-render-state.service.ts`, `editor-viewport-sync.service.ts`
  - `editor-keyboard.service.ts`, `editor-ime-input.service.ts`, `editor-pointer.service.ts`
  - `editor-completion.service.ts`, `editor-intellisense.service.ts`, `editor-ai-inline.service.ts`
  - `editor-search-a11y.service.ts`, `editor-menus-tabs.service.ts`, `editor-effects.helper.ts`
  - `editor-primary-pane.component.ts`, `editor-secondary-pane.component.ts`, `editor-tab-bar.component.ts`, `editor-status-strip.component.ts`
- `src/editor-find-bar.component.ts`, `src/editor-overlays.component.ts`, `src/editor-deferred-overlays.component.ts`, `src/editor-pickers.component.ts`, `src/editor-minimap.component.ts`, `src/editor-inline-edit-zone.component.ts`, `src/editor-image-viewer.component.ts`, `src/editor-svg-preview.component.ts`
- `src/editor-backend.models.ts` + `src/in-memory/` - Backend contract and modular in-memory editor fallback

## Verification

```bash
pnpm --filter @dev-commander/ide test
pnpm --filter @dev-commander/super-editor-app build
```
