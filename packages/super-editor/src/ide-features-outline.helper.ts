import { LanguageId } from './editor-backend.models';
import { StructureSymbol, SymbolKind } from './ide-features.models';

interface MutableSymbol {
  kind: SymbolKind;
  name: string;
  signature: string | null;
  startLine: number;
  endLine: number;
  children: MutableSymbol[];
}

interface BracePair {
  openLine: number;
  closeLine: number;
}

const HTML_VOID_TAGS = new Set([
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

const CONTROL_KEYWORDS = new Set([
  'if',
  'else',
  'for',
  'while',
  'switch',
  'catch',
  'try',
  'return',
  'throw',
  'new',
  'await',
  'yield',
]);

export function splitNormalizedLines(text: string): string[] {
  return text.replace(/\r\n/g, '\n').replace(/\r/g, '\n').split('\n');
}

function scanBracePairsClient(lines: readonly string[]): BracePair[] {
  const stack: number[] = [];
  const pairs: BracePair[] = [];
  let inBlockComment = false;

  for (let idx = 0; idx < lines.length; idx += 1) {
    const line = lines[idx] ?? '';
    let quote: string | null = null;
    for (let i = 0; i < line.length; i += 1) {
      const ch = line[i] ?? '';
      const next = line[i + 1] ?? '';

      if (inBlockComment) {
        if (ch === '*' && next === '/') {
          inBlockComment = false;
          i += 1;
        }
        continue;
      }

      if (quote) {
        if (ch === '\\') {
          i += 1;
          continue;
        }
        if (ch === quote) {
          quote = null;
        }
        continue;
      }

      if (ch === '/' && next === '/') {
        break;
      }
      if (ch === '/' && next === '*') {
        inBlockComment = true;
        i += 1;
        continue;
      }
      if (ch === '"' || ch === "'" || ch === '`') {
        quote = ch;
        continue;
      }
      if (ch === '{') {
        stack.push(idx + 1);
      } else if (ch === '}') {
        const openLine = stack.pop();
        if (openLine !== undefined) {
          pairs.push({ openLine, closeLine: idx + 1 });
        }
      }
    }
  }

  return pairs.sort((a, b) => a.openLine - b.openLine || b.closeLine - a.closeLine);
}

function findMatchingBraceEnd(
  pairs: readonly BracePair[],
  used: boolean[],
  declLine: number,
): number | null {
  for (let i = 0; i < pairs.length; i += 1) {
    if (used[i]) {
      continue;
    }
    const pair = pairs[i];
    if (pair && pair.openLine >= declLine && pair.openLine <= declLine + 3) {
      used[i] = true;
      return pair.closeLine;
    }
  }
  return null;
}

function nestSymbolsByLineSpan(flat: MutableSymbol[]): StructureSymbol[] {
  flat.sort((a, b) => a.startLine - b.startLine || b.endLine - a.endLine);
  const stack: MutableSymbol[] = [];
  const roots: MutableSymbol[] = [];

  for (const node of flat) {
    while (stack.length > 0) {
      const top = stack[stack.length - 1];
      if (top && node.startLine > top.endLine) {
        stack.pop();
      } else {
        break;
      }
    }
    const parent = stack[stack.length - 1];
    if (parent && node.startLine >= parent.startLine && node.endLine <= parent.endLine) {
      if (
        node.kind === 'function' &&
        (parent.kind === 'class' ||
          parent.kind === 'interface' ||
          parent.kind === 'impl' ||
          parent.kind === 'trait')
      ) {
        node.kind = 'method';
      }
      parent.children.push(node);
    } else {
      roots.push(node);
    }
    if (node.endLine > node.startLine) {
      stack.push(node);
    }
  }

  return roots;
}

function extractJsTsOutline(lines: readonly string[]): StructureSymbol[] {
  const pairs = scanBracePairsClient(lines);
  const used = new Array<boolean>(pairs.length).fill(false);
  const flat: MutableSymbol[] = [];

  for (let idx = 0; idx < lines.length; idx += 1) {
    const trimmed = (lines[idx] ?? '').trim();
    if (!trimmed || trimmed.startsWith('//') || trimmed.startsWith('*')) {
      continue;
    }
    const lineNumber = idx + 1;
    const stripped = trimmed.replace(
      /^(?:(?:export|default|declare|abstract|async|public|private|protected|static|readonly|override|get|set)\s+)+/,
      '',
    );

    const typeMatch = /^(class|interface|enum|namespace|type)\s+([A-Za-z_$][\w$]*)/.exec(stripped);
    if (typeMatch) {
      const kw = typeMatch[1] ?? 'class';
      const name = typeMatch[2] ?? '';
      const kind: SymbolKind =
        kw === 'class'
          ? 'class'
          : kw === 'enum'
            ? 'enum'
            : kw === 'namespace'
              ? 'module'
              : 'interface';
      const endLine =
        trimmed.includes('{') || kw !== 'type'
          ? (findMatchingBraceEnd(pairs, used, lineNumber) ?? lineNumber)
          : lineNumber;
      flat.push({ kind, name, signature: kw, startLine: lineNumber, endLine, children: [] });
      continue;
    }

    const fnMatch = /^function\s*\*?\s*([A-Za-z_$][\w$]*)\s*(\([^)]*\))?/.exec(stripped);
    if (fnMatch) {
      const name = fnMatch[1] ?? '';
      const endLine = findMatchingBraceEnd(pairs, used, lineNumber) ?? lineNumber;
      flat.push({
        kind: 'function',
        name,
        signature: fnMatch[2] ?? '()',
        startLine: lineNumber,
        endLine,
        children: [],
      });
      continue;
    }

    const varMatch = /^(const|let|var)\s+([A-Za-z_$][\w$]*)/.exec(stripped);
    if (varMatch) {
      const kw = varMatch[1] ?? 'const';
      const name = varMatch[2] ?? '';
      const isArrow = stripped.includes('=>');
      const endLine = trimmed.includes('{')
        ? (findMatchingBraceEnd(pairs, used, lineNumber) ?? lineNumber)
        : lineNumber;
      flat.push({
        kind: isArrow ? 'function' : kw === 'const' ? 'constant' : 'variable',
        name,
        signature: isArrow ? '() =>' : kw,
        startLine: lineNumber,
        endLine,
        children: [],
      });
      continue;
    }

    const methodMatch = /^([A-Za-z_$][\w$]*)\s*(?:<[^>]*>)?\s*(\([^)]*\))/.exec(stripped);
    if (methodMatch && (trimmed.includes('{') || trimmed.endsWith(';'))) {
      const name = methodMatch[1] ?? '';
      if (!CONTROL_KEYWORDS.has(name)) {
        const endLine = trimmed.includes('{')
          ? (findMatchingBraceEnd(pairs, used, lineNumber) ?? lineNumber)
          : lineNumber;
        flat.push({
          kind: 'method',
          name,
          signature: methodMatch[2] ?? '()',
          startLine: lineNumber,
          endLine,
          children: [],
        });
      }
    }
  }

  return nestSymbolsByLineSpan(flat);
}

