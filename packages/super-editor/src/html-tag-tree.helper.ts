export interface HtmlTagDepthSpan {
  readonly tagName: string;
  readonly depth: number;
  readonly startLine: number;
  readonly endLine: number;
  readonly startCol: number;
  readonly endCol: number;
}

export const VOID_HTML_TAGS = new Set([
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

export function analyzeHtmlTagTree(input: string, maxDepth = 6): HtmlTagDepthSpan[] {
  const depthLimit = Math.max(1, Math.min(6, maxDepth));
  const spans: HtmlTagDepthSpan[] = [];
  const stack: {
    tagName: string;
    lower: string;
    depth: number;
    startLine: number;
    startCol: number;
  }[] = [];

  let pos = 0;
  let line = 1;
  let col = 0;

  const advance = (slice: string): void => {
    for (const ch of slice) {
      if (ch === '\n') {
        line += 1;
        col = 0;
      } else {
        col += 1;
      }
    }
  };

  while (pos < input.length) {
    if (input.startsWith('<!--', pos)) {
      const end = input.indexOf('-->', pos + 4);
      const nextPos = end === -1 ? input.length : end + 3;
      advance(input.slice(pos, nextPos));
      pos = nextPos;
      continue;
    }
    if (input.startsWith('<!', pos) || input.startsWith('<?', pos)) {
      const end = input.indexOf('>', pos + 2);
      const nextPos = end === -1 ? input.length : end + 1;
      advance(input.slice(pos, nextPos));
      pos = nextPos;
      continue;
    }
    if (input.startsWith('</', pos)) {
      const closeLine = line;
      const end = input.indexOf('>', pos + 2);
      const nextPos = end === -1 ? input.length : end + 1;
      const slice = input.slice(pos, nextPos);
      const closeName =
        slice
          .replace(/^<\/|>$/g, '')
          .trim()
          .split(/\s+/)[0]
          ?.toLowerCase() ?? '';
      advance(slice);
      const closeEndCol = col;
      pos = nextPos;
      for (let idx = stack.length - 1; idx >= 0; idx -= 1) {
        const frame = stack[idx];
        if (frame && frame.lower === closeName) {
          stack.splice(idx);
          spans.push({
            tagName: frame.tagName,
            depth: Math.min(frame.depth, depthLimit),
            startLine: frame.startLine,
            endLine: Math.max(closeLine, frame.startLine),
            startCol: frame.startCol,
            endCol: closeEndCol,
          });
          break;
        }
      }
      continue;
    }
    if (input[pos] === '<') {
      const openLine = line;
      const openCol = col;
      let end = pos + 1;
      let quote: string | null = null;
      while (end < input.length) {
        const ch = input[end] ?? '';
        if (quote) {
          if (ch === quote) {
            quote = null;
          }
        } else if (ch === '"' || ch === "'") {
          quote = ch;
        } else if (ch === '>') {
          end += 1;
          break;
        }
        end += 1;
      }
      const slice = input.slice(pos, end);
      advance(slice);
      const endCol = col;
      pos = end;

      const inner = slice.replace(/^<|>$/g, '').trim();
      const selfClosing = inner.endsWith('/');
      const tagMatch = /^[A-Za-z][A-Za-z0-9:-]*/.exec(inner);
      if (!tagMatch) {
        continue;
      }
      const tagName = tagMatch[0];
      const lower = tagName.toLowerCase();
      const depth = Math.min(stack.length + 1, depthLimit);
      if (selfClosing || VOID_HTML_TAGS.has(lower)) {
        spans.push({
          tagName,
          depth,
          startLine: openLine,
          endLine: line,
          startCol: openCol,
          endCol,
        });
      } else {
        stack.push({ tagName, lower, depth, startLine: openLine, startCol: openCol });
      }
      continue;
    }

    const ch = input[pos] ?? '';
    if (ch === '\n') {
      line += 1;
      col = 0;
    } else {
      col += 1;
    }
    pos += 1;
  }

  for (const frame of stack) {
    spans.push({
      tagName: frame.tagName,
      depth: Math.min(frame.depth, depthLimit),
      startLine: frame.startLine,
      endLine: Math.max(line, frame.startLine),
      startCol: frame.startCol,
      endCol: col,
    });
  }

  return spans.sort((a, b) => a.startLine - b.startLine || a.startCol - b.startCol);
}
