# Prompt 036: Compare with Clipboard Teil 1 - Selektion oder ganze Datei, ehrlicher Clipboard-Read & eigener Diff-Dialog

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/angular-22.md`, `.agents/rules/rust-guidelines.md`, `.agents/rules/tauri-monorepo.md`, `docs/architecture.md`, `docs/ui-spec.md`, `prompts/AUFTRAG.md`.
> **Prioritaet:** P1 (der Eintrag existiert bereits, tut aber nicht, was sein Name verspricht)
> **Abhaengigkeiten:** Keine harten (`009` - `030` liegen in `prompts/done/`). Unabhaengig von `031` - `035` umsetzbar; **nicht parallel zu `031` im selben Worktree** (gemeinsame Dateien: `editor-context-menus.helper.ts`, `editor-menus-tabs.service.ts`, `workbench-git.service.ts`) und nicht parallel zu `033`/`034` (gemeinsam: `menu.rs`, i18n-Kataloge, `action-catalog.service.ts`).
> **Groesse:** M
> **Nachfolger:** `037` (Aenderungen in den Editor uebernehmen, Aktualitaet, Jump to Source)
> **Betroffene Bereiche:** `crates/dc-editor-core`, `apps/tauri-bridge`, `apps/ide/src-tauri` (inkl. `menu.rs`, Permissions), `apps/super-editor-app`, `packages/tauri-adapters`, `packages/super-editor`, `packages/file-compare`, `packages/ui-kit` (Action-Katalog, i18n), `apps/ide`, `e2e/desktop`.

---

## 0. Vorlagen

### 0.1 WebStorm: `Compare with Clipboard`

Falls lokal vorhanden: `.vorlagen/ui/img_compare_with_clipboard_menu.png` (Editor-Kontextmenue mit Selektion) und `.vorlagen/ui/img_compare_with_clipboard_dialog.png` (Ergebnisfenster). Der Ordner ist nicht versioniert und fehlt in frischen Worktrees - dann gilt diese Beschreibung.

Ablauf in der Vorlage: Im Editor sind die Zeilen 552 - 581 von `index.html` selektiert. Rechtsklick -> `Compare with Clipboard` oeffnet ein eigenes Fenster:

```text
+----------------------------------------------------------------------------------------------+
| Clipboard vs index.html                                                                      |
+----------------------------------------------------------------------------------------------+
| [^] [v] | [Jump to Source] | [Collapse unchanged *] [Sync scroll]      1 difference [||][=] [*]|
+----------------------------------------------------------------------------------------------+
| From clipboard                              | Selection from index.html (/.../public/products)|
+---------------------------------------------+------------------------------------------------+
| ~~~~~~~~~~ (8 unveraenderte Zeilen eingeklappt) ~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~ |
|     <div><dt>Frameworks</dt>...          9  | 560      <div><dt>Frameworks</dt>...            |
|     <div><dt>Installation</dt>...       10  | 561      <div><dt>Installation</dt>...          |
|     <div><dt>Barrierefreiheit</dt>...   11  | 562      <div><dt>Barrierefreiheit</dt>...      |
|   </dl>                                 12  | 563    </dl>                                    |
|##  <div class="actions">            >> 13 ##| 564 <<   <div class="videos">                   |
|##    <a class="btn-primary" ...        14 ##| 565        <span class="videos-label">...       |
|##    <a class="btn-secondary" ...      15 ##| 566        <a class="vid" ...                   |
|##  </div>                              16 ##| 567        <a class="vid" ...                   |
|   <div class="videos">                  17  | 568        ...                                  |
|   ...                                       | ...                                             |
+----------------------------------------------------------------------------------------------+
```

Elemente der Vorlage und ihre Zuordnung:

| Vorlage | Dieser Prompt (`036`) | Prompt `037` |
|---|---|---|
| Kontextmenue-Eintrag `Compare with Clipboard` mit Icon | Ja (existiert, wird korrigiert) | - |
| Mit Selektion: **nur die Selektion** wird verglichen; ohne Selektion die ganze Datei | Ja (Kern dieses Prompts) | - |
| Fenstertitel `Clipboard vs <Datei>` | Ja, als Dialogtitel | - |
| Seitenkoepfe `From clipboard` (links) und `Selection from <Datei> (<Ordner>)` (rechts) | Ja; Zwischenablage **links**, Editor **rechts** | - |
| Zeilennummern rechts = echte Zeilennummern der Datei (`560` ...), links ab `1` | Ja | - |
| Vorherige/Naechste Abweichung, `N difference(s)` | Ja (vorhanden in `dc-file-compare`) | - |
| Unveraenderte Bereiche eingeklappt (Standard an) | Ja | - |
| Umschalter Side-by-Side / Unified | Ja (vorhanden) | - |
| Eigenes Fenster | Als Dialog in der App (siehe 2.D); echtes OS-Fenster nicht | - |
| `>>` / `<<` Uebernahme am Mittelsteg, editierbare Editor-Seite | Nein (beide Seiten schreibgeschuetzt) | Ja |
| `Jump to Source` (Stift), Sync-Scroll-Schalter | Nein | Ja |
| Zahnrad (Whitespace, Hervorhebung) | Nur was die eingebettete Toolbar heute schon kann | Abgleich |
| Strukturpfad ueber dem eingeklappten Bereich (`section#... > div...`), sprachgenaues Syntax-Highlighting | Nein (siehe Abschnitt 3) | Nein |

