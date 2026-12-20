import { WorkbenchServiceRegistry } from '../runtime/lazy-service-registry';
import { Injectable, inject } from '@angular/core';
import {
  AI_BACKEND_API,
  AiChatSession,
  ChatMessage,
  ChatSearchHit,
  ClaudeLoginMode,
  CliAgentLaunchRequest,
  CliAgentMode,
  CliAgentProfile,
  CliAuthStatus,
  ContextItem,
  ContextItemKind,
  DiscoveredModelsResult,
  ExternalMcpImportCandidate,
  IdeMcpClientConfigSnippet,
  IdeMcpServerConfig,
  InlineCodeProposal,
  InlineCompletionMode,
  InlineCompletionRequest,
  InlineCompletionResponse,
  InlineCompletionStatusDto,
  InlineEditStreamEvent,
  LocalFimModelInfo,
  McpAuthKind,
  McpClientSnippetKind,
  McpElicitationResponse,
  McpOAuthStartResult,
  McpPromptGetResult,
  McpResourceContent,
  McpServerConfig,
  McpServerStatus,
  McpTransportKind,
  MemoryProposal,
  MentionCandidate,
  MentionKind,
  NextEditMode,
  NextEditRequest,
  NextEditResponse,
  ProjectMcpServerEntry,
  ProjectMemoryNote,
  QuickAiActionKind,
  ResolveMentionRequest,
  ResolvedRulesReport,
  SaveProjectMemoryRequest,
  StreamInlineEditRequest,
  TerminalErrorFixResult,
  ThinkingEffort,
  UserRuleEntry,
} from './ai.models';
import { DcDragContextPayload } from './context-drag.models';
import { AiAssistantStateBase } from './ai-assistant-state.base';
import {
  cancelClaudeBrowserLoginOp,
  detectLocalFimModelsOp,
  discoverModelsForProviderOp,
  explainAndFixTerminalOutputOp,
  predictNextEditOp,
  refreshClaudeAuthStatusOp,
  refreshInlineCompletionStatusOp,
  refreshModelsForActiveProviderOp,
  removeProviderApiKeyOp,
  requestInlineCompletionOp,
  saveProviderApiKeyOp,
  signInWithClaudeBrowserOp,
  signOutClaudeOp,
  streamInlineEditOp,
} from './ai-auth-inline.controller';
import {
  confirmMemoryProposalOp,
  deletePersistedChatSessionOp,
  deleteProjectMemoryOp,
  hydratePersistedChatSessionsOp,
  listMentionCandidatesOp,
  loadUserRulesOp,
  openPersistedChatSessionOp,
  persistSessionOp,
  proposeProjectMemoryOp,
  refreshActiveRulesOp,
  refreshProjectMemoriesOp,
  resolveAndAttachMentionOp,
  resolveMentionOnlyOp,
  saveProjectMemoryOp,
  saveUserRulesOp,
  searchPersistedChatsOp,
} from './ai-context-engine.controller';
import {
  applyStreamChunkToSessions,
  buildCliLaunchRequestHelper,
  buildQuickPrompt,
  DEFAULT_IDE_MCP_TOOLS,
  dragPayloadToMentionRequest,
  estimateContextTokens,
  formatAiError,
  formatContextBytes,
  formatContextTokens,
  getContextKindTag,
  getProviderConsoleUrl,
  getProviderKindLabel,
  MODELS_BY_PROVIDER_KIND,
  parseMarkdownSegments,
  resolveProviderIdForSetting,
  utf8ByteLength,
} from './ai-formatters';
import {
  addMcpServerFullOp,
  approveProjectMcpServerOp,
  ensureMcpEventSubscriptionsOp,
  executeMcpPromptOp,
  importExternalMcpServersOp,
  loadIdeMcpClientSnippetOp,
  logoutMcpOAuthOp,
  persistMcpServersOp,
  readMcpResourceContentOp,
  refreshExposedIdeToolsOp,
  refreshIdeMcpStateOp,
  refreshMcpStatusesOp,
  refreshProjectMcpServersOp,
  removeMcpServerOp,
  respondIdeMcpApprovalOp,
  respondMcpElicitationOp,
  scanExternalMcpImportsOp,
  setIdeMcpWriteToolsOp,
  startIdeMcpServerOp,
  startMcpOAuthOp,
  startMcpServerOp,
  stopIdeMcpServerOp,
  stopMcpServerOp,
} from './ai-mcp.controller';

