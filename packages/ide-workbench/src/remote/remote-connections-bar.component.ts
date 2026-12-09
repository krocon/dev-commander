import { Component, inject, output } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import { RemoteRecentProjectItem, WslDistroItem } from './remote.models';
import { RemoteSessionService } from './remote-session.service';

@Component({
  selector: 'dc-remote-connections-bar',
  imports: [DcIconComponent],
  template: `
    <section class="dc-rcb" aria-label="Active Remote Workspace Session">
      <div class="dc-rcb-row">
        <div class="dc-rcb-status">
          <dc-icon
            name="cloud"
            [size]="13"
            [tone]="
              session.isConnected() ? 'success' : session.isDisconnected() ? 'warning' : 'muted'
            "
          />
          <span class="dc-rcb-label">{{ session.statusBarLabel() }}</span>
          @if (session.status().remoteWorkspaceRoot; as root) {
            <code class="dc-rcb-root">{{ root }}</code>
          }
          @if (session.status().serverVersion; as ver) {
            <span class="dc-rcb-meta">dc-server v{{ ver }}</span>
          }
          @if (session.forwardedPorts().length > 0) {
            <span class="dc-rcb-meta">
              {{ session.forwardedPorts().length }} forwarded port(s)
            </span>
          }
        </div>

        <div class="dc-rcb-actions">
          <button
            type="button"
            class="dc-rcb-btn-primary"
            (click)="openFolderOnHostRequested.emit()"
          >
            <dc-icon name="folder" [size]="12" />
            <span>Open Folder on Host...</span>
          </button>
          @if (session.isDisconnected()) {
            <button type="button" class="dc-rcb-btn" (click)="session.openReconnectDialog()">
              Reconnect
            </button>
          }
          @if (session.isRemote()) {
            <button type="button" class="dc-rcb-btn" (click)="disconnectRequested.emit()">
              Disconnect
            </button>
          }
        </div>
      </div>

      @if (session.bootstrapMessage(); as msg) {
        <div class="dc-rcb-progress" role="status">{{ msg }}</div>
      }

      <div class="dc-rcb-lists">
        <div class="dc-rcb-col">
          <span class="dc-rcb-head">Recent Remote Projects</span>
          @if (session.recentProjects().length === 0) {
            <span class="dc-rcb-empty">No recent remote projects yet.</span>
          } @else {
            <div class="dc-rcb-chips">
              @for (item of session.recentProjects(); track item.id) {
                <button
                  type="button"
                  class="dc-rcb-chip"
                  [title]="item.trustUri"
                  (click)="openRecentRequested.emit(item)"
                >
                  {{ item.label }} · {{ item.name }}
                </button>
              }
            </div>
          }
        </div>

        <div class="dc-rcb-col">
          <span class="dc-rcb-head">WSL Distributions</span>
          @if (session.wslDistros().length === 0) {
            <span class="dc-rcb-empty">No WSL distributions detected.</span>
          } @else {
            <div class="dc-rcb-chips">
              @for (distro of session.wslDistros(); track distro.name) {
                <button
                  type="button"
                  class="dc-rcb-chip"
                  (click)="openWslDistroRequested.emit(distro)"
                >
                  WSL: {{ distro.name }} ({{ distro.state }})
                </button>
              }
            </div>
          }
        </div>
      </div>
    </section>
  `,
  styles: `
    .dc-rcb {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 8px 10px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      font-size: 12px;
    }
    .dc-rcb-row {
      display: flex;
      align-items: center;
      justify-content: space-between;
      flex-wrap: wrap;
      gap: 8px;
    }
    .dc-rcb-status,
    .dc-rcb-actions {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }
    .dc-rcb-label {
      font-weight: 600;
      color: var(--dc-text-primary);
    }
    .dc-rcb-root,
    .dc-rcb-meta {
      font-size: 11px;
      color: var(--dc-text-secondary);
      font-family: var(--dc-font-mono);
    }
    .dc-rcb-btn,
    .dc-rcb-btn-primary,
    .dc-rcb-chip {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      font: inherit;
      font-size: 11px;
      padding: 3px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-default);
      background: var(--dc-bg-elevated);
      color: var(--dc-text-primary);
      cursor: pointer;
    }
    .dc-rcb-btn-primary {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-text-on-accent);
    }
    .dc-rcb-progress {
      font-size: 11px;
      color: var(--dc-text-secondary);
    }
    .dc-rcb-lists {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
      gap: 8px;
    }
    .dc-rcb-col {
      display: flex;
      flex-direction: column;
      gap: 4px;
    }
    .dc-rcb-head {
      font-size: 11px;
      font-weight: 600;
      color: var(--dc-text-secondary);
    }
    .dc-rcb-empty {
      font-size: 11px;
      color: var(--dc-text-muted);
    }
    .dc-rcb-chips {
      display: flex;
      flex-wrap: wrap;
      gap: 4px;
    }
  `,
})
export class RemoteConnectionsBarComponent {
  readonly session = inject(RemoteSessionService);

  readonly openFolderOnHostRequested = output<void>();
  readonly disconnectRequested = output<void>();
  readonly openRecentRequested = output<RemoteRecentProjectItem>();
  readonly openWslDistroRequested = output<WslDistroItem>();
}
