# Dev Commander

**Dev Commander** is a native, fast, cross-platform AI agent workbench and software development IDE (modeled after WebStorm / IntelliJ Islands UI) built on **Tauri 2**, **Rust (Edition 2024)**, **Angular 22 (zoneless)**, **GuiExpert Table**, and a Rust-backed **Super-Editor** (`crates/dc-editor-core`).

> **Release status (`v1.5.0`, Beta-ready):** All core roadmap prompts (`001`-`030`) plus Git, Compare, Hosting, Angular & Islands UI, Jupyter Notebook, and Mnemonic Bookmarks waves (`031`-`039`) and Paket C hardening/performance milestones are implemented and verified by automated unit, contract, AXE accessibility, and real Tauri 2 Desktop E2E tests. See [`docs/acceptance-gate-2026-12.md`](docs/acceptance-gate-2026-12.md), [`docs/benchmarks-2026-12.md`](docs/benchmarks-2026-12.md), and [`prompts/ANALYSE-2026-12-10.md`](prompts/ANALYSE-2026-12-10.md) for measured evidence and remaining pre-GA gates.

---

## Feature Maturity Matrix

Every capability is rated honestly against real desktop E2E coverage and platform readiness (as of `2026-12-10`):

| Area | Capability | Maturity | Notes / Verification |
|---|---|---|---|
| **Editor Core** | Rust Rope Super-Editor, viewport-frame streaming (1 IPC/keystroke, 0 full-text IPCs), 100 MB log edit+save, 50 MB single-line horizontal virtualization, multi-cursor, folding, sticky scroll | **Stable** | `pnpm perf:gate`, `e2e/desktop/editor-performance.spec.ts` |
| **Editor Core** | Code Completion (LSP 3.17, frecency ranking, snippets, live templates, Emmet, AST postfix, smart type, statement, hippie, path completion) | **Stable** | `e2e/code-completion.spec.ts`, `e2e/desktop/lsp-correctness.spec.ts` |
| **Editor Core** | Accessibility (synchronized `<textarea>`, `aria-live`, `Tab Moves Focus`, Help `<dialog>`, Accessible Diff Navigator), Tab-Width 2/4/8 + `.editorconfig`, Bidi/Trojan-Source warnings, Rust Vim mode | **Beta** | Automated Desktop E2E (`e2e/desktop/a11y-bidi-vim.spec.ts`) passing; manual acoustic VoiceOver & NVDA sign-off open |
| **Languages & LSP** | UTF-16 Rust LSP orchestrator, incremental sync, multi-server per file, multi-root, semantic tokens, pull diagnostics, 18+ Tree-sitter language packs & LSP Registry | **Stable** (TS/JS/Rust/Web) / **Beta** (Python/Java/Go/others) | Verified live with `typescript-language-server` & WASM `.go` grammar (`e2e/desktop/lsp-correctness.spec.ts`, `language-packs-lsp-registry.spec.ts`); external language servers installed per host/registry |
| **AI Agent Workbench** | Provider routing (Claude, OpenAI Responses/Chat, Gemini, Ollama/vLLM, Claude Code CLI), dynamic model discovery, prompt caching, extended thinking, streamed tool-use | **Stable** | `crates/dc-ai/tests/provider_protocols.rs`, `e2e/desktop/ai-provider-routing.spec.ts` |
| **AI Agent Workbench** | Built-in Agent-Loop v2 (Plan Mode, exact `edit_file` replacement, structured `run_tests`, Diff Review queue, checkpoints & rollback), Context Engine (`@`-mentions, nested rules, embeddings, memory), Next-Edit, Inline-Edit, AI Git workflows | **Beta** | `e2e/desktop/agent-loop-v2.spec.ts`, `context-engine.spec.ts`, `next-edit-git-ai.spec.ts`, `acceptance-gate-agents.spec.ts` |
| **AI Agent Workbench** | ACP Host (`dc-acp`: Claude Code, Codex, Gemini CLI via `.dc/acp.json`), IDE MCP Server (Streamable HTTP `2025-11-25` + `dc mcp` bridge) & MCP Client (OAuth, Resources/Prompts) | **Beta** | `e2e/desktop/acp-host.spec.ts`, `mcp-server-client.spec.ts`, `acceptance-gate-agents.spec.ts` |
| **AI Agent Workbench** | Parallel Agents in isolated Git Worktrees (`agent/*`), Agent Sessions Center (GuiExpert Table), Diff Review, Tests/Lint/Build Gates, Merge/Rebase/Cherry-Pick/PR | **Beta** | `e2e/desktop/agent-sessions.spec.ts`, `acceptance-gate-agents.spec.ts` |
| **Git & File Compare** | Git-Browser (Metro graph, hunk/line staging, changelists, interactive rebase, worktrees, stash, blame, PR review), 2-/3-way Histogram diff & merge (`git mergetool`) | **Stable** | `e2e/desktop/workflows.spec.ts`, `crates/dc-git`, `crates/dc-diff` |
| **Debugging & Testing** | DAP 1.60 Debugger (TCP + stdio, `startDebugging` child sessions, adapter registry for `vscode-js-debug`, `codelldb`/`lldb-dap`, `debugpy`, `delve`, `java-debug`), Polyglot Test Runner (`vitest`, `jest`, `playwright`, `cargo`, `pytest`, `JUnit`, `go test`, coverage) | **Beta** | JS/TS breakpoints, Vitest, pytest & Go coverage verified in Desktop E2E (`workflows.spec.ts`, `polyglot-test-runner.spec.ts`); native adapters require host install |
| **Developer Tools** | PTY Terminal (`@xterm/xterm` + `dc-shell`), SQL Database Studio (SQLite/PostgreSQL/MySQL), HTTP/REST/GraphQL Client, Docker & OCI Registry Explorer, Web Studio (CDP + Static Preview), V8 CPU/Heap Profiler, Architecture Dependency Graph | **Stable** (Terminal/HTTP/SQL/Docker) / **Beta** (Web Studio/Profiler/K8s/Arch) | Real backend crates + desktop IPC verified; external runtimes (Docker, `kubectl`, DB servers) required for live targets |
| **Remote Workspaces** | Headless `dc-server` over SSH, Dev Containers & WSL with SHA-256 bootstrap, remote FS/Git/LSP/Shell/Tests/Agents, Dirty-Buffer Reconnect | **Beta** | `e2e/desktop/remote-workspace.spec.ts`, `crates/dc-remote-server/tests/remote_e2e.rs`, Docker CI job |
| **Extensions** | Unified `dc-extension.toml` manifest, `wasmtime` WASM Component Model Host (WIT `dev-commander:extension@1.0.0`, FS/Net/Process sandbox), static SHA-256 registry, `dc ext` CLI, honest Open VSX VSIX audit | **Beta** | `e2e/desktop/extensions-wasm-platform.spec.ts`, [`docs/extension-api.md`](docs/extension-api.md) |
| **Live Share / Collab** | Rust-to-Rust CRDT <-> Rope text sync, ChaCha20-Poly1305 E2EE, Localhost/LAN-TLS/self-hosted `dc-collab-relay`, host-authoritative RBAC & `.dccollabignore` | **Beta** | Dual-instance Desktop E2E (`e2e/desktop/collab-live-sync.spec.ts`), CRDT fuzzing & WSS E2EE tests |
| **i18n, Sync & Onboarding** | Runtime EN/DE localization (621 keys, native OS menus, bilingual search), cloud-free Settings Sync (JSON/Folder/Git with 4-stage secret stripping & 3-way conflict merge), 5-step Onboarding Importer (VS Code/Cursor/JetBrains/Zed) | **Beta** | `e2e/i18n-german-layout-a11y.spec.ts` (1024x768, 0 AXE violations), `e2e/desktop/i18n-sync-onboarding.spec.ts` |
| **Security & Trust** | Workspace Trust / Restricted Mode (277 dangerous commands fail-closed), macOS Seatbelt & Linux `bwrap`/Landlock agent sandbox, `.dcaiignore`, secret redaction, scrubbed crash reports (`PRIVACY.md`) | **Stable** (Trust, macOS/Linux Sandbox) / **Experimental** (Windows Agent Sandbox) | 23/23 Trust tests + 3/3 macOS Seatbelt tests passing; Windows Job Object downgrades `Auto`/`Allowlist` to `Ask` |
| **Release & Updater** | Multi-OS release pipeline (macOS Universal, Win x64/arm64, Linux x64/arm64), Minisign/Ed25519 auto-updater (`stable`/`beta` channels), dirty-buffer restart guard, CycloneDX SBOM | **Beta** | Pipeline & fail-closed checks verified (`e2e/desktop/release-updater-crash.spec.ts`); CI signing secrets provisioned, signed & notarized build verified via `workflow_dispatch` |

