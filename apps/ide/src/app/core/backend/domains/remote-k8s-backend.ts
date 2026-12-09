import type {
  ActiveSshTunnelInfo as RustActiveSshTunnelInfo,
  DevContainerConfig as RustDevContainerConfig,
  HelmReleaseInfo as RustHelmReleaseInfo,
  K8sPodInfo as RustK8sPodInfo,
  K8sSecretEntry as RustK8sSecretEntry,
  K8sServiceInfo as RustK8sServiceInfo,
  K8sWorkloadInfo as RustK8sWorkloadInfo,
  KubeConfigSummary as RustKubeConfigSummary,
  SftpEntry as RustSftpEntry,
  SshHostConfig as RustSshHostConfig,
} from '@dev-commander/tauri-adapters/ipc-types';
import {
  DevContainerItem,
  DevContainerTemplateKind,
  HelmReleaseRow,
  K8sPortForwardEntry,
  K8sSecretRow,
  K8sWorkloadRow,
  KubeContextOption,
  RemoteK8sBackendApi,
  SftpRemoteEntry,
  SshHostItem,
  SshTunnelItem,
} from '@dev-commander/ide-workbench/tokens';
import { createIpcChannel, invokeCommand, isDesktopRuntime } from '../ipc';

function mapUiHostToRust(host: SshHostItem): RustSshHostConfig {
  return {
    alias: host.alias,
    hostName: host.hostName || null,
    user: host.user || null,
    port: host.port || null,
    identityFile: host.identityFile || null,
    proxyJump: host.proxyJump,
    forwardAgent: host.authMethod === 'ssh-agent',
    localForwards: [],
    remoteForwards: [],
  };
}

function mapUiTunnelToRust(tunnel: SshTunnelItem) {
  const [rHost, rPortRaw] = tunnel.remoteTarget.split(':');
  const rPort = Number.parseInt(rPortRaw ?? '', 10);
  return {
    id: tunnel.id,
    kind: tunnel.kind === 'dynamic' ? 'dynamicSocks' : tunnel.kind,
    bindAddress: '127.0.0.1',
    localPort: tunnel.localPort,
    remoteHost: tunnel.kind === 'dynamic' ? null : rHost || '127.0.0.1',
    remotePort:
      tunnel.kind === 'dynamic' ? null : Number.isFinite(rPort) ? rPort : tunnel.localPort,
    label: tunnel.hostAlias,
  };
}

export class TauriRemoteK8sBackend implements RemoteK8sBackendApi {
  async listSshHosts(): Promise<readonly SshHostItem[]> {
    const rows = await invokeCommand<RustSshHostConfig[]>('remote_list_ssh_hosts_live');
    return rows.map((h) => ({
      id: `ssh-${h.alias}`,
      alias: h.alias,
      hostName: h.hostName ?? h.alias,
      user: h.user ?? 'root',
      port: h.port ?? 22,
      identityFile: h.identityFile ?? '~/.ssh/id_ed25519',
      proxyJump: h.proxyJump ?? null,
      authMethod: h.forwardAgent ? 'ssh-agent' : h.identityFile ? 'key-file' : 'interactive',
      remoteWorkspacePath: '/',
      status: 'disconnected',
    }));
  }

  async listSftpDir(hostAlias: string, path: string): Promise<readonly SftpRemoteEntry[]> {
    const entries = await invokeCommand<RustSftpEntry[]>('remote_list_sftp_dir_live', {
      hostAlias,
      path,
    });
    return entries.map((e) => ({
      path: e.path,
      name: e.isDir ? `${e.name}/` : e.name,
      kind: e.isDir ? 'dir' : 'file',
      sizeBytes: e.sizeBytes,
      permissions: e.permissions,
      modifiedAt: e.modifiedMs > 0 ? new Date(e.modifiedMs).toISOString().slice(0, 16) : '-',
      localMirrorPath: e.name,
    }));
  }

  async buildSshCommand(
    host: SshHostItem,
    tunnels: readonly SshTunnelItem[],
  ): Promise<readonly string[]> {
    return invokeCommand<string[]>('remote_build_ssh_command', {
      host: mapUiHostToRust(host),
      tunnels: tunnels.map(mapUiTunnelToRust),
    });
  }

  async startSshTunnel(host: SshHostItem, tunnel: SshTunnelItem): Promise<SshTunnelItem> {
    const started = await invokeCommand<RustActiveSshTunnelInfo>('remote_start_ssh_tunnel', {
      host: mapUiHostToRust(host),
      tunnel: mapUiTunnelToRust(tunnel),
    });
    return {
      id: started.id,
      hostAlias: started.hostAlias,
      kind: started.kind === 'dynamicSocks' ? 'dynamic' : started.kind,
      localPort: started.localPort,
      remoteTarget: started.remoteTarget,
      active: started.active,
    };
  }

