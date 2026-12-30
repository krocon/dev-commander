# Changelog

All notable changes to **Dev Commander** are documented in this file.

## [1.8.1] - 2026-12-30

Bug fix release on top of `v1.8.0`: text typed into the 3-Way Merge output is kept.

### Fixed

- **3-Way Merge:** Text typed into the merged output while a merge is still being calculated is no longer replaced by its result.

## [1.8.0] - 2026-12-30

Feature and usability release on top of `v1.7.0`: a Live Color Editor with your own themes (Design 042), an Update Project dialog with merge, rebase, and reset to the remote branch (Design 043), and tool window icons grouped like in WebStorm.

### Added

- **Live Color Editor (Design 042):** `View -> Live Color Editor...` (also in the Command Palette and in Settings > Appearance) opens a second window that edits a copy of the active theme while the app shows every change at once. A color pointer names the colors of any area, including terminal, minimap, and graphs; an eyedropper takes colors from the app window and, on macOS and Windows, from the whole screen. Equal colors can be changed together in one undo step, links between colors stay, and WCAG contrast is checked along the way. Built-in themes never change.
- **Your Own Themes:** Saved copies appear in both theme lists and can be renamed and deleted in Settings > Appearance. They stay on this computer; Settings Sync transfers the theme they are based on.
- **Update Project Dialog (Design 043):** `Cmd+T` / `Ctrl+T` now asks whether to merge or rebase the incoming changes and remembers the choice; "Don't show again" runs it directly (back in Settings > Version Control). `Reset to the Remote Branch` lists the local commits and files it affects, asks again, and puts uncommitted changes into the stash first.

### Changed

- **Tool Window Icons Grouped Like WebStorm:** Tools that open in the lower part of the sidebar (`Outline`, `pnpm`) now sit below a line, right above `...`. `Move to Top` and `Move to Bottom` move the icon as well.
- **Quitting Asks First:** `Cmd+Q` now asks about unsaved files and unsaved colors instead of ending the app at once.

### Fixed

- A double click in the editor keeps the word selected even when the first click is answered late.
- Closing one window no longer makes the other windows ask about their unsaved files.
- **Linux:** Updated the indirect dependency `field-offset` from the withdrawn version 0.3.6 to 0.3.8.

## [1.7.0] - 2026-12-23

Feature, localization, and maintainability release on top of `v1.6.0`: dynamic in-memory bookmark line tracking with lossless undo/redo and atomic save persistence (Design 040), six-language IDE runtime localization and native OS menus (`EN`, `DE`, `FR`, `ES`, `PL`, `RU`, Design 041), complete elimination of the legacy 1,000-line file-size allowlist (`52 -> 0`), and automated SHA-256 packaging manifest synchronization.

### Highlights

- **Dynamic Bookmark Line Tracking with Lossless Undo/Redo (Design 040):** Added `BookmarkLineTracker` in `crates/dc-editor-core/src/bookmarks.rs` keyed by `Document::state_id` so line bookmarks move immediately during edits, multiline insertions/deletions, and undo/redo without extra IPC calls or disk writes while typing (`ViewportFrame.tracked_bookmarks` adds 0 bytes when no bookmarks exist). Wired atomic persistence on save (`BookmarkStore::update_lines_for_file`) and flush/resync guards around bookmark CRUD in `apps/ide/src-tauri/src/editor_bookmarks.rs`, verified by Rust, Vitest, `perf:gate`, and real Tauri 2 Desktop E2E tests.
- **Six-Language Runtime i18n & Native OS Menus (Design 041):** Expanded IDE runtime localization from EN/DE to `EN`, `DE`, `FR`, `ES`, `PL`, and `RU` (`1,413` keys x `6` = `8,478` strings across lazy-loaded Angular catalogs with 0 initial-bundle overhead), added full CLDR pluralization (including Slavic `one`/`few`/`many`/`other` branches for Polish & Russian) and BCP-47 formatting, localized all 12 top-level native OS menus, 84 menu items, macOS app menu, and clipboard labels via `apps/ide/src-tauri/src/menu_i18n/`, updated Settings Appearance, Onboarding Step 1, and Settings Sync to support all 6 locales, and extended `pnpm i18n:check`, `pnpm ipc:check`, and Vitest (`i18n-six-languages.spec.ts`).
- **Modular Codebase Milestone (Legacy Allowlist `52 -> 0`):** Refactored all remaining 27 Rust and 25 Angular/TypeScript allowlist files below the strict 1,000-line ceiling (`1,414` source files checked, `0` allowlist entries, `0` boundary violations, `0` cycles).
- **Packaging Automation & Docs:** Added fail-closed `scripts/update-packaging-checksums.mjs` (`pnpm packaging:checksums`, with `--check` mode and unit tests in `scripts/release-scripts.test.mjs`) to synchronize SHA-256 checksums across Homebrew, Winget, Flatpak, and AUR manifests directly from release `SHA256SUMS.txt`, and refreshed `README.md` and the 6-language promo website (`site/`).

