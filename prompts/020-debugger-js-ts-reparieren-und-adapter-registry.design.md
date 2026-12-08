# Design: Prompt 020 - Debugger (JS/TS reparieren, Adapter-Registry, Python/Java/Go)

> **Prompt:** `prompts/020-debugger-js-ts-reparieren-und-adapter-registry.md`
> **Abhaengigkeiten:** `009` (`prompts/done/009-ehrliche-desktop-ui-und-security-haertung.md`), `010` (`prompts/done/010-real-tauri-e2e-und-test-wahrheit.md`) - beide vorhanden und abgeschlossen.
> **Verifiziert am:** 2026-12-08 direkt im Code und auf dem Zielsystem.

---

## 1. Ist-Abgleich im Code & auf dem Zielsystem

### 1.1 Code-Verifikation
Die Befunde aus `prompts/ANALYSE-2026-12.md` (B2) und `prompts/020-*.md` wurden im aktuellen Code vollstaendig bestaetigt und ergaenzt:

1. **TCP vs. stdio Transport-Bruch (`crates/dc-debug/src/launch.rs:758-773`, `client.rs:204`, `debug_test_http_commands.rs:191-233`):**
   - `vscode-js-debug` (`dapDebugServer.js 0`) wird als TCP-Server-Kommando entdeckt, aber in `debug_start_session` ueber `DapClient::spawn_stdio` gestartet.
   - `debug_start_session` behandelt ausserdem `request == Attach && port.is_some()` als rohe `DapClient::connect_tcp(host:port)`-Verbindung - bei Node `--inspect` (`port: 9229`) spricht Port 9229 jedoch CDP/WebSocket, nicht DAP. Ein direkter TCP-Attach an einen laufenden DAP-Server darf nur ueber `debugServer` (Standard-VS-Code-Attribut) oder echte DAP-Ports erfolgen; Node/Chrome-Attach muss den Adapter starten und DAP `attach` senden.
2. **Deadlock im DAP-Handshake (`debug_test_http_commands.rs:282-301`):**
   - `debug_start_session` wartet synchron auf `client.launch(&expanded).await?`, BEVOR `client.configuration_done().await` gesendet wird.
   - Laut verifiziertem `microsoft/vscode-js-debug` (`src/dapDebugServer.ts:95-110`: `await configurationDone.promise`) und `debugpy` antwortet `launch`/`attach` erst **nach** `configurationDone`. Das fuehrt garantiert zum 15s-Timeout-Deadlock.
3. **`startDebugging` ohne Child-Session (`client.rs:1454-1470`):**
   - Der Reverse-Request `startDebugging` wird mit `{}` bestaetigt, erzeugt aber keine zweite TCP-Verbindung mit `__pendingTargetId` und keine Kind-Sitzung im Backend-Registry oder im UI. `vscode-js-debug` fuehrt jeden JS/TS-Prozess (Main, Worker, Child Process) ueber genau diese Kind-Sitzung aus.
4. **`runInTerminal` ohne `dc-shell` (`client.rs:1486-1575`):**
   - `handle_run_in_terminal_reverse_request` startet `std::process::Command` kopflos mit `Stdio::null()` statt ueber `dc-shell::PtyManager` im integrierten Terminal.
5. **Fehlende Adapter-Arten, Discovery-Luecken & fehlende Registry (`models.rs:11-18`, `launch.rs:716-845`):**
   - `DebugAdapterKind` kennt nur `Node`, `Browser`, `CodeLldb`, `LldbDap`, `Gdb`, `Mock` - kein `Python` (`debugpy`), kein `Go` (`delve`), kein `Java` (`java-debug`/`jdtls`).
   - VS Code Desktop liefert `ms-vscode.js-debug` nur mit `src/extension.js` (ohne `dapDebugServer.js`) aus; `~/.vscode/extensions/ms-vscode.js-debug-*` ist selten vorhanden.
   - Auf macOS liegt `lldb-dap` unter `/Applications/Xcode.app/Contents/Developer/usr/bin/lldb-dap` (via `xcrun --find lldb-dap`), nicht im Standard-`PATH`, und wird daher bisher nicht gefunden.
   - Keine datengetriebene Adapter-Registry mit Version-Pinning, SHA-256-Verifikation, Bestaetigungs- & Trust-Fluss.
