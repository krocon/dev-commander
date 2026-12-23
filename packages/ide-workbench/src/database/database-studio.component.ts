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
  templateUrl: './database-studio.component.html',
  styleUrl: './database-studio.component.css',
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

  readonly explainPlanText = computed<string>(
    () => this.db.explainPlan()?.planLines.join('\n') || 'Empty plan.',
  );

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