## [1.6.0] - 2026-12-22

Feature and usability release on top of `v1.5.0`: WebStorm-style left-dock Git Commit Sidebar, cross-platform GUI `PATH` augmentation for LSP discovery and package-manager installation with live progress feedback, Command Palette recent history and native `Find Action...` menu entry, and unified Claude Code CLI provider routing across AI Git, Merge, Terminal, and Editor workflows.

### Highlights

- **Dedicated Git Commit Sidebar:** Added a WebStorm-style left-dock `<dc-git-commit-sidebar>` tool window positioned over the Project tree with a changelist-first checkbox workflow (all modified/untracked/deleted files checked by default, automatic Git index sync on Commit / Commit and Push, Amend toggle, diff/open/rollback actions, and live AI commit message generation).
- **GUI-Launched LSP Discovery, Installer & Live Progress UI:** Added pure-Rust `crates/dc-lsp/src/discovery/path_env.rs` to augment minimal macOS/Linux desktop `PATH` environments (Homebrew, Node/Python/Go installers, `nvm`, `fnm`, `volta`, `mise`, `asdf`, `cargo`, `uv`) without mutating process state, improved package-manager server installation and preflight checks, and added dedicated LSP Status Popover styling plus live install progress/error feedback (`<dc-settings-lsp-install-feedback>`).
- **Command Palette History & Native `Find Action...`:** Added persistent Command Palette recent command history (`CommandHistoryService` with pinned recent items and relative timestamps), extracted built-in Window/Help actions (`WINDOW_HELP_ACTIONS`), and wired `Help -> Find Action...` (`CmdOrCtrl+Shift+A`) into the native OS menu bar (EN/DE).

### Fixes

- **Claude Code CLI Provider Routing for AI Git, Merge, Terminal & Editor Workflows:** Extracted shared `dc_ai::resolve_provider_for_workflow` in `crates/dc-ai` so auto-resolution honors the persisted `Default AI provider` setting and an authenticated Claude Code CLI session before falling back to Local Ollama (`http://127.0.0.1:11434`), while keeping HTTP-only workflows (`AgentLoop`, `InlineFim`, `NextEdit`) strictly on HTTP providers. Wired the active ready provider and model from `AiAssistantService` (`resolvedActiveProviderId` / `resolvedActiveModel`) through Git Commit Sidebar, Git Browser, 3-Way Merge AI, Terminal AI, and Inline-Edit, and updated both `apps/ide` and `apps/tauri-bridge` commands.
- **IPC / Menu Parity Audit:** Included `window-help-actions.ts` in `scripts/check-ipc-wiring.mjs` native menu parity verification.

## [1.5.0] - 2026-12-22

Feature and usability release on top of `v1.4.0`: Jupyter Notebooks (`.ipynb`) with pure-Rust ZMTP 3.0 kernel execution and lazy interactive output cells (Design 038), IntelliJ-style Mnemonic Bookmarks with 1-key picker and gutter badges (Design 039), IntelliJ/WebStorm search selection prefill, Super-Editor selection text occlusion & 25-theme contrast fix, Recent Projects management, and multi-platform CI/stability fixes.

### Highlights

