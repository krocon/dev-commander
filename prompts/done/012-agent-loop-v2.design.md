# Design-Dokument: Prompt 012 - Agent-Loop v2

> **Prompt:** `prompts/012-agent-loop-v2.md`
> **Abhaengigkeiten:** `prompts/done/009-ehrliche-desktop-ui-und-security-haertung.md` (Erledigt), `prompts/done/011-ai-provider-routing-modelle-caching-und-thinking.md` (Erledigt)
> **Betroffene Bereiche:** `crates/dc-ai`, `apps/ide/src-tauri`, `packages/ide-workbench/src/ai-agent`, `apps/ide/src/app/core/backend`, `e2e/desktop`

---

## 1. Ist-Abgleich im Code (Stand vor Umsetzung)

Die direkte Verifikation im Code zeigt, welche Befunde aus Prompt `012` bereits durch Prompt `009` und `011` teilweise behoben wurden und welche Kernluecken noch offen sind:

| Bereich | Befund aus Prompt 012 | Verifizierter Ist-Zustand im Code |
|---|---|---|
| Turn-Limit & Streaming | Max. 8 Turns, `max_tokens` 4096, nicht gestreamt | `crates/dc-ai/src/live_workflows.rs:35` hat weiter hartes `MAX_AGENT_TURNS = 8`. `011` hat zwar `catalog_max_tokens` und `stream_chat_with_tools` angeschlossen (`live_workflows.rs:187, 256`), leitet aber NUR `delta_text` an `AgentEvent::MessageDelta` weiter; `delta_thinking`, `tool_call_delta` und Live-Usage/Budget werden im Agent-Loop verworfen (`live_workflows.rs:263-270`). |
| Protokolltreue History | Tool-Results als Klartext-User-Nachricht; Tool-Calls fallen raus | `011` hat `blocks: Vec<ChatContentBlock>` an `ChatMessage` ergaenzt (`models.rs:829`), aber `live_workflows.rs:679-689` fuellt weiterhin Klartext `"Tool execution results (turn ...)"` in `ChatMessage.content` (statt leerem `content` + reinen `ToolResult`-Bloecken), prueft keine strikte 1:1 ID-Paarung bei synthetischen/fehlenden Bloecken und hat noch keinen protokolltreuen Verifikations-Test ueber mehrstufige Agent-Turns fuer Anthropic, OpenAI (Responses + Chat Completions) und Gemini. |
| Parallele vs. serielle Tools | Nicht vorhanden | `live_workflows.rs:373` fuehrt alle `turn_output.tool_calls` strikt sequenziell in einer `for`-Schleife aus. |
| Budget & Kontext-Compaction | Kein Budget-Pause/Continue, keine Compaction | Nur Token-Schaetzung ohne Kosten-/Laufzeit-Budget-Gate (`BudgetExceeded` + Nutzer-Nachfrage). Keine Kontextfenster-Ueberwachung oder Compaction aelterer Tool-Results bei Erhalt cachebarer Praefixe. |
| Werkzeuge | 5 einfache Tools, `propose_edit` mit Volltext | `builtin_agent_tool_specs` (`live_workflows.rs:1824-1885`) bietet nur `read_file` (ohne Zeilenbereich im Agent-Spec), `search_workspace`, `list_files`, `propose_edit` (ganzer Dateiinhalt), `run_command` (nur Vordergrund, mit rohem `Command::new`-Fallback in `live_workflows.rs:2124-2147`). Es fehlen `edit_file` (exakter String-Ersatz / `replace_all`), `write_file`, `grep` (Regex + Globs), `glob`, IDE-Tools (`get_diagnostics`, `find_references`, `go_to_definition`, `rename_symbol`, `run_tests`, `git_diff`, `git_status`), Hintergrund-`run_command` (`background: true` + `get_command_output`/`stop_command`) und Subagenten-`task`. |
| Plan-Modus | 3 feste Schritte | `live_workflows.rs:119-141` erzeugt weiter 3 hartcodierte `AgentPlanStep`s (`Inspect`, `Propose`, `Verify`). Kein Read-Only-Plan-Modus mit Plan-Einreichung, Pause zur Nutzer-Freigabe/Ueberarbeitung und kontrolliertem Uebergang in Schreibrechte. |
| Freigaben & Diff-Queue | Freigabestufen aus 009 vorhanden | `AgentApprovalPolicy` (`ask`/`allowlist`/`auto`) und Review-Queue (`AiChangeSet`, `apply_change_set`) existieren, aber `ToolCallRequested` zeigt kein konkretes Kommando bzw. keinen konkreten Unified-Diff als `approval_preview`. |
| Regeldateien | Nicht im Agent-Systemprompt | `live_workflows.rs:167-176` baut den Systemprompt ohne `AGENTS.md`/`CLAUDE.md`/`GEMINI.md` (weder Root noch Elternordner bearbeiteter Dateien). |
| Persistenz & Checkpoints | Nur im Arbeitsspeicher | `AgentSessionEngine.checkpoints` ist ein `BTreeMap` im RAM (`agent.rs:1051`); `ai_commands.rs:50` haelt `agent_engines` im RAM. Nach Neustart gehen Sitzungen, Transkripte, Kosten und Checkpoints verloren. Kein Rollback pro Nachricht. |
| Frontend (`ai-agent`) | Grund-Panel vorhanden | `AiAgentPanelComponent` zeigt Plan-Steps, Tool-Trace, Diff-Review-Queue, Code-Review, Q&A und Sandbox-Badge. Es fehlen: Plan-Modus-Umschalter + Plan-Approval-UI, Live-Streaming-Transkript (Text, Thinking, Tool-Argumente, Subagenten), Live-Budget (Tokens/Kosten/Laufzeit) + Budget-Exceeded-Fortsetzung, Sitzungsverlauf (Laden/Fortsetzen/Loeschen), konkreter Diff/Command in Approval-Banner, Rollback pro Nachricht. |

