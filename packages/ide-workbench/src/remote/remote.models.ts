import { InjectionToken } from '@angular/core';
import {
  RemoteBootstrapReportItem,
  RemoteConnectWorkspaceRequest,
  RemoteConnectionStatus,
  RemoteDirItem,
  RemoteForwardedPortItem,
  RemoteRecentProjectItem,
  RemoteReconnectResultItem,
  RemoteTargetSpecItem,
  RemoteWorkspaceLifecycleEvent,
  WslDistroItem,
} from './remote-session.models';

export * from './remote-session.models';
export type WorkspaceTransportMode = 'Local' | 'SshRemote' | 'DevContainer';

export type RemotePanelTab = 'sshSftp' | 'devContainers' | 'kubernetes';

export type K8sSubViewTab = 'workloads' | 'secrets' | 'helm';

export type DevContainerTemplateKind = 'node-ts' | 'rust' | 'fullstack';

export interface SshHostItem {
  readonly id: string;
  readonly alias: string;
  readonly hostName: string;
  readonly user: string;
  readonly port: number;
  readonly identityFile: string;
  readonly proxyJump: string | null;
  readonly authMethod: 'ssh-agent' | 'key-file' | 'interactive';
  readonly remoteWorkspacePath: string;
  readonly status: 'connected' | 'disconnected';
}

export interface SshTunnelItem {
  readonly id: string;
  readonly hostAlias: string;
  readonly kind: 'local' | 'remote' | 'dynamic';
  readonly localPort: number;
  readonly remoteTarget: string;
  readonly active: boolean;
}

export interface SftpRemoteEntry {
  readonly path: string;
  readonly name: string;
  readonly kind: 'dir' | 'file';
  readonly sizeBytes: number;
  readonly permissions: string;
  readonly modifiedAt: string;
  readonly localMirrorPath: string;
}

export interface DevContainerItem {
  readonly id: string;
  readonly name: string;
  readonly configPath: string;
  readonly sourceKind: 'image' | 'dockerfile' | 'compose';
  readonly imageOrService: string;
  readonly workspaceFolder: string;
  readonly forwardPorts: readonly number[];
  readonly postCreateCommand: string | null;
  readonly status: 'stopped' | 'running' | 'attached';
  readonly dockerComposeFiles?: readonly string[];
  readonly serviceName?: string | null;
  readonly configDir?: string | null;
}

export interface KubeContextOption {
  readonly name: string;
  readonly cluster: string;
  readonly user: string;
  readonly defaultNamespace: string;
  readonly namespaces: readonly string[];
  readonly isProduction: boolean;
  readonly serverUrl: string;
}

export type K8sWorkloadKind = 'Pod' | 'Deployment' | 'StatefulSet' | 'Service' | 'Ingress';

export interface K8sWorkloadRow {
  readonly id: string;
  readonly name: string;
  readonly kind: K8sWorkloadKind;
  readonly namespace: string;
  readonly status: 'Running' | 'Pending' | 'CrashLoopBackOff' | 'Active' | 'Degraded';
  readonly ready: string;
  readonly restarts: number;
  readonly cpu: string;
  readonly memory: string;
  readonly age: string;
  readonly node: string;
  readonly replicas: number;
  readonly containers: readonly string[];
  readonly ports: readonly number[];
}

export interface K8sSecretRow {
  readonly id: string;
  readonly name: string;
  readonly namespace: string;
  readonly secretType: string;
  readonly key: string;
  readonly maskedValue: string;
  readonly decodedPreview: string;
  readonly revealed: boolean;
  readonly age: string;
}

export interface HelmReleaseRow {
  readonly name: string;
  readonly namespace: string;
  readonly chart: string;
  readonly chartVersion: string;
  readonly appVersion: string;
  readonly revision: number;
  readonly status: 'deployed' | 'pending-upgrade' | 'failed';
  readonly updatedAt: string;
}

export interface K8sPortForwardEntry {
  readonly id: string;
  readonly context: string;
  readonly namespace: string;
  readonly resourceName: string;
  readonly localPort: number;
  readonly targetPort: number;
  readonly active: boolean;
}

export interface RemoteSshTerminalRequest {
  readonly hostAlias: string;
  readonly user: string;
  readonly hostName: string;
  readonly port: number;
  readonly command: string;
}

export interface K8sPodShellRequest {
  readonly context: string;
  readonly namespace: string;
  readonly podName: string;
  readonly container: string;
  readonly command: string;
}

export interface K8sYamlDiffRequest {
  readonly title: string;
  readonly context: string;
  readonly namespace: string;
  readonly resourceName: string;
  readonly liveYaml: string;
  readonly proposedYaml: string;
}

export interface RemoteFileCompareRequest {
  readonly hostAlias: string;
  readonly remotePath: string;
  readonly localPath: string;
  readonly remoteContent: string;
  readonly localContent: string;
}

