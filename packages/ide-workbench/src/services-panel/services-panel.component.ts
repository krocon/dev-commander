import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import { DataGridComponent, DcIconComponent, DcIconName, DcIconTone } from '@dev-commander/ui-kit';
import {
  ColumnDef,
  SelectionModel,
  Size,
  TableFactory,
  TableModelIf,
  TableOptions,
  px100,
  px170,
  px180,
  px200,
  px220,
  px70,
  px80,
} from '@guiexpert/table';
import {
  IdeProfileItem,
  LayoutPresetItem,
  ListeningPortItem,
  NotificationRecord,
  NotificationSeverity,
  ServicesPanelTab,
} from './services-panel.models';
import { WorkbenchServicesStore } from './services-panel.service';

interface ServicesTabDescriptor {
  readonly id: ServicesPanelTab;
  readonly label: string;
  readonly icon: DcIconName;
}

const SERVICES_TABS: readonly ServicesTabDescriptor[] = [
  { id: 'tasks', label: 'Services & Tasks', icon: 'play' },
  { id: 'ports', label: 'Ports', icon: 'globe' },
  { id: 'profiles', label: 'Profiles & Layouts', icon: 'layout' },
  { id: 'notifications', label: 'Notifications', icon: 'bell' },
];

const SEVERITY_FILTERS: readonly ('all' | NotificationSeverity)[] = [
  'all',
  'error',
  'warning',
  'success',
  'info',
];

