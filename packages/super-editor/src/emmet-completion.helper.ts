import { EditorPosition, LanguageId } from './editor-backend.models';
import { EditorCompletionItem } from './editor-intelligence.models';
import { previewSnippetExpanded } from './snippet-session.helper';

const VOID_HTML_TAGS = new Set([
  'area',
  'base',
  'br',
  'col',
  'embed',
  'hr',
  'img',
  'input',
  'link',
  'meta',
  'param',
  'source',
  'track',
  'wbr',
]);

const CSS_EMMET_ABBREVIATIONS: Readonly<
  Record<string, { readonly snippet: string; readonly desc: string }>
> = {
  df: { snippet: 'display: flex;$0', desc: 'display: flex' },
  dg: { snippet: 'display: grid;$0', desc: 'display: grid' },
  db: { snippet: 'display: block;$0', desc: 'display: block' },
  dib: { snippet: 'display: inline-block;$0', desc: 'display: inline-block' },
  dn: { snippet: 'display: none;$0', desc: 'display: none' },
  fdc: { snippet: 'flex-direction: column;$0', desc: 'flex-direction: column' },
  fdr: { snippet: 'flex-direction: row;$0', desc: 'flex-direction: row' },
  aic: { snippet: 'align-items: center;$0', desc: 'align-items: center' },
  jcc: { snippet: 'justify-content: center;$0', desc: 'justify-content: center' },
  jcsb: { snippet: 'justify-content: space-between;$0', desc: 'justify-content: space-between' },
  posr: { snippet: 'position: relative;$0', desc: 'position: relative' },
  posa: { snippet: 'position: absolute;$0', desc: 'position: absolute' },
  posf: { snippet: 'position: fixed;$0', desc: 'position: fixed' },
  bgc: { snippet: 'background-color: ${1:var(--dc-bg-surface)};$0', desc: 'background-color' },
  w100: { snippet: 'width: 100%;$0', desc: 'width: 100%' },
  h100: { snippet: 'height: 100%;$0', desc: 'height: 100%' },
  oh: { snippet: 'overflow: hidden;$0', desc: 'overflow: hidden' },
  oa: { snippet: 'overflow: auto;$0', desc: 'overflow: auto' },
};

interface EmmetElement {
  readonly tag: string;
  readonly id?: string;
  readonly classes: readonly string[];
  readonly attrs: readonly { readonly name: string; readonly value?: string }[];
  readonly text?: string;
  readonly repeat: number;
  readonly children: readonly EmmetElement[];
}