- **IntelliJ-Style Mnemonic Bookmarks (Design 039):**
  - Extended `dc-core::BookmarkStore` with atomic `upsert_mnemonic_bookmark` (single-lock create/update + unique mnemonic reassignment) and exposed `set_line_bookmark_mnemonic` and `update_bookmark_description` via async Tauri IPC alongside native EN/DE OS menu entries.
  - Added conflict-free bookmark actions across all 3 keymap presets (`webstorm-macos`, `webstorm-win-linux`, `vscode`): `edit.toggleBookmarkWithMnemonic` (`Alt+F3` / `Ctrl+F11` / `Ctrl+Alt+K`), `navigate.showBookmarks` (`Cmd+F3` / `Alt+Shift+F11`), `navigate.goToBookmark.1..9` (`Ctrl+1`..`Ctrl+9`), plus bindable `navigate.goToBookmark.0`, `navigate.nextBookmark`, and `navigate.previousBookmark`.
  - Added `@defer`-lazy Mnemonic Picker (`0-9`/`A-Z` grid with 1-key instant assignment, occupancy tooltips, `Backspace`/`Delete` removal, `Escape` cancel + editor focus restore) and Bookmarks Overview dialog (filter, tabs, `Arrow`/`Enter`/`F2` rename/`Delete`, code snippet preview, open in Bookmarks tool window) with full EN/DE i18n and WCAG 2.1 AA contrast.
  - Integrated reactive Super-Editor gutter bookmark badges (mnemonic pills and anonymous icons with click/Shift-click and gutter context menu), verified by Rust unit tests, Vitest, Playwright AXE (`e2e/bookmarks-a11y.spec.ts`), and Real Desktop E2E (`e2e/desktop/mnemonic-bookmarks.spec.ts`).

- **Jupyter Notebooks (`.ipynb`) & Interactive Output Cells (Follow-up 037 / Design 038):**
  - Added Tauri-free Rust crate `crates/dc-notebook` with lossless nbformat v4 parsing & atomic revision-checked saving (32 MiB cap, preserving unknown metadata/attachments/extra fields), Workspace-Trust-aware kernel discovery (`jupyter kernelspec list`, OS kernelspec directories, trusted `.venv` interpreters, `ipykernel`), and a pure-Rust async Tokio ZMTP 3.0 + Jupyter Wire Protocol v5.3 HMAC-SHA256 kernel client (zero native C `libzmq` dependency).
  - Added 9 async Tauri IPC commands (`notebook_*`) with `ts-rs` type generation, streaming outputs via `tauri::ipc::Channel`, non-blocking interrupt/restart/shutdown (plus `RunEvent::Exit` cleanup), and strict Workspace Trust fail-closed guards on all 6 mutating/executing commands (`DANGEROUS_COMMANDS`).
  - Added lazy `@defer`-loaded Angular 22 `<dc-notebook-editor>` inside Super-Editor, with code/markdown/raw cell CRUD (add, delete, move, split, toggle type), execution counts (`[n]` / `[*]`), kernel selector, Action Catalog shortcuts (`Shift+Enter`, `Ctrl/Cmd+Enter`), EN/DE i18n, canonical theme tokens (WCAG AA across light, dark, and high-contrast themes), and safe XSS-free output renderers (ANSI SGR logs, sanitized HTML tables & Markdown, collapsible JSON, validated PNG/JPEG, DOM-sanitized SVG, explicit blocking of untrusted JS).

- **Recent Projects Management:** Added remove, prune-missing, and clear-all operations for recent projects across `dc-core` and the IDE workbench welcome/switcher UI.

### Fixes, CI & Benchmarks

