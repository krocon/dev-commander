# Dev Commander

**Dev Commander** is a native, fast, cross-platform AI agent workbench and software development IDE (modeled after WebStorm / IntelliJ Islands UI) built on **Tauri 2**, **Rust (Edition 2024)**, **Angular 22 (zoneless)**, **GuiExpert Table**, and a Rust-backed **Super-Editor** (`crates/dc-editor-core`).

> **Release status (`v1.8.0`, Beta-ready):** All core roadmap prompts (`001`-`030`), Git/Clone/Compare/Jupyter/Bookmarks/i18n/Themes waves (`031`-`043`), Paket C hardening/performance milestones (Windows AppContainer, In-IDE PR/MR, sub-2s Release indexing, 30-min macOS soak, allowlist reduction `142 -> 0`), and the `v1.6.0`-`v1.8.0` usability waves (Git Commit Sidebar, GUI `PATH` LSP discovery, Command Palette history, Claude Code CLI routing, dynamic bookmark line tracking, 6-language runtime i18n, Live Color Editor, Update Project dialog) are implemented and verified by automated unit, contract, AXE accessibility, and real Tauri 2 Desktop E2E tests. See [`docs/acceptance-gate-2026-12.md`](docs/acceptance-gate-2026-12.md), [`docs/benchmarks-2026-12.md`](docs/benchmarks-2026-12.md), and [`prompts/ANALYSE-2026-12-10.md`](prompts/ANALYSE-2026-12-10.md) for measured evidence and remaining pre-GA gates.

---

## Feature Maturity Matrix

Every capability is rated honestly against real desktop E2E coverage and platform readiness (as of `2026-12-30`, `v1.8.0`):

