# UI- & Funktions-Spezifikation (aus `.vorlagen/ui/`)

> Systematische Auswertung aller 17 Vorlagen-Screenshots in `.vorlagen/ui/` (WebStorm / IntelliJ Islands UI) als verbindliche Referenz fuer Layout, Menues, Tool-Windows und Einstellungen von **Dev Commander**.

---

## 1. Hauptfenster-Layout (Workbench)

Vorlagen: `img_git.png`, `img_docker.png`, `img_shell.png`, `img_structure.png`, `img_npm_scripte.png`, `img_package_json_start_scripte.png`

1. **Haupt-Toolbar (oben, kompakt, projektfarbig akzentuierbar):**
   - Links: Projekt-Badge (2-Buchstaben-Monogramm + Projektname, Dropdown fuer Recent/Attach Projects), Git-Branch-Widget (aktueller Branch + Quick-Branch-Popup), aktive Datei/Breadcrumb.
   - Mitte/Rechts: Terminal-Quick-Button, Run-Konfiguration-Dropdown (`tauri:dev`, `npm:start`, `cargo:run` ...), Run-Button (Gruen), Debug-Button, KI-Agenten-Buttons (Claude Code, Gemini, ChatGPT), Search Everywhere (`Cmd+K` / Doppel-Shift), Settings-Zahnrad.
2. **Linke Tool-Window-Leiste (Stripe):**
   - Oben: **Project** (Dateibaum), **Structure** (Outline), **npm / pnpm Scripts**, **Docker / Registry Explorer**, **Bookmarks**, **Tests** (Test Explorer & Live Unit Testing), **Tools** (Scratches, SSR, TODOs, Timeline), **Ext** (Extensions & Importer), **Security** (Workspace Trust, Crash Recovery, Secrets, Prozesse, Logs, `.env`), **Analysis** (Code Metrics, Clones, Dead Code, SQLite/FTS5 Indexer), **Arch** (Dependency Graph, Zyklen, Regeln, Impact), **Market** (Plugin Marketplace & WASM Extension Host).
   - Unten (Bottom Dock Tabs): **Git Log**, **Terminal & AI Agents** (`Cmd+I` Terminal AI), **Find in Files**, **File Compare**, **Problems**, **Debug** (DAP), **Services & Ports**, **Web Studio** (Live Preview, Components, CDP DevTools, OpenAPI/GraphQL), **Profiler** (Flamegraph, Heap Delta, Disassembly, Self-Profiler), **Remote / K8s** (SSH/SFTP, Dev Containers, Kubernetes).
3. **Rechte Tool-Window-Leiste (Stripe):**
   - **AI Assistant** (Claude / ChatGPT / Gemini), **AI Agent** (Autonomer Agent Mode, Multi-File Diff Review, Code Review, Codebase Q&A), **Live Share** (CRDT Echtzeit-Kollaboration, Follow Mode, Session-Chat), **Database / SQL**, **HTTP / REST Client**, **Notifications**, **Themes**.
4. **Zentraler Editor-Bereich (Islands-Karten mit sanften Abstaenden & runden Ecken):**
   - Mehrreihige oder scrollbare **Editor-Tabs** mit Dateityp-Icons, Dirty-Indikator, Schliessen-Button, Pinning, Split Right/Down.
   - Editor-Header-Controls: Split-Ansicht (Code / Split / Preview fuer Markdown, HTML, JSON/XML), Inspektions-Ampel (`Warnings / Errors / Checkmark`) oben rechts.
   - **Gutter**: Zeilennummern (Absolut/Relativ/Hybrid), Git-Diff-Marker, Farbfelder, Folding-Pfeile, **Run-Play-Icons** (z. B. neben jedem Skript in `package.json`, `img_package_json_start_scripte.png`, oder neben Rust `fn main`/`#[test]`).
   - **Editor-Untertabs** fuer strukturierte Modi (z. B. `Source | Tree | Preview` bei JSON/XML/HTML/Markdown).