export {
  OFFLINE_MODEL_CATALOG,
  defaultCapabilitiesForKind,
  findCatalogModel,
  formatContextWindow,
  getCatalogModelsForProviderKind,
  getDefaultModelForProviderKind,
  resolveProviderCapabilities,
} from './ai-model-catalog';

export {
  DEFAULT_IDE_MCP_TOOLS,
  MODELS_BY_PROVIDER_KIND,
  estimateContextTokens,
  formatContextBytes,
  formatContextTokens,
  getContextKindTag,
  getProviderConsoleUrl,
  getProviderKindLabel,
  parseMarkdownSegments,
  utf8ByteLength,
};

@Injectable({ providedIn: 'root' })
export class AiAssistantService extends AiAssistantStateBase {
  constructor() {
    super(inject(AI_BACKEND_API, { optional: true }));
    try {
      inject(WorkbenchServiceRegistry).register('aiAssistant', this);
    } catch {
      // Instantiated outside Angular DI (e.g. direct unit test).
    }
  }

  async initialize(workspaceRoot = '/workspace/dev-commander'): Promise<void> {
    this.workspaceRootSignal.set(workspaceRoot);
    this.errorMessageSignal.set(null);
    const epoch = ++this.credentialEpoch;
    const mcpEpoch = this.mcpServersEpoch;
    try {
      const [providers, cliAgents, mcpServers, claudeAuth] = await Promise.all([
        this.backend.listProviders(),
        this.backend.detectCliAgents(),
        this.backend.loadMcpServers(),
        this.backend.getClaudeAuthStatus
          ? this.backend.getClaudeAuthStatus().catch(() => null)
          : Promise.resolve(null),
      ]);

      if (epoch === this.credentialEpoch) {
        this.claudeAuthStatusSignal.set(claudeAuth);
        this.providersSignal.set(providers);
        if (providers.length > 0) {
          const preferredId = resolveProviderIdForSetting(
            this.preferredProviderSettingSignal(),
            providers,
          );
          const existingCurrent = providers.find((p) => p.id === this.activeProviderIdSignal());
          const claudeCliReady = providers.find(
            (p) => p.kind === 'claudeCodeCli' && p.enabled && p.ready === true,
          );
          const current =
            (preferredId ? providers.find((p) => p.id === preferredId) : undefined) ??
            (existingCurrent && existingCurrent.ready === false && claudeCliReady
              ? claudeCliReady
              : existingCurrent) ??
            claudeCliReady ??
            providers.find((p) => p.enabled && p.ready !== false) ??
            providers[0];
          this.activeProviderIdSignal.set(current.id);
          this.activeModelSignal.set(current.model);
          void this.discoverModelsForProvider(current.id, false);
        }
      }

      this.cliAgentsSignal.set(cliAgents);
      this.replaceProjectRulesContext([]);
      if (mcpEpoch === this.mcpServersEpoch) {
        this.mcpServersSignal.set(mcpServers);
      }
      void this.refreshActiveRules();
      void this.loadUserRules();
      void this.refreshProjectMemories();
      void this.hydratePersistedChatSessions();
      await refreshExposedIdeToolsOp(this.mcpPort);
      await this.refreshMcpStatuses();
      await this.ensureMcpEventSubscriptions();
      await this.refreshIdeMcpState();
      await this.refreshProjectMcpServers();
    } catch (err) {
      this.errorMessageSignal.set(formatAiError(err));
    }
  }

