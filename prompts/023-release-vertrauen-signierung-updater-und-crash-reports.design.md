# Design-Dokument: Prompt 023 - Vertrauenswuerdiges Release (Signierung, Notarisierung, Auto-Updater, Crash-Reports)

> **Prompt:** `prompts/023-release-vertrauen-signierung-updater-und-crash-reports.md`
> **Abhaengigkeiten (verifiziert in `prompts/done/`):** `009` (Ehrliche Desktop-UI & Security-Haertung), `010` (Real-Tauri-E2E & Test-Wahrheit)
> **Status:** Design erstellt vor Code-Aenderungen

---

## 1. Ist-Abgleich im Repository

Direkte Verifikation im Code vor Beginn der Umsetzung:

| Bereich | Ist-Zustand im Code | Luecke fuer Prompt 023 |
|---|---|---|
| **macOS Signierung & Entitlements** | `apps/ide/src-tauri/tauri.conf.json:51-55` hat `hardenedRuntime: true` und `signingIdentity: null`, aber **keine** `Entitlements.plist` (`entitlements` fehlt). Alle 4 Standalone-Apps (`apps/{super-editor,file-compare,git-browser,shell}-app/src-tauri/tauri.conf.json`) haben gar keinen `bundle.macOS`-Block. | Minimale `Entitlements.plist` anlegen und in allen 5 Apps unter `bundle.macOS` referenzieren; `release.yml` um Developer-ID-Signierung, Notarisierung, Stapling, `codesign --verify`, `stapler validate` und `spctl --assess` erweitern. |
| **Release-Pipeline (`.github/workflows/release.yml`)** | Matrix baut nur 3 Targets (`universal-apple-darwin`, `x86_64-pc-windows-msvc`, `x86_64-unknown-linux-gnu`). Keine Signier-Gates fuer `v*`-Tags, kein Linux-arm64, kein Windows-arm64, kein SBOM, kein `cargo audit`/`pnpm audit`, kein `latest.json`. `gh release create` uebergibt `--notes-file CHANGELOG.md` (gesamtes Changelog statt aktueller Version). | Matrix auf 5 Targets erweitern (`linux-arm64`, `windows-arm64`), fail-closed Release-Tag-Gate fuer macOS- & Updater-Secrets, Release-Notes-Extraktor (`scripts/extract-release-notes.mjs`), Updater-Manifest-Generator (`scripts/generate-updater-manifest.mjs`), CycloneDX-SBOM-Generator (`scripts/generate-sbom.mjs`), `cargo audit` & `pnpm audit` Gate. |
| **Auto-Updater** | `tauri-plugin-updater` fehlt in `Cargo.toml`, `apps/ide/src-tauri/Cargo.toml` und `lib.rs`. Kein Update-Channel, keine Policy-Sperre, keine kryptografische Signaturpruefung, keine Release-Notes-/Neustart-UI mit Dirty-Buffer-Schutz. | `tauri-plugin-updater` v2 integrieren, Tauri-freie Engine in `crates/dc-core/src/updater.rs` (Minisign/Ed25519 via `minisign-verify`, HTTPS-only + Redirect-Schutz, Streaming-Byte-Limit, Policy via `DC_DISABLE_AUTO_UPDATER=1` & `policy.json`, Kanaele `stable`/`beta`), Tauri-Commands in `release_commands.rs`, lazy-loaded UI + Notification Center + Dirty-Buffer-Bestaetigung. |
| **Crash- & Fehlerberichte** | `crates/dc-core/src/diagnostics.rs` besitzt `RotatingLogger` (`app_config_dir()/logs/dev-commander.log`) mit Secret-Redaction und `export_sanitized_diagnostics_bundle`. Es gibt jedoch keinen `std::panic::set_hook`, keinen WebView-Global-Error-Handler, keine lokale Crash-Persistenz mit Pfad-/Code-Scrubbing und keine `PRIVACY.md`. | `crates/dc-core/src/crash_reports.rs` (striktes Scrubbing von Home-/Workspace-Pfaden, Benutzernamen, Secrets und Code-Inhalten; atomische Persistenz + Rotation unter `app_config_dir()/crash-reports/`; Eintrag in `RotatingLogger`), Rust-Panic-Hook in `lib.rs`, WebView `error`/`unhandledrejection`-Capture, Opt-in-Vorschau & "Export Report as File", `PRIVACY.md`. |
| **Paketmanager-Manifeste** | Kein `packaging/`-Verzeichnis im Repository. | `packaging/homebrew/dev-commander.rb`, `packaging/winget/` (x64 + arm64), `packaging/linux/` (Flatpak + AUR) konsistent auf `1.0.0` (geprueft via `pnpm version:check`). |
| **Bundle- & Dateigroessen-Budget (Prompt 024)** | `apps/ide/angular.json` erzwingt `initial`: max `1.48 MB` Warning / `1.50 MB` Error (aktuell genau bei `1.48 MB`!). `scripts/check-boundaries.mjs` erzwingt max. 1.000 Zeilen fuer alle neuen Dateien und verbietet Wachstum bei Altdateien in `scripts/file-size-allowlist.json` (z. B. `settings-store.service.ts` bei 1.314 / Cap 1.315!). | Alle neuen Release-/Updater-/Crash-Services und UI-Komponenten konsequent ueber neue Secondary-Entrypoints (`@dev-commander/ide-workbench/release`, `/release-service`) + `@defer` + `lazyDesktopBackend` laden; `settings-store.service.ts` NICHT vergroessern; jede neue Datei deutlich unter 1.000 Zeilen halten. |

