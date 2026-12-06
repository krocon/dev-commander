/**
 * Unified allowlist HTML & SVG sanitizer for Super-Editor previews.
 *
 * Follows Modern Web Guidance (`sanitize-untrusted-html`, `security`):
 * - Strips ASCII control characters (`\x00-\x1F`, `\x7F`) and whitespace before URL scheme checks.
 * - Strictly blocks `javascript:`, `vbscript:`, `data:text/html`, and `data:image/svg+xml`.
 * - Never writes untrusted strings to `innerHTML`; builds clean DOM nodes via `DOMParser`
 *   (or native `Element.prototype.setHTML` where available) and mounts via `replaceChildren`.
 */

// eslint-disable-next-line no-control-regex
const CONTROL_AND_WHITESPACE_RE = /[\u0000-\u001f\u007f\s]+/g;

const ALLOWED_HTML_TAGS = new Set<string>([
  'h1',
  'h2',
  'h3',
  'h4',
  'h5',
  'h6',
  'p',
  'br',
  'hr',
  'ul',
  'ol',
  'li',
  'blockquote',
  'pre',
  'code',
  'strong',
  'b',
  'em',
  'i',
  'del',
  's',
  'u',
  'mark',
  'sub',
  'sup',
  'a',
  'img',
  'table',
  'thead',
  'tbody',
  'tfoot',
  'tr',
  'th',
  'td',
  'caption',
  'details',
  'summary',
  'span',
  'div',
  'section',
  'input',
  // Embedded HTML commonly used in GitHub-style READMEs.
  'picture',
  'source',
  'kbd',
  'samp',
  'var',
  'abbr',
  'cite',
  'q',
  'small',
  'ins',
  'strike',
  'tt',
  'dl',
  'dt',
  'dd',
  'figure',
  'figcaption',
  'center',
  'colgroup',
  'col',
  'ruby',
  'rt',
  'rp',
  'wbr',
]);

const DROPPED_SUBTREE_TAGS = new Set<string>([
  'script',
  'style',
  'iframe',
  'object',
  'embed',
  'applet',
  'base',
  'meta',
  'link',
  'form',
  'textarea',
  'select',
  'button',
  'svg',
  'math',
  'template',
  'noscript',
]);

const ALLOWED_HTML_ATTRS = new Set<string>([
  'id',
  'class',
  'title',
  'href',
  'src',
  'alt',
  'width',
  'height',
  'colspan',
  'rowspan',
  'align',
  'valign',
  'span',
  'scope',
  'srcset',
  'media',
  'sizes',
  'lang',
  'dir',
  'type',
  'checked',
  'disabled',
  'start',
  'open',
  'rel',
  'target',
  'data-line',
  'data-mermaid',
  'data-lang',
]);

const ALLOWED_SVG_TAGS = new Set<string>([
  'svg',
  'g',
  'defs',
  'title',
  'desc',
  'path',
  'circle',
  'ellipse',
  'rect',
  'line',
  'polyline',
  'polygon',
  'text',
  'tspan',
  'lineargradient',
  'radialgradient',
  'stop',
  'clippath',
  'mask',
  'pattern',
  'symbol',
  'use',
]);

const ALLOWED_SVG_ATTRS = new Set<string>([
  'xmlns',
  'viewbox',
  'width',
  'height',
  'x',
  'y',
  'x1',
  'y1',
  'x2',
  'y2',
  'cx',
  'cy',
  'r',
  'rx',
  'ry',
  'd',
  'points',
  'fill',
  'fill-opacity',
  'fill-rule',
  'stroke',
  'stroke-width',
  'stroke-linecap',
  'stroke-linejoin',
  'stroke-dasharray',
  'stroke-dashoffset',
  'stroke-opacity',
  'opacity',
  'transform',
  'preserveaspectratio',
  'id',
  'class',
  'offset',
  'stop-color',
  'stop-opacity',
  'gradientunits',
  'gradienttransform',
  'clip-path',
  'clip-rule',
  'mask',
  'font-family',
  'font-size',
  'font-weight',
  'text-anchor',
  'dominant-baseline',
  'dx',
  'dy',
  'href',
  'xlink:href',
]);

const EMPTY_SAFE_SVG = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"></svg>';