  selectLocalOllama(): void {
    const local = this.providersSignal().find((p) => p.kind === 'localOpenAi');
    if (local) {
      this.selectProvider(local.id);
      this.statusMessageSignal.set(`Switched to ${local.label} (${local.baseUrl}).`);
    }
  }

  selectClaudeCodeCli(): void {
    const cliProvider = this.providersSignal().find((p) => p.kind === 'claudeCodeCli');
    if (cliProvider) {
      this.selectProvider(cliProvider.id);
      this.statusMessageSignal.set(`Switched to ${cliProvider.label}.`);
    }
  }

  refreshClaudeAuthStatus(): Promise<CliAuthStatus | null> {
    return refreshClaudeAuthStatusOp(this.authInlinePort);
  }

  signInWithClaudeBrowser(mode: ClaudeLoginMode = 'claudeAi'): Promise<CliAuthStatus | null> {
    return signInWithClaudeBrowserOp(this.authInlinePort, mode);
  }

  cancelClaudeBrowserLogin(): Promise<void> {
    return cancelClaudeBrowserLoginOp(this.authInlinePort);
  }

  signOutClaude(): Promise<void> {
    return signOutClaudeOp(this.authInlinePort);
  }

  saveProviderApiKey(providerId: string, apiKey: string): Promise<boolean> {
    return saveProviderApiKeyOp(this.authInlinePort, providerId, apiKey);
  }

  removeProviderApiKey(providerId: string): Promise<boolean> {
    return removeProviderApiKeyOp(this.authInlinePort, providerId);
  }

  applyDefaultProviderSetting(setting: 'claude-code' | 'gemini-cli' | 'codex'): void {
    this.preferredProviderSettingSignal.set(setting);
    const targetId = resolveProviderIdForSetting(setting, this.providersSignal());
    if (targetId) {
      this.selectProvider(targetId);
    }
  }

  override selectProvider(providerId: string): void {
    const target = this.providersSignal().find((p) => p.id === providerId);
    if (!target) {
      return;
    }
    this.activeProviderIdSignal.set(target.id);
    this.activeModelSignal.set(target.model);
    this.clampThinkingEffortForActiveModel();
    this.updateActiveSession((session) => ({
      ...session,
      providerId: target.id,
      model: target.model,
    }));
    if (!this.discoveredModelsByProviderSignal()[target.id]) {
      void this.discoverModelsForProvider(target.id, false);
    }
  }

  discoverModelsForProvider(
    providerId: string,
    forceRefresh = false,
  ): Promise<DiscoveredModelsResult | null> {
    return discoverModelsForProviderOp(this.authInlinePort, providerId, forceRefresh);
  }

  refreshModelsForActiveProvider(): Promise<void> {
    return refreshModelsForActiveProviderOp(this.authInlinePort);
  }

  setThinkingEnabled(enabled: boolean): void {
    if (!enabled && this.activeModelRequiresThinking()) {
      this.thinkingEnabledSignal.set(true);
      return;
    }
    this.thinkingEnabledSignal.set(enabled);
    if (enabled && this.thinkingEffortSignal() === 'off') {
      this.thinkingEffortSignal.set('medium');
    }
  }

  setThinkingEffort(effort: ThinkingEffort): void {
    if (effort === 'off') {
      if (this.activeModelRequiresThinking()) {
        this.thinkingEnabledSignal.set(true);
        this.thinkingEffortSignal.set('low');
        return;
      }
      this.thinkingEnabledSignal.set(false);
      this.thinkingEffortSignal.set('off');
      return;
    }
    this.thinkingEnabledSignal.set(true);
    this.thinkingEffortSignal.set(effort);
  }

  setCustomSystemPrompt(prompt: string): void {
    this.customSystemPromptSignal.set(prompt);
  }

  setEnableReadTools(enabled: boolean): void {
    this.enableReadToolsSignal.set(enabled);
  }

