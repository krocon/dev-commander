# Code-Completion Roadmap (WebStorm-Paritaet) - Dev Commander

Umsetzungsplan fuer vollwertige, WebStorm-aehnliche Code-Completion in **Dev Commander** ueber die Zielsprachen **TypeScript, JavaScript, Rust, Python und Java** (sowie Web/SQL/Plain-Text).

> Vor dem Start jedes Prompts zuerst `AGENTS.md`, `.agents/rules/*`, `docs/architecture.md` und `.prompts/001-workflow-and-conventions.md` lesen!
> Erledigte Prompts nach Abschluss nach `prompts/done/` verschieben und den Status in dieser Tabelle aktualisieren.

---

## 1. Architekturelle Einordnung: Sprachunabhaengig vs. Sprachabhaengig

Rund **70 %** der Code-Completion-Infrastruktur ist **sprachunabhaengig** (LSP 3.17 Protokoll, synchroner `didChange`-Flush, Auto-Popup, Frecency-Ranking, `Enter` vs. `Tab`, Snippet-Tabstops, Hippie Completion, Inline FIM/AI Ghost Text, Settings).
Rund **30 %** ist **sprachabhaengig** und wird modular pro Sprache ergaenzt:

| Schicht | TypeScript / JavaScript | Rust | Python | Java |
|---|---|---|---|---|
| **Syntax & AST (`dc-editor-core`)** | Vorhanden (`tree-sitter-typescript`, `tree-sitter-javascript`) | Vorhanden (`tree-sitter-rust`) | Neu in `005` (`tree-sitter-python`) | Neu in `006` (`tree-sitter-java`) |
| **LSP Server (`dc-lsp`)** | Vorhanden (`vtsls`, `typescript-language-server`), Tuning in `001` | Vorhanden (`rust-analyzer`), Tuning in `001` | Neu in `005` (`basedpyright` / `pyright-langserver` + optional `ruff`) | Neu in `006` (Eclipse `jdtls` + JDK/Maven/Gradle) |
| **Workspace Index (`dc-index`)** | Vorhanden | Vorhanden | Neu in `005` | Neu in `006` |
| **Postfix Templates** | Vorhanden, AST-Upgrade in `003` | Vorhanden, AST-Upgrade in `003` | Neu in `005` | Neu in `006` |
| **Live Templates** | Basis vorhanden, Ausbau in `003` | Basis vorhanden, Ausbau in `003` | Neu in `005` | Neu in `006` |
| **Statement Completion** | Neu in `004` (Tree-sitter) | Neu in `004` (Tree-sitter) | Neu in `004` + `005` | Neu in `004` + `006` |
| **Type-Matching Smart Completion** | Neu in `004` (sehr stark bei TS, mittel bei JS) | Neu in `004` (sehr stark via `rust-analyzer`) | Neu in `004` + `005` (stark mit Type Hints) | Neu in `004` + `006` (sehr stark via `jdtls`) |
| **Full-Line / Inline AI Ghost Text** | Neu in `007` (sprachagnostisch via FIM) | Neu in `007` (sprachagnostisch via FIM) | Neu in `007` (sprachagnostisch via FIM) | Neu in `007` (sprachagnostisch via FIM) |

---

## 2. Abhaengigkeitsgraph & Reihenfolge

Kritischer Kernpfad: **`001 -> 002 -> 003 -> 004`**.
Nach `003` koennen die Sprachpakete **Python (`005`)** und **Java (`006`)** sowie **Full-Line / AI Inline Completion (`007`)** unabhaengig oder parallel umgesetzt werden. Den Abschluss bildet das Settings- & QA-Gate (**`008`**).

