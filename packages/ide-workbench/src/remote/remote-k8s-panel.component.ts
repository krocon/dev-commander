import { Component, computed, inject, output } from '@angular/core';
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
  px70,
  px80,
  px90,
} from '@guiexpert/table';
import {
  DevContainerTemplateKind,
  K8sPodShellRequest,
  K8sSubViewTab,
  K8sYamlDiffRequest,
  RemoteFileCompareRequest,
  RemotePanelTab,
  RemoteSshTerminalRequest,
} from './remote.models';
import { RemoteConnectionsBarComponent } from './remote-connections-bar.component';
import { RemoteSessionService } from './remote-session.service';
import { RemoteWorkspaceService } from './remote-workspace.service';

const REMOTE_TABS: readonly { readonly id: RemotePanelTab; readonly label: string }[] = [
  { id: 'sshSftp', label: 'SSH & SFTP' },
  { id: 'devContainers', label: 'Dev Containers' },
  { id: 'kubernetes', label: 'Kubernetes' },
];

const K8S_SUB_TABS: readonly { readonly id: K8sSubViewTab; readonly label: string }[] = [
  { id: 'workloads', label: 'Workloads' },
  { id: 'secrets', label: 'Secrets' },
  { id: 'helm', label: 'Helm Releases' },
];

function formatBytes(sizeBytes: number): string {
  if (sizeBytes < 1024) {
    return `${sizeBytes} B`;
  }
  return `${(sizeBytes / 1024).toFixed(1)} KB`;
}

