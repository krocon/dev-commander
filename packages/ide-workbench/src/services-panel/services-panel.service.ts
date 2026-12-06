import { Injectable, InjectionToken, computed, inject, signal } from '@angular/core';
import {
  IdeProfileItem,
  LayoutPresetItem,
  ListeningPortItem,
  NotificationRecord,
  NotificationSeverity,
  PushNotificationInput,
  WorkspaceTaskGroup,
  WorkspaceTaskItem,
} from './services-panel.models';

export interface BackendProfileStoreState {
  readonly activeProfileId: string;
  readonly activeLayoutId: string;
  readonly profiles: readonly IdeProfileItem[];
  readonly layouts: readonly LayoutPresetItem[];
}

export interface WorkbenchServicesBackendApi {
  loadTasks(workspaceRoot: string): Promise<readonly WorkspaceTaskItem[]>;
  detectListeningPorts(): Promise<readonly ListeningPortItem[]>;
  loadProfiles(): Promise<BackendProfileStoreState>;
  saveProfiles(state: BackendProfileStoreState): Promise<BackendProfileStoreState>;
}

export const WORKBENCH_SERVICES_BACKEND_API =
  new InjectionToken<WorkbenchServicesBackendApi | null>('DC_WORKBENCH_SERVICES_BACKEND_API', {
    providedIn: 'root',
    factory: () => null,
  });

const INITIAL_TASKS: readonly WorkspaceTaskItem[] = [
  {
    id: 'task-dev-server',
    label: 'IDE Web Dev Server',
    command: 'pnpm',
    args: ['start'],
    cwd: 'apps/ide',
    group: 'dev',
    source: '.dev-commander/tasks.json',
    isBackground: true,
    status: 'running',
    pid: 41280,
    port: 1460,
    startedAtMs: Date.now() - 1_800_000,
    logs: [
      '[23:00:02] > pnpm --filter @dev-commander/ide start',
      '[23:00:05] Application bundle generation complete. [1.942 seconds]',
      '[23:00:05] Watch mode enabled. Listening on http://localhost:1460/',
    ],
  },
  {
    id: 'task-api-gateway',
    label: 'Workspace API Service',
    command: 'node',
    args: ['scripts/dev-api.mjs', '--port', '3000'],
    group: 'service',
    source: '.vscode/tasks.json',
    isBackground: true,
    status: 'running',
    pid: 41312,
    port: 3000,
    startedAtMs: Date.now() - 1_500_000,
    logs: [
      '[23:05:11] API gateway listening on http://localhost:3000',
      '[23:05:14] Health endpoint ready: GET /api/health -> 200 OK',
    ],
  },
  {
    id: 'task-postgres',
    label: 'PostgreSQL Local Container',
    command: 'docker',
    args: ['compose', 'up', 'postgres'],
    group: 'service',
    source: 'service',
    isBackground: true,
    status: 'running',
    pid: 18420,
    port: 5432,
    startedAtMs: Date.now() - 7_200_000,
    logs: ['[21:17:04] database system is ready to accept connections on port 5432'],
  },
  {
    id: 'task-cargo-check',
    label: 'Cargo Workspace Test',
    command: 'cargo',
    args: ['test', '--workspace'],
    group: 'test',
    source: '.vscode/tasks.json',
    isBackground: false,
    status: 'completed',
    logs: [
      '[23:12:41] Running unittests across dc-core, dc-editor-core, dc-diff, dc-git',
      '[23:12:48] test result: ok. 0 failed; 0 ignored',
    ],
  },
  {
    id: 'task-vitest-watch',
    label: 'Vitest Unit Watch',
    command: 'pnpm',
    args: ['test:watch'],
    group: 'test',
    source: '.dev-commander/tasks.json',
    isBackground: true,
    status: 'stopped',
    logs: ['[idle] Press Start to launch Vitest watcher.'],
  },
];

