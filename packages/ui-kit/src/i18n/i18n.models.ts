import { InjectionToken } from '@angular/core';

export type UiLocale = 'en' | 'de';

export type LocalePreference = 'auto' | UiLocale;

export type I18nCatalog = Readonly<Record<string, string>>;

export type I18nParams = Readonly<Record<string, string | number | null | undefined>>;

export interface StructuredBackendError {
  readonly code?: string;
  readonly message?: string;
  readonly messageKey?: string | null;
  readonly params?: Readonly<Record<string, string>> | null;
}

export interface I18nBackendBridge {
  detectOsLocale(): Promise<string>;
  setNativeMenuLocale(locale: UiLocale): Promise<void>;
  onLocalePreferenceChanged?(pref: LocalePreference): void;
}

export const I18N_BACKEND_BRIDGE = new InjectionToken<I18nBackendBridge>('DC_I18N_BACKEND_BRIDGE');

export const SUPPORTED_UI_LOCALES: readonly UiLocale[] = ['en', 'de'];

export function normalizeUiLocale(raw: string | null | undefined): UiLocale {
  const lower = (raw ?? '').trim().toLowerCase().replace('_', '-');
  if (lower === 'de' || lower.startsWith('de-')) {
    return 'de';
  }
  return 'en';
}

export function normalizeLocalePreference(raw: string | null | undefined): LocalePreference {
  const lower = (raw ?? '').trim().toLowerCase().replace('_', '-');
  if (lower === 'de' || lower.startsWith('de-')) {
    return 'de';
  }
  if (lower === 'en' || lower.startsWith('en-')) {
    return 'en';
  }
  return 'auto';
}
