import { InjectionToken } from '@angular/core';
import { ApiProviderConfig, DiscoveredModelsResult, ThinkingConfig } from '../ai/ai.models';

export type AiAgentPanelTab = 'agent' | 'diffReview' | 'codeReview' | 'codebaseQa';

export type AgentMode = 'execute' | 'plan';

export type AgentPlanState = 'none' | 'planning' | 'awaitingApproval' | 'approved' | 'rejected';

export interface AgentBudgetConfig {
  readonly maxTokens: number;
  readonly maxCostUsd?: number | null;
  readonly maxDurationSecs?: number | null;
  readonly contextWindowOverride?: number | null;
  readonly compactionTriggerRatio?: number | null;
}

export interface AgentBudgetStatus {
  readonly usedTokens: number;
  readonly maxTokens: number;
  readonly usedCostUsd: number;
  readonly maxCostUsd?: number | null;
  readonly costKnown: boolean;
  readonly elapsedSecs: number;
  readonly maxDurationSecs?: number | null;
  readonly turns: number;
  readonly contextTokensEstimate: number;
  readonly contextWindow: number;
  readonly compactionsCount: number;
  readonly cacheReadTokens: number;
  readonly cacheCreationTokens: number;
  readonly thinkingTokens: number;
}

export type AgentTranscriptKind =
  'user' | 'assistant' | 'thinking' | 'toolCall' | 'plan' | 'subagent' | 'system';

export interface AgentTranscriptEntry {
  readonly id: string;
  readonly kind: AgentTranscriptKind;
  readonly timestampMs: number;
  readonly text: string;
  readonly toolName?: string | null;
  readonly callId?: string | null;
  readonly status?: string | null;
  readonly checkpointId?: string | null;
  readonly argumentsPreview?: string | null;
  readonly outputPreview?: string | null;
}

export interface AgentSessionSummary {
  readonly id: string;
  readonly title: string;
  readonly workspaceRoot: string;
  readonly createdAtMs: number;
  readonly updatedAtMs: number;
  readonly status: string;
  readonly mode: AgentMode;
  readonly planState: AgentPlanState;
  readonly turns: number;
  readonly usedTokens: number;
  readonly usedCostUsd: number;
  readonly costKnown: boolean;
  readonly messageCount: number;
  readonly checkpointCount: number;
}

export interface PersistedAgentSession {
  readonly id: string;
  readonly title: string;
  readonly workspaceRoot: string;
  readonly createdAtMs: number;
  readonly updatedAtMs: number;
  readonly providerId?: string | null;
  readonly model?: string | null;
  readonly mode: AgentMode;
  readonly planState: AgentPlanState;
  readonly status: string;
  readonly messages: readonly unknown[];
  readonly transcript: readonly AgentTranscriptEntry[];
  readonly plan: readonly BackendAgentPlanStep[];
  readonly proposedPlanSummary?: string | null;
  readonly toolCalls: readonly BackendAgentToolCall[];
  readonly changeSet?: BackendAiChangeSet | null;
  readonly usage: LiveAgentRunResult['usage'];
  readonly budgetConfig: AgentBudgetConfig;
  readonly budgetStatus: AgentBudgetStatus;
  readonly checkpoints: readonly BackendAgentCheckpoint[];
  readonly blockedTools: readonly string[];
  readonly touchedFiles: readonly string[];
}

export interface AgentRollbackResult {
  readonly checkpointId: string;
  readonly restoredFiles: number;
  readonly session?: PersistedAgentSession | null;
}

export interface PendingPlanApproval {
  readonly summary: string;
  readonly steps: readonly BackendAgentPlanStep[];
}

export interface PendingBudgetExceeded {
  readonly reason: string;
  readonly status: AgentBudgetStatus;
}

export type AgentApprovalPolicy = 'ask' | 'allowlist' | 'auto';

/** Legacy aliases accepted by `AiAgentService.setApprovalPolicy` for backwards compatibility. */
export type AgentApprovalPolicyInput =
  AgentApprovalPolicy | 'askEvery' | 'autoSafeAskCommands' | 'supervisedWorkspace';

export type SandboxBackendKind =
  'macOsSeatbelt' | 'linuxBubblewrap' | 'linuxLandlock' | 'windowsRestrictedJob' | 'unavailable';

export interface SandboxStatusDto {
  readonly available: boolean;
  readonly backend: SandboxBackendKind;
  readonly label: string;
  readonly isolatesFilesystem: boolean;
  readonly isolatesNetwork: boolean;
  readonly detail: string;
}

