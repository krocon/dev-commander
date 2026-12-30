# Prompts - Dev Commander

Dieser Ordner enthaelt fuenf Roadmaps:

1. **Aktive Fokus-Roadmap "Git-Kontextmenue & VCS-Workflow-Paritaet" (`031` - `033` erledigt)** - vollstaendiges WebStorm-/IntelliJ-`Git >`-Kontextmenue in Project Explorer, Editor-Tabs & Editor inkl. Ordner-Git-Status, sicherem Rollback, Revisions-/Branch-Vergleich, Push/Pull/Stash/Unstash-Dialogen & GitHub/GitLab-Untermenue.
2. **Roadmap "Clone Repository" (`034` erledigt, `035` teilweise)** - Projekt per `Clone Repository...` neu anlegen: Dialog nach PyCharm-/WebStorm-Vorlage (Repository URL, Clone into, Shallow Clone, Fortschritt/Abbruch), danach Hosting-Accounts (GitHub / GitHub Enterprise / GitLab) mit Repository-Browser. Siehe Abschnitt 0.1.
3. **Roadmap "Editor: Compare with Clipboard" (`036` erledigt, `037` teilweise)** - Selektion (sonst ganze Datei) mit der Zwischenablage vergleichen: ehrlicher Clipboard-Read, eigener Diff-Dialog nach WebStorm-Vorlage, danach Uebernahme von Aenderungen in den Editor. Details in Abschnitt 0.2.
4. **Roadmap "Agenten-Werkbank & Kernqualitaet" (`009` - `030`, abgeschlossen)** - Ergebnis der Analyse vom 2026-12-08 ([`ANALYSE-2026-12.md`](ANALYSE-2026-12.md)), frisch auditiert am 2026-12-10 ([`ANALYSE-2026-12-10.md`](ANALYSE-2026-12-10.md)). Weitere Ausbauideen in [`docs/followup-roadmap.md`](../docs/followup-roadmap.md).
5. **Code-Completion-Roadmap (`001` - `008`, abgeschlossen)** - siehe Abschnitt 5 und `done/`.

> Vor dem Start jedes Prompts zuerst `AGENTS.md`, `.agents/rules/*`, `docs/architecture.md` und `.prompts/001-workflow-and-conventions.md` lesen!
> Design-Notizen als `prompts/NNN-<slug>.design.md` anlegen. Erledigte Prompts samt Design-Notiz nach `prompts/done/` verschieben und den Status hier aktualisieren.
> Die Befunde in den Prompts stammen aus Code-Lektuere. **Jeder Prompt beginnt damit, den Ist-Zustand im Code zu verifizieren**; weicht er ab, das Design-Dokument entsprechend anpassen.
> Das alte `.prompts/087` (Clone-Repository-Dialog & VCS-Accounts) ist durch `034` + `035` ersetzt und nicht mehr umzusetzen (entspricht Punkt `038` in `docs/followup-roadmap.md`).

---

## 0. Aktiv: Git-Kontextmenue & VCS-Workflow-Paritaet (`031` - `033`)

> **Bundle- & Allowlist-Stand (2026-12-23):** Das Initial-Bundle der IDE liegt stabil bei `1,38 MB` raw (`282 kB` transferred; `apps/ide/angular.json` Budgets unveraendert: `1.48MB` Warnung / `1.5MB` Fehler). Die Legacy-Dateigroessen-Allowlist (`scripts/file-size-allowlist.json`) wurde von `142` (Stand 030) ueber `52` (Paket C) auf **`0` Eintraege** gesenkt (alle 1.414 TS- und Rust-Quelldateien `<= 1.000` Zeilen). Neue Dialoge und alle 6 i18n-Sprachkataloge bleiben lazy geladen (`@defer` bzw. dynamisches `import()`).

Reihenfolge: **`031` -> `032` -> `033`** (nach `031` koennen `032` und `033` bei Bedarf auch in getrennten Worktrees parallelisiert werden; empfohlen ist jedoch sequenziell fuer eine saubere Menue-Reihenfolge).

