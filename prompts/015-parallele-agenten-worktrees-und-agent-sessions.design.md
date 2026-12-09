# Design: Prompt 015 - Parallele Agenten in Git-Worktrees, Agent-Sessions-Zentrale und Review-Workflow

> Erstellt vor Code-Aenderungen auf Basis des Ist-Abgleichs vom 2026-12-09.
> Abhaengigkeiten verifiziert in `prompts/done/`: `009`, `010`, `011`, `012`, `013`, `014`.

---

## 1. Ist-Abgleich im Code

| Bereich | Gepruefte Dateien | Verifizierter Ist-Zustand | Luecke fuer Prompt 015 |
|---|---|---|---|
| **Git Worktrees, Merge & PR** | `crates/dc-git/src/{repo,pr,models,advanced}.rs`, `apps/ide/src-tauri/src/git_commands.rs` | `GitRepo` bietet `list_worktrees`, `add_worktree`, `remove_worktree`, `merge_branch`, `rebase`, `cherry_pick`, `diff_file_unified`, `file_content_at_revision`, `commit` mit `apply_hardened_git_args`. `pr.rs` bietet `detect_pr_provider`, `list_pull_requests`, `detail`, `diff`, `checkout`, `comment`, `approve`, `merge`. | Fehlt: `add_worktree_from_rev` (exakter Start-Commit), `create_stash_snapshot` (`git stash create` ohne Working-Tree-Mutation) + `apply_stash_snapshot_to_worktree`, `count_unmerged_commits`, `diff_against_base` (Committed + Working-Tree + Untracked gegen `base_commit`), `cherry_pick_range`, `create_pull_request` (`gh pr create` / `glab mr create`). |
| **Built-in Agent-Loop v2** | `crates/dc-ai/src/{agent_loop,agent_session,agent_tools,sandbox}.rs`, `apps/ide/src-tauri/src/ai_commands.rs` | `run_agent_loop_v2` streamt ueber `Channel<AgentEvent>`, persistiert in `AgentSessionStore` (`<app_config_dir>/agent-sessions`), unterstuetzt `CancellationHandle`, Plan-/Budget-/Tool-Approval und OS-Sandbox (`execute_in_sandbox`). | `ai_agent_run` blockiert synchron auf einen einzelnen Vordergrund-`Channel`; `AiAgentService` haelt nur eine aktive Sitzung im Speicher. Keine Worktree-Isolation, kein Restart-Recovery (`running` -> `interrupted`), keine Concurrency-/Global-Budget-Grenzen, kein einheitliches Multi-Session-Modell fuer Built-in + ACP. |
| **ACP Host** | `crates/dc-acp/src/{manager,client,host,models}.rs`, `apps/ide/src-tauri/src/acp_commands.rs` | `AcpSessionManager` verwaltet bereits eine `HashMap<String, Arc<AcpSession>>` fuer parallele ACP-Prozesse inkl. `stop_all_sync` bei `RunEvent::Exit`. | `IdeAcpHost::is_workspace_trusted` prueft den uebergebenen Pfad direkt; fuer isolierte Worktrees ausserhalb des Repos muss gegen das Quell-Workspace geprueft werden, waehrend FS/Terminal strikt auf das Worktree confined bleiben. Keine persistente Multi-Session-Zuordnung oder Review gegen `base_commit`. |
| **Test-Runner** | `crates/dc-test/src/{discovery,runner,models}.rs` | `discover_workspace_tests` & `run_tests_streaming` arbeiten Tauri-frei auf beliebigen Wurzelverzeichnissen (auch Worktrees). | Noch nicht als Pre-Integration-Gate pro Sitzung verdrahtet. |
| **Agent-Panel, Diff, Merge & Notifications** | `packages/ide-workbench/src/ai-agent/*`, `packages/file-compare`, `packages/git-browser`, `packages/ide-workbench/src/services-panel/*`, `apps/ide/src/app/workbench/*` | `<dc-ai-agent-panel>` zeigt Built-in + ACP + Multi-File-Review-Queue. `<dc-file-compare>` beherrscht Side-by-Side Diff und 3-Wege-Merge (`onGitResolveConflict`). `ServicesPanelService` betreibt das Notification Center (`pushNotification`). `<dc-data-grid>` kapselt `@guiexpert/angular-table`. | Es gibt kein Tool-Window fuer die Agent-Sessions-Zentrale, keine OS-Notifications bei Approval/Abschluss/Fehler, keine Multi-Agent-Vergleichsansicht, keinen Inline-Kommentar an den Agenten aus dem Diff, und keine "Mit Agent beheben / Neue Aufgabe"-Einstiege aus Editor-Selektion, Problems, Test-Explorer, PR-Kommentaren und TODO-Explorer. |

