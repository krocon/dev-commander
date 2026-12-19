# Design-Dokument: Prompt 037 - Compare with Clipboard Teil 2 (Uebernahme in den Editor, Aktualitaet & Jump to Source)

> **Prompt:** `prompts/037-compare-with-clipboard-uebernahme-in-den-editor-aktualitaet-und-jump-to-source.md`
> **Abhaengigkeiten:** `prompts/done/036-compare-with-clipboard-selektion-ehrlicher-clipboard-read-und-diff-dialog.md` samt Design-Notiz (in `prompts/done/` abgeschlossen mit G1-Fix, W1-Pruefung und Eigentuemer-Abnahme).
> **Status:** Design vor allen Code-Aenderungen.

---

## 1. Ist-Zustand: Verifikation von Abschnitt 1 des Prompts

| # | Befund im Prompt | Ergebnis der Pruefung im Code |
|---|---|---|
| 1 | Dialog aus `036` ist rein lesend | Bestaetigt: `packages/file-compare/src/compare-clipboard-dialog.component.ts:58-59` setzt `[leftReadOnly]="true"` und `[rightReadOnly]="true"`. `CompareSource` (`crates/dc-editor-core/src/compare_source.rs:72-95`) liefert `text`, `whole_document`, `start`, `end`, `start_line`, `line_count`, `byte_len`, `eol`, `mixed_eol_on_load`, `line_numbers_exact`, `revision`. **Zusaetzlicher Befund aus `036` Runde 2 (10.2):** Bei Mehrfach-Carets oder Blockselektion werden mehrere Segmente mit `\n` verbunden, waehrend `start`/`end` nur Anfang des ersten bis Ende des letzten Segments markieren (`compare_source.rs:307-308`). Ein Ersetzen von `[start, end)` wuerde unselektierte Luecken dazwischen ueberschreiben! Deshalb ergaenzt `CompareSource` das Feld `single_range: bool` (nur bei ganzem Dokument oder genau einer zusammenhaengenden Selektion `true`) sowie `read_only: bool` und `read_only_reason: Option<ReadOnlyReason>`. |
| 2 | `<dc-file-compare>` kann bereits editieren | Bestaetigt: `applyHunkToRight` (`file-compare.component.ts:667`, diff-view `:336-350`), `beginInlineEdit` (`file-compare.component.ts:629`, diff-view `:441-443`), eigener Undo/Redo-Stack (`:452-502`, `Cmd/Ctrl+Z` / `Cmd/Ctrl+Shift+Z` `:375-383`), `rightDirty` (`:211`), `showApplyButton` (`:123`, diff-view `:125`) und `rightApplyRequested` (`:174`, `emitRightApply` `:562-570`). Hinweis: `applyHunkToRight` im diff-view nutzt heute den Icon-Pfeil `arrow-right` mit englischem `aria-label` ("Apply left hunk N to right") und `title` ("Revert hunk (apply left to right)"); fuer den Compare-Dialog wird ein lokalisiertes `aria-label` ("Apply block from clipboard" / "Block aus der Zwischenablage uebernehmen") samt sichtbarer `>>`-Kennung bereitgestellt. |
| 3 | `replaceRange` prueft keine Revision | Bestaetigt: `EditorBackendApi.replaceRange` (`packages/super-editor/src/editor-backend.models.ts:656-662`) und `EditorSession::replace_pos_range` (`crates/dc-editor-core/src/session.rs:1044-1057`) pruefen keine Revision. Zudem setzt `EditorSession::undo()` (`session.rs:1851-1854`) den Caret nach Undo nur kollabiert an das Ende der wiederhergestellten Aenderung und stellt keine vorherige Selektion wieder her. |
| 4 | Revision & Schreibschutz verfuegbar | Bestaetigt fuer `ViewportFrame.documentRevision` (`editor-backend.models.ts:367`, `session.rs:246`) und `ViewportFrame.readOnly` (`session.rs:248`). **Abweichung 1 (kritischer Ist-Zustand-Befund):** `editor_reload_buffer` mit `Some(disk_text)` in `apps/ide/src-tauri/src/editor_commands.rs:1257-1266` und `apps/tauri-bridge/src/editor.rs:799-808` erzeugt ein neues `Document::from_text(&text)` mit `revision = 0`! Bei einem frisch geoeffneten Dokument (Revision `0`) bliebe die Revision nach externem Neuladen also `0` -> Aktualitaetspruefung und Revisionskonflikt wuerden blind werden! Ebenso inkrementiert `InMemoryEditorBackend.reloadBuffer` (`in-memory-editor.backend.ts:336-358`) `buf.revision` nicht. Beide Stellen werden auf streng monoton steigende Revision (`prev_rev + 1`) korrigiert. **Abweichung 2:** `read_only_reason` (`EditorSession::read_only_reason()`, `session.rs:1274`) wird noch nicht ueber IPC transportiert; `ReadOnlyReason` erhaelt `ts_rs::TS` und wird optional an `CompareSource` und `ViewportFrame` (sowie `BufferSummaryDto`) durchgereicht. |
| 5 | Verankerte Bereiche in `dc-editor-core` | **Geprueft (2026-12-19):** `crates/dc-editor-core/src/deco.rs` besitzt `EditMap` (`:41`) und `DecorationStore::track_edit(&mut self, changes: &[EditDelta])` (`:247`). Das ist jedoch **keine** allgemeine API fuer nicht-visuelle verankerte Bereiche: (a) jeder Eintrag im `DecorationStore` ist eine sichtbare `Decoration` (`Error`/`Warning`/`Info`/`Hint`/`Deprecated`/`Unused`/`SearchHit`), die in `ViewportFrame.decorations` gerendert wird; (b) es gibt keine Handle-/ID-Rueckgabe fuer einzelne Bereiche; (c) `track_edit` loescht nicht-leere Bereiche bei Kollaps (`new_end <= new_start`); (d) `reopen_with_encoding` / `reload_from_disk` erzeugen `DocumentMutationEvent::FullReset` ohne Deltas, sodass externe Dateiaenderungen damit ohnehin nicht mitgefuehrt werden koennen. **Folgerung (Regel 2.C.3 & Abschnitt 3):** Es gibt keine Infrastruktur fuer verankerte Bereiche in `dc-editor-core` -> kein Eigenbau in diesem Prompt; bei veralteter Selektion erklaert der Banner die Veraltung und bietet `Close` an. |
| 6 | Scroll-Kopplung fest verdrahtet, kein `Jump to Source` | Bestaetigt (Zeilen verschoben): `onPaneScroll` in `packages/file-compare/src/file-compare-diff-view.component.ts:647-679` spiegelt `scrollTop`/`scrollLeft` immer zwischen beiden Panes. `Jump to Source` existiert nicht. |
| 7 | Dateigroessen-Gate | Bestaetigt: `packages/file-compare/src/file-compare.component.ts` hat exakt **999 Zeilen** (Cap 1.000). `apps/tauri-bridge/src/editor.rs` und `apps/ide/src-tauri/src/editor_commands.rs` liegen auf Legacy-Caps. Vor der Umsetzung von 037 wird `file-compare.component.ts` zuerst auf deutlich unter 1.000 Zeilen zerlegt; neue Rust-Logik geht nach `crates/dc-editor-core/src/compare_apply.rs` sowie in die bereits angelegten `editor_compare_commands.rs` / `editor_compare.rs`. |

