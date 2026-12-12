# Design-Dokument: Prompt 032 - Git-Kontextmenue Teil 2 (Compare with Revision, Compare with Branch or Tag, Show Current Revision)

> **Prompt:** `prompts/done/032-git-context-menu-revisions-branches-and-current-revision.md`
> **Abhaengigkeiten:** `031` liegt samt `.design.md` in `prompts/done/` (geprueft am 2026-12-12).
> **Basis:** `main` auf `bccb5dc`, `git status` sauber, `pnpm check` gruen (vom Orchestrator geprueft).
> **Status:** Design erstellt vor allen Code-Aenderungen (Commit `3968fa6`); nach der Umsetzung um die Abschnitte "Nachtrag" ergaenzt. Was sich gegenueber dem ersten Entwurf geaendert hat, steht in Abschnitt 4.

---

## 1. Ist-Zustand: Verifikation von Abschnitt 1 des Prompts

| # | Befund im Prompt | Ergebnis der Pruefung im Code |
|---|---|---|
| 1 | `git.compareWithRevision` ist ein HEAD-Stub | Bestaetigt: `apps/ide/src/app/workbench/services/workbench-git.service.ts:83-85` ruft `compareFileWithHead(activeFileDisplayPath())`. Die Action steht in `packages/ui-kit/src/actions/git-actions.ts` (`when: 'editor'`, Titel `Current File: Compare with Revision...`). Kein Eintrag im `Git >`-Kontextmenue. |
| 1 | Backend-Bausteine vorhanden | Bestaetigt: `GitRepo::file_history_with_options` und `compare_file_revisions` (`crates/dc-git/src/repo/log_history.rs:361-428`), `GitBackendApi.getFileRevisionsDiff` (`packages/git-browser/src/git-backend.api.ts`, optional), `TauriGitBackend.getFileRevisionsDiff` -> `git_file_diff_pair` mit `commitHash` + `compareWithLocal`. |
| 2 | `Compare with Branch or Tag...` fehlt komplett | Bestaetigt: keine Action-ID, kein Menue-Eintrag, kein Dialog, kein Ordner-Diff gegen eine Ref. `GitRepo::list_branches_and_tags` existiert (`branches_remotes.rs:5`), IPC `git_branches`. |
| 3 | `Show Current Revision` fehlt komplett | Bestaetigt: `file_content_at_revision` / `file_bytes_at_revision` (`log_history.rs:476-516`) haben keinen eigenen IPC-Command und stehen nicht in `GitBackendApi`. |

### Abweichungen und Ergaenzungen gegenueber dem Prompt

- **A1 - `apps/tauri-bridge/src/git.rs` steht am Cap** (1.401 von 1.402 Zeilen, `scripts/file-size-allowlist.json`). Die zwei neuen Bridge-Commands kommen deshalb in die neue Datei `apps/tauri-bridge/src/git_revisions.rs` (mit `#[cfg(feature = "git")]`, vgl. Review-Befund 1 aus `031`). Kein Cap wird angehoben.
- **A2 - `packages/git-browser/src/git-backend.in-memory.ts` hat 991 von 1.000 Zeilen.** Die Fake-Logik der zwei neuen Methoden liegt in der neuen Datei `git-backend.in-memory-revisions.ts`; die Klasse bekommt nur zwei duenne Delegates. Reicht der Platz nicht, wandert vorhandene Hilfslogik in die Helper-Datei, die Datei bleibt unter 1.000 Zeilen.
- **A3 - `ChangedFileEntry` hat bisher kein `ts_rs::TS`.** Der Typ ist die Rueckgabe des neuen Commands `git_diff_path_against_rev` und bekommt deshalb `#[derive(ts_rs::TS)]` (`old_path` als `#[ts(optional = nullable)]` wie bei `WorkingTreeFile`) und wird wie `FileAtRevisionResult` in `examples/export_ipc_types.rs` registriert.
- **A4 - `git_file_history` und `git_branches`/`git_file_diff_pair` sind bereits trust-geprueft**; `git_file_history` hat kein Remote-Routing (Altbestand, nicht Teil von `032`, siehe Nebenbefunde). Die beiden neuen Commands bekommen Remote-Routing ueber zwei neue `dc-server`-Methoden (E5).
- **A5 - `git_file_diff_pair` liefert bei `compareWithLocal` fuer eine in der Revision fehlende Datei bereits eine leere linke Seite** (`compare_file_revisions` nutzt `unwrap_or_default`). Ob die Datei dort fehlt oder identisch ist, laesst sich daraus nicht ablesen; das beantwortet `diffPathAgainstRev` fuer genau diese Datei (E8).
- **A6 - Die Per-Buffer-`readOnly`-Mechanik aus Prompt 064** existiert als `CreateBufferOptions.readOnly` -> `editor_create_buffer(read_only)` -> `EditorSession::set_read_only(true)` (Rust lehnt Edits ab) und `BufferSummary.readOnly` (Editor zeigt den Schreibschutz-Hinweis). Der Tab-Eintrag `Disable Read-Only Mode` kann den Schutz aber wieder aufheben, und ein geschlossener Tab landet in der `Reopen Closed Tab`-History, aus der er als editierbarer Puffer zurueckkaeme. Beides wuerde die Forderung "niemals Dirty-Save-Dialog" unterlaufen, deshalb E7.
- **A7 - Sprach-Erkennung fuer pfadlose Puffer.** `editor_create_buffer` erkennt die Sprache nur ueber `path` oder das explizite `language`. Ein Revisions-Tab darf keinen Pfad tragen (sonst koennte `Save` die echte Datei treffen), also uebergibt die IDE `language = detectLanguageFromPath(fileName, ersteZeile)`. Sprachen, die nur ueber Sprachpakete (`languagePackId` aus dem Pfad) aufgeloest werden, erscheinen im Revisions-Tab als Plain Text (bekannte Einschraenkung).
- **A8 - Bundle.** Start-Stand laut Orchestrator: 1.437.187 Bytes Initial-Total. Alle neuen Dialoge liegen hinter genau einem `@defer`-Block, alle Handler in der bereits lazy geladenen `GitContextActionOps`. Eager kommen nur hinzu: zwei Action-Definitionen, drei Menue-Eintraege im Builder, ein Signal plus eine Methode in der Fassade, ein `@defer`-Block im Modals-Host und die Snapshot-Sperre im Super-Editor. Ergebnis nach der Abnahme Runde 2: 1.439.965 Bytes (+2.778), 40.035 Bytes unter der Warnschwelle.
- **A9 - `fileHistory` ohne Branch listet die Commits aller Branches** (`log_commits` haengt dann `--all` an). Der Prompt nennt den Aufruf `fileHistory(repoPath, relPath, 200)`; damit erschien im Desktop-Lauf ein Commit des Branches `feature` in der Revisionsliste einer Datei auf `main`. Der Picker fragt deshalb mit `{ branch: 'HEAD' }`, wie es `Show History` standardmaessig tut. Gefunden durch `e2e/desktop/git-compare-revisions.spec.ts`, nicht durch die Fake-Tests.
- **A10 - GuiExpert in jsdom.** jsdom kennt kein `Element.scrollTo` (die Tabelle scrollt damit in `ensureRowIsVisible`) und kein Layout, die Tabelle rendert dort nur die erste Zelle. `apps/ide/src/test-setup.ts` bekommt einen `Element.scrollTo`-Ersatz (wie der vorhandene `ResizeObserver`-Ersatz). Die Vitest-Specs pruefen den Grid-Inhalt ueber das Tabellenmodell, an das `<dc-data-grid>` gebunden ist, plus die gerenderte erste Zelle; Mausklicks auf Zeilen laufen ueber den Handler, den die Tabelle aufruft (`GitPickerGrid.onMouseClicked`). Dass die Zeilen wirklich gerendert werden und echte Mausereignisse ankommen, belegt die Desktop-Spec.
- **A11 - Zeilenhoehen.** GuiExpert misst Zeilen seit 1.1.107 mit den Hoehen des Tabellenmodells; `defaultRowHeights` in den Options allein bleibt wirkungslos (34 px statt 26/25). Die Picker uebergeben die Hoehen deshalb auch an `TableFactory.createTableModel`. Die uebrigen Grids der IDE sind davon ebenfalls betroffen (Nebenbefund, nicht Teil von `032`).

