import { signal } from '@angular/core';
import {
  ActiveRuleEntry,
  AiBackendApi,
  AiSendChatRequest,
  AiStreamChunk,
  ApiProviderConfig,
  ChatSearchHit,
  ClaudeLoginMode,
  CliAgentProfile,
  CliAuthStatus,
  ContextBundle,
  ContextItem,
  ContextItemKind,
  DiscoveredModelsResult,
  IdeMcpClientConfigSnippet,
  IdeMcpServerStatus,
  InlineCodeProposal,
  InlineCompletionMode,
  InlineCompletionRequest,
  InlineCompletionResponse,
  InlineCompletionStatusDto,
  InlineEditStreamEvent,
  LocalFimModelInfo,
  McpClientSnippetKind,
  McpIdeToolDescriptor,
  McpServerConfig,
  MentionCandidate,
  MentionKind,
  NextEditRequest,
  NextEditResponse,
  PersistedChatSession,
  PersistedChatSessionSummary,
  ProjectMemoryNote,
  ResolveMentionRequest,
  ResolvedRulesReport,
  SaveProjectMemoryRequest,
  StreamInlineEditRequest,
  TerminalErrorFixResult,
  UserRuleEntry,
} from './ai.models';
import {
  defaultCapabilitiesForKind,
  findCatalogModel,
  getCatalogModelsForProviderKind,
  getDefaultModelForProviderKind,
} from './ai-model-catalog';
import {
  DEFAULT_IDE_MCP_TOOLS,
  estimateContextTokens,
  formatContextBytes,
  getContextKindTag,
  utf8ByteLength,
} from './ai.service';

export class BrowserAiBackendFake implements AiBackendApi {
  private readonly storedKeys = new Map<string, string>();
  private userRulesStore: UserRuleEntry[] = [];
  private chatSessionsStore = new Map<string, PersistedChatSession>();
  private projectMemoriesStore: ProjectMemoryNote[] = [];
  private claudeAuth: CliAuthStatus = {
    agent: 'claudeCode',
    installed: true,
    loggedIn: true,
    authMethod: 'claude.ai',
    accountLabel: 'browser-preview@claude.ai',
    subscription: 'pro',
    detail: null,
  };

  private readonly baseProviders: readonly ApiProviderConfig[] = [
    {
      id: 'claude-code-cli',
      kind: 'claudeCodeCli',
      label: 'Claude Code (CLI / Login)',
      model: getDefaultModelForProviderKind('claudeCodeCli'),
      baseUrl: 'https://claude.ai',
      apiKeyEnvVar: null,
      enabled: true,
    },
    {
      id: 'anthropic-claude',
      kind: 'anthropic',
      label: 'Anthropic Claude',
      model: getDefaultModelForProviderKind('anthropic'),
      baseUrl: 'https://api.anthropic.com',
      apiKeyEnvVar: 'ANTHROPIC_API_KEY',
      enabled: true,
    },
    {
      id: 'openai-gpt',
      kind: 'openAi',
      label: 'OpenAI ChatGPT / Codex',
      model: getDefaultModelForProviderKind('openAi'),
      baseUrl: 'https://api.openai.com',
      apiKeyEnvVar: 'OPENAI_API_KEY',
      enabled: true,
    },
    {
      id: 'google-gemini',
      kind: 'gemini',
      label: 'Google Gemini',
      model: getDefaultModelForProviderKind('gemini'),
      baseUrl: 'https://generativelanguage.googleapis.com',
      apiKeyEnvVar: 'GEMINI_API_KEY',
      enabled: true,
    },
    {
      id: 'local-ollama',
      kind: 'localOpenAi',
      label: 'Local Ollama',
      model: getDefaultModelForProviderKind('localOpenAi'),
      baseUrl: 'http://127.0.0.1:11434',
      apiKeyEnvVar: null,
      enabled: true,
    },
  ];

