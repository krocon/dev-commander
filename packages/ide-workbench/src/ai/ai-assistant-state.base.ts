import { computed, signal } from '@angular/core';
import {
  AiBackendApi,
  AiChatSession,
  ApiProviderConfig,
  ChatSearchHit,
  CliAgentProfile,
  CliAuthStatus,
  ContextBundle,
  ContextItem,
  DiscoveredModelsResult,
  ExternalMcpImportCandidate,
  IdeMcpApprovalRequest,
  IdeMcpCallLogEntry,
  IdeMcpClientConfigSnippet,
  IdeMcpServerStatus,
  InlineCompletionMode,
  InlineCompletionStatusDto,
  LocalFimModelInfo,
  McpElicitationRequest,
  McpIdeToolDescriptor,
  McpOAuthStartResult,
  McpPromptInfo,
  McpResourceInfo,
  McpServerConfig,
  McpServerStatus,
  McpToolInfo,
  MemoryProposal,
  ModelCatalogEntry,
  NextEditMode,
  PersistedChatSessionSummary,
  ProjectMcpServerEntry,
  ProjectMemoryNote,
  ResolvedRulesReport,
  ThinkingConfig,
  ThinkingEffort,
  UserRuleEntry,
} from './ai.models';
import {
  findCatalogModel,
  getCatalogModelsForProviderKind,
  getDefaultModelForProviderKind,
  resolveProviderCapabilities,
} from './ai-model-catalog';
import { AiAuthInlinePort } from './ai-auth-inline.controller';
import { AiContextEnginePort } from './ai-context-engine.controller';
import {
  buildCustomAiModelEntry,
  createAiFallbackBackendProxy,
  estimateContextTokens,
} from './ai-formatters';
import { AiMcpOpenFileEvent, AiMcpPort, AiMcpShowDiffEvent } from './ai-mcp.controller';

export abstract class AiAssistantStateBase {
  private readonly injectedBackend: AiBackendApi | null;
  private readonly fallbackBackend = createAiFallbackBackendProxy();

  protected activeAbortController: AbortController | null = null;
  private idCounter = 1;
  protected credentialEpoch = 0;
  protected mcpServersEpoch = 0;
  protected ideMcpEventsSubscribed = false;
  protected mcpClientEventsSubscribed = false;
  private ideMcpUiEventSeq = 0;

  constructor(injectedBackend: AiBackendApi | null) {
    this.injectedBackend = injectedBackend;
  }

  protected get backend(): AiBackendApi {
    return this.injectedBackend ?? this.fallbackBackend;
  }

