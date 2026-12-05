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
| **Dev Commander IDE** | `apps/ide/src-tauri` + `dc-core`, `dc-lsp`, `dc-docker`, `dc-ai`, `dc-sql`, `dc-debug`, `dc-test`, `dc-http`, `dc-ext`, `dc-index`, `dc-devtools`, `dc-profile`, `dc-remote`, `dc-k8s`, `dc-arch`, `dc-collab` | `packages/ui-kit`, `packages/ide-workbench` | `apps/ide` | Komplette IDE (JS/TS, SQL, Rust, Frameworks, Git, Docker, KI-Agent, DAP-Debugger, Test-Runner, HTTP/GraphQL, Security/Trust, Indexer/Analyse, Web-Studio/CDP, Profiler, Marketplace/WASM, Remote/K8s, Architektur-Graph, Live Share) |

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
|   |-- crates/dc-sql          (SQLite/SQL Engine, Introspection, Formatter, Export)     |
|   |-- crates/dc-docker       (Docker Engine & Registry Explorer, Logs, Compose)        |
|   |-- crates/dc-ai           (Claude Code, Gemini CLI, ChatGPT/Codex, API & MCP)       |
|   |-- crates/dc-debug        (DAP 1.60+ Client, Breakpoint Groups, launch.json)        |
|   |-- crates/dc-test         (Test Discovery, Parsers, Live Unit Testing, Coverage)    |
|   |-- crates/dc-http         (Native HTTP/REST/GraphQL Client, .http Parser, OpenAPI)  |
|   |-- crates/dc-ext          (Marketplace Open VSX, SHA-256, Sandboxed WASM Ext Host)  |
|   |-- crates/dc-index        (SQLite WAL + FTS5 Background Indexer, Metrics, Clones)   |
|   |-- crates/dc-devtools     (CDP Console/Network/DOM/CSS Inspector, Static Preview)   |
|   |-- crates/dc-profile      (V8 CPU/Folded Flamegraph, Heap Leak Delta, Self-Profile) |
|   |-- crates/dc-remote       (SSH Config/Tunnels/SFTP, Dev Containers + Trust Gate)    |
|   |-- crates/dc-k8s          (Kubeconfig, Workloads, Masked Secrets, Helm, YAML Diff)  |
|   |-- crates/dc-arch         (Workspace/Import Graphs, Tarjan Cycles, Impact, Export)  |
|   +-- crates/dc-collab       (RGA Text CRDT, Host Approval, Roles, .dccollabignore)    |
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
│   ├── dc-core/                   # Gemeinsame Typen, Fehler, Themes, Settings, FS, EditorConfig, Refactor, Scratches, TODOs, Profiles, Tasks, CLI
│   ├── dc-editor-core/            # Super-Editor Engine (Rope, Frames, Tree-sitter, VS Code Ops, Brackets, Postfix, SSR)
│   ├── dc-diff/                   # File-Compare Engine (2-/3-Wege-Diff/Merge, Dir-Diff)
│   ├── dc-git/                    # Git-Browser Engine (Graph, Hunk-Staging, Changelists, Interactive Rebase, PRs)
│   ├── dc-shell/                  # PTY-Shell Engine
│   ├── dc-lsp/                    # Language Server Protocol Client
│   ├── dc-sql/                    # SQL Studio Engine
│   ├── dc-docker/                 # Docker & Registry Explorer Engine
│   ├── dc-ai/                     # AI Providers, CLI Agents & MCP
│   ├── dc-debug/                  # DAP Debugger Engine (Node/TS/Rust/Mock)
│   ├── dc-test/                   # Test Runner, Live Unit Testing & Coverage Engine
│   ├── dc-http/                   # HTTP / REST / GraphQL Client & OpenAPI/GraphQL Explorer
│   ├── dc-ext/                    # Extensions, Marketplace (Open VSX, SHA-256) & Sandboxed WASM Host
│   ├── dc-index/                  # SQLite WAL + FTS5 Background Indexer, Complexity, Clones & Dead Code
│   ├── dc-devtools/               # Chrome DevTools Protocol (CDP) & Loopback Static Preview Server
│   ├── dc-profile/                # V8 CPU Flamegraph, Heap Snapshot Diff & IDE Self-Profiler
│   ├── dc-remote/                 # SSH Config/Tunnels, SFTP Explorer & Dev Containers
│   ├── dc-k8s/                    # Kubernetes Explorer (Workloads, Masked Secrets, Helm, Dry-Run Diff)
│   ├── dc-arch/                   # Dependency Graph, Tarjan SCC Cycles, Coupling, Rules & Mermaid/SVG
│   └── dc-collab/                 # RGA Text CRDT Co-Editing, Host Approval, Roles & Follow Mode
├── packages/
│   ├── ui-kit/                    # @dev-commander/ui-kit: 24 Themes, 136 SVG Icons, Cascading Menus, Command History
│   ├── super-editor/              # @dev-commander/super-editor: VS-Code-Paritaet, Tab-Aktionen, Read-Only/Encoding, Error Lens, SVG Preview, Remote Presence
│   ├── file-compare/              # @dev-commander/file-compare: Diff, Folder Compare, 3-Wege-Merge mit Checkboxen
│   ├── git-browser/               # @dev-commander/git-browser: Graph, Staging, Changelists/Shelf, Rebase, PRs
│   ├── shell-console/             # @dev-commander/shell-console: Multi-Tab PTY Terminal, AI Prompt Bar (Cmd+I) & Shared Mode
│   └── ide-workbench/             # @dev-commander/ide-workbench: Explorer, Debug, Tests, HTTP, Security, Analysis, AI Agent, Web Studio, Profiler, Marketplace, Remote/K8s, Architecture, Live Share
└── apps/
    ├── ide/                       # Dev Commander IDE (Angular 22 + src-tauri/ Tauri 2)
    ├── super-editor-app/          # Standalone Super-Editor
    ├── file-compare-app/          # Standalone File-Compare
    ├── git-browser-app/           # Standalone Git-Browser
    └── shell-app/                 # Standalone Shell Console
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
| `debug_detect_adapters` / `debug_load_launch_configs` / `debug_save_launch_configs` | `workspaceRoot`, `LaunchConfigFile` | `DetectedDebugAdapter[]` / `WorkspaceLaunchConfigs` | `dc-debug` |
| `test_discover_workspace` / `test_parse_coverage` / `test_plan_live_affected` | `workspaceRoot`, `changedFiles`, `content` | `TestDiscoveryResult` / `CoverageReport` / `LiveTestingPlan` | `dc-test` |
| `http_parse_document` / `http_execute_request` / `http_import_curl` / `http_generate_snippet` / `http_load_history` | `HttpRequestBlock`, `HttpExecutionOptions`, `source` | `HttpDocument` / `HttpResponseData` / `HttpHistoryEntry[]` | `dc-http` |
| `editor_structural_search` / `editor_expand_postfix` / `editor_compute_brackets` | `text`, `pattern`, `linePrefix`, `LanguageId` | `SsrMatch[]` / `PostfixExpansion?` / `BracketColorSpan[]` | `dc-editor-core` |
| `core_resolve_editorconfig` / `core_preview_safe_move` / `core_check_safe_delete` | `filePath` / `workspaceRoot`, `oldPath`, `newPath` | `EditorConfigProps` / `SafeMovePreview` / `SafeDeleteReport` | `dc-core` |
| `core_list_scratches` / `core_create_scratch` / `core_scan_todos` | `configDir?`, `workspaceRoot`, `tags?` | `ScratchFileEntry[]` / `TodoEntry[]` | `dc-core` |
| `core_load_profiles` / `core_save_profiles` / `core_load_tasks` / `core_detect_listening_ports` / `core_parse_cli_args` | `configDir?`, `workspaceRoot`, `args` | `ProfileStoreState` / `WorkspaceTask[]` / `ListeningPortInfo[]` / `CliLaunchAction` | `dc-core` |
| `git_stage_hunk_patch` / `git_suggest_conventional_scopes` / `git_list_pull_requests` / `git_validate_rebase_plan` | `repoPath`, `patch`, `changedPaths`, `RebasePlanItem[]` | `()` / `string[]` / `PullRequestSummary[]` | `dc-git` |
| `ext_discover_extensions` / `ext_set_enabled` / `ext_import_vscode_theme` / `ext_import_vscode_snippets` / `ext_import_webstorm_templates` / `ext_preview_migration` | `workspaceRoot?`, `profileId`, `json/xml`, `sourceDir` | `InstalledExtension[]` / `ImportedThemeTokens` / `ImportedSnippet[]` / `ImportPreviewItem[]` | `dc-ext` |
| `tab_copy_path_references` / `tab_toggle_ignore_entry` / `tab_open_external_terminal` / `tab_put_local_history_label` / `tab_create_gist` (`wave3_commands.rs`) | `filePath`, `workspaceRoot`, `CreateGistRequest` | `CopyPathReferenceItem[]` / `IgnoreToggleResult` / `ExternalTerminalLaunch` / `GistResult` | `dc-core`, `dc-git` |
| `security_check_workspace_trust` / `security_scan_secrets` / `security_parse_audit` / `recovery_list_snapshots` / `diag_list_processes` / `diag_export_sanitized_bundle` | `workspaceRoot`, `text`, `auditOutput` | `TrustDecision` / `SecretFinding[]` / `VulnerabilityFinding[]` / `RecoveryEntry[]` / `SanitizedBundle` | `dc-core` |
| `workspace_load_multi_root` / `workspace_resolve_layered_settings` / `workspace_parse_env_file` / `workspace_discover_build_targets` | `workspaceFile`, `trusted`, `envContent` | `MultiRootWorkspace` / `LayeredSettings` / `EnvEntry[]` / `BuildTarget[]` | `dc-core` |
| `editor_set_read_only` / `editor_reopen_with_encoding` / `editor_merge_semantic_tokens` / `editor_convert_syntax` / `editor_move_symbol` / `editor_inspect_svg` | `bufferId`, `EncodingKind`, `SemanticTokens`, `svgSource` | `ViewportFrame` / `SemanticHighlightRow[]` / `SvgInspection` | `dc-editor-core`, `dc-lsp` |
| `index_workspace_directory` / `index_query_symbols` / `index_fts_search` / `index_invalidate_caches` / `analysis_compute_metrics` / `analysis_detect_clones` / `analysis_detect_dead_code` | `workspaceRoot`, `query` | `IndexStats` / `IndexedSymbol[]` / `CodeMetric[]` / `CloneGroup[]` / `DeadCodeFinding[]` | `dc-index` |
| `ai_agent_plan_goal` / `ai_agent_review_diff` / `ai_agent_generate_docs` / `ai_terminal_suggest` / `ai_codebase_qa` | `goal`, `trusted`, `diffText`, `question` | `AgentPlan` / `ReviewFinding[]` / `TerminalSuggestion` / `CodebaseAnswer` | `dc-ai` |
| `devtools_inspect_mock_session` / `devtools_export_request_http` / `http_parse_api_schema` | `targetUrl`, `networkRequest`, `schemaText` | `CdpSessionSnapshot` / `.http` / `ApiEndpoint[]` | `dc-devtools`, `dc-http` |
| `profile_parse_cpuprofile` / `profile_compute_diff_flamegraph` / `profile_compare_heap_snapshots` / `profile_ide_self_metrics` / `debug_list_os_processes` / `debug_read_disassembly` | `json`, `before`/`after` | `FlameGraphReport` / `HeapLeakReport` / `SelfProfileSnapshot` / `OsProcess[]` | `dc-profile`, `dc-debug` |
| `marketplace_search` / `marketplace_install_verified` / `ext_host_execute_sandbox` / `ext_host_scaffold_template` | `query`, `packageId`, `SandboxPackage` | `MarketplaceListing[]` / `InstallOutcome` / `SandboxHostState` | `dc-ext` |
| `remote_parse_ssh_config` / `remote_list_sftp` / `remote_parse_devcontainer` / `k8s_parse_kubeconfig` / `k8s_list_workloads` / `k8s_diff_dry_run` | `configText`, `trusted`, `context`, `namespace` | `SshHost[]` / `SftpEntry[]` / `DevContainerSpec` / `K8sWorkload[]` / `YamlDiff` | `dc-remote`, `dc-k8s` |
| `arch_build_graph` / `arch_find_cycles` / `arch_check_boundary_rules` / `arch_impact_analysis` / `arch_export_mermaid` / `arch_export_svg` | `workspaceRoot`, `nodeId`, `ArchRule[]` | `ArchGraph` / `ArchCycle[]` / `RuleViolation[]` / `ImpactReport` / `string` | `dc-arch` |
| `collab_create_session` / `collab_apply_crdt_ops` / `collab_check_ignore_exclusion` | `sessionName`, `CrdtOp[]`, `filePath` | `CollabSessionState` / `CrdtDocumentView` / `bool` | `dc-collab` |
| `read_text_file_safe` / `set_unsaved_changes_state` / `confirm_close_window` / `security_revoke_trust` (Prompt 046) | `path`, `dirty: bool`, `workspaceRoot` | `SafeTextFileRead` / `()` / `TrustDecision` | `dc-core`, `apps/ide` |
| `external_terminal_open` / `open_file_in_new_window` (Prompt 048) | `directory`, `profileId?`, `filePath`, `title?` | `ExternalTerminalCommandSpec` / `windowLabel: string` | `dc-core`, `apps/ide` |
| `editor_*` (35 Rope IPC Commands, Prompt 049) | `bufferId`, `edit`/`selection`, `window: FrameWindowArgs` (`viewId: primary\|secondary`) | `BufferSummaryDto` / `ViewportFrame` / `BracketColorSpan[]` / `string[]` | `dc-editor-core`, `apps/ide` |
| `detect_shell_profiles` / `ai_suggest_terminal_command` (Prompt 050) | `customProfiles?`, `workspaceRoot?` / `goal`, `shell`, `os` | `ShellProfile[]` (Workspace-Trust-gated) / `TerminalAiSuggestion` | `dc-shell`, `dc-ai`, `apps/ide` |
| `lsp_*` (31 Live LSP 3.17 IPC Commands, Prompt 051) | `kind`, `workspaceRoot`, `uri`, `position`, `range`, `LspWorkspaceEdit`, `Channel<LspEvent>` | `LspServerStatus[]` / `LspCompletionItem[]` / `LspHover` / `LspSignatureHelp` / `LspLocation[]` / `LspWorkspaceEdit` / `LspCodeAction[]` / `LspInlayHint[]` / `LspTextEdit[]` / `LspCodeLens[]` / `LspDocumentSymbol[]` / `string[]` | `dc-lsp`, `apps/ide` |
| `debug_*` / `test_*` / `http_*` (27 Live DAP, Streaming Test & Native HTTP IPC Commands, Prompt 053) | `LaunchConfiguration`, `Channel<DebugEvent>`, `TestRunRequest`, `Channel<TestRunEvent>`, `Channel<LiveTestingPlan>`, `HttpRequestBlock`, `HttpExecutionOptions` | `DebugSessionSnapshot` / `DebugVariable[]` / `DisassemblyInstruction[]` / `HexMemorySnapshot` / `TestRunExecutionDto` / `CoverageReport` / `HttpEnvConfig` / `HttpResponseData` | `dc-debug`, `dc-test`, `dc-http`, `apps/ide` |
| `sql_*` / `docker_*` (22 Live Multi-Dialect SQL, Docker Streaming & OCI Registry IPC Commands, Prompt 054) | `ConnectionConfig`, `SqlQueryOptions`, `queryId`, `ContainerRunRequest`, `RegistryConfig`, `Channel<DockerStreamEvent>`, `Channel<ContainerStats[]>` | `ConnectionTestResult` / `DatabaseSchema` / `QueryResult` / `ExplainPlanResult` / `InlineUpdatePreview` / `RegistryRepository[]` / `RegistryTag[]` | `dc-sql`, `dc-docker`, `apps/ide` |