---

## 2. Architektur fuer Agent-Loop v2

Um God-Files zu vermeiden und `crates/dc-ai` strikt Tauri-frei zu halten, wird Agent-Loop v2 modular aufgebaut:

```text
crates/dc-ai/src/
  agent.rs           - Kern-DTOs (AgentApprovalPolicy, AgentToolKind, AgentEvent, AiChangeSet,
                       AgentCheckpoint, AgentSessionEngine mit persistenter Checkpoint-Ablage)
  agent_session.rs   - NEU: Persistente Sitzungen (PersistedAgentSession, AgentSessionSummary,
                       AgentTranscriptEntry, AgentBudgetConfig, AgentBudgetStatus, AgentMode,
                       AgentPlanState, AgentSessionStore unter app_config_dir()/agent-sessions)
  agent_tools.rs     - NEU: Tauri-freies AgentToolHost-Trait (IDE-Tools LSP/Test/Git),
                       edit_file / write_file / grep / glob / read_file (Line-Range),
                       run_command (ausschliesslich via Sandbox inkl. Background-Jobs),
                       get_command_output, stop_command, MCP-Tools, Regel-Sammler
                       (Root + Elternordner bearbeiteter Dateien, stabil sortiert)
  agent_loop.rs      - NEU: Streaming-Agent-Loop v2, protokolltreue History-Konstruktion,
                       parallele Read- / serielle Write-Ausfuehrung, Budget-Controller mit
                       async Pause/Extend, Kontext-Compaction, Plan-Modus-Zustandsautomat,
                       Subagenten-`task`-Tool mit isoliertem Kontext & Tiefen-/Budget-Limit
  sandbox.rs         - ERWEITERT: SandboxedBackgroundJob & BackgroundJobManager fuer
                       Hintergrund-Kommandos strikt innerhalb der OS-Sandbox (macOS Seatbelt,
                       Linux bwrap/Landlock, Windows Job Object + Restricted Token) + Kill-All
  live_workflows.rs  - Delegation von run_live_agent_session an agent_loop.rs (Rueckwaertskompatibel)

apps/ide/src-tauri/src/
  ai_commands.rs     - IdeAgentToolHost (implementiert AgentToolHost gegen BackendState.lsp,
                       BackendState.editors, dc-test, dc-git), erweiterte Streaming-Commands,
                       Plan-/Budget-Response-Commands, Session-Persistenz- & Rollback-Commands

packages/ide-workbench/src/ai-agent/
  ai-agent.models.ts           - Erweiterte DTOs & Backend-Contract
  ai-agent.service.ts          - Plan-Modus, Streaming-Transcript/Thinking/Tool-Deltas,
                                 Budget-Gate, Session-Liste/Resume, Rollback pro Nachricht
  ai-agent-panel.component.ts  - Plan-Modus-Toggle, Plan-Approval-Card, Budget-Bar & Extend-Banner,
                                 Streaming-Transcript mit Thinking & Rollback-pro-Nachricht,
                                 Session-Switcher, konkreter Diff/Command im Approval-Banner
```

