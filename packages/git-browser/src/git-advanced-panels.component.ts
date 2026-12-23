import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import { DcFileIconComponent, DcIconComponent } from '@dev-commander/ui-kit';
import {
  CommitGraphRow,
  GIT_BACKEND_API,
  GitChangelistRecord,
  GitPullRequestDetail,
  GitPullRequestSummary,
  GitRebasePlanItem,
  GitShelvedPatchRecord,
  PrMergeStrategy,
  WorkingTreeFile,
} from './git-backend.api';

export type RebaseActionKind = 'pick' | 'reword' | 'edit' | 'squash' | 'fixup' | 'drop';

export interface InteractiveRebaseRow {
  readonly hash: string;
  readonly shortHash: string;
  readonly subject: string;
  readonly action: RebaseActionKind;
  readonly newMessage?: string;
}

export interface GitChangelist {
  readonly id: string;
  readonly name: string;
  readonly active: boolean;
  readonly files: readonly string[];
}

export interface ShelvedPatchItem {
  readonly id: string;
  readonly name: string;
  readonly createdAt: string;
  readonly files: readonly string[];
  readonly preview: string;
}

const REBASE_ACTIONS: readonly RebaseActionKind[] = [
  'pick',
  'reword',
  'edit',
  'squash',
  'fixup',
  'drop',
];

@Component({
  selector: 'dc-git-advanced-panels',
  imports: [DcIconComponent, DcFileIconComponent],
  templateUrl: './git-advanced-panels.component.html',
  styleUrl: './git-advanced-panels.component.css',
})
export class GitAdvancedPanelsComponent {
  private readonly backend = inject(GIT_BACKEND_API);

  readonly panel = input.required<'changelists' | 'rebase' | 'prs'>();
  readonly repoPath = input<string>('.');
  readonly recentCommits = input<readonly CommitGraphRow[]>([]);
  readonly workingFiles = input<readonly WorkingTreeFile[]>([]);

  readonly checkoutPrBranch = output<string>();
  readonly openFileRequested = output<string>();
  readonly rebaseExecuted = output<readonly InteractiveRebaseRow[]>();
  readonly stateChanged = output<void>();
  readonly fixPrCommentWithAgentRequested = output<{
    readonly prNumber: number;
    readonly prTitle: string;
    readonly comment: GitPullRequestDetail['comments'][number];
  }>();

  readonly rebaseActions = REBASE_ACTIONS;
  readonly busy = signal<boolean>(false);
  readonly newChangelistName = signal<string>('');
  readonly panelStatus = signal<string | null>(null);
  readonly panelStatusError = signal<boolean>(false);
  readonly rebaseStatus = signal<string | null>(null);
  readonly rebasePaused = signal<boolean>(false);
  readonly prStatus = signal<string | null>(null);
  readonly prDiffText = signal<string>('');
  readonly commentDraft = signal<string>('');
  readonly mergeStrategy = signal<PrMergeStrategy>('merge');

  readonly changelists = signal<readonly GitChangelist[]>([]);
  readonly shelf = signal<readonly ShelvedPatchItem[]>([]);
  readonly rebasePlan = signal<readonly InteractiveRebaseRow[]>([]);
  readonly pullRequests = signal<readonly GitPullRequestSummary[]>([]);
  readonly selectedPrNumber = signal<number | null>(null);
  readonly selectedPrDetail = signal<GitPullRequestDetail | null>(null);

  readonly selectedPr = computed(
    () =>
      this.pullRequests().find((p) => p.number === this.selectedPrNumber()) ??
      this.pullRequests()[0] ??
      null,
  );

  private readonly shelfPreviewCache = new Map<string, string>();
  private lastCommitSignature: string | null = null;
  private lastRepoPath: string | null = null;

  constructor() {
    effect(() => {
      const repo = this.repoPath().trim();
      const mode = this.panel();
      if (!repo) {
        this.lastRepoPath = '';
        this.resetPanelState();
        return;
      }
      if (this.lastRepoPath !== null && this.lastRepoPath !== repo) {
        this.resetPanelState();
      }
      this.lastRepoPath = repo;
      if (mode === 'changelists') {
        void this.refreshChangelists();
      } else if (mode === 'prs') {
        void this.refreshPrs();
      }
    });

    effect(() => {
      const rows = this.recentCommits();
      const sig = `${rows.length}:${rows[0]?.commit.hash ?? ''}`;
      if (sig !== this.lastCommitSignature) {
        this.lastCommitSignature = sig;
        this.resetRebasePlanFromCommits();
      }
    });
  }

