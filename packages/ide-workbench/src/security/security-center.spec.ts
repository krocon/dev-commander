import { TestBed } from '@angular/core/testing';
import { SecurityCenterService, redactSecretsInText } from './security-center.service';
import { SecurityDiagnosticsPanelComponent } from './security-diagnostics-panel.component';

describe('Security, Recovery & Diagnostics Center (Prompts 035 & 036)', () => {
  it('enforces Workspace Trust capability gates in Restricted Mode', () => {
    const service = TestBed.inject(SecurityCenterService);
    service.trustCurrentFolder();
    expect(service.workspaceTrusted()).toBe(true);
    expect(service.isCapabilityAllowed('tasks')).toBe(true);

    service.enterRestrictedMode();
    expect(service.restrictedMode()).toBe(true);
    expect(service.isCapabilityAllowed('tasks')).toBe(false);
    expect(service.isCapabilityAllowed('aiShell')).toBe(false);
    expect(service.isCapabilityAllowed('readFiles')).toBe(true);

    service.trustCurrentFolder();
    expect(service.workspaceTrusted()).toBe(true);
  });

  it('redacts secrets in logs and diagnostics bundle and masks sensitive .env values', () => {
    const service = TestBed.inject(SecurityCenterService);
    const fakeAws = 'AKIAIOSFODNN7EXAMPLE';
    const fakeGh = 'ghp_1234567890abcdefghijklmno';

    const redacted = redactSecretsInText(`key=${fakeAws} token=${fakeGh}`);
    expect(redacted).not.toContain(fakeAws);
    expect(redacted).not.toContain(fakeGh);

    const logEntry = service.appendLog('WARN', 'git', `Leak test ${fakeAws}`);
    expect(logEntry.message).not.toContain(fakeAws);

    const findings = service.scanSampleContent(
      `const a = "${fakeAws}";\nconst ignored = "${fakeGh}"; // dc-secret-ignore\n`,
      '/workspace/dev-commander/src/leak.ts',
    );
    expect(findings.length).toBe(1);
    expect(findings[0]?.redactedPreview).not.toContain(fakeAws);

    const sensitiveEnv = service.envVars().find((row) => row.sensitive);
    expect(sensitiveEnv).toBeDefined();
    if (sensitiveEnv) {
      service.hideAllEnvSecrets();
      const maskedRow = service.envVars().find((row) => row.id === sensitiveEnv.id);
      expect(maskedRow ? service.getDisplayEnvValue(maskedRow) : '').toBe('******');

      service.toggleEnvReveal(sensitiveEnv.id);
      const revealedRow = service.envVars().find((row) => row.id === sensitiveEnv.id);
      expect(revealedRow ? service.getDisplayEnvValue(revealedRow) : '').toBe(sensitiveEnv.value);
      service.hideAllEnvSecrets();
    }

    const bundle = service.exportSanitizedDiagnosticsBundle();
    expect(bundle).not.toContain(fakeAws);
    expect(bundle).not.toContain('sk-local-demo-placeholder-9876543210');
    expect(bundle).toContain('[REDACTED]');
  });

  it('handles crash recovery, backups, process controls, and renders <dc-security-diagnostics-panel>', () => {
    const service = TestBed.inject(SecurityCenterService);
    const backup = service.createBackup('Pre-test snapshot', 'settings');
    expect(service.restoreBackup(backup.id)?.id).toBe(backup.id);

    const restartable = service.processes().find((p) => p.restartable);
    if (restartable) {
      const restarted = service.restartProcess(restartable.id);
      expect(restarted?.pid).toBeGreaterThan(restartable.pid);
    }

    TestBed.configureTestingModule({
      imports: [SecurityDiagnosticsPanelComponent],
    });
    const fixture = TestBed.createComponent(SecurityDiagnosticsPanelComponent);
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('Security & Diagnostics');
    expect(fixture.nativeElement.textContent).toContain('Secret Scanner');
  });

  it('rounds totalRamMb cleanly without IEEE 754 drift and formats GB/MB labels', () => {
    const service = TestBed.inject(SecurityCenterService);
    service.processes.set([
      {
        id: 'p1',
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
        id: 'p2',
        pid: 102,
        name: 'vtsls',
        subsystem: 'lsp',
        status: 'running',
        cpuPct: 2.2,
        ramMb: 200.2,
        uptimeSec: 10,
        restartable: false,
      },
    ]);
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
  });
});
