# Design: Prompt 014 - IDE als MCP-Server und MCP-Client-Upgrade

> **Status:** In Umsetzung
> **Abhaengigkeiten:** `009` (erledigt), `010` (erledigt), `013` (erledigt, ACP-Hook), `018` (erledigt, LSP), `020` (erledigt, Debug)
> **Ziel-Crates & Packages:** `crates/dc-mcp` (neu), `crates/dc-ai`, `crates/dc-cli`, `crates/dc-core`, `apps/ide/src-tauri`, `packages/ide-workbench`, `apps/ide`

---

## 1. Ist-Abgleich im Codebase (verifiziert)

Die Code-Pruefung bestaetigt den Befund aus `prompts/014-ide-mcp-server-und-mcp-client-upgrade.md` und `prompts/ANALYSE-2026-12.md` (3.1):

1. **IDE-MCP-Server (`crates/dc-ai/src/mcp.rs:948`, `apps/ide/src-tauri/src/commands.rs:981`):**
   - `handle_ide_bridge_jsonrpc` ist eine reine Funktion ueber einen statischen `IdeMcpBridgeSnapshot` (nur 4 Felder, nur in Unit-Tests aufgerufen). Es existiert weder ein HTTP- noch ein Stdio-Listener, keine Discovery-Lockdatei und keine Live-Anbindung an Editor, LSP, Index, Test-Runner, Git oder Debugger.
   - `ai_list_exposed_mcp_tools` gibt lediglich 4 statische Deskriptoren zurueck.
   - In `apps/ide/src-tauri/src/acp_commands.rs:318` ist der Hook `ide_mcp_endpoint: None` explizit fuer Prompt `014` vorbereitet.
2. **MCP-Client (`crates/dc-ai/src/mcp.rs:27, 189-586`):**
   - Protokollversion fest auf `2024-11-05` verdrahtet (keine Versionsverhandlung, kein `MCP-Protocol-Version`-Header).
   - `McpTransportKind` kennt nur `Stdio` und `Sse` (HTTP-POST ohne `GET`-SSE-Stream, ohne `DELETE`-Session-Abbau, ohne Streaming-Byte-Limit via `resp.text()`).
   - Kein OAuth 2.1 + PKCE, keine Custom-Header / Bearer-Tokens, keine `${VAR}`-Umgebungsvariablen-Expansion, keine `prompts/list`/`prompts/get`, keine `elicitation/create`, keine Laufzeit-Updates bei `notifications/tools/list_changed`.
   - Keine Projekt-Konfigurationen (`.mcp.json`, `.vscode/mcp.json`), kein Import aus Claude Desktop / Cursor, keine Hash-gesicherte Projekt-Server-Freigabe.
3. **CLI (`crates/dc-cli/src/main.rs`, `crates/dc-core/src/cli.rs`):**
   - Unterstuetzt Launcher-Flags und `dc ext init|pack`, aber noch kein `dc mcp`.
4. **Frontend (`packages/ide-workbench/src/ai/`, `apps/ide/src/app/workbench/`):**
   - Einfacher MCP-Drawer im AI-Assistant-Panel ohne IDE-Server-Steuerung, ohne Statusleisten-Indikator, ohne verbundene Clients / Aufrufprotokoll, ohne Freigabe- oder Elicitation-Dialog, ohne Prompt-Slash-Kommandos im Chat.

---

## 2. Recherche: Aktuelle MCP-Spezifikation & Bewertung des Rust-SDK (`rmcp`)

### 2.1 Stand der MCP-Spezifikation (`modelcontextprotocol.io`)