6. **Frontend-/IPC-Luecken fuer echte Sitzungen:**
   - `TauriDebugBackend.startSession` (`tauri-domain-backends.ts:2031-2055`) uebergibt `config.extra` nicht im Wire-Payload - `skipFiles`, `outFiles`, `resolveSourceMapLocations`, `justMyCode`, `mode`, `module` gehen beim IPC-Aufruf verloren!
   - `debug_start_session` setzt `VariableExpansionContext.file = None`, sodass `${file}`, `${relativeFile}`, `${fileDirname}` nie expandiert werden; `cargo`-Build-Specs (`parse_cargo_artifact_executable`), `preLaunchTask` und `compounds` werden nicht ausgefuehrt.
   - `DebugService.handleStreamedDebugEvent` setzt bei asynchronem `stopped`-Event nur `sessionState = 'paused'`, ohne Threads/StackFrames/Scopes/Variablen/Inline-Werte nachzuladen.
   - `DebugService.applySnapshot` laedt keine `inlineValues` nach (Rust `DapClient::snapshot()` liefert `inline_values: Vec::new()`).
   - `DebugService.toggleExceptionFilter` synchronisiert nicht ueber DAP `setExceptionBreakpoints`.
   - `DebugService.evaluateHover` hat keinen Aufrufer - Hover DataTips sind nicht an den Editor verdrahtet.
   - `IdeWorkbenchController.onPackageScriptRun` (`ide-workbench.controller.ts:4091`) ignoriert `req.debug`; `onDebugTestNode` (`ide-workbench.controller.ts:3685`) startet `.spec.ts` roh mit `node` statt Vitest und `.rs` roh mit `lldb` statt `cargo test --no-run`.
   - `ProfilerPanelComponent` (`profiler-panel.component.ts:67-72, 360-505`) zeigt `Disassembly` und `Hex Memory` bedingungslos an, auch wenn kein Adapter aktiv ist oder `supportsDisassembleRequest`/`supportsReadMemoryRequest` false sind.

### 1.2 Lokal installierte Werkzeuge (Host-Verifikation)
- `node`: `/usr/local/bin/node` (`v24.21.0`)
- `python3`: `/usr/local/bin/python3` (`3.10.11`) + gebuendeltes `debugpy 1.8.20` in `~/.vscode/extensions/ms-python.debugpy-2026.6.0-darwin-arm64/bundled/libs`
- `lldb-dap`: `/Applications/Xcode.app/Contents/Developer/usr/bin/lldb-dap` (LLVM 21.0.0 via `xcrun --find lldb-dap`)
- `rustc`/`cargo`: `1.100.0`
- `java`: OpenJDK 19 (`/usr/bin/java`)
- Lokal nicht vorinstalliert: standalone `vscode-js-debug` (`dapDebugServer.js`), `codelldb`, `dlv`, `jdtls`.

---

## 2. Architektur-Entscheidungen

