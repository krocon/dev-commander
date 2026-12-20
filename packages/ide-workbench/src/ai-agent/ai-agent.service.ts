import { WorkbenchServiceRegistry } from '../runtime/lazy-service-registry';
import { Injectable, computed, inject, signal } from '@angular/core';
import { DesktopRuntimeService } from '@dev-commander/ui-kit';
import {
  ApiProviderConfig,
  ContextBundle,
  ContextItem,
  DiscoveredModelsResult,
  MemoryProposal,
  ModelCatalogEntry,
} from '../ai/ai.models';
import { AiAssistantService } from '../ai/ai.service';
import { PendingSessionApproval } from './agent-sessions.models';
import { AgentSessionsService } from './agent-sessions.service';
import {
  findCatalogModel,
  getCatalogModelsForProviderKind,
  resolveProviderCapabilities,
} from '../ai/ai-model-catalog';
import {
  AI_AGENT_BACKEND_API,
  AcpAgentDescriptor,
  AcpPermissionRequestDto,
  AcpPromptAttachment,
  AcpRegistrySettings,
  AcpSessionInfo,
  AgentApprovalPolicy,
  AgentApprovalPolicyInput,
  AgentBudgetConfig,
  AgentBudgetStatus,
  AgentMode,
  AgentPlanState,
  AgentRunStatus,
  AgentSessionSummary,
  AgentStepItem,
  AgentToolTraceItem,
  AgentTranscriptEntry,
  AiAgentLocationEvent,
  AiChangeSetFile,
  AiCheckpointItem,
  AiDiffReviewRequest,
  AiDiskFileSyncEvent,
  AiReviewFindingItem,
  AiReviewScope,
  AiReviewSeverity,
  AiTokenBudget,
  BackendAgentEvent,
  BackendAgentPlanStep,
  BackendAiChangeSet,
  CodebaseQaEntry,
  DEFAULT_AGENT_COMMAND_ALLOWLIST,
  PendingBudgetExceeded,
  PendingPlanApproval,
  SandboxStatusDto,
} from './ai-agent.models';
import {
  addCustomAcpAgentOp,
  adoptRemoteAcpAgentOp,
  fetchAcpPublicRegistryOp,
  loadAcpRegistrySettingsOp,
  refreshAcpAgentsOp,
  removeCustomAcpAgentOp,
  respondAcpPermissionOp,
  restartAcpSessionOp,
  runAcpGoalOp,
  saveAcpRegistrySettingsOp,
  selectAgentBackendOp,
  setAcpConfigOptionOp,
  setAcpModeOp,
  stopAcpSessionOp,
} from './ai-agent-acp.controller';
import {
  abortBudgetOp,
  applySuggestedFixOp,
  approvePendingToolOp,
  approvePlanOp,
  askCodebaseOfflineOp,
  cancelRunOp,
  extendBudgetOp,
  rejectPendingToolOp,
  rejectPlanOp,
  restoreCheckpointOp,
  revisePlanOp,
  runGoalOfflineOp,
  runReviewOfflineOp,
  selectProviderOp,
  setApprovalPolicyOp,
  setWorkspaceRootOp,
  setWorkspaceTrustedOp,
  startNewSessionOp,
  updateFileStatusOp,
  updateHunkStatusOp,
} from './ai-agent-actions.helper';
import {
  applyBackendAgentEvent,
  applyManagedHubEvent,
  ingestBackendChangeSetState,
  mapManagedStatusToRunStatus,
} from './ai-agent-events.helper';
import {
  buildCustomCatalogModel,
  INITIAL_CHANGE_SET,
  INITIAL_CHECKPOINTS,
  INITIAL_PLAN_STEPS,
  INITIAL_QA_HISTORY,
  INITIAL_REVIEW_FINDINGS,
  INITIAL_TOKEN_BUDGET,
  INITIAL_TOOL_TRACE,
  LIVE_INITIAL_TOKEN_BUDGET,
  nowTimestamp,
  UNAVAILABLE_SANDBOX_STATUS,
} from './ai-agent-fixtures';
import {
  applyAcceptedChangesOp,
  askCodebaseLiveOp,
  deleteSessionOp,
  discoverModelsForProviderOp,
  loadSessionOp,
  refreshProviderReadinessOp,
  refreshSandboxStatusOp,
  refreshSessionsOp,
  rollbackToCheckpointOp,
  runGoalLiveOp,
  runReviewLiveOp,
} from './ai-agent-live.controller';
import { AiAgentStatePort } from './ai-agent-state.port';

