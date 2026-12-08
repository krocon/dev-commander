import { Injectable, InjectionToken, computed, inject, signal } from '@angular/core';
import { DesktopRuntimeService } from '@dev-commander/ui-kit';
import {
  BackupGenerationItem,
  BuildTargetRow,
  EnvVarRow,
  HotExitMode,
  LogEntryItem,
  LogLevel,
  LogSubsystem,
  MultiRootFolderItem,
  ProcessSnapshotRow,
  RecoveryBufferItem,
  SecretAlertItem,
  SecuritySeverity,
  SettingsScope,
  TrustDecisionState,
  VulnerabilityRow,
  WorkspaceCapability,
} from './security.models';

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

const RESTRICTED_BLOCKED_CAPABILITIES: readonly WorkspaceCapability[] = [
  'tasks',
  'workspaceLsp',
  'extensions',
  'gitHooks',
  'httpScripts',
  'mcpServers',
  'aiShell',
];

const SENSITIVE_KEY_RE = /(?:SECRET|TOKEN|KEY|PASSWORD|PASSWD|CREDENTIAL|AUTH|PRIVATE)/i;

interface SecretRule {
  readonly ruleId: string;
  readonly kind: string;
  readonly severity: SecuritySeverity;
  readonly pattern: RegExp;
}

const SECRET_RULES: readonly SecretRule[] = [
  {
    ruleId: 'DC-SEC-001',
    kind: 'AWS Access Key ID',
    severity: 'critical',
    pattern: /\bAKIA[0-9A-Z]{16}\b/g,
  },
  {
    ruleId: 'DC-SEC-002',
    kind: 'GitHub Personal Access Token',
    severity: 'critical',
    pattern: /\bgh[pousr]_[A-Za-z0-9]{20,}\b/g,
  },
  {
    ruleId: 'DC-SEC-003',
    kind: 'GitLab Personal Access Token',
    severity: 'critical',
    pattern: /\bglpat-[A-Za-z0-9_-]{16,}\b/g,
  },
  {
    ruleId: 'DC-SEC-004',
    kind: 'AI / Cloud API Key',
    severity: 'high',
    pattern: /\b(?:sk-[A-Za-z0-9_-]{20,}|AIza[0-9A-Za-z_-]{35})\b/g,
  },
  {
    ruleId: 'DC-SEC-005',
    kind: 'PEM Private Key Block',
    severity: 'critical',
    pattern: /-----BEGIN (?:RSA |EC |OPENSSH )?PRIVATE KEY-----/g,
  },
  {
    ruleId: 'DC-SEC-006',
    kind: 'Basic Auth Credential URL',
    severity: 'high',
    pattern: /\bhttps?:\/\/[^/\s:@]+:[^/\s@]+@[^\s]+/g,
  },
];

function maskSecretMatch(raw: string): string {
  if (raw.startsWith('-----BEGIN')) {
    return '-----BEGIN [REDACTED PRIVATE KEY]-----';
  }
  if (raw.startsWith('http://') || raw.startsWith('https://')) {
    return raw.replace(/\/\/([^/\s:@]+):([^/\s@]+)@/, '//$1:******@');
  }
  if (raw.length <= 8) {
    return '******';
  }
  return `${raw.slice(0, 4)}******${raw.slice(-3)}`;
}

export function redactSecretsInText(input: string): string {
  let output = input;
  for (const rule of SECRET_RULES) {
    output = output.replace(rule.pattern, (matched) => maskSecretMatch(matched));
  }
  output = output.replace(
    /\b(Bearer\s+)[A-Za-z0-9._-]{12,}/gi,
    (_m, prefix: string) => `${prefix}[REDACTED]`,
  );
  output = output.replace(
    /\b([A-Z0-9_]*(?:SECRET|TOKEN|API_KEY|PASSWORD|PASSWD)[A-Z0-9_]*\s*[=:]\s*)(?:"[^"]*"|'[^']*'|[^\s,;]+)/gi,
    (_m, prefix: string) => `${prefix}[REDACTED]`,
  );
  return output;
}

function normalizePath(raw: string): string {
  return raw.replace(/\\/g, '/').replace(/\/+$/, '');
}

const INITIAL_RECOVERY_BUFFERS: readonly RecoveryBufferItem[] = [
  {
    id: 'rec-1',
    filePath: '/workspace/dev-commander/apps/ide/src/app/app.ts',
    displayName: 'app.ts',
    isUntitled: false,
    modifiedAtIso: '2026-12-04T22:18:04Z',
    sizeBytes: 18_420,
    lineCount: 512,
    recoveredContent:
      '// Recovered unsaved session edits for app.ts\nexport const recovered = true;\n',
    diskContent: '// Last saved version on disk for app.ts\nexport const recovered = false;\n',
    selected: true,
  },
  {
    id: 'rec-2',
    filePath: 'untitled:scratch-migration.sql',
    displayName: 'Untitled-1 (scratch-migration.sql)',
    isUntitled: true,
    modifiedAtIso: '2026-12-04T22:21:49Z',
    sizeBytes: 1_240,
    lineCount: 38,
    recoveredContent: 'SELECT id, status FROM deployments ORDER BY created_at DESC LIMIT 25;\n',
    diskContent: '',
    selected: true,
  },
];

const INITIAL_BACKUPS: readonly BackupGenerationItem[] = [
  {
    id: 'bak-103',
    label: 'Auto-backup before Refactor (Settings + Keymaps)',
    scope: 'settings',
    createdAtIso: '2026-12-04T21:45:00Z',
    sizeKb: 148,
    itemCount: 14,
  },
  {
    id: 'bak-102',
    label: 'Workspace Layout & Profiles Snapshot',
    scope: 'workspace',
    createdAtIso: '2026-12-04T19:10:00Z',
    sizeKb: 312,
    itemCount: 22,
  },
  {
    id: 'bak-101',
    label: 'Pre-upgrade Full Configuration Backup',
    scope: 'full',
    createdAtIso: '2026-12-03T16:30:00Z',
    sizeKb: 620,
    itemCount: 41,
  },
];

