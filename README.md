# Dev Commander

Cross-platform IDE for software development (modeled after WebStorm / IntelliJ Islands UI), built with **Tauri 2**, **Rust**, **Angular 22 (zoneless)**, **GuiExpert Table**, and a modular Rust-backed **Super-Editor** (starting from `editlicious`'s `ed-core`).

## Implemented Capabilities (Waves 1 - 4)

- **Languages & Intelligence**: Incremental Tree-sitter AST engine (`tree-sitter` grammars for TypeScript/TSX, JavaScript, Rust, SQL, HTML, CSS, JSON, Markdown) + live LSP 3.17 orchestrator (TS/JS/`vtsls`, Angular, Vue, `rust-analyzer`, HTML/CSS/JSON/Tailwind/Svelte, SQL) with semantic tokens, diagnostics (Error Lens), code actions, multi-file rename, and SVG live sanitized split preview
- **Super-Editor**: Rust Rope engine (`dc-editor-core`) streamed over viewport frames (`0.11 ms` on 5M lines), word wrap, horizontal scrolling, mouse/word/line/block selection, multi-cursor, minimap, sticky scroll, folding, inline Git blame/hunks, 9-encoding picker, >16 MB large-file guardrails, cascading WebStorm tab context menus, `Copy Path/Reference...`, `Create Gist...`, and Live Share remote carets
- **Core IDE & Developer Tools**: Complete Git-Browser (push/pull/fetch/clone/reset/rebase/cherry-pick/revert/tags, 3-column commit graph, hunk/line staging, changelists, interactive rebase, GitHub/GitLab PR review), File-Compare (Histogram 2-/3-way diff & merge, `git mergetool`), live DAP 1.60 Debugger (`codelldb`/`js-debug-dap` + Disassembly/Hex Memory + GuiExpert grids), Streaming Test Runner (`vitest`/`jest`/`playwright`/`node --test`/`cargo nextest` + `llvm-cov` + Live Watch), Native `reqwest`/`rustls` HTTP/REST/GraphQL Client, Live SQL Database Studio (PostgreSQL + MySQL via `sqlx` + SQLite), Live Docker & OCI Registry Explorer, and Real VT100/xterm.js PTY Shell (`@xterm/xterm`) with inline Terminal AI (`Cmd+I`)
- **Platform & Pro Modules**: Security Center (Workspace Trust / Restricted Mode, Crash Recovery, Secret Detection, real `pnpm`/`npm`/`cargo audit`, `.env` Manager), Async SQLite WAL + FTS5 + Tree-sitter Background Indexer & Code Analysis (Complexity, Clones, Dead Code), Real Streaming LLM Providers (Claude, OpenAI/Codex, Gemini, Ollama) + MCP Stdio/SSE Runtime + Autonomous Tool-Calling AI Agent, Frontend Web Studio (SSE Live Reload Preview + `tokio-tungstenite` CDP DevTools + OpenAPI/GraphQL Explorer), V8 CPU Flamegraph & Heap Leak Profiler, Open VSX Marketplace & `wasmi` Sandboxed WASM Extension Host, Live Remote SSH/SFTP, Dev Containers & Kubernetes (`kubectl`/`helm`) Explorer, Precision Architecture & Dependency Graph (Tarjan cycles, boundary rules, Mermaid/SVG export), and Persistent WebSocket CRDT Collaboration (Live Share)
- **Standalone Products & `dc` CLI**: Shipped alongside the flagship IDE are 4 standalone desktop apps (`super-editor-app`, `file-compare-app`, `git-browser-app`, `shell-app`) sharing `@dev-commander/tauri-adapters` and `apps/tauri-bridge`, plus the cross-platform `dc` CLI binary (`crates/dc-cli`)
- **Themes & Accessibility**: 24 built-in themes (10 light, 14 dark) with independent IDE Theme & Editor Color Scheme selection, 136 offline SVG icons across 4 icon themes, verified with **0 critical/serious WCAG AA AXE violations across all 24 themes**

## Monorepo Layout (pnpm Workspaces + Cargo Workspace)

Core features are structured as **21 Tauri-free Rust crates** (27 total Cargo workspace members including the 5 Tauri desktop apps and `dc-tauri-bridge`) and **7 reusable Angular packages**:

```text
crates/
  dc-core/          Shared domain types, 24 themes, security/trust, recovery, diagnostics, workspaces, tasks
  dc-cli/           Cross-platform `dc` launcher & extension authoring CLI (`dc ext init|pack`)
  dc-editor-core/   Super-Editor Rust engine (Rope, Tree-sitter AST, frames, folding, semantic tokens, Emmet, SVG)
  dc-diff/          File-Compare (Histogram/Myers/Patience) & 3-way merge engine
  dc-git/           Git-Browser engine, Metro graph layout, interactive rebase, PR review, Gists
  dc-shell/         Cross-platform PTY shell & AI CLI agent profiles
  dc-lsp/           LSP 3.17 orchestrator (10 language servers, trust gate, semantic tokens, rename)
  dc-sql/           Live SQL Studio engine (SQLite + sqlx PostgreSQL/MySQL, cancellation, EXPLAIN, export)
  dc-docker/        Live Docker Engine, YAML 1.2 Compose & OCI Registry HTTP client
  dc-ai/            Live streaming LLM transport (Claude/OpenAI/Gemini/Ollama), MCP runtime & Autonomous Agent
  dc-debug/         Live DAP 1.60 debugger, process picker, disassembly & hex memory
  dc-test/          Streaming test runner (Vitest/Jest/Playwright/Node/Cargo/Nextest), Live Watch & coverage
  dc-http/          Native reqwest/rustls HTTP/REST/GraphQL client & OpenAPI/GraphQL schema explorer
  dc-ext/           Declarative extensions, live Open VSX Marketplace (SHA-256) & wasmi WASM Sandbox host
  dc-index/         Async SQLite WAL + FTS5 + Tree-sitter background indexer, code metrics, clones & dead code
  dc-devtools/      Live tokio-tungstenite CDP client & SSE live-reload loopback static preview server
  dc-profile/       V8 CPU flamegraph, heap snapshot leak diff, live V8 capture & bounded IDE self-profiler
  dc-remote/        Live OpenSSH config/tunnels, SFTP browser & Dev Containers
  dc-k8s/           Live Kubernetes (`kubectl`/`helm`) explorer (workloads, masked secrets, logs, port-forward, YAML diff)
  dc-arch/          Precision dependency graph (`toml`, `tsconfig extends`, Rust 2018), Tarjan SCC cycles & Mermaid/SVG export
  dc-collab/        Idempotent chunked RGA CRDT co-editing & persistent WebSocket Live Share server/client
packages/
  ui-kit/           @dev-commander/ui-kit (24 WCAG-AA themes, 136 SVG icons, docking, cascading menus, command history)
  tauri-adapters/   @dev-commander/tauri-adapters (shared desktop IPC adapters for IDE & standalone apps)
  super-editor/     @dev-commander/super-editor
  file-compare/     @dev-commander/file-compare
  git-browser/      @dev-commander/git-browser
  shell-console/    @dev-commander/shell-console
  ide-workbench/    @dev-commander/ide-workbench (45 granular `@defer` secondary entrypoints)
apps/
  tauri-bridge/     Shared feature-gated Tauri IPC command crate (`dc-tauri-bridge`)
  ide/              Flagship Dev Commander IDE (Angular 22 zoneless + Tauri 2 src-tauri/)
  super-editor-app/ Standalone Super-Editor desktop app
  file-compare-app/ Standalone File-Compare desktop app (`git mergetool` compatible)
  git-browser-app/  Standalone Git-Browser desktop app
  shell-app/        Standalone Shell Console desktop app (`--profile`)
docs/
  architecture.md          Full architecture, IPC contract, ADRs & Wave-4 benchmarks
  editlicious-analysis.md  Analysis: copy editlicious vs. new Super-Editor
  ui-spec.md               UI & feature inventory derived from .vorlagen/ui/
```

## Installation, Signing, Auto-Updater & Privacy

Dev Commander ships cross-platform desktop installers (v`1.0.0`) via **GitHub Releases** together with `SHA256SUMS.txt`, a **CycloneDX 1.5 SBOM**, and version-scoped release notes:

- **macOS (Universal Apple Silicon + Intel `.dmg` / `.app`):** Built with `hardenedRuntime: true` and minimal entitlements (`apps/ide/src-tauri/Entitlements.plist` for IDE & Super-Editor with `wasmtime` Tree-sitter JIT; `apps/ide/src-tauri/Entitlements-minimal.plist` without JIT for File-Compare, Git-Browser, and Shell Console; no `disable-library-validation`). Tagged releases (`v*`) enforce Apple Developer-ID signing, notarization, stapling, and `codesign`/`stapler validate`/`spctl --assess` verification across all `.app` and `.dmg` bundles (fail-closed if secrets are missing or the updater pubkey is a placeholder; unsigned dev builds continue via `workflow_dispatch`). Homebrew Cask manifest prepared in `packaging/homebrew/dev-commander.rb`.
- **Windows (`x64` & `arm64` `.msi` / `-setup.exe`):** winget manifests prepared in `packaging/winget/`. **Signing status (open/optional):** `.github/workflows/release.yml` includes an optional Authenticode signing hook with RFC-3161 timestamping when `WINDOWS_CERTIFICATE` secrets are configured; without those secrets, Windows builds remain unsigned and SmartScreen may warn until a Windows signing certificate is provisioned.
- **Linux (`x64` & `arm64` `.AppImage`, `.deb`, `.rpm`):** Verified via space-safe `SHA256SUMS.txt` and optional detached GPG `.AppImage.asc` signatures. Flatpak (`packaging/linux/io.github.krocon.devcommander.yml`) and AUR (`packaging/linux/PKGBUILD`) manifests are prepared.
- **Signed Auto-Updater:** Powered by `tauri-plugin-updater` + Tauri-free Minisign/Ed25519 verification (`crates/dc-core/src/updater.rs`) hosted on GitHub Releases (`stable` and `beta` channels over HTTPS only). Configurable in **Settings > Updates & Privacy** (and via Command Palette action `release.openUpdateDialog`), lockable in corporate environments via `DC_DISABLE_AUTO_UPDATER=1` or `<app_config_dir>/policy.json`, and guarded so Dev Commander never restarts silently with unsaved editor buffers (Save All with Rust dirty re-check or Hot-Exit recovery snapshot required).
- **Privacy & Scrubbed Crash Reports (`PRIVACY.md`):** Zero usage telemetry by default (`usageTelemetryOptIn = false`, `crashReportingOptIn = false`). Rust panics and WebView errors are strictly scrubbed of home paths, workspace paths, OS usernames, API keys/secrets, and source code before local storage in `<app_config_dir>/crash-reports/` and `<app_config_dir>/logs/dev-commander.log`, with exact redacted JSON preview, **"Export Report as File"** default, and optional opt-in HTTPS submission (no redirects, public-IP SSRF guard). See [`PRIVACY.md`](PRIVACY.md).

## AI Rules & Best Practices

- `AGENTS.md`, `GEMINI.md`, `CLAUDE.md`
- `.agents/rules/angular-22.md` (derived from `https://angular.dev/ai/develop-with-ai`)
- `.agents/rules/rust-guidelines.md` (derived from `https://github.com/Ranrar/rustic-prompt`)
- `.agents/rules/tauri-monorepo.md`
- `.github/instructions/{angular,rust}.instructions.md`

## Commands

| Command | Purpose |
|---|---|
| `pnpm install` | Install monorepo dependencies |
| `pnpm start` | Start Angular 22 dev server (`http://localhost:1460`) |
| `pnpm tauri:dev` | Start Dev Commander desktop app (Tauri 2 + Angular 22) |
| `pnpm build` / `pnpm build:all` | Build flagship IDE / all 5 Angular apps |
| `pnpm test` | Run Vitest unit & Tauri adapter contract tests |
| `pnpm test:e2e` | Run Playwright E2E journeys & full 24-theme WCAG AA AXE audit |
| `pnpm ipc:check` | Verify 100% Rust <-> TypeScript Tauri IPC wiring (0 dead/missing/mock commands) |
| `pnpm lint` | Run ESLint + angular-eslint across all 5 apps |
| `pnpm format` / `pnpm format:check` | Format / check TypeScript, HTML, CSS |
| `pnpm rust:fmt` / `pnpm rust:lint` / `pnpm rust:test` | Rust formatting, Clippy (`-D warnings`), workspace tests (27 crates) |
| `pnpm bench:rust` | Run Release Rust performance benchmarks |
| `pnpm check` | Run complete verification gate (boundaries, IPC, icons, versions, notices, format, lint, test, build:all, Rust) |

## License

MIT - Marc Kronberg
