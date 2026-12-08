# Design-Dokument: Prompt 010 - Real-Tauri-E2E, IPC-Vertragstests und ehrliche Testpyramide

> **Prompt:** `prompts/010-real-tauri-e2e-und-test-wahrheit.md`
> **Abhaengigkeiten:** Keine (`009` liegt bereits in `prompts/done/`; Sicherheitsregeln aus `009` werden streng eingehalten).
> **Datum:** 2026-12-08

---

## 1. Verifizierter Ist-Zustand im Code

Alle Befunde aus Abschnitt 1 von Prompt `010` wurden direkt im Repository geprueft:

1. **Playwright E2E (`playwright.config.ts`, `e2e/`):**
   - `playwright.config.ts` definiert nur eine Standard-Suite gegen `webServer: { command: 'pnpm start', url: 'http://localhost:1460' }`.
   - Alle 6 Specs (`a11y.spec.ts`, `code-completion.spec.ts`, `scroll-to-source.spec.ts`, `usability-full-audit.spec.ts`, `wave3-platform.spec.ts`, `workbench.spec.ts`) laufen im Browser gegen `Browser*Fake`-Adapter ohne Tauri-Runtime.
   - Kein `tauri-driver`-, WebDriver- oder Desktop-Projekt vorhanden.
2. **IPC-Vertraege (`apps/ide/src/app/core/backend/tauri-domain-backends.ts`, `apps/ide/src/app/platform-wave4.spec.ts:357`, `tauri-adapters-contract.spec.ts`):**
   - `tauri-domain-backends.ts` enthaelt 49 handgeschriebene `interface Rust*` / `interface Raw*`-DTOs fuer die 22 Domain-Backends (plus 4 Adapter in `packages/tauri-adapters/src/{editor,diff,git,shell}.ts` und `IdeBackendApi`).
   - Bestehende Vertragstests stubben `globalThis.__TAURI_INTERNALS__` mit handgeschriebenen JS-Objekten; es gibt keine aus Rust generierten TypeScript-Typen, keinen Drift-Check in CI und keine echten aus Rust `serde_json` serialisierten Fixtures.
3. **Testpyramide (66 `*.spec.ts`-Dateien unter `apps/` und `packages/`):**
   - Neben wertvollen Verhaltens-, Pure-Function-, A11y- und Security-Tests pruefen mehrere Specs (insbesondere `packages/ide-workbench/src/ai-agent/ai-agent.spec.ts`, `analysis/code-analysis.spec.ts`, `profiler/profiler.spec.ts`, `web-studio/web-studio.spec.ts`, `services-panel/services-panel.spec.ts`, `security/security-center.spec.ts`, `productivity/productivity.spec.ts`, `apps/ide/src/app/wave3-platform.spec.ts`, `wave4.spec.ts`, `wave5.spec.ts`, `wave6.spec.ts`) direkt Browser-Seed-/Demo-Daten ohne injiziertes Backend.
4. **CI & Release (`.github/workflows/ci.yml`, `.github/workflows/release.yml`):**
   - `ci.yml` fuehrt `pnpm test:e2e` nur auf `ubuntu-latest` (Browser-Fakes) aus; kein Desktop-E2E auf Linux/Windows/macOS, kein `schedule`-Trigger, kein IPC-Typ-Drift-Check.
   - `release.yml` baut alle 5 Tauri-Apps + `dc` CLI, prueft nur Dateianzahlen der Installer, startet aber weder eine gebaute App noch `dc --version`.
5. **Prompt-009-Sicherheitsregeln (verifiziert in `apps/ide/src-tauri/src/trust.rs`, `webview_windows.rs`, `scripts/check-ipc-wiring.mjs`):**
   - 477 IDE-Commands ueber `AppManifest::new().commands(APP_COMMANDS)` + `permissions/main-ide.toml` + `capabilities/main-window.json` (`local: true`, kein `remote`).
   - 174 `DANGEROUS_COMMANDS` mit `require_trusted_workspace` / `require_trusted_workspace_or_active`.
   - Kein Command akzeptiert caller-seitiges `config_dir`; alle Pfade laufen zentral ueber `crate::trust::trust_store_dir()` (`app_config_dir()` delegiert direkt dorthin).
   - `security_trust_folder` verlangt `confirm_trust_folder_natively`.
   - **Zusaetzliche Beobachtung zu lokalen Tools auf dieser macOS-Maschine:** `node`, `pnpm`, `cargo`, `rustc`, `python3`, `git`, `rust-analyzer` und Repo-lokales `vitest` (`node_modules/.bin/vitest`) sind vorhanden; `typescript-language-server`, `vtsls`, `pyright`, `basedpyright` und `tauri-driver` sind lokal nicht installiert.

---

## 2. Architekturentscheidungen

### E1: Real-Desktop-E2E-Architektur (Linux/Windows `tauri-driver` + macOS Debug-Bridge ohne Produktions-Hooks)

- **Zwei Playwright-Projekte in `playwright.config.ts`:**
  - `web`: bestehende 6 Specs (`e2e/*.spec.ts`, `testIgnore: '**/desktop/**'`) gegen `pnpm start` (`http://localhost:1460`). `pnpm test:e2e` startet explizit `--project=web` (oder beide getrennt), `pnpm test:e2e:desktop` startet `node scripts/run-desktop-e2e.mjs` -> baut Frontend (`apps/ide/dist/ide/browser`) + Debug-Tauri-Binary (`cargo build -p dev-commander-ide --features desktop-e2e`) und fuehrt `playwright test --project=desktop` aus (ohne Angular-Dev-Server, da `desktop-e2e` das Feature `tauri/custom-protocol` aktiviert und die echten gebauten Assets ueber `tauri://localhost` / `http://tauri.localhost` ausliefert!).
