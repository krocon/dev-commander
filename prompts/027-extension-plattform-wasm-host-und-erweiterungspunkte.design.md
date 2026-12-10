# Design-Dokument: Prompt 027 - Extension-Plattform (WASM-Host mit WIT API v1 und klare Erweiterungspunkte)

> **Prompt:** `prompts/027-extension-plattform-wasm-host-und-erweiterungspunkte.md`
> **Prioritaet:** P2 | **Groesse:** L
> **Abhaengigkeiten (verifiziert in `prompts/done/`):** `009`, `014`, `019`, `020`, `025`, `026`
> **Datum:** 2026-12-10

---

## 1. Verifizierter Ist-Zustand (Code-Audit)

Direkte Pruefung von `crates/dc-ext`, `crates/dc-cli`, `crates/dc-core/src/cli.rs`, `apps/ide/src-tauri/src/{platform_wave4_commands.rs,wave2_commands.rs,trust.rs,language_pack_commands.rs}`, `packages/ide-workbench/src/{extensions,marketplace}` und `apps/ide`:

| Bereich | Befund aus Code-Lektuere | Konsequenz fuer 027 |
|---|---|---|
| **Manifest (`dc-ext/src/models.rs`, `registry.rs`)** | Nur `dc-extension.json` unterstuetzt (`EXTENSION_MANIFEST_FILE_NAME`); kein `dc-extension.toml`. `ExtensionContributes` kennt weder Sprachpakete (`019`), noch DAP-Adapter (`020`), Test-Runner (`025`), ACP-Agenten (`013`), WASM-Host-Metadaten (`activationEvents`, `entry`, `allowedNetworkHosts`, `allowedProcesses`) noch Chat-Slash-Commands/Context-Provider. | Einheitliches Manifest (`dc-extension.toml` und rueckwaertskompatibles `dc-extension.json`) mit allen Erweiterungspunkten, strikter Test-Runner-/Prozess-/Host-Validierung und deklarativer Berechtigungsanzeige. |
| **WASM-Host (`dc-ext/src/wasm_runtime.rs`, `platform_wave4_commands.rs`)** | `wasmi`-Core-Runtime mit Low-Level-Pointer-Imports (`dc_env`), ausschliesslich ueber Probe-Commands (`marketplace_run_wasm_sandbox`, `marketplace_run_wasm_security_probe`) erreichbar. `check_network_host` protokolliert lediglich `https://{host}{path}` ohne echten HTTP-Request. Kein Component Model (WIT), keine Aktivierungsereignisse, kein Prozess-Host-Aufruf, kein Editor-/Diagnostics-/Chat-Provider-Host. | Echter WebAssembly-Component-Model-Host auf Basis von `wasmtime 29.0.1` (`component-model`, bereits in `Cargo.lock` durch `tree-sitter/wasm` vorhanden!) + WIT-Vertrag `crates/dc-ext/wit/dc-extension-v1.wit`. Echte Aktivierung, Fuel + Epoch-Zeitlimit + `StoreLimits`, SSRF-gesicherter HTTP-Fetch, Allowlist-Prozessstart, `.dcaiignore`- + Symlink-geschuetztes FS. |
| **Registry (`dc-ext/src/marketplace.rs`, `open_vsx.rs`)** | `MarketplaceClient::default()` wurde in 009 teilweise bereinigt (nur Open VSX), aber `new_offline_mock()` traegt noch `https://registry.devcommander.dev/v1`. Es fehlt eine echte statische Index-Registry (Git-Repo/Verzeichnis oder HTTPS-Index mit Manifesten + SHA-256) sowie private Registry-Konfiguration. Open VSX entpackt `.vsix`, klassifiziert aber nicht ehrlich zwischen uebernommenen deklarativen Beitraegen und nicht ausgefuehrtem JS/TS-Code. | Statischer Index (`index.json` + SHA-256-verifizierte `.dc-ext`-Archive, lokal/Git & HTTPS/privat mit SSRF-Guard), Entfernung fiktiver URLs, VSIX-Kompatibilitaetsanalyse (`VsixCompatibilityReport`) inkl. ehrlicher Anzeige in der Marketplace-UI. |
| **Workspace-Empfehlungen & Restricted Mode** | `parse_workspace_recommendations` liest `.dev-commander/extensions.json` und `.vscode/extensions.json`, aber nicht `.dc/extensions.json`. Deaktivierung existiert nur pro Profil, nicht pro Projekt. `ext_discover_extensions` / `ext_set_enabled` schuetzen keinen WASM-Host; kein fail-closed Restricted-Mode-Stopp fuer Extension-Laden/-Aktivieren. | `.dc/extensions.json` als primaere Quelle (+ `.dev-commander`/`.vscode`), projektbezogene Deaktivierung (`disabled_by_workspace`), striktes fail-closed Verbot im Restricted Mode fuer Laden, Aktivieren, Ausfuehren, Installieren, Updaten, Deinstallieren und Binary-Downloads. |
| **Authoring-CLI (`dc-cli`, `dc-core/src/cli.rs`)** | Nur `dc ext init` und `dc ext pack`; `init` erzeugt eine leere 8-Byte-WASM-Datei ohne kompilierbares Component-Projekt. | `dc ext new|build|test|publish` (mit `init`/`pack` als kompatible Aliase): erzeugt lauffaehiges Rust-WIT-Component-Projekt, baut echtes Component-`.wasm` via `cargo --target wasm32-unknown-unknown` + `wit-component`, testet es gegen den echten `wasmtime`-Host und paketiert/publiziert in einen statischen Registry-Index. |
| **Referenz-Extensions & Live-IDE-Verdrahtung** | Keine Referenz-Extensions im Repo; keine Live-Integration von Extension-Kommandos in Command Palette, Statusleiste, Benachrichtigungen, Problems-Panel, Editor Completion/Hover/Code-Action oder AI-Chat. | Zwei produktive Referenz-Extensions (`extensions/reference-lang-pack` + `extensions/reference-todo-linter`), vollstaendige Live-Verdrahtung in Command Palette, Statusbar, Toasts, Problems-Panel, Editor-Intelligenz und AI-Chat. |

