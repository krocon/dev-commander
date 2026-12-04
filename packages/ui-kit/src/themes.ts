export type ThemeMode = 'light' | 'dark';

export interface IdeThemeDefinition {
  readonly id: string;
  readonly name: string;
  readonly mode: ThemeMode;
  readonly accent: string;
  readonly background: string;
  readonly surface: string;
  readonly description: string;
}

export const BUILTIN_THEMES: readonly IdeThemeDefinition[] = [
  {
    id: 'islands-light',
    name: 'Islands Light',
    mode: 'light',
    accent: '#3574f0',
    background: '#f0f2f5',
    surface: '#ffffff',
    description: 'Crisp JetBrains Islands light workspace',
  },
  {
    id: 'intellij-light',
    name: 'IntelliJ Light',
    mode: 'light',
    accent: '#2470b3',
    background: '#f7f8fa',
    surface: '#ffffff',
    description: 'Classic IntelliJ bright neutral UI',
  },
  {
    id: 'github-light',
    name: 'GitHub Light',
    mode: 'light',
    accent: '#0969da',
    background: '#f6f8fa',
    surface: '#ffffff',
    description: 'Clean GitHub light palette',
  },
  {
    id: 'solarized-light',
    name: 'Solarized Light',
    mode: 'light',
    accent: '#268bd2',
    background: '#eee8d5',
    surface: '#fdf6e3',
    description: 'Warm low-glare Solarized daylight',
  },
  {
    id: 'gruvbox-light-hard',
    name: 'Gruvbox Light Hard',
    mode: 'light',
    accent: '#af3a03',
    background: '#f2e5bc',
    surface: '#f9f5d7',
    description: 'Retro warm Gruvbox high-contrast paper',
  },
  {
    id: 'catppuccin-latte',
    name: 'Catppuccin Latte',
    mode: 'light',
    accent: '#1e66f5',
    background: '#e6e9ef',
    surface: '#eff1f5',
    description: 'Soothing pastel daylight theme',
  },
  {
    id: 'liquid-glass-light',
    name: 'Liquid Glass Light',
    mode: 'light',
    accent: '#007aff',
    background: '#eef2f7',
    surface: '#fafcff',
    description: 'Airy translucent macOS-inspired light surface',
  },
  {
    id: 'chalkdraw-paper',
    name: 'Chalkdraw Paper',
    mode: 'light',
    accent: '#2f6f4e',
    background: '#edeae2',
    surface: '#f8f6f0',
    description: 'Warm archival paper with slate ink',
  },
  {
    id: 'quiet-light',
    name: 'Quiet Light',
    mode: 'light',
    accent: '#4b69c6',
    background: '#ededed',
    surface: '#f5f5f5',
    description: 'Calm muted light workspace',
  },
  {
    id: 'high-contrast-light',
    name: 'High Contrast Light',
    mode: 'light',
    accent: '#0046b8',
    background: '#f0f0f0',
    surface: '#ffffff',
    description: 'Maximum legibility light palette (WCAG AAA)',
  },
  {
    id: 'islands-dark',
    name: 'Islands Dark',
    mode: 'dark',
    accent: '#548af7',
    background: '#181a1f',
    surface: '#1e2026',
    description: 'Modern JetBrains Islands dark workspace',
  },
  {
    id: 'darcula',
    name: 'Darcula',
    mode: 'dark',
    accent: '#589df6',
    background: '#2b2b2b',
    surface: '#313335',
    description: 'Iconic IntelliJ Darcula dark studio',
  },
  {
    id: 'one-dark',
    name: 'One Dark',
    mode: 'dark',
    accent: '#61afef',
    background: '#21252b',
    surface: '#282c34',
    description: 'Balanced Atom / One Dark slate',
  },
  {
    id: 'gruvbox-material-dark',
    name: 'Gruvbox Material Dark',
    mode: 'dark',
    accent: '#e78a4e',
    background: '#1d2021',
    surface: '#282828',
    description: 'Warm earthy retro dark coding palette',
  },
  {
    id: 'dracula',
    name: 'Dracula',
    mode: 'dark',
    accent: '#bd93f9',
    background: '#21222c',
    surface: '#282a36',
    description: 'Vibrant violet-accented dark palette',
  },
  {
    id: 'nord',
    name: 'Nord',
    mode: 'dark',
    accent: '#88c0d0',
    background: '#242933',
    surface: '#2e3440',
    description: 'Arctic north-bluish calm dark theme',
  },
  {
    id: 'catppuccin-mocha',
    name: 'Catppuccin Mocha',
    mode: 'dark',
    accent: '#89b4fa',
    background: '#181825',
    surface: '#1e1e2e',
    description: 'Rich cozy dark pastel mocha',
  },
  {
    id: 'tokyo-night',
    name: 'Tokyo Night',
    mode: 'dark',
    accent: '#7aa2f7',
    background: '#16161e',
    surface: '#1a1b26',
    description: 'Clean neon-accented midnight navy',
  },
  {
    id: 'monokai-pro',
    name: 'Monokai Pro',
    mode: 'dark',
    accent: '#ffd866',
    background: '#221f22',
    surface: '#2d2a2e',
    description: 'Classic warm charcoal with vivid syntax',
  },
  {
    id: 'github-dark',
    name: 'GitHub Dark',
    mode: 'dark',
    accent: '#58a6ff',
    background: '#010409',
    surface: '#0d1117',
    description: 'Deep GitHub dark default',
  },
  {
    id: 'high-contrast-dark',
    name: 'High Contrast Dark',
    mode: 'dark',
    accent: '#6cb6ff',
    background: '#000000',
    surface: '#0a0a0a',
    description: 'Maximum legibility dark palette (WCAG AAA)',
  },
];

export const DEFAULT_LIGHT_THEME_ID = 'islands-light';
export const DEFAULT_DARK_THEME_ID = 'islands-dark';

export function findThemeById(id: string): IdeThemeDefinition {
  return BUILTIN_THEMES.find((theme) => theme.id === id) ?? BUILTIN_THEMES[0];
}
