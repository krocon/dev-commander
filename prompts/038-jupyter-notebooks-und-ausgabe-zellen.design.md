# Design-Notiz 038: Jupyter Notebooks (`.ipynb`) & Interaktive Ausgabe-Zellen (Folge-037)

> **Roadmap-Bezug:** Folge-037 in [`docs/followup-roadmap.md`](../docs/followup-roadmap.md)
> **Datum:** 2026-12-21
> **Regelwerk:** `AGENTS.md`, `.agents/rules/angular-22.md`, `.agents/rules/rust-guidelines.md`, `.agents/rules/tauri-monorepo.md`

---

## 1. Verifikation des Ist-Zustands im Repository

Vor dem Entwurf wurden folgende Architektur- und Code-Fakten direkt im Repository geprueft:

1. **Workspace & Rust-Abhaengigkeiten (`Cargo.toml`):**
   - Der Cargo-Workspace umfasst 25 reine Crates unter `crates/` (alle ohne `tauri`-Abhaengigkeit), `apps/tauri-bridge`, `apps/ide/src-tauri` und die 4 Standalone-Apps.
   - Bereits vorhandene Workspace-Dependencies reichen fuer ein vollstaendiges, natives, plattformuebergreifendes Jupyter-Protokoll ohne C-Bibliotheken (`libzmq`) aus: `tokio` (`net`, `process`, `io-util`, `sync`, `time`, `fs`), `ring` (`0.17`, HMAC-SHA256), `sha2`, `base64`, `serde`, `serde_json`, `ts-rs` (`12.0.1`), `dc-core` (`atomic_write_bytes`, `DcError`, `DcErrorCode`).
2. **Editor-Integration (`packages/super-editor`):**
   - `packages/super-editor/src/super-editor.component.html` hostet spezialisierte Dateiansichten (`<dc-editor-image-viewer>`, `<dc-editor-svg-preview>`, Markdown-Split) direkt innerhalb der `.se-workspace`-Flaeche unterhalb von `<dc-editor-tab-bar />` per `@defer`.
   - Dadurch bleiben Editor-Tabs, Dirty-Status, `Cmd+S`, Split-Panes, Breadcrumbs, Switcher, Recent Files und Tab-Kontextmenues ohne Sonderlogik fuer `.ipynb` erhalten.
   - `packages/super-editor/src/safe-html.ts` und `dcSafeHtml` bieten bereits eine getestete Allowlist-Sanitization fuer HTML, Markdown und SVG (ohne `innerHTML`-Zuweisungen fuer untrusted Strings; Modern Web Guidance `sanitize-untrusted-html`).
3. **Grenzen, Dateigroessen & Bundle-Budget:**
   - `scripts/check-boundaries.mjs` verbietet Imports von `@dev-commander/ide-workbench` aus `packages/super-editor` sowie neue Dateien > 1.000 Zeilen.
   - `@dev-commander/ide` Initial-Bundle liegt bei `1,30 MB` raw (Ziel `< 1,35 MB`, Warnung `1,48 MB`). Das gesamte Notebook-UI wird per `@defer (when isNotebookActiveBuffer())` lazy geladen und erhoeht das Initial-Bundle praktisch nicht.
   - `packages/ui-kit/src/actions/action-catalog.service.ts` steht exakt an seinem Allowlist-Cap (`1334` Zeilen). Neue Notebook-Actions werden in einer eigenen Datei `packages/ui-kit/src/actions/notebook-actions.ts` definiert und modular eingebunden.
4. **Trust- & IPC-Vertrags-Gates:**
   - `scripts/check-ipc-wiring.mjs` prueft `0` tote/fehlende Commands, `command_manifest.rs`-Synchronitaet und dass jeder Eintrag in `DANGEROUS_COMMANDS` zwingend `require_trusted_workspace` / `require_trusted_workspace_or_active` aufruft.
   - `scripts/check-ipc-types.mjs` generiert via `apps/ide/src-tauri/examples/export_ipc_types.rs` alle TypeScript-Typen (`packages/tauri-adapters/src/generated/ipc-types.ts`) und Vertrags-Fixtures.

---

## 2. Architektur-Entscheidung

### 2.1 Tauri-freier Rust-Core: `crates/dc-notebook`

Ein neuer reiner Workspace-Crate `crates/dc-notebook` (0 `tauri`-Abhaengigkeiten, 100 % unit- und integrationstestbar auf macOS, Linux und Windows):