- **IntelliJ/WebStorm Search Selection Prefill:** `Find in Files` (`Cmd/Ctrl+Shift+F`), `Replace in Files` (`Cmd/Ctrl+Shift+R`), Explorer `Find in Files`, and switching to the Bottom Dock `Find` tab now prefill the search field with the active editor's single-line selection (on-demand via `readSearchSelection()`, `<= 200` chars, non-whitespace, never falling back to the whole current line when only the caret is placed), focus and select the query input for instant overwrite, and automatically run the search while preserving manually typed queries across tab switches or when focus is already inside `<dc-find-in-files>`. Hardened In-File Find (`openFind`, `edit.searchInSelection`) for split-view secondary panes, oversized selections, and race safety, verified by Vitest (`search-selection-prefill.spec.ts`) and Real Desktop E2E (`e2e/desktop/search-selection-prefill.spec.ts`).
- **Super-Editor Selection Text Occlusion & Theme Contrast:** Fixed CSS stacking order inside `.se-code-line` (both primary and split secondary panes) by promoting `.se-wrap-row` (`position: relative; z-index: 2`) strictly above background overlays (`.se-sel-rect`, `.se-snippet-tabstop`, `.se-remote-sel` at `z-index: 1`) and below `.se-caret` (`z-index: 3`) / `.se-gutter` (`z-index: 4`) / `.se-ghost-block` & `.se-remote-caret` (`z-index: 5`). Replaced the non-matching emulated `:host(.se-unfocused) .se-sel-rect` rule with per-pane `.se-viewport.se-viewport-unfocused .se-sel-rect`, made `.deco-search-hit` visually distinct inside selections, tuned dark `--ed-selection`/`--ed-selection-inactive` contrast across all 25 editor color schemes (`>= 6.3:1` for `--ed-text`, `>= 3.17:1` for all syntax tokens), and added Vitest + Playwright paint-stack regression tests (`e2e/editor-selection-layering.spec.ts`).
- **Windows Git Clone Cleanup & Polyglot Nightly CI:** Retried Windows clone cleanup restore and directory removal in `dc-git` on transient sharing locks; fixed `basedpyright-langserver --version`, linked TypeScript in the polyglot fixture, pinned JDK-21 `jdtls` milestone, and hardened `crates/dc-lsp/src/preflight.rs`; kept `lldb-dap` step-over deterministic on LLVM 21.
- **Agent Checkpoint Rollback Race Condition:** Fixed a 3-layer race in Ubuntu Desktop E2E (`workflows.spec.ts` Test 9) where restoring an anchor checkpoint before `applyChangeSet` synced could leave applied edits on disk (`crates/dc-ai/src/agent_session.rs` now unwinds unindexed engine checkpoints for the same session and reloads open editor buffers; `ai-agent-live.controller.ts` merges checkpoints instead of clobbering concurrent applies).
- **30-Minute Active+Idle Desktop Soak Test:** Extended `scripts/benchmark-comparison.mjs --soak-minutes=N` with real per-minute IPC workloads and documented a full 30-minute macOS soak in `docs/benchmarks-2026-12.md` (`642.3 MB -> 646.0 MB` total RSS including WebKit XPC child processes, `+3.7 MB` net drift, 30/30 workloads ok, 0 errors).

## [1.4.0] - 2026-12-20

Major feature, platform hardening, and performance release on top of `v1.3.1`: Git Hosting Accounts & Repository Browser (Prompt 035), Compare with Clipboard Apply & Navigation (Prompt 037), In-IDE Pull/Merge Request creation & legacy Git modal polishing, native Windows AppContainer sandboxing, parallel Release indexing, full macOS WebKit XPC RSS benchmarks, and a 62.6% legacy allowlist reduction.

### Highlights

- **Git Hosting Accounts & Repository Browser (Prompt 035):** Connect GitHub, GitHub Enterprise Server, and GitLab accounts via OS keyring (`dc-core` secret store with strict token redaction) or auto-detected `gh`/`glab` CLI credentials, browse remote repositories right from the Welcome screen and Clone dialog, and clone via host-scoped HTTPS/SSH authentication without leaking tokens into IPC, URLs, argv, or logs.
- **In-IDE Pull Request & Merge Request creation + 033 Polishing:** Create GitHub, GitHub Enterprise, and GitLab Pull/Merge Requests directly inside the IDE (title, description, base/head branch, draft option, clickable result link) with automatic browser fallback when no matching account is connected, trust-guarded IPC (`forbiddenInDetached`), and full EN/DE localization with dirty-buffer saving across the four legacy Git dialogs (`Merge...`, `Reset HEAD...`, `New Tag...`, `Manage Remotes...`) and VCS Operations popup.
- **Compare with Clipboard Apply, Jump to Source & Sync-Scroll (Prompt 037):** Revision-checked minimal diff application (`editor_apply_compare_result`) with automatic staleness detection, Jump to Source, synchronized scrolling, and read-only tab guards.
- **Windows AppContainer Sandbox & Authenticode Hardening (Folge-033):** Native `#[cfg(windows)]` AppContainer isolation (`WindowsAppContainer`) with ephemeral SID, `SECURITY_CAPABILITIES`, `PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES`, targeted workspace NTFS Modify ACL (without `WRITE_DAC`/`WRITE_OWNER`), temporary read-only toolchain RX access, isolated profile environment (`NODE_PRESERVE_SYMLINKS=1`/`NODE_PRESERVE_SYMLINKS_MAIN=1` with preserved `LOCALAPPDATA` for AppContainer `%TEMP%`), Job Object cleanup, and fail-closed downgrade to `Ask` if unavailable. Production Authenticode signing guide (`docs/windows-signing.md`) and symmetric `windows-latest` (x64) + `windows-11-arm` (arm64) signature verification in `.github/workflows/release.yml`.
- **Release Indexing, Bundle Size & macOS XPC RSS (Folge-035):** Parallel single-parse indexing and bulk SQLite/FTS5 batch writes in `dc-index` cut cold Release indexing to **1,188 ms** (down from 2.9-3.8 s) for 1,913 files / 39,435 symbols with 32% smaller DB footprint. IDE initial bundle lowered to **1.28 MB raw** via lazy CSS, `@defer`, and dynamic providers. Benchmark suite now attributes full macOS WebKit XPC child process RSS and ships an automated Nightly regression check.
- **Modular Architecture & Nightly Polyglot CI (Folge-034, Folge-036):** Reduced the legacy file-size allowlist by 62.6% (`139 -> 52` entries, 0 cycles) by splitting the largest God-files (`vim.rs`, `dc-lsp/src/client.rs`, `ai-agent.service.ts`, `treesitter.rs`, `agent_loop.rs`, `debug.service.ts`, `sandbox.rs`, etc.). Added optional/Nightly 5-language live LSP + real DAP CI matrix (TypeScript, Rust, Python, Go, Java).