  setActiveModel(model: string): void {
    const trimmed = model.trim();
    if (!trimmed) {
      return;
    }
    this.activeModelSignal.set(trimmed);
    this.clampThinkingEffortForActiveModel();
    this.updateActiveSession((session) => ({ ...session, model: trimmed }));
  }

  createSession(): AiChatSession {
    const nextIndex = this.sessionsSignal().length + 1;
    const session: AiChatSession = {
      id: this.nextId('session'),
      title: `Chat ${nextIndex}`,
      providerId: this.activeProviderIdSignal(),
      model: this.activeModelSignal(),
      createdAt: new Date().toISOString(),
      messages: [],
    };
    this.sessionsSignal.update((list) => [...list, session]);
    this.activeSessionIdSignal.set(session.id);
    return session;
  }

  selectSession(sessionId: string): void {
    const target = this.sessionsSignal().find((s) => s.id === sessionId);
    if (!target) {
      return;
    }
    this.activeSessionIdSignal.set(target.id);
    this.activeProviderIdSignal.set(target.providerId);
    this.activeModelSignal.set(target.model);
  }

  closeSession(sessionId: string): void {
    const current = this.sessionsSignal();
    if (current.length <= 1) {
      this.sessionsSignal.set([
        {
          id: this.nextId('session'),
          title: 'Chat 1',
          providerId: this.activeProviderIdSignal(),
          model: this.activeModelSignal(),
          createdAt: new Date().toISOString(),
          messages: [],
        },
      ]);
      this.activeSessionIdSignal.set(this.sessionsSignal()[0].id);
      return;
    }
    const remaining = current.filter((s) => s.id !== sessionId);
    this.sessionsSignal.set(remaining);
    if (this.activeSessionIdSignal() === sessionId) {
      this.activeSessionIdSignal.set(remaining[remaining.length - 1].id);
    }
  }

  addContextItem(
    kind: ContextItemKind,
    label: string,
    content: string,
    path: string | null = null,
    included = true,
  ): ContextItem {
    const item: ContextItem = {
      id: this.nextId('ctx'),
      kind,
      label,
      path,
      content,
      byteLen: utf8ByteLength(content),
      tokenEstimate: estimateContextTokens(content),
      truncated: false,
      originalBytes: null,
      truncationNotice: null,
      redactedSecrets: 0,
      included,
    };
    this.contextItemsSignal.update((list) => [...list, item]);
    if (path) {
      void this.refreshActiveRules();
    }
    return item;
  }

  override attachResolvedContextItem(item: ContextItem): ContextItem {
    this.contextItemsSignal.update((list) => [
      ...list.filter((existing) => existing.id !== item.id),
      item,
    ]);
    if (item.path) {
      void this.refreshActiveRules();
    }
    return item;
  }

  resolveMentionOnly(request: ResolveMentionRequest): Promise<ContextItem | null> {
    return resolveMentionOnlyOp(this.contextEnginePort, request);
  }

  resolveAndAttachMention(request: ResolveMentionRequest): Promise<ContextItem | null> {
    return resolveAndAttachMentionOp(this.contextEnginePort, request);
  }

  listMentionCandidates(
    kind: MentionKind,
    query: string,
    limit = 20,
  ): Promise<readonly MentionCandidate[]> {
    return listMentionCandidatesOp(this.contextEnginePort, kind, query, limit);
  }

  resolveDroppedContextOnly(payload: DcDragContextPayload): Promise<ContextItem | null> {
    return this.resolveMentionOnly(dragPayloadToMentionRequest(payload));
  }

  attachDroppedContext(payload: DcDragContextPayload): Promise<ContextItem | null> {
    return this.resolveAndAttachMention(dragPayloadToMentionRequest(payload));
  }

  refreshActiveRules(extraReferencedPaths: readonly string[] = []): Promise<ResolvedRulesReport> {
    return refreshActiveRulesOp(this.contextEnginePort, extraReferencedPaths);
  }