---

## 2. Architekturentscheidungen (E1 - E10)

### E1 - Tauri-freie Multi-Session- & Worktree-Engine in `crates/dc-ai` + `crates/dc-git`
- `crates/dc-ai` erhaelt eine direkte Abhaengigkeit auf `dc-git` (zyklenfrei: `dc-git` haengt nur von `dc-core` ab; `dc-acp` haengt von `dc-ai` ab).
- Neue Module in `crates/dc-git`:
  - Erweiterungen in `crates/dc-git/src/repo.rs`:
    - `head_commit(&self) -> DcResult<String>`
    - `current_branch(&self) -> DcResult<Option<String>>`
    - `add_worktree_from_rev(&self, path: impl AsRef<Path>, branch: &str, start_rev: &str) -> DcResult<WorktreeInfo>`
    - `create_stash_snapshot(&self) -> DcResult<Option<String>>` (`git stash create` - unveraenderter Working Tree & Index!)
    - `diff_from_rev_to_rev_binary(&self, base_rev: &str, target_rev: &str) -> DcResult<String>`
    - `list_untracked_files(&self) -> DcResult<Vec<String>>` (`git ls-files --others --exclude-standard -z`)
    - `count_unmerged_commits(&self, branch: &str, base_ref: &str) -> DcResult<usize>` (`git rev-list --count <base_ref>..<branch>`)
    - `list_changed_paths_against_rev(&self, base_rev: &str) -> DcResult<Vec<String>>` (Union aus `git diff --name-only -z <base_rev>` und `list_untracked_files`)
    - `stage_all_and_commit(&self, message: &str) -> DcResult<Option<String>>` (committet offene Worktree-Aenderungen sauber auf dem Session-Branch vor Merge/Rebase/Cherry-Pick/PR; No-Op wenn clean)
    - `cherry_pick_range(&self, base_rev: &str, branch: &str) -> DcResult<MergeBranchResult>`
    - `prune_worktrees(&self) -> DcResult<()>`
    - Saemtliche Aufrufe nutzen zwingend `apply_hardened_git_args` + `LC_ALL=C` + `GIT_TERMINAL_PROMPT=0`.
  - Erweiterung in `crates/dc-git/src/pr.rs`:
    - `CreatePullRequestRequest` / `CreatePullRequestResult` + `create_pull_request(repo: &Path, req: &CreatePullRequestRequest) -> DcResult<CreatePullRequestResult>` via `gh pr create` / `glab mr create`.