---

## Known Limitations (Honest Pre-GA Inventory)

1. **Signing & Updater Keys (Provisioned 2026-12-12):** `.github/workflows/release.yml` enforces fail-closed macOS Developer-ID signing, Apple notarization, and Tauri Minisign updater signatures on `v*` release tags. The production updater public key (key ID `37D6A05F1A2E859B`) is committed, and the production signing secrets (Apple Developer ID certificate, App Store Connect notarization key, and `TAURI_SIGNING_PRIVATE_KEY`) are provisioned in GitHub Actions Secrets. A non-publishing `workflow_dispatch` build verified Developer-ID signing, notarization, stapling, and updater signatures for all five app bundles.
2. **Windows Authenticode & Windows Agent Sandbox:** Windows `.msi`/`-setup.exe` installers remain unsigned until `WINDOWS_CERTIFICATE` secrets are configured (SmartScreen warning expected). On Windows, the agent shell sandbox uses Win32 Job Objects + Restricted Tokens without AppContainer ACLs, so `Auto`/`Allowlist` policies fail-closed to `Ask` (`crates/dc-ai/src/sandbox.rs`).
3. **Manual Pre-GA Acceptance Gates Open:**
   - A continuous 7-day human dogfooding week ("developing Dev Commander with Dev Commander") has not yet been completed (`docs/dogfooding-log.md`).
   - Acoustic screenreader sign-off with macOS VoiceOver and Windows NVDA is open (`prompts/done/022-*.design.md` Section 7).
   - 30-minute memory soak (`node scripts/benchmark-comparison.mjs --soak-minutes=30`) and interactive side-by-side runs against VS Code / Zed / WebStorm on clean profiles remain open (`docs/benchmarks-2026-12.md`).
   - Desktop E2E tests were verified locally on macOS `arm64`; Linux (`ubuntu-latest`) and Windows (`windows-latest`) Desktop E2E run on GitHub Actions CI (`e2e-desktop`).