---

## 3. Protokolltreue History (Anthropic, OpenAI Responses, OpenAI Chat Completions, Gemini)

### 3.1 Interne Darstellung (`Vec<ChatMessage>`)
1. **User-Turn**: `ChatMessage { role: ChatRole::User, content: text, blocks: vec![ChatContentBlock::Text { text }] }`.
2. **Assistant-Turn**: `ChatMessage { role: ChatRole::Assistant, content: assistant_text, blocks }` wobei `blocks` in **exakter Reihenfolge** alle vom Provider gelieferten Bloecke enthaelt:
   - `Thinking { thinking, signature }` (Anthropic `signature`, OpenAI `encrypted_content`, Gemini `thoughtSignature`)
   - `RedactedThinking { data }` (Anthropic)
   - `Text { text }`
   - `ToolUse { id, name, input, thought_signature }` (Gemini `thoughtSignature` pro `functionCall`)
   - Invariante: jeder Eintrag aus `turn_output.tool_calls` ist garantiert als `ChatContentBlock::ToolUse` mit identischer `id` und `name` in `blocks` enthalten.
3. **Tool-Result-Turn**: `ChatMessage { role: ChatRole::User, content: String::new(), blocks: tool_result_blocks }`:
   - `content` bleibt strikt leer (`""`), sodass NIEMALS Klartext-Tool-Ergebnisse als User-Nachricht gesendet werden.
   - `blocks` enthaelt fuer **jeden** `ToolUse` des unmittelbar vorhergehenden Assistant-Turns genau einen `ChatContentBlock::ToolResult { tool_use_id, tool_name, content, is_error }` in derselben Reihenfolge.

