import { TestBed } from '@angular/core/testing';
import {
  GIT_BACKEND_API,
  GitCommitSidebarComponent,
  InMemoryGitBackend,
} from '@dev-commander/git-browser';
import {
  AI_BACKEND_API,
  AiAssistantPanelComponent,
  AiAssistantService,
  ApiProviderConfig,
  CliAuthStatus,
} from '@dev-commander/ide-workbench';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { TauriAiBackend, TauriGitBackend } from './core/backend/tauri-domain-backends';

interface MockTauriInternals {
  invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
  transformCallback: (cb: (payload: unknown) => void) => number;
}

const g = globalThis as unknown as { __TAURI_INTERNALS__?: MockTauriInternals };

describe('Claude Code Browser Login & OS Keychain API Key Storage', () => {
  afterEach(() => {
    delete g.__TAURI_INTERNALS__;
    TestBed.resetTestingModule();
  });

  it('connects Claude Code via 1-click browser login and switches to Claude Code CLI provider', async () => {
    let claudeLoggedIn = false;
    const calls: { cmd: string; args?: Record<string, unknown> }[] = [];

    const buildProviders = (): ApiProviderConfig[] => [
      {
        id: 'claude-code-cli',
        kind: 'claudeCodeCli',
        label: 'Claude Code (CLI / Login)',
        model: 'sonnet',
        baseUrl: 'https://claude.ai',
        apiKeyEnvVar: null,
        enabled: true,
        hasCredentials: claudeLoggedIn,
        ready: claudeLoggedIn,
        credentialSource: claudeLoggedIn ? 'claude-login:max' : 'claude-login-required',
      },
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

    const buildAuthStatus = (): CliAuthStatus => ({
      agent: 'claudeCode',
      installed: true,
      loggedIn: claudeLoggedIn,
      authMethod: claudeLoggedIn ? 'claude.ai' : null,
      accountLabel: claudeLoggedIn ? 'dev@example.com' : null,
      subscription: claudeLoggedIn ? 'max' : null,
      detail: null,
    });

    g.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      invoke: async (cmd, args) => {
        calls.push({ cmd, args });
        switch (cmd) {
          case 'ai_list_providers':
            return buildProviders();
          case 'ai_detect_cli_agents':
            return [
              {
                id: 'cli-claude-code',
                kind: 'claudeCode',
                label: 'Claude Code',
                binary: 'claude',
                defaultArgs: [],
                available: true,
              },
            ];
          case 'ai_claude_auth_status':
            return buildAuthStatus();
          case 'ai_claude_auth_login':
            claudeLoggedIn = true;
            return buildAuthStatus();
          case 'ai_claude_auth_logout':
            claudeLoggedIn = false;
            return buildAuthStatus();
          case 'ai_collect_project_rules':
            return { items: [], totalBytes: 0 };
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
      imports: [AiAssistantPanelComponent],
      providers: [{ provide: AI_BACKEND_API, useValue: new TauriAiBackend() }],
    });

    const fixture = TestBed.createComponent(AiAssistantPanelComponent);
    const service = TestBed.inject(AiAssistantService);
    await service.initialize('/tmp/ws');
    fixture.detectChanges();

    expect(service.activeProviderNeedsSetup()).toBe(true);
    const host = fixture.nativeElement as HTMLElement;
    expect(host.textContent).toContain('Sign in with Claude (Browser)');

    const signInBtn = Array.from(host.querySelectorAll('button')).find((btn) =>
      btn.textContent?.includes('Sign in with Claude (Browser)'),
    );
    expect(signInBtn).toBeTruthy();
    signInBtn!.click();
    await vi.waitFor(() => expect(service.claudeCodeLoggedIn()).toBe(true));
    fixture.detectChanges();

    expect(calls.some((c) => c.cmd === 'ai_claude_auth_login')).toBe(true);
    expect(service.activeProviderId()).toBe('claude-code-cli');
    expect(service.activeProviderNeedsSetup()).toBe(false);
    expect(host.querySelector('.dc-ai-key-badge')?.textContent).toContain('Claude Login');

    await service.signOutClaude();
    fixture.detectChanges();
    expect(calls.some((c) => c.cmd === 'ai_claude_auth_logout')).toBe(true);
    expect(service.claudeCodeLoggedIn()).toBe(false);
    expect(service.activeProviderNeedsSetup()).toBe(true);
  });

  it('saves and removes an API key in OS Keychain and emits console URL from the inline drawer', async () => {
    const storedKeys = new Map<string, string>();
    const calls: { cmd: string; args?: Record<string, unknown> }[] = [];

    const buildProviders = (): ApiProviderConfig[] => [
      {
        id: 'anthropic-claude',
        kind: 'anthropic',
        label: 'Anthropic Claude',
        model: 'claude-sonnet-4-5',
        baseUrl: 'https://api.anthropic.com',
        apiKeyEnvVar: 'ANTHROPIC_API_KEY',
        enabled: true,
        hasCredentials: storedKeys.has('anthropic-claude'),
        ready: storedKeys.has('anthropic-claude'),
        credentialSource: storedKeys.has('anthropic-claude')
          ? 'keyring:ANTHROPIC_API_KEY'
          : 'missing:ANTHROPIC_API_KEY',
      },
    ];

    g.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      invoke: async (cmd, args) => {
        calls.push({ cmd, args });
        switch (cmd) {
          case 'ai_list_providers':
            return buildProviders();
          case 'ai_set_provider_api_key':
            storedKeys.set(String(args?.['providerId'] ?? ''), String(args?.['apiKey'] ?? ''));
            return buildProviders();
          case 'ai_delete_provider_api_key':
            storedKeys.delete(String(args?.['providerId'] ?? ''));
            return buildProviders();
          case 'ai_claude_auth_status':
            return {
              agent: 'claudeCode',
              installed: false,
              loggedIn: false,
            };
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
      imports: [AiAssistantPanelComponent],
      providers: [{ provide: AI_BACKEND_API, useValue: new TauriAiBackend() }],
    });

    const fixture = TestBed.createComponent(AiAssistantPanelComponent);
    const cmp = fixture.componentInstance;
    const service = TestBed.inject(AiAssistantService);
    const openedUrls: string[] = [];
    cmp.openExternalUrl.subscribe((url) => openedUrls.push(url));

    await service.initialize('/tmp/ws');
    fixture.detectChanges();

    const host = fixture.nativeElement as HTMLElement;
    const connectBtn = Array.from(host.querySelectorAll('button')).find((btn) =>
      btn.textContent?.includes('Connect API Key'),
    );
    expect(connectBtn).toBeTruthy();
    connectBtn!.click();
    fixture.detectChanges();

    const consoleBtn = Array.from(host.querySelectorAll('button')).find((btn) =>
      btn.textContent?.includes('Open Console in Browser'),
    );
    expect(consoleBtn).toBeTruthy();
    consoleBtn!.click();
    expect(openedUrls).toEqual(['https://console.anthropic.com/settings/keys']);

    const input = host.querySelector<HTMLInputElement>('#dc-ai-key-input');
    expect(input).toBeTruthy();
    input!.value = 'sk-ant-test-key-value-123';
    input!.dispatchEvent(new Event('input'));
    fixture.detectChanges();

    const form = host.querySelector<HTMLFormElement>('.dc-ai-key-form');
    expect(form).toBeTruthy();
    form!.dispatchEvent(new Event('submit'));
    await vi.waitFor(() => expect(service.activeProviderHasStoredKey()).toBe(true));
    fixture.detectChanges();

    expect(calls.some((c) => c.cmd === 'ai_set_provider_api_key')).toBe(true);
    expect(service.activeProviderNeedsSetup()).toBe(false);
    expect(host.querySelector('.dc-ai-key-badge')?.textContent).toContain('Keychain');

    // Open drawer again and remove stored keychain key.
    host.querySelector<HTMLButtonElement>('.dc-ai-key-badge')?.click();
    fixture.detectChanges();
    const removeBtn = Array.from(host.querySelectorAll('button')).find((btn) =>
      btn.textContent?.includes('Remove Keychain Key'),
    );
    expect(removeBtn).toBeTruthy();
    removeBtn!.click();
    await vi.waitFor(() => expect(service.activeProviderHasStoredKey()).toBe(false));
    fixture.detectChanges();

    expect(calls.some((c) => c.cmd === 'ai_delete_provider_api_key')).toBe(true);
    expect(service.activeProviderNeedsSetup()).toBe(true);
  });

  it('renders Markdown and sanitized HTML in assistant messages while stripping unsafe scripts and keeping code cards', async () => {
    const callbacks = new Map<number, (payload: unknown) => void>();
    let cbSeq = 1;

    g.__TAURI_INTERNALS__ = {
      transformCallback: (cb) => {
        const id = cbSeq++;
        callbacks.set(id, cb);
        return id;
      },
      invoke: async (cmd) => {
        if (cmd === 'ai_list_providers') {
          return [
            {
              id: 'claude-code-cli',
              kind: 'claudeCodeCli',
              label: 'Claude Code (CLI / Login)',
              model: 'sonnet',
              baseUrl: 'https://claude.ai',
              apiKeyEnvVar: null,
              enabled: true,
              hasCredentials: true,
              ready: true,
              credentialSource: 'claude-login:max',
            },
          ];
        }
        if (cmd === 'ai_claude_auth_status') {
          return {
            agent: 'claudeCode',
            installed: true,
            loggedIn: true,
            authMethod: 'claude.ai',
            subscription: 'max',
          };
        }
        if (cmd === 'ai_stream_chat') {
          const cb = Array.from(callbacks.values()).pop();
          const reply = [
            '### Summary',
            '',
            'Uses **bold**, `inlineCode`, and <b>safe HTML</b> with [Anthropic](https://anthropic.com).',
            '<script>window.__xss = 1;</script>',
            '',
            '```ts',
            'export const ok = true;',
            '```',
          ].join('\n');
          cb?.({
            index: 0,
            message: { deltaText: reply, done: true, finishReason: 'stop', usageTokens: 42 },
          });
          return { text: reply, cancelled: false };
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
    const cmp = fixture.componentInstance;
    const service = TestBed.inject(AiAssistantService);
    const openedUrls: string[] = [];
    cmp.openExternalUrl.subscribe((url) => openedUrls.push(url));

    await service.initialize('/tmp/ws');
    await service.sendMessage('Explain <div class="raw">literal prompt</div>');
    fixture.detectChanges();

    const host = fixture.nativeElement as HTMLElement;
    const md = host.querySelector('.dc-ai-msg.assistant .dc-ai-markdown');
    expect(md).toBeTruthy();
    expect(md?.querySelector('h3')?.textContent?.trim()).toBe('Summary');
    expect(md?.querySelector('strong')?.textContent).toBe('bold');
    expect(md?.querySelector('code')?.textContent).toBe('inlineCode');
    expect(md?.querySelector('b')?.textContent).toBe('safe HTML');
    expect(md?.querySelector('script')).toBeNull();

    const link = md?.querySelector<HTMLAnchorElement>('a[href="https://anthropic.com"]');
    expect(link).toBeTruthy();
    link!.click();
    expect(openedUrls).toEqual(['https://anthropic.com']);

    // Fenced code blocks still render inside interactive code cards.
    expect(host.querySelector('.dc-ai-msg.assistant .dc-ai-code-card')?.textContent).toContain(
      'export const ok = true;',
    );
    // User prompt keeps literal text intact without executing or stripping angle brackets.
    expect(host.querySelector('.dc-ai-msg.user .dc-ai-text-block')?.textContent).toContain(
      '<div class="raw">literal prompt</div>',
    );
  });

  it('forwards resolved active Claude Code CLI provider and model from GitCommitSidebarComponent to ai_git_generate_commit_message', async () => {
    const calls: { cmd: string; args?: Record<string, unknown> }[] = [];

    g.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      invoke: async (cmd, args) => {
        calls.push({ cmd, args });
        switch (cmd) {
          case 'ai_list_providers':
            return [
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
          case 'ai_claude_auth_status':
            return {
              agent: 'claudeCode',
              installed: true,
              loggedIn: true,
              authMethod: 'claude.ai',
              accountLabel: 'krocon@gmail.com',
              subscription: 'max',
            };
          case 'ai_collect_project_rules':
            return { items: [], totalBytes: 0 };
          case 'git_status':
            return {
              repoPath: '/repo',
              branch: 'main',
              headHash: 'abc1234',
              ahead: 0,
              behind: 0,
              detached: false,
              files: [
                {
                  path: 'packages/ui-kit/src/i18n/catalogs/en-core.ts',
                  status: 'modified',
                  staged: true,
                  unstaged: false,
                },
              ],
            };
          case 'ai_git_generate_commit_message':
            return {
              message: 'fix(ai): resolve Claude Code CLI provider for git commit messages',
              styleDetected: 'conventional',
              excludedFiles: 0,
              redactedSecrets: 0,
              truncated: false,
              providerLabel: 'Claude Code (CLI / Login)',
              model: 'claude-sonnet-5-5',
            };
          default:
            return [];
        }
      },
    };

    const gitBackend = new TauriGitBackend();
    TestBed.configureTestingModule({
      imports: [GitCommitSidebarComponent],
      providers: [
        { provide: AI_BACKEND_API, useValue: new TauriAiBackend() },
        { provide: GIT_BACKEND_API, useValue: gitBackend },
      ],
    });

    const aiService = TestBed.inject(AiAssistantService);
    expect(aiService.resolvedActiveProviderId()).toBeNull();
    await aiService.initialize('/repo');
    expect(aiService.hasConfiguredProvider()).toBe(true);
    expect(aiService.resolvedActiveProviderId()).toBe('claude-code-cli');
    expect(aiService.resolvedActiveModel()).toBe('claude-sonnet-5-5');

    const fixture = TestBed.createComponent(GitCommitSidebarComponent);
    fixture.componentRef.setInput('repoPath', '/repo');
    fixture.componentRef.setInput('aiAvailable', aiService.hasConfiguredProvider());
    fixture.componentRef.setInput('aiProviderId', aiService.resolvedActiveProviderId());
    fixture.componentRef.setInput('aiModel', aiService.resolvedActiveModel());
    fixture.detectChanges();
    await fixture.componentInstance.reloadStatus();
    await fixture.componentInstance.generateCommitMessage();

    const commitCall = calls.find((c) => c.cmd === 'ai_git_generate_commit_message');
    expect(commitCall?.args).toEqual({
      repoPath: '/repo',
      providerId: 'claude-code-cli',
      model: 'claude-sonnet-5-5',
    });
    expect(fixture.componentInstance.commitMessage()).toBe(
      'fix(ai): resolve Claude Code CLI provider for git commit messages',
    );

    // Ensure InMemoryGitBackend remains untouched for non-desktop mode.
    expect(new InMemoryGitBackend()).toBeTruthy();
  });
});
