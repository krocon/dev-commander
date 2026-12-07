import { TodoItem, TodoTag } from './productivity.models';

const COMMENT_COLON_RE = /\b(TODO|FIXME|HACK|BUG|NOTE)\b(?:\([^)]*\))?\s*:\s*(.*)$/i;
const COMMENT_UPPER_RE = /\b(TODO|FIXME|HACK|BUG|NOTE)\b(?:\([^)]*\))?(?:\s+(.*)|\s*)$/;
const PLAIN_COLON_RE = /\b(TODO|FIXME|HACK|BUG|NOTE)\b(?:\([^)]*\))?\s*:\s*(.*)$/;

function toTodoTag(raw: string): TodoTag {
  const upper = raw.toUpperCase();
  if (upper === 'FIXME' || upper === 'HACK' || upper === 'BUG' || upper === 'NOTE') {
    return upper;
  }
  return 'TODO';
}

function cleanTodoText(raw: string): string {
  let text = raw.trim();
  if (text.endsWith('*/')) {
    text = text.slice(0, -2).trim();
  }
  if (text.endsWith('-->')) {
    text = text.slice(0, -3).trim();
  }
  return text;
}

function findCommentOffset(line: string): number | null {
  const trimmed = line.trimStart();
  const leadingWs = line.length - trimmed.length;
  if (trimmed.startsWith('* ') || trimmed.startsWith(';\t') || trimmed.startsWith('; ')) {
    return leadingWs + 1;
  }
  for (let i = 0; i < line.length; i += 1) {
    const ch = line[i];
    const next = line[i + 1];
    if (ch === '/' && next === '/') {
      if (i === 0 || line[i - 1] !== ':') {
        return i + 2;
      }
    }
    if (ch === '/' && next === '*') {
      return i + 2;
    }
    if (ch === '-' && next === '-') {
      return i + 2;
    }
    if (line.startsWith('<!--', i)) {
      return i + 4;
    }
    if (ch === '#' && (i === 0 || /\s/.test(line[i - 1] ?? ''))) {
      return i + 1;
    }
  }
  return null;
}

function matchTodoLine(line: string): { column: number; tag: TodoTag; text: string } | null {
  const offset = findCommentOffset(line);
  if (offset !== null) {
    const tail = line.slice(offset);
    const colonMatch = COMMENT_COLON_RE.exec(tail);
    if (colonMatch && colonMatch[1]) {
      return {
        column: offset + (colonMatch.index ?? 0) + 1,
        tag: toTodoTag(colonMatch[1]),
        text: cleanTodoText(colonMatch[2] ?? ''),
      };
    }
    const upperMatch = COMMENT_UPPER_RE.exec(tail);
    if (upperMatch && upperMatch[1]) {
      return {
        column: offset + (upperMatch.index ?? 0) + 1,
        tag: toTodoTag(upperMatch[1]),
        text: cleanTodoText(upperMatch[2] ?? ''),
      };
    }
    return null;
  }
  const plainMatch = PLAIN_COLON_RE.exec(line);
  if (plainMatch && plainMatch[1]) {
    return {
      column: (plainMatch.index ?? 0) + 1,
      tag: toTodoTag(plainMatch[1]),
      text: cleanTodoText(plainMatch[2] ?? ''),
    };
  }
  return null;
}

type LineCommentStyle =
  { kind: 'blockOpen' } | { kind: 'line'; prefix: string } | { kind: 'plain' };

