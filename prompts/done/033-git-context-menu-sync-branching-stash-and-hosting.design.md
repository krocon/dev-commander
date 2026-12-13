# Design-Dokument: Prompt 033 - Git-Kontextmenue Teil 3 (Sync, Branching, Stash/Unstash, GitHub/GitLab, Remotes & Clone)

> **Prompt:** `prompts/033-git-context-menu-sync-branching-stash-and-hosting.md`
> **Abhaengigkeiten:** `031` und `032` liegen samt `.design.md` in `prompts/done/` (geprueft am 2026-12-13).
> **Basis:** `main` auf `6d62f35`, `git status` sauber, `pnpm check` gruen (vom Orchestrator geprueft), Initial-Bundle 1.439.965 Bytes.
> **Status:** Design vor allen Code-Aenderungen. Abschnitt "Nachtrag" folgt nach der Umsetzung.

---

## 1. Ist-Zustand: Verifikation von Abschnitt 1 des Prompts

| # | Befund im Prompt | Ergebnis der Pruefung im Code |
|---|---|---|
| 1 | `git.push`/`git.pull` laufen ohne Dialog | Bestaetigt: `workbench-git.service.ts:36-47` -> `runQuickGitRemoteOp('push' \| 'pull' \| 'fetch')`. Keine Vorschau, keine Optionen. `git.updateProject` laeuft ebenso direkt (`pullRebase`). |
| 1 | Push/Pull/Fetch fehlen im `Git >`-Menue | Bestaetigt: `buildGitContextMenuItems` (`packages/ui-kit/src/menus/git-context-menu.helper.ts`) endet mit `Rollback...`. |
| 2 | Merge/Branches/New Branch/New Tag/Reset HEAD existieren im Git-Browser | Bestaetigt: `git-browser.component.ts:613-660` (`openNewBranchFlow`, `focusBranchesPane`, `openCreateTagDialog`, `openMergeDialog`, `openResetHeadDialog`), Actions in `workbench-git.service.ts:48-63`. Nicht im Kontextmenue. |
| 2 | Rebase oeffnet nur den Interactive-Rebase-Tab | Bestaetigt: `git.rebase` -> `openGitSection('rebase')`. `GitRepo::rebase(upstream)` (konfliktbewusst, `MergeBranchResult`) und `GitBackendApi.rebase?` existieren, haben aber keinen Dialog. |
| 3 | Stash nur als Tab, kein `Unstash`, kein `stashCount` im Menue | Bestaetigt: `git.stash` -> `openGitSection('stash')`; keine Action `git.unstash`; `GitContextMenuTarget.stashCount` ist als "reserviert" deklariert, wird aber von keinem Aufrufer gefuellt. `keep_index` gibt es weder im Kern noch im IPC. |
| 4 | Kein Web-Link-Builder | Bestaetigt: `crates/dc-git/src/pr.rs:121` erkennt den Anbieter nur per Teilstring (`github.com` / `gitlab`) ueber `git remote -v`; kein Parser fuer Owner/Repo, kein Permalink. |
| 4 | Icons `github`/`gitlab` fehlen | Bestaetigt (`icon-registry.ts`). Zusaetzlich: die Datei steht mit 1.112 Zeilen 1 Zeile unter ihrem Cap (1.113). |
| 4 | `Manage Remotes...`/`Clone...` fehlen im Menue | Bestaetigt. `git.clone` oeffnet heute das Terminal mit einem Hinweis-Toast (`openWelcomeClone`); der echte Dialog ist `034`. |
| 4 | `ContextMenuComponent` kann Kaskaden und scrollt | Bestaetigt: `.dc-context-menu { max-height: calc(100vh - 16px); overflow-y: auto }`, Tastatur `ArrowRight`/`ArrowLeft`/`Escape` ueber `level`. Ein Test fuer ein Menue dieser Laenge fehlt. |
| 5 | Natives `Git`-Menue unvollstaendig | Bestaetigt: `apps/ide/src-tauri/src/menu.rs:438-478` hat 10 Eintraege; es fehlen genau die im Prompt genannten 9 IDs (`git.unstash` existiert noch nicht). Der Rust-Test erwartet `total_items == 69`. Es gibt keinen Test, der prueft, dass jede native Menue-ID eine Action mit Handler hat. |

### Abweichungen und Ergaenzungen gegenueber dem Prompt

- **A1 - Dateien am Cap.** `apps/tauri-bridge/src/git.rs` 1.401/1.402, `packages/git-browser/src/git-backend.in-memory.ts` 987/1.000, `icon-registry.ts` 1.112/1.113, `export_ipc_types.rs` 2.948/2.957, `project-explorer.service.ts` 1.370/1.377, `git-browser.component.ts` 991/1.000, `crates/dc-remote-server/src/handlers_dev_tools.rs` 912. Folge: neue Bridge-Commands in `apps/tauri-bridge/src/git_sync.rs` (dorthin wandert auch `git_stash_push`, das einen Parameter bekommt), neue IDE-Commands in `apps/ide/src-tauri/src/git_sync_commands.rs`, neue Remote-Handler in `crates/dc-remote-server/src/handlers_git_sync.rs`, Fake-Logik in `git-backend.in-memory-sync.ts` (die Klasse bekommt nur Delegates; reicht der Platz nicht, wandert vorhandene Hilfslogik in die Helper-Datei), Marken-Icons in einer kompakten Schreibweise mit einer frei gemachten Zeile. Kein Cap wird angehoben.
- **A2 - Stash-Optionen ueber den bestehenden Command.** Der Prompt erlaubt beides; `git_stash_push` bekommt `keep_index: Option<bool>`, statt eines zweiten Commands. Im Kern gibt es wie verlangt `stash_push_with_options`, `stash_push` bleibt kompatibler Wrapper.
- **A3 - Create Pull Request / Merge Request.** Der Git-Browser hat keine PR-Erstellungsansicht (nur die KI-Beschreibung); eine echte Erstellung ueber `gh`/`glab` braeuchte Konten (`035`). `Create Pull Request...` oeffnet deshalb die Erstellungsseite des Anbieters im System-Browser (`<repo>/compare/<branch>?expand=1` bzw. `<repo>/-/merge_requests/new?merge_request[source_branch]=<branch>`), reine URL-Logik ohne Netzwerk und ohne Konto. Ohne Upstream des aktuellen Branches meldet ein Hinweis "Push the branch first". `View Pull Requests` oeffnet wie verlangt den `prs`-Tab des Git-Browsers.
- **A4 - Neutrales Hosting-Untermenue.** Ohne GitHub/GitLab-Remote heisst das Untermenue `Git Hosting >` und enthaelt einen deaktivierten Hinweis "No GitHub or GitLab remote" plus `Create Gist...` (der Gist-Pfad haengt nicht am Remote). Kein Fake-Link.
- **A5 - GitHub Enterprise.** Ein Host gilt als GitHub, wenn er `github.com` ist oder `github` als Namensteil enthaelt (`github.example.com`), als GitLab bei `gitlab` im Host. Andere Self-Hosted-Hosts werden nicht geraten (neutrales Menue). Der URL-Builder selbst nimmt den Anbieter als Parameter; GHE mit beliebigem Host ist damit unit-getestet.
- **A6 - Sync-IPC in Remote-Sessions.** `git_push_preview`, `git_build_remote_web_url` und `git_repo_context_summary` werden wie ihre Nachbarn `git_push`/`git_pull`/`git_fetch`/`git_status` an `dc-server` geroutet. `git_stash_show_patch` und der erweiterte `git_stash_push` bleiben wie `git_stash_list/pop/apply/drop` lokal (Altbestand ohne Remote-Routing; Nebenbefund).

