import { VOID_HTML_TAGS } from './html-tag-tree.helper';
import {
  HtmlPreviewOptions,
  MarkdownHeading,
  MarkdownRenderResult,
} from './structured-modes.models';
import { encodeXmlEntities } from './structured-xml.helper';

// ============================================================================
// HTML & Emmet
// ============================================================================

interface EmmetNode {
  tag: string;
  id: string | null;
  classes: string[];
  attrs: [string, string][];
  text: string | null;
  count: number;
  children: EmmetNode[];
}

function splitEmmetTopLevel(input: string, delimiter: string): string[] {
  const parts: string[] = [];
  let current = '';
  let bracketDepth = 0;
  let braceDepth = 0;
  let quote: string | null = null;

  for (const ch of input) {
    if (quote) {
      current += ch;
      if (ch === quote) {
        quote = null;
      }
      continue;
    }
    if (ch === '"' || ch === "'") {
      quote = ch;
      current += ch;
      continue;
    }
    if (ch === '[') {
      bracketDepth += 1;
    } else if (ch === ']') {
      bracketDepth = Math.max(0, bracketDepth - 1);
    } else if (ch === '{') {
      braceDepth += 1;
    } else if (ch === '}') {
      braceDepth = Math.max(0, braceDepth - 1);
    }

    if (ch === delimiter && bracketDepth === 0 && braceDepth === 0) {
      parts.push(current.trim());
      current = '';
    } else {
      current += ch;
    }
  }
  if (current.trim()) {
    parts.push(current.trim());
  }
  return parts;
}

function parseEmmetAttrs(block: string): [string, string][] {
  const attrs: [string, string][] = [];
  let i = 0;
  while (i < block.length) {
    while (i < block.length && /\s/.test(block[i] ?? '')) {
      i += 1;
    }
    if (i >= block.length) {
      break;
    }
    const nameStart = i;
    while (i < block.length && !/\s|=/.test(block[i] ?? '')) {
      i += 1;
    }
    const name = block.slice(nameStart, i);
    while (i < block.length && /\s/.test(block[i] ?? '')) {
      i += 1;
    }
    let value = '';
    if (block[i] === '=') {
      i += 1;
      while (i < block.length && /\s/.test(block[i] ?? '')) {
        i += 1;
      }
      const q = block[i];
      if (q === '"' || q === "'") {
        i += 1;
        const valStart = i;
        while (i < block.length && block[i] !== q) {
          i += 1;
        }
        value = block.slice(valStart, i);
        if (block[i] === q) {
          i += 1;
        }
      } else {
        const valStart = i;
        while (i < block.length && !/\s/.test(block[i] ?? '')) {
          i += 1;
        }
        value = block.slice(valStart, i);
      }
    }
    if (name) {
      attrs.push([name, value]);
    }
  }
  return attrs;
}