---

## 2. Verbindliche Eigentuemer-Entscheidungen

| Entscheidung | Verbindliche Festlegung | Umsetzung |
|---|---|---|
| **E1: Signierung (macOS vs. Windows)** | **macOS Developer-ID-Signierung, Notarisierung, Stapling & minimale Entitlements** verbindlich fuer Release-Tags (`v*`). **Windows Authenticode** vorerst ehrlich als optional/offen (optionaler Hook bei gesetzten Secrets; bricht Windows-Builds ohne Secrets NICHT ab). Dev-Builds / `workflow_dispatch` laufen ohne Secrets weiter. | `release.yml` erzwingt bei `refs/tags/v*` (fail-closed) macOS-Signier-/Notarisierungs-Secrets + `TAURI_SIGNING_PRIVATE_KEY`; Windows Authenticode und Linux GPG-AppImage-Signierung laufen als optionale Hooks und sind in `README.md` & `docs/architecture.md` offen dokumentiert. |
| **E2: Auto-Updater-Hosting** | **GitHub Releases** (keine eigenen Hosting-Kosten): `stable` -> `https://github.com/krocon/dev-commander/releases/latest/download/latest.json`, `beta` -> `https://github.com/krocon/dev-commander/releases/download/beta/latest.json`. | Fest als Standard-Endpunkte in `crates/dc-core/src/updater.rs`, `apps/ide/src-tauri/tauri.conf.json` und `scripts/generate-updater-manifest.mjs`. |
| **E3: Versionierung** | Bleibt bei **`1.0.0`** (alle P0-Prompts `009`-`014`, `018`, `020` sowie `015`-`017`, `019`, `021`, `022`, `024` sind bereits abgenommen und in `prompts/done/` archiviert). | Alle Manifeste (`package.json`, `Cargo.toml`, `tauri.conf.json`, `packaging/*`) bleiben synchron auf `1.0.0`; `pnpm version:check` bleibt gruen. |

---

## 3. Architektur-Design

### 3.1 Minimale macOS Entitlements (`apps/ide/src-tauri/Entitlements.plist`)

Bei `hardenedRuntime: true` werden ausschliesslich die minimal notwendigen Entitlements gesetzt:

- `com.apple.security.network.client` (`true`): Ausgehendes HTTPS fuer Auto-Updater, KI-Provider, LSP-/Debug-Adapter-Registry, Open VSX, HTTP-Client und Git-Remotes.
- `com.apple.security.network.server` (`true`): Lokale Loopback-Server (`127.0.0.1`) fuer IDE-MCP-Server, statische Web-Studio-Preview (`41730-41737`) und Live-Share-Host.
- `com.apple.security.cs.allow-jit` (`true`): Erforderlich fuer `WKWebView` JavaScriptCore JIT sowie `wasmtime` JIT fuer gebuendelte Tree-sitter `.wasm`-Sprachpakete unter Hardened Runtime.
- `com.apple.security.cs.allow-unsigned-executable-memory` (`true`): Erforderlich fuer `WKWebView`/`wasmtime` RWX-Code-Seiten unter macOS Hardened Runtime.

