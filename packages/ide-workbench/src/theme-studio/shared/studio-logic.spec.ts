import { ThemeTokenGroup, ThemeTokens } from '@dev-commander/ui-kit';
import { StudioTheme } from '../theme-studio.models';
import {
  EMPTY_HISTORY,
  HISTORY_LIMIT,
  History,
  TokenNames,
  applyStep,
  changedTokens,
  draftOf,
  followers,
  follows,
  isDirty,
  pairsOf,
  problemTokens,
  pushStep,
  sameColor,
  stepBetween,
  tokenRows,
  usedColors,
} from './studio-logic';

const TOKENS: ThemeTokens = {
  '--dc-bg-canvas': '#101010',
  '--dc-bg-surface': '#202020',
  '--dc-bg-panel': 'var(--dc-bg-surface)',
  '--dc-text': '#ffffff',
  '--ed-bg': 'var( --dc-bg-panel )',
  '--ed-text': '#eeeeee',
  '--ed-line-highlight': '#303030',
  '--ed-selection': '#303030',
  '--syn-keyword': '#ffffff',
};
const theme = (patch: Partial<StudioTheme> = {}): StudioTheme => ({
  id: 'darcula',
  name: 'Darcula',
  dark: true,
  builtIn: true,
  tokens: TOKENS,
  ...patch,
});

describe('draft', () => {
  it('of a built-in theme gets the name of a copy, an own one keeps its name', () => {
    expect(draftOf(theme(), ['Darcula', 'Nord']).name).toBe('Darcula (2)');
    expect(draftOf(theme(), ['Darcula', 'Darcula (2)']).name).toBe('Darcula (3)');
    expect(draftOf(theme({ builtIn: false }), ['Darcula']).name).toBe('Darcula');
  });

  it('is dirty when colors differ; the name counts only for an own theme', () => {
    const own = theme({ builtIn: false });
    const draft = draftOf(theme(), ['Darcula']);
    expect(isDirty(draft, theme())).toBe(false);
    expect(isDirty({ ...draft, name: 'Mine' }, theme())).toBe(false);
    const changed = { ...draft, tokens: { ...TOKENS, '--dc-text': '#123456' } };
    expect(isDirty(changed, theme())).toBe(true);
    expect(changedTokens(changed, theme())).toEqual(['--dc-text']);
    expect(isDirty(draftOf(own, []), own)).toBe(false);
    expect(isDirty({ ...draftOf(own, []), name: 'Other' }, own)).toBe(true);
  });
});

describe('history', () => {
  it('undoes and redoes colors and a detached link; nothing is no step', () => {
    const after = { ...TOKENS, '--dc-bg-panel': '#ff0000', '--dc-text': '#010203' };
    const step = stepBetween(TOKENS, after)!;
    expect(applyStep(after, step, 'undo')).toEqual(TOKENS);
    expect(applyStep(TOKENS, step, 'redo')).toEqual(after);
    expect(stepBetween(TOKENS, { ...TOKENS })).toBeNull();
    // a token that was not there is gone again
    const added = stepBetween({}, { '--dc-text': '#fff' })!;
    expect(applyStep({ '--dc-text': '#fff' }, added, 'undo')).toEqual({});
  });

  it('forgets the undone steps after a new one and keeps the last 200', () => {
    const step = stepBetween(TOKENS, { ...TOKENS, '--dc-text': '#000001' })!;
    let h: History = { past: [], future: [step] };
    h = pushStep(h, step);
    expect(h.future).toEqual([]);
    for (let i = 0; i < HISTORY_LIMIT + 5; i++) {
      h = pushStep(h, step);
    }
    expect(h.past.length).toBe(HISTORY_LIMIT);
    expect(pushStep(EMPTY_HISTORY, step).past).toEqual([step]);
  });
});