  loadUserRules(): Promise<readonly UserRuleEntry[]> {
    return loadUserRulesOp(this.contextEnginePort);
  }

  saveUserRules(rules: readonly UserRuleEntry[]): Promise<readonly UserRuleEntry[]> {
    return saveUserRulesOp(this.contextEnginePort, rules);
  }

  hydratePersistedChatSessions(): Promise<void> {
    return hydratePersistedChatSessionsOp(this.contextEnginePort);
  }

  persistSession(sessionId?: string): Promise<void> {
    return persistSessionOp(this.contextEnginePort, sessionId);
  }

  openPersistedChatSession(sessionId: string): Promise<boolean> {
    return openPersistedChatSessionOp(this.contextEnginePort, sessionId);
  }

  deletePersistedChatSession(sessionId: string): Promise<void> {
    return deletePersistedChatSessionOp(this.contextEnginePort, sessionId);
  }

  searchPersistedChats(query: string): Promise<readonly ChatSearchHit[]> {
    return searchPersistedChatsOp(this.contextEnginePort, query);
  }

  refreshProjectMemories(): Promise<readonly ProjectMemoryNote[]> {
    return refreshProjectMemoriesOp(this.contextEnginePort);
  }

  proposeProjectMemory(
    proposal: Omit<MemoryProposal, 'id'> & { readonly id?: string },
  ): MemoryProposal {
    return proposeProjectMemoryOp(this.contextEnginePort, proposal);
  }

  dismissMemoryProposal(proposalId: string): void {
    this.pendingMemoryProposalsSignal.update((list) => list.filter((p) => p.id !== proposalId));
  }

  confirmMemoryProposal(
    proposalId: string,
    overrides?: {
      readonly title?: string;
      readonly content?: string;
      readonly tags?: readonly string[];
    },
  ): Promise<ProjectMemoryNote | null> {
    return confirmMemoryProposalOp(this.contextEnginePort, proposalId, overrides);
  }

  saveProjectMemory(request: SaveProjectMemoryRequest): Promise<ProjectMemoryNote | null> {
    return saveProjectMemoryOp(this.contextEnginePort, request);
  }

  deleteProjectMemory(slug: string): Promise<boolean> {
    return deleteProjectMemoryOp(this.contextEnginePort, slug);
  }

  toggleContextItem(id: string): void {
    this.contextItemsSignal.update((list) =>
      list.map((item) => (item.id === id ? { ...item, included: !item.included } : item)),
    );
  }

  removeContextItem(id: string): void {
    this.contextItemsSignal.update((list) => list.filter((item) => item.id !== id));
  }

