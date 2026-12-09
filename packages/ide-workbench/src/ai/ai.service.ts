import { Injectable, computed, inject, signal } from '@angular/core';
import {
  AI_BACKEND_API,
  ActiveRuleEntry,
  AiBackendApi,
  AiChatSession,
  AiMarkdownSegment,
  AiProviderKind,
  AiSendChatRequest,
  AiStreamChunk,
  ApiProviderConfig,
  ChatContentBlock,
  ChatMessage,
  ChatSearchHit,
  ChatToolEvent,
  ClaudeLoginMode,
  CliAgentLaunchRequest,
  CliAgentMode,
  CliAgentProfile,
  CliAuthStatus,
  ContextBundle,
  ContextItem,
  ContextItemKind,
  DiscoveredModelsResult,
  ExternalMcpImportCandidate,
  IdeMcpApprovalRequest,
  IdeMcpCallLogEntry,
  IdeMcpClientConfigSnippet,
  IdeMcpServerConfig,
  IdeMcpServerEvent,
  IdeMcpServerStatus,
  InlineCodeProposal,
  InlineCompletionMode,
  InlineCompletionRequest,
  InlineCompletionResponse,
  InlineCompletionStatusDto,
  InlineEditStreamEvent,
  LocalFimModelInfo,
  McpAuthKind,
  McpClientEvent,
  McpClientSnippetKind,
  McpElicitationRequest,
  McpElicitationResponse,
  McpIdeToolDescriptor,
  McpOAuthStartResult,
  McpPromptGetResult,
  McpPromptInfo,
  McpResourceContent,
  McpResourceInfo,
  McpServerConfig,
  McpServerStatus,
  McpToolInfo,
  McpTransportKind,
  MemoryProposal,
  MentionCandidate,
  MentionKind,
  ModelCatalogEntry,
  NextEditMode,
  NextEditRequest,
  NextEditResponse,
  PersistedChatSession,
  PersistedChatSessionSummary,
  ProjectMcpServerEntry,
  ProjectMemoryNote,
  QuickAiActionKind,
  ResolveMentionRequest,
  ResolvedRulesReport,
  SaveProjectMemoryRequest,
  StreamInlineEditRequest,
  TerminalErrorFixResult,
  ThinkingConfig,
  ThinkingEffort,
  UserRuleEntry,
} from './ai.models';
import { DcDragContextPayload } from './context-drag.models';
import {
  OFFLINE_MODEL_CATALOG,
  defaultCapabilitiesForKind,
  findCatalogModel,
  formatContextWindow,
  getCatalogModelsForProviderKind,
  getDefaultModelForProviderKind,
  resolveProviderCapabilities,
} from './ai-model-catalog';

export {
  OFFLINE_MODEL_CATALOG,
  defaultCapabilitiesForKind,
  findCatalogModel,
  formatContextWindow,
  getCatalogModelsForProviderKind,
  getDefaultModelForProviderKind,
  resolveProviderCapabilities,
} from './ai-model-catalog';

/**
 * Offline model IDs per provider kind, derived directly from the shared versioned JSON catalog
 * (`crates/dc-ai/data/model-catalog.json`).
 */
export const MODELS_BY_PROVIDER_KIND: Readonly<Record<AiProviderKind, readonly string[]>> = {
  claudeCodeCli: getCatalogModelsForProviderKind('claudeCodeCli').map((m) => m.id),
  anthropic: getCatalogModelsForProviderKind('anthropic').map((m) => m.id),
  openAi: getCatalogModelsForProviderKind('openAi').map((m) => m.id),
  gemini: getCatalogModelsForProviderKind('gemini').map((m) => m.id),
  localOpenAi: getCatalogModelsForProviderKind('localOpenAi').map((m) => m.id),
};

export function getProviderConsoleUrl(kind: AiProviderKind): string | null {
  switch (kind) {
    case 'claudeCodeCli':
      return 'https://claude.ai';
    case 'anthropic':
      return 'https://console.anthropic.com/settings/keys';
    case 'openAi':
      return 'https://platform.openai.com/api-keys';
    case 'gemini':
      return 'https://aistudio.google.com/apikey';
    case 'localOpenAi':
      return null;
  }
}

const DEFAULT_IDE_MCP_TOOLS: readonly McpIdeToolDescriptor[] = [
  {
    name: 'ide_get_open_files',
    title: 'Read Open Editor Files',
    description:
      'Lists currently open editor tabs and returns bounded previews of active workspace buffers.',
    readOnly: true,
    requiresOptIn: true,
  },
  {
    name: 'ide_get_diagnostics',
    title: 'Read LSP Diagnostics',
    description:
      'Returns current compiler, TypeScript, and Rust Clippy diagnostics for open workspace files.',
    readOnly: true,
    requiresOptIn: true,
  },
  {
    name: 'ide_get_selection',
    title: 'Read Active Selection',
    description:
      'Returns the active editor selection and surrounding line numbers for targeted assistance.',
    readOnly: true,
    requiresOptIn: true,
  },
  {
    name: 'ide_get_git_diff',
    title: 'Read Working Tree Diff',
    description: 'Returns staged or unstaged git diff hunks for the active workspace repository.',
    readOnly: true,
    requiresOptIn: true,
  },
];

export function getProviderKindLabel(kind: AiProviderKind): string {
  switch (kind) {
    case 'claudeCodeCli':
      return 'Claude Code (CLI / Login)';
    case 'anthropic':
      return 'Anthropic Claude';
    case 'openAi':
      return 'OpenAI ChatGPT / Codex';
    case 'gemini':
      return 'Google Gemini';
    case 'localOpenAi':
      return 'Local Ollama / OpenAI';
  }
}

export function getContextKindTag(kind: ContextItemKind): string {
  switch (kind) {
    case 'selection':
      return '@selection';
    case 'openFile':
      return '@file';
    case 'folder':
      return '@folder';
    case 'symbol':
      return '@symbol';
    case 'openTabs':
      return '@open-tabs';
    case 'diagnostics':
      return '@problems';
    case 'gitDiff':
      return '@git-diff';
    case 'commit':
      return '@commit';
    case 'terminalError':
      return '@terminal';
    case 'testFailures':
      return '@test-failures';
    case 'url':
      return '@url';
    case 'image':
      return '@image';
    case 'mcpResource':
      return '@mcp';
    case 'projectRules':
      return '@rules';
    case 'projectMemory':
      return '@memory';
  }
}

export function estimateContextTokens(text: string): number {
  const len = text.length;
  return len === 0 ? 0 : Math.ceil(len / 4);
}

export function formatContextTokens(tokens: number): string {
  if (tokens < 1000) {
    return `${tokens} tok`;
  }
  return `${(tokens / 1000).toFixed(1)}k tok`;
}

export function formatContextBytes(byteLen: number): string {
  if (byteLen < 1024) {
    return `${byteLen} B`;
  }
  return `${(byteLen / 1024).toFixed(1)} KiB`;
}

/**
 * Splits assistant Markdown into plain-text blocks and fenced code blocks without using `innerHTML`.
 */
export function parseMarkdownSegments(markdown: string): readonly AiMarkdownSegment[] {
  const segments: AiMarkdownSegment[] = [];
  const fenceRegex = /```([a-zA-Z0-9_+-]*)\n([\s\S]*?)```/g;
  let lastIndex = 0;
  let match = fenceRegex.exec(markdown);

  while (match !== null) {
    if (match.index > lastIndex) {
      const text = markdown.slice(lastIndex, match.index).trim();
      if (text.length > 0) {
        segments.push({ kind: 'text', text });
      }
    }
    const language = (match[1] ?? '').trim() || 'text';
    const code = (match[2] ?? '').replace(/\n$/, '');
    segments.push({ kind: 'code', language, code });
    lastIndex = match.index + match[0].length;
    match = fenceRegex.exec(markdown);
  }

  if (lastIndex < markdown.length) {
    const trailing = markdown.slice(lastIndex).trim();
    if (trailing.length > 0) {
      segments.push({ kind: 'text', text: trailing });
    }
  }

  return segments.length > 0 ? segments : [{ kind: 'text', text: markdown }];
}

function utf8ByteLength(text: string): number {
  return new TextEncoder().encode(text).length;
}

/**
 * Browser fallback backend so `pnpm start` and Vitest run without Tauri or live API keys.
 */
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

@Injectable({ providedIn: 'root' })
export class AiAssistantService {
  private readonly injectedBackend = inject(AI_BACKEND_API, { optional: true });
  private readonly fallbackBackend = new BrowserAiBackendFake();