| Revision | Wesentliche Neuerungen |
|---|---|
| `2024-11-05` | Erstveroeffentlichung (Stdio, Legacy HTTP+SSE, Tools, Resources, Prompts). |
| `2025-03-26` | Streamable HTTP Transport (einheitlicher Endpunkt `/mcp`, `POST` + `GET` SSE + `DELETE`, `Mcp-Session-Id`, `Origin`-Pruefung), OAuth 2.1 + PKCE, Tool Annotations (`readOnlyHint`, `destructiveHint`). |
| `2025-06-18` | `MCP-Protocol-Version`-HTTP-Header, RFC 9728 Protected Resource Metadata (`/.well-known/oauth-protected-resource`), RFC 8707 Resource Indicators (`resource`), strukturierte Tool-Ausgaben, Form-Mode Elicitation (`elicitation/create`), Wegfall von JSON-RPC-Batching. |
| `2025-11-25` | URL-Mode Elicitation (`mode: "url"` fuer sensible Out-of-Band-Vorgaenge neben `mode: "form"`), OIDC Discovery, Client-ID-Metadaten, Icons, inkrementelle OAuth-Scopes. |
| `2026-07-28` | Stateless-Weiterentwicklung von Streamable HTTP mit Per-Request-Versionsheadern (`MCP-Protocol-Version`) und Capability Discovery. |

**Versionsverhandlung in Dev Commander:**
- **MCP-Client** sendet `protocolVersion: "2025-11-25"` im `initialize`-Request (maximal interoperabel mit Streamable HTTP, `Mcp-Session-Id`, `MCP-Protocol-Version`, OAuth 2.1 + RFC 9728, Form/URL Elicitation, Resources, Prompts und `notifications/tools/list_changed`). Antwortet ein Server mit `2026-07-28`, `2025-11-25`, `2025-06-18`, `2025-03-26` oder `2024-11-05`, uebernimmt der Client die verhandelte Version und setzt ab `2025-06-18` den Header `MCP-Protocol-Version`.
- **IDE-MCP-Server** unterstuetzt `2025-11-25`, `2025-06-18`, `2025-03-26`, `2024-11-05` (sowie `2026-07-28` ueber `MCP-Protocol-Version`). Bei unbekannter Client-Version antwortet der Server specconform mit seiner hoechsten unterstuetzten Version (`2025-11-25`).

### 2.2 Ehrliche Bewertung von `rmcp` vs. eigenem Tauri-freien Crate `crates/dc-mcp`

Das offizielle Rust-SDK `rmcp` (v3.x) implementiert primär die stateless `2026-07-28`-Variante (ohne `Mcp-Session-Id` und globale `GET`-SSE-Streams) und zieht ca. 15+ transitive Crates (`axum`, `tower`, `hyper`, `schemars`, `chrono`, `oauth2`, `tracing`, `rmcp-macros`, `process-wrap`) in den Workspace. Fuer Dev Commander ergibt sich ein klares Problem:
1. Gaengige lokale Agenten (Claude Code, Codex, Cursor, VS Code) und reale MCP-Server sprechen ueberwiegend `2025-11-25` / `2025-06-18` / `2025-03-26` / `2024-11-05` mit `Mcp-Session-Id` und `GET /mcp` SSE-Stream.
2. Wir brauchen direkte Kontrolle ueber konstante Zeitvergleiche beim Bearer-Token, strikte `Origin`-Pruefung gegen DNS-Rebinding, HTTPS-only-OAuth-Redirects (mit Loopback-Ausnahme), Streaming-Byte-Limits auf allen HTTP-Antworten, Secret-Redaction, interaktive Freigabe-Gates pro Schreib-Tool, OS-Keychain-Anbindung (`credentials.rs`) und `ts-rs`-IPC-Typgenerierung.
3. Alle benoetigten Bausteine (`tokio`, `reqwest` mit `rustls-tls`/`stream`, `serde`, `serde_json`, `sha2`, `getrandom`, `ts-rs`, `futures-util`) sind bereits im Workspace vorhanden.

**Entscheidung (E1):** Auslagerung der kompletten MCP-Server-, MCP-Client-, OAuth-2.1-, Config-Import- und `dc mcp`-Bridge-Logik in ein neues, reines, Tauri-freies Crate **`crates/dc-mcp`** ohne zusaetzliche Drittanbieter-Crates. `crates/dc-ai` haengt von `dc-mcp` ab und re-exportiert die oeffentlichen Typen rueckwaertskompatibel; `crates/dc-cli` haengt direkt von `dc-mcp` ab (schlank, ohne `dc-ai`/`rusqlite`).

---

