# Folge-Roadmap Dev Commander (Prompts 031+)

> **Quelle:** Direkt abgeleitet aus den realen Ergebnissen des Abnahme-Gates Prompt `030` (Teile A-E: [`prompts/ANALYSE-2026-12-10.md`](../prompts/ANALYSE-2026-12-10.md), [`docs/benchmarks-2026-12.md`](benchmarks-2026-12.md), [`docs/acceptance-gate-2026-12.md`](acceptance-gate-2026-12.md), [`docs/dogfooding-log.md`](dogfooding-log.md)) sowie den bewusst aus `009`-`030` ausgeklammerten Ausbauthemen aus [`prompts/README.md`](../prompts/README.md).

---

## 1. Priorisierte Prompt-Liste (GA-Haertung & Naechste Ausbaustufe)

| Nr. | Vorgeschlagener Prompt | Prio | Herkunft / Begruendung aus Prompt 030 | Zielbild / Abnahmekriterium |
|---|---|---|---|---|
| **031** | **GA-Freigabe: 7-Tage-Dogfooding-Fixes, Beta-Tag-Workflow & Signier-Probelauf** | **P0** | Teil D/E (`dogfooding-log.md`, `acceptance-gate-2026-12.md` A2/D4/D9) | Alle P0/P1-Findings aus der 7-Tage-Eigengebrauchs-Woche & VoiceOver/NVDA-Abnahme beheben; `release.yml` optional mit explizitem `channel`-Dispatch fuer `v1.0.0` auf `beta` ergaenzen; erster signierter & notarisierter macOS-Release-Tag + `latest.json` gruen auf GitHub Actions; 30-Minuten-Soak + Konkurrenz-Messwerte in `docs/benchmarks-2026-12.md` nachtragen |
| **032** | **LSP-Pre-Flight-Haertung (Rustup-Shims) & macOS WKWebView App-Nap-Resilienz** | **P1** | Teil B/D (`dogfooding-log.md` D6/D7) | `dc-lsp` prueft erkannte Binaries per schnellem `--version`-Probe gegen `rustup`-Shims und zeigt bei fehlender Komponente den direkten Hinweis `rustup component add rust-analyzer`; macOS App-Nap-Resilienz (`NSProcessInfo` / robuste Timer-Abfragen) fuer stabile Hintergrund-Workloads und `e2e/desktop/a11y-bidi-vim.spec.ts` |
| **033** | **Windows-Haertung: Authenticode-Signierung & AppContainer-Agent-Sandbox** | **P1** | Teil A/D/E (Befund B11-Rest A4, `dogfooding-log.md` D5, `release.yml`) | Echte Windows-AppContainer-ACLs in `crates/dc-ai/src/sandbox.rs` fuer Dateisystem- & Netzwerk-Isolation (hebt `Auto`/`Allowlist`-Downgrade auf Windows sicher auf); produktive Authenticode-Signier-Dokumentation & End-to-End-Verifikation auf `windows-latest` + `windows-11-arm` |
| **034** | **Desktop-LSP- & Debugger-Paritaet fuer Python, Java & Go (Live-E2E-Matrix)** | **P1** | Teil B (`benchmarks-2026-12.md` Abschnitt 1.3 & 3) | Optionale CI-Matrix mit vorinstalliertem `basedpyright`/`ruff`, `rust-analyzer`, `gopls`/`dlv`, `jdtls` und `debugpy`, die `crates/dc-debug/tests/real_adapters.rs` sowie Open-to-First-Diagnostic fuer TS, Rust, Python, Go und Java kontinuierlich automatisiert misst |
| **035** | **Performance-Tuning: Release-Benchmark-Gate, Hintergrund-Index & macOS-RSS-Messung** | **P1** | Teil B (`benchmarks-2026-12.md`: 11,4 s Debug-Index, WKWebView XPC-RSS) | Vollstaendige macOS-RSS-Erfassung inkl. WebKit-XPC-Anteil; Release-Index-Optimierung (< 2 s fuer 1.400 Dateien / 620k LOC); automatisierter Nightly-Regression-Check fuer `scripts/benchmark-comparison.mjs` |
| **036** | **Legacy-Allowlist-Abbau & IDE-Initial-Bundle-Headroom (< 1,35 MB)** | **P2** | Teil A (`ANALYSE-2026-12-10.md` A3/A5: 1,48 MB an Warnschwelle, 142 Altdateien) | Groesste verbliebene Altdateien schrittweise unter 1.000 Zeilen zerlegen (`vim.rs`, `dc-lsp/src/client.rs`, `ai-agent.service.ts`, `treesitter.rs`, `agent_loop.rs`, `debug.service.ts`), Allowlist von 142 auf < 80 senken und `@dev-commander/ide` Initial-Bundle unter `1,35 MB` druecken |
| **037** | **Notebooks (Jupyter `.ipynb`) & Interaktive Ausgabe-Zellen** | **P2** | Ausgeklammert aus `009`-`030` (`prompts/README.md` Abschnitt 4) | Tauri-freies Jupyter-Kernel- & `.ipynb`-Protokoll in Rust (ZeroMQ/Jupyter-Kernel-Client hinter Workspace-Trust), Code-/Markdown-Zellen im Super-Editor, sichere Ausgabe-Darstellung (Plaintext/SVG/PNG/JSON/Tabellen) |
| **038** | **Clone-Repository-Dialog & VCS-Account-Verwaltung (Abschluss `.prompts/087`)** | **P2** | Altes offenes Prompt `.prompts/087` (`ANALYSE-2026-12-10.md` A7) | Vollstaendiger Clone-Dialog (GitHub/GitLab/SSH/HTTPS, OS-Keychain-Credentials, Zielordner-Vorschau, Trust-Entscheidung nach Clone) |
| **039** | **Weitere SQL-Treiber (SQL Server, Oracle/DuckDB/ClickHouse) & Schema-Migrationen** | **P2** | Ausgeklammert aus `009`-`030` (`prompts/README.md` Abschnitt 4) | Erweiterung von `dc-sql` um DuckDB/ClickHouse/MSSQL-Treiber, Schema-Diff und sichere Transaktionsvorschau |
| **040** | **Nativer Sampling-Profiler (Rust/C++/macOS Instruments/perf) & Emacs-Modus** | **P3** | Ausgeklammert aus `009`-`030` (`prompts/README.md` Abschnitt 4) | Nativer CPU-Sampling-Import (`perf`, `dtrace`/`samply`, `etw`) in `dc-profile` sowie konfigurierbarer Emacs-Tastaturmodus in `dc-editor-core` |

---

## 2. Empfohlene Reihenfolge

1. **Vor 1.0.0 GA:** `031` (Dogfooding, VoiceOver/NVDA, signiertes Beta-Release) -> `032` (LSP-Pre-Flight & App-Nap) -> `033` (Windows-Haertung).
2. **Nach 1.0.0 GA (`1.1.0`):** `034` (Polyglot Live-LSP/DAP CI) + `035` (Release-Benchmarks/Index-Tuning) + `036` (Bundle-Headroom & Allowlist-Abbau).
3. **Ausbau (`1.2.0+`):** `037` (Jupyter Notebooks), `038` (Clone/VCS-Accounts), `039` (SQL-Treiber), `040` (Nativer Profiler & Emacs-Modus).
