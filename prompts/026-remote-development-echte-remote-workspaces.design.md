# Design-Dokument - Prompt 026: Remote Development (Echte Remote-Workspaces ueber SSH, Dev Containers und WSL)

> **Status:** Verbindliches Design vor Implementierung
> **Abhaengigkeiten geprueft:** `009`, `018`, `021` liegen vollstaendig erledigt in `prompts/done/`.
> **Betroffene Bereiche:** `crates/dc-core`, `crates/dc-remote`, neuer Crate `crates/dc-remote-server` (`dc-server`), `crates/dc-ai`, `crates/dc-acp`, `apps/ide/src-tauri`, `packages/ide-workbench`, `apps/ide`, `.github/workflows/ci.yml`, `e2e/desktop/`.

---

## 1. Ist-Zustand-Abgleich (im Code verifiziert)

Vor jeder Aenderung wurde der tatsaechliche Code-Stand geprueft:

| Bereich | Befund im Code | Luecke fuer Prompt 026 |
|---|---|---|
| `crates/dc-remote` | `ssh.rs` (1.564 Zeilen, Cap 1.565) enthaelt OpenSSH-Config-Parser (`Include`, `Match`, First-Match-Wins), `list_sftp_dir_live`, `SshTunnelManager` und `build_ssh_terminal_command` mit `--`-Trennung. `devcontainer.rs` (1.057 Zeilen, Cap 1.058) enthaelt JSONC-Parser, `discover_devcontainers`, `plan_devcontainer_startup` (Trust-Gate fuer 6 Hooks, `features`, `mounts`, `runArgs`) und `start_devcontainer_live` (`devcontainer up` + `docker run`-Fallback). | Kein kopfloser Remote-Server, kein multiplexter Kanal, kein Bootstrap/Upload mit SHA-256 & Versionsabgleich, kein Reconnect mit Dirty-Buffer-Schutz, kein WSL-Support, keine automatische Port-Weiterleitung, keine Recent-Remote-Projects-Persistenz. |
| `crates/dc-core/src/security.rs` | Persistiert `workspace-trust.json` atomisch und normalisiert lokale Pfade ueber `PathBuf`/`canonicalize` (`1.809` Zeilen, Cap `1.810`). | Keine kanonische Normalisierung und Autoritaets-Isolation fuer Remote-Trust-URIs (`remote://ssh/<host>/<path>`, `remote://devcontainer/<id>/<path>`, `remote://wsl/<distro>/<path>`). |
| `apps/ide/src-tauri` | `BackendState` bindet direkt lokale Engines (`editors`, `pty`, `lsp`, `debug_registry`, `test_registry`, `acp_manager`, `ai_registry`, `active_workspace_root`). `platform_wave4_commands.rs` (998 Zeilen) bietet `remote_list_ssh_hosts_live`, `remote_list_sftp_dir_live`, `remote_start_ssh_tunnel`, `remote_start_devcontainer_live`. | Keine "Backend-Verbindung"-Abstraktion (`Local` vs. `Remote`). Alle Datei-, Editor-, Such-, Terminal-, Git-, LSP-, Test-, Debug-, Ports-, Agent- und ACP-Commands laufen stets lokal. |
| `crates/dc-ai` & `crates/dc-acp` | `AgentToolHost` abstrahiert bereits LSP/Test/Git-Tools; Dateisystem- und Shell-Tools (`read_file`, `grep`, `glob`, `edit_file`, `write_file`, `run_command`) greifen in `agent_loop.rs` noch direkt lokal zu. `dc-acp` startet lokale Subprozesse ueber `AcpChildProcess::spawn` und besitzt bereits ein reales Test-Binary `dc-fake-acp-agent`. | Eingebauter Agent kann Datei-/Shell-Tools noch nicht auf einem Remote-Server ausfuehren (bei lokalem LLM-Aufruf/Keychain); ACP-Agenten koennen noch nicht auf dem Remote-Ziel gestartet und durch den Remote-Kanal getunnelt werden. |
| `packages/ide-workbench/src/remote/` | `remote-k8s-panel.component.ts` (1.299 Zeilen, Cap 1.300) zeigt in Nicht-Desktop-Umgebungen noch ein `"Offline Preview"`-Badge (Zeilen 64-71); `remote-workspace.service.ts` (1.291 Zeilen, Cap 1.292) schaltet nur lokale UI-Signals (`transportMode`) um. | Kein Remote-Folder-Picker, kein Reconnect-Dialog mit Dirty-Buffer-Schutz, keine Recent Remote Projects, kein WSL-Tab, kein echter Remote-Workspace-Status in der Statusleiste; `"Offline Preview"`-Badge muss ersatzlos entfallen. |
| `apps/ide` Bundle & Groessengrenzen | Initial-Bundle liegt bei `1,48 MB` (`maximumWarning: 1.48MB`, `maximumError: 1.5MB`). `editor_commands.rs` (2.818/2.819), `lsp_commands.rs` (1.254/1.255), `platform_wave4_commands.rs` (998/1.000) haben kaum/keinen Zeilen-Spielraum. | Alle neuen Rust-Module muessen in neuen Dateien `< 1.000` Zeilen landen; neue UI-Dialoge muessen konsequent lazy ueber `@defer` + eigene Subpath-Entrypoints geladen werden (`0` Bytes im Initial-Bundle). |