---

## 2. Architekturentscheidungen & Begruendung der Abweichungen von der Vorlage

### E1 Rust: Bedingtes, minimales Ersetzen (`crates/dc-editor-core/src/compare_apply.rs`)

- **Atomare Pruefung unter einer Buffer-Sperre:** `EditorSession::apply_compare_result(start, end, text, expected_revision)` prueft in dieser Reihenfolge ohne Zwischenzustand:
  1. **Schreibschutz zuerst:** Ist `self.read_only`, wird sofort `Err(DcError::localized(DcErrorCode::PermissionDenied, "errors.compare.readOnly", params, ...))` zurueckgegeben (mit `reason` aus `ReadOnlyReason::label()` falls vorhanden). Das Dokument bleibt unveraendert. Begruendung fuer die Reihenfolge: Ein schreibgeschuetzter Buffer kann unabhaengig von seiner Revision nicht beschrieben werden; der Nutzer soll nicht durch ein "Aktualisieren" in die Irre gefuehrt werden.
  2. **Revisionspruefung:** Ist `self.document.revision() != expected_revision`, wird sofort `Err(DcError::localized(DcErrorCode::InvalidInput, "errors.compare.documentChanged", params, ...))` mit `expected` und `actual` zurueckgegeben. Das Dokument bleibt byte-identisch und die Revision unveraendert.
- **Minimaler Edit (zeilenweises Praefix-/Suffix-Trimmen):**
  1. Bereich `[start, end)` wird ueber `Document::pos_to_char` (1-basierte Zeilen, Unicode-Skalar-Spalten) geordnet auf `[range_start, range_end)` abgebildet.
  2. Alter Text im Rope `old_lf = document.slice_chars(range_start, range_end)` (bereits LF-normalisiert) und neuer Text `new_lf = normalize_line_endings(text)` werden mittels `str::split_inclusive('\n')` in Zeilen-Slices zerlegt (deren Konkatenation exakt den Originaltext ergibt).
  3. Gemeinsames Praefix (zeilenweise identisch) und gemeinsames Suffix (zeilenweise identisch, disjunkt zum Praefix) werden abgeschnitten.
  4. Sind `old_lf == new_lf` (alle Zeilen identisch, z. B. auch wenn nur Zeilenenden abwichen und das Dokument ohnehin normalisiert), erfolgt **kein Edit**: `changed = false`, Revision unveraendert, kein Undo-Eintrag, kein Dirty-Flag, kein `DocumentMutationEvent`.
  5. Zusaetzliche Feinheit fuer Einzelzeilen-Edits: Enden sowohl der verbleibende geaenderte Alt-Block als auch der Neu-Block auf `'\n'`, wird dieses eine gemeinsame abschliessende `'\n'` mit abgeschnitten, damit ein 1-Zeilen-Edit im 10.000-Zeilen-Bereich streng auf exakt dieser einen Zeile (`start_line == end_line`) im `DocumentChangeRecord` / LSP-`didChange` bleibt statt auf `(line+1, col 0)` auszugreifen.
