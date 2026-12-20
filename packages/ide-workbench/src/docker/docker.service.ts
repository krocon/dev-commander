import { Injectable, computed, inject, signal } from '@angular/core';
import { DesktopRuntimeService } from '@dev-commander/ui-kit';
import {
  ComposeAction,
  ComposeProject,
  ContainerAction,
  ContainerInfo,
  ContainerRunRequest,
  ContainerStats,
  DOCKER_BACKEND_API,
  DaemonStatus,
  DockerBackendApi,
  DockerExecShellRequest,
  DockerStreamEvent,
  DockerTabId,
  ImageInfo,
  NetworkInfo,
  RegistryConfig,
  RegistryRepository,
  VolumeInfo,
} from './docker.models';
import {
  BrowserDockerBackendFake,
  ComposeServiceRow,
  defaultRegistryUrl,
  getDaemonRuntimeLabel,
  getRegistryKindLabel,
} from './docker-browser-fake';

export type { ComposeServiceRow };
export {
  BrowserDockerBackendFake,
  defaultRegistryUrl,
  getDaemonRuntimeLabel,
  getRegistryKindLabel,
};

@Injectable({ providedIn: 'root' })
export class DockerService {
  private readonly injectedBackend = inject(DOCKER_BACKEND_API, { optional: true });
  private readonly fallbackBackend = new BrowserDockerBackendFake();

  private readonly runtime = inject(DesktopRuntimeService);

  private get backend(): DockerBackendApi {
    return this.injectedBackend ?? this.fallbackBackend;
  }

  private readonly daemonStatusSignal = signal<DaemonStatus>({
    available: false,
    runtime: 'unavailable',
    socketPath: null,
    version: null,
    message: 'Checking local Docker daemon...',
  });
  private readonly loadingSignal = signal<boolean>(false);
  private readonly activeTabSignal = signal<DockerTabId>('containers');
  private readonly filterQuerySignal = signal<string>('');

  private readonly containersSignal = signal<readonly ContainerInfo[]>([]);
  private readonly statsSignal = signal<readonly ContainerStats[]>([]);
  private readonly selectedContainerIdSignal = signal<string | null>(null);

  private readonly logsOpenSignal = signal<boolean>(false);
  private readonly logsTitleSignal = signal<string>('');
  private readonly logsContainerIdSignal = signal<string | null>(null);
  private readonly logsContentSignal = signal<string>('');
  private readonly logsFilterSignal = signal<string>('');

  private readonly imagesSignal = signal<readonly ImageInfo[]>([]);
  private readonly selectedImageIdSignal = signal<string | null>(null);

  private readonly composeProjectsSignal = signal<readonly ComposeProject[]>([]);
  private readonly selectedComposeKeySignal = signal<string | null>(null);

  private readonly volumesSignal = signal<readonly VolumeInfo[]>([]);
  private readonly selectedVolumeNameSignal = signal<string | null>(null);

  private readonly networksSignal = signal<readonly NetworkInfo[]>([]);
  private readonly selectedNetworkIdSignal = signal<string | null>(null);

  private readonly registriesSignal = signal<readonly RegistryConfig[]>([]);
  private readonly selectedRegistryIdSignal = signal<string | null>(null);
  private readonly repositoriesSignal = signal<readonly RegistryRepository[]>([]);
  private readonly selectedRepositoryNameSignal = signal<string | null>(null);

  private readonly statusMessageSignal = signal<string | null>(null);
  private readonly errorMessageSignal = signal<string | null>(null);

  readonly daemonStatus = this.daemonStatusSignal.asReadonly();
  readonly loading = this.loadingSignal.asReadonly();
  readonly activeTab = this.activeTabSignal.asReadonly();
  readonly filterQuery = this.filterQuerySignal.asReadonly();

  readonly containers = this.containersSignal.asReadonly();
  readonly stats = this.statsSignal.asReadonly();
  readonly selectedContainerId = this.selectedContainerIdSignal.asReadonly();

