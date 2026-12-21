# Vergleichstest & Reproduzierbare Benchmarks - Dev Commander (Stand 2026-12-10)

> **Reproduzierbares Skript:** [`scripts/benchmark-comparison.mjs`](../scripts/benchmark-comparison.mjs)
> **Editor-Performance-E2E:** [`e2e/desktop/editor-performance.spec.ts`](../e2e/desktop/editor-performance.spec.ts) & `pnpm perf:gate`
> **Ehrlichkeitspolitik:** Alle Dev-Commander-Werte in diesem Dokument wurden am **2026-12-10** real auf der unten dokumentierten Maschine gemessen. Konkurrenz-Zellen (VS Code, WebStorm/IntelliJ, Zed) und der 30-Minuten-Speicher-Soak wurden **nicht** geschaetzt oder hochgerechnet und sind ausdruecklich als offen/manuell markiert.

---

## 1. Testumgebung & Erkannte Konkurrenz-Installationen

### 1.1 Exakte Maschinen- und Toolchain-Specs
- **Hardware:** Apple M1 Max, 10 Kerne, 64 GB RAM (`arm64`)
- **Betriebssystem:** macOS 27.2.1 (Build `26B131`)
- **Node.js / pnpm:** Node `v24.21.0`, pnpm `10.25.0`
- **Rust / Cargo:** `rustc 1.100.0 (0ef1bc386 2026-11-09)`, `cargo 1.100.0 (3acc79c0c 2026-11-05)`
- **Python / Git:** Python `3.10.11` (`pytest` nicht global installiert), Git `2.51.2`
- **Vermessenes Dev-Commander-Binary:** `target/debug/dev-commander-ide` (Tauri 2 Debug-Binary mit `--features desktop-e2e` fuer reale WebView-IPC-Telemetrie; `target/release/dev-commander-ide` wurde fuer diesen Lauf nicht voll kompiliert - `cargo check -p dev-commander-ide --release` verifiziert, Release-Werte sind wegen `-O3` tendenziell schneller, werden hier aber **nicht** geschaetzt). Alle Laeufe nutzen isolierte Temp-Konfigurationsverzeichnisse (`DC_DESKTOP_E2E_CONFIG_DIR`).

### 1.2 Lokal installierte Konkurrenz-IDEs (rein lesend geprueft)

Keine Konkurrenz-IDE wurde automatisiert in aktive Benutzerprofile gestartet, um bestehende Konten/Projektdaten nicht zu beruehren:

| IDE | Lokal erkannt | Version (`CFBundleShortVersionString`) | Pfad |
|---|---|---|---|
| **Visual Studio Code** | Ja | `1.149.0` | `/Applications/Visual Studio Code.app` |
| **Zed** | Ja | `1.31.0` | `/Applications/Zed.app` |
| **WebStorm** | Ja | `2026.3.1` | `~/Applications/WebStorm.app` |
| **IntelliJ IDEA** | Ja | `2026.3.1` | `~/Applications/IntelliJ IDEA.app` (`idea` Toolbox-Skript) |
| **PyCharm** | Ja | `2026.3.1` | `~/Applications/PyCharm.app` |
| **RustRover** | Ja | `2026.3.2` | `~/Applications/RustRover.app` |

### 1.3 Lokal erkannte LSP-Server auf dem Host

| Sprache | Binary | Ausfuehrbar? | Hinweis |
|---|---|---|---|
| TypeScript / JS | `node_modules/.bin/typescript-language-server` | **Ja** | Aktiv in Benchmarks & Desktop-E2E vermessen |
| Rust | `~/.cargo/bin/rust-analyzer` | **Nein** (Rustup-Shim) | `rust-analyzer --version` meldet `Unknown binary 'rust-analyzer' in official toolchain 'stable-aarch64-apple-darwin'` (Komponente lokal nicht installiert) |
| Python | `basedpyright-langserver` / `pyright-langserver` / `ruff` | **Nein** | Nicht auf Host installiert |
| Go / Java | `gopls` / `jdtls` | **Nein** | Nicht auf Host installiert |

---

## 2. Drei Referenzprojekte & Gemessene Metriken

Ausfuehrungsbefehl:
```bash
node scripts/benchmark-comparison.mjs --runs=3
```

