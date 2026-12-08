import { Injectable, computed, inject, signal } from '@angular/core';
import { DesktopRuntimeService } from '@dev-commander/ui-kit';
import {
  ComposeAction,
  ComposeProject,
  ComposeService,
  ContainerAction,
  ContainerInfo,
  ContainerRunRequest,
  ContainerStats,
  DOCKER_BACKEND_API,
  DaemonRuntime,
  DaemonStatus,
  DockerBackendApi,
  DockerExecShellRequest,
  DockerStreamEvent,
  DockerTabId,
  ImageInfo,
  NetworkInfo,
  RegistryConfig,
  RegistryKind,
  RegistryRepository,
  VolumeInfo,
} from './docker.models';

export interface ComposeServiceRow {
  readonly key: string;
  readonly projectName: string;
  readonly filePath: string;
  readonly service: ComposeService;
  readonly source: string;
  readonly portsText: string;
  readonly dependsOnText: string;
}

export function getDaemonRuntimeLabel(runtime: DaemonRuntime): string {
  switch (runtime) {
    case 'dockerDesktop':
      return 'Docker Desktop';
    case 'orbStack':
      return 'OrbStack';
    case 'colima':
      return 'Colima';
    case 'podman':
      return 'Podman';
    case 'nativeDocker':
      return 'Docker Engine';
    case 'unavailable':
      return 'Offline';
  }
}

export function getRegistryKindLabel(kind: RegistryKind): string {
  switch (kind) {
    case 'dockerHub':
      return 'Docker Hub';
    case 'ghcr':
      return 'GitHub (ghcr.io)';
    case 'gitLab':
      return 'GitLab Registry';
    case 'private':
      return 'Private Registry';
  }
}

export function defaultRegistryUrl(kind: RegistryKind): string {
  switch (kind) {
    case 'dockerHub':
      return 'https://registry-1.docker.io';
    case 'ghcr':
      return 'https://ghcr.io';
    case 'gitLab':
      return 'https://registry.gitlab.com';
    case 'private':
      return 'https://registry.local:5000';
  }
}

/**
 * In-memory browser fallback backend so `pnpm start` and Vitest run without a Tauri/Docker daemon.
 */
export class BrowserDockerBackendFake implements DockerBackendApi {
  readonly isBrowserFake: boolean = true;
  private simulatedOffline = false;
  private containers: ContainerInfo[] = [
    {
      id: 'a1b2c3d4e5f67890abcdef1234567890',
      shortId: 'a1b2c3d4e5f6',
      name: 'dc-postgres',
      image: 'postgres:16-alpine',
      state: 'running',
      status: 'Up 3 hours',
      ports: ['0.0.0.0:5432->5432/tcp'],
      createdAt: '2026-12-04 08:15:00',
      composeProject: 'dev-commander',
      composeService: 'postgres',
    },
    {
      id: 'b2c3d4e5f67890abcdef123456789011',
      shortId: 'b2c3d4e5f678',
      name: 'dc-redis',
      image: 'redis:7-alpine',
      state: 'running',
      status: 'Up 3 hours',
      ports: ['0.0.0.0:6379->6379/tcp'],
      createdAt: '2026-12-04 08:15:02',
      composeProject: 'dev-commander',
      composeService: 'redis',
    },
    {
      id: 'c3d4e5f67890abcdef12345678901122',
      shortId: 'c3d4e5f67890',
      name: 'dc-api',
      image: 'dev-commander/api:local',
      state: 'running',
      status: 'Up 42 minutes',
      ports: ['0.0.0.0:3000->3000/tcp', '0.0.0.0:9229->9229/tcp'],
      createdAt: '2026-12-04 10:30:00',
      composeProject: 'dev-commander',
      composeService: 'api',
    },
    {
      id: 'd4e5f67890abcdef1234567890112233',
      shortId: 'd4e5f67890ab',
      name: 'dc-worker',
      image: 'dev-commander/worker:local',
      state: 'paused',
      status: 'Up 1 hour (Paused)',
      ports: [],
      createdAt: '2026-12-04 10:00:00',
      composeProject: 'dev-commander',
      composeService: 'worker',
    },
    {
      id: 'e5f67890abcdef123456789011223344',
      shortId: 'e5f67890abcd',
      name: 'dc-migrations',
      image: 'dev-commander/api:local',
      state: 'exited',
      status: 'Exited (0) 41 minutes ago',
      ports: [],
      createdAt: '2026-12-04 10:31:00',
      composeProject: 'dev-commander',
      composeService: null,
    },
  ];

