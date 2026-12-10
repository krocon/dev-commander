import { computed, signal, type WritableSignal } from '@angular/core';
import type {
  ArchitectureGraphService,
  CodeAnalysisService,
  CollabService,
  DebugService,
  HttpClientService,
  ListeningPortItem,
  MarketplaceService,
  NotificationRecord,
  ProductivityHttpScratchRunner,
  ProductivityService,
  ProductivitySsrFileWriter,
  ProfilerService,
  PushNotificationInput,
  RemoteWorkspaceFileDelegate,
  RemoteWorkspaceService,
  SecurityCenterService,
  TestRunnerService,
  ViewModeState,
  VulnerabilityRow,
  WebStudioService,
  WorkbenchServiceRegistry,
  WorkbenchServicesStore,
} from '@dev-commander/ide-workbench/tokens';
import { isDesktopRuntime } from '../../core/backend/ipc';

export interface LazyFacadeHost {
  readonly registry: WorkbenchServiceRegistry;
  getWorkspaceRoot(): string;
  setWorkspaceRoot(root: string): void;
  getLoaded<T>(key: string, ref: WritableSignal<T | null>): T | null;
  dispatchOrLoad<T>(
    key: string,
    ref: WritableSignal<T | null>,
    loader: () => Promise<T>,
    fn: (svc: T) => void,
  ): void;
  loadDebug(): Promise<DebugService>;
  loadTestRunner(): Promise<TestRunnerService>;
  loadHttpClient(): Promise<HttpClientService>;
  loadWebStudio(): Promise<WebStudioService>;
  loadProfiler(): Promise<ProfilerService>;
  loadMarketplace(): Promise<MarketplaceService>;
  loadRemote(): Promise<RemoteWorkspaceService>;
  loadArchitecture(): Promise<ArchitectureGraphService>;
  loadCollab(): Promise<CollabService>;
  loadCodeAnalysis(): Promise<CodeAnalysisService>;
  loadProductivity(): Promise<ProductivityService>;
  loadServicesStore(): Promise<WorkbenchServicesStore>;
  loadSecurityCenter(): Promise<SecurityCenterService>;
}

const DEFAULT_VIEW_MODES: ViewModeState = {
  zenMode: false,
  distractionFree: false,
  presentationMode: false,
  screencastMode: false,
  shortcutTrainerEnabled: false,
  lightEditMode: false,
};

function cleanFolderPath(raw: string): string {
  return raw.trim().replace(/\\/g, '/').replace(/\/+$/, '');
}

