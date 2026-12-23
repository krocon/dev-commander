import { DOCUMENT, Injectable, computed, inject, signal } from '@angular/core';
import {
  I18N_BACKEND_BRIDGE,
  I18nCatalog,
  I18nParams,
  LocalePreference,
  StructuredBackendError,
  UiLocale,
  normalizeLocalePreference,
  normalizeUiLocale,
} from './i18n.models';
import {
  formatIcuMessage,
  formatLocaleDate,
  formatLocaleFileSize,
  formatLocaleNumber,
  formatLocaleRelativeTime,
} from './icu-format';

const LOCALE_STORAGE_KEY = 'dev-commander.locale.v1';

const loadedCatalogs = new Map<UiLocale, I18nCatalog>();
const pendingCatalogLoads = new Map<UiLocale, Promise<I18nCatalog>>();
let activeI18nService: I18nService | null = null;

/**
 * Formats a Rust `DcError` or arbitrary backend error using the active `I18nService` instance,
 * falling back to `Error.message` or string representation before bootstrap completes.
 */
export function formatGlobalBackendError(err: unknown): string {
  if (activeI18nService) {
    return activeI18nService.formatBackendError(err);
  }
  const structured = extractStructuredError(err);
  if (structured?.message) return structured.message;
  if (err instanceof Error && err.message) return err.message;
  return typeof err === 'string' ? err : 'Unexpected error.';
}

/**
 * Allows synchronous Vitest setup (`test-setup.ts`) to pre-register a catalog without
 * bundling catalog strings into the production `main.js` chunk.
 */
export function registerSyncLocaleCatalog(locale: UiLocale, catalog: I18nCatalog): void {
  loadedCatalogs.set(locale, catalog);
}

function importCatalogChunk(locale: UiLocale): Promise<I18nCatalog> {
  switch (locale) {
    case 'de':
      return import('./catalogs/de').then((m) => m.DE_CATALOG);
    case 'fr':
      return import('./catalogs/fr').then((m) => m.FR_CATALOG);
    case 'es':
      return import('./catalogs/es').then((m) => m.ES_CATALOG);
    case 'pl':
      return import('./catalogs/pl').then((m) => m.PL_CATALOG);
    case 'ru':
      return import('./catalogs/ru').then((m) => m.RU_CATALOG);
    default:
      return import('./catalogs/en').then((m) => m.EN_CATALOG);
  }
}

async function loadLocaleCatalog(locale: UiLocale): Promise<I18nCatalog> {
  const existing = loadedCatalogs.get(locale);
  if (existing) {
    return existing;
  }
  const inflight = pendingCatalogLoads.get(locale);
  if (inflight) {
    return inflight;
  }

  const promise = importCatalogChunk(locale).then((catalog) => {
    loadedCatalogs.set(locale, catalog);
    pendingCatalogLoads.delete(locale);
    return catalog;
  });

  pendingCatalogLoads.set(locale, promise);
  return promise;
}

function detectBrowserLocale(): UiLocale {
  if (typeof navigator !== 'undefined') {
    const candidates = [navigator.language, ...(navigator.languages ?? [])];
    for (const tag of candidates) {
      if (tag && tag.trim().length > 0) {
        return normalizeUiLocale(tag);
      }
    }
  }
  return 'en';
}

function readStoredLocalePreference(): LocalePreference {
  try {
    const raw = globalThis.localStorage?.getItem(LOCALE_STORAGE_KEY);
    if (raw) {
      return normalizeLocalePreference(raw);
    }
  } catch {
    // Ignore restricted storage contexts.
  }
  return 'auto';
}

function writeStoredLocalePreference(pref: LocalePreference): void {
  try {
    globalThis.localStorage?.setItem(LOCALE_STORAGE_KEY, pref);
  } catch {
    // Ignore restricted storage contexts.
  }
}

function extractStructuredError(err: unknown): StructuredBackendError | null {
  if (!err) {
    return null;
  }
  if (typeof err === 'string') {
    const trimmed = err.trim();
    if (trimmed.startsWith('{') && trimmed.endsWith('}')) {
      try {
        const parsed = JSON.parse(trimmed) as StructuredBackendError;
        if (parsed && (parsed.messageKey || parsed.code || parsed.message)) {
          return parsed;
        }
      } catch {
        return null;
      }
    }
    return null;
  }
  if (typeof err === 'object') {
    const rec = err as Record<string, unknown>;
    if (
      typeof rec['messageKey'] === 'string' ||
      typeof rec['code'] === 'string' ||
      typeof rec['message'] === 'string'
    ) {
      return {
        code: typeof rec['code'] === 'string' ? rec['code'] : undefined,
        message: typeof rec['message'] === 'string' ? rec['message'] : undefined,
        messageKey: typeof rec['messageKey'] === 'string' ? rec['messageKey'] : null,
        params:
          rec['params'] && typeof rec['params'] === 'object'
            ? (rec['params'] as Record<string, string>)
            : null,
      };
    }
  }
  return null;
}