### Fixes & Security

- **Security:** Upgraded `wasmtime` to `36.0.25` (addressing `RUSTSEC-2026-0691` and `RUSTSEC-2026-0693`).
- **Desktop & Editor:** Added macOS `NSProcessInfo` App Nap activity guard, `dc-lsp` pre-flight probe for `rustup` `rust-analyzer` shims, automatic Project Explorer refresh for files created outside the IDE, top-layer promotion for breadcrumb/branch popovers, Welcome-screen external URL allowance for token generation links, and wired all 19 workspace package specs into `pnpm test`.

## [1.3.1] - 2026-12-17

Bug-fix release on top of `v1.3.0`: menus that stayed open after a click next to them, dark theme contrast for Git status colours, and less IPC traffic in the editor.

### Fixes

- **Menus and popups close on a click next to them:** Context menus, the main menu bar, dropdowns, the breadcrumb picker, the toolbar Git branch popup, the inline colour picker, the HTTP client snippet menu and the terminal profile / AI agent menus stayed open when the click landed in the editor, and closed only on `Esc` or on an item. The editor stops `pointerdown` on its code lines, and these menus listened in the bubble phase. They now listen in the capture phase and recognise clicks inside their own menu by the click target.
- **No false "File Changed on Disk" dialog:** A file with unsaved changes was reported as changed on disk whenever the window got the focus back or all open files were checked after a Git operation, although the file on disk was untouched. The dialog now appears only when the disk content really differs from what it held when the editor and the disk last agreed.
- **Code completion:** `Esc` now also withdraws a completion popup that is still on its way (auto-popup delay or a running request). Before, such a popup appeared after it was dismissed, and the next `Tab` or `Enter` accepted an entry the user never saw.
- **Dark themes:** The Git status colours for modified, untracked, conflicting and ignored files meet WCAG AA contrast (at least 4.5:1) on Nord and all dark tool window surfaces.
- **Editor:** Resizing no longer fetches a frame the editor already has, mounting the horizontal scrollbar while typing no longer costs an extra `editor_get_frame` call, and a semantic token refresh no longer replaces a frame that a newer document revision (for example a Live Share update) has superseded.

### Build & CI

- Push and pull request CI runs on Linux and Windows; macOS verify and macOS desktop E2E run in a nightly and on-demand full platform workflow. Superseded runs are cancelled, failed E2E runs upload their Playwright report, and release jobs have timeouts.

## [1.3.0] - 2026-12-16

Major IDE feature and UI polish release on top of `v1.2.0`: complete Git revision/branch comparisons, sync/stash/hosting workflows and Clone Repository dialog, native Compare with Clipboard, Angular template intelligence, native macOS overlay titlebar, and WebStorm Islands UI refinements.

### Highlights