---

## 2. Architekturentscheidungen (E1 - E9)

### E1: WebAssembly Component Model (WIT v1) ueber `wasmtime 29.0.1` + `wit-component 0.221.3`
- **Warum `wasmtime` statt `wasmi` fuer API v1:** `wasmtime 29.0.1` (samt `wasmtime-component-macro 29.0.1`, `wasmtime-wit-bindgen 29.0.1`, `wit-parser 0.221.3`) liegt durch `tree-sitter/wasm` bereits in `Cargo.lock`. Damit entstehen kaum zusaetzliche Abhaengigkeiten und wir erhalten vollstaendige, typisierte WebAssembly-Component-Model-Unterstuetzung (`wasmtime::component::bindgen!`), deterministisches Fuel-Metering (`Config::consume_fuel(true)`), Epoch-Interruption (`Config::epoch_interruption(true)`) als Wall-Clock-Timeout und harte `StoreLimits`.
- **Rueckwaertskompatibilitaet:** Das bestehende `wasmi`-Modul (`wasm_runtime.rs`) fuer Legacy-Sicherheitsproben bleibt erhalten; der neue produktive Component-Host lebt modular in `crates/dc-ext/src/wit_host.rs` + `crates/dc-ext/src/wit_runtime.rs` (< 1.000 Zeilen je Datei).
- **Reproduzierbarer Guest-Build ohne externe CLI-Tools:** Rust-Extensions kompilieren mit `wit-bindgen` gegen das bereits installierte Target `wasm32-unknown-unknown` (mit voller Rust-`std`-Unterstuetzung fuer `String`/`Vec`/`BTreeMap` ohne WASI-Syscalls). `dc ext build` kodiert das erzeugte Core-`.wasm` direkt in-process mittels `wit_component::ComponentEncoder` in ein echtes, standardkonformes WebAssembly-Component-Model-Binary (`\0asm\x0d\x00\x01\x00`). Falls ein Entwickler `wasm32-wasip2` nutzt (bereits ein Component), wird das Binary unveraendert uebernommen.
- **Lizenz- & Notice-Pflege:** `wit-component` (`Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT`) und `wit-bindgen` (`Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT`) werden in `THIRD_PARTY_NOTICES.md` und `scripts/check-notices.mjs` dokumentiert.

