# Design: Prompt 018 - LSP-Korrektheit (UTF-16/UTF-8), inkrementeller Sync, mehrere Server pro Datei & vollstaendige Feature-Verdrahtung

> **Prompt:** `prompts/018-lsp-korrektheit-und-vollstaendige-verdrahtung.md`
> **Prioritaet:** P0
> **Abhaengigkeiten:** keine (`009`, `010`, `011` liegen bereits in `prompts/done/`)
> **Datum:** 2026-12-08

---

## 1. Ist-Zustand (im Code verifiziert)

Alle 5 Befunde aus Abschnitt 1 des Prompts wurden am aktuellen Stand von `main` (`914729e`) verifiziert; Zeilenabweichungen gegenueber der Analyse wurden festgehalten:

1. **Positionskodierung (Befund B3 - bestaetigt):**
   - `apps/ide/src/app/core/backend/lsp-intelligence.provider.ts:66-71`: `toLspPos` sendet 1-basierte Unicode-Scalar-Spalten direkt als 0-basierte LSP-`character` (`character: pos.column - 1`). Nach jedem Astral-Zeichen (z. B. Emoji `🚀` = 1 Scalar, 2 UTF-16 Code Units, 4 UTF-8 Bytes) sind Hover, Completion, SignatureHelp, Definition, References, CodeAction und Rename verschoben.
   - `apps/ide/src/app/core/backend/lsp-intelligence.provider.ts:73-112, 603-604, 689-690, 736-737`: Eingehende LSP-Koordinaten werden nur bei `EditorTextEdit`/`BatchTextEdit` per `utf16Columns: true`-Workaround behandelt; Hover, PeekLocation, InlayHints und Diagnostics uebernehmen `character + 1` ungeprueft.
   - `apps/ide/src/app/workbench/ide-workbench.controller.ts:4101-4103`: `onDiagnosticSelected` springt auf `diag.range.start.character + 1` ohne Konvertierung.
   - `apps/ide/src/app/workbench/ide-workbench.controller.ts:4681-4692`: `onEditorWorkspaceEdit` rechnet umgekehrt `e.start.column - 1` ohne Kodierungsumrechnung.
   - `crates/dc-lsp/src/client.rs:648-733`: `initialize` sendet kein `general.positionEncodings` und liest `capabilities.positionEncoding` nicht aus.
   - `apps/ide/src-tauri/src/lsp_commands.rs:686-703`: `lsp_pos_to_byte_offset` kodiert UTF-16 fest und kennt kein UTF-8.
2. **Volltext-`didChange` ueber IPC (bestaetigt, Zeilennummer verschoben):**
   - `apps/ide/src/app/core/backend/tauri-domain-backends.ts:1000-1006` (statt `:925` in der Analyse): `TauriLspBackend.didChange` schickt immer `changes: [{ text }]` (Volltext ueber IPC).
   - `apps/ide/src/app/workbench/ide-workbench.controller.ts:4545-4632`: Liest bei Tab-Wechsel und nach 250-ms-Debounce den kompletten Buffertext ueber `getActiveBufferText()` und sendet Volltext per `lsp_did_open`/`lsp_did_change`.
   - `apps/ide/src-tauri/src/editor_commands.rs`: `editor_open_file`, `editor_apply_edit`, `editor_apply_multi_edit`, `editor_undo`, `editor_redo`, `editor_cut_selection`, `editor_replace_matches`, `editor_save_file`, `editor_close_buffer`, `editor_reload_buffer`, `editor_reopen_with_encoding` synchronisieren nicht mit `state.lsp`.