const INITIAL_SECRET_ALERTS: readonly SecretAlertItem[] = [
  {
    id: 'sec-1',
    ruleId: 'DC-SEC-001',
    kind: 'AWS Access Key ID',
    severity: 'critical',
    filePath: '/workspace/dev-commander/scripts/deploy-staging.sh',
    line: 18,
    column: 22,
    redactedPreview: 'AKIA******X9Q',
    source: 'pre-commit',
    ignored: false,
  },
  {
    id: 'sec-2',
    ruleId: 'DC-SEC-002',
    kind: 'GitHub Personal Access Token',
    severity: 'high',
    filePath: '/workspace/dev-commander/.env.local',
    line: 7,
    column: 14,
    redactedPreview: 'ghp_******9aB',
    source: 'editor',
    ignored: false,
  },
  {
    id: 'sec-3',
    ruleId: 'DC-SEC-006',
    kind: 'Basic Auth Credential URL',
    severity: 'moderate',
    filePath: '/workspace/dev-commander/http/staging.http',
    line: 4,
    column: 9,
    redactedPreview: 'https://ci-bot:******@registry.example.internal',
    source: 'ai-context',
    ignored: false,
  },
];

const INITIAL_VULNERABILITIES: readonly VulnerabilityRow[] = [
  {
    id: 'vuln-1',
    packageName: 'tar',
    installedVersion: '6.1.11',
    advisoryId: 'GHSA-f5x3-32g6-8xq3',
    severity: 'high',
    ecosystem: 'pnpm',
    license: 'ISC',
    fixVersion: '6.2.1',
    manifestPath: '/workspace/dev-commander/package.json',
    manifestLine: 28,
    summary: 'Path traversal during archive extraction on symlinked entries',
  },
  {
    id: 'vuln-2',
    packageName: 'h2',
    installedVersion: '0.3.24',
    advisoryId: 'RUSTSEC-2024-0332',
    severity: 'critical',
    ecosystem: 'cargo',
    license: 'MIT',
    fixVersion: '0.3.26',
    manifestPath: '/workspace/dev-commander/Cargo.toml',
    manifestLine: 44,
    summary: 'CONTINUATION frame flood can trigger unbounded header allocation',
  },
  {
    id: 'vuln-3',
    packageName: 'undici',
    installedVersion: '6.18.0',
    advisoryId: 'CVE-2025-22150',
    severity: 'moderate',
    ecosystem: 'npm',
    license: 'MIT',
    fixVersion: '6.21.1',
    manifestPath: '/workspace/dev-commander/apps/ide/package.json',
    manifestLine: 19,
    summary: 'Predictable boundary value in multipart form-data serializer',
  },
  {
    id: 'vuln-4',
    packageName: 'regex-syntax',
    installedVersion: '0.8.2',
    advisoryId: 'GHSA-low-0041',
    severity: 'low',
    ecosystem: 'cargo',
    license: 'MIT OR Apache-2.0',
    fixVersion: '0.8.5',
    manifestPath: '/workspace/dev-commander/Cargo.toml',
    manifestLine: 51,
    summary: 'Excessive compile latency on deeply nested character classes',
  },
];

const INITIAL_PROCESSES: readonly ProcessSnapshotRow[] = [
  {
    id: 'proc-shell',
    pid: 12040,
    name: 'dev-commander (Tauri Shell)',
    subsystem: 'ide-shell',
    status: 'running',
    cpuPct: 1.8,
    ramMb: 142,
    uptimeSec: 3640,
    restartable: false,
  },
  {
    id: 'proc-ts-lsp',
    pid: 12108,
    name: 'typescript-language-server',
    subsystem: 'lsp',
    status: 'running',
    cpuPct: 3.4,
    ramMb: 218,
    uptimeSec: 3590,
    restartable: true,
  },
  {
    id: 'proc-ra-lsp',
    pid: 12144,
    name: 'rust-analyzer',
    subsystem: 'lsp',
    status: 'running',
    cpuPct: 4.9,
    ramMb: 364,
    uptimeSec: 3570,
    restartable: true,
  },
  {
    id: 'proc-index',
    pid: 12190,
    name: 'dc-index (SQLite + Rayon Worker)',
    subsystem: 'indexer',
    status: 'idle',
    cpuPct: 0.4,
    ramMb: 74,
    uptimeSec: 3560,
    restartable: true,
  },
  {
    id: 'proc-pty-1',
    pid: 12232,
    name: 'zsh (Integrated Terminal #1)',
    subsystem: 'pty',
    status: 'running',
    cpuPct: 0.2,
    ramMb: 18,
    uptimeSec: 2100,
    restartable: true,
  },
  {
    id: 'proc-buffers',
    pid: 12040,
    name: 'dc-editor-core (12 Open Rope Buffers)',
    subsystem: 'editor-buffer',
    status: 'running',
    cpuPct: 0.3,
    ramMb: 26,
    uptimeSec: 3640,
    restartable: false,
  },
];