### E2: WIT-Schnittstelle v1 (`crates/dc-ext/wit/dc-extension-v1.wit`)
Package `dev-commander:extension@1.0.0`, World `extension`:
- **Host-Imports (`interface host`):**
  - `register-command(command-spec)` — registriert Kommando fuer die Command Palette
  - `set-status-bar(status-bar-item)` — setzt/aktualisiert Statusleisten-Beitrag
  - `show-notification(notification)` — zeigt IDE-Benachrichtigung
  - `publish-diagnostics(file-path, list<diagnostic>)` — liefert Diagnostics fuer Problems-Panel & Editor
  - `propose-edits(label, list<text-edit>)` — schlaegt Dokument-Edits vor (niemals ungepruefte Direktschreibzugriffe ohne Capability!)
  - `configure-server(server-launch-config)` — konfiguriert LSP-/DAP-Server inkl. optionalem Binary-Download mit SHA-256
  - `register-chat-slash-command(chat-slash-command)` — registriert KI-Chat-Slash-Kommando
  - `register-chat-context-provider(chat-context-provider)` — registriert KI-Chat-Kontext-Provider
  - `read-file(scope, relative-path)` — liest aus `workspace` (confined + Symlink + `.dcaiignore`) oder `extension-data`
  - `write-file(scope, relative-path, content)` — schreibt atomar in `workspace` (`WorkspaceWrite` + confined + `.dcaiignore`) oder `extension-data`
  - `http-fetch(http-request)` — echter SSRF-gehaerteter HTTPS-Fetch gegen explizit deklarierte Hosts
  - `run-process(process-request)` — echte Ausfuehrung explizit deklarierter, sicherer Binaries im Workspace
  - `log(level, message)` — strukturiertes Extension-Host-Logging (begrenzt)
- **Guest-Exports (`world extension`):**
  - `activate(activation-event: string) -> result<_, string>`
  - `execute-command(command-id: string, args-json: string, active-doc: option<document-snapshot>) -> result<command-result, string>`
  - `analyze-document(doc: document-snapshot) -> result<list<diagnostic>, string>`
  - `provide-completions(doc: document-snapshot, pos: position) -> result<list<completion-item>, string>`
  - `provide-hover(doc: document-snapshot, pos: position) -> result<option<hover-result>, string>`
  - `provide-code-actions(doc: document-snapshot, line: u32) -> result<list<code-action>, string>`
  - `handle-chat-slash-command(name: string, prompt: string, active-doc: option<document-snapshot>) -> result<chat-response, string>`
  - `resolve-chat-context(provider-id: string, query: string, active-doc: option<document-snapshot>) -> result<string, string>`