- **Normale Edit-Pipeline (kein Seitenkanal):**
  - `self.document.break_undo_group()` vor und nach dem Edit verhindert Koaleszenz mit vorherigem/nachfolgendem Tippen -> **genau ein Undo-Schritt** je `Apply to Editor`.
  - Der minimierte Edit laeuft durch `self.apply_document_edits(vec![(edit_start, edit_end, replacement)], CoalesceKind::None)`:
    - Rope-Aenderung, Dirty-Flag (`state_id`), `recent_edits`, `UndoStack`, `revision += 1`,
    - `DocumentMutationEvent::Incremental` mit exaktem `rope_change_record` (inkl. UTF-16-Spalten fuer LSP `didChange` aus Prompt `018`),
    - `decorations.track_edit`, Highlighter-Invalidierung, Tree-sitter `commit_rope_edit`, Fold-Invalidierung.
  - **Exakte Wiederherstellung der Selektion bei Undo/Redo:** `EditTransaction` in `document.rs` erhaelt optionale Felder `before_selection` und `after_selection` (`Option<Vec<(EditorPosition, EditorPosition)>>`). `apply_compare_result` sichert `before_carets` vor dem Edit; bestand vorher genau eine Selektion ueber `[range_start, range_end)`, wird die Selektion nach dem Edit unter Beibehaltung der Richtung (vorwaerts/rueckwaerts) auf `[start, new_end)` gesetzt (bei kollabiertem Caret / ganzem Dokument bleiben die durch `EditMap` verschobenen Carets erhalten). `Document::undo_with_selection()` / `redo_with_selection()` stellen diese Carets/Selektion exakt wieder her. Bestehende Aufrufer von `Document::undo()` / `redo()` bleiben unveraendert.
  - In `editor_compare_commands.rs` ruft der Command unmittelbar unter der Sperre `crate::collab_hooks::sync_session_mutations_lsp_and_collab(&buffer_id, session, &lsp, &collab)` und danach `schedule_derived_and_reparse(...)` auf - identisch zu `editor_apply_edit`. Im Frontend leitet `SuperEditorComponent.applyCompareResult` den zurueckgegebenen `ViewportFrame` durch `viewportSyncSvc.applyMutatedFrame(...)`, wodurch Tab-Dirty-Status, Split-Pane, Autosave/Local-History-Hooks und Live-Frame-Signale aktualisiert werden.
- **Remote-Modus:** Im Remote-Workspace prueft `editor_apply_compare_result` den lokalen Spiegel (Schreibschutz + Revision + minimaler Edit), sendet bei Aenderung genau den minimalen `ReplaceRange` ueber `remote_editor_apply_edit` an den Remote-Server und liefert das neue `end` und die neue `revision` des Remote-Frames zurueck.
- **Monotone Revision beim Neuladen (Fix aus Ist-Zustand 1.4):** `EditorSession::reload_from_text(&mut self, text: &str)` uebernimmt `prev_rev.saturating_add(1)` in das neu geladene `Document` (und erhaelt Pfad, Sprache und `ReadOnlyReason`-Erkennung). `editor_reload_buffer` (IDE + Bridge) und `InMemoryEditorBackend.reloadBuffer` verwenden diese Regel, sodass externes Neuladen die Revision immer erhoeht.

### E2 Regeln fuer Zeilenenden (EOL)

`dc-editor-core::Document` haelt den Rope intern immer `\n`-normalisiert und speichert das Zeilenende der Datei als `Document::line_ending()` (`Lf`, `Crlf`, `Cr`).

| Dokument-EOL | Eingabetext (`text` aus Dialog) | Verhalten beim `Apply to Editor` | Gespeicherte Datei / neuer Snapshot |
|---|---|---|---|
| `LF` | `CRLF` (`\r\n`) oder `CR` (`\r`) oder gemischt | `normalize_line_endings` wandelt in `\n`; `Document::line_ending()` bleibt `LF`. Falls alle Zeilen nach Normalisierung gleich sind -> No-Op (`changed = false`, Revision unveraendert). | Rein `LF`; `CompareApplyResult.eol` = `lf` (oder `none` ohne Umbruch). |
| `CRLF` | `LF` (`\n`) oder gemischt | `normalize_line_endings` wandelt in `\n` fuer den Rope; `Document::line_ending()` bleibt `CRLF`. | Rein `CRLF`; `CompareApplyResult.eol` = `crlf` (oder `none`), `byte_len` zaehlt mit `\r\n`. |
| `CR` | `LF` / `CRLF` / gemischt | Normalisiert fuer Rope; `Document::line_ending()` bleibt `CR`. | Rein `CR`; `CompareApplyResult.eol` = `cr` (oder `none`). |
| Beim Oeffnen gemischt (`had_mixed_line_endings() == true`) | beliebig | Nur der geaenderte Block wird ueber minimalen Edit ersetzt; Zeilen ausserhalb des geaenderten Blocks werden nicht angefasst; `line_ending()` und `mixed_line_endings` bleiben unveraendert bis der Nutzer das EOL explizit aendert oder speichert. | Konsistent zu `036` (10.4). |

### E3 Abweichungen von der WebStorm-Vorlage (mit Begruendung)

1. **Zwischenablage-Seite bleibt immer schreibgeschuetzt (kein `<<`, kein Swap, kein Inline-Edit links, kein Schreiben in die Systemzwischenablage):**
   In WebStorm ist die linke Seite ein lokaler Scratch-Puffer ohne Wirkung nach aussen. Eine editierbare Zwischenablage-Seite wuerde falsche Erwartungen wecken ("schreibt das zurueck in die Zwischenablage?") und steht gegen die Vorgabe 2.B.1 / Abschnitt 3.
2. **Gesammelte Uebernahme ueber `Apply to Editor` statt sofortigem Durchschreiben je Klick:**
   - Der Dialog ist modal (nicht nebeneinander zum Editor bedienbar); der Nutzer prueft mehrere Hunks (`>>`) und eventuelle Zeilenkorrekturen samt lokalem Undo/Redo (`Cmd/Ctrl+Z`, `Cmd/Ctrl+Shift+Z`) in Ruhe, bevor er die Aenderung uebernimmt.
   - Einheitliches Bedienmuster mit dem bestehenden Local-History-Dialog (`packages/ide-workbench/src/local-history/local-history-dialog.component.ts:343-353`).
   - Genau **ein** atomarer, klar rueckgaengig machbarer Undo-Schritt im Editor statt vieler Einzel-Edits pro Klick.