- Neue Module in `crates/dc-ai`:
  - `crates/dc-ai/src/worktree.rs`:
    - Worktree-Pfad-Berechnung & -Validierung (`resolve_worktree_base_dir`, `sanitize_branch_slug`, `build_agent_branch_name`) - garantiert Pfad ausserhalb des Quell-Repos, blockiert `..`-Traversal und System-Root-Pfade.
    - `prepare_session_worktree(...)`:
      - Ermittelt `base_commit` & `base_branch` im Quell-Repo.
      - Legt Branch `agent/<kurzname>` ab `base_commit` im isolierten Worktree an.
      - Bei `WorktreeBasePolicy::CleanHead`: uebernimmt keinerlei uncommittete Nutzeraenderungen.
      - Bei `WorktreeBasePolicy::StashCopy`: ruft `create_stash_snapshot()` (`git stash create`) im Quell-Repo auf, erzeugt binaires Diff gegen `base_commit`, wendet es mit `git apply` im neuen Worktree an und kopiert ungetrackte, nicht-ignorierte Dateien confined ueber `dc_core::resolve_confined_path`. Der Arbeitsbaum des Nutzers bleibt 100 % unberuehrt.
      - Kopiert Dateien der `copy_ignored_files`-Liste (z. B. `.env`, `.env.local`) strikt ueber `dc_core::resolve_confined_path` (kein Symlink-Escape, kein absoluter Pfad, kein `..`).
      - Fuehrt optionales `setup_command` ausschliesslich ueber `sandbox::execute_in_sandbox` mit `writable_root = worktree_path` aus (nur im trusted Workspace).
    - `inspect_worktree_deletion(...)` & `remove_session_worktree(..., force: bool)`:
      - Zaehlt unverbundene Commits (`count_unmerged_commits`) und uncommittete Dateien im Worktree.
      - Wenn `(unmerged_commits > 0 || dirty_files > 0) && !force`: lehnt mit strukturiertem Fehler (`DcErrorCode::PermissionDenied` inkl. exakter Commit-/Dateizahl) ab!
      - Wenn `force: true` oder sauber: entfernt Worktree (`remove_worktree`), raeumt Worktree-Metadaten auf (`prune_worktrees`) und loescht optional den Branch `agent/<kurzname>`.
    - `compute_worktree_review_diff(effective_root, base_commit)` & `apply_review_file_decision(effective_root, base_commit, file_path, hunk_id, decision)`:
      - Berechnet alle Datei-Aenderungen gegen `base_commit` als `Vec<AiFilePatch>` (mit granularen Hunks via `AiFilePatch::from_contents`).
      - Dateibasiertes und hunkbasiertes Verwerfen/Annehmen schreibt atomar ueber `resolve_confined_path` ins Worktree (inkl. Loeschen abgelehnter neuer Dateien und Wiederherstellen abgelehnter geloeschter Dateien).
  - `crates/dc-ai/src/sessions.rs`:
    - Einheitliches Domänenmodell: `ManagedAgentSession`, `ManagedSessionSummary`, `AgentSessionKind` (`BuiltIn` | `Acp`), `ManagedSessionStatus` (`Idle`, `Running`, `AwaitingApproval`, `AwaitingInput`, `Completed`, `Interrupted`, `Cancelled`, `Error`, `Archived`), `SessionIsolationMode` (`Workspace` | `Worktree`), `WorktreeBasePolicy` (`CleanHead` | `StashCopy`), `AgentSessionGlobalSettings`, `SessionGateConfig`, `SessionGateKind` (`Tests` | `Lint` | `Build`), `SessionGateStatus`, `GateCheckResult`, `SessionGateSuiteResult`, `SessionReviewDiff`, `SessionIntegrationStrategy` (`Merge` | `Rebase` | `CherryPick`), `SessionIntegrationResult`, `AgentSessionHubEvent`.
    - `MultiSessionStore`: atomare Persistenz unter `<app_config_dir>/agent-sessions-hub/<workspace-hash>/<session-id>.json` + `index.json` sowie `<app_config_dir>/agent-sessions-hub/settings.json`.
    - `MultiSessionStore::recover_interrupted_sessions(workspace_root, active_ids)`: setzt jede auf Platte als `Running` oder `AwaitingApproval` markierte Sitzung, deren ID nicht in `active_ids` laeuft, automatisch auf `Interrupted`, bewahrt Transkript/Worktree/Kosten/Gates vollstaendig und speichert atomar.
    - `MultiSessionLimitCheck`: erzwingt `max_concurrent_sessions`, `global_budget_usd` und `global_budget_tokens` streng in Rust vor jedem Sitzungsstart / Resume / Multi-Agent-Fan-Out.

### E2 - Parallele Laufzeit & Event-Bus im Tauri-Backend (`apps/ide/src-tauri/src/session_commands.rs`)
- `SessionHubRuntime` in `BackendState`:
  - `active_tasks: AsyncMutex<HashMap<String, ActiveManagedRun>>` (haelt `CancellationHandle`, `agent_kind`, `effective_root`, `source_workspace_root`, Pending-Approval-Metadaten)
  - `events_tx: broadcast::Sender<AgentSessionHubEvent>` (Kapazitaet 512; Relay nutzt `RecvError::Lagged(_) => continue`)