  private activeAbortController: AbortController | null = null;
  private idCounter = 1;
  private credentialEpoch = 0;
  private mcpServersEpoch = 0;

  private get backend(): AiBackendApi {
    return this.injectedBackend ?? this.fallbackBackend;
  }

  private readonly providersSignal = signal<readonly ApiProviderConfig[]>([]);
  private readonly activeProviderIdSignal = signal<string>('anthropic-claude');
  private readonly activeModelSignal = signal<string>(getDefaultModelForProviderKind('anthropic'));
  private readonly discoveredModelsByProviderSignal = signal<
    Readonly<Record<string, DiscoveredModelsResult>>
  >({});
  private readonly modelsLoadingSignal = signal<boolean>(false);
  private readonly thinkingEnabledSignal = signal<boolean>(false);
  private readonly thinkingEffortSignal = signal<ThinkingEffort>('medium');
  private readonly customSystemPromptSignal = signal<string>('');
  private readonly enableReadToolsSignal = signal<boolean>(true);
  private readonly cliAgentsSignal = signal<readonly CliAgentProfile[]>([]);
  private readonly contextItemsSignal = signal<readonly ContextItem[]>([]);
  private readonly sessionsSignal = signal<readonly AiChatSession[]>([
    {
      id: 'session-1',
      title: 'Chat 1',
      providerId: 'anthropic-claude',
      model: getDefaultModelForProviderKind('anthropic'),
      createdAt: new Date().toISOString(),
      messages: [],
    },
  ]);
  private readonly activeSessionIdSignal = signal<string>('session-1');
  private readonly isStreamingSignal = signal<boolean>(false);
  private readonly lastUsageTokensSignal = signal<number | null>(null);
  private readonly lastInputTokensSignal = signal<number | null>(null);
  private readonly lastOutputTokensSignal = signal<number | null>(null);
  private readonly lastCacheCreationTokensSignal = signal<number | null>(null);
  private readonly lastCacheReadTokensSignal = signal<number | null>(null);
  private readonly lastThinkingTokensSignal = signal<number | null>(null);
  private readonly lastEstimatedCostUsdSignal = signal<number | null>(null);
  private readonly lastCostKnownSignal = signal<boolean | null>(null);
  private readonly workspaceRootSignal = signal<string>('');
  private readonly mcpServersSignal = signal<readonly McpServerConfig[]>([]);
  private readonly mcpStatusesSignal = signal<readonly McpServerStatus[]>([]);
  private readonly mcpToolsByServerSignal = signal<
    Readonly<Record<string, readonly McpToolInfo[]>>
  >({});
  private readonly mcpPromptsByServerSignal = signal<
    Readonly<Record<string, readonly McpPromptInfo[]>>
  >({});
  private readonly mcpResourcesByServerSignal = signal<
    Readonly<Record<string, readonly McpResourceInfo[]>>
  >({});
  private readonly exposedIdeToolsSignal = signal<readonly McpIdeToolDescriptor[]>([]);
  private readonly ideMcpStatusSignal = signal<IdeMcpServerStatus>({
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
  private readonly ideMcpCallLogSignal = signal<readonly IdeMcpCallLogEntry[]>([]);
  private readonly pendingIdeMcpApprovalSignal = signal<IdeMcpApprovalRequest | null>(null);
  private readonly pendingMcpElicitationSignal = signal<McpElicitationRequest | null>(null);
  private readonly ideMcpSnippetSignal = signal<IdeMcpClientConfigSnippet | null>(null);
  private readonly projectMcpServersSignal = signal<readonly ProjectMcpServerEntry[]>([]);
  private readonly externalMcpImportsSignal = signal<readonly ExternalMcpImportCandidate[]>([]);
  private readonly lastOAuthStartSignal = signal<McpOAuthStartResult | null>(null);
  private readonly ideMcpOpenFileEventSignal = signal<{
    readonly path: string;
    readonly line?: number | null;
    readonly column?: number | null;
    readonly seq: number;
  } | null>(null);
  private readonly ideMcpShowDiffEventSignal = signal<{
    readonly title: string;
    readonly leftLabel: string;
    readonly rightLabel: string;
    readonly leftContent: string;
    readonly rightContent: string;
    readonly filePath?: string | null;
    readonly seq: number;
  } | null>(null);
  private ideMcpEventsSubscribed = false;
  private mcpClientEventsSubscribed = false;
  private ideMcpUiEventSeq = 0;
  private readonly claudeAuthStatusSignal = signal<CliAuthStatus | null>(null);
  private readonly claudeAuthBusySignal = signal<boolean>(false);
  private readonly keychainBusySignal = signal<boolean>(false);
  private readonly errorMessageSignal = signal<string | null>(null);
  private readonly statusMessageSignal = signal<string | null>(null);
  private readonly inlineCompletionModeSignal = signal<InlineCompletionMode>('localFim');
  private readonly localFimModelSignal = signal<string>('qwen2.5-coder:1.5b');
  private readonly localFimBaseUrlSignal = signal<string>('http://127.0.0.1:11434');
  private readonly localFimModelsSignal = signal<readonly LocalFimModelInfo[]>([]);
  private readonly inlineCompletionStatusSignal = signal<InlineCompletionStatusDto | null>(null);
  private readonly nextEditModeSignal = signal<NextEditMode>('disabled');
  private readonly nextEditModelSignal = signal<string>('');
  private readonly nextEditBaseUrlSignal = signal<string>('http://127.0.0.1:11434');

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

  /**
   * Honest signal reporting whether at least one real AI provider is configured and usable.
   * Disables AI Git & Terminal actions when no cloud key, Claude CLI login, or reachable/custom
   * local model is configured instead of generating fake templates.
   */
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
    if (!provider) {
      return false;
    }
    return provider.ready !== false && provider.hasCredentials !== false;
  });

  readonly activeProviderNeedsSetup = computed<boolean>(() => {
    const providers = this.providersSignal();
    if (providers.length === 0) {
      return false;
    }
    return !this.activeProviderReady();
  });

  readonly activeProviderDiscovery = computed<DiscoveredModelsResult | null>(() => {
    const provider = this.activeProvider();
    if (!provider) {
      return null;
    }
    return this.discoveredModelsByProviderSignal()[provider.id] ?? null;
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
    const customFallback: ModelCatalogEntry = {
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
              : provider.kind === 'claudeCodeCli'
                ? 'cli'
                : 'openAiChatCompletions',
      supportsTemperature: provider.kind !== 'openAi',
      supportsTools: !resolveProviderCapabilities(provider).isCli,
      supportsStreamingTools: !resolveProviderCapabilities(provider).isCli,
      supportsPromptCaching: provider.kind !== 'localOpenAi',
      thinkingMode: 'none',
      allowedThinkingEfforts: [],
      pricing: null,
      discovered: false,
    };
    return [customFallback, ...baseEntries];
  });

  readonly availableModelsForActiveProvider = computed<readonly string[]>(() =>
    this.availableModelEntriesForActiveProvider().map((entry) => entry.id),
  );