## 3. Architektur & Modulgrenzen

```text
crates/dc-core  <--  crates/dc-mcp  <--  crates/dc-ai  <--  crates/dc-acp
                          ^                                       ^
                          |                                       |
                     crates/dc-cli                    apps/ide/src-tauri
                     (`dc mcp` bridge)                (mcp_commands.rs + IdeMcpHost)
                                                                  ^
                                                                  | Tauri 2 IPC + Channels
                                                       packages/ide-workbench/src/ai
                                                       apps/ide/src/app/workbench
```

### 3.1 Module in `crates/dc-mcp`

| Modul | Verantwortung |
|---|---|
| `models.rs` | Alle MCP-Client-, IDE-Server-, OAuth-, Elicitation-, Prompt-, Resource-, Approval- und Import-DTOs mit `#[derive(ts_rs::TS)]` & `camelCase`. |
| `security.rs` | `constant_time_eq`, 256-Bit-CSPRNG-Token (`getrandom`), strenge `Origin`-Validierung, HTTPS-only URL-Pruefung (Loopback-Ausnahme), `${VAR}`-Expansion ohne Secret-Leaks, Secret-Redaction, `McpSecretStore`-Trait, atomisches Lockfile mit Unix-`0600`, SHA-256-Signatur & persistenter Projekt-Approval-Store (`mcp_project_approvals.json`). |
| `server.rs` | Echter Streamable-HTTP IDE-MCP-Server auf `127.0.0.1:0` (`/mcp`: `POST`, `GET` SSE, `DELETE`), Session-/Client-Tracking, Live-Call-Log (Ringpuffer), Freigabe-Gate (`oneshot`), `IdeMcpHost`-Trait (Tauri-frei), Lockfile-Lifecycle inkl. `Drop`-Cleanup, Client-Snippet-Generator (Claude Code, Codex, Cursor, VS Code, `.mcp.json`). |
| `oauth.rs` | MCP OAuth 2.1 + PKCE (`S256`), RFC 9728 Protected Resource Metadata, RFC 8414 / OIDC Authorization Server Metadata, RFC 7591 Dynamic Client Registration, lokaler Loopback-Callback-Listener (`127.0.0.1:0/callback`), Token-Austausch & Refresh, Keychain-Speicherung ueber `McpSecretStore`. |
| `config_import.rs` | Confined Reader fuer `.mcp.json` und `.vscode/mcp.json` im Workspace, Scanner fuer Claude Desktop & Cursor MCP-Konfigurationen (Vorschau + manuelle Bestaetigung). |
| `client.rs` | Upgegradeter `McpClientManager`: Stdio & Streamable HTTP (`POST` + Hintergrund-`GET`-SSE-Stream + `DELETE`), Versionsverhandlung (`2025-11-25`..`2024-11-05`), OAuth 2.1 + statische Custom-Header + Bearer + `${VAR}`, `tools/*`, `resources/*`, `prompts/*`, `elicitation/create`, `notifications/tools/list_changed`, Streaming-Byte-Limit (`8 MiB`), Projekt-Server-Hash-Pruefung & Restricted-Mode-Sperre. |
| `bridge.rs` | Echte `dc mcp`-Stdio-zu-Streamable-HTTP-Bruecke inkl. Lockfile-Discovery (`<config_dir>/ide-mcp-server.json` oder `--lockfile`/`DC_MCP_LOCKFILE`), JSON-RPC-Weiterleitung (`POST` + SSE-`GET`-Relay), sauberem `DELETE` bei EOF. |

---

## 4. IDE-MCP-Server: Transport, Discovery & Live-Tool-Inventar