  resetPanelState(): void {
    this.changelists.set([]);
    this.shelf.set([]);
    this.pullRequests.set([]);
    this.selectedPrNumber.set(null);
    this.selectedPrDetail.set(null);
    this.prDiffText.set('');
    this.commentDraft.set('');
    this.rebasePlan.set([]);
    this.rebasePaused.set(false);
    this.rebaseStatus.set(null);
    this.prStatus.set(null);
    this.panelStatus.set(null);
    this.panelStatusError.set(false);
    this.newChangelistName.set('');
    this.shelfPreviewCache.clear();
    this.lastCommitSignature = null;
  }

  clearPanelStatus(): void {
    this.panelStatus.set(null);
    this.panelStatusError.set(false);
  }

  private reportStatus(message: string, isError: boolean): void {
    this.panelStatus.set(message);
    this.panelStatusError.set(isError);
  }

  async refreshChangelists(): Promise<void> {
    const repo = this.repoPath().trim();
    if (!repo || !this.backend.loadChangelists) return;
    try {
      const state = await this.backend.loadChangelists(repo);
      if (this.repoPath().trim() !== repo) return;
      this.applyChangelistState(state.activeChangelistId, state.changelists, state.shelf);
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Failed to load changelists';
      this.rebaseStatus.set(msg);
      this.reportStatus(msg, true);
    }
  }

  private applyChangelistState(
    activeId: string,
    lists: readonly GitChangelistRecord[],
    shelfList: readonly GitShelvedPatchRecord[],
  ): void {
    const workingPaths = this.workingFiles().map((f) => f.path);
    const assigned = new Set(lists.flatMap((c) => c.files));
    const unassigned = workingPaths.filter((p) => !assigned.has(p));

    this.changelists.set(
      lists.map((c) => ({
        id: c.id,
        name: c.name,
        active: c.id === activeId,
        files: c.isDefault ? Array.from(new Set([...c.files, ...unassigned])) : c.files,
      })),
    );
    this.shelf.set(
      shelfList.map((s) => ({
        id: s.id,
        name: s.name,
        createdAt: s.createdAtMs ? new Date(s.createdAtMs).toLocaleString() : '',
        files: s.files,
        preview: this.shelfPreviewCache.get(s.id) ?? '',
      })),
    );
  }

  onNewChangelistInput(event: Event): void {
    this.newChangelistName.set((event.target as HTMLInputElement).value);
  }

  async createChangelist(): Promise<void> {
    const name = this.newChangelistName().trim();
    if (!name || !this.backend.createChangelist) return;
    this.busy.set(true);
    try {
      const state = await this.backend.createChangelist(this.repoPath(), name);
      this.newChangelistName.set('');
      this.applyChangelistState(state.activeChangelistId, state.changelists, state.shelf);
      this.clearPanelStatus();
    } catch (err) {
      this.reportStatus(err instanceof Error ? err.message : 'Failed to create changelist', true);
    } finally {
      this.busy.set(false);
    }
  }

  async deleteChangelist(id: string): Promise<void> {
    if (!this.backend.deleteChangelist) return;
    this.busy.set(true);
    try {
      const state = await this.backend.deleteChangelist(this.repoPath(), id);
      this.applyChangelistState(state.activeChangelistId, state.changelists, state.shelf);
      this.clearPanelStatus();
    } catch (err) {
      this.reportStatus(err instanceof Error ? err.message : 'Failed to delete changelist', true);
    } finally {
      this.busy.set(false);
    }
  }

  async shelveChangelist(cl: GitChangelist): Promise<void> {
    if (cl.files.length === 0 || !this.backend.shelveChanges) return;
    this.busy.set(true);
    try {
      const state = await this.backend.shelveChanges(
        this.repoPath(),
        `Shelved: ${cl.name}`,
        cl.files,
        true,
      );
      this.applyChangelistState(state.activeChangelistId, state.changelists, state.shelf);
      this.reportStatus(`Shelved changelist "${cl.name}".`, false);
      this.stateChanged.emit();
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Shelve failed';
      this.rebaseStatus.set(msg);
      this.reportStatus(msg, true);
    } finally {
      this.busy.set(false);
    }
  }

  async previewShelf(id: string): Promise<void> {
    if (!this.backend.readShelvedPatch) return;
    try {
      const text = await this.backend.readShelvedPatch(this.repoPath(), id);
      this.shelfPreviewCache.set(id, text);
      this.shelf.update((prev) =>
        prev.map((item) => (item.id === id ? { ...item, preview: text } : item)),
      );
    } catch (err) {
      this.reportStatus(err instanceof Error ? err.message : 'Failed to read shelved patch', true);
    }
  }