@Injectable({ providedIn: 'root' })
export class I18nService {
  private readonly document = inject(DOCUMENT);
  private readonly bridge = inject(I18N_BACKEND_BRIDGE, { optional: true });

  private readonly preferenceSignal = signal<LocalePreference>(readStoredLocalePreference());
  private readonly osLocaleSignal = signal<UiLocale>(detectBrowserLocale());
  private readonly catalogVersionSignal = signal<number>(0);

  readonly localePreference = this.preferenceSignal.asReadonly();
  readonly osLocale = this.osLocaleSignal.asReadonly();
  readonly catalogVersion = this.catalogVersionSignal.asReadonly();

  readonly activeLocale = computed<UiLocale>(() => {
    const pref = this.preferenceSignal();
    return pref === 'auto' ? this.osLocaleSignal() : pref;
  });

  readonly isGerman = computed<boolean>(() => this.activeLocale() === 'de');

  private initialized = false;

  constructor() {
    activeI18nService = this;
  }

  /**
   * Initializes OS locale detection, loads the English baseline catalog (used for fallback
   * and bilingual English+active search) plus the active locale catalog, syncs `<html lang>`,
   * and synchronizes the native OS menu when running inside Tauri.
   */
  async init(initialPreference?: LocalePreference): Promise<void> {
    if (initialPreference !== undefined) {
      this.preferenceSignal.set(normalizeLocalePreference(initialPreference));
    }

    if (this.bridge) {
      try {
        const osTag = await this.bridge.detectOsLocale();
        this.osLocaleSignal.set(normalizeUiLocale(osTag));
      } catch {
        // Retain browser navigator fallback.
      }
    }

    const effective = this.activeLocale();
    await this.ensureCatalogsLoaded(effective);
    this.syncDocumentLang(effective);
    this.initialized = true;

    if (this.bridge) {
      this.bridge.setNativeMenuLocale(effective).catch(() => undefined);
    }
  }

  /**
   * Applies a persisted preference (e.g. after `AppearanceSettings` hydrates from disk)
   * without overwriting an explicit user switch that already occurred in this session.
   */
  async hydratePreference(rawPreference: string | null | undefined): Promise<void> {
    if (!rawPreference) {
      return;
    }
    const normalized = normalizeLocalePreference(rawPreference);
    this.preferenceSignal.set(normalized);
    writeStoredLocalePreference(normalized);
    const effective = this.activeLocale();
    await this.ensureCatalogsLoaded(effective);
    this.syncDocumentLang(effective);
    if (this.bridge) {
      this.bridge.setNativeMenuLocale(effective).catch(() => undefined);
    }
  }

  /**
   * Live-previews a UI language in memory (loads catalog, updates `<html lang>` and native menu)
   * WITHOUT persisting to `localStorage` or `ThemeService`, allowing Settings Dialog Cancel to
   * revert cleanly back to the previously committed preference.
   */
  async previewLocale(preference: LocalePreference): Promise<UiLocale> {
    const normalized = normalizeLocalePreference(preference);
    const targetEffective: UiLocale = normalized === 'auto' ? this.osLocaleSignal() : normalized;
    await this.ensureCatalogsLoaded(targetEffective);

    this.preferenceSignal.set(normalized);
    this.syncDocumentLang(targetEffective);
    this.catalogVersionSignal.update((v) => v + 1);

    if (this.bridge) {
      await this.bridge.setNativeMenuLocale(targetEffective).catch(() => undefined);
    }
    return targetEffective;
  }

  /**
   * Switches the active UI language immediately at runtime without restart, dynamically loading
   * the catalog chunk on demand, updating `<html lang>`, persisting locally, and rebuilding the
   * native OS menu bar on desktop.
   */
  async setLocale(preference: LocalePreference): Promise<UiLocale> {
    const normalized = normalizeLocalePreference(preference);
    const targetEffective: UiLocale = normalized === 'auto' ? this.osLocaleSignal() : normalized;
    await this.ensureCatalogsLoaded(targetEffective);

    this.preferenceSignal.set(normalized);
    writeStoredLocalePreference(normalized);
    this.syncDocumentLang(targetEffective);
    this.catalogVersionSignal.update((v) => v + 1);

    this.bridge?.onLocalePreferenceChanged?.(normalized);
    if (this.bridge) {
      await this.bridge.setNativeMenuLocale(targetEffective).catch(() => undefined);
    }
    return targetEffective;
  }