- **Dualer Transport hinter einem einheitlichen `DesktopAppDriver` (`e2e/desktop/desktop-driver.ts`):**
  1. **Linux & Windows (`tauri-driver`):** Wenn `tauri-driver` im `PATH` verfuegbar ist (Standard in CI auf `ubuntu-latest` und `windows-latest`, oder explizit via `DC_DESKTOP_E2E_DRIVER=tauri-driver`), startet der Driver `tauri-driver` und steuert das echte Tauri-Debug-Binary ueber das W3C-WebDriver-Protokoll (`POST /session`, `/execute/async`, `/execute/sync`, `/title`, `/window`, `DELETE /session`) — echter GTK-WebKit / Edge-WebView2-Roundtrip.
  2. **macOS (`debug-bridge`, Fallback auf anderen OS ohne `tauri-driver`):** Da Apple `safaridriver` kein eingebettetes `WKWebView` unterstuetzt, stellt `apps/ide/src-tauri/src/e2e_harness.rs` einen rein debug-kompilierten Loopback-Bridge-Host bereit, der **ausschliesslich** hinter `#[cfg(all(debug_assertions, feature = "desktop-e2e"))]` existiert.
- **100 % Null-Produktions-Hook-Garantie (statisch + zur Compile-Zeit pruefbar):**
  - `Cargo.toml` definiert `desktop-e2e = ["tauri/custom-protocol"]` (NICHT in `default`!).
  - In `apps/ide/src-tauri/src/lib.rs`:
    ```rust
    #[cfg(all(not(debug_assertions), feature = "desktop-e2e"))]
    compile_error!("The `desktop-e2e` feature must never be enabled in release builds.");

    #[cfg(all(debug_assertions, feature = "desktop-e2e"))]
    mod e2e_harness;
    ```
  - Keine zusaetzlichen `#[tauri::command]`s in `generate_handler!`, keine Aenderung an `command_manifest.rs`, `permissions/*.toml`, `capabilities/*.json` oder `tauri.conf.json`.
  - Wie kommuniziert `e2e_harness.rs` mit dem echten `WKWebView` ohne Produktions-IPC oder CSP-Aufweichung?
    - Nur bei `#[cfg(all(debug_assertions, feature = "desktop-e2e"))]` UND gesetztem `DC_DESKTOP_E2E_TOKEN`:
      1. Registriert `tauri::Builder::register_uri_scheme_protocol("dc-e2e", ...)` fuer interne E2E-Antworten (`POST dc-e2e://localhost/reply` auf macOS/Linux bzw. `http://dc-e2e.localhost/reply` auf Windows, geprueft gegen `token` im Payload, nur fuer bekannte `request_id`s in einer `HashMap<u64, oneshot::Sender<...>>`).
      2. Ergaenzt in `webview_windows.rs` (ausschliesslich unter `#[cfg(all(debug_assertions, feature = "desktop-e2e"))]`) `dc-e2e:` / `http://dc-e2e.localhost` in `connect-src` nur wenn `DC_DESKTOP_E2E_TOKEN` gesetzt ist.
      3. Startet einen Loopback-HTTP-Server auf `127.0.0.1:0` (authentifiziert via `x-e2e-token`-Header), meldet `DC_DESKTOP_E2E_READY={"port":...}` auf stdout und bietet `GET /health`, `POST /eval` (fuehrt `main_window.eval(...)` aus und wartet auf die `oneshot`-Antwort aus dem echten WebView) und `POST /quit`.
  - **Config- & Trust-Isolation (Prompt-009-konform):**
    - In `trust_store_dir()` (`apps/ide/src-tauri/src/trust.rs`) wird **ausschliesslich** hinter `#[cfg(all(debug_assertions, feature = "desktop-e2e"))]` die Umgebungsvariable `DC_DESKTOP_E2E_CONFIG_DIR` geprueft. Da `app_config_dir()` direkt an `trust_store_dir()` delegiert, landen alle Settings, Layouts, Local History, Provider-Configs und Trust-Stores im Test-`TempDir` — der echte User-Home-/Config-Ordner wird niemals beruehrt.
    - Beim Start des Debug-Harness (`e2e_harness::seed_isolated_trust_from_env()`): wenn BOTH `DC_DESKTOP_E2E_CONFIG_DIR` UND `DC_DESKTOP_E2E_TRUSTED_ROOT` gesetzt sind, wird exakt dieser Temp-Fixture-Pfad vor dem Oeffnen des Fensters im isolierten Temp-Trust-Store als vertraut eingetragen (niemals im echten OS-Config-Ordner, niemals per WebView-IPC).
  - **Statische Verifikation in `scripts/check-ipc-wiring.mjs`:** Prueft zusaetzlich, dass `desktop-e2e` nicht in `default`-Features steht und der `compile_error!`-Release-Guard in `lib.rs` vorhanden ist. Ausserdem wird `cargo check -p dev-commander-ide --release` ausgefuehrt.

### E2: Temp-Fixture-Workspace (`e2e/fixtures/sample-workspace/` + `e2e/desktop/fixture-workspace.ts`)