### 4.1 Transport & Sicherheit
- **Bindung:** Ausschliesslich `TcpListener::bind("127.0.0.1:0")`. Keine Wildcard- oder LAN-Bindung.
- **Authentifizierung:** 32 Byte CSPRNG-Token (64 Hex-Zeichen), geprueft per `Authorization: Bearer <token>` mit Konstantzeit-Vergleich (`constant_time_eq`). Fehlendes/falsches Token -> `401 Unauthorized` + `WWW-Authenticate: Bearer realm="dev-commander-ide"`.
- **DNS-Rebinding-Schutz (`Origin`):** Fehlt der `Origin`-Header (CLI/HTTP-Clients wie `dc mcp` oder curl), wird der Request erlaubt. Ist `Origin` gesetzt, werden ausschliesslich explizite Loopback-Origins (`http://127.0.0.1[:port]`, `http://localhost[:port]`, `http://[::1][:port]`, `tauri://localhost`, `https://tauri.localhost`) akzeptiert; alle anderen Origins (inkl. `null` und fremde Domains) werden mit `403 Forbidden` abgelehnt.
- **Discovery-Lockfile:** Atomisch geschrieben nach `<app_config_dir>/ide-mcp-server.json` mit strikten Rechten `0600` auf Unix (enthaelt `pid`, `port`, `url`, `token`, `protocolVersion`, `workspaceRoot`, `startedAt`). Wird beim Server-Stopp, im `Drop`-Guard und im Tauri `RunEvent::Exit` sauber entfernt.
- **ACP-Verdrahtung:** `acp_commands.rs` uebergibt beim Start einer ACP-Sitzung automatisch den laufenden Endpunkt (`IdeMcpServerEndpoint::Http { name: "Dev Commander IDE", url, headers: { Authorization: "Bearer <token>" } }`).

### 4.2 Live-Tool-Inventar (alle live ueber `IdeMcpHost`, kein Snapshot)

Alle Dateipfade laufen durch `dc_core::resolve_confined_path` und `dc_ai::AiIgnoreRules` (`.dcaiignore` / `.aiignore`). Alle Ausgaben werden ueber `redact_secrets_in_text` bereinigt.

| Tool-Name | Kategorie | Modus | Engine / Quelle |
|---|---|---|---|
| `ide_get_open_files` | Editor | Read-Only (Default aktiv) | `BackendState::editors` (`dc-editor-core`) |
| `ide_get_active_file` | Editor | Read-Only (Default aktiv) | `BackendState::editors` + `editor_order` |
| `ide_get_selection` | Editor | Read-Only (Default aktiv) | `EditorSession` Selektion & Caret |
| `ide_get_buffer_content` | Editor | Read-Only (Default aktiv) | `EditorSession` Rope (inkl. ungespeicherter Aenderungen!) |
| `ide_open_file` | Editor | Read-Only (Default aktiv) | Confined Navigation + Event an WebView + LSP-Sync |
| `ide_show_diff` | Editor | Read-Only (Default aktiv) | Visuelle Diff-Vorschau an WebView (kein Disk-Write) |
| `ide_get_diagnostics` | Sprache | Read-Only (Default aktiv) | `LspOrchestrator` (Push + Pull Diagnostics) |
| `ide_go_to_definition` | Sprache | Read-Only (Default aktiv) | `LspOrchestrator::merged_locations(Definition)` |
| `ide_find_references` | Sprache | Read-Only (Default aktiv) | `LspOrchestrator::merged_locations(References)` |
| `ide_get_symbols` | Sprache | Read-Only (Default aktiv) | `LspOrchestrator` + Tree-sitter / `dc-index` |
| `ide_get_hover` | Sprache | Read-Only (Default aktiv) | `LspOrchestrator::hover` |
| `ide_search_workspace` | Projekt | Read-Only (Default aktiv) | `dc-index` (`WorkspaceIndexStore` FTS5 + Symbole) |
| `ide_list_run_configs` | Projekt | Read-Only (Default aktiv) | `dc_core::load_run_configurations` + `scan_workspace_packages` |
| `ide_git_status` | Git | Read-Only (Default aktiv) | `dc-git::GitRepo::status` (`.dcaiignore`-gefiltert) |
| `ide_git_diff` | Git | Read-Only (Default aktiv) | `dc-git::GitRepo` Working-Tree / File Diff |
| `ide_git_log` | Git | Read-Only (Default aktiv) | `dc-git::GitRepo::log_commits` (begrenzt) |
| `ide_git_blame` | Git | Read-Only (Default aktiv) | `dc-git::GitRepo::blame_file` |
| `ide_debug_get_state` | Debug | Read-Only (Default aktiv) | `DebugSessionRegistry` (Sessions, Breakpoints, Stack, Variablen) |
| `ide_rename_symbol` | Sprache | **Write (Opt-In + Trust + Freigabe)** | `LspOrchestrator::rename` + atomisches Apply + Buffer-Reload |
| `ide_format_document` | Sprache | **Write (Opt-In + Trust + Freigabe)** | `LspOrchestrator::formatting` + Buffer/Disk-Update |
| `ide_run_tests` | Projekt | **Execute (Opt-In + Trust + Freigabe)** | `dc-test::run_tests_streaming` |
| `ide_git_stage` | Git | **Write (Opt-In + Trust + Freigabe)** | `dc-git::GitRepo::stage_file` |
| `ide_git_commit` | Git | **Write (Opt-In + Trust + Freigabe)** | `dc-git::GitRepo::commit` |
| `ide_debug_evaluate` | Debug | **Execute (Opt-In + Trust + Freigabe)** | `dc-debug::DapClient::evaluate` |

