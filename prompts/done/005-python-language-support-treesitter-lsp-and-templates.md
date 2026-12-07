# Prompt 005: Python Language Support - Tree-sitter, `basedpyright`/`pyright`/`ruff` LSP, Virtualenv-Discovery & Templates

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/*`, `docs/architecture.md`.
> **Prioritaet:** P1 (Volle Sprachunterstuetzung fuer Python)
> **Abhaengigkeiten:** `001`, `002`, `003`
> **Groesse:** L
> **Betroffene Bereiche:** `Cargo.toml`, `crates/dc-editor-core`, `crates/dc-lsp`, `crates/dc-index`, `apps/ide/src-tauri/src/lsp_commands.rs`, `packages/super-editor`, `packages/ide-workbench`, `apps/ide`, `THIRD_PARTY_NOTICES.md`.

---

## 1. Ist-Zustand & konkrete Befunde (Code-Audit)

- `LanguageId` (`crates/dc-editor-core/src/highlight.rs:15-32`) enthaelt **kein** `Python`.
- `crates/dc-editor-core/src/treesitter.rs` integriert keine `tree-sitter-python`-Grammatik.
- `LspServerKind` (`crates/dc-lsp/src/protocol.rs:510-521`) und `discovery.rs` kennen keinen Python-Language-Server (in `packages/ide-workbench/src/extensions/extensions.service.ts:1081` existiert lediglich ein deklarativer Katalog-Eintrag fuer `pyright-langserver`, aber keine echte Engine-Anbindung).
- `crates/dc-index/src/ts_symbols.rs` extrahiert fuer Python keine Tree-sitter-Symbole (obwohl `parser.rs:73` bereits `.py` als `"python"` erkennt).
- Es gibt weder Python-Postfix-Templates noch Python-Live-Templates noch Virtualenv-/Interpreter-Discovery.

---

## 2. Ziel & Anforderungen

### A. Editor Core & Tree-sitter (`crates/dc-editor-core`, `crates/dc-index`)

1. **`LanguageId::Python` hinzufuegen:**
   - Dateiendungen: `.py`, `.pyi`, `.pyw` sowie Shebang-Erkennung (`#!/usr/bin/env python3`).
   - Lexikalischer Fallback-Highlighter (Keywords, Triple-Quoted Strings `"""`/`'''`, f-Strings `f"..."`, Raw-Strings `r"..."`, `#`-Kommentare, Decorators `@...`) fuer Dateien > `MAX_TREESITTER_BYTES`.
   - `tree-sitter-python` (MIT) in `Cargo.toml` + `crates/dc-editor-core/src/treesitter.rs` integrieren:
     - AST-Syntax-Highlighting, Indent-basiertes Code-Folding (`def`, `async def`, `class`, `if`/`elif`/`else`, `for`, `while`, `try`/`except`, `with`), Sticky Scroll, Structure Outline (`SymbolNode` fuer Klassen, Methoden, Funktionen, Decorators), Smart Selection, Bracket-Colorization.
     - Statement Completion (`004` Erweiterung): `if cond` -> `if cond:\n    |`, `def foo(x: int) -> str` -> `def foo(x: int) -> str:\n    |` (4 Spaces Standard-Indent, respektiert `.editorconfig`), kein `;` bei normalen Statements.
     - Expected-Type-Analyse (`004` Erweiterung): erkennt PEP-484 Type Annotations (`x: list[str] = |`, `def f() -> User:` + `return |`, Parameter-Typen).
2. **Workspace-Indexer (`crates/dc-index`):**
   - `tree-sitter-python` in `crates/dc-index/src/ts_symbols.rs` fuer Klassen, Funktionen, Methoden, Typ-Aliase und `import` / `from ... import ...` anbinden -> ermoeglicht Workspace-Symbol-Suche (`Cmd+O` / 2x `Ctrl+Space`).
3. **Lizenz-Hygiene:** `tree-sitter-python` in `THIRD_PARTY_NOTICES.md` eintragen (`pnpm notices:check` gruen).

### B. Python LSP & Virtualenv-Discovery (`crates/dc-lsp` + `apps/ide/src-tauri`)

1. **`LspServerKind::Python` (und optional `LspServerKind::PythonRuff`):**
   - Auto-Discovery-Prioritaet in `crates/dc-lsp/src/discovery.rs`:
     1. Workspace-lokale Virtualenv-Binaries (`.venv/bin`, `venv/bin`, `.venv/Scripts` auf Windows) - **strikt hinter dem `workspace_trusted`-Gate!**
     2. System-`PATH` (inkl. `~/.local/bin`, Homebrew, uv/pipx): `basedpyright-langserver --stdio` (bevorzugt), danach `pyright-langserver --stdio`, danach `pylsp`.
   - Optional parallele Erkennung von `ruff server` (fuer ultraschnelle Lint-Diagnostics & Formatting neben Pyright-Completions), gesteuert ueber `LspOrchestrator` (Multi-Server pro Sprache sauber trennen: Completions/Hover/Definition/SignatureHelp primaer von `Python`, zusaetzliche Diagnostics/CodeActions optional von `PythonRuff`).
2. **Python Interpreter / Virtualenv Auto-Discovery (`crates/dc-lsp/src/python_env.rs`):**
   - Erkennt automatisch `.venv`, `venv`, `env`, `pyproject.toml` (Poetry/uv), `CONDA_PREFIX` und System-`python3`/`python` (Cross-Platform Unix + Windows via `#[cfg]`, keine Shell-Injection!).
   - Antwortet auf `workspace/configuration` fuer `python` / `basedpyright` / `pyright` mit:
     - `python.pythonPath` (erkanntes oder in Settings konfiguriertes Interpreter-Binary, nur bei trusted Workspace fuer lokale `.venv`)
     - `python.analysis.autoImportCompletions = true`
     - `python.analysis.typeCheckingMode = "standard"` (konfigurierbar)
   - `install_hint()`: `"pipx install basedpyright  # or: npm i -g pyright"`.
3. **Tauri IPC & Frontend-Verdrahtung:**
   - `LspServerKind::Python` in `lsp_commands.rs`, `lsp.models.ts`, `lsp.service.ts`, `tauri-domain-backends.ts`, `ide-workbench.controller.ts` (`mapLanguageToLspId`), `EDITOR_LANGUAGE_OPTIONS` (`python`) und Dateibaum-/Tab-Icons (`python` SVG-Icon pruefen/ergaenzen).

### C. Python Postfix & Live Templates

1. **Postfix Templates (`crates/dc-editor-core/src/postfix.rs` + Frontend):**
   - `.print` -> `print(expr)`
   - `.if` -> `if expr:\n    $0`
   - `.not` -> `not expr`
   - `.for` -> `for ${1:item} in expr:\n    $0`
   - `.fori` -> `for ${1:i}, ${2:item} in enumerate(expr):\n    $0`
   - `.len` -> `len(expr)`
   - `.return` -> `return expr`
   - `.await` -> `await expr`
   - `.try` -> `try:\n    expr\nexcept ${1:Exception} as ${2:err}:\n    $0`
   - `.with` -> `with expr as ${1:ctx}:\n    $0`
   - `.isnone` -> `if expr is None:\n    $0`
   - `.notnull` -> `if expr is not None:\n    $0`
   - `.list` -> `list(expr)` / `.dict` -> `dict(expr)`
2. **Live Templates:** `def`, `adef`, `cls`, `dcls` (`@dataclass`), `ifmain`, `pytest`, `compre` (List Comprehension).

---

## 3. Verifikation & Akzeptanzkriterien

- **Rust Unit-Tests:**
  - `tree-sitter-python` Highlighting, Folding, Outline, Smart Selection, Statement Completion (`:` + Indent), Expected-Type-Analyse.
  - `python_env`: deterministische Discovery von `.venv`, `CONDA_PREFIX` und Trust-Gate (untrusted Workspace darf keine lokale `.venv`-Binary ausfuehren!).
  - `dc-lsp`: Mock-LSP-Test fuer `Python` mit `workspace/configuration`-Antwort (`pythonPath`, `autoImportCompletions`), Auto-Import-Completion und Signature Help.
  - Python Postfix Templates (alle 14 Trigger).
- **Frontend Unit-Tests (Vitest):**
  - `.py`-Datei oeffnen -> `LanguageId = 'python'`, LSP-Mapping `'python'`, Python Postfix & Live Templates im Completion-Popup, Tabstops funktionieren.
- **Gesamt-Gate:** `pnpm check` & `pnpm notices:check` & `pnpm icons:check` gruen.
- **Doku:** `docs/architecture.md` und `prompts/README.md` aktualisieren.