---

## 2. Entscheidungen

### E1 - Rust-Kern (`crates/dc-git/src/repo/revision_ops.rs`, `models.rs`)

Beide Funktionen liegen in dem neuen Modul `revision_ops.rs` statt in `log_history.rs` (Prompt): Sie gehoeren zusammen, brauchen `run_git_literal` und `normalize_pathspecs` aus `path_ops.rs` und halten `log_history.rs` klein.

```rust
/// models.rs, #[derive(ts_rs::TS)], camelCase
pub struct FileAtRevisionResult {
    pub path: String,                // normalisierter, repo-relativer Pfad
    pub revision: String,            // wie angefragt (getrimmt)
    pub resolved_short_hash: String, // `git rev-parse --short <rev>^{commit}`
    pub content: String,             // leer bei is_binary
    pub is_binary: bool,
    pub byte_len: usize,
}

pub const MAX_REVISION_TEXT_BYTES: usize = 16 * 1024 * 1024;

impl GitRepo {
    pub fn read_file_at_revision(&self, revision: &str, path: &str) -> DcResult<FileAtRevisionResult>;
    pub fn diff_path_against_rev(&self, rev: &str, path: Option<&str>, include_untracked: bool)
        -> DcResult<Vec<ChangedFileEntry>>;
}
```

`read_file_at_revision`:
1. `validate_ref_arg(revision)`, `validate_path_arg(path)`, danach `path_ops::normalize_pathspecs` (lehnt absolute Pfade, `..`, Laufwerks-Praefixe und Pathspec-Magic mit `InvalidPath` ab); `.` ist keine Datei -> `InvalidPath`.
2. `resolved_short_hash` ueber `git rev-parse --verify --quiet --short <rev>^{commit}`. Der Zusatz `^{commit}` schaelt annotierte Tags auf ihren Commit (sonst kaeme der Hash des Tag-Objekts). Unbekannte Revision -> `DcErrorCode::NotFound`.
3. Objekt `<rev>:./<pfad>`: Der Praefix `./` laesst Git den Pfad relativ zum Arbeitsverzeichnis (`self.root`) aufloesen. Liegt der Projektordner unterhalb der Repo-Wurzel, trifft `<rev>:<pfad>` sonst still eine andere Datei gleichen Namens an der Wurzel (dieselbe Fehlerklasse wie Review-Befund 3 aus `031`).
4. `git cat-file -t` muss `blob` liefern (fehlt -> `NotFound`, Ordner -> `InvalidPath`), `git cat-file -s` liefert `byte_len`. Ist `byte_len > MAX_REVISION_TEXT_BYTES` (16 MiB, derselbe Wert wie `MAX_DIRECT_READ_BYTES` beim Datei-Lesen der IDE), endet der Aufruf mit `InvalidInput`, bevor der Blob geladen wird.
5. Inhalt ueber `file_bytes_at_revision(rev, "./<pfad>")`. NUL-Byte in den ersten 8 KiB -> `is_binary = true`, `content = ""`. Sonst `String::from_utf8_lossy`.

`diff_path_against_rev`:
1. `validate_ref_arg(rev)`; `path` `None`, leer oder `.` = gesamtes Repository, sonst `validate_path_arg` + `normalize_pathspecs`.
2. Revision pruefen wie oben (unbekannt -> `NotFound`, `--option` -> `InvalidInput` schon in Schritt 1).
3. `git diff --name-status -M -z --relative <rev> -- <pfad>` und `git diff --numstat -M -z --relative <rev> -- <pfad>`, beide mit `GIT_LITERAL_PATHSPECS=1` (`run_git_literal`, damit `pages/[id].tsx` kein Muster ist), geparst mit `parse_commit_changed_files`. `--relative` haelt die Pfade relativ zu `self.root`.
4. `include_untracked`: `git ls-files --others --exclude-standard -z -- <pfad>` (Git filtert selbst nach dem Pfad-Praefix, ignorierte Dateien bleiben aussen vor). Jede Datei kommt als `FileStatusKind::Untracked` dazu. Sonderfall: Die Datei existiert in `<rev>` und liegt lokal untracked vor; `git diff` meldet sie dann als `D`. Der Eintrag wird ueber den Blob-Hash (`git hash-object` gegen `git rev-parse <rev>:./<pfad>`) aufgeloest: gleich -> Eintrag entfaellt, verschieden -> `Modified`.
5. Ergebnis nach Pfad sortiert.

Abweichung vom Wortlaut: Der Prompt nennt fuer die untracked Dateien einen Praefix-Filter ueber den Status. `ls-files --others` liefert dasselbe Ergebnis, ohne den gesamten Status zu parsen, und bleibt auch unterhalb der Repo-Wurzel korrekt.

### E2 - IPC-Vertraege

| Command | Argumente | Rueckgabe | Trust |
|---|---|---|---|
| `git_read_file_at_revision` | `repoPath: string`, `revision: string`, `filePath: string` | `FileAtRevisionResult` | `require_trusted_workspace` |
| `git_diff_path_against_rev` | `repoPath: string`, `rev: string`, `path?: string \| null`, `includeUntracked?: boolean \| null` | `ChangedFileEntry[]` | `require_trusted_workspace` |

Beide `async` + `spawn_blocking`. Verdrahtung: `apps/ide/src-tauri/src/git_commands.rs`, `lib.rs`, `command_manifest.rs`, `permissions/main-ide.toml`; Standalone `apps/tauri-bridge/src/git_revisions.rs` (A1), `apps/git-browser-app/src-tauri/src/main.rs`, dessen `command_manifest.rs` und `permissions/main-window.toml`; `DANGEROUS_COMMANDS` in `scripts/check-ipc-wiring.mjs`; `FileAtRevisionResult` und `ChangedFileEntry` in `examples/export_ipc_types.rs`, danach `pnpm ipc:types:generate`.

Remote-Routing (bei aktiver Remote-Session, mit `require_trusted_remote_conn`): neue `dc-server`-Methoden `git.read_file_at_revision` (`revision`, `filePath`) und `git.diff_path_against_rev` (`rev`, `path`, `includeUntracked`) in `crates/dc-remote-server/src/handlers_dev_tools.rs`, beide mit `require_trusted`.

Frontend (`GitBackendApi`; im ersten Entwurf optional, seit der Abnahme Runde 1 Pflichtmethoden, siehe 5.4):

```ts
export interface GitFileAtRevision {
  readonly path: string; readonly revision: string; readonly resolvedShortHash: string;
  readonly content: string; readonly isBinary: boolean; readonly byteLen: number;
}
readFileAtRevision(repoPath: string, revision: string, filePath: string): Promise<GitFileAtRevision>;
diffPathAgainstRev(repoPath: string, rev: string, path?: string | null, includeUntracked?: boolean): Promise<readonly ChangedFileEntry[]>;
```

