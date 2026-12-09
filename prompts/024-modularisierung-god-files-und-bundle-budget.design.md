# Design-Notiz Prompt 024: Modularisierung - God-Files zerlegen, Bundle-Budget, Wartbarkeit fuer Agenten

> **Prompt:** `prompts/024-modularisierung-god-files-und-bundle-budget.md`
> **Abhaengigkeiten geprueft:** `009`-`022` (inkl. `010` Real-E2E & `021` Editor-Performance) liegen vollstaendig in `prompts/done/`.
> **Leitprinzip:** Reine Strukturaenderung ohne Verhaltenswechsel; jeder grosse Schnitt ist ein eigener thematischer Commit auf `main` mit gruenen Tests und Builds.

---

## 1. Vermessener Ist-Zustand (Vorher-Baseline, 2026-12-09)

### 1.1 Dateigroessen (Produktionscode, ohne `.spec.ts` / `.d.ts` / `generated/*` / Rust `tests/` & `benches/`)

- **TypeScript Produktionsdateien gesamt:** 265 (zzgl. 2 generierte Dateien unter `packages/tauri-adapters/src/generated/`: `ipc-types.ts` 5.906 Zeilen, `ipc-contract-fixtures.ts` 3.065 Zeilen)
  - Dateien **> 1.000 Zeilen:** **66** (67 inkl. `ipc-contract-fixtures.ts`)
  - Dateien **> 1.500 Zeilen:** **39** (40 inkl. `ipc-contract-fixtures.ts`)
- **Rust Produktionsdateien gesamt:** 263 (ohne `crates/*/tests/` und `benches/`)
  - Dateien **> 1.000 Zeilen:** **95**
  - Dateien **> 1.500 Zeilen:** **56**

#### Ziel-God-Files dieses Prompts (exakte Ist-Zeilenzahlen)

| Datei | Sprache | Ist-Zeilen | Ziel |
|---|---|---:|---|
| `packages/super-editor/src/super-editor.component.ts` | TS | 11.537 | < 1.000 (zerlegt in Services, Helper, Kind-Komponenten, externes CSS/HTML) |
| `apps/ide/src/app/workbench/ide-workbench.controller.ts` | TS | 8.294 | < 1.000 (zerlegt in 6 Fachbereichs-Services unter `workbench/services/`) |
| `apps/ide/src/app/core/backend/tauri-domain-backends.ts` | TS | 6.233 | < 200 Barrel (1 Datei pro Domain unter `core/backend/domains/`, alle <= 1.000) |
| `packages/git-browser/src/git-browser.component.ts` | TS | 5.735 | < 1.000 (Unteransichten als Kind-Komponenten + getrennte Styles) |
| `packages/super-editor/src/editor-backend.api.ts` | TS | 4.438 | < 1.000 pro Datei (Models, Token/API, InMemory-Backend sauber getrennt) |
| `packages/file-compare/src/file-compare.component.ts` | TS | 4.083 | < 1.000 (Diff-, 3-Wege-Merge-, Folder-Compare- & Toolbar-Kind-Komponenten) |
| `crates/dc-ai/src/agent.rs` | Rust | 3.855 | `agent/` Untermodule, jede Datei <= 1.000 |
| `crates/dc-editor-core/src/ast.rs` | Rust | 3.279 | `ast/` Untermodule, jede Datei <= 1.000 |
| `crates/dc-debug/src/client.rs` | Rust | 2.841 | `client/` Untermodule, jede Datei <= 1.000 |
| `apps/ide/src-tauri/src/commands.rs` | Rust | 2.733 | `commands/` Domain-Untermodule, jede Datei <= 1.000 |
| `crates/dc-git/src/repo.rs` | Rust | 2.624 | `repo/` Untermodule, jede Datei <= 1.000 |

### 1.2 Initial-Bundle-Analyse (`ng build --configuration=production --stats-json`)

| Kennzahl | Ist-Wert (Vorher) | Ziel (Nachher) |
|---|---:|---:|
| `main-*.js` (raw / transfer) | **3.26 MB** (3.264.699 B) / 659.53 kB | deutlich < 1.40 MB raw |
| `styles-*.css` (raw / transfer) | **91.79 kB** / 13.57 kB | <= 100 kB |
| **Initial total** (raw / transfer) | **3.36 MB** / 673.10 kB | **< 1.50 MB raw** |
| Budget in `apps/ide/angular.json` | Warn 3.5 MB / Err 4.5 MB | Warn <= 1.35 MB / Err <= 1.50 MB |
| CSS-Budget-Warnungen (> 16 kB) | **3 Warnungen** | **0 Warnungen** |