- **Git revision & branch comparison (Prompt 032):** Compare files and directories against any commit, branch, or tag (`git_read_file_at_revision`, `git_diff_path_against_rev`), open locked read-only snapshot tabs via Show Current Revision, and browse branch-scoped history and directory diffs in dedicated picker dialogs.
- **Git sync, stash & hosting menus (Prompt 033):** Push preview, Pull with explicit strategy, Rebase, Stash/Unstash with patch preview, Abort stopped operations, native OS Git menu parity, and GitHub/GitLab web links (Open on GitHub/GitLab, Copy Link via native clipboard).
- **Clone Repository workflow (Prompt 034):** Cross-entry-point Clone Repository dialog with URL history, shallow clone, streaming progress, cancellation, identity-safe cleanup, and clone folder grants in Settings > Security Center.
- **Compare with Clipboard (Prompt 036):** Native OS clipboard reader (`clipboard_read_text`), exact selection/line-number/EOL-preserving snapshots, and an accessible Compare with Clipboard diff dialog across editor and tool window entry points.
- **Angular template intelligence & Super-Editor:** Inline/external Angular template syntax highlighting, `Cmd+B` / `Ctrl+Click` navigation, type-aware Angular template expression & member completion, Emmet expansion in templates, trust-aware `--tsProbeLocations`/`--ngProbeLocations` launch resolution for `ngserver`, full last-line scrolling in primary and split panes, and automatic viewport refill on resize.
- **WebStorm Islands UI & native macOS overlay titlebar:** Native macOS `TitleBarStyle::Overlay` titlebar with fullscreen-aware traffic-light clearance and drag regions, distinct `IntelliJ Light` vs. `Islands Light` themes, project-root-relative breadcrumbs with lazy per-segment directory/file picker popups, lazy top-layer toolbar Git branch popup, compact palette-icon theme selector, authentic `npm` stripe/package icons with hover-reveal row actions, flush editor tabs with instant full-path tooltips, compact single-row Project Explorer header, and inline Git blame annotations defaulting to off under Settings > Version Control.

## [1.2.0] - 2026-12-12

Feature and stability release on top of `v1.1.0`: real Git actions from the context menus, a round of Windows fixes, a more robust editor and a smaller start bundle.

### Highlights

- **Git context menus (Prompt 031):** Git Add, scoped Commit, Show Diff, inline Blame and Rollback from the Explorer, editor tab and editor context menus, all built by one shared menu builder in `ui-kit`. New `git_stage_paths`, `git_unstage_paths` and `git_rollback_paths` IPC commands stage, unstage and roll back several files and folders at once; rollback deletes untracked files only on request. The Explorer aggregates Git status onto folders, and the Git Browser commit view and rollback dialog accept a path scope.
- **Git correctness:** Path operations use literal pathspecs with a repository-root check and a folder guard, attached projects are kept apart, the Git status of one project root no longer shows on another root's rows, and `--follow` is requested only for single-file history.
- **Windows:** Terminals and ACP waits no longer hang (ConPTY process exit detection and startup cursor query), paths are canonicalized without the verbatim prefix, LSP diagnostics arrive regardless of drive-letter case, `edit_file` applies to CRLF files when the model sends LF, and the MCP server closes rejected requests in order so clients still read the 414/431 response.
- **Editor:** One Enter no longer inserts two newlines after a stall, typed text and late changes survive the sync of open files with the disk, a late default root file no longer takes the active tab from an opened file, and typing stays off the full document for inline completion, next-edit, trigger characters and viewport structure.
- **Start bundle:** 63 kB less in the IDE initial bundle; the command palette, inline edit zone, next edit banner, accessibility help dialog, the Tauri webview API and the browser terminal fallback now load on demand.
- **Agents, extensions & tests:** Every event of a finished ACP turn is relayed, test runners contributed by extensions stay registered when the language packs re-sync, and the real Tauri Desktop E2E suite runs in CI on Windows and Linux with condition-based waits instead of fixed delays.

## [1.1.0] - 2026-12-10

Major feature & quality release completing the full **Agent Workbench & Core Quality Roadmap (Waves A-D, Prompts 009-030)** on top of `v1.0.0`.

### Highlights