describe('color list', () => {
  const names: TokenNames = {
    label: (token) => (token === '--dc-text' ? 'Schrift' : token),
    english: (token) => (token === '--dc-text' ? 'Text' : token),
    group: (group: ThemeTokenGroup) => (group === 'terminal' ? 'Konsole' : group),
  };
  const found = (query: string, filter: 'all' | 'changed' | 'contrast' = 'all', tokens = TOKENS) =>
    tokenRows(tokens, TOKENS, names, query, filter).flatMap((g) => g.rows.map((r) => r.token));

  it('finds by name, token, value, and group, in the language of the user and in English', () => {
    expect(found('').length).toBeGreaterThan(90);
    expect(found('schrift')).toEqual(['--dc-text']);
    expect(found('text --dc-text')).toContain('--dc-text');
    expect(found('konsole').every((token) => token.startsWith('--term-'))).toBe(true);
    // a color that only follows another one is found by the color it shows
    expect(found('#202020')).toEqual(['--dc-bg-surface', '--dc-bg-panel', '--ed-bg']);
    expect(found('no such color')).toEqual([]);
  });

  it('filters the changed ones and those with low contrast', () => {
    expect(found('', 'changed')).toEqual([]);
    const tokens = { ...TOKENS, '--ed-text': '#212121' };
    expect(found('', 'changed', tokens)).toEqual(['--ed-text']);
    expect(found('', 'contrast', tokens)).toEqual(expect.arrayContaining(['--ed-bg', '--ed-text']));
    expect(problemTokens(tokens).has('--ed-text')).toBe(true);
    expect(problemTokens(TOKENS).has('--ed-text')).toBe(false);
  });
});

describe('used colors', () => {
  it('joins notations and links, most used first, without invisible ones', () => {
    const used = usedColors({
      '--dc-bg-canvas': '#FFF',
      '--dc-bg-surface': 'rgb(255 255 255)',
      '--dc-bg-panel': 'var(--dc-bg-surface)',
      '--dc-text': '#000000',
      '--dc-border': 'rgb(128 128 128 / 10%)',
      '--dc-border-subtle': 'transparent',
      '--dc-unknown': '#123456',
    });
    expect(used.map((u) => [u.value, u.tokens.length])).toEqual([
      ['#ffffff', 3],
      ['rgb(128 128 128 / 0.1)', 1],
      ['#000000', 1],
    ]);
  });
});

describe('links', () => {
  it('knows everything that follows a color, also over two steps and in a mix', () => {
    expect(followers('--dc-bg-surface', TOKENS)).toEqual(['--dc-bg-panel', '--ed-bg']);
    expect(followers('--ed-bg', TOKENS)).toEqual([]);
    const mixed = { ...TOKENS, '--dc-border': 'color-mix(in srgb, var(--dc-text) 20%, #000)' };
    expect(followers('--dc-text', mixed)).toEqual(['--dc-border']);
  });

  it('survives a cycle', () => {
    const loop = { '--dc-text': 'var(--ed-text)', '--ed-text': 'var(--dc-text)' };
    expect(followers('--dc-text', loop)).toEqual(['--ed-text']);
  });
});

describe('same color', () => {
  it('finds what looks the same, in any notation and through links; not another opacity', () => {
    const tokens = {
      ...TOKENS,
      '--dc-accent': 'rgb(255 255 255)',
      '--dc-border': 'rgb(255 255 255 / 50%)',
    };
    expect(sameColor('--dc-text', tokens)).toEqual(['--dc-accent', '--syn-keyword']);
    expect(sameColor('--ed-bg', tokens)).toEqual(['--dc-bg-surface', '--dc-bg-panel']);
    expect(sameColor('--dc-danger', tokens)).toEqual([]);
  });

  it('knows who changes along by a link, also through others', () => {
    const group = new Set(['--dc-bg-surface']);
    expect(follows('--ed-bg', group, TOKENS)).toBe(true);
    expect(follows('--dc-bg-surface', group, TOKENS)).toBe(false);
    expect(follows('--dc-text', group, TOKENS)).toBe(false);
  });
});

describe('contrast', () => {
  it('lists the pairs of a color, calculated on resolved values', () => {
    const pairs = pairsOf('--ed-text', TOKENS);
    expect(pairs.some((p) => p.pair.bg === '--ed-bg' && p.ok)).toBe(true);
    expect(pairs.every((p) => [p.pair.fg, p.pair.bg].includes('--ed-text'))).toBe(true);
  });
});