const INITIAL_LOGS: readonly LogEntryItem[] = [
  {
    id: 'log-1',
    timestampIso: '2026-12-04T22:20:01Z',
    level: 'INFO',
    subsystem: 'core',
    message: 'Workspace trust verified for /workspace/dev-commander',
  },
  {
    id: 'log-2',
    timestampIso: '2026-12-04T22:20:04Z',
    level: 'INFO',
    subsystem: 'editor',
    message: 'Recovery journal flushed 2 dirty buffers atomically (19.6 KB)',
  },
  {
    id: 'log-3',
    timestampIso: '2026-12-04T22:20:11Z',
    level: 'WARN',
    subsystem: 'lsp',
    message: 'rust-analyzer semantic tokens delta took 48 ms on dc-core/src/lib.rs',
  },
  {
    id: 'log-4',
    timestampIso: '2026-12-04T22:20:18Z',
    level: 'ERROR',
    subsystem: 'git',
    message: 'Pre-commit secret detector flagged AWS Access Key pattern (AKIA******X9Q)',
  },
  {
    id: 'log-5',
    timestampIso: '2026-12-04T22:20:24Z',
    level: 'DEBUG',
    subsystem: 'ai',
    message: 'Pre-send context sanitizer redacted 1 credential URL before prompt dispatch',
  },
];

const INITIAL_WORKSPACES: readonly MultiRootFolderItem[] = [
  {
    id: 'root-ide',
    name: 'dev-commander (Core IDE)',
    path: '/workspace/dev-commander',
    colorToken: 'var(--dc-accent)',
    trusted: true,
    modifiedSettingsCount: 4,
  },
  {
    id: 'root-docs',
    name: 'dev-commander-docs',
    path: '/workspace/dev-commander-docs',
    colorToken: 'var(--dc-success)',
    trusted: true,
    modifiedSettingsCount: 1,
  },
  {
    id: 'root-contrib',
    name: 'external-plugin-sandbox',
    path: '/tmp/untrusted-plugin-demo',
    colorToken: 'var(--dc-warning)',
    trusted: false,
    modifiedSettingsCount: 2,
  },
];

const INITIAL_ENV_VARS: readonly EnvVarRow[] = [
  {
    id: 'env-1',
    key: 'NODE_ENV',
    value: 'development',
    profile: 'Local Dev',
    sourceFile: '.env.development',
    sensitive: false,
    revealed: true,
  },
  {
    id: 'env-2',
    key: 'DATABASE_URL',
    value: 'postgres://dev:localdev_pass@127.0.0.1:5432/dc_dev',
    profile: 'Local Dev',
    sourceFile: '.env.local',
    sensitive: true,
    revealed: false,
  },
  {
    id: 'env-3',
    key: 'OPENAI_API_KEY',
    value: 'sk-local-demo-placeholder-9876543210',
    profile: 'Local Dev',
    sourceFile: '.env.local',
    sensitive: true,
    revealed: false,
  },
  {
    id: 'env-4',
    key: 'API_BASE_URL',
    value: 'https://staging-api.dev-commander.internal',
    profile: 'Staging',
    sourceFile: '.env.staging',
    sensitive: false,
    revealed: true,
  },
  {
    id: 'env-5',
    key: 'STRIPE_WEBHOOK_SECRET',
    value: 'whsec_staging_placeholder_secret_001',
    profile: 'Staging',
    sourceFile: '.env.staging',
    sensitive: true,
    revealed: false,
  },
  {
    id: 'env-6',
    key: 'VITEST_WORKERS',
    value: '4',
    profile: 'Test',
    sourceFile: '.env.test',
    sensitive: false,
    revealed: true,
  },
];

const INITIAL_BUILD_TARGETS: readonly BuildTargetRow[] = [
  {
    id: 'bld-cmake',
    buildSystem: 'CMake',
    name: 'cmake: build-release',
    command: 'cmake --build --preset release',
    sourceFile: 'CMakePresets.json',
    line: 14,
    description: 'Configure and compile native C++ companion artifacts',
  },
  {
    id: 'bld-gradle',
    buildSystem: 'Gradle',
    name: 'gradle: test',
    command: './gradlew test --console=plain',
    sourceFile: 'build.gradle.kts',
    line: 22,
    description: 'Execute JVM integration test suite',
  },
  {
    id: 'bld-maven',
    buildSystem: 'Maven',
    name: 'maven: verify',
    command: './mvnw verify -B',
    sourceFile: 'pom.xml',
    line: 39,
    description: 'Run Maven package and verification lifecycle',
  },
  {
    id: 'bld-make',
    buildSystem: 'Make',
    name: 'make: check-all',
    command: 'make check-all',
    sourceFile: 'Makefile',
    line: 18,
    description: 'Format, lint, and verify native build targets',
  },
  {
    id: 'bld-just',
    buildSystem: 'Just',
    name: 'just: dev-stack',
    command: 'just dev-stack',
    sourceFile: 'justfile',
    line: 9,
    description: 'Start local Postgres, Redis, and IDE dev server',
  },
];

@Injectable({ providedIn: 'root' })
export class SecurityCenterService {
  private readonly runtime = inject(DesktopRuntimeService);
  private readonly backend = inject(SECURITY_CENTER_BACKEND_API, { optional: true });
  private seq = 500;

  /** True when running in desktop runtime or a real native Tauri backend is injected. */
  readonly isDesktopRuntime = computed<boolean>(
    () => this.runtime.isDesktopRuntime() || this.backend !== null,
  );
  private vulnerabilityFixRunner: ((vuln: VulnerabilityRow) => void) | null = null;

  setVulnerabilityFixRunner(runner: ((vuln: VulnerabilityRow) => void) | null): void {
    this.vulnerabilityFixRunner = runner;
  }

  readonly isDesktopBacked = this.runtime.isDesktopRuntime() || this.backend !== null;

  // --- Crash Recovery & Backups ---
  readonly recoverableBuffers = signal<readonly RecoveryBufferItem[]>(
    this.isDesktopBacked ? [] : INITIAL_RECOVERY_BUFFERS,
  );
  readonly uncleanShutdownDetected = signal<boolean>(!this.isDesktopBacked);
  readonly hotExitMode = signal<HotExitMode>('onExit');
  readonly backupGenerations = signal<readonly BackupGenerationItem[]>(
    this.isDesktopBacked ? [] : INITIAL_BACKUPS,
  );
  readonly maxBackupGenerations = signal<number>(10);
  readonly lastRestoredBackupId = signal<string | null>(null);
  readonly auditStatusMessage = signal<string | null>(null);