3. **Ein Server pro Datei & ein Root (bestaetigt):**
   - `apps/ide/src-tauri/src/lsp_commands.rs:22-47`: `resolve_server_kind_for_uri` liefert genau ein `Option<LspServerKind>`, `resolve_running_client` genau einen Client.
   - `crates/dc-lsp/src/client.rs:1852-1857`: `LspOrchestrator.clients` ist `BTreeMap<LspServerKind, Arc<LspClient>>` (kein Multi-Root, keine ergaenzenden Server wie ESLint/Angular/Tailwind/Ruff neben dem Hauptserver).
   - `LspServerKind::Eslint` fehlt noch in `dc-lsp`.
   - `packages/ide-workbench/src/lsp/lsp.service.ts:1158-1161`: Bei eingehenden `diagnostics`-Events werden alle Diagnostics fuer `event.uri` geloescht statt nach `(uri, serverKind)` getrennt zusammengefuehrt.
   - `apps/ide/src-tauri/src/commands.rs:1572`: `watch_workspace_files` und FS-Mutationen (`create_fs_entry`, `rename_fs_entry`, `move_fs_entry`, `delete_fs_entry`) informieren `state.lsp` nicht via `workspace/didChangeWatchedFiles`.
   - `workspace/didChangeWorkspaceFolders` ist nicht implementiert.
4. **Backend-Funktionen ohne Aufrufer & fehlende LSP-Features (bestaetigt):**
   - `tauri-domain-backends.ts:1166-1260` (statt `:1098-1191`): `requestTypeDefinition`, `requestPrepareRename`, `requestSemanticTokens`, `requestDocumentSymbols`, `requestWorkspaceSymbols`, `requestCallHierarchy`, `requestTypeHierarchy`, `requestLinkedEditingRange` existieren teils nur als `unknown`-Methoden ohne Aufrufer im UI.
   - `crates/dc-editor-core/src/semantic.rs` implementiert `merge_semantic_over_syntax`, aber `EditorSession::viewport_frame` ruft es nie auf; `lsp_semantic_tokens` nutzt weder `resultId` noch `full/delta`.
   - Komplett fehlend in `dc-lsp` und IPC: `textDocument/diagnostic` & `workspace/diagnostic` (Pull-Diagnostics), `textDocument/implementation`, `textDocument/documentHighlight`, `textDocument/foldingRange`, `textDocument/selectionRange`, `textDocument/documentLink`, Resource-Operations (`CreateFile`, `RenameFile`, `DeleteFile`) in `workspace/applyEdit` inkl. Preview-Dialog.
5. **Call-/Type-Hierarchy (bestaetigt):**
   - `packages/ide-workbench/src/productivity/productivity.service.ts:1076-1086, 1747-1777`: Im Desktop-Pfad (`this.backend` vorhanden) setzen `loadCallHierarchy` und `loadTypeHierarchy` immer `[]` ohne LSP-Abfrage.

---

## 2. Architekturentscheidungen (E1 - E8)

### E1: Einzige Koordinatengrenze in `crates/dc-lsp/src/position.rs` (`ropey::Rope`)
- **Negotiation (`initialize`):** `LspClient::initialize` wirbt mit `capabilities.general.positionEncodings: ["utf-8", "utf-16"]`. Die Server-Antwort `capabilities.positionEncoding` wird als `PositionEncoding` (`Utf8` | `Utf16` | `Utf32`) gespeichert; bei fehlendem Feld greift gemaess LSP 3.17 zwingend `PositionEncoding::Utf16`.
- **Strikte Typ-Trennung in Rust:**
  - `WirePosition { line: u32, character: u32 }` / `WireRange` (0-basiert, kodiert in `PositionEncoding`) existieren **ausschliesslich** intern in `crates/dc-lsp` fuer JSON-RPC-Serialisierung/-Deserialisierung.
  - `LspPosition { line: u32, column: u32 }` / `LspRange` am oeffentlichen `dc-lsp`-, Tauri-IPC- und TypeScript-Vertrag verwenden durchgehend **1-basierte Editor-Koordinaten** (1-basierte Zeile, 1-basierte Unicode-Scalar-Spalte) — identisch zu `dc_editor_core::EditorPosition` und `SuperEditor`'s `EditorPosition`.
