import { Injectable, inject } from '@angular/core';
import { DIFF_BACKEND_API, InMemoryDiffBackend } from '@dev-commander/file-compare';
import { ChangedFileEntry, CommitFilter, GIT_BACKEND_API, ResetMode } from './git-backend.api';
import type { GitBrowserHost } from './git-browser.renderers';
import { VcsOperationItem } from './git-browser.renderers';
import type { GitHistoryRestoreEvent } from './git-file-history-tab.component';

@Injectable()
export class GitBrowserOpsService {
  private readonly backend = inject(GIT_BACKEND_API);
  private readonly diffBackend =
    inject(DIFF_BACKEND_API, { optional: true }) ?? new InMemoryDiffBackend();
  private gb!: GitBrowserHost;
  private repoLoadSeq = 0;
  private pendingEditorSave: Promise<number> | null = null;
  private logLoadSeq = 0;
  private activeResizeCleanup: (() => void) | null = null;

  attach(host: GitBrowserHost): void {
    this.gb = host;
  }

  dispose(): void {
    this.activeResizeCleanup?.();
  }

  bumpLoadSequences(): void {
    this.repoLoadSeq += 1;
    this.logLoadSeq += 1;
  }

  startPaneResize(event: PointerEvent, pane: 'branch' | 'detail' | 'staging'): void {
    event.preventDefault();
    this.activeResizeCleanup?.();
    const sash = event.currentTarget as HTMLElement | null;
    sash?.classList.add('dragging');
    const startX = event.clientX;
    const startWidth =
      pane === 'branch'
        ? this.gb.branchPaneWidth()
        : pane === 'detail'
          ? this.gb.detailPaneWidth()
          : this.gb.stagingPaneWidth();
    const prevUserSelect = document.body.style.userSelect;
    const prevCursor = document.body.style.cursor;
    document.body.style.userSelect = 'none';
    document.body.style.cursor = 'col-resize';

    const onMove = (moveEvent: PointerEvent) => {
      const dx = moveEvent.clientX - startX;
      if (pane === 'branch') {
        this.gb.branchPaneWidth.set(Math.min(520, Math.max(140, Math.round(startWidth + dx))));
      } else if (pane === 'detail') {
        this.gb.detailPaneWidth.set(Math.min(680, Math.max(200, Math.round(startWidth - dx))));
      } else {
        this.gb.stagingPaneWidth.set(Math.min(680, Math.max(240, Math.round(startWidth + dx))));
      }
      this.gb.commitTableApi()?.repaintHard();
    };

    const cleanup = () => {
      sash?.classList.remove('dragging');
      document.body.style.userSelect = prevUserSelect;
      document.body.style.cursor = prevCursor;
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', cleanup);
      window.removeEventListener('pointercancel', cleanup);
      this.activeResizeCleanup = null;
      this.gb.commitTableApi()?.repaintHard();
    };

    this.activeResizeCleanup = cleanup;
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', cleanup);
    window.addEventListener('pointercancel', cleanup);
  }

  onPaneSashKeydown(event: KeyboardEvent, pane: 'branch' | 'detail' | 'staging'): void {
    const step = event.shiftKey ? 40 : 16;
    const sign = event.key === 'ArrowLeft' ? -1 : event.key === 'ArrowRight' ? 1 : 0;
    if (sign === 0) return;
    event.preventDefault();
    if (pane === 'branch') {
      this.gb.branchPaneWidth.update((w) => Math.min(520, Math.max(140, w + sign * step)));
    } else if (pane === 'detail') {
      this.gb.detailPaneWidth.update((w) => Math.min(680, Math.max(200, w - sign * step)));
    } else {
      this.gb.stagingPaneWidth.update((w) => Math.min(680, Math.max(240, w + sign * step)));
    }
    this.gb.commitTableApi()?.repaintHard();
  }