### Wave-4 P0 Security & Data-Loss Hardening (Prompt 046)
- **Path & Symlink Confinement**: `dc_core::resolve_confined_path` / `resolve_confined_relative_path` enforce canonical ancestor-walk containment across FS ops, Search/Replace, Refactoring, Recovery, Local History, Packages, Extension Host (`dc-ext`), AI Agent (`dc-ai`), Indexer (`dc-index`), Directory Diff (`dc-diff`), Git Shelves (`dc-git`), and HTTP file directives (`dc-http`).
- **Workspace Trust Backend Enforcement**: `BackendState::ensure_workspace_trusted` guards write/delete/replace/generate/shell/preview-server/LSP-discovery IPC commands; `dc-lsp` defaults to untrusted (`node_modules/.bin` skipped) and `dc-remote` blocks all 6 DevContainer lifecycle hooks, `features`, `mounts`, and dangerous `runArgs` unless trusted.
- **Data-Loss & XSS Guards**: `read_text_file` rejects >16 MB files (use `read_text_file_safe` for read-only truncated previews); `dc://close-requested` + `beforeunload` guard dirty buffers; `ProjectExplorerComponent` requires explicit modal confirmation before deletion; `packages/super-editor/src/safe-html.ts` enforces allowlist DOM sanitization for Markdown, HTML, and SVG previews; `tauri.conf.json` enforces explicit `devCsp` and hardened `csp`.

