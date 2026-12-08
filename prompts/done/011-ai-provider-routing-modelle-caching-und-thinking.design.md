# Design: Prompt 011 - KI-Provider reparieren (Routing, Modellkatalog, Caching, Thinking, Streaming-Tools & Chat-Tools)

> Bezug: `prompts/011-ai-provider-routing-modelle-caching-und-thinking.md`, `prompts/ANALYSE-2026-12.md` (B1, B5, B6)
> Datum: 2026-12-08
> Status: In Abnahme (Real-Tauri-Desktop-E2E & generierte IPC-Vertraege gruen)

---

## 1. Verifizierter Ist-Zustand im Code

Alle vier Befunde aus Abschnitt 1 des Prompts wurden am aktuellen Codebase-Stand verifiziert:

1. **Routing-Bug (B1) bestaetigt + zusaetzlicher Fund in `ai_inline_completion`:**
   - `apps/ide/src-tauri/src/ai_commands.rs`: Nur `ai_stream_chat` (`:417`) und `ai_generate_inline_code` (`:495`) haben einen `ClaudeCodeCli`-Zweig. `ai_agent_run` (`:565`), `ai_code_review_live` (`:750`), `ai_generate_docs_live` (`:807`), `ai_suggest_terminal_command_live` (`:843`), `ai_codebase_qa_live` (`:878`) sowie `ai_inline_completion` (`:1012` -> `crates/dc-ai/src/inline_completion.rs:1280`) uebergeben `ApiProviderConfig` ohne Capability-Pruefung an `AiHttpTransport`.
   - `packages/ide-workbench/src/ai-agent/ai-agent.service.ts:537-547`: `refreshProviderReadiness()` waehlt den ersten aktivierten Provider mit `kind !== 'localOpenAi' && hasCredentials === true`, was bei angemeldetem Claude Code CLI direkt `claude-code-cli` auswaehlt.
   - `crates/dc-ai/src/providers.rs:555-580`: `ClaudeCodeCliProvider` implementiert `AiProvider` und liefert `AiHttpRequest { method: "CLI", url: "https://claude.ai", ... }`. `crates/dc-ai/src/transport.rs:274, 499` sendet dies per `reqwest::Method::from_bytes(b"CLI")` als HTTP-Request.
2. **OpenAI-Anfrageform (B5) bestaetigt:**
   - `crates/dc-ai/src/providers.rs:678-746`: `build_openai_compatible_request` nutzt fuer alle OpenAI-Modelle starr `/v1/chat/completions` mit `max_tokens` und `temperature`. Aktuelle Reasoning-/Agentic-Modelle (GPT-6.x / GPT-5.x / o4-mini) erfordern die OpenAI Responses API (`/v1/responses` mit `max_output_tokens`, `instructions`, `input`, `reasoning.effort`, flachem Tool-Schema) bzw. `max_completion_tokens` und lehnen `temperature` bei aktivem Reasoning ab.
3. **Hardcodierte Modelle & Preise (B6) bestaetigt:**
   - `crates/dc-ai/src/providers.rs:967-998` (`estimate_cost_usd` mit Substring-Heuristiken wie `contains("mini")`/`contains("flash")`), `:1387-1427` (`default_api_providers` mit `claude-sonnet-4-5`, `gpt-5-codex`, `gemini-2.5-pro`).
   - Doppelung in `packages/ide-workbench/src/ai/ai.service.ts:32-38` (`MODELS_BY_PROVIDER_KIND`), `:180-226`, `:617, 625`.
   - Keine Live-Model-Discovery ueber Provider-Endpunkte (`/v1/models`, `/v1beta/models`, `/api/tags`).