  readonly selectedRecoveryCount = computed<number>(
    () => this.recoverableBuffers().filter((item) => item.selected).length,
  );

  // --- Workspace Trust & Restricted Mode ---
  readonly currentWorkspacePath = signal<string>(
    this.isDesktopBacked ? '' : '/workspace/dev-commander',
  );
  readonly trustedFolders = signal<readonly string[]>(
    this.isDesktopBacked ? [] : ['/workspace/dev-commander'],
  );
  readonly trustDecidedAtIso = signal<string | null>(this.backend ? null : '2026-12-04T22:20:01Z');

  readonly workspaceTrusted = computed<boolean>(() => {
    const current = normalizePath(this.currentWorkspacePath());
    return this.trustedFolders().some((folder) => {
      const cleanFolder = normalizePath(folder);
      return current === cleanFolder || current.startsWith(`${cleanFolder}/`);
    });
  });

  readonly restrictedMode = computed<boolean>(() => !this.workspaceTrusted());

  /** Increments whenever a trust decision has been persisted; lets blocked tools retry. */
  readonly trustPersistedTick = signal<number>(0);

  readonly trustDecision = computed<TrustDecisionState>(() => ({
    workspacePath: this.currentWorkspacePath(),
    status: this.workspaceTrusted() ? 'trusted' : 'restricted',
    trustedFolders: this.trustedFolders(),
    decidedAtIso: this.trustDecidedAtIso(),
    blockedCapabilities: this.restrictedMode() ? RESTRICTED_BLOCKED_CAPABILITIES : [],
  }));

  // --- Secret Scanner & Dependency Vulnerabilities ---
  readonly secretAlerts = signal<readonly SecretAlertItem[]>(
    this.backend ? [] : INITIAL_SECRET_ALERTS,
  );
  readonly vulnerabilities = signal<readonly VulnerabilityRow[]>(
    this.backend ? [] : INITIAL_VULNERABILITIES,
  );
  readonly vulnerabilitySeverityFilter = signal<'all' | SecuritySeverity>('all');

  readonly activeSecretAlertCount = computed<number>(
    () => this.secretAlerts().filter((alert) => !alert.ignored).length,
  );

  readonly filteredVulnerabilities = computed<readonly VulnerabilityRow[]>(() => {
    const filter = this.vulnerabilitySeverityFilter();
    const list = this.vulnerabilities();
    return filter === 'all' ? list : list.filter((row) => row.severity === filter);
  });

  // --- Process & Resource Monitor ---
  readonly processes = signal<readonly ProcessSnapshotRow[]>(this.backend ? [] : INITIAL_PROCESSES);

  readonly totalRamMb = computed<number>(() => {
    const sum = this.processes()
      .filter((proc) => proc.status !== 'stopped')
      .reduce((acc, proc) => acc + proc.ramMb, 0);
    return Math.round(sum * 10) / 10;
  });

  readonly formattedTotalRam = computed<string>(() => {
    const mb = this.totalRamMb();
    if (mb >= 1024) {
      return `${(mb / 1024).toFixed(1)} GB`;
    }
    return `${Math.round(mb)} MB`;
  });

  /** Only true once real OS process telemetry has been hydrated from the Rust backend. */
  readonly hasLiveTelemetry = signal<boolean>(false);

  readonly totalCpuPct = computed<number>(() => {
    const sum = this.processes()
      .filter((proc) => proc.status !== 'stopped')
      .reduce((acc, proc) => acc + proc.cpuPct, 0);
    return Math.round(sum * 10) / 10;
  });

  // --- Rotating Log Viewer ---
  readonly logEntries = signal<readonly LogEntryItem[]>(this.backend ? [] : INITIAL_LOGS);
  readonly levelFilter = signal<'ALL' | LogLevel>('ALL');
  readonly subsystemFilter = signal<'all' | LogSubsystem>('all');
  readonly logSearchQuery = signal<string>('');
  readonly liveFollow = signal<boolean>(true);
  readonly maxLogEntries = signal<number>(200);

  readonly filteredLogEntries = computed<readonly LogEntryItem[]>(() => {
    const level = this.levelFilter();
    const subsystem = this.subsystemFilter();
    const query = this.logSearchQuery().trim().toLowerCase();
    return this.logEntries().filter((entry) => {
      if (level !== 'ALL' && entry.level !== level) {
        return false;
      }
      if (subsystem !== 'all' && entry.subsystem !== subsystem) {
        return false;
      }
      if (
        query &&
        !entry.message.toLowerCase().includes(query) &&
        !entry.subsystem.toLowerCase().includes(query)
      ) {
        return false;
      }
      return true;
    });
  });

  // --- Multi-Root Workspaces, Layered Settings, .env Manager & Build Targets ---
  readonly workspaceFolders = signal<readonly MultiRootFolderItem[]>(
    this.backend ? [] : INITIAL_WORKSPACES,
  );
  readonly activeSettingsScope = signal<SettingsScope>('workspace');
  readonly envProfiles = signal<readonly string[]>(
    this.backend ? [] : ['Local Dev', 'Staging', 'Test'],
  );
  readonly activeEnvProfile = signal<string>(this.backend ? '' : 'Local Dev');
  readonly envVars = signal<readonly EnvVarRow[]>(this.backend ? [] : INITIAL_ENV_VARS);
  readonly buildTargets = signal<readonly BuildTargetRow[]>(
    this.backend ? [] : INITIAL_BUILD_TARGETS,
  );

  readonly filteredEnvVars = computed<readonly EnvVarRow[]>(() => {
    const profile = this.activeEnvProfile();
    if (!profile) {
      return this.envVars();
    }
    return this.envVars().filter((row) => row.profile === profile);
  });