---

## 2. Entscheidungen

### E1 - Rust-Kern (`crates/dc-git`)

Neue Typen in `models.rs` (`#[derive(ts_rs::TS)]`, camelCase):

```rust
pub struct PushPreview {
    pub branch: Option<String>,        // aktueller lokaler Branch, None bei detached/unborn
    pub detached: bool,
    pub remote: Option<String>,        // Ziel-Remote (Argument, Upstream, origin, erster)
    pub remote_branch: Option<String>, // Ziel-Branch auf dem Remote
    pub has_upstream: bool,            // aktueller Branch hat konfigurierten Upstream
    pub remote_branch_exists: bool,    // refs/remotes/<remote>/<remote_branch> existiert
    pub commits: Vec<CommitEntry>,     // ausgehende Commits, neueste zuerst
    pub truncated: bool,               // mehr als `limit` ausgehende Commits
}
pub struct GitRepoContextSummary {
    pub is_git_repo: bool, pub branch: Option<String>, pub head_short_hash: Option<String>,
    pub stash_count: usize, pub remote_count: usize,
    pub hosting_provider: Option<PullRequestProvider>, pub has_local_changes: bool,
}
pub struct RemoteWebLink {
    pub url: String,            // fertiger Link (Datei/Ordner/Repo)
    pub repo_url: String,       // https://<host>/<owner>/<repo>
    pub provider: PullRequestProvider,
    pub remote: String,
    pub git_ref: String,        // Branch-Name oder voller Commit-Hash im Link
    pub ref_is_commit: bool,
    pub upstream_branch: Option<String>, // Branch auf dem Remote (fuer PR/MR-Links)
}
```

`hosting_links.rs` (rein, keine Prozesse):
- `parse_remote_url(url) -> DcResult<ParsedRemote { scheme: "https" | "http", host, path_segments }>`: HTTPS/HTTP (Benutzer-/Token-Anteil `user:token@` wird verworfen und nie in einen Link uebernommen, Port bleibt), `ssh://[user@]host[:port]/path` (SSH-Port faellt weg, Web-Link immer `https`), `git+ssh://`, SCP `[user@]host:path`. `.git` und `/` am Ende werden entfernt. Abgelehnt mit `InvalidInput`: jedes andere Schema (`file:`, `ext::`, `javascript:`, `git://`), lokale Pfade, Hosts mit anderen Zeichen als `[A-Za-z0-9.-]` (+ `:port`), leere Segmente, `.`/`..`.
- `provider_for_host(host) -> Option<PullRequestProvider>` (A5).
- `build_web_url(remote, provider, target)`: Repo-Basis `<scheme>://<host>/<segmente>`; GitHub verlangt genau zwei Segmente, GitLab mindestens zwei (Nested Groups). Datei: GitHub `/blob/<ref>/<pfad>#L<a>-L<b>` (`#L<a>` bei einer Zeile), GitLab `/-/blob/<ref>/<pfad>#L<a>-<b>`; Ordner `/tree/<ref>/<pfad>` bzw. `/-/tree/<ref>/<pfad>`; Repo-Wurzel `/tree/<ref>` bzw. `/-/tree/<ref>`. Ref und Pfad werden segmentweise prozentkodiert (alles ausser `A-Za-z0-9-._~`, UTF-8-Bytes), `/` bleibt Trenner.

`GitRepo` (neues Modul `repo/sync_ops.rs`, Stash in `staging_worktree.rs` wie im Prompt):
- `push_preview(remote, branch, limit)`: Branch ueber `symbolic-ref -q --short HEAD`; Upstream ueber `branch.<b>.remote` / `branch.<b>.merge` (robust bei `/` im Remote-Namen). Remote: Argument > Upstream-Remote > `origin` > erster Remote > `None`. Ziel-Branch: Argument > Upstream-Branch (wenn gleicher Remote) > lokaler Name. Existiert `refs/remotes/<remote>/<ziel>`: Commits `<ref>..HEAD`; sonst `HEAD --not --remotes=<remote>` (was der Remote noch nicht kennt; bei einem leeren Remote alle Commits). Grenze `limit` (+1 zum Erkennen von `truncated`). Unborn HEAD: leere Liste ohne Fehler.
- `outgoing_commits(remote, branch, limit)` = `push_preview(...).commits`.
- `context_summary()`: `rev-parse --is-inside-work-tree` scheitert -> `is_git_repo: false` ohne Fehler (nur ein Fehler beim Starten von `git` selbst wird gemeldet). Danach Branch, Kurz-Hash (unborn -> `None`), `stash list` (Anzahl), `remote -v` (Anzahl der Namen, Anbieter des bevorzugten Remotes: Upstream-Remote > `origin` > erster), `status --porcelain=v1 -unormal` (nicht leer -> `has_local_changes`).
- `build_remote_web_url(rel_path, is_dir, start_line, end_line, prefer_commit_sha)`: Remote wie oben, aber nur einer mit erkanntem Anbieter; keiner -> `InvalidInput` ("No GitHub or GitLab remote"). Pfad relativ zu `self.root` (Projektordner), validiert wie `normalize_pathspecs`, dann mit `rev-parse --show-prefix` auf den Repo-Toplevel umgerechnet (Checkliste A1). Ref: `prefer_commit_sha == false` und Upstream auf diesem Remote -> Upstream-Branch-Name; sonst voller `HEAD`-Hash (unborn -> `NotFound`). Zeilen nur fuer Dateien, `start >= 1`, `end >= start`.
- `stash_push_with_options(message, include_untracked, keep_index)`; `stash_push` delegiert.
- `stash_show_patch(index)`: `git stash show -p --no-color --no-ext-diff --no-textconv --include-untracked stash@{n}`; ungueltiger Index -> `NotFound`. Mehr als 1 MiB Patch wird an einer Zeichengrenze gekuerzt und mit einer klar markierten Schlusszeile versehen (AGENTS.md 3.1: keine unbegrenzten Daten ueber IPC).
- Push wird vom Dialog mit vollem Refspec `refs/heads/<lokal>:refs/heads/<ziel>` aufgerufen (eindeutig bei gleichnamigem Tag, Checkliste A2); `GitRepo::push` bleibt unveraendert.

### E2 - IPC-Vertraege

| Command | Argumente | Rueckgabe | Trust / Routing |
|---|---|---|---|
| `git_push_preview` | `repoPath`, `remote?`, `branch?`, `limit?` | `PushPreview` | `require_trusted_workspace`, Remote `git.push_preview` |
| `git_repo_context_summary` | `repoPath` | `GitRepoContextSummary` | `require_trusted_workspace`, Remote `git.repo_context_summary` |
| `git_build_remote_web_url` | `repoPath`, `relPath?`, `isDir`, `startLine?`, `endLine?`, `preferCommitSha?` | `RemoteWebLink` | `require_trusted_workspace`, Remote `git.build_remote_web_url` |
| `git_stash_show_patch` | `repoPath`, `index` | `string` | `require_trusted_workspace` |
| `git_stash_push` (erweitert) | `+ keepIndex?` | `void` | unveraendert |