Implementiert in `TauriGitBackend` und `InMemoryGitBackend`; weitere Implementierungen von `GitBackendApi` gibt es nicht.

### E3 - Gemeinsamer Menue-Builder (`packages/ui-kit/src/menus/git-context-menu.helper.ts`)

Neue Befehle `compareWithRevision`, `compareWithBranchOrTag`, `showCurrentRevision`. Gruppe 2 in der Reihenfolge des Prompts:

| Eintrag | Icon | Aktiv, wenn | explorer | tab | editor |
|---|---|---|---|---|---|
| Annotate with Git Blame | `user` | unveraendert | | | |
| Show Diff | `git-diff` | unveraendert | | | |
| Compare with Revision... | `history` | `isGitRepo && gitStatus not in (untracked, ignored)` | `explorer.gitCompareWithRevision` | `tab.git.compareWithRevision` | `ed.git.compareWithRevision` |
| Compare with Branch or Tag... | `git-branch` | `isGitRepo` | `explorer.gitCompareWithBranch` | `tab.git.compareWithBranch` | `ed.git.compareWithBranch` |
| Show History (+ for Selection) | `history` | unveraendert | | | |
| Show Current Revision | `eye` | `isGitRepo && !isDir && gitStatus not in (untracked, ignored)` | `explorer.gitShowCurrentRevision` | `tab.git.showCurrentRevision` | `ed.git.showCurrentRevision` |
| Rollback... | `undo` | unveraendert | | | |

Labels ueber `git.menu.compareWithRevision`, `git.menu.compareWithBranchOrTag`, `git.menu.showCurrentRevision` (EN/DE).

Anbindung: Explorer ueber `project-explorer-git-menu.ts` (neue `ProjectExplorerActionKind`-Werte `gitCompareWithRevision`, `gitCompareWithBranch`, `gitShowCurrentRevision`), Super-Editor ueber `buildEditorGitSubmenu` (neue `EditorTabActionKind`-Werte gleichen Namens). Die IDE-Fassade erkennt beide Ereignisarten weiterhin am Praefix `git`.

### E4 - `GitRevisionPickerDialogComponent` (`packages/git-browser/src/git-revision-picker-dialog.component.ts`)

- Selector `dc-git-revision-picker-dialog`. Inputs `open`, `repoPath`, `relPath` (leer = Repo-Wurzel), `isDir`, `targetLabel`. Outputs `revisionPicked: CommitGraphRow`, `closed`.
- Laedt beim Oeffnen `fileHistory(repoPath, relPath || '.', 200, { branch: 'HEAD' })` (A9); Zustaende: Laden (`role="status"`), Fehler (`role="alert"`), leer (0 Commits), kein Treffer (Filter), Liste.
- Suchfeld (`data-autofocus`) filtert ueber Hash (voll und kurz), Autor und Subject.
- Liste als `<dc-data-grid>`: Spalten `Hash` (7 Zeichen), `Subject`, `Author`, `Date`.
- Tastatur und Maus: siehe E6. `Enter`, Doppelklick oder der Button `Compare` melden `revisionPicked`; `Escape` und `Cancel` schliessen.
- Der Dialog oeffnet selbst keinen Diff: `git-browser` darf `ide-workbench`/`apps/ide` nicht kennen. Der Host uebernimmt den Rest (E8).

### E5 - `GitBranchTagPickerDialogComponent` (`packages/git-browser/src/git-branch-tag-picker-dialog.component.ts`)

- Selector `dc-git-branch-tag-picker-dialog`. Inputs `open`, `repoPath`, `targetLabel`. Outputs `refPicked: BranchRef`, `closed`.
- Laedt `listBranchesAndTags(repoPath)`. Zeilen gruppiert in der Reihenfolge Local, Remote, Tags, innerhalb der Gruppe nach Name.
- Filter-Tabs `All` / `Local` / `Remote` / `Tags` als `role="tablist"` mit Anzahl je Gruppe, dazu Suchfeld (`data-autofocus`) ueber Name und Hash.
- Liste als `<dc-data-grid>` (Repos mit tausenden Tags sind normal): Spalten `Name`, `Type`, `Hash` (7 Zeichen), `Current`. Der aktuelle Branch traegt in `Current` das Badge `HEAD` (eigener Zell-Renderer); zusaetzlich nennt eine Zeile ueber der Liste den aktuellen Branch im Klartext.
- Auswahl wie E4.

### E6 - Gemeinsames Grid-Verhalten (`packages/git-browser/src/git-picker-grid.helper.ts`)

GuiExpert baut die Tabelle bei jedem neuen Modell neu auf (`llms.txt` R2), jede Filtereingabe erzeugt ein neues Modell. Die Auswahl gehoert deshalb der Komponente (`selectedIndex`-Signal) und wird nach jedem Modellwechsel wieder in ein `SelectionModel('row', 'single')` geschrieben (`CellRange.singleRow`, `repaint`, `ensureRowIsVisible`). Das Options-Objekt ist ein Klassenfeld (stabile Identitaet).

Eine Tastaturlogik fuer Suchfeld und Grid: Der Dialog-Body behandelt `ArrowUp`/`ArrowDown`/`PageUp`/`PageDown`/`Home`/`End` (Auswahl bewegen) und `Enter` (uebernehmen). Die eingebauten Tastenaktionen des Grids sind abgeschaltet (`shortcutActionsDisabled`), sonst wuerden Grid und Dialog dieselbe Taste doppelt auswerten. Maus: `onMouseClicked` setzt die Auswahl, `clickCount === 2` uebernimmt.

`GitPickerGrid<T>` kapselt das (Signal `api`, `selectedIndex`, `options`, `onKeydown`, `onMouseClicked`, `confirm`, `selected()`), die drei Dialoge teilen es. Im Ordner-Diff aktiviert schon ein einfacher Klick die Zeile (`activateOnClick`), in den Pickern erst der Doppelklick. `Home`/`End` bleiben beim Textcursor eines Suchfelds, `Enter` auf einem fokussierten Button bleibt beim Button. Der Ordner-Diff hat kein Suchfeld; dort bekommt der Dialog-Body selbst den Anfangsfokus, damit die Pfeiltasten sofort wirken.

### E7 - Schreibgeschuetzter Revisions-Tab (`packages/super-editor`)

Neue Methode `SuperEditorComponent.openReadOnlySnapshot({ title, text, language, hint })`:
- schliesst einen vorhandenen Snapshot-Tab gleichen Titels (erzwungen, ohne History), legt ueber `backend.createBuffer({ title, path: null, text, language, readOnly: true })` einen pfadlosen Puffer an und waehlt ihn aus.
- merkt die Buffer-ID in `lockedSnapshotHints` (Map ID -> Hinweistext). Fuer diese Puffer gilt:
  - `toggleReadOnly` bleibt gesperrt (Hinweis statt Umschalten), der Puffer kann also nie dirty werden;
  - `closeTab` legt sie nicht in die `Reopen Closed Tab`-History;
  - der Schreibschutz-Hinweis nennt die Revision statt der Large-File-Formulierung.
- Kein Pfad -> `Save`, `Save All` und Auto-Save koennen die echte Datei nicht treffen; `saveAllBuffers` ueberspringt `readOnly`-Puffer ohnehin, `saveBufferById` lehnt gesperrte Snapshots zusaetzlich ab (auch mit Zielpfad).

Titel: `<fileName> (HEAD:<shortHash>)`.

### E8 - IDE-Verdrahtung (`apps/ide`)

