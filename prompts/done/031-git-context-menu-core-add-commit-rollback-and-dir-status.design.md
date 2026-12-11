# Design-Dokument: Prompt 031 - Git-Kontextmenue Teil 1 (Kernaktionen & Ordner-Git-Status)

> **Prompt:** `prompts/031-git-context-menu-core-add-commit-rollback-and-dir-status.md`
> **Abhaengigkeiten:** `009` - `030` liegen samt `.design.md` in `prompts/done/` (geprueft am 2026-12-11).
> **Basis:** `pnpm check` auf `main` (`4760559`) vor der ersten Aenderung gruen (Exit 0).
> **Status:** Design erstellt vor allen Code-Aenderungen.

---

## 1. Ist-Zustand: Verifikation von Abschnitt 1 des Prompts

| # | Befund im Prompt | Ergebnis der Pruefung im Code |
|---|---|---|
| 1 | Explorer-`Git >` hat nur 3 Eintraege | Bestaetigt: `project-explorer.component.ts:1461-1502` (`explorer.gitAddToGitignore`, `explorer.gitHistory`, `explorer.gitCompareHead`). |
| 2 | Tab-/Editor-Menue ohne gemeinsamen Builder | Bestaetigt: `editor-context-menus.helper.ts:333-375` (Tab) und `:545-601` (Editor), jeweils eigene Listen. |
| 3 | Ordner-Status wird nicht aggregiert | Bestaetigt: `GitRepo::status()` nutzt `-uall`; `resolveGitStatus` (`project-explorer.service.ts:1286-1314`) kennt nur exakte Treffer plus eine O(N)-Schleife je sichtbarer Zeile fuer untracked-Verzeichnisse. |
| 4a | Blame oeffnet das Bottom-Panel | Bestaetigt: `workbench-git.service.ts:80-82`, `workbench-editor-actions.service.ts:703-706`. Der Editor schaltet `showInlineBlame` bereits selbst um (`editor-menus-tabs.service.ts:87`, `:352`); der Fehler ist ausschliesslich der zusaetzliche `openGitSection('commit', true)`. |
| 4b | `Commit File...` ohne Pfad | Bestaetigt (`workbench-editor-actions.service.ts:699-702`). |
| 4c | `git.rollback` ist ein Stub | Bestaetigt (`workbench-git.service.ts:70`). |
| 4d | `rollback_file`-Luecken | Bestaetigt (`staging_worktree.rs:5-34`): `checkout HEAD --` fuer neu gestagete Dateien, `remove_dir_all` fuer untracked Verzeichnisse. |
| 4e | `--follow` auf Ordnern | Bestaetigt (`log_history.rs:67-76`). |
| 5 | Dateigroessen | Bestaetigt, zusaetzlich enger als im Prompt: siehe Abweichungen. |

### Abweichungen und Ergaenzungen gegenueber dem Prompt