Alle `async` + `spawn_blocking`. Verdrahtung: `git_sync_commands.rs` (IDE), `lib.rs`, `command_manifest.rs`; Standalone `apps/tauri-bridge/src/git_sync.rs`, `apps/git-browser-app/src-tauri/src/main.rs` + `command_manifest.rs`; alle vier in `DANGEROUS_COMMANDS`; Typen in `export_ipc_types.rs` -> `pnpm ipc:types:generate`. Remote-Handler in `crates/dc-remote-server/src/handlers_git_sync.rs` mit `require_trusted`.

`GitBackendApi` (Pflichtmethoden, Tauri-Adapter und In-Memory-Backend):

```ts
pushPreview(repoPath, options?: { remote?; branch?; limit? }): Promise<GitPushPreview>;
repoContextSummary(repoPath): Promise<GitRepoContextSummary>;
buildRemoteWebUrl(repoPath, request: GitRemoteWebUrlRequest): Promise<GitRemoteWebLink>;
stashShowPatch(repoPath, index): Promise<string>;
stashPush(repoPath, message?, includeUntracked?, keepIndex?): Promise<void>; // erweitert
```

### E3 - Menue-Builder (`git-context-menu.helper.ts`)

`GitContextMenuTarget` bekommt `remoteCount`, `repoHasLocalChanges` (neben den schon reservierten `stashCount`, `hostingProvider`). Neue Befehle: `push`, `pull`, `fetch`, `merge`, `rebase`, `branches`, `newBranch`, `newTag`, `resetHead`, `stash`, `unstash`, `openOnHosting`, `copyHostingLink`, `createPullRequest`, `viewPullRequests`, `createGist`, `manageRemotes`, `clone`. Gruppen und Regeln genau nach Prompt 2.A (Gruppen 3-7 je mit `separatorBefore`):

| Eintrag | Icon | aktiv, wenn |
|---|---|---|
| Push... (`Shift+Cmd+K`) / Pull... / Fetch | `upload` / `download` / `refresh` | `isGitRepo && remoteCount > 0` |
| Merge... / Rebase... | `git-merge` / `git-branch` | `isGitRepo` |
| Branches... / New Branch... (`Alt+Cmd+N`) / New Tag... / Reset HEAD... | `git-branch` / `plus` / `tag` / `undo` | `isGitRepo` |
| Stash Changes... | `stash` | `isGitRepo && repoHasLocalChanges` |
| Unstash Changes... | `stash` | `isGitRepo && stashCount > 0` |
| GitHub > / GitLab > / Git Hosting > | `github` / `gitlab` / `globe` | Untermenue immer bedienbar (A4) |
| - Open on GitHub / Copy GitHub Link | `external-link` / `copy` | `isGitRepo` (Link-Builder meldet Fehler ehrlich) |
| - Create Pull Request... / View Pull Requests (`separatorBefore`) | `git-pull-request` | `isGitRepo` |
| - Create Gist... (`separatorBefore`) | `share` | `!isDir` |
| Manage Remotes... | `network` | `isGitRepo` |
| Clone... | `download` | immer |

IDs: `explorer.gitPush` / `tab.git.push` / `ed.git.push` usw., Untermenue `explorer.gitHosting` / `tab.git.hosting` / `ed.git.hosting`. Shortcuts aus der Keymap (`git.push`, `git.newBranch`) ueber `gitMenuShortcuts`.

Transport: Damit die Unions `ProjectExplorerActionKind` und `EditorTabActionKind` nicht um 18 Werte wachsen, laufen alle 033-Befehle als **ein** Ereignis `gitCommand` mit dem Befehlsnamen als `payload` (Explorer und Editor tragen `payload` bereits). Die Fassade leitet `git*`-Ereignisse schon heute an die lazy Ops weiter.

### E4 - Repo-Fakten fuer das Menue (latenzfrei)

`GitWorkingTreeStore` (Explorer) haelt neben dem Working Tree je Root `GitRepoFacts { stashCount, remoteCount, hostingProvider }`; `contextFor(path)` liefert sie zusammen mit `repoHasLocalChanges` (aus dem bereits indizierten Status: Ordner-Aggregat der Wurzel). Befuellt wird synchron aus dem Cache; aktualisiert durch `git_repo_context_summary`:
- in `WorkbenchGitService.refreshGitStatusesOnly` parallel zum Status (wenige Zeilen eager, kein Laden des Ops-Chunks),
- nach jeder 033-Operation (Push/Pull/Fetch/Stash/Unstash/Drop/Rebase) explizit,
- ein Fehler laesst den letzten Stand stehen; "not a git repository" loescht ihn mit dem Working Tree.

Editor-Menues bekommen die Fakten ueber den vorhandenen `gitContextResolver` (`EditorGitContext` um dieselben Felder erweitert).

### E5 - Dialoge (`packages/git-browser/src/`, Standalone, `ModalDialogComponent` = Focus-Trap + `Escape`)

Gemeinsamer Host-Vertrag fuer Arbeitskopie-Schutz (Checkliste A5), als Input an Pull, Rebase, Stash und Unstash:

```ts
export interface GitWorkingCopyHost {
  /** Open files with unsaved edits inside `repoPath` (display paths). */
  unsavedFiles(repoPath: string): Promise<readonly string[]>;
  /** Saves exactly those files; rejects when a save fails (the Git operation is not started). */
  saveUnsaved(repoPath: string): Promise<void>;
  /** Git changed files on disk: reload open editors and refresh status. */
  afterWorkingTreeChange(repoPath: string): Promise<void>;
}
```

Ablauf jeder schreibenden Operation: Dialog zeigt beim Oeffnen den Hinweis "N files with unsaved changes will be saved first" (Liste) -> Bestaetigen: `saveUnsaved` (Fehler -> Abbruch mit Meldung, Git laeuft nicht) -> Git-Operation -> **immer** (auch bei Fehler/Konflikt) `afterWorkingTreeChange`. Ohne Host (Standalone-Git-Browser) entfaellt der Hinweis.

1. `GitPushDialogComponent` (`git-push-dialog.component.ts`): Kopfzeile `<branch> -> <remote> : <ziel>`, Remote-Auswahl (`listRemotes`), Ziel-Branch-Feld, Liste der ausgehenden Commits aus `pushPreview` (Hash, Subject, Autor; Hinweis bei `truncated`), leerer Zustand "Everything up-to-date" (Push-Knopf aus, ausser fuer einen neuen Remote-Branch). `Set upstream (-u)` automatisch an bei `!hasUpstream`, `Force push (--force-with-lease)` mit Warnbadge. Detached HEAD / kein Remote: ehrlicher Zustand, Push aus. Fehler (rejected/non-fast-forward) bleibt im Dialog (`role="alert"`) mit Hinweis "Pull first", Erfolg -> Toast + Status/Fakten.
2. `GitPullDialogComponent`: Remote, Branch (Remote-Branches des Remotes aus `listBranchesAndTags`, Name ohne `<remote>/`, Vorauswahl Upstream bzw. gleicher Name), Strategie `Merge` / `Rebase (--rebase)`. Fehler mit Konflikten (Status nach dem Fehler hat Konflikte) -> Zustand "Conflicts" mit `Resolve Conflicts...` (Commit-Ansicht des Git-Browsers mit den Konfliktdateien).
3. `GitRebaseDialogComponent`: aktueller Branch, Filterfeld + Liste der Refs (lokal, remote, Tags; begrenzt auf 200 Treffer mit Hinweis), `Rebase` ruft `rebase(fullRef)`; Konflikt -> Hinweis mit `Resolve Conflicts...` und `Abort Rebase`; Link `Open Interactive Rebase...` -> bestehender Tab.
4. `GitStashDialogComponent` / `GitUnstashDialogComponent` (`git-stash-dialogs.component.ts`): Stash mit Message, `Include untracked (-u)`, `Keep index (--keep-index)`. Unstash: Liste `stash@{n}` (Branch, Message, Zeit), Auswahl laedt `stashShowPatch` (Vorschau `<pre>`, Ladezustand, Fehler), Aktionen `Apply`, `Pop`, `Drop` (Drop mit Inline-Bestaetigung). Pop/Apply-Konflikt: Meldung "stash entry was kept" + `Resolve Conflicts...`.