### 3.2 Provider-Serialisierung (`providers.rs`)
- **Anthropic (`/v1/messages`)**:
  - `system`: Array aus Text-Bloecken; Basis-Systemprompt + Root-Regeldateien (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`) erhalten `cache_control: {"type": "ephemeral"}`. Scoped-Directory-Regeln folgen als eigener Block dahinter.
  - `tools`: letztes Tool erhaelt `cache_control: {"type": "ephemeral"}`.
  - `messages`: Assistant-Nachricht mit `content: [thinking?, redacted_thinking?, text?, tool_use...]` -> unmittelbar gefolgt von User-Nachricht mit `content: [{ "type": "tool_result", "tool_use_id", "content", "is_error"? }]`.
- **OpenAI Responses API (`/v1/responses`)**:
  - `input`: Assistant `reasoning` (wenn `encrypted_content` vorhanden), `message` (`output_text`), `function_call` (`call_id`, `name`, `arguments`), unmittelbar gefolgt von `function_call_output` (`call_id`, `output`) ohne kuenstliche User-Text-Nachricht.
- **OpenAI Chat Completions & Local Ollama (`/v1/chat/completions`)**:
  - `messages`: Assistant `{ "role": "assistant", "content": text_or_null, "tool_calls": [{ "id", "type": "function", "function": { "name", "arguments" } }] }`, unmittelbar gefolgt von je einer `{ "role": "tool", "tool_call_id", "content" }` Nachricht pro Tool-Call.
- **Gemini (`/v1beta/models/<m>:streamGenerateContent?alt=sse`)**:
  - `contents`: `role: "model"` mit `parts: [{ "thought": true, "text", "thoughtSignature"? }, { "text" }, { "functionCall": { "name", "args" }, "thoughtSignature"? }]`, unmittelbar gefolgt von `role: "user"` mit `parts: [{ "functionResponse": { "name", "response": { "result" | "error": content } } }]` in 1:1-Anzahl und -Reihenfolge.

---

## 4. Budget-Steuerung & Kontext-Compaction

### 4.1 Budget-Steuerung (kein festes 8-Turn-Limit)
- `AgentBudgetConfig`:
  - `max_tokens: u64` (Default `200_000`)
  - `max_cost_usd: Option<f64>` (Default `Some(2.00)`)
  - `max_duration_secs: Option<u64>` (Default `Some(600)`)
  - `context_window_override: Option<u64>` (optional, sonst Modellkatalog)
  - `compaction_trigger_ratio: Option<f64>` (Default `0.75`)
- Nach jedem Turn wird `AgentBudgetStatus` berechnet und ueber `AgentEvent::BudgetUpdated` live in die UI gestreamt (`usedTokens`, `maxTokens`, `usedCostUsd`, `maxCostUsd`, `costKnown`, `elapsedSecs`, `maxDurationSecs`, `turns`, `contextTokensEstimate`, `contextWindow`, `compactionsCount`, Cache- & Thinking-Tokens).
- Bei Ueberschreiten von Token-, Kosten- oder Zeit-Limit:
  - Loop emittiert `AgentEvent::BudgetExceeded { reason, status }` und wartet auf `AsyncBudgetApprover` (`AgentBudgetDecision::Extend { add_tokens, add_cost_usd, add_duration_secs }` oder `AgentBudgetDecision::Abort`).
  - Bei `Extend` werden die Grenzen erhoeht, ein `BudgetUpdated`-Event gesendet und der Loop nahtlos fortgesetzt.
  - Bei `Abort` (oder Cancel) beendet der Loop sauber mit allen bisherigen Ergebnissen/Patches.

### 4.2 Kontext-Compaction bei Erhalt cachebarer Praefixe
- Stabile Praefixe (Basis-Systemprompt + Root-Regeldateien + Tool-Schema-Liste) bleiben ueber die gesamte Phase byte-stabil -> Anthropic/OpenAI/Gemini Prompt-Caching bleibt wirksam.
- Vor jedem LLM-Request wird die aktuelle Kontextgroesse (`system + tools + messages`) geschaetzt.
- Ueberschreitet die Schaetzung `context_window * compaction_trigger_ratio` (Standard 75%):
  - Die erste User-Nachricht (Originalziel) und die letzten 2 vollstaendigen Assistant+ToolResult-Runden bleiben unveraendert.
  - In aelteren `ToolResult`-Bloecken (> 400 Zeichen) wird `content` deterministisch gekuerzt/zusammengefasst (`[compacted tool result for <tool_name>: <orig_chars> chars -> <head> ... <tail>]`), waehrend `tool_use_id`, `tool_name`, `is_error` und alle `ToolUse`/`Thinking`-Bloecke strukturell 100% erhalten bleiben.
  - Emittiert `AgentEvent::ContextCompacted { compacted_blocks, saved_tokens }`.

---

## 5. Werkzeuge & Parallelitaet

### 5.1 Klassifikation (Read-Only / Parallel vs. Mutating / Seriell)

| Tool | Klasse | Plan-Modus erlaubt? | Parallel ausfuehrbar? | Trust / Approval |
|---|---|---|---|---|
| `read_file` (`path`, `start_line?`, `end_line?`) | Read | Ja | Ja | `.dcaiignore` + Confinement + Secret-Redaction |
| `grep` (`pattern`, `path?`, `glob?`, `case_insensitive?`, `limit?`) | Read | Ja | Ja | `.dcaiignore` + Confinement + Secret-Redaction |
| `glob` (`pattern`, `path?`, `limit?`) | Read | Ja | Ja | `.dcaiignore` + Confinement |
| `search_workspace` (`query`, `limit?`) | Read | Ja | Ja | `dc-index` + `.dcaiignore` + Redaction |
| `list_files` (`path?`, `limit?`) | Read | Ja | Ja | `.dcaiignore` + Confinement |
| `get_diagnostics` (`path?`) | IDE Read | Ja | Ja | via `AgentToolHost` (LSP) |
| `find_references` (`path`, `line`, `column`, `include_declaration?`) | IDE Read | Ja | Ja | via `AgentToolHost` (LSP) |
| `go_to_definition` (`path`, `line`, `column`) | IDE Read | Ja | Ja | via `AgentToolHost` (LSP) |
| `git_status` (`{}`) | IDE Read | Ja | Ja | Trust + `dc-git` (hardened args) |
| `git_diff` (`path?`, `staged?`) | IDE Read | Ja | Ja | Trust + `dc-git` + Redaction |
| `get_command_output` (`job_id`, `wait_ms?`) | Read | Nein (nur wenn Job existiert) | Ja | Liest Buffer aus Sandbox-Job |
| `task` (`prompt`, `max_tokens?`, `max_cost_usd?`) | Subagent Read | Ja | Ja | Isolierter Kind-Loop (Tiefe <= 2, Read-Only, begrenztes Budget) |
| `submit_plan` (`summary`, `steps`) | Plan Control | Ja (nur Plan-Modus) | Seriell | Loest `PlanApprovalRequested` aus |
| `edit_file` (`file_path`, `old_string`, `new_string`, `replace_all?`) | Write (Review-Queue) | **NEIN** | **Seriell** | Confinement + `.dcaiignore` + Approval (zeigt Unified Diff) -> Review-Queue |
| `write_file` (`file_path`, `content`, `overwrite?`) | Write (Review-Queue) | **NEIN** | **Seriell** | Confinement + `.dcaiignore` + Approval (zeigt Unified Diff) -> Review-Queue |
| `rename_symbol` (`path`, `line`, `column`, `new_name`) | IDE Write (Review-Queue) | **NEIN** | **Seriell** | Trust + Approval (zeigt Multi-File Diff) -> Review-Queue |
| `run_tests` (`filter?`, `file_path?`, `framework?`) | IDE Exec | **NEIN** | **Seriell** | Trust + Approval (zeigt Test-Kommando) via `dc-test` |
| `run_command` (`command`, `args?`, `timeout_secs?`, `background?`) | Exec (Sandbox) | **NEIN** | **Seriell** | Trust + Approval (zeigt exaktes Kommando) + **AUSSCHLIESSLICH OS-Sandbox** |
| `stop_command` (`job_id`) | Exec Control | **NEIN** | **Seriell** | Beendet Sandbox-Background-Job |
| `mcp__<server>__<tool>` | External MCP | **NEIN** | **Seriell** | Trust + Approval + MCP Client |

### 5.2 `edit_file` & `write_file` im Detail
- Arbeitet gegen ein virtuelles Overlay ueber die bereits gestagten `AiFilePatch`es der Sitzung (Fallback: Datei auf Platte). So lassen sich mehrere sequenzielle `edit_file`-Aufrufe auf derselben 5.000-Zeilen-Datei kumulativ anwenden und erzeugen am Ende einen sauberen kombinierten `AiFilePatch` fuer die Review-Queue.
- `edit_file`:
  - `old_string` darf nicht leer sein und muss sich von `new_string` unterscheiden.
  - Bei `replace_all == false` (Default): zaehlt Treffer (`matches(&old_string).count()`). Bei `0` -> klarer Fehler (`old_string not found`); bei `> 1` -> klarer Fehler (`old_string matched N times; provide more surrounding context or set replace_all: true`). Bei genau `1` -> exakter Ersatz.
  - Bei `replace_all == true`: ersetzt alle Vorkommen (mindestens 1 Treffer erforderlich).
  - Berechnet sofort einen Unified-Diff-Preview fuer das Approval-Banner (`approval_preview`) und aktualisiert `AiChangeSet` in der Review-Queue (`ChangeSetProposed`).
- `write_file`:
  - Standardmaessig fuer neue Dateien (`overwrite: false`): lehnt ab, wenn Datei bereits existiert (verweist auf `edit_file` oder `overwrite: true`).
  - Staged als `AiFilePatch` in der Review-Queue (nicht direkt auf Platte geschrieben!).

### 5.3 OS-Sandbox Background Commands (`crates/dc-ai/src/sandbox.rs`)
- `run_command` nutzt **ausschliesslich** `sandbox::execute_in_sandbox` (Vordergrund) oder `sandbox::BackgroundJobManager::spawn_in_sandbox` (bei `background: true`). Der alte unsandboxed `Command::new`-Fallback in `live_workflows.rs` wird entfernt.
- `BackgroundJobManager`:
  - Startet das Kommando im jeweiligen OS-Sandbox-Wrapper (macOS `/usr/bin/sandbox-exec -p <sbpl> -- ...`, Linux `bwrap` / Landlock `pre_exec`, Windows Job Object + Restricted Token).
  - Zwei Background-Tasks lesen `stdout` und `stderr` inkrementell in einen gedeckelten Ring-/Textpuffer (`MAX_BG_OUTPUT_BYTES = 256 KiB`) und aktualisieren `running` / `exit_code`.
  - `get_output(job_id, wait_ms)` wartet optional bis `wait_ms` (gedeckelt auf 10s) auf Fertigstellung oder neue Ausgabe und liefert Status, Exit-Code sowie secret-redaktierte Ausgabe.
  - `kill(job_id)` und `kill_all()` (auch bei Abbruch / Drop des Managers!) beenden alle Kindprozesse sauber.

### 5.4 Tauri-freies `AgentToolHost`-Trait (`crates/dc-ai/src/agent_tools.rs`)
- `crates/dc-ai` haengt NICHT von `dc-lsp`, `dc-test`, `dc-git` oder `tauri` ab (sauberer Crate-DAG!).
- Stattdessen definiert `dc-ai` das async-faehige Trait `AgentToolHost: Send + Sync`:
  - `get_diagnostics(&self, workspace_root, rel_path) -> BoxFuture<Result<String, String>>`
  - `find_references(&self, workspace_root, rel_path, line, column, include_declaration) -> BoxFuture<Result<String, String>>`
  - `go_to_definition(&self, workspace_root, rel_path, line, column) -> BoxFuture<Result<String, String>>`
  - `rename_symbol(&self, workspace_root, rel_path, line, column, new_name) -> BoxFuture<Result<Vec<HostFileEdit>, String>>`
  - `run_tests(&self, workspace_root, filter, file_path, framework, cancel) -> BoxFuture<Result<String, String>>`
  - `git_status(&self, workspace_root) -> BoxFuture<Result<String, String>>`
  - `git_diff(&self, workspace_root, rel_path, staged) -> BoxFuture<Result<String, String>>`
- In `apps/ide/src-tauri/src/ai_commands.rs` implementiert `IdeAgentToolHost` dieses Trait echt gegen `BackendState.lsp` (`LspOrchestrator`), `BackendState.editors`, `dc-test` (`discover_workspace_tests` + `build_test_command` + `run_tests_streaming`) und `dc-git` (`GitRepo` mit `apply_hardened_git_args`).

---

## 6. Plan-Modus-Zustandsautomat

```text
[Start (mode = Plan)]
        |
        v
   (Planning: NUR Read-Only-Tools + submit_plan; Write/Exec hart blockiert)
        |
        |-- Model ruft submit_plan (oder beendet Turn mit Plan-Text) -->
        v
   [AwaitingPlanApproval] -- emit AgentEvent::PlanApprovalRequested --> UI zeigt Plan-Karte
        |
        |-- Nutzer: Revise(feedback) --> User-Feedback an History --> zurueck zu (Planning)
        |-- Nutzer: Reject           --> Session beendet (cancelled / 0 Edits)
        |-- Nutzer: Approve(steps?)  --> emit AgentEvent::PlanApproved
                                         Mode wechselt auf Execute (Schreib-/Exec-Tools frei)
                                         Approval-Nachricht an History --> (Executing)
```

---

## 7. Regeln, Persistenz, Checkpoints & Subagenten

### 7.1 Regeldateien im Systemprompt
- Root-Regeln (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md` im Workspace-Root) werden ueber `collect_project_rule_files` gesammelt und im **stabilen cachebaren Praefix** des Systemprompts platziert.
- Sobald Dateien gelesen oder bearbeitet werden, sammelt `collect_scoped_rule_files(workspace_root, touched_paths)` alle `AGENTS.md`/`CLAUDE.md`/`GEMINI.md` in Elternordnern zwischen Dateiverzeichnis und Workspace-Root (strikt confined, sortiert nach `(depth, rel_path)` fuer deterministische Cache-Stabilitaet) und haengt sie deterministisch im nachgelagerten Kontextabschnitt an.

