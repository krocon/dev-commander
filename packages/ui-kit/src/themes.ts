import { signal } from '@angular/core';
import { UserTheme, isUserThemeId, userThemeDefinition } from './theme/user-theme';

export type ThemeMode = 'light' | 'dark';

export interface IdeThemeDefinition {
  readonly id: string;
  readonly name: string;
  readonly mode: ThemeMode;
  readonly accent: string;
  readonly accentFg: string;
  readonly background: string;
  readonly surface: string;
  readonly text: string;
  readonly textMuted: string;
  readonly editorBg: string;
  readonly editorText: string;
  readonly description: string;
  /** Set for a theme the user saved. */
  readonly user?: UserTheme;
}

export const BUILTIN_THEMES: readonly IdeThemeDefinition[] = [
  // --- LIGHT THEMES (10) ---
  {
    id: 'islands-light',
    name: 'Islands Light',
    mode: 'light',
    accent: '#2563eb',
    accentFg: '#ffffff',
    background: '#f4f5f7',
    surface: '#ffffff',
    text: '#1b1f27',
    textMuted: '#535a68',
    editorBg: '#ffffff',
    editorText: '#1f2328',
    description: 'Airy Canvas borderless tonal light workspace',
  },
  {
    id: 'intellij-light',
    name: 'IntelliJ Light',
    mode: 'light',
    accent: '#1a5ca0',
    accentFg: '#ffffff',
    background: '#e6e7eb',
    surface: '#ffffff',
    text: '#1a1a1a',
    textMuted: '#525252',
    editorBg: '#ffffff',
    editorText: '#080808',
    description: 'Classic IntelliJ neutral-gray panels with crisp 1px borders',
  },
  {
    id: 'github-light',
    name: 'GitHub Light',
    mode: 'light',
    accent: '#0969da',
    accentFg: '#ffffff',
    background: '#f6f8fa',
    surface: '#ffffff',
    text: '#1f2328',
    textMuted: '#57606a',
    editorBg: '#ffffff',
    editorText: '#1f2328',
    description: 'Clean GitHub light palette',
  },
  {
    id: 'solarized-light',
    name: 'Solarized Light',
    mode: 'light',
    accent: '#1d6fa5',
    accentFg: '#ffffff',
    background: '#eee8d5',
    surface: '#fdf6e3',
    text: '#073642',
    textMuted: '#4e6268',
    editorBg: '#fdf6e3',
    editorText: '#073642',
    description: 'Warm low-glare Solarized daylight',
  },
  {
    id: 'gruvbox-light-hard',
    name: 'Gruvbox Light Hard',
    mode: 'light',
    accent: '#af3a03',
    accentFg: '#ffffff',
    background: '#ebdbb2',
    surface: '#f9f5d7',
    text: '#282828',
    textMuted: '#5a5049',
    editorBg: '#f9f5d7',
    editorText: '#282828',
    description: 'Retro warm Gruvbox high-contrast paper',
  },
  {
    id: 'catppuccin-latte',
    name: 'Catppuccin Latte',
    mode: 'light',
    accent: '#1e66f5',
    accentFg: '#ffffff',
    background: '#e6e9ef',
    surface: '#eff1f5',
    text: '#3c3f56',
    textMuted: '#575b70',
    editorBg: '#eff1f5',
    editorText: '#3c3f56',
    description: 'Soothing pastel daylight theme',
  },
  {
    id: 'liquid-glass-light',
    name: 'Liquid Glass Light',
    mode: 'light',
    accent: '#0062cc',
    accentFg: '#ffffff',
    background: '#e9eff7',
    surface: '#fafcff',
    text: '#162033',
    textMuted: '#4b5b73',
    editorBg: '#fafcff',
    editorText: '#162033',
    description: 'Airy translucent macOS-inspired light surface',
  },
  {
    id: 'chalkdraw-paper',
    name: 'Chalkdraw Paper',
    mode: 'light',
    accent: '#2f6f4e',
    accentFg: '#ffffff',
    background: '#e9e5dc',
    surface: '#f8f6f0',
    text: '#252926',
    textMuted: '#545955',
    editorBg: '#f8f6f0',
    editorText: '#252926',
    description: 'Warm archival paper with slate ink',
  },
  {
    id: 'quiet-light',
    name: 'Quiet Light',
    mode: 'light',
    accent: '#3f5cb8',
    accentFg: '#ffffff',
    background: '#e8e8e8',
    surface: '#f5f5f5',
    text: '#2c2c2c',
    textMuted: '#595959',
    editorBg: '#f5f5f5',
    editorText: '#2c2c2c',
    description: 'Calm muted light workspace',
  },
  {
    id: 'high-contrast-light',
    name: 'High Contrast Light',
    mode: 'light',
    accent: '#0046b8',
    accentFg: '#ffffff',
    background: '#e8e8e8',
    surface: '#ffffff',
    text: '#000000',
    textMuted: '#262626',
    editorBg: '#ffffff',
    editorText: '#000000',
    description: 'Maximum legibility light palette (WCAG AAA)',
  },
  // --- DARK THEMES (14) ---
  {
    id: 'islands-dark',
    name: 'Islands Dark',
    mode: 'dark',
    accent: '#6395ff',
    accentFg: '#0b1020',
    background: '#15171c',
    surface: '#1e2128',
    text: '#dfe3ec',
    textMuted: '#9aa2b5',
    editorBg: '#1e2128',
    editorText: '#dfe3ec',
    description: 'Airy Canvas borderless tonal dark workspace',
  },
  {
    id: 'darcula',
    name: 'Darcula',
    mode: 'dark',
    accent: '#6ba8ff',
    accentFg: '#0b1524',
    background: '#242628',
    surface: '#2b2b2b',
    text: '#d7dbe2',
    textMuted: '#a4aab2',
    editorBg: '#2b2b2b',
    editorText: '#d7dbe2',
    description: 'Iconic IntelliJ Darcula dark studio',
  },
  {
    id: 'one-dark',
    name: 'One Dark',
    mode: 'dark',
    accent: '#61afef',
    accentFg: '#0f1722',
    background: '#1b1e24',
    surface: '#282c34',
    text: '#dce1e8',
    textMuted: '#9da6b7',
    editorBg: '#282c34',
    editorText: '#dce1e8',
    description: 'Balanced Atom / One Dark slate',
  },
  {
    id: 'gruvbox-material-dark',
    name: 'Gruvbox Material Dark',
    mode: 'dark',
    accent: '#e78a4e',
    accentFg: '#1d2021',
    background: '#1d2021',
    surface: '#282828',
    text: '#e2cca9',
    textMuted: '#b2a48f',
    editorBg: '#282828',
    editorText: '#e2cca9',
    description: 'Warm earthy retro dark coding palette',
  },
  {
    id: 'dracula',
    name: 'Dracula',
    mode: 'dark',
    accent: '#bd93f9',
    accentFg: '#1c1d26',
    background: '#1c1d26',
    surface: '#282a36',
    text: '#f8f8f2',
    textMuted: '#a9b3df',
    editorBg: '#282a36',
    editorText: '#f8f8f2',
    description: 'Vibrant violet-accented dark palette',
  },
  {
    id: 'nord',
    name: 'Nord',
    mode: 'dark',
    accent: '#88c0d0',
    accentFg: '#1a2029',
    background: '#242933',
    surface: '#2e3440',
    text: '#eceff4',
    textMuted: '#aeb9cc',
    editorBg: '#2e3440',
    editorText: '#eceff4',
    description: 'Arctic north-bluish calm dark theme',
  },
  {
    id: 'catppuccin-mocha',
    name: 'Catppuccin Mocha',
    mode: 'dark',
    accent: '#89b4fa',
    accentFg: '#11111b',
    background: '#11111b',
    surface: '#1e1e2e',
    text: '#cdd6f4',
    textMuted: '#a6adc8',
    editorBg: '#1e1e2e',
    editorText: '#cdd6f4',
    description: 'Rich cozy dark pastel mocha',
  },
  {
    id: 'tokyo-night',
    name: 'Tokyo Night',
    mode: 'dark',
    accent: '#7aa2f7',
    accentFg: '#13141c',
    background: '#13141c',
    surface: '#1a1b26',
    text: '#c0caf5',
    textMuted: '#97a2d0',
    editorBg: '#1a1b26',
    editorText: '#c0caf5',
    description: 'Clean neon-accented midnight navy',
  },
  {
    id: 'monokai-pro',
    name: 'Monokai Pro',
    mode: 'dark',
    accent: '#ffd866',
    accentFg: '#1e1b1e',
    background: '#1e1b1e',
    surface: '#2d2a2e',
    text: '#fcfcfa',
    textMuted: '#b5b2b5',
    editorBg: '#2d2a2e',
    editorText: '#fcfcfa',
    description: 'Classic warm charcoal with vivid syntax',
  },
  {
    id: 'github-dark',
    name: 'GitHub Dark',
    mode: 'dark',
    accent: '#58a6ff',
    accentFg: '#010409',
    background: '#010409',
    surface: '#0d1117',
    text: '#e6edf3',
    textMuted: '#8b949e',
    editorBg: '#0d1117',
    editorText: '#e6edf3',
    description: 'Deep GitHub dark default',
  },
  {
    id: 'moonlight',
    name: 'Moonlight',
    mode: 'dark',
    accent: '#82aaff',
    accentFg: '#131624',
    background: '#191c2b',
    surface: '#212538',
    text: '#e2e8ff',
    textMuted: '#9fa8cc',
    editorBg: '#212538',
    editorText: '#e2e8ff',
    description: 'Deep indigo moonlight with crisp blue accents',
  },
  {
    id: 'cozy-latte-dark',
    name: 'Cozy Latte Dark',
    mode: 'dark',
    accent: '#e0a96d',
    accentFg: '#1c1613',
    background: '#1c1714',
    surface: '#26201c',
    text: '#efe5da',
    textMuted: '#b8aa9b',
    editorBg: '#26201c',
    editorText: '#efe5da',
    description: 'Warm espresso dark theme with amber highlights',
  },
  {
    id: 'graphite-pop',
    name: 'Graphite Pop',
    mode: 'dark',
    accent: '#38bdf8',
    accentFg: '#111317',
    background: '#16181d',
    surface: '#20232a',
    text: '#edf0f5',
    textMuted: '#a2aab8',
    editorBg: '#20232a',
    editorText: '#edf0f5',
    description: 'Neutral graphite studio with electric cyan accents',
  },
  {
    id: '2026-dark-mid',
    name: '2026 Dark Mid',
    mode: 'dark',
    accent: '#499bf3',
    accentFg: '#0a0b0c',
    background: '#0b0c0d',
    surface: '#0f1011',
    text: '#bfbfbf',
    textMuted: '#8c8c8c',
    editorBg: '#0a0b0c',
    editorText: '#c9d1d9',
    description:
      'Deep charcoal 2026 Dark Mid palette with crisp coral, lavender, and ice-blue syntax',
  },
  {
    id: 'high-contrast-dark',
    name: 'High Contrast Dark',
    mode: 'dark',
    accent: '#6cb6ff',
    accentFg: '#000000',
    background: '#000000',
    surface: '#0a0a0a',
    text: '#ffffff',
    textMuted: '#d0d7de',
    editorBg: '#0a0a0a',
    editorText: '#ffffff',
    description: 'Maximum legibility dark palette (WCAG AAA)',
  },
];