@Component({
  selector: 'dc-remote-k8s-panel',
  imports: [DataGridComponent, DcIconComponent, RemoteConnectionsBarComponent],
  host: {
    class: 'dc-remote-k8s-panel-host',
  },
  template: `
    <section class="dc-rk-panel" aria-label="Remote Development and Kubernetes Explorer">
      <header class="dc-rk-header">
        <div class="dc-rk-title-group">
          <dc-icon name="cloud" [size]="14" tone="accent" />
          <span class="dc-rk-title">Remote &amp; K8s</span>
          <span class="dc-transport-badge" [attr.data-mode]="remoteSession.transportBadgeMode()">
            {{ remoteSession.statusBarLabel() }}
          </span>
        </div>

        <nav class="dc-tabs" role="tablist" aria-label="Remote and cloud workspaces">
          @for (tab of tabs; track tab.id) {
            <button
              type="button"
              role="tab"
              class="dc-tab"
              [id]="'dc-rk-tab-' + tab.id"
              [class.active]="remote.activeTab() === tab.id"
              [attr.aria-selected]="remote.activeTab() === tab.id"
              [attr.aria-controls]="'dc-rk-panel-' + tab.id"
              (click)="remote.setActiveTab(tab.id)"
            >
              {{ tab.label }}
            </button>
          }
        </nav>

        <div class="dc-rk-actions" role="toolbar" aria-label="Workspace trust and transport">
          @if (remote.isDesktopRuntime()) {
            <span
              class="dc-transport-badge"
              [attr.title]="
                effectiveWorkspaceTrusted()
                  ? 'Workspace is trusted in Security Center'
                  : 'Workspace is in Restricted Mode (manage trust in Security Center)'
              "
            >
              <dc-icon
                [name]="effectiveWorkspaceTrusted() ? 'shield' : 'shield-alert'"
                [size]="12"
                [tone]="effectiveWorkspaceTrusted() ? 'success' : 'warning'"
              />
              <span>{{ effectiveWorkspaceTrusted() ? 'Trusted' : 'Restricted' }}</span>
            </span>
          } @else {
            <button
              type="button"
              class="dc-btn"
              [attr.aria-pressed]="remote.workspaceTrusted()"
              (click)="remote.setWorkspaceTrusted(!remote.workspaceTrusted())"
            >
              <dc-icon
                [name]="remote.workspaceTrusted() ? 'shield' : 'shield-alert'"
                [size]="12"
                [tone]="remote.workspaceTrusted() ? 'success' : 'warning'"
              />
              <span>{{ remote.workspaceTrusted() ? 'Trusted' : 'Restricted' }}</span>
            </button>
          }
          @if (remote.transportMode() === 'DevContainer') {
            <button type="button" class="dc-btn" (click)="remote.detachContainer()">
              <dc-icon name="stop" [size]="12" />
              <span>Detach</span>
            </button>
          }
        </div>
      </header>

      @if (remote.activeTab() !== 'kubernetes') {
        <dc-remote-connections-bar
          (openFolderOnHostRequested)="remoteSession.openFolderPicker()"
          (disconnectRequested)="remoteSession.disconnect()"
          (openRecentRequested)="remoteSession.openFolderPicker($event.target, $event.remotePath)"
          (openWslDistroRequested)="
            remoteSession.openFolderPicker({ kind: 'wsl', distro: $event.name })
          "
        />
      }

      @if (remote.securityWarning(); as warn) {
        <div class="dc-alert-banner" data-tone="warning" role="alert">
          <dc-icon name="shield-alert" [size]="13" tone="warning" />
          <span>{{ warn }}</span>
        </div>
      }

      <div
        class="dc-rk-body"
        role="tabpanel"
        [id]="'dc-rk-panel-' + remote.activeTab()"
        [attr.aria-labelledby]="'dc-rk-tab-' + remote.activeTab()"
      >
        @switch (remote.activeTab()) {
          @case ('sshSftp') {
            <div class="dc-ssh-layout">
              <section class="dc-section-box" aria-label="SSH Hosts and Tunnels">
                <div class="dc-subhead">
                  <strong>SSH Hosts (~/.ssh/config)</strong>
                  @if (remote.selectedHost(); as host) {
                    <div class="dc-btn-group">
                      <button type="button" class="dc-btn-primary" (click)="emitSshTerminal()">
                        <dc-icon name="terminal" [size]="13" />
                        <span>SSH Terminal</span>
                      </button>
                      @if (host.status === 'connected') {
                        <button
                          type="button"
                          class="dc-btn"
                          (click)="remote.disconnectSshHost(host.id)"
                        >
                          Disconnect
                        </button>
                      } @else {
                        <button
                          type="button"
                          class="dc-btn"
                          (click)="remote.connectSshHost(host.id)"
                        >
                          Connect
                        </button>
                      }
                    </div>
                  }
                </div>

                <div class="dc-host-list" role="listbox" aria-label="Configured SSH hosts">
                  @for (host of remote.sshHosts(); track host.id) {
                    <button
                      type="button"
                      role="option"
                      class="dc-host-row"
                      [class.selected]="remote.selectedHost()?.id === host.id"
                      [attr.aria-selected]="remote.selectedHost()?.id === host.id"
                      (click)="remote.selectHost(host.id)"
                    >
                      <dc-icon
                        name="server"
                        [size]="14"
                        [tone]="host.status === 'connected' ? 'success' : 'muted'"
                      />
                      <span class="dc-host-meta">
                        <strong>{{ host.alias }}</strong>
                        <span class="dc-muted">
                          {{ host.user }}&#64;{{ host.hostName }}:{{ host.port }}
                          @if (host.proxyJump) {
                            via {{ host.proxyJump }}
                          }
                        </span>
                      </span>
                      <span class="dc-pill" [attr.data-state]="host.status">{{ host.status }}</span>
                    </button>
                  }
                </div>

                <div class="dc-tunnel-strip">
                  <span class="dc-muted">Port Tunnels:</span>
                  @for (tun of remote.sshTunnels(); track tun.id) {
                    <button
                      type="button"
                      class="dc-chip"
                      [class.active]="tun.active"
                      [attr.aria-pressed]="tun.active"
                      (click)="remote.toggleTunnel(tun.id)"
                    >
                      <dc-icon
                        [name]="tun.active ? 'play' : 'stop'"
                        [size]="11"
                        [tone]="tun.active ? 'success' : 'muted'"
                      />
                      <span
                        >{{ tun.kind.toUpperCase() }} :{{ tun.localPort }} -&gt;
                        {{ tun.remoteTarget }}</span
                      >
                    </button>
                  }
                </div>
              </section>

              <section class="dc-sftp-box" aria-label="SFTP Remote File Browser">
                <div class="dc-subhead">
                  <span class="dc-path-label">
                    <dc-icon name="folder" [size]="13" tone="accent" />
                    <code>{{ remote.sftpCurrentPath() }}</code>
                  </span>
                  <div class="dc-btn-group">
                    <button
                      type="button"
                      class="dc-btn"
                      title="Parent directory (..)"
                      aria-label="Go to parent SFTP directory"
                      [disabled]="remote.sftpCurrentPath() === '/'"
                      (click)="remote.navigateSftpParent()"
                    >
                      <dc-icon name="arrow-up" [size]="12" />
                      <span>..</span>
                    </button>
                    <button
                      type="button"
                      class="dc-btn"
                      [disabled]="
                        !remote.selectedSftpEntry() || remote.selectedSftpEntry()?.kind !== 'dir'
                      "
                      (click)="openSelectedSftpDir()"
                    >
                      <dc-icon name="folder-open" [size]="12" />
                      <span>Open Dir</span>
                    </button>
                    <button
                      type="button"
                      class="dc-btn"
                      [disabled]="
                        !remote.selectedSftpEntry() || remote.selectedSftpEntry()?.kind === 'dir'
                      "
                      (click)="emitCompareRemoteFile()"
                    >
                      <dc-icon name="git-diff" [size]="13" />
                      <span>Compare Local vs. Remote</span>
                    </button>
                  </div>
                </div>

                <div class="dc-grid-wrap">
                  <dc-data-grid
                    [tableModel]="sftpTableModel()"
                    [tableOptions]="sftpTableOptions"
                    ariaLabel="SFTP remote files table"
                  />
                </div>
              </section>
            </div>
          }

          @case ('devContainers') {
            <div class="dc-dc-layout">
              <div class="dc-subhead">
                <strong>Discovered Dev Containers (.devcontainer)</strong>
                <div class="dc-btn-group" role="group" aria-label="Add devcontainer templates">
                  <button type="button" class="dc-btn" (click)="addTemplate('node-ts')">
                    <dc-icon name="docker" [size]="13" />
                    <span>+ Node/TS</span>
                  </button>
                  <button type="button" class="dc-btn" (click)="addTemplate('rust')">
                    <dc-icon name="docker" [size]="13" />
                    <span>+ Rust</span>
                  </button>
                  <button type="button" class="dc-btn" (click)="addTemplate('fullstack')">
                    <dc-icon name="docker" [size]="13" />
                    <span>+ Fullstack</span>
                  </button>
                </div>
              </div>

              <div class="dc-card-list">
                @for (dc of remote.devContainers(); track dc.id) {
                  <article
                    class="dc-dc-card"
                    [class.selected]="remote.selectedDevContainer()?.id === dc.id"
                  >
                    <div class="dc-dc-card-head">
                      <div class="dc-dc-id">
                        <dc-icon name="docker" [size]="15" tone="accent" />
                        <strong>{{ dc.name }}</strong>
                        <span class="dc-pill">{{ dc.sourceKind }}</span>
                        <span class="dc-pill" [attr.data-state]="dc.status">{{ dc.status }}</span>
                      </div>
                      <button
                        type="button"
                        class="dc-btn-primary"
                        (click)="remote.reopenInContainer(dc.id)"
                      >
                        <dc-icon name="play" [size]="12" />
                        <span>Reopen in Container</span>
                      </button>
                    </div>
                    <div class="dc-dc-meta">
                      <code>{{ dc.configPath }}</code>
                      <span>{{ dc.imageOrService }}</span>
                      <span>Ports: {{ dc.forwardPorts.join(', ') }}</span>
                    </div>
                    @if (dc.postCreateCommand) {
                      <div class="dc-dc-cmd">
                        <dc-icon
                          [name]="remote.workspaceTrusted() ? 'check' : 'lock'"
                          [size]="12"
                          [tone]="remote.workspaceTrusted() ? 'success' : 'warning'"
                        />
                        <span>postCreateCommand:</span>
                        <code>{{ dc.postCreateCommand }}</code>
                      </div>
                    }
                  </article>
                }
              </div>
            </div>
          }

          @case ('kubernetes') {
            <div class="dc-k8s-layout">
              @if (remote.isProductionContext()) {
                <div class="dc-alert-banner" data-tone="danger" role="alert">
                  <dc-icon name="shield-alert" [size]="15" tone="danger" />
                  <strong>PRODUCTION CONTEXT WARNING:</strong>
                  <span>
                    Active cluster "{{ remote.activeContext()?.name }}" is marked as Production.
                    Review Dry-Run YAML Diff before applying changes.
                  </span>
                </div>
              }

              <div class="dc-k8s-bar">
                <div class="dc-subtabs" role="tablist" aria-label="Kubernetes resource categories">
                  @for (sub of k8sSubTabs; track sub.id) {
                    <button
                      type="button"
                      role="tab"
                      class="dc-chip"
                      [class.active]="remote.k8sSubTab() === sub.id"
                      [attr.aria-selected]="remote.k8sSubTab() === sub.id"
                      (click)="remote.setK8sSubTab(sub.id)"
                    >
                      {{ sub.label }}
                    </button>
                  }
                </div>

                <label class="dc-sr-only" for="dc-k8s-ctx">Kubernetes context</label>
                <select
                  id="dc-k8s-ctx"
                  class="dc-select"
                  [value]="remote.activeContextName()"
                  (change)="onContextChange($event)"
                >
                  @for (ctx of remote.kubeContexts(); track ctx.name) {
                    <option [value]="ctx.name" [selected]="ctx.name === remote.activeContextName()">
                      {{ ctx.isProduction ? '[PROD] ' : '' }}{{ ctx.name }}
                    </option>
                  }
                </select>

                <label class="dc-sr-only" for="dc-k8s-ns">Kubernetes namespace</label>
                <select
                  id="dc-k8s-ns"
                  class="dc-select"
                  [value]="remote.activeNamespace()"
                  (change)="onNamespaceChange($event)"
                >
                  @for (ns of remote.availableNamespaces(); track ns) {
                    <option [value]="ns" [selected]="ns === remote.activeNamespace()">
                      ns/{{ ns }}
                    </option>
                  }
                </select>

                <label class="dc-sr-only" for="dc-k8s-filter">Filter Kubernetes resources</label>
                <input
                  id="dc-k8s-filter"
                  type="search"
                  class="dc-filter-input"
                  placeholder="Filter..."
                  [value]="remote.k8sFilterQuery()"
                  (input)="onK8sFilterInput($event)"
                />

                @if (remote.k8sSubTab() === 'workloads') {
                  <div class="dc-action-bar" role="toolbar" aria-label="Workload actions">
                    <button
                      type="button"
                      class="dc-btn"
                      title="Pod Logs"
                      [disabled]="!remote.selectedWorkload()"
                      (click)="openSelectedPodLogs()"
                    >
                      <dc-icon name="file-code" [size]="12" />
                      <span>Logs</span>
                    </button>
                    <button
                      type="button"
                      class="dc-btn-primary"
                      title="Exec Shell"
                      [disabled]="!remote.selectedWorkload()"
                      (click)="emitPodShell()"
                    >
                      <dc-icon name="terminal" [size]="12" />
                      <span>Exec</span>
                    </button>
                    <button
                      type="button"
                      class="dc-btn"
                      title="Port Forward"
                      [disabled]="!remote.selectedWorkload()"
                      (click)="portForwardSelected()"
                    >
                      <dc-icon name="network" [size]="12" />
                      <span>Fwd</span>
                    </button>
                    <button
                      type="button"
                      class="dc-btn"
                      title="Live YAML Diff"
                      [disabled]="!remote.selectedWorkload()"
                      (click)="emitYamlDiff()"
                    >
                      <dc-icon name="git-diff" [size]="12" />
                      <span>Diff</span>
                    </button>
                    <button
                      type="button"
                      class="dc-btn"
                      title="Scale -1"
                      aria-label="Scale workload down by 1"
                      [disabled]="
                        !remote.selectedWorkload() ||
                        (remote.selectedWorkload()?.replicas ?? 0) <= 0
                      "
                      (click)="scaleSelected(-1)"
                    >
                      <span>-1</span>
                    </button>
                    <button
                      type="button"
                      class="dc-btn"
                      title="Scale +1"
                      aria-label="Scale workload up by 1"
                      [disabled]="!remote.selectedWorkload()"
                      (click)="scaleSelected(1)"
                    >
                      <span>+1</span>
                    </button>
                    <button
                      type="button"
                      class="dc-btn"
                      title="Restart Workload"
                      aria-label="Restart Workload"
                      [disabled]="!remote.selectedWorkload()"
                      (click)="restartSelected()"
                    >
                      <dc-icon name="refresh" [size]="12" />
                    </button>
                  </div>
                }
              </div>

              @switch (remote.k8sSubTab()) {
                @case ('workloads') {
                  <div class="dc-grid-wrap">
                    @if (remote.filteredWorkloads().length === 0) {
                      <div class="dc-empty">No Kubernetes workloads in this namespace.</div>
                    } @else {
                      <dc-data-grid
                        [tableModel]="workloadsTableModel()"
                        [tableOptions]="workloadsTableOptions"
                        ariaLabel="Kubernetes workloads table"
                      />
                    }
                  </div>
                }

                @case ('secrets') {
                  <div class="dc-action-bar" role="toolbar" aria-label="Secret actions">
                    <button
                      type="button"
                      class="dc-btn"
                      [disabled]="!remote.selectedSecret()"
                      (click)="toggleRevealSelectedSecret()"
                    >
                      <dc-icon
                        [name]="remote.selectedSecret()?.revealed ? 'eye-off' : 'eye'"
                        [size]="13"
                      />
                      <span>{{
                        remote.selectedSecret()?.revealed ? 'Mask Selected Key' : 'Reveal Key'
                      }}</span>
                    </button>
                    <span class="dc-muted">
                      Base64 secrets stay masked by default and are never written to logs.
                    </span>
                  </div>

                  <div class="dc-grid-wrap">
                    @if (remote.filteredSecrets().length === 0) {
                      <div class="dc-empty">No Kubernetes secrets in this namespace.</div>
                    } @else {
                      <dc-data-grid
                        [tableModel]="secretsTableModel()"
                        [tableOptions]="secretsTableOptions"
                        ariaLabel="Kubernetes secrets table"
                      />
                    }
                  </div>
                }

                @case ('helm') {
                  <div class="dc-grid-wrap">
                    @if (remote.filteredHelmReleases().length === 0) {
                      <div class="dc-empty">No Helm releases in this namespace.</div>
                    } @else {
                      <dc-data-grid
                        [tableModel]="helmTableModel()"
                        [tableOptions]="helmTableOptions"
                        ariaLabel="Helm releases table"
                      />
                    }
                  </div>
                }
              }

              @if (remote.podLogsOpen()) {
                <aside class="dc-logs-drawer" aria-label="Pod Logs Stream">
                  <header class="dc-logs-head">
                    <span>
                      Logs: <strong>{{ remote.podLogsTarget() }}</strong> ({{
                        remote.podLogsContainer()
                      }})
                    </span>
                    <div class="dc-btn-group">
                      <button
                        type="button"
                        class="dc-btn"
                        [attr.aria-pressed]="remote.podLogsPrevious()"
                        (click)="remote.togglePreviousLogs()"
                      >
                        {{ remote.podLogsPrevious() ? 'Current Logs' : 'Previous Logs' }}
                      </button>
                      <button
                        type="button"
                        class="dc-btn"
                        aria-label="Close pod logs"
                        (click)="remote.closePodLogs()"
                      >
                        <dc-icon name="close" [size]="12" />
                      </button>
                    </div>
                  </header>
                  <pre class="dc-logs-pre">{{ podLogsText() }}</pre>
                </aside>
              }
            </div>
          }
        }
      </div>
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
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }

    .dc-rk-panel {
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

    .dc-rk-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      padding: 3px 8px;
      min-height: 30px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
      overflow-x: auto;
      scrollbar-width: none;
    }

    .dc-rk-header::-webkit-scrollbar,
    .dc-k8s-bar::-webkit-scrollbar {
      display: none;
    }

    .dc-rk-title-group,
    .dc-rk-actions,
    .dc-btn-group,
    .dc-dc-id {
      display: flex;
      align-items: center;
      gap: 5px;
      min-width: 0;
      flex-shrink: 0;
    }

    .dc-rk-title {
      font-weight: 600;
      font-size: 12px;
      white-space: nowrap;
    }

    .dc-transport-badge {
      padding: 1px 6px;
      border-radius: 999px;
      font-size: 10px;
      font-weight: 600;
      background: var(--dc-bg-surface-alt);
      border: 1px solid var(--dc-border);
      white-space: nowrap;
    }

    .dc-transport-badge[data-mode='SshRemote'],
    .dc-transport-badge[data-mode='DevContainer'] {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
    }

    .dc-tabs {
      display: flex;
      align-items: center;
      gap: 2px;
      flex-shrink: 0;
    }

    .dc-tab {
      min-block-size: 24px;
      padding: 2px 8px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text-muted);
      font: inherit;
      font-size: 11.5px;
      white-space: nowrap;
      cursor: pointer;
    }

    .dc-tab.active {
      background: var(--dc-bg-selected);
      color: var(--dc-accent);
      font-weight: 600;
    }

    .dc-alert-banner {
      display: flex;
      align-items: center;
      gap: 7px;
      padding: 6px 10px;
      font-size: 12px;
      border-bottom: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      flex-shrink: 0;
    }

    .dc-alert-banner[data-tone='danger'] {
      border-left: 4px solid var(--dc-danger);
      color: var(--dc-danger);
    }

    .dc-alert-banner[data-tone='warning'] {
      border-left: 4px solid var(--dc-warning);
      color: var(--dc-warning);
    }

    .dc-status-banner {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 4px 10px;
      font-size: 11px;
      color: var(--dc-text-muted);
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-rk-body {
      flex: 1;
      display: flex;
      flex-direction: column;
      min-height: 0;
      overflow: hidden;
    }

    .dc-ssh-layout,
    .dc-dc-layout,
    .dc-k8s-layout {
      flex: 1;
      display: flex;
      flex-direction: column;
      min-height: 0;
      overflow: hidden;
    }

    .dc-section-box {
      padding: 5px 8px;
      border-bottom: 1px solid var(--dc-border-subtle);
      display: flex;
      flex-direction: column;
      gap: 4px;
      flex-shrink: 0;
    }

    .dc-sftp-box {
      flex: 1;
      display: flex;
      flex-direction: column;
      min-height: 0;
      padding: 5px 8px;
      gap: 4px;
      overflow: hidden;
    }

    @container (min-width: 720px) {
      .dc-ssh-layout {
        flex-direction: row;
      }

      .dc-ssh-layout .dc-section-box {
        flex: 0 1 320px;
        min-height: 0;
        border-bottom: none;
        border-right: 1px solid var(--dc-border-subtle);
        overflow: hidden;
      }

      .dc-ssh-layout .dc-host-list {
        max-height: none;
        flex: 1;
        min-height: 0;
      }
    }

    .dc-subhead {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      flex-wrap: wrap;
      font-size: 12px;
    }

    .dc-path-label {
      display: inline-flex;
      align-items: center;
      gap: 5px;
    }

    .dc-host-list {
      display: flex;
      flex-direction: column;
      gap: 4px;
      max-height: 84px;
      overflow-y: auto;
    }

    .dc-host-row {
      display: flex;
      align-items: center;
      gap: 8px;
      width: 100%;
      padding: 6px 8px;
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      text-align: left;
      font: inherit;
      font-size: 12px;
      cursor: pointer;
    }

    .dc-host-row.selected {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
    }

    .dc-host-meta {
      flex: 1;
      min-width: 0;
      display: flex;
      flex-direction: column;
      gap: 1px;
    }

    .dc-tunnel-strip,
    .dc-subtabs,
    .dc-action-bar {
      display: flex;
      align-items: center;
      gap: 4px;
      flex-wrap: nowrap;
      flex-shrink: 0;
    }

    .dc-k8s-bar {
      display: flex;
      align-items: center;
      gap: 5px;
      padding: 3px 8px;
      min-height: 28px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-wrap: nowrap;
      overflow-x: auto;
      scrollbar-width: none;
      flex-shrink: 0;
    }

    .dc-subtabs,
    .dc-action-bar {
      padding: 3px 8px;
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-filter-input {
      flex: 1;
      min-width: 150px;
      padding: 3px 8px;
      min-block-size: 24px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font: inherit;
      font-size: 12px;
    }

    .dc-btn,
    .dc-btn-primary,
    .dc-select,
    .dc-chip {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      min-block-size: 24px;
      padding: 3px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font: inherit;
      font-size: 12px;
      cursor: pointer;
    }

    .dc-btn-primary {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-weight: 600;
    }

    .dc-btn:disabled {
      opacity: 0.5;
      cursor: not-allowed;
    }

    .dc-chip {
      border-radius: 999px;
      font-size: 11px;
    }

    .dc-chip.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      font-weight: 600;
    }

    .dc-pill {
      padding: 1px 6px;
      border-radius: 999px;
      font-size: 11px;
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
    }

    .dc-pill[data-state='connected'],
    .dc-pill[data-state='attached'] {
      color: var(--dc-success);
      border-color: var(--dc-success);
    }

    .dc-dc-layout {
      padding: 10px;
      gap: 8px;
      overflow-y: auto;
    }

    .dc-card-list {
      display: flex;
      flex-direction: column;
      gap: 8px;
    }

    .dc-dc-card {
      padding: 9px 10px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      display: flex;
      flex-direction: column;
      gap: 5px;
    }

    .dc-dc-card.selected {
      border-color: var(--dc-accent);
    }

    .dc-dc-card-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      flex-wrap: wrap;
    }

    .dc-dc-meta,
    .dc-dc-cmd {
      display: flex;
      align-items: center;
      gap: 8px;
      flex-wrap: wrap;
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-grid-wrap {
      flex: 1;
      min-height: 0;
      overflow: hidden;
    }

    .dc-logs-drawer {
      display: flex;
      flex-direction: column;
      max-height: 45%;
      min-height: 0;
      overflow: hidden;
      border-top: 2px solid var(--dc-border);
      background: var(--dc-bg-surface);
      flex-shrink: 0;
    }

    .dc-logs-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      flex-wrap: wrap;
      gap: 6px;
      padding: 4px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      font-size: 12px;
      flex-shrink: 0;
    }

    .dc-logs-pre {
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
    }

    .dc-muted {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-empty {
      padding: 18px;
      text-align: center;
      color: var(--dc-text-muted);
      font-size: 12px;
    }

    button:focus-visible,
    select:focus-visible,
    input:focus-visible {
      outline: 2px solid var(--dc-accent);
      outline-offset: 2px;
    }
  `,
})
export class RemoteK8sPanelComponent {
  readonly remote = inject(RemoteWorkspaceService);
  readonly remoteSession = inject(RemoteSessionService);

