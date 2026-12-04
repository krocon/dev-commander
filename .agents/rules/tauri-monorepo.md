---
description: "Tauri 2, pnpm + Cargo monorepo boundaries, GuiExpert Table, and Super-Editor rules for Dev Commander"
---

# Tauri 2, Monorepo & IDE Architecture Rules

## 1. Monorepo Package Boundaries

- **No circular dependencies** between workspace packages (`packages/*`) or Rust crates (`crates/*`).
- Dependency flow:
  - Rust: `apps/ide/src-tauri` -> `crates/dc-*` -> `crates/dc-core`
  - Frontend: `apps/ide` -> `packages/ide-workbench` -> `packages/{super-editor,file-compare,git-browser,shell-console}` -> `packages/ui-kit`
- Each standalone-capable product (`super-editor`, `file-compare`, `git-browser`, `shell-console`) MUST work without importing `packages/ide-workbench`. Communication with the host IDE happens through injected interfaces, Signals, and Action registrations.

## 2. Tauri 2 Security & IPC Rules

- All Tauri commands MUST be `async fn` and return `Result<T, DcError>`.
- Never expose arbitrary unrestricted shell execution without explicit user action or workspace context.
- Validate and canonicalize paths where appropriate; handle permission/not-found/binary errors cleanly via typed error codes (`DcErrorCode`).
- Use `tauri::ipc::Channel` for streaming outputs (PTY shell output, npm/pnpm script stdout/stderr, Docker logs, AI CLI streaming, long file/search scans) with explicit cancellation handles.
- Keep `tauri.conf.json` CSP strict; only relax what is strictly required for local assets / WASM (`wasm-unsafe-eval` if WASM editor is loaded).

## 3. Super-Editor Rules (`crates/dc-editor-core` + `packages/super-editor`)

- Starting point is `editlicious`'s `ed-core` architecture (Rope + Viewport Frame rendering + Undo + Encoding + Search + Highlighting).
- **Large files are normal**: Never transfer full document text over IPC on keystrokes, cursor moves, or scroll. Only visible viewport frames, incremental edits, and bounded slices cross IPC.
- **Structured & IDE extensions**:
  - Tree-sitter incremental AST powers Structure/Outline, Code Folding, Sticky Lines, Smart Selection, and Bracket/Tag matching.
  - Gutter supports line numbers (absolute/relative/hybrid), Git diff hunks, CSS color swatches, breakpoints, intention bulb, and runnable script triggers (`package.json` ▶).
  - Format modes: Source Code (JS, TS, Rust, SQL, CSS), JSON (tree/validate/format), XML/HTML (tag tree highlighting, split preview), Markdown (split preview).

## 4. GuiExpert Table Rules

- Use `@guiexpert/angular-table` (`22.x`) + `@guiexpert/table` for all virtualized tables and tree-tables:
  - Git Commit Log & Branch Graph
  - Project/File search results & Find Usages
  - File-Compare Directory Diff tree
  - Docker Containers / Images / Volumes / Registries tables
  - SQL Query Result Data Grid
  - Settings Keymap table
- Always style GuiExpert Table via theme CSS variables (`--dc-*`) so it adapts seamlessly to all 20+ IDE themes.

## 5. Multi-Theme & Visual Polish Rules

- Inspired by WebStorm / IntelliJ Islands UI (`.vorlagen/ui/*`):
  - Separate **IDE Theme** (chrome, toolbars, sidebars, tool windows, popups) from **Editor Color Scheme** (syntax tokens, gutter, caret, selection, diff, console colors), with an option to link them or sync with OS.
  - Support at least 20 curated themes spanning Light, Soft/Paper, Dark, Dimmed, and High-Contrast palettes.
  - Support Compact Mode, adjustable UI zoom, custom UI/Editor/Console fonts, and subtle project-color accenting in the main toolbar.