  async onHistoryRestoreRequested(ev: GitHistoryRestoreEvent): Promise<void> {
    const repo = this.gb.repoPath().trim().replace(/\\/g, '/').replace(/\/+$/, '');
    const normalizedRel = ev.path.replace(/\\/g, '/').replace(/^\/+/, '');
    const isAbs = ev.path.startsWith('/') || /^[A-Za-z]:[\\/]/.test(ev.path);
    const absPath =
      repo && !isAbs && !normalizedRel.startsWith(repo) ? `${repo}/${normalizedRel}` : ev.path;
    try {
      if (this.diffBackend.saveTextFile) {
        await this.diffBackend.saveTextFile(absPath, ev.content);
      }
      this.gb.saveFileRequested.emit({ side: 'right', path: absPath, content: ev.content });
      this.gb.notify(`Restored ${ev.path} from commit ${ev.commitShortHash}.`, false);
    } catch (err: unknown) {
      this.gb.notify(err instanceof Error ? err.message : `Failed to restore ${ev.path}`, true);
    }
  }

  async selectCommit(hash: string): Promise<void> {
    try {
      const detail = await this.backend.getCommitDetail(this.gb.repoPath(), hash);
      this.gb.selectedDetail.set(detail);
      this.gb.activeLogDiff.set(null);
      this.gb.commitSelected.emit(detail);
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Failed to load commit details', true);
    }
  }

  async openCommitFileDiff(hash: string, file: ChangedFileEntry): Promise<void> {
    try {
      const pair = await this.backend.getCommitFileDiff(this.gb.repoPath(), hash, file.path);
      this.gb.activeLogDiff.set(pair);
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Failed to load file diff', true);
    }
  }

  /**
   * Saves unsaved editor files through the host's `saveBeforeGit` hook; resolves to how many were
   * saved. Only for user actions in the panel (focus, Refresh, stage, commit): background reloads
   * must not save, or they would bypass the IDE's unsaved-changes guards. Overlapping calls share
   * one save. A failed save is reported, Git still runs.
   */
  saveEditorFiles(): Promise<number> {
    const hook = this.gb.saveBeforeGit();
    if (!hook) return Promise.resolve(0);
    if (!this.pendingEditorSave) {
      this.pendingEditorSave = hook()
        .catch((err: unknown) => {
          this.gb.notify(
            err instanceof Error
              ? `Could not save editor files: ${err.message}`
              : 'Could not save editor files',
            true,
          );
          return 0;
        })
        .finally(() => {
          this.pendingEditorSave = null;
        });
    }
    return this.pendingEditorSave;
  }

  /** Saves unsaved editor files and reloads the status if that changed anything on disk. */
  async syncUnsavedEditorFiles(): Promise<void> {
    if ((await this.saveEditorFiles()) > 0) {
      await this.reloadStatus();
    }
  }

  async loadRepositoryState(repo: string): Promise<void> {
    const trimmed = repo.trim();
    if (!trimmed) {
      this.gb.resetRepositoryState();
      this.gb.isGitRepo.set(false);
      this.gb.nonGitReason.set('Open a folder with a Git repository to view commits and changes.');
      return;
    }
    const seq = ++this.repoLoadSeq;
    try {
      const [status, branches, worktrees, stashes] = await Promise.all([
        this.backend.getStatus(trimmed),
        this.backend.listBranchesAndTags(trimmed),
        this.backend.listWorktrees(trimmed),
        this.backend.stashList(trimmed),
      ]);
      if (seq !== this.repoLoadSeq || this.gb.repoPath().trim() !== trimmed) return;
      this.gb.isGitRepo.set(true);
      this.gb.nonGitReason.set(null);
      this.gb.status.set(status);
      this.gb.statusChanged.emit(status);
      this.gb.branches.set(branches);
      this.gb.worktrees.set(worktrees);
      this.gb.stashes.set(stashes);
    } catch (err) {
      if (seq !== this.repoLoadSeq) return;
      this.gb.resetRepositoryState();
      this.gb.isGitRepo.set(false);
      this.gb.nonGitReason.set(
        err instanceof Error ? err.message : 'Folder is not a Git repository.',
      );
    }
  }

  async reloadStatus(): Promise<void> {
    const trimmed = this.gb.repoPath().trim();
    if (!trimmed) return;
    try {
      const next = await this.backend.getStatus(trimmed);
      if (this.gb.repoPath().trim() === trimmed) {
        this.gb.status.set(next);
        this.gb.statusChanged.emit(next);
      }
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Failed to refresh Git status', true);
    }
  }

