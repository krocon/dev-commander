# Eigengebrauchs- & Abnahme-Beobachtungsprotokoll (Dogfooding Log)

> **Ehrlicher Status (Stand 2026-12-10):**
> Die in Prompt 030 (Abschnitt 2.D) vorgesehene **kontinuierliche einwoechige menschliche Dogfooding-Phase** ("7 Tage Dev Commander mit Dev Commander entwickeln") hat **noch nicht stattgefunden** und wird hier ausdruecklich **nicht** vorgetaeuscht. Sie bleibt als verbindliches **Pre-GA-Gate** fuer den Eigentuemer offen (siehe Folge-Prompt `031` in [`docs/followup-roadmap.md`](followup-roadmap.md)).
>
> Dieses Protokoll dokumentiert stattdessen alle **realen waehrend der Entwicklung, Integration und Abnahme-Verifikation (`009`-`030`) beobachteten Probleme**, sauber priorisiert nach Schweregrad und Status, sowie die Protokollvorlage fuer die anschliessende 7-Tage-Eigengebrauchs-Woche.

---

## 1. Reale Befunde aus Entwicklung & Abnahme-Verifikation (2026-12-08 bis 2026-12-10)

| ID | Prioritaet | Bereich | Reales beobachtetes Problem | Status | Verweis / Massnahme |
|---|---|---|---|---|---|
| **D1** | **P0 (Behoben)** | Parallele Agenten / Worktrees | Built-in-Agent-Sessions in Worktrees blieben nach Abschluss von `run_agent_loop_v2` dauerhaft im Status `running` haengen (Deadlock in `session_commands.rs:1184`, weil `approver`/`plan_approver`/`budget_approver` `persist_tx`-Klone ueber `persister_handle.await` hielten). | **Behoben in Prompt 030** | Commit `fe4ec73` + Desktop-E2E `e2e/desktop/acceptance-gate-agents.spec.ts` (Szenario 2) |
| **D2** | **P0 (Behoben)** | Parallele Agenten / Persistenz | Gleichzeitige Worktree-Sessions konnten sich gegenseitig in `MultiSessionStore` (`index.json`) ueberschreiben oder durch ein TOCTOU-Fenster vor `slot_guard.bind_active_run(...)` faelschlich als `Interrupted` markiert werden. | **Behoben in Prompt 030** | Commit `fe4ec73` + Rust-Regressionstest `concurrent_save_and_list_never_clobbers_completed_session_into_interrupted` |
| **D3** | **P1 (Behoben)** | CI-Sicherheit | `.github/workflows/ci.yml` uebersprang `cargo audit` auf `ubuntu-latest`, wenn `cargo-audit` nicht vorinstalliert war (`if command -v cargo-audit`). | **Behoben in Prompt 030** | Commit `103aebb` (`taiki-e/install-action@v2` in `ci.yml` ergaenzt) |
| **D4** | **P1 (Offen)** | Release / Signierung | Produktions-GitHub-CI-Secrets (macOS Developer-ID, Notarisierung, `TAURI_SIGNING_PRIVATE_KEY` + Produktions-Pubkey) noch nicht im Repository eingerichtet; Windows Authenticode offen/optional (SmartScreen-Warnung). | **Offen (Eigentuemer)** | Checkliste in `docs/acceptance-gate-2026-12.md` Abschnitt 3.3 & Folge-Prompt `031` |
| **D5** | **P1 (Offen)** | Windows Agent-Sandbox | Auf Windows isolieren Job Object + Restricted Token ohne AppContainer-ACLs keine beliebigen Dateipfade/Sockets; `Auto`/`Allowlist` stuft deshalb ehrlich auf `Ask` herab (`crates/dc-ai/src/sandbox.rs:14-17`). | **Offen (Folge-Roadmap)** | Folge-Prompt `033` (Windows AppContainer-Sandbox) |
| **D6** | **P2 (Offen)** | LSP-Erkennung (`rust-analyzer`) | Auf macOS mit `rustup` liegt `~/.cargo/bin/rust-analyzer` als Proxy-Shim im `PATH`, auch wenn die Toolchain-Komponente nicht installiert ist. `lsp_detect_servers` meldet `rust-analyzer` als erkannt, erst `lsp_start_server` scheitert dann mit `LSP server exited unexpectedly`. | **Offen (Folge-Roadmap)** | Folge-Prompt `032` (Pre-Flight-Probe fuer Rustup-Shims & sprechender Install-Hinweis `rustup component add rust-analyzer`) |
| **D7** | **P2 (Teilweise behoben)** | macOS WKWebView App-Nap | Bei langen Desktop-E2E-Laeufen (insbesondere `e2e/desktop/a11y-bidi-vim.spec.ts`), wenn das App-Fenster im Hintergrund liegt, drosselt/suspendiert macOS WKWebView App-Nap verkettete `setTimeout`-Timer innerhalb eines einzelnen `evalAsync`. | **E2E-Pacing behoben in Prompt 030; generelle OS-Activity-Haertung offen** | `a11y-bidi-vim.spec.ts` auf Node-seitiges Pacing umgestellt (laeuft in ~6,5 s stabil gruen); generelle macOS `NSProcessInfo`-Activity-Haertung in Folge-Prompt `032` |
| **D8** | **P2 (Offen)** | Bundle-Headroom & Alt-Allowlist | `@dev-commander/ide` Initial-Bundle liegt mit `1,48 MB` raw direkt an der Warnschwelle (`1,48 MB` / Error `1,50 MB`); `scripts/file-size-allowlist.json` fuehrt noch 142 Altdateien > 1.000 Zeilen (`vim.rs` 6.254, `dc-lsp/client.rs` 4.637). | **Offen (Folge-Roadmap)** | Folge-Prompt `036` (Legacy-Allowlist-Abbau & Bundle-Headroom < 1,35 MB) |
| **D9** | **P2 (Offen)** | Barrierefreiheit (Akustik) | VoiceOver- (V1-V8) und NVDA-Pruefprotokolle (N1-N5) aus Prompt `022` erfordern manuelle akustische Bewertung am Desktop-Build. | **Offen (Pre-GA-Gate)** | Folge-Prompt `031` |
| **D10** | **P3 (Offen)** | Git-Browser / VCS | Aelteres Einzel-Prompt `.prompts/087-clone-repository-dialog-and-vcs-accounts.md` (Clone-Dialog mit VCS-Accounts) steht noch aus. | **Offen (Folge-Roadmap)** | Folge-Prompt `038` |

