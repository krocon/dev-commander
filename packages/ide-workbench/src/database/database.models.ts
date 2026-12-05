import { InjectionToken } from '@angular/core';

export type SqlDialect = 'sqlite' | 'postgres' | 'mysql';

export type SqlSslMode = 'disable' | 'prefer' | 'require' | 'verifyCa' | 'verifyFull';

/**
 * Persisted database connection metadata.
 * Plaintext passwords are never stored in this DTO; credentials are referenced by `credentialKey`.
 */
export interface ConnectionConfig {
  readonly id: string;
  readonly name: string;
  readonly dialect: SqlDialect;
  readonly pathOrHost: string;
  readonly port?: number | null;
  readonly database?: string | null;
  readonly username?: string | null;
  readonly credentialKey?: string | null;
  readonly sslMode?: SqlSslMode;
  readonly readOnly?: boolean;
  readonly queryTimeoutMs?: number | null;
}

export interface ConnectionTestResult {
  readonly ok: boolean;
  readonly dialect: SqlDialect;
  readonly serverVersion?: string | null;
  readonly elapsedMs: number;
  readonly message: string;
  readonly warnings?: readonly string[];
}

export interface ColumnSchema {
  readonly name: string;
  readonly dataType: string;
  readonly nullable: boolean;
  readonly isPrimaryKey: boolean;
  readonly isForeignKey: boolean;
  readonly defaultValue?: string | null;
}

export interface IndexSchema {
  readonly name: string;
  readonly unique: boolean;
  readonly columns: readonly string[];
}

export interface TableSchema {
  readonly name: string;
  readonly kind: 'table' | 'view';
  readonly columns: readonly ColumnSchema[];
  readonly indexes: readonly IndexSchema[];
}

export interface DatabaseSchema {
  readonly connectionId: string;
  readonly tables: readonly TableSchema[];
}

export type SqlCellValue =
  | { readonly type: 'null' }
  | { readonly type: 'integer'; readonly value: number }
  | { readonly type: 'float'; readonly value: number }
  | { readonly type: 'text'; readonly value: string }
  | { readonly type: 'blob'; readonly value: string };

export interface SqlQueryOptions {
  readonly limit?: number;
  readonly offset?: number;
  readonly queryId?: string;
  readonly timeoutMs?: number | null;
  readonly readOnly?: boolean;
}

export interface QueryResult {
  readonly columns: readonly string[];
  readonly rows: readonly (readonly SqlCellValue[])[];
  readonly totalRowsReturned: number;
  readonly truncated: boolean;
  readonly elapsedMs: number;
  readonly affectedRows: number;
}

export interface ExplainPlanResult {
  readonly dialect: SqlDialect;
  readonly planLines: readonly string[];
  readonly elapsedMs: number;
  readonly rawResult: QueryResult;
}

export interface InlineUpdatePreview {
  readonly sql: string;
  readonly dialect: SqlDialect;
  readonly tableName: string;
  readonly columnName: string;
  readonly warnings: readonly string[];
}

export interface SqlStatementSpan {
  readonly index: number;
  readonly sql: string;
  readonly startLine: number;
  readonly endLine: number;
  readonly startOffset?: number;
  readonly endOffset?: number;
}

export type SqlCompletionKind = 'keyword' | 'table' | 'view' | 'column' | 'function';

export interface SqlCompletionItem {
  readonly label: string;
  readonly kind: SqlCompletionKind;
  readonly detail?: string | null;
  readonly insertText?: string | null;
}

export type ExportFormat = 'csv' | 'json' | 'markdown' | 'sqlInsert';

export interface SelectedCellDetail {
  readonly rowIndex: number;
  readonly columnIndex: number;
  readonly columnName: string;
  readonly cell: SqlCellValue;
  readonly rawText: string;
  readonly formattedText: string;
  readonly isJson: boolean;
}

export interface ExportPreviewState {
  readonly format: ExportFormat;
  readonly label: string;
  readonly filename: string;
  readonly content: string;
}

export interface DatabaseBackendApi {
  readonly isBrowserFake?: boolean;
  listConnections(): Promise<readonly ConnectionConfig[]>;
  saveConnection(connection: ConnectionConfig): Promise<readonly ConnectionConfig[]>;
  removeConnection(connectionId: string): Promise<readonly ConnectionConfig[]>;
  testConnection(connection: ConnectionConfig): Promise<ConnectionTestResult>;
  introspectSchema(connectionId: string): Promise<DatabaseSchema>;
  executeQuery(
    connectionId: string,
    sql: string,
    limit?: number,
    offset?: number,
    options?: Partial<SqlQueryOptions>,
  ): Promise<QueryResult>;
  cancelQuery?(queryId: string): Promise<boolean>;
  explainQuery?(connectionId: string, sql: string, queryId?: string): Promise<ExplainPlanResult>;
  previewCellUpdate?(
    dialect: SqlDialect,
    tableName: string,
    columnName: string,
    newValue: SqlCellValue,
    pkFilters: readonly (readonly [string, SqlCellValue])[],
  ): Promise<InlineUpdatePreview>;
  formatSql(sql: string): Promise<string>;
  exportResult(
    result: QueryResult,
    tableName: string,
    format: ExportFormat,
    dialect?: SqlDialect,
  ): Promise<string>;
}

export const DATABASE_BACKEND_API = new InjectionToken<DatabaseBackendApi>(
  'DC_DATABASE_BACKEND_API',
);