const INITIAL_PORTS: readonly ListeningPortItem[] = [
  {
    port: 1460,
    protocol: 'TCP',
    address: '127.0.0.1',
    pid: 41280,
    processName: 'node (ng serve)',
    url: 'http://localhost:1460',
    serviceLabel: 'IDE Web Dev Server',
    state: 'listening',
  },
  {
    port: 3000,
    protocol: 'TCP',
    address: '127.0.0.1',
    pid: 41312,
    processName: 'node (dev-api)',
    url: 'http://localhost:3000',
    serviceLabel: 'Workspace API Service',
    state: 'listening',
  },
  {
    port: 5432,
    protocol: 'TCP',
    address: '127.0.0.1',
    pid: 18420,
    processName: 'postgres',
    url: 'postgres://localhost:5432',
    serviceLabel: 'PostgreSQL Local',
    state: 'listening',
  },
  {
    port: 6379,
    protocol: 'TCP',
    address: '127.0.0.1',
    pid: 18495,
    processName: 'redis-server',
    url: 'redis://localhost:6379',
    serviceLabel: 'Redis Cache',
    state: 'listening',
  },
  {
    port: 9229,
    protocol: 'TCP',
    address: '127.0.0.1',
    pid: 41312,
    processName: 'node --inspect',
    url: 'ws://localhost:9229',
    serviceLabel: 'DAP Node Inspector',
    state: 'listening',
  },
];

const BUILTIN_PROFILES: readonly IdeProfileItem[] = [
  {
    id: 'default',
    name: 'Default',
    description: 'Balanced WebStorm / Islands workspace with full tool windows and diagnostics.',
    builtin: true,
    ideThemeId: 'islands-light',
    editorSchemeId: 'islands-light',
    iconThemeId: 'islands',
    keymapProfile: 'jetbrains-mac',
    layoutPresetId: 'coding-focus',
    formatOnSave: true,
    activeToolWindows: ['project', 'git', 'terminal', 'problems'],
  },
  {
    id: 'fullstack-ts',
    name: 'Fullstack TypeScript',
    description: 'Angular 22, TypeScript LSP, HTTP Client, Database Studio, and npm/pnpm scripts.',
    builtin: true,
    ideThemeId: 'islands-dark',
    editorSchemeId: 'one-dark',
    iconThemeId: 'material',
    keymapProfile: 'vscode',
    layoutPresetId: 'database-api',
    formatOnSave: true,
    activeToolWindows: ['project', 'npm-scripts', 'database', 'services', 'problems'],
  },
  {
    id: 'rust-systems',
    name: 'Rust Systems',
    description:
      'Cargo crates, rust-analyzer diagnostics, Call Hierarchy, and integrated debugger.',
    builtin: true,
    ideThemeId: 'darcula',
    editorSchemeId: 'darcula',
    iconThemeId: 'codicons',
    keymapProfile: 'jetbrains-mac',
    layoutPresetId: 'debugging',
    formatOnSave: true,
    activeToolWindows: ['project', 'structure', 'problems', 'terminal', 'power-tools'],
  },
  {
    id: 'minimal',
    name: 'Minimal',
    description:
      'Distraction-free single-pane writing and rapid file inspection with LightEdit ergonomics.',
    builtin: true,
    ideThemeId: 'quiet-light',
    editorSchemeId: 'quiet-light',
    iconThemeId: 'monochrome-hc',
    keymapProfile: 'jetbrains-mac',
    layoutPresetId: 'coding-focus',
    formatOnSave: false,
    activeToolWindows: ['project'],
  },
];

const BUILTIN_LAYOUTS: readonly LayoutPresetItem[] = [
  {
    id: 'coding-focus',
    name: 'Coding Focus',
    description: 'Left Project Explorer open, wide editor canvas, collapsed right & bottom docks.',
    builtin: true,
    leftDockOpen: true,
    leftToolId: 'project',
    rightDockOpen: false,
    rightToolId: 'ai',
    bottomDockOpen: false,
    bottomToolId: 'terminal',
    editorSplits: 1,
  },
  {
    id: 'debugging',
    name: 'Debugging',
    description: 'Bottom Debugger/Terminal console expanded alongside Structure and Problems.',
    builtin: true,
    leftDockOpen: true,
    leftToolId: 'structure',
    rightDockOpen: true,
    rightToolId: 'services',
    bottomDockOpen: true,
    bottomToolId: 'terminal',
    editorSplits: 1,
  },
  {
    id: 'git-review',
    name: 'Git Review',
    description:
      'Side-by-side split editor with Git Log, Diff, and Timeline open in the bottom dock.',
    builtin: true,
    leftDockOpen: true,
    leftToolId: 'project',
    rightDockOpen: false,
    rightToolId: 'power-tools',
    bottomDockOpen: true,
    bottomToolId: 'git',
    editorSplits: 2,
  },
  {
    id: 'database-api',
    name: 'Database & API',
    description: 'Database Studio docked on the right with Services & Ports monitor on the bottom.',
    builtin: true,
    leftDockOpen: true,
    leftToolId: 'project',
    rightDockOpen: true,
    rightToolId: 'database',
    bottomDockOpen: true,
    bottomToolId: 'services',
    editorSplits: 2,
  },
];

