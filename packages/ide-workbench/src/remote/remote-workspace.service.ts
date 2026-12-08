import { Injectable, InjectionToken, computed, inject, signal } from '@angular/core';
import { DesktopRuntimeService } from '@dev-commander/ui-kit';
import {
  DevContainerItem,
  DevContainerTemplateKind,
  HelmReleaseRow,
  K8sPodShellRequest,
  K8sPortForwardEntry,
  K8sSecretRow,
  K8sSubViewTab,
  K8sWorkloadRow,
  K8sYamlDiffRequest,
  KubeContextOption,
  RemoteFileCompareRequest,
  RemotePanelTab,
  RemoteSshTerminalRequest,
  SftpRemoteEntry,
  SshHostItem,
  SshTunnelItem,
  WorkspaceTransportMode,
} from './remote.models';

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
}

export interface RemoteWorkspaceFileDelegate {
  readFile(path: string): Promise<string | null>;
  writeFile(path: string, content: string): Promise<void>;
}

export const REMOTE_K8S_BACKEND_API = new InjectionToken<RemoteK8sBackendApi | null>(
  'DC_REMOTE_K8S_BACKEND_API',
);

const INITIAL_SSH_HOSTS: readonly SshHostItem[] = [
  {
    id: 'ssh-staging-dev',
    alias: 'staging-dev',
    hostName: '10.42.18.21',
    user: 'dev',
    port: 22,
    identityFile: '~/.ssh/id_ed25519',
    proxyJump: 'bastion-eu',
    authMethod: 'ssh-agent',
    remoteWorkspacePath: '/srv/workspaces/dev-commander',
    status: 'connected',
  },
  {
    id: 'ssh-rust-builder',
    alias: 'rust-builder-arm64',
    hostName: '10.42.19.88',
    user: 'ci-runner',
    port: 2222,
    identityFile: '~/.ssh/id_ed25519_ci',
    proxyJump: null,
    authMethod: 'key-file',
    remoteWorkspacePath: '/opt/builds/dev-commander',
    status: 'disconnected',
  },
  {
    id: 'ssh-bastion-eu',
    alias: 'bastion-eu',
    hostName: 'bastion.eu.internal',
    user: 'ops',
    port: 22,
    identityFile: '~/.ssh/id_ed25519',
    proxyJump: null,
    authMethod: 'ssh-agent',
    remoteWorkspacePath: '/home/ops',
    status: 'disconnected',
  },
];

const INITIAL_SSH_TUNNELS: readonly SshTunnelItem[] = [
  {
    id: 'tun-pg',
    hostAlias: 'staging-dev',
    kind: 'local',
    localPort: 15432,
    remoteTarget: '127.0.0.1:5432',
    active: true,
  },
  {
    id: 'tun-vite',
    hostAlias: 'staging-dev',
    kind: 'remote',
    localPort: 1460,
    remoteTarget: '0.0.0.0:8080',
    active: false,
  },
  {
    id: 'tun-socks',
    hostAlias: 'bastion-eu',
    kind: 'dynamic',
    localPort: 1080,
    remoteTarget: 'SOCKS5',
    active: false,
  },
];

const INITIAL_SFTP_ENTRIES: readonly SftpRemoteEntry[] = [
  {
    path: '/srv/workspaces/dev-commander/Cargo.toml',
    name: 'Cargo.toml',
    kind: 'file',
    sizeBytes: 1842,
    permissions: '-rw-r--r--',
    modifiedAt: '2026-12-04 19:22',
    localMirrorPath: 'Cargo.toml',
  },
  {
    path: '/srv/workspaces/dev-commander/package.json',
    name: 'package.json',
    kind: 'file',
    sizeBytes: 2310,
    permissions: '-rw-r--r--',
    modifiedAt: '2026-12-04 20:15',
    localMirrorPath: 'package.json',
  },
  {
    path: '/srv/workspaces/dev-commander/crates',
    name: 'crates/',
    kind: 'dir',
    sizeBytes: 4096,
    permissions: 'drwxr-xr-x',
    modifiedAt: '2026-12-04 21:04',
    localMirrorPath: 'crates',
  },
  {
    path: '/srv/workspaces/dev-commander/deploy/k8s/api-deployment.yaml',
    name: 'api-deployment.yaml',
    kind: 'file',
    sizeBytes: 1296,
    permissions: '-rw-r--r--',
    modifiedAt: '2026-12-04 22:10',
    localMirrorPath: 'deploy/k8s/api-deployment.yaml',
  },
];

const INITIAL_DEV_CONTAINERS: readonly DevContainerItem[] = [
  {
    id: 'dc-rust-fullstack',
    name: 'dev-commander-rust-node',
    configPath: '.devcontainer/devcontainer.json',
    sourceKind: 'dockerfile',
    imageOrService: '.devcontainer/Dockerfile (Rust 1.86 + Node 24)',
    workspaceFolder: '/workspaces/dev-commander',
    forwardPorts: [1460, 5432, 9229],
    postCreateCommand: 'pnpm install && cargo fetch',
    status: 'stopped',
  },
  {
    id: 'dc-postgres-compose',
    name: 'dev-commander-compose-stack',
    configPath: '.devcontainer/compose/devcontainer.json',
    sourceKind: 'compose',
    imageOrService: 'docker-compose.yml (service: workspace)',
    workspaceFolder: '/workspaces/dev-commander',
    forwardPorts: [1460, 5432, 6379],
    postCreateCommand: 'pnpm install --frozen-lockfile',
    status: 'stopped',
  },
];

