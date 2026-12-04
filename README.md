# Dev Commander

Cross-platform IDE for software development (modeled after WebStorm / IntelliJ Islands UI), built with **Tauri 2**, **Rust**, **Angular 22 (zoneless)**, **GuiExpert Table**, and a modular Rust-backed **Super-Editor** (starting from `editlicious`'s `ed-core`).

## Implemented Capabilities (Waves 1 - 3)

- **Languages**: JavaScript, TypeScript, Rust, SQL, HTML, CSS/SCSS/Tailwind, Svelte, JSON, XML, Markdown, SVG (with live sanitized split preview)
- **Super-Editor**: Rope engine (`dc-editor-core`), mouse/word/line/block selection, multi-cursor, minimap, sticky scroll, folding, inline Git blame/hunks, Error Lens diagnostics, read-only & 9-encoding picker, large-file guardrails, cascading WebStorm tab context menus, `Copy Path/Reference...`, `Create Gist...`, and Live Share remote carets
- **Core IDE & Developer Tools**: Git-Browser (3-column commit graph, staging, changelists, interactive rebase, PR review), File-Compare (2-/3-way diff & merge), DAP Debugger (Node/TS/Rust + Disassembly/Hex Memory), Test Explorer & Live Unit Testing, HTTP/REST/GraphQL Client, Docker & Registry Explorer, SQL Database Studio, Multi-Tab PTY Shell with inline Terminal AI (`Cmd+I`)
- **Wave-3 Platform**: Security Center (Workspace Trust / Restricted Mode, Crash Recovery, Secret Detection, Audit, `.env` Manager), SQLite WAL + FTS5 Background Indexer & Code Analysis (Complexity, Clones, Dead Code), Autonomous AI Agent & Codebase Q&A, Frontend Web Studio (Live Preview + CDP DevTools + OpenAPI/GraphQL Explorer), CPU Flamegraph & Heap Leak Profiler, Open VSX Plugin Marketplace & Sandboxed WASM Extension Host, Remote SSH/SFTP, Dev Containers & Kubernetes Explorer, Architecture & Dependency Graph (Tarjan cycles, boundary rules, Mermaid/SVG export), and CRDT Real-Time Collaboration (Live Share)
- **Themes & Icons**: 24 built-in WCAG-AA themes with independent IDE Theme & Editor Color Scheme selection, 136 offline SVG icons across 4 icon themes, OS sync, Compact Mode, and Zen/Presentation/Screencast modes

## Monorepo Layout (pnpm Workspaces + Cargo Workspace)

Core features are structured as 20 Tauri-free Rust crates and 6 reusable Angular packages so flagship capabilities also ship as standalone apps (**Super-Editor**, **File-Compare**, **Git-Browser**, **Shell-Console**):

```text
crates/
  dc-core/          Shared domain types, 24 themes, security/trust, recovery, diagnostics, workspaces, tasks
  dc-editor-core/   Super-Editor Rust engine (Rope, frames, folding, semantic tokens, Emmet, SVG)
  dc-diff/          File-Compare & 3-way merge engine
  dc-git/           Git-Browser engine, Metro graph layout, interactive rebase, Gists
  dc-shell/         Cross-platform PTY shell & AI CLI agent profiles
  dc-lsp/           LSP client (TS/JS, Rust, Web/Svelte/Tailwind, semantic tokens)
  dc-sql/           SQL Studio engine (introspection, execution, export)
  dc-docker/        Docker Engine, Compose & Registry Explorer
  dc-ai/            AI providers, Autonomous Agent loop, code review, terminal AI, MCP
  dc-debug/         DAP debugger, process picker, disassembly & hex memory
  dc-test/          Test runner, Live Unit Testing & coverage parser
  dc-http/          HTTP/REST/GraphQL client & OpenAPI/GraphQL schema explorer
  dc-ext/           Declarative extensions, Open VSX Marketplace (SHA-256) & WASM Sandbox host
  dc-index/         SQLite WAL + FTS5 background indexer, code metrics, clones & dead code
  dc-devtools/      Chrome DevTools Protocol (CDP) session engine & loopback static preview server
  dc-profile/       V8 CPU flamegraph, heap snapshot leak diff & IDE self-profiler
  dc-remote/        SSH config/tunnels, SFTP browser & Dev Containers
  dc-k8s/           Kubernetes explorer (workloads, masked secrets, Helm, live YAML diff)
  dc-arch/          Dependency graph, Tarjan SCC cycles, coupling metrics, rules & Mermaid/SVG export
  dc-collab/        Pure-Rust RGA text CRDT co-editing, host approval, roles & follow mode
packages/
  ui-kit/           @dev-commander/ui-kit (24 themes, 136 SVG icons, docking, cascading menus, command history)
  super-editor/     @dev-commander/super-editor
  file-compare/     @dev-commander/file-compare
  git-browser/      @dev-commander/git-browser
  shell-console/    @dev-commander/shell-console
  ide-workbench/    @dev-commander/ide-workbench
apps/
  ide/              Flagship Dev Commander IDE (Angular 22 zoneless + Tauri 2 src-tauri/)
  super-editor-app/ Standalone Super-Editor app
  file-compare-app/ Standalone File-Compare app
  git-browser-app/  Standalone Git-Browser app
  shell-app/        Standalone Shell Console app
docs/
  architecture.md          Full architecture, IPC contract, ADRs & benchmarks
  editlicious-analysis.md  Analysis: copy editlicious vs. new Super-Editor
  ui-spec.md               UI & feature inventory derived from .vorlagen/ui/
```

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
| `pnpm build` | Build production frontend |
| `pnpm test` | Run Vitest unit tests |
| `pnpm lint` | Run ESLint + angular-eslint |
| `pnpm format` / `pnpm format:check` | Format / check TypeScript, HTML, CSS |
| `pnpm rust:fmt` / `pnpm rust:lint` / `pnpm rust:test` | Rust formatting, Clippy (`-D warnings`), workspace tests |
| `pnpm check` | Run complete verification gate (frontend + Rust) |

## License

MIT - Marc Kronberg