**Bewusst NICHT enthalten:**
- Kein `com.apple.security.cs.disable-library-validation` (keine unsignierten Fremd-Dylibs im Prozess).
- Kein `com.apple.security.cs.disable-executable-page-protection`.
- Kein `com.apple.security.app-sandbox` (eine IDE muss PTY-Shells, `git`, `cargo`, `node`, LSP-/DAP-Server und beliebige Nutzer-Workspaces ausfuehren; Keychain-Zugriff funktioniert unter Developer-ID + Hardened Runtime ohne Sandbox-Ausnahmen).

Referenziert in:
- `apps/ide/src-tauri/tauri.conf.json` (`"entitlements": "Entitlements.plist"`)
- Alle 4 Standalone-Apps (`"entitlements": "../../ide/src-tauri/Entitlements.plist"`, `"hardenedRuntime": true`, `"minimumSystemVersion": "12.0"`, `"signingIdentity": null`).

### 3.2 Release-Pipeline, Security-Gates, SBOM & Packaging

1. **Matrix (5 Plattform-Ziele in `.github/workflows/release.yml`):**
   - `macos-latest` (`universal-apple-darwin`, `app,dmg`, CLI `macos-arm64`)
   - `windows-latest` (`x86_64-pc-windows-msvc`, `msi,nsis`, CLI `windows-x64`)
   - `windows-11-arm` (`aarch64-pc-windows-msvc`, `msi,nsis`, CLI `windows-arm64`)
   - `ubuntu-latest` (`x86_64-unknown-linux-gnu`, `appimage,deb,rpm`, CLI `linux-x64`)
   - `ubuntu-24.04-arm` (`aarch64-unknown-linux-gnu`, `appimage,deb,rpm`, CLI `linux-arm64`)
