import { COLOR_SCHEME_TOKENS } from '../settings-catalog.models';
import { ColorTokenStyleOverride, resolveColorTokenStyle } from '../settings.models';

function rgbChannelsToHex(r: number, g: number, b: number): string {
  const clampByte = (v: number): number => Math.max(0, Math.min(255, Math.round(v)));
  return (
    '#' +
    [clampByte(r), clampByte(g), clampByte(b)]
      .map((channel) => channel.toString(16).padStart(2, '0'))
      .join('')
  );
}

/**
 * Resolves a CSS color string (`#rgb`, `#rrggbb`, `rgb(...)`, `rgba(...)`, `var(--token)`,
 * or `color-mix(...)`) into a strict `#rrggbb` hex color suitable for `<input type="color">`.
 */
export function resolveCssColorToHex(
  raw: string | null | undefined,
  rootEl?: Element | null,
  depth = 0,
): string | null {
  if (!raw || depth > 5) {
    return null;
  }
  const trimmed = raw.trim();
  if (!trimmed || trimmed === 'transparent' || trimmed === 'none') {
    return null;
  }

  if (/^#[0-9a-fA-F]{6}$/.test(trimmed)) {
    return trimmed.toLowerCase();
  }
  if (/^#[0-9a-fA-F]{3}$/.test(trimmed)) {
    const [, r, g, b] = trimmed;
    return `#${r}${r}${g}${g}${b}${b}`.toLowerCase();
  }
  if (/^#[0-9a-fA-F]{8}$/.test(trimmed)) {
    return trimmed.slice(0, 7).toLowerCase();
  }

  const rgbMatch = /^rgba?\(\s*([0-9.]+)\s*[,\s]\s*([0-9.]+)\s*[,\s]\s*([0-9.]+)/i.exec(trimmed);
  if (rgbMatch) {
    return rgbChannelsToHex(Number(rgbMatch[1]), Number(rgbMatch[2]), Number(rgbMatch[3]));
  }

  const resolvedRoot =
    rootEl ?? (typeof document !== 'undefined' ? document.documentElement : null);

  const varMatch = /^var\(\s*(--[A-Za-z0-9_-]+)\s*(?:,\s*(.+))?\)$/.exec(trimmed);
  if (varMatch && resolvedRoot && typeof getComputedStyle === 'function') {
    const varValue = getComputedStyle(resolvedRoot).getPropertyValue(varMatch[1]).trim();
    if (varValue) {
      const resolved = resolveCssColorToHex(varValue, resolvedRoot, depth + 1);
      if (resolved) {
        return resolved;
      }
    }
    if (varMatch[2]) {
      return resolveCssColorToHex(varMatch[2].trim(), resolvedRoot, depth + 1);
    }
    return null;
  }

  // Resolve arbitrary CSS colors (e.g. `color-mix(...)`, `oklab(...)`, named colors) in real browsers.
  if (typeof document !== 'undefined' && typeof getComputedStyle === 'function' && document.body) {
    const probe = document.createElement('span');
    probe.style.display = 'none';
    probe.style.color = trimmed;
    document.body.appendChild(probe);
    const computedColor = getComputedStyle(probe).color.trim();
    probe.remove();
    if (computedColor && computedColor !== trimmed) {
      return resolveCssColorToHex(computedColor, resolvedRoot, depth + 1);
    }
  }

  return null;
}

/**
 * Guarantees a valid `#rrggbb` string for `<input type="color">` even when a token channel is
 * disabled (`null`) or backed by a CSS custom property expression.
 */
export function resolveHexColorForInput(
  value: string | null | undefined,
  fallbackHex: string | null | undefined,
  rootEl?: Element | null,
): string {
  return (
    resolveCssColorToHex(value, rootEl) ??
    resolveCssColorToHex(fallbackHex, rootEl) ??
    resolveCssColorToHex('var(--dc-bg-surface)', rootEl) ??
    '#808080'
  );
}

export function resolveThemeAwareTokenStyle(
  tokenId: string,
  overrides: Readonly<Record<string, ColorTokenStyleOverride>>,
  rootEl?: Element | null,
): ColorTokenStyleOverride {
  const explicit = overrides[tokenId];
  const token = COLOR_SCHEME_TOKENS.find((t) => t.id === tokenId);
  if (!token) {
    return {
      foreground: null,
      background: null,
      bold: false,
      italic: false,
      underwaved: false,
      errorStripe: null,
    };
  }
  if (explicit) {
    return resolveColorTokenStyle(token, overrides);
  }

  switch (tokenId) {
    case 'general.todo':
    case 'general.hyperlink':
      return { ...token.defaults, foreground: 'var(--dc-accent)', background: null };
    case 'general.hyperlinkFollowed':
      return { ...token.defaults, foreground: 'var(--syn-property)', background: null };
    case 'general.searchResult':
      return {
        ...token.defaults,
        foreground: 'var(--ed-text)',
        background: 'color-mix(in oklab, var(--dc-warning) 28%, transparent)',
      };
    case 'general.identifierUnderCaret':
      return {
        ...token.defaults,
        foreground: 'var(--ed-text)',
        background: 'color-mix(in oklab, var(--dc-accent) 22%, transparent)',
      };
    case 'general.foldedText':
      return {
        ...token.defaults,
        foreground: 'var(--dc-text-muted)',
        background: 'var(--dc-bg-control)',
      };
    case 'general.liveTemplateActive':
      return {
        ...token.defaults,
        foreground: 'var(--dc-accent)',
        background: 'var(--dc-bg-selected)',
      };
    case 'general.injectedLanguage':
      return {
        ...token.defaults,
        foreground: 'var(--syn-string)',
        background: 'var(--ed-diff-added)',
      };
    case 'general.error':
    case 'general.unknownSymbol':
      return { ...token.defaults, foreground: 'var(--dc-danger)', background: null };
    case 'general.warning':
      return {
        ...token.defaults,
        foreground: 'var(--dc-warning)',
        background: 'color-mix(in oklab, var(--dc-warning) 18%, transparent)',
      };
    case 'general.weakWarning':
      return { ...token.defaults, foreground: 'var(--dc-text-muted)', background: null };
    case 'general.deprecated':
    case 'general.unused':
      return { ...token.defaults, foreground: 'var(--syn-comment)', background: null };
    case 'lang.keyword':
      return { ...token.defaults, foreground: 'var(--syn-keyword)', background: null };
    case 'lang.function':
      return { ...token.defaults, foreground: 'var(--syn-function)', background: null };
    case 'lang.number':
      return { ...token.defaults, foreground: 'var(--syn-number)', background: null };
    case 'lang.string':
      return { ...token.defaults, foreground: 'var(--syn-string)', background: null };
    case 'lang.comment':
      return { ...token.defaults, foreground: 'var(--syn-comment)', background: null };
    default:
      return resolveColorTokenStyle(token, overrides);
  }
}

/**
 * Resolves a token's theme-aware style channels into concrete `#rrggbb` hex strings
 * (falling back to the token's declared hex defaults when CSS variables cannot be computed).
 */
export function resolveTokenStyleToHex(
  tokenId: string,
  overrides: Readonly<Record<string, ColorTokenStyleOverride>>,
  rootEl?: Element | null,
): ColorTokenStyleOverride {
  const token = COLOR_SCHEME_TOKENS.find((t) => t.id === tokenId);
  const rawStyle = resolveThemeAwareTokenStyle(tokenId, overrides);
  if (!token) {
    return rawStyle;
  }
  return {
    ...rawStyle,
    foreground:
      rawStyle.foreground === null
        ? null
        : (resolveCssColorToHex(rawStyle.foreground, rootEl) ?? token.defaults.foreground),
    background:
      rawStyle.background === null
        ? null
        : (resolveCssColorToHex(rawStyle.background, rootEl) ?? token.defaults.background),
    errorStripe:
      rawStyle.errorStripe === null
        ? null
        : (resolveCssColorToHex(rawStyle.errorStripe, rootEl) ?? token.defaults.errorStripe),
  };
}