const INITIAL_NOTIFICATIONS: readonly NotificationRecord[] = [
  {
    id: 'notif-1',
    title: 'Dev Server Ready',
    message: 'IDE Web Dev Server is listening on http://localhost:1460',
    severity: 'success',
    source: 'Services',
    timestampMs: Date.now() - 240_000,
    read: false,
    actionLabel: 'Open Browser',
    actionCommandId: 'services.openPort.1460',
  },
  {
    id: 'notif-2',
    title: 'Workspace Tasks Loaded',
    message: 'Imported 3 tasks from .dev-commander/tasks.json and .vscode/tasks.json.',
    severity: 'info',
    source: 'Tasks Runner',
    timestampMs: Date.now() - 600_000,
    read: false,
  },
  {
    id: 'notif-3',
    title: 'Shortcut Tip',
    message: 'Press Ctrl+Tab to jump between Tool Windows and Open Tabs via Switcher.',
    severity: 'info',
    source: 'Shortcut Trainer',
    timestampMs: Date.now() - 1_200_000,
    read: true,
  },
  {
    id: 'notif-4',
    title: 'Port 5432 Active',
    message: 'Detected local PostgreSQL listener on 127.0.0.1:5432.',
    severity: 'warning',
    source: 'Port Monitor',
    timestampMs: Date.now() - 2_400_000,
    read: true,
  },
];

function timestampTag(): string {
  const now = new Date();
  const hh = String(now.getHours()).padStart(2, '0');
  const mm = String(now.getMinutes()).padStart(2, '0');
  const ss = String(now.getSeconds()).padStart(2, '0');
  return `[${hh}:${mm}:${ss}]`;
}

@Injectable({ providedIn: 'root' })
export class WorkbenchServicesStore {
  private readonly backend = inject(WORKBENCH_SERVICES_BACKEND_API, { optional: true });
  private idSeq = 200;
  private pidSeq = 42000;

  readonly isDesktopBacked = this.backend !== null;
  readonly workspaceRoot = signal<string>('');

  // --- Services & Workspace Tasks ---
  readonly tasks = signal<readonly WorkspaceTaskItem[]>(this.backend ? [] : INITIAL_TASKS);
  readonly selectedTaskId = signal<string | null>(
    this.backend ? null : (INITIAL_TASKS[0]?.id ?? null),
  );

  readonly selectedTask = computed<WorkspaceTaskItem | null>(() => {
    const id = this.selectedTaskId();
    const list = this.tasks();
    if (!id) {
      return list[0] ?? null;
    }
    return list.find((task) => task.id === id) ?? list[0] ?? null;
  });

  readonly runningTasksCount = computed<number>(
    () => this.tasks().filter((task) => task.status === 'running').length,
  );

  // --- Listening Ports ---
  readonly ports = signal<readonly ListeningPortItem[]>(this.backend ? [] : INITIAL_PORTS);
  readonly portFilterQuery = signal<string>('');
  readonly refreshingPorts = signal<boolean>(false);

  readonly filteredPorts = computed<readonly ListeningPortItem[]>(() => {
    const query = this.portFilterQuery().trim().toLowerCase();
    const list = this.ports();
    if (!query) {
      return list;
    }
    return list.filter(
      (item) =>
        String(item.port).includes(query) ||
        item.processName.toLowerCase().includes(query) ||
        item.address.toLowerCase().includes(query) ||
        item.url.toLowerCase().includes(query) ||
        (item.serviceLabel?.toLowerCase().includes(query) ?? false),
    );
  });

  // --- IDE Profiles & Layout Presets ---
  readonly profiles = signal<readonly IdeProfileItem[]>(BUILTIN_PROFILES);
  readonly activeProfileId = signal<string>(BUILTIN_PROFILES[0].id);
  readonly activeProfile = computed<IdeProfileItem>(
    () => this.profiles().find((p) => p.id === this.activeProfileId()) ?? this.profiles()[0],
  );

