import { InjectionToken } from '@angular/core';
import type { StructuredTestRunReport } from '../testing/testing.models';
import {
  AgentApprovalPolicy,
  AgentBudgetConfig,
  AgentMode,
  AgentTranscriptEntry,
  BackendAiChangeSet,
  BackendAiFilePatch,
} from './ai-agent.models';

export type AgentSessionKind = 'builtIn' | 'acp';

export type ManagedSessionStatus =
  | 'idle'
  | 'running'
  | 'awaitingApproval'
  | 'awaitingInput'
  | 'completed'
  | 'interrupted'
  | 'cancelled'
  | 'error'
  | 'archived';

export type SessionIsolationMode = 'workspace' | 'worktree';

export type WorktreeBasePolicy = 'cleanHead' | 'stashCopy';

export type SessionIntegrationStrategy = 'merge' | 'rebase' | 'cherryPick';

export type SessionGateKind = 'tests' | 'lint' | 'build';

export type SessionGateStatus = 'pending' | 'running' | 'passed' | 'failed' | 'skipped';

export interface GateCheckResult {
  readonly kind: SessionGateKind;
  readonly enabled: boolean;
  readonly status: SessionGateStatus;
  readonly durationMs: number;
  readonly summary: string;
  readonly outputTail: string;
  readonly ranAtMs?: number | null;
  readonly testReport?: StructuredTestRunReport | null;
}

export interface SessionGateConfig {
  readonly runTests: boolean;
  readonly testsCommand?: string | null;
  readonly runLint: boolean;
  readonly lintCommand?: string | null;
  readonly runBuild: boolean;
  readonly buildCommand?: string | null;
}

export interface SessionGateSuiteResult {
  readonly tests: GateCheckResult;
  readonly lint: GateCheckResult;
  readonly build: GateCheckResult;
  readonly allEnabledPassed: boolean;
}

export interface AgentSessionGlobalSettings {
  readonly maxConcurrentSessions: number;
  readonly globalBudgetUsd?: number | null;
  readonly globalBudgetTokens?: number | null;
  readonly worktreeBaseDir?: string | null;
  readonly defaultIsolation: SessionIsolationMode;
  readonly defaultWorktreeBasePolicy: WorktreeBasePolicy;
  readonly setupCommand?: string | null;
  readonly copyIgnoredFiles: readonly string[];
  readonly defaultGates: SessionGateConfig;
}

export interface SessionApprovalOption {
  readonly optionId: string;
  readonly name: string;
  readonly kind: string;
}

export interface PendingSessionApproval {
  readonly sessionId: string;
  readonly approvalId: string;
  readonly approvalKind: 'tool' | 'plan' | 'budget' | 'acp_permission' | string;
  readonly agentKind: AgentSessionKind;
  readonly title: string;
  readonly toolName?: string | null;
  readonly commandOrDiffPreview?: string | null;
  readonly planMarkdown?: string | null;
  readonly budgetSpentUsd?: number | null;
  readonly budgetLimitUsd?: number | null;
  readonly acpSessionId?: string | null;
  readonly acpOptions: readonly SessionApprovalOption[];
}

export interface ManagedSessionSummary {
  readonly id: string;
  readonly title: string;
  readonly workspaceRoot: string;
  readonly effectiveRoot: string;
  readonly agentKind: AgentSessionKind;
  readonly agentId: string;
  readonly agentLabel: string;
  readonly isolation: SessionIsolationMode;
  readonly branchName?: string | null;
  readonly worktreePath?: string | null;
  readonly status: ManagedSessionStatus;
  readonly statusDetail?: string | null;
  readonly changedFilesCount: number;
  readonly additions: number;
  readonly deletions: number;
  readonly gates: SessionGateSuiteResult;
  readonly usedTokens: number;
  readonly usedCostUsd: number;
  readonly costKnown: boolean;
  readonly durationMs: number;
  readonly createdAtMs: number;
  readonly updatedAtMs: number;
  readonly archived: boolean;
  readonly comparisonGroupId?: string | null;
  readonly entrySource?: string | null;
  readonly pullRequestUrl?: string | null;
  readonly pendingApproval?: PendingSessionApproval | null;
}

export interface ManagedAgentSession extends ManagedSessionSummary {
  readonly providerId?: string | null;
  readonly model?: string | null;
  readonly acpSessionId?: string | null;
  readonly worktreeBasePolicy: WorktreeBasePolicy;
  readonly baseCommit?: string | null;
  readonly baseBranch?: string | null;
  readonly mode: AgentMode;
  readonly approvalPolicy: AgentApprovalPolicy;
  readonly startedAtMs?: number | null;
  readonly finishedAtMs?: number | null;
  readonly budgetConfig: AgentBudgetConfig;
  readonly gateConfig: SessionGateConfig;
  readonly initialPrompt: string;
  readonly transcript: readonly AgentTranscriptEntry[];
  readonly changeSet?: BackendAiChangeSet | null;
  readonly setupOutput?: string | null;
  readonly copiedIgnoredFiles: readonly string[];
  readonly integratedAtMs?: number | null;
  readonly integrationStrategy?: SessionIntegrationStrategy | null;
  readonly acceptedReviewFiles?: readonly string[];
  readonly acceptedReviewHunks?: readonly string[];
}