| Area | Capability | Maturity | Notes / Verification |
|---|---|---|---|
| **Editor Core** | Rust Rope Super-Editor, viewport-frame streaming (1 IPC/keystroke, 0 full-text IPCs), 100 MB log edit+save, 50 MB single-line horizontal virtualization, multi-cursor, folding, sticky scroll, 25-theme selection contrast, IntelliJ-style search selection prefill | **Stable** | `pnpm perf:gate`, `e2e/desktop/editor-performance.spec.ts`, `e2e/desktop/search-selection-prefill.spec.ts`, `e2e/editor-selection-layering.spec.ts` |
| **Editor Core** | Code Completion (LSP 3.17, frecency ranking, snippets, live templates, Emmet, AST postfix, smart type, statement, hippie, path completion, Angular template intelligence) | **Stable** | `e2e/code-completion.spec.ts`, `e2e/desktop/lsp-correctness.spec.ts` |
| **Editor Core** | IntelliJ-style Mnemonic Bookmarks (`0-9`/`A-Z` 1-key picker, `Ctrl+1..9` jump, gutter badges, overview dialog, dynamic in-memory edit-delta line tracking with lossless Undo/Redo and atomic save persistence) | **Stable** | `crates/dc-core/src/bookmarks.rs`, `crates/dc-editor-core/src/bookmarks.rs`, `e2e/bookmarks-a11y.spec.ts`, `e2e/desktop/mnemonic-bookmarks.spec.ts` |
| **Themes** | 25 built-in themes, your own themes, and a Live Color Editor in a second window (live preview, color pointer, eyedropper, linked and equal colors, WCAG contrast, undo) | **Beta** | `crates/dc-core/src/theme_studio`, `e2e/live-color-editor.spec.ts`, `e2e/desktop/live-color-editor.spec.ts`; Windows and Linux windows not tried by hand yet |
| **Editor Core** | Accessibility (synchronized `<textarea>`, `aria-live`, `Tab Moves Focus`, Help `<dialog>`, Accessible Diff Navigator), Tab-Width 2/4/8 + `.editorconfig`, Bidi/Trojan-Source warnings, Rust Vim mode | **Beta** | Automated Desktop E2E (`e2e/desktop/a11y-bidi-vim.spec.ts`) passing; manual acoustic VoiceOver & NVDA sign-off open |
| **Notebooks** | Jupyter Notebooks (`.ipynb`) with lossless nbformat v4 parser, pure-Rust ZMTP 3.0 + Wire v5.3 HMAC-SHA256 kernel client, `@defer`-lazy editor, XSS-safe ANSI/HTML/Markdown/JSON/PNG/JPEG/SVG outputs | **Beta** | `crates/dc-notebook`, 6 trust-guarded executing IPC commands, `e2e/notebook-a11y.spec.ts`, `e2e/desktop/notebook.spec.ts` |
| **Languages & LSP** | UTF-16 Rust LSP orchestrator, GUI `PATH` discovery (`nvm`/`fnm`/`volta`/`mise`/`asdf`/`cargo`/`uv`/Homebrew), `rustup` shim pre-flight, incremental sync, multi-server per file, multi-root, semantic tokens, pull diagnostics, 18+ Tree-sitter language packs & LSP Registry with live install feedback | **Stable** (TS/JS/Rust/Web) / **Beta** (Python/Java/Go/others) | Verified live in Nightly 5-language CI matrix (`TS/Rust/Python/Go/Java`, `crates/dc-lsp/tests/polyglot_live_diagnostics.rs`) and Desktop E2E (`lsp-correctness.spec.ts`, `language-packs-lsp-registry.spec.ts`) |
| **AI Agent Workbench** | Provider routing (Claude, OpenAI Responses/Chat, Gemini, Ollama/vLLM, unified Claude Code CLI routing across Git, Merge, Terminal & Editor), dynamic model discovery, prompt caching, extended thinking, streamed tool-use | **Stable** | `crates/dc-ai/tests/provider_protocols.rs`, `e2e/desktop/ai-provider-routing.spec.ts` |
| **AI Agent Workbench** | Built-in Agent-Loop v2 (Plan Mode, exact `edit_file` replacement, structured `run_tests`, Diff Review queue, checkpoints & rollback), Context Engine (`@`-mentions, nested rules, embeddings, memory), Next-Edit, Inline-Edit, AI Git workflows | **Beta** | `e2e/desktop/agent-loop-v2.spec.ts`, `context-engine.spec.ts`, `next-edit-git-ai.spec.ts`, `acceptance-gate-agents.spec.ts` |
| **AI Agent Workbench** | ACP Host (`dc-acp`: Claude Code, Codex, Gemini CLI via `.dc/acp.json`), IDE MCP Server (Streamable HTTP `2025-11-25` + `dc mcp` bridge) & MCP Client (OAuth, Resources/Prompts) | **Beta** | `e2e/desktop/acp-host.spec.ts`, `mcp-server-client.spec.ts`, `acceptance-gate-agents.spec.ts` |
| **AI Agent Workbench** | Parallel Agents in isolated Git Worktrees (`agent/*`), Agent Sessions Center (GuiExpert Table), Diff Review, Tests/Lint/Build Gates, Merge/Rebase/Cherry-Pick/PR | **Beta** | `e2e/desktop/agent-sessions.spec.ts`, `acceptance-gate-agents.spec.ts` |
| **Git & File Compare** | WebStorm-style Git Commit Sidebar, Git-Browser (Metro graph, hunk/line staging, changelists, interactive rebase, worktrees, stash, blame, revision/branch compare, In-IDE PR/MR creation), Clone Repository + GitHub/GHES/GitLab Hosting Accounts, 2-/3-way diff & merge (`git mergetool`), Compare with Clipboard (Apply to Editor, Jump to Source, Sync-Scroll) | **Stable** (Core Git, Commit Sidebar, Diff/Merge) / **Beta** (Hosting Accounts & Compare Apply) | `e2e/desktop/workflows.spec.ts`, `git-context-menu.spec.ts`, `git-pr-mr-create.spec.ts`, `clone-hosting-accounts.spec.ts`, `compare-with-clipboard.spec.ts`; manual real-account & CRLF/Collab owner checks open (`035`, `037`) |
| **Debugging & Testing** | DAP 1.60 Debugger (TCP + stdio, `startDebugging` child sessions, adapter registry for `vscode-js-debug`, `codelldb`/`lldb-dap`, `debugpy`, `delve`, `java-debug`), Polyglot Test Runner (`vitest`, `jest`, `playwright`, `cargo`, `pytest`, `JUnit`, `go test`, coverage) | **Beta** | Nightly real-adapter CI (`crates/dc-debug/tests/real_adapters.rs`) + Desktop E2E (`workflows.spec.ts`, `polyglot-test-runner.spec.ts`); native adapters require host install |
| **Developer Tools** | PTY Terminal (`@xterm/xterm` + `dc-shell`), SQL Database Studio (SQLite/PostgreSQL/MySQL), HTTP/REST/GraphQL Client, Docker & OCI Registry Explorer, Web Studio (CDP + Static Preview), V8 CPU/Heap Profiler, Architecture Dependency Graph | **Stable** (Terminal/HTTP/SQL/Docker) / **Beta** (Web Studio/Profiler/K8s/Arch) | Real backend crates + desktop IPC verified; external runtimes (Docker, `kubectl`, DB servers) required for live targets |
| **Remote Workspaces** | Headless `dc-server` over SSH, Dev Containers & WSL with SHA-256 bootstrap, remote FS/Git/LSP/Shell/Tests/Agents, Dirty-Buffer Reconnect | **Beta** | `e2e/desktop/remote-workspace.spec.ts`, `crates/dc-remote-server/tests/remote_e2e.rs`, Docker CI job |
| **Extensions** | Unified `dc-extension.toml` manifest, `wasmtime` WASM Component Model Host (WIT `dev-commander:extension@1.0.0`, FS/Net/Process sandbox), static SHA-256 registry, `dc ext` CLI, honest Open VSX VSIX audit | **Beta** | `e2e/desktop/extensions-wasm-platform.spec.ts`, [`docs/extension-api.md`](docs/extension-api.md) |
| **Live Share / Collab** | Rust-to-Rust CRDT <-> Rope text sync, ChaCha20-Poly1305 E2EE, Localhost/LAN-TLS/self-hosted `dc-collab-relay`, host-authoritative RBAC & `.dccollabignore` | **Beta** | Dual-instance Desktop E2E (`e2e/desktop/collab-live-sync.spec.ts`), CRDT fuzzing & WSS E2EE tests |
| **i18n, Sync & Onboarding** | Runtime 6-language localization (`EN`/`DE`/`FR`/`ES`/`PL`/`RU`, 1,664 keys x 6 lazy-loaded catalogs, CLDR plurals incl. Slavic `one`/`few`/`many`/`other`, 62 guarded templates, native OS menus in all 6 languages, bilingual search), Command Palette recent history + `Find Action...`, cloud-free Settings Sync (JSON/Folder/Git with 4-stage secret stripping & 3-way conflict merge), 5-step Onboarding Importer (VS Code/Cursor/JetBrains/Zed), Recent Projects management | **Beta** | `pnpm i18n:check`, `i18n-six-languages.spec.ts`, `e2e/i18n-german-layout-a11y.spec.ts` (1024x768, 0 AXE violations), `e2e/desktop/i18n-sync-onboarding.spec.ts` |
| **Security & Trust** | Workspace Trust / Restricted Mode (303 dangerous commands fail-closed), macOS Seatbelt, Linux `bwrap`/Landlock & Windows AppContainer agent sandboxes, `.dcaiignore`, secret redaction, scrubbed crash reports (`PRIVACY.md`) | **Stable** (Trust, macOS/Linux Sandbox) / **Beta** (Windows AppContainer) | Trust & macOS Seatbelt tests + `windows-latest` AppContainer CI integration tests passing; fail-closed downgrade to `Ask` if AppContainer is unavailable |
| **Release & Updater** | Multi-OS release pipeline (macOS Universal signed & notarized, Win x64/arm64, Linux x64/arm64), Minisign/Ed25519 auto-updater (`stable`/`beta` channels), dirty-buffer restart guard, CycloneDX 1.5 SBOM, automated packaging checksum updater | **Beta** | `v1.8.0` signed & notarized release pipeline on GitHub Releases (`e2e/desktop/release-updater-crash.spec.ts`, `pnpm release:scripts:test`); Windows Authenticode secrets optional/open |

