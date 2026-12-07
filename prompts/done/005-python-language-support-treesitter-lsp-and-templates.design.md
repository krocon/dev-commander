# Design Note 005: Python Language Support - Tree-sitter, `basedpyright`/`pyright`/`ruff` LSP, Virtualenv Discovery & Templates

## Decisions

- **E1 (LanguageId::Python & Tree-sitter Integration):**
  - Add `LanguageId::Python` across Rust (`crates/dc-editor-core`) and TypeScript (`@dev-commander/super-editor`, `@dev-commander/ui-kit`, `@dev-commander/ide-workbench`, `apps/ide`).
  - Detect `.py`, `.pyi`, `.pyw` extensions plus POSIX shebang lines (`#!/usr/bin/env python3`, `#!/usr/bin/python`, etc.) via `LanguageId::from_path_and_content` / `LanguageId::from_shebang`.
  - Integrate MIT-licensed `tree-sitter-python = "0.25"` in workspace `Cargo.toml`, `crates/dc-editor-core/Cargo.toml`, and `crates/dc-index/Cargo.toml`, and record attribution in `THIRD_PARTY_NOTICES.md`.
  - Support full Tree-sitter AST projection (classes, `def`/`async def` functions and methods, `@decorator` spans, top-level constants/variables, import groups, and nested compound blocks), viewport highlighting (including f-string interpolations, triple-quoted strings, decorators, PEP-484 type annotations, and member calls), indentation-aware folding (`class_definition`, `function_definition`, `if_statement`, `for_statement`, `while_statement`, `try_statement`, `with_statement`, `match_statement`, consecutive `#` comments, imports, and multiline docstrings), lexical fallback highlighting with `LexState::PythonTripleDouble` / `LexState::PythonTripleSingle`, and PEP 8 4-space auto-indent on `Enter` after `:`.
  - Register a crisp `python` SVG icon in `packages/ui-kit/src/icons/icon-registry.ts` mapped to `.py`, `.pyi`, `.pyw`.

- **E2 (Workspace Symbol Indexing for Python):**
  - Extend `crates/dc-index/src/ts_symbols.rs` with `tree-sitter-python` walking `class_definition`, `function_definition` (`def` and `async def`), `decorated_definition`, `type_alias_statement`, top-level `assignment` (`const` for ALL_CAPS, `variable` otherwise), and `import_statement` / `import_from_statement`.
  - Extend `crates/dc-index/src/parser.rs` to map `.py`, `.pyi`, `.pyw` to `"python"`.

- **E3 (Python LSP & Cross-Platform Virtualenv Discovery with Workspace Trust):**
  - Add `LspServerKind::Python` (priority: `basedpyright-langserver --stdio` -> `pyright-langserver --stdio` -> `pylsp`) and `LspServerKind::PythonRuff` (`ruff server`) with install hints.
  - Add `crates/dc-lsp/src/python_env.rs` discovering Python interpreters cross-platform (`Scripts/python.exe` on Windows via `#[cfg(windows)]`, `bin/python3`/`bin/python` on Unix) in order: explicit setting -> workspace `.venv`/`venv`/`.env`/`env` -> Poetry/PDM/uv -> `CONDA_PREFIX` -> `pyenv` -> system `PATH`.
  - Enforce **Workspace Trust**: in untrusted workspaces, never execute workspace-local binaries or `.venv/bin/python` (static file/metadata checks only; workspace-local venvs are recorded in `restricted_skipped_local_venvs` and excluded from `selected` and from `ServerDiscoverySource::WorkspaceVenv`).
  - Respond to `workspace/configuration` for `python` / `basedpyright` / `pyright` with `python.pythonPath` (when resolved), `analysis.autoImportCompletions: true`, `analysis.typeCheckingMode: "standard"`, `analysis.useLibraryCodeForTypes: true`, and `inlayHints`.
  - Expose Tauri IPC `lsp_detect_python_env` and wire it cleanly through `TauriLspBackend`, `BrowserLspBackend`, and `LspService`.

- **E4 (Python Postfix & Live Templates):**
  - Add all 14 Python postfix templates (`.print`, `.if`, `.not`, `.for`, `.fori`, `.len`, `.none`, `.notnull`, `.return`, `.var`, `.await`, `.try`, `.with`, `.list`, plus `.isnone` / `.dict` aliases in Rust) in `crates/dc-editor-core/src/postfix.rs` (with Tree-sitter Python AST expression extraction) and `packages/super-editor/src/editor-intelligence.models.ts` / `editor-hit-test.ts`.
  - Add Python live templates (`def`, `adef`, `cls`, `dcls`, `main`, `pytest`, `try`, plus `compre`) in `packages/super-editor/src/live-templates.registry.ts` and Python keyword/builtin fallback completions in `DefaultEditorIntelligenceProvider`.

## IPC Contracts

| Command | Input | Output |
|---|---|---|
| `lsp_detect_python_env` | `workspaceRoot: String, explicitPythonPath?: String, configDir?: String` | `PythonEnvDiscoveryResult` |

## Test Plan

1. **Rust (`crates/dc-editor-core`):**
   - `LanguageId::Python` detection for `.py`, `.pyi`, `.pyw` and shebang (`#!/usr/bin/env python3`).
   - Tree-sitter highlighting, lexical fallback with triple-quoted strings `"""` / `'''`, folding for all Python compound blocks + imports + comments, structure outline, auto-indent after `:`, and all 14 Python postfix templates (including AST chained calls).
2. **Rust (`crates/dc-index`):**
   - Python Tree-sitter symbol indexing for classes, methods, `def`/`async def`, decorated functions, top-level constants/variables, type aliases, and `import`/`from ... import`.
3. **Rust (`crates/dc-lsp`):**
   - `python_env` deterministic discovery tests with `tempfile::TempDir` covering `.venv`, `CONDA_PREFIX`, `pyenv`, `PATH`, explicit setting, and strict Workspace Trust gate (untrusted workspace never selects or executes workspace-local `.venv`).
   - `discovery` tests for `basedpyright-langserver`, `pyright-langserver`, `pylsp`, `ruff server`, and trust-gated `.venv/bin`.
   - Mock LSP test verifying `LspServerKind::Python` `workspace/configuration` responses (`pythonPath`, `autoImportCompletions`, `typeCheckingMode`, `useLibraryCodeForTypes`, `inlayHints`).
4. **Frontend (Vitest):**
   - `apps/ide/src/app/python-language-support.spec.ts`: `.py`/`.pyi`/`.pyw` language detection, `python` icon resolution, all 14 Python postfix templates, Python live templates (`def`, `adef`, `cls`, `dcls`, `main`, `pytest`, `try`), `DefaultEditorIntelligenceProvider` Python keywords/builtins fallback, and `TauriLspBackend` `lsp_detect_python_env` IPC contract.
5. **Full Gate:** `pnpm format && cargo fmt --all && pnpm check` exits 0.
