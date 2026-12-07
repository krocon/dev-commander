# Design Note 007: Full-Line (Offline FIM) & AI Inline Ghost-Text Completion

## Decisions

- **E1 (Rust FIM / Inline-Completion Engine in `crates/dc-ai/src/inline_completion.rs`):**
  - Introduce typed, camelCase-serialized models: `InlineCompletionMode` (`disabled` | `localFim` | `cloudFim`), `InlineCompletionOpenTabContext`, `InlineCompletionRequest`, `InlineCompletionCandidate`, `InlineCompletionResponse`, and `LocalFimModelInfo`.
  - **Offline Local FIM (default when enabled):** Strictly validates loopback-only URLs (`localhost`, `127.0.0.1`, `[::1]`) so zero cloud traffic can leave the machine. Supports both Ollama native `/api/generate` (`prompt` + `suffix`, `stream: false`, `temperature: 0.0`) and OpenAI-compatible `/v1/completions` (LM Studio / `llama.cpp`) using model-family FIM templates (`<|fim_prefix|>...<|fim_suffix|>...<|fim_middle|>` for Qwen, `<fim_prefix>` for StarCoder, DeepSeek FIM tokens, CodeLlama `<PRE>/<SUF>/<MID>`). `detect_local_fim_models` probes local Ollama `/api/tags` with a short timeout and returns an empty list cleanly when offline.
  - **Cloud AI FIM (explicit opt-in):** Reuses `AiHttpTransport` + configured `Anthropic` / `OpenAi` / `Gemini` providers with a compact FIM system prompt (`max_tokens: 128` multi-line / `64` single-line, `temperature: 0.0`, stop sequences).
- **E2 (Privacy, Context Window, 128-Entry LRU Continuation Cache, Cancellation & Post-Processing):**
  - Bounds context strictly to ~4,000 chars prefix (max 80 lines), ~1,500 chars suffix (max 30 lines), and up to 3 open-tab headers (~400 chars each).
  - Hard-blocks sensitive files (`.env`, `.env.*`, `*.pem`, `*.key`, `id_rsa`, `id_ed25519`, `*.p12`, `*.pfx`) plus workspace `.dcaiignore` / `.aiignore` rules before any request is dispatched. Runs `redact_agent_secrets` (`sk-...`, `ghp_...`, `AKIA...`, Bearer tokens, PEM blocks) across prefix, suffix, and open-tab headers.
  - Implements a 128-entry LRU prefix cache (`InlineCompletionLruCache`) with 0 ms continuation slicing: when the user types characters matching the cached suggestion prefix, the remaining suffix is sliced and returned immediately without an HTTP roundtrip.
  - `InlineCompletionCoordinator` tracks per-buffer active `CancellationHandle`s so any newer request for a buffer immediately cancels the previous in-flight HTTP request (`tokio::select!` on `CancellationHandle::cancelled()`).
  - Post-processing strips hallucinated markdown code fences and leaked FIM control tokens, deduplicates trailing overlap with the existing suffix, enforces line limits (`1` single-line / `6` multi-line), and drops empty/whitespace-only candidates.
- **E3 (Tauri IPC & `AiAssistantService` Wiring):**
  - Expose `ai_inline_completion`, `ai_cancel_inline_completion`, and `ai_detect_local_fim_models` in `apps/ide/src-tauri/src/ai_commands.rs` backed by `AiRuntimeRegistry.inline_completion` and registered in `apps/ide/src-tauri/src/lib.rs`.
  - Wire through `TauriAiBackend`, `AiBackendApi`, `BrowserAiBackendFake`, and `AiAssistantService` (`requestInlineCompletion`, `cancelInlineCompletion`, `detectLocalFimModels`, plus reactive `inlineCompletionMode` signal defaulting to `localFim`).