- **Honest Desktop UI, Security & Real Desktop E2E (Prompts 009, 010):** Zero simulated controls or caller-supplied `config_dir` parameters; 277 dangerous IPC commands fail-closed under Workspace Trust / Restricted Mode; macOS Seatbelt & Linux `bwrap`/Landlock OS sandboxes; 691 generated Rust->TypeScript IPC types (`ts-rs`) and 34 real Tauri 2 Desktop E2E tests.
- **AI Agent Workbench (Prompts 011-017):** Fixed Claude Code CLI routing, OpenAI Responses API, dynamic model discovery, prompt caching, extended thinking, Agent-Loop v2 (streaming tools, exact `edit_file`, Plan Mode, checkpoints/rollback, subagents), native ACP Host (`dc-acp`), Streamable HTTP IDE MCP Server (`2025-11-25`) + OAuth MCP Client, parallel Agents in isolated Git worktrees, real `@`-mentions/nested rules/SQLite hybrid search/memory, Next-Edit, Inline-Edit, and live LLM Git workflows.
- **Languages, Debugger & Polyglot Test Runner (Prompts 018-020, 025):** Rust UTF-16 LSP sync with 18+ Tree-sitter language packs and auto-install LSP registry; rebuilt DAP 1.60 TCP+stdio debugger with child sessions and SHA-256 adapter registry; polyglot Test Runner (`pytest`/unittest, JUnit Maven/Gradle, `go test -json`, `.NET`, PHPUnit) with coverage and structured `run_tests` agent test loop.
- **Editor Performance, Accessibility, Vim & Architecture (Prompts 021, 022, 024):** Enforced 1.0 IPC/keystroke and 0 full-text IPC budgets, 4-tier Large-File mode (100 MB edit+save in 81 ms, 50 MB single-line virtualization), synchronized screenreader model, `.editorconfig` tab widths, Bidi/Trojan-Source warnings, Rust-backed Vim mode, modularized God-Files (`boundaries:check` 142 legacy cap), and `1.48 MB` IDE initial bundle with 0 warnings across all 5 apps.
- **Release Trust, Remote Workspaces, WASM Extensions, Live Share, i18n & Onboarding (Prompts 023, 026-030):** Minisign/Ed25519 Auto-Updater + scrubbed Crash Reports + CycloneDX 1.5 SBOM; headless `dc-server` Remote Workspaces (SSH, Dev Containers, WSL); `wasmtime` WASM Component Model Extension Host (WIT v1) + static SHA-256 registry + `dc ext` CLI; Rust-to-Rust CRDT Live Share with ChaCha20-Poly1305 E2EE/TLS & self-hostable `dc-collab-relay`; runtime EN/DE i18n (621 keys + native OS menus), secret-free Settings Sync (JSON/Folder/Git + 3-way Diff), 5-step Onboarding Wizard, and Prompt 030 Acceptance Gate & Benchmarks.

## [1.0.0] - 2026-12-10

First beta-ready cross-platform release of **Dev Commander** - a native AI agent workbench and software development IDE built on **Tauri 2**, **Rust (Edition 2024)**, **Angular 22 (zoneless)**, **GuiExpert Table**, and a Rust-backed **Super-Editor** (`crates/dc-editor-core`).

### Highlights (Roadmap Waves A-D & Code Completion, Prompts 001-030)

- **Honest Desktop UI, Security & Real Desktop E2E (Prompts 009, 010):**
  - Removed all simulated desktop controls and mock debug presets from desktop runtime paths; zero caller-supplied `config_dir` parameters across all 804 Tauri commands.
  - Comprehensive Workspace Trust / Restricted Mode gating 277 dangerous IPC commands fail-closed, plus OS-level agent command sandboxing (macOS Seatbelt `/usr/bin/sandbox-exec`, Linux `bwrap`/Landlock, honest fail-closed downgrade on Windows without AppContainer ACLs).
  - Generated 691 Rust->TypeScript IPC types via `ts-rs` (`pnpm ipc:types:check`) and 20 real Tauri 2 Desktop E2E suites (`pnpm test:e2e:desktop`).
- **AI Agent Workbench (Prompts 011-017):**
  - Fixed Claude Code CLI routing (`HttpProviderConfig` type guard), OpenAI Responses API & `max_completion_tokens`, dynamic TTL-cached model discovery, Anthropic/OpenAI prompt caching, extended thinking, and streamed read-only chat tools.
  - **Agent-Loop v2**: protocol-faithful streaming loop, exact string-replacement `edit_file`, Plan Mode with read-only enforcement, persistent sessions/checkpoints/rollback, and subagents.
  - **ACP Host (`dc-acp`)**: run external agents (Claude Code, Codex, Gemini CLI) natively inside Dev Commander via `.dc/acp.json` with Diff Review Queue integration.
  - **IDE MCP Server (`dc-mcp`) & MCP Client Upgrade**: reachable Streamable HTTP (`2025-11-25`) loopback MCP server (`ide_get_diagnostics`, `ide_open_file`, `ide_run_tests`, `ide_git_status`, etc.) with `0600` lockfile, Bearer auth, Origin guard, and `dc mcp` stdio bridge; upgraded MCP client with OAuth, Resources, and Prompts.
  - **Parallel Agents in Git Worktrees**: concurrent Built-in + ACP sessions in isolated `agent/*` worktrees, Agent Sessions Center (GuiExpert Table), Diff Review, Tests/Lint/Build Gates, and Merge/Rebase/Cherry-Pick/PR integration (including Prompt 030 concurrency deadlock & `MultiSessionStore` race fixes).
  - **Context Engine & AI Coding Workflows**: real `@file`/`@folder`/`@git`/`@symbol`/`@url`/`@mcp` mentions, nested rules (`AGENTS.md`, `CLAUDE.md`, `.cursorrules`), SQLite semantic embeddings + hybrid search, project memory, Next-Edit prediction, streamed Inline-Edit, and live LLM Git commit messages / PR descriptions / reviews.
