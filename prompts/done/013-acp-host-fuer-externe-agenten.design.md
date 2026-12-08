# Design: Prompt 013 - ACP-Host fuer externe Agenten

> Datum: 2026-12-08
> Prompt: `prompts/013-acp-host-fuer-externe-agenten.md`
> Abhaengigkeiten: `prompts/done/009-ehrliche-desktop-ui-und-security-haertung.md`, `prompts/done/010-real-tauri-e2e-und-test-wahrheit.md`, `prompts/done/011-ai-provider-routing-modelle-caching-und-thinking.md`, `prompts/done/012-agent-loop-v2.md` (alle verifiziert in `prompts/done/`).

---

## 1. Ist-Abgleich im Repository

Verifiziert gegen den aktuellen Stand auf `main`:

- **Kein ACP im Repo:** Weder ein Crate `crates/dc-acp` noch ACP-IPC-Commands existieren.
- **CLI-Agenten heute:**
  - `crates/dc-ai/src/providers.rs` erkennt `claude`, `gemini`, `codex` ueber `detect_cli_agents` / `detect_cli_agents_in_path` und definiert `CliAgentMode::HeadlessJson` (`providers.rs:1549`, `build_cli_agent_command` ab `providers.rs:1653`), das von der App nicht fuer Agent-Sessions genutzt wird.
  - `crates/dc-shell/src/profiles.rs` stellt CLI-Agenten als `ShellKind::AiAgent`-Profile bereit; `apps/ide/src/app/workbench/ide-workbench.controller.ts:901-902` (`aiAgents` Computed) und `onAiLaunchCli` starten sie als Terminal-Tab (bleibt als Ausweichloesung erhalten).
- **Agent-Panel (`012`):**
  - `packages/ide-workbench/src/ai-agent/` (`ai-agent.models.ts`, `ai-agent.service.ts`, `ai-agent-panel.component.ts`) rendert den einheitlichen Sitzungs-Thread (Plan, Transcript inkl. Thinking/Streaming, Tool Trace, Approval Gate, Multi-File Diff Review Queue, Checkpoints, Budget/Cost).
  - `ai-agent.service.ts:920-926` enthaelt bereits den Platzhalter-Hinweis auf Prompt `013` fuer CLI-Agenten.
  - `<dc-ai-agent-panel>` ist in `apps/ide/src/app/workbench/workbench-right-dock.component.ts:58-65` eingebunden mit `(openLocation)="wb.onAiAgentOpenLocation($event)"` und `(openDiffReview)="wb.onAiAgentDiffReview($event)"`.
- **Editor-Buffer & PTY:**
  - Offene (auch ungespeicherte) Editor-Buffer leben in `BackendState.editors: Arc<Mutex<HashMap<String, EditorSession>>>` (`apps/ide/src-tauri/src/commands.rs:128`). `EditorSession::document().text()` liefert den aktuellen In-Memory-Text inkl. ungespeicherter Aenderungen.
  - PTY-Sessions leben in `BackendState.pty: Arc<dc_shell::PtyManager>` (`commands.rs:132`).
- **Lokal installierte CLIs (geprueft ohne kostenpflichtige API-Calls):**
  - `claude`: `/Users/marckronberg/.local/bin/claude` (`2.1.327 (Claude Code)`). `claude --help` bestaetigt, dass `claude` selbst keinen `--acp`-Flag hat; ACP laeuft ueber den offiziellen Adapter `@agentclientprotocol/claude-agent-acp` (via `npx -y` oder global installiert).
  - `gemini`: `/opt/homebrew/bin/gemini` (`0.12.0`). `gemini --help` bestaetigt den Flag `--experimental-acp` (`Starts the agent in ACP mode [boolean]`).
  - `codex`, `opencode`, `goose`, `copilot`: lokal nicht installiert.
  - `npx`: `/usr/local/bin/npx` (`12.2.0`), `node`: `/usr/local/bin/node` (`v24.21.0`), `cargo`/`rustc`: `1.100.0`.

---

## 2. Ergebnisse der ACP-Spezifikations- und Rust-SDK-Recherche

### 2.1 Offizielles Rust-SDK (`agent-client-protocol`)

Recherchiert ueber `agentclientprotocol.com`, `github.com/agentclientprotocol/rust-sdk` und `crates.io`:

- **Verwendeter Crate:** `agent-client-protocol = { version = "5.7", default-features = false }` (re-exportiert die exakten Wire-Typen von `agent-client-protocol-schema = 1.23.1` unter `agent_client_protocol::v1::schema`).
- **Lizenz:** `Apache-2.0` -> wird in `THIRD_PARTY_NOTICES.md` und `scripts/check-notices.mjs` dokumentiert.
- **MSRV & Toolchain:** `rust-version = 1.88.0`, voll kompatibel mit unserem Workspace (`rust-version = 1.93`, Edition 2024, lokaler `rustc 1.100.0`).
- **Warum `default-features = false` + `ByteStreams` + `tokio-util/compat`:**
  - Vermeidet unnoetige Transitiv-Dependencies (`async-io`, `async-process`, `schemars`).
  - Nutzt die offizielle JSON-RPC-2.0-Protokoll-Engine (`Client.v1()`, `Agent.v1()`, `ConnectionTo<Agent>`, `Responder<T>`, `ByteStreams`) ohne Eigenbau des Wire-Protokolls.
  - Erlaubt volle eigene Kontrolle ueber Subprocess-Spawning via `tokio::process::Command`: explizites `current_dir(&workspace_root)`, Unix `process_group(0)` + `SIGTERM` -> `SIGKILL` an `-pgid`, Windows `CREATE_NO_WINDOW` + `taskkill /T /F /PID`, sowie ein begrenzter Stderr-Ringpuffer.

### 2.2 Exakte ACP-v1-Methoden & -Feldnamen (aus `agent-client-protocol-schema 1.23.1`)

**Client -> Agent (Requests / Notifications):**
| Methode | Request-Typ | Wichtige Felder | Response-Typ |
|---|---|---|---|
| `initialize` | `InitializeRequest` | `protocolVersion: 1`, `clientCapabilities: { fs: { readTextFile, writeTextFile }, terminal, plan }`, `clientInfo: { name, title, version }` | `InitializeResponse { protocolVersion, agentCapabilities, authMethods, agentInfo }` |
| `session/new` | `NewSessionRequest` | `cwd: PathBuf`, `mcpServers: McpServer[]` | `NewSessionResponse { sessionId, modes?, configOptions? }` |
| `session/load` | `LoadSessionRequest` | `sessionId`, `cwd`, `mcpServers` | `LoadSessionResponse { modes?, configOptions? }` |
| `session/prompt` | `PromptRequest` | `sessionId`, `prompt: ContentBlock[]` (`text`, `image`, `audio`, `resource_link`, `resource`) | `PromptResponse { stopReason, usage? }` |
| `session/cancel` | `CancelNotification` | `sessionId` (Notification ohne Response) | - |
| `session/set_mode` | `SetSessionModeRequest` | `sessionId`, `modeId` | `SetSessionModeResponse {}` |
| `session/set_config_option` | `SetSessionConfigOptionRequest` | `sessionId`, `configId`, `value` (`SessionConfigOptionValue::ValueId` oder `Boolean`) | `SetSessionConfigOptionResponse { configOptions }` |

**Agent -> Client (`session/update` Notification, `SessionNotification { sessionId, update: SessionUpdate }`):**
Tagged mit `#[serde(tag = "sessionUpdate", rename_all = "snake_case")]`:
- `agent_message_chunk` (`ContentChunk { content: ContentBlock }`)
- `agent_thought_chunk` (`ContentChunk { content: ContentBlock }`)
- `user_message_chunk` (`ContentChunk`)
- `plan` (`Plan { entries: PlanEntry[] }`) + `plan_update` (`PlanUpdate`) + `plan_removed` (`PlanRemoved`)
- `tool_call` (`ToolCall { toolCallId, title, name?, kind, status, content: ToolCallContent[], locations: ToolCallLocation[], rawInput?, rawOutput? }`)
- `tool_call_update` (`ToolCallUpdate { toolCallId, fields }`)
  - `ToolCallContent`: `content` (`ContentBlock`), `diff` (`Diff { path, oldText?, newText }`), `terminal` (`Terminal { terminalId }`), `session` (`SessionReference`)
  - `ToolCallLocation`: `{ path: PathBuf, line?: u32 }` (1-based)