5. **Untere Statusleiste:**
   - Links: Interaktive **Remote-Transport-Pill** (`Local`/`SSH`/`DevContainer`), **Workspace-Trust-Badge** (`Trusted`/`Restricted Mode`) und klickbare **Breadcrumbs** (`projekt > ordner > datei.ts > Klasse > Methode`).
   - Rechts: **CPU/RAM-Monitor-Pill**, **Indexer-Status-Pill**, **Live-Share-Badge**, Caret-Position (`Line:Col`), Zeilenende (`LF`/`CRLF`), Encoding (`UTF-8` + 9 Encodings), Einrueckung (`2 spaces`/`4 spaces`/`Tab`), aktive Sprache/LSP-Status, UI-Theme & Editor-Schema.

---

## 2. Tool-Windows im Detail

| Tool-Window | Vorlage | Kernfunktionen |
|---|---|---|
| **Project Explorer** | `img_git.png`, `img_popup_menu.png` | Dateibaum mit Dateityp-Icons, Git-Status-Farben, Library-Root-Markierung (`node_modules`, `target`), Ausgeklammerte Ordner (`dist`), Kontextmenue (New, Cut/Copy/Copy Path, Find in Files, Rename, Refactor, Reformat, Optimize Imports, Run/Debug, Framework Generate, Local History, Git, **Compare With...**, Mark Directory As). |
| **Structure (Outline)** | `img_structure.png` | Hierarchische Struktur der aktiven Datei (TS/JS Klassen/Funktionen/Signals, Rust Structs/Impls/Traits/Fns, SQL Statements/Tabellen, JSON-Keys, HTML/XML-DOM, Markdown-Headings) mit Filter & Sprung-Synchronisation. |
| **npm / pnpm Scripts** | `img_npm_scripte.png`, `img_package_json_start_scripte.png` | Erkennung aller `package.json` im Workspace (inkl. pnpm-Monorepo-Packages), Skript-Liste mit Klick/Doppelklick zum Ausfuehren/Debuggen + Inline-Play-Icons direkt im Editor-Gutter von `package.json`. |
| **Git (Git-Browser)** | `img_git.png`, `img_main_menu_git.png` | 3-Spalten-Log: (1) Branch-/Tag-Baum (`HEAD`, `Local`, `Remote`, gruppiert nach Praefix `feat/`, `fix/`), (2) virtualisierte Commit-Tabelle via **GuiExpert Table** mit farbiger Branch-Graph-Spalte, Such-/Regex-/Case-Filter und CI-Status-Icons, (3) Commit-Details (Nachricht, Hash, Autor, Datum, Branch-Pills, geaenderte Dateien mit Diff). Plus Tabs fuer Commit/Staging, Worktrees, Stash. |
| **Terminal (Shell-Console)** | `img_shell.png` | Multi-Tab native PTY-Shell (`Local`, `+`, Profilwahl Bash/Zsh/Pwsh), Split-Terminal, Suche, klickbare Dateipfade/Stacktraces, und **`AI Agents`-Dropdown** direkt in der Terminal-Leiste zum sofortigen Start von Claude Code, Gemini CLI, Codex/ChatGPT CLI im Projektverzeichnis. |
| **Docker & Registry Explorer** | `img_docker.png` | Verwaltung von Containern (Start/Stop/Restart/Logs/Exec-Shell), Images, Volumes, Networks, Docker Compose Stacks sowie **Registry Explorer** (`+`, `-`, Edit, Refresh fuer Docker Hub, GHCR, private Registries). |
| **SQL / Database** | `img_git.png` (rechter Stripe), `img_setup_color_scheme.png` | Datenquellen (SQLite, PostgreSQL, MySQL), Schema-Browser, SQL-Konsole im Super-Editor mit Autocomplete & Ausfuehren, Ergebnis-Grid in **GuiExpert Table** mit Sort/Filter/Export. |

---

## 3. Hauptmenues

