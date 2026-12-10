# Design-Dokument: Prompt 030 - Abnahme-Gate, Vergleichstest und Beta-Release

> **Prompt:** `prompts/030-abnahme-gate-vergleichstest-und-beta-release.md`
> **Abhaengigkeiten (alle in `prompts/done/` verifiziert):** `009` bis `029` (jeweils Prompt + `.design.md` vorhanden).
> **Status:** Design erstellt vor allen weiteren Datei-Aenderungen.

---

## 1. Verbindliche Leitplanken & Ehrlichkeitspolitik

Prompt 030 fuehrt **kein neues Produkt-Feature** ein. Es liefert den evidenzbasierten Abnahme-Nachweis am real gebauten Desktop-Stand (`v1.0.0`), deckt verbleibende Luecken offen auf und bereitet das Beta-Release sowie die Folge-Roadmap (`031+`) vor.

Verbindliche Eigentuemer-Entscheidungen:

| Thema | Entscheidung |
|---|---|
| **Version** | Bleibt strikt auf **`1.0.0`** ueber alle Manifeste (`pnpm version:check`). |
| **Signierung / Notarisierung / Updater-Schluessel** | macOS Developer-ID-Signierung/Notarisierung und `TAURI_SIGNING_PRIVATE_KEY` erfolgen spaeter per GitHub-CI-Secrets beim Tag-Release; Windows Authenticode bleibt optional/offen dokumentiert. Keine Konten, Zertifikate, Secrets, Git-Tag-Pushes oder GitHub-Releases lokal ausfuehren; **nichts pushen**. |
| **Keine bezahlten Cloud-API-Calls** | Alle E2E-Agenten-Szenarien laufen deterministisch gegen lokale Loopback-Server, `dc-fake-acp-agent`, den echten IDE-MCP-Server, echte Git-Worktrees und echtes `dc-test` (`$0`). Fuer spaetere Live-Cloud-LLM-Messungen wird eine strukturierte Protokollvorlage bereitgestellt. |
| **100 % Ehrlichkeit** | Keine erfundenen Messwerte, keine geschaetzten Konkurrenz-Zahlen, kein vorgetaeuschtes 30-Minuten-Soak oder 7-Tage-Dogfooding. Jede lokal messbare Metrik wird real gemessen und mit Hardware-/Software-Umgebung protokolliert; alles Manuelle/Langzeit-/CI-Abhaengige wird explizit als offen/manuell markiert. |
| **Gezielte Audit-Fixes** | Nur dann minimale Fixes im Produktivcode, wenn das frische Audit einen echten Gate-, Sicherheits- oder Dokumentations-Drift aufdeckt (kein Feature-Ausbau). |
| **Projekt-Invarianten** | Keine neue Produktivdatei > 1.000 Zeilen (`pnpm boundaries:check`), Allowlist <= 142, IDE-Initial-Bundle < 1,50 MB mit 0 Warnungen (`pnpm build:all`), `pnpm perf:gate` ohne Regression, Plain ASCII in Code/Config/technischem Markdown. |

---

## 2. Abnahme-Methodik fuer Teil A-E

### Teil A: Befund-Nachweis (B1-B12) & Frisches Code-Audit (`prompts/ANALYSE-2026-12-10.md`)

1. **B1-B12-Nachweismatrix:**
   - Jeder der 12 Befunde aus `prompts/ANALYSE-2026-12.md` wird direkt im aktuellen Produktivcode (nicht aus alten `.design.md`-Dateien) verifiziert.
   - Jeder Eintrag enthaelt: Originalbefund, konkreter Code-Beleg (`Datei:Zeile`), konkreter automatisierter Testname (`Datei:Zeile` / Test-Case), ggf. Verweis auf Desktop-E2E-Spec, und ehrlicher Status (`Behoben` / `Teilweise` / `Offen`).