### 2.1 Projekt- und Start-/Such-/Speicher-Metriken (Median aus 3 Laeufen)

| Metrik | Referenzprojekt | Dev Commander `1.0.0` (echt gemessen, Debug+WebView) | VS Code `1.149.0` | WebStorm `2026.3.1` / IntelliJ `2026.3.1` | Zed `1.31.0` |
|---|---|---|---|---|---|
| **Kaltstart bis bedienbar (Projekt 1: TS-Monorepo, 620k LOC)** | `dev-commander` (read-only) | **672 ms** (`639 / 672 / 684 ms`; Bridge `312 ms`, `loadEventEnd` `103 ms`) | Offen (manuell) | Offen (manuell) | Offen (manuell) |
| **Kaltstart bis bedienbar (Projekt 3: Python-Dienst, 40 Module)** | Temp-Fixture (45 Dateien) | **657 ms** (`657 / 630 / 696 ms`; Bridge `284 ms`, `loadEventEnd` `104 ms`) | Offen (manuell) | Offen (manuell) | Offen (manuell) |
| **Projekt oeffnen bis erste Diagnose (TS)** | Temp-TS-Projekt (`TS2322`) | **597 ms** nach Projektoeffnung (`656 ms` Boot + `597 ms` bis 1. `typescript-language-server`-Diagnose) | Offen (manuell) | Offen (manuell) | Offen (manuell) |
| **Projekt oeffnen bis erste Diagnose (Rust)** | Temp-Rust-Crate (`E0308`) | **Nicht lokal messbar** (`rust-analyzer` Rustup-Komponente auf Host nicht installiert; s. 1.3) | Offen (manuell) | Offen (manuell) | Offen (manuell) |
| **Projekt oeffnen bis erste Diagnose (Python)** | Python-Dienst-Fixture | **Nicht lokal messbar** (`basedpyright`/`pyright`/`ruff` nicht auf Host installiert; s. 1.3) | Offen (manuell) | Offen (manuell) | Offen (manuell) |
| **Speicherverbrauch Leerlauf (Projekt 1, TS-Monorepo)** | `dev-commander` | **172,5 MB** RSS (Hauptprozess `dev-commander-ide`) [1] | Offen (manuell) | Offen (manuell) | Offen (manuell) |
| **Speicherverbrauch Leerlauf (Projekt 3, Python-Dienst)** | Python-Dienst-Fixture | **181,3 MB** RSS (Hauptprozess `dev-commander-ide`) [1] | Offen (manuell) | Offen (manuell) | Offen (manuell) |
| **Speicherverbrauch nach 30 Minuten (Soak)** | `dev-commander` | **`646,0 MB` gesamt** (`431,4 MB` Hauptprozess + `214,6 MB` WebKit XPC; Peak `646,9 MB`; Drift Min 1 -> Min 30 unter 30/30 Aktiv-Ticks: `+3,7 MB`, `0` Fehler; siehe Abschnitt 6) | Offen (manuell) | Offen (manuell) | Offen (manuell) |
| **Find in Files ueber das gesamte Monorepo** | `dev-commander` (`WorkspaceIndexStore`, 76 Treffer) | **113 ms** (`125 / 113 / 107 ms`) | Offen (manuell) | Offen (manuell) | Offen (manuell) |
| **Find in Files ueber Rust-Workspace (`*.rs`)** | `dev-commander` (`ViewportFrame`, 81 Treffer, 25 Crates) | **58 ms** (`57 / 58 / 62 ms`) | Offen (manuell) | Offen (manuell) | Offen (manuell) |
| **Find in Files im Python-Dienst (`*.py`)** | Python-Dienst-Fixture (`calculate_invoice_total`, 15 Treffer) | **6 ms** (`6 / 6 / 6 ms`) | Offen (manuell) | Offen (manuell) | Offen (manuell) |
| **Erst-Indexierung SQLite+Tree-sitter (gesamtes Monorepo)** | 1.384 Dateien, 33.895 Symbole | **11.377 ms** (Debug-Build; Python-Dienst 45 Dateien / 111 Symbole: **89 ms**) | Offen (manuell) | Offen (manuell) | Offen (manuell) |
| **Go to Symbol (TS im Monorepo, 33.895 Symbole)** | Query `SuperEditorComponent` | **16 ms** (`15 / 23 / 16 ms`) | Offen (manuell) | Offen (manuell) | Offen (manuell) |
| **Go to Symbol (Rust im Workspace, 33.895 Symbole)** | Query `EditorSession` (12 Treffer) | **16 ms** (`17 / 15 / 16 ms`) | Offen (manuell) | Offen (manuell) | Offen (manuell) |
| **Go to Symbol (Python-Dienst)** | Query `InvoiceService` (15 Treffer) | **2 ms** (`2 / 2 / 2 ms`) | Offen (manuell) | Offen (manuell) | Offen (manuell) |