### E1: Dualer DAP-Transport (`Stdio` & `TcpServer` / `TcpAttach`)
In `crates/dc-debug`:
- Neuer Enum `AdapterTransportKind { Stdio, TcpServer, TcpAttach }` (serialisiert `camelCase`, `ts_rs::TS`) auf `DetectedDebugAdapter`.
- **`TcpAdapterServer`** (`crates/dc-debug/src/transport.rs`):
  - Startet einen Adapter-Serverprozess (z. B. `node dapDebugServer.js 0 127.0.0.1`, `codelldb --port 0`, `dlv dap --listen=127.0.0.1:0`).
  - Liest parallel `stdout` und `stderr` mit Startup-Timeout (15s) und erkennt verifizierte Port-Banner:
    - `Debug server listening at <host>:<port>` (`vscode-js-debug`, inkl. IPv4/IPv6 `[::1]:port` und `localhost:port`)
    - `DAP server listening at: <host>:<port>` (`dlv dap`)
    - `Listening on port <port>` (`codelldb`, implizit `127.0.0.1:<port>`)
    - Generisches Fallback-Muster fuer `listening (on|at) ... <port>` sowie explizites Port-Argument bei `port > 0` mit TCP-Retry-Loop.
  - Leitet alle weiteren `stdout`/`stderr`-Zeilen des Server-Prozesses in den Event-Stream (`DebugEvent::Output`) weiter, damit Abstuerze/Diagnosen sichtbar bleiben.
  - Verbindet den ersten `TcpStream` (und spaetere Child-Connections) mit Connect-Timeout (5s, Retry bei kurzem Bind-Race).
  - Der Server-Prozess lebt im `TcpAdapterServer`-Handle unabhaengig von einzelnen `DapClient`-Verbindungen und wird erst beim Beenden des Eltern-Sitzungsbaums sauber terminiert.

### E2: Deadlock-freier universeller DAP-1.60-Handshake
In `DapClient::perform_handshake(...)`:
1. Event-Broadcast **vor** `initialize` abonnieren, um fruehe `initialized`-Events (`vscode-js-debug`) sicher aufzufangen.
2. `initialize` senden und `DapCapabilities` speichern (`supportsStartDebuggingRequest: true`, `supportsRunInTerminalRequest: true`, `supportsMemoryReferences: true`, `supportsVariableType: true`, `supportsVariablePaging: true`, `supportsInvalidatedEvent: true`).
3. `launch` bzw. `attach` als nicht-blockierendes `PendingRequest` (`send_request_handle`) auf die Leitung schreiben.
4. Auf `DebugEvent::Initialized` warten (`tokio::select!` gegen `launch_rx` und Timeout):
   - Bricht sofort ab, falls `launch`/`attach` mit Fehler antwortet.
   - Faellt nach kurzer Grace-Period fort, falls ein Adapter `launch` erfolgreich beantwortet, ohne `initialized` vorab zu senden.
5. Sobald `initialized` eingetroffen ist:
   - `setBreakpoints` fuer alle Dateien mit aktiven Breakpoints senden.
   - `setExceptionBreakpoints` mit den aktivierten (und vom Adapter unterstuetzten) Filtern senden.
   - Wenn `caps.supports_configuration_done_request`: `configurationDone` senden und Antwort abwarten.
6. Offenes `launch_rx` abwarten und Antwort pruefen; State-Update auf `Running` ueber `state_epoch`-Guard (ueberschreibt niemals ein bereits eingetroffenes `Stopped`).

### E3: Sitzungsbaum & Reverse-Requests (`startDebugging` + `runInTerminal`)
Neues Tauri-freies Modul `crates/dc-debug/src/session_manager.rs`:
- **`DebugSessionManager`** verwaltet:
  - Alle aktiven Sitzungen (`session_id -> ManagedSession`) mit `parent_session_id: Option<String>` und `child_session_ids: Vec<String>`.
  - Optionales `Arc<TcpAdapterServer>` pro Wurzel-Sitzung (fuer Child-Verbindungen und sauberes Herunterfahren).
  - Gemeinsamen Breakpoint- und Exception-Filter-Stand pro Sitzungsbaum (damit Breakpoints vor und waehrend des Laufs auf Eltern- und Kind-Sitzungen synchronisiert werden).
  - Einheitlichen `broadcast::Sender<DebugEvent>`, ueber den alle Events von Eltern- und Kind-Sitzungen ueber einen einzigen Tauri `Channel<DebugEvent>` gestreamt werden.