---

## 2. Architekturentscheidungen (E1 - E9)

### E1: Kopfloser `dc-server` statt Remote-FS-Only
- **Entscheidung:** Neuer Tauri-freier Crate `crates/dc-remote-server` liefert das kopflose Binary **`dc-server`**, das exakt dieselben Kerncrates wie die lokale Desktop-App nutzt (`dc-core`, `dc-editor-core`, `dc-git`, `dc-shell`, `dc-lsp`, `dc-test`, `dc-debug`, `dc-ai`, `dc-acp`, `dc-index`).
- **Begruendung:**
  - Multi-MB-Dateien, Rope-Strukturen, Tree-sitter-ASTs, `node_modules`, Git-Objekte, Compiler, Language Server, Test-Runner, Debugger und ACP-Agenten bleiben lokal auf dem Zielhost.
  - Ueber den Kanal fliessen ausschliesslich kleine, begrenzte JSON-RPC-Frames (`ViewportFrame`, inkrementelle Edits, gestreamte PTY-/LSP-/Search-/Test-/ACP-Events) - voll kompatibel mit dem Prompt-021-Latenzbudget (1 IPC pro Tastendruck, 0 Volltext-Transfers).
  - Kein zusaetzlicher TCP-Port muss auf dem Remote-Host geoeffnet werden: aller Kontroll- und Event-Verkehr laeuft ueber einen einzigen authentifizierten `stdin`/`stdout`-Kanal (`ssh -T`, `docker exec -i`, `wsl.exe -d <distro> --` oder direkter stdio-Transport fuer lokale Tests).

### E2: Zuerst "Backend-Verbindung"-Abstraktion ohne Verhaltensaenderung
- **Entscheidung:** Einfuehrung einer expliziten Schicht `BackendConnectionManager` (`apps/ide/src-tauri/src/backend_connection.rs`) in `BackendState` und `BackendConnectionService` in Angular (`apps/ide/src/app/core/backend/backend-connection.service.ts`).
- **Zustaende:** `Local` (Default, 1-ns `AtomicBool`-Fast-Path mit `0` Overhead fuer lokale Workspaces) oder `Remote(Arc<RemoteSessionHandle>)`.
- **Schrittfolge:** Commit 1 fuehrt die Abstraktion im `Local`-Modus ein (100% unveraendertes Bestandsverhalten); darauffolgende Commits aktivieren die Remote-Weiterleitung pro Subsystem.

### E3: Multiplextes Wire-Protokoll (`dc-remote::protocol`)
- **Transport-Framing:** Newline-delimited JSON (NDJSON) mit explizitem Protokoll-Sentinel-Feld `"dcRemoteFrame": 1` und harter Frame-Groessengrenze (`16 MiB`).
- **Warum NDJSON mit Sentinel?** Ueber `ssh` koennen Login-Shells (`.bashrc`, MOTD) beliebige Zeilen vor dem Start von `dc-server` auf `stdout` schreiben. Der Client verwirft sicher alle Vorlauf-Zeilen bis zur ersten gueltigen `Ready`-Zeile mit `"dcRemoteFrame": 1`.
- **Envelope-Typen:**
  - `Ready { protocolVersion, serverVersion, os, arch, pid, workspaceRoot, capabilities }`
  - `Request { id, method, params }`
  - `Response { id, ok, result?, error? }` (exakter `dc_core::DcError`-Vertrag)
  - `Event { stream, sessionId, payload }` (multiplexte Push-Streams: `shell`, `search`, `lsp`, `test`, `debug`, `acp`, `ports`, `lifecycle`)
  - `Cancel { requestId }`
