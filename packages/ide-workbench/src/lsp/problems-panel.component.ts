import { Component, OnInit, computed, effect, inject, input, output } from '@angular/core';
import { DataGridComponent, DcIconComponent } from '@dev-commander/ui-kit';
import {
  ColumnDef,
  SelectionModel,
  TableFactory,
  TableModelIf,
  TableOptions,
  px100,
  px120,
  px180,
  px220,
  px70,
  px80,
  px90,
} from '@guiexpert/table';
import {
  DiagnosticSeverity,
  LspCodeAction,
  LspDiagnostic,
  LspServerKind,
  ProblemsScope,
  ProblemsSeverityFilter,
} from './lsp.models';
import { ExtensionHostService } from '../extensions/extension-host.service';
import {
  LspService,
  formatDiagnosticFileName,
  formatDiagnosticRelativePath,
  formatServerStateLabel,
  formatSeverityLabel,
} from './lsp.service';

interface SeverityChipDescriptor {
  readonly id: ProblemsSeverityFilter;
  readonly label: string;
}

const SEVERITY_CHIPS: readonly SeverityChipDescriptor[] = [
  { id: 'all', label: 'All' },
  { id: 'error', label: 'Errors' },
  { id: 'warning', label: 'Warnings' },
  { id: 'info', label: 'Info' },
];

