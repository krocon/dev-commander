import {
  COLOR_SCHEME_TOKENS,
  ColorTokenStyleOverride,
  resolveColorTokenStyle,
} from '../settings.models';

export function resolveThemeAwareTokenStyle(
  tokenId: string,
  overrides: Readonly<Record<string, ColorTokenStyleOverride>>,
): ColorTokenStyleOverride {
  const explicit = overrides[tokenId];
  const token = COLOR_SCHEME_TOKENS.find((t) => t.id === tokenId);
  if (!token) {
    return {
      foreground: null,
      background: null,
      bold: false,
      italic: false,
      underwaved: false,
      errorStripe: null,
    };
  }
  if (explicit) {
    return resolveColorTokenStyle(token, overrides);
  }
  switch (tokenId) {
    case 'general.todo':
    case 'general.hyperlink':
      return { ...token.defaults, foreground: 'var(--dc-accent)', background: null };
    case 'general.hyperlinkFollowed':
      return { ...token.defaults, foreground: 'var(--syn-property)', background: null };
    case 'general.searchResult':
      return {
        ...token.defaults,
        foreground: 'var(--ed-text)',
        background: 'color-mix(in oklab, var(--dc-warning) 28%, transparent)',
      };
    case 'general.identifierUnderCaret':
      return {
        ...token.defaults,
        foreground: 'var(--ed-text)',
        background: 'color-mix(in oklab, var(--dc-accent) 22%, transparent)',
      };
    case 'general.foldedText':
      return {
        ...token.defaults,
        foreground: 'var(--dc-text-muted)',
        background: 'var(--dc-bg-control)',
      };
    case 'general.liveTemplateActive':
      return {
        ...token.defaults,
        foreground: 'var(--dc-accent)',
        background: 'var(--dc-bg-selected)',
      };
    case 'general.injectedLanguage':
      return {
        ...token.defaults,
        foreground: 'var(--syn-string)',
        background: 'var(--ed-diff-added)',
      };
    case 'general.error':
    case 'general.unknownSymbol':
      return { ...token.defaults, foreground: 'var(--dc-danger)', background: null };
    case 'general.warning':
      return {
        ...token.defaults,
        foreground: 'var(--dc-warning)',
        background: 'color-mix(in oklab, var(--dc-warning) 18%, transparent)',
      };
    case 'general.weakWarning':
      return { ...token.defaults, foreground: 'var(--dc-text-muted)', background: null };
    case 'general.deprecated':
    case 'general.unused':
      return { ...token.defaults, foreground: 'var(--syn-comment)', background: null };
    case 'lang.keyword':
      return { ...token.defaults, foreground: 'var(--syn-keyword)', background: null };
    case 'lang.function':
      return { ...token.defaults, foreground: 'var(--syn-function)', background: null };
    case 'lang.number':
      return { ...token.defaults, foreground: 'var(--syn-number)', background: null };
    case 'lang.string':
      return { ...token.defaults, foreground: 'var(--syn-string)', background: null };
    case 'lang.comment':
      return { ...token.defaults, foreground: 'var(--syn-comment)', background: null };
    default:
      return resolveColorTokenStyle(token, overrides);
  }
}
