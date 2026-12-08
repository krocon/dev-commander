# Analyse Dev Commander (Stand 2026-12-08)

Grundlage: Code-Audit von `crates/*`, `packages/*`, `apps/*` (gelesen, nicht nur Prompt-Doku), Lauf der Gates und Abgleich mit dem Stand der Konkurrenz. Die Befunde stammen aus Code-Lektuere; die Desktop-App wurde dabei nicht manuell durchgeklickt. Jeder Prompt beginnt deshalb mit "Ist-Zustand verifizieren".

## 1. Kurzfazit

- **Die Substanz ist echt.** Rund 350.000 Zeilen, 21 Rust-Crates, ca. 476 Tauri-Commands, Desktop-Verdrahtung ueber echte `Tauri*Backend`-Klassen. Gates gruen: ESLint, 314 Vitest-Tests, `cargo clippy -D warnings`, 689 Rust-Tests (10 ignored).
- **Breite vor Tiefe.** 95 Prompts stehen auf "Erledigt", aber mehrere Kernpfade sind flach oder defekt: JS/TS-Debugging, Agent-Modus, Collab-Textsync, Remote-Workspaces, Editor-Barrierefreiheit.
- **Gruene Gates beweisen wenig ueber die Desktop-App.** Alle 6 Playwright-Specs laufen gegen `pnpm start` (Browser-Fakes). Kein einziger Test beruehrt die echte Tauri-IPC.
- **Im KI-Zeitalter fehlt genau das, was 2026 zaehlt:** ACP-Host, erreichbarer IDE-MCP-Server, parallele Agenten in Worktrees, echter Kontext (@-Mentions, Regeln, semantischer Index).
- **Nicht auslieferbar als vertrauenswuerdige 1.0:** keine Signierung/Notarisierung, kein Auto-Updater, ca. 476 Commands ohne Scope.

## 2. Was ist fehlerhaft (konkrete Bugs)

