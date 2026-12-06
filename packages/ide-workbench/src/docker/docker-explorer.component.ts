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
  template: `
    <section class="dc-docker-panel" aria-label="Docker and Registry Explorer">
      <header class="dc-docker-header">
        <div class="dc-docker-title-group">
          <span class="dc-docker-title">
            <dc-icon name="docker" [size]="15" tone="accent" />
            <span>Docker</span>
          </span>
          <span
            class="dc-runtime-badge"
            [attr.data-state]="daemonStatus().available ? 'online' : 'offline'"
            [title]="daemonStatus().socketPath ?? daemonStatus().message"
          >
            {{ runtimeLabel() }}
            @if (daemonStatus().version; as ver) {
              <span class="dc-runtime-version">v{{ ver }}</span>
            }
          </span>
        </div>

        <div class="dc-header-actions" role="toolbar" aria-label="Docker daemon controls">
          @if (docker.usingBrowserFake()) {
            <button
              type="button"
              class="dc-btn-subtle"
              title="Toggle simulated offline daemon notice"
              (click)="docker.toggleSimulatedOffline()"
            >
              {{ daemonStatus().available ? 'Simulate Offline' : 'Simulate Online' }}
            </button>
          }
          <button
            type="button"
            class="dc-icon-btn"
            title="Refresh Docker resources"
            aria-label="Refresh Docker resources"
            [disabled]="docker.loading()"
            (click)="refresh()"
          >
            <dc-icon name="refresh" [size]="13" [spin]="docker.loading()" />
          </button>
        </div>
      </header>

      @if (!daemonStatus().available) {
        <div class="dc-offline-banner" role="status" aria-live="polite">
          <div class="dc-offline-copy">
            <strong class="dc-offline-title">Docker daemon not running</strong>
            <span class="dc-offline-msg">{{ daemonStatus().message }}</span>
          </div>
          <button
            type="button"
            class="dc-btn-primary"
            [disabled]="docker.loading()"
            (click)="retryDaemon()"
          >
            Retry
          </button>
        </div>
      }

      @if (docker.errorMessage(); as err) {
        <div class="dc-error-banner" role="alert">{{ err }}</div>
      }

      @if (pendingDestructiveAction(); as pending) {
        <div
          class="dc-confirm-banner"
          role="alertdialog"
          aria-label="Confirm destructive Docker action"
          (keydown.escape)="cancelDestructiveAction()"
        >
          <span class="dc-confirm-text">{{ pending.title }}</span>
          <div class="dc-confirm-actions">
            <button type="button" class="dc-action-btn" (click)="cancelDestructiveAction()">
              Cancel
            </button>
            <button
              type="button"
              class="dc-action-btn dc-action-danger"
              (click)="confirmDestructiveAction()"
            >
              {{ pending.confirmLabel }}
            </button>
          </div>
        </div>
      }

      <nav class="dc-tab-strip" role="tablist" aria-label="Docker sections">
        @for (tab of tabs; track tab.id) {
          <button
            type="button"
            role="tab"
            class="dc-tab-btn"
            [class.active]="activeTab() === tab.id"
            [attr.aria-selected]="activeTab() === tab.id"
            [attr.aria-controls]="'dc-docker-panel-' + tab.id"
            [id]="'dc-docker-tab-' + tab.id"
            (click)="docker.setActiveTab(tab.id)"
          >
            <span>{{ tab.label }}</span>
            <span class="dc-tab-count">{{ tabCount(tab.id) }}</span>
          </button>
        }
      </nav>

      <div class="dc-filter-row">
        <input
          type="search"
          class="dc-filter-input"
          placeholder="Filter containers, images, services, or registries..."
          aria-label="Filter Docker items"
          [value]="docker.filterQuery()"
          (input)="onFilterInput($event)"
          (keydown.escape)="docker.clearFilter()"
        />
        @if (docker.filterQuery()) {
          <button
            type="button"
            class="dc-btn-subtle"
            aria-label="Clear Docker filter"
            (click)="docker.clearFilter()"
          >
            Clear
          </button>
        }
      </div>

      <div
        class="dc-tab-body"
        role="tabpanel"
        [id]="'dc-docker-panel-' + activeTab()"
        [attr.aria-labelledby]="'dc-docker-tab-' + activeTab()"
      >
        @switch (activeTab()) {
          @case ('containers') {
            <div class="dc-action-bar" role="toolbar" aria-label="Container quick actions">
              <label class="dc-sr-only" for="dc-container-select">Selected container</label>
              <select
                id="dc-container-select"
                class="dc-target-select"
                aria-label="Selected container"
                [value]="selectedContainer()?.id ?? ''"
                [disabled]="filteredContainers().length === 0"
                (change)="onContainerSelectChange($event)"
              >
                @for (item of filteredContainers(); track item.id) {
                  <option [value]="item.id">{{ item.name }} ({{ item.state }})</option>
                }
              </select>

              <button
                type="button"
                class="dc-action-btn"
                [disabled]="!daemonStatus().available || !canStartSelected()"
                (click)="runContainerAction('start')"
              >
                Start
              </button>
              <button
                type="button"
                class="dc-action-btn"
                [disabled]="!daemonStatus().available || !canStopSelected()"
                (click)="runContainerAction('stop')"
              >
                Stop
              </button>
              <button
                type="button"
                class="dc-action-btn"
                [disabled]="!daemonStatus().available || !selectedContainer()"
                (click)="runContainerAction('restart')"
              >
                Restart
              </button>
              <button
                type="button"
                class="dc-action-btn"
                [disabled]="!daemonStatus().available || !selectedContainer()"
                (click)="togglePauseSelected()"
              >
                {{ selectedContainer()?.state === 'paused' ? 'Unpause' : 'Pause' }}
              </button>
              <button
                type="button"
                class="dc-action-btn"
                [disabled]="!daemonStatus().available || !selectedContainer()"
                (click)="openSelectedLogs()"
              >
                Logs
              </button>
              <button
                type="button"
                class="dc-action-btn dc-action-accent"
                [disabled]="!daemonStatus().available || selectedContainer()?.state !== 'running'"
                (click)="execShellInSelected()"
              >
                Exec Shell
              </button>
              <button
                type="button"
                class="dc-action-btn dc-action-danger"
                [disabled]="!daemonStatus().available || !selectedContainer()"
                (click)="requestRemoveSelectedContainer()"
              >
                Remove
              </button>
            </div>

            <div class="dc-grid-wrapper">
              @if (filteredContainers().length === 0) {
                <div class="dc-empty-state">
                  @if (!daemonStatus().available) {
                    Start your container runtime and click Retry to inspect containers.
                  } @else {
                    No containers match the current filter.
                  }
                </div>
              } @else {
                <dc-data-grid
                  [tableModel]="containersTableModel()"
                  [tableOptions]="containersTableOptions"
                  ariaLabel="Docker containers table"
                />
              }
            </div>
          }

          @case ('images') {
            <div class="dc-action-bar" role="toolbar" aria-label="Image actions">
              <label class="dc-sr-only" for="dc-image-select">Selected image</label>
              <select
                id="dc-image-select"
                class="dc-target-select"
                aria-label="Selected image"
                [value]="selectedImage()?.id ?? ''"
                [disabled]="filteredImages().length === 0"
                (change)="onImageSelectChange($event)"
              >
                @for (img of filteredImages(); track img.id) {
                  <option [value]="img.id">{{ img.repository }}:{{ img.tag }}</option>
                }
              </select>

              <button
                type="button"
                class="dc-action-btn dc-action-accent"
                [disabled]="!daemonStatus().available"
                (click)="togglePullForm()"
              >
                + Pull Image
              </button>
              <button
                type="button"
                class="dc-action-btn"
                [disabled]="!daemonStatus().available"
                (click)="toggleBuildForm()"
              >
                Build
              </button>
              <button
                type="button"
                class="dc-action-btn"
                [disabled]="!selectedImage() || !daemonStatus().available"
                (click)="runSelectedImage()"
              >
                Run
              </button>
              <button
                type="button"
                class="dc-action-btn"
                [disabled]="!daemonStatus().available"
                (click)="requestPruneUnusedImages()"
              >
                Prune Unused
              </button>
              <button
                type="button"
                class="dc-action-btn dc-action-danger"
                [disabled]="!daemonStatus().available || !selectedImage()"
                (click)="requestRemoveSelectedImage()"
              >
                Remove
              </button>
            </div>

            @if (pullFormOpen()) {
              <form
                class="dc-inline-form"
                aria-label="Pull container image"
                (submit)="submitPullImage($event)"
              >
                <label class="dc-form-label" for="dc-pull-ref-input">Image reference</label>
                <div class="dc-form-row">
                  <input
                    id="dc-pull-ref-input"
                    type="text"
                    class="dc-form-input"
                    placeholder="e.g. nginx:alpine or ghcr.io/org/app:latest"
                    [value]="pullImageInput()"
                    (input)="onPullImageInput($event)"
                  />
                  <button type="submit" class="dc-btn-primary">Pull</button>
                  <button type="button" class="dc-btn-subtle" (click)="togglePullForm()">
                    Cancel
                  </button>
                </div>
              </form>
            }

            @if (buildFormOpen()) {
              <form
                class="dc-inline-form"
                aria-label="Build Docker image"
                (submit)="submitBuildImage($event)"
              >
                <div class="dc-form-grid">
                  <div class="dc-field">
                    <label class="dc-form-label" for="dc-build-df">Dockerfile</label>
                    <input
                      id="dc-build-df"
                      type="text"
                      class="dc-form-input"
                      placeholder="Dockerfile"
                      [value]="buildDockerfileInput()"
                      (input)="onBuildDockerfileInput($event)"
                    />
                  </div>
                  <div class="dc-field">
                    <label class="dc-form-label" for="dc-build-tag">Tag</label>
                    <input
                      id="dc-build-tag"
                      type="text"
                      class="dc-form-input"
                      placeholder="my-app:local"
                      [value]="buildTagInput()"
                      (input)="onBuildTagInput($event)"
                    />
                  </div>
                </div>
                <div class="dc-form-actions">
                  <button type="submit" class="dc-btn-primary">Build Image</button>
                  <button type="button" class="dc-btn-subtle" (click)="toggleBuildForm()">
                    Cancel
                  </button>
                </div>
              </form>
            }

            <div class="dc-grid-wrapper">
              @if (filteredImages().length === 0) {
                <div class="dc-empty-state">No local container images found.</div>
              } @else {
                <dc-data-grid
                  [tableModel]="imagesTableModel()"
                  [tableOptions]="imagesTableOptions"
                  ariaLabel="Docker images table"
                />
              }
            </div>
          }

          @case ('compose') {
            <div class="dc-action-bar" role="toolbar" aria-label="Docker Compose actions">
              <label class="dc-sr-only" for="dc-compose-select">Selected Compose service</label>
              <select
                id="dc-compose-select"
                class="dc-target-select"
                aria-label="Selected Compose service"
                [value]="selectedComposeRow()?.key ?? ''"
                [disabled]="composeRows().length === 0"
                (change)="onComposeSelectChange($event)"
              >
                @for (row of composeRows(); track row.key) {
                  <option [value]="row.key">{{ row.projectName }} / {{ row.service.name }}</option>
                }
              </select>

              <button
                type="button"
                class="dc-action-btn dc-action-accent"
                [disabled]="!selectedComposeRow() || !daemonStatus().available"
                (click)="runComposeAction('up')"
              >
                Up
              </button>
              <button
                type="button"
                class="dc-action-btn"
                [disabled]="!selectedComposeRow() || !daemonStatus().available"
                (click)="runComposeAction('down')"
              >
                Down
              </button>
              <button
                type="button"
                class="dc-action-btn"
                [disabled]="!selectedComposeRow() || !daemonStatus().available"
                (click)="runComposeAction('restart')"
              >
                Restart
              </button>
              <button
                type="button"
                class="dc-action-btn"
                [disabled]="!selectedComposeRow() || !daemonStatus().available"
                (click)="runComposeAction('logs')"
              >
                Logs
              </button>
              <button
                type="button"
                class="dc-action-btn"
                [disabled]="!selectedComposeRow()"
                (click)="openSelectedComposeFile()"
              >
                Open Line
              </button>
            </div>

            <div class="dc-grid-wrapper">
              @if (composeRows().length === 0) {
                <div class="dc-empty-state">
                  No compose.yaml or docker-compose.yml files discovered in this workspace.
                </div>
              } @else {
                <dc-data-grid
                  [tableModel]="composeTableModel()"
                  [tableOptions]="composeTableOptions"
                  ariaLabel="Docker Compose services table"
                />
              }
            </div>
          }

          @case ('volumes') {
            <div class="dc-action-bar" role="toolbar" aria-label="Volume actions">
              <label class="dc-sr-only" for="dc-volume-select">Selected volume</label>
              <select
                id="dc-volume-select"
                class="dc-target-select"
                aria-label="Selected volume"
                [value]="selectedVolume()?.name ?? ''"
                [disabled]="filteredVolumes().length === 0"
                (change)="onVolumeSelectChange($event)"
              >
                @for (vol of filteredVolumes(); track vol.name) {
                  <option [value]="vol.name">{{ vol.name }}</option>
                }
              </select>

              <button
                type="button"
                class="dc-action-btn dc-action-danger"
                [disabled]="!daemonStatus().available || !selectedVolume()"
                (click)="requestRemoveSelectedVolume()"
              >
                Remove
              </button>
            </div>

            <div class="dc-grid-wrapper">
              @if (filteredVolumes().length === 0) {
                <div class="dc-empty-state">No Docker volumes found.</div>
              } @else {
                <dc-data-grid
                  [tableModel]="volumesTableModel()"
                  [tableOptions]="volumesTableOptions"
                  ariaLabel="Docker volumes table"
                />
              }
            </div>
          }

          @case ('networks') {
            <div class="dc-action-bar" role="toolbar" aria-label="Network actions">
              <label class="dc-sr-only" for="dc-network-select">Selected network</label>
              <select
                id="dc-network-select"
                class="dc-target-select"
                aria-label="Selected network"
                [value]="selectedNetwork()?.id ?? ''"
                [disabled]="filteredNetworks().length === 0"
                (change)="onNetworkSelectChange($event)"
              >
                @for (net of filteredNetworks(); track net.id) {
                  <option [value]="net.id">{{ net.name }} ({{ net.driver }})</option>
                }
              </select>

              <button
                type="button"
                class="dc-action-btn dc-action-danger"
                [disabled]="!daemonStatus().available || !selectedNetwork()"
                (click)="requestRemoveSelectedNetwork()"
              >
                Remove
              </button>
            </div>

            <div class="dc-grid-wrapper">
              @if (filteredNetworks().length === 0) {
                <div class="dc-empty-state">No Docker networks found.</div>
              } @else {
                <dc-data-grid
                  [tableModel]="networksTableModel()"
                  [tableOptions]="networksTableOptions"
                  ariaLabel="Docker networks table"
                />
              }
            </div>
          }

          @case ('registries') {
            <div class="dc-registry-shell">
              <div class="dc-action-bar" role="toolbar" aria-label="Registry Explorer actions">
                <button
                  type="button"
                  class="dc-action-btn dc-action-accent"
                  title="Add Registry"
                  aria-label="Add Registry"
                  (click)="openAddRegistryForm()"
                >
                  + Add
                </button>
                <button
                  type="button"
                  class="dc-action-btn dc-action-danger"
                  title="Remove Selected Registry"
                  aria-label="Remove Selected Registry"
                  [disabled]="!selectedRegistry()"
                  (click)="removeSelectedRegistry()"
                >
                  - Remove
                </button>
                <button
                  type="button"
                  class="dc-action-btn"
                  title="Edit Selected Registry"
                  aria-label="Edit Selected Registry"
                  [disabled]="!selectedRegistry()"
                  (click)="openEditRegistryForm()"
                >
                  Edit
                </button>
                <button
                  type="button"
                  class="dc-action-btn"
                  title="Refresh Registry Repositories"
                  aria-label="Refresh Registry Repositories"
                  [disabled]="!selectedRegistry()"
                  (click)="docker.refreshRegistryRepositories()"
                >
                  Refresh
                </button>
                @if (selectedTagRef(); as pullRef) {
                  <button
                    type="button"
                    class="dc-action-btn"
                    [disabled]="!daemonStatus().available"
                    (click)="pullSelectedRegistryTag()"
                  >
                    Pull {{ pullRef }}
                  </button>
                }
              </div>

              @if (registryForm(); as form) {
                <form
                  class="dc-registry-form"
                  aria-label="Configure container registry"
                  (submit)="submitRegistryForm($event)"
                >
                  <div class="dc-registry-form-grid">
                    <div class="dc-field">
                      <label class="dc-form-label" for="dc-reg-name">Display Name</label>
                      <input
                        id="dc-reg-name"
                        type="text"
                        class="dc-form-input"
                        required
                        [value]="form.name"
                        (input)="updateRegistryField('name', $event)"
                      />
                    </div>
                    <div class="dc-field">
                      <label class="dc-form-label" for="dc-reg-kind">Provider</label>
                      <select
                        id="dc-reg-kind"
                        class="dc-form-input"
                        [value]="form.kind"
                        (change)="updateRegistryKind($event)"
                      >
                        @for (opt of registryKindOptions; track opt.value) {
                          <option [value]="opt.value">{{ opt.label }}</option>
                        }
                      </select>
                    </div>
                    <div class="dc-field">
                      <label class="dc-form-label" for="dc-reg-url">Registry URL</label>
                      <input
                        id="dc-reg-url"
                        type="url"
                        class="dc-form-input"
                        required
                        [value]="form.url"
                        (input)="updateRegistryField('url', $event)"
                      />
                    </div>
                    <div class="dc-field">
                      <label class="dc-form-label" for="dc-reg-user">Username (optional)</label>
                      <input
                        id="dc-reg-user"
                        type="text"
                        class="dc-form-input"
                        [value]="form.username"
                        (input)="updateRegistryField('username', $event)"
                      />
                    </div>
                    <div class="dc-field">
                      <label class="dc-form-label" for="dc-reg-ns">Namespace / Org</label>
                      <input
                        id="dc-reg-ns"
                        type="text"
                        class="dc-form-input"
                        [value]="form.namespace"
                        (input)="updateRegistryField('namespace', $event)"
                      />
                    </div>
                  </div>
                  <div class="dc-form-actions">
                    <button type="submit" class="dc-btn-primary">
                      {{ form.mode === 'add' ? 'Add Registry' : 'Save Changes' }}
                    </button>
                    <button type="button" class="dc-btn-subtle" (click)="cancelRegistryForm()">
                      Cancel
                    </button>
                  </div>
                </form>
              }

              @if (registries().length === 0) {
                <div class="dc-empty-state">
                  No registries configured. Use Add to configure a container registry.
                </div>
              } @else {
                <div class="dc-registry-split">
                  <div
                    class="dc-registry-sidebar"
                    role="listbox"
                    aria-label="Configured registries"
                  >
                    @for (reg of registries(); track reg.id) {
                      <button
                        type="button"
                        role="option"
                        class="dc-registry-item"
                        [class.selected]="selectedRegistry()?.id === reg.id"
                        [attr.aria-selected]="selectedRegistry()?.id === reg.id"
                        (click)="docker.selectRegistry(reg.id)"
                      >
                        <span class="dc-registry-item-name">{{ reg.name }}</span>
                        <span class="dc-registry-item-meta">
                          {{ registryKindLabel(reg.kind) }} - {{ reg.url }}
                        </span>
                      </button>
                    }
                  </div>

                  <div class="dc-registry-browser">
                    <div class="dc-repo-strip" role="listbox" aria-label="Registry repositories">
                      @if (filteredRepositories().length === 0) {
                        <span class="dc-repo-empty">No repositories found for this registry.</span>
                      } @else {
                        @for (repo of filteredRepositories(); track repo.name) {
                          <button
                            type="button"
                            role="option"
                            class="dc-repo-pill"
                            [class.selected]="selectedRepository()?.name === repo.name"
                            [attr.aria-selected]="selectedRepository()?.name === repo.name"
                            (click)="onSelectRepository(repo.name)"
                          >
                            {{ repo.name }} ({{ repo.tags.length }})
                          </button>
                        }
                      }
                    </div>

                    <div class="dc-grid-wrapper">
                      @if (!selectedRepository() || selectedRepository()!.tags.length === 0) {
                        <div class="dc-empty-state">Select a repository to inspect its tags.</div>
                      } @else {
                        <dc-data-grid
                          [tableModel]="registryTagsTableModel()"
                          [tableOptions]="registryTagsTableOptions"
                          ariaLabel="Registry tags table"
                        />
                      }
                    </div>
                  </div>
                </div>
              }
            </div>
          }
        }
      </div>

      @if (docker.logsOpen()) {
        <aside class="dc-logs-drawer" aria-label="Container Logs">
          <header class="dc-logs-header">
            <span class="dc-logs-title">{{ docker.logsTitle() }}</span>
            <div class="dc-logs-controls">
              <input
                type="search"
                class="dc-logs-filter"
                placeholder="Search logs..."
                aria-label="Filter container logs"
                [value]="docker.logsFilter()"
                (input)="onLogsFilterInput($event)"
              />
              @if (docker.logsContainerId(); as cid) {
                @if (docker.streamingLogs()) {
                  <button
                    type="button"
                    class="dc-btn-subtle"
                    (click)="docker.stopLiveContainerLogs()"
                  >
                    Stop Follow
                  </button>
                } @else {
                  <button
                    type="button"
                    class="dc-btn-subtle"
                    (click)="docker.startLiveContainerLogs(cid)"
                  >
                    Follow Live
                  </button>
                }
                <button type="button" class="dc-btn-subtle" (click)="docker.openContainerLogs(cid)">
                  Reload
                </button>
              }
              <button
                type="button"
                class="dc-btn-subtle"
                aria-label="Close Logs"
                (click)="docker.closeLogs()"
              >
                Close
              </button>
            </div>
          </header>
          <pre class="dc-logs-output">{{ filteredLogText() }}</pre>
        </aside>
      }

      @if (docker.statusMessage(); as status) {
        <footer class="dc-docker-status" aria-live="polite">{{ status }}</footer>
      }
    </section>
  `,
  styles: `
    :host {
      display: block;
      height: 100%;
      width: 100%;
      min-width: 0;
      min-height: 0;
    }

    .dc-sr-only {
      position: absolute;
      width: 1px;
      height: 1px;
      padding: 0;
      margin: -1px;
      overflow: hidden;
      clip: rect(0, 0, 0, 0);
      white-space: nowrap;
      border: 0;
    }

    .dc-docker-panel {
      display: flex;
      flex-direction: column;
      height: 100%;
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui);
      overflow: hidden;
      container-type: inline-size;
    }

    .dc-docker-header {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      justify-content: space-between;
      gap: 4px 8px;
      padding: 6px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-docker-title-group {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 4px 6px;
      min-width: 0;
      max-width: 100%;
    }

    .dc-docker-title {
      font-weight: 600;
      white-space: nowrap;
    }

    .dc-runtime-badge {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      max-width: 100%;
      padding: 1px 7px;
      border-radius: var(--dc-radius-sm);
      font-size: 11px;
      font-weight: 600;
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-runtime-badge[data-state='online'] {
      border-color: var(--dc-success);
      color: var(--dc-success);
    }

    .dc-runtime-badge[data-state='offline'] {
      border-color: var(--dc-warning);
      color: var(--dc-warning);
    }

    .dc-runtime-version {
      font-family: var(--dc-font-mono);
      font-weight: 400;
      opacity: 0.85;
    }

    .dc-header-actions {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 4px 6px;
      max-width: 100%;
    }

    .dc-icon-btn,
    .dc-btn-subtle,
    .dc-action-btn,
    .dc-btn-primary {
      height: 24px;
      padding: 0 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: 11px;
      font-weight: 500;
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-icon-btn:hover:not(:disabled),
    .dc-btn-subtle:hover:not(:disabled),
    .dc-action-btn:hover:not(:disabled) {
      background: var(--dc-bg-hover);
    }

    .dc-btn-primary,
    .dc-action-accent {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
    }

    .dc-action-danger {
      color: var(--dc-danger);
      border-color: var(--dc-danger);
    }

    .dc-icon-btn:disabled,
    .dc-btn-subtle:disabled,
    .dc-action-btn:disabled,
    .dc-btn-primary:disabled {
      opacity: 0.45;
      cursor: not-allowed;
    }

    .dc-icon-btn:focus-visible,
    .dc-btn-subtle:focus-visible,
    .dc-action-btn:focus-visible,
    .dc-btn-primary:focus-visible,
    .dc-tab-btn:focus-visible,
    .dc-filter-input:focus-visible,
    .dc-target-select:focus-visible,
    .dc-form-input:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-offline-banner {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 10px;
      padding: 8px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-warning);
      flex-shrink: 0;
    }

    .dc-offline-copy {
      display: flex;
      flex-direction: column;
      gap: 2px;
      min-width: 0;
    }

    .dc-offline-title {
      font-size: 12px;
      color: var(--dc-warning);
    }

    .dc-offline-msg {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-error-banner {
      padding: 5px 10px;
      font-size: 12px;
      color: var(--dc-danger);
      background: var(--ed-diff-removed);
      border-bottom: 1px solid var(--dc-danger);
      flex-shrink: 0;
    }

    .dc-confirm-banner {
      display: flex;
      align-items: center;
      justify-content: space-between;
      flex-wrap: wrap;
      gap: 8px;
      padding: 7px 10px;
      border-bottom: 1px solid var(--dc-warning);
      background: color-mix(in srgb, var(--dc-warning) 14%, var(--dc-bg-surface));
      color: var(--dc-text);
      font-size: 11px;
      flex-shrink: 0;
    }

    .dc-confirm-text {
      font-weight: 600;
    }

    .dc-confirm-actions {
      display: inline-flex;
      gap: 6px;
    }

    .dc-tab-strip {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 2px;
      padding: 4px 8px 0;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-tab-btn {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      padding: 5px 9px;
      border: 1px solid transparent;
      border-bottom: 2px solid transparent;
      border-radius: var(--dc-radius-sm) var(--dc-radius-sm) 0 0;
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 12px;
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-tab-btn:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-tab-btn.active {
      color: var(--dc-text);
      font-weight: 600;
      border-bottom-color: var(--dc-accent);
      background: var(--dc-bg-surface);
    }

    .dc-tab-count {
      padding: 0 5px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-header);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 10px;
    }

    .dc-filter-row {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 5px 8px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-filter-input,
    .dc-form-input,
    .dc-logs-filter {
      flex: 1;
      min-width: 0;
      height: 24px;
      padding: 2px 7px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 12px;
    }

    .dc-tab-body {
      display: flex;
      flex-direction: column;
      flex: 1;
      min-height: 0;
      overflow: hidden;
    }

    .dc-action-bar {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 6px;
      padding: 6px 8px;
      background: var(--dc-bg-surface);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-target-select {
      height: 24px;
      max-width: 220px;
      padding: 0 6px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font-size: 11px;
    }

    .dc-grid-wrapper {
      flex: 1;
      min-height: 140px;
      position: relative;
      overflow: hidden;
      background: var(--dc-bg-surface);
    }

    .dc-empty-state {
      padding: 20px 14px;
      color: var(--dc-text-muted);
      font-size: 12px;
      text-align: center;
    }

    .dc-inline-form,
    .dc-registry-form {
      display: flex;
      flex-direction: column;
      gap: 8px;
      padding: 8px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border);
      flex-shrink: 0;
    }

    .dc-form-row,
    .dc-form-actions {
      display: flex;
      align-items: center;
      gap: 6px;
    }

    .dc-form-label {
      font-size: 11px;
      font-weight: 600;
      color: var(--dc-text-muted);
    }

    .dc-registry-shell {
      display: flex;
      flex-direction: column;
      flex: 1;
      min-height: 0;
      overflow: hidden;
    }

    .dc-registry-form-grid {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
      gap: 8px;
    }

    .dc-field {
      display: flex;
      flex-direction: column;
      gap: 3px;
    }

    .dc-registry-split {
      display: grid;
      grid-template-columns: minmax(170px, 240px) minmax(0, 1fr);
      grid-template-rows: minmax(0, 1fr);
      flex: 1;
      min-height: 0;
      overflow: hidden;
    }

    @container (max-width: 520px) {
      .dc-runtime-version {
        display: none;
      }

      .dc-registry-split {
        grid-template-columns: minmax(0, 1fr);
        grid-template-rows: minmax(110px, 36%) minmax(0, 1fr);
      }

      .dc-registry-sidebar {
        border-right: none;
        border-bottom: 1px solid var(--dc-border-subtle);
      }

      .dc-tab-btn {
        padding: 4px 6px;
        font-size: 11px;
      }
    }

    .dc-registry-sidebar {
      display: flex;
      flex-direction: column;
      border-right: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      overflow-y: auto;
    }

    .dc-registry-item {
      display: flex;
      flex-direction: column;
      gap: 2px;
      padding: 7px 9px;
      border: none;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: transparent;
      color: var(--dc-text);
      text-align: left;
      cursor: pointer;
    }

    .dc-registry-item:hover {
      background: var(--dc-bg-hover);
    }

    .dc-registry-item.selected {
      background: var(--dc-bg-selected);
    }

    .dc-registry-item-name {
      font-weight: 600;
      font-size: 12px;
    }

    .dc-registry-item-meta {
      font-size: 10px;
      font-family: var(--dc-font-mono);
      color: var(--dc-text-muted);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-registry-browser {
      display: flex;
      flex-direction: column;
      min-width: 0;
      min-height: 0;
      overflow: hidden;
    }

    .dc-repo-strip {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 6px;
      padding: 6px 8px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      flex-shrink: 0;
    }

    .dc-repo-pill {
      padding: 3px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-repo-pill.selected {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      font-weight: 600;
    }

    .dc-repo-empty {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-logs-drawer {
      display: flex;
      flex-direction: column;
      max-height: 40%;
      min-height: 0;
      overflow: hidden;
      border-top: 2px solid var(--dc-border);
      background: var(--dc-bg-surface);
      /* Shrinks when the panel is short (e.g. stacked above another tool in the Left Dock). */
      flex-shrink: 1;
    }

    .dc-logs-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      flex-wrap: wrap;
      gap: 6px;
      padding: 5px 8px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-logs-title {
      font-weight: 600;
      font-size: 12px;
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
      min-width: 0;
    }

    .dc-logs-controls {
      display: flex;
      align-items: center;
      flex-wrap: wrap;
      gap: 6px;
      min-width: 0;
    }

    .dc-logs-filter {
      max-width: 180px;
    }

    .dc-logs-output {
      flex: 1;
      min-height: 0;
      margin: 0;
      padding: 8px 10px;
      overflow: auto;
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      line-height: 1.45;
      white-space: pre-wrap;
      word-break: break-word;
    }

    .dc-docker-status {
      padding: 3px 10px;
      font-size: 11px;
      color: var(--dc-text-muted);
      background: var(--dc-bg-surface-alt);
      border-top: 1px solid var(--dc-border-subtle);
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
      flex-shrink: 0;
    }
  `,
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
