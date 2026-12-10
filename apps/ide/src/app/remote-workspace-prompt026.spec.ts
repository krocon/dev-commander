import { TestBed } from '@angular/core/testing';
import { describe, expect, it, vi } from 'vitest';
import {
  LOCAL_REMOTE_CONNECTION_STATUS,
  REMOTE_K8S_BACKEND_API,
  RemoteConnectWorkspaceRequest,
  RemoteConnectionStatus,
  RemoteK8sBackendApi,
  RemoteReconnectResultItem,
  RemoteWorkspaceLifecycleEvent,
  buildRemoteTrustUriPreview,
} from '@dev-commander/ide-workbench/tokens';
import { RemoteSessionService } from '@dev-commander/ide-workbench/remote-service';
import {
  RemoteK8sPanelComponent,
  RemoteWorkspaceService,
} from '@dev-commander/ide-workbench/remote';
import {
  RemoteFolderPickerDialogComponent,
  RemoteReconnectDialogComponent,
} from '@dev-commander/ide-workbench/remote-dialogs';
import { BackendConnectionService } from './core/backend/backend-connection.service';

function createStubRemoteBackend(
  overrides: Partial<RemoteK8sBackendApi> = {},
): RemoteK8sBackendApi {
  return {
    listSshHosts: vi.fn(async () => []),
    listSftpDir: vi.fn(async () => []),
    buildSshCommand: vi.fn(async () => []),
    startSshTunnel: vi.fn(async (_h, t) => t),
    stopSshTunnel: vi.fn(async () => true),
    listSshTunnels: vi.fn(async () => []),
    discoverDevContainers: vi.fn(async () => []),
    startDevContainer: vi.fn(async () => ({ started: false, containerId: null })),
    generateDevContainerTemplate: vi.fn(async () => '{}'),
    loadKubeConfig: vi.fn(async () => ({ currentContext: null, contexts: [] })),
    listNamespaces: vi.fn(async () => []),
    listWorkloadsAndPods: vi.fn(async () => []),
    listSecretsMasked: vi.fn(async () => []),
    listHelmReleases: vi.fn(async () => []),
    scaleWorkload: vi.fn(async () => ({
      applied: false,
      requiresProdConfirmation: false,
      message: '',
    })),
    restartWorkload: vi.fn(async () => ({
      applied: false,
      requiresProdConfirmation: false,
      message: '',
    })),
    buildPodExecCommand: vi.fn(async () => []),
    startPodLogsStream: vi.fn(async () => 's1'),
    stopPodLogsStream: vi.fn(async () => true),
    startPortForward: vi.fn(async (e) => e),
    stopPortForward: vi.fn(async () => true),
    dryRunYamlDiff: vi.fn(async () => ({
      hasChanges: false,
      addedLines: 0,
      removedLines: 0,
      unifiedDiff: '',
    })),
    applyYaml: vi.fn(async () => ({
      applied: false,
      requiresProdConfirmation: false,
      message: '',
    })),
    getRemoteConnectionStatus: vi.fn(async (): Promise<RemoteConnectionStatus> => ({
      ...LOCAL_REMOTE_CONNECTION_STATUS,
    })),
    subscribeRemoteEvents: vi.fn(async () => undefined),
    listRecentRemoteProjects: vi.fn(async () => []),
    removeRecentRemoteProject: vi.fn(async () => []),
    listWslDistros: vi.fn(async () => []),
    listRemoteForwardedPorts: vi.fn(async () => []),
    ...overrides,
  };
}

