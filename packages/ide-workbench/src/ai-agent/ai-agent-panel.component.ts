import {
  Component,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import {
  DataGridComponent,
  DcIconComponent,
  DcIconName,
  DcIconTone,
  handleRovingTablistKeydown,
} from '@dev-commander/ui-kit';
import {
  ColumnDef,
  SelectionModel,
  TableFactory,
  TableModelIf,
  TableOptions,
  px120,
  px140,
  px180,
  px220,
  px70,
  px80,
} from '@guiexpert/table';
import { ContextItem, ResolveMentionRequest } from '../ai/ai.models';
import { AiAssistantService, estimateContextTokens, formatContextTokens } from '../ai/ai.service';
import { DC_CONTEXT_DRAG_MIME, parseDragContextPayload } from '../ai/context-drag.models';
import {
  ContextDrawerTab,
  ContextRulesMemoryDrawerComponent,
} from '../ai/context-rules-memory-drawer.component';
import { MentionPickerComponent } from '../ai/mention-picker.component';
import {
  AcpAgentDescriptor,
  AgentApprovalPolicy,
  AgentStepStatus,
  AiAgentLocationEvent,
  AiAgentPanelTab,
  AiChangeSetFile,
  AiDiffReviewRequest,
  AiDiskFileSyncEvent,
  AiReviewFindingItem,
  AiReviewScope,
  AiReviewSeverity,
  CodebaseQaCitation,
} from './ai-agent.models';
import { AiAgentService } from './ai-agent.service';

interface AiAgentTabDescriptor {
  readonly id: AiAgentPanelTab;
  readonly label: string;
  readonly icon: DcIconName;
}

const AGENT_TABS: readonly AiAgentTabDescriptor[] = [
  { id: 'agent', label: 'Agent', icon: 'bot' },
  { id: 'diffReview', label: 'Diff', icon: 'git-diff' },
  { id: 'codeReview', label: 'Review', icon: 'shield' },
  { id: 'codebaseQa', label: 'Q&A', icon: 'search' },
];

const SEVERITY_OPTIONS: readonly ('all' | AiReviewSeverity)[] = [
  'all',
  'critical',
  'high',
  'medium',
  'low',
];

const QUICK_GOALS: readonly string[] = [
  'Add Workspace Trust guard to MCP execution',
  'Refactor viewport Rope slice allocation',
  'Generate unit tests for keymap collision check',
];

@Component({
  selector: 'dc-ai-agent-panel',
  imports: [
    DataGridComponent,
    DcIconComponent,
    MentionPickerComponent,
    ContextRulesMemoryDrawerComponent,
  ],
  host: {
    class: 'dc-ai-agent-panel-host',
  },
  templateUrl: './ai-agent-panel.component.html',
  styleUrl: './ai-agent-panel.component.css',
})
export class AiAgentPanelComponent {
  readonly agent = inject(AiAgentService);

  readonly initialTab = input<AiAgentPanelTab>('agent');
  readonly workspaceName = input<string>('dev-commander');
  readonly workspaceRoot = input<string>('');
  readonly activeFilePath = input<string>('');
  readonly activeSelection = input<string>('');
  readonly openTabPaths = input<readonly string[]>([]);

  readonly openLocation = output<AiAgentLocationEvent>();
  readonly openDiffReview = output<AiDiffReviewRequest>();
  readonly filesModified = output<readonly AiDiskFileSyncEvent[]>();
  readonly openAiSetupRequested = output<void>();

  readonly tabs = AGENT_TABS;
  readonly severityOptions = SEVERITY_OPTIONS;
  readonly quickGoals = QUICK_GOALS;

  readonly activeTab = signal<AiAgentPanelTab>('agent');
  readonly aiAssistant = inject(AiAssistantService);
  readonly agentMentionPickerRef = viewChild(MentionPickerComponent);
  readonly agentMentionOpen = signal<boolean>(false);
  readonly agentMentionQuery = signal<string>('');
  readonly agentMentionTriggerIndex = signal<number>(-1);
  readonly agentDragOver = signal<boolean>(false);
  readonly agentContextDrawerOpen = signal<boolean>(false);
  readonly agentContextDrawerTab = signal<ContextDrawerTab>('rules');
  readonly inspectedAgentContextId = signal<string | null>(null);

  readonly inspectedAgentItem = computed<ContextItem | null>(() => {
    const id = this.inspectedAgentContextId();
    if (!id) {
      return null;
    }
    return this.agent.agentContextItems().find((i) => i.id === id) ?? null;
  });

  readonly agentReferencedPaths = computed<readonly string[]>(() => {
    const out: string[] = [];
    const active = this.activeFilePath().trim();
    if (active) {
      out.push(active);
    }
    for (const item of this.agent.agentContextItems()) {
      if (item.included && item.path) {
        out.push(item.path);
      }
    }
    return out;
  });
  readonly goalDraft = signal<string>('');
  readonly planFeedbackDraft = signal<string>('');
  readonly showBudgetSettings = signal<boolean>(false);
  readonly showAcpSettings = signal<boolean>(false);
  readonly acpRegistryUrlDraft = signal<string>('');
  readonly customAcpNameDraft = signal<string>('');
  readonly customAcpCmdDraft = signal<string>('');
  readonly customAcpArgsDraft = signal<string>('');
  readonly qaDraft = signal<string>('');
  readonly ignoreDraft = signal<string>('');
  readonly selectedChangeIndex = signal<number>(0);
  readonly selectedReviewIndex = signal<number>(0);

  readonly latestCheckpoint = computed(() => this.agent.checkpoints()[0] ?? null);

  readonly customAcpAgentEntries = computed(() =>
    Object.entries(this.agent.acpRegistrySettings().agentServers).map(([name, spec]) => ({
      name,
      command: spec.command,
      args: spec.args,
    })),
  );

  readonly activeFileBasename = computed(() => {
    const raw = this.activeFilePath().trim().replace(/\\/g, '/');
    const idx = raw.lastIndexOf('/');
    return idx >= 0 ? raw.slice(idx + 1) : raw;
  });

  readonly streamingToolArgsList = computed(() =>
    Object.entries(this.agent.streamingToolArgsByCallId()).map(([callId, entry]) => ({
      callId,
      toolName: entry.toolName,
      args: entry.args,
    })),
  );

  readonly selectedChangeFile = computed<AiChangeSetFile | null>(() => {
    const files = this.agent.changeSetFiles();
    return files[this.selectedChangeIndex()] ?? files[0] ?? null;
  });

  readonly selectedReviewFinding = computed<AiReviewFindingItem | null>(() => {
    const list = this.agent.filteredReviewFindings();
    return list[this.selectedReviewIndex()] ?? list[0] ?? null;
  });

  readonly runStatusLabel = computed<string>(() => {
    switch (this.agent.runStatus()) {
      case 'idle':
        return 'Idle';
      case 'planning':
        return 'Planning';
      case 'awaitingPlanApproval':
        return 'Plan Review';
      case 'running':
        return 'Running';
      case 'awaitingApproval':
        return 'Awaiting Approval';
      case 'budgetPaused':
        return 'Budget Limit';
      case 'paused':
        return 'Paused';
      case 'completed':
        return 'Completed';
      case 'cancelled':
        return 'Cancelled';
      case 'blocked':
        return 'Restricted';
    }
  });

  readonly changeSetTableOptions: Partial<TableOptions> = this.createRowSelectionOptions(
    (rowIndex) => {
      this.selectedChangeIndex.set(rowIndex);
    },
  );

  readonly changeSetTableModel = computed<TableModelIf>(() => {
    const rows = this.agent.changeSetFiles().map((file) => ({
      file: file.relPath,
      diff: `+${file.linesAdded} / -${file.linesRemoved}`,
      status: file.status.toUpperCase(),
      summary: file.summary,
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'file', headerLabel: 'File', width: px140 }),
        ColumnDef.create({ property: 'diff', headerLabel: '+ / -', width: px70 }),
        ColumnDef.create({ property: 'status', headerLabel: 'Status', width: px70 }),
        ColumnDef.create({ property: 'summary', headerLabel: 'Summary', width: px140 }),
      ],
    });
  });

  readonly reviewTableOptions: Partial<TableOptions> = this.createRowSelectionOptions(
    (rowIndex) => {
      this.selectedReviewIndex.set(rowIndex);
    },
  );

  readonly reviewTableModel = computed<TableModelIf>(() => {
    const rows = this.agent.filteredReviewFindings().map((finding) => ({
      severity: finding.severity.toUpperCase(),
      category: finding.category,
      location: `${finding.relPath}:${finding.line}`,
      title: finding.title,
      status: finding.status.toUpperCase(),
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'severity', headerLabel: 'Severity', width: px80 }),
        ColumnDef.create({ property: 'category', headerLabel: 'Category', width: px120 }),
        ColumnDef.create({ property: 'location', headerLabel: 'Location', width: px180 }),
        ColumnDef.create({ property: 'title', headerLabel: 'Finding', width: px220 }),
        ColumnDef.create({ property: 'status', headerLabel: 'Status', width: px80 }),
      ],
    });
  });

  constructor() {
    effect(() => {
      this.activeTab.set(this.initialTab());
    });
    effect(() => {
      const root = this.workspaceRoot().trim();
      if (root) {
        this.agent.setWorkspaceRoot(root);
      }
    });
    effect(() => {
      const followLoc = this.agent.followLocationEvent();
      if (followLoc && this.agent.followAgent()) {
        this.openLocation.emit(followLoc);
      }
    });
    effect(() => {
      const modified = this.agent.diskFilesModified();
      if (modified.length > 0) {
        this.filesModified.emit(modified);
      }
    });
  }

  tabBadgeCount(tab: AiAgentPanelTab): number {
    switch (tab) {
      case 'agent':
        return this.agent.planSteps().length;
      case 'diffReview':
        return this.agent.pendingChangesCount();
      case 'codeReview':
        return this.agent.openReviewCount();
      case 'codebaseQa':
        return this.agent.qaHistory().length;
    }
  }

  onTabsKeydown(event: KeyboardEvent): void {
    handleRovingTablistKeydown(
      event,
      this.tabs.map((t) => t.id),
      this.activeTab(),
      (nextTab) => this.activeTab.set(nextTab),
    );
  }

  onAgentBackendChange(event: Event): void {
    const select = event.target as HTMLSelectElement;
    this.agent.selectAgentBackend(select.value || 'builtin');
  }

  onAcpModeChange(event: Event): void {
    const select = event.target as HTMLSelectElement;
    if (select.value) {
      void this.agent.setAcpMode(select.value);
    }
  }

  acpAgentOptionLabel(acp: AcpAgentDescriptor): string {
    if (acp.installed) {
      return acp.name;
    }
    if (acp.available) {
      return `${acp.name} (via ${acp.requiresRuntime ?? 'runtime'})`;
    }
    return `${acp.name} (not installed)`;
  }

  onAcpConfigOptionChange(configId: string, event: Event): void {
    const select = event.target as HTMLSelectElement;
    if (select.value) {
      void this.agent.setAcpConfigOption(configId, select.value, false);
    }
  }

  onAcpBooleanOptionChange(configId: string, event: Event): void {
    const checked = (event.target as HTMLInputElement).checked;
    void this.agent.setAcpConfigOption(configId, checked ? 'true' : 'false', true);
  }

  onAcpMcpSettingToggle(key: 'useCustomMcp' | 'useIdeMcp', event: Event): void {
    const checked = (event.target as HTMLInputElement).checked;
    const prev = this.agent.acpRegistrySettings();
    void this.agent.saveAcpRegistrySettings({
      ...prev,
      defaultMcpSettings: {
        ...prev.defaultMcpSettings,
        [key]: checked,
      },
    });
  }

  insertAcpCommand(cmdName: string): void {
    const clean = cmdName.trim().replace(/^\/+/, '');
    if (!clean) {
      return;
    }
    const cur = this.goalDraft().trim();
    this.goalDraft.set(cur ? `/${clean} ${cur}` : `/${clean} `);
  }

  attachActiveFile(): void {
    const path = this.activeFilePath().trim();
    if (!path) {
      return;
    }
    const already = this.agent.acpAttachments().some((a) => a.path === path);
    if (already) {
      return;
    }
    this.agent.addAcpAttachment({
      kind: 'file',
      path,
      name: this.activeFileBasename(),
    });
  }

  onAcpRegistryToggle(event: Event): void {
    const checked = (event.target as HTMLInputElement).checked;
    const prev = this.agent.acpRegistrySettings();
    const url = this.acpRegistryUrlDraft().trim() || prev.registryUrl;
    void this.agent.saveAcpRegistrySettings({
      ...prev,
      publicRegistryEnabled: checked,
      registryUrl: url,
    });
  }

  onAcpRegistryUrlInput(event: Event): void {
    this.acpRegistryUrlDraft.set((event.target as HTMLInputElement).value);
  }

  fetchPublicAcpRegistry(): void {
    const url = this.acpRegistryUrlDraft().trim() || this.agent.acpRegistrySettings().registryUrl;
    void this.agent.fetchAcpPublicRegistry(url);
  }

  onCustomAcpNameInput(event: Event): void {
    this.customAcpNameDraft.set((event.target as HTMLInputElement).value);
  }

  onCustomAcpCmdInput(event: Event): void {
    this.customAcpCmdDraft.set((event.target as HTMLInputElement).value);
  }

  onCustomAcpArgsInput(event: Event): void {
    this.customAcpArgsDraft.set((event.target as HTMLInputElement).value);
  }

  addCustomAcpAgent(): void {
    const name = this.customAcpNameDraft().trim();
    const cmd = this.customAcpCmdDraft().trim();
    const args = this.customAcpArgsDraft()
      .trim()
      .split(/\s+/)
      .filter((a) => a.length > 0);
    if (!name || !cmd) {
      return;
    }
    void this.agent.addCustomAcpAgent(name, cmd, args).then((ok) => {
      if (ok) {
        this.customAcpNameDraft.set('');
        this.customAcpCmdDraft.set('');
        this.customAcpArgsDraft.set('');
      }
    });
  }

  onPolicyChange(event: Event): void {
    const select = event.target as HTMLSelectElement;
    this.agent.setApprovalPolicy(select.value as AgentApprovalPolicy);
  }

  onProviderChange(event: Event): void {
    const select = event.target as HTMLSelectElement;
    if (select.value) {
      this.agent.selectProvider(select.value);
    }
  }

  onModelChange(event: Event): void {
    const select = event.target as HTMLSelectElement;
    if (select.value) {
      this.agent.setActiveModel(select.value);
    }
  }

  onReviewScopeChange(event: Event): void {
    const select = event.target as HTMLSelectElement;
    this.agent.setReviewScope(select.value as AiReviewScope);
  }

  onGoalInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    const val = inputEl.value;
    this.goalDraft.set(val);

    const caret = inputEl.selectionStart ?? val.length;
    const prefix = val.slice(0, caret);
    const match = /(?:^|\s)@([^\n]*)$/.exec(prefix);
    if (match) {
      this.agentMentionTriggerIndex.set(prefix.lastIndexOf('@'));
      this.agentMentionQuery.set(match[1] ?? '');
      this.agentMentionOpen.set(true);
    } else if (this.agentMentionTriggerIndex() >= 0) {
      this.closeAgentMentionPicker();
    }
  }

  onGoalKeydown(event: KeyboardEvent): void {
    if (this.agentMentionOpen() && this.agentMentionPickerRef()?.handleKeydown(event)) {
      return;
    }
  }

  openAgentMentionPicker(): void {
    this.agentMentionQuery.set('');
    this.agentMentionTriggerIndex.set(-1);
    this.agentMentionOpen.set(true);
  }

  closeAgentMentionPicker(): void {
    this.agentMentionOpen.set(false);
    this.agentMentionQuery.set('');
    this.agentMentionTriggerIndex.set(-1);
  }

  toggleAgentContextDrawer(tab: ContextDrawerTab): void {
    if (this.agentContextDrawerOpen() && this.agentContextDrawerTab() === tab) {
      this.agentContextDrawerOpen.set(false);
      return;
    }
    this.agentContextDrawerTab.set(tab);
    this.agentContextDrawerOpen.set(true);
    void this.aiAssistant.refreshActiveRules(this.agentReferencedPaths());
    void this.aiAssistant.refreshProjectMemories();
  }

  formatAgentItemTokens(item: ContextItem): string {
    return formatContextTokens(item.tokenEstimate ?? estimateContextTokens(item.content));
  }

  toggleInspectedAgentItem(id: string): void {
    this.inspectedAgentContextId.update((cur) => (cur === id ? null : id));
  }

  async onAgentMentionPicked(request: ResolveMentionRequest): Promise<void> {
    const triggerIdx = this.agentMentionTriggerIndex();
    if (triggerIdx >= 0) {
      const before = this.goalDraft().slice(0, triggerIdx).trimEnd();
      this.goalDraft.set(before ? `${before} ` : '');
    }
    this.closeAgentMentionPicker();
    const enriched: ResolveMentionRequest = {
      ...request,
      inlinePayload:
        request.kind === 'selection' && !request.inlinePayload
          ? this.activeSelection()
          : request.kind === 'openTabs' && !request.inlinePayload && this.openTabPaths().length > 0
            ? this.openTabPaths().join('\n')
            : request.inlinePayload,
      target:
        request.kind === 'selection' && !request.target
          ? this.activeFilePath() || undefined
          : request.target,
    };
    const resolved = await this.aiAssistant.resolveMentionOnly(enriched);
    if (resolved) {
      this.agent.attachAgentContextItem(resolved);
    }
  }

  onAgentDragOver(event: DragEvent): void {
    event.preventDefault();
    if (event.dataTransfer) {
      event.dataTransfer.dropEffect = 'copy';
    }
    this.agentDragOver.set(true);
  }

  async onAgentDrop(event: DragEvent): Promise<void> {
    event.preventDefault();
    this.agentDragOver.set(false);
    const dt = event.dataTransfer;
    if (!dt) {
      return;
    }
    const payload = parseDragContextPayload(dt.getData(DC_CONTEXT_DRAG_MIME));
    if (payload) {
      const item = await this.aiAssistant.resolveDroppedContextOnly(payload);
      if (item) {
        this.agent.attachAgentContextItem(item);
      }
      return;
    }
    if (dt.files && dt.files.length > 0) {
      for (const file of Array.from(dt.files)) {
        if (file.type.startsWith('image/')) {
          this.attachAgentImageFile(file);
        }
      }
      return;
    }
    const plain = dt.getData('text/plain').trim();
    if (plain && !plain.includes('\n')) {
      const item = await this.aiAssistant.resolveMentionOnly({ kind: 'file', target: plain });
      if (item) {
        this.agent.attachAgentContextItem(item);
      }
    }
  }

  onAgentPaste(event: ClipboardEvent): void {
    const items = event.clipboardData?.items;
    if (!items) {
      return;
    }
    for (const item of Array.from(items)) {
      if (item.type.startsWith('image/')) {
        const file = item.getAsFile();
        if (file) {
          event.preventDefault();
          this.attachAgentImageFile(file);
        }
      }
    }
  }

  private attachAgentImageFile(file: File): void {
    const reader = new FileReader();
    reader.onload = () => {
      const dataUrl = typeof reader.result === 'string' ? reader.result : '';
      if (!dataUrl) {
        return;
      }
      void this.aiAssistant
        .resolveMentionOnly({
          kind: 'image',
          label: `@image:${file.name || 'pasted'}`,
          inlinePayload: dataUrl,
          mimeType: file.type || 'image/png',
        })
        .then((resolved) => {
          if (resolved) {
            this.agent.attachAgentContextItem(resolved);
          }
        });
    };
    reader.readAsDataURL(file);
  }

  onSessionChange(event: Event): void {
    const select = event.target as HTMLSelectElement;
    if (!select.value) {
      this.agent.startNewSession();
    } else {
      void this.agent.loadSession(select.value);
    }
  }

  onPlanFeedbackInput(event: Event): void {
    this.planFeedbackDraft.set((event.target as HTMLInputElement).value);
  }

  submitPlanRevision(): void {
    const feedback = this.planFeedbackDraft().trim();
    if (!feedback) {
      return;
    }
    this.agent.revisePlan(feedback);
    this.planFeedbackDraft.set('');
  }

  formatCost(usd: number): string {
    return `$${usd.toFixed(4)}`;
  }

  onBudgetTokensChange(event: Event): void {
    const raw = Number((event.target as HTMLInputElement).value);
    if (Number.isFinite(raw) && raw >= 1_000) {
      this.agent.setBudgetConfig({ maxTokens: Math.round(raw) });
    }
  }

  onBudgetCostChange(event: Event): void {
    const val = (event.target as HTMLInputElement).value.trim();
    if (!val) {
      this.agent.setBudgetConfig({ maxCostUsd: null });
      return;
    }
    const raw = Number(val);
    if (Number.isFinite(raw) && raw >= 0) {
      this.agent.setBudgetConfig({ maxCostUsd: raw });
    }
  }

  onBudgetDurationChange(event: Event): void {
    const val = (event.target as HTMLInputElement).value.trim();
    if (!val) {
      this.agent.setBudgetConfig({ maxDurationSecs: null });
      return;
    }
    const raw = Number(val);
    if (Number.isFinite(raw) && raw >= 10) {
      this.agent.setBudgetConfig({ maxDurationSecs: Math.round(raw) });
    }
  }

  submitGoal(event: Event): void {
    event.preventDefault();
    const goal = this.goalDraft().trim();
    if (!goal) {
      return;
    }
    this.agent.runGoal(goal);
    this.goalDraft.set('');
  }

  runPresetGoal(preset: string): void {
    this.agent.runGoal(preset);
  }

  onQaInput(event: Event): void {
    this.qaDraft.set((event.target as HTMLInputElement).value);
  }

  submitQaQuestion(event: Event): void {
    event.preventDefault();
    const question = this.qaDraft().trim();
    if (!question) {
      return;
    }
    this.agent.askCodebase(question);
    this.qaDraft.set('');
  }

  onIgnoreInput(event: Event): void {
    this.ignoreDraft.set((event.target as HTMLInputElement).value);
  }

  addIgnoreRule(event?: Event): void {
    event?.preventDefault();
    const pattern = this.ignoreDraft().trim();
    if (!pattern) {
      return;
    }
    this.agent.addIgnorePattern(pattern);
    this.ignoreDraft.set('');
  }

  emitDiffReview(file: AiChangeSetFile): void {
    this.openDiffReview.emit(this.agent.createDiffReviewRequest(file));
  }

  emitLocation(filePath: string, line: number, label?: string): void {
    this.openLocation.emit({ filePath, line, column: 1, label });
  }

  emitCitation(citation: CodebaseQaCitation): void {
    this.openLocation.emit({
      filePath: citation.filePath,
      line: citation.line,
      column: 1,
      label: citation.symbol ?? citation.relPath,
    });
  }

  formatTokens(count: number): string {
    return count >= 1000 ? `${(count / 1000).toFixed(1)}k` : String(count);
  }

  stepIcon(status: AgentStepStatus): DcIconName {
    switch (status) {
      case 'completed':
        return 'check-circle';
      case 'running':
        return 'play';
      case 'failed':
        return 'error';
      case 'skipped':
        return 'warning';
      case 'pending':
        return 'info';
    }
  }

  stepTone(status: AgentStepStatus): DcIconTone {
    switch (status) {
      case 'completed':
        return 'success';
      case 'running':
        return 'accent';
      case 'failed':
        return 'danger';
      case 'skipped':
        return 'warning';
      case 'pending':
        return 'muted';
    }
  }

  private createRowSelectionOptions(
    onRowSelected: (rowIndex: number) => void,
  ): Partial<TableOptions> {
    const selectionModel = new SelectionModel('row', 'single');
    selectionModel.addEventSelectionChangedListener({
      onSelectionChanged: () => {
        const indices = selectionModel.getMergedRowIndices();
        if (indices.length > 0) {
          onRowSelected(indices[0]);
        }
      },
    });
    return {
      getSelectionModel: () => selectionModel,
    };
  }
}