---

## 2. Protokollvorlage fuer die 7-taegige Eigengebrauchs-Woche (Pre-GA-Gate)

**Ziel:** Dev Commander `v1.0.0` ueber 7 reale Arbeitstage taeglich fuer die Entwicklung an Dev Commander selbst nutzen (mindestens 2-4 Stunden/Tag: Code-Edits, Git, Agenten-Worktrees, Terminal, Debugging, Refactoring) und jeden Absturz, Latenz-Ausreisser, UX-Haken oder Datenfehler sofort hier protokollieren.

| Tag | Datum | Hauptaufgaben in Dev Commander | Abstuerze / Hangs | Gefundene Fehler (Prio P0/P1/P2/P3) | Subjektiver Eindruck (Start, Tippen, Agenten, Git) |
|---|---|---|---|---|---|
| Tag 1 | Offen | - | - | - | - |
| Tag 2 | Offen | - | - | - | - |
| Tag 3 | Offen | - | - | - | - |
| Tag 4 | Offen | - | - | - | - |
| Tag 5 | Offen | - | - | - | - |
| Tag 6 | Offen | - | - | - | - |
| Tag 7 | Offen | - | - | - | - |

**GA-Freigabekriterium:** 0 unbehobene P0-Fehler (Datenverlust, Crash, Sicherheitsluecke), 0 reproduzierbare Hangs im 30-Minuten-Soak, VoiceOver/NVDA-Akustikabnahme dokumentiert, alle CI-Signier-Secrets gruen verifiziert.
