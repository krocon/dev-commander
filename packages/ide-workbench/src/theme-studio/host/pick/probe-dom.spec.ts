import { realProbeDom, removeProbe } from './probe-dom';
import { STILL_CSS, markerCss } from './token-probe';

const TOKENS = ['--dc-bg-canvas', '--dc-text', '--dc-border'];

describe('realProbeDom', () => {
  const root = document.documentElement;
  let el: HTMLElement;

  beforeEach(() => {
    document.body.innerHTML = '<div class="row"><span class="name">docs</span> </div>';
    el = document.querySelector('.name')!;
    root.style.setProperty('--dc-bg-canvas', '#123456');
  });
  afterEach(() => {
    root.removeAttribute('style');
    removeProbe(document);
  });

  const sheets = () =>
    [...document.querySelectorAll<HTMLStyleElement>('style.dc-probe')].map((style) => ({
      css: style.textContent ?? '',
      on: !style.sheet!.disabled,
    }));

  it('stops transitions as long as the pointer is on: none may start from a marker', () => {
    const dom = realProbeDom(document, TOKENS);
    dom.withMarkers(() => 1);
    const on = sheets().filter((sheet) => sheet.on && sheet.css);
    expect(on.map((sheet) => sheet.css)).toEqual([STILL_CSS]);
    // no animation: it would start anew after every look
    expect(STILL_CSS).not.toContain('animation');
  });

  it('marks all tokens for one read and leaves the page as it was', () => {
    const dom = realProbeDom(document, TOKENS);
    const before = root.outerHTML.replace(document.head.outerHTML, '');
    const during = dom.withMarkers(() => [sheets(), root.getAttributeNames()] as const);
    expect(during[0].filter((sheet) => sheet.on).map((sheet) => sheet.css)).toContain(
      markerCss(TOKENS),
    );
    expect(during[1]).toEqual(root.getAttributeNames());
    expect(() =>
      dom.withMarkers(() => {
        throw new Error('x');
      }),
    ).toThrow('x');
    expect(sheets().find((sheet) => sheet.css === markerCss(TOKENS))!.on).toBe(false);
    expect(root.outerHTML.replace(document.head.outerHTML, '')).toBe(before);
    removeProbe(document);
    expect(sheets()).toEqual([]);
  });

  it('marks some tokens, also after an error, and never the ones of the user', () => {
    const dom = realProbeDom(document, TOKENS);
    const some = [TOKENS[0], TOKENS[2]];
    expect(
      dom.withSubset(
        some,
        () =>
          sheets()
            .filter((s) => s.on)
            .at(-1)!.css,
      ),
    ).toBe(markerCss(some, TOKENS));
    expect(() =>
      dom.withSubset(TOKENS, () => {
        throw new Error('x');
      }),
    ).toThrow('x');
    expect(sheets().filter((s) => s.on && s.css)).toHaveLength(1);
    expect(root.style.getPropertyValue(TOKENS[0])).toBe('#123456');
  });

  it('finds the drawing of an icon from its parts and from its button', () => {
    document.body.innerHTML =
      '<button><dc-icon><svg><path /></svg></dc-icon></button><svg><circle /></svg>';
    const dom = realProbeDom(document, TOKENS);
    const drawing = document.querySelector('dc-icon svg');
    for (const selector of ['path', 'dc-icon svg', 'dc-icon', 'button']) {
      expect(dom.iconOf(document.querySelector(selector)!, 0, 0), selector).toBe(drawing);
    }
    expect(dom.iconOf(document.querySelector('circle')!, 0, 0)).toBeNull();

    // next to a label only where the icon is, as icons are no target of the mouse here
    const button = document.querySelector('button')!;
    button.append('Save');
    drawing!.getBoundingClientRect = () => new DOMRect(10, 10, 16, 16);
    expect(dom.iconOf(button, 40, 18)).toBeNull();
    expect(dom.iconOf(button, 18, 18)).toBe(drawing);
  });

  it('knows the own text of an element, not that of its children', () => {
    const dom = realProbeDom(document, TOKENS);
    expect(dom.hasText(el)).toBe(true);
    expect(dom.hasText(el.parentElement!)).toBe(false);
    const field = document.createElement('input');
    expect(dom.hasText(field)).toBe(false);
    field.placeholder = 'Search';
    expect(dom.hasText(field)).toBe(true);
  });

  it('finds the bar of a scrolling area, but takes no border for one', () => {
    const dom = realProbeDom(document, TOKENS);
    const box = (client: number, overflow: string) => {
      const d = document.createElement('div');
      d.style.overflowY = overflow;
      document.body.append(d);
      d.getBoundingClientRect = () => new DOMRect(0, 0, 100, 100);
      Object.defineProperties(d, {
        clientWidth: { value: client },
        clientHeight: { value: 100 },
      });
      return d;
    };
    expect(dom.inScrollbar(box(88, 'auto'), 95, 50)).toBe(true);
    expect(dom.inScrollbar(box(88, 'auto'), 50, 50)).toBe(false);
    expect(dom.inScrollbar(box(98, 'auto'), 99, 50)).toBe(false);
    expect(dom.inScrollbar(box(88, 'hidden'), 95, 50)).toBe(false);
  });
});