- **Languages, Code Completion, Debugger & Test Runner (Prompts 001-008, 018-020, 025):**
  - WebStorm-grade LSP 3.17 completion across TypeScript, JavaScript, Rust, Python, and Java (frecency ranking, snippets, live templates, Emmet, AST postfix, smart type, statement, hippie, path completion, offline FIM & opt-in cloud inline ghost text).
  - Rust-side UTF-16/UTF-8/scalar LSP positioning (Emoji/CJK-safe), incremental Rope-to-LSP sync without full-text IPC, multi-server per file, multi-root, semantic tokens, pull diagnostics, 18+ Tree-sitter language packs, and auto-installable LSP Registry.
  - Rebuilt DAP 1.60 Debugger with TCP + stdio transports, `startDebugging` child sessions, zero-config presets, and SHA-256 adapter registry (`vscode-js-debug`, `codelldb`/`lldb-dap`, `debugpy`, `delve`, `java-debug`).
  - Polyglot Test Runner (`vitest`, `jest`, `playwright`, `node --test`, `cargo`, `pytest`, `JUnit`, `go test`) with coverage and structured `run_tests` agent test loop.
- **Editor Performance, Accessibility, Vim & Modular Architecture (Prompts 021, 022, 024):**
  - Enforced latency budget (`pnpm perf:gate` & `editor-performance.spec.ts`): 1.0 editor IPC/keystroke, 0 full-text IPCs, 4-tier Large-File mode (100 MB log edit+save in 81 ms, 50 MB single-line horizontal virtualization < 16 KiB/frame).
  - Synchronized `<textarea>` screenreader model, debounced `aria-live` announcements, `Tab Moves Focus`, Accessibility Help `<dialog>`, Accessible Diff Navigator, configurable tab widths 2/4/8 + confined `.editorconfig`, Bidi/Trojan-Source warnings, spellcheck, and Rust-backed Vim mode.
  - Modularized all 11 legacy God-Files, enforced 1,000-line ceiling on all new files (`pnpm boundaries:check`), kept `@dev-commander/ide` initial bundle at `1.48 MB` raw / `292.57 kB` transfer with 0 budget warnings across all 5 apps.
- **Release Infrastructure, Remote Workspaces, WASM Extensions, Live Share & i18n (Prompts 023, 026-029):**
  - Multi-OS release pipeline (macOS Universal + minimal entitlements, Windows x64/arm64, Linux x64/arm64), Minisign/Ed25519 Auto-Updater (`stable`/`beta` channels, dirty-buffer guard, enterprise policy disable), scrubbed Crash Reports (`PRIVACY.md`), CycloneDX 1.5 SBOM, and Homebrew/Winget/Flatpak/AUR manifests.
  - Headless `dc-server` Remote Workspaces (SSH, Dev Containers, WSL) with dirty-buffer reconnect; `wasmtime` WASM Component Model Extension Host (WIT v1) + static SHA-256 registry + `dc ext` CLI; real Rust CRDT <-> Rope Live Share with ChaCha20-Poly1305 E2EE & self-hostable `dc-collab-relay`; runtime EN/DE i18n (621 keys + native OS menus), cloud-free Settings Sync (JSON/Folder/Git + 4-stage secret stripping), and honest 5-step Onboarding Wizard.
- **Acceptance Gate & Comparison Benchmarks (Prompt 030):**
  - Fresh code audit & B1-B12 evidence matrix (`prompts/ANALYSE-2026-12-10.md`), reproducible 3-project benchmark suite (`scripts/benchmark-comparison.mjs`, `docs/benchmarks-2026-12.md`), 4-scenario Desktop E2E Agent acceptance gate (`e2e/desktop/acceptance-gate-agents.spec.ts`), CI `cargo-audit` gate fix, honest Dogfooding Log (`docs/dogfooding-log.md`), and Follow-up Roadmap (`docs/followup-roadmap.md`).
