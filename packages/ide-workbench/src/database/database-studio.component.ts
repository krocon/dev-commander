import {
  Component,
  ElementRef,
  OnInit,
  computed,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { DataGridComponent } from '@dev-commander/ui-kit';
import {
  ColumnDef,
  SelectionModel,
  TableFactory,
  TableModelIf,
  TableOptions,
  px100,
  px140,
  px160,
  px220,
} from '@guiexpert/table';
import {
  ConnectionConfig,
  ExportFormat,
  SqlDialect,
  SqlSslMode,
  SqlStatementSpan,
} from './database.models';
import {
  DatabaseService,
  defaultDialectPort,
  formatConnectionOptionLabel,
  formatSqlCell,
  getSqlDialectLabel,
  resolveSqlStatementAtSelection,
} from './database.service';

interface NewConnectionFormState {
  readonly name: string;
  readonly dialect: SqlDialect;
  readonly pathOrHost: string;
  readonly port: string;
  readonly database: string;
  readonly username: string;
  readonly credentialKey: string;
  readonly sslMode: SqlSslMode;
  readonly readOnly: boolean;
  readonly queryTimeoutMs: string;
}

const SSL_MODE_OPTIONS: readonly { readonly value: SqlSslMode; readonly label: string }[] = [
  { value: 'disable', label: 'Disable' },
  { value: 'prefer', label: 'Prefer TLS' },
  { value: 'require', label: 'Require TLS' },
  { value: 'verifyCa', label: 'Verify CA' },
  { value: 'verifyFull', label: 'Verify Full' },
];

const DIALECT_OPTIONS: readonly { readonly value: SqlDialect; readonly label: string }[] = [
  { value: 'sqlite', label: 'SQLite (Local / In-Memory)' },
  { value: 'postgres', label: 'PostgreSQL' },
  { value: 'mysql', label: 'MySQL / MariaDB' },
];

const EXPORT_ACTIONS: readonly { readonly format: ExportFormat; readonly label: string }[] = [
  { format: 'csv', label: 'CSV' },
  { format: 'json', label: 'JSON' },
  { format: 'markdown', label: 'Markdown' },
  { format: 'sqlInsert', label: 'SQL INSERT' },
];

function createEmptyConnectionForm(defaultDialect: SqlDialect = 'sqlite'): NewConnectionFormState {
  const defaultPort = defaultDialectPort(defaultDialect);
  return {
    name: '',
    dialect: defaultDialect,
    pathOrHost: defaultDialect === 'sqlite' ? ':memory:' : 'localhost',
    port: defaultPort ? String(defaultPort) : '',
    database: '',
    username: '',
    credentialKey: '',
    sslMode: 'prefer',
    readOnly: false,
    queryTimeoutMs: '30000',
  };
}

@Component({
  selector: 'dc-database-studio',
  imports: [DataGridComponent],
  host: {
    class: 'dc-database-studio-host',
  },
  template: `
    <section class="dc-db-panel" aria-label="SQL and Database Studio">
      <header class="dc-db-header">
        <div class="dc-db-title-group">
          <h2 class="dc-db-title">Database Studio</h2>
          @if (selectedConnection(); as conn) {
            <span class="dc-dialect-badge" [attr.data-dialect]="conn.dialect">
              {{ dialectLabel(conn.dialect) }}
            </span>
          }
        </div>

        <div class="dc-db-header-controls" role="toolbar" aria-label="Database connection actions">
          <label class="dc-sr-only" for="dc-db-connection-select">Active data source</label>
          <select
            id="dc-db-connection-select"
            name="connectionId"
            class="dc-select"
            [value]="selectedConnection()?.id ?? ''"
            [disabled]="db.connections().length === 0"
            (change)="onConnectionChange($event)"
          >
            @for (conn of db.connections(); track conn.id) {
              <option [value]="conn.id">{{ connectionOptionLabel(conn) }}</option>
            }
          </select>

          <button
            type="button"
            class="dc-btn-primary"
            [attr.aria-expanded]="addFormOpen()"
            aria-controls="dc-db-new-source-form"
            (click)="toggleNewConnectionForm()"
          >
            + New Data Source
          </button>

          <button
            type="button"
            class="dc-btn"
            [disabled]="db.loading() || !selectedConnection()"
            (click)="testSelectedConnection()"
          >
            Test Connection
          </button>

          <button
            type="button"
            class="dc-btn"
            [disabled]="db.loading() || !selectedConnection()"
            (click)="refreshSchema()"
          >
            Refresh
          </button>
        </div>
      </header>

      @if (db.errorMessage(); as err) {
        <div class="dc-error-banner" role="alert">{{ err }}</div>
      }

      @if (db.securityWarnings().length > 0) {
        <div class="dc-error-banner" role="status">
          @for (warn of db.securityWarnings(); track warn) {
            <div>Security warning: {{ warn }}</div>
          }
        </div>
      }

      @if (addFormOpen()) {
        <form
          id="dc-db-new-source-form"
          class="dc-new-source-form"
          aria-labelledby="dc-new-source-heading"
          (submit)="submitNewConnection($event)"
        >
          <div class="dc-form-header">
            <h3 id="dc-new-source-heading" class="dc-form-title">New Data Source</h3>
            <span class="dc-form-hint">
              Passwords are never stored in JSON; use an OS Keychain reference key.
            </span>
          </div>

          <div class="dc-form-grid">
            <div class="dc-field">
              <label for="dc-conn-name">Name</label>
              <input
                id="dc-conn-name"
                name="name"
                type="text"
                class="dc-input"
                required
                placeholder="e.g. Local App SQLite"
                [value]="newForm().name"
                (input)="updateFormField('name', $event)"
              />
            </div>

            <div class="dc-field">
              <label for="dc-conn-dialect">Dialect</label>
              <select
                id="dc-conn-dialect"
                name="dialect"
                class="dc-select"
                [value]="newForm().dialect"
                (change)="updateFormDialect($event)"
              >
                @for (opt of dialectOptions; track opt.value) {
                  <option [value]="opt.value">{{ opt.label }}</option>
                }
              </select>
            </div>

            <div class="dc-field">
              <label for="dc-conn-target">
                {{ newForm().dialect === 'sqlite' ? 'File Path or :memory:' : 'Host' }}
              </label>
              <input
                id="dc-conn-target"
                name="pathOrHost"
                type="text"
                class="dc-input"
                required
                autocorrect="off"
                autocapitalize="none"
                spellcheck="false"
                [value]="newForm().pathOrHost"
                (input)="updateFormField('pathOrHost', $event)"
              />
            </div>

            @if (newForm().dialect !== 'sqlite') {
              <div class="dc-field">
                <label for="dc-conn-port">Port</label>
                <input
                  id="dc-conn-port"
                  name="port"
                  type="text"
                  inputmode="numeric"
                  class="dc-input"
                  [value]="newForm().port"
                  (input)="updateFormField('port', $event)"
                />
              </div>

              <div class="dc-field">
                <label for="dc-conn-database">Database</label>
                <input
                  id="dc-conn-database"
                  name="database"
                  type="text"
                  class="dc-input"
                  autocorrect="off"
                  autocapitalize="none"
                  spellcheck="false"
                  [value]="newForm().database"
                  (input)="updateFormField('database', $event)"
                />
              </div>

              <div class="dc-field">
                <label for="dc-conn-username">Username</label>
                <input
                  id="dc-conn-username"
                  name="username"
                  type="text"
                  class="dc-input"
                  autocomplete="username"
                  autocorrect="off"
                  autocapitalize="none"
                  spellcheck="false"
                  [value]="newForm().username"
                  (input)="updateFormField('username', $event)"
                />
              </div>

              <div class="dc-field">
                <label for="dc-conn-credkey">Keychain / Env Credential Key</label>
                <input
                  id="dc-conn-credkey"
                  name="credentialKey"
                  type="text"
                  class="dc-input"
                  placeholder="env:MY_DB_PASSWORD or keychain:my-db"
                  autocorrect="off"
                  autocapitalize="none"
                  spellcheck="false"
                  [value]="newForm().credentialKey"
                  (input)="updateFormField('credentialKey', $event)"
                />
              </div>

              <div class="dc-field">
                <label for="dc-conn-ssl">TLS / SSL Mode</label>
                <select
                  id="dc-conn-ssl"
                  name="sslMode"
                  class="dc-select"
                  [value]="newForm().sslMode"
                  (change)="updateFormSslMode($event)"
                >
                  @for (opt of sslModeOptions; track opt.value) {
                    <option [value]="opt.value">{{ opt.label }}</option>
                  }
                </select>
              </div>
            }

            <div class="dc-field">
              <label for="dc-conn-timeout">Query Timeout (ms)</label>
              <input
                id="dc-conn-timeout"
                name="queryTimeoutMs"
                type="text"
                inputmode="numeric"
                class="dc-input"
                placeholder="30000"
                [value]="newForm().queryTimeoutMs"
                (input)="updateFormField('queryTimeoutMs', $event)"
              />
            </div>

            <div class="dc-field">
              <label for="dc-conn-readonly">
                <input
                  id="dc-conn-readonly"
                  name="readOnly"
                  type="checkbox"
                  [checked]="newForm().readOnly"
                  (change)="updateFormReadOnly($event)"
                />
                Read-Only Connection
              </label>
            </div>
          </div>

          <div class="dc-form-actions">
            <button type="button" class="dc-btn" (click)="testDraftConnection()">Test Draft</button>
            <button type="submit" class="dc-btn-primary">Save Data Source</button>
            <button type="button" class="dc-btn-subtle" (click)="cancelNewConnectionForm()">
              Cancel
            </button>
          </div>
        </form>
      }

      <div class="dc-db-workspace" [style.--dc-db-schema-w.px]="schemaPaneWidth()">
        <aside class="dc-schema-explorer" aria-label="Database Schema Explorer">
          <div class="dc-pane-subheader">
            <h3 class="dc-pane-title">Schema Explorer</h3>
            <span class="dc-pane-count">
              {{ db.tables().length }} tables / {{ db.views().length }} views
            </span>
          </div>

          <div class="dc-schema-tree" role="tree" aria-label="Tables and Views">
            @if (db.tables().length > 0) {
              <div class="dc-schema-group-label">Tables</div>
              @for (table of db.tables(); track table.name) {
                <div class="dc-schema-node" role="treeitem" [attr.aria-selected]="false">
                  <div class="dc-schema-node-row">
                    <button
                      type="button"
                      class="dc-tree-toggle"
                      [attr.aria-expanded]="isTableExpanded(table.name)"
                      (click)="db.toggleTableExpanded(table.name)"
                    >
                      <span class="dc-chevron" aria-hidden="true">
                        {{ isTableExpanded(table.name) ? 'v' : '>' }}
                      </span>
                      <span class="dc-node-kind">TBL</span>
                      <span class="dc-node-name">{{ table.name }}</span>
                      <span class="dc-node-meta">({{ table.columns.length }})</span>
                    </button>
                    <button
                      type="button"
                      class="dc-btn-mini"
                      [attr.aria-label]="'Preview table ' + table.name"
                      (click)="previewTable(table.name)"
                    >
                      Preview
                    </button>
                  </div>

                  @if (isTableExpanded(table.name)) {
                    <ul class="dc-column-list" role="group">
                      @for (col of table.columns; track col.name) {
                        <li class="dc-column-item">
                          <span class="dc-col-name">{{ col.name }}</span>
                          <span class="dc-col-type">{{ col.dataType }}</span>
                          @if (col.isPrimaryKey) {
                            <span class="dc-badge-pk">PK</span>
                          }
                          @if (col.isForeignKey) {
                            <span class="dc-badge-fk">FK</span>
                          }
                          @if (!col.nullable && !col.isPrimaryKey) {
                            <span class="dc-badge-nn">NN</span>
                          }
                        </li>
                      }
                      @for (idx of table.indexes; track idx.name) {
                        <li class="dc-index-item">
                          <span class="dc-index-tag">{{ idx.unique ? 'UQ' : 'IDX' }}</span>
                          <span class="dc-index-name">{{ idx.name }}</span>
                          <span class="dc-index-cols">({{ idx.columns.join(', ') }})</span>
                        </li>
                      }
                    </ul>
                  }
                </div>
              }
            }

            @if (db.views().length > 0) {
              <div class="dc-schema-group-label">Views</div>
              @for (view of db.views(); track view.name) {
                <div class="dc-schema-node" role="treeitem" [attr.aria-selected]="false">
                  <div class="dc-schema-node-row">
                    <button
                      type="button"
                      class="dc-tree-toggle"
                      [attr.aria-expanded]="isTableExpanded(view.name)"
                      (click)="db.toggleTableExpanded(view.name)"
                    >
                      <span class="dc-chevron" aria-hidden="true">
                        {{ isTableExpanded(view.name) ? 'v' : '>' }}
                      </span>
                      <span class="dc-node-kind dc-kind-view">VW</span>
                      <span class="dc-node-name">{{ view.name }}</span>
                      <span class="dc-node-meta">({{ view.columns.length }})</span>
                    </button>
                    <button
                      type="button"
                      class="dc-btn-mini"
                      [attr.aria-label]="'Preview view ' + view.name"
                      (click)="previewTable(view.name)"
                    >
                      Preview
                    </button>
                  </div>

                  @if (isTableExpanded(view.name)) {
                    <ul class="dc-column-list" role="group">
                      @for (col of view.columns; track col.name) {
                        <li class="dc-column-item">
                          <span class="dc-col-name">{{ col.name }}</span>
                          <span class="dc-col-type">{{ col.dataType }}</span>
                        </li>
                      }
                    </ul>
                  }
                </div>
              }
            }

            @if (db.tables().length === 0 && db.views().length === 0) {
              <div class="dc-empty-state">No tables or views in active schema.</div>
            }
          </div>
        </aside>

        <div
          class="dc-db-sash"
          role="separator"
          tabindex="0"
          aria-label="Resize database schema explorer"
          aria-orientation="vertical"
          [attr.aria-valuenow]="schemaPaneWidth()"
          aria-valuemin="160"
          aria-valuemax="520"
          (pointerdown)="startSchemaResize($event)"
          (dblclick)="schemaPaneWidth.set(240)"
          (keydown)="onSchemaSashKeydown($event)"
        ></div>

        <div class="dc-console-and-results">
          <div class="dc-sql-console">
            <div class="dc-console-toolbar" role="toolbar" aria-label="SQL console controls">
              <div class="dc-console-meta">
                <label for="dc-sql-editor" class="dc-pane-title">SQL Console</label>
                @if (selectedConnection(); as conn) {
                  <span class="dc-dialect-pill">{{ dialectLabel(conn.dialect) }}</span>
                }
                <span class="dc-shortcut-hint">Cmd+Enter to run</span>
              </div>

              <div class="dc-console-actions">
                <button
                  type="button"
                  class="dc-btn-primary"
                  [disabled]="db.executing() || !selectedConnection()"
                  (click)="runSelectedOrCurrent()"
                >
                  {{ db.executing() ? 'Running...' : 'Run (Cmd+Enter)' }}
                </button>
                @if (db.executing()) {
                  <button
                    type="button"
                    class="dc-btn"
                    aria-label="Cancel active SQL query"
                    (click)="db.cancelActiveQuery()"
                  >
                    Cancel
                  </button>
                }
                <button
                  type="button"
                  class="dc-btn"
                  [disabled]="db.executing() || !selectedConnection()"
                  (click)="explainPrimaryStatement()"
                >
                  Explain
                </button>
                <button type="button" class="dc-btn" (click)="formatSql()">Format SQL</button>
              </div>
            </div>

            @if (db.statements().length > 0) {
              <div class="dc-statement-strip" aria-label="Detected SQL statements">
                @for (stmt of db.statements(); track stmt.index) {
                  <button
                    type="button"
                    class="dc-stmt-play-btn"
                    [attr.aria-label]="'Run statement at line ' + stmt.startLine"
                    (click)="runStatement(stmt)"
                  >
                    Run L{{ stmt.startLine }}
                  </button>
                }
              </div>
            }

            <textarea
              #sqlEditor
              id="dc-sql-editor"
              name="sqlQuery"
              class="dc-sql-textarea"
              rows="6"
              autocorrect="off"
              autocapitalize="none"
              spellcheck="false"
              placeholder="Write SQL query here and press Cmd+Enter..."
              [value]="db.sqlText()"
              (input)="onSqlInput($event)"
              (select)="syncSqlSelection($event)"
              (keyup)="syncSqlSelection($event)"
              (mouseup)="syncSqlSelection($event)"
              (keydown)="onSqlKeydown($event)"
            ></textarea>
          </div>

          <div class="dc-results-section">
            <div class="dc-results-toolbar">
              <div class="dc-results-meta">
                <h3 class="dc-pane-title">Result Grid</h3>
                @if (db.queryResult(); as res) {
                  <span class="dc-result-stats">
                    @if (res.columns.length > 0) {
                      {{ filteredRowCount() }} / {{ res.totalRowsReturned }} rows
                      @if (res.truncated) {
                        (truncated)
                      }
                    } @else {
                      {{ res.affectedRows }} affected rows
                    }
                    - {{ res.elapsedMs }} ms
                  </span>
                }
              </div>

              <div class="dc-results-controls">
                <search class="dc-result-search">
                  <label class="dc-sr-only" for="dc-result-filter">Filter result rows</label>
                  <input
                    id="dc-result-filter"
                    name="resultFilter"
                    type="search"
                    class="dc-filter-input"
                    placeholder="Quick filter rows..."
                    [value]="db.resultFilter()"
                    (input)="onResultFilterInput($event)"
                    (keydown.escape)="db.clearResultFilter()"
                  />
                </search>

                <div class="dc-export-group" role="group" aria-label="Export result set">
                  @for (exp of exportActions; track exp.format) {
                    <button
                      type="button"
                      class="dc-btn-subtle"
                      [disabled]="!canExport()"
                      (click)="exportResult(exp.format)"
                    >
                      {{ exp.label }}
                    </button>
                  }
                </div>
              </div>
            </div>

            <div class="dc-grid-wrapper">
              @if (hasTabularResult()) {
                <dc-data-grid
                  [tableModel]="resultTableModel()"
                  [tableOptions]="resultTableOptions"
                  ariaLabel="SQL query results"
                />
              } @else {
                <div class="dc-empty-state">
                  @if (db.queryResult(); as res) {
                    Statement completed ({{ res.affectedRows }} rows affected, {{ res.elapsedMs }}
                    ms).
                  } @else {
                    Execute a query in the SQL Console or click Preview on any table.
                  }
                </div>
              }
            </div>

            @if (db.selectedCell(); as cell) {
              <aside class="dc-cell-inspector" aria-label="Cell Detail Inspector">
                <div class="dc-inspector-header">
                  <div class="dc-inspector-meta">
                    <strong class="dc-inspector-title">
                      Row {{ cell.rowIndex + 1 }} / {{ cell.columnName }}
                    </strong>
                    <span class="dc-cell-type-badge" [attr.data-null]="cell.cell.type === 'null'">
                      {{
                        cell.cell.type === 'null' ? 'NULL' : cell.isJson ? 'JSON' : cell.cell.type
                      }}
                    </span>
                  </div>

                  <div class="dc-inspector-columns" role="group" aria-label="Inspect row column">
                    @for (col of currentColumns(); track col; let idx = $index) {
                      <button
                        type="button"
                        class="dc-col-chip"
                        [class.active]="idx === cell.columnIndex"
                        (click)="inspectRowColumn(cell.rowIndex, idx)"
                      >
                        {{ col }}
                      </button>
                    }
                    <button
                      type="button"
                      class="dc-btn-subtle"
                      aria-label="Close cell detail inspector"
                      (click)="db.clearSelectedCell()"
                    >
                      Close
                    </button>
                  </div>
                </div>

                @if (cell.cell.type === 'null') {
                  <div class="dc-null-callout">NULL (no value stored in this cell)</div>
                } @else {
                  <pre class="dc-inspector-value">{{ cell.formattedText }}</pre>
                }

                <form class="dc-form-actions" (submit)="requestCellUpdatePreview($event)">
                  <label class="dc-sr-only" for="dc-cell-edit-input">Edit cell value</label>
                  <input
                    id="dc-cell-edit-input"
                    type="text"
                    class="dc-input"
                    placeholder="New value (or NULL) for SQL UPDATE preview..."
                    [value]="cellEditDraft()"
                    (input)="onCellEditDraftInput($event)"
                  />
                  <button type="submit" class="dc-btn">Preview UPDATE</button>
                </form>

                @if (db.cellEditPreview(); as upd) {
                  <div class="dc-export-drawer" aria-label="Inline UPDATE Preview">
                    <div class="dc-inspector-header">
                      <strong class="dc-inspector-title">SQL UPDATE Preview</strong>
                      <div class="dc-export-drawer-actions">
                        <button
                          type="button"
                          class="dc-btn-primary"
                          [disabled]="upd.warnings.length > 0"
                          (click)="db.commitCellEditPreview()"
                        >
                          Execute UPDATE
                        </button>
                        <button
                          type="button"
                          class="dc-btn-subtle"
                          (click)="db.dismissCellEditPreview()"
                        >
                          Cancel
                        </button>
                      </div>
                    </div>
                    @for (w of upd.warnings; track w) {
                      <div class="dc-error-banner" role="alert">{{ w }}</div>
                    }
                    <pre class="dc-inspector-value">{{ upd.sql }}</pre>
                  </div>
                }
              </aside>
            }

            @if (db.explainPlan(); as plan) {
              <aside class="dc-export-drawer" aria-label="SQL Explain Query Plan">
                <div class="dc-inspector-header">
                  <strong class="dc-inspector-title">
                    EXPLAIN Plan ({{ dialectLabel(plan.dialect) }} - {{ plan.elapsedMs }} ms)
                  </strong>
                  <button
                    type="button"
                    class="dc-btn-subtle"
                    aria-label="Close explain plan"
                    (click)="db.dismissExplainPlan()"
                  >
                    Close
                  </button>
                </div>
                <pre class="dc-inspector-value">{{
                  plan.planLines.join(
                    '
'
                  ) || 'Empty plan.'
                }}</pre>
              </aside>
            }

            @if (db.exportPreview(); as preview) {
              <aside class="dc-export-drawer" aria-label="Exported Query Result">
                <div class="dc-inspector-header">
                  <strong class="dc-inspector-title">
                    Export {{ preview.label }} ({{ preview.filename }})
                  </strong>
                  <div class="dc-export-drawer-actions">
                    <button
                      type="button"
                      class="dc-btn-subtle"
                      (click)="copyExportContent(preview.content)"
                    >
                      {{ copiedFeedback() ? 'Copied' : 'Copy' }}
                    </button>
                    <button
                      type="button"
                      class="dc-btn-subtle"
                      aria-label="Close export preview"
                      (click)="db.clearExportPreview()"
                    >
                      Close
                    </button>
                  </div>
                </div>
                <pre class="dc-inspector-value">{{ preview.content }}</pre>
              </aside>
            }
          </div>
        </div>
      </div>

      @if (db.statusMessage(); as status) {
        <footer class="dc-db-status" aria-live="polite">{{ status }}</footer>
      }
    </section>
  `,
  styles: `
    :host {
      display: block;
      width: 100%;
      height: 100%;
      min-width: 0;
      min-height: 0;
    }

    .dc-sr-only {
      position: absolute;
      clip-path: inset(50%);
      overflow: hidden;
      width: 1px;
      height: 1px;
      margin: -1px;
      padding: 0;
      border: 0;
      white-space: nowrap;
    }

    .dc-db-panel {
      display: flex;
      flex-direction: column;
      height: 100%;
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui);
      overflow: hidden;
      container-type: inline-size;
    }

    .dc-db-header {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 6px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-db-title-group {
      display: flex;
      align-items: center;
      gap: 8px;
    }

    .dc-db-title {
      margin: 0;
      font-size: 13px;
      font-weight: 600;
      white-space: nowrap;
    }

    .dc-dialect-badge,
    .dc-dialect-pill {
      display: inline-flex;
      align-items: center;
      padding: 1px 7px;
      border-radius: var(--dc-radius-sm);
      font-size: 11px;
      font-weight: 600;
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--syn-type);
    }

    .dc-db-header-controls {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 6px;
    }

    .dc-select,
    .dc-input,
    .dc-filter-input {
      min-height: 26px;
      padding: 3px 8px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: 12px;
    }

    .dc-btn,
    .dc-btn-primary,
    .dc-btn-subtle,
    .dc-btn-mini,
    .dc-stmt-play-btn,
    .dc-col-chip {
      min-height: 26px;
      padding: 3px 9px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: 12px;
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-btn:hover:not(:disabled),
    .dc-btn-subtle:hover:not(:disabled),
    .dc-btn-mini:hover:not(:disabled),
    .dc-stmt-play-btn:hover:not(:disabled),
    .dc-col-chip:hover:not(:disabled) {
      background: var(--dc-bg-hover);
    }

    .dc-btn-primary {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-weight: 500;
    }

    .dc-btn-subtle {
      background: transparent;
      border-color: var(--dc-border-subtle);
      color: var(--dc-text-muted);
    }

    .dc-btn-mini {
      min-height: 22px;
      padding: 1px 6px;
      font-size: 11px;
    }

    .dc-btn:disabled,
    .dc-btn-primary:disabled,
    .dc-btn-subtle:disabled {
      opacity: 0.5;
      cursor: not-allowed;
    }

    :is(button, input, select, textarea):focus-visible {
      outline: 2px solid var(--dc-accent);
      outline-offset: 2px;
    }

    .dc-error-banner {
      padding: 6px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-danger);
      color: var(--dc-danger);
      font-size: 12px;
      flex-shrink: 0;
    }

    .dc-new-source-form {
      padding: 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border);
      display: flex;
      flex-direction: column;
      gap: 8px;
      flex-shrink: 0;
    }

    .dc-form-header {
      display: flex;
      flex-wrap: wrap;
      align-items: baseline;
      justify-content: space-between;
      gap: 6px;
    }

    .dc-form-title {
      margin: 0;
      font-size: 12px;
      font-weight: 600;
    }

    .dc-form-hint {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-form-grid {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
      gap: 8px;
    }

    .dc-field {
      display: flex;
      flex-direction: column;
      gap: 3px;
    }

    .dc-field label {
      font-size: 11px;
      font-weight: 500;
      color: var(--dc-text-muted);
    }

    .dc-form-actions {
      display: flex;
      align-items: center;
      gap: 6px;
    }

    .dc-db-workspace {
      display: grid;
      grid-template-columns: var(--dc-db-schema-w, 240px) 6px minmax(0, 1fr);
      grid-template-rows: minmax(0, 1fr);
      flex: 1 1 auto;
      min-height: 0;
      overflow: hidden;
    }

    @container (max-width: 560px) {
      .dc-db-workspace {
        grid-template-columns: minmax(0, 1fr);
        grid-template-rows: minmax(110px, 34%) minmax(0, 1fr);
      }

      .dc-db-sash {
        display: none;
      }

      .dc-schema-explorer {
        border-bottom: 1px solid var(--dc-border);
      }

      .dc-console-meta,
      .dc-console-actions {
        flex-wrap: wrap;
        gap: 4px;
      }

      .dc-filter-input {
        width: 100%;
        min-width: 0;
        flex: 1 1 120px;
      }

      .dc-select {
        max-width: 100%;
        min-width: 0;
      }
    }

    .dc-db-sash {
      position: relative;
      cursor: col-resize;
      touch-action: none;
      user-select: none;
      background: var(--dc-bg-surface-alt);
    }

    .dc-db-sash::after {
      content: '';
      position: absolute;
      top: 0;
      bottom: 0;
      left: 2px;
      right: 2px;
      background: var(--dc-border-subtle);
      transition: background 120ms ease;
    }

    .dc-db-sash:hover::after,
    .dc-db-sash:focus-visible::after,
    .dc-db-sash.dragging::after {
      background: var(--dc-accent);
    }

    .dc-schema-explorer {
      display: flex;
      flex-direction: column;
      background: var(--dc-bg-surface-alt);
      min-height: 0;
      min-width: 0;
      overflow: hidden;
    }

    .dc-pane-subheader {
      display: flex;
      align-items: center;
      justify-content: space-between;
      padding: 6px 10px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-header);
      flex-shrink: 0;
    }

    .dc-pane-title {
      margin: 0;
      font-size: 12px;
      font-weight: 600;
    }

    .dc-pane-count {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-schema-tree {
      flex: 1 1 auto;
      overflow: auto;
      padding: 6px;
    }

    .dc-schema-group-label {
      padding: 4px 4px 2px;
      font-size: 11px;
      font-weight: 600;
      text-transform: uppercase;
      letter-spacing: 0.04em;
      color: var(--dc-text-muted);
    }

    .dc-schema-node {
      margin-block-end: 2px;
    }

    .dc-schema-node-row {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 4px;
    }

    .dc-tree-toggle {
      display: flex;
      align-items: center;
      gap: 5px;
      flex: 1 1 auto;
      min-width: 0;
      padding: 4px 6px;
      border: 0;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: 12px;
      text-align: left;
      cursor: pointer;
    }

    .dc-tree-toggle:hover {
      background: var(--dc-bg-hover);
    }

    .dc-chevron {
      font-family: var(--dc-font-mono);
      font-size: 10px;
      color: var(--dc-text-muted);
      width: 10px;
      flex-shrink: 0;
    }

    .dc-node-kind {
      font-family: var(--dc-font-mono);
      font-size: 10px;
      font-weight: 600;
      color: var(--syn-keyword);
      flex-shrink: 0;
    }

    .dc-kind-view {
      color: var(--syn-type);
    }

    .dc-node-name {
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
      font-weight: 500;
    }

    .dc-node-meta {
      font-size: 11px;
      color: var(--dc-text-muted);
      flex-shrink: 0;
    }

    .dc-column-list {
      list-style: none;
      margin: 2px 0 4px 16px;
      padding: 0;
      border-left: 1px solid var(--dc-border-subtle);
    }

    .dc-column-item,
    .dc-index-item {
      display: flex;
      align-items: center;
      gap: 5px;
      padding: 2px 6px;
      font-size: 11px;
      font-family: var(--dc-font-mono);
    }

    .dc-col-name {
      color: var(--dc-text);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-col-type {
      color: var(--dc-text-muted);
      margin-inline-start: auto;
      font-size: 10px;
    }

    .dc-badge-pk,
    .dc-badge-fk,
    .dc-badge-nn,
    .dc-index-tag {
      padding: 0 4px;
      border-radius: 3px;
      font-size: 9px;
      font-weight: 600;
      border: 1px solid var(--dc-border);
      flex-shrink: 0;
    }

    .dc-badge-pk {
      color: var(--dc-warning);
      border-color: var(--dc-warning);
    }

    .dc-badge-fk {
      color: var(--dc-accent);
      border-color: var(--dc-accent);
    }

    .dc-badge-nn {
      color: var(--dc-text-muted);
    }

    .dc-index-item {
      color: var(--dc-text-muted);
    }

    .dc-index-name,
    .dc-index-cols {
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-console-and-results {
      display: flex;
      flex-direction: column;
      min-width: 0;
      min-height: 0;
      overflow: hidden;
    }

    .dc-sql-console {
      display: flex;
      flex-direction: column;
      border-bottom: 1px solid var(--dc-border);
      background: var(--ed-bg);
      flex-shrink: 0;
    }

    .dc-console-toolbar {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 5px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-console-meta,
    .dc-console-actions {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 6px;
      min-width: 0;
    }

    .dc-shortcut-hint {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-statement-strip {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 4px;
      padding: 4px 10px;
      background: var(--ed-gutter-bg);
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-stmt-play-btn {
      min-height: 22px;
      padding: 1px 7px;
      font-size: 11px;
      font-family: var(--dc-font-mono);
      color: var(--dc-success);
      border-color: var(--dc-border-subtle);
    }

    .dc-sql-textarea {
      width: 100%;
      box-sizing: border-box;
      border: 0;
      padding: 8px 10px;
      resize: vertical;
      min-height: 92px;
      max-height: 240px;
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-mono);
      font-size: var(--dc-font-size-code);
      line-height: 1.5;
    }

    .dc-results-section {
      display: flex;
      flex-direction: column;
      flex: 1 1 auto;
      min-height: 0;
      overflow: hidden;
    }

    .dc-results-toolbar {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 5px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-results-meta,
    .dc-results-controls,
    .dc-export-group {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 6px;
    }

    .dc-result-stats {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-filter-input {
      width: min(180px, 100%);
      min-width: 0;
    }

    .dc-grid-wrapper {
      flex: 1 1 auto;
      min-height: 120px;
      overflow: hidden;
      background: var(--dc-bg-surface);
    }

    .dc-empty-state {
      padding: 18px 14px;
      color: var(--dc-text-muted);
      font-size: 12px;
    }

    .dc-cell-inspector,
    .dc-export-drawer {
      border-top: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      display: flex;
      flex-direction: column;
      max-height: 190px;
      flex-shrink: 0;
    }

    .dc-inspector-header {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      padding: 5px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-inspector-meta,
    .dc-inspector-columns,
    .dc-export-drawer-actions {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 5px;
    }

    .dc-inspector-title {
      font-size: 12px;
      font-weight: 600;
    }

    .dc-cell-type-badge {
      padding: 1px 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      font-family: var(--dc-font-mono);
      font-size: 10px;
      color: var(--syn-type);
    }

    .dc-cell-type-badge[data-null='true'] {
      border-color: var(--dc-warning);
      color: var(--dc-warning);
      font-weight: 600;
    }

    .dc-col-chip {
      min-height: 22px;
      padding: 1px 6px;
      font-size: 11px;
      font-family: var(--dc-font-mono);
    }

    .dc-col-chip.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      color: var(--dc-text);
      font-weight: 600;
    }

    .dc-null-callout {
      padding: 10px;
      font-family: var(--dc-font-mono);
      font-style: italic;
      font-size: 12px;
      color: var(--dc-warning);
      background: var(--ed-bg);
    }

    .dc-inspector-value {
      margin: 0;
      padding: 8px 10px;
      overflow: auto;
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      line-height: 1.45;
      white-space: pre-wrap;
      word-break: break-word;
    }

    .dc-db-status {
      padding: 3px 10px;
      font-size: 11px;
      color: var(--dc-text-muted);
      background: var(--dc-bg-surface-alt);
      border-top: 1px solid var(--dc-border-subtle);
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
      flex-shrink: 0;
    }
  `,
})
export class DatabaseStudioComponent implements OnInit {
  readonly db = inject(DatabaseService);
  private readonly sqlEditorRef = viewChild<ElementRef<HTMLTextAreaElement>>('sqlEditor');
  private lastSelectionStart = 0;
  private lastSelectionEnd = 0;

  readonly autoInitialize = input<boolean>(true);
  readonly queryExecuted = output<string>();

  readonly dialectOptions = DIALECT_OPTIONS;
  readonly exportActions = EXPORT_ACTIONS;

  readonly addFormOpen = signal<boolean>(false);
  readonly schemaPaneWidth = signal<number>(240);

  startSchemaResize(event: PointerEvent): void {
    event.preventDefault();
    const sash = event.currentTarget as HTMLElement | null;
    sash?.classList.add('dragging');
    const startX = event.clientX;
    const startW = this.schemaPaneWidth();
    const prevUserSelect = document.body.style.userSelect;
    document.body.style.userSelect = 'none';

    const onMove = (moveEvent: PointerEvent) => {
      const next = Math.min(520, Math.max(160, Math.round(startW + (moveEvent.clientX - startX))));
      this.schemaPaneWidth.set(next);
    };
    const onUp = () => {
      sash?.classList.remove('dragging');
      document.body.style.userSelect = prevUserSelect;
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
      window.removeEventListener('pointercancel', onUp);
    };
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
    window.addEventListener('pointercancel', onUp);
  }

  onSchemaSashKeydown(event: KeyboardEvent): void {
    if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') {
      return;
    }
    event.preventDefault();
    const step = (event.shiftKey ? 40 : 16) * (event.key === 'ArrowRight' ? 1 : -1);
    this.schemaPaneWidth.set(Math.min(520, Math.max(160, this.schemaPaneWidth() + step)));
  }
  readonly sslModeOptions = SSL_MODE_OPTIONS;
  readonly newForm = signal<NewConnectionFormState>(createEmptyConnectionForm());
  readonly copiedFeedback = signal<boolean>(false);
  readonly cellEditDraft = signal<string>('');

  readonly selectedConnection = this.db.selectedConnection;

  readonly currentColumns = computed<readonly string[]>(() => this.db.queryResult()?.columns ?? []);

  readonly filteredRowCount = computed<number>(() => this.db.filteredRows().length);

  readonly hasTabularResult = computed<boolean>(() => {
    const res = this.db.queryResult();
    return Boolean(res && res.columns.length > 0);
  });

  readonly canExport = computed<boolean>(() => {
    const res = this.db.queryResult();
    return Boolean(res && res.columns.length > 0 && res.rows.length > 0);
  });

  readonly resultTableOptions: Partial<TableOptions> = this.createResultSelectionOptions();

  readonly resultTableModel = computed<TableModelIf>(() => {
    const res = this.db.queryResult();
    const columns = res?.columns ?? [];
    const filtered = this.db.filteredRows();

    const rows = filtered.map((row) => {
      const record: Record<string, string> = {};
      columns.forEach((col, idx) => {
        const cell = row[idx];
        record[col] = !cell || cell.type === 'null' ? 'NULL' : formatSqlCell(cell);
      });
      return record;
    });

    const columnDefs = columns.map((col) => {
      const lower = col.toLowerCase();
      const width =
        lower === 'id' || lower.endsWith('_id')
          ? px100
          : lower.includes('json') || lower.includes('notes') || lower.includes('url')
            ? px220
            : lower.includes('name') || lower.includes('branch')
              ? px160
              : px140;
      return ColumnDef.create({
        property: col,
        headerLabel: col,
        width,
      });
    });

    return TableFactory.createTableModel({
      rows,
      columnDefs,
    });
  });

  async ngOnInit(): Promise<void> {
    if (this.autoInitialize()) {
      await this.db.initialize();
    }
  }

  dialectLabel(dialect: SqlDialect): string {
    return getSqlDialectLabel(dialect);
  }

  connectionOptionLabel(conn: ConnectionConfig): string {
    return formatConnectionOptionLabel(conn);
  }

  isTableExpanded(tableName: string): boolean {
    return this.db.expandedTables().has(tableName);
  }

  async onConnectionChange(event: Event): Promise<void> {
    const id = (event.target as HTMLSelectElement).value;
    if (id) {
      await this.db.selectConnection(id);
    }
  }

  async testSelectedConnection(): Promise<void> {
    await this.db.testConnection();
  }

  async refreshSchema(): Promise<void> {
    await this.db.refreshSchema();
  }

  toggleNewConnectionForm(): void {
    this.addFormOpen.update((open) => {
      if (!open) {
        this.newForm.set(createEmptyConnectionForm(this.db.defaultDialect()));
      }
      return !open;
    });
  }

  cancelNewConnectionForm(): void {
    this.addFormOpen.set(false);
  }

  updateFormDialect(event: Event): void {
    const dialect = (event.target as HTMLSelectElement).value as SqlDialect;
    const defaultPort = defaultDialectPort(dialect);
    this.newForm.update((prev) => ({
      ...prev,
      dialect,
      pathOrHost: dialect === 'sqlite' ? ':memory:' : 'localhost',
      port: defaultPort ? String(defaultPort) : '',
    }));
  }

  updateFormField(
    field: Exclude<keyof NewConnectionFormState, 'dialect' | 'sslMode' | 'readOnly'>,
    event: Event,
  ): void {
    const value = (event.target as HTMLInputElement).value;
    this.newForm.update((prev) => ({ ...prev, [field]: value }));
  }

  updateFormSslMode(event: Event): void {
    const sslMode = (event.target as HTMLSelectElement).value as SqlSslMode;
    this.newForm.update((prev) => ({ ...prev, sslMode }));
  }

  updateFormReadOnly(event: Event): void {
    const readOnly = (event.target as HTMLInputElement).checked;
    this.newForm.update((prev) => ({ ...prev, readOnly }));
  }

  async explainPrimaryStatement(): Promise<void> {
    const targetSql = this.resolveCurrentOrSelectedSql();
    await this.db.explainActiveStatement(targetSql);
  }

  onCellEditDraftInput(event: Event): void {
    this.cellEditDraft.set((event.target as HTMLInputElement).value);
  }

  async requestCellUpdatePreview(event: Event): Promise<void> {
    event.preventDefault();
    await this.db.previewCellEdit(this.cellEditDraft());
  }

  async testDraftConnection(): Promise<void> {
    const config = this.buildConnectionConfigFromForm();
    if (!config) {
      return;
    }
    await this.db.testConnection(config);
  }

  async submitNewConnection(event: Event): Promise<void> {
    event.preventDefault();
    const config = this.buildConnectionConfigFromForm();
    if (!config) {
      return;
    }
    await this.db.saveConnection(config);
    this.addFormOpen.set(false);
  }

  async previewTable(tableName: string): Promise<void> {
    await this.db.previewTable(tableName);
    this.queryExecuted.emit(this.db.lastExecutedSql());
  }

  onSqlInput(event: Event): void {
    const target = event.target as HTMLTextAreaElement;
    this.db.setSqlText(target.value);
    this.lastSelectionStart = target.selectionStart ?? 0;
    this.lastSelectionEnd = target.selectionEnd ?? this.lastSelectionStart;
  }

  syncSqlSelection(event: Event): void {
    const target = event.target as HTMLTextAreaElement;
    this.lastSelectionStart = target.selectionStart ?? 0;
    this.lastSelectionEnd = target.selectionEnd ?? this.lastSelectionStart;
  }

  async onSqlKeydown(event: KeyboardEvent): Promise<void> {
    if (event.isComposing) {
      return;
    }
    if ((event.metaKey || event.ctrlKey) && event.key === 'Enter') {
      event.preventDefault();
      await this.runSelectedOrCurrent();
    }
  }

  async runSelectedOrCurrent(): Promise<void> {
    const targetSql = this.resolveCurrentOrSelectedSql();
    await this.db.runQuery(targetSql);
    this.queryExecuted.emit(this.db.lastExecutedSql());
  }

  async runPrimaryStatement(): Promise<void> {
    await this.runSelectedOrCurrent();
  }

  private resolveCurrentOrSelectedSql(): string | undefined {
    const fullText = this.db.sqlText();
    const textarea = this.sqlEditorRef()?.nativeElement;
    if (textarea) {
      const hasLiveSelection =
        typeof textarea.selectionStart === 'number' && typeof textarea.selectionEnd === 'number';
      const start = hasLiveSelection ? textarea.selectionStart : this.lastSelectionStart;
      const end = hasLiveSelection ? textarea.selectionEnd : this.lastSelectionEnd;
      const resolved = resolveSqlStatementAtSelection(fullText, start, end);
      if (resolved) {
        return resolved;
      }
    }
    return this.db.statements()[0]?.sql;
  }

  async runStatement(stmt: SqlStatementSpan): Promise<void> {
    await this.db.runQuery(stmt.sql);
    this.queryExecuted.emit(stmt.sql);
  }

  async formatSql(): Promise<void> {
    await this.db.formatCurrentSql();
  }

  onResultFilterInput(event: Event): void {
    const value = (event.target as HTMLInputElement).value;
    this.db.setResultFilter(value);
  }

  inspectRowColumn(rowIndex: number, columnIndex: number): void {
    this.db.selectRowForInspection(rowIndex, columnIndex);
  }

  async exportResult(format: ExportFormat): Promise<void> {
    this.copiedFeedback.set(false);
    await this.db.exportCurrentResult(format);
  }

  async copyExportContent(content: string): Promise<void> {
    try {
      if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(content);
      }
      this.copiedFeedback.set(true);
    } catch {
      this.copiedFeedback.set(false);
    }
  }

  private buildConnectionConfigFromForm(): ConnectionConfig | null {
    const draft = this.newForm();
    const name = draft.name.trim();
    const pathOrHost = draft.pathOrHost.trim();
    if (!name || !pathOrHost) {
      this.db.errorMessage.set('Connection name and file path or host are required.');
      return null;
    }
    const parsedPort = draft.port.trim() ? Number(draft.port.trim()) : null;
    const validPort =
      parsedPort !== null && Number.isInteger(parsedPort) && parsedPort > 0 && parsedPort <= 65535
        ? parsedPort
        : defaultDialectPort(draft.dialect);

    const parsedTimeout = draft.queryTimeoutMs.trim() ? Number(draft.queryTimeoutMs.trim()) : null;
    const validTimeout =
      parsedTimeout !== null && Number.isFinite(parsedTimeout) && parsedTimeout >= 100
        ? Math.round(parsedTimeout)
        : null;

    return {
      id: `${draft.dialect}-${Date.now()}`,
      name,
      dialect: draft.dialect,
      pathOrHost,
      port: draft.dialect === 'sqlite' ? null : validPort,
      database: draft.database.trim() || null,
      username: draft.username.trim() || null,
      credentialKey: draft.credentialKey.trim() || null,
      sslMode: draft.dialect === 'sqlite' ? 'disable' : draft.sslMode,
      readOnly: draft.readOnly,
      queryTimeoutMs: validTimeout,
    };
  }

  private createResultSelectionOptions(): Partial<TableOptions> {
    const selectionModel = new SelectionModel('row', 'single');
    selectionModel.addEventSelectionChangedListener({
      onSelectionChanged: () => {
        const indices = selectionModel.getMergedRowIndices();
        if (indices.length > 0) {
          const rowIndex = indices[0];
          const preferredCol = this.pickBestInspectColumn(rowIndex);
          this.db.selectRowForInspection(rowIndex, preferredCol);
        }
      },
    });
    return {
      getSelectionModel: () => selectionModel,
    };
  }

  private pickBestInspectColumn(rowIndex: number): number {
    const row = this.db.filteredRows()[rowIndex];
    if (!row || row.length === 0) {
      return 0;
    }
    let bestIdx = 0;
    let bestScore = -1;
    row.forEach((cell, idx) => {
      if (cell.type === 'text') {
        const trimmed = cell.value.trim();
        const score =
          trimmed.startsWith('{') || trimmed.startsWith('[')
            ? trimmed.length + 1000
            : trimmed.length;
        if (score > bestScore) {
          bestScore = score;
          bestIdx = idx;
        }
      }
    });
    return bestIdx;
  }
}
