# Prompt 032: Git-Kontextmenue Teil 2 - Compare with Revision, Compare with Branch or Tag & Show Current Revision

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/angular-22.md`, `.agents/rules/rust-guidelines.md`, `.agents/rules/tauri-monorepo.md`, `docs/architecture.md`, `prompts/AUFTRAG.md`.
> **Prioritaet:** P1 (Inspektions- & Vergleichs-Workflows im Git-Kontextmenue)
> **Abhaengigkeiten:** `031` (muss in `prompts/done/` liegen - baut auf dem gemeinsamen `buildGitContextMenuItems`-Builder und `WorkbenchGitContextActionsService` auf)
> **Groesse:** M
> **Nachfolger:** `033` (Sync, Branching, Stash/Unstash, GitHub/GitLab-Untermenue, Remotes & Clone)
> **Betroffene Bereiche:** `crates/dc-git`, `apps/tauri-bridge`, `apps/ide/src-tauri`, `packages/tauri-adapters`, `packages/ui-kit`, `packages/git-browser`, `packages/super-editor`, `apps/ide`.

---

## 1. Ist-Zustand & Lueckenanalyse (zuerst im Code verifizieren)

Nach Abschluss von Prompt `031` fehlen in der Inspektionsgruppe des `Git >`-Kontextmenues noch drei wichtige WebStorm-/IntelliJ-Befehle fuer Revisions- und Branch-Vergleiche:

1. **`Compare with Revision...` ist aktuell nur ein irrefuehrender HEAD-Stub (`apps/ide/src/app/workbench/services/workbench-git.service.ts:83-85`):**
   - `git.compareWithRevision` existiert bereits im `ActionCatalogService`, ruft aber hart `compareFileWithHead(...)` auf - es gibt keinerlei Revisions-Auswahldialog!
   - Dabei existieren die Backend-Bausteine bereits: `GitRepo::file_history_with_options`, `GitRepo::compare_file_revisions` (`crates/dc-git/src/repo/log_history.rs:353-426`) und `GitBackendApi.getFileRevisionsDiff` (`packages/git-browser/src/git-backend.api.ts:398-402`).
2. **`Compare with Branch or Tag...` fehlt komplett:**
   - Es gibt weder Action-ID, Kontextmenue-Eintrag, Branch-/Tag-Auswahldialog noch einen Ordner-Vergleich gegen eine fremde Revision/Branch (`git diff --name-status --numstat <rev> -- <dir>`).
   - `GitRepo::list_branches_and_tags` und `GitRepo::compare_file_revisions` sind fuer Dateien bereits vorhanden; fuer **Ordner und Repo-Root** fehlt ein schneller geaenderte-Dateien-Diff gegen eine beliebige Git-Ref (`diff_path_against_rev`).
3. **`Show Current Revision` fehlt komplett:**
   - `GitRepo::file_content_at_revision(&self, revision: &str, path: &str)` (`crates/dc-git/src/repo/log_history.rs:476-484`) existiert in Rust bereits (ebenso `file_bytes_at_revision`), ist aber **nicht** als eigenstaendiger Tauri-IPC-Command und nicht in `GitBackendApi` exponiert!
   - Es gibt keine Moeglichkeit, die aktuelle `HEAD`-Version einer geaenderten Datei als schreibgeschuetzten Editor-Tab (ohne Aenderung der Arbeitskopie) zu oeffnen.

---

## 2. Zielbild & Anforderungen

### A. Rust-Core & Tauri IPC (`crates/dc-git`, `apps/tauri-bridge`, `apps/ide/src-tauri`, `packages/tauri-adapters`)

Alle neuen/erweiterten Structs mit `#[derive(ts_rs::TS)]` versehen (`pnpm ipc:types:check`), alle Tauri-Commands `async` + `spawn_blocking` + `require_trusted_workspace(&root)?` (inkl. Remote-Routing analog `git_commands.rs`).

