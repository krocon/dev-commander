import {
  ColumnSchema,
  ConnectionConfig,
  ConnectionTestResult,
  DatabaseBackendApi,
  DatabaseSchema,
  ExportFormat,
  QueryResult,
  SqlCellValue,
  TableSchema,
} from './database.models';
import {
  cellBlob,
  cellFloat,
  cellInt,
  cellNull,
  cellText,
  defaultDialectPort,
  exportQueryResultClient,
  formatSqlBasic,
  formatSqlCell,
  getSqlDialectLabel,
} from './database.helper';

interface FakeTableData {
  readonly schema: TableSchema;
  readonly rows: readonly (readonly SqlCellValue[])[];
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
