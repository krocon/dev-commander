import {
  XmlAttribute,
  XmlError,
  XmlNode,
  XmlValidationResult,
  XPathMatch,
} from './structured-modes.models';

// ============================================================================
// XML
// ============================================================================

export function encodeXmlEntities(input: string): string {
  return input
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&apos;');
}

export function decodeXmlEntities(input: string): string {
  return input.replace(
    /&(#x[0-9a-fA-F]+|#\d+|amp|lt|gt|quot|apos|nbsp);/g,
    (full, entity: string) => {
      switch (entity) {
        case 'amp':
          return '&';
        case 'lt':
          return '<';
        case 'gt':
          return '>';
        case 'quot':
          return '"';
        case 'apos':
          return "'";
        case 'nbsp':
          return '\u00A0';
        default:
          if (entity.startsWith('#x') || entity.startsWith('#X')) {
            const code = Number.parseInt(entity.slice(2), 16);
            return Number.isFinite(code) ? String.fromCodePoint(code) : full;
          }
          if (entity.startsWith('#')) {
            const code = Number.parseInt(entity.slice(1), 10);
            return Number.isFinite(code) ? String.fromCodePoint(code) : full;
          }
          return full;
      }
    },
  );
}

interface MutableXmlNode {
  tag: string;
  attributes: XmlAttribute[];
  text: string;
  children: MutableXmlNode[];
  line: number;
  endLine: number;
}

function parseXmlDocumentInternal(input: string): {
  declaration: string | null;
  root: XmlNode | null;
  error: XmlError | null;
} {
  let pos = 0;
  let line = 1;
  let col = 1;
  let declaration: string | null = null;
  const stack: MutableXmlNode[] = [];
  let root: MutableXmlNode | null = null;

  const advance = (count: number): void => {
    const end = Math.min(input.length, pos + count);
    while (pos < end) {
      if (input[pos] === '\n') {
        line += 1;
        col = 1;
      } else {
        col += 1;
      }
      pos += 1;
    }
  };

  const skipWs = (): void => {
    while (pos < input.length && /\s/.test(input[pos] ?? '')) {
      advance(1);
    }
  };

  const readName = (): { name: string; error: XmlError | null } => {
    const startCh = input[pos] ?? '';
    if (!/[A-Za-z_:]/.test(startCh)) {
      return {
        name: '',
        error: { line, column: col, message: `Invalid XML name start '${startCh}'` },
      };
    }
    const start = pos;
    while (pos < input.length && /[A-Za-z0-9_.:-]/.test(input[pos] ?? '')) {
      advance(1);
    }
    return { name: input.slice(start, pos), error: null };
  };

  while (pos < input.length) {
    if (input.startsWith('<!--', pos)) {
      const startLine = line;
      const startCol = col;
      const end = input.indexOf('-->', pos + 4);
      if (end === -1) {
        return {
          declaration,
          root: null,
          error: { line: startLine, column: startCol, message: 'Unterminated XML comment' },
        };
      }
      advance(end + 3 - pos);
      continue;
    }

    if (input.startsWith('<![CDATA[', pos)) {
      const startLine = line;
      const startCol = col;
      const end = input.indexOf(']]>', pos + 9);
      if (end === -1) {
        return {
          declaration,
          root: null,
          error: { line: startLine, column: startCol, message: 'Unterminated CDATA section' },
        };
      }
      const cdata = input.slice(pos + 9, end);
      advance(end + 3 - pos);
      const top = stack[stack.length - 1];
      if (top) {
        top.text += cdata;
      } else if (cdata.trim()) {
        return {
          declaration,
          root: null,
          error: {
            line: startLine,
            column: startCol,
            message: 'CDATA section outside root element',
          },
        };
      }
      continue;
    }

    if (input.startsWith('<?', pos)) {
      const startLine = line;
      const startCol = col;
      const end = input.indexOf('?>', pos + 2);
      if (end === -1) {
        return {
          declaration,
          root: null,
          error: {
            line: startLine,
            column: startCol,
            message: 'Unterminated processing instruction',
          },
        };
      }
      const pi = input.slice(pos, end + 2);
      if (pi.startsWith('<?xml') && declaration === null) {
        declaration = pi;
      }
      advance(end + 2 - pos);
      continue;
    }

    if (input.startsWith('<!', pos)) {
      const startLine = line;
      const startCol = col;
      const end = input.indexOf('>', pos + 2);
      if (end === -1) {
        return {
          declaration,
          root: null,
          error: { line: startLine, column: startCol, message: 'Unterminated DOCTYPE declaration' },
        };
      }
      advance(end + 1 - pos);
      continue;
    }

    if (input.startsWith('</', pos)) {
      const closeLine = line;
      const closeCol = col;
      advance(2);
      const nameRes = readName();
      if (nameRes.error) {
        return { declaration, root: null, error: nameRes.error };
      }
      skipWs();
      if (input[pos] !== '>') {
        return {
          declaration,
          root: null,
          error: { line, column: col, message: `Expected '>' to close </${nameRes.name}>` },
        };
      }
      advance(1);

      const popped = stack.pop();
      if (!popped) {
        return {
          declaration,
          root: null,
          error: {
            line: closeLine,
            column: closeCol,
            message: `Unexpected closing tag </${nameRes.name}>`,
          },
        };
      }
      if (popped.tag !== nameRes.name) {
        return {
          declaration,
          root: null,
          error: {
            line: closeLine,
            column: closeCol,
            message: `Mismatched closing tag: expected </${popped.tag}>, found </${nameRes.name}>`,
          },
        };
      }
      popped.endLine = closeLine;
      popped.text = popped.text.trim();
      const parent = stack[stack.length - 1];
      if (parent) {
        parent.children.push(popped);
      } else {
        if (root) {
          return {
            declaration,
            root: null,
            error: {
              line: closeLine,
              column: closeCol,
              message: 'Multiple root elements are not allowed in XML',
            },
          };
        }
        root = popped;
      }
      continue;
    }

    if (input[pos] === '<') {
      const openLine = line;
      const openCol = col;
      if (stack.length === 0 && root !== null) {
        return {
          declaration,
          root: null,
          error: {
            line: openLine,
            column: openCol,
            message: 'Multiple root elements are not allowed in XML',
          },
        };
      }
      advance(1);
      const nameRes = readName();
      if (nameRes.error) {
        return { declaration, root: null, error: nameRes.error };
      }
      const attributes: XmlAttribute[] = [];
      const seenAttrs = new Set<string>();
      let selfClosing = false;

      while (true) {
        skipWs();
        if (input.startsWith('/>', pos)) {
          advance(2);
          selfClosing = true;
          break;
        }
        if (input[pos] === '>') {
          advance(1);
          break;
        }
        if (pos >= input.length) {
          return {
            declaration,
            root: null,
            error: {
              line: openLine,
              column: openCol,
              message: `Unclosed start tag <${nameRes.name}>`,
            },
          };
        }

        const attrNameRes = readName();
        if (attrNameRes.error) {
          return { declaration, root: null, error: attrNameRes.error };
        }
        if (seenAttrs.has(attrNameRes.name)) {
          return {
            declaration,
            root: null,
            error: {
              line,
              column: col,
              message: `Duplicate attribute '${attrNameRes.name}' on <${nameRes.name}>`,
            },
          };
        }
        seenAttrs.add(attrNameRes.name);
        skipWs();
        if (input[pos] !== '=') {
          return {
            declaration,
            root: null,
            error: {
              line,
              column: col,
              message: `Expected '=' after attribute '${attrNameRes.name}'`,
            },
          };
        }
        advance(1);
        skipWs();
        const quote = input[pos];
        if (quote !== '"' && quote !== "'") {
          return {
            declaration,
            root: null,
            error: {
              line,
              column: col,
              message: `Attribute '${attrNameRes.name}' value must be quoted`,
            },
          };
        }
        advance(1);
        const valStartLine = line;
        const valStartCol = col;
        const valStart = pos;
        let closedQuote = false;
        while (pos < input.length) {
          const ch = input[pos];
          if (ch === quote) {
            closedQuote = true;
            break;
          }
          if (ch === '<') {
            return {
              declaration,
              root: null,
              error: {
                line,
                column: col,
                message: `Unescaped '<' inside attribute '${attrNameRes.name}'`,
              },
            };
          }
          advance(1);
        }
        if (!closedQuote) {
          return {
            declaration,
            root: null,
            error: {
              line: valStartLine,
              column: valStartCol,
              message: `Unterminated attribute value for '${attrNameRes.name}'`,
            },
          };
        }
        const rawVal = input.slice(valStart, pos);
        advance(1); // consume quote
        attributes.push({ name: attrNameRes.name, value: decodeXmlEntities(rawVal) });
      }

      const node: MutableXmlNode = {
        tag: nameRes.name,
        attributes,
        text: '',
        children: [],
        line: openLine,
        endLine: line,
      };
      if (selfClosing) {
        const parent = stack[stack.length - 1];
        if (parent) {
          parent.children.push(node);
        } else {
          root = node;
        }
      } else {
        stack.push(node);
      }
      continue;
    }

    const textLine = line;
    const textCol = col;
    const nextLt = input.indexOf('<', pos);
    const sliceEnd = nextLt === -1 ? input.length : nextLt;
    const rawText = input.slice(pos, sliceEnd);
    advance(sliceEnd - pos);
    const decoded = decodeXmlEntities(rawText);
    const top = stack[stack.length - 1];
    if (top) {
      top.text += decoded;
    } else if (decoded.trim()) {
      return {
        declaration,
        root: null,
        error: {
          line: textLine,
          column: textCol,
          message: 'Unexpected character data outside root element',
        },
      };
    }
  }

  const unclosed = stack.pop();
  if (unclosed) {
    return {
      declaration,
      root: null,
      error: { line: unclosed.line, column: 1, message: `Unclosed element <${unclosed.tag}>` },
    };
  }
  if (!root) {
    return {
      declaration,
      root: null,
      error: { line: 1, column: 1, message: 'XML document has no root element' },
    };
  }
  return { declaration, root, error: null };
}

export function validateXml(input: string): XmlValidationResult {
  const res = parseXmlDocumentInternal(input);
  if (res.error) {
    return { valid: false, errors: [res.error] };
  }
  return { valid: true, errors: [] };
}

export function parseXmlTree(input: string): { root: XmlNode | null; error: XmlError | null } {
  const res = parseXmlDocumentInternal(input);
  return { root: res.root, error: res.error };
}

function formatXmlNode(node: XmlNode, depth: number, indentUnit: string): string {
  const indent = indentUnit.repeat(depth);
  const attrs = node.attributes.map((a) => ` ${a.name}="${encodeXmlEntities(a.value)}"`).join('');

  if (node.children.length === 0 && !node.text) {
    return `${indent}<${node.tag}${attrs} />`;
  }
  if (node.children.length === 0) {
    return `${indent}<${node.tag}${attrs}>${encodeXmlEntities(node.text)}</${node.tag}>`;
  }
  const lines = [`${indent}<${node.tag}${attrs}>`];
  if (node.text) {
    lines.push(`${indentUnit.repeat(depth + 1)}${encodeXmlEntities(node.text)}`);
  }
  for (const child of node.children) {
    lines.push(formatXmlNode(child, depth + 1, indentUnit));
  }
  lines.push(`${indent}</${node.tag}>`);
  return lines.join('\n');
}

export function formatXmlText(
  input: string,
  indentSpaces = 2,
): { text: string; error: XmlError | null } {
  const parsed = parseXmlDocumentInternal(input);
  if (parsed.error || !parsed.root) {
    return { text: input, error: parsed.error };
  }
  const indentUnit = ' '.repeat(Math.max(1, Math.min(8, indentSpaces)));
  const body = formatXmlNode(parsed.root, 0, indentUnit);
  return {
    text: parsed.declaration ? `${parsed.declaration}\n${body}` : body,
    error: null,
  };
}

interface XPathStep {
  readonly axis: 'child' | 'descendant';
  readonly targetKind: 'tag' | 'wildcard' | 'attribute' | 'text';
  readonly targetName: string;
  readonly predicate:
    | { readonly kind: 'attrEquals'; readonly name: string; readonly value: string }
    | { readonly kind: 'attrExists'; readonly name: string }
    | { readonly kind: 'position'; readonly pos: number }
    | null;
}

function parseXPathExpr(expr: string): { steps: XPathStep[]; error: string | null } {
  const trimmed = expr.trim();
  if (!trimmed) {
    return { steps: [], error: 'XPath expression cannot be empty' };
  }
  let i = 0;
  const steps: XPathStep[] = [];

  while (i < trimmed.length) {
    let axis: 'child' | 'descendant' = 'child';
    if (trimmed.startsWith('//', i)) {
      axis = 'descendant';
      i += 2;
    } else if (trimmed[i] === '/') {
      axis = 'child';
      i += 1;
    }

    const start = i;
    let inBracket = false;
    let quote: string | null = null;
    while (i < trimmed.length) {
      const ch = trimmed[i] ?? '';
      if (quote) {
        if (ch === quote) {
          quote = null;
        }
      } else if (ch === '"' || ch === "'") {
        quote = ch;
      } else if (ch === '[') {
        inBracket = true;
      } else if (ch === ']') {
        inBracket = false;
      } else if (ch === '/' && !inBracket) {
        break;
      }
      i += 1;
    }

    const rawStep = trimmed.slice(start, i).trim();
    if (!rawStep) {
      return { steps: [], error: 'Empty step in XPath expression' };
    }

    let head = rawStep;
    let predRaw: string | null = null;
    const bIdx = rawStep.indexOf('[');
    if (bIdx !== -1) {
      if (!rawStep.endsWith(']')) {
        return { steps: [], error: `Unterminated predicate in '${rawStep}'` };
      }
      head = rawStep.slice(0, bIdx).trim();
      predRaw = rawStep.slice(bIdx + 1, -1).trim();
    }

    let targetKind: XPathStep['targetKind'] = 'tag';
    let targetName = head;
    if (head === '*') {
      targetKind = 'wildcard';
    } else if (head === 'text()') {
      targetKind = 'text';
    } else if (head.startsWith('@')) {
      targetKind = 'attribute';
      targetName = head.slice(1);
      if (!targetName) {
        return { steps: [], error: "Empty attribute selector '@'" };
      }
    }

    let predicate: XPathStep['predicate'] = null;
    if (predRaw !== null) {
      if (predRaw.startsWith('@')) {
        const body = predRaw.slice(1);
        const eqIdx = body.indexOf('=');
        if (eqIdx !== -1) {
          const attrName = body.slice(0, eqIdx).trim();
          let val = body.slice(eqIdx + 1).trim();
          if (
            (val.startsWith('"') && val.endsWith('"')) ||
            (val.startsWith("'") && val.endsWith("'"))
          ) {
            val = val.slice(1, -1);
          }
          predicate = { kind: 'attrEquals', name: attrName, value: val };
        } else {
          predicate = { kind: 'attrExists', name: body.trim() };
        }
      } else if (/^\d+$/.test(predRaw) && Number(predRaw) > 0) {
        predicate = { kind: 'position', pos: Number(predRaw) };
      } else {
        return { steps: [], error: `Unsupported XPath predicate '[${predRaw}]'` };
      }
    }

    steps.push({ axis, targetKind, targetName, predicate });
  }

  return { steps, error: null };
}

function collectXmlDescendants(
  node: XmlNode,
  path: string,
  out: { path: string; node: XmlNode }[],
): void {
  out.push({ path, node });
  for (const child of node.children) {
    collectXmlDescendants(child, `${path}/${child.tag}`, out);
  }
}

export function queryXPath(
  input: string,
  expr: string,
): { matches: XPathMatch[]; error: string | null } {
  const parsed = parseXmlDocumentInternal(input);
  if (parsed.error || !parsed.root) {
    return {
      matches: [],
      error: parsed.error
        ? `XML parse error at ${parsed.error.line}:${parsed.error.column}: ${parsed.error.message}`
        : 'Invalid XML',
    };
  }
  const xpath = parseXPathExpr(expr);
  if (xpath.error) {
    return { matches: [], error: xpath.error };
  }

  const root = parsed.root;
  const rootPath = `/${root.tag}`;
  let current: { path: string; node: XmlNode }[] = [];
  const results: XPathMatch[] = [];

  for (let stepIdx = 0; stepIdx < xpath.steps.length; stepIdx += 1) {
    const step = xpath.steps[stepIdx];
    if (!step) {
      continue;
    }
    const isLast = stepIdx + 1 === xpath.steps.length;

    if (step.targetKind === 'attribute') {
      const pool: { path: string; node: XmlNode }[] = [];
      if (stepIdx === 0) {
        if (step.axis === 'descendant') {
          collectXmlDescendants(root, rootPath, pool);
        } else {
          pool.push({ path: rootPath, node: root });
        }
      } else if (step.axis === 'descendant') {
        for (const item of current) {
          collectXmlDescendants(item.node, item.path, pool);
        }
      } else {
        pool.push(...current);
      }

      for (const item of pool) {
        for (const attr of item.node.attributes) {
          if (attr.name === step.targetName || step.targetName === '*') {
            results.push({
              path: `${item.path}/@${attr.name}`,
              nodeKind: 'attribute',
              name: attr.name,
              value: attr.value,
              line: item.node.line,
            });
          }
        }
      }
      return { matches: results, error: null };
    }

    if (step.targetKind === 'text') {
      for (const item of current) {
        if (item.node.text) {
          results.push({
            path: `${item.path}/text()`,
            nodeKind: 'text',
            name: item.node.tag,
            value: item.node.text,
            line: item.node.line,
          });
        }
      }
      return { matches: results, error: null };
    }

    let candidates: { path: string; node: XmlNode }[] = [];
    const matchesTag = (node: XmlNode): boolean =>
      step.targetKind === 'wildcard' || node.tag === step.targetName;

    if (stepIdx === 0) {
      if (step.axis === 'child') {
        if (matchesTag(root)) {
          candidates.push({ path: rootPath, node: root });
        }
      } else {
        const all: { path: string; node: XmlNode }[] = [];
        collectXmlDescendants(root, rootPath, all);
        candidates = all.filter((entry) => matchesTag(entry.node));
      }
    } else {
      for (const parent of current) {
        if (step.axis === 'child') {
          for (const child of parent.node.children) {
            if (matchesTag(child)) {
              candidates.push({ path: `${parent.path}/${child.tag}`, node: child });
            }
          }
        } else {
          const desc: { path: string; node: XmlNode }[] = [];
          for (const child of parent.node.children) {
            collectXmlDescendants(child, `${parent.path}/${child.tag}`, desc);
          }
          candidates.push(...desc.filter((entry) => matchesTag(entry.node)));
        }
      }
    }

    if (step.predicate) {
      const pred = step.predicate;
      if (pred.kind === 'attrEquals') {
        candidates = candidates.filter((c) =>
          c.node.attributes.some((a) => a.name === pred.name && a.value === pred.value),
        );
      } else if (pred.kind === 'attrExists') {
        candidates = candidates.filter((c) => c.node.attributes.some((a) => a.name === pred.name));
      } else {
        const nth = candidates[pred.pos - 1];
        candidates = nth ? [nth] : [];
      }
    }

    current = candidates;
    if (isLast) {
      for (const item of current) {
        results.push({
          path: item.path,
          nodeKind: 'element',
          name: item.node.tag,
          value: item.node.text,
          line: item.node.line,
        });
      }
    }
  }

  return { matches: results, error: null };
}
