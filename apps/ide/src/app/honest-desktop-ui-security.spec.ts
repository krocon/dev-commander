import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import {
  AI_AGENT_BACKEND_API,
  AiAgentBackendApi,
  AiAgentPanelComponent,
  AiAgentService,
  COLLAB_BACKEND_API,
  CollabPanelComponent,
  CollabService,
  CreateGistDialogComponent,
  DEBUG_BACKEND_API,
  DebugService,
  MARKETPLACE_BACKEND_API,
  MarketplacePanelComponent,
  MarketplaceService,
  PROFILER_BACKEND_API,
  ProfilerPanelComponent,
  ProfilerService,
  REMOTE_K8S_BACKEND_API,
  RemoteK8sPanelComponent,
  RemoteWorkspaceService,
  SECURITY_CENTER_BACKEND_API,
  SecurityCenterService,
  WEB_STUDIO_BACKEND_API,
  WebStudioPanelComponent,
  WebStudioService,
} from '@dev-commander/ide-workbench';
import { DESKTOP_RUNTIME, DesktopRuntimeService } from '@dev-commander/ui-kit';
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  TauriAiAgentBackend,
  TauriCollabBackend,
  TauriProfilerBackend,
  TauriRemoteK8sBackend,
  TauriWebStudioBackend,
} from './core/backend/tauri-domain-backends';

