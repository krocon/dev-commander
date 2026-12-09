# Design-Dokument - Prompt 022: Editor-Barrierefreiheit (Screenreader), Bidi/Tab-Breite und Vim-Modus

> **Status:** Design fertiggestellt, Implementierung startet
> **Abhaengigkeiten geprueft:** `prompts/done/009`..`021` (insbesondere `021` Editor-Performance-Budget: 1 IPC/Taste, 0 Volltext-IPCs, `pnpm perf:gate`) alle vorhanden.
> **Normen & Regeln:** `AGENTS.md` (Regel 6: Keyboard-first & Accessible), `.agents/rules/angular-22.md`, `.agents/rules/rust-guidelines.md`, `.agents/rules/tauri-monorepo.md`.

---

## 1. Ist-Abgleich direkt im Code

Die Befunde aus `prompts/022-editor-barrierefreiheit-bidi-und-vim-modus.md` und `prompts/ANALYSE-2026-12.md` (Abschnitt 3.2) wurden direkt im Code verifiziert:

1. **Screenreader-Unterstuetzung (`packages/super-editor/src/super-editor.component.ts`):**
   - Die Viewports (`#primaryViewport`, Zeile 478-497; `#secondaryViewport`, Zeile 1114) tragen `role="textbox"` ueber rein visuellen `<span>`-Zeilen, waehrend die tatsaechlich fokussierten `<textarea class="se-ime-capture">` (Zeilen 498-520 und 1126-1147) als leere IME-Senken (`el.value = ''` in `onImeInput`, Zeile 8512) betrieben werden. Screenreader (VoiceOver/NVDA) sehen weder Textinhalt noch Caret-/Selektionspositionen.
   - Die einzige Live-Region (`<div class="se-sr-only" role="status" aria-live="polite">`, Zeile 1368) existiert nur, wenn `screenReaderMode()` aktiv ist, und gibt lediglich `<title>, line X, column Y - <diag>` aus. Es fehlen strukturierte Ansagen fuer Completion-Eintraege, Fold-Zustaende, Breakpoints, Git-Hunks und verfuegbare Inline-Vorschlaege / Next-Edit.
   - `supportScreenReaders` in `Settings > Appearance` (`settings.models.ts:32`) existiert bereits und ist an `[screenReaderMode]` gebunden (`app.html:252`), passt aber weder Word Wrap, Minimap, Ghost-Text, Animationen noch ein Textarea-Fenster an und bietet keinen Statusleisten-Schalter und keine automatische Erkennung.
   - Es gibt keinen Befehl gegen die Tab-Falle (`Tab Moves Focus`, `Ctrl+Shift+M`), keinen Accessibility Help Dialog (`Alt+F1`), keine "Read Line" / "Read Diagnostics"-Aktionen und keinen Accessible Diff Navigator (`Alt+F5` / `Shift+Alt+F5`) mit Live-Ansage.
   - Popups (`packages/super-editor/src/editor-overlays.component.ts`): Completion hat bereits `role="listbox"`/`option` + `aria-activedescendant` (Zeile 50-52), aber das fokussierte `<textarea>` verknuepft weder `aria-controls` noch `aria-activedescendant` mit der aktiven Completion-Option; Hover-Card nutzt `role="dialog"` statt `role="tooltip"`/`dialog` mit korrekter Verknuepfung; Signature Help nutzt `role="status"` statt `role="tooltip"` + `aria-live`; Peek Zone (`role="region"`) hat kein `role="dialog"` und kein `aria-activedescendant` auf der Referenz-Listbox.
   - `e2e/a11y.spec.ts` prueft 24 Themes per `@axe-core/playwright` (WCAG AA Kontrast/Struktur), deckt aber die Screenreader-Editor-Semantik nicht ab.

2. **Text-Korrektheit (`crates/dc-editor-core/src/session.rs`, `crates/dc-core/src/editorconfig.rs`, `packages/super-editor/src/{editor-hit-test.ts,editor-render.helper.ts}`):**
   - `grapheme_display_width` (`session.rs:330-334`) verwendet eine fest einprogrammierte Tab-Breite von `4` (`if g == "\t" { 4 }`) statt `self.indent_style.size` / konfigurierbarer `tab_size` mit korrekter Tab-Stop-Berechnung (`tab_size - (col % tab_size)`).
   - `ViewportFrame` traegt zwar `indent_style: IndentStyle { use_tabs, size }`, aber kein explizites `tab_size: u8` fuer Visual-Tab-Stop-Expansion (wenn `tab_width` != `indent_size` in `.editorconfig` oder Settings).
   - `crates/dc-core/src/editorconfig.rs` parst bereits `.editorconfig` (inkl. `indent_style`, `indent_size`, `tab_width`), jedoch:
     - `apps/ide/src-tauri/src/wave2_commands.rs:179` (`core_resolve_editorconfig`) prueft kein Workspace-Confinement (`resolve_confined_path`) und laeuft unbegrenzt ueber den Workspace-Root hinaus.
     - `editor_open_file` wendet `.editorconfig` noch nicht automatisch auf `EditorSession` an, und in Settings existiert noch keine globale konfigurierbare `tabSize` (2, 4, 8, ...).
   - Kein Bidi/RTL-Handling (`unicode-bidi: plaintext`, `dir="auto"`), keine Trojan-Source-Erkennung (`U+202A..U+202E`, `U+2066..U+2069`, `U+200E`, `U+200F`, `U+061C`) und keine Warnungen fuer unsichtbare Zeichen (`U+200B..U+200D`, `U+FEFF`, `U+2060`) oder gemischte kyrillische/griechische Homoglyphen in ASCII-Bezeichnern.
   - `editor-hit-test.ts:98-118` schaetzt Emoji/CJK/Combining-Mark-Breiten pauschal per Codepoint-Range (`1` oder `2`) ohne echte Browser-Font-Metriken (`CanvasRenderingContext2D.measureText` pro Grapheme-Cluster gegen `charWidthPx`). Kombinierende Zeichen (`U+0300..U+036F`, Variation Selectors `U+FE0F`, ZWJ-Sequenzen `👨‍👩‍👧‍👦`) werden dadurch als eigene Spalten gezaehlt, was Caret und Hit-Testing verschiebt.
   - Rechtschreibpruefung ist in `<textarea spellcheck="false">` hart deaktiviert; es gibt keine abschaltbare Tree-sitter-gefilterte Rechtschreibpruefung fuer Kommentare, Strings und Markdown inkl. Benutzer-Woerterbuch und Quick-Fix.

3. **Vim-Modus:**
   - Weder in `crates/dc-editor-core` noch in `packages/super-editor` existiert ein Vim-Modus. `UndoStack` (`crates/dc-editor-core/src/document.rs:407`) koalesziert bislang ueber Wortgrenzen und 750-ms-Zeitfenster (`CoalesceKind`), aber noch ohne explizite benannte Undo-Gruppen-Klammerung (`begin_undo_group` / `end_undo_group`), die fuer Vim (`u` macht komplette Insert-Session oder Operator-Aktion rueckgaengig) benoetigt wird.