  readonly openSshTerminal = output<RemoteSshTerminalRequest>();
  readonly openPodShell = output<K8sPodShellRequest>();
  readonly openYamlDiff = output<K8sYamlDiffRequest>();
  readonly compareRemoteFile = output<RemoteFileCompareRequest>();

  readonly tabs = REMOTE_TABS;
  readonly k8sSubTabs = K8S_SUB_TABS;

  readonly podLogsText = computed(() => this.remote.podLogsLines().join('\n'));

  readonly sftpTableOptions = this.createRowSelectionOptions((rowIndex) => {
    const entry = this.remote.sftpEntries()[rowIndex];
    if (entry) {
      this.remote.selectSftpEntry(entry.path);
    }
  });

  readonly workloadsTableOptions = this.createRowSelectionOptions((rowIndex) => {
    const row = this.remote.filteredWorkloads()[rowIndex];
    if (row) {
      this.remote.selectWorkload(row.id);
    }
  });

  readonly secretsTableOptions = this.createRowSelectionOptions((rowIndex) => {
    const row = this.remote.filteredSecrets()[rowIndex];
    if (row) {
      this.remote.selectSecret(row.id);
    }
  });

  readonly helmTableOptions = this.createRowSelectionOptions((rowIndex) => {
    const row = this.remote.filteredHelmReleases()[rowIndex];
    if (row) {
      this.remote.selectHelmRelease(row.name);
    }
  });

