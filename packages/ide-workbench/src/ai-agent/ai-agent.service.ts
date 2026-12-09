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
import { AgentSessionHubEvent, PendingSessionApproval } from './agent-sessions.models';
import { AgentSessionsService } from './agent-sessions.service';
import {
  findCatalogModel,
  getCatalogModelsForProviderKind,
  getDefaultModelForProviderKind,
  resolveProviderCapabilities,
} from '../ai/ai-model-catalog';
import {
  AI_AGENT_BACKEND_API,
  AcpAgentDescriptor,
  AcpDiffItem,
  AcpEvent,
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
  AgentStepStatus,
  AgentToolRisk,
  AgentToolTraceItem,
  AgentTranscriptEntry,
  AiAgentLocationEvent,
  AiChangeSetFile,
  AiChangeSetHunk,
  AiChangeSetStatus,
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
  CodebaseQaCitation,
  CodebaseQaEntry,
  DEFAULT_AGENT_COMMAND_ALLOWLIST,
  PendingBudgetExceeded,
  PendingPlanApproval,
  PersistedAgentSession,
  SandboxStatusDto,
} from './ai-agent.models';

const UNAVAILABLE_SANDBOX_STATUS: SandboxStatusDto = {
  available: false,
  backend: 'unavailable',
  label: 'Unavailable',
  isolatesFilesystem: false,
  isolatesNetwork: false,
  detail:
    'OS command sandbox is unavailable in this environment; shell command auto-approval is automatically downgraded to "ask".',
};

function normalizeApprovalPolicy(policy: AgentApprovalPolicyInput): AgentApprovalPolicy {
  switch (policy) {
    case 'allowlist':
    case 'autoSafeAskCommands':
      return 'allowlist';
    case 'auto':
    case 'supervisedWorkspace':
      return 'auto';
    case 'ask':
    case 'askEvery':
    default:
      return 'ask';
  }
}

const INITIAL_PLAN_STEPS: readonly AgentStepItem[] = [
  {
    id: 'step-1',
    index: 1,
    title: 'Inspect workspace index & active diagnostics',
    detail: 'Read keymap conflict checker and LSP diagnostics across packages/ui-kit.',
    status: 'completed',
    toolName: 'search_workspace',
    durationMs: 142,
  },
  {
    id: 'step-2',
    index: 2,
    title: 'Draft atomic multi-file patch',
    detail: 'Update keymap conflict resolver, Rust command validator, and unit tests.',
    status: 'completed',
    toolName: 'propose_edit',
    durationMs: 380,
  },
  {
    id: 'step-3',
    index: 3,
    title: 'Verify unit tests & clippy gate',
    detail: 'Run cargo test -p dc-ai and Vitest suite after user approval.',
    status: 'running',
    toolName: 'run_tests',
  },
];

const INITIAL_TOOL_TRACE: readonly AgentToolTraceItem[] = [
  {
    id: 'trace-1',
    toolName: 'search_workspace',
    summary: 'Located 4 references to detectKeymapConflicts via dc-index FTS5',
    argumentsPreview: '{ query: "detectKeymapConflicts", limit: 20 }',
    risk: 'readOnly',
    status: 'completed',
    timestamp: '10:14:02',
    outputPreview: 'packages/ui-kit/src/actions/action-catalog.service.ts:118',
    requiresApproval: false,
  },
  {
    id: 'trace-2',
    toolName: 'propose_edit',
    summary: 'Prepared 3-file AI Change Set (42 additions, 11 deletions)',
    argumentsPreview: '{ files: 3, checkpoint: "cp-101" }',
    risk: 'modifiesFiles',
    status: 'approved',
    timestamp: '10:14:05',
    outputPreview: 'Staged in AI Diff Review queue (awaiting Accept/Reject)',
    requiresApproval: false,
  },
  {
    id: 'trace-3',
    toolName: 'run_tests',
    summary: 'Execute workspace test target: pnpm test -- ai-agent',
    argumentsPreview: '{ command: "pnpm", args: ["test", "--", "ai-agent"] }',
    risk: 'command',
    status: 'pending',
    timestamp: '10:14:07',
    requiresApproval: true,
  },
];

const INITIAL_CHANGE_SET: readonly AiChangeSetFile[] = [
  {
    id: 'chg-1',
    filePath: '/workspace/crates/dc-ai/src/agent.rs',
    relPath: 'crates/dc-ai/src/agent.rs',
    language: 'rust',
    linesAdded: 24,
    linesRemoved: 5,
    status: 'pending',
    summary: 'Enforce Workspace Trust guard before executing shell or MCP tools',
    originalContent: [
      'pub fn can_execute_tool(policy: ApprovalPolicy, risk: ToolRisk) -> bool {',
      '    match policy {',
      '        ApprovalPolicy::AskEvery => false,',
      '        ApprovalPolicy::AutoSafeAskCommands => risk == ToolRisk::ReadOnly,',
      '    }',
      '}',
    ].join('\n'),
    proposedContent: [
      'pub fn can_execute_tool(policy: ApprovalPolicy, risk: ToolRisk, trusted: bool) -> bool {',
      '    if !trusted && matches!(risk, ToolRisk::Command | ToolRisk::Destructive) {',
      '        return false;',
      '    }',
      '    match policy {',
      '        ApprovalPolicy::AskEvery => false,',
      '        ApprovalPolicy::AutoSafeAskCommands => matches!(risk, ToolRisk::ReadOnly | ToolRisk::ModifiesFiles),',
      '        ApprovalPolicy::SupervisedWorkspace => risk != ToolRisk::Destructive,',
      '    }',
      '}',
    ].join('\n'),
    hunks: [
      {
        id: 'chg-1-h1',
        header: '@@ -1,6 +1,10 @@ fn can_execute_tool',
        oldStart: 1,
        newStart: 1,
        linesAdded: 24,
        linesRemoved: 5,
        status: 'pending',
      },
    ],
  },
  {
    id: 'chg-2',
    filePath: '/workspace/packages/ui-kit/src/actions/action-catalog.service.ts',
    relPath: 'packages/ui-kit/src/actions/action-catalog.service.ts',
    language: 'typescript',
    linesAdded: 12,
    linesRemoved: 4,
    status: 'pending',
    summary: 'Normalize chord comparison for macOS Cmd vs Ctrl bindings',
    originalContent: [
      'export function hasChordCollision(a: string, b: string): boolean {',
      '  return a.toLowerCase() === b.toLowerCase();',
      '}',
    ].join('\n'),
    proposedContent: [
      'export function hasChordCollision(a: string, b: string): boolean {',
      '  const normA = normalizeChord(a).toLowerCase();',
      '  const normB = normalizeChord(b).toLowerCase();',
      '  return normA.length > 0 && normA === normB;',
      '}',
    ].join('\n'),
    hunks: [
      {
        id: 'chg-2-h1',
        header: '@@ -116,3 +116,5 @@ hasChordCollision',
        oldStart: 116,
        newStart: 116,
        linesAdded: 12,
        linesRemoved: 4,
        status: 'pending',
      },
    ],
  },
  {
    id: 'chg-3',
    filePath: '/workspace/crates/dc-ai/tests/agent_guard.rs',
    relPath: 'crates/dc-ai/tests/agent_guard.rs',
    language: 'rust',
    linesAdded: 18,
    linesRemoved: 2,
    status: 'accepted',
    summary: 'Add regression test ensuring Restricted Mode denies command tools',
    originalContent: '// placeholder test\n',
    proposedContent: [
      '#[test]',
      'fn restricted_workspace_blocks_shell_tools() {',
      '    assert!(!can_execute_tool(ApprovalPolicy::SupervisedWorkspace, ToolRisk::Command, false));',
      '}',
    ].join('\n'),
    hunks: [
      {
        id: 'chg-3-h1',
        header: '@@ -1,1 +1,4 @@ restricted_workspace_blocks_shell_tools',
        oldStart: 1,
        newStart: 1,
        linesAdded: 18,
        linesRemoved: 2,
        status: 'accepted',
      },
    ],
  },
];

const INITIAL_CHECKPOINTS: readonly AiCheckpointItem[] = [
  {
    id: 'cp-101',
    label: 'Before Agent Run: Workspace Trust & Keymap Guard',
    createdAt: '10:14:01',
    filesAffected: 3,
    goalSummary: 'Harden agent tool approval gate and keymap collision check',
    restored: false,
  },
  {
    id: 'cp-100',
    label: 'Before Refactor: Diff Review Stream Channel',
    createdAt: '09:42:18',
    filesAffected: 2,
    goalSummary: 'Stream incremental agent step updates via Tauri IPC channel',
    restored: false,
  },
];

const INITIAL_REVIEW_FINDINGS: readonly AiReviewFindingItem[] = [
  {
    id: 'rev-1',
    filePath: '/workspace/crates/dc-ai/src/providers.rs',
    relPath: 'crates/dc-ai/src/providers.rs',
    line: 214,
    category: 'security',
    severity: 'critical',
    title: 'Potential secret token leakage in error trace log',
    description:
      'Error formatting interpolates raw request headers when upstream returns HTTP 401. Redact Authorization headers before logging.',
    suggestedFix:
      'Sanitize header map via redact_sensitive_headers(&headers) before emitting tracing::warn!.',
    status: 'open',
  },
  {
    id: 'rev-2',
    filePath: '/workspace/crates/dc-editor-core/src/viewport.rs',
    relPath: 'crates/dc-editor-core/src/viewport.rs',
    line: 88,
    category: 'performance',
    severity: 'high',
    title: 'Unnecessary Rope clone on viewport slice scroll',
    description:
      'Calling rope.clone() inside render_frame allocates per scroll tick on 50 MB files. Borrow an immutable RopeSlice instead.',
    suggestedFix: 'Replace `let slice = rope.clone().slice(range);` with `rope.slice(range)`.',
    status: 'open',
  },
  {
    id: 'rev-3',
    filePath: '/workspace/packages/ide-workbench/src/debug/debug.service.ts',
    relPath: 'packages/ide-workbench/src/debug/debug.service.ts',
    line: 164,
    category: 'bug',
    severity: 'medium',
    title: 'Stale frame index when switching threads during step-over',
    description:
      'Switching activeThreadId preserves the previous thread activeFrameId when the new thread has fewer frames.',
    suggestedFix: 'Reset activeFrameId to frames[0]?.id ?? null inside selectThread().',
    status: 'open',
  },
  {
    id: 'rev-4',
    filePath: '/workspace/packages/ui-kit/src/actions/action-catalog.service.ts',
    relPath: 'packages/ui-kit/src/actions/action-catalog.service.ts',
    line: 142,
    category: 'missingTest',
    severity: 'low',
    title: 'Missing edge-case test for multi-chord prefix overlap',
    description:
      'Single-chord shortcuts are tested, but two-chord sequences sharing a prefix have no Vitest coverage.',
    suggestedFix: 'Add spec asserting Cmd+K Cmd+C collides with Cmd+K in same when-context.',
    status: 'open',
  },
];

const INITIAL_QA_HISTORY: readonly CodebaseQaEntry[] = [
  {
    id: 'qa-1',
    question: 'Where are keymap conflicts detected and surfaced in Settings?',
    answer:
      'ActionCatalogService normalizes keyboard chords and computes duplicate bindings per context scope. SettingsDialogComponent binds those conflicts into the GuiExpert Keymap grid with warning badges.',
    askedAt: '10:02:14',
    retrievalSources: ['FTS5', 'Tree-sitter Symbols', 'Import Graph'],
    citations: [
      {
        id: 'cit-1',
        filePath: '/workspace/packages/ui-kit/src/actions/action-catalog.service.ts',
        relPath: 'packages/ui-kit/src/actions/action-catalog.service.ts',
        line: 118,
        symbol: 'ActionCatalogService.findConflicts',
        excerpt: 'Groups registered actions by normalized chord and when-clause.',
      },
      {
        id: 'cit-2',
        filePath: '/workspace/packages/ide-workbench/src/settings/settings-dialog.component.ts',
        relPath: 'packages/ide-workbench/src/settings/settings-dialog.component.ts',
        line: 3492,
        symbol: 'SettingsDialogComponent.keymapTableModel',
        excerpt: 'Projects keymap rows and conflict counts into <dc-data-grid>.',
      },
    ],
    secretRedactionsCount: 0,
  },
  {
    id: 'qa-2',
    question: 'How does a file diff flow from Rust dc-diff into the Angular File-Compare UI?',
    answer:
      'crates/dc-diff computes bounded line/word hunks and character edits on a spawn_blocking thread. apps/ide/src-tauri exposes thin async commands consumed by DiffBackendApi in packages/file-compare, with an in-memory browser fallback.',
    askedAt: '10:08:39',
    retrievalSources: ['FTS5', 'Tree-sitter Symbols'],
    citations: [
      {
        id: 'cit-3',
        filePath: '/workspace/crates/dc-diff/src/lib.rs',
        relPath: 'crates/dc-diff/src/lib.rs',
        line: 64,
        symbol: 'compute_diff',
        excerpt: 'Produces structured DiffHunk slices without transferring unchanged megabytes.',
      },
      {
        id: 'cit-4',
        filePath: '/workspace/packages/file-compare/src/file-compare.component.ts',
        relPath: 'packages/file-compare/src/file-compare.component.ts',
        line: 42,
        symbol: 'FileCompareComponent',
        excerpt: 'Renders side-by-side and unified diff panes with hunk accept/reject actions.',
      },
    ],
    secretRedactionsCount: 0,
  },
];

