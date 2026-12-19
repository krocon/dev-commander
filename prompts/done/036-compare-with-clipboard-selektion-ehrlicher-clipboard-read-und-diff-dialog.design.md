# Design-Dokument: Prompt 036 - Compare with Clipboard Teil 1 (Selektion oder ganze Datei, ehrlicher Clipboard-Read, eigener Diff-Dialog)

> **Prompt:** `prompts/036-compare-with-clipboard-selektion-ehrlicher-clipboard-read-und-diff-dialog.md`
> **Abhaengigkeiten:** keine harten; `009` - `032` liegen in `prompts/done/` (geprueft am 2026-12-13). `033`/`034` liegen als "Teilweise" unter `prompts/`, beruehren aber nur gemeinsame Dateien (`menu.rs`, i18n-Kataloge), keine Funktion dieses Prompts.
> **Basis:** `main` auf `d399897`, `git status` sauber (keine fremden Aenderungen an `editor.rs` / `editor_commands.rs` / `document.rs`), Initial-Bundle der IDE 1.449.200 Bytes.
> **Status:** Design vor allen Code-Aenderungen. Abschnitt 8 ("Nachtrag") folgt nach der Umsetzung.

---

## 1. Ist-Zustand: Verifikation von Abschnitt 1 des Prompts

| #   | Befund im Prompt                                              | Ergebnis der Pruefung im Code                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| --- | ------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Eintrag vergleicht nie die Selektion                          | Bestaetigt, Zeilen verschoben: `editor-context-menus.helper.ts:599-605` (`ed.compareClip`, englisch hartkodiert, immer aktiv), Pflicht-Callback `:147`. `editor-menus-tabs.service.ts:361-372`: `void Promise.all([clipboard.readText(), buffersSvc.getActiveBufferText()])`, kein `.catch`, Editor links / Zwischenablage rechts, `getActiveSelectionLineRange()` (`:232`) ungenutzt.                                                                                                                                                                          |
| 2   | Seiten/Beschriftung                                           | Bestaetigt: `workbench-git.service.ts:357-368` (`<Titel> (Editor)` / `Clipboard`, ohne i18n, ohne Pfad/Versatz).                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| 3   | Geteilter Compare-Slot                                        | Bestaetigt: `openCustomDiff` (`workbench-git.service.ts:336-355`) ueberschreibt `compare*`-Signale und ruft `ensureBottomTool('compare')`.                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 4   | Clipboard-Read unehrlich                                      | Bestaetigt: `editor-clipboard.service.ts:34-51` faellt bei Fehler **und** bei leerem Ergebnis auf den internen Ring zurueck. **Abweichung:** Inzwischen gibt es `tauri-plugin-clipboard-manager` 2.5.0 (Workspace-`Cargo.toml:78`) mit dem nativen Schreibpfad `clipboard_write_text` (`apps/ide/src-tauri/src/clipboard_commands.rs`, Adapter `packages/tauri-adapters/src/clipboard.ts`, Gate `SYSTEM_CLIPBOARD_COMMANDS`). Ein Lesepfad fehlt.                                                                                                               |
| 4a  | Verhalten von `navigator.clipboard.readText()` in der WebView | Protokoll siehe 1.1.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 5   | Einstiegspunkte                                               | Bestaetigt: einziger Abnehmer `apps/ide/src/app/app.html:246`; Standalone (`apps/super-editor-app/src/app/app.ts`) bindet nichts -> toter Eintrag. Kein Action-Katalog-Eintrag, nicht im nativen Menue `View`. Abgeloeste Fenster: siehe 1.2.                                                                                                                                                                                                                                                                                                                   |
| 6   | Keine Tests                                                   | Bestaetigt (`git-and-local-history.spec.ts:250`, `webstorm-parity-features.spec.ts:728`, je `compareWithClipboard: noop`).                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 7   | Bausteine                                                     | Vorhanden. `<dc-file-compare>` rechnet den Diff selbst (Effekt auf `leftContent`/`rightContent`/`options`, Sequenzzaehler `diffRequestSeq`), **ohne** `catch` (ein IPC-Fehler bleibt still) und ohne Fertig-Signal. Er laedt beim Erzeugen ausserdem Ordner-Vergleich (`/workspace/main`) und 3-Way-Merge mit Beispieltexten - beides wird im Dialog ueber leere Eingaben abgeschaltet. `embedded` zeigt: Navigation, Zaehler, "Read Change", Einklappen, Whitespace, Case, Diff-Zusammenfassung, Ansicht-Umschalter (nicht: Algorithmus, EOL, Swap, Raw-Edit). |
| 7a  | `getSelectedText` ohne Bereich/Revision                       | Bestaetigt; `Document::revision()` existiert (`document.rs:963`). Der Rope ist **LF-normalisiert**; das Zeilenende der Datei steht als `Document::line_ending()` (eine Endung je Dokument; gemischte Dateien werden beim Laden auf die erste gefundene Endung festgelegt).                                                                                                                                                                                                                                                                                      |
| 8   | Dateigroessen                                                 | `file-compare.component.ts` 999 (bestaetigt), `super-editor.component.ts` 963, `action-catalog.service.ts` **1.500** (nicht 1.643, Cap 1.650), `in-memory-editor.backend.ts` 989, `editor-context-menus.helper.ts` 631, `workbench-git.service.ts` 767. `editor.rs`/`editor_commands.rs` voll -> neue Dateien.                                                                                                                                                                                                                                                  |
| 9   | Syntax-Highlighting generisch                                 | Bestaetigt, bleibt.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |

Zusaetzlich gefunden:

- **Remote-Workspaces:** IDE-Editor-Commands lesen im Remote-Modus aus dem lokalen Spiegel (`state.connection.editor_mirror().store()`, Muster `editor_get_text_context`). `editor_compare_source` folgt diesem Muster (Spiegel hat Text und Selektion, `apply_selection_local`), kein Netzwerk-Roundtrip.
- **Rechtsklick hebt die Selektion nicht auf:** alle `mousedown`-Handler in `editor-pointer.service.ts` (`:173, :180, :186, :242`) brechen fuer `button === 2` ab. Nichts zu beheben; Vitest-Nachweis im Testplan.
- **Primaere Selektion** im Rust-Kern ist `EditorSession::primary_caret()` = `carets[0]` nach `normalize_carets` (sortiert nach Position) - dieselbe, deren `head` der Frame als `caret` meldet.
- **Mehrzeilige Zwischenablage aus dem Editor:** Kopieren im Editor (`copySelection` -> `navigator.clipboard.writeText`) erreicht auf macOS die Systemzwischenablage auch nach einem `await` (Sonde 1.1). Fuer WebKitGTK ist laut `clipboard_commands.rs` ein Schreiben nach `await` unzuverlaessig - Nebenbefund, nicht Teil dieses Prompts (Abschnitt 7).

### 1.1 Protokoll zu 1.4 (`navigator.clipboard.readText()` in der echten WebView)

| Plattform                                                                         | Verfahren                                                                                                                                                                                                                                                                 | Ergebnis                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| --------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| macOS 27.2.1 (WKWebView), Debug-Binary `dev-commander-ide --features desktop-e2e` | Wegwerf-Sonde `e2e/desktop/zz-probe-036.spec.ts` (nicht committet): Systemzwischenablage per `pbcopy` mit Fremdtext gefuellt (vorheriger Inhalt gesichert und danach wiederhergestellt), dann in der WebView `Promise.race([navigator.clipboard.readText(), 5s-Timeout])` | **Die WebView blockiert vollstaendig**: weder das Promise noch der 5-s-Timer kommen zurueck; jede weitere Auswertung (`document.readyState`) laeuft nach 30 s in den Timeout. WebKit zeigt bei `readText()` ohne gleich-originigen Inhalt eine native "Einsetzen/Paste"-Blase, deren Menue-Schleife den WebContent-Prozess anhaelt, bis der Nutzer klickt. Ein Bildschirmfoto der Blase war ohne Bildschirmaufnahme-Recht nicht moeglich (schwarzes Bild). |
| macOS, mit echter Nutzergeste                                                     | Nicht mit synthetischen Ereignissen nachstellbar (die Sonde treibt die WebView per JS). WebKit-Doku (Async Clipboard API): auch mit Geste erscheint die "Paste"-Blase, sofern der Inhalt nicht von derselben Seite stammt                                                 | Zusaetzliche Blase = Ziel "eine Nutzeraktion" verfehlt. Handpruefung mit echter Maus: Abschnitt 8.                                                                                                                                                                                                                                                                                                                                                         |
| Windows (WebView2)                                                                | Doku/CI                                                                                                                                                                                                                                                                   | Chromium-Berechtigung `clipboard-read`: WebView2 zeigt standardmaessig eine Berechtigungsabfrage bzw. lehnt ohne Handler ab. Nicht am Geraet geprueft.                                                                                                                                                                                                                                                                                                     |
| Linux (WebKitGTK)                                                                 | Doku/CI                                                                                                                                                                                                                                                                   | Wie WKWebView (gleiche WebKit-Implementierung, Paste-Blase); laut bestehendem Kommentar in `clipboard_commands.rs` schon beim Schreiben nach `await` unzuverlaessig. Nicht am Geraet geprueft.                                                                                                                                                                                                                                                             |

