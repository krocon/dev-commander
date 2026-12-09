import { TestBed } from '@angular/core/testing';
import { describe, expect, it, vi } from 'vitest';
import {
  CrashReportExportResultDto,
  CrashReportPreviewDto,
  CrashReportSubmitResultDto,
  CrashReportSummaryDto,
  RELEASE_TRUST_BACKEND_API,
  ReleaseSettingsDto,
  ReleaseStatusSnapshotDto,
  ReleaseTrustBackendApi,
  UpdateCheckOutcomeDto,
  UpdateInstallOutcomeDto,
  UpdateStageResultDto,
} from '@dev-commander/ide-workbench/tokens';
import {
  ReleaseTrustService,
  SettingsReleasePageComponent,
  UpdateReleaseDialogComponent,
} from '@dev-commander/ide-workbench/release';

function createFakeReleaseBackend(
  overrides: Partial<ReleaseTrustBackendApi> = {},
): ReleaseTrustBackendApi {
  let settings: ReleaseSettingsDto = {
    autoUpdateEnabled: true,
    updateChannel: 'stable',
    crashReportingOptIn: false,
    usageTelemetryOptIn: false,
    crashReportEndpoint: null,
  };
  let reports: CrashReportSummaryDto[] = [];
  const payloads = new Map<string, string>();

  const defaultSnapshot = (): ReleaseStatusSnapshotDto => ({
    currentVersion: '1.0.0',
    platformTarget: 'darwin-aarch64',
    activeEndpoint:
      settings.updateChannel === 'beta'
        ? 'https://github.com/krocon/dev-commander/releases/download/beta/latest.json'
        : 'https://github.com/krocon/dev-commander/releases/latest/download/latest.json',
    settings: { ...settings },
    policy: { disabled: false, source: null, reason: null },
  });

  const base: ReleaseTrustBackendApi = {
    getSettings: vi.fn(async () => defaultSnapshot()),
    saveSettings: vi.fn(async (next) => {
      settings = { ...next };
      return defaultSnapshot();
    }),
    checkForUpdate: vi.fn(async (): Promise<UpdateCheckOutcomeDto> => ({
      status: 'available',
      currentVersion: '1.0.0',
      availableVersion: '1.1.0',
      channel: settings.updateChannel,
      target: 'darwin-aarch64',
      releaseNotes: '## [1.1.0]\n- Signed release update\n- Security fixes',
      pubDate: '2026-12-09T16:00:00Z',
      downloadUrl: 'https://github.com/krocon/dev-commander/releases/download/v1.1.0/app.tar.gz',
      signature: 'dW50cnVzdGVkIGNvbW1lbnQ6IHRlc3Q=',
      policy: { disabled: false, source: null, reason: null },
      message: 'Dev Commander 1.1.0 is available.',
    })),
    verifyAndStageUpdate: vi.fn(async (): Promise<UpdateStageResultDto> => ({
      version: '1.1.0',
      verified: true,
      sha256: 'a'.repeat(64),
      byteLength: 4096,
      hasUnsavedChanges: false,
      message: 'Verified Minisign/Ed25519 signature for Dev Commander 1.1.0.',
    })),
    installAndRestart: vi.fn(async (version, unsavedMode): Promise<UpdateInstallOutcomeDto> => ({
      installed: true,
      restarted: false,
      hotExitSavedCount: unsavedMode === 'hotExitSnapshot' ? 2 : 0,
      version,
      message: `Installed ${version} (${unsavedMode}).`,
    })),
    recordWebViewError: vi.fn(async (input): Promise<CrashReportSummaryDto> => {
      const id = `crash-test-${reports.length + 1}`;
      const scrub = (s: string) =>
        s
          .replace(/\/Users\/[A-Za-z0-9._-]+/g, '<HOME>')
          .replace(/sk-[A-Za-z0-9_-]{10,}/g, '[REDACTED]');
      const scrubbed = scrub(input.message);
      const summary: CrashReportSummaryDto = {
        id,
        createdAtMs: 1765296000000,
        source: input.source,
        appVersion: '1.0.0',
        summary: scrubbed,
        redactionCount: 2,
        exported: false,
      };
      reports = [summary, ...reports];
      payloads.set(id, JSON.stringify({ ...summary, stackTrace: scrub(input.stack) }, null, 2));
      return summary;
    }),
    listCrashReports: vi.fn(async () => reports),
    previewCrashReport: vi.fn(async (id): Promise<CrashReportPreviewDto> => {
      const summary = reports.find((r) => r.id === id);
      if (!summary) throw new Error('not found');
      return {
        summary,
        scrubbedJson: payloads.get(id) ?? '{}',
        scrubbedFields: [
          'Home directories (<HOME>)',
          'API keys, tokens & credentials ([REDACTED])',
        ],
      };
    }),
    exportCrashReport: vi.fn(async (id): Promise<CrashReportExportResultDto> => {
      const scrubbedJson = payloads.get(id) ?? '{}';
      reports = reports.map((r) => (r.id === id ? { ...r, exported: true } : r));
      return {
        reportId: id,
        exportPath: `/tmp/exports/${id}.json`,
        byteLength: scrubbedJson.length,
        scrubbedJson,
      };
    }),
    submitCrashReport: vi.fn(async (id, confirmed): Promise<CrashReportSubmitResultDto> => {
      if (!confirmed || !settings.crashReportingOptIn || !settings.crashReportEndpoint) {
        throw new Error('Opt-in, HTTPS endpoint, and preview confirmation required.');
      }
      const scrubbedJson = payloads.get(id) ?? '{}';
      return {
        reportId: id,
        endpoint: settings.crashReportEndpoint,
        httpStatus: 202,
        byteLength: scrubbedJson.length,
        scrubbedJson,
      };
    }),
    deleteCrashReport: vi.fn(async (id) => {
      reports = reports.filter((r) => r.id !== id);
      return true;
    }),
  };

  return { ...base, ...overrides };
}

