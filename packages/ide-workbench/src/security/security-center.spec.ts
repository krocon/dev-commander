import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { DESKTOP_RUNTIME } from '@dev-commander/ui-kit';
import {
  SECURITY_CENTER_BACKEND_API,
  SecurityCenterBackendApi,
  SecurityCenterService,
  redactSecretsInText,
} from './security-center.service';
import { SecurityDiagnosticsPanelComponent } from './security-diagnostics-panel.component';

function createFakeSecurityBackend(): {
  backend: SecurityCenterBackendApi;
  scannedRoots: string[];
  createdBackups: string[];
} {
  const scannedRoots: string[] = [];
  const createdBackups: string[] = [];

  const backend: SecurityCenterBackendApi = {
    loadTrust: async () => ({ trustedFolders: ['/tmp/ws-sec'] }),
    trustFolder: async (folderPath) => ({ trustedFolders: [folderPath] }),
    revokeTrust: async () => ({ trustedFolders: [] }),
    scanWorkspaceSecrets: async (workspaceRoot) => {
      scannedRoots.push(workspaceRoot);
      return [
        {
          id: 'sec-live-1',
          ruleId: 'aws-access-key',
          kind: 'AWS Access Key',
          severity: 'critical',
          filePath: `${workspaceRoot}/src/leak.ts`,
          line: 4,
          column: 12,
          redactedPreview: 'AKIA****MPLE',
          source: 'editor',
          ignored: false,
        },
      ];
    },
    scanSecretsText: async (filePath) => [
      {
        id: 'sec-text-1',
        ruleId: 'aws-access-key',
        kind: 'AWS Access Key',
        severity: 'critical',
        filePath,
        line: 1,
        column: 1,
        redactedPreview: 'AKIA****MPLE',
        source: 'editor',
        ignored: false,
      },
    ],
    runDependencyAudit: async () => ({
      vulnerabilities: [],
      notes: [],
      offline: false,
      toolsExecuted: ['pnpm audit'],
    }),
    listProcesses: async () => [
      {
        id: 'proc-1',
        pid: 101,
        name: 'dev-commander',
        subsystem: 'ide-shell',
        status: 'running',
        cpuPct: 1.1,
        ramMb: 100.1,
        uptimeSec: 10,
        restartable: false,
      },
      {
        id: 'proc-2',
        pid: 102,
        name: 'vtsls',
        subsystem: 'lsp',
        status: 'running',
        cpuPct: 2.2,
        ramMb: 200.2,
        uptimeSec: 10,
        restartable: false,
      },
    ],
    listLogs: async () => [],
    listRecoveryBuffers: async () => [],
    discardRecovery: async () => 0,
    listBackups: async () => [],
    createBackup: async (_ws, label) => {
      createdBackups.push(label);
      return {
        id: 'bk-live-1',
        label,
        createdAtIso: '2026-12-08T14:00:00Z',
        scope: 'settings',
        sizeKb: 24,
        itemCount: 3,
      };
    },
    restoreBackup: async (_ws, backupId) => ({
      id: backupId,
      label: 'Pre-test snapshot',
      createdAtIso: '2026-12-08T14:00:00Z',
      scope: 'settings',
      sizeKb: 24,
      itemCount: 3,
    }),
    discoverEnvFiles: async () => [
      {
        name: '.env',
        sourceFile: '/tmp/ws-sec/.env',
        entries: [
          {
            id: 'env-live-1',
            profile: '.env',
            key: 'API_SECRET_TOKEN',
            value: 'super-secret-live-value',
            sensitive: true,
            revealed: false,
            sourceFile: '/tmp/ws-sec/.env',
          },
        ],
      },
    ],
    discoverBuildSystems: async () => [],
    exportDiagnosticsBundle: async (outputPath) => ({
      outputPath,
      includedFiles: ['logs.json', 'system.json'],
    }),
  };

  return { backend, scannedRoots, createdBackups };
}

