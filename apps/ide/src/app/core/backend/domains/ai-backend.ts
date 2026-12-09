import { BrowserAiBackendFake } from '@dev-commander/ide-workbench/ai-in-memory';
import {
  AiBackendApi,
  ChatSearchHit,
  ContextItem,
  MentionCandidate,
  MentionKind,
  PersistedChatSession,
  PersistedChatSessionSummary,
  ProjectMemoryNote,
  ResolveMentionRequest,
  ResolvedRulesReport,
  SaveProjectMemoryRequest,
  UserRuleEntry,
  AiSendChatRequest,
  AiStreamChunk,
  ApiProviderConfig,
  DiscoveredModelsResult,
  ClaudeLoginMode,
  CliAgentProfile,
  CliAuthStatus,
  ContextBundle,
  InlineCodeProposal,
  InlineCodeRequest,
  InlineCompletionMode,
  InlineCompletionRequest,
  InlineCompletionResponse,
  InlineCompletionStatusDto,
  InlineEditStreamEvent,
  LocalFimModelInfo,
  NextEditRequest,
  NextEditResponse,
  StreamInlineEditRequest,
  TerminalErrorFixResult,
  ExternalMcpImportCandidate,
  IdeMcpCallLogEntry,
  IdeMcpClientConfigSnippet,
  IdeMcpServerConfig,
  IdeMcpServerEvent,
  IdeMcpServerStatus,
  McpClientEvent,
  McpClientSnippetKind,
  McpElicitationResponse,
  McpIdeToolDescriptor,
  McpOAuthStartResult,
  McpPromptGetResult,
  McpPromptInfo,
  McpResourceContent,
  McpResourceInfo,
  McpServerConfig,
  McpServerStatus,
  McpToolCallResult,
  McpToolInfo,
  ProjectMcpServerEntry,
} from '@dev-commander/ide-workbench/tokens';
import { createIpcChannel, invokeCommand, isDesktopRuntime } from '../ipc';

export class TauriAiBackend implements AiBackendApi {
  private streamSeq = 0;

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

  async saveProviders(
    providers: readonly ApiProviderConfig[],
  ): Promise<readonly ApiProviderConfig[]> {
    return invokeCommand<ApiProviderConfig[]>('ai_save_providers', { providers });
  }

  async setProviderApiKey(
    providerId: string,
    apiKey: string,
  ): Promise<readonly ApiProviderConfig[]> {
    return invokeCommand<ApiProviderConfig[]>('ai_set_provider_api_key', {
      providerId,
      apiKey,
    });
  }

  async deleteProviderApiKey(providerId: string): Promise<readonly ApiProviderConfig[]> {
    return invokeCommand<ApiProviderConfig[]>('ai_delete_provider_api_key', { providerId });
  }

  async getClaudeAuthStatus(): Promise<CliAuthStatus> {
    return invokeCommand<CliAuthStatus>('ai_claude_auth_status');
  }

  async loginClaudeAuth(mode: ClaudeLoginMode = 'claudeAi'): Promise<CliAuthStatus> {
    return invokeCommand<CliAuthStatus>('ai_claude_auth_login', { mode });
  }

  async cancelClaudeAuthLogin(): Promise<boolean> {
    return invokeCommand<boolean>('ai_claude_auth_cancel');
  }

  async logoutClaudeAuth(): Promise<CliAuthStatus> {
    return invokeCommand<CliAuthStatus>('ai_claude_auth_logout');
  }

  async detectCliAgents(): Promise<readonly CliAgentProfile[]> {
    try {
      return await invokeCommand<CliAgentProfile[]>('ai_detect_cli_agents');
    } catch {
      return [];
    }
  }

  async collectProjectRules(workspaceRoot: string): Promise<ContextBundle> {
    return invokeCommand<ContextBundle>('ai_collect_project_rules', { workspaceRoot });
  }