Alle Texte EN/DE in neuen Katalogen `en-git.ts` / `de-git.ts` (lazy wie alle Kataloge); Dialogdateien in `ENFORCED_TEMPLATES`.

### E6 - IDE-Verdrahtung (Bundle)

- Fassade `WorkbenchGitContextActionsService` (eager) bekommt ein Signal `syncRequest: GitSyncDialogRequest | null` (`push` / `pull` / `rebase` / `stash` / `unstash`) und registriert die Handler `git.push`, `git.pull`, `git.fetch`, `git.rebase`, `git.stash`, `git.unstash`, `git.updateProject`, `git.openOnHosting`, `git.copyHostingLink` (alle per `run(ops => ...)`). `workbench-git.service.ts` verliert die entsprechenden Direkt-Handler.
- Handler in neuer lazy Datei `workbench-git-sync-actions.ops.ts` (`GitSyncActionOps`), geladen ueber die vorhandenen `GitContextActionOps` (die `gitCommand` empfangen) per `import()`. Arbeitskopie-Host (E5) als Methode der Ops: dirty Puffer im Repo speichern (`saveBufferById`), nach der Operation `recentSelfSaves` dieser Pfade loeschen (sonst wuerde der Reload direkt nach dem eigenen Speichern uebersprungen) und `syncOpenFilesWithDisk()` + Status + Fakten.
- Dialog-Host `workbench-git-sync-dialogs.component.ts`, im Modals-Host mit genau einem `@defer (when wb.gitActions.syncRequest() !== null)`.
- Merge/Branches/New Branch/New Tag/Reset HEAD/Manage Remotes/Clone fuehren die bestehenden Actions aus (`actionCatalog.execute`).
- Hosting: `openOnHosting` -> `buildRemoteWebUrl(..., preferCommitSha: false)` -> `wb.openExternalUrl(url)` (-> `open_external_url`, Trust-geprueft, nur http/https). `copyHostingLink` -> `preferCommitSha: true` -> `navigator.clipboard.writeText` -> Erfolgs-Toast mit URL; schlaegt das Schreiben fehl, Fehler-Toast mit der URL im Detail (kein stiller Erfolg). Zeilen kommen aus der Editor-Selektion (`selectionStartLine/EndLine` des Tab-Ereignisses), im Explorer ohne Zeilen.
- Ziel: <= 3 kB Zuwachs im Initial-Bundle (Builder-Eintraege, Signal, Handler-Registrierung, `@defer`-Block, Fakten-Refresh).

### E7 - Natives Menue und Paritaets-Pruefung

`menu.rs`: Git-Menue um `git.add`, `git.showDiff`, `git.compareWithRevision`, `git.compareWithBranchOrTag`, `git.showCurrentRevision`, `git.rollback`, `git.stash`, `git.unstash`, `git.manageRemotes`, `git.clone` (EN/DE mit echten Umlauten), Trennung wie WebStorm; Rust-Test zaehlt neu und prueft die IDs. `git.stash` kommt dazu, weil `Unstash` ohne `Stash` im nativen Menue keinen Sinn ergibt (Annahme). Zusaetzlich prueft `pnpm ipc:check` fuer **jede** ID aus `menu.rs`: Action-Definition im Katalog (`action-catalog.service.ts`/`git-actions.ts`), `registerHandler('<id>'` in `apps/ide/src`, `action.<id>` in EN- und DE-Katalog. Faellt eine bestehende ID durch, wird sie im Rahmen von 033 nachgezogen oder als Nebenbefund dokumentiert.

### E8 - Icons

`github` (Octocat-Silhouette als Pfad) und `gitlab` (Fuchs-Polygon) als `currentColor`-Primitive; je eine Zeile in `ICON_REGISTRY`, eine Zeile wird durch Zusammenfassen frei (Cap 1.113 bleibt).

### Annahmen ohne Rueckfrage

1. **Open** verlinkt den Upstream-Branch (lesbarer Link), **Copy Link** den Commit-Hash (Permalink, Wortlaut des Prompts). Ohne Upstream nutzt auch Open den Hash.
2. **Ausgehende Commits ohne Upstream** = `HEAD --not --remotes=<remote>` statt "die letzten `limit` Commits" (Prompt-Wortlaut): zeigt, was der Remote wirklich noch nicht hat; bei einem leeren Remote identisch mit dem Wortlaut.
3. **Push mit vollem Refspec** `refs/heads/a:refs/heads/b` (eindeutig, Checkliste A2).
4. **Ungespeicherte Puffer werden vor Pull/Rebase/Stash/Unstash gespeichert** (WebStorm "Save files before VCS operations"), angekuendigt im Dialog. Merge/Reset/Checkout laufen weiter in den bestehenden Git-Browser-Dialogen; dort schuetzen der Datei-Watcher plus der Konfliktdialog "File Changed on Disk" (nichts geht still verloren, aber kein Vorab-Speichern). Siehe Abschnitt Testplan, Nebenbefunde.
5. **`Update Project`** laeuft ueber denselben Arbeitskopie-Schutz (Pull --rebase), ohne Dialog wie bisher.
6. **`Fetch`** ohne Dialog (WebStorm ebenso), `--all --prune`, Toast mit Ergebnis, danach Status/Fakten.
7. **Clone...** delegiert an `git.clone` (heute Terminal-Hinweis, `034` ersetzt ihn).
8. **Natives Menue** enthaelt zusaetzlich `git.stash` (siehe E7).
9. **Stash-Vorschau** zeigt untracked Dateien eines `-u`-Stashs (`--include-untracked`, Git >= 2.32).

---

## 3. Testplan