  private readonly logsByContainer = new Map<string, string[]>([
    [
      'a1b2c3d4e5f67890abcdef1234567890',
      [
        '2026-12-04 08:15:01.102 UTC [1] LOG:  starting PostgreSQL 16.4 on aarch64-unknown-linux-musl',
        '2026-12-04 08:15:01.184 UTC [1] LOG:  listening on IPv4 address "0.0.0.0", port 5432',
        '2026-12-04 08:15:01.249 UTC [1] LOG:  database system is ready to accept connections',
      ],
    ],
    [
      'b2c3d4e5f67890abcdef123456789011',
      [
        '1:C 04 Dec 2026 08:15:02.011 # oO0OoO0OoO0Oo Redis is starting oO0OoO0OoO0Oo',
        '1:M 04 Dec 2026 08:15:02.044 * Ready to accept connections tcp',
      ],
    ],
    [
      'c3d4e5f67890abcdef12345678901122',
      [
        '[10:30:01] INFO  dc-api: listening on http://0.0.0.0:3000',
        '[10:30:02] INFO  dc-api: connected to postgres:5432 and redis:6379',
        '[10:42:18] INFO  GET /api/health 200 1.4ms',
      ],
    ],
  ]);

  private images: ImageInfo[] = [
    {
      id: 'sha256:11a2b3c4d5e6',
      repository: 'postgres',
      tag: '16-alpine',
      size: '242MB',
      createdSince: '2 weeks ago',
      digest: 'sha256:9f84b3c12e88',
    },
    {
      id: 'sha256:22b3c4d5e6f7',
      repository: 'redis',
      tag: '7-alpine',
      size: '41.2MB',
      createdSince: '3 weeks ago',
      digest: 'sha256:4c21a9e77d01',
    },
    {
      id: 'sha256:33c4d5e6f7a8',
      repository: 'dev-commander/api',
      tag: 'local',
      size: '168MB',
      createdSince: '45 minutes ago',
      digest: null,
    },
    {
      id: 'sha256:44d5e6f7a8b9',
      repository: 'ghcr.io/krocon/dev-commander',
      tag: '0.1.0',
      size: '194MB',
      createdSince: '3 days ago',
      digest: 'sha256:a77c551109ee',
    },
    {
      id: 'sha256:55e6f7a8b9c0',
      repository: '<none>',
      tag: '<none>',
      size: '28.5MB',
      createdSince: '6 days ago',
      digest: null,
    },
  ];

  private volumes: VolumeInfo[] = [
    {
      name: 'dc_pgdata',
      driver: 'local',
      mountpoint: '/var/lib/docker/volumes/dc_pgdata/_data',
      scope: 'local',
    },
    {
      name: 'dc_redis_cache',
      driver: 'local',
      mountpoint: '/var/lib/docker/volumes/dc_redis_cache/_data',
      scope: 'local',
    },
    {
      name: 'dc_cargo_target',
      driver: 'local',
      mountpoint: '/var/lib/docker/volumes/dc_cargo_target/_data',
      scope: 'local',
    },
  ];

  private networks: NetworkInfo[] = [
    {
      id: 'net-bridge-001',
      name: 'bridge',
      driver: 'bridge',
      scope: 'local',
      internal: false,
    },
    {
      id: 'net-dc-def-002',
      name: 'dev-commander_default',
      driver: 'bridge',
      scope: 'local',
      internal: false,
    },
    {
      id: 'net-dc-int-003',
      name: 'dev-commander_internal',
      driver: 'bridge',
      scope: 'local',
      internal: true,
    },
  ];