| # | Befund | Beleg |
|---|---|---|
| B1 | Agent-Modus mit Claude-Code-Login: Agent-, Review-, Q&A-, Doc- und Terminal-Commands haben keinen `ClaudeCodeCli`-Zweig. Die UI waehlt diesen Provider aber automatisch; der Transport schickt dann einen HTTP-Request mit Methode `CLI` und dem Prompt als Body an die `base_url`. Sicherer Fehlschlag plus ungewollter Versand des Prompt-Texts. | `ai-agent.service.ts:537-547`, `providers.rs:560-579`, `transport.rs:496-510`, `ai_commands.rs:565` |
| B2 | JS/TS-Debugging funktioniert nicht: js-debug wird als `node dapDebugServer.js 0` gestartet (TCP-Server), danach wird ueber stdio gesprochen. `startDebugging`-Reverse-Request wird bestaetigt, aber keine Child-Session erzeugt. Gesucht wird in `~/.vscode/extensions/ms-vscode.js-debug-*`, wo es selten liegt. | `dc-debug/src/launch.rs:737-856`, `client.rs:204`, `client.rs:1454-1469` |
| B3 | LSP-Positionen: `toLspPos` sendet die Scalar-Spalte als UTF-16-`character`. Hover, Completion, Definition, Rename sind nach jedem Emoji/Astral-Zeichen in der Zeile verschoben. | `lsp-intelligence.provider.ts:66`, `ide-workbench.controller.ts:4103` |
| B4 | Collab synchronisiert keinen Text: `sendOps` hat keinen Aufrufer; Host bindet immer `127.0.0.1`. Nur Presence/Chat/Approval fliessen. | `tauri-domain-backends.ts:5427, 5545`, `platform_wave4_commands.rs:628` |
| B5 | OpenAI-Defaults (`gpt-5-codex`, `o4-mini`) werden mit `max_tokens`/`temperature` ueber Chat-Completions angesprochen; das liefert sehr wahrscheinlich HTTP 400. | `providers.rs:685-733` |
| B6 | Veraltete/ungueltige Modell-IDs und Preise fest im Code (`claude-sonnet-4-5`, `claude-haiku-3-5`, `gpt-4.1` ...), keine Modell-Discovery. | `providers.rs:967-990, 1394-1421`, `ai.service.ts:32-38` |
| B7 | `@file` und `@git diff` im Chat haengen Platzhalter-Kommentare statt Inhalt an. | `ai-assistant-panel.component.ts:1472-1495` |
| B8 | "AI Commit Message" ist ein Template ohne LLM-Aufruf. | `packages/tauri-adapters/src/git.ts:326-345` |
| B9 | Simulations-Controls in der Desktop-App: "+ Simulate Guest", "Capture Ping" (erfundene Netzwerkzeile), Mock-DAP-Preset (umgeht Trust-Check), Profiler-Attach nur UI-State, dauerhaftes "Offline Preview"-Badge. | `collab-panel.component.ts:162`, `web-studio-panel.component.ts:548`, `launch.rs:515, 849`, `profiler.service.ts:1276-1310`, `remote-k8s-panel.component.ts:64` |
| B10 | Workspace-Trust-Luecken: `shell_spawn_session`, k8s apply/scale, SSH-Tunnel, VSIX-Install, Docker-Run ohne Trust-Check; Trust-Store-Pfad kommt vom Aufrufer. | `apps/tauri-bridge/src/shell.rs:26`, `platform_wave4_commands.rs`, `sql_docker_commands.rs` |
| B11 | "Sandboxed" Agent-Kommandos sind `Command::new` mit cwd und Timeout; Policy `supervisedWorkspace` genehmigt auch Shell automatisch. | `live_workflows.rs:1223-1255`, `agent.rs:1005` |
| B12 | Large-File-Mode greift schon ab 10.000 Zeilen und schaltet Folding, Brackets, Minimap ab; die Rust-Guardrail (20 MB) wird nie aufgerufen. | `super-editor.component.ts:2687, 3564`, `read_only_encoding.rs:350` |

## 3. Was ist offen (Luecken nach Bereich)

### 3.1 KI / Agenten
- Agent-Loop flach: max. 8 Turns, 4096 Tokens, nicht gestreamt, `propose_edit` nur mit ganzem Dateiinhalt, Tool-Call-Bloecke fallen aus der History, "Plan" sind 3 feste Schritte.
- Kein Prompt-Caching, kein Extended Thinking, Tools nur im Agent-Loop (Chat ohne Tools).
- Kein ACP. Claude Code, Gemini CLI, Codex laufen nur als Terminal-Tab.
- IDE-MCP-Server existiert nur als reine Funktion fuer Tests; kein Listener. MCP-Client ohne OAuth/Header, Protokoll `2024-11-05`.
- Keine parallelen/Hintergrund-Agenten, keine Worktrees, keine Subagenten, kein Plan-Modus, keine persistenten Transkripte/Checkpoints.
- Kontext: keine Embeddings, kein @-Picker, Regeln nur Root-`AGENTS.md`/`CLAUDE.md`/`GEMINI.md` und nur im Chat, kein Memory.
- Inline-Completion nur mit lokalem Ollama sichtbar; kein Next-Edit.

### 3.2 Editor und Sprachen
- Nur 10 Tree-sitter-Grammatiken. Go, C/C++, C#, PHP, Ruby, Kotlin, Swift, Shell, Vue sind Plain Text. Keine TextMate-/nachladbaren Grammatiken.
- LSP: kein Auto-Install, keine benutzerdefinierten Server, ein Server pro Datei, kein Multi-Root, Voll-Dokument-Sync. Semantic Tokens, Workspace-Symbole, typeDefinition, prepareRename, Linked Editing sind im Backend, aber nicht verdrahtet. Keine Pull-Diagnostics.
- Performance ungemessen: 3+ IPCs pro Tastendruck, Caret-Bewegung asynchron, ein globaler Mutex fuer alle Buffer, Volltext-Kopien nach jedem Edit-Burst.
- Barrierefreiheit des Editors praktisch nicht vorhanden (Screenreader kann Code weder lesen noch navigieren).
- Kein Bidi/RTL, Tab-Breite fest 4, kein Vim-/Emacs-Modus, keine Notebooks.
- `InMemoryEditorBackend` (ca. 2.300 Zeilen) dupliziert die Engine in TS; der Structured-Editor nutzt sie immer.

