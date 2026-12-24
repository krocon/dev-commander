import { WHITE, blend, contrastRatio } from './color';
import { ThemeTokens, resolveColor } from './theme-values';

/** Sections of the color list. */
export const THEME_TOKEN_GROUPS = [
  'surfaces',
  'text',
  'controls',
  'status',
  'editor',
  'syntax',
  'terminal',
  'collab',
] as const;
export type ThemeTokenGroup = (typeof THEME_TOKEN_GROUPS)[number];

const numbers = (prefix: string, from: number, to: number): string[] =>
  Array.from({ length: to - from + 1 }, (_, i) => `${prefix}${from + i}`);

/** Every color of a theme in the order of the list; a test compares it with `themes.css`. */
export const THEME_TOKENS_BY_GROUP: Readonly<Record<ThemeTokenGroup, readonly string[]>> = {
  surfaces: [
    '--dc-bg-canvas',
    '--dc-bg-surface',
    '--dc-bg-surface-alt',
    '--dc-bg-elevated',
    '--dc-bg-panel',
    '--dc-bg-toolwindow',
    '--dc-bg-tabwell',
    '--dc-bg-header',
    '--dc-border',
    '--dc-border-subtle',
    '--dc-backdrop',
  ],
  text: ['--dc-text', '--dc-text-muted'],
  controls: [
    '--dc-accent',
    '--dc-accent-fg',
    '--dc-accent-subtle',
    '--dc-bg-control',
    '--dc-bg-control-hover',
    '--dc-bg-hover',
    '--dc-bg-selected',
    '--dc-bg-active',
    '--dc-scrollbar-thumb',
    '--dc-scrollbar-thumb-hover',
  ],
  status: [
    '--dc-success',
    '--dc-warning',
    '--dc-danger',
    '--dc-vcs-modified',
    '--dc-vcs-added',
    '--dc-vcs-untracked',
    '--dc-vcs-conflict',
    '--dc-vcs-deleted',
    '--dc-vcs-ignored',
    '--dc-vcs-renamed',
  ],
  editor: [
    '--ed-bg',
    '--ed-text',
    '--ed-gutter-bg',
    '--ed-gutter-fg',
    '--ed-caret',
    '--ed-line-highlight',
    '--ed-selection',
    '--ed-selection-inactive',
    '--ed-match-fg',
    '--ed-match-bg',
    '--ed-indent-guide',
    '--ed-indent-guide-active',
    '--ed-whitespace',
    '--ed-ruler',
    '--ed-inlay-bg',
    '--ed-inlay-fg',
    '--ed-ghost-fg',
    '--ed-snippet-tabstop',
    '--ed-snippet-tabstop-active',
    '--ed-minimap-slider',
    '--ed-diff-added',
    '--ed-diff-removed',
    '--ed-diff-modified',
    ...numbers('--ed-bracket-', 1, 6),
  ],
  syntax: [
    '--syn-keyword',
    '--syn-string',
    '--syn-number',
    '--syn-type',
    '--syn-function',
    '--syn-property',
    '--syn-comment',
    '--syn-operator',
    '--syn-sem-parameter',
    '--syn-sem-property',
    '--syn-sem-enum-member',
    '--syn-sem-type-parameter',
    '--syn-sem-macro',
    '--syn-sem-namespace',
    '--syn-sem-type',
    '--syn-sem-class',
    '--syn-sem-enum',
    '--syn-sem-interface',
    '--syn-sem-struct',
    '--syn-sem-variable',
    '--syn-sem-event',
    '--syn-sem-function',
    '--syn-sem-method',
    '--syn-sem-decorator',
    '--syn-sem-readonly',
    '--syn-sem-deprecated',
  ],
  terminal: ['--term-bg', '--term-fg', '--term-cursor', ...numbers('--term-ansi-', 0, 15)],
  collab: numbers('--dc-collab-', 1, 8),
};

export interface ThemeTokenDef {
  readonly name: string;
  readonly group: ThemeTokenGroup;
}

