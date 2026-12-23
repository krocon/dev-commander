import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import { DataGridComponent, DcIconComponent } from '@dev-commander/ui-kit';
import {
  ColumnDef,
  SelectionModel,
  TableFactory,
  TableModelIf,
  TableOptions,
  px100,
  px120,
  px140,
  px160,
  px180,
  px200,
  px220,
  px70,
  px80,
  px90,
} from '@guiexpert/table';
import {
  ComposeAction,
  ContainerAction,
  DockerComposeOpenFileEvent,
  DockerExecShellRequest,
  DockerTabId,
  RegistryConfig,
  RegistryKind,
} from './docker.models';
import {
  DockerService,
  defaultRegistryUrl,
  getDaemonRuntimeLabel,
  getRegistryKindLabel,
} from './docker.service';

interface RegistryFormState {
  readonly mode: 'add' | 'edit';
  readonly id: string;
  readonly name: string;
  readonly kind: RegistryKind;
  readonly url: string;
  readonly username: string;
  readonly namespace: string;
}

interface DockerTabDescriptor {
  readonly id: DockerTabId;
  readonly label: string;
}

const DOCKER_TABS: readonly DockerTabDescriptor[] = [
  { id: 'containers', label: 'Containers' },
  { id: 'images', label: 'Images' },
  { id: 'compose', label: 'Compose' },
  { id: 'volumes', label: 'Volumes' },
  { id: 'networks', label: 'Networks' },
  { id: 'registries', label: 'Registry Explorer' },
];

const REGISTRY_KIND_OPTIONS: readonly { readonly value: RegistryKind; readonly label: string }[] = [
  { value: 'dockerHub', label: 'Docker Hub' },
  { value: 'ghcr', label: 'GitHub Container Registry (ghcr.io)' },
  { value: 'gitLab', label: 'GitLab Registry' },
  { value: 'private', label: 'Private Registry' },
];

function formatBytes(sizeBytes: number | null): string {
  if (sizeBytes === null || sizeBytes <= 0) {
    return '-';
  }
  const mb = sizeBytes / (1024 * 1024);
  if (mb >= 1024) {
    return `${(mb / 1024).toFixed(2)} GB`;
  }
  return `${mb.toFixed(1)} MB`;
}

@Component({
  selector: 'dc-docker-explorer',
  imports: [DataGridComponent, DcIconComponent],
  host: {
    class: 'dc-docker-explorer-host',
  },
  templateUrl: './docker-explorer.component.html',
  styleUrl: './docker-explorer.component.css',
})
export class DockerExplorerComponent {
  readonly docker = inject(DockerService);

  readonly autoInitialize = input<boolean>(true);
  readonly workspaceRoot = input<string | undefined>(undefined);

  readonly execShellRequested = output<DockerExecShellRequest>();
  readonly composeFileOpened = output<DockerComposeOpenFileEvent>();

  readonly tabs = DOCKER_TABS;
  readonly registryKindOptions = REGISTRY_KIND_OPTIONS;

  readonly pullFormOpen = signal<boolean>(false);
  readonly pullImageInput = signal<string>('');
  readonly buildFormOpen = signal<boolean>(false);
  readonly buildDockerfileInput = signal<string>('Dockerfile');
  readonly buildTagInput = signal<string>('app:local');
  readonly registryForm = signal<RegistryFormState | null>(null);
  readonly selectedTagName = signal<string | null>(null);

  readonly daemonStatus = this.docker.daemonStatus;
  readonly activeTab = this.docker.activeTab;
  readonly filteredContainers = this.docker.filteredContainers;
  readonly selectedContainer = this.docker.selectedContainer;
  readonly filteredImages = this.docker.filteredImages;
  readonly selectedImage = this.docker.selectedImage;
  readonly composeRows = this.docker.composeRows;
  readonly selectedComposeRow = this.docker.selectedComposeRow;
  readonly filteredVolumes = this.docker.filteredVolumes;
  readonly selectedVolume = this.docker.selectedVolume;
  readonly filteredNetworks = this.docker.filteredNetworks;
  readonly selectedNetwork = this.docker.selectedNetwork;
  readonly registries = this.docker.registries;
  readonly selectedRegistry = this.docker.selectedRegistry;
  readonly filteredRepositories = this.docker.filteredRepositories;
  readonly selectedRepository = this.docker.selectedRepository;

  readonly runtimeLabel = computed(() => getDaemonRuntimeLabel(this.daemonStatus().runtime));