- **Methoden-Vertrag (analog lokaler IPC):**
  - `sys.*`: `handshake`, `ping`, `set_trust`, `list_dirs`, `shutdown`
  - `fs.*`: `read_directory_tree`, `read_text_file`, `read_text_file_safe`, `write_text_file`, `create_entry`, `rename_entry`, `delete_entry`, `list_workspace_files`
  - `editor.*`: `open_file`, `create_buffer`, `close_buffer`, `get_frame`, `get_text`, `apply_edit`, `apply_multi_edit`, `undo`, `redo`, `set_caret`, `set_selections`, `move_carets`, `save_file`, `rehydrate_buffer`, `list_buffers`, `search`
  - `search.*`: `workspace`, `replace`
  - `git.*`: `status`, `log_graph`, `branches`, `stage`, `unstage`, `commit`, `diff_file`, `gutter_hunks`, `push`, `pull`, `fetch`, `blame`
  - `shell.*`: `detect_profiles`, `spawn`, `write`, `resize`, `signal`, `close`
  - `lsp.*`: `list_statuses`, `start_server`, `stop_server`, `diagnostics`, `hover`, `completion`, `definition`, `references`, `document_symbols`, `format`
  - `test.*`: `discover`, `run`, `run_structured`
  - `debug.*`: `detect_adapters`, `load_launch_configs`, `start_session`, `stop_session`
  - `ports.*`: `detect_listening`
  - `agent_tool.*`: `execute`
  - `acp.*`: `list_agents`, `start_session`, `send_prompt`, `cancel_prompt`, `respond_permission`, `set_mode`, `set_config_option`, `stop_session`, `list_sessions`

### E4: Bootstrap, SHA-256-Pruefsumme & Versionsabgleich
- **Versionierung:** `REMOTE_PROTOCOL_VERSION: u32 = 1`, `SERVER_VERSION = env!("CARGO_PKG_VERSION")`.
- **Ablauf bei Verbindung:**
  1. Ziel-Plattform ermitteln (`uname -s` / `uname -m` ueber SSH/`docker exec`/WSL -> kanonisches Zielpaar `linux-x86_64`, `linux-aarch64`, `darwin-aarch64`, `darwin-x86_64`, `windows-x86_64`).
  2. Lokales passendes `dc-server`-Binary aufloesen (`DC_REMOTE_SERVER_BIN` / Plattform-Cache unter `app_config_dir()/remote-servers/<version>/<os>-<arch>/dc-server` / Sibling-Binary bei gleicher Plattform) und lokale SHA-256-Pruefsumme berechnen (`sha2::Sha256`).
  3. Zielpfad auf Remote: `~/.dev-commander/server/<version>/dc-server` + Sidecar `.sha256`.
  4. Pruefen ob Binary auf Ziel existiert, Version exakt passt und Remote-SHA-256 identisch ist.
  5. Bei fehlendem Binary, kaputter Pruefsumme oder **Versionskonflikt** (`VersionMismatch { client_version, server_version }`): automatischer Upload ueber den jeweiligen Transport (SSH-stdin-Stream in Temp-Datei -> `sha256sum`/`shasum` Pruefung -> `chmod 700` -> atomisches `mv`; Dev Container via `docker cp` + Pruefsumme; WSL via `wsl -d <distro>` Kopie + Pruefsumme). Schlaegt die Pruefsumme fehl, bricht der Bootstrap fail-closed ab und loescht die Temp-Datei.
  6. Nach Start prueft `sys.handshake` erneut `protocolVersion` und `serverVersion`; ein erkannter Konflikt loest kontrolliertes Upgrade & Neustart aus (wenn `allow_version_upgrade: true`).