  readonly layouts = signal<readonly LayoutPresetItem[]>(BUILTIN_LAYOUTS);
  readonly activeLayoutId = signal<string>(BUILTIN_LAYOUTS[0].id);
  readonly activeLayout = computed<LayoutPresetItem>(
    () => this.layouts().find((l) => l.id === this.activeLayoutId()) ?? this.layouts()[0],
  );

  // --- Notifications Center ---
  readonly notifications = signal<readonly NotificationRecord[]>(
    this.backend ? [] : INITIAL_NOTIFICATIONS,
  );
  readonly doNotDisturb = signal<boolean>(false);
  readonly severityFilter = signal<'all' | NotificationSeverity>('all');

  resetWorkspace(): void {
    this.workspaceRoot.set('');
    if (this.backend) {
      this.tasks.set([]);
      this.selectedTaskId.set(null);
    }
  }

  /** Hydrates workspace tasks, live OS listening ports, and persisted profiles from Rust. */
  async hydrateWorkspace(workspaceRoot: string): Promise<void> {
    const clean = workspaceRoot.trim();
    if (clean) {
      this.workspaceRoot.set(clean);
    }
    const backend = this.backend;
    if (!backend) {
      return;
    }

    const [tasksRes, portsRes, profilesRes] = await Promise.allSettled([
      clean ? backend.loadTasks(clean) : Promise.resolve([]),
      backend.detectListeningPorts(),
      backend.loadProfiles(),
    ]);

    if (tasksRes.status === 'fulfilled') {
      this.tasks.set(tasksRes.value);
      this.selectedTaskId.set(tasksRes.value[0]?.id ?? null);
    }

    if (portsRes.status === 'fulfilled') {
      this.ports.set(portsRes.value);
    }

    if (profilesRes.status === 'fulfilled') {
      const store = profilesRes.value;
      if (store.profiles.length > 0) {
        this.profiles.set(store.profiles);
      }
      if (store.layouts.length > 0) {
        this.layouts.set(store.layouts);
      }
      if (store.activeProfileId) {
        this.activeProfileId.set(store.activeProfileId);
      }
      if (store.activeLayoutId) {
        this.activeLayoutId.set(store.activeLayoutId);
      }
    }
  }

  readonly unreadCount = computed<number>(
    () => this.notifications().filter((item) => !item.read).length,
  );

  readonly filteredNotifications = computed<readonly NotificationRecord[]>(() => {
    const filter = this.severityFilter();
    const list = this.notifications();
    if (filter === 'all') {
      return list;
    }
    return list.filter((item) => item.severity === filter);
  });

  // --- LightEdit Indicator State ---
  readonly lightEditMode = signal<boolean>(false);
  readonly lightEditFilePath = signal<string | null>(null);

  private taskExecutionDelegate:
    ((action: 'start' | 'stop' | 'restart', task: WorkspaceTaskItem) => void) | null = null;
  private portStopDelegate: ((port: ListeningPortItem) => void) | null = null;

  setTaskExecutionDelegate(
    delegate: ((action: 'start' | 'stop' | 'restart', task: WorkspaceTaskItem) => void) | null,
  ): void {
    this.taskExecutionDelegate = delegate;
  }

  setPortStopDelegate(delegate: ((port: ListeningPortItem) => void) | null): void {
    this.portStopDelegate = delegate;
  }

  // --- Services & Tasks Operations ---
  selectTask(id: string): void {
    this.selectedTaskId.set(id);
  }