**Folgerung:** `navigator.clipboard.readText()` erfuellt das Ziel auf keiner der drei Plattformen; der Desktop-Pfad liest nativ (Entscheidung E2).

### 1.2 Abgeloeste Editor-Fenster (`editor-tab-*`)

`open_file_in_new_window` (`wave3_commands.rs:196`) laedt `index.html?openFile=...`, also dieselbe IDE-Oberflaeche (inkl. `app.html` mit Editor und Kontextmenue) mit den Rechten aus `permissions/detached-editor.toml`. Heute: der Eintrag ist dort sichtbar, ruft `editor_get_text` und `diff_compute` (beide erlaubt) und oeffnet den Vergleich im Bottom Dock des Fensters, mit dem gleichen unehrlichen Clipboard-Read. Entscheidung E9.

---

## 2. Entscheidungen

### E1 Semantik "was wird verglichen" (Rust, `dc-editor-core::compare_source`)

> **Ueberholt durch Abschnitt 10.2 (Abnahme Runde 2):** verglichen wird exakt, was Cmd/Ctrl+C kopiert; die Regel "primaere Selektion" unten gilt nicht mehr.

- Editor-Seite = primaere Selektion (`primary_caret()` der angefragten Ansicht `view_id`), wenn nicht leer: exakt der selektierte Text (zeichengenau, Rueckwaerts-Selektion `head < anchor` wird geordnet). Sonst das ganze Dokument. Sekundaere Carets/Selektionen werden ignoriert, auch wenn eine von ihnen nicht leer ist (Annahme A1). Blockselektion: der Rust-Kern bildet sie als Caret-Liste ab; es zaehlt deren erster Eintrag (wie `primary_caret`).
- Text **wie in der Datei**: der LF-normalisierte Rope-Ausschnitt wird mit dem Zeilenende des Dokuments (`Document::line_ending()`) ausgegeben, also so, wie er gespeichert wird. Eine CRLF-Datei liefert CRLF, die Infozeile zeigt `CRLF`; `ignoreEol` (Standard an) blendet reine Zeilenende-Unterschiede zur Zwischenablage aus. Kein weiteres Normalisieren (Tabs, BOM, Unicode bleiben).
- `eol` der Editor-Seite: `None`, wenn der Ausschnitt keinen Zeilenumbruch enthaelt, sonst die Dokument-Endung. `Mixed` kommt auf der Editor-Seite nicht vor (siehe 1/7a), wohl aber auf der Zwischenablage-Seite.
- `start`/`end` (1-basierte Positionen, Spalte in Unicode-Skalaren wie `EditorPosition`), `start_line` (1-basiert; ganzes Dokument: 1), `line_count` (Zeilen des Ausschnitts, ein abschliessender Umbruch zaehlt nicht als weitere Zeile; leerer Text: 0), `byte_len` (UTF-8-Bytes **mit** Dokument-Zeilenende), `revision`.
- **Grenzen vor dem Materialisieren** (E8): Bytes und Zeilen werden aus dem Rope berechnet (`char_to_byte`, `char_to_line`), erst danach wird ein String gebaut.

### E2 Clipboard-Lesepfad: nativ in Rust (`clipboard_read_text`)

- Command `clipboard_read_text() -> DcResult<ClipboardText>` in `apps/ide/src-tauri/src/clipboard_commands.rs` (neben dem Schreibpfad, wie dort angekuendigt). `ClipboardText` (ts-rs, `#[serde(tag = "kind", rename_all = "camelCase")]`): `Text { text, byte_len, line_count, eol }` | `Empty` | `Unavailable { reason }`.
- **Bibliothek:** `arboard` 3.7 direkt (bereits transitiv ueber das Plugin im Lockfile, Lizenz MIT OR Apache-2.0, in `THIRD_PARTY_NOTICES.md` schon gefuehrt - Eintrag wird um den Lesepfad ergaenzt). Grund: das Plugin wandelt alle `arboard`-Fehler in Strings (`tauri-plugin-clipboard-manager-2.5.0/src/error.rs`), damit waeren "leer/kein Text" (`arboard::Error::ContentNotAvailable`) und "nicht lesbar" (`ClipboardNotSupported`, `ClipboardOccupied`, `ConversionFailure`, `Unknown`) nicht unterscheidbar. Features wie beim Plugin: `wayland-data-control` (Wayland ueber data-control, sonst X11/XWayland). Mehrere `arboard::Clipboard`-Instanzen sind laut arboard-Doku zulaessig (`common.rs`, `ClipboardOccupied`-Doku), das Plugin-eigene Objekt fuer den Schreibpfad bleibt unberuehrt. Keine `#[cfg]`-Verzweigung noetig (arboard kapselt die Plattformen); kein `.unwrap()`.
- Ablauf in `spawn_blocking`: `Clipboard::new()` -> `get_text()`; `Ok("")` und `ContentNotAvailable` -> `Empty`; Text -> Grenzen pruefen (E8, **in Rust, bevor Text die WebView erreicht**; ueber der Grenze `DcError` `errors.compare.tooLarge`/`errors.compare.tooManyLines` mit `side=clipboard`, der Text wird verworfen) -> `Text`. Alle anderen Fehler -> `Unavailable { reason }` (Fehlertext von arboard, enthaelt keinen Inhalt).
- **macOS-Pasteboard-Datenschutz** (nachgelesen: Apple-Doku `NSPasteboard.AccessBehavior`, seit macOS 15.4; Standard fuer das General-Pasteboard "nachfragen bei programmatischem Zugriff"; laut Berichten in macOS 26 nur per `defaults` aktiv): Ist der Schutz aktiv, zeigt macOS eine Systemabfrage - zulaessig laut Prompt. Lehnt der Nutzer ab, liefert `NSPasteboard` `nil`, arboard meldet `ContentNotAvailable` -> Zustand `Empty`. Ein eigener Zustand "abgelehnt" ist mit arboard nicht unterscheidbar; der Toast fuer `Empty` nennt deshalb auf allen Plattformen die Ursache "keinen Text" (Annahme A6, Grenze in Abschnitt 7 notiert).
- **Bedrohungsbetrachtung / Einstufung im IPC-Gate:**

| Risiko                                                                                     | Abwehr                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Kompromittierte WebView liest Geheimnisse (Passwort-Manager-Kopien) aus der Zwischenablage | Command nur fuer Fenster, die den Editor hosten (`main-ide.toml`, `detached-editor.toml`, E9); Preview-/Markdown-/Web-Studio-Iframes haben keinen IPC-Zugriff (unveraendert: CSP `frame-src`, Isolation). Kein Workspace-Trust-Bezug: die Zwischenablage ist kein Workspace-Inhalt, ein Restricted-Workspace aendert an der Gefahr nichts (gleiche Einstufung wie `clipboard_write_text`). Eine kompromittierte Haupt-WebView koennte heute schon jeden offenen Buffer lesen; der neue Command erweitert das um die Zwischenablage - bewusst in Kauf genommen, weil der Nutzer die Aktion ausdruecklich ausloest und es ohne nativen Pfad keinen Weg ohne Blockade gibt (1.1). |
| Riesiger Inhalt friert IPC/WebView ein                                                     | Grenzen in Rust (E8) vor dem Uebertragen.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| Inhalt landet in Logs/Telemetrie/KI/Verlauf                                                | Rust: Text wird nur zurueckgegeben, nie geloggt; Fehlermeldungen enthalten nur Groessen. TS: `readSystemText()` ruft kein `record()`; der Text lebt nur im Dialog-Request-Signal und wird beim Schliessen auf `null` gesetzt; kein `localStorage`, kein Telemetrie-/Crash-Aufruf. Grep-Nachweis im Nachtrag.                                                                                                                                                                                                                                                                                                                                                                   |
| Lesen ohne Nutzeraktion (Polling)                                                          | Einziger Aufrufer ist der Ablauf der Action/des Menueeintrags; Gate prueft, dass `clipboard_read_text` die Grenzpruefung aufruft; Vitest: Aktiv-Zustand und Menueaufbau lesen nicht.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |

- Gate (`scripts/check-ipc-wiring.mjs`): `SYSTEM_CLIPBOARD_COMMANDS` bekommt `['clipboard_read_text', /\bcheck_compare_text_limits\s*\(/]`; nicht `DANGEROUS_COMMANDS` (schreibt nichts, startet keinen Prozess). Die bestehende Regel "keine `clipboard-manager:`-Rechte in Capabilities" bleibt.

### E3 Web-Modus und Vitest

`TauriClipboardBackend.readSystemText()` waehlt im Desktop den nativen Command und sonst `navigator.clipboard.readText()` mit denselben drei Zustaenden (`''` -> `empty`, Ausnahme/fehlende API -> `unavailable`). `EditorClipboardService.readSystemText()` nutzt den per Token `EDITOR_SYSTEM_CLIPBOARD` gereichten Leser; ohne Token (Standalone, Vitest ohne Provider) den gleichen `navigator`-Pfad. Die IDE stellt den Token mit `TauriClipboardBackend` bereit. Grenzpruefung im Web-Modus in TS mit denselben Konstanten (dort gibt es kein Rust).

### E4 Vertrag Editor -> Host (`CompareWithClipboardOutcome`)

```ts
type CompareWithClipboardOutcome =
  | {
      kind: 'ready';
      bufferId;
      fileName;
      filePath: string | null;
      language;
      source: EditorCompareSource;
      clipboardText: string;
      clipboardByteLen: number;
      clipboardLineCount: number;
      clipboardEol: CompareEol;
    }
  | { kind: 'clipboardEmpty' }
  | { kind: 'clipboardUnavailable'; reason: string }
  | {
      kind: 'tooLarge';
      side: 'editor' | 'clipboard';
      size: number;
      limit: number;
      unit: 'bytes' | 'lines';
    }
  | { kind: 'noTextBuffer' }
  | { kind: 'failed'; message: string };
```

Zusammenstellung in `packages/super-editor/src/editor-compare-clipboard.helper.ts` (lazy per `import()` beim Ausloesen geladen): erst `getCompareSource` anstossen (Zustand beim Ausloesen), parallel `readSystemText()`, beide per `Promise.allSettled`; Reihenfolge der Problemfaelle: `noTextBuffer` -> Editor-Fehler (`tooLarge` / `failed`) -> Clipboard (`clipboardEmpty` / `clipboardUnavailable` / `tooLarge`). Sequenzzaehler im `EditorMenusTabsService`: ein zweites Ausloesen verwirft das Ergebnis des ersten.

`SuperEditorComponent`: neues Input `compareWithClipboardEnabled` (Standard `false`), oeffentliche Methode `compareWithClipboard()` fuer die Action, Output `compareWithClipboardRequested` traegt das Outcome. Kontextmenue: Eintrag nur, wenn das Input `true` ist (Annahme A2: ein Angular-Output verraet nicht, ob jemand zuhoert; ein explizites Input ist pruefbar) **und** ein Text-Buffer aktiv ist (nicht Raster-Bild, nicht SVG in reiner Vorschau). Label ueber i18n (`compareClipboard.menu`).

### E5 Host in der IDE

- Neuer Service `apps/ide/src/app/workbench/services/workbench-clipboard-compare.service.ts`: Action-Handler `editor.compareWithClipboard` (ohne Editor -> Toast `noTextBuffer`), `onOutcome()` -> Toast je Problemfall oder `request.set(data)`; `close()` setzt `request` auf `null` (Text verworfen) und gibt den Fokus an den Editor (`focusImeInput`), Caret/Selektion bleiben (es wird nichts am Buffer veraendert).
- Dialog im `workbench-modals-host.component.ts` per `@if (...) { @defer (...) { ... } }`.
- `onCompareWithClipboard` verschwindet aus `workbench-git.service.ts` und dem Controller; `openCustomDiff` bleibt unveraendert. Die `compare*`-Signale werden nicht angefasst.

### E6 Dialog `CompareClipboardDialogComponent` (`packages/file-compare`)

- Datei `compare-clipboard-dialog.component.ts` + `.css`, Logik in `compare-clipboard-dialog.helper.ts`; Export ueber `@dev-commander/file-compare`. Eingabe `CompareClipboardDialogData` (eigener, paketlokaler Typ - `file-compare` haengt nicht von `super-editor` ab): Dateiname, Pfad, Ordner, Selektion ja/nein, Startzeile, beide Texte mit Bytes/Zeilen/EOL.
- `dc-modal-dialog` mit `width="min(90rem, 96vw)"`, `height="88vh"` (die Modal-Regeln teilen beides durch `--dc-ui-zoom`), `[bodyScrollable]="false"`, eingebettetes `<dc-file-compare [embedded]="true" [leftReadOnly]="true" [rightReadOnly]="true" [collapseUnchanged]="true">`, leere Ordner-/Merge-Eingaben (kein Ordner-Vergleich, kein Beispiel-Merge).
- Titel `Clipboard vs <Datei>`; Koepfe ueber das neue Input `paneMeta` von `<dc-file-compare>`: Label (`From clipboard`, `Selection from <Datei> (<Ordner>)` bzw. `<Datei> (<Ordner>)`, unbenannt: Tab-Titel), Infozeile (`N lines - X B - LF`), Tooltip (voller Pfad), Zeilenversatz. Mittige Kuerzung langer Ordnerpfade im Helper (Zeichengrenze), voller Pfad im Tooltip.
- Status-Region `aria-live="polite"` im Dialog: `N differences` / `1 difference` + `Difference i of N`; bei gleichem Inhalt `Contents are identical` (+ `(whitespace/case ignored)`, wenn Optionen aktiv). Ladezustand "Computing differences..." bis `<dc-file-compare>` das Ergebnis zur aktuellen Eingabe meldet; Diff-Fehler als Fehlzeile im Dialog (nicht still). Erste Abweichung wird nach dem ersten Ergebnis angesprungen (`revealDifference(0)`).
- Fokus beim Oeffnen auf dem Diff-Bereich (`data-autofocus`), Focus-Trap und `Escape` aus `dc-modal-dialog`, Fokus-Rueckgabe an den Editor ueber den Host.

### E7 Erweiterungen an `<dc-file-compare>` (999 Zeilen)

Vorher auslagern: Binaer-Erkennung/-Vorschau (`isBinaryDiff`, `binarySummaryLabel`, Hex-Previews) in `file-compare-binary.helper.ts`. Dann: Input `paneMeta: FileComparePaneMeta | null` (Label-Zusaetze, Infozeile, Tooltip, `lineNumberOffset` je Seite; rein darstellend), Signal `diffStatus: 'pending' | 'ready' | 'error'` + `diffError` (try/catch in `recomputeDiff`), Methode `revealDifference(index)`. Die Diff-Ansicht addiert den Versatz nur in der Anzeige (`row.leftLine + offset`); Hunk-Indizes, Inline-Edit-Schluessel und Review-Kommentare nutzen weiter die rohen Zeilen.

### E8 Grenzen (Messung 2.F)

Messung (Release-Build, Apple Silicon, `dc_diff::compute_diff` + `serde_json::to_string` des Ergebnisses, Wegwerf-Crate im Scratchpad):

| Fall (je Seite)                                    | 64 KiB | 128 KiB | 256 KiB | 512 KiB | 1 MiB               |
| -------------------------------------------------- | ------ | ------- | ------- | ------- | ------------------- |
| voellig verschiedene, sehr kurze Zeilen (`a123\n`) | 0,42 s | 1,40 s  | 5,1 s   | 19,7 s  | 70,8 s (JSON 51 MB) |
| aehnlich, jede 50. Zeile geaendert                 | 2 ms   | 5 ms    | 11 ms   | 32 ms   | 91 ms (JSON 31 MB)  |
| eine einzige sehr lange Zeile                      | <1 ms  | <1 ms   | <1 ms   | 1 ms    | 1,5 ms              |
| voellig verschieden, 80 Spalten                    | 6 ms   | 17 ms   | 52 ms   | 177 ms  | 651 ms              |