  async streamChat(
    request: AiSendChatRequest,
    onChunk: (chunk: AiStreamChunk) => void,
    signal?: AbortSignal,
  ): Promise<void> {
    this.streamSeq += 1;
    const streamId = `ai-stream-${Date.now()}-${this.streamSeq}`;
    const channel = createIpcChannel<AiStreamChunk>((chunk) => onChunk(chunk));

    const onAbort = (): void => {
      void invokeCommand<boolean>('ai_cancel_stream', { streamId }).catch(() => undefined);
    };
    if (signal) {
      if (signal.aborted) {
        onChunk({ deltaText: '', done: true, finishReason: 'cancelled', usageTokens: null });
        return;
      }
      signal.addEventListener('abort', onAbort, { once: true });
    }

    try {
      await invokeCommand<unknown>('ai_stream_chat', {
        streamId,
        providerId: request.providerId,
        model: request.model,
        messages: request.messages,
        context: request.context,
        workspaceRoot: request.workspaceRoot ?? null,
        systemPrompt: request.systemPrompt ?? null,
        thinking: request.thinking ?? null,
        enableReadTools: request.enableReadTools ?? true,
        onChunk: channel,
      });
    } finally {
      signal?.removeEventListener('abort', onAbort);
    }
  }

  async generateInlineCode(request: InlineCodeRequest): Promise<InlineCodeProposal> {
    return invokeCommand<InlineCodeProposal>('ai_generate_inline_code', {
      providerId: request.providerId,
      model: request.model,
      filePath: request.filePath,
      language: request.language,
      originalCode: request.originalCode,
      prompt: request.prompt,
      previousProposal: request.previousProposal ?? null,
      workspaceRoot: request.workspaceRoot ?? null,
    });
  }

  async requestInlineCompletion(
    request: InlineCompletionRequest,
    signal?: AbortSignal,
  ): Promise<InlineCompletionResponse> {
    if (signal?.aborted) {
      return {
        requestId: request.requestId,
        candidates: [],
        cancelled: true,
        fromCache: false,
        excludedByIgnore: false,
        redactedSecrets: 0,
        latencyMs: 0,
      };
    }

    const onAbort = (): void => {
      void this.cancelInlineCompletion(request.requestId);
    };
    signal?.addEventListener('abort', onAbort, { once: true });

    try {
      return await invokeCommand<InlineCompletionResponse>('ai_inline_completion', {
        request: {
          requestId: request.requestId,
          bufferId: request.bufferId ?? request.filePath,
          filePath: request.filePath,
          language: request.language,
          prefix: request.prefix,
          suffix: request.suffix,
          mode: request.mode ?? 'localFim',
          multiline: request.multiline ?? true,
          maxCandidates: request.maxCandidates ?? 1,
          model: request.model ?? null,
          providerId: request.providerId ?? null,
          baseUrl: request.baseUrl ?? null,
          workspaceRoot: request.workspaceRoot ?? null,
          openTabs: request.openTabs ?? [],
          recentEdits: request.recentEdits ?? [],
          imports: request.imports ?? [],
          indexSignatures: request.indexSignatures ?? [],
        },
      });
    } finally {
      signal?.removeEventListener('abort', onAbort);
    }
  }

  async cancelInlineCompletion(requestId: string): Promise<void> {
    await invokeCommand<void>('ai_cancel_inline_completion', { requestId });
  }

  async detectLocalFimModels(baseUrl?: string | null): Promise<readonly LocalFimModelInfo[]> {
    try {
      return await invokeCommand<LocalFimModelInfo[]>('ai_detect_local_fim_models', {
        baseUrl: baseUrl ?? null,
      });
    } catch {
      return [];
    }
  }

  async getInlineCompletionStatus(
    configuredMode: InlineCompletionMode,
    cloudOptInAccepted: boolean,
    localBaseUrl?: string | null,
    configuredLocalModel?: string | null,
  ): Promise<InlineCompletionStatusDto> {
    return invokeCommand<InlineCompletionStatusDto>('ai_inline_completion_status', {
      configuredMode,
      cloudOptInAccepted,
      localBaseUrl: localBaseUrl ?? null,
      configuredLocalModel: configuredLocalModel ?? null,
    });
  }

  async predictNextEdit(request: NextEditRequest): Promise<NextEditResponse> {
    return invokeCommand<NextEditResponse>('ai_next_edit_predict', {
      request: {
        requestId: request.requestId,
        bufferId: request.bufferId,
        filePath: request.filePath,
        language: request.language,
        documentVersion: request.documentVersion,
        caretLine: request.caretLine,
        caretColumn: request.caretColumn,
        windowStartLine: request.windowStartLine ?? 1,
        documentWindow: request.documentWindow,
        recentEdits: request.recentEdits ?? [],
        openFiles: request.openFiles ?? [],
        mode: request.mode ?? 'disabled',
        model: request.model ?? null,
        providerId: request.providerId ?? null,
        baseUrl: request.baseUrl ?? null,
        workspaceRoot: request.workspaceRoot ?? null,
      },
    });
  }