| Ebene | Datei | Inhalt |
|---|---|---|
| Rust | `crates/dc-git/src/hosting_links.rs` (tests) | HTTPS/SSH/SCP/`git+ssh`, Token im HTTPS-Remote wird verworfen, GHE Custom Host (expliziter Anbieter), GitLab Nested Groups, Datei/Ordner/Wurzel, eine Zeile vs. Bereich (GitHub `#L1-L2`, GitLab `#L1-2`), Encoding Leerzeichen/`#`/`?`/`&`/Umlaut, Branch mit `/`, Ablehnung `file:`/`ext::`/`javascript:`/`git://`/lokaler Pfad/Host mit Sonderzeichen, falsche Segmentzahl |
| Rust | `crates/dc-git/src/repo/sync_tests.rs` | `push_preview`: mit Upstream (1 ausgehender Commit), ohne Upstream (neuer Branch, leerer Bare-Remote), 0 ausgehend, `truncated`, detached HEAD, unborn HEAD, kein Remote, Branch und Tag gleichen Namens + Push mit vollem Refspec, echter Push gegen Bare-Repo; `stash_push_with_options` (`keep_index` behaelt Index, `include_untracked`), `stash_show_patch` (Inhalt, untracked, ungueltiger Index -> NotFound); Pop mit Konflikt -> Fehler, Stash bleibt; `context_summary` (stash/remote count, Anbieter, local changes, Nicht-Git -> `is_git_repo: false`); `build_remote_web_url` (Projekt = Unterordner, Upstream-Branch vs. Hash, unborn -> NotFound, kein Anbieter -> InvalidInput); jeweils mit Fixture `core.autocrlf=false` vor dem ersten Commit |
| Rust | `apps/ide/src-tauri/src/git_sync_trust_tests.rs` | vier Commands im Restricted Mode `PermissionDenied`, im vertrauten Repo echte Daten |
| Rust | `crates/dc-remote-server/tests/remote_e2e.rs` | drei Remote-Methoden + Restricted Mode |
| Rust | `menu.rs` tests | neue IDs vorhanden, Anzahl, EN/DE |
| Script | `scripts/check-ipc-wiring.mjs` | Menue-Paritaet (E7) |
| Vitest | `git-context-menu-builder.spec.ts` | alle 7 Gruppen inkl. Trennlinien je Surface, Unstash bei `stashCount` 0/1, Push/Pull/Fetch ohne Remotes, Stash ohne lokale Aenderungen, GitHub/GitLab/neutral Level 2, Clone immer aktiv (auch ohne Repo), Shortcuts |
| Vitest | `git-context-menu-keyboard.spec.ts` | `ContextMenuComponent` mit vollem `Git >`-Menue bei 768 px: Panel scrollt (`max-height`, `scrollHeight > clientHeight` ueber gesetzte Masse), Tastatur `ArrowDown` bis `GitHub`, `ArrowRight` -> Level 2, `Enter` auf `Open on GitHub` ruft den Befehl, `ArrowLeft` zurueck, `Escape` schliesst |
| Vitest | `git-sync-dialogs.spec.ts` | Push: Vorschau, leer, `-u` automatisch, Force-Warnung, Fehler bleibt sichtbar, Refspec; Pull: Branch-Liste nach Remote, Rebase-Option, Save-before + `afterWorkingTreeChange` (auch bei Fehler), Konfliktzustand; Rebase: Filter, Aufruf mit vollem Ref, Konflikt mit Abort; Fokus/`Escape` je Dialog |
| Vitest | `git-stash-dialogs.spec.ts` | Stash-Optionen, Unstash-Liste + Patch-Vorschau, Apply/Pop/Drop (Drop erst nach Bestaetigung), Pop-Konflikt, Save-before/Disk-Sync |
| Vitest | `git-sync-actions.spec.ts` (IDE) | Menue -> Dialog-Request je Befehl, Delegation Merge/Branches/... an Actions, Fetch, Hosting Open (URL an `openExternalUrl`, mit Zeilen aus der Selektion) und Copy (Clipboard + Toast, Fehlerfall), Fakten-Refresh nach Status, dirty Puffer: wird gespeichert, `recentSelfSaves` geloescht, `syncOpenFilesWithDisk` aufgerufen |
| Desktop-E2E | `e2e/desktop/git-context-menu.spec.ts` | neuer Test: Temp-Repo + `git init --bare` als `origin` + `github`-Remote-URL (nur Konfiguration): Schritte 1-5 aus Prompt 3; Open-Link-Pruefung ueber Abfangen von `open_external_url` im WebView (siehe E9). Bestehender Test: Reihenfolge-Erwartung um die neuen Eintraege erweitert |
| Gate | `pnpm check`, Vitest in einem Worker, Rust + Desktop mit `GIT_CONFIG_GLOBAL=<win-gitconfig>` | komplett |

### E9 - Nachweis "Open on GitHub" ohne Browserstart

Die Desktop-Spec ersetzt fuer die Dauer des Tests im WebView `window.__TAURI_INTERNALS__.invoke` durch einen Wrapper, der nur Aufrufe von `open_external_url` aufzeichnet und nicht weiterreicht; alle anderen Commands gehen unveraendert an das echte Backend. Damit ist geprueft, dass der echte Produktpfad (Menue -> Ops -> `IdeBackendApi.openExternalUrl` -> IPC) die erwartete URL erzeugt, ohne dass ein Browser startet. Im Produkt gibt es dafuer keinen Haken. Copy Link: die Spec liest die tatsaechlich in die Zwischenablage geschriebene URL ueber einen durchreichenden Wrapper um `navigator.clipboard.writeText` (zeichnet auf, ruft das Original) und prueft zusaetzlich den Erfolgs-Toast.

---

## 4. Nachtrag nach der Umsetzung

### 4.1 Aenderungen gegenueber dem Entwurf

| Thema | Entwurf | Umsetzung | Grund |
|---|---|---|---|
| Anbieter im Kontext-Summary | nur bevorzugtes Remote | bevorzugtes Remote, dann jedes weitere | im Desktop-Lauf war `origin` ein lokales Bare-Repo, das Menue zeigte `Git Hosting`, waehrend der Link-Builder das GitHub-Remote fand; jetzt treffen beide dieselbe Wahl (`646cdd9`) |
| Nachweis `Open on GitHub` | `invoke` im WebView abfangen (E9) | Debug-Harness zeichnet die URL auf (`DC_DESKTOP_E2E_OPENED_URLS_FILE`, `e2e_harness::record_external_url`, nur `cfg(all(debug_assertions, feature = "desktop-e2e"))`) | `window.__TAURI_INTERNALS__.invoke` laesst sich im WebView nicht ersetzen (die Zuweisung bleibt wirkungslos); der Produktpfad bis einschliesslich Trust-Pruefung und URL-Validierung laeuft unveraendert |
| Copy Link | wie E9 | durchreichender Wrapper um `navigator.clipboard.writeText` und Erfolgs-Toast; das Schreiben in die echte Zwischenablage gelang in WKWebView auch mit dem Klick der Testtreiber | - |
| Katalog-Actions `git.push` & Co. | aktuelles Ziel | Repository des aktiven Projekts; nur `git.openOnHosting`/`git.copyHostingLink` nehmen die aktive Datei bzw. Explorer-Zeile (mit Editor-Selektion) | Push/Pull/Stash wirken auf das Repository; ein Anzeige-Pfad ohne Repository-Bezug hatte sonst "not a Git repository" ergeben (Vitest) |
| Dialog-Laden | `effect` | `effect` + `untracked(load)` | `load()` las Signale, die es selbst setzt; jede neue Vorschau haette die Auswahl des Nutzers zurueckgesetzt (Vitest-Befund) |
| Fokus | `data-autofocus` | Rebase-Filter liegt ausserhalb des Ladezustands; Unstash fokussiert nach dem Laden den gewaehlten Eintrag | beim Oeffnen gab es die Ziele noch nicht |
| Symbol-Icon-Zuordnung | - | nach `symbol-icon-kinds.ts` ausgelagert | `icon-registry.ts` stand 1 Zeile unter dem Cap; Cap sinkt von 1.113 auf 1.045, `apps/tauri-bridge/src/git.rs` von 1.402 auf 1.387 |

### 4.2 Angepasste Bestandstests (kein Abschwaechen)

