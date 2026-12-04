# Architektur - Dev Commander

> Zentrale Architektur-Referenz fuer **Dev Commander** (`https://github.com/krocon/dev-commander`).
> Stack: **Tauri 2** + **Rust (Edition 2024)** + **Angular 22 (zoneless, Signals)** + **GuiExpert Table (`@guiexpert/angular-table@22`)** + **Super-Editor (`dc-editor-core`)**.

---

## 1. Leitbild & Produktstrategie (Monorepo)

Dev Commander ist eine moderne, schnelle Cross-Platform-IDE (macOS, Linux, Windows) im Stil von **WebStorm / IntelliJ IDEA** (Islands UI, siehe `.vorlagen/ui/`).

Durch das duale **pnpm Workspace + Cargo Workspace Monorepo** entstehen vier Kernmodule zugleich als **wiederverwendbare Bibliotheken** (`packages/*` + `crates/*`) und als **eigenstaendige Produkte** (`apps/*`):

| Produkt | Rust-Crate | Angular-Package | Standalone-App (spaeter) | Rolle in der IDE |
|---|---|---|---|---|
| **Super-Editor** | `crates/dc-editor-core` | `packages/super-editor` | `apps/super-editor-app` | Code-, JSON-, XML-, HTML-, Markdown-Editor mit Gutter, Folding, LSP |
| **File-Compare** | `crates/dc-diff` | `packages/file-compare` | `apps/file-compare-app` | 2-Wege/3-Wege Datei- & Ordner-Vergleich + Merge |
| **Git-Browser** | `crates/dc-git` | `packages/git-browser` | `apps/git-browser-app` | Branch-Baum, Commit-Graph, Log, Staging, Commit, Blame, Worktrees |
| **Shell (Console)** | `crates/dc-shell` | `packages/shell-console` | `apps/shell-app` | Integriertes Multi-Tab PTY-Terminal (Bash/Zsh/Pwsh) + AI-Agent-Starter |
| **Dev Commander IDE** | `apps/ide/src-tauri` + `dc-core`, `dc-lsp`, `dc-docker`, `dc-ai` | `packages/ui-kit`, `packages/ide-workbench` | `apps/ide` | Komplette IDE (JS/TS, SQL, Rust, npm/pnpm, NestJS/Angular/Vue/React, Git, Docker, KI) |

---

## 2. Systemueberblick

```text
+----------------------- WebView / Browser (Angular 22, zoneless) -----------------------+
|  apps/ide  -->  packages/ide-workbench                                                 |
|                 |-- packages/super-editor   (Frame-Renderer, JSON/XML/HTML/MD Split)   |
|                 |-- packages/file-compare   (Diff/Merge + Ordnervergleich via GE-Table)|
|                 |-- packages/git-browser    (Branches, Commit-Graph via GE-Table)      |
|                 |-- packages/shell-console  (Multi-Tab PTY-Terminal + AI-Agents)       |
|                 +-- packages/ui-kit         (20+ Themes, Docking, Menues, Keymaps)     |
|                                                                                        |
|  Einzige IPC-Grenze: typisierte *Api-Fassaden (Tauri invoke/Channel + Browser-Fake)    |
+-----------------------------------------|----------------------------------------------+
                                          | Tauri 2 IPC (async commands + Channels)
+----------------------- Native Backend (Rust Workspace, Tauri 2) -----------------------+
|  apps/ide/src-tauri  (duenne async Command-Schicht, Window/Menu/Dialog-Integration)    |
|   |-- crates/dc-core         (DcError, Settings, Themes, Keymaps, Atomic FS, Project)  |
|   |-- crates/dc-editor-core  (Rope, Frames, Undo, Search, Highlight, Tree-sitter, LSP) |
|   |-- crates/dc-diff         (Myers/Patience/Histogram Diff, 3-Wege-Merge, Dir-Diff)   |
|   |-- crates/dc-git          (Git Status, Log/Graph, Branches, Worktrees, Stash, Diff) |
|   |-- crates/dc-shell        (portable-pty Sessions, VT100/ANSI, CWD-Tracking)         |
|   |-- crates/dc-lsp          (LSP-Client: TS/JS, rust-analyzer, SQL, HTML/CSS/JSON)    |
|   |-- crates/dc-docker       (Docker Engine & Registry Explorer, Logs, Compose)        |
|   +-- crates/dc-ai           (Claude Code, Gemini CLI, ChatGPT/Codex, API & MCP)       |
+----------------------------------------------------------------------------------------+
```