### 3.3 Plattform
- Debug: keine Adapter gebuendelt; kein Python/Java/Go.
- Tests: kein pytest/JUnit/Go trotz Python-/Java-Sprachsupport.
- Extensions: nur deklarative Beitraege; WASM-Host ist nur als Probe-Command erreichbar; kein VS-Code-Extension-Runtime.
- Remote: nur SFTP-Listing und Tunnel; kein Remote-Workspace (FS, Terminal, LSP).
- Kein i18n (UI nur Englisch), kein Settings-Sync.

### 3.4 Qualitaet und Auslieferung
- Kein Real-Tauri-E2E; Frontend-Tests pruefen oft Demo-Daten.
- God-Files: `super-editor.component.ts` 8.732, `ide-workbench.controller.ts` 7.072, `tauri-domain-backends.ts` 5.560, `git-browser.component.ts` 5.086 Zeilen; 34 TS- und 33 Rust-Dateien ueber 1.500 Zeilen.
- Release: `signingIdentity: null`, keine Notarisierung, kein Authenticode, kein Updater, kein Crash-Reporting, keine arm64-Builds fuer Linux/Windows.
- Offen aus `.prompts/`: `087` Clone-Repository-Dialog. Im Working Tree liegt uncommittet "Git: Add to .gitignore" (10 Dateien).

## 4. Vergleich mit der Konkurrenz

Legende: ++ fuehrend, + solide, o teilweise, - fehlt/defekt.

| Faehigkeit | JetBrains (IntelliJ/WebStorm) | VS Code | Zed | Sublime Text | Dev Commander heute |
|---|---|---|---|---|---|
| Editor-Latenz / Startzeit | o | + | ++ | ++ | o (ungemessen, IPC pro Taste) |
| Sprachen out of the box | ++ | o (via Extensions ++) | + | + (Syntax) | - (10 Grammatiken, 5 Sprachen mit LSP-Fokus) |
| Refactoring / Code-Analyse | ++ (eigene PSI-Indizes) | + (LSP) | o | - | o (LSP-abhaengig) |
| Debugger | ++ | ++ | + | - | - (JS/TS defekt) |
| Git / Diff / Merge integriert | ++ | + | o | o (Sublime Merge) | + (Staerke) |
| DB, HTTP, Docker, K8s integriert | ++ (Ultimate) | Extensions | - | - | + (Staerke, ohne Plugins) |
| Extension-Oekosystem | + | ++ | o (WASM) | + | - |
| Remote / Dev Containers | + | ++ | + | - | - |
| Barrierefreiheit | + | ++ | o | o | - |
| Agent-Modus (eigener) | + (Junie) | ++ (Copilot Agent) | + | - | o (flach) |
| Fremde Agenten hosten (ACP) | ++ (Registry, `acp.json`) | o (Claude/Copilot CLI) | ++ (Erfinder) | - | - |
| IDE als MCP-Server / MCP-Bruecke | + | ++ | + | - | - |
| Parallele/Hintergrund-Agenten | + | ++ (Agent Sessions) | + | - | - |
| Inline-/Next-Edit-Completion | + | ++ | ++ | - | o (nur lokal) |
| Signierte Builds, Auto-Update | ++ | ++ | ++ | ++ | - |