@Component({
  selector: 'dc-problems-panel',
  imports: [DataGridComponent, DcIconComponent],
  host: {
    class: 'dc-problems-panel-host',
  },
  template: `
    <section class="dc-problems-panel" aria-label="Problems and Language Server Diagnostics">
      <header class="dc-problems-header">
        <div class="dc-problems-title-group">
          <span class="dc-problems-title">Problems</span>
          <div
            class="dc-traffic-light"
            role="status"
            aria-live="polite"
            [attr.data-health]="combinedHealth()"
            [attr.aria-label]="inspectionSummaryAria()"
          >
            <span class="dc-traffic-dot" aria-hidden="true"></span>
            @if (combinedHealth() === 'clean') {
              <span class="dc-traffic-clean">No problems</span>
            } @else {
              <span class="dc-traffic-metric dc-metric-error">{{ combinedErrorCount() }} E</span>
              <span class="dc-traffic-metric dc-metric-warning"
                >{{ combinedWarningCount() }} W</span
              >
              <span class="dc-traffic-metric dc-metric-info">{{ combinedInfoCount() }} I</span>
            }
          </div>
        </div>

        <div class="dc-scope-group" role="group" aria-label="Diagnostics scope">
          <button
            type="button"
            class="dc-scope-btn"
            [class.active]="lsp.scope() === 'file'"
            [attr.aria-pressed]="lsp.scope() === 'file'"
            (click)="setScope('file')"
          >
            Current File
          </button>
          <button
            type="button"
            class="dc-scope-btn"
            [class.active]="lsp.scope() === 'project'"
            [attr.aria-pressed]="lsp.scope() === 'project'"
            (click)="setScope('project')"
          >
            Whole Project
          </button>
        </div>

        <div class="dc-header-actions">
          <button
            type="button"
            class="dc-action-btn"
            [disabled]="lsp.loading()"
            (click)="lsp.refreshWithPullDiagnostics()"
          >
            <dc-icon name="refresh" [size]="13" [spin]="lsp.loading()" />
            <span>Refresh</span>
          </button>
        </div>
      </header>

      <div class="dc-server-bar" role="region" aria-label="Language server statuses">
        <span class="dc-bar-label">LSP Servers:</span>
        @if (lsp.servers().length === 0) {
          <span class="dc-server-empty">No active language servers detected.</span>
        } @else {
          <div class="dc-server-pills">
            @for (server of lsp.servers(); track server.kind + ':' + (server.workspaceRoot ?? '')) {
              <div
                class="dc-server-pill"
                [attr.data-state]="server.state"
                [title]="
                  (server.binaryPath ?? server.message ?? server.name) +
                  (server.positionEncoding ? ' [' + server.positionEncoding + ']' : '')
                "
              >
                <span class="dc-server-dot" aria-hidden="true"></span>
                <span class="dc-server-name">{{ server.name }}</span>
                <span class="dc-server-state">
                  {{ formatState(server.state) }}
                  @if (server.positionEncoding) {
                    <span>({{ server.positionEncoding }})</span>
                  }
                  @if (server.progress; as progress) {
                    @if (
                      !progress.done &&
                      progress.percentage !== undefined &&
                      progress.percentage !== null
                    ) {
                      <span>{{ progress.percentage }}%</span>
                    }
                  }
                </span>
                <button
                  type="button"
                  class="dc-server-restart-btn"
                  [attr.aria-label]="'Restart ' + server.name"
                  [disabled]="lsp.loading()"
                  (click)="restartServer(server.kind)"
                >
                  Restart
                </button>
              </div>
            }
          </div>
        }
      </div>

      <div class="dc-filter-toolbar">
        <div class="dc-chip-group" role="group" aria-label="Filter diagnostics by severity">
          @for (chip of severityChips; track chip.id) {
            <button
              type="button"
              class="dc-severity-chip"
              [class.active]="lsp.severityFilter() === chip.id"
              [attr.data-severity]="chip.id"
              [attr.aria-pressed]="lsp.severityFilter() === chip.id"
              (click)="setSeverityFilter(chip.id)"
            >
              <span>{{ chip.label }}</span>
              <span class="dc-chip-count">{{ chipCount(chip.id) }}</span>
            </button>
          }
        </div>

        <input
          type="search"
          class="dc-search-input"
          placeholder="Filter by file, message, code, or source..."
          aria-label="Filter problems"
          [value]="lsp.searchQuery()"
          (input)="onSearchInput($event)"
          (keydown.escape)="lsp.clearSearchQuery()"
        />

        @if (lsp.searchQuery()) {
          <button
            type="button"
            class="dc-action-btn"
            aria-label="Clear problem filter"
            (click)="lsp.clearSearchQuery()"
          >
            Clear
          </button>
        }

        @if (lsp.selectedDiagnostic(); as selected) {
          <button
            type="button"
            class="dc-action-btn dc-action-accent"
            (click)="openDiagnostic(selected)"
          >
            Go to Source
          </button>
          <button
            type="button"
            class="dc-action-btn"
            data-testid="problems-fix-with-agent"
            title="Start a new AI Agent task to fix this diagnostic"
            (click)="fixWithAgentRequested.emit(selected)"
          >
            <dc-icon name="bot" [size]="12" />
            <span>Fix with Agent</span>
          </button>
        }
      </div>

      @if (lsp.errorMessage(); as error) {
        <div class="dc-error-banner" role="alert">{{ error }}</div>
      }

      <div class="dc-grid-wrapper">
        @if (combinedDiagnostics().length === 0) {
          <div class="dc-empty-state">
            No diagnostics match the active scope and severity filters.
          </div>
        } @else {
          <dc-data-grid
            [tableModel]="problemsTableModel()"
            [tableOptions]="problemsTableOptions"
            ariaLabel="Problems diagnostics table"
          />
        }
      </div>

      @if (lsp.selectedDiagnostic(); as selected) {
        <aside
          class="dc-quickfix-bar"
          aria-label="Selected problem details and quick fixes"
          draggable="true"
          data-testid="problems-drag-context"
          title="Drag problem into AI Chat or Agent to attach as @problems context"
          (dragstart)="onDiagnosticDragStart($event, selected)"
        >
          <div class="dc-selected-meta">
            <span class="dc-selected-location">
              {{ formatFile(selected.uri) }}:{{ selected.range.start.line }}:{{
                selected.range.start.column
              }}
            </span>
            <span class="dc-selected-message">{{ selected.message }}</span>
          </div>
          @if (lsp.quickFixes().length > 0) {
            <div class="dc-quickfix-actions">
              <span class="dc-bar-label">Quick Fixes:</span>
              @for (fix of lsp.quickFixes(); track fix.title) {
                <button
                  type="button"
                  class="dc-quickfix-btn"
                  [class.preferred]="fix.isPreferred"
                  (click)="applyQuickFix(fix)"
                >
                  {{ fix.title }}
                </button>
              }
            </div>
          }
        </aside>
      }

      @if (lsp.statusMessage(); as status) {
        <footer class="dc-problems-footer" aria-live="polite">{{ status }}</footer>
      }
    </section>
  `,
  styles: `
    :host {
      display: block;
      height: 100%;
      width: 100%;
      min-width: 0;
      min-height: 0;
    }

    .dc-problems-panel {
      display: flex;
      flex-direction: column;
      height: 100%;
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui);
      overflow: hidden;
    }

    .dc-problems-header {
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

    .dc-problems-title-group {
      display: flex;
      align-items: center;
      gap: 8px;
      min-width: 0;
    }

    .dc-problems-title {
      font-weight: 600;
      white-space: nowrap;
    }

    .dc-traffic-light {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      padding: 2px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      font-weight: 600;
    }

    .dc-traffic-dot {
      width: 8px;
      height: 8px;
      border-radius: 50%;
      background: var(--dc-success);
      flex-shrink: 0;
    }

    .dc-traffic-light[data-health='errors'] {
      border-color: var(--dc-danger);
    }

    .dc-traffic-light[data-health='errors'] .dc-traffic-dot {
      background: var(--dc-danger);
    }

    .dc-traffic-light[data-health='warnings'] {
      border-color: var(--dc-warning);
    }

    .dc-traffic-light[data-health='warnings'] .dc-traffic-dot {
      background: var(--dc-warning);
    }

    .dc-traffic-light[data-health='info'] {
      border-color: var(--dc-accent);
    }

    .dc-traffic-light[data-health='info'] .dc-traffic-dot {
      background: var(--dc-accent);
    }

    .dc-traffic-light[data-health='clean'] {
      border-color: var(--dc-success);
      color: var(--dc-success);
    }

    .dc-metric-error {
      color: var(--dc-danger);
    }

    .dc-metric-warning {
      color: var(--dc-warning);
    }

    .dc-metric-info {
      color: var(--dc-accent);
    }

    .dc-scope-group {
      display: inline-flex;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      overflow: hidden;
      background: var(--dc-bg-surface);
    }

    .dc-scope-btn {
      height: 24px;
      padding: 0 9px;
      border: none;
      background: transparent;
      color: var(--dc-text-muted);
      font-family: var(--dc-font-ui);
      font-size: 11px;
      font-weight: 500;
      cursor: pointer;
    }

    .dc-scope-btn:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-scope-btn.active {
      background: var(--dc-bg-selected);
      color: var(--dc-text);
      font-weight: 600;
    }

    .dc-header-actions {
      display: flex;
      align-items: center;
      gap: 6px;
    }

    .dc-server-bar {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 6px;
      padding: 5px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-bar-label {
      font-size: 11px;
      font-weight: 600;
      color: var(--dc-text-muted);
      white-space: nowrap;
    }

    .dc-server-empty {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-server-pills {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 6px;
    }

    .dc-server-pill {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      padding: 2px 6px 2px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      font-size: 11px;
    }

    .dc-server-dot {
      width: 7px;
      height: 7px;
      border-radius: 50%;
      background: var(--dc-text-muted);
    }

    .dc-server-pill[data-state='ready'] .dc-server-dot {
      background: var(--dc-success);
    }

    .dc-server-pill[data-state='indexing'] .dc-server-dot,
    .dc-server-pill[data-state='starting'] .dc-server-dot {
      background: var(--dc-warning);
    }

    .dc-server-pill[data-state='error'] .dc-server-dot {
      background: var(--dc-danger);
    }

    .dc-server-name {
      font-weight: 600;
      color: var(--dc-text);
    }

    .dc-server-state {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      font-family: var(--dc-font-mono);
      font-size: 10px;
      color: var(--dc-text-muted);
    }

    .dc-server-restart-btn {
      height: 20px;
      padding: 0 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: 10px;
      font-weight: 500;
      cursor: pointer;
    }

    .dc-server-restart-btn:hover:not(:disabled) {
      background: var(--dc-bg-hover);
      border-color: var(--dc-accent);
    }

    .dc-filter-toolbar {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 6px;
      padding: 5px 10px;
      background: var(--dc-bg-surface);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-chip-group {
      display: inline-flex;
      align-items: center;
      gap: 4px;
    }

    .dc-severity-chip {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      height: 24px;
      padding: 0 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-ui);
      font-size: 11px;
      font-weight: 500;
      cursor: pointer;
    }

    .dc-severity-chip:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-severity-chip.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      color: var(--dc-text);
      font-weight: 600;
    }

    .dc-severity-chip[data-severity='error'].active {
      border-color: var(--dc-danger);
      color: var(--dc-danger);
    }

    .dc-severity-chip[data-severity='warning'].active {
      border-color: var(--dc-warning);
      color: var(--dc-warning);
    }

    .dc-chip-count {
      padding: 0 4px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-header);
      font-family: var(--dc-font-mono);
      font-size: 10px;
    }

    .dc-search-input {
      flex: 1;
      min-width: 140px;
      height: 24px;
      padding: 2px 8px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font-size: 12px;
    }

    .dc-action-btn,
    .dc-quickfix-btn {
      height: 24px;
      padding: 0 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: 11px;
      font-weight: 500;
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-action-btn:hover:not(:disabled),
    .dc-quickfix-btn:hover:not(:disabled) {
      background: var(--dc-bg-hover);
    }

    .dc-action-accent,
    .dc-quickfix-btn.preferred {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
    }

    .dc-action-btn:disabled,
    .dc-server-restart-btn:disabled {
      opacity: 0.45;
      cursor: not-allowed;
    }

    .dc-scope-btn:focus-visible,
    .dc-severity-chip:focus-visible,
    .dc-search-input:focus-visible,
    .dc-action-btn:focus-visible,
    .dc-quickfix-btn:focus-visible,
    .dc-server-restart-btn:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-error-banner {
      padding: 5px 10px;
      font-size: 12px;
      color: var(--dc-danger);
      background: var(--ed-diff-removed);
      border-bottom: 1px solid var(--dc-danger);
      flex-shrink: 0;
    }

    .dc-grid-wrapper {
      flex: 1;
      min-height: 120px;
      position: relative;
      overflow: hidden;
      background: var(--dc-bg-surface);
    }

    .dc-empty-state {
      padding: 20px 14px;
      color: var(--dc-text-muted);
      font-size: 12px;
      text-align: center;
    }

    .dc-quickfix-bar {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 6px 10px;
      background: var(--dc-bg-surface-alt);
      border-top: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-selected-meta {
      display: flex;
      align-items: center;
      gap: 8px;
      min-width: 0;
      flex: 1;
    }

    .dc-selected-location {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      font-weight: 600;
      color: var(--dc-accent);
      white-space: nowrap;
    }

    .dc-selected-message {
      font-size: 11px;
      color: var(--dc-text);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-quickfix-actions {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 6px;
    }

    .dc-problems-footer {
      padding: 3px 10px;
      font-size: 11px;
      color: var(--dc-text-muted);
      background: var(--dc-bg-header);
      border-top: 1px solid var(--dc-border-subtle);
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
      flex-shrink: 0;
    }
  `,
})
export class ProblemsPanelComponent implements OnInit {
  readonly lsp = inject(LspService);
  readonly extensionHost = inject(ExtensionHostService);

