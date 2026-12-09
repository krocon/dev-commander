import { TestBed } from '@angular/core/testing';
import {
  DEBUG_BACKEND_API,
  HTTP_CLIENT_BACKEND_API,
  TEST_BACKEND_API,
} from '@dev-commander/ide-workbench/tokens';
import { ActionCatalogService, ToastService } from '@dev-commander/ui-kit';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from './app';
import { appConfig } from './app.config';
import { IdeBackendApi } from './core/backend/ide-backend.api';
import { LazyWorkbenchServices } from './workbench/services/lazy-workbench-services';
import { WorkspaceTrustPromptService } from './workbench/workspace-trust-prompt.service';

function enableDesktopGlobals(): void {
  const g = globalThis as unknown as {
    isTauri?: boolean;
    __TAURI_INTERNALS__?: {
      invoke: ReturnType<typeof vi.fn>;
      transformCallback: ReturnType<typeof vi.fn>;
      unregisterCallback: ReturnType<typeof vi.fn>;
      metadata: {
        currentWindow: { label: string };
        currentWebview: { label: string; windowLabel: string };
      };
    };
    __TAURI_EVENT_PLUGIN_INTERNALS__?: {
      unregisterListener: ReturnType<typeof vi.fn>;
    };
  };
  g.isTauri = true;
  g.__TAURI_INTERNALS__ = {
    invoke: vi.fn().mockResolvedValue(null),
    transformCallback: vi.fn(() => 1),
    unregisterCallback: vi.fn(),
    metadata: {
      currentWindow: { label: 'main' },
      currentWebview: { label: 'main', windowLabel: 'main' },
    },
  };
  g.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: vi.fn(),
  };
}

function clearDesktopGlobals(): void {
  const g = globalThis as unknown as {
    isTauri?: boolean;
    __TAURI_INTERNALS__?: unknown;
    __TAURI_EVENT_PLUGIN_INTERNALS__?: unknown;
  };
  delete g.isTauri;
  delete g.__TAURI_INTERNALS__;
  delete g.__TAURI_EVENT_PLUGIN_INTERNALS__;
}