- **Konvertierung gegen den echten Rope (`ropey::Rope`):**
  - `crates/dc-lsp` bindet `ropey.workspace = true` ein (keine zyklische Crate-Abhaengigkeit; `dc_editor_core::Document::rope()` teilt seinen Rope in `O(1)` per `Arc`-Clone).
  - `editor_pos_to_wire(&Rope, LspPosition, PositionEncoding) -> WirePosition` nutzt `rope.line_to_char`, `rope.char_to_byte` (UTF-8), `rope.char_to_utf16_cu` (UTF-16) bzw. Scalar-Offset (UTF-32) mit exakter Zeilengrenzen-Behandlung (ohne `\r`/`\n`, plus EOF-Zeile).
  - `wire_pos_to_editor(&Rope, WirePosition, PositionEncoding) -> LspPosition` konvertiert in die Gegenrichtung fuer alle eingehenden Responses, Notifications (`publishDiagnostics`), Pull-Diagnostics, Locations, Edits, InlayHints, CodeLenses, Symbols, Hierarchies, Highlights, SelectionRanges, Links, LinkedEditingRanges, Semantic Tokens und server-initiierte `workspace/applyEdit`.
  - Fuer nicht im Editor geoeffnete Dateien (z. B. Cross-File-Definition/References/Rename/WorkspaceSymbol) laedt der `DocumentRopeStore` in `dc-lsp` einen begrenzten Disk-Rope (bis 16 MiB) fuer die Konvertierung der Ziel-URI.
- **Frontend-Konsequenz:** `toLspPos`, alle `+ 1`/`- 1`-Spaltenrechnungen in `lsp-intelligence.provider.ts`, `ide-workbench.controller.ts` (`onDiagnosticSelected`, `onEditorWorkspaceEdit`), `problems-panel.component.ts` und der `utf16Columns: true`-Workaround fuer LSP-Edits entfallen vollstaendig.

### E2: Inkrementeller Dokument-Sync direkt in Rust (0 Volltext ueber IPC)
- **Change-Journal in `crates/dc-editor-core/src/document.rs`:**
  - `DocumentChangeRecord` erfasst direkt unmittelbar vor jedem sequenziellen `rope.remove`/`rope.insert` in `Document::apply_edits`, `Document::undo` und `Document::redo` die exakten Vor-Edit-Koordinaten in allen drei Einheiten (0-basierte Zeile + Scalar-Spalte, UTF-8-Byte-Spalte, UTF-16-Code-Unit-Spalte) plus `new_text`.
  - `DocumentMutationEvent` unterscheidet `Incremental(Vec<DocumentChangeRecord>)` und `FullReset` (fuer `reopen_with_encoding` / komplette Disk-Neuladung).
  - Weil `apply_edits`/`undo`/`redo` Rueckwaerts-Operationen sequenziell auf dem Rope ausfuehren und die Records in exakt dieser Ausfuehrungsreihenfolge emittieren, ueberfuehrt `contentChanges[k]` den Dokumentzustand `S_k` exakt in `S_{k+1}` (gemaess LSP 3.17 Spezifikation).
- **LSP-Sync-Bruecke in `apps/ide/src-tauri/src/editor_commands.rs` + `crates/dc-lsp`:**
  - Jede Editor-Lebenszyklus- und Edit-Operation (`editor_open_file`, `editor_create_buffer`, `editor_reload_buffer`, `editor_reopen_with_encoding`, `editor_apply_edit`, `editor_apply_multi_edit`, `editor_undo`, `editor_redo`, `editor_cut_selection`, `editor_replace_matches`, `editor_save_file`, `editor_close_buffer`) uebergibt `(uri, language_id, rope.clone(), drained_mutations)` direkt an `state.lsp`.
  - `LspOrchestrator` pflegt einen streng monotonen `version: i32` pro Dokument und pro `(client, uri)` die zuletzt gesendete Version.
  - Unterstuetzt ein Server inkrementellen Sync (`sync_kind == 2`), sendet `LspClient` ausschliesslich `TextDocumentContentChange::incremental(wire_range, new_text)` in dessen ausgehandeltem `PositionEncoding`. Nur bei Servern mit `sync_kind == 1` (Full-Only) sendet Rust intern Volltext aus dem Rope (weiterhin 0 Volltext ueber IPC).
  - Da alle ausgehenden JSON-RPC-Frames eines `LspClient` ueber einen einzelnen FIFO-`mpsc`-Kanal (`write_tx`) laufen und vor jeder LSP-Anfrage `ensure_uri_synced_with_lsp(&state, &uri)` ausgefuehrt wird (inkl. Nachziehen von `didOpen` falls ein Server spaeter gestartet wurde), ist der Server vor jeder Anfrage garantiert auf dem aktuellen Stand — ohne Debounce-Rennen.
