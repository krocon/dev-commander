# Prompt 033: Git-Kontextmenue Teil 3 - Sync (Push/Pull/Fetch), Branching, Stash/Unstash, GitHub/GitLab-Untermenue, Remotes & Clone

> **Vorher lesen:** `.prompts/001-workflow-and-conventions.md`, `AGENTS.md`, `.agents/rules/angular-22.md`, `.agents/rules/rust-guidelines.md`, `.agents/rules/tauri-monorepo.md`, `docs/architecture.md`, `prompts/AUFTRAG.md`.
> **Prioritaet:** P1 (Vollstaendige WebStorm-Paritaet im `Git >`-Kontextmenue & sichere Sync-/Stash-Dialoge)
> **Abhaengigkeiten:** `031` (Pflicht, muss in `prompts/done/` liegen); `032` empfohlen fuer vollstaendige Menue-Reihenfolge (optional auch parallel integrierbar, dann Menue-Positionen sauber zusammenfuehren). Fuer den erweiterten Clone-Dialog mit VCS-Accounts siehe `.prompts/087-clone-repository-dialog-and-vcs-accounts.md`.
> **Groesse:** M-L
> **Betroffene Bereiche:** `crates/dc-git`, `apps/tauri-bridge`, `apps/ide/src-tauri` (inkl. `menu.rs`), `packages/tauri-adapters`, `packages/ui-kit` (inkl. `icon-registry.ts` & `i18n`), `packages/git-browser`, `packages/ide-workbench`, `packages/super-editor`, `apps/ide`, `e2e/desktop`.

---

## 1. Ist-Zustand & Lueckenanalyse (zuerst im Code verifizieren)

Nach `031` und `032` deckt das `Git >`-Kontextmenue alle datei- und revisionsbezogenen Kernaktionen ab, aber die gesamte untere Haelfte des WebStorm-/IntelliJ-`Git >`-Kontextmenues fehlt noch im Kontextmenue (und teilweise fehlen sichere Dialoge):

1. **Sync-Befehle (`Push...`, `Pull...`, `Fetch`) fehlen im Kontextmenue und laufen ohne Dialog:**
   - `git.push` und `git.pull` in `apps/ide/src/app/workbench/services/workbench-git.service.ts:36-47` fuehren direkt `runQuickGitRemoteOp('push' | 'pull')` aus - ohne Remote-/Branch-Vorschau, ohne Anzeige der ausgehenden Commits (`@{u}..HEAD`), ohne `--force-with-lease`/`-u` oder `Merge`/`Rebase`-Auswahl!
   - `Push...`, `Pull...` und `Fetch` erscheinen nicht im `Git >`-Kontextmenue von Explorer, Tab oder Editor.
2. **Merge/Rebase/Branching-Gruppe fehlt im Kontextmenue:**
   - Die Dialoge fuer `Merge...` (`git.openMergeDialog()`), `New Branch...` (`git.openNewBranchFlow()`), `New Tag...` (`git.openCreateTagDialog()`), `Reset HEAD...` (`git.openResetHeadDialog()`) und `Branches...` (`git.focusBranchesPane()`) existieren bereits in `packages/git-browser/src/git-browser.component.ts` und `git-modals.component.ts`, sind aber nicht im `Git >`-Kontextmenue erreichbar!
   - `Rebase...` oeffnet nur den Interactive-Rebase-Tab; ein direkter **Rebase Current Branch Onto...**-Dialog fehlt.
3. **`Stash Changes...` & `Unstash Changes...`:**
   - `git.stash` oeffnet nur den Stash-Tab (kein schneller Modal-Dialog mit `Keep index` / `Include untracked`).
   - `Unstash Changes...` (`git.unstash`) existiert weder im `ActionCatalogService` noch als Dialog mit Stash-Diff-Vorschau (`Apply` / `Pop` / `Drop`).
   - Das Kontextmenue kennt aktuell nicht `stashCount`, sodass `Unstash Changes...` nicht dynamisch deaktiviert werden kann, wenn der Stash-Stack leer ist.
