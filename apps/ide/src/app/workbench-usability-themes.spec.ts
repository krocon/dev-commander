import { TestBed } from '@angular/core/testing';
import {
  BrowserDockerBackendFake,
  DOCKER_BACKEND_API,
  DockerService,
  IdeSettingsDocument,
  SETTINGS_PERSISTENCE,
  SettingsDialogComponent,
  SettingsPersistenceAdapter,
  SettingsStoreService,
  createDefaultIdeSettings,
} from '@dev-commander/ide-workbench';
import {
  APPEARANCE_PERSISTENCE,
  AppearancePersistenceAdapter,
  AppearancePreferences,
  BUILTIN_THEMES,
  DEFAULT_APPEARANCE_PREFERENCES,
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
    localStorage.clear();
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
    expect(BUILTIN_THEMES.length).toBe(25);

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

    themeService.setIdeTheme('2026-dark-mid');
    TestBed.flushEffects();
    expect(document.documentElement.getAttribute('data-dc-theme')).toBe('2026-dark-mid');
    expect(document.documentElement.getAttribute('data-theme')).toBe('dark');
    expect(document.documentElement.getAttribute('data-ed-scheme')).toBe('2026-dark-mid');
    expect(document.documentElement.getAttribute('data-ed-scheme-mode')).toBe('dark');

    // Even after decoupling the editor scheme, unified toolbar selection switches both UI and editor.
    themeService.setEditorScheme('dracula');
    expect(themeService.linkEditorToIdeTheme()).toBe(false);
    themeService.setIdeTheme('2026-dark-mid', { linkEditor: true });
    TestBed.flushEffects();
    expect(themeService.linkEditorToIdeTheme()).toBe(true);
    expect(document.documentElement.getAttribute('data-dc-theme')).toBe('2026-dark-mid');
    expect(document.documentElement.getAttribute('data-ed-scheme')).toBe('2026-dark-mid');
  });

  it('renders a compact palette icon theme picker in the toolbar without showing the theme name text', async () => {
    const fixture = TestBed.createComponent(App);
    fixture.detectChanges();
    await fixture.whenStable();

    const host = fixture.nativeElement as HTMLElement;
    const picker = host.querySelector<HTMLElement>('.toolbar-theme-picker');
    const iconWrap = picker?.querySelector<HTMLElement>('.toolbar-theme-icon');
    const select = picker?.querySelector<HTMLSelectElement>('#quick-theme-select');

    expect(picker).toBeTruthy();
    expect(iconWrap?.querySelector('dc-icon')).toBeTruthy();
    expect(iconWrap?.textContent?.trim()).toBe('');
    expect(select).toBeTruthy();
    expect(select?.options.length).toBe(BUILTIN_THEMES.length);
    expect(select?.getAttribute('data-dc-tooltip')).toContain('Islands Light');

    if (select) {
      select.value = 'intellij-light';
      select.dispatchEvent(new Event('change'));
    }
    fixture.detectChanges();

    expect(document.documentElement.getAttribute('data-dc-theme')).toBe('intellij-light');
    expect(select?.getAttribute('data-dc-tooltip')).toContain('IntelliJ Light');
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

  it('groups the left stripe like WebStorm: tools docking below come last, right above More', async () => {
    const layout = TestBed.inject(LayoutService);
    layout.resetLayout();
    const fixture = TestBed.createComponent(App);
    fixture.detectChanges();
    await fixture.whenStable();
    const stripe = () => {
      fixture.detectChanges();
      const nav = (fixture.nativeElement as HTMLElement).querySelector(
        'nav[aria-label="Left Tool Windows"]',
      );
      return Array.from(nav?.children ?? [])
        .filter((el) => !el.classList.contains('stripe-bottom-group'))
        .map((el) =>
          el.getAttribute('role') === 'separator'
            ? '---'
            : (el.querySelector('.stripe-label')?.textContent?.trim() ?? ''),
        );
    };
    expect(stripe()).toEqual([
      'Project',
      'Commit',
      'Docker',
      'Tests',
      'Marks',
      '---',
      'Outline',
      'pnpm',
      'More',
    ]);

    // `Move to Bottom` / `Move to Top` moves the icon along with the panel.
    layout.setLeftToolPlacement('docker', 'bottom');
    layout.setLeftToolPlacement('structure', 'top');
    expect(stripe()).toEqual([
      'Project',
      'Commit',
      'Outline',
      'Tests',
      'Marks',
      '---',
      'pnpm',
      'Docker',
      'More',
    ]);

    // No line without tools on both sides of it.
    for (const id of ['npm', 'docker']) {
      layout.setLeftToolPlacement(id, 'top');
    }
    expect(stripe()).not.toContain('---');
    layout.resetLayout();
  });

  it('declutters left stripe to 6 pinned tools + More + Panel, hides duplicate editor status bar, and supports Open in Editor Tab', async () => {
    const layout = TestBed.inject(LayoutService);
    layout.resetLayout();
    expect(layout.pinnedLeftTools().length).toBe(7);
    expect(layout.pinnedLeftTools().slice(0, 2)).toEqual(['project', 'commit']);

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
    // 7 pinned left tools (incl. Commit) + More + 3 bottom shortcuts (Console, Problems, Git) + Panel toggle
    expect(leftButtons.length).toBe(12);

    const consoleBtn = fixture.nativeElement.querySelector(
      'nav[aria-label="Left Tool Windows"] button[aria-label="Terminal Console"]',
    ) as HTMLButtonElement | null;
    const problemsBtn = fixture.nativeElement.querySelector(
      'nav[aria-label="Left Tool Windows"] button[aria-label="Problems"]',
    ) as HTMLButtonElement | null;
    const gitBtn = fixture.nativeElement.querySelector(
      'nav[aria-label="Left Tool Windows"] button[aria-label="Git"]',
    ) as HTMLButtonElement | null;
    expect(consoleBtn).toBeTruthy();
    expect(problemsBtn).toBeTruthy();
    expect(gitBtn).toBeTruthy();

    consoleBtn?.click();
    fixture.detectChanges();
    expect(layout.bottomDock().open).toBe(true);
    expect(layout.bottomDock().activeToolId).toBe('terminal');

    problemsBtn?.click();
    fixture.detectChanges();
    expect(layout.bottomDock().activeToolId).toBe('problems');

    gitBtn?.click();
    fixture.detectChanges();
    expect(layout.bottomDock().activeToolId).toBe('git');

    const bottomTabsText = fixture.nativeElement.querySelector('.bottom-tabs')?.textContent ?? '';
    expect(bottomTabsText).not.toContain('GuiExpert Table');
    expect(bottomTabsText).toContain('Git');

    // Tool window stripes must never display horizontal or vertical scrollbars.
    const appStyles = (
      (App as unknown as { ɵcmp?: { styles?: string[] } }).ɵcmp?.styles ?? []
    ).join('\n');
    expect(appStyles).toMatch(/\.tool-stripe\s*\{[^}]*overflow-x:\s*hidden/);
    expect(appStyles).toMatch(/\.tool-stripe\s*\{[^}]*scrollbar-width:\s*none/);
    expect(appStyles).toMatch(/\.tool-stripe::-webkit-scrollbar\s*\{[^}]*display:\s*none/);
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

  it('persists UI and Editor theme preferences reliably without startup hydration race or split-brain', async () => {
    localStorage.clear();
    let savedAppearance: AppearancePreferences = {
      ...DEFAULT_APPEARANCE_PREFERENCES,
      ideThemeId: 'darcula',
      editorSchemeId: '2026-dark-mid',
      linkEditorToIdeTheme: false,
    };
    const defaultDoc = createDefaultIdeSettings();
    let savedSettings: IdeSettingsDocument = {
      ...defaultDoc,
      appearance: {
        ...defaultDoc.appearance,
        ideThemeId: 'darcula',
        editorSchemeId: '2026-dark-mid',
        linkEditorToIdeTheme: false,
      },
      colorSchemeOverrides: {
        ...defaultDoc.colorSchemeOverrides,
        baseSchemeId: '2026-dark-mid',
        activeSchemeName: '2026 Dark Mid (Default)',
      },
    };
    const appearanceSaveCalls: AppearancePreferences[] = [];
    const settingsSaveCalls: IdeSettingsDocument[] = [];

    const appearanceAdapter: AppearancePersistenceAdapter = {
      async load() {
        await new Promise((r) => setTimeout(r, 15));
        return { ...savedAppearance };
      },
      async save(prefs) {
        savedAppearance = { ...prefs };
        appearanceSaveCalls.push({ ...prefs });
      },
    };
    const settingsAdapter: SettingsPersistenceAdapter = {
      async load() {
        await new Promise((r) => setTimeout(r, 10));
        return structuredClone(savedSettings);
      },
      async save(doc) {
        savedSettings = structuredClone(doc);
        settingsSaveCalls.push(structuredClone(doc));
      },
    };

    TestBed.resetTestingModule();
    TestBed.configureTestingModule({
      providers: [
        { provide: APPEARANCE_PERSISTENCE, useValue: appearanceAdapter },
        { provide: SETTINGS_PERSISTENCE, useValue: settingsAdapter },
      ],
    });
    const theme = TestBed.inject(ThemeService);
    const store = TestBed.inject(SettingsStoreService);
    TestBed.flushEffects();

    // Must not overwrite saved preferences with defaults before hydration finishes.
    expect(appearanceSaveCalls.length).toBe(0);
    await store.hydrationComplete;
    TestBed.flushEffects();

    expect(theme.ideThemeId()).toBe('darcula');
    expect(theme.editorSchemeId()).toBe('2026-dark-mid');
    expect(theme.linkEditorToIdeTheme()).toBe(false);
    expect(appearanceSaveCalls.length).toBe(0);

    // Changing UI/Editor theme via toolbar must update BOTH appearance and ide_settings stores.
    theme.setIdeTheme('islands-dark', { linkEditor: true });
    TestBed.flushEffects();
    expect(appearanceSaveCalls.at(-1)?.ideThemeId).toBe('islands-dark');
    expect(settingsSaveCalls.at(-1)?.appearance.ideThemeId).toBe('islands-dark');
    expect(settingsSaveCalls.at(-1)?.appearance.editorSchemeId).toBe('islands-dark');
    expect(settingsSaveCalls.at(-1)?.appearance.linkEditorToIdeTheme).toBe(true);
    expect(settingsSaveCalls.at(-1)?.colorSchemeOverrides.baseSchemeId).toBe('islands-dark');

    // Settings dialog live preview must not persist uncommitted drafts on cancel.
    const savesBeforePreview = appearanceSaveCalls.length;
    const settingsSavesBeforePreview = settingsSaveCalls.length;
    store.beginEdit();
    store.patchAppearance({
      ideThemeId: 'intellij-light',
      editorSchemeId: 'dracula',
      linkEditorToIdeTheme: false,
    });
    TestBed.flushEffects();
    expect(theme.ideThemeId()).toBe('intellij-light');
    expect(theme.editorSchemeId()).toBe('dracula');
    expect(appearanceSaveCalls.length).toBe(savesBeforePreview);
    expect(settingsSaveCalls.length).toBe(settingsSavesBeforePreview);

    store.cancel();
    TestBed.flushEffects();
    expect(theme.ideThemeId()).toBe('islands-dark');
    expect(theme.editorSchemeId()).toBe('islands-dark');
    expect(appearanceSaveCalls.length).toBe(savesBeforePreview);
    expect(settingsSaveCalls.length).toBe(settingsSavesBeforePreview);

    // Committing decoupled UI + Editor themes persists cleanly across simulated restart.
    store.beginEdit();
    store.patchAppearance({
      ideThemeId: 'intellij-light',
      editorSchemeId: 'monokai-pro',
      linkEditorToIdeTheme: false,
    });
    store.commitAndClose();
    TestBed.flushEffects();

    expect(savedAppearance.ideThemeId).toBe('intellij-light');
    expect(savedAppearance.editorSchemeId).toBe('monokai-pro');
    expect(savedAppearance.linkEditorToIdeTheme).toBe(false);
    expect(savedSettings.appearance.ideThemeId).toBe('intellij-light');
    expect(savedSettings.appearance.editorSchemeId).toBe('monokai-pro');
    expect(savedSettings.appearance.linkEditorToIdeTheme).toBe(false);
    expect(savedSettings.colorSchemeOverrides.baseSchemeId).toBe('monokai-pro');

    // Simulated restart with fresh TestBed services
    TestBed.resetTestingModule();
    TestBed.configureTestingModule({
      providers: [
        { provide: APPEARANCE_PERSISTENCE, useValue: appearanceAdapter },
        { provide: SETTINGS_PERSISTENCE, useValue: settingsAdapter },
      ],
    });
    const restartedTheme = TestBed.inject(ThemeService);
    const restartedStore = TestBed.inject(SettingsStoreService);
    await restartedStore.hydrationComplete;
    expect(restartedTheme.ideThemeId()).toBe('intellij-light');
    expect(restartedTheme.editorSchemeId()).toBe('monokai-pro');
    expect(restartedTheme.linkEditorToIdeTheme()).toBe(false);
    expect(restartedStore.committed().appearance.ideThemeId).toBe('intellij-light');
    expect(restartedStore.committed().appearance.editorSchemeId).toBe('monokai-pro');
  });
});
