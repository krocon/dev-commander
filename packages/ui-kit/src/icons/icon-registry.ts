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

const p = (d: string, fill: 'currentColor' | 'none' = 'none'): SvgPrimitive => ({
  kind: 'path',
  d,
  fill,
  stroke: fill === 'currentColor' ? 'none' : 'currentColor',
});

const pf = (d: string): SvgPrimitive => ({
  kind: 'path',
  d,
  fill: 'currentColor',
  stroke: 'none',
});

const c = (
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

const r = (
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

const l = (x1: number, y1: number, x2: number, y2: number): SvgPrimitive => ({
  kind: 'line',
  x1,
  y1,
  x2,
  y2,
});

const pl = (points: string): SvgPrimitive => ({
  kind: 'polyline',
  points,
});

export const ICON_REGISTRY = {
  // Navigation & Chevrons
  'chevron-right': { primitives: [pl('6 3.5 10.5 8 6 12.5')] },
  'chevron-down': { primitives: [pl('3.5 6 8 10.5 12.5 6')] },
  'chevron-up': { primitives: [pl('3.5 10 8 5.5 12.5 10')] },
  'chevron-left': { primitives: [pl('10 3.5 5.5 8 10 12.5')] },
  'arrow-up': { primitives: [l(8, 13, 8, 3), pl('4.5 6.5 8 3 11.5 6.5')] },
  'arrow-down': { primitives: [l(8, 3, 8, 13), pl('4.5 9.5 8 13 11.5 9.5')] },
  'arrow-left': { primitives: [l(13, 8, 3, 8), pl('6.5 4.5 3 8 6.5 11.5')] },
  'arrow-right': { primitives: [l(3, 8, 13, 8), pl('9.5 4.5 13 8 9.5 11.5')] },
  'external-link': {
    primitives: [
      p('M11 8.5V12.5A1.5 1.5 0 0 1 9.5 14H3.5A1.5 1.5 0 0 1 2 12.5V6.5A1.5 1.5 0 0 1 3.5 5H7.5'),
      pl('10 2 14 2 14 6'),
      l(7.5, 8.5, 14, 2),
    ],
  },

  // Common Actions
  close: { primitives: [l(4, 4, 12, 12), l(12, 4, 4, 12)] },
  plus: { primitives: [l(8, 3, 8, 13), l(3, 8, 13, 8)] },
  minus: { primitives: [l(3, 8, 13, 8)] },
  check: { primitives: [pl('3 8.5 6.5 12 13 4.5')] },
  'check-circle': { primitives: [c(8, 8, 6), pl('5.5 8.2 7.2 10 10.8 6.2')] },
  refresh: {
    primitives: [p('M13.5 8a5.5 5.5 0 1 1-1.6-3.9'), pl('13.5 2.5 13.5 6 10 6')],
  },
  search: { primitives: [c(7, 7, 4.5), l(10.4, 10.4, 14, 14)] },
  filter: { primitives: [p('M2 3h12l-4.5 5.2V13l-3-1.5V8.2L2 3z')] },
  settings: {
    primitives: [
      c(8, 8, 2.2),
      p(
        'M8 1.8v1.4M8 12.8v1.4M1.8 8h1.4M12.8 8h1.4M3.6 3.6l1 1M11.4 11.4l1 1M12.4 3.6l-1 1M4.6 11.4l-1 1',
      ),
      c(8, 8, 4.8),
    ],
  },
  save: {
    primitives: [
      p('M3 2.5h8.5L13.5 4.5V13a1 1 0 0 1-1 1h-9a1 1 0 0 1-1-1v-9.5a1 1 0 0 1 1-1z'),
      r(5, 2.5, 5, 3.5, 0.5),
      r(4.5, 9, 7, 5, 0.5),
    ],
  },
  copy: {
    primitives: [
      r(5.5, 5.5, 8, 8.5, 1.2),
      p('M3.5 10.5H3a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1h6.5a1 1 0 0 1 1 1v.5'),
    ],
  },
  cut: {
    primitives: [c(4.5, 11.5, 2), c(4.5, 4.5, 2), l(6.2, 5.8, 13.5, 11.5), l(6.2, 10.2, 13.5, 4.5)],
  },
  paste: {
    primitives: [
      r(3, 3.5, 10, 11, 1.2),
      r(5.5, 2, 5, 2.5, 0.8),
      l(5.5, 8, 10.5, 8),
      l(5.5, 11, 9, 11),
    ],
  },
  trash: {
    primitives: [
      l(2.5, 4, 13.5, 4),
      p('M6 4V2.5h4V4'),
      p('M4 4l.8 9.5a1 1 0 0 0 1 .9h4.4a1 1 0 0 0 1-.9L12 4'),
      l(6.7, 6.5, 6.7, 11.5),
      l(9.3, 6.5, 9.3, 11.5),
    ],
  },
  edit: {
    primitives: [p('M11.2 2.3l2.5 2.5L5.5 13H3v-2.5l8.2-8.2z'), l(9.5, 4, 12, 6.5)],
  },
  undo: { primitives: [p('M4 6.5h5.5a3.5 3.5 0 1 1 0 7H6'), pl('6.5 4 4 6.5 6.5 9')] },
  redo: { primitives: [p('M12 6.5H6.5a3.5 3.5 0 1 0 0 7H10'), pl('9.5 4 12 6.5 9.5 9')] },
  pin: {
    primitives: [p('M5.5 2.5h5l-.8 4.2 2 1.8v1.2H4.3V8.5l2-1.8-.8-4.2z'), l(8, 9.7, 8, 14)],
  },
  lock: {
    primitives: [r(3.5, 7, 9, 6.5, 1.2), p('M5.5 7V5a2.5 2.5 0 0 1 5 0v2')],
  },
  unlock: {
    primitives: [r(3.5, 7, 9, 6.5, 1.2), p('M5.5 7V5a2.5 2.5 0 0 1 4.8-1')],
  },
  eye: {
    primitives: [
      p('M1.5 8s2.5-4.5 6.5-4.5S14.5 8 14.5 8s-2.5 4.5-6.5 4.5S1.5 8 1.5 8z'),
      c(8, 8, 2),
    ],
  },
  'eye-off': {
    primitives: [
      p('M2 2l12 12'),
      p('M6.3 6.3A2 2 0 0 0 9.7 9.7'),
      p('M3.2 5.4C2 6.6 1.5 8 1.5 8s2.5 4.5 6.5 4.5c1.3 0 2.5-.4 3.5-1'),
    ],
  },
  maximize: { primitives: [r(2.5, 2.5, 11, 11, 1.2)] },
  minimize: { primitives: [l(3, 12, 13, 12)] },
  'more-horizontal': {
    primitives: [
      c(3.5, 8, 1.1, 'currentColor'),
      c(8, 8, 1.1, 'currentColor'),
      c(12.5, 8, 1.1, 'currentColor'),
    ],
  },
  'more-vertical': {
    primitives: [
      c(8, 3.5, 1.1, 'currentColor'),
      c(8, 8, 1.1, 'currentColor'),
      c(8, 12.5, 1.1, 'currentColor'),
    ],
  },

  // Files & Folders
  folder: {
    primitives: [
      p('M2 4a1 1 0 0 1 1-1h3.5l1.5 1.5H13a1 1 0 0 1 1 1V12a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1V4z'),
    ],
  },
  'folder-open': {
    primitives: [
      p('M2 4a1 1 0 0 1 1-1h3.3l1.4 1.5H13a1 1 0 0 1 1 1V7H2V4z'),
      p('M1.8 7h12.4l-1.1 5.3a1 1 0 0 1-1 .7H3.9a1 1 0 0 1-1-.7L1.8 7z'),
    ],
  },
  'folder-plus': {
    primitives: [
      p('M2 4a1 1 0 0 1 1-1h3.5l1.5 1.5H13a1 1 0 0 1 1 1V12a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1V4z'),
      l(8, 6.8, 8, 10.8),
      l(6, 8.8, 10, 8.8),
    ],
  },
  file: {
    primitives: [
      p('M4 2h5.5L13 5.5V13a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1z'),
      pl('9.5 2 9.5 5.5 13 5.5'),
    ],
  },
  'file-plus': {
    primitives: [
      p('M4 2h5.5L13 5.5V13a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1z'),
      l(8, 7, 8, 11),
      l(6, 9, 10, 9),
    ],
  },
  'file-code': {
    primitives: [
      p('M4 2h5.5L13 5.5V13a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1z'),
      pl('6.5 7.5 5 9 6.5 10.5'),
      pl('9.5 7.5 11 9 9.5 10.5'),
    ],
  },
  java: {
    primitives: [
      p('M3.5 7.5h7.5v3a3 3 0 0 1-3 3h-1.5a3 3 0 0 1-3-3v-3z'),
      p('M11 8.5h1.5a1.5 1.5 0 0 1 0 3H11'),
      l(4, 14.2, 10.5, 14.2),
      p('M6 5.5c0-.9.8-1.3.8-2.2'),
      p('M8.5 5.5c0-.9.8-1.3.8-2.2'),
    ],
  },
  'file-json': {
    primitives: [
      p('M4 2h5.5L13 5.5V13a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1z'),
      p('M6.5 7.2c-.8 0-.8.8-.8 1.3s-.5.8-.5.8.5.3.5.8 0 1.3.8 1.3'),
      p('M9.5 7.2c.8 0 .8.8.8 1.3s.5.8.5.8-.5.3-.5.8 0 1.3-.8 1.3'),
    ],
  },
  'file-text': {
    primitives: [
      p('M4 2h5.5L13 5.5V13a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V3a1 1 0 0 1 1-1z'),
      l(5.5, 8, 10.5, 8),
      l(5.5, 10.5, 9, 10.5),
    ],
  },
  'file-image': {
    primitives: [r(2.5, 2.5, 11, 11, 1.3), c(6, 6, 1.1), pl('3 11.5 6.5 8 9 10.5 11 8.5 13 11.5')],
  },
  'collapse-all': {
    primitives: [r(2.5, 2.5, 11, 11, 1.2), l(5, 8, 11, 8)],
  },
  'expand-all': {
    primitives: [r(2.5, 2.5, 11, 11, 1.2), l(5, 8, 11, 8), l(8, 5, 8, 11)],
  },
  locate: {
    primitives: [
      c(8, 8, 4),
      c(8, 8, 1.2, 'currentColor'),
      l(8, 1.5, 8, 3.5),
      l(8, 12.5, 8, 14.5),
      l(1.5, 8, 3.5, 8),
      l(12.5, 8, 14.5, 8),
    ],
  },

  // Splits, Layout & Editor Controls
  'split-horizontal': { primitives: [r(2, 2.5, 12, 11, 1.2), l(8, 2.5, 8, 13.5)] },
  'split-vertical': { primitives: [r(2, 2.5, 12, 11, 1.2), l(2, 8, 14, 8)] },
  layout: { primitives: [r(2, 2.5, 12, 11, 1.2), l(5.5, 2.5, 5.5, 13.5), l(5.5, 9.5, 14, 9.5)] },
  'panel-left': { primitives: [r(2, 2.5, 12, 11, 1.2), l(6, 2.5, 6, 13.5)] },
  'panel-bottom': { primitives: [r(2, 2.5, 12, 11, 1.2), l(2, 9.5, 14, 9.5)] },
  'panel-right': { primitives: [r(2, 2.5, 12, 11, 1.2), l(10, 2.5, 10, 13.5)] },
  'word-wrap': {
    primitives: [
      l(2.5, 4, 13.5, 4),
      p('M2.5 8h8a2.5 2.5 0 0 1 0 5H8'),
      pl('9.5 11.3 8 13 9.5 14.5'),
      l(2.5, 12, 5.5, 12),
    ],
  },
  minimap: {
    primitives: [
      r(2, 2.5, 12, 11, 1.2),
      l(10.5, 2.5, 10.5, 13.5),
      l(11.8, 4.8, 13, 4.8),
      l(11.8, 6.8, 13, 6.8),
      l(11.8, 8.8, 13, 8.8),
    ],
  },
  'case-sensitive': {
    primitives: [
      p('M2.5 12L5.2 4.5 7.9 12'),
      l(3.4, 9.8, 7, 9.8),
      c(11.3, 9.8, 2.1),
      l(13.4, 7.6, 13.4, 12),
    ],
  },
  'whole-word': {
    primitives: [
      pl('2.5 5 4.2 11 6 6.5 7.8 11 9.5 5'),
      l(11.2, 12.5, 13.8, 12.5),
      l(2.2, 12.5, 9.8, 12.5),
    ],
  },
  regex: {
    primitives: [
      c(4, 11.5, 1.2, 'currentColor'),
      l(10.5, 4, 10.5, 10),
      l(7.8, 5.5, 13.2, 8.5),
      l(13.2, 5.5, 7.8, 8.5),
    ],
  },
  replace: {
    primitives: [
      r(2.5, 2.5, 5, 5, 1),
      r(8.5, 8.5, 5, 5, 1),
      p('M10 3.5h2.5V6'),
      p('M6 12.5H3.5V10'),
    ],
  },
  'replace-all': {
    primitives: [
      r(2, 2, 4.5, 4.5, 0.8),
      r(9.5, 2, 4.5, 4.5, 0.8),
      r(2, 9.5, 4.5, 4.5, 0.8),
      r(9.5, 9.5, 4.5, 4.5, 0.8),
    ],
  },
  'fold-down': { primitives: [pl('4.5 6 8 9.5 11.5 6')] },
  'fold-right': { primitives: [pl('6 4.5 9.5 8 6 11.5')] },
  lightbulb: {
    primitives: [
      p('M5.5 10.5c0-1.2-2-2.2-2-4.3a4.5 4.5 0 1 1 9 0c0 2.1-2 3.1-2 4.3'),
      l(6, 12.5, 10, 12.5),
      l(6.5, 14, 9.5, 14),
    ],
  },
  palette: {
    primitives: [
      p(
        'M8 2a6 6 0 1 0 0 12h1a1.5 1.5 0 0 0 1.2-2.4c-.4-.5-.2-1.3.5-1.3h1.3A2 2 0 0 0 14 8.3 6 6 0 0 0 8 2z',
      ),
      c(5.5, 6.5, 0.8, 'currentColor'),
      c(8, 5, 0.8, 'currentColor'),
      c(10.5, 6.5, 0.8, 'currentColor'),
    ],
  },

  // Run, Debug & Testing
  play: { primitives: [pf('M4.5 3l9 5-9 5V3z')] },
  stop: { primitives: [r(4, 4, 8, 8, 1, 'currentColor')] },
  pause: {
    primitives: [r(4, 3.5, 2.8, 9, 0.7, 'currentColor'), r(9.2, 3.5, 2.8, 9, 0.7, 'currentColor')],
  },
  debug: {
    primitives: [
      r(5, 5, 6, 7.5, 3),
      p('M6 5V4a2 2 0 0 1 4 0v1'),
      l(2.5, 6.5, 5, 7.5),
      l(13.5, 6.5, 11, 7.5),
      l(2, 9.5, 5, 9.5),
      l(14, 9.5, 11, 9.5),
      l(2.8, 12.5, 5.2, 11.2),
      l(13.2, 12.5, 10.8, 11.2),
    ],
  },
  breakpoint: { primitives: [c(8, 8, 4.5, 'currentColor')] },
  logpoint: { primitives: [pf('M8 2.5L13.5 8 8 13.5 2.5 8 8 2.5z')] },
  'step-over': {
    primitives: [p('M3 9a5 5 0 0 1 10 0'), pl('10.5 7 13 9 11 11'), c(8, 13, 1.3, 'currentColor')],
  },
  'step-into': {
    primitives: [l(8, 2.5, 8, 10), pl('5 7.5 8 10.5 11 7.5'), c(8, 13.3, 1.2, 'currentColor')],
  },
  'step-out': {
    primitives: [l(8, 10.5, 8, 3), pl('5 5.5 8 2.5 11 5.5'), c(8, 13.3, 1.2, 'currentColor')],
  },
  flask: {
    primitives: [
      p('M6 2.5h4M6.8 2.5v3.8L3.3 12a1.3 1.3 0 0 0 1.1 2h7.2a1.3 1.3 0 0 0 1.1-2L9.2 6.3V2.5'),
      l(5, 10.2, 11, 10.2),
    ],
  },
  'test-pass': { primitives: [c(8, 8, 6), pl('5.2 8.2 7.2 10.2 11 6')] },
  'test-fail': { primitives: [c(8, 8, 6), l(5.5, 5.5, 10.5, 10.5), l(10.5, 5.5, 5.5, 10.5)] },
  'test-skip': { primitives: [c(8, 8, 6), l(5, 8, 11, 8)] },

  // Git & VCS
  'git-branch': {
    primitives: [
      c(4.5, 3.5, 1.5),
      c(11.5, 4.5, 1.5),
      c(4.5, 12.5, 1.5),
      l(4.5, 5, 4.5, 11),
      p('M11.5 6v1.5a3 3 0 0 1-3 3H4.5'),
    ],
  },
  'git-commit': { primitives: [c(8, 8, 2.6), l(2, 8, 5.4, 8), l(10.6, 8, 14, 8)] },
  'git-merge': {
    primitives: [
      c(4.5, 3.5, 1.5),
      c(4.5, 12.5, 1.5),
      c(11.5, 11.5, 1.5),
      l(4.5, 5, 4.5, 11),
      p('M4.5 5.5c0 2.5 2 4.5 5.5 5.5'),
    ],
  },
  'git-pull-request': {
    primitives: [
      c(4.5, 3.5, 1.5),
      c(4.5, 12.5, 1.5),
      c(11.5, 12.5, 1.5),
      l(4.5, 5, 4.5, 11),
      p('M11.5 11V6a2.5 2.5 0 0 0-2.5-2.5H7.5'),
      pl('9.2 2 7.5 3.5 9.2 5'),
    ],
  },
  'git-diff': {
    primitives: [r(2.5, 2.5, 11, 11, 1.2), l(8, 4.5, 8, 8.5), l(6, 6.5, 10, 6.5), l(6, 11, 10, 11)],
  },
  tag: {
    primitives: [
      p(
        'M2.5 3.5A1 1 0 0 1 3.5 2.5h4.2l5.8 5.8a1 1 0 0 1 0 1.4l-3.8 3.8a1 1 0 0 1-1.4 0L2.5 7.7V3.5z',
      ),
      c(5.5, 5.5, 0.9, 'currentColor'),
    ],
  },
  history: {
    primitives: [
      p('M3 8a5 5 0 1 0 1.5-3.5L2.5 6.5'),
      pl('2.5 3 2.5 6.5 6 6.5'),
      pl('8 5.5 8 8.2 10 9.5'),
    ],
  },
  stash: {
    primitives: [
      r(2.5, 3, 11, 3, 0.8),
      p('M3.5 6v6.5a1 1 0 0 0 1 1h7a1 1 0 0 0 1-1V6'),
      l(6.5, 9, 9.5, 9),
    ],
  },

  // Tool Windows & IDE Domains
  terminal: {
    primitives: [r(2, 2.5, 12, 11, 1.5), pl('4.5 6 7 8 4.5 10'), l(8.5, 10, 11.5, 10)],
  },
  structure: {
    primitives: [
      r(2.5, 2.5, 4, 3, 0.6),
      r(9.5, 6.5, 4, 3, 0.6),
      r(9.5, 11, 4, 3, 0.6),
      p('M4.5 5.5V12.5H9.5M4.5 8H9.5'),
    ],
  },
  package: {
    primitives: [
      p('M8 2L13.5 5v6L8 14 2.5 11V5L8 2z'),
      l(8, 8, 13.5, 5),
      l(8, 8, 2.5, 5),
      l(8, 8, 8, 14),
    ],
  },
  docker: {
    primitives: [
      r(3.5, 6, 2.2, 2, 0.3),
      r(6.2, 6, 2.2, 2, 0.3),
      r(8.9, 6, 2.2, 2, 0.3),
      r(6.2, 3.5, 2.2, 2, 0.3),
      p('M2 8.5h11.2c.6 0 1 .4.8 1-.6 2.5-2.8 4-6 4-3.6 0-5.8-1.6-6-5z'),
    ],
  },
  database: {
    primitives: [
      p('M3 4.2C3 3 5.2 2.2 8 2.2s5 .8 5 2-2.2 2-5 2-5-.8-5-2z'),
      p('M3 4.2V11.8C3 13 5.2 13.8 8 13.8s5-.8 5-2V4.2'),
      p('M3 8c0 1.2 2.2 2 5 2s5-.8 5-2'),
    ],
  },
  table: {
    primitives: [r(2, 2.5, 12, 11, 1.2), l(2, 6, 14, 6), l(2, 9.8, 14, 9.8), l(6.5, 6, 6.5, 13.5)],
  },
  globe: {
    primitives: [
      c(8, 8, 6),
      p('M2.2 8h11.6'),
      p('M8 2c1.8 1.6 2.7 3.7 2.7 6S9.8 12.4 8 14c-1.8-1.6-2.7-3.7-2.7-6S6.2 3.6 8 2z'),
    ],
  },
  send: {
    primitives: [p('M2.5 7.5L13.5 2.5 10 13.5 7.5 9 2.5 7.5z'), l(13.5, 2.5, 7.5, 9)],
  },
  sparkles: {
    primitives: [
      p('M8 2l1.4 3.6L13 7l-3.6 1.4L8 12l-1.4-3.6L3 7l3.6-1.4L8 2z'),
      l(12.5, 11, 12.5, 14),
      l(11, 12.5, 14, 12.5),
    ],
  },
  bookmark: {
    primitives: [p('M4 2.5h8a.8.8 0 0 1 .8.8v10.2L8 10.6 3.2 13.5V3.3a.8.8 0 0 1 .8-.8z')],
  },
  bell: {
    primitives: [
      p('M4 10.5h8l-1-1.5V6.5a3 3 0 0 0-6 0V9l-1 1.5z'),
      p('M6.5 12.5a1.6 1.6 0 0 0 3 0'),
    ],
  },
  'bell-off': {
    primitives: [p('M4 10.5h8l-1-1.5V6.5a3 3 0 0 0-5.3-1.9'), l(2.5, 2.5, 13.5, 13.5)],
  },
  puzzle: {
    primitives: [
      p(
        'M5.5 3a1.5 1.5 0 0 1 3 0h3a1 1 0 0 1 1 1v3a1.5 1.5 0 0 1 0 3v3a1 1 0 0 1-1 1H4.5a1 1 0 0 1-1-1V9.5a1.5 1.5 0 0 0 0-3V4a1 1 0 0 1 1-1h1z',
      ),
    ],
  },
  server: {
    primitives: [
      r(2.5, 2.5, 11, 4.5, 1),
      r(2.5, 9, 11, 4.5, 1),
      c(5, 4.8, 0.7, 'currentColor'),
      c(5, 11.2, 0.7, 'currentColor'),
    ],
  },
  command: {
    primitives: [
      p(
        'M5.5 5.5h5v5h-5zM5.5 5.5V4a1.5 1.5 0 1 0-1.5 1.5h1.5zM10.5 5.5V4a1.5 1.5 0 1 1 1.5 1.5h-1.5zM5.5 10.5V12a1.5 1.5 0 1 1-1.5-1.5h1.5zM10.5 10.5V12a1.5 1.5 0 1 0 1.5-1.5h-1.5z',
      ),
    ],
  },
  keyboard: {
    primitives: [
      r(2, 4, 12, 8, 1.2),
      l(4.5, 6.8, 5.5, 6.8),
      l(7.5, 6.8, 8.5, 6.8),
      l(10.5, 6.8, 11.5, 6.8),
      l(5, 9.5, 11, 9.5),
    ],
  },
  user: {
    primitives: [c(8, 5.2, 2.5), p('M3 13.5c.8-2.4 2.7-3.5 5-3.5s4.2 1.1 5 3.5')],
  },
  layers: {
    primitives: [
      p('M8 2.5L13.5 5.5 8 8.5 2.5 5.5 8 2.5z'),
      pl('2.5 8.5 8 11.5 13.5 8.5'),
      pl('2.5 11.2 8 14 13.5 11.2'),
    ],
  },
  'check-square': {
    primitives: [r(2.5, 2.5, 11, 11, 1.4), pl('5.2 8.2 7.2 10.2 11 6')],
  },
  code: {
    primitives: [pl('5.5 4.5 2 8 5.5 11.5'), pl('10.5 4.5 14 8 10.5 11.5'), l(9, 3.5, 7, 12.5)],
  },
  braces: {
    primitives: [
      p('M5.5 3C4 3 4 4.2 4 5.5S2.8 8 2.8 8 4 8.7 4 10.5 4 13 5.5 13'),
      p('M10.5 3C12 3 12 4.2 12 5.5S13.2 8 13.2 8 12 8.7 12 10.5 12 13 10.5 13'),
    ],
  },
  hash: {
    primitives: [
      l(6, 2.5, 4.5, 13.5),
      l(11.5, 2.5, 10, 13.5),
      l(2.5, 6, 13.5, 6),
      l(2.5, 10, 13.5, 10),
    ],
  },
  wand: {
    primitives: [
      l(3, 13, 10.5, 5.5),
      l(11.5, 2.5, 11.5, 4.5),
      l(10.5, 3.5, 12.5, 3.5),
      l(13.2, 6.8, 13.2, 8.4),
      l(12.4, 7.6, 14, 7.6),
    ],
  },
  clock: { primitives: [c(8, 8, 5.8), pl('8 4.8 8 8.2 10.5 9.5')] },
  'list-tree': {
    primitives: [l(3, 4, 13, 4), l(6.5, 8, 13, 8), l(6.5, 12, 13, 12), p('M3.8 4v8h2.5M3.8 8h2.5')],
  },
  'symbol-class': {
    primitives: [r(2.5, 2.5, 11, 11, 2), p('M10 6.2a2.6 2.6 0 1 0 0 3.6')],
  },
  'symbol-interface': {
    primitives: [c(8, 8, 5.5), l(8, 5.2, 8, 10.8), l(6.5, 5.2, 9.5, 5.2), l(6.5, 10.8, 9.5, 10.8)],
  },
  'symbol-method': {
    primitives: [p('M8 2.2L13 5v6l-5 2.8L3 11V5l5-2.8z'), l(8, 8, 13, 5), l(8, 8, 8, 13.8)],
  },
  'symbol-property': {
    primitives: [r(2.5, 5, 11, 6, 1.5), c(5.5, 8, 1.2, 'currentColor'), l(8, 8, 11.2, 8)],
  },
  'symbol-enum': {
    primitives: [
      r(2.5, 2.5, 11, 11, 1.5),
      l(5.5, 5.5, 10.5, 5.5),
      l(5.5, 8, 10.5, 8),
      l(5.5, 10.5, 10.5, 10.5),
    ],
  },
  'symbol-constant': {
    primitives: [r(2.5, 2.5, 11, 11, 1.5), l(5.5, 6.8, 10.5, 6.8), l(5.5, 9.5, 10.5, 9.5)],
  },

  // Diagnostics & Status
  error: {
    primitives: [c(8, 8, 6), l(5.8, 5.8, 10.2, 10.2), l(10.2, 5.8, 5.8, 10.2)],
  },
  warning: {
    primitives: [
      p('M7.1 2.8a1 1 0 0 1 1.8 0l5 9.2a1 1 0 0 1-.9 1.5H3a1 1 0 0 1-.9-1.5l5-9.2z'),
      l(8, 6.2, 8, 9.5),
      c(8, 11.4, 0.7, 'currentColor'),
    ],
  },
  info: {
    primitives: [c(8, 8, 6), l(8, 7.2, 8, 11), c(8, 5, 0.7, 'currentColor')],
  },
  hint: {
    primitives: [c(8, 8, 5.5), c(8, 8, 1.4, 'currentColor')],
  },
  spinner: {
    primitives: [p('M8 2.2a5.8 5.8 0 1 1-5.5 4')],
  },
  'arrow-swap': {
    primitives: [
      l(3, 5.5, 13, 5.5),
      pl('10.2 3 13 5.5 10.2 8'),
      l(13, 10.5, 3, 10.5),
      pl('5.8 8 3 10.5 5.8 13'),
    ],
  },
  download: {
    primitives: [l(8, 2.5, 8, 10.5), pl('5 7.8 8 10.8 11 7.8'), p('M3 12.5h10')],
  },
  upload: {
    primitives: [l(8, 10.5, 8, 2.5), pl('5 5.2 8 2.2 11 5.2'), p('M3 12.5h10')],
  },
  'zoom-in': {
    primitives: [c(7, 7, 4.5), l(10.4, 10.4, 14, 14), l(7, 5, 7, 9), l(5, 7, 9, 7)],
  },
  'zoom-out': {
    primitives: [c(7, 7, 4.5), l(10.4, 10.4, 14, 14), l(5, 7, 9, 7)],
  },
  record: {
    primitives: [c(8, 8, 5.5), c(8, 8, 2.5, 'currentColor')],
  },
  // Wave-3 Icons (Security, Profiler, Cloud/K8s, Graph, Collab, Marketplace, Agent)
  shield: {
    primitives: [p('M8 2L13.5 4.2v3.6c0 3.3-2.3 5.5-5.5 6.4-3.2-.9-5.5-3.1-5.5-6.4V4.2L8 2z')],
  },
  'shield-alert': {
    primitives: [
      p('M8 2L13.5 4.2v3.6c0 3.3-2.3 5.5-5.5 6.4-3.2-.9-5.5-3.1-5.5-6.4V4.2L8 2z'),
      l(8, 5.5, 8, 8.8),
      c(8, 10.8, 0.7, 'currentColor'),
    ],
  },
  flame: {
    primitives: [
      p(
        'M8.5 2C11.2 4.5 13 6.8 13 9.5a5 5 0 0 1-10 0c0-2 1.2-3.8 2.8-5.2-.1 1.4.5 2.4 1.5 2.8-.2-1.8.3-3.6 1.2-5.1z',
      ),
    ],
  },
  cpu: {
    primitives: [
      r(4.5, 4.5, 7, 7, 1),
      r(6.5, 6.5, 3, 3, 0.4),
      l(6.5, 2, 6.5, 4.5),
      l(9.5, 2, 9.5, 4.5),
      l(6.5, 11.5, 6.5, 14),
      l(9.5, 11.5, 9.5, 14),
      l(2, 6.5, 4.5, 6.5),
      l(2, 9.5, 4.5, 9.5),
      l(11.5, 6.5, 14, 6.5),
      l(11.5, 9.5, 14, 9.5),
    ],
  },
  activity: {
    primitives: [pl('1.8 8.5 4.5 8.5 6.2 3.5 9.2 12.5 11.2 8.5 14.2 8.5')],
  },
  cloud: {
    primitives: [p('M4.5 12.5h7.5a2.8 2.8 0 0 0 .4-5.6A4.2 4.2 0 0 0 4.3 6a3.1 3.1 0 0 0 .2 6.5z')],
  },
  users: {
    primitives: [
      c(6, 5.5, 2.2),
      p('M2 13.5c.6-2.2 2-3.2 4-3.2s3.4 1 4 3.2'),
      c(11.2, 6, 1.8),
      p('M10.5 10.6c1.5.2 2.7 1.1 3.3 2.9'),
    ],
  },
  share: {
    primitives: [
      c(12, 3.8, 1.7),
      c(4, 8, 1.7),
      c(12, 12.2, 1.7),
      l(5.5, 7.2, 10.5, 4.6),
      l(5.5, 8.8, 10.5, 11.4),
    ],
  },
  network: {
    primitives: [
      c(8, 3.2, 1.8),
      c(3.5, 12.2, 1.8),
      c(12.5, 12.2, 1.8),
      l(7.1, 4.8, 4.4, 10.6),
      l(8.9, 4.8, 11.6, 10.6),
      l(5.3, 12.2, 10.7, 12.2),
    ],
  },
  bot: {
    primitives: [
      r(3, 5, 10, 8, 1.8),
      l(8, 2.2, 8, 5),
      c(8, 2, 0.7, 'currentColor'),
      c(6, 8.8, 0.9, 'currentColor'),
      c(10, 8.8, 0.9, 'currentColor'),
      l(6, 11.2, 10, 11.2),
    ],
  },
  gauge: {
    primitives: [
      p('M2.5 11.5a6 6 0 1 1 11 0'),
      l(8, 10.5, 11.2, 6.8),
      c(8, 10.5, 1.1, 'currentColor'),
    ],
  },
  store: {
    primitives: [
      p('M2.5 6.5l1-3.5h9l1 3.5'),
      p('M3.5 6.5v6.5h9V6.5'),
      r(6.5, 9, 3, 4, 0.4),
      l(2.5, 6.5, 13.5, 6.5),
    ],
  },
  python: {
    primitives: [
      p(
        'M8 2.2c-2.6 0-2.8 1.1-2.8 2.3v1.3h3.2v.7H4.2c-1.3 0-2.2 1-2.2 2.7s.9 2.7 2.2 2.7h1.1v-1.4c0-1.3 1-2.3 2.4-2.3h2.8c1 0 1.8-.8 1.8-1.8V4.5c0-1.2-.8-2.3-4.3-2.3z',
      ),
      p(
        'M8 13.8c2.6 0 2.8-1.1 2.8-2.3v-1.3H7.6v-.7h4.2c1.3 0 2.2-1 2.2-2.7s-.9-2.7-2.2-2.7h-1.1v1.4c0 1.3-1 2.3-2.4 2.3H5.5c-1 0-1.8.8-1.8 1.8v1.9c0 1.2.8 2.3 4.3 2.3z',
      ),
      c(6.6, 4.1, 0.65, 'currentColor'),
      c(9.4, 11.9, 0.65, 'currentColor'),
    ],
  },
} as const satisfies Record<string, DcIconDefinition>;

export type DcIconName = keyof typeof ICON_REGISTRY;

export interface ResolvedFileIcon {
  readonly icon: DcIconName;
  readonly tone: DcIconTone;
  readonly variant: string;
}

export function resolveFileIcon(
  filePath: string,
  isDir = false,
  expanded = false,
  directoryMark: string | null = null,
): ResolvedFileIcon {
  const normalized = filePath.replace(/\\/g, '/').replace(/\/+$/, '');
  const baseName = normalized.slice(normalized.lastIndexOf('/') + 1).toLowerCase();

  if (isDir) {
    if (directoryMark === 'sources') {
      return { icon: expanded ? 'folder-open' : 'folder', tone: 'accent', variant: 'dir-sources' };
    }
    if (directoryMark === 'tests') {
      return { icon: expanded ? 'folder-open' : 'folder', tone: 'success', variant: 'dir-tests' };
    }
    if (directoryMark === 'excluded') {
      return { icon: expanded ? 'folder-open' : 'folder', tone: 'muted', variant: 'dir-excluded' };
    }
    if (directoryMark === 'library' || baseName === 'node_modules' || baseName === 'target') {
      return { icon: 'package', tone: 'muted', variant: 'dir-library' };
    }
    if (baseName === '.git' || baseName === '.github') {
      return { icon: 'git-branch', tone: 'warning', variant: 'dir-git' };
    }
    if (
      baseName === 'src' ||
      baseName === 'crates' ||
      baseName === 'packages' ||
      baseName === 'apps'
    ) {
      return { icon: expanded ? 'folder-open' : 'folder', tone: 'accent', variant: 'dir-sources' };
    }
    if (
      baseName === 'test' ||
      baseName === 'tests' ||
      baseName === '__tests__' ||
      baseName === 'e2e'
    ) {
      return { icon: expanded ? 'folder-open' : 'folder', tone: 'success', variant: 'dir-tests' };
    }
    if (baseName === 'sql' || baseName === 'db' || baseName === 'migrations') {
      return { icon: 'database', tone: 'property', variant: 'dir-sql' };
    }
    return { icon: expanded ? 'folder-open' : 'folder', tone: 'muted', variant: 'dir' };
  }

  if (
    baseName === 'dockerfile' ||
    baseName.startsWith('dockerfile.') ||
    baseName.includes('docker-compose')
  ) {
    return { icon: 'docker', tone: 'accent', variant: 'docker' };
  }
  if (
    baseName === 'package.json' ||
    baseName === 'pnpm-lock.yaml' ||
    baseName === 'pnpm-workspace.yaml'
  ) {
    return { icon: 'package', tone: 'warning', variant: 'package' };
  }
  if (baseName === 'cargo.toml' || baseName === 'cargo.lock') {
    return { icon: 'package', tone: 'danger', variant: 'rust' };
  }
  if (
    baseName === 'pom.xml' ||
    baseName === 'build.gradle' ||
    baseName === 'build.gradle.kts' ||
    baseName === 'settings.gradle' ||
    baseName === 'settings.gradle.kts'
  ) {
    return { icon: 'package', tone: 'danger', variant: 'java' };
  }
  if (baseName.startsWith('.git')) {
    return { icon: 'git-branch', tone: 'warning', variant: 'git' };
  }
  if (baseName.startsWith('.env')) {
    return { icon: 'lock', tone: 'warning', variant: 'env' };
  }
  if (
    baseName.endsWith('.spec.ts') ||
    baseName.endsWith('.test.ts') ||
    baseName.endsWith('.spec.js')
  ) {
    return { icon: 'flask', tone: 'success', variant: 'test' };
  }
  if (
    baseName.endsWith('.component.ts') ||
    baseName.endsWith('.service.ts') ||
    baseName === 'angular.json'
  ) {
    return { icon: 'file-code', tone: 'danger', variant: 'angular' };
  }

  const dotIdx = baseName.lastIndexOf('.');
  const ext = dotIdx >= 0 ? baseName.slice(dotIdx + 1) : '';
  switch (ext) {
    case 'ts':
    case 'mts':
    case 'cts':
    case 'tsx':
      return { icon: 'file-code', tone: 'accent', variant: 'ts' };
    case 'js':
    case 'mjs':
    case 'cjs':
    case 'jsx':
      return { icon: 'file-code', tone: 'warning', variant: 'js' };
    case 'rs':
      return { icon: 'file-code', tone: 'danger', variant: 'rs' };
    case 'py':
    case 'pyi':
    case 'pyw':
      return { icon: 'python', tone: 'accent', variant: 'py' };
    case 'java':
      return { icon: 'java', tone: 'danger', variant: 'java' };
    case 'sql':
      return { icon: 'database', tone: 'property', variant: 'sql' };
    case 'json':
    case 'jsonc':
      return { icon: 'file-json', tone: 'warning', variant: 'json' };
    case 'html':
    case 'htm':
    case 'xml':
    case 'svg':
    case 'svelte':
      return { icon: 'code', tone: 'danger', variant: 'markup' };
    case 'css':
    case 'scss':
    case 'less':
      return { icon: 'palette', tone: 'property', variant: 'css' };
    case 'md':
    case 'markdown':
    case 'txt':
      return { icon: 'file-text', tone: 'success', variant: 'md' };
    case 'toml':
    case 'yaml':
    case 'yml':
    case 'ini':
      return { icon: 'settings', tone: 'type', variant: 'config' };
    case 'http':
    case 'rest':
      return { icon: 'globe', tone: 'accent', variant: 'http' };
    case 'sh':
    case 'bash':
    case 'zsh':
    case 'ps1':
      return { icon: 'terminal', tone: 'success', variant: 'shell' };
    case 'png':
    case 'apng':
    case 'jpg':
    case 'jpeg':
    case 'jpe':
    case 'jfif':
    case 'pjpeg':
    case 'pjp':
    case 'gif':
    case 'webp':
    case 'bmp':
    case 'dib':
    case 'ico':
    case 'cur':
    case 'avif':
    case 'tif':
    case 'tiff':
    case 'heic':
    case 'heif':
    case 'jxl':
      return { icon: 'file-image', tone: 'property', variant: 'image' };
    default:
      return { icon: 'file', tone: 'muted', variant: 'file' };
  }
}

export type DcSymbolIconKind =
  | 'module'
  | 'class'
  | 'interface'
  | 'struct'
  | 'enum'
  | 'trait'
  | 'impl'
  | 'function'
  | 'method'
  | 'property'
  | 'field'
  | 'constant'
  | 'variable'
  | 'signal'
  | 'selector'
  | 'table'
  | 'query'
  | 'tag'
  | 'key'
  | 'heading'
  | 'snippet'
  | 'keyword';

export interface ResolvedSymbolIcon {
  readonly icon: DcIconName;
  readonly tone: DcIconTone;
}

export function resolveSymbolIcon(kind: string): ResolvedSymbolIcon {
  switch (kind) {
    case 'module':
      return { icon: 'package', tone: 'type' };
    case 'class':
    case 'struct':
      return { icon: 'symbol-class', tone: 'type' };
    case 'interface':
    case 'trait':
      return { icon: 'symbol-interface', tone: 'accent' };
    case 'enum':
      return { icon: 'symbol-enum', tone: 'warning' };
    case 'impl':
      return { icon: 'layers', tone: 'type' };
    case 'function':
    case 'method':
      return { icon: 'symbol-method', tone: 'function' };
    case 'property':
    case 'field':
      return { icon: 'symbol-property', tone: 'property' };
    case 'constant':
      return { icon: 'symbol-constant', tone: 'keyword' };
    case 'variable':
    case 'signal':
      return { icon: 'symbol-property', tone: 'accent' };
    case 'table':
      return { icon: 'table', tone: 'type' };
    case 'query':
      return { icon: 'database', tone: 'function' };
    case 'selector':
      return { icon: 'hash', tone: 'property' };
    case 'tag':
      return { icon: 'code', tone: 'danger' };
    case 'key':
      return { icon: 'braces', tone: 'warning' };
    case 'heading':
      return { icon: 'hash', tone: 'success' };
    case 'snippet':
      return { icon: 'wand', tone: 'success' };
    case 'keyword':
      return { icon: 'command', tone: 'keyword' };
    case 'folder':
      return { icon: 'folder', tone: 'warning' };
    case 'file':
      return { icon: 'file', tone: 'muted' };
    case 'enumMember':
      return { icon: 'symbol-constant', tone: 'warning' };
    default:
      return { icon: 'symbol-property', tone: 'muted' };
  }
}

export function isValidIconName(name: string): name is DcIconName {
  return Object.prototype.hasOwnProperty.call(ICON_REGISTRY, name);
}