### Wave-4 Islands UI, Themes & Honest Backends (Prompt 047)
- **Theme & GuiExpert Table Integration**: All 24 IDE themes and 24 Editor color schemes are explicitly defined in `packages/ui-kit/styles/themes.css`; `ThemeService` synchronizes `data-theme="light|dark"` for `@guiexpert/table`, maps all `--ge-table-*` color tokens on `.dc-grid-host`, couples `--term-ansi-0..15` and `--ed-minimap-slider` to `[data-ed-scheme-mode]`, and activates `--dc-ui-zoom` on `.workbench`.
- **Honest Adapters & Telemetry**: Status bar CPU/RAM and Indexer pills are gated behind `hasLiveTelemetry` / `hasLiveIndex`; `TauriHttpClientBackend`, `TauriTestBackend`, and `TauriExtensionsBackend` never silently fall back to fabricated `200 OK` responses or demo rows; `DockerService.usingBrowserFake` reflects `backend.isBrowserFake`.
- **Layout & Accessibility**: `LayoutService` persists `pinnedLeftTools`; `DataGridComponent` exposes `role="region"` and ensures keyboard-focusable virtual scroll rows; all custom GuiExpert cell renderers call `cellDiv.replaceChildren(...)` to prevent virtual-scroll DOM duplication.