> **[1] Hinweis zur macOS-RSS-Messung:** `ps -ax -o pid=,ppid=,rss=` erfasst auf macOS den nativen Rust-/AppKit-Hauptprozess (`dev-commander-ide`) und dessen direkte Kindprozesse. Apples `WKWebView`-XPC-Hilfsprozesse (`com.apple.WebKit.WebContent`, `Networking`) laufen unter `launchd` (`ppid = 1`) und sind in der `172,5 MB`-/`181,3 MB`-Zahl **nicht** enthalten. Fuer einen fairen Gesamt-RAM-Vergleich mit Electron (VS Code) oder JVM (WebStorm/IntelliJ) muss bei der manuellen Messung die Activity-Monitor-Gruppe bzw. die Summe aus `dev-commander-ide` + zugehoerigem `WebKit.WebContent`-Prozess notiert werden.

---

### 2.2 Editor-Latenz, Scroll-Budget & Grosse Dateien (real gemessen am Desktop-Build)

Quelle: `e2e/desktop/editor-performance.spec.ts` (`PROMPT021_DESKTOP_METRICS`, real gemessen am 2026-12-10 auf demselben M1 Max) und `pnpm perf:gate` (`perf_budget_gate` 9/9 ok in 0,60 s + `engine_conformance` 2/2 ok in 0,01 s):

| Szenario | Oeffnen | Volltext-IPCs | Tastendruck -> DOM-Frame (`p50` / `p95` / `p99`) | IPC `p50` / `p95` | Editor-IPCs / Taste | Scroll-Frame-Zeit (avg / aeq. FPS) | Max. Frame-Groesse | Save-Zeit | Tier / Features |
|---|---|---|---|---|---|---|---|---|---|
| **200 Zeilen TS** | **119 ms** | `0` | **11 ms / 13 ms / 14 ms** | `8 ms / 10 ms` | `1,0` | **12,3 ms** (~81 FPS) | `15,2 kB` | - | `standard` (Folds + Brackets aktiv) |
| **20.000 Zeilen TS** | **219 ms** | `0` | **9 ms / 11 ms / 21 ms** | `6 ms / 8 ms` | `1,0` | **10,9 ms** (~92 FPS) | `15,9 kB` | - | `elevated` (Folds + Brackets aktiv!) |
| **100 MB Log-Datei** | **3.059 ms** | `0` | **4 ms / 5 ms / 6 ms** | `2 ms / 3 ms` | `1,0` | **3,4 ms** (~294 FPS) | `5,15 kB` | **81 ms** (Streaming Rope Save) | `extreme` (0 Haenger, Disk-Bytes verifiziert) |
| **50 MB Einzelzeile** | **1.502 ms** | `0` | **3 ms / 4 ms / 4 ms** | `1 ms / 2 ms` | `1,0` | **1,8 ms** (~555 FPS) | **1,28 kB** (< 16 KiB Limit) | - | `large` (horizontale Viewport-Virtualisierung) |

> **Messbedingung:** Die Werte beschreiben den reinen Edit-Pfad. Auf der M1-Max-Referenz faellt kein Completion-Popup in die 40 Tastendruecke; seit 2026-12-10 schaltet die Spec Auto-Popup und Inline-Completion ueber `ide_settings.json` ausdruecklich ab, damit das auf langsameren Rechnern (CI-Runner) genauso gilt (Begruendung und CI-Gates: `prompts/done/021-editor-performance-latenz-budget-und-grosse-dateien.design.md`, Abschnitt 2).

---

## 3. Funktionscheckliste mit konkreten Test-Nachweisen