  protected readonly providersSignal = signal<readonly ApiProviderConfig[]>([]);
  protected readonly activeProviderIdSignal = signal<string>('anthropic-claude');
  protected readonly activeModelSignal = signal<string>(
    getDefaultModelForProviderKind('anthropic'),
  );
  protected readonly discoveredModelsByProviderSignal = signal<
    Readonly<Record<string, DiscoveredModelsResult>>
  >({});
  protected readonly modelsLoadingSignal = signal<boolean>(false);
  protected readonly thinkingEnabledSignal = signal<boolean>(false);
  protected readonly thinkingEffortSignal = signal<ThinkingEffort>('medium');
  protected readonly customSystemPromptSignal = signal<string>('');
  protected readonly enableReadToolsSignal = signal<boolean>(true);
  protected readonly cliAgentsSignal = signal<readonly CliAgentProfile[]>([]);
  protected readonly contextItemsSignal = signal<readonly ContextItem[]>([]);
  protected readonly sessionsSignal = signal<readonly AiChatSession[]>([
    {
      id: 'session-1',
      title: 'Chat 1',
      providerId: 'anthropic-claude',
      model: getDefaultModelForProviderKind('anthropic'),
      createdAt: new Date().toISOString(),
      messages: [],
    },
  ]);
  protected readonly activeSessionIdSignal = signal<string>('session-1');
  protected readonly isStreamingSignal = signal<boolean>(false);
  protected readonly lastUsageTokensSignal = signal<number | null>(null);
  protected readonly lastInputTokensSignal = signal<number | null>(null);
  protected readonly lastOutputTokensSignal = signal<number | null>(null);
  protected readonly lastCacheCreationTokensSignal = signal<number | null>(null);
  protected readonly lastCacheReadTokensSignal = signal<number | null>(null);
  protected readonly lastThinkingTokensSignal = signal<number | null>(null);
  protected readonly lastEstimatedCostUsdSignal = signal<number | null>(null);
  protected readonly lastCostKnownSignal = signal<boolean | null>(null);
  protected readonly workspaceRootSignal = signal<string>('');
  protected readonly mcpServersSignal = signal<readonly McpServerConfig[]>([]);
  protected readonly mcpStatusesSignal = signal<readonly McpServerStatus[]>([]);
  protected readonly mcpToolsByServerSignal = signal<
    Readonly<Record<string, readonly McpToolInfo[]>>
  >({});
  protected readonly mcpPromptsByServerSignal = signal<
    Readonly<Record<string, readonly McpPromptInfo[]>>
  >({});
  protected readonly mcpResourcesByServerSignal = signal<
    Readonly<Record<string, readonly McpResourceInfo[]>>
  >({});
  protected readonly exposedIdeToolsSignal = signal<readonly McpIdeToolDescriptor[]>([]);
  protected readonly ideMcpStatusSignal = signal<IdeMcpServerStatus>({
    running: false,
    port: null,
    url: null,
    protocolVersion: '2025-11-25',
    allowWriteTools: false,
    lockfilePath: null,
    exposedToolCount: 18,
    connectedClients: [],
    totalCalls: 0,
  });
  protected readonly ideMcpCallLogSignal = signal<readonly IdeMcpCallLogEntry[]>([]);
  protected readonly pendingIdeMcpApprovalSignal = signal<IdeMcpApprovalRequest | null>(null);
  protected readonly pendingMcpElicitationSignal = signal<McpElicitationRequest | null>(null);
  protected readonly ideMcpSnippetSignal = signal<IdeMcpClientConfigSnippet | null>(null);
  protected readonly projectMcpServersSignal = signal<readonly ProjectMcpServerEntry[]>([]);
  protected readonly externalMcpImportsSignal = signal<readonly ExternalMcpImportCandidate[]>([]);
  protected readonly lastOAuthStartSignal = signal<McpOAuthStartResult | null>(null);
  protected readonly ideMcpOpenFileEventSignal = signal<AiMcpOpenFileEvent | null>(null);
  protected readonly ideMcpShowDiffEventSignal = signal<AiMcpShowDiffEvent | null>(null);
  protected readonly claudeAuthStatusSignal = signal<CliAuthStatus | null>(null);
  protected readonly claudeAuthBusySignal = signal<boolean>(false);
  protected readonly keychainBusySignal = signal<boolean>(false);
  protected readonly errorMessageSignal = signal<string | null>(null);
  protected readonly statusMessageSignal = signal<string | null>(null);
  protected readonly inlineCompletionModeSignal = signal<InlineCompletionMode>('localFim');
  protected readonly localFimModelSignal = signal<string>('qwen2.5-coder:1.5b');
  protected readonly localFimBaseUrlSignal = signal<string>('http://127.0.0.1:11434');
  protected readonly localFimModelsSignal = signal<readonly LocalFimModelInfo[]>([]);
  protected readonly inlineCompletionStatusSignal = signal<InlineCompletionStatusDto | null>(null);
  protected readonly nextEditModeSignal = signal<NextEditMode>('disabled');
  protected readonly nextEditModelSignal = signal<string>('');
  protected readonly nextEditBaseUrlSignal = signal<string>('http://127.0.0.1:11434');
  protected readonly preferredProviderSettingSignal = signal<
    'claude-code' | 'gemini-cli' | 'codex' | null
  >(null);
  protected readonly activeRulesReportSignal = signal<ResolvedRulesReport>({
    rules: [],
    totalBytes: 0,
    totalTokens: 0,
  });
  protected readonly userRulesSignal = signal<readonly UserRuleEntry[]>([]);
  protected readonly savedChatSummariesSignal = signal<readonly PersistedChatSessionSummary[]>([]);
  protected readonly chatSearchHitsSignal = signal<readonly ChatSearchHit[]>([]);
  protected readonly projectMemoriesSignal = signal<readonly ProjectMemoryNote[]>([]);
  protected readonly pendingMemoryProposalsSignal = signal<readonly MemoryProposal[]>([]);
  protected readonly mentionBusySignal = signal<boolean>(false);