  readonly sftpTableModel = computed<TableModelIf>(() => {
    const rows = this.remote.sftpEntries().map((e) => ({
      name: e.name,
      kind: e.kind.toUpperCase(),
      size: formatBytes(e.sizeBytes),
      permissions: e.permissions,
      modifiedAt: e.modifiedAt,
    }));
    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'name', headerLabel: 'Remote File', width: px200 }),
        ColumnDef.create({ property: 'kind', headerLabel: 'Type', width: px70 }),
        ColumnDef.create({ property: 'size', headerLabel: 'Size', width: px90 }),
        ColumnDef.create({ property: 'permissions', headerLabel: 'Mode', width: px120 }),
        ColumnDef.create({ property: 'modifiedAt', headerLabel: 'Modified', width: px140 }),
      ],
    });
  });

  readonly workloadsTableModel = computed<TableModelIf>(() => {
    const rows = this.remote.filteredWorkloads().map((w) => ({
      name: w.name,
      kind: w.kind,
      status: w.status,
      ready: w.ready,
      restarts: String(w.restarts),
      resources: `${w.cpu} / ${w.memory}`,
      age: w.age,
      node: w.node,
    }));
    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'name', headerLabel: 'Workload', width: px200 }),
        ColumnDef.create({ property: 'kind', headerLabel: 'Kind', width: px100 }),
        ColumnDef.create({ property: 'status', headerLabel: 'Status', width: px120 }),
        ColumnDef.create({ property: 'ready', headerLabel: 'Ready', width: px90 }),
        ColumnDef.create({ property: 'restarts', headerLabel: 'Restarts', width: px80 }),
        ColumnDef.create({ property: 'resources', headerLabel: 'CPU / Mem', width: px140 }),
        ColumnDef.create({ property: 'age', headerLabel: 'Age', width: px70 }),
        ColumnDef.create({ property: 'node', headerLabel: 'Node', width: px140 }),
      ],
    });
  });

  readonly secretsTableModel = computed<TableModelIf>(() => {
    const rows = this.remote.filteredSecrets().map((s) => ({
      name: s.name,
      key: s.key,
      secretType: s.secretType,
      value: s.revealed ? s.decodedPreview : s.maskedValue,
      age: s.age,
    }));
    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'name', headerLabel: 'Secret', width: px180 }),
        ColumnDef.create({ property: 'key', headerLabel: 'Key', width: px140 }),
        ColumnDef.create({ property: 'secretType', headerLabel: 'Type', width: px140 }),
        ColumnDef.create({ property: 'value', headerLabel: 'Value (Masked)', width: px200 }),
        ColumnDef.create({ property: 'age', headerLabel: 'Age', width: px70 }),
      ],
    });
  });

  readonly helmTableModel = computed<TableModelIf>(() => {
    const rows = this.remote.filteredHelmReleases().map((r) => ({
      name: r.name,
      chart: `${r.chart}:${r.chartVersion}`,
      appVersion: r.appVersion,
      revision: String(r.revision),
      status: r.status,
      updatedAt: r.updatedAt,
    }));
    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'name', headerLabel: 'Release', width: px160 }),
        ColumnDef.create({ property: 'chart', headerLabel: 'Chart', width: px180 }),
        ColumnDef.create({ property: 'appVersion', headerLabel: 'App', width: px90 }),
        ColumnDef.create({ property: 'revision', headerLabel: 'Rev', width: px70 }),
        ColumnDef.create({ property: 'status', headerLabel: 'Status', width: px100 }),
        ColumnDef.create({ property: 'updatedAt', headerLabel: 'Updated', width: px160 }),
      ],
    });
  });

  readonly effectiveWorkspaceTrusted = computed<boolean>(() =>
    this.remoteSession.isRemote()
      ? this.remoteSession.status().workspaceTrusted
      : this.remote.workspaceTrusted(),
  );
  emitSshTerminal(): void {
    const host = this.remote.selectedHost();
    if (!host) {
      return;
    }
    this.openSshTerminal.emit(this.remote.buildSshTerminalRequest(host));
  }

  openSelectedSftpDir(): void {
    const entry = this.remote.selectedSftpEntry();
    if (entry && entry.kind === 'dir') {
      void this.remote.enterSftpDirectory(entry);
    }
  }

  emitCompareRemoteFile(): void {
    const entry = this.remote.selectedSftpEntry();
    if (!entry || entry.kind === 'dir') {
      return;
    }
    void this.remote
      .buildCompareRemoteFileRequestAsync(entry)
      .then((req) => this.compareRemoteFile.emit(req));
  }

  addTemplate(kind: DevContainerTemplateKind): void {
    this.remote.generateTemplate(kind);
  }

  onContextChange(event: Event): void {
    this.remote.setKubeContext((event.target as HTMLSelectElement).value);
  }

  onNamespaceChange(event: Event): void {
    this.remote.setNamespace((event.target as HTMLSelectElement).value);
  }

  onK8sFilterInput(event: Event): void {
    this.remote.setK8sFilterQuery((event.target as HTMLInputElement).value);
  }

  openSelectedPodLogs(): void {
    const w = this.remote.selectedWorkload();
    if (w) {
      this.remote.openPodLogs(w.id);
    }
  }

  emitPodShell(): void {
    const w = this.remote.selectedWorkload();
    if (w) {
      this.openPodShell.emit(this.remote.buildPodShellRequest(w));
    }
  }

  portForwardSelected(): void {
    const w = this.remote.selectedWorkload();
    if (w) {
      this.remote.startPortForward(w);
    }
  }

  emitYamlDiff(): void {
    const w = this.remote.selectedWorkload();
    if (w) {
      void this.remote.buildLiveYamlDiffAsync(w).then((req) => this.openYamlDiff.emit(req));
    }
  }

  scaleSelected(delta: number): void {
    const w = this.remote.selectedWorkload();
    if (w) {
      this.remote.scaleWorkload(w.id, delta);
    }
  }

  restartSelected(): void {
    const w = this.remote.selectedWorkload();
    if (w) {
      this.remote.restartWorkload(w.id);
    }
  }

  toggleRevealSelectedSecret(): void {
    const s = this.remote.selectedSecret();
    if (s) {
      this.remote.toggleRevealSecret(s.id);
    }
  }

  private createRowSelectionOptions(
    onRowSelected: (rowIndex: number) => void,
  ): Partial<TableOptions> {
    const selectionModel = new SelectionModel('row', 'single');
    selectionModel.addEventSelectionChangedListener({
      onSelectionChanged: () => {
        const indices = selectionModel.getMergedRowIndices();
        if (indices.length > 0) onRowSelected(indices[0]);
      },
    });
    return { getSelectionModel: () => selectionModel };
  }
}