@Injectable({ providedIn: 'root' })
export class AiAgentService {
  private readonly backend = inject(AI_AGENT_BACKEND_API, { optional: true }) ?? null;
  private readonly runtime = inject(DesktopRuntimeService);
  private readonly sessionsHub = inject(AgentSessionsService, { optional: true });
  private readonly aiAssistant = inject(AiAssistantService, { optional: true });
  readonly pendingMemoryProposals = signal<readonly MemoryProposal[]>([]);
  private seq = 200;
  private activeSessionId: string | null = null;
  private lastBackendChangeSet: BackendAiChangeSet | null = null;
  private managedHubUnsubscribe: (() => void) | null = null;
  private readonly managedFallbackApproval = signal<PendingSessionApproval | null>(null);

  readonly activeManagedSessionId = signal<string | null>(null);
  readonly activeManagedSessionWorkspace = signal<string | null>(null);
  readonly activeManagedSessionTitle = signal<string | null>(null);
  readonly activeManagedSessionBranch = signal<string | null>(null);
  readonly activeManagedSessionWorktree = signal<string | null>(null);
  readonly activeManagedPendingApproval = computed<PendingSessionApproval | null>(() => {
    const sid = this.activeManagedSessionId();
    if (!sid) {
      return null;
    }
    const hubApproval = this.sessionsHub?.pendingApprovals()[sid] ?? null;
    return hubApproval ?? this.managedFallbackApproval();
  });

  readonly isLiveMode = computed<boolean>(() => this.backend !== null);
  readonly isDesktopRuntime = computed<boolean>(
    () => this.runtime.isDesktopRuntime() || this.backend !== null,
  );
  readonly workspaceRoot = signal<string>('');
  readonly needsProviderSetup = signal<boolean>(false);
  readonly providers = signal<readonly ApiProviderConfig[]>([]);
  readonly discoveredModelsByProvider = signal<Readonly<Record<string, DiscoveredModelsResult>>>(
    {},
  );
  readonly cliProviderNotice = signal<string | null>(null);
  readonly activeProviderId = signal<string | null>(null);
  readonly activeModel = signal<string | null>(null);
  readonly errorMessage = signal<string | null>(null);

  /** Only providers whose capabilities explicitly support the HTTP tool-calling Agent Loop. */
  readonly compatibleAgentProviders = computed<readonly ApiProviderConfig[]>(() =>
    this.providers().filter((p) => p.enabled && resolveProviderCapabilities(p).supportsAgentLoop),
  );

  readonly incompatibleCliProviders = computed<readonly ApiProviderConfig[]>(() =>
    this.providers().filter((p) => p.enabled && resolveProviderCapabilities(p).isCli),
  );

  readonly activeProvider = computed<ApiProviderConfig | null>(() => {
    const id = this.activeProviderId();
    return this.compatibleAgentProviders().find((p) => p.id === id) ?? null;
  });

  readonly availableModelsForActiveProvider = computed<readonly ModelCatalogEntry[]>(() => {
    const provider = this.activeProvider();
    if (!provider) {
      return [];
    }
    const discovered = this.discoveredModelsByProvider()[provider.id]?.models;
    const base =
      discovered && discovered.length > 0
        ? discovered
        : getCatalogModelsForProviderKind(provider.kind);
    if (base.some((m) => m.id === provider.model)) {
      return base;
    }
    const known = findCatalogModel(provider.kind, provider.model);
    if (known) {
      return [known, ...base];
    }
    return [buildCustomCatalogModel(provider), ...base];
  });