Erweitert um die neuen Eintraege an der verlangten Stelle (keine Assertion entfernt oder gelockert): `git-context-menu-builder.spec.ts`, `git-dir-status-aggregation.spec.ts`, `git-and-local-history.spec.ts`, `webstorm-parity-features.spec.ts`, `git-context-actions.spec.ts` (Kontext um die Repository-Fakten, `gitMenuShortcuts` um `push`/`newBranch`), `usability-and-desktop-audit-wave5.spec.ts` (Objekt-Literal um die vier Pflichtmethoden), `e2e/desktop/git-context-menu.spec.ts` und `git-compare-revisions.spec.ts` (Menue-Reihenfolge um `gitSyncMenuLabels()`). In den Listen der aktiven Eintraege erscheinen zusaetzlich die Eintraege, die nur ein Repository brauchen; ohne Repository bleiben `Add to .gitignore`, `Clone...` und das Hosting-Untermenue (Hinweis + Gist).

### 4.3 Bekannte Einschraenkungen

- **Merge, Reset HEAD, Checkout (Branches/New Branch)** laufen weiter in den bestehenden Git-Browser-Dialogen. Dort werden ungespeicherte Puffer nicht vorher gespeichert; nach der Operation greifen der Datei-Watcher und der Konfliktdialog `File Changed on Disk` (nichts geht still verloren, aber kein automatisches Speichern wie bei den 033-Dialogen).
- **Stash in Remote-Sessions**: `git_stash_show_patch` und `git_stash_push` sind wie `git_stash_list/pop/apply/drop` nicht an `dc-server` geroutet (Altbestand).
- **Create Pull/Merge Request** oeffnet die Webseite des Anbieters (A3); eine PR-Erstellung in der IDE braucht Konten (`035`).
- **GitHub Enterprise / Self-Hosted** wird nur bei `github`/`gitlab` im Hostnamen erkannt (A5).
- **Desktop-Spec**: `git-compare-subfolder-project.spec.ts` schlug in einem gemeinsamen Lauf mit `git-compare-ambiguous-refs.spec.ts` einmal fehl und war danach in fuenf Laeufen (einzeln und gemeinsam) gruen; die Fehlermeldung wurde nicht erfasst.

---

## 5. Nachtrag: Abnahme Runde 1

### 5.1 Wesentlich

- **W1 Pull-Strategie explizit.** `GitRepo::pull` (`crates/dc-git/src/repo/branches_remotes.rs`, Funktion `pull`) uebergibt jetzt immer `--rebase` oder `--no-rebase --ff --no-edit`. `--ff` auf der Kommandozeile hebt ein globales `pull.ff=only` auf, `--no-rebase` ein `pull.rebase=true`; `--no-edit` verhindert einen Editor ohne Terminal. Tests: `pull_with_merge_reconciles_divergent_branches_whatever_the_user_config_says`, `pull_with_rebase_rebases_divergent_branches_whatever_the_user_config_says` (je ohne Config, `pull.rebase`, `pull.ff=only`), `pull_with_merge_reports_a_conflict_and_leaves_the_conflict_in_the_working_tree` (`sync_tests.rs`). Desktop: `git-context-menu.spec.ts` Schritt 3b (zweiter Klon pusht, lokal ein weiterer Commit, `Pull...` mit Merge erzeugt einen Merge-Commit mit zwei Eltern), gruen auch mit `GIT_CONFIG_GLOBAL` mit `pull.rebase=true` und `pull.ff=only`. Geaenderte Bestandsaufrufer: Git-Browser-Toolbar `Pull` (`rebase: false`) merged jetzt immer (vorher entschied die Nutzer-Config bzw. Git verweigerte bei Divergenz), `dc-server` `git.pull` ebenso; `Update Project` und `git.pull` mit `rebase: true` sind unveraendert.
- **W2 Stash ohne Aenderungen.** `stash_push_with_options` vergleicht `refs/stash` vor und nach `git stash push`; unveraendert -> `InvalidInput` mit `messageKey` `git.stash.nothingToStash` ("No local changes to stash"), ohne Commit -> `git.stash.noInitialCommit`. Die IDE-Fehlerformatierung uebersetzt den Schluessel, der Dialog zeigt ihn. Zusaetzlich prueft die Action selbst (Palette, Keymap, natives Menue) vorher Status und ungespeicherte Puffer (`GitSyncActionOps.openDialog`). Tests: `stash_push_without_changes_or_commits_is_reported_instead_of_succeeding`, Vitest "checks from every entry point that there is something to stash or unstash", Desktop Schritt 3c (natives Menue-Ereignis `git.stash` bei sauberem Repo -> Hinweis, kein Dialog, `git stash list` leer).
- **W3 index.lock.** `GitRepo::status()` und die Status-Abfrage in `context_summary` laufen mit `GIT_OPTIONAL_LOCKS=0` (damit auch alle Status-Refreshes der IDE, die die 033-Ops ausloesen). Schreibende 033-Operationen (`stash push/pop/apply`, `pull`, `rebase`) wiederholen sich bis zu 10 x 100 ms, wenn Git genau mit `index.lock ... File exists` / `Another git process` ablehnt (`retry_on_index_lock`, `repo/mod.rs`). Wahl: Git lehnt in diesem Fall vor jeder Aenderung ab, eine Wiederholung ist also sicher; ein Warten auf IDE-Refreshes im Frontend wuerde fremde Git-Prozesse (Terminal, andere Tools) nicht abdecken; ein liegengebliebener Lock endet nach 1 s mit Gits eigener Meldung. Tests: `writing_operations_wait_for_a_short_lived_index_lock` (Lock-Datei 300 ms halten), `background_queries_work_without_taking_the_index_lock` (Status und Summary bei gehaltenem Lock, Lock-Datei unberuehrt).

### 5.2 Gering

- **G1** Create Pull/Merge Request oeffnet die Erstellungsseite des Anbieters (A3), keine Erstellung im Git-Browser; bleibt so.
- **G2** Merge, Reset HEAD und Checkout laufen weiter in den bestehenden Git-Browser-Dialogen ohne Vorab-Speichern (ein Umbau dieser Dialoge auf den Arbeitskopie-Vertrag wuerde `git-browser.component.ts` mit 991 Zeilen und die Toolbar-Ablaeufe mit aendern). Test "never loses unsaved edits behind the delegated Merge, Reset HEAD and Checkout flows" belegt: Schreibt Git die Datei eines ungespeicherten Puffers, bleibt der Puffertext erhalten und der Dialog `File Changed on Disk` fragt.
- **G3** Ohne Commit: `PushPreview.has_commits` -> Push-Dialog erklaert und deaktiviert (`git-push-no-commits`); `GitRepoFacts.hasCommits` deaktiviert `Stash Changes...` im Menue, die Action meldet es auch aus Palette/Keymap.
- **G4** `GitRepoFacts.hasDirtyBuffers` (Effekt in `workbench-effects.helper.ts`) zaehlt ungespeicherte Puffer des Repositories als lokale Aenderung; `Stash Changes...` ist dann aktiv.
- **G5** Ist der aktive Tab pfadlos (Revisions-Tab) und hat der Editor die Tastatur, melden `git.openOnHosting`, `git.copyHostingLink` und `git.rollback` "The active tab is a read-only revision ..." statt auf das Repository auszuweichen; `currentTarget` nimmt den Titel eines pfadlosen Puffers nie mehr als Pfad.
- **G6** Focus-Trap in `ModalDialogComponent.onKeydown` (Tab/Shift+Tab wickeln innerhalb des Dialogs), Tests fuer alle fuenf Dialoge.
- **G7** `http://` bleibt nur fuer lokale Hosts (`localhost`, `*.localhost`, `*.local`, `127.0.0.0/8`, `::1`, `10/8`, `172.16/12`, `192.168/16`), jeder andere HTTP-Remote ergibt einen `https://`-Link (`is_local_host`, Test in `gitlab_nested_groups_files_folders_and_line_ranges`).
- **G8** `git.fetch` ohne Remote meldet "This repository has no remote yet" und startet kein Fetch.