3. **Veraltete Selektion ohne `Refresh` (Regel 2.C.3):**
   Da `dc-editor-core` keine verankerten Bereiche bietet (Ist-Zustand 1.5), wird bei geaendertem Dokument im Selektions-Vergleich ehrlich erklaert, dass der Vergleich veraltet ist, und `Close` angeboten (statt eine fehleranfaellige Zeilen-Heuristik zu raten).

### E4 Permissions fuer abgeloeste Editor-Fenster (`detached-editor.toml`) & Standalone

- **`main-ide.toml`:** erhaelt `"allow-editor-apply-compare-result"` (`allow-diff-apply-hunk-to-right` ist bereits enthalten).
- **`detached-editor.toml`:** erhaelt `"allow-editor-apply-compare-result"` und `"allow-diff-apply-hunk-to-right"`.
  - **Sicherheitsbegruendung:** Abgeloeste Editor-Fenster (`editor-tab-*`) besitzen bereits Schreibrechte fuer offene Editor-Buffer (`allow-editor-apply-edit`, `allow-editor-apply-multi-edit`, `allow-editor-replace-matches`, `allow-editor-save-file`) sowie `allow-editor-compare-source`, `allow-clipboard-read-text` und `allow-diff-compute`. `editor_apply_compare_result` ist strenger als `editor_apply_edit` (Revisionspruefung + Schreibschutzpruefung, kein Dateisystem-/Prozess-/Netzwerkzugriff), und `diff_apply_hunk_to_right` ist eine reine In-Memory-String-Transformation ohne I/O. Es entsteht keine neue Angriffsflaeche.
  - **Gesperrt-Pfad fuer Fenster ohne Schreib-Permission (2.B.6):** Unabhaengig von `detached-editor.toml` unterstuetzt der Dialog explizit `lockReason: 'noPermission'` (sowohl ueber Host-Eingabe `canApply = false` als auch falls der IPC-Aufruf mit einer Capability-/Permission-Verweigerung fehlschlaegt), zeigt den sichtbaren Grund und schaltet in den reinen Betrachter-Modus.
- **Standalone (`apps/super-editor-app`):** `editor_apply_compare_result` wird in `apps/tauri-bridge/src/editor_compare.rs`, `apps/super-editor-app/src-tauri/src/{main.rs,command_manifest.rs}` und `permissions/main-window.toml` registriert (Konsistenz mit dem gemeinsamen `EditorBackendApi`-Vertrag aus `036` E10). Der Dialog bleibt im Standalone wie in `036` deaktiviert (`compareWithClipboardEnabled = false`).

---

## 3. IPC-Vertraege

| Command | Crate / Datei | Rechte | Parameter | Rueckgabe | Fehler |
|---|---|---|---|---|---|
| `editor_apply_compare_result` | IDE: `apps/ide/src-tauri/src/editor_compare_commands.rs`; Bridge: `apps/tauri-bridge/src/editor_compare.rs`; Kern: `dc-editor-core::compare_apply` | `main-ide.toml`, `detached-editor.toml`, Standalone `main-window.toml` | `bufferId: string`, `viewId?: 'primary' \| 'secondary'`, `start: EditorPosition`, `end: EditorPosition`, `text: string`, `expectedRevision: number`, `window?: FrameWindowArgs` | `CompareApplyResult { frame: ViewportFrame, end: EditorPosition, revision: number, changed: boolean, lineCount: number, byteLen: number, eol: CompareEol }` | Unbekannter Buffer: `NotFound`; Schreibschutz: `PermissionDenied` (`errors.compare.readOnly`, `params.reason`); Revisionskonflikt: `InvalidInput` (`errors.compare.documentChanged`, `params.expected`/`actual`) |

Erweiterungen bestehender DTOs (abwaertskompatibel mit `#[serde(default)]`):
- `ReadOnlyReason` (`crates/dc-editor-core/src/read_only_encoding.rs`): `#[derive(ts_rs::TS)]` (`'manualToggle' | 'osPermission' | 'libraryPath' | 'binaryAsset'`).
- `CompareSource`: zusaetzlich `singleRange: boolean` (`true` fuer ganzes Dokument oder einzelne zusammenhaengende Selektion; `false` bei Mehrfach-Carets/Blockselektion), `readOnly: boolean`, `readOnlyReason?: ReadOnlyReason | null`.
- `ViewportFrame`: zusaetzlich `readOnlyReason?: ReadOnlyReason | null` (damit auch Live-Aenderungen am Schreibschutz bei offenem Dialog den genauen Grund liefern).

TypeScript-Vertrag (`packages/super-editor/src/editor-backend.models.ts` + `packages/tauri-adapters/src/editor.ts` + `InMemoryEditorBackend`):
- `EditorBackendApi.applyCompareResult(bufferId, start, end, text, expectedRevision, viewId?): Promise<CompareApplyResult>` (Pflichtmethode mit identischer Semantik in Rust-Adapter und `InMemoryEditorBackend` inkl. minimalem Edit, EOL-Erhalt, Revisionskonflikt, Schreibschutzfehler und Undo-Selektionswiederherstellung).
- `pnpm ipc:types:generate` aktualisiert `packages/tauri-adapters/src/generated/ipc-types.ts` und `ipc-contract-fixtures.ts`.