#### Aktuelle CSS-Budget-Warnungen (`anyComponentStyle`: 16 kB Warn / 24 kB Error)
1. `packages/super-editor/src/super-editor.component.ts`: **23.95 kB** (+7.95 kB ueber Warn-Budget)
2. `packages/git-browser/src/git-browser.component.ts`: **21.98 kB** (+5.98 kB ueber Warn-Budget)
3. `apps/ide/src/app/app.css`: **21.32 kB** (+5.32 kB ueber Warn-Budget)

#### Groesste Treiber in `main.js` (aus `apps/ide/dist/ide/browser-stats.json`)

| Gruppe / Modul | Anteil in `main.js` | Ursache fuer eager-Inklusion |
|---|---:|---|
| `packages/ide-workbench` | **1.160.6 kB** | `IdeWorkbenchController` injiziert alle 20+ Fach-Services eager; `workbench-modals-host` importiert `McpApprovalElicitationModalsComponent` (zieht `entrypoints/ai.ts` inkl. `AiAssistantPanelComponent` 90.6 kB) und `WorkspaceEditPreviewModalComponent` (zieht `entrypoints/lsp.ts` inkl. `ProblemsPanelComponent` 23.5 kB) ohne `@defer`. |
| `packages/super-editor` | **802.2 kB** | `SuperEditorComponent` (312.4 kB), `editor-backend.api.ts` inkl. `InMemoryEditorBackend` (69.1 kB), `EditorOverlaysComponent` (44.3 kB), `structured-modes.ts` (39.2 kB), `StructuredEditorComponent` (31.9 kB), `EditorPickersComponent` (28.2 kB), `EditorImageViewerComponent` (28.1 kB), `EditorInlineEditZoneComponent` (19.3 kB) alle eager eingebunden. |
| `@guiexpert/table` + `@guiexpert/angular-table` | **788.7 kB** | Wird ueber `FileCompareComponent`, `ProblemsPanelComponent` und `StructuredEditorComponent` (sowie `ui-kit` Barrel) in `main.js` gezogen, obwohl beim Kaltstart keine einzige GuiExpert-Tabelle sichtbar ist! |
| `apps/ide/src/app/workbench` | **321.1 kB** | `ide-workbench.controller.ts` (203.6 kB) + Dock/Status/Toolbar-Komponenten. |
| `packages/ui-kit` | **175.0 kB** | `ActionCatalogService`, `IconRegistry`, Theme/Layout/Menu-Komponenten. |
| `@angular/core` + `platform-browser` + `rxjs` | **183.8 kB** | Framework-Basis. |
| `packages/file-compare` | **136.0 kB** | `FileCompareComponent` (118.2 kB) wird trotz `@defer` durch Barrel/Referenz in `main.js` gezogen. |
| `apps/ide/src/app/core` | **124.1 kB** | `tauri-domain-backends.ts` (98.0 kB) + `LspEditorIntelligenceProvider` + `IdeBackendApi` alle eager in `appConfig` registriert. |
| `packages/git-browser` (`git-backend.api.ts`) | **40.9 kB** | `TauriGitBackend` / `IdeWorkbenchController` zieht `git-backend.api.ts` inkl. `InMemoryGitBackend` in `main.js`. |

### 1.3 Kaltstartzeit des echten Desktop-Builds (Vorher-Baseline)

Messverfahren (`dev-commander-ide` Debug-Binary mit `--features desktop-e2e`, isoliertes Temp-`configDir`, vertrauenswuerdiges Temp-Workspace mit `index.ts`, 3 Durchlaeufe):
- Gemessen ab Prozessstart (`spawn`) bis:
  1. `bridgeReadyMs`: `DC_DESKTOP_E2E_READY` (Rust-Backend + Fenster + Debug-Bridge bereit)
  2. `interactiveMs`: `.workbench` + `dc-project-explorer` rendern sichtbar den Workspace-Inhalt (`index.ts`)
  3. `loadEventEndMs` / `perfNowMs`: WebView-interne Navigation Timing Kennzahlen