---

## 2. Architektur Anforderung A: Screenreader-Unterstuetzung

### 2.1 Synchronisiertes verstecktes `<textarea>` (ohne Performance-Regression aus `021`)

- **Grundprinzip (analog Monaco/VS Code):** Das fokussierte `<textarea class="se-ime-capture">` ist nicht mehr leer, sondern enthaelt synchron einen begrenzten Fensterausschnitt aus dem bereits vorhandenen `ViewportFrame` (0 zusaetzliche IPCs beim Tippen oder Caret-Bewegen!):
  - Standardmodus: `±3` Zeilen um die primaere Caret-Zeile (`windowRadius = 3`, max. 7 Zeilen).
  - Screenreader-optimierter Modus: `±25` Zeilen um die primaere Caret-Zeile (`windowRadius = 25`, max. 51 Zeilen), begrenzt auf die bereits im `ViewportFrame` geladenen Zeilen (`frame.lines`).
  - Bei extrem langen Einzelzeilen (`rawLength > 2048`) wird nur das sichtbare Spaltenfenster um das Caret (`±128` Zeichen) gespiegelt -> konstanter Speicher und `O(1)` DOM-Zeit (garantiert `< 0.2 ms` Overhead, keine Regression der 50-MB-Einzelzeilen- oder 20k-Zeilen-Latenzbudgets aus Prompt `021`).
- **Exakte `selectionStart`/`selectionEnd`-Synchronisation:**
  - Neues reines Hilfsmodul `packages/super-editor/src/editor-a11y.helper.ts` berechnet aus `ViewportFrame` + `windowRadius` einen `ScreenReaderTextareaState { value, selectionStart, selectionEnd, windowStartLine, windowEndLine, activeLineOffset }`.
  - Indizes in `value` sind exakte UTF-16-Offsets (wie DOM `HTMLTextAreaElement.selectionStart/End` es erfordert), umgerechnet ueber `codePointToUtf16Index`.
  - Sowohl Einzel-Caret (`selectionStart === selectionEnd`) als auch Vorwaerts-/Rueckwaerts-Selektionen (inkl. mehrzeiliger Selektionen innerhalb des Fensters) werden exakt abgebildet.
- **Saubere Eingabe-Differenzierung (`onImeInput` / `onCompositionEnd`):**
  - Da `<textarea>.value` nun Kontexttext enthaelt, speichert `SuperEditorComponent` den zuletzt gespiegelten Snapshot (`lastSyncedTextareaState`).
  - Bei `input`-Events wird statt `el.value` die Differenz zwischen `lastSyncedTextareaState` und dem neuen `el.value` (bzw. `inputEv.data` bei `insertText` / `insertReplacementText`) ausgewertet, und im Anschluss wird `<textarea>` deterministisch wieder auf den aktualisierten `ScreenReaderTextareaState` zurueckgesetzt (mit `isSyncingTextarea`-Guard gegen Rekursion).
  - Bei `selectionchange` (z. B. wenn ein Screenreader oder VoiceOver direkt die Textarea-Selektion verschiebt) prueft der Editor, ob sich `selectionStart`/`selectionEnd` ausserhalb einer eigenen Sync-Operation geaendert hat, und uebersetzt das Delta direkt in eine `setCaret`/`setSelection`-Operation.
  - Der aeussere `.se-viewport`-Container erhaelt `role="presentation"` (bzw. visuelle Zeilen tragen `aria-hidden="true"`), sodass Screenreader ausschliesslich das synchronisierte `<textarea role="textbox" aria-multiline="true" aria-roledescription="code editor">` lesen und keine doppelte Ansage entsteht.

### 2.2 Screenreader-optimierter Modus

- **Einstellung & Erkennung:**
  - `AppearanceSettings.screenReaderMode: 'auto' | 'on' | 'off'` (Rueckwaertskompatibel mit dem bestehenden `supportScreenReaders: boolean`: `true` entspricht `'on'`, `'auto'` prueft Heuristiken wie `prefers-reduced-motion: reduce`, `forced-colors: active` und explizite Accessibility-Hinweise; `'on'` erzwingt sofort den optimierten Modus).
  - Expliziter Schalter in **Settings > Appearance** (wie bisher) sowie **Settings > Editor > General (Accessibility)** UND ein klickbarer Pill-Schalter in der **Statusleiste** (`Screen Reader Mode`, `#dc-sr-mode-pill`) + Action-Catalog-Kommando `editor.toggleScreenReaderMode`.
- **Automatische Anpassungen im Screenreader-optimierten Modus:**
  - Erweitert das Textarea-Fenster von `±3` auf `±25` Zeilen.
  - Schaltet Minimap automatisch aus (`effectiveMinimapEnabled = minimapEnabled() && !effectiveScreenReaderMode()`).
  - Schaltet automatisches Word Wrap an (`effectiveWordWrap = wordWrap() || effectiveScreenReaderMode()`).
  - Unterdrueckt visuelle Ghost-Text-Ueberblendungen (`effectiveInlineCompletionVisible` meldet stattdessen via `aria-live`, dass ein Inline-Vorschlag verfuegbar ist, der per `Tab` uebernommen werden kann).
  - Deaktiviert Caret-Blinken und CSS-Animationen (`[data-screen-reader="true"]` setzt `animation: none; transition: none;`).

### 2.3 Strukturierte `aria-live`-Ansagen (debounced)

- Zwei dedizierte, immer im DOM vorhandene Live-Regionen in `<dc-super-editor>` (entsprechend Modern Web Guidance fuer zentrale Live-Regions):
  - `polite` Region (`#se-live-polite`, `role="status"`, `aria-live="polite"`, `aria-atomic="true"`): debounced (~120 ms, ausser bei expliziten Benutzerkommandos wie "Read Line" -> sofort).
  - `assertive` Region (`#se-live-assertive`, `role="alert"`, `aria-live="assertive"`, `aria-atomic="true"`): fuer explizite Fehler-/Diagnose-Kommandos und kritische Hinweise (z. B. Read-Only-Blockade).
- **Angekueendigte Ereignisse (`buildLineContextAnnouncement` in `editor-a11y.helper.ts`):**
  1. **Diagnose an der Caret-Zeile:** Schweregrad + Meldung (z. B. `"Error on line 12: Cannot find name 'foo'"`).
  2. **Aktiver Completion-Eintrag:** Label, Kind, Position (`"1 of 8: map, method"`), und kurze Detail-Signatur.
  3. **Fold-Zustand:** Beim Betreten einer Fold-Header-Zeile oder nach Toggle (`"Fold collapsed on line 5, 14 lines hidden"` / `"Fold expanded on line 5"`).
  4. **Breakpoint auf Zeile:** `"Breakpoint on line 10"` (inkl. Bedingung/Logpoint, falls vorhanden) + Sofortansage beim Toggeln.
  5. **Git-Hunk auf Zeile:** `"Git modified hunk, lines 12 to 15"` / `"Git added hunk"` / `"Git deleted hunk"`.
  6. **Inline-Vorschlag / Next-Edit verfuegbar:** `"Inline suggestion available, press Tab to accept"` / `"Next edit prediction available on line 18, press Tab to jump"`.
  7. **Tab-Focus-Modus & Vim-Moduswechsel:** `"Tab moves focus enabled"` / `"Vim mode: Visual Line"`.