---

## 4. Zustandsmaschine des Dialogs

Der Dialog kennt vier klar getrennte Zustaende (berechnet aus Snapshot-Metadaten, lokalem Arbeitsstand `rightDirty`, Live-Buffer-Zustand aus Frame-Updates ohne IPC-Polling und Konflikt-Flag):

| Zustand | Bedingung | Editor-Seite editierbar (`>>`, Inline-Edit, Dialog-Undo/Redo) | `Apply to Editor` | Banner (`role="status"` / `role="alert"`) | Schliessen (`Close`, `Esc`, X, `Jump to Source`) |
|---|---|---|---|---|---|
| **Unveraendert (`clean`)** | Nicht gesperrt, nicht veraltet, `!rightDirty` | Ja | Deaktiviert | Keiner (Status-Live-Region zeigt Unterschiede / "identisch" / "Uebernommen") | Sofort ohne Rueckfrage |
| **Arbeitsstand (`dirty`)** | Nicht gesperrt, nicht veraltet, `rightDirty` | Ja | **Aktiv** (primaerer Button im Footer) | Keiner; sichtbares "Geaendert"-Badge am Kopf der Editor-Seite | Oeffnet Rueckfrage "Aenderungen verwerfen?" (`Cancel` hat Standardfokus, Focus-Trap) |
| **Veraltet (`stale`)** | Live-`documentRevision !== snapshot.revision` **oder** Backend meldet `errors.compare.documentChanged` | Nein (gesperrt, bisheriger Arbeitsstand bleibt sichtbar bis Refresh/Close) | Deaktiviert | Sichtbares Banner (`role="alert"` bei Apply-Konflikt, `role="status"` bei beobachteter Aenderung): "Der Editor-Inhalt hat sich geaendert". Ganzes Dokument: Aktion `Refresh` (bei Arbeitsstand erst nach Verwerfen-Rueckfrage). Selektion: Hinweis, dass der Vergleich veraltet ist + `Close`. | Bei Arbeitsstand mit Rueckfrage, sonst sofort |
| **Gesperrt (`locked`)** | Buffer schreibgeschuetzt (`readOnly` + Grund aus `readOnlyReason` / Large-File-Hinweis), Buffer geschlossen, fehlende Schreib-Permission (`!canApply`) oder Mehrfach-/Blockselektion (`!singleRange`) | Nein (reiner Betrachter wie `036`, Schloss-Icon) | Deaktiviert | Sichtbarer Grund direkt im Dialog (nicht nur Tooltip) als `role="status"`-Hinweis | Sofort ohne Rueckfrage |

Zustandsuebergaenge:
- `clean` --(`>>` oder Inline-Edit rechts)--> `dirty`
- `dirty` --(Dialog-Undo bis Ausgangsstand)--> `clean`
- `dirty` --(`Apply to Editor` erfolgreich)--> `clean` (Dialog bleibt offen, uebernimmt `newEnd`, `newRevision`, aktualisierte `editor`-Metadaten & Text, berechnet Diff neu, meldet Uebernahme in der Status-Live-Region)
- `dirty` --(`Apply to Editor` -> `errors.compare.documentChanged`)--> `stale` (mit `conflict = true`, `role="alert"`)
- `clean` | `dirty` --(Live-Frame `documentRevision !== snapshot.revision`)--> `stale`
- `stale` (ganzes Dokument) --(`Refresh`, ggf. nach Discard-Confirm)--> `clean` (neuer Schnappschuss ueber `getCompareSource`, Arbeitsstand & Undo-Stack zurueckgesetzt)
- `clean` | `dirty` | `stale` --(Buffer geschlossen / auf read-only geschaltet)--> `locked`
- `Jump to Source` (`F4` oder Stift-Button):
  - Zielzeile = 1-basierte Dokumentzeile der zuletzt fokussierten/editierten Zeile auf der Editor-Seite, sonst erste Editor-Zeile der aktuellen Abweichung (`activeHunkIndex`, mit `lineNumberOffset`), sonst `startLine`.
  - Falls `dirty`: erst Rueckfrage "Aenderungen verwerfen?" (bei `Discard` wird gesprungen, bei `Cancel` bleibt der Dialog offen).
  - Schliesst den Dialog, setzt den Caret im Editor ueber `goToPosition(targetLine, 1)` und scrollt die Zeile sichtbar; falls der Vergleich `stale` war, zeigt der Host eine ehrliche Statusmeldung ("Vergleich war veraltet; zur bestmoeglichen Zeile gesprungen").

---

## 5. Toolbar-Abgleich (Vorlage / heute / nach diesem Prompt)