Die Laufzeit waechst quadratisch mit der **Zeilenzahl** eines grossen geaenderten Blocks (22.000 Zeilen ~1,4 s, 44.000 ~5 s), nicht mit den Bytes. 16 MiB waeren im schlechtesten Fall Stunden und ein JSON von Gigabytes. Entscheidung (Annahme A3): `MAX_COMPARE_TEXT_BYTES = 1 MiB` **und** `MAX_COMPARE_LINES = 20.000` je Seite, beide in Rust geprueft (Editor-Seite vor dem Materialisieren, Zwischenablage vor der Rueckgabe). Schlechtester Fall damit ~1,2 s Diff + < 0,1 s Serialisierung; realistische Faelle (aehnliche Texte) im Millisekundenbereich. Nichts wird abgeschnitten; `diff_compute` bleibt fuer alle anderen Aufrufer unveraendert. Large-File-Modus (`021`, ab 20 MiB oder 500.000 Zeilen) ohne Selektion faellt immer unter `tooLarge`; mit kleiner Selektion funktioniert der Vergleich.

### E9 Abgeloeste Editor-Fenster

Die Aktion funktioniert dort vollstaendig: `editor_compare_source` (Editor-Lesezugriff wie `editor_get_selected_text`) und `clipboard_read_text` kommen in `detached-editor.toml`; `diff_compute` ist dort schon erlaubt. Begruendung: das Fenster hostet den Editor (Bedingung aus 2.C.3), der Nutzer loest die Aktion dort ausdruecklich aus. **Nicht** freigegeben: `clipboard_write_text` (unveraendert nur Hauptfenster). Der bestehende Rust-Test "Detached editor windows have no clipboard IPC" wird zu "nur der Lesepfad" praezisiert (Testaenderung begruendet: Prompt 2.E.4 verlangt die Entscheidung, die alte Assertion stammt aus dem Schreibpfad-Prompt).

### E10 Standalone `apps/super-editor-app`

Abweichung (Annahme A4): **kein Dialog im Standalone**, der Eintrag erscheint dort nicht (Input `compareWithClipboardEnabled` bleibt `false`; der tote Eintrag ist weg). Gruende: das Standalone hat weder `diff_compute` noch einen Clipboard-Lesepfad (die Bridge kennt kein Clipboard-Plugin, `arboard` muesste dort neu eingebunden und abgesichert werden), keine Abhaengigkeit auf `@dev-commander/file-compare`, keinen Toast-Host fuer die Problemfaelle und keinen Real-Tauri-E2E-Treiber, mit dem sich das nachweisen liesse. Ein ungeprueftes Teil-Feature waere schlechter als ein fehlender Eintrag. `editor_compare_source` wird trotzdem in der Bridge registriert (der Prompt verlangt es fuer Manifest/Permissions; der Editor-Backend-Vertrag ist gemeinsam), damit ein Folge-Prompt nur noch die UI-Seite braucht. Offen fuer den Eigentuemer.

### E11 Einstiegspunkte

Kontextmenue (Position wie heute, Icon `git-diff`, i18n-Label), Action `editor.compareWithClipboard` (`when: 'editor'`, kein Standard-Shortcut, Kategorie `View` wie WebStorm, Titel ueber `action.editor.compareWithClipboard`), natives Menue `View`/`Ansicht` (EN `Compare with Clipboard`, DE `Mit Zwischenablage vergleichen`; Zaehltest 79 -> 80, Paritaets-Gate). Alle drei landen in `SuperEditorComponent.compareWithClipboard()` und damit in derselben Logik; jeder Einstieg prueft selbst den Text-Buffer (Lessons 20).

---

## 3. IPC-Vertraege

| Command                 | Crate/Datei                                                                                                                                         | Rechte                                                                 | Eingabe                                                 | Ausgabe                                                                                           | Fehler                                                                                                                                                                                 |
| ----------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- | ------------------------------------------------------- | ------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `editor_compare_source` | IDE: `apps/ide/src-tauri/src/editor_compare_commands.rs`; Bridge: `apps/tauri-bridge/src/editor_compare.rs`; Logik `dc-editor-core::compare_source` | `main-ide.toml`, `detached-editor.toml`, Standalone `main-window.toml` | `bufferId: string`, `viewId?: 'primary' \| 'secondary'` | `CompareSource { text, wholeDocument, start, end, startLine, lineCount, byteLen, eol, revision }` | unbekannter Buffer: `NotFound` (bestehendes `with_session`); `errors.compare.tooLarge` / `errors.compare.tooManyLines` (`InvalidInput`, Params `size`/`lines`, `limit`, `side=editor`) |
| `clipboard_read_text`   | `apps/ide/src-tauri/src/clipboard_commands.rs`                                                                                                      | `main-ide.toml`, `detached-editor.toml`                                | -                                                       | `ClipboardText` (`text` / `empty` / `unavailable`)                                                | `errors.compare.tooLarge` / `tooManyLines` mit `side=clipboard`; Worker-Fehler `Internal`                                                                                              |

Beide `async` + `spawn_blocking`. `editor_compare_source` im Remote-Modus aus dem lokalen Spiegel. Nicht Trust-gated (`editor_get_selected_text` ist es auch nicht; die Zwischenablage ist kein Workspace-Inhalt).

TS: `EditorBackendApi.getCompareSource(bufferId, viewId?)` (Pflichtmethode, Tauri-Adapter + `InMemoryEditorBackend` mit gleicher Semantik inkl. Grenzen), `TauriClipboardBackend.readSystemText()`, Token `EDITOR_SYSTEM_CLIPBOARD`.

---

## 4. Annahmen ohne Rueckfrage

- **A1** (ueberholt, siehe 10.2: exakt wie Cmd/Ctrl+C) Mehrfach-Carets: nur die primaere Selektion zaehlt (Prompt 2.A.1); ist sie leer, die ganze Datei - auch wenn eine sekundaere Selektion nicht leer ist (so verhaelt sich auch WebStorm mit Multi-Caret: Primary Caret).
- **A2** "Ohne Abnehmer kein Eintrag" ueber ein explizites Input `compareWithClipboardEnabled` statt einer Output-Introspektion.
- **A3** Grenze 1 MiB **und** 20.000 Zeilen je Seite (Messung E8) statt 16 MiB.
- **A4** Standalone ohne Dialog (E10).
- **A5** Editor-Seite mit dem Zeilenende der Datei (E1), nicht als LF-normalisierter Rope-Text - "Text wie er ist" bezieht sich auf die Datei.
- **A6** macOS-Ablehnung des Pasteboard-Zugriffs ist mit arboard nicht von "kein Text" unterscheidbar -> `Empty`.
- **A7** Kategorie der Action `View` (WebStorm fuehrt `Compare with Clipboard` im Menue View).
- **A8** Infozeilen-Format `N lines · 1.2 KB · LF` (EN) / `N Zeilen · 1,2 KB · LF` (DE); Groessen mit `Intl.NumberFormat` der aktiven Sprache.

---

## 5. Testplan

### Rust (`crates/dc-editor-core/src/compare_source.rs`)

- Selektion vorwaerts/rueckwaerts, mitten in der Zeile, ueber Zeilenende, Umlaute/Emoji/CJK (Spalten in Skalaren, Bytes UTF-8), ohne Selektion = ganzes Dokument, Mehrfach-Carets (primaere leer + sekundaere nicht leer -> ganzes Dokument; primaere nicht leer -> nur sie), sekundaere Ansicht, leeres Dokument (`line_count` 0, `eol` None).
- `start_line`/`line_count`/`eol`: LF-, CRLF-, CR-Dokument (Ausgabe mit Datei-Endung, `byte_len` inkl. Endung), ohne Umbruch, abschliessender Umbruch.
- `revision` aendert sich nach Edit.
- Grenze: Bereich ueber `MAX_COMPARE_TEXT_BYTES` bzw. `MAX_COMPARE_LINES` -> Fehler mit Key/Params; Nachweis "ohne String": Pruefung erfolgt auf Rope-Kennzahlen vor `slice.to_string()` (Test ueber eine Zaehlfunktion, die keinen String baut, plus Struktur der Funktion; der Test misst zusaetzlich, dass ein 64-MiB-Dokument in < 50 ms abgelehnt wird).
- `detect_compare_eol`: LF, CRLF, CR, gemischt, ohne.
- `check_compare_text_limits` an/ueber der Grenze, Mehrbyte-Zeichen.

### Tauri/Bridge

- `editor_compare_source` unbekannter Buffer -> definierter Fehler (IDE und Bridge, wie Nachbartests).
- `clipboard_read_text` ueber eine injizierbare Lesefunktion: `text`/`empty` (leerer String und `ContentNotAvailable`)/`unavailable`, Grenze Bytes und Zeilen in Rust (Text erreicht den Aufrufer nicht).
- Rechte: beide Commands in `main-ide.toml` und `detached-editor.toml`, `clipboard_write_text` weiter nicht in `detached-editor.toml`, keine Plugin-Rechte.
- `menu.rs`: Eintrag `editor.compareWithClipboard` in `View` EN/DE, Zaehler 80.
- `pnpm ipc:check`, `pnpm ipc:types:check` (neue Typen `CompareSource`, `CompareEol`, `ClipboardText` in `ipc-types.ts`), Adapter-Vertragstest in `ipc-contract-generated.spec.ts`.
- Windows-Lints: neue Rust-Stellen ohne `#[cfg]`; `cargo clippy --target x86_64-pc-windows-msvc` versuchen (Lessons 28).