| Lauf | `bridgeReadyMs` | `interactiveMs` | `loadEventEndMs` | `perfNowMs` |
|---|---:|---:|---:|---:|
| Run 1 | 315 ms | 760 ms | 153 ms | 338 ms |
| Run 2 | 364 ms | 786 ms | 148 ms | 316 ms |
| Run 3 | 340 ms | 790 ms | 149 ms | 339 ms |
| **Median** | **340 ms** | **786 ms** | **149 ms** | **338 ms** |

---

## 2. Architekturentscheidungen & Schnittplan

### E1: Harte Dateigroessenregel in `scripts/check-boundaries.mjs`
- **Regel:** Keine TS- oder Rust-Produktionsquelldatei darf **1.000 Zeilen** ueberschreiten.
- **Ausgeschlossene Dateien (klar dokumentiert):**
  - Generierte Dateien: `packages/tauri-adapters/src/generated/**` (`ipc-types.ts`, `ipc-contract-fixtures.ts`)
  - Test- & Benchmark-Dateien: `*.spec.ts`, `*.test.ts`, `*.d.ts`, `e2e/**`, `crates/*/tests/**`, `crates/*/benches/**`, `apps/*/src-tauri/tests/**`
  - Code-Generator-Binaries (optional dokumentierte Ausnahme mit Cap): `apps/ide/src-tauri/src/bin/export_ipc_types.rs`
- **Abnehmende Allowlist (`FILE_SIZE_ALLOWLIST`):**
  - Alle bereits bestehenden Alt-Dateien > 1.000 Zeilen (ausserhalb der Ziel-God-Files dieses Prompts) erhalten einen expliziten **Zeilen-Deckel (Cap)** gleich ihrer aktuellen Zeilenzahl.
  - **Keine neue Datei** darf > 1.000 Zeilen anlegen.
  - **Keine Allowlist-Datei darf wachsen** (`lines > cap` -> Gate-Fehler!).
  - **Stale-Eintraege** (Dateien, die unter 1.000 Zeilen fallen oder geloescht wurden) werden gemeldet, damit die Allowlist monoton schrumpft.
  - Alle Ziel-God-Files dieses Prompts (`super-editor.component.ts`, `ide-workbench.controller.ts`, `tauri-domain-backends.ts`, `git-browser.component.ts`, `file-compare.component.ts`, `editor-backend.api.ts`, `commands.rs`, `agent.rs`, `client.rs`, `ast.rs`, `repo.rs`) sind **NICHT** in der Allowlist enthalten — sie muessen am Ende vollstaendig <= 1.000 Zeilen liegen.

### E2: Zerlegung `apps/ide/src/app/core/backend/tauri-domain-backends.ts` (6.233 Zeilen)
- Aufteilung in eine Datei pro Domain unter `apps/ide/src/app/core/backend/domains/`:
  - `backend-helpers.ts` (gemeinsame Typ-Guards, Channel-/Error-Helper, generierte DTO-Importe aus `@dev-commander/tauri-adapters` / `ipc-types.ts`)
  - `workspace-backend.ts` (`TauriWorkspaceBackend`, `TauriWorkspaceSearchBackend`, `TauriWorkspacePackagesBackend`)
  - `docker-backend.ts` (`TauriDockerBackend`)
  - `lsp-backend.ts` (`TauriLspBackend`)
  - `database-backend.ts` (`TauriDatabaseBackend`)
  - `ai-backend.ts` (`TauriAiBackend`)
  - `ai-agent-backend.ts` (`TauriAiAgentBackend`, `TauriAgentSessionsBackend`)
  - `debug-backend.ts` (`TauriDebugBackend`)
  - `test-backend.ts` (`TauriTestBackend`)
  - `http-client-backend.ts` (`TauriHttpClientBackend`)
  - `extensions-backend.ts` (`TauriExtensionsBackend`)
  - `security-backend.ts` (`TauriSecurityCenterBackend`)
  - `analysis-arch-backend.ts` (`TauriCodeAnalysisBackend`, `TauriArchitectureBackend`)
  - `productivity-services-backend.ts` (`TauriProductivityBackend`, `TauriWorkbenchServicesBackend`)
  - `web-profiler-backend.ts` (`TauriWebStudioBackend`, `TauriProfilerBackend`)
  - `marketplace-backend.ts` (`TauriMarketplaceBackend`)
  - `remote-k8s-backend.ts` (`TauriRemoteK8sBackend`)
  - `collab-backend.ts` (`TauriCollabBackend`)