| Modul | Verantwortung |
|---|---|
| `src/models.rs` | Domänen- & IPC-DTOs (`NotebookDocument`, `NotebookCell`, `NotebookCellType`, `NotebookOutput`, `NotebookKernelSpec`, `NotebookSessionInfo`, `NotebookExecutionState`, `NotebookStreamEvent`, `NotebookSaveResult`), alle mit `serde(rename_all = "camelCase")` und `ts_rs::TS`. |
| `src/nbformat.rs` | Verlustfreier nbformat-v4-Parser & -Serializer: erhaelt unbekannte Top-Level-, Notebook-Metadata- und Cell-Metadata-Felder (`serde_json::Map`), normalisiert `source` (String oder `Vec<String>`), generiert deterministische Zell-IDs (nbformat 4.5), berechnet Inhalts-Revision (SHA-256) fuer konfliktsicheres Speichern, prueft Dateigroessenlimit (`MAX_NOTEBOOK_BYTES = 32 MiB`) und speichert atomar ueber `dc_core::atomic_write_bytes`. |
| `src/kernels.rs` | Kernel-Discovery: liest `jupyter kernelspec list --json` (bounded, timeout-gesichert), durchsucht Standard-Kernelspec-Pfade (macOS/Linux/Windows) und lokale Python-Umgebungen (`.venv`/`venv`/System-Python mit `ipykernel`). **Trust-Regel:** Workspace-lokale `.venv`/Projekt-Kernelspecs werden im Restricted Mode (`workspace_trusted == false`) strikt ausgelassen. Unterstuetzt optionales `DC_NOTEBOOK_EXTRA_KERNELSPECS_DIR` fuer isolierte Tests. |
| `src/zmtp.rs` | Reines Async-Tokio-ZMTP-3.0-Protokoll (`NULL`-Mechanismus, `DEALER`-Sockets fuer `shell`/`control`, `SUB`-Socket fuer `iopub`, Multipart-Frames inkl. Short/Long-Length). Keine C-/`libzmq`-Systemabhaengigkeit -> garantiert fehlerfreie Cross-Platform-Builds auf macOS arm64, Linux x64 und Windows x64/arm64. |
| `src/protocol.rs` | Jupyter Wire Protocol v5.3: Multipart-Frames (`<IDS|MSG>`), HMAC-SHA256-Signatur & -Verifikation via `ring::hmac` (plus leere Signatur bei leerem Key gemaess Spezifikation), `kernel_info_request`, `execute_request`, `interrupt_request`, `shutdown_request` sowie Dekodierung von `stream`, `execute_result`, `display_data`, `update_display_data`, `error`, `status`, `clear_output`. |
| `src/session.rs` | `NotebookKernelManager`: startet Kernel-Kindprozesse mit sicherem Connection-File (`0o600` unter Unix, Loopback `127.0.0.1`, ephemeral freie Ports, CSPRNG-HMAC-Key via `getrandom`), verbindet `shell`/`control`/`iopub`, fuehrt Zellen aus und streamt `NotebookStreamEvent` ueber Callbacks, unterstuetzt `interrupt`, `restart` und `shutdown` inkl. sauberer Prozessbereinigung. |

### 2.2 Sicherheits- & Workspace-Trust-Modell

1. **Workspace Trust (fail-closed im Restricted Mode):**
   - `notebook_load`: reines Lesen & Parsen (mit 32-MiB-Limit, kein Code-Run, kein untrusted HTML-Eval) -> im Restricted Mode erlaubt (analog `editor_open_file`), sodass fremde Notebooks sicher inspiziert werden koennen.
   - `notebook_discover_kernels`: liest Kernelspecs, blendet im Restricted Mode jedoch strikt alle workspace-lokalen Umgebungen (`.venv`, Projekt-Kernelspecs) aus und meldet den Trust-Status ehrlich mit.
   - `notebook_save`, `notebook_start_kernel`, `notebook_execute_cell`, `notebook_interrupt_kernel`, `notebook_restart_kernel`, `notebook_shutdown_kernel`: **alle** als `DANGEROUS_COMMANDS` in `scripts/check-ipc-wiring.mjs` gelistet und in `apps/ide/src-tauri/src/notebook_commands.rs` strikt hinter `require_trusted_workspace` / `require_trusted_workspace_or_active` (fail-closed -> `DcErrorCode::PermissionDenied`, `errors.restrictedMode`).
   - Dedizierte `tauri::test::mock_app()`-Trust-Tests in `apps/ide/src-tauri/src/notebook_trust_tests.rs`.