---

## Known Limitations (Honest Pre-GA Inventory)

1. **Signing & Updater Keys (macOS & Auto-Updater Live; Windows Authenticode Optional):** `.github/workflows/release.yml` enforces fail-closed macOS Developer-ID signing, Apple notarization, and Tauri Minisign updater signatures (`37D6A05F1A2E859B`) on `v*` release tags (`v1.6.0` is published signed and notarized). Windows `.msi`/`-setup.exe` installers remain unsigned (SmartScreen warning expected) until `WINDOWS_CERTIFICATE` and `WINDOWS_CERTIFICATE_PASSWORD` secrets are provisioned in GitHub Actions Secrets (see [`docs/windows-signing.md`](docs/windows-signing.md); symmetric x64/arm64 signature verification is already active in `release.yml`).
2. **Manual Pre-GA Acceptance Gates Open:**
   - A continuous 7-day human dogfooding week ("developing Dev Commander with Dev Commander") has not yet been completed (`docs/dogfooding-log.md`).
   - Owner manual checks remain open for [`prompts/035`](prompts/035-clone-repository-hosting-accounts-und-repository-browser.md) (live GitHub/GitLab accounts in `pnpm tauri:dev`) and [`prompts/037`](prompts/037-compare-with-clipboard-uebernahme-in-den-editor-aktualitaet-und-jump-to-source.md) (LSP, CRLF, Collab, and large-selection edge cases); automated Desktop E2E suites pass for both.
   - Acoustic screenreader sign-off with macOS VoiceOver (`V1`-`V8`) and Windows NVDA (`N1`-`N5`) is open (`prompts/done/022-*.design.md` Section 7).
   - Interactive side-by-side comparison runs against VS Code / Zed / WebStorm on clean profiles remain open (`docs/benchmarks-2026-12.md`). The 30-minute macOS active+idle soak test was completed on `2026-12-21` (`642.3 MB -> 646.0 MB` total RSS including WebKit XPC child processes, `+3.7 MB` net drift, `30/30` workloads ok, `0` errors).