export const THEME_TOKENS: readonly ThemeTokenDef[] = THEME_TOKEN_GROUPS.flatMap((group) =>
  THEME_TOKENS_BY_GROUP[group].map((name) => ({ name, group })),
);

/** The catalog key of a token's name, and the number in it (`Bracket level {n}`). */
export function tokenLabelKey(name: string): { key: string; params?: { n: number } } {
  const numbered = /^--(ed-bracket|dc-collab)-(\d+)$/.exec(name);
  return numbered
    ? { key: `themeStudio.token.${numbered[1]}`, params: { n: Number(numbered[2]) } }
    : { key: `themeStudio.token.${name.slice(2)}` };
}

// --- Contrast (WCAG 2 AA: text 4.5:1, graphics and controls 3:1) ---

export interface ContrastPair {
  readonly fg: string;
  readonly bg: string;
  readonly min: number;
  /** What a translucent `bg` is painted on. */
  readonly over?: string;
}

const text = (fg: string, bg: string, over?: string): ContrastPair => ({ fg, bg, min: 4.5, over });
const graphic = (fg: string, bg: string): ContrastPair => ({ fg, bg, min: 3 });

export const CONTRAST_PAIRS: readonly ContrastPair[] = [
  ...['canvas', 'surface', 'surface-alt', 'toolwindow', 'tabwell', 'control'].map((bg) =>
    text('--dc-text', `--dc-bg-${bg}`),
  ),
  text('--dc-text', '--dc-bg-hover', '--dc-bg-surface'),
  text('--dc-text', '--dc-bg-selected', '--dc-bg-surface'),
  text('--dc-text-muted', '--dc-bg-canvas'),
  text('--dc-text-muted', '--dc-bg-surface'),
  text('--dc-accent-fg', '--dc-accent'),
  graphic('--dc-accent', '--dc-bg-surface'),
  ...['success', 'warning', 'danger'].map((name) => graphic(`--dc-${name}`, '--dc-bg-surface')),
  ...['modified', 'added', 'untracked', 'conflict', 'renamed'].map((name) =>
    text(`--dc-vcs-${name}`, '--dc-bg-toolwindow'),
  ),
  text('--ed-text', '--ed-bg'),
  text('--ed-text', '--ed-line-highlight', '--ed-bg'),
  text('--ed-text', '--ed-selection', '--ed-bg'),
  graphic('--ed-gutter-fg', '--ed-gutter-bg'),
  graphic('--ed-caret', '--ed-bg'),
  ...['keyword', 'string', 'number', 'type', 'function', 'property', 'comment', 'operator'].map(
    (name) => text(`--syn-${name}`, '--ed-bg'),
  ),
  text('--term-fg', '--term-bg'),
  graphic('--term-cursor', '--term-bg'),
];

export interface ContrastResult {
  readonly pair: ContrastPair;
  /** `null`: a color could not be read. */
  readonly ratio: number | null;
  readonly ok: boolean;
}

export function checkPair(pair: ContrastPair, tokens: ThemeTokens): ContrastResult {
  const fg = resolveColor(pair.fg, tokens);
  const bg = resolveColor(pair.bg, tokens);
  const canvas = resolveColor('--dc-bg-canvas', tokens) ?? WHITE;
  const under = (pair.over ? resolveColor(pair.over, tokens) : null) ?? canvas;
  const base = under.a < 1 ? blend(under, canvas.a < 1 ? blend(canvas, WHITE) : canvas) : under;
  const ratio = fg && bg ? contrastRatio(fg, bg, base) : null;
  // the ratio as it is shown decides: 4.50 passes
  return { pair, ratio, ok: ratio !== null && Math.round(ratio * 100) / 100 >= pair.min };
}

export function checkContrast(tokens: ThemeTokens): readonly ContrastResult[] {
  return CONTRAST_PAIRS.map((pair) => checkPair(pair, tokens));
}