4. **No VS Code JS/TS Extension Runtime:** By design (`Prompt 027`), Dev Commander runs sandboxed WebAssembly Components (WIT) and open protocols (LSP, DAP, MCP, ACP) rather than a Node.js VS Code extension host. Open VSX VSIX imports load declarative themes/grammars/snippets honestly and report skipped JS/TS code.
5. **No Hosted Cloud Services:** Settings Sync (Git/folder) and Live Share Relay (`dc-collab-relay`) are strictly local/self-hosted with zero telemetry by default (`PRIVACY.md`).
6. **Deferred to Follow-Up Roadmap (`docs/followup-roadmap.md`):** Jupyter Notebooks (`.ipynb`), Clone Repository VCS Accounts dialog (`.prompts/087`), additional SQL drivers (MSSQL/DuckDB/ClickHouse), native CPU sampling profiler, Emacs mode, and further reduction of the 142 legacy allowlisted >1,000-line files.

---

## Monorepo Layout (pnpm Workspaces + Cargo Workspace)

Core features are structured as **25 Tauri-free Rust crates** (**31 total Cargo workspace members** including the 5 Tauri desktop apps and `dc-tauri-bridge`) and **7 reusable Angular 22 packages**:

```text
crates/
  dc-core/          Shared domain types, 24+ themes, security/trust, updater, crash reports, settings sync, workspaces
  dc-cli/           Cross-platform `dc` launcher, `dc mcp` stdio bridge & `dc ext` authoring CLI
  dc-editor-core/   Super-Editor Rust engine (Rope, Tree-sitter, frames, folding, Vim, Bidi/Trojan-Source, spellcheck)
  dc-diff/          File-Compare (Histogram/Myers/Patience) & 3-way merge engine
  dc-git/           Git-Browser engine, Metro graph layout, interactive rebase, worktrees, PR review, Gists
  dc-shell/         Cross-platform PTY shell & AI CLI agent profiles
  dc-lsp/           LSP 3.17 orchestrator (UTF-16, incremental sync, multi-server, auto-install registry)
  dc-sql/           Live SQL Studio engine (SQLite + sqlx PostgreSQL/MySQL, cancellation, EXPLAIN, export)
  dc-docker/        Live Docker Engine, YAML 1.2 Compose & OCI Registry HTTP client
  dc-ai/            Streaming LLM transport (Claude/OpenAI/Gemini/Ollama), Agent-Loop v2, OS sandbox, worktree sessions, context/memory
  dc-mcp/           Reachable IDE MCP Server (Streamable HTTP 2025-11-25) & upgraded MCP Client (OAuth, Resources/Prompts)
  dc-acp/           ACP v1 Host for external agents (Claude Code, Codex, Gemini CLI, `.dc/acp.json`, `dc-fake-acp-agent`)
  dc-debug/         Live DAP 1.60 debugger (TCP/stdio, child sessions, adapter registry, disassembly & hex memory)
  dc-test/          Polyglot streaming test runner (Vitest/Jest/Playwright/Node/Cargo/Nextest/pytest/JUnit/Go) & coverage
  dc-http/          Native reqwest/rustls HTTP/REST/GraphQL client & OpenAPI/GraphQL schema explorer
  dc-ext/           Unified extension manifest, static SHA-256 registry, Open VSX audit, onboarding importers & wasmtime WIT host
  dc-index/         Async SQLite WAL + FTS5 + Tree-sitter background indexer, semantic embeddings, clones & dead code
  dc-devtools/      Live tokio-tungstenite CDP client & SSE live-reload loopback static preview server
  dc-profile/       V8 CPU flamegraph, heap snapshot leak diff, live V8 capture & bounded IDE self-profiler
  dc-remote/        Live OpenSSH config/tunnels, SFTP, Dev Containers, WSL, SHA-256 bootstrap & multiplexed remote client
  dc-remote-server/ Headless `dc-server` binary for remote workspaces over SSH / Dev Containers / WSL
  dc-k8s/           Live Kubernetes (`kubectl`/`helm`) explorer (workloads, masked secrets, logs, port-forward, YAML diff)
  dc-arch/          Precision dependency graph (`toml`, `tsconfig extends`, Rust 2018), Tarjan SCC cycles & Mermaid/SVG export
  dc-collab/        RGA CRDT <-> Rope co-editing, ChaCha20-Poly1305 E2EE, LAN TLS & host-authoritative RBAC
  dc-collab-relay/  Self-hostable zero-knowledge WSS relay server binary for Live Share
packages/
  ui-kit/           @dev-commander/ui-kit (24+ WCAG-AA themes, 141 SVG icons, runtime EN/DE i18n, docking, menus)
  tauri-adapters/   @dev-commander/tauri-adapters (shared desktop IPC adapters & 691 generated Rust->TS IPC types)
  super-editor/     @dev-commander/super-editor
  file-compare/     @dev-commander/file-compare
  git-browser/      @dev-commander/git-browser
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
  benchmarks-2026-12.md    Reproducible benchmark results & competitor comparison template
  dogfooding-log.md        Development/acceptance issue log & 7-day human dogfooding template
  followup-roadmap.md      Prioritized follow-up prompts (`031+`)
  extension-api.md         WASM Component Model (WIT) extension developer guide
  editlicious-analysis.md  Analysis: copy editlicious vs. new Super-Editor
  ui-spec.md               UI & feature inventory derived from .vorlagen/ui/
```

---

## Installation, Signing, Auto-Updater & Privacy

Dev Commander targets cross-platform desktop installers (`v1.5.0`) via **GitHub Releases** together with `SHA256SUMS.txt`, a **CycloneDX 1.5 SBOM**, and version-scoped release notes:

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
| `pnpm test:e2e:desktop` | Build & run real Tauri 2 Desktop E2E suite (20 specs) |
| `node scripts/benchmark-comparison.mjs` | Run reproducible 3-project comparison benchmark (`--soak-minutes=30` optional) |
| `pnpm ipc:check` / `pnpm ipc:types:check` | Verify 100% Rust <-> TS IPC wiring & generated `ts-rs` types |
| `pnpm i18n:check` | Verify EN/DE i18n parity, ICU formatting & template coverage |
| `pnpm perf:gate` | Run Rust editor performance budget & engine conformance gate |
| `pnpm check` | Run all 16 workspace verification gates |

## License

MIT - Marc Kronberg