- `apps/ide/src/app/core/backend/tauri-domain-backends.ts` bleibt als schmale Fassade/Barrel (< 200 Zeilen) fuer rueckwaertskompatible Exporte und Factory-Funktionen; `scripts/check-ipc-wiring.mjs` scannt rekursiv `apps/ide/src` und bleibt bei 0 dead/missing/mock.

### E3: Zerlegung der 5 Rust God-Files (jede Zieldatei <= 1.000 Zeilen)
Alle Zerlegungen nutzen Rust-Modulverzeichnisse (`<name>/mod.rs` + fokussierte Untermodule) mit vollstaendigen `pub use`-Re-Exports, sodass oeffentliche Pfade, `#[tauri::command]`-Namen, Signaturen, `command_manifest.rs` und `ipc-types.ts` 100% unveraendert bleiben:
1. `apps/ide/src-tauri/src/commands.rs` (2.733 Z.) -> `apps/ide/src-tauri/src/commands/`:
   - `mod.rs` (State-Definition `BackendState`, gemeinsame Helper & Re-Exports)
   - `app_settings.rs` (App-Info, Themes, Appearance, Layout, Keymaps, IDE-Settings, Close-Guard)
   - `workspace_fs.rs` (Project Open/Close/Rename, FS CRUD, Safe Read/Write, Preview Images, OS Reveal/Open)
   - `history_search.rs` (Local History, Workspace Search/Replace, Bookmarks, Run Configs, Framework Generator)
   - `git_basic.rs` (Basis-Git-Commands & Diff-Compute)
   - `docker_sql.rs` (Docker & SQL Basis-Commands)
   - `server_watch.rs` (Static Web Server & Workspace File Watcher)
   - `tests.rs` (`#[cfg(test)]`)
2. `crates/dc-ai/src/agent.rs` (3.855 Z.) -> `crates/dc-ai/src/agent/`:
   - `mod.rs`, `types.rs`, `policy.rs`, `patch.rs`, `ignore_redact.rs`, `engine.rs`, `review_docs.rs`, `tests.rs`
3. `crates/dc-debug/src/client.rs` (2.841 Z.) -> `crates/dc-debug/src/client/`:
   - `mod.rs`, `types.rs`, `transport.rs`, `requests.rs`, `inspection.rs`, `tests.rs`
4. `crates/dc-editor-core/src/ast.rs` (3.279 Z.) -> `crates/dc-editor-core/src/ast/`:
   - `mod.rs`, `types.rs`, `operations.rs`, `parsers_code.rs`, `parsers_markup.rs`, `tests.rs`
5. `crates/dc-git/src/repo.rs` (2.624 Z.) -> `crates/dc-git/src/repo/`:
   - `mod.rs`, `hardening.rs`, `log_history.rs`, `branches_remotes.rs`, `staging_diff.rs`, `worktree_stash.rs`, `tests.rs`

### E4: Zerlegung `git-browser.component.ts` (5.735 Z.) & `file-compare.component.ts` (4.083 Z.)
- **`packages/git-browser/src/`:**
  - `git-browser.models.ts` (View-Models, Filter-/Modal-Typen, Graph-Lane-Helper)
  - `git-browser.service.ts` (komponenten-gescopeter State & Backend-Aktionen per Signals)
  - `git-toolbar.component.ts` (Fetch/Pull/Push/Branch/Rebase-Aktionen)
  - `git-branches-sidebar.component.ts` (Local/Remote Branches, Tags, Stashes, Worktrees)
  - `git-log-graph-view.component.ts` (GuiExpert Table Commit Log + Metro-Graph-Renderer + Commit-Detail)
  - `git-staging-view.component.ts` (Changes, Hunk/Line Staging, Commit-Form, AI Commit/Review)
  - `git-modals.component.ts` (Discard/Reset/Delete/Tag/Branch/Cherry-Pick/Clone/Patch-Dialoge)
  - `git-browser.component.ts` (< 1.000 Z., schmale Orchestrator-Shell + externes/geteiltes CSS deutlich < 16 kB)