  readonly activeModelEntry = computed<ModelCatalogEntry | null>(() => {
    const modelId = this.activeModelSignal();
    const entries = this.availableModelEntriesForActiveProvider();
    const direct = entries.find((entry) => entry.id === modelId);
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
    if (entry.allowedThinkingEfforts.length > 0) {
      return entry.allowedThinkingEfforts;
    }
    return ['low', 'medium', 'high'];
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
      return {
        enabled: true,
        effort: effort === 'off' ? 'medium' : effort,
      };
    }
    if (!this.thinkingEnabledSignal() || effort === 'off') {
      return null;
    }
    return {
      enabled: true,
      effort,
    };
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

  // --- Context Engine State (Prompt 016: Active Rules, Persistent Chat, Project Memory) ---
  private readonly activeRulesReportSignal = signal<ResolvedRulesReport>({
    rules: [],
    totalBytes: 0,
    totalTokens: 0,
  });
  private readonly userRulesSignal = signal<readonly UserRuleEntry[]>([]);
  private readonly savedChatSummariesSignal = signal<readonly PersistedChatSessionSummary[]>([]);
  private readonly chatSearchHitsSignal = signal<readonly ChatSearchHit[]>([]);
  private readonly projectMemoriesSignal = signal<readonly ProjectMemoryNote[]>([]);
  private readonly pendingMemoryProposalsSignal = signal<readonly MemoryProposal[]>([]);
  private readonly mentionBusySignal = signal<boolean>(false);

  readonly activeRulesReport = this.activeRulesReportSignal.asReadonly();
  readonly userRules = this.userRulesSignal.asReadonly();
  readonly savedChatSummaries = this.savedChatSummariesSignal.asReadonly();
  readonly chatSearchHits = this.chatSearchHitsSignal.asReadonly();
  readonly projectMemories = this.projectMemoriesSignal.asReadonly();
  readonly pendingMemoryProposals = this.pendingMemoryProposalsSignal.asReadonly();
  readonly mentionBusy = this.mentionBusySignal.asReadonly();

  readonly totalContextTokens = computed<number>(() =>
    this.includedContextItems().reduce(
      (sum, item) => sum + (item.tokenEstimate ?? estimateContextTokens(item.content)),
      0,
    ),
  );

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
          const preferredId = this.resolveProviderIdForSetting(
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
      // Do NOT inject legacy root-only ProjectRules into chat contextItems; multi-format rules
      // (root + nested AGENTS/CLAUDE/GEMINI, .cursor/rules/*, .github/instructions/*, user rules)
      // are resolved authoritatively via `refreshActiveRules()` and Rust `resolve_effective_rules`.
      this.replaceProjectRulesContext([]);
      if (mcpEpoch === this.mcpServersEpoch) {
        this.mcpServersSignal.set(mcpServers);
      }
      // Hydrate Prompt 016 Context Engine state (multi-format rules, user rules, memories, saved chats)
      void this.refreshActiveRules();
      void this.loadUserRules();
      void this.refreshProjectMemories();
      void this.hydratePersistedChatSessions();
      await this.refreshExposedIdeTools();
      await this.refreshMcpStatuses();
      await this.ensureMcpEventSubscriptions();
      await this.refreshIdeMcpState();
      await this.refreshProjectMcpServers();
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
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

  async refreshClaudeAuthStatus(): Promise<CliAuthStatus | null> {
    if (!this.backend.getClaudeAuthStatus) {
      return null;
    }
    this.credentialEpoch += 1;
    try {
      const status = await this.backend.getClaudeAuthStatus();
      this.claudeAuthStatusSignal.set(status);
      const updated = await this.backend.listProviders();
      if (updated.length > 0) {
        this.providersSignal.set(updated);
      }
      return status;
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
      return null;
    }
  }

  async signInWithClaudeBrowser(mode: ClaudeLoginMode = 'claudeAi'): Promise<CliAuthStatus | null> {
    if (!this.backend.loginClaudeAuth || this.claudeAuthBusySignal()) {
      return null;
    }
    this.credentialEpoch += 1;
    this.errorMessageSignal.set(null);
    this.claudeAuthBusySignal.set(true);
    this.statusMessageSignal.set(
      'Browser opened for Claude sign-in. Complete authentication in your browser...',
    );
    try {
      const status = await this.backend.loginClaudeAuth(mode);
      this.claudeAuthStatusSignal.set(status);
      const updated = await this.backend.listProviders();
      if (updated.length > 0) {
        this.providersSignal.set(updated);
      }
      if (status.loggedIn) {
        const cliProvider = this.providersSignal().find((p) => p.kind === 'claudeCodeCli');
        if (cliProvider) {
          this.selectProvider(cliProvider.id);
        }
        const acct = status.accountLabel ?? status.subscription ?? 'Claude Code';
        this.statusMessageSignal.set(`Connected to Claude Code (${acct}).`);
      } else {
        this.statusMessageSignal.set(
          status.detail ?? 'Claude login finished, but no active session was detected.',
        );
      }
      return status;
    } catch (err) {
      this.statusMessageSignal.set(null);
      this.errorMessageSignal.set(this.formatError(err));
      return null;
    } finally {
      this.claudeAuthBusySignal.set(false);
    }
  }

  async cancelClaudeBrowserLogin(): Promise<void> {
    if (!this.backend.cancelClaudeAuthLogin) {
      return;
    }
    try {
      await this.backend.cancelClaudeAuthLogin();
      this.statusMessageSignal.set('Claude browser login cancelled.');
    } finally {
      this.claudeAuthBusySignal.set(false);
    }
  }

  async signOutClaude(): Promise<void> {
    if (!this.backend.logoutClaudeAuth || this.claudeAuthBusySignal()) {
      return;
    }
    this.credentialEpoch += 1;
    this.errorMessageSignal.set(null);
    this.claudeAuthBusySignal.set(true);
    try {
      const status = await this.backend.logoutClaudeAuth();
      this.claudeAuthStatusSignal.set(status);
      const updated = await this.backend.listProviders();
      if (updated.length > 0) {
        this.providersSignal.set(updated);
      }
      this.statusMessageSignal.set('Signed out of Claude Code.');
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    } finally {
      this.claudeAuthBusySignal.set(false);
    }
  }

  async saveProviderApiKey(providerId: string, apiKey: string): Promise<boolean> {
    const trimmed = apiKey.trim();
    if (!trimmed) {
      this.errorMessageSignal.set('Please enter a non-empty API key.');
      return false;
    }
    if (!this.backend.setProviderApiKey) {
      this.errorMessageSignal.set('OS Keychain storage requires Dev Commander desktop runtime.');
      return false;
    }
    this.credentialEpoch += 1;
    this.errorMessageSignal.set(null);
    this.keychainBusySignal.set(true);
    try {
      const updated = await this.backend.setProviderApiKey(providerId, trimmed);
      if (updated.length > 0) {
        this.providersSignal.set(updated);
      }
      const target = this.providersSignal().find((p) => p.id === providerId);
      if (target) {
        this.selectProvider(target.id);
      }
      void this.discoverModelsForProvider(providerId, true);
      this.statusMessageSignal.set(
        `Saved API key for ${target?.label ?? providerId} securely in OS Keychain.`,
      );
      return true;
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
      return false;
    } finally {
      this.keychainBusySignal.set(false);
    }
  }

  async removeProviderApiKey(providerId: string): Promise<boolean> {
    if (!this.backend.deleteProviderApiKey) {
      return false;
    }
    this.credentialEpoch += 1;
    this.errorMessageSignal.set(null);
    this.keychainBusySignal.set(true);
    try {
      const updated = await this.backend.deleteProviderApiKey(providerId);
      if (updated.length > 0) {
        this.providersSignal.set(updated);
      }
      const target = this.providersSignal().find((p) => p.id === providerId);
      this.statusMessageSignal.set(
        `Removed stored OS Keychain key for ${target?.label ?? providerId}.`,
      );
      return true;
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
      return false;
    } finally {
      this.keychainBusySignal.set(false);
    }
  }

  private readonly preferredProviderSettingSignal = signal<
    'claude-code' | 'gemini-cli' | 'codex' | null
  >(null);
  readonly preferredProviderSetting = this.preferredProviderSettingSignal.asReadonly();

  applyDefaultProviderSetting(setting: 'claude-code' | 'gemini-cli' | 'codex'): void {
    this.preferredProviderSettingSignal.set(setting);
    const providers = this.providersSignal();
    const targetId = this.resolveProviderIdForSetting(setting, providers);
    if (targetId) {
      this.selectProvider(targetId);
    }
  }

  private resolveProviderIdForSetting(
    setting: 'claude-code' | 'gemini-cli' | 'codex' | null,
    providers: readonly ApiProviderConfig[],
  ): string | null {
    if (!setting || providers.length === 0) {
      return null;
    }
    const kindMatch: Record<
      'claude-code' | 'gemini-cli' | 'codex',
      readonly ApiProviderConfig['kind'][]
    > = {
      'claude-code': ['claudeCodeCli', 'anthropic'],
      'gemini-cli': ['gemini'],
      codex: ['openAi'],
    };
    const desiredKinds = kindMatch[setting];
    const readyMatch = providers.find((p) => desiredKinds.includes(p.kind) && p.ready === true);
    if (readyMatch) {
      return readyMatch.id;
    }
    const match = providers.find((p) => desiredKinds.includes(p.kind));
    return match?.id ?? null;
  }

  selectProvider(providerId: string): void {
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

  async discoverModelsForProvider(
    providerId: string,
    forceRefresh = false,
  ): Promise<DiscoveredModelsResult | null> {
    if (!this.backend.discoverModels || !providerId.trim()) {
      return null;
    }
    this.modelsLoadingSignal.set(true);
    try {
      const result = await this.backend.discoverModels(providerId, forceRefresh);
      if (result && Array.isArray(result.models) && result.models.length > 0) {
        this.discoveredModelsByProviderSignal.update((prev) => ({
          ...prev,
          [providerId]: result,
        }));
        return result;
      }
      return null;
    } catch {
      return null;
    } finally {
      this.modelsLoadingSignal.set(false);
    }
  }

  async refreshModelsForActiveProvider(): Promise<void> {
    const provider = this.activeProvider();
    if (!provider) {
      return;
    }
    const result = await this.discoverModelsForProvider(provider.id, true);
    if (result) {
      const source = result.fromDiscovery
        ? `live (${result.models.length} models)`
        : `offline catalog (${result.models.length} models)`;
      this.statusMessageSignal.set(
        result.warning
          ? `Refreshed ${provider.label} models via ${source}: ${result.warning}`
          : `Refreshed ${provider.label} models via ${source}.`,
      );
    }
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
    this.updateActiveSession((session) => ({
      ...session,
      model: trimmed,
    }));
  }

  private clampThinkingEffortForActiveModel(): void {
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

  attachResolvedContextItem(item: ContextItem): ContextItem {
    this.contextItemsSignal.update((list) => [
      ...list.filter((existing) => existing.id !== item.id),
      item,
    ]);
    if (item.path) {
      void this.refreshActiveRules();
    }
    return item;
  }

  /**
   * Resolves a mention via Rust WITHOUT mutating the AI Chat context chip list.
   * Used by the AI Agent panel so Agent attachments never leak into AI Chat.
   */
  async resolveMentionOnly(request: ResolveMentionRequest): Promise<ContextItem | null> {
    if (!this.backend.resolveMention) {
      this.errorMessageSignal.set('Mention resolver backend is unavailable.');
      return null;
    }
    this.mentionBusySignal.set(true);
    this.errorMessageSignal.set(null);
    try {
      const ws = this.workspaceRootSignal().trim() || null;
      return await this.backend.resolveMention(ws, request);
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
      return null;
    } finally {
      this.mentionBusySignal.set(false);
    }
  }

  async resolveAndAttachMention(request: ResolveMentionRequest): Promise<ContextItem | null> {
    const item = await this.resolveMentionOnly(request);
    if (!item) {
      return null;
    }
    this.attachResolvedContextItem(item);
    if (item.truncated && item.truncationNotice) {
      this.statusMessageSignal.set(`${item.label}: ${item.truncationNotice}`);
    } else {
      this.statusMessageSignal.set(
        `Attached ${item.label} (${formatContextTokens(item.tokenEstimate ?? estimateContextTokens(item.content))})`,
      );
    }
    return item;
  }

  async listMentionCandidates(
    kind: MentionKind,
    query: string,
    limit = 20,
  ): Promise<readonly MentionCandidate[]> {
    if (!this.backend.listMentionCandidates) {
      return [];
    }
    try {
      const ws = this.workspaceRootSignal().trim() || null;
      return await this.backend.listMentionCandidates(ws, kind, query, limit);
    } catch {
      return [];
    }
  }

  private dragPayloadToMentionRequest(payload: DcDragContextPayload): ResolveMentionRequest {
    switch (payload.kind) {
      case 'file':
        return {
          kind: 'file',
          target: payload.path,
          label: payload.label ?? null,
        };
      case 'folder':
        return {
          kind: 'folder',
          target: payload.path,
          label: payload.label ?? null,
        };
      case 'problems': {
        const detailLines: string[] = [];
        if (payload.path) {
          detailLines.push(
            payload.line !== undefined ? `${payload.path}:${payload.line}` : payload.path,
          );
        }
        if (payload.message) {
          detailLines.push(payload.message);
        }
        return {
          kind: 'problems',
          target: payload.path ?? null,
          label: payload.label ?? null,
          inlinePayload: detailLines.length > 0 ? detailLines.join(' - ') : null,
        };
      }
      case 'commit':
        return {
          kind: 'commit',
          target: payload.hash,
          label: payload.label ?? `@commit:${payload.hash.slice(0, 7)}`,
        };
    }
  }

  async resolveDroppedContextOnly(payload: DcDragContextPayload): Promise<ContextItem | null> {
    return this.resolveMentionOnly(this.dragPayloadToMentionRequest(payload));
  }

  async attachDroppedContext(payload: DcDragContextPayload): Promise<ContextItem | null> {
    return this.resolveAndAttachMention(this.dragPayloadToMentionRequest(payload));
  }

  async refreshActiveRules(
    extraReferencedPaths: readonly string[] = [],
  ): Promise<ResolvedRulesReport> {
    if (!this.backend.resolveEffectiveRules) {
      return this.activeRulesReportSignal();
    }
    const ws = this.workspaceRootSignal().trim() || null;
    const refs = new Set<string>();
    for (const p of extraReferencedPaths) {
      const clean = p.trim();
      if (clean) {
        refs.add(clean);
      }
    }
    for (const item of this.contextItemsSignal()) {
      if (item.included && item.path && item.kind !== 'projectRules') {
        refs.add(item.path);
      }
    }
    try {
      const report = await this.backend.resolveEffectiveRules(ws, Array.from(refs));
      if (report && Array.isArray(report.rules)) {
        this.activeRulesReportSignal.set(report);
        return report;
      }
      return this.activeRulesReportSignal();
    } catch {
      return this.activeRulesReportSignal();
    }
  }

  async loadUserRules(): Promise<readonly UserRuleEntry[]> {
    if (!this.backend.loadUserRules) {
      return this.userRulesSignal();
    }
    try {
      const loaded = await this.backend.loadUserRules();
      if (Array.isArray(loaded)) {
        this.userRulesSignal.set(loaded);
        return loaded;
      }
      return this.userRulesSignal();
    } catch {
      return this.userRulesSignal();
    }
  }

  async saveUserRules(rules: readonly UserRuleEntry[]): Promise<readonly UserRuleEntry[]> {
    if (!this.backend.saveUserRules) {
      this.userRulesSignal.set(rules);
      return rules;
    }
    const saved = await this.backend.saveUserRules(rules);
    this.userRulesSignal.set(saved);
    await this.refreshActiveRules();
    return saved;
  }

  async hydratePersistedChatSessions(): Promise<void> {
    if (!this.backend.listChatSessions) {
      return;
    }
    const ws = this.workspaceRootSignal().trim() || null;
    try {
      const summaries = await this.backend.listChatSessions(ws, 100);
      if (!Array.isArray(summaries)) {
        return;
      }
      this.savedChatSummariesSignal.set(summaries);
      const current = this.sessionsSignal();
      const hasOnlyEmptyDefault = current.length === 1 && current[0].messages.length === 0;
      if (hasOnlyEmptyDefault && summaries.length > 0 && this.backend.loadChatSession) {
        const latest = await this.backend.loadChatSession(ws, summaries[0].id);
        if (latest) {
          const restored: AiChatSession = {
            id: latest.id,
            title: latest.title,
            providerId: (latest.providerId as AiProviderKind) || this.activeProviderIdSignal(),
            model: latest.model || this.activeModelSignal(),
            createdAt: new Date(latest.createdAtMs || Date.now()).toISOString(),
            messages: latest.messages.map((m) => ({
              id: m.id,
              role: m.role,
              content: m.content,
              timestamp: m.timestamp,
              ...(m.blocks && m.blocks.length > 0 ? { blocks: m.blocks } : {}),
            })),
          };
          this.sessionsSignal.set([restored]);
          this.activeSessionIdSignal.set(restored.id);
        }
      }
    } catch {
      // Keep in-memory session when store cannot be read.
    }
  }

  async persistSession(sessionId?: string): Promise<void> {
    if (!this.backend.saveChatSession) {
      return;
    }
    const targetId = sessionId ?? this.activeSession().id;
    const session = this.sessionsSignal().find((s) => s.id === targetId);
    if (!session || session.messages.length === 0) {
      return;
    }
    const ws = this.workspaceRootSignal().trim() || null;
    const createdMs = Date.parse(session.createdAt) || Date.now();
    const payload: PersistedChatSession = {
      id: session.id,
      title: session.title,
      workspaceRoot: ws ?? '',
      providerId: this.activeProviderIdSignal(),
      model: this.activeModelSignal(),
      createdAtMs: createdMs,
      updatedAtMs: Date.now(),
      messages: session.messages.map((m) => ({
        id: m.id,
        role: m.role,
        content: m.content,
        timestamp: m.timestamp,
        blocks: m.blocks ? [...m.blocks] : [],
        usage: null,
      })),
    };
    try {
      const summary = await this.backend.saveChatSession(ws, payload);
      if (summary && typeof summary.id === 'string') {
        this.savedChatSummariesSignal.update((list) => [
          summary,
          ...list.filter((item) => item.id !== summary.id),
        ]);
      }
    } catch {
      // Persistence failure should not interrupt active chat UX.
    }
  }

  async openPersistedChatSession(sessionId: string): Promise<boolean> {
    const existing = this.sessionsSignal().find((s) => s.id === sessionId);
    if (existing) {
      this.activeSessionIdSignal.set(existing.id);
      return true;
    }
    if (!this.backend.loadChatSession) {
      return false;
    }
    const ws = this.workspaceRootSignal().trim() || null;
    const loaded = await this.backend.loadChatSession(ws, sessionId);
    if (!loaded) {
      return false;
    }
    const restored: AiChatSession = {
      id: loaded.id,
      title: loaded.title,
      providerId: (loaded.providerId as AiProviderKind) || this.activeProviderIdSignal(),
      model: loaded.model || this.activeModelSignal(),
      createdAt: new Date(loaded.createdAtMs || Date.now()).toISOString(),
      messages: loaded.messages.map((m) => ({
        id: m.id,
        role: m.role,
        content: m.content,
        timestamp: m.timestamp,
        ...(m.blocks && m.blocks.length > 0 ? { blocks: m.blocks } : {}),
      })),
    };
    this.sessionsSignal.update((list) => [...list.filter((s) => s.id !== restored.id), restored]);
    this.activeSessionIdSignal.set(restored.id);
    return true;
  }

  async deletePersistedChatSession(sessionId: string): Promise<void> {
    this.sessionsSignal.update((list) => {
      const remaining = list.filter((s) => s.id !== sessionId);
      if (remaining.length > 0) {
        return remaining;
      }
      return [
        {
          id: `chat-${Date.now()}`,
          title: 'New Chat',
          providerId: this.activeProviderIdSignal(),
          model: this.activeModelSignal(),
          createdAt: new Date().toISOString(),
          messages: [],
        },
      ];
    });
    if (this.activeSessionIdSignal() === sessionId) {
      const first = this.sessionsSignal()[0];
      if (first) {
        this.activeSessionIdSignal.set(first.id);
      }
    }
    if (this.backend.deleteChatSession) {
      const ws = this.workspaceRootSignal().trim() || null;
      await this.backend.deleteChatSession(ws, sessionId).catch(() => false);
    }
    this.savedChatSummariesSignal.update((list) => list.filter((s) => s.id !== sessionId));
  }

  async searchPersistedChats(query: string): Promise<readonly ChatSearchHit[]> {
    const q = query.trim();
    if (!q || !this.backend.searchChatSessions) {
      this.chatSearchHitsSignal.set([]);
      return [];
    }
    const ws = this.workspaceRootSignal().trim() || null;
    try {
      const hits = await this.backend.searchChatSessions(ws, q, 30);
      this.chatSearchHitsSignal.set(hits);
      return hits;
    } catch {
      this.chatSearchHitsSignal.set([]);
      return [];
    }
  }

  async refreshProjectMemories(): Promise<readonly ProjectMemoryNote[]> {
    const ws = this.workspaceRootSignal().trim();
    if (!ws || !this.backend.listProjectMemories) {
      return this.projectMemoriesSignal();
    }
    try {
      const notes = await this.backend.listProjectMemories(ws);
      if (Array.isArray(notes)) {
        this.projectMemoriesSignal.set(notes);
        return notes;
      }
      return this.projectMemoriesSignal();
    } catch {
      return this.projectMemoriesSignal();
    }
  }

  proposeProjectMemory(
    proposal: Omit<MemoryProposal, 'id'> & { readonly id?: string },
  ): MemoryProposal {
    const entry: MemoryProposal = {
      id: proposal.id ?? this.nextId('memprop'),
      suggestedSlug: proposal.suggestedSlug,
      title: proposal.title,
      content: proposal.content,
      tags: proposal.tags,
      rationale: proposal.rationale,
    };
    this.pendingMemoryProposalsSignal.update((list) => [
      entry,
      ...list.filter((existing) => existing.id !== entry.id),
    ]);
    return entry;
  }

  dismissMemoryProposal(proposalId: string): void {
    this.pendingMemoryProposalsSignal.update((list) => list.filter((p) => p.id !== proposalId));
  }

  async confirmMemoryProposal(
    proposalId: string,
    overrides?: {
      readonly title?: string;
      readonly content?: string;
      readonly tags?: readonly string[];
    },
  ): Promise<ProjectMemoryNote | null> {
    const prop = this.pendingMemoryProposalsSignal().find((p) => p.id === proposalId);
    if (!prop) {
      return null;
    }
    const saved = await this.saveProjectMemory({
      slug: prop.suggestedSlug,
      title: overrides?.title?.trim() || prop.title,
      content: overrides?.content?.trim() || prop.content,
      tags: overrides?.tags ?? prop.tags,
      source: 'agent-confirmed',
    });
    if (saved) {
      this.dismissMemoryProposal(proposalId);
    }
    return saved;
  }

  async saveProjectMemory(request: SaveProjectMemoryRequest): Promise<ProjectMemoryNote | null> {
    const ws = this.workspaceRootSignal().trim();
    if (!ws || !this.backend.saveProjectMemory) {
      this.errorMessageSignal.set('Open a trusted workspace to save project memories.');
      return null;
    }
    this.errorMessageSignal.set(null);
    try {
      const saved = await this.backend.saveProjectMemory(ws, request);
      this.projectMemoriesSignal.update((list) => [
        saved,
        ...list.filter((n) => n.slug !== saved.slug),
      ]);
      this.statusMessageSignal.set(`Saved project memory to ${saved.relPath}`);
      return saved;
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
      return null;
    }
  }

  async deleteProjectMemory(slug: string): Promise<boolean> {
    const ws = this.workspaceRootSignal().trim();
    if (!ws || !this.backend.deleteProjectMemory) {
      return false;
    }
    try {
      const deleted = await this.backend.deleteProjectMemory(ws, slug);
      if (deleted) {
        this.projectMemoriesSignal.update((list) => list.filter((n) => n.slug !== slug));
        this.statusMessageSignal.set(`Deleted project memory '${slug}'`);
      }
      return deleted;
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
      return false;
    }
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
          this.applyStreamChunk(sessionId, assistantMessageId, chunk);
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
      this.errorMessageSignal.set(this.formatError(err));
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
    const prompt = this.buildQuickPrompt(action, snippet, extraContext);
    await this.sendMessage(prompt);
    const messages = this.activeSession().messages;
    const latest = messages[messages.length - 1];
    return latest?.role === 'assistant' ? latest.content : '';
  }

  async generateInlineCode(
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

  async refreshInlineCompletionStatus(
    configuredMode: InlineCompletionMode,
    cloudOptInAccepted: boolean,
    localBaseUrl?: string | null,
    configuredLocalModel?: string | null,
  ): Promise<InlineCompletionStatusDto | null> {
    if (!this.backend.getInlineCompletionStatus) {
      return null;
    }
    try {
      const status = await this.backend.getInlineCompletionStatus(
        configuredMode,
        cloudOptInAccepted,
        localBaseUrl ?? this.localFimBaseUrlSignal(),
        configuredLocalModel ?? (this.localFimModelSignal() || null),
      );
      this.inlineCompletionStatusSignal.set(status);
      return status;
    } catch {
      return null;
    }
  }

  async predictNextEdit(request: NextEditRequest, signal?: AbortSignal): Promise<NextEditResponse> {
    const effectiveMode = request.mode ?? this.nextEditModeSignal();
    if (effectiveMode === 'disabled' || signal?.aborted || !this.backend.predictNextEdit) {
      return {
        requestId: request.requestId,
        proposal: null,
        cancelled: Boolean(signal?.aborted),
        stale: false,
        excludedByIgnore: false,
        redactedSecrets: 0,
        latencyMs: 0,
      };
    }
    const enriched: NextEditRequest = {
      ...request,
      mode: effectiveMode,
      model:
        request.model ??
        (this.nextEditModelSignal() ||
          (effectiveMode === 'localEditModel'
            ? this.localFimModelSignal()
            : this.activeModelSignal())),
      providerId:
        request.providerId ??
        (effectiveMode === 'cloudFastModel' ? this.activeProviderIdSignal() : null),
      baseUrl:
        request.baseUrl ??
        (effectiveMode === 'localEditModel' ? this.nextEditBaseUrlSignal() : null),
      workspaceRoot: request.workspaceRoot ?? (this.workspaceRootSignal() || null),
    };
    try {
      return await this.backend.predictNextEdit(enriched, signal);
    } catch {
      return {
        requestId: request.requestId,
        proposal: null,
        cancelled: Boolean(signal?.aborted),
        stale: false,
        excludedByIgnore: false,
        redactedSecrets: 0,
        latencyMs: 0,
      };
    }
  }

  async streamInlineEdit(
    request: StreamInlineEditRequest,
    onEvent: (event: InlineEditStreamEvent) => void,
    signal?: AbortSignal,
  ): Promise<InlineCodeProposal> {
    this.errorMessageSignal.set(null);
    const enriched: StreamInlineEditRequest = {
      ...request,
      providerId: request.providerId ?? this.activeProviderIdSignal(),
      model: request.model ?? this.activeModelSignal(),
      workspaceRoot: request.workspaceRoot ?? (this.workspaceRootSignal() || null),
    };
    if (this.backend.streamInlineEdit) {
      return this.backend.streamInlineEdit(enriched, onEvent, signal);
    }
    const fallback = await this.backend.generateInlineCode({
      providerId: enriched.providerId ?? this.activeProviderIdSignal(),
      model: enriched.model ?? this.activeModelSignal(),
      filePath: enriched.filePath,
      language: enriched.language,
      originalCode: enriched.originalCode,
      prompt: enriched.prompt,
    });
    onEvent({
      streamId: enriched.streamId ?? 'fallback',
      deltaText: fallback.proposedCode,
      fullText: fallback.proposedCode,
      done: true,
      providerLabel: fallback.providerLabel,
      model: fallback.model,
      activeRulesCount: 0,
    });
    return fallback;
  }

  async explainAndFixTerminalOutput(request: {
    readonly selectedOutput: string;
    readonly lastCommand?: string | null;
    readonly exitCode?: number | null;
    readonly shell: string;
    readonly os: string;
    readonly cwd?: string | null;
  }): Promise<TerminalErrorFixResult> {
    if (!this.backend.explainAndFixTerminalOutput) {
      throw new Error('Terminal AI explain/fix backend is not available.');
    }
    return this.backend.explainAndFixTerminalOutput({
      ...request,
      providerId: this.activeProviderIdSignal(),
      model: this.activeModelSignal(),
    });
  }

  async detectLocalFimModels(baseUrl?: string | null): Promise<readonly LocalFimModelInfo[]> {
    if (!this.backend.detectLocalFimModels) {
      return [];
    }
    try {
      const models = await this.backend.detectLocalFimModels(
        baseUrl ?? this.localFimBaseUrlSignal(),
      );
      this.localFimModelsSignal.set(models);
      const preferred =
        models.find((m) => m.recommended) ?? models.find((m) => m.supportsNativeFim);
      if (preferred) {
        this.localFimModelSignal.set(preferred.name);
      }
      return models;
    } catch {
      return [];
    }
  }

  async requestInlineCompletion(
    request: InlineCompletionRequest,
    signal?: AbortSignal,
  ): Promise<InlineCompletionResponse> {
    const effectiveMode = request.mode ?? this.inlineCompletionModeSignal();
    if (effectiveMode === 'disabled' || signal?.aborted || !this.backend.requestInlineCompletion) {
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

    const enriched: InlineCompletionRequest = {
      ...request,
      mode: effectiveMode,
      model:
        request.model ??
        (effectiveMode === 'localFim' ? this.localFimModelSignal() : this.activeModelSignal()),
      providerId:
        request.providerId ?? (effectiveMode === 'cloudFim' ? this.activeProviderIdSignal() : null),
      baseUrl:
        request.baseUrl ?? (effectiveMode === 'localFim' ? this.localFimBaseUrlSignal() : null),
      workspaceRoot: request.workspaceRoot ?? (this.workspaceRootSignal() || null),
    };

    try {
      return await this.backend.requestInlineCompletion(enriched, signal);
    } catch {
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
    const args = [...profile.defaultArgs];
    const trimmedPrompt = prompt?.trim() ?? '';
    if (mode === 'interactive') {
      if (trimmedPrompt) {
        args.push(trimmedPrompt);
      }
    } else if (trimmedPrompt) {
      if (profile.kind === 'claudeCode') {
        args.push('-p', trimmedPrompt, '--output-format', 'stream-json', '--verbose');
      } else if (profile.kind === 'geminiCli') {
        args.push('-p', trimmedPrompt, '--output-format', 'stream-json');
      } else {
        args.push('exec', '--json', trimmedPrompt);
      }
    }
    return {
      profile,
      mode,
      program: profile.binary,
      args,
      cwd: workspaceRoot,
    };
  }

  async toggleMcpServerEnabled(serverId: string): Promise<void> {
    const next = this.mcpServersSignal().map((srv) =>
      srv.id === serverId ? { ...srv, enabled: !srv.enabled } : srv,
    );
    await this.persistMcpServers(next);
  }

  async toggleMcpServerOptIn(serverId: string): Promise<void> {
    const next = this.mcpServersSignal().map((srv) =>
      srv.id === serverId ? { ...srv, exposeIdeContextOptIn: !srv.exposeIdeContextOptIn } : srv,
    );
    await this.persistMcpServers(next);
  }

  async addMcpServer(name: string, command: string, args: readonly string[]): Promise<void> {
    await this.addMcpServerFull({
      name,
      transport: 'stdio',
      command,
      args,
    });
  }

  async addMcpServerFull(spec: {
    readonly name: string;
    readonly transport: McpTransportKind;
    readonly command?: string;
    readonly args?: readonly string[];
    readonly url?: string;
    readonly headers?: Readonly<Record<string, string>>;
    readonly authKind?: McpAuthKind;
    readonly bearerTokenEnvVar?: string | null;
  }): Promise<void> {
    const trimmedName = spec.name.trim();
    if (!trimmedName) {
      return;
    }
    const isHttp = spec.transport === 'streamableHttp' || spec.transport === 'sse';
    const trimmedCmd = (spec.command ?? '').trim();
    const trimmedUrl = (spec.url ?? '').trim();
    if (!isHttp && !trimmedCmd) {
      return;
    }
    if (isHttp && !trimmedUrl) {
      return;
    }
    const server: McpServerConfig = {
      id: this.nextId('mcp'),
      name: trimmedName,
      command: isHttp ? '' : trimmedCmd,
      args: isHttp ? [] : (spec.args ?? []).map((a) => a.trim()).filter((a) => a.length > 0),
      enabled: true,
      exposeIdeContextOptIn: false,
      transport: spec.transport,
      url: isHttp ? trimmedUrl : null,
      headers: spec.headers && Object.keys(spec.headers).length > 0 ? spec.headers : undefined,
      authKind: spec.authKind ?? 'none',
      bearerTokenEnvVar: spec.bearerTokenEnvVar?.trim() || null,
      source: 'user',
    };
    await this.persistMcpServers([...this.mcpServersSignal(), server]);
  }

  async removeMcpServer(serverId: string): Promise<void> {
    if (this.backend.stopMcpServer) {
      await this.backend.stopMcpServer(serverId).catch(() => undefined);
    }
    const next = this.mcpServersSignal().filter((srv) => srv.id !== serverId);
    await this.persistMcpServers(next);
    await this.refreshMcpStatuses();
  }

  async startMcpServer(serverId: string): Promise<void> {
    if (!this.backend.startMcpServer) {
      this.statusMessageSignal.set('MCP process spawning requires Dev Commander desktop runtime.');
      return;
    }
    this.errorMessageSignal.set(null);
    try {
      const status = await this.backend.startMcpServer(serverId, this.workspaceRootSignal() || '.');
      await this.refreshMcpStatuses();
      if (this.backend.listMcpTools) {
        const tools = await this.backend.listMcpTools(serverId).catch(() => []);
        this.mcpToolsByServerSignal.update((map) => ({ ...map, [serverId]: tools }));
      }
      if (this.backend.listMcpPrompts) {
        const prompts = await this.backend.listMcpPrompts(serverId).catch(() => []);
        this.mcpPromptsByServerSignal.update((map) => ({ ...map, [serverId]: prompts }));
      }
      if (this.backend.listMcpResources) {
        const resources = await this.backend.listMcpResources(serverId).catch(() => []);
        this.mcpResourcesByServerSignal.update((map) => ({ ...map, [serverId]: resources }));
      }
      this.statusMessageSignal.set(
        `MCP server "${status.serverName ?? serverId}" running (${status.toolCount} tools, ${status.promptCount ?? 0} prompts).`,
      );
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
      await this.refreshMcpStatuses();
    }
  }

  async stopMcpServer(serverId: string): Promise<void> {
    if (!this.backend.stopMcpServer) {
      return;
    }
    this.errorMessageSignal.set(null);
    try {
      await this.backend.stopMcpServer(serverId);
      this.mcpToolsByServerSignal.update((map) => {
        const copy = { ...map };
        delete copy[serverId];
        return copy;
      });
      this.mcpPromptsByServerSignal.update((map) => {
        const copy = { ...map };
        delete copy[serverId];
        return copy;
      });
      this.mcpResourcesByServerSignal.update((map) => {
        const copy = { ...map };
        delete copy[serverId];
        return copy;
      });
      await this.refreshMcpStatuses();
      this.statusMessageSignal.set(`MCP server "${serverId}" stopped.`);
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    }
  }

  async ensureMcpEventSubscriptions(): Promise<void> {
    if (!this.ideMcpEventsSubscribed && this.backend.subscribeIdeMcpServerEvents) {
      this.ideMcpEventsSubscribed = true;
      try {
        const initial = await this.backend.subscribeIdeMcpServerEvents((event) => {
          this.handleIdeMcpServerEvent(event);
        });
        this.ideMcpStatusSignal.set(initial);
      } catch {
        this.ideMcpEventsSubscribed = false;
      }
    }
    if (!this.mcpClientEventsSubscribed && this.backend.subscribeMcpClientEvents) {
      this.mcpClientEventsSubscribed = true;
      try {
        await this.backend.subscribeMcpClientEvents((event) => {
          this.handleMcpClientEvent(event);
        });
      } catch {
        this.mcpClientEventsSubscribed = false;
      }
    }
  }

  private handleIdeMcpServerEvent(event: IdeMcpServerEvent): void {
    switch (event.kind) {
      case 'statusChanged':
        this.ideMcpStatusSignal.set(event.status);
        break;
      case 'callLogged':
        this.ideMcpCallLogSignal.update((existing) => [event.entry, ...existing].slice(0, 200));
        void this.refreshIdeMcpStatusOnly();
        break;
      case 'approvalRequested':
        this.pendingIdeMcpApprovalSignal.set(event.request);
        break;
      case 'openFileRequested':
        this.ideMcpOpenFileEventSignal.set({
          path: event.path,
          line: event.line ?? null,
          column: event.column ?? null,
          seq: ++this.ideMcpUiEventSeq,
        });
        break;
      case 'showDiffRequested':
        this.ideMcpShowDiffEventSignal.set({
          title: event.title,
          leftLabel: event.leftLabel,
          rightLabel: event.rightLabel,
          leftContent: event.leftContent,
          rightContent: event.rightContent,
          filePath: event.filePath ?? null,
          seq: ++this.ideMcpUiEventSeq,
        });
        break;
    }
  }

  private handleMcpClientEvent(event: McpClientEvent): void {
    switch (event.kind) {
      case 'toolsListChanged':
        this.mcpToolsByServerSignal.update((map) => ({
          ...map,
          [event.serverId]: event.tools,
        }));
        break;
      case 'promptsListChanged':
        this.mcpPromptsByServerSignal.update((map) => ({
          ...map,
          [event.serverId]: event.prompts,
        }));
        break;
      case 'resourcesListChanged':
        this.mcpResourcesByServerSignal.update((map) => ({
          ...map,
          [event.serverId]: event.resources,
        }));
        break;
      case 'elicitationRequested':
        this.pendingMcpElicitationSignal.set(event.request);
        break;
      case 'serverStatusChanged':
        this.mcpStatusesSignal.update((existing) => {
          const rest = existing.filter((s) => s.serverId !== event.status.serverId);
          return [...rest, event.status].sort((a, b) => a.serverId.localeCompare(b.serverId));
        });
        break;
    }
  }

  private async refreshIdeMcpStatusOnly(): Promise<void> {
    if (!this.backend.getIdeMcpServerStatus) {
      return;
    }
    try {
      const status = await this.backend.getIdeMcpServerStatus();
      this.ideMcpStatusSignal.set(status);
    } catch {
      // ignore transient refresh failure
    }
  }

  async refreshIdeMcpState(): Promise<void> {
    await this.refreshIdeMcpStatusOnly();
    if (this.backend.getIdeMcpServerCallLog) {
      try {
        const log = await this.backend.getIdeMcpServerCallLog();
        this.ideMcpCallLogSignal.set(log);
      } catch {
        // ignore transient refresh failure
      }
    }
  }

  async startIdeMcpServer(config?: IdeMcpServerConfig): Promise<void> {
    if (!this.backend.startIdeMcpServer) {
      return;
    }
    this.errorMessageSignal.set(null);
    try {
      const status = await this.backend.startIdeMcpServer(config);
      this.ideMcpStatusSignal.set(status);
      this.statusMessageSignal.set(
        status.port
          ? `IDE MCP Server listening on 127.0.0.1:${status.port}.`
          : 'IDE MCP Server started.',
      );
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    }
  }

  async stopIdeMcpServer(): Promise<void> {
    if (!this.backend.stopIdeMcpServer) {
      return;
    }
    this.errorMessageSignal.set(null);
    try {
      const status = await this.backend.stopIdeMcpServer();
      this.ideMcpStatusSignal.set(status);
      this.statusMessageSignal.set('IDE MCP Server stopped.');
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    }
  }

  async setIdeMcpWriteTools(enabled: boolean): Promise<void> {
    if (!this.backend.setIdeMcpServerWriteTools) {
      return;
    }
    this.errorMessageSignal.set(null);
    try {
      const status = await this.backend.setIdeMcpServerWriteTools(enabled);
      this.ideMcpStatusSignal.set(status);
      this.statusMessageSignal.set(
        enabled
          ? 'IDE MCP write/execute tools enabled (approval required per call).'
          : 'IDE MCP server switched to read-only mode.',
      );
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    }
  }

  async respondIdeMcpApproval(approved: boolean): Promise<void> {
    const req = this.pendingIdeMcpApprovalSignal();
    this.pendingIdeMcpApprovalSignal.set(null);
    if (!req || !this.backend.respondIdeMcpApproval) {
      return;
    }
    try {
      await this.backend.respondIdeMcpApproval(req.requestId, approved);
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    }
  }

  async loadIdeMcpClientSnippet(
    clientKind: McpClientSnippetKind,
  ): Promise<IdeMcpClientConfigSnippet | null> {
    if (!this.backend.getIdeMcpClientConfigSnippet) {
      return null;
    }
    try {
      const snippet = await this.backend.getIdeMcpClientConfigSnippet(clientKind);
      this.ideMcpSnippetSignal.set(snippet);
      return snippet;
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
      return null;
    }
  }

  async respondMcpElicitation(response: McpElicitationResponse): Promise<void> {
    const req = this.pendingMcpElicitationSignal();
    this.pendingMcpElicitationSignal.set(null);
    if (!req || !this.backend.respondMcpElicitation) {
      return;
    }
    try {
      await this.backend.respondMcpElicitation(req.requestId, response);
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    }
  }

  async startMcpOAuth(serverId: string): Promise<McpOAuthStartResult | null> {
    if (!this.backend.startMcpOAuth) {
      return null;
    }
    this.errorMessageSignal.set(null);
    try {
      const res = await this.backend.startMcpOAuth(serverId, this.workspaceRootSignal() || '.');
      this.lastOAuthStartSignal.set(res);
      this.statusMessageSignal.set(res.message ?? 'OAuth 2.1 browser authorization started.');
      return res;
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
      return null;
    }
  }

  async logoutMcpOAuth(serverId: string): Promise<void> {
    if (!this.backend.logoutMcpOAuth) {
      return;
    }
    try {
      await this.backend.logoutMcpOAuth(serverId);
      await this.refreshMcpStatuses();
      this.statusMessageSignal.set('Cleared OAuth tokens from OS Keychain.');
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    }
  }

  async refreshProjectMcpServers(): Promise<void> {
    const root = this.workspaceRootSignal().trim();
    if (!root || !this.backend.discoverProjectMcpServers) {
      return;
    }
    try {
      const entries = await this.backend.discoverProjectMcpServers(root);
      this.projectMcpServersSignal.set(entries);
    } catch {
      // ignore if workspace not yet ready
    }
  }

  async approveProjectMcpServer(entry: ProjectMcpServerEntry): Promise<void> {
    const root = this.workspaceRootSignal().trim();
    if (!root || !this.backend.approveProjectMcpServer) {
      return;
    }
    this.errorMessageSignal.set(null);
    try {
      await this.backend.approveProjectMcpServer(root, entry.config.id, entry.signatureSha256);
      await this.refreshProjectMcpServers();
      this.statusMessageSignal.set(`Approved project MCP server "${entry.config.name}".`);
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    }
  }

  async scanExternalMcpImports(): Promise<readonly ExternalMcpImportCandidate[]> {
    if (!this.backend.scanExternalMcpImports) {
      return [];
    }
    try {
      const candidates = await this.backend.scanExternalMcpImports();
      this.externalMcpImportsSignal.set(candidates);
      return candidates;
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
      return [];
    }
  }

  async importExternalMcpServers(candidates: readonly McpServerConfig[]): Promise<void> {
    if (!this.backend.importExternalMcpServers || candidates.length === 0) {
      return;
    }
    this.mcpServersEpoch += 1;
    this.errorMessageSignal.set(null);
    try {
      const updated = await this.backend.importExternalMcpServers(candidates);
      this.mcpServersSignal.set(updated);
      this.externalMcpImportsSignal.set([]);
      this.statusMessageSignal.set(`Imported ${candidates.length} external MCP server(s).`);
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    }
  }

  async executeMcpPrompt(
    serverId: string,
    promptName: string,
    args: Record<string, unknown> = {},
  ): Promise<McpPromptGetResult | null> {
    if (!this.backend.getMcpPrompt) {
      return null;
    }
    this.errorMessageSignal.set(null);
    try {
      return await this.backend.getMcpPrompt(
        serverId,
        promptName,
        args,
        this.workspaceRootSignal() || '.',
      );
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
      return null;
    }
  }

  async readMcpResourceContent(serverId: string, uri: string): Promise<McpResourceContent | null> {
    if (!this.backend.readMcpResource) {
      return null;
    }
    this.errorMessageSignal.set(null);
    try {
      return await this.backend.readMcpResource(serverId, uri, this.workspaceRootSignal() || '.');
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
      return null;
    }
  }

  async refreshMcpStatuses(): Promise<void> {
    if (!this.backend.listMcpStatuses) {
      return;
    }
    try {
      const statuses = await this.backend.listMcpStatuses();
      this.mcpStatusesSignal.set(statuses);
    } catch {
      // Ignore transient status refresh failures.
    }
  }

  mcpStatusFor(serverId: string): McpServerStatus | null {
    return this.mcpStatusesSignal().find((s) => s.serverId === serverId) ?? null;
  }

  private async persistMcpServers(servers: readonly McpServerConfig[]): Promise<void> {
    this.mcpServersEpoch += 1;
    this.errorMessageSignal.set(null);
    try {
      const saved = await this.backend.saveMcpServers(servers);
      this.mcpServersSignal.set(saved);
      await this.refreshExposedIdeTools();
      this.statusMessageSignal.set('MCP server configuration saved.');
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    }
  }

  private async refreshExposedIdeTools(): Promise<void> {
    const tools = await this.backend.listExposedIdeTools(this.mcpOptInActive());
    this.exposedIdeToolsSignal.set(tools);
  }

  private replaceProjectRulesContext(incoming: readonly ContextItem[]): void {
    this.contextItemsSignal.update((existing) => {
      const nonRules = existing.filter((item) => item.kind !== 'projectRules');
      const ids = new Set(nonRules.map((item) => item.id));
      const fresh = incoming.filter((item) => !ids.has(item.id));
      return [...nonRules, ...fresh];
    });
  }

  private applyStreamChunk(sessionId: string, messageId: string, chunk: AiStreamChunk): void {
    const hasText = chunk.deltaText.length > 0;
    const hasThinking = Boolean(chunk.deltaThinking && chunk.deltaThinking.length > 0);
    const hasSignature = Boolean(chunk.thinkingSignature && chunk.thinkingSignature.length > 0);
    const hasRedacted = Boolean(chunk.redactedThinking && chunk.redactedThinking.length > 0);
    const hasToolEvent = Boolean(chunk.toolExecutionEvent);
    if (!hasText && !hasThinking && !hasSignature && !hasRedacted && !hasToolEvent) {
      return;
    }

    this.sessionsSignal.update((sessions) =>
      sessions.map((session) => {
        if (session.id !== sessionId) {
          return session;
        }
        return {
          ...session,
          messages: session.messages.map((msg) => {
            if (msg.id !== messageId) {
              return msg;
            }
            const blocks: ChatContentBlock[] = msg.blocks ? [...msg.blocks] : [];
            let thinkingText = msg.thinkingText ?? '';
            let redactedThinkingCount = msg.redactedThinkingCount ?? 0;
            let content = msg.content;
            let toolEvents: ChatToolEvent[] = msg.toolEvents ? [...msg.toolEvents] : [];

            if (hasThinking && chunk.deltaThinking) {
              thinkingText += chunk.deltaThinking;
              const last = blocks[blocks.length - 1];
              if (last && last.type === 'thinking' && !last.signature) {
                blocks[blocks.length - 1] = {
                  ...last,
                  thinking: last.thinking + chunk.deltaThinking,
                };
              } else {
                blocks.push({
                  type: 'thinking',
                  thinking: chunk.deltaThinking,
                  signature: null,
                });
              }
            }

            if (hasSignature && chunk.thinkingSignature) {
              const last = blocks[blocks.length - 1];
              if (last && last.type === 'thinking') {
                blocks[blocks.length - 1] = {
                  ...last,
                  signature: (last.signature ?? '') + chunk.thinkingSignature,
                };
              } else {
                blocks.push({
                  type: 'thinking',
                  thinking: '',
                  signature: chunk.thinkingSignature,
                });
              }
            }

            if (hasRedacted && chunk.redactedThinking) {
              redactedThinkingCount += 1;
              blocks.push({
                type: 'redactedThinking',
                data: chunk.redactedThinking,
              });
            }

            if (hasText) {
              content += chunk.deltaText;
              const last = blocks[blocks.length - 1];
              if (last && last.type === 'text') {
                blocks[blocks.length - 1] = {
                  type: 'text',
                  text: last.text + chunk.deltaText,
                };
              } else {
                blocks.push({
                  type: 'text',
                  text: chunk.deltaText,
                });
              }
            }

            if (hasToolEvent && chunk.toolExecutionEvent) {
              const ev = chunk.toolExecutionEvent;
              const existingIdx = toolEvents.findIndex((item) => item.callId === ev.callId);
              if (existingIdx >= 0) {
                toolEvents = toolEvents.map((item, idx) => (idx === existingIdx ? ev : item));
              } else {
                toolEvents = [...toolEvents, ev];
              }
            }

            return {
              ...msg,
              content,
              blocks,
              ...(thinkingText.length > 0 ? { thinkingText } : {}),
              ...(redactedThinkingCount > 0 ? { redactedThinkingCount } : {}),
              ...(toolEvents.length > 0 ? { toolEvents } : {}),
            };
          }),
        };
      }),
    );
  }

  private updateActiveSession(updater: (session: AiChatSession) => AiChatSession): void {
    const activeId = this.activeSession().id;
    this.sessionsSignal.update((list) =>
      list.map((session) => (session.id === activeId ? updater(session) : session)),
    );
  }

  private buildQuickPrompt(
    action: QuickAiActionKind,
    snippet: string,
    extraContext?: string,
  ): string {
    const code = snippet.trim() || '// active editor selection';
    const extra = extraContext?.trim() ? `\n\nContext: ${extraContext.trim()}` : '';
    switch (action) {
      case 'explainCode':
        return `Explain this code clearly, covering control flow and edge cases:\n\n\`\`\`\n${code}\n\`\`\`${extra}`;
      case 'fixDiagnostic':
        return `Fix the reported diagnostic error in this code:\n\n\`\`\`\n${code}\n\`\`\`${extra}`;
      case 'generateUnitTests':
        return `Generate unit tests for this code:\n\n\`\`\`\n${code}\n\`\`\`${extra}`;
      case 'generateCommitMessage':
        return `Generate a Conventional Commit message for the current git diff:${extra}\n\n\`\`\`diff\n${code}\n\`\`\``;
      case 'generateInlineCode':
        return `Generate inline code update:\n\n\`\`\`\n${code}\n\`\`\`${extra}`;
    }
  }

  private nextId(prefix: string): string {
    const value = `${prefix}-${this.idCounter}`;
    this.idCounter += 1;
    return value;
  }

  private formatError(err: unknown): string {
    if (err instanceof Error) {
      return err.message;
    }
    return String(err);
  }
}