### 7.2 Persistente Sitzungen & Checkpoints
- Ablage ausschliesslich ueber Rust `app_config_dir()` (NIEMALS caller-gesteuertes `config_dir`):
  - Sitzungen: `<app_config_dir>/agent-sessions/<sha256(canonical_workspace_root)>/<session_id>.json` + `index.json`
  - Checkpoints: `<app_config_dir>/agent-checkpoints/<sha256(canonical_workspace_root)>.json` (Index) + `LocalHistoryStore`-Blobs unter `<app_config_dir>/local-history/`
- Jede Nachricht / jeder abgeschlossene Turn kann einen persistenten Checkpoint tragen (`AgentCheckpoint { id, label, created_at_ms, files, session_id?, message_id?, history_len?, transcript_len? }`).
- **Rollback pro Nachricht** (`ai_agent_rollback_to_checkpoint`):
  1. Laedt den Checkpoint aus dem persistenten Checkpoint-Store (funktioniert auch nach App-Neustart!).
  2. Stellt alle im Checkpoint erfassten Dateien exakt wieder her (Originalinhalt aus `LocalHistoryStore`, neu angelegte Dateien entfernen).
  3. Falls `session_id` und `history_len`/`transcript_len` vorhanden: kuerzt die persistierte Sitzung exakt auf diesen Nachrichtenstand und speichert sie atomar.