- **`startDebugging` Reverse-Request** (gem. DAP-Spezifikation & `dapDebugServer.ts:163-206`):
  - Wird im Reader-Task des `DapClient` asynchron (`tokio::spawn`, blockiert niemals die Reader-Loop!) an `DebugSessionManager` delegiert.
  - Der Manager liest `arguments.request` (`"launch"` | `"attach"`) und `arguments.configuration` (inkl. `__pendingTargetId` unveraendert!).
  - Oeffnet eine neue TCP-Verbindung zur Server-Adresse der Eltern-Sitzung (`TcpAdapterServer::addr`), erzeugt eine neue Kind-`DapClient`-Instanz mit neuer `session_id` und `parent_session_id = Some(parent_id)`, registriert sie am Eltern-Knoten, emittiert `DebugEvent::SessionStarted { session }`, bestaetigt den Reverse-Request mit leerer DAP-Erfolgsantwort (`success: true`, ohne Pflicht-Body gem. DAP-Spec) und fuehrt den vollstaendigen universellen Handshake inkl. Breakpoint- und Exception-Sync fuer das Kind aus.
  - Unterstuetzt rekursiv Enkel-Sitzungen (z. B. Worker Threads, Child Processes).
  - Beenden der Eltern-Sitzung (`terminate`/`disconnect`/`stop`) beendet zuerst rekursiv alle Kind-Sitzungen, dann die Eltern-Sitzung, dann den `TcpAdapterServer` und schliesst zugehoerige `runInTerminal`-PTY-Sitzungen.
- **`runInTerminal` Reverse-Request** (gem. DAP-Spezifikation):
  - Ueber Trait `TerminalRunner` (Tauri-frei in `dc-debug`) abstrahiert.
  - In `apps/ide/src-tauri` ueber `DcShellTerminalRunner` an `BackendState.pty` (`dc_shell::PtyManager`) angebunden:
    - Prueft Workspace Trust fuer `cwd` (`require_trusted_workspace`)!
    - Startet eine echte PTY-Session via `PtyManager::spawn_session(SpawnShellRequest { command, args, cwd, env, cols: 120, rows: 32, profile_id: None })`.
    - Streamt PTY-Ausgaben als `DebugEvent::Output { category: Stdout, ... }` und emittiert `DebugEvent::RunInTerminal { session_id, terminal_session_id, title, command, cwd, pid }`.
    - Liefert spezifikationskonform `{ "processId": pid }` (auf `<= i32::MAX` geprueft) als DAP-Response zurueck.
    - Schliesst die PTY-Session beim Beenden des Debug-Sitzungsbaums.

### E4: Datengetriebene Adapter-Registry & verifizierter Installer
Neue Module in `crates/dc-debug`:
- **`crates/dc-debug/data/adapters.json`** (via `include_str!`):
  Datengetriebene Manifest-Tabelle mit gepinnten Versionen, verifizierten Lizenzen, Zielplattform-Artefakten, offiziellen HTTPS-URLs, SHA-256-Pruefsummen und Entrypoint-Pfaden:
  1. `vscode-js-debug` (`v1.140.1`, MIT) -> `js-debug-dap-v1.140.1.tar.gz`, SHA-256 `c72fab31bcbfdce6ad1f42adfd28eff8d4681dd3b03b5e2e6f9e72e6f9927faf`, Entrypoint `js-debug/src/dapDebugServer.js`, deckt `Node` (Node/TS/Vitest/Deno/Bun) und `Browser` (Chrome/Edge) ab.
  2. `debugpy` (`1.8.22`, MIT) -> PyPI universal wheel `debugpy-1.8.22-py2.py3-none-any.whl`, SHA-256 `a9e9d3550e15ca479c59333e90845029190531f0cacfedab3b815a57bd913947`, Entrypoint `debugpy/adapter/__main__.py` (gestartet via `PYTHONPATH=<dir> python3 -m debugpy.adapter`).
  3. `codelldb` (`v1.12.3`, MIT) -> plattformspezifische GitHub-Release-VSIX (`darwin-arm64`, `darwin-x64`, `linux-x64`, `linux-arm64`, `win32-x64`), alle mit verifizierten SHA-256-Digests, Entrypoint `extension/adapter/codelldb[.exe]`.
  4. `lldb-dap` (System/LLVM/Xcode, `Apache-2.0 WITH LLVM-exception`) -> System-Discovery (`PATH` + macOS `xcrun --find lldb-dap` / Xcode / CommandLineTools), `supportsAutoInstall: false` mit klarem Installationshinweis.
  5. `delve` (`v1.27.2`, MIT) -> plattformspezifische GitHub-Release-Archive (`darwin_arm64`, `darwin_amd64`, `linux_amd64`, `linux_arm64`, `windows_amd64`), alle mit verifizierten SHA-256-Digests, Entrypoint `dlv[.exe]`, gestartet als `dlv dap --listen=127.0.0.1:0`.
  6. `java-debug` (`0.60.0` / server plugin `0.53.2`, MIT Extension / EPL-1.0 Server Plugin, zusammen mit `eclipse.jdt.ls` EPL-2.0) -> Open VSX `vscjava.vscode-java-debug-0.60.0.vsix`, SHA-256 `f09ebe358a7b08b3c17b21b8d8207b0649acad120eb6f1604dc4f15379f59d66`, Entrypoint `extension/server/com.microsoft.java.debug.plugin-0.53.2.jar` als `jdtls`-Bundle.
