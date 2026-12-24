import { formatColor } from './color';
import { ThemeTokens, cleanTokens, resolveColor } from './theme-values';
import type { IdeThemeDefinition } from '../themes';

/** A theme saved by the user (`user_themes.json`, Rust `UserTheme`). */
export interface UserTheme {
  readonly id: string;
  readonly name: string;
  /** Built-in theme that provides radii, spacing, shadows, and light or dark. */
  readonly baseThemeId: string;
  readonly baseSchemeId: string;
  readonly tokens: ThemeTokens;
}

/** Without an `id` a new theme is created. */
export type UserThemeDraft = Omit<UserTheme, 'id'> & { readonly id: string | null };

/** The colors shown while the live color editor is open. */
export type ThemeLook = Pick<UserTheme, 'baseThemeId' | 'baseSchemeId' | 'tokens'>;

export type ThemeLayer = 'ide' | 'scheme';

export function isUserThemeId(id: string): boolean {
  return /^user-[a-z0-9-]{1,59}$/.test(id);
}

/** `--dc-*` belongs to the IDE theme; editor, syntax, and terminal colors to the scheme. */
export function layerOf(token: string): ThemeLayer {
  return token.startsWith('--dc-') ? 'ide' : 'scheme';
}

export function tokensOfLayer(tokens: ThemeTokens, layer: ThemeLayer): Record<string, string> {
  return Object.fromEntries(Object.entries(tokens).filter(([name]) => layerOf(name) === layer));
}

/**
 * The stylesheet that lies over the built-in themes. Its specificity beats every theme block of
 * `themes.css`, and stays below the accessibility settings there. A preview is `!important`, so
 * it also covers colors that the settings write onto `<html>`.
 */
export function themeCss(tokens: ThemeTokens, important: boolean): string {
  const end = important ? ' !important;' : ';';
  const lines = Object.entries(cleanTokens(tokens)).map(
    ([name, value]) => `${name}:${value}${end}`,
  );
  return lines.length > 0 ? `:root:root:root:root[data-dc-user-theme]{${lines.join('')}}` : '';
}

/** How a user theme appears in the lists of themes. */
export function userThemeDefinition(
  theme: UserTheme,
  base: IdeThemeDefinition,
): IdeThemeDefinition {
  const color = (token: string, fallback: string): string => {
    const c = resolveColor(token, theme.tokens);
    return c ? formatColor(c) : fallback;
  };
  return {
    id: theme.id,
    name: theme.name,
    mode: base.mode,
    accent: color('--dc-accent', base.accent),
    accentFg: color('--dc-accent-fg', base.accentFg),
    background: color('--dc-bg-canvas', base.background),
    surface: color('--dc-bg-surface', base.surface),
    text: color('--dc-text', base.text),
    textMuted: color('--dc-text-muted', base.textMuted),
    editorBg: color('--ed-bg', base.editorBg),
    editorText: color('--ed-text', base.editorText),
    description: '',
    user: theme,
  };
}
