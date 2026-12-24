import { THEMES_CSS } from '../testing/themes-css';
import { BUILTIN_THEMES } from '../themes';
import { isThemeColorValue, isThemeTokenName, resolveColor } from './theme-values';
import { readStylesheetTokens } from './read-tokens';
import { THEME_TOKENS, checkContrast } from './tokens';

function withStylesheet<T>(text: string, run: () => T): T {
  const style = document.createElement('style');
  style.textContent = text;
  document.head.appendChild(style);
  try {
    return run();
  } finally {
    style.remove();
  }
}

describe('theme tokens', () => {
  const root = document.documentElement;
  const names = (): string[] => THEME_TOKENS.map((token) => token.name).sort();

  afterEach(() => {
    for (const { name } of Array.from(root.attributes)) {
      if (name.startsWith('data-')) {
        root.removeAttribute(name);
      }
    }
  });

  it('are the colors of themes.css', () => {
    const tokens = withStylesheet(THEMES_CSS, () => readStylesheetTokens(document));
    expect(new Set(names()).size).toBe(names().length);
    expect(names().every(isThemeTokenName)).toBe(true);
    expect(Object.keys(tokens).sort()).toEqual(names());
    // and no color of `:root` is missing in the list
    const defaults = THEMES_CSS.slice(0, THEMES_CSS.indexOf('/* Compact Mode */'));
    const inCss = [...defaults.matchAll(/^ {2}(--[a-z0-9-]+):/gm)].map((m) => m[1]);
    expect(inCss.filter(isThemeTokenName).sort()).toEqual(names());
  });

  it('can be read for every built-in theme, without what the accessibility settings add', () => {
    withStylesheet(THEMES_CSS, () => {
      for (const theme of BUILTIN_THEMES) {
        root.setAttribute('data-dc-theme', theme.id);
        root.setAttribute('data-dc-theme-mode', theme.mode);
        root.setAttribute('data-ed-scheme', theme.id);
        root.setAttribute('data-ed-scheme-mode', theme.mode);
        const plain = readStylesheetTokens(document);
        expect(Object.keys(plain).sort(), theme.id).toEqual(names());
        for (const [name, value] of Object.entries(plain)) {
          expect(isThemeColorValue(value), `${theme.id} ${name}: ${value}`).toBe(true);
          expect(resolveColor(name, plain), `${theme.id} ${name}: ${value}`).not.toBeNull();
        }
        for (const name of ['cvd', 'alt-toolwindow', 'contrast-scrollbars']) {
          root.setAttribute(`data-dc-${name}`, 'true');
        }
        root.setAttribute('data-dc-vcs-file-colors', 'false');
        expect(readStylesheetTokens(document), theme.id).toEqual(plain);
        for (const name of ['cvd', 'alt-toolwindow', 'contrast-scrollbars', 'vcs-file-colors']) {
          root.removeAttribute(`data-dc-${name}`);
        }
      }
    });
  });

  it('reads the later and the more specific rule, keeps links', () => {
    root.setAttribute('data-dc-theme', 'x');
    const tokens = withStylesheet(
      `:root[data-dc-theme='x']{--dc-text:#111111}
       :root{--dc-text:#222222;--dc-border:#333333;--dc-accent:red;--dc-radius-sm:4px;--ed-x:#fff}
       :root{--dc-border:var(--dc-text)}
       :root[data-dc-theme='y']{--dc-border:#444444}
       @media (forced-colors: active){:root{--dc-border:#555555}}`,
      () => readStylesheetTokens(document),
    );
    expect(tokens).toEqual({ '--dc-text': '#111111', '--dc-border': 'var(--dc-text)' });
  });

  it('meets the listed contrasts in the default themes, and says when a color is unreadable', () => {
    withStylesheet(THEMES_CSS, () => {
      for (const [id, mode] of [
        ['islands-light', 'light'],
        ['islands-dark', 'dark'],
      ]) {
        root.setAttribute('data-dc-theme', id);
        root.setAttribute('data-dc-theme-mode', mode);
        root.setAttribute('data-ed-scheme', id);
        root.setAttribute('data-ed-scheme-mode', mode);
        const low = checkContrast(readStylesheetTokens(document)).filter((result) => !result.ok);
        expect(low.map(({ pair, ratio }) => `${id} ${pair.fg} ${pair.bg} ${ratio}`)).toEqual([]);
      }
    });
    expect(checkContrast({})[0]).toMatchObject({ ratio: null, ok: false });
  });
});