export interface CreateAgentSessionRequest {
  readonly workspaceRoot: string;
  readonly title: string;
  readonly prompt: string;
  readonly agentKind: AgentSessionKind;
  readonly agentId: string;
  readonly agentLabel?: string | null;
  readonly providerId?: string | null;
  readonly model?: string | null;
  readonly isolation: SessionIsolationMode;
  readonly worktreeBasePolicy: WorktreeBasePolicy;
  readonly mode: AgentMode;
  readonly approvalPolicy: AgentApprovalPolicy;
  readonly budget?: AgentBudgetConfig | null;
  readonly setupCommandOverride?: string | null;
  readonly copyIgnoredFilesOverride?: readonly string[] | null;
  readonly gateConfig?: SessionGateConfig | null;
  readonly comparisonGroupId?: string | null;
  readonly entrySource?: string | null;
  readonly autoStart: boolean;
}

export interface MultiAgentTargetSpec {
  readonly agentKind: AgentSessionKind;
  readonly agentId: string;
  readonly agentLabel?: string | null;
  readonly providerId?: string | null;
  readonly model?: string | null;
}

export interface StartMultiAgentRequest {
  readonly workspaceRoot: string;
  readonly title: string;
  readonly prompt: string;
  readonly targets: readonly MultiAgentTargetSpec[];
  readonly worktreeBasePolicy: WorktreeBasePolicy;
  readonly mode: AgentMode;
  readonly approvalPolicy: AgentApprovalPolicy;
  readonly gateConfig?: SessionGateConfig | null;
  readonly entrySource?: string | null;
}

export interface InlineReviewCommentRequest {
  readonly workspaceRoot: string;
  readonly sessionId: string;
  readonly filePath: string;
  readonly line: number;
  readonly hunkHeader?: string | null;
  readonly diffExcerpt?: string | null;
  readonly comment: string;
}

export interface SessionCreatePrRequest {
  readonly workspaceRoot: string;
  readonly sessionId: string;
  readonly title: string;
  readonly body: string;
  readonly baseBranch?: string | null;
  readonly draft: boolean;
  readonly pushBranch: boolean;
}

export interface CreatePullRequestResult {
  readonly provider: 'gitHub' | 'gitLab';
  readonly url: string;
  readonly headBranch: string;
  readonly baseBranch?: string | null;
  readonly output: string;
}

export interface WorktreeDeletionReport {
  readonly removed: boolean;
  readonly requiresForce: boolean;
  readonly unmergedCommits: number;
  readonly dirtyFiles: number;
  readonly branchDeleted: boolean;
  readonly worktreePath?: string | null;
  readonly message: string;
}

export interface SessionReviewDiff {
  readonly sessionId: string;
  readonly effectiveRoot: string;
  readonly baseCommit?: string | null;
  readonly branchName?: string | null;
  readonly files: readonly BackendAiFilePatch[];
  readonly totalAdditions: number;
  readonly totalDeletions: number;
  readonly acceptedFiles?: readonly string[];
  readonly acceptedHunks?: readonly string[];
  readonly acceptedHunkCount?: number;
  readonly totalHunkCount?: number;
}

export interface SessionIntegrationResult {
  readonly integrated: boolean;
  readonly strategy: SessionIntegrationStrategy;
  readonly hasConflicts: boolean;
  readonly conflictingFiles: readonly string[];
  readonly conflictRoot?: string | null;
  readonly commitHash?: string | null;
  readonly output: string;
}

export type AgentSessionHubEvent =
  | { readonly kind: 'sessionUpdated'; readonly session: ManagedSessionSummary }
  | {
      readonly kind: 'transcriptAppended';
      readonly sessionId: string;
      readonly entry: AgentTranscriptEntry;
    }
  | {
      readonly kind: 'streamDelta';
      readonly sessionId: string;
      readonly channel: string;
      readonly text: string;
    }
  | {
      readonly kind: 'approvalRequested';
      readonly sessionId: string;
      readonly approval: PendingSessionApproval;
    }
  | {
      readonly kind: 'gatesUpdated';
      readonly sessionId: string;
      readonly gates: SessionGateSuiteResult;
    }
  | { readonly kind: 'sessionDeleted'; readonly sessionId: string };

export type AgentTaskEntrySource =
  'sessionsCenter' | 'editorSelection' | 'problems' | 'testExplorer' | 'prComment' | 'todoExplorer';

export interface NewAgentTaskDraft {
  readonly title: string;
  readonly prompt: string;
  readonly entrySource: AgentTaskEntrySource;
  readonly multiAgent?: boolean;
  readonly isolation?: SessionIsolationMode;
}

export interface AgentSessionConflictEvent {
  readonly workspaceRoot: string;
  readonly sessionId: string;
  readonly conflictingFiles: readonly string[];
  readonly strategy: SessionIntegrationStrategy;
}