  async stopSshTunnel(tunnelId: string): Promise<boolean> {
    return invokeCommand<boolean>('remote_stop_ssh_tunnel', { tunnelId });
  }

  async listSshTunnels(): Promise<readonly SshTunnelItem[]> {
    const list = await invokeCommand<RustActiveSshTunnelInfo[]>('remote_list_ssh_tunnels');
    return list.map((t) => ({
      id: t.id,
      hostAlias: t.hostAlias,
      kind: t.kind === 'dynamicSocks' ? 'dynamic' : t.kind,
      localPort: t.localPort,
      remoteTarget: t.remoteTarget,
      active: t.active,
    }));
  }

  async discoverDevContainers(workspaceRoot: string): Promise<readonly DevContainerItem[]> {
    const configs = await invokeCommand<RustDevContainerConfig[]>('remote_discover_devcontainers', {
      workspaceRoot,
    });
    return configs.map((c, idx) => {
      const normalizedSource = (c.sourcePath ?? '').replace(/\\/g, '/');
      const slashIdx = normalizedSource.lastIndexOf('/');
      const configDir = slashIdx > 0 ? normalizedSource.slice(0, slashIdx) : null;
      return {
        id: `dc-${idx + 1}-${c.name.toLowerCase().replace(/[^a-z0-9]+/g, '-')}`,
        name: c.name,
        configPath: c.sourcePath ?? '.devcontainer/devcontainer.json',
        sourceKind: c.dockerComposeFile.length > 0 ? 'compose' : c.image ? 'image' : 'dockerfile',
        imageOrService:
          c.image ??
          (c.dockerComposeFile.length > 0
            ? `${c.dockerComposeFile[0]} (${c.service ?? 'app'})`
            : 'Dockerfile'),
        workspaceFolder: c.workspaceFolder ?? '/workspaces/project',
        forwardPorts: [...c.forwardPorts],
        postCreateCommand: c.postCreateCommand ?? null,
        status: 'stopped',
        dockerComposeFiles: [...c.dockerComposeFile],
        serviceName: c.service ?? null,
        configDir,
      };
    });
  }

  async startDevContainer(
    workspaceRoot: string,
    item: DevContainerItem,
    workspaceTrusted: boolean,
    onLog: (line: string) => void,
  ): Promise<{ readonly started: boolean; readonly containerId: string | null }> {
    const channel = createIpcChannel<string>(onLog);
    const composeFiles =
      item.dockerComposeFiles && item.dockerComposeFiles.length > 0
        ? [...item.dockerComposeFiles]
        : item.sourceKind === 'compose'
          ? ['docker-compose.yml']
          : [];
    const res = await invokeCommand<{
      readonly started: boolean;
      readonly containerId?: string | null;
    }>('remote_start_devcontainer_live', {
      workspaceRoot,
      config: {
        name: item.name,
        image: item.sourceKind === 'image' ? item.imageOrService : null,
        build: null,
        dockerComposeFile: composeFiles,
        service: item.serviceName ?? null,
        workspaceFolder: item.workspaceFolder,
        forwardPorts: [...item.forwardPorts],
        remoteEnv: {},
        initializeCommand: null,
        onCreateCommand: null,
        updateContentCommand: null,
        postCreateCommand: item.postCreateCommand,
        postStartCommand: null,
        postAttachCommand: null,
        features: [],
        runArgs: [],
        mounts: [],
        sourcePath: item.configPath,
      },
      workspaceTrusted,
      onLog: channel,
    });
    return { started: res.started, containerId: res.containerId ?? null };
  }

  async generateDevContainerTemplate(kind: DevContainerTemplateKind): Promise<string> {
    const rustKind = kind === 'node-ts' ? 'nodeTypeScript' : kind === 'rust' ? 'rust' : 'fullstack';
    return invokeCommand<string>('remote_generate_devcontainer_template', { kind: rustKind });
  }

  async loadKubeConfig(): Promise<{
    readonly currentContext: string | null;
    readonly contexts: readonly KubeContextOption[];
  }> {
    const summary = await invokeCommand<RustKubeConfigSummary>('k8s_load_kubeconfig', {
      extraProdPatterns: null,
    });
    const clusterServers = new Map(summary.clusters.map((c) => [c.name, c.server]));
    return {
      currentContext: summary.currentContext ?? null,
      contexts: summary.contexts.map((c) => ({
        name: c.name,
        cluster: c.cluster,
        user: c.user,
        defaultNamespace: c.namespace || 'default',
        namespaces: [c.namespace || 'default'],
        isProduction: c.isProduction,
        serverUrl: clusterServers.get(c.cluster) ?? '',
      })),
    };
  }

