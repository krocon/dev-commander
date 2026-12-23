import { InjectionToken } from '@angular/core';

export type UiLocale = 'en' | 'de' | 'fr' | 'es' | 'pl' | 'ru';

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

export const SUPPORTED_UI_LOCALES: readonly UiLocale[] = ['en', 'de', 'fr', 'es', 'pl', 'ru'];

function extractPrimaryLocale(raw: string | null | undefined): UiLocale | null {
  const lower = (raw ?? '').trim().toLowerCase().replace('_', '-');
  const primary = lower.split(/[-.]/)[0];
  switch (primary) {
    case 'en':
    case 'de':
    case 'fr':
    case 'es':
    case 'pl':
    case 'ru':
      return primary;
    default:
      return null;
  }
}

export function normalizeUiLocale(raw: string | null | undefined): UiLocale {
  return extractPrimaryLocale(raw) ?? 'en';
}

export function normalizeLocalePreference(raw: string | null | undefined): LocalePreference {
  return extractPrimaryLocale(raw) ?? 'auto';
}