| Element | WebStorm-Vorlage | Eingebettete Toolbar heute (`036`) | Nach diesem Prompt (`037`) |
|---|---|---|---|
| Vorherige / Naechste Abweichung (`Shift+F7` / `F7`) + Zaehler | `[^]` `[v]` | Vorhanden (`dc-fc-nav`) | Unveraendert vorhanden |
| `Jump to Source` (`F4`, Stift-Symbol) | Stift-Icon neben Navigation | **Fehlt** | Neu in der eingebetteten Toolbar (wenn `showJumpToSource` aktiv) mit `edit`-Icon (Stift), `F4`-Tastenkuerzel und im Kontext der aktuellen Abweichung |
| Unveraenderte Bereiche einklappen | `[Collapse unchanged *]` | Vorhanden (`Collapse Equal` / `Whole File`, `aria-pressed`) | Unveraendert vorhanden |
| `Synchronize Scrolling` | `[Sync scroll]` Toggle | **Fehlt** (Scroll-Kopplung fest verdrahtet) | Neu fuer alle `<dc-file-compare>`-Nutzungen (Side-by-Side): `aria-pressed`-Toggle, Standard `true` (keine Verhaltensaenderung anderswo). Aus: Panes scrollen unabhaengig; `F7`/`Shift+F7` richtet weiterhin beide Seiten aus. |
| Whitespace-Modus / Vergleichsoptionen (Zahnrad) | Zahnrad-Menue (Whitespace, Hervorhebung) | `<select>` `WS: Exact/Trim/Ignore` + `Case` direkt erreichbar | Bleibt direkt erreichbar (keine neuen Diff-Optionen erfunden) |
| Dialog-Undo / Redo (`Cmd/Ctrl+Z`, `Cmd/Ctrl+Shift+Z`) | Editor-Undo | Sichtbar sobald eine Seite editierbar ist (`!leftReadOnly \|\| !rightReadOnly`) | Aktiv sobald die Editor-Seite im Dialog editierbar ist |
| `N differences` + Ansicht-Umschalter (`Side-by-Side` / `Unified`) | Rechts in der Toolbar | Vorhanden | Unveraendert vorhanden |
| `Read Change` (A11y) | - | Vorhanden | Unveraendert vorhanden |
| `Swap`, `Edit Raw`, `Algorithm`, `EOL`, `3-Way`, `Folder` | Nicht im Clipboard-Dialog | Ausgeblendet bei `embedded = true` | Weiterhin ausgeblendet |
| `>>` am Mittelsteg | Links -> Rechts | Vorhanden wenn `!rightReadOnly` | Aktiv wenn editierbar, per Tastatur erreichbar, mit lokalisiertem `aria-label` ("Apply block from clipboard" / "Block aus der Zwischenablage uebernehmen") |
| `<<` am Mittelsteg | Rechts -> Links | Ausgeblendet weil `leftReadOnly = true` | Weiterhin ausgeblendet (`leftReadOnly` immer `true`) |

---

## 6. Vorab-Refactoring von `packages/file-compare/src/file-compare.component.ts`

`file-compare.component.ts` steht aktuell bei **999 Zeilen** (Cap 1.000). Vor allen 037-Features werden zusammenhaengende Verantwortlichkeiten ausgelagert:
- `packages/file-compare/src/file-compare-merge.controller.ts` (neu): kapselt 3-Way-Merge-State, Konfliktaufloesung, AI-Merge-Vorschlaege und Merge-Ausgabe (ca. 180 Zeilen).
- `packages/file-compare/src/file-compare-folder.controller.ts` (neu): kapselt Folder-Compare-Filter, SHA-256-Toggle, Laden/Synchronisieren/Oeffnen von Ordner-Eintraegen (ca. 110 Zeilen).
- `file-compare.component.ts` delegiert an diese beiden paketinternen Helfer und faellt auf ca. 650 Zeilen ab - ausreichend Spielraum fuer `syncScrolling`, `showJumpToSource`, `jumpToSourceRequested`, `focusedRightLine` und `resetWorkingCopy()`, ohne jemals die 1.000-Zeilen-Grenze zu beruehren.

---

## 7. A11y- & UI-Richtlinien (Modern Web Guidance)

- Der Hauptdialog nutzt `dc-modal-dialog` (natives `<dialog>` mit `showModal()`, `aria-labelledby`, `overscroll-behavior: contain` und `[closeGuard]` gegen unbewusstes Schliessen bei Arbeitsstand).
- Die Rueckfrage "Aenderungen verwerfen?" nutzt ebenfalls ein natives `<dialog>` (`dc-modal-dialog` mit `lightDismiss = false`, Focus-Trap und `data-autofocus` auf dem sicheren Button `Cancel` / `Abbrechen`).
- Banner fuer Veraltung / Sperrgrund: `role="status"` (`aria-live="polite"`) fuer beobachtete Aenderungen und Sperrgruende; `role="alert"` fuer Revisionskonflikt beim `Apply to Editor`.
- Alle neuen Buttons (`Apply to Editor`, `Close`, `Refresh`, `Jump to Source`, `Synchronize Scrolling`, `>>`) sind native `<button type="button">` mit klaren Namen, `aria-pressed` fuer Toggle-Schalter, `:focus-visible`-Indikator ueber `--dc-focus-ring` und ausschliesslich Design-Tokens (`--dc-*` / `--ed-*` / `--syn-*`), WCAG AA in `islands-light` und `islands-dark`.

---

## 8. Testplan

