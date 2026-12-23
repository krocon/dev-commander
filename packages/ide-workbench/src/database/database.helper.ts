import {
  ConnectionConfig,
  ExportFormat,
  QueryResult,
  SelectedCellDetail,
  SqlCellValue,
  SqlDialect,
  SqlStatementSpan,
} from './database.models';

const SQL_KEYWORDS = new Set<string>([
  'SELECT',
  'DISTINCT',
  'FROM',
  'WHERE',
  'AND',
  'OR',
  'NOT',
  'IN',
  'IS',
  'NULL',
  'AS',
  'ON',
  'JOIN',
  'INNER',
  'LEFT',
  'RIGHT',
  'FULL',
  'OUTER',
  'CROSS',
  'GROUP',
  'BY',
  'HAVING',
  'ORDER',
  'ASC',
  'DESC',
  'LIMIT',
  'OFFSET',
  'INSERT',
  'INTO',
  'VALUES',
  'UPDATE',
  'SET',
  'DELETE',
  'CREATE',
  'ALTER',
  'DROP',
  'TABLE',
  'VIEW',
  'INDEX',
  'PRIMARY',
  'KEY',
  'FOREIGN',
  'REFERENCES',
  'UNIQUE',
  'DEFAULT',
  'UNION',
  'ALL',
  'WITH',
  'CASE',
  'WHEN',
  'THEN',
  'ELSE',
  'END',
  'LIKE',
  'BETWEEN',
  'EXISTS',
  'RETURNING',
  'PRAGMA',
  'EXPLAIN',
]);

export function getSqlDialectLabel(dialect: SqlDialect): string {
  switch (dialect) {
    case 'sqlite':
      return 'SQLite';
    case 'postgres':
      return 'PostgreSQL';
    case 'mysql':
      return 'MySQL';
  }
}

export function formatConnectionOptionLabel(
  conn: Pick<ConnectionConfig, 'name' | 'dialect'>,
): string {
  const name = conn.name.trim();
  const dialect = getSqlDialectLabel(conn.dialect);
  const suffix = `(${dialect})`;
  if (name.toLowerCase().includes(suffix.toLowerCase())) {
    return name;
  }
  return `${name} ${suffix}`;
}

export function defaultDialectPort(dialect: SqlDialect): number | null {
  switch (dialect) {
    case 'sqlite':
      return null;
    case 'postgres':
      return 5432;
    case 'mysql':
      return 3306;
  }
}

export function formatSqlCell(cell: SqlCellValue): string {
  switch (cell.type) {
    case 'null':
      return 'NULL';
    case 'integer':
    case 'float':
      return String(cell.value);
    case 'text':
    case 'blob':
      return cell.value;
  }
}

export function cellInt(value: number): SqlCellValue {
  return { type: 'integer', value };
}

export function cellFloat(value: number): SqlCellValue {
  return { type: 'float', value };
}

export function cellText(value: string): SqlCellValue {
  return { type: 'text', value };
}

export function cellNull(): SqlCellValue {
  return { type: 'null' };
}

export function cellBlob(value: string): SqlCellValue {
  return { type: 'blob', value };
}