**Freigabe- und Trust-Regeln:**
- Standardmaessig `allow_write_tools = false`: nur die 18 lesenden Tools werden in `tools/list` publiziert und bei `tools/call` zugelassen.
- Schreibende/ausfuehrende Tools erfordern dreifache Absicherung:
  1. `allow_write_tools == true` (vom Nutzer aktiviert; Aenderung emittiert `notifications/tools/list_changed` ueber aktive `GET`-SSE-Streams).
  2. Workspace ist **Trusted** (`is_workspace_trusted` -> im Restricted Mode immer strikt mit `-32001` abgelehnt!).
  3. Interaktive **Freigabe im UI** (`IdeMcpServerEvent::ApprovalRequested` -> Modal-Dialog -> `mcp_ide_server_respond_approval`). Bei Ablehnung oder Timeout wird das Tool nicht ausgefuehrt und mit Status `denied` im Call-Log protokolliert.

---

## 5. MCP-Client-Upgrade: OAuth 2.1, Streaming, Prompts, Elicitation & Projekt-Sicherheit

1. **OAuth 2.1 + PKCE:**
   - Entdeckt Protected Resource Metadata (`/.well-known/oauth-protected-resource`) und Authorization Server Metadata (`/.well-known/oauth-authorization-server` / `/.well-known/openid-configuration`).
   - Unterstuetzt dynamische Client-Registrierung (RFC 7591) sowie statische `clientId`.
   - Erzeugt PKCE-Verifier (`getrandom`, 32 Bytes) + `S256`-Challenge + CSRF-`state`, bindet lokalen Loopback-Callback (`127.0.0.1:0/callback`), liefert die `authorizationUrl` fuer den Browser-Flow und speichert das resultierende Token-Paar (`access_token`, `refresh_token`, `expires_at_epoch_secs`) verschluesselt im OS-Keychain ueber `credentials.rs` (`OsKeyringStore`, Account-Key `DC_MCP_OAUTH_<HASH>`).
   - Bei Ablauf oder `401` wird automatisch per `refresh_token` erneuert; erst danach wird Re-Authentifizierung gemeldet.
2. **Header & `${VAR}`-Expansion:**
   - Custom-Header (`headers: BTreeMap<String, String>`) und Bearer-Tokens koennen `${ENV_VAR}`-Platzhalter enthalten, die erst zur Laufzeit im Transport aufgeloest werden (nie im Klartext auf Disk oder in Logs/Fehlermeldungen).
3. **Streamable HTTP GET-SSE & Live-Events:**
   - Nach `initialize` oeffnet der HTTP-Client (wenn vom Server unterstuetzt) einen Hintergrund-`GET`-SSE-Stream (mit `MCP-Protocol-Version`, `Mcp-Session-Id`, `Authorization`).
   - Eingehende `notifications/tools/list_changed` (ueber Stdio oder SSE) aktualisieren `cached_tools` live via `tools/list` und pushen `McpClientEvent::ToolsListChanged` an das Frontend.
   - Eingehende `elicitation/create`-Requests (Form- oder URL-Mode) pushen `McpClientEvent::ElicitationRequested` an das Frontend, warten auf `mcp_respond_elicitation` und senden die JSON-RPC-Antwort (`accept`/`decline`/`cancel` + `content`) an den Server zurueck.