- **A1 - Action-Kontext heisst `projectTree`, nicht `explorer`.** `ActionContext` (`action-catalog.models.ts`) kennt `'global' | 'editor' | 'projectTree' | 'git' | 'terminal' | 'diff'`. `git.showDiff` bekommt deshalb `when: 'projectTree'`. Die Kollisionsregel (`keyboard-dispatcher.service.ts:286`) meldet nur gleiche Kontexte oder `global`, damit kollidiert `Cmd+D` nicht mit `edit.duplicateLine` (`editor`).
- **A2 - Weitere Dateien am Cap.** `apps/tauri-bridge/src/git.rs` 1.401/1.402, `action-catalog.service.ts` 1.643/1.650, `project-explorer.service.ts` 1.376/1.377, `project-explorer.component.ts` 1.872/1.875, `git-backend.in-memory.ts` 964/1.000. Folge: neue Bridge-Commands in `apps/tauri-bridge/src/git_paths.rs`; die Git-Actions wandern aus dem Katalog in `packages/ui-kit/src/actions/git-actions.ts`; Aggregation in eigener Datei; die Explorer-Komponente wird durch den Builder kleiner. Kein Cap wird angehoben.
- **A3 - `check-i18n.mjs` liest `action.<id>` nur aus `action-catalog.service.ts`.** Durch A2 muss das Skript zusaetzlich `git-actions.ts` lesen. Das erweitert die Pruefung auf die neue Quelldatei und lockert sie nicht.
- **A4 - Es gibt bereits `gitFileStatuses` am Super-Editor** (Tab-Farben). Fuer das Menue reicht das nicht (keine staged/unstaged-Flags, kein `isGitRepo`), deshalb ein zusaetzlicher Resolver-Input (E7).
- **A5 - Remote-Server kennt `git.stage`/`git.unstage` (Pfadliste, je Pfad `stage_file`), aber kein Rollback.** Siehe E6.
- **A6 - `Compare with HEAD` wird durch `Show Diff` ersetzt** (gleiche Funktion `compareFileWithHead`, WebStorm-Bezeichnung laut Prompt). Die IDs `*.compareHead` entfallen, betroffene Tests werden mitgezogen (Begruendung: der Eintrag heisst im Zielbild anders; `Compare with Revision...` folgt in `032`).
- **A7 - Der `--follow`-Fehler auf Ordnern ist mit Git 2.51.2 nicht reproduzierbar.** `git log --follow -- site` und `-- .` liefern dort dieselben Commits wie ohne `--follow`, auch wenn eine Datei in den Ordner hineinverschoben wurde; der im Prompt verlangte Test `file_history("site", Some(20))` war deshalb schon vor der Aenderung gruen. Die Aenderung erfolgt trotzdem wie verlangt (Git dokumentiert `--follow` nur fuer eine einzelne Datei). Belegt wird sie durch den Test `follow_is_only_requested_for_single_files`, der vor der Aenderung fehlschlug; `file_history_for_directory_returns_commits` ist ein Regressionstest.
- **A8 - Initial-Bundle-Budget war schon vor `031` fast ausgeschoepft.** Der Basis-Build (`4760559`) liegt bei 1.491.309 Bytes Initial-Total: 11,31 kB ueber der Warnschwelle (`1.48MB`) und nur 8,69 kB unter der Fehlerschwelle (`1.5MB`); die Angabe "0 Budget-Warnungen" in `docs/architecture.md` 11.3 stimmt damit nicht mehr. Die erste Fassung von `031` lag 39,72 kB ueber der Fehlerschwelle. Ursachen und Massnahmen: (1) ein Wert-Import aus `@dev-commander/git-browser/backend` zog den In-Memory-Fake samt Fixtures (ca. 42 kB) ins Start-Bundle - entfernt; (2) die Action-Handler liegen in `workbench-git-context-actions.ops.ts` und werden per `import()` beim ersten Gebrauch geladen, eager bleibt nur eine duenne Fassade (E9). Ergebnis nach den Review-Nachbesserungen (Abschnitt 4): 1.499.760 Bytes, also 0,24 kB unter der Fehlerschwelle, Warnung 19,76 kB. Das Budget wurde nicht angehoben. Der verbleibende Spielraum ist fuer `032`/`033` zu klein und muss vorher geschaffen werden (siehe Abschlussbericht).
- **A9 - Angepasste Bestandstests.** `git-and-local-history.spec.ts` und `webstorm-parity-features.spec.ts` pruefen das Git-Untermenue jetzt ueber `buildEditorGitSubmenu` (neue Reihenfolge und Labels nach A6; die frueheren `onGit*`-Callbacks gibt es nicht mehr). In `git-and-local-history.spec.ts` wartet der Test nach der Tab-Aktion `gitShowHistorySelection` auf `gitActions.idle()`, weil der Handler lazy geladen wird (A8); die Erwartung selbst ist unveraendert. Kein Test wurde uebersprungen oder gelockert.

---

## 2. Entscheidungen

### E1 - Gemeinsamer Builder in `@dev-commander/ui-kit`

Datei `packages/ui-kit/src/menus/git-context-menu.helper.ts`, re-exportiert ueber `packages/ui-kit/src/index.ts`. Rein funktional, kein Angular-DI:

```ts
export type GitMenuFileStatus =
  'clean' | 'modified' | 'added' | 'deleted' | 'renamed' | 'untracked' | 'ignored' | 'conflict';
export type GitContextMenuSurface = 'explorer' | 'tab' | 'editor';
export interface GitContextMenuTarget { /* Felder exakt wie im Prompt 2.A.1 */ }
export type GitContextMenuCommand =
  | 'commit' | 'add' | 'addToGitignore' | 'removeFromGitignore'
  | 'blame' | 'showDiff' | 'showHistory' | 'showHistorySelection' | 'rollback';
export interface GitContextMenuOptions {
  readonly t: (key: string) => string;
  readonly run: (command: GitContextMenuCommand) => void;
  readonly shortcuts?: { readonly add?: string; readonly showDiff?: string; readonly rollback?: string };
}
export function buildGitContextMenuItems(target, options): ContextMenuItem[];
export function buildGitContextSubmenu(target, options): ContextMenuItem; // { id, label: 'Git', icon: 'git-branch', children }
export function gitMenuShortcuts(resolved: ReadonlyMap<string, string>): GitContextMenuOptions['shortcuts'];
```

Labels kommen ueber `t` aus den Katalogen (`git.menu.*` in `en-workbench.ts` / `de-workbench.ts`); die Aufrufer reichen `I18nService.t` durch.

**IDs** (bestehende Test-IDs bleiben, wo der Eintrag bleibt):

| Eintrag | explorer | tab | editor |
|---|---|---|---|
| Untermenue | `explorer.git` | `tab.git` | `ed.git` |
| Commit | `explorer.gitCommit` | `tab.git.commit` | `ed.git.commit` |
| Add | `explorer.gitAdd` | `tab.git.add` | `ed.git.add` |
| .gitignore | `explorer.gitAddToGitignore` | `tab.git.addToGitignore` | `ed.git.addToGitignore` |
| Blame | `explorer.gitBlame` | `tab.git.blame` | `ed.git.blame` |
| Show Diff | `explorer.gitShowDiff` | `tab.git.showDiff` | `ed.git.showDiff` |
| Show History | `explorer.gitHistory` | `tab.git.history` | `ed.git.showHistory` |
| History for Selection | - | - | `ed.git.showHistorySelection` |
| Rollback | `explorer.gitRollback` | `tab.git.rollback` | `ed.git.rollback` |

**Regeln** (`hasChanges := isGitRepo && gitStatus != clean && gitStatus != ignored`):

| Eintrag | Aktiv, wenn |
|---|---|
| Commit (`Commit...` bei Root, `Commit Directory...` bei Ordner, sonst `Commit File...`) | `hasChanges` |
| Add | `hasChanges && (hasUnstagedChanges \|\| hasUntrackedChanges \|\| gitStatus == untracked)` |
| Add to / Remove from .gitignore (`Remove` bei `ignored`) | `!isRepoRoot && !isDotGitignore` |
| Annotate with Git Blame (`checked` nur tab/editor) | `isGitRepo && !isDir && gitStatus not in (untracked, ignored)` |
| Show Diff (Shortcut nur `explorer`) | `hasChanges` |
| Show History | `isGitRepo && gitStatus not in (untracked, ignored)` |
| Show History for Selection (nur `editor`) | wie Show History und `hasSelection` |
| Rollback... | `hasChanges` |

`Add to .gitignore` haengt bewusst nicht an `isGitRepo`: eine `.gitignore` laesst sich vor `git init` vorbereiten, das ist das bestehende Verhalten samt Tests. Gruppe 2 beginnt mit `separatorBefore: true` auf dem Blame-Eintrag. `Initialize Git Repository...` (im Prompt optional) kommt nicht in `031`.

### E2 - `isGitRepo`

`ProjectExplorerService` haelt je Projekt-Root den zuletzt gelieferten Working Tree. `isGitRepo(root)` ist genau dann wahr, wenn fuer den Root ein Status geliefert wurde. `WorkbenchGitService.refreshGitStatusesOnly` loescht den Eintrag, wenn `git status` mit `not a git repository` scheitert; andere (transiente) Fehler lassen den Stand wie bisher stehen. Vor dem ersten Status gilt ein Root als nicht bekannt und die Repo-Befehle sind deaktiviert.