| Nr. | Prompt | Fokus / Ergebnis | Prio | Braucht | Groesse | Status |
|---|---|---|---|---|---|---|
| 031 | `done/031-git-context-menu-core-add-commit-rollback-and-dir-status.md` | Gemeinsamer `Git >`-Menue-Builder (Explorer/Tab/Editor), Ordner-Git-Status-Aggregation, `stage_paths`/`unstage_paths`, sicheres `rollback_paths` + Rollback-Modal, `Add`, pfad-fokussiertes `Commit File/Directory...`, `Show Diff`, repariertes Inline-`Annotate with Git Blame` & `Show History`-Ordner-Fix (`--follow`) | P0 | `009` - `030` | M-L | Erledigt (2026-12-11; Design-Notiz samt Review-Nachbesserungen in `done/031-*.design.md`, Desktop-Nachweis `e2e/desktop/git-context-menu.spec.ts`) |
| 032 | `done/032-git-context-menu-revisions-branches-and-current-revision.md` | `Compare with Revision...` (echter GuiExpert-Revisions-Picker statt HEAD-Stub), `Compare with Branch or Tag...` (Datei + neuer Ordner-Diff gegen Ref), `Show Current Revision` (schreibgeschuetzter `HEAD`-Tab) | P1 | `031` | M | Erledigt (2026-12-12; drei unabhaengige Abnahmerunden, die dritte ohne Luecke; Design-Notiz samt Nachbesserungen in `done/032-*.design.md`, Desktop-Nachweis `e2e/desktop/git-compare-revisions.spec.ts`, `git-compare-subfolder-project.spec.ts`, `git-compare-ambiguous-refs.spec.ts`) |
| 033 | `done/033-git-context-menu-sync-branching-stash-and-hosting.md` | `Push...`-/ `Pull...`-/`Rebase...`-Dialoge, `Fetch`, `Merge...`, `Branches...`, `New Branch...`, `New Tag...`, `Reset HEAD...`, `Stash Changes...` & `Unstash Changes...`-Dialoge (dynamisch deaktiviert bei 0 Stashes), `GitHub >`/`GitLab >`-Untermenue (Open/Copy Link/In-IDE PR/MR + Browser-Fallback/Gist), `Manage Remotes...`, `Clone...`, `menu.rs`-Sync & Real-Desktop-E2E | P1 | `031` (`032` empfohlen) | M-L | Erledigt (2026-12-13; Polishing & In-IDE-PR/MR am 2026-12-20 in Paket C abgeschlossen: `Merge...`/`Reset HEAD...`/`New Tag...`/`Manage Remotes...` EN/DE + Dirty-Buffer-Save, In-IDE-PR/MR-Erstellung fuer GitHub/GHES/GitLab mit Browser-Fallback, Design-Notiz `prompts/paket-c-pr-mr.design.md`, Desktop-E2E `e2e/desktop/git-context-menu.spec.ts` + `e2e/desktop/git-pr-mr-create.spec.ts`) |

### 0.1 Offen: Clone Repository (`034` - `035`)

Reihenfolge: **`034` -> `035`**. `034` hat keine harte Abhaengigkeit auf `031` - `033` und kann vorgezogen werden, aber nicht parallel zu `033` im selben Worktree (gemeinsame Dateien: `menu.rs`, `workbench-git.service.ts`, i18n-Kataloge). Der `Clone...`-Eintrag im `Git >`-Kontextmenue aus `033` delegiert an `git.clone` und oeffnet nach `034` automatisch den neuen Dialog.