  readonly canStartSelected = computed(() => {
    const c = this.selectedContainer();
    return Boolean(c && c.state !== 'running');
  });

  readonly canStopSelected = computed(() => {
    const c = this.selectedContainer();
    return Boolean(c && (c.state === 'running' || c.state === 'paused'));
  });

  readonly filteredLogText = computed(() => {
    const lines = this.docker.filteredLogLines();
    return lines.length > 0 ? lines.join('\n') : 'No matching log lines.';
  });

  readonly selectedTagRef = computed(() => {
    const repo = this.selectedRepository();
    if (!repo || repo.tags.length === 0) {
      return null;
    }
    const tag = this.selectedTagName() ?? repo.tags[0].name;
    return `${repo.fullName}:${tag}`;
  });

  readonly containersTableOptions = this.createRowSelectionOptions((rowIndex) => {
    const row = this.filteredContainers()[rowIndex];
    if (row) {
      this.docker.selectContainer(row.id);
    }
  });

  readonly imagesTableOptions = this.createRowSelectionOptions((rowIndex) => {
    const row = this.filteredImages()[rowIndex];
    if (row) {
      this.docker.selectImage(row.id);
    }
  });

  readonly composeTableOptions = this.createRowSelectionOptions((rowIndex) => {
    const row = this.composeRows()[rowIndex];
    if (row) {
      this.docker.selectComposeRow(row.key);
    }
  });

  readonly volumesTableOptions = this.createRowSelectionOptions((rowIndex) => {
    const row = this.filteredVolumes()[rowIndex];
    if (row) {
      this.docker.selectVolume(row.name);
    }
  });

  readonly networksTableOptions = this.createRowSelectionOptions((rowIndex) => {
    const row = this.filteredNetworks()[rowIndex];
    if (row) {
      this.docker.selectNetwork(row.id);
    }
  });

  readonly registryTagsTableOptions = this.createRowSelectionOptions((rowIndex) => {
    const repo = this.selectedRepository();
    const tag = repo?.tags[rowIndex];
    if (tag) {
      this.selectedTagName.set(tag.name);
    }
  });