4. **Resources & Prompts als Chat-Slash-Kommandos:**
   - `resources/list` + `resources/read` und `prompts/list` + `prompts/get` sind vollstaendig verdrahtet.
   - Im AI-Chat-Composer oeffnet ein fuehrendes `/` ein Autocomplete fuer alle Prompts laufender MCP-Server (`/mcp:<server>:<prompt>`). Beim Ausfuehren ruft die IDE `mcp_get_prompt` auf und uebernimmt den generierten Prompt in die Chat-Eingabe / -Nachricht.
5. **Projekt-Konfigurationen & Import:**
   - Liest `.mcp.json` (Workspace-Root) und `.vscode/mcp.json` confined ein.
   - **Projekt-MCP-Sicherheit:** Jeder Projekt-Server erhaelt einen deterministischen SHA-256-Hash ueber `(transport, command, args, url, env, headers)`. Er startet **niemals** im Restricted Mode und **niemals** ohne explizite, pro Workspace+Hash persistierte Nutzer-Bestaetigung (`mcp_approve_project_server`). Aendert ein Repo-Commit Command oder Args, passt der Hash nicht mehr und eine erneute Bestaetigung ist zwingend noetig.
   - Import-Scanner fuer Claude Desktop und Cursor zeigt erkannte Server zunaechst zur Vorschau; erst nach Bestaetigung werden sie in `mcp_servers.json` uebernommen.

---

## 6. IPC-Vertraege & Security-Registrierung

Alle neuen Tauri-Commands in `apps/ide/src-tauri/src/mcp_commands.rs` (keiner akzeptiert `config_dir`!):

| Command | Trust-Guard (`DANGEROUS_COMMANDS`) | Beschreibung |
|---|---|---|
| `mcp_ide_server_status` | Read-Only | Aktueller Status des IDE-MCP-Servers (Port, URL, Clients, Write-Flag, Lockfile-Pfad). |
| `mcp_ide_server_start` | `require_trusted_workspace_or_active` wenn `allow_write_tools` | Startet IDE-MCP-Server auf `127.0.0.1:0` (Standard: read-only). |
| `mcp_ide_server_stop` | Read-Only / Safe | Stoppt IDE-MCP-Server und entfernt Lockfile. |
| `mcp_ide_server_set_write_tools` | **DANGEROUS** (`require_trusted_workspace_or_active`) | Aktiviert/deaktiviert schreibende IDE-Tools + emittiert `notifications/tools/list_changed`. |
| `mcp_ide_server_subscribe` | Read-Only | Channel-Stream fuer Live-Events (`StatusChanged`, `ClientConnected`, `CallLogged`, `ApprovalRequested`, `OpenFileRequested`, `ShowDiffRequested`). |
| `mcp_ide_server_call_log` | Read-Only | Liefert das aktuelle Call-Log des IDE-MCP-Servers. |
| `mcp_ide_server_respond_approval` | **DANGEROUS** (bei `approved == true`) | Beantwortet eine offene Freigabe-Anfrage (Ablehnen funktioniert auch im Restricted Mode). |
| `mcp_ide_server_client_config` | Read-Only | Generiert Client-Konfigurationssnippet fuer Claude Code, Codex, Cursor, VS Code oder `.mcp.json`. |
| `mcp_subscribe_client_events` | Read-Only | Channel-Stream fuer `ToolsListChanged`, `ElicitationRequested`, `ServerStatusChanged`. |
| `mcp_list_prompts` | Read-Only | Ruft `prompts/list` fuer einen laufenden MCP-Server auf. |
| `mcp_get_prompt` | **DANGEROUS** (`require_trusted_workspace`) | Ruft `prompts/get` mit Argumenten auf. |
| `mcp_respond_elicitation` | Read-Only / Safe | Sendet Nutzerentscheidung (`accept`/`decline`/`cancel`) fuer `elicitation/create`. |
| `mcp_oauth_start` | **DANGEROUS** (`require_trusted_workspace`) | Startet OAuth-2.1-PKCE-Flow fuer einen Remote-MCP-Server. |
| `mcp_oauth_logout` | Read-Only / Safe | Loescht gespeicherte OAuth-Tokens aus dem OS-Keychain. |
| `mcp_discover_project_servers` | Read-Only | Liest `.mcp.json` & `.vscode/mcp.json` inkl. Approval-Status. |
| `mcp_approve_project_server` | **DANGEROUS** (`require_trusted_workspace`) | Persistiert explizite Nutzer-Freigabe fuer `(workspace, serverId, sha256)`. |
| `mcp_scan_external_imports` | Read-Only | Scannt Claude Desktop & Cursor Konfigurationen zur Vorschau. |
| `mcp_import_external_servers` | **DANGEROUS** (`require_trusted_workspace_or_active`) | Uebernimmt ausgewaehlte externe Server in `mcp_servers.json`. |