function classifyLineStyle(
  line: string,
  inBlock: boolean,
): { style: LineCommentStyle; nextInBlock: boolean } {
  const openIdx = line.indexOf('/*');
  if (openIdx >= 0) {
    const closedAfter = line.indexOf('*/', openIdx + 2) >= 0;
    return closedAfter
      ? { style: { kind: 'plain' }, nextInBlock: false }
      : { style: { kind: 'blockOpen' }, nextInBlock: true };
  }
  if (inBlock) {
    const closes = line.includes('*/');
    return {
      style: closes ? { kind: 'plain' } : { kind: 'blockOpen' },
      nextInBlock: !closes,
    };
  }
  const trimmed = line.trimStart();
  if (trimmed.startsWith('//'))
    return { style: { kind: 'line', prefix: '//' }, nextInBlock: false };
  if (trimmed.startsWith('--'))
    return { style: { kind: 'line', prefix: '--' }, nextInBlock: false };
  if (trimmed.startsWith('#')) return { style: { kind: 'line', prefix: '#' }, nextInBlock: false };
  return { style: { kind: 'plain' }, nextInBlock: false };
}

function leadingSpacesAfterPrefix(
  line: string,
  prefix: string,
): { indent: number; body: string } | null {
  const trimmed = line.trimStart();
  if (!trimmed.startsWith(prefix)) {
    return null;
  }
  const rest = trimmed.slice(prefix.length);
  const body = rest.replace(/^[ \t]+/, '');
  return { indent: rest.length - body.length, body };
}

/**
 * Scans in-memory document text for single-line and WebStorm-style multiline TODO comments.
 */
export function scanTextTodos(
  filePath: string,
  relPath: string,
  text: string,
  inChangedFile = false,
): readonly TodoItem[] {
  const normPath = filePath.replace(/\\/g, '/');
  const normRel = (relPath || normPath).replace(/\\/g, '/');
  const lines = text.split(/\r?\n/);
  const items: TodoItem[] = [];
  let inBlock = false;
  let i = 0;

  while (i < lines.length) {
    const line = lines[i] ?? '';
    const { style, nextInBlock } = classifyLineStyle(line, inBlock);
    const matched = matchTodoLine(line);
    if (matched) {
      const startLine = i + 1;
      let endLine = startLine;
      const continuationLines: string[] = [];
      let cursor = i + 1;
      let blockOpen = nextInBlock;

      if (style.kind === 'blockOpen') {
        while (cursor < lines.length && blockOpen) {
          const nextLine = lines[cursor] ?? '';
          if (matchTodoLine(nextLine)) {
            break;
          }
          const closeIdx = nextLine.indexOf('*/');
          const closesHere = closeIdx >= 0;
          const segment = closesHere ? nextLine.slice(0, closeIdx) : nextLine;
          const trimmed = segment.trim();
          const stripped = trimmed.startsWith('*') ? trimmed.slice(1).trim() : trimmed;
          if (!stripped) {
            if (closesHere) {
              blockOpen = false;
              cursor += 1;
            }
            break;
          }
          continuationLines.push(stripped);
          endLine = cursor + 1;
          cursor += 1;
          if (closesHere) {
            blockOpen = false;
            break;
          }
        }
        inBlock = blockOpen;
        i = cursor;
      } else if (style.kind === 'line') {
        const baseIndent = leadingSpacesAfterPrefix(line, style.prefix)?.indent ?? 0;
        while (cursor < lines.length) {
          const nextLine = lines[cursor] ?? '';
          if (matchTodoLine(nextLine)) {
            break;
          }
          const parsed = leadingSpacesAfterPrefix(nextLine, style.prefix);
          if (!parsed) {
            break;
          }
          const clean = parsed.body.trim();
          if (!clean || parsed.indent <= baseIndent) {
            break;
          }
          continuationLines.push(clean);
          endLine = cursor + 1;
          cursor += 1;
        }
        inBlock = false;
        i = cursor;
      } else {
        inBlock = nextInBlock;
        i += 1;
      }

      items.push({
        id: `todo-buf-${normPath}:${startLine}:${matched.column}`,
        filePath: normPath,
        relPath: normRel,
        line: startLine,
        endLine,
        column: matched.column,
        tag: matched.tag,
        text: matched.text,
        continuationLines: continuationLines.length > 0 ? continuationLines : undefined,
        inChangedFile,
      });
      continue;
    }

    inBlock = nextInBlock;
    i += 1;
  }

  return items;
}