2. **Kein untrusted HTML/JS & keine externen Netzwerkanfragen durch Ausgaben:**
   - Alle `text/markdown`- und `text/html`-Ausgaben (z. B. pandas DataFrames) laufen zwingend durch `dcSafeHtml` (`packages/super-editor/src/safe-html.ts`), das `<script>`, `<iframe>`, `<object>`, `<form>`, `on*`-Handler, `javascript:` und `data:text/html` vollstaendig entfernt und ohne `innerHTML` per DOM-Fragment einhaengt.
   - `image/svg+xml` laeuft ueber die strenge SVG-Allowlist (`sanitizeSvgToFragment`).
   - `image/png` und `image/jpeg` werden strikt auf gueltiges Base64 geprueft und auf 8 MiB pro Ausgabe begrenzt.
   - `application/javascript` und `text/javascript`-Outputs werden niemals ausgefuehrt, sondern ehrlich als deaktivierter Hinweis angezeigt.
   - Connection-Files liegen im geschuetzten Temp-Verzeichnis mit `0o600`-Rechten (Unix), binden ausschliesslich an `127.0.0.1` und werden beim Shutdown/Drop entfernt.

### 2.3 Tauri IPC-Vertrag (`apps/ide/src-tauri/src/notebook_commands.rs`)

Alle Commands sind `async fn`, lagern blockierende Dateisystem-/Prozessarbeit sauber in `tokio::task::spawn_blocking` bzw. async Tokio aus und liefern `DcResult<T>`:

- `notebook_load(path: String) -> DcResult<NotebookDocument>`
- `notebook_save(path: String, document: NotebookDocument, expected_revision: Option<String>) -> DcResult<NotebookSaveResult>`
- `notebook_discover_kernels(workspace_root: Option<String>) -> DcResult<Vec<NotebookKernelSpec>>`
- `notebook_start_kernel(workspace_root: String, kernel_id: String, notebook_path: String) -> DcResult<NotebookSessionInfo>`
- `notebook_execute_cell(session_id: String, cell_id: String, code: String, on_event: Channel<NotebookStreamEvent>) -> DcResult<NotebookExecutionResult>`
- `notebook_interrupt_kernel(session_id: String) -> DcResult<bool>`
- `notebook_restart_kernel(session_id: String) -> DcResult<NotebookSessionInfo>`
- `notebook_shutdown_kernel(session_id: String) -> DcResult<bool>`
- `notebook_session_status(session_id: String) -> DcResult<Option<NotebookSessionInfo>>`

Alle Kommandos werden in `apps/ide/src-tauri/src/lib.rs`, `apps/ide/src-tauri/src/command_manifest.rs` und `apps/ide/src-tauri/examples/export_ipc_types.rs` registriert und ueber `packages/tauri-adapters` / `apps/ide/src/app/core/backend/domains/notebook-backend.ts` typsicher an Angular angebunden.

### 2.4 Angular-22-Frontend (zoneless, `@defer`-lazy, standalone-faehig)

- **Paket-Verortung:** `packages/super-editor/src/notebook/` (keine Abhaengigkeit auf `ide-workbench`, volle Kompatibilitaet mit `super-editor-app` und `ide`).
  - `notebook.models.ts`: TypeScript-DTOs, `NotebookBackendApi`, `NOTEBOOK_BACKEND_API` InjectionToken.
  - `notebook-in-memory.backend.ts`: Verlustfreier Browser-/Unit-Test-Fallback fuer `.ipynb`-Parsing/Serialisierung (ehrlich ohne Fake-Kernel-Ausfuehrung: meldet im Browser-Modus transparent, dass Kernel-Ausfuehrung die Desktop-Runtime erfordert).
  - `notebook-output-renderer.component.ts`: Sichere Ausgabekomponente fuer `stream` (mit ANSI-SGR-Farb-Parser ohne `innerHTML`), `error` (Traceback), `text/plain`, `application/json` (aufklappbarer JSON-Baum), `text/markdown`, `text/html` (via `dcSafeHtml`), `image/png`/`image/jpeg` und `image/svg+xml`.
  - `notebook-editor.component.ts` + `.css`: Hauptkomponente mit Toolbar (Kernel-Picker, Status-Badge, Run All, Interrupt, Restart, Add Code, Add Markdown, Clear Outputs, Save, Raw-JSON-Umschalter), Zell-Liste (Code/Markdown/Raw, Execution-Count `[n]`/`[*]`, Add/Delete/Move Up/Down/Split/Toggle Type, `Shift+Enter` Run & Advance, `Ctrl+Enter` Run in Place, Edit/Preview-Toggle fuer Markdown-Zellen).