  readonly containersTableModel = computed<TableModelIf>(() => {
    const statsMap = this.docker.statsByContainerId();
    const rows = this.filteredContainers().map((c) => {
      const stat = statsMap.get(c.id);
      return {
        name: c.name,
        state: c.state.toUpperCase(),
        image: c.image,
        status: c.status,
        resources: stat ? `${stat.cpuPercent.toFixed(1)}% / ${stat.memUsage}` : '-',
        ports: c.ports.join(', ') || '-',
        stack: c.composeProject ?? '-',
      };
    });
    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'name', headerLabel: 'Container', width: px140 }),
        ColumnDef.create({ property: 'state', headerLabel: 'State', width: px90 }),
        ColumnDef.create({ property: 'image', headerLabel: 'Image', width: px180 }),
        ColumnDef.create({ property: 'status', headerLabel: 'Status', width: px140 }),
        ColumnDef.create({ property: 'resources', headerLabel: 'CPU / Memory', width: px160 }),
        ColumnDef.create({ property: 'ports', headerLabel: 'Ports', width: px180 }),
        ColumnDef.create({ property: 'stack', headerLabel: 'Compose', width: px120 }),
      ],
    });
  });

  readonly imagesTableModel = computed<TableModelIf>(() => {
    const rows = this.filteredImages().map((img) => ({
      repository: img.repository,
      tag: img.tag,
      shortId: img.id.replace(/^sha256:/, '').slice(0, 12),
      size: img.size,
      createdSince: img.createdSince,
    }));
    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'repository', headerLabel: 'Repository', width: px220 }),
        ColumnDef.create({ property: 'tag', headerLabel: 'Tag', width: px100 }),
        ColumnDef.create({ property: 'shortId', headerLabel: 'Image ID', width: px120 }),
        ColumnDef.create({ property: 'size', headerLabel: 'Size', width: px90 }),
        ColumnDef.create({ property: 'createdSince', headerLabel: 'Created', width: px140 }),
      ],
    });
  });

  readonly composeTableModel = computed<TableModelIf>(() => {
    const rows = this.composeRows().map((r) => ({
      projectName: r.projectName,
      serviceName: r.service.name,
      source: r.source,
      portsText: r.portsText,
      line: `:${r.service.lineNumber}`,
      dependsOnText: r.dependsOnText,
    }));
    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'projectName', headerLabel: 'Project', width: px140 }),
        ColumnDef.create({ property: 'serviceName', headerLabel: 'Service', width: px120 }),
        ColumnDef.create({ property: 'source', headerLabel: 'Image / Build', width: px200 }),
        ColumnDef.create({ property: 'portsText', headerLabel: 'Ports', width: px140 }),
        ColumnDef.create({ property: 'line', headerLabel: 'Line', width: px70 }),
        ColumnDef.create({ property: 'dependsOnText', headerLabel: 'Depends On', width: px140 }),
      ],
    });
  });

  readonly volumesTableModel = computed<TableModelIf>(() => {
    const rows = this.filteredVolumes().map((v) => ({
      name: v.name,
      driver: v.driver,
      scope: v.scope,
      mountpoint: v.mountpoint,
    }));
    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'name', headerLabel: 'Volume', width: px180 }),
        ColumnDef.create({ property: 'driver', headerLabel: 'Driver', width: px90 }),
        ColumnDef.create({ property: 'scope', headerLabel: 'Scope', width: px80 }),
        ColumnDef.create({ property: 'mountpoint', headerLabel: 'Mountpoint', width: px220 }),
      ],
    });
  });

  readonly networksTableModel = computed<TableModelIf>(() => {
    const rows = this.filteredNetworks().map((n) => ({
      name: n.name,
      driver: n.driver,
      scope: n.scope,
      internal: n.internal ? 'Yes' : 'No',
      id: n.id,
    }));
    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'name', headerLabel: 'Network', width: px180 }),
        ColumnDef.create({ property: 'driver', headerLabel: 'Driver', width: px100 }),
        ColumnDef.create({ property: 'scope', headerLabel: 'Scope', width: px90 }),
        ColumnDef.create({ property: 'internal', headerLabel: 'Internal', width: px80 }),
        ColumnDef.create({ property: 'id', headerLabel: 'ID', width: px140 }),
      ],
    });
  });

  readonly registryTagsTableModel = computed<TableModelIf>(() => {
    const repo = this.selectedRepository();
    const rows = (repo?.tags ?? []).map((t) => ({
      tag: t.name,
      size: formatBytes(t.sizeBytes),
      digest: t.digest ? t.digest.slice(0, 19) : '-',
      pushedAt: t.pushedAt ?? '-',
    }));
    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'tag', headerLabel: 'Tag', width: px120 }),
        ColumnDef.create({ property: 'size', headerLabel: 'Size', width: px90 }),
        ColumnDef.create({ property: 'digest', headerLabel: 'Digest', width: px180 }),
        ColumnDef.create({ property: 'pushedAt', headerLabel: 'Updated', width: px180 }),
      ],
    });
  });

  readonly pendingDestructiveAction = signal<{
    readonly title: string;
    readonly confirmLabel: string;
    readonly run: () => Promise<void>;
  } | null>(null);

  constructor() {
    effect(() => {
      const root = this.workspaceRoot();
      if (this.autoInitialize()) {
        void this.docker.initialize(root);
      }
    });
  }

  cancelDestructiveAction(): void {
    this.pendingDestructiveAction.set(null);
  }

  async confirmDestructiveAction(): Promise<void> {
    const pending = this.pendingDestructiveAction();
    this.pendingDestructiveAction.set(null);
    if (pending) {
      await pending.run();
    }
  }

  requestRemoveSelectedContainer(): void {
    const target = this.selectedContainer();
    if (!target) {
      return;
    }
    this.pendingDestructiveAction.set({
      title: `Force-remove container "${target.name}"?`,
      confirmLabel: 'Remove Container',
      run: () => this.runContainerAction('remove'),
    });
  }

  requestPruneUnusedImages(): void {
    this.pendingDestructiveAction.set({
      title: 'Prune all unused Docker images?',
      confirmLabel: 'Prune Images',
      run: async () => {
        await this.docker.pruneImages();
      },
    });
  }

  requestRemoveSelectedImage(): void {
    const img = this.selectedImage();
    if (!img) {
      return;
    }
    this.pendingDestructiveAction.set({
      title: `Remove Docker image "${img.repository}:${img.tag}"?`,
      confirmLabel: 'Remove Image',
      run: () => this.removeSelectedImage(),
    });
  }

  requestRemoveSelectedVolume(): void {
    const vol = this.selectedVolume();
    if (!vol) {
      return;
    }
    this.pendingDestructiveAction.set({
      title: `Remove Docker volume "${vol.name}"?`,
      confirmLabel: 'Remove Volume',
      run: () => this.removeSelectedVolume(),
    });
  }

  requestRemoveSelectedNetwork(): void {
    const net = this.selectedNetwork();
    if (!net) {
      return;
    }
    this.pendingDestructiveAction.set({
      title: `Remove Docker network "${net.name}"?`,
      confirmLabel: 'Remove Network',
      run: () => this.removeSelectedNetwork(),
    });
  }

  tabCount(tabId: DockerTabId): number {
    switch (tabId) {
      case 'containers':
        return this.docker.containers().length;
      case 'images':
        return this.docker.images().length;
      case 'compose':
        return this.composeRows().length;
      case 'volumes':
        return this.docker.volumes().length;
      case 'networks':
        return this.docker.networks().length;
      case 'registries':
        return this.docker.registries().length;
    }
  }

  registryKindLabel(kind: RegistryKind): string {
    return getRegistryKindLabel(kind);
  }

  async refresh(): Promise<void> {
    await this.docker.refreshAll(this.workspaceRoot());
  }

  async retryDaemon(): Promise<void> {
    await this.docker.retryDaemon(this.workspaceRoot());
  }

  onFilterInput(event: Event): void {
    const target = event.target as HTMLInputElement;
    this.docker.setFilterQuery(target.value);
  }

  onLogsFilterInput(event: Event): void {
    const target = event.target as HTMLInputElement;
    this.docker.setLogsFilter(target.value);
  }

  onContainerSelectChange(event: Event): void {
    const target = event.target as HTMLSelectElement;
    this.docker.selectContainer(target.value || null);
  }

  onImageSelectChange(event: Event): void {
    const target = event.target as HTMLSelectElement;
    this.docker.selectImage(target.value || null);
  }

  onComposeSelectChange(event: Event): void {
    const target = event.target as HTMLSelectElement;
    this.docker.selectComposeRow(target.value || null);
  }

  onVolumeSelectChange(event: Event): void {
    const target = event.target as HTMLSelectElement;
    this.docker.selectVolume(target.value || null);
  }

  onNetworkSelectChange(event: Event): void {
    const target = event.target as HTMLSelectElement;
    this.docker.selectNetwork(target.value || null);
  }

  async runContainerAction(action: ContainerAction): Promise<void> {
    const target = this.selectedContainer();
    if (!target) {
      return;
    }
    await this.docker.performContainerAction(target.id, action, action === 'remove');
  }

  async togglePauseSelected(): Promise<void> {
    const target = this.selectedContainer();
    if (!target) {
      return;
    }
    const action: ContainerAction = target.state === 'paused' ? 'unpause' : 'pause';
    await this.docker.performContainerAction(target.id, action);
  }

  async openSelectedLogs(): Promise<void> {
    const target = this.selectedContainer();
    if (!target) {
      return;
    }
    await this.docker.openContainerLogs(target.id);
  }

  async execShellInSelected(): Promise<void> {
    const target = this.selectedContainer();
    if (!target) {
      return;
    }
    const req = await this.docker.buildExecShellRequest(target, '/bin/sh');
    this.execShellRequested.emit(req);
  }

  togglePullForm(): void {
    this.pullFormOpen.update((open) => !open);
    if (this.pullFormOpen()) {
      this.buildFormOpen.set(false);
    }
  }

  toggleBuildForm(): void {
    this.buildFormOpen.update((open) => !open);
    if (this.buildFormOpen()) {
      this.pullFormOpen.set(false);
    }
  }

  onBuildDockerfileInput(event: Event): void {
    this.buildDockerfileInput.set((event.target as HTMLInputElement).value);
  }

  onBuildTagInput(event: Event): void {
    this.buildTagInput.set((event.target as HTMLInputElement).value);
  }

  async submitBuildImage(event: Event): Promise<void> {
    event.preventDefault();
    const df = this.buildDockerfileInput().trim();
    const tag = this.buildTagInput().trim();
    if (!df || !tag) {
      return;
    }
    const ctx = this.workspaceRoot() ?? '.';
    const isAbs = /^(?:[a-zA-Z]:[\\/]|\/)/.test(df);
    const fullDf = isAbs ? df : `${ctx.replace(/[\\/]+$/, '')}/${df}`;
    this.buildFormOpen.set(false);
    await this.docker.buildImage(fullDf, ctx, tag);
  }

  async runSelectedImage(): Promise<void> {
    const img = this.selectedImage();
    if (!img) {
      return;
    }
    const ref = img.tag && img.tag !== '<none>' ? `${img.repository}:${img.tag}` : img.repository;
    await this.docker.runContainerFromImage({ image: ref, detach: true });
  }

  onPullImageInput(event: Event): void {
    const target = event.target as HTMLInputElement;
    this.pullImageInput.set(target.value);
  }

  async submitPullImage(event: Event): Promise<void> {
    event.preventDefault();
    const ref = this.pullImageInput().trim();
    if (!ref) {
      return;
    }
    await this.docker.pullImage(ref);
    this.pullImageInput.set('');
    this.pullFormOpen.set(false);
  }

  async removeSelectedImage(): Promise<void> {
    const img = this.selectedImage();
    if (!img) {
      return;
    }
    await this.docker.removeImage(img.id);
  }

  async runComposeAction(action: ComposeAction): Promise<void> {
    const row = this.selectedComposeRow();
    if (!row) {
      return;
    }
    await this.docker.runComposeAction(row.filePath, action, row.service.name);
  }

  openSelectedComposeFile(): void {
    const row = this.selectedComposeRow();
    if (!row) {
      return;
    }
    this.composeFileOpened.emit({
      filePath: row.filePath,
      lineNumber: row.service.lineNumber,
      serviceName: row.service.name,
    });
  }

  async removeSelectedVolume(): Promise<void> {
    const vol = this.selectedVolume();
    if (!vol) {
      return;
    }
    await this.docker.removeVolume(vol.name);
  }

  async removeSelectedNetwork(): Promise<void> {
    const net = this.selectedNetwork();
    if (!net) {
      return;
    }
    await this.docker.removeNetwork(net.id);
  }

  openAddRegistryForm(): void {
    this.registryForm.set({
      mode: 'add',
      id: `reg-${Date.now()}`,
      name: '',
      kind: 'ghcr',
      url: defaultRegistryUrl('ghcr'),
      username: '',
      namespace: '',
    });
  }

  openEditRegistryForm(): void {
    const reg = this.selectedRegistry();
    if (!reg) {
      return;
    }
    this.registryForm.set({
      mode: 'edit',
      id: reg.id,
      name: reg.name,
      kind: reg.kind,
      url: reg.url,
      username: reg.username ?? '',
      namespace: reg.namespace ?? '',
    });
  }

  cancelRegistryForm(): void {
    this.registryForm.set(null);
  }

  updateRegistryKind(event: Event): void {
    const kind = (event.target as HTMLSelectElement).value as RegistryKind;
    this.registryForm.update((current) =>
      current ? { ...current, kind, url: defaultRegistryUrl(kind) } : null,
    );
  }

  updateRegistryField(field: 'name' | 'url' | 'username' | 'namespace', event: Event): void {
    const value = (event.target as HTMLInputElement).value;
    this.registryForm.update((current) => (current ? { ...current, [field]: value } : null));
  }

  async submitRegistryForm(event: Event): Promise<void> {
    event.preventDefault();
    const form = this.registryForm();
    if (!form) {
      return;
    }
    const name = form.name.trim();
    const url = form.url.trim();
    if (!name || !url) {
      return;
    }
    const config: RegistryConfig = {
      id: form.id,
      name,
      kind: form.kind,
      url,
      username: form.username.trim() || null,
      namespace: form.namespace.trim() || null,
      enabled: true,
    };
    await this.docker.upsertRegistry(config);
    this.registryForm.set(null);
  }

  async removeSelectedRegistry(): Promise<void> {
    const reg = this.selectedRegistry();
    if (!reg) {
      return;
    }
    await this.docker.removeRegistry(reg.id);
  }

  onSelectRepository(repoName: string): void {
    this.selectedTagName.set(null);
    this.docker.selectRepository(repoName);
  }

  async pullSelectedRegistryTag(): Promise<void> {
    const ref = this.selectedTagRef();
    if (!ref) {
      return;
    }
    await this.docker.pullImage(ref);
  }

  private createRowSelectionOptions(
    onRowSelected: (rowIndex: number) => void,
  ): Partial<TableOptions> {
    const selectionModel = new SelectionModel('row', 'single');
    selectionModel.addEventSelectionChangedListener({
      onSelectionChanged: () => {
        const indices = selectionModel.getMergedRowIndices();
        if (indices.length > 0) {
          onRowSelected(indices[0]);
        }
      },
    });
    return {
      getSelectionModel: () => selectionModel,
    };
  }
}
