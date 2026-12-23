import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import { DataGridComponent, DcIconComponent } from '@dev-commander/ui-kit';
import {
  ColumnDef,
  SelectionModel,
  TableFactory,
  TableModelIf,
  TableOptions,
  px100,
  px120,
  px140,
  px180,
  px80,
} from '@guiexpert/table';
import {
  formatGateTestFailurePreview,
  formatSessionCost,
  formatSessionDuration,
  formatSessionGatesSummary,
  formatSessionHunkCode,
  sessionGateBadge,
  sessionStatusLabel,
} from './agent-sessions.format.helper';
import {
  AgentSessionConflictEvent,
  AgentSessionGlobalSettings,
  AgentSessionKind,
  GateCheckResult,
  ManagedAgentSession,
  ManagedSessionStatus,
  ManagedSessionSummary,
  MultiAgentTargetSpec,
  SessionGateConfig,
  SessionGateStatus,
  SessionGateSuiteResult,
  SessionIntegrationStrategy,
  SessionIsolationMode,
  WorktreeBasePolicy,
} from './agent-sessions.models';
import { AgentSessionsService, AgentSessionsSubView } from './agent-sessions.service';
import { AiDiffReviewRequest, BackendAiFilePatch } from './ai-agent.models';
import { AiAgentService } from './ai-agent.service';

interface SessionRowDisplay {
  readonly id: string;
  readonly title: string;
  readonly agent: string;
  readonly branchWorktree: string;
  readonly status: string;
  readonly files: string;
  readonly gates: string;
  readonly cost: string;
  readonly duration: string;
}

@Component({
  selector: 'dc-agent-sessions-panel',
  imports: [DataGridComponent, DcIconComponent],
  host: {
    class: 'dc-as-panel-host',
  },
  templateUrl: './agent-sessions-panel.component.html',
  styleUrl: './agent-sessions-panel.component.css',
})
export class AgentSessionsPanelComponent {
  readonly sessionsSvc = inject(AgentSessionsService);
  private readonly aiAgentSvc = inject(AiAgentService);

  readonly workspaceRoot = input<string>('');
  readonly openSessionInAgentPanel = output<ManagedAgentSession>();
  readonly openDiffReview = output<AiDiffReviewRequest>();
  readonly conflictResolveRequested = output<AgentSessionConflictEvent>();
  readonly gitStateChanged = output<void>();

  readonly viewTabs: readonly { id: AgentSessionsSubView; label: string }[] = [
    { id: 'table', label: 'Sessions' },
    { id: 'review', label: 'Review & Gates' },
    { id: 'compare', label: 'Compare' },
    { id: 'settings', label: 'Settings' },
  ];

  // Composer form signals
  readonly draftTitle = signal('');
  readonly draftPrompt = signal('');
  readonly draftIsolation = signal<SessionIsolationMode>('worktree');
  readonly draftBasePolicy = signal<WorktreeBasePolicy>('cleanHead');
  readonly draftAgentId = signal('builtin');
  readonly draftMultiMode = signal(false);
  readonly draftMultiTargets = signal<readonly string[]>(['builtin']);

  // Gate toggles in Review view
  readonly gateTests = signal(true);
  readonly gateLint = signal(false);
  readonly gateBuild = signal(false);

  // Inline review comment state
  readonly inlineCommentTarget = signal<{
    readonly filePath: string;
    readonly line: number;
    readonly diffExcerpt: string;
  } | null>(null);
  readonly inlineCommentText = signal('');

  // PR creation form state
  readonly showPrForm = signal(false);
  readonly prTitle = signal('');
  readonly prBody = signal('');

  // Settings form signals
  readonly settingsMaxConcurrent = signal(4);
  readonly settingsBudgetUsd = signal(10);
  readonly settingsBudgetTokens = signal(1_000_000);
  readonly settingsWorktreeBase = signal('');
  readonly settingsSetupCmd = signal('');
  readonly settingsCopyFiles = signal('.env, .env.local');

  readonly availableAgentOptions = computed<
    readonly { id: string; kind: AgentSessionKind; label: string }[]
  >(() => {
    const out: { id: string; kind: AgentSessionKind; label: string }[] = [
      { id: 'builtin', kind: 'builtIn', label: 'Built-in Agent' },
    ];
    for (const acp of this.aiAgentSvc.allAcpAgents()) {
      out.push({
        id: acp.id,
        kind: 'acp',
        label: acp.available ? `ACP: ${acp.name}` : `ACP: ${acp.name} (not installed)`,
      });
    }
    return out;
  });

  readonly sessionsTableOptions: Partial<TableOptions> = this.createSessionSelectionOptions();