export const DEFAULT_LIGHT_THEME_ID = 'islands-light';
export const DEFAULT_DARK_THEME_ID = 'islands-dark';

/** `null` until the saved themes are read; see `UserThemesService`. */
const savedThemes = signal<readonly IdeThemeDefinition[] | null>(null);

const builtinTheme = (id: string): IdeThemeDefinition =>
  BUILTIN_THEMES.find((theme) => theme.id === id) ?? BUILTIN_THEMES[0];

/** The themes the user saved, as they appear in the lists (a signal read). */
export function userThemeDefinitions(): readonly IdeThemeDefinition[] {
  return savedThemes() ?? [];
}

/** Called by `UserThemesService` only; `null` = not read yet. */
export function registerUserThemes(themes: readonly UserTheme[] | null): void {
  savedThemes.set(
    themes?.map((theme) => userThemeDefinition(theme, builtinTheme(theme.baseThemeId))) ?? null,
  );
}

/** Built-in or saved theme; an unknown id gives the default theme. */
export function findThemeById(id: string): IdeThemeDefinition {
  return userThemeDefinitions().find((theme) => theme.id === id) ?? builtinTheme(id);
}

/**
 * The id to keep in the settings. An unknown one becomes the default theme, but the id of a
 * saved theme is kept until those themes are read.
 */
export function resolveThemeId(id: string): string {
  return savedThemes() === null && isUserThemeId(id) ? id : findThemeById(id).id;
}

function channelLuminance(byte: number): number {
  const c = byte / 255;
  return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
}

export function relativeLuminance(hex: string): number {
  const clean = hex.replace('#', '');
  if (clean.length !== 6) {
    throw new Error(`Invalid #RRGGBB hex color: ${hex}`);
  }
  const r = Number.parseInt(clean.slice(0, 2), 16);
  const g = Number.parseInt(clean.slice(2, 4), 16);
  const b = Number.parseInt(clean.slice(4, 6), 16);
  return 0.2126 * channelLuminance(r) + 0.7152 * channelLuminance(g) + 0.0722 * channelLuminance(b);
}

export function wcagContrastRatio(hexA: string, hexB: string): number {
  const lumA = relativeLuminance(hexA);
  const lumB = relativeLuminance(hexB);
  const lighter = Math.max(lumA, lumB);
  const darker = Math.min(lumA, lumB);
  return (lighter + 0.05) / (darker + 0.05);
}