### E5: Heartbeat, Verbindungsabbruch & Verlustfreies Reconnect (Dirty-Buffer-Re-Hydration)
- **Heartbeat:** Hintergrund-Task sendet `sys.ping` in konfigurierbarem Intervall (Default `10 s`, Timeout `5 s`) und ueberwacht `stdout`-EOF.
- **Dirty-Buffer-Schutz:** Bei jeder remote ausgefuehrten Buffer-Mutation (`editor_apply_edit`, `editor_apply_multi_edit`, `editor_undo`, `editor_redo`, `editor_create_buffer`) spiegelt der lokale Client inkrementell einen begrenzten Dirty-Buffer-Snapshot (`RemoteDirtyBufferSnapshot`: `buffer_id`, `path`, `content`, `language`, `caret_line`, `caret_col`, `revision`, `dirty`) in den lokalen Speicher (und bereinigt ihn bei `editor_save_file` / `editor_close_buffer`).
- **Wiederverbindung (`remote_reconnect_workspace`):**
  1. Transport wird sauber neu gestartet (inkl. Versions-/Bootstrap-Check).
  2. Alle zwischengespeicherten Dirty-Buffer werden atomisch ueber `editor.rehydrate_buffer` im neuen `dc-server` wiederhergestellt (exakter Text, `dirty = true`, Caret-Position, Buffer-ID bleibt stabil fuer das Frontend!).
  3. Zuvor aktive Port-Weiterleitungen werden automatisch wieder aufgebaut.
  4. `RemoteLifecycleEvent::Reconnected { restored_buffers, restored_ports }` informiert die UI; der Reconnect-Dialog schliesst sauber ohne Datenverlust.

### E6: Ziele (SSH, Dev Container, WSL) & Automatische Port-Weiterleitung
- **SSH:** Nutzt `~/.ssh/config` (`load_default_ssh_hosts`), SSH-Agent, `ProxyJump` (`-J`), `IdentityFile` (`-i`), `Port` (`-p`) und optionale isolierte Config (`-F` fuer Tests). Strikte Argument-Validierung gegen Option-Injection (`-oProxyCommand=...`, Steuerzeichen, Whitespace, fuehrendes `-`) und konsequente `--`-Trennung.
- **Dev Container:** Parst `.devcontainer/devcontainer.json` (inkl. `features`, `postCreateCommand`, `forwardPorts`, `remoteEnv`, `mounts`, `runArgs`), erzwingt Workspace Trust (ueber `plan_devcontainer_startup` + `require_trusted_workspace`), startet ueber `devcontainer up` oder `docker run`-Fallback und startet `dc-server` im Container per `docker exec -i`.
- **WSL (Windows):** Neues Modul `crates/dc-remote/src/wsl.rs` parst `wsl.exe --list --verbose` (inkl. korrekter UTF-16LE-Dekodierung), validiert Distro-Namen strikt gegen Argument-Injection und verbindet ueber `wsl.exe -d <distro> -- <server>`. Auf macOS/Linux liefert `remote_list_wsl_distros` ehrlich eine leere Liste ohne Fehler.
- **Auto-Port-Forwarding + Ports-Monitor:**
  - Hintergrund-Scanner ruft periodisch `ports.detect_listening` auf `dc-server` ab (und uebernimmt `devcontainer.json` `forwardPorts`).
  - Neue Ports auf dem Zielsystem werden automatisch lokal auf `127.0.0.1:<local_port>` weitergeleitet (SSH: `SshTunnelManager` `-L`, Konflikt-Ausweichung auf freien lokalen Port; DevContainer/WSL: lokale Weiterleitung / gemappte Host-Ports).
  - `core_detect_listening_ports` integriert aktive Remote-Port-Weiterleitungen nahtlos in den bestehenden **Ports-Monitor** (`Services > Ports`), inklusive lokal oeffenbarer `http://127.0.0.1:<local_port>`-URL.

### E7: Agenten auf dem Zielsystem (Built-in Agent & ACP-Agenten)
- **Built-in Agent (`crates/dc-ai` + `apps/ide/src-tauri`):**
  - **Geheimnis-Invariante:** Alle API-Keys verbleiben ausschliesslich lokal im OS-Keychain (`OsKeyringStore`). Alle HTTP-Aufrufe an Claude/OpenAI/Gemini/Ollama gehen vom lokalen Client (`AiHttpTransport`) aus. Es werden **niemals** API-Keys an `dc-server` uebertragen.
  - Erweiterung von `AgentToolHost` um eine optionale Remote-Dispatch-Methode `execute_workspace_tool(...)` (Default `None` = unveraendertes lokales Verhalten). Wenn ein Remote-Workspace aktiv ist, liefert `RemoteAgentToolHost` echte Ergebnisse direkt von `dc-server` (`agent_tool.execute`): `read_file`, `grep`, `glob`, `list_files`, `search_workspace`, `codebase_search`, `edit_file`, `write_file`, `run_command`, `get_command_output`, `stop_command`, `get_diagnostics`, `find_references`, `go_to_definition`, `git_status`, `git_diff`, `run_tests`.
  - Auf `dc-server` gelten ausnahmslos: Pfad-Confinement (`resolve_confined_path`), `.dcaiignore`/`.aiignore`, Secret-Redaction (`redact_agent_secrets`), OS-Sandbox (`execute_in_sandbox`) und Workspace-Trust-Pruefung.
