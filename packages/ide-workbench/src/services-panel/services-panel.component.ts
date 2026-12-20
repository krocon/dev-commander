import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import {
  DataGridComponent,
  DcIconComponent,
  DcIconName,
  DcIconTone,
  handleRovingTablistKeydown,
} from '@dev-commander/ui-kit';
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
            [attr.tabindex]="activeTab() === tab.id ? 0 : -1"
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
  styleUrl: './services-panel.component.css',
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
    handleRovingTablistKeydown(
      event,
      this.tabs.map((t) => t.id),
      this.activeTab(),
      (nextTab) => this.activeTab.set(nextTab),
    );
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