### Wave-4 Keyboard Engine, Menus, Actions, Navigation & Effective Settings (Prompt 048)
- **Conflict-Free Keymaps & Physical `event.code` Dispatch**: `dc_core::detect_keymap_conflicts` and `KeyboardDispatcherService` detect both direct collisions and two-stroke chord-prefix collisions (`Cmd+K` vs `Cmd+K Z`). All 3 builtin keymap profiles (`webstorm-macos`, `webstorm-win-linux`, `vscode`) have 0 conflicts; macOS Option+Cmd shortcuts resolve via physical `event.code`; IME composition and editable inputs are guarded with an explicit allowlist of global workbench commands.
- **Native Menu Bar, Overlays & Drag-and-Drop**: `apps/ide/src-tauri/src/menu.rs` installs a standard macOS Application submenu, native clipboard items, and matching native accelerators across all menu actions; `tauri.conf.json` enables `dragDropEnabled: true` wired via `getCurrentWebview().onDragDropEvent(...)` (`listenDragDropEvent`); detached editor tabs launch real secondary webview windows via `open_file_in_new_window` (`?openFile=...`); Explorer tree rows support drag-and-drop safe-move with confirmation modal.
- **100% Action Coverage & Prompt-034 Wiring**: All 149 `BUILTIN_ACTIONS` are registered in `App`, `<dc-quick-nav>` is mounted (`Go to File`/`Symbol`/`Line`/`Recent`), broken/toast-only handlers (`compareWith`, `onInlineAiAccepted`, `copy-path`, `goToRelatedFile`, `onWebStudioOpenHttpRequest`, `onShellExplainError`, `onDebugTestNode`, `onProfilerAttachProcess`, `onArchRunAffectedTests`, `onAnalysisSafeDelete`, `onBreadcrumbSelect`) and Prompt-034 commands (`local_history_put_label`, `ignore_add_entry`, `copy_path_build_references`, `editor_file_type_override*`, `external_terminal_open`, `open_file_in_new_window`, `toggle_bookmark`, `rename_fs_entry`) execute real operations.
- **Startup-Hydrated Modular Settings**: `appConfig` hydrates `SettingsStoreService` via `provideAppInitializer` so saved themes, DOM attributes (`data-dc-tree-guides`, `data-dc-full-path-header`, `data-dc-smooth-scroll`, `data-dc-toolwindow-bars`, `data-dc-toolwindow-names`), syntax token overrides (`--syn-*`, `-bg`, `-weight`, `-style`, `-deco`), Explorer exclusions, Editor behavior, Diff mode, and Build preferences take effect immediately at startup. `SettingsDialogComponent` is decomposed into focused page components under `packages/ide-workbench/src/settings/pages/`.

### Wave-4 Super-Editor Rust-Rope-IPC & VS-Code-Usability (Prompt 049)
- **True Rust Rope Pipeline (`crates/dc-editor-core` + `apps/ide/src-tauri/src/editor_commands.rs`)**: `Document::open_file` streams 64 KiB chunks directly through `encoding_rs::Decoder` into `ropey::RopeBuilder` with integrated `ShiftJis`, `EucKr`, and `Gb18030` encodings; `UndoStack` coalesces typing by word boundaries and a 750 ms window; `EditorSession` skips folded lines BEFORE collecting `visible_rows` (zero bottom gap), preserves `lex_state` cleanly across lines > 4096 chars, moves all secondary carets with sticky `virtual_col` and fold skipping, and maintains independent primary/secondary split view carets & scroll over a single shared Rope.
- **Direct Desktop IPC (`TauriEditorBackend`)**: Implements `EditorBackendApi` directly via `editor_*` Tauri commands (no longer extends `InMemoryEditorBackend`); eliminates per-keystroke full-document transfers in `SuperEditorComponent` in favor of bounded `ViewportFrame`, viewport `getBracketColors`, and debounced proportional `getMinimapSlice`.
- **Exact Layout, Word Wrap, Scrollbars, Editable Split & Modular Helpers**: Extracted `editor-wrap-layout.ts`, `editor-render.helper.ts`, and `editor-context-menus.helper.ts`; Unicode scalar column indexing aligns 1:1 with Rust; deterministic wrap rows align carets, selections, and Y-aware hit-testing on `Alt+Z`; `.se-color-swatch` renders in sticky `.se-gutter` (zero horizontal drift); bounded virtual horizontal scrollbar `.se-hscroll` + horizontal `ensureCaretVisible`; editable secondary split pane; proportional 5,000+-line minimap with narrow-pane auto-hide; caret/mouse-anchored viewport-clamped overlays with debounced 350 ms mouse hover and inline cross-file Peek Zone; `StructuredEditorComponent` now embeds `<dc-super-editor>`.

### Wave-4 Real VT100/xterm Terminal Emulator & Shell Console Usability (Prompt 050)
- **Real `@xterm/xterm` Engine (`packages/shell-console`)**: Replaced the line-log `<div>` + `<input class="shell-prompt-input">` with modular `TerminalPaneViewportComponent`, `ShellTabBarComponent`, and `ShellConsoleComponent`, mounting `@xterm/xterm` + `FitAddon` + `WebLinksAddon` + `SearchAddon` per pane across live persistent tab views (preserving alternate-screen TUI sessions such as `vim`, `htop`, `less`, `claude`, `gemini`, and `codex`).
- **Live Theme Sync, Auto-Follow, Search, Links & Copy/Paste**: Resolves all `--term-bg`/`--term-fg`/`--term-cursor`/`--ed-selection`/`--term-ansi-0..15` tokens live into `terminal.options.theme` via `MutationObserver`; tracks bottom scrollback for auto-follow scrolling with a "Bottom" jump pill; wires `SearchAddon` match highlights & scroll-to-hit; provides custom `ILinkProvider` for `path:line:col` jumps and routes `WebLinksAddon` through `(urlLinkClicked)` -> `openExternalUrl`; implements platform-accurate Copy/Paste (`Cmd+C`/`Cmd+V` on macOS, selection-aware `Ctrl+C` vs `\x03` SIGINT on Win/Linux); binds `[aiCommandGenerator]` -> `IdeBackendApi.suggestTerminalCommand` (`ai_suggest_terminal_command` IPC) and Settings cursor shape & default shell in `apps/ide`.
- **Backend Hardening (`crates/dc-shell`)**: Preserves trailing output and OSC-7 CWD when escape sequences exceed 4096 bytes (`DiscardEscapeKind`); terminates Unix PTY process groups cleanly via direct `libc::kill(-pgid, SIGTERM/SIGKILL)` without spawning external `kill` or leaking child processes on setup failure; resolves shells dynamically from `PATH` with Unix executable-bit verification (`mode & 0o111 != 0`), authentic `gh copilot` extension detection, and Workspace Trust gating on project custom shell profiles (`detect_profiles_for_workspace`).

