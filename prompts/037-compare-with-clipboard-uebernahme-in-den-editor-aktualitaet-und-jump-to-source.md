# Prompt 037: Compare with Clipboard Teil 2 - Aenderungen in den Editor uebernehmen, Aktualitaet & Jump to Source

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/angular-22.md`, `.agents/rules/rust-guidelines.md`, `.agents/rules/tauri-monorepo.md`, `docs/architecture.md`, `docs/ui-spec.md`, `prompts/AUFTRAG.md`, `prompts/done/036-*.md` samt Design-Notiz.
> **Prioritaet:** P2 (Komfort und WebStorm-Paritaet; `036` ist ohne diesen Prompt vollstaendig benutzbar)
> **Abhaengigkeiten:** `036` (Dialog, `CompareSource` mit `revision`, Clipboard-Lesepfad). Nicht parallel zu Prompts, die `packages/file-compare` oder die Editor-Edit-Pipeline in `crates/dc-editor-core` aendern.
> **Groesse:** M
> **Betroffene Bereiche:** `crates/dc-editor-core`, `apps/tauri-bridge`, `apps/ide/src-tauri`, `apps/super-editor-app` (falls `036` den Dialog dort verdrahtet hat), `packages/tauri-adapters`, `packages/super-editor`, `packages/file-compare`, `packages/ui-kit` (i18n), `apps/ide`, `e2e/desktop`.

---

## 0. Vorlage

WebStorm-Fenster `Clipboard vs <Datei>` (falls lokal vorhanden: `.vorlagen/ui/img_compare_with_clipboard_dialog.png`; Beschreibung und ASCII-Skizze in `036`, Abschnitt 0.1). Fuer diesen Prompt relevant:

| Vorlage | Bedeutung | Dieser Prompt |
|---|---|---|
| `>>` am Mittelsteg der linken Seite | Block aus der Zwischenablage in die Editor-Seite uebernehmen | Ja |
| `<<` am Mittelsteg der rechten Seite | Block der Editor-Seite in die Zwischenablage-Seite uebernehmen | **Nein** - die Zwischenablage-Seite bleibt schreibgeschuetzt (siehe 2.B.1) |
| Editor-Seite ist das echte Dokument; Aenderungen landen sofort in der Datei | Uebernahme in den Editor | Ja, aber **gesammelt ueber `Apply to Editor`** statt sofort je Klick (begruendete Abweichung, siehe 2.B.3) |
| Stift-Symbol `Jump to Source` (`F4`) | Zur Stelle im Editor springen | Ja |
| Schalter `Synchronize Scrolling` | Panes gekoppelt/entkoppelt scrollen | Ja |
| Zahnrad (Whitespace, Hervorhebung) | Vergleichsoptionen | Abgleich mit der eingebetteten Toolbar, nur Luecken schliessen |

Praezedenzfall im eigenen Code: Der Local-History-Dialog uebernimmt Teil-Aenderungen bereits ueber `showApplyButton` / `rightApplyRequested` (`packages/ide-workbench/src/local-history/local-history-dialog.component.ts:343-353`, `onApplyPartialChanges` `:1031`). Dieses Bedienmuster wird wiederverwendet.

---

## 1. Ist-Zustand & Lueckenanalyse (zuerst im Code verifizieren)

1. **Nach `036` ist der Dialog rein lesend.** Beide Seiten sind `leftReadOnly`/`rightReadOnly`; `CompareSource` liefert `start`, `end`, `startLine`, `wholeDocument` und `revision` des Schnappschusses.
2. **`<dc-file-compare>` kann bereits editieren:** Hunk-Uebernahme (`applyHunkToRight`/`applyHunkToLeft`, `packages/file-compare/src/file-compare-diff-view.component.ts:317, 328`), Inline-Zeilenedit (`beginInlineEdit`, `:218, 411`), eigener Undo/Redo-Stack, `rightDirty`, Button `Apply` (`showApplyButton`, `:103`) und Output `rightApplyRequested` (`file-compare.component.ts:171`, `emitRightApply` `:568-575`). Diese Aenderungen leben nur im Compare-Modell.
3. **Der Editor kann Bereiche ersetzen, aber nicht bedingt.** `replaceRange(bufferId, start, end, text, viewId)` (`packages/super-editor/src/editor-backend.models.ts:635-641`) prueft keine Revision. Zwischen Schnappschuss und Ersetzen kann sich das Dokument geaendert haben (Agent, Collab, Neuladen von der Platte, Format-on-Save, LSP-Workspace-Edit) - dann waeren `start`/`end` falsch und ein blindes Ersetzen wuerde fremden Text ueberschreiben.
4. **Die Revision ist in der Oberflaeche verfuegbar.** `ViewportFrame.documentRevision` (`editor-backend.models.ts:367`), Quelle `Document::revision()` (`crates/dc-editor-core/src/document.rs:995`). Schreibschutz: `read_only` im Frame (`crates/dc-editor-core/src/session.rs:246`).
5. **Verankerte Bereiche:** Im Design-Dokument pruefen, ob `dc-editor-core` Bereiche kennt, die bei Edits mitwandern (z. B. fuer Bookmarks, Snippet-Tabstops, Diagnostics). Eine Suche nach `Anchor`/`Marker`/`TrackedRange` ergab am 2026-12-10 keinen Treffer.
6. **Scroll-Kopplung ist fest verdrahtet.** `onPaneScroll` (`file-compare-diff-view.component.ts:602-620`) koppelt beide Panes immer; es gibt keinen Schalter. `Jump to Source` existiert nicht.
7. **Dateigroessen-Gate:** `packages/file-compare/src/file-compare.component.ts` steht nach `036` weiterhin dicht an der 1.000-Zeilen-Grenze; `apps/tauri-bridge/src/editor.rs` und `apps/ide/src-tauri/src/editor_commands.rs` sind voll. Neue Logik in neue Dateien, Caps nicht anheben.

---

## 2. Zielbild & Anforderungen

Im Dialog aus `036` uebernimmt der Nutzer einzelne Bloecke aus der Zwischenablage per `>>` in die Editor-Seite, korrigiert bei Bedarf Zeilen von Hand und schreibt das Ergebnis mit `Apply to Editor` in das Dokument - als **einen** rueckgaengig machbaren Schritt, und nur wenn das Dokument seit dem Schnappschuss unveraendert ist.

### A. Rust: bedingtes Ersetzen (`crates/dc-editor-core`, IPC)

1. **Neue Operation** (Tauri-frei, neues Modul neben `compare_source.rs`): ersetzt `[start, end)` durch `text`, **nur wenn** `Document::revision() == expected_revision`. Pruefung und Edit geschehen in einem Aufruf unter der Buffer-Sperre (Prompt `021`), nicht als zwei IPC-Aufrufe.
   - Abweichende Revision -> `DcError` mit eigenem Code/`message_key` (`errors.compare.documentChanged`), **ohne** das Dokument zu veraendern.
   - Schreibgeschuetzter Buffer -> eigener Fehler (`errors.compare.readOnly`), ebenfalls ohne Aenderung.
   - Rueckgabe: neuer Frame, neues `end`, neue `revision` (damit der Dialog danach weiterarbeiten kann).
2. **Minimaler Edit:** Vor dem Schreiben gemeinsames Praefix und Suffix (zeilenweise) zwischen altem und neuem Bereichstext abschneiden, damit Undo-Stack, LSP-`didChange`, Collab-CRDT und Local History nur den wirklich geaenderten Block sehen. Ist nichts geaendert, passiert kein Edit und die Revision bleibt gleich.
3. **Zeilenenden des Dokuments bleiben erhalten:** Kommt Text mit `CRLF` in ein `LF`-Dokument (oder umgekehrt), wird auf den Stil des Dokuments umgestellt; gemischte Dokumente bleiben ausserhalb des geaenderten Blocks unangetastet. Verhalten im Design-Dokument festlegen und testen.
4. **Kein Seitenkanal:** Der Edit laeuft ueber dieselbe Pipeline wie jede Nutzereingabe (Undo-Gruppe, Dirty-Flag, inkrementeller LSP-Sync mit korrekten UTF-16-Positionen aus Prompt `018`, Collab, Autosave/Local History). Genau **ein** Undo-Schritt je `Apply to Editor`.
5. **IPC:** Command `editor_apply_compare_result(buffer_id, view_id, start, end, text, expected_revision)` als duenner `async`-Wrapper in den in `036` angelegten neuen Dateien; Registrierung, Manifeste, Permissions, Gate und `pnpm ipc:types:generate` wie dort. Fuer abgeloeste Editor-Fenster und Standalone gilt die Entscheidung aus `036`; ein schreibender Command in `detached-editor.toml` muss im Design-Dokument begruendet sein, sonst ist die Uebernahme dort deaktiviert und sagt warum.
6. `EditorBackendApi`: Methode `applyCompareResult(...)` im Tauri-Adapter **und** im `InMemoryEditorBackend` (gleiche Semantik inkl. Revisionskonflikt).

### B. Dialog: Editor-Seite editierbar, Zwischenablage-Seite nie

1. **Zwischenablage-Seite bleibt schreibgeschuetzt.** Kein `<<`, kein Seitentausch, kein Inline-Edit links. Die App schreibt bei dieser Funktion nie in die Systemzwischenablage. (Abweichung von der Vorlage, dort ist die linke Seite ein editierbarer Notiz-Puffer ohne Wirkung nach aussen.)
2. **Editor-Seite editierbar**, wenn der Buffer beschreibbar ist: `>>` je Abweichung (Block von links nach rechts), Inline-Zeilenedit, Undo/Redo des Dialogs (`Cmd/Ctrl+Z`, `Cmd/Ctrl+Shift+Z`) wirken auf den Arbeitsstand im Dialog. `>>` ist per Tastatur erreichbar und hat einen sprechenden `aria-label` ("Block aus der Zwischenablage uebernehmen").
3. **Uebernahme gesammelt statt sofort:** Aenderungen im Dialog sind ein Arbeitsstand (sichtbarer "geaendert"-Hinweis am Kopf der Editor-Seite). Der Footer zeigt primaer `Apply to Editor` (aktiv nur bei geaendertem Arbeitsstand) und `Close`. Begruendung fuer die Abweichung von der Vorlage im Design-Dokument festhalten: der Dialog ist modal, der Local-History-Dialog arbeitet bereits so, und ein einzelner, klar benannter Undo-Schritt ist nachvollziehbarer als ein Edit je Klick.
4. **Nach `Apply to Editor`:** Aufruf aus A; bei Erfolg bleibt der Dialog offen, uebernimmt neues `end`/`revision`, berechnet den Diff neu, setzt den "geaendert"-Hinweis zurueck und meldet die Uebernahme in der Status-Live-Region. Die Zeilennummern der Editor-Seite stimmen danach wieder mit dem Dokument ueberein.
5. **Schliessen mit ungespeichertem Arbeitsstand** (`Close`, `Escape`, Schliessen-Kreuz): Rueckfrage "Aenderungen verwerfen?" - nie kommentarlos verwerfen, nie kommentarlos uebernehmen.
6. **Gesperrt mit sichtbarem Grund** (nicht nur Tooltip): Buffer schreibgeschuetzt (inkl. Large-File-/Binary-Gruende aus `read_only_reason`), Buffer inzwischen geschlossen, Fenster ohne Schreib-Permission (A.5). In diesen Faellen bleibt der Dialog ein reiner Betrachter wie in `036`.
7. **Ganzes Dokument:** Ohne Selektion ist der Bereich das komplette Dokument; alles oben gilt unveraendert.

### C. Aktualitaet: Dokument aendert sich bei offenem Dialog

1. Der Dialog beobachtet die Revision des Buffers (ueber die vorhandenen Frame-Updates, kein Polling per IPC). Weicht sie vom Schnappschuss ab, erscheint ein Banner "Der Editor-Inhalt hat sich geaendert" und `Apply to Editor` ist gesperrt.
2. **Ganzes Dokument:** Banner-Aktion `Refresh` liest den Schnappschuss neu und berechnet den Diff neu. Ein vorhandener Arbeitsstand wird nur nach Rueckfrage verworfen.
3. **Selektion:** Der urspruengliche Bereich ist nach einer fremden Aenderung nicht mehr sicher bestimmbar. Kennt `dc-editor-core` verankerte Bereiche (1.5), wird der Bereich darueber mitgefuehrt und `Refresh` funktioniert wie in 2. **Sonst kein Eigenbau in diesem Prompt:** der Banner erklaert, dass der Vergleich veraltet ist, und bietet `Close` an; neu vergleichen muss der Nutzer aus dem Editor heraus.
4. Der Konfliktfall aus A.1 (Revision aendert sich genau zwischen Anzeige und Klick) fuehrt in denselben Banner-Zustand, nicht zu einem generischen Fehler.

### D. Jump to Source & Sync-Scroll

1. **`Jump to Source` (`F4`, Stift-Symbol in der Toolbar, auch im Kontext der aktuellen Abweichung):** schliesst den Dialog (Regel B.5 gilt) und setzt den Caret im Editor an die Dokumentzeile der aktuellen Abweichung bzw. der fokussierten Zeile der Editor-Seite und scrollt sie in den sichtbaren Bereich. Bei veraltetem Vergleich (C) springt die Aktion zur bestmoeglichen Zeile und sagt das im Status.
2. **Sync-Scroll-Schalter:** `aria-pressed`-Toggle in der Toolbar, Standard an (heutiges Verhalten). Aus: beide Panes scrollen unabhaengig, `F7`/`Shift+F7` richtet weiterhin beide Seiten auf die Abweichung aus. Der Schalter gilt fuer alle Nutzungen von `<dc-file-compare>` (Standard bleibt an, also keine Verhaltensaenderung anderswo).
3. **Toolbar-Abgleich mit der Vorlage:** Im Design-Dokument eine Tabelle "Vorlage / eingebettete Toolbar heute / nach diesem Prompt". Geschlossen werden nur Luecken, die fuer diesen Dialog fehlen (`Jump to Source`, Sync-Scroll, Whitespace-Modus erreichbar). Keine neuen Diff-Optionen erfinden.

### E. i18n & A11y

- Alle neuen Texte in `en-*.ts`/`de-*.ts` (Deutsch mit echten Umlauten), z. B. `In den Editor uebernehmen`, `Aenderungen verwerfen?`, `Der Editor-Inhalt hat sich geaendert`, `Zur Quelle springen`, `Synchron scrollen`. `pnpm i18n:check` gruen.
- Banner als `role="status"` bzw. `role="alert"` (Konflikt), Rueckfrage mit Fokus-Trap und sinnvollem Standardfokus (`Cancel`), alle neuen Schalter mit Namen, Zustand und Tastaturbedienung; WCAG AA in hellem und dunklem Theme.

---

## 3. Bewusst nicht in diesem Prompt

- Sofortiges Durchschreiben jedes Klicks/Tastendrucks in das Dokument (Vorlage) und nicht-modaler Betrieb neben dem Editor.
- Schreiben in die Systemzwischenablage ("Ergebnis kopieren"), editierbare Zwischenablage-Seite.
- Eine neue Infrastruktur fuer verankerte Bereiche in `dc-editor-core`, falls es keine gibt (dann gilt C.3).
- Echtes OS-Fenster, Bottom-Dock-/Editor-Tab-Anzeige, 3-Wege-Vergleich.
- Sprachgenaues Syntax-Highlighting und Strukturpfad im Diff (siehe `036`, Abschnitt 3).
- Neue Vergleichsoptionen oder Aenderungen an `dc-diff`.

---

## 4. Verifikation & Abnahmekriterien

- [ ] **Design-Notiz** `prompts/037-compare-with-clipboard-uebernahme-in-den-editor-aktualitaet-und-jump-to-source.design.md` vor Code-Aenderungen: verifizierter Ist-Zustand (inkl. Befund zu 1.5), IPC-Vertrag, Regeln fuer Zeilenenden, Zustandsmaschine des Dialogs (unveraendert / Arbeitsstand / veraltet / gesperrt), Begruendung der Abweichungen von der Vorlage, Toolbar-Tabelle, Testplan.
- [ ] **Rust-Unit-Tests (`crates/dc-editor-core`):**
  - Passende Revision: Bereich wird ersetzt, Rueckgabe traegt neues `end` und hoehere `revision`; **ein** `undo` stellt den vorherigen Text und die vorherige Selektion exakt wieder her, `redo` wendet erneut an.
  - Falsche Revision: Fehler, Dokument byte-identisch, Revision unveraendert.
  - Schreibgeschuetzter Buffer: Fehler, Dokument unveraendert.
  - Minimaler Edit: bei Aenderung einer Zeile in einem 10.000-Zeilen-Bereich umfasst der erzeugte Edit nur diese Zeile (am Edit-/`didChange`-Umfang nachgewiesen, nicht nur am Endtext).
  - Unveraenderter Text: kein Edit, Revision gleich.
  - Umlaute, Emoji und CJK an den Bereichsgrenzen (Spalten in Unicode-Skalaren, UTF-16-Positionen fuer LSP korrekt); Bereich am Dokumentanfang/-ende; leerer Ersatztext; ganzes Dokument.
  - Zeilenenden: `CRLF`-Text in `LF`-Dokument und umgekehrt gemaess Design-Regel.
  - Kein `.unwrap()`/`.expect()` ausserhalb von Tests.
- [ ] **Tauri-/Bridge-Tests:** `editor_apply_compare_result` fuer unbekannten Buffer; Permissions gemaess Entscheidung (insbesondere `detached-editor.toml`); `pnpm ipc:check`, `pnpm ipc:types:check`, Adapter-Vertragstest.
- [ ] **Vitest (`packages/file-compare`, `packages/super-editor`, `apps/ide`):**
  - Zwischenablage-Seite ist nie editierbar; kein `<<`, kein Seitentausch.
  - `>>` aendert nur den Arbeitsstand; `Apply to Editor` ruft den Backend-Aufruf genau einmal mit `expected_revision` des Schnappschusses und dem kompletten Bereichstext auf.
  - Nach Erfolg: neuer Diff, Hinweis zurueckgesetzt, Zeilennummern passend; zweites `Apply` nutzt die neue Revision.
  - Revisionskonflikt und beobachtete Revisionsaenderung fuehren in den Banner-Zustand, `Apply` gesperrt; `Refresh` (ganzes Dokument) laedt neu, mit Rueckfrage bei Arbeitsstand; Selektions-Fall gemaess C.3.
  - Schliessen mit Arbeitsstand fragt nach; ohne Arbeitsstand nicht.
  - Schreibgeschuetzter/geschlossener Buffer: Uebernahme gesperrt, Grund sichtbar.
  - `Jump to Source` (`F4`) setzt den Caret auf die erwartete Dokumentzeile; Sync-Scroll-Schalter entkoppelt die Panes und `F7` richtet beide aus; andere `<dc-file-compare>`-Nutzungen verhalten sich unveraendert.
  - axe-Pruefung von Banner, Rueckfrage und Toolbar in hellem und dunklem Theme.
- [ ] **Real-Tauri-Desktop-E2E (Erweiterung von `e2e/desktop/compare-with-clipboard.spec.ts`):**
  1. Block kopieren, in der Zieldatei den abweichenden Block markieren, `Compare with Clipboard`.
  2. `>>` an einer Abweichung, `Apply to Editor` -> der Editor-Buffer enthaelt exakt den erwarteten Text, Tab ist "dirty", die Datei auf der Platte ist unveraendert (kein stilles Speichern).
  3. Dialog schliessen, `Cmd/Ctrl+Z` im Editor -> urspruenglicher Text mit **einem** Undo wieder da.
  4. Dokument bei offenem Dialog von aussen aendern (Datei auf der Platte schreiben, Neuladen abwarten) -> Banner sichtbar, `Apply to Editor` gesperrt, kein Text ueberschrieben.
  5. `Jump to Source` -> Dialog zu, Caret auf der erwarteten Zeile.
  6. Schreibgeschuetzter Buffer -> Uebernahme gesperrt mit Grund.
- [ ] **Von Hand in `pnpm tauri:dev` mit Protokoll im Design-Dokument:** Uebernahme in eine Datei mit laufendem LSP (keine falschen Diagnosen/Positionen danach), in eine `CRLF`-Datei, bei aktiver Collab-Sitzung (falls verfuegbar), in sehr grosser Selektion nahe der Grenze aus `036`.
- [ ] **Qualitaets-Gate:** `pnpm check` komplett gruen (inkl. `boundaries:check` mit Dateigroessen-Gate ohne angehobene Caps, `ipc:check`, `ipc:types:check`, `icons:check`, `i18n:check`); das Tastendruck-Budget aus Prompt `021` ist unveraendert eingehalten.
- [ ] **Abschluss:** `docs/architecture.md` (bedingtes Ersetzen per Revision, neuer IPC-Command) und `prompts/README.md` aktualisiert; nach Abnahme Prompt + Design-Notiz nach `prompts/done/`.