describe('Security, Recovery & Diagnostics Center (Backend-Driven Behavior)', () => {
  beforeEach(() => {
    TestBed.resetTestingModule();
  });

  it('enforces Workspace Trust capability gates in Restricted Mode', async () => {
    const { backend } = createFakeSecurityBackend();
    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: SECURITY_CENTER_BACKEND_API, useValue: backend },
      ],
    });

    const service = TestBed.inject(SecurityCenterService);
    await service.hydrateWorkspace('/tmp/ws-sec');
    expect(service.workspaceTrusted()).toBe(true);
    expect(service.isCapabilityAllowed('tasks')).toBe(true);

    service.enterRestrictedMode();
    expect(service.restrictedMode()).toBe(true);
    expect(service.isCapabilityAllowed('tasks')).toBe(false);
    expect(service.isCapabilityAllowed('aiShell')).toBe(false);
    expect(service.isCapabilityAllowed('readFiles')).toBe(true);
  });

  it('redacts secrets in logs and diagnostics bundle, scans via backend, and masks hydrated .env entries', async () => {
    const { backend, scannedRoots } = createFakeSecurityBackend();
    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: SECURITY_CENTER_BACKEND_API, useValue: backend },
      ],
    });

    const service = TestBed.inject(SecurityCenterService);
    await service.hydrateWorkspace('/tmp/ws-sec');

    const fakeAws = 'AKIAIOSFODNN7EXAMPLE';
    const fakeGh = 'ghp_1234567890abcdefghijklmno';
    const redacted = redactSecretsInText(`key=${fakeAws} token=${fakeGh}`);
    expect(redacted).not.toContain(fakeAws);
    expect(redacted).not.toContain(fakeGh);

    const logEntry = service.appendLog('WARN', 'git', `Leak test ${fakeAws}`);
    expect(logEntry.message).not.toContain(fakeAws);

    await service.scanWorkspaceSecrets('/tmp/ws-sec');
    expect(scannedRoots.length).toBeGreaterThanOrEqual(1);
    expect(scannedRoots.every((r) => r === '/tmp/ws-sec')).toBe(true);
    expect(service.secretAlerts().map((a) => a.id)).toEqual(['sec-live-1']);

    const envRow = service.envVars().find((r) => r.id === 'env-live-1');
    expect(envRow).toBeDefined();
    if (envRow) {
      service.hideAllEnvSecrets();
      const masked = service.envVars().find((r) => r.id === 'env-live-1');
      expect(masked ? service.getDisplayEnvValue(masked) : '').toBe('******');

      service.toggleEnvReveal('env-live-1');
      const revealed = service.envVars().find((r) => r.id === 'env-live-1');
      expect(revealed ? service.getDisplayEnvValue(revealed) : '').toBe('super-secret-live-value');
      service.hideAllEnvSecrets();
    }

    const bundle = service.exportSanitizedDiagnosticsBundle();
    expect(bundle).not.toContain(fakeAws);
    expect(bundle).not.toContain('super-secret-live-value');
    expect(bundle).toContain('[REDACTED]');
  });

  it('rounds totalRamMb without IEEE 754 drift, formats GB/MB labels, and renders panel shell', async () => {
    const { backend } = createFakeSecurityBackend();
    TestBed.configureTestingModule({
      imports: [SecurityDiagnosticsPanelComponent],
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: SECURITY_CENTER_BACKEND_API, useValue: backend },
      ],
    });

    const service = TestBed.inject(SecurityCenterService);
    await service.hydrateWorkspace('/tmp/ws-sec');

    expect(service.totalRamMb()).toBe(300.3);
    expect(service.formattedTotalRam()).toBe('300 MB');

    service.processes.set([
      {
        id: 'p3',
        pid: 103,
        name: 'rust-analyzer',
        subsystem: 'lsp',
        status: 'running',
        cpuPct: 5.0,
        ramMb: 1536.0,
        uptimeSec: 20,
        restartable: false,
      },
    ]);
    expect(service.totalRamMb()).toBe(1536);
    expect(service.formattedTotalRam()).toBe('1.5 GB');

    const fixture = TestBed.createComponent(SecurityDiagnosticsPanelComponent);
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('Security');
    expect(fixture.nativeElement.textContent).toContain('Secrets');
  });
});