| Menue | Vorlage | Wesentliche Aktionen |
|---|---|---|
| **File** | `img_main_menu_file.png` | New, Open, Save As, Attach Project, Recent Projects, Close/Close All/Close Other Projects, Rename Project, Remote Development, Plugins, File Properties (Encoding/LF/ReadOnly), Local History, Save All (`Cmd+S`), Reload All from Disk (`Opt+Cmd+Y`), Repair IDE / Invalidate Caches, Manage IDE Settings (Import/Export), Export, Power Save Mode. |
| **Edit** | `img_main_menu_edit.png` | Undo/Redo (mit Aktionsname), Cut/Copy/Copy Plain/Copy Path-Reference/Paste/Delete, Search in Selection, Find/Replace (Datei & Dateien), Find Usages, Select All, Multi-Caret (`Add Carets to Ends of Selected Lines`), Extend/Shrink Selection (`Opt+Up`/`Opt+Down`), Toggle Case, Join Lines, Duplicate Line/Selection (`Cmd+D`), Fill Paragraph, Sort/Reverse/Transpose Lines, Indent/Unindent/Convert Indents, Macros, Bookmarks, Encode XML/HTML Special Characters. |
| **Code** | `img_main_menu_code.png` | Override/Implement Methods, Generate (`Cmd+N`), **Generate Code with AI...** (`Cmd+#`), Code Completion, Inspect Code, Code Cleanup, Analyze Code / Stack Trace, Insert/Save Live Template (`Cmd+J`), Surround With (`Opt+Cmd+T`), Folding, Line/Block Comment, Reformat Code/File (`Opt+Cmd+L`), Auto-Indent, Optimize Imports (`Ctrl+Opt+O`), Rearrange Code, Move Statement/Element/Line Up/Down/Left/Right. |
| **Git** | `img_main_menu_git.png` | Commit (`Cmd+K`), Push (`Shift+Cmd+K`), Update Project (`Cmd+T`), Pull, Fetch, Merge, Rebase, Branches, New Branch (`Opt+Cmd+N`), New Tag, Reset HEAD, **New Worktree / Worktrees**, Show Git Log, Patch (Create/Apply), Uncommitted Changes (Stash/Rollback), Current File (History/Blame/Compare), GitHub/GitLab, Manage Remotes, Clone, VCS Operations Popup (`Ctrl+V`). |

---

## 4. Einstellungen (Settings-Dialog)

Vorlagen: `img_setup_01.png`, `img_setup_color_scheme.png`, `img_setup_color_scheme_general.png`, `img_setup_editor_appearance.png`, `img_setup_editor_general.png`, `img_setup_keymaps.png`

Zweigeteilter Dialog mit Suchfeld links (Baum-Navigation), Breadcrumb-Header rechts, `Cancel / Apply / OK`:

1. **Appearance & Behavior > Appearance (`img_setup_01.png`):**
   - **Theme** (20+ auswaehlbare IDE-Themes, z. B. Islands Light/Dark, IntelliJ Light, Darcula, One Dark, Gruvbox Light/Dark, Nord, Dracula, Catppuccin Latte/Mocha, Solarized Light/Dark, Tokyo Night, Monokai Pro, GitHub Light/Dark, High Contrast) + `Sync with OS`.
   - **Editor color scheme** (unabhaengig vom IDE-Theme waehlbar!).
   - `Different tool window background`, Accessibility (Zoom, Custom UI Font & Size, Screen Reader, Contrast Scrollbars, Rot-Gruen-Sehschwaeche-Anpassung), UI Options (`Compact mode`, Full path in header, Project colors in toolbar, Smooth scrolling, Icons in menus, Background image), Tree Views (Indent guides, smaller indents), Tool Windows (Show bars/names + Layout-Vorschau).
2. **Keymap (`img_setup_keymaps.png`):**
   - Keymap-Profile (`macOS`, `WebStorm`, `VS Code`, `Windows/Linux`, eigene Kopien), Suche nach Name oder Tastenkombination, Kategorienbaum, Konfliktwarnung am unteren Rand.
3. **Editor > General (`img_setup_editor_general.png`):**
   - Mouse Control (`Cmd+Wheel` Font-Zoom aktiv/alle Editoren, Drag-and-Drop von Code-Fragmenten), Soft Wraps (Glob-Muster, Einrueckung, Indikatoren), Virtual Space, Scroll Offset (vertikal/horizontal), Caret Movement (Wort-/Zeilengrenzen), Smooth Scrolling.