3. **No VS Code JS/TS Extension Runtime:** By design (`Prompt 027`), Dev Commander runs sandboxed WebAssembly Components (WIT) and open protocols (LSP, DAP, MCP, ACP) rather than a Node.js VS Code extension host. Open VSX VSIX imports load declarative themes/grammars/snippets honestly and report skipped JS/TS code.
4. **No Hosted Cloud Services:** Settings Sync (Git/folder) and Live Share Relay (`dc-collab-relay`) are strictly local/self-hosted with zero telemetry by default (`PRIVACY.md`).
5. **Deferred to Follow-Up Roadmap (`docs/followup-roadmap.md`):** Additional SQL drivers & schema diff (`039`: DuckDB/ClickHouse/MSSQL), and native CPU sampling profiler & Emacs mode (`040`).

---

## Monorepo Layout (pnpm Workspaces + Cargo Workspace)

Core features are structured as **26 Tauri-free Rust crates** (**32 total Cargo workspace members** including the 5 Tauri desktop apps and `dc-tauri-bridge`) and **7 reusable Angular 22 packages**:

```text
crates/
  dc-core/          Shared domain types, 25 themes, bookmarks, security/trust, updater, crash reports, settings sync, workspaces
  dc-cli/           Cross-platform `dc` launcher, `dc mcp` stdio bridge & `dc ext` authoring CLI
  dc-editor-core/   Super-Editor Rust engine (Rope, Tree-sitter, frames, folding, Vim, Bidi/Trojan-Source, spellcheck)
  dc-diff/          File-Compare (Histogram/Myers/Patience) & 3-way merge engine
  dc-git/           Git-Browser engine, Metro graph layout, hosting accounts, PR/MR creation, interactive rebase, worktrees, stash, blame
  dc-shell/         Cross-platform PTY shell & AI CLI agent profiles
  dc-lsp/           LSP 3.17 orchestrator (UTF-16, GUI PATH discovery, rustup pre-flight, incremental sync, multi-server, auto-install registry)
  dc-sql/           Live SQL Studio engine (SQLite + sqlx PostgreSQL/MySQL, cancellation, EXPLAIN, export)
  dc-docker/        Live Docker Engine, YAML 1.2 Compose & OCI Registry HTTP client
  dc-ai/            Streaming LLM transport (Claude/OpenAI/Gemini/Ollama/Claude CLI), Agent-Loop v2, Seatbelt/Landlock/AppContainer sandbox, worktree sessions, context/memory
  dc-mcp/           Reachable IDE MCP Server (Streamable HTTP 2025-11-25) & upgraded MCP Client (OAuth, Resources/Prompts)
  dc-acp/           ACP v1 Host for external agents (Claude Code, Codex, Gemini CLI, `.dc/acp.json`, `dc-fake-acp-agent`)
  dc-debug/         Live DAP 1.60 debugger (TCP/stdio, child sessions, adapter registry, disassembly & hex memory)
  dc-test/          Polyglot streaming test runner (Vitest/Jest/Playwright/Node/Cargo/Nextest/pytest/JUnit/Go) & coverage
  dc-http/          Native reqwest/rustls HTTP/REST/GraphQL client & OpenAPI/GraphQL schema explorer
  dc-ext/           Unified extension manifest, static SHA-256 registry, Open VSX audit, onboarding importers & wasmtime WIT host
  dc-index/         Parallel async SQLite WAL + FTS5 + Tree-sitter background indexer (1,188 ms Release cold index), semantic embeddings, clones & dead code
  dc-devtools/      Live tokio-tungstenite CDP client & SSE live-reload loopback static preview server
  dc-profile/       V8 CPU flamegraph, heap snapshot leak diff, live V8 capture & bounded IDE self-profiler
  dc-remote/        Live OpenSSH config/tunnels, SFTP, Dev Containers, WSL, SHA-256 bootstrap & multiplexed remote client
  dc-remote-server/ Headless `dc-server` binary for remote workspaces over SSH / Dev Containers / WSL
  dc-k8s/           Live Kubernetes (`kubectl`/`helm`) explorer (workloads, masked secrets, logs, port-forward, YAML diff)
  dc-arch/          Precision dependency graph (`toml`, `tsconfig extends`, Rust 2018), Tarjan SCC cycles & Mermaid/SVG export
  dc-collab/        RGA CRDT <-> Rope co-editing, ChaCha20-Poly1305 E2EE, LAN TLS & host-authoritative RBAC
  dc-collab-relay/  Self-hostable zero-knowledge WSS relay server binary for Live Share
  dc-notebook/      Lossless Jupyter Notebook (.ipynb) nbformat v4 engine & pure-Rust ZMTP 3.0 + Wire v5.3 HMAC-SHA256 kernel client
packages/
  ui-kit/           @dev-commander/ui-kit (25 WCAG-AA themes, 152 SVG icons, runtime 6-language i18n EN/DE/FR/ES/PL/RU with 1,664 keys x 6, docking, menus, command history)
  tauri-adapters/   @dev-commander/tauri-adapters (shared desktop IPC adapters & 738 generated Rust->TS IPC types)
  super-editor/     @dev-commander/super-editor (incl. lazy `@defer` Jupyter Notebook editor)
  file-compare/     @dev-commander/file-compare
  git-browser/      @dev-commander/git-browser (incl. Git Commit Sidebar, Clone + Hosting Accounts & In-IDE PR/MR dialogs)
  shell-console/    @dev-commander/shell-console
  ide-workbench/    @dev-commander/ide-workbench (granular `@defer` secondary entrypoints)
apps/
  tauri-bridge/     Shared feature-gated Tauri IPC command crate (`dc-tauri-bridge`)
  ide/              Flagship Dev Commander IDE (Angular 22 zoneless + Tauri 2 src-tauri/)
  super-editor-app/ Standalone Super-Editor desktop app
  file-compare-app/ Standalone File-Compare desktop app (`git mergetool` compatible)
  git-browser-app/  Standalone Git-Browser desktop app
  shell-app/        Standalone Shell Console desktop app (`--profile`)
docs/
  architecture.md          Full architecture, IPC contract, ADRs & module map
  acceptance-gate-2026-12.md Prompt 030 E2E Agent, Security, A11y & Release-Readiness report
  benchmarks-2026-12.md    Reproducible benchmark results, 30-min soak & competitor comparison template
  dogfooding-log.md        Development/acceptance issue log & 7-day human dogfooding template
  followup-roadmap.md      Prioritized follow-up prompts (`031+`)
  extension-api.md         WASM Component Model (WIT) extension developer guide
  windows-signing.md       Production Windows Authenticode x64/arm64 signing & verification guide
  editlicious-analysis.md  Analysis: copy editlicious vs. new Super-Editor
  ui-spec.md               UI & feature inventory derived from .vorlagen/ui/
```

