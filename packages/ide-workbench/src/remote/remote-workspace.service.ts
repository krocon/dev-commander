import { WorkbenchServiceRegistry } from '../runtime/lazy-service-registry';
import { Injectable, computed, inject, signal } from '@angular/core';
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
  REMOTE_K8S_BACKEND_API,
  RemoteFileCompareRequest,
  RemotePanelTab,
  RemoteSshTerminalRequest,
  RemoteWorkspaceFileDelegate,
  SftpRemoteEntry,
  SshHostItem,
  SshTunnelItem,
  WorkspaceTransportMode,
} from './remote.models';
import { RemoteSessionService } from './remote-session.service';
import {
  INITIAL_DEV_CONTAINERS,
  INITIAL_SFTP_ENTRIES,
  INITIAL_SSH_HOSTS,
  INITIAL_SSH_TUNNELS,
  INITIAL_HELM_RELEASES,
  INITIAL_KUBE_CONTEXTS,
  INITIAL_SECRETS,
  INITIAL_WORKLOADS,
} from './remote-demo-fixtures';
import {
  buildDevContainerTemplateItem,
  buildLiveYamlDiffHelper,
  generateMockPodLogsHelper,
} from './remote-workspace.helper';

@Injectable({ providedIn: 'root' })
export class RemoteWorkspaceService {
  constructor() {
    try {
      inject(WorkbenchServiceRegistry).register('remote', this);
    } catch {
      // Instantiated outside Angular DI (e.g. direct unit test).
    }
  }

  private readonly backend = inject(REMOTE_K8S_BACKEND_API, { optional: true });
  private readonly remoteSession = inject(RemoteSessionService);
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
    if (!target) return;
    this.sftpCurrentPath.set(target.remoteWorkspacePath);
    if (this.backend) {
      this.statusMessage.set(`Select a folder on SSH host ${target.alias} to connect.`);
      this.remoteSession.openSshHostPicker(target);
      void this.refreshSftpDir(target.alias, target.remoteWorkspacePath);
      return;
    }
    this.sshHosts.update((list) =>
      list.map((h) => (h.id === id ? { ...h, status: 'connected' } : h)),
    );
    this.statusMessage.set(
      `Opened SSH host ${target.alias} (${target.user}@${target.hostName}:${target.port}).`,
    );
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
        void this.backend.stopSshTunnel(tunnelId).catch(() => undefined);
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

    this.securityWarning.set(null);
    const msg = `Starting Dev Container "${item.name}" (ports: ${item.forwardPorts.join(', ')})...`;
    this.statusMessage.set(msg);
    if (this.backend) {
      void this.backend
        .startDevContainer(this.workspaceRootPath, item, this.workspaceTrusted(), (line) =>
          this.statusMessage.set(`[DevContainer] ${line}`),
        )
        .then((res) => {
          if (res.started && res.containerId) {
            this.devContainers.update((list) =>
              list.map((c) => ({ ...c, status: c.id === id ? 'attached' : c.status })),
            );
            this.remoteSession.connectStartedDevContainer(
              item,
              res.containerId,
              this.workspaceRootPath,
            );
          }
        })
        .catch((err) => {
          const errMsg = err instanceof Error ? err.message : String(err);
          this.securityWarning.set(errMsg);
          this.statusMessage.set(`Dev Container start failed: ${errMsg}`);
          this.detachContainer();
        });
      return { ok: true, blockedByTrust: false, message: msg };
    }
    this.devContainers.update((list) =>
      list.map((c) => ({
        ...c,
        status: c.id === id ? 'attached' : c.status === 'attached' ? 'running' : c.status,
      })),
    );
    this.transportMode.set('DevContainer');
    this.activeRemoteTarget.set(item.name);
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
    const { created, defaultJson, cleanRoot } = buildDevContainerTemplateItem(
      kind,
      id,
      this.workspaceRootPath,
    );
    this.devContainers.update((list) => [...list, created]);
    this.selectedDevContainerId.set(created.id);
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
        void this.backend.stopPodLogsStream(this.activeLogStreamId).catch(() => undefined);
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
      void this.backend.stopPodLogsStream(this.activeLogStreamId).catch(() => undefined);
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
    return buildLiveYamlDiffHelper(this.activeContextName(), workload);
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
    return generateMockPodLogsHelper(podName, container, previous);
  }
}