- Parallele Ausfuehrung:
  - **Built-in Agent-Loop v2**: startet als eigener `tokio::spawn`-Task im `effective_root` (Worktree oder Workspace) mit eigenem `AgentSessionEngine`, eigenem `CancellationHandle`, eigenen Approval-/Plan-/Budget-OneShots (weiterhin erreichbar ueber `ai_agent_respond_approval` / `ai_agent_respond_plan` / `ai_agent_respond_budget` via `session_id`!).
  - **ACP-Agent**: startet ueber `state.acp_manager.start_session(...)` mit `cwd = effective_root` und einem `WorktreeAwareIdeAcpHost` (prueft Workspace Trust gegen `source_workspace_root`, confined alle `fs/*`- und `terminal/*`-Zugriffe strikt auf `effective_root`, laedt offene Buffer im Quell-Workspace nur wenn `effective_root == source_workspace_root`). Ein Hintergrund-Task liest `broadcast::Receiver<AcpEvent>` (`Lagged => continue`), aktualisiert Transkript, Kosten, Status (`Running` / `AwaitingApproval` / `Completed` / `Error`) im `MultiSessionStore` und publiziert `AgentSessionHubEvent`s.
  - **Neustart & Exit**: `RunEvent::Exit` ruft `state.session_hub.cancel_all_sync()` zusaetzlich zu `acp_manager.stop_all_sync()` auf; laufende Sitzungen werden bei naechstem Start automatisch als `Interrupted` geladen und lassen sich nahtlos fortsetzen.

### E3 - Pre-Integration-Gates, Integration & Pull Request
- **Tests-Gate**: nutzt `dc-test::discover_workspace_tests` + `run_tests_streaming` direkt im `effective_root` (oder benutzerdefiniertes `tests_command` in `execute_in_sandbox` mit `writable_root = effective_root`).
- **Lint/Format-Gate & Build-Gate**: fuehren das konfigurierte Kommando (oder auto-erkanntes Projekt-Skript wie `pnpm lint` / `cargo clippy` bzw. `pnpm build` / `cargo check`) streng in `execute_in_sandbox` (nur im trusted Workspace!) im `effective_root` aus.
- Gate-Ergebnisse werden atomar auf der Sitzung gespeichert und live via `AgentSessionHubEvent::SessionUpdated` an die GuiExpert Table gestreamt.
- **Uebernahme (`agent_session_integrate`)**:
  1. Verifiziert Trust fuer `source_workspace_root`.
  2. Committet ggf. offene Worktree-Aenderungen sauber auf `agent/<slug>`.
  3. Fuehrt im Quell-Workspace `merge` (`git merge --no-edit <branch>`), `rebase` (`git rebase <branch>`) oder `cherryPick` (`git cherry-pick <base_commit>..<branch>`) aus.
  4. Bei Konflikten (`has_conflicts: true`): liefert `conflicting_files` zurueck; die UI oeffnet sofort `git_conflict_versions(workspaceRoot, file)` im vorhandenen 3-Wege-Merge-Editor (`<dc-file-compare [mode]="'merge'">`).
  5. Bei Erfolg: synchronisiert geoeffnete Editor-Buffer via `reload_open_buffers_for_path` und markiert die Sitzung als integriert.
- **PR erstellen (`agent_session_create_pr`)**:
  - Committet offene Worktree-Aenderungen auf `agent/<slug>`, pusht optional den Branch (`git push -u origin <branch>`) und ruft `dc_git::create_pull_request` (`gh pr create` / `glab mr create`) auf.