### E3: Ein Manifest fuer alles (`dc-extension.toml` / `dc-extension.json`)
- Bevorzugt `dc-extension.toml`, akzeptiert weiterhin `dc-extension.json` (100% rueckwaertskompatibel).
- Einheitliche Struktur in `ExtensionManifest`:
  - Basismetadaten (`id`, `name`, `version`, `publisher`, `description`, `license`, `icon`, `readme_path`, `categories`, `engines`)
  - `activation_events: Vec<String>` (`onStartup`, `onLanguage:<id>`, `onCommand:<id>`, `onFilePattern:<glob>`, `onChatSlashCommand:<name>`, `*`)
  - `permissions: Vec<ExtensionPermission>` (deklarativ; angezeigt vor Installation!)
  - `allowed_network_hosts: Vec<String>` (nur gueltige Hostnamen, keine Wildcards `*`, keine eingebetteten Credentials)
  - `allowed_processes: Vec<String>` (validiert ueber `dc_editor_core::validate_declarative_runner_program`: nur nackte Programm-Namen, keine Shells `sh`/`bash`/`zsh`/`cmd`/`pwsh`, keine Pfadtrenner, kein `..`, keine Shell-Metazeichen)
  - `wasm: Option<WasmExtensionSpec>` (`entry`, `wit_world`, `sha256`, `max_fuel`, `max_memory_mb`, `max_execution_ms`)
  - `contributes`:
    - Bestehend: `themes`, `icon_themes`, `keymaps`, `snippets`, `live_templates`, `languages`, `language_servers` (erweitert um optionales `download: BinaryDownloadSpec`), `mcp_servers`, `commands`, `panels`
    - Neu vereinheitlicht: `language_packs` (`019`), `debug_adapters` (`020`), `test_runners` (`025`, streng validiert via `validate_language_pack_test_runner`), `acp_agents` (`013`), `chat_slash_commands`, `chat_context_providers`
- Validierung lehnt fehlerhafte Manifeste, fehlende Berechtigungen, unsichere Pfade, Shell-Injektionen, unsichere Regexes, fehlende SHA-256-Pruefsummen bei Download-Specs und Roh-Secrets in Args vor jeder Installation ab.

### E4: Sicherheits-, Sandbox-, SSRF- und Trust-Design
1. **Restricted Mode (Fail-Closed):**
   - Im Restricted Mode (`!workspace_trusted`) wird KEINE Extension geladen, aktiviert, ausgefuehrt, installiert, aktualisiert oder deinstalliert und KEIN Server-Binary heruntergeladen.
   - Jeder gefaehrliche Tauri-Command ruft `require_trusted_workspace_or_active(workspace_root.as_deref(), &state)?` auf (konsistent mit Prompt 026: ein vertrauenswuerdiger `remote://`-Workspace schaltet NIEMALS einen lokalen Pfad frei!).
   - Alle gefaehrlichen Commands stehen in `scripts/check-ipc-wiring.mjs` (`DANGEROUS_COMMANDS` und `forbiddenInDetached`), NICHT in `permissions/detached-editor.toml`, und werden per `mock_app()` in `apps/ide/src-tauri/src/extension_trust_tests.rs` gegen Restricted Mode geprueft.
2. **Dateisystem-Sandbox (`crates/dc-ext/src/fs_sandbox.rs`):**
   - Zwei zulaessige Scopes: `Workspace` (erfordert `WorkspaceRead` / `WorkspaceWrite`) und `ExtensionData` (`<config_dir>/extensions/data/<ext_id>/`).
   - Strikt ueber `dc_core::resolve_confined_relative_path` (blockiert `..`, absolute Pfade, Nullbytes, Windows-Prefixe und Symlink-Ausbrueche durch kanonischen Ancestor-Walk).
   - Im `Workspace`-Scope wird zusaetzlich `.dcaiignore` und `.aiignore` ausgewertet (gleiche Semantik wie `dc-ai`, O(P*T) Glob-Matcher ohne ReDoS): ignorierte Dateien (z. B. `.env`, `secrets/**`, `*.pem`) liefern strikt `PermissionDenied`!