  private readonly composeProjects: readonly ComposeProject[] = [
    {
      name: 'dev-commander',
      filePath: '/workspace/dev-commander/compose.yaml',
      services: [
        {
          name: 'api',
          image: null,
          buildContext: './apps/api',
          ports: ['3000:3000', '9229:9229'],
          lineNumber: 4,
          containerName: 'dc-api',
          dependsOn: ['postgres', 'redis'],
        },
        {
          name: 'postgres',
          image: 'postgres:16-alpine',
          buildContext: null,
          ports: ['5432:5432'],
          lineNumber: 15,
          containerName: 'dc-postgres',
          dependsOn: [],
        },
        {
          name: 'redis',
          image: 'redis:7-alpine',
          buildContext: null,
          ports: ['6379:6379'],
          lineNumber: 22,
          containerName: 'dc-redis',
          dependsOn: [],
        },
        {
          name: 'worker',
          image: null,
          buildContext: './apps/worker',
          ports: [],
          lineNumber: 28,
          containerName: 'dc-worker',
          dependsOn: ['postgres', 'redis'],
        },
      ],
    },
  ];

  private registries: RegistryConfig[] = [
    {
      id: 'reg-dockerhub',
      name: 'Docker Hub',
      kind: 'dockerHub',
      url: 'https://registry-1.docker.io',
      username: 'krocon',
      namespace: 'library',
      enabled: true,
    },
    {
      id: 'reg-ghcr',
      name: 'GitHub Container Registry',
      kind: 'ghcr',
      url: 'https://ghcr.io',
      username: 'krocon',
      namespace: 'krocon',
      enabled: true,
    },
    {
      id: 'reg-gitlab',
      name: 'GitLab Registry',
      kind: 'gitLab',
      url: 'https://registry.gitlab.com',
      username: 'krocon',
      namespace: 'krocon/infra',
      enabled: true,
    },
  ];

  private readonly repositoriesByRegistry = new Map<string, readonly RegistryRepository[]>([
    [
      'reg-dockerhub',
      [
        {
          registryId: 'reg-dockerhub',
          name: 'library/postgres',
          fullName: 'library/postgres',
          tags: [
            {
              name: '16-alpine',
              digest: 'sha256:9f84b3c12e88',
              sizeBytes: 91_200_000,
              pushedAt: '2026-11-22T14:10:00Z',
            },
            {
              name: '17-alpine',
              digest: 'sha256:31aa74108c99',
              sizeBytes: 94_800_000,
              pushedAt: '2026-12-01T09:05:00Z',
            },
          ],
        },
        {
          registryId: 'reg-dockerhub',
          name: 'library/redis',
          fullName: 'library/redis',
          tags: [
            {
              name: '7-alpine',
              digest: 'sha256:4c21a9e77d01',
              sizeBytes: 41_200_000,
              pushedAt: '2026-11-18T11:20:00Z',
            },
            {
              name: 'latest',
              digest: 'sha256:88ef1120aa44',
              sizeBytes: 43_100_000,
              pushedAt: '2026-12-03T16:40:00Z',
            },
          ],
        },
      ],
    ],
    [
      'reg-ghcr',
      [
        {
          registryId: 'reg-ghcr',
          name: 'krocon/dev-commander',
          fullName: 'ghcr.io/krocon/dev-commander',
          tags: [
            {
              name: 'latest',
              digest: 'sha256:a77c551109ee',
              sizeBytes: 194_000_000,
              pushedAt: '2026-12-04T07:30:00Z',
            },
            {
              name: '0.1.0',
              digest: 'sha256:b66d440098dd',
              sizeBytes: 192_400_000,
              pushedAt: '2026-12-01T18:00:00Z',
            },
          ],
        },
        {
          registryId: 'reg-ghcr',
          name: 'krocon/dev-commander-lsp',
          fullName: 'ghcr.io/krocon/dev-commander-lsp',
          tags: [
            {
              name: '0.1.0',
              digest: 'sha256:cc12dd34ee56',
              sizeBytes: 112_500_000,
              pushedAt: '2026-12-02T12:15:00Z',
            },
          ],
        },
      ],
    ],
    [
      'reg-gitlab',
      [
        {
          registryId: 'reg-gitlab',
          name: 'krocon/infra/build-runner',
          fullName: 'registry.gitlab.com/krocon/infra/build-runner',
          tags: [
            {
              name: 'rust-1.85',
              digest: 'sha256:77ab88cd99ef',
              sizeBytes: 420_000_000,
              pushedAt: '2026-11-28T20:00:00Z',
            },
          ],
        },
      ],
    ],
  ]);

