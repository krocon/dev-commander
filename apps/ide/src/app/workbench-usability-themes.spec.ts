import { TestBed } from '@angular/core/testing';
import {
  BrowserDockerBackendFake,
  DOCKER_BACKEND_API,
  DockerService,
  SettingsDialogComponent,
} from '@dev-commander/ide-workbench';
import {
  BUILTIN_THEMES,
  DataGridComponent,
  LayoutService,
  ThemeService,
  ToastHostComponent,
  ToastService,
} from '@dev-commander/ui-kit';
import { ColumnDef, TableFactory, px120 } from '@guiexpert/table';
import { vi } from 'vitest';
import { App } from './app';
import {
  TauriDockerBackend,
  TauriExtensionsBackend,
  TauriHttpClientBackend,
  TauriTestBackend,
} from './core/backend/tauri-domain-backends';

describe('Prompt 047: Workbench Usability, Islands Declutter, Themes & Honest UI', () => {
  beforeEach(() => {
    if (typeof globalThis.ResizeObserver === 'undefined') {
      class ResizeObserverStub {
        observe(): void {
          /* no-op */
        }
        unobserve(): void {
          /* no-op */
        }
        disconnect(): void {
          /* no-op */
        }
      }
      globalThis.ResizeObserver = ResizeObserverStub as unknown as typeof ResizeObserver;
    }
  });

  it('syncs data-theme attribute for GuiExpert Table across light and dark themes', () => {
    const themeService = TestBed.inject(ThemeService);
    expect(BUILTIN_THEMES.length).toBe(24);

    themeService.setIdeTheme('islands-dark');
    TestBed.flushEffects();
    expect(document.documentElement.getAttribute('data-dc-theme')).toBe('islands-dark');
    expect(document.documentElement.getAttribute('data-theme')).toBe('dark');
    expect(document.documentElement.getAttribute('data-ed-scheme-mode')).toBe('dark');

    themeService.setIdeTheme('high-contrast-light');
    TestBed.flushEffects();
    expect(document.documentElement.getAttribute('data-dc-theme')).toBe('high-contrast-light');
    expect(document.documentElement.getAttribute('data-theme')).toBe('light');
    expect(document.documentElement.getAttribute('data-ed-scheme')).toBe('high-contrast-light');
  });

  it('renders error toasts with role="alert" and cancels timers on dismiss', () => {
    vi.useFakeTimers();
    try {
      const fixture = TestBed.createComponent(ToastHostComponent);
      const toastService = TestBed.inject(ToastService);
      toastService.clear();

      const errId = toastService.show('Save failed', { severity: 'error', durationMs: 5000 });
      const infoId = toastService.show('Info note', { severity: 'info', durationMs: 5000 });
      fixture.detectChanges();

      const alerts = fixture.nativeElement.querySelectorAll('[role="alert"]');
      const statuses = fixture.nativeElement.querySelectorAll('[role="status"]');
      expect(alerts.length).toBe(1);
      expect(statuses.length).toBe(1);

      toastService.dismiss(errId);
      expect(toastService.toasts().map((t) => t.id)).toEqual([infoId]);
      vi.advanceTimersByTime(5000);
      expect(toastService.toasts().length).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it('exposes role="region" on DataGridComponent host', () => {
    const fixture = TestBed.createComponent(DataGridComponent);
    const model = TableFactory.createTableModel({
      rows: [{ name: 'dev-commander' }],
      columnDefs: [ColumnDef.create({ property: 'name', headerLabel: 'Name', width: px120 })],
    });
    fixture.componentRef.setInput('tableModel', model);
    fixture.componentRef.setInput('ariaLabel', 'Sample grid');
    fixture.detectChanges();

    const region = fixture.nativeElement.querySelector('.dc-grid-host[role="region"]');
    expect(region).toBeTruthy();
    expect(region?.getAttribute('aria-label')).toBe('Sample grid');
  });

  it('declutters left stripe to 6 pinned tools + More + Panel, hides duplicate editor status bar, and supports Open in Editor Tab', async () => {
    const layout = TestBed.inject(LayoutService);
    layout.resetLayout();
    expect(layout.pinnedLeftTools().length).toBe(6);

    layout.togglePinLeftTool('security');
    expect(layout.isLeftToolPinned('security')).toBe(true);
    layout.togglePinLeftTool('security');
    expect(layout.isLeftToolPinned('security')).toBe(false);

    const fixture = TestBed.createComponent(App);
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    const leftButtons = fixture.nativeElement.querySelectorAll(
      'nav[aria-label="Left Tool Windows"] .stripe-btn',
    );
    expect(leftButtons.length).toBe(8);

    const bottomTabsText = fixture.nativeElement.querySelector('.bottom-tabs')?.textContent ?? '';
    expect(bottomTabsText).not.toContain('GuiExpert Table');
    expect(bottomTabsText).toContain('Git');
    expect(bottomTabsText).toContain('Terminal');
    expect(fixture.nativeElement.querySelector('.bottom-header .status-note')).toBeNull();

    // Duplicate editor status bar is hidden inside the IDE workbench
    expect(fixture.nativeElement.querySelector('.se-status')).toBeNull();

    // Open in Editor Tab mode
    fixture.componentInstance.openPanelInEditorTab('arch');
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('.editor-panel-tab-shell')).toBeTruthy();
    fixture.componentInstance.closeEditorWorkspacePanel();
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('.editor-panel-tab-shell')).toBeNull();
  });

  it('eliminates silent fake 200 OK / demo fallbacks in Tauri adapters and fixes DockerService.usingBrowserFake', async () => {
    const emptyAuth = {
      kind: 'none' as const,
      bearerToken: '',
      username: '',
      password: '',
      apiKeyName: '',
      apiKeyValue: '',
      apiKeyIn: 'header' as const,
    };

    const http = new TauriHttpClientBackend();
    const badUrlRes = await http.executeRequest({
      id: 'req-1',
      name: 'bad',
      title: 'bad',
      method: 'GET',
      url: 'ftp://invalid.example',
      headers: [],
      queryParams: [],
      auth: emptyAuth,
      bodyMode: 'none',
      body: '',
      graphqlVariables: '',
      assertions: [],
      noRedirect: false,
      timeoutMs: null,
    });
    expect(badUrlRes.status).toBe(0);
    expect(badUrlRes.statusText).toBe('Invalid URL');

    const failNetRes = await http.executeRequest({
      id: 'req-2',
      name: 'offline',
      title: 'offline',
      method: 'GET',
      url: 'https://127.0.0.1:1/unreachable',
      headers: [],
      queryParams: [],
      auth: emptyAuth,
      bodyMode: 'none',
      body: '',
      graphqlVariables: '',
      assertions: [],
      noRedirect: false,
      timeoutMs: null,
    });
    expect(failNetRes.status).toBe(0);
    expect(failNetRes.statusText).toBe('Request Failed');
    expect(await http.listHistory()).toEqual([]);

    const testBackend = new TauriTestBackend();
    const discovered = await testBackend.discoverTests('/nonexistent-workspace');
    expect(discovered.totalTests).toBe(0);

    const extBackend = new TauriExtensionsBackend();
    expect(await extBackend.listExtensions('default')).toEqual([]);

    // Verify DockerService.usingBrowserFake reflects the actual injected backend
    TestBed.resetTestingModule();
    TestBed.configureTestingModule({
      providers: [{ provide: DOCKER_BACKEND_API, useValue: new BrowserDockerBackendFake() }],
    });
    const fakeDockerService = TestBed.inject(DockerService);
    expect(fakeDockerService.usingBrowserFake()).toBe(true);

    TestBed.resetTestingModule();
    TestBed.configureTestingModule({
      providers: [{ provide: DOCKER_BACKEND_API, useValue: new TauriDockerBackend() }],
    });
    const tauriDockerService = TestBed.inject(DockerService);
    expect(tauriDockerService.usingBrowserFake()).toBe(false);
  });

  it('syncs SettingsDialog Color Scheme preview label & dark-aware CSS vars and keeps Zoom at 100%', () => {
    const themeService = TestBed.inject(ThemeService);
    themeService.setIdeTheme('islands-dark');
    TestBed.flushEffects();

    const fixture = TestBed.createComponent(SettingsDialogComponent);
    fixture.componentRef.setInput('open', true);
    fixture.detectChanges();

    const cmp = fixture.componentInstance;
    expect(cmp.activePreviewSchemeLabel()).toBe('Islands Dark');
    const searchToken = cmp.getTokenStyle('general.searchResult');
    expect(searchToken.background).toContain('var(--dc-warning)');
    expect(searchToken.foreground).toBe('var(--ed-text)');

    const zoomSelect = fixture.nativeElement.querySelector('#dc-set-zoom') as HTMLSelectElement;
    expect(zoomSelect).toBeTruthy();
    expect(zoomSelect.value).toBe('100');
  });
});