### Vitest

- `packages/super-editor`: Helper-Outcome je Fall (`ready` mit Selektion nur Selektionstext, ohne Selektion ganzes Dokument, `getBufferText` wird nicht aufgerufen; `noTextBuffer`, `tooLarge` editor/clipboard, `clipboardEmpty`, `clipboardUnavailable`, `failed`); Sequenzzaehler verwirft das alte Ergebnis; `readSystemText()`: Ring gefuellt + System leer -> `empty`, kein neuer Verlaufseintrag, Fehler -> `unavailable`, Token bevorzugt; Kontextmenue ohne `compareWithClipboardEnabled` ohne Eintrag, mit Bild-Buffer ohne Eintrag; Rechtsklick (`button 2`) laesst Selektion stehen; `InMemoryEditorBackend.getCompareSource` gleiche Semantik wie Rust (Kernfaelle inkl. CRLF, Grenze).
- `packages/file-compare`: Dialog - Clipboard links/Editor rechts, Titel/Koepfe (mit/ohne Selektion, unbenannt), Zeilenversatz Side-by-Side und Unified, Infozeilen, "identisch" (+ Optionen-Zusatz), `F7`/`Shift+F7`, beide Seiten read-only (keine Apply/Save/Swap-Bedienelemente), Ladezustand, Fehlerzustand bei Diff-Fehler, veraltete Antworten verworfen, `Escape` schliesst, Focus-Trap (Tab/Shift+Tab bleiben im Dialog), axe hell/dunkel; Helper (mittige Kuerzung, Infozeile, EOL-Erkennung).
- `apps/ide`: Service - jeder Problemfall Toast + kein Dialog, `ready` oeffnet Dialog, Compare-Slot (`hasCustomCompare` vorher gesetzt) unveraendert, `close()` verwirft Text und fokussiert den Editor; Action `editor.compareWithClipboard` registriert, ruft `editorRef().compareWithClipboard()`, ohne Editor Toast; Katalog-Eintrag ohne Shortcut; die zwei `noop`-Stellen ersetzt.
- Ein-Worker-Lauf (`isolate:false`) der neuen/geaenderten Specs zusammen mit Nachbarn (Lessons 11).

### Desktop-E2E (`e2e/desktop/compare-with-clipboard.spec.ts`)

Fixture-Workspace (mit `package.json`), Dateien vor App-Start: `a.ts` (Block) und `b.ts` (> 100 Zeilen Vorlauf, derselbe Block mit einer geaenderten und einer fehlenden Zeile). Systemzwischenablage vorher sichern und am Ende wiederherstellen (macOS `pbpaste`/`pbcopy`, Windows `Get-Clipboard`/`Set-Clipboard`, Linux `xclip`/`wl-paste`; ohne Werkzeug keine Wiederherstellung moeglich -> Annotation).

1. `a.ts` oeffnen, Block per Tastatur selektieren, `Cmd/Ctrl+C` (echter Editor-Kopierpfad); per OS-Werkzeug pruefen, dass er in der Systemzwischenablage liegt (Linux: falls WebKitGTK das Schreiben verweigert, Annotation + Setzen per `xclip`, Nebenbefund statt stillem Ueberspringen).
2. `b.ts` oeffnen, Block selektieren, Kontextmenue `Compare with Clipboard` -> Dialog, Titel `Clipboard vs b.ts`, rechter Kopf `Selection from b.ts (...)`.
3. Rechte Zeilennummern ab echter Startzeile, Zaehler `2 differences`, `F7` springt (Status `Difference 2 of 2`).
4. `Escape`; ohne Selektion -> rechter Kopf ohne `Selection from`, rechte Seite enthaelt Inhalt der ganzen Datei.
5. Leere Zwischenablage (OS-Werkzeug leert) -> Toast `The clipboard contains no text`, kein Dialog.
6. Command Palette -> `Compare with Clipboard` -> derselbe Dialog.
7. Nach dem Schliessen: Caret/Selektion unveraendert (Frame), Buffer nicht dirty, vorher geoeffneter Compare-Slot (Bottom Dock, per `openCustomDiff` gesetzt) unveraendert.
   Zusaetzlich: CRLF-Zwischenablage gegen LF-Datei -> `Contents are identical` mit Infozeilen `CRLF`/`LF`; Text ueber der Grenze -> Toast mit Groesse/Grenze. Zweimal hintereinander gruen, zusaetzlich mit `GIT_CONFIG_GLOBAL=<win-gitconfig>` (Lessons 9/12). Warten immer auf Inhalt (Zaehlertext, Zeilennummer), nie auf feste Zeit.
   CI: Windows (PowerShell) und Linux (`xclip`, in CI installiert) bedienen die Zwischenablage; es laeuft dieselbe Spec. Ohne Werkzeug (z. B. Linux ohne xclip) wird der betroffene Schritt mit Annotation uebersprungen und das im Bericht genannt.

### Lessons-Checkliste (vorab eingeplant)

4/18 (leer/nicht lesbar/zu gross ehrlich, kein Rueckfall), 5 (Aktion veraendert keine Datei, dirty-Puffer wird mit seinem aktuellen Inhalt verglichen - kein Speichern noetig; E2E prueft "nicht dirty" danach), 6/25 (Bestandseinstiege: `openCustomDiff`-Aufrufer `rg`, Bottom-Dock-Compare unveraendert, Paste/`readText()` unveraendert, Kontextmenue-Reihenfolge), 8 (Einstufung E2), 9/10/28 (CRLF in Datei und Zwischenablage, Pfadnormalisierung in E2E, keine neuen `#[cfg]`), 11/12 (Ein-Worker-Lauf, inhaltsbasiertes Warten), 20 (vier Einstiege inkl. Standalone ohne toten Eintrag), 21/30 (Focus-Trap-Test; Dialog haelt keine Eingaben, `Escape` darf ihn schliessen).

---

## 6. Betroffene Dateien (Plan)

Rust: `crates/dc-editor-core/src/compare_source.rs` (neu), `lib.rs`; `apps/ide/src-tauri/src/editor_compare_commands.rs` (neu), `clipboard_commands.rs`, `lib.rs`, `command_manifest.rs`, `menu.rs`, `permissions/{main-ide,detached-editor}.toml`, `Cargo.toml` (`arboard`), `examples/ipc_export_editor/mod.rs`; `apps/tauri-bridge/src/editor_compare.rs` (neu), `lib.rs`; `apps/super-editor-app/src-tauri/{src/main.rs,src/command_manifest.rs,permissions/main-window.toml}`.
TS: `packages/super-editor/src/{editor-backend.models.ts, editor-clipboard.service.ts, editor-compare-clipboard.helper.ts (neu), editor-compare-clipboard.models.ts (neu), editor-context-menus.helper.ts, editor/editor-menus-tabs.service.ts, super-editor.component.ts, in-memory/in-memory-compare-source.helper.ts (neu), in-memory/in-memory-editor.backend.ts}`; `packages/tauri-adapters/src/{editor.ts, clipboard.ts}`; `packages/file-compare/src/{compare-clipboard-dialog.*, file-compare-binary.helper.ts, file-compare.component.ts, file-compare-diff-view.component.ts, file-compare.models.ts, index.ts}`; `packages/ui-kit/src/{actions/action-catalog.service.ts, i18n/catalogs/*-compare.ts}`; `apps/ide/src/app/{app.html, app.config.ts, workbench/...}`; `scripts/{check-ipc-wiring.mjs, check-i18n.mjs}`; `e2e/desktop/compare-with-clipboard.spec.ts`; `docs/architecture.md`; `THIRD_PARTY_NOTICES.md`.

---

## 7. Nebenbefunde (nicht in diesem Prompt umgesetzt)

- Editor-Kopieren (`EditorClipboardService.copyText`) nutzt `navigator.clipboard.writeText` nach einem `await`; auf WebKitGTK laut `clipboard_commands.rs` unzuverlaessig. Kandidat: nativer Schreibpfad fuer Editor-Kopieren.
- `<dc-file-compare>` laedt beim Erzeugen Ordner-Vergleich und Beispiel-Merge (Default-Inputs `/workspace/main`, Beispieltexte); alle eingebetteten Nutzer (Local History, Bottom Dock) zahlen dafuer IPC-Aufrufe.
- `dc_diff::compute_diff` ist quadratisch in der Zeilenzahl grosser geaenderter Bloecke (E8); andere Einstiege (Compare Files, Git-Diff) haben keine Grenze.

