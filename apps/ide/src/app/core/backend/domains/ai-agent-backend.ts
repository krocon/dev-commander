import type { AiCodeReviewFinding as RawCodeReviewFinding } from '@dev-commander/tauri-adapters/ipc-types';
import {
  AcpAgentDescriptor,
  AcpConfigOption,
  AcpEvent,
  AcpPromptAttachment,
  AcpPromptTurnResult,
  AcpRegistrySettings,
  AcpSessionInfo,
  AcpStartSessionRequest,
  AgentApprovalPolicy,
  AgentBudgetConfig,
  AgentMode,
  AgentRollbackResult,
  AgentSessionGlobalSettings,
  AgentSessionHubEvent,
  AgentSessionSummary,
  AgentSessionsBackendApi,
  AiAgentBackendApi,
  CreateAgentSessionRequest,
  CreatePullRequestResult,
  InlineReviewCommentRequest,
  ManagedAgentSession,
  ManagedSessionSummary,
  SessionCreatePrRequest,
  SessionGateConfig,
  SessionGateSuiteResult,
  SessionIntegrationResult,
  SessionIntegrationStrategy,
  SessionReviewDiff,
  StartMultiAgentRequest,
  WorktreeDeletionReport,
  SandboxStatusDto,
  AiReviewFindingItem,
  AiReviewScope,
  ApiProviderConfig,
  BackendAgentCheckpoint,
  BackendAgentEvent,
  BackendAgentPlanStep,
  BackendAiChangeSet,
  PersistedAgentSession,
  ThinkingConfig,
  DiscoveredModelsResult,
  ContextBundle,
  LiveAgentRunResult,
} from '@dev-commander/ide-workbench/tokens';
import { createIpcChannel, invokeCommand, isDesktopRuntime } from '../ipc';

export class TauriAiAgentBackend implements AiAgentBackendApi {
  async listProviders(): Promise<readonly ApiProviderConfig[]> {
    try {
      return await invokeCommand<ApiProviderConfig[]>('ai_list_providers');
    } catch {
      return [];
    }
  }

  async discoverModels(
    providerId: string,
    forceRefresh = false,
  ): Promise<DiscoveredModelsResult | null> {
    try {
      const result = await invokeCommand<DiscoveredModelsResult | null>('ai_discover_models', {
        providerId,
        forceRefresh,
      });
      if (result && typeof result === 'object' && Array.isArray(result.models)) {
        return result;
      }
      return null;
    } catch {
      return null;
    }
  }

  async getSandboxStatus(): Promise<SandboxStatusDto | null> {
    try {
      const result = await invokeCommand<SandboxStatusDto>('ai_sandbox_status', {});
      if (result && typeof result === 'object' && typeof result.available === 'boolean') {
        return result;
      }
      return null;
    } catch {
      return null;
    }
  }