Pro Testlauf erzeugt `createTempFixtureWorkspace()` ein frisches `fs.mkdtempSync(os.tmpdir() + '/dc-desktop-e2e-')` mit:
- **TypeScript + Vitest Teil:**
  - `package.json` (`type: "module"`, `scripts: { test: "vitest run" }`, `devDependencies: { vitest: "^5.0.0" }`)
  - `tsconfig.json`
  - `vitest.config.ts`
  - `src/math.ts` (Funktion `add(a: number, b: number)`, exportierte Konstante `GREETING`)
  - `src/app.ts` (importiert `add` aus `./math` — fuer Go to Definition / Cross-File Rename / Search / Find in Files)
  - `src/math.spec.ts` (2 echte Vitest-Tests fuer `add` — fuer Test Runner Workflow #8)
  - `src/debug-target.mjs` (kleines Node-Skript mit `calculateSum` — fuer Debug Workflow #7)
  - Symlink `node_modules` -> Repo-Root `node_modules` (falls vorhanden), damit `dc-test` das echte `node_modules/.bin/vitest` komplett offline und schnell findet und ausfuehrt!
- **Rust Teil (zero external crates fuer schnellen `rust-analyzer`-Start):**
  - `Cargo.toml` (`name = "fixture_crate"`, `edition = "2021"`, keine externen Crates)
  - `src/util.rs` (`pub fn compute_total(a: i32, b: i32) -> i32 { a + b }`)
  - `src/lib.rs` (`pub mod util; pub fn run_calc() -> i32 { util::compute_total(2, 3) }`, plus in Test #3 gezielt editierbar fuer echte Diagnose, Go to Definition auf `compute_total` -> `src/util.rs` und Cross-File Rename `compute_total` -> `compute_sum` ueber `src/lib.rs` und `src/util.rs`!)
- **Python Teil:**
  - `py_tools/greeter.py` (`def greet(name: str) -> str: return f"Hello, {name}!"`)
- **Echte Git-Historie:**
  - `git init -b main`, `git config user.name/user.email`, 2 echte Initial-Commits (`chore: initial fixture workspace`, `feat: add util helper`), damit Git Log/Graph, Status, Stage, Commit und Diff sofort echte Daten haben.

### E3: Die 9 Pflicht-Workflows (`e2e/desktop/workflows.spec.ts`)

Jeder Workflow laeuft gegen den echten Tauri-Desktop-Build (`isDesktopRuntime === true`, `window.__TAURI_INTERNALS__` echt, kein Browser-Fake!). Der Fixture-Ordner wird ueber die echte CLI-Arg-Uebergabe (`dev-commander-ide <tempWorkspace>`) geoeffnet (`open_project` + `read_directory_tree`), und alle Interaktionen laufen durch das echte Angular-UI + `Tauri*Backend` -> Rust -> Festplatte:

1. **Workflow 1 (Ordner oeffnen, Datei editieren, speichern, auf Platte pruefen):**
   - Prueft, dass der Projektbaum (`<dc-project-explorer>`) das Fixture-Projekt geladen hat und `src/math.ts` oeffnet (`editor_open_file`).
   - Editiert ueber `<dc-super-editor>` (echter `editor_apply_edit` IPC), speichert (`Cmd/Ctrl+S` -> `editor_save_file`) und prueft direkt in Node via `fs.readFileSync(path.join(ws, 'src/math.ts'))`, dass der neue Inhalt real auf der Festplatte steht.
2. **Workflow 2 (Sonderzeichen/Emoji, Undo/Redo, Multi-Cursor):**
   - Oeffnet `src/app.ts` ueber `<dc-project-explorer>` im echten `<dc-super-editor>`, tippt UTF-8 Sonderzeichen/Umlaute/Emoji (`äöüß 🚀 café — Ω`) ueber `textarea.se-ime-capture` (`InputEvent`), prueft gerenderten Text in `.se-row[data-line="1"] .se-code-line`, setzt per echtem `Cmd/Ctrl+Alt+ArrowDown` (`addCursorBelow`) einen 2. Cursor (prueft `.se-caret >= 2` im DOM), tippt `/*MC*/` in beide Zeilen ueber `textarea.se-ime-capture`, fuehrt echtes Undo (`Cmd/Ctrl+Z`), Redo (`Cmd/Ctrl+Shift+Z`) und Save (`Cmd/Ctrl+S`) ueber das UI aus und prueft Konsistenz zwischen gerendertem DOM, Rust-Rope und Festplatte.
3. **Workflow 3 (LSP: Diagnose, Go to Definition, Rename ueber zwei Dateien):**
   - Erkennung realer Language Server ueber `lsp_detect_servers` (`TypeScript`: `vtsls`/`typescript-language-server` oder `RustAnalyzer`: `rust-analyzer`) plus echter `--version`-Healthcheck.
   - Wenn KEIN realer ausfuehrbarer Server installiert ist -> explizites `test.skip(true, 'LSP nicht ausgefuehrt: ...')` (niemals Fake-Gruen!).
   - Wenn ein realer Server gefunden wird (in CI: `typescript-language-server` fuer `src/app.ts` + `src/math.ts`, oder `rust-analyzer` fuer `src/lib.rs` + `src/util.rs`):
     - Startet den echten Server (`lsp_start_server`), oeffnet beide Dateien, fuehrt einen echten Typfehler ein -> wartet auf echte `publishDiagnostics`-Diagnose aus Rust `dc-lsp` (sichtbar in `lsp_get_diagnostics` und oeffnet `<dc-problems-panel>` im UI), repariert die Zeile -> Diagnose verschwindet.
     - Fuehrt Go to Definition (`lsp_definition`) auf dem Funktionsaufruf aus -> prueft Ziel-Datei und -Zeile (`src/math.ts` bzw. `src/util.rs`) und oeffnet die Ziel-Datei im `<dc-super-editor>`-UI.
     - Fuehrt Rename (`lsp_rename` + `lsp_apply_workspace_edit`) ueber zwei Dateien aus -> prueft in Node auf Platte sowie im Editor-UI, dass BEIDE Dateien atomar umbenannt wurden!
4. **Workflow 4 (Terminal: Kommando ausfuehren, Ausgabe lesen):**
   - Oeffnet das Terminal-Panel (`<dc-shell-console>`) ueber den Left-Stripe-Button, wartet auf die eigene automatisch gestartete PTY-Session der Komponente (`.tpv-xterm-host[data-session-id]`, `textarea.xterm-helper-textarea`, `.xterm-rows` — kein separater roher `shell_spawn_session`-Aufruf!), sendet `printf 'DC_E2E_TERM_%s\n' OK_42` + `Enter` direkt ueber `textarea.xterm-helper-textarea` und liest das real von der OS-Shell ausgewertete `DC_E2E_TERM_OK_42` aus `.xterm-rows` im DOM.
5. **Workflow 5 (Git: stage, commit, Log zeigt Commit, Diff oeffnet):**
   - Aendert `src/math.ts` auf Platte (`// git-e2e-change`), oeffnet `<dc-git-browser>`, wechselt auf den `Changes`-Tab, oeffnet den Working-Tree-Diff ueber Klick auf `src/math.ts` (`<dc-file-compare>` zeigt `// git-e2e-change` im DOM), stagt ueber `button[aria-label="Stage src/math.ts"]`, tippt `"e2e: verify real git commit"` in `textarea[aria-label="Commit message"]` und klickt `Commit` (kein rohes `git_stage_file`/`git_commit`!). Wechselt nach `Working tree is clean.` auf den `Log`-Tab, prueft den Commit im Log-DOM, klickt die Commit-Zeile in der GuiExpert-Tabelle (`dc-data-grid`), klickt `src/math.ts` (`.dc-gb-file-row`) -> `<dc-file-compare>` oeffnet den Commit-Diff mit `// git-e2e-change`, und prueft zusaetzlich direkt per `git log -1 --pretty=%s` auf Platte.
6. **Workflow 6 (Find in Files und Search Everywhere):**
   - Oeffnet Find in Files (`<dc-find-in-files>`), sucht nach einem eindeutigen Token (`DC_FIXTURE_UNIQUE_MARKER`) via echtem `workspace_search` (Rust `ignore` + `regex` + `Channel`), verifiziert Trefferzeile und Datei.
   - Oeffnet Search Everywhere (`<dc-quick-nav>`), tippt `greeter.py` -> waehlt das Ergebnis `.dc-quick-nav-item` fuer `greeter.py` aus und prueft, dass `<dc-super-editor>` die Datei oeffnet und `def greet(name: str)` anzeigt.
7. **Workflow 7 (Debug: Breakpoint in Node-Skript wird getroffen — ehrlicher erwarteter Fehlschlag bis Prompt `020`):**
   - Nutzt die generierten Rust->TS-Typen `LaunchConfiguration` (`type: 'node'`, `request: 'launch'`) und `BreakpointSpec` aus `packages/tauri-adapters/src/generated/ipc-types.ts`.
   - Ruft real `debug_start_session` fuer `src/debug-target.mjs` auf und prueft **VOR** `test.fail(...)`, dass KEIN Serde-/Schema-Fehler (`invalid args` / `missing field` / `unknown field`) auftritt (ein Schema-Fehler wuerde den Test sofort HART fehlschlagen lassen!).
   - Erst nach dem Nachweis, dass der Request das echte Rust-DAP-Backend erreicht hat (Befund B2: `"Debug adapter for 'node' is not installed or unavailable..."`), aktiviert der Test `test.fail(true, ...)` fuer die Breakpoint-Stopp-Assertion (`paused` auf Zeile 2). Sobald Prompt `020` JS/TS-Debugging repariert, meldet Playwright dies als unerwarteten Pass und erinnert an das Entfernen von `test.fail`.
8. **Workflow 8 (Test Runner: Vitest-Fixture laeuft, Ergebnis im Baum):**
   - Oeffnet Test Explorer (`<dc-test-explorer>`), entdeckt Tests ueber `test_discover_workspace`, fuehrt `test_run_suite` (`framework: 'vitest'`) gegen das echte Vitest-Fixture aus und verifiziert, dass die echten Testergebnisse (`adds positive numbers`, `adds negative numbers`) als `passed` im Testbaum erscheinen!
9. **Workflow 9 (Agent gegen lokalen Loopback-Fake-LLM-Server: Tool-Call, Diff in Review-Queue, Apply, Rollback):**
   - Startet lokalen Node HTTP-Server auf `127.0.0.1:0` (OpenAI-kompatibles `/v1/chat/completions`), speichert `localOpenAi`-Provider mit `baseUrl: http://127.0.0.1:<port>` im isolierten Temp-Config-Dir via `ai_save_providers`.
   - Startet echten Agent-Run (`ai_agent_run`) ueber `<dc-ai-agent-panel>` / `AiAgentService`:
     - Turn 1: Fake-LLM liefert Tool-Call `read_file("src/math.ts")` -> Rust liest echte Datei von Platte und liefert Inhalt an Fake-LLM zurueck.
     - Turn 2: Fake-LLM liefert Tool-Call `propose_edit("src/math.ts", ...)` -> Diff landet in Review-Queue (`changeSets` / `Diff Review` im UI).
     - Turn 3: Fake-LLM schliesst mit Textantwort ab.
   - Klickt Apply (`ai_agent_apply_changeset`) -> prueft in Node auf Platte, dass `src/math.ts` die Aenderung enthaelt und ein Checkpoint erstellt wurde.
   - Klickt Rollback (`ai_agent_restore_checkpoint`) -> prueft in Node auf Platte, dass `src/math.ts` byte-genau auf den Originalzustand zurueckgesetzt wurde!

---

### E4: Generierte IPC-Typen (Rust -> TypeScript) & Vertragstests

- **Bibliothek:** `ts-rs = { version = "12.0.1", features = ["serde-json-impl", "no-serde-warnings"] }` (stabile v12, MIT, Rust 1.78+, volle `serde(rename_all = "camelCase")`- & Tagged-Enum-Kompatibilitaet — stabiler als `specta` RC). `THIRD_PARTY_NOTICES.md` wird entsprechend ergaenzt.
- **Abdeckung (`#[derive(TS)]` + `export_ipc_types` Binary):**
  - Alle IPC-DTO-Typen fuer saemtliche Domain-Backends — insbesondere ALLE 49 bisherigen handgeschriebenen `Rust*`/`Raw*`-Interfaces in `apps/ide/src/app/core/backend/tauri-domain-backends.ts` sowie Kern-DTOs fuer die uebrigen Domain-Backends (`Core`/`Workspace`/`Search`/`Packages`/`Editor`/`Diff`/`Git`/`Shell`/`Docker`/`Lsp`/`Sql`/`Ai`/`AiAgent`/`Debug`/`Test`/`Http`/`Extensions`/`Security`/`CodeAnalysis`/`Architecture`/`Productivity`/`Services`/`WebStudio`/`Profiler`/`Marketplace`/`RemoteK8s`/`Collab`) erhalten `#[derive(TS)]` (mit `#[ts(type = "number")]` fuer JSON-`u64`/`i64`/`usize`/`isize`-Felder, da `serde_json` diese als JSON-`number` serialisiert).
  - Neuer Generator-Binary `apps/ide/src-tauri/src/bin/export_ipc_types.rs`:
    1. Exportiert alle 320 `TS`-Typen (Response- UND zentrale Request-DTOs wie `LaunchConfiguration`, `BreakpointSpec`, `SpawnShellRequest`, `TestRunRequest`, `ContainerRunRequest`, `WorkspaceSearchOptions`, `CreateGistRequest` sowie alle 14 `IdeBackendApi`-DTOs) deterministisch sortiert plus `export type IdeIpcCommandName = ...` (alle 477 Commands aus `command_manifest::APP_COMMANDS`) in `packages/tauri-adapters/src/generated/ipc-types.ts` (re-exportiert als `@dev-commander/tauri-adapters/ipc-types`).
    2. Serialisiert echte Rust-Struct-Instanzen per `serde_json::to_value` fuer jedes der 27 Domain-Backends (22 in `tauri-domain-backends.ts` + 4 in `packages/tauri-adapters` + `IdeBackendApi`) sowie die zentralen Request-Payloads in `packages/tauri-adapters/src/generated/ipc-contract-fixtures.ts` (re-exportiert als `@dev-commander/tauri-adapters/ipc-fixtures`).
  - **Ersetzen handgeschriebener DTOs:** Alle 49 handgeschriebenen `interface Rust*` / `interface Raw*`-Interfaces in `apps/ide/src/app/core/backend/tauri-domain-backends.ts` sowie alle 14 handgeschriebenen DTO-Duplikate in `apps/ide/src/app/core/backend/ide-backend.api.ts` wurden geloescht und durch Imports/Re-Exports aus `@dev-commander/tauri-adapters/ipc-types` ersetzt; zusaetzlich erzwingen `tauri-domain-backends.ts` und `packages/tauri-adapters/src/shell.ts` die generierten Request-DTOs auf ausgehenden IPC-Payloads.
  - **Drift-Check (`scripts/check-ipc-types.mjs`):**
    - `pnpm ipc:types:generate`: fuehrt `export_ipc_types` aus und formatiert die Ausgabedateien mit Prettier.
    - `pnpm ipc:types:check`: fuehrt `export_ipc_types` in ein Temp-Verzeichnis aus, formatiert die Temp-Dateien mit Prettier und vergleicht Byte-fuer-Byte gegen die versionierten Dateien `packages/tauri-adapters/src/generated/ipc-types.ts` und `packages/tauri-adapters/src/generated/ipc-contract-fixtures.ts`. Bei Abweichung -> Exit 1 mit Diff-Hinweis! Eingebunden in `pnpm check`, `.github/workflows/ci.yml` und `.github/workflows/release.yml` (`preflight`).
  - **Vertragstests (`apps/ide/src/app/ipc-contract-generated.spec.ts`):**
    - Mindestens 1 Vertragstest pro Domain-Backend (alle 27 Backends inkl. `IdeBackendApi` + 4 Standalone-Adapter + 22 Domain-Backends):
      - Verwendet echte Rust-`serde_json`-Fixtures aus `ipc-contract-fixtures.ts`.
      - Prueft Typ-Zuweisbarkeit gegen die generierten `ts-rs`-Typen (`satisfies GeneratedType`).
      - Prueft den Befehl-Namen gegen `IDE_IPC_COMMANDS` (`IdeIpcCommandName`).
      - Prueft sowohl ausgehende **Request-Serialisierung** (`LaunchConfiguration` mit `type`/`request` statt `adapterKind`, `BreakpointSpec[]`, `SpawnShellRequest`, `TestRunRequest`, `ContainerRunRequest`, `WorkspaceSearchOptions`, `CreateGistRequest`) als auch eingehende **Response-Deserialisierung** ueber den echten `Tauri*Backend`-Mapper.
  - **Nachweis absichtlicher IPC-Fehler (Abschnitt 6 unten wird mit echtem Befehlslauf befuellt):**
    - Nach Implementierung wird absichtlich ein Feldname/Command-Name in Rust geaendert, `pnpm ipc:types:check` und der Vertragstest ausgefuehrt (beides schlaegt nachweislich fehl), das Protokoll hier dokumentiert und der Fehler sauber rueckgaengig gemacht.

---

### E5: Bereinigungsplan fuer die Testpyramide (Audit aller 66 Frontend-Specs)

Grundsatz: **Keine echten Verhaltenstests abschwaechen!** Pure Functions, UI-Interaktionen, A11y, Security/Trust-Regeln, Settings-Transaktionen und `Tauri*Backend`-Vertraege bleiben voll erhalten. Bereinigt werden ausschliesslich Tests, die nur interne Browser-Seed-/Demo-Daten zurueckpruefen (ohne injiziertes Backend).

| Datei | Vorher (Befund) | Massnahme (Nachher) | Begruendung |
|---|---|---|---|
| `packages/ide-workbench/src/ai-agent/ai-agent.spec.ts` | 3 Tests ohne injiziertes Backend pruefen nur hardcoded Browser-Seed-Schritte (`runGoal`, `runReview`, `askCodebase`, `selectedChangeFile`) | Auf echtes Verhalten umgestellt: injiziert typisiertes `AI_AGENT_BACKEND_API` + `DESKTOP_RUNTIME` (Desktop-Modus startet leer ohne Seed-Daten; `runGoal` delegiert an `runLiveAgent`, forwarded Approvals ueber `respondApproval`, uebernimmt `applyChangeSet` / `restoreCheckpoint`; `runReview` & `askCodebase` delegieren an Backend mit Secret-Redaction; Panel-Component emittiert `openDiffReview` aus echten Backend-ChangeSets). | Prompt 010 nennt diese Datei explizit als Beispiel fuer Tests ohne Backend. |
| `packages/ide-workbench/src/analysis/code-analysis.spec.ts` | 3 Tests ohne Backend pruefen hardcoded `INITIAL_METRICS`, `INITIAL_CLONES`, `INITIAL_DEAD_CODE` | Auf echtes Verhalten umgestellt: injiziert `CODE_ANALYSIS_BACKEND_API` + `DESKTOP_RUNTIME`; prueft leeren Desktop-Start, Hotspot-Filterung, CSV/JSON-Export, Clone-Compare, Safe-Delete-Delegation und Index-Refresh ueber echte Backend-Antworten. | Prueft reale Filter-/Export-/Delegationslogik statt Seed-Echo. |
| `packages/ide-workbench/src/profiler/profiler.spec.ts` | 3 Tests ohne Backend pruefen hardcoded `fr-editor`/`fr-rope`, `pid 41280` und Fake-`stepInstruction()` | Auf echtes Verhalten umgestellt: injiziert `PROFILER_BACKEND_API` + `DESKTOP_RUNTIME`; prueft leeren Desktop-Start, Laden echter CPU-/Heap-Report-Daten ueber Backend, Flamegraph-Zoom/Search/Diff-Filter, echte `attachProcessRequested`-Emission und Ausblenden von Fake-Step-Aktionen auf Desktop. | Entfernt Abhaengigkeit von Demo-PIDs und Prompt-009-entfernten Simulations-Aktionen. |
| `packages/ide-workbench/src/web-studio/web-studio.spec.ts` | 3 Tests ohne Backend pruefen Fake-`127.0.0.1:8088`, Fake-`evalConsoleExpression('location.href')` und Seed-DOM/Network/API | Auf echtes Verhalten umgestellt: injiziert `WEB_STUDIO_BACKEND_API` + `DESKTOP_RUNTIME`; prueft Device-Viewport/Rotation-Berechnung, echte `startPreviewServer`/`evaluateCdpExpression`/`parseApiSpec`-Delegation, `buildCurlCommand`, `generateHttpRequest` und Event-Emission aus Backend-Daten. | Testet echtes Verhalten & cURL/HTTP-Generierung statt Fake-Preview-URLs. |
| `packages/ide-workbench/src/services-panel/services-panel.spec.ts` | Tests pruefen Seed-Ports `1460`/`3000`, `notif-1` und Seed-Profilnamen ohne Backend | Auf echtes Verhalten umgestellt: injiziert `WORKBENCH_SERVICES_BACKEND_API` + `DESKTOP_RUNTIME`; prueft echte Hydration von Tasks/Ports/Profilen aus Backend, Notification-DND/Severity-Filter/Unread-Counter, `LightEdit`-Anzeige und Click-Emission von `notificationAction`/`portOpenRequested`. | Verifiziert Store-/UI-Verhalten gegen explizite Test-Daten statt impliziter Browser-Seeds. |
| `packages/ide-workbench/src/security/security-center.spec.ts` | Test 2 & 3 pruefen `scanSampleContent`, Seed-`envVars` (`sk-local-demo-placeholder`), und Fake-`restartProcess` (`pid + 17`) | Auf echtes Verhalten umgestellt: behaelt alle echten Tests (`redactSecretsInText`, Capability-Gates, IEEE-754-RAM-Rundung) und ersetzt Seed-`envVars`/Fake-`restartProcess`-Assertions durch injiziertes `SECURITY_CENTER_BACKEND_API` + `DESKTOP_RUNTIME` (Maskierung/Reveal auf geladenen Env-Eintraegen, Secret-Scan-Delegation, sanitisierter Bundle-Export). | Prueft Sicherheitsverhalten statt Fake-PID-Inkrementen. |
| `packages/ide-workbench/src/productivity/productivity.spec.ts` | Test 3 & 4 pruefen Seed-SSR-Treffer, Seed-TODOs und Fake-`DockableToolWindow`-Hierarchie | Auf echtes Verhalten umgestellt: behaelt echte Behavioral-Tests (Recent-Locations-Cap 40, Scratch-JSON-Validator, Macro-Record/Playback, Zen/Screencast-Modes, Actions-on-Save, Component-Rendering) und prueft SSR/TODO/Timeline-Filterung gegen injiziertes `PRODUCTIVITY_BACKEND_API` statt impliziter Browser-Seeds. | Keine Schwaechung echter Produktivitaets-Logik, 0 Seed-Abhaengigkeit. |
| `apps/ide/src/app/wave4.spec.ts` | Test `015` ruft nur `docker.initialize()` gegen `BrowserDockerBackendFake` auf und prueft `containers().length > 0` | Test `015` (reines Seed-Echo) entfernt; echte Pure-Function-Tests `006` (AST), `008` (Search/Bookmarks), `010` (Diff/Merge) vollstaendig erhalten. | Docker-Adapter-Verhalten wird bereits real durch `sql-docker-wave4.spec.ts` + generierten IPC-Vertragstest geprueft. |
| `apps/ide/src/app/wave5.spec.ts` | Tests `011` (`InMemoryGitBackend` > 5 Seed-Commits), `013` (`LspService` > 0 Seed-Diagnostics), `014` (`DatabaseService` > 0 Seed-Connections) sind reine Seed-Echos | Seed-Echo-Tests `011`, `013`, `014` entfernt; echte Tests `007` (JSON/JSONPath/XPath/Emmet/GFM), `012` (Framework-Codegen) und `017` (Settings-Transaktion/Cancel) vollstaendig erhalten. | Git, LSP und SQL haben echte Adapter-/Unit-Tests + generierte IPC-Vertraege + Desktop-E2E. |
| `apps/ide/src/app/wave6.spec.ts` | Enthaelt ausschliesslich 1 Seed-Echo-Test (`016`: `AiAssistantService` liefert >= 4 Seed-Provider und Fake-Inline-Proposal) | Datei geloescht. | Vollstaendig ersetzt durch echte Tests in `ai-provider-routing-catalog.spec.ts`, `ai-mcp-agent-wave4.spec.ts`, `ipc-contract-generated.spec.ts` und Desktop-E2E Workflow #9. |
| `apps/ide/src/app/wave3-platform.spec.ts` | Tests fuer Prompts 037-044 pruefen ueberwiegend Browser-Seed-Listen (`indexedFiles() > 0`, `frames().length > 0`, `runSampleExtension()`, `prod-eu-central`, `simulateIncomingGuest`) | Seed-Echo-Tests fuer 037-044 entfernt (ihre echten Desktop-Vertraege leben in `honest-desktop-ui-security.spec.ts`, `platform-wave4.spec.ts`, `indexer-security-arch-wave4.spec.ts`, `web-studio-profiler-wave4.spec.ts`, `ai-mcp-agent-wave4.spec.ts` und den umgestellten Package-Specs); echte Verhaltenstests (Icons/ContextMenu/CommandHistory 034, CopyPath/Gist/Label 034, SVG-Sanitization 039, App-Shell Trust-Sync & Honest-Statusbar 045) vollstaendig erhalten! | Eliminiert redundante Browser-Seed-Echos ohne Verlust echter Integrations-Pruefungen. |

---

### E6: CI-Matrix & Release-Bundle-Smoke-Test

- **`.github/workflows/ci.yml`:**
  - `on:` ergaenzt `schedule: [{ cron: '0 3 * * *' }]` (naechtlicher Lauf) und `workflow_dispatch:`.
  - Job `verify` fuehrt `pnpm check` aus, das ab sofort auch `pnpm ipc:types:check` enthaelt.
  - Neuer Job `e2e-desktop`:
    - `ubuntu-latest` und `windows-latest`: laufen auf **jedem Push und Pull Request** (`tauri-driver` via `cargo install tauri-driver --locked`, `xvfb-run` + `webkit2gtk-driver` auf Linux, vorinstallierter `msedgedriver` auf Windows).
    - `macos-latest`: laeuft mindestens **naechtlich** (`github.event_name == 'schedule' || github.event_name == 'workflow_dispatch'`) ueber die Debug-Bridge (`desktop-e2e`).
- **`.github/workflows/release.yml`:**
  - `preflight` installiert Linux-Tauri-Systempakete (`libwebkit2gtk-4.1-dev`, `libappindicator3-dev`, `librsvg2-dev`, `patchelf`) + Rust-Toolchain (`dtolnay/rust-toolchain@stable` + `Swatinem/rust-cache@v2`), damit `pnpm ipc:types:check` (`cargo run -p dev-commander-ide --bin export_ipc_types`) zuverlaessig laeuft.
  - Neuer Schritt `Smoke-test built CLI and desktop app bundle` nach dem Bauen der Release-Binaries / Bundles:
    - Prueft `dc --version` (exakte Uebereinstimmung mit `package.json`-Version) und `dc --help` auf allen 3 Plattformen (auch im `dry_run` fuer `dc`!).
    - Startet bei echten Bundles (`inputs.dry_run != true`) die gebaute Dev Commander IDE-App (`Dev Commander.app/Contents/MacOS/dev-commander-ide` auf macOS, `target/<target>/release/dev-commander-ide` unter direktem `Xvfb :99` auf Linux, `dev-commander-ide.exe` mit `cygpath -w`-konvertierten Pfaden auf Windows), verifiziert Prozessstabilitaet UND echten Fenster-Nachweis pro OS (`MainWindowHandle != 0` auf Windows, `xwininfo -display :99 -root -tree` auf Linux, `osascript` / CoreGraphics auf macOS mit ehrlichem Headless-Log-Fallback) sowie dass `DC_DESKTOP_E2E_READY=` im Release-Binary niemals ausloest!

---

## 3. Verifikationsplan

1. `pnpm ipc:types:generate` & `pnpm ipc:types:check` gruen; Nachweis eines absichtlichen IPC-Feld-/Namensfehlers (Fehler + Rueckbau) im Abschnitt 4 dokumentiert.
2. `pnpm test:e2e:desktop` laeuft lokal auf macOS gegen das echte Tauri-Debug-Binary (`dev-commander-ide`) und protokolliert alle 9 Pflicht-Workflows ehrlich (Workflow 7 als erwarteter `test.fail` bis Prompt `020`, Workflow 3 mit echtem `rust-analyzer` oder ehrlichem `skipped`).
3. `cargo check -p dev-commander-ide --release` beweist, dass im Standard-/Release-Build kein Test-Hook kompiliert wird; zusaetzlich beweist `cargo check -p dev-commander-ide --release --features desktop-e2e`, dass der `compile_error!`-Guard greift.
4. `pnpm check` 100 % gruen (inkl. `ipc:types:check`, `ipc:check`, `boundaries:check`, `format:check`, `lint`, `test`, `build:all`, `rust:fmt`, `rust:lint`, `rust:test`).
5. `docs/architecture.md` (Abschnitt Teststrategie) aktualisiert; `prompts/README.md` Zeile `010` auf `In Abnahme` gesetzt (noch nicht nach `prompts/done/` verschoben).

---

## 4. Nachweis: Absichtlicher IPC-Fehler & real gefundener Produktions-Bug

### 4.1 Real gefundene Produktions-Drifts durch Typ-Generierung
1. **`TauriWorkbenchServicesBackend` Layout-Schema (`tauri-domain-backends.ts`):** Beim Ersetzen der 49 handgeschriebenen `Rust*`/`Raw*`-DTOs meldete `ng build` sofort 6 Typfehler: Die handgeschriebene Schnittstelle `RustProfileStoreState` erwartete `layout.left?.activeTool` / `layout.right?.activeTool` / `layout.bottom?.activeTool`, waehrend das echte Rust-Modell `dc_core::WorkspaceLayout` `leftDock.primaryToolId`, `rightDock.primaryToolId`, `bottomDock.activeToolId` serialisiert. Sowohl `toFrontendProfileStore` als auch `saveProfileStore` wurden auf das echte Rust-Schema korrigiert.
2. **`IdeBackendApi` DTO-Drifts (`apps/ide/src/app/core/backend/ide-backend.api.ts`):** Beim Ersetzen der 14 handgeschriebenen DTO-Duplikate wurden zwei weitere stille Drifts aufgedeckt und beseitigt:
   - `SafeDeleteUsageDto` definierte `{ filePath, lineNumber, preview }`, waehrend Rust `dc_core::SafeDeleteUsage` real `{ filePath, relPath, line, column, lineText, referenceKind }` serialisiert.
   - `ShellProfile` fehlte das Pflichtfeld `custom: boolean` (und `env?: Record<string, string> | null`), und `IgnoreFileStatusDto` / `HistorySnapshotDto` hatten verkuerzte Teilmengen der echten Rust-Felder.

### 4.2 Nachweis 1: Absichtliche Feldnamen-Aenderung in Rust (`SecretFinding.rule_id`)
Aenderung (temporaer in `crates/dc-core/src/security.rs`): `#[serde(rename = "ruleIdBrokenIntentional")]` auf `SecretFinding.rule_id`.

Ausgefuehrter Befehl: `pnpm ipc:types:check`
```text
Exported 296 Rust IPC TypeScript types + 477 command names.
IPC type drift check FAILED (Rust DTOs and generated TS types diverged):
  - ipc-types.ts: DRIFT detected at line 2653
    committed: "  ruleId: string;"
    generated: "  ruleIdBrokenIntentional: string;"
  - ipc-contract-fixtures.ts: DRIFT detected at line 1148
    committed: "      ruleId: \"aws-access-key\","
    generated: "      ruleIdBrokenIntentional: \"aws-access-key\","

Run `pnpm ipc:types:generate` to update generated IPC types and fixtures.
ELIFECYCLE Command failed with exit code 1.
```
Aenderung anschliessend sauber rueckgaengig gemacht; `pnpm ipc:types:check` danach wieder gruen (`PASSED`).

### 4.3 Nachweis 2: Absichtlicher IPC-Command-Namensfehler (`git_status` -> `git_status_broken`)
Aenderung (temporaer in `packages/tauri-adapters/src/git.ts:35`): `invokeCommand<GitStatusSummary>('git_status_broken', ...)`.

Ausgefuehrter Befehl: `pnpm --filter @dev-commander/ide exec ng test --watch=false --include src/app/ipc-contract-generated.spec.ts`
```text
FAIL |ide| src/app/ipc-contract-generated.spec.ts > 4. TauriGitBackend deserializes real Rust GitStatusSummary
AssertionError: Command "git_status_broken" is missing from generated IDE_IPC_COMMANDS: expected false to be true
  ❯ assertKnownRustCommand src/app/ipc-contract-generated.spec.ts:125
  ❯ TauriGitBackend.getStatus packages/tauri-adapters/src/git.ts:35
Test Files  1 failed (1)
Tests  1 failed | 26 passed (27)
Command failed with exit code 1
```
Aenderung anschliessend sauber rueckgaengig gemacht; danach `27 passed (27)`.

---

## 5. Abschluss-Nachweis: Real-Desktop-E2E, gefundene Produktions-Bugs & Release-Beweis

### 5.1 Zusaetzlich durch Real-Desktop-E2E gefundene Produktions-Bugs (Workflow #8 & #3)
1. **`TestNode.children` / `TestNode.tags` fehlten auf Blatt-Knoten (`packages/ide-workbench/src/testing/testing.service.ts`, `apps/ide/src/app/core/backend/tauri-domain-backends.ts`):** Rusts `dc_test::TestNode` nutzt `#[serde(default, skip_serializing_if = "Vec::is_empty")]`, sodass echte IPC-Antworten auf Test-Blattknoten kein `children`-Feld enthielten. `TestRunnerService.discover()` und `collectLeafTests()` liefen in einen stillen `TypeError` (durch Browser-Fake-Tests nie entdeckt, da der Fake immer `children: []` setzte). Behoben durch `normalizeTestNode` in `TauriTestBackend.discoverTests` und `TestRunnerService`.
2. **`TestRunRequest.framework: null` & `--coverage`-Default bei `Run All` (`packages/ide-workbench/src/testing/testing.service.ts`, `apps/ide/src/app/core/backend/tauri-domain-backends.ts`):** Bei Filter `'All Frameworks'` sendete `TestRunnerService.runAll()` `framework: null` an Rust `test_run_suite` (wo `framework: TestFramework` Pflichtfeld ist) und erzwang `--coverage` (was Vitest ohne `@vitest/coverage-v8` abbrechen liess). Behoben durch automatische Aufloesung des erkannten Primar-Frameworks + `runAll(collectCoverage = false)` (explizites `runAll(true)` bleibt erhalten) + Suffix-Matching relativer vs. absoluter Dateipfade in `applyRunResults`.
3. **Vitest 5 `--reporter=json` Dateiausgabe (`crates/dc-test/src/runner.rs`):** Vitest 5.1.2 schreibt JSON-Reports standardmaessig nach `.vitest/json/output.json` und gibt auf stdout nur `JSON report written to <path>` aus. `dc-test` liest nun diese Report-Datei sauber aus (inkl. Entfernen alter Reports vor jedem Lauf und neuem Unit-Test `parses_vitest_5_json_report_written_to_file`).
4. **Nebenbefund `dc-lsp` (Workflow #3):** Auf dieser macOS-Maschine ist `~/.cargo/bin/rust-analyzer` ein nicht-installierter `rustup`-Proxy-Shim (Exit-Code 1). `dc-lsp::detect_servers` meldet den Shim allein anhand des Datei-Vorhandenseins; Workflow #3 prueft daher real `--version` und meldet bei fehlender ausfuehrbarer Binary ehrlich `skipped` (in CI wird `typescript-language-server` installiert, sodass Workflow #3 dort voll durchlaeuft inkl. `<dc-problems-panel>` & Editor-UI-Pruefung).
5. **Nachweis Workflow #7 (Befund B2 statt Serde-Fehler):** Mit generiertem `LaunchConfiguration` (`type: 'node'`, `request: 'launch'`) erreicht `debug_start_session` nachweislich das Rust-DAP-Backend ohne Serde-Fehler; echter Diagnose-Output: `{"errorMessage":"Debug adapter for 'node' is not installed or unavailable. Install 'js-debug-dap / ms-vscode.js-debug' (or VS Code's adapter extension) and verify it is on PATH.","state":"error","stoppedLine":null}`. Ein Serde-Schema-Check laeuft explizit VOR `test.fail(...)`, sodass künftige Schema-Fehler den Test hart fehlschlagen lassen.
6. **Fixture `.gitignore` (`e2e/fixtures/sample-workspace/.gitignore`):** `node_modules/` ignorierte nur echte Verzeichnisse, nicht den Symlink `node_modules` unter macOS/Linux; geaendert auf `node_modules`, damit `Working tree is clean.` nach dem UI-Commit in Workflow #5 real eintritt.

### 5.2 Testpyramiden-Bereinigung (Ist-Ergebnis)
- Alle 7 umgestellten `packages/ide-workbench/src/**/*.spec.ts`-Dateien (`ai-agent`, `analysis`, `profiler`, `web-studio`, `services-panel`, `security`, `productivity` — zusammen 22 backend-getriebene Verhaltenstests) waren zuvor von `@angular/build:unit-test` ueberhaupt nicht ausgefuehrt worden. Sie sind jetzt ueber `apps/ide/src/app/ide-workbench-packages.spec.ts` aktiv in `pnpm test` eingebunden (`50 Test Files, 364 passed`).
- Reine Seed-Echo-Tests wurden aus `wave3-platform.spec.ts`, `wave4.spec.ts` (Test 015), `wave5.spec.ts` (Tests 011, 013, 014) entfernt; `wave6.spec.ts` wurde vollstaendig geloescht. Alle echten Verhaltenstests blieben ungeschwaecht erhalten.

### 5.3 Release-Build-Nachweis (0 % Test-Hooks in Produktion)
- `cargo check -p dev-commander-ide --release` -> gruen (Standard-Release-Build kompiliert `e2e_harness.rs` nicht mit).
- `cargo check -p dev-commander-ide --release --features desktop-e2e` -> bricht deterministisch am `compile_error!` in `apps/ide/src-tauri/src/lib.rs` ab.
- `pnpm ipc:check` prueft zusaetzlich statisch, dass `desktop-e2e` nicht in Default-Features steht, der `compile_error!`-Guard existiert und `e2e_harness.rs` 0 `#[tauri::command]` definiert.
