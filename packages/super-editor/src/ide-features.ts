import { LanguageId } from './editor-backend.models';
import {
  AstNodeKind,
  FoldKind,
  FoldRange,
  LineNumberMode,
  StickyLine,
  StructureSymbol,
  SymbolKind,
} from './ide-features.models';
import { extractOutlineClient, splitNormalizedLines } from './ide-features-outline.helper';

export * from './ide-features.models';
export { extractOutlineClient } from './ide-features-outline.helper';

function symbolKindToFoldKind(kind: SymbolKind): FoldKind {
  switch (kind) {
    case 'class':
    case 'interface':
    case 'struct':
    case 'enum':
    case 'trait':
    case 'impl':
    case 'module':
      return 'class';
    case 'function':
    case 'method':
      return 'function';
    case 'key':
      return 'jsonContainer';
    case 'tag':
      return 'markupTag';
    case 'heading':
      return 'markdownHeading';
    default:
      return 'block';
  }
}

function symbolKindToAstKind(kind: SymbolKind): AstNodeKind {
  switch (kind) {
    case 'module':
      return 'module';
    case 'class':
      return 'class';
    case 'interface':
      return 'interface';
    case 'struct':
      return 'struct';
    case 'enum':
      return 'enum';
    case 'trait':
      return 'trait';
    case 'impl':
      return 'impl';
    case 'function':
      return 'function';
    case 'method':
      return 'method';
    case 'selector':
      return 'ruleSet';
    case 'tag':
      return 'tag';
    case 'key':
      return 'jsonPair';
    case 'heading':
      return 'heading';
    default:
      return 'block';
  }
}

/**
 * Pure-TypeScript browser-mode fold range calculator mirroring `dc-editor-core::folding`.
 */
export function computeFoldRangesClient(text: string, lang: LanguageId): FoldRange[] {
  const lines = splitNormalizedLines(text);
  if (lines.length < 2) {
    return [];
  }

  const ranges: FoldRange[] = [];

  // 1. Symbol-derived folds
  const visitSymbols = (nodes: readonly StructureSymbol[]): void => {
    for (const sym of nodes) {
      if (sym.endLine > sym.startLine) {
        ranges.push({
          startLine: sym.startLine,
          endLine: sym.endLine,
          kind: symbolKindToFoldKind(sym.kind),
          label: sym.name,
          collapsed: false,
        });
      }
      visitSymbols(sym.children);
    }
  };
  visitSymbols(extractOutlineClient(text, lang));

  // 2. `#region` / `#endregion` folds
  const regionStack: { startLine: number; label: string }[] = [];
  for (let idx = 0; idx < lines.length; idx += 1) {
    const trimmed = (lines[idx] ?? '').trim();
    const startMatch = /#region(?:\s+(.*))?$/i.exec(trimmed);
    if (startMatch) {
      regionStack.push({
        startLine: idx + 1,
        label: (startMatch[1] ?? '').replace(/\*\/|-->/g, '').trim() || 'region',
      });
    } else if (/#endregion/i.test(trimmed)) {
      const popped = regionStack.pop();
      if (popped && idx + 1 > popped.startLine) {
        ranges.push({
          startLine: popped.startLine,
          endLine: idx + 1,
          kind: 'region',
          label: popped.label,
          collapsed: false,
        });
      }
    }
  }

  // 3. Consecutive import / use block folds
  if (lang === 'javaScript' || lang === 'typeScript' || lang === 'rust' || lang === 'css') {
    let importStart: number | null = null;
    let importEnd = 0;
    const isImportLine = (trimmed: string): boolean => {
      if (lang === 'rust') {
        return trimmed.startsWith('use ') || trimmed.startsWith('pub use ');
      }
      if (lang === 'css') {
        return trimmed.startsWith('@import ');
      }
      return trimmed.startsWith('import ') || trimmed.startsWith('import{');
    };
    for (let idx = 0; idx < lines.length; idx += 1) {
      const trimmed = (lines[idx] ?? '').trim();
      if (isImportLine(trimmed)) {
        importStart ??= idx + 1;
        importEnd = idx + 1;
      } else if (trimmed) {
        if (importStart !== null && importEnd > importStart) {
          ranges.push({
            startLine: importStart,
            endLine: importEnd,
            kind: 'imports',
            label: 'imports',
            collapsed: false,
          });
        }
        importStart = null;
      }
    }
    if (importStart !== null && importEnd > importStart) {
      ranges.push({
        startLine: importStart,
        endLine: importEnd,
        kind: 'imports',
        label: 'imports',
        collapsed: false,
      });
    }
  }

  // Deduplicate and sort
  ranges.sort((a, b) => a.startLine - b.startLine || b.endLine - a.endLine);
  const seen = new Set<string>();
  return ranges.filter((r) => {
    const key = `${r.startLine}:${r.endLine}`;
    if (seen.has(key)) {
      return false;
    }
    seen.add(key);
    return true;
  });
}