const INITIAL_KUBE_CONTEXTS: readonly KubeContextOption[] = [
  {
    name: 'kind-dev-local',
    cluster: 'kind-dev-local',
    user: 'kind-dev',
    defaultNamespace: 'dev-commander',
    namespaces: ['dev-commander', 'default', 'kube-system'],
    isProduction: false,
    serverUrl: 'https://127.0.0.1:6443',
  },
  {
    name: 'staging-eu-west',
    cluster: 'eks-staging-eu-west-1',
    user: 'arn:aws:eks:eu-west-1:staging-dev',
    defaultNamespace: 'staging',
    namespaces: ['staging', 'observability', 'default'],
    isProduction: false,
    serverUrl: 'https://staging.eks.internal:6443',
  },
  {
    name: 'prod-eu-central',
    cluster: 'eks-prod-eu-central-1',
    user: 'arn:aws:eks:eu-central-1:prod-ops',
    defaultNamespace: 'production',
    namespaces: ['production', 'ingress-nginx', 'monitoring'],
    isProduction: true,
    serverUrl: 'https://prod.eks.internal:6443',
  },
];

const INITIAL_WORKLOADS: readonly K8sWorkloadRow[] = [
  {
    id: 'wl-api-pod-1',
    name: 'dc-api-gateway-7b6f9d8c4-x9k2p',
    kind: 'Pod',
    namespace: 'dev-commander',
    status: 'Running',
    ready: '2/2',
    restarts: 0,
    cpu: '48m',
    memory: '124Mi',
    age: '3d',
    node: 'kind-worker-1',
    replicas: 2,
    containers: ['api-gateway', 'envoy-sidecar'],
    ports: [8080, 9090],
  },
  {
    id: 'wl-worker-pod-1',
    name: 'dc-index-worker-5c4d2a1b-m4q8r',
    kind: 'Pod',
    namespace: 'dev-commander',
    status: 'Running',
    ready: '1/1',
    restarts: 1,
    cpu: '112m',
    memory: '286Mi',
    age: '18h',
    node: 'kind-worker-2',
    replicas: 1,
    containers: ['index-worker'],
    ports: [7070],
  },
  {
    id: 'wl-api-deploy',
    name: 'dc-api-gateway',
    kind: 'Deployment',
    namespace: 'dev-commander',
    status: 'Running',
    ready: '2/2',
    restarts: 0,
    cpu: '96m',
    memory: '248Mi',
    age: '14d',
    node: 'cluster-wide',
    replicas: 2,
    containers: ['api-gateway'],
    ports: [8080],
  },
  {
    id: 'wl-api-svc',
    name: 'dc-api-gateway-svc',
    kind: 'Service',
    namespace: 'dev-commander',
    status: 'Active',
    ready: '2 endpoints',
    restarts: 0,
    cpu: '-',
    memory: '-',
    age: '14d',
    node: 'ClusterIP',
    replicas: 2,
    containers: ['api-gateway'],
    ports: [80, 8080],
  },
  {
    id: 'wl-prod-api',
    name: 'dc-api-gateway-prod-9a2f-p1',
    kind: 'Pod',
    namespace: 'production',
    status: 'Running',
    ready: '2/2',
    restarts: 0,
    cpu: '240m',
    memory: '512Mi',
    age: '21d',
    node: 'ip-10-0-14-82',
    replicas: 4,
    containers: ['api-gateway', 'otel-collector'],
    ports: [8080],
  },
  {
    id: 'wl-staging-api',
    name: 'dc-api-staging-6d8c-s1',
    kind: 'Deployment',
    namespace: 'staging',
    status: 'Degraded',
    ready: '1/2',
    restarts: 3,
    cpu: '64m',
    memory: '190Mi',
    age: '6h',
    node: 'staging-node-2',
    replicas: 2,
    containers: ['api-gateway'],
    ports: [8080],
  },
];

const INITIAL_SECRETS: readonly K8sSecretRow[] = [
  {
    id: 'sec-db-url',
    name: 'dc-postgres-credentials',
    namespace: 'dev-commander',
    secretType: 'Opaque',
    key: 'DATABASE_URL',
    maskedValue: '••••••••••••••••••••••••',
    decodedPreview: 'postgres://dev_user:***@postgres.dev-commander.svc:5432/dc_dev',
    revealed: false,
    age: '14d',
  },
  {
    id: 'sec-tls-crt',
    name: 'dc-ingress-tls',
    namespace: 'dev-commander',
    secretType: 'kubernetes.io/tls',
    key: 'tls.crt',
    maskedValue: '••••••••••••••••••••••••',
    decodedPreview: '-----BEGIN CERTIFICATE----- (CN=dev-commander.local, valid 365d)',
    revealed: false,
    age: '14d',
  },
  {
    id: 'sec-prod-jwt',
    name: 'prod-signing-keys',
    namespace: 'production',
    secretType: 'Opaque',
    key: 'JWT_SIGNING_KID',
    maskedValue: '••••••••••••••••••••••••',
    decodedPreview: 'kid-eu-central-2026-12-rotated',
    revealed: false,
    age: '21d',
  },
];

const INITIAL_HELM_RELEASES: readonly HelmReleaseRow[] = [
  {
    name: 'dc-platform',
    namespace: 'dev-commander',
    chart: 'dev-commander-stack',
    chartVersion: '1.12.0',
    appVersion: '0.1.0',
    revision: 7,
    status: 'deployed',
    updatedAt: '2026-12-03 18:40 UTC',
  },
  {
    name: 'postgres-ha',
    namespace: 'dev-commander',
    chart: 'bitnami/postgresql',
    chartVersion: '15.5.3',
    appVersion: '16.4',
    revision: 3,
    status: 'deployed',
    updatedAt: '2026-11-28 09:15 UTC',
  },
  {
    name: 'dc-prod-release',
    namespace: 'production',
    chart: 'dev-commander-stack',
    chartVersion: '1.11.4',
    appVersion: '0.1.0',
    revision: 19,
    status: 'deployed',
    updatedAt: '2026-12-01 06:00 UTC',
  },
];