2. **Frisches Code-Audit (`prompts/ANALYSE-2026-12-10.md`):**
   - Automatisierte und manuelle Pruefung direkt ueber `crates/`, `packages/`, `apps/`:
     - Suche nach Simulationen, Mocks, Demo-Daten oder Stub-Badges im Desktop-Pfad (inkl. Verifikation von `Simulate Guest`, `Capture Ping`, `Offline Preview`, `Mock-DAP`, `Profiler-Attach`, Browser-Fallback-Guards).
     - Unverdrahtete Backend-Funktionen / tote oder fehlende IPC-Commands (`pnpm ipc:check`, `pnpm ipc:types:check` + Stichproben in `crates/*` & `apps/ide/src-tauri/src/`).
     - Vollstaendige Trust-Guard-Inventur: Pruefung aller mutierenden / externen Commands gegen `trust.rs` und alle `*_trust_tests.rs`.
     - `config_dir`-Parameter-Inventur (`0` Caller-`config_dir`-Parameter im Desktop-IPC).
     - `spawn_blocking`-Disziplin bei synchroner Disk-/Git-/SQLite-I/O in `apps/ide/src-tauri/src/*commands*.rs`.
     - Dateigroessen & Allowlist-Status (`scripts/file-size-allowlist.json`, `pnpm boundaries:check`).
     - Bundle-Groessen ueber alle 5 Apps (`pnpm build:all`) & CSS-Token-Hygiene (keine hardcoded Farben in Produktiv-CSS).
     - Zusammenstellung verbleibender echter Restpunkte aus den Wellen A-D als Input fuer die Folge-Roadmap.

### Teil B: Vergleichstest & Reproduzierbare Benchmark-Suite (`scripts/benchmark-comparison.mjs` + `docs/benchmarks-2026-12.md`)

1. **Host- und Konkurrenz-Inventar (read-only):**
   - Exakte Dokumentation von CPU, Kernen, RAM, macOS-Version, Node/pnpm/Rust/Python-Versionen.
   - Read-only Erkennung lokal installierter Konkurrenz-IDEs (`/Applications/Visual Studio Code.app`, `/Applications/Zed.app`, `~/Applications/{WebStorm,IntelliJ IDEA,PyCharm,RustRover}.app`) ohne Start in echte Nutzerprofile.
2. **Drei Referenzprojekte im reproduzierbaren Skript `scripts/benchmark-comparison.mjs`:**
   - **Projekt 1 (Grosses TS-Monorepo):** Dieses Repository (`/Users/marckronberg/dev.nosync/dev-commander`), read-only geoeffnet mit isolierter Temp-Config.
   - **Projekt 2 (Rust-Workspace):** Derselbe Cargo-Workspace (27 Members, Rust-Dateien + `Cargo.toml`), mit gezielter Messung fuer Rust-Datei-Oeffnen, Suche und Symbole.
   - **Projekt 3 (Realistischer Python-Dienst-Fixture):** Deterministisch im Temp-Verzeichnis generierter mehrpaketiger Python-Service (API-Router, Modelle, Services, Tests, Typannotationen, Syntax-/Typdiagnose-Sonde).