export function isSafePreviewUrl(rawUrl: string, allowRasterDataImage = false): boolean {
  const cleaned = rawUrl.replace(CONTROL_AND_WHITESPACE_RE, '').toLowerCase();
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
    cleaned.startsWith('../')
  ) {
    return true;
  }
  if (allowRasterDataImage && /^data:image\/(?:png|jpeg|jpg|gif|webp);/i.test(cleaned)) {
    return true;
  }
  const beforeDelim = cleaned.split(/[/?#]/, 1)[0] ?? cleaned;
  return !beforeDelim.includes(':');
}

/**
 * Validates a `srcset` list (`url [descriptor], ...`). Every candidate URL must be a safe,
 * non-`data:` preview URL; otherwise the whole attribute is rejected.
 */
export function isSafePreviewSrcset(rawSrcset: string): boolean {
  const candidates = rawSrcset
    .split(',')
    .map((c) => c.trim())
    .filter((c) => c.length > 0);
  if (candidates.length === 0) {
    return false;
  }
  return candidates.every((candidate) => {
    const url = candidate.split(/\s+/, 1)[0] ?? '';
    return isSafePreviewUrl(url, false);
  });
}

function sanitizeHtmlNode(node: Node, targetDoc: Document): Node | null {
  if (node.nodeType === 3) {
    return targetDoc.createTextNode(node.textContent ?? '');
  }
  if (node.nodeType !== 1) {
    return null;
  }

  const el = node as Element;
  const tag = el.tagName.toLowerCase();
  if (DROPPED_SUBTREE_TAGS.has(tag)) {
    return null;
  }

  if (!ALLOWED_HTML_TAGS.has(tag)) {
    // Unwrap unknown non-dangerous inline wrappers to preserve plain text safely.
    const frag = targetDoc.createDocumentFragment();
    for (const child of Array.from(el.childNodes)) {
      const cleanChild = sanitizeHtmlNode(child, targetDoc);
      if (cleanChild) {
        frag.appendChild(cleanChild);
      }
    }
    return frag;
  }

  // Only allow read-only task-list checkboxes for `<input>`.
  if (tag === 'input' && (el.getAttribute('type') ?? '').toLowerCase() !== 'checkbox') {
    return null;
  }

  const cleanEl = targetDoc.createElement(tag);
  for (const attr of Array.from(el.attributes)) {
    const name = attr.name.toLowerCase();
    if (name.startsWith('on') || !ALLOWED_HTML_ATTRS.has(name)) {
      continue;
    }
    if (name === 'href') {
      if (!isSafePreviewUrl(attr.value, false)) {
        continue;
      }
      cleanEl.setAttribute('href', attr.value.trim());
      cleanEl.setAttribute('rel', 'noopener noreferrer');
      continue;
    }
    if (name === 'src') {
      if (tag !== 'img' || !isSafePreviewUrl(attr.value, true)) {
        continue;
      }
      cleanEl.setAttribute('src', attr.value.trim());
      continue;
    }
    if (name === 'srcset') {
      if ((tag !== 'img' && tag !== 'source') || !isSafePreviewSrcset(attr.value)) {
        continue;
      }
      cleanEl.setAttribute('srcset', attr.value.trim());
      continue;
    }
    if (name === 'type' && tag !== 'input' && tag !== 'source' && tag !== 'ol') {
      continue;
    }
    if (tag === 'input' && name === 'type') {
      cleanEl.setAttribute('type', 'checkbox');
      cleanEl.setAttribute('disabled', '');
      continue;
    }
    cleanEl.setAttribute(name, attr.value);
  }

  if (tag === 'input') {
    cleanEl.setAttribute('disabled', '');
  }

  for (const child of Array.from(el.childNodes)) {
    const cleanChild = sanitizeHtmlNode(child, targetDoc);
    if (cleanChild) {
      cleanEl.appendChild(cleanChild);
    }
  }
  return cleanEl;
}

/**
 * Sanitizes an untrusted HTML string into a clean `DocumentFragment` using an allowlist DOM walk.
 */
export function sanitizeHtmlToFragment(rawHtml: string, targetDoc?: Document): DocumentFragment {
  const doc = targetDoc ?? (typeof document !== 'undefined' ? document : null);
  if (!doc || typeof DOMParser === 'undefined') {
    const fallbackDoc = doc;
    if (!fallbackDoc) {
      throw new Error('DOM environment is unavailable');
    }
    const frag = fallbackDoc.createDocumentFragment();
    frag.appendChild(fallbackDoc.createTextNode(rawHtml));
    return frag;
  }

  const parser = new DOMParser();
  const parsed = parser.parseFromString(rawHtml, 'text/html');
  const frag = doc.createDocumentFragment();
  for (const child of Array.from(parsed.body.childNodes)) {
    const cleanChild = sanitizeHtmlNode(child, doc);
    if (cleanChild) {
      frag.appendChild(cleanChild);
    }
  }
  return frag;
}

/**
 * Safely mounts sanitized HTML into `container` without ever assigning to `innerHTML`.
 */
export function mountSanitizedHtml(container: HTMLElement, rawHtml: string): void {
  const ownerDoc = container.ownerDocument;
  const setHtmlFn = (
    container as HTMLElement & {
      setHTML?: (input: string, options?: { sanitizer?: unknown }) => void;
    }
  ).setHTML;

  if (typeof setHtmlFn === 'function') {
    setHtmlFn.call(container, rawHtml, {
      sanitizer: {
        elements: Array.from(ALLOWED_HTML_TAGS),
        attributes: Array.from(ALLOWED_HTML_ATTRS),
      },
    });
    // Only read-only task-list checkboxes are permitted, matching the DOM-walk fallback.
    for (const inputEl of Array.from(container.querySelectorAll('input'))) {
      if ((inputEl.getAttribute('type') ?? '').toLowerCase() === 'checkbox') {
        inputEl.setAttribute('disabled', '');
      } else {
        inputEl.remove();
      }
    }
    // Defense-in-depth URL scheme enforcement on mounted links & images.
    for (const el of Array.from(container.querySelectorAll('[href], [src], [srcset]'))) {
      const href = el.getAttribute('href');
      if (href !== null && !isSafePreviewUrl(href, false)) {
        el.removeAttribute('href');
      }
      const src = el.getAttribute('src');
      if (src !== null && (el.localName !== 'img' || !isSafePreviewUrl(src, true))) {
        el.removeAttribute('src');
      }
      const srcset = el.getAttribute('srcset');
      if (
        srcset !== null &&
        ((el.localName !== 'img' && el.localName !== 'source') || !isSafePreviewSrcset(srcset))
      ) {
        el.removeAttribute('srcset');
      }
    }
    return;
  }

  const fragment = sanitizeHtmlToFragment(rawHtml, ownerDoc);
  container.replaceChildren(fragment);
}

const SVG_NS = 'http://www.w3.org/2000/svg';

const CANONICAL_SVG_TAGS: Record<string, string> = {
  lineargradient: 'linearGradient',
  radialgradient: 'radialGradient',
  clippath: 'clipPath',
};

const CANONICAL_SVG_ATTRS: Record<string, string> = {
  viewbox: 'viewBox',
  preserveaspectratio: 'preserveAspectRatio',
  gradientunits: 'gradientUnits',
  gradienttransform: 'gradientTransform',
};

function sanitizeSvgElement(source: Element, targetDoc: Document): Node | null {
  const tagLower = source.localName.toLowerCase();
  if (tagLower === 'a') {
    // Neutralize SVG links while preserving safe visual child geometry (e.g. `<circle>`).
    const frag = targetDoc.createDocumentFragment();
    for (const child of Array.from(source.childNodes)) {
      if (child.nodeType === 1) {
        const cleanChild = sanitizeSvgElement(child as Element, targetDoc);
        if (cleanChild) {
          frag.appendChild(cleanChild);
        }
      }
    }
    return frag;
  }

  if (!ALLOWED_SVG_TAGS.has(tagLower)) {
    return null;
  }

  const canonicalTag = CANONICAL_SVG_TAGS[tagLower] ?? tagLower;
  const cleanEl = targetDoc.createElementNS(SVG_NS, canonicalTag);
  for (const attr of Array.from(source.attributes)) {
    const lowerName = attr.name.toLowerCase();
    if (lowerName === 'xmlns' || lowerName.startsWith('on') || !ALLOWED_SVG_ATTRS.has(lowerName)) {
      continue;
    }
    if (lowerName === 'href' || lowerName === 'xlink:href') {
      // Only permit internal SVG fragment references (`#gradient-id`), never external/script URLs.
      const cleanedVal = attr.value.replace(CONTROL_AND_WHITESPACE_RE, '');
      if (!cleanedVal.startsWith('#') || cleanedVal.length < 2) {
        continue;
      }
      cleanEl.setAttribute('href', cleanedVal);
      continue;
    }
    if (/javascript:|vbscript:|data:text\/html|expression\s*\(/i.test(attr.value)) {
      continue;
    }
    const canonicalAttr = CANONICAL_SVG_ATTRS[lowerName] ?? lowerName;
    cleanEl.setAttribute(canonicalAttr, attr.value);
  }

  for (const child of Array.from(source.childNodes)) {
    if (
      child.nodeType === 3 &&
      (tagLower === 'text' || tagLower === 'tspan' || tagLower === 'title' || tagLower === 'desc')
    ) {
      cleanEl.appendChild(targetDoc.createTextNode(child.textContent ?? ''));
    } else if (child.nodeType === 1) {
      const cleanChild = sanitizeSvgElement(child as Element, targetDoc);
      if (cleanChild) {
        cleanEl.appendChild(cleanChild);
      }
    }
  }

  return cleanEl;
}

/**
 * Strictly parses and rebuilds an SVG document using an allowlist DOM walk, defeating
 * nested tag tricks (`<scr<script>ipt>`), HTML entities, and `on*` / `javascript:` payloads.
 */
export function sanitizeSvgDocument(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) {
    return EMPTY_SAFE_SVG;
  }

  if (typeof DOMParser !== 'undefined' && typeof XMLSerializer !== 'undefined') {
    const parser = new DOMParser();
    let rootSvg: Element | null = null;

    const xmlDoc = parser.parseFromString(trimmed, 'image/svg+xml');
    const hasParserError = xmlDoc.getElementsByTagName('parsererror').length > 0;
    if (!hasParserError && xmlDoc.documentElement?.localName.toLowerCase() === 'svg') {
      rootSvg = xmlDoc.documentElement;
    } else {
      // Malformed SVG (including obfuscated nested-tag XSS payloads): parse leniently as HTML
      // and walk only the sanitized allowlisted `<svg>` subtree.
      const htmlDoc = parser.parseFromString(trimmed, 'text/html');
      rootSvg = htmlDoc.querySelector('svg');
    }

    if (rootSvg) {
      const cleanDoc = parser.parseFromString(EMPTY_SAFE_SVG, 'image/svg+xml');
      const rebuilt = sanitizeSvgElement(rootSvg, cleanDoc);
      if (rebuilt && rebuilt.nodeType === 1) {
        let serialized = new XMLSerializer().serializeToString(rebuilt);
        if (!/\bxmlns\s*=/i.test(serialized)) {
          serialized = serialized.replace(/<svg\b/i, `<svg xmlns="${SVG_NS}"`);
        }
        return serialized;
      }
    }
    return EMPTY_SAFE_SVG;
  }

  // Fallback for non-DOM environments: iterative multi-pass stripping.
  let clean = trimmed;
  for (let pass = 0; pass < 4; pass += 1) {
    const prev = clean;
    clean = clean
      .replace(
        /<(?:script|foreignObject|iframe|object|embed|animate|set)\b[^>]*>[\s\S]*?<\/(?:script|foreignObject|iframe|object|embed|animate|set)\s*>/gi,
        '',
      )
      .replace(/<\/?(?:script|foreignObject|iframe|object|embed|animate|set)\b[^>]*\/?>/gi, '')
      .replace(/\s+on[a-z0-9_-]+\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+)/gi, '')
      .replace(/\s+(?:xlink:)?href\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+)/gi, '');
    if (clean === prev) {
      break;
    }
  }
  if (!/<svg\b/i.test(clean)) {
    return EMPTY_SAFE_SVG;
  }
  if (!/<svg\b[^>]*\bxmlns\s*=/i.test(clean)) {
    clean = clean.replace(/<svg\b/i, `<svg xmlns="${SVG_NS}"`);
  }
  return clean;
}