### E4 - Frontend: Agent-Sessions-Zentrale (GuiExpert Table), Review-UI, Multi-Agent-Vergleich & 6 Einstiege
- Neues Modul in `packages/ide-workbench/src/ai-agent/`:
  - `agent-sessions.models.ts` - typisierte DTOs & `AGENT_SESSIONS_BACKEND_API`-Token (mit Browser-Fallback fuer `pnpm start` / Unit-Tests, aber 0 Fakes im Desktop-Pfad!).
  - `agent-sessions.service.ts` - Signal-basierter zentraler Multi-Session-Store:
    - Abonniert `agent_session_subscribe_events` einmalig beim Workbench-Start.
    - Erkennt Statusuebergaenge in `awaitingApproval`, `completed`, `error` und triggert **Notification Center** (`ServicesPanelService.pushNotification`) UND **OS-Notification** (`window.Notification` wenn erlaubt, plus sicherer Fallback).
    - Steuert Draft-Pre-Fill fuer alle 6 "Neue Aufgabe"-Einstiege (`openNewTaskComposer(draft)`).
  - `agent-sessions-panel.component.ts` (`<dc-agent-sessions-panel>`) - eigenes Tool-Window (`agent-sessions`) mit:
    - **GuiExpert Table (`<dc-data-grid>`)** mit den 8 Pflichtspalten: `Titel`, `Agent`, `Branch / Worktree`, `Status`, `Dateien`, `Gates`, `Kosten`, `Dauer`.
    - Aktionsleiste: `New Task`, `Multi-Agent Compare`, `Open`, `Review`, `Stop`, `Resume`, `Duplicate`, `Archive`, `Delete Worktree` (mit explizitem Rueckfrage-Dialog inkl. Unmerged-Commit-Zaehler), `Settings`.
    - **Review-Subansicht** fuer die gewaehlte Sitzung:
      - Dateiliste & Hunks gegen `base_commit`, Datei-/Hunk-Buttons `Accept` / `Reject` + `Open in Diff Viewer`.
      - **Inline-Kommentar an den Agenten** ("Aendere das so"): Datei + Zeile + Diff-Kontext + Kommentarfeld -> sendet gezielten Folge-Prompt an genau diese Sitzung.
      - **Pre-Integration-Gates-Leiste**: Checkboxen fuer `Tests`, `Lint`, `Build` + `Run Gates`-Button + Live-Ergebnis & Log-Vorschau.
      - **Integration-Leiste**: `Merge`, `Rebase`, `Cherry-pick` (bei Konflikten automatisches Oeffnen im 3-Wege-Merge-Editor) und `Create Pull Request`.
    - **Multi-Agent-Vergleichsansicht**: nebeneinanderliegende Karten pro Agent in derselben `comparisonGroupId` mit Status, Branch, geaenderten Dateien, Gates, Kosten, Dauer, Diff-Inspektion und direktem `Integrate Winner`.
- **Verbindung zum `<dc-ai-agent-panel>`**:
  - `Open` in der Sessions-Zentrale aktiviert `activeManagedSessionId` in `AiAgentService`, laedt Transkript, Worktree-Pfad, Pending Approvals (Built-in oder ACP) und wechselt das rechte Dock auf `ai-agent`, waehrend alle anderen Sitzungen im Hintergrund weiterlaufen!
  - Schliessen oder Wechseln des Agent-Panels stoppt keine Hintergrund-Sitzung.
- **Alle 6 "Neue Aufgabe"-Einstiege**:
  1. **Agent-Sessions-Zentrale**: `+ New Task` & `Multi-Agent Compare` Buttons.
  2. **Selektion im Editor**: Action `ai.newAgentTaskFromSelection` im `ActionCatalogService` + Editor-Kontextmenue (`editor-context-menus.helper.ts`).
  3. **Problems-Eintrag**: Button `"Fix with Agent"` (`fixWithAgentRequested`) in `ProblemsPanelComponent`.
  4. **Fehlgeschlagener Test**: Button `"Fix with Agent"` (`fixWithAgentRequested`) an fehlgeschlagenen Tests in `TestExplorerComponent`.
  5. **PR-Review-Kommentar**: Button `"Fix with Agent"` (`fixPrCommentWithAgentRequested`) an PR-Kommentaren in `GitAdvancedPanelsComponent` -> `GitBrowserComponent`.
  6. **TODO-Explorer**: Button `"Send to Agent"` (`delegateToAgentRequested`) an TODO-Eintraegen in `TodoPanelComponent`.

---

## 3. IPC-Vertraege (17 neue Tauri-Commands, 0 `config_dir`-Parameter)

