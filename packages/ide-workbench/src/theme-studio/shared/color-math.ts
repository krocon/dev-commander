import { Rgba, formatColor, parseColor } from '@dev-commander/ui-kit';

/** Color spaces and notations of the color editor. Pure. */

/** `h` 0-360, `s`/`v` 0-1. */
export interface Hsv {
  readonly h: number;
  readonly s: number;
  readonly v: number;
}
/** `h` 0-360, `s`/`l` 0-1. */
export interface Hsl {
  readonly h: number;
  readonly s: number;
  readonly l: number;
}

const byte = (v: number) => Math.min(255, Math.max(0, Math.round(v * 255)));

function hueOf(c: Rgba, max: number, d: number): number {
  if (d === 0) {
    return 0;
  }
  const [r, g, b] = [c.r / 255, c.g / 255, c.b / 255];
  const h = max === r ? (g - b) / d : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return (((h * 60) % 360) + 360) % 360;
}

function range(c: Rgba): { max: number; min: number } {
  return { max: Math.max(c.r, c.g, c.b) / 255, min: Math.min(c.r, c.g, c.b) / 255 };
}

export function rgbToHsv(c: Rgba): Hsv {
  const { max, min } = range(c);
  const d = max - min;
  return { h: hueOf(c, max, d), s: max === 0 ? 0 : d / max, v: max };
}

export function hsvToRgb({ h, s, v }: Hsv, a = 1): Rgba {
  const f = (n: number) => {
    const k = (n + h / 60) % 6;
    return byte(v - v * s * Math.max(0, Math.min(k, 4 - k, 1)));
  };
  return { r: f(5), g: f(3), b: f(1), a };
}

export function rgbToHsl(c: Rgba): Hsl {
  const { max, min } = range(c);
  const d = max - min;
  const l = (max + min) / 2;
  return { h: hueOf(c, max, d), s: d === 0 ? 0 : d / (1 - Math.abs(2 * l - 1)), l };
}

export function hslToRgb({ h, s, l }: Hsl, a = 1): Rgba {
  const f = (n: number) => {
    const k = (n + h / 30) % 12;
    return byte(l - s * Math.min(l, 1 - l) * Math.max(-1, Math.min(k - 3, 9 - k, 1)));
  };
  return { r: f(0), g: f(8), b: f(4), a };
}

const HSL = /^hsla?\(\s*([^\s,/]+)[\s,]+([^\s,/]+)[\s,]+([^\s,/]+)(?:\s*[,/]\s*([^\s,/]+))?\s*\)$/i;
const NUMBER = /^[-+]?(\d+\.?\d*|\.\d+)$/;

function part(text: string | undefined, unit: string): number | null {
  const n = text?.toLowerCase().endsWith(unit) ? text.slice(0, -unit.length) : text;
  return n !== undefined && NUMBER.test(n) ? Number(n) : null;
}

/** What people type: hex with or without `#`, `rgb()`, `hsl()`. No names, no `var()`. */
export function parseUserColor(text: string): Rgba | null {
  const t = text.trim();
  const known = parseColor(t) ?? (/^[0-9a-f]+$/i.test(t) ? parseColor(`#${t}`) : null);
  if (known) {
    return known;
  }
  const m = HSL.exec(t);
  const [h, s, l] = [part(m?.[1], 'deg'), part(m?.[2], '%'), part(m?.[3], '%')];
  if (!m || h === null || s === null || l === null) {
    return null;
  }
  const alpha = m[4] === undefined ? 1 : part(m[4], '%');
  if (alpha === null) {
    return null;
  }
  const unit = (v: number) => Math.min(1, Math.max(0, v));
  return hslToRgb(
    { h: ((h % 360) + 360) % 360, s: unit(s / 100), l: unit(l / 100) },
    unit(m[4]?.endsWith('%') ? alpha / 100 : alpha),
  );
}

/**
 * A color as the editor holds it: finer than what is stored, and in both spaces - each
 * remembers what the color itself loses (the hue of grey, the saturation of black).
 */
export interface EditorColor {
  readonly hsv: Hsv;
  readonly hsl: Hsl;
  readonly a: number;
}

export function fromHsv(hsv: Hsv, a: number, previous?: EditorColor): EditorColor {
  const l = hsv.v * (1 - hsv.s / 2);
  const room = Math.min(l, 1 - l);
  return {
    hsv,
    a,
    hsl: { h: hsv.h, s: room > 0 ? (hsv.v - l) / room : (previous?.hsl.s ?? 0), l },
  };
}

export function fromHsl(hsl: Hsl, a: number, previous?: EditorColor): EditorColor {
  const v = hsl.l + hsl.s * Math.min(hsl.l, 1 - hsl.l);
  const s = v > 0 ? 2 * (1 - hsl.l / v) : (previous?.hsv.s ?? 0);
  return { hsl, a, hsv: { h: hsl.h, s, v } };
}

/**
 * The editor's state for a stored or typed color: grey keeps the hue, black hue and
 * saturation of `previous`, and as long as the color is the same the sliders do not jump
 * by rounding.
 */
export function editorColor(c: Rgba, previous?: EditorColor): EditorColor {
  if (previous && formatColor(hsvToRgb(previous.hsv, previous.a)) === formatColor(c)) {
    return previous;
  }
  const hsv = rgbToHsv(c);
  const known = previous?.hsv ?? hsv;
  return fromHsv(
    { h: hsv.s === 0 ? known.h : hsv.h, s: hsv.v === 0 ? known.s : hsv.s, v: hsv.v },
    c.a,
    previous,
  );
}