  /** Hydrates all live OS & workspace telemetry from the Tauri Rust backend. */
  async hydrateWorkspace(workspaceRoot: string): Promise<void> {
    const clean = normalizePath(workspaceRoot);
    if (clean) {
      this.currentWorkspacePath.set(clean);
    }
    const backend = this.backend;
    if (!backend || !clean) {
      return;
    }

    const [trustRes, buffersRes, backupsRes, procsRes, logsRes, envRes, buildsRes] =
      await Promise.allSettled([
        backend.loadTrust(),
        backend.listRecoveryBuffers(clean),
        backend.listBackups(clean),
        backend.listProcesses(),
        backend.listLogs({ limit: this.maxLogEntries() }),
        backend.discoverEnvFiles(clean),
        backend.discoverBuildSystems(clean),
      ]);

    if (trustRes.status === 'fulfilled') {
      this.trustedFolders.set(trustRes.value.trustedFolders);
      const trusted = trustRes.value.trustedFolders.some((f) => {
        const cf = normalizePath(f);
        return clean === cf || clean.startsWith(`${cf}/`);
      });
      const rootName = clean.split('/').pop() || clean;
      this.workspaceFolders.update((prev) => {
        const existingIdx = prev.findIndex((f) => normalizePath(f.path) === clean);
        const updatedEntry = {
          id: existingIdx >= 0 ? prev[existingIdx].id : 'root-active',
          name: rootName,
          path: clean,
          colorToken: existingIdx >= 0 ? prev[existingIdx].colorToken : 'var(--dc-accent)',
          trusted,
          modifiedSettingsCount: existingIdx >= 0 ? prev[existingIdx].modifiedSettingsCount : 0,
        };
        if (existingIdx >= 0) {
          return prev.map((f, idx) => (idx === existingIdx ? updatedEntry : f));
        }
        return [updatedEntry, ...prev.filter((f) => f.id !== 'root-active')];
      });
      this.trustDecidedAtIso.set(new Date().toISOString());
    }

    if (buffersRes.status === 'fulfilled') {
      this.recoverableBuffers.set(buffersRes.value);
      this.uncleanShutdownDetected.set(buffersRes.value.length > 0);
    }

    if (backupsRes.status === 'fulfilled') {
      this.backupGenerations.set(backupsRes.value);
    }

    if (procsRes.status === 'fulfilled') {
      this.processes.set(procsRes.value);
      this.hasLiveTelemetry.set(true);
    }

    if (logsRes.status === 'fulfilled') {
      this.logEntries.set(logsRes.value);
    }

    if (envRes.status === 'fulfilled') {
      const profiles = envRes.value.map((p) => p.name);
      const rows = envRes.value.flatMap((p) => p.entries);
      this.envProfiles.set(profiles);
      this.envVars.set(rows);
      this.activeEnvProfile.set(profiles[0] ?? '');
    }

    if (buildsRes.status === 'fulfilled') {
      this.buildTargets.set(buildsRes.value);
    }

    // Run secret scan & dependency audit in background without blocking initial UI hydration.
    void this.scanWorkspaceSecrets(clean);
    void this.runLiveDependencyAudit(clean);
  }

  async scanWorkspaceSecrets(workspaceRoot = this.currentWorkspacePath()): Promise<void> {
    if (!this.backend || !workspaceRoot) {
      return;
    }
    try {
      const findings = await this.backend.scanWorkspaceSecrets(workspaceRoot);
      this.secretAlerts.set(findings);
    } catch (err) {
      this.appendLog(
        'WARN',
        'core',
        `Workspace secret scan failed: ${err instanceof Error ? err.message : String(err)}`,
      );
    }
  }

  async runLiveDependencyAudit(workspaceRoot = this.currentWorkspacePath()): Promise<void> {
    if (!this.backend || !workspaceRoot) {
      return;
    }
    try {
      const report = await this.backend.runDependencyAudit(workspaceRoot);
      this.vulnerabilities.set(report.vulnerabilities);
      if (report.notes.length > 0) {
        this.auditStatusMessage.set(report.notes.join(' | '));
      } else if (report.offline) {
        this.auditStatusMessage.set('Dependency audit offline - no advisories retrieved.');
      } else {
        this.auditStatusMessage.set(
          `Audit complete (${report.toolsExecuted.join(', ') || 'no manifests'}): ${report.vulnerabilities.length} finding(s).`,
        );
      }
    } catch (err) {
      this.auditStatusMessage.set(
        `Dependency audit failed: ${err instanceof Error ? err.message : String(err)}`,
      );
    }
  }

  async refreshLogsFromBackend(): Promise<void> {
    if (!this.backend) {
      return;
    }
    try {
      const level = this.levelFilter();
      const subsystem = this.subsystemFilter();
      const text = this.logSearchQuery().trim();
      const entries = await this.backend.listLogs({
        level: level === 'ALL' ? undefined : level,
        subsystem: subsystem === 'all' ? undefined : subsystem,
        text: text || undefined,
        limit: this.maxLogEntries(),
      });
      this.logEntries.set(entries);
    } catch {
      // Keep current logs on transient read failure.
    }
  }

  // --- Crash Recovery Actions ---
  setHotExitMode(mode: HotExitMode): void {
    this.hotExitMode.set(mode);
    this.appendLog('INFO', 'core', `Hot Exit mode updated to "${mode}".`);
  }

  toggleBufferSelection(id: string): void {
    this.recoverableBuffers.update((prev) =>
      prev.map((item) => (item.id === id ? { ...item, selected: !item.selected } : item)),
    );
  }

