# Prompt 031: Git-Kontextmenue Teil 1 - Kernaktionen (Add, Commit, Show Diff, Blame, History, Rollback) & Ordner-Git-Status

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/angular-22.md`, `.agents/rules/rust-guidelines.md`, `.agents/rules/tauri-monorepo.md`, `docs/architecture.md`, `prompts/AUFTRAG.md`.
> **Prioritaet:** P0 (Taeglicher Git-Workflow direkt aus Project Explorer, Editor-Tab & Editor)
> **Abhaengigkeiten:** Keine offenen Vorbedingungen (`009` - `030` liegen in `prompts/done/`)
> **Groesse:** M-L
> **Nachfolger:** `032` (Compare with Revision / Branch or Tag / Show Current Revision), `033` (Push/Pull/Fetch, Branching, Stash/Unstash, GitHub/GitLab-Untermenue, Remotes & Clone)
> **Betroffene Bereiche:** `crates/dc-git`, `apps/tauri-bridge`, `apps/ide/src-tauri`, `packages/tauri-adapters`, `packages/ui-kit`, `packages/git-browser`, `packages/ide-workbench`, `packages/super-editor`, `apps/ide`.

---

## 1. Ist-Zustand & Problemstellung (zuerst im Code verifizieren)

Ein Vergleich des aktuellen `Git >`-Kontextmenues in Dev Commander mit dem JetBrains/WebStorm-Zielbild zeigt erhebliche Luecken und mehrere reale Bugs im Zusammenspiel zwischen Explorer, Editor und Rust-Backend:

1. **Stark unvollstaendiges `Git >`-Kontextmenue im Project Explorer (`packages/ide-workbench/src/project-explorer/project-explorer.component.ts:1461-1502`):**
   - Aktuell gibt es im Explorer unter `Git >` nur drei Eintraege: `Add to .gitignore`, `Show History` und `Compare with HEAD` (bei Ordnern deaktiviert).
   - Kernbefehle wie **Add** (`git add`), **Commit File... / Commit Directory...**, **Annotate with Git Blame**, **Show Diff** und **Rollback...** fehlen im Explorer vollstaendig.
   - Wer z. B. einen neuen, untracked Ordner (wie `site/`) im Project Explorer rechtsklickt, kann ihn weder per `Git > Add` stagen noch gezielt committen oder verwerfen.
2. **Inkonsistente Git-Untermenues in Tab & Editor (`packages/super-editor/src/editor-context-menus.helper.ts:333-375, 545-601`):**
   - Tab- und Editor-Menue definieren eigene, leicht abweichende Git-Eintraege (`Commit File...`, `Add to .gitignore`, `Show History`, `Compare with HEAD`, `Annotate with Git Blame`), ohne gemeinsamen Builder. Auch hier fehlen `Add`, `Rollback...` sowie die spaeteren Gruppen aus `032` und `033`.
3. **Ordner-Git-Status wird im Project Explorer nicht nach oben aggregiert (`packages/ide-workbench/src/project-explorer/project-explorer.service.ts:1290-1314`):**
   - `GitRepo::status()` (`crates/dc-git/src/repo/mod.rs:170-173`) nutzt `git status --porcelain=v2 --branch -uall -z`. Durch `-uall` liefert Git immer einzelne Dateipfade (z. B. `site/index.html`), niemals den uebergeordneten Ordner (`site/`).
   - `ProjectExplorerService.resolveGitStatus()` prueft nur exakte Treffer sowie Downward-Propagation fuer untracked Verzeichnisse. Dadurch erscheinen Ordner mit untracked oder geaenderten Dateien im Explorer als `clean`, und das Kontextmenue weiss nicht, ob `Add`, `Commit Directory...`, `Show Diff` oder `Rollback...` aktivierbar sind.
4. **Reale Bugs in bestehenden Git-Handlern & im Rust-Backend:**
   - **Blame-Bug (`apps/ide/src/app/workbench/services/workbench-git.service.ts:80-82` und `workbench-editor-actions.service.ts:703-706`):** `git.blame` und `gitAnnotateBlame` oeffnen das untere Git-Tool-Window (`openGitSection('commit', true)`), statt Inline-Git-Blame im Super-Editor sauber umzuschalten (`onShowInlineBlameChange(...)`).
   - **`Commit File...`-Stub (`workbench-editor-actions.service.ts:699-702`):** oeffnet nur den allgemeinen `commit`-Tab ohne Pfad-Vorauswahl/Filter.
   - **`Rollback`-Stub (`workbench-git.service.ts:70`):** `git.rollback` oeffnet nur den `commit`-Tab, es gibt keinen sicheren Rollback-Bestaetigungsdialog.
   - **Rust `rollback_file`-Luecken (`crates/dc-git/src/repo/staging_worktree.rs:5-34`):**
     - Bei einer neu gestageten Datei (`status == added`, noch nicht in `HEAD`) schlaegt `git checkout HEAD -- <path>` fehl.
     - Bei einem komplett untracked Verzeichnis loescht `rollback_file` sofort per `std::fs::remove_dir_all` ohne explizites Opt-in fuer untracked Dateien.
     - Es fehlt eine Batch-Methode `rollback_paths(paths, delete_untracked: bool)`.
   - **Rust `Show History` auf Ordnern (`crates/dc-git/src/repo/log_history.rs:67-76`):** `log_commits` haengt bei jedem `filter.path` pauschal `--follow` an. In Git funktioniert `--follow` nur fuer einzelne regulaere Dateien (nicht fuer Verzeichnisse oder `.`).
5. **Dateigroessen-Gate beachten (`scripts/file-size-allowlist.json`):**
   - `project-explorer.component.ts` hat bereits 1.872 Zeilen, `git-browser.component.ts` liegt bei 983 Zeilen (Grenze: 1.000 Zeilen!), `workbench-editor-actions.service.ts` bei 849 Zeilen und `workbench-git.service.ts` bei 737 Zeilen.
   - Neue Menue-Builder, Dialoge und Context-Action-Handler muessen in **eigene, modulare Dateien** ausgelagert werden, damit keine Datei das 1.000-Zeilen-Budget ueberschreitet.

---

## 2. Zielbild & Anforderungen

### A. Gemeinsamer, erweiterbarer Git-Kontextmenue-Builder (`packages/ui-kit` oder `packages/ide-workbench`)

Einen zentralen, rein funktionalen Builder erstellen (z. B. `packages/ui-kit/src/menus/git-context-menu.helper.ts`, re-exportiert ueber `@dev-commander/ui-kit`), der von **Project Explorer**, **Editor Tab** (`packages/super-editor`) und **Editor Canvas** genutzt wird, sodass Reihenfolge, Labels, Icons, Shortcuts, Trennlinien und Disabled-Regeln ueberall identisch sind und in `032` und `033` nahtlos erweitert werden koennen:

1. **Zielkontext-Modell (`GitContextMenuTarget`):**
   - `surface: 'explorer' | 'tab' | 'editor'`
   - `isGitRepo: boolean`
   - `isDir: boolean`
   - `isRepoRoot: boolean`
   - `isDotGitignore: boolean`
   - `fileName: string`
   - `relativePath: string` (leer oder `'.'` bei Repo-Root)
   - `gitStatus: 'clean' | 'modified' | 'added' | 'deleted' | 'renamed' | 'untracked' | 'ignored' | 'conflict'`
   - `hasStagedChanges: boolean`
   - `hasUnstagedChanges: boolean`
   - `hasUntrackedChanges: boolean`
   - `hasSelection: boolean` (nur Editor)
   - `showInlineBlame: boolean`
   - Erweiterungsfelder fuer `032`/`033` koennen optional vorbereitet werden (`stashCount?: number`, `hostingProvider?: 'github' | 'gitlab' | null`).
2. **Struktur & Eintraege in Prompt `031` (erste zwei Gruppen analog WebStorm-Vorlage):**
   - **Gruppe 1 (Staging & Commit):**
     - `Commit File...` (bei Datei) / `Commit Directory...` (bei Unterordner) / `Commit...` (bei Repo-Root)
       - Icon: `git-commit`
       - Deaktiviert, wenn `!isGitRepo` oder Ziel keine Aenderungen hat (`gitStatus === 'clean' || gitStatus === 'ignored'`).
     - `Add`
       - Icon: `plus`
       - Shortcut-Anzeige: plattformabhaengig aus Keymap (`Alt+Cmd+A` auf macOS, `Ctrl+Alt+A` auf Windows/Linux)
       - Aktiv, wenn `isGitRepo` und das Ziel unstaged oder untracked Aenderungen enthaelt (bei Datei: `untracked | modified | deleted | conflict | renamed`, sofern `hasUnstagedChanges || gitStatus === 'untracked'`; bei Ordner/Root: wenn mindestens eine Datei darunter untracked oder unstaged ist). Deaktiviert bei `clean`, `ignored` oder rein `added`/staged ohne unstaged Aenderungen.
     - `Add to .gitignore` (bzw. `Remove from .gitignore`, wenn `gitStatus === 'ignored'`)
       - Icon: `eye-off`
       - Deaktiviert bei `isRepoRoot` oder `isDotGitignore`.
       - Bestehende Test-IDs (`explorer.gitAddToGitignore`, `tab.git.addToGitignore`, `ed.git.addToGitignore`) kompatibel halten oder Tests sauber mitziehen.
   - **Gruppe 2 (Inspektion, Diff, Verlauf & Rollback; `separatorBefore: true`):**
     - `Annotate with Git Blame`
       - Icon: `user`, `checked: showInlineBlame` (in Editor/Tab)
       - Deaktiviert, wenn `!isGitRepo || isDir || gitStatus === 'untracked' || gitStatus === 'ignored'`.
     - `Show Diff`
       - Icon: `git-diff`
       - Shortcut-Anzeige: `Cmd+D` / `Ctrl+D` (nur im `explorer`-/`git`-Kontext, um Kollision mit `edit.duplicateLine` im Editor zu vermeiden!)
       - Deaktiviert, wenn `!isGitRepo` oder keine Aenderungen gegen `HEAD` vorliegen (bei Ordner: aktiv, sobald darunter mindestens eine tracked/geaenderte Datei existiert).
     - `Show History`
       - Icon: `history`
       - Aktiv fuer getrackte Dateien, Ordner und Repo-Root (deaktiviert bei `!isGitRepo || gitStatus === 'untracked' || gitStatus === 'ignored'`).
     - `Show History for Selection` (nur `surface === 'editor'`)
       - Icon: `history`, deaktiviert wenn `!hasSelection` oder Datei nicht getrackt.
     - `Rollback...`
       - Icon: `undo`
       - Shortcut-Anzeige: `Alt+Cmd+Z` / `Ctrl+Alt+Z`
       - Deaktiviert, wenn `!isGitRepo` oder Ziel keine lokalen Aenderungen hat (`gitStatus === 'clean' || gitStatus === 'ignored'`).
3. **Nicht-Git-Repositories sauber behandeln:**
   - Wenn das aktuelle Projekt kein Git-Repository ist (`!isGitRepo`), werden die Repo-abhaengigen Befehle ehrlich deaktiviert (mit sauberem Zustand, keine versteckten Fake-Daten). Optional kann `Initialize Git Repository...` oder ein Hinweis auf `Clone...` (ab `033`) angeboten werden.

### B. Ordner-Git-Status-Aggregation im Project Explorer (`packages/ide-workbench`)

1. **`ProjectExplorerService` (`packages/ide-workbench/src/project-explorer/project-explorer.service.ts`):**
   - `setGitStatuses(...)` bzw. ein eigenes Signal `workingTreeFiles` (`readonly WorkingTreeFile[]` oder strukturiertes Summary-Objekt aus `WorkbenchGitService`) vorhalten, sodass fuer jeden Pfad bekannt ist:
     - Aggregierter `GitFileStatus` fuer Dateien **und** Verzeichnisse (Prioritaet fuer Ordner: `conflict > modified > deleted > renamed > added > untracked > clean`; `ignored` wird nicht nach oben auf Elternordner propagiert).
     - Boolesche Kontextflags fuer einen Pfad/Ordner: `hasStagedChanges`, `hasUnstagedChanges`, `hasUntrackedChanges`, `affectedPaths: readonly string[]`.
   - Performance: O(N)-Vorindexierung beim `setGitStatuses`-Update in eine `Map<string, DirGitSummary>` ueber alle Vorfahren-Pfade (statt teurer O(N*M)-Schleifen in `resolveGitStatus` beim Scrollen).
   - Im Project Explorer erhalten Ordner mit geaenderten/untracked Kindern (wie `site/` in Bild 2) die entsprechende Token-Farbe (`--dc-git-*`) bzw. Status-Markierung.
   - Multi-Root-Kompatibilitaet: Status-Map pro Projekt-Root (oder ueber normalisierte absolute Pfade), damit angehaengte Zweitprojekte sich nicht gegenseitig ueberschreiben.

### C. Rust-Core & Tauri IPC (`crates/dc-git`, `apps/tauri-bridge`, `apps/ide/src-tauri`, `packages/tauri-adapters`)

Alle neuen Rust-Typen mit `#[derive(ts_rs::TS)]` versehen und `pnpm ipc:types:check` einhalten. Alle Tauri-Commands `async` + `tokio::task::spawn_blocking` + `require_trusted_workspace(&root)?`!