### 7.3 Subagenten (`task`-Tool)
- Ruft `run_agent_loop_v2` rekursiv (per `Box::pin`) mit:
  - frischem, isoliertem `messages`-Vektor,
  - `subagent_depth = parent.subagent_depth + 1` (harte Grenze `MAX_SUBAGENT_DEPTH = 2`),
  - striktem Read-Only-Tool-Set (inkl. `read_file`, `grep`, `glob`, `search_workspace`, `list_files`, `get_diagnostics`, `find_references`, `go_to_definition`, `git_status`, `git_diff`),
  - gedeckeltem Budget (`min(requested, remaining_parent_budget / 2)`),
  - geteiltem `CancellationHandle` (Abbruch des Eltern-Loops bricht Subagent sofort ab).
- Gibt nur eine kompakte Zusammenfassung (Text + verbrauchte Tokens) als `ToolResult` an den Eltern-Loop zurueck; die Subagenten-Zwischenschritte verschmutzen nicht das Eltern-Kontextfenster.

---

## 8. IPC-Vertraege & Sicherheit

Alle neuen/geaenderten Commands liegen in `apps/ide/src-tauri/src/ai_commands.rs`, `lib.rs`, `command_manifest.rs`, `permissions/main-ide.toml` (NICHT `detached-editor.toml`) und `scripts/check-ipc-wiring.mjs`:

| Command | Trust-Guard / `DANGEROUS_COMMANDS` | Zweck |
|---|---|---|
| `ai_agent_run` (erweitert) | `require_trusted_workspace` / `DANGEROUS` | Startet oder setzt Agent-Loop v2 fort (`mode`, `resumeSessionId`, `budget`, `thinking`, `onEvent: Channel<AgentEvent>`) |
| `ai_agent_respond_approval` | Aktiv-Session | Genehmigt/lehnt Tool-Call ab |
| `ai_agent_respond_plan` (NEU) | `require_trusted_workspace_or_active` / `DANGEROUS` | Antwortet auf `PlanApprovalRequested` (`approve` / `revise` / `reject` + Feedback) |
| `ai_agent_respond_budget` (NEU) | `require_trusted_workspace_or_active` / `DANGEROUS` | Antwortet auf `BudgetExceeded` (`continueRun`, `addTokens?`, `addCostUsd?`, `addDurationSecs?`) |
| `ai_agent_cancel` | Aktiv-Session | Bricht Loop + alle aktiven Sandbox-Background-Jobs & Subagenten ab |
| `ai_agent_apply_changeset` | `require_trusted_workspace` / `DANGEROUS` | Atomisches Apply mit persistentem Checkpoint (optional verknuepft mit `sessionId` & `messageId`) |
| `ai_agent_restore_checkpoint` | `require_trusted_workspace` / `DANGEROUS` | Stellt persistenten Checkpoint auf Platte wieder her (auch nach Neustart) |
| `ai_agent_rollback_to_checkpoint` (NEU) | `require_trusted_workspace` / `DANGEROUS` | Rollback von Dateien auf Platte + Transkript-/History-Stand einer Sitzung |
| `ai_agent_list_sessions` (NEU) | `require_trusted_workspace_or_active` | Listet persistierte Sitzungen eines Workspaces |
| `ai_agent_load_session` (NEU) | `require_trusted_workspace_or_active` | Laedt vollstaendige persistierte Sitzung nach Neustart |
| `ai_agent_delete_session` (NEU) | `require_trusted_workspace_or_active` / `DANGEROUS` | Loescht persistierte Sitzung |