3. **Echt gemessene Metriken fuer Dev Commander:**
   - **Kaltstart bis bedienbar:** Echte Starts des kompilierten Tauri-Binaries (`dev-commander-ide --features desktop-e2e`) mit isoliertem `configDir` je Referenzprojekt (`bridgeReadyMs`, `interactiveMs`, `loadEventEndMs`, `perfNowMs`), plus Release-Binary-Prozessstart-Probe (Prozessstart + RSS ohne E2E-Bridge).
   - **Projekt oeffnen bis erste Diagnose:** Echte Zeitmessung vom Oeffnen einer Datei mit realem Fehler im Projekt bis zur ersten angezeigten/empfangenen Diagnose (inkl. LSP-Verfuegbarkeitsstatus fuer TS, Rust, Python ehrlich protokolliert).
   - **Speicherverbrauch (RSS in MB):** Reale Messung via `ps -o rss=` ueber den gesamten Prozessbaum (`dev-commander-ide` + WebKit-Child-Prozesse) im Leerlauf nach Projektoeffnung. Zusaetzlich Option `--soak-minutes=30` im Skript implementiert; im automatisierten Lauf ehrlich als "noch nicht im 30-Minuten-Soak ausgefuehrt" dokumentiert.
   - **Tastendruck-bis-Frame, Scroll-Budget, 100-MB-Datei & 50-MB-Einzelzeile:** Echte Messwerte aus `pnpm perf:gate` (Rust-Release-/Core-Budget) und `e2e/desktop/editor-performance.spec.ts` (Desktop-WebView-Messung).
   - **Find in Files ueber das gesamte Repo & Go to Symbol:** Echt gemessen ueber die echte Desktop-IPC (`search_in_files` / `index_search_symbols`) gegen Projekt 1, 2 und 3 (Median aus mehreren Laeufen).
   - **Funktionscheckliste:** Debug-Breakpoint je Sprache (JS/TS, Rust, Python, Java, Go), Rename ueber Dateien, Test-Lauf, Git-Rebase, Merge-Konflikt - jeweils mit konkretem Code-/Test-Nachweis und ehrlichem Hinweis auf externe Runtime-/Adapter-Voraussetzungen.
4. **Konkurrenz-Zellen (VS Code, WebStorm/IntelliJ, Zed):**
   - Niemals geraten oder geschaetzt. Dokumentiert mit exakt erkannten installierten Versionen, reproduzierbarer Messanleitung (isolierte Profile via `--user-data-dir` / frische Configs) und ehrlichem Status `Offen (Manuelle Vergleichsmessung durch Eigentuemer)`.

### Teil C: Agenten-Szenarien Ende-zu-Ende (`e2e/desktop/acceptance-gate-agents.spec.ts` + `docs/acceptance-gate-2026-12.md`)

Ein neuer realer Tauri-2-Desktop-E2E-Test `e2e/desktop/acceptance-gate-agents.spec.ts` (laeuft automatisch in `pnpm test:e2e:desktop` gegen das frisch gebaute `dev-commander-ide`-Binary, 0 bezahlte API-Calls):

1. **Szenario 1 - Fehlschlagenden Test per eingebautem Agent beheben -> Review/Diff -> Tests-Gate -> Git-Commit:**
   - Temp-Git-Repo mit gezielt kaputter Funktion (`src/math.ts`, `subtract` gibt `a + b` statt `a - b` zurueck) und real fehlschlagendem Test (`tests/math.test.mjs` via `node --test`).
   - Eingebauter Agent (`Agent-Loop v2` gegen lokalen deterministischen Loopback-OpenAI-Server) fuehrt `run_tests` aus (sieht echten Fehlschlag), liest `src/math.ts`, schlaegt minimalen `edit_file`-Patch vor.
   - Nutzer prueft Diff in der Review-Queue, uebernimmt Aenderung (`Keep All` -> `Apply`), fuehrt echtes `dc-test`-Tests-Gate aus (jetzt Gruen!) und fuehrt echten Git-Commit ueber das IDE-Git-Backend aus (`git log -1` + `git status` clean auf Disk verifiziert).
2. **Szenario 2 - Drei Aufgaben parallel in Git-Worktrees (inkl. ACP-Agent `dc-fake-acp-agent`), vergleichen und eine sauber uebernehmen:**
   - Startet 3 echte parallele Agent-Sessions in 3 isolierten `agent/*`-Worktrees (mindestens eine ueber den externen ACP-Agenten `dc-fake-acp-agent`, weitere parallel ueber eingebauten/ACP-Agenten), ohne den Haupt-Workspace zu veraendern.
   - Vergleicht die echten Diffs aller 3 Worktrees ueber die Review-Ansicht (`agent_session_diff`) und uebernimmt/merged exakt eine ausgewaehlte Session sauber in den Haupt-Branch (verifiziert auf Disk + andere Worktrees sauber isoliert/verworfen).
