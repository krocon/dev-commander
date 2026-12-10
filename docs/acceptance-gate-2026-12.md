# Abnahme-Gate-Protokoll - Dev Commander v1.0.0 Beta (Stand 2026-12-10)

> **Prompt:** `prompts/030-abnahme-gate-vergleichstest-und-beta-release.md`
> **Begleitdokumente:**
> - Befund-Nachweis B1-B12 & Frisches Code-Audit: [`prompts/ANALYSE-2026-12-10.md`](../prompts/ANALYSE-2026-12-10.md)
> - Reproduzierbare Benchmarks & Vergleichstest: [`docs/benchmarks-2026-12.md`](benchmarks-2026-12.md)
> - Eigengebrauchs-Protokoll: [`docs/dogfooding-log.md`](dogfooding-log.md)
> - Priorisierte Folge-Roadmap (`031+`): [`docs/followup-roadmap.md`](followup-roadmap.md)

---

## 1. Teil C: Agenten-Szenarien Ende-zu-Ende (real gemessen am Desktop-Build)

**Test-Suite:** [`e2e/desktop/acceptance-gate-agents.spec.ts`](../e2e/desktop/acceptance-gate-agents.spec.ts)
**Ausfuehrungsumgebung:** Echtes kompiliertes Tauri-2-Binary (`dev-commander-ide`), echte isolierte Temp-Git-Repos, lokaler deterministischer OpenAI-Loopback-SSE-Server (`127.0.0.1`), echtes `dc-fake-acp-agent`-Binary, echter IDE-MCP-Server (`Streamable HTTP 2025-11-25`), echtes `typescript-language-server` und echtes `dc-test` (`Vitest`). **0 bezahlte externe API-Aufrufe.**

### 1.1 Gemessene Ergebnisse (Lauf vom 2026-12-10, 4/4 bestanden in 14,7 s)

| # | Szenario | Dauer (Wall-Clock) | Manuelle Eingriffe | Verifizierte Nachweise auf Disk / Protokoll | Kosten (E2E-Harness) | Status |
|---|---|---|---|---|---|---|
| **S1** | **Fehlschlagenden Test per eingebautem Agent beheben -> Diff Review -> Tests-Gate -> Git-Commit** | **7.148 ms** | **5** (Ziel absenden, `run_tests` freigeben, `edit_file` freigeben, Keep All + Apply, Commit) | Baseline Vitest: `1 failed`; Agent ruft `run_tests` -> `read_file` -> `edit_file` (4 LLM-Turns); Diff Review -> Apply schreibt `return a - b;` auf Disk; Verified Vitest: `3 passed, 0 failed`; `git log -1` + `git status` clean | `$0,00` (Loopback-SSE) | **Bestanden** |
| **S2** | **Drei Aufgaben parallel in Git-Worktrees (1 Built-in + 2 ACP `dc-fake-acp-agent`) -> Diffs vergleichen -> Gewinner mergen** | **2.890 ms** | **3** (3 Worktree-Sessions starten, 3 Diffs vergleichen, Gates + Merge/Cleanup) | 3 getrennte `agent/*`-Branches & Worktrees; Haupt-Repo vor Merge 100 % unveraendert; alle 3 Diffs enthalten jeweilige Aenderung (`worktreeBuiltinOne`, `worktreeAcpTwo`, `worktreeAcpThree`); Tests+Lint+Build-Gate bestanden; nach Merge nur Gewinner `worktreeAcpTwo` auf `main` | `$0,00` (Loopback + `dc-fake-acp-agent`) | **Bestanden** |
| **S3** | **Externer Agent-Prozess (separater OS-Subprocess) nutzt laufenden IDE-MCP-Server ueber HTTP fuer Live-Diagnostics** | **1.944 ms** | **0** (autonome Lockfile-Discovery) | Externer Node-Prozess liest `<configDir>/ide-mcp-server.json`, spricht `initialize` (`2025-11-25`) + `tools/call` `ide_get_diagnostics`, empfaengt echten `TS2322`-Fehler aus laufendem `typescript-language-server`; IDE-MCP-Popover listet Client `external-terminal-agent` + Call Log | `$0,00` (lokales LSP + MCP) | **Bestanden** |
| **S4** | **Abbruch mitten in einer Mehrdatei-Aenderung + Checkpoint-Rollback** | **2.359 ms** | **6** (Multi-File-Run starten, Edit 1 & 2 freigeben, Apply mit Checkpoint, Stop im Stream, Rollback) | Aendert `src/math.ts` + `src/app.ts`; zweiter Lauf mitten im SSE-Stream per Stop-Button abgebrochen (`streamAbortedOnServer: true`, Status `cancelled`); Rollback stellt **beide Dateien byte-identisch** zum Ausgangszustand wieder her (SHA-256 verifiziert, `git status` clean) | `$0,00` (Loopback-SSE) | **Bestanden** |

