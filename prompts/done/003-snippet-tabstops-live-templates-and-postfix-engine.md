# Prompt 003: Snippet-Tabstop-Engine, Live Templates, Emmet im Popup & AST-basierte Postfix-Completion

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/*`, `docs/architecture.md`.
> **Prioritaet:** P1
> **Abhaengigkeiten:** `002`
> **Groesse:** M-L
> **Betroffene Bereiche:** `crates/dc-editor-core`, `crates/dc-ext`, `apps/ide/src-tauri/src/editor_commands.rs`, `packages/super-editor`, `apps/ide/src/app/core/backend/lsp-intelligence.provider.ts`.

---

## 1. Ist-Zustand & konkrete Befunde (Code-Audit)

1. **LSP-Snippets werden gestrippt statt ausgefuehrt:**
   - `LspEditorIntelligenceProvider.provideCompletions` (`apps/ide/src/app/core/backend/lsp-intelligence.provider.ts:132-134`) entfernt alle `${1:foo}`- und `$0`-Platzhalter per Regex!
   - `DefaultEditorIntelligenceProvider` (`packages/super-editor/src/editor-intelligence.models.ts:503`) strippt `$1`, `$2`, `$0` in `BUILTIN_LIVE_TEMPLATES` ebenfalls einfach weg.
   - Ergebnis: Keine Tabstop-Navigation (`Tab` / `Shift+Tab`), keine Auswahl-Choices (`${1|a,b,c|}`), keine gespiegelten Platzhalter (z. B. `const $1 = $1;`) und kein finaler Caret-Sprung auf `$0`.
2. **Hardcoded Mini-Live-Templates & isoliertes Emmet:**
   - Nur 7 hardcoded `BUILTIN_LIVE_TEMPLATES` (`clg`, `afn`, `ngcomp`, `desc`, `rtest`, `rmatch`, `selsql`); importierte VS-Code-Snippets / WebStorm-Live-Templates aus `crates/dc-ext` werden nicht in die Completion-Liste eingespeist.
   - Emmet (`structured_expand_emmet` in `crates/dc-editor-core`) taucht nicht als Live-Vorschlag mit Vorschau im Completion-Popup fuer HTML/CSS/TSX/JSX/Angular-Templates auf.
3. **Regex-/Klammer-Heuristik bei Postfix Completion:**
   - `crates/dc-editor-core/src/postfix.rs` extrahiert den Ausdruck vor `.trigger` ueber einen zeilenbasierten Rueckwaerts-Scanner ohne Tree-sitter-AST (schwach bei komplexen verketteten Ausdruecken, Generics `<T>` und ohne Tabstop-Integration fuer eingefuehrte Variablennamen wie `const $1 = expr;`).

---

## 2. Ziel & Anforderungen

### A. LSP / TextMate Snippet-Parser & Tabstop-Modell (`crates/dc-editor-core/src/snippets.rs`)

1. **Vollstaendiger Parser nach LSP-3.17-Snippet-Grammatik:**
   - Unterstuetzt:
     - Einfache Tabstops: `$0`, `$1`, `$2`, ...
     - Platzhalter mit Default-Text: `${1:name}` (inkl. verschachtelter Platzhalter `${1:foo ${2:bar}}`)
     - Choice-Tabstops: `${1|public,private,protected|}`
     - Gespiegelte Tabstops: mehrfaches Vorkommen derselben Index-Nummer (`$1 ... $1`)
     - Standard-Variablen: `$TM_FILENAME`, `$TM_FILENAME_BASE`, `$TM_DIRECTORY`, `$TM_FILEPATH`, `$TM_CURRENT_LINE`, `$TM_SELECTED_TEXT`, `$CLIPBOARD`, `$CURRENT_YEAR`, `$CURRENT_MONTH`, `$CURRENT_DATE`
     - Escape-Sequenzen (`\$`, `\}`, `\\`) und automatische Einrueckung jeder Snippet-Zeile anhand der aktuellen Zeilen-Indentation (`indent_style`).
   - Output: `ParsedSnippet { expanded_text: String, tabstops: Vec<SnippetTabstopGroup> }`, wobei jede Gruppe den Index (`1, 2, ..., 0`), alle zugehoerigen Ranges (fuer Spiegelung), den Default-Text und optionale `choices: Vec<String>` enthaelt.
2. **Tauri IPC / Editor-Session-Integration:**
   - `editor_expand_snippet(buffer_id, start, end, snippet_body, context)` oder direkte Integration in `EditorSession`, sodass Tabstop-Ranges bei laufenden Edits exakt mitwandern (Range-Tracking im Rope!).

### B. Interaktive Snippet-Session im `SuperEditorComponent` (`packages/super-editor`)

1. **Visualisierung & Steuerung:**
   - Aktiver Tabstop wird markiert (`--ed-snippet-tabstop-active`), verbleibende Tabstops dezent umrahmt (`--ed-snippet-tabstop`, als CSS-Tokens in `@dev-commander/ui-kit` fuer alle 24 Themes definieren).
   - `Tab`: springt zum naechsten Tabstop (`1 -> 2 -> ... -> 0`) und selektiert dessen Text. Beim Erreichen von `$0` wird die Session sauber beendet.
   - `Shift+Tab`: springt zum vorherigen Tabstop.
   - **Gespiegelte Bearbeitung:** Tippen im aktiven Tabstop aktualisiert alle Spiegel-Ranges derselben Tabstop-Gruppe synchron.
   - **Choice-Popup:** Hat der aktive Tabstop `choices`, oeffnet sich automatisch ein kleines Auswahl-Popup an der Tabstop-Position.
   - `Escape` oder Caret-Bewegung ausserhalb der Snippet-Grenzen beendet die Session sofort.
   - Prioritaet der `Tab`-Taste im Editor klar geregelt: (1) Offenes Completion-Popup (Replace-Accept) -> (2) Aktive Snippet-Session (Naechster Tabstop) -> (3) Aktiver Ghost-Text -> (4) Postfix/Emmet-Expansion -> (5) Einruecken.

### C. Live-Template-Registry, Emmet & Tree-sitter Postfix

1. **Zentrale Live-Template-Registry:**
   - Zusammenfuehrung von Builtin-Templates, User-/Workspace-Templates (`<config_dir>/live-templates.json`) und importierten VS-Code-/WebStorm-Templates aus `crates/dc-ext`.
   - Jedes Live-Template liefert im Completion-Popup eine Vorschau des expandierten Codes im Doku-Panel und startet beim Akzeptieren direkt eine echte Snippet-Tabstop-Session.
2. **Emmet im Completion-Popup:**
   - In HTML, Svelte, CSS/SCSS, JSX/TSX sowie injizierten Angular-`@Component({ template: \`...\` })`-Bereichen (via `crates/dc-editor-core/src/postfix.rs` Language Injection) erzeugt `expand_emmet` einen hoch gerankten Completion-Vorschlag (Kind `snippet`, Vorschau des expandierten HTML/CSS im Doku-Panel, Tabstops fuer Attribute & Kinder).
3. **Tree-sitter-Upgrade fuer Postfix Completion (`crates/dc-editor-core/src/postfix.rs`):**
   - Wenn ein Tree-sitter-AST fuer die Sprache vorliegt, werden die exakten Ausdrucksgrenzen ueber den AST-Knoten direkt vor dem Punkt bestimmt (unterstuetzt Member-Chains `a.b(1, 2).c.log`, Generics `vec::<i32>().len().dbg`, Parenthesized Expressions).
   - Postfix-Ergebnisse liefern ab sofort Snippet-Bodies mit echten Tabstops (z. B. `const ${1:value} = expr;$0`, `for (const ${1:item} of expr) {\n  $0\n}`), sodass der Nutzer den Variablennamen direkt uebertippen und mit `Tab` in den Block springen kann.

---

## 3. Verifikation & Akzeptanzkriterien

- **Rust Tests (`crates/dc-editor-core`):**
  - Snippet-Parser: einfache Tabstops, Defaults, verschachtelte Platzhalter, Choices, gespiegelte Tabstops, Variablen, Escapes, Multi-Line-Einrueckung.
  - AST-Postfix: komplexe Ausdruecke (Method-Chains, Call-Args, Generics) in TS/JS und Rust erzeugen exakte `replace_start_col` und Snippet-Tabstops.
- **Frontend Tests (Vitest):**
  - Vollstaendiger Durchlauf einer Snippet-Session: Completion mit `fn($1, $2)$0` akzeptieren -> `$1` tippen -> `Tab` -> `$2` tippen -> `Tab` -> Caret steht exakt auf `$0`, Session beendet.
  - Gespiegelte Tabstops (`const $1 = create($1);`) aktualisieren beide Stellen synchron.
  - Choice-Tabstop (`${1|const,let,var|}`) zeigt Auswahl-Optionen.
  - Emmet (`div.card>h2+p`) erscheint im HTML-Completion-Popup und expandiert mit Tabstop.
- **Gesamt-Gate:** `pnpm check` gruen.
- **Doku:** `docs/architecture.md` und `prompts/README.md` aktualisieren.
