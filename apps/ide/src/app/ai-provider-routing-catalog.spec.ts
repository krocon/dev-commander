import { TestBed } from '@angular/core/testing';
import {
  AI_AGENT_BACKEND_API,
  AI_BACKEND_API,
  AiAgentPanelComponent,
  AiAgentService,
  AiAssistantPanelComponent,
  AiAssistantService,
  ApiProviderConfig,
  DiscoveredModelsResult,
  OFFLINE_MODEL_CATALOG,
  getDefaultModelForProviderKind,
} from '@dev-commander/ide-workbench';
import { afterEach, describe, expect, it } from 'vitest';
import { TauriAiAgentBackend, TauriAiBackend } from './core/backend/tauri-domain-backends';

interface MockTauriInternals {
  invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
  transformCallback: (cb: (payload: unknown) => void) => number;
}

const g = globalThis as unknown as { __TAURI_INTERNALS__?: MockTauriInternals };

describe('Prompt 011: AI Provider Capability Routing, Model Catalog/Discovery, Thinking & Chat Read Tools', () => {
  afterEach(() => {
    delete g.__TAURI_INTERNALS__;
    TestBed.resetTestingModule();
  });

  it('loads shared versioned JSON model catalog with current defaults and zero legacy hardcoded defaults', () => {
    expect(OFFLINE_MODEL_CATALOG.schemaVersion).toBe(1);
    expect(getDefaultModelForProviderKind('anthropic')).toBe('claude-sonnet-5-5');
    expect(getDefaultModelForProviderKind('claudeCodeCli')).toBe('claude-sonnet-5-5');
    expect(getDefaultModelForProviderKind('openAi')).toBe('gpt-6.2-sol');
    expect(getDefaultModelForProviderKind('gemini')).toBe('gemini-4-neon');
    expect(getDefaultModelForProviderKind('localOpenAi')).toBe('qwen2.5-coder:14b');

    const anthropicIds = OFFLINE_MODEL_CATALOG.models
      .filter((m) => m.providerKind === 'anthropic')
      .map((m) => m.id);
    expect(anthropicIds).toContain('claude-fable-5-2');
    expect(anthropicIds).toContain('claude-opus-5-5');
    expect(anthropicIds).toContain('claude-sonnet-5-5');
    expect(anthropicIds).toContain('claude-haiku-5-5');
  });

  it('AiAgentService and AiAgentPanelComponent exclude CLI providers from Agent Loop and show clear ACP (Prompt 013) notice', async () => {
    const calls: { cmd: string; args?: Record<string, unknown> }[] = [];
    const providers: ApiProviderConfig[] = [
      {
        id: 'claude-code-cli',
        kind: 'claudeCodeCli',
        label: 'Claude Code (CLI / Login)',
        model: 'claude-sonnet-5-5',
        baseUrl: 'https://claude.ai',
        apiKeyEnvVar: null,
        enabled: true,
        hasCredentials: true,
        ready: true,
        credentialSource: 'claude-login:max',
        capabilities: {
          supportsHttpChat: false,
          supportsTools: false,
          supportsAgentLoop: false,
          isCli: true,
        },
      },
      {
        id: 'anthropic-claude',
        kind: 'anthropic',
        label: 'Anthropic Claude',
        model: 'claude-sonnet-5-5',
        baseUrl: 'https://api.anthropic.com',
        apiKeyEnvVar: 'ANTHROPIC_API_KEY',
        enabled: true,
        hasCredentials: false,
        ready: false,
        credentialSource: 'missing:ANTHROPIC_API_KEY',
        capabilities: {
          supportsHttpChat: true,
          supportsTools: true,
          supportsAgentLoop: true,
          isCli: false,
        },
      },
    ];

    g.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      invoke: async (cmd, args) => {
        calls.push({ cmd, args });
        if (cmd === 'ai_list_providers') {
          return providers;
        }
        return null;
      },
    };

    TestBed.configureTestingModule({
      imports: [AiAgentPanelComponent],
      providers: [{ provide: AI_AGENT_BACKEND_API, useValue: new TauriAiAgentBackend() }],
    });

    const service = TestBed.inject(AiAgentService);
    await service.refreshProviderReadiness();

    // Must NEVER auto-select claude-code-cli even though it is logged in!
    expect(service.activeProviderId()).toBeNull();
    expect(service.needsProviderSetup()).toBe(true);
    expect(service.compatibleAgentProviders().map((p) => p.id)).toEqual(['anthropic-claude']);
    expect(service.cliProviderNotice()).toContain('ACP');
    expect(service.cliProviderNotice()).toContain('Agent selector');

    // Explicitly attempting to select a CLI provider must be rejected with ACP guidance.
    expect(service.selectProvider('claude-code-cli')).toBe(false);
    expect(service.activeProviderId()).toBeNull();
    expect(service.errorMessage()).toContain('ACP');

    const fixture = TestBed.createComponent(AiAgentPanelComponent);
    fixture.detectChanges();
    const host = fixture.nativeElement as HTMLElement;

    // Provider selector offers only compatible HTTP providers, never claude-code-cli.
    const providerOptions = Array.from(
      host.querySelectorAll<HTMLOptionElement>('#dc-ag-provider option'),
    ).map((opt) => opt.value);
    expect(providerOptions).toEqual(['anthropic-claude']);
    expect(providerOptions).not.toContain('claude-code-cli');

    // Banner clearly surfaces ACP Agent selector guidance.
    const notice = host.querySelector('.dc-ag-cli-notice');
    expect(notice?.textContent).toContain('ACP');
    expect(notice?.textContent).toContain('Agent selector');
    expect(calls.some((c) => c.cmd === 'ai_agent_run')).toBe(false);
  });

  it('AiAssistantPanelComponent discovers models, streams thinking + read tools, preserves blocks across turns, and displays cache + Cost unknown', async () => {
    const callbacks = new Map<number, (payload: unknown) => void>();
    let cbSeq = 1;
    let streamTurn = 0;
    const calls: { cmd: string; args?: Record<string, unknown> }[] = [];

    const discoveryResponse: DiscoveredModelsResult = {
      providerId: 'anthropic-claude',
      providerKind: 'anthropic',
      defaultModel: 'claude-sonnet-5-5',
      models: [
        ...OFFLINE_MODEL_CATALOG.models.filter((m) => m.providerKind === 'anthropic'),
        {
          id: 'claude-custom-preview-9',
          providerKind: 'anthropic',
          displayName: 'Claude Custom Preview 9',
          family: 'discovered',
          contextWindow: 500_000,
          maxOutputTokens: 64_000,
          defaultMaxTokens: 8_192,
          apiMode: 'anthropicMessages',
          supportsTemperature: true,
          supportsTools: true,
          supportsStreamingTools: true,
          supportsPromptCaching: true,
          thinkingMode: 'adaptiveConfigurable',
          allowedThinkingEfforts: ['low', 'medium', 'high'],
          pricing: null,
          discovered: true,
        },
      ],
      fromDiscovery: true,
      fromCache: false,
      fetchedAtMs: Date.now(),
      warning: null,
    };

    g.__TAURI_INTERNALS__ = {
      transformCallback: (cb) => {
        const id = cbSeq++;
        callbacks.set(id, cb);
        return id;
      },
      invoke: async (cmd, args) => {
        calls.push({ cmd, args });
        switch (cmd) {
          case 'ai_list_providers':
            return [
              {
                id: 'anthropic-claude',
                kind: 'anthropic',
                label: 'Anthropic Claude',
                model: 'claude-sonnet-5-5',
                baseUrl: 'https://api.anthropic.com',
                apiKeyEnvVar: 'ANTHROPIC_API_KEY',
                enabled: true,
                hasCredentials: true,
                ready: true,
                credentialSource: 'keyring:ANTHROPIC_API_KEY',
                capabilities: {
                  supportsHttpChat: true,
                  supportsTools: true,
                  supportsAgentLoop: true,
                  isCli: false,
                },
              },
            ];
          case 'ai_discover_models':
            return discoveryResponse;
          case 'ai_claude_auth_status':
            return { agent: 'claudeCode', installed: false, loggedIn: false };
          case 'ai_collect_project_rules':
            return { items: [], totalBytes: 0 };
          case 'ai_detect_cli_agents':
          case 'ai_load_mcp_servers':
          case 'ai_list_exposed_mcp_tools':
          case 'mcp_server_statuses':
            return [];
          case 'ai_stream_chat': {
            streamTurn += 1;
            const cb = Array.from(callbacks.values()).pop();
            if (streamTurn === 1) {
              cb?.({
                index: 0,
                message: {
                  deltaText: '',
                  deltaThinking: 'Checking src/main.rs first.',
                  done: false,
                  finishReason: null,
                  usageTokens: null,
                },
              });
              cb?.({
                index: 1,
                message: {
                  deltaText: '',
                  thinkingSignature: 'sig_part_A_',
                  done: false,
                  finishReason: null,
                  usageTokens: null,
                },
              });
              cb?.({
                index: 2,
                message: {
                  deltaText: '',
                  thinkingSignature: 'sig_part_B',
                  done: false,
                  finishReason: null,
                  usageTokens: null,
                },
              });
              cb?.({
                index: 3,
                message: {
                  deltaText: '',
                  redactedThinking: 'opaque_redacted_block',
                  done: false,
                  finishReason: null,
                  usageTokens: null,
                },
              });
              cb?.({
                index: 4,
                message: {
                  deltaText: '',
                  toolExecutionEvent: {
                    callId: 't1',
                    toolName: 'read_file',
                    status: 'running',
                    summary: 'Reading src/main.rs...',
                  },
                  done: false,
                  finishReason: null,
                  usageTokens: null,
                },
              });
              cb?.({
                index: 5,
                message: {
                  deltaText: '',
                  toolExecutionEvent: {
                    callId: 't1',
                    toolName: 'read_file',
                    status: 'completed',
                    summary: 'Read 42 lines from src/main.rs',
                  },
                  done: false,
                  finishReason: null,
                  usageTokens: null,
                },
              });
              cb?.({
                index: 6,
                message: {
                  deltaText: 'Turn 1 answer.',
                  done: false,
                  finishReason: null,
                  usageTokens: null,
                },
              });
              cb?.({
                index: 7,
                message: {
                  deltaText: '',
                  done: true,
                  finishReason: 'end_turn',
                  usageTokens: 1250,
                  inputTokens: 200,
                  outputTokens: 50,
                  cacheCreationInputTokens: 600,
                  cacheReadInputTokens: 400,
                  thinkingTokens: 80,
                  estimatedCostUsd: 0.0042,
                  costKnown: true,
                },
              });
              return { text: 'Turn 1 answer.', cancelled: false };
            }

            // Turn 2: unknown model reports costKnown=false.
            cb?.({
              index: 0,
              message: {
                deltaText: 'Turn 2 answer.',
                done: true,
                finishReason: 'end_turn',
                usageTokens: 120,
                inputTokens: 90,
                outputTokens: 30,
                estimatedCostUsd: null,
                costKnown: false,
              },
            });
            return { text: 'Turn 2 answer.', cancelled: false };
          }
          default:
            return null;
        }
      },
    };

    TestBed.configureTestingModule({
      imports: [AiAssistantPanelComponent],
      providers: [{ provide: AI_BACKEND_API, useValue: new TauriAiBackend() }],
    });

    const fixture = TestBed.createComponent(AiAssistantPanelComponent);
    const service = TestBed.inject(AiAssistantService);
    await service.initialize('/tmp/ws');
    await Promise.resolve();
    fixture.detectChanges();

    const host = fixture.nativeElement as HTMLElement;
    expect(calls.some((c) => c.cmd === 'ai_discover_models')).toBe(true);

    // Discovered novel model appears in the model dropdown.
    const modelOptions = Array.from(
      host.querySelectorAll<HTMLOptionElement>('#dc-ai-model-select option'),
    ).map((opt) => opt.value);
    expect(modelOptions).toContain('claude-sonnet-5-5');
    expect(modelOptions).toContain('claude-custom-preview-9');

    // Refresh button forces fresh discovery.
    const refreshBtn = host.querySelector<HTMLButtonElement>(
      'button[aria-label="Refresh provider models"]',
    );
    expect(refreshBtn).toBeTruthy();
    refreshBtn!.click();
    await Promise.resolve();
    expect(
      calls.some((c) => c.cmd === 'ai_discover_models' && c.args?.['forceRefresh'] === true),
    ).toBe(true);

    // Selecting adaptiveRequired model (claude-opus-5-5) never offers Thinking: Off.
    service.setActiveModel('claude-opus-5-5');
    fixture.detectChanges();
    const opusThinkingOpts = Array.from(
      host.querySelectorAll<HTMLOptionElement>('#dc-ai-thinking-select option'),
    ).map((opt) => opt.value);
    expect(opusThinkingOpts).not.toContain('off');

    // Configure claude-sonnet-5-5 with High thinking & custom system prompt, then send Turn 1.
    service.setActiveModel('claude-sonnet-5-5');
    service.setThinkingEffort('high');
    service.setCustomSystemPrompt('Be concise and cite files.');
    fixture.detectChanges();

    await service.sendMessage('Inspect src/main.rs');
    fixture.detectChanges();

    const streamCall1 = calls.find((c) => c.cmd === 'ai_stream_chat');
    expect(streamCall1?.args?.['systemPrompt']).toBe('Be concise and cite files.');
    expect(streamCall1?.args?.['thinking']).toEqual({ enabled: true, effort: 'high' });
    expect(streamCall1?.args?.['enableReadTools']).toBe(true);

    // Collapsible <details> thinking block, read tool pill, cache stats, and exact cost render cleanly.
    const thinkingDetails = host.querySelector<HTMLDetailsElement>('details.dc-ai-thinking');
    expect(thinkingDetails).toBeTruthy();
    expect(thinkingDetails?.querySelector('summary')?.textContent).toContain('1 redacted');
    expect(thinkingDetails?.querySelector('.dc-ai-thinking-body')?.textContent).toContain(
      'Checking src/main.rs first.',
    );
    expect(host.querySelector('.dc-ai-tool-pill')?.textContent).toContain('read_file');
    expect(host.querySelector('.dc-ai-tool-pill')?.getAttribute('data-status')).toBe('completed');

    const usageFooter1 = host.querySelector('.dc-ai-usage-summary')?.textContent ?? '';
    expect(usageFooter1).toContain('cache read 400, write 600');
    expect(usageFooter1).toContain('$0.0042');

    // Switch to unknown-price discovered model and send Turn 2; verify verbatim blocks round-trip + "Cost unknown".
    service.setActiveModel('claude-custom-preview-9');
    await service.sendMessage('Follow-up question');
    fixture.detectChanges();

    const streamCalls = calls.filter((c) => c.cmd === 'ai_stream_chat');
    expect(streamCalls).toHaveLength(2);
    const sentMessages = streamCalls[1].args?.['messages'] as {
      role: string;
      blocks?: readonly { type: string; thinking?: string; signature?: string; data?: string }[];
    }[];
    const priorAssistant = sentMessages.find((m) => m.role === 'assistant');
    expect(priorAssistant?.blocks).toEqual([
      {
        type: 'thinking',
        thinking: 'Checking src/main.rs first.',
        signature: 'sig_part_A_sig_part_B',
      },
      {
        type: 'redactedThinking',
        data: 'opaque_redacted_block',
      },
      {
        type: 'text',
        text: 'Turn 1 answer.',
      },
    ]);

    const usageFooter2 = host.querySelector('.dc-ai-usage-summary')?.textContent ?? '';
    expect(usageFooter2).toContain('Cost unknown');
    expect(usageFooter2).not.toContain('$0.0042');
  });

  it('clamps thinkingEffort when switching to a model with narrower allowedThinkingEfforts and refreshes models after saving an API key', async () => {
    const calls: { cmd: string; args?: Record<string, unknown> }[] = [];
    const geminiProvider: ApiProviderConfig = {
      id: 'google-gemini',
      kind: 'gemini',
      label: 'Google Gemini',
      model: 'gemini-4-neon',
      baseUrl: 'https://generativelanguage.googleapis.com',
      apiKeyEnvVar: 'GEMINI_API_KEY',
      enabled: true,
      hasCredentials: false,
      ready: false,
      credentialSource: 'missing:GEMINI_API_KEY',
      capabilities: {
        supportsHttpChat: true,
        supportsTools: true,
        supportsAgentLoop: true,
        isCli: false,
      },
    };

    g.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      invoke: async (cmd, args) => {
        calls.push({ cmd, args });
        switch (cmd) {
          case 'ai_list_providers':
            return [geminiProvider];
          case 'ai_set_provider_api_key':
            return [
              {
                ...geminiProvider,
                hasCredentials: true,
                ready: true,
                credentialSource: 'keyring:GEMINI_API_KEY',
              },
            ];
          case 'ai_discover_models':
            return {
              providerId: 'google-gemini',
              providerKind: 'gemini',
              defaultModel: 'gemini-4-neon',
              models: OFFLINE_MODEL_CATALOG.models.filter((m) => m.providerKind === 'gemini'),
              fromDiscovery: true,
              fromCache: false,
              fetchedAtMs: Date.now(),
              warning: null,
            };
          case 'ai_claude_auth_status':
            return { agent: 'claudeCode', installed: false, loggedIn: false };
          case 'ai_collect_project_rules':
            return { items: [], totalBytes: 0 };
          case 'ai_detect_cli_agents':
          case 'ai_load_mcp_servers':
          case 'ai_list_exposed_mcp_tools':
          case 'mcp_server_statuses':
            return [];
          default:
            return null;
        }
      },
    };

    TestBed.configureTestingModule({
      providers: [{ provide: AI_BACKEND_API, useValue: new TauriAiBackend() }],
    });

    const service = TestBed.inject(AiAssistantService);
    await service.initialize('/tmp/ws');
    await Promise.resolve();

    // Save API key -> must force-refresh model discovery for that provider.
    const saved = await service.saveProviderApiKey('google-gemini', 'AIza-test-key-123456789');
    expect(saved).toBe(true);
    await Promise.resolve();
    expect(
      calls.some(
        (c) =>
          c.cmd === 'ai_discover_models' &&
          c.args?.['providerId'] === 'google-gemini' &&
          c.args?.['forceRefresh'] === true,
      ),
    ).toBe(true);

    // gemini-4-neon supports 'xhigh'; switching to gemini-3.8-flash must clamp effort to 'high'.
    service.setActiveModel('gemini-4-neon');
    service.setThinkingEffort('xhigh');
    expect(service.thinkingEffort()).toBe('xhigh');

    service.setActiveModel('gemini-3.8-flash');
    expect(service.thinkingEffort()).toBe('high');
    expect(service.effectiveThinkingConfig()).toEqual({ enabled: true, effort: 'high' });
  });
});