  readonly logsOpen = this.logsOpenSignal.asReadonly();
  readonly logsTitle = this.logsTitleSignal.asReadonly();
  readonly logsContainerId = this.logsContainerIdSignal.asReadonly();
  readonly logsContent = this.logsContentSignal.asReadonly();
  readonly logsFilter = this.logsFilterSignal.asReadonly();

  readonly images = this.imagesSignal.asReadonly();
  readonly selectedImageId = this.selectedImageIdSignal.asReadonly();

  readonly composeProjects = this.composeProjectsSignal.asReadonly();
  readonly selectedComposeKey = this.selectedComposeKeySignal.asReadonly();

  readonly volumes = this.volumesSignal.asReadonly();
  readonly selectedVolumeName = this.selectedVolumeNameSignal.asReadonly();

  readonly networks = this.networksSignal.asReadonly();
  readonly selectedNetworkId = this.selectedNetworkIdSignal.asReadonly();

  readonly registries = this.registriesSignal.asReadonly();
  readonly selectedRegistryId = this.selectedRegistryIdSignal.asReadonly();
  readonly repositories = this.repositoriesSignal.asReadonly();
  readonly selectedRepositoryName = this.selectedRepositoryNameSignal.asReadonly();

  readonly statusMessage = this.statusMessageSignal.asReadonly();
  readonly errorMessage = this.errorMessageSignal.asReadonly();
  private readonly streamingLogsSignal = signal<boolean>(false);
  private readonly activeLogStreamIdSignal = signal<string | null>(null);
  readonly streamingLogs = this.streamingLogsSignal.asReadonly();
  readonly activeLogStreamId = this.activeLogStreamIdSignal.asReadonly();

  readonly usingBrowserFake = computed(
    () => !this.runtime.isDesktopRuntime() && this.backend.isBrowserFake === true,
  );

  readonly runningContainerCount = computed(
    () => this.containersSignal().filter((c) => c.state === 'running').length,
  );

  readonly statsByContainerId = computed(() => {
    const map = new Map<string, ContainerStats>();
    for (const s of this.statsSignal()) {
      map.set(s.containerId, s);
    }
    return map;
  });

  readonly filteredContainers = computed(() => {
    const q = this.filterQuerySignal().trim().toLowerCase();
    const list = this.containersSignal();
    if (!q) {
      return list;
    }
    return list.filter(
      (c) =>
        c.name.toLowerCase().includes(q) ||
        c.image.toLowerCase().includes(q) ||
        c.state.toLowerCase().includes(q) ||
        (c.composeProject?.toLowerCase().includes(q) ?? false),
    );
  });

  readonly selectedContainer = computed(() => {
    const id = this.selectedContainerIdSignal();
    const list = this.filteredContainers();
    return list.find((c) => c.id === id) ?? list[0] ?? null;
  });

  readonly filteredImages = computed(() => {
    const q = this.filterQuerySignal().trim().toLowerCase();
    const list = this.imagesSignal();
    if (!q) {
      return list;
    }
    return list.filter(
      (img) =>
        img.repository.toLowerCase().includes(q) ||
        img.tag.toLowerCase().includes(q) ||
        img.id.toLowerCase().includes(q),
    );
  });

  readonly selectedImage = computed(() => {
    const id = this.selectedImageIdSignal();
    const list = this.filteredImages();
    return list.find((img) => img.id === id) ?? list[0] ?? null;
  });

  readonly composeRows = computed<readonly ComposeServiceRow[]>(() => {
    const q = this.filterQuerySignal().trim().toLowerCase();
    const rows: ComposeServiceRow[] = [];
    for (const proj of this.composeProjectsSignal()) {
      for (const svc of proj.services) {
        const source = svc.image ?? (svc.buildContext ? `build: ${svc.buildContext}` : '-');
        const row: ComposeServiceRow = {
          key: `${proj.filePath}::${svc.name}`,
          projectName: proj.name,
          filePath: proj.filePath,
          service: svc,
          source,
          portsText: svc.ports.join(', ') || '-',
          dependsOnText: svc.dependsOn.join(', ') || '-',
        };
        if (
          !q ||
          proj.name.toLowerCase().includes(q) ||
          svc.name.toLowerCase().includes(q) ||
          source.toLowerCase().includes(q)
        ) {
          rows.push(row);
        }
      }
    }
    return rows;
  });