- **Sicherer Installer (`crates/dc-debug/src/installer.rs`):**
  - Installiert ausschliesslich in `<app_config_dir()>/debug-adapters/<id>/<version>/` (in Rust bestimmt; **niemals** ein Caller-`config_dir`-Parameter!).
  - Nur HTTPS in Produktion (Loopback-HTTP nur im expliziten Test-Konstruktor).
  - Streaming-Download mit Groessenlimit (128 MiB), Fortschritts-Channel (`DebugAdapterInstallProgress`), strikter SHA-256-Pruefung **vor** dem Entpacken (Mismatch -> sofortiger Abbruch + Loeschen der Staging-Datei), Zip-Slip-/Tar-Slip-Schutz (kein `..`, keine absoluten Pfade, keine entweichenden Symlinks), atomarem Staging-Rename und Lockfile `installed-adapters.json`.
  - **Trust- & Bestaetigungs-Fluss:**
    - `debug_install_adapter` und `debug_uninstall_adapter` stehen in `DANGEROUS_COMMANDS` (`scripts/check-ipc-wiring.mjs`) und rufen `require_trusted_workspace_or_active` auf -> im Restricted Mode strikt blockiert (`PermissionDenied`).
    - `debug_install_adapter` prueft `confirmed == true` (sonst `Cancelled`); die UI zeigt vor jedem Download einen nativen `<dc-modal-dialog>`-Bestaetigungsdialog mit Adapter-Name, Version, Lizenz, Download-URL, SHA-256-Pruefsumme und Zielverzeichnis.
- **Erweiterte lokale Erkennung (`launch.rs` + `registry.rs`):**
  - Reihenfolge je Adapter: IDE-managed (`<app_config_dir>/debug-adapters`) -> Workspace (`node_modules/.bin`, `.venv`) -> `PATH` -> Xcode/Toolchain (macOS `lldb-dap`) -> VS Code / Antigravity / Cursor Extensions (`ms-vscode.js-debug`, `ms-python.debugpy/bundled/libs`, `vadimcn.vscode-lldb`, `vscjava.vscode-java-debug`).
  - Bei `type: "lldb"` Fallback auf verfuegbares `lldb-dap`, falls `codelldb` nicht installiert ist.
  - `dc-lsp` bindet erkannte `com.microsoft.java.debug.plugin-*.jar`-Bundles in `jdtls` `initializationOptions.bundles` ein (nur im Trusted Mode) und erlaubt `workspace/executeCommand` (`vscode.java.startDebugSession`) fuer Java-Debug-Sitzungen.

