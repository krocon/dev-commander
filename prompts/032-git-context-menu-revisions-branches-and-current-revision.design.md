# Design-Dokument: Prompt 032 - Git-Kontextmenue Teil 2 (Compare with Revision, Compare with Branch or Tag, Show Current Revision)

> **Prompt:** `prompts/032-git-context-menu-revisions-branches-and-current-revision.md`
> **Abhaengigkeiten:** `031` liegt samt `.design.md` in `prompts/done/` (geprueft am 2026-12-12).
> **Basis:** `main` auf `bccb5dc`, `git status` sauber, `pnpm check` gruen (vom Orchestrator geprueft).
> **Status:** Design erstellt vor allen Code-Aenderungen.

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
- **A8 - Bundle.** Start-Stand laut Orchestrator: 1.437.187 Bytes Initial-Total. Alle neuen Dialoge liegen hinter genau einem `@defer`-Block, alle Handler in der bereits lazy geladenen `GitContextActionOps`. Eager kommen nur hinzu: zwei Action-Definitionen, drei Menue-Eintraege im Builder, ein Signal plus vier kurze Methoden in der Fassade, ein `@defer`-Block im Modals-Host und eine Methode im Super-Editor.

---

## 2. Entscheidungen

### E1 - Rust-Kern (`crates/dc-git/src/repo/log_history.rs`, `models.rs`)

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

Frontend (`GitBackendApi`, optional wie die uebrigen neueren Methoden, damit bestehende Fakes weiter kompilieren):

```ts
export interface GitFileAtRevision {
  readonly path: string; readonly revision: string; readonly resolvedShortHash: string;
  readonly content: string; readonly isBinary: boolean; readonly byteLen: number;
}
readFileAtRevision?(repoPath: string, revision: string, filePath: string): Promise<GitFileAtRevision>;
diffPathAgainstRev?(repoPath: string, rev: string, path?: string | null, includeUntracked?: boolean): Promise<readonly ChangedFileEntry[]>;
```

Implementiert in `TauriGitBackend` und `InMemoryGitBackend`. Fehlt eine Methode in einem Backend, meldet die IDE das als Fehler, statt etwas vorzutaeuschen.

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
- Laedt beim Oeffnen `fileHistory(repoPath, relPath || '.', 200)`; Zustaende: Laden (`role="status"`), Fehler (`role="alert"`), leer (0 Commits), kein Treffer (Filter), Liste.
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

`GitPickerGrid<T>` kapselt das (Signal `api`, `selectedIndex`, `options`, `onKeydown`, `selected()`), die drei Dialoge teilen es.

### E7 - Schreibgeschuetzter Revisions-Tab (`packages/super-editor`)

Neue Methode `SuperEditorComponent.openReadOnlySnapshot({ title, text, language, hint })`:
- schliesst einen vorhandenen Snapshot-Tab gleichen Titels (erzwungen, ohne History), legt ueber `backend.createBuffer({ title, path: null, text, language, readOnly: true })` einen pfadlosen Puffer an und waehlt ihn aus.
- merkt die Buffer-ID in `lockedSnapshotHints` (Map ID -> Hinweistext). Fuer diese Puffer gilt:
  - `toggleReadOnly` bleibt gesperrt (Hinweis statt Umschalten), der Puffer kann also nie dirty werden;
  - `closeTab` legt sie nicht in die `Reopen Closed Tab`-History;
  - der Schreibschutz-Hinweis nennt die Revision statt der Large-File-Formulierung.
- Kein Pfad -> `Save`, `Save All` und Auto-Save koennen die echte Datei nicht treffen; `saveAllBuffers` ueberspringt `readOnly`-Puffer ohnehin.

Titel: `<fileName> (HEAD:<shortHash>)`.

### E8 - IDE-Verdrahtung (`apps/ide`)

Fassade `WorkbenchGitContextActionsService` (eager, bewusst klein):
- `registerActions`: `git.compareWithRevision` (verlaesst `workbench-git.service.ts`, Ende des HEAD-Stubs), `git.compareWithBranchOrTag`, `git.showCurrentRevision`.
- Signal `compareRequest: GitCompareRequest | null` (eine Union fuer alle drei Dialoge) und die Delegates `onRevisionPicked`, `onRefPicked`, `onDirectoryDiffOpen`, `closeCompareDialog`.

```ts
export type GitCompareRequest =
  | { kind: 'revision'; repoPath; relPath; isDir; label }
  | { kind: 'branchTag'; repoPath; relPath; isDir; label }
  | { kind: 'directoryDiff'; repoPath; relDir; dirLabel; refName; refLabel };
```

`GitContextActionOps` (lazy):
- `compareWithRevision(target)` / `compareWithBranchOrTag(target)`: Ziel aufloesen (bekanntes Git-Repository vorausgesetzt, sonst `git.toast.notARepo`), `compareRequest` setzen.
- `onRevisionPicked(commit)`: Datei -> `openRefFileDiff(root, rel, commit.hash, commit.shortHash)`; Ordner/Wurzel -> `compareRequest = directoryDiff` mit `refName = commit.hash`, `refLabel = commit.shortHash`.
- `onRefPicked(ref)`: wie oben mit der vollen Ref als Git-Argument (`refs/heads/<name>`, `refs/remotes/<name>`, `refs/tags/<name>`, eindeutig auch wenn Branch und Tag gleich heissen) und dem Kurznamen als Label.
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
7. **Volle Ref-Namen als Git-Argument** (`refs/heads/...`), Kurzname nur als Label: eindeutig bei gleichnamigem Branch und Tag.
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
| Vitest | `apps/ide/src/app/git-compare-actions.spec.ts` | `git.compareWithRevision` oeffnet den Picker (kein HEAD-Diff mehr), Datei- und Ordnerpfad nach der Auswahl, Branch-Vergleich mit Toasts (identisch, fehlt in Ref), `Show Current Revision`: Read-Only-Tab mit `HEAD`-Inhalt, Titel `HEAD:<shortHash>`, nicht dirty, Arbeitskopie unveraendert, Binaer-Toast |
| Vitest | `apps/ide/src/app/super-editor-readonly-snapshot.spec.ts` | `openReadOnlySnapshot`: Schreibschutz nicht aufhebbar, kein Dirty-Dialog beim Schliessen, nicht in der Closed-Tab-History |
| Desktop-E2E | `e2e/desktop/git-compare-revisions.spec.ts` | echtes Temp-Repo mit >= 2 Commits und den Branches `main`/`feature`: `Show Current Revision`, `Compare with Revision...`, `Compare with Branch or Tag...` auf Datei und Ordner |
| Desktop-E2E | `e2e/desktop/git-context-menu.spec.ts` | Reihenfolge-Erwartung um die drei neuen Eintraege ergaenzt (das Menue hat laut Prompt drei Eintraege mehr; keine Assertion entfaellt) |
| Gate | `pnpm check` | komplett |

Angepasste Bestandstests: Tests, die die Liste der Menue-Eintraege vollstaendig pruefen (`git-context-menu-builder.spec.ts`, `e2e/desktop/git-context-menu.spec.ts`, ggf. `git-and-local-history.spec.ts` / `webstorm-parity-features.spec.ts`), bekommen die drei neuen Eintraege an der vom Prompt verlangten Stelle. Das ist eine Erweiterung der Erwartung, kein Abschwaechen.