  // --- External ACP Agents (Prompt 013) ---
  readonly acpAgents = signal<readonly AcpAgentDescriptor[]>([]);
  readonly acpRemoteAgents = signal<readonly AcpAgentDescriptor[]>([]);
  readonly allAcpAgents = computed<readonly AcpAgentDescriptor[]>(() => {
    const local = this.acpAgents();
    const seen = new Set(local.map((a) => a.id));
    const extras = this.acpRemoteAgents().filter((a) => !seen.has(a.id));
    return [...local, ...extras];
  });
  readonly selectedAgentBackend = signal<string>('builtin');
  readonly isAcpAgentSelected = computed<boolean>(() => this.selectedAgentBackend() !== 'builtin');
  readonly selectedAcpDescriptor = computed<AcpAgentDescriptor | null>(() => {
    const id = this.selectedAgentBackend();
    if (id === 'builtin') {
      return null;
    }
    return this.allAcpAgents().find((a) => a.id === id) ?? null;
  });
  readonly acpRegistrySettings = signal<AcpRegistrySettings>({
    publicRegistryEnabled: false,
    registryUrl: 'https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json',
    defaultMcpSettings: { useCustomMcp: true, useIdeMcp: true },
    agentServers: {},
  });
  readonly acpSessionInfo = signal<AcpSessionInfo | null>(null);
  readonly pendingAcpPermission = signal<AcpPermissionRequestDto | null>(null);
  readonly followAgent = signal<boolean>(true);
  readonly followLocationEvent = signal<AiAgentLocationEvent | null>(null);
  readonly diskFilesModified = signal<readonly AiDiskFileSyncEvent[]>([]);
  readonly acpAttachments = signal<readonly AcpPromptAttachment[]>([]);
  readonly agentContextItems = signal<readonly ContextItem[]>([]);
  readonly agentContextBundle = computed<ContextBundle>(() => {
    const items = this.agentContextItems();
    const totalBytes = items.filter((i) => i.included).reduce((sum, i) => sum + i.byteLen, 0);
    return { items, totalBytes };
  });

  private activeAcpSessionId: string | null = null;
  private acpTurnCounter = 0;

  // --- Autonomous Agent Mode ---
  readonly runStatus = signal<AgentRunStatus>(this.backend ? 'idle' : 'awaitingApproval');
  readonly agentMode = signal<AgentMode>('execute');
  readonly planState = signal<AgentPlanState>('none');
  readonly pendingPlanApproval = signal<PendingPlanApproval | null>(null);
  readonly budgetConfig = signal<AgentBudgetConfig>({
    maxTokens: 250_000,
    maxCostUsd: 5.0,
    maxDurationSecs: 600,
  });
  readonly budgetStatus = signal<AgentBudgetStatus | null>(null);
  readonly pendingBudgetExceeded = signal<PendingBudgetExceeded | null>(null);
  readonly transcript = signal<readonly AgentTranscriptEntry[]>([]);
  readonly streamingAssistantText = signal<string>('');
  readonly streamingThinkingText = signal<string>('');
  readonly streamingToolArgsByCallId = signal<
    Readonly<Record<string, { readonly toolName: string; readonly args: string }>>
  >({});
  readonly sessions = signal<readonly AgentSessionSummary[]>([]);
  readonly activePersistedSessionId = signal<string | null>(null);
  readonly activeGoal = signal<string>(
    this.backend
      ? ''
      : 'Harden agent tool approval gate, respect Workspace Trust, and normalize keymap collisions',
  );
  readonly approvalPolicy = signal<AgentApprovalPolicy>('ask');
  readonly sandboxStatus = signal<SandboxStatusDto>(UNAVAILABLE_SANDBOX_STATUS);
  readonly commandAllowlist = signal<readonly string[]>(DEFAULT_AGENT_COMMAND_ALLOWLIST);
  readonly effectiveApprovalPolicy = computed<AgentApprovalPolicy>(() => {
    const requested = this.approvalPolicy();
    if (!this.sandboxStatus().available && requested === 'auto') {
      return 'ask';
    }
    return requested;
  });
  readonly sandboxDowngraded = computed<boolean>(
    () =>
      !this.sandboxStatus().available &&
      (this.approvalPolicy() === 'auto' || this.approvalPolicy() === 'allowlist'),
  );
  readonly workspaceTrusted = signal<boolean>(!this.backend);
  readonly planSteps = signal<readonly AgentStepItem[]>(this.backend ? [] : INITIAL_PLAN_STEPS);
  readonly toolTrace = signal<readonly AgentToolTraceItem[]>(
    this.backend ? [] : INITIAL_TOOL_TRACE,
  );
  readonly statusMessage = signal<string | null>(
    this.backend ? null : 'Checkpoint cp-101 created. Waiting for approval on run_tests.',
  );

  readonly pendingApproval = computed<AgentToolTraceItem | null>(
    () => this.toolTrace().find((item) => item.status === 'pending') ?? null,
  );

  // --- Multi-File AI Change Set & Checkpoints ---
  readonly changeSetFiles = signal<readonly AiChangeSetFile[]>(
    this.backend ? [] : INITIAL_CHANGE_SET,
  );
  readonly checkpoints = signal<readonly AiCheckpointItem[]>(
    this.backend ? [] : INITIAL_CHECKPOINTS,
  );