  start(id: string): WorkspaceTaskItem | null {
    const existing = this.tasks().find((t) => t.id === id);
    if (!existing) {
      return null;
    }

    const cmdLine = [existing.command, ...existing.args].join(' ').trim();
    if (this.backend) {
      this.taskExecutionDelegate?.('start', existing);
      const nextLog = this.taskExecutionDelegate
        ? `${timestampTag()} Launched "${existing.label}" in terminal (${cmdLine})`
        : `${timestampTag()} No terminal runner attached for "${existing.label}" (${cmdLine})`;
      let updated: WorkspaceTaskItem | null = null;
      this.tasks.update((prev) =>
        prev.map((task) => {
          if (task.id !== id) {
            return task;
          }
          updated = {
            ...task,
            status: this.taskExecutionDelegate ? 'running' : task.status,
            startedAtMs: this.taskExecutionDelegate ? Date.now() : task.startedAtMs,
            logs: [...task.logs, nextLog].slice(-200),
          };
          return updated;
        }),
      );
      this.pushNotification({
        title: this.taskExecutionDelegate ? 'Service Launched' : 'Service Runner Unavailable',
        message: this.taskExecutionDelegate
          ? `Dispatched "${existing.label}" (${cmdLine}) to integrated terminal.`
          : `Could not run "${existing.label}" without an attached terminal runner.`,
        severity: this.taskExecutionDelegate ? 'success' : 'warning',
        source: 'Services',
      });
      return updated;
    }

    const pid = existing.pid ?? ++this.pidSeq;
    const nextLog = `${timestampTag()} Started "${existing.label}" (${cmdLine}) [pid=${pid}]`;
    let updated: WorkspaceTaskItem | null = null;

    this.tasks.update((prev) =>
      prev.map((task) => {
        if (task.id !== id) {
          return task;
        }
        updated = {
          ...task,
          status: 'running',
          pid,
          startedAtMs: Date.now(),
          logs: [...task.logs, nextLog].slice(-200),
        };
        return updated;
      }),
    );

    if (existing.port !== undefined) {
      this.ensurePortPresent(existing.port, existing.label, existing.command, pid);
    }

    this.pushNotification({
      title: 'Service Started',
      message: `${existing.label} is running (PID ${pid}).`,
      severity: 'success',
      source: 'Services',
    });

    return updated;
  }

  stop(id: string): WorkspaceTaskItem | null {
    const existing = this.tasks().find((t) => t.id === id);
    if (!existing) {
      return null;
    }

    if (this.backend) {
      this.taskExecutionDelegate?.('stop', existing);
    }

    const nextLog = `${timestampTag()} Stopped "${existing.label}"`;
    let updated: WorkspaceTaskItem | null = null;

    this.tasks.update((prev) =>
      prev.map((task) => {
        if (task.id !== id) {
          return task;
        }
        updated = {
          ...task,
          status: 'stopped',
          pid: undefined,
          logs: [...task.logs, nextLog].slice(-200),
        };
        return updated;
      }),
    );

    if (!this.backend && existing.port !== undefined) {
      this.ports.update((prev) => prev.filter((item) => item.port !== existing.port));
    }

    this.pushNotification({
      title: 'Service Stopped',
      message: `${existing.label} has been stopped.`,
      severity: 'info',
      source: 'Services',
    });

    return updated;
  }

  restart(id: string): WorkspaceTaskItem | null {
    const existing = this.tasks().find((t) => t.id === id);
    if (!existing) {
      return null;
    }
    this.appendTaskLog(id, `${timestampTag()} Restarting "${existing.label}"...`);
    if (this.backend && this.taskExecutionDelegate) {
      this.taskExecutionDelegate('restart', existing);
      this.stop(id);
      return this.start(id);
    }
    this.stop(id);
    return this.start(id);
  }

  appendTaskLog(id: string, line: string): void {
    this.tasks.update((prev) =>
      prev.map((task) =>
        task.id === id ? { ...task, logs: [...task.logs, line].slice(-200) } : task,
      ),
    );
  }

  clearTaskLogs(id: string): void {
    this.tasks.update((prev) =>
      prev.map((task) => (task.id === id ? { ...task, logs: [] } : task)),
    );
  }

  addTask(
    label: string,
    command: string,
    args: readonly string[] = [],
    group: WorkspaceTaskGroup = 'other',
  ): WorkspaceTaskItem {
    const item: WorkspaceTaskItem = {
      id: this.nextId('task'),
      label: label.trim() || 'Custom Task',
      command: command.trim() || 'echo',
      args,
      group,
      source: '.dev-commander/tasks.json',
      isBackground: group === 'dev' || group === 'service',
      status: 'stopped',
      logs: [`${timestampTag()} Registered task "${label.trim() || 'Custom Task'}"`],
    };
    this.tasks.update((prev) => [item, ...prev]);
    this.selectedTaskId.set(item.id);
    return item;
  }

  // --- Listening Ports Operations ---
  setPortFilterQuery(query: string): void {
    this.portFilterQuery.set(query);
  }