### 2.4 Zugaengliche Alternativen & Tab-Falle vermeiden

1. **Tab-Falle vermeiden (`Tab Moves Focus`):**
   - Action Catalog: `editor.toggleTabFocusMode` (`Ctrl+Shift+M` auf allen Profilen — geprueft: 0 Konflikte!).
   - Signal `tabFocusMode = model<boolean>(false)` auf `SuperEditorComponent` + Statusleisten-Indikator `#dc-tab-focus-pill` (`Tab Moves Focus`, nur prominent hervorgehoben wenn aktiv, klickbar zum Umschalten).
   - Ist `tabFocusMode()` aktiv, fuehrt `Tab` / `Shift+Tab` in `onEditorKeydown` **kein** `event.preventDefault()` aus (sofern kein Completion-Popup oder Snippet-Tabstop offen ist), sodass der native Browser-/WebView-Fokuszyklus den Editor sofort verlaesst.
2. **"Read Line" & "Read Diagnostics"-Kommandos:**
   - Action Catalog: `editor.readCurrentLine` (`Alt+Shift+L` oder Command Palette) und `editor.readLineDiagnostics` (`Alt+Shift+D` / Command Palette) — vorab gegen alle 3 Keymap-Profile konfliktfrei geprueft.
   - Lesen sofort ueber die Live-Region den kompletten Text der aktuellen Zeile (inkl. Zeilennummer, Einrueckung, Breakpoint/Fold/Hunk-Kontext) bzw. alle Diagnosen (inkl. Bidi/Trojan-Source- und Rechtschreibhinweise) der aktuellen Zeile vor.
3. **Accessibility Help Dialog (`Alt+F1`):**
   - Action Catalog: `help.accessibilityHelp` (`Alt+F1` auf allen 3 Profilen — geprueft: 0 Konflikte!).
   - Neue eigenstaendige Komponente `EditorAccessibilityHelpDialogComponent` in `packages/super-editor/src/editor-accessibility-help-dialog.component.ts`, gebaut mit nativem `<dialog>` (`showModal()` per Modern Web Guidance -> automatische Fokus-Einschliessung, `inert` fuer Hintergrund, `Esc`-Schliessen und Fokus-Rueckgabe ohne manuelle Focus-Trap-Bugs).
   - Zeigt strukturiert (Ueberschriften `<h1>`/`<h2>` + `<dl>`/`<table>`): aktuellen Status (Screenreader-Modus, Tab-Moves-Focus, Vim-Modus, Tab-Breite), die wichtigsten Navigations-, Diagnose-, Diff-, Completion- und Vim-Tastenkuerzel sowie direkte Umschalt-Buttons fuer Screenreader-Modus und Tab-Moves-Focus.
4. **Accessible Diff Navigator (`Alt+F5` / `Shift+Alt+F5`):**
   - In **`<dc-file-compare>` (`packages/file-compare/src/file-compare.component.ts`)**:
     - Neue Tastenkuerzel `Alt+F5` (naechste Aenderung) und `Shift+Alt+F5` (vorherige Aenderung) zusaetzlich zu `F7`/`Shift+F7`, sowie ein sichtbarer "Accessible Diff"-Toggle/Steuerblock (`Next Change`, `Prev Change`, `Read Change`) und eine dedizierte Live-Region (`#dc-fc-a11y-live`, `role="status"`, `aria-live="polite"`).
     - Bei jedem Sprung (`announceCurrentDiffChange()`) liest die Live-Region die strukturierte Aenderung vor: `"Change 2 of 5, modified, left line 14: '<old>', right line 14: '<new>'"` (bzw. `"added"` / `"removed"`).
   - In **`<dc-super-editor>`**:
     - `Alt+F5` / `Shift+Alt+F5` (sowie Action Catalog `diff.accessibleNextChange` / `diff.accessiblePrevChange`) navigiert durch die Git-Hunks (`gitHunks()`) der offenen Datei, bewegt das Caret auf den Hunk, oeffnet optional die Inline-Hunk-Vorschau und liest ueber `#se-live-polite` die entfernten und hinzugefuegten Zeilen des Hunks vor!

### 2.5 Popups mit vollstaendigen ARIA-Rollen & `aria-activedescendant`

- **Completion-Popup (`dc-editor-completion-popup`):**
  - Verknuepfung am fokussierten `<textarea>`: `[attr.aria-expanded]="completionOpen()"`, `[attr.aria-controls]="completionOpen() ? 'dc-comp-listbox' : null"`, `[attr.aria-activedescendant]="activeCompletionOptionId()"`.
  - Listbox `#dc-comp-listbox` mit `role="listbox"`, jede Option `[id]="'dc-comp-opt-' + idx"`, `role="option"`, `[attr.aria-selected]`.
- **Hover-Popup (`dc-editor-floating-overlays`):**
  - `role="tooltip"` (wenn rein informativ) bzw. `role="dialog"` mit `aria-label="Symbol documentation"` und `[attr.aria-describedby]`-Referenz, sauber fokussierbar und per `Escape` schliessbar.
- **Signature Help (`dc-editor-floating-overlays`):**
  - `role="tooltip"` mit `id="dc-sig-help-tooltip"` und zugehoeriger `aria-live="polite"`-Ankueendigung des aktiven Parameters.
- **Peek Zone (`dc-editor-peek-zone`):**
  - Container erhaelt `role="dialog"` + `aria-labelledby="dc-peek-title"`, die Referenz-Liste erhaelt `role="listbox"` + `[attr.aria-activedescendant]="'dc-peek-ref-' + selectedIdx()"` und jede Referenz `[id]="'dc-peek-ref-' + idx"`, `role="option"`, Tastaturnavigation (`ArrowUp`/`ArrowDown`/`Enter`/`Escape`).

---

## 3. Architektur Anforderung B: Text-Korrektheit

### 3.1 Konfigurierbare Tab-Breite (Settings + `.editorconfig`, Workspace-confined)

1. **Rust `dc-core` (`crates/dc-core/src/editorconfig.rs`):**
   - Neue Funktion `resolve_editorconfig_confined(workspace_root: Option<&Path>, file_path: &Path) -> DcResult<EditorConfigProps>`:
     - Ist `workspace_root` gesetzt, wird `file_path` ueber `resolve_confined_path(workspace_root, file_path)` validiert (verhindert Path-/Symlink-Escape!).
     - Der Verzeichnisaufstieg fuer `.editorconfig`-Dateien stoppt strikt an `canonical_workspace_root` (niemals Dateien ausserhalb des Workspaces lesen!).
   - `apps/ide/src-tauri/src/wave2_commands.rs` (`core_resolve_editorconfig`) nimmt `state: State<'_, BackendState>`, liest `state.active_workspace_root()` und ruft `resolve_editorconfig_confined` innerhalb von `tokio::task::spawn_blocking` auf (kein neues Caller-`config_dir`!).