4. **`GitHub >` / `GitLab >` Kaskaden-Untermenue, `Manage Remotes...` & `Clone...`:**
   - `crates/dc-git/src/pr.rs` erkennt bereits GitHub- und GitLab-Remotes, aber es gibt keinen URL-Builder fuer Web-Permalinks zu einer Datei, einem Ordner oder einer markierten Zeilenauswahl (`#L10-L25`).
   - In `packages/ui-kit/src/icons/icon-registry.ts` fehlen Marken-Icons fuer `github` und `gitlab` (`pnpm icons:check` prueft alle verwendeten `DcIconName`-Werte!).
   - `Manage Remotes...` (`git.openManageRemotesDialog()`) und `Clone...` (`git.clone`) fehlen im `Git >`-Kontextmenue.
   - `ContextMenuComponent` (`packages/ui-kit/src/components/context-menu.component.ts`) unterstuetzt bereits beliebig tiefe Kaskaden (`level: 0, 1, 2...`) sowie `max-height: calc(100vh - 16px); overflow-y: auto` - dies muss fuer ein ~23 Eintraege langes `Git >`-Menue mit Level-2-Untermenue (`Git > GitHub > ...`) aktiv getestet werden!
5. **Natives Desktop-`Git`-Menue (`apps/ide/src-tauri/src/menu.rs:438-490`):**
   - Im nativen OS-Menue fehlen mehrere der neuen Git-Aktionen (`Add`, `Show Diff`, `Compare with Revision...`, `Compare with Branch or Tag...`, `Show Current Revision`, `Rollback...`, `Unstash Changes...`, `Manage Remotes...`, `Clone...`).

---

## 2. Zielbild & Anforderungen

### A. Vollstaendige Struktur des `Git >`-Kontextmenues (`buildGitContextMenuItems` in `packages/ui-kit`)

Nach Abschluss von `031` + `032` + `033` entspricht das `Git >`-Untermenue (in Project Explorer, Editor Tab und Editor Canvas) vollstaendig der WebStorm-Struktur inkl. Trennlinien, Icons, Shortcuts und dynamischer Disabled-Logik:

1. **Gruppe 1 - Staging & Commit (`031`):**
   - `Commit File...` / `Commit Directory...` / `Commit...`
   - `Add` (`Alt+Cmd+A` / `Ctrl+Alt+A`, Icon `plus`)
   - `Add to .gitignore` / `Remove from .gitignore` (Icon `eye-off`)
2. **Gruppe 2 - Inspektion, Diff, Verlauf & Rollback (`031` + `032`, `separatorBefore: true`):**
   - `Annotate with Git Blame`
   - `Show Diff` (`Cmd+D` / `Ctrl+D` in Explorer/Git)
   - `Compare with Revision...`
   - `Compare with Branch or Tag...`
   - `Show History` (+ `Show History for Selection` im Editor)
   - `Show Current Revision`
   - `Rollback...` (`Alt+Cmd+Z` / `Ctrl+Alt+Z`)
3. **Gruppe 3 - Remote Sync (`033`, `separatorBefore: true`):**
   - `Push...` (Icon: `upload`, Shortcut: `Shift+Cmd+K` / `Ctrl+Shift+K`, deaktiviert bei `!isGitRepo || !hasRemotes`)
   - `Pull...` (Icon: `download`, deaktiviert bei `!isGitRepo || !hasRemotes`)
   - `Fetch` (Icon: `refresh`, deaktiviert bei `!isGitRepo || !hasRemotes`)
4. **Gruppe 4 - Merge & Rebase (`033`, `separatorBefore: true`):**
   - `Merge...` (Icon: `git-merge`, deaktiviert bei `!isGitRepo`)
   - `Rebase...` (Icon: `git-branch`, deaktiviert bei `!isGitRepo`)