@Injectable({ providedIn: 'root' })
export class RemoteWorkspaceService {
  private readonly backend = inject(REMOTE_K8S_BACKEND_API, { optional: true });
  private readonly runtime = inject(DesktopRuntimeService);
  private workspaceRootPath = '.';
  private activeLogStreamId: string | null = null;

  readonly isDesktopRuntime = computed<boolean>(
    () => this.runtime.isDesktopRuntime() || this.backend !== null,
  );
  private readonly useDemoData = !this.runtime.isDesktopRuntime() && this.backend === null;

  readonly activeTab = signal<RemotePanelTab>('sshSftp');
  readonly transportMode = signal<WorkspaceTransportMode>('Local');
  readonly activeRemoteTarget = signal<string | null>(null);
  readonly workspaceTrusted = signal<boolean>(!this.isDesktopRuntime());

  readonly sshHosts = signal<readonly SshHostItem[]>(this.useDemoData ? INITIAL_SSH_HOSTS : []);
  readonly selectedHostId = signal<string | null>(
    this.useDemoData ? (INITIAL_SSH_HOSTS[0]?.id ?? null) : null,
  );
  readonly sshTunnels = signal<readonly SshTunnelItem[]>(
    this.useDemoData ? INITIAL_SSH_TUNNELS : [],
  );

  readonly sftpCurrentPath = signal<string>(
    this.useDemoData ? '/srv/workspaces/dev-commander' : '/',
  );
  readonly sftpEntries = signal<readonly SftpRemoteEntry[]>(
    this.useDemoData ? INITIAL_SFTP_ENTRIES : [],
  );
  readonly selectedSftpPath = signal<string | null>(
    this.useDemoData ? (INITIAL_SFTP_ENTRIES[0]?.path ?? null) : null,
  );

  readonly devContainers = signal<readonly DevContainerItem[]>(
    this.useDemoData ? INITIAL_DEV_CONTAINERS : [],
  );
  readonly selectedDevContainerId = signal<string | null>(
    this.useDemoData ? (INITIAL_DEV_CONTAINERS[0]?.id ?? null) : null,
  );

  readonly kubeContexts = signal<readonly KubeContextOption[]>(
    this.useDemoData ? INITIAL_KUBE_CONTEXTS : [],
  );
  readonly activeContextName = signal<string>(
    this.useDemoData ? (INITIAL_KUBE_CONTEXTS[0]?.name ?? 'kind-dev-local') : '',
  );
  readonly activeNamespace = signal<string>(
    this.useDemoData ? (INITIAL_KUBE_CONTEXTS[0]?.defaultNamespace ?? 'dev-commander') : 'default',
  );
  readonly k8sSubTab = signal<K8sSubViewTab>('workloads');
  readonly k8sFilterQuery = signal<string>('');

  readonly workloads = signal<readonly K8sWorkloadRow[]>(this.useDemoData ? INITIAL_WORKLOADS : []);
  readonly selectedWorkloadId = signal<string | null>(
    this.useDemoData ? (INITIAL_WORKLOADS[0]?.id ?? null) : null,
  );
  readonly secrets = signal<readonly K8sSecretRow[]>(this.useDemoData ? INITIAL_SECRETS : []);
  readonly selectedSecretId = signal<string | null>(
    this.useDemoData ? (INITIAL_SECRETS[0]?.id ?? null) : null,
  );
  readonly helmReleases = signal<readonly HelmReleaseRow[]>(
    this.useDemoData ? INITIAL_HELM_RELEASES : [],
  );
  readonly selectedHelmName = signal<string | null>(
    this.useDemoData ? (INITIAL_HELM_RELEASES[0]?.name ?? null) : null,
  );

  readonly podLogsOpen = signal<boolean>(false);
  readonly podLogsTarget = signal<string | null>(null);
  readonly podLogsContainer = signal<string>(this.useDemoData ? 'api-gateway' : 'main');
  readonly podLogsPrevious = signal<boolean>(false);
  readonly podLogsLines = signal<readonly string[]>([]);
  readonly portForwards = signal<readonly K8sPortForwardEntry[]>([]);

  readonly statusMessage = signal<string | null>(null);
  readonly securityWarning = signal<string | null>(null);

  private templateSeq = 1;
  private forwardSeq = 1;
  private workspaceFileDelegate: RemoteWorkspaceFileDelegate | null = null;

  setWorkspaceFileDelegate(delegate: RemoteWorkspaceFileDelegate | null): void {
    this.workspaceFileDelegate = delegate;
  }

  resetWorkspace(): void {
    this.workspaceRootPath = '';
    if (this.backend) {
      this.devContainers.set([]);
      this.selectedDevContainerId.set(null);
    }
  }

  async hydrateWorkspace(workspaceRoot: string | null): Promise<void> {
    const nextRoot = workspaceRoot?.trim() || '';
    const changed = nextRoot !== this.workspaceRootPath;
    this.workspaceRootPath = nextRoot || '.';
    if (!this.backend) {
      return;
    }
    if (changed) {
      this.devContainers.set([]);
      this.selectedDevContainerId.set(null);
    }

    const [hostsRes, tunnelsRes, dcRes, kubeRes] = await Promise.allSettled([
      this.backend.listSshHosts(),
      this.backend.listSshTunnels(),
      nextRoot ? this.backend.discoverDevContainers(nextRoot) : Promise.resolve([]),
      this.backend.loadKubeConfig(),
    ]);

    if (hostsRes.status === 'fulfilled') {
      this.sshHosts.set(hostsRes.value);
      if (!this.selectedHostId() && hostsRes.value.length > 0) {
        this.selectedHostId.set(hostsRes.value[0].id);
      }
    }
    if (tunnelsRes.status === 'fulfilled') {
      this.sshTunnels.set(tunnelsRes.value);
    }
    if (dcRes.status === 'fulfilled') {
      this.devContainers.set(dcRes.value);
      this.selectedDevContainerId.set(dcRes.value[0]?.id ?? null);
    }
    if (kubeRes.status === 'fulfilled') {
      const { currentContext, contexts } = kubeRes.value;
      this.kubeContexts.set(contexts);
      const chosen = contexts.find((c) => c.name === currentContext) ?? contexts[0] ?? null;
      if (chosen) {
        this.activeContextName.set(chosen.name);
        this.activeNamespace.set(chosen.defaultNamespace);
        await this.refreshKubernetesResources(chosen.name, chosen.defaultNamespace);
      } else {
        this.statusMessage.set('No kubeconfig contexts found (~/.kube/config).');
      }
    }
  }