1. **Multi-Path / Directory Staging (`crates/dc-git/src/repo/staging_worktree.rs`):**
   - `GitRepo::stage_paths(&self, paths: &[String]) -> DcResult<usize>`:
     - Validiert jeden Pfad (`validate_path_arg`, keine NUL-Bytes, Confined-Path-Pruefung innerhalb `self.root`; `'.'` erlaubt fuer Repo-Root).
     - Fuehrt `git add -- <paths...>` aus (funktioniert fuer Dateien, Unterordner wie `site` und `.`).
     - Liefert Anzahl betroffener Eintraege oder sauberen Fehler.
   - `GitRepo::unstage_paths(&self, paths: &[String]) -> DcResult<()>`:
     - Unterstuetzt normalen HEAD (`git reset HEAD -- <paths...>`) sowie Unborn-HEAD (`git rm --cached -r -- <paths...>`).
2. **Sicheres `rollback_paths` (`crates/dc-git/src/repo/staging_worktree.rs`):**
   - Neuer Request/Result-Typ (`RollbackResult { reverted_files: Vec<String>, unstaged_files: Vec<String>, deleted_untracked: Vec<String> }`).
   - `GitRepo::rollback_paths(&self, paths: &[String], delete_untracked: bool) -> DcResult<RollbackResult>`:
     - Ermittelt fuer die angegebenen Pfade (Dateien, Verzeichnisse oder `.`) ueber `status()` die exakt betroffenen Dateien unterhalb dieser Pfade (Prefix-Match mit `/` fuer Ordner!).
     - Fuer **getrackte Dateien, die in `HEAD` existieren**: `git checkout HEAD -- <file>` (setzt Index + Working Tree sauber auf `HEAD` zurueck).
     - Fuer **neu gestagete Dateien (`added`, nicht in `HEAD`)**: `git rm --cached -- <file>` (oder `git reset HEAD -- <file>`). Wenn `delete_untracked == true`, danach sicheres Loeschen der Arbeitskopie via `resolve_confined_relative_path`.
     - Fuer **untracked Dateien**: werden **nur** geloescht, wenn `delete_untracked == true`! Standardmaessig (`false`) bleiben sie unangetastet. Niemals blind `remove_dir_all` auf einem gemischten Ordner ausfuehren; nach dem Loeschen einzelner untracked Dateien nur wirklich leere untracked Unterordner aufraeumen.
     - Bestehende `rollback_file(&self, path: &str)` kann auf die neue sichere Logik delegieren (bestehende Tests pruefen und erhalten).