  readonly providers = this.providersSignal.asReadonly();
  readonly activeProviderId = this.activeProviderIdSignal.asReadonly();
  readonly activeModel = this.activeModelSignal.asReadonly();
  readonly discoveredModelsByProvider = this.discoveredModelsByProviderSignal.asReadonly();
  readonly modelsLoading = this.modelsLoadingSignal.asReadonly();
  readonly thinkingEnabled = this.thinkingEnabledSignal.asReadonly();
  readonly thinkingEffort = this.thinkingEffortSignal.asReadonly();
  readonly customSystemPrompt = this.customSystemPromptSignal.asReadonly();
  readonly enableReadTools = this.enableReadToolsSignal.asReadonly();
  readonly cliAgents = this.cliAgentsSignal.asReadonly();
  readonly contextItems = this.contextItemsSignal.asReadonly();
  readonly sessions = this.sessionsSignal.asReadonly();
  readonly activeSessionId = this.activeSessionIdSignal.asReadonly();
  readonly isStreaming = this.isStreamingSignal.asReadonly();
  readonly lastUsageTokens = this.lastUsageTokensSignal.asReadonly();
  readonly lastInputTokens = this.lastInputTokensSignal.asReadonly();
  readonly lastOutputTokens = this.lastOutputTokensSignal.asReadonly();
  readonly lastCacheCreationTokens = this.lastCacheCreationTokensSignal.asReadonly();
  readonly lastCacheReadTokens = this.lastCacheReadTokensSignal.asReadonly();
  readonly lastThinkingTokens = this.lastThinkingTokensSignal.asReadonly();
  readonly lastEstimatedCostUsd = this.lastEstimatedCostUsdSignal.asReadonly();
  readonly lastCostKnown = this.lastCostKnownSignal.asReadonly();
  readonly mcpServers = this.mcpServersSignal.asReadonly();
  readonly mcpStatuses = this.mcpStatusesSignal.asReadonly();
  readonly mcpToolsByServer = this.mcpToolsByServerSignal.asReadonly();
  readonly mcpPromptsByServer = this.mcpPromptsByServerSignal.asReadonly();
  readonly mcpResourcesByServer = this.mcpResourcesByServerSignal.asReadonly();
  readonly allMcpPrompts = computed<readonly McpPromptInfo[]>(() =>
    Object.values(this.mcpPromptsByServerSignal()).flat(),
  );
  readonly exposedIdeTools = this.exposedIdeToolsSignal.asReadonly();
  readonly ideMcpStatus = this.ideMcpStatusSignal.asReadonly();
  readonly ideMcpCallLog = this.ideMcpCallLogSignal.asReadonly();
  readonly pendingIdeMcpApproval = this.pendingIdeMcpApprovalSignal.asReadonly();
  readonly pendingMcpElicitation = this.pendingMcpElicitationSignal.asReadonly();
  readonly ideMcpSnippet = this.ideMcpSnippetSignal.asReadonly();
  readonly projectMcpServers = this.projectMcpServersSignal.asReadonly();
  readonly externalMcpImports = this.externalMcpImportsSignal.asReadonly();
  readonly lastOAuthStart = this.lastOAuthStartSignal.asReadonly();
  readonly ideMcpOpenFileEvent = this.ideMcpOpenFileEventSignal.asReadonly();
  readonly ideMcpShowDiffEvent = this.ideMcpShowDiffEventSignal.asReadonly();
  readonly claudeAuthStatus = this.claudeAuthStatusSignal.asReadonly();
  readonly claudeAuthBusy = this.claudeAuthBusySignal.asReadonly();
  readonly keychainBusy = this.keychainBusySignal.asReadonly();
  readonly errorMessage = this.errorMessageSignal.asReadonly();
  readonly statusMessage = this.statusMessageSignal.asReadonly();
  readonly inlineCompletionMode = this.inlineCompletionModeSignal.asReadonly();
  readonly localFimModel = this.localFimModelSignal.asReadonly();
  readonly localFimBaseUrl = this.localFimBaseUrlSignal.asReadonly();
  readonly localFimModels = this.localFimModelsSignal.asReadonly();
  readonly inlineCompletionStatus = this.inlineCompletionStatusSignal.asReadonly();
  readonly nextEditMode = this.nextEditModeSignal.asReadonly();
  readonly nextEditModel = this.nextEditModelSignal.asReadonly();
  readonly nextEditBaseUrl = this.nextEditBaseUrlSignal.asReadonly();
  readonly preferredProviderSetting = this.preferredProviderSettingSignal.asReadonly();
  readonly activeRulesReport = this.activeRulesReportSignal.asReadonly();
  readonly userRules = this.userRulesSignal.asReadonly();
  readonly savedChatSummaries = this.savedChatSummariesSignal.asReadonly();
  readonly chatSearchHits = this.chatSearchHitsSignal.asReadonly();
  readonly projectMemories = this.projectMemoriesSignal.asReadonly();
  readonly pendingMemoryProposals = this.pendingMemoryProposalsSignal.asReadonly();
  readonly mentionBusy = this.mentionBusySignal.asReadonly();