3. **Szenario 3 - Externer Agent-Prozess aus Terminal/Subprocess nutzt laufenden IDE-MCP-Server ueber HTTP fuer Live-Diagnostics:**
   - Oeffnet eine fehlerhafte TypeScript-Datei in der laufenden Desktop-IDE und startet den echten IDE-MCP-Server (Lockfile in `configDir`).
   - Startet einen separaten externen Node-Subprocess (realer Terminal-/Agent-Prozess ausserhalb des IDE-Prozesses), der das Lockfile liest, `initialize` (`2025-11-25`) und `tools/call` fuer `ide_get_diagnostics` gegen den echten IDE-MCP-HTTP-Endpunkt ausfuehrt und die Live-Diagnosen strukturiert zurueckgibt.
4. **Szenario 4 - Abbruch und Rollback mitten in einer Mehrdatei-Aenderung:**
   - Agent nimmt eine Mehrdatei-Aenderung vor (z. B. `src/math.ts` + `src/helper.ts`, Checkpoint angelegt, erster Edit angewendet, zweiter Edit waehrend laufender Sitzung abgebrochen via Cancel/Stop).
   - Anschliessendes Rollback auf den Pre-Run-Checkpoint stellt **beide** Dateien byte-identisch zum Ausgangszustand auf Disk wieder her (`sha256` / byte-Vergleich vor vs. nach Rollback).

Gemessene Wall-Clock-Dauern, Anzahl manueller Eingriffe, Tool-Aufrufe und Kosten-Notiz (`$0` deterministische E2E-Harness + Vorlage fuer manuelle Live-LLM-Laufprotokolle) werden in `docs/acceptance-gate-2026-12.md` dokumentiert.

### Teil D: Qualitaet, Sicherheit & Eigengebrauchs-Protokoll

- **Sicherheits-Testsuiten real ausgefuehrt & protokolliert:**
  - `trust::tests`, `remote_trust_tests`, `extension_trust_tests`, `collab_trust_tests`, `sync_onboarding_trust_tests`.
- **Dependency-Audits real ausgefuehrt:**
  - `pnpm audit` (vollstaendige Ausgabe + ehrliche Einordnung etwaiger Advisories; keine riskanten Major-Upgrades).
  - `cargo audit` (lokal nicht installiert -> ehrlich ausgewiesen; `.github/workflows/ci.yml` geprueft, dass CI `cargo-audit` / `pnpm audit` sauber faehrt - ggf. `taiki-e/install-action` fuer `cargo-audit` in `ci.yml` ergaenzen, damit `cargo audit` in CI nicht stillschweigend uebersprungen wird!).
- **Barrierefreiheit & Screenreader:**
  - `e2e/a11y.spec.ts` (alle 24 Themes) + `e2e/i18n-german-layout-a11y.spec.ts` (25 Themes, 1024x768, Deutsch) real ausgefuehrt.
  - Manuelle VoiceOver- und NVDA-Pruefprotokolle aus Prompt `022` referenziert, mit aktuellem automatisiertem Gegenbeweis (`e2e/desktop/a11y-bidi-vim.spec.ts`) verknuepft und ehrlich als ausstehende akustische Eigentuemer-Abnahme markiert.
- **Multi-OS Desktop-E2E-Matrix:**
  - macOS lokal real ausgefuehrt (`pnpm test:e2e:desktop` ohne `SKIP_BUILD`); Linux (`ubuntu-latest`, `tauri-driver` + `xvfb-run`) und Windows (`windows-latest`, `tauri-driver` + Edge WebDriver) Workflow-Konfiguration in `.github/workflows/ci.yml` geprueft und ehrlich als CI-Runner-pflichtig (nicht lokal auf macOS-Host ausfuehrbar) ausgewiesen.