function parseEmmetSegment(token: string): { node: EmmetNode | null; error: string | null } {
  const raw = token.trim();
  if (!raw) {
    return { node: null, error: 'Empty Emmet segment' };
  }
  let i = 0;
  let tag = '';
  while (i < raw.length && /[A-Za-z0-9:-]/.test(raw[i] ?? '')) {
    tag += raw[i];
    i += 1;
  }

  let id: string | null = null;
  const classes: string[] = [];
  const attrs: [string, string][] = [];
  let text: string | null = null;
  let count = 1;

  while (i < raw.length) {
    const ch = raw[i];
    if (ch === '.') {
      i += 1;
      const start = i;
      while (i < raw.length && /[A-Za-z0-9_$-]/.test(raw[i] ?? '')) {
        i += 1;
      }
      const cls = raw.slice(start, i);
      if (!cls) {
        return { node: null, error: "Expected class name after '.'" };
      }
      classes.push(cls);
    } else if (ch === '#') {
      i += 1;
      const start = i;
      while (i < raw.length && /[A-Za-z0-9_$-]/.test(raw[i] ?? '')) {
        i += 1;
      }
      const val = raw.slice(start, i);
      if (!val) {
        return { node: null, error: "Expected id after '#'" };
      }
      id = val;
    } else if (ch === '[') {
      const closeIdx = raw.indexOf(']', i + 1);
      if (closeIdx === -1) {
        return { node: null, error: "Unterminated '[' in Emmet abbreviation" };
      }
      attrs.push(...parseEmmetAttrs(raw.slice(i + 1, closeIdx)));
      i = closeIdx + 1;
    } else if (ch === '{') {
      const closeIdx = raw.indexOf('}', i + 1);
      if (closeIdx === -1) {
        return { node: null, error: "Unterminated '{' in Emmet abbreviation" };
      }
      text = raw.slice(i + 1, closeIdx);
      i = closeIdx + 1;
    } else if (ch === '*') {
      i += 1;
      const start = i;
      while (i < raw.length && /\d/.test(raw[i] ?? '')) {
        i += 1;
      }
      const parsed = Number.parseInt(raw.slice(start, i), 10);
      if (!Number.isFinite(parsed) || parsed < 1 || parsed > 100) {
        return { node: null, error: 'Emmet multiplier must be between 1 and 100' };
      }
      count = parsed;
    } else {
      return { node: null, error: `Unexpected character '${ch}' in Emmet abbreviation` };
    }
  }

  return {
    node: { tag: tag || 'div', id, classes, attrs, text, count, children: [] },
    error: null,
  };
}

function renderEmmetNode(node: EmmetNode, depth: number, out: string[]): void {
  const indent = '  '.repeat(depth);
  const voidTag = VOID_HTML_TAGS.has(node.tag.toLowerCase());

  for (let idx = 1; idx <= node.count; idx += 1) {
    const sub = (tpl: string): string => tpl.replaceAll('$', String(idx));
    let open = `<${node.tag}`;
    if (node.id !== null) {
      open += ` id="${encodeXmlEntities(sub(node.id))}"`;
    }
    if (node.classes.length > 0) {
      open += ` class="${encodeXmlEntities(node.classes.map(sub).join(' '))}"`;
    }
    for (const [k, v] of node.attrs) {
      open += ` ${k}="${encodeXmlEntities(sub(v))}"`;
    }
    open += '>';

    if (voidTag) {
      out.push(`${indent}${open}`);
      continue;
    }
    const text = node.text !== null ? encodeXmlEntities(sub(node.text)) : '';
    if (node.children.length === 0) {
      out.push(`${indent}${open}${text}</${node.tag}>`);
    } else {
      out.push(`${indent}${open}`);
      if (text) {
        out.push(`${indent}  ${text}`);
      }
      for (const child of node.children) {
        renderEmmetNode(child, depth + 1, out);
      }
      out.push(`${indent}</${node.tag}>`);
    }
  }
}

export function expandEmmet(abbr: string): { html: string; error: string | null } {
  const trimmed = abbr.trim();
  if (!trimmed) {
    return { html: '', error: 'Emmet abbreviation cannot be empty' };
  }
  const siblings = splitEmmetTopLevel(trimmed, '+');
  const roots: EmmetNode[] = [];

  for (const part of siblings) {
    const chain = splitEmmetTopLevel(part, '>');
    const nodes: EmmetNode[] = [];
    for (const seg of chain) {
      const parsed = parseEmmetSegment(seg);
      if (parsed.error || !parsed.node) {
        return { html: '', error: parsed.error ?? 'Invalid Emmet abbreviation' };
      }
      nodes.push(parsed.node);
    }
    while (nodes.length > 1) {
      const child = nodes.pop();
      const parent = nodes[nodes.length - 1];
      if (child && parent) {
        parent.children.push(child);
      }
    }
    if (nodes[0]) {
      roots.push(nodes[0]);
    }
  }

  const lines: string[] = [];
  for (const root of roots) {
    renderEmmetNode(root, 0, lines);
  }
  return { html: lines.join('\n'), error: null };
}