3. **`Show History` fuer Ordner reparieren (`crates/dc-git/src/repo/log_history.rs`):**
   - In `log_commits` (`log_history.rs:67-76`): `--follow` **nur** setzen, wenn `path` auf eine einzelne Datei zeigt (pruefen via `self.root.join(path).is_dir()` bzw. `path == "."`; bei Verzeichnis oder `.` darf `--follow` NICHT uebergeben werden).
   - Unit-Test in `crates/dc-git/src/repo/tests.rs`: Commit in Unterordner `site/index.html`, dann `file_history("site", Some(20))` liefert den Commit erfolgreich zurueck.
4. **Tauri IPC & Adapter:**
   - Neue Commands in `apps/tauri-bridge/src/git.rs` und `apps/ide/src-tauri/src/git_commands.rs`, registriert in `apps/ide/src-tauri/src/lib.rs`, `apps/ide/src-tauri/src/command_manifest.rs` und `apps/git-browser-app/src-tauri/src/main.rs` (inkl. Remote-Routing analog `git_push`/`git_pull`, falls Remote-Session aktiv):
     - `git_stage_paths(repo_path: String, paths: Vec<String>) -> DcResult<usize>`
     - `git_unstage_paths(repo_path: String, paths: Vec<String>) -> DcResult<()>`
     - `git_rollback_paths(repo_path: String, paths: Vec<String>, delete_untracked: bool) -> DcResult<RollbackResult>`
   - Typen & Methoden in `GitBackendApi` (`packages/git-browser/src/git-backend.api.ts`), `TauriGitBackend` (`packages/tauri-adapters/src/git.ts`) und `InMemoryGitBackend` (`packages/git-browser/src/git-backend.in-memory.ts`).