2. **Preflight & Fail-Closed Release-Gate:**
   - Alle Workspace-Gates (`boundaries:check`, `ipc:check`, `ipc:types:check`, `icons:check`, `version:check`, `notices:check`).
   - Sicherheits-Audit-Gate: `cargo audit` (via `taiki-e/install-action` / `cargo-audit`) und `pnpm audit --audit-level=high` (auch in `ci.yml` dokumentiert/integriert).
   - Release-Notes-Extraktion fuer die exakte Zielversion ueber `scripts/extract-release-notes.mjs` (bricht ab, wenn Version nicht in `CHANGELOG.md` vorhanden).
   - **Fail-Closed Secrets-Gate nur auf `refs/tags/v*`:** Prueft, dass `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, Notarisierungs-Credentials (`APPLE_ID`+`APPLE_PASSWORD`+`APPLE_TEAM_ID` oder `APPLE_API_KEY`+`APPLE_API_ISSUER`+`APPLE_API_KEY_PATH`) und `TAURI_SIGNING_PRIVATE_KEY` vorhanden sind. Bei `workflow_dispatch` laufen unsignierte Dev-Builds ohne Secrets weiter.
3. **macOS Signierung, Notarisierung, Stapling & Verifikation:**
   - Importiert Zertifikat in temporaere Keychain (wenn Secrets vorhanden), baut `@dev-commander/ide` mit `--config '{"bundle":{"createUpdaterArtifacts":true}}'` (bei vorhandenem `TAURI_SIGNING_PRIVATE_KEY`).
   - Notarisierung via Tauri CLI + explizites Stapling (`xcrun stapler staple`) und Verifikation (`codesign --verify --deep --strict --verbose=2`, `xcrun stapler validate`, `spctl --assess --type exec --verbose=4`).
4. **Windows & Linux Hooks:**
   - Windows: optionaler Authenticode-Signier-Hook (nur wenn `WINDOWS_CERTIFICATE` & `WINDOWS_CERTIFICATE_PASSWORD` gesetzt sind, mit RFC-3161-Zeitstempel); bricht ohne Secrets nicht ab.
   - Linux: optionaler GPG-Signatur-Hook fuer `.AppImage` (`.asc`) wenn `LINUX_GPG_PRIVATE_KEY` gesetzt; `SHA256SUMS.txt` wird immer fuer alle Artefakte erzeugt.
5. **Updater-Manifest (`latest.json`) & CycloneDX SBOM:**
   - `scripts/generate-updater-manifest.mjs`: sammelt `.app.tar.gz`/`.sig`, `.nsis.zip`/`.sig`, `.AppImage`/`.sig` fuer alle Plattform-Targets und erzeugt das Tauri-v2-`latest.json` (sowie ggf. `beta`-Release-Upload bei Prerelease-Tags wie `v1.0.0-beta.1`).
   - `scripts/generate-sbom.mjs`: erzeugt deterministisch `dev-commander-<version>-sbom.cdx.json` (CycloneDX 1.5 JSON) aus `Cargo.lock` + `pnpm-lock.yaml` ohne externe Node-Abhaengigkeiten.
6. **Paketmanager-Manifeste (`packaging/`):**
   - `packaging/homebrew/dev-commander.rb` (Homebrew Cask, `1.0.0`)
   - `packaging/winget/krocon.DevCommander.{yaml,installer.yaml,locale.en-US.yaml}` (`1.0.0`, `x64` + `arm64`)
   - `packaging/linux/io.github.krocon.devcommander.yml` (Flatpak) & `packaging/linux/PKGBUILD` (AUR), beide `1.0.0`
   - `scripts/check-version.mjs` prueft diese Manifeste mit.

### 3.3 Auto-Updater-Architektur (`crates/dc-core/src/updater.rs` + `tauri-plugin-updater`)

- **Tauri-freie Kernlogik (`crates/dc-core/src/updater.rs`):**
  - `UpdateChannel` (`stable` | `beta`) -> feste HTTPS-GitHub-Releases-URLs.
  - `ReleaseSettings` (`app_config_dir()/release_settings.json`): `autoUpdateEnabled` (Default `true`), `updateChannel` (Default `stable`), `crashReportingOptIn` (Default `false`), `usageTelemetryOptIn` (Default `false`), `crashReportEndpoint` (Default `None`).
  - `UpdaterPolicyStatus`: ausgewertet in Rust aus:
    1. Umgebungsvariable `DC_DISABLE_AUTO_UPDATER` (`1`, `true`, `yes`, `on`),
    2. Richtliniendatei `app_config_dir()/policy.json` (`{ "disableAutoUpdater": true, "reason": "..." }`).
    Ist die Policy aktiv, werden sowohl automatische als auch manuelle Update-Checks sowie Downloads/Restarts hart in Rust blockiert.
  - **Transport- & Kryptografie-Haertung:**
    - `validate_updater_url(url, allow_loopback_http)`: Erzwingt `https://`, lehnt eingebettete Credentials ab. Loopback-`http://127.0.0.1` / `http://localhost` ist **nur** unter `#[cfg(test)]` bzw. `#[cfg(all(debug_assertions, feature = "desktop-e2e"))]` erlaubt.
    - Custom `reqwest::redirect::Policy`: max. 5 Redirects, prueft jedes Redirect-Ziel erneut (kein HTTPS -> HTTP Downgrade!).
    - Streaming-Download mit harten Groessenlimits (`MAX_MANIFEST_BYTES = 1 MiB`, `MAX_ARTIFACT_BYTES = 512 MiB`).
    - Echte **Minisign/Ed25519-Signaturpruefung** ueber `minisign-verify` (`MIT`, 0 externe Abhaengigkeiten): prueft Signatur gegen vertrauenswuerdigen oeffentlichen Schluessel. Manipuliertes Artefakt ODER manipulierte Signatur ODER fremder Schluessel liefert harten Fehler (`DcErrorCode::ValidationFailed`).
    - SemVer-Vergleich (`is_newer_version`) inkl. Prerelease-Handling (`1.0.0` < `1.1.0`, `1.1.0-beta.1` < `1.1.0`).