  recoverSelected(): readonly RecoveryBufferItem[] {
    const selected = this.recoverableBuffers().filter((item) => item.selected);
    if (selected.length === 0) {
      return [];
    }
    const selectedIds = new Set(selected.map((item) => item.id));
    this.recoverableBuffers.update((prev) => prev.filter((item) => !selectedIds.has(item.id)));
    if (this.recoverableBuffers().length === 0) {
      this.uncleanShutdownDetected.set(false);
    }
    this.appendLog('INFO', 'editor', `Recovered ${selected.length} unsaved buffer(s).`);
    return selected;
  }

  discardAll(): number {
    const count = this.recoverableBuffers().length;
    this.recoverableBuffers.set([]);
    this.uncleanShutdownDetected.set(false);
    this.appendLog('WARN', 'editor', `Discarded ${count} recovery buffer(s).`);
    const ws = this.currentWorkspacePath();
    if (this.backend && ws) {
      void this.backend.discardRecovery(ws);
    }
    return count;
  }

  createBackup(
    label?: string,
    scope: BackupGenerationItem['scope'] = 'settings',
  ): BackupGenerationItem {
    const cleanLabel = label?.trim() || `Manual ${scope} backup`;
    const created: BackupGenerationItem = {
      id: this.nextId('bak'),
      label: cleanLabel,
      scope,
      createdAtIso: new Date().toISOString(),
      sizeKb: scope === 'full' ? 640 : scope === 'workspace' ? 280 : 156,
      itemCount: scope === 'full' ? 42 : scope === 'workspace' ? 20 : 14,
    };
    const limit = Math.max(1, this.maxBackupGenerations());
    this.backupGenerations.update((prev) => [created, ...prev].slice(0, limit));
    this.appendLog('INFO', 'core', `Created backup generation "${created.label}".`);
    const ws = this.currentWorkspacePath();
    if (this.backend && ws) {
      void this.backend
        .createBackup(ws, cleanLabel, limit)
        .then((real) => {
          this.backupGenerations.update((prev) =>
            [real, ...prev.filter((item) => item.id !== created.id && item.id !== real.id)].slice(
              0,
              limit,
            ),
          );
        })
        .catch(() => {
          // Keep optimistic entry on transient write error.
        });
    }
    return created;
  }

  restoreBackup(id: string): BackupGenerationItem | null {
    const target = this.backupGenerations().find((item) => item.id === id);
    if (!target) {
      return null;
    }
    this.lastRestoredBackupId.set(target.id);
    this.appendLog('INFO', 'core', `Restored backup "${target.label}" (${target.id}).`);
    const ws = this.currentWorkspacePath();
    if (this.backend && ws) {
      void this.backend.restoreBackup(ws, target.id);
    }
    return target;
  }

  // --- Workspace Trust Actions ---
  clearCurrentWorkspace(): void {
    this.currentWorkspacePath.set('');
    if (this.backend) {
      this.secretAlerts.set([]);
      this.vulnerabilities.set([]);
      this.envProfiles.set([]);
      this.buildTargets.set([]);
    }
  }

  syncTrustFromBackend(path: string, trusted: boolean): void {
    const clean = normalizePath(path);
    if (!clean) {
      return;
    }
    if (trusted) {
      this.trustedFolders.update((prev) => (prev.includes(clean) ? prev : [...prev, clean]));
    } else {
      this.trustedFolders.update((prev) => prev.filter((item) => normalizePath(item) !== clean));
    }
    this.workspaceFolders.update((prev) =>
      prev.map((folder) =>
        normalizePath(folder.path) === clean ? { ...folder, trusted } : folder,
      ),
    );
    this.trustDecidedAtIso.set(new Date().toISOString());
  }

  setCurrentWorkspace(path: string): void {
    const clean = normalizePath(path);
    if (!clean) {
      return;
    }
    this.currentWorkspacePath.set(clean);
    if (this.backend) {
      void this.hydrateWorkspace(clean);
    }
  }

  trustCurrentFolder(): void {
    this.trustFolder(this.currentWorkspacePath());
  }

  trustFolder(path: string): void {
    void this.trustFolderConfirmed(path);
  }

  /**
   * Trusts `path` and resolves once the decision is persisted by the backend (when one
   * exists). Resolves `false` if persisting failed, in which case commands stay blocked.
   */
  async trustFolderConfirmed(path: string): Promise<boolean> {
    const clean = normalizePath(path);
    if (!clean) {
      return false;
    }
    if (!this.backend) {
      this.trustedFolders.update((prev) => (prev.includes(clean) ? prev : [...prev, clean]));
      this.workspaceFolders.update((prev) =>
        prev.map((folder) =>
          normalizePath(folder.path) === clean ? { ...folder, trusted: true } : folder,
        ),
      );
      this.trustDecidedAtIso.set(new Date().toISOString());
      this.appendLog('INFO', 'core', `Trusted workspace folder "${clean}".`);
      this.trustPersistedTick.update((n) => n + 1);
      return true;
    }
    try {
      const state = await this.backend.trustFolder(clean);
      // The backend stores canonical paths after native OS confirmation; keep the opened path too.
      this.trustedFolders.set(
        state.trustedFolders.includes(clean)
          ? state.trustedFolders
          : [...state.trustedFolders, clean],
      );
      this.workspaceFolders.update((prev) =>
        prev.map((folder) =>
          normalizePath(folder.path) === clean ? { ...folder, trusted: true } : folder,
        ),
      );
      this.trustDecidedAtIso.set(new Date().toISOString());
      this.appendLog('INFO', 'core', `Trusted workspace folder "${clean}".`);
      this.trustPersistedTick.update((n) => n + 1);
      void this.runLiveDependencyAudit(clean);
      return true;
    } catch (err: unknown) {
      const reason = err instanceof Error ? err.message : String(err);
      this.appendLog(
        'WARN',
        'core',
        `Workspace trust confirmation was not persisted for "${clean}": ${reason}`,
      );
      return false;
    }
  }