### 5.3 Checkliste E (17-22)

17 erledigt (W1). 18 erledigt (W2, G8, Push ohne Commit). 19 erledigt (W3). 20 erledigt (Stash/Unstash/Fetch/Revisions-Tab aus jedem Einstieg). 21 erledigt (G6). 22: die ueber das Menue erreichbaren Altdialoge Merge/Reset/Tag/Remotes (`git-modals.component.ts`) haben fest englische Texte und keinen Vorab-Speicherschutz; benannt, nicht mitgezogen (Umfang), Pufferschutz-Verhalten per Test belegt (G2).

---

## 6. Nachtrag: Abnahme Runde 2

### 6.1 Wesentlich

- **W1 Kein Retry nach moeglichem Beginn.** `retry_on_index_lock` ist vollstaendig entfernt (Checkliste E23). Stash Push, Stash Pop/Apply, Pull und Rebase laufen genau einmal. Ursache vermeiden statt wiederholen: `WorkbenchGitService.runGitExclusive(root, op)` wartet auf laufende Hintergrund-Abfragen der IDE (Status, Repository-Fakten, Gutter-Hunks, Blame; erfasst ueber `trackBackgroundGit`) und haelt neue fuer dieses Repository zurueck, bis die schreibende Operation endet; zurueckgehaltene Refreshes laufen danach. Alle schreibenden 033-Operationen laufen ueber `GitWorkingCopyHost.exclusive` (`runOnWorkingCopy`). Faellt `git stash push` nach dem Schreiben von `refs/stash` aus (Lock beim `reset --hard`), meldet Rust ehrlich "The changes were saved as stash@{0}, but Git could not reset the working tree ...". Bleiben fremde Prozesse (Terminal, anderes Tool, Git-Browser-Panel) moeglich: Dann scheitert die Operation mit Gits Meldung und ein angehaltener Rebase wird angezeigt (W2). Tests mit Stoerung MITTEN in der Operation (Lock 4 ms alle ~20 ms): `stash_push_disturbed_mid_operation_never_creates_a_second_entry` (25 Runden, 4-8 davon scheitern je Lauf, nie ein doppelter Eintrag), `a_rebase_stopped_mid_way_is_reported_and_can_be_aborted` (Rebase ueber 40 Commits haelt an, `operation_in_progress = Rebase`, Abort stellt HEAD her, keine verdeckte "rebase-merge directory"-Meldung); Vitest "holds background Git queries back while a writing operation runs".
- **W2 Angehaltene Operationen.** `GitRepo::operation_in_progress()` liest `rebase-merge`/`rebase-apply`, `MERGE_HEAD`, `CHERRY_PICK_HEAD`, `REVERT_HEAD`, `BISECT_LOG` aus dem Git-Verzeichnis; `GitRepoContextSummary.operation_in_progress`; `GitRepo::abort_operation()` (`--abort` bzw. `bisect reset`) ueber den neuen Command `git_abort_operation` (IDE, Standalone, `dc-server`, Trust-Test). `GitOperationNoteComponent` zeigt den Zustand mit `Abort` und `Resolve Conflicts...` in Pull-, Rebase-, Push-, Stash- und Unstash-Dialog und deaktiviert dort die schreibende Aktion; Merge, Reset HEAD und Update Project oeffnen bei angehaltener Operation `GitOperationDialogComponent` statt zu starten. Damit hat der Merge-Konflikt im Pull-Dialog auch `Abort` (G5). Tests: `a_merge_or_rebase_stopped_by_a_failing_signature_is_detected_and_aborted` (`commit.gpgsign=true` + gehaertetes `gpg.program=false`, Merge und Rebase), Trust-Test mit `merge --no-commit`, Vitest fuer alle Dialoge und die Ops, Desktop Schritt 3b (Pull-Merge mit `commit.gpgsign=true` haelt mit `MERGE_HEAD` an -> Dialog zeigt "A merge is in progress", Pull deaktiviert -> Abort -> `MERGE_HEAD` weg, HEAD wie vorher, Arbeitskopie sauber).
- **W3 Ungespeicherte Puffer bei Pull --rebase / Rebase / Update Project.** `pull` und `rebase` laufen mit `--autostash` (auch die Merge-Variante des Pull): die vorab gespeicherten Aenderungen werden fuer die Operation weggelegt und danach zurueckgeholt. Ergibt das Zurueckholen einen Konflikt, meldet `pull` den Schluessel `git.pull.autostashConflict` (Aenderungen bleiben im Stash), `rebase` liefert `has_conflicts`. Vergleich mit dem Stand vor 033 (Checkliste 25): Update Project lief damals ohne Speichern (`runQuickGitRemoteOp('pullRebase')`, Platte sauber); jetzt wird gespeichert, gepullt und die Aenderung bleibt in Datei und Editor. Tests: `pull_and_rebase_keep_local_changes_with_autostash`, `a_conflicting_autostash_is_reported_and_the_changes_stay_in_the_stash`, Vitest "runs Update Project with unsaved buffers ...", Desktop Schritt 3d (ungespeicherte Aenderung in `src/app.ts`, natives Menue `git.updateProject` -> Remote-Commit `REMOTE2.md` ist da, Aenderung in Datei und Puffer, Stash leer).

### 6.2 Gering

- **G1** Der Test `background_status_does_not_write_the_index_while_plain_git_status_would` belegt jetzt etwas: bei stat-veraltetem Index laesst `GitRepo::status()` die Indexdatei unveraendert, ein normales `git status` schreibt sie (Kontrolle im selben Test). Fuer `git diff` (Gutter-Hunks) gilt das nicht; dort wirkt die Serialisierung aus W1.
- **G2** `git.add`, `git.showDiff`, `git.compareWithRevision`, `git.compareWithBranchOrTag`, `git.showCurrentRevision` melden bei aktivem Revisions-Tab wie Rollback und die Hosting-Links "The active tab is a read-only revision ..." (gleicher Helfer `revisionTabIsTarget`); Vitest mit allen acht Actions.
- **G3** Bestandsaufrufer ohne Strategiewahl: siehe 7.2 (W-1). Die Fassung aus Runde 2 (eigene Auswertung von `pull.rebase`) war unvollstaendig und ist ersetzt.
- **G4** Altdialoge Merge/Reset/Tag/Remotes (`git-modals.component.ts`): weiter fest englisch, nicht mitgezogen (Umfang); Merge und Reset HEAD starten bei angehaltener Operation nicht mehr (W2).
- **G5** Dialoge und Sync-Toasts zeigen Gits eigene Meldung ohne den Praefix "Internal error:" (`errorText` nimmt die uebersetzte Meldung bei `messageKey`, sonst die Rohmeldung des Backends); `Abort Merge` siehe W2.

### 6.3 Checkliste 23-25

23 erledigt (W1: kein Retry, Ursache serialisiert, Stoerung mitten in der Operation getestet). 24 erledigt (W2: alle Marker, alle Einstiege, Abort). 25 erledigt fuer Update Project (W3: am Binary wie vor 033 erfolgreich und ohne Verlust); der Toolbar-Pull wurde erst mit 7.2 (W-1) wirklich gleichwertig.

### 6.4 Bekannte Grenzen nach Runde 2

