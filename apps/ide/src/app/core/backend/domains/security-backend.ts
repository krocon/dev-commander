import type {
  BackupGenerationEntry as RustBackupGenerationEntry,
  DependencyAuditReport as RustDependencyAuditReport,
  DiscoveredBuildTarget as RustDiscoveredBuildTarget,
  EnvProfile as RustEnvProfile,
  LogEntry as RustLogEntry,
  ProcessResourceSnapshot as RustProcessSnapshot,
  RecoveryBufferEntry as RustRecoveryBufferEntry,
  SecretFinding as RustSecretFinding,
  WorkspaceTrustState as RustWorkspaceTrustState,
} from '@dev-commander/tauri-adapters/ipc-types';
import {
  BackupGenerationItem,
  BuildSystemKind,
  BuildTargetRow,
  DependencyAuditBackendResult,
  DiscoveredEnvProfileBackend,
  LogEntryItem,
  LogLevel,
  LogSubsystem,
  ProcessSnapshotRow,
  ProcessSubsystem,
  RecoveryBufferItem,
  SecretAlertItem,
  SecurityCenterBackendApi,
  SecuritySeverity,
  VulnerabilityRow,
} from '@dev-commander/ide-workbench/tokens';
import { invokeCommand, isDesktopRuntime } from '../ipc';

function mapSecuritySeverity(raw: string): SecuritySeverity {
  const lower = raw.toLowerCase();
  if (lower === 'critical') return 'critical';
  if (lower === 'high') return 'high';
  if (lower === 'low' || lower === 'info') return 'low';
  return 'moderate';
}

function mapProcessSubsystem(raw: string): ProcessSubsystem {
  const lower = raw.toLowerCase();
  if (lower === 'ide-shell' || lower.includes('ide-shell')) return 'ide-shell';
  if (lower.includes('lsp')) return 'lsp';
  if (lower.includes('dap') || lower.includes('debug')) return 'dap';
  if (lower.includes('pty') || lower.includes('terminal') || lower.includes('shell')) return 'pty';
  if (lower.includes('index')) return 'indexer';
  if (lower.includes('task') || lower.includes('build')) return 'task';
  if (lower.includes('editor')) return 'editor-buffer';
  return 'ide-shell';
}

function mapLogLevel(raw: string): LogLevel {
  const upper = raw.toUpperCase();
  if (upper === 'ERROR') return 'ERROR';
  if (upper === 'WARN') return 'WARN';
  if (upper === 'DEBUG') return 'DEBUG';
  return 'INFO';
}

function mapLogSubsystem(raw: string): LogSubsystem {
  const lower = raw.toLowerCase();
  if (
    lower === 'editor' ||
    lower === 'lsp' ||
    lower === 'git' ||
    lower === 'debug' ||
    lower === 'ai' ||
    lower === 'ext'
  ) {
    return lower;
  }
  return 'core';
}

function mapBuildSystemKind(raw: string): BuildSystemKind {
  const lower = raw.toLowerCase();
  if (lower === 'cmake') return 'CMake';
  if (lower === 'gradle') return 'Gradle';
  if (lower === 'maven') return 'Maven';
  if (lower === 'just') return 'Just';
  return 'Make';
}

export class TauriSecurityCenterBackend implements SecurityCenterBackendApi {
  async loadTrust(): Promise<{ readonly trustedFolders: readonly string[] }> {
    const state = await invokeCommand<RustWorkspaceTrustState>('security_load_trust', {});
    return { trustedFolders: state.trustedFolders };
  }

  async trustFolder(folderPath: string): Promise<{ readonly trustedFolders: readonly string[] }> {
    const state = await invokeCommand<RustWorkspaceTrustState>('security_trust_folder', {
      folderPath,
    });
    return { trustedFolders: state.trustedFolders };
  }

  async revokeTrust(folderPath: string): Promise<{ readonly trustedFolders: readonly string[] }> {
    const state = await invokeCommand<RustWorkspaceTrustState>('security_revoke_trust', {
      folderPath,
    });
    return { trustedFolders: state.trustedFolders };
  }