| Nr. | Prompt | Fokus / Ergebnis | Prio | Braucht | Groesse | Status |
|---|---|---|---|---|---|---|
| 034 | `done/034-clone-repository-dialog-url-shallow-clone-und-projekt-oeffnen.md` | `Clone Repository`-Dialog (Ansicht `Repository URL`: `Version control`, URL mit History, `Clone into` mit automatisch abgeleitetem Zielordner, Shallow Clone), Clone-Engine mit strukturiertem Fortschritt, Abbruch & Cleanup, Clone-Zielfreigabe als Trust-Modell (im `ipc:check`-Gate verankert), alle Einstiegspunkte (Welcome, Action, natives Menue, Projekt-Switcher, Git-Browser-App), geklontes Projekt oeffnen/anhaengen, Real-Desktop-E2E | P1 | `009` - `030` | M-L | Erledigt (2026-12-13; vom Eigentuemer nach Handpruefung abgenommen. Restpunkt Onboarding-Schutz am 2026-12-19 behoben: Bestaetigungs-Modal mit Standardfokus `Cancel` & Fokus-Rueckgabe; uebrige bekannte Grenzen in `done/034-*.design.md` Abschnitt 10. Desktop-Nachweis `e2e/desktop/clone-repository.spec.ts`) |
| 035 | `035-clone-repository-hosting-accounts-und-repository-browser.md` | Sidebar-Quellen `GitHub` / `GitHub Enterprise` / `GitLab`, Accounts per `gh`/`glab`-Erkennung oder Token im OS-Keyring, durchsuchbarer Repository-Browser (GuiExpert Table), `HTTPS`/`SSH`-Umschalter, authentifizierter Clone ohne Token in URL, `argv` oder `.git/config`, Settings > Version Control > Hosting Accounts | P1 | `034` (`033` empfohlen) | L | Teilweise (2026-12-19; alle automatisierbaren Kriterien inkl. Rust-Loopback-Clone-Tests, Trust-Guards IDE + Standalone, Vitest, AXE, Real-Desktop-E2E `e2e/desktop/clone-hosting-accounts.spec.ts` sowie unabhaengige Abnahme + Nachbesserung gruen; offen - Handpruefung Eigentuemer in `pnpm tauri:dev` gegen echte GitHub-/GitLab-Konten, da externe Konten erforderlich) |

### 0.2 Offen: Editor `Compare with Clipboard` (`036` - `037`)

Reihenfolge: **`036` -> `037`**. Unabhaengig von `031` - `035`, aber nicht parallel zu `031`/`033`/`034` im selben Worktree (gemeinsame Dateien: Editor-Kontextmenue, `menu.rs`, i18n-Kataloge, Action-Katalog).

| Nr. | Prompt | Fokus / Ergebnis | Prio | Braucht | Groesse | Status |
|---|---|---|---|---|---|---|
| 036 | `done/036-compare-with-clipboard-selektion-ehrlicher-clipboard-read-und-diff-dialog.md` | Vergleich der **Selektion** (sonst ganze Datei) mit der Zwischenablage, atomarer `CompareSource`-Schnappschuss mit Groessengrenze, Clipboard-Read ohne stillen Rueckfall (nativ, falls die WebView es nicht leistet), eigener Diff-Dialog (Zwischenablage links, Editor rechts, echte Zeilennummern) statt Compare-Slot im Bottom Dock, Action + natives `View`-Menue, kein toter Eintrag im Standalone, Real-Desktop-E2E | P1 | `009` - `030` | M | Erledigt (2026-12-19; Eigentuemer-Handpruefung mit "alles ok" abgenommen, Restpunkt G1 behoben + Regressionstest, W1-Korrektur `f5bcd932` unabhaengig abgenommen, Protokoll in `done/036-*.design.md` Abschnitt 12. Desktop-Nachweis `e2e/desktop/compare-with-clipboard.spec.ts`) |
| 037 | `037-compare-with-clipboard-uebernahme-in-den-editor-aktualitaet-und-jump-to-source.md` | `>>`-Uebernahme und `Apply to Editor` als ein Undo-Schritt ueber bedingtes Ersetzen per Dokument-Revision (minimaler Edit, Zeilenenden erhalten), Banner bei veraltetem Vergleich, `Jump to Source` (`F4`), Sync-Scroll-Schalter | P2 | `036` | M | Teilweise (2026-12-19; alle automatisierbaren Kriterien inkl. Rust-Tests, Vitest, AXE, Real-Desktop-E2E `e2e/desktop/compare-with-clipboard.spec.ts` sowie unabhaengige Abnahme + Nachbesserung K1/W1-W3/G1/G3-G5 gruen; offen - Handpruefung Eigentuemer in `pnpm tauri:dev` fuer LSP/CRLF/Collab/grosse Selektion nahe der 036-Grenze) |

### 0.3 Erledigt: Jupyter Notebooks, Mnemonic Bookmarks, Line-Tracking & 6-Sprachen-i18n (`038` - `041`)