- **ACP-Agenten (`crates/dc-acp` + `dc-server`):**
  - Wenn ein Remote-Workspace aktiv ist, routen `acp_list_agents`, `acp_start_session`, `acp_send_prompt`, `acp_cancel_prompt`, `acp_respond_permission`, `acp_set_mode`, `acp_set_config_option`, `acp_stop_session`, `acp_list_sessions` auf `dc-server`.
  - `dc-server` startet den ACP-Agent-Prozess direkt auf dem Zielsystem (z. B. innerhalb eines Dev Containers als Sandbox) ueber `dc_acp::AcpSessionManager` + `RemoteServerAcpHost` (gekoppelt an Remote-Editor-Buffer, Remote-LSP, Remote-PTY, Remote-Trust) und tunnelt alle `AcpEvent`-Meldungen ueber den einen Remote-Kanal zurueck zur lokalen UI (`Channel<AcpEvent>`).

### E8: Sicherheitsdesign & Remote Workspace Trust
- **Kanonische Remote-Trust-URIs (`crates/dc-core/src/remote_trust.rs`):**
  - Formate:
    - `remote://ssh/<host>/<abs_path>`
    - `remote://devcontainer/<id>/<abs_path>`
    - `remote://wsl/<distro>/<abs_path>`
  - Strikte Validierung: erlaubte Schemas (`ssh`, `devcontainer`, `wsl`), nicht-leere Authority ohne Steuerzeichen/Whitespace/Slashes, lexikalische Normalisierung ohne `..`-Ausbruch ueber Authority-Grenzen.
  - Vererbung strikt innerhalb derselben `(scheme, authority)`-Einheit (`remote://ssh/host-a/` vererbt auf `remote://ssh/host-a/srv/app`, **niemals** auf `remote://ssh/host-b/...` oder `remote://ssh/host-a2/...`).
  - Explizite Sperre (`revoke_trust`) ueberschreibt vertraute Elternpfade und propagiert live `sys.set_trust(false)` an einen verbundenen `dc-server`.
- **Doppelte Durchsetzung (Defense-in-Depth):**
  1. Lokale Tauri-IPC-Ebene (`require_trusted_workspace` / `require_trusted_workspace_or_active` gegen den autoritativen OS-Trust-Store in Rust; `config_dir` niemals als IPC-Parameter).
  2. `dc-server` prueft bei jeder Schreib-, Exec-, Terminal-, Git-Commit/Push-, LSP-Start-, Test-, Debug-, Agent-Exec- und ACP-Anfrage `state.is_trusted()` und lehnt bei `false` fail-closed mit `DcErrorCode::PermissionDenied` ab.
  3. `dc-server` prueft fuer alle Datei- und Suchoperationen striktes Workspace-Confinement inkl. Symlink-Ausbruchsschutz (`resolve_confined_path`).

### E9: UI, Barrierefreiheit & Bundle-Budget
- **Entfernung "Offline Preview":** Das `"Offline Preview"`-Badge in `RemoteK8sPanelComponent` wird vollstaendig entfernt. Alle Zustaende (keine SSH-Hosts, keine Dev Container, WSL nur auf Windows, keine Recent Remote Projects) werden ehrlich dargestellt.
- **Statusleiste (`WorkbenchStatusBarComponent`):** Zeigt aktiven Transport & Zustand (`Local`, `SSH: <host>`, `Dev Container: <name>`, `WSL: <distro>`, plus Verbindungszustand `Connected` / `Reconnecting` / `Disconnected`) ueber existierende `--dc-*`-Tokens (0 hardcoded Farben). Klick oeffnet den Remote-Ordner-Dialog bzw. das Remote-Panel.
- **Lazy Dialoge ueber `@defer` (0 Bytes im Initial-Bundle):**
  - `RemoteFolderPickerDialogComponent` (`packages/ide-workbench/src/remote/remote-folder-picker-dialog.component.ts`): Nativer `<dialog>` mit `showModal()`, `aria-labelledby`, `overscroll-behavior: contain` (gemaess Modern Web Guidance), Host-/DevContainer-/WSL-Auswahl, Verzeichnis-Browser (`remote_browse_host_dirs`), Remote-Trust-Status + Trust-Aktion, sowie **Zuletzt geoeffnete Remote-Projekte** (persistiert, ehrlicher leerer Zustand).
  - `RemoteReconnectDialogComponent` (`packages/ide-workbench/src/remote/remote-reconnect-dialog.component.ts`): Nativer `<dialog>` mit `showModal()`, erscheint bei Verbindungsabbruch, zeigt geschuetzte ungespeicherte Buffer, Reconnect-Button, Status/Fehlermeldung und Disconnect-Option.