export const DEFAULT_AGENT_COMMAND_ALLOWLIST: readonly string[] = [
  'cargo test',
  'cargo check',
  'cargo clippy',
  'pnpm test',
  'pnpm lint',
  'pnpm build',
  'git status',
  'git diff',
  'git log',
];

export type AgentRunStatus =
  | 'idle'
  | 'planning'
  | 'awaitingPlanApproval'
  | 'running'
  | 'awaitingApproval'
  | 'budgetPaused'
  | 'paused'
  | 'completed'
  | 'cancelled'
  | 'blocked';

export type AgentStepStatus = 'pending' | 'running' | 'completed' | 'skipped' | 'failed';

export interface AgentStepItem {
  readonly id: string;
  readonly index: number;
  readonly title: string;
  readonly detail: string;
  readonly status: AgentStepStatus;
  readonly toolName?: string;
  readonly durationMs?: number;
}

export type AgentToolRisk = 'readOnly' | 'modifiesFiles' | 'command' | 'destructive';

export type AgentToolTraceStatus = 'pending' | 'approved' | 'rejected' | 'completed' | 'blocked';

export interface AgentToolTraceItem {
  readonly id: string;
  readonly toolName: string;
  readonly summary: string;
  readonly argumentsPreview: string;
  readonly approvalPreview?: string | null;
  readonly risk: AgentToolRisk;
  readonly status: AgentToolTraceStatus;
  readonly timestamp: string;
  readonly outputPreview?: string;
  readonly requiresApproval: boolean;
}

export type AiChangeSetStatus = 'pending' | 'accepted' | 'rejected' | 'edited';

export interface AiChangeSetHunk {
  readonly id: string;
  readonly header: string;
  readonly oldStart: number;
  readonly newStart: number;
  readonly linesAdded: number;
  readonly linesRemoved: number;
  readonly status: 'pending' | 'accepted' | 'rejected';
}

export interface AiChangeSetFile {
  readonly id: string;
  readonly filePath: string;
  readonly relPath: string;
  readonly language: string;
  readonly linesAdded: number;
  readonly linesRemoved: number;
  readonly status: AiChangeSetStatus;
  readonly summary: string;
  readonly originalContent: string;
  readonly proposedContent: string;
  readonly hunks: readonly AiChangeSetHunk[];
}

export type AiReviewCategory =
  'bug' | 'security' | 'performance' | 'maintainability' | 'missingTest';

export type AiReviewSeverity = 'critical' | 'high' | 'medium' | 'low';

export type AiReviewScope = 'uncommitted' | 'branchVsBase' | 'activeFile' | 'openPr';

export interface AiReviewFindingItem {
  readonly id: string;
  readonly filePath: string;
  readonly relPath: string;
  readonly line: number;
  readonly category: AiReviewCategory;
  readonly severity: AiReviewSeverity;
  readonly title: string;
  readonly description: string;
  readonly suggestedFix: string;
  readonly status: 'open' | 'applied' | 'dismissed';
}

export interface AiCheckpointItem {
  readonly id: string;
  readonly label: string;
  readonly createdAt: string;
  readonly filesAffected: number;
  readonly goalSummary: string;
  readonly restored: boolean;
  readonly sessionId?: string | null;
  readonly messageId?: string | null;
}

export interface CodebaseQaCitation {
  readonly id: string;
  readonly filePath: string;
  readonly relPath: string;
  readonly line: number;
  readonly symbol?: string;
  readonly excerpt: string;
}

export interface CodebaseQaEntry {
  readonly id: string;
  readonly question: string;
  readonly answer: string;
  readonly askedAt: string;
  readonly retrievalSources: readonly string[];
  readonly citations: readonly CodebaseQaCitation[];
  readonly secretRedactionsCount: number;
}

export interface AiTokenBudget {
  readonly modelName: string;
  readonly usedTokens: number;
  readonly maxTokens: number;
  readonly contextFilesCount: number;
  readonly pinnedItems: readonly string[];
  readonly ignoredPatterns: readonly string[];
  readonly redactedSecretsCount: number;
}

export interface AiAgentLocationEvent {
  readonly filePath: string;
  readonly line: number;
  readonly column?: number;
  readonly label?: string;
}

export interface AiDiffReviewRequest {
  readonly fileId: string;
  readonly filePath: string;
  readonly relPath: string;
  readonly leftLabel: string;
  readonly rightLabel: string;
  readonly originalContent: string;
  readonly proposedContent: string;
}

/** Rust `dc_ai::AgentPlanStep` wire contract. */
export interface BackendAgentPlanStep {
  readonly id: string;
  readonly title: string;
  readonly status: 'pending' | 'inProgress' | 'completed' | 'skipped' | 'failed' | 'cancelled';
  readonly tool?: string | null;
  readonly detail?: string | null;
}