export function buildSafeHtmlPreview(html: string, options?: Partial<HtmlPreviewOptions>): string {
  const darkMode = options?.darkMode ?? false;
  const allowInlineScripts = options?.allowInlineScripts ?? false;
  const viewportWidth = options?.viewportWidth ?? null;

  const scriptPolicy = allowInlineScripts ? "script-src 'unsafe-inline'" : "script-src 'none'";
  const csp = `default-src 'none'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; ${scriptPolicy};`;
  let cleaned = html;
  for (let pass = 0; pass < 4; pass += 1) {
    const prev = cleaned;
    cleaned = cleaned.replace(/<base\b[^>]*>/gi, '');
    cleaned = cleaned.replace(/<meta\b[^>]*http-equiv\s*=\s*['"]?refresh[^>]*>/gi, '');
    if (!allowInlineScripts) {
      cleaned = cleaned.replace(/<script\b[^>]*>[\s\S]*?<\/script\s*>/gi, '');
      cleaned = cleaned.replace(/<\/?script\b[^>]*>/gi, '');
      cleaned = cleaned.replace(/\s+on[a-z0-9_-]+\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+)/gi, '');
      cleaned = cleaned.replace(
        // eslint-disable-next-line no-control-regex
        /(?:j[\s\u0000-\u001f]*a[\s\u0000-\u001f]*v[\s\u0000-\u001f]*a[\s\u0000-\u001f]*s[\s\u0000-\u001f]*c[\s\u0000-\u001f]*r[\s\u0000-\u001f]*i[\s\u0000-\u001f]*p[\s\u0000-\u001f]*t|v[\s\u0000-\u001f]*b[\s\u0000-\u001f]*s[\s\u0000-\u001f]*c[\s\u0000-\u001f]*r[\s\u0000-\u001f]*i[\s\u0000-\u001f]*p[\s\u0000-\u001f]*t|data\s*:\s*(?:text\/html|image\/svg\+xml))\s*:?/gi,
        'blocked:',
      );
    }
    if (cleaned === prev) {
      break;
    }
  }

  const scheme = darkMode ? 'dark' : 'light';
  const rootStyle =
    typeof document !== 'undefined' && typeof getComputedStyle === 'function'
      ? getComputedStyle(document.documentElement)
      : null;
  const bg = rootStyle?.getPropertyValue('--ed-bg').trim() || 'Canvas';
  const fg = rootStyle?.getPropertyValue('--ed-text').trim() || 'CanvasText';
  const border = rootStyle?.getPropertyValue('--dc-border').trim() || 'ButtonBorder';
  const widthCss = viewportWidth ? `max-width: ${viewportWidth}px; margin: 0 auto;` : '';

  return [
    '<!DOCTYPE html>',
    '<html lang="en">',
    '<head>',
    '<meta charset="utf-8">',
    `<meta http-equiv="Content-Security-Policy" content="${csp}">`,
    '<style>',
    `:root { color-scheme: ${scheme}; }`,
    `html, body { margin: 0; padding: 12px; background: ${bg}; color: ${fg}; font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif; line-height: 1.5; ${widthCss} }`,
    'table { border-collapse: collapse; width: 100%; }',
    `th, td { border: 1px solid ${border}; padding: 6px 10px; }`,
    '</style>',
    '</head>',
    '<body>',
    cleaned,
    '</body>',
    '</html>',
  ].join('\n');
}

// ============================================================================
// Markdown GFM
// ============================================================================

function slugifyHeading(text: string, seen: Map<string, number>): string {
  const base =
    text
      .trim()
      .toLowerCase()
      .replace(/[^a-z0-9\s_-]/g, '')
      .replace(/[\s_-]+/g, '-')
      .replace(/^-+|-+$/g, '') || 'section';
  const count = seen.get(base) ?? 0;
  seen.set(base, count + 1);
  return count === 0 ? base : `${base}-${count}`;
}

function isSafeMarkdownUrl(url: string): boolean {
  // Strip ASCII control characters and whitespace before checking URL scheme.
  // eslint-disable-next-line no-control-regex
  const cleaned = url.replace(/[\u0000-\u001f\u007f\s]+/g, '').toLowerCase();
  if (!cleaned) {
    return false;
  }
  if (
    cleaned.startsWith('javascript:') ||
    cleaned.startsWith('vbscript:') ||
    cleaned.startsWith('data:text/html') ||
    cleaned.startsWith('data:image/svg+xml')
  ) {
    return false;
  }
  if (
    cleaned.startsWith('http://') ||
    cleaned.startsWith('https://') ||
    cleaned.startsWith('mailto:') ||
    cleaned.startsWith('#') ||
    cleaned.startsWith('/') ||
    cleaned.startsWith('./') ||
    cleaned.startsWith('../') ||
    /^data:image\/(?:png|jpeg|jpg|gif|webp);/i.test(cleaned)
  ) {
    return true;
  }
  const beforeDelim = cleaned.split(/[/?#]/, 1)[0] ?? cleaned;
  return !beforeDelim.includes(':');
}

// --- Raw HTML embedded in Markdown (GitHub-style READMEs) -------------------------------------
// The renderer passes embedded HTML through verbatim. Its output is therefore UNTRUSTED markup and
// must only ever reach the DOM through `mountSanitizedHtml` / `[dcSafeHtml]` (allowlist sanitizer).

const MD_HTML_ATTR_SRC =
  String.raw`\s+[A-Za-z_:][\w.:-]*(?:\s*=\s*(?:"[^"]*"|'[^']*'|[^\s"'=<>` + '`' + String.raw`]+))?`;
const MD_HTML_OPEN_TAG_SRC = String.raw`<[A-Za-z][A-Za-z0-9-]*(?:${MD_HTML_ATTR_SRC})*\s*\/?>`;
const MD_HTML_CLOSE_TAG_SRC = String.raw`<\/[A-Za-z][A-Za-z0-9-]*\s*>`;
const MD_HTML_COMMENT_SRC = String.raw`<!--[\s\S]*?-->`;

const MD_INLINE_HTML_RE = new RegExp(
  `(?:${MD_HTML_OPEN_TAG_SRC}|${MD_HTML_CLOSE_TAG_SRC}|${MD_HTML_COMMENT_SRC})`,
  'y',
);
const MD_ENTITY_RE = /&(?:[A-Za-z][A-Za-z0-9]{1,31}|#[0-9]{1,7}|#[xX][0-9A-Fa-f]{1,6});/y;
const MD_AUTOLINK_RE = /<(https?:\/\/[^\s<>]+)>/y;

/** CommonMark "type 6" block-level tag names: a line starting with one of them opens an HTML block. */
const MD_HTML_BLOCK_TAGS =
  'address|article|aside|base|basefont|blockquote|body|caption|center|col|colgroup|dd|details|dialog|dir|div|dl|dt|fieldset|figcaption|figure|footer|form|frame|frameset|h[1-6]|head|header|hr|html|iframe|legend|li|link|main|menu|menuitem|nav|noframes|ol|optgroup|option|p|search|section|summary|table|tbody|td|tfoot|th|thead|title|tr|track|ul';
const MD_HTML_BLOCK_START_RE = new RegExp(
  String.raw`^<\/?(?:${MD_HTML_BLOCK_TAGS})(?:\s|\/?>|$)`,
  'i',
);
const MD_HTML_VERBATIM_START_RE = /^<(pre|script|style|textarea)(?:\s|>|$)/i;
/** CommonMark "type 7": a line consisting of exactly one complete open or close tag. */
const MD_HTML_LONE_TAG_RE = new RegExp(
  `^(?:${MD_HTML_OPEN_TAG_SRC}|${MD_HTML_CLOSE_TAG_SRC})\\s*$`,
);

type MdHtmlBlockKind = 'comment' | 'verbatim' | 'block' | 'lone';

function detectMdHtmlBlock(trimmedLine: string): MdHtmlBlockKind | null {
  if (!trimmedLine.startsWith('<')) {
    return null;
  }
  if (trimmedLine.startsWith('<!--')) {
    return 'comment';
  }
  if (MD_HTML_VERBATIM_START_RE.test(trimmedLine)) {
    return 'verbatim';
  }
  if (MD_HTML_BLOCK_START_RE.test(trimmedLine)) {
    return 'block';
  }
  return MD_HTML_LONE_TAG_RE.test(trimmedLine) ? 'lone' : null;
}

/** Reads the raw HTML block starting at `start`; returns its lines and the index after the block. */
function readMdHtmlBlock(
  lines: readonly string[],
  start: number,
  kind: MdHtmlBlockKind,
): { readonly raw: string; readonly next: number } {
  const out: string[] = [];
  let i = start;
  if (kind === 'comment' || kind === 'verbatim') {
    const first = (lines[start] ?? '').trimStart();
    const tag = kind === 'verbatim' ? (MD_HTML_VERBATIM_START_RE.exec(first)?.[1] ?? 'pre') : '';
    const endMarker = kind === 'comment' ? '-->' : `</${tag.toLowerCase()}`;
    while (i < lines.length) {
      const cur = lines[i] ?? '';
      out.push(cur);
      i += 1;
      const haystack = i - 1 === start && kind === 'comment' ? cur.trimStart().slice(4) : cur;
      if (haystack.toLowerCase().includes(endMarker)) {
        break;
      }
    }
  } else {
    while (i < lines.length && (lines[i] ?? '').trim()) {
      out.push(lines[i] ?? '');
      i += 1;
    }
  }
  return { raw: out.join('\n'), next: i };
}

function renderMarkdownInline(text: string): string {
  let out = '';
  let i = 0;

  while (i < text.length) {
    if (text[i] === '`') {
      const end = text.indexOf('`', i + 1);
      if (end !== -1) {
        out += `<code>${encodeXmlEntities(text.slice(i + 1, end))}</code>`;
        i = end + 1;
        continue;
      }
    }

    if (text[i] === '<') {
      MD_AUTOLINK_RE.lastIndex = i;
      const autolink = MD_AUTOLINK_RE.exec(text);
      if (autolink) {
        const url = encodeXmlEntities(autolink[1] ?? '');
        out += `<a href="${url}" rel="noopener noreferrer">${url}</a>`;
        i += autolink[0].length;
        continue;
      }
      MD_INLINE_HTML_RE.lastIndex = i;
      const rawTag = MD_INLINE_HTML_RE.exec(text);
      if (rawTag) {
        out += rawTag[0];
        i += rawTag[0].length;
        continue;
      }
    }

    if (text[i] === '&') {
      MD_ENTITY_RE.lastIndex = i;
      const entity = MD_ENTITY_RE.exec(text);
      if (entity) {
        out += entity[0];
        i += entity[0].length;
        continue;
      }
    }

    if (text[i] === '!' && text[i + 1] === '[') {
      const closeBracket = text.indexOf(']', i + 2);
      if (closeBracket !== -1 && text[closeBracket + 1] === '(') {
        const closeParen = text.indexOf(')', closeBracket + 2);
        if (closeParen !== -1) {
          const alt = text.slice(i + 2, closeBracket);
          const url = text.slice(closeBracket + 2, closeParen).trim();
          out += isSafeMarkdownUrl(url)
            ? `<img src="${encodeXmlEntities(url)}" alt="${encodeXmlEntities(alt)}" />`
            : encodeXmlEntities(alt);
          i = closeParen + 1;
          continue;
        }
      }
    }

    if (text[i] === '[') {
      const closeBracket = text.indexOf(']', i + 1);
      if (closeBracket !== -1 && text[closeBracket + 1] === '(') {
        const closeParen = text.indexOf(')', closeBracket + 2);
        if (closeParen !== -1) {
          const label = text.slice(i + 1, closeBracket);
          const url = text.slice(closeBracket + 2, closeParen).trim();
          out += isSafeMarkdownUrl(url)
            ? `<a href="${encodeXmlEntities(url)}" rel="noopener noreferrer">${renderMarkdownInline(label)}</a>`
            : renderMarkdownInline(label);
          i = closeParen + 1;
          continue;
        }
      }
    }

    if ((text[i] === '*' && text[i + 1] === '*') || (text[i] === '_' && text[i + 1] === '_')) {
      const marker = text.slice(i, i + 2);
      const end = text.indexOf(marker, i + 2);
      if (end !== -1) {
        out += `<strong>${renderMarkdownInline(text.slice(i + 2, end))}</strong>`;
        i = end + 2;
        continue;
      }
    }

    if (text[i] === '~' && text[i + 1] === '~') {
      const end = text.indexOf('~~', i + 2);
      if (end !== -1) {
        out += `<del>${renderMarkdownInline(text.slice(i + 2, end))}</del>`;
        i = end + 2;
        continue;
      }
    }

    if (text[i] === '*' || text[i] === '_') {
      const marker = text[i] ?? '*';
      const end = text.indexOf(marker, i + 1);
      if (end > i + 1) {
        out += `<em>${renderMarkdownInline(text.slice(i + 1, end))}</em>`;
        i = end + 1;
        continue;
      }
    }

    out += encodeXmlEntities(text[i] ?? '');
    i += 1;
  }

  return out;
}

function splitMdTableRow(line: string): string[] {
  return line
    .trim()
    .replace(/^\|/, '')
    .replace(/\|$/, '')
    .split('|')
    .map((c) => c.trim());
}

function parseMdTableAligns(line: string): string[] | null {
  if (!line.includes('-') || !line.includes('|')) {
    return null;
  }
  const cells = splitMdTableRow(line);
  if (cells.length === 0) {
    return null;
  }
  const aligns: string[] = [];
  for (const cell of cells) {
    if (!/^:?-{3,}:?$/.test(cell)) {
      return null;
    }
    if (cell.startsWith(':') && cell.endsWith(':')) {
      aligns.push('center');
    } else if (cell.startsWith(':')) {
      aligns.push('left');
    } else if (cell.endsWith(':')) {
      aligns.push('right');
    } else {
      aligns.push('');
    }
  }
  return aligns;
}

export function extractMarkdownToc(input: string): MarkdownHeading[] {
  const lines = input.split(/\r?\n/);
  const toc: MarkdownHeading[] = [];
  const seen = new Map<string, number>();
  let fenceChar: string | null = null;
  let fenceLen = 0;

  for (let idx = 0; idx < lines.length; idx += 1) {
    const line = lines[idx] ?? '';
    const trimmed = line.trimStart();
    if (fenceChar) {
      if (trimmed.startsWith(fenceChar.repeat(fenceLen)) && !trimmed.slice(fenceLen).trim()) {
        fenceChar = null;
      }
      continue;
    }
    const fenceMatch = /^(`{3,}|~{3,})/.exec(trimmed);
    if (fenceMatch) {
      fenceChar = fenceMatch[1]?.[0] ?? '`';
      fenceLen = fenceMatch[1]?.length ?? 3;
      continue;
    }
    const headingMatch = /^(#{1,6})\s+(.+?)\s*#*$/.exec(trimmed);
    if (headingMatch) {
      const level = headingMatch[1]?.length ?? 1;
      const text = headingMatch[2]?.trim() ?? '';
      if (text) {
        toc.push({ level, text, slug: slugifyHeading(text, seen), line: idx + 1 });
      }
    }
  }

  return toc;
}

export function renderMarkdownGfm(input: string): MarkdownRenderResult {
  const lines = input.split(/\r?\n/);
  const blocks: string[] = [];
  const toc: MarkdownHeading[] = [];
  const mermaidBlocks: string[] = [];
  const seen = new Map<string, number>();
  let taskTotal = 0;
  let taskCompleted = 0;

  let i = 0;
  while (i < lines.length) {
    const line = lines[i] ?? '';
    const trimmed = line.trimStart();
    const lineNo = i + 1;

    if (!trimmed) {
      i += 1;
      continue;
    }

    // Fenced code / Mermaid
    const fenceMatch = /^(`{3,}|~{3,})\s*([A-Za-z0-9_+-]*)/.exec(trimmed);
    if (fenceMatch) {
      const fenceChar = fenceMatch[1]?.[0] ?? '`';
      const fenceLen = fenceMatch[1]?.length ?? 3;
      const lang = (fenceMatch[2] ?? '').toLowerCase();
      i += 1;
      const codeLines: string[] = [];
      while (i < lines.length) {
        const cur = (lines[i] ?? '').trim();
        if (cur.startsWith(fenceChar.repeat(fenceLen)) && !cur.replaceAll(fenceChar, '').trim()) {
          i += 1;
          break;
        }
        codeLines.push(lines[i] ?? '');
        i += 1;
      }
      const rawCode = codeLines.join('\n');
      const escaped = encodeXmlEntities(rawCode);
      if (lang === 'mermaid') {
        mermaidBlocks.push(rawCode);
        blocks.push(
          `<div class="dc-mermaid-block" data-mermaid="true" data-source-line="${lineNo}"><div class="dc-mermaid-header">Mermaid Diagram</div><pre class="dc-mermaid-source">${escaped}</pre></div>`,
        );
      } else {
        const cls = lang ? ` class="language-${lang}"` : '';
        blocks.push(
          `<pre class="dc-md-pre" data-source-line="${lineNo}"><code${cls}>${escaped}</code></pre>`,
        );
      }
      continue;
    }

    // Raw HTML block (passed through; sanitized when mounted)
    const htmlKind = detectMdHtmlBlock(trimmed);
    if (htmlKind) {
      const block = readMdHtmlBlock(lines, i, htmlKind);
      blocks.push(block.raw);
      i = block.next;
      continue;
    }

    // Heading
    const headingMatch = /^(#{1,6})\s+(.+?)\s*#*$/.exec(trimmed);
    if (headingMatch) {
      const level = headingMatch[1]?.length ?? 1;
      const text = headingMatch[2]?.trim() ?? '';
      const slug = slugifyHeading(text, seen);
      toc.push({ level, text, slug, line: lineNo });
      blocks.push(
        `<h${level} id="${slug}" data-source-line="${lineNo}">${renderMarkdownInline(text)}</h${level}>`,
      );
      i += 1;
      continue;
    }

    // Horizontal rule
    if (/^(-{3,}|\*{3,}|_{3,})$/.test(trimmed.replace(/\s+/g, ''))) {
      blocks.push(`<hr data-source-line="${lineNo}" />`);
      i += 1;
      continue;
    }

    // GFM Table
    const nextLine = lines[i + 1];
    if (nextLine !== undefined && line.includes('|')) {
      const aligns = parseMdTableAligns(nextLine);
      if (aligns) {
        const headers = splitMdTableRow(line);
        i += 2;
        let tbl = `<table data-source-line="${lineNo}"><thead><tr>`;
        headers.forEach((h, idx) => {
          const align = aligns[idx] ? ` style="text-align:${aligns[idx]}"` : '';
          tbl += `<th${align}>${renderMarkdownInline(h)}</th>`;
        });
        tbl += '</tr></thead><tbody>';
        while (i < lines.length && (lines[i] ?? '').trim() && (lines[i] ?? '').includes('|')) {
          const cells = splitMdTableRow(lines[i] ?? '');
          tbl += '<tr>';
          headers.forEach((_, idx) => {
            const align = aligns[idx] ? ` style="text-align:${aligns[idx]}"` : '';
            tbl += `<td${align}>${renderMarkdownInline(cells[idx] ?? '')}</td>`;
          });
          tbl += '</tr>';
          i += 1;
        }
        tbl += '</tbody></table>';
        blocks.push(tbl);
        continue;
      }
    }

    // Blockquote
    if (trimmed.startsWith('>')) {
      const qLines: string[] = [];
      while (i < lines.length && (lines[i] ?? '').trimStart().startsWith('>')) {
        const content = (lines[i] ?? '').trimStart().replace(/^>\s?/, '');
        qLines.push(renderMarkdownInline(content));
        i += 1;
      }
      blocks.push(
        `<blockquote data-source-line="${lineNo}"><p>${qLines.join('<br />')}</p></blockquote>`,
      );
      continue;
    }

    // Task list
    if (/^[-*+]\s+\[[ xX]\](\s|$)/.test(trimmed)) {
      let listHtml = `<ul class="dc-md-task-list" data-source-line="${lineNo}">`;
      while (i < lines.length) {
        const taskMatch = /^[-*+]\s+\[([ xX])\](?:\s+(.*))?$/.exec((lines[i] ?? '').trimStart());
        if (!taskMatch) {
          break;
        }
        const checked = (taskMatch[1] ?? '').toLowerCase() === 'x';
        taskTotal += 1;
        if (checked) {
          taskCompleted += 1;
        }
        const body = taskMatch[2] ?? '';
        listHtml += `<li class="dc-md-task-item"><input type="checkbox" disabled${checked ? ' checked' : ''} /> <span>${renderMarkdownInline(body)}</span></li>`;
        i += 1;
      }
      listHtml += '</ul>';
      blocks.push(listHtml);
      continue;
    }

    // Unordered list
    if (/^[-*+]\s+/.test(trimmed)) {
      let listHtml = `<ul data-source-line="${lineNo}">`;
      while (i < lines.length) {
        const cur = (lines[i] ?? '').trimStart();
        if (/^[-*+]\s+\[[ xX]\](\s|$)/.test(cur)) {
          break;
        }
        const m = /^[-*+]\s+(.*)$/.exec(cur);
        if (!m) {
          break;
        }
        listHtml += `<li>${renderMarkdownInline(m[1] ?? '')}</li>`;
        i += 1;
      }
      listHtml += '</ul>';
      blocks.push(listHtml);
      continue;
    }

    // Ordered list
    if (/^\d+[.)]\s+/.test(trimmed)) {
      let listHtml = `<ol data-source-line="${lineNo}">`;
      while (i < lines.length) {
        const m = /^\d+[.)]\s+(.*)$/.exec((lines[i] ?? '').trimStart());
        if (!m) {
          break;
        }
        listHtml += `<li>${renderMarkdownInline(m[1] ?? '')}</li>`;
        i += 1;
      }
      listHtml += '</ol>';
      blocks.push(listHtml);
      continue;
    }

    // Paragraph
    const paraLines: string[] = [];
    while (i < lines.length) {
      const cur = (lines[i] ?? '').trimStart();
      if (
        !cur ||
        /^(#{1,6})\s+/.test(cur) ||
        /^(`{3,}|~{3,})/.test(cur) ||
        cur.startsWith('>') ||
        /^[-*+]\s+/.test(cur) ||
        /^\d+[.)]\s+/.test(cur) ||
        /^(-{3,}|\*{3,}|_{3,})$/.test(cur.replace(/\s+/g, ''))
      ) {
        break;
      }
      // Block-level HTML may interrupt a paragraph; a lone inline tag line may not.
      const curHtml = paraLines.length > 0 ? detectMdHtmlBlock(cur) : null;
      if (curHtml && curHtml !== 'lone') {
        break;
      }
      const peek = lines[i + 1];
      if (peek !== undefined && cur.includes('|') && parseMdTableAligns(peek)) {
        break;
      }
      paraLines.push(cur);
      i += 1;
    }
    if (paraLines.length > 0) {
      // Rendered as one unit so inline HTML tags may span several source lines.
      blocks.push(
        `<p data-source-line="${lineNo}">${renderMarkdownInline(paraLines.join('\n'))}</p>`,
      );
    }
  }

  return {
    html: blocks.join('\n'),
    toc,
    mermaidBlocks,
    taskTotal,
    taskCompleted,
  };
}