const INITIAL_TOKEN_BUDGET: AiTokenBudget = {
  modelName: getDefaultModelForProviderKind('anthropic'),
  usedTokens: 28_400,
  maxTokens: 1_000_000,
  contextFilesCount: 7,
  pinnedItems: ['AGENTS.md', 'crates/dc-ai/src/agent.rs', 'packages/ui-kit/src/themes.ts'],
  ignoredPatterns: ['.env*', 'secrets/**', '**/*.pem', '**/*.key', 'target/**'],
  redactedSecretsCount: 2,
};

const SECRET_PATTERN =
  /(?:sk-[A-Za-z0-9]{12,}|ghp_[A-Za-z0-9]{12,}|AKIA[0-9A-Z]{16}|(?:API_KEY|SECRET|TOKEN)\s*=\s*[^\s]+)/g;

function nowTimestamp(): string {
  const now = new Date();
  const hh = String(now.getHours()).padStart(2, '0');
  const mm = String(now.getMinutes()).padStart(2, '0');
  const ss = String(now.getSeconds()).padStart(2, '0');
  return `${hh}:${mm}:${ss}`;
}

const LIVE_INITIAL_TOKEN_BUDGET: AiTokenBudget = {
  modelName: 'No provider configured',
  usedTokens: 0,
  maxTokens: 128_000,
  contextFilesCount: 0,
  pinnedItems: [],
  ignoredPatterns: ['.dcaiignore', '.aiignore'],
  redactedSecretsCount: 0,
};

function mapBackendStepStatus(status: BackendAgentPlanStep['status']): AgentStepStatus {
  switch (status) {
    case 'inProgress':
      return 'running';
    case 'completed':
      return 'completed';
    case 'failed':
      return 'failed';
    case 'skipped':
    case 'cancelled':
      return 'skipped';
    default:
      return 'pending';
  }
}

function mapToolRisk(tool: string): AgentToolRisk {
  const lower = tool.toLowerCase();
  if (
    lower.includes('shell') ||
    lower.includes('command') ||
    lower.includes('test') ||
    lower.includes('mcp')
  ) {
    return 'command';
  }
  if (
    lower.includes('edit') ||
    lower.includes('write') ||
    lower.includes('rename') ||
    lower.includes('patch')
  ) {
    return 'modifiesFiles';
  }
  return 'readOnly';
}