5. **Gruppe 5 - Branches, Tags & Reset (`033`, `separatorBefore: true`):**
   - `Branches...` (Icon: `git-branch`, deaktiviert bei `!isGitRepo`)
   - `New Branch...` (Icon: `plus`, Shortcut: `Alt+Cmd+N` / `Ctrl+Alt+N`, deaktiviert bei `!isGitRepo`)
   - `New Tag...` (Icon: `tag`, deaktiviert bei `!isGitRepo`)
   - `Reset HEAD...` (Icon: `undo`, deaktiviert bei `!isGitRepo`)
6. **Gruppe 6 - Stash (`033`, `separatorBefore: true`):**
   - `Stash Changes...` (Icon: `stash`, deaktiviert bei `!isGitRepo || !repoHasLocalChanges`)
   - `Unstash Changes...` (Icon: `stash`, **deaktiviert bei `!isGitRepo || stashCount === 0`** - exakt wie in der Vorlage!)
7. **Gruppe 7 - Hosting, Remotes & Clone (`033`, `separatorBefore: true`):**
   - **`GitHub >`** (Icon: `github`) bzw. **`GitLab >`** (Icon: `gitlab`) je nach erkanntem Remote-Provider (falls weder GitHub noch GitLab konfiguriert ist, neutral als `Git Hosting >` deaktiviert oder nur `Create Gist...` / Hinweis, kein Fake-Status):
     - `Open on GitHub` / `Open on GitLab` (Icon: `external-link`) - oeffnet die Datei, den Ordner oder das Repo am aktuellen Branch/Commit (inkl. `#Lstart-Lend` bei Editor-Selektion!) im System-Browser.
     - `Copy GitHub Link` / `Copy GitLab Link` (Icon: `copy`) - kopiert den Web-Permalink in die Zwischenablage + Erfolgs-Toast.
     - `Create Pull Request...` / `Create Merge Request...` (Icon: `git-pull-request`, `separatorBefore: true`) - oeffnet PR-/MR-Erstellung im Git-Browser.
     - `View Pull Requests` / `View Merge Requests` (Icon: `git-pull-request`) - oeffnet den `prs`-Tab im Git-Browser.
     - `Create Gist...` (Icon: `share`, `separatorBefore: true`, deaktiviert bei Ordnern) - ruft bestehendes `openCreateGistModal(...)` auf.
   - `Manage Remotes...` (Icon: `network`, deaktiviert bei `!isGitRepo`)
   - `Clone...` (Icon: `download`, **immer aktiv**, auch ohne offenes Git-Repository! Delegiert an `git.clone`, sodass nach Umsetzung von `.prompts/087` automatisch der volle Clone-Repository-Dialog aufgeht).

### B. Rust-Core & Tauri IPC (`crates/dc-git`, `apps/tauri-bridge`, `apps/ide/src-tauri`, `packages/tauri-adapters`)

Alle neuen Typen mit `#[derive(ts_rs::TS)]`, alle Commands `async` + `spawn_blocking` + `require_trusted_workspace(&root)?`.

1. **Outgoing Commits & Push-Vorschau (`crates/dc-git/src/repo/branches_remotes.rs`):**
   - `GitRepo::outgoing_commits(&self, remote: Option<&str>, branch: Option<&str>, limit: usize) -> DcResult<Vec<CommitEntry>>`:
     - Ermittelt Commits in `<remote>/<branch>..HEAD` (oder `@{u}..HEAD`, bzw. wenn noch kein Upstream existiert, die letzten `limit` Commits auf `HEAD` mit Flag `has_upstream: false` in einer kleinen Struct `PushPreview { branch, remote, remote_branch, has_upstream, commits }`).
2. **Stash-Erweiterungen (`crates/dc-git/src/repo/staging_worktree.rs`):**
   - `stash_push_with_options(&self, message: Option<&str>, include_untracked: bool, keep_index: bool) -> DcResult<()>` (bestehendes `stash_push` bleibt als kompatibler Wrapper erhalten).
   - `stash_show_patch(&self, index: usize) -> DcResult<String>` (`git stash show -p --no-color stash@{index}` fuer die Diff-Vorschau im Unstash-Dialog).