export interface RemoteK8sBackendApi {
  listSshHosts(): Promise<readonly SshHostItem[]>;
  listSftpDir(hostAlias: string, path: string): Promise<readonly SftpRemoteEntry[]>;
  buildSshCommand(host: SshHostItem, tunnels: readonly SshTunnelItem[]): Promise<readonly string[]>;
  startSshTunnel(host: SshHostItem, tunnel: SshTunnelItem): Promise<SshTunnelItem>;
  stopSshTunnel(tunnelId: string): Promise<boolean>;
  listSshTunnels(): Promise<readonly SshTunnelItem[]>;
  discoverDevContainers(workspaceRoot: string): Promise<readonly DevContainerItem[]>;
  startDevContainer(
    workspaceRoot: string,
    item: DevContainerItem,
    workspaceTrusted: boolean,
    onLog: (line: string) => void,
  ): Promise<{ readonly started: boolean; readonly containerId: string | null }>;
  generateDevContainerTemplate(kind: DevContainerTemplateKind): Promise<string>;
  loadKubeConfig(): Promise<{
    readonly currentContext: string | null;
    readonly contexts: readonly KubeContextOption[];
  }>;
  listNamespaces(context: string | null): Promise<readonly string[]>;
  listWorkloadsAndPods(
    context: string | null,
    namespace: string,
  ): Promise<readonly K8sWorkloadRow[]>;
  listSecretsMasked(context: string | null, namespace: string): Promise<readonly K8sSecretRow[]>;
  listHelmReleases(context: string | null, namespace: string): Promise<readonly HelmReleaseRow[]>;
  scaleWorkload(
    context: string | null,
    workload: K8sWorkloadRow,
    replicas: number,
    isProduction: boolean,
    confirmedProd: boolean,
  ): Promise<{
    readonly applied: boolean;
    readonly requiresProdConfirmation: boolean;
    readonly message: string;
  }>;
  restartWorkload(
    context: string | null,
    workload: K8sWorkloadRow,
    isProduction: boolean,
    confirmedProd: boolean,
  ): Promise<{
    readonly applied: boolean;
    readonly requiresProdConfirmation: boolean;
    readonly message: string;
  }>;
  buildPodExecCommand(context: string | null, workload: K8sWorkloadRow): Promise<readonly string[]>;
  startPodLogsStream(
    streamId: string,
    context: string | null,
    workload: K8sWorkloadRow,
    previous: boolean,
    onLine: (line: string) => void,
  ): Promise<string>;
  stopPodLogsStream(streamId: string): Promise<boolean>;
  startPortForward(entry: K8sPortForwardEntry): Promise<K8sPortForwardEntry>;
  stopPortForward(id: string): Promise<boolean>;
  dryRunYamlDiff(
    originalYaml: string,
    modifiedYaml: string,
  ): Promise<{
    readonly hasChanges: boolean;
    readonly addedLines: number;
    readonly removedLines: number;
    readonly unifiedDiff: string;
  }>;
  applyYaml(
    context: string | null,
    namespace: string,
    yaml: string,
    dryRun: boolean,
    isProduction: boolean,
    confirmedProd: boolean,
  ): Promise<{
    readonly applied: boolean;
    readonly requiresProdConfirmation: boolean;
    readonly message: string;
  }>;
  getResourceYaml?(
    context: string | null,
    namespace: string,
    kind: string,
    name: string,
  ): Promise<string>;
  // Prompt 026: Real Remote Workspaces (`dc-server` over SSH / Dev Container / WSL / stdio)
  getRemoteConnectionStatus?(): Promise<RemoteConnectionStatus>;
  subscribeRemoteEvents?(onEvent: (event: RemoteWorkspaceLifecycleEvent) => void): Promise<void>;
  listRecentRemoteProjects?(): Promise<readonly RemoteRecentProjectItem[]>;
  removeRecentRemoteProject?(projectId: string): Promise<readonly RemoteRecentProjectItem[]>;
  listWslDistros?(): Promise<readonly WslDistroItem[]>;
  bootstrapRemoteServer?(
    target: RemoteTargetSpecItem,
    remotePath: string,
    forceUpgrade?: boolean,
  ): Promise<RemoteBootstrapReportItem>;
  connectRemoteWorkspace?(request: RemoteConnectWorkspaceRequest): Promise<RemoteConnectionStatus>;
  disconnectRemoteWorkspace?(): Promise<RemoteConnectionStatus>;
  reconnectRemoteWorkspace?(): Promise<RemoteReconnectResultItem>;
  browseRemoteHostDirs?(
    target: RemoteTargetSpecItem,
    path?: string,
  ): Promise<readonly RemoteDirItem[]>;
  listRemoteForwardedPorts?(): Promise<readonly RemoteForwardedPortItem[]>;
  forwardRemotePort?(
    remotePort: number,
    localPort?: number | null,
    processName?: string | null,
  ): Promise<RemoteForwardedPortItem>;
  stopRemoteForwardedPort?(remotePort: number): Promise<boolean>;
}

export interface RemoteWorkspaceFileDelegate {
  readFile(path: string): Promise<string | null>;
  writeFile(path: string, content: string): Promise<void>;
}

export const REMOTE_K8S_BACKEND_API = new InjectionToken<RemoteK8sBackendApi | null>(
  'DC_REMOTE_K8S_BACKEND_API',
);