  revokeFolderTrust(path: string): void {
    const clean = normalizePath(path);
    this.trustedFolders.update((prev) => prev.filter((item) => normalizePath(item) !== clean));
    this.workspaceFolders.update((prev) =>
      prev.map((folder) =>
        normalizePath(folder.path) === clean ? { ...folder, trusted: false } : folder,
      ),
    );
    this.trustDecidedAtIso.set(new Date().toISOString());
    this.appendLog('WARN', 'core', `Revoked workspace trust for "${clean}".`);
    if (this.backend && clean) {
      void this.backend
        .revokeTrust(clean)
        .then((state) => {
          this.trustedFolders.set(state.trustedFolders);
        })
        .catch(() => {
          // Keep local trust state if backend call fails.
        });
    }
  }

  enterRestrictedMode(): void {
    this.revokeFolderTrust(this.currentWorkspacePath());
  }

  isCapabilityAllowed(capability: WorkspaceCapability): boolean {
    if (this.workspaceTrusted()) {
      return true;
    }
    return !RESTRICTED_BLOCKED_CAPABILITIES.includes(capability);
  }

  // --- Secret Scanner & Vulnerabilities Actions ---
  scanSampleContent(
    content: string,
    filePath = '/workspace/dev-commander/src/config.ts',
    source: SecretAlertItem['source'] = 'editor',
  ): readonly SecretAlertItem[] {
    const found: SecretAlertItem[] = [];
    const lines = content.split(/\r?\n/);

    lines.forEach((lineText, idx) => {
      if (lineText.includes('dc-secret-ignore')) {
        return;
      }
      for (const rule of SECRET_RULES) {
        const re = new RegExp(rule.pattern.source, rule.pattern.flags);
        let match = re.exec(lineText);
        while (match) {
          found.push({
            id: this.nextId('sec'),
            ruleId: rule.ruleId,
            kind: rule.kind,
            severity: rule.severity,
            filePath,
            line: idx + 1,
            column: match.index + 1,
            redactedPreview: maskSecretMatch(match[0]),
            source,
            ignored: false,
          });
          match = re.exec(lineText);
        }
      }
    });

    if (found.length > 0) {
      this.secretAlerts.update((prev) => [...found, ...prev]);
      this.appendLog(
        'WARN',
        'core',
        `Secret scanner detected ${found.length} finding(s) in ${filePath} (redacted).`,
      );
    }
    return found;
  }

  toggleIgnoreSecretAlert(id: string): void {
    this.secretAlerts.update((prev) =>
      prev.map((item) => (item.id === id ? { ...item, ignored: !item.ignored } : item)),
    );
  }

  setVulnerabilitySeverityFilter(filter: 'all' | SecuritySeverity): void {
    this.vulnerabilitySeverityFilter.set(filter);
  }

  applyVulnerabilityFix(id: string): VulnerabilityRow | null {
    const target = this.vulnerabilities().find((item) => item.id === id);
    if (!target || !target.fixVersion) {
      return null;
    }
    if (this.backend) {
      if (this.vulnerabilityFixRunner) {
        this.vulnerabilityFixRunner(target);
        this.appendLog(
          'INFO',
          'core',
          `Dispatched dependency update for ${target.packageName} -> ${target.fixVersion} (${target.advisoryId}).`,
        );
      } else {
        this.appendLog(
          'WARN',
          'core',
          `Desktop advisory fix for ${target.packageName}@${target.fixVersion} requires running the workspace package manager update.`,
        );
      }
      return target;
    }
    this.vulnerabilities.update((prev) => prev.filter((item) => item.id !== id));
    this.appendLog(
      'INFO',
      'core',
      `Applied advisory fix for ${target.packageName} -> ${target.fixVersion} (${target.advisoryId}).`,
    );
    return target;
  }

  // --- Process & Resource Monitor Actions ---
  restartProcess(id: string): ProcessSnapshotRow | null {
    const target = this.processes().find((proc) => proc.id === id);
    if (!target || !target.restartable) {
      return null;
    }
    if (this.backend) {
      this.appendLog(
        'WARN',
        'core',
        `OS process telemetry is read-only for ${target.name} (PID ${target.pid}); refreshing live process list.`,
      );
      this.refreshProcesses();
      return null;
    }
    let updated: ProcessSnapshotRow | null = null;
    this.processes.update((prev) =>
      prev.map((proc) => {
        if (proc.id !== id || !proc.restartable) {
          return proc;
        }
        updated = {
          ...proc,
          pid: proc.pid + 17,
          status: 'running',
          uptimeSec: 1,
          cpuPct: 0.6,
        };
        return updated;
      }),
    );
    if (updated !== null) {
      const restarted: ProcessSnapshotRow = updated;
      this.appendLog('INFO', 'core', `Restarted process ${restarted.name} (PID ${restarted.pid}).`);
    }
    return updated;
  }

  killProcess(id: string): boolean {
    const target = this.processes().find((proc) => proc.id === id);
    if (!target || !target.restartable) {
      return false;
    }
    if (this.backend) {
      this.appendLog(
        'WARN',
        'core',
        `Direct OS process termination is disabled in read-only telemetry for ${target.name} (PID ${target.pid}).`,
      );
      this.refreshProcesses();
      return false;
    }
    this.processes.update((prev) =>
      prev.map((proc) =>
        proc.id === id ? { ...proc, status: 'stopped', cpuPct: 0, ramMb: 0 } : proc,
      ),
    );
    this.appendLog('WARN', 'core', `Terminated process ${target.name} (PID ${target.pid}).`);
    return true;
  }

  refreshProcesses(): void {
    if (this.backend) {
      void this.backend
        .listProcesses()
        .then((rows) => {
          this.processes.set(rows);
          this.hasLiveTelemetry.set(true);
        })
        .catch(() => {
          // Keep last known process snapshot.
        });
      return;
    }
    this.processes.update((prev) =>
      prev.map((proc) =>
        proc.status === 'running' ? { ...proc, uptimeSec: proc.uptimeSec + 5 } : proc,
      ),
    );
  }