- **Tauri-Bridge (`apps/ide/src-tauri/src/release_commands.rs`):**
  - `tauri-plugin-updater` v2 (`2.14.1`) in `apps/ide/src-tauri/Cargo.toml` + `lib.rs` (`.plugin(tauri_plugin_updater::Builder::new().build())`) und in `tauri.conf.json` (`plugins.updater` mit gueltigem Minisign-Public-Key; **niemals** ein privater Schluessel im Repo!).
  - `updater_install_and_restart` prueft **zwingend** `state.has_any_unsaved_changes()` in Rust: sind ungespeicherte Buffer vorhanden und `confirm_unsaved_mode` ist `None`, bricht der Command mit `DcErrorCode::Conflict` ab. Erst nach expliziter Nutzer-Entscheidung (`SaveAll` / `HotExitSnapshot` / `Discard`) darf ein Neustart erfolgen!
  - Bei `HotExitSnapshot` schreibt Rust alle offenen schmutzigen Buffer atomisch in das bestehende `RecoveryJournal` (`dc_core::RecoveryJournal`), bevor der Neustart ausgefuehrt wird.

### 3.4 Crash- & Fehlerberichte + `PRIVACY.md` (`crates/dc-core/src/crash_reports.rs`)

- **Quellen:**
  1. **Rust-Panic-Hook (`lib.rs`):** `std::panic::set_hook` verkettet mit dem Default-Hook. Erfasst Panic-Payload, Datei/Zeile und Backtrace, bereinigt alles ueber `scrub_crash_text`, schreibt atomisch nach `app_config_dir()/crash-reports/crash-<ts>-<id>.json` (mit Rotation auf max. 50 Dateien / 128 KB je Bericht) UND loggt einen redigierten `LogLevel::Error`-Eintrag via `RotatingLogger` ins Error Logging Center.
  2. **WebView-Fehlerhandler (Frontend):** Globale `window` `error`- und `unhandledrejection`-Listener melden Fehler ueber `crash_report_record_webview_error` an Rust (dort ebenfalls Scrubbing + atomische Crash-Datei + `RotatingLogger`-Eintrag).
- **Striktes Scrubbing (`scrub_crash_text`):**
  - Nutzer-Home-Verzeichnisse (`$HOME`, `%USERPROFILE%`, `/Users/<name>/...`, `/home/<name>/...`, `C:\Users\<name>\...`) -> `<HOME>/...`
  - Aktive Workspace-Pfade -> `<WORKSPACE>/...`
  - OS-Benutzernamen (`$USER`, `%USERNAME%`) -> `<USER>`
  - API-Keys/Tokens/Credentials (`redact_secrets_in_text` + Bearer/GitHub/OpenAI/Anthropic/Slack/AWS/Google/PEM-Blöcke + `password=`/`token=`/`secret=`) -> `[REDACTED]`
  - Code-Inhalte (Fenced Code Blocks ` ```...``` `, `sourceCode:`/`bufferContent:`-Felder, mehrzeilige Code-Snippets) -> `[CODE_REDACTED]`
- **Opt-In-Vorschau & Export:**
  - `usageTelemetryOptIn`: Default `false` (keine Nutzungs-Telemetrie).
  - `crashReportingOptIn`: Default `false`.
  - Vor jedem Export/Versand zeigt das UI den **exakten redigierten JSON-Inhalt** in einer Vorschau (`crash_report_preview`).
  - Ohne konfigurierten Endpunkt (Standard) lautet die Aktion ehrlich **"Export Report as File"** (`crash_report_export`): schreibt entweder ueber nativen OS-Speichern-Dialog (`tauri_plugin_dialog`) oder (fuer automatisierte Tests/Schnellexport ohne freien Pfad-Parameter) strikt begrenzt in `app_config_dir()/crash-reports/exports/crash-export-<id>.json`.

### 3.5 IPC-Vertrag (10 neue Commands, 0 `config_dir`-Parameter)

Alle 10 Commands leben in `apps/ide/src-tauri/src/release_commands.rs`, sind `async fn`, lagern Disk-I/O in `spawn_blocking` aus, werden in `lib.rs`, `command_manifest.rs` und `permissions/main-ide.toml` registriert (NICHT in `detached-editor.toml`, und mutierende/Updater-Commands sind in `scripts/check-ipc-wiring.mjs` `forbiddenInDetached` gelistet):