### E5: Konfiguration, Null-Konfiguration & Komfort
- **`.vscode/launch.json` + `.dev-commander/launch.json`:**
  - `debug_start_session` akzeptiert `active_file: Option<String>` fuer `${file}`, `${relativeFile}`, `${fileDirname}`, `${fileBasename}`, `${fileBasenameNoExtension}`.
  - `preLaunchTask` wird vor dem Adapter-Start aufgeloest (`.vscode/tasks.json` / `.dev-commander/tasks.json` via `dc_core::load_workspace_tasks` oder `npm:`/`pnpm:`/`cargo:`-Kurzform) und ausgefuehrt; Fehler brechen den Start sauber ab.
  - `compounds` sind im Launch-Dropdown auswaehlbar und starten alle referenzierten Konfigurationen gemeinsam (`stopAll` wird beachtet).
  - `cargo`-Build-Konfigurationen fuehren `cargo <args> --message-format=json` aus und uebernehmen das kompilierte Binary ueber `parse_cargo_artifact_executable`.
  - `TauriDebugBackend.startSession` leitet `config.extra` (z. B. `skipFiles`, `outFiles`, `resolveSourceMapLocations`, `justMyCode`, `mode`, `module`, `autoAttachChildProcesses`) verlustfrei durch.
- **Null-Konfiguration Ende-zu-Ende:**
  - "Debug Current File" (`debug.currentFile` im Action Catalog, Run-Menue & Debug-Panel) fuer `.ts`/`.tsx`/`.js`/`.mjs`, `.py`, `.rs`, `.go`, `.java`.
  - "Debug npm Script" (im `NpmScriptsPanel` ueber den vorhandenen `Dbg`-Button -> `onPackageScriptRun` respektiert `req.debug === true`, plus Gutter-Debug-Button in `package.json`).
  - "Debug Test" sowohl aus dem **Test Explorer** (`onDebugTestNode` baut echte Vitest-/Cargo-Test-/pytest-/Go-Test-LaunchConfigs) als auch direkt aus dem **Editor-Gutter** (Gutter-Test-/Runnable-Marker in `<dc-super-editor>` mit Debug-Trigger fuer TS/JS-Tests, Rust `#[test]` und `fn main()`).
  - "Debug `cargo run` / `cargo test`" (`debug.cargoRun`, `debug.cargoTest` im Action Catalog, Debug-Panel & Rust-Editor-Gutter).
- **Source Maps, Exceptions, Inline-Werte & DataTips:**
  - `debug_set_exception_breakpoints` IPC-Command + automatischer Sync beim Start & Toggle.
  - Asynchrones `stopped`-Event und `applySnapshot` laden automatisch `debug_get_session_snapshot` (Threads, StackFrames, Scopes) + Variablen + `getInlineValues`.
  - `LspEditorIntelligenceProvider.provideHover` fragt bei pausierter Debug-Sitzung zuerst `DebugService.evaluateHover(expr)` ab und liefert ein echtes Debug-DataTip-Hover-Card (`[Debug] expr: type = value`).

### E6: Aufraeumen - Capability-Gating (Anforderung D)
- `DapCapabilities` (inkl. `supportsDisassembleRequest`, `supportsReadMemoryRequest`, `supportsWriteMemoryRequest`, `supportsSetVariable`, `supportsEvaluateForHovers`, `supportsDataBreakpoints`, `supportsFunctionBreakpoints`, `supportsConditionalBreakpoints`, `supportsHitConditionalBreakpoints`, `supportsLogPoints`, `supportsRestartRequest`, `supportsTerminateRequest`, `supportsInstructionBreakpoints`, `supportsSteppingGranularity`, `supportsLoadedSourcesRequest`, `supportsStepInTargetsRequest`, `supportsGotoTargetsRequest`) wird mit `ts_rs::TS` versehen und Teil von `DebugSessionSnapshot`.
- `DebugStackFrame` erhaelt `instruction_pointer_reference: Option<String>`, `DebugVariable` erhaelt `memory_reference: Option<String>`.
- `ProfilerPanelComponent` blendet die Unter-Tabs `Disassembly` und `Hex Memory` (und zugehoerige Aktionen) im Desktop-Modus strikt aus, solange keine aktive Debug-Sitzung `supportsDisassembleRequest` bzw. `supportsReadMemoryRequest` meldet. Wenn eine native Sitzung diese Faehigkeit meldet, koennen echte Disassembly- und Hex-Memory-Daten ueber `DebugService` geladen werden.

