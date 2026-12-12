import type { DcIconName, DcIconTone } from './icon-registry';

/** Symbol kinds of outlines, completions and search results with their icon and tone. */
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