/**
 * Pure-TypeScript browser-mode sticky lines calculator mirroring `dc-editor-core::sticky`.
 */
export function computeStickyLinesClient(
  text: string,
  lang: LanguageId,
  topVisibleLine: number,
  maxSticky = 5,
): StickyLine[] {
  if (topVisibleLine <= 1 || maxSticky <= 0) {
    return [];
  }
  const lines = splitNormalizedLines(text);
  const outline = extractOutlineClient(text, lang);
  const sticky: StickyLine[] = [];

  const walk = (nodes: readonly StructureSymbol[]): void => {
    for (const sym of nodes) {
      if (topVisibleLine < sym.startLine || topVisibleLine > sym.endLine) {
        continue;
      }
      if (sym.endLine > sym.startLine && sym.startLine < topVisibleLine) {
        if (sticky.length < maxSticky) {
          sticky.push({
            lineNumber: sym.startLine,
            text: (lines[sym.startLine - 1] ?? sym.name).trimEnd(),
            kind: symbolKindToAstKind(sym.kind),
            depth: sticky.length,
          });
        }
      }
      walk(sym.children);
    }
  };

  walk(outline);
  return sticky;
}

/**
 * Computes the displayed gutter number for a given `LineNumberMode`.
 */
export function computeGutterDisplayNumber(
  mode: LineNumberMode,
  line: number,
  caretLine: number,
): number {
  switch (mode) {
    case 'absolute':
      return line;
    case 'relative':
      return Math.abs(line - caretLine);
    case 'hybrid':
      return line === caretLine ? line : Math.abs(line - caretLine);
  }
}

/**
 * Returns the outermost-to-innermost symbol chain enclosing `activeLine`.
 */
export function findActiveSymbolPath(
  symbols: readonly StructureSymbol[],
  activeLine: number,
): StructureSymbol[] {
  for (const sym of symbols) {
    if (activeLine >= sym.startLine && activeLine <= sym.endLine) {
      return [sym, ...findActiveSymbolPath(sym.children, activeLine)];
    }
  }
  return [];
}

/**
 * For tabs that share the same display title (e.g. two `package.json` files),
 * returns the shortest unique parent directory suffix for each colliding tab ID.
 * Tabs with unique titles are omitted from the returned map.
 */
export function computeTabDisambiguators(
  tabs: readonly { readonly id: string; readonly title: string; readonly path: string | null }[],
): ReadonlyMap<string, string> {
  const byTitle = new Map<
    string,
    { readonly id: string; readonly dirSegments: readonly string[] }[]
  >();

  for (const tab of tabs) {
    const key = tab.title.toLowerCase();
    const normPath = (tab.path ?? '').replace(/\\/g, '/').replace(/\/+$/, '');
    const parts = normPath.split('/').filter(Boolean);
    const dirSegments = parts.length > 1 ? parts.slice(0, -1) : [];
    const group = byTitle.get(key);
    if (group) {
      group.push({ id: tab.id, dirSegments });
    } else {
      byTitle.set(key, [{ id: tab.id, dirSegments }]);
    }
  }

  const result = new Map<string, string>();
  for (const group of byTitle.values()) {
    if (group.length < 2) {
      continue;
    }
    const maxDepth = group.reduce((max, item) => Math.max(max, item.dirSegments.length), 0);
    if (maxDepth === 0) {
      continue;
    }

    const depths = new Map<string, number>();
    for (const item of group) {
      depths.set(item.id, item.dirSegments.length > 0 ? 1 : 0);
    }

    const labelFor = (item: { readonly id: string; readonly dirSegments: readonly string[] }) => {
      const depth = depths.get(item.id) ?? 0;
      if (depth <= 0 || item.dirSegments.length === 0) {
        return '';
      }
      return item.dirSegments.slice(-depth).join('/');
    };

    for (let step = 0; step < maxDepth; step += 1) {
      const counts = new Map<string, number>();
      for (const item of group) {
        const lbl = labelFor(item);
        counts.set(lbl, (counts.get(lbl) ?? 0) + 1);
      }
      let expandedAny = false;
      for (const item of group) {
        const lbl = labelFor(item);
        const curDepth = depths.get(item.id) ?? 0;
        if ((counts.get(lbl) ?? 0) > 1 && curDepth < item.dirSegments.length) {
          depths.set(item.id, curDepth + 1);
          expandedAny = true;
        }
      }
      if (!expandedAny) {
        break;
      }
    }

    for (const item of group) {
      const lbl = labelFor(item);
      if (lbl) {
        result.set(item.id, lbl);
      }
    }
  }

  return result;
}
