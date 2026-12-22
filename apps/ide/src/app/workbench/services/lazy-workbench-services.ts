import {
  DestroyRef,
  EnvironmentInjector,
  Injectable,
  ProviderToken,
  computed,
  inject,
  signal,
  type WritableSignal,
} from '@angular/core';
import { WorkbenchServiceRegistry } from '@dev-commander/ide-workbench/tokens';
import type {
  AgentSessionsService,
  AgentSessionsSubView,
  AiAgentService,
  AiAssistantService,
  ArchitectureGraphService,
  CodeAnalysisService,
  CollabService,
  DebugService,
  ExtensionDocumentSnapshot,
  ExtensionHostService,
  ExtensionPositionDto,
  ExtensionTextEditDto,
  HttpClientService,
  IdeMcpServerStatus,
  InlineCompletionMode,
  ManagedAgentSession,
  MarketplaceService,
  NewAgentTaskDraft,
  NextEditMode,
  ProductivityService,
  ProfilerService,
  RemoteWorkspaceService,
  SecurityCenterService,
  TestRunnerService,
  WebStudioService,
  WorkbenchServicesStore,
} from '@dev-commander/ide-workbench/tokens';
import { isDesktopRuntime } from '../../core/backend/ipc';
import {
  createSecurityAndServicesFacades,
  createToolDomainFacades,
  type LazyFacadeHost,
} from './lazy-workbench-domain-facades.helper';