| Nr. | Design-Notiz | Fokus / Ergebnis | Prio | Status |
|---|---|---|---|---|
| 038 | `038-jupyter-notebooks-und-ausgabe-zellen.design.md` | Tauri-freies `crates/dc-notebook` (verlustfreies nbformat v4, trust-bewusste Kernel-Discovery, reiner Rust-ZMTP-3.0- & HMAC-SHA256-Jupyter-Client, Streaming/Interrupt/Restart), 9 Tauri-IPC-Commands (6 fail-closed in `DANGEROUS_COMMANDS`, `ts-rs`), `@defer`-lazy `<dc-notebook-editor>` (`1,30 MB` Initial-Bundle), sichere Ausgabe-Renderer (ANSI/HTML/Markdown/JSON/PNG/JPEG/SVG), EN/DE-i18n, AXE & Real-Desktop-E2E (`e2e/desktop/notebook.spec.ts`) | P2 | Erledigt (2026-12-21; Rust-, Trust-, Vitest-, AXE- & Real-Desktop-E2E gruen) |
| 039 | `039-mnemonic-bookmarks.design.md` | IntelliJ-artige Mnemonic Bookmarks (`0-9`/`A-Z`): atomares `BookmarkStore::upsert_mnemonic_bookmark` + `set_line_bookmark_mnemonic`/`update_bookmark_description` IPC, konfliktfreies Keymap ueber alle 3 Presets (`Alt+F3`/`Ctrl+F11`/`Ctrl+Alt+K`, `Cmd+F3`/`Alt+Shift+F11`, `Ctrl+1..9`), `@defer`-lazy Mnemonic-Picker (1-Tasten-Bedienung) & Bookmarks-Uebersicht (`1,31 MB` Initial-Bundle), Super-Editor-Gutter-Badges & Kontextmenue, EN/DE-i18n, AXE & Real-Desktop-E2E (`e2e/desktop/mnemonic-bookmarks.spec.ts`) | P1 | Erledigt (2026-12-21; Rust-, Vitest-, AXE- & Real-Desktop-E2E gruen) |
| 040 | `040-dynamic-bookmark-line-tracking.design.md` | Dynamisches Bookmark-Line-Tracking beim Editieren: `BookmarkLineTracker` in `dc-editor-core` mit `state_id`-verlustfreiem Undo/Redo, `ViewportFrame::tracked_bookmarks` (0 extra IPCs/Taste, 0 Disk-Writes beim Tippen, 0 Byte Overhead ohne Bookmarks), atomare Persistenz bei Save (`BookmarkStore::update_lines_for_file`) + Flush/Resync bei Bookmark-CRUD (`editor_bookmarks.rs`), Rust-, Vitest- & Real-Desktop-E2E (`e2e/desktop/mnemonic-bookmarks.spec.ts`) | P1 | Erledigt (2026-12-23; Rust-, Vitest-, perf:gate & Real-Desktop-E2E gruen) |
| 041 | `041-i18n-six-languages.design.md` | 6-Sprachen-Runtime-i18n (`EN`, `DE`, `FR`, `ES`, `PL`, `RU`): lazy Angular-Sprachkataloge (`1.413` Keys x `6` = `8.478` Strings, 0 Byte Initial-Bundle-Zuwachs), CLDR-Pluralisierung (inkl. slawischer `one`/`few`/`many`/`other`-Zweige fuer PL/RU) & BCP-47-Formatierung, native OS-Menues in allen 6 Sprachen (`menu_i18n/{fr,es,pl,ru}.rs`, 12 Menues + 84 Items), Settings/Onboarding-Sprachauswahl & Sync-Unterstuetzung, `pnpm i18n:check` & `pnpm ipc:check` erweitert | P2 | Erledigt (2026-12-23; `pnpm check` & `i18n-six-languages.spec.ts` gruen) |

### 0.4 Umgesetzt auf `feat/live-color-editor`: eigene Themes & Live-Farbeditor (`042`)

| Nr. | Design-Notiz | Fokus / Ergebnis | Prio | Status |
|---|---|---|---|---|
| 042 | `042-live-color-editor.design.md`, `042-live-color-editor.plan.md` | Eigene Themes (`user_themes.json`, in Rust geprueft; waehlen, umbenennen, loeschen) und der **Live Color Editor** in einem zweiten Fenster mit eigenem Capability: Live-Vorschau, Farbzeiger, Pipette (App-Fenster, Bildschirm), gleiche Farben gemeinsam aendern, Verknuepfungen, WCAG-Kontrast, Verlauf, Nachfrage auch bei `Cmd+Q` | P2 | Umgesetzt; offen: Abnahme im echten Fenster (Ziehgefuehl, Bildschirm-Pipette), Windows, Linux |