> **Wichtiger Befund aus S2 (echter Bug durch das Abnahme-Gate gefunden & behoben):**
> Waehrend der ersten Ausfuehrung von Szenario 2 traten **drei reale Nebenlaeufigkeitsfehler** in parallelen Worktree-Sessions auf, die umgehend behoben und durch einen Regressionstest (`crates/dc-ai/tests/worktree_sessions.rs::concurrent_save_and_list_never_clobbers_completed_session_into_interrupted`) abgesichert wurden:
> 1. `apps/ide/src-tauri/src/session_commands.rs:1184`: `approver`, `plan_approver` und `budget_approver` hielten `persist_tx`-Klone ueber `persister_handle.await`, wodurch Built-in-Worktree-Sessions nach `run_agent_loop_v2` dauerhaft im Status `running` stecken blieben (Deadlock).
> 2. `apps/ide/src-tauri/src/session_commands.rs:744-765`: `persist_and_emit_async` schrieb `status = Running` auf Disk, bevor `slot_guard.bind_active_run(...)` die Session-ID in `active_ids` registrierte (TOCTOU-Rennen mit `recover_interrupted_sessions`).
> 3. `crates/dc-ai/src/sessions.rs:745-845`: `MultiSessionStore` synchronisierte Read-Modify-Write auf `index.json` nicht ueber parallele Threads und pruefte in `recover_interrupted_sessions` nicht gegen `full.status.is_active_run()`.

### 1.2 Vorlage fuer optionale Live-Cloud-LLM-Messung (Eigentuemer, kostenpflichtig)

Da Prompt 030 keine bezahlten Cloud-API-Aufrufe durchfuehren darf, steht diese Protokollvorlage fuer den manuellen Live-Abnahmelauf mit echten Cloud-Modellen (z. B. Claude Sonnet / Opus, GPT-5 / o4-mini, Gemini 2.5 Pro) bereit:

| Szenario | Modell / Provider | Wall-Clock-Zeit | Manuelle Eingriffe | Input / Output / Cache Tokens | Geschaetzte Kosten (USD) | Ergebnis / Notizen |
|---|---|---|---|---|---|---|
| S1 (Failing Test -> Fix -> Commit) | Offen (Eigentuemer) | - | - | - | - | - |
| S2 (3x Worktree inkl. Claude Code / Codex ACP) | Offen (Eigentuemer) | - | - | - | - | - |
| S3 (Claude Code / Gemini CLI -> IDE-MCP) | Offen (Eigentuemer) | - | - | - | - | - |
| S4 (Abbruch & Rollback) | Offen (Eigentuemer) | - | - | - | - | - |

---

## 2. Teil D: Qualitaet, Sicherheit, Barrierefreiheit & Multi-OS-Status

### 2.1 Sicherheits- und Sandbox-Testsuiten (real ausgefuehrt am 2026-12-10)

| Pruefung | Kommando / Suite | Ergebnis | Details |
|---|---|---|---|
| **Workspace-Trust-Gesamtsuite** | `cargo test -p dev-commander-ide --lib -- trust::tests remote_trust_tests extension_trust_tests collab_trust_tests sync_onboarding_trust_tests` | **23 passed, 0 failed** (`0,80 s`) | Deckt alle 277 gefaehrlichen Commands (Core, Git, Shell, Docker, K8s, LSP, Debug, Agent/Worktrees, Remote, Extensions, Live Share, Sync/Onboarding) fail-closed im Restricted Mode sowie Traversal-/Spoofing- & Remote-vs-Local-Isolationsgrenzen ab |
| **OS-Sandbox-Suite (macOS Seatbelt)** | `cargo test -p dc-ai --lib sandbox::tests` | **3 passed, 0 failed** (`0,19 s`) | Prueft SBPL-Escaping, Netzwerk-Sperre und reales `/usr/bin/sandbox-exec` (Schreiben im Workspace erlaubt, Schreiben ausserhalb + Netzwerk blockiert) |
| **IPC-Wiring & Trust-Abdeckung** | `pnpm ipc:check` & `pnpm ipc:types:check` | **PASSED** | 661 IDE- + 147 Standalone-Commands, 0 dead/missing/mock, 277 Trust-geschuetzt, 0 `config_dir`-Parameter, 691 generierte TS-Typen synchron |
| **Frontend Dependency Audit** | `pnpm audit` | **PASSED (`0` Schwachstellen)** | Exakte Ausgabe: `No known vulnerabilities found` |
| **Rust Dependency Audit** | `cargo audit` | **Lokal offen (`cargo-audit` nicht installiert); CI-Gate aktiv** | Auf lokalem macOS-Host nicht installiert. In `.github/workflows/ci.yml` (Prompt 030 Fix A1) und `.github/workflows/release.yml` via `taiki-e/install-action@v2` zwingend als `cargo audit --deny warnings` konfiguriert |