### 0.2 Schwesterprojekt `files-and-folders-tauri` (nur lesen, nichts kopieren ohne Pruefung)

Pfad lokal: `/Users/marckronberg/dev.nosync/files-and-folders-tauri` (falls nicht vorhanden: ueberspringen, die Regeln unten gelten trotzdem). Dort ist "Dateien vergleichen" umgesetzt: `prompts/done/037-dateien-vergleichen.md` + `.design.md`, `src-tauri/src/diff.rs`, `src/app/features/diff/{diff.store.ts,diff-dialog.ts,compare-files-logic.ts}`.

Uebernommen werden **Muster**, nicht der Code (Dev Commander hat mit `crates/dc-diff` und `packages/file-compare` die staerkere Engine):

| Muster dort | Fundstelle | Verwendung hier |
|---|---|---|
| "Was wird verglichen?" als reine Funktion mit benannten Problemfaellen | `compare-files-logic.ts` (`pickFiles`) | 2.A: reine Funktion fuer Selektion/ganze Datei |
| Harte Groessengrenze mit klarer Meldung statt Einfrieren (`MAX_TEXT_BYTES` 16 MiB, Diff-Deadline) | `diff.rs:16-25` | 2.F |
| Infozeile je Seite (Groesse, Zeilenende LF/CRLF/gemischt) | `diff.rs` (`split_lines`), `diff-dialog.ts` (`sideText`) | 2.D.4 |
| Veraltete Antworten per Sequenzzaehler verwerfen | `diff.store.ts` (`seq`) | 2.D.7 |
| Status als Live-Region: "N Unterschiede - Unterschied i von N", eigener Text fuer "gleich" | `diff-dialog.ts` (`summary`) | 2.D.5 |
| Text nie als HTML rendern | Design `E5` | gilt unveraendert |

Nicht uebernommen: Crate `similar`, `PreviewGrid`, Binaer-/Hex-Vergleich, externes Diff-Programm.

---

## 1. Ist-Zustand & Lueckenanalyse (zuerst im Code verifizieren)

1. **Der Eintrag vergleicht nie die Selektion.**
   - `packages/super-editor/src/editor-context-menus.helper.ts:603-609`: Eintrag `ed.compareClip`, Label `Compare with Clipboard` hartkodiert englisch, immer aktiv; Callback `compareWithClipboard` ist Pflichtfeld (`:47`).
   - `packages/super-editor/src/editor/editor-menus-tabs.service.ts:356-366`: liest `clipboard.readText()` und `buffersSvc.getActiveBufferText()` (**kompletter Buffer** per IPC, `editor-buffers.service.ts:254-258`) und emittiert `{ title, left: <ganzer Buffer>, right: <Zwischenablage> }`. Die Selektion ist an derselben Stelle bekannt (`hasSelection`, `:315`, aus `getActiveSelectionLineRange()` `:210`), wird aber nicht benutzt. Kein `.catch`: schlaegt `getBufferText` fehl, passiert sichtbar nichts.
2. **Seiten und Beschriftung weichen von der Vorlage ab.** `apps/ide/src/app/workbench/services/workbench-git.service.ts:290-301` (`onCompareWithClipboard`) setzt links `<Titel> (Editor)`, rechts `Clipboard` (hartkodiert, ohne i18n), ohne Pfad und ohne Zeilenversatz.
3. **Der Vergleich landet im geteilten Compare-Slot des Bottom Docks.** `openCustomDiff` (`workbench-git.service.ts:269-288`) ueberschreibt die gemeinsamen Signale `compareLeftContent`/`compareRightContent`/... (`apps/ide/src/app/workbench/ide-workbench.controller.ts:258-270`) und ruft `ensureBottomTool('compare')`; gerendert in `workbench-bottom-dock.component.ts:183-216`. Ein gerade offener Datei-/Git-Vergleich geht dabei verloren, und im 230-px-Dock ist der Diff kaum lesbar.
4. **Der Clipboard-Read ist nicht ehrlich.** `packages/super-editor/src/editor-clipboard.service.ts:34-52`: `navigator.clipboard.readText()`; bei Fehler **oder leerem Ergebnis** faellt die Methode still auf den internen Kopier-Ring zurueck. Der Vergleich kann also alten, internen Text als "Clipboard" zeigen, ohne dass der Nutzer es merkt. Leere Zwischenablage: Vergleich gegen den leeren String, keine Meldung.
   - Es gibt keinen nativen Zugriff: im Workspace nur `tauri-plugin-dialog` und `tauri-plugin-updater` (`Cargo.toml:78-79`), kein `arboard`, kein `tauri-plugin-clipboard-manager`.
   - Der Kommentar in `packages/super-editor/src/editor/editor-keyboard.service.ts:326-328` belegt, dass `navigator.clipboard.readText()` in der WebView als unzuverlaessig gilt (Cmd/Ctrl+V laeuft deshalb ueber das native `paste`-Event). **Bitte im echten Tauri-Build auf macOS nachstellen und protokollieren:** Text in einer anderen App kopieren, im Editor `Compare with Clipboard` waehlen - erscheint eine zusaetzliche "Paste"/"Einsetzen"-Blase, eine Berechtigungsabfrage, oder kommt gar nichts an?