function guessLanguage(relPath: string): string {
  const ext = relPath.split('.').pop()?.toLowerCase() ?? '';
  switch (ext) {
    case 'rs':
      return 'rust';
    case 'ts':
    case 'tsx':
      return 'typescript';
    case 'js':
    case 'jsx':
      return 'javascript';
    case 'css':
    case 'scss':
      return 'css';
    case 'html':
      return 'html';
    case 'json':
      return 'json';
    case 'sql':
      return 'sql';
    default:
      return 'plaintext';
  }
}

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
    return [
      {
        id: provider.model,
        providerKind: provider.kind,
        displayName: provider.model,
        family: 'custom',
        contextWindow: 128_000,
        maxOutputTokens: 16_384,
        defaultMaxTokens: 8_192,
        apiMode:
          provider.kind === 'anthropic'
            ? 'anthropicMessages'
            : provider.kind === 'openAi'
              ? 'openAiResponses'
              : provider.kind === 'gemini'
                ? 'geminiGenerateContent'
                : 'openAiChatCompletions',
        supportsTemperature: provider.kind !== 'openAi',
        supportsTools: true,
        supportsStreamingTools: true,
        supportsPromptCaching: provider.kind !== 'localOpenAi',
        thinkingMode: 'none',
        allowedThinkingEfforts: [],
        pricing: null,
        discovered: false,
      },
      ...base,
    ];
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
  private activeAcpSessionId: string | null = null;
  private acpTurnCounter = 0;

  // --- Autonomous Agent Mode ---
  // Desktop live mode starts completely clean (zero fake demo runs); browser preview keeps demos.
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

  async refreshSandboxStatus(): Promise<SandboxStatusDto> {
    if (!this.backend?.getSandboxStatus) {
      this.sandboxStatus.set(UNAVAILABLE_SANDBOX_STATUS);
      return UNAVAILABLE_SANDBOX_STATUS;
    }
    try {
      const status = await this.backend.getSandboxStatus();
      if (status && typeof status.available === 'boolean') {
        this.sandboxStatus.set(status);
        return status;
      }
    } catch {
      // Fail closed to unavailable -> automatic downgrade to 'ask'.
    }
    this.sandboxStatus.set(UNAVAILABLE_SANDBOX_STATUS);
    return UNAVAILABLE_SANDBOX_STATUS;
  }

  setCommandAllowlist(prefixes: readonly string[]): void {
    const cleaned = prefixes.map((p) => p.trim()).filter((p) => p.length > 0);
    this.commandAllowlist.set(cleaned);
  }

  setWorkspaceRoot(root: string): void {
    const normalized = root.trim();
    if (normalized === this.workspaceRoot()) {
      return;
    }
    this.workspaceRoot.set(normalized);
    // Preserve an open managed session belonging to this workspace when the Agent Panel mounts lazily.
    if (
      this.activeManagedSessionId() &&
      normalized &&
      this.activeManagedSessionWorkspace() === normalized
    ) {
      void this.refreshSessions();
      void this.refreshAcpAgents();
      return;
    }
    this.exitManagedSession();
    this.activeSessionId = null;
    if (this.activeAcpSessionId) {
      const prevAcp = this.activeAcpSessionId;
      this.activeAcpSessionId = null;
      this.acpSessionInfo.set(null);
      this.pendingAcpPermission.set(null);
      if (this.backend?.stopAcpSession) {
        void this.backend.stopAcpSession(prevAcp);
      }
    }
    this.activePersistedSessionId.set(null);
    this.lastBackendChangeSet = null;
    this.activeGoal.set('');
    this.runStatus.set('idle');
    this.planState.set('none');
    this.pendingPlanApproval.set(null);
    this.pendingBudgetExceeded.set(null);
    this.budgetStatus.set(null);
    this.transcript.set([]);
    this.streamingAssistantText.set('');
    this.streamingThinkingText.set('');
    this.streamingToolArgsByCallId.set({});
    this.planSteps.set([]);
    this.toolTrace.set([]);
    this.changeSetFiles.set([]);
    this.checkpoints.set([]);
    this.reviewFindings.set([]);
    this.qaHistory.set([]);
    this.errorMessage.set(null);
    this.statusMessage.set(
      normalized ? `Workspace ready (${normalized}).` : 'Open a project folder to run AI Agent.',
    );
    if (normalized) {
      void this.refreshSessions();
      void this.refreshAcpAgents();
    } else {
      this.sessions.set([]);
    }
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

  async refreshSessions(): Promise<readonly AgentSessionSummary[]> {
    const ws = this.workspaceRoot().trim();
    if (!this.backend?.listSessions || !ws) {
      return this.sessions();
    }
    try {
      const list = await this.backend.listSessions(ws);
      this.sessions.set(list);
      return list;
    } catch {
      return this.sessions();
    }
  }

  startNewSession(): void {
    this.exitManagedSession();
    this.activePersistedSessionId.set(null);
    this.lastBackendChangeSet = null;
    this.planState.set('none');
    this.pendingPlanApproval.set(null);
    this.pendingBudgetExceeded.set(null);
    this.budgetStatus.set(null);
    this.transcript.set([]);
    this.streamingAssistantText.set('');
    this.streamingThinkingText.set('');
    this.streamingToolArgsByCallId.set({});
    this.planSteps.set([]);
    this.toolTrace.set([]);
    this.changeSetFiles.set([]);
    this.checkpoints.set([]);
    this.activeGoal.set('');
    this.runStatus.set('idle');
    this.errorMessage.set(null);
    this.statusMessage.set('Started a new AI Agent session.');
  }

  async loadSession(sessionId: string): Promise<boolean> {
    const ws = this.workspaceRoot().trim();
    if (!this.backend?.loadSession || !ws || !sessionId.trim()) {
      return false;
    }
    try {
      const session = await this.backend.loadSession(ws, sessionId);
      this.hydratePersistedSession(session, ws);
      this.statusMessage.set(`Loaded persisted session "${session.title}".`);
      return true;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.errorMessage.set(msg);
      return false;
    }
  }

  async deleteSession(sessionId: string): Promise<boolean> {
    const ws = this.workspaceRoot().trim();
    if (!this.backend?.deleteSession || !ws || !sessionId.trim()) {
      return false;
    }
    try {
      const deleted = await this.backend.deleteSession(ws, sessionId);
      if (this.activePersistedSessionId() === sessionId) {
        this.startNewSession();
      }
      await this.refreshSessions();
      return deleted;
    } catch {
      return false;
    }
  }

  approvePlan(modifiedSteps?: readonly BackendAgentPlanStep[]): boolean {
    const pending = this.pendingPlanApproval();
    if (!pending) {
      return false;
    }
    this.pendingPlanApproval.set(null);
    this.planState.set('approved');
    this.agentMode.set('execute');
    this.runStatus.set('running');
    this.statusMessage.set('Plan approved; switching to Execute mode...');
    if (this.backend?.respondPlan && this.activeSessionId) {
      void this.backend.respondPlan(this.activeSessionId, 'approve', null, modifiedSteps ?? null);
    }
    return true;
  }

  revisePlan(feedback: string): boolean {
    const pending = this.pendingPlanApproval();
    const trimmed = feedback.trim();
    if (!pending || !trimmed) {
      return false;
    }
    this.pendingPlanApproval.set(null);
    this.planState.set('planning');
    this.runStatus.set('planning');
    this.statusMessage.set('Sent revision feedback to agent in Plan Mode...');
    if (this.backend?.respondPlan && this.activeSessionId) {
      void this.backend.respondPlan(this.activeSessionId, 'revise', trimmed, null);
    }
    return true;
  }

  rejectPlan(): boolean {
    const pending = this.pendingPlanApproval();
    if (!pending) {
      return false;
    }
    this.pendingPlanApproval.set(null);
    this.planState.set('rejected');
    this.runStatus.set('cancelled');
    this.statusMessage.set('Plan rejected by user.');
    if (this.backend?.respondPlan && this.activeSessionId) {
      void this.backend.respondPlan(this.activeSessionId, 'reject', null, null);
    }
    return true;
  }

  extendBudget(addTokens = 100_000, addCostUsd = 2.0, addDurationSecs = 300): boolean {
    const pending = this.pendingBudgetExceeded();
    if (!pending) {
      return false;
    }
    this.pendingBudgetExceeded.set(null);
    this.runStatus.set('running');
    this.statusMessage.set(
      `Budget extended (+${addTokens.toLocaleString()} tokens); resuming agent...`,
    );
    if (this.backend?.respondBudget && this.activeSessionId) {
      void this.backend.respondBudget(
        this.activeSessionId,
        true,
        addTokens,
        addCostUsd,
        addDurationSecs,
      );
    }
    return true;
  }

  abortBudget(): boolean {
    const pending = this.pendingBudgetExceeded();
    if (!pending) {
      return false;
    }
    this.pendingBudgetExceeded.set(null);
    this.runStatus.set('cancelled');
    this.statusMessage.set('Agent stopped after reaching budget limit.');
    if (this.backend?.respondBudget && this.activeSessionId) {
      void this.backend.respondBudget(this.activeSessionId, false);
    }
    return true;
  }

  async refreshProviderReadiness(): Promise<void> {
    if (!this.backend) {
      this.needsProviderSetup.set(false);
      this.cliProviderNotice.set(null);
      return;
    }
    try {
      const providers = await this.backend.listProviders();
      this.providers.set(providers);

      const compatible = providers.filter(
        (p) => p.enabled && resolveProviderCapabilities(p).supportsAgentLoop,
      );
      const isProviderReady = (p: ApiProviderConfig): boolean =>
        p.kind === 'localOpenAi'
          ? p.ready !== false
          : p.hasCredentials === true && p.ready !== false;

      const existing = compatible.find(
        (p) => p.id === this.activeProviderId() && isProviderReady(p),
      );
      const cloudReady = compatible.find((p) => p.kind !== 'localOpenAi' && isProviderReady(p));
      const localReady = compatible.find((p) => p.kind === 'localOpenAi' && isProviderReady(p));
      const active = existing ?? cloudReady ?? localReady ?? null;

      const connectedCli = providers.find(
        (p) =>
          p.enabled &&
          resolveProviderCapabilities(p).isCli &&
          (p.ready === true || p.hasCredentials === true),
      );
      const anyCli = providers.find((p) => p.enabled && resolveProviderCapabilities(p).isCli);

      if (!active && (connectedCli || anyCli)) {
        const cliLabel = (connectedCli ?? anyCli)?.label ?? 'Claude Code (CLI / Login)';
        this.cliProviderNotice.set(
          `${cliLabel} uses a CLI transport. Select an external ACP agent (Claude Code, Gemini CLI, Codex, etc.) in the Agent selector above, or configure an HTTP API provider / Local Ollama for the built-in loop.`,
        );
      } else if (connectedCli && !cloudReady) {
        this.cliProviderNotice.set(
          `${connectedCli.label} runs via ACP — choose it in the Agent selector above, or use ${active?.label ?? 'an HTTP provider'} for the built-in loop.`,
        );
      } else {
        this.cliProviderNotice.set(null);
      }

      this.needsProviderSetup.set(active === null);
      if (active) {
        this.activeProviderId.set(active.id);
        this.activeModel.set(active.model);
        const entry = findCatalogModel(active.kind, active.model);
        this.tokenBudget.update((b) => ({
          ...b,
          modelName: active.model,
          maxTokens: entry?.contextWindow ?? b.maxTokens,
        }));
        void this.discoverModelsForProvider(active.id, false);
      } else {
        this.activeProviderId.set(null);
        this.activeModel.set(null);
        this.tokenBudget.update((b) => ({ ...b, modelName: 'Setup required' }));
      }
    } catch {
      this.needsProviderSetup.set(true);
    }
  }

  selectProvider(providerId: string): boolean {
    const target = this.providers().find((p) => p.id === providerId);
    if (!target) {
      return false;
    }
    if (!resolveProviderCapabilities(target).supportsAgentLoop) {
      const msg = `Provider '${target.label}' is a CLI provider and does not support the built-in Agent Loop. Choose an HTTP API provider (Anthropic, OpenAI, Gemini, or Local Ollama), or pick an external ACP agent in the Agent selector above.`;
      this.cliProviderNotice.set(msg);
      this.errorMessage.set(msg);
      this.statusMessage.set(msg);
      return false;
    }
    this.errorMessage.set(null);
    this.activeProviderId.set(target.id);
    this.activeModel.set(target.model);
    const entry = findCatalogModel(target.kind, target.model);
    this.tokenBudget.update((b) => ({
      ...b,
      modelName: target.model,
      maxTokens: entry?.contextWindow ?? b.maxTokens,
    }));
    if (!this.discoveredModelsByProvider()[target.id]) {
      void this.discoverModelsForProvider(target.id, false);
    }
    return true;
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

  async discoverModelsForProvider(
    providerId: string,
    forceRefresh = false,
  ): Promise<DiscoveredModelsResult | null> {
    if (!this.backend?.discoverModels || !providerId.trim()) {
      return null;
    }
    try {
      const result = await this.backend.discoverModels(providerId, forceRefresh);
      if (result && Array.isArray(result.models) && result.models.length > 0) {
        this.discoveredModelsByProvider.update((prev) => ({
          ...prev,
          [providerId]: result,
        }));
        return result;
      }
      return null;
    } catch {
      return null;
    }
  }

  // --- Agent Loop Actions ---
  setApprovalPolicy(policy: AgentApprovalPolicyInput): void {
    const normalized = normalizeApprovalPolicy(policy);
    this.approvalPolicy.set(normalized);
    if (!this.sandboxStatus().available && normalized === 'auto') {
      this.statusMessage.set(
        `OS sandbox unavailable (${this.sandboxStatus().label}): "${this.formatPolicyLabel(normalized)}" is automatically downgraded to "Ask Before Every Edit & Command".`,
      );
      return;
    }
    if (!this.sandboxStatus().available && normalized === 'allowlist') {
      this.statusMessage.set(
        `OS sandbox unavailable (${this.sandboxStatus().label}): shell commands will still prompt for explicit approval ("ask").`,
      );
      return;
    }
    this.statusMessage.set(`Approval policy updated to "${this.formatPolicyLabel(normalized)}".`);
  }

  setWorkspaceTrusted(trusted: boolean): void {
    this.workspaceTrusted.set(trusted);
    if (!trusted) {
      this.toolTrace.update((list) =>
        list.map((item) =>
          item.status === 'pending' && (item.risk === 'command' || item.risk === 'destructive')
            ? {
                ...item,
                status: 'blocked',
                outputPreview: 'Blocked by Restricted Mode (Workspace Trust disabled).',
              }
            : item,
        ),
      );
      if (this.runStatus() === 'awaitingApproval' || this.runStatus() === 'running') {
        this.runStatus.set('blocked');
      }
      this.statusMessage.set(
        'Restricted Mode active: shell commands and MCP execution are disabled.',
      );
    } else {
      this.statusMessage.set('Workspace trusted: supervised agent commands enabled.');
      if (this.workspaceRoot().trim()) {
        void this.refreshSessions();
      }
    }
  }

  runGoal(goal: string): void {
    const trimmed = goal.trim();
    if (!trimmed) {
      return;
    }

    // Strict worktree confinement: when a managed session from the Agent Sessions Center is open,
    // follow-up prompts MUST route via `agent_session_send_prompt` inside that session's worktree
    // and NEVER against the main workspace root.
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
        void this.runAcpGoal(trimmed);
      } else {
        void this.runGoalLive(trimmed);
      }
      return;
    }

    const checkpoint = this.createCheckpoint(
      `Before Agent Run: ${trimmed.slice(0, 44)}`,
      this.changeSetFiles().length + 1,
      trimmed,
    );

    const policy = this.effectiveApprovalPolicy();
    const sandboxAvailable = this.sandboxStatus().available;
    const trusted = this.workspaceTrusted();
    const ts = nowTimestamp();
    const editNeedsApproval = policy === 'ask';
    const commandBlocked = !trusted;
    // Non-negotiable: shell commands NEVER auto-approve without an active OS sandbox.
    const commandNeedsApproval = !sandboxAvailable || policy !== 'auto';

    this.activeGoal.set(trimmed);

    const steps: AgentStepItem[] = [
      {
        id: this.nextId('step'),
        index: 1,
        title: 'Retrieve relevant files & symbol graph',
        detail: `Querying dc-index FTS5 and Tree-sitter symbols for "${trimmed}".`,
        status: 'completed',
        toolName: 'search_workspace',
        durationMs: 118,
      },
      {
        id: this.nextId('step'),
        index: 2,
        title: 'Propose multi-file edit patch',
        detail: `Staged edits against Local History checkpoint ${checkpoint.id}.`,
        status: editNeedsApproval ? 'running' : 'completed',
        toolName: 'propose_edit',
        durationMs: editNeedsApproval ? undefined : 265,
      },
      {
        id: this.nextId('step'),
        index: 3,
        title: 'Run targeted verification tests',
        detail: commandBlocked
          ? 'Blocked: Workspace is in Restricted Mode.'
          : 'Execute Vitest & cargo test verification command.',
        status: commandBlocked
          ? 'failed'
          : editNeedsApproval
            ? 'pending'
            : commandNeedsApproval
              ? 'running'
              : 'completed',
        toolName: 'run_tests',
        durationMs:
          !commandBlocked && !editNeedsApproval && !commandNeedsApproval ? 412 : undefined,
      },
    ];

    const traces: AgentToolTraceItem[] = [
      {
        id: this.nextId('trace'),
        toolName: 'search_workspace',
        summary: `Indexed symbols matching "${trimmed.slice(0, 38)}"`,
        argumentsPreview: JSON.stringify({ query: trimmed, respectDcAiIgnore: true }),
        risk: 'readOnly',
        status: 'completed',
        timestamp: ts,
        outputPreview: 'Matched 5 files (0 ignored files accessed)',
        requiresApproval: false,
      },
      {
        id: this.nextId('trace'),
        toolName: 'propose_edit',
        summary: `Queue atomic diff for "${trimmed.slice(0, 36)}"`,
        argumentsPreview: JSON.stringify({ checkpointId: checkpoint.id, files: 1 }),
        risk: 'modifiesFiles',
        status: editNeedsApproval ? 'pending' : 'approved',
        timestamp: ts,
        outputPreview: editNeedsApproval ? undefined : 'Queued in AI Diff Review tab',
        requiresApproval: editNeedsApproval,
      },
      {
        id: this.nextId('trace'),
        toolName: 'run_tests',
        summary: 'Run workspace checks (pnpm test)',
        argumentsPreview: '{ command: "pnpm", args: ["test"] }',
        risk: 'command',
        status: commandBlocked
          ? 'blocked'
          : editNeedsApproval
            ? 'pending'
            : commandNeedsApproval
              ? 'pending'
              : 'completed',
        timestamp: ts,
        outputPreview: commandBlocked
          ? 'Denied by Workspace Trust (Restricted Mode).'
          : !editNeedsApproval && !commandNeedsApproval
            ? 'All checks passed (0 failed).'
            : undefined,
        requiresApproval: commandNeedsApproval,
      },
    ];

    this.planSteps.set(steps);
    this.toolTrace.set(traces);

    const addedFile: AiChangeSetFile = {
      id: this.nextId('chg'),
      filePath: '/workspace/packages/ide-workbench/src/ai-agent/agent-task-plan.ts',
      relPath: 'packages/ide-workbench/src/ai-agent/agent-task-plan.ts',
      language: 'typescript',
      linesAdded: 14,
      linesRemoved: 2,
      status: 'pending',
      summary: `Agent patch for: ${trimmed}`,
      originalContent: 'export const AGENT_PLAN_READY = false;\n',
      proposedContent: `export const AGENT_PLAN_READY = true;\nexport const LAST_AGENT_GOAL = ${JSON.stringify(trimmed)};\n`,
      hunks: [
        {
          id: this.nextId('hunk'),
          header: '@@ -1,1 +1,2 @@ AGENT_PLAN_READY',
          oldStart: 1,
          newStart: 1,
          linesAdded: 14,
          linesRemoved: 2,
          status: 'pending',
        },
      ],
    };

    this.changeSetFiles.update((prev) => [addedFile, ...prev]);
    this.consumeTokens(3_250);

    if (commandBlocked) {
      this.runStatus.set('blocked');
      this.statusMessage.set(
        `Checkpoint ${checkpoint.id} saved. Command execution blocked in Restricted Mode.`,
      );
    } else if (traces.some((item) => item.status === 'pending')) {
      this.runStatus.set('awaitingApproval');
      this.statusMessage.set(`Checkpoint ${checkpoint.id} saved. Awaiting tool approval.`);
    } else {
      this.runStatus.set('completed');
      this.statusMessage.set(`Agent run completed cleanly (checkpoint ${checkpoint.id}).`);
    }
  }

  approvePendingTool(): boolean {
    const pending = this.pendingApproval();
    if (!pending) {
      return false;
    }

    if (this.backend && this.activeSessionId) {
      if (
        !this.workspaceTrusted() &&
        (pending.risk === 'command' || pending.risk === 'destructive')
      ) {
        this.runStatus.set('blocked');
        this.statusMessage.set('Cannot approve command tool while Workspace Trust is disabled.');
        return false;
      }
      const sid = this.activeSessionId;
      this.toolTrace.update((list) =>
        list.map((item) => (item.id === pending.id ? { ...item, status: 'approved' } : item)),
      );
      this.runStatus.set('running');
      this.statusMessage.set(`Approved ${pending.toolName}; resuming live agent...`);
      void this.backend.respondApproval(sid, pending.id, true);
      return true;
    }

    if (
      !this.workspaceTrusted() &&
      (pending.risk === 'command' || pending.risk === 'destructive')
    ) {
      this.toolTrace.update((list) =>
        list.map((item) =>
          item.id === pending.id
            ? {
                ...item,
                status: 'blocked',
                outputPreview: 'Blocked: trust workspace before executing commands.',
              }
            : item,
        ),
      );
      this.runStatus.set('blocked');
      this.statusMessage.set('Cannot approve command tool while Workspace Trust is disabled.');
      return false;
    }

    this.toolTrace.update((list) =>
      list.map((item) =>
        item.id === pending.id
          ? {
              ...item,
              status: 'completed',
              outputPreview:
                item.risk === 'command'
                  ? 'Command completed with exit code 0 (412 ms).'
                  : 'Edit proposal approved and staged in AI Diff Review.',
            }
          : item,
      ),
    );

    const hasMorePending = this.pendingApproval() !== null;
    this.planSteps.update((steps) =>
      steps.map((step) => {
        if (step.toolName === pending.toolName && step.status !== 'completed') {
          return { ...step, status: 'completed', durationMs: step.durationMs ?? 290 };
        }
        if (hasMorePending && step.status === 'pending') {
          return { ...step, status: 'running' };
        }
        return step;
      }),
    );

    if (hasMorePending) {
      this.runStatus.set('awaitingApproval');
      this.statusMessage.set(`Approved ${pending.toolName}. Next tool awaiting approval.`);
    } else {
      this.runStatus.set('completed');
      this.statusMessage.set(`Approved ${pending.toolName}. Agent run completed.`);
    }
    return true;
  }

  rejectPendingTool(reason = 'Rejected by user'): boolean {
    const pending = this.pendingApproval();
    if (!pending) {
      return false;
    }

    if (this.backend && this.activeSessionId) {
      const sid = this.activeSessionId;
      this.toolTrace.update((list) =>
        list.map((item) =>
          item.id === pending.id ? { ...item, status: 'rejected', outputPreview: reason } : item,
        ),
      );
      this.runStatus.set('running');
      this.statusMessage.set(`Rejected tool "${pending.toolName}".`);
      void this.backend.respondApproval(sid, pending.id, false);
      return true;
    }

    this.toolTrace.update((list) =>
      list.map((item) =>
        item.id === pending.id ? { ...item, status: 'rejected', outputPreview: reason } : item,
      ),
    );
    this.planSteps.update((steps) =>
      steps.map((step) =>
        step.toolName === pending.toolName || step.status === 'running'
          ? { ...step, status: 'skipped' }
          : step,
      ),
    );
    this.runStatus.set('paused');
    this.statusMessage.set(`Rejected tool "${pending.toolName}". Agent paused.`);
    return true;
  }

  cancelRun(): void {
    if (this.isAcpAgentSelected() && this.activeAcpSessionId && this.backend?.cancelAcpPrompt) {
      const sid = this.activeAcpSessionId;
      this.pendingAcpPermission.set(null);
      void this.backend.cancelAcpPrompt(sid);
    } else if (this.backend && this.activeSessionId) {
      const sid = this.activeSessionId;
      void this.backend.cancelAgent(sid);
    }
    this.toolTrace.update((list) =>
      list.map((item) =>
        item.status === 'pending'
          ? { ...item, status: 'rejected', outputPreview: 'Cancelled by user.' }
          : item,
      ),
    );
    this.planSteps.update((steps) =>
      steps.map((step) =>
        step.status === 'running' || step.status === 'pending'
          ? { ...step, status: 'skipped' }
          : step,
      ),
    );
    this.runStatus.set('cancelled');
    this.statusMessage.set('Agent execution cancelled.');
  }

  // --- Multi-File AI Change Set & Checkpoints ---
  acceptFile(fileId: string): void {
    this.updateFileStatus(fileId, 'accepted');
    this.statusMessage.set('Accepted file change set into workspace.');
  }

  rejectFile(fileId: string): void {
    const target = this.changeSetFiles().find((f) => f.id === fileId);
    this.updateFileStatus(fileId, 'rejected');
    if (target?.preAppliedOnDisk && this.backend) {
      this.statusMessage.set(`Reverting ACP edit on ${target.relPath}...`);
      void this.applyAcceptedChanges();
      return;
    }
    this.statusMessage.set('Rejected proposed file edits.');
  }

  acceptHunk(fileId: string, hunkId: string): void {
    this.updateHunkStatus(fileId, hunkId, 'accepted');
  }

  rejectHunk(fileId: string, hunkId: string): void {
    this.updateHunkStatus(fileId, hunkId, 'rejected');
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

  async applyAcceptedChanges(): Promise<boolean> {
    if (!this.backend) {
      this.keepAll();
      return true;
    }
    const ws = this.workspaceRoot().trim();
    if (!ws || !this.lastBackendChangeSet) {
      this.statusMessage.set('No staged multi-file change set to apply.');
      return false;
    }
    const uiFiles = this.changeSetFiles();
    const updatedChangeSet: BackendAiChangeSet = {
      ...this.lastBackendChangeSet,
      files: this.lastBackendChangeSet.files.map((orig) => {
        const match = uiFiles.find((f) => f.relPath === orig.filePath);
        if (!match) {
          return orig;
        }
        return {
          ...orig,
          status: match.status,
          hunks: orig.hunks.map((h) => {
            const mh = match.hunks.find((uh) => uh.id === h.id);
            return mh ? { ...h, status: mh.status } : h;
          }),
        };
      }),
    };

    try {
      this.errorMessage.set(null);
      const currentSid = this.activePersistedSessionId();
      const latestEntryId =
        this.transcript().length > 0 ? this.transcript()[this.transcript().length - 1]?.id : null;
      const cp = await this.backend.applyChangeSet(
        ws,
        updatedChangeSet,
        null,
        currentSid,
        latestEntryId ?? null,
      );
      const uiCp: AiCheckpointItem = {
        id: cp.id,
        label: cp.label,
        createdAt: nowTimestamp(),
        filesAffected: cp.files.length,
        goalSummary: updatedChangeSet.title,
        restored: false,
        sessionId: cp.sessionId ?? currentSid,
        messageId: cp.messageId ?? latestEntryId ?? null,
      };
      this.checkpoints.update((list) => [uiCp, ...list]);
      if (latestEntryId) {
        this.transcript.update((entries) =>
          entries.map((e) => (e.id === latestEntryId ? { ...e, checkpointId: cp.id } : e)),
        );
      }
      this.statusMessage.set(
        `Applied accepted edits atomically to ${cp.files.length} file(s) (checkpoint ${cp.id}).`,
      );
      if (cp.files.length > 0) {
        this.diskFilesModified.set(
          cp.files.map((f) => ({
            filePath: this.resolveWorkspaceFilePath(ws, f.relativePath),
            relPath: f.relativePath,
          })),
        );
      }
      void this.refreshSessions();
      return true;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.errorMessage.set(msg);
      this.statusMessage.set(`Apply failed: ${msg}`);
      return false;
    }
  }

  async rollbackToCheckpoint(checkpointId: string): Promise<boolean> {
    if (!this.backend) {
      return this.restoreCheckpoint(checkpointId);
    }
    const ws = this.workspaceRoot().trim();
    if (!ws) {
      return false;
    }
    if (this.backend.rollbackToCheckpoint) {
      try {
        this.errorMessage.set(null);
        const res = await this.backend.rollbackToCheckpoint(
          ws,
          checkpointId,
          this.activePersistedSessionId(),
        );
        if (res.session) {
          this.hydratePersistedSession(res.session, ws);
        }
        this.checkpoints.update((list) =>
          list.map((cp) => (cp.id === checkpointId ? { ...cp, restored: true } : cp)),
        );
        this.statusMessage.set(
          `Rolled back to checkpoint ${checkpointId} (${res.restoredFiles} file(s) restored on disk).`,
        );
        const restoredFiles = this.changeSetFiles().map((f) => ({
          filePath: f.filePath,
          relPath: f.relPath,
        }));
        if (restoredFiles.length > 0) {
          this.diskFilesModified.set(restoredFiles);
        }
        void this.refreshSessions();
        return true;
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        this.errorMessage.set(msg);
        return false;
      }
    }
    return this.restoreCheckpoint(checkpointId);
  }

  restoreCheckpoint(checkpointId: string): boolean {
    const exists = this.checkpoints().some((cp) => cp.id === checkpointId);
    if (!exists) {
      return false;
    }
    if (this.backend) {
      const ws = this.workspaceRoot().trim();
      if (!ws) {
        return false;
      }
      void this.backend
        .restoreCheckpoint(ws, checkpointId)
        .then((count) => {
          this.checkpoints.update((list) =>
            list.map((cp) => (cp.id === checkpointId ? { ...cp, restored: true } : cp)),
          );
          this.statusMessage.set(
            `Restored Local History checkpoint ${checkpointId} (${count} file(s) restored on disk).`,
          );
        })
        .catch((err: unknown) => {
          const msg = err instanceof Error ? err.message : String(err);
          this.errorMessage.set(msg);
        });
      return true;
    }
    this.checkpoints.update((list) =>
      list.map((cp) => (cp.id === checkpointId ? { ...cp, restored: true } : cp)),
    );
    this.changeSetFiles.update((files) =>
      files.map((file) => ({
        ...file,
        status: 'pending',
        hunks: file.hunks.map((hunk) => ({ ...hunk, status: 'pending' })),
      })),
    );
    this.statusMessage.set(
      `Restored Local History checkpoint ${checkpointId}. All file changes reset.`,
    );
    return true;
  }

  // --- AI Code Review ---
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
      void this.runReviewLive(activeScope);
      return this.reviewFindings();
    }

    const scopedFinding: AiReviewFindingItem = {
      id: this.nextId('rev'),
      filePath: '/workspace/crates/dc-git/src/status.rs',
      relPath: 'crates/dc-git/src/status.rs',
      line: 132,
      category: 'maintainability',
      severity: 'medium',
      title: `Review (${activeScope}): avoid blocking git status on UI IPC thread`,
      description:
        'Ensure repository status scan always runs inside tokio::task::spawn_blocking for large monorepos.',
      suggestedFix: 'Wrap status_summary(&repo_root) in tokio::task::spawn_blocking.',
      status: 'open',
    };

    this.reviewFindings.update((prev) => [
      scopedFinding,
      ...prev.filter((item) => item.status !== 'dismissed'),
    ]);
    this.consumeTokens(2_100);
    this.statusMessage.set(`AI Code Review completed on scope "${activeScope}".`);
    return this.reviewFindings();
  }

  applySuggestedFix(findingId: string): boolean {
    const finding = this.reviewFindings().find((item) => item.id === findingId);
    if (!finding || finding.status === 'applied') {
      return false;
    }
    this.reviewFindings.update((list) =>
      list.map((item) => (item.id === findingId ? { ...item, status: 'applied' } : item)),
    );
    const fixFile: AiChangeSetFile = {
      id: this.nextId('chg'),
      filePath: finding.filePath,
      relPath: finding.relPath,
      language: finding.relPath.endsWith('.rs') ? 'rust' : 'typescript',
      linesAdded: 6,
      linesRemoved: 2,
      status: 'pending',
      summary: `AI Review Fix: ${finding.title}`,
      originalContent: `// Line ${finding.line}: original implementation\n`,
      proposedContent: `// Line ${finding.line}: ${finding.suggestedFix}\n`,
      hunks: [
        {
          id: this.nextId('hunk'),
          header: `@@ -${finding.line},2 +${finding.line},6 @@ ${finding.category}`,
          oldStart: finding.line,
          newStart: finding.line,
          linesAdded: 6,
          linesRemoved: 2,
          status: 'pending',
        },
      ],
    };
    this.changeSetFiles.update((files) => [fixFile, ...files]);
    this.statusMessage.set(`Queued suggested fix for "${finding.title}" in Diff Review.`);
    return true;
  }

  dismissFinding(findingId: string): void {
    this.reviewFindings.update((list) =>
      list.map((item) => (item.id === findingId ? { ...item, status: 'dismissed' } : item)),
    );
  }

  // --- Codebase Q&A & .dcaiignore ---
  askCodebase(rawQuestion: string): CodebaseQaEntry | null {
    const trimmed = rawQuestion.trim();
    if (!trimmed) {
      return null;
    }

    if (this.backend) {
      void this.askCodebaseLive(trimmed);
      return null;
    }

    const matches = trimmed.match(SECRET_PATTERN);
    const redactions = matches ? matches.length : 0;
    const sanitizedQuestion = trimmed.replace(SECRET_PATTERN, '[REDACTED_SECRET]');
    const lower = sanitizedQuestion.toLowerCase();

    const citations = this.retrieveCitationsForQuestion(lower);
    const answer = this.buildAnswerForQuestion(lower, citations, redactions);

    const entry: CodebaseQaEntry = {
      id: this.nextId('qa'),
      question: sanitizedQuestion,
      answer,
      askedAt: nowTimestamp(),
      retrievalSources: ['FTS5', 'Tree-sitter Symbols', 'Import Graph'],
      citations,
      secretRedactionsCount: redactions,
    };

    this.qaHistory.update((list) => [entry, ...list]);
    this.consumeTokens(1_850, redactions);
    this.statusMessage.set(
      redactions > 0
        ? `Redacted ${redactions} secret pattern(s) before Codebase Q&A retrieval.`
        : `Codebase Q&A returned ${citations.length} verified citation(s).`,
    );
    return entry;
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

  private updateFileStatus(fileId: string, status: AiChangeSetStatus): void {
    this.changeSetFiles.update((files) =>
      files.map((file) =>
        file.id === fileId
          ? {
              ...file,
              status,
              hunks: file.hunks.map((hunk) => ({
                ...hunk,
                status: status === 'accepted' ? 'accepted' : 'rejected',
              })),
            }
          : file,
      ),
    );
  }

  private updateHunkStatus(fileId: string, hunkId: string, status: 'accepted' | 'rejected'): void {
    this.changeSetFiles.update((files) =>
      files.map((file) => {
        if (file.id !== fileId) {
          return file;
        }
        const nextHunks = file.hunks.map((hunk) =>
          hunk.id === hunkId ? { ...hunk, status } : hunk,
        );
        const allAccepted = nextHunks.every((hunk) => hunk.status === 'accepted');
        const allRejected = nextHunks.every((hunk) => hunk.status === 'rejected');
        const nextStatus: AiChangeSetStatus = allAccepted
          ? 'accepted'
          : allRejected
            ? 'rejected'
            : 'edited';
        return { ...file, status: nextStatus, hunks: nextHunks };
      }),
    );
  }

  private retrieveCitationsForQuestion(lower: string): readonly CodebaseQaCitation[] {
    if (lower.includes('theme') || lower.includes('token') || lower.includes('color')) {
      return [
        {
          id: this.nextId('cit'),
          filePath: '/workspace/packages/ui-kit/src/theme.service.ts',
          relPath: 'packages/ui-kit/src/theme.service.ts',
          line: 120,
          symbol: 'ThemeService',
          excerpt: 'Syncs data-dc-theme, data-ed-scheme, and OS color-scheme attributes.',
        },
        {
          id: this.nextId('cit'),
          filePath: '/workspace/packages/ui-kit/styles/themes.css',
          relPath: 'packages/ui-kit/styles/themes.css',
          line: 24,
          symbol: ':root design tokens',
          excerpt: 'Defines --dc-*, --ed-*, and --syn-* CSS custom properties across 24 themes.',
        },
      ];
    }

    if (lower.includes('debug') || lower.includes('breakpoint') || lower.includes('dap')) {
      return [
        {
          id: this.nextId('cit'),
          filePath: '/workspace/packages/ide-workbench/src/debug/debug.service.ts',
          relPath: 'packages/ide-workbench/src/debug/debug.service.ts',
          line: 92,
          symbol: 'DebugService',
          excerpt: 'Coordinates DAP sessions, breakpoints, scopes, and inline variable overlays.',
        },
      ];
    }

    return [
      {
        id: this.nextId('cit'),
        filePath: '/workspace/crates/dc-ai/src/lib.rs',
        relPath: 'crates/dc-ai/src/lib.rs',
        line: 48,
        symbol: 'dc_ai::AgentCoordinator',
        excerpt: 'Runs provider-agnostic tool calling with approval gates and checkpoints.',
      },
      {
        id: this.nextId('cit'),
        filePath: '/workspace/packages/ide-workbench/src/ai-agent/ai-agent.service.ts',
        relPath: 'packages/ide-workbench/src/ai-agent/ai-agent.service.ts',
        line: 280,
        symbol: 'AiAgentService.runGoal',
        excerpt: 'Synchronizes plan steps, multi-file diffs, review findings, and token budget.',
      },
    ];
  }

  private buildAnswerForQuestion(
    lower: string,
    citations: readonly CodebaseQaCitation[],
    redactions: number,
  ): string {
    const prefix =
      redactions > 0
        ? `Security notice: ${redactions} secret-like token(s) were redacted locally before retrieval. `
        : '';
    if (lower.includes('theme') || lower.includes('token') || lower.includes('color')) {
      return `${prefix}ThemeService manages independent IDE Theme and Editor Color Scheme selection while CSS custom properties (--dc-*, --ed-*, --syn-*) in themes.css style all panels without hardcoded colors.`;
    }
    if (lower.includes('debug') || lower.includes('breakpoint') || lower.includes('dap')) {
      return `${prefix}DebugService drives the DAP lifecycle (launch, attach, breakpoints, stepping) using reactive Angular signals backed by crates/dc-debug.`;
    }
    return `${prefix}Retrieved ${citations.length} matching symbols across crates/ and packages/ while respecting .dcaiignore exclusions. Click any citation below to jump straight to that line in Super-Editor.`;
  }

  private consumeTokens(delta: number, addedRedactions = 0): void {
    this.tokenBudget.update((budget) => ({
      ...budget,
      usedTokens: Math.min(budget.maxTokens, budget.usedTokens + delta),
      redactedSecretsCount: budget.redactedSecretsCount + addedRedactions,
    }));
  }

  private formatPolicyLabel(policy: AgentApprovalPolicy): string {
    switch (policy) {
      case 'ask':
        return 'Ask Before Every Edit & Command';
      case 'allowlist':
        return 'Allowlist Prefixes (Sandboxed)';
      case 'auto':
        return 'Auto Workspace (Sandbox Required)';
    }
  }

  private async runGoalLive(goal: string): Promise<void> {
    if (!this.backend) {
      return;
    }
    const selectedProvider = this.providers().find((p) => p.id === this.activeProviderId());
    if (selectedProvider && !resolveProviderCapabilities(selectedProvider).supportsAgentLoop) {
      const msg = `Provider '${selectedProvider.label}' does not support the built-in Agent Loop. Select an HTTP API provider or pick an external ACP agent in the Agent selector above.`;
      this.errorMessage.set(msg);
      this.cliProviderNotice.set(msg);
      this.statusMessage.set(msg);
      this.runStatus.set('idle');
      return;
    }
    if (this.providers().length > 0 && this.compatibleAgentProviders().length === 0) {
      const msg =
        'No provider compatible with the built-in Agent Loop is enabled. Configure an HTTP API provider (Anthropic, OpenAI, Gemini, or Local Ollama) or pick an external ACP agent in the Agent selector above.';
      this.errorMessage.set(msg);
      this.cliProviderNotice.set(msg);
      this.statusMessage.set(msg);
      this.needsProviderSetup.set(true);
      this.runStatus.set('idle');
      return;
    }

    const ws = this.workspaceRoot().trim() || '.';
    const existingSid = this.activePersistedSessionId();
    const sessionId = existingSid ?? this.nextId('agent-session');
    this.activeSessionId = sessionId;
    this.errorMessage.set(null);
    this.activeGoal.set(goal);
    this.pendingPlanApproval.set(null);
    this.pendingBudgetExceeded.set(null);
    this.streamingAssistantText.set('');
    this.streamingThinkingText.set('');
    this.streamingToolArgsByCallId.set({});
    this.runStatus.set(this.agentMode() === 'plan' ? 'planning' : 'running');
    if (this.agentMode() === 'plan') {
      this.planState.set('planning');
    }
    if (!existingSid) {
      this.planSteps.set([]);
      this.toolTrace.set([]);
    }
    this.statusMessage.set(
      this.agentMode() === 'plan'
        ? 'Starting live AI Agent in Plan Mode (read-only)...'
        : 'Starting live AI Agent session...',
    );

    try {
      const result = await this.backend.runAgent(
        {
          sessionId,
          workspaceRoot: ws,
          goal,
          providerId: this.activeProviderId(),
          model: this.activeModel(),
          approvalPolicy: this.effectiveApprovalPolicy(),
          commandAllowlist: this.commandAllowlist(),
          maxTokens: this.budgetConfig().maxTokens,
          mode: this.agentMode(),
          resumeSessionId: existingSid,
          budget: this.budgetConfig(),
          extraContext: this.agentContextBundle(),
        },
        (ev) => this.handleBackendAgentEvent(ev, ws),
      );

      this.needsProviderSetup.set(false);
      if (result.sessionId) {
        this.activePersistedSessionId.set(result.sessionId);
      }
      if (result.planState) {
        this.planState.set(result.planState);
      }
      if (result.budgetStatus) {
        this.budgetStatus.set(result.budgetStatus);
      }
      if (result.transcript && result.transcript.length > 0) {
        this.transcript.set(result.transcript);
      }
      if (result.checkpoints && result.checkpoints.length > 0) {
        this.checkpoints.set(
          [...result.checkpoints].reverse().map((cp) => ({
            id: cp.id,
            label: cp.label,
            createdAt: new Date(cp.createdAtMs).toTimeString().slice(0, 8),
            filesAffected: cp.files.length,
            goalSummary: goal,
            restored: false,
            sessionId: cp.sessionId ?? result.sessionId ?? null,
            messageId: cp.messageId ?? null,
          })),
        );
      }
      this.streamingAssistantText.set('');
      this.streamingThinkingText.set('');
      this.streamingToolArgsByCallId.set({});
      this.pendingPlanApproval.set(null);
      this.pendingBudgetExceeded.set(null);
      this.tokenBudget.update((b) => ({
        ...b,
        usedTokens:
          result.budgetStatus?.usedTokens ?? result.usage.totalTokens ?? result.budget.usedTokens,
        maxTokens: result.budgetStatus?.maxTokens ?? result.budget.maxTokens,
        redactedSecretsCount: b.redactedSecretsCount + result.budget.redactedSecrets,
      }));
      if (result.changeSet) {
        this.ingestBackendChangeSet(result.changeSet, ws);
      }
      if (result.cancelled) {
        this.runStatus.set('cancelled');
      } else {
        this.runStatus.set('completed');
      }
      this.statusMessage.set(result.assistantSummary);
      void this.refreshSessions();
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.errorMessage.set(msg);
      if (
        msg.toLowerCase().includes('no api key') ||
        msg.toLowerCase().includes('no ai provider') ||
        msg.toLowerCase().includes('permissiondenied')
      ) {
        this.needsProviderSetup.set(true);
      }
      this.pendingPlanApproval.set(null);
      this.pendingBudgetExceeded.set(null);
      this.runStatus.set('idle');
      this.statusMessage.set(msg);
    } finally {
      if (this.activeSessionId === sessionId) {
        this.activeSessionId = null;
      }
    }
  }

  private hydratePersistedSession(session: PersistedAgentSession, workspaceRoot: string): void {
    this.activePersistedSessionId.set(session.id);
    this.activeGoal.set(session.title);
    this.agentMode.set(session.mode);
    this.planState.set(session.planState);
    this.budgetConfig.set(session.budgetConfig);
    this.budgetStatus.set(session.budgetStatus);
    this.transcript.set(session.transcript);
    this.planSteps.set(
      session.plan.map((s, idx) => ({
        id: s.id,
        index: idx + 1,
        title: s.title,
        detail: s.detail ?? '',
        status: mapBackendStepStatus(s.status),
        toolName: s.tool ?? undefined,
      })),
    );
    this.toolTrace.set(
      session.toolCalls.map((call) => ({
        id: call.id,
        toolName: call.tool,
        summary: call.blockedReason ?? `Executed ${call.tool}`,
        argumentsPreview: JSON.stringify(call.arguments),
        approvalPreview: call.approvalPreview ?? null,
        risk: mapToolRisk(call.tool),
        status: call.blockedReason ? 'blocked' : call.approved ? 'completed' : 'rejected',
        timestamp: new Date(session.updatedAtMs).toTimeString().slice(0, 8),
        outputPreview: call.outputPreview ?? undefined,
        requiresApproval: false,
      })),
    );
    this.checkpoints.set(
      [...session.checkpoints].reverse().map((cp) => ({
        id: cp.id,
        label: cp.label,
        createdAt: new Date(cp.createdAtMs).toTimeString().slice(0, 8),
        filesAffected: cp.files.length,
        goalSummary: session.title,
        restored: false,
        sessionId: cp.sessionId ?? session.id,
        messageId: cp.messageId ?? null,
      })),
    );
    if (session.changeSet) {
      this.ingestBackendChangeSet(session.changeSet, workspaceRoot);
    } else {
      this.lastBackendChangeSet = null;
      this.changeSetFiles.set([]);
    }
    this.tokenBudget.update((b) => ({
      ...b,
      usedTokens: session.budgetStatus.usedTokens,
      maxTokens: session.budgetStatus.maxTokens,
    }));
    this.runStatus.set(session.status === 'cancelled' ? 'cancelled' : 'idle');
  }

  private handleBackendAgentEvent(ev: BackendAgentEvent, workspaceRoot: string): void {
    switch (ev.kind) {
      case 'planUpdated':
        this.runStatus.set('running');
        this.planSteps.set(
          ev.steps.map((s, idx) => ({
            id: s.id,
            index: idx + 1,
            title: s.title,
            detail: s.detail ?? '',
            status: mapBackendStepStatus(s.status),
            toolName: s.tool ?? undefined,
          })),
        );
        break;
      case 'planApprovalRequested':
        this.runStatus.set('awaitingPlanApproval');
        this.planState.set('awaitingApproval');
        this.pendingPlanApproval.set({ summary: ev.summary, steps: ev.steps });
        this.planSteps.set(
          ev.steps.map((s, idx) => ({
            id: s.id,
            index: idx + 1,
            title: s.title,
            detail: s.detail ?? '',
            status: mapBackendStepStatus(s.status),
            toolName: s.tool ?? undefined,
          })),
        );
        this.statusMessage.set('Plan ready for review. Approve to unlock execution tools.');
        break;
      case 'planApproved':
        this.pendingPlanApproval.set(null);
        this.planState.set('approved');
        this.agentMode.set('execute');
        this.runStatus.set('running');
        this.planSteps.set(
          ev.steps.map((s, idx) => ({
            id: s.id,
            index: idx + 1,
            title: s.title,
            detail: s.detail ?? '',
            status: mapBackendStepStatus(s.status),
            toolName: s.tool ?? undefined,
          })),
        );
        break;
      case 'stepStatusChanged':
        this.planSteps.update((steps) =>
          steps.map((s) =>
            s.id === ev.stepId
              ? {
                  ...s,
                  status: mapBackendStepStatus(ev.status),
                  detail: ev.detail ?? s.detail,
                }
              : s,
          ),
        );
        break;
      case 'toolCallArgumentsDelta':
        this.streamingToolArgsByCallId.update((prev) => {
          const existing = prev[ev.callId];
          return {
            ...prev,
            [ev.callId]: {
              toolName: ev.toolName || existing?.toolName || 'tool',
              args: (existing?.args ?? '') + ev.argumentsDelta,
            },
          };
        });
        break;
      case 'toolCallStarted':
        this.streamingToolArgsByCallId.update((prev) => {
          const next = { ...prev };
          delete next[ev.call.id];
          return next;
        });
        this.toolTrace.update((list) => {
          if (list.some((t) => t.id === ev.call.id)) {
            return list;
          }
          return [
            ...list,
            {
              id: ev.call.id,
              toolName: ev.call.tool,
              summary: `Running ${ev.call.tool}...`,
              argumentsPreview: JSON.stringify(ev.call.arguments),
              approvalPreview: ev.call.approvalPreview ?? null,
              risk: mapToolRisk(ev.call.tool),
              status: 'approved',
              timestamp: nowTimestamp(),
              requiresApproval: false,
            },
          ];
        });
        break;
      case 'toolCallRequested':
        this.streamingToolArgsByCallId.update((prev) => {
          const next = { ...prev };
          delete next[ev.call.id];
          return next;
        });
        this.runStatus.set('awaitingApproval');
        this.toolTrace.update((list) => [
          ...list,
          {
            id: ev.call.id,
            toolName: ev.call.tool,
            summary: `Approval requested for ${ev.call.tool}`,
            argumentsPreview: JSON.stringify(ev.call.arguments),
            approvalPreview: ev.call.approvalPreview ?? null,
            risk: mapToolRisk(ev.call.tool),
            status: 'pending',
            timestamp: nowTimestamp(),
            requiresApproval: true,
          },
        ]);
        this.statusMessage.set(`Waiting for user approval on tool "${ev.call.tool}".`);
        break;
      case 'toolCallCompleted':
        this.streamingToolArgsByCallId.update((prev) => {
          const next = { ...prev };
          delete next[ev.call.id];
          return next;
        });
        this.toolTrace.update((list) => {
          const exists = list.some((t) => t.id === ev.call.id);
          const item: AgentToolTraceItem = {
            id: ev.call.id,
            toolName: ev.call.tool,
            summary: `Executed ${ev.call.tool}`,
            argumentsPreview: JSON.stringify(ev.call.arguments),
            approvalPreview: ev.call.approvalPreview ?? null,
            risk: mapToolRisk(ev.call.tool),
            status: 'completed',
            timestamp: nowTimestamp(),
            outputPreview: ev.call.outputPreview ?? undefined,
            requiresApproval: false,
          };
          return exists ? list.map((t) => (t.id === ev.call.id ? item : t)) : [...list, item];
        });
        break;
      case 'toolCallBlocked':
        this.streamingToolArgsByCallId.update((prev) => {
          const next = { ...prev };
          delete next[ev.callId];
          return next;
        });
        this.toolTrace.update((list) => [
          ...list,
          {
            id: ev.callId,
            toolName: ev.tool,
            summary: ev.reason,
            argumentsPreview: '{}',
            risk: mapToolRisk(ev.tool),
            status: 'blocked',
            timestamp: nowTimestamp(),
            outputPreview: ev.reason,
            requiresApproval: false,
          },
        ]);
        break;
      case 'changeSetProposed':
        this.ingestBackendChangeSet(ev.changeSet, workspaceRoot);
        break;
      case 'memoryProposed':
        this.pendingMemoryProposals.update((list) => [
          ev.proposal,
          ...list.filter((item) => item.id !== ev.proposal.id),
        ]);
        this.aiAssistant?.proposeProjectMemory(ev.proposal);
        break;
      case 'checkpointCreated':
        this.checkpoints.update((list) => [
          {
            id: ev.checkpoint.id,
            label: ev.checkpoint.label,
            createdAt: nowTimestamp(),
            filesAffected: ev.checkpoint.files.length,
            goalSummary: this.activeGoal(),
            restored: false,
            sessionId: ev.checkpoint.sessionId ?? this.activePersistedSessionId(),
            messageId: ev.checkpoint.messageId ?? null,
          },
          ...list,
        ]);
        break;
      case 'thinkingDelta':
        this.streamingThinkingText.update((prev) => prev + ev.text);
        break;
      case 'messageDelta':
        this.streamingAssistantText.update((prev) => prev + ev.text);
        if (this.statusMessage() !== 'Streaming response...') {
          this.statusMessage.set('Streaming response...');
        }
        break;
      case 'budgetUpdated':
        this.budgetStatus.set(ev.status);
        this.tokenBudget.update((b) => ({
          ...b,
          usedTokens: ev.status.usedTokens,
          maxTokens: ev.status.maxTokens,
        }));
        break;
      case 'budgetExceeded':
        this.budgetStatus.set(ev.status);
        this.pendingBudgetExceeded.set({ reason: ev.reason, status: ev.status });
        this.runStatus.set('budgetPaused');
        this.statusMessage.set(`Budget limit reached: ${ev.reason}`);
        break;
      case 'contextCompacted':
        this.statusMessage.set(
          `Context compacted: summarized ${ev.compactedBlocks} older tool output(s) (~${ev.savedTokens} tokens freed).`,
        );
        break;
      case 'subagentStarted':
        this.statusMessage.set(`Subagent started: ${ev.prompt.slice(0, 80)}`);
        break;
      case 'subagentCompleted':
        this.statusMessage.set(`Subagent completed: ${ev.summary.slice(0, 80)}`);
        break;
      case 'sessionPersisted':
        this.activePersistedSessionId.set(ev.sessionId);
        void this.refreshSessions();
        break;
      case 'completed':
        this.runStatus.set('completed');
        this.statusMessage.set(ev.summary);
        break;
      case 'cancelled':
        this.runStatus.set('cancelled');
        this.statusMessage.set(ev.reason);
        break;
      case 'error':
        this.errorMessage.set(ev.message);
        this.statusMessage.set(ev.message);
        break;
    }
  }

  private resolveWorkspaceFilePath(base: string, filePath: string): string {
    if (/^(?:[a-zA-Z]:[\\/]|\/)/.test(filePath)) {
      return filePath;
    }
    const cleanBase = base.replace(/[\\/]+$/, '');
    const cleanRel = filePath.replace(/^[\\/]+/, '');
    return cleanBase ? `${cleanBase}/${cleanRel}` : cleanRel;
  }

  private ingestBackendChangeSet(cs: BackendAiChangeSet, workspaceRoot: string): void {
    this.lastBackendChangeSet = cs;
    const mapped: AiChangeSetFile[] = cs.files.map((f, idx) => ({
      id: `${cs.id}-f-${idx}`,
      filePath: this.resolveWorkspaceFilePath(workspaceRoot, f.filePath),
      relPath: f.filePath,
      language: guessLanguage(f.filePath),
      linesAdded: f.addedLines,
      linesRemoved: f.removedLines,
      status: f.status,
      summary: cs.title,
      originalContent: f.originalContent,
      proposedContent: f.proposedContent,
      hunks: f.hunks.map((h) => ({
        id: h.id,
        header: `@@ -${h.oldStart},${h.oldLines} +${h.newStart},${h.newLines} @@`,
        oldStart: h.oldStart,
        newStart: h.newStart,
        linesAdded: h.newLines,
        linesRemoved: h.oldLines,
        status:
          h.status === 'accepted' ? 'accepted' : h.status === 'rejected' ? 'rejected' : 'pending',
      })),
    }));
    this.changeSetFiles.set(mapped);
  }

  private async runReviewLive(scope: AiReviewScope): Promise<void> {
    if (!this.backend) {
      return;
    }
    this.errorMessage.set(null);
    this.statusMessage.set(`Running live AI Code Review on scope "${scope}"...`);
    try {
      const findings = await this.backend.runCodeReview({
        workspaceRoot: this.workspaceRoot().trim() || '.',
        scope,
        providerId: this.activeProviderId(),
        model: this.activeModel(),
      });
      this.needsProviderSetup.set(false);
      this.reviewFindings.set(findings);
      this.statusMessage.set(
        findings.length === 0
          ? `AI Code Review finished on "${scope}" with 0 findings (or no uncommitted diff).`
          : `AI Code Review found ${findings.length} finding(s) on "${scope}".`,
      );
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.errorMessage.set(msg);
      if (
        msg.toLowerCase().includes('no api key') ||
        msg.toLowerCase().includes('no ai provider')
      ) {
        this.needsProviderSetup.set(true);
      }
      this.statusMessage.set(msg);
    }
  }

  private async askCodebaseLive(question: string): Promise<void> {
    if (!this.backend) {
      return;
    }
    this.errorMessage.set(null);
    this.statusMessage.set('Searching dc-index FTS5 & symbols and querying LLM...');
    const ws = this.workspaceRoot().trim() || '.';
    try {
      const res = await this.backend.askCodebase({
        workspaceRoot: ws,
        question,
        maxTokens: this.tokenBudget().maxTokens,
        providerId: this.activeProviderId(),
        model: this.activeModel(),
      });
      this.needsProviderSetup.set(false);
      const entry: CodebaseQaEntry = {
        id: this.nextId('qa'),
        question: res.question,
        answer: res.answer,
        askedAt: nowTimestamp(),
        retrievalSources: ['dc-index FTS5', 'Symbol Index'],
        citations: res.citations.map((c, idx) => ({
          id: this.nextId(`cit-${idx}`),
          filePath: this.resolveWorkspaceFilePath(ws, c.filePath),
          relPath: c.filePath,
          line: c.line,
          excerpt: c.snippet,
        })),
        secretRedactionsCount: res.budget.redactedSecrets,
      };
      this.qaHistory.update((list) => [entry, ...list]);
      this.tokenBudget.update((b) => ({
        ...b,
        usedTokens: res.budget.usedTokens,
        redactedSecretsCount: b.redactedSecretsCount + res.budget.redactedSecrets,
      }));
      this.statusMessage.set(
        `Codebase Q&A answered with ${entry.citations.length} verified citation(s).`,
      );
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.errorMessage.set(msg);
      if (
        msg.toLowerCase().includes('no api key') ||
        msg.toLowerCase().includes('no ai provider')
      ) {
        this.needsProviderSetup.set(true);
      }
      this.statusMessage.set(msg);
    }
  }

  // --- External ACP Agent Methods (Prompt 013) ---

  async refreshAcpAgents(): Promise<readonly AcpAgentDescriptor[]> {
    if (!this.backend?.listAcpAgents) {
      return this.acpAgents();
    }
    try {
      const ws = this.workspaceRoot().trim() || null;
      const list = await this.backend.listAcpAgents(ws);
      if (Array.isArray(list)) {
        this.acpAgents.set(list);
      }
      return this.acpAgents();
    } catch {
      return this.acpAgents();
    }
  }

  async loadAcpRegistrySettings(): Promise<AcpRegistrySettings> {
    if (!this.backend?.loadAcpRegistrySettings) {
      return this.acpRegistrySettings();
    }
    try {
      const settings = await this.backend.loadAcpRegistrySettings();
      if (settings && typeof settings === 'object' && 'registryUrl' in settings) {
        this.acpRegistrySettings.set(settings);
      }
      return this.acpRegistrySettings();
    } catch {
      return this.acpRegistrySettings();
    }
  }

  async saveAcpRegistrySettings(settings: AcpRegistrySettings): Promise<boolean> {
    if (!this.backend?.saveAcpRegistrySettings) {
      this.acpRegistrySettings.set(settings);
      return true;
    }
    try {
      this.errorMessage.set(null);
      const saved = await this.backend.saveAcpRegistrySettings(settings);
      this.acpRegistrySettings.set(saved);
      await this.refreshAcpAgents();
      this.statusMessage.set('Saved ACP registry settings.');
      return true;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.errorMessage.set(msg);
      this.statusMessage.set(msg);
      return false;
    }
  }

  async addCustomAcpAgent(
    name: string,
    command: string,
    args: readonly string[],
    description?: string,
  ): Promise<boolean> {
    const cleanName = name.trim();
    const cleanCmd = command.trim();
    if (!cleanName || !cleanCmd) {
      return false;
    }
    const prev = this.acpRegistrySettings();
    const next: AcpRegistrySettings = {
      ...prev,
      agentServers: {
        ...prev.agentServers,
        [cleanName]: {
          command: cleanCmd,
          args,
          env: {},
          description: description?.trim() || null,
        },
      },
    };
    return this.saveAcpRegistrySettings(next);
  }

  async removeCustomAcpAgent(name: string): Promise<boolean> {
    const prev = this.acpRegistrySettings();
    const updatedServers: Record<string, (typeof prev.agentServers)[string]> = {};
    for (const [k, v] of Object.entries(prev.agentServers)) {
      if (k !== name) {
        updatedServers[k] = v;
      }
    }
    return this.saveAcpRegistrySettings({
      ...prev,
      agentServers: updatedServers,
    });
  }

  async adoptRemoteAcpAgent(desc: AcpAgentDescriptor): Promise<boolean> {
    const ok = await this.addCustomAcpAgent(desc.name, desc.command, desc.args, desc.description);
    if (ok) {
      this.statusMessage.set(`Added "${desc.name}" from ACP Registry to your user acp.json.`);
    }
    return ok;
  }

  async fetchAcpPublicRegistry(customUrl?: string | null): Promise<readonly AcpAgentDescriptor[]> {
    if (!this.backend?.fetchAcpPublicRegistry) {
      return [];
    }
    try {
      this.errorMessage.set(null);
      const ws = this.workspaceRoot().trim() || null;
      const list = await this.backend.fetchAcpPublicRegistry(customUrl ?? null, ws);
      const safeList = Array.isArray(list) ? list : [];
      this.acpRemoteAgents.set(safeList);
      this.statusMessage.set(`Loaded ${safeList.length} agent(s) from ACP registry.`);
      return safeList;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.errorMessage.set(msg);
      this.statusMessage.set(msg);
      return [];
    }
  }

  selectAgentBackend(agentId: string): void {
    const trimmed = agentId.trim() || 'builtin';
    if (trimmed === this.selectedAgentBackend()) {
      return;
    }
    if (this.activeAcpSessionId && this.backend?.stopAcpSession) {
      const prev = this.activeAcpSessionId;
      this.activeAcpSessionId = null;
      void this.backend.stopAcpSession(prev);
    }
    this.acpSessionInfo.set(null);
    this.pendingAcpPermission.set(null);
    this.selectedAgentBackend.set(trimmed);
    this.errorMessage.set(null);
    if (trimmed === 'builtin') {
      this.statusMessage.set('Switched to Built-in Agent Loop.');
    } else {
      const desc = this.allAcpAgents().find((a) => a.id === trimmed);
      this.statusMessage.set(
        desc
          ? desc.available
            ? `Selected external ACP agent: ${desc.name}. Send a prompt to connect.`
            : `${desc.name} is not installed. ${desc.installHint}`
          : `Selected external ACP agent: ${trimmed}.`,
      );
    }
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

  async respondAcpPermission(optionId: string | null, cancelled = false): Promise<boolean> {
    const pending = this.pendingAcpPermission();
    if (!pending || !this.backend?.respondAcpPermission) {
      return false;
    }
    const sid = pending.sessionId;
    const reqId = pending.requestId;
    this.pendingAcpPermission.set(null);
    this.runStatus.set(cancelled ? 'cancelled' : 'running');
    this.statusMessage.set(
      cancelled
        ? `Cancelled ACP permission request for "${pending.title}".`
        : `Sent ACP permission choice "${optionId ?? ''}" to agent...`,
    );
    try {
      return await this.backend.respondAcpPermission(sid, reqId, optionId, cancelled);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.errorMessage.set(msg);
      return false;
    }
  }

  async setAcpMode(modeId: string): Promise<boolean> {
    if (!this.backend?.setAcpMode || !this.activeAcpSessionId) {
      return false;
    }
    try {
      const info = await this.backend.setAcpMode(this.activeAcpSessionId, modeId);
      this.acpSessionInfo.set(info);
      this.statusMessage.set(`Switched ACP mode to "${modeId}".`);
      return true;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.errorMessage.set(msg);
      return false;
    }
  }

  async setAcpConfigOption(configId: string, value: string, isBoolean = false): Promise<boolean> {
    if (!this.backend?.setAcpConfigOption || !this.activeAcpSessionId) {
      return false;
    }
    try {
      const options = await this.backend.setAcpConfigOption(
        this.activeAcpSessionId,
        configId,
        value,
        isBoolean,
      );
      this.acpSessionInfo.update((prev) => (prev ? { ...prev, configOptions: options } : prev));
      this.statusMessage.set(`Updated ACP option "${configId}" to "${value}".`);
      return true;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.errorMessage.set(msg);
      return false;
    }
  }

  async stopAcpSession(): Promise<void> {
    if (!this.activeAcpSessionId || !this.backend?.stopAcpSession) {
      return;
    }
    const sid = this.activeAcpSessionId;
    this.activeAcpSessionId = null;
    this.pendingAcpPermission.set(null);
    await this.backend.stopAcpSession(sid);
    this.acpSessionInfo.set(null);
    this.runStatus.set('idle');
    this.statusMessage.set('Stopped ACP agent session.');
  }

  async restartAcpSession(): Promise<boolean> {
    if (!this.activeAcpSessionId || !this.backend?.restartAcpSession) {
      return false;
    }
    const sid = this.activeAcpSessionId;
    const ws = this.workspaceRoot().trim();
    try {
      this.errorMessage.set(null);
      this.pendingAcpPermission.set(null);
      this.statusMessage.set('Restarting ACP agent session...');
      const info = await this.backend.restartAcpSession(sid, (ev) => {
        this.handleAcpEvent(ev, ws);
      });
      this.acpSessionInfo.set(info);
      this.runStatus.set('idle');
      this.statusMessage.set(`Restarted ACP agent: ${info.agentName}.`);
      return true;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.errorMessage.set(msg);
      this.statusMessage.set(msg);
      return false;
    }
  }

  private async runAcpGoal(goal: string): Promise<void> {
    if (!this.backend?.startAcpSession || !this.backend.sendAcpPrompt) {
      this.errorMessage.set('ACP backend is unavailable in this runtime.');
      return;
    }
    const ws = this.workspaceRoot().trim();
    if (!ws) {
      this.errorMessage.set('Open a project folder before running an ACP agent.');
      this.statusMessage.set('Open a project folder first.');
      return;
    }

    const agentId = this.selectedAgentBackend();
    this.errorMessage.set(null);
    this.activeGoal.set(goal);
    this.streamingAssistantText.set('');
    this.streamingThinkingText.set('');
    this.runStatus.set('running');

    // Append user prompt entry to the unified session transcript
    this.transcript.update((entries) => [
      ...entries,
      {
        id: this.nextId('acp-user'),
        kind: 'user',
        timestampMs: Date.now(),
        text: goal,
      },
    ]);

    try {
      // Ensure ACP session is connected & running
      const currentInfo = this.acpSessionInfo();
      const needsStart =
        !this.activeAcpSessionId ||
        !currentInfo ||
        currentInfo.agentId !== agentId ||
        currentInfo.status === 'crashed' ||
        currentInfo.status === 'exited';

      if (needsStart) {
        const sid = `acp-${Date.now()}-${this.seq++}`;
        this.statusMessage.set(`Connecting to ACP agent (${agentId})...`);
        const info = await this.backend.startAcpSession(
          sid,
          {
            agentId,
            workspaceRoot: ws,
            resumeAcpSessionId: null,
            extraEnv: {},
          },
          (ev) => this.handleAcpEvent(ev, ws),
        );
        this.activeAcpSessionId = info.sessionId;
        this.acpSessionInfo.set(info);
        this.tokenBudget.update((b) => ({ ...b, modelName: info.agentName }));
      }

      const sid = this.activeAcpSessionId;
      if (!sid) {
        return;
      }
      const attachments = this.acpAttachments();
      this.statusMessage.set('ACP agent is processing prompt...');
      const result = await this.backend.sendAcpPrompt(sid, goal, attachments);
      this.acpAttachments.set([]);
      this.acpTurnCounter += 1;

      // Flush any remaining streamed thinking/assistant text into transcript
      const thinking = this.streamingThinkingText();
      const assistant = this.streamingAssistantText();
      if (thinking || assistant) {
        this.transcript.update((entries) => {
          const next = [...entries];
          if (thinking) {
            next.push({
              id: this.nextId('acp-think'),
              kind: 'thinking',
              timestampMs: Date.now(),
              text: thinking,
            });
          }
          if (assistant) {
            next.push({
              id: this.nextId('acp-asst'),
              kind: 'assistant',
              timestampMs: Date.now(),
              text: assistant,
            });
          }
          return next;
        });
        this.streamingThinkingText.set('');
        this.streamingAssistantText.set('');
      }

      if (result.stopReason === 'cancelled') {
        this.runStatus.set('cancelled');
        this.statusMessage.set('ACP prompt cancelled.');
      } else {
        this.runStatus.set('completed');
        this.statusMessage.set(`ACP turn completed (${result.stopReason}).`);
      }
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.errorMessage.set(msg);
      this.runStatus.set(msg.toLowerCase().includes('restricted') ? 'blocked' : 'paused');
      this.statusMessage.set(msg);
    }
  }

  private handleAcpEvent(ev: AcpEvent, workspaceRoot: string): void {
    switch (ev.kind) {
      case 'sessionStateChanged':
        this.acpSessionInfo.update((prev) => (prev ? { ...prev, status: ev.status } : prev));
        if (ev.status === 'crashed') {
          this.runStatus.set('paused');
          this.errorMessage.set(ev.detail ?? 'ACP agent crashed unexpectedly.');
          this.statusMessage.set(ev.detail ?? 'ACP agent crashed. Click Restart to reconnect.');
        } else if (ev.status === 'awaitingPermission') {
          this.runStatus.set('awaitingApproval');
        }
        break;
      case 'messageDelta':
        this.streamingAssistantText.update((prev) => prev + ev.text);
        break;
      case 'thoughtDelta':
        this.streamingThinkingText.update((prev) => prev + ev.text);
        break;
      case 'planUpdated':
        this.planSteps.set(
          ev.steps.map((s, idx) => ({
            id: s.id,
            index: idx + 1,
            title: s.content,
            detail: `Priority: ${s.priority}`,
            status:
              s.status === 'completed'
                ? 'completed'
                : s.status === 'in_progress'
                  ? 'running'
                  : 'pending',
          })),
        );
        break;
      case 'toolCall':
      case 'toolCallUpdate': {
        const tc = ev.call;
        const risk: AgentToolRisk =
          tc.kind === 'execute'
            ? 'command'
            : tc.kind === 'delete'
              ? 'destructive'
              : tc.kind === 'edit' || tc.kind === 'move'
                ? 'modifiesFiles'
                : 'readOnly';
        const status: AgentToolTraceItem['status'] =
          tc.status === 'completed'
            ? 'completed'
            : tc.status === 'failed'
              ? 'rejected'
              : tc.status === 'in_progress'
                ? 'approved'
                : 'pending';
        const locSummary =
          tc.locations.length > 0
            ? tc.locations.map((l) => (l.line ? `${l.relPath}:${l.line}` : l.relPath)).join(', ')
            : '';
        const item: AgentToolTraceItem = {
          id: tc.toolCallId,
          toolName: tc.name ?? tc.kind,
          summary: locSummary ? `${tc.title} (${locSummary})` : tc.title,
          argumentsPreview: tc.rawInputPreview ?? (locSummary || tc.title),
          risk,
          status,
          timestamp: nowTimestamp(),
          outputPreview: tc.textPreview ?? tc.rawOutputPreview ?? undefined,
          requiresApproval: status === 'pending',
        };
        this.toolTrace.update((list) => {
          const idx = list.findIndex((existing) => existing.id === item.id);
          if (idx >= 0) {
            const existing = list[idx];
            const mergedOutput = item.outputPreview ?? existing.outputPreview;
            return list.map((x, i) => (i === idx ? { ...item, outputPreview: mergedOutput } : x));
          }
          return [...list, item];
        });
        break;
      }
      case 'terminalOutput':
        if (ev.output.trim().length > 0 || ev.exited) {
          this.toolTrace.update((list) => {
            const termTraceId = `term-${ev.terminalId}`;
            const idx = list.findIndex((t) => t.id === termTraceId);
            const suffix = ev.exited ? `\n[exit ${ev.exitCode ?? 0}]` : '';
            if (idx >= 0) {
              const prev = list[idx];
              const nextOut = `${prev.outputPreview ?? ''}${ev.output}${suffix}`.slice(-4000);
              return list.map((t, i) =>
                i === idx
                  ? {
                      ...t,
                      status: ev.exited ? 'completed' : 'approved',
                      outputPreview: nextOut,
                    }
                  : t,
              );
            }
            return [
              ...list,
              {
                id: termTraceId,
                toolName: 'terminal',
                summary: `ACP Terminal (${ev.terminalId})`,
                argumentsPreview: ev.terminalId,
                risk: 'command',
                status: ev.exited ? 'completed' : 'approved',
                timestamp: nowTimestamp(),
                outputPreview: `${ev.output}${suffix}`.slice(-4000),
                requiresApproval: false,
              },
            ];
          });
        }
        break;
      case 'diffReported':
        this.ingestAcpDiff(ev.diff, workspaceRoot);
        break;
      case 'fileLocationTouched':
        if (this.followAgent()) {
          this.followLocationEvent.set({
            filePath: ev.path,
            line: ev.line ?? 1,
            column: 1,
            label: ev.relPath,
          });
        }
        break;
      case 'permissionRequested':
        this.pendingAcpPermission.set(ev.request);
        this.runStatus.set('awaitingApproval');
        this.statusMessage.set(`ACP Permission required: ${ev.request.title}`);
        break;
      case 'modesUpdated':
        this.acpSessionInfo.update((prev) =>
          prev
            ? { ...prev, modes: ev.modes, currentModeId: ev.currentModeId ?? prev.currentModeId }
            : prev,
        );
        break;
      case 'configOptionsUpdated':
        this.acpSessionInfo.update((prev) =>
          prev ? { ...prev, configOptions: ev.configOptions } : prev,
        );
        break;
      case 'availableCommandsUpdated':
        this.acpSessionInfo.update((prev) =>
          prev ? { ...prev, availableCommands: ev.commands } : prev,
        );
        break;
      case 'usageUpdated': {
        const u = ev.usage;
        this.tokenBudget.update((b) => ({
          ...b,
          usedTokens: u.usedTokens,
          maxTokens: u.contextWindow > 0 ? u.contextWindow : b.maxTokens,
        }));
        const costKnown = typeof u.costAmount === 'number';
        this.budgetStatus.set({
          usedTokens: u.usedTokens,
          maxTokens: u.contextWindow > 0 ? u.contextWindow : 200_000,
          usedCostUsd: u.costAmount ?? 0,
          maxCostUsd: null,
          costKnown,
          elapsedSecs: 0,
          maxDurationSecs: null,
          turns: Math.max(1, this.acpTurnCounter),
          contextTokensEstimate: u.usedTokens,
          contextWindow: u.contextWindow > 0 ? u.contextWindow : 200_000,
          compactionsCount: 0,
          cacheReadTokens: u.cachedReadTokens ?? 0,
          cacheCreationTokens: 0,
          thinkingTokens: u.thoughtTokens ?? 0,
        });
        break;
      }
      case 'error':
        this.errorMessage.set(ev.message);
        this.statusMessage.set(ev.message);
        break;
      case 'turnCompleted':
      case 'stderrLine':
        break;
    }
  }

  private ingestAcpDiff(diff: AcpDiffItem, workspaceRoot: string): void {
    const absPath = this.resolveWorkspaceFilePath(workspaceRoot, diff.path);
    const relPath = diff.relPath || diff.path;
    const preAppliedOnDisk = diff.appliedToDisk === true;
    const existedBefore = diff.existedBefore ?? diff.oldText.length > 0;
    const rawHunks =
      diff.hunks && diff.hunks.length > 0
        ? diff.hunks
        : [
            {
              id: `acp-hunk-${relPath}-1`,
              oldStart: 1,
              oldLines: diff.removedLines,
              newStart: 1,
              newLines: diff.addedLines,
              oldText: diff.oldText,
              newText: diff.newText,
            },
          ];

    const uiHunks: AiChangeSetHunk[] = rawHunks.map((h) => ({
      id: h.id,
      header: `@@ -${h.oldStart},${h.oldLines} +${h.newStart},${h.newLines} @@ ${relPath}`,
      oldStart: h.oldStart,
      newStart: h.newStart,
      linesAdded: h.newLines,
      linesRemoved: h.oldLines,
      status: 'pending',
    }));

    const entry: AiChangeSetFile = {
      id: `acp-diff-${relPath}`,
      filePath: absPath,
      relPath,
      language: guessLanguage(relPath),
      linesAdded: diff.addedLines,
      linesRemoved: diff.removedLines,
      status: 'pending',
      summary: preAppliedOnDisk
        ? `ACP written to disk (${relPath}) - Accept/Reject or Hunk Review`
        : `ACP proposed change (${relPath})`,
      originalContent: diff.oldText,
      proposedContent: diff.newText,
      hunks: uiHunks,
      preAppliedOnDisk,
      existedBefore,
    };

    this.changeSetFiles.update((prev) => {
      const idx = prev.findIndex((f) => f.relPath === relPath);
      if (idx >= 0) {
        return prev.map((f, i) => (i === idx ? entry : f));
      }
      return [entry, ...prev];
    });

    if (preAppliedOnDisk) {
      this.diskFilesModified.set([
        {
          filePath: absPath,
          relPath,
          content: diff.newText,
        },
      ]);
    }

    // Keep `lastBackendChangeSet` synchronized with real granular hunks + pre-write metadata
    // so Accept, Reject, Revert All, Partial Hunk Apply, and Checkpoint Restore all work honestly.
    const backendPatch = {
      filePath: relPath,
      originalContent: diff.oldText,
      proposedContent: diff.newText,
      addedLines: diff.addedLines,
      removedLines: diff.removedLines,
      hunks: rawHunks.map((h) => ({
        id: h.id,
        oldStart: h.oldStart,
        oldLines: h.oldLines,
        newStart: h.newStart,
        newLines: h.newLines,
        oldText: h.oldText,
        newText: h.newText,
        status: 'pending' as const,
      })),
      status: 'pending' as const,
      preAppliedOnDisk,
      existedBefore,
    };
    const prevCs = this.lastBackendChangeSet;
    const existingFiles = prevCs ? prevCs.files.filter((f) => f.filePath !== relPath) : [];
    this.lastBackendChangeSet = {
      id: prevCs?.id ?? `acp-cs-${Date.now()}`,
      title: `ACP Changes (${this.acpSessionInfo()?.agentName ?? 'External Agent'})`,
      description: 'Changes reported by external ACP agent',
      createdAtMs: Date.now(),
      files: [backendPatch, ...existingFiles],
    };
  }

  /**
   * Switches the active Agent Panel view to a managed session from the Agent Sessions Center
   * without stopping or cancelling any other running background sessions.
   *
   * Hydrates any live `pendingApproval` and subscribes to live hub events so approvals,
   * transcript updates, and worktree-confined follow-up prompts stay synchronized.
   */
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
    this.applyManagedStatus(session.status);

    const initialApproval =
      session.pendingApproval ?? this.sessionsHub?.pendingApprovals()[session.id] ?? null;
    this.managedFallbackApproval.set(initialApproval);

    if (session.changeSet) {
      this.ingestBackendChangeSet(session.changeSet, session.effectiveRoot);
    }
    this.errorMessage.set(null);

    if (this.sessionsHub) {
      this.managedHubUnsubscribe = this.sessionsHub.addHubEventListener((ev) =>
        this.handleManagedHubEvent(session.id, ev),
      );
    }
  }

  /** Detaches the Agent Panel from a managed worktree session back to regular workspace mode. */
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

  /** Resolves the pending Built-in or ACP approval of the currently open managed session. */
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

  private applyManagedStatus(status: string): void {
    switch (status) {
      case 'running':
        this.runStatus.set('running');
        break;
      case 'awaitingApproval':
        this.runStatus.set('awaitingApproval');
        break;
      case 'completed':
        this.runStatus.set('completed');
        break;
      case 'cancelled':
      case 'interrupted':
        this.runStatus.set('cancelled');
        break;
      default:
        this.runStatus.set('idle');
        break;
    }
  }

  private handleManagedHubEvent(targetSessionId: string, ev: AgentSessionHubEvent): void {
    if (this.activeManagedSessionId() !== targetSessionId) {
      return;
    }
    switch (ev.kind) {
      case 'sessionUpdated':
        if (ev.session.id === targetSessionId) {
          this.applyManagedStatus(ev.session.status);
          if (ev.session.pendingApproval) {
            this.managedFallbackApproval.set(ev.session.pendingApproval);
          } else if (ev.session.status !== 'awaitingApproval') {
            this.managedFallbackApproval.set(null);
          }
        }
        break;
      case 'transcriptAppended':
        if (ev.sessionId === targetSessionId) {
          this.transcript.update((prev) =>
            prev.some((e) => e.id === ev.entry.id) ? prev : [...prev, ev.entry],
          );
          if (ev.entry.kind === 'assistant') {
            this.streamingAssistantText.set('');
          }
        }
        break;
      case 'streamDelta':
        if (ev.sessionId === targetSessionId) {
          if (ev.channel === 'thinking') {
            this.streamingThinkingText.update((t) => t + ev.text);
          } else {
            this.streamingAssistantText.update((t) => t + ev.text);
          }
        }
        break;
      case 'approvalRequested':
        if (ev.sessionId === targetSessionId) {
          this.runStatus.set('awaitingApproval');
          this.managedFallbackApproval.set(ev.approval);
        }
        break;
      case 'sessionDeleted':
        if (ev.sessionId === targetSessionId) {
          this.exitManagedSession();
        }
        break;
      default:
        break;
    }
  }

  private nextId(prefix: string): string {
    this.seq += 1;
    return `${prefix}-${this.seq}`;
  }
}