1. **Dateiinhalt an Revision sicher laden (`crates/dc-git/src/repo/log_history.rs`):**
   - Neue Struktur `FileAtRevisionResult { path: String, revision: String, resolved_short_hash: String, content: String, is_binary: bool, byte_len: usize }`.
   - `GitRepo::read_file_at_revision(&self, revision: &str, path: &str) -> DcResult<FileAtRevisionResult>`:
     - Validiert `revision` (`validate_ref_arg`) und `path` (`validate_path_arg`).
     - Loest `resolved_short_hash` ueber `git rev-parse --short <revision>` auf.
     - Nutzt `file_bytes_at_revision(revision, path)` und prueft auf Binaerdaten (z. B. NUL-Byte in den ersten 8 KiB) sowie Groessenlimit (Guardrail analog `dc-core`, keine Multi-100-MB-Strings ueber IPC). Bei Binaerdatei `is_binary: true` und `content: String::new()` statt kaputtem UTF-8-Muell.
2. **Ordner-/Pfad-Diff gegen beliebige Revision (`crates/dc-git/src/repo/staging_worktree.rs` oder `log_history.rs`):**
   - `GitRepo::diff_path_against_rev(&self, rev: &str, path: Option<&str>, include_untracked: bool) -> DcResult<Vec<ChangedFileEntry>>`:
     - Validiert `rev` (`validate_ref_arg`) und optionalen `path` (`validate_path_arg`; `None` oder `Some(".")` = gesamtes Repository).
     - Fuehrt `git diff --name-status -M -z <rev> -- <path>` + `git diff --numstat -M -z <rev> -- <path>` aus und parst mit bestehendem Parser (`parse_commit_changed_files` / `ChangedFileEntry`).
     - Optional (`include_untracked == true`): haengt untracked Dateien unterhalb von `<path>` als `FileStatusKind::Untracked` an (gefiltert ueber Prefix-Match).
3. **Tauri IPC & `GitBackendApi`:**
   - Neue Commands in `apps/tauri-bridge/src/git.rs` und `apps/ide/src-tauri/src/git_commands.rs` (registriert in `lib.rs`, `command_manifest.rs` und `apps/git-browser-app/src-tauri/src/main.rs`):
     - `git_read_file_at_revision(repo_path: String, revision: String, file_path: String) -> DcResult<FileAtRevisionResult>`
     - `git_diff_path_against_rev(repo_path: String, rev: String, path: Option<String>, include_untracked: Option<bool>) -> DcResult<Vec<ChangedFileEntry>>`
   - Methoden in `GitBackendApi` (`packages/git-browser/src/git-backend.api.ts`), `TauriGitBackend` (`packages/tauri-adapters/src/git.ts`) und `InMemoryGitBackend` (`packages/git-browser/src/git-backend.in-memory.ts`).

### B. Gemeinsames `Git >`-Kontextmenue ergaenzen (`packages/ui-kit`)

Im gemeinsamen Builder aus `031` (`buildGitContextMenuItems`) die Inspektionsgruppe (Gruppe 2) exakt gemaess WebStorm-Reihenfolge vervollstaendigen:
1. `Annotate with Git Blame`
2. `Show Diff` (`Cmd+D` / `Ctrl+D` in Explorer/Git)
3. **`Compare with Revision...`** (Icon: `history` oder `git-diff`; deaktiviert bei `!isGitRepo || gitStatus === 'untracked' || gitStatus === 'ignored'`)
4. **`Compare with Branch or Tag...`** (Icon: `git-branch`; deaktiviert bei `!isGitRepo`)
5. `Show History` (+ `Show History for Selection` im Editor)
6. **`Show Current Revision`** (Icon: `file-code` oder `eye`; deaktiviert bei `!isGitRepo || isDir || gitStatus === 'untracked' || gitStatus === 'ignored'`)
7. `Rollback...` (`Alt+Cmd+Z` / `Ctrl+Alt+Z`)

Gilt konsistent fuer **Project Explorer**, **Editor Tab** und **Editor Canvas**!

### C. UI-Dialoge & Flows (`packages/git-browser`, `apps/ide`)

Alle neuen Dialoge als **eigene, modulare Komponenten** in `packages/git-browser/src/` anlegen (Dateigroesse deutlich unter 1.000 Zeilen halten, keine Bloat-Erweiterung von `git-browser.component.ts`!):

