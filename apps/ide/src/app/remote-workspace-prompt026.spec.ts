import { TestBed } from '@angular/core/testing';
import { describe, expect, it, vi } from 'vitest';
import {
  LOCAL_REMOTE_CONNECTION_STATUS,
  REMOTE_K8S_BACKEND_API,
  RemoteConnectionStatus,
  RemoteK8sBackendApi,
  RemoteReconnectResultItem,
  RemoteWorkspaceLifecycleEvent,
  buildRemoteTrustUriPreview,
} from '@dev-commander/ide-workbench/tokens';
import { RemoteSessionService } from '@dev-commander/ide-workbench/remote-service';
import { RemoteK8sPanelComponent } from '@dev-commander/ide-workbench/remote';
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
    ).toBe('remote://devcontainer/ctr-42/workspaces/repo');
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
});
