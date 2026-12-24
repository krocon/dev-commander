import { THEME_TOKENS, ThemeTokens, isThemeTokenName } from '@dev-commander/ui-kit';
import { THEMES_CSS } from '../../../ui-kit/src/testing/themes-css';
import { StudioTheme } from './theme-studio.models';

/** The colors of `:root` in the real `themes.css`, as they are written there. */
function defaultTokens(): ThemeTokens {
  const css = THEMES_CSS.slice(0, THEMES_CSS.indexOf('/* Compact Mode */'));
  const values = new Map(
    [...css.matchAll(/^ {2}(--[a-z0-9-]+):\s*([^;]+);/gm)]
      .filter((m) => isThemeTokenName(m[1]))
      .map((m) => [m[1], m[2]]),
  );
  return Object.fromEntries(THEME_TOKENS.map(({ name }) => [name, values.get(name) ?? '#000']));
}

/** A built-in light theme for specs. */
export const STUDIO_LIGHT: StudioTheme = {
  id: 'islands-light',
  name: 'Light',
  dark: false,
  builtIn: true,
  tokens: defaultTokens(),
};