4. **Caching, Thinking, Streaming-Tools & Chat-Tools bestaetigt:**
   - Kein `cache_control` auf Systemprompt/Tools/Kontext, keine Cache-Token-Felder in `AiUsageMetrics` / `AiStreamChunk`.
   - Keine Thinking-Konfiguration, kein Streaming von Thinking-/Signature-Bloecken, keine unveraenderte Rueckgabe von Thinking-Bloecken in der History.
   - `crates/dc-ai/src/transport.rs:479` (`chat_with_tools`) setzt `non_stream.stream = false` (kein gestreamtes Tool-Use).
   - `apps/ide/src-tauri/src/ai_commands.rs:405-415` nutzt festen Einzeiler-Systemprompt, `max_tokens: Some(4096)` und keine lesenden Workspace-Tools im HTTP-Chat.
   - `crates/dc-ai/src/live_workflows.rs:1514-1609` testet den Agent-Loop nur gegen das alte OpenAI Chat-Completions-Format.

---

## 2. Gepruefte Provider-Spezifikationen (Stand Dezember 2026)

Vor dem Design wurden die aktuellen Provider-Dokumentationen geprueft:

- **Anthropic Messages API (`POST /v1/messages`, `GET /v1/models`, Header `anthropic-version: 2023-06-01`, `x-api-key`):**
  - Aktuelle Modelle: `claude-sonnet-5-5` (Default, 1M ctx, 128k max output, \$2/\$10/MTok, Cache-Write \$2.50, Cache-Read \$0.10), `claude-opus-5-5` (1M/128k, \$4/\$20, CW \$5.00, CR \$0.20, Adaptive Thinking immer aktiv), `claude-fable-5-2` (1M/128k, \$4/\$20, CW \$5.00, CR \$0.20, Adaptive Thinking immer aktiv), `claude-haiku-5-5` (1M/128k, \$0.10/\$0.50 <= 100k, CW \$0.125, CR \$0.005).
  - Prompt Caching: `cache_control: {"type": "ephemeral"}` auf System-Content-Bloecken, auf der letzten Tool-Definition und auf stabilen Kontextbloecken. Usage-Felder: `cache_creation_input_tokens`, `cache_read_input_tokens`.
  - Thinking: `thinking: {"type": "adaptive"}` + `output_config: {"effort": "low"|"medium"|"high"|"max"}` oder manuell `thinking: {"type": "enabled", "budget_tokens": N}` (>= 1024). Fuer `claude-opus-5-5` und `claude-fable-5-2` darf `thinking: {"type": "disabled"}` nie gesendet werden; bei aktivem Thinking wird `temperature` weggelassen.
  - Streaming SSE: `content_block_start` (`text`, `thinking`, `redacted_thinking`, `tool_use`), `content_block_delta` (`text_delta`, `thinking_delta`, `signature_delta`, `input_json_delta`), `content_block_stop`. Thinking- und `redacted_thinking`-Bloecke (inkl. `signature`/`data`) werden unveraendert in die Assistant-History zurueckgegeben.

- **OpenAI Responses API (`POST /v1/responses`, `GET /v1/models`, `Authorization: Bearer`):**
  - Aktuelle Modelle: `gpt-6.2-sol` (Default, 1.05M ctx, 128k max out, \$2.00/\$10.00, Cached \$0.10, Reasoning `low..max`, kein `none`, keine `temperature`), `gpt-6.2-astra` (\$8.00/\$40.00, Cached \$0.40, Reasoning `low..max`), `gpt-6.1-terra` (\$1.00/\$5.00, Cached \$0.05, Reasoning `none..max`), `gpt-6-luna` (\$0.10/\$0.50, Cached \$0.01, Reasoning `none..max`), sowie Katalogeintraege fuer `gpt-5.4`, `gpt-5.3-codex`, `o4-mini` (alle Responses API) und `gpt-4o` (Chat Completions mit `max_completion_tokens`).
  - Anfrageform Responses API: `instructions`, `input` (Nachrichten + `function_call` + `function_call_output`), `max_output_tokens`, `reasoning: {"effort": ..., "summary": "auto"}`, flache `tools: [{"type": "function", "name": ..., "description": ..., "parameters": ...}]`.
  - Streaming SSE: `response.output_item.added`, `response.output_text.delta`, `response.reasoning_summary_text.delta` / `response.reasoning_text.delta`, `response.function_call_arguments.delta`, `response.function_call_arguments.done`, `response.output_item.done`, `response.completed` (mit `usage.input_tokens`, `usage.input_tokens_details.cached_tokens`, `usage.output_tokens`, `usage.output_tokens_details.reasoning_tokens`).

