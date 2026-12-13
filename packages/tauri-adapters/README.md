# @dev-commander/tauri-adapters

Shared, strictly typed Tauri 2 IPC adapters and Rust-generated DTO bindings consumed by `apps/ide` and all standalone desktop apps (`apps/*-app`).

## Architecture Boundary

- **Layer**: IPC adapter boundary (`packages/tauri-adapters`).
- **Allowed workspace dependencies**: `@dev-commander/ui-kit`, `@dev-commander/super-editor`, `@dev-commander/file-compare`, `@dev-commander/git-browser`, `@dev-commander/shell-console`.
- Must never import `@dev-commander/ide-workbench` or `apps/*`.

## Entry Points & Main Modules

- `src/index.ts` - Root barrel re-exporting typed IPC helpers and domain adapters
- `src/ipc.ts` - Low-level `invoke()` / `Channel` wrapper with browser-mode runtime detection (`isTauriRuntime`)
- `src/generated/ipc-types.ts` - Auto-generated TypeScript DTOs exported from Rust via `pnpm ipc:types:generate` (checked by `pnpm ipc:types:check`)
- `src/editor.ts` (`TauriEditorBackend`) - Super-Editor IPC adapter (`dc-editor-core`)
- `src/diff.ts` (`TauriDiffBackend`) - File-Compare & 3-way merge IPC adapter (`dc-diff`)
- `src/git.ts` (`TauriGitBackend`) - Git-Browser IPC adapter (`dc-git`)
- `src/shell.ts` (`TauriShellBackend`) - PTY Shell streaming IPC adapter (`dc-shell`)
- `src/clipboard.ts` (`TauriClipboardBackend`) - Native system clipboard (`clipboard_*` commands, IDE only) with `navigator.clipboard` fallback in web mode
- `src/appearance.ts` - Desktop appearance/theme persistence adapter
- `src/standalone.ts` (`StandaloneDesktopBridge`) - Shared native file/dialog/window bridge for standalone apps

## Verification

```bash
pnpm ipc:check
pnpm ipc:types:check
pnpm --filter @dev-commander/ide test
```