### Wave-4 Incremental Tree-sitter AST & Live LSP 3.17 Integration (Prompt 051)
- **Real Incremental Tree-sitter Engine (`crates/dc-editor-core/src/treesitter.rs`)**: Integrates 9 MIT Tree-sitter crates (`tree-sitter`, `tree-sitter-typescript` (`LANGUAGE_TSX`), `javascript`, `rust`, `json`, `html`, `css`, `sequel`, `md`). `EditorSession` maintains `IncrementalTsState` (streaming chunks directly from `ropey::Rope` with `Tree::edit` incremental reparsing, capped at `MAX_TREESITTER_BYTES = 2 MiB` to preserve `< 5 ms` huge-file benchmarks) powering AST-accurate viewport syntax highlighting, comment/string/raw-string/regex-safe bracket pair colorization, AST-parent smart selection, structure outline, code folding, sticky scroll, and `semantic::plan_move_symbol`.
- **Hardened LSP 3.17 Orchestrator (`crates/dc-lsp`)**: Expands server support to 10 language server kinds (`TypeScript`/`vtsls`, `Angular`, `Vue`, `RustAnalyzer`, `Html`, `Css`, `Json`, `Tailwind`, `Svelte`, `Sql`) behind the Workspace Trust gate; bounds JSON-RPC headers (`16 KiB` line / `64` headers); fixes `workspace/configuration` to return exact `items.len()` results; handles `workspace/applyEdit`, `stderr` 200-line ring-buffer logging, orderly `shutdown`/`exit`, RFC-3986 percent-encoded `file://` URIs across Unix & Windows, UTF-8/raw-string-safe comment stripping in Rust runnable extraction, and exponential backoff crash supervision (`1s`/`2s`/`4s`, max 3 restarts).
- **Live Desktop Tauri IPC & Super-Editor Intelligence (`apps/ide/src-tauri/src/lsp_commands.rs` + `LspEditorIntelligenceProvider`)**: Registers 31 thin `async` `lsp_*` IPC commands including `Channel<LspEvent>` streaming and Workspace-Trust + path-confinement atomic `lsp_apply_workspace_edit` (reverse-sorted UTF-16 edits). `TauriLspBackend` implements `LspBackendApi` directly (zero `BrowserLspBackendFake` inheritance); `LspEditorIntelligenceProvider` is registered as `EDITOR_INTELLIGENCE_PROVIDER` in `appConfig`; `SuperEditorComponent` executes real postfix expression replacement (`replaceStartCol`), `autoImport`, `refactor.extract-const`, `source.organize-imports`, `source.format`, `ai.explain-or-fix`, and cross-file LSP rename; the status bar shows a live clickable LSP pill (`TS: Ready` / `Rust: Indexing 42%` / `LSP: Not Found`).

### Wave-4 Git-Browser Complete Workflows & File-Compare Engine/UX (Prompt 052)
- **Complete Rust Git Engine (`crates/dc-git`)**: Adds all 18 daily Git workflows (`push` with `--set-upstream`/`--force-with-lease`, `pull` merge/rebase, `fetch --all --prune`, streaming `clone`, `reset` soft/mixed/hard, `rebase`, `cherry_pick`, `revert_commit`, `create_tag`/`delete_tag`, `add_remote`/`remove_remote`, `rollback_file` with confined untracked deletion, `apply_patch`, `stash_apply`/`stash_drop`, `rename_branch`, `diff_file_unified`), streams `log_commits` with `BufReader` and `--exclude=refs/dev-commander/*`, enforces `LC_ALL=C` + `GIT_TERMINAL_PROMPT=0` across all Git/PR commands, fixes worktree `.git` detection via `git rev-parse --git-dir`, provides native Windows `.cmd` rebase helpers, persists `<git_dir>/dc-rebase-state` across paused `Edit`/conflict rebases with aligned `Reword`/`Squash` message slots, fixes C-quoted / `" b/"` diff paths, and implements real `gh gist create`/`glab snippet create` (`execute_create_gist`) and full GitHub/GitLab PR/MR review workflows (`detail`, `diff`, `checkout`, `comment`, `approve`, `merge`).
- **Genuine Histogram Diff & Hardened Directory Compare (`crates/dc-diff`)**: Implements Git-style Histogram Diff (`compute_diff_ops_histogram` with `MAX_HISTOGRAM_CHAIN = 64` and Myers fallback), fixes standalone `\r` line endings and `WhitespaceMode::IgnoreTrim` inline segments, preserves `CRLF`/`CR`/`LF` and trailing-newline fidelity in 3-way merge, adds `DirCompareOptions` (default ignore rules `.git`/`node_modules`/`target`/`.DS_Store`/`dist`/`.angular` + `.gitignore` + binary detection), fixes bottom-up parent directory status bubble-up, and replaces buffered `fs::read` sync copies with bounded 64 KiB `stream_atomic_copy` + optional stale deletion.
- **47 New Tauri Git/Diff Commands & Honest Frontend Adapters (`apps/ide/src-tauri/src/git_commands.rs`)**: Registers all daily Git, Hunk/Line staging, Changelist/Shelf, Interactive Rebase, PR/MR, Gist, and File-Compare/3-Way-Merge IPC commands with Workspace Trust enforcement. `TauriGitBackend` invokes real `git_push` and `git_suggest_conventional_scopes` (zero stubs); `TauriDiffBackend` implements `DiffBackendApi` directly (zero `InMemoryDiffBackend` inheritance); `GitAdvancedPanelsComponent` binds live `GIT_BACKEND_API` state (zero hardcoded demo PRs); `GitBrowserComponent` adds Fetch/Pull/Push toolbar, Discard/Reset/Delete/Tag modals, Hunk/Line staging, fixed `MetroGraphCellRenderer` `incomingLanes`, real tag/remote ref classification, stable `uniqueAuthors`, `+500` pagination, and `DestroyRef` listener cleanup; `FileCompareComponent` adds disk Open/Save, fixed-row viewport virtualization for 50k+ rows + O(N) SVG connectors, `--syn-*` syntax highlighting, region-preserving 3-way merge (`patchMergeOutputForChunk`) with overlap confirmation banner, synced Current/Incoming checkboxes, toggleable Base pane, and Undo/Redo; `App` wires live editor gutter hunks, WCAG-AA inline blame overlays, 3-way conflict handoff, and real `git_create_gist` submission.