- **Entfernung veralteter Volltext-IPC-Commands:**
  - `lsp_did_open`, `lsp_did_change`, `lsp_did_save`, `lsp_did_close` werden vollstaendig aus `lsp_commands.rs`, `lib.rs`, `command_manifest.rs`, `permissions/*.toml`, `TauriLspBackend` und `ide-workbench.controller.ts` (inkl. 250-ms-Timer `lspChangeSyncTimer`, `syncActiveBufferToLsp`, `registerDocumentSyncFlusher`) entfernt.
  - Ein statischer Regressions-Check in `scripts/check-ipc-wiring.mjs` und ein Vitest-Test erzwingen dauerhaft: kein `lsp_did_change`, kein Volltext-`didChange`, kein `toLspPos`.

### E3: Mehrere Server pro Datei & Multi-Root-Orchestrierung
- **Instanz-Schluessel:** `LspOrchestrator` schluesselt aktive Clients nach `LspServerInstanceKey { kind: LspServerKind, root: String }` (kanonisierter Projekt-Root) statt nur nach `LspServerKind`.
- **Ergaenzende Server:**
  - `LspServerKind` wird um `Eslint` (`vscode-eslint-language-server --stdio`) erweitert.
  - `server_kinds_for_path(path, workspace_root)` liefert `DocumentServerPlan { primary: LspServerKind, supplementary: Vec<LspServerKind> }`:
    - TS/JS/TSX/JSX -> primaer `TypeScript`, ergaenzend `Eslint`, `Angular` (bei Angular-Projekt), `Tailwind` (bei Tailwind-Projekt).
    - HTML -> primaer `Html`, ergaenzend `Angular`, `Tailwind`.
    - CSS/SCSS/LESS -> primaer `Css`, ergaenzend `Tailwind`.
    - Vue / Svelte -> primaer `Vue`/`Svelte`, ergaenzend `Eslint`, `Tailwind`.
    - Python -> primaer `Python`, ergaenzend `PythonRuff`.
    - Rust / Java / JSON / SQL -> jeweiliger primaerer Server.
- **Multi-Root-Aufloesung (`detect_project_root_for_file`):**
  - Ermittelt fuer jede Datei und Server-Art das naechstgelegene Manifest (`Cargo.toml` mit `[workspace]`-Praeferenz, `tsconfig.json`/`jsconfig.json`/`package.json`, `pyproject.toml`/`pyrightconfig.json`/`ruff.toml`, `pom.xml`/`build.gradle`) innerhalb der geoeffneten Workspace-Ordner. Monorepos mit getrennten Projekten erhalten automatisch eigene Server-Instanzen pro Root.
  - `workspaceFolders` werden bei `initialize` vollstaendig uebergeben und bei Ordnerwechsel/`attach` per `workspace/didChangeWorkspaceFolders` aktualisiert (`lsp_update_workspace_folders` + `open_project`/`close_project`).
- **Zusammenfuehrung ueber alle Server einer Datei:**
  - **Diagnostics:** Jedes `LspDiagnostic` traegt `server_kind: Option<LspServerKind>` und ein garantiertes `source` (Fallback `kind.short_label()`). Speicherung und Event-Update trennen nach `(uri, server_kind)`, damit Server B niemals die Diagnostics von Server A ueberschreibt.
  - **Completion:** Parallele Abfrage aller aktiven Server fuer die Datei; jedes `LspCompletionItem` erhaelt `server_kind` und `source_label` (Anzeige als Quellen-Badge im Completion-Popup); Deduplizierung unter Erhalt der Primaer-Server-Prioritaet; `is_incomplete = any(...)`.
  - **Code Actions:** Zusammenfuehrung aller Server (mit server-zugeordneten Diagnostics), Kennzeichnung mit `server_kind`, bevorzugte Aktionen zuerst.
  - **Formatierung mit konfigurierbarem Vorrang:** `LspOrchestrator::set_formatting_priority(language, Vec<LspServerKind>)` (`lsp_set_formatting_priority` + Settings); Standard-Prioritaet prueft spezialisierte Formatter (z. B. `PythonRuff` vor `Python`, konfigurierte Reihenfolge sonst) bis ein Server mit `documentFormattingProvider` Edits liefert.