Einordnung:
- **Atom** ist seit Dezember 2022 eingestellt; die Autoren haben Zed gebaut. Als Vergleich zaehlt heute Zed (Rust, nativ, ACP).
- **Sublime Text** ist der Massstab fuer Latenz und grosse Dateien, kein IDE- oder KI-Konkurrent.
- **JetBrains** gewinnt ueber Tiefe (Refactoring, Inspektionen, Debugger) - nicht in wenigen Monaten einholbar. Uebers LSP hinaus eigene Sprachintelligenz nachzubauen ist kein sinnvolles Ziel.
- **VS Code** gewinnt ueber das Oekosystem und ist 2026 zur Multi-Agenten-Zentrale geworden (Agent Sessions, Hintergrund-Agenten, MCP-Bruecke zu Claude- und Copilot-CLI).
- Die eigentlichen KI-Wettbewerber sind zusaetzlich **Cursor, Windsurf, Antigravity, Kiro** (alles VS-Code-Forks) sowie die CLI-Agenten **Claude Code, Codex, Gemini CLI**.

## 5. Was ist im KI-Zeitalter besonders wichtig

Die Arbeit verschiebt sich vom Tippen zum **Beauftragen, Beobachten und Pruefen** von Agenten. Wichtigstes Feature ist deshalb nicht Autocomplete, sondern die **Agenten-Werkbank**:

1. **Offene Protokolle statt eigener Agent.** ACP-Host (Claude Code, Codex, Gemini CLI, Junie, Cursor-Agent laufen in der IDE) und ein echter IDE-MCP-Server (Diagnostics, Symbole, Selektion, Tests, Debugger als Tools). So profitiert Dev Commander von jedem Agent-Fortschritt, ohne ihn selbst bauen zu muessen. Das ist der groesste Hebel mit dem kleinsten Aufwand.
2. **Parallele Agenten in isolierten Git-Worktrees** mit einer Sitzungsuebersicht (Status, Kosten, wartet auf Freigabe).
3. **Review als Kernablauf.** Die vorhandene Diff-/Merge- und Git-Staerke wird zum Alleinstellungsmerkmal: Multi-File-Review-Queue, Hunk-Accept, Checkpoints, Tests als Gate, PR aus dem Worktree.
4. **Kontext-Qualitaet.** Echte @-Mentions, Regeldateien (`AGENTS.md`, `CLAUDE.md`, verschachtelt), semantischer Index, Memory.
5. **Vertrauen und Kontrolle.** Echte Sandbox, Freigabestufen, Secret-Redaction, lokale Modelle, Kostenanzeige.
6. **Next-Edit-Vorhersage** und Inline-Edit bleiben Pflicht, sind aber Hygiene, kein Unterscheidungsmerkmal.

## 6. Empfohlene Positionierung

"Beste IDE" ueber Feature-Paritaet mit JetBrains und VS Code ist nicht erreichbar. Erreichbar ist eine klare Nische:

> **Die native, schnelle Agenten-Werkbank mit eingebauten Profi-Werkzeugen** - Zed-Tempo, JetBrains-artige Batterien (Git, Diff, DB, HTTP, Docker) ohne Plugin-Zoo, und der beste Ort, um mehrere Agenten zu steuern und ihre Arbeit zu pruefen.

Daraus folgt die Reihenfolge der Roadmap in `README.md`:
1. Erst ehrlich und korrekt (Bugs B1-B12, Security, echte Tests).
2. Dann die Agenten-Werkbank (ACP, MCP-Server, Worktrees, Review, Kontext).
3. Dann Basis-Paritaet, die jeder erwartet (Debugger, Sprachen, Performance, A11y).
4. Dann Auslieferung (Signierung, Updater) und Ausbau (Remote, Collab, Extensions, i18n).

Bewusst nicht verfolgen: VS-Code-Extension-Runtime nachbauen, eigene Sprachanalyse jenseits LSP, weitere Breiten-Features vor Stabilisierung.
