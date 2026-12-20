# Design Note: Paket C Track 1 - 033 Polishing & In-IDE PR/MR Creation

> **Scope:** Track 1 of Paket C (closing Prompt `033` Restliste items #2 and #3 on top of Prompt `035` Hosting Accounts).
> **Dependencies:** `prompts/done/033-git-context-menu-sync-branching-stash-and-hosting.design.md` (Sections 7-9), `prompts/035-clone-repository-hosting-accounts-und-repository-browser.design.md`.
> **Status:** Design written prior to code changes.

---

## 1. Goals & Constraints

1. **033-Polishing (`packages/git-browser/src/git-modals.component.ts` & `git-browser-ops.service.ts`):**
   - Full EN/DE localization with genuine German umlauts (`ä`, `ö`, `ü`, `ß`, `Ä`, `Ö`, `Ü`) for the four legacy modals (`Merge...`, `Reset HEAD...`, `New Tag...`, `Manage Remotes...`) plus the confirmation modal and VCS Operations popup, enforced via `ENFORCED_TEMPLATES` in `scripts/check-i18n.mjs`.
   - Clean dirty-buffer saving and stopped-operation handling matching the 033 contract (`GitWorkingCopyHost`, `runOnWorkingCopy`, `runWithoutSaving`, K-1, W2).
2. **In-IDE PR/MR Creation (GitHub, GitHub Enterprise, GitLab):**
   - Extend `crates/dc-git/src/hosting/` with REST API PR/MR creation and remote-to-account matching, reusing `resolve_account_and_token_for_api` and `ReqwestHostingApi` redirect/host hardening with zero token leakage.
   - Thin async Tauri IPC commands guarded by strict Workspace Trust (`require_trusted_local_workspace`), registered in IDE, standalone `git-browser-app` / `dc-tauri-bridge`, permissions, and `scripts/check-ipc-wiring.mjs` (including `forbiddenInDetached`).
   - Lazy-loaded In-IDE PR/MR creation dialog triggered from `Create Pull Request...` / `Create Merge Request...` when a connected hosting account matches the repository's remote; clean system-browser URL fallback when no connected account matches.
3. **Non-Negotiable Limits:**
   - Zero mocks/demo data in the Desktop path.
   - Initial bundle stays < 1.35 MB raw (PR/MR dialog loaded inside `@defer`).
   - No new source file > 1,000 lines; no allowlisted file grown above its cap (`crates/dc-git/src/pr.rs` and `apps/tauri-bridge/src/git.rs` remain untouched; `packages/git-browser/src/git-browser.component.ts` stays <= 999 lines; `packages/git-browser/src/git-backend.in-memory.ts` stays <= 997 lines).
   - Design tokens (`--dc-*`, `--ed-*`, `--syn-*`) only; zero hardcoded colors.
   - Zero token exposure in IPC DTOs, URLs, `argv`, errors, or logs.

---

## 2. Architecture: 033-Polishing (Legacy Git Modals)

### 2.1 Localization & Accessibility
- Add `packages/git-browser/src/git-modals.component.ts` to `ENFORCED_TEMPLATES` in `scripts/check-i18n.mjs`.
- Move all modal titles, labels, placeholders, aria-labels, empty states, confirmation prompts, and action buttons into `packages/ui-kit/src/i18n/catalogs/en-git.ts` and `de-git.ts` (genuine umlauts in DE).
- Follow Modern Web Guidance for accessible forms and dialogs:
  - Explicit `<label for="...">` linked to control `id`s (never placeholder-only labeling).
  - Disambiguated accessible names for repeated per-row Remove buttons (`Remove remote {name}`).
  - Inline error alerts (`role="alert"`) when a pre-save or Git action fails inside the modal.
  - Native `<dialog>` via `ModalDialogComponent` (`showModal()`, focus trap, `Esc` dismiss, focus return).

### 2.2 Dirty-Buffer Saving & K-1 / W2 Semantics
`GitBrowserComponent` receives an optional `workingCopy = input<GitWorkingCopyHost | null>(null)` input (bound in `workbench-bottom-dock.component.ts` and `workbench-editor-panel-tab.component.ts` to a shared `WorkbenchGitWorkingCopy` instance; `null` in standalone `git-browser-app` where no editor exists).

| Modal | Operation Effect | W2 (Stopped Operation) | Dirty-Buffer Policy |
|---|---|---|---|
| **Merge...** | Mutates working tree & HEAD | Loads `operationInProgress`; shows `<dc-git-operation-note>` and disables Merge while stopped | Shows `<dc-git-unsaved-note>`; runs via `runOnWorkingCopy` (`exclusive` -> `saveUnsaved` -> `mergeBranch` -> `afterWorkingTreeChange`). Save failure aborts before Git runs. |
| **Reset HEAD... (`--soft`, `--mixed`)** | Moves HEAD / resets index (preserves working tree) | Loads `operationInProgress`; shows `<dc-git-operation-note>` and disables Reset while stopped | Shows `<dc-git-unsaved-note>`; after confirmation runs via `runOnWorkingCopy` (`exclusive` -> `saveUnsaved` -> `reset` -> `afterWorkingTreeChange`). Save failure aborts before Git runs. |
| **Reset HEAD... (`--hard`)** | Hard-resets tracked working tree on disk | Same W2 guard | **K-1 protection:** Runs via `runWithoutSaving` (`exclusive` -> `reset` -> `afterWorkingTreeChange`) and displays an explicit warning note when unsaved buffers exist, so unsaved editor changes are never silently saved into a hard reset that would wipe them; open dirty buffers keep their text and trigger "File Changed on Disk". |
| **New Tag...** | Creates a Git ref (does not rewrite working tree) | Not blocked by working tree; runs inside `workingCopy.exclusive` | Runs cleanly serialized via `exclusive` (when host provided) and refreshes repository state/facts. |
| **Manage Remotes...** | Edits `.git/config` remotes | Runs inside `workingCopy.exclusive` | Serialized via `exclusive` and refreshes repository facts so `Git >` menu (`remoteCount`, `hostingProvider`) updates immediately. |

When `workingCopy()` is `null` but `saveBeforeGit()` is provided (e.g., legacy callers/tests), Merge and non-hard Reset fall back to calling `saveBeforeGit()` before Git runs, aborting if saving rejects.

---

## 3. Architecture: In-IDE PR/MR Creation

### 3.1 Rust Core (`crates/dc-git/src/hosting/pr_create.rs`)
New submodule `hosting/pr_create.rs` (plus `hosting/pr_create_tests.rs`), exported through `hosting/mod.rs` and `dc-git/src/lib.rs`:

- **Remote-to-Account Matching:**
  - `match_remote_url_to_accounts(remote_url, accounts)`: parses HTTPS/HTTP/SSH/SCP via `hosting_links::parse_remote_url`.
    - For HTTP(S) remotes: strips default ports (`:443`/`:80`) and requires exact case-insensitive `host[:port]` match against `account.host`.
    - For SSH/SCP remotes: matches bare hostname (preferring accounts without an explicit HTTP port).
    - Strips any optional self-hosted server base path derived from `account.api_base_url` (e.g. `/gitlab` before `/api/v4`) from the remote path segments.
    - Enforces path shape: exactly 2 segments (`owner/repo`) for GitHub / GitHub Enterprise; >= 2 segments (supporting nested groups) for GitLab.
  - `prepare_pull_request_context(repo, accounts) -> DcResult<Option<HostingPullRequestContext>>`:
    - Orders configured remotes identically to `GitRepo::build_remote_web_url` (upstream remote -> `origin` -> remaining remotes).
    - Returns `Ok(None)` if no remote matches a saved account (triggering the web browser fallback in the IDE).
    - Populates `remote_name`, `provider`, `host`, `repository_path`, `repo_web_url`, matched `accounts` (sorted with `state == Ok` first), `current_branch`, `upstream_branch`, `default_base_branch` (from `refs/remotes/<remote>/HEAD`, fallback `main`/`master`), `candidate_branches`, and `suggested_title` (from `HEAD` commit subject when on a non-base branch).
- **REST API PR/MR Creation (`HostingApi::create_pull_request` on `ReqwestHostingApi`):**
  - **GitHub / GitHub Enterprise:** `POST {api_base_url}/repos/{owner}/{repo}/pulls` with JSON `{ title, body, head, base, draft }`, headers `Authorization: Bearer <token>`, `Accept: application/vnd.github+json`, `X-GitHub-Api-Version: 2022-11-28`, `Content-Type: application/json`.
  - **GitLab:** `POST {api_base_url}/projects/{url_encoded_path}/merge_requests` with JSON `{ source_branch, target_branch, title, description }`; when `draft == true` and title does not already start with `Draft:` (case-insensitive), prefixes `"Draft: "`. Headers `Authorization: Bearer <token>`, `Accept: application/json`, `Content-Type: application/json`.
  - **Error Classification:** Adds `HostingFailureKind::ValidationFailed` (`errors.hosting.validationFailed`, `DcErrorCode::InvalidInput`) for GitHub `422` (extracting `errors[].message` details such as duplicate PR or invalid branch) and GitLab `400`/`409`/`422` (parsing string/array/object `message`). Reuses `classify_github_error` / `classify_gitlab_error` for `401`, `403`, `404`, `429`, `5xx`.
  - **Security Hardening:**
    - Reuses `ReqwestHostingApi` timeouts (10 s connect / 20 s total), 4 MiB response streaming limit, and custom same-origin redirect policy blocking cross-host, cross-port, or `https -> http` redirects so `Authorization` / `PRIVATE-TOKEN` headers never leak.
    - Explicitly redacts the active token (in addition to `dc_core::redact_secrets_in_text`) from every error message.
    - Validates the returned PR/MR web URL (`html_url` / `web_url`) against the account's normalized `host` and allowed scheme (`https`, or `http` strictly for loopback) before returning it.
    - Validates non-empty `title`, non-empty `head_branch` and `base_branch`, `head_branch != base_branch`, and rejects control characters.
    - Does NOT degrade `VcsAccountState` on `ValidationFailed` or `NotFound`; only updates persisted state on auth/network errors.

### 3.2 IPC Contract & Trust Model

| Command | Arguments | Return DTO | Trust Guard |
|---|---|---|---|
| `git_hosting_prepare_pull_request` | `repoPath: string` | `HostingPullRequestContext \| null` | `require_trusted_local_workspace(Some(&repo_path), &state)` |
| `git_hosting_create_pull_request` | `request: HostingCreatePullRequestRequest` | `HostingCreatedPullRequest` | `require_trusted_local_workspace(Some(&request.repo_path), &state)` |

- **Strict Trust Guard (`require_trusted_local_workspace`):**
  - Rejects Restricted Mode (untrusted local workspace or untrusted `repoPath`) with `PermissionDenied` (`errors.restrictedMode`).
  - Rejects Remote Workspaces (`state.connection.is_remote()`, `active_workspace_root` starting with `remote://`, or `repoPath` starting with `remote://`).
  - Rejects Welcome Screen / empty `repoPath` (unlike account-listing commands, PR/MR creation operates on a concrete local repository and is NOT in `WELCOME_SAFE_ONBOARDING_COMMANDS`).
  - Both commands are added to `DANGEROUS_COMMANDS` and `forbiddenInDetached` in `scripts/check-ipc-wiring.mjs`, registered in IDE (`apps/ide/src-tauri`) and standalone `git-browser-app` (`apps/tauri-bridge/src/git_hosting.rs`), and their DTOs are registered in `apps/ide/src-tauri/examples/ipc_export_git/mod.rs`.
- **Context Menu Discovery for Custom-Host GHES/GitLab:**
  - In local trusted `git_repo_context_summary` (IDE & bridge), when `hosting_provider` is `None` by hostname heuristic alone (`provider_for_host`), checks saved `VcsAccount`s via `match_remote_url_to_accounts` so self-hosted GHES/GitLab repos (including loopback E2E hosts) expose the `GitHub >` / `GitLab >` submenu and `Create Pull Request...` / `Create Merge Request...` cleanly.
- **No Token in DTOs:** `HostingPullRequestContext`, `HostingCreatePullRequestRequest`, and `HostingCreatedPullRequest` contain zero secret/token fields. Rust resolves the repository's remote URL from the trusted local `repoPath`, verifies the remote matches `account_id`, and fetches the token on demand via `resolve_account_and_token_for_api` inside `spawn_blocking`.

### 3.3 Frontend Flow & Lazy Loading
- `GitSyncActionOps.createPullRequest(target)`:
  1. Calls `gitBackend.prepareHostingPullRequest?.(target.root)`.
  2. If a matched context with >= 1 connected account is returned -> sets `syncRequest.set({ kind: 'createPullRequest', repoPath: target.root, prContext })`, rendering the lazy-loaded `<dc-git-create-pr-dialog>` inside `@defer` (`WorkbenchGitSyncDialogsComponent`).
  3. If `null` (no matching connected account) -> falls back directly to the 033 system-browser flow (`buildRemoteWebUrl` + `pullRequestUrl` + `openExternalUrl`, or `git.toast.pushBranchFirst` when no upstream).
- `GitCreatePrDialogComponent` (`packages/git-browser/src/git-create-pr-dialog.component.ts`):
  - Displays matched provider, repository (`owner/repo` or `group/sub/project`), host, and account (selector when multiple accounts match).
  - Editable Title, Description, Head branch & Base branch selectors, Draft checkbox, Create button, and "Open on GitHub/GitLab instead" fallback button.
  - Validation on blur and submit (`aria-invalid="false"` initially, flipped to `"true"` with dynamic `aria-describedby` and focus routing to first invalid field on failed submit, per Modern Web Guidance).
  - On success: displays PR/MR number (`#N` / `!N`), title, route, draft indicator, and clickable link button that invokes `openExternalUrl`.
- Browser fallback (`InMemoryGitHostingBackend`): implements `prepareHostingPullRequest` and `createHostingPullRequest` deterministically for `pnpm start` and Vitest.

---

## 4. Test Plan

| Layer | File | Coverage |
|---|---|---|
| Rust Unit & Loopback HTTP | `crates/dc-git/src/hosting/pr_create_tests.rs` | Remote-to-account matching (GitHub, GHES custom host/port/base-path, GitLab nested groups, SSH/SCP, non-matching host); real local loopback HTTP server testing GitHub `POST /repos/{owner}/{repo}/pulls`, GHES `/api/v3/...`, GitLab `POST /api/v4/projects/{encoded}/merge_requests`, Draft mode (JSON `draft: true` vs `"Draft: "` prefix without double-prefixing), 401/403/422/409 error mapping, cross-host redirect blocking (target receives 0 requests/headers), foreign `html_url` rejection, and asserting token never appears in errors or responses. |
| Rust Trust Tests | `apps/ide/src-tauri/src/git_hosting_trust_tests.rs`, `apps/tauri-bridge/src/git_hosting.rs` | `git_hosting_prepare_pull_request` and `git_hosting_create_pull_request` rejected in Restricted Mode, Remote Workspace, and Welcome/empty path; allowed in Trusted Local Workspace. |
| Vitest (033 Modals) | `apps/ide/src/app/git-modals-polishing.spec.ts` | EN & DE localization (with genuine umlauts) for all modals in `git-modals.component.ts`, dirty-buffer save before Merge & Reset `--soft`/`--mixed`, K-1 no-save protection on Reset `--hard`, W2 stopped-operation blocking + Abort, disabled/validation states, ARIA & focus behavior. |
| Vitest (In-IDE PR/MR) | `apps/ide/src/app/git-create-pr-dialog.spec.ts` | Matching account opens In-IDE dialog, pre-populated branches, draft toggle, validation (`aria-invalid` / `aria-describedby` / same head==base), API error display without token, success state with PR/MR number & clickable link (`openExternalUrl`), "Open on GitHub/GitLab instead" fallback button, no matching account -> direct browser fallback, EN/DE i18n, Tauri adapter contract. |
| Playwright Web AXE | `e2e/git-pr-mr-a11y.spec.ts` | WCAG 2 A/AA axe checks in light & dark themes on the PR/MR dialog and localized legacy Git modals. |
| Desktop E2E | `e2e/desktop/git-pr-mr-create.spec.ts` | Real Tauri Desktop test against local loopback HTTP server + `DC_DESKTOP_E2E_SECRET_STORE_FILE` + `DC_DESKTOP_E2E_OPENED_URLS_FILE`: (1) connected account -> In-IDE PR creation + Draft + success link opens recorded URL; (2) no matching account -> fallback opens web URL; (3) localized legacy Git modal + dirty-buffer save before Merge. |