function extractRustOutline(lines: readonly string[]): StructureSymbol[] {
  const pairs = scanBracePairsClient(lines);
  const used = new Array<boolean>(pairs.length).fill(false);
  const flat: MutableSymbol[] = [];

  for (let idx = 0; idx < lines.length; idx += 1) {
    const trimmed = (lines[idx] ?? '').trim();
    if (!trimmed || trimmed.startsWith('//') || trimmed.startsWith('#')) {
      continue;
    }
    const lineNumber = idx + 1;
    const stripped = trimmed
      .replace(/^pub(?:\([^)]*\))?\s+/, '')
      .replace(/^(?:(?:async|unsafe|extern(?:\s+"[^"]*")?)\s+)+/, '');

    const implMatch = /^impl(?:<[^>]*>)?\s+([^{;]+)/.exec(stripped);
    if (implMatch) {
      const name = (implMatch[1] ?? 'impl').split('where')[0]?.trim() || 'impl';
      const endLine = findMatchingBraceEnd(pairs, used, lineNumber) ?? lineNumber;
      flat.push({
        kind: 'impl',
        name,
        signature: 'impl',
        startLine: lineNumber,
        endLine,
        children: [],
      });
      continue;
    }

    const itemMatch = /^(mod|struct|enum|trait|fn|const|static|type)\s+([A-Za-z_]\w*)/.exec(
      stripped,
    );
    if (itemMatch) {
      const kw = itemMatch[1] ?? 'fn';
      const name = itemMatch[2] ?? '';
      const kindMap: Record<string, SymbolKind> = {
        mod: 'module',
        struct: 'struct',
        enum: 'enum',
        trait: 'trait',
        fn: 'function',
        const: 'constant',
        static: 'constant',
        type: 'interface',
      };
      const parenMatch = /(\([^)]*\))/.exec(stripped);
      const expectsBlock =
        !trimmed.endsWith(';') && ['mod', 'struct', 'enum', 'trait', 'fn'].includes(kw);
      const endLine = expectsBlock
        ? (findMatchingBraceEnd(pairs, used, lineNumber) ?? lineNumber)
        : lineNumber;
      flat.push({
        kind: kindMap[kw] ?? 'function',
        name,
        signature: kw === 'fn' ? (parenMatch?.[1] ?? '()') : kw,
        startLine: lineNumber,
        endLine,
        children: [],
      });
    }
  }

  return nestSymbolsByLineSpan(flat);
}

function extractMarkdownOutline(lines: readonly string[]): StructureSymbol[] {
  interface OpenHeading {
    level: number;
    node: MutableSymbol;
  }

  const stack: OpenHeading[] = [];
  const roots: MutableSymbol[] = [];
  let inFence = false;

  const closeHeading = (item: OpenHeading, endLine: number): void => {
    item.node.endLine = Math.max(item.node.startLine, endLine);
    const parent = stack[stack.length - 1];
    if (parent) {
      parent.node.children.push(item.node);
    } else {
      roots.push(item.node);
    }
  };

  for (let idx = 0; idx < lines.length; idx += 1) {
    const trimmed = (lines[idx] ?? '').trim();
    if (trimmed.startsWith('```') || trimmed.startsWith('~~~')) {
      inFence = !inFence;
      continue;
    }
    if (inFence) {
      continue;
    }
    const match = /^(#{1,6})\s+(.+?)\s*#*$/.exec(trimmed);
    if (!match) {
      continue;
    }
    const level = match[1]?.length ?? 1;
    const title = (match[2] ?? '').trim();
    const lineNumber = idx + 1;

    while (stack.length > 0) {
      const top = stack[stack.length - 1];
      if (top && top.level >= level) {
        const popped = stack.pop();
        if (popped) {
          closeHeading(popped, lineNumber - 1);
        }
      } else {
        break;
      }
    }

    stack.push({
      level,
      node: {
        kind: 'heading',
        name: title,
        signature: `H${level}`,
        startLine: lineNumber,
        endLine: lineNumber,
        children: [],
      },
    });
  }

  while (stack.length > 0) {
    const popped = stack.pop();
    if (popped) {
      closeHeading(popped, lines.length);
    }
  }

  return roots;
}

function extractCssOutline(lines: readonly string[]): StructureSymbol[] {
  const pairs = scanBracePairsClient(lines);
  const flat: MutableSymbol[] = [];
  for (const pair of pairs) {
    const rawLine = (lines[pair.openLine - 1] ?? '').split('{')[0]?.trim() ?? '';
    const label = rawLine || (lines[pair.openLine - 2] ?? '').trim() || 'rule';
    flat.push({
      kind: 'selector',
      name: label,
      signature: label.startsWith('@') ? 'at-rule' : 'selector',
      startLine: pair.openLine,
      endLine: pair.closeLine,
      children: [],
    });
  }
  return nestSymbolsByLineSpan(flat);
}

function extractSqlOutline(lines: readonly string[]): StructureSymbol[] {
  const symbols: StructureSymbol[] = [];
  let startLine: number | null = null;
  let buffer: string[] = [];

  const flush = (endLine: number): void => {
    const snippet = buffer.join(' ').trim();
    buffer = [];
    if (!snippet || startLine === null) {
      startLine = null;
      return;
    }
    const upper = snippet.toUpperCase();
    const ddl =
      /^(CREATE|ALTER|DROP)\s+(?:OR\s+REPLACE\s+)?(?:TEMP(?:ORARY)?\s+)?(\w+)\s+(?:IF\s+NOT\s+EXISTS\s+)?([`"\w.]+)/i.exec(
        snippet,
      );
    if (ddl) {
      symbols.push({
        kind: 'table',
        name: (ddl[3] ?? 'object').replace(/[`"]/g, ''),
        signature: `${(ddl[1] ?? '').toUpperCase()} ${(ddl[2] ?? '').toUpperCase()}`,
        startLine,
        endLine,
        children: [],
      });
    } else {
      const verb = upper.split(/\s+/)[0] ?? 'SQL';
      const fromMatch = /\bFROM\s+([`"\w.]+)/i.exec(snippet);
      symbols.push({
        kind: 'query',
        name: fromMatch ? `${verb} FROM ${fromMatch[1]}` : verb,
        signature: verb,
        startLine,
        endLine,
        children: [],
      });
    }
    startLine = null;
  };

  for (let idx = 0; idx < lines.length; idx += 1) {
    const trimmed = (lines[idx] ?? '').trim();
    if (!trimmed || trimmed.startsWith('--')) {
      continue;
    }
    if (startLine === null) {
      startLine = idx + 1;
    }
    buffer.push(trimmed);
    if (trimmed.includes(';')) {
      flush(idx + 1);
    }
  }
  if (buffer.length > 0) {
    flush(lines.length);
  }

  return symbols;
}

function extractJsonOutline(lines: readonly string[]): StructureSymbol[] {
  const pairs = scanBracePairsClient(lines);
  const flat: MutableSymbol[] = [];
  const used = new Array<boolean>(pairs.length).fill(false);

  for (let idx = 0; idx < lines.length; idx += 1) {
    const trimmed = (lines[idx] ?? '').trim();
    const match = /^"([^"]+)"\s*:\s*(.*)$/.exec(trimmed);
    if (!match) {
      continue;
    }
    const key = match[1] ?? '';
    const valueRest = (match[2] ?? '').trim();
    const lineNumber = idx + 1;
    let endLine = lineNumber;
    let sig: string;
    if (valueRest.startsWith('{')) {
      sig = '{...}';
      endLine = findMatchingBraceEnd(pairs, used, lineNumber) ?? lineNumber;
    } else if (valueRest.startsWith('[')) {
      sig = '[...]';
      for (let j = idx; j < lines.length; j += 1) {
        if ((lines[j] ?? '').includes(']')) {
          endLine = j + 1;
          break;
        }
      }
    } else if (valueRest.startsWith('"')) {
      sig = 'string';
    } else {
      sig = valueRest.replace(/,$/, '');
    }
    flat.push({
      kind: 'key',
      name: key,
      signature: sig,
      startLine: lineNumber,
      endLine,
      children: [],
    });
  }

  return nestSymbolsByLineSpan(flat);
}

function extractMarkupOutline(lines: readonly string[], htmlVoids: boolean): StructureSymbol[] {
  const stack: MutableSymbol[] = [];
  const roots: MutableSymbol[] = [];
  const tagRegex = /<\/?([A-Za-z_][\w:.-]*)([^>]*)>/g;

  for (let idx = 0; idx < lines.length; idx += 1) {
    const line = lines[idx] ?? '';
    const lineNumber = idx + 1;
    tagRegex.lastIndex = 0;
    let match = tagRegex.exec(line);
    while (match) {
      const full = match[0];
      const name = match[1] ?? '';
      const attrs = match[2] ?? '';
      if (full.startsWith('</')) {
        for (let s = stack.length - 1; s >= 0; s -= 1) {
          const open = stack[s];
          if (open && open.name.toLowerCase() === name.toLowerCase()) {
            while (stack.length > s) {
              const popped = stack.pop();
              if (popped) {
                popped.endLine = lineNumber;
                const parent = stack[stack.length - 1];
                if (parent) {
                  parent.children.push(popped);
                } else {
                  roots.push(popped);
                }
              }
            }
            break;
          }
        }
      } else {
        const idMatch = /\bid=["']([^"']+)["']/.exec(attrs);
        const clsMatch = /\bclass=["']([^"'\s]+)/.exec(attrs);
        const sig =
          `${idMatch ? `#${idMatch[1]}` : ''}${clsMatch ? `.${clsMatch[1]}` : ''}` || null;
        const selfClosing =
          full.endsWith('/>') || (htmlVoids && HTML_VOID_TAGS.has(name.toLowerCase()));
        const node: MutableSymbol = {
          kind: 'tag',
          name,
          signature: sig,
          startLine: lineNumber,
          endLine: lineNumber,
          children: [],
        };
        if (selfClosing) {
          const parent = stack[stack.length - 1];
          if (parent) {
            parent.children.push(node);
          } else {
            roots.push(node);
          }
        } else {
          stack.push(node);
        }
      }
      match = tagRegex.exec(line);
    }
  }

  while (stack.length > 0) {
    const popped = stack.pop();
    if (popped) {
      popped.endLine = lines.length;
      const parent = stack[stack.length - 1];
      if (parent) {
        parent.children.push(popped);
      } else {
        roots.push(popped);
      }
    }
  }

  return roots;
}

interface MutablePythonSymbol {
  kind: SymbolKind;
  name: string;
  signature?: string;
  startLine: number;
  endLine: number;
  children: MutablePythonSymbol[];
}

function extractPythonOutline(lines: readonly string[]): StructureSymbol[] {
  const roots: MutablePythonSymbol[] = [];
  const stack: { readonly indent: number; readonly node: MutablePythonSymbol }[] = [];

  for (let i = 0; i < lines.length; i += 1) {
    const raw = lines[i] ?? '';
    const trimmed = raw.trim();
    if (!trimmed || trimmed.startsWith('#')) {
      continue;
    }
    const indent = raw.length - raw.trimStart().length;
    while (stack.length > 0 && (stack[stack.length - 1]?.indent ?? 0) >= indent) {
      const popped = stack.pop();
      if (popped) {
        popped.node.endLine = Math.max(popped.node.startLine, i);
      }
    }

    const classMatch = /^class\s+([A-Za-z_]\w*)/.exec(trimmed);
    const fnMatch = /^(?:async\s+)?def\s+([A-Za-z_]\w*)\s*(\([^)]*\))/.exec(trimmed);
    if (classMatch?.[1]) {
      const node: MutablePythonSymbol = {
        kind: 'class',
        name: classMatch[1],
        startLine: i + 1,
        endLine: lines.length,
        children: [],
      };
      const parent = stack[stack.length - 1]?.node;
      if (parent) {
        parent.children.push(node);
      } else {
        roots.push(node);
      }
      stack.push({ indent, node });
    } else if (fnMatch?.[1]) {
      const parent = stack[stack.length - 1]?.node;
      const node: MutablePythonSymbol = {
        kind: parent?.kind === 'class' ? 'method' : 'function',
        name: fnMatch[1],
        signature: fnMatch[2],
        startLine: i + 1,
        endLine: lines.length,
        children: [],
      };
      if (parent) {
        parent.children.push(node);
      } else {
        roots.push(node);
      }
      stack.push({ indent, node });
    }
  }

  while (stack.length > 0) {
    const popped = stack.pop();
    if (popped) {
      popped.node.endLine = lines.length;
    }
  }
  return roots;
}

/**
 * Pure-TypeScript browser-mode Structure/Outline extractor mirroring `dc-editor-core::ast`.
 */
export function extractOutlineClient(text: string, lang: LanguageId): StructureSymbol[] {
  if (!text.trim()) {
    return [];
  }
  const lines = splitNormalizedLines(text);
  switch (lang) {
    case 'javaScript':
    case 'typeScript':
    case 'java':
      return extractJsTsOutline(lines);
    case 'rust':
      return extractRustOutline(lines);
    case 'python':
      return extractPythonOutline(lines);
    case 'markdown':
      return extractMarkdownOutline(lines);
    case 'css':
      return extractCssOutline(lines);
    case 'sql':
      return extractSqlOutline(lines);
    case 'json':
      return extractJsonOutline(lines);
    case 'html':
      return extractMarkupOutline(lines, true);
    case 'xml':
      return extractMarkupOutline(lines, false);
    default:
      return [];
  }
}
