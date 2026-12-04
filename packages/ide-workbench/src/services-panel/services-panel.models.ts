export type TaskExecutionStatus = 'stopped' | 'running' | 'failed' | 'completed';

export type WorkspaceTaskGroup = 'dev' | 'build' | 'test' | 'service' | 'other';

export type WorkspaceTaskSource =
  '.dev-commander/tasks.json' | '.vscode/tasks.json' | 'service' | 'npm' | 'cargo';

export interface WorkspaceTaskItem {
  readonly id: string;
  readonly label: string;
  readonly command: string;
  readonly args: readonly string[];
  readonly cwd?: string;
  readonly group: WorkspaceTaskGroup;
  readonly source: WorkspaceTaskSource;
  readonly isBackground: boolean;
  readonly status: TaskExecutionStatus;
  readonly pid?: number;
  readonly port?: number;
  readonly startedAtMs?: number;
  readonly logs: readonly string[];
}

export interface ListeningPortItem {
  readonly port: number;
  readonly protocol: 'TCP' | 'UDP';
  readonly address: string;
  readonly pid: number | null;
  readonly processName: string;
  readonly url: string;
  readonly serviceLabel?: string;
  readonly state: 'listening' | 'stopping';
}

export interface IdeProfileItem {
  readonly id: string;
  readonly name: string;
  readonly description: string;
  readonly builtin: boolean;
  readonly ideThemeId: string;
  readonly editorSchemeId: string;
  readonly iconThemeId: string;
  readonly keymapProfile: string;
  readonly layoutPresetId: string;
  readonly formatOnSave: boolean;
  readonly activeToolWindows: readonly string[];
}

export interface LayoutPresetItem {
  readonly id: string;
  readonly name: string;
  readonly description: string;
  readonly builtin: boolean;
  readonly leftDockOpen: boolean;
  readonly leftToolId: string;
  readonly rightDockOpen: boolean;
  readonly rightToolId: string;
  readonly bottomDockOpen: boolean;
  readonly bottomToolId: string;
  readonly editorSplits: number;
}

export type NotificationSeverity = 'info' | 'success' | 'warning' | 'error';

export interface NotificationRecord {
  readonly id: string;
  readonly title: string;
  readonly message: string;
  readonly severity: NotificationSeverity;
  readonly source: string;
  readonly timestampMs: number;
  readonly read: boolean;
  readonly suppressedByDnd?: boolean;
  readonly actionLabel?: string;
  readonly actionCommandId?: string;
}

export interface PushNotificationInput {
  readonly title: string;
  readonly message: string;
  readonly severity?: NotificationSeverity;
  readonly source?: string;
  readonly actionLabel?: string;
  readonly actionCommandId?: string;
}

export type ServicesPanelTab = 'tasks' | 'ports' | 'profiles' | 'notifications';