- Die Serialisierung deckt die Hintergrund-Abfragen der IDE ab, nicht die eigenen Abfragen des Git-Browser-Panels und keine fremden Prozesse; deren Kollision fuehrt zu Gits Fehlermeldung bzw. zur Anzeige des angehaltenen Zustands mit Abort, nie zu einer Wiederholung.
- Mit `commit.gpgsign=true` scheitert jeder Merge-Commit der IDE, weil die Haertung `gpg.program=false` setzt (Altbestand); der Zustand wird jetzt ehrlich angezeigt und laesst sich abbrechen.


---

## 7. Nachtrag: Abnahme Runde 3 und Abschlusskorrektur

Die dritte Abnahme (HEAD `9fbc67f`) war nicht sauber; 033 wird als "Teilweise" geschlossen. Behoben wurden nur die drei folgenden Punkte.

### 7.1 K-1 Abort ohne Vorab-Speichern, mit Bestaetigung

- **Ursache:** `GitOperationNoteComponent.abort()` lief ueber `runOnWorkingCopy`, das ungespeicherte Puffer vorher speichert; `git rebase --abort` setzte die Arbeitskopie danach hart zurueck, der gespeicherte Text war verloren.
- **Behebung:** Neuer Helfer `runWithoutSaving` (`git-sync-dialogs.models.ts`): exklusiv (Serialisierung) und danach `afterWorkingTreeChange`, aber kein `saveUnsaved`. Ungespeicherte Puffer bleiben dirty mit ihrem Text; der Reload fragt bei abweichender Platte ueber `File Changed on Disk`. `Abort` fragt jetzt in jedem Einstieg (Operation-Dialog und die Notizen in Pull/Rebase/Push/Stash/Unstash, alle ueber dieselbe Komponente) mit dem Hinweis, dass alles seit dem Anhalten verworfen wird, auch gespeicherte Aenderungen in den Dateien des Vorgangs (`git.operation.abortConfirm`, EN/DE). `Resolve Conflicts...` navigiert nur und speichert nichts; ein `Continue` gibt es nicht.
- **Tests:** Vitest "shows the stopped rebase, still reloads the editors and aborts it" (Abbrechen der Bestaetigung ruft `abortOperation` nicht; Abort ohne `save` im Ablauf), "aborts a stopped operation without saving unsaved buffers, which keep their text" (echte IDE, kein `saveBufferById`, Puffer dirty mit Text); Desktop `git-context-menu.spec.ts` Schritt 3d: angehaltener Merge, ungespeicherte Aenderung in der unbeteiligten `src/app.ts`, `git.updateProject` -> Operation-Dialog -> Abort mit Bestaetigung -> `MERGE_HEAD` weg, Datei auf Platte unveraendert, Puffer dirty mit Text.

### 7.2 W-1 Pull ohne Strategiewahl wie vor 033

`GitRepo::pull_with_user_strategy` (`branches_remotes.rs`): Ist `pull.rebase`, `pull.ff` oder `branch.<name>.rebase` gesetzt (beliebiger Wert), laeuft ein schlichtes `git pull [<remote> <branch>]` ohne eigene Flags; Git wertet die Konfiguration selbst aus (Booleans wie `yes`/`1`, `merges`, `pull.ff=only` mit Verweigerung bei Divergenz). Nur ohne jede Konfiguration kommt `--no-rebase --no-edit` dazu (Gits Verhalten vor der Pflicht zur Strategie, statt der Verweigerung). Kein `--autostash` auf diesem Pfad, weil es das Verhalten von `git pull` vor 033 bei schmutziger Arbeitskopie aendern wuerde. Test `pull_without_a_choice_does_what_plain_git_pull_does_for_every_configuration`: `pull.rebase` true/yes/1/false/merges, `branch.main.rebase=true`, `pull.ff=only` (auch mit `pull.rebase=false`) jeweils gegen das Ergebnis eines schlichten `git pull` in einem parallelen Fixture (gleiche Elternzahl bzw. beide verweigern); ohne Konfiguration verweigert `git pull`, der Toolbar-Pfad merged (gewollte, dokumentierte Abweichung).

### 7.3 G-1 Rebase mit Autostash-Konflikt

`GitRepo::rebase` liefert bei abgeschlossenem Rebase und konfliktbehaftetem Zurueckholen des Autostash einen Fehler mit `git.rebase.autostashConflict` ("Rebased, but your local changes conflicted when they were put back. They are kept in the stash ...") statt `has_conflicts`; der Rebase-Dialog zeigt diese Meldung statt "The rebase stopped with conflicts". Tests: `a_rebase_whose_autostash_conflicts_is_reported_as_such_and_not_as_a_stopped_rebase`, Vitest "reports a completed rebase whose autostash conflicted honestly".

## 8. Abschluss durch den Orchestrator: Status "Teilweise"

Drei unabhaengige Abnahmerunden; keine war sauber. Runde 3 fand einen Datenverlust beim Abort (K-1), eine Regression beim Pull ohne Strategiewahl (W-1) und eine falsche Meldung im Rebase-Dialog (G-1). Diese drei Punkte wurden nach Runde 3 in `0d08721` behoben, weil ein bekannter Datenverlust und eine Regression nicht auf `main` bleiben sollen. Die Korrektur hat der Orchestrator selbst kontrolliert (Diff gelesen; `pnpm check` Exit 0 mit 699 Vitest-Tests; Desktop-E2E `git-context-menu`, `git-compare-revisions`, `git-compare-subfolder-project`, `git-compare-ambiguous-refs` 5/5 normal und `git-context-menu` + `git-compare-revisions` 3/3 mit simulierter Git-for-Windows-Konfiguration). Eine vierte unabhaengige Abnahme gab es nach den Regeln des Auftrags nicht.

Restliste (Grund fuer "Teilweise"):

1. Die Abschlusskorrektur `0d08721` (K-1, W-1, G-1) ist nicht unabhaengig abgenommen.
2. `Create Pull Request...` / `Create Merge Request...` oeffnet die Erstellungsseite des Anbieters im System-Browser statt einer Erstellung im Git-Browser (Abweichung A3; eine Erstellung in der IDE braucht Hosting-Konten aus `035`).
3. Die ueber das `Git >`-Menue neu erreichbaren Altdialoge `Merge...`, `Reset HEAD...`, `New Tag...`, `Manage Remotes...` (`git-modals.component.ts`) haben fest englische Texte und speichern nicht vorab (kein Verlust: "File Changed on Disk" fragt, per Test belegt).
4. ~~Handpruefung Eigentuemer: Push/Pull gegen ein echtes GitHub-/GitLab-Repository ueber SSH-Agent bzw. Konto; `Open on GitHub/GitLab` im echten Browser.~~ **Erledigt (2026-12-13): vom Eigentuemer von Hand getestet, ohne Befund.**

Vorfall waehrend der Umsetzung: Vor Einfuehrung des URL-Recorders (`DC_DESKTOP_E2E_OPENED_URLS_FILE`, nur `debug_assertions` + `desktop-e2e`) hat die Desktop-E2E zweimal echt den System-Browser mit einer nicht existierenden GitHub-URL (`https://github.com/dev-commander-e2e/sample-workspace/blob/<sha>/src/math.ts`) geoeffnet; keine Daten, keine Tokens.

## 9. Abnahme durch den Eigentuemer (2026-12-13)

Der Eigentuemer hat die Handpruefung (Punkt 4) ohne Befund durchgefuehrt und den Prompt abgenommen; er liegt jetzt in `prompts/done/`. Die Punkte 1 - 3 der Restliste bleiben als bekannte Luecken bestehen.