| Command | Eingabe | Rueckgabe (`ts-rs`) | Zweck |
|---|---|---|---|
| `release_get_settings` | - | `ReleaseStatusSnapshot` | Settings, Policy-Status, aktuelle Version, Plattform-Target, Endpunkt-URL |
| `release_save_settings` | `settings: ReleaseSettings` | `ReleaseStatusSnapshot` | Persistiert `release_settings.json` atomisch |
| `updater_check` | `manual: bool` | `UpdateCheckOutcome` | Prueft Policy, holt Manifest (HTTPS-only), vergleicht SemVer |
| `updater_verify_and_stage` | `manifest: Option<UpdateCheckOutcome>` | `UpdateStageResult` | Laedt Artefakt gestreamt (Limit), prueft Minisign/Ed25519-Signatur, meldet `hasUnsavedChanges` |
| `updater_install_and_restart` | `request: UpdateInstallRequest` | `UpdateInstallOutcome` | Erzwingt Dirty-Buffer-Guard (Hot-Exit / Save / Discard), installiert & startet neu |
| `crash_report_record_webview_error` | `input: WebViewCrashInput` | `CrashReportSummary` | Scrubbt WebView-Fehler, schreibt Crash-Datei + `RotatingLogger` |
| `crash_report_list` | - | `Vec<CrashReportSummary>` | Listet lokale Crash-Berichte (neueste zuerst) |
| `crash_report_preview` | `report_id: String` | `CrashReportPreview` | Liefert exakten redigierten JSON-Inhalt & Redaction-Zaehler fuer Vorschau |
| `crash_report_export` | `report_id: String, use_native_dialog: bool` | `CrashReportExportResult` | Exportiert redigierten Bericht als Datei (nativer Dialog oder `crash-reports/exports/`) |
| `crash_report_delete` | `report_id: String` | `bool` | Loescht einzelnen lokalen Crash-Bericht (confined per ID-Validierung) |

### 3.6 Frontend-Architektur & Bundle-Budget-Schutz

- **Neue Secondary-Entrypoints in `packages/ide-workbench`:**
  - `@dev-commander/ide-workbench/release` -> `UpdateReleaseDialogComponent`, `SettingsReleasePageComponent`
  - `@dev-commander/ide-workbench/release-service` -> `ReleaseTrustService`
  - Token `RELEASE_TRUST_BACKEND_API` + schlanke Interfaces in `packages/ide-workbench/src/release/release.models.ts` (re-exportiert in `entrypoints/tokens.ts`).
- **Lazy Backend (`apps/ide/src/app/core/backend/domains/release-backend.ts`):**
  - Registriert in `app.config.ts` via `lazyDesktopBackend(() => import('./core/backend/domains/release-backend')...)` -> 0 Bytes im Initial-Bundle!
- **Notification Center & Update Dialog:**
  - Nach Startup-Verzoegerung ruft die IDE (nur auf Desktop, wenn Policy & Setting aktiv) `updater_check(false)` ueber den Lazy-Service auf. Bei verfuegbarem Update wird eine Notification im `WorkbenchServicesStore` (`Notification Center`) eingetragen (`actionCommandId: 'release.openUpdateDialog'`).
  - Klick auf Notification-Action oder Action `"Check for Updates..."` oeffnet `<dc-update-release-dialog>` via `@defer (when wb.updateDialogOpen())` in `WorkbenchModalsHostComponent`.
  - Im Dialog: Release-Notes, Signatur-Status, `"Later"`, `"Restart Now"` (mit explizitem Dirty-Buffer-Dialog bei ungespeicherten Dateien!).
- **Settings-Seite `"Updates & Privacy"` (`updates-privacy`):**
  - Neuer Eintrag im Settings-Tree (`SETTINGS_TREE`) unter `updates-privacy` ("Updates & Privacy"). Da `SettingsDialogComponent` selbst bereits per `@defer` geladen wird, bleibt das Initial-Bundle unveraendert unter `1.48 MB`!

---

## 4. Testplan