| Command | Input | Output | Trust-Guard |
|---|---|---|---|
| `agent_session_get_settings` | - | `AgentSessionGlobalSettings` | Read-only (Safe) |
| `agent_session_save_settings` | `settings: AgentSessionGlobalSettings` | `AgentSessionGlobalSettings` | `require_trusted_workspace_or_active` |
| `agent_session_list` | `workspace_root: String, include_archived?: bool` | `Vec<ManagedSessionSummary>` | `require_trusted_workspace_or_active` |
| `agent_session_get` | `workspace_root: String, session_id: String` | `ManagedAgentSession` | `require_trusted_workspace_or_active` |
| `agent_session_subscribe_events` | `on_event: Channel<AgentSessionHubEvent>` | `()` | Safe subscription |
| `agent_session_create_and_start` | `request: CreateAgentSessionRequest` | `ManagedAgentSession` | `require_trusted_workspace_or_active` |
| `agent_session_start_multi` | `request: StartMultiAgentRequest` | `Vec<ManagedAgentSession>` | `require_trusted_workspace_or_active` |
| `agent_session_send_prompt` | `workspace_root: String, session_id: String, prompt: String` | `ManagedAgentSession` | `require_trusted_workspace_or_active` |
| `agent_session_stop` | `workspace_root: String, session_id: String` | `ManagedAgentSession` | Safe cancellation |
| `agent_session_resume` | `workspace_root: String, session_id: String, prompt?: String` | `ManagedAgentSession` | `require_trusted_workspace_or_active` |
| `agent_session_duplicate` | `workspace_root: String, session_id: String, auto_start?: bool` | `ManagedAgentSession` | `require_trusted_workspace_or_active` |
| `agent_session_archive` | `workspace_root: String, session_id: String, archived: bool` | `ManagedAgentSession` | `require_trusted_workspace_or_active` |
| `agent_session_delete_worktree` | `workspace_root: String, session_id: String, delete_branch: bool, force: bool` | `WorktreeDeletionReport` | `require_trusted_workspace_or_active` |
| `agent_session_get_review_diff` | `workspace_root: String, session_id: String` | `SessionReviewDiff` | `require_trusted_workspace_or_active` |
| `agent_session_apply_review_decision` | `workspace_root: String, session_id: String, file_path: String, hunk_id?: String, decision: String` | `SessionReviewDiff` | `require_trusted_workspace_or_active` |
| `agent_session_send_inline_comment` | `request: InlineReviewCommentRequest` | `ManagedAgentSession` | `require_trusted_workspace_or_active` |
| `agent_session_run_gates` | `workspace_root: String, session_id: String, gates: SessionGateConfig` | `SessionGateSuiteResult` | `require_trusted_workspace_or_active` |
| `agent_session_integrate` | `workspace_root: String, session_id: String, strategy: SessionIntegrationStrategy, commit_message?: String` | `SessionIntegrationResult` | `require_trusted_workspace_or_active` |
| `agent_session_create_pr` | `request: SessionCreatePrRequest` | `CreatePullRequestResult` | `require_trusted_workspace_or_active` |

*(Alle 19 Commands werden 1:1 in `lib.rs`, `command_manifest.rs`, `permissions/main-ide.toml` (NICHT `detached-editor.toml`), `scripts/check-ipc-wiring.mjs` (`DANGEROUS_COMMANDS` + `forbiddenInDetached`), `apps/ide/src-tauri/src/trust.rs` und `export_ipc_types.rs` verdrahtet.)*

---

## 4. Sicherheits- & Trust-Design

1. **Workspace Trust**: Alle mutierenden, Git-, Agent-, ACP-, Setup- und Gate-Commands pruefen zwingend `require_trusted_workspace_or_active(Some(&workspace_root), &state)` (niemals ungeprueft gegen beliebige Pfade!). Im Restricted Mode werden alle 17 gefaehrlichen `agent_session_*`-Commands mit `DcErrorCode::PermissionDenied` abgewiesen (getestet in `apps/ide/src-tauri/src/trust.rs`).
2. **Worktree-Isolation & Path Confinement**:
   - Worktree-Verzeichnisse liegen zwingend ausserhalb von `workspace_root` (Validierung verhindert Verschachtelung & `..`-Traversal).
   - Alle `copy_ignored_files`-Kopien laufen durch `dc_core::resolve_confined_path` sowohl fuer Quelle (`workspace_root`) als auch Ziel (`worktree_path`) - kein Symlink-Escape moeglich.
   - `WorktreeAwareIdeAcpHost` prueft Trust gegen `source_workspace_root`, aber confined saemtliche Datei-/Terminal-Operationen strikt auf `worktree_path`.
3. **OS-Sandbox fuer Setup & Gates**:
   - `setup_command`, `lint_command`, `build_command` und optionale benutzerdefinierte `tests_command` laufen ueber `dc_ai::sandbox::execute_in_sandbox` mit `writable_root = effective_root` (Netzwerk aus, Schreibzugriff nur im Worktree).