  async loadCommitLog(repo: string, filter: CommitFilter): Promise<void> {
    const trimmed = repo.trim();
    if (!trimmed) {
      this.gb.commitRows.set([]);
      this.gb.selectedDetail.set(null);
      this.gb.activeLogDiff.set(null);
      return;
    }
    const seq = ++this.logLoadSeq;
    try {
      const rows = await this.backend.logCommits(trimmed, filter);
      if (seq !== this.logLoadSeq || this.gb.repoPath().trim() !== trimmed) return;
      this.gb.commitRows.set(rows);
      if (!filter.author) {
        const nextAuthors = new Set<string>(this.gb.knownAuthors());
        for (const r of rows) nextAuthors.add(r.commit.author);
        this.gb.knownAuthors.set([...nextAuthors].sort((a, b) => a.localeCompare(b)));
      }
      if (rows.length > 0) {
        const current = this.gb.selectedDetail();
        const stillPresent = current && rows.some((r) => r.commit.hash === current.commit.hash);
        if (!stillPresent) {
          await this.selectCommit(rows[0].commit.hash);
        }
      } else {
        this.gb.selectedDetail.set(null);
        this.gb.activeLogDiff.set(null);
      }
    } catch (err) {
      if (seq !== this.logLoadSeq) return;
      this.gb.commitRows.set([]);
      this.gb.selectedDetail.set(null);
      this.gb.activeLogDiff.set(null);
      if (this.gb.isGitRepo()) {
        this.gb.notify(err instanceof Error ? err.message : 'Failed to load Git log', true);
      }
    }
  }

  buildVcsOperations(): readonly VcsOperationItem[] {
    return [
      {
        id: 'fetch',
        icon: 'download',
        label: 'Fetch All Remotes (--prune)',
        shortcut: '',
        description: 'Fetch latest refs from all remotes and prune deleted branches',
        run: () => void this.fetchRemotes(),
      },
      {
        id: 'pull-merge',
        icon: 'arrow-down',
        label: 'Pull (Merge)',
        shortcut: '',
        description: 'Pull upstream commits into the current branch',
        run: () => void this.pullChanges(false),
      },
      {
        id: 'pull-rebase',
        icon: 'git-merge',
        label: 'Pull (--rebase)',
        shortcut: '',
        description: 'Pull upstream commits and rebase local branch onto upstream',
        run: () => void this.pullChanges(true),
      },
      {
        id: 'push',
        icon: 'upload',
        label: 'Push Current Branch',
        shortcut: '',
        description: 'Push committed changes to remote',
        run: () => void this.pushChanges(false),
      },
      {
        id: 'push-lease',
        icon: 'upload',
        label: 'Push (--force-with-lease)',
        shortcut: '',
        description: 'Safely force-push rewritten history after interactive rebase',
        run: () => void this.pushChanges(true),
      },
      {
        id: 'commit',
        icon: 'git-commit',
        label: 'Commit Changes...',
        shortcut: 'Cmd+K',
        description: 'Open Commit & Staging panel to review changes and commit',
        run: () => this.gb.setTab('commit'),
      },
      {
        id: 'new-branch',
        icon: 'git-branch',
        label: 'New Branch...',
        shortcut: 'Opt+Cmd+N',
        description: 'Create and checkout a new branch from HEAD',
        run: () => {
          this.gb.setTab('log');
          this.gb.showNewBranchForm.set(true);
        },
      },
      {
        id: 'merge-selected',
        icon: 'git-merge',
        label: 'Merge Filtered Branch into HEAD',
        shortcut: '',
        description: this.gb.selectedBranchFilter()
          ? `Merge ${this.gb.selectedBranchFilter()} into ${this.gb.status().branch ?? 'HEAD'}`
          : 'Select a branch in the tree first to merge it into HEAD',
        run: () => {
          const target = this.gb.selectedBranchFilter();
          if (target) {
            void this.mergeSelectedBranch(target);
          } else {
            this.gb.notify('Select a target branch in the branch tree to merge.', true);
          }
        },
      },
      {
        id: 'stash',
        icon: 'stash',
        label: 'Stash Changes...',
        shortcut: '',
        description: 'Switch to Stash panel to save or pop working tree changes',
        run: () => this.gb.setTab('stash'),
      },
      {
        id: 'worktrees',
        icon: 'layers',
        label: 'Manage Worktrees...',
        shortcut: '',
        description: 'List, add, or remove linked Git worktrees',
        run: () => this.gb.setTab('worktrees'),
      },
      {
        id: 'patch',
        icon: 'git-diff',
        label: 'Create Working Tree Patch',
        shortcut: '',
        description: 'Generate a unified diff patch from uncommitted changes',
        run: () => {
          this.gb.setTab('stash');
          void this.createWorkingTreePatch();
        },
      },
      {
        id: 'refresh',
        icon: 'refresh',
        label: 'Refresh Repository',
        shortcut: '',
        description: 'Reload status, branches, commit graph, worktrees, and stashes',
        run: () => {
          void this.gb.refreshAll();
        },
      },
    ];
  }

