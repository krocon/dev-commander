import { TestBed } from '@angular/core/testing';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { OnboardingWizardComponent } from '@dev-commander/ide-workbench/onboarding';
import { SettingsDialogComponent } from '@dev-commander/ide-workbench/settings';
import {
  OnboardingStateDto,
  SYNC_ONBOARDING_BACKEND_API,
  SyncOnboardingBackendApi,
} from '@dev-commander/ide-workbench/tokens';
import {
  DESKTOP_RUNTIME,
  I18N_BACKEND_BRIDGE,
  I18nBackendBridge,
  I18nService,
  SUPPORTED_UI_LOCALES,
  UiLocale,
  normalizeLocalePreference,
  normalizeUiLocale,
} from '@dev-commander/ui-kit';

function createMinimalSyncBackend(osLocale: UiLocale = 'en'): SyncOnboardingBackendApi {
  const state: OnboardingStateDto = {
    osLocale,
    savedLocale: 'auto',
    effectiveLocale: osLocale,
    onboardingCompleted: false,
    detectedEditors: [],
    localModels: [],
    detectedAcpAgents: [],
    providerStatuses: [],
  };
  return {
    getSyncConfig: vi.fn(async () => ({
      mode: 'disabled' as const,
      folderPath: null,
      gitRepoUrl: null,
      gitBranch: 'main',
      deviceLabel: 'TestHost',
      lastSyncAtMs: null,
      lastSyncHash: null,
    })),
    saveSyncConfig: vi.fn(async (cfg) => ({
      mode: cfg.mode,
      folderPath: cfg.folderPath ?? null,
      gitRepoUrl: cfg.gitRepoUrl ?? null,
      gitBranch: cfg.gitBranch ?? 'main',
      deviceLabel: cfg.deviceLabel ?? 'TestHost',
      lastSyncAtMs: null,
      lastSyncHash: null,
    })),
    exportProfileJson: vi.fn(),
    exportProfileFile: vi.fn(),
    previewImportJson: vi.fn(),
    importProfileJson: vi.fn(),
    importProfileFile: vi.fn(),
    runSync: vi.fn(),
    resolveConflict: vi.fn(),
    getOnboardingState: vi.fn(async () => state),
    previewEditorImport: vi.fn(),
    applyEditorImport: vi.fn(),
    completeOnboarding: vi.fn(async (req) => req.locale),
    saveAiProviderKey: vi.fn(),
    testAiProvider: vi.fn(),
  } as unknown as SyncOnboardingBackendApi;
}