  private get providers(): readonly ApiProviderConfig[] {
    return this.baseProviders.map((cfg) => {
      const capabilities = defaultCapabilitiesForKind(cfg.kind);
      if (cfg.kind === 'claudeCodeCli') {
        const ready = cfg.enabled && this.claudeAuth.installed && this.claudeAuth.loggedIn;
        return {
          ...cfg,
          capabilities,
          hasCredentials: ready,
          ready,
          credentialSource: ready
            ? `claude-login:${this.claudeAuth.subscription ?? 'claude.ai'}`
            : 'claude-login-required',
        };
      }
      if (cfg.kind === 'localOpenAi') {
        return {
          ...cfg,
          capabilities,
          hasCredentials: true,
          ready: cfg.enabled,
          credentialSource: 'local-no-key',
        };
      }
      if (cfg.apiKeyEnvVar && this.storedKeys.has(cfg.apiKeyEnvVar)) {
        return {
          ...cfg,
          capabilities,
          hasCredentials: true,
          ready: cfg.enabled,
          credentialSource: `keyring:${cfg.apiKeyEnvVar}`,
        };
      }
      return {
        ...cfg,
        capabilities,
      };
    });
  }

  private readonly cliAgents: readonly CliAgentProfile[] = [
    {
      id: 'cli-claude-code',
      kind: 'claudeCode',
      label: 'Claude Code',
      binary: 'claude',
      defaultArgs: [],
      available: true,
    },
    {
      id: 'cli-gemini',
      kind: 'geminiCli',
      label: 'Gemini CLI',
      binary: 'gemini',
      defaultArgs: [],
      available: true,
    },
    {
      id: 'cli-codex',
      kind: 'codexCli',
      label: 'Codex CLI',
      binary: 'codex',
      defaultArgs: [],
      available: false,
    },
  ];

  private mcpServers: readonly McpServerConfig[] = [
    {
      id: 'mcp-filesystem',
      name: 'Workspace Filesystem',
      command: 'npx',
      args: ['-y', '@modelcontextprotocol/server-filesystem', '.'],
      enabled: true,
      exposeIdeContextOptIn: false,
    },
    {
      id: 'mcp-ide-bridge',
      name: 'Dev Commander IDE Context',
      command: 'dc-mcp-bridge',
      args: ['--stdio'],
      enabled: false,
      exposeIdeContextOptIn: false,
    },
  ];

  async listProviders(): Promise<readonly ApiProviderConfig[]> {
    return [...this.providers];
  }

  async discoverModels(
    providerId: string,
    forceRefresh = false,
  ): Promise<DiscoveredModelsResult | null> {
    const provider = this.providers.find((p) => p.id === providerId);
    if (!provider) {
      return null;
    }
    return {
      providerId: provider.id,
      providerKind: provider.kind,
      defaultModel: getDefaultModelForProviderKind(provider.kind),
      models: getCatalogModelsForProviderKind(provider.kind),
      fromDiscovery: false,
      fromCache: !forceRefresh,
      fetchedAtMs: Date.now(),
      warning: null,
    };
  }

  async setProviderApiKey(
    providerId: string,
    apiKey: string,
  ): Promise<readonly ApiProviderConfig[]> {
    const trimmed = apiKey.trim();
    if (!trimmed) {
      throw new Error('API key must not be empty');
    }
    const target = this.baseProviders.find((p) => p.id === providerId);
    if (!target || !target.apiKeyEnvVar) {
      throw new Error(`Provider '${providerId}' does not accept an API key`);
    }
    this.storedKeys.set(target.apiKeyEnvVar, trimmed);
    return [...this.providers];
  }

  async deleteProviderApiKey(providerId: string): Promise<readonly ApiProviderConfig[]> {
    const target = this.baseProviders.find((p) => p.id === providerId);
    if (target?.apiKeyEnvVar) {
      this.storedKeys.delete(target.apiKeyEnvVar);
    }
    return [...this.providers];
  }

  async getClaudeAuthStatus(): Promise<CliAuthStatus> {
    return { ...this.claudeAuth };
  }

  async loginClaudeAuth(mode: ClaudeLoginMode = 'claudeAi'): Promise<CliAuthStatus> {
    this.claudeAuth = {
      agent: 'claudeCode',
      installed: true,
      loggedIn: true,
      authMethod: mode === 'console' ? 'console' : 'claude.ai',
      accountLabel: 'browser-preview@claude.ai',
      subscription: mode === 'console' ? 'console' : 'pro',
      detail: null,
    };
    return { ...this.claudeAuth };
  }

  async cancelClaudeAuthLogin(): Promise<boolean> {
    return true;
  }