- **Performance & Bundle:**
  - Eingebunden in `packages/super-editor/src/super-editor.component.html` ueber `@defer (when isNotebookActiveBuffer())`, sodass `main.js` nicht waechst.
  - Below-the-fold-Zellen (`$index >= 6`) nutzen `content-visibility: auto; contain-intrinsic-size: auto none auto 120px;` (gemaess Modern Web Guidance `defer-rendering-heavy-content`) ohne Beeintraechtigung der Tastatur-Erreichbarkeit.
- **Design Tokens, i18n & Actions:**
  - Ausschliesslich `--dc-*` / `--ed-*` / `--syn-*` CSS Custom Properties (WCAG AA in allen 24 Themes).
  - EN/DE-Kataloge in `packages/ui-kit/src/i18n/catalogs/en-notebook.ts` und `de-notebook.ts`.
  - Aktionen & Shortcuts in `packages/ui-kit/src/actions/notebook-actions.ts`: `notebook.runCell` (`Shift+Enter`), `notebook.runCellInPlace` (`Ctrl+Enter`), `notebook.runAll`, `notebook.interruptKernel`, `notebook.restartKernel`, `notebook.addCodeCell`, `notebook.addMarkdownCell`, `notebook.clearOutputs`, `notebook.toggleRawSource`.

---

## 3. Test- & Abnahmestrategie

1. **Rust Unit- & Integrationstests (`crates/dc-notebook`):**
   - nbformat-v4-Roundtrip mit unbekannten Metadaten, Multiline-`source`, Zell-IDs, atomarem Save, Revisionskonflikt-Erkennung, 32-MiB-Limit, kaputtem JSON.
   - ZMTP-3.0-Frame-Codec & HMAC-SHA256-Signatur-/Manipulationspruefung.
   - Vollstaendiger End-to-End-Loopback-Test in `crates/dc-notebook/tests/kernel_protocol.rs`: echter in-process ZMTP-3.0-Test-Kernel (`shell`/`control`/`iopub`), `execute_request` -> gestreamte `stream` + `execute_result` + `display_data` (PNG/SVG/HTML/JSON) + `error`, `interrupt_request`, `restart`, `shutdown`.
   - Kernel-Discovery-Tests inkl. Trust-Filter (`.venv`-Ausschluss im Restricted Mode).
2. **Rust Trust-Tests (`apps/ide/src-tauri/src/notebook_trust_tests.rs`):**
   - `tauri::test::mock_app()`: alle mutierenden/ausfuehrenden `notebook_*`-Commands fail-closed im Restricted Mode; Lesen erlaubt.
3. **Frontend Unit- & Security-Tests (Vitest):**
   - `packages/super-editor/src/notebook/notebook-editor.spec.ts`: Zell-Operationen (Add/Delete/Move/Split/Type-Switch), Markdown-Edit/Render, `Shift+Enter`/`Ctrl+Enter`, XSS-Sanitization (`<script>`, `onerror`, `javascript:`, SVG `<script>`), JSON/ANSI/Image-Outputs, Restricted-Mode-Guard.
4. **Echte Desktop-E2E-Spec (`e2e/desktop/notebook.spec.ts`):**
   - Oeffnet eine echte `.ipynb`-Datei in einem isolierten Temp-Workspace am kompilierten Tauri-2-Binary.
   - Verifiziert Zell-Editing, Add/Move/Split, Save auf Platte (verlustfreier nbformat-v4-Check), echte Python-Ausfuehrung ueber einen isolierten Loopback-ZMTP-3.0-Python3-Test-Kernel (`DC_NOTEBOOK_EXTRA_KERNELSPECS_DIR`), gestreamte Text-/JSON-/HTML-/SVG-Ausgaben ohne XSS, Clear Outputs, Toggle Raw JSON und AXE-Barrierefreiheitspruefung.
5. **Abschluss-Gates:**
   - `pnpm check` (`boundaries:check`, `ipc:check`, `ipc:types:check`, `icons:check`, `i18n:check`, `version:check`, `notices:check`, `format:check`, `lint`, `test`, `build:all`, `rust:fmt`, `rust:lint`, `rust:test`, `perf:gate`) + `pnpm test:e2e:desktop -- e2e/desktop/notebook.spec.ts`.