describe('Design 041: Six-Language Runtime i18n (EN / DE / FR / ES / PL / RU)', () => {
  beforeEach(() => {
    TestBed.resetTestingModule();
    document.documentElement.setAttribute('lang', 'en');
  });

  it('normalizes BCP-47/POSIX locale tags and preferences across all 6 supported locales', () => {
    expect(SUPPORTED_UI_LOCALES).toEqual(['en', 'de', 'fr', 'es', 'pl', 'ru']);

    expect(normalizeUiLocale('en-US')).toBe('en');
    expect(normalizeUiLocale('de_AT.UTF-8')).toBe('de');
    expect(normalizeUiLocale('fr-CA')).toBe('fr');
    expect(normalizeUiLocale('es_MX.UTF-8')).toBe('es');
    expect(normalizeUiLocale('pl_PL.UTF-8')).toBe('pl');
    expect(normalizeUiLocale('ru_RU.UTF-8')).toBe('ru');
    expect(normalizeUiLocale('ja-JP')).toBe('en');
    expect(normalizeUiLocale('')).toBe('en');

    expect(normalizeLocalePreference('auto')).toBe('auto');
    expect(normalizeLocalePreference('fr')).toBe('fr');
    expect(normalizeLocalePreference('es-ES')).toBe('es');
    expect(normalizeLocalePreference('pl')).toBe('pl');
    expect(normalizeLocalePreference('ru')).toBe('ru');
    expect(normalizeLocalePreference('unknown')).toBe('auto');
  });

  it('lazy-loads all 6 locale catalogs, updates <html lang> & native menu bridge, and renders CLDR plurals accurately', async () => {
    const setNativeMenuLocale = vi.fn<(locale: UiLocale) => Promise<void>>().mockResolvedValue();
    const bridge: I18nBackendBridge = {
      detectOsLocale: vi.fn(async () => 'fr-FR'),
      setNativeMenuLocale,
    };

    TestBed.configureTestingModule({
      providers: [{ provide: I18N_BACKEND_BRIDGE, useValue: bridge }],
    });

    const i18n = TestBed.inject(I18nService);
    await i18n.init('auto');
    expect(i18n.activeLocale()).toBe('fr');
    expect(document.documentElement.getAttribute('lang')).toBe('fr');
    expect(i18n.t('menu.cat.File')).toBe('Fichier');
    expect(i18n.t('settingsSync.secretAudit', { count: 0 })).toContain('0 secret');
    expect(i18n.t('settingsSync.secretAudit', { count: 1 })).toContain('1 champ secret');
    expect(i18n.t('settingsSync.secretAudit', { count: 3 })).toContain('3 champs secrets');

    // Spanish (ES)
    await i18n.setLocale('es');
    expect(i18n.activeLocale()).toBe('es');
    expect(document.documentElement.getAttribute('lang')).toBe('es');
    expect(i18n.t('menu.cat.File')).toBe('Archivo');
    expect(i18n.t('settingsSync.secretAudit', { count: 1 })).toContain('1 campo secreto');
    expect(i18n.t('settingsSync.secretAudit', { count: 4 })).toContain('4 campos secretos');

    // Polish (PL) — Slavic CLDR plurals: =0, one (1), few (2, 22), many (5)
    await i18n.setLocale('pl');
    expect(i18n.activeLocale()).toBe('pl');
    expect(document.documentElement.getAttribute('lang')).toBe('pl');
    expect(i18n.t('menu.cat.File')).toBe('Plik');
    expect(i18n.t('settingsSync.secretAudit', { count: 0 })).toContain('0 poufnych danych');
    expect(i18n.t('settingsSync.secretAudit', { count: 1 })).toContain('1 poufne pole');
    expect(i18n.t('settingsSync.secretAudit', { count: 2 })).toContain('2 poufne pola');
    expect(i18n.t('settingsSync.secretAudit', { count: 5 })).toContain('5 poufnych pól');
    expect(i18n.t('settingsSync.secretAudit', { count: 22 })).toContain('22 poufne pola');

    // Russian (RU) — Slavic CLDR plurals: =0, one (1, 21), few (2), many (5)
    await i18n.setLocale('ru');
    expect(i18n.activeLocale()).toBe('ru');
    expect(document.documentElement.getAttribute('lang')).toBe('ru');
    expect(i18n.t('menu.cat.File')).toBe('Файл');
    expect(i18n.t('settingsSync.secretAudit', { count: 0 })).toContain('Секреты не обнаружены');
    expect(i18n.t('settingsSync.secretAudit', { count: 1 })).toContain('1 секретное поле');
    expect(i18n.t('settingsSync.secretAudit', { count: 2 })).toContain('2 секретных поля');
    expect(i18n.t('settingsSync.secretAudit', { count: 5 })).toContain('5 секретных полей');
    expect(i18n.t('settingsSync.secretAudit', { count: 21 })).toContain('21 секретное поле');

    // Number formatting uses BCP-47 locale tags without throwing across all 6 locales
    for (const loc of SUPPORTED_UI_LOCALES) {
      await i18n.setLocale(loc);
      expect(i18n.formatNumber(12345.6)).toBeTruthy();
      expect(i18n.formatDate(new Date('2026-12-23T12:00:00Z'))).toBeTruthy();
    }

    expect(setNativeMenuLocale).toHaveBeenCalledWith('fr');
    expect(setNativeMenuLocale).toHaveBeenCalledWith('es');
    expect(setNativeMenuLocale).toHaveBeenCalledWith('pl');
    expect(setNativeMenuLocale).toHaveBeenCalledWith('ru');
  });

  it('exposes all 6 languages in Settings Appearance picker and live-switches Polish & Russian', async () => {
    const mockBackend = createMinimalSyncBackend('en');
    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: true },
        { provide: SYNC_ONBOARDING_BACKEND_API, useValue: mockBackend },
      ],
    });

    const i18n = TestBed.inject(I18nService);
    await i18n.init('en');

    const fixture = TestBed.createComponent(SettingsDialogComponent);
    fixture.componentRef.setInput('open', true);
    fixture.componentRef.setInput('initialPage', 'appearance');
    fixture.componentRef.setInput('workspaceRoot', '/tmp/ws');
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    const host = fixture.nativeElement as HTMLElement;
    const select = host.querySelector<HTMLSelectElement>(
      '[data-testid="dc-settings-language-select"]',
    );
    expect(select).not.toBeNull();
    const values = Array.from(select!.options).map((o) => o.value);
    expect(values).toEqual(['auto', 'en', 'de', 'fr', 'es', 'pl', 'ru']);

    select!.value = 'pl';
    select!.dispatchEvent(new Event('change'));
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();
    expect(i18n.activeLocale()).toBe('pl');
    expect(document.documentElement.getAttribute('lang')).toBe('pl');

    select!.value = 'ru';
    select!.dispatchEvent(new Event('change'));
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();
    expect(i18n.activeLocale()).toBe('ru');
    expect(document.documentElement.getAttribute('lang')).toBe('ru');
  });

  it('exposes all 6 languages in Onboarding Wizard Step 1 and switches live on selection', async () => {
    const mockBackend = createMinimalSyncBackend('en');
    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: true },
        { provide: SYNC_ONBOARDING_BACKEND_API, useValue: mockBackend },
      ],
    });

    const i18n = TestBed.inject(I18nService);
    await i18n.init('en');

    const fixture = TestBed.createComponent(OnboardingWizardComponent);
    fixture.componentRef.setInput('open', true);
    fixture.detectChanges();
    await fixture.whenStable();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();

    const host = fixture.nativeElement as HTMLElement;
    for (const id of ['auto', 'en', 'de', 'fr', 'es', 'pl', 'ru']) {
      expect(host.querySelector(`[data-testid="dc-ob-lang-${id}"]`)).not.toBeNull();
    }

    const frRadio = host.querySelector<HTMLInputElement>('[data-testid="dc-ob-lang-fr"]')!;
    frRadio.click();
    frRadio.dispatchEvent(new Event('change'));
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();
    expect(i18n.activeLocale()).toBe('fr');

    const esRadio = host.querySelector<HTMLInputElement>('[data-testid="dc-ob-lang-es"]')!;
    esRadio.click();
    esRadio.dispatchEvent(new Event('change'));
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();
    expect(i18n.activeLocale()).toBe('es');
  });
});