4. **Editor > General > Appearance (`img_setup_editor_appearance.png`):**
   - Caret (Blink-ms, Smooth blink, Block caret, Full line height, Smooth movement), Code Structure (Hard wrap guides, Zeilennummern Absolut/Relativ/Hybrid, Method Separators, Indent Guides), Presentation (Highlight occurrences, Show whitespaces Leading/Inner/Trailing/Selection, Render doc comments, Inlay hints font, **HTML/XML tag tree highlighting** mit Ebenen & Opazitaet, **CSS color preview**), Code Assistance (Intention bulb).
5. **Editor > Color Scheme & General (`img_setup_color_scheme.png`, `img_setup_color_scheme_general.png`):**
   - Schema-Auswahl, Duplizieren/Import/Export, Kategorien fuer General, Language Defaults, Console, Diff & Merge, VCS sowie alle Sprachen (JS/TS, Angular Template, Rust, SQL, HTML, CSS, JSON, XML, Markdown, Dockerfile).
   - **Interaktive Live-Vorschau** mit Beispielcode fuer TODOs, Links, Suche, Folding, Live-Templates, Injected Languages und Code-Inspections (Error, Warning, Weak Warning, Deprecated, Unused, Unknown) inkl. Scrollbar-Markierungen.
6. **Weitere Bereiche im Einstellungsbaum:**
   - Version Control (Git, Diff & Merge), Directories (Mark Sources/Excluded), Build/Execution/Deployment (Docker, Run), Languages & Frameworks (JavaScript/TypeScript, Node/npm/pnpm, Angular, NestJS, React, Vue, Rust/Cargo, SQL), Tools (Terminal, AI Assistants: Claude Code, ChatGPT, Gemini).

---

## 5. Wave-4 Usability- & Islands-Chrome-Standard (Prompt 047)