  async openManageRemotesDialog(): Promise<void> {
    this.gb.setTab('log');
    this.gb.newRemoteName.set('');
    this.gb.newRemoteUrl.set('');
    this.gb.remotesModalOpen.set(true);
    const repo = this.gb.repoPath().trim();
    if (!repo) return;
    try {
      const list = await this.backend.listRemotes(repo);
      this.gb.remotes.set(list);
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Failed to load remotes', true);
    }
  }

  onNewRemoteNameInput(event: Event): void {
    this.gb.newRemoteName.set((event.target as HTMLInputElement).value);
  }

  onNewRemoteUrlInput(event: Event): void {
    this.gb.newRemoteUrl.set((event.target as HTMLInputElement).value);
  }

  async addGitRemote(): Promise<void> {
    const name = this.gb.newRemoteName().trim();
    const url = this.gb.newRemoteUrl().trim();
    if (!name || !url || !this.backend.addRemote) return;
    try {
      await this.backend.addRemote(this.gb.repoPath(), name, url);
      this.gb.newRemoteName.set('');
      this.gb.newRemoteUrl.set('');
      this.gb.remotes.set(await this.backend.listRemotes(this.gb.repoPath()));
      this.gb.notify(`Added remote '${name}'.`, false);
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Failed to add remote', true);
    }
  }

  async removeGitRemote(name: string): Promise<void> {
    if (!this.backend.removeRemote) return;
    try {
      await this.backend.removeRemote(this.gb.repoPath(), name);
      this.gb.remotes.set(await this.backend.listRemotes(this.gb.repoPath()));
      this.gb.notify(`Removed remote '${name}'.`, false);
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Failed to remove remote', true);
    }
  }

  async fetchRemotes(): Promise<void> {
    if (!this.backend.fetch) return;
    try {
      const out = await this.backend.fetch(this.gb.repoPath(), undefined, true);
      await this.gb.refreshAll();
      this.gb.notify(out || 'Fetched all remotes.', false);
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Fetch failed', true);
    }
  }

  /** `null`: no explicit strategy, Git follows the user's `pull.rebase` (toolbar `Pull`). */
  async pullChanges(rebase: boolean | null): Promise<void> {
    if (!this.backend.pull) return;
    try {
      const out = await this.backend.pull(this.gb.repoPath(), rebase === null ? {} : { rebase });
      await this.gb.refreshAll();
      this.gb.notify(out || (rebase ? 'Pulled with rebase.' : 'Pulled upstream changes.'), false);
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Pull failed', true);
    }
  }

  async pushChanges(forceWithLease: boolean): Promise<void> {
    try {
      const branch = this.gb.status().branch ?? undefined;
      const out = await this.backend.push(this.gb.repoPath(), {
        branch,
        forceWithLease,
      });
      await this.gb.loadRepositoryState(this.gb.repoPath());
      this.gb.notify(out || 'Pushed successfully.', false);
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Push failed', true);
    }
  }

  requestDeleteBranch(name: string): void {
    this.gb.pendingConfirm.set({
      title: 'Delete Branch',
      message: `Delete local branch "${name}"?`,
      confirmLabel: 'Delete Branch',
      run: async () => {
        await this.backend.deleteBranch(this.gb.repoPath(), name, false);
        await this.gb.refreshAll();
        this.gb.notify(`Deleted branch '${name}'.`, false);
      },
    });
  }

  async deleteTag(name: string): Promise<void> {
    if (!this.backend.deleteTag) return;
    try {
      await this.backend.deleteTag(this.gb.repoPath(), name);
      await this.gb.refreshAll();
      this.gb.notify(`Deleted tag '${name}'.`, false);
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Failed to delete tag', true);
    }
  }

  openTagDialog(commitHash: string): void {
    this.gb.newTagName.set('');
    this.gb.newTagMessage.set('');
    this.gb.tagModalTarget.set(commitHash);
  }