  readonly pendingChangesCount = computed<number>(
    () => this.changeSetFiles().filter((file) => file.status === 'pending').length,
  );

  readonly acceptedChangesCount = computed<number>(
    () =>
      this.changeSetFiles().filter((file) => file.status === 'accepted' || file.status === 'edited')
        .length,
  );

  // --- AI Code Review ---
  readonly reviewScope = signal<AiReviewScope>('uncommitted');
  readonly reviewSeverityFilter = signal<'all' | AiReviewSeverity>('all');
  readonly reviewFindings = signal<readonly AiReviewFindingItem[]>(
    this.backend ? [] : INITIAL_REVIEW_FINDINGS,
  );

  readonly filteredReviewFindings = computed<readonly AiReviewFindingItem[]>(() => {
    const severity = this.reviewSeverityFilter();
    const list = this.reviewFindings();
    if (severity === 'all') {
      return list;
    }
    return list.filter((item) => item.severity === severity);
  });

  readonly openReviewCount = computed<number>(
    () => this.reviewFindings().filter((item) => item.status === 'open').length,
  );

  // --- Codebase Q&A & Token Budget ---
  readonly qaHistory = signal<readonly CodebaseQaEntry[]>(this.backend ? [] : INITIAL_QA_HISTORY);
  readonly tokenBudget = signal<AiTokenBudget>(
    this.backend ? LIVE_INITIAL_TOKEN_BUDGET : INITIAL_TOKEN_BUDGET,
  );

  readonly tokenUsagePercent = computed<number>(() => {
    const budget = this.tokenBudget();
    if (budget.maxTokens <= 0) {
      return 0;
    }
    return Math.min(100, Math.round((budget.usedTokens / budget.maxTokens) * 100));
  });

  private readonly statePort: AiAgentStatePort = {
    backend: this.backend,
    aiAssistant: this.aiAssistant,
    pendingMemoryProposals: this.pendingMemoryProposals,
    workspaceRoot: this.workspaceRoot,
    needsProviderSetup: this.needsProviderSetup,
    providers: this.providers,
    compatibleAgentProviders: this.compatibleAgentProviders,
    discoveredModelsByProvider: this.discoveredModelsByProvider,
    cliProviderNotice: this.cliProviderNotice,
    activeProviderId: this.activeProviderId,
    activeModel: this.activeModel,
    errorMessage: this.errorMessage,
    acpAgents: this.acpAgents,
    acpRemoteAgents: this.acpRemoteAgents,
    allAcpAgents: this.allAcpAgents,
    selectedAgentBackend: this.selectedAgentBackend,
    isAcpAgentSelected: this.isAcpAgentSelected,
    acpRegistrySettings: this.acpRegistrySettings,
    acpSessionInfo: this.acpSessionInfo,
    pendingAcpPermission: this.pendingAcpPermission,
    followAgent: this.followAgent,
    followLocationEvent: this.followLocationEvent,
    diskFilesModified: this.diskFilesModified,
    acpAttachments: this.acpAttachments,
    agentContextBundle: this.agentContextBundle,
    runStatus: this.runStatus,
    agentMode: this.agentMode,
    planState: this.planState,
    pendingPlanApproval: this.pendingPlanApproval,
    budgetConfig: this.budgetConfig,
    budgetStatus: this.budgetStatus,
    pendingBudgetExceeded: this.pendingBudgetExceeded,
    transcript: this.transcript,
    streamingAssistantText: this.streamingAssistantText,
    streamingThinkingText: this.streamingThinkingText,
    streamingToolArgsByCallId: this.streamingToolArgsByCallId,
    sessions: this.sessions,
    activePersistedSessionId: this.activePersistedSessionId,
    activeGoal: this.activeGoal,
    approvalPolicy: this.approvalPolicy,
    sandboxStatus: this.sandboxStatus,
    commandAllowlist: this.commandAllowlist,
    effectiveApprovalPolicy: this.effectiveApprovalPolicy,
    workspaceTrusted: this.workspaceTrusted,
    planSteps: this.planSteps,
    toolTrace: this.toolTrace,
    pendingApproval: this.pendingApproval,
    statusMessage: this.statusMessage,
    changeSetFiles: this.changeSetFiles,
    checkpoints: this.checkpoints,
    reviewFindings: this.reviewFindings,
    qaHistory: this.qaHistory,
    tokenBudget: this.tokenBudget,
    activeManagedSessionId: this.activeManagedSessionId,
    activeManagedSessionWorkspace: this.activeManagedSessionWorkspace,
    managedFallbackApproval: this.managedFallbackApproval,
    getActiveSessionId: () => this.activeSessionId,
    setActiveSessionId: (id) => {
      this.activeSessionId = id;
    },
    getLastBackendChangeSet: () => this.lastBackendChangeSet,
    setLastBackendChangeSet: (cs) => {
      this.lastBackendChangeSet = cs;
    },
    getActiveAcpSessionId: () => this.activeAcpSessionId,
    setActiveAcpSessionId: (id) => {
      this.activeAcpSessionId = id;
    },
    getAcpTurnCounter: () => this.acpTurnCounter,
    incrementAcpTurnCounter: () => {
      this.acpTurnCounter += 1;
      return this.acpTurnCounter;
    },
    nextId: (prefix) => this.nextId(prefix),
    nextSeq: () => this.seq++,
    refreshSessions: () => this.refreshSessions(),
    refreshAcpAgents: () => this.refreshAcpAgents(),
    startNewSession: () => this.startNewSession(),
    keepAll: () => this.keepAll(),
    applyAcceptedChanges: () => this.applyAcceptedChanges(),
    createCheckpoint: (label, filesAffected, goalSummary) =>
      this.createCheckpoint(label, filesAffected, goalSummary),
    restoreCheckpoint: (checkpointId) => this.restoreCheckpoint(checkpointId),
    exitManagedSession: () => this.exitManagedSession(),
  };