  readonly activeFileUri = input<string | null>(null);
  readonly autoInitialize = input<boolean>(true);

  readonly diagnosticSelected = output<LspDiagnostic>();
  readonly fixWithAgentRequested = output<LspDiagnostic>();

  readonly severityChips = SEVERITY_CHIPS;

  readonly extensionDiagnostics = computed<readonly LspDiagnostic[]>(() =>
    this.extensionHost.diagnostics().map((d) => ({
      uri: d.filePath,
      range: {
        start: { line: d.range.start.line, column: d.range.start.column },
        end: { line: d.range.end.line, column: d.range.end.column },
      },
      severity: (d.severity === 'error' ||
      d.severity === 'warning' ||
      d.severity === 'information' ||
      d.severity === 'hint'
        ? d.severity
        : d.severity === 'info'
          ? 'information'
          : 'warning') as DiagnosticSeverity,
      message: d.message,
      code: d.code ?? undefined,
      source: d.source || d.extensionId,
      tags: [],
    })),
  );

  readonly combinedDiagnostics = computed<readonly LspDiagnostic[]>(() => [
    ...this.lsp.filteredDiagnostics(),
    ...this.extensionDiagnostics(),
  ]);

  readonly combinedErrorCount = computed(
    () =>
      this.lsp.errorCount() +
      this.extensionDiagnostics().filter((d) => d.severity === 'error').length,
  );

