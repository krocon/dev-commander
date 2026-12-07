# Prompt 002: WebStorm Basic Completion UX - Auto-Popup, Frecency-Ranking, `Enter` vs. `Tab` & Korrekte Auto-Imports

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/*`, `docs/architecture.md`.
> **Prioritaet:** P0 (Taeglich spuerbare Kern-UX im Editor)
> **Abhaengigkeiten:** `001`
> **Groesse:** L
> **Betroffene Bereiche:** `crates/dc-editor-core`, `apps/ide/src-tauri/src/editor_commands.rs`, `packages/super-editor`, `apps/ide/src/app/core/backend/lsp-intelligence.provider.ts`.

---

## 1. Ist-Zustand & konkrete Befunde (Code-Audit)

1. **Kein "Auto-Popup as you type":**
   - `SuperEditorComponent.commitTextInput` (`packages/super-editor/src/super-editor.component.ts:6862`) triggert Completion nur bei `.`, `:` und `@` - nicht beim Tippen normaler Identifier (`a-z`, `A-Z`, `_`).
   - Bei geoeffnetem Popup fuehrt Weitertippen oder `Backspace` weder zu Live-Filtering noch zu Re-Query (`isIncomplete`) noch zum sauberen Schliessen bei Nicht-Match.
2. **Hardcoded `slice(0, 40)` ohne Ranking & unverdrahteter `CompletionFrecencyScorer`:**
   - `CompletionFrecencyScorer` in `crates/dc-editor-core/src/semantic.rs:516-650` ist vollstaendig getestet, aber **nirgendwo** in Tauri IPC oder Frontend verdrahtet.
   - `LspEditorIntelligenceProvider` (`lsp-intelligence.provider.ts:127`) schneidet LSP-Ergebnisse roh auf 40 Items ab, ohne `filterText`, CamelCase/Middle-Match oder Nutzungsfrequenz zu beruecksichtigen.
3. **`Enter` und `Tab` verhalten sich identisch (keine WebStorm-Semantik):**
   - `super-editor.component.ts:6204-6209` ruft fuer `Enter` und `Tab` dasselbe `acceptCompletion(chosen)` auf.
   - WebStorm-Erwartung: `Enter` fuegt links vom Caret ein (**Insert**-Modus, `InsertReplaceEdit.insert`), `Tab` ersetzt den vollstaendigen Bezeichner rechts vom Caret (**Replace**-Modus, `InsertReplaceEdit.replace` bzw. Wortende).
4. **Auto-Import-Bug & ignorierte `textEdit`-Ranges:**
   - `lsp-intelligence.provider.ts:136` liest nur `additionalTextEdits[0]?.newText` und `super-editor.component.ts:4685-4690` fuegt es blind bei `{ line: 1, column: 1 }` ein (zerstoert Shebangs, Lizenz-Header, `'use strict'` und sortierte Import-Bloecke; ignoriert alle weiteren `additionalTextEdits` und `item.textEdit`!).
5. **Popup-UI Defizite (`packages/super-editor/src/editor-overlays.component.ts:24-172`):**
   - Kein Match-Highlighting der getippten Zeichen im Label.
   - Kein `labelDetails` (Typ + Modul/Auto-Import-Pfad) und kein `deprecated`-Durchstreichen.
   - Kein `scrollIntoView` bei Tastaturnavigation (`ArrowDown`/`ArrowUp`/`PageDown`/`PageUp`).
   - Doku-Panel nutzt rohes `<pre>` statt sanitisiertem Markdown + Syntax-Bloecken; kein lazy `completionItem/resolve` beim Wechseln der Auswahl.

---

## 2. Ziel & Anforderungen

### A. Frecency- & Ranking-Engine (`crates/dc-editor-core` + Tauri IPC)

1. **`CompletionFrecencyScorer` in `BackendState` persistieren:**
   - Pro Workspace/Sprache lokal (unter `<config_dir>/frecency.json` oder in `dc-core` State, niemals in echte Nutzer-Repos schreiben; Tests mit `tempfile::TempDir`).
   - Duenne Tauri-Commands in `editor_commands.rs`:
     - `editor_rank_completions(language: String, prefix: String, candidates: Vec<CompletionCandidate>) -> DcResult<Vec<ScoredCompletion>>`
     - `editor_record_completion_selection(language: String, symbol: String) -> DcResult<()>`
   - Erweitern von `CompletionFrecencyScorer` um konfigurierbare **Case Sensitivity** (`firstLetter`, `all`, `none`) und Berechnung der **Match-Indizes (`Vec<usize>`)** fuer exaktes Highlighting im Popup (Exact, Prefix, CamelCase-Initialen, snake_case-Grenzen, Substring/Middle-Match).
   - Spiegelung als leichtgewichtiger TS-Fallback im Browser-Modus (`packages/super-editor`), sodass `pnpm start` (Browser) ebenfalls sofortiges `< 16 ms` lokales Filtern & Match-Highlighting liefert.

### B. Auto-Popup-Lifecycle & Keyboard-Steuerung (`packages/super-editor`)

1. **Auto-Popup as you type:**
   - Nach Einfuegen eines Identifier-Zeichens (`/[A-Za-z0-9_$]/` oder Unicode-Buchstaben):
     - Wenn Popup geschlossen: nach konfigurierbarem Auto-Popup-Delay (Default `60 ms`, sofort bei Server-`triggerCharacters` wie `.`, `:`, `::`, `/`, `<`, `@`) `triggerCompletions({ triggerKind })` starten (nicht innerhalb von Kommentaren/Strings, ausser fuer JSDoc `@` oder Pfad-Completion).
     - Wenn Popup bereits offen: sofort clientseitig anhand `filterText ?? label` und aktuellem Wort-Praefix weiterfiltern + neu ranken (`< 16 ms`). Wenn `isIncomplete === true` oder Praefix kuerzer als der initiale Query-Anker wird (z. B. `Backspace`), neuen LSP-Request (`TriggerForIncompleteCompletions`) ausloesen.
     - Wenn kein Item mehr matcht oder Caret die aktuelle Zeile / das Token verlaesst (Leerzeichen, `;`, `,`, Klick, `Escape`), Popup sofort schliessen.
2. **Zweites `Ctrl+Space` (WebStorm Basic Completion Level 2):**
   - Einmaliges `Ctrl+Space`: Standard-Completion (LSP + Postfix + Live Templates).
   - Zweites `Ctrl+Space` bei bereits offenem Popup: Erweitert die Liste um Workspace-Symbole aus `dc-index` (`index_query_symbols`) fuer nicht-importierte Projekt-Klassen/Funktionen/Typen.
3. **`Enter` (Insert) vs. `Tab` (Replace) & Commit-Characters:**
   - `acceptCompletion(item, mode: 'insert' | 'replace')`:
     - `Enter` -> `'insert'`: Nutzt `item.textEdit.insert` (falls `InsertReplaceEdit`), `item.textEdit.range` (falls `TextEdit`), sonst `[wordStartCol .. caretCol]`.
     - `Tab` -> `'replace'`: Nutzt `item.textEdit.replace` (falls `InsertReplaceEdit`), sonst `[wordStartCol .. wordEndCol]` (ersetzt den Rest des Bezeichners rechts vom Caret!).
   - Optionale `commitCharacters` (z. B. `(` oder `.`, wenn in Settings aktiviert): akzeptiert das aktive Item im Insert-Modus und fuegt das Commit-Zeichen direkt dahinter an.
4. **Atomare Anwendung von `textEdit` + `additionalTextEdits` (Auto-Import Fix):**
   - Vor dem Anwenden ggf. `resolveCompletionItem(item)` ausfuehren, falls `item.needsResolve` (z. B. Auto-Import noch nicht aufgeloest) mit kurzem Timeout (`250 ms`), damit `additionalTextEdits` vollstaendig vorliegen.
   - **Alle** `additionalTextEdits` + der Haupt-Edit werden in einem einzigen atomaren Edit-Batch (UTF-16-Spalten sauber in Unicode-Scalar-Spalten konvertiert, von unten-rechts nach oben-links sortiert) auf den Rust-Rope-Buffer angewendet -> ein einziger `Cmd+Z`-Undo-Schritt macht sowohl Completion als auch Auto-Import rueckgaengig!
   - Nach Annahme: `recordCompletionSelection(language, item.label)` fuer Frecency aufrufen.

### C. Popup-UI-Upgrade (`packages/super-editor/src/editor-overlays.component.ts`)

1. **Match-Highlighting & WebStorm-Layout:**
   - Pro Zeile: `<dc-symbol-icon>`, Label mit `<mark class="ov-comp-match">`-Highlighting der gematchten Buchstaben (Token `--dc-accent` / `--ed-match-fg`, kein Hardcoding!), `labelDetails.detail` (Parameter/Typ), rechtsbuendiges `labelDetails.description` / Auto-Import-Modulpfad (muted), `deprecated`-Durchstreichen (`text-decoration: line-through`).
2. **Tastatur- & Scroll-UX:**
   - `ArrowDown`, `ArrowUp`, `PageDown`, `PageUp`, `Home`, `End` mit aktivem `scrollIntoView({ block: 'nearest' })` auf der selektierten Zeile.
   - `Ctrl+Q` / `F1` (bzw. Info-Toggle-Button) schaltet das Doku-Panel ein/aus.
   - Lazy Resolve beim Wechseln von `activeIndex` (debounced `80 ms`): laedt fehlende `documentation` & `detail` via `completionItem/resolve` nach und aktualisiert das Panel flackerfrei.
   - Doku-Panel rendert Markdown sicher ueber `[dcSafeHtml]` / `mountSanitizedHtml` (wie Markdown-Preview, XSS-frei, keine `<script>`/`javascript:`-URLs) statt rohem `<pre>`.

---

## 3. Verifikation & Akzeptanzkriterien

- **Rust Tests:** `CompletionFrecencyScorer` Tests fuer Case-Sensitivity-Modi, Match-Indizes, Persistenz und UTF-16-zu-Scalar Multi-Edit-Anwendung (inkl. Emojis/Umlaute vor Auto-Import).
- **Frontend Unit-Tests (Vitest):**
  - Auto-Popup oeffnet beim Tippen eines Identifiers, filtert live bei weiteren Zeichen, aktualisiert bei `Backspace`, schliesst bei leerem Match / `Escape`.
  - `Enter` laesst rechten Bezeichner-Rest stehen (`foo|Bar` + `foobar` -> `foobarBar`), `Tab` ersetzt ihn (`foo|Bar` + `foobar` -> `foobar`).
  - Auto-Import mit echten `additionalTextEdits` fuegt den Import an Zeile N (z. B. nach bestehenden Imports / Shebang) ein - niemals blind an Zeile 1 Spalte 1 - und ein einzelnes `Undo` macht beides rueckgaengig.
  - Lazy `completionItem/resolve` laedt Dokumentation beim Navigieren mit `ArrowDown`.
  - Frecency befoerdert haeufig gewaehlte Symbole nach oben.
- **Gesamt-Gate:** `pnpm check` gruen; WCAG AA Kontrast fuer Match-Highlighting & Popup in hellen und dunklen Themes geprueft.
- **Doku:** `docs/architecture.md` und `prompts/README.md` aktualisieren.