Alle Commands werden synchron in `lib.rs`, `command_manifest.rs`, `permissions/main-ide.toml` (NICHT `detached-editor.toml`), `scripts/check-ipc-wiring.mjs` (`DANGEROUS_COMMANDS` & `forbiddenInDetached`), `trust.rs` (Restricted-Mode-Tests) und `export_ipc_types.rs` (`ts-rs` + Fixtures) eingetragen.

---

## 7. Test- & Verifikationsplan

1. **Rust-Integrationstests IDE-MCP-Server (`crates/dc-mcp/tests/ide_server_integration.rs`):**
   - Echter HTTP-MCP-Client & echte `dc mcp`-Stdio-Bridge verbinden sich ueber Loopback & Lockfile mit dem IDE-Server.
   - Verhandeln Protokollversion, rufen `ide_get_diagnostics`, `ide_open_file`, `ide_get_buffer_content`, `ide_git_status`, `ide_debug_get_state` gegen einen echten Test-Host auf.
   - Fehlendes/falsches Bearer-Token -> `401 Unauthorized`; fremder `Origin`-Header -> `403 Forbidden`; Bindung strikt `127.0.0.1`.
   - Schreibendes Tool (`ide_rename_symbol`) ohne Opt-In abgelehnt; im Restricted Mode abgelehnt; bei Opt-In + Trusted + Approval-Deny abgelehnt; bei Opt-In + Trusted + Approval-Allow ausgefuehrt + Call-Log verifiziert.
   - `GET /mcp` SSE liefert `notifications/tools/list_changed` beim Umschalten von `allow_write_tools`.
2. **Rust-Integrationstests MCP-Client (`crates/dc-mcp/tests/client_upgrade_integration.rs`):**
   - OAuth 2.1 + PKCE komplett gegen lokalen Loopback-Auth-Server (RFC 9728 + RFC 8414 + DCR + PKCE S256 + Callback + Token-Keychain + Refresh bei 401/Ablauf).
   - Custom-Header & `${ENV}`-Expansion ohne Secret-Leaks.
   - `resources/list` + `resources/read`, `prompts/list` + `prompts/get`, `elicitation/create` (Form & URL Mode), `notifications/tools/list_changed` (Live-Refresh), Versionsverhandlung (`2025-11-25` & Fallback `2024-11-05`).
   - `.mcp.json` / `.vscode/mcp.json` Discovery, Hash-Approval-Pflicht, Tamper-Erkennung bei geaendertem Command, strikte Sperre im Restricted Mode.
3. **Desktop-E2E (`e2e/desktop/mcp-server-client.spec.ts` gegen echten Tauri-Build ohne `SKIP_BUILD`):**
   - Statusleisten-Indikator zeigt aktiven IDE-MCP-Server (`MCP: :<port>`), Discovery-Lockfile existiert im isolierten `configDir` (`0600` auf Unix).
   - Echter HTTP-MCP-Client prueft `401` bei falschem Token, `403` bei fremdem `Origin`, `initialize`, `tools/list`, Live-`tools/call` (`ide_get_open_files` / `ide_get_diagnostics` / `ide_open_file`), Eintrag im UI-Call-Log, verbundenen Client in der Liste und "MCP-Konfiguration kopieren".
   - MCP-Client-Verbindung aus dem UI gegen einen lokalen Test-MCP-Server mit Prompts & Resources, inkl. Prompt-Slash-Kommando im AI-Chat.
