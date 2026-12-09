import {
  BrowserDatabaseBackendFake,
  ConnectionConfig,
  ConnectionTestResult,
  DatabaseBackendApi,
  DatabaseSchema,
  ExplainPlanResult,
  ExportFormat,
  InlineUpdatePreview,
  QueryResult,
  SqlCellValue,
  SqlDialect,
  SqlQueryOptions,
} from '@dev-commander/ide-workbench/tokens';
import { invokeCommand, isDesktopRuntime } from '../ipc';

export class TauriDatabaseBackend implements DatabaseBackendApi {
  readonly isBrowserFake = false;
  private cachedConnections: ConnectionConfig[] = [];

  private async resolveConnectionConfig(connectionId: string): Promise<ConnectionConfig> {
    let config = this.cachedConnections.find((c) => c.id === connectionId);
    if (!config) {
      await this.listConnections();
      config = this.cachedConnections.find((c) => c.id === connectionId);
    }
    if (!config) {
      throw new Error(`Database connection '${connectionId}' not found.`);
    }
    return config;
  }

  async listConnections(): Promise<readonly ConnectionConfig[]> {
    try {
      const loaded = await invokeCommand<ConnectionConfig[]>('sql_load_connections');
      this.cachedConnections = [...loaded];
      return loaded;
    } catch {
      return [];
    }
  }

  async saveConnection(connection: ConnectionConfig): Promise<readonly ConnectionConfig[]> {
    const existing = await this.listConnections();
    const next = [...existing.filter((c) => c.id !== connection.id), connection];
    await invokeCommand<void>('sql_save_connections', { connections: next });
    this.cachedConnections = next;
    return next;
  }

  async removeConnection(connectionId: string): Promise<readonly ConnectionConfig[]> {
    const existing = await this.listConnections();
    const next = existing.filter((c) => c.id !== connectionId);
    await invokeCommand<void>('sql_save_connections', { connections: next });
    this.cachedConnections = next;
    return next;
  }

  async testConnection(config: ConnectionConfig): Promise<ConnectionTestResult> {
    return invokeCommand<ConnectionTestResult>('sql_test_connection', { config });
  }

  async introspectSchema(connectionId: string): Promise<DatabaseSchema> {
    const config = await this.resolveConnectionConfig(connectionId);
    return invokeCommand<DatabaseSchema>('sql_introspect_schema', { config });
  }

  async executeQuery(
    connectionId: string,
    sql: string,
    limit?: number,
    offset?: number,
    options?: Partial<SqlQueryOptions>,
  ): Promise<QueryResult> {
    const config = await this.resolveConnectionConfig(connectionId);
    return invokeCommand<QueryResult>('sql_execute_query', {
      config,
      sql,
      limit: limit ?? null,
      offset: offset ?? null,
      queryId: options?.queryId ?? null,
      timeoutMs: options?.timeoutMs ?? config.queryTimeoutMs ?? null,
      readOnly: options?.readOnly ?? config.readOnly ?? false,
    });
  }

  async cancelQuery(queryId: string): Promise<boolean> {
    return invokeCommand<boolean>('sql_cancel_query', { queryId });
  }

  async explainQuery(
    connectionId: string,
    sql: string,
    queryId?: string,
  ): Promise<ExplainPlanResult> {
    const config = await this.resolveConnectionConfig(connectionId);
    return invokeCommand<ExplainPlanResult>('sql_explain_query', {
      config,
      sql,
      queryId: queryId ?? null,
    });
  }

  async previewCellUpdate(
    dialect: SqlDialect,
    tableName: string,
    columnName: string,
    newValue: SqlCellValue,
    pkFilters: readonly (readonly [string, SqlCellValue])[],
  ): Promise<InlineUpdatePreview> {
    return invokeCommand<InlineUpdatePreview>('sql_preview_cell_update', {
      dialect,
      tableName,
      columnName,
      newValue,
      pkFilters: pkFilters.map(([k, v]) => [k, v]),
    });
  }

  async formatSql(sql: string): Promise<string> {
    return invokeCommand<string>('sql_format', { sql });
  }

  async exportResult(
    result: QueryResult,
    tableName: string,
    format: ExportFormat,
    dialect?: SqlDialect,
  ): Promise<string> {
    return invokeCommand<string>('sql_export_result', {
      result,
      tableName,
      format,
      dialect: dialect ?? 'sqlite',
    });
  }

  async splitStatements(
    sql: string,
    dialect: SqlDialect = 'sqlite',
  ): Promise<
    readonly { readonly sql: string; readonly startOffset: number; readonly endOffset: number }[]
  > {
    return invokeCommand('sql_split_statements', { sql, dialect });
  }

  async exportResultForDialect(
    result: QueryResult,
    tableName: string,
    format: ExportFormat,
    dialect: SqlDialect,
  ): Promise<string> {
    return invokeCommand<string>('sql_export_result_dialect', {
      result,
      tableName,
      format,
      dialect,
    });
  }
}

/**
 * Direct Tauri IPC implementation of `AiBackendApi` backed by Rust `crates/dc-ai`
 * (real `reqwest` SSE streaming + real async MCP JSON-RPC 2.0 client runtime).
 * Never extends `BrowserAiBackendFake` and never falls back to mock replies on desktop.
 */

export function createDatabaseBackend(): DatabaseBackendApi {
  return isDesktopRuntime() ? new TauriDatabaseBackend() : new BrowserDatabaseBackendFake();
}