5. **Einstiegspunkte fehlen bzw. sind tot.**
   - Einziger Abnehmer des Outputs `compareWithClipboardRequested` (`packages/super-editor/src/super-editor.component.ts:342-346`) ist `apps/ide/src/app/app.html:240`. Im Standalone `apps/super-editor-app/src/app/app.ts:150-155` ist nichts gebunden: der Menueeintrag ist dort sichtbar und **wirkungslos**.
   - Kein Eintrag im Action-Katalog (`packages/ui-kit/src/actions/action-catalog.service.ts` kennt nur `tools.compareFiles` `:1147` und `git.compareWithRevision` `:1395`), also nicht in Command Palette / Search Everywhere und nicht in der Keymap belegbar. Nicht im nativen Menue `View`/`Ansicht` (`apps/ide/src-tauri/src/menu.rs:196-238`); in WebStorm steht die Aktion dort.
   - Abgeloeste Editor-Fenster (`editor-tab-*`, `apps/ide/src-tauri/src/webview_windows.rs`): im Design-Dokument klaeren, was der Eintrag dort heute tut.
6. **Keine Tests.** Die einzigen Treffer sind `compareWithClipboard: noop` in `apps/ide/src/app/git-and-local-history.spec.ts:243` und `apps/ide/src/app/webstorm-parity-features.spec.ts:708`. Kein Vitest fuer das Verhalten, kein Desktop-E2E.
7. **Bausteine, die wiederverwendet werden sollen (existieren bereits):**
   - `<dc-file-compare>` (`packages/file-compare/src/file-compare.component.ts`): Inputs `embedded`, `leftReadOnly`, `rightReadOnly`, `collapseUnchanged`, `leftLabel`/`rightLabel` (`:117-131`); Side-by-Side/Unified, `F7`/`Shift+F7`, Zaehler, Viewport-Virtualisierung fuer 50k+ Zeilen, Accessible Diff Navigator.
   - Praezedenzfall fuer "Diff im Dialog": `packages/ide-workbench/src/local-history/local-history-dialog.component.ts:343-353` bettet `<dc-file-compare [embedded]="true" [leftReadOnly]="true" ...>` ein; Host-Muster `apps/ide/src/app/workbench/workbench-modals-host.component.ts:261-264` (`@if (signal()) { @defer ... }`).
   - `dc-modal-dialog` (`packages/ui-kit/src/components/modal-dialog.component.ts`, inkl. Zoom-Regeln und `[bodyScrollable]="false"` aus Prompt `082`).
   - Diff-Engine: `diff_compute` (`apps/ide/src-tauri/src/commands/git_diff.rs:4`, `apps/tauri-bridge/src/diff.rs:15`) -> `dc_diff::compute_diff`. **Achtung:** Die Engine hat weder Groessengrenze noch Deadline; beide Texte gehen als komplette Strings ueber IPC.
   - Editor-Backend: `getSelectedText` (`packages/super-editor/src/editor-backend.models.ts:618`) liefert nur `{ text, wholeLine, segments }` - **ohne Bereich und ohne Revision**. `Document::revision()` existiert (`crates/dc-editor-core/src/document.rs:995`).
8. **Dateigroessen-Gate (`scripts/file-size-allowlist.json`, Grenze 1.000 Zeilen, Caps nicht anheben):**
   - `packages/file-compare/src/file-compare.component.ts`: **999 Zeilen** - jede neue Zeile dort verlangt vorher eine Auslagerung.
   - `packages/super-editor/src/super-editor.component.ts`: 954. `packages/ui-kit/src/actions/action-catalog.service.ts`: 1.643 bei Cap 1.650 (ein Katalogeintrag braucht ca. 7 Zeilen).
   - `apps/tauri-bridge/src/editor.rs` (Cap 1.864) und `apps/ide/src-tauri/src/editor_commands.rs` (Cap 2.819) sind voll: neue Commands gehoeren in **neue Dateien**.
   - Beim Start pruefen, ob im Arbeitsverzeichnis noch fremde, uncommittete Aenderungen an `editor.rs`/`editor_commands.rs`/`document.rs` liegen (Stand 2026-12-10: ja, Feature `getTextContext`). Nicht anfassen, nicht mitcommitten; bei Ueberschneidung abbrechen und melden.
