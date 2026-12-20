import {
  BackupGenerationItem,
  BuildTargetRow,
  EnvVarRow,
  LogEntryItem,
  MultiRootFolderItem,
  ProcessSnapshotRow,
  RecoveryBufferItem,
  SecretAlertItem,
  SecuritySeverity,
  VulnerabilityRow,
  WorkspaceCapability,
} from './security.models';

export const RESTRICTED_BLOCKED_CAPABILITIES: readonly WorkspaceCapability[] = [
  'tasks',
  'workspaceLsp',
  'extensions',
  'gitHooks',
  'httpScripts',
  'mcpServers',
  'aiShell',
];

export const SENSITIVE_KEY_RE = /(?:SECRET|TOKEN|KEY|PASSWORD|PASSWD|CREDENTIAL|AUTH|PRIVATE)/i;

export interface SecretRule {
  readonly ruleId: string;
  readonly kind: string;
  readonly severity: SecuritySeverity;
  readonly pattern: RegExp;
}

export const SECRET_RULES: readonly SecretRule[] = [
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

export function maskSecretMatch(raw: string): string {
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

export function normalizePath(raw: string): string {
  return raw.replace(/\\/g, '/').replace(/\/+$/, '');
}

export const INITIAL_RECOVERY_BUFFERS: readonly RecoveryBufferItem[] = [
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

export const INITIAL_BACKUPS: readonly BackupGenerationItem[] = [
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

export const INITIAL_SECRET_ALERTS: readonly SecretAlertItem[] = [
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

export const INITIAL_VULNERABILITIES: readonly VulnerabilityRow[] = [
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

export const INITIAL_PROCESSES: readonly ProcessSnapshotRow[] = [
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

export const INITIAL_LOGS: readonly LogEntryItem[] = [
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

export const INITIAL_WORKSPACES: readonly MultiRootFolderItem[] = [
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

export const INITIAL_ENV_VARS: readonly EnvVarRow[] = [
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

export const INITIAL_BUILD_TARGETS: readonly BuildTargetRow[] = [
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