Fassade `WorkbenchGitContextActionsService` (eager, bewusst klein):
- `registerActions`: `git.compareWithRevision` (verlaesst `workbench-git.service.ts`, Ende des HEAD-Stubs), `git.compareWithBranchOrTag`, `git.showCurrentRevision`.
- Signal `compareRequest: GitCompareRequest | null` (eine Union fuer alle drei Dialoge) und genau ein Delegate `onCompareResult(result)`, das den offenen Dialog schliesst und das Ergebnis an die Ops reicht. Die Wrapper-Komponente uebersetzt die Ereignisse der Dialoge in dieses Ergebnis (Commit -> Hash, Ref -> voller Ref-Name), damit die Fassade keinen Wert aus `@dev-commander/git-browser` importiert.

```ts
export type GitCompareRequest =
  | { kind: 'revision' | 'branchTag'; repoPath; relPath; isDir; label }
  | { kind: 'directoryDiff'; repoPath; relPath; label; refName; refLabel };
export type GitCompareResult =
  | { kind: 'ref'; refName; refLabel }       // gewaehlte Revision, Branch oder Tag
  | { kind: 'file'; pair: GitFileDiffPair }; // Datei aus dem Ordner-Diff fuer das Compare-Panel
```

`GitContextActionOps` (lazy):
- `requestCompare(kind, target)`: Ziel aufloesen (bekanntes Git-Repository vorausgesetzt, sonst `git.toast.notARepo`), `compareRequest` setzen. `compareCurrent(kind)` nimmt fuer die Katalog-Actions das aktuelle Ziel, sonst die Repo-Wurzel.
- `onCompareResult(request, result)`: Bei `kind: 'ref'` oeffnet eine Datei `openRefFileDiff(root, rel, refName, refLabel)`, ein Ordner oder die Wurzel setzt `compareRequest = directoryDiff`. Fuer einen Commit ist `refName` der volle Hash und `refLabel` der 7-stellige Hash, fuer einen Branch oder Tag die volle Ref (`refs/heads/<name>`, `refs/remotes/<name>`, `refs/tags/<name>`, eindeutig auch wenn Branch und Tag gleich heissen) und der Kurzname. Bei `kind: 'file'` wandert die Datei aus dem Ordner-Diff ins Compare-Panel.
- `openRefFileDiff`: `getFileRevisionsDiff(root, rel, { commitHash: rev, compareWithLocal: true })` und parallel `diffPathAgainstRev(root, rev, rel, true)`. Oeffnet das Compare-Panel ueber `openCustomDiff` mit `<label>: <fileName>` links, `Local: <fileName>` rechts und `rightPath` = absolute Datei (rechte Seite editierbar und speicherbar wie bei `Show Diff`). Toast `git.toast.identicalToRef`, wenn der Pfad-Diff leer ist; Toast `git.toast.missingInRef`, wenn die Datei dort nicht existiert (Status `added`/`untracked`), die linke Seite bleibt dann leer.
- `showCurrentRevision(target)`: `readFileAtRevision(root, 'HEAD', rel)`; `isBinary` -> Info-Toast `git.toast.binaryRevision`; `NotFound` -> Info-Toast `git.toast.notInHead`; sonst `editor.openReadOnlySnapshot(...)` mit Titel `<fileName> (HEAD:<shortHash>)`. Die Arbeitskopie und ein offener Puffer der Datei bleiben unberuehrt.
- Ziel einer Action ohne Menue wie in `031`: selektierte Explorer-Zeile bei Tastaturkontext `projectTree`, sonst die aktive Datei.

Dialog-Host: neue lazy Komponente `apps/ide/src/app/workbench/workbench-git-compare-dialogs.component.ts` (`dc-workbench-git-compare-dialogs`), die je nach `compareRequest.kind` einen der drei Dialoge zeigt und deren Ereignisse an die Fassade reicht. `WorkbenchModalsHostComponent` bindet sie mit einem einzigen `@defer`-Block ein.

### E9 - `GitDirectoryDiffDialogComponent` (`packages/git-browser/src/git-directory-diff-dialog.component.ts`)

- Selector `dc-git-directory-diff-dialog`. Inputs `open`, `repoPath`, `relDir` (leer = Wurzel), `dirLabel`, `refName` (Git-Argument), `refLabel` (Anzeige). Outputs `openInCompareRequested: GitDirectoryDiffOpenEvent { path, pair }`, `closed`.
- Laedt `diffPathAgainstRev(repoPath, refName, relDir || null, true)`. `<dc-data-grid>` mit Status-Badge (`M`/`A`/`D`/`R`/`?`, eigener Zell-Renderer), Pfad und `+add -del`.
- Klick oder `Enter` auf eine Zeile laedt `getFileRevisionsDiff(repo, path, { commitHash: refName, compareWithLocal: true })` und zeigt den Diff im eingebetteten `FileCompareComponent` (beide Seiten schreibgeschuetzt, Labels `<refLabel>: <fileName>` / `Local: <fileName>`). Bei umbenannten Dateien kommt die linke Seite ueber `readFileAtRevision(refName, oldPath)`, sonst wuerde die Datei als komplett neu erscheinen.
- Button `Open in Compare Panel` meldet `openInCompareRequested`; der Host oeffnet das Compare-Panel mit editierbarer rechter Seite und schliesst den Dialog.
- Leerer Zustand `No differences between <dir> and <ref>`, Lade- und Fehlerzustand wie E4.

### E10 - ActionCatalog, Keymap, i18n

- `git-actions.ts`: `git.compareWithBranchOrTag` (`Compare with Branch or Tag...`, `global`) und `git.showCurrentRevision` (`Show Current Revision`, `global`), ohne Shortcut (WebStorm vergibt keinen). `git.compareWithRevision` bleibt als ID bestehen.
- Kataloge: `action.git.*` in `en-actions.ts` / `de-actions.ts`; `git.menu.*`, `git.revisionPicker.*`, `git.refPicker.*`, `git.directoryDiff.*`, `git.toast.*`, `git.revision.*` in `en-workbench.ts` / `de-workbench.ts` (echte Umlaute). Die drei Dialog-Dateien stehen in `ENFORCED_TEMPLATES` von `scripts/check-i18n.mjs`.

### Annahmen ohne Rueckfrage

1. **Icons**: `history` fuer `Compare with Revision...`, `git-branch` fuer `Compare with Branch or Tag...`, `eye` fuer `Show Current Revision` (jeweils eine der im Prompt genannten Alternativen; `git-diff` liegt schon auf dem direkt darueber stehenden `Show Diff`).
2. **`Show Current Revision` auf einer neu gestageten Datei** (Status `added`): Der Prompt deaktiviert den Eintrag nur fuer untracked/ignored. Die Datei existiert in `HEAD` nicht; der Eintrag bleibt aktiv und meldet das ehrlich per Info-Toast.
3. **Groessengrenze 16 MiB** fuer `read_file_at_revision`, weil die IDE dieselbe Grenze fuer das direkte Lesen von Dateien nutzt. Darueber gibt es einen Fehler statt eines abgeschnittenen Inhalts (das Ergebnis-Struct des Prompts kennt kein `truncated`).
4. **Binaer-Erkennung** exakt nach Prompt (NUL in den ersten 8 KiB). UTF-16-Dateien gelten damit als binaer und werden nicht als Text-Revision angezeigt.
5. **Branch-/Tag-Liste als GuiExpert-Grid**, obwohl der Prompt es nur fuer Revisions-Picker und Ordner-Diff ausdruecklich verlangt (AGENTS.md 3.4, grosse Tag-Mengen).
6. **Der Ordner-Diff laedt einen Datei-Diff erst auf Klick oder `Enter`** (Wortlaut des Prompts), nicht schon beim Bewegen der Auswahl.
7. **Volle Ref-Namen als Git-Argument** (`refs/heads/...`), Kurzname nur als Label: eindeutig bei gleichnamigem Branch und Tag. Im ersten Entwurf setzte das Frontend den vollen Namen aus dem Kurznamen zusammen; das war falsch (Abschnitt 6.1), der volle Name kommt jetzt aus dem Backend.
8. **Der Toast "identisch" erscheint auch bei `Compare with Revision...`**, nicht nur beim Branch-Vergleich (ein Code-Pfad, gleiche Auskunft).
9. **Kein Eintrag im nativen `menu.rs`**: Der Prompt verlangt ihn nicht; der `menu.rs`-Sync ist Teil von `033`.
10. **Die Dialoge erscheinen nur in der IDE**, nicht im Standalone-Git-Browser (kein Kontextmenue dort; die Komponenten selbst sind standalone-faehig und exportiert).