  async sendMessage(content: string): Promise<void> {
    const trimmed = content.trim();
    if (!trimmed || this.isStreamingSignal()) {
      return;
    }

    this.errorMessageSignal.set(null);
    this.statusMessageSignal.set(null);
    const userMessage: ChatMessage = {
      id: this.nextId('msg'),
      role: 'user',
      content: trimmed,
      timestamp: new Date().toISOString(),
    };
    const assistantMessageId = this.nextId('msg');
    const assistantPlaceholder: ChatMessage = {
      id: assistantMessageId,
      role: 'assistant',
      content: '',
      timestamp: new Date().toISOString(),
    };

    const sessionId = this.activeSession().id;
    this.sessionsSignal.update((sessions) =>
      sessions.map((session) => {
        if (session.id !== sessionId) {
          return session;
        }
        const nextTitle =
          session.messages.length === 0
            ? trimmed.slice(0, 28) + (trimmed.length > 28 ? '...' : '')
            : session.title;
        return {
          ...session,
          title: nextTitle,
          messages: [...session.messages, userMessage, assistantPlaceholder],
        };
      }),
    );

    const requestMessages: readonly ChatMessage[] = this.activeSession()
      .messages.filter((m) => m.id !== assistantMessageId)
      .map((m) => ({
        id: m.id,
        role: m.role,
        content: m.content,
        timestamp: m.timestamp,
        ...(m.blocks && m.blocks.length > 0 ? { blocks: m.blocks } : {}),
      }));
    const abortController = new AbortController();
    this.activeAbortController = abortController;
    this.isStreamingSignal.set(true);

    try {
      await this.backend.streamChat(
        {
          providerId: this.activeProviderIdSignal(),
          model: this.activeModelSignal(),
          messages: requestMessages,
          context: this.contextBundle(),
          workspaceRoot: this.workspaceRootSignal() || null,
          systemPrompt: this.customSystemPromptSignal().trim() || null,
          thinking: this.effectiveThinkingConfig(),
          enableReadTools: this.enableReadToolsSignal(),
        },
        (chunk) => {
          this.sessionsSignal.update((sessions) =>
            applyStreamChunkToSessions(sessions, sessionId, assistantMessageId, chunk),
          );
          if (chunk.usageTokens !== null) {
            this.lastUsageTokensSignal.set(chunk.usageTokens);
          }
          if (chunk.inputTokens !== undefined) {
            this.lastInputTokensSignal.set(chunk.inputTokens ?? null);
          }
          if (chunk.outputTokens !== undefined) {
            this.lastOutputTokensSignal.set(chunk.outputTokens ?? null);
          }
          if (chunk.cacheCreationInputTokens !== undefined) {
            this.lastCacheCreationTokensSignal.set(chunk.cacheCreationInputTokens ?? null);
          }
          if (chunk.cacheReadInputTokens !== undefined) {
            this.lastCacheReadTokensSignal.set(chunk.cacheReadInputTokens ?? null);
          }
          if (chunk.thinkingTokens !== undefined) {
            this.lastThinkingTokensSignal.set(chunk.thinkingTokens ?? null);
          }
          if (chunk.done) {
            this.lastEstimatedCostUsdSignal.set(chunk.estimatedCostUsd ?? null);
            const known =
              chunk.costKnown !== undefined && chunk.costKnown !== null
                ? chunk.costKnown
                : chunk.estimatedCostUsd !== undefined && chunk.estimatedCostUsd !== null;
            this.lastCostKnownSignal.set(chunk.usageTokens !== null ? known : null);
          } else if (chunk.estimatedCostUsd !== undefined && chunk.estimatedCostUsd !== null) {
            this.lastEstimatedCostUsdSignal.set(chunk.estimatedCostUsd);
            this.lastCostKnownSignal.set(chunk.costKnown ?? true);
          }
        },
        abortController.signal,
      );
    } catch (err) {
      this.errorMessageSignal.set(formatAiError(err));
    } finally {
      this.isStreamingSignal.set(false);
      this.activeAbortController = null;
      void this.persistSession(sessionId);
    }
  }

  cancelGeneration(): void {
    this.activeAbortController?.abort();
    this.activeAbortController = null;
    this.isStreamingSignal.set(false);
    this.statusMessageSignal.set('Generation stopped.');
  }

  async runQuickAction(
    action: QuickAiActionKind,
    snippet: string,
    extraContext?: string,
  ): Promise<string> {
    await this.sendMessage(buildQuickPrompt(action, snippet, extraContext));
    const messages = this.activeSession().messages;
    const latest = messages[messages.length - 1];
    return latest?.role === 'assistant' ? latest.content : '';
  }

  generateInlineCode(
    filePath: string,
    language: string,
    originalCode: string,
    prompt: string,
    previousProposal?: string,
  ): Promise<InlineCodeProposal> {
    this.errorMessageSignal.set(null);
    return this.backend.generateInlineCode({
      providerId: this.activeProviderIdSignal(),
      model: this.activeModelSignal(),
      filePath,
      language,
      originalCode,
      prompt,
      previousProposal,
      workspaceRoot: this.workspaceRootSignal() || null,
    });
  }