export function createSecurityAndServicesFacades(
  host: LazyFacadeHost,
  refs: {
    securityCenter: WritableSignal<SecurityCenterService | null>;
    servicesStore: WritableSignal<WorkbenchServicesStore | null>;
  },
) {
  const pendingNotifications = signal<readonly NotificationRecord[]>(
    isDesktopRuntime()
      ? []
      : [
          {
            id: 'notif-1',
            title: 'Dev Server Ready',
            message: 'IDE Web Dev Server is listening on http://localhost:1460',
            severity: 'success',
            source: 'Services',
            timestampMs: Date.now() - 240_000,
            read: false,
            actionLabel: 'Open Browser',
            actionCommandId: 'services.openPort.1460',
          },
          {
            id: 'notif-2',
            title: 'Workspace Tasks Loaded',
            message: 'Imported 3 tasks from .dev-commander/tasks.json and .vscode/tasks.json.',
            severity: 'info',
            source: 'Tasks Runner',
            timestampMs: Date.now() - 600_000,
            read: false,
          },
        ],
  );
  const defaultPorts: readonly ListeningPortItem[] = isDesktopRuntime()
    ? []
    : [
        {
          port: 1460,
          protocol: 'TCP',
          address: '127.0.0.1',
          pid: 41280,
          processName: 'node (ng serve)',
          url: 'http://localhost:1460',
          serviceLabel: 'IDE Web Dev Server',
          state: 'listening',
        },
        {
          port: 3000,
          protocol: 'TCP',
          address: '127.0.0.1',
          pid: 41312,
          processName: 'node (dev-api)',
          url: 'http://localhost:3000',
          serviceLabel: 'Workspace API Service',
          state: 'listening',
        },
        {
          port: 5432,
          protocol: 'TCP',
          address: '127.0.0.1',
          pid: 18420,
          processName: 'postgres',
          url: 'postgres://localhost:5432',
          serviceLabel: 'PostgreSQL Local',
          state: 'listening',
        },
      ];
  let pendingTaskDelegate:
    Parameters<WorkbenchServicesStore['setTaskExecutionDelegate']>[0] | null = null;
  let pendingPortStopDelegate: Parameters<WorkbenchServicesStore['setPortStopDelegate']>[0] | null =
    null;
  let pendingNotificationInputs: PushNotificationInput[] = [];
  const currentWorkspace = signal<string>(isDesktopRuntime() ? '' : '/workspace/dev-commander');
  const trustedFolders = signal<readonly string[]>(
    isDesktopRuntime() ? [] : ['/workspace/dev-commander'],
  );
  const trustTick = signal<number>(0);
  const hasLiveTelemetry = signal<boolean>(false);
  let pendingVulnFixRunner: ((vuln: VulnerabilityRow) => void) | null = null;

  const fallbackTrusted = computed<boolean>(() => {
    const current = cleanFolderPath(currentWorkspace());
    if (!current) return !isDesktopRuntime();
    return trustedFolders().some((folder) => {
      const clean = cleanFolderPath(folder);
      return current === clean || current.startsWith(`${clean}/`);
    });
  });

  host.registry.onRegister<WorkbenchServicesStore>('servicesStore', (svc) => {
    if (pendingTaskDelegate) svc.setTaskExecutionDelegate(pendingTaskDelegate);
    if (pendingPortStopDelegate) svc.setPortStopDelegate(pendingPortStopDelegate);
    if (host.getWorkspaceRoot()) void svc.hydrateWorkspace(host.getWorkspaceRoot());
    for (const item of pendingNotificationInputs) svc.pushNotification(item);
    pendingNotificationInputs = [];
    refs.servicesStore.set(svc);
  });

  host.registry.onRegister<SecurityCenterService>('securityCenter', (svc) => {
    // Replay facade-known trust state synchronously BEFORE exposing `svc` via
    // `refs.securityCenter.set(svc)` so `workspaceTrusted()` never transiently flips to
    // `false` on desktop when `SecurityCenterService` is lazily loaded for a trusted workspace.
    const knownTrusted = trustedFolders();
    for (const folder of knownTrusted) {
      svc.syncTrustFromBackend(folder, true);
    }
    const cur = cleanFolderPath(currentWorkspace());
    if (cur) {
      const curTrusted = knownTrusted.some((folder) => {
        const clean = cleanFolderPath(folder);
        return cur === clean || cur.startsWith(`${clean}/`);
      });
      if (!curTrusted) {
        svc.syncTrustFromBackend(cur, false);
      }
      svc.setCurrentWorkspace(cur);
    }
    if (pendingVulnFixRunner) svc.setVulnerabilityFixRunner(pendingVulnFixRunner);
    refs.securityCenter.set(svc);
  });

  const getSec = () => host.getLoaded('securityCenter', refs.securityCenter);
  const getSvc = () => host.getLoaded('servicesStore', refs.servicesStore);

  const securityService = {
    currentWorkspacePath: computed(
      () => refs.securityCenter()?.currentWorkspacePath() ?? currentWorkspace(),
    ),
    workspaceTrusted: computed(
      () => refs.securityCenter()?.workspaceTrusted() ?? fallbackTrusted(),
    ),
    restrictedMode: computed(() => refs.securityCenter()?.restrictedMode() ?? !fallbackTrusted()),
    trustPersistedTick: computed(() => refs.securityCenter()?.trustPersistedTick() ?? trustTick()),
    hasLiveTelemetry: Object.assign(
      computed(() => refs.securityCenter()?.hasLiveTelemetry() ?? hasLiveTelemetry()),
      {
        set: (value: boolean): void => {
          hasLiveTelemetry.set(value);
          getSec()?.hasLiveTelemetry.set(value);
        },
      },
    ),
    totalCpuPct: computed(() => refs.securityCenter()?.totalCpuPct() ?? 0),
    formattedTotalRam: computed(() => refs.securityCenter()?.formattedTotalRam() ?? '0 MB'),
    setCurrentWorkspace: (root: string): void => {
      currentWorkspace.set(root);
      getSec()?.setCurrentWorkspace(root);
    },
    clearCurrentWorkspace: (): void => {
      currentWorkspace.set('');
      getSec()?.clearCurrentWorkspace();
    },
    syncTrustFromBackend: (folderPath: string, trusted: boolean): void => {
      const clean = cleanFolderPath(folderPath);
      if (clean) {
        trustedFolders.update((list) =>
          trusted
            ? list.includes(clean)
              ? list
              : [...list, clean]
            : list.filter((f) => cleanFolderPath(f) !== clean),
        );
      }
      getSec()?.syncTrustFromBackend(folderPath, trusted);
    },
    trustFolder: (folderPath: string): void => {
      const clean = cleanFolderPath(folderPath);
      if (clean) {
        trustedFolders.update((list) => (list.includes(clean) ? list : [...list, clean]));
      }
      host.dispatchOrLoad(
        'securityCenter',
        refs.securityCenter,
        () => host.loadSecurityCenter(),
        (s) => s.trustFolder(folderPath),
      );
    },
    trustFolderConfirmed: async (folderPath: string): Promise<boolean> => {
      const svc = await host.loadSecurityCenter();
      if (!svc) return false;
      const ok = await svc.trustFolderConfirmed(folderPath);
      trustTick.update((n) => n + 1);
      return ok;
    },
    revokeFolderTrust: (folderPath: string): void => {
      const clean = cleanFolderPath(folderPath);
      trustedFolders.update((list) => list.filter((f) => cleanFolderPath(f) !== clean));
      host.dispatchOrLoad(
        'securityCenter',
        refs.securityCenter,
        () => host.loadSecurityCenter(),
        (s) => s.revokeFolderTrust(folderPath),
      );
    },
    enterRestrictedMode: (): void => {
      const cur = cleanFolderPath(currentWorkspace());
      if (cur) trustedFolders.update((list) => list.filter((f) => cleanFolderPath(f) !== cur));
      host.dispatchOrLoad(
        'securityCenter',
        refs.securityCenter,
        () => host.loadSecurityCenter(),
        (s) => s.enterRestrictedMode(),
      );
    },
    trustCurrentFolder: (): void => {
      const cur = cleanFolderPath(currentWorkspace());
      if (cur) trustedFolders.update((list) => (list.includes(cur) ? list : [...list, cur]));
      host.dispatchOrLoad(
        'securityCenter',
        refs.securityCenter,
        () => host.loadSecurityCenter(),
        (s) => s.trustCurrentFolder(),
      );
    },
    setVulnerabilityFixRunner: (runner: ((vuln: VulnerabilityRow) => void) | null): void => {
      pendingVulnFixRunner = runner;
      getSec()?.setVulnerabilityFixRunner(runner);
    },
  };

  const servicesStore = {
    unreadCount: computed(
      () =>
        refs.servicesStore()?.unreadCount() ?? pendingNotifications().filter((n) => !n.read).length,
    ),
    notifications: computed(() => refs.servicesStore()?.notifications() ?? pendingNotifications()),
    ports: computed(() => refs.servicesStore()?.ports() ?? defaultPorts),
    setTaskExecutionDelegate: (
      delegate: Parameters<WorkbenchServicesStore['setTaskExecutionDelegate']>[0],
    ): void => {
      pendingTaskDelegate = delegate;
      getSvc()?.setTaskExecutionDelegate(delegate);
    },
    setPortStopDelegate: (
      delegate: Parameters<WorkbenchServicesStore['setPortStopDelegate']>[0],
    ): void => {
      pendingPortStopDelegate = delegate;
      getSvc()?.setPortStopDelegate(delegate);
    },
    hydrateWorkspace: async (root: string): Promise<void> => {
      host.setWorkspaceRoot(root);
      await getSvc()?.hydrateWorkspace(root);
    },
    resetWorkspace: (): void => {
      getSvc()?.resetWorkspace();
    },
    pushNotification: (item: PushNotificationInput): void => {
      const loaded = getSvc();
      if (loaded) {
        loaded.pushNotification(item);
      } else {
        pendingNotificationInputs.push(item);
        pendingNotifications.update((list) => [
          {
            id: `pending-${list.length + 1}`,
            title: item.title,
            message: item.message,
            severity: item.severity ?? 'info',
            source: item.source ?? 'IDE',
            timestampMs: Date.now(),
            read: false,
            actionLabel: item.actionLabel,
            actionCommandId: item.actionCommandId,
          },
          ...list,
        ]);
      }
    },
  };

  return { securityService, servicesStore };
}