3. **Hosting-Link-Builder (`crates/dc-git/src/hosting_links.rs`, re-exportiert in `crates/dc-git/src/lib.rs`):**
   - Reine, 100 % unit-testbare URL-Logik (keine Netzwerkaufrufe noetig!):
     - Parst HTTPS (`https://github.com/owner/repo.git`), SSH (`ssh://git@github.com/owner/repo.git`) und SCP (`git@github.com:owner/repo.git`) fuer GitHub, GitHub Enterprise (Custom Host) und GitLab (inkl. Nested Groups wie `gitlab.com/org/sub/repo.git`).
     - Rejectet gefaehrliche/nicht-HTTP(S)-Schemas fuer den Browser-Export (nur `https://` oder explizites `http://` bei lokalen Self-Hosted-Instanzen; niemals `javascript:`, `file:`, `ext::`).
     - `GitRepo::build_remote_web_url(&self, rel_path: Option<&str>, is_dir: bool, start_line: Option<usize>, end_line: Option<usize>, prefer_commit_sha: bool) -> DcResult<RemoteWebLink>`:
       - GitHub Datei: `https://<host>/<owner>/<repo>/blob/<ref>/<encoded_path>#L<start>-L<end>`
       - GitHub Ordner: `https://<host>/<owner>/<repo>/tree/<ref>/<encoded_path>`
       - GitLab Datei: `https://<host>/<group>/<repo>/-/blob/<ref>/<encoded_path>#L<start>-<end>`
       - GitLab Ordner: `https://<host>/<group>/<repo>/-/tree/<ref>/<encoded_path>`
       - URL-Encoding einzelner Pfadsegmente (Leerzeichen, `#`, `?`, Unicode) sauber testen!
   - Leichtgewichtiger Repo-Kontext-Query `GitRepo::context_summary(&self) -> DcResult<GitRepoContextSummary>`:
     - Liefert `{ is_git_repo, branch, head_short_hash, stash_count, remote_count, hosting_provider: Option<PullRequestProvider>, has_local_changes }` in einem schnellen Aufruf fuer das Kontextmenue (wird nach Git-Operationen gecacht/aktualisiert, damit Rechtsklick latenzfrei bleibt!).
4. **Tauri IPC & Adapter:**
   - Neue Commands in `apps/tauri-bridge/src/git.rs` und `apps/ide/src-tauri/src/git_commands.rs` (registriert in `lib.rs`, `command_manifest.rs`, `apps/git-browser-app/src-tauri/src/main.rs`):
     - `git_push_preview(repo_path: String, remote: Option<String>, branch: Option<String>) -> DcResult<PushPreview>`
     - `git_stash_show_patch(repo_path: String, index: usize) -> DcResult<String>`
     - `git_stash_push_options(repo_path: String, message: Option<String>, include_untracked: bool, keep_index: bool) -> DcResult<()>` (oder bestehendes `git_stash_push` um optionales `keep_index: Option<bool>` erweitern)
     - `git_build_remote_web_url(repo_path: String, rel_path: Option<String>, is_dir: bool, start_line: Option<usize>, end_line: Option<usize>, prefer_commit_sha: Option<bool>) -> DcResult<RemoteWebLink>`
     - `git_repo_context_summary(repo_path: String) -> DcResult<GitRepoContextSummary>`
   - Ergaenzungen in `GitBackendApi`, `TauriGitBackend` und `InMemoryGitBackend`.

### C. Neue modulare Dialoge (`packages/git-browser/src/`) & UI-Kit-Icons

Jeden Dialog als schlanke eigene Standalone-Komponente anlegen (keine Datei ueber 1.000 Zeilen, ausschliesslich `--dc-*` Tokens, Focus-Trap, `Escape`, WCAG AA, EN/DE i18n):