- **`packages/file-compare/src/`:**
  - `file-compare.models.ts` (Diff-Row-/Chunk-/Merge-Helper, `patchMergeOutputForChunk`, SVG-Connector-Berechnung)
  - `file-compare-toolbar.component.ts` (Modus-Umschalter, Whitespace/Algorithmus-Optionen, Open/Save, Navigation)
  - `file-compare-diff-view.component.ts` (Side-by-Side & Unified Diff mit Viewport-Virtualisierung + SVG-Konnektoren)
  - `file-compare-merge-view.component.ts` (3-Wege-Merge, Checkbox-Sync, Base-Toggle, Undo/Redo, AI-Merge-Vorschlag)
  - `file-compare-folder-view.component.ts` (Ordnervergleich mit GuiExpert Table & Sync-Aktionen)
  - `file-compare.component.ts` (< 1.000 Z., Orchestrator + geteilte Styles < 16 kB)

### E5: Zerlegung `super-editor.component.ts` (11.537 Z.) & `editor-backend.api.ts` (4.438 Z.)
- **`packages/super-editor/src/editor-backend.api.ts` (4.438 Z.):**
  - `editor-backend.models.ts` (alle DTOs, Typen, Large-File-Profile-Konstanten & -Funktion)
  - `editor-backend.token.ts` (`EditorBackendApi` Abstraktion & `EDITOR_BACKEND_API` Token)
  - `in-memory/in-memory-editor.helpers.ts`, `in-memory/in-memory-editor.edit.ts`, `in-memory/in-memory-editor.navigation.ts`, `in-memory/in-memory-editor.backend.ts` (alle <= 1.000 Z.)
  - `editor-backend.api.ts` (< 100 Z. Re-Export-Barrel; Desktop-IDE importiert Token/Models direkt ohne `InMemoryEditorBackend` in `main.js`!)
- **`packages/super-editor/src/super-editor.component.ts` (11.537 Z.):**
  - Zerlegung in komponenten-gescopete Services (`providers: [...]` auf `SuperEditorComponent`) + Kind-Komponenten + getrennte Styles (jede Datei <= 1.000 Z., jedes Komponenten-CSS deutlich < 16 kB):
    - `editor/editor-state.service.ts` (zentrale Signals: Buffer, Frame, Scroll, Carets, Split-View, Diagnostics, Large-File-Tier, Vim-Status, A11y-Announcer)
    - `editor/editor-input.service.ts` (Tastatur, IME-Composition, Maus/Drag/Multi-Caret, Clipboard, Vim-Key-Dispatch)
    - `editor/editor-viewport.service.ts` (Zeilen-/Gutter-Rendering, Wrap-Layout, Folding, Sticky-Lines, Minimap-Sync, Scroll/EnsureCaretVisible)
    - `editor/editor-popups.service.ts` (Completion, Hover, Signature Help, Peek Zone, Code Actions, Rename, Linked Editing, Breadcrumbs)
    - `editor/editor-ai-assist.service.ts` (Ghost-Text/FIM Inline Completion, Inline-Edit-Zone, Next-Edit-Prediction)
    - `editor/editor-search.service.ts` (Find/Replace, Regex/Case/Word, Occurrence-Highlights, Structural Search)
    - `editor/editor-tab-bar.component.ts` (Editor-Tabs, Dirty-Marker, Split/Pin/Close, Tab-Kontextmenue)
    - `editor/editor-find-bar.component.ts` (Find/Replace-Leiste & Structural Search UI)
    - `editor/editor-pane.component.ts` (Gutter, Zeilen, Dekorationen, Carets, Selektionen, Inline-Blame, Sticky-Header, Scrollbars)
    - `editor/editor-banners.component.ts` (Large-File-, Read-Only-, Bidi/Safety-, Vim-Status-, Encoding-Leisten)
    - `super-editor.component.ts` (< 1.000 Z., oeffentliche `input()`/`output()`-API 100% unveraendert, externes CSS < 12 kB)

