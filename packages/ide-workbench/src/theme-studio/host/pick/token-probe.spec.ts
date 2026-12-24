import { parseColor } from '@dev-commander/ui-kit';
import {
  colorsIn,
  markerCss,
  markerOf,
  ProbeDom,
  probeAt,
  ProbeCache,
  SCROLLBAR_TOKENS,
  tokenOfMarker,
} from './token-probe';

const TOKENS = [
  '--dc-bg-canvas',
  '--dc-bg-surface',
  '--dc-text',
  '--dc-bg-selected',
  '--dc-border',
  '--dc-text-muted',
  '--dc-accent',
  '--dc-collab-1',
];

/** A color of a style: a token, a literal, or a mix of tokens. */
type Paint = `--${string}` | `#${string}` | `rgb${string}` | readonly [string, string];

interface Node {
  readonly name: string;
  readonly at?: readonly [number, number, number, number];
  readonly css?: Readonly<Record<string, Paint | string>>;
  readonly text?: boolean;
  readonly svg?: boolean;
  readonly icon?: boolean;
  readonly attr?: string;
  readonly scrollbar?: boolean;
}

const REAL: Record<string, string> = {
  '--dc-bg-canvas': 'rgb(10, 10, 10)',
  '--dc-bg-surface': 'rgb(0, 0, 170)',
  '--dc-text': 'rgb(255, 255, 255)',
  '--dc-bg-selected': 'rgba(255, 255, 0, 0.2)',
  '--dc-border': 'rgb(80, 80, 80)',
  '--dc-text-muted': 'rgb(1, 2, 3)',
  '--dc-accent': 'rgb(4, 5, 6)',
  '--dc-collab-1': 'rgb(7, 8, 9)',
};

/** `chain`: the element under the pointer first, then its parents. */
function fakeDom(chain: readonly Node[], over: readonly Node[] = []) {
  let marked: readonly string[] = [];
  const nodes = new Map<Element, Node>();
  const make = (n: Node) => {
    const el = document.createElement('div');
    nodes.set(el, n);
    return el;
  };
  const els = chain.map(make);
  const above = over.map(make);
  const log = { marks: 0, bisects: 0 };
  const color = (token: string) =>
    marked.includes(token) ? markerOf(TOKENS.indexOf(token)) : REAL[token];
  const paint = (p: Paint | string | undefined): string => {
    if (Array.isArray(p)) {
      const [a, b] = (p as readonly string[]).map((t) => parseColor(color(t))!);
      const m = (k: 'r' | 'g' | 'b') => (a[k] + b[k]) / 2 / 255;
      return `color(srgb ${m('r')} ${m('g')} ${m('b')})`;
    }
    return typeof p === 'string' && p.startsWith('--') ? color(p) : ((p as string) ?? '');
  };
  const dom: ProbeDom = {
    elementsFromPoint: () => [...above, ...els],
    parent: (el) => els[els.indexOf(el as HTMLDivElement) + 1] ?? null,
    style: (el, prop, pseudo) => {
      const css = nodes.get(el)!.css ?? {};
      const key = pseudo ? `${pseudo} ${prop}` : prop;
      const defaults: Record<string, string> = {
        color: 'rgb(255, 255, 255)',
        'background-color': 'rgba(0, 0, 0, 0)',
        content: 'none',
        fill: 'none',
        stroke: 'none',
      };
      return paint(css[key] ?? (prop.startsWith('--') ? prop : defaults[prop]));
    },
    rect: (el) => {
      const [left, top, right, bottom] = nodes.get(el)!.at ?? [0, 0, 100, 100];
      return { left, top, right, bottom };
    },
    hasTextAt: (el) => nodes.get(el)!.text === true,
    hasText: (el) => nodes.get(el)!.text !== undefined,
    attr: (el, name) => (name === 'data-theme-tokens' ? (nodes.get(el)!.attr ?? null) : null),
    signature: (el) => nodes.get(el)!.name,
    isSvg: (el) => nodes.get(el)!.svg === true,
    iconOf: (el) => (nodes.get(el)!.icon ? el : null),
    inScrollbar: (el) => nodes.get(el)!.scrollbar === true,
    withMarkers: (read) => {
      log.marks++;
      marked = TOKENS;
      try {
        return read();
      } finally {
        marked = [];
      }
    },
    withSubset: (tokens, read) => {
      log.bisects++;
      marked = tokens;
      try {
        return read();
      } finally {
        marked = [];
      }
    },
  };
  const probe = (x = 50, y = 50) => probeAt(dom, x, y, TOKENS, (el) => above.includes(el as never));
  const rows = (x?: number, y?: number) => probe(x, y)!.items.map((i) => [i.role, i.token]);
  return { dom, els, log, probe, rows, isMarked: () => marked.length > 0 };
}

