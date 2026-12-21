import { sanitizeSvgDocument } from '../safe-html';

export type AnsiTone = 'default' | 'danger' | 'success' | 'warning' | 'info' | 'accent' | 'muted';

export interface AnsiSegment {
  readonly text: string;
  readonly tone: AnsiTone;
  readonly bold: boolean;
  readonly italic: boolean;
  readonly underline: boolean;
}

/** Maximum raster image payload accepted by notebook outputs (8 MiB base64). */
export const MAX_NOTEBOOK_IMAGE_BASE64_CHARS = Math.ceil((8 * 1024 * 1024 * 4) / 3);

// eslint-disable-next-line no-control-regex
const ANSI_SGR_RE = /\u001b\[([0-9;]*)m/g;
// eslint-disable-next-line no-control-regex
const OTHER_ANSI_RE = /\u001b\[[0-9;?]*[A-LN-Za-ln-z]|\u001b\][^\u0007\u001b]*(?:\u0007|\u001b\\)/g;
const STRICT_BASE64_RE = /^[A-Za-z0-9+/=\s]+$/;

/**
 * Parses ANSI SGR escape sequences into styled text segments without generating raw HTML.
 * All non-SGR control sequences are stripped safely.
 */
export function parseAnsiSegments(input: string): readonly AnsiSegment[] {
  const cleaned = input.replace(OTHER_ANSI_RE, '');
  const segments: AnsiSegment[] = [];
  let tone: AnsiTone = 'default';
  let bold = false;
  let italic = false;
  let underline = false;
  let lastIndex = 0;

  ANSI_SGR_RE.lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = ANSI_SGR_RE.exec(cleaned)) !== null) {
    if (match.index > lastIndex) {
      segments.push({
        text: cleaned.slice(lastIndex, match.index),
        tone,
        bold,
        italic,
        underline,
      });
    }
    const codes = (match[1] ?? '0')
      .split(';')
      .map((part) => (part === '' ? 0 : Number.parseInt(part, 10)));
    for (const code of codes) {
      if (code === 0) {
        tone = 'default';
        bold = false;
        italic = false;
        underline = false;
      } else if (code === 1) {
        bold = true;
      } else if (code === 3) {
        italic = true;
      } else if (code === 4) {
        underline = true;
      } else if (code === 22) {
        bold = false;
      } else if (code === 23) {
        italic = false;
      } else if (code === 24) {
        underline = false;
      } else if (code === 30 || code === 90) {
        tone = 'muted';
      } else if (code === 31 || code === 91) {
        tone = 'danger';
      } else if (code === 32 || code === 92) {
        tone = 'success';
      } else if (code === 33 || code === 93) {
        tone = 'warning';
      } else if (code === 34 || code === 94 || code === 36 || code === 96) {
        tone = 'info';
      } else if (code === 35 || code === 95) {
        tone = 'accent';
      } else if (code === 39) {
        tone = 'default';
      }
    }
    lastIndex = ANSI_SGR_RE.lastIndex;
  }

  if (lastIndex < cleaned.length) {
    segments.push({
      text: cleaned.slice(lastIndex),
      tone,
      bold,
      italic,
      underline,
    });
  }

  return segments.length > 0
    ? segments
    : [{ text: '', tone: 'default', bold: false, italic: false, underline: false }];
}

/** Validates a base64 raster image (`image/png` or `image/jpeg`) and returns a safe data URI. */
export function buildSafeRasterDataUri(
  mime: 'image/png' | 'image/jpeg',
  raw: unknown,
):
  | { readonly ok: true; readonly uri: string }
  | { readonly ok: false; readonly reason: 'tooLarge' | 'invalid' } {
  if (typeof raw !== 'string') {
    return { ok: false, reason: 'invalid' };
  }
  const compact = raw.replace(/\s+/g, '');
  if (compact.length === 0 || !STRICT_BASE64_RE.test(compact)) {
    return { ok: false, reason: 'invalid' };
  }
  if (compact.length > MAX_NOTEBOOK_IMAGE_BASE64_CHARS) {
    return { ok: false, reason: 'tooLarge' };
  }
  return { ok: true, uri: `data:${mime};base64,${compact}` };
}

/**
 * Sanitizes an untrusted SVG output string using Super-Editor's strict allowlist SVG sanitizer
 * and mounts the parsed SVG element into `container` via `replaceChildren` (zero `innerHTML`).
 */
export function mountSanitizedSvg(container: HTMLElement, rawSvg: string): boolean {
  const safeMarkup = sanitizeSvgDocument(rawSvg);
  if (!safeMarkup) {
    container.replaceChildren();
    return false;
  }
  const parser = new DOMParser();
  const parsed = parser.parseFromString(safeMarkup, 'image/svg+xml');
  const root = parsed.documentElement;
  if (!root || root.localName.toLowerCase() !== 'svg' || parsed.querySelector('parsererror')) {
    container.replaceChildren();
    return false;
  }
  const targetDoc = container.ownerDocument;
  const imported = targetDoc.importNode(root, true);
  container.replaceChildren(imported);
  return true;
}
