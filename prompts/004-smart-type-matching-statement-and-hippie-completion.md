# Prompt 004: Smart Type-Matching Completion, Statement Completion, Hippie Completion & Path Completion

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/*`, `docs/architecture.md`.
> **Prioritaet:** P1 (WebStorm Power-Completion-Features)
> **Abhaengigkeiten:** `001`, `002`, `003`
> **Groesse:** L
> **Betroffene Bereiche:** `crates/dc-editor-core`, `crates/dc-core`, `apps/ide/src-tauri/src/editor_commands.rs`, `packages/ui-kit`, `packages/super-editor`, `apps/ide`.

---

## 1. Ist-Zustand & Motivation

Die WebStorm-Dokumentation (`auto-completing-code.html`) hebt neben Basic Completion und Postfix drei besonders produktive Vervollstaendigungsarten hervor, die in Dev Commander noch komplett fehlen:

1. **Type-Matching / Smart Completion (`Ctrl+Shift+Space`):** Filtert und priorisiert Symbole, deren Typ zum erwarteten Zieltyp des aktuellen Ausdrucks passt.
2. **Statement Completion (`Cmd+Shift+Enter` auf macOS / `Ctrl+Shift+Enter` auf Win/Linux):** Vervollstaendigt die aktuelle syntaktische Anweisung (schliesst Klammern, fuegt `;` oder `{ \n  | \n}` bzw. `:` ein und positioniert den Caret im Block oder in der neuen Zeile).
3. **Hippie / Cyclic Expand Word Completion (`Alt+/` & `Alt+Shift+/`):** Sprachunabhaengige zyklische Wortvervollstaendigung aus aktuellem Buffer und offenen Tabs (funktioniert auch ohne LSP, in Kommentaren, Strings, YAML, Markdown und grossen Dateien).
4. Zusaetzlich **Import-/Dateipfad-Completion:** Automatisches Vorschlagen relativer Dateien und `tsconfig.json`/`Cargo.toml`-Pfade innerhalb von Import-Strings (`'./...'`, `'../...'`, `'@...'`).

---

## 2. Ziel & Anforderungen

### A. Smart Type-Matching Completion (`Ctrl+Shift+Space`)

1. **Expected-Type-Analyse in Rust (`crates/dc-editor-core/src/expected_type.rs`):**
   - Nutzt den inkrementellen Tree-sitter-AST an der Caret-Position, um den syntaktischen Zielkontext zu bestimmen:
     - **Typisierte Deklaration / Zuweisung:** `const x: Foo = |`, `let x: Foo = |`, `Foo x = |`, `x: Foo = |` -> erwarteter Typ `Foo`.
     - **Return-Statement:** `return |` -> Rueckgabetyp der umschliessenden Funktion/Methode aus AST.
     - **Funktions-/Methodenargument:** `foo(a, |)` -> Signalisiert `CallArgument { arg_index }`, sodass der Provider den exakten Parameter-Typ aus `textDocument/signatureHelp` (`activeParameter`) aufloest.
     - **Boolean-Bedingung:** `if (|)`, `while (|)` -> erwarteter Typ `boolean` / `bool`.
     - **Property-/Struct-Feld-Wert:** `{ field: | }` / `Struct { field: | }` -> Feldname fuer LSP-Typabgleich.
   - **Typ-Kompatibilitaets-Matcher:** Vergleicht den erwarteten Typ (inkl. Unwrapping von `Promise<T>`, `Option<T>`, `Result<T, E>`, `readonly T[]`, Nullable `T | null | undefined`) gegen `detail` / `labelDetails.detail` der LSP-Completion-Items.
   - Setzt `CompletionCandidate.matches_expected_type = true` (das Feld in `CompletionFrecencyScorer` existiert bereits!) und filtert im Smart-Mode (`Ctrl+Shift+Space`) auf typkompatible Treffer (mit klarem Fallback-Hinweis im Popup, falls keine strikten Treffer vorliegen, plus zweites `Ctrl+Shift+Space` fuer verkettete Methoden-Vorschlaege / erweiterte Treffer).
   - Neue Action `code.smartCompletion` in `ActionCatalogService` (`Ctrl+Shift+Space`) + Menueeintrag unter `Code > Code Completion > Type-Matching`.

### B. Complete Current Statement (`Cmd+Shift+Enter` / `Ctrl+Shift+Enter`)

1. **AST-basierte Statement-Engine (`crates/dc-editor-core/src/statement_complete.rs`):**
   - Arbeitet auf dem aktuellen Dokument + Tree-sitter-AST fuer alle unterstuetzten Sprachen (TS/JS, Rust, HTML/CSS/JSON, spaeter nahtlos erweitert fuer Python in `005` und Java in `006`):
     - Schliesst ungeschlossene Strings, `()`, `[]`, `<>` auf der aktuellen Zeile.
     - Bei Kontrollstrukturen (`if`, `else if`, `for`, `while`, `switch`, `match`, `try`, `catch`, `function`, `fn`, `class`, `struct`, `impl`, `trait`): schliesst fehlende `)` und oeffnet `{ \n<indent+1>|\n<indent>}` (in Python: `:\n<indent+1>|`).
     - Bei normalen Expressions / Deklarationen (`const x = foo(1`, `let v = bar()`, `return x`): schliesst Klammern, haengt `;` an (wo sprachspezifisch erforderlich) und springt auf eine korrekt eingerueckte neue Zeile (oder direkt hinter `;`, wenn bereits abgeschlossen).
     - Bei bereits vollstaendigem Statement: fuegt sauber eine neue eingerueckte Zeile darunter ein, ohne die aktuelle Zeile zu zerstoeren.
   - Tauri Command `editor_complete_statement(buffer_id, view_id)` + Action `code.completeStatement` (`Cmd+Shift+Enter` macOS, `Ctrl+Shift+Enter` Win/Linux) in `ActionCatalogService` und `Code`-Menue.

### C. Hippie / Cyclic Expand Word Completion (`Alt+/` & `Alt+Shift+/`)

1. **Zyklische Wort-Engine (`crates/dc-editor-core/src/hippie.rs` + Frontend-Buffer-Pool):**
   - Extrahiert eindeutige Wort-Kandidaten beginnend mit dem aktuellen Praefix vor dem Caret:
     1. Zuerst Woerter im aktuellen Dokument, sortiert nach geringster Zeilen-Distanz zum Caret (oberhalb vor unterhalb bei gleicher Distanz - exakt wie WebStorm/Emacs Hippie Expand).
     2. Danach Woerter aus den uebrigen aktuell geoeffneten Editor-Tabs.
   - Wiederholtes Druecken von `Alt+/` ersetzt den zuletzt eingesetzten Vorschlag direkt inline durch den naechsten Kandidaten (`Alt+Shift+/` rueckwaerts), ohne ein Popup zu erzwingen.
   - Neue Actions `code.hippieCompletion` (`Alt+/`) und `code.hippieCompletionBackward` (`Alt+Shift+/`).

### D. File-Path & Import-Alias Completion

1. **Kontext-Erkennung in String-Literalen:**
   - Erkennt String-Kontexte in `import ... from '...'`, `require('...')`, `export ... from '...'`, `<img src="...">`, CSS `url(...)`, Markdown `[...](...)`, sowie relative Pfade `./` und `../`.
   - Loest Verzeichniseintraege sicher ueber `dc_core::resolve_confined_path` (Workspace-Confinement aus Prompt 046!) auf und beruecksichtigt `tsconfig.json` `paths`-Aliase (z. B. `@dev-commander/...`, `@/...`).
   - Zeigt Dateien und Ordner mit passenden Icons (`file` / `folder`) direkt im Completion-Popup; bei Ordner-Auswahl wird `/` angehaengt und das Popup automatisch fuer die naechste Ebene offen gehalten.

---

## 3. Verifikation & Akzeptanzkriterien

- **Rust Unit-Tests (`crates/dc-editor-core`):**
  - `expected_type`: erkennt Zieltypen fuer Variablen-Annotationen, `return`, Funktionsargumente, `if`-Bedingungen in TS/JS und Rust.
  - `statement_complete`: testet ungeschlossene Aufrufe (`foo(a, b` -> `foo(a, b);`), Kontrollstrukturen (`if (ready` -> `if (ready) {\n  |\n}`), Rust `fn run(x: i32` -> `fn run(x: i32) {\n    |\n}` und bereits abgeschlossene Zeilen.
  - `hippie`: prueft Distanz-Sortierung (naechstes Wort oberhalb zuerst), Zyklus vorwaerts/rueckwaerts und Duplikatfreiheit.
- **Frontend Unit-Tests (Vitest):**
  - `Ctrl+Shift+Space` filtert LSP-Kandidaten anhand des erwarteten Zieltyps (`matches_expected_type`).
  - `Cmd/Ctrl+Shift+Enter` fuehrt `completeStatement` aus und setzt den Caret exakt eingerueckt.
  - `Alt+/` zyklisiert mehrfach durch passende Woerter und `Alt+Shift+/` springt zurueck; ein `Undo` stellt den Ausgangszustand wieder her.
  - Pfad-Completion schlaegt Dateien innerhalb des Workspaces vor und blockiert Path-Traversal (`../../../../etc/passwd`).
  - Konfliktfreiheit aller neuen Keybindings in allen 3 Keymap-Presets (`detect_keymap_conflicts` == 0).
- **Gesamt-Gate:** `pnpm check` gruen.
- **Doku:** `docs/architecture.md` und `prompts/README.md` aktualisieren.