9. **Syntax-Highlighting im Diff ist sprachunabhaengig.** `packages/file-compare/src/diff-syntax.helper.ts` kennt nur eine generische Keyword-/String-/Kommentar-Erkennung. Das bleibt in diesem Prompt so.

---

## 2. Zielbild & Anforderungen

Ein Nutzer kopiert irgendwo einen Textblock, markiert im Editor den Abschnitt, mit dem er ihn vergleichen will, waehlt `Compare with Clipboard` und sieht in einem grossen Dialog **genau diese beiden Texte** nebeneinander: links die Zwischenablage, rechts die Selektion mit den echten Zeilennummern der Datei. Ohne Selektion wird die ganze Datei verglichen. Ist die Zwischenablage leer oder nicht lesbar, sagt die App das, statt etwas anderes zu vergleichen.

### A. Semantik: was wird verglichen (reine, getestete Logik)

1. **Editor-Seite:**
   - Primaere Selektion nicht leer -> exakt der selektierte Text (zeichengenau, nicht auf ganze Zeilen erweitert).
   - Sonst -> das ganze Dokument.
   - Mehrere Carets/Selektionen: es zaehlt die **primaere** Selektion; ist sie leer, wird das ganze Dokument verglichen. Im Design-Dokument festhalten und testen (inkl. Rueckwaerts-Selektion `head < anchor`).
   - Massgeblich ist der Zustand **beim Ausloesen** der Aktion. Verifizieren, dass ein Rechtsklick innerhalb der Selektion sie nicht aufhebt (sonst zuerst das beheben).
2. **Zeilennummern:** Die Editor-Seite zeigt die echten Zeilennummern des Dokuments (`startLine` der Selektion + Index), die Zwischenablage-Seite zaehlt ab `1`.
3. **Kein stilles Normalisieren:** Verglichen wird der Text wie er ist. Unterschiede nur im Zeilenende blendet die bestehende Option `ignoreEol` (Standard an) aus; das Zeilenende jeder Seite steht in der Infozeile (2.D.4).
4. **Verfuegbarkeit:** Die Aktion ist nur aktiv, wenn ein Text-Buffer aktiv ist (nicht in Bild-/SVG-Vorschau, Strukturiertem Editor oder ohne offene Datei). Fuer den Aktiv-Zustand wird die Zwischenablage **nicht** gelesen.

### B. Rust: atomarer Schnappschuss der Editor-Seite (`crates/dc-editor-core`, IPC)

Heute waeren dafuer zwei getrennte Aufrufe noetig (Text, Bereich), zwischen denen sich das Dokument aendern kann. Stattdessen ein Aufruf unter der Buffer-Sperre:

- Neue Tauri-freie Funktion in `dc-editor-core` (neues Modul, z. B. `compare_source.rs`), Typ mit `#[derive(ts_rs::TS)]` und `#[serde(rename_all = "camelCase")]`:
  `CompareSource { text: String, whole_document: bool, start: Position, end: Position, start_line: u32, line_count: u32, byte_len: u64, eol: CompareEol, revision: u64 }` mit `CompareEol = Lf | Crlf | Cr | Mixed | None`.
- **Groessengrenze vor dem Materialisieren:** Ist der zu liefernde Bereich groesser als `MAX_COMPARE_TEXT_BYTES` (Startwert 16 MiB, als benannte Konstante, im Design-Dokument anhand von 2.F bestaetigen oder senken), wird **kein** String gebaut, sondern ein `DcError` mit `message_key` (`errors.compare.tooLarge`) und Parametern (tatsaechliche Groesse, Grenze) geliefert.
- `revision` ist `Document::revision()` zum Zeitpunkt des Schnappschusses (Grundlage fuer `037`).
- IPC-Command `editor_compare_source(buffer_id, view_id)` als duenner `async`-Wrapper in **neuen Dateien** (z. B. `apps/tauri-bridge/src/editor_compare.rs`, `apps/ide/src-tauri/src/editor_compare_commands.rs`); doppelte Logik zwischen IDE und Bridge vermeiden. Registrierung in `lib.rs`, beiden `command_manifest.rs`, `permissions/main-ide.toml`, `apps/super-editor-app` (Manifest, `main.rs`, `permissions/main-window.toml`); `detached-editor.toml` gemaess Entscheidung in 2.E.4. `pnpm ipc:types:generate` ausfuehren.
- `EditorBackendApi` (`packages/super-editor/src/editor-backend.models.ts`): neue Methode `getCompareSource(bufferId, viewId?)`, implementiert im Tauri-Adapter (`packages/tauri-adapters/src/editor.ts`) **und** im `InMemoryEditorBackend` (gleiche Semantik inkl. Grenze; nur Web-Modus und Vitest).