describe('Prompt 009: Honest Desktop UI, Workspace Trust & AI Agent Sandbox Hardening', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  it('DesktopRuntimeService exposes the central desktop runtime signal without scattered window checks', () => {
    TestBed.configureTestingModule({
      providers: [{ provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() }],
    });
    const runtime = TestBed.inject(DesktopRuntimeService);
    expect(runtime.isDesktopRuntime()).toBe(true);
    expect(runtime.isBrowserFakeMode()).toBe(false);
  });

  it('hides "+ Simulate Guest" in desktop mode and blocks simulateIncomingGuest()', () => {
    TestBed.configureTestingModule({
      imports: [CollabPanelComponent],
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: COLLAB_BACKEND_API, useValue: new TauriCollabBackend() },
      ],
    });
    const collab = TestBed.inject(CollabService);
    collab.sessionActive.set(true);
    const fixture = TestBed.createComponent(CollabPanelComponent);
    fixture.detectChanges();

    const text = fixture.nativeElement.textContent as string;
    expect(text).not.toContain('Simulate Guest');

    // Guard in service also refuses synthetic guest requests in desktop mode
    collab.simulateIncomingGuest();
    expect(collab.pendingRequests()).toHaveLength(0);
  });

  it('hides "Capture Ping" in desktop mode and restricts preview iframe URLs to started preview ports', () => {
    TestBed.configureTestingModule({
      imports: [WebStudioPanelComponent],
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: WEB_STUDIO_BACKEND_API, useValue: new TauriWebStudioBackend() },
      ],
    });
    const studio = TestBed.inject(WebStudioService);
    const fixture = TestBed.createComponent(WebStudioPanelComponent);
    fixture.detectChanges();

    const text = fixture.nativeElement.textContent as string;
    expect(text).not.toContain('Capture Ping');

    // Service refuses synthetic network ping in desktop mode
    studio.simulateNetworkRequest();
    expect(studio.networkRows()).toHaveLength(0);

    // Unstarted arbitrary localhost port MUST be rejected in desktop mode
    studio.setPreviewUrl('http://127.0.0.1:9222/json');
    fixture.detectChanges();
    expect(fixture.componentInstance.safePreviewIframeUrl()).toBeNull();

    // Once a preview server is tracked on port 41730, that exact port is allowed
    studio.previewTargets.set([
      {
        id: 'preview-1',
        label: 'Local Preview',
        url: 'http://127.0.0.1:41730',
        port: 41730,
        source: 'staticServer',
        running: true,
      },
    ]);
    studio.setPreviewUrl('http://127.0.0.1:41730/index.html');
    fixture.detectChanges();
    expect(fixture.componentInstance.safePreviewIframeUrl()).not.toBeNull();
  });

  it('hides "Offline Preview" badge and disables clickable trust toggle in RemoteK8sPanel desktop mode', () => {
    TestBed.configureTestingModule({
      imports: [RemoteK8sPanelComponent],
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: REMOTE_K8S_BACKEND_API, useValue: new TauriRemoteK8sBackend() },
      ],
    });
    const remote = TestBed.inject(RemoteWorkspaceService);
    const fixture = TestBed.createComponent(RemoteK8sPanelComponent);
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    expect(el.textContent).not.toContain('Offline Preview');
    // Desktop trust indicator is read-only (no button with aria-pressed to spoof trust)
    expect(el.querySelector('button[aria-pressed]')).toBeNull();
    expect(remote.workspaceTrusted()).toBe(false);
  });

  it('hides dummy "Step Instruction" / "Step & Diff Bytes" controls and reports real attach failures in Profiler desktop mode', () => {
    TestBed.configureTestingModule({
      imports: [ProfilerPanelComponent],
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: PROFILER_BACKEND_API, useValue: new TauriProfilerBackend() },
      ],
    });
    const profiler = TestBed.inject(ProfilerService);
    const fixture = TestBed.createComponent(ProfilerPanelComponent);
    fixture.componentInstance.activeTab.set('advancedDebug');
    fixture.detectChanges();

    const text = fixture.nativeElement.textContent as string;
    expect(text).not.toContain('Step Instruction');
    expect(text).not.toContain('Step & Diff Bytes');
    const tagTitle =
      (fixture.nativeElement as HTMLElement).querySelector('.dc-pf-tag')?.getAttribute('title') ??
      '';
    expect(tagTitle).not.toContain('Sample profile until');

    // Service stepInstruction is a no-op in desktop mode
    profiler.stepInstruction();
    expect(profiler.disassemblyLines()).toHaveLength(0);

    // Honest attach lifecycle: failure sets error instead of fake attached state
    profiler.beginAttach({
      pid: 4242,
      name: 'node',
      commandLine: 'node --inspect=9229 server.js',
      runtime: 'Node',
      debugPort: 9229,
      cpuPct: 1.5,
      memoryMb: 64,
      requiresElevatedPermission: false,
    });
    expect(profiler.attachedPid()).toBeNull();
    profiler.reportAttachOutcome(4242, false, 'DAP attach failed: connection refused');
    expect(profiler.attachedPid()).toBeNull();
    expect(profiler.statusMessage()).toContain('connection refused');
  });

  it('excludes Mock DAP presets and mock launch configs after initialize() in desktop mode', async () => {
    const desktopDebugBackend = {
      isBrowserFake: false,
      detectAdapters: vi.fn(async () => [
        {
          kind: 'node' as const,
          name: 'Node.js (js-debug)',
          command: 'node',
          args: [],
          source: 'systemPath' as const,
          available: true,
        },
        {
          kind: 'mock' as const,
          name: 'Built-in Mock DAP',
          command: 'mock',
          args: [],
          source: 'builtin' as const,
          available: true,
        },
      ]),
      loadLaunchConfigs: vi.fn(async () => ({
        entries: [
          {
            source: 'preset' as const,
            config: {
              name: 'Launch Node',
              type: 'node',
              request: 'launch' as const,
              program: 'index.js',
            },
          },
          {
            source: 'preset' as const,
            config: {
              name: 'Mock DAP Demo',
              type: 'mock',
              request: 'launch' as const,
              program: 'demo.ts',
            },
          },
        ],
        compounds: [],
      })),
      saveLaunchConfigs: vi.fn(async () => undefined),
      startSession: vi.fn(async () => {
        throw new Error('Mock DAP disabled');
      }),
      stopSession: vi.fn(async () => undefined),
      restartSession: vi.fn(async () => undefined),
      continueExecution: vi.fn(async () => undefined),
      pauseExecution: vi.fn(async () => undefined),
      stepOver: vi.fn(async () => undefined),
      stepInto: vi.fn(async () => undefined),
      stepOut: vi.fn(async () => undefined),
      stepInTargets: vi.fn(async () => []),
      gotoTargets: vi.fn(async () => []),
      gotoTarget: vi.fn(async () => undefined),
      setBreakpoints: vi.fn(async () => []),
      setExceptionBreakpoints: vi.fn(async () => undefined),
      setFunctionBreakpoints: vi.fn(async () => []),
      dataBreakpointInfo: vi.fn(async () => null),
      setDataBreakpoints: vi.fn(async () => []),
      getVariables: vi.fn(async () => []),
      setVariable: vi.fn(async () => ''),
      evaluateExpression: vi.fn(async () => ({
        result: '',
        variablesReference: 0,
      })),
      disassemble: vi.fn(async () => []),
      readMemory: vi.fn(async () => ({ address: '0x0', bytes: [] })),
      writeMemory: vi.fn(async () => 0),
      listLoadedSources: vi.fn(async () => []),
      onEvent: vi.fn(() => () => undefined),
    };

    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: DEBUG_BACKEND_API, useValue: desktopDebugBackend },
      ],
    });
    const debugService = TestBed.inject(DebugService);
    await debugService.initialize('/workspace/real-app');

    expect(desktopDebugBackend.detectAdapters).toHaveBeenCalledWith('/workspace/real-app');
    expect(desktopDebugBackend.loadLaunchConfigs).toHaveBeenCalledWith('/workspace/real-app');
    expect(debugService.adapters().map((a) => a.kind)).toEqual(['node']);
    expect(debugService.adapters().some((a) => a.kind === 'mock')).toBe(false);
    expect(debugService.launchConfigs().map((c) => c.config.type)).toEqual(['node']);
    expect(debugService.launchConfigs().some((c) => c.config.type === 'mock')).toBe(false);
  });

  it('SecurityCenterService keeps folder restricted when native OS trust dialog is cancelled', async () => {
    const trustBackend = {
      loadTrust: vi.fn(async () => ({ trustedFolders: [] })),
      trustFolder: vi.fn(async () => {
        throw new Error('Cancelled: Workspace trust confirmation was cancelled by the user.');
      }),
      revokeTrust: vi.fn(async () => ({ trustedFolders: [] })),
      scanWorkspaceSecrets: vi.fn(async () => []),
      runDependencyAudit: vi.fn(async () => ({
        vulnerabilities: [],
        notice: null,
        tool: 'none',
      })),
      listLogs: vi.fn(async () => []),
      listRecoveryBuffers: vi.fn(async () => []),
      discardRecovery: vi.fn(async () => 0),
      listBackups: vi.fn(async () => []),
      createBackup: vi.fn(async () => ({
        id: 'b1',
        label: 'test',
        createdAt: '',
        filesCount: 0,
        sizeKb: 0,
      })),
      restoreBackup: vi.fn(async () => ({
        id: 'b1',
        label: 'test',
        createdAt: '',
        filesCount: 0,
        sizeKb: 0,
      })),
      discoverEnvFiles: vi.fn(async () => []),
      discoverBuildSystems: vi.fn(async () => []),
    };

    TestBed.configureTestingModule({
      providers: [{ provide: SECURITY_CENTER_BACKEND_API, useValue: trustBackend }],
    });
    const security = TestBed.inject(SecurityCenterService);
    security.currentWorkspacePath.set('/tmp/untrusted-repo');

    const ok = await security.trustFolderConfirmed('/tmp/untrusted-repo');
    expect(ok).toBe(false);
    expect(security.workspaceTrusted()).toBe(false);
    expect(security.trustedFolders()).toHaveLength(0);
  });

  it('AiAgent defaults to "ask", shows OS sandbox status, downgrades "auto" to "ask" when sandbox is unavailable, and locks trust chip read-only in desktop mode', async () => {
    const fakeAgentBackend: AiAgentBackendApi = {
      listProviders: vi.fn(async () => []),
      getSandboxStatus: vi.fn(async () => ({
        available: false,
        backend: 'windowsRestrictedJob' as const,
        label: 'Windows Job Object + Restricted Token',
        isolatesFilesystem: false,
        isolatesNetwork: false,
        detail: 'Full filesystem/network confinement requires AppContainer; downgraded to ask.',
      })),
      runAgent: vi.fn(),
      respondApproval: vi.fn(async () => true),
      cancelAgent: vi.fn(async () => true),
      applyChangeSet: vi.fn(),
      restoreCheckpoint: vi.fn(async () => 0),
      runCodeReview: vi.fn(async () => []),
      askCodebase: vi.fn(),
    };

    TestBed.configureTestingModule({
      imports: [AiAgentPanelComponent],
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: AI_AGENT_BACKEND_API, useValue: fakeAgentBackend },
      ],
    });
    const agent = TestBed.inject(AiAgentService);
    await agent.refreshSandboxStatus();

    // Default approval policy MUST be 'ask'
    expect(agent.approvalPolicy()).toBe('ask');
    expect(agent.effectiveApprovalPolicy()).toBe('ask');

    // Selecting 'auto' without an active sandbox MUST downgrade effectiveApprovalPolicy to 'ask'
    agent.setApprovalPolicy('auto');
    expect(agent.effectiveApprovalPolicy()).toBe('ask');
    expect(agent.sandboxDowngraded()).toBe(true);

    // Selecting 'allowlist' without an active sandbox MUST also flag sandboxDowngraded()
    agent.setApprovalPolicy('allowlist');
    expect(agent.sandboxDowngraded()).toBe(true);
    agent.setApprovalPolicy('auto');

    const fixture = TestBed.createComponent(AiAgentPanelComponent);
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    const text = el.textContent ?? '';
    expect(text).toContain('OS Command Sandbox unavailable');
    expect(text).toContain('downgraded to "Ask"');
    // Desktop trust indicator is read-only (no clickable trust toggle button with aria-pressed)
    const trustButtons = Array.from(el.querySelectorAll('button[aria-pressed]')).filter(
      (btn) => btn.id !== 'dc-ag-follow-toggle',
    );
    expect(trustButtons).toEqual([]);
  });

  it('AiAgent permits "auto" and "allowlist" without downgrade when Windows AppContainer sandbox is active', async () => {
    const appContainerBackend: AiAgentBackendApi = {
      listProviders: vi.fn(async () => []),
      getSandboxStatus: vi.fn(async () => ({
        available: true,
        backend: 'windowsAppContainer' as const,
        label: 'Windows AppContainer',
        isolatesFilesystem: true,
        isolatesNetwork: true,
        detail:
          'Commands run inside an ephemeral Windows AppContainer SID with targeted workspace ACL confinement and zero network capabilities by default.',
      })),
      runAgent: vi.fn(),
      respondApproval: vi.fn(async () => true),
      cancelAgent: vi.fn(async () => true),
      applyChangeSet: vi.fn(),
      restoreCheckpoint: vi.fn(async () => 0),
      runCodeReview: vi.fn(async () => []),
      askCodebase: vi.fn(),
    };

    TestBed.configureTestingModule({
      imports: [AiAgentPanelComponent],
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: AI_AGENT_BACKEND_API, useValue: appContainerBackend },
      ],
    });
    const agent = TestBed.inject(AiAgentService);
    const status = await agent.refreshSandboxStatus();
    expect(status.available).toBe(true);
    expect(status.backend).toBe('windowsAppContainer');

    // Default approval policy remains 'ask' until the user explicitly opts in
    expect(agent.approvalPolicy()).toBe('ask');
    expect(agent.effectiveApprovalPolicy()).toBe('ask');

    // With Windows AppContainer active, both 'allowlist' and 'auto' stay enabled without downgrade
    agent.setApprovalPolicy('allowlist');
    expect(agent.effectiveApprovalPolicy()).toBe('allowlist');
    expect(agent.sandboxDowngraded()).toBe(false);

    agent.setApprovalPolicy('auto');
    expect(agent.effectiveApprovalPolicy()).toBe('auto');
    expect(agent.sandboxDowngraded()).toBe(false);

    const fixture = TestBed.createComponent(AiAgentPanelComponent);
    fixture.detectChanges();
    const text = (fixture.nativeElement as HTMLElement).textContent ?? '';
    expect(text).not.toContain('OS Command Sandbox unavailable');
  });

  it('TauriAiAgentBackend queries ai_sandbox_status cleanly', async () => {
    const g = globalThis as unknown as {
      __TAURI_INTERNALS__?: {
        invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
        transformCallback: (cb: (payload: unknown) => void) => number;
      };
    };
    const prev = g.__TAURI_INTERNALS__;
    g.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      invoke: vi.fn(async (cmd: string) => {
        if (cmd === 'ai_sandbox_status') {
          return {
            available: true,
            backend: 'macOsSeatbelt',
            label: 'macOS Seatbelt (sandbox-exec)',
            isolatesFilesystem: true,
            isolatesNetwork: true,
            detail: 'Writes confined strictly to workspace; network disabled.',
          };
        }
        return null;
      }),
    };
    try {
      const backend = new TauriAiAgentBackend();
      const status = await backend.getSandboxStatus();
      expect(status?.available).toBe(true);
      expect(status?.backend).toBe('macOsSeatbelt');
    } finally {
      if (prev === undefined) {
        delete g.__TAURI_INTERNALS__;
      } else {
        g.__TAURI_INTERNALS__ = prev;
      }
    }
  });

  it('MarketplaceService does not return fake ok:true on desktop and CreateGistDialog refuses mock submit in desktop mode', async () => {
    const mktBackend = {
      searchLive: vi.fn(async () => []),
      listInstalledLocks: vi.fn(async () => []),
      installVsix: vi.fn(async () => {
        throw new Error('offline');
      }),
      pinPackage: vi.fn(async () => {
        throw new Error('offline');
      }),
      uninstallPackage: vi.fn(async () => undefined),
      runSampleWasmSandbox: vi.fn(
        () =>
          new Promise<never>(() => {
            /* pending */
          }),
      ),
      runWasmSecurityProbe: vi.fn(
        () =>
          new Promise<never>(() => {
            /* pending */
          }),
      ),
    };

    TestBed.configureTestingModule({
      imports: [MarketplacePanelComponent],
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: MARKETPLACE_BACKEND_API, useValue: mktBackend },
      ],
    });
    const marketplace = TestBed.inject(MarketplaceService);
    expect(marketplace.workspaceTrusted()).toBe(false);
    const mpFixture = TestBed.createComponent(MarketplacePanelComponent);
    mpFixture.detectChanges();
    const mpEl = mpFixture.nativeElement as HTMLElement;
    expect(mpEl.querySelector('.dc-mp-actions button[aria-pressed]')).toBeNull();
    expect(mpEl.querySelector('.dc-mp-actions .dc-trust-badge')?.textContent).toContain(
      'Restricted',
    );

    const immediate = marketplace.runSampleExtension();
    expect(immediate.ok).toBe(false);
    expect(immediate.blockedReason).toContain('wasmi');

    const gistFixture = TestBed.createComponent(CreateGistDialogComponent);
    gistFixture.componentRef.setInput('open', true);
    gistFixture.componentRef.setInput('initialContent', 'const x = 1;');
    gistFixture.detectChanges();
    gistFixture.componentInstance.onSubmit(new Event('submit'));
    await vi.waitFor(() => {
      expect(gistFixture.componentInstance.validationError()).toContain('disabled in desktop mode');
    });
    expect(gistFixture.componentInstance.createdResult()).toBeNull();
  });
});