function parseEmmetAtom(raw: string): EmmetElement | null {
  let s = raw.trim();
  if (!s) return null;

  let repeat = 1;
  const repeatMatch = /\*(\d+)$/.exec(s);
  if (repeatMatch?.[1]) {
    repeat = Math.max(1, Math.min(20, Number.parseInt(repeatMatch[1], 10)));
    s = s.slice(0, repeatMatch.index);
  }

  let text: string | undefined;
  const textMatch = /\{([^}]*)\}$/.exec(s);
  if (textMatch) {
    text = textMatch[1] ?? '';
    s = s.slice(0, textMatch.index);
  }

  const attrs: { readonly name: string; readonly value?: string }[] = [];
  s = s.replace(/\[([^\]]+)\]/g, (_m, inner: string) => {
    for (const part of inner.split(/\s+/).filter(Boolean)) {
      const eq = part.indexOf('=');
      if (eq > 0) {
        attrs.push({
          name: part.slice(0, eq),
          value: part.slice(eq + 1).replace(/^['"]|['"]$/g, ''),
        });
      } else {
        attrs.push({ name: part });
      }
    }
    return '';
  });

  let id: string | undefined;
  const classes: string[] = [];
  const tagMatch = /^([a-zA-Z][a-zA-Z0-9-]*)/.exec(s);
  const tag = tagMatch?.[1] ?? 'div';
  let rest = tagMatch ? s.slice(tagMatch[0].length) : s;

  while (rest.length > 0) {
    const token = /^([.#])([a-zA-Z0-9_-]+)/.exec(rest);
    if (!token) {
      return null;
    }
    if (token[1] === '#') {
      id = token[2];
    } else if (token[2]) {
      classes.push(token[2]);
    }
    rest = rest.slice(token[0].length);
  }

  if (!tagMatch && !id && classes.length === 0) {
    return null;
  }

  return { tag, id, classes, attrs, text, repeat, children: [] };
}

function parseEmmetExpression(expr: string): readonly EmmetElement[] | null {
  // Split top-level `>` hierarchy
  const levels = expr.split('>').map((part) => part.trim());
  if (levels.some((p) => p.length === 0)) {
    return null;
  }

  const parseSiblings = (segment: string): readonly EmmetElement[] | null => {
    const sibs = segment.split('+').map((p) => p.trim());
    const out: EmmetElement[] = [];
    for (const sib of sibs) {
      const parsed = parseEmmetAtom(sib);
      if (!parsed) return null;
      out.push(parsed);
    }
    return out;
  };

  let currentChildren: readonly EmmetElement[] = [];
  for (let i = levels.length - 1; i >= 0; i -= 1) {
    const sibs = parseSiblings(levels[i] ?? '');
    if (!sibs || sibs.length === 0) return null;
    if (currentChildren.length > 0) {
      const last = sibs[sibs.length - 1]!;
      const updatedLast: EmmetElement = { ...last, children: currentChildren };
      currentChildren = [...sibs.slice(0, -1), updatedLast];
    } else {
      currentChildren = sibs;
    }
  }
  return currentChildren;
}

function renderEmmetNodesToSnippet(
  nodes: readonly EmmetElement[],
  depth: number,
  stopCounter: { value: number },
): string {
  const indent = '  '.repeat(depth);
  const lines: string[] = [];

  for (const node of nodes) {
    for (let r = 1; r <= node.repeat; r += 1) {
      const attrParts: string[] = [];
      if (node.id) {
        attrParts.push(`id="${node.id.replace(/\$/g, String(r))}"`);
      }
      if (node.classes.length > 0) {
        attrParts.push(`class="${node.classes.map((c) => c.replace(/\$/g, String(r))).join(' ')}"`);
      }
      for (const attr of node.attrs) {
        if (attr.value !== undefined) {
          attrParts.push(`${attr.name}="${attr.value.replace(/\$/g, String(r))}"`);
        } else {
          stopCounter.value += 1;
          attrParts.push(`${attr.name}="$${stopCounter.value}"`);
        }
      }
      const openTag =
        attrParts.length > 0 ? `<${node.tag} ${attrParts.join(' ')}>` : `<${node.tag}>`;

      if (VOID_HTML_TAGS.has(node.tag.toLowerCase())) {
        lines.push(`${indent}${openTag}`);
        continue;
      }

      if (node.children.length > 0) {
        const inner = renderEmmetNodesToSnippet(node.children, depth + 1, stopCounter);
        lines.push(`${indent}${openTag}\n${inner}\n${indent}</${node.tag}>`);
      } else if (node.text !== undefined) {
        lines.push(`${indent}${openTag}${node.text.replace(/\$/g, String(r))}</${node.tag}>`);
      } else {
        stopCounter.value += 1;
        lines.push(`${indent}${openTag}$${stopCounter.value}</${node.tag}>`);
      }
    }
  }
  return lines.join('\n');
}

/**
 * Expands an HTML Emmet abbreviation (e.g. `div.card>h2+p`) into an LSP/TextMate snippet body
 * with `$1`, `$2`, ..., `$0` tabstops.
 */
export function expandHtmlEmmetToSnippet(abbreviation: string): string | null {
  const trimmed = abbreviation.trim();
  if (trimmed.length < 2 || /\s/.test(trimmed)) {
    return null;
  }
  // Require at least one Emmet operator (`.`, `#`, `>`, `+`, `*`, `[`, `{`) so normal words
  // don't flood HTML completions with single-tag noise.
  if (!/[.#>+*[{]/.test(trimmed)) {
    return null;
  }
  const nodes = parseEmmetExpression(trimmed);
  if (!nodes || nodes.length === 0) {
    return null;
  }
  const counter = { value: 0 };
  const snippet = renderEmmetNodesToSnippet(nodes, 0, counter);
  return `${snippet}$0`;
}

/**
 * Detects whether the caret in a TypeScript/JavaScript file lies inside an injected Angular
 * `@Component({ template: \`...\` })` template string or a JSX return context.
 */
export function isInsideInjectedHtmlTemplate(
  fullText: string,
  language: LanguageId,
  pos: EditorPosition,
): boolean {
  if (language === 'html' || language === 'svelte' || language === 'xml') {
    return true;
  }
  if (language !== 'typeScript' && language !== 'javaScript') {
    return false;
  }
  const lines = fullText.split('\n');
  const beforeText =
    lines.slice(0, Math.max(0, pos.line - 1)).join('\n') +
    '\n' +
    (lines[pos.line - 1] ?? '').slice(0, Math.max(0, pos.column - 1));

  // Check if we are inside an unclosed backtick right after `template:` (Angular @Component)
  const templatePropMatch = /template\s*:\s*`[^`]*$/s.exec(beforeText);
  if (templatePropMatch) {
    return true;
  }
  // Check JSX context (previous non-empty line or current line contains JSX opening tag)
  const recentLines = lines.slice(Math.max(0, pos.line - 6), pos.line).join('\n');
  return /<[A-Za-z][^>]*>\s*$/.test(recentLines) || /return\s*\(\s*$/.test(recentLines);
}

/**
 * Produces Emmet completion items for HTML, Svelte, CSS/SCSS, JSX/TSX, and Angular inline templates.
 */
export function buildEmmetCompletionItems(
  fullText: string,
  language: LanguageId,
  pos: EditorPosition,
): readonly EditorCompletionItem[] {
  const lines = fullText.split('\n');
  const curLine = lines[pos.line - 1] ?? '';
  const before = curLine.slice(0, Math.max(0, pos.column - 1));

  if (language === 'css') {
    const tokenMatch = /([a-zA-Z0-9-]+)$/.exec(before);
    const abbr = tokenMatch?.[1] ?? '';
    if (!abbr) return [];
    const replaceStartCol = Math.max(1, pos.column - abbr.length);
    const items: EditorCompletionItem[] = [];

    // Numeric shorthand like m10 / p16 / w200
    const numMatch = /^(m|p|w|h|gap)(\d+)$/.exec(abbr);
    if (numMatch) {
      const propMap: Record<string, string> = {
        m: 'margin',
        p: 'padding',
        w: 'width',
        h: 'height',
        gap: 'gap',
      };
      const prop = propMap[numMatch[1] ?? ''] ?? 'margin';
      const val = `${numMatch[2]}px`;
      const snippet = `${prop}: ${val};$0`;
      items.push({
        label: abbr,
        kind: 'snippet',
        labelDetails: { detail: ` ${prop}: ${val};`, description: 'Emmet CSS' },
        detail: `Emmet: ${prop}: ${val};`,
        documentation: `\`\`\`css\n${prop}: ${val};\n\`\`\``,
        insertText: snippet,
        isSnippet: true,
        replaceStartCol,
        preselect: true,
      });
    }

    for (const [key, entry] of Object.entries(CSS_EMMET_ABBREVIATIONS)) {
      if (key.startsWith(abbr)) {
        const preview = previewSnippetExpanded(entry.snippet);
        items.push({
          label: key,
          kind: 'snippet',
          labelDetails: { detail: ` ${entry.desc}`, description: 'Emmet CSS' },
          detail: `Emmet: ${entry.desc}`,
          documentation: `\`\`\`css\n${preview}\n\`\`\``,
          insertText: entry.snippet,
          isSnippet: true,
          replaceStartCol,
          preselect: key === abbr,
        });
      }
    }
    return items;
  }

  if (!isInsideInjectedHtmlTemplate(fullText, language, pos)) {
    return [];
  }

  // Never expand Emmet abbreviations inside an open HTML tag (e.g. `<p [innerHTML]="c.t`),
  // inside Angular interpolations (`{{ c.t`), or inside `@if` / `@for` headers.
  const lastLt = before.lastIndexOf('<');
  const lastGt = before.lastIndexOf('>');
  if (lastLt > lastGt) {
    return [];
  }
  if (
    /\{\{[^}]*$/.test(before) ||
    /^\s*@(?:if|else\s+if|for|switch|case|defer|let)\b/.test(before)
  ) {
    return [];
  }

  const abbrMatch = /([a-zA-Z0-9_.*#>\-+[\]{}=$'"-]+)$/.exec(before);
  const abbr = abbrMatch?.[1] ?? '';
  if (!abbr || abbr.startsWith('<')) {
    return [];
  }
  const snippet = expandHtmlEmmetToSnippet(abbr);
  if (!snippet) {
    return [];
  }
  const preview = previewSnippetExpanded(snippet);
  const replaceStartCol = Math.max(1, pos.column - abbr.length);

  return [
    {
      label: abbr,
      kind: 'snippet',
      labelDetails: {
        detail: ' Emmet Abbreviation',
        description: 'Emmet',
      },
      detail: 'Emmet Abbreviation',
      documentation: `Expands \`${abbr}\`:\n\n\`\`\`html\n${preview}\n\`\`\``,
      insertText: snippet,
      isSnippet: true,
      replaceStartCol,
      preselect: true,
    },
  ];
}