1. **`GitPushDialogComponent` (`packages/git-browser/src/git-push-dialog.component.ts`):**
   - Zeigt aktuellen Branch -> Remote-Auswahl + Zielbranch, Liste der ausgehenden Commits (aus `pushPreview`, mit leerem Hinweis "Everything up-to-date", falls 0 ausgehende Commits), Checkbox `Set upstream (-u)` (automatisch aktiv, wenn `!hasUpstream`), Checkbox `Force push (--force-with-lease)` (mit Warnbadge).
   - Startet `gitBackend.push(...)`, zeigt Fortschritt/Fehler sauber an, aktualisiert Git-Status & Toast.
2. **`GitPullDialogComponent` (`packages/git-browser/src/git-pull-dialog.component.ts`):**
   - Remote-Auswahl, Branch-Auswahl (aus `listBranchesAndTags` gefiltert nach Remote), Strategie (`Merge`, `Rebase (--rebase)`).
   - Nach `gitBackend.pull(...)`: synchronisiert geoeffnete Editor-Dateien von Platte (`syncOpenFilesWithDisk`), aktualisiert Git-Status & Toast.
3. **`GitRebaseDialogComponent` (`packages/git-browser/src/git-rebase-dialog.component.ts`):**
   - Schnelle Branch-/Ref-Auswahl fuer `git rebase <onto>` + Link/Button "Open Interactive Rebase..." fuer den bestehenden Interactive-Rebase-Tab.
   - Bei Konflikten: klarer Hinweis mit direktem Sprung in die Konfliktloesung / 3-Wege-Merge.
4. **`GitStashDialogComponent` & `GitUnstashDialogComponent` (`packages/git-browser/src/git-stash-dialogs.component.ts`):**
   - **Stash Changes...:** Message-Input, Checkboxen `Include untracked (-u)` und `Keep index (--keep-index)`. Aktualisiert `stashCount` und offene Editor-Buffer nach Erfolg.
   - **Unstash Changes...:** Liste aller Stash-Eintraege (`stash@{0}`...), bei Auswahl Anzeige des Stash-Diffs via `stashShowPatch(repo, index)`. Aktionen `Apply`, `Pop` und `Drop` (mit Bestaetigung bei Drop). Synchronisiert geoeffnete Dateien von Platte und aktualisiert `stashCount`.
5. **Icons & i18n (`packages/ui-kit`):**
   - In `packages/ui-kit/src/icons/icon-registry.ts`: Offline-SVG-Icons `github` und `gitlab` hinzufuegen (rein deklarative Primitives/Paths, konsistent mit `pnpm icons:check`).
   - Neue Action-IDs in `ActionCatalogService`: `git.unstash`, `git.openOnHosting`, `git.copyHostingLink`.
   - Alle Labels, Tooltips, Dialog-Titel, Buttons und Toasts zweisprachig in `packages/ui-kit/src/i18n/catalogs/en-*.ts` und `de-*.ts` (mit echten deutschen Umlauten `ä`, `ö`, `ü`, `ß`).
6. **Natives Desktop-`Git`-Menue (`apps/ide/src-tauri/src/menu.rs`):**
   - Das native OS-`Git`-Menue um die neuen Kern-Action-IDs ergaenzen (`git.add`, `git.showDiff`, `git.compareWithRevision`, `git.compareWithBranchOrTag`, `git.showCurrentRevision`, `git.rollback`, `git.unstash`, `git.manageRemotes`, `git.clone`), mit sauberer englischer und deutscher Beschriftung (echte Umlaute in `menu.rs` per `AGENTS.md` 3.7).
   - Sicherstellen, dass jede neue Menue-ID in `apps/ide` einen registrierten Handler im `ActionCatalogService` besitzt (`pnpm ipc:check` / Menue-Handler-Tests gruen!).

---