---

## 3. Verzeichnisstruktur

```text
dev-commander/
├── Cargo.toml                     # Root Cargo Workspace
├── pnpm-workspace.yaml            # Root pnpm Workspace (packages/*, apps/*)
├── package.json                   # Root-Skripte (dev, build, test, lint, format, rust:*, check)
├── tsconfig.base.json             # Gemeinsame strikte TS-6- & Angular-22-Optionen
├── eslint.config.js               # ESLint 10 + angular-eslint 22 Flat Config
├── AGENTS.md / GEMINI.md / CLAUDE.md
├── .agents/rules/                 # Modulare Regeln (Angular 22, Rust/rustic-prompt, Tauri/Monorepo)
├── .github/instructions/          # Cross-IDE Regeln (VS Code / Copilot / JetBrains)
├── .prompts/                      # Schrittweise Umsetzungs-Prompts (000-init.md ... 020-*.md)
├── docs/                          # architecture.md, editlicious-analysis.md, ui-spec.md
├── crates/
│   ├── dc-core/                   # Gemeinsame Typen, Fehler, Themes, Settings, FS-Helfer
│   ├── dc-editor-core/            # Super-Editor Engine (Startpunkt: editlicious ed-core)
│   ├── dc-diff/                   # File-Compare Engine
│   ├── dc-git/                    # Git-Browser Engine
│   └── dc-shell/                  # PTY-Shell Engine
│   # spaeter per Prompt: dc-lsp, dc-docker, dc-ai
├── packages/
│   └── ui-kit/                    # @dev-commander/ui-kit: 20+ Themes, Tokens, Docking, Actions
│   # spaeter per Prompt: super-editor, file-compare, git-browser, shell-console, ide-workbench
└── apps/
    └── ide/                       # Dev Commander IDE (Angular 22 + src-tauri/ Tauri 2)
    # spaeter per Prompt: super-editor-app, file-compare-app, git-browser-app, shell-app
```

---

## 4. Architekturentscheidungen (ADR)