3. **SSRF-gesicherter HTTP-Fetch & Binary-Download (`crates/dc-ext/src/net_security.rs`):**
   - Erfordert `ExtensionPermission::Network` UND exakten Host-Match gegen `manifest.allowed_network_hosts` (kein `*`, kein Suffix-Trick).
   - Nur `https://` (ausser `allow_loopback_for_tests = true`, ausschliesslich `#[doc(hidden)]` fuer lokale Integrationstests).
   - DNS-Aufloesung vor dem Request; Ablehnung jeder nicht-oeffentlichen IP (`is_loopback`, `is_private`, `is_link_local`, `is_multicast`, `is_unspecified`, CGNAT `100.64.0.0/10`, Cloud-Metadata `169.254.169.254`, IPv6 ULA `fc00::/7`, IPv6-mapped IPv4 `::ffff:...`).
   - **DNS-Pinning** via `reqwest::ClientBuilder::resolve_to_addrs` + `redirect::Policy::none()`.
   - Manuelle Redirect-Verfolgung (max. 5 Hops): jeder `Location`-Hop wird erneut gegen Schema, `allowed_network_hosts` UND oeffentliche IP-Adressen geprueft! Redirect auf fremden Host oder private IP -> `PermissionDenied`.
   - Streaming-Groessenlimits (2 MiB fuer `http_fetch`, 128 MiB fuer SHA-256-verifizierte Binary-Downloads), Timeouts, und bei Binary-Downloads zwingende 64-Hex-SHA-256-Verifikation VOR atomarem Verschieben.
4. **Prozess-Sandbox:**
   - Erfordert `ExtensionPermission::ProcessSpawn`, `workspace_trusted == true`, und exakten Match des Programmnamens gegen `manifest.allowed_processes`.
   - Programmname wird nochmals durch `validate_declarative_runner_program` geprueft (keine Shells, keine Pfade, keine Metazeichen).
   - `Command::new(program).args(args)` direkt ohne Shell, `cwd` strikt innerhalb `workspace_root` confined, Timeout (max. 10 s), Ausgabecap (256 KiB stdout / 256 KiB stderr).
5. **Ressourcenlimits & Crash-Isolation:**
   - Pro Aufruf: Fuel-Budget (Default 2_000_000, Max 50_000_000), Epoch-Deadline (Default 2_000 ms, Max 5_000 ms ueber Hintergrund-Ticker alle 25 ms), `StoreLimits` (Default 16 MiB, Max 64 MiB Linear Memory, max 4 Tables/Instances).
   - Traps (`unreachable`, OOB, Stack-Overflow, `OutOfFuel`, `Interrupt`) werden als typisierter Fehler im Extension-Status protokolliert; der Host-Prozess und alle anderen Extensions laufen ungestoert weiter.

### E5: Statische Registry & ehrliche Open-VSX-VSIX-Analyse
- `crates/dc-ext/src/static_registry.rs`:
  - Statisches Index-Format `index.json` (kompatibel mit Git-Repository, lokalem Ordner oder HTTPS-Endpunkt): Liste von Paketen mit Versionen, `engineRequirement`, `sha256`, `archiveUrl`/`archivePath`, `permissions`, `contributionsSummary`, `hasWasm`, `manifestPreview`.
  - Kein fiktiver Default-Endpunkt (`MarketplaceClient::default()` kennt nur den echten Open-VSX-Endpunkt; zusaetzliche statische/private Registries sind ueber `<config_dir>/extensions/registries.json` konfigurierbar, validiert gegen SSRF und Plaintext-Tokens).
  - Lokale/Git-Registries erlauben `file://` bzw. Dateisystempfade (mit Confinement gegen `..`-Ausbruch aus dem Registry-Verzeichnis) und SHA-256-Pruefung jedes Archivs vor Entpacken.
- `crates/dc-ext/src/vsix_audit.rs`:
  - Analysiert `extension/package.json` und Dateiliste eines `.vsix`:
    - `adoptedDeclarative`: Themes, Icon-Themes, Grammatiken, Sprachen, Snippets, Keybindings.
    - `ignoredCodeParts`: `main`, `browser`, `.js`/`.cjs`/`.mjs`-Dateien, nicht ausfuehrbare VS-Code-API-Aktivierungen.
    - Erzeugt zudem automatisch ein deklaratives `dc-extension.json` fuer die uebernommenen Teile, damit installierte deklarative VSIX-Pakete direkt ueber dieselbe Pipeline sichtbar und nutzbar sind.