  // --- Rotating Log Viewer & Sanitized Diagnostics Bundle ---
  setLevelFilter(level: 'ALL' | LogLevel): void {
    this.levelFilter.set(level);
  }

  setSubsystemFilter(subsystem: 'all' | LogSubsystem): void {
    this.subsystemFilter.set(subsystem);
  }

  setLogSearchQuery(query: string): void {
    this.logSearchQuery.set(query);
  }

  toggleLiveFollow(): boolean {
    let next = false;
    this.liveFollow.update((prev) => {
      next = !prev;
      return next;
    });
    return next;
  }

  appendLog(level: LogLevel, subsystem: LogSubsystem, message: string): LogEntryItem {
    const sanitizedMessage = redactSecretsInText(message);
    const entry: LogEntryItem = {
      id: this.nextId('log'),
      timestampIso: new Date().toISOString(),
      level,
      subsystem,
      message: sanitizedMessage,
    };
    const limit = Math.max(10, this.maxLogEntries());
    this.logEntries.update((prev) => [entry, ...prev].slice(0, limit));
    return entry;
  }

  exportSanitizedDiagnosticsBundle(): string {
    const payload = {
      schemaVersion: 1,
      generatedAtIso: new Date().toISOString(),
      sanitized: true,
      workspaceTrust: {
        workspacePath: this.currentWorkspacePath(),
        trusted: this.workspaceTrusted(),
        restrictedMode: this.restrictedMode(),
        trustedFolderCount: this.trustedFolders().length,
      },
      hotExitMode: this.hotExitMode(),
      recoveryBufferCount: this.recoverableBuffers().length,
      resources: {
        totalCpuPct: this.totalCpuPct(),
        totalRamMb: this.totalRamMb(),
        processes: this.processes().map((p) => ({
          name: p.name,
          subsystem: p.subsystem,
          status: p.status,
          cpuPct: p.cpuPct,
          ramMb: p.ramMb,
        })),
      },
      securitySummary: {
        activeSecretAlerts: this.activeSecretAlertCount(),
        vulnerabilityCount: this.vulnerabilities().length,
      },
      envKeysOnly: this.envVars().map((row) => ({
        key: row.key,
        profile: row.profile,
        sourceFile: row.sourceFile,
        sensitive: row.sensitive,
        value: row.sensitive ? '[REDACTED]' : redactSecretsInText(row.value),
      })),
      logs: this.logEntries().map((entry) => ({
        timestampIso: entry.timestampIso,
        level: entry.level,
        subsystem: entry.subsystem,
        message: redactSecretsInText(entry.message),
      })),
    };
    return redactSecretsInText(JSON.stringify(payload, null, 2));
  }

  // --- Multi-Root Workspaces, Layered Settings, .env & Build Targets ---
  setActiveSettingsScope(scope: SettingsScope): void {
    this.activeSettingsScope.set(scope);
  }

  addWorkspaceFolder(name: string, path: string): MultiRootFolderItem {
    const cleanPath = normalizePath(path);
    const cleanName = name.trim() || cleanPath.split('/').pop() || 'workspace-folder';
    const trusted = this.trustedFolders().some((f) => {
      const cleanF = normalizePath(f);
      return cleanPath === cleanF || cleanPath.startsWith(`${cleanF}/`);
    });
    const item: MultiRootFolderItem = {
      id: this.nextId('root'),
      name: cleanName,
      path: cleanPath,
      colorToken: 'var(--dc-accent)',
      trusted,
      modifiedSettingsCount: 0,
    };
    this.workspaceFolders.update((prev) => [...prev, item]);
    return item;
  }

  removeWorkspaceFolder(id: string): void {
    this.workspaceFolders.update((prev) => prev.filter((item) => item.id !== id));
  }

  setActiveEnvProfile(profile: string): void {
    this.activeEnvProfile.set(profile);
  }

  toggleEnvReveal(id: string): void {
    this.envVars.update((prev) =>
      prev.map((row) => (row.id === id ? { ...row, revealed: !row.revealed } : row)),
    );
  }

  hideAllEnvSecrets(): void {
    this.envVars.update((prev) =>
      prev.map((row) => (row.sensitive ? { ...row, revealed: false } : row)),
    );
  }

  upsertEnvVar(
    key: string,
    value: string,
    profile = this.activeEnvProfile(),
    sourceFile = '.env.local',
  ): EnvVarRow | null {
    const cleanKey = key
      .trim()
      .toUpperCase()
      .replace(/[^A-Z0-9_]/g, '_');
    if (!cleanKey) {
      return null;
    }
    const sensitive = SENSITIVE_KEY_RE.test(cleanKey);
    const existing = this.envVars().find((row) => row.key === cleanKey && row.profile === profile);
    if (existing) {
      const updated: EnvVarRow = {
        ...existing,
        value,
        sourceFile,
        sensitive,
        revealed: !sensitive,
      };
      this.envVars.update((prev) => prev.map((row) => (row.id === existing.id ? updated : row)));
      return updated;
    }

    const created: EnvVarRow = {
      id: this.nextId('env'),
      key: cleanKey,
      value,
      profile,
      sourceFile,
      sensitive,
      revealed: !sensitive,
    };
    this.envVars.update((prev) => [...prev, created]);
    return created;
  }

  deleteEnvVar(id: string): void {
    this.envVars.update((prev) => prev.filter((row) => row.id !== id));
  }

  getDisplayEnvValue(row: EnvVarRow): string {
    if (row.sensitive && !row.revealed) {
      return '******';
    }
    return row.value;
  }

  private nextId(prefix: string): string {
    this.seq += 1;
    return `${prefix}-${this.seq}`;
  }
}