  readonly selectedComposeRow = computed(() => {
    const key = this.selectedComposeKeySignal();
    const rows = this.composeRows();
    return rows.find((r) => r.key === key) ?? rows[0] ?? null;
  });

  readonly filteredVolumes = computed(() => {
    const q = this.filterQuerySignal().trim().toLowerCase();
    const list = this.volumesSignal();
    if (!q) {
      return list;
    }
    return list.filter(
      (v) =>
        v.name.toLowerCase().includes(q) ||
        v.driver.toLowerCase().includes(q) ||
        v.mountpoint.toLowerCase().includes(q),
    );
  });

  readonly selectedVolume = computed(() => {
    const name = this.selectedVolumeNameSignal();
    const list = this.filteredVolumes();
    return list.find((v) => v.name === name) ?? list[0] ?? null;
  });

  readonly filteredNetworks = computed(() => {
    const q = this.filterQuerySignal().trim().toLowerCase();
    const list = this.networksSignal();
    if (!q) {
      return list;
    }
    return list.filter(
      (n) => n.name.toLowerCase().includes(q) || n.driver.toLowerCase().includes(q),
    );
  });

  readonly selectedNetwork = computed(() => {
    const id = this.selectedNetworkIdSignal();
    const list = this.filteredNetworks();
    return list.find((n) => n.id === id) ?? list[0] ?? null;
  });

  readonly selectedRegistry = computed(() => {
    const id = this.selectedRegistryIdSignal();
    const list = this.registriesSignal();
    return list.find((r) => r.id === id) ?? list[0] ?? null;
  });

  readonly filteredRepositories = computed(() => {
    const q = this.filterQuerySignal().trim().toLowerCase();
    const list = this.repositoriesSignal();
    if (!q) {
      return list;
    }
    return list.filter(
      (repo) =>
        repo.name.toLowerCase().includes(q) ||
        repo.fullName.toLowerCase().includes(q) ||
        repo.tags.some((t) => t.name.toLowerCase().includes(q)),
    );
  });

  readonly selectedRepository = computed(() => {
    const name = this.selectedRepositoryNameSignal();
    const list = this.filteredRepositories();
    return list.find((r) => r.name === name) ?? list[0] ?? null;
  });

  readonly filteredLogLines = computed(() => {
    const raw = this.logsContentSignal();
    if (!raw) {
      return [];
    }
    const q = this.logsFilterSignal().trim().toLowerCase();
    const lines = raw.split(/\r?\n/);
    if (!q) {
      return lines;
    }
    return lines.filter((line) => line.toLowerCase().includes(q));
  });

  setActiveTab(tab: DockerTabId): void {
    this.activeTabSignal.set(tab);
  }

  setFilterQuery(query: string): void {
    this.filterQuerySignal.set(query);
  }

  clearFilter(): void {
    this.filterQuerySignal.set('');
  }

  selectContainer(containerId: string | null): void {
    this.selectedContainerIdSignal.set(containerId);
  }

  selectImage(imageId: string | null): void {
    this.selectedImageIdSignal.set(imageId);
  }

  selectComposeRow(key: string | null): void {
    this.selectedComposeKeySignal.set(key);
  }

  selectVolume(name: string | null): void {
    this.selectedVolumeNameSignal.set(name);
  }

  selectNetwork(id: string | null): void {
    this.selectedNetworkIdSignal.set(id);
  }

  setLogsFilter(query: string): void {
    this.logsFilterSignal.set(query);
  }

  closeLogs(): void {
    void this.stopLiveContainerLogs();
    this.logsOpenSignal.set(false);
  }