export interface AgentSessionsBackendApi {
  getSettings(): Promise<AgentSessionGlobalSettings>;
  saveSettings(settings: AgentSessionGlobalSettings): Promise<AgentSessionGlobalSettings>;
  listSessions(
    workspaceRoot: string,
    includeArchived?: boolean,
  ): Promise<readonly ManagedSessionSummary[]>;
  getSession(workspaceRoot: string, sessionId: string): Promise<ManagedAgentSession>;
  subscribeEvents(onEvent: (event: AgentSessionHubEvent) => void): Promise<void>;
  createAndStart(request: CreateAgentSessionRequest): Promise<ManagedAgentSession>;
  startMultiAgent(request: StartMultiAgentRequest): Promise<readonly ManagedAgentSession[]>;
  sendPrompt(
    workspaceRoot: string,
    sessionId: string,
    prompt: string,
  ): Promise<ManagedAgentSession>;
  stopSession(workspaceRoot: string, sessionId: string): Promise<ManagedAgentSession>;
  resumeSession(
    workspaceRoot: string,
    sessionId: string,
    prompt?: string | null,
  ): Promise<ManagedAgentSession>;
  duplicateSession(
    workspaceRoot: string,
    sessionId: string,
    autoStart?: boolean,
  ): Promise<ManagedAgentSession>;
  archiveSession(
    workspaceRoot: string,
    sessionId: string,
    archived: boolean,
  ): Promise<ManagedAgentSession>;
  deleteWorktree(
    workspaceRoot: string,
    sessionId: string,
    deleteBranch: boolean,
    force: boolean,
  ): Promise<WorktreeDeletionReport>;
  getReviewDiff(workspaceRoot: string, sessionId: string): Promise<SessionReviewDiff>;
  applyReviewDecision(
    workspaceRoot: string,
    sessionId: string,
    filePath: string,
    hunkId: string | null,
    decision: 'accept' | 'reject',
  ): Promise<SessionReviewDiff>;
  sendInlineComment(request: InlineReviewCommentRequest): Promise<ManagedAgentSession>;
  runGates(
    workspaceRoot: string,
    sessionId: string,
    gates: SessionGateConfig,
  ): Promise<SessionGateSuiteResult>;
  integrate(
    workspaceRoot: string,
    sessionId: string,
    strategy: SessionIntegrationStrategy,
    commitMessage?: string | null,
  ): Promise<SessionIntegrationResult>;
  createPullRequest(request: SessionCreatePrRequest): Promise<CreatePullRequestResult>;
  respondToolApproval?(sessionId: string, callId: string, approved: boolean): Promise<boolean>;
  respondPlanApproval?(
    sessionId: string,
    action: 'approve' | 'revise' | 'reject',
    feedback?: string | null,
  ): Promise<boolean>;
  respondBudgetApproval?(sessionId: string, continueRun: boolean): Promise<boolean>;
  respondAcpPermission?(
    sessionId: string,
    requestId: string,
    optionId: string | null,
    cancelled: boolean,
  ): Promise<boolean>;
}

export const AGENT_SESSIONS_BACKEND_API = new InjectionToken<AgentSessionsBackendApi | null>(
  'DC_AGENT_SESSIONS_BACKEND_API',
);

export const DEFAULT_AGENT_SESSION_SETTINGS: AgentSessionGlobalSettings = {
  maxConcurrentSessions: 4,
  globalBudgetUsd: 10,
  globalBudgetTokens: 1_000_000,
  worktreeBaseDir: null,
  defaultIsolation: 'worktree',
  defaultWorktreeBasePolicy: 'cleanHead',
  setupCommand: null,
  copyIgnoredFiles: ['.env', '.env.local'],
  defaultGates: {
    runTests: true,
    testsCommand: null,
    runLint: false,
    lintCommand: null,
    runBuild: false,
    buildCommand: null,
  },
};

export function createDefaultGateSuite(cfg: SessionGateConfig): SessionGateSuiteResult {
  return {
    tests: {
      kind: 'tests',
      enabled: cfg.runTests,
      status: cfg.runTests ? 'pending' : 'skipped',
      durationMs: 0,
      summary: cfg.runTests ? 'Not run yet' : 'Disabled',
      outputTail: '',
      ranAtMs: null,
    },
    lint: {
      kind: 'lint',
      enabled: cfg.runLint,
      status: cfg.runLint ? 'pending' : 'skipped',
      durationMs: 0,
      summary: cfg.runLint ? 'Not run yet' : 'Disabled',
      outputTail: '',
      ranAtMs: null,
    },
    build: {
      kind: 'build',
      enabled: cfg.runBuild,
      status: cfg.runBuild ? 'pending' : 'skipped',
      durationMs: 0,
      summary: cfg.runBuild ? 'Not run yet' : 'Disabled',
      outputTail: '',
      ranAtMs: null,
    },
    allEnabledPassed: false,
  };
}