### 0.5 Umgesetzt auf `feat/update-project-dialog`: Update-Project-Dialog (`043`)

| Nr. | Prompt | Ergebnis |
|---|---|---|
| 043 | `043-update-project-dialog.design.md`, `043-update-project-dialog.plan.md` | `Cmd+T` fragt nach Merge, Rebase oder Reset auf den Remote-Branch (mit Vorschau und Stash) |

---

## 1. Leitlinie

Positionierung: **die native, schnelle Agenten-Werkbank mit eingebauten Profi-Werkzeugen** (Begruendung in der Analyse, Abschnitt 5 und 6).

Regeln fuer diese Roadmap:
- Erst ehrlich und korrekt, dann neu. Keine weiteren Breiten-Features vor Abschluss von Welle A.
- Offene Protokolle (LSP, DAP, MCP, ACP, Tree-sitter) vor Eigenbau.
- "Erledigt" heisst: am echten Desktop-Build nachgewiesen (Real-E2E aus `010`), nicht nur im Browser-Fake.

## 2. Reihenfolge und Abhaengigkeiten

```text
Welle A - Wahrheit & Sicherheit (P0)
  009 Ehrliche UI, Trust, Scoping, Sandbox
  010 Real-Tauri-E2E & IPC-Vertraege
  011 KI-Provider: Routing, Modelle, Caching, Thinking
  018 LSP-Korrektheit (UTF-16), Sync, mehrere Server
  020 Debugger JS/TS + Adapter-Registry          (braucht 009, 010)

Welle B - Agenten-Werkbank (P0/P1)
  012 Agent-Loop v2                               (braucht 009, 011)
  013 ACP-Host                                    (braucht 009, 011)
  014 IDE-MCP-Server + MCP-Client                 (braucht 009)
  015 Parallele Agenten, Worktrees, Sessions      (braucht 012, 013)
  016 Kontext-Engine                              (braucht 011, 012)
  017 Next-Edit, Inline-Edit, KI-Git              (braucht 011, 016)

Welle C - Basis-Paritaet (P1)
  019 Sprachbreite & LSP-Registry                 (braucht 018)
  021 Editor-Performance                          (braucht 010, 018)
  022 Editor-A11y, Bidi, Vim                      (braucht 021)
  024 Modularisierung & Bundle                    (braucht 010, 021)
  023 Signierung, Updater, Crash-Reports          (braucht 009, 010)

Welle D - Ausbau (P2)
  025 Test-Runner Python/Java/Go                  (braucht 012, 020)
  026 Remote-Workspaces                           (braucht 009, 018, 021)
  027 Extension-Plattform (WASM)                  (braucht 009, 014, 019, 020)
  028 Collab-Textsync & Relay                     (braucht 009, 021)
  029 i18n (Deutsch), Settings-Sync, Onboarding   (braucht 024)

Abschluss
  030 Abnahme-Gate, Vergleichstest, Beta-Release  (braucht 009 - 024)
```

Kritischer Pfad: **009 -> 010 -> 011 -> 012/013 -> 015**. Parallel dazu ohne Ueberschneidung moeglich: `018 -> 019` und `014`.
Schnellster sichtbarer Gewinn: `011` (behebt den Claude-Code-Routing-Bug) und `013` (fremde Agenten nativ in der IDE).

## 3. Prompt-Uebersicht