## 3. Verifikation & Abnahmekriterien

- [ ] **Design-Notiz:** `prompts/033-git-context-menu-sync-branching-stash-and-hosting.design.md` vor Code-Aenderungen erstellt.
- [ ] **Rust Unit-Tests (`crates/dc-git`):**
  - `outgoing_commits` / `push_preview` (mit Upstream, ohne Upstream, bei 0 ausgehenden Commits).
  - `stash_push_with_options` (inkl. `keep_index = true` und `include_untracked = true`) + `stash_show_patch`.
  - `hosting_links`: GitHub HTTPS/SSH/SCP, GHE Custom Host, GitLab Nested Groups, Datei vs. Ordner, einzelne Zeile vs. Zeilenbereich, Pfad-Encoding (Leerzeichen/`#`), Ablehnung ungueltiger Protokolle.
  - `context_summary`: korrektes `stash_count`, `remote_count`, `hosting_provider`, Nicht-Git-Verzeichnis gibt `is_git_repo: false` ohne Fehler.
- [ ] **Frontend Vitest-Tests:**
  - Vollstaendiger `buildGitContextMenuItems`-Test: alle 7 Gruppen inkl. Trennlinien, `Unstash Changes...` disabled bei `stashCount === 0` und enabled bei `stashCount > 0`, `GitHub >` vs. `GitLab >` Level-2-Untermenue, `Push...`/`Pull...`/`Fetch` disabled ohne Remotes, `Clone...` immer aktiv.
  - `ContextMenuComponent`: Scrollbarkeit des vollen `Git >`-Menues bei kleinem Viewport (`768px` Hoehe) + Tastaturnavigation bis in Level-2 (`Git > GitHub > Open on GitHub`, `ArrowRight`/`ArrowLeft`/`Escape`).
  - Unit-Tests fuer `GitPushDialogComponent`, `GitPullDialogComponent`, `GitRebaseDialogComponent`, `GitStashDialogComponent` und `GitUnstashDialogComponent` (inkl. Focus-Trap, `Escape`, Disk-Sync-Aufruf).
  - `menu.rs`-Parity-Test: alle neuen nativen `Git`-Menuepunkte sind in `ActionCatalogService` registriert und auf EN/DE uebersetzt.
- [ ] **Real-Tauri-Desktop-E2E (`e2e/desktop/git-context-menu.spec.ts`):**
  - Echter Desktop-Test gegen ein temporaer angelegtes lokales Git-Repo mit lokalem Bare-Remote (`git init --bare`) und GitHub-Remote-URL:
    1. Neuen untracked Ordner `site/index.html` anlegen -> Rechtsklick `site` -> `Git > Add` -> `git status` zeigt `A  site/index.html`.
    2. `Git > Commit Directory...` -> Commit ausfuehren -> `git log -1` bestaetigt Commit.
    3. `Git > Push...` Dialog zeigt ausgehenden Commit -> Push gegen Bare-Remote erfolgreich.
    4. Datei aendern -> `Git > Show Diff`, `Git > Show Current Revision` (Read-Only-Tab), `Git > Compare with Revision...`, `Git > Stash Changes...` -> danach ist `Git > Unstash Changes...` aktiv -> `Pop` stellt Aenderung wieder her -> `Git > Rollback...` setzt sauber zurueck.
    5. `Git > GitHub > Copy GitHub Link` kopiert gueltige `https://github.com/.../blob/...`-URL.
- [ ] **Qualitaets-Gate:** `pnpm check` komplett gruen (inkl. `boundaries:check`, `ipc:check`, `ipc:types:check`, `icons:check`, `i18n:check`, Format, Lint, Vitest, Build, `cargo fmt`, `cargo clippy -D warnings`, `cargo test`, `perf:gate`).
- [ ] **Abschluss:** `docs/architecture.md` und `prompts/README.md` aktualisiert; nach Abnahme Prompt + Design-Notiz nach `prompts/done/` verschoben.