  async logoutClaudeAuth(): Promise<CliAuthStatus> {
    this.claudeAuth = {
      agent: 'claudeCode',
      installed: true,
      loggedIn: false,
      authMethod: null,
      accountLabel: null,
      subscription: null,
      detail: null,
    };
    return { ...this.claudeAuth };
  }

  async detectCliAgents(): Promise<readonly CliAgentProfile[]> {
    return [...this.cliAgents];
  }

  async collectProjectRules(workspaceRoot: string): Promise<ContextBundle> {
    const content = [
      '# Dev Commander Workspace Rules',
      '- Rust crates under crates/* must stay Tauri-free with zero unwrap()/expect().',
      '- Angular 22 components are zoneless, signal-driven, and use CSS tokens only.',
    ].join('\n');
    const item: ContextItem = {
      id: 'rule-agents-md',
      kind: 'projectRules',
      label: '@AGENTS.md',
      path: `${workspaceRoot.replace(/\/$/, '')}/AGENTS.md`,
      content,
      byteLen: utf8ByteLength(content),
      included: true,
    };
    return { items: [item], totalBytes: item.byteLen };
  }

  async streamChat(
    request: AiSendChatRequest,
    onChunk: (chunk: AiStreamChunk) => void,
    signal?: AbortSignal,
  ): Promise<void> {
    const provider = this.providers.find((p) => p.id === request.providerId) ?? this.providers[0];
    const lastUserMessage = [...request.messages].reverse().find((m) => m.role === 'user');
    const prompt = lastUserMessage?.content ?? '';
    const includedLabels = request.context.items
      .filter((item) => item.included)
      .map((item) => item.label);
    const contextSummary =
      includedLabels.length > 0
        ? `Inspected context: ${includedLabels.join(', ')} (${formatContextBytes(request.context.totalBytes)}).`
        : 'No workspace context chips attached.';

    const fullReply = this.composeReply(provider.label, request.model, prompt, contextSummary);
    const pieces = fullReply.match(/.{1,48}(\s|$)/gs) ?? [fullReply];

    for (const piece of pieces) {
      if (signal?.aborted) {
        onChunk({ deltaText: '', done: true, finishReason: 'cancelled', usageTokens: null });
        return;
      }
      onChunk({
        deltaText: piece,
        done: false,
        finishReason: null,
        usageTokens: null,
      });
      await Promise.resolve();
    }

    const catalogModel = findCatalogModel(provider.kind, request.model);
    const totalTokens = Math.max(48, Math.ceil(fullReply.length / 4));
    const pricing = catalogModel?.pricing ?? null;
    const estimatedCostUsd = pricing
      ? (totalTokens * 0.4 * pricing.inputPerMillionUsd +
          totalTokens * 0.6 * pricing.outputPerMillionUsd) /
        1_000_000
      : null;

    onChunk({
      deltaText: '',
      done: true,
      finishReason: 'stop',
      usageTokens: totalTokens,
      inputTokens: Math.round(totalTokens * 0.4),
      outputTokens: Math.round(totalTokens * 0.6),
      estimatedCostUsd,
      costKnown: pricing !== null,
    });
  }

  async generateInlineCode(request: {
    readonly providerId: string;
    readonly model: string;
    readonly filePath: string;
    readonly language: string;
    readonly originalCode: string;
    readonly prompt: string;
    readonly previousProposal?: string;
  }): Promise<InlineCodeProposal> {
    const provider = this.providers.find((p) => p.id === request.providerId) ?? this.providers[0];
    const base = request.previousProposal ?? request.originalCode;
    const trimmedPrompt = request.prompt.trim();
    const lines = base.split('\n');
    const headerComment =
      request.language === 'rust'
        ? `// AI (${request.model}): ${trimmedPrompt}`
        : `// AI (${request.model}): ${trimmedPrompt}`;

    const proposedLines = [headerComment];
    if (
      trimmedPrompt.toLowerCase().includes('error') ||
      trimmedPrompt.toLowerCase().includes('guard')
    ) {
      proposedLines.push(
        ...lines.map((line) =>
          line.includes('return ')
            ? `  if (result === null) { throw new Error('Expected non-null result'); }\n${line}`
            : line,
        ),
      );
    } else if (trimmedPrompt.toLowerCase().includes('test')) {
      proposedLines.push(
        ...lines,
        '',
        'export function verifyGeneratedBehavior(): boolean {',
        '  return true;',
        '}',
      );
    } else {
      proposedLines.push(...lines, '', `// Refined per instruction: ${trimmedPrompt}`);
    }

    return {
      originalCode: request.originalCode,
      proposedCode: proposedLines.join('\n'),
      summary: `Proposed diff for ${request.filePath} via ${provider.label} (${request.model})`,
      providerLabel: provider.label,
      model: request.model,
    };
  }