- **E4 (Frontend Async Ghost-Text & Multi-Line Rendering):**
  - Extend `EditorIntelligenceProvider` with optional `provideInlineCompletionsAsync(req, abortSignal)` and `cancelInlineCompletion(requestId)`.
  - Remove the 3 hardcoded demo ghost strings on desktop (`LspEditorIntelligenceProvider` delegates honestly to `AiAssistantService.requestInlineCompletion` when desktop live and returns `[]`/`null` when disabled or unavailable; `DefaultEditorIntelligenceProvider.provideGhostCompletion` returns `null`).
  - `SuperEditorComponent` triggers debounced (250 ms default, configurable via `inlineCompletionDelayMs`) async ghost-text requests when the completion popup is closed and no snippet session is active, cancels prior requests via `AbortController` + `cancelInlineCompletion`, performs 0 ms client-side continuation slicing on matching keystrokes, and renders line 1 inline after the caret (`.se-ghost-text`) plus lines 2..N in a non-layout-shifting `.se-ghost-block` overlay below the active line and a subtle hint chip (`Tab · Alt+→ word · Esc`) using strictly theme tokens (`--ed-ghost-fg`, `--dc-text-muted`, `--ed-bg`, `--dc-border-subtle`).
- **E5 (Granular Accept, Candidate Cycling & Keymap Registration):**
  - Enforce strict `Tab` priority: Completion Popup > Snippet Choice/Session > Ghost Text > Postfix/Emmet > Indent.
  - Add pure helper `packages/super-editor/src/inline-completion.helper.ts` for word extraction, first-line extraction, and continuation slicing.
  - Support `code.acceptInlineWord` (`Cmd+ArrowRight` macOS / `Alt+ArrowRight` or `Ctrl+ArrowRight` Win-Linux when ghost active), `code.acceptInlineLine` (`Alt+End` / `End` when ghost active), `code.nextInlineCompletion` (`Alt+]`), `code.prevInlineCompletion` (`Alt+[`), and `Escape` dismiss.
  - Register all 4 actions in `ActionCatalogService` with 0 keymap conflicts across `webstorm-macos`, `webstorm-win-linux`, and `vscode`, and wire handlers in `IdeWorkbenchController`.

## IPC Contracts

| Command | Input | Output |
|---|---|---|
| `ai_inline_completion` | `request: InlineCompletionRequest, configDir?: String` | `InlineCompletionResponse` |
| `ai_cancel_inline_completion` | `requestId: String` | `()` |
| `ai_detect_local_fim_models` | `baseUrl?: String` | `LocalFimModelInfo[]` |

## Test Plan

1. **Rust (`crates/dc-ai/src/inline_completion.rs`):**
   - FIM prompt templates (Qwen, StarCoder, DeepSeek, CodeLlama) and context prefix/suffix truncation.
   - Privacy: sensitive filename blocking (`.env`, `.env.local`, `*.pem`, `*.key`, `id_rsa`), `.dcaiignore` exclusion, and secret redaction (`sk-...`, `ghp_...`, `AKIA...`, `Bearer ...`, PEM blocks).
   - Post-processing: markdown fence stripping, FIM token stripping, suffix overlap deduplication, and single-line (`1`) vs multi-line (`6`) caps.
   - 128-entry LRU cache hit, continuation slicing in 0 ms, and LRU eviction.
   - Local loopback mock TCP HTTP tests for Ollama `/api/generate` (verifying `prompt` + `suffix`), OpenAI `/v1/completions`, Ollama `/api/tags` model discovery, offline graceful empty return, and immediate per-buffer cancellation.
2. **Frontend (Vitest — `apps/ide/src/app/ai-inline-ghost-completion.spec.ts`):**
   - Debounced async trigger and immediate `AbortSignal` + `cancelInlineCompletion` cancellation on new keystrokes (zero stale ghost text).
   - Multi-line ghost-text rendering (`.se-ghost-text`, `.se-ghost-block`, `.se-ghost-hint-chip`) and 0 ms continuation slicing.
   - Partial accept (`acceptInlineWord`, `acceptInlineLine`), full accept (`Tab` priority below popup & snippet), candidate cycling (`Alt+]` / `Alt+[`), and `Escape` dismiss.
   - Honest desktop behavior: zero hardcoded demo strings when no provider/model responds.
   - `TauriAiBackend` IPC contract tests for `ai_inline_completion`, `ai_cancel_inline_completion`, `ai_detect_local_fim_models`, and 0 ActionCatalog keymap conflicts across all 3 presets.
3. **Full Gate:** `pnpm format && cargo fmt --all && pnpm check`.
