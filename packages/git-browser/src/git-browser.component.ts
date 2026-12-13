import {
  forwardRef,
  Component,
  DestroyRef,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { DiffInlineReviewComment, FileCompareSaveEvent } from '@dev-commander/file-compare';
import { DcIconName, DcIconTone } from '@dev-commander/ui-kit';
import {
  ColumnDef,
  GeMouseEvent,
  Size,
  TableApi,
  TableFactory,
  TableModelIf,
  px120,
  px130,
  px400,
  px80,
} from '@guiexpert/table';
import {
  BlameLine,
  BranchRef,
  BranchTreeNode,
  ChangedFileEntry,
  CommitDetail,
  CommitFilter,
  CommitGraphRow,
  FileStatusKind,
  GitBranchReviewFinding,
  GitBranchReviewResult,
  GitConflictThreeWayPayload,
  GitExplainChangesResult,
  GitFileDiffPair,
  GitHunkPatchRequest,
  GitPrDescriptionResult,
  GitStatusSummary,
  RemoteInfo,
  ResetMode,
  StashEntry,
  WorkingTreeFile,
  WorktreeInfo,
} from './git-backend.api';
import { GitAdvancedPanelsComponent } from './git-advanced-panels.component';
import {
  GitFileHistoryTabComponent,
  GitHistoryRestoreEvent,
} from './git-file-history-tab.component';
import { GitBrowserOpsService } from './git-browser-ops.service';
import { GitBrowserScopeService } from './git-browser-scope.service';
import { GitBrowserStagingAiService } from './git-browser-staging-ai.service';
import {
  CONVENTIONAL_TEMPLATES,
  CommitGridRow,
  CommitSubjectCellRenderer,
  ConfirmActionState,
  FlatBranchTreeItem,
  GIT_BROWSER_HOST,
  GitBrowserTab,
  GitFileHistoryTabEntry,
  MetroGraphCellRenderer,
  VcsOperationItem,
  WorkingPreviewMode,
  buildCommitGridRows,
  buildVisibleBranchTree,
  computeGraphColumnWidthPx,
  formatCompactTimestamp,
  mapReviewCommentsForFile,
  resolveBranchNodeIcon,
  resolveBranchNodeTone,
  resolveRefIcon,
  statusBadgeLetter,
} from './git-browser.renderers';
import { GitLogViewComponent } from './git-log-view.component';
import { GitModalsComponent } from './git-modals.component';
import { GitStagingViewComponent } from './git-staging-view.component';
import { GitTopbarComponent } from './git-topbar.component';
import { GitWorktreesStashViewComponent } from './git-worktrees-stash-view.component';

export type { GitBrowserTab, GitFileHistoryTabEntry, WorkingPreviewMode };

@Component({
  selector: 'dc-git-browser',
  imports: [
    GitAdvancedPanelsComponent,
    GitFileHistoryTabComponent,
    GitLogViewComponent,
    GitModalsComponent,
    GitStagingViewComponent,
    GitTopbarComponent,
    GitWorktreesStashViewComponent,
  ],
  providers: [
    GitBrowserOpsService,
    GitBrowserStagingAiService,
    GitBrowserScopeService,
    { provide: GIT_BROWSER_HOST, useExisting: forwardRef(() => GitBrowserComponent) },
  ],
  host: {
    '(keydown)': 'onHostKeydown($event)',
    '(focusin)': 'syncUnsavedEditorFiles()',
  },
  styleUrl: './git-browser.component.css',
  template: `
    <section class="dc-gb-shell" aria-label="Git Browser">
      <dc-git-topbar />
      @if (isGitRepo() && !activeHistoryTabId() && activeTab() === 'log') {
        <dc-git-log-view />
      }
      @if (isGitRepo() && !activeHistoryTabId() && activeTab() === 'commit') {
        <dc-git-staging-view />
      }
      @if (
        isGitRepo() &&
        !activeHistoryTabId() &&
        (activeTab() === 'worktrees' || activeTab() === 'stash')
      ) {
        <dc-git-worktrees-stash-view />
      }
      @if (
        isGitRepo() &&
        !activeHistoryTabId() &&
        (activeTab() === 'changelists' || activeTab() === 'rebase' || activeTab() === 'prs')
      ) {
        <dc-git-advanced-panels
          [panel]="
            activeTab() === 'changelists'
              ? 'changelists'
              : activeTab() === 'rebase'
                ? 'rebase'
                : 'prs'
          "
          [repoPath]="repoPath()"
          [recentCommits]="commitRows()"
          [workingFiles]="status().files"
          (checkoutPrBranch)="checkoutBranch($event)"
          (openFileRequested)="openFileRequested.emit($event)"
          (rebaseExecuted)="onRebaseExecuted()"
          (stateChanged)="refreshAll()"
          (fixPrCommentWithAgentRequested)="fixPrCommentWithAgentRequested.emit($event)"
        />
      }

      <!-- DYNAMIC FILE HISTORY TABS (WebStorm "History: <file>") -->
      @if (isGitRepo() && activeHistoryTab(); as histTab) {
        <dc-git-file-history-tab
          [repoPath]="repoPath()"
          [filePath]="histTab.filePath"
          [startLine]="histTab.startLine"
          [endLine]="histTab.endLine"
          (openFileRequested)="openFileRequested.emit($event)"
          (restoreContentRequested)="onHistoryRestoreRequested($event)"
        />
      }

      <dc-git-modals />
    </section>
  `,
})
export class GitBrowserComponent {
  private readonly destroyRef = inject(DestroyRef);
  private readonly ops = inject(GitBrowserOpsService);
  private readonly stagingAi = inject(GitBrowserStagingAiService);
  private readonly scope = inject(GitBrowserScopeService);
  private readonly logViewRef = viewChild(GitLogViewComponent);

  readonly repoPath = input<string>('/workspace/dev-commander');
  readonly signCommits = input<boolean>(false);
  readonly aiAvailable = input<boolean>(true);
  readonly aiDisabledHint = input<string>(
    'Configure an AI provider in Settings to enable AI Git workflows.',
  );
  /** Saves unsaved editor files on user actions in the panel (focus, Refresh, stage, commit) as in
   * WebStorm; resolves to how many were saved. `null` in the standalone app. */
  readonly saveBeforeGit = input<(() => Promise<number>) | null>(null);

  readonly commitSelected = output<CommitDetail>();
  readonly branchChanged = output<string>();
  readonly statusChanged = output<GitStatusSummary>();
  readonly openFileRequested = output<string>();
  readonly resolveConflictRequested = output<GitConflictThreeWayPayload>();
  readonly saveFileRequested = output<FileCompareSaveEvent>();
  readonly fixReviewFindingWithAgentRequested = output<GitBranchReviewFinding>();
  readonly fixPrCommentWithAgentRequested = output<{
    readonly prNumber: number;
    readonly prTitle: string;
    readonly comment: {
      readonly id: string;
      readonly author: string;
      readonly body: string;
      readonly filePath?: string | null;
      readonly line?: number | null;
    };
  }>();

  readonly activeTab = signal<GitBrowserTab>('log');
  readonly fileHistoryTabs = signal<readonly GitFileHistoryTabEntry[]>([]);
  readonly activeHistoryTabId = signal<string | null>(null);
  readonly activeHistoryTab = computed<GitFileHistoryTabEntry | null>(() => {
    const id = this.activeHistoryTabId();
    if (!id) return null;
    return this.fileHistoryTabs().find((t) => t.id === id) ?? null;
  });
  readonly branchPaneWidth = signal<number>(185);
  readonly detailPaneWidth = signal<number>(280);
  readonly stagingPaneWidth = signal<number>(340);

  startPaneResize = (event: PointerEvent, pane: 'branch' | 'detail' | 'staging'): void =>
    this.ops.startPaneResize(event, pane);
  onPaneSashKeydown = (event: KeyboardEvent, pane: 'branch' | 'detail' | 'staging'): void =>
    this.ops.onPaneSashKeydown(event, pane);
  readonly isGitRepo = signal<boolean>(true);
  readonly nonGitReason = signal<string | null>(null);
  readonly status = signal<GitStatusSummary>({
    branch: undefined,
    detached: false,
    ahead: 0,
    behind: 0,
    files: [],
    hasConflicts: false,
  });
  readonly branches = signal<readonly BranchRef[]>([]);
  readonly commitRows = signal<readonly CommitGraphRow[]>([]);
  readonly selectedDetail = signal<CommitDetail | null>(null);
  readonly activeLogDiff = signal<GitFileDiffPair | null>(null);

  readonly branchSearch = signal<string>('');
  readonly collapsedFolders = signal<ReadonlySet<string>>(new Set());
  readonly showNewBranchForm = signal<boolean>(false);
  readonly newBranchName = signal<string>('');

  readonly filterText = signal<string>('');
  readonly filterRegex = signal<boolean>(false);
  readonly filterCaseSensitive = signal<boolean>(false);
  readonly selectedBranchFilter = signal<string>('');
  readonly filterAuthor = signal<string>('');
  readonly filterFilePath = signal<string>('');

  readonly commitTableApi = signal<TableApi | undefined>(undefined);
  readonly copiedHash = signal<string | null>(null);

  // Commit / Changes panel state
  readonly commitMessage = signal<string>('');
  readonly amendCommit = signal<boolean>(false);
  readonly activeWorkingDiff = signal<GitFileDiffPair | null>(null);
  readonly workingPreviewMode = signal<WorkingPreviewMode>('diff');
  readonly showBlame = computed(() => this.workingPreviewMode() === 'blame');
  readonly blameLines = signal<readonly BlameLine[]>([]);
  readonly activeWorkingHunks = signal<readonly GitHunkPatchRequest[]>([]);
  readonly selectedHunkLines = signal<Readonly<Record<number, ReadonlySet<number>>>>({});
  readonly logLimit = signal<number>(500);
  readonly knownAuthors = signal<readonly string[]>([]);
  readonly pendingConfirm = signal<ConfirmActionState | null>(null);
  readonly tagModalTarget = signal<string | null>(null);
  readonly newTagName = signal<string>('');
  readonly newTagMessage = signal<string>('');
  readonly mergeModalOpen = signal<boolean>(false);
  readonly mergeTargetBranch = signal<string>('');
  readonly resetModalOpen = signal<boolean>(false);
  readonly resetTargetRef = signal<string>('HEAD');
  readonly resetMode = signal<ResetMode>('mixed');
  readonly remotesModalOpen = signal<boolean>(false);
  readonly remotes = signal<readonly RemoteInfo[]>([]);
  readonly newRemoteName = signal<string>('');
  readonly newRemoteUrl = signal<string>('');

  // Worktrees & Stash state
  readonly worktrees = signal<readonly WorktreeInfo[]>([]);
  readonly newWorktreePath = signal<string>('');
  readonly newWorktreeBranch = signal<string>('');
  readonly newWorktreeCreateBranch = signal<boolean>(true);

  readonly stashes = signal<readonly StashEntry[]>([]);
  readonly stashMessage = signal<string>('');
  readonly stashIncludeUntracked = signal<boolean>(false);
  readonly generatedPatch = signal<string>('');

  // VCS Operations Popup (Ctrl+V)
  readonly vcsPopupOpen = signal<boolean>(false);
  readonly vcsQuery = signal<string>('');
  readonly vcsActiveIndex = signal<number>(0);

  private lastLoadedRepo: string | null = null;

  readonly feedbackMessage = signal<string>('');
  readonly feedbackError = signal<boolean>(false);

  readonly conventionalTemplates = CONVENTIONAL_TEMPLATES;

  readonly commitTableOptions = {
    defaultRowHeights: {
      header: 26,
      body: 26,
      footer: 0,
    },
    horizontalBorderVisible: false,
    verticalBorderVisible: false,
  };

  readonly aiBusy = signal<boolean>(false);
  readonly aiPanelMode = signal<'pr' | 'explain' | 'review' | null>(null);
  readonly aiBaseBranch = signal<string>('main');
  readonly aiExplainTarget = signal<string>('HEAD');
  readonly aiPrResult = signal<GitPrDescriptionResult | null>(null);
  readonly aiExplainResult = signal<GitExplainChangesResult | null>(null);
  readonly aiReviewResult = signal<GitBranchReviewResult | null>(null);

  readonly tagNameSet = computed(
    () =>
      new Set(
        this.branches()
          .filter((b) => b.kind === 'tag')
          .map((b) => b.name),
      ),
  );

  readonly remoteNameSet = computed(
    () =>
      new Set(
        this.branches()
          .filter((b) => b.kind === 'remote')
          .map((b) => b.name),
      ),
  );

  private readonly metroGraphRenderer = new MetroGraphCellRenderer();
  private readonly subjectRenderer = new CommitSubjectCellRenderer(
    () => this.tagNameSet(),
    () => this.remoteNameSet(),
  );

  readonly dirtyCount = computed(() => this.status().files.length);
  readonly stagedCount = computed(() => this.status().files.filter((f) => f.staged).length);
  readonly canCommit = computed(
    () => this.commitMessage().trim().length > 0 && (this.stagedCount() > 0 || this.amendCommit()),
  );
  readonly hasMoreCommits = computed(() => this.commitRows().length >= this.logLimit());

  readonly hasActiveFilters = computed(
    () =>
      this.filterText().trim().length > 0 ||
      this.selectedBranchFilter().length > 0 ||
      this.filterAuthor().length > 0 ||
      this.filterFilePath().length > 0,
  );

  readonly mergeableBranches = computed<readonly BranchRef[]>(() => {
    const current = this.status().branch;
    return this.branches().filter(
      (b) => (b.kind === 'local' || b.kind === 'remote') && !b.isHead && b.name !== current,
    );
  });

  readonly uniqueAuthors = computed<readonly string[]>(() => {
    const names = new Set<string>(this.knownAuthors());
    for (const row of this.commitRows()) {
      names.add(row.commit.author);
    }
    return [...names].sort((a, b) => a.localeCompare(b));
  });

  readonly visibleBranchTree = computed<readonly FlatBranchTreeItem[]>(() =>
    buildVisibleBranchTree(this.branches(), this.branchSearch(), this.collapsedFolders()),
  );
  readonly commitGridRows = computed<readonly CommitGridRow[]>(() =>
    buildCommitGridRows(this.commitRows(), this.status()),
  );
  readonly graphColumnWidthPx = computed<number>(() =>
    computeGraphColumnWidthPx(this.commitRows()),
  );

  readonly commitTableModel = computed<TableModelIf>(() =>
    TableFactory.createTableModel({
      rows: [...this.commitGridRows()],
      defaultRowHeights: this.commitTableOptions.defaultRowHeights,
      columnDefs: [
        ColumnDef.create({
          property: 'graph',
          headerLabel: 'Graph',
          width: new Size(this.graphColumnWidthPx(), 'px'),
          bodyRenderer: this.metroGraphRenderer,
        }),
        ColumnDef.create({
          property: 'subject',
          headerLabel: 'Commit Message',
          width: px400,
          bodyRenderer: this.subjectRenderer,
        }),
        ColumnDef.create({
          property: 'author',
          headerLabel: 'Author',
          width: px120,
        }),
        ColumnDef.create({
          property: 'date',
          headerLabel: 'Date',
          width: px130,
        }),
        ColumnDef.create({
          property: 'shortHash',
          headerLabel: 'Hash',
          width: px80,
        }),
      ],
    }),
  );

  readonly vcsOperations = computed<readonly VcsOperationItem[]>(() =>
    this.ops.buildVcsOperations(),
  );

  readonly filteredVcsOperations = computed<readonly VcsOperationItem[]>(() => {
    const query = this.vcsQuery().trim().toLowerCase();
    if (!query) {
      return this.vcsOperations();
    }
    return this.vcsOperations().filter(
      (op) =>
        op.label.toLowerCase().includes(query) || op.description.toLowerCase().includes(query),
    );
  });

  constructor() {
    this.ops.attach(this);
    this.stagingAi.attach(this);
    this.scope.attach(this);

    this.destroyRef.onDestroy(() => {
      this.ops.dispose();
    });

    effect(() => {
      const repo = this.repoPath().trim();
      if (!repo) {
        this.lastLoadedRepo = '';
        this.resetRepositoryState();
        this.isGitRepo.set(false);
        this.nonGitReason.set('Open a folder with a Git repository to view commits and changes.');
        return;
      }
      if (this.lastLoadedRepo !== null && this.lastLoadedRepo !== repo) {
        this.resetRepositoryState();
      }
      this.lastLoadedRepo = repo;
      this.logLimit.set(500);
      void this.loadRepositoryState(repo);
    });

    effect(() => {
      const repo = this.repoPath().trim();
      const filter = this.currentCommitFilter();
      if (!repo || !this.isGitRepo()) {
        return;
      }
      void this.loadCommitLog(repo, filter);
    });

    effect((onCleanup) => {
      const api = this.commitTableApi();
      if (!api) {
        return;
      }
      const unsubscribe = api.subscribe({
        onMouseClicked: (evt: GeMouseEvent) => {
          if (evt.areaIdent !== 'body' || evt.rowIndex < 0) {
            return;
          }
          const rows = this.commitGridRows();
          const row = rows[evt.rowIndex];
          if (!row) {
            return;
          }
          void this.selectCommit(row.graphRow.commit.hash);
        },
      });
      onCleanup(() => unsubscribe());
    });
  }

  onHostKeydown(event: KeyboardEvent): void {
    if (event.ctrlKey && !event.metaKey && !event.altKey && event.key.toLowerCase() === 'v') {
      const target = event.target as HTMLElement | null;
      const isEditable =
        target instanceof HTMLInputElement ||
        target instanceof HTMLTextAreaElement ||
        target?.isContentEditable === true;
      if (!isEditable) {
        event.preventDefault();
        this.openVcsPopup();
      }
    }
  }

  setTab(tab: GitBrowserTab): void {
    this.activeHistoryTabId.set(null);
    this.activeTab.set(tab);
  }

  openFileHistory(
    filePath: string,
    options?: { readonly startLine?: number; readonly endLine?: number },
  ): void {
    const normalized = filePath.trim().replace(/\\/g, '/').replace(/^\/+/, '');
    if (!normalized) {
      return;
    }
    const startLine =
      options?.startLine && options.startLine >= 1 ? Math.floor(options.startLine) : null;
    const endLine =
      options?.endLine && startLine !== null && options.endLine >= startLine
        ? Math.floor(options.endLine)
        : null;
    const baseName = normalized.includes('/')
      ? normalized.slice(normalized.lastIndexOf('/') + 1)
      : normalized;
    const id =
      startLine !== null && endLine !== null
        ? `hist:${normalized}:${startLine}-${endLine}`
        : `hist:${normalized}`;
    const title =
      startLine !== null && endLine !== null
        ? `History: ${baseName} (L${startLine}-${endLine})`
        : `History: ${baseName}`;

    const existing = this.fileHistoryTabs().find((t) => t.id === id);
    if (!existing) {
      this.fileHistoryTabs.update((tabs) => [
        ...tabs,
        { id, filePath: normalized, title, startLine, endLine },
      ]);
    }
    this.activeHistoryTabId.set(id);
  }

  selectFileHistoryTab(id: string): void {
    if (this.fileHistoryTabs().some((t) => t.id === id)) {
      this.activeHistoryTabId.set(id);
    }
  }

  closeFileHistoryTab(id: string): void {
    const remaining = this.fileHistoryTabs().filter((t) => t.id !== id);
    this.fileHistoryTabs.set(remaining);
    if (this.activeHistoryTabId() === id) {
      this.activeHistoryTabId.set(remaining[remaining.length - 1]?.id ?? null);
    }
  }

  onHistoryRestoreRequested = (ev: GitHistoryRestoreEvent) =>
    this.ops.onHistoryRestoreRequested(ev);

  formatTimestamp(iso: string): string {
    return formatCompactTimestamp(iso);
  }

  statusLetter(status: FileStatusKind): string {
    return statusBadgeLetter(status);
  }

  branchNodeIcon = (node: BranchTreeNode, expanded: boolean): DcIconName =>
    resolveBranchNodeIcon(node, expanded);
  branchNodeTone = (node: BranchTreeNode): DcIconTone => resolveBranchNodeTone(node);
  refIcon = (refName: string): DcIconName =>
    resolveRefIcon(refName, this.tagNameSet(), this.remoteNameSet());

  resetRepositoryState(): void {
    this.status.set({
      branch: undefined,
      headHash: undefined,
      detached: false,
      ahead: 0,
      behind: 0,
      files: [],
      hasConflicts: false,
    });
    this.branches.set([]);
    this.commitRows.set([]);
    this.selectedDetail.set(null);
    this.activeLogDiff.set(null);
    this.branchSearch.set('');
    this.showNewBranchForm.set(false);
    this.newBranchName.set('');
    this.filterText.set('');
    this.filterRegex.set(false);
    this.filterCaseSensitive.set(false);
    this.selectedBranchFilter.set('');
    this.filterAuthor.set('');
    this.filterFilePath.set('');
    this.knownAuthors.set([]);
    this.logLimit.set(500);
    this.activeWorkingDiff.set(null);
    this.blameLines.set([]);
    this.activeWorkingHunks.set([]);
    this.selectedHunkLines.set({});
    this.commitMessage.set('');
    this.amendCommit.set(false);
    this.generatedPatch.set('');
    this.worktrees.set([]);
    this.stashes.set([]);
    this.remotes.set([]);
    this.pendingConfirm.set(null);
    this.tagModalTarget.set(null);
    this.mergeModalOpen.set(false);
    this.resetModalOpen.set(false);
    this.remotesModalOpen.set(false);
    this.vcsPopupOpen.set(false);
    this.nonGitReason.set(null);
    this.clearFeedback();
  }

  openNewBranchFlow(): void {
    this.setTab('log');
    this.showNewBranchForm.set(true);
    this.logViewRef()?.focusNewBranchInput();
  }

  focusBranchesPane(): void {
    this.setTab('log');
    this.logViewRef()?.focusBranchSearch();
  }

  openCreateTagDialog(targetHash?: string): void {
    this.setTab('log');
    const resolved =
      targetHash?.trim() ||
      this.selectedDetail()?.commit.hash ||
      this.status().headHash ||
      this.commitRows()[0]?.commit.hash ||
      'HEAD';
    this.openTagDialog(resolved);
  }

  openMergeDialog(): void {
    this.setTab('log');
    const first = this.selectedBranchFilter() || this.mergeableBranches()[0]?.name || '';
    this.mergeTargetBranch.set(first);
    this.mergeModalOpen.set(true);
  }

  onMergeTargetChange(event: Event): void {
    this.mergeTargetBranch.set((event.target as HTMLSelectElement).value);
  }

  async submitMergeDialog(): Promise<void> {
    const branch = this.mergeTargetBranch().trim();
    if (!branch) return;
    this.mergeModalOpen.set(false);
    await this.mergeSelectedBranch(branch);
  }

  openResetHeadDialog(): void {
    this.setTab('log');
    const target = this.selectedDetail()?.commit.shortHash || this.status().headHash || 'HEAD';
    this.resetTargetRef.set(target);
    this.resetMode.set('mixed');
    this.resetModalOpen.set(true);
  }

  onResetTargetInput(event: Event): void {
    this.resetTargetRef.set((event.target as HTMLInputElement).value);
  }

  onResetModeChange(event: Event): void {
    this.resetMode.set((event.target as HTMLSelectElement).value as ResetMode);
  }

  submitResetDialog(): void {
    const target = this.resetTargetRef().trim();
    if (!target) return;
    const mode = this.resetMode();
    this.resetModalOpen.set(false);
    this.requestResetToCommit(target, mode);
  }

  filterByFilePath(filePath: string): void {
    this.setTab('log');
    this.filterFilePath.set(filePath.trim());
  }

  onNewRemoteNameInput(event: Event): void {
    this.newRemoteName.set((event.target as HTMLInputElement).value);
  }
  onNewRemoteUrlInput(event: Event): void {
    this.newRemoteUrl.set((event.target as HTMLInputElement).value);
  }

  currentCommitFilter(): CommitFilter {
    return {
      text: this.filterText().trim() || undefined,
      regex: this.filterRegex(),
      caseSensitive: this.filterCaseSensitive(),
      branch: this.selectedBranchFilter() || undefined,
      author: this.filterAuthor() || undefined,
      path: this.filterFilePath() || undefined,
      limit: this.logLimit(),
    };
  }

  clearFeedback(): void {
    this.feedbackMessage.set('');
    this.feedbackError.set(false);
  }

  /** `saveFirst`: the user asked (Refresh button), so unsaved editor edits are saved first. */
  async refreshAll(saveFirst = false): Promise<void> {
    if (saveFirst) await this.saveEditorFiles();
    await this.loadRepositoryState(this.repoPath());
    await this.loadCommitLog(this.repoPath(), this.currentCommitFilter());
    this.notify('Repository refreshed.', false);
  }

  loadMoreCommits(): void {
    this.logLimit.update((cur) => cur + 500);
  }

  openManageRemotesDialog = () => this.ops.openManageRemotesDialog();
  addGitRemote = () => this.ops.addGitRemote();
  removeGitRemote = (name: string) => this.ops.removeGitRemote(name);
  fetchRemotes = () => this.ops.fetchRemotes();
  pullChanges = (rebase: boolean | null) => this.ops.pullChanges(rebase);
  pushChanges = (forceWithLease: boolean) => this.ops.pushChanges(forceWithLease);
  requestDeleteBranch = (name: string) => this.ops.requestDeleteBranch(name);
  deleteTag = (name: string) => this.ops.deleteTag(name);
  openTagDialog = (commitHash: string) => this.ops.openTagDialog(commitHash);
  onNewTagNameInput = (event: Event) => this.ops.onNewTagNameInput(event);
  onNewTagMessageInput = (event: Event) => this.ops.onNewTagMessageInput(event);
  submitCreateTag = () => this.ops.submitCreateTag();
  cherryPickCommit = (hash: string) => this.ops.cherryPickCommit(hash);
  revertCommitAction = (hash: string) => this.ops.revertCommitAction(hash);
  requestResetToCommit = (hash: string, mode: ResetMode) =>
    this.ops.requestResetToCommit(hash, mode);
  requestRollbackFile = (filePath: string) => this.ops.requestRollbackFile(filePath);
  runConfirmedAction = () => this.ops.runConfirmedAction();
  openConflictMerge = (filePath: string) => this.ops.openConflictMerge(filePath);
  createNewBranch = () => this.ops.createNewBranch();
  checkoutBranch = (name: string) => this.ops.checkoutBranch(name);
  mergeSelectedBranch = (branch: string) => this.ops.mergeSelectedBranch(branch);
  createPatchForCommit = (hash: string) => this.ops.createPatchForCommit(hash);
  addWorktree = () => this.ops.addWorktree();
  removeWorktree = (worktreePath: string) => this.ops.removeWorktree(worktreePath);
  pushStash = () => this.ops.pushStash();
  popStash = (index: number) => this.ops.popStash(index);
  applyStash = (index: number) => this.ops.applyStash(index);
  dropStash = (index: number) => this.ops.dropStash(index);
  createWorkingTreePatch = () => this.ops.createWorkingTreePatch();

  toggleFileStage = (file: WorkingTreeFile) => this.stagingAi.toggleFileStage(file);
  stageAll = () => this.stagingAi.stageAll();
  unstageAll = () => this.stagingAi.unstageAll();
  inspectWorkingFile = (filePath: string) => this.stagingAi.inspectWorkingFile(filePath);
  setWorkingPreviewMode = (mode: WorkingPreviewMode) => this.stagingAi.setWorkingPreviewMode(mode);
  toggleBlameView = () => this.stagingAi.toggleBlameView();
  isHunkLineSelected = (hunkIndex: number, lineIndex: number) =>
    this.stagingAi.isHunkLineSelected(hunkIndex, lineIndex);
  selectedLineCountForHunk = (hunkIndex: number) =>
    this.stagingAi.selectedLineCountForHunk(hunkIndex);
  toggleHunkLineSelection = (hunkIndex: number, lineIndex: number) =>
    this.stagingAi.toggleHunkLineSelection(hunkIndex, lineIndex);
  stageHunk = (hunk: GitHunkPatchRequest, selectedOnly: boolean, hunkIndex?: number) =>
    this.stagingAi.stageHunk(hunk, selectedOnly, hunkIndex);
  unstageHunk = (hunk: GitHunkPatchRequest) => this.stagingAi.unstageHunk(hunk);
  revertHunk = (hunk: GitHunkPatchRequest) => this.stagingAi.revertHunk(hunk);
  onWorkingCompareLeftChange = (nextLeft: string) =>
    this.stagingAi.onWorkingCompareLeftChange(nextLeft);
  onWorkingCompareRightChange = (nextRight: string) =>
    this.stagingAi.onWorkingCompareRightChange(nextRight);
  resolveWorkingFileFullPath = (relPath: string) =>
    this.stagingAi.resolveWorkingFileFullPath(relPath);
  onWorkingCompareSave = (event: FileCompareSaveEvent) =>
    this.stagingAi.onWorkingCompareSave(event);
  applyConventionalTemplate = (prefix: string) => this.stagingAi.applyConventionalTemplate(prefix);
  generateAiCommitMessage = () => this.stagingAi.generateAiCommitMessage();
  generateAiPrDescription = () => this.stagingAi.generateAiPrDescription();
  explainChangesWithAi = (commitOrRange: string) =>
    this.stagingAi.explainChangesWithAi(commitOrRange);
  runAiBranchReview = () => this.stagingAi.runAiBranchReview();
  onInlineDiffReviewFixWithAgent = (comment: DiffInlineReviewComment) =>
    this.stagingAi.onInlineDiffReviewFixWithAgent(comment);
  submitCommit = (andPush: boolean) => this.stagingAi.submitCommit(andPush);

  onRebaseExecuted(): void {
    void this.refreshAll();
  }

  // Branch tree handlers
  onBranchSearchInput(event: Event): void {
    this.branchSearch.set((event.target as HTMLInputElement).value);
  }

  toggleBranchFolder(folderId: string): void {
    this.collapsedFolders.update((prev) => {
      const next = new Set(prev);
      if (next.has(folderId)) {
        next.delete(folderId);
      } else {
        next.add(folderId);
      }
      return next;
    });
  }

  selectBranchFilter(branchName: string): void {
    this.selectedBranchFilter.set(branchName);
  }

  toggleNewBranchForm(): void {
    this.showNewBranchForm.update((open) => !open);
    this.newBranchName.set('');
  }

  onNewBranchInput(event: Event): void {
    this.newBranchName.set((event.target as HTMLInputElement).value);
  }

  onFilterTextInput(event: Event): void {
    this.filterText.set((event.target as HTMLInputElement).value);
  }

  toggleFilterRegex(): void {
    this.filterRegex.update((v) => !v);
  }

  toggleFilterCase(): void {
    this.filterCaseSensitive.update((v) => !v);
  }

  onBranchSelectChange(event: Event): void {
    this.selectedBranchFilter.set((event.target as HTMLSelectElement).value);
  }

  onAuthorSelectChange(event: Event): void {
    this.filterAuthor.set((event.target as HTMLSelectElement).value);
  }

  clearFilters(): void {
    this.filterText.set('');
    this.filterRegex.set(false);
    this.filterCaseSensitive.set(false);
    this.selectedBranchFilter.set('');
    this.filterAuthor.set('');
    this.filterFilePath.set('');
  }

  selectCommit = (hash: string) => this.ops.selectCommit(hash);
  openCommitFileDiff = (hash: string, file: ChangedFileEntry) =>
    this.ops.openCommitFileDiff(hash, file);

  closeCommitFileDiff(): void {
    this.activeLogDiff.set(null);
  }

  copyHash(hash: string): void {
    if (typeof navigator !== 'undefined' && navigator.clipboard) {
      void navigator.clipboard.writeText(hash);
    }
    this.copiedHash.set(hash);
    this.notify(`Copied commit hash ${hash.slice(0, 7)}.`, false);
  }

  onCommitDragStart(event: DragEvent, hash: string, subject: string): void {
    if (!event.dataTransfer) {
      return;
    }
    event.dataTransfer.effectAllowed = 'copy';
    event.dataTransfer.setData('text/plain', hash);
    event.dataTransfer.setData(
      'application/x-dc-context',
      JSON.stringify({
        kind: 'commit',
        hash,
        subject,
        label: `@commit:${hash.slice(0, 7)}`,
      }),
    );
  }

  fixReviewFindingWithAgent(finding: GitBranchReviewFinding): void {
    this.fixReviewFindingWithAgentRequested.emit(finding);
  }

  reviewCommentsForFile(filePath: string | null | undefined): readonly DiffInlineReviewComment[] {
    return mapReviewCommentsForFile(this.aiReviewResult()?.findings ?? [], filePath);
  }

  onAiBaseBranchInput(event: Event): void {
    this.aiBaseBranch.set((event.target as HTMLInputElement).value);
  }

  onAiExplainTargetInput(event: Event): void {
    this.aiExplainTarget.set((event.target as HTMLInputElement).value);
  }

  closeAiPanel(): void {
    this.aiPanelMode.set(null);
  }

  copyAiPrText(): void {
    const pr = this.aiPrResult();
    if (!pr || typeof navigator === 'undefined' || !navigator.clipboard) {
      return;
    }
    void navigator.clipboard.writeText(`${pr.title}\n\n${pr.description}`);
    this.notify('Copied PR title and description to clipboard.', false);
  }

  onCommitMessageInput(event: Event): void {
    this.commitMessage.set((event.target as HTMLTextAreaElement).value);
  }

  onAmendChange(event: Event): void {
    this.amendCommit.set((event.target as HTMLInputElement).checked);
  }

  onWorktreePathInput(event: Event): void {
    this.newWorktreePath.set((event.target as HTMLInputElement).value);
  }

  onWorktreeBranchInput(event: Event): void {
    this.newWorktreeBranch.set((event.target as HTMLInputElement).value);
  }

  onWorktreeCreateBranchChange(event: Event): void {
    this.newWorktreeCreateBranch.set((event.target as HTMLInputElement).checked);
  }

  onStashMessageInput(event: Event): void {
    this.stashMessage.set((event.target as HTMLInputElement).value);
  }

  onStashUntrackedChange(event: Event): void {
    this.stashIncludeUntracked.set((event.target as HTMLInputElement).checked);
  }

  clearPatch(): void {
    this.generatedPatch.set('');
  }

  // VCS Operations Popup handlers
  openVcsPopup(): void {
    this.vcsQuery.set('');
    this.vcsActiveIndex.set(0);
    this.vcsPopupOpen.set(true);
  }

  closeVcsPopup(): void {
    this.vcsPopupOpen.set(false);
  }

  onVcsQueryInput(event: Event): void {
    this.vcsQuery.set((event.target as HTMLInputElement).value);
    this.vcsActiveIndex.set(0);
  }

  onVcsPopupKeydown(event: KeyboardEvent): void {
    const ops = this.filteredVcsOperations();
    if (ops.length === 0) {
      return;
    }
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      this.vcsActiveIndex.update((i) => (i + 1) % ops.length);
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      this.vcsActiveIndex.update((i) => (i - 1 + ops.length) % ops.length);
    } else if (event.key === 'Enter') {
      event.preventDefault();
      const chosen = ops[Math.min(this.vcsActiveIndex(), ops.length - 1)];
      if (chosen) {
        this.executeVcsOperation(chosen);
      }
    }
  }

  executeVcsOperation(op: VcsOperationItem): void {
    this.closeVcsPopup();
    op.run();
  }

  loadRepositoryState = (repo: string) => this.ops.loadRepositoryState(repo);
  reloadStatus = () => this.ops.reloadStatus();
  saveEditorFiles = () => this.ops.saveEditorFiles();
  syncUnsavedEditorFiles = () => void this.ops.syncUnsavedEditorFiles();
  openCommitForPath = (path: string, isDir: boolean) =>
    void this.scope.openForPath(path, isDir, 'message');
  openChangesForPath = (path: string, isDir: boolean) =>
    void this.scope.openForPath(path, isDir, 'diff');
  loadCommitLog = (repo: string, filter: CommitFilter) => this.ops.loadCommitLog(repo, filter);

  notify(message: string, isError: boolean): void {
    this.feedbackMessage.set(message);
    this.feedbackError.set(isError);
  }
}
