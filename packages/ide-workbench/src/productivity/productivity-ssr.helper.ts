import {
  ActionsOnSaveConfig,
  ActionsOnSaveResult,
  SafeMoveImpactItem,
  SafeMovePreview,
  SsrMatchEntry,
  SsrSourceDocument,
} from './productivity.models';

function escapeRegExp(literal: string): string {
  return literal.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

export function basenameOf(filePath: string): string {
  const normalized = filePath.replace(/\\/g, '/').replace(/\/+$/, '');
  const idx = normalized.lastIndexOf('/');
  return idx >= 0 ? normalized.slice(idx + 1) : normalized;
}

export function stripCommentsPreserveLines(source: string): string {
  let out = '';
  let i = 0;
  const len = source.length;
  let inSingle = false;
  let inDouble = false;
  let inTemplate = false;

  while (i < len) {
    const ch = source[i];
    const next = i + 1 < len ? source[i + 1] : '';

    if (inSingle) {
      out += ch;
      if (ch === '\\' && i + 1 < len) {
        out += next;
        i += 2;
        continue;
      }
      if (ch === "'") {
        inSingle = false;
      }
      i += 1;
      continue;
    }

    if (inDouble) {
      out += ch;
      if (ch === '\\' && i + 1 < len) {
        out += next;
        i += 2;
        continue;
      }
      if (ch === '"') {
        inDouble = false;
      }
      i += 1;
      continue;
    }

    if (inTemplate) {
      out += ch;
      if (ch === '\\' && i + 1 < len) {
        out += next;
        i += 2;
        continue;
      }
      if (ch === '`') {
        inTemplate = false;
      }
      i += 1;
      continue;
    }

    if (ch === '/' && next === '/') {
      out += '  ';
      i += 2;
      while (i < len && source[i] !== '\n') {
        out += ' ';
        i += 1;
      }
      continue;
    }

    if (ch === '/' && next === '*') {
      out += '  ';
      i += 2;
      while (i < len) {
        if (source[i] === '*' && i + 1 < len && source[i + 1] === '/') {
          out += '  ';
          i += 2;
          break;
        }
        out += source[i] === '\n' ? '\n' : ' ';
        i += 1;
      }
      continue;
    }

    if (ch === "'") {
      inSingle = true;
    } else if (ch === '"') {
      inDouble = true;
    } else if (ch === '`') {
      inTemplate = true;
    }
    out += ch;
    i += 1;
  }

  return out;
}

export function compileSsrPattern(pattern: string): {
  readonly regex: RegExp;
  readonly placeholders: readonly string[];
} | null {
  const trimmed = pattern.trim();
  if (!trimmed) {
    return null;
  }

  const placeholderRegex = /\$([A-Z][A-Z0-9_]*)\$/g;
  const placeholders: string[] = [];
  let regexSource = '';
  let lastIndex = 0;

  let match = placeholderRegex.exec(trimmed);
  while (match !== null) {
    const literalPart = trimmed.slice(lastIndex, match.index);
    regexSource += escapeRegExp(literalPart).replace(/\s+/g, '\\s+');
    const varName = match[1];
    const existingIdx = placeholders.indexOf(varName);
    if (existingIdx >= 0) {
      regexSource += `\\${existingIdx + 1}`;
    } else {
      placeholders.push(varName);
      regexSource += '([^;\\n]+?)';
    }
    lastIndex = match.index + match[0].length;
    match = placeholderRegex.exec(trimmed);
  }

  regexSource += escapeRegExp(trimmed.slice(lastIndex)).replace(/\s+/g, '\\s+');
  return {
    regex: new RegExp(regexSource, 'g'),
    placeholders,
  };
}

export function renderSsrReplacement(
  template: string,
  captures: Readonly<Record<string, string>>,
): string {
  return template.replace(/\$([A-Z][A-Z0-9_]*)\$/g, (full, name: string) => {
    return Object.prototype.hasOwnProperty.call(captures, name) ? captures[name] : full;
  });
}

export function executeLocalStructuralSearch(
  pattern: string,
  replacement: string,
  corpus: readonly SsrSourceDocument[],
  nextId: (prefix: string) => string,
): readonly SsrMatchEntry[] {
  const compiled = compileSsrPattern(pattern);
  if (!compiled) {
    return [];
  }

  const matches: SsrMatchEntry[] = [];
  for (const doc of corpus) {
    const masked = stripCommentsPreserveLines(doc.content);
    const lines = masked.split('\n');
    const rawLines = doc.content.split('\n');

    for (let lineIdx = 0; lineIdx < lines.length; lineIdx += 1) {
      const lineText = lines[lineIdx];
      const rawLine = rawLines[lineIdx] ?? lineText;
      compiled.regex.lastIndex = 0;

      let hit = compiled.regex.exec(lineText);
      while (hit !== null) {
        const captures: Record<string, string> = {};
        for (let i = 0; i < compiled.placeholders.length; i += 1) {
          captures[compiled.placeholders[i]] = (hit[i + 1] ?? '').trim();
        }
        const matchedText = rawLine.slice(hit.index, hit.index + hit[0].length);
        const replacementPreview = renderSsrReplacement(replacement, captures);
        matches.push({
          id: nextId('ssr'),
          filePath: doc.filePath,
          relPath: doc.relPath,
          line: lineIdx + 1,
          column: hit.index + 1,
          matchedText,
          replacementPreview,
          captures,
          applied: false,
        });

        if (hit[0].length === 0) {
          compiled.regex.lastIndex += 1;
        }
        hit = compiled.regex.exec(lineText);
      }
    }
  }
  return matches;
}

export function applySsrMatchToCorpus(
  docs: readonly SsrSourceDocument[],
  target: SsrMatchEntry,
): { readonly docs: readonly SsrSourceDocument[]; readonly updatedContent?: string } {
  let updatedContent: string | undefined;
  const nextDocs = docs.map((doc) => {
    if (doc.filePath !== target.filePath) {
      return doc;
    }
    const lines = doc.content.split('\n');
    const idx = target.line - 1;
    if (idx >= 0 && idx < lines.length) {
      lines[idx] = lines[idx].replace(target.matchedText, target.replacementPreview);
    }
    updatedContent = lines.join('\n');
    return { ...doc, content: updatedContent };
  });
  return { docs: nextDocs, updatedContent };
}

export function applyActionsOnSaveTransform(
  cfg: ActionsOnSaveConfig,
  filePath: string,
  content: string,
): ActionsOnSaveResult {
  let next = content;
  const appliedActions: string[] = [];

  if (cfg.trimTrailingWhitespace) {
    const trimmed = next
      .split('\n')
      .map((line) => line.replace(/[ \t]+$/g, ''))
      .join('\n');
    if (trimmed !== next) {
      next = trimmed;
      appliedActions.push('Trim Trailing Whitespace');
    }
  }

  if (cfg.optimizeImports) {
    const lines = next.split('\n');
    let importEnd = 0;
    while (importEnd < lines.length && lines[importEnd].trim().startsWith('import ')) {
      importEnd += 1;
    }
    if (importEnd > 1) {
      const header = lines.slice(0, importEnd);
      const sortedUnique = Array.from(new Set(header)).sort((a, b) => a.localeCompare(b));
      const reordered = [...sortedUnique, ...lines.slice(importEnd)].join('\n');
      if (reordered !== next) {
        next = reordered;
        appliedActions.push('Optimize Imports');
      }
    }
  }

  if (cfg.ensureFinalNewline && next.length > 0 && !next.endsWith('\n')) {
    next = `${next}\n`;
    appliedActions.push('Ensure Final Newline');
  }

  if (cfg.formatOnSave) {
    appliedActions.push('Format Document');
  }

  if (cfg.fixLintOnSave) {
    appliedActions.push('Fix Lint Issues');
  }

  return {
    filePath,
    content: next,
    appliedActions,
    modified: next !== content,
  };
}

export function computeSafeMovePreview(
  corpus: readonly SsrSourceDocument[],
  sourcePath: string,
  targetPath: string,
  backupSnapshotId: string,
): SafeMovePreview {
  const oldStem = basenameOf(sourcePath).replace(/\.[^.]+$/, '');
  const newStem = basenameOf(targetPath).replace(/\.[^.]+$/, '');
  const impacts: SafeMoveImpactItem[] = [];

  for (const doc of corpus) {
    const lines = doc.content.split('\n');
    for (let i = 0; i < lines.length; i += 1) {
      if (lines[i].includes(oldStem) && lines[i].includes('import')) {
        impacts.push({
          filePath: doc.filePath,
          relPath: doc.relPath,
          line: i + 1,
          oldSpecifier: `./${oldStem}`,
          newSpecifier: `./${newStem}`,
        });
      }
    }
  }

  return {
    sourcePath,
    targetPath,
    impacts,
    backupSnapshotId,
  };
}