  async listNamespaces(context: string | null): Promise<readonly string[]> {
    return invokeCommand<string[]>('k8s_list_namespaces_live', { context });
  }

  async listWorkloadsAndPods(
    context: string | null,
    namespace: string,
  ): Promise<readonly K8sWorkloadRow[]> {
    const [pods, workloads, services] = await Promise.all([
      invokeCommand<RustK8sPodInfo[]>('k8s_list_pods_live', { context, namespace }),
      invokeCommand<RustK8sWorkloadInfo[]>('k8s_list_workloads_live', { context, namespace }).catch(
        () => [],
      ),
      invokeCommand<RustK8sServiceInfo[]>('k8s_list_services_live', { context, namespace }).catch(
        () => [],
      ),
    ]);

    const rows: K8sWorkloadRow[] = [];
    for (const p of pods) {
      const status =
        p.status === 'Running' ||
        p.status === 'Pending' ||
        p.status === 'CrashLoopBackOff' ||
        p.status === 'Active' ||
        p.status === 'Degraded'
          ? p.status
          : 'Pending';
      rows.push({
        id: `pod-${p.namespace}-${p.name}`,
        name: p.name,
        kind: 'Pod',
        namespace: p.namespace,
        status,
        ready: p.ready,
        restarts: p.restarts,
        cpu: p.cpu,
        memory: p.memory,
        age: p.age,
        node: p.node,
        replicas: 1,
        containers: [...p.containers],
        ports: [...(p.ports ?? [])],
      });
    }
    for (const w of workloads) {
      const kind = w.kind === 'statefulSet' ? 'StatefulSet' : 'Deployment';
      rows.push({
        id: `wl-${w.namespace}-${w.name}`,
        name: w.name,
        kind,
        namespace: w.namespace,
        status: w.readyReplicas >= w.desiredReplicas ? 'Running' : 'Degraded',
        ready: `${w.readyReplicas}/${w.desiredReplicas}`,
        restarts: 0,
        cpu: '-',
        memory: '-',
        age: w.age,
        node: 'cluster-wide',
        replicas: w.desiredReplicas,
        containers: [w.image],
        ports: [...(w.ports ?? [])],
      });
    }
    for (const s of services) {
      const parsedPorts = s.ports
        .map((p) => Number.parseInt(p.split(':')[0] ?? '', 10))
        .filter((n) => Number.isFinite(n));
      rows.push({
        id: `svc-${s.namespace}-${s.name}`,
        name: s.name,
        kind: 'Service',
        namespace: s.namespace,
        status: 'Active',
        ready: s.clusterIp,
        restarts: 0,
        cpu: '-',
        memory: '-',
        age: '-',
        node: s.serviceType,
        replicas: 1,
        containers: [],
        ports: parsedPorts,
      });
    }
    return rows;
  }

  async listSecretsMasked(
    context: string | null,
    namespace: string,
  ): Promise<readonly K8sSecretRow[]> {
    const entries = await invokeCommand<RustK8sSecretEntry[]>('k8s_list_secrets_live', {
      context,
      namespace,
    });
    const rows: K8sSecretRow[] = [];
    for (const entry of entries) {
      for (const [key, masked] of Object.entries(entry.data)) {
        rows.push({
          id: `sec-${entry.namespace}-${entry.name}-${key}`,
          name: entry.name,
          namespace: entry.namespace,
          secretType: entry.secretType,
          key,
          maskedValue: masked,
          decodedPreview: masked,
          revealed: false,
          age: entry.age,
        });
      }
    }
    return rows;
  }

  async listHelmReleases(
    context: string | null,
    namespace: string,
  ): Promise<readonly HelmReleaseRow[]> {
    const rows = await invokeCommand<RustHelmReleaseInfo[]>('k8s_list_helm_releases_live', {
      context,
      namespace,
    });
    return rows.map((r) => ({
      name: r.name,
      namespace: r.namespace,
      chart: r.chart,
      chartVersion: r.chart.split('-').pop() ?? '',
      appVersion: r.appVersion,
      revision: r.revision,
      status:
        r.status === 'deployed' || r.status === 'pending-upgrade' || r.status === 'failed'
          ? r.status
          : 'deployed',
      updatedAt: r.updated,
    }));
  }

