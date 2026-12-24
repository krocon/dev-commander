/** Small color helpers for user themes, the live color editor, and WCAG contrast. No DOM. */
export interface Rgba {
  /** 0-255 */
  readonly r: number;
  readonly g: number;
  readonly b: number;
  /** 0-1 */
  readonly a: number;
}

export const WHITE: Rgba = { r: 255, g: 255, b: 255, a: 1 };

const clamp = (v: number, lo: number, hi: number): number => Math.min(hi, Math.max(lo, v));
const CHANNEL = /^(\d+\.?\d*|\.\d+)%?$/;

/** Reads `#rgb[a]`, `#rrggbb[aa]`, `rgb()/rgba()` (comma or space syntax), `color(srgb ...)`, and `transparent`. */
export function parseColor(input: string): Rgba | null {
  const v = input.trim().toLowerCase();
  if (v === 'transparent') {
    return { r: 0, g: 0, b: 0, a: 0 };
  }
  const hex = /^#([0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/.exec(v);
  if (hex) {
    const digits = hex[1].length <= 4 ? [...hex[1]].map((c) => c + c).join('') : hex[1];
    const at = (i: number): number => parseInt(digits.slice(i, i + 2), 16);
    return { r: at(0), g: at(2), b: at(4), a: digits.length === 8 ? at(6) / 255 : 1 };
  }
  // what browsers report for a computed `color-mix()`: channels 0-1
  const mixed = /^color\(srgb ([^)]*)\)$/.exec(v);
  const fn = mixed ?? /^rgba?\(([^()]*)\)$/.exec(v);
  if (!fn) {
    return null;
  }
  const slash = fn[1].split('/');
  if (slash.length > 2) {
    return null;
  }
  const commas = fn[1].includes(',');
  if (commas && slash.length === 2) {
    return null;
  }
  let parts = commas ? slash[0].split(',').map((p) => p.trim()) : slash[0].trim().split(/\s+/);
  let alpha = slash[1]?.trim();
  if (commas && parts.length === 4) {
    alpha = parts[3];
    parts = parts.slice(0, 3);
  }
  if (parts.length !== 3 || !parts.every((p) => CHANNEL.test(p))) {
    return null;
  }
  if (alpha !== undefined && !CHANNEL.test(alpha)) {
    return null;
  }
  const scale = mixed ? 255 : 1;
  const [r, g, b] = parts.map((p) =>
    clamp(
      Math.round(p.endsWith('%') ? (parseFloat(p) * 255) / 100 : parseFloat(p) * scale),
      0,
      255,
    ),
  );
  const a =
    alpha === undefined ? 1 : alpha.endsWith('%') ? parseFloat(alpha) / 100 : parseFloat(alpha);
  return { r, g, b, a: clamp(a, 0, 1) };
}

/** `fg` painted over an opaque `bg`. */
export function blend(fg: Rgba, bg: Rgba): Rgba {
  const mix = (f: number, b: number): number => Math.round(f * fg.a + b * (1 - fg.a));
  return { r: mix(fg.r, bg.r), g: mix(fg.g, bg.g), b: mix(fg.b, bg.b), a: 1 };
}

/** CSS `color-mix(in srgb, first share%, second)`; channels are weighted by their alpha. */
export function mixColors(first: Rgba, share: number, second: Rgba): Rgba {
  const p = share / 100;
  const a = first.a * p + second.a * (1 - p);
  if (a === 0) {
    return { r: 0, g: 0, b: 0, a: 0 };
  }
  const mix = (x: number, y: number): number =>
    Math.round((x * first.a * p + y * second.a * (1 - p)) / a);
  return {
    r: mix(first.r, second.r),
    g: mix(first.g, second.g),
    b: mix(first.b, second.b),
    a: Math.round(a * 1000) / 1000,
  };
}

/** WCAG 2 relative luminance of an opaque color. */
export function luminance(c: Rgba): number {
  const lin = (v: number): number => {
    const s = v / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b);
}

/** Contrast (1-21) of `fg` on `bg`; a translucent `bg` is painted on `base` first. */
export function contrastRatio(fg: Rgba, bg: Rgba, base: Rgba = WHITE): number {
  const back = bg.a < 1 ? blend(bg, base.a < 1 ? blend(base, WHITE) : base) : bg;
  const front = fg.a < 1 ? blend(fg, back) : fg;
  const [l1, l2] = [luminance(front), luminance(back)];
  return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
}

/** `#rrggbb`, alpha dropped. */
export function toHex(c: Rgba): string {
  return `#${[c.r, c.g, c.b].map((v) => v.toString(16).padStart(2, '0')).join('')}`;
}

/** `#rrggbb`, or `rgb(r g b / a)` for a translucent color. */
export function formatColor(c: Rgba): string {
  const a = Math.round(c.a * 1000) / 1000;
  return a >= 1 ? toHex(c) : `rgb(${c.r} ${c.g} ${c.b} / ${a})`;
}

export function sameRgba(a: Rgba, b: Rgba): boolean {
  return a.r === b.r && a.g === b.g && a.b === b.b && Math.abs(a.a - b.a) < 0.005;
}