  async runAgent(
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
      readonly extraContext?: ContextBundle | null;
    },
    onEvent: (event: BackendAgentEvent) => void,
  ): Promise<LiveAgentRunResult> {
    const channel = createIpcChannel<BackendAgentEvent>((ev) => onEvent(ev));
    return invokeCommand<LiveAgentRunResult>('ai_agent_run', {
      sessionId: request.sessionId,
      workspaceRoot: request.workspaceRoot,
      goal: request.goal,
      providerId: request.providerId ?? null,
      model: request.model ?? null,
      approvalPolicy: request.approvalPolicy,
      commandAllowlist: request.commandAllowlist ?? null,
      maxTokens: request.maxTokens ?? null,
      mode: request.mode ?? null,
      resumeSessionId: request.resumeSessionId ?? null,
      budget: request.budget ?? null,
      thinking: request.thinking ?? null,
      extraContext: request.extraContext ?? null,
      onEvent: channel,
    });
  }

  async respondApproval(sessionId: string, callId: string, approved: boolean): Promise<boolean> {
    return invokeCommand<boolean>('ai_agent_respond_approval', { sessionId, callId, approved });
  }

  async respondPlan(
    sessionId: string,
    action: 'approve' | 'revise' | 'reject',
    feedback?: string | null,
    modifiedSteps?: readonly BackendAgentPlanStep[] | null,
  ): Promise<boolean> {
    return invokeCommand<boolean>('ai_agent_respond_plan', {
      sessionId,
      action,
      feedback: feedback ?? null,
      modifiedSteps: modifiedSteps ?? null,
    });
  }

  async respondBudget(
    sessionId: string,
    continueRun: boolean,
    addTokens?: number | null,
    addCostUsd?: number | null,
    addDurationSecs?: number | null,
  ): Promise<boolean> {
    return invokeCommand<boolean>('ai_agent_respond_budget', {
      sessionId,
      continueRun,
      addTokens: addTokens ?? null,
      addCostUsd: addCostUsd ?? null,
      addDurationSecs: addDurationSecs ?? null,
    });
  }

  async cancelAgent(sessionId: string): Promise<boolean> {
    return invokeCommand<boolean>('ai_agent_cancel', { sessionId });
  }

  async applyChangeSet(
    workspaceRoot: string,
    changeSet: BackendAiChangeSet,
    checkpointLabel?: string | null,
    sessionId?: string | null,
    messageId?: string | null,
  ): Promise<BackendAgentCheckpoint> {
    return invokeCommand<BackendAgentCheckpoint>('ai_agent_apply_changeset', {
      workspaceRoot,
      changeSet,
      checkpointLabel: checkpointLabel ?? null,
      sessionId: sessionId ?? null,
      messageId: messageId ?? null,
    });
  }

  async restoreCheckpoint(workspaceRoot: string, checkpointId: string): Promise<number> {
    return invokeCommand<number>('ai_agent_restore_checkpoint', { workspaceRoot, checkpointId });
  }

  async listSessions(workspaceRoot: string): Promise<readonly AgentSessionSummary[]> {
    return invokeCommand<AgentSessionSummary[]>('ai_agent_list_sessions', { workspaceRoot });
  }

  async loadSession(workspaceRoot: string, sessionId: string): Promise<PersistedAgentSession> {
    return invokeCommand<PersistedAgentSession>('ai_agent_load_session', {
      workspaceRoot,
      sessionId,
    });
  }

  async deleteSession(workspaceRoot: string, sessionId: string): Promise<boolean> {
    return invokeCommand<boolean>('ai_agent_delete_session', { workspaceRoot, sessionId });
  }

  async rollbackToCheckpoint(
    workspaceRoot: string,
    checkpointId: string,
    sessionId?: string | null,
  ): Promise<AgentRollbackResult> {
    return invokeCommand<AgentRollbackResult>('ai_agent_rollback_to_checkpoint', {
      workspaceRoot,
      checkpointId,
      sessionId: sessionId ?? null,
    });
  }

  async runCodeReview(request: {
    readonly workspaceRoot: string;
    readonly scope: AiReviewScope;
    readonly filePath?: string | null;
    readonly diffOrCode?: string | null;
    readonly providerId?: string | null;
    readonly model?: string | null;
  }): Promise<readonly AiReviewFindingItem[]> {
    const raw = await invokeCommand<RawCodeReviewFinding[]>('ai_code_review_live', {
      workspaceRoot: request.workspaceRoot,
      scope: request.scope,
      filePath: request.filePath ?? null,
      diffOrCode: request.diffOrCode ?? null,
      providerId: request.providerId ?? null,
      model: request.model ?? null,
    });
    const base = request.workspaceRoot.replace(/\/$/, '');
    return raw.map((item) => ({
      id: item.id,
      filePath: item.filePath.startsWith('/') ? item.filePath : `${base}/${item.filePath}`,
      relPath: item.filePath,
      line: item.line,
      category: item.category,
      severity: item.severity,
      title: item.title,
      description: item.message,
      suggestedFix: item.suggestedFix ?? '',
      status: item.dismissed ? 'dismissed' : 'open',
    }));
  }

  async askCodebase(request: {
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
  }> {
    return invokeCommand('ai_codebase_qa_live', {
      workspaceRoot: request.workspaceRoot,
      question: request.question,
      maxTokens: request.maxTokens ?? null,
      providerId: request.providerId ?? null,
      model: request.model ?? null,
    });
  }

  async generateDocsLive(request: {
    readonly code: string;
    readonly language: string;
    readonly symbolName: string;
    readonly providerId?: string | null;
    readonly model?: string | null;
    readonly workspaceRoot?: string | null;
  }): Promise<string> {
    return invokeCommand<string>('ai_generate_docs_live', {
      code: request.code,
      language: request.language,
      symbolName: request.symbolName,
      providerId: request.providerId ?? null,
      model: request.model ?? null,
      workspaceRoot: request.workspaceRoot ?? null,
    });
  }

  async listAcpAgents(workspaceRoot?: string | null): Promise<readonly AcpAgentDescriptor[]> {
    return invokeCommand<AcpAgentDescriptor[]>('acp_list_agents', {
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  async loadAcpRegistrySettings(): Promise<AcpRegistrySettings> {
    return invokeCommand<AcpRegistrySettings>('acp_load_registry_settings', {});
  }

  async saveAcpRegistrySettings(settings: AcpRegistrySettings): Promise<AcpRegistrySettings> {
    return invokeCommand<AcpRegistrySettings>('acp_save_registry_settings', { settings });
  }

  async fetchAcpPublicRegistry(
    registryUrl?: string | null,
    workspaceRoot?: string | null,
  ): Promise<readonly AcpAgentDescriptor[]> {
    return invokeCommand<AcpAgentDescriptor[]>('acp_fetch_public_registry', {
      registryUrl: registryUrl ?? null,
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  async startAcpSession(
    sessionId: string,
    request: AcpStartSessionRequest,
    onEvent: (event: AcpEvent) => void,
  ): Promise<AcpSessionInfo> {
    const channel = createIpcChannel<AcpEvent>((ev) => onEvent(ev));
    return invokeCommand<AcpSessionInfo>('acp_start_session', {
      sessionId,
      request,
      onEvent: channel,
    });
  }

  async sendAcpPrompt(
    sessionId: string,
    prompt: string,
    attachments?: readonly AcpPromptAttachment[] | null,
  ): Promise<AcpPromptTurnResult> {
    return invokeCommand<AcpPromptTurnResult>('acp_send_prompt', {
      sessionId,
      prompt,
      attachments: attachments ?? null,
    });
  }

  async cancelAcpPrompt(sessionId: string): Promise<boolean> {
    return invokeCommand<boolean>('acp_cancel_prompt', { sessionId });
  }

  async respondAcpPermission(
    sessionId: string,
    requestId: string,
    optionId: string | null,
    cancelled: boolean,
  ): Promise<boolean> {
    return invokeCommand<boolean>('acp_respond_permission', {
      sessionId,
      requestId,
      optionId,
      cancelled,
    });
  }

  async setAcpMode(sessionId: string, modeId: string): Promise<AcpSessionInfo> {
    return invokeCommand<AcpSessionInfo>('acp_set_mode', { sessionId, modeId });
  }

  async setAcpConfigOption(
    sessionId: string,
    configId: string,
    value: string,
    isBoolean?: boolean | null,
  ): Promise<readonly AcpConfigOption[]> {
    return invokeCommand<AcpConfigOption[]>('acp_set_config_option', {
      sessionId,
      configId,
      value,
      isBoolean: isBoolean ?? null,
    });
  }

  async stopAcpSession(sessionId: string): Promise<boolean> {
    return invokeCommand<boolean>('acp_stop_session', { sessionId });
  }

  async restartAcpSession(
    sessionId: string,
    onEvent: (event: AcpEvent) => void,
  ): Promise<AcpSessionInfo> {
    const channel = createIpcChannel<AcpEvent>((ev) => onEvent(ev));
    return invokeCommand<AcpSessionInfo>('acp_restart_session', {
      sessionId,
      onEvent: channel,
    });
  }
}

export function createAiAgentBackend(): AiAgentBackendApi | null {
  return isDesktopRuntime() ? new TauriAiAgentBackend() : null;
}

export class TauriAgentSessionsBackend implements AgentSessionsBackendApi {
  async getSettings(): Promise<AgentSessionGlobalSettings> {
    return invokeCommand<AgentSessionGlobalSettings>('agent_session_get_settings', {});
  }

  async saveSettings(settings: AgentSessionGlobalSettings): Promise<AgentSessionGlobalSettings> {
    return invokeCommand<AgentSessionGlobalSettings>('agent_session_save_settings', { settings });
  }

  async listSessions(
    workspaceRoot: string,
    includeArchived = false,
  ): Promise<readonly ManagedSessionSummary[]> {
    return invokeCommand<ManagedSessionSummary[]>('agent_session_list', {
      workspaceRoot,
      includeArchived,
    });
  }

  async getSession(workspaceRoot: string, sessionId: string): Promise<ManagedAgentSession> {
    return invokeCommand<ManagedAgentSession>('agent_session_get', { workspaceRoot, sessionId });
  }

  async subscribeEvents(onEvent: (event: AgentSessionHubEvent) => void): Promise<void> {
    const channel = createIpcChannel<AgentSessionHubEvent>((ev) => onEvent(ev));
    await invokeCommand<void>('agent_session_subscribe_events', { onEvent: channel });
  }

  async createAndStart(request: CreateAgentSessionRequest): Promise<ManagedAgentSession> {
    return invokeCommand<ManagedAgentSession>('agent_session_create_and_start', { request });
  }

  async startMultiAgent(request: StartMultiAgentRequest): Promise<readonly ManagedAgentSession[]> {
    return invokeCommand<ManagedAgentSession[]>('agent_session_start_multi', { request });
  }

  async sendPrompt(
    workspaceRoot: string,
    sessionId: string,
    prompt: string,
  ): Promise<ManagedAgentSession> {
    return invokeCommand<ManagedAgentSession>('agent_session_send_prompt', {
      workspaceRoot,
      sessionId,
      prompt,
    });
  }

  async stopSession(workspaceRoot: string, sessionId: string): Promise<ManagedAgentSession> {
    return invokeCommand<ManagedAgentSession>('agent_session_stop', { workspaceRoot, sessionId });
  }

  async resumeSession(
    workspaceRoot: string,
    sessionId: string,
    prompt?: string | null,
  ): Promise<ManagedAgentSession> {
    return invokeCommand<ManagedAgentSession>('agent_session_resume', {
      workspaceRoot,
      sessionId,
      prompt: prompt ?? null,
    });
  }

  async duplicateSession(
    workspaceRoot: string,
    sessionId: string,
    autoStart = false,
  ): Promise<ManagedAgentSession> {
    return invokeCommand<ManagedAgentSession>('agent_session_duplicate', {
      workspaceRoot,
      sessionId,
      autoStart,
    });
  }

  async archiveSession(
    workspaceRoot: string,
    sessionId: string,
    archived: boolean,
  ): Promise<ManagedAgentSession> {
    return invokeCommand<ManagedAgentSession>('agent_session_archive', {
      workspaceRoot,
      sessionId,
      archived,
    });
  }

  async deleteWorktree(
    workspaceRoot: string,
    sessionId: string,
    deleteBranch: boolean,
    force: boolean,
  ): Promise<WorktreeDeletionReport> {
    return invokeCommand<WorktreeDeletionReport>('agent_session_delete_worktree', {
      workspaceRoot,
      sessionId,
      deleteBranch,
      force,
    });
  }

  async getReviewDiff(workspaceRoot: string, sessionId: string): Promise<SessionReviewDiff> {
    return invokeCommand<SessionReviewDiff>('agent_session_get_review_diff', {
      workspaceRoot,
      sessionId,
    });
  }

  async applyReviewDecision(
    workspaceRoot: string,
    sessionId: string,
    filePath: string,
    hunkId: string | null,
    decision: 'accept' | 'reject',
  ): Promise<SessionReviewDiff> {
    return invokeCommand<SessionReviewDiff>('agent_session_apply_review_decision', {
      workspaceRoot,
      sessionId,
      filePath,
      hunkId,
      decision,
    });
  }

  async sendInlineComment(request: InlineReviewCommentRequest): Promise<ManagedAgentSession> {
    return invokeCommand<ManagedAgentSession>('agent_session_send_inline_comment', { request });
  }

  async runGates(
    workspaceRoot: string,
    sessionId: string,
    gates: SessionGateConfig,
  ): Promise<SessionGateSuiteResult> {
    return invokeCommand<SessionGateSuiteResult>('agent_session_run_gates', {
      workspaceRoot,
      sessionId,
      gates,
    });
  }

  async integrate(
    workspaceRoot: string,
    sessionId: string,
    strategy: SessionIntegrationStrategy,
    commitMessage?: string | null,
  ): Promise<SessionIntegrationResult> {
    return invokeCommand<SessionIntegrationResult>('agent_session_integrate', {
      workspaceRoot,
      sessionId,
      strategy,
      commitMessage: commitMessage ?? null,
    });
  }

  async createPullRequest(request: SessionCreatePrRequest): Promise<CreatePullRequestResult> {
    return invokeCommand<CreatePullRequestResult>('agent_session_create_pr', { request });
  }

  async respondToolApproval(
    sessionId: string,
    callId: string,
    approved: boolean,
  ): Promise<boolean> {
    return invokeCommand<boolean>('ai_agent_respond_approval', {
      sessionId,
      callId,
      approved,
    });
  }

  async respondPlanApproval(
    sessionId: string,
    action: 'approve' | 'revise' | 'reject',
    feedback?: string | null,
  ): Promise<boolean> {
    return invokeCommand<boolean>('ai_agent_respond_plan', {
      sessionId,
      action,
      feedback: feedback ?? null,
      modifiedSteps: null,
    });
  }

  async respondBudgetApproval(sessionId: string, continueRun: boolean): Promise<boolean> {
    return invokeCommand<boolean>('ai_agent_respond_budget', {
      sessionId,
      continueRun,
      addTokens: null,
      addCostUsd: null,
      addDurationSecs: null,
    });
  }

  async respondAcpPermission(
    sessionId: string,
    requestId: string,
    optionId: string | null,
    cancelled: boolean,
  ): Promise<boolean> {
    return invokeCommand<boolean>('acp_respond_permission', {
      sessionId,
      requestId,
      optionId,
      cancelled,
    });
  }
}

export function createAgentSessionsBackend(): AgentSessionsBackendApi | null {
  return isDesktopRuntime() ? new TauriAgentSessionsBackend() : null;
}