| Nr. | Prompt | Fokus / Ergebnis | Prio | Braucht | Groesse | Status |
|---|---|---|---|---|---|---|
| 009 | `done/009-ehrliche-desktop-ui-und-security-haertung.md` | Simulations-Controls raus aus dem Desktop, lueckenloser Workspace-Trust, Command-Scoping, echte Sandbox fuer Agent-Kommandos | P0 | - | M-L | Erledigt |
| 010 | `done/010-real-tauri-e2e-und-test-wahrheit.md` | E2E gegen den echten Tauri-Build, generierte IPC-Typen, Bereinigung von Demo-Daten-Tests, Bundle-Smoke-Test | P0 | - | L | Erledigt |
| 011 | `done/011-ai-provider-routing-modelle-caching-und-thinking.md` | Claude-CLI-Routing-Bug, Modellkatalog mit Discovery, korrekte OpenAI-Anfragen, Prompt-Caching, Thinking, gestreamtes Tool-Use, Tools im Chat | P0 | - | M-L | Erledigt |
| 012 | `done/012-agent-loop-v2.md` | Protokolltreuer gestreamter Loop, String-Ersatz-Edits, IDE-Tools (Diagnostics, Tests, Git), Plan-Modus, persistente Sitzungen/Checkpoints, Subagenten | P0 | 009, 011 | L | Erledigt |
| 013 | `done/013-acp-host-fuer-externe-agenten.md` | `crates/dc-acp`: Claude Code, Codex, Gemini CLI u. a. nativ im Agent-Panel, Registry, Diffs in die Review-Queue | P0 | 009, 011 | L | Erledigt |
| 014 | `done/014-ide-mcp-server-und-mcp-client-upgrade.md` | Erreichbarer IDE-MCP-Server (Editor, LSP, Tests, Git, Debug) + MCP-Client mit OAuth, aktueller Protokollversion, Resources/Prompts | P0 | 009 | M-L | Erledigt |
| 015 | `done/015-parallele-agenten-worktrees-und-agent-sessions.md` | Mehrere Agenten parallel in Git-Worktrees, Sessions-Zentrale, Review mit Tests-Gate, Merge/PR | P1 | 012, 013 | L | Erledigt |
| 016 | `done/016-kontext-engine-mentions-regeln-semantischer-index-memory.md` | Echte @-Mentions, verschachtelte Regeldateien, Embeddings + Hybrid-Suche, persistenter Chat, Projekt-Memory | P1 | 011, 012 | L | Erledigt |
| 017 | `done/017-next-edit-inline-edit-und-ki-git-workflows.md` | Next-Edit-Vorhersage, gestreamtes Inline-Diff, echte KI-Commit-Message/PR-Text/Review, Terminal-Hilfe | P1 | 011, 016 | L | Erledigt |
| 018 | `done/018-lsp-korrektheit-und-vollstaendige-verdrahtung.md` | UTF-16-Positionen in Rust, inkrementeller Sync ohne Volltext-IPC, mehrere Server pro Datei, Multi-Root, Semantic Tokens, Pull-Diagnostics | P0 | - | L | Erledigt |
| 019 | `done/019-sprachbreite-grammatiken-und-lsp-registry-mit-auto-install.md` | Sprachpakete mit WASM-Grammatiken (Go, C/C++, C#, PHP, Ruby, Kotlin, Swift, Shell, Vue ...), LSP-Registry mit Auto-Install und eigenen Servern | P1 | 018 | L | Erledigt |
| 020 | `done/020-debugger-js-ts-reparieren-und-adapter-registry.md` | DAP ueber TCP, Child-Sessions, js-debug/debugpy/delve/lldb per Registry, Null-Konfig-Debugging | P0 | 009, 010 | L | Erledigt |
| 021 | `done/021-editor-performance-latenz-budget-und-grosse-dateien.md` | Gemessenes Tastendruck-Budget als CI-Gate, ein IPC pro Taste, Sperre pro Buffer, abgestufter Large-File-Modus, eine Engine statt zwei | P1 | 010, 018 | L | Erledigt |
| 022 | `done/022-editor-barrierefreiheit-bidi-und-vim-modus.md` | Screenreader-faehiger Editor, Tab-Breite, Bidi/unsichtbare Zeichen, Vim-Modus | P1 | 021 | L | Erledigt |
| 023 | `done/023-release-vertrauen-signierung-updater-und-crash-reports.md` | macOS-Notarisierung, Windows-Signierung, Auto-Updater, Opt-in-Crash-Reports, arm64, ehrliche Versionierung | P1 | 009, 010 | M-L | Erledigt |
| 024 | `done/024-modularisierung-god-files-und-bundle-budget.md` | Dateien ueber 1.000 Zeilen zerlegen, Groessenregel im Gate, Initial-Bundle senken | P1 | 010, 021 | L | Erledigt |
| 025 | `done/025-test-runner-python-java-go-und-agenten-testschleife.md` | pytest, JUnit, `go test`, Coverage, strukturierte Testergebnisse fuer Agenten | P2 | 012, 020 | M-L | Erledigt |
| 026 | `done/026-remote-development-echte-remote-workspaces.md` | Kopfloser `dc-server` fuer SSH, Dev Container, WSL; Agenten auf dem Zielsystem | P2 | 009, 018, 021 | L | Erledigt |
| 027 | `done/027-extension-plattform-wasm-host-und-erweiterungspunkte.md` | Protokolle als Erweiterungspunkte, produktiver WASM-Host mit kleiner API, eigene Registry | P2 | 009, 014, 019, 020 | L | Erledigt |
| 028 | `done/028-collab-echte-textsynchronisation-und-relay.md` | CRDT-Kopplung in Rust, LAN/Relay, Ende-zu-Ende-Verschluesselung | P2 | 009, 021 | L | Erledigt |
| 029 | `done/029-i18n-deutsch-settings-sync-und-onboarding.md` | Laufzeit-i18n mit Deutsch, Profil-Sync ueber Git/Ordner, Import-Assistent fuer Umsteiger | P2 | 024 | L | Erledigt |
| 030 | `done/030-abnahme-gate-vergleichstest-und-beta-release.md` | Befund-Nachweis B1-B12, frisches Audit (`ANALYSE-2026-12-10.md`), Vergleichs-Benchmarks (`docs/benchmarks-2026-12.md`), 4 Agenten-E2E-Szenarien, Security/A11y/Release-Readiness (`docs/acceptance-gate-2026-12.md`), Folge-Roadmap (`docs/followup-roadmap.md`) | P1 | 009 - 024 | M-L | Erledigt |

## 4. Bewusst nicht in dieser Roadmap

- VS-Code-Extension-Runtime (Node-Host, `vscode`-API) - siehe Strategie in `027`.
- Eigene Sprachanalyse jenseits von LSP/Tree-sitter (JetBrains-PSI-Niveau).
- Notebooks (Jupyter), weitere SQL-Treiber, nativer Sampling-Profiler, Emacs-Modus - Kandidaten fuer die Folge-Roadmap aus `030`.
- Eigener Cloud-Dienst (Sync, Relay, Hintergrund-Agenten in der Cloud) - erst nach Entscheidung des Eigentuemers.

## 5. Abgeschlossen: Code-Completion-Roadmap (WebStorm-Paritaet, `001` - `008`)

Vollwertige Code-Completion fuer TypeScript, JavaScript, Rust, Python und Java. Alle Prompts und Design-Notizen liegen in `done/`.

| Nr. | Prompt | Fokus / Ergebnis | Status |
|---|---|---|---|
| 001 | `done/001-lsp-317-completion-protocol-and-sync-flush.md` | LSP-3.17-Completion-Modell, `completionItem/resolve`, `$/cancelRequest`, synchroner `didChange`-Flush | Erledigt |
| 002 | `done/002-super-editor-auto-popup-ranking-enter-tab-and-auto-import.md` | Auto-Popup, Frecency-Ranking, `Enter` vs. `Tab`, Auto-Imports, Popup-UI | Erledigt |
| 003 | `done/003-snippet-tabstops-live-templates-and-postfix-engine.md` | Snippet-Tabstops, Live Templates, Emmet, AST-Postfix | Erledigt |
| 004 | `done/004-smart-type-matching-statement-and-hippie-completion.md` | Smart Type-Matching, Statement Completion, Hippie, Pfad-Completion | Erledigt |
| 005 | `done/005-python-language-support-treesitter-lsp-and-templates.md` | Python: Tree-sitter, basedpyright/pyright/ruff, venv-Discovery | Erledigt |
| 006 | `done/006-java-language-support-treesitter-jdtls-and-templates.md` | Java: Tree-sitter, jdtls, JDK/Maven/Gradle-Discovery | Erledigt |
| 007 | `done/007-full-line-and-ai-inline-ghost-completion.md` | Offline-FIM und Cloud-Ghost-Text, Wort-/Zeilen-Accept | Erledigt |
| 008 | `done/008-code-completion-settings-diagnostics-and-e2e-qa.md` | Settings, LSP-Status-Popover, QA-Gate | Erledigt |

Hinweis aus der Analyse: Der in `001` eingefuehrte synchrone Flush loest das Timing, nicht die Positionskodierung (Befund B3) - das behebt `018`.