  setInlineCompletionMode(mode: InlineCompletionMode): void {
    this.inlineCompletionModeSignal.set(mode);
  }

  setLocalFimModel(model: string): void {
    const trimmed = model.trim();
    if (trimmed) {
      this.localFimModelSignal.set(trimmed);
    }
  }

  setLocalFimBaseUrl(baseUrl: string): void {
    const trimmed = baseUrl.trim();
    if (trimmed) {
      this.localFimBaseUrlSignal.set(trimmed);
    }
  }

  setNextEditConfig(mode: NextEditMode, model: string, baseUrl: string): void {
    this.nextEditModeSignal.set(mode);
    this.nextEditModelSignal.set(model.trim());
    if (baseUrl.trim()) {
      this.nextEditBaseUrlSignal.set(baseUrl.trim());
    }
  }

  refreshInlineCompletionStatus(
    configuredMode: InlineCompletionMode,
    cloudOptInAccepted: boolean,
    localBaseUrl?: string | null,
    configuredLocalModel?: string | null,
  ): Promise<InlineCompletionStatusDto | null> {
    return refreshInlineCompletionStatusOp(
      this.authInlinePort,
      configuredMode,
      cloudOptInAccepted,
      localBaseUrl,
      configuredLocalModel,
    );
  }

  predictNextEdit(request: NextEditRequest, signal?: AbortSignal): Promise<NextEditResponse> {
    return predictNextEditOp(this.authInlinePort, request, signal);
  }

  streamInlineEdit(
    request: StreamInlineEditRequest,
    onEvent: (event: InlineEditStreamEvent) => void,
    signal?: AbortSignal,
  ): Promise<InlineCodeProposal> {
    return streamInlineEditOp(this.authInlinePort, request, onEvent, signal);
  }

  explainAndFixTerminalOutput(request: {
    readonly selectedOutput: string;
    readonly lastCommand?: string | null;
    readonly exitCode?: number | null;
    readonly shell: string;
    readonly os: string;
    readonly cwd?: string | null;
  }): Promise<TerminalErrorFixResult> {
    return explainAndFixTerminalOutputOp(this.authInlinePort, request);
  }

  detectLocalFimModels(baseUrl?: string | null): Promise<readonly LocalFimModelInfo[]> {
    return detectLocalFimModelsOp(this.authInlinePort, baseUrl);
  }

  requestInlineCompletion(
    request: InlineCompletionRequest,
    signal?: AbortSignal,
  ): Promise<InlineCompletionResponse> {
    return requestInlineCompletionOp(this.authInlinePort, request, signal);
  }

  async cancelInlineCompletion(requestId: string): Promise<void> {
    if (!requestId || !this.backend.cancelInlineCompletion) {
      return;
    }
    try {
      await this.backend.cancelInlineCompletion(requestId);
    } catch {
      // Ignore best-effort cancellation errors.
    }
  }

  buildCliLaunchRequest(
    profile: CliAgentProfile,
    mode: CliAgentMode = 'interactive',
    workspaceRoot: string | null = null,
    prompt?: string,
  ): CliAgentLaunchRequest {
    return buildCliLaunchRequestHelper(profile, mode, workspaceRoot, prompt);
  }

  toggleMcpServerEnabled(serverId: string): Promise<void> {
    const next = this.mcpServersSignal().map((srv) =>
      srv.id === serverId ? { ...srv, enabled: !srv.enabled } : srv,
    );
    return persistMcpServersOp(this.mcpPort, next);
  }

  toggleMcpServerOptIn(serverId: string): Promise<void> {
    const next = this.mcpServersSignal().map((srv) =>
      srv.id === serverId ? { ...srv, exposeIdeContextOptIn: !srv.exposeIdeContextOptIn } : srv,
    );
    return persistMcpServersOp(this.mcpPort, next);
  }