---

## 8. Nachtrag (nach der Umsetzung)

### 8.1 Abweichungen vom Plan

- **Specs liegen unter `apps/ide/src/app`**, nicht in den Paketen: `pnpm test` fuehrt nur `apps/ide/src/**/*.spec.ts` aus (die 20 Specs unter `packages/*/src` laufen in keinem Gate - Nebenbefund). Der Helper ist dafuer zusaetzlich als Subpath `@dev-commander/super-editor/compare-clipboard` exportiert (kein statischer Import aus `core`, damit er lazy bleibt).
- **Zeilenzaehlung im Rope** ueber `char_to_line` (O(log n)) statt Chunk-Scan: der erste Ansatz brauchte fuer ein 64-MiB-Dokument im Debug-Build > 500 ms; ropey zaehlt mit Feature `cr_lines` nur LF/CR/CRLF, der Rope ist LF-normalisiert.
- **Der Clipboard-Read passiert erst nach erfolgreichem Schnappschuss** (statt parallel): ist die Editor-Seite zu gross oder fehlt der Buffer, wird die Zwischenablage gar nicht gelesen (keine unnoetige macOS-Systemabfrage).
- **axe fand Verstoesse in `<dc-file-compare>` selbst** (gilt fuer alle Diff-Ansichten): `aria-label` ohne Rolle am Mittelsteg, nicht fokussierbarer Scrollbereich, Syntaxfarben auf eingefaerbten Zeilen 4,46:1 (hell) bzw. 4,12:1 (dunkel). Behoben in `fe7af3e` (Rolle `group`, Panes `role=region tabindex=0` mit Fokusrahmen, Syntaxfarben auf geaenderten Zeilen 28 % Richtung Editor-Textfarbe).
- **Toolbar-Labels** der eingebetteten Compare-Toolbar (`Collapse Equal`, `WS: Exact`, `Case`, `Read Change`) bleiben englisch (Prompt 2.G: nicht Teil dieses Prompts).
- **Windows-Clippy-Gegencheck** (`cargo clippy --target x86_64-pc-windows-msvc`) scheitert lokal am C-Cross-Compile von `ring`; die neuen Rust-Stellen enthalten kein `#[cfg]`, `arboard` kapselt die Plattformen. Bewertung bleibt beim CI-Lauf.

### 8.2 Protokoll Handpruefungen (macOS 27.2.1, Debug-Binary `--features desktop-e2e`)

Durchgefuehrt per Wegwerf-Sonde am echten Binary (nicht committet), Zwischenablage jeweils gesichert und wiederhergestellt:

| Pruefung                                                                     | Ergebnis                                                                                                                                                                                                                                                                                                           |
| ---------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Text aus einer anderen App (`pbcopy`-Prozess) -> Vergleich                   | Dialog mit genau diesem Text links, keine WebView-Blase, keine Systemabfrage (macOS-Pasteboard-Schutz nicht aktiv). Auch in der Desktop-E2E bei jedem Lauf.                                                                                                                                                        |
| Bild in der Zwischenablage (`osascript ... «class PNGf»`)                    | Toast "The clipboard contains no text / Copy some text first. Images and files cannot be compared.", kein Dialog.                                                                                                                                                                                                  |
| Sehr grosser Text (1 MiB + 10 B)                                             | Toast "The clipboard text is too large to compare" mit "1,048,586 B (limit 1,048,576 B)", kein Dialog (Desktop-E2E).                                                                                                                                                                                               |
| Selektion mitten in einer Zeile mit Umlauten/Emoji (`äöü 😀`, Spalten 16-21) | rechter Kopf `Selection from h.ts (...)` mit mittig gekuerztem Ordner, Infozeile `1 line · 11 B · no line break`, Zeilennummer 1, `Contents are identical`.                                                                                                                                                        |
| CRLF-Text gegen LF-Datei                                                     | `Contents are identical`, linke Infozeile `CRLF` (Desktop-E2E).                                                                                                                                                                                                                                                    |
| Echter Mausklick (Nutzergeste) auf den Eintrag                               | **offen - Handpruefung Eigentuemer.** Die Sonde treibt die WebView per JS; eine echte Maus haette eine Bildschirmsteuerungs-Freigabe gebraucht, die ohne erreichbaren Eigentuemer nicht erteilt werden kann. Der native Pfad haengt nicht von einer Geste ab (Rust liest), daher ist keine Abweichung zu erwarten. |
| Abgeloestes Editor-Fenster                                                   | Rechte vergeben und per Rust-Test geprueft; die Bedienung im Fenster ist **nicht** automatisiert (der E2E-Treiber spricht nur das Hauptfenster an) - offen fuer den Eigentuemer.                                                                                                                                   |
| Standalone Super-Editor                                                      | kein Eintrag (Input `compareWithClipboardEnabled` = `false`), damit kein toter Eintrag mehr (E10).                                                                                                                                                                                                                 |

Windows (WebView2) und Linux (WebKitGTK): Bewertung ueber Doku (1.1) und den CI-Lauf der Desktop-E2E (Windows: PowerShell `Set-Clipboard`/`Get-Clipboard -Raw`; Linux: `xclip`, in CI installiert). Erreicht das Editor-Kopieren dort die Systemzwischenablage nicht, setzt die Spec den Text per OS-Werkzeug und vermerkt eine Annotation (auf macOS ist das ein Fehler) - das ist der Nebenbefund aus Abschnitt 7, nicht Teil dieses Prompts.

### 8.3 Messwerte

- Initial-Bundle der IDE: 1.455.224 Bytes (Basis 1.449.200, +6.024; Warnschwelle 1.480.000). Dialog, Host-Komponente und Outcome-Helper sind lazy.
- Desktop-E2E `compare-with-clipboard.spec.ts`: 5 Laeufe gruen (davon einer mit `GIT_CONFIG_GLOBAL=<win-gitconfig>`), 5,0 - 9,5 s.

## 9. Nachtrag "Abnahme Runde 1"

### 9.1 Linux: Selektion nach dem Schliessen verloren (kritisch 1)

**Ursache (Code-Lektuere, Linux lokal nicht ausfuehrbar):** Der Editor spiegelt einige Zeilen samt Selektion in eine versteckte `<textarea>` (`buildScreenReaderTextareaState`). `onImeBlur` leert diese Textarea, wenn der Dialog den Fokus nimmt. Beim Zuruecksetzen des Fokus (`dc-modal-dialog.restoreFocus`, danach `focusImeInput`) wurde die Textarea **nicht** neu befuellt. Ein `select`-Ereignis der Textarea laeuft in `onImeSelectionChange`, das die DOM-Selektion (jetzt `0/0` in einer leeren Textarea) auf den Editor zurueckabbildet und per `setCaret` die Editor-Selektion kollabiert. WKWebView feuert beim Fokussieren kein `select`, WebKitGTK schon (das erklaert "nur Linux, auch im Retry"). F7 bubbelt zwar bis `document`, dort haengt aber kein Editor-Handler (F7 ist in keiner Keymap belegt) - nicht die Ursache.
**Aenderung:** `EditorPointerService.onImeFocus` ruft `EditorImeInputService.restoreAfterFocus(pane, frame)`: Textarea aus dem aktuellen Frame neu befuellen und `select`-Ereignisse fuer 300 ms als Engine-Echo ignorieren; zusaetzlich bildet `onImeSelectionChange` nichts ab, solange `textarea.value` nicht dem gespiegelten Zustand entspricht. Damit haengt die Editor-Selektion nicht mehr vom DOM-Fokusverhalten der Engine ab. Test: Vitest "keeps the selection when the focus returns from a dialog (blur, refocus, select event)" (simuliert Blur, `select` mit Offset 0 in der geleerten Textarea, Refokus, weiteres `select`; kein `setCaret`/`setSelection`, Selektion im Backend unveraendert). Die E2E-Assertion bleibt unveraendert scharf.

### 9.2 Windows: CRLF in der Systemzwischenablage (kritisch 2)

