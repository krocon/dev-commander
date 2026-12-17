---
description: "Project-wide engineering, architecture, and workflow rules for Dev Commander"
---

# AGENTS.md - Dev Commander

> Authoritative instructions for AI coding agents (Antigravity, Claude Code, Codex, Copilot, Gemini CLI) working on **Dev Commander** (`https://github.com/krocon/dev-commander`).
>
> **Dev Commander** is a cross-platform IDE for software development (modeled after WebStorm / IntelliJ IDEA) built on **Tauri 2**, **Angular 22 (zoneless)**, **GuiExpert Table**, and a Rust-powered **Super-Editor** (starting from `editlicious`'s `ed-core`).

---

## 1. Core Stack & Monorepo Structure

This repository is a dual **pnpm workspace + Cargo workspace** monorepo so core IDE capabilities also ship as standalone libraries and apps (**Super-Editor**, **File-Compare**, **Git-Browser**, **Shell-Console**):

- `crates/` - Pure, Tauri-free Rust engines (100% unit-testable, cross-platform macOS/Linux/Windows):
  - `crates/dc-core` - Shared domain models, `FsError`, atomic file I/O, settings, keymaps, theme registry, workspace metadata
  - `crates/dc-editor-core` - Super-Editor engine (forked/evolved from `editlicious` `ed-core`: Rope, Frames, Tree-sitter, Folding, LSP hooks, Diff)
  - `crates/dc-diff` - File-Compare & 3-way Merge engine + directory compare
  - `crates/dc-git` - Git-Browser engine (status, log/graph, branches, worktrees, stash, blame, patch)
  - `crates/dc-shell` - Cross-platform PTY shell engine (bash, zsh, pwsh) + ANSI/VT100 state
  - `crates/dc-lsp` - Language Server Protocol client (JS/TS, Rust, SQL, HTML/CSS/JSON/XML)
  - `crates/dc-docker` - Docker & Container Registry engine
  - `crates/dc-ai` - AI provider & CLI agent bridge (Claude Code, Gemini CLI, ChatGPT/Codex, MCP)
- `packages/` - Reusable Angular 22 (zoneless) packages:
  - `packages/ui-kit` (`@dev-commander/ui-kit`) - Theme tokens (20+ selectable themes), Action/Keymap system, Tool Window docking, Split Panes, Menus, Popups, Dialogs, GuiExpert Table wrappers
  - `packages/super-editor` (`@dev-commander/super-editor`) - Super-Editor component (Source, JSON, XML, HTML, Markdown split)
  - `packages/file-compare` (`@dev-commander/file-compare`) - Side-by-side / Unified Diff & Folder Compare UI
  - `packages/git-browser` (`@dev-commander/git-browser`) - Git Log/Graph, Branches, Staging, Diff, Worktrees UI
  - `packages/shell-console` (`@dev-commander/shell-console`) - Multi-tab Terminal & AI Agents runner UI
  - `packages/ide-workbench` (`@dev-commander/ide-workbench`) - Project Explorer, Structure, npm/pnpm Scripts, Docker, SQL, AI Assistant, Settings UI
- `apps/ide/` - Flagship **Dev Commander** desktop app (Angular 22 frontend + `src-tauri/` Tauri 2 shell)
- `apps/*-app/` - Standalone product shells (Super-Editor, File-Compare, Git-Browser, Shell) added in later prompts

---

## 2. Detailed Rule Modules (MUST Follow)

Read and follow these specialized rule files in `.agents/rules/` whenever working in their domain:

- **Angular 22 & TypeScript**: `.agents/rules/angular-22.md` (derived from `https://angular.dev/ai/develop-with-ai`)
- **Rust & Cross-Platform Quality**: `.agents/rules/rust-guidelines.md` (derived from `https://github.com/Ranrar/rustic-prompt`)
- **Tauri 2, Monorepo & IDE Architecture**: `.agents/rules/tauri-monorepo.md`

---

## 3. Non-Negotiable Architecture Rules

1. **Rust owns heavy state & I/O; Angular renders frames & views.**
   - Large files, file trees, git histories, diffs, LSP indices, PTY streams, and Docker streams live in Rust crates under `crates/`.
   - Never push entire multi-megabyte files or unbounded commit histories across Tauri IPC. Stream via `tauri::ipc::Channel` or viewport/frame slices.
2. **Tauri-free Rust core.**
   - All business logic lives in `crates/*` with zero dependency on `tauri`.
   - `apps/ide/src-tauri/src/commands.rs` is a thin, `async` IPC layer that delegates to `crates/*` and moves blocking work into `tokio::task::spawn_blocking`.
3. **Single typed IPC boundary in Angular.**
   - Only `core/backend/ipc.ts` (or dedicated typed `*Api` services) may call `@tauri-apps/api/core`'s `invoke()`.
   - Every `*Api` must support a browser fallback/fake so `pnpm dev:web` and unit tests run without a Tauri runtime.
4. **GuiExpert Table for all high-volume grids & trees.**
   - Use `@guiexpert/angular-table` / `@guiexpert/table` for Git Log + Graph, Project/Directory tables, Docker containers/images, Search in Files results, Problems/Diagnostics, SQL Data Viewer, and Keymaps.
5. **Design Tokens & Multi-Theme discipline.**
   - Never hardcode hex/rgb/hsl colors in component CSS. Every color, radius, shadow, and font comes from CSS custom properties (`--dc-*`, `--ed-*`, `--syn-*`) defined in `@dev-commander/ui-kit`.
   - IDE UI Theme and Editor Color Scheme are independently selectable (matching `.vorlagen/ui/img_setup_01.png`), with live switching and OS-sync support.
6. **Keyboard-first & Accessible.**
   - Every command belongs to the central Action Catalog + Keymap system (customizable in Settings > Keymap).
   - Follow WCAG AA contrast, visible focus indicators, keyboard navigation, and focus traps in modals.
7. **Text Hygiene.**
   - Keep code, config, and docs clean: prefer plain ASCII punctuation (`"`, `'`, `-`) in config/code/technical Markdown, no zero-width or non-breaking spaces.
   - **Exception for UI translation catalogs & localized OS menus:** User-facing UI translation catalogs (`packages/ui-kit/src/i18n/catalogs/*`) and localized native OS menu label tables (`apps/ide/src-tauri/src/menu.rs`) are explicitly exempt from the ASCII-only rule and MUST use genuine target-language characters (for example German `ä`, `ö`, `ü`, `ß`, `Ä`, `Ö`, `Ü`).

---

## 4. Verification & Git Workflow

- **Branch & Merge Policy:** Direct work and merges on `main` (`https://github.com/krocon/dev-commander.git`) are explicitly permitted by the repository owner.
- **Definition of Done before every commit:**
  1. Design notes written (for feature prompts: `.prompts/NNN-<slug>.design.md`).
  2. Rust checks pass: `pnpm rust:fmt`, `pnpm rust:lint` (`cargo clippy --all-targets -- -D warnings`), `pnpm rust:test`.
  3. Frontend checks pass: `pnpm format:check`, `pnpm lint`, `pnpm test`, `pnpm build`.
  4. Full gate passes: `pnpm check`.
  5. Documentation updated (`docs/architecture.md`, prompt status in `.prompts/README.md`).
- **GitHub Actions (`.github/workflows/`):**
  - `ci.yml` (**CI**) runs on every push and pull request to `main`: Linux + Windows only (verify gate, web E2E, desktop E2E, remote workspace integration). A newer commit on the same branch or pull request cancels the run it supersedes.
  - `nightly.yml` (**Nightly Full Platform**) runs every night and on demand ("Run workflow", inputs `platforms` and `tests`): the same jobs plus macOS verify and macOS desktop E2E. macOS is not part of the push gate because hosted macOS arm64 runners are scarce and GitHub drops a job that no runner picked up within about 15 minutes. If a macOS job is cancelled for that reason, use "Re-run failed jobs".
  - `ci-suite.yml` holds the job definitions for both; change jobs there, not in the two callers.
  - Failed E2E runs upload `playwright-report/` and `test-results/` as workflow artifacts.
- **Never touch `.vorlagen/`** (read-only UI reference templates).
- **Never write into real user home/project data during tests**; always use temporary directories (`tempfile::TempDir` in Rust, isolated fakes in Vitest).

---

## 5. Standard Commands

| Purpose | Command |
|---|---|
| Install workspace deps | `pnpm install` |
| Run IDE in browser (dev) | `pnpm start` (port `1460`) |
| Run IDE in Tauri desktop (dev) | `pnpm tauri:dev` |
| Build all packages & IDE | `pnpm build` |
| Frontend tests (Vitest) | `pnpm test` |
| Lint & Format | `pnpm lint`, `pnpm format`, `pnpm format:check` |
| Rust checks | `pnpm rust:fmt`, `pnpm rust:lint`, `pnpm rust:test` |
| Full verification gate | `pnpm check` |

---

## 6. Promo Website (`site/`) Sync

- The promo website lives in `site/` and is published to `krocon.de` via the local Astro CV repository at
  `/Users/marckronberg/dev.nosync/astro-krocon-de/public/products/dev-commander/`.
- **Required whenever `site/` changes:** Copy the updated contents of `site/` to
  `/Users/marckronberg/dev.nosync/astro-krocon-de/public/products/dev-commander/` (when that local path exists), e.g.:
  `rsync -a --delete site/ /Users/marckronberg/dev.nosync/astro-krocon-de/public/products/dev-commander/`.