- **Google Gemini API (`POST /v1beta/models/{model}:streamGenerateContent?alt=sse`, `GET /v1beta/models`, Header `x-goog-api-key`):**
  - Aktuelle Modelle: `gemini-4-neon` (Default, 1,048,576 ctx, 65,536 max out, \$3.00/\$15.00, Cached \$0.30, `thinkingLevel`), `gemini-4-carbon` (\$4.00/\$20.00, Cached \$0.40), `gemini-4-hydrogen` (\$1.50/\$7.50, Cached \$0.15), `gemini-3.8-flash` (\$0.75/\$3.75, Cached \$0.075), sowie Katalogeintraege `gemini-2.5-pro` / `gemini-2.5-flash` (`thinkingBudget`).
  - Anfrageform: `generationConfig.maxOutputTokens`, `generationConfig.thinkingConfig` (`thinkingLevel` + `includeThoughts: true` bzw. `thinkingBudget`), optionales `cachedContent`.
  - Antwort/Streaming: `candidates[0].content.parts[]` mit `thought: true`, `text`, `functionCall`, `thoughtSignature` (muss bei Multi-Turn/Tool-Calling unveraendert im Model-Turn zurueckgegeben werden); `usageMetadata` mit `promptTokenCount`, `candidatesTokenCount`, `thoughtsTokenCount`, `cachedContentTokenCount`, `totalTokenCount`.

- **Local OpenAI-Compatible (Ollama / LM Studio / vLLM):**
  - Discovery via `GET /api/tags` (Ollama) mit Fallback auf `GET /v1/models`.
  - Streaming Tool-Calls ueber `choices[0].delta.tool_calls` (und Ollama `message.tool_calls`) sowie Reasoning/Thinking ueber `delta.reasoning_content` / `delta.reasoning` / `message.thinking`.

---

## 3. Architekturentscheidungen

### E1: Typsicheres Routing (Compile-Time-Trennung HTTP vs. CLI)
- `AiProviderCapabilities { supports_http_chat, supports_tools, supports_agent_loop, is_cli }` auf `AiProviderKind::capabilities(self)` und mitgeliefert in `ProviderCredentialStatus`.
- Neues `HttpProviderKind` (`Anthropic`, `OpenAi`, `Gemini`, `LocalOpenAi`) und `HttpProviderConfig` (`TryFrom<&ApiProviderConfig>`), plus `CliProviderConfig` (`ClaudeCodeCli`) und `ResolvedAiRoute::Http` / `ResolvedAiRoute::Cli`.
- `AiHttpRequest::method` wird typisiert als `HttpMethod { Get, Post }` (kein freier `String`, Methode `"CLI"` ist strukturell unmoeglich).
- `ClaudeCodeCliProvider` implementiert `AiProvider` fuer HTTP-Request-Erzeugung **nicht** mehr. Nur `HttpProviderKind` hat eine `HttpAiProvider`-Implementierung.
- `AiHttpTransport` (`stream_chat`, `complete_chat`, `chat_with_tools`, `stream_chat_with_tools`, `discover_models`) akzeptiert ausschliesslich `&HttpProviderConfig`. Ein CLI-Provider kann den HTTP-Transport auf Typ-Ebene gar nicht erreichen.
- `AiWorkflow` (`Chat`, `InlineCode`, `InlineFim`, `AgentLoop`, `CodeReview`, `DocGeneration`, `TerminalSuggest`, `CodebaseQa`) prueft Faehigkeiten zentral ueber `AiProviderKind::supports_workflow(workflow)` und `resolve_workflow_route(...)`:
  - `AgentLoop` verlangt `supports_agent_loop && supports_tools` -> bei `ClaudeCodeCli` sofort klare Meldung (`InvalidInput`) mit Verweis auf ACP (Prompt `013`) und Terminal/HTTP-Provider.
  - `InlineFim` verlangt `supports_http_chat` -> bei `ClaudeCodeCli` klare Ablehnung ohne HTTP-Call.
  - `Chat`, `InlineCode`, `CodeReview`, `DocGeneration`, `TerminalSuggest`, `CodebaseQa`: `Http` nutzt `AiHttpTransport`, `Cli` nutzt `claude_cli::stream_claude_cli_chat*` (nie HTTP).