| Nr. | Entscheidung | Begruendung |
|---|---|---|
| A1 | **Tauri 2 + Rust (Edition 2024) + Angular 22 (zoneless, Signals)** | Native Desktop-Performance, kleiner Footprint, volle Wiederverwendung von Wissen aus `editlicious`, `color-commander`, `comic-commander-tauri`. |
| A2 | **Duales Monorepo (pnpm Workspaces + Cargo Workspace)** | Saubere Trennung zwischen IDE-Shell und eigenstaendigen Produkten (**Super-Editor**, **File-Compare**, **Git-Browser**, **Shell-Console**). |
| A3 | **Neuer Super-Editor auf Basis von `editlicious` `ed-core`** (statt 1:1-Kopie oder WASM-Web-Component) | Siehe `docs/editlicious-analysis.md`: Zero-Copy-Puffer zwischen Editor, LSP, Tree-sitter, Git und Diff; volle Large-File-Staerke ohne Video-/Demo-Ballast. |
| A4 | **GuiExpert Table (`@guiexpert/angular-table@22` + `<guiexpert-table-signal>`)** fuer alle Listen/Grids | Virtuelles horizontales & vertikales Scrollen fuer Millionen Zeilen (Git Log + Graph, SQL-Ergebnisse, Search-in-Files, Docker-Tabellen, Ordner-Diff, Keymaps) nativ zoneless mit Angular-22-Signals. |
| A5 | **Pure Rust Crates (`crates/*`) ohne Tauri-Abhaengigkeit** | Alle Fachlogik ist schnell per `cargo test` ohne GUI testbar und in CLI-/Standalone-Apps wiederverwendbar. |
| A6 | **Getrennte IDE-Themes & Editor-Farbschemata (20+ Themes)** | Wie in WebStorm (`.vorlagen/ui/img_setup_01.png`): vollstaendige CSS-Token-Architektur (`--dc-*`, `--ed-*`, `--syn-*`), OS-Sync, Compact Mode, Projekt-Farbakzent in der Toolbar, High-Contrast & Farbsehschwaeche-Option. |
| A7 | **Dev-Server-Port `1460`** | Parallel startbar zu Schwesterprojekten (`1420` files-and-folders, `1430` comic-commander, `1440` editlicious, `1450` color-commander). |
| A8 | **Sprachen Stufe 1: JS, TypeScript, SQL, Rust + npm/pnpm & Frameworks (NestJS, Angular, Vue, React)** | Einheitliche LSP-Orchestrierung (`dc-lsp`), automatische Framework- & `package.json`/`Cargo.toml`-Erkennung, Run-Konfigurationen & Gutter-Play-Buttons. |
| A9 | **KI-Integration (Claude Code, ChatGPT/Codex, Gemini)** | Zweigleisig: (1) Native CLI-Agenten direkt als Tabs im integrierten Terminal (`AI Agents`-Menue, `img_shell.png`), (2) Inline-Code-Generierung (`Generate Code with AI...`, `img_main_menu_code.png`) & Chat-/Kontext-Panel ueber Provider-Abstraktion (`dc-ai`). |
| A10 | **Cross-Platform von Tag 1** | Strikte `#[cfg]`-Kapselung (gemaess `rustic-prompt`), `PathBuf` statt String-Pfade, Plattform-Keymaps (`macOS`, `Windows/Linux`, `WebStorm`, `VS Code`). |
| A11 | **Angular 22 Best Practices (`angular.dev/ai/develop-with-ai`)** | Kein `standalone: true`, kein manuelles `ChangeDetectionStrategy.OnPush`, Signals/Computed/LinkedSignal, Signal Forms, `input()`/`output()`/`model()`, `inject()`, kein `CommonModule`/`ngClass`/`ngStyle`. |
| A12 | **Zentrale Aktions- & Keymap-Architektur** | Ein einziger `KeyboardDispatcher`, alle Menuepunkte, Toolbar-Buttons, Kontextmenues und Shortcuts laufen ueber dieselbe Action-ID mit Konflikterkennung (`img_setup_keymaps.png`). |

---

## 5. Tauri IPC & Streaming-Vertrag