- `available_commands_update` (`AvailableCommandsUpdate { availableCommands }`)
- `current_mode_update` (`CurrentModeUpdate { currentModeId }`)
- `config_option_update` (`ConfigOptionUpdate { configOptions: SessionConfigOption[] }` mit `category`: `mode` | `model` | `model_config` | `speed` | `thought_level` | `other`)
- `session_info_update` (`SessionInfoUpdate { title, updatedAt }`)
- `usage_update` (`UsageUpdate { used, size, cost?: { amount, currency } }`)

**Agent -> Client Reverse-Requests:**
- `fs/read_text_file` (`ReadTextFileRequest { sessionId, path, line?: u32 (1-based), limit?: u32 }`) -> `ReadTextFileResponse { content }`
- `fs/write_text_file` (`WriteTextFileRequest { sessionId, path, content }`) -> `WriteTextFileResponse {}`
- `terminal/create` (`CreateTerminalRequest { sessionId, command, args, env: EnvVariable[], cwd?, outputByteLimit? }`) -> `CreateTerminalResponse { terminalId }`
- `terminal/output` (`TerminalOutputRequest { sessionId, terminalId }`) -> `TerminalOutputResponse { output, truncated, exitStatus? }`
- `terminal/wait_for_exit` (`WaitForTerminalExitRequest { sessionId, terminalId }`) -> `WaitForTerminalExitResponse { exitCode?, signal? }`
- `terminal/kill` (`KillTerminalRequest { sessionId, terminalId }`) -> `KillTerminalResponse {}`
- `terminal/release` (`ReleaseTerminalRequest { sessionId, terminalId }`) -> `ReleaseTerminalResponse {}`
- `session/request_permission` (`RequestPermissionRequest { sessionId, toolCall, options: PermissionOption[] }`) -> `RequestPermissionResponse { outcome: { outcome: "selected", optionId } | { outcome: "cancelled" } }`
  - Wichtige Spec-Pflicht: Bei `session/cancel` muessen alle noch offenen `session/request_permission`-Anfragen sofort mit `RequestPermissionOutcome::Cancelled` beantwortet werden.
  - Wichtige Concurrency-Pflicht: Langlebige Reverse-Requests (`session/request_permission`, `terminal/wait_for_exit`) muessen ueber `connection.spawn(...)` asynchron bearbeitet werden, damit der eingehende JSON-RPC-Dispatcher niemals blockiert.

**MCP-Server in `session/new` / `session/load` (`McpServer`):**
- `Stdio(McpServerStdio { name, command, args, env: Vec<EnvVariable> })` (Pflicht-Transport fuer alle Agenten)
- `Http(McpServerHttp { name, url, headers: Vec<HttpHeader> })` (nur wenn `agentCapabilities.mcpCapabilities.http == true`)
- `Sse(McpServerSse { name, url, headers: Vec<HttpHeader> })` (nur wenn `agentCapabilities.mcpCapabilities.sse == true`)

### 2.3 Aktuelle Startkommandos & `acp.json` / Public Registry

Verifiziert gegen die offizielle ACP-Doku (`agentclientprotocol.com`), JetBrains ACP-Doku (`~/.jetbrains/acp.json`), Zed `agent_servers` und das offizielle Registry-Schema (`https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json`):

| Agent-ID | Anzeigename | Erkennung / Startkommando | Installationshinweis |
|---|---|---|---|
| `claude-code` | Claude Code (ACP) | Lokales Binary `claude-agent-acp` / `claude-code-acp` auf `PATH`, sonst `npx -y @agentclientprotocol/claude-agent-acp` (wenn `npx` verfuegbar) | `npm install -g @agentclientprotocol/claude-agent-acp` (oder `npx -y @agentclientprotocol/claude-agent-acp`) |
| `codex` | Codex CLI (ACP) | Lokales Binary `codex-acp` auf `PATH`, sonst `npx -y @agentclientprotocol/codex-acp` | `npm install -g @agentclientprotocol/codex-acp` |
| `gemini-cli` | Gemini CLI (ACP) | `gemini` auf `PATH` -> `gemini --experimental-acp` (lokal gegen `gemini 0.12.0 --help` verifiziert) | `npm install -g @google/gemini-cli` |
| `opencode` | OpenCode (ACP) | `opencode` auf `PATH` -> `opencode acp` | `brew install opencode` / `curl -fsSL https://opencode.ai/install \| bash` |
| `goose` | Goose (ACP) | `goose` auf `PATH` -> `goose acp` | `brew install block/tap/goose` |
| `copilot-cli` | GitHub Copilot CLI (ACP) | `copilot` auf `PATH` -> `copilot --acp --stdio` | `npm install -g @github/copilot` |