### C. Zwischenablage ehrlich lesen

1. **Eigener Lesepfad ohne Rueckfall.** `EditorClipboardService` bekommt eine zweite Methode (Arbeitsname `readSystemText()`), die genau einen von drei Zustaenden liefert: `{ kind: 'text', text }`, `{ kind: 'empty' }` (Zwischenablage enthaelt keinen Text, z. B. leer, Bild oder Dateien), `{ kind: 'unavailable', reason }` (Lesen nicht moeglich/abgelehnt). **Kein** Rueckfall auf den internen Ring, **kein** `record()` (ein Vergleich darf den Clipboard-Verlauf nicht veraendern). Das bestehende `readText()` und das Einfuegen per Kontextmenue bleiben unveraendert.
2. **Desktop-Pfad nach Befund aus 1.4 entscheiden (im Design-Dokument mit Protokoll je Plattform):**
   - Ziel: **eine** Nutzeraktion fuehrt zum Dialog, ohne zusaetzliche Blase/Abfrage der WebView, auf macOS (WKWebView), Windows (WebView2) und Linux (WebKitGTK).
   - Leistet `navigator.clipboard.readText()` das nicht auf allen drei Plattformen, kommt ein nativer Lesepfad: Command `clipboard_read_text() -> DcResult<ClipboardText>` (nur Text; Zustaende wie oben; Grenze `MAX_COMPARE_TEXT_BYTES` wird **in Rust** geprueft, bevor Text die WebView erreicht), in einer neuen Datei der Bridge, eingebunden ueber `@dev-commander/tauri-adapters` (kein direktes `invoke()` in Komponenten) und per Injection-Token in `EditorClipboardService` gereicht.
   - Wahl der Bibliothek (`arboard` direkt oder `tauri-plugin-clipboard-manager`) im Design-Dokument begruenden: aktuelle Doku lesen (nicht aus dem Gedaechtnis), X11 **und** Wayland, Lizenz (`THIRD_PARTY_NOTICES.md` nachziehen), `#[cfg]`-Disziplin, kein `.unwrap()`. Aktuelles Verhalten des macOS-Pasteboard-Datenschutzes (Systemabfrage bei programmatischem Lesen) nachlesen und am echten Build pruefen; eine Systemabfrage des Betriebssystems ist zulaessig, eine Ablehnung ergibt `unavailable` mit verstaendlichem Hinweis.
3. **Schutzregeln fuer den Inhalt (verbindlich, mit Tests bzw. Grep-Nachweis):**
   - Gelesen wird nur als unmittelbare Folge der Nutzeraktion `Compare with Clipboard` - kein Polling, kein Lesen beim Oeffnen anderer Dialoge, kein Lesen fuer Aktiv-Zustaende.
   - Der Inhalt erscheint nie in Logs, Telemetrie, Crash-Reports, KI-Kontext, MCP-Tools, Clipboard-Verlauf oder persistiertem Zustand; er lebt nur im Dialog und wird beim Schliessen verworfen.
   - Ein nativer Command steht nur Fenstern zur Verfuegung, die den Editor hosten; Preview-/Markdown-/Web-Studio-Iframes haben weiterhin keinen IPC-Zugriff. Einstufung in `scripts/check-ipc-wiring.mjs` (gefaehrlich ja/nein, Trust-Bezug) im Design-Dokument begruenden - die Zwischenablage ist kein Workspace-Inhalt, kann aber Geheimnisse enthalten.
4. **Web-Modus (`pnpm start`) und Vitest:** `navigator.clipboard` mit denselben drei Zustaenden. Dieser Pfad darf im Desktop-Build nur aktiv sein, wenn 2 das so entschieden hat.

### D. Ergebnis-Dialog `CompareClipboardDialogComponent` (`packages/file-compare`)

Standalone, `OnPush`, Signals, auf `dc-modal-dialog` aufgebaut, lazy per `@defer`, exportiert ueber `@dev-commander/file-compare`. Eigene CSS-Datei, ausschliesslich `--dc-*`/`--ed-*`-Tokens. Zustandslogik in einer eigenen Helper-Datei.