  readonly combinedWarningCount = computed(
    () =>
      this.lsp.warningCount() +
      this.extensionDiagnostics().filter((d) => d.severity === 'warning').length,
  );

  readonly combinedInfoCount = computed(
    () =>
      this.lsp.infoCount() +
      this.extensionDiagnostics().filter(
        (d) => d.severity === 'information' || d.severity === 'hint',
      ).length,
  );

  readonly combinedHealth = computed<'clean' | 'warnings' | 'errors'>(() => {
    if (this.combinedErrorCount() > 0) return 'errors';
    if (this.combinedWarningCount() > 0) return 'warnings';
    return 'clean';
  });

  readonly inspectionSummaryAria = computed(() => {
    const errors = this.combinedErrorCount();
    const warnings = this.combinedWarningCount();
    const info = this.combinedInfoCount();
    return `Inspection summary: ${errors} errors, ${warnings} warnings, ${info} info`;
  });

  readonly problemsTableOptions: Partial<TableOptions> = this.createRowSelectionOptions(
    (rowIndex) => {
      const diag = this.combinedDiagnostics()[rowIndex];
      if (diag) {
        void this.lsp.selectDiagnostic(diag);
        this.diagnosticSelected.emit(diag);
      }
    },
  );

  readonly problemsTableModel = computed<TableModelIf>(() => {
    const workspaceRoot = this.lsp.workspaceRoot();
    const rows = this.combinedDiagnostics().map((diag) => ({
      severity: formatSeverityLabel(diag.severity).toUpperCase(),
      file: formatDiagnosticFileName(diag.uri),
      location: `${diag.range.start.line}:${diag.range.start.column}`,
      message: diag.message,
      source: diag.source ?? diag.serverKind ?? '-',
      code: diag.code ?? '-',
      path: formatDiagnosticRelativePath(diag.uri, workspaceRoot),
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'severity', headerLabel: 'Severity', width: px90 }),
        ColumnDef.create({ property: 'file', headerLabel: 'File', width: px180 }),
        ColumnDef.create({ property: 'location', headerLabel: 'Ln:Col', width: px70 }),
        ColumnDef.create({ property: 'message', headerLabel: 'Description', width: px220 }),
        ColumnDef.create({ property: 'source', headerLabel: 'Source', width: px80 }),
        ColumnDef.create({ property: 'code', headerLabel: 'Code', width: px100 }),
        ColumnDef.create({ property: 'path', headerLabel: 'Path', width: px120 }),
      ],
    });
  });

  constructor() {
    effect(() => {
      const uri = this.activeFileUri();
      if (uri !== null) {
        this.lsp.setActiveFileUri(uri);
      }
    });
  }

  ngOnInit(): void {
    if (this.autoInitialize()) {
      void this.lsp.initialize();
    }
  }

  setScope(scope: ProblemsScope): void {
    this.lsp.setScope(scope);
  }

  setSeverityFilter(filter: ProblemsSeverityFilter): void {
    this.lsp.setSeverityFilter(filter);
  }

  chipCount(filter: ProblemsSeverityFilter): number {
    switch (filter) {
      case 'all':
        return this.lsp.totalScopedCount() + this.extensionDiagnostics().length;
      case 'error':
        return this.combinedErrorCount();
      case 'warning':
        return this.combinedWarningCount();
      case 'info':
        return this.combinedInfoCount();
    }
  }

  onSearchInput(event: Event): void {
    const value = (event.target as HTMLInputElement).value;
    this.lsp.setSearchQuery(value);
  }

  openDiagnostic(diagnostic: LspDiagnostic): void {
    void this.lsp.selectDiagnostic(diagnostic);
    this.diagnosticSelected.emit(diagnostic);
  }

  restartServer(kind: LspServerKind): void {
    void this.lsp.restartServer(kind);
  }

  applyQuickFix(action: LspCodeAction): void {
    void this.lsp.applyQuickFix(action);
  }

  onDiagnosticDragStart(event: DragEvent, diagnostic: LspDiagnostic): void {
    if (!event.dataTransfer) {
      return;
    }
    let cleanPath = diagnostic.uri.replace(/^file:\/\//, '');
    try {
      cleanPath = decodeURIComponent(cleanPath);
    } catch {
      // Keep raw path when URI contains malformed percent sequences.
    }
    // Strip leading slash on Windows drive paths like `/C:/foo`
    if (/^\/[A-Za-z]:\//.test(cleanPath)) {
      cleanPath = cleanPath.slice(1);
    }
    event.dataTransfer.effectAllowed = 'copy';
    event.dataTransfer.setData(
      'text/plain',
      `${cleanPath}:${diagnostic.range.start.line}: ${diagnostic.message}`,
    );
    event.dataTransfer.setData(
      'application/x-dc-context',
      JSON.stringify({
        kind: 'problems',
        path: cleanPath,
        line: diagnostic.range.start.line,
        message: diagnostic.message,
        label: `@problems:${this.formatFile(diagnostic.uri)}:${diagnostic.range.start.line}`,
      }),
    );
  }

  formatState(state: Parameters<typeof formatServerStateLabel>[0]): string {
    return formatServerStateLabel(state);
  }

  formatFile(uri: string): string {
    return formatDiagnosticFileName(uri);
  }

  private createRowSelectionOptions(
    onRowSelected: (rowIndex: number) => void,
  ): Partial<TableOptions> {
    const selectionModel = new SelectionModel('row', 'single');
    selectionModel.addEventSelectionChangedListener({
      onSelectionChanged: () => {
        const indices = selectionModel.getMergedRowIndices();
        if (indices.length > 0) {
          onRowSelected(indices[0]);
        }
      },
    });
    return {
      getSelectionModel: () => selectionModel,
    };
  }
}
