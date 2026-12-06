import { Injectable, computed, inject, signal } from '@angular/core';
import {
  AI_BACKEND_API,
  AiBackendApi,
  AiChatSession,
  AiMarkdownSegment,
  AiProviderKind,
  AiSendChatRequest,
  AiStreamChunk,
  ApiProviderConfig,
  ChatMessage,
  CliAgentLaunchRequest,
  CliAgentMode,
  CliAgentProfile,
  ContextBundle,
  ContextItem,
  ContextItemKind,
  InlineCodeProposal,
  McpIdeToolDescriptor,
  McpServerConfig,
  McpServerStatus,
  McpToolInfo,
  QuickAiActionKind,
} from './ai.models';

export const MODELS_BY_PROVIDER_KIND: Readonly<Record<AiProviderKind, readonly string[]>> = {
  anthropic: ['claude-sonnet-4-5', 'claude-opus-4-1', 'claude-haiku-3-5'],
  openAi: ['gpt-5-codex', 'gpt-4.1', 'o4-mini'],
  gemini: ['gemini-2.5-pro', 'gemini-2.5-flash'],
  localOpenAi: ['qwen2.5-coder:14b', 'deepseek-coder-v2:16b', 'llama3.3:latest'],
};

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
    case 'diagnostics':
      return '@diagnostics';
    case 'gitDiff':
      return '@git-diff';
    case 'terminalError':
      return '@terminal';
    case 'projectRules':
      return '@rules';
  }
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
  private readonly providers: readonly ApiProviderConfig[] = [
    {
      id: 'anthropic-claude',
      kind: 'anthropic',
      label: 'Anthropic Claude',
      model: 'claude-sonnet-4-5',
      baseUrl: 'https://api.anthropic.com',
      apiKeyEnvVar: 'ANTHROPIC_API_KEY',
      enabled: true,
    },
    {
      id: 'openai-gpt',
      kind: 'openAi',
      label: 'OpenAI ChatGPT / Codex',
      model: 'gpt-5-codex',
      baseUrl: 'https://api.openai.com',
      apiKeyEnvVar: 'OPENAI_API_KEY',
      enabled: true,
    },
    {
      id: 'google-gemini',
      kind: 'gemini',
      label: 'Google Gemini',
      model: 'gemini-2.5-pro',
      baseUrl: 'https://generativelanguage.googleapis.com',
      apiKeyEnvVar: 'GEMINI_API_KEY',
      enabled: true,
    },
    {
      id: 'local-ollama',
      kind: 'localOpenAi',
      label: 'Local Ollama',
      model: 'qwen2.5-coder:14b',
      baseUrl: 'http://127.0.0.1:11434',
      apiKeyEnvVar: null,
      enabled: true,
    },
  ];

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

    onChunk({
      deltaText: '',
      done: true,
      finishReason: 'stop',
      usageTokens: Math.max(48, Math.ceil(fullReply.length / 4)),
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

  private get backend(): AiBackendApi {
    return this.injectedBackend ?? this.fallbackBackend;
  }

  private readonly providersSignal = signal<readonly ApiProviderConfig[]>([]);
  private readonly activeProviderIdSignal = signal<string>('anthropic-claude');
  private readonly activeModelSignal = signal<string>('claude-sonnet-4-5');
  private readonly cliAgentsSignal = signal<readonly CliAgentProfile[]>([]);
  private readonly contextItemsSignal = signal<readonly ContextItem[]>([]);
  private readonly sessionsSignal = signal<readonly AiChatSession[]>([
    {
      id: 'session-1',
      title: 'Chat 1',
      providerId: 'anthropic-claude',
      model: 'claude-sonnet-4-5',
      createdAt: new Date().toISOString(),
      messages: [],
    },
  ]);
  private readonly activeSessionIdSignal = signal<string>('session-1');
  private readonly isStreamingSignal = signal<boolean>(false);
  private readonly lastUsageTokensSignal = signal<number | null>(null);
  private readonly lastEstimatedCostUsdSignal = signal<number | null>(null);
  private readonly workspaceRootSignal = signal<string>('');
  private readonly mcpServersSignal = signal<readonly McpServerConfig[]>([]);
  private readonly mcpStatusesSignal = signal<readonly McpServerStatus[]>([]);
  private readonly mcpToolsByServerSignal = signal<
    Readonly<Record<string, readonly McpToolInfo[]>>
  >({});
  private readonly exposedIdeToolsSignal = signal<readonly McpIdeToolDescriptor[]>([]);
  private readonly errorMessageSignal = signal<string | null>(null);
  private readonly statusMessageSignal = signal<string | null>(null);

  readonly providers = this.providersSignal.asReadonly();
  readonly activeProviderId = this.activeProviderIdSignal.asReadonly();
  readonly activeModel = this.activeModelSignal.asReadonly();
  readonly cliAgents = this.cliAgentsSignal.asReadonly();
  readonly contextItems = this.contextItemsSignal.asReadonly();
  readonly sessions = this.sessionsSignal.asReadonly();
  readonly activeSessionId = this.activeSessionIdSignal.asReadonly();
  readonly isStreaming = this.isStreamingSignal.asReadonly();
  readonly lastUsageTokens = this.lastUsageTokensSignal.asReadonly();
  readonly lastEstimatedCostUsd = this.lastEstimatedCostUsdSignal.asReadonly();
  readonly mcpServers = this.mcpServersSignal.asReadonly();
  readonly mcpStatuses = this.mcpStatusesSignal.asReadonly();
  readonly mcpToolsByServer = this.mcpToolsByServerSignal.asReadonly();
  readonly exposedIdeTools = this.exposedIdeToolsSignal.asReadonly();
  readonly errorMessage = this.errorMessageSignal.asReadonly();
  readonly statusMessage = this.statusMessageSignal.asReadonly();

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

  readonly availableModelsForActiveProvider = computed<readonly string[]>(() => {
    const provider = this.activeProvider();
    if (!provider) {
      return [];
    }
    const defaults = MODELS_BY_PROVIDER_KIND[provider.kind];
    return defaults.includes(provider.model) ? defaults : [provider.model, ...defaults];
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

  async initialize(workspaceRoot = '/workspace/dev-commander'): Promise<void> {
    this.workspaceRootSignal.set(workspaceRoot);
    this.errorMessageSignal.set(null);
    try {
      const [providers, cliAgents, rulesBundle, mcpServers] = await Promise.all([
        this.backend.listProviders(),
        this.backend.detectCliAgents(),
        this.backend.collectProjectRules(workspaceRoot).catch(() => ({ items: [], totalBytes: 0 })),
        this.backend.loadMcpServers(),
      ]);

      this.providersSignal.set(providers);
      if (providers.length > 0) {
        const preferredId = this.resolveProviderIdForSetting(
          this.preferredProviderSettingSignal(),
          providers,
        );
        const current =
          (preferredId ? providers.find((p) => p.id === preferredId) : undefined) ??
          providers.find((p) => p.id === this.activeProviderIdSignal()) ??
          providers.find((p) => p.enabled && p.ready !== false) ??
          providers[0];
        this.activeProviderIdSignal.set(current.id);
        this.activeModelSignal.set(current.model);
      }

      this.cliAgentsSignal.set(cliAgents);
      this.replaceProjectRulesContext(rulesBundle.items);
      this.mcpServersSignal.set(mcpServers);
      await this.refreshExposedIdeTools();
      await this.refreshMcpStatuses();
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
      'claude-code': ['anthropic'],
      'gemini-cli': ['gemini'],
      codex: ['openAi'],
    };
    const desiredKinds = kindMatch[setting];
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
    this.updateActiveSession((session) => ({
      ...session,
      providerId: target.id,
      model: target.model,
    }));
  }

  setActiveModel(model: string): void {
    const trimmed = model.trim();
    if (!trimmed) {
      return;
    }
    this.activeModelSignal.set(trimmed);
    this.updateActiveSession((session) => ({
      ...session,
      model: trimmed,
    }));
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
      included,
    };
    this.contextItemsSignal.update((list) => [...list, item]);
    return item;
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

    const requestMessages = this.activeSession().messages.filter(
      (m) => m.id !== assistantMessageId,
    );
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
        },
        (chunk) => {
          if (chunk.deltaText.length > 0) {
            this.appendAssistantDelta(sessionId, assistantMessageId, chunk.deltaText);
          }
          if (chunk.usageTokens !== null) {
            this.lastUsageTokensSignal.set(chunk.usageTokens);
          }
          if (chunk.estimatedCostUsd !== undefined && chunk.estimatedCostUsd !== null) {
            this.lastEstimatedCostUsdSignal.set(chunk.estimatedCostUsd);
          }
        },
        abortController.signal,
      );
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    } finally {
      this.isStreamingSignal.set(false);
      this.activeAbortController = null;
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
    const trimmedName = name.trim();
    const trimmedCmd = command.trim();
    if (!trimmedName || !trimmedCmd) {
      return;
    }
    const server: McpServerConfig = {
      id: this.nextId('mcp'),
      name: trimmedName,
      command: trimmedCmd,
      args: args.map((a) => a.trim()).filter((a) => a.length > 0),
      enabled: true,
      exposeIdeContextOptIn: false,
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
      this.statusMessageSignal.set(
        `MCP server "${status.serverName ?? serverId}" running (${status.toolCount} tools).`,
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
      await this.refreshMcpStatuses();
      this.statusMessageSignal.set(`MCP server "${serverId}" stopped.`);
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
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

  private appendAssistantDelta(sessionId: string, messageId: string, delta: string): void {
    this.sessionsSignal.update((sessions) =>
      sessions.map((session) => {
        if (session.id !== sessionId) {
          return session;
        }
        return {
          ...session,
          messages: session.messages.map((msg) =>
            msg.id === messageId ? { ...msg, content: msg.content + delta } : msg,
          ),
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
