# Prompt 001: LSP 3.17 Completion-Protokoll, `completionItem/resolve` & Synchroner `didChange`-Flush

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/*`, `docs/architecture.md`.
> **Prioritaet:** P0 (Fundament fuer alle weiteren Completion-Prompts)
> **Abhaengigkeiten:** Keine
> **Groesse:** M-L
> **Betroffene Bereiche:** `crates/dc-lsp`, `apps/ide/src-tauri/src/lsp_commands.rs`, `packages/ide-workbench/src/lsp/`, `apps/ide/src/app/core/backend/`, `apps/ide/src/app/workbench/ide-workbench.controller.ts`.

---

## 1. Ist-Zustand & konkrete Befunde (Code-Audit)

1. **LSP-Sync Race-Condition (250-ms-Debounce):**
   - `IdeWorkbenchController.onActiveEditorFrameChange` (`apps/ide/src/app/workbench/ide-workbench.controller.ts:4499-4519`) sendet `didChangeDocument` erst nach **250 ms Debounce**.
   - Wenn der Nutzer `.` tippt, ruft `SuperEditorComponent.commitTextInput` (`packages/super-editor/src/super-editor.component.ts:6862`) **sofort (0 ms)** `triggerCompletions()` auf. Der Language Server sieht dadurch den alten Dokumentstand **ohne** den gerade getippten Punkt oder Praefix und liefert falsche oder leere Vorschlaege.
2. **Unvollstaendiges `LspCompletionItem`-Modell (`crates/dc-lsp/src/protocol.rs:443-456` & `904-943`):**
   - Folgende LSP-3.17-Felder werden beim Parsen verworfen: `isIncomplete` (aus `CompletionList`), `labelDetails` (`detail` + `description`), `textEdit` (`TextEdit` und `InsertReplaceEdit` mit getrennten `insert`- und `replace`-Ranges), `filterText`, `sortText`, `preselect`, `deprecated` / `tags` (`CompletionItemTag::Deprecated = 1`), `commitCharacters`, `data` (fuer `completionItem/resolve`).
3. **Fehlendes `completionItem/resolve`:**
   - `LspClient::initialize` (`crates/dc-lsp/src/client.rs:557`) kuendigt `resolveSupport: { properties: ["documentation", "detail", "additionalTextEdits"] }` an, aber weder `LspClient` noch `lsp_commands.rs` noch `LspService` implementieren `completionItem/resolve`.
   - Folge: Server wie `vtsls`, `rust-analyzer`, `pyright` und `jdtls` liefern Auto-Import-`additionalTextEdits` und ausfuehrliche Dokumentation erst im Resolve-Schritt - diese gehen aktuell komplett verloren.
4. **Fehlender `CompletionContext`, fehlende Server-Trigger-Zeichen & fehlendes `$/cancelRequest`:**
   - `LspClient::request_completion` (`client.rs:699-714`) sendet kein `context` (`triggerKind`, `triggerCharacter`).
   - `LspClient::initialize` speichert `capabilities.completionProvider.triggerCharacters` und `allCommitCharacters` nicht.
   - Schnelles Tippen erzeugt parallele `textDocument/completion`-Requests ohne `$/cancelRequest` fuer abgeloeste Anfragen.
5. **Unvollstaendige `workspace/configuration` fuer TS/JS & Rust:**
   - `vtsls` / `typescript-language-server` und `rust-analyzer` erhalten nur `null`-Defaults statt aktivierter Auto-Import-, Postfix- und Callable-Completion-Settings.

---

## 2. Ziel & Anforderungen

### A. Rust Core (`crates/dc-lsp`)

1. **Vollstaendige LSP-3.17-Completion-DTOs (`protocol.rs`):**
   - Neues Struct `LspCompletionList { is_incomplete: bool, items: Vec<LspCompletionItem> }`.
   - Neues Struct `LspCompletionLabelDetails { detail: Option<String>, description: Option<String> }`.
   - Neues Enum `LspCompletionTextEdit`:
     - `TextEdit(LspTextEdit)`
     - `InsertReplace { new_text: String, insert: LspRange, replace: LspRange }`
   - Neues Struct `LspCompletionContext { trigger_kind: u8, trigger_character: Option<String> }` (`1 = Invoked`, `2 = TriggerCharacter`, `3 = TriggerForIncompleteCompletions`).
   - `LspCompletionItem` erweitern um: `label_details`, `sort_text`, `filter_text`, `preselect: bool`, `deprecated: bool`, `text_edit: Option<LspCompletionTextEdit>`, `commit_characters: Vec<String>`, `data: Option<serde_json::Value>`.
   - `LspServerCapabilitiesSummary` (abgeleitet aus `initialize`): `completion_trigger_characters: Vec<String>`, `completion_commit_characters: Vec<String>`, `completion_resolve_provider: bool`, `signature_help_trigger_characters: Vec<String>`, `signature_help_retrigger_characters: Vec<String>`, `incremental_sync: bool`.
   - In `initialize`-Client-Capabilities explizit `insertReplaceSupport: true`, `labelDetailsSupport: true`, `tagSupport: { valueSet: [1] }`, `commitCharactersSupport: true`, `preselectSupport: true` deklarieren.
2. **Client-Operationen (`client.rs`):**
   - `request_completion_with_context(&self, uri, position, context: Option<LspCompletionContext>) -> DcResult<LspCompletionList>` (mit optionalem Request-Cancellation-Handle; abwaertskompatible Wrapper-Methode beibehalten falls intern genutzt).
   - `resolve_completion_item(&self, item: &LspCompletionItem) -> DcResult<LspCompletionItem>` via `completionItem/resolve` (inkl. Rueckfuehrung von `documentation`, `detail`, `additionalTextEdits`, `textEdit`).
   - `cancel_request(&self, id: u64) -> DcResult<()>` via JSON-RPC Notification `$/cancelRequest` + automatisches Canceln vorangegangener laufender Completion-Requests fuer dieselbe URI (`active_completion_request_id` pro Client/URI).
   - `capabilities_summary(&self) -> LspServerCapabilitiesSummary` (auch in `LspServerStatus` oder eigenem Command exponierbar).
   - **Gezielte `workspace/configuration`-Antworten** fuer `TypeScript` (`typescript.suggest.autoImports = true`, `typescript.suggest.completeFunctionCalls = false`, `typescript.preferences.includeCompletionsForModuleExports = true`, analog fuer `javascript.*`) und `RustAnalyzer` (`rust-analyzer.completion.autoimport.enable = true`, `rust-analyzer.completion.postfix.enable = true`, `rust-analyzer.completion.callable.snippets = "fill_arguments"`).

### B. Tauri IPC (`apps/ide/src-tauri/src/lsp_commands.rs`)

- Bestehende & neue duenne `async` Commands (alle mit UTF-16/Path-Sicherheit):
  - `lsp_completion` erweitern um optionales `context: Option<LspCompletionContext>` und Rueckgabe `LspCompletionList`.
  - Neu: `lsp_completion_resolve(uri: String, item: LspCompletionItem) -> DcResult<LspCompletionItem>`.
  - Neu: `lsp_server_capabilities(uri: String) -> DcResult<Option<LspServerCapabilitiesSummary>>`.
  - `lsp_did_change` so absichern, dass ein expliziter Sync-Aufruf (`flush`) vor `lsp_completion` garantiert in Reihenfolge verarbeitet wird (FIFO ueber denselben `LspClient` `write_tx`-Channel).

### C. Frontend (`packages/ide-workbench/src/lsp/`, `apps/ide/`)

1. **Typisierte Modelle & Adapter:**
   - `LspCompletionList`, `LspCompletionItem`, `LspCompletionTextEdit`, `LspCompletionContext`, `LspServerCapabilitiesSummary` in `packages/ide-workbench/src/lsp/lsp.models.ts`, `lsp.service.ts` und `apps/ide/src/app/core/backend/tauri-domain-backends.ts` spiegeln (inkl. Browser-Fake-Implementierung fuer `pnpm start` und Vitest).
2. **Synchroner `didChange`-Flush vor Completion:**
   - In `LspService` / `IdeWorkbenchController`: Eine `flushDocumentSync(filePath: string): Promise<void>`-Methode einfuehren, die einen ausstehenden `lspChangeSyncTimer` sofort abbricht, den aktuellen Buffer-Text (oder inkrementelles Delta) liest und `await this.lspService.didChangeDocument(...)` **vor** `requestCompletion` ausfuehrt.
   - `LspEditorIntelligenceProvider.provideCompletions` ruft diesen Flush immer vor `this.lsp.requestCompletion(...)` auf, sodass der Server garantiert exakt die Position und den Text des aktuellen Carets sieht.
   - Alle Requests erhalten eine monoton steigende Sequenznummer im Frontend; veraltete Antworten werden verworfen.

---

## 3. Verifikation & Akzeptanzkriterien

- **Rust Unit- & Protokoll-Tests (`crates/dc-lsp`):**
  - Parsing von `CompletionList` (`isIncomplete = true/false`), `InsertReplaceEdit`, `labelDetails`, `deprecated`/`tags`, `commitCharacters`, `data`.
  - In-Memory Mock-LSP-Test fuer `textDocument/completion` mit `CompletionContext`, anschliessendem `completionItem/resolve` (liefert `additionalTextEdits` + Markdown-`documentation`) sowie `$/cancelRequest` bei ueberlappenden Requests.
  - Verifikation der `workspace/configuration`-Antworten fuer `TypeScript` und `RustAnalyzer`.
- **Frontend Unit-Tests (Vitest):**
  - `TauriLspBackend` Contract-Tests fuer `lsp_completion`, `lsp_completion_resolve`, `lsp_server_capabilities`.
  - Test, dass `flushDocumentSync` einen offenen 250-ms-Debounce-Timer sofort flusht, **bevor** `requestCompletion` aufgerufen wird (kein Stale-State mehr nach `.`-Eingabe).
- **Gesamt-Gate:** `pnpm check` ohne Fehler und Warnungen.
- **Doku:** `docs/architecture.md` (IPC-Tabelle + LSP-Abschnitt) und `prompts/README.md` aktualisieren.