1. **Kein Eingriff in den Compare-Slot des Bottom Docks.** `hasCustomCompare` und die `compare*`-Signale bleiben unberuehrt; ein dort offener Vergleich ist nach dem Schliessen des Dialogs unveraendert.
2. **Titel und Koepfe wie Vorlage:** Titel `Clipboard vs <Dateiname>`. Links `From clipboard`. Rechts `Selection from <Dateiname> (<Ordner>)` bzw. ohne Selektion `<Dateiname> (<Ordner>)`; bei unbenannten Buffern der Tab-Titel ohne Ordner. Lange Pfade werden mittig gekuerzt, der volle Pfad steht im Tooltip.
3. **Seiten:** Zwischenablage **links**, Editor **rechts**. Beide Seiten in `036` schreibgeschuetzt (`leftReadOnly`/`rightReadOnly`); keine Apply-/Swap-/Save-/Pfad-/Merge-/Ordner-Bedienelemente sichtbar.
4. **Zeilennummern & Infozeile:**
   - Neuer, rein darstellender Zeilenversatz je Seite in `<dc-file-compare>` (Arbeitsname `rightLineNumberOffset`, Standard `0`), wirksam in Side-by-Side (`file-compare-diff-view.component.ts:184, 376`) und Unified (`:525-526`). Interne Indizes (Hunks, Inline-Edit-Schluessel, Review-Kommentare) bleiben unveraendert. Wegen 1.8 vorher gezielt aus `file-compare.component.ts` auslagern.
   - Unter jedem Kopf eine Infozeile: Zeilenzahl, Groesse, Zeilenende (`LF`/`CRLF`/`CR`/gemischt). Fuer die Editor-Seite aus `CompareSource`, fuer die Zwischenablage aus derselben, wiederverwendeten Erkennung.
5. **Status:** `N differences` / `1 difference` und "Abweichung i von N" als `aria-live="polite"`-Region; bei gleichem Inhalt ein deutlicher eigener Zustand (`Contents are identical`, mit Zusatz, wenn Whitespace-/Case-Optionen aktiv sind) statt einer leeren Flaeche. Die erste Abweichung ist beim Oeffnen angesprungen.
6. **Bedienung:** `collapseUnchanged` standardmaessig **an** (wie Vorlage). `F7`/`Shift+F7`, Side-by-Side/Unified und die Optionen der eingebetteten Toolbar funktionieren. Vorher pruefen, welche Bedienelemente `embedded` ausblendet (`file-compare-toolbar.component.ts`, `@if (!fc.embedded())`), und im Design-Dokument festlegen, was der Dialog zeigt (mindestens: Navigation, Zaehler, Einklappen, Ansicht, Whitespace-Modus).
7. **Asynchronitaet:** Sichtbarer Ladezustand waehrend Schnappschuss, Clipboard-Read und Diff; veraltete Antworten per Sequenzzaehler verwerfen; Schliessen waehrend der Berechnung ist jederzeit moeglich und verwirft das Ergebnis. Fehler stehen **im Dialog bzw. als Toast mit Ursache**, nie still.
8. **Groesse & Fokus:** nahezu bildschirmfuellend (Richtwert `min(90rem, 96vw)` x `88vh`, unter Beachtung der `--dc-ui-zoom`-Regeln von `dc-modal-dialog`), innen genau ein Scrollbereich je Pane. Fokus beim Oeffnen im Diff, `Escape` schliesst, Fokus kehrt in den Editor zurueck; Caret und Selektion sind danach unveraendert.
9. **Fehl- und Randzustaende (jeweils ohne Dialog, mit Toast und i18n-Text):** Zwischenablage leer / kein Text; Zwischenablage nicht lesbar; eine Seite ueber der Grenze (mit Groesse, Grenze und dem Hinweis, einen Abschnitt zu selektieren); kein aktiver Text-Buffer.

### E. Vertrag, Host & Einstiegspunkte

1. **Vertrag zwischen Editor und Host ersetzen.** Der Output `compareWithClipboardRequested` traegt statt `{ title, left, right }` ein typisiertes Ergebnis (Arbeitsname `CompareWithClipboardOutcome`): `ready` mit `{ bufferId, fileName, filePath, language, source: CompareSource, clipboardText }` oder ein benannter Problemfall (`clipboardEmpty`, `clipboardUnavailable`, `tooLarge`, `noTextBuffer`, `failed`). Die Zusammenstellung liegt in einem kleinen, testbaren Service/Helper in `packages/super-editor` (nicht in `super-editor.component.ts`), mit Fehlerbehandlung statt `void Promise.all(...)`.
2. **Host in der IDE:** neue Datei (z. B. `apps/ide/src/app/workbench/services/workbench-clipboard-compare.service.ts`), Dialog im `workbench-modals-host.component.ts`. `onCompareWithClipboard` verschwindet aus `workbench-git.service.ts` (gehoert fachlich nicht zu Git); `openCustomDiff` bleibt fuer die anderen Einstiegspunkte unveraendert.
3. **Alle Einstiegspunkte loesen dieselbe Logik aus:**
   - Editor-Kontextmenue (Position wie heute, Icon bleibt, Label ueber i18n). Der Callback wird **optional**: ohne Abnehmer wird der Eintrag nicht gerendert.
   - Action `editor.compareWithClipboard` (Titel `Compare with Clipboard`, `when: 'editor'`, **kein** Standard-Shortcut wie in WebStorm, in der Keymap belegbar); erreichbar ueber Command Palette / Search Everywhere. Platzbedarf im Katalog siehe 1.8.
   - Natives Menue `View`/`Ansicht` (`menu.rs`): EN `Compare with Clipboard`, DE `Mit Zwischenablage vergleichen`; Parity-/Eindeutigkeits-Tests mitziehen.