WebView2 schreibt beim Editor-Kopieren CRLF in die Windows-Zwischenablage (Windows-Konvention). Das Produkt meldet das ehrlich (`CRLF` in der Infozeile). Der Diff vergleicht mit `ignoreEol` (Standard an) und zeigt fuer eine LF-Datei gegen eine CRLF-Zwischenablage keine Zeile als geaendert. Damit das nicht still passiert, nennt der Status bei sonst gleichem Inhalt jetzt ausdruecklich `Contents are identical (only the line endings differ: CRLF vs. LF)` (DE: `Inhalte sind identisch (nur die Zeilenenden unterscheiden sich: ...)`); wer die Unterschiede sehen will, schaltet die EOL-Option ab (im eingebetteten Modus nicht sichtbar, wie bisher). Die Spec leitet die erwartete EOL der linken Infozeile aus dem tatsaechlichen Systeminhalt ab (per OS-Werkzeug gelesen); alle anderen Assertions bleiben unveraendert, der CRLF-Schritt erwartet den neuen, praeziseren Status.

### 9.3 macOS: verweigerte Freigabe (wesentlich 3)

Nachgelesen in den AppKit-Headern (objc2-app-kit 0.3.2, `NSPasteboardAccessBehavior`): `Default` (noch nie gefragt), `Ask`, `AlwaysAllow`, `AlwaysDeny`; Property `accessBehavior` ab macOS 15.4. Bei Ablehnung liefert `stringForType` `nil`, arboard meldet `ContentNotAvailable` - wie bei einem leeren Pasteboard. Umsetzung (`clipboard_commands.rs`, Modul `pasteboard` hinter `#[cfg(target_os = "macos")]`, Gegenstueck ohne cfg-Lints fuer andere Plattformen): nach `ContentNotAvailable` gilt der Lesezugriff als verweigert, wenn `accessBehavior == AlwaysDeny` (Selektor-Pruefung fuer aeltere macOS) oder das Pasteboard einen Texttyp (`NSPasteboardTypeString`) meldet, der nicht lesbar war. Ergebnis `ClipboardText::Unavailable { denied: true }`, die IDE zeigt "Access to the clipboard was denied" mit Hinweis auf Systemeinstellungen > Datenschutz & Sicherheit (EN/DE). Im Browser/Vitest gilt `NotAllowedError` als `denied`. Tests: `read_maps_text_empty_and_unavailable` (Abbildung `Refused`), Vitest Outcome und Toast. Die Systemabfrage selbst ist ohne Bedienung durch den Eigentuemer nicht am Geraet pruefbar (offen).

### 9.4 Mehrfach-Carets und Blockauswahl (gering 4)

WebStorm-Paritaet "zuletzt gesetzter Caret" haette eine neue, ueberall mitzufuehrende Caret-Identitaet im Kern verlangt (alle Caret-Operationen sortieren und mergen). Begruendete Regel stattdessen: die Editor-Seite ist **das, was Cmd/Ctrl+C kopieren wuerde** - Blockauswahl: alle Blockzeilen inkl. leerer Kurzzeilen; sonst alle nicht leeren Selektionen in Dokumentreihenfolge, mit Zeilenumbruch verbunden; Carets ohne Selektion zaehlen nicht. Damit verwirft ein zusaetzlicher Caret nie eine Selektion, und "Block kopieren, mit demselben Block vergleichen" ist identisch. `lineNumbersExact = false` bei nicht benachbarten Selektionen (Dialog nummeriert dann ab 1). Tests: `an_extra_caret_never_discards_a_selection`, `several_selections_are_joined_like_copy`, `block_selection_compares_what_copy_copies`, `block_selection_with_an_empty_first_row_keeps_the_block`. Der fruehere Test `primary_selection_wins_over_secondary_carets` ist ersetzt (die Anforderung hat sich mit der Abnahme geaendert).

### 9.5 Gemischte Zeilenenden (gering 5)

Das Dokument normalisiert beim Laden weiterhin auf eine Endung (keine Aenderung am Speicherverhalten), merkt sich aber jetzt `mixed_line_endings` (in `Document::from_text` und im Streaming-Loader; geloescht durch `set_line_ending`). `CompareSource.mixedEolOnLoad` fuehrt zur Infozeile `CRLF (file had mixed line endings when opened)`. Tests: `mixed_line_endings_on_load_are_reported`, `streaming_load_detects_mixed_line_endings`, Vitest im Dialog.

### 9.6 Weitere Punkte

- **6 i18n-Gate:** beide Templates in `ENFORCED_TEMPLATES`, Gate gruen (35 Templates).
- **7 Ladezustand vor dem Dialog:** Output `compareWithClipboardBusy` (true beim Start, false mit dem Ergebnis); die IDE zeigt nach 250 ms einen dauerhaften Hinweis "Reading the clipboard..." und entfernt ihn mit dem Ergebnis (schnelle Lesevorgaenge zeigen nichts). Tests: Host-Spec "shows a busy hint ..." und "the editor reports busy around a slow clipboard read".
- **8 Natives Menue an alle Fenster:** (in Runde 2 durch `emit_to` in Rust ersetzt, siehe 10.7) `shouldRunNativeMenuAction` liess `editor.compareWithClipboard` nur im fokussierten Fenster laufen (`document.hasFocus()` im Listener von `dc://menu-action`). Der uebrige Menue-Altbestand (alle anderen Aktionen laufen weiterhin in jedem Fenster) ist nur benannt, nicht umgebaut. Test im Host-Spec.

### 9.7 Nebenbefunde der Abnahme (nur Liste)

`dc_diff` im Debug-Build sehr langsam (87 s fuer 20.000 verschiedene Zeilen), andere Diff-Einstiege ohne Grenze; `editor_compare_source` im Standalone ohne Aufrufer; zwei zusaetzliche Tab-Stopps in allen Diff-Ansichten durch `role=region tabindex=0`; natives Menue loest alle uebrigen Aktionen in allen Fenstern aus.

## 10. Nachtrag "Abnahme Runde 2"

### 10.1 G1: zustandsbasierte Echo-Erkennung statt 300-ms-Fenster

Das Zeitfenster (Runde 1) ist entfernt. `EditorImeInputService.restoreAfterFocus` setzt `focusEchoPending`; das Flag endet mit der naechsten Taste (`onKeydownStart`), Texteingabe (`onImeInput`) oder echten Selektion. Solange es gesetzt ist, gilt ein `select` als Echo der Engine, wenn er nur einen kollabierten Caret an den Anfang oder das Ende der Spiegel-Textarea setzt (das, was WebKitGTK beim Fokussieren einer geleerten/neu befuellten Textarea wiederherstellt); das Echo wird nicht uebernommen, die DOM-Selektion wird auf den gespiegelten Editorzustand zurueckgesetzt (keine stille Abweichung). Jede andere Selektion ist echt und wird sofort uebernommen. Unveraendert: kein Abbilden, solange `textarea.value` nicht der Spiegelung entspricht. Bekannte Grenze: ein Screenreader, der direkt nach dem Fokus (vor jeder Taste) den Caret genau an Anfang/Ende der Spiegelung setzt, wird als Echo behandelt; die Spiegelung zeigt dann weiter die Editor-Selektion. Tests: "keeps the selection when the focus returns from a dialog", "applies a genuine textarea selection right after the focus (screen reader path)", "ignores a late focus echo (no time window) and keeps the DOM in sync" (Echo nach 400 ms).

### 10.2 G2: exakt wie Cmd/Ctrl+C

Regel jetzt ohne Ausnahme: sobald ein Caret eine Selektion hat, liefert jeder Caret sein Segment (auch leer) in Dokumentreihenfolge, verbunden mit `\n` - identisch mit `copy_selection_or_lines`/`editor_get_selected_text`. Selektion in Zeile 5 plus Caret in Zeile 2 ergibt also `"\nline"` wie Cmd+C. Ohne jede Selektion das ganze Dokument (Cmd+C wuerde dann ganze Zeilen kopieren; der Prompt verlangt hier das Dokument). Test `a_caret_without_selection_contributes_like_copy` (vergleicht direkt mit `copy_selection_or_lines`). Doc-Kommentare (`editor_compare_commands.rs`, `tauri-bridge/src/editor_compare.rs`, `CompareSource.whole_document`) und E1/A1 angeglichen.

### 10.3 G3: lineNumbersExact

Exakt nur, wenn jedes Segment auf der Zeile nach dem Ende des vorigen beginnt **und** das vorige nicht mit eigenem Zeilenumbruch endet (sonst erzeugt der Trenner eine Leerzeile, die im Dokument nicht existiert). Test `selection_ending_with_a_line_break_is_not_numbered_as_exact`.

### 10.4 G4: EditorConfig loescht das Mixed-Flag nicht mehr

