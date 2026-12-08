import { Injectable, computed, inject, signal } from '@angular/core';
import { DesktopRuntimeService } from '@dev-commander/ui-kit';
import { SettingsStoreService } from '../settings/settings-store.service';
import {
  ColumnSchema,
  ConnectionConfig,
  ConnectionTestResult,
  DATABASE_BACKEND_API,
  DatabaseBackendApi,
  DatabaseSchema,
  ExplainPlanResult,
  ExportFormat,
  ExportPreviewState,
  InlineUpdatePreview,
  QueryResult,
  SelectedCellDetail,
  SqlCellValue,
  SqlDialect,
  SqlStatementSpan,
  TableSchema,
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

const DESKTOP_SQL_PLACEHOLDER = '-- Select a connection and write a SQL query';

const DEFAULT_SQL_CONSOLE = `-- Workspace Metrics (SQLite)
SELECT p.id, p.name, p.language, p.avg_build_ms, p.metadata_json
FROM projects p
ORDER BY p.avg_build_ms ASC
LIMIT 25;

SELECT *
FROM v_recent_builds
LIMIT 10;`;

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

interface FakeTableData {
  readonly schema: TableSchema;
  readonly rows: readonly (readonly SqlCellValue[])[];
}

function cellInt(value: number): SqlCellValue {
  return { type: 'integer', value };
}

function cellFloat(value: number): SqlCellValue {
  return { type: 'float', value };
}

function cellText(value: string): SqlCellValue {
  return { type: 'text', value };
}

function cellNull(): SqlCellValue {
  return { type: 'null' };
}

function cellBlob(value: string): SqlCellValue {
  return { type: 'blob', value };
}

/**
 * Pre-seeded in-memory SQLite workspace metrics backend so `pnpm start` and Vitest
 * run Database Studio without requiring a Tauri desktop runtime.
 */
export class BrowserDatabaseBackendFake implements DatabaseBackendApi {
  readonly isBrowserFake = true;

  private connections: ConnectionConfig[] = [
    {
      id: 'sqlite-workspace-metrics',
      name: 'Workspace Metrics (SQLite)',
      dialect: 'sqlite',
      pathOrHost: '.dev-commander/metrics.sqlite',
      port: null,
      database: 'metrics',
      username: null,
      credentialKey: null,
    },
    {
      id: 'pg-analytics-dev',
      name: 'Analytics Dev (PostgreSQL)',
      dialect: 'postgres',
      pathOrHost: 'localhost',
      port: 5432,
      database: 'dc_analytics',
      username: 'dev',
      credentialKey: 'keychain:dc-pg-analytics-dev',
    },
  ];

  private readonly tables = new Map<string, FakeTableData>();

  constructor() {
    this.seedWorkspaceMetricsDb();
  }

  async listConnections(): Promise<readonly ConnectionConfig[]> {
    return [...this.connections];
  }

  async saveConnection(connection: ConnectionConfig): Promise<readonly ConnectionConfig[]> {
    if (!connection.id.trim() || !connection.name.trim() || !connection.pathOrHost.trim()) {
      throw new Error('Connection name and file path or host are required.');
    }
    const sanitized: ConnectionConfig = {
      id: connection.id.trim(),
      name: connection.name.trim(),
      dialect: connection.dialect,
      pathOrHost: connection.pathOrHost.trim(),
      port: connection.port ?? defaultDialectPort(connection.dialect),
      database: connection.database?.trim() || null,
      username: connection.username?.trim() || null,
      credentialKey: connection.credentialKey?.trim() || null,
    };
    const index = this.connections.findIndex((item) => item.id === sanitized.id);
    if (index >= 0) {
      this.connections = this.connections.map((item, idx) => (idx === index ? sanitized : item));
    } else {
      this.connections = [...this.connections, sanitized];
    }
    return [...this.connections];
  }

  async removeConnection(connectionId: string): Promise<readonly ConnectionConfig[]> {
    this.connections = this.connections.filter((item) => item.id !== connectionId);
    return [...this.connections];
  }

  async testConnection(connection: ConnectionConfig): Promise<ConnectionTestResult> {
    if (!connection.pathOrHost.trim()) {
      return {
        ok: false,
        dialect: connection.dialect,
        serverVersion: null,
        elapsedMs: 1,
        message: 'Host or SQLite database path is required.',
      };
    }
    if (connection.dialect === 'sqlite') {
      return {
        ok: true,
        dialect: 'sqlite',
        serverVersion: '3.49.1 (browser preview)',
        elapsedMs: 2,
        message: `Connected to SQLite 3.49.1 (${connection.pathOrHost})`,
      };
    }
    const port = connection.port ?? defaultDialectPort(connection.dialect) ?? 0;
    const db = connection.database ?? 'default';
    return {
      ok: true,
      dialect: connection.dialect,
      serverVersion: connection.dialect === 'postgres' ? '16.4 (preview)' : '8.4 (preview)',
      elapsedMs: 6,
      message: `Validated ${getSqlDialectLabel(connection.dialect)} endpoint ${connection.pathOrHost}:${port}/${db} (credentialKey: ${connection.credentialKey ?? 'none'})`,
    };
  }

  async introspectSchema(connectionId: string): Promise<DatabaseSchema> {
    const tables: TableSchema[] = Array.from(this.tables.values()).map((entry) => entry.schema);
    return {
      connectionId,
      tables,
    };
  }

  async executeQuery(
    _connectionId: string,
    sql: string,
    limit = 500,
    offset = 0,
  ): Promise<QueryResult> {
    const trimmed = sql.trim().replace(/;+\s*$/, '');
    if (!trimmed) {
      throw new Error('SQL query cannot be empty.');
    }

    const upper = trimmed.toUpperCase();

    if (/^(INSERT|UPDATE|DELETE)\b/.test(upper)) {
      return {
        columns: [],
        rows: [],
        totalRowsReturned: 0,
        truncated: false,
        elapsedMs: 3,
        affectedRows: 1,
      };
    }

    const pragmaMatch = /^PRAGMA\s+table_info\(\s*["`]?([a-zA-Z0-9_]+)["`]?\s*\)$/i.exec(trimmed);
    if (pragmaMatch) {
      const table = this.findTable(pragmaMatch[1]);
      if (!table) {
        throw new Error(`no such table: ${pragmaMatch[1]}`);
      }
      const rows = table.schema.columns.map((col, idx) => [
        cellInt(idx),
        cellText(col.name),
        cellText(col.dataType),
        cellInt(col.nullable ? 0 : 1),
        col.defaultValue ? cellText(col.defaultValue) : cellNull(),
        cellInt(col.isPrimaryKey ? 1 : 0),
      ]);
      return {
        columns: ['cid', 'name', 'type', 'notnull', 'dflt_value', 'pk'],
        rows,
        totalRowsReturned: rows.length,
        truncated: false,
        elapsedMs: 1,
        affectedRows: 0,
      };
    }

    const fromMatch = /\bFROM\s+["`]?([a-zA-Z0-9_]+)["`]?/i.exec(trimmed);
    if (!fromMatch) {
      if (/^SELECT\s+sqlite_version\(\)/i.test(trimmed)) {
        return {
          columns: ['sqlite_version()'],
          rows: [[cellText('3.49.1')]],
          totalRowsReturned: 1,
          truncated: false,
          elapsedMs: 1,
          affectedRows: 0,
        };
      }
      if (/^SELECT\s+1\b/i.test(trimmed)) {
        return {
          columns: ['1'],
          rows: [[cellInt(1)]],
          totalRowsReturned: 1,
          truncated: false,
          elapsedMs: 1,
          affectedRows: 0,
        };
      }
      throw new Error('Unable to evaluate query in browser preview. Specify a FROM table or view.');
    }

    const tableName = fromMatch[1];
    const table = this.findTable(tableName);
    if (!table) {
      throw new Error(`no such table: ${tableName}`);
    }

    let workingRows = [...table.rows];
    const allColumns = table.schema.columns.map((col) => col.name);

    // Basic WHERE support (`col = 'val'`, `col IS NULL`, `col IS NOT NULL`, `col > num`).
    const whereMatch = /\bWHERE\s+([\s\S]+?)(?:\bORDER\s+BY\b|\bGROUP\s+BY\b|\bLIMIT\b|$)/i.exec(
      trimmed,
    );
    if (whereMatch) {
      const clause = whereMatch[1].trim();
      workingRows = this.applySimpleWhere(allColumns, workingRows, clause);
    }

    // COUNT(*) aggregate shortcut.
    if (/^SELECT\s+COUNT\(\*\)/i.test(trimmed)) {
      return {
        columns: ['count'],
        rows: [[cellInt(workingRows.length)]],
        totalRowsReturned: 1,
        truncated: false,
        elapsedMs: 2,
        affectedRows: 0,
      };
    }

    // Basic ORDER BY support.
    const orderMatch = /\bORDER\s+BY\s+(?:[a-zA-Z0-9_]+\.)?([a-zA-Z0-9_]+)(?:\s+(ASC|DESC))?/i.exec(
      trimmed,
    );
    if (orderMatch) {
      const colIdx = allColumns.findIndex(
        (col) => col.toLowerCase() === orderMatch[1].toLowerCase(),
      );
      const desc = orderMatch[2]?.toUpperCase() === 'DESC';
      if (colIdx >= 0) {
        workingRows.sort((a, b) => compareCells(a[colIdx], b[colIdx]) * (desc ? -1 : 1));
      }
    }

    // Projection (`SELECT *` vs explicit column list).
    const selectMatch = /^SELECT\s+(?:DISTINCT\s+)?([\s\S]+?)\s+FROM\b/i.exec(trimmed);
    let projectedCols = allColumns;
    let projectedIndexes = allColumns.map((_, idx) => idx);
    if (selectMatch && selectMatch[1].trim() !== '*') {
      const rawItems = selectMatch[1].split(',').map((item) => item.trim());
      const resolvedCols: string[] = [];
      const resolvedIndexes: number[] = [];
      for (const item of rawItems) {
        const clean = item
          .replace(/\s+AS\s+["`]?[a-zA-Z0-9_]+["`]?$/i, '')
          .replace(/^[a-zA-Z0-9_]+\./, '')
          .replace(/^["`]|["`]$/g, '')
          .trim();
        const aliasMatch = /\s+AS\s+["`]?([a-zA-Z0-9_]+)["`]?$/i.exec(item);
        const colIdx = allColumns.findIndex((col) => col.toLowerCase() === clean.toLowerCase());
        if (colIdx >= 0) {
          resolvedCols.push(aliasMatch?.[1] ?? allColumns[colIdx]);
          resolvedIndexes.push(colIdx);
        }
      }
      if (resolvedCols.length > 0) {
        projectedCols = resolvedCols;
        projectedIndexes = resolvedIndexes;
      }
    }

    // LIMIT / OFFSET in SQL combined with caller pagination.
    const sqlLimitMatch = /\bLIMIT\s+(\d+)/i.exec(trimmed);
    const sqlOffsetMatch = /\bOFFSET\s+(\d+)/i.exec(trimmed);
    const effectiveLimit = sqlLimitMatch
      ? Math.min(Number(sqlLimitMatch[1]), limit)
      : Math.max(1, limit);
    const effectiveOffset = (sqlOffsetMatch ? Number(sqlOffsetMatch[1]) : 0) + offset;

    const sliced = workingRows.slice(effectiveOffset, effectiveOffset + effectiveLimit);
    const truncated = workingRows.length > effectiveOffset + effectiveLimit;
    const rows = sliced.map((row) => projectedIndexes.map((idx) => row[idx] ?? cellNull()));

    return {
      columns: projectedCols,
      rows,
      totalRowsReturned: rows.length,
      truncated,
      elapsedMs: 4,
      affectedRows: 0,
    };
  }

  async formatSql(sql: string): Promise<string> {
    return formatSqlBasic(sql);
  }

  async exportResult(
    result: QueryResult,
    tableName: string,
    format: ExportFormat,
  ): Promise<string> {
    return exportQueryResultClient(result, tableName, format);
  }

  private findTable(name: string): FakeTableData | undefined {
    const lower = name.toLowerCase();
    for (const [key, value] of this.tables.entries()) {
      if (key.toLowerCase() === lower) {
        return value;
      }
    }
    return undefined;
  }

  private applySimpleWhere(
    columns: readonly string[],
    rows: readonly (readonly SqlCellValue[])[],
    clause: string,
  ): (readonly SqlCellValue[])[] {
    const isNullMatch = /^(?:[a-zA-Z0-9_]+\.)?([a-zA-Z0-9_]+)\s+IS\s+(NOT\s+)?NULL$/i.exec(clause);
    if (isNullMatch) {
      const colIdx = columns.findIndex((c) => c.toLowerCase() === isNullMatch[1].toLowerCase());
      if (colIdx < 0) {
        return [...rows];
      }
      const wantNotNull = Boolean(isNullMatch[2]);
      return rows.filter((row) =>
        wantNotNull ? row[colIdx]?.type !== 'null' : row[colIdx]?.type === 'null',
      );
    }

    const eqMatch = /^(?:[a-zA-Z0-9_]+\.)?([a-zA-Z0-9_]+)\s*(=|!=|>|<)\s*(.+)$/.exec(clause);
    if (eqMatch) {
      const colIdx = columns.findIndex((c) => c.toLowerCase() === eqMatch[1].toLowerCase());
      if (colIdx < 0) {
        return [...rows];
      }
      const op = eqMatch[2];
      const rawVal = eqMatch[3].trim().replace(/^'|'$/g, '');
      const numVal = Number(rawVal);
      return rows.filter((row) => {
        const cell = row[colIdx];
        if (!cell || cell.type === 'null') {
          return false;
        }
        if ((op === '>' || op === '<') && !Number.isNaN(numVal)) {
          const cellNum = Number(formatSqlCell(cell));
          return op === '>' ? cellNum > numVal : cellNum < numVal;
        }
        const text = formatSqlCell(cell).toLowerCase();
        const matches = text === rawVal.toLowerCase();
        return op === '=' ? matches : !matches;
      });
    }
    return [...rows];
  }

  private seedWorkspaceMetricsDb(): void {
    const projectsCols: readonly ColumnSchema[] = [
      {
        name: 'id',
        dataType: 'INTEGER',
        nullable: false,
        isPrimaryKey: true,
        isForeignKey: false,
      },
      {
        name: 'name',
        dataType: 'TEXT',
        nullable: false,
        isPrimaryKey: false,
        isForeignKey: false,
      },
      {
        name: 'language',
        dataType: 'TEXT',
        nullable: false,
        isPrimaryKey: false,
        isForeignKey: false,
        defaultValue: "'rust'",
      },
      {
        name: 'avg_build_ms',
        dataType: 'REAL',
        nullable: true,
        isPrimaryKey: false,
        isForeignKey: false,
      },
      {
        name: 'checksum',
        dataType: 'BLOB',
        nullable: true,
        isPrimaryKey: false,
        isForeignKey: false,
      },
      {
        name: 'metadata_json',
        dataType: 'TEXT',
        nullable: true,
        isPrimaryKey: false,
        isForeignKey: false,
      },
    ];

    this.tables.set('projects', {
      schema: {
        name: 'projects',
        kind: 'table',
        columns: projectsCols,
        indexes: [{ name: 'idx_projects_name', unique: true, columns: ['name'] }],
      },
      rows: [
        [
          cellInt(1),
          cellText('dc-sql'),
          cellText('rust'),
          cellFloat(612.4),
          cellBlob('0xcafebabe'),
          cellText(
            '{"crate":"dc-sql","dialects":["sqlite","postgres","mysql"],"bundledSqlite":true,"coverage":96.4}',
          ),
        ],
        [
          cellInt(2),
          cellText('dc-editor-core'),
          cellText('rust'),
          cellFloat(845.2),
          cellBlob('0x01ff42a0'),
          cellText(
            '{"crate":"dc-editor-core","rope":true,"treeSitter":["rust","typescript","sql"]}',
          ),
        ],
        [
          cellInt(3),
          cellText('ide-workbench'),
          cellText('typescript'),
          cellFloat(1280.0),
          cellNull(),
          cellText('{"framework":"Angular 22","zoneless":true,"table":"@guiexpert/angular-table"}'),
        ],
        [
          cellInt(4),
          cellText('dc-docker'),
          cellText('rust'),
          cellFloat(534.8),
          cellNull(),
          cellNull(),
        ],
      ],
    });

    const buildsCols: readonly ColumnSchema[] = [
      {
        name: 'id',
        dataType: 'INTEGER',
        nullable: false,
        isPrimaryKey: true,
        isForeignKey: false,
      },
      {
        name: 'project_id',
        dataType: 'INTEGER',
        nullable: false,
        isPrimaryKey: false,
        isForeignKey: true,
      },
      {
        name: 'branch',
        dataType: 'TEXT',
        nullable: false,
        isPrimaryKey: false,
        isForeignKey: false,
      },
      {
        name: 'status',
        dataType: 'TEXT',
        nullable: false,
        isPrimaryKey: false,
        isForeignKey: false,
      },
      {
        name: 'duration_ms',
        dataType: 'INTEGER',
        nullable: false,
        isPrimaryKey: false,
        isForeignKey: false,
      },
      {
        name: 'notes',
        dataType: 'TEXT',
        nullable: true,
        isPrimaryKey: false,
        isForeignKey: false,
      },
      {
        name: 'created_at',
        dataType: 'TEXT',
        nullable: false,
        isPrimaryKey: false,
        isForeignKey: false,
      },
    ];

    this.tables.set('builds', {
      schema: {
        name: 'builds',
        kind: 'table',
        columns: buildsCols,
        indexes: [
          {
            name: 'idx_builds_project_branch',
            unique: false,
            columns: ['project_id', 'branch'],
          },
        ],
      },
      rows: [
        [
          cellInt(101),
          cellInt(1),
          cellText('main'),
          cellText('passed'),
          cellInt(610),
          cellText('All SQLite introspection & export tests green'),
          cellText('2026-12-04T19:10:00Z'),
        ],
        [
          cellInt(102),
          cellInt(2),
          cellText('feat/sql-gutter'),
          cellText('passed'),
          cellInt(842),
          cellNull(),
          cellText('2026-12-04T19:22:15Z'),
        ],
        [
          cellInt(103),
          cellInt(3),
          cellText('main'),
          cellText('passed'),
          cellInt(1275),
          cellText('{"lintWarnings":0,"bundleKb":248,"guiExpertGrid":true}'),
          cellText('2026-12-04T19:35:40Z'),
        ],
        [
          cellInt(104),
          cellInt(4),
          cellText('fix/compose-lines'),
          cellText('failed'),
          cellInt(412),
          cellNull(),
          cellText('2026-12-04T19:41:05Z'),
        ],
      ],
    });

    const deploymentsCols: readonly ColumnSchema[] = [
      {
        name: 'id',
        dataType: 'INTEGER',
        nullable: false,
        isPrimaryKey: true,
        isForeignKey: false,
      },
      {
        name: 'build_id',
        dataType: 'INTEGER',
        nullable: false,
        isPrimaryKey: false,
        isForeignKey: true,
      },
      {
        name: 'environment',
        dataType: 'TEXT',
        nullable: false,
        isPrimaryKey: false,
        isForeignKey: false,
      },
      {
        name: 'deployed_by',
        dataType: 'TEXT',
        nullable: false,
        isPrimaryKey: false,
        isForeignKey: false,
      },
      {
        name: 'release_notes',
        dataType: 'TEXT',
        nullable: true,
        isPrimaryKey: false,
        isForeignKey: false,
      },
    ];

    this.tables.set('deployments', {
      schema: {
        name: 'deployments',
        kind: 'table',
        columns: deploymentsCols,
        indexes: [{ name: 'idx_deployments_env', unique: false, columns: ['environment'] }],
      },
      rows: [
        [
          cellInt(501),
          cellInt(101),
          cellText('staging'),
          cellText('ci-bot'),
          cellText('Wave 5 SQL Database Studio preview'),
        ],
        [cellInt(502), cellInt(103), cellText('production'), cellText('release-mgr'), cellNull()],
      ],
    });

    const recentBuildsCols: readonly ColumnSchema[] = [
      {
        name: 'project_name',
        dataType: 'TEXT',
        nullable: false,
        isPrimaryKey: false,
        isForeignKey: false,
      },
      {
        name: 'branch',
        dataType: 'TEXT',
        nullable: false,
        isPrimaryKey: false,
        isForeignKey: false,
      },
      {
        name: 'status',
        dataType: 'TEXT',
        nullable: false,
        isPrimaryKey: false,
        isForeignKey: false,
      },
      {
        name: 'duration_ms',
        dataType: 'INTEGER',
        nullable: false,
        isPrimaryKey: false,
        isForeignKey: false,
      },
      {
        name: 'notes',
        dataType: 'TEXT',
        nullable: true,
        isPrimaryKey: false,
        isForeignKey: false,
      },
    ];

    this.tables.set('v_recent_builds', {
      schema: {
        name: 'v_recent_builds',
        kind: 'view',
        columns: recentBuildsCols,
        indexes: [],
      },
      rows: [
        [
          cellText('dc-sql'),
          cellText('main'),
          cellText('passed'),
          cellInt(610),
          cellText('All SQLite introspection & export tests green'),
        ],
        [
          cellText('dc-editor-core'),
          cellText('feat/sql-gutter'),
          cellText('passed'),
          cellInt(842),
          cellNull(),
        ],
        [
          cellText('ide-workbench'),
          cellText('main'),
          cellText('passed'),
          cellInt(1275),
          cellText('{"lintWarnings":0,"bundleKb":248,"guiExpertGrid":true}'),
        ],
        [
          cellText('dc-docker'),
          cellText('fix/compose-lines'),
          cellText('failed'),
          cellInt(412),
          cellNull(),
        ],
      ],
    });
  }
}

function compareCells(a: SqlCellValue | undefined, b: SqlCellValue | undefined): number {
  const aNull = !a || a.type === 'null';
  const bNull = !b || b.type === 'null';
  if (aNull && bNull) {
    return 0;
  }
  if (aNull) {
    return -1;
  }
  if (bNull) {
    return 1;
  }
  if (
    (a.type === 'integer' || a.type === 'float') &&
    (b.type === 'integer' || b.type === 'float')
  ) {
    return a.value - b.value;
  }
  return formatSqlCell(a).localeCompare(formatSqlCell(b));
}

@Injectable({ providedIn: 'root' })
export class DatabaseService {
  private readonly runtime = inject(DesktopRuntimeService);
  private readonly injectedApi = inject(DATABASE_BACKEND_API, { optional: true });
  private readonly settingsStore = inject(SettingsStoreService, { optional: true });
  private readonly fallbackFake = new BrowserDatabaseBackendFake();
  private readonly api: DatabaseBackendApi = this.injectedApi ?? this.fallbackFake;
  private readonly explicitDefaultDialect = signal<SqlDialect | null>(null);

  readonly isDesktopRuntime = computed<boolean>(
    () => this.runtime.isDesktopRuntime() || this.api.isBrowserFake !== true,
  );
  readonly usingBrowserFake = computed(() => !this.isDesktopRuntime());

  readonly connections = signal<readonly ConnectionConfig[]>([]);
  readonly selectedConnectionId = signal<string | null>(null);
  readonly schema = signal<DatabaseSchema | null>(null);
  readonly sqlText = signal<string>(
    !this.runtime.isDesktopRuntime() && this.api.isBrowserFake === true
      ? DEFAULT_SQL_CONSOLE
      : DESKTOP_SQL_PLACEHOLDER,
  );
  readonly queryResult = signal<QueryResult | null>(null);
  readonly lastExecutedSql = signal<string>('');
  readonly resultFilter = signal<string>('');
  readonly expandedTables = signal<ReadonlySet<string>>(
    !this.runtime.isDesktopRuntime() && this.api.isBrowserFake === true
      ? new Set<string>(['projects', 'builds'])
      : new Set<string>(),
  );
  readonly selectedCell = signal<SelectedCellDetail | null>(null);
  readonly exportPreview = signal<ExportPreviewState | null>(null);
  readonly explainPlan = signal<ExplainPlanResult | null>(null);
  readonly cellEditPreview = signal<InlineUpdatePreview | null>(null);
  readonly securityWarnings = signal<readonly string[]>([]);
  readonly activeQueryId = signal<string | null>(null);
  readonly loading = signal<boolean>(false);
  readonly executing = signal<boolean>(false);
  readonly errorMessage = signal<string | null>(null);
  readonly statusMessage = signal<string | null>(null);
  private queryCounter = 0;

  readonly selectedConnection = computed<ConnectionConfig | null>(() => {
    const id = this.selectedConnectionId();
    const list = this.connections();
    if (!id) {
      return list[0] ?? null;
    }
    return list.find((conn) => conn.id === id) ?? list[0] ?? null;
  });

  readonly tables = computed<readonly TableSchema[]>(() =>
    (this.schema()?.tables ?? []).filter((item) => item.kind === 'table'),
  );

  readonly views = computed<readonly TableSchema[]>(() =>
    (this.schema()?.tables ?? []).filter((item) => item.kind === 'view'),
  );

  readonly statements = computed<readonly SqlStatementSpan[]>(() =>
    splitSqlStatementsBasic(this.sqlText()),
  );

  readonly filteredRows = computed<readonly (readonly SqlCellValue[])[]>(() => {
    const result = this.queryResult();
    if (!result) {
      return [];
    }
    const query = this.resultFilter().trim().toLowerCase();
    if (!query) {
      return result.rows;
    }
    return result.rows.filter((row) =>
      row.some((cell) => formatSqlCell(cell).toLowerCase().includes(query)),
    );
  });

  readonly defaultDialect = computed<SqlDialect>(() => {
    const explicit = this.explicitDefaultDialect();
    if (explicit) {
      return explicit;
    }
    const configured = this.settingsStore?.committed().languagesAndTools.sqlDefaultDialect;
    if (configured === 'sqlite' || configured === 'mysql') {
      return configured;
    }
    return 'postgres';
  });

  setDefaultDialect(dialect: 'postgresql' | 'postgres' | 'sqlite' | 'mysql'): void {
    const normalized: SqlDialect = dialect === 'postgresql' ? 'postgres' : dialect;
    this.explicitDefaultDialect.set(normalized);
  }

  async initialize(): Promise<void> {
    this.loading.set(true);
    this.errorMessage.set(null);
    try {
      const list = await this.api.listConnections();
      this.connections.set(list);
      const activeId = this.selectedConnectionId() ?? list[0]?.id ?? null;
      this.selectedConnectionId.set(activeId);
      if (activeId) {
        const dbSchema = await this.api.introspectSchema(activeId);
        this.schema.set(dbSchema);
        // Never auto-execute SQL against a live desktop/custom database connection.
        if (this.usingBrowserFake()) {
          const firstStatement = this.statements()[0]?.sql;
          if (firstStatement) {
            await this.runQuery(firstStatement);
          }
        }
      }
    } catch (err) {
      this.errorMessage.set(toErrorMessage(err));
    } finally {
      this.loading.set(false);
    }
  }

  async selectConnection(connectionId: string): Promise<void> {
    this.selectedConnectionId.set(connectionId);
    this.selectedCell.set(null);
    this.exportPreview.set(null);
    await this.refreshSchema();
  }

  async refreshSchema(): Promise<void> {
    const conn = this.selectedConnection();
    if (!conn) {
      return;
    }
    this.loading.set(true);
    this.errorMessage.set(null);
    try {
      const dbSchema = await this.api.introspectSchema(conn.id);
      this.schema.set(dbSchema);
      this.statusMessage.set(`Loaded ${dbSchema.tables.length} schema objects for ${conn.name}.`);
    } catch (err) {
      this.errorMessage.set(toErrorMessage(err));
    } finally {
      this.loading.set(false);
    }
  }

  async testConnection(config?: ConnectionConfig): Promise<ConnectionTestResult | null> {
    const target = config ?? this.selectedConnection();
    if (!target) {
      this.errorMessage.set('Select or configure a data source first.');
      return null;
    }
    this.loading.set(true);
    this.errorMessage.set(null);
    try {
      const result = await this.api.testConnection(target);
      this.securityWarnings.set(result.warnings ?? []);
      if (result.ok) {
        this.statusMessage.set(`${result.message} (${result.elapsedMs} ms)`);
      } else {
        this.errorMessage.set(result.message);
      }
      return result;
    } catch (err) {
      this.errorMessage.set(toErrorMessage(err));
      return null;
    } finally {
      this.loading.set(false);
    }
  }

  async saveConnection(config: ConnectionConfig): Promise<void> {
    this.loading.set(true);
    this.errorMessage.set(null);
    try {
      const updated = await this.api.saveConnection(config);
      this.connections.set(updated);
      this.selectedConnectionId.set(config.id);
      const dbSchema = await this.api.introspectSchema(config.id);
      this.schema.set(dbSchema);
      this.statusMessage.set(`Saved data source "${config.name}".`);
    } catch (err) {
      this.errorMessage.set(toErrorMessage(err));
    } finally {
      this.loading.set(false);
    }
  }

  async removeConnection(connectionId: string): Promise<void> {
    this.loading.set(true);
    this.errorMessage.set(null);
    try {
      const updated = await this.api.removeConnection(connectionId);
      this.connections.set(updated);
      const nextId = updated[0]?.id ?? null;
      this.selectedConnectionId.set(nextId);
      if (nextId) {
        this.schema.set(await this.api.introspectSchema(nextId));
      } else {
        this.schema.set(null);
      }
      this.statusMessage.set('Removed data source.');
    } catch (err) {
      this.errorMessage.set(toErrorMessage(err));
    } finally {
      this.loading.set(false);
    }
  }

  setSqlText(sql: string): void {
    this.sqlText.set(sql);
  }

  async formatCurrentSql(): Promise<void> {
    const current = this.sqlText();
    if (!current.trim()) {
      return;
    }
    try {
      const formatted = await this.api.formatSql(current);
      this.sqlText.set(formatted);
      this.statusMessage.set('Formatted SQL console.');
    } catch (err) {
      this.errorMessage.set(toErrorMessage(err));
    }
  }

  async runQuery(sqlOverride?: string): Promise<void> {
    const conn = this.selectedConnection();
    if (!conn) {
      this.errorMessage.set('No active database connection selected.');
      return;
    }
    const statement = (sqlOverride ?? this.statements()[0]?.sql ?? this.sqlText()).trim();
    if (!statement) {
      this.errorMessage.set('Enter a SQL statement to execute.');
      return;
    }

    const queryId = `sql-q-${++this.queryCounter}-${Date.now()}`;
    this.activeQueryId.set(queryId);
    this.executing.set(true);
    this.errorMessage.set(null);
    this.selectedCell.set(null);
    this.exportPreview.set(null);
    this.cellEditPreview.set(null);
    try {
      const result = await this.api.executeQuery(conn.id, statement, 500, 0, {
        queryId,
        timeoutMs: conn.queryTimeoutMs ?? null,
        readOnly: conn.readOnly ?? false,
      });
      this.queryResult.set(result);
      this.lastExecutedSql.set(statement);
      if (result.columns.length > 0) {
        const truncNote = result.truncated ? ' (truncated)' : '';
        this.statusMessage.set(
          `Returned ${result.totalRowsReturned} rows${truncNote} in ${result.elapsedMs} ms.`,
        );
      } else {
        this.statusMessage.set(
          `Statement succeeded (${result.affectedRows} affected rows) in ${result.elapsedMs} ms.`,
        );
      }
    } catch (err) {
      this.errorMessage.set(toErrorMessage(err));
    } finally {
      this.executing.set(false);
      this.activeQueryId.set(null);
    }
  }

  async cancelActiveQuery(): Promise<void> {
    const qid = this.activeQueryId();
    if (!qid || !this.api.cancelQuery) {
      return;
    }
    try {
      const cancelled = await this.api.cancelQuery(qid);
      if (cancelled) {
        this.statusMessage.set('Cancellation signal sent to active SQL query.');
      }
    } catch (err) {
      this.errorMessage.set(toErrorMessage(err));
    }
  }

  async explainActiveStatement(sqlOverride?: string): Promise<void> {
    const conn = this.selectedConnection();
    if (!conn) {
      this.errorMessage.set('No active database connection selected.');
      return;
    }
    const statement = (sqlOverride ?? this.statements()[0]?.sql ?? this.sqlText()).trim();
    if (!statement) {
      this.errorMessage.set('Enter a SQL statement to explain.');
      return;
    }
    this.executing.set(true);
    this.errorMessage.set(null);
    try {
      if (this.api.explainQuery) {
        const plan = await this.api.explainQuery(conn.id, statement);
        this.explainPlan.set(plan);
        this.statusMessage.set(
          `EXPLAIN returned ${plan.planLines.length} plan step(s) in ${plan.elapsedMs} ms.`,
        );
      } else {
        const prefix = conn.dialect === 'sqlite' ? 'EXPLAIN QUERY PLAN ' : 'EXPLAIN ';
        const res = await this.api.executeQuery(conn.id, `${prefix}${statement}`, 200, 0);
        this.explainPlan.set({
          dialect: conn.dialect,
          planLines: res.rows.map((r) => r.map(formatSqlCell).join(' | ')),
          elapsedMs: res.elapsedMs,
          rawResult: res,
        });
      }
    } catch (err) {
      this.errorMessage.set(toErrorMessage(err));
    } finally {
      this.executing.set(false);
    }
  }

  dismissExplainPlan(): void {
    this.explainPlan.set(null);
  }

  async previewCellEdit(newRawValue: string): Promise<void> {
    const cell = this.selectedCell();
    const conn = this.selectedConnection();
    const result = this.queryResult();
    if (!cell || !conn || !result) {
      return;
    }
    const row = this.filteredRows()[cell.rowIndex];
    if (!row) {
      return;
    }
    const tableName = inferPrimaryTableName(this.lastExecutedSql() || this.sqlText());
    const tableSchema = this.schema()?.tables.find(
      (t) => t.name.toLowerCase() === tableName.toLowerCase(),
    );
    const pkFilters: [string, SqlCellValue][] = [];
    if (tableSchema) {
      for (const pkCol of tableSchema.columns.filter((c) => c.isPrimaryKey)) {
        const colIdx = result.columns.findIndex(
          (c) => c.toLowerCase() === pkCol.name.toLowerCase(),
        );
        if (colIdx >= 0 && row[colIdx]) {
          pkFilters.push([pkCol.name, row[colIdx]]);
        }
      }
    }
    const trimmed = newRawValue.trim();
    const parsedCell: SqlCellValue =
      trimmed.toUpperCase() === 'NULL'
        ? { type: 'null' }
        : /^-?\d+$/.test(trimmed) && cell.cell.type === 'integer'
          ? { type: 'integer', value: Number.parseInt(trimmed, 10) }
          : /^-?\d+(?:\.\d+)?$/.test(trimmed) && cell.cell.type === 'float'
            ? { type: 'float', value: Number.parseFloat(trimmed) }
            : { type: 'text', value: newRawValue };

    try {
      if (this.api.previewCellUpdate) {
        const preview = await this.api.previewCellUpdate(
          conn.dialect,
          tableName,
          cell.columnName,
          parsedCell,
          pkFilters,
        );
        this.cellEditPreview.set(preview);
      } else {
        const q = conn.dialect === 'mysql' ? '`' : '"';
        const lit =
          parsedCell.type === 'null'
            ? 'NULL'
            : parsedCell.type === 'text'
              ? `'${parsedCell.value.replace(/'/g, "''")}'`
              : String(parsedCell.value);
        const where =
          pkFilters.length > 0
            ? pkFilters
                .map(
                  ([k, v]) =>
                    `${q}${k}${q} = ${v.type === 'text' ? `'${v.value.replace(/'/g, "''")}'` : formatSqlCell(v)}`,
                )
                .join(' AND ')
            : '1 = 0 /* Add primary key filter */';
        this.cellEditPreview.set({
          sql: `UPDATE ${q}${tableName}${q} SET ${q}${cell.columnName}${q} = ${lit} WHERE ${where};`,
          dialect: conn.dialect,
          tableName,
          columnName: cell.columnName,
          warnings:
            pkFilters.length === 0
              ? ['No primary key column found in result set; review WHERE clause before applying.']
              : [],
        });
      }
    } catch (err) {
      this.errorMessage.set(toErrorMessage(err));
    }
  }

  async commitCellEditPreview(): Promise<void> {
    const preview = this.cellEditPreview();
    if (!preview) {
      return;
    }
    this.cellEditPreview.set(null);
    await this.runQuery(preview.sql);
  }

  dismissCellEditPreview(): void {
    this.cellEditPreview.set(null);
  }

  async previewTable(tableName: string): Promise<void> {
    const query = `SELECT *\nFROM ${tableName}\nLIMIT 100;`;
    this.sqlText.set(query);
    await this.runQuery(query);
  }

  setResultFilter(filter: string): void {
    this.resultFilter.set(filter);
  }

  clearResultFilter(): void {
    this.resultFilter.set('');
  }

  toggleTableExpanded(tableName: string): void {
    this.expandedTables.update((prev) => {
      const next = new Set(prev);
      if (next.has(tableName)) {
        next.delete(tableName);
      } else {
        next.add(tableName);
      }
      return next;
    });
  }

  selectRowForInspection(rowIndex: number, columnIndex = 0): void {
    const result = this.queryResult();
    const rows = this.filteredRows();
    const row = rows[rowIndex];
    if (!result || !row || result.columns.length === 0) {
      this.selectedCell.set(null);
      return;
    }
    const safeColIdx = Math.min(Math.max(0, columnIndex), result.columns.length - 1);
    const colName = result.columns[safeColIdx];
    const cell = row[safeColIdx] ?? cellNull();
    this.selectedCell.set(buildCellDetail(rowIndex, safeColIdx, colName, cell));
  }

  clearSelectedCell(): void {
    this.selectedCell.set(null);
  }

  async exportCurrentResult(format: ExportFormat): Promise<void> {
    const result = this.queryResult();
    if (!result || result.columns.length === 0) {
      this.errorMessage.set('Run a SELECT query before exporting.');
      return;
    }
    const tableName = inferPrimaryTableName(this.lastExecutedSql() || this.sqlText());
    const dialect = this.selectedConnection()?.dialect ?? this.defaultDialect();
    try {
      const content = await this.api.exportResult(result, tableName, format, dialect);
      const meta = exportFormatMeta(format, tableName);
      this.exportPreview.set({
        format,
        label: meta.label,
        filename: meta.filename,
        content,
      });
      this.statusMessage.set(`Exported ${result.rows.length} rows as ${meta.label}.`);
    } catch (err) {
      this.errorMessage.set(toErrorMessage(err));
    }
  }

  clearExportPreview(): void {
    this.exportPreview.set(null);
  }
}

function exportFormatMeta(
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

function toErrorMessage(err: unknown): string {
  if (err instanceof Error) {
    return err.message;
  }
  return String(err);
}