- **Modularitaet & Groessenlimits:** Neue Dialoge und Helper liegen in eigenen Dateien `< 600` Zeilen; `remote-k8s-panel.component.ts` und `remote-workspace.service.ts` wachsen nicht ueber ihre Allowlist-Caps (ausgelagerte Hilfsmodule halten beide stabil bzw. kleiner).

---

## 3. Neue Tauri IPC-Commands & Verdrahtungsmatrix

Alle 13 neuen Commands in `apps/ide/src-tauri/src/remote_commands.rs` (0 `config_dir`-Parameter):

| Command | Trust-Guard (`DANGEROUS_COMMANDS`) | `detached-editor.toml` verboten | Input / Output |
|---|---|---|---|
| `remote_connection_status` | Read-Only | Ja | `()` -> `RemoteConnectionStatusDto` |
| `remote_subscribe_events` | Read-Only | Ja | `onEvent: Channel<RemoteLifecycleEvent>` -> `()` |
| `remote_list_recent_projects` | Read-Only | Ja | `()` -> `Vec<RemoteRecentProject>` |
| `remote_remove_recent_project` | Lokal Config | Ja | `id: String` -> `Vec<RemoteRecentProject>` |
| `remote_list_wsl_distros` | Read-Only | Ja | `()` -> `Vec<WslDistroInfo>` |
| `remote_connect_workspace` | **JA (`require_trusted_workspace`)** | **JA** | `request: RemoteConnectRequest` -> `RemoteConnectionStatusDto` |
| `remote_disconnect_workspace` | Lifecycle Stop | Ja | `()` -> `RemoteConnectionStatusDto` |
| `remote_reconnect_workspace` | **JA (`require_trusted_workspace`)** | **JA** | `()` -> `RemoteReconnectResult` |
| `remote_browse_host_dirs` | **JA (`require_trusted_workspace`)** | **JA** | `target: RemoteTargetSpec, path: String` -> `Vec<RemoteDirEntry>` |
| `remote_bootstrap_server` | **JA (`require_trusted_workspace`)** | **JA** | `target: RemoteTargetSpec, forceUpgrade: bool` -> `RemoteBootstrapReport` |
| `remote_list_forwarded_ports` | Read-Only | Ja | `()` -> `Vec<RemotePortForwardInfo>` |
| `remote_forward_port` | **JA (`require_trusted_workspace_or_active`)** | **JA** | `remotePort: u16, localPort: Option<u16>` -> `RemotePortForwardInfo` |
| `remote_stop_forwarded_port` | Lifecycle Stop | Ja | `remotePort: u16` -> `bool` |

Jeder Command wird vollstaendig eingetragen in:
1. `apps/ide/src-tauri/src/lib.rs` (`tauri::generate_handler!`)
2. `apps/ide/src-tauri/src/command_manifest.rs` (`APP_COMMANDS`)
3. `apps/ide/src-tauri/permissions/main-ide.toml` (NICHT `detached-editor.toml`)
4. `scripts/check-ipc-wiring.mjs` (`DANGEROUS_COMMANDS` + `forbiddenInDetached`)
5. `apps/ide/src-tauri/src/trust.rs` / `remote_commands.rs` Restricted-Mode-Tests
6. `apps/ide/src-tauri/src/bin/export_ipc_types.rs` (`ts-rs` Export + Fixture) & `apps/ide/src/app/ipc-contract-generated.spec.ts`

---

## 4. Test- und Verifikationsplan