@Component({
  selector: 'dc-services-panel',
  imports: [DataGridComponent, DcIconComponent],
  host: {
    class: 'dc-services-panel-host',
  },
  template: `
    <section class="dc-sp-panel" aria-label="Services, Tasks, Ports, Profiles, and Notifications">
      <header class="dc-sp-header">
        <div class="dc-sp-title">
          <dc-icon name="server" [size]="15" tone="accent" />
          <span>Services &amp; Workspace</span>
          <span class="dc-sp-pill dc-sp-pill-ok"> {{ store.runningTasksCount() }} running </span>
          @if (isLightEditActive()) {
            <span class="dc-sp-pill dc-sp-pill-warn" role="status">
              <dc-icon name="file-text" [size]="11" tone="warning" />
              <span>LightEdit{{ lightEditSuffix() }}</span>
            </span>
            <button type="button" class="dc-sp-btn" (click)="exitLightEditRequested.emit()">
              Open Full Project
            </button>
          }
        </div>

        <div class="dc-sp-header-actions">
          <button
            type="button"
            class="dc-sp-chip"
            [class.active]="store.doNotDisturb()"
            [attr.aria-pressed]="store.doNotDisturb()"
            title="Toggle Do Not Disturb mode"
            (click)="store.toggleDoNotDisturb()"
          >
            <dc-icon
              [name]="store.doNotDisturb() ? 'bell-off' : 'bell'"
              [size]="12"
              [tone]="store.doNotDisturb() ? 'warning' : 'default'"
            />
            <span>{{ store.doNotDisturb() ? 'DND On' : 'DND Off' }}</span>
          </button>
        </div>
      </header>

      <div class="dc-sp-tabs" role="tablist" aria-label="Services panel sections">
        @for (tab of tabs; track tab.id) {
          <button
            type="button"
            role="tab"
            class="dc-sp-tab"
            [id]="'dc-sp-tab-' + tab.id"
            [class.active]="activeTab() === tab.id"
            [attr.aria-selected]="activeTab() === tab.id"
            [attr.aria-controls]="'dc-sp-panel-' + tab.id"
            (click)="activeTab.set(tab.id)"
            (keydown)="onTabsKeydown($event)"
          >
            <dc-icon [name]="tab.icon" [size]="13" />
            <span>{{ tab.label }}</span>
            <span
              class="dc-sp-badge"
              [class.unread]="tab.id === 'notifications' && store.unreadCount() > 0"
            >
              {{ tabBadge(tab.id) }}
            </span>
          </button>
        }
      </div>

      <div
        class="dc-sp-body"
        role="tabpanel"
        [id]="'dc-sp-panel-' + activeTab()"
        [attr.aria-labelledby]="'dc-sp-tab-' + activeTab()"
      >
        @switch (activeTab()) {
          @case ('tasks') {
            <div class="dc-sp-toolbar">
              @if (store.selectedTask(); as task) {
                <button
                  type="button"
                  class="dc-sp-btn dc-sp-btn-accent"
                  [disabled]="task.status === 'running'"
                  (click)="store.start(task.id)"
                >
                  <dc-icon name="play" [size]="12" />
                  <span>Start</span>
                </button>
                <button
                  type="button"
                  class="dc-sp-btn dc-sp-btn-danger"
                  [disabled]="task.status !== 'running'"
                  (click)="store.stop(task.id)"
                >
                  <dc-icon name="stop" [size]="12" />
                  <span>Stop</span>
                </button>
                <button type="button" class="dc-sp-btn" (click)="store.restart(task.id)">
                  <dc-icon name="refresh" [size]="12" />
                  <span>Restart</span>
                </button>
                <button type="button" class="dc-sp-btn" (click)="store.clearTaskLogs(task.id)">
                  <dc-icon name="trash" [size]="12" />
                  <span>Clear Logs</span>
                </button>
              }
              <span class="dc-sp-meta">
                Sources: .dev-commander/tasks.json &amp; .vscode/tasks.json
              </span>
            </div>

            <div class="dc-sp-tasks-split">
              <div class="dc-sp-grid-wrap">
                <dc-data-grid
                  [tableModel]="tasksTableModel()"
                  [tableOptions]="tasksTableOptions"
                  ariaLabel="Running services and workspace tasks"
                />
              </div>

              @if (store.selectedTask(); as task) {
                <div class="dc-sp-log-pane">
                  <div class="dc-sp-log-header">
                    <span class="dc-sp-mono">
                      {{ task.label }} - {{ task.command }} {{ task.args.join(' ') }}
                    </span>
                    <span class="dc-sp-status" [attr.data-status]="task.status">
                      {{ task.status.toUpperCase() }}
                    </span>
                  </div>
                  <pre class="dc-sp-log-output">{{
                    task.logs.length > 0
                      ? task.logs.join(
                          '
'
                        )
                      : '(no log output yet)'
                  }}</pre>
                </div>
              }
            </div>
          }

          @case ('ports') {
            <div class="dc-sp-toolbar">
              <input
                type="search"
                class="dc-sp-input"
                placeholder="Filter port, process, or URL (e.g. 1460, 5432, node)..."
                aria-label="Filter listening ports"
                [value]="store.portFilterQuery()"
                (input)="onPortFilterInput($event)"
              />
              <button
                type="button"
                class="dc-sp-btn"
                [disabled]="store.refreshingPorts()"
                (click)="store.refresh()"
              >
                <dc-icon name="refresh" [size]="12" [spin]="store.refreshingPorts()" />
                <span>Refresh</span>
              </button>

              @if (selectedPort(); as portItem) {
                <button
                  type="button"
                  class="dc-sp-btn dc-sp-btn-accent"
                  (click)="portOpenRequested.emit(portItem)"
                >
                  <dc-icon name="external-link" [size]="12" />
                  <span>Open :{{ portItem.port }}</span>
                </button>
                <button
                  type="button"
                  class="dc-sp-btn dc-sp-btn-danger"
                  (click)="stopSelectedPort(portItem.port)"
                >
                  <dc-icon name="stop" [size]="12" />
                  <span>Stop Port</span>
                </button>
              }
            </div>

            <div class="dc-sp-grid-wrap">
              @if (store.filteredPorts().length === 0) {
                <div class="dc-sp-empty">No listening ports match the current filter.</div>
              } @else {
                <dc-data-grid
                  [tableModel]="portsTableModel()"
                  [tableOptions]="portsTableOptions"
                  ariaLabel="Local listening ports table"
                />
              }
            </div>
          }

          @case ('profiles') {
            <div class="dc-sp-profiles-grid">
              <div class="dc-sp-card-col">
                <div class="dc-sp-col-header">
                  <span class="dc-sp-col-title">
                    <dc-icon name="user" [size]="13" tone="accent" />
                    <span>IDE Profiles</span>
                  </span>
                  <div class="dc-sp-inline-form">
                    <input
                      type="text"
                      class="dc-sp-input dc-sp-input-sm"
                      placeholder="New profile..."
                      aria-label="New IDE profile name"
                      [value]="newProfileName()"
                      (input)="onNewProfileInput($event)"
                      (keydown.enter)="createProfile()"
                    />
                    <button
                      type="button"
                      class="dc-sp-btn"
                      [disabled]="newProfileName().trim().length === 0"
                      (click)="createProfile()"
                    >
                      <dc-icon name="plus" [size]="12" />
                      <span>Save</span>
                    </button>
                  </div>
                </div>

                <div class="dc-sp-card-list" role="list" aria-label="IDE profiles">
                  @for (profile of store.profiles(); track profile.id) {
                    <div
                      class="dc-sp-card"
                      role="listitem"
                      [class.active]="store.activeProfileId() === profile.id"
                    >
                      <div class="dc-sp-card-top">
                        <span class="dc-sp-card-name">{{ profile.name }}</span>
                        <div class="dc-sp-btn-row">
                          @if (store.activeProfileId() === profile.id) {
                            <span class="dc-sp-pill dc-sp-pill-ok">Active</span>
                          } @else {
                            <button
                              type="button"
                              class="dc-sp-btn dc-sp-btn-accent"
                              (click)="activateProfile(profile)"
                            >
                              Activate
                            </button>
                          }
                          @if (!profile.builtin) {
                            <button
                              type="button"
                              class="dc-sp-icon-btn"
                              [attr.aria-label]="'Delete profile ' + profile.name"
                              (click)="store.deleteProfile(profile.id)"
                            >
                              <dc-icon name="trash" [size]="12" />
                            </button>
                          }
                        </div>
                      </div>
                      <p class="dc-sp-card-desc">{{ profile.description }}</p>
                      <div class="dc-sp-card-tags">
                        <span class="dc-sp-tag">Theme: {{ profile.ideThemeId }}</span>
                        <span class="dc-sp-tag">Keymap: {{ profile.keymapProfile }}</span>
                        <span class="dc-sp-tag">Icons: {{ profile.iconThemeId }}</span>
                      </div>
                    </div>
                  }
                </div>
              </div>

              <div class="dc-sp-card-col">
                <div class="dc-sp-col-header">
                  <span class="dc-sp-col-title">
                    <dc-icon name="layout" [size]="13" tone="property" />
                    <span>Named Layout Presets</span>
                  </span>
                  <div class="dc-sp-inline-form">
                    <input
                      type="text"
                      class="dc-sp-input dc-sp-input-sm"
                      placeholder="New layout..."
                      aria-label="New layout preset name"
                      [value]="newLayoutName()"
                      (input)="onNewLayoutInput($event)"
                      (keydown.enter)="saveLayout()"
                    />
                    <button
                      type="button"
                      class="dc-sp-btn"
                      [disabled]="newLayoutName().trim().length === 0"
                      (click)="saveLayout()"
                    >
                      <dc-icon name="plus" [size]="12" />
                      <span>Save</span>
                    </button>
                  </div>
                </div>

                <div class="dc-sp-card-list" role="list" aria-label="Named layout presets">
                  @for (preset of store.layouts(); track preset.id) {
                    <div
                      class="dc-sp-card"
                      role="listitem"
                      [class.active]="store.activeLayoutId() === preset.id"
                    >
                      <div class="dc-sp-card-top">
                        <span class="dc-sp-card-name">{{ preset.name }}</span>
                        <div class="dc-sp-btn-row">
                          @if (store.activeLayoutId() === preset.id) {
                            <span class="dc-sp-pill dc-sp-pill-ok">Active</span>
                          } @else {
                            <button
                              type="button"
                              class="dc-sp-btn dc-sp-btn-accent"
                              (click)="activateLayout(preset)"
                            >
                              Apply
                            </button>
                          }
                          @if (!preset.builtin) {
                            <button
                              type="button"
                              class="dc-sp-icon-btn"
                              [attr.aria-label]="'Delete layout ' + preset.name"
                              (click)="store.deleteLayoutPreset(preset.id)"
                            >
                              <dc-icon name="trash" [size]="12" />
                            </button>
                          }
                        </div>
                      </div>
                      <p class="dc-sp-card-desc">{{ preset.description }}</p>
                      <div class="dc-sp-card-tags">
                        <span class="dc-sp-tag">
                          Left: {{ preset.leftDockOpen ? preset.leftToolId : 'hidden' }}
                        </span>
                        <span class="dc-sp-tag">
                          Bottom: {{ preset.bottomDockOpen ? preset.bottomToolId : 'hidden' }}
                        </span>
                        <span class="dc-sp-tag">Splits: {{ preset.editorSplits }}</span>
                      </div>
                    </div>
                  }
                </div>
              </div>
            </div>
          }

          @case ('notifications') {
            <div class="dc-sp-toolbar dc-sp-toolbar-wrap">
              <div class="dc-sp-btn-row" role="group" aria-label="Filter notifications by severity">
                @for (sev of severityFilters; track sev) {
                  <button
                    type="button"
                    class="dc-sp-chip"
                    [class.active]="store.severityFilter() === sev"
                    [attr.aria-pressed]="store.severityFilter() === sev"
                    (click)="store.setSeverityFilter(sev)"
                  >
                    {{ sev === 'all' ? 'All' : sev.toUpperCase() }}
                  </button>
                }
              </div>

              <div class="dc-sp-btn-row dc-sp-push-right">
                <button
                  type="button"
                  class="dc-sp-chip"
                  [class.active]="store.doNotDisturb()"
                  [attr.aria-pressed]="store.doNotDisturb()"
                  (click)="store.toggleDoNotDisturb()"
                >
                  <dc-icon [name]="store.doNotDisturb() ? 'bell-off' : 'bell'" [size]="12" />
                  <span>Do Not Disturb</span>
                </button>
                <button
                  type="button"
                  class="dc-sp-btn"
                  [disabled]="store.unreadCount() === 0"
                  (click)="store.markAllRead()"
                >
                  <dc-icon name="check" [size]="12" />
                  <span>Mark All Read</span>
                </button>
                <button
                  type="button"
                  class="dc-sp-btn"
                  [disabled]="store.notifications().length === 0"
                  (click)="store.clearAll()"
                >
                  <dc-icon name="trash" [size]="12" />
                  <span>Clear All</span>
                </button>
              </div>
            </div>

            <div class="dc-sp-notif-list" role="list" aria-label="Notifications log">
              @for (item of store.filteredNotifications(); track item.id) {
                <div class="dc-sp-notif-row" role="listitem" [class.unread]="!item.read">
                  <dc-icon
                    [name]="severityIcon(item.severity)"
                    [tone]="severityTone(item.severity)"
                    [size]="15"
                  />
                  <div class="dc-sp-notif-copy">
                    <div class="dc-sp-notif-head">
                      <span class="dc-sp-notif-title">{{ item.title }}</span>
                      <span class="dc-sp-tag">{{ item.source }}</span>
                      @if (item.suppressedByDnd) {
                        <span class="dc-sp-tag">Muted by DND</span>
                      }
                    </div>
                    <p class="dc-sp-notif-msg">{{ item.message }}</p>
                  </div>
                  <div class="dc-sp-btn-row">
                    @if (item.actionLabel) {
                      <button
                        type="button"
                        class="dc-sp-btn dc-sp-btn-accent"
                        (click)="triggerNotificationAction(item)"
                      >
                        {{ item.actionLabel }}
                      </button>
                    }
                    @if (!item.read) {
                      <button
                        type="button"
                        class="dc-sp-icon-btn"
                        [attr.aria-label]="'Mark notification read: ' + item.title"
                        title="Mark as read"
                        (click)="store.markRead(item.id)"
                      >
                        <dc-icon name="check" [size]="12" />
                      </button>
                    }
                    <button
                      type="button"
                      class="dc-sp-icon-btn"
                      [attr.aria-label]="'Dismiss notification: ' + item.title"
                      title="Dismiss"
                      (click)="store.removeNotification(item.id)"
                    >
                      <dc-icon name="close" [size]="12" />
                    </button>
                  </div>
                </div>
              } @empty {
                <div class="dc-sp-empty">
                  <dc-icon name="bell" [size]="18" tone="muted" />
                  <span>No notifications in this view.</span>
                </div>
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
      width: 100%;
      height: 100%;
      min-width: 0;
      min-height: 0;
    }

    .dc-sp-panel {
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

    .dc-sp-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      padding: 3px 8px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-wrap: nowrap;
      overflow-x: auto;
      scrollbar-width: none;
      flex-shrink: 0;
    }

    .dc-sp-title,
    .dc-sp-header-actions,
    .dc-sp-btn-row,
    .dc-sp-inline-form {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }

    .dc-sp-title {
      font-weight: 600;
    }

    .dc-sp-pill {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      padding: 1px 7px;
      border-radius: 999px;
      font-size: 10px;
      font-weight: 600;
    }

    .dc-sp-pill-ok {
      background: color-mix(in oklab, var(--dc-success) 16%, var(--dc-bg-surface));
      color: var(--dc-success);
    }

    .dc-sp-pill-warn {
      background: color-mix(in oklab, var(--dc-warning) 18%, var(--dc-bg-surface));
      color: var(--dc-warning);
    }

    .dc-sp-tabs {
      display: flex;
      align-items: center;
      gap: 2px;
      padding: 2px 8px 0;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      overflow-x: auto;
      scrollbar-width: none;
      flex-shrink: 0;
    }

    .dc-sp-tab {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      padding: 3px 8px;
      border: 1px solid transparent;
      border-bottom: 2px solid transparent;
      border-radius: var(--dc-radius-sm) var(--dc-radius-sm) 0 0;
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 11px;
      font-weight: 500;
      cursor: pointer;
      white-space: nowrap;
      flex-shrink: 0;
    }

    .dc-sp-tab:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-sp-tab.active {
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      border-color: var(--dc-border-subtle);
      border-bottom-color: var(--dc-accent);
      font-weight: 600;
    }

    .dc-sp-badge {
      padding: 0 5px;
      border-radius: 999px;
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 10px;
    }

    .dc-sp-badge.unread {
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
    }

    .dc-sp-body {
      flex: 1;
      min-height: 0;
      display: flex;
      flex-direction: column;
      overflow: hidden;
    }

    .dc-sp-toolbar {
      display: flex;
      align-items: center;
      gap: 5px;
      padding: 3px 8px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-sp-toolbar-wrap {
      flex-wrap: wrap;
    }

    .dc-sp-push-right {
      margin-left: auto;
    }

    .dc-sp-meta {
      margin-left: auto;
      font-size: 11px;
      color: var(--dc-text-muted);
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
    }

    .dc-sp-input {
      flex: 1;
      min-width: 140px;
      height: 24px;
      padding: 2px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 12px;
    }

    .dc-sp-input-sm {
      width: 130px;
      min-width: 100px;
      flex: none;
    }

    .dc-sp-btn,
    .dc-sp-chip,
    .dc-sp-icon-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      gap: 4px;
      height: 24px;
      padding: 0 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-sp-icon-btn {
      width: 22px;
      height: 22px;
      padding: 0;
      border-color: transparent;
      background: transparent;
      color: var(--dc-text-muted);
    }

    .dc-sp-chip {
      height: 22px;
      padding: 0 7px;
      color: var(--dc-text-muted);
    }

    .dc-sp-chip.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      color: var(--dc-text);
      font-weight: 600;
    }

    .dc-sp-btn-accent {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-weight: 600;
    }

    .dc-sp-btn-danger {
      border-color: var(--dc-danger);
      color: var(--dc-danger);
    }

    .dc-sp-btn:hover:not(:disabled),
    .dc-sp-chip:hover,
    .dc-sp-icon-btn:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-sp-btn-accent:hover:not(:disabled) {
      filter: brightness(1.06);
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
    }

    .dc-sp-btn:disabled {
      opacity: 0.45;
      cursor: not-allowed;
    }

    .dc-sp-tab:focus-visible,
    .dc-sp-btn:focus-visible,
    .dc-sp-chip:focus-visible,
    .dc-sp-icon-btn:focus-visible,
    .dc-sp-input:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-sp-tasks-split {
      flex: 1;
      min-height: 0;
      display: grid;
      grid-template-rows: minmax(0, 1.35fr) minmax(0, 0.65fr);
      overflow: hidden;
    }

    @container (min-width: 1120px) {
      .dc-sp-tasks-split {
        grid-template-columns: minmax(820px, 2.5fr) minmax(240px, 1fr);
        grid-template-rows: minmax(0, 1fr);
      }

      .dc-sp-log-pane {
        border-top: none;
        border-left: 1px solid var(--dc-border);
      }
    }

    .dc-sp-grid-wrap {
      flex: 1;
      min-height: 0;
      overflow: hidden;
    }

    .dc-sp-log-pane {
      display: flex;
      flex-direction: column;
      border-top: 1px solid var(--dc-border);
      min-height: 0;
      overflow: hidden;
    }

    .dc-sp-log-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 4px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-sp-status {
      font-family: var(--dc-font-mono);
      font-size: 10px;
      font-weight: 700;
      color: var(--dc-text-muted);
    }

    .dc-sp-status[data-status='running'] {
      color: var(--dc-success);
    }

    .dc-sp-status[data-status='failed'] {
      color: var(--dc-danger);
    }

    .dc-sp-log-output {
      flex: 1;
      margin: 0;
      padding: 8px 10px;
      overflow: auto;
      background: var(--term-bg);
      color: var(--term-fg);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      line-height: 1.45;
    }

    .dc-sp-profiles-grid {
      flex: 1;
      min-height: 0;
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(260px, 1fr));
      grid-auto-rows: minmax(0, 1fr);
      overflow: hidden;
    }

    .dc-sp-card-col {
      display: flex;
      flex-direction: column;
      border-right: 1px solid var(--dc-border-subtle);
      min-width: 0;
      min-height: 0;
      overflow: hidden;
    }

    .dc-sp-col-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 6px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-wrap: wrap;
    }

    .dc-sp-col-title {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      font-size: 12px;
      font-weight: 600;
    }

    .dc-sp-card-list,
    .dc-sp-notif-list {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 8px 10px;
      overflow-y: auto;
      min-height: 0;
      flex: 1;
    }

    .dc-sp-card {
      padding: 8px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
    }

    .dc-sp-card.active {
      border-color: var(--dc-accent);
      background: var(--dc-bg-selected);
    }

    .dc-sp-card-top {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
    }

    .dc-sp-card-name,
    .dc-sp-notif-title {
      font-weight: 600;
      font-size: 12px;
    }

    .dc-sp-card-desc,
    .dc-sp-notif-msg {
      margin: 4px 0 6px;
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-sp-card-tags {
      display: flex;
      flex-wrap: wrap;
      gap: 4px;
    }

    .dc-sp-tag {
      padding: 1px 6px;
      border-radius: 3px;
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      font-family: var(--dc-font-mono);
      font-size: 10px;
      color: var(--dc-text-muted);
    }

    .dc-sp-notif-row {
      display: flex;
      align-items: flex-start;
      gap: 8px;
      padding: 8px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
    }

    .dc-sp-notif-row.unread {
      border-left: 3px solid var(--dc-accent);
      background: var(--dc-bg-surface);
    }

    .dc-sp-notif-copy {
      flex: 1;
      min-width: 0;
    }

    .dc-sp-notif-head {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }

    .dc-sp-mono {
      font-family: var(--dc-font-mono);
      font-size: 11px;
    }

    .dc-sp-empty {
      display: flex;
      flex-direction: column;
      align-items: center;
      gap: 6px;
      padding: 24px 16px;
      color: var(--dc-text-muted);
      font-size: 12px;
    }
  `,
})
export class ServicesPanelComponent {
  readonly store = inject(WorkbenchServicesStore);