  async requestInlineCompletion(
    request: InlineCompletionRequest,
    signal?: AbortSignal,
  ): Promise<InlineCompletionResponse> {
    if (signal?.aborted || request.mode === 'disabled') {
      return {
        requestId: request.requestId,
        candidates: [],
        cancelled: Boolean(signal?.aborted),
        fromCache: false,
        excludedByIgnore: false,
        redactedSecrets: 0,
        latencyMs: 0,
      };
    }
    return {
      requestId: request.requestId,
      candidates: [],
      cancelled: false,
      fromCache: false,
      excludedByIgnore: false,
      redactedSecrets: 0,
      latencyMs: 0,
    };
  }

  async cancelInlineCompletion(): Promise<void> {
    // No-op in browser fake.
  }

  async detectLocalFimModels(): Promise<readonly LocalFimModelInfo[]> {
    return [];
  }

  async getInlineCompletionStatus(
    configuredMode: InlineCompletionMode,
    cloudOptInAccepted: boolean,
  ): Promise<InlineCompletionStatusDto> {
    const state =
      configuredMode === 'disabled' ? 'off' : configuredMode === 'cloudFim' ? 'cloud' : 'noModel';
    return {
      state,
      configuredMode,
      activeModel: configuredMode === 'cloudFim' ? 'claude-sonnet-5-5' : null,
      activeProviderLabel: configuredMode === 'cloudFim' ? 'Anthropic Claude' : null,
      localModelsCount: 0,
      cloudProviderAvailable: true,
      cloudProviderLabel: 'Anthropic Claude',
      cloudOptInRecommended: configuredMode === 'localFim' && !cloudOptInAccepted,
      telemetry: {
        sampleCount: 0,
        cacheHits: 0,
        lastLatencyMs: null,
        p50LatencyMs: null,
        p95LatencyMs: null,
        targetLocalMs: 300,
        targetCloudMs: 600,
      },
    };
  }

  async predictNextEdit(request: NextEditRequest): Promise<NextEditResponse> {
    return {
      requestId: request.requestId,
      proposal: null,
      cancelled: false,
      stale: false,
      excludedByIgnore: false,
      redactedSecrets: 0,
      latencyMs: 1,
    };
  }

  async streamInlineEdit(
    request: StreamInlineEditRequest,
    onEvent: (event: InlineEditStreamEvent) => void,
    signal?: AbortSignal,
  ): Promise<InlineCodeProposal> {
    const streamId = request.streamId ?? `browser-ie-${Date.now()}`;
    const proposed = await this.generateInlineCode({
      providerId: request.providerId ?? 'anthropic-claude',
      model: request.model ?? 'claude-sonnet-5-5',
      filePath: request.filePath,
      language: request.language,
      originalCode: request.originalCode,
      prompt: request.prompt,
    });
    const lines = proposed.proposedCode.split('\n');
    let built = '';
    for (let i = 0; i < lines.length; i += 1) {
      if (signal?.aborted) break;
      const chunk = (i > 0 ? '\n' : '') + (lines[i] ?? '');
      built += chunk;
      onEvent({
        streamId,
        deltaText: chunk,
        fullText: built,
        done: false,
        providerLabel: proposed.providerLabel,
        model: proposed.model,
        activeRulesCount: 0,
      });
    }
    onEvent({
      streamId,
      deltaText: '',
      fullText: proposed.proposedCode,
      done: true,
      providerLabel: proposed.providerLabel,
      model: proposed.model,
      activeRulesCount: 0,
    });
    return proposed;
  }

  async explainAndFixTerminalOutput(request: {
    readonly selectedOutput: string;
    readonly shell: string;
  }): Promise<TerminalErrorFixResult> {
    return {
      explanation: `Analyzed terminal output in ${request.shell}: ${request.selectedOutput.slice(0, 120)}`,
      rootCause:
        'Browser preview analysis (configure an AI provider on desktop for live LLM fixes).',
      suggestedCommand: null,
      risk: 'readOnly',
      requiresConfirmation: true,
      shell: request.shell,
      redactedSecrets: 0,
      providerLabel: 'Browser Preview',
      model: 'browser-preview',
    };
  }

