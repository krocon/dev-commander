import { Signal, WritableSignal } from '@angular/core';
import {
  ApiProviderConfig,
  ContextBundle,
  DiscoveredModelsResult,
  MemoryProposal,
} from '../ai/ai.models';
import { PendingSessionApproval } from './agent-sessions.models';
import {
  AcpAgentDescriptor,
  AcpPermissionRequestDto,
  AcpPromptAttachment,
  AcpRegistrySettings,
  AcpSessionInfo,
  AgentApprovalPolicy,
  AgentBudgetConfig,
  AgentBudgetStatus,
  AgentMode,
  AgentPlanState,
  AgentRunStatus,
  AgentSessionSummary,
  AgentStepItem,
  AgentToolTraceItem,
  AgentTranscriptEntry,
  AiAgentBackendApi,
  AiAgentLocationEvent,
  AiChangeSetFile,
  AiCheckpointItem,
  AiDiskFileSyncEvent,
  AiReviewFindingItem,
  AiTokenBudget,
  BackendAiChangeSet,
  CodebaseQaEntry,
  PendingBudgetExceeded,
  PendingPlanApproval,
  SandboxStatusDto,
} from './ai-agent.models';

export interface AiAgentMemoryProposer {
  proposeProjectMemory(proposal: MemoryProposal): void;
}

export interface AiAgentStatePort {
  readonly backend: AiAgentBackendApi | null;
  readonly aiAssistant: AiAgentMemoryProposer | null;
  readonly pendingMemoryProposals: WritableSignal<readonly MemoryProposal[]>;
  readonly workspaceRoot: WritableSignal<string>;
  readonly needsProviderSetup: WritableSignal<boolean>;
  readonly providers: WritableSignal<readonly ApiProviderConfig[]>;
  readonly compatibleAgentProviders: Signal<readonly ApiProviderConfig[]>;
  readonly discoveredModelsByProvider: WritableSignal<
    Readonly<Record<string, DiscoveredModelsResult>>
  >;
  readonly cliProviderNotice: WritableSignal<string | null>;
  readonly activeProviderId: WritableSignal<string | null>;
  readonly activeModel: WritableSignal<string | null>;
  readonly errorMessage: WritableSignal<string | null>;
  readonly acpAgents: WritableSignal<readonly AcpAgentDescriptor[]>;
  readonly acpRemoteAgents: WritableSignal<readonly AcpAgentDescriptor[]>;
  readonly allAcpAgents: Signal<readonly AcpAgentDescriptor[]>;
  readonly selectedAgentBackend: WritableSignal<string>;
  readonly isAcpAgentSelected: Signal<boolean>;
  readonly acpRegistrySettings: WritableSignal<AcpRegistrySettings>;
  readonly acpSessionInfo: WritableSignal<AcpSessionInfo | null>;
  readonly pendingAcpPermission: WritableSignal<AcpPermissionRequestDto | null>;
  readonly followAgent: WritableSignal<boolean>;
  readonly followLocationEvent: WritableSignal<AiAgentLocationEvent | null>;
  readonly diskFilesModified: WritableSignal<readonly AiDiskFileSyncEvent[]>;
  readonly acpAttachments: WritableSignal<readonly AcpPromptAttachment[]>;
  readonly agentContextBundle: Signal<ContextBundle>;
  readonly runStatus: WritableSignal<AgentRunStatus>;
  readonly agentMode: WritableSignal<AgentMode>;
  readonly planState: WritableSignal<AgentPlanState>;
  readonly pendingPlanApproval: WritableSignal<PendingPlanApproval | null>;
  readonly budgetConfig: WritableSignal<AgentBudgetConfig>;
  readonly budgetStatus: WritableSignal<AgentBudgetStatus | null>;
  readonly pendingBudgetExceeded: WritableSignal<PendingBudgetExceeded | null>;
  readonly transcript: WritableSignal<readonly AgentTranscriptEntry[]>;
  readonly streamingAssistantText: WritableSignal<string>;
  readonly streamingThinkingText: WritableSignal<string>;
  readonly streamingToolArgsByCallId: WritableSignal<
    Readonly<Record<string, { readonly toolName: string; readonly args: string }>>
  >;
  readonly sessions: WritableSignal<readonly AgentSessionSummary[]>;
  readonly activePersistedSessionId: WritableSignal<string | null>;
  readonly activeGoal: WritableSignal<string>;
  readonly approvalPolicy: WritableSignal<AgentApprovalPolicy>;
  readonly sandboxStatus: WritableSignal<SandboxStatusDto>;
  readonly commandAllowlist: WritableSignal<readonly string[]>;
  readonly effectiveApprovalPolicy: Signal<AgentApprovalPolicy>;
  readonly workspaceTrusted: WritableSignal<boolean>;
  readonly planSteps: WritableSignal<readonly AgentStepItem[]>;
  readonly toolTrace: WritableSignal<readonly AgentToolTraceItem[]>;
  readonly pendingApproval: Signal<AgentToolTraceItem | null>;
  readonly statusMessage: WritableSignal<string | null>;
  readonly changeSetFiles: WritableSignal<readonly AiChangeSetFile[]>;
  readonly checkpoints: WritableSignal<readonly AiCheckpointItem[]>;
  readonly reviewFindings: WritableSignal<readonly AiReviewFindingItem[]>;
  readonly qaHistory: WritableSignal<readonly CodebaseQaEntry[]>;
  readonly tokenBudget: WritableSignal<AiTokenBudget>;
  readonly activeManagedSessionId: WritableSignal<string | null>;
  readonly activeManagedSessionWorkspace: WritableSignal<string | null>;
  readonly managedFallbackApproval: WritableSignal<PendingSessionApproval | null>;

  getActiveSessionId(): string | null;
  setActiveSessionId(id: string | null): void;
  getLastBackendChangeSet(): BackendAiChangeSet | null;
  setLastBackendChangeSet(cs: BackendAiChangeSet | null): void;
  getActiveAcpSessionId(): string | null;
  setActiveAcpSessionId(id: string | null): void;
  getAcpTurnCounter(): number;
  incrementAcpTurnCounter(): number;
  nextId(prefix: string): string;
  nextSeq(): number;
  refreshSessions(): Promise<readonly AgentSessionSummary[]>;
  refreshAcpAgents(): Promise<readonly AcpAgentDescriptor[]>;
  startNewSession(): void;
  keepAll(): void;
  applyAcceptedChanges(): Promise<boolean>;
  createCheckpoint(label: string, filesAffected: number, goalSummary: string): AiCheckpointItem;
  restoreCheckpoint(checkpointId: string): boolean;
  exitManagedSession(): void;
}