describe('Prompt 023: UpdateReleaseDialogComponent (Release Notes, Later, Tampered Error, Dirty-Buffer Guard)', () => {
  it('emits closed when clicking Later without triggering restart', async () => {
    const backend = createFakeReleaseBackend();
    TestBed.configureTestingModule({
      imports: [UpdateReleaseDialogComponent],
      providers: [{ provide: RELEASE_TRUST_BACKEND_API, useValue: backend }],
    });
    const service = TestBed.inject(ReleaseTrustService);
    await service.checkForUpdates(true);

    const fixture = TestBed.createComponent(UpdateReleaseDialogComponent);
    const closedSpy = vi.fn();
    fixture.componentRef.instance.closed.subscribe(closedSpy);
    fixture.componentRef.setInput('open', true);
    fixture.detectChanges();
    await fixture.whenStable();

    const laterBtn = (fixture.nativeElement as HTMLElement).querySelector(
      '[data-testid="dc-update-later-btn"]',
    ) as HTMLButtonElement;
    laterBtn.click();
    expect(closedSpy).toHaveBeenCalledTimes(1);
    expect(backend.installAndRestart).not.toHaveBeenCalled();
  });
  it('shows release notes, verifies update, and guards Restart Now when dirty buffers exist', async () => {
    const backend = createFakeReleaseBackend();
    TestBed.configureTestingModule({
      imports: [UpdateReleaseDialogComponent],
      providers: [{ provide: RELEASE_TRUST_BACKEND_API, useValue: backend }],
    });

    const service = TestBed.inject(ReleaseTrustService);
    await service.checkForUpdates(true);

    const fixture = TestBed.createComponent(UpdateReleaseDialogComponent);
    const saveAllSpy = vi.fn(async () => undefined);
    fixture.componentRef.setInput('open', true);
    fixture.componentRef.setInput('dirtyBuffers', [
      { id: 'buf-1', label: 'src/app.ts' },
      { id: 'buf-2', label: 'README.md' },
    ]);
    fixture.componentRef.setInput('saveAllBeforeRestart', saveAllSpy);
    fixture.detectChanges();
    await fixture.whenStable();

    const host = fixture.nativeElement as HTMLElement;
    expect(host.querySelector('[data-testid="dc-upd-available-version"]')?.textContent).toContain(
      '1.1.0',
    );
    expect(host.querySelector('[data-testid="dc-upd-release-notes"]')?.textContent).toContain(
      'Signed release update',
    );

    // Click Download & Verify
    const verifyBtn = host.querySelector(
      '[data-testid="dc-update-verify-btn"]',
    ) as HTMLButtonElement;
    verifyBtn.click();
    await fixture.whenStable();
    fixture.detectChanges();

    expect(host.querySelector('[data-testid="dc-upd-verified-banner"]')).toBeTruthy();

    // Click Restart Now while dirty buffers are open -> MUST NOT restart immediately!
    const restartBtn = host.querySelector(
      '[data-testid="dc-update-restart-btn"]',
    ) as HTMLButtonElement;
    restartBtn.click();
    fixture.detectChanges();

    expect(backend.installAndRestart).not.toHaveBeenCalled();
    const dirtyGuard = host.querySelector('[data-testid="dc-update-dirty-guard"]');
    expect(dirtyGuard?.textContent).toContain('src/app.ts');
    expect(dirtyGuard?.textContent).toContain('README.md');

    // Confirm Hot-Exit Snapshot & Restart
    const hotExitBtn = host.querySelector(
      '[data-testid="dc-update-dirty-hot-exit"]',
    ) as HTMLButtonElement;
    hotExitBtn.click();
    await fixture.whenStable();
    fixture.detectChanges();

    expect(backend.installAndRestart).toHaveBeenCalledWith('1.1.0', 'hotExitSnapshot');

    // Re-open dirty guard and test Save All & Restart
    restartBtn.click();
    fixture.detectChanges();
    const saveAllBtn = host.querySelector(
      '[data-testid="dc-update-dirty-save-all"]',
    ) as HTMLButtonElement;
    saveAllBtn.click();
    await fixture.whenStable();

    expect(saveAllSpy).toHaveBeenCalledTimes(1);
    expect(backend.installAndRestart).toHaveBeenCalledWith('1.1.0', 'savedAll');
  });

  it('surfaces cryptographic signature verification failure on tampered artifacts', async () => {
    const backend = createFakeReleaseBackend({
      verifyAndStageUpdate: vi.fn(async () => {
        throw new Error('Cryptographic update signature verification failed: invalid signature');
      }),
    });
    TestBed.configureTestingModule({
      imports: [UpdateReleaseDialogComponent],
      providers: [{ provide: RELEASE_TRUST_BACKEND_API, useValue: backend }],
    });

    const service = TestBed.inject(ReleaseTrustService);
    await service.checkForUpdates(true);

    const fixture = TestBed.createComponent(UpdateReleaseDialogComponent);
    fixture.componentRef.setInput('open', true);
    fixture.detectChanges();
    await fixture.whenStable();

    const host = fixture.nativeElement as HTMLElement;
    const verifyBtn = host.querySelector(
      '[data-testid="dc-update-verify-btn"]',
    ) as HTMLButtonElement;
    verifyBtn.click();
    await fixture.whenStable();
    fixture.detectChanges();

    const errBanner = host.querySelector('[data-testid="dc-upd-error-banner"]');
    expect(errBanner?.textContent).toContain('Cryptographic update signature verification failed');
    expect(host.querySelector('[data-testid="dc-update-restart-btn"]')).toBeNull();
  });
});