---

## 3. Testplan

| Ebene | Datei | Inhalt |
|---|---|---|
| Rust | `crates/dc-git/src/repo/tests.rs` | `read_file_at_revision`: Text an `HEAD` und an aelterem Commit-Hash, `resolved_short_hash`, Binaerdatei, fehlende Datei -> `NotFound`, unbekannte Revision, Ordner, Traversal, Projektordner unterhalb der Repo-Wurzel. `diff_path_against_rev`: Unterordner gegen Branch und Tag, Isolation gegen Aenderungen ausserhalb, `include_untracked` true/false, `--option` abgelehnt, Rename, untracked Datei, die in der Revision existiert (gleich/verschieden), Glob-Zeichen im Dateinamen |
| Rust | `crates/dc-remote-server/tests/remote_e2e.rs` | `git.read_file_at_revision`, `git.diff_path_against_rev`, beide im Restricted Mode abgelehnt |
| Vitest | `apps/ide/src/app/git-context-menu-builder.spec.ts` | neue Reihenfolge, Disabled-Matrix der drei Eintraege je Surface |
| Vitest | `apps/ide/src/app/git-revision-picker-dialog.spec.ts` | Commits im Grid, Filter nach Text und Hash, Auswahl per Tastatur/Doppelklick/Button meldet die Revision, leerer Zustand, Fehlerzustand |
| Vitest | `apps/ide/src/app/git-branch-tag-picker-dialog.spec.ts` | Gruppierung, Tabs `Local`/`Remote`/`Tags`, Suchfilter, HEAD-Badge, Tastatur-Auswahl |
| Vitest | `apps/ide/src/app/git-directory-diff-dialog.spec.ts` | geaenderte Dateien im Grid, Klick laedt den Side-by-Side-Diff, `Open in Compare Panel`, leerer Zustand, Rename |
| Vitest | `apps/ide/src/app/git-compare-actions.spec.ts` | `git.compareWithRevision` oeffnet den Picker (kein HEAD-Diff mehr), Datei- und Ordnerpfad nach der Auswahl, Branch-Vergleich mit Toasts (identisch, fehlt in Ref), `Show Current Revision`: Read-Only-Tab mit `HEAD`-Inhalt, Titel `HEAD:<shortHash>`, nicht dirty, Arbeitskopie unveraendert, Binaer-Toast; dazu die Snapshot-Sperre des Super-Editors (nicht editierbar, nicht entsperrbar, nicht speicherbar, kein Dirty-Dialog beim Schliessen, nicht in der Closed-Tab-History) |
| Vitest | `apps/ide/src/app/git-dir-status-aggregation.spec.ts`, `git-and-local-history.spec.ts` | Explorer- und Editor-Menue melden die drei neuen Aktionen |
| Rust | `apps/ide/src-tauri/src/git_revision_trust_tests.rs` | beide IPC-Commands scheitern im Restricted Mode mit `PermissionDenied` und liefern in einem vertrauten echten Repository die erwarteten Daten (`trust.rs` steht am Cap, deshalb eine eigene Testdatei wie `collab_trust_tests.rs`) |
| Desktop-E2E | `e2e/desktop/git-compare-revisions.spec.ts` | echtes Temp-Repo mit >= 2 Commits und den Branches `main`/`feature`: `Show Current Revision`, `Compare with Revision...`, `Compare with Branch or Tag...` auf Datei und Ordner |
| Desktop-E2E | `e2e/desktop/git-context-menu.spec.ts` | Reihenfolge-Erwartung um die drei neuen Eintraege ergaenzt (das Menue hat laut Prompt drei Eintraege mehr; keine Assertion entfaellt) |
| Gate | `pnpm check` | komplett |

Angepasste Bestandstests: Tests, die die Liste der Menue-Eintraege vollstaendig pruefen (`git-context-menu-builder.spec.ts`, `e2e/desktop/git-context-menu.spec.ts`, ggf. `git-and-local-history.spec.ts` / `webstorm-parity-features.spec.ts`), bekommen die drei neuen Eintraege an der vom Prompt verlangten Stelle. Das ist eine Erweiterung der Erwartung, kein Abschwaechen.

---

## 4. Nachtrag nach der Umsetzung

### 4.1 Was sich gegenueber dem ersten Entwurf geaendert hat

| Thema | Entwurf | Umsetzung | Grund |
|---|---|---|---|
| Ort der Rust-Funktionen | `log_history.rs` | neues Modul `revision_ops.rs` | Zusammenhalt, Zugriff auf `path_ops` (E1) |
| Revisionsliste | `fileHistory(repo, path, 200)` | zusaetzlich `{ branch: 'HEAD' }` | sonst Commits aller Branches (A9) |
| Fassade | vier Delegates | ein `onCompareResult` | weniger Code im Start-Bundle (E8) |
| Snapshot-Test | eigene Spec-Datei | Teil von `git-compare-actions.spec.ts` | die Sperre wird dort am echten Editor in der IDE geprueft |
| Zeilenhoehen | nur Table-Options | zusaetzlich im Tabellenmodell | GuiExpert liest die Hoehen aus dem Modell (A11) |
| Fokus im Ordner-Diff | nicht festgelegt | Dialog-Body mit `data-autofocus` | ohne Suchfeld landete der Fokus auf dem Schliessen-Knopf, die Pfeiltasten wirkten nicht (im Desktop-Lauf gemessen) |
| Breite des Revisions-Pickers | 780 px | 800 px | die vier Spalten (750 px) passten nicht in 746 px (im Desktop-Lauf gemessen) |

### 4.2 Angepasste Bestandstests (kein Abschwaechen)

- `apps/ide/src/app/git-context-menu-builder.spec.ts`, `git-dir-status-aggregation.spec.ts`, `git-and-local-history.spec.ts`: Die Listen der Menue-Eintraege enthalten die drei neuen Eintraege an der vom Prompt verlangten Stelle. In `git-and-local-history.spec.ts` rueckt `Show History for Selection` dadurch von Index 6 auf Index 8; die Pruefung "ohne Selektion deaktiviert" bleibt und nennt den Eintrag jetzt zusaetzlich beim Namen.
- `e2e/desktop/git-context-menu.spec.ts`: dieselbe Erweiterung der Reihenfolge-Erwartung; die Menue-Helfer liegen jetzt in `e2e/desktop/git-menu-driver.ts` und werden von beiden Desktop-Specs benutzt.
- Keine Assertion wurde entfernt oder gelockert, kein Test uebersprungen, kein Budget und kein Cap angehoben.