### 8.1 Rust-Unit-Tests (`crates/dc-editor-core/src/compare_apply.rs`)
- Passende Revision: Bereich ersetzt, Rueckgabe traegt neues `end`, hoehere `revision`, `changed = true`, korrekte `line_count`/`byte_len`/`eol`; **ein** `undo()` stellt exakt den vorherigen Text **und die vorherige Selektion** wieder her; `redo()` wendet Text und Selektion erneut an.
- Falsche Revision: `DcError` mit `errors.compare.documentChanged`, Dokument byte-identisch, Revision unveraendert, keine `pending_changes`.
- Schreibgeschuetzter Buffer (inkl. `ReadOnlyReason::OsPermission`, `LibraryPath`, `BinaryAsset`, `ManualToggle`): `DcError` mit `errors.compare.readOnly`, Dokument unveraendert.
- Minimaler Edit: 10.000-Zeilen-Bereich mit Aenderung in exakt einer Zeile (Zeile 5.000) -> `document.drain_pending_changes()` enthaelt genau ein `DocumentChangeRecord` fuer diese eine Zeile (nicht 10.000 Zeilen), Undo-Eintrag speichert nur diese Zeile.
- Unveraenderter Text (inkl. reinem EOL-Unterschied `CRLF` auf `LF`-Dokument): `changed = false`, kein Edit, Revision unveraendert, `can_undo() == false`, `!is_dirty()`.
- Randfaelle: Umlaute, Emoji (`😀`, Surrogate Pair = 2 UTF-16 Code Units) und CJK (`漢字`) an den Bereichsgrenzen -> Skalar-Spalten fuer Editor, exakte UTF-16-Spalten im `DocumentChangeRecord`; Bereich am Dokumentanfang/-ende; leerer Ersatztext; ganzes Dokument; rueckwaerts gegebene Koordinaten.
- Zeilenenden: `CRLF`-Text in `LF`-Dokument, `LF`-Text in `CRLF`-Dokument, `LF`-Text in `CR`-Dokument, gemischte Datei beim Oeffnen bleibt ausserhalb des geaenderten Blocks unangetastet.
- Monotone Revision beim Neuladen: `reload_from_text` erhoeht `document.revision()` immer (`0 -> 1`).

### 8.2 Tauri- & Bridge-Tests
- `apps/ide/src-tauri/src/editor_compare_commands.rs`: unbekannter Buffer -> `NotFound`; `editor_apply_compare_result` in `command_manifest.rs`, `main-ide.toml` und `detached-editor.toml`; `diff_apply_hunk_to_right` in `detached-editor.toml`.
- `apps/tauri-bridge/src/editor_compare.rs`: unbekannter Buffer -> `NotFound`; Revision-Konflikt & Erfolg ueber `EditorSessionStore`.
- `apps/ide/src/app/ipc-contract-generated.spec.ts`: Deserialisierung und Aufruf von `editor_apply_compare_result` gegen echte Rust-Fixture (`CompareApplyResult`) + `ReadOnlyReason`.
- Gates: `pnpm ipc:check`, `pnpm ipc:types:check`.

### 8.3 Vitest (`apps/ide/src/app/compare-with-clipboard-*.spec.ts`)
- Zwischenablage-Seite nie editierbar; kein `<<`, kein Swap, kein Inline-Edit links, kein Schreiben in die Zwischenablage.
- `>>` und Inline-Edit rechts aendern nur den Arbeitsstand ("Modified"-Badge sichtbar); Dialog-Undo/Redo (`Cmd/Ctrl+Z`, `Cmd/Ctrl+Shift+Z`) wirkt lokal.
- `Apply to Editor` ruft `applyCompareResult` genau einmal mit `expectedRevision` und komplettem Bereichstext auf; bei Erfolg bleibt Dialog offen, uebernimmt neues `end`/`revision`, berechnet Diff neu, setzt Modified-Hinweis zurueck, meldet Uebernahme in Status-Live-Region, Zeilennummern passen; zweites `Apply` nutzt neue Revision.
- Revisionskonflikt (`errors.compare.documentChanged`) und beobachtete Live-Revisionsaenderung (Frame-Update ohne Polling) fuehren in den Banner-Zustand (`role="alert"` / `role="status"`), `Apply` gesperrt; `Refresh` (ganzes Dokument) laedt neu (mit Rueckfrage bei Arbeitsstand); Selektion zeigt Veraltungshinweis + `Close` (C.3).
- Schliessen (`Close`, `Escape`, X) mit Arbeitsstand zeigt Rueckfrage (`Cancel` fokussiert, Focus-Trap); ohne Arbeitsstand sofort zu.
- Schreibgeschuetzter Buffer (mit `readOnlyReason`), geschlossener Buffer, fehlende Permission und Mehrfach-/Blockselektion -> gesperrt mit sichtbarem Grund.
- `Jump to Source` (`F4` & Toolbar-Button) setzt Caret auf erwartete Dokumentzeile (auch bei veraltetem Vergleich mit Statushinweis) und beachtet Discard-Rueckfrage.
- Sync-Scroll-Schalter (`aria-pressed`, Standard `true`): Aus entkoppelt Panes, `F7`/`Shift+F7` richtet weiterhin beide aus; bestehende `<dc-file-compare>`-Nutzungen unveraendert.
- axe-Pruefung (Struktur/ARIA/Kontrast-Tokens) von Banner, Rueckfrage und Toolbar in hellem und dunklem Theme.

### 8.4 Desktop-E2E (`e2e/desktop/compare-with-clipboard.spec.ts` + `e2e/compare-with-clipboard-a11y.spec.ts`)
- Erweiterung der Desktop-E2E um alle 6 Szenarien aus Prompt 037 Abschnitt 4 (Hunk-Uebernahme + Apply + Dirty + Disk unveraendert; 1x Undo im Editor stellt Originaltext wieder her; externe Dateiaenderung bei offenem Dialog -> Banner & Apply gesperrt; Jump to Source -> Caret auf Zielzeile; schreibgeschuetzter Buffer -> gesperrt mit Grund).
- Erweiterung der Web-A11y-Spec (`e2e/compare-with-clipboard-a11y.spec.ts`) fuer Toolbar (Sync-Scroll, Jump to Source), Banner und Discard-Rueckfrage in hellem und dunklem Theme.