- **Watcher, Konfiguration & Fortschritt:**
  - `watch_workspace_files` in `commands.rs` sowie FS-Mutationen (`create_fs_entry`, `rename_fs_entry`, `move_fs_entry`, `delete_fs_entry`, `write_text_file`, `lsp_apply_workspace_edit`) senden `workspace/didChangeWatchedFiles` an alle laufenden Server.
  - `workspace_configuration_value` liefert sinnvolle Konfigurationen fuer alle 14 `LspServerKind`-Typen (inkl. ESLint, Angular, Vue, Tailwind, HTML, CSS, JSON, Svelte, SQL).
  - `window/workDoneProgress/create` wird explizit bestaetigt; parallele `$/progress`-Tokens werden pro Client in einer Map verwaltet und live an die Statusleiste gestreamt.

### E4: Semantic Tokens (`full` + `full/delta`) direkt im `ViewportFrame`
- `LspClient` cacht pro URI `(result_id: Option<String>, raw_data: Vec<u32>)` und nutzt `textDocument/semanticTokens/full/delta`, sobald `result_id` vorliegt und der Server `full.delta` ankuendigt (Fallback auf `full`).
- `dc-lsp` dekodiert die 5-Tupel gegen die Server-Legend und rechnet `(line, start_char, length)` gegen den echten Rope aus dem ausgehandelten `PositionEncoding` in Unicode-Scalar-Spalten um.
- `crates/dc-editor-core/src/highlight.rs`: `HighlightSpan` erhaelt optionale Felder `semantic_type: Option<SemanticTokenType>` und `semantic_modifiers: Vec<SemanticTokenModifier>` (`#[serde(default, skip_serializing_if = ...)]`).
- `EditorSession` speichert `semantic_tokens: Vec<SemanticTokenSpan>` (`set_semantic_tokens` / `clear_semantic_tokens`) und ruft in `viewport_frame` `crate::semantic::merge_semantic_over_syntax` in `O(log N)` pro sichtbarer Zeile auf.
- `lsp_refresh_semantic_tokens(buffer_id, uri)` aktualisiert den Buffer in `state.editors` direkt in Rust; `SuperEditorComponent` triggert Refresh bei Buffer-Wechsel und nach Edits (debounced, blockiert niemals das Tippen) und rendert alle `--syn-sem-*` und `.syn-mod-*` Klassen ausschliesslich ueber Theme-CSS-Variablen aus `packages/ui-kit/styles/themes.css` (keine hardcoded Farben).

### E5: Pull-Diagnostics (`textDocument/diagnostic` + `workspace/diagnostic`)
- `initialize` wirbt mit `textDocument.diagnostic: { dynamicRegistration: false, relatedDocumentSupport: true }`.
- `LspServerCapabilitiesSummary` speichert `supports_pull_diagnostics`, `supports_workspace_pull_diagnostics` und `position_encoding`.
- `LspClient` haelt `diagnostic_result_ids: RwLock<HashMap<String, String>>` fuer `previousResultId`, unterstuetzt `kind: "full"` (inkl. `relatedDocuments`) und `kind: "unchanged"`, sowie `workspace/diagnostic`.
- `LspOrchestrator::pull_document_diagnostics` und `pull_workspace_diagnostics` fragen Pull-faehige Server ab und fallen fuer Push-Server nahtlos auf deren `publishDiagnostics`-Cache zurueck.