**`acp.json`-Kompatibilitaet (Projekt `.dc/acp.json` & User `<app_config_dir>/acp.json`):**
```json
{
  "default_mcp_settings": {
    "use_custom_mcp": true,
    "use_idea_mcp": true
  },
  "registry": {
    "publicRegistryEnabled": false,
    "registryUrl": "https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json"
  },
  "agent_servers": {
    "My Custom Agent": {
      "command": "/path/to/agent",
      "args": ["--acp"],
      "env": { "RUST_LOG": "info" }
    }
  }
}
```
Unterstuetzt exakt das JetBrains/Zed-`agent_servers`-Objekt (Keys = Agent-Name/ID, Werte = `{ command, args, env }`), plus optionale `registry`-Sektion in den User-Settings.

**Public ACP Registry (`registry.json`):**
Standard-URL `https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json`, standardmaessig abschaltbar (Default: `publicRegistryEnabled: false`, Opt-in im UI mit eigener Firmen-URL konfigurierbar), streng HTTPS-only inkl. Redirect-Pruefung, im Restricted Mode vollstaendig blockiert. Parst `agents[]` mit `id`, `name`, `version`, `description`, `distribution.{npx, uvx, binary}`.

---

## 3. Crate-Architektur `crates/dc-acp` (Tauri-frei)

Neues Cargo-Workspace-Mitglied `crates/dc-acp` (keine Abhaengigkeit auf `tauri`):

- `src/models.rs`: Alle seriellen IPC-DTOs mit `#[derive(Serialize, Deserialize, ts_rs::TS)]` und `#[serde(rename_all = "camelCase")]`:
  - `AcpAgentSource`, `AcpAgentDescriptor`, `AcpCustomAgentSpec`, `AcpRegistrySettings`, `AcpMcpPolicy`
  - `AcpPromptAttachment`, `AcpPromptAttachmentKind`
  - `AcpSessionStatus`, `AcpSessionMode`, `AcpConfigChoice`, `AcpConfigOption`, `AcpAvailableCommand`, `AcpUsageSnapshot`, `AcpSessionInfo`
  - `AcpPermissionOptionDto`, `AcpPermissionRequestDto`, `AcpPermissionDecision`
  - `AcpToolCallDto`, `AcpToolLocationDto`, `AcpPlanStepDto`, `AcpDiffItem`, `AcpPromptTurnResult`
  - `AcpEvent` (getaggte Union fuer `tauri::ipc::Channel<AcpEvent>`)
- `src/process.rs`: Subprocess-Lifecycle (`AcpChildProcess`) mit:
  - `current_dir(&workspace_root)`, `stdin/stdout/stderr` gepiped
  - `#[cfg(unix)]` `process_group(0)` beim Spawn und zweistufiger Prozessgruppen-Teardown (`libc::kill(-(pid as i32), SIGTERM)` -> Grace-Period -> `SIGKILL`) bei Stop/Drop
  - `#[cfg(windows)]` `CREATE_NO_WINDOW` (`0x0800_0000`) + `taskkill /T /F /PID` + `kill()` bei Stop/Drop
  - Gepufferter Stderr-Ringpuffer (200 Zeilen, je max. 4 KiB) + Live-Callback
- `src/host.rs`: Tauri-freier Trait `AcpHost`:
  - `workspace_trusted(&self, workspace_root: &Path) -> bool`
  - `read_open_buffer(&self, canonical_path: &Path) -> Option<String>` (liest ungespeicherten Buffer aus `dc-editor-core`)
  - `on_file_written(&self, canonical_path: &Path, new_content: &str)`
  - `pty_manager(&self) -> Arc<dc_shell::PtyManager>`
  - `request_permission(&self, request: AcpPermissionRequestDto) -> HostPermissionFuture`
  - Zentrale Dateizugriffs-Helfer (`handle_read_text_file`, `handle_write_text_file`), die zwingend pruefen:
    1. Workspace Trust (`PermissionDenied` falls nicht vertraut)
    2. `dc_core::resolve_confined_path(workspace_root, path)` (verhindert Path-Traversal, Symlink-Escape, Zugriff ausserhalb des Workspaces)
    3. `dc_ai::AiIgnoreRules::load_from_workspace(workspace_root)` (blockiert `.dcaiignore` / `.aiignore`)
    4. Bei `read_text_file`: zuerst ungespeicherter Editor-Buffer (`read_open_buffer`), sonst Disk-Read; exaktes 1-based `line` + `limit` Slicing gemaess ACP-Spec.
    5. Bei `write_text_file`: liest `old_text` (Buffer oder Disk), schreibt atomar ueber `dc_core::atomic_write_bytes`, meldet `AcpEvent::DiffReported` und `AcpEvent::FileLocationTouched`.