export function inferPrimaryTableName(sql: string): string {
  const match = /\b(?:FROM|INTO|UPDATE)\s+["`]?([a-zA-Z0-9_]+)["`]?/i.exec(sql);
  return match?.[1] ?? 'query_result';
}

export function buildCellDetail(
  rowIndex: number,
  columnIndex: number,
  columnName: string,
  cell: SqlCellValue,
): SelectedCellDetail {
  const rawText = formatSqlCell(cell);
  if (cell.type === 'text') {
    const trimmed = cell.value.trim();
    if (
      (trimmed.startsWith('{') && trimmed.endsWith('}')) ||
      (trimmed.startsWith('[') && trimmed.endsWith(']'))
    ) {
      try {
        const parsed: unknown = JSON.parse(trimmed);
        return {
          rowIndex,
          columnIndex,
          columnName,
          cell,
          rawText,
          formattedText: JSON.stringify(parsed, null, 2),
          isJson: true,
        };
      } catch {
        // Not valid JSON; display plain text.
      }
    }
  }
  return {
    rowIndex,
    columnIndex,
    columnName,
    cell,
    rawText,
    formattedText: rawText,
    isJson: false,
  };
}

export function splitSqlStatementsBasic(text: string): readonly SqlStatementSpan[] {
  const spans: SqlStatementSpan[] = [];
  const len = text.length;
  let pos = 0;
  let line = 1;

  let stmtStart: number | null = null;
  let stmtStartLine = 1;
  let stmtLastEnd = 0;
  let stmtLastLine = 1;

  while (pos < len) {
    const ch = text[pos];
    if (ch === ' ' || ch === '\t' || ch === '\r' || ch === '\n') {
      if (ch === '\n') {
        line += 1;
      }
      pos += 1;
      continue;
    }

    if (ch === '-' && text[pos + 1] === '-') {
      pos += 2;
      while (pos < len && text[pos] !== '\n') {
        pos += 1;
      }
      continue;
    }

    if (ch === '/' && text[pos + 1] === '*') {
      pos += 2;
      while (pos + 1 < len && !(text[pos] === '*' && text[pos + 1] === '/')) {
        if (text[pos] === '\n') {
          line += 1;
        }
        pos += 1;
      }
      pos = pos + 1 < len ? pos + 2 : len;
      continue;
    }

    if (ch === ';') {
      if (stmtStart !== null) {
        const sql = text.slice(stmtStart, stmtLastEnd).trim();
        if (sql.length > 0) {
          spans.push({
            index: spans.length,
            sql,
            startLine: stmtStartLine,
            endLine: stmtLastLine,
            startOffset: stmtStart,
            endOffset: pos + 1,
          });
        }
        stmtStart = null;
      }
      pos += 1;
      continue;
    }

    if (stmtStart === null) {
      stmtStart = pos;
      stmtStartLine = line;
    }

    if (ch === "'" || ch === '"' || ch === '`') {
      const quote = ch;
      pos += 1;
      while (pos < len) {
        if (text[pos] === '\n') {
          line += 1;
        }
        if (text[pos] === quote) {
          if (text[pos + 1] === quote) {
            pos += 2;
            continue;
          }
          pos += 1;
          break;
        }
        pos += 1;
      }
      stmtLastEnd = pos;
      stmtLastLine = line;
      continue;
    }

    pos += 1;
    stmtLastEnd = pos;
    stmtLastLine = line;
  }

  if (stmtStart !== null) {
    const sql = text.slice(stmtStart, stmtLastEnd).trim();
    if (sql.length > 0) {
      spans.push({
        index: spans.length,
        sql,
        startLine: stmtStartLine,
        endLine: stmtLastLine,
        startOffset: stmtStart,
        endOffset: stmtLastEnd,
      });
    }
  }

  return spans;
}

/**
 * Resolves the exact SQL statement to execute given the textarea's selection range:
 * - When a non-empty text selection exists, executes the selected SQL text.
 * - Otherwise selects the statement spanning the current cursor offset (or line).
 */
export function resolveSqlStatementAtSelection(
  text: string,
  selectionStart: number,
  selectionEnd: number,
): string {
  const safeStart = Math.max(0, Math.min(text.length, selectionStart));
  const safeEnd = Math.max(safeStart, Math.min(text.length, selectionEnd));

  if (safeEnd > safeStart) {
    const selected = text.slice(safeStart, safeEnd).trim();
    if (selected.length > 0) {
      return selected;
    }
  }

  const spans = splitSqlStatementsBasic(text);
  if (spans.length === 0) {
    return text.trim();
  }

  const direct = spans.find((span) => {
    const start = span.startOffset ?? 0;
    const end = span.endOffset ?? text.length;
    return safeStart >= start && safeStart <= end;
  });
  if (direct) {
    return direct.sql;
  }

  let cursorLine = 1;
  for (let i = 0; i < safeStart; i += 1) {
    if (text[i] === '\n') {
      cursorLine += 1;
    }
  }
  const sameLine = spans.find((span) => cursorLine >= span.startLine && cursorLine <= span.endLine);
  if (sameLine) {
    return sameLine.sql;
  }

  const nextAfterCursor = spans.find((span) => (span.startOffset ?? 0) >= safeStart);
  if (nextAfterCursor) {
    return nextAfterCursor.sql;
  }

  return spans[spans.length - 1].sql;
}