---

## Installation, Signing, Auto-Updater & Privacy

Dev Commander targets cross-platform desktop installers (`v1.8.0`) via **GitHub Releases** together with `SHA256SUMS.txt`, a **CycloneDX 1.5 SBOM**, and version-scoped release notes:

- **macOS (Universal Apple Silicon + Intel `.dmg` / `.app`):** Built with `hardenedRuntime: true` and minimal entitlements (`apps/ide/src-tauri/Entitlements.plist` for IDE & Super-Editor with `wasmtime` Tree-sitter JIT; `apps/ide/src-tauri/Entitlements-minimal.plist` without JIT for File-Compare, Git-Browser, and Shell Console; no `disable-library-validation`). Tagged releases (`v*`) enforce Apple Developer-ID signing, notarization, stapling, and `codesign`/`stapler validate`/`spctl --assess` verification across all `.app` and `.dmg` bundles (fail-closed if secrets are missing or the updater pubkey is a placeholder; unsigned dev builds continue via `workflow_dispatch`). Homebrew Cask manifest prepared in `packaging/homebrew/dev-commander.rb`.
- **Windows (`x64` & `arm64` `.msi` / `-setup.exe`):** winget manifests prepared in `packaging/winget/`. **Signing status (open/optional):** `.github/workflows/release.yml` includes an optional Authenticode signing hook with RFC-3161 timestamping when `WINDOWS_CERTIFICATE` secrets are configured; without those secrets, Windows builds remain unsigned and SmartScreen may warn until a Windows signing certificate is provisioned.
- **Linux (`x64` & `arm64` `.AppImage`, `.deb`, `.rpm`):** Verified via space-safe `SHA256SUMS.txt` and optional detached GPG `.AppImage.asc` signatures. Flatpak (`packaging/linux/io.github.krocon.devcommander.yml`) and AUR (`packaging/linux/PKGBUILD`) manifests are prepared.
- **Signed Auto-Updater:** Powered by `tauri-plugin-updater` + Tauri-free Minisign/Ed25519 verification (`crates/dc-core/src/updater.rs`) hosted on GitHub Releases (`stable` and `beta` channels over HTTPS only). Configurable in **Settings > Updates & Privacy**, lockable via `DC_DISABLE_AUTO_UPDATER=1` or `<app_config_dir>/policy.json`, and guarded so Dev Commander never restarts silently with unsaved editor buffers.
- **Privacy & Scrubbed Crash Reports (`PRIVACY.md`):** Zero usage telemetry by default (`usageTelemetryOptIn = false`, `crashReportingOptIn = false`). Rust panics and WebView errors are scrubbed of home paths, workspace paths, OS usernames, API keys/secrets, and source code before local storage, with exact redacted JSON preview and **"Export Report as File"** default. See [`PRIVACY.md`](PRIVACY.md).