### D. Frontend-Flows, Rollback-Dialog & Git-Browser-Integration

1. **Neuer `GitRollbackDialogComponent` (`packages/git-browser/src/git-rollback-dialog.component.ts`):**
   - Wiederverwendbarer Modal-Dialog (`<dc-modal-dialog>`) im Islands-Stil (nur `--dc-*` Tokens, WCAG AA, Focus-Trap, `Escape` schliesst, `data-autofocus` auf sicherem Default-Button).
   - Zeigt:
     - Titel (`Rollback Changes` / deutsch: `Änderungen verwerfen`), Scope-Hinweis (Datei, Ordnername oder gesamtes Repository).
     - Liste aller betroffenen Dateien (mit Status-Badge `M`/`A`/`D`/`?` und Checkbox, standardmaessig alle getrackten Aenderungen angehakt; Select All / Select None).
     - Explizite Checkbox **"Delete local copies of untracked files"** (standardmaessig **aus**!, mit rotem Warnhinweis wenn aktiviert).
     - Buttons: `Cancel` und `Rollback` (Danger-Style, deaktiviert wenn 0 Dateien ausgewaehlt).
   - Nach Bestaetigung:
     - Ruft `gitBackend.rollbackPaths(repoRoot, selectedPaths, deleteUntracked)` auf.
     - Synchronisiert alle betroffenen geoeffneten Editor-Tabs sofort von Platte (`projFiles.syncOpenFilesWithDisk(...)`).
     - Aktualisiert Explorer-Git-Status, Editor-Gutter-Hunks/Blame und Git-Browser, zeigt Zusammenfassungs-Toast.