/** Rust `dc_ai::AgentToolCall` wire contract. */
export interface BackendAgentToolCall {
  readonly id: string;
  readonly tool: string;
  readonly arguments: Record<string, unknown>;
  readonly approved: boolean;
  readonly blockedReason?: string | null;
  readonly outputPreview?: string | null;
  readonly approvalPreview?: string | null;
}

/** Rust `dc_ai::AiPatchHunk` wire contract. */
export interface BackendAiPatchHunk {
  readonly id: string;
  readonly oldStart: number;
  readonly oldLines: number;
  readonly newStart: number;
  readonly newLines: number;
  readonly oldText: string;
  readonly newText: string;
  readonly status: 'pending' | 'accepted' | 'rejected' | 'edited';
}

/** Rust `dc_ai::AiFilePatch` wire contract. */
export interface BackendAiFilePatch {
  readonly filePath: string;
  readonly originalContent: string;
  readonly proposedContent: string;
  readonly addedLines: number;
  readonly removedLines: number;
  readonly hunks: readonly BackendAiPatchHunk[];
  readonly status: 'pending' | 'accepted' | 'rejected' | 'edited';
}

/** Rust `dc_ai::AiChangeSet` wire contract. */
export interface BackendAiChangeSet {
  readonly id: string;
  readonly title: string;
  readonly description: string;
  readonly createdAtMs: number;
  readonly files: readonly BackendAiFilePatch[];
  readonly checkpointId?: string;
}

/** Rust `dc_ai::AgentCheckpoint` wire contract. */
export interface BackendAgentCheckpoint {
  readonly id: string;
  readonly label: string;
  readonly createdAtMs: number;
  readonly files: readonly {
    readonly relativePath: string;
    readonly existedBefore: boolean;
    readonly snapshotId?: string | null;
  }[];
  readonly sessionId?: string | null;
  readonly messageId?: string | null;
  readonly historyLen?: number | null;
  readonly transcriptLen?: number | null;
}

/** Rust `dc_ai::AgentEvent` wire union streamed over Tauri Channel. */
export type BackendAgentEvent =
  | { readonly kind: 'planUpdated'; readonly steps: readonly BackendAgentPlanStep[] }
  | {
      readonly kind: 'planApprovalRequested';
      readonly summary: string;
      readonly steps: readonly BackendAgentPlanStep[];
    }
  | { readonly kind: 'planApproved'; readonly steps: readonly BackendAgentPlanStep[] }
  | {
      readonly kind: 'stepStatusChanged';
      readonly stepId: string;
      readonly status: BackendAgentPlanStep['status'];
      readonly detail?: string | null;
    }
  | {
      readonly kind: 'toolCallArgumentsDelta';
      readonly callId: string;
      readonly toolName: string;
      readonly argumentsDelta: string;
    }
  | { readonly kind: 'toolCallStarted'; readonly call: BackendAgentToolCall }
  | { readonly kind: 'toolCallRequested'; readonly call: BackendAgentToolCall }
  | { readonly kind: 'toolCallCompleted'; readonly call: BackendAgentToolCall }
  | {
      readonly kind: 'toolCallBlocked';
      readonly callId: string;
      readonly tool: string;
      readonly reason: string;
    }
  | { readonly kind: 'changeSetProposed'; readonly changeSet: BackendAiChangeSet }
  | { readonly kind: 'checkpointCreated'; readonly checkpoint: BackendAgentCheckpoint }
  | { readonly kind: 'messageDelta'; readonly text: string }
  | { readonly kind: 'thinkingDelta'; readonly text: string }
  | { readonly kind: 'budgetUpdated'; readonly status: AgentBudgetStatus }
  | {
      readonly kind: 'budgetExceeded';
      readonly reason: string;
      readonly status: AgentBudgetStatus;
    }
  | {
      readonly kind: 'contextCompacted';
      readonly compactedBlocks: number;
      readonly savedTokens: number;
    }
  | { readonly kind: 'subagentStarted'; readonly callId: string; readonly prompt: string }
  | { readonly kind: 'subagentCompleted'; readonly callId: string; readonly summary: string }
  | { readonly kind: 'sessionPersisted'; readonly sessionId: string }
  | { readonly kind: 'completed'; readonly summary: string }
  | { readonly kind: 'cancelled'; readonly reason: string }
  | { readonly kind: 'error'; readonly message: string };