  async scanWorkspaceSecrets(workspaceRoot: string): Promise<readonly SecretAlertItem[]> {
    const rows = await invokeCommand<RustSecretFinding[]>('security_scan_workspace_secrets', {
      workspaceRoot,
    });
    return rows.map((f, idx) => ({
      id: `sec-live-${idx + 1}`,
      ruleId: f.ruleId,
      kind: f.description,
      severity: mapSecuritySeverity(f.severity),
      filePath: f.filePath,
      line: f.line,
      column: f.column,
      redactedPreview: f.redactedPreview,
      source: 'editor',
      ignored: false,
    }));
  }

  async scanSecretsText(filePath: string, text: string): Promise<readonly SecretAlertItem[]> {
    const rows = await invokeCommand<RustSecretFinding[]>('security_scan_secrets', {
      filePath,
      text,
    });
    return rows.map((f, idx) => ({
      id: `sec-txt-${idx + 1}`,
      ruleId: f.ruleId,
      kind: f.description,
      severity: mapSecuritySeverity(f.severity),
      filePath: f.filePath,
      line: f.line,
      column: f.column,
      redactedPreview: f.redactedPreview,
      source: 'editor',
      ignored: false,
    }));
  }

  async runDependencyAudit(workspaceRoot: string): Promise<DependencyAuditBackendResult> {
    const report = await invokeCommand<RustDependencyAuditReport>('security_run_dependency_audit', {
      workspaceRoot,
    });
    const vulnerabilities: VulnerabilityRow[] = report.vulnerabilities.map((v, idx) => {
      const src = v.source.toLowerCase();
      const ecosystem: 'pnpm' | 'npm' | 'cargo' = src.includes('cargo')
        ? 'cargo'
        : src.includes('npm') && !src.includes('pnpm')
          ? 'npm'
          : 'pnpm';
      return {
        id: `vuln-live-${idx + 1}`,
        packageName: v.packageName,
        installedVersion: v.installedVersion,
        advisoryId: v.advisoryId,
        severity: mapSecuritySeverity(v.severity),
        ecosystem,
        license: v.license ?? 'Unknown',
        fixVersion: v.fixedVersion ?? null,
        manifestPath:
          ecosystem === 'cargo' ? `${workspaceRoot}/Cargo.toml` : `${workspaceRoot}/package.json`,
        manifestLine: 1,
        summary: v.title,
      };
    });
    return {
      vulnerabilities,
      notes: report.warnings,
      offline: report.offlineOrUnavailable,
      toolsExecuted: report.toolsExecuted,
    };
  }

  async listProcesses(): Promise<readonly ProcessSnapshotRow[]> {
    const rows = await invokeCommand<RustProcessSnapshot[]>('diagnostics_list_processes');
    return rows.map((p) => ({
      id: `proc-${p.pid}`,
      pid: p.pid,
      name: p.name,
      subsystem: mapProcessSubsystem(p.subsystem),
      status: 'running',
      cpuPct: Math.round(p.cpuPercent * 10) / 10,
      ramMb: Math.round((p.rssKb / 1024) * 10) / 10,
      uptimeSec: p.uptimeSecs,
      restartable: false,
    }));
  }

  async listLogs(opts?: {
    readonly level?: LogLevel;
    readonly subsystem?: string;
    readonly text?: string;
    readonly limit?: number;
  }): Promise<readonly LogEntryItem[]> {
    const levelArg = opts?.level ? opts.level.toLowerCase() : null;
    const rows = await invokeCommand<RustLogEntry[]>('security_list_logs', {
      level: levelArg,
      subsystem: opts?.subsystem ?? null,
      text: opts?.text ?? null,
      limit: opts?.limit ?? 500,
    });
    return rows.map((e, idx) => ({
      id: `log-live-${e.timestampMs}-${idx}`,
      timestampIso: new Date(e.timestampMs).toISOString(),
      level: mapLogLevel(e.level),
      subsystem: mapLogSubsystem(e.subsystem),
      message: e.message,
    }));
  }

