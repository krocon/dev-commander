/**
 * The studio's own look: the plain built-in light or dark theme, never the colors of the draft.
 * So the tool stays readable whatever they are, and does not change while a color is dragged.
 */
export function applyChrome(doc: Document, dark: boolean | null): void {
  const mode =
    (dark ?? doc.defaultView?.matchMedia?.('(prefers-color-scheme: dark)').matches)
      ? 'dark'
      : 'light';
  const root = doc.documentElement;
  for (const [name, value] of Object.entries({
    'data-dc-theme': `islands-${mode}`,
    'data-dc-theme-mode': mode,
    'data-theme': mode,
    'data-ed-scheme': `islands-${mode}`,
    'data-ed-scheme-mode': mode,
  })) {
    root.setAttribute(name, value);
  }
  root.style.colorScheme = mode;
}