### Wave-4 Real DAP Debugger, Streaming Test Runner & Native HTTP Client (Prompt 053)
- **DAP 1.60 Wire Fix & Full Client (`crates/dc-debug`)**: Fixed the P0 DAP wire-protocol bug on `DapResponse` (`#[serde(rename = "request_seq")]` instead of `"requestSeq"`), verified against real `codelldb` wire JSON; replaced the invalid `node --inspect-brk=0` fallback with real `js-debug-dap` / `ms-vscode.js-debug-*` `src/dapDebugServer.js` discovery (and explicit `available: false` reporting when missing); piped adapter `stderr` into live `DebugEvent::Output` (`Stderr`); handled reverse requests `runInTerminal` and `startDebugging`; added all DAP 1.60 operations (`restart`, `disassemble`, `read_memory`, `write_memory`, `set_function_breakpoints`, `data_breakpoint_info`, `set_data_breakpoints`, `step_in_targets`, `goto_targets`, `goto`, `loaded_sources`); upgraded `extract_inline_values` to be lexer/comment/string/scope-aware.
- **Real Streaming Test Runner, Watch Mode & Live Watcher (`crates/dc-test`)**: Added full TAP v13 + spec parsers for `node --test` and `cargo nextest` (with `--- STDERR:`/`--- STDOUT:` failure trace capture); fixed `cargo llvm-cov --json --output-path` argument ordering; fixed Watch Mode (`--watch` without blocking `--json`, live `TestFinished` emission, bounded 4 MiB rolling buffer); implemented process-group cancellation (`process_group(0)` + `libc::kill(-pgid, ...)` on Unix, `taskkill /T /F /PID` on Windows); added `discover_workspace_coverage`, JSONC-safe `tsconfig.json` `paths`/`baseUrl` alias resolution, `IncrementalImportGraph`, and a real `notify`-backed `LiveTestWatcher`.
- **Native Rust HTTP Client (`crates/dc-http`)**: Migrated completely from raw TCP / `curl` subprocesses to native Rust `reqwest` + `rustls` (HTTP/2, gzip/brotli/deflate, manual hop-by-hop redirects dropping intermediate HTML bodies and stripping cross-origin auth headers, persistent `HttpCookieJar` across requests/redirects, URL Basic Auth, custom proxy & CA PEM certs, chunk-streamed `max_response_bytes` enforcement before allocation, and lossless binary `>> ./file` writes).
- **27 Live Tauri IPC Commands, Honest Adapters & Modular GuiExpert Debug Panel (`apps/ide/src-tauri/src/debug_test_http_commands.rs`)**: Registered all live `debug_*`, `test_*`, and `http_*` IPC commands (`Channel<DebugEvent>`, `Channel<TestRunEvent>`, `Channel<LiveTestingPlan>`, Workspace Trust enforcement, redacted history persistence) and removed dead `debug_mock_disassembly`/`debug_mock_memory` commands. Rewrote `TauriDebugBackend`, `TauriTestBackend`, and `TauriHttpClientBackend` as direct exported implementations (zero `Browser*Fake` inheritance, exact Rust `bodyFile`/`outputFile` serde fields, honest `status: 0` transport errors). Modularized `DebugPanelComponent` by extracting `debug-grids.helper.ts` and `debug-console.component.ts` and replacing all plain `<ul>` data lists (Variables, Watch, Call Stack, Breakpoints) with virtualized GuiExpert `<dc-data-grid>` tables.

### Wave-4 Real SQL Drivers (PG/MySQL/SQLite) & Live Docker / OCI Registry Client (Prompt 054)
- **Live PostgreSQL, MySQL & Hardened SQLite Engine (`crates/dc-sql`)**: Integrated pure-Rust `sqlx 0.9` (`runtime-tokio` + `tls-rustls`, zero OpenSSL, compatible with `rusqlite 0.37`) behind unified async drivers (`drivers.rs`) with `SqlSslMode`, `read_only`, `query_timeout_ms`, live `SELECT version()` / `SELECT VERSION()` probes, full `information_schema` + `pg_indexes` schema introspection, indirect `credential_key` env lookup + plaintext secret warnings (`check_connection_security_warnings`), cooperative cancellation (`SqlCancelHandle` backed by `rusqlite::InterruptHandle` + async `Notify` watchdog aborting runaway recursive CTEs), server-side `LIMIT`/`OFFSET` query wrapping, multi-statement execution, `EXPLAIN` / `EXPLAIN QUERY PLAN`, and inline cell `UPDATE` preview generation. Upgraded `sql_tools.rs` to handle PostgreSQL dollar-quotes (`$$...$$`, `$tag$...$tag$`), MySQL `#` comments & `\'` escapes, SQLite `[bracket]` identifiers, `BEGIN ... END` triggers with nested `CASE ... END`, lexer-aware `extract_active_statement`, and dialect-accurate `export_query_result_for_dialect` (MySQL backticks + `0x...` vs PostgreSQL `decode(..., 'hex')` vs SQLite `X'...'`).
- **Real OCI Registry Client, Streaming Docker CLI & YAML Compose Parser (`crates/dc-docker`)**: Added `RegistryHttpClient` (`reqwest` + `rustls`) implementing OCI Distribution v2 `WWW-Authenticate: Bearer` token exchange, Basic Auth / `~/.docker/config.json` credential lookup, Docker Hub v2 API + OCI `/v2/_catalog` + `/v2/<repo>/tags/list` + manifest digest & image byte size enrichment. Replaced the hand-rolled Compose parser with `yaml_serde 0.10` (full YAML 1.2 anchors `&`, aliases `*`, merge keys `<<: *`, flow mappings, multi-line strings, arbitrary indentation, exact 1-based line numbers) + configurable multi-file recursive discovery (`discover_compose_projects_with_depth`). Fixed `DockerClient::run_cli_detailed` to keep `stdout`/`stderr` strictly separated, switched list commands to `--format "{{json .}}"`, rejected leading-`-` paths and unallowlisted Compose `extra_args`, fixed `daemon_status` to honor `self.socket_path` with bounded 5s timeouts and active remote `DOCKER_HOST` probing, fixed non-blocking Windows named pipe checks, and added live async streaming for `docker logs -f`, `docker stats`, `docker pull`, `docker build`, and `docker run`.
- **22 Live Tauri IPC Commands, Honest Adapters & Interactive `docker exec` Tabs (`apps/ide/src-tauri/src/sql_docker_commands.rs`)**: Registered all SQL cancellation/EXPLAIN/update-preview and Docker pull/remove/prune/build/run/stream/OCI-registry IPC commands (Workspace Trust gated on `docker_build_image`). Rewrote `TauriDatabaseBackend` and `TauriDockerBackend` as direct exported classes (zero `Browser*Fake` inheritance, accurate `isBrowserFake = false` on `DockerService`). Upgraded `DatabaseStudioComponent` (SSL mode, Read-Only, Timeout, Cancel, Explain drawer, Inline UPDATE preview), `DockerExplorerComponent` (Build/Run image, Follow Live Logs toggle), and `App.onDockerExecShell` -> `ShellConsoleComponent.openCommandTab(...)` opening dedicated interactive xterm PTY tabs for `docker exec -it`.