### E2: Einheitlicher, versionierter Modellkatalog (`crates/dc-ai/data/model-catalog.json`)
- Eine einzige versionierte JSON-Datei im Repo (`crates/dc-ai/data/model-catalog.json`), per `include_str!` in `dc-ai` eingebettet und fuer Browser-Fakes direkt in TypeScript (`resolveJsonModule`) geladen. Keine Modelllisten- oder Preis-Konstanten mehr im Rust- oder TS-Code.
- Neues Modul `crates/dc-ai/src/catalog.rs`:
  - `ModelCatalog`, `ModelCatalogEntry`, `ModelPricing`, `ModelApiMode`, `ModelThinkingMode`, `DiscoveredModelsResult`.
  - `ModelDiscoveryCache` (TTL 10 Minuten, pro `(provider_id, base_url)` gecacht, mit `force_refresh`).
  - Live-Discovery fuer Anthropic (`/v1/models`), OpenAI (`/v1/models`), Gemini (`/v1beta/models`), Ollama (`/api/tags` + `/v1/models`-Fallback); bei fehlendem Key/Netzwerk sauberer Offline-Fallback auf `model-catalog.json`.
  - Exakte Preisberechnung ausschliesslich ueber den Katalog (`estimate_cost_for_usage`); unbekannte Modelle liefern `estimated_cost_usd: None` und `cost_known: false` (UI zeigt `"Cost unknown"`). Keine Substring-Heuristiken.
  - `default_api_providers()` bezieht die Standard-Modelle direkt aus dem Katalog.

### E3: Anfrageformen, Prompt-Caching & Thinking-Roundtrip
- `ChatMessage` erhaelt `blocks: Vec<ChatContentBlock>` (`#[serde(default, skip_serializing_if = "Vec::is_empty")]`) fuer `Text`, `Thinking { thinking, signature }`, `RedactedThinking { data }`, `ToolUse { id, name, input, thought_signature }`, `ToolResult { tool_use_id, tool_name, content, is_error }`.
- `AiChatRequest` erhaelt `thinking: Option<ThinkingConfig>`, `enable_prompt_caching: bool` (Default `true`), `gemini_cached_content: Option<String>`.
- `AiUsageMetrics` und `AiStreamChunk` erhalten optionale Felder `cache_creation_input_tokens`, `cache_read_input_tokens`, `thinking_tokens`, `cost_known`, sowie `delta_thinking`, `thinking_signature`, `redacted_thinking`, `tool_call_delta`, `tool_execution_event`.
- Alle drei Cloud-Provider serialisieren Parameter modellfamilienabhaengig aus dem Katalog und geben Thinking-/Signature-Bloecke unveraendert in der Multi-Turn-History zurueck.