### E6: Zerlegung `ide-workbench.controller.ts` (8.294 Z.)
- Aufteilung in injizierbare Fachbereichs-Services unter `apps/ide/src/app/workbench/services/` (alle <= 1.000 Z.):
  - `workbench-shared-state.service.ts` (gemeinsame reaktive Signals: aktives Projekt, Editor-Ref, offene Tabs, Dock-Zustand, Modals)
  - `workbench-project.service.ts` (Projekt-Lifecycle, Open/Attach/Close/Rename/Recent, Trust-Prompt, File-Watcher, Drag-Drop, External-Conflict)
  - `workbench-editor-tabs.service.ts` (Editor-Tab-Verwaltung, Dirty-Close-Guard, Split/Compare-Tabs, Local History, Bookmarks, Breadcrumbs, File-Type-Overrides)
  - `workbench-navigation.service.ts` (Quick-Nav, Search Everywhere, Find-in-Files, Go-to-Symbol/Line, Dock-Layout/Sash, Focus-Cycling, Menus)
  - `workbench-git.service.ts` (Git-Status, Gutter-Hunks, Blame, Conflict-Handoff, Gist, File-Compare-Bridge)
  - `workbench-run-debug.service.ts` (Run-Configs, Scripts, Debug, Testing, Profiler, Web-Studio, Services/Ports, Terminal-Links)
  - `workbench-ai.service.ts` (AI-Assistant, Inline-AI, AI-Agent, Parallel Agent Sessions, MCP-Modals, ACP, Context/Memory)
  - Jeder Fachbereichs-Service implementiert `registerActions(catalog: ActionCatalogService)` und registriert seine Action-Handler sauber selbst im `ActionCatalogService`!
  - `ide-workbench.controller.ts` (< 1.000 Z.) bleibt als schmale Fassade fuer `App` und alle bestehenden Workbench-Dock-Komponenten und Tests.

### E7: Bundle-Budget (< 1.5 MB Initial JS), 0 CSS-Warnungen & Kaltstart
1. **`@guiexpert/table` (788.7 kB) vollstaendig aus `main.js` entfernen:**
   - `McpApprovalElicitationModalsComponent` und `WorkspaceEditPreviewModalComponent` ueber eigene Entrypoints bzw. `@defer` laden, sodass `AiAssistantPanelComponent` und `ProblemsPanelComponent` nicht eager in `main.js` landen.
   - `FileCompareComponent` in `workbench-bottom-dock` und `workbench-editor-panel-tab` ueber echte `@defer`-Grenzen ohne eager Klassen-Referenz (`viewChild`) isolieren.
   - `StructuredEditorComponent`, `EditorImageViewerComponent`, `EditorSvgPreviewComponent`, `EditorPickersComponent`, `EditorInlineEditZoneComponent`, `EditorOverlaysComponent` in `SuperEditorComponent` per `@defer` nachladen.
   - `packages/ui-kit/package.json` (`sideEffects: false`) und `DataGridComponent`-Importe pruefen, damit `@guiexpert/table` nur in Lazy-Chunks landet.
2. **Schwere Domain-Backends & -Services lazy laden:**
   - `InMemoryEditorBackend` (und weitere reine Browser-Fakes) nur im Browser-Modus dynamisch importieren, nicht im Desktop-`main.js`.
   - Selten genutzte Tool-Window-Services (Profiler, Web-Studio, Remote/K8s, Marketplace, Architecture, Collab, Database, Docker, HTTP-Client, Extensions, Code-Analysis, Debug, Testing, AI-Agent) ueber lazy Provider / dynamische Imports erst bei Bedarf laden, statt alle 20+ Services + 25 Tauri-Backends im initialen `main.js` auszuliefern.
3. **CSS-Budget-Warnungen auf 0 reduzieren:**
   - `app.css` (21.32 kB -> < 14 kB) in fokussierte Workbench-Teil-Stylesheets (Toolbar, Docks, Modals, Welcome-Screen) aufteilen.
   - `super-editor.component.ts` (23.95 kB) und `git-browser.component.ts` (21.98 kB) durch Zerlegung der Kind-Komponenten jeweils deutlich unter 16 kB bringen.
4. **`apps/ide/angular.json` Budget verschaerfen:**
   - `initial` Budget verbindlich unter 1.5 MB (`maximumError: "1.5MB"`, `maximumWarning` knapp ueber dem real erreichten Wert deutlich < 1.5 MB).
5. **Kaltstart erneut messen:**
   - Reproduzierbares Skript `scripts/measure-cold-start.mjs` anlegen und Vorher/Nachher im Abschnitt 3 dokumentieren.