4. **Hardened Git**: Alle neuen `dc-git`-Operationen nutzen `apply_hardened_git_args` (`core.fsmonitor=false`, `diff.external=false`, `protocol.ext.allow=never`, `core.sshCommand=false` auf lokalen Befehlen, `LC_ALL=C`, `GIT_TERMINAL_PROMPT=0`).
5. **Kein `config_dir`-Parameter**: Saemtliche Speicherpfade (`agent-sessions-hub`, Standard-`worktrees/`) werden ausschliesslich in Rust aus `app_config_dir()` bestimmt.

---

## 5. Testplan

1. **Rust-Unit- & Integrationstests (`crates/dc-git`, `crates/dc-ai`, `apps/ide/src-tauri`) mit `tempfile::TempDir`-Git-Repos:**
   - Worktree-Anlage (`agent/<slug>`) ausserhalb des Repos und saubere Bereinigung.
   - Schutz uncommitteter Nutzeraenderungen: sowohl `CleanHead` (Worktree sauber, Nutzer-Working-Tree intakt) als auch `StashCopy` (Worktree erhaelt Kopie, Nutzer-Working-Tree 100 % unveraendert).
   - Zwei parallele Sitzungen aendern **dieselbe Datei** gleichzeitig in getrennten Worktrees ohne Kollision; Review-Diffs beider Sitzungen sind sauber getrennt.
   - Wiederherstellung nach simuliertem Neustart (`Running`/`AwaitingApproval` -> `Interrupted`, vollstaendiger Erhalt von Transkript, Worktree, Kosten und Gates).
   - Loeschschutz bei unverbundenen Commits (`force: false` abgelehnt mit exakter Commit-Anzahl; `force: true` loescht Worktree + Branch sauber).
   - Setup-Kommando (sandboxed) + Copy-Liste (confined + Symlink-Escape-Ablehnung) + Merge/Rebase/Cherry-Pick + echte Konflikt-Erkennung (`has_conflicts == true`, `conflicting_files`) + `max_concurrent_sessions` & Gesamtbudget-Limits.
   - Restricted-Mode-Trust-Tests in `apps/ide/src-tauri/src/trust.rs`.
2. **Vitest (`packages/ide-workbench/src/ai-agent/agent-sessions.spec.ts` + `apps/ide/src/app/ipc-contract-generated.spec.ts`):**
   - Statusuebergaenge (`running` -> `awaitingApproval` -> `completed` / `error` / `interrupted`).
   - Benachrichtigungen ins Notification Center (`ServicesPanelService`) + OS-Notification-Dispatch.
   - Multi-Agent-Vergleich, Inline-Kommentar-Prompting, Worktree-Delete-Rueckfrage und alle 6 Entry-Points.
   - `ts-rs`-Vertragstest fuer alle neuen `agent_session_*`-DTOs & `TauriAgentSessionsBackend`.
3. **Real-Desktop-E2E (`e2e/desktop/agent-sessions.spec.ts`, echte kompilierte Tauri-App ohne `SKIP_BUILD`):**
   - Echtes `tempfile`-Git-Repo + `dc-fake-acp-agent` (via `.dc/acp.json`):
     1. Zwei parallele Sitzungen gleichzeitig in getrennten Worktrees starten (beide bearbeiten dieselbe Datei `src/math.ts` mit unterschiedlichem Ziel ohne Kollision).
     2. Darstellung beider Sitzungen in der GuiExpert-Table-Sessions-Zentrale pruefen (Titel, Agent, Branch `agent/...`, Status, geaenderte Dateien).
     3. Review-Ansicht oeffnen, echten Diff gegen `base_commit` pruefen.
     4. Tests-Gate (`dc-test` / Vitest) im Worktree ausfuehren und gruenes Gate-Badge in der Sitzungszeile verifizieren.
     5. Gewinner-Sitzung per `Merge` in den Hauptbranch uebernehmen und den gemergten Dateiinhalt direkt auf Platte im Quell-Repo verifizieren!
4. **Vollstaendige Gates:** `pnpm ipc:types:generate`, `pnpm check`, `cargo check -p dev-commander-ide --release`, `pnpm test:e2e:desktop` (0 failed, 0 skipped).