  async unshelve(id: string): Promise<void> {
    if (!this.backend.unshelvePatch) return;
    this.busy.set(true);
    try {
      const state = await this.backend.unshelvePatch(this.repoPath(), id, undefined, true);
      this.shelfPreviewCache.delete(id);
      this.applyChangelistState(state.activeChangelistId, state.changelists, state.shelf);
      this.reportStatus('Unshelved patch into working tree.', false);
      this.stateChanged.emit();
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Unshelve failed';
      this.rebaseStatus.set(msg);
      this.reportStatus(msg, true);
    } finally {
      this.busy.set(false);
    }
  }

  resetRebasePlanFromCommits(): void {
    const rows = this.recentCommits();
    // Interactive rebase applies commits oldest-first; leave the base parent below the window.
    const windowSize = Math.min(Math.max(0, rows.length - 1), 12);
    const slice = rows.slice(0, windowSize).reverse();
    this.rebasePlan.set(
      slice.map((r) => ({
        hash: r.commit.hash,
        shortHash: r.commit.shortHash,
        subject: r.commit.subject,
        action: 'pick',
      })),
    );
  }

  setRebaseAction(index: number, event: Event): void {
    const action = (event.target as HTMLSelectElement).value as RebaseActionKind;
    this.rebasePlan.update((prev) =>
      prev.map((row, idx) => (idx === index ? { ...row, action } : row)),
    );
  }

  setRebaseMessage(index: number, event: Event): void {
    const msg = (event.target as HTMLInputElement).value;
    this.rebasePlan.update((prev) =>
      prev.map((row, idx) => (idx === index ? { ...row, newMessage: msg } : row)),
    );
  }

  moveRebaseRow(index: number, delta: -1 | 1): void {
    const target = index + delta;
    this.rebasePlan.update((prev) => {
      if (target < 0 || target >= prev.length) return prev;
      const copy = [...prev];
      const [moved] = copy.splice(index, 1);
      if (moved) copy.splice(target, 0, moved);
      return copy;
    });
  }

  async executeRebase(): Promise<void> {
    const plan = this.rebasePlan();
    if (plan.length === 0) return;
    const baseCommit = `${plan[0].hash}~1`;
    if (!this.backend.executeInteractiveRebase) {
      this.rebaseExecuted.emit(plan);
      return;
    }
    this.busy.set(true);
    try {
      const payload: GitRebasePlanItem[] = plan.map((row) => ({
        hash: row.hash,
        action: row.action,
        subject: row.subject,
        newMessage:
          row.action === 'reword' || row.action === 'squash'
            ? (row.newMessage ?? row.subject)
            : null,
      }));
      const res = await this.backend.executeInteractiveRebase(this.repoPath(), baseCommit, payload);
      this.rebasePaused.set(!res.completed && (res.hasConflicts || res.pausedForEdit));
      if (res.completed) {
        this.rebaseStatus.set(
          `Rebase completed. Recovery backup ref: ${res.recoveryRef} (${res.recoveryCommit.slice(0, 7)}).`,
        );
      } else if (res.pausedForEdit) {
        this.rebaseStatus.set(
          `Rebase paused for edit. Amend changes and click "Continue Rebase" (recovery: ${res.recoveryRef}).`,
        );
      } else if (res.hasConflicts) {
        this.rebaseStatus.set(
          `Rebase stopped due to merge conflicts. Resolve conflicts then click "Continue Rebase" or "Abort Rebase".`,
        );
      }
      this.rebaseExecuted.emit(plan);
      this.stateChanged.emit();
    } catch (err) {
      this.rebaseStatus.set(err instanceof Error ? err.message : 'Interactive rebase failed');
    } finally {
      this.busy.set(false);
    }
  }

  async continueActiveRebase(): Promise<void> {
    if (!this.backend.continueRebase) return;
    this.busy.set(true);
    try {
      const out = await this.backend.continueRebase(this.repoPath());
      this.rebasePaused.set(false);
      this.rebaseStatus.set(out || 'Rebase continued successfully.');
      this.stateChanged.emit();
    } catch (err) {
      this.rebaseStatus.set(err instanceof Error ? err.message : 'Failed to continue rebase');
    } finally {
      this.busy.set(false);
    }
  }

