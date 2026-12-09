import { BatchTextEdit, EditorPosition, IndentStyle, LanguageId } from './editor-backend.models';

export interface StatementCompletionEdit {
  readonly edits: readonly BatchTextEdit[];
  readonly nextCaret: EditorPosition;
  readonly description: string;
  readonly changed: boolean;
}

function indentUnitStr(indentStyle: IndentStyle): string {
  return indentStyle.useTabs ? '\t' : ' '.repeat(Math.max(1, indentStyle.size));
}

function scanDelimiters(
  line: string,
  language: LanguageId,
): {
  unclosedQuote: string | null;
  unclosedStack: string[];
} {
  let inQuote: string | null = null;
  let escaped = false;
  const stack: string[] = [];

  for (let i = 0; i < line.length; i += 1) {
    const ch = line[i] ?? '';
    if (inQuote) {
      if (escaped) {
        escaped = false;
      } else if (ch === '\\') {
        escaped = true;
      } else if (ch === inQuote) {
        inQuote = null;
      }
      continue;
    }
    if (ch === '"' || ch === '`') {
      inQuote = ch;
    } else if (ch === "'") {
      const next = line[i + 1] ?? '';
      const next2 = line[i + 2] ?? '';
      const isRustLifetime = language === 'rust' && /[A-Za-z_]/.test(next) && next2 !== "'";
      if (!isRustLifetime) {
        inQuote = "'";
      }
    } else if (ch === '(' || ch === '[') {
      stack.push(ch);
    } else if (ch === ')' && stack[stack.length - 1] === '(') {
      stack.pop();
    } else if (ch === ']' && stack[stack.length - 1] === '[') {
      stack.pop();
    }
  }

  return { unclosedQuote: inQuote, unclosedStack: stack };
}

function stripTrailingComment(line: string): string {
  let inQuote: string | null = null;
  let escaped = false;
  for (let i = 0; i < line.length; i += 1) {
    const ch = line[i] ?? '';
    if (inQuote) {
      if (escaped) escaped = false;
      else if (ch === '\\') escaped = true;
      else if (ch === inQuote) inQuote = null;
      continue;
    }
    if (ch === '"' || ch === "'" || ch === '`') {
      inQuote = ch;
    } else if (ch === '/' && line[i + 1] === '/') {
      return line.slice(0, i);
    }
  }
  return line;
}