### 8.5 Manuelle Pruefliste (`pnpm tauri:dev`, nach Integration durch Eigentuemer/Stage 2)
- Uebernahme in Datei mit laufendem LSP (keine falschen Diagnosen/Positionen danach).
- Uebernahme in `CRLF`-Datei.
- Uebernahme bei aktiver Collab-Sitzung (falls verfuegbar).
- Uebernahme in grosser Selektion nahe der Grenze aus `036`.

---

## 9. Abnahme-Runde 1: Nachbesserungen (K1, W1-W3, G1, G3-G5)

Alle Befunde der unabhaengigen Abnahmepruefung (Prompt 036/037 Runde 1) wurden gezielt behoben und durch Regressionstests abgesichert:

| Befund | Ursache | Behebung | Regressionstest |
|---|---|---|---|
| **K1** (Links-Pane-Virtualisierung) | `#leftPane` in `file-compare-diff-view.component.ts` las `fc.rightVirtualOffsetTopPx()` und `fc.visibleRightSideBySideRows()` statt der linken Signale -> bei `syncScrolling = false` und >100 Zeilen verschob/leerte sich die linke Seite beim Scrollen der rechten. | `#leftPane` wieder an `fc.virtualOffsetTopPx()` und `fc.visibleSideBySideRows()` gebunden; nur `#rightPane` nutzt `rightVirtualOffsetTopPx()` / `visibleRightSideBySideRows()`. | `compare-with-clipboard-apply.spec.ts` (>100 Zeilen, `syncScrolling = false`, unabhaengiges Scrollen beider Panes). |
| **W1** (Live-Frame nach `Refresh`) | `WorkbenchClipboardCompareService.refreshSnapshot()` lud `getCompareSource`, liess aber `primaryFrame()`/`secondaryFrame()` auf der alten Revision `N` -> `liveRevision() !== fresh.revision` hielt das Stale-Banner sofort wieder offen. | `refreshSnapshot()` aktualisiert nach `getCompareSource` den betroffenen Live-Frame (`refreshPrimaryFrame()` / `refreshSecondaryFrame()`) samt `syncBufferSummaryFromFrame`. | `compare-with-clipboard-host.spec.ts` (Konflikt mit veraltetem Frame `N` -> `Refresh` -> Banner weg -> `Apply to Editor` mit `N+1` erfolgreich). |
| **W2** (Spezifischer `readOnlyReason` bei Apply-Fehler) | `errors.compare.readOnly` transportierte `ReadOnlyReason::label()` in `params.reason`, waehrend `parseReadOnlyReason()` nur camelCase-Enum-Codes akzeptierte -> Lock-Banner fiel auf generischen Text zurueck. | `ReadOnlyReason::code()` liefert kanonisches `params.reasonCode` zusaetzlich zum bestehenden `params.reason` (Rust + In-Memory); `parseCompareApplyError` und `parseReadOnlyReason()` unterstuetzen sowohl `reasonCode`/camelCase als auch die `label()`-Strings. | `compare_apply.rs`, `compare-with-clipboard-editor.spec.ts`, `compare-with-clipboard-host.spec.ts` (alle 4 Gruende). |
| **W3** (`Escape` im Inline-Edit schliesst `<dialog>`) | `(keydown.escape)` am Inline-`<input>` rief nur `stopPropagation()`, nicht `preventDefault()` -> native `<dialog>`-Cancel-Aktion konnte dennoch feuern. | Beide `(keydown.escape)`-Handler rufen `$event.preventDefault(); $event.stopPropagation(); fc.cancelInlineEdit()`. | `compare-with-clipboard-apply.spec.ts` (`event.defaultPrevented === true`, Dialog bleibt offen). |
| **G1** (Geklemmte Zeile im Stale-Jump-Toast) | `jumpToCompareSource` lieferte nur `boolean`; der Toast zeigte `evt.line` statt der realen auf `[1, lineCount]` geklemmten Zielzeile. | `jumpToCompareSource` liefert `Promise<number \| null>` mit der tatsaechlichen geklemmten Zeile (inkl. Nachfuehrung nach externem Schrumpfen); Host uebergibt diese Zeile an `compareClipboard.stale.jumpNote`. | `compare-with-clipboard-host.spec.ts` (Datei extern geschrumpft -> Stale-Jump meldet geklemmte Zeile). |
| **G3** (Axe fuer `ccd-stale-banner`) | `e2e/compare-with-clipboard-a11y.spec.ts` pruefte `ccd-stale-banner` noch nicht. | Axe-Pruefungen fuer `ccd-stale-banner` (`role="status"` + `Refresh` sowie `role="alert"` + `Close`) in `islands-light` und `islands-dark` ergaenzt. | `e2e/compare-with-clipboard-a11y.spec.ts`. |
| **G4** (`focusedByPointerDown` nach Abbruch/Blur) | `EditorPointerService.focusedByPointerDown` wurde bei `onImeBlur` / `pointercancel` nicht zurueckgesetzt. | `focusedByPointerDown = false` in `onImeBlur` sowie `(pointercancel)`-Anbindung auf Primary/Secondary-Viewport (ohne `moveText`-Drop bei Cancel). | `compare-with-clipboard-editor.spec.ts`. |
| **G5** (No-Op-Apply-Meldung) | Bei `applyCompareResult -> changed: false` meldete der Dialog faelschlich `Changes applied to editor`. | Bei `changed: false` wird der Arbeitsstand zurueckgesetzt und `compareClipboard.noChangesApplied` (EN/DE mit echten Umlauten) angesagt. | `compare-with-clipboard-apply.spec.ts` (EN + DE). |