### E6: Fehlende LSP-Features Ende-zu-Ende bis ins UI
| Feature | LSP-Methode | Tauri IPC | Frontend / UI-Verdrahtung |
|---|---|---|---|
| Implementation | `textDocument/implementation` | `lsp_implementation` | `LspService` -> `LspEditorIntelligenceProvider` -> `SuperEditor.openPeekLocations('implementation')` + Action `navigate.goToImplementation` |
| Type Definition | `textDocument/typeDefinition` | `lsp_type_definition` | Fix in `ide-workbench.controller.ts` (`navigate.goToTypeDefinition`) -> `SuperEditor.openPeekLocations('typeDefinition')` |
| Prepare Rename | `textDocument/prepareRename` | `lsp_prepare_rename` | `SuperEditor.openInlineRename()` validiert per `prepareRename`, uebernimmt `placeholder` & `range`, meldet nicht-umbenennbare Symbole ehrlich |
| Document Symbols | `textDocument/documentSymbol` | `lsp_document_symbol` | Typisiert `LspDocumentSymbol` -> `Structure`-Panel (`activeOutlineSymbols` bevorzugt LSP, Fallback Tree-sitter) |
| Workspace Symbols | `workspace/symbol` | `lsp_workspace_symbol` | Typisiert `LspSymbolInformation` -> `QuickNav` (`Go to Symbol`) fuehrt LSP-Symbole mit lokalem Index zusammen |
| Linked Editing | `textDocument/linkedEditingRange` | `lsp_linked_editing_range` | Typisiert `LspLinkedEditingRanges` -> `SuperEditor` hebt verknuepfte Bereiche hervor (`.se-linked-edit-range`) und spiegelt Edits atomar per `applyBatchEdits` |
| Document Highlight | `textDocument/documentHighlight` | `lsp_document_highlight` | `LspDocumentHighlight` -> `SuperEditor` hebt Symbol-Vorkommen (`.se-doc-hl-text/-read/-write`) am Caret hervor |
| Folding Ranges | `textDocument/foldingRange` | `lsp_folding_ranges` | `LspFoldingRange` (1-basiert) -> `SuperEditor` kombiniert Server-Folds mit Tree-sitter-Folds |
| Selection Range | `textDocument/selectionRange` | `lsp_selection_ranges` | `LspSelectionRange`-Kette -> `SuperEditor.expandSelection()` / `shrinkSelection()` laufen die LSP-Parent-Kette ab (Fallback AST) |
| Document Links | `textDocument/documentLink` | `lsp_document_links` | `LspDocumentLink` -> `SuperEditor` markiert klickbare Links (`.se-doc-link`, Cmd/Ctrl+Klick oeffnet Datei im Editor oder externe URL sicher) |
| Call Hierarchy | `prepareCallHierarchy` + `incoming`/`outgoing` | `lsp_call_hierarchy` | Typisiert `LspCallHierarchyResult` -> `ProductivityService` + `PowerToolsPanel` + Action `navigate.callHierarchy` + Sprung per Klick |
| Type Hierarchy | `prepareTypeHierarchy` + `supertypes`/`subtypes` | `lsp_type_hierarchy` | Typisiert `LspTypeHierarchyResult` -> `ProductivityService` + `PowerToolsPanel` + Action `navigate.typeHierarchy` + Sprung per Klick |

### E7: `workspace/applyEdit` inkl. `CreateFile`/`RenameFile`/`DeleteFile` mit Vorschau & Trust-Gate
- `LspWorkspaceEdit` enthaelt `changes: BTreeMap<String, Vec<LspTextEdit>>` und `resource_operations: Vec<LspResourceOperation>` (`CreateFile`, `RenameFile`, `DeleteFile`).
- `initialize` wirbt mit `workspace.workspaceEdit: { documentChanges: true, resourceOperations: ["create", "rename", "delete"] }`.
- `lsp_preview_workspace_edit(workspace_root, edit)` prueft Workspace Trust + `dc_core::resolve_confined_path` fuer alle Zielpfade und erzeugt `LspWorkspaceEditPreview` (Datei-Edits mit Vorher/Nachher-Vorschau + Dateiop-Liste + Warnungen).
- Server-initiierte `workspace/applyEdit`-Anfragen werden in `LspClient` ueber eine nicht-blockierende Pending-Confirmation-Map (`edit_id -> oneshot::Sender<ApplyEditDecision>`) als `LspEvent::ApplyEdit { edit_id, kind, label, edit }` an das Frontend gemeldet; das Frontend oeffnet ein barrierefreies Preview-Modal (`<dc-workspace-edit-preview-modal>`) mit Diff-/Operations-Uebersicht und **Apply** / **Cancel**.
- `lsp_respond_apply_edit(workspace_root, edit_id, approved)` (als `DANGEROUS_COMMAND` geschuetzt!) wendet bei Bestaetigung alle Text-Edits und Resource-Operationen atomar innerhalb des confined Workspace an, aktualisiert geoeffnete Editor-Buffer, sendet `didChangeWatchedFiles` und antwortet dem LSP-Server wahrheitsgemaess mit `{ "applied": true }` bzw. `{ "applied": false, "failureReason": ... }`.
- Auch Client-seitige `LspWorkspaceEdit`s mit `resourceOperations` (z. B. Refactorings, die Dateien anlegen/umbenennen/loeschen) laufen ueber dieselbe Vorschau-Maske.