const border = (token: Paint, side = 'bottom') => ({
  [`border-${side}-width`]: '1px',
  [`border-${side}-style`]: 'solid',
  [`border-${side}-color`]: token,
});

describe('markers', () => {
  const many = Array.from({ length: 300 }, (_, i) => `--color-t${i}`);

  it('lead back to their token in every notation the browsers use', () => {
    for (const i of [0, 135, 199, 200, 299]) {
      const css = markerOf(i);
      expect(tokenOfMarker(css, many)).toEqual({ token: many[i], derived: false });
      const c = parseColor(css)!;
      expect(tokenOfMarker(`rgb(${c.r}, ${c.g}, ${c.b})`, many)?.token).toBe(many[i]);
      expect(tokenOfMarker(`rgba(${c.r}, ${c.g}, ${c.b}, 0.5)`, many)).toEqual({
        token: many[i],
        derived: true,
      });
      const srgb = `color(srgb ${c.r / 255} ${c.g / 255} ${c.b / 255} / 0.35)`;
      expect(tokenOfMarker(srgb, many)).toEqual({ token: many[i], derived: true });
    }
    expect(new Set(many.map((_, i) => markerOf(i))).size).toBe(300);
  });

  it('are not found in ordinary colors', () => {
    for (const css of [
      'rgb(255, 255, 255)',
      'rgb(0, 0, 254)',
      'rgb(201, 9, 254)',
      'rgb(1, 1, 254)',
      'x',
      '',
    ]) {
      expect(tokenOfMarker(css, many), css).toBeNull();
    }
  });

  it('do not add up to a third one when two are mixed half and half', () => {
    const colors = many.slice(0, 140).map((_, i) => parseColor(markerOf(i))!);
    let wrong = 0;
    let pairs = 0;
    for (const a of colors) {
      for (const b of colors) {
        if (a !== b) {
          pairs++;
          const mix = (k: 'r' | 'g' | 'b') => Math.round((a[k] + b[k]) / 2);
          wrong += tokenOfMarker(`rgb(${mix('r')}, ${mix('g')}, ${mix('b')})`, many) ? 1 : 0;
        }
      }
    }
    expect(wrong / pairs).toBeLessThan(0.015);
  });

  it('come as one style sheet, also for some of the tokens', () => {
    expect(markerCss(TOKENS)).toContain(`{--dc-bg-canvas:${markerOf(0)}!important;`);
    expect(markerCss([TOKENS[2]], TOKENS)).toContain(`{${TOKENS[2]}:${markerOf(2)}!important}`);
  });
});