### 4.3 Bekannte Einschraenkungen

- **Projektordner unterhalb der Repo-Wurzel:** Die 032-Befehle rechnen dort vollstaendig relativ zum Projektordner (seit Abnahme Runde 1 auch der Datei-Vergleich, siehe 5.1). `Show Diff` gegen `HEAD` und die Commit-Diffs laufen weiter ueber `compare_file_revisions` und sind in dieser Konstellation nicht Teil von `032` (Nebenbefund).
- **Binaerdateien und grosse Dateien:** `Show Current Revision` und die 032-Vergleiche melden sie, statt Text zu zeigen (5.2). `Show Diff` gegen `HEAD` liefert Binaerinhalt weiter verlustbehaftet (Altbestand).
- **Sprachpakete im Revisions-Tab:** Sprachen, die nur ueber Sprachpakete erkannt werden, erscheinen als Plain Text (A7).
- **Fokus nach dem Schliessen:** Wie beim Rollback-Dialog aus `031` wird ein per `Cancel` geschlossener Dialog aus dem DOM entfernt, ohne dass der Fokus an das vorher fokussierte Element zurueckgeht (`Escape` und der Schliessen-Knopf stellen ihn wieder her).
- **Remote-Workspaces:** Die zwei neuen Commands sind an `dc-server` geroutet und dort getestet. `git_file_history` hat weiterhin kein Remote-Routing (Altbestand), der Revisions-Picker fragt in einer Remote-Session also das lokale Dateisystem.
- **Standalone-Git-Browser:** Die Dialoge sind exportiert und die IPC-Commands registriert, aber dort nicht in ein Menue eingebunden (Annahme 10).

---

## 5. Nachtrag: Abnahme Runde 1

Die unabhaengige Abnahme hat einen wesentlichen und vier geringe Punkte gemeldet. Alle fuenf sind behoben; nichts wurde abgeschwaecht.

### 5.1 W1 - Falsche linke Seite, wenn das Projekt ein Unterordner des Repos ist

- **Ursache:** Der Datei-Vergleich lief ueber `git_file_diff_pair` -> `compare_file_revisions` -> `git show <rev>:<pfad>`. Git loest `<rev>:<pfad>` relativ zur Repo-Wurzel auf, die rechte Seite wurde aber relativ zum Projektordner gelesen, und Fehler wurden per `unwrap_or_default()` zu einer leeren Seite. Ich hatte das im ersten Bericht als Altbestand eingeordnet; fuer die 032-Befehle war das falsch, weil sie dadurch still eine andere Datei zeigten.
- **Behebung:** Neue Kernfunktion `GitRepo::compare_revision_with_local(path, rev)` (`crates/dc-git/src/repo/revision_ops.rs`). Linke Seite `<rev>:./<pfad>` (relativ zum Projektordner, gemeinsam mit `read_file_at_revision` ueber `revision_blob`), rechte Seite unterhalb von `self.root`. `git_file_diff_pair` ruft sie im Zweig `compareWithLocal` auf, in der IDE (`commands/git_diff.rs`), im Standalone-Git-Browser (`apps/tauri-bridge/src/git.rs`) und in `dc-server` (`handlers_dev_tools.rs`). Damit sind beide Picker, die Vorschau im Ordner-Diff und `Open in Compare Panel` korrekt, ebenso der Schalter `Compare with Local` im Datei-Verlauf.
- **Fehler statt leerer Seite:** Eine unbekannte Revision ergibt `NotFound`, ein Ordner `InvalidPath`. "Datei existiert in der Ref nicht" bleibt eine leere linke Seite (der Toast kommt weiter aus `diffPathAgainstRev`), "Datei lokal geloescht" eine leere rechte Seite.
- **Bewusst nicht geaendert:** `compare_file_revisions` selbst. Es dient auch den Commit-Diffs (`<hash>^` gegen `<hash>`), deren Pfade aus `git diff-tree` stammen und relativ zur Repo-Wurzel sind; dort ist die Aufloesung relativ zur Wurzel richtig, und `<hash>^` eines Wurzel-Commits muss weiter eine leere Seite ergeben. Eine Aenderung an der gemeinsamen Funktion haette diese Faelle gebrochen.
- **Tests:** `compare_revision_with_local_resolves_both_sides_below_a_project_subfolder`, `..._keeps_missing_sides_empty_but_reports_real_errors` (`crates/dc-git/src/repo/tests.rs`); `compare_with_local_reads_the_revision_relative_to_a_project_below_the_toplevel` (`apps/ide/src-tauri/src/git_revision_trust_tests.rs`, ruft den echten IPC-Command); `git.file_diff_pair` mit `compareWithLocal` in `crates/dc-remote-server/tests/remote_e2e.rs`.
- **Nachweis am echten Binary:** `e2e/desktop/git-compare-subfolder-project.spec.ts` oeffnet `<repo>/web` als Projekt, das Repo hat zusaetzlich eine `math.ts` an der Wurzel. Geprueft werden `Compare with Branch or Tag...` und `Compare with Revision...` auf der Datei, der Ordner-Diff mit Vorschau und `Open in Compare Panel` sowie `Show Current Revision`. Die Spec lief zuerst gegen den alten Aufruf und schlug mit genau dem Befund fehl (links `TOP_LEVEL = 'feature'`), danach gruen.

### 5.2 G1 - Binaer- und Groessenschutz im Vergleichspfad

`compare_revision_with_local` prueft beide Seiten: NUL in den ersten 8 KiB oder mehr als 16 MiB (`MAX_REVISION_TEXT_BYTES`, Revision ueber `git cat-file -s`, lokale Datei ueber die Metadaten, jeweils vor dem Laden) ergeben `InvalidInput` mit Klartext statt verlustbehaftetem Text. Die IDE zeigt das als Toast `Could not compare <datei> with <ref>` mit der Meldung als Detail, der Ordner-Diff in der Vorschau. Eine umbenannte Datei, deren alte Fassung binaer ist, meldet der Ordner-Diff ebenfalls (`git.compare.binary`). Tests: `compare_revision_with_local_refuses_binary_and_oversized_sides`, Vitest "refuses a binary side with a clear message ..." und "reports a binary file as such ...", Desktop-Spec (Datei `src/logo.bin`, Datei-Vergleich und Zeile im Ordner-Diff).

### 5.3 G2 - "Local" ist der Plattenstand, nicht der ungespeicherte Puffer

Befund am Code:
- **Oeffnen des Vergleichs** liest die rechte Seite von Platte. Ein offener Puffer mit ungespeicherten Aenderungen bleibt unberuehrt, der Vergleich zeigte dessen Aenderungen aber ohne Hinweis nicht an.
- **Speichern der rechten Seite im Compare-Panel, Desktop:** `FileCompareComponent.saveSideToDisk` schreibt die Datei, `onFileCompareSave` ruft `syncOpenFilesWithDisk`. Fuer einen dirty Puffer oeffnet das den Dialog `File Changed on Disk` (Reload / Overwrite / Keep); nichts wird still ueberschrieben (`workbench-project-files.service.ts`, Zweig `buf.dirty`).
- **Speichern, Browser-Backend:** `onFileCompareSave` lud jeden offenen Puffer der Datei mit dem Compare-Inhalt neu, auch einen dirty Puffer. Dort gingen ungespeicherte Aenderungen still verloren.