- `src/terminal.rs`: `AcpTerminalManager` ueber `dc_shell::PtyManager`:
  - Prueft Workspace Trust und `cwd`-Confinement im Workspace.
  - Begrenzt Output gemaess `output_byte_limit` durch Front-Truncation an gueltigen UTF-8-Zeichengrenzen (wie von der ACP-Spec gefordert).
  - Unterstuetzt `create`, `output`, `wait_for_exit`, `kill`, `release` sowie `release_all` beim Session-Ende.
- `src/mcp_bridge.rs`:
  - Mappt aktivierte `dc_ai::McpServerConfig`-Eintraege auf ACP `McpServer` (`Stdio` immer, `Sse`/`Http` gemaess `agentCapabilities.mcpCapabilities`).
  - Stellt `IdeMcpEndpoint` als vorbereiteten Hook fuer den IDE-eigenen MCP-Server aus Prompt `014` bereit (wird automatisch in `mcpServers` eingehaengt, sobald `014` aktiv ist).
- `src/registry.rs`:
  - Eingebaute Agenten mit echter `PATH`- / Executable-Bit-Pruefung (`detect_builtin_agents`).
  - Laden & Mergen von User-`<app_config_dir>/acp.json` und Projekt-`<workspace>/.dc/acp.json`.
  - Optionales Abrufen der oeffentlichen ACP-Registry (`fetch_public_registry`) mit HTTPS-only-Enforcement inkl. Redirect-Policy.
- `src/client.rs` & `src/manager.rs`:
  - `AcpSession` (haelt `ConnectionTo<Agent>`, laufenden Session-Task, offene Permission-Responder, aktuelle Modes/ConfigOptions/Commands, Stderr-Puffer, Crash-Status).
  - `AcpSessionManager` (verwaltet aktive Sessions, Start/Prompt/Cancel/Permission/Mode/Config/Stop/Restart, Broadcast-Events mit `RecvError::Lagged(_) => continue`, `Drop` beendet alle Kindprozesse sauber).
- `src/bin/dc-fake-acp-agent.rs`:
  - Kompaktes Rust-Testbinary mit `agent-client-protocol` (`Agent.v1()`), das echtes ACP-v1-JSON-RPC ueber stdio spricht und alle Test-Szenarien deterministisch abdeckt (Handshake, Prompt, Streaming, Plan, Tool-Calls + Diffs + Locations, `fs/read_text_file` eines ungespeicherten Buffers, `fs/write_text_file` mit `session/request_permission`, Terminal-Zyklus, `session/cancel`, Absturz, MCP-Server-Weitergabe, Confinement-/Ignore-Ablehnung).

---

## 4. Tauri-IPC-Vertraege & Sicherheit (`apps/ide/src-tauri/src/acp_commands.rs`)

Alle Commands sind `async fn`, nehmen NIEMALS `config_dir` vom Aufrufer entgegen (immer `app_config_dir()` in Rust), lagern synchrones Disk-I/O in `tokio::task::spawn_blocking` aus und registrieren sich in `lib.rs`, `command_manifest.rs`, `permissions/main-ide.toml` (NICHT `detached-editor.toml`), `scripts/check-ipc-wiring.mjs` und `export_ipc_types.rs`:

| Command | DANGEROUS / Trust-Guard | Aufgabe |
|---|---|---|
| `acp_list_agents` | Read-only (spawnt nichts; markiert `.dc/acp.json`-Agenten) | Listet Built-in-, User- und Projekt-ACP-Agenten mit Installiert-Status |
| `acp_load_registry_settings` | Read-only (`app_config_dir()/acp.json`) | Laedt User-`acp.json` & Registry-Einstellungen |
| `acp_save_registry_settings` | `DANGEROUS` + `require_trusted_workspace_or_active` | Speichert User-`acp.json` atomar |
| `acp_fetch_public_registry` | `DANGEROUS` + `require_trusted_workspace_or_active` | Laedt optionale HTTPS-only ACP-Registry |
| `acp_start_session` | `DANGEROUS` + `require_trusted_workspace_or_active` | Startet ACP-Agent, fuehrt `initialize` + `session/new`/`session/load` mit `mcpServers` aus, streamt `Channel<AcpEvent>` |
| `acp_send_prompt` | `DANGEROUS` + `require_trusted_workspace_or_active` | Sendet `session/prompt` inkl. `ContentBlock`-Attachments |
| `acp_cancel_prompt` | Safe (bricht ab & cancelt offene Permissions) | Sendet `session/cancel` |
| `acp_respond_permission` | `DANGEROUS` + `require_trusted_workspace_or_active` (bei Auswahl; Cancel immer sicher) | Liefert gewaehlte `optionId` oder `Cancelled` an `session/request_permission` |
| `acp_set_mode` | `DANGEROUS` + `require_trusted_workspace_or_active` | Sendet `session/set_mode` |
| `acp_set_config_option` | `DANGEROUS` + `require_trusted_workspace_or_active` | Sendet `session/set_config_option` (z. B. Modellwechsel) |
| `acp_stop_session` | Safe (beendet Prozessgruppe sauber) | Stoppt ACP-Agent und gibt Terminals frei |
| `acp_restart_session` | `DANGEROUS` + `require_trusted_workspace_or_active` | Stoppt & startet Session sauber neu |

---

## 5. UI-Integration: Ein Agent-Panel fuer alle (`packages/ide-workbench/src/ai-agent`)

- **Agent-Auswahl im Header von `<dc-ai-agent-panel>`:**
  - Dropdown "Agent": `Built-in Agent` (Default) sowie alle erkannten ACP-Agenten (gruppiert nach Installiert/Verfuegbar vs. nicht installiert inkl. Installationshinweis).
  - Konfigurations-Popover ("ACP") zum Hinzufuegen/Loeschen benutzerdefinierter `acp.json`-Agenten sowie Opt-in-Schalter + URL-Feld fuer die oeffentliche ACP-Registry.
  - "Follow Agent"-Toggle-Button im Header: wenn aktiv, loest jedes `FileLocationTouched` / `DiffReported`-Event `openLocation` aus, sodass die IDE-Editor-Ansicht automatisch zur gerade bearbeiteten Datei springt.
- **Dynamische Modus- & Modellwahl:**
  - Wenn der aktive ACP-Agent `modes` anbietet, erscheint ein Mode-Dropdown (`acp_set_mode`).
  - Wenn der aktive ACP-Agent `configOptions` anbietet (insb. `category === 'model'` oder weitere Select-Optionen), werden diese direkt als Dropdowns (`acp_set_config_option`) gerendert.
- **Einheitlicher Sitzungs-Thread:**
  - Gestreamte `MessageDelta` / `ThoughtDelta`, `PlanUpdated`, `ToolCall` / `ToolCallUpdate` (inkl. Terminal-Output-Vorschau), `UsageUpdated` (Kontextfenster + Kosten) und `Error` speisen direkt die bestehenden Signals von `AiAgentService` (`planSteps`, `transcript`, `streamingAssistantText`, `streamingThinkingText`, `toolTrace`, `tokenBudget`, `budgetStatus`).
- **ACP-Freigabe-Dialog (`session/request_permission`):**
  - Rendert im bestehenden Approval-Gate-Bereich die echten `PermissionOption[]`-Buttons des Agenten (z. B. `Allow Once`, `Allow Always`, `Reject Once`, `Cancel`) und meldet die ausgewaehlte `optionId` ueber `acp_respond_permission` zurueck.
- **Multi-File-Review-Queue:**
  - `DiffReported`-Events (aus `ToolCallContent::Diff` und `fs/write_text_file`) landen als `AiChangeSetFile` in `changeSetFiles()` und stehen sofort im `Diff`-Tab (`Open Diff`, `Keep All`, `Accept File`, `Revert All`, `Apply Accepted`) zur Verfuegung.
- **Kontext & `@`-Mentions:**
  - `@path/to/file`-Referenzen im Prompt sowie optional angehaengte Kontextdateien werden im Backend als ACP `ContentBlock::Resource` (embedded text, sofern Agent `embeddedContext` unterstuetzt) bzw. `ContentBlock::ResourceLink` uebergeben.