  refresh(): readonly ListeningPortItem[] {
    if (this.backend) {
      this.refreshingPorts.set(true);
      void this.backend
        .detectListeningPorts()
        .then((detected) => {
          this.ports.set(detected);
        })
        .catch(() => {
          // Retain last known port list on transient OS probe error.
        })
        .finally(() => {
          this.refreshingPorts.set(false);
        });
      return this.ports();
    }

    this.refreshingPorts.set(true);
    const activePorts = new Map<number, ListeningPortItem>();
    for (const item of this.ports()) {
      activePorts.set(item.port, item);
    }

    for (const task of this.tasks()) {
      if (task.status === 'running' && task.port !== undefined && !activePorts.has(task.port)) {
        activePorts.set(task.port, {
          port: task.port,
          protocol: 'TCP',
          address: '127.0.0.1',
          pid: task.pid ?? null,
          processName: task.command,
          url: `http://localhost:${task.port}`,
          serviceLabel: task.label,
          state: 'listening',
        });
      }
    }

    const sorted = Array.from(activePorts.values()).sort((a, b) => a.port - b.port);
    this.ports.set(sorted);
    this.refreshingPorts.set(false);
    return sorted;
  }

  stopPort(port: number): boolean {
    const existing = this.ports().find((item) => item.port === port);
    if (!existing) {
      return false;
    }
    if (this.backend) {
      if (this.portStopDelegate) {
        this.portStopDelegate(existing);
        this.pushNotification({
          title: `Stopping Port :${port}`,
          message: `Dispatched stop command for ${existing.processName} (PID ${existing.pid ?? 'unknown'}) on :${port}.`,
          severity: 'warning',
          source: 'Port Monitor',
        });
        return true;
      }
      this.pushNotification({
        title: `Cannot Stop Port :${port}`,
        message: `Live OS port termination requires an attached shell runner.`,
        severity: 'warning',
        source: 'Port Monitor',
      });
      return false;
    }
    this.ports.update((prev) => prev.filter((item) => item.port !== port));
    this.tasks.update((prev) =>
      prev.map((task) =>
        task.port === port
          ? {
              ...task,
              status: 'stopped',
              pid: undefined,
              logs: [...task.logs, `${timestampTag()} Port :${port} terminated by user.`].slice(
                -200,
              ),
            }
          : task,
      ),
    );
    this.pushNotification({
      title: `Stopped Port :${port}`,
      message: `Terminated listener ${existing.processName} on ${existing.address}:${port}.`,
      severity: 'warning',
      source: 'Port Monitor',
    });
    return true;
  }

  // --- IDE Profiles & Layout Presets Operations ---
  activateProfile(profileId: string): IdeProfileItem | null {
    const target = this.profiles().find((item) => item.id === profileId);
    if (!target) {
      return null;
    }
    this.activeProfileId.set(target.id);
    if (this.layouts().some((layout) => layout.id === target.layoutPresetId)) {
      this.activeLayoutId.set(target.layoutPresetId);
    }
    this.pushNotification({
      title: 'Profile Activated',
      message: `Switched IDE profile to "${target.name}" (${target.ideThemeId}).`,
      severity: 'info',
      source: 'Profiles',
    });
    this.persistProfilesToBackend();
    return target;
  }

  createProfile(name: string, description?: string): IdeProfileItem | null {
    const cleanName = name.trim();
    if (!cleanName) {
      return null;
    }
    const base = this.activeProfile();
    const item: IdeProfileItem = {
      ...base,
      id: this.nextId('profile'),
      name: cleanName,
      description: description?.trim() || `Custom profile cloned from ${base.name}.`,
      builtin: false,
    };
    this.profiles.update((prev) => [...prev, item]);
    this.activeProfileId.set(item.id);
    this.persistProfilesToBackend();
    return item;
  }

  deleteProfile(profileId: string): boolean {
    const target = this.profiles().find((item) => item.id === profileId);
    if (!target || target.builtin) {
      return false;
    }
    this.profiles.update((prev) => prev.filter((item) => item.id !== profileId));
    if (this.activeProfileId() === profileId) {
      this.activeProfileId.set(this.profiles()[0]?.id ?? 'default');
    }
    this.persistProfilesToBackend();
    return true;
  }

  activateLayout(layoutId: string): LayoutPresetItem | null {
    const target = this.layouts().find((item) => item.id === layoutId);
    if (!target) {
      return null;
    }
    this.activeLayoutId.set(target.id);
    this.pushNotification({
      title: 'Layout Applied',
      message: `Applied named layout preset "${target.name}".`,
      severity: 'info',
      source: 'Layouts',
    });
    this.persistProfilesToBackend();
    return target;
  }