1. **`GitRevisionPickerDialogComponent` (`packages/git-browser/src/git-revision-picker-dialog.component.ts`):**
   - Fuer `Compare with Revision...` auf einer **Datei** oder einem **Ordner**.
   - Laedt die Commits fuer den Zielpfad via `gitBackend.fileHistory(repoPath, relPath, 200)` (mit Ladeindikator, Suchfeld nach Hash/Autor/Message, leerem Zustand bei 0 Commits).
   - Zeigt die Commit-Liste in einer **`<dc-data-grid>` (GuiExpert Table)** (`AGENTS.md` 3.4!): Spalten `Hash` (7 Zeichen), `Subject`, `Author`, `Date`.
   - Tastaturnavigation (`ArrowUp`/`ArrowDown`/`Enter` zum Vergleichen, `Escape` zum Schliessen) + Doppelklick.
   - Nach Auswahl einer Revision `commit`:
     - **Bei Datei:** ruft `getFileRevisionsDiff(repo, relPath, { commitHash: commit.hash, compareWithLocal: true })` auf und oeffnet `FileCompareComponent` (`<shortHash>: <fileName>` vs. `Local: <fileName>` mit editierbarer lokaler rechter Seite!).
     - **Bei Ordner / Repo-Root:** oeffnet den `GitDirectoryDiffDialogComponent` (s. u.) fuer `<shortHash>` vs. Working Tree.
2. **`GitBranchTagPickerDialogComponent` (`packages/git-browser/src/git-branch-tag-picker-dialog.component.ts`):**
   - Fuer `Compare with Branch or Tag...` auf einer **Datei** oder einem **Ordner**.
   - Laedt Refs via `gitBackend.listBranchesAndTags(repoPath)`.
   - Suchfeld + Filter-Tabs (`All` / `Local` / `Remote` / `Tags`), zeigt aktuellen `HEAD`-Branch klar mit Badge an.
   - Nach Auswahl eines Branch/Tag `refName`:
     - **Bei Datei:** ruft `getFileRevisionsDiff(repo, relPath, { commitHash: refName, compareWithLocal: true })` auf und oeffnet Side-by-Side Diff (`<refName>: <fileName>` vs. `Local: <fileName>`). Hinweis-Toast, wenn die Datei in `<refName>` identisch ist oder dort nicht existiert (bei Nicht-Existenz trotzdem leere linke Seite im Diff zeigen, damit neue Dateien klar sichtbar sind).
     - **Bei Ordner / Repo-Root:** oeffnet `GitDirectoryDiffDialogComponent` fuer `<refName>` vs. Working Tree.
3. **`GitDirectoryDiffDialogComponent` (`packages/git-browser/src/git-directory-diff-dialog.component.ts`):**
   - Zeigt fuer einen Ordner-Vergleich (gegen Revision, Branch oder Tag) alle geaenderten Dateien aus `diffPathAgainstRev(repo, refName, relDir, true)` in einer **`<dc-data-grid>` (GuiExpert Table)** (Status-Badge `M`/`A`/`D`/`R`/`?`, Pfad, `+add/-del`).
   - Klick oder `Enter` auf eine Zeile laedt den Side-by-Side-Diff (`<refName>` vs. `Local`) direkt im eingebetteten `FileCompareComponent` (oder ueber Button "Open in Compare Panel").
   - Ehrlicher leerer Zustand ("No differences between `<dir>` and `<refName>`"), wenn keine Abweichungen bestehen.
4. **`Show Current Revision` (Read-Only Editor-Tab):**
   - In `WorkbenchGitContextActionsService`: ruft `gitBackend.readFileAtRevision(repoRoot, 'HEAD', relPath)` auf.
   - Bei `isBinary === true`: ehrlicher Info-Toast ("Binary file cannot be displayed as text revision").
   - Bei Textdatei: oeffnet einen **schreibgeschuetzten** virtuellen Editor-Tab in Super-Editor (Titel z. B. `<fileName> (HEAD:<shortHash>)`, `readOnly: true`, korrekte Sprach-Erkennung anhand der Dateiendung fuer Tree-sitter-Highlighting, schreibgeschuetzt ueber bestehenden Per-Buffer-`readOnly`-Mechanismus aus Prompt 064, darf beim Schliessen niemals einen Dirty-Save-Dialog ausloesen und niemals auf die echte Datei auf Platte schreiben!).