### Wave-4 Real LLM Streaming APIs, MCP Protocol Runtime & Autonomous AI Agent (Prompt 055)
- **Live Streaming HTTP LLM Transport (`crates/dc-ai/src/transport.rs`, `providers.rs`, `models.rs`)**: Added `AiHttpTransport` (`reqwest` + `rustls`) executing real streaming and non-streaming requests for Anthropic Claude, OpenAI/Codex, Google Gemini, and Local OpenAI-compatible (Ollama/LM Studio/vLLM) endpoints with `CancellationHandle`, HTTP 429/503 `Retry-After` handling, provider token/cost usage tracking, strict `validate_provider_base_url` (`https://` or loopback `http://`), expanded ASCII env-var name validation, and mandatory pre-send `.dcaiignore`/`.aiignore` + `redact_agent_secrets` sanitization. Fixed `SseStreamAssembler::push_bytes` with a `utf8_pending` byte buffer so multi-byte UTF-8 characters split across TCP chunks never corrupt into U+FFFD.
- **Real Async JSON-RPC 2.0 MCP Client Runtime & Opt-In IDE Bridge (`crates/dc-ai/src/mcp.rs`)**: Implemented `McpClientManager` supporting Stdio (`tokio::process::Command`, strictly gated on `workspace_trusted == true`, piped stdin/stdout/stderr with secret-redacted stderr ring buffer) and SSE/Streamable-HTTP transports for `initialize`, `notifications/initialized`, `tools/list`, `tools/call`, `resources/list`, and `resources/read`, plus `handle_ide_bridge_jsonrpc` strictly enforcing explicit opt-in for the 4 read-only IDE tools.
- **Live Multi-Step LLM Agent Loop, Atomic Rollback & Grounded Workflows (`crates/dc-ai/src/live_workflows.rs`, `agent.rs`)**: Hardened `AgentSessionEngine::apply_change_set` to atomically roll back all prior file writes via `LocalHistoryStore::restore_snapshot` (guarding `abs_path.is_file()` during cleanup) if any file in a multi-file batch fails. Added `run_live_agent_session` with native provider tool calling (`read_file`, `search_workspace` backed by `dc-index` FTS5 + symbols, `list_files`, `propose_edit`, `run_command` gated by Workspace Trust + interactive approval + timeout, and active MCP tools) plus live LLM-backed `generate_inline_code_live`, `run_ai_code_review_live`, `generate_doc_comment_live`, `suggest_terminal_command_live` (always applying Rust risk classification and `requires_confirmation = true`), and `answer_codebase_question_live`.
- **21 Live Tauri AI/MCP Commands & Honest Frontend Wiring (`apps/ide/src-tauri/src/ai_commands.rs`)**: Registered all `ai_*` and `mcp_*` async IPC commands with `Channel<AiStreamChunk>` and `Channel<AgentEvent>` streaming plus interactive approval pause/resume (`ai_agent_respond_approval`). Rewrote `TauriAiBackend` as a direct exported class (zero `BrowserAiBackendFake` inheritance), added `TauriAiAgentBackend` (`AI_AGENT_BACKEND_API`) starting clean with zero hardcoded `INITIAL_*` demos on desktop, added clean provider setup onboarding banners and MCP Start/Stop/Health controls in `AiAssistantPanelComponent` and `AiAgentPanelComponent`, upgraded `SuperEditorComponent.applyInlineReplacement` for `onInlineAiAccepted`, and wired `onShellExplainError` and `[aiCommandGenerator]` cleanly.

### Wave-4 Background Indexer, Real Platform Telemetry, 5 Zero-IPC Services & Precision Architecture Graph (Prompt 056)
- **Async Background Indexer & AST Precision Analysis (`crates/dc-index`)**: Added `start_background_indexer` (`tokio::task::spawn_blocking` + cooperative cancellation + filtered `WorkspaceWatcher` with canonicalized roots for macOS `/private/var` FSEvents) streaming SQLite WAL commits every 100 files instead of buffering the full repo in RAM. Replaced regex-only symbol extraction with real Tree-sitter AST extraction (`ts_symbols.rs` for TypeScript/TSX, JS/JSX, Rust, SQL, CSS); fixed CamelCase/initials symbol search (`build_subsequence_like_pattern`, `"WFS"` -> `WorkspaceFileStore`); hardened `detect_dead_code` with comment/string/raw-string stripping and `tsconfig.json` `paths` alias resolution.
- **Real Dependency Audit & Cross-Platform `dc-core` Hardening (`crates/dc-core`)**: Implemented `run_dependency_audit` executing real `pnpm audit --json`, `npm audit --json`, and `cargo audit --json` with Workspace Trust gate and bounded timeouts (removing `mock_dependency_vulnerabilities()` from desktop IPC); fixed `WorkspaceWatcher` to register non-recursive filtered directory watches skipping `.git`/`node_modules`/`target`/`dist`/`.angular`/`.gitignore` (preventing Linux inotify exhaustion); added nested `.gitignore` loading; made Windows listening-port detection locale-independent (`Get-NetTCPConnection` + foreign `:0` `netstat` parsing); upgraded Unix `ps` to `args=` + Linux `/proc/<pid>/cmdline` and Windows `Get-Process` CPU/RSS; added bounded streaming rotated-log reading (`.16`..`.1` -> active); added `is_process_alive` PID liveness check in crash recovery + corrupt snapshot reporting; normalized Windows `\\?\` & case-insensitive trust paths; scoped `dc-secret-ignore` strictly to comments; fixed `+`-key normalization & OS-scoped keymap conflict checks; added worktree-aware `.git/info/exclude`, Windows reserved scratch filename guards, full-text multiline replace preview, and cross-process advisory `index.lock` in `LocalHistoryStore`.
- **Precision Architecture Graph (`crates/dc-arch`)**: Migrated `parse_cargo_toml` to the real `toml` crate (`[dependencies.foo]`, `[target.'cfg(...)'.dependencies]`, `workspace = true`, `exclude`, `#` in strings); added `**` / `!` workspace globs; recursive `tsconfig.json` `extends` + package tsconfigs with child-overrides-parent precedence; `package.json` `"exports"` & subpaths + `baseUrl` fallback; Rust 2018 submodules, `crate::a::b`, `self::`, brace imports, and cross-crate resolution; file-qualified Type/DI IDs (`file::TypeName`) + multi-line TypeScript constructor Angular DI parsing; multi-version lockfile nodes (`pkg@ver`) + workspace member manifest scanning.
- **26 New Tauri Commands & Full Wiring of 5 Zero-IPC Frontend Services (`apps/ide/src-tauri/src/indexer_arch_commands.rs`)**: Registered all background indexer (`Channel<IndexProgressEvent>`), clone/dead-code analysis, dependency audit, workspace secret scan, rotating log, recovery/backup, `.env` discovery, 4-level architecture graph + impact + rules, scratch CRUD, safe move apply, and workspace SSR IPC commands. Added typed backend tokens (`SECURITY_CENTER_BACKEND_API`, `CODE_ANALYSIS_BACKEND_API`, `ARCHITECTURE_BACKEND_API`, `PRODUCTIVITY_BACKEND_API`, `WORKBENCH_SERVICES_BACKEND_API`) and direct `Tauri*Backend` adapters starting 100% clean on desktop (zero `INITIAL_*`, `LEVEL_SEEDS`, or hardcoded `2_412`) and hydrating live when workspaces open/switch.

