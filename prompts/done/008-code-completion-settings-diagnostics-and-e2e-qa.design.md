# Prompt 008 Design Note: Code-Completion Settings, LSP Status Popover & E2E/Perf QA-Gate

## 1. Architecture & Data Flow
- **Rust (`crates/dc-core/src/settings.rs`)**: Adds typed `CodeCompletionSettings`, `PythonLanguageSettings`, and `JavaLanguageSettings` with deterministic `sanitized()` bounds clamping (e.g., `auto_popup_delay_ms` `0..=500`, `inline_completion_delay_ms` `50..=1000`, valid enum variants) and atomic JSON persistence tests.
- **Rust Frecency Reset (`apps/ide/src-tauri/src/editor_commands.rs`)**: Exposes `editor_reset_completion_frecency`, clearing `BackendState.frecency` in memory and atomically persisting the empty `frecency.json` in `<config_dir>`. Wired end-to-end through `TauriLspBackend.resetCompletionFrecency` and `LspService.resetCompletionFrecency`.
- **Rust Ranking Benchmark (`crates/dc-editor-core/tests/perf_benchmarks.rs`)**: Adds `measure_completion_ranking_2000_candidates` asserting `< 10 ms` latency in release mode for ranking 2,000 `CompletionCandidate` entries with frecency history and character-index highlighting.
- **Frontend Settings (`packages/ide-workbench/src/settings/`)**:
  - Extends `IdeSettingsDocument` and `SettingsStoreService` with `codeCompletion`, `pythonLanguage`, and `javaLanguage` (zero dead options — every option binds live to `SuperEditorComponent`, `LspEditorIntelligenceProvider`, `AiAssistantService`, and `LspService` via `app.html` and `IdeWorkbenchController`).
  - Adds 5 dedicated Settings pages under `Editor > General > Code Completion`, `Editor > General > Postfix Completion` (using `<dc-data-grid>` GuiExpert Table), `Editor > Live Templates` (full CRUD + `$1`/`$0` preview), `Languages & Frameworks > Python`, and `Languages & Frameworks > Java`.
- **LSP Status Popover (`packages/ide-workbench/src/lsp/lsp-status-popover.component.ts`)**:
  - Triggered directly by clicking the status-bar LSP pill (`workbench-status-bar.component.ts`).
  - Displays honest server states (`Ready`, `Indexing XX%`, `Starting`, `Stopped`, `Not Found`, `Restricted Mode`), detected binaries / Python venv / JDK paths, `Start` / `Restart` / `Show Logs` controls, copyable `install_hint`s for missing servers, and a Restricted Mode banner with a direct `Trust Folder` button.

## 2. Verification Plan
- Rust: `cargo test -p dc-core`, `cargo test -p dc-editor-core`, `pnpm bench:rust` (`measure_completion_ranking_2000_candidates < 10 ms`).
- Frontend Vitest: `apps/ide/src/app/code-completion-settings-and-popover.spec.ts` + `packages/ide-workbench/src/settings/settings-store.service.spec.ts`.
- Playwright E2E + AXE: `e2e/code-completion.spec.ts` across light, dark, and high-contrast themes.
- Full Gate: `pnpm check` (`boundaries`, `ipc`, `icons`, `version`, `notices`, `format`, `lint`, `test`, `build:all`, `rust:fmt`, `rust:lint`, `rust:test`) + `pnpm test:e2e`.