- **Terminal-Ausweichloesung:**
  - Der bestehende Terminal-Tab-Starter fuer CLI-Agenten bleibt vollstaendig erhalten.

---

## 6. Test- & Verifikationsplan

1. **Rust-Integrationstests (`crates/dc-acp/tests/acp_integration.rs` gegen `dc-fake-acp-agent`):**
   - Handshake (`initialize` Capabilities & `agentInfo`), `session/new`, `session/load`.
   - Gestreamte Updates: Text (`agent_message_chunk`), Thinking (`agent_thought_chunk`), Plan, Tool-Calls + Updates, Diffs, Locations, Available Commands, Modes, Config Options (`set_mode`, `set_config_option`), Usage/Cost.
   - `fs/read_text_file` eines **ungespeicherten In-Memory-Buffers** inkl. `line` & `limit`.
   - `fs/write_text_file` nach expliziter UI-Freigabe (`session/request_permission` -> `optionId`), Verifikation des Diff-Events & der geschriebenen Datei.
   - `terminal/create`, `terminal/wait_for_exit`, `terminal/output` (inkl. `outputByteLimit`-Truncation an UTF-8-Grenze), `terminal/kill`, `terminal/release`.
   - `session/cancel` waehrend laufendem Prompt inkl. automatischem Cancel offener Permission-Requests.
   - Agent-Absturz (`exit(42)`) -> Crash-Status + Stderr-Log -> erfolgreicher Neustart (`restart_session`).
   - MCP-Server-Weitergabe (`mcpServers` in `session/new`) + Attachments (`ContentBlock`).
   - Trust- & Confinement-Tests: `fs/read_text_file` ausserhalb des Workspaces (absoluter Pfad, `../`, Symlink) und auf `.dcaiignore`-Datei werden hart abgelehnt; `terminal/create` ausserhalb des Workspaces wird abgelehnt; Registry-Fetch lehnt `http://` und `https:// -> http://`-Redirect ab.
2. **Tauri-Trust-Tests (`apps/ide/src-tauri/src/trust.rs`):**
   - Im Restricted Mode liefern `acp_start_session`, `acp_send_prompt`, `acp_respond_permission` (bei Genehmigung), `acp_save_registry_settings` und `acp_fetch_public_registry` zwingend `DcErrorCode::PermissionDenied`.
3. **IPC-Contract-Tests:**
   - `pnpm ipc:check`, `pnpm ipc:types:generate`, `pnpm ipc:types:check`, echte Rust-Fixtures fuer ACP-DTOs in `apps/ide/src/app/ipc-contract-generated.spec.ts`.
4. **Frontend-Vitest-Tests (`packages/ide-workbench/src/ai-agent/ai-agent.spec.ts`):**
   - Agent-Auswahl (Built-in vs. ACP), Mode/Config-Option-Wechsel, Streaming von Text/Thinking/Plan/Tool-Calls, Permission-Dialog (`optionId`-Rueckgabe), Diff in Review-Queue, Follow-Agent-Emission.
5. **Real-Desktop-E2E (`e2e/desktop/acp-host.spec.ts`, echte Tauri-App OHNE `SKIP_BUILD`):**
   - Konfiguriert den kompilierten `dc-fake-acp-agent` ueber `<workspace>/.dc/acp.json`.
   - Waehlt den ACP-Agenten im echten `<dc-ai-agent-panel>` aus, aktiviert "Follow Agent", sendet einen Prompt.
   - Prueft gestreamten Text, Thinking, Plan, Tool-Call-Karte, klickt im echten Permission-Dialog auf "Allow Once", prueft Diff in der Review-Queue und geoeffnete Datei im Editor.
6. **Pruefung echter lokal installierter Agenten (ohne bezahlte API-Calls):**
   - Lokale CLI-Discovery & Versionspruefung (`claude 2.1.327`, `gemini 0.12.0` mit `--experimental-acp`).
   - Dokumentation des ehrlichen Abnahmestatus (fuer authentifizierte/kostenpflichtige Live-Prompt-Turns mit echten Cloud-Agenten ist eine manuelle Abnahme durch den Eigentuemer erforderlich).
7. **Gesamt-Gates:** `pnpm check`, `cargo check -p dev-commander-ide --release`, `pnpm test:e2e:desktop` komplett gruen (0 failed, 0 skipped).

---

## 7. Abnahmeprotokoll echter Agenten (lokale Pruefung)