2. **Pfad-fokussiertes `Commit File...` / `Commit Directory...`:**
   - `GitBrowserHandle` (`apps/ide/src/app/workbench/workbench.handles.ts`) erweitern um `openCommitForPath(relativePath: string, isDir: boolean): void`.
   - Im `GitStagingViewComponent` / `GitBrowserComponent` (ueber eigenen Service/State, ohne `git-browser.component.ts` ueber 1.000 Zeilen zu treiben!):
     - Wechselt in den `commit`-Tab, setzt einen sichtbaren Scope-Filter-Chip (z. B. `Scope: site/` mit `x` zum Aufheben), waehlt bei einer Datei direkt diese Datei in der Diff-Vorschau aus und fokussiert das Commit-Message-Feld.
3. **Echtes `Add` (`git.add`) aus Explorer, Tab, Editor & Command Palette:**
   - Neuer Service `apps/ide/src/app/workbench/services/workbench-git-context-actions.service.ts` (haelt `workbench-git.service.ts` und `workbench-editor-actions.service.ts` schlank!).
   - Fuehrt `stagePaths(root, [relPath || '.'])` aus, ruft `refreshGitStatusesOnly(root)` + `refreshActiveEditorVcsOverlays(...)` + Git-Browser-Refresh auf, zeigt klaren Toast (z. B. `Added site/ to Git staging`).
4. **Repariertes `Annotate with Git Blame`:**
   - In Editor & Tab: schaltet `showInlineBlame` direkt im Super-Editor um (`onShowInlineBlameChange(!current)`) und laedt `blameFile` fuer die aktive Datei.
   - Im Project Explorer (Datei): oeffnet die Datei im Editor (falls noch nicht aktiv) und aktiviert Inline-Git-Blame.
5. **`Show Diff` fuer Dateien & Ordner:**
   - Datei: oeffnet Side-by-Side Diff (`compareFileWithHead(path)`), mit editierbarer lokaler Seite.
   - Ordner / Repo-Root: oeffnet den Git-Changes-Diff-Bereich vorgefiltert auf diesen Ordner und selektiert automatisch die erste geaenderte Datei fuer sofortige Diff-Ansicht.