Alle DTOs tragen `#[derive(ts_rs::TS)]`, werden in `export_ipc_types.rs` exportiert, per `pnpm ipc:types:generate` synchronisiert und in `apps/ide/src/app/ipc-contract-generated.spec.ts` getestet. Kein Command besitzt einen `config_dir`-Parameter.

---

## 9. Testplan

1. **Rust-Loopback-Suite (`crates/dc-ai/tests/agent_loop_v2.rs`)** gegen lokale Loopback-Fake-Server in **Anthropic-, OpenAI- (Responses & Chat Completions) und Gemini-Form**:
   - Mehrstufige Tool-Ketten ueber alle 3 Provider-Familien.
   - **Protokolltreue-Validator:** Prueft jedes gesendete JSON-Payload aller 3 Provider gegen strenge Schema-Invarianten (Tool-Use/Tool-Result 1:1 ID-Paarung, Reihenfolge, keine Klartext-Tool-Ergebnisse als User-Text, Thinking-/`redacted_thinking`/`thoughtSignature`-Erhalt).
   - Parallele lesende Tool-Calls (zeitlich nachgewiesen parallel via Barrier/Delay) vs. serielle schreibende Tool-Calls (nachgewiesen sequenziell).
   - Edit einer **5.000-Zeilen-Datei** per `edit_file` (exakter String-Ersatz, Eindeutigkeitsfehler bei Duplikat, `replace_all: true`, `write_file`).
   - Streaming von Text, Thinking und Tool-Argumenten.
   - Abbruch mitten im SSE-Stream (Cancellation).
   - Budget-Ueberschreitung (Tokens/Kosten/Laufzeit) -> Pause -> Extend -> erfolgreiche Fortsetzung.
   - Kontext-Compaction bei Annaeherung ans Fenster + Verifikation, dass System-/Regel-Praefix byte-stabil bleibt und History protokolltreu bleibt.
   - Plan-Modus (Write/Exec hart blockiert -> `submit_plan` -> Revise -> Approve -> Ausfuehrung).
   - Regeldateien aus Workspace-Root UND Elternordnern bearbeiteter Dateien im Systemprompt.
   - Persistenz & Wiederaufnahme nach simuliertem Neustart (neuer `AgentSessionStore` + neuer `AgentSessionEngine` auf demselben Temp-Verzeichnis).
   - Persistenter Checkpoint-Rollback pro Nachricht (exakter Disk-Zustand + Transkript-Rewind).
   - Subagenten-`task`-Tool (isolierter Kontext, Tiefenlimit, komprimiertes Ergebnis).
   - Hintergrund-`run_command` (`background: true`) + `get_command_output` + `stop_command` ausschliesslich ueber OS-Sandbox.
   - IDE-Tools (`get_diagnostics`, `find_references`, `go_to_definition`, `rename_symbol`, `run_tests`, `git_status`, `git_diff`) ueber `AgentToolHost`.
2. **Frontend Vitest (`packages/ide-workbench/src/ai-agent/ai-agent.spec.ts`, `apps/ide/src/app/ipc-contract-generated.spec.ts`)**:
   - Plan-Modus UI/Service, Approval mit konkretem Diff/Command, Budget-Exceeded-Fortsetzung, Session-Resume, Rollback pro Nachricht, IPC-Contract-Validierung.
3. **Real-Desktop-E2E (`e2e/desktop/workflows.spec.ts` + `e2e/desktop/agent-loop-v2.spec.ts`, OHNE `SKIP_BUILD`)**:
   - Echte Tauri-App gegen lokalen Loopback-Provider-Server:
     **Plan-Modus aktivieren -> Agent liest Datei -> Plan-Approval-Banner -> Approve -> `edit_file` Approval mit konkretem Diff -> Diff in Review-Queue -> Apply -> Verifikation auf Platte -> Rollback -> Verifikation Originalinhalt auf Platte**.
4. **Vollstaendige Gates:** `pnpm check`, `cargo check -p dev-commander-ide --release`, `pnpm test:e2e:desktop`.