  async loadMcpServers(): Promise<readonly McpServerConfig[]> {
    return [...this.mcpServers];
  }

  async saveMcpServers(servers: readonly McpServerConfig[]): Promise<readonly McpServerConfig[]> {
    this.mcpServers = [...servers];
    return [...this.mcpServers];
  }

  async listExposedIdeTools(optIn: boolean): Promise<readonly McpIdeToolDescriptor[]> {
    return optIn ? [...DEFAULT_IDE_MCP_TOOLS] : [];
  }

  async getIdeMcpServerStatus(): Promise<IdeMcpServerStatus> {
    return {
      running: false,
      port: null,
      url: null,
      protocolVersion: '2025-11-25',
      allowWriteTools: false,
      lockfilePath: null,
      exposedToolCount: 18,
      connectedClients: [],
      totalCalls: 0,
    };
  }

  async getIdeMcpClientConfigSnippet(
    clientKind: McpClientSnippetKind,
  ): Promise<IdeMcpClientConfigSnippet> {
    return {
      clientKind,
      title: 'Dev Commander IDE MCP',
      targetPathHint: '.mcp.json',
      format: 'json',
      content: JSON.stringify(
        { mcpServers: { 'dev-commander': { command: 'dc', args: ['mcp'] } } },
        null,
        2,
      ),
      notes: 'Requires Dev Commander desktop runtime to host the local loopback MCP server.',
    };
  }

  async resolveMention(
    workspaceRoot: string | null,
    request: ResolveMentionRequest,
  ): Promise<ContextItem> {
    const target = request.target?.trim() || '';
    const content =
      request.inlinePayload?.trim() ||
      `Resolved ${request.kind} context${target ? ` for ${target}` : ''} (${workspaceRoot ?? 'browser-preview'})`;
    const kindMap: Record<MentionKind, ContextItemKind> = {
      file: 'openFile',
      folder: 'folder',
      symbol: 'symbol',
      selection: 'selection',
      openTabs: 'openTabs',
      gitDiff: 'gitDiff',
      commit: 'commit',
      problems: 'diagnostics',
      terminal: 'terminalError',
      testFailures: 'testFailures',
      url: 'url',
      image: 'image',
      mcpResource: 'mcpResource',
    };
    const label =
      request.label?.trim() ||
      `${getContextKindTag(kindMap[request.kind])}${target ? `:${target.split('/').pop()}` : ''}`;
    return {
      id: `fake-mention-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`,
      kind: kindMap[request.kind],
      label,
      path: target || null,
      content,
      byteLen: utf8ByteLength(content),
      tokenEstimate: estimateContextTokens(content),
      truncated: false,
      originalBytes: null,
      truncationNotice: null,
      redactedSecrets: 0,
      mimeType: request.kind === 'image' ? (request.mimeType ?? 'image/png') : null,
      imageBase64:
        request.kind === 'image' && request.inlinePayload?.includes('base64,')
          ? (request.inlinePayload.split('base64,')[1] ?? null)
          : null,
      included: true,
    };
  }

  async listMentionCandidates(
    _workspaceRoot: string | null,
    kind: MentionKind,
    query: string,
  ): Promise<readonly MentionCandidate[]> {
    const q = query.trim().toLowerCase();
    const defaults: Record<MentionKind, readonly MentionCandidate[]> = {
      file: [
        { kind: 'file', target: 'src/app.ts', label: 'app.ts', detail: 'src/app.ts' },
        { kind: 'file', target: 'src/math.ts', label: 'math.ts', detail: 'src/math.ts' },
        { kind: 'file', target: 'README.md', label: 'README.md', detail: 'README.md' },
      ],
      folder: [
        { kind: 'folder', target: 'src', label: 'src/', detail: 'Workspace folder' },
        { kind: 'folder', target: 'packages', label: 'packages/', detail: 'Workspace folder' },
      ],
      symbol: [
        {
          kind: 'symbol',
          target: 'src/math.ts::add::1',
          label: 'add',
          detail: 'function (src/math.ts:1)',
        },
      ],
      selection: [],
      openTabs: [{ kind: 'file', target: 'src/app.ts', label: 'app.ts', detail: 'src/app.ts' }],
      gitDiff: [
        {
          kind: 'gitDiff',
          target: 'workingTree',
          label: '@git-diff (working tree)',
          detail: 'Unstaged working tree changes',
        },
        {
          kind: 'gitDiff',
          target: 'staged',
          label: '@git-diff (staged)',
          detail: 'Staged index changes',
        },
      ],
      commit: [
        {
          kind: 'commit',
          target: 'HEAD',
          label: '@commit:HEAD',
          detail: 'Latest commit',
        },
      ],
      problems: [],
      terminal: [],
      testFailures: [],
      url: [],
      image: [],
      mcpResource: [],
    };
    const items = defaults[kind] ?? [];
    if (!q) {
      return items;
    }
    return items.filter(
      (c) => c.label.toLowerCase().includes(q) || c.detail.toLowerCase().includes(q),
    );
  }