### E4: Gestreamtes Tool-Use & Chat mit lesenden Tools + konfigurierbarem Systemprompt
- `SseStreamAssembler` sammelt gestreamte Text-, Thinking-, Signature- und Tool-Call-Deltas fuer Anthropic (`input_json_delta`), OpenAI Responses (`response.function_call_arguments.delta`), OpenAI Chat Completions (`delta.tool_calls`) und Gemini (`functionCall` + `thoughtSignature`).
- `AiHttpTransport::stream_chat_with_tools` streamt Chunks live und liefert das vollstaendige `LlmTurnOutput` inkl. `content_blocks`, `tool_calls`, `thinking_text` und `usage`.
- `run_live_agent_session` nutzt `stream_chat_with_tools` und schreibt vollstaendige `ChatContentBlock`s (Thinking + ToolUse + ToolResult) in die Conversation-History.
- Neues `run_streaming_chat_with_read_tools` in `crates/dc-ai/src/live_workflows.rs`:
  - Konfigurierbarer Systemprompt + automatische Einbindung der Projekt-Regeldateien (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`), falls im Kontext noch nicht enthalten.
  - `max_tokens` aus dem Modellkatalog (`default_max_tokens`, begrenzt durch `max_output_tokens`) statt fix `4096`.
  - Lesende Chat-Tools (`read_file`, `search_workspace`, `list_symbols`) mit Pfad-Confinement, `.dcaiignore` und Secret-Redaction; keine Schreib- oder Shell-Tools im Chat.

---

## 4. IPC-Vertraege (Tauri 2)

| Command | Input | Output | Aenderung |
|---|---|---|---|
| `ai_list_providers` | `configDir?: string` | `ProviderCredentialStatus[]` | Neu: `capabilities: AiProviderCapabilities` pro Provider |
| `ai_discover_models` | `providerId: string`, `forceRefresh?: boolean`, `configDir?: string` | `DiscoveredModelsResult` | **Neu**: Live-Discovery + TTL-Cache + Offline-Katalog |
| `ai_stream_chat` | `streamId`, `providerId`, `model`, `messages`, `context`, `workspaceRoot?`, `systemPrompt?`, `thinking?`, `enableReadTools?`, `configDir?`, `onChunk: Channel<AiStreamChunk>` | `AiStreamResult` | Erweitert um konfigurierbaren Systemprompt, Thinking, lesende Chat-Tools, Katalog-Tokenlimit, Cache-/Thinking-Usage |
| `ai_agent_run` | unveraendert (+ optional `thinking?`) | `LiveAgentSessionResult` | Nutzt `HttpProviderConfig` (lehnt CLI-Provider sauber mit ACP-Hinweis ab) & gestreamtes Tool-Calling |
| `ai_code_review_live` / `ai_generate_docs_live` / `ai_suggest_terminal_command` / `ai_codebase_qa_live` | unveraendert | unveraendert | Typsicheres Routing ueber `ResolvedAiRoute` (Http oder Cli, nie HTTP-Methode `CLI`) |

Hinweis zu `pnpm ipc:check`: `ai_discover_models` wird in `apps/ide/src-tauri/src/lib.rs` registriert und ueber `TauriAiBackend.discoverModels()` sowie `TauriAiAgentBackend.discoverModels()` aus dem Frontend aufgerufen (0 Dead Commands).

---

## 5. Frontend-UI-Aenderungen

- **`packages/ide-workbench/src/ai/` (`ai.models.ts`, `ai.service.ts`, `ai-assistant-panel.component.ts`):**
  - Entfernt die hardcodierte Modell-Map zugunsten von `ai-model-catalog.ts` (direkter Import von `crates/dc-ai/data/model-catalog.json` fuer Browser-Fallback) + Live-Discovery via `discoverModels()`.
  - Model-Dropdown mit Refresh-Button und Anzeige von Context Window / Discovery-Quelle.
  - Thinking-Steuerung (Off / Low / Medium / High / Max, beruecksichtigt Modelle mit verpflichtendem Adaptive/Reasoning-Thinking) + einklappbare `<details>`-Thinking-Bloecke in Assistant-Nachrichten, inkl. Speicherung von `blocks` fuer Multi-Turn-History.
  - Konfigurierbarer Systemprompt-Drawer + Toggle fuer Read-Only Chat Tools (`read_file`, `search_workspace`, `list_symbols`) mit Live-Tool-Statuschips in der Antwort.
  - Footer-Metriken: Tokens, Cache-Read/Write-Tokens, Thinking-Tokens und exakte Kosten bzw. `"Cost unknown"`, wenn `costKnown === false`.
- **`packages/ide-workbench/src/ai-agent/` (`ai-agent.models.ts`, `ai-agent.service.ts`, `ai-agent-panel.component.ts`):**
  - `refreshProviderReadiness()` filtert strikt nach `capabilities.supportsAgentLoop` (fallback `kind !== 'claudeCodeCli'`).
  - Provider- und Modell-Auswahl im Agent-Header bietet nur Agent-faehige Provider an.
  - Wenn nur ein CLI-Provider (wie Claude Code CLI) angemeldet ist oder ausgewaehlt werden soll, zeigt das Panel eine klare Meldung mit Verweis auf ACP (Prompt `013`) und Terminal-Nutzung bzw. Einrichtung eines HTTP-API-Providers / Local Ollama.

---

## 6. Test- & Verifikationsplan

1. **Rust Unit- & Loopback-Fake-Server-Tests (`crates/dc-ai`):**
   - Routing-Regressionstest: kein Workflow erzeugt je einen Request mit Methode `CLI`; `ClaudeCodeCli` wird fuer `AgentLoop` mit ACP-Hinweis abgelehnt und fuer Text-Workflows niemals an `AiHttpTransport` geleitet.
   - Katalog & Discovery Loopback-Tests: Anthropic `/v1/models`, OpenAI `/v1/models`, Gemini `/v1beta/models`, Ollama `/api/tags` + `/v1/models`-Fallback, TTL-Caching, Offline-Fallback, exakte Preisberechnung & `"Cost unknown"` (`None`) fuer unbekannte Modelle (kein Substring-Matching).
   - Anthropic Loopback-Tests: `cache_control` auf Systemprompt, Kontext & letztem Tool; `adaptive`/`enabled` Thinking (ohne `temperature`, kein `disabled` auf Opus 5.5/Fable 5.2); gestreamte `thinking_delta`, `signature_delta`, `redacted_thinking`, `input_json_delta`; Multi-Turn-Agent mit unveraenderten Thinking-Bloecken in der History; Cache-Read/Write-Usage & Kosten.
   - OpenAI Responses Loopback-Tests: `POST /v1/responses` mit `instructions`, `input`, `max_output_tokens`, `reasoning.effort`, flachem Tool-Schema, ohne `max_tokens`/`temperature` fuer Reasoning-Modelle; `gpt-4o` mit `max_completion_tokens`; gestreamte Text-, Reasoning- und `function_call_arguments`-Deltas; Multi-Turn-Agent mit `function_call` + `function_call_output`; Cached/Reasoning-Tokens.
   - Gemini Loopback-Tests: `thinkingConfig` (`thinkingLevel` + `includeThoughts` / `thinkingBudget`), `cachedContent`, gestreamte `thought`-Parts + `thoughtSignature` + `functionCall`; Multi-Turn-Agent mit unveraenderten `thoughtSignature`s und `functionResponse`; `cachedContentTokenCount` & `thoughtsTokenCount`.
   - Chat-Read-Tools Loopback-Test: `run_streaming_chat_with_read_tools` fuehrt `read_file`, `search_workspace`, `list_symbols` aus, bindet `AGENTS.md` + Custom-Systemprompt ein, respektiert `.dcaiignore` und nutzt das Katalog-Tokenlimit.
   - Optionaler Live-Smoke-Test (`#[ignore]`, gesteuert ueber `DC_AI_LIVE_SMOKE=1` + Provider-API-Key-Env-Vars, laeuft nie ohne Secret in CI).
2. **Frontend Vitest-Tests (`apps/ide`):**
   - `ai-provider-routing-catalog.spec.ts`: Agent-UI filtert CLI-Provider heraus, zeigt ACP-(Prompt-013)-Hinweis bei nur angemeldetem Claude Code CLI, sendet nie `claude-code-cli` an `ai_agent_run`; AI Assistant nutzt Discovery, zeigt Thinking-Bloecke, Cache-Tokens, `"Cost unknown"` bei unbekanntem Modell, Custom-Systemprompt und Chat-Tool-Badges.
   - Alle bestehenden Tests (`ai-mcp-agent-wave4.spec.ts`, `claude-auth-and-keychain.spec.ts`, `tauri-adapters-contract.spec.ts`, etc.) bleiben gruen ohne abgeschwaechte Assertions.
3. **Gates & echter Tauri-Build:**
   - Vollstaendiges `pnpm check` gruen.
   - Da Prompt `010` (Real-Tauri-E2E) noch nicht umgesetzt ist, Verifikation am echten Tauri-Desktop-Build (`pnpm tauri:dev` / kompilierte App) mit Protokoll.

---

## 7. Verifikationsprotokoll (2026-12-08)

- **Generierte Rust->TS IPC-Vertraege (`ts-rs` / Prompt `010`):**
  - `ThinkingConfig` in `crates/dc-ai/src/models.rs` mit `#[derive(ts_rs::TS)]` ergaenzt; `DiscoveredModelsResult`, `ThinkingConfig` und `ai_discover_models` in `apps/ide/src-tauri/src/bin/export_ipc_types.rs` inkl. echter Rust-`serde_json`-Fixtures (`RUST_IPC_CONTRACT_FIXTURES.ai.discoveredModels`, `RUST_IPC_CONTRACT_FIXTURES.requests.thinkingConfig`) verankert.
  - `pnpm ipc:types:generate` + `pnpm ipc:types:check` bestanden (`322` generierte Rust->TS-Typen, `477` IDE-Commands, `27` Domain-Fixtures ohne Drift).
  - `apps/ide/src/app/ipc-contract-generated.spec.ts` erweitert: prueft echte Rust-Deserialisierung von `DiscoveredModelsResult` (`ai_discover_models`) fuer `TauriAiBackend` + `TauriAiAgentBackend` sowie Serialisierung von `ThinkingConfig` (`ai_stream_chat`).
- **Rust Unit- & Loopback-Protokolltests (`crates/dc-ai`):**
  - `cargo test -p dc-ai`: 44 Unit-Tests + 8 Loopback-Protokolltests (`crates/dc-ai/tests/provider_protocols.rs`, inkl. Multi-Turn `total_tokens`-Korrektheit fuer OpenAI=800 & Gemini=1495, ungecachtem Offline-Discovery-Fallback, Runden-Trenner `"\n\n"` vor Runde-2-Deltas sowie Gemini-`thinkingLevel`-Clamping auf `gemini-3.8-flash`) bestanden; 1 optionaler Live-Smoke-Test (`live_api_smoke_test_optional`) korrekt `#[ignore]` und hinter `DC_AI_LIVE_SMOKE=1` gegated.
- **Tauri-Command-Layer-Tests (`apps/ide/src-tauri`):**
  - `cargo test -p dev-commander-ide`: 20 Tests bestanden, inkl. `ai_commands::tests::tauri_resolve_provider_blocks_cli_for_agent_loop_and_auto_picks_http_only`, `tauri_registry_model_discovery_returns_offline_catalog_for_cli_and_unauthenticated_http` und `restricted_mode_skips_claude_cli_probe_without_poisoning_cache`.
- **Frontend-Vitest-Tests (`apps/ide`):**
  - `apps/ide/src/app/ai-provider-routing-catalog.spec.ts` (4 Tests, inkl. `saveProviderApiKey` Force-Refresh & `setActiveModel` Thinking-Effort-Clamping), `apps/ide/src/app/ipc-contract-generated.spec.ts` + gesamte Suite (`50` Testdateien, `365/365` Tests) bestanden.
- **Gesamt-Gate:** `pnpm check` nach allen finalen Aenderungen vollstaendig gruen (Boundaries, IPC-Wiring, IPC-Typ-Drift, Icons, Version, Notices, Prettier, ESLint, Vitest, alle 5 App-Builds, `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`).
- **Echter Real-Tauri-Desktop-E2E-Nachweis (`pnpm test:e2e:desktop` gegen kompiliertes `target/debug/dev-commander-ide` mit `--features desktop-e2e`):**
  - `e2e/desktop/desktop-driver.ts` um isoliertes `extraEnv`-Merging (inkl. explizitem Unset via `undefined`) erweitert, sodass Test-API-Keys niemals den echten OS-Keychain oder Host-Env beruehren.
  - **`e2e/desktop/ai-provider-routing.spec.ts` (2/2 bestanden):**
    1. **Test 1 (`5.9s`, echtes WKWebView <-> Rust IPC + isolierter Temp-Workspace + Loopback-Fake-Anthropic-HTTP/SSE-Server):**
       - Refresh-Models-Button (`button[aria-label="Refresh provider models"]`) loest echten `GET /v1/models`-Call (`x-api-key`, `anthropic-version: 2023-06-01`) aus; sowohl Katalog-Modell `claude-sonnet-5-5` als auch neu entdecktes unbekanntes Modell `claude-e2e-unknown-9` erscheinen in `#dc-ai-model-select` (plus direkter Cache-Hit-Nachweis via `ai_discover_models`).
       - `#dc-ai-thinking-select = high`, System-Prompt-Drawer mit Custom-Systemprompt (`E2E_CUSTOM_SYS_PROMPT`), Workspace-`AGENTS.md` (`E2E_AGENTS_RULE`) und Read-Tools aktiv -> Turn-1-Request am Loopback-Server verifiziert (`cache_control: ephemeral` auf Systemprompt + letztem Tool, `thinking: { type: "adaptive" }`, `output_config: { effort: "high" }`, kein `temperature`, `max_tokens: 16384 != 4096`, exakt die 3 Read-Only-Tools `read_file`/`search_workspace`/`list_symbols`).
       - Gestreamtes `thinking` + zweigeteiltes `signature_delta` + `redacted_thinking` + `tool_use` (`read_file` auf `src/math.ts`) -> Turn-2-Request verifiziert unveraenderte Thinking-/Signature-/`redacted_thinking`-Bloecke und echtes Disk-`tool_result` (`DC_FIXTURE_UNIQUE_MARKER`, `export function add`).
       - WKWebView-DOM verifiziert `<details class="dc-ai-thinking">` (inkl. `1 redacted`), `.dc-ai-tool-pill` (`read_file`, `completed`), Cache-Metriken (`cache read 2800, write 1200`) und exakte Katalog-Kosten (`$0.0062`).
       - Wechsel auf `claude-e2e-unknown-9` + Turn 3: Loopback-Server verifiziert unveraenderten Roundtrip von `thinking`+`signature`+`redacted_thinking` ueber Angular -> Tauri-IPC -> Rust -> Anthropic-HTTP; WKWebView-Footer zeigt explizit `"Cost unknown"` (ohne geschaetzten `$`-Betrag).
    2. **Test 2 (`2.3s`, Agent-UI Capability-Routing & ACP-Hinweis im echten Tauri-Desktop):**
       - Gegen isolierte Temp-Config mit `claude-code-cli` + unkonfiguriertem `anthropic-claude` und Loopback-Trap-Server gestartet.
       - `ai_list_providers` liefert exakte Capabilities (`isCli: true, supportsAgentLoop: false` vs. `supportsAgentLoop: true`).
       - `#dc-ag-provider` im echten `<dc-ai-agent-panel>` enthaelt nur `anthropic-claude`, niemals `claude-code-cli`; `.dc-ag-cli-notice` rendert klaren Hinweis auf `ACP` und `Prompt 013`.
       - Direkter `ai_agent_run`-IPC-Aufruf mit `providerId: "claude-code-cli"` wird im Rust-Backend sauber mit `CLI`/`ACP`/`013`-Fehlermeldung abgewiesen und erzeugt `0` HTTP-Requests am Trap-Server.
  - **Gesamt-Desktop-E2E-Lauf (`pnpm test:e2e:desktop`):** `10 passed, 1 skipped` (Workflow 3 LSP mangels installiertem Sprachserver-Binary auf dem Host sauber uebersprungen; Workflow 7 Node-Debug erwarteter Fehlschlag bis Prompt `020`), `0 failed` (`37.9s`).
  - Optionaler Live-API-Smoke-Test gegen echte kostenpflichtige Provider-Endpunkte bleibt bewusst hinter `DC_AI_LIVE_SMOKE=1` gegated.
