import table from '../../../../crates/dc-core/testdata/theme-colors.json';
import { contrastRatio, formatColor, mixColors, parseColor } from './color';
import {
  cleanTokens,
  isThemeColorValue,
  isThemeTokenName,
  linkOf,
  refsOf,
  resolveColor,
} from './theme-values';

describe('theme values', () => {
  it('follow the table shared with Rust', () => {
    for (const value of table.good) {
      expect(isThemeColorValue(value), value).toBe(true);
    }
    for (const value of table.bad) {
      expect(isThemeColorValue(value), JSON.stringify(value)).toBe(false);
    }
    for (const name of table.goodTokens) {
      expect(isThemeTokenName(name), name).toBe(true);
    }
    for (const name of table.badTokens) {
      expect(isThemeTokenName(name), JSON.stringify(name)).toBe(false);
    }
    expect(isThemeColorValue('#fff' + ' '.repeat(200))).toBe(false);
    expect(cleanTokens({ '--dc-accent': ' #fff ', '--dc-text': 'url(x)', '--x': '#fff' })).toEqual({
      '--dc-accent': '#fff',
    });
  });

  it('resolve links and mixes, and stop at a loop', () => {
    const tokens = {
      '--dc-accent': '#ff0000',
      '--ed-match-fg': 'var(--dc-accent)',
      '--ed-match-bg': 'color-mix(in srgb, var(--ed-match-fg) 25%, transparent)',
      '--dc-text': 'var(--dc-text-muted)',
      '--dc-text-muted': 'color-mix(in srgb, var(--dc-text) 50%, #000)',
      '--dc-border': 'var(--dc-gone)',
    };
    expect(resolveColor('--ed-match-fg', tokens)).toEqual({ r: 255, g: 0, b: 0, a: 1 });
    expect(resolveColor('--ed-match-bg', tokens)).toEqual({ r: 255, g: 0, b: 0, a: 0.25 });
    expect(resolveColor('--dc-text', tokens)).toBeNull();
    expect(resolveColor('--dc-border', tokens)).toBeNull();
    expect(resolveColor('--dc-danger', tokens)).toBeNull();
    expect(linkOf(tokens['--ed-match-fg'])).toBe('--dc-accent');
    expect(linkOf(tokens['--ed-match-bg'])).toBeNull();
    expect(refsOf(tokens['--ed-match-bg'])).toEqual(['--ed-match-fg']);
  });

  it('read, mix, compare, and write colors', () => {
    expect(parseColor('color(srgb 1 0.5 0 / 0.25)')).toEqual({ r: 255, g: 128, b: 0, a: 0.25 });
    expect(parseColor('#8000')).toEqual({ r: 136, g: 0, b: 0, a: 0 });
    expect(formatColor({ r: 1, g: 2, b: 3, a: 1 })).toBe('#010203');
    expect(formatColor({ r: 1, g: 2, b: 3, a: 0.5 })).toBe('rgb(1 2 3 / 0.5)');
    const [white, black] = [parseColor('#fff'), parseColor('#000')];
    expect(contrastRatio(white!, black!)).toBeCloseTo(21);
    expect(mixColors(white!, 50, black!)).toEqual({ r: 128, g: 128, b: 128, a: 1 });
  });
});