  readonly initialTab = input<ServicesPanelTab>('tasks');
  readonly lightEditMode = input<boolean>(false);
  readonly lightEditFileName = input<string | null>(null);

  readonly profileActivated = output<IdeProfileItem>();
  readonly layoutActivated = output<LayoutPresetItem>();
  readonly portOpenRequested = output<ListeningPortItem>();
  readonly notificationAction = output<NotificationRecord>();
  readonly exitLightEditRequested = output<void>();

  readonly tabs = SERVICES_TABS;
  readonly severityFilters = SEVERITY_FILTERS;

  readonly activeTab = signal<ServicesPanelTab>('tasks');
  readonly selectedPortIndex = signal<number>(0);
  readonly newProfileName = signal<string>('');
  readonly newLayoutName = signal<string>('');

  readonly isLightEditActive = computed<boolean>(
    () => this.lightEditMode() || this.store.lightEditMode(),
  );

  readonly lightEditSuffix = computed<string>(() => {
    const file = this.lightEditFileName() ?? this.store.lightEditFilePath();
    if (!file) {
      return '';
    }
    const clean = file.replace(/\\/g, '/');
    const base = clean.slice(clean.lastIndexOf('/') + 1);
    return base ? `: ${base}` : '';
  });

  readonly selectedPort = computed<ListeningPortItem | null>(() => {
    const list = this.store.filteredPorts();
    return list[this.selectedPortIndex()] ?? list[0] ?? null;
  });