  constructor() {
    try {
      inject(WorkbenchServiceRegistry).register('aiAgent', this);
    } catch {
      // Instantiated outside Angular DI (e.g. direct unit test).
    }
    if (this.backend) {
      void this.refreshProviderReadiness();
      void this.refreshSandboxStatus();
      void this.refreshAcpAgents();
      void this.loadAcpRegistrySettings();
    }
  }

  attachAgentContextItem(item: ContextItem): void {
    this.agentContextItems.update((list) => [
      ...list.filter((existing) => existing.id !== item.id),
      item,
    ]);
  }

  toggleAgentContextItem(id: string): void {
    this.agentContextItems.update((list) =>
      list.map((item) => (item.id === id ? { ...item, included: !item.included } : item)),
    );
  }

  removeAgentContextItem(id: string): void {
    this.agentContextItems.update((list) => list.filter((item) => item.id !== id));
  }

  refreshSandboxStatus(): Promise<SandboxStatusDto> {
    return refreshSandboxStatusOp(this.statePort);
  }

  setCommandAllowlist(prefixes: readonly string[]): void {
    const cleaned = prefixes.map((p) => p.trim()).filter((p) => p.length > 0);
    this.commandAllowlist.set(cleaned);
  }

  setWorkspaceRoot(root: string): void {
    setWorkspaceRootOp(this.statePort, root);
  }

  setAgentMode(mode: AgentMode): void {
    this.agentMode.set(mode);
    this.statusMessage.set(
      mode === 'plan'
        ? 'Plan Mode enabled: read-only research first, write/exec tools locked until plan approval.'
        : 'Execute Mode enabled: full tool suite governed by approval policy.',
    );
  }

  setBudgetConfig(patch: Partial<AgentBudgetConfig>): void {
    this.budgetConfig.update((prev) => ({ ...prev, ...patch }));
  }

  refreshSessions(): Promise<readonly AgentSessionSummary[]> {
    return refreshSessionsOp(this.statePort);
  }

  startNewSession(): void {
    startNewSessionOp(this.statePort);
  }

  loadSession(sessionId: string): Promise<boolean> {
    return loadSessionOp(this.statePort, sessionId);
  }

  deleteSession(sessionId: string): Promise<boolean> {
    return deleteSessionOp(this.statePort, sessionId);
  }

  approvePlan(modifiedSteps?: readonly BackendAgentPlanStep[]): boolean {
    return approvePlanOp(this.statePort, modifiedSteps);
  }

  revisePlan(feedback: string): boolean {
    return revisePlanOp(this.statePort, feedback);
  }

  rejectPlan(): boolean {
    return rejectPlanOp(this.statePort);
  }

  extendBudget(addTokens = 100_000, addCostUsd = 2.0, addDurationSecs = 300): boolean {
    return extendBudgetOp(this.statePort, addTokens, addCostUsd, addDurationSecs);
  }

  abortBudget(): boolean {
    return abortBudgetOp(this.statePort);
  }