  async startLiveContainerLogs(containerId: string, tail = 200): Promise<void> {
    await this.stopLiveContainerLogs();
    const container = this.containersSignal().find((c) => c.id === containerId);
    this.logsContainerIdSignal.set(containerId);
    this.logsTitleSignal.set(
      container ? `Live Logs: ${container.name}` : `Live Logs: ${containerId}`,
    );
    this.logsContentSignal.set('');
    this.logsOpenSignal.set(true);
    this.errorMessageSignal.set(null);

    if (!this.backend.streamContainerLogs) {
      await this.openContainerLogs(containerId, tail);
      return;
    }

    const streamId = `docker-logs-${containerId}-${Date.now()}`;
    this.activeLogStreamIdSignal.set(streamId);
    this.streamingLogsSignal.set(true);
    try {
      await this.backend.streamContainerLogs(containerId, tail, true, streamId, (ev) => {
        if (ev.kind === 'stdout' || ev.kind === 'stderr') {
          this.logsContentSignal.update((prev) => {
            const next = prev ? `${prev}\n${ev.line}` : ev.line;
            const lines = next.split('\n');
            return lines.length > 2000 ? lines.slice(-2000).join('\n') : next;
          });
        } else if (ev.kind === 'error') {
          this.errorMessageSignal.set(ev.message);
        }
      });
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    } finally {
      if (this.activeLogStreamIdSignal() === streamId) {
        this.streamingLogsSignal.set(false);
        this.activeLogStreamIdSignal.set(null);
      }
    }
  }

  async stopLiveContainerLogs(): Promise<void> {
    const sid = this.activeLogStreamIdSignal();
    this.streamingLogsSignal.set(false);
    this.activeLogStreamIdSignal.set(null);
    if (sid && this.backend.cancelStream) {
      try {
        await this.backend.cancelStream(sid);
      } catch {
        // Stream already exited.
      }
    }
  }

  async initialize(workspaceRoot?: string): Promise<void> {
    await this.refreshAll(workspaceRoot);
  }

  async retryDaemon(workspaceRoot?: string): Promise<void> {
    this.statusMessageSignal.set('Retrying Docker daemon connection...');
    await this.refreshAll(workspaceRoot);
  }

  async toggleSimulatedOffline(): Promise<void> {
    if (this.injectedBackend !== null) {
      return;
    }
    this.fallbackBackend.setSimulatedOffline(!this.fallbackBackend.isSimulatedOffline());
    await this.refreshAll();
  }

  async refreshAll(workspaceRoot?: string): Promise<void> {
    this.loadingSignal.set(true);
    this.errorMessageSignal.set(null);

    try {
      const [status, compose, registries] = await Promise.all([
        this.backend.getDaemonStatus(),
        this.backend.listComposeProjects(workspaceRoot),
        this.backend.listRegistries(),
      ]);
      this.daemonStatusSignal.set(status);
      this.composeProjectsSignal.set(compose);
      this.registriesSignal.set(registries);

      if (status.available) {
        const [containers, stats, images, volumes, networks] = await Promise.all([
          this.backend.listContainers(true),
          this.backend.getContainerStats(),
          this.backend.listImages(),
          this.backend.listVolumes(),
          this.backend.listNetworks(),
        ]);
        this.containersSignal.set(containers);
        this.statsSignal.set(stats);
        this.imagesSignal.set(images);
        this.volumesSignal.set(volumes);
        this.networksSignal.set(networks);
        this.statusMessageSignal.set(
          `${getDaemonRuntimeLabel(status.runtime)} ready - ${containers.length} containers, ${images.length} images`,
        );
      } else {
        this.containersSignal.set([]);
        this.statsSignal.set([]);
        this.imagesSignal.set([]);
        this.volumesSignal.set([]);
        this.networksSignal.set([]);
        this.statusMessageSignal.set('Docker daemon offline');
      }

      const activeReg = this.selectedRegistry();
      if (activeReg) {
        this.selectedRegistryIdSignal.set(activeReg.id);
        await this.refreshRegistryRepositories(activeReg.id);
      } else {
        this.repositoriesSignal.set([]);
      }
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    } finally {
      this.loadingSignal.set(false);
    }
  }