  async streamInlineEdit(
    request: StreamInlineEditRequest,
    onEvent: (event: InlineEditStreamEvent) => void,
    signal?: AbortSignal,
  ): Promise<InlineCodeProposal> {
    const streamId =
      request.streamId ?? `inline-edit-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
    const channel = createIpcChannel<InlineEditStreamEvent>((ev) => {
      onEvent(ev);
    });
    const onAbort = (): void => {
      void invokeCommand<boolean>('ai_cancel_stream', { streamId }).catch(() => undefined);
    };
    signal?.addEventListener('abort', onAbort, { once: true });
    try {
      return await invokeCommand<InlineCodeProposal>('ai_stream_inline_edit', {
        streamId,
        providerId: request.providerId ?? null,
        model: request.model ?? null,
        filePath: request.filePath,
        language: request.language,
        originalCode: request.originalCode,
        prompt: request.prompt,
        scopeMode: request.scopeMode ?? 'selection',
        enclosingNodeKind: request.enclosingNodeKind ?? null,
        surroundingPrefix: request.surroundingPrefix ?? null,
        surroundingSuffix: request.surroundingSuffix ?? null,
        conversationHistory: request.conversationHistory ?? [],
        extraContext: request.extraContext ?? null,
        workspaceRoot: request.workspaceRoot ?? null,
        onEvent: channel,
      });
    } finally {
      signal?.removeEventListener('abort', onAbort);
    }
  }

  async explainAndFixTerminalOutput(request: {
    readonly selectedOutput: string;
    readonly lastCommand?: string | null;
    readonly exitCode?: number | null;
    readonly shell: string;
    readonly os: string;
    readonly cwd?: string | null;
    readonly providerId?: string | null;
    readonly model?: string | null;
  }): Promise<TerminalErrorFixResult> {
    return invokeCommand<TerminalErrorFixResult>('ai_terminal_explain_and_fix', {
      selectedOutput: request.selectedOutput,
      lastCommand: request.lastCommand ?? null,
      exitCode: request.exitCode ?? null,
      shell: request.shell,
      os: request.os,
      cwd: request.cwd ?? null,
      providerId: request.providerId ?? null,
      model: request.model ?? null,
    });
  }

  async loadMcpServers(): Promise<readonly McpServerConfig[]> {
    try {
      return await invokeCommand<McpServerConfig[]>('ai_load_mcp_servers');
    } catch {
      return [];
    }
  }

  async saveMcpServers(servers: readonly McpServerConfig[]): Promise<readonly McpServerConfig[]> {
    await invokeCommand<void>('ai_save_mcp_servers', { servers });
    return servers;
  }

  async listExposedIdeTools(optIn: boolean): Promise<readonly McpIdeToolDescriptor[]> {
    try {
      return await invokeCommand<McpIdeToolDescriptor[]>('ai_list_exposed_mcp_tools', { optIn });
    } catch {
      return [];
    }
  }

  async startMcpServer(serverId: string, workspaceRoot: string): Promise<McpServerStatus> {
    return invokeCommand<McpServerStatus>('mcp_start_server', { serverId, workspaceRoot });
  }

  async stopMcpServer(serverId: string): Promise<void> {
    await invokeCommand<void>('mcp_stop_server', { serverId });
  }

  async listMcpStatuses(): Promise<readonly McpServerStatus[]> {
    try {
      return await invokeCommand<McpServerStatus[]>('mcp_server_statuses');
    } catch {
      return [];
    }
  }

  async listMcpTools(serverId: string): Promise<readonly McpToolInfo[]> {
    return invokeCommand<McpToolInfo[]>('mcp_list_tools', { serverId });
  }

  async callMcpTool(
    serverId: string,
    toolName: string,
    args: Record<string, unknown>,
    workspaceRoot: string,
  ): Promise<McpToolCallResult> {
    return invokeCommand<McpToolCallResult>('mcp_call_tool', {
      serverId,
      toolName,
      arguments: args,
      workspaceRoot,
    });
  }

  async listMcpResources(serverId: string): Promise<readonly McpResourceInfo[]> {
    return invokeCommand<McpResourceInfo[]>('mcp_list_resources', { serverId });
  }

  async readMcpResource(
    serverId: string,
    uri: string,
    workspaceRoot: string,
  ): Promise<McpResourceContent> {
    return invokeCommand<McpResourceContent>('mcp_read_resource', {
      serverId,
      uri,
      workspaceRoot,
    });
  }

  async listMcpPrompts(serverId: string): Promise<readonly McpPromptInfo[]> {
    return invokeCommand<McpPromptInfo[]>('mcp_list_prompts', { serverId });
  }

  async getMcpPrompt(
    serverId: string,
    name: string,
    args: Record<string, unknown>,
    workspaceRoot: string,
  ): Promise<McpPromptGetResult> {
    return invokeCommand<McpPromptGetResult>('mcp_get_prompt', {
      serverId,
      name,
      arguments: args,
      workspaceRoot,
    });
  }

  async subscribeMcpClientEvents(onEvent: (event: McpClientEvent) => void): Promise<void> {
    const channel = createIpcChannel<McpClientEvent>((event) => onEvent(event));
    await invokeCommand<void>('mcp_subscribe_client_events', { onEvent: channel });
  }

  async respondMcpElicitation(
    requestId: string,
    response: McpElicitationResponse,
  ): Promise<boolean> {
    return invokeCommand<boolean>('mcp_respond_elicitation', { requestId, response });
  }

  async startMcpOAuth(serverId: string, workspaceRoot: string): Promise<McpOAuthStartResult> {
    return invokeCommand<McpOAuthStartResult>('mcp_oauth_start', { serverId, workspaceRoot });
  }

  async logoutMcpOAuth(serverId: string): Promise<boolean> {
    return invokeCommand<boolean>('mcp_oauth_logout', { serverId });
  }

  async discoverProjectMcpServers(
    workspaceRoot: string,
  ): Promise<readonly ProjectMcpServerEntry[]> {
    return invokeCommand<ProjectMcpServerEntry[]>('mcp_discover_project_servers', {
      workspaceRoot,
    });
  }

  async approveProjectMcpServer(
    workspaceRoot: string,
    serverId: string,
    signatureSha256: string,
  ): Promise<boolean> {
    return invokeCommand<boolean>('mcp_approve_project_server', {
      workspaceRoot,
      serverId,
      signatureSha256,
    });
  }

  async scanExternalMcpImports(): Promise<readonly ExternalMcpImportCandidate[]> {
    return invokeCommand<ExternalMcpImportCandidate[]>('mcp_scan_external_imports');
  }

  async importExternalMcpServers(
    candidates: readonly McpServerConfig[],
  ): Promise<readonly McpServerConfig[]> {
    return invokeCommand<McpServerConfig[]>('mcp_import_external_servers', { candidates });
  }

  async getIdeMcpServerStatus(): Promise<IdeMcpServerStatus> {
    return invokeCommand<IdeMcpServerStatus>('mcp_ide_server_status');
  }

  async startIdeMcpServer(config?: IdeMcpServerConfig): Promise<IdeMcpServerStatus> {
    return invokeCommand<IdeMcpServerStatus>('mcp_ide_server_start', { config: config ?? null });
  }

  async stopIdeMcpServer(): Promise<IdeMcpServerStatus> {
    return invokeCommand<IdeMcpServerStatus>('mcp_ide_server_stop');
  }

  async setIdeMcpServerWriteTools(enabled: boolean): Promise<IdeMcpServerStatus> {
    return invokeCommand<IdeMcpServerStatus>('mcp_ide_server_set_write_tools', { enabled });
  }

  async subscribeIdeMcpServerEvents(
    onEvent: (event: IdeMcpServerEvent) => void,
  ): Promise<IdeMcpServerStatus> {
    const channel = createIpcChannel<IdeMcpServerEvent>((event) => onEvent(event));
    return invokeCommand<IdeMcpServerStatus>('mcp_ide_server_subscribe', { onEvent: channel });
  }

  async getIdeMcpServerCallLog(): Promise<readonly IdeMcpCallLogEntry[]> {
    return invokeCommand<IdeMcpCallLogEntry[]>('mcp_ide_server_call_log');
  }

  async respondIdeMcpApproval(requestId: string, approved: boolean): Promise<boolean> {
    return invokeCommand<boolean>('mcp_ide_server_respond_approval', { requestId, approved });
  }

  async getIdeMcpClientConfigSnippet(
    clientKind: McpClientSnippetKind,
  ): Promise<IdeMcpClientConfigSnippet> {
    return invokeCommand<IdeMcpClientConfigSnippet>('mcp_ide_server_client_config', {
      clientKind,
    });
  }

  async resolveMention(
    workspaceRoot: string | null,
    request: ResolveMentionRequest,
  ): Promise<ContextItem> {
    return invokeCommand<ContextItem>('ai_resolve_mention', {
      workspaceRoot,
      request,
    });
  }

  async listMentionCandidates(
    workspaceRoot: string | null,
    kind: MentionKind,
    query: string,
    limit = 20,
  ): Promise<readonly MentionCandidate[]> {
    return invokeCommand<MentionCandidate[]>('ai_list_mention_candidates', {
      workspaceRoot,
      kind,
      query,
      limit,
    });
  }

  async resolveEffectiveRules(
    workspaceRoot: string | null,
    referencedPaths: readonly string[],
  ): Promise<ResolvedRulesReport> {
    return invokeCommand<ResolvedRulesReport>('ai_resolve_effective_rules', {
      workspaceRoot,
      referencedPaths,
    });
  }

  async loadUserRules(): Promise<readonly UserRuleEntry[]> {
    return invokeCommand<UserRuleEntry[]>('ai_load_user_rules');
  }

  async saveUserRules(rules: readonly UserRuleEntry[]): Promise<readonly UserRuleEntry[]> {
    return invokeCommand<UserRuleEntry[]>('ai_save_user_rules', { rules });
  }

  async listChatSessions(
    workspaceRoot: string | null,
    limit = 100,
  ): Promise<readonly PersistedChatSessionSummary[]> {
    return invokeCommand<PersistedChatSessionSummary[]>('ai_chat_list_sessions', {
      workspaceRoot,
      limit,
    });
  }

  async loadChatSession(
    workspaceRoot: string | null,
    sessionId: string,
  ): Promise<PersistedChatSession | null> {
    return invokeCommand<PersistedChatSession | null>('ai_chat_load_session', {
      workspaceRoot,
      sessionId,
    });
  }

  async saveChatSession(
    workspaceRoot: string | null,
    session: PersistedChatSession,
  ): Promise<PersistedChatSessionSummary> {
    return invokeCommand<PersistedChatSessionSummary>('ai_chat_save_session', {
      workspaceRoot,
      session,
    });
  }

  async deleteChatSession(workspaceRoot: string | null, sessionId: string): Promise<boolean> {
    return invokeCommand<boolean>('ai_chat_delete_session', {
      workspaceRoot,
      sessionId,
    });
  }

  async searchChatSessions(
    workspaceRoot: string | null,
    query: string,
    limit = 30,
  ): Promise<readonly ChatSearchHit[]> {
    return invokeCommand<ChatSearchHit[]>('ai_chat_search_sessions', {
      workspaceRoot,
      query,
      limit,
    });
  }

  async listProjectMemories(workspaceRoot: string): Promise<readonly ProjectMemoryNote[]> {
    return invokeCommand<ProjectMemoryNote[]>('ai_memory_list', { workspaceRoot });
  }

  async saveProjectMemory(
    workspaceRoot: string,
    request: SaveProjectMemoryRequest,
  ): Promise<ProjectMemoryNote> {
    return invokeCommand<ProjectMemoryNote>('ai_memory_save', { workspaceRoot, request });
  }

  async deleteProjectMemory(workspaceRoot: string, slug: string): Promise<boolean> {
    return invokeCommand<boolean>('ai_memory_delete', { workspaceRoot, slug });
  }
}

/**
 * Direct Tauri IPC implementation of `AiAgentBackendApi` backed by Rust `crates/dc-ai`
 * (live multi-step tool-calling agent, atomic checkpoint apply/rollback, live Code Review,
 * and `dc-index`-grounded Codebase Q&A).
 */

export function createAiBackend(): AiBackendApi {
  return isDesktopRuntime() ? new TauriAiBackend() : new BrowserAiBackendFake();
}