4. **Abgeloeste Editor-Fenster:** entweder funktioniert die Aktion dort vollstaendig (inkl. Permissions in `detached-editor.toml`, begruendet), oder der Eintrag fehlt dort. Kein sichtbarer, wirkungsloser Eintrag.
5. **Standalone `apps/super-editor-app`:** Ziel ist derselbe Dialog (lazy geladen, `diff_compute` und die neuen Commands in Manifest/Permissions, `DIFF_BACKEND_API` ueber `@dev-commander/tauri-adapters/diff`). Scheitert das am Bundle-Budget oder an Paketgrenzen (`pnpm boundaries:check`), im Design-Dokument begruenden und den Eintrag dort ueber 3 (optionaler Callback) weglassen. Der heutige tote Eintrag ist in jedem Fall weg.

### F. Grenzen & grosse Daten

- Beide Seiten sind einzeln auf `MAX_COMPARE_TEXT_BYTES` begrenzt; die Pruefung passiert in Rust, bevor Text ueber IPC geht.
- `dc-diff` hat keine Deadline. Im Design-Dokument messen (Release-Build): Worst Case an der Grenze (zwei voellig verschiedene Texte, sehr viele kurze Zeilen, eine einzige sehr lange Zeile). Bleibt die Laufzeit nicht im niedrigen einstelligen Sekundenbereich, die Grenze fuer diesen Einstieg senken - **nicht** stillschweigend abschneiden und nicht `diff_compute` fuer alle anderen Aufrufer aendern. Die UI bleibt waehrend der Berechnung bedienbar.
- Datei im Large-File-Modus (Prompt `021`) ohne Selektion: klare Meldung mit Groesse und Grenze; mit Selektion unter der Grenze funktioniert der Vergleich normal.

### G. i18n & A11y

- Alle neuen Labels, Koepfe, Infozeilen, Status-, Fehler- und ARIA-Texte in `packages/ui-kit/src/i18n/catalogs/en-*.ts` und `de-*.ts` (Deutsch mit echten Umlauten), z. B. `Mit Zwischenablage vergleichen`, `Zwischenablage vs. <Datei>`, `Aus der Zwischenablage`, `Auswahl aus <Datei> (<Ordner>)`, `Inhalte sind identisch`, `Die Zwischenablage enthaelt keinen Text`. `pnpm i18n:check` gruen. Die uebrigen, bereits hartkodierten Labels des Editor-Kontextmenues und der Compare-Toolbar sind nicht Teil dieses Prompts.
- Dialog: Fokus-Trap, Fokus-Rueckgabe, sichtbarer Fokus, WCAG AA in hellem und dunklem Theme, benutzbar bei 200 % UI-Zoom und mit deutschen Labels ohne abgeschnittenen Text.

---

## 3. Bewusst nicht in diesem Prompt

- Uebernahme von Aenderungen in den Editor (`>>`), editierbare Seiten, `Jump to Source`, Sync-Scroll-Schalter, Reaktion auf Dokumentaenderungen bei offenem Dialog: `037`.
- Echtes eigenes OS-Fenster fuer den Diff sowie Anzeige im Bottom Dock oder als Editor-Tab.
- `Compare with Clipboard` ausserhalb des Code-Editors (Terminal, Project Explorer, Git-Ansichten, Strukturierter Editor, Compare-Ansicht selbst).
- Nicht-Text-Inhalte der Zwischenablage (Bilder, Dateien) ausser der Meldung "kein Text".
- Sprachgenaues Syntax-Highlighting (Tree-sitter) im Diff und der Strukturpfad ueber eingeklappten Bereichen: betrifft alle Diff-Einstiege, eigener Prompt.
- Aenderungen am Einfuegen per Kontextmenue, am Clipboard-Verlauf oder an `diff_compute` fuer andere Aufrufer.
- Binaer-/Hex-Vergleich, externes Diff-Programm.

---

## 4. Verifikation & Abnahmekriterien