---

## Commands

| Command | Purpose |
|---|---|
| `pnpm install` | Install monorepo dependencies |
| `pnpm start` | Start Angular 22 dev server (`http://localhost:1460`) |
| `pnpm tauri:dev` | Start Dev Commander desktop app (Tauri 2 + Angular 22) |
| `pnpm build` / `pnpm build:all` | Build flagship IDE / all 5 Angular apps |
| `pnpm test` | Run Vitest unit & Tauri adapter contract tests |
| `pnpm test:e2e` | Run Playwright Web E2E & WCAG AA AXE audit |
| `pnpm test:e2e:desktop` | Build & run real Tauri 2 Desktop E2E suite (30 specs) |
| `pnpm packaging:checksums -- --sums SHA256SUMS.txt` | Sync package manager manifest SHA-256 checksums from release `SHA256SUMS.txt` |
| `node scripts/benchmark-comparison.mjs` | Run reproducible 3-project comparison benchmark (`--soak-minutes=30` optional) |
| `pnpm ipc:check` / `pnpm ipc:types:check` | Verify 100% Rust <-> TS IPC wiring & generated `ts-rs` types |
| `pnpm i18n:check` | Verify 6-language i18n parity (`EN`/`DE`/`FR`/`ES`/`PL`/`RU`), CLDR ICU formatting & template coverage |
| `pnpm perf:gate` | Run Rust editor performance budget & engine conformance gate |
| `pnpm check` | Run all 16 workspace verification gates |

## License

MIT - Marc Kronberg
