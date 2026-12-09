# @dev-commander/ide-workbench

Full-featured Angular 22 (zoneless) IDE tool-window panels, domain services, settings dialog, and workbench stores for Dev Commander.

## Architecture Boundary

- **Layer**: Composite IDE workbench package (`packages/ide-workbench`), consumed exclusively by `apps/ide`.
- **Allowed workspace dependencies**: `@dev-commander/ui-kit`, `@dev-commander/super-editor`, `@dev-commander/file-compare`, `@dev-commander/git-browser`, `@dev-commander/shell-console`.
- Must never import `apps/*` or `@dev-commander/tauri-adapters`.

## Subpath Entry Points (Code-Splitting)

Startup code in `apps/ide` imports lean subpaths so heavy panels and non-startup services stay in lazy chunks:

- `@dev-commander/ide-workbench/tokens` - Domain models, injection tokens, and `WorkbenchServiceRegistry`
- `@dev-commander/ide-workbench/project-explorer`, `/search`, `/lsp`, `/settings`, `/frameworks`, `/local-history`, `/tab-actions`
- `@dev-commander/ide-workbench/ai`, `/ai-agent`, `/debug`, `/testing`, `/http-client`, `/web-studio`, `/profiler`, `/docker`, `/database`, `/remote`, `/marketplace`, `/extensions`, `/architecture`, `/collab`, `/analysis`, `/productivity`, `/services-panel`, `/security`
- Dedicated `/*-service` subpaths (`ai-service`, `ai-agent-service`, `debug-service`, `testing-service`, `http-client-service`, `web-studio-service`, `profiler-service`, `marketplace-service`, `remote-service`, `architecture-service`, `collab-service`, `analysis-service`, `productivity-service`, `services-panel-service`, `security-service`) for on-demand service instantiation via `LazyWorkbenchServices`
- Dedicated `/*-in-memory` subpaths for browser/test fallback fakes

## Main Modules

- `src/project-explorer/` - Virtualized multi-root project tree (`ProjectExplorerComponent`, `ProjectExplorerOverlaysComponent`, `ProjectExplorerService`)
- `src/lsp/` - LSP orchestrator, diagnostics/Problems panel, language packs, and registry (`LspService`, `ProblemsPanelComponent`, `LspStatusPopoverComponent`)
- `src/search/` - Find in Files, Search Everywhere, Quick Nav, and Bookmarks
- `src/settings/` - Multi-page Settings dialog (`settings.models.ts`, `settings-tree.models.ts`, `settings-catalog.models.ts`, `SettingsStoreService`)
- `src/ai/`, `src/ai-agent/` - AI Assistant, Inline AI, MCP management, autonomous Agent Loop & Agent Sessions
- `src/debug/`, `src/testing/`, `src/http-client/`, `src/web-studio/`, `src/profiler/`, `src/docker/`, `src/database/`, `src/remote/`, `src/security/`, `src/productivity/` - Tool-window feature slices
- `src/runtime/lazy-service-registry.ts` - Synchronous registration bridge between lazily loaded services and `LazyWorkbenchServices`

## Verification

```bash
pnpm --filter @dev-commander/ide test
pnpm boundaries:check
```