### E8: Sicherheits- & IPC-Vertragspflichten (Prompt 009 & 010)
- Alle neuen Commands werden in `apps/ide/src-tauri/src/lib.rs`, `command_manifest.rs`, `permissions/main-ide.toml` und (nur lesende Commands) `permissions/detached-editor.toml` gepflegt.
- `lsp_respond_apply_edit` und `lsp_apply_workspace_edit` erzwingen `require_trusted_workspace` + `resolve_confined_path` fuer jede Datei und stehen in `DANGEROUS_COMMANDS` in `scripts/check-ipc-wiring.mjs`.
- `lsp_did_open`, `lsp_did_change`, `lsp_did_save`, `lsp_did_close` werden entfernt; `export_ipc_types.rs` exportiert alle neuen/aktualisierten LSP-DTOs, `pnpm ipc:types:generate` aktualisiert `ipc-types.ts` und `ipc-contract-fixtures.ts`.
- Keine `config_dir`-Parameter in IPC-Commands.

---

## 3. Anpassung bestehender Tests (Begruendung gemaess `AUFTRAG.md`)

Folgende bestehende Tests testen bewusst die alten (durch Prompt 018 abgeloesten) Schnittstellen und werden auf die neuen, strengeren Vertraege umgestellt (ohne Assertions abzuschwaechen):
1. `apps/ide/src/app/lsp-treesitter-wave4.spec.ts`: Pruefte bislang `LspPosition { line, character }` (0-basiert) und `registerDocumentSyncFlusher` + Volltext-`didChangeDocument`. Wird auf 1-basierte Editor-Koordinaten `{ line, column }` sowie die neuen Features (`prepareRename`, `typeDefinition`, `implementation`, `linkedEditing`, `documentHighlight`) umgestellt; statt des alten TS-Flushers testen wir die Abwesenheit von Volltext-`didChange` und die echte Rust-Synchronisation.
2. `apps/ide/src/app/tauri-adapters-contract.spec.ts` & `ipc-contract-generated.spec.ts`: Aktualisierung der erwarteten Command-Namen (Wegfall von `lsp_did_*`, Hinzufuegen der neuen Commands) und der neuen `LspPosition { line, column }` Signatur gegen die frisch generierten Rust-Fixtures.
3. `apps/ide/src/app/image-viewer.spec.ts:281`: Pruefte per Spy auf `didOpenDocument`, dass Rasterbilder kein LSP-Sync ausloesen. Wird auf echte Backend-/Buffer-Pruefung umgestellt (Rasterbild-Buffer wird read-only mit leerem Text geoeffnet und loest keinen LSP-Request aus).
4. `e2e/desktop/workflows.spec.ts` (Workflow 3): Rief bisher direkt `lsp_did_open`/`lsp_did_change` per Volltext-IPC auf. Wird auf echte Editor-Commands (`editor_open_file`, `editor_apply_edit`, `editor_save_file`) umgestellt und testet damit zusaetzlich den neuen Rust-internen inkrementellen Sync am echten Tauri-Binary.

---

## 4. Verifikations- und Testplan