### E6: Zwei produktive Referenz-Extensions im Repo
1. **`extensions/reference-lang-pack/`** (`dev-commander.reference-toml-pack`):
   - `dc-extension.toml` mit Sprachpaket (`dc-manifest` / `.dcm`), realer MIT Tree-sitter-WASM-Grammatik (`grammars/tree-sitter-toml.wasm.gz`) + `queries/highlights.scm` + `queries/outline.scm`, LSP-Konfiguration (`taplo`) mit SHA-256-Download-Spec und deklarativem Test-Runner.
2. **`extensions/reference-todo-linter/`** (`dev-commander.reference-todo-linter`):
   - Echte Rust-WebAssembly-Component-Extension (`dc-extension.toml`, `Cargo.toml`, `wit/dc-extension-v1.wit`, `src/lib.rs`, reproduzierbar gebautes `dist/reference_todo_linter.wasm` mit gepinntem SHA-256).
   - Liefert nach Aktivierung (`onStartup`, `onLanguage:*`, `onCommand:referenceTodo.scanSummary`, `onChatSlashCommand:todo-audit`):
     - Diagnostics fuer `TODO` / `FIXME`-Kommentare (inkl. Code `TODO001` / `FIXME001`),
     - Ausfuehrbares Command-Palette-Kommando `referenceTodo.scanSummary` ("TODO Linter: Summarize Open TODOs") -> aktualisiert Statusleiste + sendet Benachrichtigung + schlaegt optionalen Edit vor,
     - Statusleisten-Eintrag (`TODOs: N`),
     - Completion-Vorschlaege (`TODO(owner): `, `FIXME(priority): `),
     - Hover-Karte fuer `TODO` / `FIXME`,
     - Code-Action (`Mark TODO as assigned`),
     - KI-Chat-Slash-Kommando `/todo-audit` und Kontext-Provider `todo-list`.

### E7: Tauri-IPC-Vertraege (alle in `apps/ide/src-tauri/src/extension_host_commands.rs`)
Kein Command akzeptiert `config_dir`. Alle blockierenden/WASM-Aufrufe laufen ueber `tokio::task::spawn_blocking`. Alle Typen exportieren `ts-rs` ueber `extension_ipc_ts_declarations()` und `extension_ipc_golden_fixtures()` (ohne `export_ipc_types.rs` ueber sein Allowlist-Cap zu vergroessern).