  setSimulatedOffline(offline: boolean): void {
    this.simulatedOffline = offline;
  }

  isSimulatedOffline(): boolean {
    return this.simulatedOffline;
  }

  async getDaemonStatus(): Promise<DaemonStatus> {
    if (this.simulatedOffline) {
      return {
        available: false,
        runtime: 'unavailable',
        socketPath: null,
        version: null,
        message:
          'No local Docker or Podman daemon detected. Start Docker Desktop, OrbStack, Colima, or Podman and click Retry.',
      };
    }
    return {
      available: true,
      runtime: 'orbStack',
      socketPath: '~/.orbstack/run/docker.sock',
      version: '27.4.1',
      message: 'Connected to OrbStack (browser preview mode)',
    };
  }

  async listContainers(includeAll = true): Promise<readonly ContainerInfo[]> {
    if (this.simulatedOffline) {
      return [];
    }
    return includeAll ? [...this.containers] : this.containers.filter((c) => c.state === 'running');
  }

  async performContainerAction(containerId: string, action: ContainerAction): Promise<string> {
    if (this.simulatedOffline) {
      throw new Error('Docker daemon is offline. Start your runtime and click Retry.');
    }
    const target = this.containers.find((c) => c.id === containerId || c.shortId === containerId);
    if (!target) {
      throw new Error(`Container not found: ${containerId}`);
    }

    if (action === 'remove') {
      this.containers = this.containers.filter((c) => c.id !== target.id);
      return `Removed container ${target.name}`;
    }

    const nextState: ContainerInfo['state'] =
      action === 'start' || action === 'restart' || action === 'unpause'
        ? 'running'
        : action === 'pause'
          ? 'paused'
          : 'exited';
    const nextStatus =
      nextState === 'running'
        ? 'Up Less than a second'
        : nextState === 'paused'
          ? 'Up (Paused)'
          : 'Exited (0) Just now';

    this.containers = this.containers.map((c) =>
      c.id === target.id ? { ...c, state: nextState, status: nextStatus } : c,
    );

    const existingLogs = this.logsByContainer.get(target.id) ?? [];
    this.logsByContainer.set(target.id, [
      ...existingLogs,
      `[${new Date().toISOString()}] IDE action '${action}' executed on ${target.name}`,
    ]);
    return `${action} completed for ${target.name}`;
  }

  async getContainerLogs(containerId: string, tail = 200): Promise<string> {
    if (this.simulatedOffline) {
      return '';
    }
    const lines = this.logsByContainer.get(containerId) ?? [
      `No logs captured yet for container ${containerId.slice(0, 12)}.`,
    ];
    return lines.slice(-tail).join('\n');
  }

  async getContainerStats(): Promise<readonly ContainerStats[]> {
    if (this.simulatedOffline) {
      return [];
    }
    return this.containers
      .filter((c) => c.state === 'running')
      .map((c, idx) => ({
        containerId: c.id,
        name: c.name,
        cpuPercent: Number((0.4 + idx * 1.15).toFixed(2)),
        memUsage: `${38 + idx * 24}MiB / 8GiB`,
        memPercent: Number((0.48 + idx * 0.31).toFixed(2)),
        netIo: `${(idx + 1) * 1.4}MB / ${(idx + 1) * 0.6}MB`,
        blockIo: `${(idx + 1) * 4.2}MB / ${(idx + 1) * 1.1}MB`,
        pids: 8 + idx * 5,
      }));
  }

  async buildExecShellArgs(containerId: string, shell = '/bin/sh'): Promise<readonly string[]> {
    return ['exec', '-it', containerId, shell];
  }

  async listImages(): Promise<readonly ImageInfo[]> {
    return this.simulatedOffline ? [] : [...this.images];
  }