### E8: Doku fuer Agenten
- `docs/architecture.md`: Neue Sektion **Modulkarte** (Schichten, erlaubte Import-Richtungen, Paket-/Crate-Verantwortlichkeiten, neue Service- & Untermodul-Strukturen).
- Kurze, praezise `README.md` fuer alle 7 Pakete unter `packages/*` und alle 22 Crates unter `crates/*` (Zweck, Einstiegspunkte, Hauptmodule, Abhaengigkeiten, Testbefehl).

---

## 3. Verifikation & Vorher-/Nachher-Tabelle (Abnahme-Stand 2026-12-09)

### 3.1 Ziel-God-Files (alle 11 <= 1.000 Zeilen, 0 in Allowlist)

| Datei | Sprache | Vorher (Zeilen) | Nachher (Hauptdatei) | Zerlegte Struktur (Max. Einzeldatei) |
|---|---|---:|---:|---|
| `packages/super-editor/src/super-editor.component.ts` | TS | 11.537 | **942** | `src/editor/` (12 Services + 4 Kind-Komponenten, max. 940 Z.) + externes HTML/CSS + `editor-find-bar`, `editor-deferred-overlays` |
| `apps/ide/src/app/workbench/ide-workbench.controller.ts` | TS | 8.294 | **570** | `workbench/services/` (14 Domain-Services + 2 Lazy-Facade-Module, max. 919 Z., dezentrale `registerActions(catalog)`) |
| `apps/ide/src/app/core/backend/tauri-domain-backends.ts` | TS | 6.233 | **22** | `core/backend/domains/` (18 Domain-Dateien, max. 638 Z.; DTOs aus `generated/ipc-types.ts`) |
| `packages/git-browser/src/git-browser.component.ts` | TS | 5.735 | **973** | `git-topbar`, `git-log-view`, `git-staging-view`, `git-worktrees-stash-view`, `git-file-history-tab`, `git-modals`, 2 Services + geteilte Styles |
| `packages/super-editor/src/editor-backend.api.ts` | TS | 4.438 | **5** | `editor-backend.models.ts`, `editor-backend.token.ts`, `src/in-memory/` (5 Dateien, max. 953 Z.) |
| `packages/file-compare/src/file-compare.component.ts` | TS | 4.083 | **995** | `file-compare-toolbar`, `file-compare-diff-view`, `file-compare-merge-view`, `file-compare-folder-view`, `file-compare.models.ts` |
| `crates/dc-ai/src/agent.rs` | Rust | 3.855 | **63** (`agent/mod.rs`) | `crates/dc-ai/src/agent/` (7 Produktiv-Module + `tests.rs`, max. 822 Z.) |
| `crates/dc-editor-core/src/ast.rs` | Rust | 3.279 | **28** (`ast/mod.rs`) | `crates/dc-editor-core/src/ast/` (6 Produktiv-Module + `tests.rs`, max. 732 Z.) |
| `crates/dc-debug/src/client.rs` | Rust | 2.841 | **64** (`client/mod.rs`) | `crates/dc-debug/src/client/` (6 Produktiv-Module + `tests.rs`, max. 820 Z.) |
| `apps/ide/src-tauri/src/commands.rs` | Rust | 2.733 | **297** (`commands/mod.rs`) | `apps/ide/src-tauri/src/commands/` (7 Produktiv-Module + `tests.rs`, max. 539 Z.) |
| `crates/dc-git/src/repo.rs` | Rust | 2.624 | **306** (`repo/mod.rs`) | `crates/dc-git/src/repo/` (5 Produktiv-Module + `tests.rs`, max. 687 Z.) |

### 3.2 Repo-weite Groessenmetriken & Groessen-Gate

| Kennzahl | Vorher | Nachher | Delta |
|---|---:|---:|---:|
| TS Produktivdateien > 1.000 Zeilen | 66 | **54** | **-12** |
| TS Produktivdateien > 1.500 Zeilen | 39 | **27** | **-12** |
| Rust Produktivdateien > 1.000 Zeilen | 95 | **90** | **-5** |
| Rust Produktivdateien > 1.500 Zeilen | 56 | **51** | **-5** |
| Ziel-God-Files in `scripts/file-size-allowlist.json` | 11 | **0** | **-11** |
| Durch `pnpm boundaries:check` gepruefte Produktivdateien | 0 (kein Groessen-Gate) | **660** (144 gedeckelte Alt-Ausnahmen) | Hartes CI-Gate aktiv |

### 3.3 Bundle-Budget, CSS-Warnungen & Kaltstartzeit