- **Left Stripe:** Standardmaessig max. 6 gepinnte Kern-Tools (`Project`, `Outline`, `pnpm`, `Docker`, `Tests`, `Marks`) + `More (...)` Overflow-Menue fuer weitere Pro-Tools (`Security`, `Analysis`, `Arch`, `Market`, `Tools`, `Ext`), inkl. Rechtsklick `Pin to Stripe` / `Unpin from Stripe` (im Layout persistiert).
- **Bottom Dock:** Kompakte, jargonfreie Tab-Labels (`Git`, `Terminal`, `Find`, `Compare`, `Problems`, `Debug`, `Services`) + `More (...)` Overflow (`Web Studio`, `Profiler`, `Remote / K8s`) und **`Open in Editor Tab`**-Aktion fuer grosse Arbeitsflaechen (`Git`, `Compare`, `Web Studio`, `Profiler`, `Remote / K8s`, `Architecture`).
- **Responsive Chrome (`1100x760` bis `4K`):** Top-Toolbar klappt sekundaere Button-Labels unter `1260px` ein; einheitliche IDE-Statusleiste ohne doppelte Editor-Statusleiste und ohne erfundene CPU-/RAM-/Index-Zahlen; doppelte HTML-Menueleiste wird auf macOS-Desktop automatisch ausgeblendet; Welcome Screen bei 0 offenen Tabs/Desktop-Start ohne Projekt.
- **24 Themes & GuiExpert Table:** Vollstaendige `[data-ed-scheme]`-Bloecke fuer alle 24 Schemata (inkl. 5 ergaenzter Light-Schemata und `--syn-operator`/`--ed-diff-*` fuer alle 9 Dark-Schemata), vollstaendige `--ge-table-*`-Token-Bruecke + `data-theme`-Sync, wirksamer `--dc-ui-zoom`, Theme-bewusste Color-Scheme-Live-Vorschau und `cellDiv.replaceChildren()` in allen Custom Cell Renderern.
- **Tastatur, Menues, Overlays & wirksame Settings (Prompt 048):** Konfliktfreie Standard-Keymaps in allen 3 Profilen, macOS-`Alt+Cmd`-Mapping ueber `event.code`, IME-/Input-Schutz, `CommandPalette` mit sofortigem Fokus & `Enter`-Close, WAI-ARIA-`MenuBar`, Viewport-begrenztes/scrollbares 31-Item-Kontextmenue, tastaturzugaengliche Tooltips (`role="tooltip"`), Fokus-Rueckgabe in Modalen (`<h2>`), `QuickNav` (`Go to File`/`Symbol`/`Line`/`Recent`), OS- & Explorer-Drag-and-Drop sowie sofort beim App-Start hydrierte Settings ohne Placeholder-Controls.
- **Super-Editor Rust-Rope-UX & Overlays (Prompt 049):** Echte Rust-Rope-IPC ohne Full-Text-Kopien pro Tastenanschlag, pixel-exaktes Word-Wrap (`Alt+Z`) fuer Caret/Selektion/Hit-Test, begrenzte virtuelle horizontale Scrollbar (`.se-hscroll`) >300 Spalten, im sticky `.se-gutter` platzierte Farbfelder ohne Text-Drift, Wort-gruppiertes Undo, Multi-Cursor-Pfeilnavigation ohne Kollaps, voll editierbarer sekundaerer Split-Pane auf gemeinsamem Rope-Puffer, proportional ueber 5.000+ Zeilen skalierende Minimap (Auto-Hide <380 px), Caret-/Maus-verankerte Overlays mit Viewport-Flipping, debounced Mouse-Hover, inline Peek-Zone mit Cross-File-Navigation sowie `<dc-super-editor>` im `StructuredEditorComponent`.
- **Echter VT100/xterm-Terminal-Emulator (Prompt 050):** Voll interaktive `@xterm/xterm`-Panes (`TerminalPaneViewportComponent` + `ShellTabBarComponent`) direkt auf dem Raw-PTY-Stream ohne statische `<input>`-Eingabeleiste oder doppelten Prompt (volle Unterstuetzung fuer `vim`/`htop`/`less`/`claude`/`gemini`/`codex`, Progress-Spinner `\r`, Tab-Completion und unsichtbare Passwort-Prompts), Live-Synchronisation aller 24 Farbschemata (`--term-*`), pro-Pane `FitAddon` + `ResizeObserver` fuer exakte `cols x rows` auch im Split-Modus, Auto-Follow-Scrolling mit "Bottom"-Sprungpill, Scrollback-Suche mit Highlight & Scroll-to-Match, klickbare Dateipfade & Web-Links (`openExternalUrl`), plattform-korrektes Copy/Paste (`Ctrl+C` kopiert Selektion auf Win/Linux, sonst `\x03`) und verdrahteter Terminal-AI-Agent (`ai_suggest_terminal_command`).
- **Tree-sitter AST & Live-LSP-Integration (Prompt 051):** Inkrementelles Tree-sitter-Highlighting, fehlerfreies Bracket-Colorizing (ignoriert Strings, Rust-Raw-Strings, Regexes & Kommentare), AST-Smart-Selection/Folding/Outline, Live-LSP-3.17-Backend (10 Server-Typen inkl. Web/SQL, Streaming-Diagnostics/Progress, Multi-File-Rename, echte Code-Actions fuer Extract-Const/Organize-Imports/Format/AI-Quickfix, korrigierte Postfix-Templates ohne Doppelpunkt-Artefakte) sowie klickbare LSP-Status-Pill in der Statusleiste (`TS: Ready` / `Rust: Indexing 42%` / `LSP: Not Found`).
- **Vollstaendige Git-Workflows & File-Compare-UX (Prompt 052):** Fetch/Pull/Push-Toolbar & VCS-Operations-Popup, Bestaetigungsdialoge fuer Discard/Reset/Delete sowie Tag-Erstellung, Hunk-/Zeilen-Staging im Commit-Tab und direkt im Editor-Gutter, WCAG-AA-konforme Live-Git-Blame-Overlays (`.se-blame-inline` via `--dc-text-secondary`), echte Changelists/Shelf-, Interactive-Rebase- (mit Continue/Abort) & GitHub-/GitLab-PR/MR-Panels ohne Demo-Attrappen, korrigierter Metro-Graph (`incomingLanes`), echte Tag-/Remote-Klassifikation, stabile Autorenfilter und `+500`-Pagination; File-Compare mit Disk-Open/Save, Viewport-Virtualisierung fuer 50k+ Zeilen, `--syn-*`-Syntax-Highlighting, 3-Wege-Merge-Editschutz mit Konflikt-Overwrite-Warnbanner, synchronisierten Current/Incoming-Checkboxen, ein-/ausblendbarem Base-Pane sowie Undo/Redo.
- **Echter DAP-Debugger, Streaming-Test-Runner & nativer HTTP-Client (Prompt 053):** Modularisiertes `DebugPanelComponent` mit virtualisierten GuiExpert-`<dc-data-grid>`-Tabellen fuer Variables, Watch, Call Stack und Breakpoints sowie ausgelagerter `<dc-debug-console>` (REPL + History) ohne plain `<ul>`-Datenlisten; Echtzeit-DAP-Event-Streaming (`Channel<DebugEvent>`), Live-Test-Runner-Streaming (`Channel<TestRunEvent>`) und `notify`-Live-Unit-Testing-Watcher (`Channel<LiveTestingPlan>`); ehrliche Desktop-Adapter (`TauriDebugBackend`, `TauriTestBackend`, `TauriHttpClientBackend`) ohne `Browser*Fake`-Vererbung und ohne simulierte `200 OK`-Antworten.
- **Echte SQL-Treiber & Live-Docker-/OCI-Registry-Explorer (Prompt 054):** `DatabaseStudioComponent` mit SSL-Modus, Read-Only-Option, Query-Timeout, Cancel-Button fuer laufende Queries, EXPLAIN-Plan-Drawer, Inline-Cell-Edit mit dialektsicherer `UPDATE`-Vorschau und Klartext-Secret-Warnbanner fuer SQLite, PostgreSQL und MySQL; `DockerExplorerComponent` mit Live-Log-Streaming (`Follow Live` / `Stop Follow`), Image-Build-Formular, Container-Run, Live-OCI-/Docker-Hub-/GHCR-Registry-Browsing und direktem oeffnen interaktiver `docker exec -it`-xterm-Tabs im `ShellConsoleComponent`.
- **Echte LLM-Streaming-APIs, MCP-Runtime & Live-KI-Agent (Prompt 055):** `AiAssistantPanelComponent` und `AiAgentPanelComponent` zeigen auf dem Desktop echte Provider-Readiness, ein klares Setup-Onboarding-Banner ("Connect Claude, OpenAI, Gemini or Local Ollama") statt gefakter Demo-Steps bei fehlendem API-Key, Live-MCP-Server-Start/Stop/Health-Badges & Tool-Zaehler, atomisches "Apply Accepted" mit Local-History-Checkpoint und vollstaendigem Rollback, sowie sauber verdrahtetes Inline-AI-Replace (`Cmd+#`), Terminal-Explain-Error (`@terminal`-Kontext) und Live-Terminal-AI-Command-Vorschlaege.
- **Echter Background-Indexer, Security-/System-Telemetrie, Productivity-IPC & Architektur-Graph (Prompt 056):** Alle fuenf bisher statischen Frontend-Services (`SecurityCenterService`, `CodeAnalysisService`, `ArchitectureGraphService`, `ProductivityService`, `WorkbenchServicesStore`) starten im Desktop-Modus sauber ohne `INITIAL_*`-/`LEVEL_SEEDS`-Demo-Daten oder hardcoded `2_412` und hydrieren beim Oeffnen/Wechseln eines Workspaces echte Rust-Daten ueber typisierte Tauri-Backends (Live-Indexer-Progress-Channel, echte Prozess-/Port-/Task-/Audit-/Secret-/Log-/Backup-/`.env`-Daten, echter 4-Ebenen-Architektur-Graph inkl. Boundary-Rules, echte Scratches/TODOs/Workspace-SSR/Safe-Move/EditorConfig).