  refreshProviderReadiness(): Promise<void> {
    return refreshProviderReadinessOp(this.statePort);
  }

  selectProvider(providerId: string): boolean {
    return selectProviderOp(this.statePort, providerId);
  }

  setActiveModel(model: string): void {
    const trimmed = model.trim();
    if (!trimmed) {
      return;
    }
    this.activeModel.set(trimmed);
    const provider = this.activeProvider();
    const entry = provider ? findCatalogModel(provider.kind, trimmed) : null;
    this.tokenBudget.update((b) => ({
      ...b,
      modelName: trimmed,
      maxTokens: entry?.contextWindow ?? b.maxTokens,
    }));
  }

  discoverModelsForProvider(
    providerId: string,
    forceRefresh = false,
  ): Promise<DiscoveredModelsResult | null> {
    return discoverModelsForProviderOp(this.statePort, providerId, forceRefresh);
  }

  setApprovalPolicy(policy: AgentApprovalPolicyInput): void {
    setApprovalPolicyOp(this.statePort, policy);
  }

  setWorkspaceTrusted(trusted: boolean): void {
    setWorkspaceTrustedOp(this.statePort, trusted);
  }

  runGoal(goal: string): void {
    const trimmed = goal.trim();
    if (!trimmed) {
      return;
    }

    const managedId = this.activeManagedSessionId();
    if (managedId && this.sessionsHub) {
      this.activeGoal.set(trimmed);
      this.runStatus.set('running');
      this.errorMessage.set(null);
      void this.sessionsHub.sendPrompt(managedId, trimmed).then((updated) => {
        if (updated) {
          if (this.activeManagedSessionId() === managedId) {
            this.transcript.set(updated.transcript);
          }
        } else if (this.sessionsHub?.errorMessage()) {
          this.errorMessage.set(this.sessionsHub.errorMessage());
          this.runStatus.set('idle');
        }
      });
      return;
    }

    if (this.backend) {
      if (this.isAcpAgentSelected()) {
        void runAcpGoalOp(this.statePort, trimmed);
      } else {
        void runGoalLiveOp(this.statePort, trimmed);
      }
      return;
    }

    runGoalOfflineOp(this.statePort, trimmed);
  }

  approvePendingTool(): boolean {
    return approvePendingToolOp(this.statePort);
  }

  rejectPendingTool(reason = 'Rejected by user'): boolean {
    return rejectPendingToolOp(this.statePort, reason);
  }

  cancelRun(): void {
    cancelRunOp(this.statePort);
  }

  acceptFile(fileId: string): void {
    updateFileStatusOp(this.statePort, fileId, 'accepted');
    this.statusMessage.set('Accepted file change set into workspace.');
  }

  rejectFile(fileId: string): void {
    const target = this.changeSetFiles().find((f) => f.id === fileId);
    updateFileStatusOp(this.statePort, fileId, 'rejected');
    if (target?.preAppliedOnDisk && this.backend) {
      this.statusMessage.set(`Reverting ACP edit on ${target.relPath}...`);
      void this.applyAcceptedChanges();
      return;
    }
    this.statusMessage.set('Rejected proposed file edits.');
  }

  acceptHunk(fileId: string, hunkId: string): void {
    updateHunkStatusOp(this.statePort, fileId, hunkId, 'accepted');
  }

  rejectHunk(fileId: string, hunkId: string): void {
    updateHunkStatusOp(this.statePort, fileId, hunkId, 'rejected');
  }

  keepAll(): void {
    this.changeSetFiles.update((files) =>
      files.map((file) => ({
        ...file,
        status: 'accepted',
        hunks: file.hunks.map((hunk) => ({ ...hunk, status: 'accepted' })),
      })),
    );
    this.statusMessage.set('Accepted all proposed multi-file AI changes.');
  }

  revertAll(): void {
    const hasPreApplied = this.changeSetFiles().some((f) => f.preAppliedOnDisk);
    this.changeSetFiles.update((files) =>
      files.map((file) => ({
        ...file,
        status: 'rejected',
        hunks: file.hunks.map((hunk) => ({ ...hunk, status: 'rejected' })),
      })),
    );
    if (hasPreApplied && this.backend) {
      this.statusMessage.set('Reverting pre-applied ACP edits on disk...');
      void this.applyAcceptedChanges();
      return;
    }
    this.statusMessage.set('Reverted all proposed multi-file AI changes.');
  }