  /**
   * Translates a catalog key in the currently active locale with ICU pluralization and `{param}`
   * interpolation. Automatically triggers a reactive update when the active locale changes.
   */
  t(key: string, params?: I18nParams): string {
    const locale = this.activeLocale();
    // Read catalogVersion so views re-evaluate once a lazy catalog chunk resolves.
    this.catalogVersionSignal();

    const activeCatalog = loadedCatalogs.get(locale);
    const enCatalog = loadedCatalogs.get('en');
    const template = activeCatalog?.[key] ?? enCatalog?.[key];

    if (template === undefined) {
      if (!activeCatalog && !this.initialized) {
        void this.ensureCatalogsLoaded(locale);
      }
      return key;
    }
    return formatIcuMessage(template, params, locale);
  }

  /**
   * Returns the English translation for a key (for bilingual English + active-language search
   * in Command Palette and Settings).
   */
  tEn(key: string, params?: I18nParams): string {
    this.catalogVersionSignal();
    const enCatalog = loadedCatalogs.get('en');
    const template = enCatalog?.[key];
    if (template === undefined) {
      return key;
    }
    return formatIcuMessage(template, params, 'en');
  }

  /** Returns whether the key exists in the active or English catalog. */
  hasKey(key: string): boolean {
    this.catalogVersionSignal();
    const locale = this.activeLocale();
    return Boolean(loadedCatalogs.get(locale)?.[key] ?? loadedCatalogs.get('en')?.[key]);
  }

  /** Resolves a localized Action title (falling back to the action's English title). */
  actionTitle(actionId: string, fallbackEnglish: string): string {
    const key = `action.${actionId}`;
    return this.hasKey(key) ? this.t(key) : fallbackEnglish;
  }

  /** Resolves the English Action title for bilingual search. */
  actionTitleEn(actionId: string, fallbackEnglish: string): string {
    const key = `action.${actionId}`;
    const enVal = loadedCatalogs.get('en')?.[key];
    return enVal ?? fallbackEnglish;
  }

  /** Resolves a localized top-level menu / action category label. */
  categoryLabel(category: string): string {
    const key = `menu.cat.${category}`;
    return this.hasKey(key) ? this.t(key) : category;
  }

  /** Resolves a localized Rust `DcError` (via `messageKey` + `params`, or `errors.code.*`). */
  formatBackendError(err: unknown): string {
    const structured = extractStructuredError(err);
    if (structured) {
      if (structured.messageKey && this.hasKey(structured.messageKey)) {
        return this.t(structured.messageKey, structured.params ?? undefined);
      }
      if (structured.code) {
        const pascal = structured.code[0].toUpperCase() + structured.code.slice(1);
        const codeKey = `errors.code.${pascal}`;
        if (this.hasKey(codeKey)) {
          const prefix = this.t(codeKey);
          return structured.message ? `${prefix}: ${structured.message}` : prefix;
        }
      }
      if (structured.message) {
        return structured.message;
      }
    }
    if (err instanceof Error && err.message) {
      return err.message;
    }
    if (typeof err === 'string' && err.trim().length > 0) {
      return err;
    }
    return this.t('errors.unknown');
  }

  formatDate(value: Date | number | string, options?: Intl.DateTimeFormatOptions): string {
    return formatLocaleDate(value, this.activeLocale(), options);
  }

  formatNumber(value: number, options?: Intl.NumberFormatOptions): string {
    return formatLocaleNumber(value, this.activeLocale(), options);
  }

  formatFileSize(bytes: number): string {
    return formatLocaleFileSize(bytes, this.activeLocale());
  }

  formatRelativeTime(value: number, unit: Intl.RelativeTimeFormatUnit): string {
    return formatLocaleRelativeTime(value, unit, this.activeLocale());
  }

  private async ensureCatalogsLoaded(effective: UiLocale): Promise<void> {
    const loads: Promise<I18nCatalog>[] = [];
    if (!loadedCatalogs.has('en')) {
      loads.push(loadLocaleCatalog('en'));
    }
    if (effective !== 'en' && !loadedCatalogs.has(effective)) {
      loads.push(loadLocaleCatalog(effective));
    }
    if (loads.length > 0) {
      await Promise.all(loads);
      this.catalogVersionSignal.update((v) => v + 1);
    }
  }

  private syncDocumentLang(locale: UiLocale): void {
    const html = this.document?.documentElement;
    if (html) {
      html.setAttribute('lang', locale);
    }
  }
}