  readonly hasConfiguredProvider = computed<boolean>(() => {
    const providers = this.providersSignal();
    const discovered = this.discoveredModelsByProviderSignal();
    const status = this.inlineCompletionStatusSignal();
    const localCount = Math.max(this.localFimModelsSignal().length, status?.localModelsCount ?? 0);

    for (const p of providers) {
      if (!p.enabled) continue;
      if (p.kind === 'claudeCodeCli') {
        if (this.claudeCodeLoggedIn()) {
          return true;
        }
        continue;
      }
      if (p.kind === 'localOpenAi') {
        const normalizedUrl = p.baseUrl.trim().replace(/\/+$/, '');
        const isDefaultOllama =
          normalizedUrl === 'http://127.0.0.1:11434' ||
          normalizedUrl === 'http://localhost:11434' ||
          normalizedUrl === 'http://127.0.0.1:11434/v1' ||
          normalizedUrl === 'http://localhost:11434/v1';
        if (localCount > 0 || !isDefaultOllama || discovered[p.id]?.fromDiscovery === true) {
          return true;
        }
        continue;
      }
      if (p.hasCredentials === true && p.ready !== false) {
        return true;
      }
    }
    return false;
  });

  readonly claudeCodeProvider = computed<ApiProviderConfig | null>(
    () => this.providersSignal().find((p) => p.kind === 'claudeCodeCli') ?? null,
  );

  readonly claudeCodeInstalled = computed<boolean>(() => {
    const auth = this.claudeAuthStatusSignal();
    if (auth) {
      return auth.installed;
    }
    return this.cliAgentsSignal().some((a) => a.kind === 'claudeCode' && a.available);
  });

  readonly claudeCodeLoggedIn = computed<boolean>(() => {
    const auth = this.claudeAuthStatusSignal();
    if (auth) {
      return auth.installed && auth.loggedIn;
    }
    const provider = this.claudeCodeProvider();
    return Boolean(provider && provider.ready === true && provider.hasCredentials === true);
  });

  readonly activeProviderHasStoredKey = computed<boolean>(() =>
    (this.activeProvider()?.credentialSource ?? '').startsWith('keyring:'),
  );

  readonly activeProvider = computed<ApiProviderConfig | null>(() => {
    const id = this.activeProviderIdSignal();
    const list = this.providersSignal();
    return list.find((p) => p.id === id) ?? list[0] ?? null;
  });