```text
001 (LSP 3.17 Protokoll & Sync-Flush)
 └─> 002 (Auto-Popup, Frecency, Enter/Tab, Auto-Import, Popup-UI)
      └─> 003 (Snippet-Tabstops, Live Templates, Emmet, AST-Postfix)
           ├─> 004 (Smart Type-Matching, Statement Completion, Hippie, Path)
           ├─> 005 (Python: Tree-sitter, basedpyright/pyright/ruff, venv, Templates)
           ├─> 006 (Java: Tree-sitter, Eclipse jdtls, JDK/Maven/Gradle, Templates)
           └─> 007 (Full-Line Offline FIM & Cloud AI Ghost Text + Word/Line Accept)
                └─> 008 (Code-Completion Settings, LSP-Status-UX & E2E/Perf QA-Gate)
```

---

## 3. Prompt-Uebersicht

| Nr. | Prompt | Fokus / Ergebnis | Prio | Braucht | Groesse | Status |
|---|---|---|---|---|---|---|
| 001 | `done/001-lsp-317-completion-protocol-and-sync-flush.md` | Vollstaendiges LSP-3.17-Completion-Modell (`InsertReplaceEdit`, `completionItem/resolve`, `CompletionContext`, `triggerCharacters`, `$/cancelRequest`), synchroner `didChange`-Flush vor Completion (Ende der 250-ms-Race-Condition) & TS/Rust-Server-Config | P0 | - | M-L | Erledigt |
| 002 | `done/002-super-editor-auto-popup-ranking-enter-tab-and-auto-import.md` | Auto-Popup beim Tippen, inkrementelles Filtern, `CompletionFrecencyScorer`-Verdrahtung, WebStorm `Enter` (Insert) vs. `Tab` (Replace), echte `LspRange`-Auto-Imports, Match-Highlighting & Markdown-Doc-Pane | P0 | 001 | L | Erledigt |
| 003 | `done/003-snippet-tabstops-live-templates-and-postfix-engine.md` | Echte LSP-/TextMate-Snippet-Tabstop-Engine (`$1`, `${1:default}`, `${1|a,b|}`, gespiegelte Platzhalter), Live-Template-Registry, Emmet im Popup & Tree-sitter-basierte Postfix-Expansion | P1 | 002 | M-L | Erledigt |
| 004 | `done/004-smart-type-matching-statement-and-hippie-completion.md` | Smart Type-Matching Completion (`Ctrl+Shift+Space`), Complete Current Statement (`Cmd/Ctrl+Shift+Enter`), Hippie / Cyclic Expand Word (`Alt+/`) & Import-/Pfad-Completion | P1 | 001, 002, 003 | L | Erledigt |
| 005 | `done/005-python-language-support-treesitter-lsp-and-templates.md` | `LanguageId::Python`, `tree-sitter-python`, `dc-index` Python-Symbole, `basedpyright`/`pyright`/`ruff` LSP + `.venv`/Poetry/Conda-Discovery, Python Postfix & Live Templates | P1 | 001, 002, 003 | L | Erledigt |
| 006 | `done/006-java-language-support-treesitter-jdtls-and-templates.md` | `LanguageId::Java`, `tree-sitter-java`, `dc-index` Java-Symbole, Eclipse `jdtls` LSP + JDK/Maven/Gradle-Discovery + isoliertes `-data`-Workspace-Caching, Java Postfix & Live Templates | P1 | 001, 002, 003 | L | Erledigt |
| 007 | `done/007-full-line-and-ai-inline-ghost-completion.md` | Offline-First Full-Line FIM Completion (Ollama / LM Studio / `llama.cpp`) & opt-in Cloud-LLM Ghost Text, Prefix-Cache, Cancellation, `Tab` / `Ctrl+Right` (Wort) / `End` (Zeile) Accept | P1 | 002, 003 | L | Erledigt |
| 008 | `done/008-code-completion-settings-diagnostics-and-e2e-qa.md` | Settings-Seiten (`Code Completion`, `Postfix`, `Live Templates`, `Python`/`Java`), LSP-Status-Popover mit Install-Hints & vollst. Unit-/Integration-/E2E-/Latenz-QA-Gate | P1 | 001 - 007 | M-L | Erledigt |