describe('probeAt', () => {
  it('names text and background; what is hit comes first', () => {
    const list: Node = { name: 'list', css: { 'background-color': '--dc-bg-surface' } };
    const cell = (text: boolean): Node => ({
      name: 'cell',
      css: { color: '--dc-text' },
      text,
    });
    expect(fakeDom([cell(true), list]).rows()).toEqual([
      ['text', '--dc-text'],
      ['background', '--dc-bg-surface'],
    ]);
    expect(fakeDom([cell(false), list]).rows()).toEqual([
      ['background', '--dc-bg-surface'],
      ['text', '--dc-text'],
    ]);
  });

  it('gives real colors as values, in our notation', () => {
    const { probe } = fakeDom([
      { name: 'row', css: { 'background-color': '--dc-bg-selected' } },
      { name: 'list', css: { 'background-color': '--dc-bg-surface' } },
    ]);
    const r = probe()!;
    expect(r.items.map((i) => i.value)).toEqual(['rgb(255 255 0 / 0.2)', '#0000aa']);
    expect(r.selected).toBe(0);
  });

  it('goes through translucent layers down to the first opaque one', () => {
    const { rows } = fakeDom([
      { name: 'cell' },
      { name: 'row', css: { 'background-color': '--dc-bg-selected' } },
      { name: 'list', css: { 'background-color': '--dc-bg-surface' } },
      { name: 'window', css: { 'background-color': '--dc-bg-canvas' } },
    ]);
    expect(rows()).toEqual([
      ['background', '--dc-bg-selected'],
      ['background', '--dc-bg-surface'],
    ]);
  });

  it('shows a line close to its edge, else only the own line of the element', () => {
    const own: Node = { name: 'tab', at: [0, 0, 100, 40], css: { ...border('--dc-border') } };
    const outer: Node = {
      name: 'bar',
      at: [0, 0, 300, 60],
      css: { 'background-color': '--dc-bg-canvas', ...border('--dc-accent') },
    };
    // on the line of the bar
    expect(fakeDom([{ name: 'gap', at: [0, 40, 300, 59] }, outer]).rows(150, 59)).toEqual([
      ['border', '--dc-accent'],
      ['background', '--dc-bg-canvas'],
    ]);
    expect(fakeDom([{ name: 'gap', at: [0, 40, 300, 59] }, outer]).rows(150, 55)).toEqual([
      ['background', '--dc-bg-canvas'],
      ['border', '--dc-accent'],
    ]);
    expect(fakeDom([{ name: 'gap' }, outer]).rows(150, 20)).toEqual([
      ['background', '--dc-bg-canvas'],
    ]);
    // the element's own line is offered from anywhere in it
    expect(fakeDom([own, outer]).rows(50, 10)).toEqual([
      ['background', '--dc-bg-canvas'],
      ['border', '--dc-border'],
    ]);
  });

  it('knows icons, focus rings and shapes of a drawing', () => {
    const icon: Node = {
      name: 'icon',
      css: { '::before content': '"\\f07b"', '::before color': '--dc-text-muted' },
    };
    const panel: Node = {
      name: 'panel',
      css: {
        'background-color': '--dc-bg-canvas',
        'outline-style': 'solid',
        'outline-width': '2px',
        'outline-color': '--dc-accent',
      },
    };
    expect(fakeDom([icon, panel]).rows()).toEqual([
      ['icon', '--dc-text-muted'],
      ['background', '--dc-bg-canvas'],
    ]);
    expect(fakeDom([panel]).rows()).toEqual([
      ['background', '--dc-bg-canvas'],
      ['outline', '--dc-accent'],
    ]);
    const shape: Node = { name: 'arc', svg: true, css: { fill: '--dc-collab-1' } };
    expect(fakeDom([shape, panel]).rows()[0]).toEqual(['fill', '--dc-collab-1']);
  });

  it('a drawn icon is an icon, not a contour', () => {
    const icon: Node = {
      name: 'path',
      svg: true,
      icon: true,
      css: { color: '--dc-text-muted', stroke: '--dc-text-muted', fill: '--dc-collab-1' },
    };
    const bar: Node = { name: 'bar', css: { 'background-color': '--dc-bg-canvas' } };
    expect(fakeDom([icon, bar]).rows()).toEqual([
      ['icon', '--dc-text-muted'],
      ['background', '--dc-bg-canvas'],
      ['fill', '--dc-collab-1'],
    ]);
  });

  it('a keycap on a button comes after the button itself', () => {
    const button: Node = {
      name: 'button',
      text: false,
      css: {
        color: '--dc-text',
        'background-color': '--dc-bg-canvas',
        '::after content': '"↩"',
        '::after color': '--dc-text-muted',
        '::after background-color': '--dc-border',
      },
    };
    expect(
      fakeDom([button])
        .rows()
        .map((r) => r[1]),
    ).toEqual(['--dc-bg-canvas', '--dc-text', '--dc-text-muted', '--dc-border']);
  });

  it('reports what an area declares (colors set by scripts), without doubles', () => {
    const { probe } = fakeDom([
      { name: 'span', text: true, css: { color: 'rgb(9, 9, 9)' } },
      {
        name: 'screen',
        attr: '--dc-bg-surface --dc-text --color-unknown',
        css: { 'background-color': '--dc-bg-surface' },
      },
      { name: 'window', css: { 'background-color': '--dc-bg-canvas' } },
    ]);
    expect(probe()!.items).toEqual([
      { role: 'background', token: '--dc-bg-surface', value: '#0000aa', mixed: false },
      { role: 'declared', token: '--dc-text', value: '#ffffff', mixed: false },
    ]);
  });

  it('finds the declaration also behind a background that a script painted (xterm)', () => {
    const { rows } = fakeDom([
      { name: 'viewport', css: { 'background-color': '#000080' } },
      { name: 'screen', attr: '--dc-text --dc-bg-surface' },
      { name: 'window', css: { 'background-color': '--dc-bg-canvas' } },
    ]);
    expect(rows()).toEqual([
      ['declared', '--dc-text'],
      ['declared', '--dc-bg-surface'],
    ]);
  });

  it('what the element itself declares comes first (a shape of the usage chart)', () => {
    const shape: Node = {
      name: 'arc',
      svg: true,
      attr: '--dc-collab-1',
      css: { fill: 'rgb(9, 9, 9)', stroke: '--dc-bg-surface' },
    };
    expect(
      fakeDom([shape, { name: 'w', css: { 'background-color': '--dc-bg-canvas' } }]).rows(),
    ).toEqual([
      ['declared', '--dc-collab-1'],
      ['stroke', '--dc-bg-surface'],
      ['background', '--dc-bg-canvas'],
    ]);
  });

  it('the eyedropper gets the painted color of such a shape, on top', () => {
    const shape: Node = {
      name: 'slice',
      svg: true,
      attr: '--dc-collab-1',
      css: { fill: 'rgb(9, 9, 9)' },
    };
    const { dom } = fakeDom([shape, { name: 'w', css: { 'background-color': '--dc-bg-canvas' } }]);
    const items = probeAt(dom, 50, 50, TOKENS, () => false, new WeakMap(), true)!.items;
    expect(items.map((i) => [i.role, i.value])).toEqual([
      ['fill', '#090909'],
      ['background', expect.any(String)],
      ['declared', expect.any(String)],
    ]);
  });

  it('finds colors in shadows, gradients and check marks - only those of the scheme', () => {
    const row: Node = {
      name: 'row',
      css: {
        'box-shadow': '--dc-border',
        'background-image': '--dc-collab-1',
        'background-color': '--dc-bg-surface',
      },
    };
    expect(fakeDom([row]).rows()).toEqual([
      ['background', '--dc-bg-surface'],
      ['background', '--dc-collab-1'],
      ['border', '--dc-border'],
    ]);
    const plain: Node = {
      name: 'popup',
      css: {
        'box-shadow': 'rgba(0, 0, 0, 0.2) 0px 4px 16px 0px',
        'background-color': '--dc-bg-canvas',
      },
    };
    expect(fakeDom([plain]).rows()).toEqual([['background', '--dc-bg-canvas']]);
    expect(colorsIn('rgb(1, 2, 3) 0px 1px, color(srgb 0 0 1 / 0.5) 0px, none')).toEqual([
      'rgb(1, 2, 3)',
      'color(srgb 0 0 1 / 0.5)',
    ]);
  });

  it('in a scroll bar names its colors only', () => {
    const { dom } = fakeDom([{ name: 'list', scrollbar: true }]);
    const tokens = [...TOKENS, ...SCROLLBAR_TOKENS];
    const real = dom.style;
    const items = probeAt(
      { ...dom, style: (el, p, s) => (SCROLLBAR_TOKENS.includes(p) ? '#123456' : real(el, p, s)) },
      50,
      50,
      tokens,
      () => false,
    )!.items;
    expect(items.map((i) => i.token)).toEqual(SCROLLBAR_TOKENS);
    expect(items.every((i) => i.role === 'declared')).toBe(true);
  });

  it('finds all tokens of a mixed color', () => {
    const { probe, log } = fakeDom([
      { name: 'x', css: { 'background-color': ['--dc-border', '--dc-collab-1'] } },
    ]);
    expect(probe()!.items.map((i) => [i.token, i.mixed])).toEqual([
      ['--dc-border', true],
      ['--dc-collab-1', true],
    ]);
    expect(log.bisects).toBeLessThan(16);
  });

  it('says when a color is not of the scheme', () => {
    const { probe } = fakeDom([
      { name: 'photo', css: { 'background-color': '#102030' } },
      { name: 'window', css: { 'background-color': '--dc-bg-canvas' } },
    ]);
    expect(probe()).toMatchObject({
      items: [{ role: 'background', token: null, value: '#102030', mixed: false }],
      selected: 0,
    });
    const text = fakeDom([
      { name: 'word', text: true, css: { color: '#102030' } },
      { name: 'window', css: { 'background-color': '--dc-bg-canvas' } },
    ]).probe()!;
    expect(text.items[0].token).toBeNull();
    expect(text.selected).toBe(1);
  });

  it('looks through its own overlay and copes with nothing there', () => {
    const page: Node = { name: 'window', css: { 'background-color': '--dc-bg-canvas' } };
    const { rows } = fakeDom([page], [{ name: 'callout', css: { 'background-color': '#fff' } }]);
    expect(rows()).toEqual([['background', '--dc-bg-canvas']]);
    expect(fakeDom([]).probe()).toBeNull();
    // an element without any color or size
    expect(fakeDom([{ name: 'empty', at: [0, 0, 0, 0] }]).probe()).toMatchObject({ items: [] });
  });

  it('does not ask twice while color and classes of the element are the same', () => {
    const node = {
      name: 'x',
      css: { 'background-color': ['--dc-border', '--dc-collab-1'] as const },
    };
    const { dom, log } = fakeDom([node]);
    const cache: ProbeCache = new WeakMap();
    const ask = (d = dom) => probeAt(d, 5, 5, TOKENS, () => false, cache)!.items;
    const first = ask();
    const { marks, bisects } = log;
    expect(ask()).toEqual(first);
    expect(log).toEqual({ marks, bisects });
    // the element became another kind of row
    ask({ ...dom, signature: () => 'y' });
    expect(log.marks).toBe(marks + 1);
  });

  it('never leaves the markers on, also when reading fails', () => {
    const { dom, isMarked } = fakeDom([
      { name: 'window', css: { 'background-color': '--dc-bg-canvas' } },
    ]);
    let calls = 0;
    const broken: ProbeDom = {
      ...dom,
      style: (el, p, s) => {
        if (isMarked() && ++calls > 0) {
          throw new Error('gone');
        }
        return dom.style(el, p, s);
      },
    };
    expect(() => probeAt(broken, 1, 1, TOKENS, () => false)).toThrow('gone');
    expect(isMarked()).toBe(false);
  });
});