  createDiffReviewRequest(file: AiChangeSetFile): AiDiffReviewRequest {
    return {
      fileId: file.id,
      filePath: file.filePath,
      relPath: file.relPath,
      leftLabel: `${file.relPath} (Workspace)`,
      rightLabel: `${file.relPath} (AI Proposed)`,
      originalContent: file.originalContent,
      proposedContent: file.proposedContent,
    };
  }

  createCheckpoint(label: string, filesAffected: number, goalSummary: string): AiCheckpointItem {
    const checkpoint: AiCheckpointItem = {
      id: this.nextId('cp'),
      label,
      createdAt: nowTimestamp(),
      filesAffected,
      goalSummary,
      restored: false,
    };
    this.checkpoints.update((list) => [checkpoint, ...list]);
    return checkpoint;
  }

  applyAcceptedChanges(): Promise<boolean> {
    return applyAcceptedChangesOp(this.statePort);
  }

  rollbackToCheckpoint(checkpointId: string): Promise<boolean> {
    return rollbackToCheckpointOp(this.statePort, checkpointId);
  }

  restoreCheckpoint(checkpointId: string): boolean {
    return restoreCheckpointOp(this.statePort, checkpointId);
  }

  setReviewScope(scope: AiReviewScope): void {
    this.reviewScope.set(scope);
  }

  setReviewSeverityFilter(severity: 'all' | AiReviewSeverity): void {
    this.reviewSeverityFilter.set(severity);
  }

  runReview(scope?: AiReviewScope): readonly AiReviewFindingItem[] {
    const activeScope = scope ?? this.reviewScope();
    this.reviewScope.set(activeScope);
    if (this.backend) {
      void runReviewLiveOp(this.statePort, activeScope);
      return this.reviewFindings();
    }
    return runReviewOfflineOp(this.statePort, activeScope);
  }

  applySuggestedFix(findingId: string): boolean {
    return applySuggestedFixOp(this.statePort, findingId);
  }

  dismissFinding(findingId: string): void {
    this.reviewFindings.update((list) =>
      list.map((item) => (item.id === findingId ? { ...item, status: 'dismissed' } : item)),
    );
  }

  askCodebase(rawQuestion: string): CodebaseQaEntry | null {
    const trimmed = rawQuestion.trim();
    if (!trimmed) {
      return null;
    }
    if (this.backend) {
      void askCodebaseLiveOp(this.statePort, trimmed);
      return null;
    }
    return askCodebaseOfflineOp(this.statePort, trimmed);
  }

  addIgnorePattern(pattern: string): void {
    const clean = pattern.trim();
    if (!clean) {
      return;
    }
    this.tokenBudget.update((budget) =>
      budget.ignoredPatterns.includes(clean)
        ? budget
        : { ...budget, ignoredPatterns: [...budget.ignoredPatterns, clean] },
    );
  }

  removeIgnorePattern(pattern: string): void {
    this.tokenBudget.update((budget) => ({
      ...budget,
      ignoredPatterns: budget.ignoredPatterns.filter((item) => item !== pattern),
    }));
  }

  // --- External ACP Agent Methods (Prompt 013) ---
  refreshAcpAgents(): Promise<readonly AcpAgentDescriptor[]> {
    return refreshAcpAgentsOp(this.statePort);
  }

  loadAcpRegistrySettings(): Promise<AcpRegistrySettings> {
    return loadAcpRegistrySettingsOp(this.statePort);
  }

  saveAcpRegistrySettings(settings: AcpRegistrySettings): Promise<boolean> {
    return saveAcpRegistrySettingsOp(this.statePort, settings);
  }

  addCustomAcpAgent(
    name: string,
    command: string,
    args: readonly string[],
    description?: string,
  ): Promise<boolean> {
    return addCustomAcpAgentOp(this.statePort, name, command, args, description);
  }

  removeCustomAcpAgent(name: string): Promise<boolean> {
    return removeCustomAcpAgentOp(this.statePort, name);
  }

  adoptRemoteAcpAgent(desc: AcpAgentDescriptor): Promise<boolean> {
    return adoptRemoteAcpAgentOp(this.statePort, desc);
  }

  fetchAcpPublicRegistry(customUrl?: string | null): Promise<readonly AcpAgentDescriptor[]> {
    return fetchAcpPublicRegistryOp(this.statePort, customUrl);
  }

  selectAgentBackend(agentId: string): void {
    selectAgentBackendOp(this.statePort, agentId);
  }

  setFollowAgent(enabled: boolean): void {
    this.followAgent.set(enabled);
  }

