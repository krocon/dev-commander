import { cleanTokens } from './theme-values';
import { THEME_TOKENS } from './tokens';

/** Settings that change colors for one reason only; a copy of a theme must not contain them. */
const SETTING_RULES =
  /data-dc-(cvd|contrast-scrollbars|alt-toolwindow|vcs-file-colors|user-theme)\b/;

/** Attributes, classes, and pseudo-classes of a selector for the root element. */
const specificity = (selector: string): number => (selector.match(/[[.:]/g) ?? []).length;

/**
 * The color tokens that the loaded stylesheets give the root element, as they are written there
 * (with their links), so no second list of the built-in colors is needed.
 */
export function readStylesheetTokens(doc: Document): Record<string, string> {
  const root = doc.documentElement;
  const best = new Map<string, { weight: number; value: string }>();
  for (const sheet of Array.from(doc.styleSheets)) {
    if (sheet.disabled) {
      continue; // the markers of the color pointer
    }
    let rules: CSSRuleList;
    try {
      rules = sheet.cssRules;
    } catch {
      continue; // a stylesheet of another origin
    }
    for (const rule of Array.from(rules)) {
      const { selectorText, style } = rule as CSSStyleRule;
      if (!selectorText?.includes(':root') || !style) {
        continue;
      }
      const weight = Math.max(
        0,
        ...selectorText
          .split(',')
          .map((selector) => selector.trim())
          .filter((selector) => !SETTING_RULES.test(selector) && matches(root, selector))
          .map(specificity),
      );
      if (weight === 0) {
        continue;
      }
      for (const name of Array.from(style)) {
        const known = best.get(name);
        if (name.startsWith('--') && (!known || known.weight <= weight)) {
          best.set(name, { weight, value: style.getPropertyValue(name).trim() });
        }
      }
    }
  }
  const known = THEME_TOKENS.flatMap(({ name }) => {
    const found = best.get(name);
    return found ? [[name, found.value]] : [];
  });
  return cleanTokens(Object.fromEntries(known));
}

function matches(element: Element, selector: string): boolean {
  try {
    return element.matches(selector);
  } catch {
    return false;
  }
}