export function formatSqlBasic(sql: string): string {
  const trimmed = sql.trim();
  if (!trimmed) {
    return '';
  }

  // Preserve string literals and comments by splitting around them.
  const segments = trimmed.split(/('(?:''|[^'])*'|"(?:""|[^"])*"|--[^\n]*|\/\*[\s\S]*?\*\/)/g);
  const transformed = segments
    .map((segment, index) => {
      if (index % 2 === 1) {
        return segment;
      }
      let next = segment.replace(/[ \t]+/g, ' ');
      next = next.replace(/\b([a-zA-Z_][a-zA-Z0-9_]*)\b/g, (word) => {
        const upper = word.toUpperCase();
        return SQL_KEYWORDS.has(upper) ? upper : word;
      });
      next = next.replace(
        /\s*\b(LEFT OUTER JOIN|RIGHT OUTER JOIN|FULL OUTER JOIN|INNER JOIN|LEFT JOIN|RIGHT JOIN|FULL JOIN|CROSS JOIN|GROUP BY|ORDER BY|UNION ALL|FROM|WHERE|HAVING|JOIN|LIMIT|OFFSET|SET|VALUES|UNION|RETURNING)\b/g,
        '\n$1',
      );
      next = next.replace(/\s*\b(AND|OR)\b/g, '\n  $1');
      next = next.replace(/;\s*/g, ';\n\n');
      return next;
    })
    .join('');

  return transformed
    .split('\n')
    .map((line) => line.trimEnd())
    .join('\n')
    .replace(/\n{3,}/g, '\n\n')
    .trim();
}

function escapeCsvField(value: string): string {
  if (/[",\r\n]/.test(value)) {
    return `"${value.replace(/"/g, '""')}"`;
  }
  return value;
}

function escapeMarkdownCell(value: string): string {
  return value.replace(/\|/g, '\\|').replace(/\r\n/g, '<br>').replace(/\n/g, '<br>');
}

function quoteSqlIdentifier(ident: string): string {
  return `"${ident.replace(/"/g, '""')}"`;
}

export function exportQueryResultClient(
  result: QueryResult,
  tableName: string,
  format: ExportFormat,
): string {
  switch (format) {
    case 'csv': {
      if (result.columns.length === 0) {
        return '';
      }
      const lines: string[] = [result.columns.map(escapeCsvField).join(',')];
      for (const row of result.rows) {
        lines.push(
          result.columns
            .map((_, idx) => {
              const cell = row[idx];
              if (!cell || cell.type === 'null') {
                return '';
              }
              return escapeCsvField(formatSqlCell(cell));
            })
            .join(','),
        );
      }
      return `${lines.join('\n')}\n`;
    }
    case 'json': {
      const items = result.rows.map((row) => {
        const obj: Record<string, string | number | null> = {};
        result.columns.forEach((col, idx) => {
          const cell = row[idx];
          if (!cell || cell.type === 'null') {
            obj[col] = null;
          } else {
            obj[col] = cell.value;
          }
        });
        return obj;
      });
      return JSON.stringify(items, null, 2);
    }
    case 'markdown': {
      if (result.columns.length === 0) {
        return '';
      }
      const header = `| ${result.columns.map(escapeMarkdownCell).join(' | ')} |`;
      const divider = `| ${result.columns.map(() => '---').join(' | ')} |`;
      const body = result.rows.map(
        (row) =>
          `| ${result.columns
            .map((_, idx) => {
              const cell = row[idx];
              return escapeMarkdownCell(cell ? formatSqlCell(cell) : 'NULL');
            })
            .join(' | ')} |`,
      );
      return `${[header, divider, ...body].join('\n')}\n`;
    }
    case 'sqlInsert': {
      if (result.columns.length === 0 || result.rows.length === 0) {
        return '';
      }
      const safeTable = quoteSqlIdentifier(tableName.trim() || 'query_result');
      const cols = result.columns.map(quoteSqlIdentifier).join(', ');
      const statements = result.rows.map((row) => {
        const vals = result.columns.map((_, idx) => {
          const cell = row[idx];
          if (!cell || cell.type === 'null') {
            return 'NULL';
          }
          if (cell.type === 'integer' || cell.type === 'float') {
            return Number.isFinite(cell.value) ? String(cell.value) : 'NULL';
          }
          if (cell.type === 'blob') {
            const hex = cell.value.replace(/^0x/i, '');
            return `X'${hex}'`;
          }
          return `'${cell.value.replace(/'/g, "''")}'`;
        });
        return `INSERT INTO ${safeTable} (${cols}) VALUES (${vals.join(', ')});`;
      });
      return `${statements.join('\n')}\n`;
    }
  }
}

export function exportFormatMeta(
  format: ExportFormat,
  tableName: string,
): { readonly label: string; readonly filename: string } {
  switch (format) {
    case 'csv':
      return { label: 'CSV', filename: `${tableName}.csv` };
    case 'json':
      return { label: 'JSON', filename: `${tableName}.json` };
    case 'markdown':
      return { label: 'Markdown', filename: `${tableName}.md` };
    case 'sqlInsert':
      return { label: 'SQL INSERT', filename: `${tableName}.sql` };
  }
}

export function toDatabaseErrorMessage(err: unknown): string {
  if (err instanceof Error) {
    return err.message;
  }
  return String(err);
}