export function createToolDomainFacades(
  host: LazyFacadeHost,
  refs: {
    debug: WritableSignal<DebugService | null>;
    testRunner: WritableSignal<TestRunnerService | null>;
    httpClient: WritableSignal<HttpClientService | null>;
    webStudio: WritableSignal<WebStudioService | null>;
    profiler: WritableSignal<ProfilerService | null>;
    marketplace: WritableSignal<MarketplaceService | null>;
    remote: WritableSignal<RemoteWorkspaceService | null>;
    architecture: WritableSignal<ArchitectureGraphService | null>;
    collab: WritableSignal<CollabService | null>;
    codeAnalysis: WritableSignal<CodeAnalysisService | null>;
    productivity: WritableSignal<ProductivityService | null>;
  },
) {
  const remoteTrusted = signal(true);
  const marketplaceTrusted = signal(true);
  const codeAnalysisHasLiveIndex = signal(false);
  let pendingRemoteDelegate: RemoteWorkspaceFileDelegate | null = null;
  const MAX_BUFFERED_LOCATIONS = 100;
  const MAX_BUFFERED_HISTORY_SNAPSHOTS = 50;
  let pendingSsrFileWriter: ProductivitySsrFileWriter | null = null;
  let pendingHttpScratchRunner: ProductivityHttpScratchRunner | null = null;
  let pendingActiveFilePath: string | null = null;
  let pendingOpenFilePaths: readonly string[] | null = null;
  let pendingChangedFilePaths: ReadonlySet<string> | null = null;
  let pendingActiveFileTodos: Parameters<ProductivityService['syncActiveFileTodos']> | null = null;
  let pendingLocations: Parameters<ProductivityService['recordLocation']>[] = [];
  let pendingLocalHistorySnapshots: Parameters<ProductivityService['addLocalHistorySnapshot']>[] =
    [];

  host.registry.onRegister<DebugService>('debug', (s) => {
    if (host.getWorkspaceRoot()) void s.initialize(host.getWorkspaceRoot());
    refs.debug.set(s);
  });
  host.registry.onRegister<TestRunnerService>('testRunner', (s) => {
    if (host.getWorkspaceRoot()) s.setWorkspaceRoot(host.getWorkspaceRoot());
    refs.testRunner.set(s);
  });
  host.registry.onRegister<HttpClientService>('httpClient', (s) => refs.httpClient.set(s));
  host.registry.onRegister<WebStudioService>('webStudio', (s) => {
    if (host.getWorkspaceRoot()) void s.hydrateWorkspace(host.getWorkspaceRoot());
    refs.webStudio.set(s);
  });
  host.registry.onRegister<ProfilerService>('profiler', (s) => {
    void s.hydrateDesktop();
    refs.profiler.set(s);
  });
  host.registry.onRegister<MarketplaceService>('marketplace', (s) => {
    s.setWorkspaceTrusted(marketplaceTrusted());
    if (host.getWorkspaceRoot()) s.setWorkspaceRoot(host.getWorkspaceRoot());
    refs.marketplace.set(s);
  });
  host.registry.onRegister<RemoteWorkspaceService>('remote', (s) => {
    s.setWorkspaceTrusted(remoteTrusted());
    if (pendingRemoteDelegate) s.setWorkspaceFileDelegate(pendingRemoteDelegate);
    if (host.getWorkspaceRoot()) void s.hydrateWorkspace(host.getWorkspaceRoot());
    refs.remote.set(s);
  });
  host.registry.onRegister<ArchitectureGraphService>('architecture', (s) => {
    if (host.getWorkspaceRoot()) void s.hydrateWorkspace(host.getWorkspaceRoot());
    refs.architecture.set(s);
  });
  host.registry.onRegister<CollabService>('collab', (s) => refs.collab.set(s));
  host.registry.onRegister<CodeAnalysisService>('codeAnalysis', (s) => {
    if (codeAnalysisHasLiveIndex()) s.hasLiveIndex.set(true);
    if (host.getWorkspaceRoot()) void s.hydrateWorkspace(host.getWorkspaceRoot());
    refs.codeAnalysis.set(s);
  });
  host.registry.onRegister<ProductivityService>('productivity', (s) => {
    if (pendingSsrFileWriter) s.setSsrFileWriter(pendingSsrFileWriter);
    if (pendingHttpScratchRunner) s.setHttpScratchRunner(pendingHttpScratchRunner);
    if (pendingActiveFilePath !== null) {
      s.setActiveFilePath(pendingActiveFilePath);
      pendingActiveFilePath = null;
    }
    if (pendingOpenFilePaths !== null) {
      s.syncOpenFilePaths(pendingOpenFilePaths);
      pendingOpenFilePaths = null;
    }
    if (pendingChangedFilePaths !== null) {
      s.syncChangedFilePaths(pendingChangedFilePaths);
      pendingChangedFilePaths = null;
    }
    if (pendingActiveFileTodos !== null) {
      s.syncActiveFileTodos(...pendingActiveFileTodos);
      pendingActiveFileTodos = null;
    }
    if (pendingLocations.length > 0) {
      for (const locArgs of pendingLocations) {
        s.recordLocation(...locArgs);
      }
      pendingLocations = [];
    }
    if (pendingLocalHistorySnapshots.length > 0) {
      for (const snapArgs of pendingLocalHistorySnapshots) {
        s.addLocalHistorySnapshot(...snapArgs);
      }
      pendingLocalHistorySnapshots = [];
    }
    if (host.getWorkspaceRoot()) void s.hydrateWorkspace(host.getWorkspaceRoot());
    refs.productivity.set(s);
  });

  const debugService = {
    activeFile: computed(() => refs.debug()?.activeFile() ?? null),
    activeLine: computed(() => refs.debug()?.activeLine() ?? null),
    breakpointsMuted: computed(() => refs.debug()?.breakpointsMuted() ?? false),
    isRunning: computed(() => refs.debug()?.isRunning() ?? false),
    isPaused: computed(() => refs.debug()?.isPaused() ?? false),
    sessionId: computed(() => refs.debug()?.sessionId() ?? null),
    sessionState: computed(() => refs.debug()?.sessionState() ?? 'idle'),
    errorMessage: computed(() => refs.debug()?.errorMessage() ?? null),
    breakpointsForFile: (path: string) => refs.debug()?.breakpointsForFile(path) ?? [],
    inlineValuesForFile: (path: string) => refs.debug()?.inlineValuesForFile(path) ?? [],
    initialize: async (root?: string): Promise<void> => {
      if (root !== undefined) host.setWorkspaceRoot(root);
      await host.getLoaded('debug', refs.debug)?.initialize(root);
    },
    resetWorkspace: (): void => host.getLoaded('debug', refs.debug)?.resetWorkspace(),
    toggleBreakpoint: async (filePath: string, line: number): Promise<void> => {
      await (await host.loadDebug())?.toggleBreakpoint(filePath, line);
    },
    start: (...args: Parameters<DebugService['start']>): Promise<void> => {
      const existing = host.getLoaded('debug', refs.debug);
      return existing
        ? existing.start(...args)
        : host.loadDebug().then((svc) => svc?.start(...args));
    },
    stop: async (): Promise<void> => {
      await host.getLoaded('debug', refs.debug)?.stop();
    },
    continue: async (): Promise<void> => {
      await host.getLoaded('debug', refs.debug)?.continue();
    },
    stepOver: async (): Promise<void> => {
      await host.getLoaded('debug', refs.debug)?.stepOver();
    },
    stepInto: async (): Promise<void> => {
      await host.getLoaded('debug', refs.debug)?.stepInto();
    },
    stepOut: async (): Promise<void> => {
      await host.getLoaded('debug', refs.debug)?.stepOut();
    },
    evaluateHover: async (expr: string) => {
      const loaded = host.getLoaded('debug', refs.debug);
      return loaded ? loaded.evaluateHover(expr) : null;
    },
    debugNpmScript: async (...args: Parameters<DebugService['debugNpmScript']>): Promise<void> => {
      await (await host.loadDebug())?.debugNpmScript(...args);
    },
    debugCargo: async (...args: Parameters<DebugService['debugCargo']>): Promise<void> => {
      await (await host.loadDebug())?.debugCargo(...args);
    },
    debugTest: async (...args: Parameters<DebugService['debugTest']>): Promise<void> => {
      await (await host.loadDebug())?.debugTest(...args);
    },
    debugCurrentFile: async (
      ...args: Parameters<DebugService['debugCurrentFile']>
    ): Promise<void> => {
      await (await host.loadDebug())?.debugCurrentFile(...args);
    },
  };

  const testRunnerService = {
    liveTestingEnabled: computed(() => refs.testRunner()?.liveTestingEnabled() ?? false),
    gutterCoverageForFile: (path: string) => refs.testRunner()?.gutterCoverageForFile(path) ?? [],
    testNodesForFile: (path: string) => refs.testRunner()?.testNodesForFile(path) ?? [],
    runnerSupportsDebug: (
      framework: Parameters<
        NonNullable<ReturnType<typeof refs.testRunner>>['runnerSupportsDebug']
      >[0],
      runnerId?: string | null,
    ) =>
      refs.testRunner()?.runnerSupportsDebug(framework, runnerId) ??
      (framework !== 'dotnet' && framework !== 'phpunit'),
    setWorkspaceRoot: (root?: string): void => {
      if (root !== undefined) host.setWorkspaceRoot(root);
      host.getLoaded('testRunner', refs.testRunner)?.setWorkspaceRoot(root);
    },
    resetWorkspace: (): void => host.getLoaded('testRunner', refs.testRunner)?.resetWorkspace(),
    notifyFilesChanged: async (paths: readonly string[]): Promise<void> => {
      await host.getLoaded('testRunner', refs.testRunner)?.notifyFilesChanged(paths);
    },
    planAffectedForFiles: async (changedFiles: readonly string[]) =>
      (await host.loadTestRunner())?.planAffectedForFiles(changedFiles),
    runAffectedForFiles: async (changedFiles: readonly string[]): Promise<void> => {
      await (await host.loadTestRunner())?.runAffectedForFiles(changedFiles);
    },
    runTestAtLocation: async (
      filePath: string,
      testName: string,
      testId?: string,
      framework?: Parameters<
        NonNullable<ReturnType<typeof refs.testRunner>>['runTestAtLocation']
      >[3],
    ): Promise<void> => {
      await (await host.loadTestRunner())?.runTestAtLocation(filePath, testName, testId, framework);
    },
    runAll: async (): Promise<void> => {
      await (await host.loadTestRunner())?.runAll();
    },
    toggleLiveTesting: (): void =>
      host.dispatchOrLoad(
        'testRunner',
        refs.testRunner,
        () => host.loadTestRunner(),
        (s) => s.toggleLiveTesting(),
      ),
  };

  const httpClientService = {
    errorMessage: computed(() => refs.httpClient()?.errorMessage() ?? null),
    setUrl: (url: string): void =>
      host.dispatchOrLoad(
        'httpClient',
        refs.httpClient,
        () => host.loadHttpClient(),
        (s) => s.setUrl(url),
      ),
    setMethod: (method: Parameters<HttpClientService['setMethod']>[0]): void =>
      host.dispatchOrLoad(
        'httpClient',
        refs.httpClient,
        () => host.loadHttpClient(),
        (s) => s.setMethod(method),
      ),
    setRequestName: (name: string): void =>
      host.dispatchOrLoad(
        'httpClient',
        refs.httpClient,
        () => host.loadHttpClient(),
        (s) => s.setRequestName(name),
      ),
    setBody: (body: string): void =>
      host.dispatchOrLoad(
        'httpClient',
        refs.httpClient,
        () => host.loadHttpClient(),
        (s) => s.setBody(body),
      ),
    addHeader: (key: string, value: string): void =>
      host.dispatchOrLoad(
        'httpClient',
        refs.httpClient,
        () => host.loadHttpClient(),
        (s) => s.addHeader(key, value),
      ),
    parseHttpText: async (text: string): ReturnType<HttpClientService['parseHttpText']> =>
      (await host.loadHttpClient()).parseHttpText(text),
    loadRequestBlock: (block: Parameters<HttpClientService['loadRequestBlock']>[0]): void =>
      host.dispatchOrLoad(
        'httpClient',
        refs.httpClient,
        () => host.loadHttpClient(),
        (s) => s.loadRequestBlock(block),
      ),
    sendRequest: async (): ReturnType<HttpClientService['sendRequest']> =>
      (await host.loadHttpClient()).sendRequest(),
  };

  const webStudioService = {
    hydrateWorkspace: async (root: string): Promise<void> => {
      host.setWorkspaceRoot(root);
      await host.getLoaded('webStudio', refs.webStudio)?.hydrateWorkspace(root);
    },
    resetWorkspace: (): void => host.getLoaded('webStudio', refs.webStudio)?.resetWorkspace(),
  };

  const profilerService = {
    hydrateDesktop: async (): Promise<void> => {
      await host.getLoaded('profiler', refs.profiler)?.hydrateDesktop();
    },
    beginAttach: (...args: Parameters<ProfilerService['beginAttach']>): void =>
      host.dispatchOrLoad(
        'profiler',
        refs.profiler,
        () => host.loadProfiler(),
        (s) => s.beginAttach(...args),
      ),
    reportAttachOutcome: (...args: Parameters<ProfilerService['reportAttachOutcome']>): void =>
      host.dispatchOrLoad(
        'profiler',
        refs.profiler,
        () => host.loadProfiler(),
        (s) => s.reportAttachOutcome(...args),
      ),
  };

  const marketplaceService = {
    setWorkspaceTrusted: (trusted: boolean): void => {
      marketplaceTrusted.set(trusted);
      host.getLoaded('marketplace', refs.marketplace)?.setWorkspaceTrusted(trusted);
    },
    setWorkspaceRoot: (root: string): void => {
      host.setWorkspaceRoot(root);
      host.getLoaded('marketplace', refs.marketplace)?.setWorkspaceRoot(root);
    },
    refreshLiveCatalog: async (): Promise<void> => {
      await host.getLoaded('marketplace', refs.marketplace)?.refreshLiveCatalog();
    },
  };

  const remoteService = {
    workspaceTrusted: remoteTrusted.asReadonly(),
    activeTransportLabel: computed(() => refs.remote()?.activeTransportLabel() ?? 'Local'),
    sshHosts: computed(() => refs.remote()?.sshHosts() ?? []),
    devContainers: computed(() => refs.remote()?.devContainers() ?? []),
    setWorkspaceTrusted: (trusted: boolean): void => {
      remoteTrusted.set(trusted);
      host.getLoaded('remote', refs.remote)?.setWorkspaceTrusted(trusted);
    },
    setWorkspaceFileDelegate: (delegate: RemoteWorkspaceFileDelegate | null): void => {
      pendingRemoteDelegate = delegate;
      host.getLoaded('remote', refs.remote)?.setWorkspaceFileDelegate(delegate);
    },
    hydrateWorkspace: async (root: string): Promise<void> => {
      host.setWorkspaceRoot(root);
      await host.getLoaded('remote', refs.remote)?.hydrateWorkspace(root);
    },
    resetWorkspace: (): void => host.getLoaded('remote', refs.remote)?.resetWorkspace(),
  };

  const architectureService = {
    hydrateWorkspace: async (root: string): Promise<void> => {
      host.setWorkspaceRoot(root);
      await host.getLoaded('architecture', refs.architecture)?.hydrateWorkspace(root);
    },
    resetWorkspace: (): void => host.getLoaded('architecture', refs.architecture)?.resetWorkspace(),
  };

  const collabService = {
    sessionActive: computed(() => refs.collab()?.sessionActive() ?? false),
    isGuest: computed(() => refs.collab()?.isGuest() ?? false),
    participants: computed(() => refs.collab()?.participants() ?? []),
    sharedResources: computed(() => refs.collab()?.sharedResources() ?? []),
    followingParticipant: computed(() => refs.collab()?.followingParticipant() ?? null),
    followPaused: computed(() => refs.collab()?.followPaused() ?? false),
    pendingFollowNavigation: computed(() => refs.collab()?.pendingFollowNavigation() ?? null),
    editorRemotePresences: computed(() => refs.collab()?.editorRemotePresences() ?? []),
    setActiveEditorLocation: (filePath: string, line: number): void =>
      host.getLoaded('collab', refs.collab)?.setActiveEditorLocation(filePath, line),
    openSharedFile: async (filePath: string) => (await host.loadCollab()).openSharedFile(filePath),
    pauseFollow: (): void => host.getLoaded('collab', refs.collab)?.pauseFollow(),
    resumeFollow: (): void => host.getLoaded('collab', refs.collab)?.resumeFollow(),
  };

  const codeAnalysisService = {
    hasLiveIndex: Object.assign(
      computed(() => codeAnalysisHasLiveIndex() || (refs.codeAnalysis()?.hasLiveIndex() ?? false)),
      {
        set: (value: boolean): void => {
          codeAnalysisHasLiveIndex.set(value);
          host.getLoaded('codeAnalysis', refs.codeAnalysis)?.hasLiveIndex.set(value);
        },
      },
    ),
    indexedFiles: computed(() => refs.codeAnalysis()?.indexedFiles() ?? 0),
    hydrateWorkspace: async (root: string): Promise<void> => {
      host.setWorkspaceRoot(root);
      await host.getLoaded('codeAnalysis', refs.codeAnalysis)?.hydrateWorkspace(root);
    },
    resetWorkspace: (): void => {
      codeAnalysisHasLiveIndex.set(false);
      host.getLoaded('codeAnalysis', refs.codeAnalysis)?.resetWorkspace();
    },
    invalidateCaches: (): void => {
      host.getLoaded('codeAnalysis', refs.codeAnalysis)?.invalidateCaches();
    },
    safeDeleteItems: async (
      ...args: Parameters<CodeAnalysisService['safeDeleteItems']>
    ): ReturnType<CodeAnalysisService['safeDeleteItems']> =>
      (await host.loadCodeAnalysis()).safeDeleteItems(...args),
  };

  const getProd = () => host.getLoaded('productivity', refs.productivity);
  const productivityService = {
    viewModes: computed(() => refs.productivity()?.viewModes() ?? DEFAULT_VIEW_MODES),
    screencastEvents: computed(() => refs.productivity()?.screencastEvents() ?? []),
    todos: computed(() => refs.productivity()?.todos() ?? []),
    recordingMacro: computed(() => refs.productivity()?.recordingMacro() ?? false),
    recentLocationsChangedOnly: computed(
      () => refs.productivity()?.recentLocationsChangedOnly() ?? false,
    ),
    setSsrFileWriter: (writer: ProductivitySsrFileWriter | null): void => {
      pendingSsrFileWriter = writer;
      getProd()?.setSsrFileWriter(writer);
    },
    setHttpScratchRunner: (runner: ProductivityHttpScratchRunner | null): void => {
      pendingHttpScratchRunner = runner;
      getProd()?.setHttpScratchRunner(runner);
    },
    hydrateWorkspace: async (root: string): Promise<void> => {
      host.setWorkspaceRoot(root);
      await getProd()?.hydrateWorkspace(root);
    },
    resetWorkspace: (): void => {
      pendingActiveFilePath = null;
      pendingOpenFilePaths = null;
      pendingChangedFilePaths = null;
      pendingActiveFileTodos = null;
      pendingLocations = [];
      pendingLocalHistorySnapshots = [];
      getProd()?.resetWorkspace();
    },
    setActiveFilePath: (path: string): void => {
      const loaded = getProd();
      if (loaded) {
        loaded.setActiveFilePath(path);
      } else {
        pendingActiveFilePath = path;
      }
    },
    syncOpenFilePaths: (paths: readonly string[]): void => {
      const loaded = getProd();
      if (loaded) {
        loaded.syncOpenFilePaths(paths);
      } else {
        pendingOpenFilePaths = [...paths];
      }
    },
    syncChangedFilePaths: (paths: ReadonlySet<string>): void => {
      const loaded = getProd();
      if (loaded) {
        loaded.syncChangedFilePaths(paths);
      } else {
        pendingChangedFilePaths = new Set(paths);
      }
    },
    syncActiveFileTodos: (
      ...args: Parameters<ProductivityService['syncActiveFileTodos']>
    ): void => {
      const loaded = getProd();
      if (loaded) {
        loaded.syncActiveFileTodos(...args);
      } else {
        pendingActiveFileTodos = args;
      }
    },
    addLocalHistorySnapshot: (
      ...args: Parameters<ProductivityService['addLocalHistorySnapshot']>
    ): void => {
      const loaded = getProd();
      if (loaded) {
        loaded.addLocalHistorySnapshot(...args);
      } else {
        pendingLocalHistorySnapshots.push(args);
        if (pendingLocalHistorySnapshots.length > MAX_BUFFERED_HISTORY_SNAPSHOTS) {
          pendingLocalHistorySnapshots.shift();
        }
      }
    },
    recordLocation: (...args: Parameters<ProductivityService['recordLocation']>): void => {
      const loaded = getProd();
      if (loaded) {
        loaded.recordLocation(...args);
      } else {
        pendingLocations.push(args);
        if (pendingLocations.length > MAX_BUFFERED_LOCATIONS) {
          pendingLocations.shift();
        }
      }
    },
    recordMacroStep: (...args: Parameters<ProductivityService['recordMacroStep']>): void => {
      getProd()?.recordMacroStep(...args);
    },
    pushKeystroke: (keys: string): void => {
      getProd()?.pushKeystroke(keys);
    },
    toggleViewMode: async (
      mode: Parameters<ProductivityService['toggleViewMode']>[0],
    ): Promise<boolean> => {
      const existing = getProd();
      if (existing) {
        existing.toggleViewMode(mode);
        return existing.viewModes()[mode];
      }
      const svc = await host.loadProductivity();
      if (!svc) return false;
      svc.toggleViewMode(mode);
      return svc.viewModes()[mode];
    },
    setRecentLocationsChangedOnly: (changedOnly: boolean): void =>
      host.dispatchOrLoad(
        'productivity',
        refs.productivity,
        () => host.loadProductivity(),
        (s) => s.setRecentLocationsChangedOnly(changedOnly),
      ),
    refreshTodosFromBackend: async (): Promise<void> => {
      await (await host.loadProductivity())?.refreshTodosFromBackend();
    },
    loadCallHierarchyAt: async (
      ...args: Parameters<ProductivityService['loadCallHierarchyAt']>
    ): Promise<void> => {
      await (await host.loadProductivity())?.loadCallHierarchyAt(...args);
    },
    loadTypeHierarchyAt: async (
      ...args: Parameters<ProductivityService['loadTypeHierarchyAt']>
    ): Promise<void> => {
      await (await host.loadProductivity())?.loadTypeHierarchyAt(...args);
    },
  };

  return {
    debugService,
    testRunnerService,
    httpClientService,
    webStudioService,
    profilerService,
    marketplaceService,
    remoteService,
    architectureService,
    collabService,
    codeAnalysisService,
    productivityService,
  };
}