### E3 - Ordner-Aggregation (`packages/ide-workbench/src/project-explorer/project-explorer-git-index.ts`)

```ts
export interface GitWorkingTreeEntry { path: string; status: GitFileStatus | 'conflicted'; staged: boolean; unstaged: boolean }
export interface GitPathSummary { status: GitFileStatus; hasStagedChanges: boolean; hasUnstagedChanges: boolean; hasUntrackedChanges: boolean }
export interface GitPathContext extends GitPathSummary { isGitRepo: boolean; isRepoRoot: boolean; relativePath: string; affectedPaths: readonly string[] }
export class GitStatusIndex {
  static fromEntries(entries: readonly GitWorkingTreeEntry[]): GitStatusIndex;   // Schluessel: normalisierter Pfad
  static fromStatusMap(map: ReadonlyMap<string, GitFileStatus>): GitStatusIndex; // Altpfad `setGitStatuses`
  summary(path: string): GitPathSummary | null;      // Datei exakt oder Ordner aggregiert, '' = Wurzel
  hasUntrackedAncestor(path: string): boolean;       // Abwaertsvererbung fuer `new-dir/`
  affectedPaths(path: string): readonly string[];    // erst beim Oeffnen des Menues, O(N)
}
```

- Aufbau in einem Durchlauf: je Eintrag werden alle Vorfahren bis zur Wurzel aktualisiert (O(N * Tiefe)). Ordner-Prioritaet `conflict > modified > deleted > renamed > added > untracked`; `ignored` wird nicht nach oben gereicht.
- `resolveGitStatus` schlaegt nur noch nach (O(Tiefe) je Zeile): exakter Eintrag, sonst Ordner-Aggregat, sonst untracked-Vorfahre, sonst `ignored`/`clean` wie bisher.
- Multi-Root: `setWorkingTreeFiles(root, files)` legt einen Index je normalisiertem Root ab, Nachschlagen ueber den Projekt-Root der Zeile. `setGitStatuses(map)` bleibt fuer Tab-Farben und Alt-Aufrufer bestehen; der daraus gebaute Index dient als Rueckfall.
- `gitContextFor(path, projectRoot?)` liefert `GitPathContext` fuer Menue und Actions.
- Staged/unstaged aus dem Altpfad `setGitStatuses` sind nicht bekannt; dort gilt `untracked -> unstaged`, `added -> staged`, sonst `unstaged`.

### E4 - Rust-Kern (`crates/dc-git/src/repo/path_ops.rs`, neu)