`Document::set_line_ending` (auch von `apply_editorconfig` beim Oeffnen benutzt) laesst das Flag stehen; geloescht wird es nur durch die ausdrueckliche Wahl des Nutzers (`EditorSession::set_line_ending`, der Weg des IPC-Commands `editor_set_line_ending`) und beim Speichern (`atomic_save`, `mark_saved_at_revision` - danach ist die Datei einheitlich). Begruendung: das Flag beschreibt die Datei, wie sie geoeffnet wurde; EditorConfig ist keine Nutzeraktion. Test `editorconfig_on_open_keeps_the_mixed_flag_user_choice_and_save_clear_it`.

### 10.5 G5: In-Memory-Backend mit gleicher Semantik

`in-memory-compare-source.helper.ts` bildet die Segmente wie `getSelectedTextInMemory` (alle Carets, sobald einer selektiert) und berechnet `lineNumbersExact` nach derselben Regel. Vitest "uses the same copy semantics as Rust for several carets", "marks a selection ending with a line break as not exactly numbered". Einzige Abweichung: `mixedEolOnLoad` ist dort immer `false` (der In-Memory-Puffer kennt keinen Ladezustand; nur Web-Modus/Vitest).

### 10.6 G6: Lizenzen

`objc2` (MIT), `objc2-foundation` (MIT), `objc2-app-kit` und `objc2-web-kit` (Zlib OR Apache-2.0 OR MIT), nachgeprueft in den `Cargo.toml` der Crates, in `THIRD_PARTY_NOTICES.md` ergaenzt.

### 10.7 Nebenbefund natives Menue (umgesetzt, klein und sicher)

`document.hasFocus()` im WebView haengt unter WebKitGTK/WebView2 davon ab, ob die WebView selbst den Fokus hat; ein Menueklick koennte dort still wirkungslos bleiben. Daher entscheidet jetzt Rust: `menu.rs::emit_menu_action` schickt `editor.compareWithClipboard` per `emit_to` nur an das fokussierte Webview-Fenster (`is_focused`), ersatzweise an das Hauptfenster; der Filter im Frontend ist entfernt. Alle anderen Menue-Eintraege gehen unveraendert an alle Fenster (Altbestand, nur benannt). Test `clipboard_compare_menu_action_targets_one_window`. Ein echter Menueklick unter Linux/Windows bleibt Handpruefung.

### 10.8 Nebenbefunde (nur Liste)

Bridge-Wrapper `editor_compare_source` ohne eigenen Test (Logik in `EditorSessionStore::compare_source` getestet); uebrige native Menue-Aktionen laufen in allen Fenstern.

## 11. Abnahme Runde 3 und Abschluss durch den Orchestrator: Status "Teilweise"

Die dritte unabhaengige Abnahme (Stand `3e97f00`) bestaetigte am echten Binary Copy-Semantik (Systemzwischenablage nach echtem Cmd+C === Vergleichstext in fuenf Faellen), Zeilennummern, gemischte Zeilenenden inkl. EditorConfig, ehrlichen Clipboard-Read, Dialog und Fokus sowie die zustandsbasierte Echo-Erkennung; CI-Lauf 49083297832 war auf Ubuntu, Windows und macOS (Verify) gruen. Sie fand aber:

- **W1 (wesentlich):** `emit_to` aus `menu.rs` begrenzte die Zustellung nicht. Tauri 2.13 stellt ein `emit_to(label)` jedem Listener mit Ziel `Any` zu (`match_any_or_filter` in `tauri/src/event/listener.rs`); der Menue-Listener nutzte `listen()` mit Standardziel `Any`. Am Binary oeffnete ein an ein anderes Fenster adressierter Menuebefehl den Dialog im Hauptfenster (Regression gegenueber Runde 1, deren Frontend-Filter in `f33deab` entfernt worden war). **Vom Orchestrator nach Runde 3 behoben:** neue Adapter-Funktion `listenDesktopEventForThisWindow` (`packages/tauri-adapters/src/ipc.ts`, `getCurrentWebviewWindow().listen`, Ziel `WebviewWindow <label>`), genutzt fuer `dc://menu-action` in `workbench-project.service.ts`. Broadcasts (`emit`, alle uebrigen Menue-Eintraege) erreichen ein fensterbezogenes Ziel weiterhin. Nachweis: Vitest `desktop-event-window-target.spec.ts` (Registrierung mit Fensterziel; `listenDesktopEvent` bleibt `Any`) und ein neuer Schritt in `e2e/desktop/compare-with-clipboard.spec.ts` (an ein fremdes Fenster und an das eigene Fenster adressiert -> genau ein Dialog; mit dem alten Listener rot: 2 statt 1). Diese Korrektur ist nicht mehr unabhaengig abgenommen.
- **G1 (gering, offen):** Das Echo-Flag nach der Fokus-Rueckgabe endet mit Taste, Texteingabe oder echter Textarea-Selektion, aber nicht mit einem Mausklick in den Editor. Assistive Technik, die danach ohne keydown einen Caret genau an Anfang oder Ende der Spiegelung setzt, wird bis zur naechsten Taste als Echo behandelt.
- **G2 (gering):** Doku und Test-Name zu W1 waren irrefuehrend; Doku in `docs/architecture.md` korrigiert.

Restliste (Grund fuer "Teilweise"):

1. Die Korrektur zu W1 ist nicht unabhaengig abgenommen.
2. G1 (Echo-Flag endet nicht mit einem Mausklick).
3. Standalone-Super-Editor ohne Eintrag (Abweichung A4/E10; Paketgrenze `check-boundaries.mjs`).
4. Handpruefung Eigentuemer: echte macOS-Pasteboard-Systemabfrage (Zulassen/Ablehnen/`AlwaysDeny`), echter Mausklick auf den Eintrag, echter Menueklick unter Linux/Windows, Bedienung im abgeloesten Editor-Fenster (dort zusaetzlich: Menue mit fokussiertem abgeloestem Fenster -> genau ein Dialog), Menue bei minimiertem Hauptfenster.

Folge fuer die Reihenfolge: `037` braucht `036` als harte Abhaengigkeit und wird uebersprungen, solange `036` nicht in `prompts/done/` liegt.

## 12. Abschluss-Nachtrag (2026-12-19): Abnahme, G1-Fix, W1-Pruefung und Uebergang nach `prompts/done/`

- **Handpruefung durch den Eigentuemer:** Am 2026-12-19 abgeschlossen und freigegeben ("alles ok").
- **G1 behoben:** `EditorImeInputService.clearFocusEcho()` (`packages/super-editor/src/editor/editor-ime-input.service.ts`) beendet das post-Fokus-Echo-Flag (`focusEchoPending`) nun auch bei einem Mausklick im bereits fokussierten Editor (`EditorPointerService`: `onViewportMouseDown`, `onViewportClick`, `onViewportPointerDown`, `onGutterPointerDown`, `onCodeLinePointerDown`, `onViewportPointerUp` in `packages/super-editor/src/editor/editor-pointer.service.ts`). Bei einem Klick in einen zuvor unfokussierten Editor bleibt der Echo-Schutz ueber `focusedByPointerDown` bis zum Loslassen/Klick erhalten. Regressionstest: `clears the focus echo guard on a mouse click inside the editor (G1)` in `apps/ide/src/app/compare-with-clipboard-editor.spec.ts` (gruen).
- **Unabhaengige Verifikation von W1 (`f5bcd932`):** Geprueft wurden `packages/tauri-adapters/src/ipc.ts` (`listenDesktopEventForThisWindow` via lazy `getCurrentWebviewWindow().listen`), `apps/ide/src/app/core/backend/ipc.ts` (Re-Export), `apps/ide/src/app/workbench/services/workbench-project.service.ts` (`dc://menu-action` mit Cleanup), `apps/ide/src-tauri/src/menu.rs` (`emit_to` fuer `editor.compareWithClipboard`, Broadcast `emit` fuer alle uebrigen Eintraege), Capabilities (`main-window.json` und `detached-editor.json` gewaehren `core:default`), `apps/ide/src/app/desktop-event-window-target.spec.ts` (2/2 gruen: Fensterziel `WebviewWindow` statt `Any` fuer `listenDesktopEventForThisWindow`; `Any` fuer `listenDesktopEvent`) sowie `e2e/desktop/compare-with-clipboard.spec.ts` (Ziel `AnyLabel` fuer fremdes Fenster -> kein Dialog, `@self` -> Dialog). Befund: sauber und tragfaehig.
- **Status:** Alle offenen Punkte aus Abschnitt 11 sind abgeschlossen (A4/E10 Standalone bleibt bewusste, dokumentierte Abweichung). Prompt und Design-Dokument liegen nun unter `prompts/done/`; die Abhaengigkeit fuer Prompt `037` ist erfuellt.