1. **Rust-Unit- & Integrationstests (`crates/dc-lsp`, `crates/dc-editor-core`, `apps/ide/src-tauri`):**
   - Skriptbarer Fake-LSP-Server ueber `tokio::io::duplex` mit umschaltbarer `PositionEncoding` (`utf-8` und `utf-16`), echtem Dokument-Puffer und allen LSP-3.17-Methoden.
   - **Unicode-Positionstests (UTF-8 & UTF-16):** Zeilen mit Emoji (`🚀`, `👨‍👩‍👧‍👦`), CJK (`日本語`) und kombinierten Zeichen (`e\u{0301}`) in beide Richtungen fuer Hover, Completion, Definition, References, Rename, Diagnostics, Symbols, Semantic Tokens, Linked Editing, Document Highlight, Selection Range, Document Links.
   - **Property-Test fuer inkrementellen Sync (`dc_editor_core::Document` Rope -> Fake-LSP-Server):** >= 250 deterministische Zufalls-Edits (ASCII, Emoji, CJK, Combining Marks, Multi-Line, Batch-Edits, Undo, Redo) fuer **beide** Kodierungen (`utf-8` und `utf-16`) mit byte-exaktem Inhaltsvergleich (`server_doc == editor_doc.text()`) nach jedem Schritt.
   - **Multi-Server-Merge & Multi-Root:** Zwei Server fuer dieselbe Datei (z. B. `TypeScript` + `Eslint`, `Python` + `PythonRuff`) pruefen Diagnose-Isolation/Merge, Completion mit Quellenangabe, Code Actions, Formatierungs-Vorrang sowie Routing zweier getrennter Roots (`packages/a/tsconfig.json`, `packages/b/tsconfig.json`) inkl. `workspace/didChangeWorkspaceFolders`.
   - **Semantic Tokens im `ViewportFrame`:** `full` + `full/delta` eingemischt in `EditorSession::viewport_frame` inkl. Emoji-Offset und `--syn-sem-*`-Mapping.
   - **Pull-Diagnostics:** `textDocument/diagnostic` (`full` + `unchanged` mit `previousResultId`), `workspace/diagnostic`, Fallback auf `publishDiagnostics`.
   - **`workspace/applyEdit`:** `CreateFile`, `RenameFile`, `DeleteFile` + Text-Edits mit Preview, Workspace-Trust-Blockade im Restricted Mode und Path-Confinement-Blockade gegen `../escape`.
2. **Frontend-Vitest-Tests (`apps/ide`, `packages/super-editor`, `packages/ide-workbench`):**
   - Regressions-Test: Kein Aufruf von `lsp_did_change` / Volltext-`didChange` und kein `toLspPos` im Frontend-Code.
   - Tests fuer Semantic-Token-Rendering (`syn-sem-*` / `syn-mod-*`), Linked Editing, Document Highlight, Selection Range, Folding, Document Links, `prepareRename`, Structure-Panel mit LSP-DocumentSymbols, QuickNav mit LSP-WorkspaceSymbols, Call-/Type-Hierarchy-Panel und Workspace-Edit-Preview-Modal.
3. **Echter Desktop-E2E (`e2e/desktop/`):**
   - `typescript-language-server` (Apache-2.0) als Root-`devDependency` verfuegbar (lokal und in CI).
   - Neuer E2E-Test (`e2e/desktop/lsp-correctness.spec.ts`) gegen das echte kompilierte Tauri-Binary mit echtem `typescript-language-server`:
     - Datei ueber echten Editor oeffnen und inkrementell editieren (ohne `lsp_did_change`).
     - **Go to Definition** auf ein Symbol **nach einem Emoji (`🚀`)** auf derselben Zeile springt auf exakt die richtige Zielposition in `math.ts`.
     - **Prepare Rename + Cross-File Rename** auf einem Symbol **nach einem Emoji (`🚀`)** benennt das Symbol fehlerfrei ueber beide Dateien (`app.ts` und `math.ts`) um, ohne Emoji oder Nachbarzeichen zu beschaedigen.
     - Diagnose-Sprung nach einem Emoji landet auf exakt der richtigen Scalar-Spalte.
4. **Gesamt-Gates:**
   - `pnpm ipc:types:generate` & `pnpm ipc:types:check`
   - `pnpm check`
   - `cargo check -p dev-commander-ide --release`
   - `pnpm test:e2e:desktop`