describe('Prompt 024 Regression: Lazy Workbench Facades, DI Scope, Trust & Productivity Replay', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  afterEach(() => {
    TestBed.resetTestingModule();
    clearDesktopGlobals();
  });

  it('keeps trusted desktop workspace trusted on first lazy load of SecurityCenterService and never calls revokeWorkspaceTrust', async () => {
    enableDesktopGlobals();

    const workspaceRoot = '/tmp/dc-trusted-desktop-project';

    TestBed.configureTestingModule({
      imports: [App],
    });

    const backend = TestBed.inject(IdeBackendApi);
    const revokeSpy = vi.spyOn(backend, 'revokeWorkspaceTrust').mockResolvedValue();
    vi.spyOn(backend, 'trustWorkspaceFolder').mockResolvedValue();
    vi.spyOn(backend, 'checkWorkspaceTrusted').mockResolvedValue(true);
    vi.spyOn(backend, 'workspaceTrustPromptState').mockResolvedValue('trusted');
    vi.spyOn(backend, 'setUnsavedChangesState').mockResolvedValue();
    vi.spyOn(backend, 'watchWorkspaceFiles').mockResolvedValue();

    const fixture = TestBed.createComponent(App);
    const app = fixture.componentInstance;
    const lazy = TestBed.inject(LazyWorkbenchServices);

    // Open a real project in ProjectExplorerService so `activeProjectRoot()` is populated
    // and the live Trust-Sync effect in `registerWorkbenchEffects` tracks it.
    await app.wb.explorerService.openProject(workspaceRoot);
    lazy.securityService.syncTrustFromBackend(workspaceRoot, true);
    lazy.securityService.setCurrentWorkspace(workspaceRoot);
    fixture.detectChanges();
    await new Promise((resolve) => setTimeout(resolve, 25));
    fixture.detectChanges();

    expect(app.wb.activeProjectRoot()).toBe(workspaceRoot);
    expect(lazy.securityService.workspaceTrusted()).toBe(true);
    expect(lazy.securityService.restrictedMode()).toBe(false);

    // Lazily load SecurityCenterService for the very first time and flush effects.
    const svc = await lazy.loadSecurityCenter();
    fixture.detectChanges();
    await new Promise((resolve) => setTimeout(resolve, 25));
    fixture.detectChanges();

    expect(svc).toBeTruthy();
    expect(svc.workspaceTrusted()).toBe(true);
    expect(lazy.securityService.workspaceTrusted()).toBe(true);
    expect(lazy.securityService.restrictedMode()).toBe(false);
    expect(revokeSpy).not.toHaveBeenCalled();

    // Verify enterRestrictedMode / trustCurrentFolder delegate cleanly to SecurityCenterService.
    lazy.securityService.enterRestrictedMode();
    expect(svc.workspaceTrusted()).toBe(false);
    lazy.securityService.trustCurrentFolder();
    expect(svc.workspaceTrusted()).toBe(true);
  });

  it('shares a single root LazyWorkbenchServices instance across TestBed, IdeWorkbenchController, and WorkspaceTrustPromptService', () => {
    TestBed.configureTestingModule({
      imports: [App],
    });

    const fixture = TestBed.createComponent(App);
    const app = fixture.componentInstance;
    const rootLazy = TestBed.inject(LazyWorkbenchServices);
    const trustPrompt = TestBed.inject(WorkspaceTrustPromptService) as unknown as {
      lazyServices: LazyWorkbenchServices;
    };

    expect(app.wb.lazyServices).toBe(rootLazy);
    expect(trustPrompt.lazyServices).toBe(rootLazy);
  });

  it('buffers ProductivityService locations, open/changed files, TODOs, and local history snapshots before lazy-load and replays them deterministically', async () => {
    TestBed.configureTestingModule({});
    const lazy = TestBed.inject(LazyWorkbenchServices);

    // Record productivity signals BEFORE ProductivityService has ever been loaded.
    lazy.productivityService.setActiveFilePath('/proj/src/main.ts');
    lazy.productivityService.syncOpenFilePaths(['/proj/src/main.ts', '/proj/src/util.ts']);
    lazy.productivityService.syncChangedFilePaths(new Set(['/proj/src/main.ts']));
    lazy.productivityService.syncActiveFileTodos(
      '/proj/src/main.ts',
      'src/main.ts',
      '// TODO: lazy replay check\nexport const x = 1;\n',
    );
    lazy.productivityService.recordLocation({
      filePath: '/proj/src/main.ts',
      line: 12,
      column: 4,
    });
    lazy.productivityService.recordLocation({
      filePath: '/proj/src/util.ts',
      line: 33,
      column: 2,
    });
    lazy.productivityService.addLocalHistorySnapshot(
      '/proj/src/main.ts',
      'Pre-refactor save',
      'export const x = 0;\n',
      'export const x = 1;\n',
    );

    // Trigger first lazy load of ProductivityService.
    const svc = await lazy.loadProductivity();

    expect(svc.activeFilePath()).toBe('/proj/src/main.ts');
    expect(
      svc.recentLocations().some((l) => l.filePath === '/proj/src/main.ts' && l.line === 12),
    ).toBe(true);
    expect(
      svc.recentLocations().some((l) => l.filePath === '/proj/src/util.ts' && l.line === 33),
    ).toBe(true);
    expect(svc.todos().some((t) => t.text.includes('lazy replay check') && t.inChangedFile)).toBe(
      true,
    );
    expect(svc.timelineEntries().some((e) => e.title === 'Pre-refactor save')).toBe(true);
    expect(
      (svc as unknown as { todoOpenFilePaths: () => readonly string[] }).todoOpenFilePaths(),
    ).toEqual(['/proj/src/main.ts', '/proj/src/util.ts']);
  });

  it('exposes isBrowserFake === false synchronously on lazy desktop DEBUG, TEST, and HTTP_CLIENT backends', () => {
    enableDesktopGlobals();

    TestBed.configureTestingModule({
      providers: appConfig.providers,
    });

    const debugBackend = TestBed.inject(DEBUG_BACKEND_API);
    const testBackend = TestBed.inject(TEST_BACKEND_API);
    const httpBackend = TestBed.inject(HTTP_CLIENT_BACKEND_API);

    expect(debugBackend).not.toBeNull();
    expect(testBackend).not.toBeNull();
    expect(httpBackend).not.toBeNull();
    expect(debugBackend!.isBrowserFake).toBe(false);
    expect(testBackend!.isBrowserFake).toBe(false);
    expect(httpBackend!.isBrowserFake).toBe(false);
  });

  it('shows "Zen Mode enabled" on first cold view.zenMode toggle and "Zen Mode exited" on second toggle', async () => {
    TestBed.configureTestingModule({
      imports: [App],
    });

    const fixture = TestBed.createComponent(App);
    fixture.detectChanges();
    const catalog = TestBed.inject(ActionCatalogService);
    const toast = TestBed.inject(ToastService);
    const showSpy = vi.spyOn(toast, 'show');

    catalog.execute('view.zenMode');
    await new Promise((resolve) => setTimeout(resolve, 25));
    expect(showSpy).toHaveBeenLastCalledWith('Zen Mode enabled', { severity: 'info' });

    catalog.execute('view.zenMode');
    await new Promise((resolve) => setTimeout(resolve, 25));
    expect(showSpy).toHaveBeenLastCalledWith('Zen Mode exited', { severity: 'info' });
  });
});