  async listRecoveryBuffers(workspaceRoot: string): Promise<readonly RecoveryBufferItem[]> {
    const rows = await invokeCommand<RustRecoveryBufferEntry[]>('recovery_list_buffers', {
      workspaceRoot,
    });
    return rows.map((b) => ({
      id: b.bufferId,
      filePath: b.filePath ?? `untitled:${b.title}`,
      displayName: b.title,
      isUntitled: b.isUntitled,
      modifiedAtIso: new Date(b.savedAtMs || Date.now()).toISOString(),
      sizeBytes: b.content.length,
      lineCount: b.content.split(/\r?\n/).length,
      recoveredContent: b.content,
      diskContent: '',
      selected: true,
    }));
  }

  async discardRecovery(workspaceRoot: string, bufferId?: string): Promise<number> {
    return invokeCommand<number>('recovery_discard', {
      workspaceRoot,
      bufferId: bufferId ?? null,
    });
  }

  async listBackups(workspaceRoot: string): Promise<readonly BackupGenerationItem[]> {
    const rows = await invokeCommand<RustBackupGenerationEntry[]>('recovery_list_backups', {
      workspaceRoot,
    });
    return rows.map((b) => ({
      id: b.id,
      label: b.label,
      scope: 'settings',
      createdAtIso: new Date(b.createdAtMs || Date.now()).toISOString(),
      sizeKb: Math.max(1, Math.round(b.totalBytes / 1024)),
      itemCount: b.files.length,
    }));
  }

  async createBackup(
    workspaceRoot: string,
    label: string,
    maxGenerations = 10,
  ): Promise<BackupGenerationItem> {
    const b = await invokeCommand<RustBackupGenerationEntry>('recovery_create_backup', {
      workspaceRoot,
      label,
      maxGenerations,
    });
    return {
      id: b.id,
      label: b.label,
      scope: 'settings',
      createdAtIso: new Date(b.createdAtMs || Date.now()).toISOString(),
      sizeKb: Math.max(1, Math.round(b.totalBytes / 1024)),
      itemCount: b.files.length,
    };
  }

  async restoreBackup(workspaceRoot: string, backupId: string): Promise<BackupGenerationItem> {
    const b = await invokeCommand<RustBackupGenerationEntry>('recovery_restore_backup', {
      workspaceRoot,
      backupId,
    });
    return {
      id: b.id,
      label: b.label,
      scope: 'settings',
      createdAtIso: new Date(b.createdAtMs || Date.now()).toISOString(),
      sizeKb: Math.max(1, Math.round(b.totalBytes / 1024)),
      itemCount: b.files.length,
    };
  }

  async discoverEnvFiles(workspaceRoot: string): Promise<readonly DiscoveredEnvProfileBackend[]> {
    const profiles = await invokeCommand<RustEnvProfile[]>('workspace_discover_env_files', {
      workspaceRoot,
    });
    return profiles.map((p) => {
      const sourceFile = p.sourceFile ?? '.env';
      return {
        name: p.name,
        sourceFile,
        entries: p.entries.map((entry, idx) => ({
          id: `env-live-${sourceFile}-${idx + 1}`,
          key: entry.key,
          value: entry.value,
          profile: p.name,
          sourceFile,
          sensitive: entry.isSecret,
          revealed: !entry.isSecret,
        })),
      };
    });
  }

  async discoverBuildSystems(workspaceRoot: string): Promise<readonly BuildTargetRow[]> {
    const rows = await invokeCommand<RustDiscoveredBuildTarget[]>(
      'workspace_discover_build_systems',
      { workspaceRoot },
    );
    return rows.map((t) => ({
      id: t.id,
      buildSystem: mapBuildSystemKind(t.system),
      name: t.name,
      command: [t.command, ...t.args].join(' ').trim(),
      sourceFile: t.sourceFile,
      line: t.line,
      description: t.description ?? `${t.system} target`,
    }));
  }

  async exportDiagnosticsBundle(
    outputPath: string,
  ): Promise<{ readonly outputPath: string; readonly includedFiles: readonly string[] }> {
    return invokeCommand<{
      readonly outputPath: string;
      readonly includedFiles: readonly string[];
    }>('diagnostics_export_bundle', { outputPath });
  }
}

export function createSecurityCenterBackend(): SecurityCenterBackendApi | null {
  return isDesktopRuntime() ? new TauriSecurityCenterBackend() : null;
}