- **Eigengebrauchs-Protokoll (`docs/dogfooding-log.md`):**
  - Dokumentiert reale waehrend Entwicklung & Abnahme beobachtete Probleme mit Prioritaet (z. B. WKWebView App-Nap-Throttling bei Hintergrund-Fokus in `a11y-bidi-vim.spec.ts`, fehlende Windows-Authenticode-Signatur, `cargo-audit` lokal nicht installiert, verbliebene Legacy-Allowlist-Dateien, offener Clone-Dialog `.prompts/087`).
  - Stellt unmissverstaendlich klar, dass eine kontinuierliche 7-taegige menschliche Dogfooding-Woche ("Dev Commander mit Dev Commander entwickeln") ein noch offenes Pre-GA-Gate fuer den Eigentuemer ist.

### Teil E: Release-Readiness, `README.md`, `CHANGELOG.md` & Folge-Roadmap

1. **Beta-Release-Readiness (`docs/acceptance-gate-2026-12.md`):**
   - Verifikation von `version:check` (`1.0.0`), `release:scripts:test`, `extract-release-notes.mjs --version 1.0.0`, `check-updater-pubkey.mjs` (erwartet Platzhalter-Warnung vor CI-Secret-Provisioning!), `packaging/`-Manifeste, `.github/workflows/release.yml` (`beta`-Kanal-Handling pruefen!).
   - Konkrete Eigentuemer-Checkliste aller noch einzurichtenden GitHub-CI-Secrets (`APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, Apple Notarisierung via API-Key oder Apple-ID, `TAURI_SIGNING_PRIVATE_KEY` + Pubkey-Sync in `tauri.conf.json`/`updater.rs`, optional `WINDOWS_CERTIFICATE` + `WINDOWS_CERTIFICATE_PASSWORD`, optional `LINUX_GPG_PRIVATE_KEY`).
2. **`README.md`:**
   - Aktualisiert auf aktuellen Stand (Wellen A-D / Prompts `001`-`030`, 25 Rust-Crates / 31 Cargo-Workspace-Members exakt verifiziert).
   - Neue verbindliche Sektion **Feature Maturity Matrix (`Stable` / `Beta` / `Experimental`)** und **Known Limitations**.
3. **`CHANGELOG.md`:**
   - Vollstaendiger, ehrlicher Eintrag fuer `[1.0.0]` (Beta-Release / Roadmap-Wellen A-D, Prompts `001`-`030`), kompatibel mit `scripts/extract-release-notes.mjs --version 1.0.0`.
4. **Folge-Roadmap (`docs/followup-roadmap.md` + Verweis in `prompts/README.md`):**
   - Priorisierte neue Prompt-Liste (`031`+), direkt abgeleitet aus den realen Befunden von Teil A-D.

---

## 3. Verifikationsplan

1. `pnpm ipc:types:generate` (0 Diff)
2. `pnpm check` (alle 16 Gates gruen)
3. `cargo check -p dev-commander-ide --release`
4. `pnpm exec playwright test --project=web e2e/a11y.spec.ts e2e/i18n-german-layout-a11y.spec.ts`
5. `pnpm test:e2e:desktop` (ohne `SKIP_BUILD`, inkl. neuem `e2e/desktop/acceptance-gate-agents.spec.ts`)
6. `node scripts/benchmark-comparison.mjs` real ausgefuehrt & Ergebnisse in `docs/benchmarks-2026-12.md`
7. `pnpm audit` (und `cargo audit` Pruefung) real ausgefuehrt & protokolliert
8. `prompts/README.md`: Prompt `030` auf `In Abnahme` gesetzt (noch nicht nach `prompts/done/` verschoben)
9. Lokale thematische Commits auf `main` (`git status --short` leer, NICHT pushen).
