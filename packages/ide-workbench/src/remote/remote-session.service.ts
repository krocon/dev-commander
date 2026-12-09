import { Injectable, computed, inject, signal } from '@angular/core';
import {
  DevContainerItem,
  LOCAL_REMOTE_CONNECTION_STATUS,
  REMOTE_K8S_BACKEND_API,
  RemoteBootstrapReportItem,
  RemoteConnectWorkspaceRequest,
  RemoteConnectionStatus,
  RemoteDirItem,
  RemoteForwardedPortItem,
  RemoteRecentProjectItem,
  RemoteReconnectResultItem,
  RemoteTargetSpecItem,
  RemoteWorkspaceLifecycleEvent,
  SshHostItem,
  WslDistroItem,
} from './remote.models';

/**
 * Coordinates real Remote Workspace connections (`dc-server` over SSH, Dev Container,
 * WSL, or DirectStdio), recent remote projects, WSL discovery, automatic port forwards,
 * and lossless disconnect/reconnect dialog state.
 */
@Injectable({ providedIn: 'root' })
export class RemoteSessionService {
  private readonly backend = inject(REMOTE_K8S_BACKEND_API, { optional: true });
  private initialized = false;
  private lifecycleListeners: ((event: RemoteWorkspaceLifecycleEvent) => void)[] = [];
  private uiListeners: ((action: 'openFolderPicker' | 'openReconnectDialog') => void)[] = [];
  private connectListeners: ((request: RemoteConnectWorkspaceRequest) => void)[] = [];

  readonly status = signal<RemoteConnectionStatus>(LOCAL_REMOTE_CONNECTION_STATUS);
  readonly recentProjects = signal<readonly RemoteRecentProjectItem[]>([]);
  readonly wslDistros = signal<readonly WslDistroItem[]>([]);
  readonly forwardedPorts = signal<readonly RemoteForwardedPortItem[]>([]);
  readonly bootstrapStage = signal<string | null>(null);
  readonly bootstrapMessage = signal<string | null>(null);
  readonly connecting = signal<boolean>(false);
  readonly reconnecting = signal<boolean>(false);
  readonly lastError = signal<string | null>(null);
  readonly lastReconnectSummary = signal<string | null>(null);

  readonly folderPickerOpen = signal<boolean>(false);
  readonly folderPickerInitialTarget = signal<RemoteTargetSpecItem | null>(null);
  readonly folderPickerInitialPath = signal<string | null>(null);
  readonly reconnectDialogOpen = signal<boolean>(false);
  readonly disconnectReason = signal<string | null>(null);
  readonly disconnectedDirtyPaths = signal<readonly string[]>([]);

  readonly isDesktopBackend = computed<boolean>(() => this.backend !== null);
  readonly isRemote = computed<boolean>(() => this.status().kind !== 'local');
  readonly isConnected = computed<boolean>(() => this.status().phase === 'connected');
  readonly isDisconnected = computed<boolean>(
    () => this.status().kind !== 'local' && this.status().phase === 'disconnected',
  );
  readonly transportBadgeMode = computed<'Local' | 'SshRemote' | 'DevContainer'>(() => {
    const s = this.status();
    if (s.kind === 'local') {
      return 'Local';
    }
    return s.kind === 'devContainer' ? 'DevContainer' : 'SshRemote';
  });

  readonly statusBarLabel = computed<string>(() => {
    const s = this.status();
    if (s.kind === 'local') {
      return 'Local';
    }
    if (s.phase === 'connecting') {
      return `${s.label} (Connecting...)`;
    }
    if (s.phase === 'reconnecting') {
      return `${s.label} (Reconnecting...)`;
    }
    if (s.phase === 'disconnected') {
      return `${s.label} (Disconnected)`;
    }
    return s.label;
  });

  onLifecycleEvent(listener: (event: RemoteWorkspaceLifecycleEvent) => void): () => void {
    this.lifecycleListeners.push(listener);
    return () => {
      this.lifecycleListeners = this.lifecycleListeners.filter((l) => l !== listener);
    };
  }

  onUiRequest(listener: (action: 'openFolderPicker' | 'openReconnectDialog') => void): () => void {
    this.uiListeners.push(listener);
    return () => {
      this.uiListeners = this.uiListeners.filter((l) => l !== listener);
    };
  }

  onConnectRequest(listener: (request: RemoteConnectWorkspaceRequest) => void): () => void {
    this.connectListeners.push(listener);
    return () => {
      this.connectListeners = this.connectListeners.filter((l) => l !== listener);
    };
  }

  requestConnect(request: RemoteConnectWorkspaceRequest): void {
    if (this.connectListeners.length > 0) {
      for (const listener of this.connectListeners) {
        listener(request);
      }
      return;
    }
    void this.connect(request).catch(() => {});
  }