  addMcpServer(name: string, command: string, args: readonly string[]): Promise<void> {
    return addMcpServerFullOp(this.mcpPort, { name, transport: 'stdio', command, args });
  }

  addMcpServerFull(spec: {
    readonly name: string;
    readonly transport: McpTransportKind;
    readonly command?: string;
    readonly args?: readonly string[];
    readonly url?: string;
    readonly headers?: Readonly<Record<string, string>>;
    readonly authKind?: McpAuthKind;
    readonly bearerTokenEnvVar?: string | null;
  }): Promise<void> {
    return addMcpServerFullOp(this.mcpPort, spec);
  }

  removeMcpServer(serverId: string): Promise<void> {
    return removeMcpServerOp(this.mcpPort, serverId);
  }

  startMcpServer(serverId: string): Promise<void> {
    return startMcpServerOp(this.mcpPort, serverId);
  }

  stopMcpServer(serverId: string): Promise<void> {
    return stopMcpServerOp(this.mcpPort, serverId);
  }

  ensureMcpEventSubscriptions(): Promise<void> {
    return ensureMcpEventSubscriptionsOp(this.mcpPort);
  }

  refreshIdeMcpState(): Promise<void> {
    return refreshIdeMcpStateOp(this.mcpPort);
  }

  startIdeMcpServer(config?: IdeMcpServerConfig): Promise<void> {
    return startIdeMcpServerOp(this.mcpPort, config);
  }

  stopIdeMcpServer(): Promise<void> {
    return stopIdeMcpServerOp(this.mcpPort);
  }

  setIdeMcpWriteTools(enabled: boolean): Promise<void> {
    return setIdeMcpWriteToolsOp(this.mcpPort, enabled);
  }

  respondIdeMcpApproval(approved: boolean): Promise<void> {
    return respondIdeMcpApprovalOp(this.mcpPort, approved);
  }

  loadIdeMcpClientSnippet(
    clientKind: McpClientSnippetKind,
  ): Promise<IdeMcpClientConfigSnippet | null> {
    return loadIdeMcpClientSnippetOp(this.mcpPort, clientKind);
  }

  respondMcpElicitation(response: McpElicitationResponse): Promise<void> {
    return respondMcpElicitationOp(this.mcpPort, response);
  }

  startMcpOAuth(serverId: string): Promise<McpOAuthStartResult | null> {
    return startMcpOAuthOp(this.mcpPort, serverId);
  }

  logoutMcpOAuth(serverId: string): Promise<void> {
    return logoutMcpOAuthOp(this.mcpPort, serverId);
  }

  refreshProjectMcpServers(): Promise<void> {
    return refreshProjectMcpServersOp(this.mcpPort);
  }

  approveProjectMcpServer(entry: ProjectMcpServerEntry): Promise<void> {
    return approveProjectMcpServerOp(this.mcpPort, entry);
  }

  scanExternalMcpImports(): Promise<readonly ExternalMcpImportCandidate[]> {
    return scanExternalMcpImportsOp(this.mcpPort);
  }

  importExternalMcpServers(candidates: readonly McpServerConfig[]): Promise<void> {
    return importExternalMcpServersOp(this.mcpPort, candidates);
  }

  executeMcpPrompt(
    serverId: string,
    promptName: string,
    args: Record<string, unknown> = {},
  ): Promise<McpPromptGetResult | null> {
    return executeMcpPromptOp(this.mcpPort, serverId, promptName, args);
  }

  readMcpResourceContent(serverId: string, uri: string): Promise<McpResourceContent | null> {
    return readMcpResourceContentOp(this.mcpPort, serverId, uri);
  }

  refreshMcpStatuses(): Promise<void> {
    return refreshMcpStatusesOp(this.mcpPort);
  }

  mcpStatusFor(serverId: string): McpServerStatus | null {
    return this.mcpStatusesSignal().find((s) => s.serverId === serverId) ?? null;
  }
}