  async resolveEffectiveRules(
    _workspaceRoot: string | null,
    _referencedPaths: readonly string[],
  ): Promise<ResolvedRulesReport> {
    const entries: ActiveRuleEntry[] = [
      {
        id: 'rule:AGENTS.md',
        sourceKind: 'agentsMd',
        title: 'AGENTS.md',
        path: 'AGENTS.md',
        scope: 'root',
        matchReason: 'Workspace root rule',
        matchedGlob: null,
        precedence: 10,
        byteLen: 112,
        tokenEstimate: 28,
        truncated: false,
        truncationNotice: null,
        content: 'Follow Angular 22 signals and Rust zero-unwrap discipline.',
      },
      ...this.userRulesStore
        .filter((u) => u.enabled && u.content.trim().length > 0)
        .map<ActiveRuleEntry>((u) => ({
          id: `user-rule:${u.id}`,
          sourceKind: 'userGlobal',
          title: u.title,
          path: 'User Settings',
          scope: 'global',
          matchReason: 'User global rule (always active)',
          matchedGlob: null,
          precedence: 0,
          byteLen: utf8ByteLength(u.content),
          tokenEstimate: estimateContextTokens(u.content),
          truncated: false,
          truncationNotice: null,
          content: u.content,
        })),
    ];
    return {
      rules: entries,
      totalBytes: entries.reduce((sum, r) => sum + r.byteLen, 0),
      totalTokens: entries.reduce((sum, r) => sum + r.tokenEstimate, 0),
    };
  }

  async loadUserRules(): Promise<readonly UserRuleEntry[]> {
    return [...this.userRulesStore];
  }

  async saveUserRules(rules: readonly UserRuleEntry[]): Promise<readonly UserRuleEntry[]> {
    this.userRulesStore = [...rules];
    return [...this.userRulesStore];
  }

  async listChatSessions(): Promise<readonly PersistedChatSessionSummary[]> {
    return Array.from(this.chatSessionsStore.values())
      .map((s) => ({
        id: s.id,
        title: s.title,
        workspaceRoot: s.workspaceRoot,
        providerId: s.providerId,
        model: s.model,
        createdAtMs: s.createdAtMs,
        updatedAtMs: s.updatedAtMs,
        messageCount: s.messages.length,
        preview: s.messages[s.messages.length - 1]?.content.slice(0, 120) ?? '',
      }))
      .sort((a, b) => b.updatedAtMs - a.updatedAtMs);
  }

  async loadChatSession(
    _workspaceRoot: string | null,
    sessionId: string,
  ): Promise<PersistedChatSession | null> {
    return this.chatSessionsStore.get(sessionId) ?? null;
  }

  async saveChatSession(
    _workspaceRoot: string | null,
    session: PersistedChatSession,
  ): Promise<PersistedChatSessionSummary> {
    this.chatSessionsStore.set(session.id, session);
    return {
      id: session.id,
      title: session.title,
      workspaceRoot: session.workspaceRoot,
      providerId: session.providerId,
      model: session.model,
      createdAtMs: session.createdAtMs,
      updatedAtMs: session.updatedAtMs,
      messageCount: session.messages.length,
      preview: session.messages[session.messages.length - 1]?.content.slice(0, 120) ?? '',
    };
  }

  async deleteChatSession(_workspaceRoot: string | null, sessionId: string): Promise<boolean> {
    return this.chatSessionsStore.delete(sessionId);
  }