  async refreshKubernetesResources(contextName?: string, namespace?: string): Promise<void> {
    if (!this.backend) {
      return;
    }
    const ctx = (contextName ?? this.activeContextName()).trim() || null;
    const ns = (namespace ?? this.activeNamespace()).trim() || 'default';
    const [nsRes, wlRes, secRes, helmRes] = await Promise.allSettled([
      this.backend.listNamespaces(ctx),
      this.backend.listWorkloadsAndPods(ctx, ns),
      this.backend.listSecretsMasked(ctx, ns),
      this.backend.listHelmReleases(ctx, ns),
    ]);

    if (nsRes.status === 'fulfilled' && nsRes.value.length > 0 && ctx) {
      this.kubeContexts.update((list) =>
        list.map((c) => (c.name === ctx ? { ...c, namespaces: nsRes.value } : c)),
      );
    }
    if (wlRes.status === 'fulfilled') {
      this.workloads.set(wlRes.value);
      this.statusMessage.set(
        `Loaded ${wlRes.value.length} Kubernetes resource(s) in ${ctx ?? 'default'}/${ns}.`,
      );
    } else {
      this.workloads.set([]);
      const msg = wlRes.reason instanceof Error ? wlRes.reason.message : String(wlRes.reason);
      this.statusMessage.set(`Kubernetes cluster unavailable: ${msg}`);
    }
    if (secRes.status === 'fulfilled') {
      this.secrets.set(secRes.value);
    } else {
      this.secrets.set([]);
    }
    if (helmRes.status === 'fulfilled') {
      this.helmReleases.set(helmRes.value);
    } else {
      this.helmReleases.set([]);
    }
  }

  async refreshSftpDir(hostAlias?: string, remotePath?: string): Promise<void> {
    if (!this.backend) {
      return;
    }
    const alias = hostAlias ?? this.selectedHost()?.alias;
    const path = remotePath ?? this.sftpCurrentPath();
    if (!alias) {
      return;
    }
    try {
      const entries = await this.backend.listSftpDir(alias, path);
      this.sftpEntries.set(entries);
      this.statusMessage.set(`Listed ${entries.length} SFTP entry/entries on ${alias}:${path}.`);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.sftpEntries.set([]);
      this.statusMessage.set(`SFTP error (${alias}:${path}): ${msg}`);
    }
  }

  readonly activeTransportLabel = computed<string>(() => {
    const mode = this.transportMode();
    const target = this.activeRemoteTarget();
    if (mode === 'SshRemote' && target) {
      return `SSH: ${target}`;
    }
    if (mode === 'DevContainer' && target) {
      return `Container: ${target}`;
    }
    return 'Local';
  });

  readonly selectedHost = computed<SshHostItem | null>(() => {
    const id = this.selectedHostId();
    return this.sshHosts().find((h) => h.id === id) ?? this.sshHosts()[0] ?? null;
  });

  readonly selectedSftpEntry = computed<SftpRemoteEntry | null>(() => {
    const path = this.selectedSftpPath();
    return this.sftpEntries().find((e) => e.path === path) ?? this.sftpEntries()[0] ?? null;
  });

  readonly selectedDevContainer = computed<DevContainerItem | null>(() => {
    const id = this.selectedDevContainerId();
    return this.devContainers().find((c) => c.id === id) ?? this.devContainers()[0] ?? null;
  });

  readonly activeContext = computed<KubeContextOption | null>(() => {
    const name = this.activeContextName();
    return this.kubeContexts().find((ctx) => ctx.name === name) ?? this.kubeContexts()[0] ?? null;
  });

  readonly isProductionContext = computed<boolean>(
    () => this.activeContext()?.isProduction === true,
  );

  readonly availableNamespaces = computed<readonly string[]>(
    () => this.activeContext()?.namespaces ?? ['default'],
  );

  readonly filteredWorkloads = computed<readonly K8sWorkloadRow[]>(() => {
    const ns = this.activeNamespace();
    const q = this.k8sFilterQuery().trim().toLowerCase();
    return this.workloads().filter((w) => {
      if (w.namespace !== ns) {
        return false;
      }
      if (!q) {
        return true;
      }
      return (
        w.name.toLowerCase().includes(q) ||
        w.kind.toLowerCase().includes(q) ||
        w.status.toLowerCase().includes(q)
      );
    });
  });

  readonly filteredSecrets = computed<readonly K8sSecretRow[]>(() => {
    const ns = this.activeNamespace();
    const q = this.k8sFilterQuery().trim().toLowerCase();
    return this.secrets().filter((s) => {
      if (s.namespace !== ns) {
        return false;
      }
      if (!q) {
        return true;
      }
      return s.name.toLowerCase().includes(q) || s.key.toLowerCase().includes(q);
    });
  });

  readonly filteredHelmReleases = computed<readonly HelmReleaseRow[]>(() => {
    const ns = this.activeNamespace();
    const q = this.k8sFilterQuery().trim().toLowerCase();
    return this.helmReleases().filter((r) => {
      if (r.namespace !== ns) {
        return false;
      }
      if (!q) {
        return true;
      }
      return r.name.toLowerCase().includes(q) || r.chart.toLowerCase().includes(q);
    });
  });