function isTsJsBlockHeader(trimmed: string): boolean {
  if (trimmed.endsWith('}')) return false;
  const stripped = trimmed.replace(
    /^(?:(?:export|default|async|abstract|declare|public|private|protected)\s+)+/,
    '',
  );
  return (
    /^(?:if|else\s+if|for|while|switch|catch|function|class|interface|enum|namespace)(?:\b|[({<])/.test(
      stripped,
    ) ||
    stripped === 'else' ||
    stripped === 'try' ||
    stripped === 'finally'
  );
}

function isRustBlockHeader(trimmed: string): boolean {
  if (trimmed.endsWith('}')) return false;
  if (trimmed.startsWith('let ') && trimmed.includes('=')) {
    const rhs = trimmed.slice(trimmed.indexOf('=') + 1).trimStart();
    return /^(?:match|if)(?:\b|\s)/.test(rhs);
  }
  const stripped = trimmed.replace(/^(?:(?:pub(?:\([^)]*\))?|async|unsafe|const|extern)\s+)+/, '');
  return (
    /^(?:fn|if|else\s+if|while|for|match|struct|enum|trait|impl|mod)(?:\b|[({<])/.test(stripped) ||
    stripped === 'else' ||
    stripped === 'loop'
  );
}

function isPythonBlockHeader(trimmed: string): boolean {
  const stripped = trimmed.replace(/^async\s+/, '');
  return (
    /^(?:def|class|if|elif|for|while|except|with|match|case)(?:\b|\()/.test(stripped) ||
    stripped === 'else' ||
    stripped === 'try' ||
    stripped === 'finally' ||
    stripped === 'except'
  );
}

function isJavaBlockHeader(trimmed: string): boolean {
  if (trimmed.endsWith('}') || trimmed.endsWith(';')) return false;
  const stripped = trimmed.replace(
    /^(?:(?:public|private|protected|static|final|abstract|sealed|non-sealed|synchronized|default)\s+)+/,
    '',
  );
  if (
    /^(?:if|else\s+if|for|while|switch|catch|synchronized|class|interface|enum|record|@interface)(?:\b|[({<])/.test(
      stripped,
    ) ||
    stripped === 'else' ||
    stripped === 'try' ||
    stripped === 'finally'
  ) {
    return true;
  }
  const parenIdx = stripped.indexOf('(');
  if (parenIdx > 0) {
    const beforeParen = stripped.slice(0, parenIdx).trim();
    if (
      !beforeParen.includes('=') &&
      !beforeParen.includes('.') &&
      beforeParen.split(/\s+/).length >= 2
    ) {
      return true;
    }
  }
  return false;
}

/**
 * Client/browser fallback mirroring Rust `dc_editor_core::complete_current_statement`.
 */
export function completeCurrentStatementClient(
  text: string,
  language: LanguageId,
  pos: EditorPosition,
  indentStyle: IndentStyle = { useTabs: false, size: 2 },
): StatementCompletionEdit {
  const lines = text.split('\n').map((l) => (l.endsWith('\r') ? l.slice(0, -1) : l));
  const line1 = Math.max(1, Math.min(lines.length, pos.line));
  const lineStr = lines[line1 - 1] ?? '';
  const baseIndent = /^[\t ]*/.exec(lineStr)?.[0] ?? '';
  const innerIndent = `${baseIndent}${indentUnitStr(indentStyle)}`;
  const trimmed = lineStr.trim();

  if (!trimmed || trimmed.startsWith('//') || trimmed.startsWith('#') || trimmed.startsWith('/*')) {
    const endPos: EditorPosition = { line: line1, column: lineStr.length + 1 };
    return {
      edits: [{ start: endPos, end: endPos, newText: `\n${baseIndent}` }],
      nextCaret: { line: line1 + 1, column: baseIndent.length + 1 },
      description: 'Insert new line',
      changed: true,
    };
  }

  const codePart = stripTrailingComment(lineStr);
  const codeTrimEnd = codePart.trimEnd();
  const codeTrimmed = codePart.trim();
  const codeEndCol = codeTrimEnd.length + 1;
  const insertAt: EditorPosition = { line: line1, column: codeEndCol };

  const { unclosedQuote, unclosedStack } = scanDelimiters(codeTrimEnd, language);
  let closingSuffix = unclosedQuote ?? '';
  for (let i = unclosedStack.length - 1; i >= 0; i -= 1) {
    const d = unclosedStack[i];
    if (d === '(') closingSuffix += ')';
    else if (d === '[') closingSuffix += ']';
  }

  if (codeTrimEnd.endsWith('{') && !closingSuffix) {
    const endPos: EditorPosition = { line: line1, column: lineStr.length + 1 };
    return {
      edits: [{ start: endPos, end: endPos, newText: `\n${innerIndent}\n${baseIndent}}` }],
      nextCaret: { line: line1 + 1, column: innerIndent.length + 1 },
      description: 'Open block body',
      changed: true,
    };
  }

  if (language === 'python') {
    if (codeTrimEnd.endsWith(':') && !closingSuffix) {
      const endPos: EditorPosition = { line: line1, column: lineStr.length + 1 };
      return {
        edits: [{ start: endPos, end: endPos, newText: `\n${innerIndent}` }],
        nextCaret: { line: line1 + 1, column: innerIndent.length + 1 },
        description: 'Open Python block body',
        changed: true,
      };
    }
    if (isPythonBlockHeader(codeTrimmed)) {
      const colon = codeTrimmed.endsWith(':') ? '' : ':';
      const suffix = `${closingSuffix}${colon}\n${innerIndent}`;
      return {
        edits: [{ start: insertAt, end: insertAt, newText: suffix }],
        nextCaret: { line: line1 + 1, column: innerIndent.length + 1 },
        description: 'Complete Python block statement',
        changed: true,
      };
    }
  }

  const isBlockHeader =
    language === 'rust'
      ? isRustBlockHeader(codeTrimmed)
      : language === 'java'
        ? isJavaBlockHeader(codeTrimmed)
        : language === 'typeScript' || language === 'javaScript'
          ? isTsJsBlockHeader(codeTrimmed) || (codeTrimmed.endsWith('=>') && !closingSuffix)
          : false;

  if (isBlockHeader && !codeTrimmed.endsWith(';')) {
    let suffix = closingSuffix;
    if (
      (language === 'rust' && /\bfn\s+[A-Za-z0-9_]+$/.test(codeTrimmed)) ||
      ((language === 'typeScript' || language === 'javaScript') &&
        /\bfunction\s+[A-Za-z0-9_$]+$/.test(codeTrimmed))
    ) {
      suffix += '()';
    }
    suffix += ` {\n${innerIndent}\n${baseIndent}}`;
    return {
      edits: [{ start: insertAt, end: insertAt, newText: suffix }],
      nextCaret: { line: line1 + 1, column: innerIndent.length + 1 },
      description: 'Complete block statement',
      changed: true,
    };
  }

  if (
    !closingSuffix &&
    (codeTrimmed.endsWith(';') || codeTrimmed.endsWith('}') || codeTrimmed.endsWith(','))
  ) {
    const endPos: EditorPosition = { line: line1, column: lineStr.length + 1 };
    return {
      edits: [{ start: endPos, end: endPos, newText: `\n${baseIndent}` }],
      nextCaret: { line: line1 + 1, column: baseIndent.length + 1 },
      description: 'Start next statement',
      changed: true,
    };
  }

  const needsSemi =
    language === 'typeScript' ||
    language === 'javaScript' ||
    language === 'java' ||
    language === 'rust' ||
    language === 'css';
  const suffix =
    needsSemi && !codeTrimmed.endsWith(';') && !codeTrimmed.endsWith(':')
      ? `${closingSuffix};`
      : closingSuffix;
  if (!suffix) {
    const endPos: EditorPosition = { line: line1, column: lineStr.length + 1 };
    return {
      edits: [{ start: endPos, end: endPos, newText: `\n${baseIndent}` }],
      nextCaret: { line: line1 + 1, column: baseIndent.length + 1 },
      description: 'Insert new line',
      changed: true,
    };
  }

  return {
    edits: [{ start: insertAt, end: insertAt, newText: suffix }],
    nextCaret: { line: line1, column: codeEndCol + suffix.length },
    description: 'Complete current statement',
    changed: true,
  };
}