const DEFAULT_IDE_MCP_STATUS: IdeMcpServerStatus = {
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

/**
 * Lazily loads the 16 non-startup workbench domain services on demand (when their tool
 * window opens or an action targets them), keeping their combined code out of the
 * initial bundle while preserving full synchronous & reactive signal compatibility
 * whenever a service is already instantiated (via dynamic import or direct DI).
 */
@Injectable({ providedIn: 'root' })
export class LazyWorkbenchServices implements LazyFacadeHost {
  private readonly envInjector = inject(EnvironmentInjector);
  private readonly destroyRef = inject(DestroyRef);
  readonly registry = inject(WorkbenchServiceRegistry);
  private destroyed = false;

  private readonly servicesStoreRef = signal<WorkbenchServicesStore | null>(null);
  private readonly securityCenterRef = signal<SecurityCenterService | null>(null);
  private readonly aiAgentRef = signal<AiAgentService | null>(null);
  private readonly aiAssistantRef = signal<AiAssistantService | null>(null);
  private readonly agentSessionsRef = signal<AgentSessionsService | null>(null);
  private readonly debugRef = signal<DebugService | null>(null);
  private readonly testRunnerRef = signal<TestRunnerService | null>(null);
  private readonly httpClientRef = signal<HttpClientService | null>(null);
  private readonly webStudioRef = signal<WebStudioService | null>(null);
  private readonly profilerRef = signal<ProfilerService | null>(null);
  private readonly marketplaceRef = signal<MarketplaceService | null>(null);
  private readonly extensionHostRef = signal<ExtensionHostService | null>(null);
  private readonly remoteRef = signal<RemoteWorkspaceService | null>(null);
  private readonly architectureRef = signal<ArchitectureGraphService | null>(null);
  private readonly collabRef = signal<CollabService | null>(null);
  private readonly codeAnalysisRef = signal<CodeAnalysisService | null>(null);
  private readonly productivityRef = signal<ProductivityService | null>(null);

  private readonly aiAgentTrustedState = signal(true);
  private readonly pendingInlineCompletionMode = signal<InlineCompletionMode>('disabled');
  private readonly pendingInlineCompletionStatus =
    signal<ReturnType<AiAssistantService['inlineCompletionStatus']>>(null);
  private pendingLocalFimBaseUrl: string | null = null;
  private pendingLocalFimModel: string | null = null;
  private readonly pendingNextEditMode = signal<NextEditMode>('disabled');
  private pendingNextEditModel: string | null = null;
  private pendingNextEditBaseUrl: string | null = null;
  private pendingDefaultProvider:
    Parameters<AiAssistantService['applyDefaultProviderSetting']>[0] | null = null;
  private pendingWorkspaceRoot = '';

  private readonly coreFacades = createSecurityAndServicesFacades(this, {
    securityCenter: this.securityCenterRef,
    servicesStore: this.servicesStoreRef,
  });
  private readonly domainFacades = createToolDomainFacades(this, {
    debug: this.debugRef,
    testRunner: this.testRunnerRef,
    httpClient: this.httpClientRef,
    webStudio: this.webStudioRef,
    profiler: this.profilerRef,
    marketplace: this.marketplaceRef,
    remote: this.remoteRef,
    architecture: this.architectureRef,
    collab: this.collabRef,
    codeAnalysis: this.codeAnalysisRef,
    productivity: this.productivityRef,
  });

  readonly securityService = this.coreFacades.securityService;
  readonly servicesStore = this.coreFacades.servicesStore;
  readonly debugService = this.domainFacades.debugService;
  readonly testRunnerService = this.domainFacades.testRunnerService;
  readonly httpClientService = this.domainFacades.httpClientService;
  readonly webStudioService = this.domainFacades.webStudioService;
  readonly profilerService = this.domainFacades.profilerService;
  readonly marketplaceService = this.domainFacades.marketplaceService;
  readonly remoteService = this.domainFacades.remoteService;
  readonly architectureService = this.domainFacades.architectureService;
  readonly collabService = this.domainFacades.collabService;
  readonly codeAnalysisService = this.domainFacades.codeAnalysisService;
  readonly productivityService = this.domainFacades.productivityService;

  constructor() {
    this.destroyRef.onDestroy(() => {
      this.destroyed = true;
    });
    this.registry.onRegister<AiAgentService>('aiAgent', (svc) => {
      svc.setWorkspaceTrusted(this.aiAgentTrustedState());
      if (this.pendingWorkspaceRoot) svc.setWorkspaceRoot(this.pendingWorkspaceRoot);
      this.aiAgentRef.set(svc);
    });
    this.registry.onRegister<AiAssistantService>('aiAssistant', (svc) => {
      svc.setInlineCompletionMode(this.pendingInlineCompletionMode());
      if (this.pendingLocalFimBaseUrl) svc.setLocalFimBaseUrl(this.pendingLocalFimBaseUrl);
      if (this.pendingLocalFimModel) svc.setLocalFimModel(this.pendingLocalFimModel);
      svc.setNextEditConfig(
        this.pendingNextEditMode(),
        this.pendingNextEditModel ?? '',
        this.pendingNextEditBaseUrl ?? '',
      );
      if (this.pendingDefaultProvider) {
        svc.applyDefaultProviderSetting(this.pendingDefaultProvider);
      }
      if (this.pendingWorkspaceRoot) void svc.initialize(this.pendingWorkspaceRoot);
      this.aiAssistantRef.set(svc);
    });
    this.registry.onRegister<AgentSessionsService>('agentSessions', (svc) => {
      if (this.pendingWorkspaceRoot) void svc.bindWorkspace(this.pendingWorkspaceRoot);
      this.agentSessionsRef.set(svc);
    });
    this.registry.onRegister<TestRunnerService>('testRunner', (svc) => {
      if (this.pendingWorkspaceRoot) svc.setWorkspaceRoot(this.pendingWorkspaceRoot);
      this.testRunnerRef.set(svc);
    });
    this.registry.onRegister<ExtensionHostService>('extensionHost', (svc) => {
      if (this.pendingExtDocProvider) svc.setActiveDocumentProvider(this.pendingExtDocProvider);
      if (this.pendingExtEditsApplier) svc.setProposedEditsApplier(this.pendingExtEditsApplier);
      this.extensionHostRef.set(svc);
    });
  }

  private pendingExtDocProvider:
    (() => ExtensionDocumentSnapshot | null | Promise<ExtensionDocumentSnapshot | null>) | null =
    null;
  private pendingExtEditsApplier:
    ((label: string, edits: readonly ExtensionTextEditDto[]) => Promise<void> | void) | null = null;

  private readonly loadExtensionHost = (): Promise<ExtensionHostService> =>
    this.loadService('extensionHost', this.extensionHostRef, () =>
      import('@dev-commander/ide-workbench/extension-host-service').then(
        (m) => m.ExtensionHostService,
      ),
    );

  getWorkspaceRoot(): string {
    return this.pendingWorkspaceRoot;
  }

  setWorkspaceRoot(root: string): void {
    this.pendingWorkspaceRoot = root;
  }

  getLoaded<T>(key: string, ref: WritableSignal<T | null>): T | null {
    return ref() ?? this.registry.get<T>(key);
  }

  dispatchOrLoad<T>(
    key: string,
    ref: WritableSignal<T | null>,
    loader: () => Promise<T>,
    fn: (svc: T) => void,
  ): void {
    const existing = this.getLoaded(key, ref);
    if (existing) {
      fn(existing);
    } else {
      void loader().then((s) => {
        if (s) fn(s);
      });
    }
  }

  private async loadService<T>(
    key: string,
    ref: WritableSignal<T | null>,
    importer: () => Promise<ProviderToken<T>>,
    afterLoad?: (svc: T) => void,
  ): Promise<T> {
    const existing = this.getLoaded(key, ref);
    if (existing) {
      ref.set(existing);
      return existing;
    }
    let token: ProviderToken<T>;
    try {
      token = await importer();
    } catch (err) {
      if (this.destroyed) return null as never;
      throw err;
    }
    if (this.destroyed) return null as never;
    const svc = this.envInjector.get(token);
    afterLoad?.(svc);
    ref.set(svc);
    return svc;
  }

  loadAiAgent = (): Promise<AiAgentService> =>
    this.loadService(
      'aiAgent',
      this.aiAgentRef,
      async () => (await import('@dev-commander/ide-workbench/ai-agent-service')).AiAgentService,
    );

  loadAiAssistant = (): Promise<AiAssistantService> =>
    this.loadService(
      'aiAssistant',
      this.aiAssistantRef,
      async () => (await import('@dev-commander/ide-workbench/ai-service')).AiAssistantService,
    );

  loadAgentSessions = (): Promise<AgentSessionsService> =>
    this.loadService(
      'agentSessions',
      this.agentSessionsRef,
      async () =>
        (await import('@dev-commander/ide-workbench/ai-agent-service')).AgentSessionsService,
    );

  loadDebug = (): Promise<DebugService> =>
    this.loadService(
      'debug',
      this.debugRef,
      async () => (await import('@dev-commander/ide-workbench/debug-service')).DebugService,
    );

  loadTestRunner = (): Promise<TestRunnerService> =>
    this.loadService(
      'testRunner',
      this.testRunnerRef,
      async () => (await import('@dev-commander/ide-workbench/testing-service')).TestRunnerService,
      (svc) => {
        if (this.pendingWorkspaceRoot) svc.setWorkspaceRoot(this.pendingWorkspaceRoot);
      },
    );

  loadHttpClient = (): Promise<HttpClientService> =>
    this.loadService(
      'httpClient',
      this.httpClientRef,
      async () =>
        (await import('@dev-commander/ide-workbench/http-client-service')).HttpClientService,
    );

  loadWebStudio = (): Promise<WebStudioService> =>
    this.loadService(
      'webStudio',
      this.webStudioRef,
      async () =>
        (await import('@dev-commander/ide-workbench/web-studio-service')).WebStudioService,
    );

  loadProfiler = (): Promise<ProfilerService> =>
    this.loadService(
      'profiler',
      this.profilerRef,
      async () => (await import('@dev-commander/ide-workbench/profiler-service')).ProfilerService,
    );

  loadMarketplace = (): Promise<MarketplaceService> =>
    this.loadService(
      'marketplace',
      this.marketplaceRef,
      async () =>
        (await import('@dev-commander/ide-workbench/marketplace-service')).MarketplaceService,
      (svc) => void svc.refreshLiveCatalog(),
    );

  loadRemote = (): Promise<RemoteWorkspaceService> =>
    this.loadService(
      'remote',
      this.remoteRef,
      async () =>
        (await import('@dev-commander/ide-workbench/remote-service')).RemoteWorkspaceService,
    );

  loadArchitecture = (): Promise<ArchitectureGraphService> =>
    this.loadService(
      'architecture',
      this.architectureRef,
      async () =>
        (await import('@dev-commander/ide-workbench/architecture-service'))
          .ArchitectureGraphService,
    );

  loadCollab = (): Promise<CollabService> =>
    this.loadService(
      'collab',
      this.collabRef,
      async () => (await import('@dev-commander/ide-workbench/collab-service')).CollabService,
    );

  loadCodeAnalysis = (): Promise<CodeAnalysisService> =>
    this.loadService(
      'codeAnalysis',
      this.codeAnalysisRef,
      async () =>
        (await import('@dev-commander/ide-workbench/analysis-service')).CodeAnalysisService,
    );

  loadProductivity = (): Promise<ProductivityService> =>
    this.loadService(
      'productivity',
      this.productivityRef,
      async () =>
        (await import('@dev-commander/ide-workbench/productivity-service')).ProductivityService,
    );

  loadServicesStore = (): Promise<WorkbenchServicesStore> =>
    this.loadService(
      'servicesStore',
      this.servicesStoreRef,
      async () =>
        (await import('@dev-commander/ide-workbench/services-panel-service'))
          .WorkbenchServicesStore,
    );

  loadSecurityCenter = (): Promise<SecurityCenterService> =>
    this.loadService(
      'securityCenter',
      this.securityCenterRef,
      async () =>
        (await import('@dev-commander/ide-workbench/security-service')).SecurityCenterService,
    );

  ensureForTool(toolId: string | null | undefined): void {
    const loaders: Record<string, () => Promise<unknown>> = {
      ai: this.loadAiAssistant,
      'ai-agent': this.loadAiAgent,
      'agent-sessions': this.loadAgentSessions,
      debug: this.loadDebug,
      tests: this.loadTestRunner,
      testing: this.loadTestRunner,
      http: this.loadHttpClient,
      'web-studio': this.loadWebStudio,
      profiler: this.loadProfiler,
      marketplace: this.loadMarketplace,
      remote: this.loadRemote,
      arch: this.loadArchitecture,
      collab: this.loadCollab,
      analysis: this.loadCodeAnalysis,
      services: this.loadServicesStore,
      security: this.loadSecurityCenter,
      'power-tools': this.loadProductivity,
      todo: this.loadProductivity,
    };
    if (toolId && loaders[toolId]) void loaders[toolId]();
  }

  readonly aiAssistantService = {
    providers: computed(() => this.aiAssistantRef()?.providers() ?? []),
    hasConfiguredProvider: computed(() => this.aiAssistantRef()?.hasConfiguredProvider() ?? false),
    resolvedActiveProviderId: computed(
      () => this.aiAssistantRef()?.resolvedActiveProviderId() ?? null,
    ),
    resolvedActiveModel: computed(() => this.aiAssistantRef()?.resolvedActiveModel() ?? null),
    ideMcpStatus: computed(() => this.aiAssistantRef()?.ideMcpStatus() ?? DEFAULT_IDE_MCP_STATUS),
    pendingIdeMcpApproval: computed(() => this.aiAssistantRef()?.pendingIdeMcpApproval() ?? null),
    pendingMcpElicitation: computed(() => this.aiAssistantRef()?.pendingMcpElicitation() ?? null),
    ideMcpOpenFileEvent: computed(() => this.aiAssistantRef()?.ideMcpOpenFileEvent() ?? null),
    ideMcpShowDiffEvent: computed(() => this.aiAssistantRef()?.ideMcpShowDiffEvent() ?? null),
    inlineCompletionStatusSignal: {
      set: (value: ReturnType<AiAssistantService['inlineCompletionStatus']>): void => {
        this.pendingInlineCompletionStatus.set(value);
        const loaded = this.getLoaded('aiAssistant', this.aiAssistantRef);
        if (loaded) {
          (
            loaded as unknown as {
              inlineCompletionStatusSignal: {
                set: (v: ReturnType<AiAssistantService['inlineCompletionStatus']>) => void;
              };
            }
          ).inlineCompletionStatusSignal.set(value);
        }
      },
    },
    inlineCompletionStatus: computed(
      () => this.aiAssistantRef()?.inlineCompletionStatus() ?? this.pendingInlineCompletionStatus(),
    ),
    inlineCompletionMode: computed(
      () => this.aiAssistantRef()?.inlineCompletionMode() ?? this.pendingInlineCompletionMode(),
    ),
    nextEditMode: computed(
      () => this.aiAssistantRef()?.nextEditMode() ?? this.pendingNextEditMode(),
    ),
    initialize: async (root: string): Promise<void> => {
      this.pendingWorkspaceRoot = root;
      await this.getLoaded('aiAssistant', this.aiAssistantRef)?.initialize(root);
    },
    ensureMcpEventSubscriptions: async (): Promise<void> => {
      const loaded = this.getLoaded('aiAssistant', this.aiAssistantRef);
      if (loaded) {
        await loaded.ensureMcpEventSubscriptions();
        return;
      }
      if (isDesktopRuntime()) {
        const svc = await this.loadAiAssistant();
        await svc?.ensureMcpEventSubscriptions();
      }
    },
    refreshIdeMcpState: async (): Promise<void> => {
      const loaded = this.getLoaded('aiAssistant', this.aiAssistantRef);
      if (loaded) {
        await loaded.refreshIdeMcpState();
      } else if (isDesktopRuntime()) {
        await (await this.loadAiAssistant())?.refreshIdeMcpState();
      }
    },
    refreshInlineCompletionStatus: async (
      ...args: Parameters<AiAssistantService['refreshInlineCompletionStatus']>
    ): Promise<void> => {
      await this.getLoaded('aiAssistant', this.aiAssistantRef)?.refreshInlineCompletionStatus(
        ...args,
      );
    },
    setInlineCompletionMode: (mode: InlineCompletionMode): void => {
      this.pendingInlineCompletionMode.set(mode);
      this.getLoaded('aiAssistant', this.aiAssistantRef)?.setInlineCompletionMode(mode);
    },
    setLocalFimBaseUrl: (url: string): void => {
      this.pendingLocalFimBaseUrl = url;
      this.getLoaded('aiAssistant', this.aiAssistantRef)?.setLocalFimBaseUrl(url);
    },
    setLocalFimModel: (model: string): void => {
      this.pendingLocalFimModel = model;
      this.getLoaded('aiAssistant', this.aiAssistantRef)?.setLocalFimModel(model);
    },
    setNextEditConfig: (mode: NextEditMode, model?: string, baseUrl?: string): void => {
      this.pendingNextEditMode.set(mode);
      if (model !== undefined) this.pendingNextEditModel = model;
      if (baseUrl !== undefined) this.pendingNextEditBaseUrl = baseUrl;
      this.getLoaded('aiAssistant', this.aiAssistantRef)?.setNextEditConfig(
        mode,
        model ?? '',
        baseUrl ?? '',
      );
    },
    applyDefaultProviderSetting: (
      provider: Parameters<AiAssistantService['applyDefaultProviderSetting']>[0],
    ): void => {
      this.pendingDefaultProvider = provider;
      this.getLoaded('aiAssistant', this.aiAssistantRef)?.applyDefaultProviderSetting(provider);
    },
    addContextItem: (...args: Parameters<AiAssistantService['addContextItem']>): void =>
      this.dispatchOrLoad('aiAssistant', this.aiAssistantRef, this.loadAiAssistant, (s) =>
        s.addContextItem(...args),
      ),
    streamInlineEdit: async (
      ...args: Parameters<AiAssistantService['streamInlineEdit']>
    ): ReturnType<AiAssistantService['streamInlineEdit']> =>
      (await this.loadAiAssistant()).streamInlineEdit(...args),
    listMentionCandidates: async (
      ...args: Parameters<AiAssistantService['listMentionCandidates']>
    ): ReturnType<AiAssistantService['listMentionCandidates']> =>
      (await this.loadAiAssistant()).listMentionCandidates(...args),
    resolveMentionOnly: async (
      ...args: Parameters<AiAssistantService['resolveMentionOnly']>
    ): ReturnType<AiAssistantService['resolveMentionOnly']> =>
      (await this.loadAiAssistant()).resolveMentionOnly(...args),
    explainAndFixTerminalOutput: async (
      ...args: Parameters<AiAssistantService['explainAndFixTerminalOutput']>
    ): ReturnType<AiAssistantService['explainAndFixTerminalOutput']> =>
      (await this.loadAiAssistant()).explainAndFixTerminalOutput(...args),
    requestInlineCompletion: async (
      ...args: Parameters<AiAssistantService['requestInlineCompletion']>
    ): ReturnType<AiAssistantService['requestInlineCompletion']> =>
      (await this.loadAiAssistant()).requestInlineCompletion(...args),
    predictNextEdit: async (
      ...args: Parameters<AiAssistantService['predictNextEdit']>
    ): ReturnType<AiAssistantService['predictNextEdit']> =>
      (await this.loadAiAssistant()).predictNextEdit(...args),
    cancelInlineCompletion: async (requestId: string): Promise<void> => {
      await this.getLoaded('aiAssistant', this.aiAssistantRef)?.cancelInlineCompletion(requestId);
    },
  };

  readonly aiAgentService = {
    workspaceTrusted: this.aiAgentTrustedState.asReadonly(),
    setWorkspaceTrusted: (trusted: boolean): void => {
      this.aiAgentTrustedState.set(trusted);
      this.getLoaded('aiAgent', this.aiAgentRef)?.setWorkspaceTrusted(trusted);
    },
    setWorkspaceRoot: (root: string): void => {
      this.pendingWorkspaceRoot = root;
      this.getLoaded('aiAgent', this.aiAgentRef)?.setWorkspaceRoot(root);
    },
    runGoal: (goal: string): void =>
      this.dispatchOrLoad('aiAgent', this.aiAgentRef, this.loadAiAgent, (s) => s.runGoal(goal)),
    openManagedSession: (session: ManagedAgentSession): void =>
      this.dispatchOrLoad('aiAgent', this.aiAgentRef, this.loadAiAgent, (s) =>
        s.openManagedSession(session),
      ),
  };

  readonly agentSessionsService = {
    runningCount: computed(() => this.agentSessionsRef()?.runningCount() ?? 0),
    sessions: computed(() => this.agentSessionsRef()?.sessions() ?? []),
    activeSubView: {
      set: (v: AgentSessionsSubView): void =>
        this.dispatchOrLoad('agentSessions', this.agentSessionsRef, this.loadAgentSessions, (s) =>
          s.activeSubView.set(v),
        ),
    },
    bindWorkspace: async (root: string): Promise<void> => {
      this.pendingWorkspaceRoot = root;
      await this.getLoaded('agentSessions', this.agentSessionsRef)?.bindWorkspace(root);
    },
    refresh: async (): Promise<void> => {
      const svc = await this.loadAgentSessions();
      await svc.refresh();
    },
    openNewTaskComposer: (draft: NewAgentTaskDraft): void =>
      this.dispatchOrLoad('agentSessions', this.agentSessionsRef, this.loadAgentSessions, (s) =>
        s.openNewTaskComposer(draft),
      ),
    selectSession: async (
      ...args: Parameters<AgentSessionsService['selectSession']>
    ): ReturnType<AgentSessionsService['selectSession']> =>
      (await this.loadAgentSessions()).selectSession(...args),
    loadReviewDiff: async (
      ...args: Parameters<AgentSessionsService['loadReviewDiff']>
    ): ReturnType<AgentSessionsService['loadReviewDiff']> =>
      (await this.loadAgentSessions()).loadReviewDiff(...args),
  };

  readonly extensionHostService = {
    statusBarItems: computed(
      () => this.getLoaded('extensionHost', this.extensionHostRef)?.statusBarItems() ?? [],
    ),
    loadedExtensions: computed(
      () => this.getLoaded('extensionHost', this.extensionHostRef)?.loadedExtensions() ?? [],
    ),
    hasWasmExtensions: computed(
      () => this.getLoaded('extensionHost', this.extensionHostRef)?.hasWasmExtensions() ?? false,
    ),
    restrictedMode: computed(
      () => this.getLoaded('extensionHost', this.extensionHostRef)?.restrictedMode() ?? true,
    ),
    pendingInstallApproval: computed(
      () =>
        this.getLoaded('extensionHost', this.extensionHostRef)?.pendingInstallApproval() ?? null,
    ),
    setActiveDocumentProvider: (
      provider:
        (() => ExtensionDocumentSnapshot | null | Promise<ExtensionDocumentSnapshot | null>) | null,
    ): void => {
      this.pendingExtDocProvider = provider;
      this.getLoaded('extensionHost', this.extensionHostRef)?.setActiveDocumentProvider(provider);
    },
    setProposedEditsApplier: (
      applier:
        ((label: string, edits: readonly ExtensionTextEditDto[]) => Promise<void> | void) | null,
    ): void => {
      this.pendingExtEditsApplier = applier;
      this.getLoaded('extensionHost', this.extensionHostRef)?.setProposedEditsApplier(applier);
    },
    syncWorkspaceContext: async (workspaceRoot: string | null, trusted: boolean): Promise<void> => {
      if (
        (!trusted || !workspaceRoot || !isDesktopRuntime()) &&
        !this.getLoaded('extensionHost', this.extensionHostRef)
      ) {
        return;
      }
      const svc = await this.loadExtensionHost();
      await svc?.syncWorkspaceContext(workspaceRoot, trusted);
    },
    executeCommand: async (commandId: string): Promise<void> => {
      const svc = await this.loadExtensionHost();
      await svc?.executeCommand(commandId);
    },
    analyzeDocument: async (doc: ExtensionDocumentSnapshot): Promise<void> => {
      const svc = this.getLoaded('extensionHost', this.extensionHostRef);
      if (svc) {
        await svc.analyzeDocument(doc);
      }
    },
    provideCompletions: async (doc: ExtensionDocumentSnapshot, pos: ExtensionPositionDto) =>
      this.getLoaded('extensionHost', this.extensionHostRef)?.provideCompletions(doc, pos) ?? [],
    provideHover: async (doc: ExtensionDocumentSnapshot, pos: ExtensionPositionDto) =>
      this.getLoaded('extensionHost', this.extensionHostRef)?.provideHover(doc, pos) ?? [],
    provideCodeActions: async (doc: ExtensionDocumentSnapshot, line: number) =>
      this.getLoaded('extensionHost', this.extensionHostRef)?.provideCodeActions(doc, line) ?? [],
  };
}