  readonly selectedWorkload = computed<K8sWorkloadRow | null>(() => {
    const id = this.selectedWorkloadId();
    const list = this.filteredWorkloads();
    return list.find((w) => w.id === id) ?? list[0] ?? null;
  });

  readonly selectedSecret = computed<K8sSecretRow | null>(() => {
    const id = this.selectedSecretId();
    const list = this.filteredSecrets();
    return list.find((s) => s.id === id) ?? list[0] ?? null;
  });

  setActiveTab(tab: RemotePanelTab): void {
    this.activeTab.set(tab);
  }

  setWorkspaceTrusted(trusted: boolean): void {
    this.workspaceTrusted.set(trusted);
    this.securityWarning.set(
      trusted ? null : 'Restricted Mode: Dev Container postCreateCommand execution is blocked.',
    );
  }

  selectHost(id: string | null): void {
    this.selectedHostId.set(id);
  }

  connectSshHost(id: string): void {
    const target = this.sshHosts().find((h) => h.id === id);
    if (!target) {
      return;
    }
    this.sshHosts.update((list) =>
      list.map((h) => (h.id === id ? { ...h, status: 'connected' } : h)),
    );
    this.transportMode.set('SshRemote');
    this.activeRemoteTarget.set(target.alias);
    this.sftpCurrentPath.set(target.remoteWorkspacePath);
    this.statusMessage.set(
      `Connected to SSH host ${target.alias} (${target.user}@${target.hostName}:${target.port}) via ${target.authMethod}.`,
    );
    if (this.backend) {
      void this.refreshSftpDir(target.alias, target.remoteWorkspacePath);
    }
  }

  disconnectSshHost(id: string): void {
    const target = this.sshHosts().find((h) => h.id === id);
    if (!target) {
      return;
    }
    this.sshHosts.update((list) =>
      list.map((h) => (h.id === id ? { ...h, status: 'disconnected' } : h)),
    );
    if (this.transportMode() === 'SshRemote' && this.activeRemoteTarget() === target.alias) {
      this.transportMode.set('Local');
      this.activeRemoteTarget.set(null);
    }
    this.statusMessage.set(`Disconnected SSH session ${target.alias}.`);
  }

  buildSshTerminalRequest(host: SshHostItem): RemoteSshTerminalRequest {
    const jumpArg = host.proxyJump ? `-J ${host.proxyJump} ` : '';
    const portArg = host.port !== 22 ? `-p ${host.port} ` : '';
    return {
      hostAlias: host.alias,
      user: host.user,
      hostName: host.hostName,
      port: host.port,
      command: `ssh ${jumpArg}${portArg}-- ${host.alias}`,
    };
  }

  toggleTunnel(tunnelId: string): void {
    const existing = this.sshTunnels().find((t) => t.id === tunnelId);
    if (!existing) {
      return;
    }
    const nextActive = !existing.active;
    this.sshTunnels.update((list) =>
      list.map((t) => (t.id === tunnelId ? { ...t, active: nextActive } : t)),
    );
    this.statusMessage.set(
      nextActive
        ? `Started SSH ${existing.kind} tunnel localhost:${existing.localPort} -> ${existing.remoteTarget}.`
        : `Stopped SSH tunnel localhost:${existing.localPort}.`,
    );
    if (this.backend) {
      const host = this.sshHosts().find((h) => h.alias === existing.hostAlias);
      if (nextActive && host) {
        void this.backend.startSshTunnel(host, { ...existing, active: true }).catch((err) => {
          const msg = err instanceof Error ? err.message : String(err);
          this.sshTunnels.update((list) =>
            list.map((t) => (t.id === tunnelId ? { ...t, active: false } : t)),
          );
          this.statusMessage.set(`Failed to start SSH tunnel: ${msg}`);
        });
      } else if (!nextActive) {
        void this.backend.stopSshTunnel(tunnelId).catch(() => {});
      }
    }
  }

  selectSftpEntry(path: string | null): void {
    this.selectedSftpPath.set(path);
  }

  async enterSftpDirectory(entry?: SftpRemoteEntry | null): Promise<void> {
    const target = entry ?? this.selectedSftpEntry();
    if (!target || target.kind !== 'dir') {
      return;
    }
    const nextPath = target.path.replace(/\/+$/, '') || '/';
    this.sftpCurrentPath.set(nextPath);
    this.selectedSftpPath.set(null);
    if (this.backend) {
      await this.refreshSftpDir(this.selectedHost()?.alias, nextPath);
      return;
    }
    const baseName = nextPath.split('/').filter(Boolean).pop() ?? 'dir';
    this.sftpEntries.set([
      {
        path: `${nextPath}/README.md`,
        name: 'README.md',
        kind: 'file',
        sizeBytes: 512,
        permissions: '-rw-r--r--',
        modifiedAt: '2026-12-06 00:00',
        localMirrorPath: `${baseName}/README.md`,
      },
    ]);
    this.statusMessage.set(`Opened SFTP directory ${nextPath}.`);
  }

  async navigateSftpParent(): Promise<void> {
    const current = this.sftpCurrentPath().replace(/\/+$/, '');
    if (!current || current === '/') {
      return;
    }
    const slashIdx = current.lastIndexOf('/');
    const parent = slashIdx <= 0 ? '/' : current.slice(0, slashIdx);
    this.sftpCurrentPath.set(parent);
    this.selectedSftpPath.set(null);
    if (this.backend) {
      await this.refreshSftpDir(this.selectedHost()?.alias, parent);
      return;
    }
    if (parent === '/srv/workspaces/dev-commander') {
      this.sftpEntries.set(INITIAL_SFTP_ENTRIES);
    } else {
      const childName = current.split('/').filter(Boolean).pop() ?? 'workspace';
      this.sftpEntries.set([
        {
          path: current,
          name: `${childName}/`,
          kind: 'dir',
          sizeBytes: 0,
          permissions: 'drwxr-xr-x',
          modifiedAt: '2026-12-06 00:00',
          localMirrorPath: childName,
        },
      ]);
    }
    this.statusMessage.set(`Navigated SFTP directory to ${parent}.`);
  }