describe('Prompt 026: Real Remote Workspaces UI & Lifecycle', () => {
  it('computes canonical remote:// Workspace Trust URIs across SSH, Dev Container, WSL, and DirectStdio', () => {
    expect(buildRemoteTrustUriPreview({ kind: 'ssh', hostAlias: 'prod-box' }, '/srv/app')).toBe(
      'remote://ssh/prod-box/srv/app',
    );
    expect(
      buildRemoteTrustUriPreview(
        { kind: 'devContainer', name: 'Rust Dev', containerId: 'ctr-42' },
        '/workspaces/repo',
      ),
    ).toBe('remote://devcontainer/Rust-Dev/workspaces/repo');
    // Hoch-A: Trust URI remains identical before and after attaching an ephemeral containerId
    expect(
      buildRemoteTrustUriPreview(
        { kind: 'devContainer', name: 'Rust Dev', containerId: null },
        '/workspaces/repo',
      ),
    ).toBe('remote://devcontainer/Rust-Dev/workspaces/repo');
    expect(buildRemoteTrustUriPreview({ kind: 'wsl', distro: 'Ubuntu-24.04' }, '/home/dev/p')).toBe(
      'remote://wsl/Ubuntu-24.04/home/dev/p',
    );
    expect(buildRemoteTrustUriPreview({ kind: 'directStdio', label: 'e2e-host' }, '/tmp/ws')).toBe(
      'remote://direct/e2e-host/tmp/ws',
    );
  });

  it('tracks disconnect -> lossless reconnect lifecycle in RemoteSessionService', async () => {
    const holder: { emitEvent: ((ev: RemoteWorkspaceLifecycleEvent) => void) | null } = {
      emitEvent: null,
    };
    const backend = createStubRemoteBackend({
      subscribeRemoteEvents: vi.fn(async (cb) => {
        holder.emitEvent = cb;
      }),
      reconnectRemoteWorkspace: vi.fn(async (): Promise<RemoteReconnectResultItem> => ({
        status: {
          kind: 'ssh',
          phase: 'connected',
          label: 'SSH: devbox',
          authority: 'devbox',
          remoteWorkspaceRoot: '/srv/app',
          trustUri: 'remote://ssh/devbox/srv/app',
          target: { kind: 'ssh', hostAlias: 'devbox' },
          serverVersion: '1.0.0',
          clientVersion: '1.0.0',
          targetPlatform: 'linux-x86_64',
          serverPid: 4242,
          lastError: null,
          protectedDirtyBuffers: 1,
          forwardedPortsCount: 1,
          workspaceTrusted: true,
        },
        restoredBuffers: 1,
        restoredBufferPaths: ['src/main.ts'],
        restoredPorts: 1,
        upgradedFromVersion: null,
      })),
    });

    TestBed.configureTestingModule({
      providers: [{ provide: REMOTE_K8S_BACKEND_API, useValue: backend }],
    });
    const session = TestBed.inject(RemoteSessionService);
    await session.initialize();

    expect(session.statusBarLabel()).toBe('Local');
    expect(session.recentProjects()).toEqual([]);
    expect(session.wslDistros()).toEqual([]);

    holder.emitEvent?.({
      kind: 'stateChanged',
      status: {
        kind: 'ssh',
        phase: 'connected',
        label: 'SSH: devbox',
        authority: 'devbox',
        remoteWorkspaceRoot: '/srv/app',
        trustUri: 'remote://ssh/devbox/srv/app',
        target: { kind: 'ssh', hostAlias: 'devbox' },
        serverVersion: '1.0.0',
        clientVersion: '1.0.0',
        targetPlatform: 'linux-x86_64',
        serverPid: 1001,
        lastError: null,
        protectedDirtyBuffers: 0,
        forwardedPortsCount: 0,
        workspaceTrusted: true,
      },
    });
    expect(session.isRemote()).toBe(true);
    expect(session.statusBarLabel()).toBe('SSH: devbox');

    // Abrupt transport disconnect opens Reconnect dialog with dirty buffer paths
    holder.emitEvent?.({
      kind: 'disconnected',
      reason: 'SSH transport EOF',
      protectedDirtyBuffers: 2,
      dirtyPaths: ['src/main.ts', 'README.md'],
    });
    expect(session.isDisconnected()).toBe(true);
    expect(session.reconnectDialogOpen()).toBe(true);
    expect(session.status().protectedDirtyBuffers).toBe(2);
    expect(session.disconnectedDirtyPaths()).toEqual(['src/main.ts', 'README.md']);

    // Manual reconnect restores unsaved buffers and closes dialog
    const res = await session.reconnect();
    expect(res.restoredBuffers).toBe(1);
    expect(session.reconnectDialogOpen()).toBe(false);
    expect(session.isConnected()).toBe(true);
    expect(session.lastReconnectSummary()).toContain('1 unsaved buffer(s) preserved');
  });

  it('removes "Offline Preview" badge from RemoteK8sPanelComponent and renders honest empty states', () => {
    TestBed.configureTestingModule({
      imports: [RemoteK8sPanelComponent],
      providers: [{ provide: REMOTE_K8S_BACKEND_API, useValue: createStubRemoteBackend() }],
    });
    const fixture = TestBed.createComponent(RemoteK8sPanelComponent);
    fixture.detectChanges();
    const text = fixture.nativeElement.textContent ?? '';
    expect(text).not.toContain('Offline Preview');
    expect(text).toContain('Open Folder on Host...');
    expect(text).toContain('No recent remote projects yet.');
    expect(text).toContain('No WSL distributions detected.');
    expect(fixture.nativeElement.querySelector('button[aria-pressed]')).toBeNull();
  });

  it('renders native <dialog> RemoteFolderPickerDialogComponent and emits connect request', async () => {
    const backend = createStubRemoteBackend({
      browseRemoteHostDirs: vi.fn(async () => [
        { name: 'app', path: '/srv/app', isDir: true, sizeBytes: 0 },
      ]),
    });
    TestBed.configureTestingModule({
      imports: [RemoteFolderPickerDialogComponent],
      providers: [{ provide: REMOTE_K8S_BACKEND_API, useValue: backend }],
    });
    const fixture = TestBed.createComponent(RemoteFolderPickerDialogComponent);
    fixture.componentRef.setInput('open', true);
    fixture.detectChanges();

    const dialog = fixture.nativeElement.querySelector('dialog') as HTMLDialogElement | null;
    expect(dialog).not.toBeNull();
    expect(dialog?.getAttribute('aria-labelledby')).toBe('dc-rfp-title');

    const comp = fixture.componentInstance;
    comp.sshHostAlias.set('build-host');
    comp.remotePath.set('/srv/app');
    fixture.detectChanges();
    expect(comp.trustUriPreview()).toBe('remote://ssh/build-host/srv/app');

    await comp.browseCurrentPath();
    fixture.detectChanges();
    expect(comp.browseEntries().length).toBe(1);

    const emitted: unknown[] = [];
    comp.connectRequested.subscribe((req) => emitted.push(req));
    comp.submitConnect();
    expect(emitted.length).toBe(1);
    expect(emitted[0]).toMatchObject({
      remotePath: '/srv/app',
      target: { kind: 'ssh', hostAlias: 'build-host' },
    });
  });

  it('renders native <dialog> RemoteReconnectDialogComponent with protected dirty buffers', () => {
    TestBed.configureTestingModule({
      imports: [RemoteReconnectDialogComponent],
    });
    const fixture = TestBed.createComponent(RemoteReconnectDialogComponent);
    fixture.componentRef.setInput('open', true);
    fixture.componentRef.setInput('targetLabel', 'SSH: devbox');
    fixture.componentRef.setInput('reason', 'Broken pipe');
    fixture.componentRef.setInput('protectedDirtyBuffers', 2);
    fixture.componentRef.setInput('dirtyPaths', ['src/index.ts', 'Cargo.toml']);
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('dialog')).not.toBeNull();
    expect(el.textContent).toContain('SSH: devbox');
    expect(el.textContent).toContain('2 unsaved buffer(s) safely preserved locally');
    expect(el.textContent).toContain('src/index.ts');

    const reconnectSpy = vi.fn();
    const disconnectSpy = vi.fn();
    fixture.componentInstance.reconnectRequested.subscribe(reconnectSpy);
    fixture.componentInstance.disconnectRequested.subscribe(disconnectSpy);

    const buttons = Array.from(el.querySelectorAll('footer button')) as HTMLButtonElement[];
    buttons[0]?.click();
    buttons[1]?.click();
    expect(disconnectSpy).toHaveBeenCalledTimes(1);
    expect(reconnectSpy).toHaveBeenCalledTimes(1);
  });

  it('updates BackendConnectionService statusLabel accurately across phases', () => {
    const svc = new BackendConnectionService();
    expect(svc.statusLabel()).toBe('Local');
    svc.update({
      kind: 'ssh',
      phase: 'connected',
      label: 'SSH: prod',
      authority: 'prod',
      remoteWorkspaceRoot: '/srv/app',
      trustUri: 'remote://ssh/prod/srv/app',
      serverVersion: '1.0.0',
      clientVersion: '1.0.0',
      targetPlatform: 'linux-x86_64',
      lastError: null,
      protectedDirtyBuffers: 0,
      forwardedPortsCount: 1,
    });
    expect(svc.isRemote()).toBe(true);
    expect(svc.statusLabel()).toBe('SSH: prod');

    svc.patch({ phase: 'disconnected', protectedDirtyBuffers: 1 });
    expect(svc.isDisconnected()).toBe(true);
    expect(svc.statusLabel()).toBe('SSH: prod (Disconnected)');

    svc.resetToLocal();
    expect(svc.statusLabel()).toBe('Local');
  });

  it('[Hoch-7] SSH Connect opens Remote Folder Picker without faking SshRemote, and Reopen in Container triggers real connect', async () => {
    const startDevContainer = vi.fn(async () => ({ started: true, containerId: 'ctr-live-99' }));
    const backend = createStubRemoteBackend({
      listSshHosts: vi.fn(async () => [
        {
          id: 'h1',
          alias: 'prod-eu',
          hostName: '10.0.0.5',
          user: 'dev',
          port: 22,
          identityFile: '~/.ssh/id_ed25519',
          proxyJump: null,
          authMethod: 'ssh-agent' as const,
          remoteWorkspacePath: '/srv/prod',
          status: 'disconnected' as const,
        },
      ]),
      discoverDevContainers: vi.fn(async () => [
        {
          id: 'dc1',
          name: 'Rust Dev',
          configPath: '.devcontainer/devcontainer.json',
          sourceKind: 'image' as const,
          imageOrService: 'rust:1-bookworm',
          workspaceFolder: '/workspaces/app',
          forwardPorts: [3000],
          postCreateCommand: null,
          status: 'stopped' as const,
        },
      ]),
      startDevContainer,
    });

    TestBed.configureTestingModule({
      providers: [{ provide: REMOTE_K8S_BACKEND_API, useValue: backend }],
    });
    const remote = TestBed.inject(RemoteWorkspaceService);
    const session = TestBed.inject(RemoteSessionService);
    await remote.hydrateWorkspace('/tmp/local-ws');

    // SSH Connect opens picker with prefilled host & path, NEVER faking connected SshRemote!
    remote.connectSshHost('h1');
    expect(remote.transportMode()).toBe('Local');
    expect(session.folderPickerOpen()).toBe(true);
    expect(session.folderPickerInitialTarget()).toMatchObject({
      kind: 'ssh',
      hostAlias: 'prod-eu',
    });
    expect(session.folderPickerInitialPath()).toBe('/srv/prod');

    // Reopen in Container starts container and forwards real containerId to session connect listener!
    const connectRequests: RemoteConnectWorkspaceRequest[] = [];
    session.onConnectRequest((req) => connectRequests.push(req));
    remote.setWorkspaceTrusted(true);
    const res = remote.reopenInContainer('dc1');
    expect(res.ok).toBe(true);
    await Promise.resolve();
    await Promise.resolve();

    expect(startDevContainer).toHaveBeenCalledTimes(1);
    expect(connectRequests.length).toBe(1);
    expect(connectRequests[0]).toMatchObject({
      remotePath: '/workspaces/app',
      target: {
        kind: 'devContainer',
        name: 'Rust Dev',
        containerId: 'ctr-live-99',
        configPath: '.devcontainer/devcontainer.json',
      },
    });
  });

  it('[Hoch-9] emits zero undefined legacy --dc-* CSS tokens in rendered Remote UI component styles', () => {
    TestBed.configureTestingModule({
      imports: [
        RemoteK8sPanelComponent,
        RemoteFolderPickerDialogComponent,
        RemoteReconnectDialogComponent,
      ],
      providers: [{ provide: REMOTE_K8S_BACKEND_API, useValue: createStubRemoteBackend() }],
    });
    TestBed.createComponent(RemoteK8sPanelComponent).detectChanges();
    TestBed.createComponent(RemoteFolderPickerDialogComponent).detectChanges();
    TestBed.createComponent(RemoteReconnectDialogComponent).detectChanges();

    const cssText = Array.from(document.head.querySelectorAll('style'))
      .map((s) => s.textContent ?? '')
      .join('\n');
    const forbiddenUndefinedTokens = [
      '--dc-text-on-accent',
      '--dc-text-primary',
      '--dc-text-secondary',
      '--dc-border-default',
      '--dc-border-strong',
      '--dc-bg-input',
      '--dc-shadow-lg',
      '--dc-status-warning',
    ];
    for (const token of forbiddenUndefinedTokens) {
      expect(cssText, `Undefined token ${token} must not appear in rendered CSS`).not.toContain(
        `var(${token})`,
      );
    }
    expect(cssText).toContain('var(--dc-accent-fg)');
    expect(cssText).toContain('var(--dc-shadow-popover)');
  });

  it('[Mittel-15 & Niedrig-18] preserves recent remotePath in folder picker and shows remote workspace trust badge', () => {
    TestBed.configureTestingModule({
      imports: [RemoteK8sPanelComponent, RemoteFolderPickerDialogComponent],
      providers: [{ provide: REMOTE_K8S_BACKEND_API, useValue: createStubRemoteBackend() }],
    });
    const session = TestBed.inject(RemoteSessionService);
    const remote = TestBed.inject(RemoteWorkspaceService);

    // Mittel-15: openFolderPicker(target, remotePath) pre-fills RemoteFolderPickerDialogComponent
    session.openFolderPicker({ kind: 'ssh', hostAlias: 'staging' }, '/srv/custom-app');
    const pickerFix = TestBed.createComponent(RemoteFolderPickerDialogComponent);
    pickerFix.componentRef.setInput('open', true);
    pickerFix.detectChanges();
    expect(pickerFix.componentInstance.sshHostAlias()).toBe('staging');
    expect(pickerFix.componentInstance.remotePath()).toBe('/srv/custom-app');

    // Niedrig-18: Trust badge in RemoteK8sPanelComponent follows remoteSession.status().workspaceTrusted
    remote.setWorkspaceTrusted(false);
    session.status.set({
      ...LOCAL_REMOTE_CONNECTION_STATUS,
      kind: 'ssh',
      phase: 'connected',
      label: 'SSH: staging',
      workspaceTrusted: true,
    });
    const panelFix = TestBed.createComponent(RemoteK8sPanelComponent);
    panelFix.detectChanges();
    expect(panelFix.componentInstance.effectiveWorkspaceTrusted()).toBe(true);
    expect(panelFix.nativeElement.textContent).toContain('Trusted');

    session.status.set({
      ...session.status(),
      workspaceTrusted: false,
    });
    panelFix.detectChanges();
    expect(panelFix.componentInstance.effectiveWorkspaceTrusted()).toBe(false);
    expect(panelFix.nativeElement.textContent).toContain('Restricted');
  });

  it('[Mittel-C] preserves all SSH host parameters, defaults forwardAgent to false, and preserves DevContainer localWorkspaceRoot', () => {
    TestBed.configureTestingModule({
      imports: [RemoteFolderPickerDialogComponent],
      providers: [{ provide: REMOTE_K8S_BACKEND_API, useValue: createStubRemoteBackend() }],
    });
    const session = TestBed.inject(RemoteSessionService);

    // Default SSH target must NOT force forwardAgent: true
    const defaultFix = TestBed.createComponent(RemoteFolderPickerDialogComponent);
    defaultFix.detectChanges();
    expect(defaultFix.componentInstance.sshForwardAgent()).toBe(false);
    const defTarget = defaultFix.componentInstance.currentTarget();
    expect(defTarget.kind).toBe('ssh');
    if (defTarget.kind === 'ssh') {
      expect(defTarget.forwardAgent).toBe(false);
    }

    // All SSH parameters from openFolderPicker / Recent / ~/.ssh/config survive submit verbatim!
    session.openFolderPicker(
      {
        kind: 'ssh',
        hostAlias: 'prod-eu',
        hostName: '10.24.0.9',
        user: 'deploy',
        port: 2222,
        identityFile: '/home/me/.ssh/id_prod',
        proxyJump: 'bastion.corp',
        forwardAgent: false,
        sshConfigFile: '/tmp/custom-ssh-config',
        remoteServerPath: '/opt/dc/dc-server',
      },
      '/srv/checkout',
    );
    const sshFix = TestBed.createComponent(RemoteFolderPickerDialogComponent);
    sshFix.componentRef.setInput('open', true);
    sshFix.detectChanges();
    const emitted: RemoteConnectWorkspaceRequest[] = [];
    sshFix.componentInstance.connectRequested.subscribe((req) => emitted.push(req));
    sshFix.componentInstance.submitConnect();

    expect(emitted.length).toBe(1);
    expect(emitted[0].remotePath).toBe('/srv/checkout');
    expect(emitted[0].target).toEqual({
      kind: 'ssh',
      hostAlias: 'prod-eu',
      hostName: '10.24.0.9',
      user: 'deploy',
      port: 2222,
      identityFile: '/home/me/.ssh/id_prod',
      proxyJump: 'bastion.corp',
      forwardAgent: false,
      sshConfigFile: '/tmp/custom-ssh-config',
      remoteServerPath: '/opt/dc/dc-server',
    });

    // DevContainer localWorkspaceRoot also survives submit verbatim!
    session.openFolderPicker(
      {
        kind: 'devContainer',
        name: 'Rust Dev',
        containerId: null,
        configPath: '.devcontainer/devcontainer.json',
        localWorkspaceRoot: '/Users/dev/project',
        image: 'rust:1-bookworm',
        remoteUser: 'vscode',
        remoteServerPath: '/usr/local/bin/dc-server',
      },
      '/workspaces/project',
    );
    const dcFix = TestBed.createComponent(RemoteFolderPickerDialogComponent);
    dcFix.componentRef.setInput('open', true);
    dcFix.detectChanges();
    const dcEmitted: RemoteConnectWorkspaceRequest[] = [];
    dcFix.componentInstance.connectRequested.subscribe((req) => dcEmitted.push(req));
    dcFix.componentInstance.submitConnect();

    expect(dcEmitted.length).toBe(1);
    expect(dcEmitted[0].target).toEqual({
      kind: 'devContainer',
      name: 'Rust Dev',
      containerId: null,
      configPath: '.devcontainer/devcontainer.json',
      localWorkspaceRoot: '/Users/dev/project',
      image: 'rust:1-bookworm',
      remoteUser: 'vscode',
      remoteServerPath: '/usr/local/bin/dc-server',
    });
  });

  it('[Final Mittel & Niedrig-1] clears/re-syncs hidden SSH & DevContainer signals on alias/chip change and matches Rust per-char sanitization', () => {
    // Niedrig-1: Character-by-character sanitization parity with Rust `protocol.rs`
    expect(
      buildRemoteTrustUriPreview(
        { kind: 'devContainer', name: 'Rust (Dev)', containerId: null },
        '/workspaces/app',
      ),
    ).toBe('remote://devcontainer/Rust--Dev-/workspaces/app');

    TestBed.configureTestingModule({
      imports: [RemoteFolderPickerDialogComponent],
      providers: [{ provide: REMOTE_K8S_BACKEND_API, useValue: createStubRemoteBackend() }],
    });
    const session = TestBed.inject(RemoteSessionService);

    // Mittel (a): Prefill `prod-eu` with hidden SSH parameters, then edit alias -> must clear/re-sync!
    session.openFolderPicker(
      {
        kind: 'ssh',
        hostAlias: 'prod-eu',
        hostName: '10.24.0.9',
        user: 'deploy',
        port: 2222,
        identityFile: '/home/me/.ssh/id_prod',
        proxyJump: 'bastion.prod',
        forwardAgent: true,
        sshConfigFile: '/tmp/prod.ssh',
        remoteServerPath: '/opt/prod/dc-server',
      },
      '/srv/prod',
    );
    const fix = TestBed.createComponent(RemoteFolderPickerDialogComponent);
    fix.componentRef.setInput('sshHosts', [
      {
        id: 'ssh-staging',
        alias: 'staging',
        hostName: '10.99.0.5',
        user: 'stage',
        port: 2200,
        identityFile: '/home/me/.ssh/id_staging',
        proxyJump: 'jump.stage',
        authMethod: 'key-file',
        remoteWorkspacePath: '/srv/staging',
        status: 'disconnected',
      },
    ]);
    fix.componentRef.setInput('localWorkspaceRoot', '/Users/dev/local-repo');
    fix.componentRef.setInput('open', true);
    fix.detectChanges();

    // Changing alias to an unknown host MUST clear all hidden SSH fields from `prod-eu`!
    fix.componentInstance.onSshHostAliasInput('custom-host');
    const customTarget = fix.componentInstance.currentTarget();
    expect(customTarget).toEqual({
      kind: 'ssh',
      hostAlias: 'custom-host',
      hostName: null,
      user: 'deploy',
      port: null,
      identityFile: null,
      proxyJump: 'bastion.prod',
      forwardAgent: false,
      sshConfigFile: null,
      remoteServerPath: null,
    });

    // Changing alias to known `staging` host MUST sync all fields from `sshHosts()`!
    fix.componentInstance.onSshHostAliasInput('staging');
    const stagingTarget = fix.componentInstance.currentTarget();
    expect(stagingTarget).toEqual({
      kind: 'ssh',
      hostAlias: 'staging',
      hostName: '10.99.0.5',
      user: 'stage',
      port: 2200,
      identityFile: '/home/me/.ssh/id_staging',
      proxyJump: 'jump.stage',
      forwardAgent: false,
      sshConfigFile: null,
      remoteServerPath: null,
    });

    // Mittel (b): Prefill running DevContainer with containerId, then select another chip -> clears old containerId!
    session.openFolderPicker(
      {
        kind: 'devContainer',
        name: 'Old Container',
        containerId: 'old-cid-999',
        configPath: '.devcontainer/old/devcontainer.json',
        localWorkspaceRoot: '/old/root',
        image: 'old:1',
        remoteUser: 'root',
        remoteServerPath: '/old/dc-server',
      },
      '/workspaces/old',
    );
    const dcFix = TestBed.createComponent(RemoteFolderPickerDialogComponent);
    dcFix.componentRef.setInput('localWorkspaceRoot', '/Users/dev/local-repo');
    dcFix.componentRef.setInput('open', true);
    dcFix.detectChanges();

    dcFix.componentInstance.selectDevContainer({
      id: 'dc-node',
      name: 'Node 22 Dev',
      configPath: '.devcontainer/node/devcontainer.json',
      sourceKind: 'image',
      imageOrService: 'node:22-bookworm',
      workspaceFolder: '/workspaces/node-app',
      forwardPorts: [3000],
      postCreateCommand: null,
      status: 'stopped',
    });
    expect(dcFix.componentInstance.remotePath()).toBe('/workspaces/node-app');
    expect(dcFix.componentInstance.currentTarget()).toEqual({
      kind: 'devContainer',
      name: 'Node 22 Dev',
      containerId: null,
      configPath: '.devcontainer/node/devcontainer.json',
      localWorkspaceRoot: '/Users/dev/local-repo',
      image: 'node:22-bookworm',
      remoteUser: null,
      remoteServerPath: null,
    });
  });
});