| Command | Trust-Guard | Beschreibung |
|---|---|---|
| `ext_host_state` | Read-only (meldet `restrictedMode`) | Liefert aktuellen Runtime-Snapshot (geladene Extensions, Kommandos, Statusbar, Diagnostics, Chat-Commands/Providers, Fehler). |
| `ext_host_activate` | `require_trusted_workspace_or_active` | Aktiviert passende installierte WASM-Extensions fuer ein `activationEvent`. |
| `ext_host_execute_command` | `require_trusted_workspace_or_active` | Fuehrt ein registriertes WASM-Kommando aus (inkl. Lazy-Aktivierung). |
| `ext_host_analyze_document` | `require_trusted_workspace_or_active` | Fuehrt `analyze-document` aus und liefert Diagnostics. |
| `ext_host_completions` | `require_trusted_workspace_or_active` | Fragt Completion-Items von aktiven WASM-Extensions ab. |
| `ext_host_hover` | `require_trusted_workspace_or_active` | Fragt Hover-Inhalt von aktiven WASM-Extensions ab. |
| `ext_host_code_actions` | `require_trusted_workspace_or_active` | Fragt Code-Actions von aktiven WASM-Extensions ab. |
| `ext_host_chat_slash_command` | `require_trusted_workspace_or_active` | Fuehrt ein Extension-Chat-Slash-Kommando aus. |
| `ext_host_chat_context` | `require_trusted_workspace_or_active` | Loest einen Extension-Chat-Context-Provider auf. |
| `ext_host_download_server_binary` | `require_trusted_workspace_or_active` + `confirmed` | Laedt ein deklariertes LSP-/DAP-Binary mit SHA-256- & SSRF-Pruefung herunter. |
| `ext_install_unified` | `require_trusted_workspace_or_active` + `confirmed` | Einheitliche Installation (Ordner, `.dc-ext`, statische Registry) inkl. Berechtigungspruefung & Sprachpaket-Sync. |
| `ext_update_unified` | `require_trusted_workspace_or_active` + `confirmed` | Aktualisiert eine installierte Extension gegen ihre Registry (SHA-256 + Pin-Guard). |
| `ext_set_workspace_disabled` | `require_trusted_workspace_or_active` | Deaktiviert/Reaktiviert eine Extension fuer einen konkreten Workspace und entlaedt ggf. den WASM-Host. |
| `ext_workspace_recommendations` | Read-only | Liest `.dc/extensions.json`, `.dev-commander/extensions.json`, `.vscode/extensions.json`. |
| `ext_registry_list_sources` | Read-only | Listet konfigurierte Registry-Quellen (Open VSX + statische/private Registries). |
| `ext_registry_save_sources` | `require_trusted_workspace_or_active` | Speichert konfigurierte statische/private Registries (URL-/SSRF-/Secret-Pruefung). |
| `ext_registry_browse_static` | `require_trusted_workspace_or_active` | Durchsucht eine statische Registry (`index.json`, lokal oder HTTPS). |
| `ext_audit_vsix` | Read-only | Prueft ein `.vsix` oder dessen Extraktionsordner auf uebernommene deklarative Teile vs. nicht ausgefuehrten JS-Code. |

### E8: Frontend-Architektur & Bundle-Budget
- Alle neuen UI-Komponenten (`extension-install-dialog.component.ts` mit nativem `<dialog>` gemaess Modern Web Guidance, `extension-host-status.component.ts`, `extension-host.service.ts`) liegen unter `packages/ide-workbench/src/extensions/` und `packages/ide-workbench/src/marketplace/` (< 1.000 Zeilen je Datei).
- Keine Vergroesserung der Allowlist-Dateien (`extensions-panel.component.ts`, `extensions.service.ts`, `marketplace-panel.component.ts`, `marketplace.service.ts`, `action-catalog.service.ts`, `lsp-intelligence.provider.ts`).
- Ausschliesslich bestehende `--dc-*`-Tokens aus `packages/ui-kit/styles/themes.css`; keine hardcoded Farben.
- Alle Dialoge/Host-Panels ueber `@defer` innerhalb der bereits lazy-geladenen Extensions-/Marketplace-Panels -> 0 Byte Wachstum im Initial-Bundle (< 1,50 MB) und 0 CSS-/Bundle-Budget-Warnungen ueber alle 5 Apps.
- Editor-Performance-Gate bleibt unberuehrt: Extension-Diagnostics laufen debounced (on open/save/explicit analyze), niemals synchron pro Tastendruck (1 IPC/Taste, 0 Volltext-IPCs).

### E9: Entwickler-CLI (`dc ext new|build|test|publish`) & Dokumentation
- `crates/dc-core/src/cli.rs` + `crates/dc-cli/src/main.rs` erweitern um `new`, `build`, `test`, `publish` (`init` und `pack` bleiben als Aliase voll funktionsfaehig).
- Neue vollstaendige API-Dokumentation in `docs/extension-api.md` (Manifest-Schema, WIT-API-v1-Referenz, Berechtigungen & Sandbox-Modell, statisches Registry-Format, CLI-Workflow, Beispiele).
- `docs/architecture.md` und `prompts/README.md` (Status `In Abnahme`) aktualisieren.

---

## 3. Test- und Verifikationsplan

