# Changelog

All notable changes to **Dev Commander** are documented in this file.

## [1.0.0] - 2026-12-07

First major cross-platform release of **Dev Commander** — a fast, native IDE and standalone developer-tools suite built on **Tauri 2**, **Rust**, **Angular 22 (zoneless)**, **GuiExpert Table**, and a Rust-powered **Super-Editor**.

### Highlights

- **Flagship Desktop IDE + 4 Standalone Apps + `dc` CLI**:
  - **Dev Commander IDE** (`macos` Universal `.dmg`, `windows` `.msi`/`.exe`, `linux` `.AppImage`/`.deb`/`.rpm`)
  - Standalone apps: **Super-Editor**, **File-Compare** (2-way diff, 3-way merge, directory compare), **Git-Browser** (Metro commit graph, branches, staging, worktrees, stash, blame, history), and **Shell Console** (multi-tab cross-platform PTY terminal)
  - **`dc` CLI** (`dc --version`, workspace/file/diff/merge launcher)
- **WebStorm-Grade Code Completion Across TypeScript, JavaScript, Rust, Python & Java**:
  - Full **LSP 3.17** completion protocol (`InsertReplaceEdit`, `completionItem/resolve`, `CompletionContext`, `triggerCharacters`, `$/cancelRequest`) with synchronous `didChange` flush before completion queries
  - Auto-popup as you type, sub-16 ms live filtering, persistent frecency ranking (`1.97 ms` for 2,000 candidates in release builds), `Enter` (Insert) vs. `Tab` (Replace), atomic `additionalTextEdits` auto-imports (single Undo), match highlighting, and sanitized Markdown documentation pane
  - Full LSP/TextMate **Snippet Tabstop Engine** (`$1`, `${1:default}`, `${1|a,b|}`, mirrored tabstops, variables), **Live Templates** registry, **Emmet** in popup, and Tree-sitter AST **Postfix Completion**
  - **Smart Type-Matching Completion** (`Ctrl+Shift+Space`), **Complete Current Statement** (`Cmd/Ctrl+Shift+Enter`), **Hippie / Cyclic Expand Word** (`Alt+/`), and workspace-confined **Import/Path Completion** (`tsconfig.json` `paths` support)
  - **Python** (`tree-sitter-python`, `basedpyright`/`pyright`/`ruff` LSP, `.venv`/Poetry/PDM/uv/Conda discovery behind Workspace Trust, 14 postfix & 8 live templates)
  - **Java** (`tree-sitter-java`, Eclipse `jdtls` LSP, JDK 17+ & Maven/Gradle discovery with isolated SHA-256 `-data` workspace caching & Workspace Trust gate, read-only `jdt://` classfiles, Javadoc tags, 19+ postfix & live templates)
  - **Full-Line Offline FIM & Opt-In Cloud AI Ghost Text** (Ollama `/api/generate` & OpenAI `/v1/completions` FIM, `.dcaiignore` + secret redaction, 128-entry LRU prefix cache with 0 ms continuation slicing, per-buffer cancellation, `Tab` / word / line accept)
  - Dedicated Settings pages (`Code Completion`, `Postfix Completion`, `Live Templates`, `Python`, `Java`) and interactive **LSP Status Popover** with copyable `install_hint`s and Restricted Mode `Trust Folder` controls
- **Full Workbench & Developer Tooling**:
  - 24 curated light, dark & high-contrast themes (WCAG AA / AXE audited) with independent UI Theme & Editor Color Scheme selection
  - Multi-root Project Explorer, Structure Outline, Local History, Streaming SQLite FTS5 + Tree-sitter Workspace Index, Docker Explorer, Database Studio (SQL), HTTP Client, Debugger & Test Runner, Performance Profiler, Architecture Graph, Live Share Collaboration, and Security Center with Workspace Trust