1. **Rust Unit- & Integrationstests (`dc-core`, `dev-commander-ide`):**
   - `updater`: lokaler Loopback-HTTP-Server liefert `latest.json` + Ed25519/Minisign-signiertes Artefakt fuer `1.1.0` (bei installierter `1.0.0`) -> `UpdateAvailable` + Signaturpruefung OK; **manipuliertes Artefakt -> harter Signaturfehler**; **manipulierte Signatur -> harter Signaturfehler**; falscher Public Key -> Fehler; Policy-Disable via `DC_DISABLE_AUTO_UPDATER=1` und via `policy.json` blockiert Check & Stage; HTTPS-only lehnt `http://example.com` ab; Redirect auf `http://` wird blockiert; Streaming-Byte-Limit bricht uebergrosse Antworten ab.
   - `crash_reports`: lokale atomische Persistenz + Rotation bei >50 Berichten; Scrubbing entfernt Home-Pfade (Unix & Windows), Workspace-Pfade, Benutzernamen, API-Keys (`sk-...`, `ghp_...`, `Bearer ...`, `AKIA...`) und Code-Bloecke vollstaendig; Export schreibt exakten redigierten Inhalt; Opt-in-Defaults (`crashReportingOptIn == false`, `usageTelemetryOptIn == false`).
   - `release_commands`: Dirty-Buffer-Guard verweigert Neustart mit `Conflict`, erlaubt nach Hot-Exit-Snapshot; kein `config_dir`-Parameter; `RotatingLogger`-Eintrag bei WebView-Crash.
2. **Node-Skript-Tests (Vitest / Node test):**
   - `scripts/extract-release-notes.mjs`: extrahiert exakt nur die Zielversion aus mehrstufigem `CHANGELOG.md` (nicht das gesamte Changelog), schlaegt bei fehlender Version fehl.
   - `scripts/generate-updater-manifest.mjs` & `scripts/generate-sbom.mjs`: deterministische Ausgabe & gueltiges JSON-Schema.
3. **Frontend Vitest (`apps/ide/src/app/release-updater-crash-prompt023.spec.ts` + `ipc-contract-generated.spec.ts`):**
   - Updater-UI: Notification Center Eintrag, Release-Notes-Ansicht, `"Later"`, `"Restart Now"`, **Dirty-Buffer-Bestaetigung vor Neustart** (Cancel / Save All / Hot-Exit), Policy-Disable-Banner (`Disabled by enterprise policy`).
   - Crash-Report-UI: Opt-in-Default `false`, redigierte Vorschau, `"Export Report as File"`, WebView-Fehler-Capture.
   - Generierter IPC-Vertragstest #35 gegen echte Rust-`serde_json`-Fixtures.
4. **Echter Desktop-E2E (`e2e/desktop/release-updater-crash.spec.ts`, echte Tauri-App ohne `SKIP_BUILD`):**
   - Startet lokalen Loopback-Update-Server mit frischem Ed25519/Minisign-Schluesselpaar:
     - Installierte `1.0.0` erkennt `1.1.0`, zeigt Notification & Release-Notes, verifiziert gueltige Signatur.
     - Manipuliertes Artefakt auf `/tampered` schlaegt mit hartem Signaturfehler fehl.
     - Bei ungespeichertem Editor-Buffer blockiert `"Restart Now"` den sofortigen Neustart und zeigt Dirty-Buffer-Rueckfrage.
     - Policy-Datei `policy.json` (`disableAutoUpdater: true`) sperrt den Updater im echten Desktop-Build sichtbar als `"Disabled by enterprise policy"`.
     - WebView-Fehler erzeugt lokale Crash-Datei unter `configDir/crash-reports/` mit gescrubbtem Home-/Workspace-Pfad & redigiertem Secret, landet im Error Logging Center (`security_list_logs`), zeigt Vorschau und exportiert bereinigte Datei.
5. **Gesamt-Gates:**
   - `pnpm check` gruen (inkl. `boundaries:check`, `ipc:check`, `ipc:types:check`, `version:check`, `notices:check`, `build:all` mit 0 Bundle-Budget-Warnungen, `rust:lint`, `rust:test`).
   - `cargo check -p dev-commander-ide --release` gruen.
   - `pnpm test:e2e:desktop` komplett gruen (0 failed, 0 skipped).