5. **ActionCatalog, Keymap & i18n (EN + DE):**
   - Neue Actions in `packages/ui-kit/src/actions/action-catalog.service.ts`:
     - `git.compareWithBranchOrTag` (`Compare with Branch or Tag...`)
     - `git.showCurrentRevision` (`Show Current Revision`)
   - Bestehende Action `git.compareWithRevision` im `WorkbenchGitService` auf den echten `GitRevisionPickerDialogComponent` umstellen (Ende des HEAD-Stubs!).
   - Alle Labels/Dialog-Texte/Toasts zweisprachig in `en-actions.ts`, `de-actions.ts`, `en-workbench.ts`, `de-workbench.ts` (echte deutsche Umlaute, `pnpm i18n:check` gruen).

---

## 3. Verifikation & Abnahmekriterien

- [ ] **Design-Notiz:** `prompts/032-git-context-menu-revisions-branches-and-current-revision.design.md` vor Code-Aenderungen erstellt.
- [ ] **Rust Unit-Tests (`crates/dc-git`):**
  - `read_file_at_revision`: Textdatei an `HEAD` und aelterem Commit-Hash, korrekter `resolved_short_hash`, Binaerdatei-Erkennung (`is_binary == true`), fehlende Datei liefert `DcErrorCode::NotFound`.
  - `diff_path_against_rev`: Datei-Aenderungen in Unterordner gegen Branch/Tag, Isolation gegen Aenderungen ausserhalb des Unterordners, `include_untracked = true` vs. `false`, Ablehnung von ungueltigen Refs (`--option`).
- [ ] **Frontend Vitest-Tests:**
  - `GitRevisionPickerDialogComponent`: Rendert Commits im GuiExpert Grid, Filterung nach Text/Hash, Auswahl emittiert Revision, leerer Zustand bei 0 Commits.
  - `GitBranchTagPickerDialogComponent`: Gruppierung/Filter nach `Local`/`Remote`/`Tags`, Suchfilter, Tastatur-Auswahl.
  - `GitDirectoryDiffDialogComponent`: Rendert geaenderte Dateien im GuiExpert Grid, Klick oeffnet Side-by-Side-Diff, leerer Zustand bei 0 Unterschieden.
  - `Show Current Revision`: Oeffnet Read-Only-Tab mit `HEAD`-Inhalt (veraendert lokale Arbeitskopie nicht, ist nicht dirty, zeigt `HEAD:<shortHash>`).
  - `git.compareWithRevision` oeffnet den echten Revision-Picker (kein direkter HEAD-Stub mehr!).
- [ ] **Real-Tauri-Desktop-Nachweis:**
  - In einem echten Git-Temp-Repo mit mindestens 2 Commits und 2 Branches (`main`, `feature`):
    1. Datei modifizieren -> `Git > Show Current Revision` oeffnet schreibgeschuetzten Tab mit dem alten `HEAD`-Inhalt, waehrend die lokale Datei ihre ungesicherten Aenderungen behaelt.
    2. `Git > Compare with Revision...` zeigt echte Commit-Historie -> Auswahl des ersten Commits oeffnet echten Side-by-Side-Diff.
    3. `Git > Compare with Branch or Tag...` auf Datei **und** auf Ordner gegen `feature` zeigt echte Unterschiede.
- [ ] **Qualitaets-Gate:** `pnpm check` komplett gruen (`boundaries:check`, `ipc:check`, `ipc:types:check`, `icons:check`, `i18n:check`, Format, Lint, Vitest, Build, Rust fmt/clippy/test, `perf:gate`).
- [ ] **Abschluss:** `docs/architecture.md` und `prompts/README.md` aktualisiert; nach Abnahme Prompt + Design-Notiz nach `prompts/done/` verschoben.