  addAcpAttachment(attachment: AcpPromptAttachment): void {
    this.acpAttachments.update((list) => [...list, attachment]);
  }

  removeAcpAttachment(index: number): void {
    this.acpAttachments.update((list) => list.filter((_, idx) => idx !== index));
  }

  clearAcpAttachments(): void {
    this.acpAttachments.set([]);
  }

  respondAcpPermission(optionId: string | null, cancelled = false): Promise<boolean> {
    return respondAcpPermissionOp(this.statePort, optionId, cancelled);
  }

  setAcpMode(modeId: string): Promise<boolean> {
    return setAcpModeOp(this.statePort, modeId);
  }

  setAcpConfigOption(configId: string, value: string, isBoolean = false): Promise<boolean> {
    return setAcpConfigOptionOp(this.statePort, configId, value, isBoolean);
  }

  stopAcpSession(): Promise<void> {
    return stopAcpSessionOp(this.statePort);
  }

  restartAcpSession(): Promise<boolean> {
    return restartAcpSessionOp(this.statePort);
  }

  openManagedSession(session: {
    readonly id: string;
    readonly workspaceRoot?: string | null;
    readonly title: string;
    readonly effectiveRoot: string;
    readonly branchName?: string | null;
    readonly worktreePath?: string | null;
    readonly agentKind: 'builtIn' | 'acp';
    readonly agentId: string;
    readonly status: string;
    readonly initialPrompt: string;
    readonly transcript: readonly AgentTranscriptEntry[];
    readonly changeSet?: BackendAiChangeSet | null;
    readonly pendingApproval?: PendingSessionApproval | null;
  }): void {
    this.managedHubUnsubscribe?.();
    this.managedHubUnsubscribe = null;

    const sessionWs = session.workspaceRoot?.trim() || this.workspaceRoot().trim() || null;
    this.activeSessionId = session.id;
    this.activePersistedSessionId.set(session.id);
    this.activeManagedSessionId.set(session.id);
    this.activeManagedSessionWorkspace.set(sessionWs);
    this.activeManagedSessionTitle.set(session.title);
    this.activeManagedSessionBranch.set(session.branchName ?? null);
    this.activeManagedSessionWorktree.set(session.worktreePath ?? session.effectiveRoot);
    this.activeGoal.set(session.initialPrompt);
    this.transcript.set(session.transcript);
    this.streamingAssistantText.set('');
    this.streamingThinkingText.set('');
    this.selectedAgentBackend.set(session.agentKind === 'acp' ? session.agentId : 'builtin');
    this.runStatus.set(mapManagedStatusToRunStatus(session.status));

    const initialApproval =
      session.pendingApproval ?? this.sessionsHub?.pendingApprovals()[session.id] ?? null;
    this.managedFallbackApproval.set(initialApproval);

    if (session.changeSet) {
      ingestBackendChangeSetState(this.statePort, session.changeSet, session.effectiveRoot);
    }
    this.errorMessage.set(null);

    if (this.sessionsHub) {
      this.managedHubUnsubscribe = this.sessionsHub.addHubEventListener((ev) =>
        applyManagedHubEvent(this.statePort, session.id, ev),
      );
    }
  }

  exitManagedSession(): void {
    this.managedHubUnsubscribe?.();
    this.managedHubUnsubscribe = null;
    this.activeManagedSessionId.set(null);
    this.activeManagedSessionWorkspace.set(null);
    this.activeManagedSessionTitle.set(null);
    this.activeManagedSessionBranch.set(null);
    this.activeManagedSessionWorktree.set(null);
    this.managedFallbackApproval.set(null);
  }

  async respondToManagedApproval(choice: {
    readonly approved?: boolean;
    readonly optionId?: string | null;
    readonly cancelled?: boolean;
    readonly feedback?: string | null;
  }): Promise<boolean> {
    const approval = this.activeManagedPendingApproval();
    if (!approval || !this.sessionsHub) {
      return false;
    }
    const ok = await this.sessionsHub.respondToApproval(approval, choice);
    if (ok) {
      this.managedFallbackApproval.set(null);
      this.runStatus.set('running');
    }
    return ok;
  }

  private handleBackendAgentEvent(ev: BackendAgentEvent, workspaceRoot: string): void {
    applyBackendAgentEvent(this.statePort, ev, workspaceRoot);
  }

  private nextId(prefix: string): string {
    this.seq += 1;
    return `${prefix}-${this.seq}`;
  }
}