  saveLayoutPreset(name: string, description?: string): LayoutPresetItem | null {
    const cleanName = name.trim();
    if (!cleanName) {
      return null;
    }
    const base = this.activeLayout();
    const item: LayoutPresetItem = {
      ...base,
      id: this.nextId('layout'),
      name: cleanName,
      description: description?.trim() || `Saved workspace layout based on ${base.name}.`,
      builtin: false,
    };
    this.layouts.update((prev) => [...prev, item]);
    this.activeLayoutId.set(item.id);
    this.persistProfilesToBackend();
    return item;
  }

  deleteLayoutPreset(layoutId: string): boolean {
    const target = this.layouts().find((item) => item.id === layoutId);
    if (!target || target.builtin) {
      return false;
    }
    this.layouts.update((prev) => prev.filter((item) => item.id !== layoutId));
    if (this.activeLayoutId() === layoutId) {
      this.activeLayoutId.set(this.layouts()[0]?.id ?? 'coding-focus');
    }
    this.persistProfilesToBackend();
    return true;
  }

  private persistProfilesToBackend(): void {
    if (!this.backend) {
      return;
    }
    void this.backend.saveProfiles({
      activeProfileId: this.activeProfileId(),
      activeLayoutId: this.activeLayoutId(),
      profiles: this.profiles(),
      layouts: this.layouts(),
    });
  }

  exportSettingsArchiveJson(): string {
    return JSON.stringify(
      {
        version: 1,
        exportedAtMs: Date.now(),
        activeProfileId: this.activeProfileId(),
        activeLayoutId: this.activeLayoutId(),
        profiles: this.profiles(),
        layouts: this.layouts(),
      },
      null,
      2,
    );
  }

  // --- Notifications Center Operations ---
  pushNotification(input: PushNotificationInput): NotificationRecord {
    const dnd = this.doNotDisturb();
    const record: NotificationRecord = {
      id: this.nextId('notif'),
      title: input.title,
      message: input.message,
      severity: input.severity ?? 'info',
      source: input.source ?? 'IDE',
      timestampMs: Date.now(),
      read: false,
      suppressedByDnd: dnd,
      actionLabel: input.actionLabel,
      actionCommandId: input.actionCommandId,
    };
    this.notifications.update((prev) => [record, ...prev].slice(0, 100));
    return record;
  }

  toggleDoNotDisturb(): boolean {
    let next = false;
    this.doNotDisturb.update((prev) => {
      next = !prev;
      return next;
    });
    return next;
  }

  setDoNotDisturb(enabled: boolean): void {
    this.doNotDisturb.set(enabled);
  }

  setSeverityFilter(severity: 'all' | NotificationSeverity): void {
    this.severityFilter.set(severity);
  }

  markRead(id: string): void {
    this.notifications.update((prev) =>
      prev.map((item) => (item.id === id ? { ...item, read: true } : item)),
    );
  }

  markAllRead(): void {
    this.notifications.update((prev) => prev.map((item) => ({ ...item, read: true })));
  }

  removeNotification(id: string): void {
    this.notifications.update((prev) => prev.filter((item) => item.id !== id));
  }

  clearAll(): void {
    this.notifications.set([]);
  }

  // --- LightEdit Indicator Operations ---
  setLightEditMode(enabled: boolean, filePath: string | null = null): void {
    this.lightEditMode.set(enabled);
    this.lightEditFilePath.set(enabled ? filePath : null);
  }

  private ensurePortPresent(
    port: number,
    serviceLabel: string,
    processName: string,
    pid: number,
  ): void {
    const alreadyExists = this.ports().some((item) => item.port === port);
    if (alreadyExists) {
      return;
    }
    const protocolUrl = port === 5432 ? `postgres://localhost:${port}` : `http://localhost:${port}`;
    this.ports.update((prev) =>
      [
        ...prev,
        {
          port,
          protocol: 'TCP' as const,
          address: '127.0.0.1',
          pid,
          processName,
          url: protocolUrl,
          serviceLabel,
          state: 'listening' as const,
        },
      ].sort((a, b) => a.port - b.port),
    );
  }

  private nextId(prefix: string): string {
    this.idSeq += 1;
    return `${prefix}-${this.idSeq}`;
  }
}