1. **Rust Unit Tests (`crates/dc-core`, `crates/dc-remote`, `crates/dc-remote-server`, `apps/ide/src-tauri`):**
   - Remote-Trust-URI-Normalisierung, Traversal-Abwehr, Authority-Isolation, Vererbung & Revoke.
   - SSH-Argument-Injection-Abwehr, ProxyJump, `--`-Trennung.
   - WSL UTF-16LE-Parsing & Distro-Validierung.
   - Bootstrap SHA-256-Pruefung (gueltig & manipuliert), Plattform-Mapping, Versionskonflikt-Erkennung & automatisches Upgrade.
   - Recent Remote Projects atomische Persistenz & ehrlicher leerer Zustand.
   - Restricted-Mode-Tests fuer alle neuen gefaehrlichen Remote-Tauri-Commands.
2. **Rust-Prozess-Integrationstests (`crates/dc-remote-server/tests/remote_e2e.rs` - laufen IMMER in `pnpm rust:test`):**
   - Startet das echte kompilierte `dc-server`-Binary ueber stdio gegen ein isoliertes `TempDir`-Workspace:
     - Handshake, Versionskonflikt-Erkennung (`--simulate-version 0.0.1` -> Mismatch -> Upgrade/Start mit korrekter Version).
     - Datei oeffnen, inkrementell editieren, ViewportFrame pruefen, speichern, Symlink-Escape blockieren.
     - Workspace-Suche (`search.workspace`) mit Streaming-Treffern.
     - Terminal PTY (`shell.spawn`, Befehl ausfuehren, Output empfangen, schliessen).
     - LSP-Diagnose ueber echten JSON-RPC-LSP-Prozess auf `dc-server` -> Diagnose-Event beim Client.
     - Git-Commit (`git.status`, `git.stage`, `git.commit`, `git.log_graph`) im echten Temp-Repo.
     - Built-in Agent Remote-Tools (`read_file`, `grep`, `edit_file`, `run_command`, `.dcaiignore`, Secret-Redaction, 0 API-Keys auf Server).
     - ACP-Agent auf `dc-server` (`dc-fake-acp-agent`) mit getunnelten `AcpEvent`s.
     - Verbindungsabbruch (Kill des `dc-server`-Prozesses mit ungespeichertem Buffer) -> Reconnect -> Re-Hydration -> Save -> exakte Bytes auf Platte verifiziert!
     - Trust-Blockierung (`trusted = false` blockiert Write, Shell, Git-Commit, LSP-Start, Test-Run, Agent-Exec, ACP).
3. **Echte Container-Integrationstests (`crates/dc-remote-server/tests/container_integration.rs` + `.github/workflows/ci.yml`):**
   - Startet (a) einen echten OpenSSH-Server im Docker-Container (Key-Auth, eigenes temp `ssh_config`, echte `ssh`-Verbindung, automatischer Upload/SHA-256-Bootstrap + voller Workflow) und (b) einen echten Dev Container (`docker run` + `docker exec`, `devcontainer.json`, `postCreateCommand`-Trust-Pruefung, voller Workflow).
   - Laeuft als eigener Linux-CI-Job (`remote-container-integration`) in `.github/workflows/ci.yml` und lokal (prueft Docker-Verfuegbarkeit + kompatibles Linux-`dc-server`-Binary; falls auf macOS Docker laeuft, bauen wir das Linux-Binary in `rust:1-bookworm` oder fuehren den echten Container-Test vollstaendig aus!).
4. **Frontend-Tests (Vitest):**
   - `apps/ide/src/app/remote-workspace-prompt026.spec.ts`
   - `apps/ide/src/app/ipc-contract-generated.spec.ts` (Vertragstest #37)
5. **Echter Tauri-Desktop-E2E (`e2e/desktop/remote-workspace.spec.ts`, ohne `SKIP_BUILD`):**
   - Gegen frisch gebautes Tauri-2-Binary + `dc-server`: kein `"Offline Preview"`, Trust-Blockierung vor Freigabe, Remote-Verbindung + Statusbar-Indikator, Datei oeffnen/editieren/Reconnect ohne Buffer-Verlust/speichern im Remote-Workspace, Remote-Suche/Git/Terminal, sauberes Trennen.
6. **Vollstaendige Gates:**
   - `pnpm ipc:types:generate` (0 Diff)
   - `pnpm check` (inkl. `boundaries:check`, `ipc:check`, `build:all`, `test`, `rust:fmt`, `rust:lint`, `rust:test`, `perf:gate`)
   - `cargo check -p dev-commander-ide --release` & `cargo check -p dc-remote-server --release`
   - `pnpm test:e2e:desktop`