- `normalize_pathspecs(paths) -> DcResult<Vec<String>>`: trimmt, `\` -> `/`, entfernt `./` und abschliessende `/`; lehnt leere Liste, leere Eintraege, NUL, absolute Pfade, Laufwerks-Praefixe, `..`-Komponenten und fuehrendes `:` (Pathspec-Magic) mit `DcErrorCode::InvalidPath` ab. `.` bleibt als Repo-Wurzel erlaubt. Die Pruefung laeuft vor jedem Git-Aufruf und vor jedem Dateizugriff.
- `stage_paths(&self, paths: &[String]) -> DcResult<usize>`: zaehlt vorab ueber `status()` die Dateien unter den Pfaden mit `unstaged == true`, fuehrt `git add -- <paths>` aus und liefert die Zahl.
- `unstage_paths(&self, paths: &[String]) -> DcResult<()>`: `git reset -q HEAD -- <paths>`, bei Unborn-HEAD `git rm --cached -r -q -- <paths>`.
- `RollbackResult { reverted_files, unstaged_files, deleted_untracked }` (`models.rs`, `ts_rs::TS`, camelCase).
- `rollback_paths(&self, paths: &[String], delete_untracked: bool) -> DcResult<RollbackResult>`:
  1. Pfade normalisieren, `status()` lesen, betroffene Dateien per Praefix-Match mit `/` bestimmen.
  2. HEAD-Menge der Pfade ueber `git ls-tree -r --name-only -z HEAD -- <paths>` (leer bei Unborn-HEAD).
  3. In HEAD vorhanden (auch der alte Pfad einer Umbenennung): `git checkout HEAD -- <files>` in Bloecken -> `reverted_files`.
  4. Im Index, nicht in HEAD (neu gestaged, Rename-Ziel, Unborn-HEAD): `git rm --cached -f -q -- <file>` -> `unstaged_files`; die Arbeitskopie wird nur bei `delete_untracked` geloescht.
  5. Untracked: nur bei `delete_untracked` loeschen -> `deleted_untracked`.
  6. Loeschen: Elternverzeichnis ueber `resolve_confined_relative_path` aufloesen, dann `remove_file` auf dem Blatt (folgt keinem Symlink), Verzeichnisse werden nie rekursiv entfernt. Danach leere Elternordner mit `remove_dir` aufraeumen, bis einer nicht leer ist oder die Wurzel erreicht ist.
- `rollback_file(path)` delegiert: reine untracked Datei -> wie bisher loeschen (`delete_untracked = true`), sonst `rollback_paths(.., false)`. Neu gestagete Dateien werden damit unstaged statt mit einem Git-Fehler abzubrechen; ein untracked Verzeichnis wird dateiweise statt per `remove_dir_all` entfernt.
- `log_commits`: `--follow` nur, wenn der Pfad weder `.` noch ein Verzeichnis ist (`self.root.join(path).is_dir()`).

### E5 - IPC-Vertraege

| Command | Argumente | Rueckgabe | Trust |
|---|---|---|---|
| `git_stage_paths` | `repoPath: string`, `paths: string[]` | `number` | `require_trusted_workspace` |
| `git_unstage_paths` | `repoPath: string`, `paths: string[]` | `void` | `require_trusted_workspace` |
| `git_rollback_paths` | `repoPath: string`, `paths: string[]`, `deleteUntracked: boolean` | `RollbackResult` | `require_trusted_workspace` |

Alle drei `async` + `spawn_blocking`. Verdrahtung: `apps/tauri-bridge/src/git_paths.rs` (Standalone), `apps/ide/src-tauri/src/git_commands.rs` (IDE), `lib.rs`, beide `command_manifest.rs`, beide Permission-Sets, `apps/git-browser-app/src-tauri/src/main.rs`, `DANGEROUS_COMMANDS` in `scripts/check-ipc-wiring.mjs`, `RollbackResult` in `examples/export_ipc_types.rs`, danach `pnpm ipc:types:generate`.

Frontend (`GitBackendApi`, optional wie die uebrigen neueren Methoden):

```ts
export interface GitRollbackResult { revertedFiles: readonly string[]; unstagedFiles: readonly string[]; deletedUntracked: readonly string[] }
stagePaths?(repoPath: string, paths: readonly string[]): Promise<number>;
unstagePaths?(repoPath: string, paths: readonly string[]): Promise<void>;
rollbackPaths?(repoPath: string, paths: readonly string[], deleteUntracked: boolean): Promise<GitRollbackResult>;
```

Implementiert in `TauriGitBackend` und `InMemoryGitBackend`. Fehlt `rollbackPaths` in einem Backend, meldet die IDE einen Fehler statt etwas vorzutaeuschen.

### E6 - Remote-Routing

Mit aktiver Remote-Session gehen `git_stage_paths` / `git_unstage_paths` an die vorhandenen Methoden `git.stage` / `git.unstage`; deren Handler rufen kuenftig `stage_paths` / `unstage_paths` (Ordner und `.` funktionieren, Antwort um `count` ergaenzt). `git_rollback_paths` geht an die neue Methode `git.rollback_paths` in `crates/dc-remote-server/src/handlers_dev_tools.rs` (mit `require_trusted`). `dc-remote-server` steht nicht in der Bereichsliste des Prompts, ist aber fuer "Remote-Routing analog `git_push`" noetig.

### E7 - Super-Editor

- Neuer Input `gitContextResolver = input<EditorGitContextResolver | null>(null)` mit `(path: string | null) => EditorGitContext | null`; `EditorGitContext` enthaelt `isGitRepo`, `isRepoRoot`, `relativePath`, `gitStatus` und die drei Flags.
- Tab- und Editor-Menue bauen ihr `Git >` ueber `buildGitContextSubmenu`. Ohne Resolver (Standalone-Super-Editor) gilt `isGitRepo = false`: die Repo-Befehle sind deaktiviert statt wirkungslos anklickbar.
- `EditorTabActionKind`: neu `gitAdd`, `gitShowDiff`, `gitRollback`; `gitCompareWithHead` entfaellt (A6).
- Blame: der Editor schaltet `showInlineBlame` wie bisher selbst um (`showInlineBlameChange` -> `onShowInlineBlameChange` laedt `blameFile`). Der IDE-Handler oeffnet das Bottom-Panel nicht mehr.

### E8 - Git-Browser: Scope und Rollback-Dialog

- `GitBrowserScopeService` (`packages/git-browser/src/git-browser-scope.service.ts`, von `GitBrowserComponent` bereitgestellt): `scope = signal<{ path: string; isDir: boolean } | null>`, `visibleFiles`, `outsideStagedCount`, `openForPath(path, isDir, focus: 'message' | 'diff')`, `clear()`, `stageScope()`, `unstageScope()`.
- `GitBrowserComponent` bekommt nur Delegates: `openCommitForPath(path, isDir)`, `openChangesForPath(path, isDir)`, `reloadStatus()`.
- `GitStagingViewComponent` zeigt die gefilterte Liste und einen Chip `Scope: site/` mit `x`. Bei aktivem Scope wirken `Stage All` / `Unstage All` nur auf den Scope (`stagePaths` / `unstagePaths`). Da `git commit` den gesamten Index committet, zeigt der Chip einen Hinweis, wenn ausserhalb des Scopes Dateien gestaged sind. Ein pfadbeschraenkter Commit ist nicht Teil von `031`.
- `openForPath`: Tab `commit`, Status neu laden, Scope setzen (Root -> kein Filter), bei Datei diese in der Diff-Vorschau waehlen, bei Ordner mit `focus = 'diff'` die erste Datei; bei `focus = 'message'` das Commit-Feld fokussieren.
- `GitRollbackDialogComponent` (`packages/git-browser/src/git-rollback-dialog.component.ts`): Inputs `open`, `repoPath`, `scopeKind: 'file' | 'directory' | 'repository'`, `scopeLabel`, `files: readonly WorkingTreeFile[]`; Outputs `rolledBack: { result, paths, deleteUntracked }`, `closed`.
  - Getrackte Aenderungen sind vorausgewaehlt. Untracked Dateien sind erst waehlbar, wenn `Delete local copies of untracked files` aktiv ist (Default aus, dann rote Warnung). `Select All` / `Select None`. `Rollback` (Danger) ist bei 0 ausgewaehlten Dateien deaktiviert. `data-autofocus` liegt auf `Cancel`.
  - Der Dialog ruft `rollbackPaths(repoPath, selectedPaths, deleteUntracked)` mit den ausgewaehlten Dateipfaden (nicht mit dem Ordner) und meldet Fehler im Dialog. Editor-Sync, Status, Overlays und Toast uebernimmt der Host ueber `rolledBack`, weil `git-browser` nicht von `ide-workbench` abhaengen darf.
  - Texte ueber `dcT` (`git.rollback.*`), Datei in `ENFORCED_TEMPLATES` von `check-i18n.mjs`.

### E9 - IDE-Verdrahtung (`apps/ide`)

Neuer Service `workbench-git-context-actions.service.ts` (duenne, eager geladene Fassade: Actions registrieren, Explorer-/Tab-Ereignisse erkennen, `rollbackRequest`-Signal, Resolver fuer E7) plus `workbench-git-context-actions.ops.ts` (`GitContextActionOps`, per `import()` beim ersten Gebrauch geladen, siehe A8). `idle()` liefert ein Promise auf den Abschluss aller gestarteten Aktionen.

- `registerActions`: `git.add`, `git.showDiff`, `git.rollback`, `git.blame` (die beiden Stubs verlassen `workbench-git.service.ts`). `Add`, `Commit` und `Rollback` setzen ein bekanntes Git-Repository voraus (sonst Info-Toast, kein Backend-Aufruf); `Show Diff`, `Show History` und Blame laufen auch ohne bekannten Status und ueberlassen die Antwort dem Backend. Ziel einer Action ohne Menue: selektierte Explorer-Zeile, wenn der Tastaturkontext `projectTree` ist, sonst die aktive Datei.
- `addPath`, `commitPath`, `showDiff`, `showHistory`, `toggleBlameFor`, `requestRollback`, `onRollbackCompleted`, `editorGitContext` (Resolver fuer E7).
- `addPath`: `stagePaths(root, [rel || '.'])`, danach `refreshGitStatusesOnly`, `refreshActiveEditorVcsOverlays`, Git-Browser `reloadStatus`, Toast `Added site/ to Git staging`.
- `requestRollback` setzt `rollbackRequest` (Signal) mit den betroffenen Dateien aus dem frischen `getStatus`; `WorkbenchModalsHostComponent` rendert den Dialog per `@defer`.
- `onRollbackCompleted`: `syncOpenFilesWithDisk` fuer alle betroffenen absoluten Pfade, Status, Overlays, Git-Browser, Zusammenfassungs-Toast.
- Explorer: neue `ProjectExplorerActionKind`-Werte `gitAdd`, `gitCommit`, `gitBlame`, `gitShowDiff`, `gitRollback`, `gitRemoveFromGitignore`; `gitCompareWithHead` entfaellt.
- Keymap: `git.add` `Alt+Cmd+A` / `Ctrl+Alt+A`, `git.showDiff` (`projectTree`) `Cmd+D` / `Ctrl+D`, `git.rollback` `Alt+Cmd+Z` / `Ctrl+Alt+Z`; `vscode` jeweils leer.

---

## 3. Testplan

| Ebene | Datei | Inhalt |
|---|---|---|
| Rust | `crates/dc-git/src/repo/tests.rs` | `stage_paths` (Datei, `site/`, `.`), `unstage_paths` (HEAD, Unborn-HEAD), `rollback_paths` (a-d aus dem Prompt, dazu Rename, Symlink-Blatt, leere Ordner), `file_history("site")`, `rollback_file`-Altverhalten |
| Rust | `crates/dc-remote-server` | `git.stage` mit Ordner, `git.rollback_paths` |
| Vitest | `apps/ide/src/app/git-context-menu-builder.spec.ts` | Reihenfolge, Labels, Disabled-Matrix, Shortcuts je Surface, Uebersetzer |
| Vitest | `apps/ide/src/app/git-dir-status-aggregation.spec.ts` | Index und `ProjectExplorerService` (Aggregation, Prioritaet, Multi-Root, `gitContextFor`) |
| Vitest | `apps/ide/src/app/git-rollback-dialog.spec.ts` | Checkboxen, Default `deleteUntracked === false`, Fokus/Escape, `rollbackPaths`, Fehlerpfad |
| Vitest | `apps/ide/src/app/git-commit-scope.spec.ts` | Scope-Filter, Chip, Fokus, Datei-/Ordner-/Root-Scope, scoped Stage/Unstage All, Hinweis auf gestagete Dateien ausserhalb |
| Vitest | `apps/ide/src/app/git-context-actions.spec.ts` | `Git > Add` am untracked Ordner (stagePaths, Status, Toast), Blame schaltet Inline-Blame ohne Bottom-Panel, Rollback synchronisiert Editor-Puffer, Commit-Scope, Keymap ohne Konflikte in allen drei Presets |
| Desktop-E2E | `e2e/desktop/git-context-menu.spec.ts` | die fuenf Schritte aus Abschnitt 3 des Prompts gegen das echte Tauri-Binary |
| Gate | `pnpm check` | komplett |

Die neuen Vitest-Specs liegen unter `apps/ide/src/app/`: `pnpm test` fuehrt nur die 67 Spec-Dateien der IDE-App aus, die 19 Specs unter `packages/*/src` laufen im Gate nicht mit.

Angepasste Bestandstests (kein Abschwaechen, sondern neue IDs/Labels nach A6): `git-and-local-history.spec.ts`, `webstorm-parity-features.spec.ts`.

---

## 4. Nachbesserungen aus dem Abschluss-Review

Ein unabhaengiger Reviewer (frischer Kontext, nur lesend) hat den gesamten Stand `4760559..0a16c85` geprueft: 1 kritischer, 5 wichtige, 10 kleinere Befunde. Die sechs ersten sind behoben, jeweils mit einem Test, der vorher fehlschlug.

| Befund | Behebung | Test |
|---|---|---|
| `apps/tauri-bridge/src/lib.rs`: `git_paths` ohne Feature-Gate, `shell-app`, `file-compare-app` und `super-editor-app` kompilierten einzeln nicht mehr (im Workspace-Build durch Feature-Vereinigung unsichtbar) | `#[cfg(feature = "git")]` | `cargo check -p dev-commander-shell` (vorher `unresolved import dc_git`), ebenso `-file-compare`, `-super-editor`, `-git-browser` |
| Pathspec-Magie hinter `./` (`./:!x`) kam an der Pruefung vorbei; Dateinamen mit Glob-Zeichen (`pages/[id].tsx`) wirkten in `git checkout` als Muster und setzten weitere Dateien zurueck | alle Pfad-Operationen laufen mit `GIT_LITERAL_PATHSPECS=1`; `:`- und Laufwerks-Pruefung nach dem Entfernen von `./`; kein `trim`, Backslash-Umwandlung nur unter Windows | `path_ops_reject_pathspec_magic_behind_a_dot_slash_prefix`, `path_ops_treat_glob_characters_in_file_names_literally` |
| Projektordner unterhalb der Repo-Wurzel: `git status` meldet Pfade relativ zur Wurzel, die uebrigen Befehle relativ zum Projektordner; Rollback haette andere Dateien getroffen | `stage_paths` / `unstage_paths` / `rollback_paths` lehnen mit `InvalidInput` ab, wenn `git rev-parse --show-prefix` nicht leer ist | `path_ops_refuse_a_root_below_the_repository_toplevel` |
| Getrackte Datei durch einen Ordner ersetzt: `git checkout HEAD -- a` haette den Ordner samt untracked Inhalt ersetzt | Rollback bricht vor jeder Aenderung ab, wenn an der Stelle einer wiederherzustellenden Datei ein Ordner liegt | `rollback_paths_refuses_when_a_directory_replaced_a_tracked_file` |
| Angehaengte, nicht aktive Projekte: kein eigener Status; Aktionen ueberschrieben Branch-Label und Tab-Farben des aktiven Projekts und oeffneten das Git-Tool-Window mit Pfaden des anderen Repos | angehaengte Roots bekommen bei jedem Status-Refresh ihren eigenen Working Tree (nur Explorer); `applyStatus` aktualisiert fuer fremde Roots nur den Tree; `Commit`, `Show Diff` und `Show History` melden bei fremdem Root `git.toast.otherProject` statt das Tool-Window zu oeffnen | `keeps an attached second project apart: ...` (`git-context-actions.spec.ts`) |
| Die Fassade reihte alle Aktionen hintereinander: eine haengende Aktion blockierte jede weitere, der Rollback-Dialog blieb offen | Aktionen laufen unabhaengig; `onRollbackCompleted` schliesst den Dialog synchron; ein fehlgeschlagener Chunk-Import wird beim naechsten Aufruf wiederholt | `does not let a hanging Git action block later ones ...` |

Nicht behoben und als bekannte Einschraenkungen im Abschlussbericht gefuehrt: Abbrechen waehrend eines laufenden Rollbacks verliert die Abschlussmeldung; bei einem Teilfehler des Rollbacks aktualisiert der Host den Status nicht; der Commit-Scope bleibt nach Repo-Wechsel oder Commit stehen; Tabs geloeschter Dateien bleiben offen; `path_supports_follow` prueft nur den Arbeitsbaum; die Quelle einer Umbenennung ausserhalb des Scopes wird nicht wiederhergestellt; Submodule werden als zurueckgesetzt gemeldet; das Label der Loesch-Option nennt neu hinzugefuegte Dateien nicht (die Warnung schon).

Zusaetzliche Entscheidung im Zuge der Nachbesserung: Explorer- und Tab-Aktionen werden in der Fassade am Praefix `git` erkannt statt ueber feste Listen, weil der Build sonst 244 Bytes ueber der Fehlerschwelle lag.