  async performContainerAction(
    containerId: string,
    action: ContainerAction,
    force = false,
  ): Promise<void> {
    this.errorMessageSignal.set(null);
    try {
      const msg = await this.backend.performContainerAction(containerId, action, force);
      this.statusMessageSignal.set(msg);
      const [containers, stats] = await Promise.all([
        this.backend.listContainers(true),
        this.backend.getContainerStats(),
      ]);
      this.containersSignal.set(containers);
      this.statsSignal.set(stats);
      if (this.logsOpenSignal() && this.logsContainerIdSignal() === containerId) {
        await this.openContainerLogs(containerId);
      }
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    }
  }

  async openContainerLogs(containerId: string, tail = 200): Promise<void> {
    this.errorMessageSignal.set(null);
    const container = this.containersSignal().find((c) => c.id === containerId);
    try {
      const logs = await this.backend.getContainerLogs(containerId, tail);
      this.logsContainerIdSignal.set(containerId);
      this.logsTitleSignal.set(container ? `Logs: ${container.name}` : `Logs: ${containerId}`);
      this.logsContentSignal.set(logs);
      this.logsOpenSignal.set(true);
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    }
  }

  async buildExecShellRequest(
    container: ContainerInfo,
    shell = '/bin/sh',
  ): Promise<DockerExecShellRequest> {
    const commandArgs = await this.backend.buildExecShellArgs(container.id, shell);
    this.statusMessageSignal.set(`Opening ${shell} in container ${container.name}`);
    return {
      containerId: container.id,
      containerName: container.name,
      shell,
      commandArgs,
    };
  }

  async pullImage(imageRef: string): Promise<void> {
    this.errorMessageSignal.set(null);
    this.statusMessageSignal.set(`Pulling ${imageRef}...`);
    try {
      const msg = await this.backend.pullImage(imageRef, (ev: DockerStreamEvent) => {
        if (ev.kind === 'stdout' || ev.kind === 'stderr') {
          this.statusMessageSignal.set(ev.line);
        } else if (ev.kind === 'progress') {
          this.statusMessageSignal.set(ev.message);
        }
      });
      this.statusMessageSignal.set(msg || `Pulled ${imageRef}`);
      this.imagesSignal.set(await this.backend.listImages());
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    }
  }

  async buildImage(dockerfilePath: string, contextDir: string, tag: string): Promise<void> {
    if (!this.backend.buildImage) {
      this.errorMessageSignal.set('Image build is only available in desktop mode.');
      return;
    }
    this.errorMessageSignal.set(null);
    this.logsContainerIdSignal.set(null);
    this.logsTitleSignal.set(`Build: ${tag}`);
    this.logsContentSignal.set('');
    this.logsOpenSignal.set(true);
    try {
      const msg = await this.backend.buildImage(dockerfilePath, contextDir, tag, (ev) => {
        if (ev.kind === 'stdout' || ev.kind === 'stderr') {
          this.logsContentSignal.update((prev) => (prev ? `${prev}\n${ev.line}` : ev.line));
        }
      });
      this.statusMessageSignal.set(`Built image ${tag}`);
      if (!this.logsContentSignal() && msg) {
        this.logsContentSignal.set(msg);
      }
      this.imagesSignal.set(await this.backend.listImages());
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    }
  }

  async runContainerFromImage(request: ContainerRunRequest): Promise<void> {
    if (!this.backend.runContainer) {
      this.errorMessageSignal.set('Launching containers requires the desktop Docker runtime.');
      return;
    }
    this.errorMessageSignal.set(null);
    try {
      const id = await this.backend.runContainer(request);
      this.statusMessageSignal.set(`Started container ${id.trim().slice(0, 12) || request.image}`);
      const [containers, stats] = await Promise.all([
        this.backend.listContainers(true),
        this.backend.getContainerStats(),
      ]);
      this.containersSignal.set(containers);
      this.statsSignal.set(stats);
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    }
  }

