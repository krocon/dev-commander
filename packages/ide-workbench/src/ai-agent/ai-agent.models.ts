export type AiAgentPanelTab = 'agent' | 'diffReview' | 'codeReview' | 'codebaseQa';

export type AgentApprovalPolicy = 'askEvery' | 'autoSafeAskCommands' | 'supervisedWorkspace';

export type AgentRunStatus =
  | 'idle'
  | 'planning'
  | 'running'
  | 'awaitingApproval'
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
