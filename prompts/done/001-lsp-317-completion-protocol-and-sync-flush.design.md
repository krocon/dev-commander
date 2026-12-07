# Design Note 001: LSP 3.17 Completion Protocol, `completionItem/resolve` & Synchronous `didChange` Flush

## Decisions

- **E1 (Full LSP 3.17 Completion DTOs):** Introduce `LspCompletionList`, `LspCompletionLabelDetails`, `LspCompletionTextEdit` (tagged enum `textEdit` | `insertReplace`), `LspCompletionContext`, and `LspServerCapabilitiesSummary` in `crates/dc-lsp/src/protocol.rs`. Extend `LspCompletionItem` with `label_details`, `sort_text`, `filter_text`, `preselect`, `deprecated`, `text_edit`, `commit_characters`, and `data` (all `#[serde(default)]` for safe deserialization).
- **E2 (Server Capabilities & Client Capabilities):** Advertise `insertReplaceSupport`, `labelDetailsSupport`, `tagSupport: { valueSet: [1] }`, `commitCharactersSupport`, and `preselectSupport` in `LspClient::initialize`. Parse and retain `LspServerCapabilitiesSummary` (`completionProvider.triggerCharacters`, `allCommitCharacters`, `resolveProvider`, `signatureHelpProvider.*`, `incremental_sync`).
- **E3 (Request Cancellation & FIFO Ordering):** Track the active completion request ID per URI on `LspClient`. Starting a new `textDocument/completion` for the same URI automatically sends `$/cancelRequest` for the previous in-flight ID and cancels its pending oneshot with `DcErrorCode::Cancelled`. Because `did_change` enqueues synchronously onto the single FIFO `write_tx` channel before returning, awaiting `lsp_did_change` before `lsp_completion` guarantees strict server-side ordering.
- **E4 (Language Server Configuration):** Answer `workspace/configuration` requests with exact `items.len()` entries populated for `TypeScript` (`typescript.*`, `javascript.*`, `vtsls.*` auto-imports & module export completions) and `RustAnalyzer` (`rust-analyzer.completion.*` autoimport, postfix, callable snippets).
- **E5 (Frontend Synchronous Flush & Sequence Guard):** `LspService` exposes `registerDocumentSyncFlusher` and `flushDocumentSync(filePath)`. `IdeWorkbenchController` registers its flusher which cancels any pending 250 ms `lspChangeSyncTimer`, reads the current active buffer text, and awaits `didOpenDocument` / `didChangeDocument` immediately. `LspEditorIntelligenceProvider.provideCompletions` always awaits `flushDocumentSync` before `requestCompletion` and guards against out-of-order responses with a monotonic sequence counter.

## IPC Contracts (`apps/ide/src-tauri/src/lsp_commands.rs`)

| Command | Input | Output |
|---|---|---|
| `lsp_completion` | `uri: String, position: LspPosition, context?: LspCompletionContext` | `LspCompletionList` |
| `lsp_completion_resolve` | `uri: String, item: LspCompletionItem` | `LspCompletionItem` |
| `lsp_server_capabilities` | `uri: String` | `Option<LspServerCapabilitiesSummary>` |

## Test Plan

1. **Rust (`crates/dc-lsp`):**
   - Protocol parsing tests for `CompletionList` (`isIncomplete` true/false), `InsertReplaceEdit`, `TextEdit`, `labelDetails`, `deprecated` & `tags: [1]`, `sortText`, `filterText`, `preselect`, `commitCharacters`, `data`, and `LspServerCapabilitiesSummary`.
   - In-memory duplex Mock-LSP test verifying `CompletionContext` transmission, `completionItem/resolve` returning `additionalTextEdits` + markdown `documentation`, automatic `$/cancelRequest` on overlapping requests for the same URI, and `workspace/configuration` responses for `TypeScript` and `RustAnalyzer`.
2. **Frontend (Vitest):**
   - `TauriLspBackend` contract tests for `lsp_completion` (with `context`), `lsp_completion_resolve`, and `lsp_server_capabilities`.
   - Flush race-condition test proving `flushDocumentSync` cancels an armed 250 ms debounce timer and completes `didChangeDocument` strictly before `requestCompletion` is invoked, plus stale-response sequence discarding.
3. **Full Gate:** `pnpm check` green (0 errors, 0 warnings, 0 dead IPC commands).