  readonly activeProviderReady = computed<boolean>(() => {
    const provider = this.activeProvider();
    return Boolean(provider && provider.ready !== false && provider.hasCredentials !== false);
  });

  readonly resolvedActiveProviderId = computed<string | null>(() => {
    const provider = this.activeProvider();
    if (!provider || !provider.enabled) {
      return null;
    }
    if (provider.kind === 'claudeCodeCli') {
      return this.claudeCodeLoggedIn() ? provider.id : null;
    }
    if (provider.ready === false || provider.hasCredentials === false) {
      return null;
    }
    return provider.id;
  });

  readonly resolvedActiveModel = computed<string | null>(() => {
    if (!this.resolvedActiveProviderId()) {
      return null;
    }
    const model = this.activeModelSignal().trim() || this.activeProvider()?.model.trim() || '';
    return model || null;
  });

  readonly activeProviderNeedsSetup = computed<boolean>(() => {
    return this.providersSignal().length > 0 && !this.activeProviderReady();
  });

  readonly activeProviderDiscovery = computed<DiscoveredModelsResult | null>(() => {
    const provider = this.activeProvider();
    return provider ? (this.discoveredModelsByProviderSignal()[provider.id] ?? null) : null;
  });

  readonly availableModelEntriesForActiveProvider = computed<readonly ModelCatalogEntry[]>(() => {
    const provider = this.activeProvider();
    if (!provider) {
      return [];
    }
    const discovered = this.discoveredModelsByProviderSignal()[provider.id]?.models;
    const baseEntries =
      discovered && discovered.length > 0
        ? discovered
        : getCatalogModelsForProviderKind(provider.kind);
    if (baseEntries.some((entry) => entry.id === provider.model)) {
      return baseEntries;
    }
    return [buildCustomAiModelEntry(provider), ...baseEntries];
  });

  readonly availableModelsForActiveProvider = computed<readonly string[]>(() =>
    this.availableModelEntriesForActiveProvider().map((entry) => entry.id),
  );

  readonly activeModelEntry = computed<ModelCatalogEntry | null>(() => {
    const modelId = this.activeModelSignal();
    const direct = this.availableModelEntriesForActiveProvider().find((e) => e.id === modelId);
    if (direct) {
      return direct;
    }
    const provider = this.activeProvider();
    return provider ? findCatalogModel(provider.kind, modelId) : null;
  });

  readonly activeModelSupportsThinking = computed<boolean>(() => {
    const entry = this.activeModelEntry();
    return Boolean(entry && entry.thinkingMode !== 'none');
  });

  readonly activeModelRequiresThinking = computed<boolean>(() => {
    const mode = this.activeModelEntry()?.thinkingMode;
    return mode === 'adaptiveRequired' || mode === 'openAiReasoningRequired';
  });

  readonly activeModelAllowedEfforts = computed<readonly ThinkingEffort[]>(() => {
    const entry = this.activeModelEntry();
    if (!entry || entry.thinkingMode === 'none') {
      return [];
    }
    return entry.allowedThinkingEfforts.length > 0
      ? entry.allowedThinkingEfforts
      : ['low', 'medium', 'high'];
  });

  readonly activeProviderSupportsReadTools = computed<boolean>(() => {
    const provider = this.activeProvider();
    return provider ? resolveProviderCapabilities(provider).supportsTools : false;
  });

  readonly effectiveThinkingConfig = computed<ThinkingConfig | null>(() => {
    if (!this.activeModelSupportsThinking()) {
      return null;
    }
    const effort = this.thinkingEffortSignal();
    if (this.activeModelRequiresThinking()) {
      return { enabled: true, effort: effort === 'off' ? 'medium' : effort };
    }
    if (!this.thinkingEnabledSignal() || effort === 'off') {
      return null;
    }
    return { enabled: true, effort };
  });

  readonly activeSession = computed<AiChatSession>(() => {
    const id = this.activeSessionIdSignal();
    const list = this.sessionsSignal();
    return list.find((s) => s.id === id) ?? list[0];
  });