Behebung: (1) `openRefDiffInComparePanel` meldet per Warn-Toast `git.toast.compareUnsaved`, wenn die Datei ungespeicherte Aenderungen im Editor hat (gilt fuer Datei-Vergleich und `Open in Compare Panel`). (2) `onFileCompareSave` laedt im Browser-Backend nur noch Puffer ohne ungespeicherte Aenderungen neu; fuer dirty Puffer entscheidet wie am Desktop der Konflikt-Dialog. Tests: "says so when the file has unsaved edits ..." und "never replaces unsaved editor text ..." (`git-compare-actions.spec.ts`, letzterer schlug vor der Aenderung fehl), Desktop-Spec Schritt 1 (Vergleich bei ungespeicherter Aenderung: Hinweis, rechte Seite ohne die Aenderung, Puffer bleibt dirty, Datei unveraendert).

### 5.4 G3 und G4

- **G3:** `git.compareWithRevision` heisst `Compare with Revision...` / `Mit Revision vergleichen...` und gilt in jedem Kontext (`when: 'global'`), wie die beiden neuen Actions.
- **G4, Abweichungen vom Wortlaut des Prompts** (alle begruendet): `revision_ops.rs` statt `log_history.rs` (E1); `apps/tauri-bridge/src/git_revisions.rs` statt `git.rs` (A1, Datei am Cap); die Action-Definitionen stehen in `packages/ui-kit/src/actions/git-actions.ts` statt `action-catalog.service.ts`, weil `031` alle Git-Actions dorthin ausgelagert hat (`action-catalog.service.ts` liegt bei 1.500 Zeilen, `check-i18n.mjs` liest beide Dateien); untracked Dateien ueber `git ls-files` statt Praefix-Filter (E1); `fileHistory` mit `{ branch: 'HEAD' }` (A9).
- **G4, optionale Methoden:** `readFileAtRevision` und `diffPathAgainstRev` waren optional deklariert, obwohl nur `TauriGitBackend` und `InMemoryGitBackend` die Schnittstelle implementieren. Sie sind jetzt Pflichtmethoden; die "unsupported"-Zweige dafuer sind entfernt. Das Objekt-Literal in `usability-and-desktop-audit-wave5.spec.ts` bekommt die zwei Methoden (reine Typ-Anpassung). Der eigene Test "backend without revision support" prueft jetzt das weiterhin optionale `getFileRevisionsDiff`.

### 5.5 Von der Abnahme gemeldete Nebenbefunde (bestaetigt, nicht behoben)

- Projekt unterhalb der Repo-Wurzel: `git status` meldet Pfade relativ zur Wurzel, `applyGitStatusSummary` und der Explorer-Index rechnen relativ zum Projektordner. Geaenderte Dateien werden deshalb nicht markiert, `Show Diff`, `Commit File...` und `Rollback...` bleiben deaktiviert.
- Im Compare-Panel ist `leftReadOnly` nicht gebunden (`workbench-bottom-dock.component.ts`, `workbench-editor-panel-tab.component.ts`); die Revisionsseite laesst sich editieren, hat aber keinen Pfad zum Speichern.
- `pnpm --filter @dev-commander/ide exec vitest run <datei>` scheitert mit `Need to call TestBed.initTestEnvironment() first`; die Specs laufen nur ueber `ng test --include`.

---

## 6. Nachtrag: Abnahme Runde 2

### 6.1 W1 - `Compare with Branch or Tag...` mit den Refs eines echten Klons

- **Ursache:** `gitFullRefName` baute den vollen Ref aus `BranchRef.name`. Das ist `%(refname:short)` und nicht immer der Name unterhalb von `refs/heads|remotes|tags`: Ein Branch und ein Tag gleichen Namens kommen als `heads/feature` und `tags/feature`, und `refs/remotes/origin/HEAD` kuerzt Git 2.51 zu `origin` (der alte Filter `ends_with("/HEAD")` auf dem Kurznamen griff nicht). Mein Vitest-Test pruefte Namen, die das Backend so nie liefert.
- **Behebung:**
  - `BranchRef` hat das neue Feld `full_ref` / `fullRef` aus `%(refname)` (`crates/dc-git/src/models.rs`, `repo/branches_remotes.rs`, generierte IPC-Typen, `GitBackendApi`, Browser-Fake ueber `fakeBranchRef`). `name` bleibt unveraendert, damit die uebrigen Aufrufer (Branch-Baum, Checkout, `dc-ai`-Mentions) sich nicht aendern.
  - `refs/remotes/<remote>/HEAD` wird am vollen Namen gefiltert. Das wirkt fuer alle Aufrufer von `list_branches_and_tags` (`git_branches` in IDE und Standalone, `dc-server`, `dc-ai`-Mentions): Die Phantomzeile `origin` verschwindet ueberall; sonst aendert sich fuer sie nichts.
  - Der Picker zeigt `gitRefDisplayName(ref)` (voller Ref ohne Praefix, also `feature` fuer Branch und Tag, die Spalte `Type` unterscheidet sie), sucht und sortiert danach und meldet den `BranchRef`; der Host uebergibt `ref.fullRef` an Git. `gitFullRefName` ist entfernt.
- **Tests:** `list_branches_and_tags_reports_full_refs_and_skips_remote_head_aliases` und `every_listed_ref_can_be_compared_and_diffed_through_its_full_name` (echter Klon mit `origin/HEAD`, Branch und Tag `feature`, Remote-Branch; jede gelistete Ref durch `compare_revision_with_local`, `read_file_at_revision` und `diff_path_against_rev`), `revision_views_handle_spaces_and_non_ascii_characters_in_paths_and_branch_names`; Vitest "shows a branch and a tag of the same name by their plain name and keeps their full refs apart" (mit `heads/feature` / `tags/feature`, wie das Backend sie liefert) und "compares with the tag when a tag and a branch share their name"; Desktop `e2e/desktop/git-compare-ambiguous-refs.spec.ts` (keine `origin`-Zeile, Datei und Ordner gegen Branch, gleichnamigen Tag und Remote-Branch, jeweils mit dem eigenen Inhalt).
- **Selbst gefunden und behoben:** (1) Eine Remote-Session gegen einen aelteren `dc-server` liefert `BranchRef` ohne `fullRef`; mit einem Pflichtfeld waere dort die gesamte Branch-Liste an der Deserialisierung gescheitert. `full_ref` hat deshalb `#[serde(default)]`, und das Frontend faellt ueber `gitRefArgument` / `gitRefDisplayName` auf den Kurznamen zurueck (Tests `branch_ref_without_full_ref_from_an_older_server_still_deserializes`, "falls back to the short name ..."). (2) `openReadOnlySnapshot` ersetzte einen vorhandenen Revisions-Tab allein nach Titel; `Show Current Revision` auf `b/index.ts` haette den Tab von `a/index.ts` geschlossen. Ersetzt wird jetzt nur bei gleichem Titel und gleichem Hinweistext, und der Hinweis nennt den Pfad statt nur den Dateinamen (Test "keeps the revision tabs of two files with the same name apart").
- **Selbst geprueft, ohne Befund:** Branch- und Dateinamen mit Leerzeichen, Umlauten, `#` und `&` (Rust-Test); Refs mit `/` im Namen; detached HEAD (kein HEAD-Badge, Picker funktioniert); Tags koennen laut Git nicht mit `-` beginnen, und mit vollem Ref beginnt das Argument ohnehin mit `refs/`.

### 6.2 G1 - `Compare with Local` im Datei-Verlauf

