import { TestBed } from '@angular/core/testing';
import {
  CustomLspServerSpec,
  LSP_BACKEND_API,
  LspBackendApi,
  LspInstallProgress,
  LspInstallResult,
  LspRegistryServerStatus,
  LspStatusPopoverComponent,
} from '@dev-commander/ide-workbench/lsp';
import { SettingsLanguagesPageComponent } from '@dev-commander/ide-workbench/settings';
import { describe, expect, it, vi } from 'vitest';

describe('Prompt 019: Language Packs & LSP Registry UI', () => {
  it('shows gopls install offer for .go file in LspStatusPopoverComponent and requires explicit confirmation', async () => {
    const goplsEntry: LspRegistryServerStatus = {
      id: 'gopls',
      displayName: 'gopls (Go Language Server)',
      serverKind: 'go',
      languages: ['go'],
      fileExtensions: ['go'],
      rootMarkers: ['go.mod'],
      version: '0.18.1',
      installedVersion: null,
      updateAvailable: false,
      license: 'BSD-3-Clause',
      homepage: 'https://pkg.go.dev/golang.org/x/tools/gopls',
      description: 'Official Go language server.',
      installStrategy: 'goInstall',
      installed: false,
      managedByIde: false,
      supportsAutoInstall: true,
      matchesActiveFile: true,
      requiresRuntime: 'go',
      runtimeAvailable: true,
      source: null,
      resolvedCommand: null,
      installHint: 'go install golang.org/x/tools/gopls@v0.18.1',
    };

    const installSpy = vi.fn(
      async (
        serverId: string,
        confirmed: boolean,
        onProgress: (p: LspInstallProgress) => void,
      ): Promise<LspInstallResult> => {
        onProgress({
          serverId,
          stage: 'completed',
          bytesDownloaded: 0,
          totalBytes: 0,
          message: 'Installed',
        });
        return {
          serverId,
          version: '0.18.1',
          sha256: 'a'.repeat(64),
          installDir: '/ide/lsp-servers/gopls/0.18.1',
          entrypoint: '/ide/lsp-servers/gopls/0.18.1/bin/gopls',
          status: {
            ...goplsEntry,
            installed: true,
            managedByIde: true,
            installedVersion: '0.18.1',
          },
        };
      },
    );

    const fakeBackend: LspBackendApi = {
      isDesktopLive: true,
      listServerStatuses: async () => [],
      restartServer: async (kind) => ({
        kind,
        name: kind,
        state: 'ready',
        restartCount: 0,
      }),
      getDiagnostics: async () => [],
      requestCompletion: async () => ({ isIncomplete: false, items: [] }),
      requestHover: async () => null,
      requestCodeActions: async () => [],
      extractRustRunnables: async () => [],
      listLspRegistry: async (_ws, activePath) =>
        activePath?.endsWith('.go') ? [goplsEntry] : [{ ...goplsEntry, matchesActiveFile: false }],
      installLspServer: installSpy,
    };

    await TestBed.configureTestingModule({
      imports: [LspStatusPopoverComponent],
      providers: [{ provide: LSP_BACKEND_API, useValue: fakeBackend }],
    }).compileComponents();

    const fixture = TestBed.createComponent(LspStatusPopoverComponent);
    fixture.componentRef.setInput('open', true);
    fixture.componentRef.setInput('restrictedMode', false);
    fixture.componentRef.setInput('activeFilePath', '/workspace/cmd/main.go');
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    const installBtn = el.querySelector<HTMLButtonElement>(
      '[data-testid="lsp-install-offer-gopls"]',
    );
    expect(installBtn).toBeTruthy();
    expect(installBtn?.textContent).toContain('Install gopls');

    // Clicking Install MUST NOT immediately invoke backend without confirmation!
    installBtn?.click();
    fixture.detectChanges();
    expect(installSpy).not.toHaveBeenCalled();

    const confirmBox = el.querySelector('[data-testid="lsp-install-confirm"]');
    expect(confirmBox?.textContent).toContain('gopls (Go Language Server)');
    const confirmBtn = el.querySelector<HTMLButtonElement>(
      '[data-testid="lsp-install-confirm-btn"]',
    );
    expect(confirmBtn).toBeTruthy();

    confirmBtn?.click();
    await fixture.whenStable();
    fixture.detectChanges();
    expect(installSpy).toHaveBeenCalledWith('gopls', true, expect.any(Function), '.');
  });

  it('disables gopls install button in Restricted Mode', async () => {
    const fakeBackend: LspBackendApi = {
      isDesktopLive: true,
      listServerStatuses: async () => [],
      restartServer: async (kind) => ({ kind, name: kind, state: 'stopped', restartCount: 0 }),
      getDiagnostics: async () => [],
      requestCompletion: async () => ({ isIncomplete: false, items: [] }),
      requestHover: async () => null,
      requestCodeActions: async () => [],
      extractRustRunnables: async () => [],
      listLspRegistry: async () => [
        {
          id: 'gopls',
          displayName: 'gopls (Go Language Server)',
          serverKind: 'go',
          languages: ['go'],
          fileExtensions: ['go'],
          rootMarkers: ['go.mod'],
          version: '0.18.1',
          installedVersion: null,
          updateAvailable: false,
          license: 'BSD-3-Clause',
          homepage: 'https://pkg.go.dev/golang.org/x/tools/gopls',
          description: 'Official Go language server.',
          installStrategy: 'goInstall',
          installed: false,
          managedByIde: false,
          supportsAutoInstall: true,
          matchesActiveFile: true,
          requiresRuntime: 'go',
          runtimeAvailable: true,
          source: null,
          resolvedCommand: null,
          installHint: 'go install golang.org/x/tools/gopls@v0.18.1',
        },
      ],
    };

    await TestBed.configureTestingModule({
      imports: [LspStatusPopoverComponent],
      providers: [{ provide: LSP_BACKEND_API, useValue: fakeBackend }],
    }).compileComponents();

    const fixture = TestBed.createComponent(LspStatusPopoverComponent);
    fixture.componentRef.setInput('open', true);
    fixture.componentRef.setInput('restrictedMode', true);
    fixture.componentRef.setInput('activeFilePath', '/workspace/main.go');
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    const installBtn = el.querySelector<HTMLButtonElement>(
      '[data-testid="lsp-install-offer-gopls"]',
    );
    expect(installBtn?.disabled).toBe(true);
  });

  it('shows dynamic registry/custom servers, live Current File state, and emits languages-frameworks settings in LspStatusPopoverComponent', async () => {
    const goplsEntry: LspRegistryServerStatus = {
      id: 'gopls',
      displayName: 'gopls (Go Language Server)',
      serverKind: 'go',
      languages: ['go'],
      fileExtensions: ['go'],
      rootMarkers: ['go.mod'],
      version: '0.18.1',
      installedVersion: '0.18.1',
      updateAvailable: false,
      license: 'BSD-3-Clause',
      homepage: 'https://pkg.go.dev/golang.org/x/tools/gopls',
      description: 'Official Go language server.',
      installStrategy: 'goInstall',
      installed: true,
      managedByIde: true,
      supportsAutoInstall: true,
      matchesActiveFile: true,
      requiresRuntime: 'go',
      runtimeAvailable: true,
      source: 'ideManaged',
      resolvedCommand: '/ide/lsp-servers/gopls/0.18.1/bin/gopls',
      installHint: 'go install golang.org/x/tools/gopls@v0.18.1',
    };

    const fakeBackend: LspBackendApi = {
      isDesktopLive: true,
      listServerStatuses: async () => [
        {
          kind: 'go',
          serverId: 'gopls',
          name: 'gopls (Go Language Server)',
          version: '0.18.1-live',
          state: 'ready',
          binaryPath: '/ide/lsp-servers/gopls/0.18.1/bin/gopls',
          workspaceRoot: '/workspace/go-service',
          restartCount: 0,
        },
        {
          kind: 'custom',
          serverId: 'myext-lsp',
          name: 'MyExt Custom LSP',
          version: '9.8.7',
          state: 'ready',
          binaryPath: '/usr/local/bin/myext-lsp',
          workspaceRoot: '/workspace/pkg',
          restartCount: 0,
        },
      ],
      restartServer: async (kind) => ({ kind, name: kind, state: 'ready', restartCount: 0 }),
      getDiagnostics: async () => [],
      requestCompletion: async () => ({ isIncomplete: false, items: [] }),
      requestHover: async () => null,
      requestCodeActions: async () => [],
      extractRustRunnables: async () => [],
      listLspRegistry: async () => [goplsEntry],
    };

    await TestBed.configureTestingModule({
      imports: [LspStatusPopoverComponent],
      providers: [{ provide: LSP_BACKEND_API, useValue: fakeBackend }],
    }).compileComponents();

    const fixture = TestBed.createComponent(LspStatusPopoverComponent);
    const settingsEmitted: string[] = [];
    fixture.componentInstance.openSettingsRequested.subscribe((page) => settingsEmitted.push(page));
    fixture.componentRef.setInput('open', true);
    fixture.componentRef.setInput('restrictedMode', false);
    fixture.componentRef.setInput('activeFilePath', '/workspace/go-service/main.go');
    fixture.detectChanges();
    await fixture.componentInstance.lsp.refresh();
    await fixture.whenStable();
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    // Current File section must show live state + live version + workspaceRoot
    const liveBadge = el.querySelector('[data-testid="lsp-live-state-gopls"]');
    expect(liveBadge?.textContent?.trim()).toBe('Ready');
    const currentRow = el.querySelector('[data-lsp-registry-id="gopls"]');
    expect(currentRow?.textContent).toContain('v0.18.1-live');
    expect(currentRow?.textContent).toContain('/workspace/go-service');

    // Configured Servers section must dynamically show Go AND Custom servers beyond CORE_LSP_ROWS
    const configuredList = el.querySelector('[aria-label="Configured language servers"]');
    expect(configuredList?.textContent).toContain('gopls (Go Language Server)');
    expect(configuredList?.textContent).toContain('MyExt Custom LSP');

    // Settings button must emit 'languages-frameworks'
    const settingsBtn = Array.from(el.querySelectorAll('button')).find(
      (b) => b.textContent?.trim() === 'Settings',
    );
    expect(settingsBtn).toBeTruthy();
    settingsBtn?.click();
    expect(settingsEmitted).toEqual(['languages-frameworks']);
  });

  it('supports full Custom LSP form fields and requires alertdialog confirmation before approving .dc/lsp.json server', async () => {
    const savedSpecs: CustomLspServerSpec[][] = [];
    const approveSpy = vi.fn(async () => ({
      userServers: [],
      projectServers: [
        {
          spec: {
            id: 'proj-lsp',
            name: 'Project Custom LSP',
            command: '/workspace/bin/proj-lsp',
            args: ['--stdio', '--strict'],
            languages: ['myext'],
            fileExtensions: ['myext'],
            rootMarkers: ['myproj.toml'],
            initializationOptions: { lint: true },
            env: { MY_TOKEN: 'demo' },
            enabled: true,
          },
          specHash: 'f'.repeat(64),
          approved: true,
          blockedByRestrictedMode: false,
        },
      ],
      projectConfigPath: '/workspace/.dc/lsp.json',
      workspaceTrusted: true,
    }));

    const fakeBackend: LspBackendApi = {
      isDesktopLive: true,
      listServerStatuses: async () => [],
      restartServer: async (kind) => ({ kind, name: kind, state: 'ready', restartCount: 0 }),
      getDiagnostics: async () => [],
      requestCompletion: async () => ({ isIncomplete: false, items: [] }),
      requestHover: async () => null,
      requestCodeActions: async () => [],
      extractRustRunnables: async () => [],
      listLanguagePacks: async () => [],
      listLspRegistry: async () => [],
      loadCustomLspServers: async () => ({
        userServers: [],
        projectServers: [
          {
            spec: {
              id: 'proj-lsp',
              name: 'Project Custom LSP',
              command: '/workspace/bin/proj-lsp',
              args: ['--stdio', '--strict'],
              languages: ['myext'],
              fileExtensions: ['myext'],
              rootMarkers: ['myproj.toml'],
              initializationOptions: { lint: true },
              env: { MY_TOKEN: 'demo' },
              enabled: true,
            },
            specHash: 'f'.repeat(64),
            approved: false,
            blockedByRestrictedMode: false,
          },
        ],
        projectConfigPath: '/workspace/.dc/lsp.json',
        workspaceTrusted: true,
      }),
      saveUserCustomLspServers: async (servers) => {
        savedSpecs.push([...servers]);
        return servers;
      },
      approveProjectLspServer: approveSpy,
    };

    await TestBed.configureTestingModule({
      imports: [SettingsLanguagesPageComponent],
      providers: [{ provide: LSP_BACKEND_API, useValue: fakeBackend }],
    }).compileComponents();

    const fixture = TestBed.createComponent(SettingsLanguagesPageComponent);
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    const setVal = (testId: string, val: string) => {
      const input = el.querySelector<HTMLInputElement | HTMLTextAreaElement>(
        `[data-testid="${testId}"]`,
      );
      expect(input, `Missing input ${testId}`).toBeTruthy();
      if (input) {
        input.value = val;
        input.dispatchEvent(new Event('input'));
      }
    };

    // 1. Invalid JSON initializationOptions shows error and does NOT submit
    setVal('settings-custom-lsp-id', 'my-custom');
    setVal('settings-custom-lsp-cmd', '/usr/local/bin/my-lsp');
    setVal('settings-custom-lsp-args', '--stdio --verbose');
    setVal('settings-custom-lsp-langs', 'myext');
    setVal('settings-custom-lsp-exts', '.myext,foo');
    setVal('settings-custom-lsp-markers', 'myproj.toml, .git');
    setVal('settings-custom-lsp-init-opts', '{bad json');
    fixture.detectChanges();
    el.querySelector<HTMLButtonElement>('[data-testid="settings-custom-lsp-add"]')?.click();
    await fixture.whenStable();
    fixture.detectChanges();
    expect(savedSpecs.length).toBe(0);
    expect(el.querySelector('[data-testid="settings-custom-lsp-error"]')?.textContent).toContain(
      'Invalid initializationOptions JSON',
    );

    // 2. Valid full custom server spec submits args, fileExtensions, rootMarkers & initializationOptions
    setVal('settings-custom-lsp-init-opts', '{"staticcheck": true, "depth": 3}');
    fixture.detectChanges();
    el.querySelector<HTMLButtonElement>('[data-testid="settings-custom-lsp-add"]')?.click();
    await fixture.whenStable();
    fixture.detectChanges();
    expect(savedSpecs.length).toBe(1);
    expect(savedSpecs[0][0]).toMatchObject({
      id: 'my-custom',
      command: '/usr/local/bin/my-lsp',
      args: ['--stdio', '--verbose'],
      languages: ['myext'],
      fileExtensions: ['myext', 'foo'],
      rootMarkers: ['myproj.toml', '.git'],
      initializationOptions: { staticcheck: true, depth: 3 },
    });

    // 3. Clicking Approve on `.dc/lsp.json` server opens role="alertdialog" BEFORE invoking backend
    const approveBtn = el.querySelector<HTMLButtonElement>(
      '[data-testid="settings-project-lsp-approve-proj-lsp"]',
    );
    expect(approveBtn).toBeTruthy();
    approveBtn?.click();
    fixture.detectChanges();
    expect(approveSpy).not.toHaveBeenCalled();

    const confirmDialog = el.querySelector('[data-testid="settings-project-lsp-confirm"]');
    expect(confirmDialog?.getAttribute('role')).toBe('alertdialog');
    expect(confirmDialog?.textContent).toContain('/workspace/bin/proj-lsp');
    expect(confirmDialog?.textContent).toContain('--stdio --strict');
    expect(confirmDialog?.textContent).toContain('MY_TOKEN=demo');
    expect(confirmDialog?.textContent).toContain('f'.repeat(64));

    el.querySelector<HTMLButtonElement>(
      '[data-testid="settings-project-lsp-confirm-btn"]',
    )?.click();
    await fixture.whenStable();
    fixture.detectChanges();
    expect(approveSpy).toHaveBeenCalledWith('.', 'proj-lsp', 'f'.repeat(64), true, true);
  });
});