2. **Rust `dc-editor-core` (`crates/dc-editor-core/src/session.rs`):**
   - `IndentStyle` behaelt `{ use_tabs: bool, size: u8 }`; `EditorSession` erhaelt zusaetzlich `tab_size: u8` (Default `indent_style.size`, konfigurierbar `1..=16`, Standard-Auswahl `2, 4, 8`) und `ViewportFrame` erhaelt `pub tab_size: u8`.
   - `grapheme_display_width_with_tab(text: &str, start_visual_col: usize, tab_size: usize) -> usize` ersetzt das feste `if g == "\t" { 4 }` durch echte Tab-Stop-Expansion (`let step = tab_size.max(1); step - (col % step)`). Das bisherige `grapheme_display_width(text)` bleibt als Wrapper mit `tab_size = 4` fuer bestehende Aufrufer abwaertskompatibel, waehrend `EditorSession` konsequent `self.effective_tab_size()` nutzt.
   - Neue Methoden auf `EditorSession`:
     - `tab_size(&self) -> u8` / `set_tab_size(&mut self, tab_size: u8)`
     - `apply_editorconfig(&mut self, props: &EditorConfigProps)` (setzt `use_tabs`, `indent_style.size` aus `indent_size` und `tab_size` aus `tab_width` bzw. `indent_size`, sowie optional `line_ending`).
     - `visual_column_at(&self, pos: EditorPosition) -> usize` (1-basierte visuelle Spalte fuer Statusleisten-Anzeige mit Tab-Stop-Expansion!).
   - `editor_open_file` wendet automatisch confined `.editorconfig` (innerhalb `active_workspace_root`) an, bevor das erste Frame geliefert wird!
   - Neuer IPC-Command `editor_set_tab_size(buffer_id, tab_size, window)` (oder integriert ueber `editor_set_indent_style` mit optionalem `tab_size: Option<u8>` — **Entscheidung E1:** `IndentStyle` um `#[serde(default)] pub tab_size: Option<u8>` zu erweitern UND `ViewportFrame.tab_size: u8` auszuliefern vermeidet unnoetige Doppel-Commands, haelt bestehende `editor_set_indent_style`-Aufrufer 100% kompatibel und synchronisiert sowohl `indentSize` als auch `tabSize` atomar!).
3. **Frontend (`packages/super-editor`, `packages/ide-workbench/src/settings`):**
   - Neues Setting `editorGeneral.tabSize: number` (Default `2`, validiert `1..=16`, Quick-Presets `2 / 4 / 8`) und `editorGeneral.insertSpaces: boolean` (Default `true`) + `editorGeneral.detectEditorConfig: boolean` (Default `true`) in Settings > Editor > General.
   - CSS-Property `[style.tab-size]="activeTabSize()"` auf `.se-code` und `.se-wrap-row` + Tab-Zeichen-Rendering + `charColToVisualCol` / `pixelOffsetToColumn` nutzen durchgaengig `frame.tabSize || frame.indentStyle.size`.
   - Statusleiste zeigt `Ln X, Col Y` (mit optionaler visueller Spalte bei Tabs) sowie klickbares `Tab Size: N` / `Spaces: N`.

### 3.2 Bidi/RTL & Trojan-Source / Verwechselbare Zeichen (`crates/dc-editor-core/src/text_safety.rs`)