`GitFileHistoryTabComponent.fetchDiff` verschluckte Fehler. Seit `compare_revision_with_local` Binaerdateien, Dateien ueber 16 MiB und Ordner ablehnt, stand dort nur noch der Platzhalter "Select a commit on the left ...". Jetzt haelt `diffError` die Meldung und die Diff-Spalte zeigt sie (`role="alert"`). Das fruehere Verhalten fuer diese Faelle (verlustbehafteter Text bzw. die Baumliste eines Ordners als "Datei") wurde bewusst nicht wiederhergestellt. Tests: `git-file-history-compare-local.spec.ts` (Binaerdatei, zu grosse Datei, Ordner-Verlauf; Meldung verschwindet beim Zurueckschalten), Desktop-Spec Schritt 7.

### 6.3 G2 - Hinweis in der Vorschau des Ordner-Diffs

`GitDirectoryDiffDialogComponent` hat den Input `unsavedCheck: (relPath) => boolean | Promise<boolean>`. Beim Laden einer Vorschau fragt der Dialog den Host; bei `true` steht ueber der Vorschau "<datei> has unsaved changes in the editor. The preview shows the saved file." Das Paket `git-browser` kennt weiter keinen Editor; die IDE beantwortet die Frage in `WorkbenchGitCompareDialogsComponent.hasUnsavedEdits` aus den offenen Puffern. Tests: "says when the previewed file has unsaved edits in the host editor", "shows no unsaved hint without a host check" (`git-directory-diff-dialog.spec.ts`), "warns in the directory diff preview when the previewed file has unsaved edits" (`git-compare-actions.spec.ts`), Desktop-Spec Schritt 1.

### 6.4 Weitere bekannte Grenzen

- **Umbenennungen:** Der Revisions-Picker listet ueber `--follow` auch Commits vor einer Umbenennung. Der Vergleich liest die Revision unter dem heutigen Pfad; fuer einen solchen Commit bleibt die linke Seite leer und der Toast meldet "... does not exist in <hash>". Der Ordner-Diff folgt Umbenennungen, der Datei-Vergleich nicht.
- **Tags auf Nicht-Commits** (Tag auf einen Baum oder Blob) werden als "unknown Git revision" gemeldet.
- **Textkodierung:** Revisionen werden als UTF-8 gelesen; andere Kodierungen (Latin-1, UTF-16 ohne NUL im Anfang) erscheinen mit Ersatzzeichen.
- **Label bei gleichnamigem Branch und Tag:** Vergleichs-Label und Toasts nennen beide `feature`; welcher gemeint ist, ergibt sich aus der Auswahl im Picker.

### 6.5 Von der Abnahme gemeldete Nebenbefunde (am Code bestaetigt, nicht behoben)

- `git_file_diff_pair` ohne `compareWithLocal` liest im Unterordner-Projekt relativ zur Repo-Wurzel (`compare_file_revisions`): `Show Diff`, Standard- und Basis-Diff im Datei-Verlauf.
- Ein Puffer mit ungespeicherten Aenderungen plus Fenster-Fokus loest "File Changed on Disk" aus, obwohl die Datei unveraendert ist: `syncRequestedFilesWithDisk` vergleicht den Puffertext mit der Platte statt mit dem letzten bekannten Plattenstand.
- Der Browser-Fake `diffFakePathAgainstRev` ignoriert die Revision (nur `pnpm dev:web`).

## 7. Nachtrag: Abnahme Runde 3 (Abschluss)

Die dritte unabhaengige Abnahme (Stand `55cd989`, Commit-Bereich `bccb5dc..55cd989`) fand keine Luecke gegenueber dem Prompt. Geprueft am echten Tauri-Binary mit eigenen Sonden: alle 12 Refs eines echten Klons (inklusive `origin/HEAD`, gleichnamigem Branch und Tag, Refs mit `/`, annotiertem Tag, detached HEAD), Unterordner-Projekt, Binaer- und Gross-Dateien, fehlende und geloeschte Dateien, ungespeicherte Aenderungen, Revisions-Tab, `Compare with Local` im Datei-Verlauf. Status in `prompts/README.md`: Erledigt.

Von der dritten Abnahme zusaetzlich gemeldete Nebenbefunde (nicht behoben, ausserhalb des Umfangs oder kosmetisch):

- Bei annotierten Tags zeigt die Hash-Spalte des Branch-/Tag-Pickers den Hash des Tag-Objekts; die Hash-Suche findet den Commit-Hash nicht.
- Auf dem Revisions-Tab sind `Disable Read-Only Mode`, `Rename File...` und `Local History` anklickbar, aber wirkungslos.
- Die Fehlermeldung im Ordner-Verlauf nennt den 40-stelligen Hash.
- Der Revisions-Picker laedt hoechstens 200 Commits (so im Prompt verlangt) ohne Hinweis auf das Abschneiden.
- Compare-Panel (von 032 nicht geaendert): Die Revisionsseite ist nicht als read-only gebunden; `effectivePathForSide` kann nach `Swap` oder einem zuvor geoeffneten Dateipaar einen Speicherpfad fuer die Revisionsseite ergeben (nur am Code gesehen).
- Der Checkout im Git-Browser nutzt weiter den Kurznamen (`heads/feature` bei gleichnamigem Tag); nicht am Binary geprueft.
- Nicht geprueft wurden: Windows/Linux lokal, Remote-Workspace am Binary (nur Rust-Test gegen `dc-server`), Sichtpruefung der Dialoge durch einen Menschen, AXE-Lauf ueber die Themes fuer die drei neuen Dialoge.

## 8. Nachtrag: CI nach dem Push (Run 49016935885)

Der erste CI-Lauf nach dem Push war rot. Beide Ursachen wurden lokal nachgestellt (alter Stand scheitert mit der CI-Meldung, neuer Stand gruen) und sind Testfehler, keine Produktfehler:

- **Windows, Rust `every_listed_ref_can_be_compared_and_diffed_through_its_full_name` und Desktop `git-compare-ambiguous-refs.spec.ts`:** Beide Fixtures klonten mit der globalen Git-for-Windows-Voreinstellung `core.autocrlf=true` (CRLF-Arbeitskopie) und setzten erst danach `core.autocrlf=false`. Ab da meldet Git selbst jede Datei als geaendert (`git status` ebenso); die Ordner-Diff-Liste gab das korrekt wieder. Korrektur: `git clone -c core.autocrlf=false`. Nachgestellt mit `GIT_CONFIG_GLOBAL` (globale Datei mit `core.autocrlf = true`). Neuer Produkttest `revision_views_follow_git_line_ending_normalization_with_autocrlf`: Bei konsistentem `autocrlf=true` melden `diff_path_against_rev` und der "identisch"-Hinweis (beruht auf `git diff`) keine Aenderung; der Zeilen-Diff (`str::lines`) behandelt CRLF und LF gleich.
- **macOS, Vitest `next-edit-inline-edit-git-ai.spec.ts` ("AI: Off" statt "AI: No Model"):** Der Angular-Vitest-Runner laeuft mit `isolate: false`; Spec-Dateien eines Workers teilen jsdom und `localStorage`. `usability-and-desktop-audit-wave5.spec.ts` speichert Settings mit `aiInlineCompletionEnabled: false`; lief sie im selben Worker vorher, startete die Next-Edit-Spec mit diesen Settings. Die neuen 032-Specs haben nur die Verteilung der Dateien auf die Worker verschoben. Korrektur in `apps/ide/src/test-setup.ts`: `localStorage`/`sessionStorage` werden vor jeder Spec-Datei geleert. Nachweis: beide Dateien in einem Worker (Vitest-Config `maxWorkers: 1`) alt rot, neu gruen; komplette Suite in einem Worker 646/646.
