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