1. **Rust-Unit- & Integrationstests (`crates/dc-ext`, `crates/dc-cli`, `crates/dc-core`):**
   - Echte kompilierte WASM-Component-Referenz-Extension (`reference-todo-linter`): Aktivierung, Diagnostics, Command-Ausfuehrung, Statusbar-Item, Notification, Completion, Hover, Code-Action, Chat-Slash-Command, Chat-Context-Provider.
   - Berechtigungsdurchsetzung (alle mit `PermissionDenied`):
     - Datei ausserhalb Workspace/Extension-Dir, `..`, Symlink-Ausbruch, `.dcaiignore`-gesperrte Datei (`.env`, `secrets/key.pem`), fehlende `WorkspaceRead`/`WorkspaceWrite`-Permission.
     - Netzwerk: nicht erlaubter Host, private IP (`127.0.0.1`, `10.0.0.1`, `169.254.169.254`, `[::1]`, `[::ffff:127.0.0.1]`), Redirect-Escape von erlaubtem Host auf fremden Host / private IP, echter HTTP-Fetch gegen lokalen Test-Server mit erlaubtem Host.
     - Prozess: nicht deklariertes Binary, Shell-Interpreter (`sh`, `bash`, `cmd`), Pfadtrenner (`./evil`), Shell-Metazeichen, fehlendes Workspace-Trust.
   - Limits & Crash-Isolation:
     - Endlosschleifen-Component wird durch Fuel-/Epoch-Limit sauber beendet.
     - Trap/Crash (`unreachable`) in einem Component beeintraechtigt den Host und weitere Extensions nicht.
     - Speicherlimit (`StoreLimits`) blockiert exzessive Allokation.
   - Manifest-Unified-Tests: `dc-extension.toml` + `dc-extension.json`, alle Beitragstypen (inkl. Test-Runner-Programm-/Regex-Validierung), `.dc/extensions.json`, per-Workspace-Disable.
   - Statische Registry (lokaler Index + SHA-256-Pruefung + Manipulationserkennung + kein fiktiver Default) & Open-VSX-VSIX-Audit (deklarativ vs. JS-Code).
   - `dc ext new|build|test|publish` CLI-End-to-End-Tests.
2. **Tauri-Trust-Tests (`apps/ide/src-tauri/src/extension_trust_tests.rs`):**
   - Direkte `mock_app()`-Tests gegen alle neuen gefaehrlichen `ext_*`-Commands im Restricted Mode -> 100% `PermissionDenied`.
   - Verifikation, dass ein vertrauenswuerdiger `remote://`-Workspace keinen lokalen `ext_*`-Command freischaltet.
3. **IPC-Vertrag & Frontend-Tests:**
   - `pnpm ipc:types:generate` (0 Diff), `ipc-contract-generated.spec.ts` erweitert um neue Extension-Host-/Registry-/VSIX-DTOs.
   - Vitest-Tests fuer `ExtensionHostService`, `ActionCatalogService` (dynamisches Registrieren/Entfernen), VSIX-Audit-Anzeige, Permissions-Dialog, per-Workspace-Disable.
4. **Gesamt-Gates & Release-Check:**
   - `pnpm check` (inkl. `boundaries:check`, `ipc:check`, `notices:check`, `build:all`, `test`, `rust:fmt`, `rust:lint`, `rust:test`, `perf:gate`).
   - `cargo check -p dev-commander-ide --release`.
5. **Real-Desktop-E2E (`pnpm test:e2e:desktop` OHNE `SKIP_BUILD`):**
   - Neuer Test `e2e/desktop/extensions-wasm-platform.spec.ts`:
     - Restricted Mode blockiert Installation & Aktivierung (`PermissionDenied`).
     - Im Trusted Workspace: Referenz-WASM-Extension (`reference-todo-linter`) installieren (Permissions klar sichtbar + bestaetigt), Aktivierung -> Kommando erscheint live in der Command Palette und ist ausfuehrbar, Statusleisten-Eintrag & Diagnostics sichtbar, Deinstallation entfernt Kommando/Statusbar/Diagnostics wieder restlos sauber.