  async pullImage(imageRef: string): Promise<string> {
    if (this.simulatedOffline) {
      throw new Error('Docker daemon is offline.');
    }
    const trimmed = imageRef.trim();
    if (!trimmed) {
      throw new Error('Image reference must not be empty');
    }
    const colon = trimmed.lastIndexOf(':');
    const repository = colon > 0 ? trimmed.slice(0, colon) : trimmed;
    const tag = colon > 0 ? trimmed.slice(colon + 1) : 'latest';
    const nextImg: ImageInfo = {
      id: `sha256:${Math.random().toString(16).slice(2, 14)}`,
      repository,
      tag,
      size: '84.6MB',
      createdSince: 'Just now',
      digest: null,
    };
    this.images = [
      nextImg,
      ...this.images.filter((img) => !(img.repository === repository && img.tag === tag)),
    ];
    return `Pulled ${repository}:${tag}`;
  }

  async removeImage(imageId: string): Promise<string> {
    this.images = this.images.filter((img) => img.id !== imageId);
    return `Removed image ${imageId}`;
  }

  async pruneImages(): Promise<string> {
    const before = this.images.length;
    this.images = this.images.filter((img) => img.repository !== '<none>');
    const removed = before - this.images.length;
    return removed > 0 ? `Pruned ${removed} dangling image(s)` : 'No dangling images to prune';
  }

  async listVolumes(): Promise<readonly VolumeInfo[]> {
    return this.simulatedOffline ? [] : [...this.volumes];
  }

  async removeVolume(name: string): Promise<string> {
    this.volumes = this.volumes.filter((v) => v.name !== name);
    return `Removed volume ${name}`;
  }

  async listNetworks(): Promise<readonly NetworkInfo[]> {
    return this.simulatedOffline ? [] : [...this.networks];
  }

  async removeNetwork(idOrName: string): Promise<string> {
    this.networks = this.networks.filter((n) => n.id !== idOrName && n.name !== idOrName);
    return `Removed network ${idOrName}`;
  }

  async listComposeProjects(): Promise<readonly ComposeProject[]> {
    return [...this.composeProjects];
  }

  async runComposeAction(
    filePath: string,
    action: ComposeAction,
    service?: string,
  ): Promise<string> {
    if (this.simulatedOffline) {
      throw new Error('Docker daemon is offline. Start your runtime and click Retry.');
    }
    const target = service ? `service '${service}'` : 'all services';
    if (action === 'up' || action === 'restart') {
      this.containers = this.containers.map((c) =>
        !service || c.composeService === service
          ? { ...c, state: 'running', status: 'Up Just now' }
          : c,
      );
    } else if (action === 'down') {
      this.containers = this.containers.map((c) =>
        !service || c.composeService === service
          ? { ...c, state: 'exited', status: 'Exited (0) Just now' }
          : c,
      );
    } else if (action === 'logs') {
      return `[compose] Showing recent logs for ${target} (${filePath})\n[api] Listening on :3000\n[postgres] Ready to accept connections`;
    }
    return `Compose ${action} completed for ${target}`;
  }

  async listRegistries(): Promise<readonly RegistryConfig[]> {
    return [...this.registries];
  }

  async saveRegistry(registry: RegistryConfig): Promise<readonly RegistryConfig[]> {
    const exists = this.registries.some((r) => r.id === registry.id);
    this.registries = exists
      ? this.registries.map((r) => (r.id === registry.id ? registry : r))
      : [...this.registries, registry];
    if (!this.repositoriesByRegistry.has(registry.id)) {
      const host = registry.url.replace(/^https?:\/\//, '').replace(/\/.*$/, '');
      const ns = registry.namespace?.trim() || registry.username?.trim() || 'team';
      this.repositoriesByRegistry.set(registry.id, [
        {
          registryId: registry.id,
          name: `${ns}/service`,
          fullName: registry.kind === 'dockerHub' ? `${ns}/service` : `${host}/${ns}/service`,
          tags: [
            {
              name: 'latest',
              digest: 'sha256:1234abcd5678',
              sizeBytes: 68_000_000,
              pushedAt: new Date().toISOString(),
            },
          ],
        },
      ]);
    }
    return [...this.registries];
  }

  async removeRegistry(registryId: string): Promise<readonly RegistryConfig[]> {
    this.registries = this.registries.filter((r) => r.id !== registryId);
    this.repositoriesByRegistry.delete(registryId);
    return [...this.registries];
  }

  async browseRegistryRepositories(registryId: string): Promise<readonly RegistryRepository[]> {
    return [...(this.repositoriesByRegistry.get(registryId) ?? [])];
  }
}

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