| Faehigkeit | Dev Commander Status | Konkreter Code- & Test-Nachweis | Voraussetzungen / Ehrlicher Hinweis |
|---|---|---|---|
| **Debug-Breakpoint: JS/TS (mit Source Maps)** | **Verifiziert (Desktop-E2E)** | `crates/dc-debug/tests/dap_transport_and_sessions.rs:29,417`, `e2e/desktop/workflows.spec.ts:1001`, `crates/dc-debug/tests/real_adapters.rs:343` (`#[ignore]` Opt-in) | Erfordert `node` + `vscode-js-debug` (ueber Adapter-Registry auto-installierbar) |
| **Debug-Breakpoint: Rust (`codelldb`/`lldb-dap`)** | **Verifiziert (Protocol/Registry + Opt-in Real Adapter)** | `crates/dc-debug/src/launch.rs:775` (`build_zero_config_cargo_launch`), `crates/dc-debug/src/registry.rs:582`, `crates/dc-debug/tests/real_adapters.rs:166,205` (`#[ignore]` Opt-in) | Erfordert installiertes `codelldb` oder `lldb-dap` (auf aktuellem Host nicht vorinstalliert) |
| **Debug-Breakpoint: Python (`debugpy`)** | **Verifiziert (Protocol/Launch + Opt-in Real Adapter)** | `crates/dc-debug/src/test_launch.rs:551`, `crates/dc-debug/src/registry.rs`, `crates/dc-debug/tests/real_adapters.rs:59` (`#[ignore]` Opt-in) | Erfordert Python + `debugpy` |
| **Debug-Breakpoint: Java (JDWP / java-debug)** | **Verifiziert (Launch/Registry)** | `crates/dc-debug/src/test_launch.rs:581` (`builds_junit_maven_and_gradle_test_launches`), `crates/dc-debug/src/registry.rs` | Erfordert JDK 17+ und `java-debug` / `jdtls` |
| **Debug-Breakpoint: Go (`delve` / `dlv`)** | **Verifiziert (Launch/Registry)** | `crates/dc-debug/src/test_launch.rs:604` (`builds_go_subtest_and_benchmark_launches`), `crates/dc-debug/src/registry.rs` | Erfordert Go + `dlv` (auf aktuellem Host `go` installiert, `dlv` nicht) |
| **Rename ueber mehrere Dateien (inkl. Emoji/CJK)** | **Verifiziert (Desktop-E2E)** | `crates/dc-lsp/src/position.rs:614`, `e2e/desktop/lsp-correctness.spec.ts:23,298`, `e2e/desktop/workflows.spec.ts:353` | Gegen echtes `typescript-language-server` am Desktop-Binary bewiesen |
| **Test-Lauf (Vitest / Jest / Cargo / pytest / JUnit / Go)** | **Verifiziert (Desktop-E2E + Unit)** | `e2e/desktop/workflows.spec.ts:1407` (Vitest), `e2e/desktop/polyglot-test-runner.spec.ts:153` (`pytest` + Go Coverage + IDE-MCP `run_tests`), `e2e/desktop/acceptance-gate-agents.spec.ts:72`, `crates/dc-test/src/parsers.rs` | Vitest, Python `pytest` (via `.venv`) und `go test` real am Desktop-Binary verifiziert; JUnit-Parser & Maven/Gradle-Discovery per Rust-Tests verifiziert |
| **Git-Rebase (inkl. Interaktiv & Divergent-Main-Schutz)** | **Verifiziert (Rust Integration)** | `crates/dc-ai/tests/worktree_sessions.rs:601,664` (`merge_rebase_cherry_pick_and_conflict_detection_work_end_to_end`, `rebase_integration_preserves_divergent_main_sha_and_handles_conflicts_without_detaching_main`), `crates/dc-git/src/advanced.rs` | Vollstaendiger Git-Rebase + Interactive Rebase im Git-Browser & Worktree-Integration |
| **Merge-Konflikt (3-Wege-Merge-Editor)** | **Verifiziert (Rust + Frontend + Desktop-E2E)** | `crates/dc-diff/src/diff.rs`, `crates/dc-ai/tests/worktree_sessions.rs:699`, `e2e/desktop/i18n-sync-onboarding.spec.ts:135` (echte 3-Wege-Konfliktaufloesung im `<dc-file-compare>`) | 2-/3-Wege-Merge + `git mergetool` Standalone-App (`file-compare-app`) |