describe('Prompt 023: SettingsReleasePageComponent (Policy Disable, Opt-In Defaults, Crash Preview & Export)', () => {
  it('shows Disabled by enterprise policy banner and locks update controls when policy is active', async () => {
    const backend = createFakeReleaseBackend({
      getSettings: vi.fn(async (): Promise<ReleaseStatusSnapshotDto> => ({
        currentVersion: '1.0.0',
        platformTarget: 'darwin-aarch64',
        activeEndpoint:
          'https://github.com/krocon/dev-commander/releases/latest/download/latest.json',
        settings: {
          autoUpdateEnabled: true,
          updateChannel: 'stable',
          crashReportingOptIn: false,
          usageTelemetryOptIn: false,
          crashReportEndpoint: null,
        },
        policy: {
          disabled: true,
          source: 'policyFile',
          reason: 'Managed centrally by IT policy.json',
        },
      })),
    });

    TestBed.configureTestingModule({
      imports: [SettingsReleasePageComponent],
      providers: [{ provide: RELEASE_TRUST_BACKEND_API, useValue: backend }],
    });

    const fixture = TestBed.createComponent(SettingsReleasePageComponent);
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    const host = fixture.nativeElement as HTMLElement;
    const policyBanner = host.querySelector('[data-testid="dc-updater-policy-banner"]');
    expect(policyBanner?.textContent).toContain('Disabled by enterprise policy');
    expect(policyBanner?.textContent).toContain('Managed centrally by IT policy.json');

    const autoCheck = host.querySelector(
      '[data-testid="dc-setting-auto-update-enabled"]',
    ) as HTMLInputElement;
    const channelSel = host.querySelector(
      '[data-testid="dc-setting-update-channel"]',
    ) as HTMLSelectElement;
    const checkBtn = host.querySelector(
      '[data-testid="dc-settings-check-updates-btn"]',
    ) as HTMLButtonElement;
    expect(autoCheck.disabled).toBe(true);
    expect(channelSel.disabled).toBe(true);
    expect(checkBtn.disabled).toBe(true);
  });

  it('defaults telemetry/crash opt-in to false and previews + exports scrubbed crash reports', async () => {
    const backend = createFakeReleaseBackend();
    TestBed.configureTestingModule({
      imports: [SettingsReleasePageComponent],
      providers: [{ provide: RELEASE_TRUST_BACKEND_API, useValue: backend }],
    });

    const service = TestBed.inject(ReleaseTrustService);
    const created = await service.recordWebViewError({
      source: 'webViewError',
      message: 'Crash at /Users/alice/app.ts with sk-ant-1234567890abcdef',
      stack: 'at render (/Users/alice/app.ts:10)',
      context: 'window.onerror',
    });

    const fixture = TestBed.createComponent(SettingsReleasePageComponent);
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    const host = fixture.nativeElement as HTMLElement;
    const crashOptIn = host.querySelector(
      '[data-testid="dc-setting-crash-opt-in"]',
    ) as HTMLInputElement;
    const telemetryOptIn = host.querySelector(
      '[data-testid="dc-setting-telemetry-opt-in"]',
    ) as HTMLInputElement;
    expect(crashOptIn.checked).toBe(false);
    expect(telemetryOptIn.checked).toBe(false);

    const previewBtn = host.querySelector(
      `[data-testid="dc-crash-preview-btn-${created.id}"]`,
    ) as HTMLButtonElement;
    previewBtn.click();
    await fixture.whenStable();
    fixture.detectChanges();

    const previewJson = host.querySelector('[data-testid="dc-crash-preview-json"]')?.textContent;
    expect(previewJson).toContain('<HOME>');
    expect(previewJson).toContain('[REDACTED]');
    expect(previewJson).not.toContain('alice');
    expect(previewJson).not.toContain('sk-ant-123456');

    const exportBtn = host.querySelector(
      '[data-testid="dc-crash-preview-export-btn"]',
    ) as HTMLButtonElement;
    exportBtn.click();
    await fixture.whenStable();
    fixture.detectChanges();

    expect(backend.exportCrashReport).toHaveBeenCalledWith(created.id, true);
    expect(host.querySelector('[data-testid="dc-crash-export-status"]')?.textContent).toContain(
      created.id,
    );

    // Without opt-in + endpoint, Submit button is hidden; once enabled, preview exposes Submit.
    expect(host.querySelector('[data-testid="dc-crash-preview-submit-btn"]')).toBeNull();
    await service.saveSettings({
      ...service.statusSnapshot().settings,
      crashReportingOptIn: true,
      crashReportEndpoint: 'https://crash.example.org/ingest',
    });
    fixture.detectChanges();
    const submitBtn = host.querySelector(
      '[data-testid="dc-crash-preview-submit-btn"]',
    ) as HTMLButtonElement;
    expect(submitBtn).toBeTruthy();
    submitBtn.click();
    await fixture.whenStable();
    fixture.detectChanges();
    expect(backend.submitCrashReport).toHaveBeenCalledWith(created.id, true);
    expect(host.querySelector('[data-testid="dc-crash-submit-status"]')?.textContent).toContain(
      'HTTP 202',
    );
  });
});
