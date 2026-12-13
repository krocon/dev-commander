import { InjectionToken } from '@angular/core';

export type HotExitMode = 'onExit' | 'onExitAndWindowClose' | 'off';

export interface RecoveryBufferItem {
  readonly id: string;
  readonly filePath: string;
  readonly displayName: string;
  readonly isUntitled: boolean;
  readonly modifiedAtIso: string;
  readonly sizeBytes: number;
  readonly lineCount: number;
  readonly recoveredContent: string;
  readonly diskContent: string;
  readonly selected: boolean;
}

export interface BackupGenerationItem {
  readonly id: string;
  readonly label: string;
  readonly scope: 'settings' | 'workspace' | 'full';
  readonly createdAtIso: string;
  readonly sizeKb: number;
  readonly itemCount: number;
}

export type WorkspaceCapability =
  | 'tasks'
  | 'workspaceLsp'
  | 'extensions'
  | 'gitHooks'
  | 'httpScripts'
  | 'mcpServers'
  | 'aiShell'
  | 'readFiles'
  | 'editFiles';

export type TrustDecisionStatus = 'trusted' | 'restricted' | 'undecided';

export interface TrustDecisionState {
  readonly workspacePath: string;
  readonly status: TrustDecisionStatus;
  readonly trustedFolders: readonly string[];
  readonly decidedAtIso: string | null;
  readonly blockedCapabilities: readonly WorkspaceCapability[];
}

export type SecuritySeverity = 'critical' | 'high' | 'moderate' | 'low';

export interface SecretAlertItem {
  readonly id: string;
  readonly ruleId: string;
  readonly kind: string;
  readonly severity: SecuritySeverity;
  readonly filePath: string;
  readonly line: number;
  readonly column: number;
  readonly redactedPreview: string;
  readonly source: 'editor' | 'pre-commit' | 'ai-context';
  readonly ignored: boolean;
}

export interface VulnerabilityRow {
  readonly id: string;
  readonly packageName: string;
  readonly installedVersion: string;
  readonly advisoryId: string;
  readonly severity: SecuritySeverity;
  readonly ecosystem: 'pnpm' | 'npm' | 'cargo';
  readonly license: string;
  readonly fixVersion: string | null;
  readonly manifestPath: string;
  readonly manifestLine: number;
  readonly summary: string;
}

export type ProcessSubsystem =
  'ide-shell' | 'editor-buffer' | 'lsp' | 'dap' | 'pty' | 'task' | 'indexer';

export interface ProcessSnapshotRow {
  readonly id: string;
  readonly pid: number;
  readonly name: string;
  readonly subsystem: ProcessSubsystem;
  readonly status: 'running' | 'idle' | 'restarting' | 'stopped';
  readonly cpuPct: number;
  readonly ramMb: number;
  readonly uptimeSec: number;
  readonly restartable: boolean;
}

export type LogLevel = 'ERROR' | 'WARN' | 'INFO' | 'DEBUG';

export type LogSubsystem = 'core' | 'editor' | 'lsp' | 'git' | 'debug' | 'ai' | 'ext';

export interface LogEntryItem {
  readonly id: string;
  readonly timestampIso: string;
  readonly level: LogLevel;
  readonly subsystem: LogSubsystem;
  readonly message: string;
}

export type SettingsScope = 'user' | 'workspace' | 'folder';

export interface EnvVarRow {
  readonly id: string;
  readonly key: string;
  readonly value: string;
  readonly profile: string;
  readonly sourceFile: string;
  readonly sensitive: boolean;
  readonly revealed: boolean;
  readonly missingFromExample?: boolean;
}

export type BuildSystemKind = 'CMake' | 'Gradle' | 'Maven' | 'Make' | 'Just';

export interface BuildTargetRow {
  readonly id: string;
  readonly buildSystem: BuildSystemKind;
  readonly name: string;
  readonly command: string;
  readonly sourceFile: string;
  readonly line: number;
  readonly description: string;
}

export interface MultiRootFolderItem {
  readonly id: string;
  readonly name: string;
  readonly path: string;
  readonly colorToken: string;
  readonly trusted: boolean;
  readonly modifiedSettingsCount: number;
}

export type SecurityPanelTab =
  'trust-security' | 'recovery-backups' | 'processes-logs' | 'env-workspaces';

export interface SecurityLocationEvent {
  readonly filePath: string;
  readonly line: number;
  readonly column?: number;
}

export interface DiagnosticsExportEvent {
  readonly filename: string;
  readonly sanitizedJson: string;
}

export interface DependencyAuditBackendResult {
  readonly vulnerabilities: readonly VulnerabilityRow[];
  readonly notes: readonly string[];
  readonly offline: boolean;
  readonly toolsExecuted: readonly string[];
}

export interface DiscoveredEnvProfileBackend {
  readonly name: string;
  readonly sourceFile: string;
  readonly entries: readonly EnvVarRow[];
}

export interface SecurityCenterBackendApi {
  loadTrust(): Promise<{ readonly trustedFolders: readonly string[] }>;
  trustFolder(folderPath: string): Promise<{ readonly trustedFolders: readonly string[] }>;
  revokeTrust(folderPath: string): Promise<{ readonly trustedFolders: readonly string[] }>;
  scanWorkspaceSecrets(workspaceRoot: string): Promise<readonly SecretAlertItem[]>;
  scanSecretsText(filePath: string, text: string): Promise<readonly SecretAlertItem[]>;
  runDependencyAudit(workspaceRoot: string): Promise<DependencyAuditBackendResult>;
  listProcesses(): Promise<readonly ProcessSnapshotRow[]>;
  listLogs(opts?: {
    readonly level?: LogLevel;
    readonly subsystem?: string;
    readonly text?: string;
    readonly limit?: number;
  }): Promise<readonly LogEntryItem[]>;
  listRecoveryBuffers(workspaceRoot: string): Promise<readonly RecoveryBufferItem[]>;
  discardRecovery(workspaceRoot: string, bufferId?: string): Promise<number>;
  listBackups(workspaceRoot: string): Promise<readonly BackupGenerationItem[]>;
  createBackup(
    workspaceRoot: string,
    label: string,
    maxGenerations?: number,
  ): Promise<BackupGenerationItem>;
  restoreBackup(workspaceRoot: string, backupId: string): Promise<BackupGenerationItem>;
  discoverEnvFiles(workspaceRoot: string): Promise<readonly DiscoveredEnvProfileBackend[]>;
  discoverBuildSystems(workspaceRoot: string): Promise<readonly BuildTargetRow[]>;
  exportDiagnosticsBundle(
    outputPath: string,
  ): Promise<{ readonly outputPath: string; readonly includedFiles: readonly string[] }>;
}

export const SECURITY_CENTER_BACKEND_API = new InjectionToken<SecurityCenterBackendApi | null>(
  'DC_SECURITY_CENTER_BACKEND_API',
  {
    providedIn: 'root',
    factory: () => null,
  },
);

/** Severity filter chips of the Security Center (`all` first). */
export const SECURITY_SEVERITY_FILTERS: readonly ('all' | SecuritySeverity)[] = [
  'all',
  'critical',
  'high',
  'moderate',
  'low',
];

/** Log subsystem filter of the Security Center (`all` first). */
export const SECURITY_LOG_SUBSYSTEMS: readonly ('all' | LogSubsystem)[] = [
  'all',
  'core',
  'editor',
  'lsp',
  'git',
  'debug',
  'ai',
  'ext',
];