  async removeImage(imageId: string, force = false): Promise<void> {
    this.errorMessageSignal.set(null);
    try {
      const msg = await this.backend.removeImage(imageId, force);
      this.statusMessageSignal.set(msg);
      this.imagesSignal.set(await this.backend.listImages());
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    }
  }

  async pruneImages(): Promise<void> {
    this.errorMessageSignal.set(null);
    try {
      const msg = await this.backend.pruneImages();
      this.statusMessageSignal.set(msg);
      this.imagesSignal.set(await this.backend.listImages());
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    }
  }

  async removeVolume(name: string): Promise<void> {
    this.errorMessageSignal.set(null);
    try {
      const msg = await this.backend.removeVolume(name);
      this.statusMessageSignal.set(msg);
      this.volumesSignal.set(await this.backend.listVolumes());
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    }
  }

  async removeNetwork(idOrName: string): Promise<void> {
    this.errorMessageSignal.set(null);
    try {
      const msg = await this.backend.removeNetwork(idOrName);
      this.statusMessageSignal.set(msg);
      this.networksSignal.set(await this.backend.listNetworks());
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    }
  }

  async runComposeAction(filePath: string, action: ComposeAction, service?: string): Promise<void> {
    this.errorMessageSignal.set(null);
    try {
      const result = await this.backend.runComposeAction(filePath, action, service);
      if (action === 'logs') {
        this.logsContainerIdSignal.set(null);
        this.logsTitleSignal.set(service ? `Compose Logs: ${service}` : 'Compose Logs');
        this.logsContentSignal.set(result);
        this.logsOpenSignal.set(true);
      } else {
        this.statusMessageSignal.set(result);
        const [containers, stats] = await Promise.all([
          this.backend.listContainers(true),
          this.backend.getContainerStats(),
        ]);
        this.containersSignal.set(containers);
        this.statsSignal.set(stats);
      }
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    }
  }

  async selectRegistry(registryId: string): Promise<void> {
    this.selectedRegistryIdSignal.set(registryId);
    this.selectedRepositoryNameSignal.set(null);
    await this.refreshRegistryRepositories(registryId);
  }

  selectRepository(repoName: string | null): void {
    this.selectedRepositoryNameSignal.set(repoName);
  }

  async refreshRegistryRepositories(registryId?: string): Promise<void> {
    const id = registryId ?? this.selectedRegistry()?.id;
    if (!id) {
      this.repositoriesSignal.set([]);
      return;
    }
    this.errorMessageSignal.set(null);
    try {
      const repos = await this.backend.browseRegistryRepositories(id);
      this.repositoriesSignal.set(repos);
      if (repos.length > 0) {
        const current = this.selectedRepositoryNameSignal();
        if (!current || !repos.some((r) => r.name === current)) {
          this.selectedRepositoryNameSignal.set(repos[0].name);
        }
      } else {
        this.selectedRepositoryNameSignal.set(null);
      }
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    }
  }

  async upsertRegistry(registry: RegistryConfig): Promise<void> {
    this.errorMessageSignal.set(null);
    try {
      const next = await this.backend.saveRegistry(registry);
      this.registriesSignal.set(next);
      this.selectedRegistryIdSignal.set(registry.id);
      await this.refreshRegistryRepositories(registry.id);
      this.statusMessageSignal.set(`Saved registry '${registry.name}'`);
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    }
  }

  async removeRegistry(registryId: string): Promise<void> {
    this.errorMessageSignal.set(null);
    try {
      const next = await this.backend.removeRegistry(registryId);
      this.registriesSignal.set(next);
      const fallback = next[0] ?? null;
      this.selectedRegistryIdSignal.set(fallback?.id ?? null);
      if (fallback) {
        await this.refreshRegistryRepositories(fallback.id);
      } else {
        this.repositoriesSignal.set([]);
        this.selectedRepositoryNameSignal.set(null);
      }
      this.statusMessageSignal.set('Removed registry configuration');
    } catch (err) {
      this.errorMessageSignal.set(this.formatError(err));
    }
  }

  private formatError(err: unknown): string {
    if (err instanceof Error) {
      return err.message;
    }
    return String(err);
  }
}
