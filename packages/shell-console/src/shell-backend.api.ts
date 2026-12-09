export type ShellKind = 'shell' | 'aiAgent';

export interface ShellProfile {
  readonly id: string;
  readonly label: string;
  readonly command: string;
  readonly args: readonly string[];
  readonly kind: ShellKind;
  readonly available: boolean;
  readonly custom?: boolean;
  readonly env?: Readonly<Record<string, string>>;
}

export interface CustomProfileSpec {
  readonly id: string;
  readonly label: string;
  readonly command: string;
  readonly args: readonly string[];
  readonly kind: ShellKind;
  readonly env?: Readonly<Record<string, string>>;
}

export type AnsiColor =
  | { readonly kind: 'palette'; readonly index: number }
  | { readonly kind: 'indexed'; readonly index: number }
  | { readonly kind: 'rgb'; readonly r: number; readonly g: number; readonly b: number };

export interface AnsiSpan {
  readonly text: string;
  readonly fg?: AnsiColor;
  readonly bg?: AnsiColor;
  readonly bold?: boolean;
  readonly dim?: boolean;
  readonly italic?: boolean;
  readonly underline?: boolean;
  readonly inverse?: boolean;
  readonly strikethrough?: boolean;
}

export type DetectedLinkKind = 'file' | 'url';

export interface DetectedLink {
  readonly kind: DetectedLinkKind;
  readonly text: string;
  readonly target: string;
  readonly line?: number;
  readonly column?: number;
  readonly start: number;
  readonly end: number;
}

export type ShellSignal = 'interrupt' | 'terminate';

export interface SpawnShellRequest {
  readonly profileId?: string;
  readonly command?: string;
  readonly args?: readonly string[];
  readonly cwd?: string;
  readonly cols?: number;
  readonly rows?: number;
  readonly env?: Readonly<Record<string, string>>;
}

export interface ShellSessionInfo {
  readonly sessionId: string;
  readonly profileId: string;
  readonly command: string;
  readonly cwd: string;
  readonly cols: number;
  readonly rows: number;
  readonly pid?: number;
}

export interface ShellOutputChunk {
  readonly sessionId: string;
  readonly seq: number;
  readonly raw: string;
  readonly spans: readonly AnsiSpan[];
  readonly detectedCwd?: string;
  readonly detectedTitle?: string;
  readonly links: readonly DetectedLink[];
  readonly exited: boolean;
  readonly exitCode?: number;
}

export interface ShellFileLinkEvent {
  readonly target: string;
  readonly line?: number;
  readonly column?: number;
  readonly cwd: string;
}

export interface ShellBackendApi {
  detectProfiles(
    customProfiles?: readonly CustomProfileSpec[],
    workspaceRoot?: string,
  ): Promise<ShellProfile[]>;
  spawnSession(
    request: SpawnShellRequest,
    onChunk: (chunk: ShellOutputChunk) => void,
  ): Promise<ShellSessionInfo>;
  writeInput(sessionId: string, data: string): Promise<void>;
  resizeSession(sessionId: string, cols: number, rows: number): Promise<void>;
  sendSignal(sessionId: string, signal: ShellSignal): Promise<void>;
  closeSession(sessionId: string): Promise<number | null>;
}

import { SHELL_BACKEND_API } from './shell-backend.token';
export { SHELL_BACKEND_API };

/**
 * Resolves an `AnsiColor` DTO into a CSS color value synchronized with `--term-ansi-0..15`.
 */
export function ansiColorToCss(color: AnsiColor | undefined): string | null {
  if (!color) {
    return null;
  }
  if (color.kind === 'palette') {
    const clamped = Math.max(0, Math.min(15, Math.trunc(color.index)));
    return `var(--term-ansi-${clamped})`;
  }
  if (color.kind === 'rgb') {
    return `rgb(${clampByte(color.r)}, ${clampByte(color.g)}, ${clampByte(color.b)})`;
  }
  // Indexed 256-color palette
  const idx = clampByte(color.index);
  if (idx < 16) {
    return `var(--term-ansi-${idx})`;
  }
  if (idx < 232) {
    const offset = idx - 16;
    const rLevel = Math.floor(offset / 36);
    const gLevel = Math.floor((offset % 36) / 6);
    const bLevel = offset % 6;
    const scale = (level: number): number => (level === 0 ? 0 : 55 + level * 40);
    return `rgb(${scale(rLevel)}, ${scale(gLevel)}, ${scale(bLevel)})`;
  }
  const gray = 8 + (idx - 232) * 10;
  return `rgb(${gray}, ${gray}, ${gray})`;
}

export function clampByte(value: number): number {
  return Math.max(0, Math.min(255, Math.trunc(value)));
}

const URL_PATTERN = /https?:\/\/[^\s"'<>`]+/g;
const FILE_LOCATION_PATTERN =
  /(?:[A-Za-z]:\\|\/|\.{1,2}\/)?[A-Za-z0-9_.\-/\\]+\.(?:rs|tsx?|jsx?|mjs|cjs|html|css|scss|json|toml|md|ya?ml|sql|py|go|sh|xml)(?::(\d+)(?::(\d+))?|\((\d+),(\d+)\))/g;

/**
 * Detects clickable URLs and `path:line:col` / `path(line,col)` file links in plain terminal text.
 */
export function detectTerminalLinks(text: string): DetectedLink[] {
  const links: DetectedLink[] = [];
  const urlRanges: { start: number; end: number }[] = [];

  for (const match of text.matchAll(URL_PATTERN)) {
    if (match.index === undefined) {
      continue;
    }
    const cleaned = match[0].replace(/[.,;:)\]}!]+$/, '');
    if (cleaned.length <= 'http://'.length) {
      continue;
    }
    const start = match.index;
    const end = start + cleaned.length;
    urlRanges.push({ start, end });
    links.push({
      kind: 'url',
      text: cleaned,
      target: cleaned,
      start,
      end,
    });
  }

  for (const match of text.matchAll(FILE_LOCATION_PATTERN)) {
    if (match.index === undefined) {
      continue;
    }
    const full = match[0];
    const start = match.index;
    const end = start + full.length;
    if (urlRanges.some((range) => start < range.end && end > range.start)) {
      continue;
    }
    const colonLine = match[1];
    const colonCol = match[2];
    const parenLine = match[3];
    const parenCol = match[4];

    const line = Number.parseInt(colonLine ?? parenLine ?? '', 10);
    if (!Number.isFinite(line) || line <= 0) {
      continue;
    }
    const parsedCol = Number.parseInt(colonCol ?? parenCol ?? '', 10);
    const column = Number.isFinite(parsedCol) && parsedCol > 0 ? parsedCol : undefined;
    const target = full.replace(/(?::\d+(?::\d+)?|\(\d+,\d+\))$/, '');

    links.push({
      kind: 'file',
      text: full,
      target,
      line,
      column,
      start,
      end,
    });
  }

  links.sort((a, b) => a.start - b.start);
  return links;
}

export { InMemoryShellBackend } from './shell-backend.in-memory';