/** Rust `dc_ai::LiveAgentSessionResult` wire contract. */
export interface LiveAgentRunResult {
  readonly sessionId?: string;
  readonly mode?: AgentMode;
  readonly planState?: AgentPlanState;
  readonly plan: readonly BackendAgentPlanStep[];
  readonly events: readonly BackendAgentEvent[];
  readonly changeSet?: BackendAiChangeSet | null;
  readonly budget: {
    readonly usedTokens: number;
    readonly maxTokens: number;
    readonly excludedByIgnore: number;
    readonly redactedSecrets: number;
  };
  readonly budgetStatus?: AgentBudgetStatus;
  readonly usage: {
    readonly inputTokens?: number | null;
    readonly outputTokens?: number | null;
    readonly totalTokens?: number | null;
    readonly cacheCreationInputTokens?: number | null;
    readonly cacheReadInputTokens?: number | null;
    readonly thinkingTokens?: number | null;
    readonly estimatedCostUsd?: number | null;
    readonly costKnown?: boolean;
  };
  readonly blockedTools: readonly string[];
  readonly cancelled: boolean;
  readonly assistantSummary: string;
  readonly transcript?: readonly AgentTranscriptEntry[];
  readonly checkpoints?: readonly BackendAgentCheckpoint[];
}

/** Typed Tauri IPC facade for live AI Agent, Diff Apply, Code Review, and Codebase Q&A. */
export interface AiAgentBackendApi {
  listProviders(): Promise<readonly ApiProviderConfig[]>;
  getSandboxStatus?(): Promise<SandboxStatusDto | null>;
  discoverModels?(
    providerId: string,
    forceRefresh?: boolean,
  ): Promise<DiscoveredModelsResult | null>;
  runAgent(
    request: {
      readonly sessionId: string;
      readonly workspaceRoot: string;
      readonly goal: string;
      readonly providerId?: string | null;
      readonly model?: string | null;
      readonly approvalPolicy: AgentApprovalPolicy;
      readonly commandAllowlist?: readonly string[];
      readonly maxTokens?: number;
      readonly mode?: AgentMode;
      readonly resumeSessionId?: string | null;
      readonly budget?: AgentBudgetConfig | null;
      readonly thinking?: ThinkingConfig | null;
    },
    onEvent: (event: BackendAgentEvent) => void,
  ): Promise<LiveAgentRunResult>;
  respondApproval(sessionId: string, callId: string, approved: boolean): Promise<boolean>;
  respondPlan?(
    sessionId: string,
    action: 'approve' | 'revise' | 'reject',
    feedback?: string | null,
    modifiedSteps?: readonly BackendAgentPlanStep[] | null,
  ): Promise<boolean>;
  respondBudget?(
    sessionId: string,
    continueRun: boolean,
    addTokens?: number | null,
    addCostUsd?: number | null,
    addDurationSecs?: number | null,
  ): Promise<boolean>;
  cancelAgent(sessionId: string): Promise<boolean>;
  applyChangeSet(
    workspaceRoot: string,
    changeSet: BackendAiChangeSet,
    checkpointLabel?: string | null,
    sessionId?: string | null,
    messageId?: string | null,
  ): Promise<BackendAgentCheckpoint>;
  restoreCheckpoint(workspaceRoot: string, checkpointId: string): Promise<number>;
  listSessions?(workspaceRoot: string): Promise<readonly AgentSessionSummary[]>;
  loadSession?(workspaceRoot: string, sessionId: string): Promise<PersistedAgentSession>;
  deleteSession?(workspaceRoot: string, sessionId: string): Promise<boolean>;
  rollbackToCheckpoint?(
    workspaceRoot: string,
    checkpointId: string,
    sessionId?: string | null,
  ): Promise<AgentRollbackResult>;
  runCodeReview(request: {
    readonly workspaceRoot: string;
    readonly scope: AiReviewScope;
    readonly filePath?: string | null;
    readonly diffOrCode?: string | null;
    readonly providerId?: string | null;
    readonly model?: string | null;
  }): Promise<readonly AiReviewFindingItem[]>;
  askCodebase(request: {
    readonly workspaceRoot: string;
    readonly question: string;
    readonly maxTokens?: number;
    readonly providerId?: string | null;
    readonly model?: string | null;
  }): Promise<{
    readonly question: string;
    readonly answer: string;
    readonly citations: readonly {
      readonly filePath: string;
      readonly line: number;
      readonly snippet: string;
    }[];
    readonly budget: {
      readonly usedTokens: number;
      readonly maxTokens: number;
      readonly excludedByIgnore: number;
      readonly redactedSecrets: number;
    };
  }>;
}

export const AI_AGENT_BACKEND_API = new InjectionToken<AiAgentBackendApi | null>(
  'DC_AI_AGENT_BACKEND_API',
);
