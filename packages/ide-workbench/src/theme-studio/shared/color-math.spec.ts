import { Rgba, formatColor, isThemeColorValue, parseColor, toHex } from '@dev-commander/ui-kit';
import cases from './color-math.cases.json';
import {
  editorColor,
  fromHsl,
  fromHsv,
  hslToRgb,
  hsvToRgb,
  parseUserColor,
  rgbToHsl,
  rgbToHsv,
} from './color-math';

const rgb = (hex: string) => parseColor(hex)!;

describe('color maths', () => {
  it('calculates hue, saturation, value and lightness', () => {
    for (const [hex, h, s, v] of cases.hsv as [string, number, number, number][]) {
      const c = rgbToHsv(rgb(hex));
      expect(c.h, hex).toBeCloseTo(h, 0);
      expect(c.s, hex).toBeCloseTo(s, 2);
      expect(c.v, hex).toBeCloseTo(v, 2);
    }
    for (const [hex, h, s, l] of cases.hsl as [string, number, number, number][]) {
      const c = rgbToHsl(rgb(hex));
      expect(c.h, hex).toBeCloseTo(h, 0);
      expect(c.s, hex).toBeCloseTo(s, 1);
      expect(c.l, hex).toBeCloseTo(l, 2);
    }
  });

  it('gives every color back', () => {
    for (let i = 0; i < 400; i++) {
      const c = { r: (i * 37) % 256, g: (i * 91) % 256, b: (i * 151) % 256, a: 1 };
      expect(toHex(hsvToRgb(rgbToHsv(c)))).toBe(toHex(c));
      expect(toHex(hslToRgb(rgbToHsl(c)))).toBe(toHex(c));
    }
  });

  it('writes what the app stores', () => {
    for (const [[r, g, b, a], text] of cases.format as [number[], string][]) {
      expect(formatColor({ r, g, b, a })).toBe(text);
      expect(isThemeColorValue(text)).toBe(true);
    }
  });

  it('reads what people type', () => {
    for (const [text, value] of cases.parse) {
      const c = parseUserColor(text);
      expect(c && formatColor(c), text).toBe(value);
    }
    for (const text of cases.refuse) {
      expect(parseUserColor(text), text).toBeNull();
    }
  });
});

describe('editorColor', () => {
  it('keeps saturation and hue of HSL on the way to black and white and back', () => {
    const start = editorColor(rgb('#2f6fde'));
    let c = start;
    for (const l of [0, 0.03, 1, 0.5]) {
      c = fromHsl({ ...c.hsl, l }, 1);
    }
    c = fromHsl({ ...c.hsl, l: start.hsl.l }, 1);
    expect(formatColor(hsvToRgb(c.hsv, c.a))).toBe('#2f6fde');
  });

  it('converts between both without going through bytes', () => {
    const c = fromHsl({ h: 200, s: 0.123, l: 0.1234 }, 0.5);
    expect(fromHsv(c.hsv, 0.5, c).hsl.s).toBeCloseTo(0.123, 10);
    expect(fromHsv(c.hsv, 0.5, c).hsl.l).toBeCloseTo(0.1234, 10);
    expect(c.a).toBe(0.5);
    // grey has a hue as soon as someone gives it one
    expect(fromHsl({ h: 77, s: 0, l: 0.5 }, 1).hsv.h).toBe(77);
  });

  it('keeps hue and saturation where the color itself has none', () => {
    const blue = editorColor(rgb('#0000ff'));
    const grey = editorColor(rgb('#808080'), blue);
    expect(grey.hsv).toMatchObject({ h: 240, s: 0 });
    const black = editorColor(rgb('#000000'), fromHsv({ h: 200, s: 0.7, v: 0.5 }, 1));
    expect(black.hsv).toEqual({ h: 200, s: 0.7, v: 0 });
  });

  it('keeps the exact position of a slider that means the same color', () => {
    const exact = fromHsv({ h: 240.4, s: 0.503, v: 0.5 }, 0.5);
    const c: Rgba = hsvToRgb(exact.hsv, 0.5);
    expect(editorColor(c, exact)).toBe(exact);
    expect(editorColor({ ...c, a: 0.7 }, exact).a).toBe(0.7);
    expect(editorColor(rgb('#ff0000'), exact).hsv).toEqual({ h: 0, s: 1, v: 1 });
  });
});