  readonly includedContextItems = computed<readonly ContextItem[]>(() =>
    this.contextItemsSignal().filter((item) => item.included),
  );

  readonly includedContextBytes = computed<number>(() =>
    this.includedContextItems().reduce((sum, item) => sum + item.byteLen, 0),
  );

  readonly contextBundle = computed<ContextBundle>(() => ({
    items: this.contextItemsSignal(),
    totalBytes: this.includedContextBytes(),
  }));

  readonly mcpOptInActive = computed<boolean>(() =>
    this.mcpServersSignal().some((srv) => srv.enabled && srv.exposeIdeContextOptIn),
  );

  readonly totalContextTokens = computed<number>(() =>
    this.includedContextItems().reduce(
      (sum, item) => sum + (item.tokenEstimate ?? estimateContextTokens(item.content)),
      0,
    ),
  );

  abstract selectProvider(providerId: string): void;
  abstract attachResolvedContextItem(item: ContextItem): ContextItem;

  protected readonly authInlinePort: AiAuthInlinePort = {
    getBackend: () => this.backend,
    providersSignal: this.providersSignal,
    activeProviderIdSignal: this.activeProviderIdSignal,
    activeModelSignal: this.activeModelSignal,
    activeProvider: this.activeProvider,
    resolvedActiveProviderId: this.resolvedActiveProviderId,
    resolvedActiveModel: this.resolvedActiveModel,
    discoveredModelsByProviderSignal: this.discoveredModelsByProviderSignal,
    modelsLoadingSignal: this.modelsLoadingSignal,
    claudeAuthStatusSignal: this.claudeAuthStatusSignal,
    claudeAuthBusySignal: this.claudeAuthBusySignal,
    keychainBusySignal: this.keychainBusySignal,
    errorMessageSignal: this.errorMessageSignal,
    statusMessageSignal: this.statusMessageSignal,
    workspaceRootSignal: this.workspaceRootSignal,
    inlineCompletionModeSignal: this.inlineCompletionModeSignal,
    localFimModelSignal: this.localFimModelSignal,
    localFimBaseUrlSignal: this.localFimBaseUrlSignal,
    localFimModelsSignal: this.localFimModelsSignal,
    inlineCompletionStatusSignal: this.inlineCompletionStatusSignal,
    nextEditModeSignal: this.nextEditModeSignal,
    nextEditModelSignal: this.nextEditModelSignal,
    nextEditBaseUrlSignal: this.nextEditBaseUrlSignal,
    bumpCredentialEpoch: () => {
      this.credentialEpoch += 1;
    },
    selectProvider: (id) => this.selectProvider(id),
  };

  protected readonly contextEnginePort: AiContextEnginePort = {
    getBackend: () => this.backend,
    workspaceRootSignal: this.workspaceRootSignal,
    activeProviderIdSignal: this.activeProviderIdSignal,
    activeModelSignal: this.activeModelSignal,
    contextItemsSignal: this.contextItemsSignal,
    sessionsSignal: this.sessionsSignal,
    activeSessionIdSignal: this.activeSessionIdSignal,
    activeSession: this.activeSession,
    activeRulesReportSignal: this.activeRulesReportSignal,
    userRulesSignal: this.userRulesSignal,
    savedChatSummariesSignal: this.savedChatSummariesSignal,
    chatSearchHitsSignal: this.chatSearchHitsSignal,
    projectMemoriesSignal: this.projectMemoriesSignal,
    pendingMemoryProposalsSignal: this.pendingMemoryProposalsSignal,
    mentionBusySignal: this.mentionBusySignal,
    errorMessageSignal: this.errorMessageSignal,
    statusMessageSignal: this.statusMessageSignal,
    nextId: (prefix) => this.nextId(prefix),
    attachResolvedContextItem: (item) => this.attachResolvedContextItem(item),
  };