---

## 4. Anleitung fuer die manuelle Konkurrenz-Vergleichsmessung (Eigentuemer)

Um die offenen Zellen fuer **VS Code `1.149.0`**, **Zed `1.31.0`** und **WebStorm / IntelliJ `2026.3.1`** ohne Stoerung produktiver Nutzerprofile nachzutragen:

1. **Dev Commander Release-Referenz + 30-Minuten-Soak:**
   ```bash
   cargo build -p dev-commander-ide --release
   node scripts/benchmark-comparison.mjs --runs=3 --soak-minutes=30 --json-out=bench-release.json
   ```
2. **VS Code (isoliertes Profil ohne Extensions):**
   ```bash
   TMP_VSC=$(mktemp -d)
   "/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code" \
     --user-data-dir "$TMP_VSC/user" --extensions-dir "$TMP_VSC/ext" /Users/marckronberg/dev.nosync/dev-commander
   ```
   Messen: Stoppuhr bis Editor/Explorer bereit, 1. TypeScript-Diagnose, Find in Files (`WorkspaceIndexStore`), Go to Symbol (`SuperEditorComponent`), Aktivitaetsanzeige-Summe aller `Code Helper`-Prozesse im Leerlauf & nach 30 Minuten.
3. **Zed (frisches Projektfenster):**
   `open -na "/Applications/Zed.app" --args /Users/marckronberg/dev.nosync/dev-commander` - dieselben Messpunkte notieren.
4. **WebStorm / IntelliJ IDEA:**
   Mit sauberer Projektoeffnung und identischen Queries (`WorkspaceIndexStore`, `SuperEditorComponent`, `ViewportFrame`, `EditorSession`) dieselben Messpunkte und JVM-RSS-Werte nach Leerlauf & 30 Minuten notieren.

---

## 5. Nachtrag 2026-12-20 (Paket C: Folge-034 & Folge-035 — Release-Index, macOS-WebKit-XPC-RSS & Nightly-Gate)

Alle nachfolgenden Werte wurden am **2026-12-20** auf demselben Apple M1 Max (`64 GB RAM`) am aktuellen `main`-Stand (`1.913` indexierte Dateien nach Allowlist-Modularisierung, `39.435` Symbole, `8.599` Imports, `26.247` Chunks) real gemessen:

| Metrik | Stand 2026-12-10 | Stand 2026-12-20 (Paket C) | Beleg / Methode |
|---|---|---|---|
| **Release-Erst-Indexierung (`dc-index`, gesamtes Monorepo)** | `2.901-3.801 ms` (Baseline Release) / `11.377 ms` (Debug, 1.384 Dateien) | **`1.188 ms`** (Release, **1.913 Dateien / 39.435 Symbole**, DB `94,3 MB` inkl. WAL); Debug `6.026 ms` | `cargo test --release -p dc-index --test release_index_perf -- --ignored --nocapture` (`< 2.000 ms`-Budget) |
| **Inkrementeller No-Op-Reindex / Symbol- & FTS5-Abfrage (Release)** | - | No-Op **`18 ms`**, Go to Symbol TS **`6 ms`**, Rust **`6 ms`**, FTS5 **`2 ms`** | `RELEASE_INDEX_PERF_METRIC` (`crates/dc-index/src/{parallel,batch_writer}.rs`) |
| **macOS Leerlauf-RSS inkl. WebKit-XPC (Projekt 1: TS-Monorepo)** | `172,5 MB` (nur Hauptprozess) | **`386,5 MB` gesamt** (`171,4 MB` Hauptprozess + `215,1 MB` WebKit XPC: `WebContent` `162,5 MB`, `GPU` `40,8 MB`, `Networking` `11,7 MB`) | `node scripts/benchmark-comparison.mjs --runs=1` (`scripts/macos-rss.mjs`, `baseline_pid_delta+lsof_partial`, `caveat: null`) |
| **macOS Leerlauf-RSS inkl. WebKit-XPC (Projekt 3: Python-Dienst)** | `181,3 MB` (nur Hauptprozess) | **`336,5 MB` gesamt** (`179,7 MB` Hauptprozess + `156,8 MB` WebKit XPC: `WebContent` `114,3 MB`, `GPU` `31,3 MB`, `Networking` `11,1 MB`) | `node scripts/benchmark-comparison.mjs --runs=1` (`scripts/macos-rss.mjs`, `caveat: null`) |
| **Open-to-First-Diagnostic (TypeScript live)** | `597 ms` (Desktop) | **`362 ms`** (direkter `dc-lsp`-Test `polyglot_live_diagnostics`) / **`532 ms`** (Desktop-Benchmark) | `crates/dc-lsp/tests/polyglot_live_diagnostics.rs` + `.github/workflows/ci-suite.yml` (`polyglot-live-lsp-dap` fuer TS, Rust, Python, Go, Java) |
| **Automatisierter Nightly-Regression-Check** | Nicht vorhanden | **Aktiv** (`scripts/benchmark-regression-check.mjs` + `scripts/benchmark-budgets.json`, 7/7 Budgets gruen) | `.github/workflows/nightly.yml` (`benchmark-regression` & `polyglot-live-lsp-dap`, Push-Gate `ci.yml` bleibt unveraendert schnell) |
| **IDE-Initial-Bundle (`@dev-commander/ide`)** | `1,48-1,50 MB` raw | **`1.284.421` Bytes (`1,28 MB` raw**: `main` `1,24 MB`, `styles` `43,64 kB`) | `pnpm build` (`65,6 kB` unter 1,35-MB-Ziel / `195,6 kB` unter 1,48-MB-Warnschwelle) |

