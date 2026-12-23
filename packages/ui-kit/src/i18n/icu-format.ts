import { I18nParams, UiLocale } from './i18n.models';

/**
 * Formats an ICU MessageFormat string supporting:
 * - Simple parameter interpolation: `{name}`
 * - ICU plural expressions: `{count, plural, =0 {No files} one {# file} other {# files}}`
 *   with locale-aware `Intl.PluralRules` selection, `#` replacement via `Intl.NumberFormat`,
 *   and nested `{param}` interpolation inside plural branches.
 */
export function formatIcuMessage(
  template: string,
  params: I18nParams | undefined,
  locale: UiLocale,
): string {
  if (!template.includes('{')) {
    return template;
  }
  return renderSegment(template, params ?? {}, locale, null);
}

function renderSegment(
  src: string,
  params: I18nParams,
  locale: UiLocale,
  hashReplacement: string | null,
): string {
  let out = '';
  let i = 0;
  const len = src.length;

  while (i < len) {
    const ch = src[i];
    if (ch === '#' && hashReplacement !== null) {
      out += hashReplacement;
      i += 1;
      continue;
    }
    if (ch !== '{') {
      out += ch;
      i += 1;
      continue;
    }

    const closeIdx = findMatchingBrace(src, i);
    if (closeIdx === -1) {
      out += src.slice(i);
      break;
    }

    const inner = src.slice(i + 1, closeIdx);
    const commaIdx = inner.indexOf(',');
    if (commaIdx === -1) {
      const key = inner.trim();
      const val = params[key];
      out += val === undefined || val === null ? `{${key}}` : String(val);
    } else {
      const varName = inner.slice(0, commaIdx).trim();
      const rest = inner.slice(commaIdx + 1).trim();
      const secondComma = rest.indexOf(',');
      if (secondComma !== -1) {
        const formatType = rest.slice(0, secondComma).trim().toLowerCase();
        const body = rest.slice(secondComma + 1).trim();
        if (formatType === 'plural') {
          out += evaluatePlural(varName, body, params, locale);
        } else if (formatType === 'select') {
          out += evaluateSelect(varName, body, params, locale);
        } else {
          const val = params[varName];
          out += val === undefined || val === null ? `{${varName}}` : String(val);
        }
      } else {
        const val = params[varName];
        out += val === undefined || val === null ? `{${varName}}` : String(val);
      }
    }

    i = closeIdx + 1;
  }

  return out;
}

function findMatchingBrace(src: string, openIndex: number): number {
  let depth = 0;
  for (let i = openIndex; i < src.length; i += 1) {
    if (src[i] === '{') {
      depth += 1;
    } else if (src[i] === '}') {
      depth -= 1;
      if (depth === 0) {
        return i;
      }
    }
  }
  return -1;
}

function parseBranches(body: string): Map<string, string> {
  const branches = new Map<string, string>();
  let i = 0;
  const len = body.length;

  while (i < len) {
    while (i < len && /\s/.test(body[i])) {
      i += 1;
    }
    if (i >= len) {
      break;
    }
    const keyStart = i;
    while (i < len && !/\s|\{/.test(body[i])) {
      i += 1;
    }
    const branchKey = body.slice(keyStart, i).trim();
    while (i < len && /\s/.test(body[i])) {
      i += 1;
    }
    if (i >= len || body[i] !== '{') {
      break;
    }
    const closeIdx = findMatchingBrace(body, i);
    if (closeIdx === -1) {
      break;
    }
    const branchContent = body.slice(i + 1, closeIdx);
    if (branchKey) {
      branches.set(branchKey, branchContent);
    }
    i = closeIdx + 1;
  }
  return branches;
}

function evaluatePlural(
  varName: string,
  body: string,
  params: I18nParams,
  locale: UiLocale,
): string {
  const rawVal = params[varName];
  const numeric = typeof rawVal === 'number' ? rawVal : Number(rawVal ?? 0);
  const safeNum = Number.isFinite(numeric) ? numeric : 0;
  const branches = parseBranches(body);

  const exactKey = `=${safeNum}`;
  let chosen = branches.get(exactKey);
  if (chosen === undefined) {
    const pluralRules = new Intl.PluralRules(locale);
    const category = pluralRules.select(safeNum);
    chosen = branches.get(category) ?? branches.get('other') ?? '';
  }

  const formattedNum = formatLocaleNumber(safeNum, locale);
  return renderSegment(chosen, params, locale, formattedNum);
}

function evaluateSelect(
  varName: string,
  body: string,
  params: I18nParams,
  locale: UiLocale,
): string {
  const key = String(params[varName] ?? 'other');
  const branches = parseBranches(body);
  const chosen = branches.get(key) ?? branches.get('other') ?? '';
  return renderSegment(chosen, params, locale, null);
}

const BCP47_LOCALE_MAP: Readonly<Record<UiLocale, string>> = {
  en: 'en-US',
  de: 'de-DE',
  fr: 'fr-FR',
  es: 'es-ES',
  pl: 'pl-PL',
  ru: 'ru-RU',
};

function toBcp47(locale: UiLocale): string {
  return BCP47_LOCALE_MAP[locale] ?? 'en-US';
}

export function formatLocaleNumber(
  value: number,
  locale: UiLocale,
  options?: Intl.NumberFormatOptions,
): string {
  try {
    return new Intl.NumberFormat(toBcp47(locale), options).format(value);
  } catch {
    return String(value);
  }
}

export function formatLocaleDate(
  value: Date | number | string,
  locale: UiLocale,
  options?: Intl.DateTimeFormatOptions,
): string {
  const date = value instanceof Date ? value : new Date(value);
  if (Number.isNaN(date.getTime())) {
    return '';
  }
  try {
    return new Intl.DateTimeFormat(
      toBcp47(locale),
      options ?? { dateStyle: 'medium', timeStyle: 'short' },
    ).format(date);
  } catch {
    return date.toISOString();
  }
}

export function formatLocaleRelativeTime(
  value: number,
  unit: Intl.RelativeTimeFormatUnit,
  locale: UiLocale,
): string {
  try {
    return new Intl.RelativeTimeFormat(toBcp47(locale), {
      numeric: 'auto',
    }).format(value, unit);
  } catch {
    return `${value} ${unit}`;
  }
}

export function formatLocaleFileSize(bytes: number, locale: UiLocale): string {
  const safe = Math.max(0, Number.isFinite(bytes) ? bytes : 0);
  const units = ['B', 'KB', 'MB', 'GB', 'TB'] as const;
  if (safe < 1024) {
    return `${formatLocaleNumber(Math.round(safe), locale)} B`;
  }
  let size = safe;
  let unitIdx = 0;
  while (size >= 1024 && unitIdx < units.length - 1) {
    size /= 1024;
    unitIdx += 1;
  }
  const formatted = formatLocaleNumber(size, locale, {
    minimumFractionDigits: size < 10 ? 1 : 0,
    maximumFractionDigits: 1,
  });
  return `${formatted} ${units[unitIdx]}`;
}