  protected readonly mcpPort: AiMcpPort = {
    getBackend: () => this.backend,
    workspaceRootSignal: this.workspaceRootSignal,
    errorMessageSignal: this.errorMessageSignal,
    statusMessageSignal: this.statusMessageSignal,
    mcpServersSignal: this.mcpServersSignal,
    mcpStatusesSignal: this.mcpStatusesSignal,
    mcpToolsByServerSignal: this.mcpToolsByServerSignal,
    mcpPromptsByServerSignal: this.mcpPromptsByServerSignal,
    mcpResourcesByServerSignal: this.mcpResourcesByServerSignal,
    exposedIdeToolsSignal: this.exposedIdeToolsSignal,
    ideMcpStatusSignal: this.ideMcpStatusSignal,
    ideMcpCallLogSignal: this.ideMcpCallLogSignal,
    pendingIdeMcpApprovalSignal: this.pendingIdeMcpApprovalSignal,
    pendingMcpElicitationSignal: this.pendingMcpElicitationSignal,
    ideMcpSnippetSignal: this.ideMcpSnippetSignal,
    projectMcpServersSignal: this.projectMcpServersSignal,
    externalMcpImportsSignal: this.externalMcpImportsSignal,
    lastOAuthStartSignal: this.lastOAuthStartSignal,
    ideMcpOpenFileEventSignal: this.ideMcpOpenFileEventSignal,
    ideMcpShowDiffEventSignal: this.ideMcpShowDiffEventSignal,
    mcpOptInActive: this.mcpOptInActive,
    nextId: (prefix) => this.nextId(prefix),
    bumpMcpServersEpoch: () => {
      this.mcpServersEpoch += 1;
    },
    isIdeMcpEventsSubscribed: () => this.ideMcpEventsSubscribed,
    setIdeMcpEventsSubscribed: (v) => {
      this.ideMcpEventsSubscribed = v;
    },
    isMcpClientEventsSubscribed: () => this.mcpClientEventsSubscribed,
    setMcpClientEventsSubscribed: (v) => {
      this.mcpClientEventsSubscribed = v;
    },
    nextIdeMcpUiEventSeq: () => ++this.ideMcpUiEventSeq,
  };

  protected clampThinkingEffortForActiveModel(): void {
    if (!this.activeModelSupportsThinking()) {
      return;
    }
    const allowed = this.activeModelAllowedEfforts().filter((effort) => effort !== 'off');
    if (allowed.length === 0) {
      return;
    }
    const current = this.thinkingEffortSignal();
    if (current === 'off') {
      if (this.activeModelRequiresThinking()) {
        this.thinkingEnabledSignal.set(true);
        this.thinkingEffortSignal.set(allowed.includes('medium') ? 'medium' : allowed[0]);
      }
      return;
    }
    if (allowed.includes(current)) {
      return;
    }
    const fallbackOrder: readonly Exclude<ThinkingEffort, 'off'>[] =
      current === 'xhigh' || current === 'max'
        ? ['xhigh', 'high', 'medium', 'low', 'minimal']
        : current === 'minimal'
          ? ['minimal', 'low', 'medium', 'high', 'xhigh', 'max']
          : ['medium', 'high', 'low', 'minimal', 'xhigh', 'max'];
    const clamped = fallbackOrder.find((effort) => allowed.includes(effort)) ?? allowed[0];
    this.thinkingEffortSignal.set(clamped);
  }

  protected replaceProjectRulesContext(incoming: readonly ContextItem[]): void {
    this.contextItemsSignal.update((existing) => {
      const nonRules = existing.filter((item) => item.kind !== 'projectRules');
      const ids = new Set(nonRules.map((item) => item.id));
      const fresh = incoming.filter((item) => !ids.has(item.id));
      return [...nonRules, ...fresh];
    });
  }

  protected updateActiveSession(updater: (session: AiChatSession) => AiChatSession): void {
    const activeId = this.activeSession().id;
    this.sessionsSignal.update((list) =>
      list.map((session) => (session.id === activeId ? updater(session) : session)),
    );
  }

  protected nextId(prefix: string): string {
    const value = `${prefix}-${this.idCounter}`;
    this.idCounter += 1;
    return value;
  }
}