- **Neues reines Rust-Modul `crates/dc-editor-core/src/text_safety.rs`:**
  - `TextSafetyIssueKind` (`ts_rs::TS`, `camelCase`):
    - `BidiControl` — Trojan-Source Bidi-Steuerzeichen: `U+202A` (LRE), `U+202B` (RLE), `U+202C` (PDF), `U+202D` (LRO), `U+202E` (RLO), `U+2066` (LRI), `U+2067` (RLI), `U+2068` (FSI), `U+2069` (PDI), `U+200E` (LRM), `U+200F` (RLM), `U+061C` (ALM).
    - `InvisibleChar` — Unsichtbare/Zero-Width-Zeichen: `U+200B` (ZWSP), `U+200C` (ZWNJ), `U+200D` (ZWJ ausserhalb gueltiger Emoji-Sequenzen), `U+FEFF` (BOM mitten im Text), `U+2060` (Word Joiner), `U+00AD` (Soft Hyphen).
    - `ConfusableHomoglyph` — Kyrillische (`U+0400..U+04FF`, z. B. `а` `U+0430`, `е` `U+0435`, `о` `U+043E`, `р` `U+0440`, `с` `U+0441`, `х` `U+0445`) oder griechische (`U+0370..U+03FF`, z. B. `ο` `U+03BF`, `α` `U+03B1`) Buchstaben, die **gemischt mit ASCII-Buchstaben innerhalb desselben Bezeichners** vorkommen (Mixed-Script-Confusable-Erkennung nach UTS #39 — reine kyrillische/griechische Woerter in Kommentaren/Strings erzeugen keine Fehlalarme!).
  - `TextSafetyFinding { line_number, start_col, end_col, code_point, label, kind, message }` (`ts_rs::TS`).
  - `line_has_rtl(text: &str) -> bool`: erkennt Arabisch (`U+0600..U+06FF`, `U+0750..U+077F`, `U+08A0..U+08FF`, `U+FB50..U+FDFF`, `U+FE70..U+FEFF`), Hebraeisch (`U+0590..U+05FF`), Syrisch, Thaana, NKo.
  - **Performance-neutral im Viewport-Frame:** `scan_visible_line_safety(line_number, text)` scannt **nur die sichtbaren Zeilen** im `ViewportFrame` (und nur wenn `text` Nicht-ASCII-Bytes enthaelt -> `is_ascii()` Fast-Path kostet **0 ns** auf reinem ASCII-Code wie den Prompt-021-Benchmarks!).
  - `FrameLine` erhaelt `#[serde(default)] pub has_rtl: bool` und `ViewportFrame` erhaelt `#[serde(default, skip_serializing_if = "Vec::is_empty")] pub text_safety_findings: Vec<TextSafetyFinding>`.
- **Frontend-Darstellung & Caret-Bewegung bei Bidi:**
  - Zeilen mit `hasRtl === true` rendern mit `dir="auto"` und `unicode-bidi: plaintext` (`.se-line-rtl`), damit gemischter LTR-Code mit arabischen/hebraeischen String-Literalen oder Kommentaren nach Unicode Bidirectional Algorithm (UAX #9) lesbar dargestellt wird.
  - Fuer jede `TextSafetyFinding` werden:
    1. Eine sichtbare Inline-Badge/Highlight-Markierung (`.se-safety-bidi` / `.se-safety-invisible` / `.se-safety-confusable` via Theme-Tokens `--dc-danger` / `--dc-warning`) mit lesbarem Codepoint-Tag (`[U+202E]`) gerendert,
    2. Eine Gutter-Warnmarkierung gesetzt,
    3. Ein Diagnose-Eintrag fuer Tooltip, Error-Lens und `aria-live`-Ansage bereitgestellt!

### 3.3 Echte Font-Metriken fuer Unicode, Emoji, CJK & Combining Marks

- **Neues Hilfsmodul `packages/super-editor/src/editor-font-metrics.ts`:**
  - `EditorFontMetricsCache`: kapselt einen langlebigen Offscreen-`<canvas>`-2D-Kontext (mit sauberem Fallback auf deterministische Breiten in jsdom/SSR).
  - Segmentiert Text ueber `Intl.Segmenter(undefined, { granularity: 'grapheme' })` (Baseline Widely Available; mit Codepoint-Fallback falls nicht vorhanden), sodass ZWJ-Emojis (`👨‍👩‍👧‍👦`), Flaggen (`🇩🇪`), Skin-Tone-Modifikatoren (`👍🏽`) und Basiszeichen + Combining Marks (`e\u0301`) als **eine einzige visuelle Einheit** gemessen werden.
  - Misst pro Grapheme-Cluster `ctx.measureText(grapheme).width / baseCharWidthPx` und cached das Ergebnis in einer Map `(fontKey -> Map<grapheme, widthInCells>)` (gecappt auf 2.048 Eintraege pro Font, ASCII `0x20..0x7E` immer Fast-Path `1.0`).
  - `measureVisualOffsetCells(lineText, col0, tabSize, metrics)` und `pixelOffsetToColumnWithMetrics(offsetX, lineText, firstCol, charWidthPx, tabSize, metrics)` werden in `editor-hit-test.ts`, `editor-wrap-layout.ts`, `editor-render.helper.ts` und `super-editor.component.ts` fuer Caret-Positionierung, Selektionsrechtecke und Maus-Hit-Testing verwendet.
  - Abweichungen zwischen Rust `unicode-width` (z. B. Emoji `1.x` oder `2.0` vs. Browser-Rendering `2.1` Zellen, oder Combining Marks mit Breite `0`) werden exakt ausgeglichen.

### 3.4 Optionale Rechtschreibpruefung (`crates/dc-editor-core/src/spellcheck.rs`)

- **Tauri-freies Rust-Modul `crates/dc-editor-core/src/spellcheck.rs`:**
  - Abschaltbar (Setting `editorGeneral.spellcheckEnabled: boolean`, Default `false`, damit keine unerwarteten Unterstreichungen im Standard-Coding-Alltag entstehen).
  - **Tree-sitter- / Token-gefiltert:** Prueft ausschliesslich Token mit `TokenKind::Comment` und `TokenKind::String` (sowie normalen Fliesstext in `LanguageId::Markdown` / `PlainText` ausserhalb von Code-Fences und Inline-Code `` `...` ``). Code-Bezeichner (`Identifier`, `Keyword`, `TypeName`, `Function`, `Number`) werden strikt uebersprungen -> **0 Fehlalarme auf Code-Identifiern**!
  - Zerlegt Woerter CamelCase-/snake_case-bewusst, ueberspringt URLs, Pfade, Hex-Literale, Akronyme (`ALL_CAPS`) und kurze Woerter (`< 3` Zeichen).
  - Eingebettetes kompaktes EN+DE+Tech-Basiswoerterbuch (haeufigste englische/deutsche Prosa- & Entwicklerbegriffe) + benutzerdefiniertes Woerterbuch (`user_words: BTreeSet<String>`, persistent unter `<app_config_dir>/spellcheck-dictionary.json`, 0 `config_dir`-Parameter!).
  - Damerau-Levenshtein-Distanz (`<= 2`) liefert bis zu 5 Quick-Fix-Vorschlaege (`suggestions: Vec<String>`) pro Tippfehler (`SpellIssue { line_number, start_col, end_col, word, suggestions }`).
  - Tauri-IPC:
    - `editor_check_spelling(buffer_id, first_line, last_line)` -> `Vec<SpellIssue>` (nur on-demand wenn `spellcheckEnabled` aktiv, niemals im Keystroke-Hot-Path!).
    - `editor_spell_add_word(word)` / `editor_spell_ignore_word(buffer_id, word)` -> persistiert im User-Dictionary bzw. Session-Ignore-Liste.
  - Frontend: rendert `.se-spell-wave` (dotted/wavy info/hint underline via Theme-Token), bietet Quick-Fix im Code-Action-Menue (`Replace with '...'`, `Add '...' to dictionary`, `Ignore '...' in buffer`).

---

## 4. Architektur Anforderung C: Vim-Modus (`crates/dc-editor-core/src/vim.rs`)

### 4.1 Grundprinzip: Zustands- & Ausfuehrungslogik vollstaendig in Rust (`dc-editor-core`)

Damit Multi-Cursor, exakte Undo-Gruppierung (`u` macht eine gesamte Insert-Session oder eine Operator-Aktion rueckgaengig) und `.` (Punkt-Wiederholung inkl. Zaehler und eingefuegtem Text) 100% deterministisch und identisch in Desktop-App, Standalone-Editor und Tests funktionieren, lebt die gesamte Vim-Engine in `crates/dc-editor-core/src/vim.rs` und haengt direkt an `EditorSession`.

### 4.2 Undo-Gruppierung in `Document` / `UndoStack` (`crates/dc-editor-core/src/document.rs`)

- Neue Methoden an `Document` / `UndoStack`:
  - `begin_undo_group(&mut self)`: startet eine explizite zusammengesetzte Undo-Gruppe (z. B. beim Eintritt in Vim Insert-Mode mit `i`/`a`/`o`/`c...` oder vor einer mehrstufigen Operator-Aktion).
  - `end_undo_group(&mut self)`: schliesst die Gruppe; alle waehrend der Gruppe aufgezeichneten `EditTransaction`s werden zu **einer einzigen** `EditTransaction` (mit geordneter Liste von `EditChange`s, korrektem `before_state_id` / `after_state_id` und reversibler Rueckabwicklung in umgekehrter Reihenfolge) zusammengefasst, sodass ein einzelnes `u` sie atomar rueckgaengig macht und `Ctrl+R` sie atomar wiederherstellt!
  - `UndoStack` und `Document::undo`/`redo` unterstuetzen mehrstufige `EditTransaction`s (Rueckwaerts-Anwendung der sequentiellen Changes beim Undo, Vorwaerts-Anwendung beim Redo), waehrend alle bestehenden Nicht-Vim-Tests unveraendert gruen bleiben.

### 4.3 Datenmodell & Funktionsumfang von `crates/dc-editor-core/src/vim.rs`

1. **Modi (`VimMode`, `ts_rs::TS`):**
   - `Normal`, `Insert`, `Visual`, `VisualLine`, `VisualBlock`, `CommandLine`, `Replace` (fuer `R`).
2. **Operatoren (`VimOperator`):**
   - `Delete` (`d`), `Change` (`c`), `Yank` (`y`), `Indent` (`>`), `Outdent` (`<`), `AutoIndent` (`=`), `Lowercase` (`gu`), `Uppercase` (`gU`), `ToggleCase` (`~`, `g~`).
   - Linien-Verdopplung (`dd`, `cc`, `yy`, `>>`, `<<`, `==`, `guu`, `gUU`, `g~~`) sowie Grossbuchstaben-Kurzformen (`D`=`d$`, `C`=`c$`, `Y`=`yy`, `S`=`cc`, `s`=`cl`, `x`=`dl`, `X`=`dh`, `J` join lines, `r<ch>` replace char, `p`/`P` put after/before, `o`/`O` open line, `i`/`I`/`a`/`A` insert variants, `u` undo, `Ctrl+r` redo).
3. **Motions:**
   - Basis: `h`, `j`, `k`, `l`, `ArrowLeft/Down/Up/Right`, `Space`, `Backspace`.
   - Woerter: `w`, `W`, `b`, `B`, `e`, `E`, `ge`, `gE`.
   - Zeile: `0`, `^`, `$`, `_`, `g_`.
   - Dokument & Viewport: `gg`, `G`, `H`, `M`, `L`, `Ctrl+d`, `Ctrl+u`, `Ctrl+f`, `Ctrl+b`.
   - Zeichensuche in Zeile: `f<ch>`, `F<ch>`, `t<ch>`, `T<ch>`, `;` (repeat same dir), `,` (repeat opposite dir).
   - Struktur: `%` (matching bracket), `{` / `}` (previous/next paragraph).
4. **Textobjekte (in Operator-Pending & Visual-Modi):**
   - Woerter & Absaetze: `iw`/`aw`, `iW`/`aW`, `ip`/`ap`.
   - Anfuehrungszeichen: `i"`/`a"`, `i'`/`a'`, `` i`/`a` ``.
   - Klammern/Tags: `i(`/ `a(` / `ib`/`ab`, `i[`/`a[`, `i{`/`a{` / `iB`/`aB`, `i<`/`a<`.
   - **Tree-sitter-Textobjekte (`ts_text_object_range` in `crates/dc-editor-core/src/treesitter.rs`):**
     - `if` / `af`: inner / around Function / Method (`function_declaration`, `function_item`, `method_definition`, `arrow_function`, `function_definition`, `method_declaration`, etc.)
     - `ic` / `ac`: inner / around Class / Struct / Trait / Interface (`class_declaration`, `struct_item`, `impl_item`, `trait_item`, `interface_declaration`, `class_definition`, etc.)
     - `ia` / `aa`: inner / around Parameter / Argument (`formal_parameters`/`parameters`/`arguments` Kind-Knoten inkl. Trennkomma bei `aa`).
5. **Zaehler, Register, Marks, Makros, Punkt-Wiederholung, Suche, Ex-Commands:**
   - **Zaehler:** beliebige praefixierte und Operator-interne Multiplikatoren (`3dd`, `5j`, `2ciw`, `2d3w` -> effektiver Zaehler `count1 * count2`).
   - **Register (`VimRegisterMap`):**
     - Unnamed `"` (Standard), Yank-Register `0`, Black-Hole `_` (verwirft), benannte `a-z` (ueberschreiben) & `A-Z` (anhaengen), System-Clipboard `+`/`*` (Rueckgabe `clipboard_write: Option<String>` fuer Frontend-Sync), Linewise vs. Charwise vs. Blockwise Metadaten (`RegisterKind`).
   - **`.` Punkt-Wiederholung (`LastChange`):** zeichnet letzte mutierende Aktion (Normal-Befehl, Operator+Motion/Textobjekt, Insert-Text, Zaehler, Register) auf und fuehrt sie bei `.` (mit optional ueberschreibendem neuem Zaehler `3.`) erneut aus.
   - **Marks:** `m<a-z>` setzt lokale Buffer-Marke (mit Zeilen-/Spalten-Tracking ueber Edits via `EditMap`), `` `<a-z> `` springt zeichenexakt, `'<a-z>` springt auf das erste Nicht-Leerzeichen der Zeile; als Motions mit Operatoren kombinierbar (`d'a`).
   - **Makros:** `q<a-z>` startet/stoppt Aufnahme in Register `<a-z>` (`q<A-Z>` haengt an), `@<a-z>` spielt ab (mit Zaehler `3@a` und Rekursionsschutz `MAX_MACRO_DEPTH = 16`), `@@` wiederholt letztes Makro.
   - **Suche:** `/` (vorwaerts) & `?` (rueckwaerts) oeffnen Command-Line, `Enter` sucht und springt zum Treffer, `n`/`N` naechster/vorheriger Treffer, `*`/`#` Wort unter Caret vorwaerts/rueckwaerts suchen, `:noh` loescht Search-Highlights.
   - **Visual-Modi:**
     - `v` (Visual charwise), `V` (Visual linewise), `Ctrl+v` (Visual blockwise: rechteckige Block-Selektion ueber Zeilen/Spalten; `I`/`A` fuegt an allen Zeilen des Blocks ein, `d`/`c`/`y`/`>`/`<`/`gu`/`gU`/`~` operieren auf dem Block; `o` tauscht Anchor/Head).
   - **`:` Ex-Kommandos:**
     - `:w` (Save-Intent -> `VimHostAction::Save`), `:q` (`Close`), `:wq` / `:x` (`SaveAndClose`), `:q!` (`ForceClose`), `:<line>` (Go to line), `:s/pat/rep/[g][i]`, `:%s/pat/rep/[g][i]`, `:'<,'>s/pat/rep/[g][i]`, `:noh` / `:nohlsearch`, `:set nu` / `:set nonu` / `:set rnu` / `:set nornu` / `:set wrap` / `:set nowrap` / `:set ts=N` / `:set tabstop=N` / `:set sw=N` / `:set et` / `:set noet`.
6. **Shortcut-Konflikte konfigurierbar:**
   - Settings (`EditorGeneralSettings`):
     - `vimModeEnabled: boolean` (Default `false`)
     - `vimUseCtrlKeys: boolean` (Default `true` — ob `Ctrl+r`, `Ctrl+v`, `Ctrl+d`, `Ctrl+u`, `Ctrl+f`, `Ctrl+b`, `Ctrl+a`, `Ctrl+x` von Vim abgefangen werden)
     - `vimPassthroughKeys: readonly string[]` (z. B. `['Ctrl+c', 'Ctrl+f', 'Ctrl+p']` — explizite Liste von Chords, die auch im Vim-Modus an die IDE durchgereicht werden).
   - Statusleiste (`workbench-status-bar.component.ts` und `<dc-super-editor>` Footer): zeigt aktiven Modus (`-- NORMAL --`, `-- INSERT --`, `-- VISUAL --`, `-- V-LINE --`, `-- V-BLOCK --`), pending Keys / Count (`2d`, `g`), Makro-Aufnahme (`recording @a`), sowie die aktive Command-Line (`:wq`, `/foo`)!

---

## 5. IPC-Vertraege & Verdrahtung

### 5.1 Erweiterte & Neue Rust-Typen (`ts-rs` -> `packages/tauri-adapters/src/generated/ipc-types.ts`)

1. **Erweiterungen bestehender Typen (100% abwaertskompatibel via `#[serde(default)]`):**
   - `IndentStyle`: unveraendert `{ useTabs: boolean, size: number }` + optionales `tabSize?: number` an `editor_set_indent_style`.
   - `FrameLine`: + `hasRtl: boolean`.
   - `ViewportFrame`: + `tabSize: number`, + `textSafetyFindings: TextSafetyFinding[]`, + `vimState?: VimStatusDto | null`.
2. **Neue Typen:**
   - `TextSafetyIssueKind`, `TextSafetyFinding` (`crates/dc-editor-core/src/text_safety.rs`)
   - `SpellIssue` (`crates/dc-editor-core/src/spellcheck.rs`)
   - `VimMode`, `VimKeyInput`, `VimHostAction`, `VimStatusDto`, `VimKeyResponse` (`crates/dc-editor-core/src/vim.rs`)
   - `EditorConfigProps` (`crates/dc-core/src/editorconfig.rs` mit `ts_rs::TS`)

### 5.2 Neue Tauri-Commands (0 `config_dir`-Parameter!)

| Command | Input | Output | Registrierung |
|---|---|---|---|
| `editor_vim_set_enabled` | `bufferId: string, enabled: boolean, window?: FrameWindowArgs` | `ViewportFrame` | `lib.rs`, `command_manifest.rs`, `permissions/{main-ide,detached-editor}.toml`, `dc-tauri-bridge`, `apps/super-editor-app` |
| `editor_vim_key` | `bufferId: string, input: VimKeyInput, window?: FrameWindowArgs` | `VimKeyResponse { frame, handled, status, hostAction?, clipboardWrite?, statusMessage? }` | wie oben |
| `editor_check_spelling` | `bufferId: string, firstLine: usize, lastLine: usize` | `SpellIssue[]` | wie oben |
| `editor_spell_add_word` | `word: string` | `string[]` | wie oben (schreibt in `app_config_dir()/spellcheck-dictionary.json`, kein `config_dir`-Param) |
| `editor_spell_ignore_word` | `bufferId: string, word: string` | `bool` | wie oben |

> **Performance-Garantie (Prompt 021):**
> - Im normalen Schreibmodus (Vim aus): 0 zusaetzliche IPCs! `text_safety_findings` hat einen `is_ascii()`-Fast-Path (0 Allokationen auf ASCII-Code), `tab_size` ist 1 Byte im `ViewportFrame`, `vim_state` ist `None` (`skip_serializing_if`).
> - Im Vim-Modus: genau **1 IPC pro Taste** (`editor_vim_key` liefert direkt das aktualisierte `ViewportFrame` + `VimStatusDto` + `hostAction`).
> - `editor_check_spelling` laeuft ausschliesslich debounced, wenn der Benutzer Rechtschreibpruefung aktiviert hat (Default `false`).

---

## 6. Testplan

### 6.1 Automatisierte Rust-Tests (`crates/dc-editor-core` & `crates/dc-core`)
- **Vim Tabellen-Tests (`crates/dc-editor-core/src/vim.rs`):** **>= 150 echte Kommando -> Ergebnis Faelle** ueber alle Modi (`Normal`, `Insert`, `Visual`, `VisualLine`, `VisualBlock`, `CommandLine`, `Replace`), alle Operatoren (`d`, `c`, `y`, `>`, `<`, `=`, `gu`, `gU`, `~`), alle Motions (`h/j/k/l`, `w/W/b/B/e/E`, `0/^/$`, `gg/G`, `f/F/t/T/;/,`, `%`, `{/}`, `H/M/L`), alle Textobjekte (`iw/aw`, `iW/aW`, `i"/a"`, `i'/a'`, `i\`/a\``, `i(/a(`, `i[/a[`, `i{/a{`, `i</a<`, `ip/ap`, **Tree-sitter `if/af`, `ic/ac`, `ia/aa`**), Zaehler, Register (`"`, `a-z`/`A-Z`, `0`, `_`, `+`), `.`-Repeat, Marks (`m`/`'`/`` ` ``), Makros (`q`/`@`/`@@`), `/` & `?` Suche (`n`/`N`/`*`/`#`), `:`-Kommandos (`:w`, `:q`, `:wq`, `:q!`, `:<line>`, `:s`, `:%s`, `:noh`, `:set ...`) und Undo-Gruppierung (`u` / `Ctrl+r`).
- **Tab-Breite 2 / 4 / 8 (`session.rs` & `editorconfig.rs`):** Visual-Columns, `grapheme_display_width_with_tab`, `apply_editorconfig`, `resolve_editorconfig_confined` (inkl. Symlink- & Traversal-Escape-Tests ausserhalb des Workspaces).
- **Bidi & Trojan Source (`text_safety.rs`):** RTL/LTR-Zeilen (Arabisch, Hebraeisch), Trojan-Source-Steuerzeichen (`U+202E`, `U+2066`, `U+2069`, `U+200F`), Zero-Width (`U+200B`, `U+FEFF`), Mixed-Script-Homoglyphen (`а`/`ο` in ASCII-Identifiern vs. reine kyrillische Kommentare ohne Fehlalarm).
- **Rechtschreibpruefung (`spellcheck.rs`):** Tippfehler in TS/Rust-Kommentaren, Strings und Markdown erkannt mit Quick-Fix-Vorschlaegen; Code-Bezeichner (`camelCaseVar`, `fn_xyz`) ignoriert; User-Dictionary & Session-Ignore.

### 6.2 Automatisierte Frontend-Tests (Vitest)
- `packages/super-editor/src/editor-a11y-bidi-vim.spec.ts` & `apps/ide/src/app/a11y-bidi-vim-prompt022.spec.ts`:
  - Synchronisierter `<textarea>`-Inhalt und exakte `selectionStart`/`selectionEnd` nach Caret-Bewegungen, Selektionen und Screenreader-Mode-Wechsel (`±3` vs. `±25` Zeilen).
  - `aria-live`-Ansagen fuer Diagnose, Completion-Eintrag, Fold-Zustand, Breakpoint, Git-Hunk, Inline-Suggestion / Next-Edit.
  - Screenreader-optimierter Modus (Word Wrap an, Minimap aus, Animationen aus).
  - Tab-Falle-Toggle (`Ctrl+Shift+M` -> `Tab` fuehrt kein `preventDefault()` aus).
  - Accessible Diff Navigator (`Alt+F5` / `Shift+Alt+F5` in `<dc-file-compare>` und `<dc-super-editor>`).
  - "Read Line" / "Read Diagnostics"-Kommandos & Accessibility Help Dialog (`Alt+F1`).
  - Popups ARIA (`aria-activedescendant`, `role="listbox"`/`option`, `role="tooltip"`, `role="dialog"`).
  - Tab-Breite 2 / 4 / 8 in Hit-Test (`pixelOffsetToColumn`) & Rendering (`charColToVisualCol`).
  - Bidi (`dir="auto"` / `.se-line-rtl`) & Trojan-Source-Warnmarkierungen.
  - Emoji-/CJK-/Combining-Mark-Font-Metrik-Abgleich (`EditorFontMetricsCache`).
  - Vim-UI-Integration inkl. Statusanzeige, Pending-Keys, Passthrough-Keys.
  - IPC-Vertragstests (`apps/ide/src/app/ipc-contract-generated.spec.ts`).

### 6.3 Real-Desktop-E2E (`e2e/desktop/a11y-bidi-vim.spec.ts`, echte Tauri-App ohne `SKIP_BUILD`)
1. Synchronisiertes `<textarea>` (Inhalt + exakte `selectionStart`/`selectionEnd` nach Caret-Bewegung) und `aria-live`-Ansage (Diagnose/Zeile) + Accessibility Help Dialog (`Alt+F1`) + `Tab Moves Focus` (`Ctrl+Shift+M`).
2. Tab-Breite 2 / 4 / 8 ueber `.editorconfig` und Settings im echten Desktop-Buffer.
3. Trojan-Source-Datei (`U+202E` + Arabisch/LTR gemischt) zeigt sichtbare Bidi-Warnmarkierung und RTL-Zeilen-Attribut.
4. Echter Vim-Workflow (`i` -> Tippen -> `Esc` -> `ciw` -> Tippen -> `Esc` -> `dd` -> `u` -> `.` -> `:w`) gegen das kompilierte Tauri-Binary mit anschliessender Disk-Pruefung des geschriebenen Dateiinhalts!
5. Alle 22+ bestehenden Desktop-E2E-Tests (insbesondere `editor-performance.spec.ts`) bleiben 100% gruen.

---

## 7. Manuelle Pruefprotokolle fuer Screenreader (Ausstehende Eigentuemer-Abnahme)

> **Ehrlicher Status:** Die folgenden manuellen Screenreader-Pruefprotokolle wurden **nicht** automatisiert ausgefuehrt (da echte Sprachausgabe von VoiceOver / NVDA manuelle akustische Bewertung durch den Eigentuemer erfordert) und stehen als verbindliche manuelle Abnahme-Checkliste bereit.

### 7.1 VoiceOver-Pruefprotokoll (macOS)

**Voraussetzungen:** Gebaute Desktop-App (`Dev Commander.app`), macOS VoiceOver aktiviert (`Cmd+F5`), Beispiel-Workspace (`e2e/fixtures/sample-workspace/`).

| Schritt | Aktion | Erwartete VoiceOver-Ansage / Verhalten | Status |
|---|---|---|---|
| V1 | App starten, `src/index.ts` oeffnen, Fokus in den Editor setzen | VoiceOver meldet `"Code editor input, edit text"` und liest die aktuelle Zeile; bei aktiviertem Screen Reader Mode (`#dc-sr-mode-pill`) sind Minimap aus und Word Wrap an | Offen (Manuelle Abnahme) |
| V2 | `ArrowDown` / `ArrowUp` (zeilenweise), `Option+ArrowRight` (wortweise), `ArrowRight` (zeichenweise), `Shift+Option+ArrowRight` (Selektion) | VoiceOver liest jede Zeile, jedes Wort, jedes Zeichen und die markierte Auswahl exakt synchron zum visuellen Caret vor | Offen (Manuelle Abnahme) |
| V3 | Text tippen (`const x = 1;`), `Backspace`, `Cmd+Z` | Getippte Zeichen werden ausgesprochen; kein doppeltes Vorlesen und kein Fokusverlust | Offen (Manuelle Abnahme) |
| V4 | Auf Zeile mit TypeScript-Fehler navigieren; `Alt+Shift+D` ("Read Diagnostics") druecken | Live-Region kuendigt `"Error on line ..."` an; `Alt+Shift+D` liest volle Diagnosemeldung sofort vor | Offen (Manuelle Abnahme) |
| V5 | `Ctrl+Space` oeffnen, mit `ArrowDown` durch Completion-Eintraege gehen, `Enter` druecken | VoiceOver meldet aktive Option (`aria-activedescendant`) inkl. Position `"1 of N"` und Symbolart; `Enter` fuegt ein und kehrt zum Editor zurueck | Offen (Manuelle Abnahme) |
| V6 | `Ctrl+Shift+M` druecken, dann `Tab` | Ansage `"Tab moves focus enabled"`; `Tab` verlaesst den Editor Richtung naechstes UI-Steuerelement (keine Tab-Falle) | Offen (Manuelle Abnahme) |
| V7 | `Alt+F1` druecken, durch Hilfe lesen, `Escape` druecken | Nativer Modal-Dialog `"Accessibility Help"` oeffnet sich mit Fokus im Dialog; `Escape` schliesst und stellt Fokus im Editor wieder her | Offen (Manuelle Abnahme) |
| V8 | File Compare oeffnen (oder geaenderte Git-Datei im Editor), `Alt+F5` / `Shift+Alt+F5` druecken | Accessible Diff Navigator springt Aenderung fuer Aenderung und liest Typ (`added`/`removed`/`modified`), Zeilennummer und alten/neuen Text vor | Offen (Manuelle Abnahme) |

### 7.2 NVDA-Pruefprotokoll (Windows)

**Voraussetzungen:** Gebaute Windows-Desktop-App (`Dev Commander.exe` / WebView2), NVDA 2024+ im Focus-Modus, Beispiel-Workspace.

| Schritt | Aktion | Erwartete NVDA-Ansage / Verhalten | Status |
|---|---|---|---|
| N1 | App starten, `src/index.ts` oeffnen, Fokus in Editor | NVDA wechselt automatisch in den Fokus-Modus (`role="textbox"` / `<textarea>`), liest aktuelle Zeile | Offen (Manuelle Abnahme) |
| N2 | `ArrowDown` / `ArrowUp`, `Ctrl+ArrowRight`, `ArrowRight`, `Shift+Ctrl+ArrowRight` | Zeilen-, Wort-, Zeichen- und Selektions-Ansagen stimmen exakt mit visuellem Caret ueberein | Offen (Manuelle Abnahme) |
| N3 | Text eingeben, Zeile mit Breakpoint (`F9`), Fold (`Ctrl+Shift+[`) und Git-Hunk ansteuern | NVDA liest getippte Zeichen sowie Live-Region-Ansagen fuer Breakpoint, Fold-Zustand (`collapsed`/`expanded`) und Git-Hunk vor | Offen (Manuelle Abnahme) |
| N4 | Auf Fehlerzeile navigieren; `Ctrl+Space` Completion oeffnen und waehlen | Diagnose wird ueber `aria-live` vorgelesen; Completion-Optionen werden ueber `aria-activedescendant` und Live-Region angekueendigt | Offen (Manuelle Abnahme) |
| N5 | `Ctrl+Shift+M` -> `Tab`, danach `Alt+F1` -> `Esc`, danach Compare-Tab `Alt+F5` / `Shift+Alt+F5` | Fokus verlaesst Editor ohne Tab-Falle; Hilfe-Dialog schliesst mit Fokus-Rueckgabe; Diff-Aenderungen werden einzeln vorgelesen | Offen (Manuelle Abnahme) |
