import { applyChrome } from './studio-chrome';

describe('applyChrome', () => {
  it('puts on the plain light or dark theme', () => {
    const doc = document.implementation.createHTMLDocument();
    const root = doc.documentElement;
    applyChrome(doc, true);
    expect(root.getAttribute('data-dc-theme')).toBe('islands-dark');
    expect(root.style.colorScheme).toBe('dark');
    applyChrome(doc, false);
    expect(root.getAttribute('data-dc-theme')).toBe('islands-light');
    expect(root.getAttribute('data-ed-scheme')).toBe('islands-light');
    expect(root.style.colorScheme).toBe('light');
  });
});