  onNewTagNameInput(event: Event): void {
    this.gb.newTagName.set((event.target as HTMLInputElement).value);
  }

  onNewTagMessageInput(event: Event): void {
    this.gb.newTagMessage.set((event.target as HTMLInputElement).value);
  }

  async submitCreateTag(): Promise<void> {
    const target = this.gb.tagModalTarget();
    const name = this.gb.newTagName().trim();
    if (!target || !name || !this.backend.createTag) return;
    try {
      await this.backend.createTag(
        this.gb.repoPath(),
        name,
        target,
        this.gb.newTagMessage().trim() || undefined,
      );
      this.gb.tagModalTarget.set(null);
      await this.gb.refreshAll();
      this.gb.notify(`Created tag '${name}' at ${target.slice(0, 7)}.`, false);
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Failed to create tag', true);
    }
  }

  async cherryPickCommit(hash: string): Promise<void> {
    if (!this.backend.cherryPick) return;
    try {
      const res = await this.backend.cherryPick(this.gb.repoPath(), hash);
      await this.gb.refreshAll();
      this.gb.notify(
        res.hasConflicts
          ? `Cherry-pick conflicts in: ${res.conflictingFiles.join(', ')}`
          : res.output || `Cherry-picked ${hash.slice(0, 7)}.`,
        res.hasConflicts,
      );
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Cherry-pick failed', true);
    }
  }

  async revertCommitAction(hash: string): Promise<void> {
    if (!this.backend.revertCommit) return;
    try {
      const res = await this.backend.revertCommit(this.gb.repoPath(), hash);
      await this.gb.refreshAll();
      this.gb.notify(
        res.hasConflicts
          ? `Revert conflicts in: ${res.conflictingFiles.join(', ')}`
          : res.output || `Reverted ${hash.slice(0, 7)}.`,
        res.hasConflicts,
      );
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Revert failed', true);
    }
  }

  requestResetToCommit(hash: string, mode: ResetMode): void {
    this.gb.pendingConfirm.set({
      title: `Git Reset (--${mode})`,
      message: `Reset current branch to commit ${hash.slice(0, 7)} using --${mode} mode?`,
      confirmLabel: `Reset --${mode}`,
      run: async () => {
        if (!this.backend.reset) return;
        const out = await this.backend.reset(this.gb.repoPath(), hash, mode);
        await this.gb.refreshAll();
        this.gb.notify(out || `Reset HEAD to ${hash.slice(0, 7)} (--${mode}).`, false);
      },
    });
  }

  requestRollbackFile(filePath: string): void {
    this.gb.pendingConfirm.set({
      title: 'Discard Changes',
      message: `Discard all uncommitted changes in "${filePath}"? This cannot be undone.`,
      confirmLabel: 'Discard Changes',
      run: async () => {
        if (!this.backend.rollbackFile) return;
        await this.backend.rollbackFile(this.gb.repoPath(), filePath);
        if (this.gb.activeWorkingDiff()?.path === filePath) {
          this.gb.activeWorkingDiff.set(null);
          this.gb.activeWorkingHunks.set([]);
        }
        await this.gb.reloadStatus();
        this.gb.notify(`Discarded changes in '${filePath}'.`, false);
      },
    });
  }

  async runConfirmedAction(): Promise<void> {
    const action = this.gb.pendingConfirm();
    this.gb.pendingConfirm.set(null);
    if (!action) return;
    try {
      await action.run();
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Operation failed', true);
    }
  }

  async openConflictMerge(filePath: string): Promise<void> {
    if (!this.backend.getConflictVersions) {
      this.gb.openFileRequested.emit(filePath);
      return;
    }
    try {
      const payload = await this.backend.getConflictVersions(this.gb.repoPath(), filePath);
      this.gb.resolveConflictRequested.emit(payload);
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Failed to load conflict versions', true);
    }
  }

  async createNewBranch(): Promise<void> {
    const name = this.gb.newBranchName().trim();
    if (!name) {
      return;
    }
    try {
      await this.backend.createBranch(this.gb.repoPath(), name, undefined, true);
      this.gb.showNewBranchForm.set(false);
      this.gb.newBranchName.set('');
      await this.gb.loadRepositoryState(this.gb.repoPath());
      this.gb.branchChanged.emit(name);
      this.gb.notify(`Created and checked out branch '${name}'.`, false);
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Failed to create branch', true);
    }
  }