  openSshHostPicker(host: SshHostItem): void {
    this.openFolderPicker(
      {
        kind: 'ssh',
        hostAlias: host.alias,
        hostName: host.hostName || null,
        user: host.user || null,
        port: host.port || null,
        identityFile: host.identityFile ?? null,
        proxyJump: host.proxyJump ?? null,
        forwardAgent: host.authMethod === 'ssh-agent',
      },
      host.remoteWorkspacePath || '/',
    );
  }

  connectStartedDevContainer(
    item: DevContainerItem,
    containerId: string,
    localWorkspaceRoot: string | null,
  ): void {
    this.requestConnect({
      target: {
        kind: 'devContainer',
        name: item.name,
        containerId,
        configPath: item.configPath || null,
        localWorkspaceRoot:
          localWorkspaceRoot && localWorkspaceRoot !== '.' ? localWorkspaceRoot : null,
      },
      remotePath: item.workspaceFolder || '/workspace',
      autoBootstrap: true,
      allowVersionUpgrade: true,
      autoForwardPorts: true,
    });
  }

  async initialize(): Promise<void> {
    if (this.initialized || !this.backend) {
      return;
    }
    this.initialized = true;

    try {
      await this.backend.subscribeRemoteEvents?.((ev) => this.handleLifecycleEvent(ev));
    } catch {
      // Non-fatal in browser/test runtimes without event channel.
    }

    await Promise.all([
      this.refreshStatus(),
      this.refreshRecentProjects(),
      this.refreshWslDistros(),
      this.refreshForwardedPorts(),
    ]);
  }

  openFolderPicker(
    initialTarget: RemoteTargetSpecItem | null = null,
    initialPath: string | null = null,
  ): void {
    this.lastError.set(null);
    this.folderPickerInitialTarget.set(initialTarget);
    this.folderPickerInitialPath.set(initialPath);
    this.folderPickerOpen.set(true);
    for (const listener of this.uiListeners) {
      listener('openFolderPicker');
    }
    void this.refreshRecentProjects();
    void this.refreshWslDistros();
  }

  closeFolderPicker(): void {
    this.folderPickerOpen.set(false);
  }

  openReconnectDialog(): void {
    this.reconnectDialogOpen.set(true);
    for (const listener of this.uiListeners) {
      listener('openReconnectDialog');
    }
  }

  closeReconnectDialog(): void {
    this.reconnectDialogOpen.set(false);
  }

  async refreshStatus(): Promise<RemoteConnectionStatus> {
    if (!this.backend?.getRemoteConnectionStatus) {
      return this.status();
    }
    try {
      const next = await this.backend.getRemoteConnectionStatus();
      this.status.set(next);
      return next;
    } catch {
      return this.status();
    }
  }

  async refreshRecentProjects(): Promise<readonly RemoteRecentProjectItem[]> {
    if (!this.backend?.listRecentRemoteProjects) {
      return this.recentProjects();
    }
    try {
      const items = await this.backend.listRecentRemoteProjects();
      this.recentProjects.set(items);
      return items;
    } catch {
      return this.recentProjects();
    }
  }

  async removeRecentProject(projectId: string): Promise<void> {
    if (!this.backend?.removeRecentRemoteProject) {
      this.recentProjects.update((list) => list.filter((p) => p.id !== projectId));
      return;
    }
    const items = await this.backend.removeRecentRemoteProject(projectId);
    this.recentProjects.set(items);
  }

  async refreshWslDistros(): Promise<readonly WslDistroItem[]> {
    if (!this.backend?.listWslDistros) {
      return this.wslDistros();
    }
    try {
      const distros = await this.backend.listWslDistros();
      this.wslDistros.set(distros);
      return distros;
    } catch {
      return this.wslDistros();
    }
  }

  async refreshForwardedPorts(): Promise<readonly RemoteForwardedPortItem[]> {
    if (!this.backend?.listRemoteForwardedPorts) {
      return this.forwardedPorts();
    }
    try {
      const ports = await this.backend.listRemoteForwardedPorts();
      this.forwardedPorts.set(ports);
      return ports;
    } catch {
      return this.forwardedPorts();
    }
  }

  async browseHostDirs(
    target: RemoteTargetSpecItem,
    path?: string,
  ): Promise<readonly RemoteDirItem[]> {
    if (!this.backend?.browseRemoteHostDirs) {
      throw new Error('Remote directory browsing requires the Dev Commander desktop runtime.');
    }
    return this.backend.browseRemoteHostDirs(target, path);
  }

  async bootstrapServer(
    target: RemoteTargetSpecItem,
    remotePath: string,
    forceUpgrade = false,
  ): Promise<RemoteBootstrapReportItem> {
    if (!this.backend?.bootstrapRemoteServer) {
      throw new Error('Remote server bootstrap requires the Dev Commander desktop runtime.');
    }
    this.lastError.set(null);
    return this.backend.bootstrapRemoteServer(target, remotePath, forceUpgrade);
  }

