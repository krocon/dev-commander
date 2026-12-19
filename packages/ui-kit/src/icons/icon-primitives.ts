export type DcIconThemeId = 'islands' | 'codicons' | 'material' | 'monochrome-hc';

export type DcToolWindowStripeStyle = 'iconsAndLabels' | 'iconsOnly';

export type DcIconTone =
  | 'default'
  | 'muted'
  | 'accent'
  | 'success'
  | 'warning'
  | 'danger'
  | 'type'
  | 'property'
  | 'function'
  | 'keyword';

export interface DcIconThemeDescriptor {
  readonly id: DcIconThemeId;
  readonly name: string;
  readonly description: string;
}

export const BUILTIN_ICON_THEMES: readonly DcIconThemeDescriptor[] = [
  {
    id: 'islands',
    name: 'Dev Commander Islands',
    description: 'Crisp JetBrains-inspired semantic SVG icons with balanced theme colors',
  },
  {
    id: 'codicons',
    name: 'VS Code Minimal',
    description: 'Technical thin-stroke monochrome UI outlines with subtle file accents',
  },
  {
    id: 'material',
    name: 'Material File Icons',
    description: 'High-contrast vibrant file and folder badges for rapid tree scanning',
  },
  {
    id: 'monochrome-hc',
    name: 'Monochrome High Contrast',
    description: 'Maximum stroke clarity in currentColor for WCAG AAA accessibility',
  },
];

export type SvgPrimitive =
  | {
      readonly kind: 'path';
      readonly d: string;
      readonly fill?: 'currentColor' | 'none';
      readonly stroke?: 'currentColor' | 'none';
      readonly strokeWidth?: number;
      readonly opacity?: number;
    }
  | {
      readonly kind: 'circle';
      readonly cx: number;
      readonly cy: number;
      readonly r: number;
      readonly fill?: 'currentColor' | 'none';
      readonly stroke?: 'currentColor' | 'none';
      readonly strokeWidth?: number;
    }
  | {
      readonly kind: 'rect';
      readonly x: number;
      readonly y: number;
      readonly width: number;
      readonly height: number;
      readonly rx?: number;
      readonly fill?: 'currentColor' | 'none';
      readonly stroke?: 'currentColor' | 'none';
      readonly strokeWidth?: number;
    }
  | {
      readonly kind: 'line';
      readonly x1: number;
      readonly y1: number;
      readonly x2: number;
      readonly y2: number;
      readonly strokeWidth?: number;
    }
  | {
      readonly kind: 'polyline';
      readonly points: string;
      readonly strokeWidth?: number;
    }
  | {
      readonly kind: 'polygon';
      readonly points: string;
      readonly fill?: 'currentColor' | 'none';
      readonly stroke?: 'currentColor' | 'none';
      readonly strokeWidth?: number;
    };

export interface DcIconDefinition {
  readonly primitives: readonly SvgPrimitive[];
  readonly filled?: boolean;
}

export const p = (d: string, fill: 'currentColor' | 'none' = 'none'): SvgPrimitive => ({
  kind: 'path',
  d,
  fill,
  stroke: fill === 'currentColor' ? 'none' : 'currentColor',
});

export const pf = (d: string): SvgPrimitive => ({
  kind: 'path',
  d,
  fill: 'currentColor',
  stroke: 'none',
});

export const c = (
  cx: number,
  cy: number,
  r: number,
  fill: 'currentColor' | 'none' = 'none',
): SvgPrimitive => ({
  kind: 'circle',
  cx,
  cy,
  r,
  fill,
  stroke: fill === 'currentColor' ? 'none' : 'currentColor',
});

export const r = (
  x: number,
  y: number,
  width: number,
  height: number,
  rx = 1.5,
  fill: 'currentColor' | 'none' = 'none',
): SvgPrimitive => ({
  kind: 'rect',
  x,
  y,
  width,
  height,
  rx,
  fill,
  stroke: fill === 'currentColor' ? 'none' : 'currentColor',
});

export const l = (x1: number, y1: number, x2: number, y2: number): SvgPrimitive => ({
  kind: 'line',
  x1,
  y1,
  x2,
  y2,
});

export const pl = (points: string): SvgPrimitive => ({
  kind: 'polyline',
  points,
});