Geprueft auf der lokalen Entwicklungsmaschine (`macOS`, `node v24.21.0`, `npx 12.2.0`, `rustc/cargo 1.100.0`) **ohne kostenpflichtige API-Aufrufe oder nicht autorisierte Logins**:

| Agent (Builtin-ID) | Lokale Binary-/Runtime-Pruefung | Ergebnis | Hinweis fuer manuelle Abnahme |
|---|---|---|---|
| **Claude Code (ACP)** (`claude-code`) | `which claude` -> `/Users/marckronberg/.local/bin/claude` (`2.1.327 (Claude Code)`), `which npx` -> `/usr/local/bin/npx` (`12.2.0`) | **Installiert erkannt** (`installed = true`, `available = true`); Start ueber offiziellen ACP-Adapter `npx -y @agentclientprotocol/claude-agent-acp` (weil `claude --help` kein natives `--acp` besitzt) | Live-Prompt-Turn erfordert Claude-Code-Login/Subscription bzw. `ANTHROPIC_API_KEY` (kostenpflichtig -> manuelle Abnahme durch Eigentuemer erforderlich). |
| **Gemini CLI (ACP)** (`gemini-cli`) | `which gemini` -> `/opt/homebrew/bin/gemini` (`0.12.0`); `gemini --help` verifiziert Flag `--experimental-acp` (`Starts the agent in ACP mode`) | **Installiert erkannt** (`installed = true`, `available = true`); direkter Start ueber `gemini --experimental-acp` | Live-Prompt-Turn erfordert Google-Account-Login bzw. `GEMINI_API_KEY` (kostenpflichtig -> manuelle Abnahme durch Eigentuemer erforderlich). |
| **Codex CLI (ACP)** (`codex`) | `which codex` -> nicht installiert; `npx` vorhanden | **Ehrlich als nicht installiert gemeldet** (`installed = false`, `available = true` via `npx`, im Dropdown als `Codex CLI (ACP) (via npx)` gekennzeichnet) inkl. Installationshinweis `npm install -g @agentclientprotocol/codex-acp` | Nach Installation + OpenAI-Login/API-Key manuell abnehmbar. |
| **OpenCode** (`opencode`) | `which opencode` -> nicht installiert | **Nicht installiert** (`opencode acp`, Hinweis angezeigt) | Nach Installation manuell abnehmbar. |
| **Goose** (`goose`) | `which goose` -> nicht installiert | **Nicht installiert** (`goose acp`, Hinweis angezeigt) | Nach Installation manuell abnehmbar. |
| **GitHub Copilot CLI** (`copilot-cli`) | `which copilot` -> nicht installiert | **Nicht installiert** (`copilot --acp --stdio`, Hinweis angezeigt) | Nach Installation manuell abnehmbar. |
| **Fake ACP Agent (`dc-fake-acp-agent`)** | Kompiliertes Rust-Binary (`target/debug/dc-fake-acp-agent`) mit offiziellem `agent-client-protocol` v5.7.0 `Agent.v1()` ueber Stdio | **Vollstaendig automatisiert verifiziert** in 6 Rust-Integrationstests (`crates/dc-acp/tests/acp_integration.rs`) UND im echten Tauri-Desktop-E2E (`e2e/desktop/acp-host.spec.ts` ueber `.dc/acp.json`) | Deckt kompletten ACP-v1-Protokollpfad ab (Handshake, `session/new`, `session/load`, Streaming, Modes/Config, `fs/read_text_file` inkl. ungespeicherter Buffer, `fs/write_text_file`, `session/request_permission`, `terminal/*`, `session/cancel`, Crash & Neustart, MCP-Weitergabe, Trust/Confinement/Ignore). |

> **Wichtiger Abnahme-Hinweis:** Da Live-Prompts gegen echte Cloud-Agenten (Claude Code, Gemini CLI, Codex) Authentifizierung und potenziell kostenpflichtige API-/Abo-Nutzung ausloesen, wurden sie im automatisierten Lauf bewusst **nicht** abgesetzt. Vor dem Verschieben von Prompt `013` auf `Erledigt` sollte der Eigentuemer je einen kurzen realen Prompt-Turn mit mindestens **Claude Code (ACP)** und **Gemini CLI (ACP)** in einem Test-Workspace durchfuehren (inkl. Permission-Dialog und Diff-Review).