  buildCompareRemoteFileRequest(entry: SftpRemoteEntry): RemoteFileCompareRequest {
    const hostAlias = this.selectedHost()?.alias ?? 'remote';
    if (this.backend) {
      return {
        hostAlias,
        remotePath: entry.path,
        localPath: entry.localMirrorPath,
        remoteContent: `# Remote file: ${hostAlias}:${entry.path}\n# Size: ${entry.sizeBytes} bytes (${entry.permissions})\n`,
        localContent: '',
      };
    }
    return {
      hostAlias,
      remotePath: entry.path,
      localPath: entry.localMirrorPath,
      remoteContent: `# Remote (${hostAlias}:${entry.path})\n# Permissions: ${entry.permissions}\n`,
      localContent: `# Local (${entry.localMirrorPath})\n`,
    };
  }

  async buildCompareRemoteFileRequestAsync(
    entry: SftpRemoteEntry,
  ): Promise<RemoteFileCompareRequest> {
    const base = this.buildCompareRemoteFileRequest(entry);
    let localContent = base.localContent;
    if (this.workspaceFileDelegate && entry.localMirrorPath) {
      const fullLocalPath =
        /^(?:[a-zA-Z]:[\\/]|\/)/.test(entry.localMirrorPath) || !this.workspaceRootPath
          ? entry.localMirrorPath
          : `${this.workspaceRootPath.replace(/[\\/]+$/, '')}/${entry.localMirrorPath.replace(/^[\\/]+/, '')}`;
      try {
        const read = await this.workspaceFileDelegate.readFile(fullLocalPath);
        if (read !== null) {
          localContent = read;
        }
      } catch {
        // Keep base local content when local mirror does not exist yet.
      }
    }
    return {
      ...base,
      localContent,
    };
  }

  selectDevContainer(id: string | null): void {
    this.selectedDevContainerId.set(id);
  }

  reopenInContainer(id: string): {
    readonly ok: boolean;
    readonly blockedByTrust: boolean;
    readonly message: string;
  } {
    const item = this.devContainers().find((c) => c.id === id);
    if (!item) {
      return { ok: false, blockedByTrust: false, message: 'Dev Container config not found.' };
    }
    if (item.postCreateCommand && !this.workspaceTrusted()) {
      const msg = `Blocked reopening "${item.name}": Workspace Trust required before running postCreateCommand ("${item.postCreateCommand}").`;
      this.securityWarning.set(msg);
      this.statusMessage.set(msg);
      return { ok: false, blockedByTrust: true, message: msg };
    }

    this.devContainers.update((list) =>
      list.map((c) => ({
        ...c,
        status: c.id === id ? 'attached' : c.status === 'attached' ? 'running' : c.status,
      })),
    );
    this.transportMode.set('DevContainer');
    this.activeRemoteTarget.set(item.name);
    this.securityWarning.set(null);
    const msg = `Attached workspace to Dev Container "${item.name}" (ports: ${item.forwardPorts.join(', ')}).`;
    this.statusMessage.set(msg);
    if (this.backend) {
      void this.backend
        .startDevContainer(this.workspaceRootPath, item, this.workspaceTrusted(), (line) => {
          this.statusMessage.set(`[DevContainer] ${line}`);
        })
        .catch((err) => {
          const errMsg = err instanceof Error ? err.message : String(err);
          this.securityWarning.set(errMsg);
          this.statusMessage.set(`Dev Container start failed: ${errMsg}`);
          this.detachContainer();
        });
    }
    return { ok: true, blockedByTrust: false, message: msg };
  }

  detachContainer(): void {
    this.devContainers.update((list) =>
      list.map((c) => (c.status === 'attached' ? { ...c, status: 'running' } : c)),
    );
    if (this.transportMode() === 'DevContainer') {
      this.transportMode.set('Local');
      this.activeRemoteTarget.set(null);
    }
    this.statusMessage.set('Detached from Dev Container; returned to Local workspace transport.');
  }