### Wave-4 Real Web Studio (SSE Live Reload & CDP WebSocket) & Live Performance Profiler (Prompt 057)
- **Live-Reload Static Preview Server & Async CDP Client (`crates/dc-devtools`)**: Replaced comment-only live-reload injection with a real SSE endpoint (`/___dc_live_reload`) backed by a filtered `WorkspaceWatcher` and `EventSource` client script (CSS link hot-swap + full page reload); migrated static file delivery to non-blocking `tokio::fs::File` 64 KiB streaming with full HTTP `Range` (`206 Partial Content` / `416 Range Not Satisfiable`) and canonical `301 Moved Permanently` `/subdir` -> `/subdir/` redirects. Added `crates/dc-devtools/src/client.rs` (`tokio-tungstenite` + `reqwest`) implementing loopback Chrome/Edge/Node `/json/list` discovery (`discover_cdp_targets`), SSRF-safe `validate_cdp_ws_url`, live async WebSocket CDP sessions (`Runtime.consoleAPICalled`, `Network.*`, `DOM.getDocument`, `CSS.getComputedStyleForNode`, `DOM.getBoxModel`, `Page.reload`, and real `Runtime.evaluate`).
- **Hardened Profiler Algorithms & Live V8 Capture (`crates/dc-profile`)**: Replaced unbounded `Vec` growth in `IdeSelfProfiler` with bounded `VecDeque` ring buffers (`DEFAULT_MAX_RING_SAMPLES = 4_096`) maintaining constant O(1) memory; upgraded `compare_cpu_profiles` to share-normalized percentage diffs (`compare_cpu_profiles_with_mode` with optional absolute toggle); fixed dominator convergence on deep chains (removing the 64-round cutoff) and replaced O(N^2) same-constructor ancestor walks with a single O(N) dominator-tree DFS (`compute_same_constructor_dominator_flags`). Added `crates/dc-profile/src/v8_capture.rs` for real `.cpuprofile`/`.folded`/`.heapsnapshot` file loading, live V8 Inspector WebSocket capture (`capture_v8_cpu_profile`, `capture_v8_heap_snapshot`), and `detect_native_profilers` (`samply`, `cargo-flamegraph`).
- **21 Live Tauri Commands, Self-Profiler Instrumentation & Loopback Iframe (`apps/ide/src-tauri/src/devtools_profiler_commands.rs`)**: Registered all `devtools_*` and `profile_*` async commands (`Channel<CdpStreamMessage>`, `DevToolsRuntimeRegistry`, live `IdeSelfProfiler` recording boot & IPC latencies), removed dead mock commands (`devtools_mock_snapshot`, `profile_mock_cpu`, `profile_mock_heap_delta`), upgraded `profile_ide_self` to live telemetry, and added loopback-only `frame-src 'self' http://127.0.0.1:* http://localhost:*` to `tauri.conf.json`. Wired `WEB_STUDIO_BACKEND_API` (`TauriWebStudioBackend`) and `PROFILER_BACKEND_API` (`TauriProfilerBackend`) starting 100% clean on desktop, with an embedded loopback `<iframe>` live preview surface in `WebStudioPanelComponent` and Open/Diff/Capture/Normalized controls in `ProfilerPanelComponent`.

Jeder weitere Feature-Prompt dokumentiert seine neuen Commands und Channel-Events in diesem Abschnitt sowie in `.prompts/NNN-<slug>.design.md`.

---

## 6. Performance-Benchmarks (Wave 2 & Wave 3 / Prompts 033 & 045, Release-Build auf Apple Silicon)

Ausgefuehrt via `pnpm bench:rust` (`cargo test --release -- --ignored measure_ --nocapture`):

| Benchmark | Zielwert | Gemessen | Status |
|---|---|---|---|
| `dc-editor-core`: 5.000.000 Zeilen `viewport_frame(60x160)` | `< 5 ms` | `0.065 ms` | Bestanden |
| `dc-editor-core`: 50 MB Einzelzeile `viewport_frame` | `< 5 ms` | `0.016 ms` | Bestanden |
| `dc-editor-core`: 100.000 Zeilen Semantic-Token-Merge (400k Tokens) | `< 5 ms` | `0.038 ms` | Bestanden |
| `dc-diff`: 50.000-Zeilen-Diff (Myers/Patience + Inline) | `< 100 ms` | `19.68 ms` | Bestanden |
| `dc-git`: 50.000 Commits Metro-Graph-Lanes | `< 300 ms` | `13.90 ms` | Bestanden |
| `dc-index`: 10.000 Dateien Cold-Index (SQLite WAL + FTS5) | `< 3000 ms` | `287 ms` (1-Datei-Reindex: `1 ms`, FTS5: `< 1 ms`, Symbol-Query 30k: `4 ms`) | Bestanden |
| `dc-profile`: 50.000 Stack-Frames Aggregation + Flamegraph-Layout | `< 16 ms` | `4.44 ms` | Bestanden |
| `dc-arch`: 1.000 Knoten / 2.002 Kanten Tarjan SCC + Coupling + Layout | `< 150 ms` | `2 ms` | Bestanden |
| `dc-collab`: 1.000 parallele CRDT-Ops (4 Clients, Konvergenz) | `< 50 ms` | `3.32 ms` | Bestanden |
