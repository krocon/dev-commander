import { Rgba, mixColors, parseColor } from './color';

/**
 * What a user theme may hold. The same rules as Rust `dc_core::user_themes`; both sides are
 * tested with `crates/dc-core/testdata/theme-colors.json`.
 */
export type ThemeTokens = Readonly<Record<string, string>>;

const MAX_VALUE_LENGTH = 120;

/** Tokens in the color prefixes that are no colors, or belong to the project. */
const NOT_A_COLOR = [
  '--dc-shadow',
  '--dc-font',
  '--dc-radius',
  '--dc-focus-ring',
  '--dc-island-border',
  '--dc-chrome-border',
  '--dc-project-accent',
  '--dc-icon-',
  '--dc-gap-',
  '--dc-sash-',
  '--dc-toolbar-h',
  '--dc-statusbar-h',
  '--dc-stripe-w',
  '--dc-ui-zoom',
  '--ed-font',
  '--ed-line-height',
  '--ed-letter-spacing',
];

const REF = /^var\(\s*(--[a-z0-9-]+)\s*\)$/;
const MIX = /^color-mix\(\s*in srgb,([^%]*) (\d+\.?\d*|\.\d+)%\s*,(.*)\)$/;

export function isThemeTokenName(name: string): boolean {
  return (
    /^--(dc|ed|syn|term)-[a-z0-9-]{1,60}$/.test(name) &&
    !NOT_A_COLOR.some((prefix) => name.startsWith(prefix))
  );
}

/** The token a value links to (`var(--x)`), else `null`. */
export function linkOf(value: string | undefined): string | null {
  const ref = value === undefined ? null : REF.exec(value.trim());
  return ref && isThemeTokenName(ref[1]) ? ref[1] : null;
}

function mixOf(value: string): { first: string; share: number; second: string } | null {
  const m = MIX.exec(value.trim());
  const share = m ? Number(m[2]) : NaN;
  return m && share <= 100 ? { first: m[1].trim(), share, second: m[3].trim() } : null;
}

const isSimpleColor = (value: string): boolean =>
  linkOf(value) !== null || (!/[A-Z]/.test(value.replace(/^#.*/, '')) && !!parsePlain(value));

/** `color(srgb ...)` is only read from computed styles, never stored. */
const parsePlain = (value: string): Rgba | null =>
  value.trim().startsWith('color(') ? null : parseColor(value);

/** A color, a link to another color token, or a mix of two: nothing else reaches the DOM. */
export function isThemeColorValue(value: string): boolean {
  // eslint-disable-next-line no-control-regex
  if (value.length > MAX_VALUE_LENGTH || /[\u0000-\u001f\u007f-\u009f]/.test(value)) {
    return false;
  }
  const v = value.trim();
  if (isSimpleColor(v)) {
    return true;
  }
  const mix = mixOf(v);
  return !!mix && isSimpleColor(mix.first) && isSimpleColor(mix.second);
}

/** The color of a value, links and mixes followed; `null` for a loop or something unreadable. */
export function resolveValue(
  value: string,
  tokens: ThemeTokens,
  seen: ReadonlySet<string> = new Set(),
): Rgba | null {
  const link = linkOf(value);
  if (link) {
    return seen.has(link) || tokens[link] === undefined
      ? null
      : resolveValue(tokens[link], tokens, new Set(seen).add(link));
  }
  const mix = mixOf(value);
  if (mix) {
    const first = resolveValue(mix.first, tokens, seen);
    const second = resolveValue(mix.second, tokens, seen);
    return first && second ? mixColors(first, mix.share, second) : null;
  }
  return parsePlain(value);
}

export function resolveColor(name: string, tokens: ThemeTokens): Rgba | null {
  const value = tokens[name];
  return value === undefined ? null : resolveValue(value, tokens, new Set([name]));
}

/** Every token a value names, directly (`var()` alone or inside a mix). */
export function refsOf(value: string): readonly string[] {
  return [...value.matchAll(/var\(\s*(--[a-z0-9-]+)\s*\)/g)].map((m) => m[1]);
}

/** Valid pairs only. */
export function cleanTokens(tokens: ThemeTokens): Record<string, string> {
  return Object.fromEntries(
    Object.entries(tokens)
      .filter(([name, value]) => isThemeTokenName(name) && isThemeColorValue(value))
      .map(([name, value]) => [name, value.trim()]),
  );
}
