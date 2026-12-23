import { Injectable, computed, inject, signal } from '@angular/core';
import { DesktopRuntimeService } from '@dev-commander/ui-kit';
import { SettingsStoreService } from '../settings/settings-store.service';
import {
  buildCellDetail,
  cellNull,
  exportFormatMeta,
  formatSqlCell,
  inferPrimaryTableName,
  splitSqlStatementsBasic,
  toDatabaseErrorMessage,
} from './database.helper';
import { BrowserDatabaseBackendFake } from './database.in-memory';
import {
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

export {
  buildCellDetail,
  defaultDialectPort,
  exportQueryResultClient,
  formatConnectionOptionLabel,
  formatSqlBasic,
  formatSqlCell,
  getSqlDialectLabel,
  inferPrimaryTableName,
  resolveSqlStatementAtSelection,
  splitSqlStatementsBasic,
} from './database.helper';
export { BrowserDatabaseBackendFake } from './database.in-memory';

const DESKTOP_SQL_PLACEHOLDER = '-- Select a connection and write a SQL query';

const DEFAULT_SQL_CONSOLE = `-- Workspace Metrics (SQLite)
SELECT p.id, p.name, p.language, p.avg_build_ms, p.metadata_json
FROM projects p
ORDER BY p.avg_build_ms ASC
LIMIT 25;

SELECT *
FROM v_recent_builds
LIMIT 10;`;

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
      this.errorMessage.set(toDatabaseErrorMessage(err));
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
      this.errorMessage.set(toDatabaseErrorMessage(err));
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
      this.errorMessage.set(toDatabaseErrorMessage(err));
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
      this.errorMessage.set(toDatabaseErrorMessage(err));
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
      this.errorMessage.set(toDatabaseErrorMessage(err));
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
      this.errorMessage.set(toDatabaseErrorMessage(err));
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
      this.errorMessage.set(toDatabaseErrorMessage(err));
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
      this.errorMessage.set(toDatabaseErrorMessage(err));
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
      this.errorMessage.set(toDatabaseErrorMessage(err));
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
      this.errorMessage.set(toDatabaseErrorMessage(err));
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
      this.errorMessage.set(toDatabaseErrorMessage(err));
    }
  }

  clearExportPreview(): void {
    this.exportPreview.set(null);
  }
}