4. **Manueller Check (`dc mcp`):**
   - Echte Ausfuehrung des kompilierten `dc mcp`-Binaries ueber stdin/stdout gegen einen laufenden IDE-/Test-MCP-Server (Protokoll unten in Abschnitt 8 nach Abschluss ergaenzt).
   - Dokumentierter Hinweis auf den manuellen Eigentuemer-Check mit Claude Code im externen Terminal (ohne kostenpflichtige automatische API-Calls).

---

## 8. Manueller Verifikationsbericht (`dc mcp`)

### 8.1 Durchgefuehrter realer lokaler End-to-End-Lauf (`dev-commander-ide` <-> `dc mcp`)

Am 2026-12-08 wurden das kompilierte Desktop-Binary (`target/debug/dev-commander-ide`) und die kompilierte CLI-Bruecke (`target/debug/dc mcp --lockfile <pfad>`) ohne kostenpflichtige API-Calls echt gegeneinander ueber stdin/stdout und die atomisch erzeugte `0600`-Lockfile getestet:

```text
[LOCKFILE] /var/folders/.../dc-manual-mcp-u3w6gX/ide-mcp-server.json mode=0600 url=http://127.0.0.1:60249/mcp protocol=2025-11-25
[RESP 1 initialize] {"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-11-25","capabilities":{"tools":{"listChanged":true},"resources":{"listChanged":false}},"serverInfo":{"name":"dev-commander-ide","version":"1.0.0"}}}
[RESP 2 tools/list] count=18 sample=ide_get_open_files, ide_get_active_file, ide_get_selection, ide_get_buffer_content, ide_open_file, ide_show_diff
[RESP 3 tools/call ide_get_diagnostics] {"jsonrpc":"2.0","id":3,"result":{"content":[{"type":"text","text":"{\n  \"total\": 0,\n  \"diagnostics\": []\n}"}],"structuredContent":{"total":0,"diagnostics":[]},"isError":false}}
[BRIDGE EXIT] code=0 stderr=""
```

Beobachtung:
- `dev-commander-ide` startet den IDE-MCP-Server beim App-Start im Read-Only-Modus (`18` Werkzeuge) auf `127.0.0.1:0` und legt die Lockfile mit Modus `0600` an.
- `dc mcp` liest die Lockfile, fuehrt den Streamable-HTTP-Handshake (`MCP-Protocol-Version: 2025-11-25`, `Mcp-Session-Id`, `Authorization: Bearer ...`) durch, leitet JSON-RPC-Anfragen ueber stdin/stdout verlustfrei weiter und beendet sich nach `EOF` mit Exit-Code `0` und leerem `stderr`.

### 8.2 Ausstehender manueller Eigentuemer-Check (externes Terminal mit Claude Code)

Um keine kostenpflichtigen Cloud-API-Aufrufe automatisch auszuloesen, steht der abschliessende manuelle Abnahme-Check durch den Eigentuemer im externen Terminal noch aus:
1. Dev Commander Desktop starten und ein Projekt oeffnen.
2. In der Statusleiste auf `MCP :<port>` klicken -> **"Copy MCP Config"** fuer **Claude Code** (`claude mcp add dev-commander -- dc mcp`) ausfuehren.
3. In einem externen Terminal `claude` starten, `/mcp` pruefen (`dev-commander` verbunden) und eine Abfrage stellen (z. B. *"Welche Dateien sind in Dev Commander geoeffnet und welche Diagnostics liegen vor?"*).
4. Im Dev-Commander-Popover verifizieren, dass `claude-code` unter **Connected Clients** und die aufgerufenen Tools unter **Recent Tool Calls** erscheinen.
5. Danach Prompt `014` in `prompts/README.md` von `In Abnahme` auf `Erledigt` setzen und nach `prompts/done/` verschieben.