  generateTemplate(kind: DevContainerTemplateKind): DevContainerItem {
    const id = `dc-tpl-${kind}-${this.templateSeq++}`;
    const map: Record<
      DevContainerTemplateKind,
      {
        readonly name: string;
        readonly image: string;
        readonly ports: readonly number[];
        readonly postCreate: string;
      }
    > = {
      'node-ts': {
        name: 'node-typescript-24',
        image: 'mcr.microsoft.com/devcontainers/typescript-node:24',
        ports: [1460, 9229],
        postCreate: 'pnpm install',
      },
      rust: {
        name: 'rust-stable-cargo',
        image: 'mcr.microsoft.com/devcontainers/rust:1-bookworm',
        ports: [8080],
        postCreate: 'cargo fetch',
      },
      fullstack: {
        name: 'fullstack-rust-angular',
        image: 'ghcr.io/krocon/dc-fullstack:latest',
        ports: [1460, 5432, 8080],
        postCreate: 'pnpm install && cargo fetch',
      },
    };
    const spec = map[kind];
    const cleanRoot = this.workspaceRootPath.replace(/\\/g, '/').replace(/\/+$/, '');
    const folderName =
      cleanRoot && cleanRoot !== '.' ? (cleanRoot.split('/').pop() ?? 'project') : 'project';
    const created: DevContainerItem = {
      id,
      name: spec.name,
      configPath: `.devcontainer/${spec.name}/devcontainer.json`,
      sourceKind: 'image',
      imageOrService: spec.image,
      workspaceFolder: `/workspaces/${folderName}`,
      forwardPorts: spec.ports,
      postCreateCommand: spec.postCreate,
      status: 'stopped',
    };
    this.devContainers.update((list) => [...list, created]);
    this.selectedDevContainerId.set(created.id);
    const defaultJson = JSON.stringify(
      {
        name: created.name,
        image: created.imageOrService,
        workspaceFolder: created.workspaceFolder,
        forwardPorts: created.forwardPorts,
        postCreateCommand: created.postCreateCommand,
      },
      null,
      2,
    );
    if (this.workspaceFileDelegate && cleanRoot && cleanRoot !== '.') {
      const targetPath = `${cleanRoot}/${created.configPath}`;
      const writeContent = async (): Promise<void> => {
        let content = defaultJson;
        if (this.backend) {
          try {
            const generated = await this.backend.generateDevContainerTemplate(kind);
            if (generated.trim()) {
              content = generated.replace(/\/workspaces\/dev-commander/g, created.workspaceFolder);
            }
          } catch {
            // Fall back to default JSON template.
          }
        }
        await this.workspaceFileDelegate?.writeFile(targetPath, `${content.trimEnd()}\n`);
        this.statusMessage.set(`Wrote Dev Container template to ${created.configPath}.`);
      };
      void writeContent().catch((err) => {
        this.statusMessage.set(
          `Failed to write ${created.configPath}: ${err instanceof Error ? err.message : String(err)}`,
        );
      });
    } else {
      this.statusMessage.set(`Generated Dev Container template ${created.configPath}.`);
    }
    return created;
  }

  setKubeContext(contextName: string): void {
    const ctx = this.kubeContexts().find((c) => c.name === contextName);
    if (!ctx) {
      return;
    }
    this.activeContextName.set(ctx.name);
    this.activeNamespace.set(ctx.defaultNamespace);
    this.podLogsOpen.set(false);
    this.statusMessage.set(
      ctx.isProduction
        ? `Switched Kubernetes context to PRODUCTION cluster "${ctx.name}" (namespace: ${ctx.defaultNamespace}).`
        : `Switched Kubernetes context to "${ctx.name}" (namespace: ${ctx.defaultNamespace}).`,
    );
    if (this.backend) {
      void this.refreshKubernetesResources(ctx.name, ctx.defaultNamespace);
    }
  }

  setNamespace(namespace: string): void {
    this.activeNamespace.set(namespace);
    this.podLogsOpen.set(false);
    if (this.backend) {
      void this.refreshKubernetesResources(this.activeContextName(), namespace);
    }
  }

  setK8sSubTab(tab: K8sSubViewTab): void {
    this.k8sSubTab.set(tab);
  }

  setK8sFilterQuery(query: string): void {
    this.k8sFilterQuery.set(query);
  }

  selectWorkload(id: string | null): void {
    this.selectedWorkloadId.set(id);
  }

  selectSecret(id: string | null): void {
    this.selectedSecretId.set(id);
  }

  selectHelmRelease(name: string | null): void {
    this.selectedHelmName.set(name);
  }

  toggleRevealSecret(secretId: string): void {
    this.secrets.update((list) =>
      list.map((s) => (s.id === secretId ? { ...s, revealed: !s.revealed } : s)),
    );
    const item = this.secrets().find((s) => s.id === secretId);
    if (item) {
      // Never write secret payload to statusMessage or logs.
      this.statusMessage.set(
        item.revealed
          ? `Revealed secret key ${item.name}/${item.key} locally (not logged).`
          : `Masked secret key ${item.name}/${item.key}.`,
      );
    }
  }

  scaleWorkload(id: string, delta: number): void {
    this.workloads.update((list) =>
      list.map((w) => {
        if (w.id !== id) {
          return w;
        }
        const nextReplicas = Math.max(0, w.replicas + delta);
        return {
          ...w,
          replicas: nextReplicas,
          ready: `${nextReplicas}/${nextReplicas}`,
        };
      }),
    );
    const updated = this.workloads().find((w) => w.id === id);
    if (updated) {
      this.statusMessage.set(
        `Scaled ${updated.kind} ${updated.name} to ${updated.replicas} replica(s).`,
      );
      if (this.backend) {
        void this.backend
          .scaleWorkload(
            this.activeContextName() || null,
            updated,
            updated.replicas,
            this.isProductionContext(),
            true,
          )
          .then((res) => this.statusMessage.set(res.message))
          .catch((err) => {
            const msg = err instanceof Error ? err.message : String(err);
            this.statusMessage.set(`kubectl scale failed: ${msg}`);
          });
      }
    }
  }

  restartWorkload(id: string): void {
    const target = this.workloads().find((w) => w.id === id);
    if (!target) {
      return;
    }
    this.workloads.update((list) =>
      list.map((w) => (w.id === id ? { ...w, restarts: w.restarts + 1, status: 'Running' } : w)),
    );
    this.statusMessage.set(`Triggered rollout restart for ${target.kind} ${target.name}.`);
    if (this.backend) {
      void this.backend
        .restartWorkload(this.activeContextName() || null, target, this.isProductionContext(), true)
        .then((res) => this.statusMessage.set(res.message))
        .catch((err) => {
          const msg = err instanceof Error ? err.message : String(err);
          this.statusMessage.set(`kubectl rollout restart failed: ${msg}`);
        });
    }
  }