  async scaleWorkload(
    context: string | null,
    workload: K8sWorkloadRow,
    replicas: number,
    isProduction: boolean,
    confirmedProd: boolean,
  ): Promise<{
    readonly applied: boolean;
    readonly requiresProdConfirmation: boolean;
    readonly message: string;
  }> {
    const kind = workload.kind === 'StatefulSet' ? 'statefulSet' : 'deployment';
    return invokeCommand('k8s_scale_workload_live', {
      context,
      namespace: workload.namespace,
      kind,
      name: workload.name,
      replicas,
      isProduction,
      confirmedProd,
    });
  }

  async restartWorkload(
    context: string | null,
    workload: K8sWorkloadRow,
    isProduction: boolean,
    confirmedProd: boolean,
  ): Promise<{
    readonly applied: boolean;
    readonly requiresProdConfirmation: boolean;
    readonly message: string;
  }> {
    const kind = workload.kind === 'StatefulSet' ? 'statefulSet' : 'deployment';
    return invokeCommand('k8s_restart_workload_live', {
      context,
      namespace: workload.namespace,
      kind,
      name: workload.name,
      isProduction,
      confirmedProd,
    });
  }

  async buildPodExecCommand(
    context: string | null,
    workload: K8sWorkloadRow,
  ): Promise<readonly string[]> {
    return invokeCommand<string[]>('k8s_build_pod_exec_command', {
      context,
      namespace: workload.namespace,
      pod: workload.name,
      container: workload.containers[0] ?? null,
      shell: '/bin/sh',
    });
  }

  async startPodLogsStream(
    streamId: string,
    context: string | null,
    workload: K8sWorkloadRow,
    previous: boolean,
    onLine: (line: string) => void,
  ): Promise<string> {
    const channel = createIpcChannel<string>(onLine);
    return invokeCommand<string>('k8s_start_pod_logs_stream', {
      streamId,
      context,
      namespace: workload.namespace,
      pod: workload.name,
      container: workload.containers[0] ?? null,
      previous,
      follow: !previous,
      tailLines: 200,
      onLine: channel,
    });
  }

  async stopPodLogsStream(streamId: string): Promise<boolean> {
    return invokeCommand<boolean>('k8s_stop_pod_logs_stream', { streamId });
  }

  async startPortForward(entry: K8sPortForwardEntry): Promise<K8sPortForwardEntry> {
    const started = await invokeCommand<{
      readonly id: string;
      readonly context: string;
      readonly namespace: string;
      readonly resourceName: string;
      readonly localPort: number;
      readonly targetPort: number;
      readonly active: boolean;
    }>('k8s_start_port_forward', {
      id: entry.id,
      context: entry.context || null,
      namespace: entry.namespace,
      resourceName: entry.resourceName,
      localPort: entry.localPort,
      targetPort: entry.targetPort,
    });
    return { ...started };
  }

  async stopPortForward(id: string): Promise<boolean> {
    return invokeCommand<boolean>('k8s_stop_port_forward', { id });
  }

  async dryRunYamlDiff(
    originalYaml: string,
    modifiedYaml: string,
  ): Promise<{
    readonly hasChanges: boolean;
    readonly addedLines: number;
    readonly removedLines: number;
    readonly unifiedDiff: string;
  }> {
    return invokeCommand('k8s_dry_run_yaml_diff', { originalYaml, modifiedYaml });
  }

  async applyYaml(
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
  }> {
    return invokeCommand('k8s_apply_yaml_live', {
      context,
      namespace,
      yaml,
      dryRun,
      isProduction,
      confirmedProd,
    });
  }

  async getResourceYaml(
    context: string | null,
    namespace: string,
    kind: string,
    name: string,
  ): Promise<string> {
    const rustKind =
      kind === 'Pod' || kind === 'pod'
        ? 'pod'
        : kind === 'StatefulSet' || kind === 'statefulSet'
          ? 'statefulSet'
          : kind === 'Service' || kind === 'service'
            ? 'service'
            : kind === 'Ingress' || kind === 'ingress'
              ? 'ingress'
              : 'deployment';
    return invokeCommand<string>('k8s_get_resource_yaml_live', {
      context,
      namespace,
      kind: rustKind,
      name,
    });
  }

  async listPortForwards(): Promise<readonly K8sPortForwardEntry[]> {
    const rows = await invokeCommand<
      {
        readonly id: string;
        readonly context: string;
        readonly namespace: string;
        readonly resourceName: string;
        readonly localPort: number;
        readonly targetPort: number;
        readonly active: boolean;
      }[]
    >('k8s_list_port_forwards');
    return rows.map((r) => ({ ...r }));
  }
}

export function createRemoteK8sBackend(): RemoteK8sBackendApi | null {
  return isDesktopRuntime() ? new TauriRemoteK8sBackend() : null;
}
