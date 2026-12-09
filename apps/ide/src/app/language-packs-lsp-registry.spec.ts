import { TestBed } from '@angular/core/testing';
import {
  LSP_BACKEND_API,
  LspBackendApi,
  LspInstallProgress,
  LspInstallResult,
  LspRegistryServerStatus,
  LspStatusPopoverComponent,
} from '@dev-commander/ide-workbench/lsp';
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
});