  private createSessionSelectionOptions(): Partial<TableOptions> {
    const selectionModel = new SelectionModel('row', 'single');
    selectionModel.addEventSelectionChangedListener({
      onSelectionChanged: () => {
        const indices = selectionModel.getMergedRowIndices();
        if (indices.length > 0) {
          const target = this.sessionsSvc.sessions()[indices[0]];
          if (target) {
            void this.sessionsSvc.selectSession(target.id);
          }
        }
      },
    });
    return {
      getSelectionModel: () => selectionModel,
    };
  }

  readonly sessionsTableModel = computed<TableModelIf>(() => {
    const rows: SessionRowDisplay[] = this.sessionsSvc.sessions().map((s) => ({
      id: s.id,
      title: s.comparisonGroupId ? `${s.title} [Compare]` : s.title,
      agent: s.agentLabel,
      branchWorktree: s.branchName ?? (s.isolation === 'worktree' ? 'worktree' : 'workspace'),
      status: this.statusLabel(s.status),
      files: `${s.changedFilesCount} (+${s.additions}/-${s.deletions})`,
      gates: this.formatGatesSummary(s.gates),
      cost: this.formatCost(s),
      duration: this.formatDuration(s.durationMs),
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'title', headerLabel: 'Title', width: px180 }),
        ColumnDef.create({ property: 'agent', headerLabel: 'Agent', width: px120 }),
        ColumnDef.create({
          property: 'branchWorktree',
          headerLabel: 'Branch / Worktree',
          width: px140,
        }),
        ColumnDef.create({ property: 'status', headerLabel: 'Status', width: px120 }),
        ColumnDef.create({ property: 'files', headerLabel: 'Changed Files', width: px100 }),
        ColumnDef.create({ property: 'gates', headerLabel: 'Gates', width: px100 }),
        ColumnDef.create({ property: 'cost', headerLabel: 'Cost', width: px80 }),
        ColumnDef.create({ property: 'duration', headerLabel: 'Duration', width: px80 }),
      ],
    });
  });

  constructor() {
    effect(() => {
      const root = this.workspaceRoot().trim();
      if (root) {
        void this.sessionsSvc.bindWorkspace(root);
        void this.aiAgentSvc.refreshAcpAgents();
      }
    });

    effect(() => {
      const draft = this.sessionsSvc.composerDraft();
      if (draft) {
        this.draftTitle.set(draft.title);
        this.draftPrompt.set(draft.prompt);
        this.draftMultiMode.set(Boolean(draft.multiAgent));
        if (draft.isolation) {
          this.draftIsolation.set(draft.isolation);
        }
      }
    });

    effect(() => {
      const cfg = this.sessionsSvc.settings();
      this.settingsMaxConcurrent.set(cfg.maxConcurrentSessions);
      this.settingsBudgetUsd.set(cfg.globalBudgetUsd ?? 10);
      this.settingsBudgetTokens.set(cfg.globalBudgetTokens ?? 1_000_000);
      this.settingsWorktreeBase.set(cfg.worktreeBaseDir ?? '');
      this.settingsSetupCmd.set(cfg.setupCommand ?? '');
      this.settingsCopyFiles.set(cfg.copyIgnoredFiles.join(', '));
      this.gateTests.set(cfg.defaultGates.runTests);
      this.gateLint.set(cfg.defaultGates.runLint);
      this.gateBuild.set(cfg.defaultGates.runBuild);
    });
  }

  switchSubView(view: AgentSessionsSubView): void {
    this.sessionsSvc.activeSubView.set(view);
    if (view === 'review') {
      const sid = this.sessionsSvc.selectedSessionId();
      if (sid) {
        void this.sessionsSvc.loadReviewDiff(sid);
      }
    } else if (view === 'compare') {
      void this.sessionsSvc.loadCompareDiffs();
    }
  }

  openComposer(multi: boolean): void {
    const opts = this.availableAgentOptions();
    const defaultAgent = opts.find((o) => o.kind === 'acp')?.id ?? 'builtin';
    if (!this.draftAgentId()) {
      this.draftAgentId.set(defaultAgent);
    }
    if (multi && this.draftMultiTargets().length < 2 && opts.length >= 2) {
      this.draftMultiTargets.set([opts[0].id, opts[1].id]);
    }
    this.sessionsSvc.openNewTaskComposer({
      title: '',
      prompt: '',
      entrySource: 'sessionsCenter',
      multiAgent: multi,
      isolation: this.sessionsSvc.settings().defaultIsolation,
    });
  }

  toggleMultiTarget(agentId: string, checked: boolean): void {
    this.draftMultiTargets.update((prev) => {
      if (checked) {
        return prev.includes(agentId) ? prev : [...prev, agentId];
      }
      return prev.filter((id) => id !== agentId);
    });
  }

  async submitComposer(event: Event): Promise<void> {
    event.preventDefault();
    const ws = this.workspaceRoot().trim() || this.sessionsSvc.workspaceRoot().trim();
    const prompt = this.draftPrompt().trim();
    if (!ws || !prompt) {
      this.sessionsSvc.errorMessage.set('Workspace and task prompt are required.');
      return;
    }
    const title = this.draftTitle().trim() || prompt.slice(0, 48);
    const entrySource = this.sessionsSvc.composerDraft()?.entrySource ?? 'sessionsCenter';
    const gateConfig: SessionGateConfig = {
      runTests: this.gateTests(),
      testsCommand: this.sessionsSvc.settings().defaultGates.testsCommand ?? null,
      runLint: this.gateLint(),
      lintCommand: this.sessionsSvc.settings().defaultGates.lintCommand ?? null,
      runBuild: this.gateBuild(),
      buildCommand: this.sessionsSvc.settings().defaultGates.buildCommand ?? null,
    };

    if (this.draftMultiMode()) {
      const selectedIds = this.draftMultiTargets();
      const opts = this.availableAgentOptions();
      const targets: MultiAgentTargetSpec[] = selectedIds.map((id) => {
        const found = opts.find((o) => o.id === id);
        return {
          agentKind: found?.kind ?? (id === 'builtin' ? 'builtIn' : 'acp'),
          agentId: id,
          agentLabel: found?.label ?? id,
          providerId: id === 'builtin' ? this.aiAgentSvc.activeProviderId() : null,
          model: id === 'builtin' ? this.aiAgentSvc.activeModel() : null,
        };
      });
      await this.sessionsSvc.startMultiAgent({
        workspaceRoot: ws,
        title,
        prompt,
        targets,
        worktreeBasePolicy: this.draftBasePolicy(),
        mode: this.aiAgentSvc.agentMode(),
        approvalPolicy: this.aiAgentSvc.approvalPolicy(),
        gateConfig,
        entrySource,
      });
    } else {
      const selectedId = this.draftAgentId() || 'builtin';
      const opt = this.availableAgentOptions().find((o) => o.id === selectedId);
      const kind: AgentSessionKind = opt?.kind ?? (selectedId === 'builtin' ? 'builtIn' : 'acp');
      await this.sessionsSvc.createAndStart({
        workspaceRoot: ws,
        title,
        prompt,
        agentKind: kind,
        agentId: selectedId,
        agentLabel: opt?.label ?? selectedId,
        providerId: kind === 'builtIn' ? this.aiAgentSvc.activeProviderId() : null,
        model: kind === 'builtIn' ? this.aiAgentSvc.activeModel() : null,
        isolation: this.draftIsolation(),
        worktreeBasePolicy: this.draftBasePolicy(),
        mode: this.aiAgentSvc.agentMode(),
        approvalPolicy: this.aiAgentSvc.approvalPolicy(),
        gateConfig,
        entrySource,
        autoStart: true,
      });
    }
  }

  async onOpenSession(summary: ManagedSessionSummary): Promise<void> {
    const full = await this.sessionsSvc.selectSession(summary.id);
    if (full) {
      this.openSessionInAgentPanel.emit(full);
    }
  }

  async openReviewFor(sessionId: string): Promise<void> {
    await this.sessionsSvc.selectSession(sessionId);
    this.sessionsSvc.activeSubView.set('review');
    await this.sessionsSvc.loadReviewDiff(sessionId);
  }

  openInDiffViewer(sel: ManagedSessionSummary, file: BackendAiFilePatch): void {
    this.openDiffReview.emit({
      fileId: `${sel.id}:${file.filePath}`,
      filePath: `${sel.effectiveRoot}/${file.filePath}`,
      relPath: file.filePath,
      leftLabel: `${file.filePath} (Base)`,
      rightLabel: `${file.filePath} (${sel.branchName ?? sel.agentLabel})`,
      originalContent: file.originalContent,
      proposedContent: file.proposedContent,
    });
  }

  startInlineComment(filePath: string, line: number, oldText: string, newText: string): void {
    this.inlineCommentTarget.set({
      filePath,
      line: Math.max(1, line),
      diffExcerpt: this.formatHunkCode(oldText, newText),
    });
    this.inlineCommentText.set('');
  }

  async submitInlineComment(event: Event, sessionId: string): Promise<void> {
    event.preventDefault();
    const target = this.inlineCommentTarget();
    const comment = this.inlineCommentText().trim();
    const ws = this.workspaceRoot().trim() || this.sessionsSvc.workspaceRoot().trim();
    if (!target || !comment || !ws) {
      return;
    }
    await this.sessionsSvc.sendInlineComment({
      workspaceRoot: ws,
      sessionId,
      filePath: target.filePath,
      line: target.line,
      diffExcerpt: target.diffExcerpt,
      comment,
    });
    this.inlineCommentTarget.set(null);
    this.inlineCommentText.set('');
  }

  async runSelectedGates(sessionId: string): Promise<void> {
    const defaults = this.sessionsSvc.settings().defaultGates;
    await this.sessionsSvc.runGates(sessionId, {
      runTests: this.gateTests(),
      testsCommand: defaults.testsCommand ?? null,
      runLint: this.gateLint(),
      lintCommand: defaults.lintCommand ?? null,
      runBuild: this.gateBuild(),
      buildCommand: defaults.buildCommand ?? null,
    });
  }

  async integrateSelected(sessionId: string, strategy: SessionIntegrationStrategy): Promise<void> {
    const res = await this.sessionsSvc.integrate(sessionId, strategy);
    if (!res) {
      return;
    }
    if (res.hasConflicts && res.conflictingFiles.length > 0) {
      this.conflictResolveRequested.emit({
        workspaceRoot:
          res.conflictRoot ||
          this.workspaceRoot().trim() ||
          this.sessionsSvc.workspaceRoot().trim(),
        sessionId,
        conflictingFiles: res.conflictingFiles,
        strategy,
      });
    } else if (res.integrated) {
      this.gitStateChanged.emit();
    }
  }

  async submitCreatePr(sel: ManagedSessionSummary): Promise<void> {
    const ws = this.workspaceRoot().trim() || this.sessionsSvc.workspaceRoot().trim();
    if (!ws) {
      return;
    }
    const res = await this.sessionsSvc.createPullRequest({
      workspaceRoot: ws,
      sessionId: sel.id,
      title: this.prTitle().trim() || sel.title,
      body:
        this.prBody().trim() ||
        `Changes generated by ${sel.agentLabel} on ${sel.branchName ?? 'worktree'}.`,
      baseBranch: null,
      draft: false,
      pushBranch: true,
    });
    if (res) {
      this.showPrForm.set(false);
    }
  }

  async confirmForceDeleteWorktree(sessionId: string): Promise<void> {
    await this.sessionsSvc.deleteWorktree(sessionId, true, true);
  }

  async submitSettings(event: Event): Promise<void> {
    event.preventDefault();
    const prev = this.sessionsSvc.settings();
    const copyList = this.settingsCopyFiles()
      .split(',')
      .map((s) => s.trim())
      .filter((s) => s.length > 0);
    const next: AgentSessionGlobalSettings = {
      ...prev,
      maxConcurrentSessions: Math.max(1, Math.min(16, this.settingsMaxConcurrent())),
      globalBudgetUsd: this.settingsBudgetUsd() > 0 ? this.settingsBudgetUsd() : null,
      globalBudgetTokens: this.settingsBudgetTokens() > 0 ? this.settingsBudgetTokens() : null,
      worktreeBaseDir: this.settingsWorktreeBase().trim() || null,
      setupCommand: this.settingsSetupCmd().trim() || null,
      copyIgnoredFiles: copyList,
      defaultGates: {
        ...prev.defaultGates,
        runTests: this.gateTests(),
        runLint: this.gateLint(),
        runBuild: this.gateBuild(),
      },
    };
    await this.sessionsSvc.saveSettings(next);
  }

  onToggleArchived(event: Event): void {
    this.sessionsSvc.includeArchived.set(this.checkedVal(event));
    void this.sessionsSvc.refresh();
  }

  gateTestFailurePreview(gate: GateCheckResult): string | null {
    return formatGateTestFailurePreview(gate);
  }

  statusLabel(status: ManagedSessionStatus): string {
    return sessionStatusLabel(status);
  }

  gateBadge(status: SessionGateStatus): string {
    return sessionGateBadge(status);
  }

  formatGatesSummary(gates: SessionGateSuiteResult): string {
    return formatSessionGatesSummary(gates);
  }

  formatCost(s: ManagedSessionSummary): string {
    return formatSessionCost(s);
  }

  formatDuration(ms: number): string {
    return formatSessionDuration(ms);
  }

  formatHunkCode(oldText: string, newText: string): string {
    return formatSessionHunkCode(oldText, newText);
  }

  inputVal(event: Event): string {
    return (event.target as HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement).value;
  }

  checkedVal(event: Event): boolean {
    return (event.target as HTMLInputElement).checked;
  }

  numVal(event: Event, fallback: number): number {
    const n = Number(this.inputVal(event));
    return Number.isFinite(n) ? n : fallback;
  }
}