  readonly tasksTableOptions: Partial<TableOptions> = this.createRowSelectionOptions((rowIndex) => {
    const task = this.store.tasks()[rowIndex];
    if (task) {
      this.store.selectTask(task.id);
    }
  });

  readonly tasksTableModel = computed<TableModelIf>(() => {
    const rows = this.store.tasks().map((task) => ({
      status: task.status.toUpperCase(),
      label: task.label,
      group: task.group,
      command: `${task.command} ${task.args.join(' ')}`.trim(),
      port: task.port !== undefined ? `:${task.port}` : '-',
      source: task.source,
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'status', headerLabel: 'Status', width: px80 }),
        ColumnDef.create({ property: 'label', headerLabel: 'Service / Task', width: px170 }),
        ColumnDef.create({ property: 'group', headerLabel: 'Group', width: px70 }),
        ColumnDef.create({ property: 'command', headerLabel: 'Command', width: px200 }),
        ColumnDef.create({ property: 'port', headerLabel: 'Port', width: px70 }),
        ColumnDef.create({
          property: 'source',
          headerLabel: 'Source',
          width: new Size(1, 'weight'),
          minWidth: px220,
        }),
      ],
    });
  });

  readonly portsTableOptions: Partial<TableOptions> = this.createRowSelectionOptions((rowIndex) => {
    this.selectedPortIndex.set(rowIndex);
  });

  readonly portsTableModel = computed<TableModelIf>(() => {
    const rows = this.store.filteredPorts().map((item) => ({
      port: `:${item.port}`,
      protocol: item.protocol,
      address: item.address,
      process: item.processName,
      pid: item.pid !== null ? String(item.pid) : '-',
      url: item.url,
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'port', headerLabel: 'Port', width: px80 }),
        ColumnDef.create({ property: 'protocol', headerLabel: 'Proto', width: px70 }),
        ColumnDef.create({ property: 'address', headerLabel: 'Address', width: px100 }),
        ColumnDef.create({ property: 'process', headerLabel: 'Process', width: px180 }),
        ColumnDef.create({ property: 'pid', headerLabel: 'PID', width: px80 }),
        ColumnDef.create({
          property: 'url',
          headerLabel: 'Endpoint URL',
          width: new Size(1, 'weight'),
          minWidth: px220,
        }),
      ],
    });
  });

  constructor() {
    effect(() => {
      this.activeTab.set(this.initialTab());
    });
  }

  tabBadge(tab: ServicesPanelTab): number {
    switch (tab) {
      case 'tasks':
        return this.store.tasks().length;
      case 'ports':
        return this.store.filteredPorts().length;
      case 'profiles':
        return this.store.profiles().length + this.store.layouts().length;
      case 'notifications':
        return this.store.unreadCount();
    }
  }

  onTabsKeydown(event: KeyboardEvent): void {
    const idx = this.tabs.findIndex((t) => t.id === this.activeTab());
    if (event.key === 'ArrowRight') {
      event.preventDefault();
      this.activeTab.set(this.tabs[(idx + 1) % this.tabs.length].id);
    } else if (event.key === 'ArrowLeft') {
      event.preventDefault();
      this.activeTab.set(this.tabs[(idx - 1 + this.tabs.length) % this.tabs.length].id);
    }
  }

  onPortFilterInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.store.setPortFilterQuery(inputEl.value);
    this.selectedPortIndex.set(0);
  }

  stopSelectedPort(port: number): void {
    this.store.stopPort(port);
    this.selectedPortIndex.set(0);
  }

  onNewProfileInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.newProfileName.set(inputEl.value);
  }

  createProfile(): void {
    const created = this.store.createProfile(this.newProfileName());
    if (!created) {
      return;
    }
    this.newProfileName.set('');
    this.profileActivated.emit(created);
  }

  activateProfile(profile: IdeProfileItem): void {
    const activated = this.store.activateProfile(profile.id);
    if (activated) {
      this.profileActivated.emit(activated);
    }
  }

  onNewLayoutInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.newLayoutName.set(inputEl.value);
  }

  saveLayout(): void {
    const created = this.store.saveLayoutPreset(this.newLayoutName());
    if (!created) {
      return;
    }
    this.newLayoutName.set('');
    this.layoutActivated.emit(created);
  }

  activateLayout(layout: LayoutPresetItem): void {
    const activated = this.store.activateLayout(layout.id);
    if (activated) {
      this.layoutActivated.emit(activated);
    }
  }

  triggerNotificationAction(item: NotificationRecord): void {
    this.store.markRead(item.id);
    this.notificationAction.emit(item);
  }

  severityIcon(severity: NotificationSeverity): DcIconName {
    switch (severity) {
      case 'error':
        return 'error';
      case 'warning':
        return 'warning';
      case 'success':
        return 'check-circle';
      case 'info':
        return 'info';
    }
  }

  severityTone(severity: NotificationSeverity): DcIconTone {
    switch (severity) {
      case 'error':
        return 'danger';
      case 'warning':
        return 'warning';
      case 'success':
        return 'success';
      case 'info':
        return 'accent';
    }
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