### 2.2 Barrierefreiheit (AXE + Screenreader-Protokoll)

- **Automatisierte AXE-Pruefung (real ausgefuehrt am 2026-12-10):**
  - Kommando: `pnpm exec playwright test --project=web e2e/a11y.spec.ts e2e/i18n-german-layout-a11y.spec.ts`
  - Ergebnis: **5 passed (29,8 s)** - **0 kritische und 0 schwerwiegende WCAG-AA-AXE-Verstoesse** ueber alle **10 Light-Themes**, alle **14 Dark-Themes**, Kontrast >= 4.5:1 fuer `--syn-operator` auf `--ed-bg` ueber alle 24 Farbschemata, sowie **deutsches 1024x768-Layout + Onboarding Wizard mit 0 Clipping und 0 AXE-Verstoessen**.
- **Automatisierte Editor-Screenreader-Semantik (Desktop-E2E):**
  - `e2e/desktop/a11y-bidi-vim.spec.ts` verifiziert am echten Tauri-2-Binary synchronisiertes `<textarea>` + `selectionStart`/`selectionEnd`, `aria-live`-Ansagen (`Alt+Shift+L`), `Tab Moves Focus` (`Ctrl+Shift+M`), Accessibility Help `<dialog>` (`Alt+F1`), Tab-Breiten 2/4/8, Bidi/Trojan-Source-Warnungen und den Rust-Vim-Modus.
- **Manuelles Screenreader-Akustikprotokoll (aus `prompts/done/022-editor-barrierefreiheit-bidi-und-vim-modus.design.md`, Abschnitt 7):**
  - **VoiceOver (macOS, Pruefpunkte V1-V8):** **Offen (Manuelle akustische Eigentuemer-Abnahme)** - echte Sprachausgabe kann nicht durch Headless-/DOM-Tests ersetzt werden.
  - **NVDA (Windows, Pruefpunkte N1-N5):** **Offen (Manuelle akustische Eigentuemer-Abnahme auf Windows)**.

### 2.3 Multi-OS Desktop-E2E-Matrix

| Plattform | Transport / Treiber | Status am 2026-12-10 | Beleg / Hinweis |
|---|---|---|---|
| **macOS (`arm64`)** | `debug-bridge` (`desktop-e2e`) | **Lokal real bestanden** | Vollstaendiger Lauf von `pnpm test:e2e:desktop` (ohne `SKIP_BUILD`, alle 20 Specs inkl. `acceptance-gate-agents.spec.ts`) auf diesem Host |
| **Linux (`ubuntu-latest`)** | `xvfb-run` + `tauri-driver` (`webkit2gtk-driver`) | **CI-Workflow konfiguriert, nicht lokal auf macOS ausfuehrbar** | Konfiguriert in `.github/workflows/ci.yml` Job `e2e-desktop` (laeuft bei Push/PR auf GitHub Actions) |
| **Windows (`windows-latest`)** | `tauri-driver` + `msedgedriver` | **CI-Workflow konfiguriert, nicht lokal auf macOS ausfuehrbar** | Konfiguriert in `.github/workflows/ci.yml` Job `e2e-desktop` (laeuft bei Push/PR auf GitHub Actions) |

---

## 3. Teil E: Release-Readiness (`v1.0.0`, `beta`-Kanal & Secrets-Checkliste)

### 3.1 Verifizierte Release-Grundlagen (lokal geprueft)

| Pruefpunkt | Kommando / Datei | Ergebnis |
|---|---|---|
| **Version strikt synchron auf `1.0.0`** | `pnpm version:check` | **PASSED** (`package.json`, `Cargo.toml`, alle 5 `tauri.conf.json`, alle 6 `packaging/`-Manifeste synchron auf `v1.0.0`) |
| **Release-Hilfsskripte** | `pnpm release:scripts:test` | **8/8 passed** (Version-scoped `CHANGELOG.md`-Extraktion, Tauri-v2-`latest.json`-Generator, CycloneDX-1.5-SBOM, Platzhalter-Pubkey-Sperre) |
| **Updater-Pubkey Fail-Closed Guard** | `node scripts/check-updater-pubkey.mjs` | **Verifiziert fail-closed:** verweigert Release solange Platzhalter-Schluessel `EFCDAB8967452301` im Repo steht (verhindert versehentliche unsignierte Tag-Releases) |
| **Release-Build ohne E2E-Hooks** | `cargo check -p dev-commander-ide --release` | **PASSED** (`compile_error!`-Guard schliesst `desktop-e2e` im Release aus) |
| **Packaging-Manifeste** | `packaging/{homebrew,winget,linux}/` | **Vorhanden & synchron auf `1.0.0`** (Homebrew Cask, Winget x64+arm64, Flatpak, AUR) |
| **Auto-Updater-Kanaele** | `crates/dc-core/src/updater.rs`, `e2e/desktop/release-updater-crash.spec.ts` | **`stable` & `beta` implementiert & getestet** (`https://github.com/krocon/dev-commander/releases/download/beta/latest.json`) |