  async connect(request: RemoteConnectWorkspaceRequest): Promise<RemoteConnectionStatus> {
    if (!this.backend?.connectRemoteWorkspace) {
      throw new Error(
        'Connecting to remote workspaces requires the Dev Commander desktop runtime.',
      );
    }
    this.connecting.set(true);
    this.lastError.set(null);
    this.bootstrapStage.set('connecting');
    this.bootstrapMessage.set(`Connecting to ${request.remotePath}...`);
    try {
      const next = await this.backend.connectRemoteWorkspace(request);
      this.status.set(next);
      this.folderPickerOpen.set(false);
      this.reconnectDialogOpen.set(false);
      this.disconnectReason.set(null);
      this.disconnectedDirtyPaths.set([]);
      await Promise.all([this.refreshRecentProjects(), this.refreshForwardedPorts()]);
      return next;
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      this.lastError.set(message);
      throw err;
    } finally {
      this.connecting.set(false);
      this.bootstrapStage.set(null);
      this.bootstrapMessage.set(null);
    }
  }

  async reconnect(): Promise<RemoteReconnectResultItem> {
    if (!this.backend?.reconnectRemoteWorkspace) {
      throw new Error('Remote reconnect requires the Dev Commander desktop runtime.');
    }
    this.reconnecting.set(true);
    this.lastError.set(null);
    try {
      const res = await this.backend.reconnectRemoteWorkspace();
      this.status.set(res.status);
      this.reconnectDialogOpen.set(false);
      this.disconnectReason.set(null);
      this.disconnectedDirtyPaths.set([]);
      this.lastReconnectSummary.set(
        res.restoredBuffers > 0
          ? `Reconnected to ${res.status.label} (${res.restoredBuffers} unsaved buffer(s) preserved).`
          : `Reconnected to ${res.status.label}.`,
      );
      await this.refreshForwardedPorts();
      return res;
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      this.lastError.set(message);
      throw err;
    } finally {
      this.reconnecting.set(false);
    }
  }

  async disconnect(): Promise<RemoteConnectionStatus> {
    if (!this.backend?.disconnectRemoteWorkspace) {
      this.status.set(LOCAL_REMOTE_CONNECTION_STATUS);
      this.reconnectDialogOpen.set(false);
      return LOCAL_REMOTE_CONNECTION_STATUS;
    }
    const next = await this.backend.disconnectRemoteWorkspace();
    this.status.set(next);
    this.forwardedPorts.set([]);
    this.reconnectDialogOpen.set(false);
    this.disconnectReason.set(null);
    this.disconnectedDirtyPaths.set([]);
    this.lastError.set(null);
    for (const listener of this.lifecycleListeners) {
      listener({ kind: 'stateChanged', status: next });
    }
    return next;
  }

  async forwardPort(
    remotePort: number,
    localPort?: number | null,
    processName?: string | null,
  ): Promise<RemoteForwardedPortItem> {
    if (!this.backend?.forwardRemotePort) {
      throw new Error('Remote port forwarding requires the Dev Commander desktop runtime.');
    }
    const info = await this.backend.forwardRemotePort(remotePort, localPort, processName);
    await this.refreshForwardedPorts();
    return info;
  }

  async stopForwardedPort(remotePort: number): Promise<boolean> {
    if (!this.backend?.stopRemoteForwardedPort) {
      return false;
    }
    const ok = await this.backend.stopRemoteForwardedPort(remotePort);
    await this.refreshForwardedPorts();
    return ok;
  }

  private handleLifecycleEvent(event: RemoteWorkspaceLifecycleEvent): void {
    switch (event.kind) {
      case 'stateChanged':
        this.status.set(event.status);
        if (event.status.phase === 'connected' || event.status.phase === 'local') {
          this.reconnectDialogOpen.set(false);
        }
        break;
      case 'bootstrapProgress':
        this.bootstrapStage.set(event.stage);
        this.bootstrapMessage.set(event.message);
        break;
      case 'disconnected':
        this.disconnectReason.set(event.reason);
        this.disconnectedDirtyPaths.set(event.dirtyPaths);
        this.status.update((cur) => ({
          ...cur,
          phase: 'disconnected',
          lastError: event.reason,
          protectedDirtyBuffers: event.protectedDirtyBuffers,
        }));
        this.reconnectDialogOpen.set(true);
        break;
      case 'reconnected':
        this.status.set(event.status);
        this.reconnectDialogOpen.set(false);
        this.disconnectReason.set(null);
        this.disconnectedDirtyPaths.set([]);
        this.lastReconnectSummary.set(
          event.restoredBuffers > 0
            ? `Reconnected to ${event.status.label} (${event.restoredBuffers} unsaved buffer(s) preserved).`
            : `Reconnected to ${event.status.label}.`,
        );
        break;
      case 'portsUpdated':
        this.forwardedPorts.set(event.ports);
        this.status.update((cur) => ({ ...cur, forwardedPortsCount: event.ports.length }));
        break;
    }
    for (const listener of this.lifecycleListeners) {
      listener(event);
    }
  }
}