- [ ] **Design-Notiz** `prompts/036-compare-with-clipboard-selektion-ehrlicher-clipboard-read-und-diff-dialog.design.md` vor Code-Aenderungen: verifizierter Ist-Zustand (inkl. Protokoll zu 1.4 je Plattform), Entscheidung Clipboard-Lesepfad mit Bedrohungsbetrachtung, IPC-Vertraege, Verhalten bei Mehrfach-Selektion, Entscheidung zu abgeloesten Fenstern und Standalone, Messung zu 2.F, Testplan.
- [ ] **Rust-Unit-Tests (`crates/dc-editor-core`):** Schnappschuss mit Selektion (vorwaerts/rueckwaerts, mitten in der Zeile, ueber Zeilenende, Umlaute/Emoji/CJK mit korrekten Spalten), ohne Selektion (ganzes Dokument), Mehrfach-Carets, leeres Dokument; `start_line`/`line_count`/`eol` (LF, CRLF, CR, gemischt, ohne Zeilenende); `revision` aendert sich nach einem Edit; Bereich ueber der Grenze liefert den Fehler **ohne** den String zu bauen. Kein `.unwrap()`/`.expect()` ausserhalb von Tests.
- [ ] **Tauri-/Bridge-Tests:** `editor_compare_source` fuer unbekannten Buffer -> definierter Fehler; nativer Clipboard-Command (falls eingefuehrt): Zustaende `text`/`empty`/`unavailable`, Grenze in Rust. `pnpm ipc:check` und `pnpm ipc:types:check` gruen, Adapter-Vertragstests fuer alle neuen Commands, `menu.rs`-Test fuer den neuen Eintrag.
- [ ] **Vitest (`packages/super-editor`, `packages/file-compare`, `apps/ide`):**
  - Mit Selektion wird **nur** die Selektion verglichen, ohne Selektion das ganze Dokument; `getBufferText` wird fuer den Vergleich nicht mehr aufgerufen.
  - `readSystemText()`: kein Rueckfall auf den internen Ring (Test: Ring gefuellt, Systemzwischenablage leer -> `empty`), kein neuer Verlaufseintrag.
  - Jeder Problemfall (`clipboardEmpty`, `clipboardUnavailable`, `tooLarge`, `noTextBuffer`, `failed`) ergibt den passenden Toast und **keinen** Dialog.
  - Dialog: Zwischenablage links / Editor rechts, Titel und Koepfe (mit/ohne Selektion, unbenannter Buffer), Zeilenversatz in Side-by-Side und Unified, Infozeilen, Zustand "identisch", `F7`/`Shift+F7`, beide Seiten schreibgeschuetzt, `Escape` + Fokus-Rueckgabe, veraltete Antworten verworfen.
  - Der Compare-Slot des Bottom Docks bleibt unveraendert (Test mit vorher gesetztem `hasCustomCompare`).
  - Kontextmenue ohne Abnehmer rendert den Eintrag nicht; Action `editor.compareWithClipboard` ist registriert und loest dieselbe Logik aus. Die beiden `compareWithClipboard: noop`-Stellen werden durch echte Erwartungen ersetzt.
  - axe-Pruefung des Dialogs in hellem und dunklem Theme.
- [ ] **Real-Tauri-Desktop-E2E (`e2e/desktop/compare-with-clipboard.spec.ts`)** ueber den echten Pfad, ohne Test-Hook, der das Lesen der Zwischenablage umgeht:
  1. Datei A oeffnen, einen Block markieren und kopieren (echtes Kopieren in die Systemzwischenablage).
  2. Datei B oeffnen (gleicher Block mit einer geaenderten und einer fehlenden Zeile, ab Zeile > 100), dort den Block markieren -> Kontextmenue `Compare with Clipboard` -> Dialog offen, Titel `Clipboard vs <B>`, rechter Kopf `Selection from <B> (...)`.
  3. Rechte Zeilennummern beginnen bei der echten Startzeile, Zaehler zeigt die erwartete Zahl an Abweichungen, `F7` springt weiter.
  4. Ohne Selektion -> rechter Kopf ohne `Selection from`, Vergleich gegen die ganze Datei.
  5. Leere Zwischenablage (bzw. Nicht-Text) -> Toast, kein Dialog.
  6. Ausloesen ueber die Action (Command Palette) fuehrt zum selben Dialog.
  7. Nach dem Schliessen: Caret/Selektion unveraendert, Buffer nicht "dirty", Compare-Tool im Bottom Dock unveraendert.
  Laesst sich die Zwischenablage auf einem CI-Runner nicht bedienen, im Design-Dokument begruenden, was stattdessen dort laeuft - nicht stillschweigend ueberspringen.
- [ ] **Von Hand in `pnpm tauri:dev` (macOS) mit Protokoll im Design-Dokument:** Text aus einer **anderen App** kopieren -> Vergleich oeffnet sich mit genau diesem Text und ohne zusaetzliche WebView-Blase; Bild in der Zwischenablage; sehr grosser Text ueber der Grenze; Selektion mitten in einer Zeile; CRLF-Text gegen LF-Datei; Standalone Super-Editor und abgeloestes Editor-Fenster gemaess Entscheidung.
- [ ] **Qualitaets-Gate:** `pnpm check` komplett gruen (inkl. `boundaries:check` mit Dateigroessen-Gate ohne angehobene Caps, `ipc:check`, `ipc:types:check`, `icons:check`, `i18n:check`).
- [ ] **Abschluss:** `docs/architecture.md` (neue IPC-Commands, Clipboard-Lesepfad und seine Schutzregeln) und `prompts/README.md` aktualisiert; nach Abnahme Prompt + Design-Notiz nach `prompts/done/`.