---

## 3. Neue / Geaenderte IPC-Vertraege & Sicherheit

Alle neuen Commands werden in `apps/ide/src-tauri/src/lib.rs`, `apps/ide/src-tauri/src/command_manifest.rs` (`APP_COMMANDS`), `apps/ide/src-tauri/permissions/main-ide.toml` und (fuer gefaehrliche Commands) `scripts/check-ipc-wiring.mjs` (`DANGEROUS_COMMANDS`) eingetragen. Kein Command besitzt einen `config_dir`-Parameter!

| Command | Dangerous / Trust | Beschreibung |
|---|---|---|
| `debug_list_adapter_registry` | Read-only | Listet alle Registry-Eintraege mit Version, Lizenz, SHA-256, Installations-/Erkennungsstatus. |
| `debug_install_adapter` | **Dangerous** (`require_trusted_workspace_or_active` + `confirmed == true`) | Laedt gepinntes Adapter-Artefakt herunter, prueft SHA-256, entpackt sicher in `app_config_dir()/debug-adapters/<id>/<ver>/`, streamt Fortschritt. |
| `debug_uninstall_adapter` | **Dangerous** (`require_trusted_workspace_or_active`) | Entfernt einen IDE-verwalteten Adapter sauber aus `app_config_dir()/debug-adapters/<id>/`. |
| `debug_list_sessions` | Read-only | Liefert aktuelle Snapshots aller aktiven Sitzungen (Sitzungsbaum: Parent + Kinder). |
| `debug_get_session_snapshot` | Read-only | Aktualisiert bei pausierter Sitzung Threads/Stack/Scopes (oder liest aktuellen Zustand) fuer eine ausgewaehlte `sessionId` (inkl. Kind-Sitzung). |
| `debug_set_exception_breakpoints` | Session-bound | Sendet DAP `setExceptionBreakpoints` an die aktive Sitzung und deren Kind-Sitzungen. |
| `debug_start_session` (erweitert) | **Dangerous** (`require_trusted_workspace_or_active`) | Zusaetzlich `active_file: Option<String>` und `exception_filters: Option<Vec<String>>`; unterstuetzt TCP-Server, Child-Sessions, `runInTerminal` via `dc-shell`, `cargo`-Build, `preLaunchTask`. |

Alle neuen/geaenderten DTOs (`AdapterTransportKind`, `DapCapabilities`, `DebugAdapterManifestArtifact`, `DebugAdapterRegistryStatus`, `DebugAdapterInstallProgress`, `DebugAdapterInstallResult`, erweitertes `DebugSessionSnapshot`, erweitertes `DebugAdapterKind`, erweitertes `AdapterDiscoverySource`, erweitertes `DetectedDebugAdapter`) erhalten `#[derive(ts_rs::TS)]`, werden in `export_ipc_types.rs` exportiert, per `pnpm ipc:types:generate` regeneriert und in `ipc-contract-generated.spec.ts` geprueft.

---

## 4. Testplan & Verifikation

1. **Rust-Fake-Adapter-Tests (`crates/dc-debug`):**
   - TCP-Server-Transport (Fake-Server druckt Port auf stdout, Client verbindet mit Timeout, volle DAP-Session).
   - Child-Sessions ueber `startDebugging` (Eltern-Session sendet `startDebugging` mit `__pendingTargetId`, Kind-Session verbindet sich ueber zweiten TCP-Kanal, empfangt Breakpoints, stoppt, Variablen/Evaluate auf Kind, Beenden des Eltern-Knotens beendet das Kind sauber).
   - `runInTerminal` Reverse-Request ueber `TerminalRunner` (inkl. `dc-shell::PtyManager`-Test mit echtem OS-Subprozess & `processId`-Rueckgabe).
   - Adapter-Absturz (unerwartetes Beenden/EOF markiert Sitzung als `Error`/`Terminated`, bricht offene Requests ohne Hang ab).
   - Adapter-Registry & Installer gegen lokalen Loopback-HTTP-Server: gueltige SHA-256 -> erfolgreiches Entpacken + Lockfile; falsche SHA-256 -> Abbruch ohne Dateien; Zip-Slip/Tar-Slip -> Abbruch; Restricted Mode & `confirmed=false` -> blockiert.
   - Zero-Config-Builder, `.vscode/launch.json` Variablen/Compounds/`preLaunchTask`, Cargo-Build-Aufloesung.