---

## 6. Nachtrag 2026-12-21: Automatisierter 30-Minuten-Active+Idle-Soak-Test (macOS inkl. WebKit XPC)

Real ausgefuehrt am **2026-12-21** auf Apple M1 Max (`10 Kerne, 64 GB RAM, macOS 27.3 / 26C62`) gegen das kompilierte Desktop-Build (`target/debug/dev-commander-ide --features desktop-e2e`) im gesamten Monorepo (`1.918` indexierte Dateien / `39.521` Symbole) via:
```bash
node scripts/benchmark-comparison.mjs --runs=1 --soak-minutes=30 --skip-perf-gate
```

Jede Minute der 30-Minuten-Phase fuehrte einen aktiven Workload-Tick ueber echte Tauri-IPC-Kommandos aus (`editor_open_file` -> `editor_get_frame` -> `editor_close_buffer` ueber rotierende Projektdateien + `index_search_symbols` + `git_status`), gefolgt von einer RSS-Messung des Hauptprozesses und aller WebKit-XPC-Kindprozesse (`scripts/macos-rss.mjs`, Methode `macos_baseline_pid_delta+lsof_partial`, `caveat: null`):

| Messpunkt | Gesamt-RSS | Hauptprozess (`dev-commander-ide`) | WebKit XPC gesamt | WebKit-Aufschluesselung | Workload-Status |
|---|---:|---:|---:|---|---|
| **Minute 0 (Kaltstart-Leerlauf, vor Index)** | `373,4 MB` | `162,9 MB` | `210,5 MB` | `WebContent 157,8 MB`, `GPU 41,9 MB`, `Networking 10,9 MB` | Initial |
| **Minute 1 (nach Voll-Index 1.918 Dateien / 39.521 Symbole)** | `642,3 MB` | `428,2 MB` | `214,1 MB` | `WebContent 159,9 MB`, `GPU 43,4 MB`, `Networking 10,8 MB` | `ok` (1/30) |
| **Minute 15** | `643,3 MB` | `428,8 MB` | `214,5 MB` | `WebContent 160,3 MB`, `GPU 43,4 MB`, `Networking 10,8 MB` | `ok` (15/30) |
| **Minute 30 (Ende Soak)** | **`646,0 MB`** | **`431,4 MB`** | **`214,6 MB`** | `WebContent 160,4 MB`, `GPU 43,4 MB`, `Networking 10,8 MB` | `ok` (30/30) |
| **Peak (Min 0-30)** | `646,9 MB` | - | - | - | `30/30 ok`, `0` Fehler, `0` Haenger |
| **Netto-Drift (Min 1 -> Min 30)** | **`+3,7 MB`** | **`+3,2 MB`** | **`+0,5 MB`** | Stabil (kein Speicherleck ueber 30 aktive Minuten) | - |