6. **ActionCatalog, Keymap & i18n (EN + DE):**
   - `packages/ui-kit/src/actions/action-catalog.service.ts`:
     - Neue Actions: `git.add` (`Alt+Cmd+A` / `Ctrl+Alt+A`), `git.showDiff` (`when: 'explorer'`, `Cmd+D` / `Ctrl+D` - Kollisionspruefung gegen `edit.duplicateLine` zwingend gruen!).
     - Shortcut fuer `git.rollback`: `Alt+Cmd+Z` / `Ctrl+Alt+Z` (Kollisionsfreiheit in allen 3 Presets pruefen!).
   - `packages/ui-kit/src/i18n/catalogs/en-actions.ts`, `de-actions.ts`, `en-workbench.ts`, `de-workbench.ts`:
     - Alle neuen Menue-, Dialog- und Action-Labels auf Englisch **und** Deutsch (mit echten deutschen Umlauten `ä`, `ö`, `ü`, `ß` gemaess `AGENTS.md` 3.7!).
     - Kein hartkodierter UI-Text in neuen Templates (`pnpm i18n:check` muss gruen sein).

---

## 3. Verifikation & Abnahmekriterien

- [ ] **Design-Notiz:** `prompts/031-git-context-menu-core-add-commit-rollback-and-dir-status.design.md` vor Code-Aenderungen angelegt.
- [ ] **Rust Unit-Tests (`crates/dc-git`):**
  - `stage_paths` fuer einzelne Datei, Unterordner (`site/`) mit mehreren Dateien und Repo-Root (`.`).
  - `unstage_paths` bei normalem HEAD und Unborn-HEAD.
  - `rollback_paths` fuer (a) modifizierte getrackte Datei, (b) neu gestagete Datei ohne HEAD-Eintrag, (c) gemischten Ordner mit `delete_untracked = false` (untracked bleibt erhalten!) vs. `delete_untracked = true` (untracked wird sicher geloescht), (d) Path-Traversal-Abwehr (`../outside`).
  - `file_history` fuer Unterordner (`site`) liefert Commits ohne `--follow`-Fehler.
- [ ] **Frontend Vitest-Tests:**
  - Gemeinsamer `buildGitContextMenuItems`-Builder: exakte Reihenfolge, dynamische Labels (`Commit File...` vs. `Commit Directory...` vs. `Commit...`), korrekte Disabled-Zustaende fuer `untracked`, `modified`, `added`, `clean`, `ignored`, `isDir`, `isRepoRoot`, `!isGitRepo`.
  - `ProjectExplorerService`: Ordner-Status-Aggregation (z. B. `site/index.html` untracked -> Ordner `site` hat `gitStatus === 'untracked'`; gemischt `modified` + `untracked` -> `modified`).
  - `GitRollbackDialogComponent`: Checkbox-Steuerung, Default `deleteUntracked === false`, Focus/Escape, Aufruf von `rollbackPaths` und Buffer-Disk-Sync.
  - Integrationstest in `apps/ide`: Rechtsklick auf untracked Ordner -> `Git > Add` ruft `stagePaths`, aktualisiert Status, Toast erscheint; `Annotate with Git Blame` schaltet Inline-Blame im Editor um (nicht nur Bottom-Panel).
  - Keymap-Konflikt-Test: 0 Default-Shortcut-Konflikte in `webstorm-macos`, `webstorm-win-linux` und `vscode`.
- [ ] **Real-Tauri-Desktop-Nachweis:**
  - Im echten Desktop-Build (`pnpm tauri:dev` bzw. Desktop-E2E) in einem echten Git-Temp-Repo mit neuem Ordner `site/index.html`:
    1. Ordner `site` zeigt Untracked-Status im Explorer.
    2. Rechtsklick `site` -> `Git > Add` fuehrt echtes `git add` aus (`git status` bestaetigt `A  site/index.html`).
    3. Datei aendern -> `Git > Show Diff` zeigt echten HEAD-vs-Local-Diff.
    4. `Git > Rollback...` oeffnet Bestaetigungsdialog und setzt Datei auf Platte + im offenen Editor zurueck.
    5. `Git > Show History` auf Ordner zeigt echte Commits.
- [ ] **Qualitaets-Gate:** `pnpm check` komplett gruen (inkl. `boundaries:check`, `ipc:check`, `ipc:types:check`, `icons:check`, `i18n:check`, Format, Lint, Vitest, Build, `cargo fmt`, `cargo clippy -D warnings`, `cargo test`, `perf:gate`).
- [ ] **Abschluss:** `docs/architecture.md` und `prompts/README.md` aktualisiert; nach Abnahme Prompt + Design-Notiz nach `prompts/done/` verschoben.