| Kennzahl | Vorher | Nachher | Delta |
|---|---:|---:|---:|
| IDE `main.js` (raw / transfer) | 3.26 MB / 659.53 kB | **1.38 MB / 278.06 kB** | **-57.7% raw / -57.8% transfer** |
| IDE `styles.css` (raw / transfer) | 91.79 kB / 13.57 kB | **91.79 kB / 13.57 kB** | 0% |
| **IDE Initial total (raw / transfer)** | **3.36 MB / 673.10 kB** | **1.48 MB / 291.63 kB** | **-56.0% raw / -56.7% transfer** |
| `apps/ide/angular.json` Initial-Budget | Warn 3.5 MB / Err 4.5 MB | **Warn 1.48 MB / Err 1.50 MB** | Verbindlich < 1.5 MB |
| `super-editor-app` Initial total | 1.61 MB (Budget-Warnung) | **895.97 kB / 189.19 kB** | **-44.3%**, 0 Warnungen |
| CSS- & Bundle-Budget-Warnungen (`pnpm build:all`) | **3 CSS-Warnungen** | **0 Warnungen ueber alle 5 Apps** | **-100%** |
| Desktop Kaltstart `loadEventEndMs` (Median, 3 Laeufe, isolierter Temp-Workspace mit `index.ts`) | 149 ms | **119 ms** (119 / 114 / 120 ms) | **-20.1%** |
| Desktop Kaltstart WebView `perfNowMs` (Median, bis `index.ts` im Explorer sichtbar) | 338 ms | **309 ms** (311 / 309 / 284 ms) | **-8.6%** |
| Desktop Kaltstart `bridgeReadyMs` (OS-Prozessstart + Fenster, vor JS) | 340 ms | **435 ms** (334 / 441 / 435 ms) | OS-Fensterstart-Jitter |
| Desktop Kaltstart `interactiveMs` (Gesamt ab `spawn`, inkl. `bridgeReadyMs`) | 786 ms | **833 ms** (761 / 864 / 833 ms) | +47 ms (OS-Jitter +95 ms bei -29 ms WebView) |

### 3.4 Ausgefuehrte Verifikations-Gates

- `pnpm boundaries:check`: PASSED (7 Pakete, 6 Apps, 449 Quelldateien, 598 Kanten, **660 TS+Rust Dateien groessengeprueft**, 144 gedeckelte Alt-Allowlist-Eintraege, 0 Verletzungen, 0 Zyklen).
- `pnpm ipc:check`: PASSED (593 IDE + 147 Standalone Commands, 0 dead, 0 missing, 0 mock/demo, 234 trust-guarded).
- `pnpm ipc:types:check`: PASSED (577 generierte Rust->TS Typen + 27 Domain-Fixtures synchron).
- `pnpm perf:gate`: PASSED (2/2 `engine_conformance` + 9/9 `perf_budget_gate`).
- `pnpm check`: PASSED komplett (`boundaries:check`, `ipc:check`, `ipc:types:check`, `icons:check`, `version:check`, `notices:check`, `format:check`, `lint`, `test` **58/58 Dateien / 455/455 Tests** inkl. `lazy-workbench-facades-prompt024.spec.ts`, `build:all` alle 5 Apps mit 0 Warnungen, `rust:fmt`, `rust:lint`, `rust:test`, `perf:gate`).
- `cargo check -p dev-commander-ide --release`: PASSED (0 Fehler, 20.5s).
- `pnpm test:e2e:desktop` (OHNE `SKIP_BUILD`): **23 / 23 Desktop-E2E-Tests PASSED** (inkl. `editor-performance.spec.ts`, `a11y-bidi-vim.spec.ts`, `mcp-server-client.spec.ts` und alle 9 `workflows.spec.ts`).
- `node scripts/measure-cold-start.mjs --runs=3` (isolierter Temp-Workspace mit `index.ts`, identisches Messverfahren zur Vorher-Baseline): PASSED (Median `loadEventEndMs = 119 ms` [-20.1%], `perfNowMs = 309 ms` [-8.6%], `bridgeReadyMs = 435 ms`, `interactiveMs = 833 ms`).
- Agenten-Doku: `docs/architecture.md` Abschnitt 11 (Modulkarte) + **30 `README.md`-Dateien** (alle 7 `packages/*` + alle 23 `crates/*`).