### 3.2 Wichtiger Hinweis zum `beta`-Tag in `.github/workflows/release.yml`
- `.github/workflows/release.yml` prueft bei `refs/tags/v*` strikt `TAG_VERSION == package.json.version` (Zeile 73) und veroeffentlicht den rollenden `beta`-Kanal-Pointer (`releases/download/beta/latest.json`) automatisch bei Prerelease-Tags mit Bindestrich (`v1.0.0-beta.1`, Zeile 614/636).
- Da die Workspace-Version gemaess verbindlicher Eigentuemer-Entscheidung derzeit strikt auf **`1.0.0`** bleibt, gilt fuer den spaeteren ersten signierten Beta-Tag eine der beiden sauberen Optionen:
  - **Option 1 (ohne Workflow-Aenderung):** Fuer den Beta-Tag alle Manifeste synchron auf `1.0.0-beta.1` setzen (mit `pnpm version:check` und `## [1.0.0-beta.1]` in `CHANGELOG.md`) und `v1.0.0-beta.1` taggen.
  - **Option 2 (Folge-Prompt `031`):** `release.yml` um einen expliziten Channel-Parameter erweitern, falls `v1.0.0` selbst auf dem `beta`-Kanal ausgespielt werden soll.

### 3.3 Verbindliche Eigentuemer-Checkliste vor dem ersten signierten GitHub-Tag-Release

Diese Schritte duerfen ausschliesslich vom Repository-Eigentuemer in den GitHub-Repository-Settings (**Settings > Secrets and variables > Actions**) ausgefuehrt werden:

1. **Tauri Auto-Updater Schluesselpaar erzeugen & Pubkey committen:**
   - Lokal `pnpm tauri signer generate` ausfuehren (privaten Schluessel **niemals** committen!).
   - GitHub-Secrets anlegen: `TAURI_SIGNING_PRIVATE_KEY` (und optional `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`).
   - Oeffentlichen Minisign-Schluessel identisch in `apps/ide/src-tauri/tauri.conf.json` (`plugins.updater.pubkey`) und `crates/dc-core/src/updater.rs` (`DEFAULT_UPDATER_PUBKEY`) ersetzen und mit `node scripts/check-updater-pubkey.mjs` verifizieren.
2. **macOS Developer-ID Signierung & Apple Notarisierung (Pflicht fuer Tag-Releases):**
   - GitHub-Secrets anlegen: `APPLE_CERTIFICATE` (Base64 `.p12`), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY` (`Developer ID Application: ...`).
   - Notarisierungs-Credentials anlegen: entweder App Store Connect API (`APPLE_API_KEY`, `APPLE_API_ISSUER`, `APPLE_API_KEY_P8`) **oder** Apple-ID (`APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID`).
3. **Windows Authenticode (optional / derzeit offen):**
   - Optional spaeter `WINDOWS_CERTIFICATE` (Base64 `.pfx`) + `WINDOWS_CERTIFICATE_PASSWORD` hinterlegen. Ohne diese Secrets baut `release.yml` Windows-Installer unsigniert (SmartScreen-Hinweis dokumentiert).
4. **Linux AppImage GPG-Signatur (optional):**
   - Optional `LINUX_GPG_PRIVATE_KEY` (Base64) + `LINUX_GPG_PASSPHRASE` hinterlegen (`SHA256SUMS.txt` wird immer erzeugt).
5. **Vor Tag-Push:**
   - Gruenen GitHub-Actions-CI-Lauf (`Verify (macos/ubuntu/windows)`, `e2e`, `e2e-desktop (ubuntu/windows)`, `remote-container-integration`) inkl. `cargo audit --deny warnings` abwarten.
   - 7-taegiges Dogfooding & VoiceOver/NVDA-Abnahme fuer GA abschliessen (fuer oeffentliche Beta offen als Known Limitation ausgewiesen).