2. **Rust-Integrationstests mit echten lokalen Adaptern (`crates/dc-debug/tests/real_adapters.rs`):**
   - **Node/TS (`vscode-js-debug`)**: gegen echtes Node- und TypeScript-Source-Map-Skript (Breakpoint treffen, Step Over, Variablen lesen, Evaluate, Continue/Exit). Falls `vscode-js-debug` lokal nicht vorhanden ist, ehrlich als nicht ausgefuehrt markieren (niemals fake-gruen!).
   - **Python (`debugpy`)**: gegen echtes Python-Skript via lokal erkanntem `debugpy` (`ms-python.debugpy` oder System-`debugpy`) - Breakpoint, Step, Variablen, Evaluate.
   - **Rust (`lldb-dap`)**: kompiliertes Rust-Testbinary mit Debug-Symbolen ueber `/Applications/Xcode.app/Contents/Developer/usr/bin/lldb-dap` (via `xcrun`) - Breakpoint, Stack/Variablen, Continue.
   - **Go (`delve`) & Java (`java-debug`/`jdtls`)**: ehrlich pruefen und fehlende lokale Binaries transparent ausweisen.
3. **Frontend Vitest-Tests:**
   - `packages/ide-workbench/src/debug/debug.spec.ts`: Sitzungsbaum (Parent + Child), Adapter-Registry-Ansicht & Bestaetigungsdialog, Capability-Gating, Zero-Config-Launch-Builder, Exception-Filter-Sync, Inline-Werte & DataTips.
   - `packages/ide-workbench/src/profiler/profiler.spec.ts`: Disassembly- und Hex-Memory-Tabs sind ausgeblendet, wenn Adapter-Faehigkeiten fehlen, und sichtbar, wenn aktiv gemeldet.
   - `apps/ide/src/app/ipc-contract-generated.spec.ts` & `debug-test-http-wave4.spec.ts` & `tauri-adapters-contract.spec.ts`: alle neuen Commands/DTOs abgedeckt.
   - `apps/ide/src-tauri/src/trust.rs`: `debug_install_adapter` und `debug_uninstall_adapter` muessen im Restricted Mode `PermissionDenied` liefern.
4. **Desktop-E2E-Workflow 7 (`e2e/desktop/workflows.spec.ts`):**
   - `test.fail(...)` entfernen!
   - Echte TypeScript-Datei (`src/debug-ts-target.ts`) mit Source Map (`tsc --sourceMap` -> `dist/debug-ts-target.js` + `.js.map`) in der echten Tauri-App (`pnpm test:e2e:desktop` ohne `SKIP_BUILD`):
     - Verifiziert echten `vscode-js-debug`-Adapter (ueber IDE-managed Adapter-Registry mit SHA-256-Verifikation, kein Demo-Mock),
     - Setzt echten Breakpoint in der `.ts`-Originaldatei (Source-Map-Aufloesung!),
     - Startet Debug-Sitzung -> `startDebugging` erzeugt echte Kind-Sitzung -> Breakpoint in `.ts` wird getroffen -> Stack Frame zeigt `.ts`-Zeile, Variablen & Evaluate stimmen -> Continue laeuft sauber zu Ende!
5. **Vollstaendige Gates:**
   - `pnpm ipc:types:generate` & `pnpm ipc:types:check`
   - `pnpm check` (0 Fehler, 0 Warnungen)
   - `cargo check -p dev-commander-ide --release`
   - `pnpm test:e2e:desktop` (0 failed, 0 skipped).