  async checkoutBranch(name: string): Promise<void> {
    try {
      await this.backend.checkoutBranch(this.gb.repoPath(), name);
      await this.gb.loadRepositoryState(this.gb.repoPath());
      this.gb.branchChanged.emit(name);
      this.gb.notify(`Checked out '${name}'.`, false);
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Checkout failed', true);
    }
  }

  async mergeSelectedBranch(branch: string): Promise<void> {
    try {
      const res = await this.backend.mergeBranch(this.gb.repoPath(), branch);
      await this.gb.refreshAll();
      if (res.hasConflicts) {
        this.gb.notify(
          `Merge conflicts in: ${res.conflictingFiles.join(', ')}. Open File-Compare to resolve.`,
          true,
        );
      } else {
        this.gb.notify(res.output || `Merged '${branch}'.`, false);
      }
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Merge failed', true);
    }
  }

  // Filter bar handlers

  async createPatchForCommit(hash: string): Promise<void> {
    try {
      const patch = await this.backend.createPatch(this.gb.repoPath(), hash);
      this.gb.generatedPatch.set(patch);
      this.gb.setTab('stash');
      this.gb.notify(`Generated patch for ${hash.slice(0, 7)}.`, false);
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Failed to create patch', true);
    }
  }

  // Staging & Commit handlers

  async addWorktree(): Promise<void> {
    const path = this.gb.newWorktreePath().trim();
    const branch = this.gb.newWorktreeBranch().trim();
    if (!path || !branch) {
      this.gb.notify('Enter both worktree path and branch name.', true);
      return;
    }
    try {
      await this.backend.addWorktree(
        this.gb.repoPath(),
        path,
        branch,
        this.gb.newWorktreeCreateBranch(),
      );
      this.gb.newWorktreePath.set('');
      this.gb.newWorktreeBranch.set('');
      await this.gb.loadRepositoryState(this.gb.repoPath());
      this.gb.notify(`Added worktree at '${path}' on '${branch}'.`, false);
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Failed to add worktree', true);
    }
  }

  async removeWorktree(worktreePath: string): Promise<void> {
    try {
      await this.backend.removeWorktree(this.gb.repoPath(), worktreePath, false);
      await this.gb.loadRepositoryState(this.gb.repoPath());
      this.gb.notify(`Removed worktree '${worktreePath}'.`, false);
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Failed to remove worktree', true);
    }
  }

  // Stash & Patch handlers

  async pushStash(): Promise<void> {
    try {
      await this.backend.stashPush(
        this.gb.repoPath(),
        this.gb.stashMessage().trim() || undefined,
        this.gb.stashIncludeUntracked(),
      );
      this.gb.stashMessage.set('');
      await this.gb.loadRepositoryState(this.gb.repoPath());
      this.gb.notify('Working tree changes stashed.', false);
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Failed to push stash', true);
    }
  }

  async popStash(index: number): Promise<void> {
    try {
      await this.backend.stashPop(this.gb.repoPath(), index);
      await this.gb.loadRepositoryState(this.gb.repoPath());
      this.gb.notify(`Popped stash@{${index}}.`, false);
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Failed to pop stash', true);
    }
  }

  async applyStash(index: number): Promise<void> {
    if (!this.backend.stashApply) return;
    try {
      await this.backend.stashApply(this.gb.repoPath(), index);
      await this.gb.loadRepositoryState(this.gb.repoPath());
      this.gb.notify(`Applied stash@{${index}}.`, false);
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Failed to apply stash', true);
    }
  }

  async dropStash(index: number): Promise<void> {
    if (!this.backend.stashDrop) return;
    try {
      await this.backend.stashDrop(this.gb.repoPath(), index);
      await this.gb.loadRepositoryState(this.gb.repoPath());
      this.gb.notify(`Dropped stash@{${index}}.`, false);
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Failed to drop stash', true);
    }
  }

  async createWorkingTreePatch(): Promise<void> {
    try {
      const patch = await this.backend.createPatch(this.gb.repoPath());
      this.gb.generatedPatch.set(patch);
      this.gb.notify('Generated patch from working tree.', false);
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Failed to generate patch', true);
    }
  }
}
