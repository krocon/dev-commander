import { ProbeDom, STILL_CSS, markerCss } from './token-probe';

const STYLE_CLASS = 'dc-probe';

/**
 * The browser behind the probe. The markers are style sheets that are switched on for one read;
 * nothing else on the page changes, least of all `<html>`, whose attributes the app watches.
 */
export function realProbeDom(doc: Document, tokens: readonly string[]): ProbeDom {
  const view = doc.defaultView!;
  let all: HTMLStyleElement | null = null;
  let some: HTMLStyleElement | null = null;

  const add = (css: string): HTMLStyleElement => {
    const style = doc.createElement('style');
    style.className = STYLE_CLASS;
    style.textContent = css;
    doc.head.append(style);
    return style;
  };
  const start = (): void => {
    if (!all?.isConnected) {
      add(STILL_CSS);
      all = add(markerCss(tokens));
      some = add('');
      all.sheet!.disabled = true;
      // without transitions from here on, before the first marker is set
      void doc.documentElement.offsetWidth;
    }
  };
  const readWith = <T>(style: HTMLStyleElement, read: () => T): T => {
    style.sheet!.disabled = false;
    try {
      return read();
    } finally {
      style.sheet!.disabled = true;
    }
  };
  /** Boxes of the element's own text. */
  const textBoxes = (el: Element): DOMRect[] =>
    [...el.childNodes].filter(isText).flatMap((node) => {
      const range = doc.createRange();
      range.selectNodeContents(node);
      return typeof range.getClientRects === 'function' ? [...range.getClientRects()] : [];
    });

  return {
    elementsFromPoint: (x, y) => doc.elementsFromPoint(x, y),
    parent: (el) => el.parentElement,
    style: (el, prop, pseudo) => view.getComputedStyle(el, pseudo ?? null).getPropertyValue(prop),
    rect: (el) => el.getBoundingClientRect(),
    hasTextAt: (el, x, y) =>
      isField(el) ? fieldText(el) !== '' : textBoxes(el).some((r) => within(r, x, y)),
    hasText: (el) => (isField(el) ? fieldText(el) !== '' : [...el.childNodes].some(isText)),
    attr: (el, name) => el.getAttribute(name),
    signature: (el) => `${look(el)}|${look(el.parentElement)}`,
    isSvg: (el) => el instanceof SVGElement && !(el instanceof SVGSVGElement),
    iconOf: (el, x, y) => {
      if (el instanceof SVGElement) {
        const drawing = el instanceof SVGSVGElement ? el : el.ownerSVGElement;
        return drawing?.closest('dc-icon') ? drawing : null;
      }
      const alone = el.childElementCount === 1 && ![...el.childNodes].some(isText);
      const drawings = [...el.querySelectorAll(':scope > dc-icon svg')];
      return alone
        ? el.querySelector('dc-icon svg')
        : (drawings.find((d) => within(d.getBoundingClientRect(), x, y)) ?? null);
    },
    inScrollbar: (el, x, y) => {
      const r = el.getBoundingClientRect();
      const right = r.left + el.clientLeft + el.clientWidth;
      const bottom = r.top + el.clientTop + el.clientHeight;
      const scrolls = (axis: 'x' | 'y'): boolean =>
        ['auto', 'scroll'].includes(view.getComputedStyle(el).getPropertyValue(`overflow-${axis}`));
      const borderRight = r.width - el.clientWidth - el.clientLeft;
      const borderBottom = r.height - el.clientHeight - el.clientTop;
      return (
        within(r, x, y) &&
        // wider than a border: there is a bar
        ((x > right && borderRight > 6 && scrolls('y')) ||
          (y > bottom && borderBottom > 6 && scrolls('x')))
      );
    },
    withMarkers: (read) => {
      start();
      return readWith(all!, read);
    },
    withSubset: (names, read) => {
      start();
      some!.textContent = markerCss(names, tokens);
      try {
        return readWith(some!, read);
      } finally {
        some!.textContent = '';
      }
    },
  };
}

const within = (r: DOMRect, x: number, y: number): boolean =>
  x >= r.left && x <= r.right && y >= r.top && y <= r.bottom;

/** Removes the style sheets of the markers. */
export function removeProbe(doc: Document): void {
  doc.querySelectorAll(`style.${STYLE_CLASS}`).forEach((style) => style.remove());
}

function isText(node: Node): boolean {
  return node.nodeType === Node.TEXT_NODE && !!node.textContent?.trim();
}

/** What the look of an element depends on: its classes and states. */
function look(el: Element | null): string {
  return ['class', 'aria-selected', 'aria-pressed', 'data-active', 'data-tone', 'disabled']
    .map((name) => el?.getAttribute(name) ?? '')
    .join(',');
}

function isField(el: Element): el is HTMLInputElement | HTMLTextAreaElement {
  return (
    el instanceof HTMLTextAreaElement ||
    (el instanceof HTMLInputElement && !['checkbox', 'radio', 'range', 'color'].includes(el.type))
  );
}

function fieldText(el: HTMLInputElement | HTMLTextAreaElement): string {
  return el.value || el.placeholder;
}