  openPodLogs(workloadId: string, previous = false): void {
    const w = this.workloads().find((item) => item.id === workloadId);
    if (!w) {
      return;
    }
    const container = w.containers[0] ?? 'main';
    this.podLogsOpen.set(true);
    this.podLogsTarget.set(w.name);
    this.podLogsContainer.set(container);
    this.podLogsPrevious.set(previous);
    if (this.backend) {
      if (this.activeLogStreamId) {
        void this.backend.stopPodLogsStream(this.activeLogStreamId).catch(() => {});
      }
      const streamId = `k8s-log-${Date.now()}`;
      this.activeLogStreamId = streamId;
      this.podLogsLines.set([]);
      void this.backend
        .startPodLogsStream(streamId, this.activeContextName() || null, w, previous, (line) => {
          this.podLogsLines.update((prev) => [...prev.slice(-499), line]);
        })
        .catch((err) => {
          const msg = err instanceof Error ? err.message : String(err);
          this.podLogsLines.set([`[kubectl logs error] ${msg}`]);
        });
      return;
    }
    this.podLogsLines.set(this.generateMockPodLogs(w.name, container, previous));
  }

  togglePreviousLogs(): void {
    const target = this.podLogsTarget();
    const nextPrev = !this.podLogsPrevious();
    this.podLogsPrevious.set(nextPrev);
    if (target) {
      if (this.backend) {
        const w = this.workloads().find((item) => item.name === target);
        if (w) {
          this.openPodLogs(w.id, nextPrev);
        }
        return;
      }
      this.podLogsLines.set(this.generateMockPodLogs(target, this.podLogsContainer(), nextPrev));
    }
  }

  closePodLogs(): void {
    this.podLogsOpen.set(false);
    if (this.backend && this.activeLogStreamId) {
      void this.backend.stopPodLogsStream(this.activeLogStreamId).catch(() => {});
      this.activeLogStreamId = null;
    }
  }

  buildPodShellRequest(workload: K8sWorkloadRow): K8sPodShellRequest {
    const container = workload.containers[0] ?? 'main';
    const ctx = this.activeContextName();
    return {
      context: ctx,
      namespace: workload.namespace,
      podName: workload.name,
      container,
      command: `kubectl --context ${ctx} -n ${workload.namespace} exec -it ${workload.name} -c ${container} -- /bin/sh`,
    };
  }

  startPortForward(workload: K8sWorkloadRow): K8sPortForwardEntry {
    const targetPort = workload.ports[0] ?? 8080;
    const localPort = 18000 + this.forwardSeq;
    const entry: K8sPortForwardEntry = {
      id: `pf-${this.forwardSeq++}`,
      context: this.activeContextName(),
      namespace: workload.namespace,
      resourceName: workload.name,
      localPort,
      targetPort,
      active: true,
    };
    this.portForwards.update((prev) => [...prev, entry]);
    this.statusMessage.set(
      `Port-forwarding ${workload.name}:${targetPort} -> http://localhost:${localPort}.`,
    );
    if (this.backend) {
      void this.backend.startPortForward(entry).catch((err) => {
        const msg = err instanceof Error ? err.message : String(err);
        this.portForwards.update((prev) => prev.filter((p) => p.id !== entry.id));
        this.statusMessage.set(`kubectl port-forward failed: ${msg}`);
      });
    }
    return entry;
  }

  buildLiveYamlDiff(workload: K8sWorkloadRow): K8sYamlDiffRequest {
    const ctx = this.activeContextName();
    const liveYaml = [
      'apiVersion: apps/v1',
      `kind: ${workload.kind}`,
      'metadata:',
      `  name: ${workload.name}`,
      `  namespace: ${workload.namespace}`,
      'spec:',
      `  replicas: ${workload.replicas}`,
    ].join('\n');

    return {
      title: `Live Manifest: ${ctx}/${workload.namespace}/${workload.name}`,
      context: ctx,
      namespace: workload.namespace,
      resourceName: workload.name,
      liveYaml,
      proposedYaml: liveYaml,
    };
  }

  async buildLiveYamlDiffAsync(workload: K8sWorkloadRow): Promise<K8sYamlDiffRequest> {
    const ctx = this.activeContextName();
    if (this.backend?.getResourceYaml) {
      try {
        const liveYaml = await this.backend.getResourceYaml(
          ctx || null,
          workload.namespace,
          workload.kind,
          workload.name,
        );
        return {
          title: `Live YAML Diff: ${ctx}/${workload.namespace}/${workload.name}`,
          context: ctx,
          namespace: workload.namespace,
          resourceName: workload.name,
          liveYaml,
          proposedYaml: liveYaml,
        };
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        this.statusMessage.set(`Failed to load live YAML for ${workload.name}: ${msg}`);
        const notice = `# Could not fetch live YAML from cluster (${ctx}/${workload.namespace}/${workload.name})\n# Error: ${msg}\n`;
        return {
          title: `Live YAML Diff: ${ctx}/${workload.namespace}/${workload.name}`,
          context: ctx,
          namespace: workload.namespace,
          resourceName: workload.name,
          liveYaml: notice,
          proposedYaml: notice,
        };
      }
    }
    return this.buildLiveYamlDiff(workload);
  }

  private generateMockPodLogs(
    podName: string,
    container: string,
    previous: boolean,
  ): readonly string[] {
    if (previous) {
      return [
        `2026-12-04T21:14:02Z [previous/${container}] WARN Graceful shutdown signal SIGTERM received on ${podName}`,
        `2026-12-04T21:14:03Z [previous/${container}] INFO Drained 14 active HTTP/2 streams cleanly`,
        `2026-12-04T21:14:04Z [previous/${container}] INFO Process exited with code 0`,
      ];
    }
    return [
      `2026-12-04T22:45:10Z [${container}] INFO Listening on 0.0.0.0:8080 (pod=${podName})`,
      `2026-12-04T22:46:18Z [${container}] INFO Health probe /readyz -> 200 OK (1.2ms)`,
      `2026-12-04T22:48:04Z [${container}] INFO Connected to upstream cluster service mesh`,
    ];
  }
}