  async abortActiveRebase(): Promise<void> {
    if (!this.backend.abortRebase) return;
    this.busy.set(true);
    try {
      await this.backend.abortRebase(this.repoPath());
      this.rebasePaused.set(false);
      this.rebaseStatus.set('Interactive rebase aborted and HEAD restored.');
      this.stateChanged.emit();
    } catch (err) {
      this.rebaseStatus.set(err instanceof Error ? err.message : 'Failed to abort rebase');
    } finally {
      this.busy.set(false);
    }
  }

  async refreshPrs(): Promise<void> {
    const repo = this.repoPath().trim();
    if (!repo || !this.backend.listPullRequests) return;
    this.busy.set(true);
    this.prStatus.set(null);
    try {
      const list = await this.backend.listPullRequests(repo);
      if (this.repoPath().trim() !== repo) return;
      this.pullRequests.set(list);
      if (list.length > 0) {
        const keep = list.find((p) => p.number === this.selectedPrNumber());
        await this.selectPr((keep ?? list[0]).number);
      } else {
        this.selectedPrNumber.set(null);
        this.selectedPrDetail.set(null);
      }
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Failed to list Pull Requests';
      this.prStatus.set(msg);
      this.reportStatus(msg, true);
    } finally {
      this.busy.set(false);
    }
  }

  async selectPr(prNumber: number): Promise<void> {
    this.selectedPrNumber.set(prNumber);
    this.prDiffText.set('');
    if (!this.backend.getPullRequestDetail) return;
    try {
      const detail = await this.backend.getPullRequestDetail(this.repoPath(), prNumber);
      this.selectedPrDetail.set(detail);
    } catch (err) {
      this.prStatus.set(err instanceof Error ? err.message : 'Failed to load PR details');
    }
  }

  async loadPrDiff(prNumber: number): Promise<void> {
    if (!this.backend.getPullRequestDiff) return;
    this.busy.set(true);
    try {
      const diff = await this.backend.getPullRequestDiff(this.repoPath(), prNumber);
      this.prDiffText.set(diff || 'No diff returned.');
    } catch (err) {
      this.prStatus.set(err instanceof Error ? err.message : 'Failed to load PR diff');
    } finally {
      this.busy.set(false);
    }
  }

  async checkoutPr(pr: GitPullRequestSummary): Promise<void> {
    if (this.backend.checkoutPullRequest) {
      this.busy.set(true);
      try {
        const out = await this.backend.checkoutPullRequest(this.repoPath(), pr.number);
        this.prStatus.set(out || `Checked out PR #${pr.number}`);
        this.stateChanged.emit();
        return;
      } catch (err) {
        this.prStatus.set(err instanceof Error ? err.message : 'PR checkout failed');
      } finally {
        this.busy.set(false);
      }
    }
    this.checkoutPrBranch.emit(pr.sourceBranch);
  }

  async approvePr(prNumber: number): Promise<void> {
    if (!this.backend.approvePullRequest) return;
    this.busy.set(true);
    try {
      const out = await this.backend.approvePullRequest(this.repoPath(), prNumber);
      this.prStatus.set(out || `Approved PR #${prNumber}`);
      await this.refreshPrs();
    } catch (err) {
      this.prStatus.set(err instanceof Error ? err.message : 'PR approval failed');
    } finally {
      this.busy.set(false);
    }
  }

  onMergeStrategyChange(event: Event): void {
    this.mergeStrategy.set((event.target as HTMLSelectElement).value as PrMergeStrategy);
  }

  async mergePr(prNumber: number): Promise<void> {
    if (!this.backend.mergePullRequest) return;
    this.busy.set(true);
    try {
      const out = await this.backend.mergePullRequest(
        this.repoPath(),
        prNumber,
        this.mergeStrategy(),
      );
      this.prStatus.set(out || `Merged PR #${prNumber}`);
      await this.refreshPrs();
      this.stateChanged.emit();
    } catch (err) {
      this.prStatus.set(err instanceof Error ? err.message : 'PR merge failed');
    } finally {
      this.busy.set(false);
    }
  }

  onCommentInput(event: Event): void {
    this.commentDraft.set((event.target as HTMLInputElement).value);
  }

  async addPrComment(event: Event, prNumber: number): Promise<void> {
    event.preventDefault();
    const body = this.commentDraft().trim();
    if (!body || !this.backend.commentPullRequest) return;
    this.busy.set(true);
    try {
      const out = await this.backend.commentPullRequest(this.repoPath(), prNumber, body);
      this.commentDraft.set('');
      this.prStatus.set(out || 'Posted review comment.');
      await this.selectPr(prNumber);
    } catch (err) {
      this.prStatus.set(err instanceof Error ? err.message : 'Failed to post comment');
    } finally {
      this.busy.set(false);
    }
  }
}