| Command | Input | Output | Crate |
|---|---|---|---|
| `get_app_info` | - | `AppInfo { name, version, os, arch, tauriVersion }` | `dc-core` |
| `list_themes` | - | `ThemeDescriptor[]` (24 WCAG-AA-gepruefte Themes) | `dc-core` |
| `load_appearance_settings` | `configDir?: string` | `AppearanceSettings` | `dc-core` |
| `save_appearance_settings` | `settings: AppearanceSettings, configDir?: string` | `AppearanceSettings` | `dc-core` |
| `load_workspace_layout` | `configDir?: string` | `WorkspaceLayout` | `dc-core` |
| `save_workspace_layout` | `layout: WorkspaceLayout, configDir?: string` | `WorkspaceLayout` | `dc-core` |
| `load_keymap_config` | `configDir?: string` | `KeymapConfig` | `dc-core` |
| `save_keymap_config` | `config: KeymapConfig, configDir?: string` | `KeymapConfig` | `dc-core` |
| `detect_keymap_conflicts` | `bindings: KeyBindingEntry[]` | `KeymapConflict[]` | `dc-core` |
| `load_workspace_state` / `open_project` / `mark_directory` | `rootPath`, `attach`, `mark` | `WorkspaceState` | `dc-core` |
| `read_directory_tree` / `create_fs_entry` / `rename_fs_entry` / `delete_fs_entry` | `path`, `projectRoot` | `ProjectTreeNode[]` / `DeleteResult` | `dc-core` |
| `list_local_history` / `restore_local_history` | `filePath` / `snapshotId` | `HistorySnapshot[]` | `dc-core` |
| `editor_open_file` / `editor_create_buffer` / `editor_get_frame` / `editor_search` | `bufferId`, `firstLine`, `visibleRows` | `ViewportFrame` / `SearchMatch[]` | `dc-editor-core` |
| `editor_get_outline` / `editor_get_folds` / `editor_get_sticky_lines` | `text`, `language` | `SymbolNode[]` / `FoldRange[]` / `StickyLine[]` | `dc-editor-core` |
| `workspace_search` / `workspace_replace_in_files` / `list_workspace_files` / `list_bookmarks` / `toggle_bookmark` | `root`, `WorkspaceSearchOptions`, `Channel<WorkspaceSearchHit>` | `ReplaceSummary` / `BookmarkEntry[]` | `dc-core` |
| `diff_compute` / `diff_merge_three_way` / `diff_compare_directories` | `left`, `right`, `base?`, `DiffOptions` | `FullDiffResult` / `MergeResult` / `DirDiffEntry[]` | `dc-diff` |
| `docker_daemon_status` / `docker_discover_compose` / `docker_load_registries` / `docker_save_registries` | `workspaceRoot` / `RegistryConfig[]` | `DaemonStatus` / `ComposeProject[]` / `RegistryConfig[]` | `dc-docker` |
| `structured_format_json` / `structured_render_markdown` / `structured_expand_emmet` | `text`, `JsonFormatMode` / `abbreviation` | `string` / `MarkdownRenderResult` | `dc-editor-core` |
| `git_status` / `git_log_graph` / `git_branches` / `git_commit_detail` / `git_worktrees` | `repoPath`, `CommitFilter?` | `GitStatusSummary` / `CommitGraphRow[]` / `WorktreeInfo[]` | `dc-git` |
| `workspace_scan_packages` / `framework_generate_preview` | `workspaceRoot` / `FrameworkGeneratorKind` | `WorkspacePackagesReport` / `GeneratedFile[]` | `dc-core` |
| `lsp_detect_servers` / `lsp_extract_rust_runnables` | `workspaceRoot` / `source` | `DetectedServer[]` / `RustRunnableTarget[]` | `dc-lsp` |
| `sql_test_connection` / `sql_introspect_schema` / `sql_execute_query` / `sql_export_result` | `ConnectionConfig`, `sql`, `ExportFormat` | `DatabaseSchema` / `QueryResult` / `string` | `dc-sql` |
| `ai_detect_cli_agents` / `ai_collect_project_rules` / `ai_load_mcp_servers` / `ai_save_mcp_servers` / `ai_list_exposed_mcp_tools` | `workspaceRoot`, `optIn` | `CliAgentProfile[]` / `ContextBundle` / `McpServerConfig[]` | `dc-ai` |
| `shell_spawn_session` / `shell_write_input` / `shell_resize` / `shell_signal` / `shell_close_session` | `SpawnShellRequest`, `Channel<ShellOutputChunk>` | `ShellSessionInfo` + Stream | `dc-shell` |
| `read_directory` | `path: string` | `DirEntry[]` | `dc-core` |
| `read_text_preview` | `path: string, maxBytes?: number` | `FilePreview` | `dc-core` |
| `detect_shell_profiles` | - | `ShellProfile[]` | `dc-shell` |

Jeder weitere Feature-Prompt dokumentiert seine neuen Commands und Channel-Events in diesem Abschnitt sowie in `.prompts/NNN-<slug>.design.md`.

---

## 6. Performance-Benchmarks (Prompt 019, Release-Build auf Apple Silicon)

Ausgefuehrt via `pnpm bench:rust` (`cargo test --release -- --ignored measure_ --nocapture`):

| Benchmark | Zielwert | Gemessen | Status |
|---|---|---|---|
| `dc-editor-core`: 5.000.000 Zeilen `viewport_frame(60x160)` | `< 5 ms` | `0.069 ms` (`68.9 us`) | Bestanden |
| `dc-editor-core`: 50 MB Einzelzeile `viewport_frame` | `< 5 ms` | `0.047 ms` (`47.1 us`) | Bestanden |
| `dc-diff`: 50.000-Zeilen-Diff (Myers/Patience + Inline) | `< 100 ms` | `17.51 ms` | Bestanden |
| `dc-git`: 50.000 Commits Metro-Graph-Lanes | `< 300 ms` | `11.63 ms` | Bestanden |
