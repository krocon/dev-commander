# @dev-commander/shell-console

Standalone Angular 22 (zoneless) multi-tab PTY Shell Console package with ANSI rendering, split panes, clickable file/URL links, custom shell profiles, and an AI Agents launcher menu.

## Architecture Boundary

- **Layer**: Standalone product library (`packages/shell-console`), paired with Rust crate `crates/dc-shell` and standalone app `apps/shell-app`.
- **Allowed workspace dependencies**: `@dev-commander/ui-kit`. Must never import `@dev-commander/ide-workbench` or `apps/*`.

## Subpath Entry Points

- `@dev-commander/shell-console` - Full package barrel (`ShellConsoleComponent`, models, helpers)
- `@dev-commander/shell-console/token` - `SHELL_BACKEND_API` injection token and DTO types only
- `@dev-commander/shell-console/in-memory` - `InMemoryShellBackend` browser/test fallback

## Main Modules

- `src/shell-console.component.ts` - Multi-tab/split PTY terminal host and lifecycle controller
- `src/terminal-pane-viewport.component.ts` - ANSI-rendered terminal viewport, selection, scrollback, and link clicks
- `src/shell-tab-bar.component.ts` - Tab strip, profile launcher, and split controls
- `src/shell-ai-prompt-bar.component.ts` + `src/shell-ai-agent.ts` - Natural-language command generation and AI CLI launcher
- `src/shell-backend.api.ts` + `src/shell-backend.in-memory.ts` - PTY backend contract and browser/test fallback

## Verification

```bash
pnpm --filter @dev-commander/ide test
pnpm --filter @dev-commander/shell-app build
```
