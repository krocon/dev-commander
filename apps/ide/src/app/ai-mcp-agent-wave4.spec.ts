import { TestBed } from '@angular/core/testing';
import {
  AI_AGENT_BACKEND_API,
  AI_BACKEND_API,
  AiAgentPanelComponent,
  AiAgentService,
  AiAssistantPanelComponent,
  AiAssistantService,
  BrowserAiBackendFake,
} from '@dev-commander/ide-workbench';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { TauriAiAgentBackend, TauriAiBackend } from './core/backend/tauri-domain-backends';

interface MockTauriInternals {
  invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
  transformCallback: (cb: (payload: unknown) => void) => number;
}

const g = globalThis as unknown as { __TAURI_INTERNALS__?: MockTauriInternals };

describe('Prompt 055: Live AI Providers, MCP Client & Autonomous Agent IPC', () => {
  afterEach(() => {
    delete g.__TAURI_INTERNALS__;
    TestBed.resetTestingModule();
  });

  it('TauriAiBackend implements AiBackendApi directly (zero BrowserAiBackendFake inheritance) and streams via IPC Channel', async () => {
    const callbacks = new Map<number, (payload: unknown) => void>();
    let cbSeq = 1;
    const calls: { cmd: string; args?: Record<string, unknown> }[] = [];

    g.__TAURI_INTERNALS__ = {
      transformCallback: (cb) => {
        const id = cbSeq++;
        callbacks.set(id, cb);
        return id;
      },
      invoke: async (cmd, args) => {
        calls.push({ cmd, args });
        if (cmd === 'ai_list_providers') {
          return [
            {
              id: 'anthropic-claude',
              kind: 'anthropic',
              label: 'Anthropic Claude',
              model: 'claude-sonnet-4-5',
              baseUrl: 'https://api.anthropic.com',
              apiKeyEnvVar: 'ANTHROPIC_API_KEY',
              enabled: true,
              hasCredentials: false,
              ready: false,
              credentialSource: 'missing:ANTHROPIC_API_KEY',
            },
          ];
        }
        if (cmd === 'ai_stream_chat') {
          const cb = Array.from(callbacks.values()).pop();
          cb?.({
            index: 0,
            message: { deltaText: 'Hello ', done: false, finishReason: null, usageTokens: null },
          });
          cb?.({
            index: 1,
            message: { deltaText: 'Live!', done: true, finishReason: 'stop', usageTokens: 42 },
          });
          return { text: 'Hello Live!', cancelled: false };
        }
        if (cmd === 'mcp_start_server') {
          return {
            serverId: 'mcp-1',
            transport: 'stdio',
            health: 'running',
            serverName: 'dc-mcp',
            toolCount: 2,
            resourceCount: 1,
            recentStderr: [],
          };
        }
        if (cmd === 'mcp_list_tools') {
          return [{ serverId: 'mcp-1', name: 'echo', description: 'Echo', inputSchema: {} }];
        }
        if (cmd === 'ai_generate_inline_code') {
          return {
            originalCode: 'const x = 1;',
            proposedCode: 'const x: number = 1;',
            summary: 'Added explicit type',
            providerLabel: 'Anthropic Claude',
            model: 'claude-sonnet-4-5',
          };
        }
        return null;
      },
    };

    const backend = new TauriAiBackend();
    expect(backend instanceof BrowserAiBackendFake).toBe(false);

    const providers = await backend.listProviders();
    expect(providers).toHaveLength(1);
    expect(providers[0].hasCredentials).toBe(false);

    const chunks: string[] = [];
    const controller = new AbortController();
    await backend.streamChat(
      {
        providerId: 'anthropic-claude',
        model: 'claude-sonnet-4-5',
        messages: [{ id: '1', role: 'user', content: 'hi', timestamp: '' }],
        context: { items: [], totalBytes: 0 },
        workspaceRoot: '/tmp/ws',
      },
      (chunk) => chunks.push(chunk.deltaText),
      controller.signal,
    );
    expect(chunks.join('')).toBe('Hello Live!');
    expect(calls.some((c) => c.cmd === 'ai_stream_chat')).toBe(true);

    const inline = await backend.generateInlineCode({
      providerId: 'anthropic-claude',
      model: 'claude-sonnet-4-5',
      filePath: 'src/a.ts',
      language: 'typescript',
      originalCode: 'const x = 1;',
      prompt: 'Add explicit type',
    });
    expect(inline.proposedCode).toBe('const x: number = 1;');

    const status = await backend.startMcpServer('mcp-1', '/tmp/ws');
    expect(status.health).toBe('running');
    const tools = await backend.listMcpTools('mcp-1');
    expect(tools[0].name).toBe('echo');
  });

  it('AiAgentService with TauriAiAgentBackend starts clean without fake INITIAL_* demos and renders setup banner when unconfigured', async () => {
    const invokeSpy = vi.fn(async (cmd: string) => {
      if (cmd === 'ai_list_providers') {
        return [
          {
            id: 'anthropic-claude',
            kind: 'anthropic',
            label: 'Anthropic Claude',
            model: 'claude-sonnet-4-5',
            baseUrl: 'https://api.anthropic.com',
            apiKeyEnvVar: 'ANTHROPIC_API_KEY',
            enabled: true,
            hasCredentials: false,
            ready: false,
            credentialSource: 'missing:ANTHROPIC_API_KEY',
          },
        ];
      }
      if (cmd === 'ai_code_review_live') {
        return [
          {
            id: 'rev-1',
            filePath: 'src/lib.rs',
            line: 12,
            category: 'security',
            severity: 'high',
            title: 'Avoid unvalidated path join',
            message: 'Use confined path resolution.',
            suggestedFix: 'resolve_confined_relative_path',
            dismissed: false,
          },
        ];
      }
      if (cmd === 'ai_codebase_qa_live') {
        return {
          question: 'Where is auth?',
          answer: 'Auth is verified in src/auth.rs:1.',
          citations: [{ filePath: 'src/auth.rs', line: 1, snippet: 'pub fn verify() {}' }],
          budget: { usedTokens: 120, maxTokens: 128000, excludedByIgnore: 1, redactedSecrets: 0 },
        };
      }
      return [];
    });

    g.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      invoke: invokeSpy,
    };

    TestBed.configureTestingModule({
      imports: [AiAgentPanelComponent],
      providers: [{ provide: AI_AGENT_BACKEND_API, useValue: new TauriAiAgentBackend() }],
    });

    const service = TestBed.inject(AiAgentService);
    await service.refreshProviderReadiness();

    // ZERO hardcoded INITIAL_* demos in live desktop mode!
    expect(service.isLiveMode()).toBe(true);
    expect(service.runStatus()).toBe('idle');
    expect(service.planSteps()).toHaveLength(0);
    expect(service.toolTrace()).toHaveLength(0);
    expect(service.changeSetFiles()).toHaveLength(0);
    expect(service.checkpoints()).toHaveLength(0);
    expect(service.reviewFindings()).toHaveLength(0);
    expect(service.qaHistory()).toHaveLength(0);
    expect(service.needsProviderSetup()).toBe(true);

    const fixture = TestBed.createComponent(AiAgentPanelComponent);
    fixture.detectChanges();
    const text = fixture.nativeElement.textContent as string;
    expect(text).toContain('Connect Claude, OpenAI, Gemini or Local Ollama');
    expect(text).toContain('Live');

    service.setWorkspaceRoot('/tmp/demo');
    service.runReview('uncommitted');
    await vi.waitFor(() => expect(service.reviewFindings()).toHaveLength(1));
    expect(service.reviewFindings()[0].title).toBe('Avoid unvalidated path join');

    service.askCodebase('Where is auth?');
    await vi.waitFor(() => expect(service.qaHistory()).toHaveLength(1));
    expect(service.qaHistory()[0].citations[0].relPath).toBe('src/auth.rs');
  });

  it('AiAssistantPanelComponent displays clear setup onboarding banner when active provider lacks API credentials', async () => {
    g.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      invoke: async (cmd) => {
        if (cmd === 'ai_list_providers') {
          return [
            {
              id: 'anthropic-claude',
              kind: 'anthropic',
              label: 'Anthropic Claude',
              model: 'claude-sonnet-4-5',
              baseUrl: 'https://api.anthropic.com',
              apiKeyEnvVar: 'ANTHROPIC_API_KEY',
              enabled: true,
              hasCredentials: false,
              ready: false,
              credentialSource: 'missing:ANTHROPIC_API_KEY',
            },
            {
              id: 'local-ollama',
              kind: 'localOpenAi',
              label: 'Local Ollama',
              model: 'qwen2.5-coder:14b',
              baseUrl: 'http://127.0.0.1:11434',
              apiKeyEnvVar: null,
              enabled: true,
              hasCredentials: true,
              ready: true,
              credentialSource: 'local-no-key',
            },
          ];
        }
        if (cmd === 'ai_collect_project_rules') {
          return { items: [], totalBytes: 0 };
        }
        return [];
      },
    };

    TestBed.configureTestingModule({
      imports: [AiAssistantPanelComponent],
      providers: [{ provide: AI_BACKEND_API, useValue: new TauriAiBackend() }],
    });

    const fixture = TestBed.createComponent(AiAssistantPanelComponent);
    const service = TestBed.inject(AiAssistantService);
    await service.initialize('/tmp/ws');
    fixture.detectChanges();

    expect(service.activeProviderNeedsSetup()).toBe(true);
    const text = fixture.nativeElement.textContent as string;
    expect(text).toContain('Connect Claude, OpenAI, Gemini or Local Ollama');
    expect(text).toContain('ANTHROPIC_API_KEY');

    // Switching to Local Ollama resolves the setup banner immediately.
    service.selectLocalOllama();
    fixture.detectChanges();
    expect(service.activeProviderNeedsSetup()).toBe(false);
  });
});
