import { ApiProviderConfig, ModelCatalogEntry } from '../ai/ai.models';
import { getDefaultModelForProviderKind } from '../ai/ai-model-catalog';
import {
  AcpDiffItem,
  AgentApprovalPolicy,
  AgentApprovalPolicyInput,
  AgentStepItem,
  AgentStepStatus,
  AgentToolRisk,
  AgentToolTraceItem,
  AiChangeSetFile,
  AiChangeSetHunk,
  AiCheckpointItem,
  AiReviewFindingItem,
  AiReviewScope,
  AiTokenBudget,
  BackendAgentPlanStep,
  BackendAiChangeSet,
  CodebaseQaCitation,
  CodebaseQaEntry,
  SandboxStatusDto,
} from './ai-agent.models';

export const UNAVAILABLE_SANDBOX_STATUS: SandboxStatusDto = {
  available: false,
  backend: 'unavailable',
  label: 'Unavailable',
  isolatesFilesystem: false,
  isolatesNetwork: false,
  detail:
    'OS command sandbox is unavailable in this environment; shell command auto-approval is automatically downgraded to "ask".',
};

export function normalizeApprovalPolicy(policy: AgentApprovalPolicyInput): AgentApprovalPolicy {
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

export const INITIAL_PLAN_STEPS: readonly AgentStepItem[] = [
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

export const INITIAL_TOOL_TRACE: readonly AgentToolTraceItem[] = [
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

export const INITIAL_CHANGE_SET: readonly AiChangeSetFile[] = [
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

export const INITIAL_CHECKPOINTS: readonly AiCheckpointItem[] = [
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

export const INITIAL_REVIEW_FINDINGS: readonly AiReviewFindingItem[] = [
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

export const INITIAL_QA_HISTORY: readonly CodebaseQaEntry[] = [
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

export const INITIAL_TOKEN_BUDGET: AiTokenBudget = {
  modelName: getDefaultModelForProviderKind('anthropic'),
  usedTokens: 28_400,
  maxTokens: 1_000_000,
  contextFilesCount: 7,
  pinnedItems: ['AGENTS.md', 'crates/dc-ai/src/agent.rs', 'packages/ui-kit/src/themes.ts'],
  ignoredPatterns: ['.env*', 'secrets/**', '**/*.pem', '**/*.key', 'target/**'],
  redactedSecretsCount: 2,
};

export const SECRET_PATTERN =
  /(?:sk-[A-Za-z0-9]{12,}|ghp_[A-Za-z0-9]{12,}|AKIA[0-9A-Z]{16}|(?:API_KEY|SECRET|TOKEN)\s*=\s*[^\s]+)/g;

export const LIVE_INITIAL_TOKEN_BUDGET: AiTokenBudget = {
  modelName: 'No provider configured',
  usedTokens: 0,
  maxTokens: 128_000,
  contextFilesCount: 0,
  pinnedItems: [],
  ignoredPatterns: ['.dcaiignore', '.aiignore'],
  redactedSecretsCount: 0,
};

export function nowTimestamp(): string {
  const now = new Date();
  const hh = String(now.getHours()).padStart(2, '0');
  const mm = String(now.getMinutes()).padStart(2, '0');
  const ss = String(now.getSeconds()).padStart(2, '0');
  return `${hh}:${mm}:${ss}`;
}

export function mapBackendStepStatus(status: BackendAgentPlanStep['status']): AgentStepStatus {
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

export function mapToolRisk(tool: string): AgentToolRisk {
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

export function guessLanguage(relPath: string): string {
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

export function resolveWorkspaceFilePath(base: string, filePath: string): string {
  if (/^(?:[a-zA-Z]:[\\/]|\/)/.test(filePath)) {
    return filePath;
  }
  const cleanBase = base.replace(/[\\/]+$/, '');
  const cleanRel = filePath.replace(/^[\\/]+/, '');
  return cleanBase ? `${cleanBase}/${cleanRel}` : cleanRel;
}

export function formatPolicyLabel(policy: AgentApprovalPolicy): string {
  switch (policy) {
    case 'ask':
      return 'Ask Before Every Edit & Command';
    case 'allowlist':
      return 'Allowlist Prefixes (Sandboxed)';
    case 'auto':
      return 'Auto Workspace (Sandbox Required)';
  }
}

export function buildCustomCatalogModel(provider: ApiProviderConfig): ModelCatalogEntry {
  return {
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
  };
}

export function mapBackendChangeSetToUi(
  cs: BackendAiChangeSet,
  workspaceRoot: string,
): AiChangeSetFile[] {
  return cs.files.map((f, idx) => ({
    id: `${cs.id}-f-${idx}`,
    filePath: resolveWorkspaceFilePath(workspaceRoot, f.filePath),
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
}

export function buildAcpDiffEntry(
  diff: AcpDiffItem,
  workspaceRoot: string,
): {
  readonly absPath: string;
  readonly relPath: string;
  readonly preAppliedOnDisk: boolean;
  readonly entry: AiChangeSetFile;
  readonly backendPatch: BackendAiChangeSet['files'][number];
} {
  const absPath = resolveWorkspaceFilePath(workspaceRoot, diff.path);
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

  const backendPatch: BackendAiChangeSet['files'][number] = {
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

  return { absPath, relPath, preAppliedOnDisk, entry, backendPatch };
}

export function retrieveCitationsForQuestion(
  lower: string,
  nextId: (prefix: string) => string,
): readonly CodebaseQaCitation[] {
  if (lower.includes('theme') || lower.includes('token') || lower.includes('color')) {
    return [
      {
        id: nextId('cit'),
        filePath: '/workspace/packages/ui-kit/src/theme.service.ts',
        relPath: 'packages/ui-kit/src/theme.service.ts',
        line: 120,
        symbol: 'ThemeService',
        excerpt: 'Syncs data-dc-theme, data-ed-scheme, and OS color-scheme attributes.',
      },
      {
        id: nextId('cit'),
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
        id: nextId('cit'),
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
      id: nextId('cit'),
      filePath: '/workspace/crates/dc-ai/src/lib.rs',
      relPath: 'crates/dc-ai/src/lib.rs',
      line: 48,
      symbol: 'dc_ai::AgentCoordinator',
      excerpt: 'Runs provider-agnostic tool calling with approval gates and checkpoints.',
    },
    {
      id: nextId('cit'),
      filePath: '/workspace/packages/ide-workbench/src/ai-agent/ai-agent.service.ts',
      relPath: 'packages/ide-workbench/src/ai-agent/ai-agent.service.ts',
      line: 280,
      symbol: 'AiAgentService.runGoal',
      excerpt: 'Synchronizes plan steps, multi-file diffs, review findings, and token budget.',
    },
  ];
}

export function buildAnswerForQuestion(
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

export function buildOfflineGoalRun(params: {
  readonly trimmed: string;
  readonly checkpointId: string;
  readonly policy: AgentApprovalPolicy;
  readonly sandboxAvailable: boolean;
  readonly trusted: boolean;
  readonly nextId: (prefix: string) => string;
}): {
  readonly steps: AgentStepItem[];
  readonly traces: AgentToolTraceItem[];
  readonly addedFile: AiChangeSetFile;
  readonly commandBlocked: boolean;
} {
  const { trimmed, checkpointId, policy, sandboxAvailable, trusted, nextId } = params;
  const ts = nowTimestamp();
  const editNeedsApproval = policy === 'ask';
  const commandBlocked = !trusted;
  // Non-negotiable: shell commands NEVER auto-approve without an active OS sandbox.
  const commandNeedsApproval = !sandboxAvailable || policy !== 'auto';

  const steps: AgentStepItem[] = [
    {
      id: nextId('step'),
      index: 1,
      title: 'Retrieve relevant files & symbol graph',
      detail: `Querying dc-index FTS5 and Tree-sitter symbols for "${trimmed}".`,
      status: 'completed',
      toolName: 'search_workspace',
      durationMs: 118,
    },
    {
      id: nextId('step'),
      index: 2,
      title: 'Propose multi-file edit patch',
      detail: `Staged edits against Local History checkpoint ${checkpointId}.`,
      status: editNeedsApproval ? 'running' : 'completed',
      toolName: 'propose_edit',
      durationMs: editNeedsApproval ? undefined : 265,
    },
    {
      id: nextId('step'),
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
      durationMs: !commandBlocked && !editNeedsApproval && !commandNeedsApproval ? 412 : undefined,
    },
  ];

  const traces: AgentToolTraceItem[] = [
    {
      id: nextId('trace'),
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
      id: nextId('trace'),
      toolName: 'propose_edit',
      summary: `Queue atomic diff for "${trimmed.slice(0, 36)}"`,
      argumentsPreview: JSON.stringify({ checkpointId, files: 1 }),
      risk: 'modifiesFiles',
      status: editNeedsApproval ? 'pending' : 'approved',
      timestamp: ts,
      outputPreview: editNeedsApproval ? undefined : 'Queued in AI Diff Review tab',
      requiresApproval: editNeedsApproval,
    },
    {
      id: nextId('trace'),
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

  const addedFile: AiChangeSetFile = {
    id: nextId('chg'),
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
        id: nextId('hunk'),
        header: '@@ -1,1 +1,2 @@ AGENT_PLAN_READY',
        oldStart: 1,
        newStart: 1,
        linesAdded: 14,
        linesRemoved: 2,
        status: 'pending',
      },
    ],
  };

  return { steps, traces, addedFile, commandBlocked };
}

export function buildOfflineReviewFinding(
  activeScope: AiReviewScope,
  nextId: (prefix: string) => string,
): AiReviewFindingItem {
  return {
    id: nextId('rev'),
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
}

export function buildSuggestedFixFile(
  finding: AiReviewFindingItem,
  nextId: (prefix: string) => string,
): AiChangeSetFile {
  return {
    id: nextId('chg'),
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
        id: nextId('hunk'),
        header: `@@ -${finding.line},2 +${finding.line},6 @@ ${finding.category}`,
        oldStart: finding.line,
        newStart: finding.line,
        linesAdded: 6,
        linesRemoved: 2,
        status: 'pending',
      },
    ],
  };
}
