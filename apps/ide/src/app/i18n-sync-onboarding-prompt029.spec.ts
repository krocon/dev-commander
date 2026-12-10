import { Component, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { FileCompareComponent } from '@dev-commander/file-compare';
import { GitBrowserComponent } from '@dev-commander/git-browser';
import { OnboardingWizardComponent } from '@dev-commander/ide-workbench/onboarding';
import { ProjectExplorerComponent } from '@dev-commander/ide-workbench/project-explorer';
import { SettingsDialogComponent } from '@dev-commander/ide-workbench/settings';
import { SyncOnboardingService } from '@dev-commander/ide-workbench/sync-onboarding-service';
import {
  OnboardingImportPreviewDto,
  OnboardingStateDto,
  SETTINGS_PERSISTENCE,
  SYNC_ONBOARDING_BACKEND_API,
  SettingsPersistenceAdapter,
  SettingsSyncConfigDto,
  SyncConflictPayloadDto,
  SyncExportResultDto,
  SyncOnboardingBackendApi,
  SyncRunOutcomeDto,
} from '@dev-commander/ide-workbench/tokens';
import { ShellTabBarComponent } from '@dev-commander/shell-console';
import {
  APPEARANCE_PERSISTENCE,
  ActionCatalogService,
  AppearancePersistenceAdapter,
  DESKTOP_RUNTIME,
  I18N_BACKEND_BRIDGE,
  I18nService,
  MenuBarComponent,
  ThemeService,
  ToastService,
  formatGlobalBackendError,
  registerSyncLocaleCatalog,
} from '@dev-commander/ui-kit';
import { CommandPaletteComponent } from '@dev-commander/ui-kit/command-palette';
import { DE_CATALOG } from '@dev-commander/ui-kit/i18n-de';
import { EN_CATALOG } from '@dev-commander/ui-kit/i18n-en';
import { IdeWorkbenchController } from './workbench/ide-workbench.controller';

function createMockSyncOnboardingBackend(overrides?: {
  preview?: OnboardingImportPreviewDto;
  syncRun?: SyncRunOutcomeDto;
  exportResult?: SyncExportResultDto;
  state?: OnboardingStateDto;
}): SyncOnboardingBackendApi {
  const defaultState: OnboardingStateDto = overrides?.state ?? {
    osLocale: 'de',
    savedLocale: 'auto',
    effectiveLocale: 'de',
    onboardingCompleted: false,
    detectedEditors: [
      {
        editor: 'vsCode',
        displayName: 'VS Code',
        installed: true,
        configDir: '/tmp/fixture-vscode',
        detectedCategories: ['settings', 'keymap', 'snippets', 'mcp'],
      },
      {
        editor: 'cursor',
        displayName: 'Cursor',
        installed: true,
        configDir: '/tmp/fixture-cursor',
        detectedCategories: ['settings', 'rules', 'mcp'],
      },
      {
        editor: 'jetBrains',
        displayName: 'JetBrains (WebStorm / IntelliJ)',
        installed: false,
        configDir: null,
        detectedCategories: [],
      },
      {
        editor: 'zed',
        displayName: 'Zed',
        installed: false,
        configDir: null,
        detectedCategories: [],
      },
    ],
    localModels: [],
    detectedAcpAgents: [
      {
        id: 'claude-code',
        name: 'Claude Code',
        installed: true,
        command: '/usr/local/bin/claude',
      },
    ],
    providerStatuses: [
      {
        id: 'openai',
        kind: 'openAi',
        label: 'OpenAI',
        model: 'gpt-4o',
        baseUrl: 'https://api.openai.com/v1',
        apiKeyEnvVar: 'OPENAI_API_KEY',
        enabled: false,
        hasCredentials: false,
      },
    ],
  };

  const defaultPreview: OnboardingImportPreviewDto = overrides?.preview ?? {
    editor: 'vsCode',
    displayName: 'VS Code',
    found: true,
    sourceDir: '/tmp/fixture-vscode',
    recommendedKeymapProfile: 'vscode',
    mappedSettings: { fontSize: 14, tabSize: 2, insertSpaces: true },
    willImport: [
      {
        id: 'settings',
        category: 'settings',
        titleKey: 'onboarding.import.cat.settings',
        detail: 'fontSize=14, tabSize=2',
        itemCount: 2,
        selected: true,
      },
      {
        id: 'keymap',
        category: 'keymap',
        titleKey: 'onboarding.import.cat.keymap',
        detail: '12 keybindings',
        itemCount: 12,
        selected: true,
      },
      {
        id: 'mcp',
        category: 'mcp',
        titleKey: 'onboarding.import.cat.mcp',
        detail: '1 MCP server (secrets stripped)',
        itemCount: 1,
        selected: true,
      },
    ],
    willNotImport: [
      {
        category: 'extensions',
        reasonKey: 'onboarding.skip.jsExtensions',
        detail: 'ms-python.python, dbaeumer.vscode-eslint',
        itemCount: 2,
      },
      {
        category: 'secrets',
        reasonKey: 'onboarding.skip.secretsStripped',
        detail: 'OPENAI_API_KEY stripped from MCP env',
        itemCount: 1,
      },
    ],
    keybindingsCount: 12,
    snippetsCount: 3,
    mcpServers: [
      {
        id: 'filesystem',
        name: 'filesystem',
        command: 'npx',
        args: ['-y', '@mcp/fs'],
        strippedSecretEnvCount: 1,
      },
    ],
    rules: [
      {
        id: 'cursorrules',
        title: '.cursorrules',
        sourceFile: '.cursorrules',
        globs: ['**/*'],
        contentChars: 128,
      },
    ],
  };

  const defaultConfig: SettingsSyncConfigDto = {
    mode: 'folder',
    folderPath: '/tmp/dc-sync-folder',
    gitRepoUrl: null,
    gitBranch: 'main',
    deviceLabel: 'Workstation',
    lastSyncAtMs: 1765300000000,
    lastSyncHash: 'sha256-local',
  };

  const defaultSyncRun: SyncRunOutcomeDto = overrides?.syncRun ?? {
    status: 'conflict',
    messageKey: 'settingsSync.status.conflict',
    changedSections: ['appearance', 'keymap'],
    secretAudit: { strippedCount: 0, strippedPaths: [] },
    conflict: {
      localJson: '{\n  "locale": "de"\n}',
      remoteJson: '{\n  "locale": "en"\n}',
      baseJson: '{\n  "locale": "auto"\n}',
      changedSections: ['appearance', 'keymap'],
      remoteLabel: 'Folder Sync (/tmp/dc-sync-folder)',
    },
    config: defaultConfig,
  };

  return {
    getSyncConfig: vi.fn(async () => defaultConfig),
    saveSyncConfig: vi.fn(async (cfg) => ({ ...defaultConfig, ...cfg })),
    exportProfileJson: vi.fn(
      async () =>
        overrides?.exportResult ?? {
          json: JSON.stringify({ schemaVersion: 1, locale: 'de', settings: {} }, null, 2),
          contentHash: 'hash-clean',
          writtenPath: null,
          secretAudit: { strippedCount: 2, strippedPaths: ['aiProviders[0].apiKey', 'mcp.token'] },
          snippetCount: 3,
          extensionProfileCount: 1,
          aiProviderCount: 1,
        },
    ),
    exportProfileFile: vi.fn(async (filePath) => ({
      json: '{}',
      contentHash: 'hash-file',
      writtenPath: filePath,
      secretAudit: { strippedCount: 0, strippedPaths: [] },
      snippetCount: 0,
      extensionProfileCount: 0,
      aiProviderCount: 0,
    })),
    previewImportJson: vi.fn(async () => ({
      schemaVersion: 1,
      deviceLabel: 'Laptop',
      locale: 'de',
      changedSections: ['appearance', 'keymap'],
      snippetCount: 3,
      aiProviderCount: 1,
      keymapOverrideCount: 4,
      secretAudit: { strippedCount: 0, strippedPaths: [] },
    })),
    importProfileJson: vi.fn(async () => ({
      appliedSections: ['appearance', 'keymap'],
      snippetCount: 3,
      aiProviderCount: 1,
      secretAudit: { strippedCount: 0, strippedPaths: [] },
      effectiveLocale: 'de',
    })),
    importProfileFile: vi.fn(async () => ({
      appliedSections: ['appearance'],
      snippetCount: 1,
      aiProviderCount: 0,
      secretAudit: { strippedCount: 0, strippedPaths: [] },
      effectiveLocale: 'de',
    })),
    runSync: vi.fn(async () => defaultSyncRun),
    resolveConflict: vi.fn(async () => ({
      status: 'pushed' as const,
      messageKey: 'settingsSync.status.pushed',
      changedSections: ['appearance'],
      secretAudit: { strippedCount: 0, strippedPaths: [] },
      conflict: null,
      config: defaultConfig,
    })),
    getOnboardingState: vi.fn(async () => defaultState),
    previewEditorImport: vi.fn(async () => defaultPreview),
    applyEditorImport: vi.fn(async () => ({
      editor: 'vsCode' as const,
      appliedCategories: ['settings', 'keymap', 'mcp'],
      settingsApplied: 2,
      keybindingsImported: 12,
      snippetsImported: 3,
      mcpServersImported: 1,
      rulesImported: 0,
      secretsStripped: 1,
      skippedItemsCount: defaultPreview.willNotImport.length,
    })),
    saveProviderKey: vi.fn(async () => []),
    completeOnboarding: vi.fn(async () => 'de'),
  };
}

@Component({
  selector: 'dc-i18n-live-panels-host',
  imports: [
    MenuBarComponent,
    CommandPaletteComponent,
    ProjectExplorerComponent,
    FileCompareComponent,
    GitBrowserComponent,
    ShellTabBarComponent,
  ],
  template: `
    <dc-menu-bar />
    <dc-command-palette [open]="paletteOpen()" />
    <dc-project-explorer />
    <dc-file-compare />
    <dc-git-browser />
    <dc-shell-tab-bar [tabs]="[]" [shellProfiles]="[]" [aiAgentProfiles]="[]" />
  `,
})
class LiveI18nPanelsHostComponent {
  readonly paletteOpen = signal(true);
}

describe('Prompt 029: Runtime i18n (EN/DE), ICU Plurals, Bilingual Search, Settings Sync & Onboarding', () => {
  const clearTestStorage = () => {
    try {
      globalThis.localStorage?.removeItem('dev-commander.locale.v1');
      globalThis.localStorage?.removeItem('dev-commander.appearance.v2');
      globalThis.localStorage?.removeItem('dev-commander.ide-settings.v1');
    } catch {
      // ignore
    }
  };

  beforeEach(() => {
    registerSyncLocaleCatalog('en', EN_CATALOG);
    registerSyncLocaleCatalog('de', DE_CATALOG);
    clearTestStorage();
  });

  afterEach(() => {
    clearTestStorage();
    document.documentElement.setAttribute('lang', 'en');
    vi.restoreAllMocks();
  });

  it('switches EN <-> DE live with ICU plurals, parameter interpolation, Intl formatting, and Rust DcError localization', async () => {
    const setNativeMenuLocale = vi.fn(async (locale: 'en' | 'de') => locale);
    TestBed.configureTestingModule({
      providers: [
        {
          provide: I18N_BACKEND_BRIDGE,
          useValue: {
            detectOsLocale: async () => 'de-DE',
            setNativeMenuLocale,
          },
        },
      ],
    });

    const i18n = TestBed.inject(I18nService);
    await i18n.init('en');
    expect(i18n.activeLocale()).toBe('en');
    expect(document.documentElement.getAttribute('lang')).toBe('en');

    // ICU Plurals in EN
    expect(i18n.t('settings.matchingPages', { count: 0 })).toBe('No matching pages');
    expect(i18n.t('settings.matchingPages', { count: 1 })).toBe('Matching page: 1');
    expect(i18n.t('settings.matchingPages', { count: 4 })).toBe('Matching pages: 4');
    expect(i18n.t('settingsSync.secretAudit', { count: 0 })).toContain('0 secrets');
    expect(i18n.t('panel.git.changes', { count: 1 })).toBe('1 change');

    // Intl formatting in EN
    expect(i18n.formatNumber(1234.5)).toBe('1,234.5');
    expect(i18n.formatFileSize(1536 * 1024)).toContain('1.5');
    expect(i18n.formatDate(new Date('2026-12-10T10:00:00Z')).length).toBeGreaterThan(4);

    // Live switch to DE without restart
    await i18n.setLocale('de');
    expect(i18n.activeLocale()).toBe('de');
    expect(document.documentElement.getAttribute('lang')).toBe('de');
    expect(setNativeMenuLocale).toHaveBeenCalledWith('de');

    // ICU Plurals in DE with genuine German Umlauts
    expect(i18n.t('settings.matchingPages', { count: 0 })).toBe('Keine passenden Seiten');
    expect(i18n.t('settings.matchingPages', { count: 1 })).toBe('Passende Seite: 1');
    expect(i18n.t('settings.matchingPages', { count: 3 })).toBe('Passende Seiten: 3');
    expect(i18n.t('panel.git.changes', { count: 2 })).toBe('2 Änderungen');
    expect(i18n.t('settingsSync.secretAudit', { count: 2 })).toContain('2 geheime Felder');

    // Intl formatting in DE
    expect(i18n.formatNumber(1234.5)).toBe('1.234,5');
    expect(i18n.formatFileSize(1536 * 1024)).toContain('1,5');

    // Structured Rust DcError localization (messageKey + params + code fallback)
    const restrictedMsg = i18n.formatBackendError({
      code: 'permissionDenied',
      message: 'Restricted mode',
      messageKey: 'errors.restrictedMode',
      params: { path: '/tmp/untrusted' },
    });
    expect(restrictedMsg).toContain('eingeschränkten Modus');
    expect(restrictedMsg).toContain('/tmp/untrusted');

    const secretErr = i18n.formatBackendError(
      JSON.stringify({
        code: 'validationFailed',
        message: 'secrets found',
        messageKey: 'errors.syncSecretDetected',
        params: {},
      }),
    );
    expect(secretErr).toContain('Geheimnis');
    expect(secretErr).toContain('Geräts');

    const codeFallback = i18n.formatBackendError({
      code: 'notFound',
      message: '/tmp/missing.json',
    });
    expect(codeFallback).toContain('Nicht gefunden');
    expect(codeFallback).toContain('/tmp/missing.json');
  });

  it('live-updates menus, Command Palette (bilingual DE + EN search), and open panels on EN <-> DE toggle', async () => {
    TestBed.configureTestingModule({});
    const i18n = TestBed.inject(I18nService);
    const catalog = TestBed.inject(ActionCatalogService);
    catalog.registerHandler('file.settings', () => undefined);
    catalog.registerHandler('file.saveAll', () => undefined);
    catalog.registerHandler('file.settingsSync', () => undefined);

    await i18n.init('en');

    const fixture = TestBed.createComponent(LiveI18nPanelsHostComponent);
    fixture.detectChanges();

    const host = fixture.nativeElement as HTMLElement;
    expect(host.querySelector('dc-menu-bar')?.textContent).toContain('File');
    expect(host.querySelector('dc-file-compare')?.textContent).toContain('Side-by-Side');

    // Switch live to German!
    await i18n.setLocale('de');
    fixture.detectChanges();

    // Menus updated live with genuine German labels
    const menuText = host.querySelector('dc-menu-bar')?.textContent ?? '';
    expect(menuText).toContain('Datei');
    expect(menuText).toContain('Bearbeiten');
    expect(menuText).toContain('Ansicht');
    expect(menuText).toContain('Hilfe');

    // Open panels updated live
    expect(host.querySelector('dc-file-compare')?.textContent).toContain('Nebeneinander');
    expect(host.querySelector('dc-file-compare')?.textContent).toContain('Vereinheitlicht');
    expect(host.querySelector('dc-shell-tab-bar [aria-label="Neuer Terminal-Tab"]')).not.toBeNull();

    // Command Palette bilingual search while UI is in German:
    const input = host.querySelector<HTMLInputElement>('.dc-palette-input');
    expect(input).not.toBeNull();

    // 1. German query finds Settings / Einstellungen
    input!.value = 'Einstellungen synchronisieren';
    input!.dispatchEvent(new Event('input'));
    fixture.detectChanges();
    expect(host.querySelector('.dc-palette-list')?.textContent).toContain(
      'Einstellungen synchronisieren',
    );

    // 2. English query ALSO finds the localized German entry!
    input!.value = 'Settings Sync';
    input!.dispatchEvent(new Event('input'));
    fixture.detectChanges();
    expect(host.querySelector('.dc-palette-list')?.textContent).toContain(
      'Einstellungen synchronisieren',
    );

    // 3. English "Save All" matches German "Alle speichern"
    input!.value = 'Save All';
    input!.dispatchEvent(new Event('input'));
    fixture.detectChanges();
    expect(host.querySelector('.dc-palette-list')?.textContent).toContain('Alle speichern');
  });

  it('supports bilingual DE + EN search in SettingsDialog and renders Settings Sync conflict + secret-free export', async () => {
    const mockBackend = createMockSyncOnboardingBackend();
    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: true },
        { provide: SYNC_ONBOARDING_BACKEND_API, useValue: mockBackend },
      ],
    });

    const i18n = TestBed.inject(I18nService);
    await i18n.init('de');

    const fixture = TestBed.createComponent(SettingsDialogComponent);
    fixture.componentRef.setInput('open', true);
    fixture.componentRef.setInput('workspaceRoot', '/tmp/ws');
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    const host = fixture.nativeElement as HTMLElement;
    const searchInput = host.querySelector<HTMLInputElement>('#dc-settings-search-input');
    expect(searchInput).not.toBeNull();

    // Search in German ("Tastenkürzel")
    searchInput!.value = 'Tastenkürzel';
    searchInput!.dispatchEvent(new Event('input'));
    fixture.detectChanges();
    expect(host.querySelector('[role="tree"]')?.textContent).toContain('Tastenkürzel');

    // Search in English ("Keymap") while UI is in German!
    searchInput!.value = 'Keymap';
    searchInput!.dispatchEvent(new Event('input'));
    fixture.detectChanges();
    expect(host.querySelector('[role="tree"]')?.textContent).toContain('Tastenkürzel');

    // Search in English ("Settings Sync") while UI is in German!
    searchInput!.value = 'Settings Sync';
    searchInput!.dispatchEvent(new Event('input'));
    fixture.detectChanges();
    expect(host.querySelector('[role="tree"]')?.textContent).toContain(
      'Einstellungen synchronisieren',
    );

    // Navigate directly to Settings Sync page and trigger Sync Now (returns conflict) + Export JSON
    fixture.componentRef.setInput('initialPage', 'settings-sync');
    fixture.componentInstance.navigateTo('settings-sync');
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    const conflictSpy = vi.fn();
    fixture.componentInstance.openSyncConflictDiffRequested.subscribe(conflictSpy);

    const syncNowBtn = host.querySelector<HTMLButtonElement>('[data-testid="dc-sync-now-btn"]');
    expect(syncNowBtn).not.toBeNull();
    expect(syncNowBtn!.disabled).toBe(false);
    syncNowBtn!.click();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    const conflictCard = host.querySelector('[data-testid="dc-sync-conflict-card"]');
    expect(conflictCard).not.toBeNull();
    expect(conflictCard?.textContent).toContain('Konflikt');

    const openDiffBtn = host.querySelector<HTMLButtonElement>(
      '[data-testid="dc-sync-open-diff-btn"]',
    );
    expect(openDiffBtn).not.toBeNull();
    openDiffBtn!.click();
    expect(conflictSpy).toHaveBeenCalledTimes(1);
    const emittedConflict = conflictSpy.mock.calls[0]?.[0] as SyncConflictPayloadDto;
    expect(emittedConflict.localJson).toContain('"de"');
    expect(emittedConflict.remoteJson).toContain('"en"');

    // Export JSON shows strict secret-stripping audit
    const exportBtn = host.querySelector<HTMLButtonElement>(
      '[data-testid="dc-sync-export-json-btn"]',
    );
    exportBtn!.click();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();
    expect(host.querySelector('[data-testid="dc-sync-secret-audit"]')?.textContent).toContain(
      '2 geheime Felder',
    );
  });

  it('runs the native <dialog> OnboardingWizard with live language preview, honest willImport vs willNotImport preview, keymap, and AI setup', async () => {
    const mockBackend = createMockSyncOnboardingBackend();
    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: true },
        { provide: SYNC_ONBOARDING_BACKEND_API, useValue: mockBackend },
      ],
    });

    const i18n = TestBed.inject(I18nService);
    await i18n.init('en');

    // Ensure jsdom/happy-dom supports dialog.showModal / close gracefully
    const origShowModal = HTMLDialogElement.prototype.showModal;
    const origClose = HTMLDialogElement.prototype.close;
    HTMLDialogElement.prototype.showModal = function showModalMock(this: HTMLDialogElement) {
      this.setAttribute('open', '');
    };
    HTMLDialogElement.prototype.close = function closeMock(this: HTMLDialogElement) {
      this.removeAttribute('open');
    };

    try {
      const fixture = TestBed.createComponent(OnboardingWizardComponent);
      const completedSpy = vi.fn();
      fixture.componentInstance.completed.subscribe(completedSpy);
      fixture.componentRef.setInput('open', true);
      fixture.componentRef.setInput('workspaceRoot', '/tmp/ws');
      fixture.detectChanges();
      await fixture.whenStable();
      fixture.detectChanges();

      const host = fixture.nativeElement as HTMLElement;
      const dialog = host.querySelector<HTMLDialogElement>(
        'dialog[data-testid="dc-onboarding-dialog"]',
      );
      expect(dialog).not.toBeNull();

      // Step 1: Switch live to German and verify immediate live preview in the dialog!
      const deRadio = host.querySelector<HTMLInputElement>('[data-testid="dc-ob-lang-de"]');
      expect(deRadio).not.toBeNull();
      deRadio!.click();
      deRadio!.dispatchEvent(new Event('change'));
      await fixture.whenStable();
      fixture.detectChanges();

      expect(i18n.activeLocale()).toBe('de');
      expect(dialog!.textContent).toContain('Willkommen bei Dev Commander');

      // Step 2: Honest editor import preview (VS Code)
      const nextBtn = () =>
        host.querySelector<HTMLButtonElement>('[data-testid="dc-ob-next-btn"]')!;
      nextBtn().click();
      await fixture.whenStable();
      fixture.detectChanges();

      const vsCodeCard = host.querySelector<HTMLButtonElement>(
        '[data-testid="dc-ob-editor-vsCode"]',
      );
      expect(vsCodeCard).not.toBeNull();
      vsCodeCard!.click();
      fixture.detectChanges();

      const previewBtn = host.querySelector<HTMLButtonElement>('[data-testid="dc-ob-preview-btn"]');
      expect(previewBtn).not.toBeNull();
      previewBtn!.click();
      await fixture.whenStable();
      fixture.detectChanges();

      // Verify BOTH honest preview lists: what WILL be imported AND what WILL NOT be imported!
      const previewEl = host.querySelector('[data-testid="dc-ob-import-preview"]');
      expect(previewEl).not.toBeNull();
      expect(previewEl?.textContent).toContain('Wird übernommen');
      expect(previewEl?.textContent).toContain('Wird NICHT übernommen');
      expect(previewEl?.textContent).toContain('ms-python.python');
      expect(previewEl?.textContent).toContain('OPENAI_API_KEY');

      // Step 3: Keymap Preset (WebStorm / IntelliJ, VS Code, Dev Commander Standard)
      // Verify single-active radio selection across all 4 cards (regression #10)
      nextBtn().click();
      fixture.detectChanges();
      expect(dialog!.textContent).toContain('WebStorm / IntelliJ');
      expect(dialog!.textContent).toContain('VS-Code');
      expect(dialog!.textContent).toContain('Dev Commander Standard');

      const assertSingleActiveKeymap = (testId: string) => {
        const radio = host.querySelector<HTMLInputElement>(`[data-testid="${testId}"]`);
        expect(radio).not.toBeNull();
        radio!.click();
        radio!.dispatchEvent(new Event('change'));
        fixture.detectChanges();
        const checkedRadios = Array.from(
          host.querySelectorAll<HTMLInputElement>('input[type="radio"][name="ob-keymap"]'),
        ).filter((r) => r.checked);
        const selectedCards = host.querySelectorAll('.dc-ob-card.selected');
        expect(checkedRadios.length).toBe(1);
        expect(selectedCards.length).toBe(1);
        expect(checkedRadios[0].getAttribute('data-testid')).toBe(testId);
      };
      assertSingleActiveKeymap('dc-ob-keymap-dc-standard');
      assertSingleActiveKeymap('dc-ob-keymap-webstorm-mac');
      assertSingleActiveKeymap('dc-ob-keymap-vscode');
      assertSingleActiveKeymap('dc-ob-keymap-dc-standard');

      // Step 4: AI Setup (honest empty local models + detected ACP agent + OS keychain notice)
      nextBtn().click();
      fixture.detectChanges();
      expect(dialog!.textContent).toContain('Ollama');
      expect(dialog!.textContent).toContain('Claude Code');
      expect(dialog!.textContent).toContain('Schlüsselbund');

      // Step 5: Summary & Finish
      nextBtn().click();
      fixture.detectChanges();
      const finishBtn = host.querySelector<HTMLButtonElement>('[data-testid="dc-ob-finish-btn"]');
      expect(finishBtn).not.toBeNull();
      finishBtn!.click();
      await fixture.whenStable();
      fixture.detectChanges();

      expect(mockBackend.completeOnboarding).toHaveBeenCalled();
      expect(completedSpy).toHaveBeenCalledTimes(1);

      // Verify SyncOnboardingService holds clean state without throwing
      const svc = TestBed.inject(SyncOnboardingService);
      expect(svc.onboardingState()).not.toBeNull();
    } finally {
      HTMLDialogElement.prototype.showModal = origShowModal;
      HTMLDialogElement.prototype.close = origClose;
    }
  });

  it('sends real 3-way mergeOutputText on UseMerged (not compareLeftContent) and live-reloads running UI services (regression #4)', async () => {
    let persistedLocale: 'en' | 'de' = 'en';
    let persistedTheme = 'islands-light';
    const appearancePersistence: AppearancePersistenceAdapter = {
      load: vi.fn(async () => ({ ideThemeId: persistedTheme, locale: persistedLocale })),
      save: vi.fn(async () => undefined),
    };
    const settingsPersistence: SettingsPersistenceAdapter = {
      load: vi.fn(
        async () =>
          ({
            appearance: {
              ideThemeId: persistedTheme,
              editorSchemeId: persistedTheme,
              locale: persistedLocale,
            },
          }) as never,
      ),
      save: vi.fn(async () => undefined),
    };
    const mockBackend = createMockSyncOnboardingBackend();
    (mockBackend.resolveConflict as ReturnType<typeof vi.fn>).mockImplementation(
      async (resolution, mergedJson) => {
        // Simulate Rust backend applying merged JSON to disk
        if (resolution === 'useMerged' && mergedJson) {
          const parsed = JSON.parse(mergedJson) as { locale?: 'en' | 'de'; theme?: string };
          if (parsed.locale) persistedLocale = parsed.locale;
          if (parsed.theme) persistedTheme = parsed.theme;
        }
        return {
          status: 'merged',
          messageKey: 'settingsSync.status.resolvedMerged',
          changedSections: ['appearance'],
          secretAudit: { strippedCount: 0, strippedPaths: [] },
          conflict: null,
          config: { mode: 'folder', folderPath: '/tmp/sync', gitBranch: 'main' },
        };
      },
    );

    TestBed.configureTestingModule({
      providers: [
        IdeWorkbenchController,
        { provide: DESKTOP_RUNTIME, useValue: true },
        { provide: SYNC_ONBOARDING_BACKEND_API, useValue: mockBackend },
        { provide: APPEARANCE_PERSISTENCE, useValue: appearancePersistence },
        { provide: SETTINGS_PERSISTENCE, useValue: settingsPersistence },
      ],
    });

    const i18n = TestBed.inject(I18nService);
    const themeService = TestBed.inject(ThemeService);
    const wb = TestBed.inject(IdeWorkbenchController);
    await i18n.init('en');

    const localJson = JSON.stringify({ version: 2, locale: 'en', theme: 'islands-light' }, null, 2);
    const remoteJson = JSON.stringify({ version: 2, locale: 'de', theme: 'islands-dark' }, null, 2);
    const baseJson = JSON.stringify({ version: 2, locale: 'en', theme: 'islands-light' }, null, 2);

    wb.openSyncConflictInDiff({
      localJson,
      remoteJson,
      baseJson,
      changedSections: ['appearance'],
      remoteLabel: 'Remote Profile',
    });

    // Mount FileCompareComponent in merge mode and capture live mergeOutputChange emissions
    const compareFixture = TestBed.createComponent(FileCompareComponent);
    compareFixture.componentRef.setInput('mode', 'merge');
    compareFixture.componentRef.setInput('baseContent', baseJson);
    compareFixture.componentRef.setInput('mergeLeftContent', localJson);
    compareFixture.componentRef.setInput('mergeRightContent', remoteJson);
    compareFixture.componentInstance.mergeOutputChange.subscribe((text) =>
      wb.compareMergedContent.set(text),
    );
    compareFixture.detectChanges();
    await compareFixture.whenStable();

    // Wait for initial async 3-way merge computation before simulating user edit
    await new Promise((r) => setTimeout(r, 0));
    compareFixture.detectChanges();

    // User produces a genuine merged JSON distinct from BOTH compareLeftContent and remoteJson
    const customMerged = JSON.stringify({ version: 2, locale: 'de', theme: 'one-dark' }, null, 2);
    compareFixture.componentInstance.mergeOutputText.set(customMerged);
    compareFixture.detectChanges();
    await compareFixture.whenStable();

    expect(wb.compareMergedContent()).toBe(customMerged);
    expect(wb.compareMergedContent()).not.toBe(wb.compareLeftContent());

    await wb.resolveSyncConflictFromDiff('useMerged');

    expect(mockBackend.resolveConflict).toHaveBeenCalledWith(
      'useMerged',
      customMerged,
      expect.anything(),
    );
    // Running UI services reloaded live from disk without restart!
    expect(themeService.ideThemeId()).toBe('one-dark');
    expect(i18n.activeLocale()).toBe('de');
    expect(document.documentElement.getAttribute('lang')).toBe('de');
  });

  it('routes Settings language selection through Draft/Live-Preview/Cancel/Apply and previews JSON import before applying (regressions #9, #12, #13)', async () => {
    const mockBackend = createMockSyncOnboardingBackend();
    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: true },
        { provide: SYNC_ONBOARDING_BACKEND_API, useValue: mockBackend },
      ],
    });

    const i18n = TestBed.inject(I18nService);
    const toast = TestBed.inject(ToastService);
    await i18n.init('en');
    expect(i18n.activeLocale()).toBe('en');

    // Open Settings Dialog on Appearance page
    const fixture = TestBed.createComponent(SettingsDialogComponent);
    fixture.componentRef.setInput('open', true);
    fixture.componentRef.setInput('initialPage', 'appearance');
    fixture.componentRef.setInput('workspaceRoot', '/tmp/ws');
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    const host = fixture.nativeElement as HTMLElement;
    const langSelect = host.querySelector<HTMLSelectElement>(
      '[data-testid="dc-settings-language-select"]',
    );
    expect(langSelect).not.toBeNull();

    // Selecting 'de' live-previews German while dialog is open
    langSelect!.value = 'de';
    langSelect!.dispatchEvent(new Event('change'));
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();
    expect(i18n.activeLocale()).toBe('de');
    expect(document.documentElement.getAttribute('lang')).toBe('de');

    // Global error formatter & ToastService auto-localize structured DcError in active German locale (#9)
    const globalFormatted = formatGlobalBackendError({
      code: 'permissionDenied',
      message: 'Restricted mode',
      messageKey: 'errors.restrictedMode',
      params: { path: '/tmp/untrusted' },
    });
    expect(globalFormatted).toContain('eingeschränkten Modus');
    toast.show('Sync', {
      detail: JSON.stringify({
        code: 'invalidInput',
        messageKey: 'errors.syncSecretDetected',
        params: {},
      }),
      severity: 'error',
    });
    expect(toast.toasts().at(-1)?.detail).toContain('Geheimnis');

    // Clicking Cancel reverts language preview cleanly back to 'en' (#13)
    fixture.componentInstance.onCancel();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();
    expect(i18n.activeLocale()).toBe('en');
    expect(document.documentElement.getAttribute('lang')).toBe('en');

    // Re-open, select 'de', and click Apply -> commits 'de' cleanly!
    fixture.componentRef.setInput('open', false);
    fixture.detectChanges();
    fixture.componentRef.setInput('open', true);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();
    const langSelectAgain = host.querySelector<HTMLSelectElement>(
      '[data-testid="dc-settings-language-select"]',
    )!;
    langSelectAgain.value = 'de';
    langSelectAgain.dispatchEvent(new Event('change'));
    await new Promise((r) => setTimeout(r, 0));
    fixture.componentInstance.onApply();
    await new Promise((r) => setTimeout(r, 0));
    fixture.componentInstance.onCancel();
    await new Promise((r) => setTimeout(r, 0));
    expect(i18n.activeLocale()).toBe('de');
    expect(document.documentElement.getAttribute('lang')).toBe('de');

    // Settings Sync JSON import shows preview card BEFORE applying (#12)
    fixture.componentRef.setInput('open', false);
    fixture.detectChanges();
    fixture.componentRef.setInput('initialPage', 'settings-sync');
    fixture.componentRef.setInput('open', true);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    const profileAppliedSpy = vi.fn();
    fixture.componentInstance.syncProfileApplied.subscribe(profileAppliedSpy);

    const textarea = host.querySelector<HTMLTextAreaElement>(
      '[data-testid="dc-sync-profile-textarea"]',
    );
    expect(textarea).not.toBeNull();
    textarea!.value = JSON.stringify({ version: 2, locale: 'de' });
    textarea!.dispatchEvent(new Event('input'));
    fixture.detectChanges();

    const importBtn = host.querySelector<HTMLButtonElement>(
      '[data-testid="dc-sync-import-json-btn"]',
    )!;
    // First click previews without overwriting settings
    importBtn.click();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();
    expect(mockBackend.previewImportJson).toHaveBeenCalledTimes(1);
    expect(mockBackend.importProfileJson).not.toHaveBeenCalled();
    expect(host.querySelector('[data-testid="dc-sync-import-preview-card"]')).not.toBeNull();

    // Second click confirms and applies profile + emits syncProfileApplied for live reload
    importBtn.click();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();
    expect(mockBackend.importProfileJson).toHaveBeenCalledTimes(1);
    expect(profileAppliedSpy).toHaveBeenCalledTimes(1);

    // [Niedrig-5] If SettingsDialog opened in 'en' and a live Settings Sync import switches locale
    // to 'de', clicking Cancel afterwards must NOT revert the newly imported 'de' locale back to 'en'!
    await i18n.setLocale('en');
    fixture.componentRef.setInput('open', false);
    fixture.detectChanges();
    fixture.componentRef.setInput('initialPage', 'settings-sync');
    fixture.componentRef.setInput('open', true);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    // Simulate parent live-reloading 'de' after syncProfileApplied and syncing the dialog baseline
    await i18n.hydratePreference('de');
    fixture.componentInstance.syncCommittedLocaleBaseline();
    fixture.componentInstance.onCancel();
    await new Promise((r) => setTimeout(r, 0));
    expect(i18n.activeLocale()).toBe('de');
    expect(document.documentElement.getAttribute('lang')).toBe('de');
  });
});