  async searchChatSessions(
    _workspaceRoot: string | null,
    query: string,
  ): Promise<readonly ChatSearchHit[]> {
    const q = query.trim().toLowerCase();
    if (!q) {
      return [];
    }
    const hits: ChatSearchHit[] = [];
    for (const s of this.chatSessionsStore.values()) {
      for (const m of s.messages) {
        if (m.content.toLowerCase().includes(q) || s.title.toLowerCase().includes(q)) {
          hits.push({
            sessionId: s.id,
            sessionTitle: s.title,
            messageId: m.id,
            role: m.role,
            snippet: m.content.slice(0, 140),
            updatedAtMs: s.updatedAtMs,
            score: 1.0,
          });
        }
      }
    }
    return hits;
  }

  async listProjectMemories(): Promise<readonly ProjectMemoryNote[]> {
    return [...this.projectMemoriesStore];
  }

  async saveProjectMemory(
    _workspaceRoot: string,
    request: SaveProjectMemoryRequest,
  ): Promise<ProjectMemoryNote> {
    const slug =
      (request.slug?.trim() || request.title.trim())
        .toLowerCase()
        .replace(/[^a-z0-9_]+/g, '-')
        .replace(/^-+|-+$/g, '') || 'note';
    const note: ProjectMemoryNote = {
      id: `memory:${slug}`,
      slug,
      title: request.title.trim(),
      relPath: `.dc/memory/${slug}.md`,
      content: request.content.trim(),
      tags: request.tags ? [...request.tags] : [],
      source: request.source === 'agent-confirmed' ? 'agent-confirmed' : 'user',
      updatedAtMs: Date.now(),
      byteLen: utf8ByteLength(request.content.trim()),
      tokenEstimate: estimateContextTokens(request.content.trim()),
    };
    this.projectMemoriesStore = [note, ...this.projectMemoriesStore.filter((n) => n.slug !== slug)];
    return note;
  }

  async deleteProjectMemory(_workspaceRoot: string, slug: string): Promise<boolean> {
    const before = this.projectMemoriesStore.length;
    this.projectMemoriesStore = this.projectMemoriesStore.filter((n) => n.slug !== slug);
    return this.projectMemoriesStore.length < before;
  }

  private composeReply(
    providerLabel: string,
    model: string,
    prompt: string,
    contextSummary: string,
  ): string {
    const lower = prompt.toLowerCase();
    if (lower.includes('commit')) {
      return [
        `Suggested Conventional Commit (${providerLabel} / ${model}):`,
        '',
        '```text',
        'feat(ai): integrate multi-provider streaming assistant and MCP opt-in guard',
        '',
        '- Add Anthropic, OpenAI, Gemini, and local Ollama SSE parsers',
        '- Surface transparent context chips with byte accounting',
        '- Gate IDE MCP context tools behind explicit user opt-in',
        '```',
        '',
        contextSummary,
      ].join('\n');
    }

    if (lower.includes('unit test') || lower.includes('tests')) {
      return [
        `Generated unit test scaffold (${providerLabel} / ${model}):`,
        '',
        '```typescript',
        "import { describe, expect, it } from 'vitest';",
        '',
        "describe('generated behavior', () => {",
        "  it('handles nominal and boundary inputs deterministically', () => {",
        '    expect(true).toBe(true);',
        '  });',
        '});',
        '```',
        '',
        contextSummary,
      ].join('\n');
    }

    if (lower.includes('fix') || lower.includes('diagnostic')) {
      return [
        `Proposed diagnostic fix (${providerLabel} / ${model}):`,
        '',
        '```typescript',
        'export function safeParseCount(raw: string): number {',
        '  const parsed = Number.parseInt(raw.trim(), 10);',
        '  return Number.isNaN(parsed) ? 0 : parsed;',
        '}',
        '```',
        '',
        contextSummary,
      ].join('\n');
    }

    return [
      `Response from **${providerLabel}** (\`${model}\`):`,
      '',
      contextSummary,
      '',
      '```typescript',
      'export function runAssistantSnippet(input: string): string {',
      '  return input.trim();',
      '}',
      '```',
      '',
      'Use **Copy**, **Insert at Caret**, or **Apply via Diff** on the code block above.',
    ].join('\n');
  }
}
